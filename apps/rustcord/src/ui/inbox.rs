//! The title bar's inbox: what's unread everywhere, who mentioned you, and
//! the messages you saved for later.

use super::crepuscolo::SavedBookmark;
use super::guild_pages::{form_input, strong};
use super::{format_timestamp, paint_avatar};
use crate::app::RustCord;
use crate::store::Store;
use crate::style::{bold, icon, icon_font, medium, overlay, Theme};
use discord::model::{Id, Message};
use eframe::egui::{self, pos2, vec2, Align2, Color32, CursorIcon, Frame, Margin, Order, Pos2, Rect, Response, RichText, ScrollArea, Sense, Stroke, Ui};
use serde::Deserialize;

#[derive(Clone, Copy, PartialEq, Default)]
pub enum Tab {
    Unreads,
    #[default]
    Mentions,
    Saved,
}

pub struct Inbox {
    /// The popout's top right corner.
    at: Pos2,
    /// The frame it opened in: that click doesn't close it again.
    opened: u64,
    pub mentions: Option<Result<Vec<Message>, String>>,
    /// The Saved tab's search box.
    search: String,
}

/// Unread channels shown at once; the rest are counted at the bottom.
const MOST_CARDS: usize = 40;
/// Messages shown from each unread channel.
const PREVIEW: usize = 3;
const WIDTH: f32 = 528.0;

/// What to show of an unread channel: its first unread messages would be a
/// long way back in a busy one, so the newest few, in reading order.
fn preview(mut messages: Vec<Message>, last_read: Option<Id>) -> Vec<Message> {
    messages.retain(|m| last_read.is_none_or(|r| m.id > r));
    messages.sort_by_key(|m| m.id);
    messages.split_off(messages.len().saturating_sub(PREVIEW))
}

/// A saved message the search box asks for: by its text, author or channel.
fn found(saved: &SavedBookmark, query: &str) -> bool {
    let query = query.trim().to_lowercase();
    [&saved.content, &saved.author, &saved.channel_name].iter().any(|s| s.to_lowercase().contains(&query))
}

impl RustCord {
    pub fn open_inbox(&mut self, at: Pos2, tab: Tab) {
        self.inbox_tab = tab;
        self.inbox = Some(Inbox { at, opened: self.ctx.cumulative_pass_nr(), mentions: None, search: String::new() });
        self.backend.send(crate::backend::Command::FetchMentions);
    }

    /// Its buttons: a second click closes it.
    pub fn toggle_inbox(&mut self, at: Pos2, tab: Tab) {
        if self.inbox.is_some() && self.inbox_tab == tab {
            self.inbox = None;
        } else {
            self.open_inbox(at, tab);
        }
    }

    /// Discord's (measured 2026-11-22): 560 wide on surface-high, 16 px header
    /// with a 20 px icon and "Inbox" in 20/24 semibold, a tab strip (14 px
    /// semibold, the open one underlined 2 px in brand colour), then one card
    /// per channel.
    pub fn inbox_popout(&mut self, ctx: &egui::Context) {
        let Some(mut inbox) = self.inbox.take() else { return };
        let t = self.theme.clone();
        let mut close = ctx.input(|i| i.key_pressed(egui::Key::Escape));
        let mut goto: Option<(Id, Option<Id>)> = None;
        let area = egui::Area::new(egui::Id::new("inbox_popout")).order(Order::Foreground).pivot(Align2::RIGHT_TOP).fixed_pos(inbox.at).constrain(true).show(ctx, |ui| {
            Frame::none().fill(t.surface_high).rounding(8.0).stroke(Stroke::new(1.0_f32, super::modal_border(&t))).show(ui, |ui| {
                ui.set_width(560.0);
                ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
                self.inbox_header(ui, &t);
                let list = ScrollArea::vertical().id_salt(("inbox", self.inbox_tab as u8)).max_height(512.0).min_scrolled_height(512.0).auto_shrink([false, false]);
                list.show(ui, |ui| {
                    Frame::none().inner_margin(Margin { left: 16.0, right: 16.0, top: 16.0, bottom: 0.0 }).show(ui, |ui| {
                        ui.set_width(WIDTH);
                        goto = match self.inbox_tab {
                            Tab::Unreads => self.unreads_ui(ui, &t),
                            Tab::Mentions => self.mentions_ui(ui, &t, inbox.mentions.as_ref()),
                            Tab::Saved => self.saved_ui(ui, &t, &mut inbox.search),
                        };
                    });
                });
            });
        });
        close |= area.response.clicked_elsewhere() && inbox.opened + 1 < ctx.cumulative_pass_nr();
        if let Some((channel, msg)) = goto {
            let guild = self.store.channels.get(&channel).and_then(|c| c.guild_id);
            close = self.go_to(super::leaving::Place::Channel { guild, channel, msg });
        }
        if !close {
            self.inbox = Some(inbox);
        }
    }

