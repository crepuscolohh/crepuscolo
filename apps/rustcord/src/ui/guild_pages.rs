//! A server's channel-list header (banner, Boost Goal bar, and the Events /
//! Server Shop / Members / Server Boosts rows) and what those rows open:
//! RustCord's own Server Boosts page, Discord's Members table and the Server
//! Shop in place of the chat (the Events popup is in `events`).

use super::popups::group_digits;
use super::paint_avatar;
use crate::app::RustCord;
use crate::style::{icon, icon_font, overlay, Theme};
use chrono::{DateTime, Local, NaiveDate, TimeZone, Utc};
use discord::model::{permissions, Guild, Id, Role, User};
use eframe::egui::{
    self, pos2, vec2, Align2, CentralPanel, Color32, ComboBox, FontId, Frame, Key, Margin, Order, Pos2, Rect, Response,
    RichText, Rounding, ScrollArea, Sense, Shadow, Stroke, TextEdit, TopBottomPanel, Ui,
};
use reqwest::Method;
use serde::Deserialize;
use serde_json::{json, Value};
use std::time::{Duration, Instant};

/// Permission bits `discord::model::permissions` doesn't name.
pub const KICK_MEMBERS: u64 = 1 << 1;
pub const BAN_MEMBERS: u64 = 1 << 2;
pub const MANAGE_EVENTS: u64 = 1 << 33;
pub const MODERATE_MEMBERS: u64 = 1 << 40;
pub const CREATE_EVENTS: u64 = 1 << 44;

pub(super) const GREEN: Color32 = Color32::from_rgb(0x23, 0xa5, 0x5a);

/// The banner at the top of the channel list (Discord's proportions).
/// Discord's sidebar banner height.
pub(super) const BANNER_H: f32 = 130.0;

/// Boosts each level needs, in total (Discord's thresholds).
pub const LEVELS: [u32; 3] = [2, 7, 14];
// Segoe Fluent glyphs.
const G_CALENDAR: &str = "\u{E787}";
const G_LINK: &str = "\u{E71B}";
const G_LEFT: &str = "\u{E76B}";
const G_OPEN: &str = "\u{E8A7}";
const G_CONTACT: &str = "\u{E77B}";
const G_DOWNLOAD: &str = "\u{E896}";
/// A page shown in place of the chat.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum GuildPage {
    Members,
    Boosts,
    Shop,
    /// Channels & Roles: the server's questions, and the channels you follow.
    Channels,
    Guide,
}

#[derive(Default)]
pub struct GuildPages {
    /// The page in place of the chat: server, page, and the channel that was
    /// open then (going to any other channel or server leaves the page).
    pub open: Option<(Id, GuildPage, Option<Id>)>,
    pub events: Option<super::events::EventsPopup>,
    /// The event whose Interested button Discord is hearing about: server,
    /// event, what it was set to.
    pub interest: Option<(Id, Id, bool)>,
    pub members: Option<MembersPage>,
    /// The Server Boosts page (what Discord sent for it, the perks pop-up).
    pub boosts: super::boosts::BoostsState,
    /// Positions before a drag-and-drop reorder, put back if Discord refuses it.
    pub reorder_undo: Vec<(Id, i32, Option<Id>)>,
}

/// Discord's Members table.
pub struct MembersPage {
    pub guild: Id,
    pub search: String,
    /// When the search box last changed (searches are debounced).
    pub edited: Option<Instant>,
    /// The search the rows are for.
    pub query: String,
    /// Discord's member sort: 1 newest members, 2 oldest members, 3 newest
    /// accounts, 4 oldest accounts.
    pub sort: u8,
    pub page: usize,
    pub per_page: usize,
    pub rows: Vec<MemberRow>,
    pub total: Option<u64>,
    /// Request counter: answers to older searches are dropped.
    pub seq: u64,
    pub loading: bool,
    pub append: bool,
    /// No more pages to fetch.
    pub exhausted: bool,
    pub error: Option<String>,
    /// Discord is still indexing the server: ask again then.
    pub retry_at: Option<Instant>,
    /// Showing members RustCord already knew (member search failed).
    pub fallback: bool,
}

impl MembersPage {
    fn new(guild: Id) -> Self {
        MembersPage {
            guild,
            search: String::new(),
            edited: None,
            query: String::new(),
            sort: 1,
            page: 0,
            per_page: 12,
            rows: Vec::new(),
            total: None,
            seq: 0,
            loading: false,
            append: false,
            exhausted: false,
            error: None,
            retry_at: None,
            fallback: false,
        }
    }
}

#[derive(Clone)]
pub struct MemberRow {
    pub user: User,
    pub nick: Option<String>,
    pub roles: Vec<Id>,
    pub joined: Option<DateTime<Utc>>,
    pub invite: Option<String>,
    /// Discord's join source type (bot, discovery, invite, vanity URL…).
    pub source: Option<u64>,
}

// ---- small helpers ------------------------------------------------------

pub(super) fn strong(s: f32) -> FontId {
    FontId::new(s, egui::FontFamily::Name(crate::style::BOLD.into()))
}

pub(super) fn rgb(c: u32) -> Color32 {
    Color32::from_rgb((c >> 16) as u8, (c >> 8) as u8, c as u8)
}

fn shadow() -> Shadow {
    Shadow { offset: vec2(0.0, 8.0), blur: 24.0, spread: 0.0, color: Color32::from_black_alpha(140) }
}

pub(super) fn parse_time(s: &str) -> Option<DateTime<Utc>> {
    DateTime::parse_from_rfc3339(s).ok().map(|d| d.with_timezone(&Utc))
}

pub(super) fn local_at(date: NaiveDate, minutes: u32) -> Option<DateTime<Local>> {
    date.and_hms_opt(minutes / 60, minutes % 60, 0).and_then(|n| Local.from_local_datetime(&n).earliest())
}

pub(super) fn clock(minutes: u32) -> String {
    let t = chrono::NaiveTime::from_hms_opt(minutes / 60, minutes % 60, 0).unwrap_or_default();
    t.format(if super::hour24() { "%H:%M" } else { "%-I:%M %p" }).to_string()
}

/// Discord's Members table times: "17 hrs ago", "4 months ago".
fn ago(secs: i64) -> String {
    let s = secs.max(0);
    let (n, one, many) = match s {
        s if s < 60 => return "just now".into(),
        s if s < 3_600 => (s / 60, "min", "mins"),
        s if s < 86_400 => (s / 3_600, "hr", "hrs"),
        s if s < 86_400 * 30 => (s / 86_400, "day", "days"),
        s if s < 86_400 * 365 => (s / (86_400 * 30), "month", "months"),
        s => (s / (86_400 * 365), "year", "years"),
    };
    format!("{n} {} ago", if n == 1 { one } else { many })
}

pub(super) fn has_feature(g: &Guild, f: &str) -> bool {
    g.features.as_ref().is_some_and(|v| v.iter().any(|x| x == f))
}

/// Boost level and count (the level from Discord when it says, else from the count).
pub(super) fn boost_level(g: &Guild) -> (u8, u32) {
    let boosts = g.premium_subscription_count.unwrap_or(0);
    let tier = g.premium_tier.unwrap_or_else(|| LEVELS.iter().filter(|n| boosts >= **n).count() as u8);
    (tier.min(3), boosts)
}

/// Members page: Discord shows it to moderators.
fn can_see_members(perms: u64) -> bool {
    perms & (permissions::MANAGE_GUILD | KICK_MEMBERS | BAN_MEMBERS | MODERATE_MEMBERS) != 0
}

/// Server Shop row, as Discord shows it: the server sells something, or it's
/// eligible for creator monetization and you could set a shop up. (A server
/// without either has no row, even for its owner.)
fn shows_shop(g: &Guild, perms: u64) -> bool {
    ["CREATOR_STORE_PAGE", "PRODUCTS_AVAILABLE_FOR_PURCHASE", "ROLE_SUBSCRIPTIONS_AVAILABLE_FOR_PURCHASE"]
        .iter()
        .any(|f| has_feature(g, f))
        || (["CREATOR_MONETIZABLE", "CREATOR_MONETIZABLE_PROVISIONAL", "ROLE_SUBSCRIPTIONS_ENABLED"].iter().any(|f| has_feature(g, f))
            && perms & permissions::MANAGE_GUILD != 0)
}



/// A rounded rect filled with a left → right gradient.
fn gradient_rrect(painter: &egui::Painter, rect: Rect, r: f32, left: Color32, right: Color32) {
    let mut outline = Vec::new();
    egui::epaint::tessellator::path::rounded_rectangle(&mut outline, rect, Rounding::same(r));
    let color = |x: f32| left.lerp_to_gamma(right, ((x - rect.left()) / rect.width().max(1.0)).clamp(0.0, 1.0));
    let mut mesh = egui::Mesh::default();
    mesh.colored_vertex(rect.center(), color(rect.center().x));
    for p in &outline {
        mesh.colored_vertex(*p, color(p.x));
    }
    let n = outline.len() as u32;
    for i in 0..n {
        mesh.add_triangle(0, 1 + i, 1 + (i + 1) % n);
    }
    painter.add(egui::Shape::mesh(mesh));
}

