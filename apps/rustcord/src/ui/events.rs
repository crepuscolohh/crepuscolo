//! A server's scheduled events: Discord's Events popup (who's interested,
//! starting, ending, sharing one) and its Create / Edit Event steps.

use super::guild_menu::{draw_menu, item, Row};
use super::guild_pages::{button, clock, close_button, field_label, form_input, input_look, local_at, modal_frame, parse_time, strong, CREATE_EVENTS, GREEN, MANAGE_EVENTS};
use crate::app::RustCord;
use crate::store::Store;
use crate::style::{icon, icon_font, overlay, Theme};
use chrono::{DateTime, Datelike, Local, NaiveDate, Timelike, Utc};
use discord::model::{channel_kind, permissions, Id, Message, User};
use eframe::egui::{self, pos2, vec2, Align2, Color32, ComboBox, FontId, Frame, Key, Margin, Pos2, Rect, RichText, Rounding, ScrollArea, Sense, Stroke, Ui};
use reqwest::Method;
use serde::Deserialize;
use serde_json::{json, Value};

const G_CALENDAR: &str = "\u{E787}";
const G_PIN: &str = "\u{E707}";
const G_LEFT: &str = "\u{E76B}";
const G_REPEAT: &str = "\u{E823}";

/// What can be done with an event, on its card and in its "…" menu.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum EventAct {
    Interested(bool),
    Join(Id),
    Start,
    End,
    Edit,
    Cancel,
    Who,
    CopyLink,
    CopyId,
}

impl EventAct {
    fn label(self) -> &'static str {
        match self {
            EventAct::Interested(_) => "Interested",
            EventAct::Join(_) => "Join",
            EventAct::Start => "Start Event",
            EventAct::End => "End Event",
            EventAct::Edit => "Edit Event",
            EventAct::Cancel => "Cancel Event",
            EventAct::Who => "Who's Interested",
            EventAct::CopyLink => "Copy Event Link",
            EventAct::CopyId => "Copy Event ID",
        }
    }
}

/// An event as its buttons see it.
#[derive(Clone, Copy, Debug, Default)]
struct Standing {
    live: bool,
    interested: bool,
    /// You may change it: Manage Events, or you made it.
    manages: bool,
    /// The voice or stage channel it's in, if you can see it.
    channel: Option<Id>,
}

/// The card's buttons, main one last, and its "…" menu.
fn acts(you: Standing) -> (Vec<EventAct>, Vec<EventAct>) {
    let interest = EventAct::Interested(!you.interested);
    let mut buttons = match (you.live, you.channel) {
        (true, Some(c)) => vec![EventAct::Join(c)],
        _ => vec![interest],
    };
    let mut menu = vec![EventAct::Who];
    if you.manages {
        if you.live {
            buttons.insert(0, EventAct::End);
            menu.push(EventAct::Edit);
        } else {
            buttons.push(EventAct::Start);
            menu.extend([EventAct::Edit, EventAct::Cancel]);
        }
    }
    menu.extend([EventAct::CopyLink, EventAct::CopyId]);
    (buttons, menu)
}

/// How often an event comes back (Discord's choices).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Repeat {
    #[default]
    Never,
    Weekly,
    EveryOtherWeek,
    Monthly,
    Yearly,
    Weekdays,
}

const DAYS: [&str; 7] = ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"];

impl Repeat {
    /// Those an event starting then can have.
    fn choices(start: NaiveDate) -> impl Iterator<Item = Repeat> {
        let weekday = start.weekday().num_days_from_monday() < 5;
        [Repeat::Never, Repeat::Weekly, Repeat::EveryOtherWeek, Repeat::Monthly, Repeat::Yearly, Repeat::Weekdays].into_iter().filter(move |r| weekday || *r != Repeat::Weekdays)
    }

    fn label(self, start: NaiveDate) -> String {
        let day = DAYS[start.weekday().num_days_from_monday() as usize];
        match self {
            Repeat::Never => "Does not repeat".into(),
            Repeat::Weekly => format!("Weekly on {day}"),
            Repeat::EveryOtherWeek => format!("Every other {day}"),
            Repeat::Monthly => format!("Monthly on the {} {day}", ["first", "second", "third", "fourth", "fifth"][(start.day0() / 7) as usize]),
            Repeat::Yearly => format!("Annually on {}", start.format("%-d %b")),
            Repeat::Weekdays => "Every weekday (Monday to Friday)".into(),
        }
    }

    /// The rule Discord keeps, for an event that first starts then (`local`:
    /// that day where you are). The rule's days are UTC's, which may be the
    /// day before or after yours.
    fn rule(self, start: DateTime<Utc>, local: NaiveDate) -> Value {
        let day = start.weekday().num_days_from_monday();
        let mut rule = match self {
            Repeat::Never => return Value::Null,
            Repeat::Weekly => json!({ "frequency": 2, "interval": 1, "by_weekday": [day] }),
            Repeat::EveryOtherWeek => json!({ "frequency": 2, "interval": 2, "by_weekday": [day] }),
            Repeat::Monthly => json!({ "frequency": 1, "interval": 1, "by_n_weekday": [{ "n": start.day0() / 7 + 1, "day": day }] }),
            Repeat::Yearly => json!({ "frequency": 0, "interval": 1, "by_month": [start.month()], "by_month_day": [start.day()] }),
            Repeat::Weekdays => {
                let ahead = (start.date_naive() - local).num_days();
                json!({ "frequency": 3, "interval": 1, "by_weekday": (0..5).map(|d: i64| (d + ahead).rem_euclid(7)).collect::<Vec<_>>() })
            }
        };
        rule["start"] = json!(iso(start));
        rule
    }

    /// The choice a rule stands for; none for one Discord's client can't make.
    fn of(rule: &Value) -> Option<Repeat> {
        if !rule.is_object() {
            return Some(Repeat::Never);
        }
        match (rule["frequency"].as_u64()?, rule["interval"].as_u64().unwrap_or(1)) {
            (0, 1) => Some(Repeat::Yearly),
            (1, 1) => Some(Repeat::Monthly),
            (2, 1) => Some(Repeat::Weekly),
            (2, 2) => Some(Repeat::EveryOtherWeek),
            (3, 1) if rule["by_weekday"].as_array().is_some_and(|d| d.len() == 5) => Some(Repeat::Weekdays),
            _ => None,
        }
    }
}

fn iso(t: DateTime<Utc>) -> String {
    t.to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
}

/// What the Events popup shows.
#[derive(Default)]
enum View {
    #[default]
    List,
    /// Who's interested in an event.
    People(Id),
    /// Ending or calling off an event asks first.
    Ask(Id, EventAct),
    /// Creating or editing one.
    Draft(Box<EventDraft>),
}

/// The Events popup.
pub struct EventsPopup {
    pub guild: Id,
    pub opened_frame: u64,
    view: View,
    /// The "…" menu open: its event, and where.
    menu: Option<(Id, Pos2)>,
    /// The event a link led to: it comes first.
    first: Option<Id>,
    error: Option<String>,
}

impl EventsPopup {
    fn new(guild: Id, opened_frame: u64, view: View) -> Self {
        EventsPopup { guild, opened_frame, view, menu: None, first: None, error: None }
    }
}

/// Discord's Create Event flow: Location → Event Info → Review.
pub struct EventDraft {
    step: u8,
    /// Discord's entity types: 1 stage, 2 voice, 3 somewhere else.
    kind: u8,
    channel: Option<Id>,
    location: String,
    name: String,
    start_date: NaiveDate,
    start_min: u32,
    end_date: NaiveDate,
    end_min: u32,
    description: String,
    /// None: a rule Discord's client has no name for (kept as it is).
    repeat: Option<Repeat>,
    /// A cover image picked now: where its preview is, and what's sent.
    cover: Option<(String, String)>,
    /// The event being changed, as it was.
    editing: Option<Value>,
    /// What Discord said when creating failed.
    error: Option<String>,
}

