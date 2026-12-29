//! Joining a server: its rules to agree to, its questions (Channels & Roles),
//! the channels you follow, and its guide for new members.

use super::compose_tools::checkbox;
use super::guild_pages::{button, form_input, has_feature, modal_frame, page_header, strong, GuildPage};
use crate::app::RustCord;
use crate::store::{GuildNotify, Store};
use crate::style::{icon, icon_font, medium, overlay, Theme};
use discord::model::{channel_kind, Id, ReactionEmoji};
use eframe::egui::{self, pos2, vec2, Align2, CentralPanel, Color32, CursorIcon, FontId, Frame, Margin, Rect, RichText, ScrollArea, Sense, Stroke, Ui};
use reqwest::Method;
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::HashSet;
use std::time::{Duration, Instant};

/// A server's questions, and your answers.
#[derive(Clone, Debug, Default)]
pub struct Onboarding {
    prompts: Vec<Prompt>,
    /// The options you chose.
    chosen: HashSet<Id>,
}

#[derive(Clone, Debug)]
struct Prompt {
    id: Id,
    title: String,
    /// One answer at most.
    single: bool,
    required: bool,
    /// Asked when you join; the others are only in Channels & Roles.
    joining: bool,
    options: Vec<Choice>,
}

#[derive(Clone, Debug)]
struct Choice {
    id: Id,
    title: String,
    description: String,
    emoji: Option<ReactionEmoji>,
}

impl Onboarding {
    /// Discord's onboarding object. None: the server asks nothing.
    fn read(v: &Value) -> Option<Onboarding> {
        let text = |v: &Value| v.as_str().unwrap_or_default().to_string();
        let list = |v: &Value| v.as_array().cloned().unwrap_or_default();
        let choice = |o: &Value| {
            let emoji = ReactionEmoji::deserialize(&o["emoji"]).ok().filter(|e| e.id.is_some() || e.name.is_some());
            Some(Choice { id: Id::from_value(&o["id"])?, title: text(&o["title"]), description: text(&o["description"]), emoji })
        };
        let prompt = |p: &Value| {
            Some(Prompt {
                id: Id::from_value(&p["id"])?,
                title: text(&p["title"]),
                single: p["single_select"] == true,
                required: p["required"] == true,
                joining: p["in_onboarding"] == true,
                options: list(&p["options"]).iter().filter_map(choice).collect(),
            })
        };
        let prompts: Vec<Prompt> = list(&v["prompts"]).iter().filter_map(prompt).collect();
        let chosen = list(&v["responses"]).iter().filter_map(Id::from_value).collect();
        (v["enabled"] == true && !prompts.is_empty()).then_some(Onboarding { prompts, chosen })
    }

    /// Pick an answer, or take it back.
    fn toggle(&mut self, prompt: Id, option: Id) {
        let had = self.chosen.remove(&option);
        let Some(prompt) = self.prompts.iter().find(|p| p.id == prompt) else { return };
        if prompt.single {
            self.chosen.retain(|c| !prompt.options.iter().any(|o| o.id == *c));
        }
        if !had {
            self.chosen.insert(option);
        }
    }

    fn options(&self) -> impl Iterator<Item = Id> + '_ {
        self.prompts.iter().flat_map(|p| p.options.iter().map(|o| o.id))
    }

    /// The first question you still have to answer.
    fn unanswered(&self) -> Option<&Prompt> {
        self.prompts.iter().find(|p| p.joining && p.required && !p.options.iter().any(|o| self.chosen.contains(&o.id)))
    }

    /// Your answers as Discord wants them.
    fn answers(&self, now: i64) -> Value {
        let seen = |ids: &mut dyn Iterator<Item = Id>| ids.map(|id| (id.to_string(), json!(now))).collect::<serde_json::Map<_, _>>();
        let chosen: Vec<String> = self.options().filter(|o| self.chosen.contains(o)).map(|o| o.to_string()).collect();
        json!({
            "onboarding_responses": chosen,
            "onboarding_prompts_seen": seen(&mut self.prompts.iter().map(|p| p.id)),
            "onboarding_responses_seen": seen(&mut self.options()),
        })
    }
}

/// What a server asks before you can talk: rules to agree to, and sometimes
/// questions its moderators read.
#[derive(Clone, Debug, Default)]
pub struct Rules {
    version: Value,
    about: String,
    fields: Vec<Value>,
}

