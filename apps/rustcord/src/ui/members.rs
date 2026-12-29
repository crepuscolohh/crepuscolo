//! Right-hand panels: member list (live), search results; pinned popout.

use super::message_actions::Change;
use super::{format_timestamp, paint_avatar, paint_status_dot};
use crate::app::RustCord;
use crate::store::{ListItem, Store};
use crate::style::{bold, icon, icon_font};
use discord::model::{Id, Message, User};
use eframe::egui::{
    self, pos2, vec2, Align2, Color32, FontId, Frame, Margin, Order, Rect, RichText, ScrollArea, Sense, Stroke, Ui,
};

/// The boost gem's pink (Discord's GUILD_BOOSTING_PINK).
const BOOST_PINK: Color32 = Color32::from_rgb(0xff, 0x73, 0xfa);

fn rgb(c: u32) -> Color32 {
    Color32::from_rgb((c >> 16) as u8, (c >> 8) as u8, c as u8)
}

impl RustCord {
    pub fn member_list_ui(&mut self, ui: &mut Ui) {
        let t = self.theme.clone();
        let Some(ch) = self.current_channel else { return };
        let Some((gid, list_id)) = self.store.list_id_for(ch) else { return };
        // Borrowed, not cloned: this runs every frame.
        let roles: &[discord::model::Role] = self.store.guilds.get(&gid).map(|g| g.guild.roles.as_slice()).unwrap_or(&[]);
        let role_name = |id: &str| -> String {
            match id {
                "online" => "Online".into(),
                "offline" => "Offline".into(),
                other => roles.iter().find(|r| r.id.to_string() == other).map(|r| r.name.clone()).unwrap_or_else(|| other.into()),
            }
        };
        let name_color = |member_roles: &[Id]| -> Color32 {
            roles
                .iter()
                .filter(|r| r.color != 0 && member_roles.contains(&r.id))
                .max_by_key(|r| r.position)
                .map(|r| rgb(r.color))
                // (Accessibility → Role Colours: only "in names" colours the list.)
                .filter(|_| super::ROLE_COLORS.load(std::sync::atomic::Ordering::Relaxed) == 0)
                .unwrap_or(t.interactive_normal)
        };

        let list = self.store.member_lists.get(&(gid, list_id));
        let crowned = self.store.crowned_owner(gid);
        let mut open: Option<(User, egui::Pos2)> = None;
        // Right-click: the member menu (moderation.rs).
        let mut menu: Option<(User, egui::Pos2)> = None;
        let mut need_more = false;
        let mut loaded_items = 0;
        ScrollArea::vertical().id_salt(("members", ch.0)).auto_shrink([false, false]).show(ui, |ui| {
            // MemberCount plugin: display live Online & Total member counts at top.
            if let Some(mc) = self.rencord.enabled("MemberCount") {
                let show_online = mc.settings.bool("showOnline");
                let show_total = mc.settings.bool("showTotal");
                if show_online || show_total {
                    let total = list.map(|l| l.member_count as u64).unwrap_or(0);
                    let online: u64 = list
                        .map(|l| {
                            l.group_counts
                                .iter()
                                .filter(|(k, _)| k.as_str() != "offline")
                                .map(|(_, v)| *v as u64)
                                .sum()
                        })
                        .unwrap_or(0);
                    let mut parts = Vec::new();
                    if show_online {
                        parts.push(format!("{online} online"));
                    }
                    if show_total && total > 0 {
                        parts.push(format!("{total} members"));
                    }
                    if !parts.is_empty() {
                        ui.add_space(10.0);
                        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 20.0), Sense::hover());
                        ui.painter().text(
                            pos2(r.left() + 16.0, r.center().y),
                            Align2::LEFT_CENTER,
                            parts.join(", "),
                            crate::style::medium(12.0),
                            t.text_muted,
                        );
                    }
                }
            }
            // Discord: rows exactly 44 px apart, each group heading 20 px below.
            ui.spacing_mut().item_spacing.y = 0.0;
            let Some(list) = list else {
                ui.add_space(30.0);
                ui.vertical_centered(|ui| {
                    ui.spinner();
                });
                return;
            };
            let mut offline = false;
            for item in list.items.iter() {
                match item {
                    Some(ListItem::Group { id, count }) => {
                        offline = id == "offline";
                        // The real size comes from the update's `groups` list.
                        let count = list.group_counts.get(id).copied().unwrap_or(*count);
                        // "Bot Developer — 1": 14 px medium, 16 px in.
                        ui.add_space(20.0);
                        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 18.0), Sense::hover());
                        let p = ui.painter_at(r.with_max_x(r.right() - 8.0));
                        p.text(pos2(r.left() + 16.0, r.center().y), Align2::LEFT_CENTER, format!("{}  {}", role_name(id), count), crate::style::medium(14.0), t.channel_default);
                        ui.add_space(4.0);
                    }
                    Some(ListItem::Member { user, nick, roles: member_roles, presence, boosting_since, .. }) => {
                        let styled = self.user_in(user, Some(gid));
                        let user: &discord::model::User = &styled;
                        let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), super::dense(44.0)), Sense::click());
                        let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
                        if !ui.is_rect_visible(rect) {
                            continue;
                        }
                        let inner = rect.shrink2(vec2(8.0, 1.0));
                        // Nameplate under the row; filled in once the name's width is known.
                        let plate_slot = ui.painter().add(egui::Shape::Noop);
                        ui.painter().rect_filled(inner, 6.0, crate::ui::motion::mix(Color32::TRANSPARENT, t.bg_hover, crate::ui::motion::lit_if(&resp, resp.hovered())));
                        if super::pressed(&resp) {
                            self.profiles_wanted.borrow_mut().push((user.id, Some(gid)));
                        }
                        // Discord: an offline member's whole row (avatar, name, tags)
                        // is drawn at 30 % opacity, back to full while hovered.
                        let dim = offline && !resp.hovered();
                        let opacity = ui.opacity();
                        if dim {
                            ui.multiply_opacity(0.3);
                        }
                        let av = Rect::from_center_size(pos2(inner.left() + 24.0, inner.center().y), vec2(32.0, 32.0));
                        let name = nick.clone().unwrap_or_else(|| user.display_name().to_string());
                        paint_avatar(ui, av, Some(super::avatar_uri(user, 64, resp.hovered())), &name);
                        if let Some(deco) = super::decoration_uri(user, resp.hovered()) {
                            egui::Image::new(deco).paint_at(ui, av.expand(av.width() * 0.1));
                        }
                        if !dim {
                            paint_status_dot(ui, av.right_bottom() - vec2(3.0, 3.0), 5.0, if presence.on_mobile() { "mobile" } else { &presence.status }, crate::ui::motion::tint(&resp, t.bg_primary, t.bg_hover));
                        }
                        let sub = super::SubLine::of(presence);
                        let painter = ui.painter_at(inner.with_max_x(inner.right() - 4.0));
                        let font = super::name_font(user, crate::style::medium(16.0));
                        let has_role_color = self.store.role_color(Some(gid), member_roles).is_some();
                        let style_color = super::name_style_colors(user).and_then(|c| c.first().copied()).map(|c| Color32::from_rgb((c >> 16) as u8, (c >> 8) as u8, c as u8));
                        let color = if has_role_color { name_color(member_roles) } else { style_color.unwrap_or_else(|| name_color(member_roles)) };
                        let y = if sub.is_some() { inner.center().y - 8.0 } else { inner.center().y };
                        let marks = if crowned == Some(user.id) { 18.0 } else { 0.0 } + if boosting_since.is_some() { 17.0 } else { 0.0 };
                        let galley = super::member_name(ui, &painter, user, name, font, color, inner.right() - av.right() - 16.0, marks, &t);
                        let name_w = galley.size().x;
                        painter.galley(pos2(av.right() + 12.0, y - galley.size().y / 2.0), galley, color);
                        if !dim {
                            let shapes = super::nameplate_shapes(ui, inner, 6.0, user, super::Plate::MemberList, resp.hovered(), false, Some(av.right() + 12.0 + name_w));
                            ui.painter().set(plate_slot, egui::Shape::Vec(shapes));
                        }
                        // After the name, as Discord orders them: the server tag,
                        // then the APP tag, the owner's crown and the boost gem.
                        let mut x = av.right() + 12.0 + name_w;
                        if let Some((tag, badge)) = user.server_tag() {
                            x += 4.0 + super::paint_tag_chip(ui, &painter, x + 4.0, y, &tag, badge.as_deref(), &t);
                        }
                        if let Some(right) = super::paint_bot_badge(&painter, x + 4.0, y, user, &t) {
                            x = right;
                        }
                        if crowned == Some(user.id) {
                            let crown = Rect::from_min_size(pos2(x + 4.0, y - 7.0), vec2(14.0, 14.0));
                            painter.text(crown.center(), Align2::CENTER_CENTER, icon::CROWN, icon_font(14.0), super::group_dm::CROWN);
                            if ui.rect_contains_pointer(crown) {
                                resp.clone().on_hover_text("Server Owner");
                            }
                            x = crown.right();
                        }
                        if let Some(since) = boosting_since {
                            let gem = Rect::from_min_size(pos2(x + 3.0, y - 6.0), vec2(14.0, 14.0));
                            painter.text(gem.center(), Align2::CENTER_CENTER, icon::BOOST, icon_font(14.0), BOOST_PINK);
                            if ui.rect_contains_pointer(gem) {
                                let date = chrono::DateTime::parse_from_rfc3339(since).map(|d| super::popups::long_date(d.timestamp_millis() as u64)).unwrap_or_default();
                                resp.clone().on_hover_text(format!("Server boosting since {date}"));
                            }
                        }
                        if let Some(sub) = &sub {
                            sub.paint(ui, &painter, pos2(av.right() + 12.0, inner.center().y + 9.0), t.text_muted);
                        }
                        ui.set_opacity(opacity);
                        if resp.clicked() {
                            open = Some((user.clone(), rect.left_top()));
                        }
                        if resp.secondary_clicked() {
                            menu = Some((user.clone(), resp.interact_pointer_pos().unwrap_or(rect.center())));
                        }
                    }
                    None => {
                        // Not loaded yet (outside the subscribed range).
                        ui.allocate_exact_size(vec2(ui.available_width(), super::dense(44.0)), Sense::hover());
                    }
                }
            }
            // Near the end of what RustCord has: ask Discord for the next 100.
            let loaded = list.items.len();
            loaded_items = loaded;
            let total = (list.member_count as usize).max(loaded);
            if loaded > 0 && loaded < total && ui.is_rect_visible(Rect::from_min_size(ui.cursor().min, vec2(1.0, 1.0))) {
                need_more = true;
            }
            ui.add_space(super::USER_PANEL_SPACE / 2.0);
        });
        // Only once the windows RustCord asked for are full: in a private channel
        // Discord's member_count is the whole server's, so "fewer than the
        // total" stayed true and this asked for a window more every frame —
        // and Discord ends the session (4002) when a subscription has more
        // ranges than it accepts, then again after every reconnect.
        if need_more {
            let w = self.member_windows.entry(ch).or_insert(1);
            if *w < crate::backend::MAX_MEMBER_WINDOWS && loaded_items >= *w * 100 {
                *w += 1;
                self.subscribe_members(ch);
            }
        }
        if let Some((user, at)) = open {
            self.open_profile(user, Some(gid), at - vec2(352.0, 0.0));
        }
        if let Some((user, at)) = menu {
            self.open_member_menu(gid, user, at);
        }
    }

    /// The header's Threads popout: the channel's active threads (click one to
    /// open it) and a Create button, like Discord's.
    pub fn threads_popout_ui(&mut self, ctx: &egui::Context) {
        let Some((ch, anchor, opened)) = self.threads_popout else { return };
        let t = self.theme.clone();
        let mut close = ctx.input(|i| i.key_pressed(egui::Key::Escape)) || self.current_channel != Some(ch);
        // Newest first (thread ids are their creation time).
        let mut threads: Vec<(Id, String)> = self
            .store
            .channels
            .values()
            .filter(|c| c.parent_id == Some(ch) && discord::model::channel_kind::is_thread(c.kind) && !c.archived())
            .map(|c| (c.id, Store::channel_label(c)))
            .collect();
        threads.sort_by(|a, b| b.0.cmp(&a.0));
        // The closed ones, last active first, asked of Discord as it opens.
        let tag = format!("threads:closed:{ch}:{opened}");
        self.api_get_once(&tag, format!("/channels/{ch}/threads/search?archived=true&sort_by=last_message_time&sort_order=desc&limit=25&offset=0"));
        let closed: Vec<serde_json::Value> = match self.api_result(&tag) {
            Some(Ok(v)) => v["threads"].as_array().cloned().unwrap_or_default(),
            _ => Vec::new(),
        };
        let closed: Vec<(Id, String, serde_json::Value)> = closed
            .into_iter()
            .filter_map(|v| Some((Id::from_value(&v["id"])?, v["name"].as_str().unwrap_or_default().to_string(), v)))
            // (Reopened since: it's among the active ones.)
            .filter(|(id, ..)| !threads.iter().any(|(t, _)| t == id))
            .collect();
        let (mut open, mut create, mut menu) = (None, false, None);
        let area = egui::Area::new(egui::Id::new("threads_popout"))
            .order(Order::Foreground)
            .pivot(Align2::RIGHT_TOP)
            .fixed_pos(anchor)
            .constrain(true)
            .show(ctx, |ui| {
                Frame::none()
                    .fill(t.bg_floating)
                    .rounding(crate::style::MENU_ROUND)
                    .stroke(Stroke::new(1.0_f32, t.border_subtle))
                    .shadow(egui::epaint::Shadow { offset: vec2(0.0, 8.0), blur: 24.0, spread: 0.0, color: Color32::from_black_alpha(140) })
                    .show(ui, |ui| {
                        ui.set_width(440.0);
                        Frame::none().inner_margin(Margin::symmetric(16.0, 12.0)).show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.label(RichText::new(icon::THREADS).font(icon_font(16.0)).color(t.interactive_normal));
                                ui.label(bold("Threads").size(16.0).color(t.header_primary));
                                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                    let b = egui::Button::new(bold("Create").size(14.0).color(Color32::WHITE)).fill(t.accent).rounding(8.0).min_size(vec2(64.0, 28.0));
                                    create = ui.add(b).on_hover_cursor(egui::CursorIcon::PointingHand).clicked();
                                });
                            });
                        });
                        ui.painter().hline(ui.max_rect().x_range(), ui.cursor().top(), Stroke::new(1.0_f32, t.border_subtle));
                        ScrollArea::vertical().max_height(420.0).min_scrolled_height(420.0).show(ui, |ui| {
                            Frame::none().inner_margin(12.0).show(ui, |ui| {
                                ui.set_width(416.0);
                                if threads.is_empty() && closed.is_empty() {
                                    ui.add_space(24.0);
                                    ui.vertical_centered(|ui| {
                                        ui.label(bold("There are no active threads.").size(16.0).color(t.header_primary));
                                        ui.add_space(4.0);
                                        ui.label(RichText::new("Stay focused on a conversation with a thread: a temporary text channel.").size(14.0).color(t.text_muted));
                                    });
                                    ui.add_space(24.0);
                                    return;
                                }
                                let mut row = |ui: &mut Ui, id: Id, name: &str| {
                                    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), super::dense(44.0)), Sense::click());
                                    let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
                                    ui.painter().rect(r, 8.0, crate::ui::motion::tint(&resp, t.bg_primary, t.bg_hover), Stroke::new(1.0_f32, t.border_subtle));
                                    super::paint_icon(ui.painter(), Rect::from_center_size(pos2(r.left() + 22.0, r.center().y), vec2(20.0, 20.0)), icon::THREAD, t.channel_default);
                                    let clip = ui.painter().with_clip_rect(r.shrink2(vec2(12.0, 0.0)));
                                    clip.text(pos2(r.left() + 42.0, r.center().y), Align2::LEFT_CENTER, name, crate::style::medium(16.0), t.header_primary);
                                    if resp.clicked() {
                                        open = Some(id);
                                    } else if resp.secondary_clicked() {
                                        menu = resp.interact_pointer_pos().map(|p| (id, p));
                                    }
                                    ui.add_space(8.0);
                                };
                                let title = |ui: &mut Ui, n: usize, what: &str| {
                                    ui.label(bold(format!("{n} {what} Thread{}", if n == 1 { "" } else { "s" })).size(12.0).color(t.text_muted));
                                    ui.add_space(6.0);
                                };
                                if !threads.is_empty() {
                                    title(ui, threads.len(), "Active");
                                    for (id, name) in &threads {
                                        row(ui, *id, name);
                                    }
                                }
                                if !closed.is_empty() {
                                    if !threads.is_empty() {
                                        ui.add_space(8.0);
                                    }
                                    title(ui, closed.len(), "Closed");
                                    for (id, name, _) in &closed {
                                        row(ui, *id, name);
                                    }
                                }
                            });
                        });
                    });
            });
        // A closed one isn't among the known channels until it's opened.
        if let Some(id) = open.or(menu.map(|(id, _)| id)) {
            if let Some((_, _, v)) = closed.iter().find(|(c, ..)| *c == id) {
                self.store.upsert_channel(v);
            }
        }
        if let Some((id, at)) = menu {
            self.open_channel_menu(id, at);
            close = true;
        }
        if let Some(id) = open {
            self.select_channel(Some(id));
            close = true;
        }
        if create {
            self.compose.new_thread = Some(crate::features::ThreadDraft { channel: ch, ..Default::default() });
            close = true;
        }
        // (The click on the header button that opened it is "elsewhere" too.)
        if area.response.clicked_elsewhere() && ctx.cumulative_pass_nr() > opened + 1 {
            close = true;
        }
        if close {
            self.threads_popout = None;
        }
    }

    /// Pinned messages popout under the header's pin button, and the
    /// question about a message ("pin this?") on top of everything.
    pub fn pins_popout(&mut self, ctx: &egui::Context) {
        self.pins_list_ui(ctx);
        self.message_confirm_ui(ctx);
    }

    /// Open the pins popout for `ch` under the header's pin button (the
    /// header leaves the button's rect in egui's temp data) and load its pins.
    pub(super) fn open_pins(&mut self, ch: Id) {
        let button: Option<Rect> = self.ctx.data(|d| d.get_temp(pins_button_id()));
        let at = button.map(pins_anchor).unwrap_or_else(|| {
            let s = self.ctx.screen_rect();
            pos2(s.right() - 8.0, s.top() + super::HEADER + 40.0)
        });
        self.pins = Some((ch, at, None));
        self.pins_opened = self.ctx.cumulative_pass_nr();
        self.backend.send(crate::backend::Command::FetchPins(ch));
    }

    /// Discord's pins popout: 420 wide, at most 80 % of the window tall; each
    /// pin a card with the message laid out as in the chat, "Jump" (and ✕ to
    /// unpin, if you may) at its top right while hovered.
    fn pins_list_ui(&mut self, ctx: &egui::Context) {
        let Some((ch, anchor, result)) = self.pins.clone() else { return };
        let t = self.theme.clone();
        // While the question is up, its clicks and keys aren't the popout's.
        let asking = self.message_confirm.is_some();
        // Follows the button when the window is resized.
        let anchor = ctx.data(|d| d.get_temp::<Rect>(pins_button_id())).map_or(anchor, pins_anchor);
        let can_unpin = self.can_pin(ch);
        let in_dm = self.store.channels.get(&ch).is_some_and(|c| c.guild_id.is_none());
        // (56: the header above the list.)
        let max_h = (ctx.screen_rect().height() * 0.8 - 56.0).max(120.0);
        let mut close = !asking && ctx.input(|i| i.key_pressed(egui::Key::Escape));
        let mut actions = Vec::new();
        let mut jump: Option<(Id, Id)> = None;
        let mut unpin: Option<Message> = None;
        let area = egui::Area::new(egui::Id::new("pins_popout"))
            .order(Order::Foreground)
            .pivot(Align2::RIGHT_TOP)
            .fixed_pos(anchor)
            .constrain(true)
            .show(ctx, |ui| {
                Frame::none()
                    .fill(t.bg_floating)
                    .rounding(crate::style::MENU_ROUND)
                    // Discord: no border, a ring of white at 8 %.
                    .stroke(Stroke::new(1.0_f32, crate::style::rgba(255, 255, 255, 20)))
                    .shadow(egui::epaint::Shadow { offset: vec2(0.0, 12.0), blur: 24.0, spread: 0.0, color: Color32::from_black_alpha(61) })
                    .show(ui, |ui| {
                        ui.set_width(PINS_W);
                        ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
                        Frame::none().inner_margin(16.0).show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 8.0;
                                let (r, _) = ui.allocate_exact_size(vec2(24.0, 24.0), Sense::hover());
                                super::paint_icon(ui.painter(), r, icon::PIN, t.interactive_normal);
                                ui.label(bold("Pinned Messages").size(20.0).color(t.header_primary));
                            });
                        });
                        match &result {
                            None => {
                                ui.add_space(40.0);
                                ui.vertical_centered(|ui| ui.spinner());
                                ui.add_space(40.0);
                            }
                            Some(Err(e)) => {
                                Frame::none().inner_margin(Margin { left: 16.0, right: 16.0, top: 0.0, bottom: 16.0 }).show(ui, |ui| {
                                    ui.add(egui::Label::new(RichText::new(e).size(14.0).color(t.danger)).wrap());
                                });
                            }
                            Some(Ok(list)) if list.is_empty() => pins_empty(ui, &t, in_dm),
                            Some(Ok(list)) => {
                                // (min_scrolled_height: the popout's own remembered
                                // size must not keep a long list short.)
                                ScrollArea::vertical().max_height(max_h).min_scrolled_height(max_h).show(ui, |ui| {
                                    ui.add_space(8.0);
                                    for m in list {
                                        let card = ui
                                            .horizontal_top(|ui| {
                                                ui.add_space(8.0);
                                                self.pin_card(ui, m, &mut actions)
                                            })
                                            .inner;
                                        if !asking && ui.rect_contains_pointer(card) {
                                            let mut right = card.right() - 8.0;
                                            if can_unpin {
                                                let r = Rect::from_min_size(pos2(right - 32.0, card.top() + 8.0), vec2(32.0, 32.0));
                                                if card_button(ui, &t, r, ("pin_remove", m.id.0), None) {
                                                    unpin = Some(m.clone());
                                                }
                                                right = r.left() - 4.0;
                                            }
                                            let r = Rect::from_min_size(pos2(right - 60.0, card.top() + 8.0), vec2(60.0, 32.0));
                                            if card_button(ui, &t, r, ("pin_jump", m.id.0), Some("Jump")) {
                                                jump = Some((m.channel_id, m.id));
                                            }
                                        }
                                        ui.add_space(8.0);
                                    }
                                });
                            }
                        }
                    });
            });
        for a in actions {
            self.apply_action(a);
        }
        if let Some((c, msg)) = jump {
            self.pins = None;
            self.jump_to(c, msg);
            return;
        }
        if let Some(m) = unpin {
            self.ask_change(m, Change::Unpin);
            return;
        }
        // The click on the pin button that opened it is "elsewhere" too.
        if !asking && area.response.clicked_elsewhere() && ctx.cumulative_pass_nr() > self.pins_opened + 1 {
            close = true;
        }
        if close && self.pins.as_ref().is_some_and(|p| p.0 == ch) {
            self.pins = None;
        }
    }

    /// One pin: Discord's lighter card, 400 wide, with the message laid out
    /// as in the chat (avatar, name, time, text, attachments, embeds) in a
    /// 312 px column. Returns the card's rect.
    fn pin_card(&self, ui: &mut Ui, m: &Message, actions: &mut Vec<super::chat::UiAction>) -> Rect {
        let t = &self.theme;
        Frame::none()
            .fill(t.surface_high)
            .rounding(crate::style::MENU_ROUND)
            .stroke(Stroke::new(1.0_f32, t.border_subtle))
            .inner_margin(16.0)
            .show(ui, |ui| {
                ui.set_width(PIN_CARD_W - 32.0);
                ui.horizontal_top(|ui| {
                    ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
                    // Discord: the avatar sits 2 px below the text's top.
                    let (r, _) = ui.allocate_exact_size(vec2(40.0, 42.0), Sense::hover());
                    let av = Rect::from_min_size(r.min + vec2(0.0, 2.0), vec2(40.0, 40.0));
                    paint_avatar(ui, av, Some(super::avatar_uri(&m.author, 80, false)), m.display_name());
                    if let Some(deco) = super::decoration_uri(&m.author, false) {
                        egui::Image::new(deco).paint_at(ui, av.expand(av.width() * 0.1));
                    }
                    ui.add_space(16.0);
                    ui.vertical(|ui| {
                        ui.set_width(PIN_TEXT_W);
                        // An embed or player wider than the column is cut at
                        // the card's padding rather than drawn over its edge.
                        let left = ui.max_rect().left();
                        let mut clip = ui.clip_rect();
                        clip.min.x = clip.min.x.max(left);
                        clip.max.x = clip.max.x.min(left + PIN_TEXT_W);
                        ui.set_clip_rect(clip);
                        ui.spacing_mut().item_spacing = vec2(8.0, 3.0);
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 6.0;
                            let name_font = self.author_font(m, crate::style::medium(16.0));
                            ui.label(RichText::new(self.author_name(m)).font(name_font).color(self.name_color(m)));
                            if let Some((tag, badge)) = m.author.server_tag() {
                                if let (Some(pos), Some(guild)) = (self.tag_chip(ui, &tag, badge), m.author.server_tag_guild()) {
                                    actions.push(super::chat::UiAction::OpenTag { guild, pos });
                                }
                            }
                            super::bot_badge(ui, t, &m.author);
                            ui.add_space(2.0);
                            ui.label(RichText::new(format_timestamp(&m.timestamp)).font(crate::style::medium(12.0)).color(t.text_muted));
                        });
                        // The chat's 22 px header line.
                        ui.add_space(-2.0);
                        if !m.content.is_empty() && !super::chat::link_only_media(m) {
                            self.render_markdown_sized(ui, m, &m.content, 16.0, t.text_normal, actions);
                        }
                        self.attachments_ui(ui, &m.attachments, actions);
                        self.embeds_ui(ui, m, actions);
                    });
                });
            })
            .response
            .rect
    }

    /// Discord's pin notice: "**X** pinned **a message** to this channel.
    /// See all **pinned messages**." — the first link jumps to the pinned
    /// message, the second opens the pins popout.
    pub(super) fn pin_notice(&self, ui: &mut Ui, m: &Message, actions: &mut Vec<super::chat::UiAction>) {
        use super::chat::UiAction;
        let t = &self.theme;
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            let plain = |ui: &mut Ui, s: &str| {
                ui.label(RichText::new(s).size(16.0).color(t.text_muted));
            };
            ui.label(RichText::new(self.author_name(m)).font(self.author_font(m, crate::style::medium(16.0))).color(self.name_color(m)));
            plain(ui, " pinned ");
            match m.message_reference.as_ref().and_then(|r| r.message_id) {
                Some(pinned) => {
                    if notice_link(ui, t, egui::Id::new(("pin_notice_msg", m.id.0)), "a message") {
                        actions.push(UiAction::JumpTo { channel: m.channel_id, msg: pinned });
                    }
                }
                // (Nothing to jump to.)
                None => {
                    ui.label(RichText::new("a message").font(crate::style::medium(16.0)).color(t.header_primary));
                }
            }
            plain(ui, " to this channel. See all ");
            if notice_link(ui, t, egui::Id::new(("pin_notice_all", m.id.0)), "pinned messages") {
                actions.push(UiAction::OpenPins(m.channel_id));
            }
            plain(ui, ".");
            ui.add_space(4.0);
            ui.label(RichText::new(format_timestamp(&m.timestamp)).font(crate::style::medium(12.0)).color(t.text_muted));
        });
    }

    /// Compact message preview used by pins and search results.
    fn message_card(&self, ui: &mut Ui, m: &Message, actions: &mut Vec<super::chat::UiAction>) -> egui::Response {
        let t = &self.theme;
        Frame::none()
            .fill(t.bg_primary)
            .rounding(8.0)
            .stroke(Stroke::new(1.0_f32, t.border_subtle))
            .inner_margin(12.0)
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                self.message_card_body(ui, m, actions);
            })
            .response
    }

    /// What's inside a [`message_card`] (also the pin question's preview).
    pub(super) fn message_card_body(&self, ui: &mut Ui, m: &Message, actions: &mut Vec<super::chat::UiAction>) {
        let t = &self.theme;
        ui.horizontal_top(|ui| {
            let (r, _) = ui.allocate_exact_size(vec2(32.0, 32.0), Sense::hover());
            paint_avatar(ui, r, Some(m.author.avatar_or_default(64)), m.display_name());
            ui.add_space(8.0);
            ui.vertical(|ui| {
                ui.horizontal(|ui| {
                    ui.label(bold(self.author_name(m)).size(15.0).color(t.header_primary));
                    ui.label(RichText::new(format_timestamp(&m.timestamp)).size(11.5).color(t.text_muted));
                });
                if !m.content.is_empty() {
                    self.render_markdown_sized(ui, m, &m.content, 14.0, t.text_normal, actions);
                }
                let files = m.attachments.len();
                let also = match files {
                    // Nothing but a picture, a poll, a sticker…: say so.
                    _ if m.content.is_empty() => m.gist(),
                    0 => None,
                    1 => Some("1 attachment".into()),
                    _ => Some(format!("{files} attachments")),
                };
                if let Some(also) = also {
                    ui.label(RichText::new(also).size(13.0).color(t.text_muted));
                }
            });
        });
    }

    /// Search results panel (replaces the member list while open).
    pub fn search_panel(&mut self, ui: &mut Ui) {
        let t = self.theme.clone();
        let Some((query, result)) = self.search.clone() else { return };
        let mut close = false;
        let mut goto: Option<(Id, Id)> = None;
        let mut actions = Vec::new();
        Frame::none().inner_margin(Margin::symmetric(16.0, 10.0)).show(ui, |ui| {
            ui.horizontal(|ui| {
                let label = match &result {
                    Some(Ok((total, _))) => format!("{total} Results"),
                    Some(Err(_)) => "Search failed".into(),
                    None => "Searching…".into(),
                };
                ui.label(bold(label).size(16.0).color(t.header_primary));
                ui.label(RichText::new(format!("for \"{query}\"")).color(t.text_muted));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let (r, b) = ui.allocate_exact_size(vec2(24.0, 24.0), Sense::click());
                    let b = b.on_hover_cursor(egui::CursorIcon::PointingHand);
                    ui.painter().text(r.center(), Align2::CENTER_CENTER, icon::CLOSE, icon_font(12.0), crate::ui::motion::tint(&b, t.interactive_normal, t.header_primary));
                    close = b.on_hover_text("Close").clicked();
                });
            });
        });
        ui.painter().hline(ui.max_rect().x_range(), ui.cursor().top(), Stroke::new(1.0_f32, t.border_subtle));
        ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            Frame::none().inner_margin(12.0).show(ui, |ui| {
                ui.set_width(ui.available_width());
                match &result {
                    None => {
                        ui.add_space(30.0);
                        ui.vertical_centered(|ui| ui.spinner());
                    }
                    Some(Err(e)) => {
                        ui.colored_label(t.danger, e);
                    }
                    Some(Ok((_, hits))) if hits.is_empty() => {
                        ui.label(RichText::new("No results. Try a different search.").color(t.text_muted));
                    }
                    Some(Ok((_, hits))) => {
                        for m in hits {
                            let channel = self
                                .store
                                .channels
                                .get(&m.channel_id)
                                .map(|c| format!("# {}", Store::channel_label(c)))
                                .unwrap_or_default();
                            ui.label(bold(channel).size(12.0).color(t.channel_default));
                            let r = self.message_card(ui, m, &mut actions);
                            if jump_pill(ui, &t, r.rect, ("search_hit", m.id.0)) {
                                goto = Some((m.channel_id, m.id));
                            }
                            ui.add_space(10.0);
                        }
                    }
                }
            });
        });
        for a in actions {
            self.apply_action(a);
        }
        if close {
            self.search = None;
        }
        if let Some((c, msg)) = goto {
            self.jump_to(c, msg);
        }
    }
}