impl EventDraft {
    fn new(kind: u8, channel: Option<Id>) -> Self {
        // On the hour, at least half an hour from now; ending an hour later.
        let start = Local::now() + chrono::Duration::minutes(90);
        let end = start + chrono::Duration::hours(1);
        EventDraft {
            step: 0,
            kind,
            channel,
            location: String::new(),
            name: String::new(),
            start_date: start.date_naive(),
            start_min: start.hour() * 60,
            end_date: end.date_naive(),
            end_min: end.hour() * 60,
            description: String::new(),
            repeat: Some(Repeat::Never),
            cover: None,
            editing: None,
            error: None,
        }
    }

    /// An event as it is, to change it.
    fn edit(e: &Value) -> Self {
        let mut d = EventDraft::new(e["entity_type"].as_u64().unwrap_or(3) as u8, Id::from_value(&e["channel_id"]));
        let text = |v: &Value| v.as_str().unwrap_or_default().to_string();
        let local = |key: &str| e[key].as_str().and_then(parse_time).map(|t| t.with_timezone(&Local));
        d.name = text(&e["name"]);
        d.description = text(&e["description"]);
        d.location = text(&e["entity_metadata"]["location"]);
        d.repeat = Repeat::of(&e["recurrence_rule"]);
        if let Some(start) = local("scheduled_start_time") {
            (d.start_date, d.start_min) = (start.date_naive(), start.hour() * 60 + start.minute());
            let end = local("scheduled_end_time").unwrap_or(start + chrono::Duration::hours(1));
            (d.end_date, d.end_min) = (end.date_naive(), end.hour() * 60 + end.minute());
        }
        d.editing = Some(e.clone());
        d
    }

    fn start(&self) -> Option<DateTime<Local>> {
        local_at(self.start_date, self.start_min)
    }

    fn end(&self) -> Option<DateTime<Local>> {
        local_at(self.end_date, self.end_min)
    }

    /// Already on: when it started can't change.
    fn live(&self) -> bool {
        self.editing.as_ref().is_some_and(|e| e["status"] == 2)
    }

    /// Whether it still starts when it did (seconds aside: the form has none).
    fn same_start(&self) -> bool {
        let was = self.editing.as_ref().and_then(|e| e["scheduled_start_time"].as_str()).and_then(parse_time);
        was.zip(self.start()).is_some_and(|(was, now)| (now.with_timezone(&Utc) - was).num_seconds().abs() < 60)
    }

    /// Why "Next" / "Create Event" can't go on yet.
    fn problem(&self, step: u8) -> Option<&'static str> {
        if step == 0 || step == 2 {
            match self.kind {
                1 | 2 if self.channel.is_none() => return Some("Pick a channel for the event."),
                3 if self.location.trim().is_empty() => return Some("Enter where the event is."),
                _ => {}
            }
        }
        if step >= 1 {
            if self.name.trim().is_empty() {
                return Some("Give your event a topic.");
            }
            let Some(start) = self.start() else { return Some("Pick a start time in the future.") };
            if start <= Local::now() && !self.live() && !self.same_start() {
                return Some("Pick a start time in the future.");
            }
            if self.kind == 3 && self.end().is_none_or(|e| e <= start) {
                return Some("The end has to be after the start.");
            }
        }
        None
    }

    /// The body that creates the event, or changes it.
    fn body(&self) -> Option<Value> {
        let start = self.start()?.with_timezone(&Utc);
        let mut body = json!({ "name": self.name.trim(), "description": self.description.trim(), "entity_type": self.kind });
        if self.editing.is_none() {
            body["privacy_level"] = json!(2);
            if self.description.trim().is_empty() {
                body.as_object_mut()?.remove("description");
            }
        }
        if !self.live() && !self.same_start() {
            body["scheduled_start_time"] = json!(iso(start));
        }
        if self.kind == 3 {
            body["entity_metadata"] = json!({ "location": self.location.trim() });
            body["scheduled_end_time"] = json!(iso(self.end()?.with_timezone(&Utc)));
        } else {
            body["channel_id"] = json!(self.channel?.to_string());
        }
        if self.editing.is_some() {
            // Moved in or out of a channel: the other kind of place goes.
            body[if self.kind == 3 { "channel_id" } else { "entity_metadata" }] = Value::Null;
        }
        // (Sending a rule again would undo the changes made to single dates.)
        let was = self.editing.as_ref().map_or(Some(Repeat::Never), |e| Repeat::of(&e["recurrence_rule"]));
        if let Some(repeat) = self.repeat {
            let moved = repeat != Repeat::Never && self.editing.is_some() && !self.same_start();
            if self.repeat != was || moved {
                body["recurrence_rule"] = repeat.rule(start, self.start_date);
            }
        }
        if let Some(cover) = &self.cover {
            body["image"] = json!(cover.1);
        }
        Some(body)
    }
}

/// A scheduled event, as the Events popup shows it.
#[derive(Clone, Default)]
struct EventCard {
    id: Id,
    name: String,
    description: String,
    when: String,
    /// "Weekly on Thursday", for one that comes back.
    repeats: Option<String>,
    live: bool,
    place_glyph: &'static str,
    place: String,
    interested: Option<u64>,
    image: Option<String>,
    creator: Option<User>,
    you: Standing,
}

/// What was pressed on a card.
enum Pressed {
    Act(EventAct),
    Menu(Pos2),
    Link(String),
}

/// "Today at 7:00 PM", "Tomorrow at …", "Sat 8 Nov at …".
fn event_when(start: DateTime<Utc>) -> String {
    let l = start.with_timezone(&Local);
    let today = Local::now().date_naive();
    let day = if l.date_naive() == today {
        "Today".to_string()
    } else if Some(l.date_naive()) == today.succ_opt() {
        "Tomorrow".to_string()
    } else {
        l.format("%a %-d %b").to_string()
    };
    format!("{day} at {}", clock(l.hour() * 60 + l.minute()))
}

fn events_tag(gid: Id) -> String {
    format!("gp:events:{gid}")
}

fn mine_tag(gid: Id) -> String {
    format!("gp:my-events:{gid}")
}

/// The API's address of an event.
fn event_path(guild: Id, event: Id) -> String {
    format!("/guilds/{guild}/scheduled-events/{event}")
}

/// Where an event is: its icon and name.
fn place(kind: u8, channel: Option<String>, location: &str) -> (&'static str, String) {
    match kind {
        1 => (icon::STAGE, channel.unwrap_or_else(|| "Stage channel".into())),
        2 => (icon::VOICE, channel.unwrap_or_else(|| "Voice channel".into())),
        _ => (G_PIN, location.to_string()),
    }
}

