//! The title bar's Tools button: everything Crepuscolo adds, by name, in one
//! menu. The bar itself only shows what you pinned there and what is on and
//! worth knowing about (a fake deafen, streamer mode, a live stream…).

use super::crepuscolo::TopBarPopover;
use super::{inbox, motion, paint_icon};
use crate::app::{RustCord, Screen};
use crate::style::{bold, icon, icon_font, medium, overlay, Theme, MENU_ROUND, ROW_ROUND};
use eframe::egui::{
    self, pos2, vec2, Align2, Color32, CursorIcon, FontId, Frame, Key, Order, Pos2, Rect, RichText, ScrollArea, Sense, Stroke, Ui, ViewportCommand,
    WindowLevel,
};
use rencord::SettingValue;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Tool {
    FakeDeafen,
    SilentTyping,
    SilentMessage,
    StreamerMode,
    HideDms,
    MuteSounds,
    FocusMode,
    CompactChat,
    AlwaysOnTop,
    Saved,
    Snippets,
    Screenshot,
    Export,
    MarkRead,
    VoiceLog,
    Audio,
    Presence,
    Theme,
    Accounts,
    TokenLogin,
    Plugins,
    News,
    Help,
    Admin,
}

/// Things that stay on until you turn them off.
const SWITCHES: &[Tool] = &[
    Tool::FakeDeafen,
    Tool::SilentTyping,
    Tool::SilentMessage,
    Tool::StreamerMode,
    Tool::HideDms,
    Tool::MuteSounds,
    Tool::FocusMode,
    Tool::CompactChat,
    Tool::AlwaysOnTop,
];
/// Things that open or happen.
const ACTIONS: &[Tool] =
    &[Tool::Saved, Tool::Snippets, Tool::Screenshot, Tool::Export, Tool::MarkRead, Tool::VoiceLog, Tool::Audio, Tool::Presence, Tool::Theme];
/// Your accounts and Crepuscolo itself.
const APP: &[Tool] = &[Tool::Accounts, Tool::TokenLogin, Tool::Plugins, Tool::News, Tool::Help, Tool::Admin];