impl Rules {
    fn read(v: &Value) -> Rules {
        Rules { version: v["version"].clone(), about: v["description"].as_str().unwrap_or_default().into(), fields: v["form_fields"].as_array().cloned().unwrap_or_default() }
    }

    /// Everything required has its answer.
    fn ready(&self) -> bool {
        self.fields.iter().filter(|f| f["required"] == true).all(|f| match &f["response"] {
            Value::Bool(agreed) => *agreed,
            Value::String(text) => !text.trim().is_empty(),
            answer => answer.is_number(),
        })
    }

    fn body(&self) -> Value {
        json!({ "version": self.version, "form_fields": self.fields })
    }
}

/// Everything about getting started in a server.
#[derive(Default)]
pub struct Joining {
    /// The questions of the server whose Channels & Roles is open.
    asked: Option<(Id, Onboarding)>,
    /// Your answers changed: Discord hears once you've stopped choosing.
    changed: Option<Instant>,
    /// Channels & Roles is on its Browse Channels tab.
    pub browsing: bool,
    /// The rules dialog.
    rules: Option<(Id, Rules)>,
    /// Servers whose moderators are looking at your application.
    waiting: HashSet<Id>,
    /// Servers joined just now, to show their questions when they open.
    new: HashSet<Id>,
}

/// Member flags: the server's questions answered.
const COMPLETED: u64 = 1 << 1;
const COLUMN: f32 = 640.0;

fn ask_tag(guild: Id) -> String {
    format!("join:ask:{guild}")
}

fn guide_tag(guild: Id) -> String {
    format!("join:guide:{guild}")
}

impl RustCord {
    fn has(&self, guild: Id, feature: &str) -> bool {
        self.store.guilds.get(&guild).is_some_and(|g| has_feature(&g.guild, feature))
    }

    /// The server's pages for its members: Channels & Roles (only Browse
    /// Channels where it asks nothing), and its guide.
    pub(super) fn member_pages(&self, guild: Id) -> Vec<(GuildPage, &'static str, &'static str)> {
        let mut pages = Vec::new();
        if self.has(guild, "GUILD_SERVER_GUIDE") {
            pages.push((GuildPage::Guide, icon::HOUSE, "Server Guide"));
        }
        if self.has(guild, "COMMUNITY") {
            pages.push((GuildPage::Channels, icon::LIST, if self.has(guild, "GUILD_ONBOARDING") { "Channels & Roles" } else { "Browse Channels" }));
        }
        pages
    }

    /// You haven't answered the server's questions yet.
    fn unanswered(&self, guild: Id) -> bool {
        let me = self.store.me_id().and_then(|me| self.store.members.get(&(guild, me)));
        self.has(guild, "GUILD_ONBOARDING") && me.is_some_and(|m| m.flags & COMPLETED == 0)
    }

    /// A server you're in arrived: did you join it just now?
    pub fn server_arrived(&mut self, v: &Value) {
        let recent = |at: &str| chrono::DateTime::parse_from_rfc3339(at).is_ok_and(|at| (chrono::Utc::now() - at.to_utc()).num_minutes().abs() < 5);
        if let Some(id) = Id::from_value(&v["id"]).filter(|_| v["joined_at"].as_str().is_some_and(recent)) {
            self.joining.new.insert(id);
        }
    }

    /// Load what a member page shows.
    pub(super) fn member_page_open(&mut self, guild: Id, page: GuildPage) {
        let (tag, path) = match page {
            GuildPage::Guide => (guide_tag(guild), format!("/guilds/{guild}/new-member-welcome")),
            _ if self.has(guild, "GUILD_ONBOARDING") => (ask_tag(guild), format!("/guilds/{guild}/onboarding")),
            _ => return,
        };
        if !self.api_busy(&tag) {
            self.api(&tag, Method::GET, path, None);
        }
    }