/// An event card (list and Create Event's review step). `preview`: without
/// its buttons.
fn event_card(app: &RustCord, ui: &mut Ui, t: &Theme, guild: Id, e: &EventCard, width: f32, preview: bool) -> Option<Pressed> {
    let mut pressed = None;
    let inner = width - 32.0;
    Frame::none().fill(t.bg_secondary).rounding(10.0).stroke(Stroke::new(1.0_f32, t.border_subtle)).inner_margin(Margin::same(16.0)).show(ui, |ui| {
        ui.set_width(inner);
        ui.spacing_mut().item_spacing.y = 0.0;
        if let Some(img) = &e.image {
            let (r, _) = ui.allocate_exact_size(vec2(inner, inner * 0.4), Sense::hover());
            super::paint_cover(ui, r, img, Rounding::same(6.0));
            ui.add_space(12.0);
        }
        // When, and how many are interested.
        let (r, _) = ui.allocate_exact_size(vec2(inner, 20.0), Sense::hover());
        if e.live {
            ui.painter().circle_filled(pos2(r.left() + 5.0, r.center().y), 4.0, GREEN);
            ui.painter().text(pos2(r.left() + 16.0, r.center().y), Align2::LEFT_CENTER, "Happening now", strong(13.0), GREEN);
        } else {
            ui.painter().text(pos2(r.left() + 7.0, r.center().y), Align2::CENTER_CENTER, G_CALENDAR, icon_font(13.0), t.text_muted);
            ui.painter().text(pos2(r.left() + 20.0, r.center().y), Align2::LEFT_CENTER, &e.when, strong(13.0), t.text_muted);
        }
        if let Some(n) = e.interested {
            let g = ui.painter().layout_no_wrap(n.to_string(), strong(13.0), t.text_muted);
            let hit = Rect::from_min_max(pos2(r.right() - g.size().x - 24.0, r.top()), r.max);
            let resp = ui.interact(hit, ui.id().with(("event_who", e.id)), if preview { Sense::hover() } else { Sense::click() });
            let c = if resp.hovered() && !preview { t.header_primary } else { t.text_muted };
            ui.painter().text(pos2(hit.left() + 8.0, r.center().y), Align2::CENTER_CENTER, icon::PEOPLE, icon_font(13.0), c);
            ui.painter().galley_with_override_text_color(pos2(hit.left() + 22.0, r.center().y - g.size().y / 2.0), g, c);
            if !preview && resp.on_hover_text("Who's interested").on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                pressed = Some(Pressed::Act(EventAct::Who));
            }
        }
        if let Some(repeats) = &e.repeats {
            ui.add_space(2.0);
            let (r, _) = ui.allocate_exact_size(vec2(inner, 18.0), Sense::hover());
            ui.painter().text(pos2(r.left() + 7.0, r.center().y), Align2::CENTER_CENTER, G_REPEAT, icon_font(12.0), t.text_muted);
            ui.painter().text(pos2(r.left() + 20.0, r.center().y), Align2::LEFT_CENTER, repeats, FontId::proportional(13.0), t.text_muted);
        }
        ui.add_space(8.0);
        ui.add(egui::Label::new(RichText::new(&e.name).font(strong(18.0)).color(t.header_primary)).wrap());
        if !e.description.trim().is_empty() {
            ui.add_space(6.0);
            let text = Message { id: e.id, guild_id: Some(guild), ..Default::default() };
            let mut actions = Vec::new();
            app.render_markdown_sized(ui, &text, &e.description, 14.0, t.text_normal, &mut actions);
            for a in actions {
                if let super::chat::UiAction::OpenUrl(url) = a {
                    pressed = Some(Pressed::Link(url));
                }
            }
        }
        if let Some(u) = &e.creator {
            ui.add_space(8.0);
            let (r, _) = ui.allocate_exact_size(vec2(inner, 18.0), Sense::hover());
            let av = Rect::from_center_size(pos2(r.left() + 8.0, r.center().y), vec2(16.0, 16.0));
            super::paint_avatar(ui, av, Some(u.avatar_or_default(32)), u.display_name());
            let name = app.store.nick_in(Some(guild), None, u.id).unwrap_or_else(|| u.display_name().to_string());
            ui.painter_at(r).text(pos2(r.left() + 22.0, r.center().y), Align2::LEFT_CENTER, format!("Created by {name}"), FontId::proportional(13.0), t.text_muted);
        }
        ui.add_space(12.0);
        let y = ui.cursor().top();
        ui.painter().hline(ui.max_rect().x_range(), y, Stroke::new(1.0_f32, t.border_subtle));
        ui.add_space(10.0);
        // Where, then what you can do about it.
        let (r, _) = ui.allocate_exact_size(vec2(inner, if preview { 20.0 } else { 32.0 }), Sense::hover());
        let mut right = r.right();
        if !preview {
            let (buttons, _) = acts(e.you);
            for act in buttons.into_iter().rev() {
                let on = act == EventAct::Interested(false);
                let label = act.label();
                let glyph = match act {
                    EventAct::Interested(true) => Some(icon::BELL),
                    EventAct::Interested(false) => Some(icon::CHECK),
                    _ => None,
                };
                let w = ui.painter().layout_no_wrap(label.into(), strong(14.0), t.header_primary).size().x + 28.0 + if glyph.is_some() { 22.0 } else { 0.0 };
                let b = Rect::from_min_max(pos2(right - w, r.top()), pos2(right, r.bottom()));
                right = b.left() - 8.0;
                let fill = match act {
                    EventAct::Start | EventAct::Join(_) => Color32::from_rgb(0x24, 0x80, 0x46),
                    _ if on => crate::style::brand(),
                    _ => overlay(0.12),
                };
                let resp = ui.interact(b, ui.id().with(("event_act", e.id, label)), Sense::click());
                ui.painter().rect_filled(b, 8.0, if resp.hovered() { fill.lerp_to_gamma(Color32::BLACK, 0.12) } else { fill });
                let mut x = b.left() + 14.0;
                let fg = if fill == overlay(0.12) { t.header_primary } else { Color32::WHITE };
                if let Some(g) = glyph {
                    ui.painter().text(pos2(x + 7.0, b.center().y), Align2::CENTER_CENTER, g, icon_font(14.0), fg);
                    x += 22.0;
                }
                ui.painter().text(pos2(x, b.center().y), Align2::LEFT_CENTER, label, strong(14.0), fg);
                if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                    pressed = Some(Pressed::Act(act));
                }
            }
            let b = Rect::from_min_max(pos2(right - 32.0, r.top()), pos2(right, r.bottom()));
            right = b.left() - 8.0;
            let resp = ui.interact(b, ui.id().with(("event_more", e.id)), Sense::click());
            ui.painter().rect_filled(b, 8.0, crate::ui::motion::tint(&resp, Color32::TRANSPARENT, overlay(0.12)));
            ui.painter().text(b.center(), Align2::CENTER_CENTER, icon::MORE, icon_font(16.0), t.interactive_normal);
            if resp.on_hover_text("More").on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                pressed = Some(Pressed::Menu(b.left_bottom() + vec2(0.0, 4.0)));
            }
        }
        let where_ = r.with_max_x(right);
        let link = e.place_glyph == G_PIN && crate::embed_view::is_web(e.place.trim());
        ui.painter().text(pos2(r.left() + 8.0, r.center().y), Align2::CENTER_CENTER, e.place_glyph, icon_font(16.0), t.interactive_normal);
        let shown = ui.painter_at(where_).text(pos2(r.left() + 24.0, r.center().y), Align2::LEFT_CENTER, &e.place, FontId::proportional(14.0), if link { t.text_link } else { t.interactive_normal });
        let resp = ui.interact(shown.intersect(where_), ui.id().with(("event_place", e.id)), if link { Sense::click() } else { Sense::hover() }).on_hover_text(&e.place);
        if link && resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
            pressed = Some(Pressed::Link(e.place.trim().to_string()));
        }
    });
    pressed
}

impl RustCord {
    /// The Events popup (`create`: straight into Create Event).
    pub fn open_events(&mut self, guild: Id, create: bool) {
        let can_create = self.store.has_perm(guild, MANAGE_EVENTS | CREATE_EVENTS);
        let view = if create && can_create { View::Draft(Box::new(self.new_event_draft(guild))) } else { View::List };
        self.guild_pages.events = Some(EventsPopup::new(guild, self.ctx.cumulative_pass_nr(), view));
        self.server_menu = None;
        // (With the counts, which READY and the gateway leave out.)
        for (tag, path) in [
            (events_tag(guild), format!("/guilds/{guild}/scheduled-events?with_user_count=true")),
            (mine_tag(guild), format!("/users/@me/scheduled-events?guild_ids={guild}")),
        ] {
            if !self.api_busy(&tag) {
                self.api(&tag, Method::GET, path, None);
            }
        }
    }

    /// The Events popup with one event first (a link to it was followed).
    pub fn open_event(&mut self, guild: Id, event: Id) {
        if self.current_guild != Some(guild) {
            self.select_guild(Some(guild));
        }
        self.open_events(guild, false);
        if let Some(pop) = self.guild_pages.events.as_mut() {
            pop.first = Some(event);
        }
    }