impl Tool {
    fn glyph(self) -> &'static str {
        match self {
            Tool::FakeDeafen => icon::DEAFENED,
            Tool::SilentTyping => "\u{E765}",
            Tool::SilentMessage => icon::BELL_SLASH,
            Tool::StreamerMode => icon::SHIELD,
            Tool::HideDms => icon::EYE_SLASH,
            Tool::MuteSounds => icon::MUTE,
            Tool::FocusMode => "\u{EA3A}",
            Tool::CompactChat => icon::LIST,
            Tool::AlwaysOnTop => icon::PIN,
            Tool::Saved => "\u{E8A4}",
            Tool::Snippets => icon::BOLT,
            Tool::Screenshot => "\u{E722}",
            Tool::Export => icon::DOWNLOAD,
            Tool::MarkRead => icon::CHECK,
            Tool::VoiceLog => "\u{E823}",
            Tool::Audio => icon::HEADPHONES,
            Tool::Presence => icon::GAME_CONTROLLER,
            Tool::Theme => "\u{E790}",
            Tool::Accounts => icon::USER_CIRCLE,
            Tool::TokenLogin => "\u{E8D7}",
            Tool::Plugins => icon::PLUGIN,
            Tool::News => "\u{EBE8}",
            Tool::Help => icon::HELP,
            Tool::Admin => icon::CROWN,
        }
    }

    fn name(self) -> &'static str {
        match self {
            Tool::FakeDeafen => "Fake deafen",
            Tool::SilentTyping => "Hide typing",
            Tool::SilentMessage => "Silent messages",
            Tool::StreamerMode => "Streamer mode",
            Tool::HideDms => "Hide direct messages",
            Tool::MuteSounds => "Mute app sounds",
            Tool::FocusMode => "Focus mode",
            Tool::CompactChat => "Compact chat",
            Tool::AlwaysOnTop => "Always on top",
            Tool::Saved => "Saved messages",
            Tool::Snippets => "Snippets",
            Tool::Screenshot => "Screenshot to chat",
            Tool::Export => "Export this chat",
            Tool::MarkRead => "Mark all as read",
            Tool::VoiceLog => "Voice activity log",
            Tool::Audio => "Audio and streaming",
            Tool::Presence => "Custom presence",
            Tool::Theme => "Theme",
            Tool::Accounts => "Accounts",
            Tool::TokenLogin => "Log in with token",
            Tool::Plugins => "Plugins",
            Tool::News => "What's new",
            Tool::Help => "Discord help",
            Tool::Admin => "Admin console",
        }
    }

    /// What it does, for the tooltip.
    fn tip(self) -> &'static str {
        match self {
            Tool::FakeDeafen => "Others see you muted and deafened; you still hear and speak",
            Tool::SilentTyping => "Nobody sees that you are typing",
            Tool::SilentMessage => "Your messages don't send a notification",
            Tool::StreamerMode => "Hides personal info and tokens while you share your screen",
            Tool::HideDms => "Takes direct messages out of the sidebar",
            Tool::MuteSounds => "Crepuscolo makes no notification sounds",
            Tool::FocusMode => "Only the chat, no lists (Ctrl+Shift+F)",
            Tool::CompactChat => "Tighter messages, more on the screen",
            Tool::AlwaysOnTop => "Keeps this window above the others",
            Tool::Saved => "Messages you saved for later",
            Tool::Snippets => "Texts to reuse: type ;name in a chat",
            Tool::Screenshot => "Captures the screen and attaches it here",
            Tool::Export => "Saves these messages as Markdown, HTML or JSON",
            Tool::MarkRead => "Every server is marked as read",
            Tool::VoiceLog => "Who joined, left or moved in voice",
            Tool::Audio => "Volumes, noise suppression, screen sharing",
            Tool::Presence => "Show your own Playing or Listening status",
            Tool::Theme => "Change the colours",
            Tool::Accounts => "Switch between saved accounts",
            Tool::TokenLogin => "Sign in with a Discord token",
            Tool::Plugins => "Turn plugins on and off",
            Tool::News => "Fixes and new versions of Crepuscolo",
            Tool::Help => "Opens Discord's help centre",
            Tool::Admin => "Ctrl+Shift+A",
        }
    }

    /// On, it shows in the bar even if not pinned: others see something else
    /// than you do, or you need the way back.
    fn shows_when_on(self) -> bool {
        matches!(self, Tool::FakeDeafen | Tool::SilentMessage | Tool::StreamerMode | Tool::FocusMode | Tool::Audio)
    }
}

/// The bar's tools, left to right: the pinned ones, then what is on.
fn in_bar(pinned: &[Tool], here: impl Fn(Tool) -> bool, on: impl Fn(Tool) -> bool) -> Vec<Tool> {
    let also = SWITCHES.iter().chain(ACTIONS).copied().filter(|t| t.shows_when_on() && on(*t) && !pinned.contains(t));
    pinned.iter().copied().chain(also).filter(|t| here(*t)).collect()
}