fn hexagon(c: Pos2, r: f32) -> Vec<Pos2> {
    (0..6)
        .map(|i| {
            let a = std::f32::consts::FRAC_PI_3 * i as f32 - std::f32::consts::FRAC_PI_2;
            c + vec2(a.cos() * r * 0.9, a.sin() * r)
        })
        .collect()
}

/// Discord's Server Boost gem: a hexagon outline with a solid core.
pub(super) fn paint_boost_gem(p: &egui::Painter, c: Pos2, size: f32, color: Color32) {
    let r = size / 2.0;
    p.add(egui::Shape::closed_line(hexagon(c, r), Stroke::new((size / 9.0).max(1.4), color)));
    p.add(egui::Shape::convex_polygon(hexagon(c, r * 0.42), color, Stroke::NONE));
}

/// A 4-point sparkle.
fn paint_sparkle(p: &egui::Painter, c: Pos2, r: f32, color: Color32) {
    let k = r * 0.28;
    let pts = vec![c + vec2(0.0, -r), c + vec2(k, -k), c + vec2(r, 0.0), c + vec2(k, k), c + vec2(0.0, r), c + vec2(-k, k), c + vec2(-r, 0.0), c + vec2(-k, -k)];
    p.add(egui::Shape::convex_polygon(pts, color, Stroke::NONE));
}

/// A flat rounded button. Returns its response.
pub(super) fn button(ui: &mut Ui, label: &str, fill: Color32, fg: Color32, size: egui::Vec2, enabled: bool) -> Response {
    let (r, resp) = ui.allocate_exact_size(size, if enabled { Sense::click() } else { Sense::hover() });
    let fill = if !enabled { fill.gamma_multiply(0.5) } else { super::motion::tint(&resp, fill, fill.lerp_to_gamma(Color32::BLACK, 0.12)) };
    // It gives a little when pressed.
    let down = super::motion::hover(ui.ctx(), (resp.id, "down"), resp.is_pointer_button_down_on());
    ui.painter().rect_filled(r.shrink(down), 8.0, fill);
    ui.painter().text(r.center(), Align2::CENTER_CENTER, label, strong(14.0), if enabled { fg } else { fg.gamma_multiply(0.6) });
    if enabled {
        resp.on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        resp
    }
}

/// Buttons and combo boxes styled as Discord's form inputs.
pub(super) fn input_look(ui: &mut Ui, t: &Theme) {
    ui.style_mut().spacing.button_padding = vec2(12.0, 9.0);
    let w = &mut ui.visuals_mut().widgets;
    for s in [&mut w.inactive, &mut w.hovered, &mut w.active, &mut w.open] {
        s.weak_bg_fill = t.input_bg;
        s.bg_fill = t.input_bg;
        s.rounding = Rounding::same(8.0);
        s.expansion = 0.0;
    }
    w.inactive.bg_stroke = Stroke::new(1.0_f32, t.border_subtle);
    w.hovered.bg_stroke = Stroke::new(1.0_f32, t.interactive_muted);
    w.open.bg_stroke = Stroke::new(1.0_f32, crate::style::brand());
}

/// A dark, rounded text input like Discord's forms.
pub(super) fn form_input(ui: &mut Ui, t: &Theme, text: &mut String, hint: &str, max: usize, id: egui::Id, multiline: bool) -> Response {
    let out = Frame::none()
        .fill(t.input_bg)
        .rounding(8.0)
        .stroke(Stroke::new(1.0_f32, t.border_subtle))
        .inner_margin(Margin::symmetric(10.0, 9.0))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            let edit = if multiline { TextEdit::multiline(text).desired_rows(4) } else { TextEdit::singleline(text) };
            ui.add(
                edit.id(id)
                    .frame(false)
                    .desired_width(ui.available_width())
                    .hint_text(RichText::new(hint).color(t.text_muted))
                    .font(FontId::proportional(15.0))
                    .text_color(t.text_normal)
                    .char_limit(max),
            )
        });
    if out.inner.has_focus() {
        ui.painter().rect_stroke(out.response.rect, 8.0, Stroke::new(1.0_f32, crate::style::brand()));
    }
    out.inner
}

pub(super) fn field_label(ui: &mut Ui, t: &Theme, text: &str, required: bool) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 2.0;
        ui.label(RichText::new(text).font(strong(13.0)).color(t.header_secondary));
        if required {
            ui.label(RichText::new("*").font(strong(13.0)).color(t.danger));
        }
    });
    ui.add_space(6.0);
}

/// The 48px page header: icon, title, bottom border.
pub(super) fn page_header(ui: &mut Ui, t: &Theme, id: &str, title: &str, glyph: Option<&str>, right: impl FnOnce(&mut Ui)) {
    TopBottomPanel::top(egui::Id::new(id))
        .exact_height(super::HEADER)
        .frame(Frame::none().fill(t.page(t.bg_primary)).inner_margin(Margin::symmetric(16.0, 0.0)))
        .show_inside(ui, |ui| {
            let full = ui.max_rect().expand2(vec2(16.0, 0.0));
            ui.painter().hline(full.x_range(), full.bottom() - 0.5, Stroke::new(1.0_f32, t.border_subtle));
            ui.horizontal_centered(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                let (r, _) = ui.allocate_exact_size(vec2(22.0, 22.0), Sense::hover());
                match glyph {
                    Some(g) => {
                        ui.painter().text(r.center(), Align2::CENTER_CENTER, g, icon_font(19.0), t.text_muted);
                    }
                    None => paint_boost_gem(ui.painter(), r.center(), 18.0, t.text_muted),
                }
                ui.label(RichText::new(title).font(strong(16.0)).color(t.header_primary));
                right(ui);
            });
        });
}

/// Paint the header's part of the server banner (top of the channel list).
/// `scroll`: how far the channel list is scrolled.
/// How much of the server banner still shows after scrolling the channel list
/// by `scroll` px: Discord fades it out over the first 88 px.
pub(super) fn banner_visibility(scroll: f32) -> f32 {
    (1.0 - scroll / 88.0).clamp(0.0, 1.0)
}

/// Discord's server banner at the top of the channel list, behind the header
/// and the list's first rows (`area` is the whole sidebar column): 130 px tall,
/// sliding up 90 px over the first 88 px of scrolling while it fades out.
pub(super) fn paint_sidebar_banner(ui: &Ui, area: Rect, url: &str, scroll: f32) {
    let opacity = banner_visibility(scroll);
    if opacity <= 0.0 {
        return;
    }
    let shift = (scroll * 90.0 / 88.0).clamp(0.0, 90.0);
    let rect = Rect::from_min_size(pos2(area.left(), area.top() - shift), vec2(area.width(), BANNER_H));
    let img = egui::Image::new(url.to_string());
    if let Ok(egui::load::TexturePoll::Ready { texture }) = img.load_for_size(ui.ctx(), rect.size()) {
        // object-fit: cover.
        let (tw, th) = (texture.size.x.max(1.0), texture.size.y.max(1.0));
        let scale = (rect.width() / tw).max(rect.height() / th);
        let (vw, vh) = ((rect.width() / scale / tw).min(1.0), (rect.height() / scale / th).min(1.0));
        let uv = Rect::from_min_max(pos2((1.0 - vw) / 2.0, (1.0 - vh) / 2.0), pos2((1.0 + vw) / 2.0, (1.0 + vh) / 2.0));
        // What shows of it: inside the column, under its rounded top-left corner.
        let shown = rect.intersect(area);
        if shown.height() <= 0.5 {
            return;
        }
        let mut outline = Vec::new();
        egui::epaint::tessellator::path::rounded_rectangle(&mut outline, shown, Rounding { nw: 8.0, ..Rounding::ZERO });
        let tint = Color32::WHITE.gamma_multiply(opacity);
        let uv_at = |p: egui::Pos2| {
            pos2(
                uv.left() + (p.x - rect.left()) / rect.width() * uv.width(),
                uv.top() + (p.y - rect.top()) / rect.height() * uv.height(),
            )
        };
        let mut mesh = egui::Mesh::with_texture(texture.id);
        mesh.vertices.push(egui::epaint::Vertex { pos: shown.center(), uv: uv_at(shown.center()), color: tint });
        for q in &outline {
            mesh.vertices.push(egui::epaint::Vertex { pos: *q, uv: uv_at(*q), color: tint });
        }
        let n = outline.len() as u32;
        for i in 0..n {
            mesh.add_triangle(0, 1 + i, 1 + (i + 1) % n);
        }
        ui.painter().with_clip_rect(area.intersect(ui.clip_rect())).add(egui::Shape::mesh(mesh));
    }
}

