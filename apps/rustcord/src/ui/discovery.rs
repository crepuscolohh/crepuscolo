//! Server Discovery: communities anyone can join, by category or by search.

use super::guild_pages::{button, form_input, strong, GREEN};
use super::popups::group_digits;
use crate::app::RustCord;
use crate::style::{icon, icon_font, medium, overlay, Theme};
use discord::model::Id;
use eframe::egui::{self, pos2, vec2, Align2, Color32, CursorIcon, FontId, Rect, RichText, Rounding, ScrollArea, Sense, Stroke, Ui};
use reqwest::Method;
use serde_json::{json, Value};

/// How many servers Discord sends at a time (its most).
const PAGE: usize = 48;

/// A server in the list.
#[derive(Clone, Debug, PartialEq)]
struct Listed {
    id: Id,
    name: String,
    description: String,
    icon: Option<String>,
    /// The picture over the card.
    cover: Option<String>,
    members: u64,
    online: u64,
    verified: bool,
    partnered: bool,
}

/// The servers in an answer, and how many there are in all.
fn listing(v: &Value) -> (Vec<Listed>, usize) {
    // (Discord's own list, its search's, or bare.)
    let list = [&v["guilds"], &v["hits"], v].into_iter().find_map(Value::as_array);
    let list: Vec<Listed> = list.into_iter().flatten().filter_map(Listed::read).collect();
    let total = v["total"].as_u64().or_else(|| v["nbHits"].as_u64()).map_or(list.len(), |n| n as usize);
    (list, total)
}

impl Listed {
    fn read(v: &Value) -> Option<Listed> {
        let id = Id::from_value(&v["id"])?;
        let picture = |field: &str, folder: &str, size: u32| v[field].as_str().map(|hash| format!("https://cdn.discordapp.com/{folder}/{id}/{hash}.png?size={size}"));
        let has = |feature: &str| v["features"].as_array().is_some_and(|f| f.iter().any(|f| f == feature));
        Some(Listed {
            id,
            name: v["name"].as_str()?.to_string(),
            description: v["description"].as_str().unwrap_or_default().to_string(),
            icon: picture("icon", "icons", 96),
            cover: picture("discovery_splash", "discovery-splashes", 480).or_else(|| picture("splash", "splashes", 480)).or_else(|| picture("banner", "banners", 480)),
            members: v["approximate_member_count"].as_u64().unwrap_or(0),
            online: v["approximate_presence_count"].as_u64().unwrap_or(0),
            verified: has("VERIFIED"),
            partnered: has("PARTNERED"),
        })
    }
}

/// Discovery's main categories, for the list on the left.
fn categories(v: &Value) -> Vec<(u64, String)> {
    let name = |v: &Value| v.as_str().or_else(|| v["default"].as_str()).map(String::from);
    v.as_array().into_iter().flatten().filter(|c| c["is_primary"] == true).filter_map(|c| Some((c["id"].as_u64()?, name(&c["name"])?))).collect()
}

/// Where the servers of a category (None: all of them), or those matching a
/// search in it, come from.
fn path(category: Option<u64>, query: &str, offset: usize) -> String {
    let query = query.trim();
    let search = !query.is_empty();
    let mut q = url::form_urlencoded::Serializer::new(String::new());
    q.append_pair("limit", &PAGE.to_string()).append_pair("offset", &offset.to_string());
    if search {
        q.append_pair("query", query);
    }
    if let Some(id) = category {
        q.append_pair(if search { "category_id" } else { "categories" }, &id.to_string());
    }
    format!("/discoverable-guilds{}?{}", if search { "/search" } else { "" }, q.finish())
}

fn category_icon(name: &str) -> &'static str {
    let name = name.to_lowercase();
    let known = [("gam", icon::GAME), ("music", icon::MUSIC), ("entertain", icon::TV), ("scien", icon::BOLT), ("art", icon::EDIT), ("educat", icon::FILE)];
    known.iter().find(|(word, _)| name.contains(word)).map_or(icon::PEOPLE, |(_, glyph)| glyph)
}