    pub(super) fn joining_tick(&mut self) {
        if let Some(g) = self.current_guild.filter(|g| self.joining.new.remove(g)) {
            if self.unanswered(g) {
                self.joining.browsing = false;
                self.open_guild_page(g, GuildPage::Channels);
            }
        }
        if let Some((GuildPage::Channels, guild)) = self.guild_pages.open.map(|(g, p, _)| (p, g)) {
            if let Some(Ok(v)) = self.api_result(&ask_tag(guild)) {
                if self.joining.asked.as_ref().is_none_or(|(g, _)| *g != guild) {
                    self.joining.asked = Onboarding::read(v).map(|o| (guild, o));
                }
            }
        }
        // (New members press Finish instead.)
        if self.joining.changed.is_some_and(|at| at.elapsed() > Duration::from_millis(1200)) {
            self.send_answers();
        }
        if let Some(Err(e)) = self.api_take("join:answers") {
            self.toast(format!("Couldn't save your answers: {e}"), true);
        }
        let Some((guild, answer)) = self.store.guild_order.clone().into_iter().find_map(|g| self.api_take(&format!("join:rules:{g}")).map(|a| (g, a))) else { return };
        match answer {
            Ok(v) => self.joining.rules = Some((guild, Rules::read(&v))),
            Err(e) => self.toast(format!("Couldn't load the server's rules: {e}"), true),
        }
    }

    fn send_answers(&mut self) {
        self.joining.changed = None;
        let Some((guild, asked)) = &self.joining.asked else { return };
        let (guild, body) = (*guild, asked.answers(chrono::Utc::now().timestamp_millis()));
        // The first answers are made, later ones changed.
        let method = if self.unanswered(guild) { Method::POST } else { Method::PUT };
        self.api("join:answers", method, format!("/guilds/{guild}/onboarding-responses"), Some(body));
        if let Some(m) = self.store.me_id().and_then(|me| self.store.members.get_mut(&(guild, me))) {
            m.flags |= COMPLETED;
        }
        // (Asked again next time: the answers there are the old ones.)
        self.api_results.remove(&ask_tag(guild));
    }

    // ---- Channels & Roles --------------------------------------------------