    /// The title row and the tab strip under it.
    fn inbox_header(&mut self, ui: &mut Ui, t: &Theme) {
        let brand = crate::style::brand_text();
        let (head, _) = ui.allocate_exact_size(vec2(560.0, 86.0), Sense::hover());
        let mid = head.top() + 33.0;
        ui.painter().text(pos2(head.left() + 26.0, mid), Align2::CENTER_CENTER, icon::INBOX, icon_font(20.0), t.header_primary);
        ui.painter().text(pos2(head.left() + 44.0, mid), Align2::LEFT_CENTER, "Inbox", strong(20.0), t.header_primary);
        ui.painter().hline(head.x_range(), head.bottom() - 0.5, Stroke::new(1.0_f32, t.border_subtle));
        let mut x = head.left() + 16.0;
        for (tab, label) in [(Tab::Unreads, "Unreads"), (Tab::Mentions, "Mentions"), (Tab::Saved, "Saved")] {
            let galley = ui.painter().layout_no_wrap(label.into(), strong(14.0), Color32::PLACEHOLDER);
            let r = Rect::from_min_size(pos2(x, head.bottom() - 24.0), vec2(galley.size().x + 24.0, 24.0));
            x = r.right() + 8.0;
            let resp = ui.interact(r, egui::Id::new(("inbox_tab", label)), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
            let on = self.inbox_tab == tab;
            let color = if on { brand } else { crate::ui::motion::tint(&resp, t.interactive_normal, t.header_primary) };
            ui.painter().galley(pos2(r.center().x - galley.size().x / 2.0, r.top() + 11.0 - galley.size().y / 2.0), galley, color);
            if on {
                let line = super::motion::glide(ui.ctx(), "inbox_tabs", tab as u64, r.with_min_y(r.bottom() - 2.0));
                ui.painter().rect_filled(line, egui::Rounding { nw: 2.0, ne: 2.0, sw: 0.0, se: 0.0 }, brand);
            }
            if resp.clicked() {
                self.inbox_tab = tab;
            }
        }
    }

    /// Every channel with something new, its newest messages, and "read".
    fn unreads_ui(&mut self, ui: &mut Ui, t: &Theme) -> Option<(Id, Option<Id>)> {
        let channels = self.store.unread_channels();
        if channels.is_empty() {
            nothing_here(ui, t, "You're all caught up!", "Channels with new messages show up here.");
            return None;
        }
        let (mut goto, mut read) = (None, Vec::new());
        let (row, _) = ui.allocate_exact_size(vec2(WIDTH, 28.0), Sense::hover());
        let count = if channels.len() == 1 { "1 unread channel".into() } else { format!("{} unread channels", channels.len()) };
        ui.painter().text(row.left_top() + vec2(2.0, 8.0), Align2::LEFT_CENTER, count, medium(13.0), t.text_muted);
        let all = Rect::from_min_max(pos2(row.right() - 130.0, row.top() - 4.0), pos2(row.right(), row.top() + 20.0));
        let resp = ui.interact(all, egui::Id::new("inbox_read_all"), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
        ui.painter().text(all.right_center() - vec2(2.0, 0.0), Align2::RIGHT_CENTER, "Mark All as Read", strong(13.0), crate::ui::motion::tint(&resp, t.text_link, t.header_primary));
        if resp.clicked() {
            read = channels.clone();
        }
        for &ch in channels.iter().take(MOST_CARDS) {
            let state = self.store.read_states.get(&ch).copied().unwrap_or_default();
            // (A new message asks again.)
            let last = self.store.channels.get(&ch).and_then(|c| c.last_message_id).unwrap_or_default();
            let tag = format!("inbox:{ch}:{last}");
            let mut messages = Vec::new();
            if let Some(Ok(v)) = self.api_result(&tag) {
                messages = v.as_array().into_iter().flatten().filter_map(|m| Message::deserialize(m).ok()).collect();
                messages = preview(messages, state.last_read);
            }
            let card = self.inbox_card(ui, t, ch, None, &messages);
            // Asked for when it comes into view, a channel at a time.
            if ui.is_rect_visible(card.rect) && !self.api_pending.iter().any(|p| p.starts_with("inbox:")) {
                self.api_get_once(&tag, format!("/channels/{ch}/messages?limit={PREVIEW}"));
            }
            if card.clicked() {
                goto = Some((ch, messages.first().map(|m| m.id)));
            }
            if card_button(ui, t, card.rect, 0, icon::CHECK, "Mark as Read", ch.0).clicked() {
                read.push(ch);
                goto = None;
            }
            if state.mentions > 0 {
                let badge = Rect::from_center_size(card.rect.right_top() + vec2(-62.0, 30.0), vec2(if state.mentions > 9 { 24.0 } else { 18.0 }, 18.0));
                ui.painter().rect_filled(badge, 9.0, t.danger);
                ui.painter().text(badge.center(), Align2::CENTER_CENTER, state.mentions.min(99), strong(12.0), Color32::WHITE);
            }
            ui.add_space(12.0);
        }
        if channels.len() > MOST_CARDS {
            ui.vertical_centered(|ui| ui.label(RichText::new(format!("and {} more", channels.len() - MOST_CARDS)).size(13.0).color(t.text_muted)));
            ui.add_space(12.0);
        }
        self.mark_channels_read(read);
        goto
    }

    fn mentions_ui(&mut self, ui: &mut Ui, t: &Theme, mentions: Option<&Result<Vec<Message>, String>>) -> Option<(Id, Option<Id>)> {
        let mut goto = None;
        match mentions {
            None => {
                ui.add_space(20.0);
                ui.vertical_centered(|ui| ui.spinner());
            }
            Some(Err(e)) => {
                ui.colored_label(t.danger, e);
            }
            Some(Ok(list)) if list.is_empty() => nothing_here(ui, t, "Nobody's mentioned you yet.", "When someone @mentions you, it'll show up here."),
            // Runs of mentions from the same channel share a card.
            Some(Ok(list)) => {
                for group in list.chunk_by(|a, b| a.channel_id == b.channel_id) {
                    let first = &group[0];
                    if self.inbox_card(ui, t, first.channel_id, first.guild_id, group).clicked() {
                        goto = Some((first.channel_id, Some(first.id)));
                    }
                    ui.add_space(16.0);
                }
            }
        }
        goto
    }

    /// The messages kept with "Save for Later".
    fn saved_ui(&mut self, ui: &mut Ui, t: &Theme, search: &mut String) -> Option<(Id, Option<Id>)> {
        if self.crepuscolo.bookmarks.is_empty() {
            nothing_here(ui, t, "Nothing saved yet.", "Right-click a message and choose Save for Later to keep it here.");
            return None;
        }
        form_input(ui, t, search, "Search saved messages", 100, egui::Id::new("inbox_saved_search"), false);
        ui.add_space(12.0);
        let (mut goto, mut remove, mut copy) = (None, None, None);
        let shown: Vec<usize> = (0..self.crepuscolo.bookmarks.len()).filter(|i| found(&self.crepuscolo.bookmarks[*i], search)).collect();
        if shown.is_empty() {
            nothing_here(ui, t, "No saved message says that.", "Try other words, or a person or channel.");
        }
        for i in shown {
            let saved = self.crepuscolo.bookmarks[i].clone();
            let server = saved.guild_id.and_then(|g| self.store.guilds.get(&Id(g))).map(|g| g.guild.name.clone());
            let place = if server.is_some() { format!("#{}", saved.channel_name) } else { saved.channel_name.clone() };
            let mut line = vec![place];
            line.extend(server);
            line.push(format_timestamp(&saved.timestamp));
            let card = Frame::none().fill(t.bg_floating).rounding(12.0).stroke(Stroke::new(1.0_f32, t.border_subtle)).inner_margin(Margin::symmetric(16.0, 12.0)).show(ui, |ui| {
                ui.set_width(WIDTH - 32.0);
                let (row, _) = ui.allocate_exact_size(vec2(WIDTH - 32.0, 36.0), Sense::hover());
                let p = ui.painter_at(row.with_max_x(row.right() - 64.0));
                p.text(row.left_top() + vec2(0.0, 9.0), Align2::LEFT_CENTER, &saved.author, medium(16.0), t.header_primary);
                p.text(row.left_top() + vec2(0.0, 26.0), Align2::LEFT_CENTER, line.join("  •  "), medium(12.0), t.text_muted);
                ui.add_space(6.0);
                // (With its formatting; the whole card takes you to it, so what's
                // in it isn't clickable by itself.)
                let m = Message { id: Id(saved.message_id), channel_id: Id(saved.channel_id), guild_id: saved.guild_id.map(Id), content: saved.content.clone(), ..Default::default() };
                self.render_markdown_sized(ui, &m, &m.content, 15.0, t.text_normal, &mut Vec::new());
            });
            let card = card_hit(ui, card.response.rect, ("saved", saved.message_id));
            if card.clicked() {
                goto = Some((Id(saved.channel_id), Some(Id(saved.message_id))));
            }
            if card_button(ui, t, card.rect, 0, icon::CLOSE, "Remove", saved.message_id).clicked() {
                remove = Some(i);
            }
            if card_button(ui, t, card.rect, 1, icon::COPY, "Copy Text", saved.message_id).clicked() {
                copy = Some(saved.content);
            }
            ui.add_space(12.0);
        }
        if let Some(i) = remove {
            self.crepuscolo.bookmarks.remove(i);
            self.crepuscolo.save_bookmarks(self.config_dir.as_deref());
            return None;
        }
        if let Some(text) = copy {
            ui.ctx().copy_text(text);
            self.toast("Saved message copied.", false);
            return None;
        }
        goto
    }

    /// A channel's card: 12 px corners on surface-higher, a 12 px padded
    /// header (32 px server icon, "# channel" 16/20 semibold over "Server"
    /// 12/16) and messages laid out like chat (40 px avatar, text from 72 px).
    fn inbox_card(&mut self, ui: &mut Ui, t: &Theme, channel: Id, guild: Option<Id>, messages: &[Message]) -> Response {
        let ch = self.store.channels.get(&channel);
        let guild = ch.and_then(|c| c.guild_id).or(guild).and_then(|g| self.store.guilds.get(&g));
        let sub = guild.map(|g| g.guild.name.clone());
        let title = match ch {
            Some(c) if guild.is_some() => Store::channel_label(c),
            Some(c) => self.store.label(c),
            None => "Unknown channel".into(),
        };
        let icon_url = guild.and_then(|g| g.guild.icon_url(64)).or_else(|| ch.and_then(|c| c.recipients.first()).map(|u| u.avatar_or_default(64)));
        let glyph = ch.filter(|c| c.guild_id.is_some()).map(|c| super::channel_icon(c.kind));
        // (Links and mentions in here don't do anything: the card is one button.)
        let mut unused = Vec::new();
        let card = Frame::none().fill(t.bg_floating).rounding(12.0).stroke(Stroke::new(1.0_f32, t.border_subtle)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
            let (h, _) = ui.allocate_exact_size(vec2(ui.available_width(), 60.0), Sense::hover());
            let at = Rect::from_min_size(h.min + vec2(12.0, 14.0), vec2(32.0, 32.0));
            match &icon_url {
                Some(u) => egui::Image::new(u.as_str()).rounding(if glyph.is_some() { 8.0 } else { 16.0 }).paint_at(ui, at),
                None => {
                    ui.painter().rect_filled(at, 8.0, t.bg_primary);
                    let initial = sub.as_deref().and_then(|g| g.chars().next()).unwrap_or('#').to_string();
                    ui.painter().text(at.center(), Align2::CENTER_CENTER, initial, medium(14.0), t.header_primary);
                }
            }
            let mut x = h.left() + 56.0;
            let clip = ui.painter_at(Rect::from_min_max(pos2(x, h.top()), pos2(h.right() - 80.0, h.bottom())));
            let name_y = if sub.is_some() { h.top() + 22.0 } else { h.center().y };
            if let Some(glyph) = glyph {
                clip.text(pos2(x + 8.0, name_y), Align2::CENTER_CENTER, glyph, icon_font(16.0), t.channel_default);
                x += 18.0;
            }
            clip.text(pos2(x, name_y), Align2::LEFT_CENTER, &title, strong(16.0), t.header_primary);
            if let Some(server) = &sub {
                clip.text(h.left_top() + vec2(56.0, 40.0), Align2::LEFT_CENTER, server, medium(12.0), t.text_muted);
            }
            for m in messages {
                self.inbox_message(ui, t, m, &mut unused);
            }
            if !messages.is_empty() {
                ui.add_space(12.0);
            }
        });
        card_hit(ui, card.response.rect, ("inbox", channel.0, messages.first().map(|m| m.id.0)))
    }

    /// A mention laid out like a cozy chat message: 40 px avatar 16 px in, name
    /// (16 medium, role colour) and time (12) then the text (16/22) from 72 px.
    fn inbox_message(&self, ui: &mut Ui, t: &Theme, m: &Message, actions: &mut Vec<super::chat::UiAction>) {
        ui.add_space(2.0);
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
            ui.add_space(16.0);
            let (r, _) = ui.allocate_exact_size(vec2(40.0, 42.0), Sense::hover());
            paint_avatar(ui, Rect::from_min_size(r.min + vec2(0.0, 2.0), vec2(40.0, 40.0)), Some(super::avatar_uri(&m.author, 80, false)), m.display_name());
            ui.add_space(16.0);
            ui.vertical(|ui| {
                ui.set_width(ui.available_width() - 16.0);
                let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), 22.0), Sense::hover());
                let p = ui.painter_at(row);
                let name = p.text(pos2(row.left(), row.center().y), Align2::LEFT_CENTER, self.author_name(m), medium(16.0), self.name_color(m));
                p.text(pos2(name.right() + 4.0, row.center().y + 1.0), Align2::LEFT_CENTER, format_timestamp(&m.timestamp), medium(12.0), t.text_muted);
                if !m.content.is_empty() {
                    self.render_markdown_sized(ui, m, &m.content, 16.0, t.text_normal, actions);
                }
                // What it has instead of text, or files besides it.
                let rest = match m.attachments.len() {
                    _ if m.content.is_empty() => super::chat::system_text(m, &self.author_name(m)).or_else(|| m.gist()),
                    0 => None,
                    1 => Some("1 attachment".into()),
                    n => Some(format!("{n} attachments")),
                };
                if let Some(rest) = rest {
                    ui.add(egui::Label::new(RichText::new(rest).size(14.0).color(t.text_muted)).truncate().selectable(false));
                }
            });
        });
        ui.add_space(2.0);
    }
}