/// The Discover page.
#[derive(Default)]
pub struct Discovery {
    category: Option<u64>,
    search: String,
    /// The search the servers below answer, and when the box last changed.
    asked: String,
    typed: Option<f64>,
    servers: Vec<Listed>,
    total: usize,
    error: Option<String>,
    /// Counts the lists asked for: an answer to an older one is dropped.
    round: u32,
    /// A server you're joining: it opens once Discord has added you.
    joining: Option<Id>,
}

impl Discovery {
    fn tag(&self) -> String {
        format!("discover:list:{}", self.round)
    }
}

const CARD_H: f32 = 292.0;
const GAP: f32 = 16.0;

impl RustCord {
    /// Load the page's first servers, unless they're there already.
    pub fn discovery_open(&mut self) {
        self.api_get_once("discover:categories", "/discovery/categories?primary_only=true&locale=en-US");
        if self.discovery.servers.is_empty() && !self.api_busy(&self.discovery.tag()) {
            self.discovery_load(true);
        }
    }

    /// Ask for servers: from the start, or the ones after those shown.
    fn discovery_load(&mut self, fresh: bool) {
        let d = &mut self.discovery;
        if fresh {
            d.servers.clear();
            d.total = 0;
            d.asked = d.search.trim().to_string();
        }
        d.error = None;
        d.round += 1;
        let (tag, path) = (d.tag(), path(d.category, &d.asked, d.servers.len()));
        self.api(&tag, Method::GET, path, None);
    }

    /// Discord's answers about Discovery.
    pub(super) fn discovery_tick(&mut self) {
        match self.api_take(&self.discovery.tag()) {
            Some(Ok(v)) => {
                let (list, total) = listing(&v);
                let d = &mut self.discovery;
                // (Nothing more: that's all there is, whatever the count says.)
                d.total = if list.is_empty() { d.servers.len() } else { total };
                let known: Vec<Id> = d.servers.iter().map(|s| s.id).collect();
                d.servers.extend(list.into_iter().filter(|s| !known.contains(&s.id)));
            }
            Some(Err(e)) => self.discovery.error = Some(e),
            None => {}
        }
        if let Some(Err(e)) = self.api_take("discover:join") {
            self.discovery.joining = None;
            self.toast(format!("Couldn't join the server: {e}"), true);
        }
        if let Some(id) = self.discovery.joining.filter(|g| self.store.guilds.contains_key(g)) {
            self.discovery.joining = None;
            self.select_guild(Some(id));
        }
    }