/// Discord's "Jump" pill at the top-right of a message card (pins, search
/// results), shown while the card is hovered. True when clicked.
fn jump_pill(ui: &mut Ui, t: &crate::style::Theme, card: Rect, id: impl std::hash::Hash) -> bool {
    if !ui.rect_contains_pointer(card) {
        return false;
    }
    let font = FontId::new(12.0, egui::FontFamily::Name(crate::style::BOLD.into()));
    let galley = ui.painter().layout_no_wrap("Jump".into(), font, t.text_normal);
    let r = Rect::from_min_size(pos2(card.right() - galley.size().x - 20.0, card.top() + 6.0), vec2(galley.size().x + 12.0, 22.0));
    let resp = ui.interact(r, egui::Id::new(id), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
    ui.painter().rect_filled(r, 6.0, crate::ui::motion::tint(&resp, crate::style::overlay(0.1), crate::style::overlay(0.18)));
    ui.painter().galley(pos2(r.left() + 6.0, r.center().y - galley.size().y / 2.0), galley, t.text_normal);
    resp.clicked()
}

/// The pins popout, its cards (4 px short of the list, which starts 8 px in)
/// and a card's text column (72 px in, 16 px padding on the right).
const PINS_W: f32 = 420.0;
const PIN_CARD_W: f32 = 400.0;
const PIN_TEXT_W: f32 = PIN_CARD_W - 72.0 - 16.0;

/// Where the chat header leaves its pin button's rect each frame (egui temp
/// data), for the popout to hang under.
pub(super) fn pins_button_id() -> egui::Id {
    egui::Id::new("pins_button_rect")
}

/// The pins popout's top-right corner: Discord puts its right edge 5 px
/// right of the pin button's and its top 8 px below the header.
fn pins_anchor(button: Rect) -> egui::Pos2 {
    pos2(button.right() + 5.0, button.center().y + super::HEADER / 2.0 + 8.0)
}

/// "Jump" (60 × 32) or, without a label, the ✕ that unpins (32 × 32) at the
/// top right of a hovered pin. True when clicked.
fn card_button(ui: &mut Ui, t: &crate::style::Theme, r: Rect, id: impl std::hash::Hash, label: Option<&str>) -> bool {
    let resp = ui.interact(r, egui::Id::new(id), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
    // Opaque underneath: the message's first line may run below the button.
    ui.painter().rect_filled(r, 8.0, t.surface_high);
    ui.painter().rect_filled(r, 8.0, crate::style::overlay(if resp.hovered() { 0.24 } else { 0.12 }));
    match label {
        Some(label) => {
            ui.painter().text(r.center(), Align2::CENTER_CENTER, label, crate::style::medium(14.0), t.header_primary);
            resp.clicked()
        }
        None => {
            super::paint_icon(ui.painter(), Rect::from_center_size(r.center(), vec2(16.0, 16.0)), icon::CLOSE, t.header_primary);
            resp.on_hover_text("Unpin").clicked()
        }
    }
}

/// A link inside a system message: header-primary, underlined with a hand
/// cursor while hovered. True when clicked.
fn notice_link(ui: &mut Ui, t: &crate::style::Theme, id: egui::Id, text: &str) -> bool {
    // Last frame's hover: the text is laid out before its response exists.
    let was = ui.ctx().data(|d| d.get_temp::<bool>(id)).unwrap_or(false);
    let mut rich = RichText::new(text).font(crate::style::medium(16.0)).color(t.header_primary);
    if was {
        rich = rich.underline();
    }
    let r = ui.add(egui::Label::new(rich).selectable(false).sense(Sense::click())).on_hover_cursor(egui::CursorIcon::PointingHand);
    if r.hovered() != was {
        ui.ctx().data_mut(|d| d.insert_temp(id, r.hovered()));
        ui.ctx().request_repaint();
    }
    r.clicked()
}

/// Wrapped text with every line centred in the width that's left.
fn centred_text(ui: &mut Ui, text: &str, font: FontId, color: Color32, line_height: f32, max_width: f32) {
    let mut job = egui::text::LayoutJob::single_section(text.into(), egui::TextFormat { font_id: font, color, line_height: Some(line_height), ..Default::default() });
    job.wrap.max_width = max_width;
    job.halign = egui::Align::Center;
    let galley = ui.fonts(|f| f.layout_job(job));
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), galley.size().y), Sense::hover());
    ui.painter().galley(pos2(r.center().x, r.top()), galley, color);
}

