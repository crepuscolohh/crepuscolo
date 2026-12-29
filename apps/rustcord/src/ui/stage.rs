//! Stage channels: speakers on the stage, everyone else in the audience, hands
//! raised to speak; and, for its moderators, opening, naming and closing it.

use super::guild_pages::{button, field_label, form_input, modal_frame, strong};
use crate::app::RustCord;
use crate::store::VoiceFlags;
use crate::style::{icon, icon_font, overlay, Theme};
use discord::model::{channel_kind, permissions, Id};
use eframe::egui::{self, pos2, vec2, Align2, Color32, CursorIcon, FontId, Frame, Margin, Rect, RichText, ScrollArea, Sense, Ui};
use reqwest::Method;
use serde_json::{json, Value};

/// Where someone sits in a stage channel.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Seat {
    Speaker,
    /// Asked to come on stage by a moderator, and hasn't answered yet.
    Invited,
    /// In the audience with a hand up.
    Asking,
    Audience,
}

impl Seat {
    pub fn of(flags: VoiceFlags) -> Seat {
        match (flags.audience, flags.hand) {
            (false, false) => Seat::Speaker,
            (false, true) => Seat::Invited,
            (true, true) => Seat::Asking,
            (true, false) => Seat::Audience,
        }
    }
}

/// What can be done about your seat, or as a moderator about someone else's.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum StageAct {
    /// Raise your hand, or take it down.
    Ask(bool),
    Speak,
    Listen,
    /// Bring someone on stage, or send them back to the audience.
    Invite(Id),
    Remove(Id),
}

impl StageAct {
    pub fn label(self, seat: Seat) -> &'static str {
        match self {
            StageAct::Ask(true) => "Request to Speak",
            StageAct::Ask(false) => "Cancel Request",
            StageAct::Speak if seat == Seat::Invited => "Accept and Speak",
            StageAct::Speak => "Speak on Stage",
            StageAct::Listen if seat == Seat::Invited => "Not Now",
            StageAct::Listen => "Move to Audience",
            StageAct::Invite(_) => "Invite to Speak",
            StageAct::Remove(_) => "Move to Audience",
        }
    }

    /// The change Discord is asked for: whose voice state, and what about it.
    fn request(self, guild: Id, channel: Id, now: &str) -> (String, Value) {
        let (who, mut body) = match self {
            StageAct::Ask(up) => ("@me".into(), json!({ "request_to_speak_timestamp": up.then_some(now) })),
            StageAct::Speak => ("@me".into(), json!({ "suppress": false, "request_to_speak_timestamp": null })),
            StageAct::Listen => ("@me".into(), json!({ "suppress": true, "request_to_speak_timestamp": null })),
            StageAct::Invite(u) => (u.to_string(), json!({ "suppress": false })),
            StageAct::Remove(u) => (u.to_string(), json!({ "suppress": true })),
        };
        body["channel_id"] = json!(channel.to_string());
        (format!("/guilds/{guild}/voice-states/{who}"), body)
    }
}

/// What you can do about your own seat.
fn yours(seat: Seat, moderates: bool, may_ask: bool) -> Vec<StageAct> {
    match seat {
        Seat::Speaker => vec![StageAct::Listen],
        Seat::Invited => vec![StageAct::Listen, StageAct::Speak],
        Seat::Asking => vec![StageAct::Ask(false)],
        Seat::Audience if moderates => vec![StageAct::Speak],
        Seat::Audience if may_ask => vec![StageAct::Ask(true)],
        Seat::Audience => vec![],
    }
}

/// What a moderator can do about someone else's seat.
pub fn theirs(user: Id, seat: Seat) -> StageAct {
    match seat {
        Seat::Speaker | Seat::Invited => StageAct::Remove(user),
        Seat::Asking | Seat::Audience => StageAct::Invite(user),
    }
}

