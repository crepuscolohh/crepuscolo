//! What can be done to a message beyond replying to it: delete, pin, publish,
//! start a thread, take its embeds or reactions off, close its poll. The ones
//! that can't be undone, or that everyone sees, ask first (not with Shift
//! held), like Discord.

use crate::app::RustCord;
use crate::store::Store;
use crate::style::{bold, icon, icon_font};
use discord::model::{channel_kind, message_flags, permissions, Id, Message};
use eframe::egui::{self, pos2, vec2, Align2, Color32, FontId, Frame, Margin, Order, Rect, ScrollArea, Sense, Stroke};
use reqwest::Method;
use serde_json::json;

/// Something done to a message once you've confirmed it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Change {
    Pin,
    Unpin,
    Delete,
    Publish,
    RemoveEmbeds,
    RemoveReactions,
    EndPoll,
}

/// What you are to a message, and where it is.
#[derive(Clone, Copy, Debug, Default)]
pub struct Standing {
    pub mine: bool,
    /// You have Manage Messages there.
    pub moderates: bool,
    pub channel_kind: u8,
    /// You may start threads there.
    pub threads: bool,
}

/// Whether a thread can be started from `m`.
pub fn can_start_thread(m: &Message, you: Standing) -> bool {
    you.threads
        && matches!(you.channel_kind, channel_kind::GUILD_TEXT | channel_kind::GUILD_ANNOUNCEMENT)
        && m.flags & message_flags::HAS_THREAD == 0
        && written(m)
}

/// The name proposed for a thread started from a message: its first words.
pub fn thread_name(text: &str) -> String {
    const LONGEST: usize = 40;
    let mut name = String::new();
    for word in text.split_whitespace() {
        if name.is_empty() {
            name = word.chars().take(LONGEST).collect();
        } else if name.chars().count() + 1 + word.chars().count() <= LONGEST {
            name = format!("{name} {word}");
        } else {
            break;
        }
    }
    name
}

/// Whether you can edit `m`: what you wrote, not a poll, a voice message or
/// something you forwarded.
pub fn can_edit(m: &Message, you: Standing) -> bool {
    you.mine && written(m) && m.poll.is_none() && m.message_snapshots.is_empty() && m.flags & message_flags::VOICE_MESSAGE == 0
}

/// Written by someone (not "X joined the server").
fn written(m: &Message) -> bool {
    matches!(m.kind, 0 | 19 | 20 | 23)
}

/// What the message's menu offers to change, in its order.
pub fn offers(m: &Message, you: Standing) -> Vec<Change> {
    let yours = you.mine || you.moderates;
    let published = m.flags & (message_flags::CROSSPOSTED | message_flags::IS_CROSSPOST) != 0;
    let open_poll = m.poll.as_ref().is_some_and(|p| !super::compose_tools::poll_closed(p));
    [
        (Change::Publish, yours && you.channel_kind == channel_kind::GUILD_ANNOUNCEMENT && !published && written(m)),
        (Change::EndPoll, you.mine && open_poll),
        (Change::RemoveEmbeds, yours && !m.embeds.is_empty()),
        (Change::RemoveReactions, you.moderates && !m.reactions.is_empty()),
    ]
    .into_iter()
    .filter_map(|(change, offered)| offered.then_some(change))
    .collect()
}

impl Change {
    pub fn label(self) -> &'static str {
        match self {
            Change::Pin => "Pin Message",
            Change::Unpin => "Unpin Message",
            Change::Delete => "Delete Message",
            Change::Publish => "Publish Message",
            Change::RemoveEmbeds => "Remove All Embeds",
            Change::RemoveReactions => "Remove All Reactions",
            Change::EndPoll => "End Poll Now",
        }
    }

    pub fn icon(self) -> &'static str {
        match self {
            Change::Pin => icon::PIN,
            Change::Unpin => icon::UNPIN,
            Change::Publish => icon::ANNOUNCEMENT,
            Change::EndPoll => icon::CHECK,
            Change::Delete | Change::RemoveEmbeds | Change::RemoveReactions => icon::DELETE,
        }
    }

    /// Red in the menu and in the question.
    pub fn drastic(self) -> bool {
        !matches!(self, Change::Pin | Change::Publish | Change::EndPoll)
    }

    /// The question's title, its text and the button that says yes.
    fn question(self, place: &str) -> (&'static str, String, &'static str) {
        match self {
            Change::Pin => ("Pin It. Pin It Good.", format!("Hey, just double-checking that you want to pin this message to {place} for posterity and greatness?"), "Oh yeah. Pin it"),
            Change::Unpin => ("Unpin Message", "You sure you want to remove this pinned message?".into(), "Remove it please!"),
            Change::Delete => ("Delete Message", "Are you sure you want to delete this message?".into(), "Delete"),
            Change::Publish => ("Publish This Message?", format!("It will be sent to every channel following {place}, and can't be taken back from them all at once."), "Publish"),
            Change::RemoveEmbeds => ("Are you sure?", "This will remove all embeds on this message for everyone.".into(), "Remove All Embeds"),
            Change::RemoveReactions => ("Remove All Reactions", "This will remove everyone's reactions from this message.".into(), "Remove All"),
            Change::EndPoll => ("End Poll Now", "Nobody will be able to vote any more, and the results will be posted.".into(), "End Poll"),
        }
    }
}

