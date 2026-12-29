//! Login screen: what to know before logging in, then Discord's own login page
//! (`login_view`), which fills the window under the title bar. A notice bar
//! sits above it when there is something to say.
//!
//! Discord sometimes suspends an account that an unofficial app uses. This
//! says so while nothing has been asked of Discord yet, and what to do when it
//! has happened.

use crate::app::RustCord;
use crate::ui::motion;
use crate::ui::settings::{action_button, ButtonKind};
use eframe::egui::{self, pos2, vec2, Align, Align2, Button, CentralPanel, Color32, FontId, Frame, Layout, Pos2, Rect, RichText, Sense, Shape, Stroke, Ui, UiBuilder};
use std::time::{Duration, Instant};

/// Discord's notice bar: 36 px, 14 px medium text, centred.
const NOTICE: f32 = 36.0;
/// The warning's column.
const COLUMN: f32 = 440.0;
/// How long after one of [`Risky`]'s actions a login that ends is put down to it.
const FOLLOWS: Duration = Duration::from_secs(60);

/// What Discord has been seen to end an account's logins right after.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Risky {
    FriendRequest,
    Block,
    Join,
}

impl Risky {
    /// The one behind a login that ended at `now`, if the last was moments ago.
    pub fn behind(last: Option<(Instant, Risky)>, now: Instant) -> Option<Risky> {
        last.filter(|(at, _)| now.saturating_duration_since(*at) < FOLLOWS).map(|(_, what)| what)
    }
}

/// What the login screen says before it opens Discord's page.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Card {
    /// You're about to log in.
    Before,
    /// Discord ended `name`'s login, maybe because of what was done just before.
    Ended { name: Option<String>, after: Option<Risky> },
}

impl Card {
    fn title(&self) -> String {
        match self {
            Card::Before => "Before you log in".into(),
            Card::Ended { name: Some(name), .. } => format!("Discord signed {name} out"),
            Card::Ended { name: None, .. } => "Discord signed you out".into(),
        }
    }

    fn text(&self) -> &'static str {
        match self {
            Card::Before => {
                "Crepuscolo isn't made by Discord, and Discord sometimes suspends accounts that use an unofficial app. It can happen right after you log in, send a friend request, block someone or join a server."
            }
            Card::Ended { after, .. } => match after {
                Some(Risky::FriendRequest) => "It happened right after a friend request, so Discord may have suspended the account.",
                Some(Risky::Block) => "It happened right after you blocked or unblocked someone, so Discord may have suspended the account.",
                Some(Risky::Join) => "It happened right after you tried to join a server, so Discord may have suspended the account.",
                None => "If you didn't change your password or log out your devices yourself, Discord may have suspended the account.",
            },
        }
    }

    fn steps_title(&self) -> &'static str {
        match self {
            Card::Before => "If it happens to you",
            Card::Ended { .. } => "What to do now",
        }
    }
}

const STEPS: [&str; 3] = [
    "Look for an email from Discord, in the spam folder too.",
    "Set a new password with the button in that email.",
    "Log in on discord.com or in Discord's own app first. Don't keep trying here.",
];
const NO_PROMISE: &str = "A new password usually ends the suspension, but nobody can promise it. Don't use an account you can't afford to lose.";

enum Click {
    /// Go on to Discord's login page.
    LogIn,
    /// Discord's website, in the browser.
    Website,
}