/// Opening, naming or closing a stage.
pub enum StageDialog {
    Topic { channel: Id, topic: String, notify: bool, open: bool },
    End { channel: Id },
}

const HAND: &str = "\u{270B}";
const GREEN: Color32 = Color32::from_rgb(0x24, 0x80, 0x46);
const RED: Color32 = Color32::from_rgb(210, 45, 57);
/// The audience's part of the stage's view.
pub(super) const PANEL_H: f32 = 108.0;
const ROW_H: f32 = 40.0;

impl RustCord {
    pub fn is_stage(&self, channel: Id) -> bool {
        self.store.channels.get(&channel).is_some_and(|c| c.kind == channel_kind::GUILD_STAGE_VOICE)
    }

    /// You run stages there: Discord's moderators have all three permissions.
    pub(super) fn moderates_stage(&self, channel: Id) -> bool {
        let all = permissions::MANAGE_CHANNELS | permissions::MUTE_MEMBERS | permissions::MOVE_MEMBERS;
        self.is_stage(channel) && self.store.channels.get(&channel).and_then(|c| self.store.channel_perms(c)).is_some_and(|p| p & all == all)
    }

    pub(super) fn seat(&self, user: Id) -> Seat {
        Seat::of(self.store.voice_flags.get(&user).copied().unwrap_or_default())
    }

    /// Who is in a stage channel: on the stage, and not.
    pub(super) fn stage_people(&self, channel: Id) -> (Vec<Id>, Vec<Id>) {
        let all = self.store.voice.get(&channel).cloned().unwrap_or_default();
        let (on, mut off): (Vec<Id>, Vec<Id>) = all.into_iter().partition(|u| self.seat(*u) == Seat::Speaker);
        // Hands up first.
        off.sort_by_key(|u| self.seat(*u) == Seat::Audience);
        (on, off)
    }