    /// Voice and stage channels you can see in a server: (id, kind, name).
    fn event_channels(&self, guild: Id) -> Vec<(Id, u8, String)> {
        let Some(g) = self.store.guilds.get(&guild) else { return Vec::new() };
        let mut list: Vec<(i32, Id, u8, String)> = g
            .channels
            .iter()
            .filter_map(|c| self.store.channels.get(c))
            .filter(|c| channel_kind::is_voice(c.kind) && self.store.can_view(c))
            .map(|c| (c.position, c.id, c.kind, Store::channel_label(c)))
            .collect();
        list.sort();
        list.into_iter().map(|(_, id, k, n)| (id, k, n)).collect()
    }

    fn new_event_draft(&self, guild: Id) -> EventDraft {
        let voice = self.event_channels(guild).into_iter().find(|c| c.1 == channel_kind::GUILD_VOICE).map(|c| c.0);
        match voice {
            Some(v) => EventDraft::new(2, Some(v)),
            None => EventDraft::new(3, None),
        }
    }

    /// The server's events: on now, then the soonest.
    fn event_cards(&self, guild: Id, first: Option<Id>) -> Vec<EventCard> {
        let manages = self.store.has_perm(guild, MANAGE_EVENTS);
        let creates = self.store.has_perm(guild, CREATE_EVENTS);
        let mut list: Vec<(bool, bool, Option<DateTime<Utc>>, EventCard)> = self
            .store
            .on
            .events(guild)
            .iter()
            .filter_map(|e| {
                let id = Id::from_value(&e["id"])?;
                let live = e["status"] == 2;
                let start = e["scheduled_start_time"].as_str().and_then(parse_time);
                let channel = Id::from_value(&e["channel_id"]).and_then(|c| self.store.channels.get(&c)).filter(|c| self.store.can_view(c));
                let (place_glyph, place) = place(e["entity_type"].as_u64().unwrap_or(0) as u8, channel.map(Store::channel_label), e["entity_metadata"]["location"].as_str().unwrap_or_default());
                let creator = User::deserialize(&e["creator"]).ok().or_else(|| self.store.users.get(&Id::from_value(&e["creator_id"])?).cloned());
                let mine = creates && self.store.me_id().is_some() && Id::from_value(&e["creator_id"]) == self.store.me_id();
                let card = EventCard {
                    id,
                    name: e["name"].as_str().unwrap_or_default().to_string(),
                    description: e["description"].as_str().unwrap_or_default().to_string(),
                    when: start.map(event_when).unwrap_or_default(),
                    repeats: match (Repeat::of(&e["recurrence_rule"]), start) {
                        (Some(Repeat::Never), _) => None,
                        (Some(r), Some(s)) => Some(r.label(s.with_timezone(&Local).date_naive())),
                        _ => Some("Repeats".into()),
                    },
                    live,
                    place_glyph,
                    place,
                    interested: e["user_count"].as_u64(),
                    image: e["image"].as_str().map(|h| format!("https://cdn.discordapp.com/guild-events/{id}/{h}.png?size=1024")),
                    creator,
                    you: Standing { live, interested: self.store.on.interested(id), manages: manages || mine, channel: channel.map(|c| c.id) },
                };
                Some((first != Some(id), !live, start, card))
            })
            .collect();
        list.sort_by_key(|(other, later, start, _)| (*other, *later, *start));
        list.into_iter().map(|(_, _, _, c)| c).collect()
    }

    /// What Discord answered about events.
    pub(super) fn events_tick(&mut self) {
        if let Some(gid) = self.guild_pages.events.as_ref().map(|p| p.guild) {
            match self.api_take(&events_tag(gid)) {
                Some(Ok(list)) => self.store.on.listed(gid, &list),
                Some(Err(e)) => {
                    if let Some(p) = self.guild_pages.events.as_mut() {
                        p.error = Some(e);
                    }
                }
                None => {}
            }
            // (Once the events themselves are in.)
            if !self.api_busy(&events_tag(gid)) {
                if let Some(Ok(list)) = self.api_take(&mine_tag(gid)) {
                    self.store.on.listed_interested(gid, &list);
                }
            }
        }
        match self.api_take("event:interested") {
            Some(Err(e)) => {
                if let Some((gid, id, on)) = self.guild_pages.interest.take() {
                    self.store.on.set_interested(gid, id, !on);
                }
                self.toast(format!("Couldn't tell Discord you're interested: {e}"), true);
            }
            Some(Ok(_)) => self.guild_pages.interest = None,
            None => {}
        }
        match self.api_take("event:change") {
            Some(Err(e)) => self.toast(format!("Couldn't change the event: {e}"), true),
            Some(Ok(v)) if v.is_object() => self.store.on.dispatch("GUILD_SCHEDULED_EVENT_UPDATE", &v, None),
            _ => {}
        }
    }

    /// Do something about an event; the view the popup goes to, if another.
    fn event_act(&mut self, guild: Id, event: Id, act: EventAct) -> Option<View> {
        let set_status = |app: &mut Self, status: u8| {
            app.api("event:change", Method::PATCH, event_path(guild, event), Some(json!({ "status": status })));
            Some(View::List)
        };
        match act {
            EventAct::Interested(on) => {
                // One answer at a time: a click while Discord hears the last one waits its turn.
                if !self.api_busy("event:interested") {
                    self.store.on.set_interested(guild, event, on);
                    self.guild_pages.interest = Some((guild, event, on));
                    self.api("event:interested", if on { Method::PUT } else { Method::DELETE }, format!("{}/users/@me", event_path(guild, event)), None);
                }
            }
            EventAct::Join(channel) => {
                self.guild_pages.events = None;
                self.join_voice(channel);
            }
            EventAct::Start => return set_status(self, 2),
            EventAct::End => return set_status(self, 3),
            EventAct::Cancel => return set_status(self, 4),
            EventAct::Edit => return self.store.on.event(guild, event).map(|e| View::Draft(Box::new(EventDraft::edit(e)))),
            EventAct::Who => return Some(View::People(event)),
            EventAct::CopyLink => {
                self.ctx.copy_text(format!("https://discord.com/events/{guild}/{event}"));
                self.toast("Event link copied.", false);
            }
            EventAct::CopyId => self.ctx.copy_text(event.to_string()),
        }
        None
    }