    pub(super) fn channels_page_ui(&mut self, ui: &mut Ui, guild: Id) {
        let t = self.theme.clone();
        let asks = self.has(guild, "GUILD_ONBOARDING");
        let first_time = self.unanswered(guild);
        let browsing = (self.joining.browsing || !asks) && !first_time;
        let mut tab = browsing;
        page_header(ui, &t, "join_header", if asks { "Channels & Roles" } else { "Browse Channels" }, Some(icon::LIST), |ui| {
            if asks && !first_time {
                ui.add_space(12.0);
                for (label, on) in [("Customize", false), ("Browse Channels", true)] {
                    let g = ui.painter().layout_no_wrap(label.into(), medium(14.0), Color32::PLACEHOLDER);
                    let (r, resp) = ui.allocate_exact_size(vec2(g.size().x + 20.0, 28.0), Sense::click());
                    ui.painter().rect_filled(r, 6.0, crate::ui::motion::mix(Color32::TRANSPARENT, if tab == on { t.bg_selected } else { t.bg_hover }, crate::ui::motion::lit_if(&resp, tab == on || resp.hovered())));
                    ui.painter().galley(r.center() - g.size() / 2.0, g, if tab == on { t.header_primary } else { t.interactive_normal });
                    if resp.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                        tab = on;
                    }
                }
            }
        });
        self.joining.browsing = tab;
        column(ui, &t, ("join_page", guild.0, browsing), |ui| {
            if browsing {
                self.browse_ui(ui, &t, guild);
            } else {
                self.questions_ui(ui, &t, guild, first_time);
            }
            ui.add_space(self.lists_bottom_gap());
        });
    }

    fn questions_ui(&mut self, ui: &mut Ui, t: &Theme, guild: Id, first_time: bool) {
        let name = self.store.guilds.get(&guild).map(|g| g.guild.name.clone()).unwrap_or_default();
        let Some((_, asked)) = self.joining.asked.as_ref().filter(|(g, _)| *g == guild) else {
            match self.api_result(&ask_tag(guild)) {
                Some(Err(e)) => ui.colored_label(t.danger, format!("Couldn't load the questions: {e}")),
                Some(Ok(_)) => ui.label(RichText::new("This server has nothing to ask.").size(16.0).color(t.text_muted)),
                None => ui.spinner(),
            };
            return;
        };
        let title = if first_time { format!("Welcome to {name}!") } else { "Customize".into() };
        ui.label(RichText::new(title).font(strong(24.0)).color(t.header_primary));
        ui.label(RichText::new("Your answers choose the channels you see and the roles you have.").size(14.0).color(t.text_muted));
        let mut picked = None;
        for prompt in asked.prompts.iter().filter(|p| p.joining || !first_time) {
            ui.add_space(28.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                ui.label(RichText::new(&prompt.title).font(strong(18.0)).color(t.header_primary));
                if prompt.required {
                    ui.label(RichText::new("*").font(strong(18.0)).color(t.danger));
                }
            });
            ui.label(RichText::new(if prompt.single { "Choose one" } else { "Choose as many as you like" }).size(13.0).color(t.text_muted));
            ui.add_space(8.0);
            let w = (ui.available_width() - 12.0) / 2.0;
            for pair in prompt.options.chunks(2) {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 12.0;
                    for option in pair {
                        if option_card(ui, t, w, option, asked.chosen.contains(&option.id)) {
                            picked = Some((prompt.id, option.id));
                        }
                    }
                });
                ui.add_space(12.0);
            }
        }
        let missing = asked.unanswered().map(|p| p.title.clone());
        if first_time {
            ui.add_space(16.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 12.0;
                if button(ui, "Finish", crate::style::brand(), Color32::WHITE, vec2(120.0, 40.0), missing.is_none()).clicked() {
                    self.send_answers();
                    self.guild_pages.open = None;
                }
                if let Some(question) = &missing {
                    ui.label(RichText::new(format!("Still to answer: {question}")).size(13.0).color(t.text_muted));
                }
            });
        }
        if let (Some((prompt, option)), Some((_, asked))) = (picked, self.joining.asked.as_mut()) {
            asked.toggle(prompt, option);
            // A required answer taken back isn't sent: Discord would refuse it.
            self.joining.changed = (!first_time && asked.unanswered().is_none()).then(Instant::now);
        }
        if self.joining.changed.is_some() {
            ui.ctx().request_repaint_after(Duration::from_millis(300));
        }
    }

    /// Every channel you can see, and whether it's in your list.
    fn browse_ui(&mut self, ui: &mut Ui, t: &Theme, guild: Id) {
        ui.label(RichText::new("Browse Channels").font(strong(24.0)).color(t.header_primary));
        ui.label(RichText::new("Tick the channels to keep in your list.").size(14.0).color(t.text_muted));
        ui.add_space(12.0);
        let all = self.store.guild_notify.get(&guild).is_none_or(|n| n.flags & GuildNotify::OPT_IN_CHANNELS_ON == 0);
        let mut show_all = all;
        checkbox(ui, t, &mut show_all, "Show all channels");
        ui.add_space(12.0);
        if show_all != all {
            self.toggle_show_all_channels(guild);
        }
        let Some(gs) = self.store.guilds.get(&guild) else { return };
        let listed = |parent: Option<Id>| {
            let mut list: Vec<_> = gs.channels.iter().filter_map(|c| self.store.channels.get(c)).collect();
            list.retain(|c| c.parent_id == parent && c.kind != channel_kind::GUILD_CATEGORY && channel_kind::is_listed(c.kind) && self.store.can_view(c));
            list.sort_by_key(|c| (channel_kind::is_voice(c.kind), c.position, c.id));
            list
        };
        let mut categories: Vec<_> = gs.channels.iter().filter_map(|c| self.store.channels.get(c)).filter(|c| c.kind == channel_kind::GUILD_CATEGORY).collect();
        categories.sort_by_key(|c| (c.position, c.id));
        let (mut follow, mut open) = (None, None);
        for category in std::iter::once(None).chain(categories.into_iter().map(Some)) {
            let channels = listed(category.map(|c| c.id));
            if channels.is_empty() {
                continue;
            }
            if let Some(c) = category {
                ui.add_space(12.0);
                let mut on = all || channels.iter().all(|c| self.store.follows(c.id));
                if browse_row(ui, t, None, &Store::channel_label(c), "", &mut on, all, c.id).0 {
                    follow = Some((c.id, on));
                }
            }
            for c in channels {
                let mut on = all || self.store.follows(c.id);
                let (ticked, opened) = browse_row(ui, t, Some(super::channel_icon(c.kind)), &Store::channel_label(c), c.topic.as_deref().unwrap_or_default(), &mut on, all, c.id);
                if ticked {
                    follow = Some((c.id, on));
                }
                if opened && !channel_kind::is_voice(c.kind) {
                    open = Some(c.id);
                }
            }
        }
        if let Some((channel, on)) = follow {
            let changes = self.store.follow_changes(guild, channel, on);
            let overrides: serde_json::Map<String, Value> = changes.iter().map(|(c, flags)| (c.to_string(), json!({ "flags": flags }))).collect();
            self.store.channel_flags.extend(changes);
            self.backend.send(crate::backend::Command::GuildSettings { guild, patch: json!({ "channel_overrides": overrides }) });
        }
        if open.is_some() {
            self.guild_pages.open = None;
            self.select_channel(open);
        }
    }

    // ---- Server Guide ------------------------------------------------------

    pub(super) fn guide_page_ui(&mut self, ui: &mut Ui, guild: Id) {
        let t = self.theme.clone();
        page_header(ui, &t, "guide_header", "Server Guide", Some(icon::HOUSE), |_| {});
        let answer = self.api_result(&guide_tag(guild)).cloned();
        let name = self.store.guilds.get(&guild).map(|g| g.guild.name.clone()).unwrap_or_default();
        let me = self.store.me.as_ref().map(|u| u.display_name().to_string()).unwrap_or_default();
        let mut open = None;
        column(ui, &t, ("guide_page", guild.0), |ui| {
            let v = match &answer {
                None => {
                    ui.spinner();
                    return;
                }
                Some(Err(e)) => {
                    ui.colored_label(t.danger, format!("Couldn't load the guide: {e}"));
                    return;
                }
                Some(Ok(v)) => v,
            };
            ui.label(RichText::new(format!("Welcome to {name}!")).font(strong(24.0)).color(t.header_primary));
            if let Some(message) = v["welcome_message"]["message"].as_str().filter(|m| !m.is_empty()) {
                ui.add_space(12.0);
                Frame::none().fill(t.bg_floating).stroke(Stroke::new(1.0_f32, t.border_subtle)).rounding(12.0).inner_margin(Margin::same(16.0)).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    let author = v["welcome_message"]["author_ids"].as_array().and_then(|a| Id::from_value(a.first()?)).and_then(|a| self.store.users.get(&a));
                    if let Some(author) = author {
                        ui.label(RichText::new(author.display_name()).font(medium(14.0)).color(t.text_muted));
                        ui.add_space(4.0);
                    }
                    ui.add(egui::Label::new(RichText::new(message.replace("[@username]", &format!("@{me}"))).size(16.0).color(t.text_normal)).wrap());
                });
            }
            for (key, title) in [("new_member_actions", "Get started"), ("resource_channels", "Server resources")] {
                let rows = v[key].as_array().map(Vec::as_slice).unwrap_or_default();
                if rows.is_empty() {
                    continue;
                }
                ui.add_space(24.0);
                ui.label(RichText::new(title).font(strong(18.0)).color(t.header_primary));
                ui.add_space(8.0);
                for row in rows {
                    let channel = Id::from_value(&row["channel_id"]).filter(|c| self.store.channels.contains_key(c));
                    let choice = Choice {
                        id: channel.unwrap_or_default(),
                        title: row["title"].as_str().unwrap_or_default().into(),
                        // (What to do there, or the channel itself.)
                        description: row["description"].as_str().filter(|d| !d.is_empty()).map(String::from).or_else(|| channel.map(|c| format!("#{}", self.store.channel_name(c)))).unwrap_or_default(),
                        emoji: ReactionEmoji::deserialize(&row["emoji"]).ok().filter(|e| e.id.is_some() || e.name.is_some()),
                    };
                    if option_card(ui, &t, ui.available_width(), &choice, false) && channel.is_some() {
                        open = channel.map(|c| (c, key == "new_member_actions"));
                    }
                    ui.add_space(8.0);
                }
            }
            ui.add_space(self.lists_bottom_gap());
        });
        if let Some((channel, action)) = open {
            if action {
                self.api("join:action", Method::POST, format!("/guilds/{guild}/new-member-action/{channel}"), None);
            }
            self.guild_pages.open = None;
            self.select_channel(Some(channel));
        }
    }

    // ---- Rules -------------------------------------------------------------

    /// Why you can't write in a server that's waiting for you to agree to its
    /// rules, in the composer's place; None: its moderators have to answer.
    pub(super) fn rules_note(&self, guild: Id) -> (&'static str, Option<&'static str>) {
        if self.joining.waiting.contains(&guild) {
            ("The moderators are looking at your application.", None)
        } else {
            ("You need to agree to the server's rules before you can talk.", Some("Complete"))
        }
    }

    pub(super) fn open_rules(&mut self, guild: Id) {
        self.api(&format!("join:rules:{guild}"), Method::GET, format!("/guilds/{guild}/member-verification?with_guild=false"), None);
    }

    pub(super) fn rules_ui(&mut self, ctx: &egui::Context) {
        let Some((guild, mut rules)) = self.joining.rules.take() else { return };
        const SENT: &str = "join:agree";
        let busy = self.api_busy(SENT);
        match self.api_take(SENT) {
            Some(Ok(v)) => {
                // Rules alone let you in at once; questions are for the moderators.
                if v["application_status"] == "APPROVED" {
                    if let Some(m) = self.store.me_id().and_then(|me| self.store.members.get_mut(&(guild, me))) {
                        m.pending = false;
                    }
                } else {
                    self.joining.waiting.insert(guild);
                    self.toast("Sent. You'll be able to talk once the moderators let you in.", false);
                }
                return;
            }
            Some(Err(e)) => self.toast(format!("Couldn't send it: {e}"), true),
            None => {}
        }
        let t = self.theme.clone();
        let name = self.store.guilds.get(&guild).map(|g| g.guild.name.clone()).unwrap_or_default();
        let mut close = ctx.input(|i| i.key_pressed(egui::Key::Escape));
        let mut send = false;
        let dim = modal_frame(ctx, &t, "rules_dialog", 520.0, |ui| {
            Frame::none().inner_margin(Margin::same(24.0)).show(ui, |ui| {
                ui.set_width(472.0);
                ui.label(RichText::new(&name).font(strong(20.0)).color(t.header_primary));
                if !rules.about.is_empty() {
                    ui.add(egui::Label::new(RichText::new(&rules.about).size(14.0).color(t.text_muted)).wrap());
                }
                ScrollArea::vertical().max_height(420.0).min_scrolled_height(420.0).show(ui, |ui| {
                    for (i, field) in rules.fields.iter_mut().enumerate() {
                        ui.add_space(16.0);
                        rules_field(ui, &t, i, field);
                    }
                });
                ui.add_space(20.0);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    send = button(ui, if busy { "Sending…" } else { "Submit" }, crate::style::brand(), Color32::WHITE, vec2(110.0, 38.0), rules.ready() && !busy).clicked();
                    close |= button(ui, "Cancel", overlay(0.12), t.header_primary, vec2(90.0, 38.0), true).clicked();
                });
            });
        });
        if send {
            self.api(SENT, Method::PUT, format!("/guilds/{guild}/requests/@me"), Some(rules.body()));
        }
        if !close && !dim {
            self.joining.rules = Some((guild, rules));
        }
    }
}