    pub(super) fn stage_act(&mut self, channel: Id, act: StageAct) {
        let Some(guild) = self.store.channels.get(&channel).and_then(|c| c.guild_id) else { return };
        let now = chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true);
        let (path, body) = act.request(guild, channel, &now);
        self.api("stage:seat", Method::PATCH, path, Some(body));
    }

    /// What Discord answered about stages.
    pub(super) fn stage_tick(&mut self) {
        if let Some(Err(e)) = self.api_take("stage:seat") {
            self.toast(format!("Couldn't change places on the stage: {e}"), true);
        }
        match self.api_take("stage:open") {
            Some(Err(e)) => self.toast(format!("Couldn't change the stage: {e}"), true),
            Some(Ok(v)) => {
                let channel = Id::from_value(&v["channel_id"]);
                let new = channel.is_some_and(|c| self.store.on.stage(c).is_none());
                self.store.on.dispatch("STAGE_INSTANCE_UPDATE", &v, None);
                // Whoever opens a stage is its first speaker.
                if let Some(c) = channel.filter(|c| new && self.voice.as_ref().is_some_and(|v| v.channel == *c)) {
                    self.stage_act(c, StageAct::Speak);
                }
            }
            None => {}
        }
        if let Some(Err(e)) = self.api_take("stage:end") {
            self.toast(format!("Couldn't end the stage: {e}"), true);
        }
    }

    /// Under the stage: your seat and its buttons, hands up, the audience.
    pub(super) fn stage_panel(&mut self, ui: &mut Ui, t: &Theme, area: Rect, channel: Id, in_call: bool) {
        let moderates = self.moderates_stage(channel);
        let (_, audience) = self.stage_people(channel);
        let stage = self.store.on.stage(channel).cloned();
        let may_ask = self.store.channels.get(&channel).and_then(|c| self.store.channel_perms(c)).is_some_and(|p| p & permissions::REQUEST_TO_SPEAK != 0);
        let seat = self.store.me_id().map(|m| self.seat(m)).unwrap_or(Seat::Audience);
        let gid = self.store.channels.get(&channel).and_then(|c| c.guild_id);
        let (mut act, mut dialog, mut profile, mut menu) = (None, None, None, None);
        ui.painter().hline(area.x_range(), area.top(), egui::Stroke::new(1.0_f32, t.border_subtle));

        // Buttons on the right: your seat, then the stage itself.
        let row = Rect::from_min_size(area.min + vec2(0.0, 10.0), vec2(area.width(), 34.0));
        let mut right = row.right();
        let mut press = |ui: &mut Ui, label: &str, fill: Color32| {
            let g = ui.painter().layout_no_wrap(label.into(), strong(14.0), Color32::WHITE);
            let b = Rect::from_min_max(pos2(right - g.size().x - 28.0, row.top()), pos2(right, row.bottom()));
            right = b.left() - 8.0;
            let resp = ui.interact(b, egui::Id::new(("stage_button", label)), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
            ui.painter().rect_filled(b, 8.0, if resp.hovered() { fill.lerp_to_gamma(Color32::BLACK, 0.12) } else { fill });
            ui.painter().galley(b.center() - g.size() / 2.0, g, Color32::WHITE);
            resp.clicked()
        };
        if in_call {
            for a in yours(seat, moderates, may_ask).into_iter().rev() {
                let main = matches!(a, StageAct::Speak | StageAct::Ask(true));
                if press(ui, a.label(seat), if main { GREEN } else { overlay(0.16) }) {
                    act = Some(a);
                }
            }
        }
        if moderates {
            match &stage {
                Some(s) => {
                    if press(ui, "End Stage", RED) {
                        dialog = Some(StageDialog::End { channel });
                    }
                    if press(ui, "Edit Topic", overlay(0.16)) {
                        dialog = Some(StageDialog::Topic { channel, topic: s.topic.clone(), notify: false, open: true });
                    }
                }
                None if in_call => {
                    if press(ui, "Start the Stage", GREEN) {
                        dialog = Some(StageDialog::Topic { channel, topic: String::new(), notify: false, open: false });
                    }
                }
                None => {}
            }
        }
        let title = match (seat, in_call) {
            (Seat::Invited, true) => "You've been invited to speak".to_string(),
            _ if audience.is_empty() => "Nobody in the audience yet".into(),
            _ => format!("Audience — {}", audience.len()),
        };
        ui.painter_at(row.with_max_x(right)).text(pos2(row.left(), row.center().y), Align2::LEFT_CENTER, title, strong(14.0), t.header_secondary);

        // The audience, hands up first.
        let rest = Rect::from_min_max(pos2(area.left(), row.bottom() + 12.0), area.max);
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rest));
        ScrollArea::horizontal().id_salt("stage_audience").show(&mut child, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                for uid in &audience {
                    let user = self.store.users.get(uid);
                    let name = self.store.nick_in(gid, Some(channel), *uid).or_else(|| user.map(|u| u.display_name().to_string())).unwrap_or_else(|| "Loading…".into());
                    let seat = self.seat(*uid);
                    let asks = moderates && seat == Seat::Asking;
                    let g = ui.painter().layout_no_wrap(name.clone(), FontId::proportional(14.0), t.text_normal);
                    let name_w = g.size().x.min(150.0);
                    let w = 34.0 + name_w + 10.0 + if seat == Seat::Audience { 0.0 } else { 22.0 } + if asks { 60.0 } else { 0.0 };
                    let (chip, resp) = ui.allocate_exact_size(vec2(w, ROW_H - 6.0), Sense::click());
                    ui.painter().rect_filled(chip, 17.0, crate::ui::motion::tint(&resp, overlay(0.08), overlay(0.16)));
                    let av = Rect::from_center_size(pos2(chip.left() + 17.0, chip.center().y), vec2(24.0, 24.0));
                    super::paint_avatar(ui, av, user.map(|u| u.avatar_or_default(48)), &name);
                    let mut x = av.right() + 6.0;
                    ui.painter_at(Rect::from_min_size(pos2(x, chip.top()), vec2(name_w, chip.height()))).galley(pos2(x, chip.center().y - g.size().y / 2.0), g, t.text_normal);
                    x += name_w + 4.0;
                    if seat != Seat::Audience {
                        let hand = Rect::from_center_size(pos2(x + 9.0, chip.center().y), vec2(18.0, 18.0));
                        super::paint_text_emoji(ui, ui.painter(), hand.left_center(), HAND, FontId::proportional(15.0), t.text_normal);
                        ui.interact(hand, ui.id().with(("hand", uid.0)), Sense::hover()).on_hover_text(if seat == Seat::Asking { "Wants to speak" } else { "Invited to speak" });
                        x += 22.0;
                    }
                    if asks {
                        for (glyph, tip, a) in [(icon::CHECK, "Invite to Speak", StageAct::Invite(*uid)), (icon::CLOSE, "Dismiss Request", StageAct::Remove(*uid))] {
                            let b = Rect::from_center_size(pos2(x + 13.0, chip.center().y), vec2(24.0, 24.0));
                            x += 28.0;
                            let r = ui.interact(b, ui.id().with((tip, uid.0)), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
                            ui.painter().circle_filled(b.center(), 12.0, crate::ui::motion::tint(&r, overlay(0.16), overlay(0.3)));
                            ui.painter().text(b.center(), Align2::CENTER_CENTER, glyph, icon_font(12.0), t.header_primary);
                            if r.on_hover_text(tip).clicked() {
                                act = Some(a);
                            }
                        }
                    }
                    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
                    if resp.secondary_clicked() {
                        menu = Some((*uid, chip));
                    } else if resp.clicked() && act.is_none() {
                        profile = user.cloned().map(|u| (u, chip.left_top()));
                    }
                }
            });
        });
        if let Some(a) = act {
            self.stage_act(channel, a);
        }
        if dialog.is_some() {
            self.stage_dialog = dialog;
        }
        if let Some((uid, chip)) = menu {
            self.toggle_voice_menu(super::voice_menu::VoiceMenuKind::User(uid), chip);
        }
        if let Some((user, at)) = profile {
            self.open_profile(user, gid, at + vec2(12.0, -320.0));
        }
    }

    /// Naming a stage, or the question before closing it.
    pub(super) fn stage_dialog_ui(&mut self, ctx: &egui::Context) {
        let Some(mut dialog) = self.stage_dialog.take() else { return };
        let t = self.theme.clone();
        let mut close = ctx.input(|i| i.key_pressed(egui::Key::Escape));
        let mut go = false;
        let can_notify = |channel: Id| self.store.channels.get(&channel).and_then(|c| self.store.channel_perms(c)).is_some_and(|p| p & permissions::MENTION_EVERYONE != 0);
        let (title, text, label, fill) = match &dialog {
            StageDialog::Topic { open: false, .. } => ("Start the Stage", "Say what it's about: everyone in the server sees it.", "Start the Stage", GREEN),
            StageDialog::Topic { .. } => ("Edit Topic", "What's the stage about?", "Save", crate::style::brand()),
            StageDialog::End { .. } => ("End the Stage?", "It will be over for everyone, and those listening will be told.", "End Stage", RED),
        };
        let dim = modal_frame(ctx, &t, "stage_dialog", 440.0, |ui| {
            Frame::none().inner_margin(Margin::same(20.0)).show(ui, |ui| {
                ui.set_width(400.0);
                ui.label(RichText::new(title).font(strong(20.0)).color(t.header_primary));
                ui.add_space(6.0);
                ui.add(egui::Label::new(RichText::new(text).size(14.0).color(t.text_muted)).wrap());
                let mut ready = true;
                if let StageDialog::Topic { channel, topic, notify, open } = &mut dialog {
                    ui.add_space(16.0);
                    field_label(ui, &t, "Topic", true);
                    let r = form_input(ui, &t, topic, "Tell people what you'll talk about", 120, egui::Id::new("stage_topic"), false);
                    if topic.is_empty() && !r.has_focus() && ui.ctx().memory(|m| m.focused().is_none()) {
                        r.request_focus();
                    }
                    ready = !topic.trim().is_empty();
                    go = ready && r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                    if !*open && can_notify(*channel) {
                        ui.add_space(12.0);
                        super::compose_tools::checkbox(ui, &t, notify, "Notify @everyone who's online");
                    }
                }
                ui.add_space(20.0);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    go |= button(ui, label, fill, Color32::WHITE, vec2(136.0, 38.0), ready).clicked();
                    close |= button(ui, "Cancel", overlay(0.12), t.header_primary, vec2(90.0, 38.0), true).clicked();
                });
            });
        });
        if go {
            match dialog {
                StageDialog::Topic { channel, topic, open: true, .. } => {
                    self.api("stage:open", Method::PATCH, format!("/stage-instances/{channel}"), Some(json!({ "topic": topic.trim() })));
                }
                StageDialog::Topic { channel, topic, notify, .. } => {
                    let body = json!({ "channel_id": channel.to_string(), "topic": topic.trim(), "privacy_level": 2, "send_start_notification": notify });
                    self.api("stage:open", Method::POST, "/stage-instances", Some(body));
                }
                StageDialog::End { channel } => self.api("stage:end", Method::DELETE, format!("/stage-instances/{channel}"), None),
            }
        } else if !close && !dim {
            self.stage_dialog = Some(dialog);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn seats_follow_the_voice_state() {
        let flags = |audience, hand| VoiceFlags { audience, hand, ..Default::default() };
        assert_eq!(Seat::of(flags(false, false)), Seat::Speaker);
        assert_eq!(Seat::of(flags(true, false)), Seat::Audience);
        assert_eq!(Seat::of(flags(true, true)), Seat::Asking);
        // Let on stage, with the request still there: waiting for their yes.
        assert_eq!(Seat::of(flags(false, true)), Seat::Invited);
    }

    #[test]
    fn what_you_can_do_in_a_stage() {
        use StageAct::*;
        assert_eq!(yours(Seat::Audience, false, true), [Ask(true)]);
        assert_eq!(yours(Seat::Audience, false, false), []);
        assert_eq!(yours(Seat::Asking, false, true), [Ask(false)]);
        assert_eq!(yours(Seat::Invited, false, true), [Listen, Speak]);
        assert_eq!(yours(Seat::Speaker, false, true), [Listen]);
        // Moderators needn't ask.
        assert_eq!(yours(Seat::Audience, true, true), [Speak]);
    }

    #[test]
    fn each_change_as_discord_wants_it() {
        let ask = |act: StageAct| act.request(Id(1), Id(7), "2026-02-05T18:00:00.000Z");
        let me = "/guilds/1/voice-states/@me".to_string();
        assert_eq!(ask(StageAct::Ask(true)), (me.clone(), json!({ "channel_id": "7", "request_to_speak_timestamp": "2026-02-05T18:00:00.000Z" })));
        assert_eq!(ask(StageAct::Ask(false)), (me.clone(), json!({ "channel_id": "7", "request_to_speak_timestamp": null })));
        assert_eq!(ask(StageAct::Speak), (me.clone(), json!({ "channel_id": "7", "suppress": false, "request_to_speak_timestamp": null })));
        assert_eq!(ask(StageAct::Listen), (me, json!({ "channel_id": "7", "suppress": true, "request_to_speak_timestamp": null })));
        assert_eq!(ask(StageAct::Invite(Id(5))), ("/guilds/1/voice-states/5".into(), json!({ "channel_id": "7", "suppress": false })));
        assert_eq!(ask(StageAct::Remove(Id(5))), ("/guilds/1/voice-states/5".into(), json!({ "channel_id": "7", "suppress": true })));
    }
}