    /// The channel list's place, on the Discover page: its categories.
    pub(super) fn discovery_sidebar(&mut self, ui: &mut Ui, t: &Theme) {
        ui.spacing_mut().item_spacing.y = 0.0;
        let categories = self.api_result("discover:categories").and_then(|r| r.as_ref().ok()).map(categories).unwrap_or_default();
        let all = std::iter::once((None, "Home".to_string()));
        for (id, name) in all.chain(categories.into_iter().map(|(id, name)| (Some(id), name))) {
            let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 40.0), Sense::click());
            let inner = rect.shrink2(vec2(8.0, 1.0));
            let on = self.discovery.category == id;
            ui.painter().rect_filled(inner, 8.0, crate::ui::motion::mix(Color32::TRANSPARENT, if on { t.bg_selected } else { t.bg_hover }, crate::ui::motion::lit_if(&resp, on || resp.hovered())));
            let color = if on { t.text_normal } else { crate::ui::motion::tint(&resp, t.text_muted, t.interactive_hover) };
            let glyph = if id.is_none() { icon::HOUSE } else { category_icon(&name) };
            ui.painter().text(pos2(inner.left() + 18.0, inner.center().y), Align2::CENTER_CENTER, glyph, icon_font(18.0), color);
            ui.painter().text(pos2(inner.left() + 40.0, inner.center().y), Align2::LEFT_CENTER, name, medium(16.0), color);
            if resp.on_hover_cursor(CursorIcon::PointingHand).clicked() && !on {
                self.discovery.category = id;
                self.discovery_load(true);
            }
        }
    }

    pub(super) fn discovery_ui(&mut self, ui: &mut Ui) {
        let t = self.theme.clone();
        let loading = self.api_busy(&self.discovery.tag());
        let (mut act, mut more) = (None, false);
        ScrollArea::vertical().id_salt(("discovery", self.discovery.category, self.discovery.asked.clone())).auto_shrink([false, false]).show(ui, |ui| {
            let width = (ui.available_width() - 48.0).clamp(240.0, 1200.0);
            let left = ui.max_rect().left() + (ui.available_width() - width) / 2.0;
            let area = Rect::from_min_size(pos2(left, ui.cursor().top()), vec2(width, f32::INFINITY));
            let mut page = ui.new_child(egui::UiBuilder::new().max_rect(area));
            self.discovery_head(&mut page, &t);
            let d = &self.discovery;
            if d.servers.is_empty() {
                page.add_space(48.0);
                page.vertical_centered(|ui| match &d.error {
                    _ if loading => {
                        ui.spinner();
                    }
                    Some(e) => {
                        ui.label(RichText::new("Couldn't load the servers.").font(strong(16.0)).color(t.header_primary));
                        ui.label(RichText::new(e).size(14.0).color(t.text_muted));
                        ui.add_space(12.0);
                        if button(ui, "Try Again", crate::style::brand(), Color32::WHITE, vec2(110.0, 36.0), true).clicked() {
                            act = Some(Act::Retry);
                        }
                    }
                    None => {
                        ui.label(RichText::new("No servers found.").font(strong(16.0)).color(t.header_primary));
                        ui.label(RichText::new("Try another search or category.").size(14.0).color(t.text_muted));
                    }
                });
            }
            let columns = ((width + GAP) / (250.0 + GAP)).floor().max(1.0);
            let card_w = (width - GAP * (columns - 1.0)) / columns;
            for row in d.servers.chunks(columns as usize) {
                let (r, _) = page.allocate_exact_size(vec2(width, CARD_H), Sense::hover());
                for (i, server) in row.iter().enumerate() {
                    let card = Rect::from_min_size(pos2(r.left() + i as f32 * (card_w + GAP), r.top()), vec2(card_w, CARD_H));
                    // (Pictures out of view aren't loaded.)
                    if page.is_rect_visible(card) && self.discovery_card(&mut page, &t, card, server) {
                        act = Some(Act::Enter(server.id));
                    }
                }
                page.add_space(GAP);
            }
            if !d.servers.is_empty() && d.servers.len() < d.total {
                let (r, _) = page.allocate_exact_size(vec2(width, 48.0), Sense::hover());
                more = page.is_rect_visible(r.expand(400.0)) && !loading && d.error.is_none();
                page.put(r, egui::Spinner::new());
            }
            page.add_space(self.lists_bottom_gap());
            let used = page.min_rect();
            ui.allocate_rect(Rect::from_min_max(pos2(ui.max_rect().left(), used.top()), pos2(ui.max_rect().right(), used.bottom())), Sense::hover());
        });
        // A search goes once you stop typing, or on Enter.
        let now = ui.input(|i| i.time);
        if let Some(at) = self.discovery.typed {
            if now - at > 0.6 {
                self.discovery.typed = None;
                if self.discovery.search.trim() != self.discovery.asked {
                    act = Some(Act::Retry);
                }
            } else {
                ui.ctx().request_repaint_after(std::time::Duration::from_millis(100));
            }
        }
        match act {
            Some(Act::Retry) => self.discovery_load(true),
            Some(Act::Enter(id)) if self.store.guilds.contains_key(&id) => self.select_guild(Some(id)),
            Some(Act::Enter(id)) if self.discovery.joining.is_none() => {
                self.discovery.joining = Some(id);
                self.api("discover:join", Method::PUT, format!("/guilds/{id}/members/@me?lurker=false"), Some(json!({})));
            }
            None if more => self.discovery_load(false),
            _ => {}
        }
    }

    /// The page's title and search box.
    fn discovery_head(&mut self, ui: &mut Ui, t: &Theme) {
        let d = &mut self.discovery;
        ui.add_space(24.0);
        let (hero, _) = ui.allocate_exact_size(vec2(ui.available_width(), 148.0), Sense::hover());
        ui.painter().rect_filled(hero, 12.0, crate::style::brand().lerp_to_gamma(Color32::BLACK, 0.35));
        ui.painter().text(hero.center_top() + vec2(0.0, 36.0), Align2::CENTER_CENTER, "Find your community", strong(26.0), Color32::WHITE);
        ui.painter().text(hero.center_top() + vec2(0.0, 64.0), Align2::CENTER_CENTER, "From gaming, to music, to learning, there's a place for you.", FontId::proportional(14.0), Color32::from_white_alpha(210));
        let w = 480.0_f32.min(hero.width() - 48.0);
        let field = Rect::from_center_size(hero.center_bottom() - vec2(0.0, 38.0), vec2(w, 40.0));
        let r = form_input(&mut ui.new_child(egui::UiBuilder::new().max_rect(field)), t, &mut d.search, "Search servers", 100, egui::Id::new("discovery_search"), false);
        if r.changed() {
            d.typed = Some(ui.input(|i| i.time));
        } else if r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
            d.typed = Some(0.0);
        }
        ui.add_space(24.0);
        let title = match (d.asked.as_str(), d.servers.is_empty()) {
            ("", _) => "Featured communities".to_string(),
            (q, true) => format!("Results for “{q}”"),
            (q, false) if d.total == 1 => format!("1 community for “{q}”"),
            (q, false) => format!("{} communities for “{q}”", group_digits(d.total as u64)),
        };
        ui.label(RichText::new(title).font(strong(20.0)).color(t.header_primary));
        ui.add_space(16.0);
    }

    /// A server's card. True when its button was pressed.
    fn discovery_card(&self, ui: &mut Ui, t: &Theme, card: Rect, s: &Listed) -> bool {
        let p = ui.painter_at(card);
        p.rect(card, 12.0, t.bg_floating, Stroke::new(1.0_f32, t.border_subtle));
        let cover = card.with_max_y(card.top() + 120.0).shrink(1.0);
        let top = Rounding { nw: 11.0, ne: 11.0, sw: 0.0, se: 0.0 };
        p.rect_filled(cover, top, crate::style::brand().gamma_multiply(0.3));
        if let Some(url) = &s.cover {
            super::paint_cover(ui, cover, url, top);
        }
        // The icon, half over the picture, with a border in the card's colour.
        let icon_at = Rect::from_min_size(pos2(card.left() + 16.0, cover.bottom() - 24.0), vec2(48.0, 48.0));
        p.rect_filled(icon_at.expand(4.0), 16.0, t.bg_floating);
        match &s.icon {
            Some(url) => egui::Image::new(url.as_str()).rounding(12.0).paint_at(ui, icon_at),
            None => {
                p.rect_filled(icon_at, 12.0, t.bg_primary);
                p.text(icon_at.center(), Align2::CENTER_CENTER, super::acronym(&s.name), medium(16.0), t.header_primary);
            }
        }
        let mut x = card.left() + 16.0;
        let y = icon_at.bottom() + 18.0;
        if s.verified || s.partnered {
            let badge = Rect::from_center_size(pos2(x + 8.0, y), vec2(16.0, 16.0));
            p.circle_filled(badge.center(), 8.0, if s.verified { GREEN } else { crate::style::brand() });
            p.text(badge.center(), Align2::CENTER_CENTER, if s.verified { icon::CHECK } else { icon::STAR }, icon_font(9.0), Color32::WHITE);
            ui.interact(badge, egui::Id::new(("discovery_badge", s.id.0)), Sense::hover()).on_hover_text(if s.verified { "Verified" } else { "Discord Partner" });
            x += 22.0;
        }
        super::paint_text_emoji(ui, &p.with_clip_rect(card.shrink2(vec2(12.0, 0.0))), pos2(x, y), &s.name, strong(16.0), t.header_primary);
        let mut job = egui::text::LayoutJob::simple(s.description.clone(), FontId::proportional(14.0), t.text_muted, card.width() - 32.0);
        job.wrap.max_rows = 2;
        let text = ui.fonts(|f| f.layout_job(job));
        p.galley(pos2(card.left() + 16.0, y + 14.0), text, t.text_muted);
        // Online and members, and the button under them.
        let foot = card.bottom() - 62.0;
        let mut x = card.left() + 16.0;
        for (color, count, what) in [(GREEN, s.online, "Online"), (t.text_muted, s.members, "Members")] {
            p.circle_filled(pos2(x + 4.0, foot), 4.0, color);
            x = p.text(pos2(x + 12.0, foot), Align2::LEFT_CENTER, format!("{} {what}", group_digits(count)), medium(12.0), t.text_muted).right() + 12.0;
        }
        let inside = self.store.guilds.contains_key(&s.id);
        let waiting = self.discovery.joining == Some(s.id);
        let b = Rect::from_min_max(pos2(card.left() + 16.0, card.bottom() - 46.0), card.max - vec2(16.0, 12.0));
        let mut at = ui.new_child(egui::UiBuilder::new().max_rect(b));
        let (label, fill) = if waiting { ("Joining…", crate::style::brand()) } else if inside { ("Open", overlay(0.16)) } else { ("Join", crate::style::brand()) };
        button(&mut at, label, fill, Color32::WHITE, b.size(), self.discovery.joining.is_none()).clicked()
    }
}