/// The soft dark ellipse Discord puts behind the server name over a banner
/// (black 52 %, blurred 10 px; 1.5 × the sidebar wide, twice the header tall).
pub(super) fn paint_header_shadow(painter: &egui::Painter, header: Rect, opacity: f32) {
    if opacity <= 0.0 {
        return;
    }
    let center = pos2(header.center().x, header.top() + 4.0);
    let (rx, ry, blur) = (header.width() * 0.75, super::HEADER + 1.0, 10.0);
    let core = Color32::from_black_alpha((0.52 * opacity * 255.0) as u8);
    let mut mesh = egui::Mesh::default();
    mesh.colored_vertex(center, core);
    let n = 48u32;
    // Inner ring at full strength, outer ring clear: a blurred edge.
    for ring in 0..2 {
        let (sx, sy, c) = if ring == 0 { (rx - blur, ry - blur, core) } else { (rx + blur, ry + blur, Color32::TRANSPARENT) };
        for i in 0..n {
            let a = i as f32 / n as f32 * std::f32::consts::TAU;
            mesh.colored_vertex(center + vec2(a.cos() * sx, a.sin() * sy), c);
        }
    }
    for i in 0..n {
        let j = (i + 1) % n;
        mesh.add_triangle(0, 1 + i, 1 + j);
        mesh.add_triangle(1 + i, 1 + n + i, 1 + n + j);
        mesh.add_triangle(1 + i, 1 + n + j, 1 + j);
    }
    painter.add(egui::Shape::mesh(mesh));
}

/// The "Boost Goal" bar. Discord's goal is everything Boosts can buy: Level 3
/// (14) plus every standalone perk (Server Tag 3, Enhanced Role Styles 3 and
/// the four badge packs 3 + 5 + 3 + 2), 33 in all; a server Discord gives
/// Level 3 for free only counts the perks.
/// Discord's boost progress pill: the panel surface, a pink fill (40 % at its
/// leading edge fading to 10 %) inset 2 px, 12 px semibold labels and a chevron.
fn paint_boost_bar(ui: &Ui, bar: Rect, goal: u32, boosts: u32, hovered: bool, t: &Theme) {
    let p = ui.painter();
    let label = if boosts >= goal { "Boost Goal \u{1F389}" } else { "Boost Goal" };
    let right = if boosts >= goal { format!("{boosts} Boosts") } else { format!("{boosts}/{goal} Boosts") };
    let frac = (boosts as f32 / goal.max(1) as f32).clamp(0.0, 1.0);
    let h = bar.height();
    if !super::paint_theme_surface(ui.ctx(), p, bar, h / 2.0, super::surface::PANEL, t) {
        p.rect_filled(bar, h / 2.0, t.bg_secondary_alt);
    }
    if hovered {
        p.rect_filled(bar, h / 2.0, t.bg_hover);
    }
    if frac > 0.0 {
        let inner = bar.shrink(2.0);
        let fill = Rect::from_min_size(inner.min, vec2((inner.width() * frac).max(inner.height()).min(inner.width()), inner.height()));
        let pink = |a: f32| crate::style::rgba(255, 76, 210, (a * 255.0) as u8);
        gradient_rrect(p, fill, fill.height() / 2.0, pink(0.1), pink(0.4));
    }
    let text = t.text_normal;
    super::paint_text_emoji(ui, p, pos2(bar.left() + 8.0, bar.center().y), label, strong(12.0), text);
    p.text(pos2(bar.right() - 14.0, bar.center().y), Align2::CENTER_CENTER, icon::CHEVRON, icon_font(9.0), text);
    p.text(pos2(bar.right() - 22.0, bar.center().y), Align2::RIGHT_CENTER, right, strong(12.0), text);
}