/// A change waiting for you to confirm it.
pub struct MessageConfirm {
    pub message: Message,
    pub change: Change,
}

impl RustCord {
    /// What you are to `m`, where it was sent.
    pub fn standing(&self, m: &Message) -> Standing {
        let channel = self.store.channels.get(&m.channel_id);
        let has = |p: u64| {
            channel.and_then(|c| Some((c.guild_id?, self.store.channel_perms(c)))).is_some_and(|(guild, perms)| match perms {
                Some(perms) => perms & p != 0,
                None => self.store.has_perm(guild, p),
            })
        };
        Standing {
            mine: Some(m.author.id) == self.store.me_id(),
            moderates: has(permissions::MANAGE_MESSAGES),
            channel_kind: channel.map_or(0, |c| c.kind),
            threads: has(permissions::CREATE_PUBLIC_THREADS),
        }
    }

    /// Change `message` once you've confirmed it, like Discord — or at once
    /// with Shift held.
    pub fn ask_change(&mut self, message: Message, change: Change) {
        if self.ctx.input(|i| i.modifiers.shift) {
            self.change_message(message.channel_id, message.id, change);
        } else {
            self.message_confirm = Some(MessageConfirm { message, change });
        }
    }

    /// Change a message now. What everyone sees comes back from Discord.
    pub fn change_message(&mut self, channel: Id, msg: Id, change: Change) {
        let path = format!("/channels/{channel}/messages/{msg}");
        match change {
            Change::Pin | Change::Unpin => self.set_pinned(channel, msg, change == Change::Pin),
            Change::Delete => self.delete_message(channel, msg),
            Change::Publish => self.api("message:publish", Method::POST, format!("{path}/crosspost"), None),
            Change::RemoveEmbeds => {
                let flags = self.store.message(channel, msg).map_or(0, |m| m.flags);
                self.api("message:embeds", Method::PATCH, path, Some(json!({ "flags": flags | message_flags::SUPPRESS_EMBEDS })));
            }
            Change::RemoveReactions => self.api("message:reactions", Method::DELETE, format!("{path}/reactions"), None),
            Change::EndPoll => self.api("message:endpoll", Method::POST, format!("/channels/{channel}/polls/{msg}/expire"), None),
        }
    }

    /// Say so when Discord refused one of those changes.
    pub(super) fn message_actions_tick(&mut self) {
        for (tag, what) in [
            ("message:publish", "publish the message"),
            ("message:embeds", "remove the embeds"),
            ("message:reactions", "remove the reactions"),
            ("message:endpoll", "end the poll"),
        ] {
            match self.api_take(tag) {
                Some(Err(e)) => self.toast(format!("Couldn't {what}: {e}"), true),
                Some(Ok(_)) if tag == "message:publish" => self.toast("Message published.", false),
                _ => {}
            }
        }
    }