enum Act {
    /// The list again, from the start.
    Retry,
    /// Open a server, or join it first.
    Enter(Id),
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_listed_server() {
        let v = json!({ "total": 90, "guilds": [{
            "id": "5", "name": "Rust", "description": null, "icon": "abc", "splash": "s", "discovery_splash": "d",
            "approximate_member_count": 1200, "approximate_presence_count": 300, "features": ["VERIFIED", "COMMUNITY"],
        }] });
        let (list, total) = listing(&v);
        assert_eq!(total, 90);
        assert_eq!(
            list,
            [Listed {
                id: Id(5),
                name: "Rust".into(),
                description: String::new(),
                icon: Some("https://cdn.discordapp.com/icons/5/abc.png?size=96".into()),
                cover: Some("https://cdn.discordapp.com/discovery-splashes/5/d.png?size=480".into()),
                members: 1200,
                online: 300,
                verified: true,
                partnered: false,
            }]
        );
    }

    #[test]
    fn searches_answer_in_other_shapes() {
        let guild = json!({ "id": "5", "name": "Rust" });
        for v in [json!([guild]), json!({ "hits": [guild], "nbHits": 1 }), json!({ "guilds": [guild] })] {
            let (list, total) = listing(&v);
            assert_eq!((list.len(), total), (1, 1), "{v}");
        }
        assert_eq!(listing(&Value::Null).0, []);
    }

    #[test]
    fn categories_that_are_primary() {
        let v = json!([{ "id": 1, "name": "Gaming", "is_primary": true }, { "id": 40, "name": "Chess", "is_primary": false }, { "id": 2, "name": { "default": "Music" }, "is_primary": true }]);
        assert_eq!(categories(&v), [(1, "Gaming".to_string()), (2, "Music".to_string())]);
    }

    #[test]
    fn what_is_asked_for() {
        assert_eq!(path(None, "", 0), "/discoverable-guilds?limit=48&offset=0");
        assert_eq!(path(Some(3), " ", 48), "/discoverable-guilds?limit=48&offset=48&categories=3");
        assert_eq!(path(None, "rust & co", 0), "/discoverable-guilds/search?limit=48&offset=0&query=rust+%26+co");
        assert_eq!(path(Some(3), "rust", 0), "/discoverable-guilds/search?limit=48&offset=0&query=rust&category_id=3");
    }
}