    pub fn events_popup_ui(&mut self, ctx: &egui::Context) {
        let Some(mut pop) = self.guild_pages.events.take() else { return };
        let t = self.theme.clone();
        let gid = pop.guild;
        if let Some(result) = self.api_take("gp:event-create") {
            if let View::Draft(d) = &mut pop.view {
                match result {
                    Ok(v) => {
                        let new = d.editing.is_none();
                        self.store.on.dispatch(if new { "GUILD_SCHEDULED_EVENT_CREATE" } else { "GUILD_SCHEDULED_EVENT_UPDATE" }, &v, None);
                        pop.view = View::List;
                        self.toast(if new { "Event created." } else { "Event saved." }, false);
                    }
                    Err(e) => d.error = Some(e),
                }
            }
        }
        let escape = ctx.input(|i| i.key_pressed(Key::Escape));
        let mut close = escape && pop.menu.is_none() && matches!(pop.view, View::List | View::Draft(_));
        if escape && matches!(pop.view, View::People(_) | View::Ask(..)) {
            pop.view = View::List;
        }
        let mut submit = None;
        let mut next: Option<View> = None;
        let menu_was_open = pop.menu.is_some();
        let dim = match &mut pop.view {
            View::Draft(d) => self.event_draft_ui(ctx, &t, gid, d, &mut close, &mut submit),
            View::People(event) => {
                let event = *event;
                let (dim, profile) = self.event_people_ui(ctx, &t, gid, event, &mut next, &mut close);
                if let Some((user, at)) = profile {
                    self.open_profile(user, Some(gid), at);
                    close = true;
                }
                dim
            }
            View::Ask(event, act) => {
                let (event, act) = (*event, *act);
                self.event_question_ui(ctx, &t, gid, event, act, &mut next)
            }
            View::List => {
                let (dim, pressed) = self.event_list_ui(ctx, &t, &mut pop, &mut next, &mut close);
                match pressed {
                    Some((_, Pressed::Link(url))) => ctx.open_url(egui::OpenUrl::new_tab(url)),
                    Some((id, Pressed::Menu(at))) => pop.menu = Some((id, at)),
                    Some((id, Pressed::Act(act @ (EventAct::End | EventAct::Cancel)))) => next = Some(View::Ask(id, act)),
                    Some((id, Pressed::Act(act))) => {
                        close |= matches!(act, EventAct::Join(_));
                        next = self.event_act(gid, id, act);
                    }
                    None => {}
                }
                dim
            }
        };
        if let Some((id, at)) = pop.menu.filter(|_| menu_was_open) {
            let you = self.event_cards(gid, None).into_iter().find(|c| c.id == id).map(|c| c.you).unwrap_or_default();
            let rows: Vec<Row<EventAct>> = acts(you)
                .1
                .into_iter()
                .map(|a| match a {
                    EventAct::CopyId => item(Some(icon::ID), a.label(), a),
                    _ => Row::Item { glyph: None, label: a.label().into(), sub: None, act: a, danger: a == EventAct::Cancel, enabled: true },
                })
                .collect();
            let (mut picked, mut rects) = (None, Vec::new());
            draw_menu(ctx, &t, egui::Id::new("event_menu"), at, &rows, 0, &mut picked, &mut rects);
            let outside = ctx.input(|i| i.pointer.any_pressed() && i.pointer.interact_pos().is_some_and(|p| !rects.iter().any(|r: &Rect| r.contains(p))));
            if picked.is_some() || outside || escape {
                pop.menu = None;
            }
            match picked {
                Some(act @ EventAct::Cancel) => next = Some(View::Ask(id, act)),
                Some(act) => next = self.event_act(gid, id, act),
                None => {}
            }
        } else if dim && matches!(pop.view, View::List | View::People(_)) && ctx.cumulative_pass_nr() > pop.opened_frame + 1 {
            close = true;
        }
        if let (Some(body), View::Draft(d)) = (submit, &pop.view) {
            match d.editing.as_ref().and_then(|e| Id::from_value(&e["id"])) {
                Some(id) => self.api("gp:event-create", Method::PATCH, event_path(gid, id), Some(body)),
                None => self.api("gp:event-create", Method::POST, format!("/guilds/{gid}/scheduled-events"), Some(body)),
            }
        }
        if let Some(view) = next {
            pop.view = view;
        }
        if !close {
            self.guild_pages.events = Some(pop);
        }
    }