/// An icon button of the title bar.
pub(super) fn bar_button(ui: &Ui, t: &Theme, r: Rect, id: impl std::hash::Hash, glyph: &str, on: bool) -> egui::Response {
    let b = ui.interact(r, egui::Id::new(("bar_button", egui::Id::new(id))), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
    let lit = motion::hover(ui.ctx(), b.id, b.hovered());
    let on = motion::hover(ui.ctx(), (b.id, "on"), on);
    let press = motion::hover(ui.ctx(), (b.id, "down"), b.is_pointer_button_down_on());
    ui.painter().rect_filled(r, ROW_ROUND, motion::mix(motion::mix(Color32::TRANSPARENT, t.bg_hover, lit), overlay(0.18), on));
    ui.painter().text(r.center(), Align2::CENTER_CENTER, glyph, icon_font(16.0 - 1.5 * press), motion::mix(t.interactive_normal, t.header_primary, lit.max(on)));
    b
}

impl RustCord {
    /// Whether this tool can be used now (its plugin is on, it's yours to use).
    fn tool_here(&self, tool: Tool) -> bool {
        let plugin = |id: &str| self.rencord.enabled(id).is_some();
        match tool {
            Tool::TokenLogin => plugin("TokenLogin"),
            Tool::FocusMode => plugin("FocusMode"),
            Tool::Audio => plugin("QuickAudioControls"),
            Tool::Screenshot => plugin("QuickScreenshot"),
            Tool::Snippets => plugin("QuickSnippets"),
            Tool::Presence => plugin("CustomRPC"),
            Tool::MarkRead => plugin("ReadAllNotifications"),
            Tool::Export => plugin("ChatExporter") && self.current_channel.is_some(),
            Tool::Admin => self.is_crepuscolo_admin(),
            _ => true,
        }
    }

    fn tool_on(&self, tool: Tool) -> bool {
        match tool {
            Tool::FakeDeafen => self.is_fake_deafen_active(self.voice.as_ref().map(|v| v.channel)),
            Tool::SilentTyping => self.rencord.enabled("SilentTyping").is_some(),
            Tool::SilentMessage => self.rencord.setting_bool("SilentMessageToggle", "active"),
            Tool::StreamerMode => self.prefs.streamer_mode,
            Tool::HideDms => self.hide_dms_active(),
            Tool::MuteSounds => self.prefs.sounds_off,
            Tool::FocusMode => self.crepuscolo.focus_mode,
            Tool::CompactChat => self.prefs.compact_chat,
            Tool::AlwaysOnTop => self.crepuscolo.always_on_top,
            Tool::Audio => self.go_live.is_some(),
            _ => false,
        }
    }

    /// The small print at a row's right.
    fn tool_detail(&self, tool: Tool) -> Option<String> {
        let count = |n: usize| (n > 0).then(|| n.to_string());
        match tool {
            Tool::Saved => count(self.crepuscolo.bookmarks.len()),
            Tool::Snippets => count(self.crepuscolo.snippets.len()),
            Tool::VoiceLog => count(self.crepuscolo.voice_logs.len()),
            Tool::Accounts => count(self.accounts.list.len()),
            Tool::Plugins => Some(format!("{} on", self.rencord.enabled_count())),
            Tool::Presence => self.rpc_activities.contains_key(&u64::MAX).then(|| "Active".into()),
            Tool::Audio => self.go_live.is_some().then(|| "Live".into()),
            Tool::Screenshot => self.crepuscolo.screenshot_rx.is_some().then(|| "Capturing…".into()),
            _ => None,
        }
    }

    /// Use a tool. What it opens hangs from `at` (its top right corner).
    fn run_tool(&mut self, ctx: &egui::Context, tool: Tool, at: Pos2) {
        let on = self.tool_on(tool);
        let pass = ctx.cumulative_pass_nr();
        match tool {
            Tool::FakeDeafen => self.toggle_fake_deafen(),
            Tool::SilentTyping => self.rencord.set_enabled_by_id("SilentTyping", !on),
            Tool::SilentMessage => {
                if !on {
                    self.rencord.set_enabled_by_id("SilentMessageToggle", true);
                }
                self.rencord.set_setting_by_id("SilentMessageToggle", "active", SettingValue::Bool(!on));
            }
            Tool::StreamerMode => {
                self.prefs.streamer_mode = !on;
                self.save_prefs();
            }
            Tool::HideDms => self.rencord.set_enabled_by_id("HideDMs", !on),
            Tool::MuteSounds => {
                self.prefs.sounds_off = !on;
                self.save_prefs();
            }
            Tool::FocusMode => self.toggle_focus_mode(),
            Tool::CompactChat => {
                self.prefs.compact_chat = !on;
                self.save_prefs();
            }
            Tool::AlwaysOnTop => {
                self.crepuscolo.always_on_top = !on;
                ctx.send_viewport_cmd(ViewportCommand::WindowLevel(if on { WindowLevel::Normal } else { WindowLevel::AlwaysOnTop }));
            }
            Tool::Saved => self.toggle_inbox(at, inbox::Tab::Saved),
            Tool::Snippets => self.crepuscolo.snippets_open = !self.crepuscolo.snippets_open,
            Tool::Screenshot => {
                if self.crepuscolo.screenshot_rx.is_none() {
                    self.take_quick_screenshot();
                }
            }
            Tool::Export => {
                self.crepuscolo.export_format = self.rencord.setting_text("ChatExporter", "defaultFormat");
                if self.crepuscolo.export_format.is_empty() {
                    self.crepuscolo.export_format = "md".into();
                }
                self.crepuscolo.exporter_open = !self.crepuscolo.exporter_open;
            }
            Tool::MarkRead => {
                let dms = self.rencord.setting_bool("ReadAllNotifications", "includeDms");
                self.mark_all_read(dms);
            }
            Tool::VoiceLog => self.crepuscolo.voice_logs_open = !self.crepuscolo.voice_logs_open,
            Tool::Presence => self.crepuscolo.rpc_open = !self.crepuscolo.rpc_open,
            Tool::Audio => self.crepuscolo.popover = Some((TopBarPopover::QuickAudio, at, pass)),
            Tool::Theme => self.crepuscolo.popover = Some((TopBarPopover::ThemePicker, at, pass)),
            Tool::Accounts => self.crepuscolo.popover = Some((TopBarPopover::SwitchAccounts, at, pass)),
            Tool::Plugins => self.crepuscolo.popover = Some((TopBarPopover::QuickPlugins, at, pass)),
            Tool::TokenLogin => {
                self.crepuscolo.token_remember = self.rencord.setting_bool("TokenLogin", "rememberByDefault");
                self.crepuscolo.token_error = None;
                self.crepuscolo.token_login_open = true;
            }
            Tool::News => {
                self.admin.bug_fixes_open = !self.admin.bug_fixes_open;
                self.admin.bug_fixes_unread = false;
            }
            Tool::Help => ctx.open_url(egui::OpenUrl::new_tab("https://support.discord.com")),
            Tool::Admin => self.admin.modal_open = !self.admin.modal_open,
        }
    }

    /// Tools, and what is pinned or on, right to left from `x`.
    pub(super) fn tools_bar(&mut self, ui: &mut Ui, bar: Rect, x: &mut f32) {
        let t = self.theme.clone();
        let ctx = ui.ctx().clone();
        let place = |x: &mut f32| {
            let r = Rect::from_center_size(pos2(*x - 15.0, bar.center().y), vec2(30.0, 28.0));
            *x -= 34.0;
            r
        };
        if self.screen != Screen::Main {
            if self.rencord.enabled("TokenLogin").is_some() {
                let r = place(x);
                if bar_button(ui, &t, r, "token", Tool::TokenLogin.glyph(), self.crepuscolo.token_login_open).on_hover_text(Tool::TokenLogin.name()).clicked() {
                    self.run_tool(&ctx, Tool::TokenLogin, r.right_bottom());
                }
            }
            return;
        }
        if self.rencord.enabled("CustomTopBar").is_none() {
            // Without the tools, Discord's own Help button.
            let r = place(x);
            if bar_button(ui, &t, r, "help", icon::HELP, false).on_hover_text("Help").clicked() {
                self.run_tool(&ctx, Tool::Help, r.right_bottom());
            }
            return;
        }
        let r = place(x);
        let open = matches!(self.crepuscolo.popover, Some((TopBarPopover::Tools, ..)));
        let b = bar_button(ui, &t, r, "tools", "\u{E9E9}", open);
        if self.admin.bug_fixes_unread {
            ui.painter().circle_filled(r.right_top() + vec2(-6.0, 6.0), 5.0, t.frame);
            ui.painter().circle_filled(r.right_top() + vec2(-6.0, 6.0), 3.5, t.accent);
        }
        if b.on_hover_text("Tools").clicked() {
            self.crepuscolo.popover = (!open).then(|| (TopBarPopover::Tools, pos2(r.right(), bar.bottom()), ctx.cumulative_pass_nr()));
        }
        let shown = in_bar(&self.crepuscolo.top_bar.pinned, |t| self.tool_here(t), |t| self.tool_on(t));
        for tool in shown.into_iter().rev() {
            if *x < bar.left() + 200.0 {
                break;
            }
            let r = place(x);
            let on = self.tool_on(tool);
            let tip = if on { format!("{} is on", tool.name()) } else { tool.name().to_string() };
            if bar_button(ui, &t, r, tool, tool.glyph(), on).on_hover_text(tip).clicked() {
                self.run_tool(&ctx, tool, pos2(r.right(), bar.bottom()));
            }
        }
    }

    /// The Tools menu itself.
    pub(super) fn tools_menu_ui(&mut self, ctx: &egui::Context, at: Pos2, opened: u64) {
        const COLUMN: f32 = 252.0;
        const GAP: f32 = 12.0;
        let t = self.theme.clone();
        let mut close = ctx.input(|i| i.key_pressed(Key::Escape));
        let (mut run, mut pin) = (None, None);
        let area = egui::Area::new(egui::Id::new("tools_menu")).order(Order::Foreground).pivot(Align2::RIGHT_TOP).fixed_pos(at).constrain(true).show(ctx, |ui| {
            popover_frame(&t).show(ui, |ui| {
                ui.set_width(COLUMN * 2.0 + GAP);
                ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
                let room = ctx.screen_rect().height() - at.y - 40.0;
                ScrollArea::vertical().max_height(room).min_scrolled_height(room.min(560.0)).show(ui, |ui| {
                    let mut column = |ui: &mut Ui, title: &str, tools: &[Tool]| {
                        ui.set_width(COLUMN);
                        if !title.is_empty() {
                            heading(ui, &t, title);
                        }
                        for tool in tools.iter().copied().filter(|x| self.tool_here(*x)) {
                            let switch = SWITCHES.contains(&tool).then(|| self.tool_on(tool));
                            let pinned = self.crepuscolo.top_bar.pinned.contains(&tool);
                            let news = tool == Tool::News && self.admin.bug_fixes_unread;
                            match tool_row(ui, &t, tool, switch, pinned, self.tool_detail(tool), news) {
                                RowClick::Run => run = Some(tool),
                                RowClick::Pin => pin = Some(tool),
                                RowClick::None => {}
                            }
                        }
                    };
                    ui.horizontal_top(|ui| {
                        ui.vertical(|ui| column(ui, "On and off", SWITCHES));
                        ui.add_space(GAP);
                        ui.vertical(|ui| column(ui, "Open", ACTIONS));
                    });
                    super::ctx_separator(ui, &t);
                    let app: Vec<Tool> = APP.iter().copied().filter(|x| self.tool_here(*x)).collect();
                    let half = app.len().div_ceil(2);
                    ui.horizontal_top(|ui| {
                        ui.vertical(|ui| column(ui, "", &app[..half]));
                        ui.add_space(GAP);
                        ui.vertical(|ui| column(ui, "", &app[half..]));
                    });
                });
            });
        });
        if let Some(tool) = pin {
            let pinned = &mut self.crepuscolo.top_bar.pinned;
            if let Some(i) = pinned.iter().position(|x| *x == tool) {
                pinned.remove(i);
            } else {
                pinned.push(tool);
            }
            self.crepuscolo.top_bar.save(self.config_dir.as_deref());
        }
        let outside = ctx.cumulative_pass_nr() > opened
            && ctx.input(|i| i.pointer.any_click() && i.pointer.interact_pos().is_some_and(|p| !area.response.rect.contains(p) && p.y > at.y));
        close |= outside;
        if let Some(tool) = run {
            // Switches stay in reach; the rest take the menu's place.
            close |= !SWITCHES.contains(&tool) || tool == Tool::FocusMode;
            if close {
                self.crepuscolo.popover = None;
            }
            self.run_tool(ctx, tool, at);
        } else if close {
            self.crepuscolo.popover = None;
        }
    }
}

/// The look of what hangs from the title bar.
pub(super) fn popover_frame(t: &Theme) -> Frame {
    Frame::none()
        .fill(t.bg_floating)
        .rounding(MENU_ROUND)
        .stroke(Stroke::new(1.0_f32, t.border_subtle))
        .inner_margin(12.0)
        .shadow(egui::epaint::Shadow { offset: vec2(0.0, 12.0), blur: 32.0, spread: 0.0, color: Color32::from_black_alpha(110) })
}

fn heading(ui: &mut Ui, t: &Theme, title: &str) {
    ui.horizontal(|ui| {
        ui.add_space(8.0);
        ui.label(bold(title).size(13.0).color(t.text_muted));
    });
    ui.add_space(6.0);
}

enum RowClick {
    None,
    Run,
    Pin,
}

/// Icon, name, then its switch or small print; the pin shows under the
/// pointer, and stays while the tool is pinned.
fn tool_row(ui: &mut Ui, t: &Theme, tool: Tool, switch: Option<bool>, pinned: bool, detail: Option<String>, news: bool) -> RowClick {
    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 36.0), Sense::click());
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    let over = ui.rect_contains_pointer(r);
    let lit = motion::hover(ui.ctx(), ("tool_row", tool), over);
    ui.painter().rect_filled(r, ROW_ROUND, motion::mix(Color32::TRANSPARENT, t.bg_hover, lit));
    let on = switch == Some(true);
    let ink = motion::mix(t.interactive_normal, t.header_primary, if on { 1.0 } else { lit });
    paint_icon(ui.painter(), Rect::from_center_size(pos2(r.left() + 18.0, r.center().y), vec2(18.0, 18.0)), tool.glyph(), ink);
    ui.painter().text(pos2(r.left() + 38.0, r.center().y), Align2::LEFT_CENTER, tool.name(), medium(14.0), t.header_primary);
    let mut right = r.right() - 8.0;
    if let Some(on) = switch {
        let s = Rect::from_center_size(pos2(right - 15.0, r.center().y), vec2(30.0, 18.0));
        let how = motion::open(ui.ctx(), ("tool_switch", tool), on);
        ui.painter().rect_filled(s, 9.0, motion::mix(overlay(0.22), t.accent, how));
        ui.painter().circle_filled(pos2(egui::lerp((s.left() + 9.0)..=(s.right() - 9.0), how), s.center().y), 6.5, Color32::WHITE);
        right = s.left() - 6.0;
    } else if news {
        let g = ui.painter().layout_no_wrap("New".into(), FontId::new(12.0, egui::FontFamily::Name(crate::style::BOLD.into())), Color32::WHITE);
        let pill = Rect::from_center_size(pos2(right - g.size().x / 2.0 - 6.0, r.center().y), vec2(g.size().x + 12.0, 18.0));
        ui.painter().rect_filled(pill, 9.0, t.accent);
        ui.painter().galley(pill.center() - g.size() / 2.0, g, Color32::WHITE);
        right = pill.left() - 6.0;
    } else if let Some(d) = detail {
        let g = ui.painter().layout_no_wrap(d, medium(13.0), t.text_muted);
        right -= g.size().x;
        ui.painter().galley(pos2(right, r.center().y - g.size().y / 2.0), g, t.text_muted);
        right -= 6.0;
    }
    let spot = Rect::from_center_size(pos2(right - 11.0, r.center().y), vec2(24.0, 24.0));
    if over || pinned {
        let p = ui.interact(spot, egui::Id::new(("tool_pin", tool)), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
        let c = if pinned { t.text_link } else { motion::tint(&p, t.text_muted, t.header_primary) };
        ui.painter().text(spot.center(), Align2::CENTER_CENTER, if pinned { "\u{E735}" } else { "\u{E734}" }, icon_font(14.0), c);
        if p.on_hover_text(if pinned { "Take off the title bar" } else { "Keep in the title bar" }).clicked() {
            return RowClick::Pin;
        }
    }
    if resp.on_hover_text(tool.tip()).clicked() {
        RowClick::Run
    } else {
        RowClick::None
    }
}