/// The whole card is one button.
fn card_hit(ui: &Ui, rect: Rect, id: impl std::hash::Hash) -> Response {
    ui.interact(rect, egui::Id::new(("inbox_hit", id)), Sense::click()).on_hover_cursor(CursorIcon::PointingHand)
}

/// A small button in a card's top right corner, `n` from the right. (Asked
/// after the card's own click, so that it comes first.)
fn card_button(ui: &Ui, t: &Theme, card: Rect, n: usize, glyph: &str, tip: &str, id: u64) -> Response {
    let r = Rect::from_center_size(card.right_top() + vec2(-28.0 - 34.0 * n as f32, 30.0), vec2(28.0, 28.0));
    let resp = ui.interact(r, egui::Id::new(("inbox_button", tip, id)), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
    ui.painter().rect_filled(r, 14.0, overlay(if resp.hovered() { 0.24 } else { 0.1 }));
    ui.painter().text(r.center(), Align2::CENTER_CENTER, glyph, icon_font(13.0), crate::ui::motion::tint(&resp, t.interactive_normal, t.header_primary));
    resp.on_hover_text(tip)
}

fn nothing_here(ui: &mut Ui, t: &Theme, title: &str, text: &str) {
    ui.add_space(24.0);
    ui.vertical_centered(|ui| {
        ui.label(bold(title).size(16.0).color(t.header_primary));
        ui.add_space(4.0);
        ui.label(RichText::new(text).size(14.0).color(t.text_muted));
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ids(list: &[Message]) -> Vec<u64> {
        list.iter().map(|m| m.id.0).collect()
    }

    #[test]
    fn a_preview_is_the_newest_unread_messages_in_reading_order() {
        let list = |ids: &[u64]| -> Vec<Message> { ids.iter().map(|i| Message { id: Id(*i), ..Default::default() }).collect() };
        assert_eq!(ids(&preview(list(&[50, 40, 30, 20, 10]), Some(Id(30)))), [40, 50]);
        assert_eq!(ids(&preview(list(&[50, 40, 30, 20, 10]), None)), [30, 40, 50]);
        // Read since: nothing to show.
        assert!(preview(list(&[50]), Some(Id(50))).is_empty());
    }

    #[test]
    fn saved_messages_are_found_by_text_author_and_channel() {
        let saved = SavedBookmark {
            message_id: 1,
            channel_id: 2,
            guild_id: None,
            channel_name: "rencord-dev".into(),
            author: "Ferris".into(),
            timestamp: String::new(),
            content: "Fearless Concurrency".into(),
        };
        for query in ["", "  ", "fearless", "FERRIS", "dev"] {
            assert!(found(&saved, query), "{query:?}");
        }
        assert!(!found(&saved, "python"));
    }
}