/// A scrolling page with one column in the middle.
fn column(ui: &mut Ui, t: &Theme, id: impl std::hash::Hash, body: impl FnOnce(&mut Ui)) {
    CentralPanel::default().frame(Frame::none().fill(t.page(t.bg_primary))).show_inside(ui, |ui| {
        ScrollArea::vertical().id_salt(id).auto_shrink([false, false]).show(ui, |ui| {
            let side = ((ui.available_width() - COLUMN) / 2.0).max(24.0);
            Frame::none().inner_margin(Margin { left: side, right: side, top: 32.0, bottom: 32.0 }).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.spacing_mut().item_spacing.y = 4.0;
                body(ui);
            });
        });
    });
}

/// An answer to choose, or a place to go: emoji, title, a line under it.
fn option_card(ui: &mut Ui, t: &Theme, w: f32, o: &Choice, on: bool) -> bool {
    let (r, resp) = ui.allocate_exact_size(vec2(w, 60.0), Sense::click());
    let p = ui.painter_at(r);
    let fill = if on { crate::style::brand().gamma_multiply(0.25) } else { crate::ui::motion::tint(&resp, t.bg_floating, t.bg_hover) };
    p.rect(r.shrink(0.5), 10.0, fill, Stroke::new(1.0_f32, if on { crate::style::brand() } else { t.border_subtle }));
    let mut x = r.left() + 16.0;
    if let Some(e) = &o.emoji {
        if let Some(url) = super::emoji_image(e.id, e.name.as_deref(), e.animated) {
            egui::Image::new(url).paint_at(ui, Rect::from_center_size(pos2(x + 12.0, r.center().y), vec2(24.0, 24.0)));
        }
        x += 38.0;
    }
    let text = p.with_clip_rect(r.with_max_x(r.right() - if on { 40.0 } else { 12.0 }));
    let y = if o.description.is_empty() { r.center().y } else { r.center().y - 10.0 };
    text.text(pos2(x, y), Align2::LEFT_CENTER, &o.title, medium(15.0), t.header_primary);
    text.text(pos2(x, r.center().y + 11.0), Align2::LEFT_CENTER, &o.description, FontId::proportional(13.0), t.text_muted);
    if on {
        p.text(pos2(r.right() - 22.0, r.center().y), Align2::CENTER_CENTER, icon::CHECK, icon_font(13.0), t.header_primary);
    }
    resp.on_hover_cursor(CursorIcon::PointingHand).clicked()
}