impl RustCord {
    pub fn login_ui(&mut self, ctx: &egui::Context) {
        let t = self.theme.clone();
        // Each visit starts with the warning, unless you've switched it off.
        if self.login.card.is_none() && !self.login.go {
            if self.prefs.login_warning_hidden {
                self.login.go = true;
            } else {
                self.login.card = Some(Card::Before);
            }
        }
        let gap = super::PAGE_GAP;
        CentralPanel::default().frame(Frame::none().fill(t.frame).inner_margin(egui::Margin { left: gap, right: gap, top: 0.0, bottom: gap })).show(ctx, |ui| {
            let mut area = ui.max_rect();
            ui.painter().rect_filled(area, crate::style::PAGE_ROUND, t.bg_primary);
            // Adding an account: a bar that says so, whose × goes back to the running one.
            let adding = self.adding_account && self.login.notice.is_none();
            let notice = self.login.notice.clone().or_else(|| adding.then(|| "Log in to add an account".to_string()));
            if let Some(text) = notice {
                let bar = Rect::from_min_size(area.min, vec2(area.width(), NOTICE));
                area.min.y = bar.bottom();
                ui.painter().rect_filled(bar, egui::Rounding { nw: 14.0, ne: 14.0, sw: 0.0, se: 0.0 }, if adding { t.accent } else { t.danger });
                ui.painter().text(bar.center(), Align2::CENTER_CENTER, text, crate::style::medium(14.0), Color32::WHITE);
                let close = Rect::from_center_size(pos2(bar.right() - NOTICE / 2.0, bar.center().y), vec2(24.0, 24.0));
                let b = ui.interact(close, egui::Id::new("login_notice_close"), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
                let c = motion::tint(&b, crate::style::rgba(255, 255, 255, 200), Color32::WHITE);
                let (m, h) = (ui.painter().round_pos_to_pixels(close.center()), 4.5);
                ui.painter().line_segment([m + vec2(-h, -h), m + vec2(h, h)], Stroke::new(1.5_f32, c));
                ui.painter().line_segment([m + vec2(-h, h), m + vec2(h, -h)], Stroke::new(1.5_f32, c));
                if b.clicked() {
                    if self.adding_account {
                        self.cancel_add_account();
                    } else {
                        self.login.notice = None;
                    }
                }
            }
            if let Some(card) = self.login.card.clone() {
                self.login.webview_rect = None;
                self.login_card(ui, &t, area, &card);
                return;
            }
            match self.login.open_error.clone() {
                // WebView2 couldn't start: say so, and offer another go.
                Some(err) => {
                    self.login.webview_rect = None;
                    let rect = Rect::from_center_size(area.center(), vec2(area.width().min(440.0), 140.0));
                    ui.allocate_new_ui(UiBuilder::new().max_rect(rect), |ui| {
                        ui.vertical_centered(|ui| {
                            ui.label(crate::style::bold("Couldn't open the login page").size(20.0).color(t.header_primary));
                            ui.add_space(8.0);
                            ui.label(RichText::new(err).size(14.0).color(t.header_secondary));
                            ui.add_space(16.0);
                            let retry = Button::new(RichText::new("Try Again").font(crate::style::medium(14.0)).color(Color32::WHITE)).fill(t.accent).min_size(vec2(120.0, 38.0));
                            if ui.add(retry).clicked() {
                                self.login.open_error = None;
                            }
                        });
                    });
                }
                None => self.login.webview_rect = Some(area),
            }
        });
    }

    /// The warning, in the middle of `area` (scrolled when it doesn't fit).
    fn login_card(&mut self, ui: &mut Ui, t: &crate::style::Theme, area: Rect, card: &Card) {
        let ctx = ui.ctx().clone();
        let before = *card == Card::Before;
        let height_id = egui::Id::new(("login_card_height", before));
        let height = ctx.data(|d| d.get_temp::<f32>(height_id)).unwrap_or(420.0);
        let mut click = None;
        let mut hide = self.login.hide_warning;
        ui.allocate_new_ui(UiBuilder::new().max_rect(area), |ui| {
            egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
                ui.add_space(((area.height() - height) / 2.0).max(24.0));
                let left = ((ui.available_width() - COLUMN) / 2.0).max(24.0);
                let mark = motion::Mark::new(ui);
                let column = ui.horizontal_top(|ui| {
                    ui.add_space(left);
                    ui.vertical(|ui| {
                        ui.set_width(COLUMN);
                        click = card_ui(ui, t, card, &mut hide);
                    });
                });
                ui.add_space(24.0);
                mark.arrive(&ctx, "login_card", before as u64, vec2(0.0, 12.0));
                let now = column.response.rect.height();
                if (now - height).abs() > 0.5 {
                    ctx.data_mut(|d| d.insert_temp(height_id, now));
                    ctx.request_repaint();
                }
            });
        });
        self.login.hide_warning = hide;
        match click {
            Some(Click::LogIn) => {
                if hide && before {
                    self.prefs.login_warning_hidden = true;
                    self.save_prefs();
                }
                self.login.card = None;
                self.login.go = true;
                ctx.request_repaint();
            }
            Some(Click::Website) => ctx.open_url(egui::OpenUrl::new_tab("https://discord.com/login")),
            None => {}
        }
    }
}