/// The pins popout with nothing pinned: a picture, Discord's line, and its
/// "Protip" strip across the bottom.
fn pins_empty(ui: &mut Ui, t: &crate::style::Theme, in_dm: bool) {
    ui.add_space(16.0);
    // (A pin in a soft circle stands in for Discord's illustration.)
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 120.0), Sense::hover());
    ui.painter().circle_filled(r.center(), 56.0, crate::style::overlay(0.08));
    super::paint_icon(ui.painter(), Rect::from_center_size(r.center(), vec2(64.0, 64.0)), icon::PIN, t.interactive_muted);
    ui.add_space(20.0);
    centred_text(ui, "This channel doesn't have any\npinned messages... yet.", crate::style::medium(16.0), t.text_normal, 20.0, PINS_W - 32.0);
    ui.add_space(32.0);
    let strip = ui.painter().add(egui::Shape::Noop);
    let top = ui.cursor().top();
    ui.add_space(26.0);
    let semibold = FontId::new(14.0, egui::FontFamily::Name(crate::style::BOLD.into()));
    centred_text(ui, "Protip:", semibold, Color32::from_rgb(69, 196, 107), 18.0, PINS_W - 32.0);
    let tip = if in_dm {
        "Anyone in this conversation can pin a message from its context menu."
    } else {
        "Users with the ‘Pin Messages’ permission can pin a message from its context menu."
    };
    centred_text(ui, tip, FontId::proportional(14.0), t.text_normal, 16.0, PINS_W - 32.0);
    ui.add_space(26.0);
    let x = ui.max_rect().x_range();
    let rect = Rect::from_x_y_ranges(x, top..=ui.cursor().top());
    // The popout's own bottom corners.
    ui.painter().set(strip, egui::Shape::rect_filled(rect, egui::Rounding { sw: 8.0, se: 8.0, ..Default::default() }, crate::style::overlay(0.12)));
}

impl RustCord {
    /// Open `channel` at `msg` (Discord's "Jump"): now if the channel's
    /// messages are here, else once they've loaded.
    pub(super) fn jump_to(&mut self, channel: Id, msg: Id) {
        let guild = self.store.channels.get(&channel).and_then(|c| c.guild_id);
        self.current_guild = guild;
        self.select_channel(Some(channel));
        if self.store.messages.contains_key(&channel) {
            self.jump_to_message(channel, msg, 0);
        } else {
            self.pending_jump = Some((channel, msg, 0));
        }
    }
}