/// A popover's title, with the way back to the Tools menu. True: go back.
pub(super) fn popover_title(ui: &mut Ui, t: &Theme, title: &str) -> bool {
    let mut back = false;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        let (r, b) = ui.allocate_exact_size(vec2(28.0, 28.0), Sense::click());
        ui.painter().rect_filled(r, ROW_ROUND, motion::tint(&b, Color32::TRANSPARENT, t.bg_hover));
        ui.painter().text(r.center(), Align2::CENTER_CENTER, icon::BACK, icon_font(12.0), motion::tint(&b, t.interactive_normal, t.header_primary));
        back = b.on_hover_cursor(CursorIcon::PointingHand).on_hover_text("All tools").clicked();
        ui.label(bold(title).size(16.0).color(t.header_primary));
    });
    ui.add_space(10.0);
    back
}

/// A row with a name (and what it does) and a switch. True: it was flipped.
pub(super) fn switch_row(ui: &mut Ui, t: &Theme, name: &str, about: &str, on: &mut bool) -> bool {
    let before = *on;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 12.0;
        let w = ui.available_width() - 52.0;
        ui.vertical(|ui| {
            ui.set_width(w);
            ui.spacing_mut().item_spacing.y = 2.0;
            ui.add(egui::Label::new(RichText::new(name).font(medium(14.0)).color(t.header_primary)).truncate());
            if !about.is_empty() {
                ui.add(egui::Label::new(RichText::new(about).size(12.5).color(t.text_muted)).wrap());
            }
        });
        super::toggle_switch(ui, on, t);
    });
    *on != before
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::crepuscolo::TopBarPrefs;

    /// The menu is the only way to most tools: none may be missing from it.
    #[test]
    fn every_tool_is_in_the_menu_once() {
        let mut all: Vec<Tool> = SWITCHES.iter().chain(ACTIONS).chain(APP).copied().collect();
        // (Admin is the enum's last.)
        assert_eq!(all.len(), Tool::Admin as usize + 1);
        all.sort_by_key(|t| *t as usize);
        all.dedup();
        assert_eq!(all.len(), Tool::Admin as usize + 1);
    }

    /// The title bar starts empty, also for who had the old row of icons.
    #[test]
    fn the_old_bars_icons_are_not_pinned() {
        let old: TopBarPrefs = serde_json::from_str(r#"{"show_labels": true, "fake_deafen": true, "theme": true, "exporter": false}"#).unwrap();
        assert!(old.pinned.is_empty());
        let kept: TopBarPrefs = serde_json::from_str(r#"{"pinned": ["screenshot", "fake_deafen"]}"#).unwrap();
        assert_eq!(kept.pinned, [Tool::Screenshot, Tool::FakeDeafen]);
    }

    #[test]
    fn the_bar_shows_what_is_pinned_and_what_is_on() {
        let on = |t| matches!(t, Tool::StreamerMode | Tool::CompactChat | Tool::Screenshot);
        assert_eq!(in_bar(&[], |_| true, |_| false), []);
        // Compact chat is on too, but you can see that yourself.
        assert_eq!(in_bar(&[Tool::Screenshot], |_| true, on), [Tool::Screenshot, Tool::StreamerMode]);
        assert_eq!(in_bar(&[Tool::StreamerMode], |_| true, on), [Tool::StreamerMode]);
        assert_eq!(in_bar(&[Tool::Admin, Tool::Theme], |t| t != Tool::Admin, |_| false), [Tool::Theme]);
    }
}