fn card_ui(ui: &mut Ui, t: &crate::style::Theme, card: &Card, hide: &mut bool) -> Option<Click> {
    let mut click = None;
    let before = *card == Card::Before;
    dusk(ui, t, before);
    ui.add_space(20.0);
    ui.add(egui::Label::new(crate::style::bold(card.title()).size(24.0).color(t.header_primary)).wrap());
    ui.add_space(10.0);
    paragraph(ui, card.text(), t.text_normal);
    ui.add_space(20.0);
    ui.label(RichText::new(card.steps_title()).font(crate::style::medium(15.0)).color(t.header_primary));
    for (n, step) in STEPS.into_iter().enumerate() {
        ui.add_space(8.0);
        let galley = ui.painter().layout(step.to_string(), FontId::proportional(15.0), t.text_normal, ui.available_width() - 24.0);
        let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), galley.size().y), Sense::hover());
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Label, true, step));
        ui.painter().text(rect.min, Align2::LEFT_TOP, format!("{}.", n + 1), crate::style::medium(15.0), crate::style::brand_text());
        ui.painter().galley(rect.min + vec2(24.0, 0.0), galley, t.text_normal);
    }
    ui.add_space(20.0);
    paragraph(ui, NO_PROMISE, t.text_muted);
    ui.add_space(24.0);
    ui.allocate_ui_with_layout(vec2(ui.available_width(), 36.0), Layout::left_to_right(Align::Center), |ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        if before {
            super::compose_tools::checkbox(ui, t, hide, "Don't show this again");
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if before {
                if action_button(ui, t, "Continue to login", ButtonKind::Primary).clicked() {
                    click = Some(Click::LogIn);
                }
            } else {
                // (What the steps say comes first.)
                if action_button(ui, t, "Open discord.com", ButtonKind::Primary).clicked() {
                    click = Some(Click::Website);
                }
                if action_button(ui, t, "Log in here", ButtonKind::Secondary).clicked() {
                    click = Some(Click::LogIn);
                }
            }
        });
    });
    click
}

fn paragraph(ui: &mut Ui, text: &str, color: Color32) {
    ui.add(egui::Label::new(RichText::new(text).size(15.0).color(color)).wrap());
}

/// The name's picture: a sun on the horizon in your theme's colour, that has
/// come up before you log in and gone down when Discord ended the login.
fn dusk(ui: &mut Ui, t: &crate::style::Theme, up: bool) {
    const R: f32 = 22.0;
    let (rect, resp) = ui.allocate_exact_size(vec2(96.0, 44.0), Sense::hover());
    let horizon = rect.top() + 30.0;
    // How far it has moved since the screen opened (0–1).
    let ctx = ui.ctx();
    let now = ctx.input(|i| i.time);
    let since_id = resp.id.with(("dusk", up));
    let since = ctx.data_mut(|d| *d.get_temp_mut_or_insert_with(since_id, || now));
    let x = if motion::enabled() { ((now - since) as f32 / 0.9).clamp(0.0, 1.0) } else { 1.0 };
    if x < 1.0 {
        ctx.request_repaint();
    }
    let moved = motion::out_cubic(x);
    let height = if up { moved } else { 1.0 - 0.72 * moved };
    let sun = pos2(rect.left() + 48.0, horizon + R * (1.0 - 0.95 * height));
    let accent = crate::style::brand();
    let sky = ui.painter().with_clip_rect(Rect::from_min_max(rect.min - vec2(40.0, 40.0), pos2(rect.right() + 40.0, horizon)).intersect(ui.clip_rect()));
    for (grow, a) in [(16.0, 0.05), (10.0, 0.08), (5.0, 0.12)] {
        sky.circle_filled(sun, R + grow, accent.gamma_multiply(a * height));
    }
    sky.circle_filled(sun, R, accent.lerp_to_gamma(Color32::WHITE, 0.12));
    let line = |y: f32, half: f32, color: Color32| {
        let ends: [Pos2; 2] = [pos2(sun.x - half, y), pos2(sun.x + half, y)];
        ui.painter().add(Shape::line_segment(ends, Stroke::new(2.0_f32, color)));
    };
    line(horizon + 1.0, 48.0, t.interactive_muted);
    // Its light on the water, shorter the lower it is.
    line(horizon + 7.0, 6.0 + 18.0 * height, accent.gamma_multiply(0.7));
    line(horizon + 13.0, 3.0 + 9.0 * height, accent.gamma_multiply(0.45));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_login_that_ends_moments_after_a_friend_request_is_put_down_to_it() {
        let then = Instant::now();
        assert_eq!(Risky::behind(Some((then, Risky::FriendRequest)), then + Duration::from_secs(11)), Some(Risky::FriendRequest));
        assert_eq!(Risky::behind(Some((then, Risky::Block)), then + Duration::from_secs(3600)), None);
        assert_eq!(Risky::behind(None, then), None);
    }
}