    /// The popup's list. Returns whether the dimmed window was clicked, and
    /// what was pressed on which event.
    fn event_list_ui(&mut self, ctx: &egui::Context, t: &Theme, pop: &mut EventsPopup, next: &mut Option<View>, close: &mut bool) -> (bool, Option<(Id, Pressed)>) {
        let gid = pop.guild;
        const W: f32 = 600.0;
        let can_create = self.store.has_perm(gid, MANAGE_EVENTS | CREATE_EVENTS);
        let can_roles = self.store.has_perm(gid, permissions::MANAGE_ROLES);
        let cards = self.event_cards(gid, pop.first);
        let loading = cards.is_empty() && self.api_busy(&events_tag(gid));
        let (mut pressed, mut create, mut open_settings) = (None, false, false);
        let dim = modal_frame(ctx, t, "events_popup", W, |ui| {
            // Header: Events | Create Event, close.
            let (bar, _) = ui.allocate_exact_size(vec2(W, 60.0), Sense::hover());
            ui.painter().text(pos2(bar.left() + 28.0, bar.center().y), Align2::CENTER_CENTER, G_CALENDAR, icon_font(18.0), t.header_primary);
            let title = match cards.len() {
                0 => "Events".to_string(),
                1 => "1 Event".to_string(),
                n => format!("{n} Events"),
            };
            let title = ui.painter().text(pos2(bar.left() + 44.0, bar.center().y), Align2::LEFT_CENTER, title, strong(16.0), t.header_primary);
            if can_create {
                let x = title.right() + 14.0;
                ui.painter().vline(x, (bar.center().y - 10.0)..=(bar.center().y + 10.0), Stroke::new(1.0_f32, t.border_subtle));
                let b = Rect::from_min_size(pos2(x + 14.0, bar.center().y - 15.0), vec2(112.0, 30.0));
                let br = ui.interact(b, egui::Id::new("events_create_btn"), Sense::click());
                ui.painter().rect_filled(b, 8.0, crate::ui::motion::tint(&br, crate::style::brand(), crate::style::brand().lerp_to_gamma(Color32::BLACK, 0.12)));
                ui.painter().text(b.center(), Align2::CENTER_CENTER, "Create Event", strong(13.5), Color32::WHITE);
                create = br.on_hover_cursor(egui::CursorIcon::PointingHand).clicked();
            }
            *close |= close_button(ui, t, pos2(bar.right() - 26.0, bar.center().y), "events_popup");
            ui.painter().hline(bar.x_range(), bar.bottom() - 0.5, Stroke::new(1.0_f32, t.border_subtle));
            // (As tall as fits: by itself it would stay the height of the popup's
            // previous page.)
            let max_h = (ctx.screen_rect().height() - 180.0).clamp(240.0, 640.0);
            ScrollArea::vertical().id_salt("events_list").max_height(max_h).min_scrolled_height(max_h).auto_shrink([false, true]).show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                if loading {
                    let (r, _) = ui.allocate_exact_size(vec2(W, 220.0), Sense::hover());
                    ui.put(Rect::from_center_size(r.center(), vec2(24.0, 24.0)), egui::Spinner::new());
                } else if let Some(e) = pop.error.as_ref().filter(|_| cards.is_empty()) {
                    let (r, _) = ui.allocate_exact_size(vec2(W, 160.0), Sense::hover());
                    ui.painter().text(r.center() - vec2(0.0, 10.0), Align2::CENTER_CENTER, "Couldn't load the events.", strong(16.0), t.header_primary);
                    ui.painter_at(r.shrink(16.0)).text(r.center() + vec2(0.0, 14.0), Align2::CENTER_CENTER, e, FontId::proportional(13.0), t.text_muted);
                } else if cards.is_empty() {
                    let (r, _) = ui.allocate_exact_size(vec2(W, 230.0), Sense::hover());
                    let c = r.center();
                    ui.painter().text(c - vec2(0.0, 26.0), Align2::CENTER_CENTER, "There are no upcoming events.", strong(20.0), t.header_primary);
                    ui.painter().text(c + vec2(0.0, 6.0), Align2::CENTER_CENTER, "Schedule an event for any planned activity in your server.", FontId::proportional(14.0), t.text_normal);
                    if can_roles {
                        let font = FontId::proportional(14.0);
                        let g1 = ui.painter().layout_no_wrap("You can give other people permission to create events in ".into(), font.clone(), t.text_normal);
                        let g2 = ui.painter().layout_no_wrap("Server Settings > Roles".to_string(), font, t.text_link);
                        let y = c.y + 28.0;
                        let x0 = c.x - (g1.size().x + g2.size().x) / 2.0;
                        let link = Rect::from_min_size(pos2(x0 + g1.size().x, y - g2.size().y / 2.0), g2.size());
                        ui.painter().galley(pos2(x0, y - g1.size().y / 2.0), g1, t.text_normal);
                        let lr = ui.interact(link, egui::Id::new("events_roles_link"), Sense::click());
                        if lr.hovered() {
                            ui.painter().hline(link.x_range(), link.bottom(), Stroke::new(1.0_f32, t.text_link));
                        }
                        ui.painter().galley(link.min, g2, t.text_link);
                        open_settings = lr.on_hover_cursor(egui::CursorIcon::PointingHand).clicked();
                    }
                } else {
                    ui.add_space(16.0);
                    for e in &cards {
                        Frame::none().inner_margin(Margin::symmetric(16.0, 0.0)).show(ui, |ui| {
                            if let Some(p) = event_card(self, ui, t, gid, e, W - 32.0, false) {
                                pressed = Some((e.id, p));
                            }
                        });
                        ui.add_space(12.0);
                    }
                    ui.add_space(4.0);
                }
            });
            // (What scrolls is drawn 3 px past its edge.)
            ui.add_space(4.0);
        });
        if create {
            *next = Some(View::Draft(Box::new(self.new_event_draft(gid))));
        }
        if open_settings {
            self.open_server_settings(gid);
            *close = true;
        }
        (dim, pressed)
    }

    /// Who's interested in an event.
    fn event_people_ui(&mut self, ctx: &egui::Context, t: &Theme, gid: Id, event: Id, next: &mut Option<View>, close: &mut bool) -> (bool, Option<(User, Pos2)>) {
        let (name, count) = self.store.on.event(gid, event).map(|e| (e["name"].as_str().unwrap_or_default().to_string(), e["user_count"].as_u64())).unwrap_or_default();
        // (Asked again once the count changes.)
        let tag = format!("event:who:{event}:{}", count.unwrap_or(0));
        self.api_get_once(&tag, format!("{}/users?limit=100&with_member=true", event_path(gid, event)));
        let people = self.people(&tag);
        let mut profile = None;
        const W: f32 = 440.0;
        let dim = modal_frame(ctx, t, "events_people", W, |ui| {
            let (bar, _) = ui.allocate_exact_size(vec2(W, 60.0), Sense::hover());
            let back = Rect::from_center_size(pos2(bar.left() + 26.0, bar.center().y), vec2(28.0, 28.0));
            let br = ui.interact(back, egui::Id::new("event_people_back"), Sense::click());
            ui.painter().rect_filled(back, 6.0, crate::ui::motion::tint(&br, Color32::TRANSPARENT, t.bg_hover));
            ui.painter().text(back.center(), Align2::CENTER_CENTER, G_LEFT, icon_font(14.0), t.interactive_normal);
            if br.on_hover_text("Back to the events").on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                *next = Some(View::List);
            }
            let title = ui.painter_at(bar.with_max_x(bar.right() - 48.0));
            title.text(pos2(bar.left() + 50.0, bar.center().y - 9.0), Align2::LEFT_CENTER, "Interested", strong(16.0), t.header_primary);
            title.text(pos2(bar.left() + 50.0, bar.center().y + 10.0), Align2::LEFT_CENTER, &name, FontId::proportional(13.0), t.text_muted);
            *close |= close_button(ui, t, pos2(bar.right() - 26.0, bar.center().y), "events_people");
            ui.painter().hline(bar.x_range(), bar.bottom() - 0.5, Stroke::new(1.0_f32, t.border_subtle));
            ScrollArea::vertical().id_salt("event_people").max_height(380.0).min_scrolled_height(380.0).auto_shrink([false, false]).show(ui, |ui| {
                profile = self.people_list(ui, W, people.as_ref(), Some(gid), Id(0), "who's interested");
            });
        });
        (dim, profile)
    }

    /// The question before an event is ended or called off.
    fn event_question_ui(&mut self, ctx: &egui::Context, t: &Theme, gid: Id, event: Id, act: EventAct, next: &mut Option<View>) -> bool {
        let e = self.store.on.event(gid, event);
        let name = e.and_then(|e| e["name"].as_str()).unwrap_or_default().to_string();
        let repeats = e.is_some_and(|e| e["recurrence_rule"].is_object());
        let text = match (act, repeats) {
            (EventAct::End, false) => format!("“{name}” will be over for everyone."),
            (EventAct::End, true) => format!("“{name}” will be over for today, and come back on its next date."),
            (_, false) => format!("“{name}” will be called off for everyone. This can't be undone."),
            (_, true) => format!("“{name}” and all its next dates will be called off for everyone. This can't be undone."),
        };
        let mut sure = false;
        let dim = modal_frame(ctx, t, "events_question", 440.0, |ui| {
            Frame::none().inner_margin(Margin::same(20.0)).show(ui, |ui| {
                ui.set_width(400.0);
                ui.label(RichText::new(format!("{}?", act.label())).font(strong(20.0)).color(t.header_primary));
                ui.add_space(8.0);
                ui.add(egui::Label::new(RichText::new(text).size(15.0).color(t.text_normal)).wrap());
                ui.add_space(20.0);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    sure = button(ui, act.label(), Color32::from_rgb(210, 45, 57), Color32::WHITE, vec2(124.0, 38.0), true).clicked();
                    if button(ui, "Never Mind", overlay(0.12), t.header_primary, vec2(110.0, 38.0), true).clicked() {
                        *next = Some(View::List);
                    }
                });
            });
        });
        if sure {
            *next = self.event_act(gid, event, act);
        } else if dim {
            *next = Some(View::List);
        }
        dim
    }

    /// Create / Edit Event: Location, Event Info, Review.
    fn event_draft_ui(&mut self, ctx: &egui::Context, t: &Theme, gid: Id, d: &mut EventDraft, close: &mut bool, submit: &mut Option<Value>) -> bool {
        const W: f32 = 500.0;
        const INNER: f32 = W - 32.0;
        let saving = self.api_busy("gp:event-create");
        let chans = self.event_channels(gid);
        let mut pick_cover = false;
        let dim = modal_frame(ctx, t, "events_popup", W, |ui| {
            let (bar, _) = ui.allocate_exact_size(vec2(W, 52.0), Sense::hover());
            let seg_w = (INNER - 16.0) / 3.0;
            for (i, label) in ["Location", "Event Info", "Review"].iter().enumerate() {
                let x = bar.left() + 16.0 + i as f32 * (seg_w + 8.0);
                let s = Rect::from_min_size(pos2(x, bar.top() + 16.0), vec2(seg_w, 4.0));
                ui.painter().rect_filled(s, 2.0, if i as u8 <= d.step { crate::style::brand() } else { overlay(0.2) });
                let c = if i as u8 == d.step { t.header_primary } else { t.text_muted };
                ui.painter().text(pos2(x, bar.top() + 34.0), Align2::LEFT_CENTER, *label, FontId::proportional(12.5), c);
            }
            Frame::none().inner_margin(Margin { left: 16.0, right: 16.0, top: 8.0, bottom: 16.0 }).show(ui, |ui| {
                ui.set_width(INNER);
                ui.spacing_mut().item_spacing.y = 0.0;
                let max_h = (ctx.screen_rect().height() - 220.0).max(240.0);
                ScrollArea::vertical().id_salt(("event_step", d.step)).max_height(max_h).min_scrolled_height(max_h).auto_shrink([false, true]).show(ui, |ui| match d.step {
                    0 => event_place_step(ui, t, d, &chans),
                    1 => pick_cover = event_info_step(ui, t, d),
                    _ => {
                        event_heading(ui, t, "Here's a preview of your event.", if d.editing.is_some() { "Check it over, then save it." } else { "Check it over, then create it." });
                        let name = d.channel.and_then(|id| chans.iter().find(|c| c.0 == id)).map(|c| c.2.clone());
                        let (place_glyph, place) = place(d.kind, name, d.location.trim());
                        let was = d.editing.as_ref();
                        let saved = was.and_then(|e| Some(format!("https://cdn.discordapp.com/guild-events/{}/{}.png?size=1024", Id::from_value(&e["id"])?, e["image"].as_str()?)));
                        let card = EventCard {
                            name: d.name.trim().to_string(),
                            description: d.description.trim().to_string(),
                            when: d.start().map(|s| event_when(s.with_timezone(&Utc))).unwrap_or_default(),
                            repeats: d.repeat.filter(|r| *r != Repeat::Never).map(|r| r.label(d.start_date)),
                            live: d.live(),
                            place_glyph,
                            place,
                            interested: was.map_or(Some(1), |e| e["user_count"].as_u64()),
                            image: d.cover.as_ref().map(|c| c.0.clone()).or(saved),
                            ..Default::default()
                        };
                        event_card(self, ui, t, gid, &card, INNER, true);
                        if let Some(e) = &d.error {
                            ui.add_space(12.0);
                            ui.add(egui::Label::new(RichText::new(e).size(13.0).color(t.danger)).wrap());
                        }
                    }
                });
                ui.add_space(20.0);
                let problem = d.problem(d.step);
                if let Some(p) = problem.filter(|_| d.step > 0) {
                    ui.label(RichText::new(p).size(12.5).color(t.text_muted));
                    ui.add_space(8.0);
                }
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    if d.step > 0 && button(ui, "Back", overlay(0.12), t.header_primary, vec2(80.0, 38.0), !saving).clicked() {
                        d.step -= 1;
                        d.error = None;
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let last = d.step == 2;
                        let label = match (last, d.editing.is_some(), saving) {
                            (false, _, _) => "Next",
                            (true, false, false) => "Create Event",
                            (true, false, true) => "Creating…",
                            (true, true, false) => "Save Event",
                            (true, true, true) => "Saving…",
                        };
                        if button(ui, label, crate::style::brand(), Color32::WHITE, vec2(if last { 130.0 } else { 96.0 }, 38.0), problem.is_none() && !saving).clicked() {
                            if last {
                                d.error = None;
                                *submit = d.body();
                            } else {
                                d.step += 1;
                            }
                        }
                        if button(ui, "Cancel", overlay(0.12), t.header_primary, vec2(90.0, 38.0), true).clicked() {
                            *close = true;
                        }
                    });
                });
            });
        });
        if pick_cover {
            let picked = rfd::FileDialog::new().set_title("Choose a cover image").add_filter("Images", &super::server_settings::IMAGE_EXTS).pick_file();
            match picked.map(|p| super::server_settings::prepare_image(&p, 1600, 8 << 20)) {
                Some(Ok(img)) => {
                    let uri = format!("bytes://event-cover-{}.png", ctx.cumulative_pass_nr());
                    ctx.include_bytes(uri.clone(), img.bytes);
                    d.cover = Some((uri, img.data_uri));
                }
                Some(Err(e)) => self.toast(e, true),
                None => {}
            }
        }
        dim
    }
}