/// A channel or category in Browse Channels: (ticked or unticked, opened).
#[allow(clippy::too_many_arguments)]
fn browse_row(ui: &mut Ui, t: &Theme, glyph: Option<&str>, name: &str, topic: &str, on: &mut bool, fixed: bool, id: Id) -> (bool, bool) {
    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), if glyph.is_some() { 44.0 } else { 30.0 }), Sense::click());
    let p = ui.painter_at(r);
    let clip = p.with_clip_rect(r.with_max_x(r.right() - 48.0));
    match glyph {
        Some(glyph) => {
            p.rect(r.shrink(0.5), 8.0, crate::ui::motion::tint(&resp, t.bg_floating, t.bg_hover), Stroke::new(1.0_f32, t.border_subtle));
            p.text(pos2(r.left() + 20.0, r.center().y), Align2::CENTER_CENTER, glyph, icon_font(16.0), t.channel_default);
            let end = clip.text(pos2(r.left() + 38.0, r.center().y), Align2::LEFT_CENTER, name, medium(15.0), t.header_primary).right();
            super::paint_text_emoji(ui, &clip, pos2(end + 10.0, r.center().y), &topic.replace('\n', " "), FontId::proportional(13.0), t.text_muted);
        }
        None => {
            clip.text(pos2(r.left() + 2.0, r.center().y), Align2::LEFT_CENTER, name, medium(14.0), t.text_muted);
        }
    }
    let mut ticked = false;
    // (With every channel showing there's nothing to tick.)
    if !fixed {
        let b = Rect::from_center_size(pos2(r.right() - 22.0, r.center().y), vec2(20.0, 20.0));
        let tick = ui.interact(b.expand(6.0), egui::Id::new(("browse_tick", id.0)), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
        if *on {
            p.rect_filled(b, 5.0, crate::style::brand());
            p.text(b.center(), Align2::CENTER_CENTER, icon::CHECK, icon_font(11.0), Color32::WHITE);
        } else {
            p.rect_stroke(b, 5.0, Stroke::new(1.5_f32, crate::ui::motion::tint(&tick, t.interactive_normal, t.interactive_hover)));
        }
        ticked = tick.clicked();
        *on ^= ticked;
    }
    let opened = !ticked && glyph.is_some() && resp.on_hover_cursor(CursorIcon::PointingHand).clicked();
    (ticked, opened)
}