/// One fixed row under the banner (Events, Server Shop, …).
fn header_row(ui: &mut Ui, t: &Theme, glyph: Option<&str>, label: &str, selected: bool) -> Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 34.0), Sense::click());
    let inner = Rect::from_min_max(pos2(rect.left() + 8.0, rect.top() + 1.0), pos2(rect.right() - 8.0, rect.bottom() - 1.0));
    // Same metrics as a channel row (Discord: 20 px icon 8 px in, 16 px medium at 36 px).
    ui.painter().rect_filled(inner, 8.0, crate::ui::motion::mix(Color32::TRANSPARENT, if selected { t.bg_selected } else { t.bg_hover }, crate::ui::motion::lit_if(&resp, selected || resp.hovered())));
    let fg = if selected {
        t.interactive_active
    } else if resp.hovered() {
        t.interactive_hover
    } else {
        t.channel_default
    };
    let c = pos2(inner.left() + 18.0, inner.center().y);
    match glyph {
        Some(g) => {
            ui.painter().text(c, Align2::CENTER_CENTER, g, icon_font(20.0), fg);
        }
        None => paint_boost_gem(ui.painter(), c, 20.0, fg),
    }
    let font = if selected { strong(16.0) } else { crate::style::medium(16.0) };
    ui.painter().text(pos2(inner.left() + 36.0, inner.center().y), Align2::LEFT_CENTER, label, font, fg);
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Body of POST /guilds/{id}/members-search (see the report for what is
/// assumed about it).
fn members_search_body(query: &str, sort: u8, limit: u32, cursor: Option<&MemberRow>) -> Value {
    let mut body = json!({ "limit": limit, "sort": sort, "or_query": {}, "and_query": {} });
    let q = query.trim();
    if !q.is_empty() {
        if q.len() >= 15 && q.chars().all(|c| c.is_ascii_digit()) {
            body["and_query"] = json!({ "user_id": { "or_query": [q] } });
        } else {
            body["and_query"] = json!({ "usernames": { "or_query": [q] } });
        }
    }
    if let (Some(last), true) = (cursor, sort <= 2) {
        let at = json!({
            "guild_joined_at": last.joined.map(|j| j.timestamp_millis()).unwrap_or(0),
            "user_id": last.user.id.to_string(),
        });
        // Newest first: the next page joined before the last row.
        body[if sort == 2 { "after" } else { "before" }] = at;
    }
    body
}

fn parse_member_rows(v: &Value) -> Vec<MemberRow> {
    v["members"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|m| {
            let mem = &m["member"];
            let user = User::deserialize(&mem["user"]).ok().filter(|u| u.id.0 != 0)?;
            Some(MemberRow {
                user,
                nick: mem["nick"].as_str().map(String::from),
                roles: mem["roles"].as_array().map(|a| a.iter().filter_map(Id::from_value).collect()).unwrap_or_default(),
                joined: mem["joined_at"].as_str().and_then(parse_time),
                invite: m["source_invite_code"].as_str().filter(|s| !s.is_empty()).map(String::from),
                source: m["join_source_type"].as_u64(),
            })
        })
        .collect()
}

/// How someone joined: (glyph, text).
fn join_method(row: &MemberRow) -> (Option<&'static str>, String) {
    if let Some(code) = &row.invite {
        return (Some(G_LINK), code.clone());
    }
    let text = match row.source {
        Some(1) => "Bot",
        Some(2) => "Integration",
        Some(3) => "Server Discovery",
        Some(4) => "Student Hub",
        Some(5) => "Invite",
        Some(6) => "Vanity URL",
        Some(7) => "Manual approval",
        _ => "Unknown",
    };
    (None, text.to_string())
}

struct Product {
    name: String,
    description: String,
    price: Option<String>,
    role: bool,
}

fn price_text(cents: u64, currency: &str) -> String {
    let amount = format!("{}.{:02}", cents / 100, cents % 100);
    match currency.to_ascii_lowercase().as_str() {
        "usd" => format!("${amount}"),
        "eur" => format!("€{amount}"),
        "gbp" => format!("£{amount}"),
        other => format!("{amount} {}", other.to_uppercase()),
    }
}

fn parse_products(v: &Value) -> Vec<Product> {
    let list = v.as_array().or_else(|| v["listings"].as_array()).or_else(|| v["products"].as_array());
    list.into_iter()
        .flatten()
        .filter(|p| p["published"].as_bool() != Some(false) || p.get("published").is_none())
        .map(|p| {
            let cents = p["price_tier"].as_u64().or_else(|| p["price"]["amount"].as_u64());
            Product {
                name: p["name"].as_str().unwrap_or("Product").to_string(),
                description: p["description"].as_str().unwrap_or_default().to_string(),
                price: cents.map(|c| price_text(c, p["price"]["currency"].as_str().unwrap_or("usd"))),
                role: Id::from_value(&p["role_id"]).is_some(),
            }
        })
        .collect()
}

/// Modal chrome over a dimmed window. The card is a sublayer of the dim, so
/// it always sits right above it (a press on the dim raises the dim) while
/// its own drop-downs can still open on top. Returns whether the dim was
/// clicked.
pub(super) fn modal_frame(ctx: &egui::Context, t: &Theme, id: &str, width: f32, body: impl FnOnce(&mut Ui)) -> bool {
    let screen = ctx.screen_rect();
    let dim = egui::Area::new(egui::Id::new((id, "dim"))).order(Order::Foreground).fixed_pos(screen.min).show(ctx, |ui| {
        let (_, r) = ui.allocate_exact_size(screen.size(), Sense::click());
        ui.painter().rect_filled(screen, 0.0, Color32::from_black_alpha(170));
        r.clicked()
    });
    let area = egui::Area::new(egui::Id::new(id)).order(Order::Foreground).anchor(Align2::CENTER_CENTER, vec2(0.0, 0.0)).show(ctx, |ui| {
        Frame::none()
            .fill(t.surface_high)
            .rounding(12.0)
            .stroke(Stroke::new(1.0_f32, t.border_subtle))
            .shadow(shadow())
            .show(ui, |ui| {
                ui.set_width(width);
                ui.spacing_mut().item_spacing.y = 0.0;
                body(ui);
            });
    });
    ctx.set_sublayer(dim.response.layer_id, area.response.layer_id);
    dim.inner
}

/// The close "X" at a modal's top right.
pub(super) fn close_button(ui: &mut Ui, t: &Theme, at: Pos2, id: &str) -> bool {
    let x = Rect::from_center_size(at, vec2(28.0, 28.0));
    let xr = ui.interact(x, egui::Id::new((id, "close")), Sense::click());
    ui.painter().rect_filled(x, 6.0, crate::ui::motion::tint(&xr, Color32::TRANSPARENT, t.bg_hover));
    ui.painter().text(x.center(), Align2::CENTER_CENTER, icon::CLOSE, icon_font(14.0), crate::ui::motion::tint(&xr, t.interactive_normal, t.header_primary));
    xr.on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
}

enum MembersAction {
    None,
    Refetch,
    More,
    Open(Box<User>, Pos2),
}

impl RustCord {
    /// A Members / Server Boosts / Server Shop page is showing.
    pub fn guild_page_active(&self) -> bool {
        matches!(self.guild_pages.open, Some((g, _, ch)) if Some(g) == self.current_guild && ch == self.current_channel)
    }

    /// Leave the page (and the Events popup) once you've gone elsewhere.
    pub fn guild_pages_follow_navigation(&mut self) {
        if self.guild_pages.open.is_some() && !self.guild_page_active() {
            self.guild_pages.open = None;
        }
        if self.guild_pages.members.is_some() && !matches!(self.guild_pages.open, Some((_, GuildPage::Members, _))) {
            self.guild_pages.members = None;
        }
        if self.guild_pages.events.as_ref().is_some_and(|e| Some(e.guild) != self.current_guild) {
            self.guild_pages.events = None;
        }
    }

    pub fn open_guild_page(&mut self, guild: Id, page: GuildPage) {
        if self.current_guild != Some(guild) {
            self.select_guild(Some(guild));
        }
        self.guild_pages.open = Some((guild, page, self.current_channel));
        self.server_menu = None;
        match page {
            GuildPage::Boosts => self.boosts_open(guild),
            GuildPage::Shop => {
                let tag = format!("gp:shop:{guild}");
                if !self.api_busy(&tag) {
                    self.api(&tag, Method::GET, format!("/guilds/{guild}/products"), None);
                }
            }
            GuildPage::Members => {
                self.guild_pages.members = Some(MembersPage::new(guild));
                self.members_fetch(false);
            }
            GuildPage::Channels | GuildPage::Guide => self.member_page_open(guild, page),
        }
    }

    /// The server's banner for the channel list, when it may show one.
    pub(super) fn sidebar_banner(&self, gid: Id) -> Option<String> {
        let g = &self.store.guilds.get(&gid)?.guild;
        let hash = g.banner.as_deref()?;
        let allowed = has_feature(g, "BANNER") || has_feature(g, "ANIMATED_BANNER") || g.premium_tier.unwrap_or(0) >= 2;
        // Static even when animated: a playing banner would redraw all the time.
        allowed.then(|| format!("https://cdn.discordapp.com/banners/{gid}/{hash}.png?size=480"))
    }

    /// Top of a server's channel list: the rest of the banner, the Boost Goal
    /// bar and the Events / Server Shop / Members / Server Boosts rows.
    pub(super) fn guild_list_header(&mut self, ui: &mut Ui, gid: Id, t: &Theme, banner: Option<&str>) {
        let Some(gs) = self.store.guilds.get(&gid) else { return };
        let (_, boosts) = boost_level(&gs.guild);
        let goal = super::boosts::boost_goal(&gs.guild);
        let bar = gs.guild.premium_progress_bar_enabled.unwrap_or(false);
        let perms = self.store.guild_perms(gid);
        let shop = shows_shop(&gs.guild, perms);
        // Discord's Members page is a Community server tool.
        let members = has_feature(&gs.guild, "COMMUNITY") && can_see_members(perms);
        if banner.is_some() {
            // The banner itself is painted behind the header and the list
            // (`paint_sidebar_banner`); here Discord's spacer keeps the first
            // rows below it: the boost bar 19 px under the banner.
            let banner_bottom = ui.max_rect().top() - super::HEADER + BANNER_H;
            let need = banner_bottom + if bar { 19.0 } else { 8.0 } - ui.cursor().top();
            if need > 0.0 {
                ui.add_space(need);
            }
        }
        let mut open: Option<Option<GuildPage>> = None;
        if bar {
            // Discord: a 26 px pill 12 px in from both sides, then a divider.
            let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 26.0), Sense::click());
            let b = Rect::from_min_max(pos2(r.left() + 12.0, r.top()), pos2(r.right() - 13.0, r.bottom()));
            paint_boost_bar(ui, b, goal, boosts, resp.hovered(), t);
            if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                open = Some(Some(GuildPage::Boosts));
            }
            ui.add_space(12.0);
            let y = ui.cursor().top() + 0.5;
            let x = ui.max_rect().x_range();
            ui.painter().hline((x.min + 16.0)..=(x.max - 16.0), y, Stroke::new(1.0_f32, t.border_subtle));
            ui.add_space(13.0);
        }
        let events_label = match self.store.on.events(gid).len() {
            0 => "Events".to_string(),
            1 => "1 Event".to_string(),
            n => format!("{n} Events"),
        };
        let shown = self.guild_pages.open.filter(|_| self.guild_page_active()).map(|(_, p, _)| p);
        let events_open = self.guild_pages.events.as_ref().is_some_and(|e| e.guild == gid);
        for (page, glyph, label) in self.member_pages(gid) {
            if header_row(ui, t, Some(glyph), label, shown == Some(page)).clicked() {
                open = Some(Some(page));
            }
        }
        if header_row(ui, t, Some(G_CALENDAR), &events_label, events_open).clicked() {
            open = Some(None);
        }
        if shop && header_row(ui, t, Some(icon::SHOP), "Server Shop", shown == Some(GuildPage::Shop)).clicked() {
            open = Some(Some(GuildPage::Shop));
        }
        if members && header_row(ui, t, Some(icon::PEOPLE), "Members", shown == Some(GuildPage::Members)).clicked() {
            open = Some(Some(GuildPage::Members));
        }
        if header_row(ui, t, Some(icon::BOOST), "Server Boosts", shown == Some(GuildPage::Boosts)).clicked() {
            open = Some(Some(GuildPage::Boosts));
        }
        // Discord: the divider 11 px under the last row, the category right after.
        ui.add_space(11.0);
        let y = ui.cursor().top() + 0.5;
        let x = ui.max_rect().x_range();
        ui.painter().hline((x.min + 16.0)..=(x.max - 16.0), y, Stroke::new(1.0_f32, t.border_subtle));
        ui.add_space(1.0);
        match open {
            Some(Some(p)) => self.open_guild_page(gid, p),
            Some(None) => self.open_events(gid, false),
            None => {}
        }
    }

    /// The page in place of the chat.
    pub fn guild_page_ui(&mut self, ui: &mut Ui) {
        let Some((gid, page, _)) = self.guild_pages.open else { return };
        match page {
            GuildPage::Boosts => self.boosts_page_ui(ui, gid),
            GuildPage::Members => self.members_page_ui(ui, gid),
            GuildPage::Shop => self.shop_page_ui(ui, gid),
            GuildPage::Channels => self.channels_page_ui(ui, gid),
            GuildPage::Guide => self.guide_page_ui(ui, gid),
        }
    }

    // ---- Members ----------------------------------------------------------

    /// Ask Discord's member search for the current query (or the next page).
    fn members_fetch(&mut self, append: bool) {
        let Some(m) = self.guild_pages.members.as_mut() else { return };
        // Sorting by account age can't page by join date: ask for more at once.
        let (limit, cursor) = match (append, m.sort <= 2) {
            (true, true) => (250, m.rows.last().cloned()),
            (true, false) => ((m.rows.len() as u32 + 250).min(1000), None),
            (false, _) => (250, None),
        };
        let append = append && cursor.is_some();
        m.seq += 1;
        let tag = format!("gp:members:{}", m.seq);
        let body = members_search_body(&m.search, m.sort, limit, cursor.as_ref());
        m.query = m.search.trim().to_string();
        m.edited = None;
        m.loading = true;
        m.append = append;
        m.retry_at = None;
        if !append {
            m.error = None;
        }
        let path = format!("/guilds/{}/members-search", m.guild);
        self.api_results.retain(|k, _| !k.starts_with("gp:members:") || *k == tag);
        self.api(&tag, Method::POST, path, Some(body));
    }

    /// Pick up member search answers.
    fn members_poll(&mut self, ctx: &egui::Context) {
        let Some(seq) = self.guild_pages.members.as_ref().map(|m| m.seq) else { return };
        let current = format!("gp:members:{seq}");
        // Answers to searches typed over since.
        self.api_results.retain(|k, _| !k.starts_with("gp:members:") || *k == current);
        let Some(result) = self.api_take(&current) else { return };
        let Some(gid) = self.guild_pages.members.as_ref().map(|m| m.guild) else { return };
        match result {
            Ok(v) if v.get("members").is_none() && v["code"].as_u64() == Some(110_000) => {
                // "Index not yet available": Discord is indexing the server.
                let secs = v["retry_after"].as_f64().unwrap_or(5.0).clamp(1.0, 30.0);
                if let Some(m) = self.guild_pages.members.as_mut() {
                    m.retry_at = Some(Instant::now() + Duration::from_secs_f64(secs));
                }
                ctx.request_repaint_after(Duration::from_secs_f64(secs));
            }
            Ok(v) => {
                // Remember who RustCord saw (names and colours elsewhere use it).
                for m in v["members"].as_array().into_iter().flatten() {
                    let mem = &m["member"];
                    if Id::from_value(&mem["user"]["id"]).is_some() {
                        self.store.remember_member(gid, mem);
                        if let Ok(u) = User::deserialize(&mem["user"]) {
                            self.store.users.entry(u.id).or_insert(u);
                        }
                    }
                }
                let rows = parse_member_rows(&v);
                let Some(m) = self.guild_pages.members.as_mut() else { return };
                let before = if m.append { m.rows.len() } else { 0 };
                if m.append {
                    for r in rows {
                        if !m.rows.iter().any(|x| x.user.id == r.user.id) {
                            m.rows.push(r);
                        }
                    }
                } else {
                    m.rows = rows;
                    m.page = 0;
                }
                m.total = v["total_result_count"].as_u64();
                // Done when a page brings nobody new (or RustCord has everyone).
                m.exhausted = m.rows.len() == before || m.total.is_some_and(|t| m.rows.len() as u64 >= t);
                if m.exhausted && !m.rows.is_empty() {
                    m.page = m.page.min((m.rows.len() - 1) / m.per_page);
                }
                m.loading = false;
                m.fallback = false;
            }
            Err(e) if self.guild_pages.members.as_ref().is_some_and(|m| m.append) => {
                // A later page failed: keep what RustCord has.
                if let Some(m) = self.guild_pages.members.as_mut() {
                    m.loading = false;
                    m.exhausted = true;
                    m.error = Some(e);
                }
            }
            Err(e) => {
                // Member search refused or unknown: show the members RustCord
                // has already seen in this server instead.
                let q = self.guild_pages.members.as_ref().map(|m| m.query.to_lowercase()).unwrap_or_default();
                let mut rows: Vec<MemberRow> = self
                    .store
                    .members
                    .iter()
                    .filter(|((g, _), _)| *g == gid)
                    .filter_map(|((_, u), info)| {
                        let user = self.store.users.get(u)?.clone();
                        Some(MemberRow { user, nick: info.nick.clone(), roles: info.roles.clone(), joined: None, invite: None, source: None })
                    })
                    .filter(|r| {
                        q.is_empty()
                            || r.user.id.to_string() == q
                            || r.user.username.to_lowercase().contains(&q)
                            || r.user.display_name().to_lowercase().contains(&q)
                            || r.nick.as_deref().is_some_and(|n| n.to_lowercase().contains(&q))
                    })
                    .collect();
                rows.sort_by_key(|r| std::cmp::Reverse(r.user.id));
                let Some(m) = self.guild_pages.members.as_mut() else { return };
                m.total = Some(rows.len() as u64);
                m.rows = rows;
                m.page = 0;
                m.loading = false;
                m.exhausted = true;
                m.fallback = true;
                m.error = Some(e);
            }
        }
    }

    fn members_page_ui(&mut self, ui: &mut Ui, gid: Id) {
        let t = self.theme.clone();
        if self.guild_pages.members.as_ref().is_none_or(|m| m.guild != gid) {
            self.guild_pages.members = Some(MembersPage::new(gid));
            self.members_fetch(false);
        }
        self.members_poll(ui.ctx());
        page_header(ui, &t, "gp_members_header", "Members", Some(icon::PEOPLE), |_| {});
        let mut action = MembersAction::None;
        let now = Utc::now();
        {
            let store = &self.store;
            let Some(m) = self.guild_pages.members.as_mut() else { return };
            let roles: &[Role] = store.guilds.get(&gid).map(|g| g.guild.roles.as_slice()).unwrap_or(&[]);
            CentralPanel::default().frame(Frame::none().fill(t.page(t.bg_primary))).show_inside(ui, |ui| {
                ScrollArea::vertical().id_salt("gp_members_scroll").auto_shrink([false, false]).show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 0.0;
                    ui.add_space(16.0);
                    let full = ui.available_width();
                    let w = full - 32.0;
                    let left = ui.max_rect().left() + 16.0;
                    let card_top = ui.cursor().top();
                    let bg = ui.painter().add(egui::Shape::Noop);

                    // Title, search, sort.
                    ui.allocate_ui_with_layout(vec2(full, 60.0), egui::Layout::left_to_right(egui::Align::Center), |ui| {
                        ui.add_space(32.0);
                        let title = if m.query.is_empty() && m.sort == 1 { "Recent Members" } else { "Members" };
                        ui.label(RichText::new(title).font(strong(16.0)).color(t.header_primary));
                        if let Some(n) = m.total {
                            ui.add_space(6.0);
                            ui.label(RichText::new(format!("{n}")).font(strong(13.0)).color(t.text_muted));
                        }
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.add_space(32.0);
                            ui.scope(|ui| {
                                input_look(ui, &t);
                                let before = m.sort;
                                let label = |s: u8| match s {
                                    1 => "Newest members",
                                    2 => "Oldest members",
                                    3 => "Newest accounts",
                                    _ => "Oldest accounts",
                                };
                                ComboBox::from_id_salt("gp_members_sort").width(170.0).selected_text(RichText::new(format!("Sort: {}", label(m.sort))).size(13.0)).show_ui(ui, |ui| {
                                    for s in 1..=4u8 {
                                        ui.selectable_value(&mut m.sort, s, label(s));
                                    }
                                });
                                if m.sort != before {
                                    action = MembersAction::Refetch;
                                }
                            });
                            ui.add_space(8.0);
                            let (sr, _) = ui.allocate_exact_size(vec2(260.0, 34.0), Sense::hover());
                            ui.painter().rect(sr, 8.0, t.input_bg, Stroke::new(1.0_f32, t.border_subtle));
                            ui.painter().text(pos2(sr.left() + 16.0, sr.center().y), Align2::CENTER_CENTER, icon::SEARCH, icon_font(13.0), t.interactive_normal);
                            let edit = Rect::from_min_max(pos2(sr.left() + 30.0, sr.top() + 1.0), pos2(sr.right() - 8.0, sr.bottom() - 1.0));
                            let resp = ui.put(
                                edit,
                                TextEdit::singleline(&mut m.search)
                                    .id(egui::Id::new(("gp_members_search", gid.0)))
                                    .frame(false)
                                    .desired_width(edit.width())
                                    .hint_text(RichText::new("Search by username or ID").color(t.text_muted))
                                    .font(FontId::proportional(14.0))
                                    .margin(vec2(0.0, 8.0)),
                            );
                            if resp.has_focus() {
                                ui.painter().rect_stroke(sr, 8.0, Stroke::new(1.0_f32, crate::style::brand()));
                            }
                            if resp.changed() {
                                m.edited = Some(Instant::now());
                                ui.ctx().request_repaint_after(Duration::from_millis(360));
                            }
                            if resp.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                                action = MembersAction::Refetch;
                            }
                        });
                    });
                    if let Some(e) = &m.error {
                        let text = if m.fallback {
                            format!("Discord's member search didn't answer ({e}). Showing the members Crepuscolo has seen here instead.")
                        } else {
                            format!("Couldn't load more members: {e}")
                        };
                        let (r, _) = ui.allocate_exact_size(vec2(full, 30.0), Sense::hover());
                        let note = Rect::from_min_max(pos2(left + 16.0, r.top()), pos2(left + w - 16.0, r.bottom() - 4.0));
                        ui.painter().rect_filled(note, 6.0, t.danger.gamma_multiply(0.12));
                        ui.painter_at(note).text(pos2(note.left() + 10.0, note.center().y), Align2::LEFT_CENTER, text, FontId::proportional(12.5), t.text_normal);
                        ui.add_space(6.0);
                    }

                    // Column headings.
                    let inner_l = left + 16.0;
                    let inner_w = w - 32.0;
                    let fr = [0.0, 0.30, 0.44, 0.58, 0.74, 1.0];
                    let col = |i: usize| inner_l + inner_w * fr[i];
                    let (hr, _) = ui.allocate_exact_size(vec2(full, 36.0), Sense::hover());
                    for (i, label) in ["Name", "Member Since", "Joined Discord", "Join Method", "Roles"].iter().enumerate() {
                        ui.painter().text(pos2(col(i) + if i == 0 { 8.0 } else { 0.0 }, hr.center().y), Align2::LEFT_CENTER, *label, strong(12.5), t.header_secondary);
                    }
                    ui.painter().hline(inner_l..=(inner_l + inner_w), hr.bottom() - 0.5, Stroke::new(1.0_f32, t.border_subtle));

                    // Rows of this page.
                    let start = m.page * m.per_page;
                    let page_rows: Vec<MemberRow> = m.rows.iter().skip(start).take(m.per_page).cloned().collect();
                    if page_rows.is_empty() {
                        let (r, _) = ui.allocate_exact_size(vec2(full, 120.0), Sense::hover());
                        if m.loading || m.retry_at.is_some() {
                            let text = if m.retry_at.is_some() { "Discord is still indexing this server's members…" } else { "Loading members…" };
                            ui.painter().text(r.center(), Align2::CENTER_CENTER, text, FontId::proportional(14.0), t.text_muted);
                        } else {
                            let text = if m.query.is_empty() { "No members to show." } else { "No members match that search." };
                            ui.painter().text(r.center() - vec2(0.0, 8.0), Align2::CENTER_CENTER, text, strong(15.0), t.header_primary);
                            ui.painter().text(r.center() + vec2(0.0, 14.0), Align2::CENTER_CENTER, "Search by username, display name or user ID.", FontId::proportional(13.0), t.text_muted);
                        }
                    }
                    for row in &page_rows {
                        let (r, resp) = ui.allocate_exact_size(vec2(full, 56.0), Sense::click());
                        let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
                        let rr = Rect::from_x_y_ranges(inner_l..=(inner_l + inner_w), r.y_range());
                        if !ui.is_rect_visible(r) {
                            continue;
                        }
                        ui.painter().rect_filled(rr.shrink2(vec2(0.0, 2.0)), 6.0, crate::ui::motion::tint(&resp, Color32::TRANSPARENT, t.bg_hover));
                        ui.painter().hline(rr.x_range(), rr.bottom() - 0.5, Stroke::new(1.0_f32, t.border_subtle));
                        let cy = r.center().y;
                        // Name: avatar, display name in the role colour, username.
                        let display = row.nick.clone().unwrap_or_else(|| row.user.display_name().to_string());
                        let av = Rect::from_center_size(pos2(col(0) + 24.0, cy), vec2(32.0, 32.0));
                        paint_avatar(ui, av, Some(row.user.avatar_or_default(64)), &display);
                        let color = roles.iter().filter(|r| r.color != 0 && row.roles.contains(&r.id)).max_by_key(|r| r.position).map(|r| rgb(r.color)).unwrap_or(t.header_primary);
                        let np = ui.painter_at(Rect::from_x_y_ranges((av.right() + 8.0)..=(col(1) - 10.0), r.y_range()));
                        let nr = np.text(pos2(av.right() + 10.0, cy - 8.0), Align2::LEFT_CENTER, &display, strong(14.0), color);
                        super::paint_bot_badge(&np, nr.right() + 4.0, cy - 8.0, &row.user, &t);
                        np.text(pos2(av.right() + 10.0, cy + 10.0), Align2::LEFT_CENTER, &row.user.username, FontId::proportional(12.0), t.text_muted);
                        // Member since / joined Discord (full date on hover).
                        let created = DateTime::from_timestamp_millis(row.user.id.timestamp_ms() as i64);
                        for (i, when) in [(1usize, row.joined), (2, created)] {
                            let cell = Rect::from_x_y_ranges(col(i)..=(col(i + 1) - 8.0), r.y_range());
                            match when {
                                Some(w) => {
                                    ui.painter_at(cell).text(pos2(cell.left(), cy), Align2::LEFT_CENTER, ago((now - w).num_seconds()), FontId::proportional(13.5), t.text_normal);
                                    let full_date = w.with_timezone(&Local).format("%-d %B %Y, %H:%M").to_string();
                                    ui.interact(cell, egui::Id::new(("gp_member_cell", row.user.id.0, i)), Sense::hover()).on_hover_text(full_date);
                                }
                                None => {
                                    ui.painter().text(pos2(cell.left(), cy), Align2::LEFT_CENTER, "—", FontId::proportional(13.5), t.text_muted);
                                }
                            }
                        }
                        // Join method chip.
                        if !m.fallback {
                            let (glyph, text) = join_method(row);
                            let cell = Rect::from_x_y_ranges(col(3)..=(col(4) - 8.0), r.y_range());
                            let cp = ui.painter_at(cell);
                            let g = cp.layout_no_wrap(text, FontId::proportional(13.0), t.text_normal);
                            let pad = if glyph.is_some() { 26.0 } else { 10.0 };
                            let chip = Rect::from_min_size(pos2(cell.left(), cy - 12.0), vec2(g.size().x + pad + 10.0, 24.0));
                            cp.rect(chip, 6.0, overlay(0.08), Stroke::new(1.0_f32, t.border_subtle));
                            if let Some(gl) = glyph {
                                cp.text(pos2(chip.left() + 14.0, cy), Align2::CENTER_CENTER, gl, icon_font(12.0), t.interactive_normal);
                            }
                            cp.galley(pos2(chip.left() + pad, cy - g.size().y / 2.0), g, t.text_normal);
                        } else {
                            ui.painter().text(pos2(col(3), cy), Align2::LEFT_CENTER, "—", FontId::proportional(13.5), t.text_muted);
                        }
                        // Roles: the highest one, then "+N".
                        let mut mine: Vec<&Role> = roles.iter().filter(|r| r.id != gid && row.roles.contains(&r.id)).collect();
                        mine.sort_by_key(|r| std::cmp::Reverse(r.position));
                        let cell = Rect::from_x_y_ranges(col(4)..=(col(5)), r.y_range());
                        let cp = ui.painter_at(cell);
                        let mut x = cell.left();
                        if let Some(top) = mine.first() {
                            let g = cp.layout_no_wrap(top.name.clone(), strong(12.0), t.header_primary);
                            let chip = Rect::from_min_size(pos2(x, cy - 12.0), vec2((g.size().x + 30.0).min(cell.width() - 40.0), 24.0));
                            cp.rect_filled(chip, 6.0, overlay(0.12));
                            cp.circle_filled(pos2(chip.left() + 12.0, cy), 5.0, if top.color != 0 { rgb(top.color) } else { t.interactive_muted });
                            cp.with_clip_rect(chip.shrink(2.0).intersect(cell)).galley(pos2(chip.left() + 22.0, cy - g.size().y / 2.0), g, t.header_primary);
                            x = chip.right() + 6.0;
                        } else {
                            cp.text(pos2(x, cy), Align2::LEFT_CENTER, "No roles", FontId::proportional(13.0), t.text_muted);
                        }
                        if mine.len() > 1 {
                            let more = format!("+{}", mine.len() - 1);
                            let g = cp.layout_no_wrap(more, strong(12.0), t.interactive_normal);
                            let chip = Rect::from_min_size(pos2(x, cy - 12.0), vec2(g.size().x + 14.0, 24.0));
                            cp.rect_filled(chip, 6.0, overlay(0.08));
                            cp.galley(pos2(chip.left() + 7.0, cy - g.size().y / 2.0), g, t.interactive_normal);
                            let names: Vec<String> = mine.iter().skip(1).map(|r| r.name.clone()).collect();
                            ui.interact(chip, egui::Id::new(("gp_member_roles", row.user.id.0)), Sense::hover()).on_hover_text(names.join("\n"));
                        }
                        if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                            action = MembersAction::Open(Box::new(row.user.clone()), pos2(col(1), r.top()));
                        }
                    }

                    // Footer: page size and pages.
                    let known = if m.exhausted { m.rows.len() } else { m.total.map(|t| t as usize).unwrap_or(m.rows.len()).max(m.rows.len()) };
                    let pages = known.div_ceil(m.per_page).max(1);
                    ui.allocate_ui_with_layout(vec2(full, 60.0), egui::Layout::left_to_right(egui::Align::Center), |ui| {
                        ui.add_space(32.0);
                        ui.label(RichText::new("Showing").size(14.0).color(t.text_muted));
                        ui.add_space(6.0);
                        ui.scope(|ui| {
                            input_look(ui, &t);
                            let before = m.per_page;
                            ComboBox::from_id_salt("gp_members_per_page").width(56.0).selected_text(m.per_page.to_string()).show_ui(ui, |ui| {
                                for n in [12usize, 25, 50, 100] {
                                    ui.selectable_value(&mut m.per_page, n, n.to_string());
                                }
                            });
                            if m.per_page != before {
                                m.page = 0;
                            }
                        });
                        ui.add_space(6.0);
                        let of = match m.total {
                            Some(n) => format!("members of {}", group_digits(n)),
                            None => "members".to_string(),
                        };
                        ui.label(RichText::new(of).size(14.0).color(t.text_muted));
                        if m.loading && !page_rows.is_empty() {
                            ui.add_space(8.0);
                            ui.spinner();
                        }
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.add_space(32.0);
                            ui.spacing_mut().item_spacing.x = 4.0;
                            let mut go: Option<usize> = None;
                            let nav = |ui: &mut Ui, label: &str, glyph: &str, left_glyph: bool, enabled: bool| -> bool {
                                let g = ui.painter().layout_no_wrap(label.to_string(), strong(14.0), t.header_primary);
                                let (r, resp) = ui.allocate_exact_size(vec2(g.size().x + 30.0, 30.0), if enabled { Sense::click() } else { Sense::hover() });
                                let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
                                let c = if !enabled { t.interactive_muted } else { crate::ui::motion::tint(&resp, t.interactive_normal, t.header_primary) };
                                ui.painter().rect_filled(r, 6.0, crate::ui::motion::mix(Color32::TRANSPARENT, t.bg_hover, crate::ui::motion::lit_if(&resp, enabled && resp.hovered())));
                                let (gx, tx) = if left_glyph { (r.left() + 9.0, r.left() + 20.0) } else { (r.right() - 9.0, r.left() + 8.0) };
                                ui.painter().text(pos2(gx, r.center().y), Align2::CENTER_CENTER, glyph, icon_font(9.0), c);
                                ui.painter().text(pos2(tx, r.center().y), Align2::LEFT_CENTER, label, strong(14.0), c);
                                enabled && resp.clicked()
                            };
                            if nav(ui, "Next", icon::CHEVRON, false, m.page + 1 < pages) {
                                go = Some(m.page + 1);
                            }
                            // Page numbers (right to left): 1 2 3 4 5 … last.
                            let mut shown: Vec<Option<usize>> = Vec::new();
                            let lo = m.page.saturating_sub(2).min(pages.saturating_sub(5));
                            let hi = (lo + 5).min(pages);
                            if lo > 0 {
                                shown.push(Some(0));
                                if lo > 1 {
                                    shown.push(None);
                                }
                            }
                            shown.extend((lo..hi).map(Some));
                            if hi < pages {
                                if hi + 1 < pages {
                                    shown.push(None);
                                }
                                shown.push(Some(pages - 1));
                            }
                            for p in shown.iter().rev() {
                                match p {
                                    Some(p) => {
                                        let (r, resp) = ui.allocate_exact_size(vec2(30.0, 30.0), Sense::click());
                                        let cur = *p == m.page;
                                        if cur {
                                            ui.painter().circle_filled(r.center(), 13.0, crate::style::brand());
                                        } else if resp.hovered() {
                                            ui.painter().circle_filled(r.center(), 13.0, t.bg_hover);
                                        }
                                        ui.painter().text(r.center(), Align2::CENTER_CENTER, (p + 1).to_string(), strong(13.5), if cur { Color32::WHITE } else { t.interactive_normal });
                                        if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                                            go = Some(*p);
                                        }
                                    }
                                    None => {
                                        ui.label(RichText::new("…").size(14.0).color(t.text_muted));
                                    }
                                }
                            }
                            if nav(ui, "Previous", G_LEFT, true, m.page > 0) {
                                go = Some(m.page - 1);
                            }
                            if let Some(p) = go {
                                m.page = p;
                                if (p + 1) * m.per_page > m.rows.len() && !m.exhausted && !m.loading {
                                    action = MembersAction::More;
                                }
                            }
                        });
                    });
                    // The card behind it all.
                    let card = Rect::from_min_max(pos2(left, card_top), pos2(left + w, ui.cursor().top()));
                    ui.painter().set(bg, egui::Shape::rect_filled(card, 10.0, t.bg_secondary));
                    ui.painter().rect_stroke(card, 10.0, Stroke::new(1.0_f32, t.border_subtle));
                    ui.add_space(40.0);
                });
            });
        }
        // Search as you type (debounced), and retries while Discord indexes.
        if let Some(m) = self.guild_pages.members.as_mut() {
            if let Some(at) = m.edited {
                let left = Duration::from_millis(350).saturating_sub(at.elapsed());
                if left.is_zero() {
                    if m.search.trim() != m.query {
                        action = MembersAction::Refetch;
                    } else {
                        m.edited = None;
                    }
                } else {
                    ui.ctx().request_repaint_after(left);
                }
            }
            if let Some(at) = m.retry_at {
                match at.checked_duration_since(Instant::now()) {
                    Some(left) if !left.is_zero() => ui.ctx().request_repaint_after(left),
                    _ => action = MembersAction::Refetch,
                }
            }
        }
        match action {
            MembersAction::None => {}
            MembersAction::Refetch => self.members_fetch(false),
            MembersAction::More => self.members_fetch(true),
            MembersAction::Open(u, at) => self.open_profile(*u, Some(gid), at),
        }
    }

    // ---- Server Shop --------------------------------------------------------

    fn shop_page_ui(&mut self, ui: &mut Ui, gid: Id) {
        let t = self.theme.clone();
        let Some(gs) = self.store.guilds.get(&gid) else { return };
        let name = gs.guild.name.clone();
        let manage = self.store.has_perm(gid, permissions::MANAGE_GUILD);
        let me = self.store.me.as_ref().map(|u| u.display_name().to_string()).unwrap_or_default();
        let tag = format!("gp:shop:{gid}");
        let products: Option<Vec<Product>> = match self.api_result(&tag) {
            None if self.api_busy(&tag) => None,
            Some(Ok(v)) => Some(parse_products(v)),
            // Not set up (or not available to you): the intro.
            _ => Some(Vec::new()),
        };
        let empty = products.as_ref().is_some_and(|p| p.is_empty());
        let mut open_web = false;
        page_header(ui, &t, "gp_shop_header", "Server Shop", Some(icon::SHOP), |ui| {
            if manage && empty {
                ui.add_space(8.0);
                Frame::none()
                    .rounding(6.0)
                    .stroke(Stroke::new(1.0_f32, t.border_subtle))
                    .inner_margin(Margin::symmetric(10.0, 4.0))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 6.0;
                            ui.label(RichText::new(icon::EYE_SLASH).font(icon_font(12.0)).color(t.text_muted));
                            ui.label(RichText::new("Your members can't see this page until a product is published.").size(12.5).color(t.text_muted));
                        });
                    });
            }
        });
        CentralPanel::default().frame(Frame::none().fill(t.page(t.bg_primary))).show_inside(ui, |ui| {
            ScrollArea::vertical().id_salt("gp_shop_scroll").auto_shrink([false, false]).show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                let full = ui.available_width();
                let w = (full - 48.0).min(920.0);
                let left = ui.max_rect().left() + (full - w) / 2.0;
                ui.add_space(24.0);

                // Banner: "Server Shop" with sparkles.
                let (row, _) = ui.allocate_exact_size(vec2(full, 150.0), Sense::hover());
                let hero = Rect::from_min_size(pos2(left, row.top()), vec2(w, 150.0));
                let p = ui.painter();
                gradient_rrect(p, hero, 14.0, Color32::from_rgb(0x58, 0x65, 0xf2), Color32::from_rgb(0xb3, 0x6c, 0xf0));
                for (dx, dy, r) in [(0.1, 0.3, 6.0), (0.18, 0.72, 4.0), (0.82, 0.25, 7.0), (0.9, 0.68, 4.0), (0.72, 0.8, 3.0), (0.28, 0.2, 3.0)] {
                    paint_sparkle(p, pos2(hero.left() + hero.width() * dx, hero.top() + hero.height() * dy), r, Color32::WHITE.gamma_multiply(0.8));
                }
                p.text(hero.center() - vec2(0.0, 20.0), Align2::CENTER_CENTER, icon::SHOP, icon_font(34.0), Color32::WHITE);
                p.text(hero.center() + vec2(0.0, 22.0), Align2::CENTER_CENTER, "Server Shop", strong(28.0), Color32::WHITE);
                ui.add_space(16.0);

                // Welcome card.
                let intro_h = 92.0;
                let (row, _) = ui.allocate_exact_size(vec2(full, intro_h), Sense::hover());
                let card = Rect::from_min_size(pos2(left, row.top()), vec2(w, intro_h));
                let p = ui.painter();
                p.rect_filled(card, 12.0, t.bg_secondary);
                p.rect_stroke(card, 12.0, Stroke::new(1.0_f32, t.border_subtle));
                let bubble = pos2(card.left() + 46.0, card.center().y);
                p.circle_filled(bubble, 26.0, Color32::from_rgb(0x8a, 0x6c, 0xf6));
                p.text(bubble, Align2::CENTER_CENTER, icon::SHOP, icon_font(22.0), Color32::WHITE);
                let tp = ui.painter_at(card.shrink(8.0));
                let (title, line1, line2) = match (&products, manage) {
                    (Some(list), _) if !list.is_empty() => (
                        format!("{name}'s Shop"),
                        "Roles and downloads from this server.".to_string(),
                        "Buying happens on discord.com, where your payment details are.".to_string(),
                    ),
                    (_, true) => (
                        "Shop access unlocked!".to_string(),
                        format!("Hey {me}! This is where your server can offer members roles and downloads."),
                        "Members won't see it until you publish your first product.".to_string(),
                    ),
                    _ => (
                        "Nothing for sale yet".to_string(),
                        format!("{name} hasn't published anything in its shop."),
                        "Check back later!".to_string(),
                    ),
                };
                tp.text(pos2(card.left() + 88.0, card.top() + 26.0), Align2::LEFT_CENTER, title, strong(20.0), t.header_primary);
                tp.text(pos2(card.left() + 88.0, card.top() + 52.0), Align2::LEFT_CENTER, line1, FontId::proportional(14.0), t.text_normal);
                tp.text(pos2(card.left() + 88.0, card.top() + 72.0), Align2::LEFT_CENTER, line2, FontId::proportional(13.0), t.text_muted);
                ui.add_space(20.0);

                match &products {
                    None => {
                        ui.add_space(30.0);
                        ui.vertical_centered(|ui| {
                            ui.spinner();
                        });
                    }
                    Some(list) if !list.is_empty() => {
                        let gap = 14.0;
                        let cols = ((w + gap) / (260.0 + gap)).floor().max(1.0) as usize;
                        let cw = (w - gap * (cols as f32 - 1.0)) / cols as f32;
                        for chunk in list.chunks(cols) {
                            let (row, _) = ui.allocate_exact_size(vec2(full, 250.0), Sense::hover());
                            for (j, prod) in chunk.iter().enumerate() {
                                let r = Rect::from_min_size(pos2(left + j as f32 * (cw + gap), row.top()), vec2(cw, 250.0));
                                let resp = ui.interact(r, egui::Id::new(("gp_product", row.top() as i64, j)), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
                                let p = ui.painter();
                                p.rect_filled(r, 12.0, crate::ui::motion::tint(&resp, t.bg_secondary, t.bg_secondary_alt));
                                p.rect_stroke(r, 12.0, Stroke::new(1.0_f32, t.border_subtle));
                                let art = Rect::from_min_size(r.min + vec2(10.0, 10.0), vec2(cw - 20.0, 120.0));
                                gradient_rrect(p, art, 8.0, Color32::from_rgb(0x4e, 0x5d, 0xe8), Color32::from_rgb(0xa8, 0x5c, 0xe6));
                                p.text(art.center(), Align2::CENTER_CENTER, if prod.role { G_CONTACT } else { G_DOWNLOAD }, icon_font(34.0), Color32::WHITE);
                                let kind = if prod.role { "ROLE" } else { "DOWNLOAD" };
                                let g = p.layout_no_wrap(kind.to_string(), strong(10.5), Color32::WHITE);
                                let chip = Rect::from_min_size(art.min + vec2(8.0, 8.0), g.size() + vec2(12.0, 6.0));
                                p.rect_filled(chip, 4.0, Color32::from_black_alpha(110));
                                p.galley(chip.min + vec2(6.0, 3.0), g, Color32::WHITE);
                                let tp = ui.painter_at(r.shrink(12.0));
                                tp.text(pos2(r.left() + 14.0, art.bottom() + 20.0), Align2::LEFT_CENTER, &prod.name, strong(16.0), t.header_primary);
                                let desc = tp.layout(prod.description.chars().take(140).collect(), FontId::proportional(13.0), t.text_muted, cw - 28.0);
                                tp.galley(pos2(r.left() + 14.0, art.bottom() + 34.0), desc, t.text_muted);
                                if let Some(price) = &prod.price {
                                    tp.text(pos2(r.left() + 14.0, r.bottom() - 22.0), Align2::LEFT_CENTER, price, strong(15.0), t.header_primary);
                                }
                                let b = Rect::from_min_size(pos2(r.right() - 84.0, r.bottom() - 36.0), vec2(72.0, 28.0));
                                p.rect_filled(b, 6.0, crate::ui::motion::tint(&resp, crate::style::brand(), crate::style::brand().lerp_to_gamma(Color32::BLACK, 0.12)));
                                p.text(b.center(), Align2::CENTER_CENTER, "View", strong(13.0), Color32::WHITE);
                                if resp.on_hover_text("Opens the shop on discord.com").on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                                    open_web = true;
                                }
                            }
                            ui.add_space(gap);
                        }
                    }
                    Some(_) if manage => {
                        // What a shop can hold, and where to set it up.
                        let gap = 14.0;
                        let cols = if w >= 640.0 { 2 } else { 1 };
                        let cw = (w - gap * (cols as f32 - 1.0)) / cols as f32;
                        let cards: [(&str, &str, &str, &str); 2] = [
                            (G_DOWNLOAD, "Sell a download or a role", "Wallpapers, presets, guides, or a role that unlocks", "members-only channels. You set the price."),
                            (G_OPEN, "What will your first product be?", "Products are created and priced in Discord's", "Server Shop settings on discord.com."),
                        ];
                        for chunk in cards.chunks(cols) {
                            let (row, _) = ui.allocate_exact_size(vec2(full, 210.0), Sense::hover());
                            for (j, (glyph, title, l1, l2)) in chunk.iter().enumerate() {
                                let r = Rect::from_min_size(pos2(left + j as f32 * (cw + gap), row.top()), vec2(cw, 210.0));
                                let p = ui.painter();
                                p.rect_filled(r, 12.0, t.bg_secondary);
                                p.rect_stroke(r, 12.0, Stroke::new(1.0_f32, t.border_subtle));
                                let art = Rect::from_min_size(r.min, vec2(cw, 110.0));
                                let mut art_round = Rounding::same(12.0);
                                art_round.sw = 0.0;
                                art_round.se = 0.0;
                                p.rect_filled(art, art_round, if j == 0 { Color32::from_rgb(0x6a, 0x5c, 0xf0) } else { Color32::from_rgb(0x3b, 0x3f, 0x8c) });
                                for (dx, dy, rr) in [(0.15, 0.3, 14.0), (0.8, 0.25, 10.0), (0.88, 0.75, 16.0), (0.25, 0.8, 9.0)] {
                                    p.circle_filled(pos2(art.left() + art.width() * dx, art.top() + art.height() * dy), rr, Color32::WHITE.gamma_multiply(0.08));
                                }
                                p.text(art.center(), Align2::CENTER_CENTER, *glyph, icon_font(38.0), Color32::WHITE);
                                let tp = ui.painter_at(r.shrink(8.0));
                                tp.text(pos2(r.left() + 16.0, art.bottom() + 24.0), Align2::LEFT_CENTER, *title, strong(16.0), t.header_primary);
                                tp.text(pos2(r.left() + 16.0, art.bottom() + 50.0), Align2::LEFT_CENTER, *l1, FontId::proportional(13.0), t.text_muted);
                                tp.text(pos2(r.left() + 16.0, art.bottom() + 68.0), Align2::LEFT_CENTER, *l2, FontId::proportional(13.0), t.text_muted);
                            }
                            ui.add_space(gap);
                        }
                        ui.add_space(6.0);
                        ui.horizontal(|ui| {
                            ui.add_space(left - ui.max_rect().left());
                            if button(ui, "Set Up on discord.com", crate::style::brand(), Color32::WHITE, vec2(200.0, 38.0), true).clicked() {
                                open_web = true;
                            }
                        });
                    }
                    Some(_) => {}
                }
                ui.add_space(40.0);
            });
        });
        if open_web {
            self.ctx.open_url(egui::OpenUrl::new_tab(format!("https://discord.com/channels/{gid}/shop")));
        }
    }
}