fn event_heading(ui: &mut Ui, t: &Theme, title: &str, sub: &str) {
    ui.label(RichText::new(title).font(strong(20.0)).color(t.header_primary));
    ui.add_space(4.0);
    ui.label(RichText::new(sub).size(14.0).color(t.text_muted));
    ui.add_space(18.0);
}

/// Where the event is: a stage, a voice channel, or elsewhere.
fn event_place_step(ui: &mut Ui, t: &Theme, d: &mut EventDraft, chans: &[(Id, u8, String)]) {
    let width = ui.available_width();
    event_heading(ui, t, "Where is your event?", "So no one gets lost on where to go.");
    let has = |k: u8| chans.iter().any(|c| c.1 == k);
    for (k, glyph, title, desc) in [
        (1u8, icon::STAGE, "Stage Channel", "For bigger audiences: speakers on stage, everyone else listens."),
        (2, icon::VOICE, "Voice Channel", "Hang out with voice, video, screen share and Go Live."),
        (3, G_PIN, "Somewhere Else", "A text channel, an external link or an in-person place."),
    ] {
        let kind = if k == 1 { channel_kind::GUILD_STAGE_VOICE } else { channel_kind::GUILD_VOICE };
        let enabled = k == 3 || has(kind);
        let (row, resp) = ui.allocate_exact_size(vec2(width, 54.0), if enabled { Sense::click() } else { Sense::hover() });
        let sel = d.kind == k;
        ui.painter().rect_filled(row, 8.0, crate::ui::motion::mix(Color32::TRANSPARENT, if sel { overlay(0.12) } else { overlay(0.06) }, crate::ui::motion::lit_if(&resp, enabled && (resp.hovered() || sel))));
        let c = pos2(row.left() + 18.0, row.top() + 18.0);
        let ring = if !enabled { t.interactive_muted } else if sel { crate::style::brand() } else { t.interactive_normal };
        ui.painter().circle_stroke(c, 9.0, Stroke::new(2.0_f32, ring));
        if sel {
            ui.painter().circle_filled(c, 9.0, crate::style::brand());
            ui.painter().circle_filled(c, 3.5, Color32::WHITE);
        }
        let fg = if enabled { t.header_primary } else { t.interactive_muted };
        ui.painter().text(pos2(row.left() + 46.0, c.y), Align2::CENTER_CENTER, glyph, icon_font(15.0), fg);
        ui.painter().text(pos2(row.left() + 60.0, c.y), Align2::LEFT_CENTER, title, strong(15.0), fg);
        let desc = if enabled { desc } else { "There are no available channels." };
        ui.painter_at(row).text(pos2(row.left() + 38.0, c.y + 21.0), Align2::LEFT_CENTER, desc, FontId::proportional(13.0), t.text_muted);
        if enabled && resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() && d.kind != k {
            d.kind = k;
            d.channel = chans.iter().find(|c| c.1 == kind).map(|c| c.0).filter(|_| k != 3);
        }
        ui.add_space(4.0);
    }
    ui.add_space(14.0);
    if d.kind == 3 {
        field_label(ui, t, "Enter a location", true);
        form_input(ui, t, &mut d.location, "Add a location, link or something.", 100, egui::Id::new("event_location"), false);
    } else {
        field_label(ui, t, "Select a channel", true);
        let want = if d.kind == 1 { channel_kind::GUILD_STAGE_VOICE } else { channel_kind::GUILD_VOICE };
        let current = d.channel.and_then(|id| chans.iter().find(|c| c.0 == id)).map(|c| c.2.clone()).unwrap_or_else(|| "Pick a channel".into());
        ui.scope(|ui| {
            input_look(ui, &t);
            ComboBox::from_id_salt("event_channel").width(width - 24.0).height(260.0).selected_text(RichText::new(current).size(14.5)).show_ui(ui, |ui| {
                for (id, _, name) in chans.iter().filter(|c| c.1 == want) {
                    ui.selectable_value(&mut d.channel, Some(*id), name.as_str());
                }
            });
        });
    }
}

/// What it's about and when. Returns whether to pick a cover image.
fn event_info_step(ui: &mut Ui, t: &Theme, d: &mut EventDraft) -> bool {
    event_heading(ui, t, "What's your event about?", "Fill in the details of your event.");
    field_label(ui, t, "Event Topic", true);
    form_input(ui, t, &mut d.name, "What's your event?", 100, egui::Id::new("event_name"), false);
    ui.add_space(16.0);
    ui.add_enabled_ui(!d.live(), |ui| date_time(ui, t, "Start Date", "Start Time", &mut d.start_date, &mut d.start_min, "event_start"));
    if d.kind == 3 {
        ui.add_space(14.0);
        date_time(ui, t, "End Date", "End Time", &mut d.end_date, &mut d.end_min, "event_end");
    }
    ui.add_space(14.0);
    field_label(ui, t, "Event Frequency", true);
    ui.scope(|ui| {
        input_look(ui, t);
        let day = d.start_date;
        let shown = d.repeat.map_or("As set on another device".to_string(), |r| r.label(day));
        ComboBox::from_id_salt("event_repeat").width(ui.available_width() - 24.0).height(260.0).selected_text(RichText::new(shown).size(14.5)).show_ui(ui, |ui| {
            for r in Repeat::choices(day) {
                ui.selectable_value(&mut d.repeat, Some(r), r.label(day));
            }
        });
    });
    // (A start moved to a weekend can't be every weekday.)
    if d.repeat.is_some_and(|r| !Repeat::choices(d.start_date).any(|c| c == r)) {
        d.repeat = Some(Repeat::Never);
    }
    ui.add_space(16.0);
    field_label(ui, t, "Description", false);
    form_input(ui, t, &mut d.description, "Tell people a little more about your event. Markdown, new lines and links work.", 1000, egui::Id::new("event_desc"), true);
    ui.add_space(16.0);
    field_label(ui, t, "Cover Image", false);
    let mut pick = false;
    if let Some((uri, _)) = &d.cover {
        let w = ui.available_width();
        let (r, _) = ui.allocate_exact_size(vec2(w, w * 0.4), Sense::hover());
        super::paint_cover(ui, r, uri, Rounding::same(6.0));
        ui.add_space(8.0);
    }
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        let has = d.cover.is_some() || d.editing.as_ref().is_some_and(|e| e["image"].is_string());
        pick = button(ui, if has { "Change Cover Image" } else { "Upload Cover Image" }, overlay(0.12), t.header_primary, vec2(170.0, 34.0), true).clicked();
        if d.cover.is_some() && button(ui, "Remove", overlay(0.12), t.header_primary, vec2(84.0, 34.0), true).clicked() {
            d.cover = None;
        }
    });
    pick
}