/// One of a server's questions, answered in its `response`.
fn rules_field(ui: &mut Ui, t: &Theme, i: usize, field: &mut Value) {
    let kind = field["field_type"].as_str().unwrap_or_default().to_string();
    let strings = |v: &Value| v.as_array().into_iter().flatten().filter_map(Value::as_str).map(String::from).collect::<Vec<_>>();
    ui.label(RichText::new(field["label"].as_str().unwrap_or_default()).font(medium(15.0)).color(t.header_primary));
    if let Some(more) = field["description"].as_str().filter(|d| !d.is_empty()) {
        ui.label(RichText::new(more).size(13.0).color(t.text_muted));
    }
    ui.add_space(6.0);
    match kind.as_str() {
        "TERMS" => {
            Frame::none().fill(t.input_bg).rounding(8.0).inner_margin(Margin::same(12.0)).show(ui, |ui| {
                ui.set_width(ui.available_width());
                for (n, rule) in strings(&field["values"]).iter().enumerate() {
                    ui.add(egui::Label::new(RichText::new(format!("{}. {rule}", n + 1)).size(14.0).color(t.text_normal)).wrap());
                    ui.add_space(6.0);
                }
            });
            ui.add_space(6.0);
            let mut agreed = field["response"] == true;
            if checkbox(ui, t, &mut agreed, "I have read and agree to the rules").clicked() {
                field["response"] = json!(agreed);
            }
        }
        "MULTIPLE_CHOICE" => {
            for (n, choice) in strings(&field["choices"]).iter().enumerate() {
                let mut on = field["response"].as_u64() == Some(n as u64);
                if checkbox(ui, t, &mut on, choice).clicked() {
                    field["response"] = if on { json!(n) } else { Value::Null };
                }
            }
        }
        "TEXT_INPUT" | "PARAGRAPH" => {
            let long = kind == "PARAGRAPH";
            let mut text = field["response"].as_str().unwrap_or_default().to_string();
            let hint = field["placeholder"].as_str().unwrap_or("Your answer").to_string();
            if form_input(ui, t, &mut text, &hint, if long { 1000 } else { 150 }, egui::Id::new(("rules_text", i)), long).changed() {
                field["response"] = json!(text);
            }
        }
        // (A verified email or phone: Discord checks that itself.)
        _ => {
            ui.label(RichText::new("Checked by Discord on your account.").size(13.0).color(t.text_muted));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn asked() -> Onboarding {
        Onboarding::read(&json!({
            "enabled": true,
            "prompts": [
                { "id": "1", "title": "What do you use?", "single_select": false, "required": true, "in_onboarding": true, "options": [
                    { "id": "11", "title": "Rust", "description": "The crab", "emoji": { "id": null, "name": "🦀" } },
                    { "id": "12", "title": "C", "description": null },
                ] },
                { "id": "2", "title": "Your team", "single_select": true, "required": false, "in_onboarding": false, "options": [
                    { "id": "21", "title": "Red" }, { "id": "22", "title": "Blue" },
                ] },
            ],
            "responses": ["22"],
        }))
        .unwrap()
    }

    #[test]
    fn questions_and_your_answers() {
        let o = asked();
        assert_eq!(o.prompts.len(), 2);
        let first = &o.prompts[0];
        assert!(first.required && first.joining && !first.single);
        assert_eq!((first.options[0].title.as_str(), first.options[0].description.as_str()), ("Rust", "The crab"));
        assert_eq!(first.options[0].emoji.as_ref().and_then(|e| e.name.as_deref()), Some("🦀"));
        assert_eq!(first.options[1].description, "");
        assert_eq!(o.chosen, HashSet::from([Id(22)]));
        // Nothing to ask.
        assert!(Onboarding::read(&json!({ "enabled": false, "prompts": [{ "id": "1", "options": [] }] })).is_none());
        assert!(Onboarding::read(&json!({ "enabled": true, "prompts": [] })).is_none());
    }

    #[test]
    fn choosing_answers() {
        let mut o = asked();
        assert_eq!(o.unanswered().map(|p| p.id), Some(Id(1)));
        o.toggle(Id(1), Id(11));
        o.toggle(Id(1), Id(12));
        assert!(o.unanswered().is_none());
        // One answer at most: the other goes; the same again, none.
        o.toggle(Id(2), Id(21));
        assert_eq!(o.chosen, HashSet::from([Id(11), Id(12), Id(21)]));
        o.toggle(Id(2), Id(21));
        assert_eq!(o.chosen, HashSet::from([Id(11), Id(12)]));
    }

    #[test]
    fn answers_go_with_when_you_saw_them() {
        let mut o = asked();
        o.toggle(Id(1), Id(11));
        assert_eq!(
            o.answers(7),
            json!({
                "onboarding_responses": ["11", "22"],
                "onboarding_prompts_seen": { "1": 7, "2": 7 },
                "onboarding_responses_seen": { "11": 7, "12": 7, "21": 7, "22": 7 },
            })
        );
    }

    #[test]
    fn rules_wait_for_every_required_answer() {
        let mut r = Rules::read(&json!({ "version": "2022-12-21T16:08:17+00:00", "description": "Aliens", "form_fields": [
            { "field_type": "TERMS", "label": "Rules", "required": true, "values": ["Be nice"] },
            { "field_type": "TEXT_INPUT", "label": "Why?", "required": true },
            { "field_type": "MULTIPLE_CHOICE", "label": "Which?", "required": false, "choices": ["Alien", "E.T."] },
        ] }));
        assert_eq!(r.about, "Aliens");
        assert!(!r.ready());
        r.fields[0]["response"] = json!(true);
        r.fields[1]["response"] = json!("  ");
        assert!(!r.ready(), "blank isn't an answer");
        r.fields[1]["response"] = json!("because");
        assert!(r.ready());
        let body = r.body();
        assert_eq!(body["version"], "2022-12-21T16:08:17+00:00");
        assert_eq!(body["form_fields"][0], json!({ "field_type": "TERMS", "label": "Rules", "required": true, "values": ["Be nice"], "response": true }));
        // Unticked again: the terms aren't agreed to.
        r.fields[0]["response"] = json!(false);
        assert!(!r.ready());
    }
}