    /// The question before a change to a message: the message, Cancel and the
    /// deed. Enter confirms; Esc, ✕ or a click on the dimmed window cancels.
    pub(super) fn message_confirm_ui(&mut self, ctx: &egui::Context) {
        let Some(asked) = self.message_confirm.take() else { return };
        let t = self.theme.clone();
        let m = &asked.message;
        let place = match self.store.channels.get(&m.channel_id) {
            Some(c) if c.guild_id.is_some() => format!("#{}", Store::channel_label(c)),
            _ => "this conversation".into(),
        };
        let (title, subtitle, ok_label) = asked.change.question(&place);
        let ok_fill = if asked.change.drastic() { Color32::from_rgb(210, 45, 57) } else { crate::style::brand() };
        const W: f32 = 480.0;
        // The confirm button holds the keyboard focus: Enter presses it, and
        // the message box (which sends on Enter) doesn't have it meanwhile.
        let ok_id = egui::Id::new("message_confirm_ok");
        let mut cancel = ctx.input(|i| i.key_pressed(egui::Key::Escape));
        let mut confirm = ctx.memory(|mem| mem.has_focus(ok_id)) && ctx.input(|i| i.key_pressed(egui::Key::Enter));
        let mut actions = Vec::new();

        let screen = ctx.screen_rect();
        let dim = egui::Area::new(egui::Id::new("message_confirm_dim")).order(Order::Foreground).fixed_pos(screen.min).show(ctx, |ui| {
            let (_, r) = ui.allocate_exact_size(screen.size(), Sense::click());
            ui.painter().rect_filled(screen, 0.0, Color32::from_black_alpha(170));
            r.clicked()
        });
        // Above the pins popout it may have been opened from.
        ctx.move_to_top(dim.response.layer_id);
        let card = egui::Area::new(egui::Id::new("message_confirm")).order(Order::Foreground).anchor(Align2::CENTER_CENTER, vec2(0.0, 0.0)).show(ctx, |ui| {
            Frame::none()
                .fill(t.surface_high)
                .rounding(12.0)
                .stroke(Stroke::new(1.0_f32, t.border_subtle))
                .shadow(egui::epaint::Shadow { offset: vec2(0.0, 8.0), blur: 24.0, spread: 0.0, color: Color32::from_black_alpha(140) })
                .show(ui, |ui| {
                    ui.set_width(W);
                    ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
                    Frame::none().inner_margin(Margin { left: 24.0, right: 24.0, top: 16.0, bottom: 8.0 }).show(ui, |ui| {
                        ui.set_width(W - 48.0);
                        let top = ui.cursor().min;
                        ui.label(bold(title).size(20.0).color(t.header_primary));
                        let x = Rect::from_center_size(pos2(top.x + W - 48.0 - 10.0, top.y + 12.0), vec2(28.0, 28.0));
                        let xr = ui.interact(x, egui::Id::new("message_confirm_close"), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
                        ui.painter().rect_filled(x, 6.0, crate::ui::motion::tint(&xr, Color32::TRANSPARENT, t.bg_hover));
                        ui.painter().text(x.center(), Align2::CENTER_CENTER, icon::CLOSE, icon_font(14.0), crate::ui::motion::tint(&xr, t.interactive_normal, t.header_primary));
                        cancel |= xr.clicked();
                        ui.add_space(8.0);
                        let mut job = egui::text::LayoutJob::single_section(
                            subtitle,
                            egui::TextFormat { font_id: FontId::proportional(16.0), color: t.header_secondary, line_height: Some(20.0), ..Default::default() },
                        );
                        job.wrap.max_width = W - 48.0;
                        ui.label(job);
                    });
                    ui.add_space(8.0);
                    // The message, in a darker box (a long one scrolls).
                    ui.horizontal(|ui| {
                        ui.add_space(16.0);
                        Frame::none().fill(t.bg_tertiary).rounding(3.0).inner_margin(Margin::symmetric(12.0, 10.0)).show(ui, |ui| {
                            ui.set_width(W - 32.0 - 24.0);
                            ui.spacing_mut().item_spacing = vec2(8.0, 3.0);
                            ScrollArea::vertical().id_salt("message_confirm_preview").max_height(240.0).min_scrolled_height(240.0).show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                self.message_card_body(ui, m, &mut actions);
                            });
                        });
                    });
                    Frame::none().inner_margin(Margin { left: 24.0, right: 24.0, top: 16.0, bottom: 24.0 }).show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 8.0;
                            let size = vec2((W - 48.0 - 8.0) / 2.0, 40.0);
                            let (r, resp) = ui.allocate_exact_size(size, Sense::click());
                            let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
                            ui.painter().rect_filled(r, 8.0, crate::style::overlay(if resp.hovered() { 0.2 } else { 0.12 }));
                            ui.painter().text(r.center(), Align2::CENTER_CENTER, "Cancel", crate::style::medium(16.0), t.header_primary);
                            cancel |= resp.clicked();
                            let (r, _) = ui.allocate_exact_size(size, Sense::hover());
                            let resp = ui.interact(r, ok_id, Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
                            ui.painter().rect_filled(r, 8.0, if resp.hovered() { ok_fill.lerp_to_gamma(Color32::BLACK, 0.12) } else { ok_fill });
                            ui.painter().text(r.center(), Align2::CENTER_CENTER, ok_label, crate::style::medium(16.0), Color32::WHITE);
                            confirm |= resp.clicked();
                        });
                    });
                });
        });
        // Right above the dim, whichever was pressed last.
        ctx.set_sublayer(dim.response.layer_id, card.response.layer_id);
        cancel |= dim.inner;
        for a in actions {
            self.apply_action(a);
        }
        if confirm {
            ctx.memory_mut(|mem| mem.surrender_focus(ok_id));
            self.change_message(m.channel_id, m.id, asked.change);
        } else if cancel {
            ctx.memory_mut(|mem| mem.surrender_focus(ok_id));
        } else {
            ctx.memory_mut(|mem| mem.request_focus(ok_id));
            self.message_confirm = Some(asked);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use discord::model::{Embed, Poll, PollResults, Reaction};

    const MINE: Standing = Standing { mine: true, moderates: false, channel_kind: channel_kind::GUILD_TEXT, threads: true };
    const MOD: Standing = Standing { mine: false, moderates: true, ..MINE };
    const READER: Standing = Standing { mine: false, ..MINE };

    #[test]
    fn the_menu_offers_what_you_may_do() {
        let plain = Message::default();
        assert_eq!(offers(&plain, MINE), []);
        let busy = Message {
            embeds: vec![Embed::default()],
            reactions: vec![Reaction { count: 1, ..Default::default() }],
            poll: Some(Poll::default()),
            ..Default::default()
        };
        assert_eq!(offers(&busy, READER), []);
        // Only who made a poll can close it; reactions are a moderator's to clear.
        assert_eq!(offers(&busy, MINE), [Change::EndPoll, Change::RemoveEmbeds]);
        assert_eq!(offers(&busy, MOD), [Change::RemoveEmbeds, Change::RemoveReactions]);
        let closed = Message { poll: Some(Poll { results: Some(PollResults { is_finalized: true, ..Default::default() }), ..Default::default() }), ..Default::default() };
        assert_eq!(offers(&closed, MINE), []);
    }

    #[test]
    fn announcements_are_published_once() {
        let news = |s: Standing| Standing { channel_kind: channel_kind::GUILD_ANNOUNCEMENT, ..s };
        let m = Message::default();
        assert_eq!(offers(&m, news(MINE)), [Change::Publish]);
        assert_eq!(offers(&m, news(MOD)), [Change::Publish]);
        assert_eq!(offers(&m, news(READER)), []);
        for flags in [message_flags::CROSSPOSTED, message_flags::IS_CROSSPOST] {
            assert_eq!(offers(&Message { flags, ..Default::default() }, news(MINE)), []);
        }
        // ("X pinned a message" isn't something to publish.)
        assert_eq!(offers(&Message { kind: 6, ..Default::default() }, news(MOD)), []);
    }

    #[test]
    fn only_your_written_messages_are_edited() {
        let m = Message { content: "hi".into(), ..Default::default() };
        assert!(can_edit(&m, MINE));
        assert!(!can_edit(&m, MOD));
        let fixed = [
            Message { poll: Some(Poll::default()), ..Default::default() },
            Message { flags: message_flags::VOICE_MESSAGE, ..Default::default() },
            Message { message_snapshots: vec![Default::default()], ..Default::default() },
            Message { kind: 7, ..Default::default() },
        ];
        for m in fixed {
            assert!(!can_edit(&m, MINE));
        }
    }

    #[test]
    fn a_thread_is_named_after_the_first_words() {
        assert_eq!(thread_name("  Meetup\nnotes "), "Meetup notes");
        assert_eq!(thread_name("Meetup notes are up, publish them when you're ready"), "Meetup notes are up, publish them when");
        // One endless word is cut, whole characters at a time.
        assert_eq!(thread_name(&"è".repeat(60)), "è".repeat(40));
        assert_eq!(thread_name(""), "");
    }

    #[test]
    fn a_message_starts_one_thread() {
        let m = Message::default();
        assert!(can_start_thread(&m, MINE));
        assert!(!can_start_thread(&m, Standing { threads: false, ..MINE }));
        assert!(!can_start_thread(&Message { flags: message_flags::HAS_THREAD, ..Default::default() }, MINE));
        // Not in a thread, a DM or a voice channel's chat.
        for kind in [channel_kind::PUBLIC_THREAD, channel_kind::DM, channel_kind::GUILD_VOICE] {
            assert!(!can_start_thread(&m, Standing { channel_kind: kind, ..MINE }));
        }
        assert!(!can_start_thread(&Message { kind: 6, ..Default::default() }, MINE));
    }
}