fn date_time(ui: &mut Ui, t: &Theme, label_d: &str, label_t: &str, date: &mut NaiveDate, mins: &mut u32, salt: &str) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 12.0;
        let half = (ui.available_width() - 12.0) / 2.0;
        ui.vertical(|ui| {
            ui.set_width(half);
            field_label(ui, t, label_d, true);
            ui.scope(|ui| {
                input_look(ui, t);
                ui.add_sized(
                    vec2(half, 38.0),
                    egui_extras::DatePickerButton::new(date).id_salt(&format!("{salt}_date")).calendar_week(false).show_icon(false).format("%-d %b %Y"),
                );
            });
        });
        ui.vertical(|ui| {
            ui.set_width(half);
            field_label(ui, t, label_t, true);
            ui.scope(|ui| {
                input_look(ui, t);
                ComboBox::from_id_salt(format!("{salt}_time")).width(half - 24.0).height(260.0).selected_text(RichText::new(clock(*mins)).size(14.5)).show_ui(ui, |ui| {
                    for m in (0..1440).step_by(15) {
                        ui.selectable_value(mins, m, clock(m));
                    }
                });
            });
        });
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use EventAct::*;

    #[test]
    fn an_events_buttons() {
        let guest = Standing { channel: Some(Id(7)), ..Default::default() };
        assert_eq!(acts(guest), (vec![Interested(true)], vec![Who, CopyLink, CopyId]));
        assert_eq!(acts(Standing { interested: true, ..guest }).0, [Interested(false)]);
        // On now: go there.
        assert_eq!(acts(Standing { live: true, ..guest }).0, [Join(Id(7))]);
        // (Somewhere outside Discord there's nothing to join.)
        assert_eq!(acts(Standing { live: true, ..Default::default() }).0, [Interested(true)]);
        let host = Standing { manages: true, ..guest };
        assert_eq!(acts(host), (vec![Interested(true), Start], vec![Who, Edit, Cancel, CopyLink, CopyId]));
        assert_eq!(acts(Standing { live: true, ..host }), (vec![End, Join(Id(7))], vec![Who, Edit, CopyLink, CopyId]));
    }

    fn at(s: &str) -> DateTime<Utc> {
        s.parse().unwrap()
    }

    fn day(s: &str) -> NaiveDate {
        s.parse().unwrap()
    }

    #[test]
    fn repeating_events_say_when_like_discord() {
        // Thursday 5 February 2026.
        let start = at("2026-02-05T18:00:00Z");
        let rule = |r: Repeat| {
            let mut v = r.rule(start, day("2026-02-05"));
            assert_eq!(v["start"], "2026-02-05T18:00:00.000Z");
            v.as_object_mut().unwrap().remove("start");
            v
        };
        assert_eq!(Repeat::Never.rule(start, day("2026-02-05")), Value::Null);
        assert_eq!(rule(Repeat::Weekly), json!({ "frequency": 2, "interval": 1, "by_weekday": [3] }));
        assert_eq!(rule(Repeat::EveryOtherWeek), json!({ "frequency": 2, "interval": 2, "by_weekday": [3] }));
        assert_eq!(rule(Repeat::Monthly), json!({ "frequency": 1, "interval": 1, "by_n_weekday": [{ "n": 1, "day": 3 }] }));
        assert_eq!(rule(Repeat::Yearly), json!({ "frequency": 0, "interval": 1, "by_month": [2], "by_month_day": [5] }));
        assert_eq!(rule(Repeat::Weekdays), json!({ "frequency": 3, "interval": 1, "by_weekday": [0, 1, 2, 3, 4] }));
        for r in [Repeat::Weekly, Repeat::EveryOtherWeek, Repeat::Monthly, Repeat::Yearly, Repeat::Weekdays] {
            assert_eq!(Repeat::of(&r.rule(start, day("2026-02-05"))), Some(r));
        }
        assert_eq!(Repeat::of(&Value::Null), Some(Repeat::Never));
        assert_eq!(Repeat::of(&json!({ "frequency": 3, "interval": 1, "by_weekday": [5, 6] })), None);
    }

    #[test]
    fn repeats_are_named_after_the_day() {
        let names: Vec<String> = Repeat::choices(day("2026-02-05")).map(|r| r.label(day("2026-02-05"))).collect();
        assert_eq!(names, ["Does not repeat", "Weekly on Thursday", "Every other Thursday", "Monthly on the first Thursday", "Annually on 5 Feb", "Every weekday (Monday to Friday)"]);
        // A Saturday isn't one of the weekdays.
        assert_eq!(Repeat::choices(day("2026-02-07")).count(), 5);
    }

    fn weekly() -> Value {
        json!({
            "id": "10", "guild_id": "1", "name": "Meetup", "description": "Come along", "status": 1, "entity_type": 2, "channel_id": "7",
            "scheduled_start_time": "2098-02-05T18:00:00+00:00", "recurrence_rule": { "start": "2098-02-05T18:00:00+00:00", "frequency": 2, "interval": 1, "by_weekday": [2] },
        })
    }

    #[test]
    fn a_new_event_says_everything() {
        let mut d = EventDraft::new(3, None);
        (d.name, d.location) = (" Meetup ".into(), "The park".into());
        assert_eq!(d.problem(2), None);
        let body = d.body().unwrap();
        assert_eq!((&body["name"], &body["entity_type"], &body["privacy_level"]), (&json!("Meetup"), &json!(3), &json!(2)));
        assert_eq!(body["entity_metadata"], json!({ "location": "The park" }));
        assert!(body["scheduled_start_time"].is_string() && body["scheduled_end_time"].is_string());
        // Nothing about what it doesn't have.
        for absent in ["description", "channel_id", "recurrence_rule", "image"] {
            assert!(body.get(absent).is_none(), "{absent}");
        }
    }

    #[test]
    fn an_edit_leaves_alone_what_stays() {
        let mut d = EventDraft::edit(&weekly());
        d.name = "Big meetup".into();
        assert_eq!(d.problem(2), None);
        assert_eq!(d.body().unwrap(), json!({ "name": "Big meetup", "description": "Come along", "entity_type": 2, "channel_id": "7", "entity_metadata": null }));
        // Moved to another time: the rule moves too.
        d.start_date = d.start_date.succ_opt().unwrap();
        let body = d.body().unwrap();
        assert!(body["scheduled_start_time"].is_string());
        assert_eq!(body["recurrence_rule"]["start"], body["scheduled_start_time"]);
        // No longer repeating.
        let mut d = EventDraft::edit(&weekly());
        d.repeat = Some(Repeat::Never);
        assert_eq!(d.body().unwrap().get("recurrence_rule"), Some(&Value::Null));
    }

    #[test]
    fn an_event_on_now_can_still_be_edited() {
        let mut e = weekly();
        (e["status"], e["scheduled_start_time"]) = (json!(2), json!("2020-02-05T18:00:00+00:00"));
        let d = EventDraft::edit(&e);
        assert_eq!(d.problem(2), None);
        assert!(d.body().unwrap().get("scheduled_start_time").is_none());
    }

    /// Weekday evenings in New York are Tuesday to Saturday in UTC, and
    /// mornings in Tokyo are Sunday to Thursday.
    #[test]
    fn weekdays_are_counted_in_utc() {
        let days = |start: &str, local: &str| Repeat::Weekdays.rule(at(start), day(local))["by_weekday"].clone();
        assert_eq!(days("2026-02-06T01:00:00Z", "2026-02-05"), json!([1, 2, 3, 4, 5]));
        assert_eq!(days("2026-02-04T23:00:00Z", "2026-02-05"), json!([6, 0, 1, 2, 3]));
    }
}
