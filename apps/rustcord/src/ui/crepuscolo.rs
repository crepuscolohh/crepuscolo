//! Crepuscolo UI extensions:
//! - Customizable Top-Right Quick Action Bar (`CustomTopBar`)
//! - Quick Plugins popover (50 plugins), Switch Accounts dropdown, Theme quick switcher
//! - Token Login dialog (`TokenLogin`)
//! - Voice Activity Log viewer (`VoiceLogs`)
//! - Server Info (`ServerInfo`), View Raw (`ViewRaw`), and Hidden Channel info modals
//! - FakeDeafen state spoofing, AutoIdleMute, VoiceEvents, VoiceDisconnectAlert, FollowVoiceUser

use crate::app::{RustCord, Screen, SettingsTab};
use super::motion;
use crate::style::{bold, icon, medium, overlay, Theme};
use discord::model::{channel_kind, Id};
use eframe::egui::{
    self, pos2, vec2, Align, Align2, Button, Color32, CursorIcon, Frame, Key, Layout, Order,
    Pos2, Rect, RichText, Rounding, ScrollArea, Sense, Stroke, TextEdit, Ui, ViewportCommand,
    WindowLevel,
};
use rencord::{PluginCategory, SettingValue};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, VecDeque};
use std::path::Path;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct TopBarPrefs {
    /// Names beside the icons. (Once `show_labels`, on for everyone: the bar
    /// is icons now, with their names in the tooltips, unless asked for.)
    pub labels: bool,
    pub fake_deafen: bool,
    pub accounts: bool,
    pub token_login: bool,
    pub plugins: bool,
    pub silent_typing: bool,
    pub silent_msg: bool,
    pub streamer_mode: bool,
    pub hide_dms: bool,
    pub voice_logs: bool,
    pub theme: bool,
    pub mark_read: bool,
    pub compact: bool,
    pub sounds: bool,
    pub always_on_top: bool,
    pub custom_rpc: bool,
    pub snippets: bool,
    pub exporter: bool,
    pub screenshot: bool,
    pub focus_mode: bool,
    pub quick_audio: bool,
    pub bookmarks: bool,
    pub bug_fixes: bool,
}

impl Default for TopBarPrefs {
    fn default() -> Self {
        Self {
            labels: false,
            fake_deafen: true,
            accounts: true,
            token_login: true,
            plugins: true,
            silent_typing: true,
            silent_msg: false,
            streamer_mode: true,
            hide_dms: false,
            voice_logs: false,
            theme: true,
            mark_read: false,
            compact: false,
            sounds: false,
            always_on_top: false,
            custom_rpc: true,
            snippets: true,
            exporter: false,
            screenshot: true,
            focus_mode: true,
            quick_audio: true,
            bookmarks: true,
            bug_fixes: true,
        }
    }
}

impl TopBarPrefs {
    pub fn load(config_dir: Option<&Path>) -> Self {
        config_dir
            .and_then(|d| std::fs::read_to_string(d.join("topbar.json")).ok())
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default()
    }

    pub fn save(&self, config_dir: Option<&Path>) {
        let Some(dir) = config_dir else { return };
        let _ = std::fs::create_dir_all(dir);
        if let Ok(json) = serde_json::to_string_pretty(self) {
            let _ = std::fs::write(dir.join("topbar.json"), json);
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TopBarPopover {
    Customize,
    QuickPlugins,
    SwitchAccounts,
    ThemePicker,
    QuickAudio,
}

/// Persisted Custom Rich Presence configuration (`~/.config/crepuscolo/rpc.json`).
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct CustomRpcConfig {
    pub enabled: bool,
    /// 0 = Playing, 1 = Streaming, 2 = Listening, 3 = Watching, 5 = Competing
    pub kind: u8,
    pub name: String,
    pub details: String,
    pub state: String,
    pub stream_url: String,
    pub show_timer: bool,
    pub app_id: String,
    pub large_image: String,
    pub large_text: String,
    pub small_image: String,
    pub small_text: String,
    pub btn1_label: String,
    pub btn1_url: String,
    pub btn2_label: String,
    pub btn2_url: String,
    pub party_current: u32,
    pub party_max: u32,
}

impl Default for CustomRpcConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            kind: 0,
            name: format!("Crepuscolo on {}", super::process_viewer::SYSTEM),
            details: "Native Discord Client".into(),
            state: "60 Plugins Active".into(),
            stream_url: String::new(),
            show_timer: true,
            app_id: String::new(),
            large_image: String::new(),
            large_text: String::new(),
            small_image: String::new(),
            small_text: String::new(),
            btn1_label: String::new(),
            btn1_url: String::new(),
            btn2_label: String::new(),
            btn2_url: String::new(),
            party_current: 0,
            party_max: 0,
        }
    }
}

impl CustomRpcConfig {
    pub fn load(config_dir: Option<&Path>) -> Self {
        config_dir
            .and_then(|d| std::fs::read_to_string(d.join("rpc.json")).ok())
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default()
    }
    pub fn save(&self, config_dir: Option<&Path>) {
        let Some(dir) = config_dir else { return };
        let _ = std::fs::create_dir_all(dir);
        if let Ok(json) = serde_json::to_string_pretty(self) {
            let _ = std::fs::write(dir.join("rpc.json"), json);
        }
    }
}

/// Reusable message snippet (`~/.config/crepuscolo/snippets.json`).
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SnippetItem {
    pub trigger: String,
    pub title: String,
    pub body: String,
}

fn default_snippets() -> Vec<SnippetItem> {
    vec![
        SnippetItem { trigger: "shrug".into(), title: "Shrug".into(), body: "¯\\_(ツ)_/¯".into() },
        SnippetItem { trigger: "tableflip".into(), title: "Table Flip".into(), body: "(╯°□°)╯︵ ┻━┻".into() },
        SnippetItem { trigger: "unflip".into(), title: "Unflip Table".into(), body: "┬─┬ノ( º _ ºノ)".into() },
        SnippetItem { trigger: "crepuscolo".into(), title: "Crepuscolo Badge".into(), body: "Sent from **Crepuscolo** (native Discord client)".into() },
    ]
}

fn load_snippets(config_dir: Option<&Path>) -> Vec<SnippetItem> {
    config_dir
        .and_then(|d| std::fs::read_to_string(d.join("snippets.json")).ok())
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_else(default_snippets)
}

fn load_user_notes(config_dir: Option<&Path>) -> HashMap<u64, String> {
    config_dir
        .and_then(|d| std::fs::read_to_string(d.join("notes.json")).ok())
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

pub struct CrepuscoloState {
    pub plugin_search: String,
    pub plugin_category: Option<PluginCategory>,
    pub plugin_only_enabled: bool,
    pub quick_plugin_search: String,
    pub top_bar: TopBarPrefs,
    pub popover: Option<(TopBarPopover, Pos2, u64)>,
    pub token_login_open: bool,
    pub token_input: String,
    pub token_remember: bool,
    pub token_error: Option<String>,
    pub raw_modal: Option<(String, String)>,
    pub voice_logs_open: bool,
    pub voice_logs: VecDeque<String>,
    pub always_on_top: bool,
    pub auto_idle_triggered: bool,
    /// Last seen (guild, user) -> (channel, streaming) for voice event/log tracking.
    pub voice_snapshot: HashMap<(Option<Id>, Id), (Option<Id>, bool)>,
    /// Custom Rich Presence Studio state.
    pub rpc_open: bool,
    pub custom_rpc: CustomRpcConfig,
    /// Quick Snippets & Macros state.
    pub snippets_open: bool,
    pub snippets: Vec<SnippetItem>,
    pub snippet_search: String,
    pub snippet_new_trigger: String,
    pub snippet_new_title: String,
    pub snippet_new_body: String,
    /// Chat Exporter modal state.
    pub exporter_open: bool,
    pub export_format: String,
    /// Focus / Zen mode state (plus remembered `sounds_off` before entering focus mode).
    pub focus_mode: bool,
    pub focus_prev_sounds_off: Option<bool>,
    /// Private local sticky notes per Discord user ID.
    pub user_notes: std::sync::Mutex<HashMap<u64, String>>,
    /// Pending async Quick Screenshot task: `(target_channel, receiver)`.
    pub screenshot_rx: Option<(Id, std::sync::mpsc::Receiver<Result<(u32, u32, Vec<u8>), String>>)>,
    /// Active drag-and-drop move of a voice member: `(guild_id, user_id, source_channel_id)`.
    pub voice_member_drag: Option<(Id, Id, Id)>,
    /// "Set Voice Channel Status" modal: `(channel_id, status_draft)`.
    pub voice_status_modal: Option<(Id, String)>,
    /// Saved Messages / Bookmarks ("Save for Later" feature).
    pub bookmarks: Vec<SavedBookmark>,
    /// Active floating Voice Channel Emoji Reactions: `(channel_id, user_id, emoji, started_at)`.
    pub voice_effects: Vec<(Id, Option<Id>, String, std::time::Instant)>,
}

/// Persisted Saved Message / Bookmark (`~/.config/crepuscolo/bookmarks.json`).
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SavedBookmark {
    pub message_id: u64,
    pub channel_id: u64,
    pub guild_id: Option<u64>,
    pub channel_name: String,
    pub author: String,
    pub timestamp: String,
    pub content: String,
}

fn load_bookmarks(config_dir: Option<&Path>) -> Vec<SavedBookmark> {
    config_dir
        .and_then(|d| std::fs::read_to_string(d.join("bookmarks.json")).ok())
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

impl CrepuscoloState {
    pub fn load(config_dir: Option<&Path>) -> Self {
        Self {
            plugin_search: String::new(),
            plugin_category: None,
            plugin_only_enabled: false,
            quick_plugin_search: String::new(),
            top_bar: TopBarPrefs::load(config_dir),
            popover: None,
            token_login_open: false,
            token_input: String::new(),
            token_remember: true,
            token_error: None,
            raw_modal: None,
            voice_logs_open: false,
            voice_logs: VecDeque::new(),
            always_on_top: false,
            auto_idle_triggered: false,
            voice_snapshot: HashMap::new(),
            rpc_open: false,
            custom_rpc: CustomRpcConfig::load(config_dir),
            snippets_open: false,
            snippets: load_snippets(config_dir),
            snippet_search: String::new(),
            snippet_new_trigger: String::new(),
            snippet_new_title: String::new(),
            snippet_new_body: String::new(),
            exporter_open: false,
            export_format: "md".into(),
            focus_mode: false,
            focus_prev_sounds_off: None,
            user_notes: std::sync::Mutex::new(load_user_notes(config_dir)),
            screenshot_rx: None,
            voice_member_drag: None,
            voice_status_modal: None,
            bookmarks: load_bookmarks(config_dir),
            voice_effects: Vec::new(),
        }
    }

    pub fn save_bookmarks(&self, config_dir: Option<&Path>) {
        let Some(dir) = config_dir else { return };
        let _ = std::fs::create_dir_all(dir);
        if let Ok(json) = serde_json::to_string_pretty(&self.bookmarks) {
            let _ = std::fs::write(dir.join("bookmarks.json"), json);
        }
    }

    pub fn save_snippets(&self, config_dir: Option<&Path>) {
        let Some(dir) = config_dir else { return };
        let _ = std::fs::create_dir_all(dir);
        if let Ok(json) = serde_json::to_string_pretty(&self.snippets) {
            let _ = std::fs::write(dir.join("snippets.json"), json);
        }
    }

    pub fn save_user_notes(&self, config_dir: Option<&Path>) {
        let Some(dir) = config_dir else { return };
        let _ = std::fs::create_dir_all(dir);
        if let Ok(guard) = self.user_notes.lock() {
            if let Ok(json) = serde_json::to_string_pretty(&*guard) {
                let _ = std::fs::write(dir.join("notes.json"), json);
            }
        }
    }
}

impl RustCord {
    pub fn max_accounts_limit(&self) -> usize {
        if let Some(n) = self.rencord.setting_number("MoreAccounts", "maxAccounts") {
            (n.round() as usize).clamp(5, 50)
        } else {
            crate::accounts::MAX
        }
    }

    pub fn hide_dms_active(&self) -> bool {
        let Some(e) = self.rencord.enabled("HideDMs") else { return false };
        if e.settings.bool("onlyInStreamerMode") {
            self.prefs.streamer_mode
        } else {
            true
        }
    }

    pub fn is_fake_deafen_active(&self, channel: Option<Id>) -> bool {
        let Some(e) = self.rencord.enabled("FakeDeafen") else { return false };
        if !e.settings.bool("active") {
            return false;
        }
        if let Some(ch) = channel {
            let s = ch.to_string();
            if e.settings.list("ignoreChannels").iter().any(|x| x == &s) {
                return false;
            }
        }
        true
    }

    /// Returns `(gateway_mute, gateway_deaf)` applying FakeDeafen spoofing if active.
    pub fn effective_gateway_voice_state(&self, channel: Option<Id>) -> (bool, bool) {
        let real_mute = self.self_mute || self.self_deaf;
        let real_deaf = self.self_deaf;
        if let Some(e) = self.rencord.enabled("FakeDeafen") {
            if e.settings.bool("active") {
                let ignored = channel.is_some_and(|ch| {
                    let s = ch.to_string();
                    e.settings.list("ignoreChannels").iter().any(|x| x == &s)
                });
                if !ignored {
                    let fm = e.settings.bool("fakeMute");
                    let fd = e.settings.bool("fakeDeafen");
                    return (real_mute || fm || fd, real_deaf || fd);
                }
            }
        }
        (real_mute, real_deaf)
    }

    pub fn toggle_fake_deafen(&mut self) {
        let currently_active = self.rencord.enabled("FakeDeafen").is_some_and(|e| e.settings.bool("active"));
        if !currently_active {
            self.rencord.set_enabled_by_id("FakeDeafen", true);
            self.rencord.set_setting_by_id("FakeDeafen", "active", SettingValue::Bool(true));
            self.toast("FakeDeafen ON — shown muted/deafened while audio stays live.", false);
        } else {
            self.rencord.set_setting_by_id("FakeDeafen", "active", SettingValue::Bool(false));
            self.toast("FakeDeafen OFF", false);
        }
        self.voice_mute_changed();
    }

    pub fn record_voice_log(&mut self, line: String) {
        if self.rencord.enabled("VoiceLogs").is_none() {
            return;
        }
        let max = self
            .rencord
            .setting_number("VoiceLogs", "maxEntries")
            .unwrap_or(200.0)
            .round()
            .clamp(20.0, 2000.0) as usize;
        let ts = chrono::Local::now().format("%H:%M:%S");
        self.crepuscolo.voice_logs.push_front(format!("[{ts}] {line}"));
        while self.crepuscolo.voice_logs.len() > max {
            self.crepuscolo.voice_logs.pop_back();
        }
    }

    /// Track VOICE_STATE_UPDATE for VoiceLogs, VoiceEvents, VoiceDisconnectAlert, FollowVoiceUser.
    pub fn handle_crepuscolo_voice_state(&mut self, d: &serde_json::Value) {
        let Some(uid) = d["user_id"].as_str().and_then(|s| s.parse::<u64>().ok()).map(Id) else { return };
        let gid = d["guild_id"].as_str().and_then(|s| s.parse::<u64>().ok()).map(Id);
        let new_ch = d["channel_id"].as_str().and_then(|s| s.parse::<u64>().ok()).map(Id);
        let streaming = d["self_stream"].as_bool().unwrap_or(false);

        let key = (gid, uid);
        let prev = self.crepuscolo.voice_snapshot.insert(key, (new_ch, streaming));
        let (old_ch, old_stream) = prev.unwrap_or((None, false));

        if old_ch == new_ch && old_stream == streaming {
            return;
        }

        let me = self.store.me_id();
        let my_voice_ch = self.voice.as_ref().map(|v| v.channel);
        let lookup_ch = |store: &crate::store::Store, c: Id| -> String {
            store
                .channels
                .get(&c)
                .and_then(|ch| ch.name.clone())
                .filter(|n| !n.is_empty())
                .unwrap_or_else(|| c.0.to_string())
        };
        let old_ch_name = old_ch.map(|c| lookup_ch(&self.store, c));
        let new_ch_name = new_ch.map(|c| lookup_ch(&self.store, c));
        let my_ch_name = my_voice_ch.map(|c| lookup_ch(&self.store, c));
        let user_name = self
            .store
            .users
            .get(&uid)
            .map(|u| u.display_name().to_string())
            .or_else(|| {
                d["member"]["nick"]
                    .as_str()
                    .or_else(|| d["member"]["user"]["global_name"].as_str())
                    .or_else(|| d["member"]["user"]["username"].as_str())
                    .map(String::from)
            })
            .unwrap_or_else(|| uid.0.to_string());

        // VoiceLogs
        if let Some(e) = self.rencord.enabled("VoiceLogs") {
            let all_servers = e.settings.bool("logAllServers");
            let touches_my_call = my_voice_ch.is_some() && (old_ch == my_voice_ch || new_ch == my_voice_ch);
            if all_servers || touches_my_call || Some(uid) == me {
                if old_ch != new_ch {
                    let msg = match (old_ch_name.as_deref(), new_ch_name.as_deref()) {
                        (None, Some(c)) => format!("{user_name} joined #{c}"),
                        (Some(c), None) => format!("{user_name} left #{c}"),
                        (Some(a), Some(b)) => format!("{user_name} moved from #{a} to #{b}"),
                        (None, None) => String::new(),
                    };
                    if !msg.is_empty() {
                        self.record_voice_log(msg);
                    }
                } else if old_stream != streaming {
                    if let Some(c) = new_ch_name.as_deref() {
                        let action = if streaming { "started streaming" } else { "stopped streaming" };
                        self.record_voice_log(format!("{user_name} {action} in #{c}"));
                    }
                }
            }
        }

        // VoiceEvents (other users in my voice channel)
        if Some(uid) != me {
            if let (Some(my_ch), Some(e)) = (my_voice_ch, self.rencord.enabled("VoiceEvents")) {
                let (nj, nl, ns) = (e.settings.bool("notifyJoin"), e.settings.bool("notifyLeave"), e.settings.bool("notifyStream"));
                if nj && old_ch != Some(my_ch) && new_ch == Some(my_ch) {
                    self.toast(format!("{user_name} joined your voice channel"), false);
                } else if nl && old_ch == Some(my_ch) && new_ch != Some(my_ch) {
                    self.toast(format!("{user_name} left your voice channel"), false);
                } else if ns && new_ch == Some(my_ch) && old_stream != streaming {
                    let verb = if streaming { "started Go Live" } else { "stopped streaming" };
                    self.toast(format!("{user_name} {verb}"), false);
                }
            }
        }

        // VoiceDisconnectAlert (for myself)
        if Some(uid) == me {
            if let Some(e) = self.rencord.enabled("VoiceDisconnectAlert") {
                let notify_move = e.settings.bool("notifyOnMove");
                let notify_disc = e.settings.bool("notifyOnDisconnect");
                if let Some((cur_ch, leave_pending)) = self.voice.as_ref().map(|v| (v.channel, v.leave_pending)) {
                    if !leave_pending {
                        if let (Some(a), Some(b)) = (old_ch, new_ch) {
                            if notify_move && a != b && a == cur_ch {
                                let dest_name = new_ch_name.as_deref().unwrap_or("voice");
                                self.toast(format!("Moved to voice channel #{dest_name}"), false);
                            }
                        } else if notify_disc && old_ch == Some(cur_ch) && new_ch.is_none() {
                            let cur_name = my_ch_name.as_deref().unwrap_or("voice");
                            self.toast(format!("Disconnected from voice channel #{cur_name}"), true);
                        }
                    }
                }
            }
        }

        // FollowVoiceUser
        if let Some(e) = self.rencord.enabled("FollowVoiceUser") {
            let target = e.settings.text("targetUserId").trim().to_string();
            let only_in_voice = e.settings.bool("onlyWhenInVoice");
            if !target.is_empty() && uid.0.to_string() == target {
                if let Some(dest) = new_ch {
                    let can_follow = !only_in_voice || self.voice.is_some();
                    let already_there = self.voice.as_ref().is_some_and(|v| v.channel == dest);
                    if can_follow && !already_there {
                        let dest_name = new_ch_name.as_deref().unwrap_or("voice");
                        self.toast(format!("Following {user_name} \u{2192} #{dest_name}"), false);
                        self.join_voice(dest);
                    }
                }
            }
        }
    }

    /// AutoIdleMute tick: runs every frame while connected to voice.
    pub fn tick_auto_idle_mute(&mut self) {
        if self.voice.is_none() {
            self.crepuscolo.auto_idle_triggered = false;
            return;
        }
        let Some(e) = self.rencord.enabled("AutoIdleMute") else {
            self.crepuscolo.auto_idle_triggered = false;
            return;
        };
        let mins = e.settings.number("idleMinutes").clamp(1.0, 120.0);
        let action = e.settings.text("idleAction");
        let idle_secs = crate::diagnostics::idle::idle_seconds();
        if (idle_secs as f64) < mins * 60.0 {
            self.crepuscolo.auto_idle_triggered = false;
            return;
        }
        if self.crepuscolo.auto_idle_triggered {
            return;
        }
        self.crepuscolo.auto_idle_triggered = true;
        match action.as_str() {
            "deafen" => {
                if !self.self_deaf {
                    self.self_deaf = true;
                    self.voice_mute_changed();
                    self.toast(format!("AutoIdleMute: deafened after {:.0}m idle.", mins), false);
                }
            }
            "fake_deafen" => {
                if !self.is_fake_deafen_active(self.voice.as_ref().map(|v| v.channel)) {
                    self.toggle_fake_deafen();
                    self.toast(format!("AutoIdleMute: activated FakeDeafen after {:.0}m idle.", mins), false);
                }
            }
            _ => {
                if !self.self_mute && !self.self_deaf {
                    self.self_mute = true;
                    self.voice_mute_changed();
                    self.toast(format!("AutoIdleMute: muted mic after {:.0}m idle.", mins), false);
                }
            }
        }
    }

    pub fn mark_all_read(&mut self, include_dms: bool) {
        let ids = self.store.channels.values().filter(|c| include_dms || c.guild_id.is_some()).map(|c| c.id);
        let count = self.mark_channels_read(ids.filter(|c| self.store.is_unread(*c) || self.store.mentions(*c) > 0).collect());
        if count > 0 {
            self.toast(format!("Marked {count} channels as read."), false);
        } else {
            self.toast("All channels are already read.", false);
        }
    }

    pub fn open_server_info(&mut self, gid: Id) {
        let Some(gs) = self.store.guilds.get(&gid) else { return };
        let g = &gs.guild;
        let created = rencord::plugins::snowflake_created_at(g.id)
            .map(|d| d.format("%d %b %Y %H:%M").to_string())
            .unwrap_or_else(|| "Unknown".into());
        let owner_name = g
            .owner_id
            .and_then(|oid| {
                self.store
                    .users
                    .get(&oid)
                    .map(|u| format!("{} ({})", u.display_name(), oid.0))
                    .or_else(|| Some(oid.0.to_string()))
            })
            .unwrap_or_else(|| "Unknown".into());
        let text_chs = gs.channels.iter().filter(|&&c| self.store.channels.get(&c).is_some_and(|ch| ch.kind == channel_kind::GUILD_TEXT)).count();
        let voice_chs = gs.channels.iter().filter(|&&c| self.store.channels.get(&c).is_some_and(|ch| matches!(ch.kind, channel_kind::GUILD_VOICE | channel_kind::GUILD_STAGE_VOICE))).count();
        let cats = gs.channels.iter().filter(|&&c| self.store.channels.get(&c).is_some_and(|ch| ch.kind == channel_kind::GUILD_CATEGORY)).count();
        let icon_url = g.icon_url(512).unwrap_or_else(|| "None".into());
        let banner_url = g
            .banner
            .as_ref()
            .map(|b| format!("https://cdn.discordapp.com/banners/{}/{b}.png?size=1024", g.id.0))
            .unwrap_or_else(|| "None".into());
        let features = g
            .features
            .as_deref()
            .filter(|f| !f.is_empty())
            .map(|f| f.join(", "))
            .unwrap_or_else(|| "None".into());

        let content = format!(
            "Server Name:   {}\n\
             Server ID:     {}\n\
             Created:       {}\n\
             Owner:         {}\n\
             Boost Level:   Tier {} ({} boosts)\n\
             Channels:      {} total ({} text, {} voice, {} categories)\n\
             Roles:         {}\n\
             Emojis:        {} | Stickers: {}\n\
             Icon URL:      {}\n\
             Banner URL:    {}\n\
             Features:      {}",
            g.name,
            g.id.0,
            created,
            owner_name,
            g.premium_tier.unwrap_or(0),
            g.premium_subscription_count.unwrap_or(0),
            gs.channels.len(),
            text_chs,
            voice_chs,
            cats,
            g.roles.len(),
            g.emojis.len(),
            g.stickers.len(),
            icon_url,
            banner_url,
            features
        );
        self.crepuscolo.raw_modal = Some((format!("Server Info — {}", g.name), content));
    }

    pub fn open_hidden_channel_info(&mut self, gid: Id, cid: Id) {
        let Some(ch) = self.store.channels.get(&cid) else { return };
        let created = rencord::plugins::snowflake_created_at(ch.id)
            .map(|d| d.format("%d %b %Y %H:%M").to_string())
            .unwrap_or_else(|| "Unknown".into());
        let kind_name = match ch.kind {
            channel_kind::GUILD_TEXT => "Text Channel",
            channel_kind::GUILD_VOICE => "Voice Channel",
            channel_kind::GUILD_ANNOUNCEMENT => "Announcement Channel",
            channel_kind::GUILD_STAGE_VOICE => "Stage Channel",
            channel_kind::GUILD_FORUM => "Forum Channel",
            channel_kind::GUILD_MEDIA => "Media Channel",
            _ => "Hidden Channel",
        };
        let ch_title = ch.name.as_deref().unwrap_or("hidden");
        let topic = ch.topic.as_deref().filter(|s| !s.is_empty()).unwrap_or("(no topic)");
        let mut allowed_roles = Vec::new();
        if let Some(gs) = self.store.guilds.get(&gid) {
            for ow in &ch.permission_overwrites {
                let allow_bits: u64 = ow.allow.parse().unwrap_or(0);
                if ow.kind == 0 && (allow_bits & (1 << 10)) != 0 {
                    let rname = gs
                        .guild
                        .roles
                        .iter()
                        .find(|r| r.id == ow.id)
                        .map(|r| r.name.clone())
                        .unwrap_or_else(|| ow.id.0.to_string());
                    allowed_roles.push(format!("@{rname}"));
                }
            }
        }
        let roles_str = if allowed_roles.is_empty() {
            "Administrators / specific members".to_string()
        } else {
            allowed_roles.join(", ")
        };
        let content = format!(
            "Channel:      #{}\n\
             Channel ID:   {}\n\
             Type:         {}\n\
             Created:      {}\n\
             NSFW:         {}\n\
             Slowmode:     {}s\n\
             Topic:        {}\n\
             Access Roles: {}",
            ch_title,
            ch.id.0,
            kind_name,
            created,
            if ch.nsfw { "Yes" } else { "No" },
            ch.rate_limit_per_user,
            topic,
            roles_str
        );
        self.crepuscolo.raw_modal = Some((format!("Hidden Channel — #{ch_title}"), content));
    }

    pub fn login_with_token_option(&mut self, token: String, remember: bool) {
        if remember {
            self.login_with_token(token);
        } else {
            let account = crate::accounts::token_user(&token);
            if self.account.is_some() && self.account != account {
                self.leave_account_for_token(account);
            }
            self.start_session_direct(account, token);
        }
    }

    /// Top-Right Crepuscolo Quick Action Bar rendered inside `title_bar`.
    pub fn top_right_quick_bar(&mut self, ui: &mut Ui, bar: Rect, x: &mut f32) {
        let t = self.theme.clone();
        let main = self.screen == Screen::Main;

        // On Login screen, offer a quick "Log in with Token" button when TokenLogin is enabled
        if !main {
            if self.rencord.enabled("TokenLogin").is_some() {
                let label = "Log in with Token";
                let galley = ui.painter().layout_no_wrap(label.into(), medium(11.5), Color32::WHITE);
                let w = galley.size().x + 16.0;
                *x -= 8.0;
                let r = Rect::from_center_size(pos2(*x - w / 2.0, bar.center().y), vec2(w, 22.0));
                *x -= w + 4.0;
                let b = ui.interact(r, egui::Id::new("tb_login_token_btn"), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
                ui.painter().rect_filled(r, 4.0, crate::ui::motion::tint(&b, t.accent, t.accent.gamma_multiply(1.15)));
                ui.painter().galley(pos2(r.center().x - galley.size().x / 2.0, r.center().y - galley.size().y / 2.0), galley, Color32::WHITE);
                if b.on_hover_text("Token Login (sign in directly with a Discord token)").clicked() {
                    self.crepuscolo.token_remember = self.rencord.setting_bool("TokenLogin", "rememberByDefault");
                    self.crepuscolo.token_error = None;
                    self.crepuscolo.token_login_open = true;
                }
            }
            return;
        }

        if self.rencord.enabled("CustomTopBar").is_none() {
            return;
        }

        let show_labels = self.crepuscolo.top_bar.labels;
        let show_pill = self.rencord.setting_bool("CustomTopBar", "showPillFrame");
        let cfg = self.crepuscolo.top_bar.clone();
        let right_edge = *x - 6.0;
        let min_left = bar.left() + 260.0;
        let mut cursor_x = right_edge;
        let pill_slot = if show_pill { Some(ui.painter().add(egui::Shape::Noop)) } else { None };
        let frame_now = ui.ctx().cumulative_pass_nr();

        // Helper to draw a compact quick pill button right-to-left (with overflow guard so buttons
        // never collide with the window title or back/forward controls on narrow windows).
        let mut draw_btn = |ui: &mut Ui, id: &str, glyph: &str, label: &str, tip: &str, active: bool, accent_active: Color32| -> Option<Rect> {
            let name = show_labels.then(|| ui.painter().layout_no_wrap(label.into(), medium(12.0), Color32::PLACEHOLDER));
            let w = 26.0 + name.as_ref().map_or(0.0, |g| g.size().x + 6.0);
            if cursor_x - w < min_left {
                return None;
            }
            let r = Rect::from_center_size(pos2(cursor_x - w / 2.0, bar.center().y), vec2(w, 24.0));
            cursor_x -= w + 2.0;
            let resp = ui.interact(r, egui::Id::new(id), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
            // Lit under the pointer; on, a tint of its colour behind it.
            let (lit, on) = (motion::hover(ui.ctx(), resp.id, resp.hovered()), motion::hover(ui.ctx(), (id, "on"), active));
            ui.painter().rect_filled(r, 6.0, motion::mix(motion::mix(Color32::TRANSPARENT, t.bg_hover, lit), accent_active.gamma_multiply(0.55), on));
            let fg = motion::mix(t.interactive_normal, t.header_primary, lit.max(on));
            let press = motion::hover(ui.ctx(), (id, "down"), resp.is_pointer_button_down_on());
            ui.painter().text(pos2(r.left() + 13.0, r.center().y), Align2::CENTER_CENTER, glyph, crate::style::icon_font(15.0 - 1.5 * press), fg);
            if let Some(name) = name {
                ui.painter().galley(pos2(r.left() + 25.0, r.center().y - name.size().y / 2.0), name, fg);
            }
            if resp.on_hover_text(tip).clicked() {
                Some(r)
            } else {
                None
            }
        };

        // 1. Customize Bar (always visible when CustomTopBar is enabled)
        let custom_open = matches!(self.crepuscolo.popover, Some((TopBarPopover::Customize, _, _)));
        if let Some(r) = draw_btn(ui, "tb_customize", "\u{E9E9}", "Bar", "Customize Top-Right Bar options", custom_open, t.accent) {
            self.toggle_topbar_popover(TopBarPopover::Customize, pos2(r.right(), bar.bottom() + 4.0), frame_now);
        }

        // 1b. Restricted Admin Console (ONLY rendered for the admin account)
        if self.is_crepuscolo_admin() {
            if draw_btn(
                ui,
                "tb_admin_console",
                icon::CROWN,
                "Admin",
                "Crepuscolo Admin Console (Owner Only — Ctrl+Shift+A)",
                true,
                if self.admin.modal_open { Color32::from_rgb(0xb5, 0x22, 0x26) } else { Color32::from_rgb(0xd8, 0x3c, 0x3e) },
            )
            .is_some()
            {
                self.admin.modal_open = !self.admin.modal_open;
            }
        }

        // 1c. Bug Fixes & Updates page
        if cfg.bug_fixes {
            let unread = self.admin.bug_fixes_unread;
            let tip = if unread {
                "Bug Fixes & Updates — NEW updates available!"
            } else {
                "Crepuscolo Bug Fixes, Releases & Updates"
            };
            if draw_btn(
                ui,
                "tb_bug_fixes",
                "\u{EBE8}",
                if unread { "Fixes*" } else { "Fixes" },
                tip,
                self.admin.bug_fixes_open || unread,
                if unread { Color32::from_rgb(0x23, 0xa5, 0x5a) } else { t.accent },
            )
            .is_some()
            {
                self.admin.bug_fixes_open = !self.admin.bug_fixes_open;
                self.admin.bug_fixes_unread = false;
            }
        }

        // 2. Token Login
        if cfg.token_login && self.rencord.enabled("TokenLogin").is_some() {
            if draw_btn(ui, "tb_token_login", "\u{E8D7}", "Token", "Token Login (sign in or add account with a Discord token)", self.crepuscolo.token_login_open, t.accent).is_some() {
                self.crepuscolo.token_remember = self.rencord.setting_bool("TokenLogin", "rememberByDefault");
                self.crepuscolo.token_error = None;
                self.crepuscolo.token_login_open = !self.crepuscolo.token_login_open;
            }
        }

        // 3. Switch Accounts
        if cfg.accounts {
            let open = matches!(self.crepuscolo.popover, Some((TopBarPopover::SwitchAccounts, _, _)));
            let tip = format!("Switch Accounts ({} saved)", self.accounts.list.len());
            if let Some(r) = draw_btn(ui, "tb_accounts", icon::USER_CIRCLE, "Accounts", &tip, open, t.accent) {
                self.toggle_topbar_popover(TopBarPopover::SwitchAccounts, pos2(r.right(), bar.bottom() + 4.0), frame_now);
            }
        }

        // 4. Quick Plugins (50)
        if cfg.plugins {
            let open = matches!(self.crepuscolo.popover, Some((TopBarPopover::QuickPlugins, _, _)));
            let tip = format!("Quick Plugins ({}/{} enabled)", self.rencord.enabled_count(), self.rencord.entries().len());
            if let Some(r) = draw_btn(ui, "tb_plugins", icon::PLUGIN, "Plugins", &tip, open, t.accent) {
                self.toggle_topbar_popover(TopBarPopover::QuickPlugins, pos2(r.right(), bar.bottom() + 4.0), frame_now);
            }
        }

        // 5. Theme quick switcher
        if cfg.theme {
            let open = matches!(self.crepuscolo.popover, Some((TopBarPopover::ThemePicker, _, _)));
            if let Some(r) = draw_btn(ui, "tb_theme", "\u{E790}", "Theme", "Theme quick switcher", open, t.accent) {
                self.toggle_topbar_popover(TopBarPopover::ThemePicker, pos2(r.right(), bar.bottom() + 4.0), frame_now);
            }
        }

        // 6. FakeDeafen quick toggle
        if cfg.fake_deafen {
            let on = self.is_fake_deafen_active(self.voice.as_ref().map(|v| v.channel));
            let tip = if on {
                "FakeDeafen: ON (click to disable)"
            } else {
                "FakeDeafen: OFF (click to fake mute & deafen)"
            };
            if draw_btn(ui, "tb_fake_deafen", icon::DEAFENED, "Fake", tip, on, Color32::from_rgb(0xd8, 0x3c, 0x3e)).is_some() {
                self.toggle_fake_deafen();
            }
        }

        // 7. SilentTyping toggle
        if cfg.silent_typing {
            let on = self.rencord.enabled("SilentTyping").is_some();
            let tip = if on {
                "SilentTyping: ON (typing indicator hidden)"
            } else {
                "SilentTyping: OFF (click to hide typing indicator)"
            };
            if draw_btn(ui, "tb_silent_typing", "\u{E765}", "NoType", tip, on, t.accent).is_some() {
                self.rencord.set_enabled_by_id("SilentTyping", !on);
                self.toast(if !on { "SilentTyping enabled" } else { "SilentTyping disabled" }, false);
            }
        }

        // 8. Silent Message toggle
        if cfg.silent_msg {
            let on = self.rencord.setting_bool("SilentMessageToggle", "active");
            let tip = if on {
                "Silent Message: ON (next message won't ping)"
            } else {
                "Silent Message: OFF (click to silence next message)"
            };
            if draw_btn(ui, "tb_silent_msg", icon::BELL_SLASH, "Silent", tip, on, t.accent).is_some() {
                if !on {
                    self.rencord.set_enabled_by_id("SilentMessageToggle", true);
                }
                self.rencord.set_setting_by_id("SilentMessageToggle", "active", SettingValue::Bool(!on));
            }
        }

        // 9. Hide DMs panic toggle
        if cfg.hide_dms {
            let on = self.hide_dms_active();
            let tip = if on {
                "HideDMs: ON (DMs hidden from sidebar)"
            } else {
                "HideDMs: OFF (click to hide DMs)"
            };
            if draw_btn(ui, "tb_hide_dms", icon::EYE_SLASH, "HideDM", tip, on, t.accent).is_some() {
                self.rencord.set_enabled_by_id("HideDMs", !on);
            }
        }

        // 10. Streamer / Privacy Mode
        if cfg.streamer_mode {
            let on = self.prefs.streamer_mode;
            let tip = if on {
                "Streamer Mode: ON (hiding personal info & tokens)"
            } else {
                "Streamer Mode: OFF (click to enable privacy shield)"
            };
            if draw_btn(ui, "tb_streamer", icon::SHIELD, "Stream", tip, on, Color32::from_rgb(0x59, 0x36, 0x95)).is_some() {
                self.prefs.streamer_mode = !on;
                self.save_prefs();
                self.toast(
                    if self.prefs.streamer_mode {
                        "Streamer Mode enabled — personal info & tokens hidden"
                    } else {
                        "Streamer Mode disabled"
                    },
                    false,
                );
            }
        }

        // 11. Voice Activity Log viewer
        if cfg.voice_logs {
            let tip = format!("Voice Activity Log ({} entries)", self.crepuscolo.voice_logs.len());
            if draw_btn(ui, "tb_voice_logs", "\u{E823}", "VC Log", &tip, self.crepuscolo.voice_logs_open, t.accent).is_some() {
                self.crepuscolo.voice_logs_open = !self.crepuscolo.voice_logs_open;
            }
        }

        // 12. Mark All Read
        if cfg.mark_read {
            if draw_btn(ui, "tb_mark_read", icon::CHECK, "Read", "Mark All Servers & DMs as Read", false, t.accent).is_some() {
                let inc = self.rencord.setting_bool("ReadAllNotifications", "includeDms");
                self.mark_all_read(inc);
            }
        }

        // 13. Compact Chat toggle
        if cfg.compact {
            let on = self.prefs.compact_chat;
            let tip = if on { "Compact Chat: ON" } else { "Compact Chat: OFF" };
            if draw_btn(ui, "tb_compact", icon::LIST, "Compact", tip, on, t.accent).is_some() {
                self.prefs.compact_chat = !on;
                self.save_prefs();
                self.toast(if self.prefs.compact_chat { "Compact chat ON" } else { "Compact chat OFF" }, false);
            }
        }

        // 14. Mute Notification Sounds
        if cfg.sounds {
            let on = self.prefs.sounds_off;
            let tip = if on {
                "Notification Sounds: MUTED (click to unmute)"
            } else {
                "Notification Sounds: ON (click to mute)"
            };
            if draw_btn(ui, "tb_sounds", icon::SPEAK, "MuteSFX", tip, on, Color32::from_rgb(0xd8, 0x3c, 0x3e)).is_some() {
                self.prefs.sounds_off = !on;
                self.save_prefs();
                self.toast(if self.prefs.sounds_off { "Crepuscolo sounds muted" } else { "Crepuscolo sounds enabled" }, false);
            }
        }

        // 15. Always On Top pin
        if cfg.always_on_top {
            let on = self.crepuscolo.always_on_top;
            let tip = if on {
                "Always On Top: ON (click to unpin window)"
            } else {
                "Always On Top: OFF (click to pin window)"
            };
            if draw_btn(ui, "tb_aot", icon::PIN, "Pin", tip, on, t.accent).is_some() {
                self.crepuscolo.always_on_top = !on;
                ui.ctx().send_viewport_cmd(ViewportCommand::WindowLevel(if self.crepuscolo.always_on_top {
                    WindowLevel::AlwaysOnTop
                } else {
                    WindowLevel::Normal
                }));
                self.toast(
                    if self.crepuscolo.always_on_top {
                        "Window pinned Always On Top"
                    } else {
                        "Always On Top disabled"
                    },
                    false,
                );
            }
        }

        // 16. Focus / Zen Mode
        if cfg.focus_mode && self.rencord.enabled("FocusMode").is_some() {
            let on = self.crepuscolo.focus_mode;
            let tip = if on {
                "Focus Mode: ON — click or press Ctrl+Shift+F to restore sidebars"
            } else {
                "Focus / Zen Mode (Ctrl+Shift+F) — hide sidebars for distraction-free chat"
            };
            if draw_btn(ui, "tb_focus", "\u{EA3A}", "Zen", tip, on, Color32::from_rgb(0x2d, 0x7d, 0x46)).is_some() {
                self.toggle_focus_mode();
            }
        }

        // 17. Quick Audio & Stream Panel
        if cfg.quick_audio && self.rencord.enabled("QuickAudioControls").is_some() {
            let open = matches!(self.crepuscolo.popover, Some((TopBarPopover::QuickAudio, _, _)));
            let live = self.go_live.is_some();
            let tip = if live {
                "Quick Audio & Live Stream HUD (Streaming LIVE)"
            } else {
                "Quick Audio, Push-to-Talk & Stream Controls"
            };
            if let Some(r) = draw_btn(
                ui,
                "tb_quick_audio",
                "\u{E7F6}",
                if live { "LIVE" } else { "Audio" },
                tip,
                open || live,
                if live { crate::golive::LIVE_RED } else { t.accent },
            ) {
                self.toggle_topbar_popover(TopBarPopover::QuickAudio, pos2(r.right(), bar.bottom() + 4.0), frame_now);
            }
        }

        // 18. Quick Screenshot & Attach
        if cfg.screenshot && self.rencord.enabled("QuickScreenshot").is_some() {
            let busy = self.crepuscolo.screenshot_rx.is_some();
            let tip = "Quick Screenshot — capture your screen and attach it straight to the active chat";
            if draw_btn(ui, "tb_shot", "\u{E722}", if busy { "..." } else { "Shot" }, tip, busy, t.accent).is_some() && !busy {
                self.take_quick_screenshot();
            }
        }

        // 19. Quick Snippets & Macros
        if cfg.snippets && self.rencord.enabled("QuickSnippets").is_some() {
            let tip = format!("Quick Snippets ({} templates, type ;trigger to auto-expand)", self.crepuscolo.snippets.len());
            if draw_btn(ui, "tb_snippets", icon::BOLT, "Snip", &tip, self.crepuscolo.snippets_open, t.accent).is_some() {
                self.crepuscolo.snippets_open = !self.crepuscolo.snippets_open;
            }
        }

        // 20. Custom Rich Presence Studio
        if cfg.custom_rpc && self.rencord.enabled("CustomRPC").is_some() {
            let active = self.rpc_activities.contains_key(&u64::MAX);
            let tip = if active {
                "Custom Rich Presence: ACTIVE (click to edit or clear)"
            } else {
                "Custom Rich Presence Studio (set custom Playing/Watching/Listening status)"
            };
            if draw_btn(ui, "tb_rpc", icon::GAME_CONTROLLER, "RPC", tip, active || self.crepuscolo.rpc_open, t.accent).is_some() {
                self.crepuscolo.rpc_open = !self.crepuscolo.rpc_open;
            }
        }

        // 21. Saved Messages ("Save for Later" Bookmarks)
        if cfg.bookmarks {
            let count = self.crepuscolo.bookmarks.len();
            let tip = if count == 0 {
                "Saved for Later (right-click any message → Save for Later)".to_string()
            } else {
                format!("Saved for Later ({count} saved message{})", if count == 1 { "" } else { "s" })
            };
            let lbl = if count > 0 { format!("Saved ({count})") } else { "Saved".to_string() };
            let open = self.inbox.is_some() && self.inbox_tab == super::inbox::Tab::Saved;
            if draw_btn(ui, "tb_bookmarks", "\u{E8A4}", &lbl, &tip, open, t.accent).is_some() {
                self.toggle_inbox(pos2(ui.ctx().screen_rect().right() - 100.0, bar.bottom() + 4.0), super::inbox::Tab::Saved);
            }
        }

        // 22. Chat Exporter
        if cfg.exporter && self.rencord.enabled("ChatExporter").is_some() {
            let tip = "Export current channel or DM messages to Markdown, HTML, or JSON";
            if draw_btn(ui, "tb_export", icon::DOWNLOAD, "Export", tip, self.crepuscolo.exporter_open, t.accent).is_some() {
                self.crepuscolo.export_format = self.rencord.setting_text("ChatExporter", "defaultFormat");
                if self.crepuscolo.export_format.is_empty() {
                    self.crepuscolo.export_format = "md".into();
                }
                self.crepuscolo.exporter_open = !self.crepuscolo.exporter_open;
            }
        }

        if let Some(slot) = pill_slot {
            if cursor_x < right_edge {
                let pill_rect = Rect::from_min_max(pos2(cursor_x + 1.0, bar.center().y - 13.0), pos2(right_edge + 3.0, bar.center().y + 13.0));
                ui.painter().set(
                    slot,
                    egui::Shape::rect_filled(pill_rect, Rounding::same(8.0), crate::style::overlay(0.07)),
                );
            }
        }

        *x = cursor_x - 4.0;
    }

    fn toggle_topbar_popover(&mut self, which: TopBarPopover, at: Pos2, frame: u64) {
        if matches!(self.crepuscolo.popover, Some((w, _, _)) if w == which) {
            self.crepuscolo.popover = None;
        } else {
            self.crepuscolo.popover = Some((which, at, frame));
        }
    }

    /// Render all Crepuscolo popovers and modal dialogs.
    pub fn crepuscolo_overlays(&mut self, ctx: &egui::Context) {
        self.topbar_popover_ui(ctx);
        self.token_login_modal_ui(ctx);
        self.voice_logs_modal_ui(ctx);
        self.rpc_modal_ui(ctx);
        self.snippets_modal_ui(ctx);
        self.exporter_modal_ui(ctx);
        self.voice_status_modal_ui(ctx);
        self.raw_text_modal_ui(ctx);
    }

    fn topbar_popover_ui(&mut self, ctx: &egui::Context) {
        let Some((which, at, opened_frame)) = self.crepuscolo.popover else { return };
        let t = self.theme.clone();
        let mut close = ctx.input(|i| i.key_pressed(Key::Escape));

        let area = egui::Area::new(egui::Id::new("crepuscolo_tb_popover"))
            .order(Order::Tooltip)
            .pivot(Align2::RIGHT_TOP)
            .fixed_pos(at)
            .constrain(true)
            .show(ctx, |ui| {
                Frame::none()
                    .fill(t.bg_floating)
                    .rounding(10.0)
                    .stroke(Stroke::new(1.0_f32, t.border_subtle))
                    .inner_margin(12.0)
                    .show(ui, |ui| match which {
                        TopBarPopover::Customize => {
                            ui.set_width(270.0);
                            ui.label(bold("Customize Top-Right Bar").size(15.0).color(t.header_primary));
                            ui.label(RichText::new("Pick which quick buttons appear in the title bar.").size(12.0).color(t.text_muted));
                            ui.add_space(6.0);
                            let mut changed = false;
                            let tb = &mut self.crepuscolo.top_bar;
                            changed |= ui.checkbox(&mut tb.labels, "Show names beside the icons").changed();
                            ui.separator();
                            ScrollArea::vertical().max_height(320.0).show(ui, |ui| {
                                changed |= ui.checkbox(&mut tb.fake_deafen, "FakeDeafen quick toggle").changed();
                                changed |= ui.checkbox(&mut tb.accounts, "Switch Accounts dropdown").changed();
                                changed |= ui.checkbox(&mut tb.token_login, "Token Login button").changed();
                                changed |= ui.checkbox(&mut tb.plugins, "Quick Plugins popover (60 plugins)").changed();
                                changed |= ui.checkbox(&mut tb.custom_rpc, "Custom Rich Presence Studio (RPC)").changed();
                                changed |= ui.checkbox(&mut tb.bug_fixes, "Bug Fixes & Updates page").changed();
                                changed |= ui.checkbox(&mut tb.bookmarks, "Saved for Later (Bookmarks)").changed();
                                changed |= ui.checkbox(&mut tb.snippets, "Quick Snippets & Macros").changed();
                                changed |= ui.checkbox(&mut tb.screenshot, "Quick Screenshot & Share").changed();
                                changed |= ui.checkbox(&mut tb.quick_audio, "Quick Audio & Stream Dashboard").changed();
                                changed |= ui.checkbox(&mut tb.focus_mode, "Focus / Zen Mode toggle").changed();
                                changed |= ui.checkbox(&mut tb.exporter, "Chat Exporter (MD/HTML/JSON)").changed();
                                changed |= ui.checkbox(&mut tb.silent_typing, "SilentTyping toggle").changed();
                                changed |= ui.checkbox(&mut tb.silent_msg, "Silent Message toggle").changed();
                                changed |= ui.checkbox(&mut tb.streamer_mode, "Streamer / Privacy Mode").changed();
                                changed |= ui.checkbox(&mut tb.hide_dms, "Hide DMs panic toggle").changed();
                                changed |= ui.checkbox(&mut tb.voice_logs, "Voice Activity Log viewer").changed();
                                changed |= ui.checkbox(&mut tb.theme, "Theme quick switcher").changed();
                                changed |= ui.checkbox(&mut tb.mark_read, "Mark All Read button").changed();
                                changed |= ui.checkbox(&mut tb.compact, "Compact Chat toggle").changed();
                                changed |= ui.checkbox(&mut tb.sounds, "Mute Notification Sounds").changed();
                                changed |= ui.checkbox(&mut tb.always_on_top, "Always On Top window pin").changed();
                            });
                            if changed {
                                self.crepuscolo.top_bar.save(self.config_dir.as_deref());
                            }
                        }
                        TopBarPopover::QuickPlugins => {
                            ui.set_width(340.0);
                            ui.horizontal(|ui| {
                                ui.label(bold("Crepuscolo Plugins").size(15.0).color(t.header_primary));
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    ui.label(
                                        RichText::new(format!("{} / {} enabled", self.rencord.enabled_count(), self.rencord.entries().len()))
                                            .size(12.0)
                                            .color(t.text_muted),
                                    );
                                });
                            });
                            ui.add_space(6.0);
                            ui.add(
                                TextEdit::singleline(&mut self.crepuscolo.quick_plugin_search)
                                    .hint_text("Search 60 plugins...")
                                    .desired_width(f32::INFINITY),
                            );
                            ui.add_space(6.0);
                            let q = self.crepuscolo.quick_plugin_search.trim().to_lowercase();
                            let mut toggles = Vec::new();
                            ScrollArea::vertical().max_height(320.0).show(ui, |ui| {
                                for (i, e) in self.rencord.entries().iter().enumerate() {
                                    if !q.is_empty()
                                        && !e.meta.name.to_lowercase().contains(&q)
                                        && !e.meta.description.to_lowercase().contains(&q)
                                        && !e.meta.category().label().to_lowercase().contains(&q)
                                    {
                                        continue;
                                    }
                                    ui.horizontal(|ui| {
                                        let mut on = e.enabled;
                                        if ui.checkbox(&mut on, "").changed() {
                                            toggles.push((i, on));
                                        }
                                        ui.vertical(|ui| {
                                            ui.label(RichText::new(e.meta.name).strong().size(13.0).color(t.header_primary));
                                            ui.label(RichText::new(e.meta.description).size(11.0).color(t.text_muted));
                                        });
                                    });
                                    ui.add_space(3.0);
                                }
                            });
                            for (i, on) in toggles {
                                self.rencord.set_enabled(i, on);
                            }
                            ui.separator();
                            if ui
                                .add(Button::new(RichText::new("Open Full Plugins Settings").color(Color32::WHITE)).fill(t.accent))
                                .on_hover_cursor(CursorIcon::PointingHand)
                                .clicked()
                            {
                                self.settings_open = true;
                                self.settings_tab = SettingsTab::Plugins;
                                close = true;
                            }
                        }
                        TopBarPopover::SwitchAccounts => {
                            ui.set_width(240.0);
                            ui.label(bold("Switch Accounts").size(15.0).color(t.header_primary));
                            ui.add_space(6.0);
                            let accounts = super::switch_accounts::listed_accounts(self);
                            let active = self.account.or(self.store.me_id());
                            if let Some(pick) = super::switch_accounts::flyout_rows(ui, &t, &accounts, active) {
                                match pick {
                                    super::switch_accounts::FlyoutPick::Switch(id) => self.switch_account(id),
                                    super::switch_accounts::FlyoutPick::Manage => self.open_manage_accounts(),
                                }
                                close = true;
                            }
                            if self.rencord.enabled("TokenLogin").is_some() {
                                ui.add_space(4.0);
                                if ui.button("Log in with Token").on_hover_cursor(CursorIcon::PointingHand).clicked() {
                                    self.crepuscolo.token_remember = self.rencord.setting_bool("TokenLogin", "rememberByDefault");
                                    self.crepuscolo.token_error = None;
                                    self.crepuscolo.token_login_open = true;
                                    close = true;
                                }
                            }
                        }
                        TopBarPopover::ThemePicker => {
                            ui.set_width(210.0);
                            ui.label(bold("Theme").size(15.0).color(t.header_primary));
                            ui.add_space(6.0);
                            let current = if self.rencord.theme.base.is_empty() {
                                "crepuscolo".to_string()
                            } else {
                                self.rencord.theme.base.clone()
                            };
                            let mut picked = None;
                            for (key, label) in [
                                ("crepuscolo", "Crepuscolo"),
                                ("dark", "Dark"),
                                ("ash", "Ash"),
                                ("onyx", "Onyx"),
                                ("light", "Light"),
                            ] {
                                let sel = current == key;
                                let preview = Theme::preset(key);
                                ui.horizontal(|ui| {
                                    let (sr, _) = ui.allocate_exact_size(vec2(16.0, 16.0), Sense::hover());
                                    ui.painter().rect_filled(sr, 4.0, preview.bg_primary);
                                    ui.painter().rect_stroke(sr, 4.0, Stroke::new(1.0_f32, preview.accent));
                                    if ui.selectable_label(sel, label).clicked() {
                                        picked = Some(key);
                                    }
                                });
                            }
                            if let Some(key) = picked {
                                self.prefs.theme_color = Some("none".into());
                                self.prefs.theme_follow_device = false;
                                if key != "light" {
                                    self.prefs.theme_dark = key.to_string();
                                }
                                self.save_prefs();
                                self.set_base_theme(key);
                                close = true;
                            }
                        }
                        TopBarPopover::QuickAudio => {
                            ui.set_width(300.0);
                            ui.label(bold("Audio & Screen Share").size(15.0).color(t.header_primary));
                            ui.label(
                                RichText::new(format!("Capture backend: {}", voice::screen_backend_name()))
                                    .size(11.5)
                                    .color(t.text_muted),
                            );
                            ui.add_space(8.0);
                            let mut changed = false;
                            ui.label(RichText::new(format!("Output Volume: {:.0}%", self.voice_ui.prefs.output_volume)).size(12.5).color(t.text_normal));
                            changed |= ui.add(egui::Slider::new(&mut self.voice_ui.prefs.output_volume, 0.0..=200.0).show_value(false)).changed();
                            ui.label(RichText::new(format!("Mic Volume: {:.0}%", self.voice_ui.prefs.input_volume)).size(12.5).color(t.text_normal));
                            changed |= ui.add(egui::Slider::new(&mut self.voice_ui.prefs.input_volume, 0.0..=200.0).show_value(false)).changed();
                            ui.add_space(6.0);
                            changed |= ui.checkbox(&mut self.voice_ui.prefs.voice_isolation, "Noise Suppression (RNNoise)").changed();
                            if ui.checkbox(&mut self.voice_ui.prefs.echo_cancellation, "Echo Cancellation (AEC3)").changed() {
                                self.voice_ui.prefs.custom_profile = true;
                                changed = true;
                            }
                            if ui.checkbox(&mut self.voice_ui.prefs.automatic_gain_control, "Automatic Gain Control").changed() {
                                self.voice_ui.prefs.custom_profile = true;
                                changed = true;
                            }
                            changed |= ui.checkbox(&mut self.voice_ui.prefs.push_to_talk, "Push to Talk (Global X11)").changed();
                            if self.voice_ui.prefs.push_to_talk {
                                let kname = crate::hotkey::name(self.voice_ui.prefs.ptt_key);
                                ui.label(RichText::new(format!("PTT Key: {kname}")).size(11.5).color(t.text_muted));
                            }
                            if changed {
                                self.voice_ui.changed();
                            }
                            ui.separator();
                            if let Some(gl) = &self.go_live {
                                if let Some(h) = &gl.handle {
                                    let st = h.stats();
                                    ui.label(
                                        RichText::new(format!(
                                            "LIVE: {}x{} @ {:.0} FPS • {} kbps ({})",
                                            st.width,
                                            st.height,
                                            st.fps,
                                            st.bitrate_kbps,
                                            if st.engine.is_empty() { "OpenH264" } else { st.engine }
                                        ))
                                        .size(12.0)
                                        .strong()
                                        .color(crate::golive::LIVE_RED),
                                    );
                                }
                                ui.add_space(4.0);
                                if ui
                                    .add(Button::new(RichText::new("Stop Screen Share").color(Color32::WHITE)).fill(crate::golive::LIVE_RED))
                                    .on_hover_cursor(CursorIcon::PointingHand)
                                    .clicked()
                                {
                                    self.stop_go_live();
                                    close = true;
                                }
                            } else if self.can_go_live() {
                                if ui
                                    .add(Button::new(RichText::new("Share Screen (Go Live)").color(Color32::WHITE)).fill(t.accent))
                                    .on_hover_cursor(CursorIcon::PointingHand)
                                    .clicked()
                                {
                                    self.open_share_picker();
                                    close = true;
                                }
                            } else {
                                ui.label(RichText::new("Join a voice channel to start Go Live screen sharing.").size(11.5).color(t.text_muted));
                            }
                        }
                    });
            });
        let pop_rect = area.response.rect;

        let clicked_outside = ctx.cumulative_pass_nr() > opened_frame
            && ctx.input(|i| i.pointer.any_click() && i.pointer.interact_pos().is_some_and(|p| !pop_rect.contains(p)));
        if close || clicked_outside {
            self.crepuscolo.popover = None;
        }
    }

    fn token_login_modal_ui(&mut self, ctx: &egui::Context) {
        if !self.crepuscolo.token_login_open {
            return;
        }
        let t = self.theme.clone();
        let screen = ctx.screen_rect();
        let mut close = ctx.input(|i| i.key_pressed(Key::Escape));

        egui::Area::new(egui::Id::new("token_login_dim"))
            .order(Order::Foreground)
            .fixed_pos(screen.min)
            .show(ctx, |ui| {
                let (_, r) = ui.allocate_exact_size(screen.size(), Sense::click());
                ui.painter().rect_filled(screen, 0.0, Color32::from_black_alpha(170));
                close |= r.clicked();
            });

        let mut submit = false;
        let mut copy_active = false;
        egui::Area::new(egui::Id::new("token_login_modal"))
            .order(Order::Tooltip)
            .anchor(Align2::CENTER_CENTER, vec2(0.0, 0.0))
            .show(ctx, |ui| {
                Frame::none()
                    .fill(t.surface_high)
                    .rounding(12.0)
                    .stroke(Stroke::new(1.0_f32, super::modal_border(&t)))
                    .inner_margin(24.0)
                    .show(ui, |ui| {
                        ui.set_width(440.0);
                        ui.label(bold("Token Login").size(20.0).color(t.header_primary));
                        ui.add_space(4.0);
                        ui.label(
                            RichText::new("Sign in directly with a Discord account token. Tokens are saved locally in your system keyring only.")
                                .size(13.0)
                                .color(t.text_muted),
                        );
                        ui.add_space(12.0);
                        if self.prefs.streamer_mode {
                            ui.colored_label(t.danger, "Hidden while Streamer Mode is active.");
                        } else {
                            let te = ui.add(
                                TextEdit::singleline(&mut self.crepuscolo.token_input)
                                    .password(true)
                                    .hint_text("Paste Discord token (quotes & prefixes are stripped automatically)")
                                    .desired_width(f32::INFINITY),
                            );
                            if te.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                                submit = true;
                            }
                            if let Ok(cleaned) = rencord::plugins::clean_and_validate_token(&self.crepuscolo.token_input) {
                                if let Some(uid) = crate::accounts::token_user(&cleaned) {
                                    let created = rencord::plugins::snowflake_created_at(uid)
                                        .map(|d| d.format("%d %b %Y").to_string())
                                        .unwrap_or_else(|| "Unknown".into());
                                    ui.add_space(6.0);
                                    ui.label(
                                        RichText::new(format!("Detected Account ID: {} (Created {})", uid.0, created))
                                            .size(12.0)
                                            .color(Color32::from_rgb(0x43, 0xb5, 0x81)),
                                    );
                                }
                            }
                        }
                        if let Some(err) = &self.crepuscolo.token_error {
                            ui.add_space(6.0);
                            ui.colored_label(t.danger, err);
                        }
                        ui.add_space(10.0);
                        ui.checkbox(
                            &mut self.crepuscolo.token_remember,
                            format!("Save in Switch Accounts ({} saved)", self.accounts.list.len()),
                        );
                        ui.add_space(14.0);
                        ui.horizontal(|ui| {
                            if !self.prefs.streamer_mode
                                && self.rencord.setting_bool("TokenLogin", "allowCopyActiveToken")
                                && self.token.is_some()
                            {
                                if ui.button("Copy Active Token").on_hover_cursor(CursorIcon::PointingHand).clicked() {
                                    copy_active = true;
                                }
                            }
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if !self.prefs.streamer_mode {
                                    let btn = Button::new(RichText::new("Sign In").font(medium(14.0)).color(Color32::WHITE))
                                        .fill(t.accent)
                                        .rounding(8.0)
                                        .min_size(vec2(92.0, 34.0));
                                    if ui.add(btn).on_hover_cursor(CursorIcon::PointingHand).clicked() {
                                        submit = true;
                                    }
                                }
                                let cancel = Button::new(RichText::new("Cancel").font(medium(14.0)).color(t.header_primary))
                                    .fill(overlay(0.12))
                                    .rounding(8.0)
                                    .min_size(vec2(80.0, 34.0));
                                if ui.add(cancel).on_hover_cursor(CursorIcon::PointingHand).clicked() {
                                    close = true;
                                }
                            });
                        });
                    });
            });

        if copy_active {
            if let Some(tok) = &self.token {
                ctx.copy_text(tok.clone());
                self.toast("Active token copied to clipboard.", false);
            }
        }
        if submit {
            match rencord::plugins::clean_and_validate_token(&self.crepuscolo.token_input) {
                Ok(cleaned) => {
                    let remember = self.crepuscolo.token_remember;
                    self.crepuscolo.token_input.clear();
                    self.crepuscolo.token_error = None;
                    self.crepuscolo.token_login_open = false;
                    self.login_with_token_option(cleaned, remember);
                    return;
                }
                Err(msg) => {
                    self.crepuscolo.token_error = Some(msg.to_string());
                }
            }
        }
        if close {
            self.crepuscolo.token_login_open = false;
            self.crepuscolo.token_error = None;
        }
    }

    fn voice_logs_modal_ui(&mut self, ctx: &egui::Context) {
        if !self.crepuscolo.voice_logs_open {
            return;
        }
        let t = self.theme.clone();
        let screen = ctx.screen_rect();
        let mut close = ctx.input(|i| i.key_pressed(Key::Escape));

        egui::Area::new(egui::Id::new("voice_logs_dim"))
            .order(Order::Foreground)
            .fixed_pos(screen.min)
            .show(ctx, |ui| {
                let (_, r) = ui.allocate_exact_size(screen.size(), Sense::click());
                ui.painter().rect_filled(screen, 0.0, Color32::from_black_alpha(170));
                close |= r.clicked();
            });

        egui::Area::new(egui::Id::new("voice_logs_modal"))
            .order(Order::Tooltip)
            .anchor(Align2::CENTER_CENTER, vec2(0.0, 0.0))
            .show(ctx, |ui| {
                Frame::none()
                    .fill(t.surface_high)
                    .rounding(12.0)
                    .stroke(Stroke::new(1.0_f32, super::modal_border(&t)))
                    .inner_margin(20.0)
                    .show(ui, |ui| {
                        ui.set_width(520.0);
                        ui.horizontal(|ui| {
                            ui.label(
                                bold(&format!("Voice Activity Log ({} events)", self.crepuscolo.voice_logs.len()))
                                    .size(18.0)
                                    .color(t.header_primary),
                            );
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if ui.button("Close").clicked() {
                                    close = true;
                                }
                                if ui.button("Clear").clicked() {
                                    self.crepuscolo.voice_logs.clear();
                                }
                                if ui.button("Copy").clicked() {
                                    let all: String = self.crepuscolo.voice_logs.iter().cloned().collect::<Vec<_>>().join("\n");
                                    ctx.copy_text(all);
                                    self.toast("Copied to clipboard.", false);
                                }
                            });
                        });
                        ui.add_space(8.0);
                        if self.crepuscolo.voice_logs.is_empty() {
                            ui.label(
                                RichText::new("Voice joins, leaves, moves and stream changes will appear here automatically while VoiceLogs is enabled.")
                                    .color(t.text_muted),
                            );
                        } else {
                            ScrollArea::vertical().max_height(360.0).show(ui, |ui| {
                                for entry in &self.crepuscolo.voice_logs {
                                    ui.label(RichText::new(entry).monospace().size(12.5).color(t.text_normal));
                                }
                            });
                        }
                    });
            });

        if close {
            self.crepuscolo.voice_logs_open = false;
        }
    }

    fn raw_text_modal_ui(&mut self, ctx: &egui::Context) {
        let Some((title, content)) = self.crepuscolo.raw_modal.clone() else { return };
        let t = self.theme.clone();
        let screen = ctx.screen_rect();
        let mut close = ctx.input(|i| i.key_pressed(Key::Escape));

        egui::Area::new(egui::Id::new("crepuscolo_raw_dim"))
            .order(Order::Foreground)
            .fixed_pos(screen.min)
            .show(ctx, |ui| {
                let (_, r) = ui.allocate_exact_size(screen.size(), Sense::click());
                ui.painter().rect_filled(screen, 0.0, Color32::from_black_alpha(170));
                close |= r.clicked();
            });

        egui::Area::new(egui::Id::new("crepuscolo_raw_modal"))
            .order(Order::Tooltip)
            .anchor(Align2::CENTER_CENTER, vec2(0.0, 0.0))
            .show(ctx, |ui| {
                Frame::none()
                    .fill(t.surface_high)
                    .rounding(12.0)
                    .stroke(Stroke::new(1.0_f32, super::modal_border(&t)))
                    .inner_margin(20.0)
                    .show(ui, |ui| {
                        ui.set_width(560.0);
                        ui.horizontal(|ui| {
                            ui.label(bold(&title).size(18.0).color(t.header_primary));
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if ui.button("Close").clicked() {
                                    close = true;
                                }
                                if ui.button("Copy All").clicked() {
                                    ctx.copy_text(content.clone());
                                    self.toast("Copied to clipboard.", false);
                                }
                            });
                        });
                        ui.add_space(10.0);
                        let mut view = content.clone();
                        ScrollArea::vertical().max_height(380.0).show(ui, |ui| {
                            ui.add(
                                TextEdit::multiline(&mut view)
                                    .code_editor()
                                    .desired_width(f32::INFINITY)
                                    .desired_rows(16),
                            );
                        });
                    });
            });

        if close {
            self.crepuscolo.raw_modal = None;
        }
    }

    /// Render the Crepuscolo badge pill for a plugin origin (`Vencord`, `BetterDiscord`, `Vencord / BD`, `Crepuscolo`).
    pub(super) fn paint_origin_badge(ui: &mut Ui, origin: rencord::PluginOrigin, t: &Theme) {
        let (bg, fg) = match origin {
            rencord::PluginOrigin::Vencord => (Color32::from_rgb(0x58, 0x65, 0xf2), Color32::WHITE),
            rencord::PluginOrigin::BetterDiscord => (Color32::from_rgb(0x3e, 0x82, 0xe5), Color32::WHITE),
            rencord::PluginOrigin::VencordBd => (Color32::from_rgb(0x7c, 0x3a, 0xed), Color32::WHITE),
            rencord::PluginOrigin::Crepuscolo => (t.accent, Color32::WHITE),
        };
        ui.label(
            RichText::new(format!(" {} ", origin.label()))
                .size(10.5)
                .strong()
                .color(fg)
                .background_color(bg),
        );
    }

    // -------------------------------------------------------------------------
    // Crepuscolo Expansion Pack helpers & modals
    // -------------------------------------------------------------------------

    pub fn toggle_focus_mode(&mut self) {
        self.crepuscolo.focus_mode = !self.crepuscolo.focus_mode;
        let mute_cues = self.rencord.setting_bool("FocusMode", "muteCues");
        if self.crepuscolo.focus_mode {
            if mute_cues {
                self.crepuscolo.focus_prev_sounds_off = Some(self.prefs.sounds_off);
                self.prefs.sounds_off = true;
            }
            self.toast("Focus Mode ON — press Ctrl+Shift+F or click Zen to exit.", false);
        } else {
            if let Some(prev) = self.crepuscolo.focus_prev_sounds_off.take() {
                self.prefs.sounds_off = prev;
            }
            self.toast("Focus Mode OFF.", false);
        }
    }

    pub fn apply_custom_rpc(&mut self) {
        let cfg = self.crepuscolo.custom_rpc.clone();
        let name = cfg.name.trim();
        if name.is_empty() {
            self.toast("Enter an activity name first.", true);
            return;
        }
        let now_ms = chrono::Utc::now().timestamp_millis();
        let mut act = serde_json::json!({
            "name": name,
            "type": cfg.kind,
            "created_at": now_ms,
        });
        if cfg.kind == 1 {
            let url = cfg.stream_url.trim();
            if url.starts_with("https://twitch.tv/") || url.starts_with("https://www.twitch.tv/") || url.starts_with("https://youtube.com/") || url.starts_with("https://www.youtube.com/") {
                act["url"] = serde_json::json!(url);
            } else {
                act["url"] = serde_json::json!("https://twitch.tv/discord");
            }
        }
        if !cfg.details.trim().is_empty() {
            act["details"] = serde_json::json!(cfg.details.trim());
        }
        if !cfg.state.trim().is_empty() {
            act["state"] = serde_json::json!(cfg.state.trim());
        }
        if cfg.show_timer {
            act["timestamps"] = serde_json::json!({ "start": now_ms });
        }
        if cfg.party_current > 0 && cfg.party_max >= cfg.party_current {
            act["party"] = serde_json::json!({
                "id": "crepuscolo-party",
                "size": [cfg.party_current, cfg.party_max],
            });
        }
        let mut assets = serde_json::Map::new();
        if !cfg.large_image.trim().is_empty() {
            assets.insert("large_image".into(), serde_json::json!(cfg.large_image.trim()));
        }
        if !cfg.large_text.trim().is_empty() {
            assets.insert("large_text".into(), serde_json::json!(cfg.large_text.trim()));
        }
        if !cfg.small_image.trim().is_empty() {
            assets.insert("small_image".into(), serde_json::json!(cfg.small_image.trim()));
        }
        if !cfg.small_text.trim().is_empty() {
            assets.insert("small_text".into(), serde_json::json!(cfg.small_text.trim()));
        }
        if !assets.is_empty() {
            act["assets"] = serde_json::Value::Object(assets);
        }
        let mut buttons = Vec::new();
        for (lbl, url) in [(&cfg.btn1_label, &cfg.btn1_url), (&cfg.btn2_label, &cfg.btn2_url)] {
            let (l, u) = (lbl.trim(), url.trim());
            if !l.is_empty() && (u.starts_with("http://") || u.starts_with("https://")) {
                buttons.push(serde_json::json!({ "label": l, "url": u }));
            }
        }
        if !buttons.is_empty() {
            act["buttons"] = serde_json::Value::Array(buttons);
        }

        let app_id = cfg.app_id.trim();
        let valid_app_id = !app_id.is_empty() && app_id.chars().all(|c| c.is_ascii_digit());
        let client_id = if valid_app_id {
            act["application_id"] = serde_json::json!(app_id);
            app_id.to_string()
        } else {
            "__custom__".to_string()
        };
        self.crepuscolo.custom_rpc.enabled = true;
        self.crepuscolo.custom_rpc.save(self.config_dir.as_deref());
        self.rpc_activities.insert(u64::MAX, (client_id, act));
        // Always force a fresh op 3 dispatch even if the JSON looks similar.
        self.rpc_sent = None;
        self.sync_rpc_presence();
        if self.store.my_status == "invisible" {
            self.toast("Custom RPC saved — switch status out of Invisible so others can see it!", true);
        } else {
            self.toast(format!("Custom RPC live: {name}"), false);
        }
    }

    pub fn clear_custom_rpc(&mut self) {
        self.crepuscolo.custom_rpc.enabled = false;
        self.crepuscolo.custom_rpc.save(self.config_dir.as_deref());
        self.rpc_activities.remove(&u64::MAX);
        self.rpc_sent = None;
        self.sync_rpc_presence();
        self.toast("Custom Rich Presence cleared.", false);
    }

    pub fn maybe_auto_apply_custom_rpc(&mut self) {
        if self.rencord.enabled("CustomRPC").is_some()
            && self.rencord.setting_bool("CustomRPC", "autoApply")
            && self.crepuscolo.custom_rpc.enabled
            && !self.crepuscolo.custom_rpc.name.trim().is_empty()
        {
            self.apply_custom_rpc();
        }
    }

    pub fn expand_snippets(&self, input: &str) -> String {
        if self.crepuscolo.snippets.is_empty() || !input.contains(';') {
            return input.to_string();
        }
        let mut out = input.to_string();
        for snip in &self.crepuscolo.snippets {
            let trig = snip.trigger.trim().trim_start_matches(';');
            if trig.is_empty() {
                continue;
            }
            let needle = format!(";{trig}");
            if out == needle {
                out = snip.body.clone();
            } else if out.contains(&needle) {
                // Replace whole-token matches cleanly.
                let replaced: Vec<String> = out
                    .split(' ')
                    .map(|tok| if tok == needle { snip.body.clone() } else { tok.to_string() })
                    .collect();
                out = replaced.join(" ");
            }
        }
        out
    }

    pub fn take_quick_screenshot(&mut self) {
        let Some(ch) = self.current_channel else {
            self.toast("Open a text channel or DM first to attach a screenshot.", true);
            return;
        };
        let max_w = self
            .rencord
            .setting_number("QuickScreenshot", "maxWidth")
            .unwrap_or(1920.0)
            .round()
            .clamp(640.0, 3840.0) as u32;
        let (tx, rx) = std::sync::mpsc::channel();
        let ctx = self.ctx.clone();
        self.crepuscolo.screenshot_rx = Some((ch, rx));
        let _ = std::thread::Builder::new().name("crepuscolo-screenshot".into()).spawn(move || {
            let res = (|| -> Result<(u32, u32, Vec<u8>), String> {
                let sources = voice::screen_sources()?;
                let primary = sources
                    .iter()
                    .find(|s| !s.is_window)
                    .or_else(|| sources.first())
                    .ok_or_else(|| "No screen available to capture".to_string())?;
                let frame = voice::screen_thumbnail(primary, max_w)
                    .ok_or_else(|| "Could not grab a screen frame (on Wayland, use Go Live portal or system screenshot)".to_string())?;
                let img = image::RgbaImage::from_raw(frame.width, frame.height, frame.rgba.as_ref().clone())
                    .ok_or_else(|| "Invalid captured image dimensions".to_string())?;
                let mut png = std::io::Cursor::new(Vec::new());
                img.write_to(&mut png, image::ImageFormat::Png)
                    .map_err(|e| format!("PNG encoding failed: {e}"))?;
                Ok((frame.width, frame.height, png.into_inner()))
            })();
            let _ = tx.send(res);
            ctx.request_repaint();
        });
    }

    pub fn poll_crepuscolo_tasks(&mut self) {
        let finished = if let Some((ch, rx)) = &self.crepuscolo.screenshot_rx {
            match rx.try_recv() {
                Ok(res) => Some((*ch, res)),
                Err(std::sync::mpsc::TryRecvError::Empty) => None,
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    Some((*ch, Err("Screenshot capture aborted.".into())))
                }
            }
        } else {
            None
        };
        if let Some((ch, res)) = finished {
            self.crepuscolo.screenshot_rx = None;
            match res {
                Ok((w, h, png)) => {
                    self.add_clip(ch, crate::clipboard::Clip::Image(png));
                    self.toast(format!("Screenshot attached ({w}×{h} PNG) — press Enter to send!"), false);
                }
                Err(e) => self.toast(e, true),
            }
        }
    }

    fn rpc_modal_ui(&mut self, ctx: &egui::Context) {
        if !self.crepuscolo.rpc_open {
            return;
        }
        let t = self.theme.clone();
        let screen = ctx.screen_rect();
        let mut close = ctx.input(|i| i.key_pressed(Key::Escape));
        let mut do_apply = false;
        let mut do_clear = false;
        let mut do_online_apply = false;
        let is_invisible = self.store.my_status == "invisible";
        let local_games = self.rpc_activities.iter().filter(|(k, _)| **k != u64::MAX).count();
        let ipc_ep = crate::rpc::active_ipc_endpoint().unwrap_or_else(|| "starting…".into());

        egui::Area::new(egui::Id::new("crepuscolo_rpc_dim"))
            .order(Order::Foreground)
            .fixed_pos(screen.min)
            .show(ctx, |ui| {
                let (_, r) = ui.allocate_exact_size(screen.size(), Sense::click());
                ui.painter().rect_filled(screen, 0.0, Color32::from_black_alpha(170));
                close |= r.clicked();
            });

        egui::Area::new(egui::Id::new("crepuscolo_rpc_modal"))
            .order(Order::Tooltip)
            .anchor(Align2::CENTER_CENTER, vec2(0.0, 0.0))
            .show(ctx, |ui| {
                Frame::none()
                    .fill(t.surface_high)
                    .rounding(12.0)
                    .stroke(Stroke::new(1.0_f32, super::modal_border(&t)))
                    .inner_margin(22.0)
                    .show(ui, |ui| {
                        ui.set_width(510.0);
                        ui.label(bold("Custom Rich Presence Studio").size(20.0).color(t.header_primary));
                        ui.label(
                            RichText::new(format!("IPC Socket: {ipc_ep} • Connected games: {local_games}"))
                                .size(11.5)
                                .color(t.text_muted),
                        );
                        if is_invisible {
                            ui.add_space(6.0);
                            Frame::none()
                                .fill(Color32::from_rgba_unmultiplied(216, 60, 62, 42))
                                .rounding(6.0)
                                .inner_margin(8.0)
                                .show(ui, |ui| {
                                    ui.horizontal(|ui| {
                                        ui.label(RichText::new("Your status is Invisible — Discord hides all RPC activities while invisible.").size(12.0).color(t.danger));
                                        if ui.small_button("Go Online & Apply").clicked() {
                                            do_online_apply = true;
                                        }
                                    });
                                });
                        }
                        ui.add_space(8.0);

                        ScrollArea::vertical().max_height(400.0).show(ui, |ui| {
                            let rpc = &mut self.crepuscolo.custom_rpc;
                            ui.horizontal(|ui| {
                                ui.label(RichText::new("Type:").size(13.0).color(t.text_normal));
                                for (k, lbl) in [(0u8, "Playing"), (1, "Streaming"), (2, "Listening"), (3, "Watching"), (5, "Competing")] {
                                    if ui.selectable_label(rpc.kind == k, lbl).clicked() {
                                        rpc.kind = k;
                                    }
                                }
                            });
                            ui.add_space(6.0);
                            ui.label(RichText::new("Activity Name (required)").size(12.0).color(t.text_muted));
                            ui.add(TextEdit::singleline(&mut rpc.name).hint_text("e.g. Crepuscolo on Debian").desired_width(f32::INFINITY));
                            if rpc.kind == 1 {
                                ui.add_space(4.0);
                                ui.label(RichText::new("Stream URL (Twitch or YouTube)").size(12.0).color(t.text_muted));
                                ui.add(TextEdit::singleline(&mut rpc.stream_url).hint_text("https://twitch.tv/yourchannel").desired_width(f32::INFINITY));
                            }
                            ui.add_space(4.0);
                            ui.label(RichText::new("Details (line 1)").size(12.0).color(t.text_muted));
                            ui.add(TextEdit::singleline(&mut rpc.details).hint_text("e.g. Coding in Rust").desired_width(f32::INFINITY));
                            ui.add_space(4.0);
                            ui.label(RichText::new("State (line 2)").size(12.0).color(t.text_muted));
                            ui.add(TextEdit::singleline(&mut rpc.state).hint_text("e.g. Debian 13 • 60 Plugins").desired_width(f32::INFINITY));
                            ui.add_space(6.0);
                            ui.horizontal(|ui| {
                                ui.checkbox(&mut rpc.show_timer, "Elapsed timer");
                                ui.add_space(12.0);
                                ui.label(RichText::new("Party:").size(12.0).color(t.text_muted));
                                ui.add(egui::DragValue::new(&mut rpc.party_current).range(0..=99));
                                ui.label("/");
                                ui.add(egui::DragValue::new(&mut rpc.party_max).range(0..=99));
                            });

                            ui.add_space(8.0);
                            ui.collapsing("Advanced: Application ID, Images & Buttons", |ui| {
                                ui.label(RichText::new("Discord Application ID (required by Discord for Images & Buttons)").size(11.5).color(t.text_muted));
                                ui.add(TextEdit::singleline(&mut rpc.app_id).hint_text("Numeric App ID from discord.com/developers (optional)").desired_width(f32::INFINITY));
                                ui.add_space(4.0);
                                ui.horizontal(|ui| {
                                    ui.add(TextEdit::singleline(&mut rpc.large_image).hint_text("Large Image URL or asset key").desired_width(240.0));
                                    ui.add(TextEdit::singleline(&mut rpc.large_text).hint_text("Large hover text").desired_width(f32::INFINITY));
                                });
                                ui.add_space(3.0);
                                ui.horizontal(|ui| {
                                    ui.add(TextEdit::singleline(&mut rpc.small_image).hint_text("Small Image URL or asset key").desired_width(240.0));
                                    ui.add(TextEdit::singleline(&mut rpc.small_text).hint_text("Small hover text").desired_width(f32::INFINITY));
                                });
                                ui.add_space(4.0);
                                ui.horizontal(|ui| {
                                    ui.add(TextEdit::singleline(&mut rpc.btn1_label).hint_text("Button 1 label").desired_width(150.0));
                                    ui.add(TextEdit::singleline(&mut rpc.btn1_url).hint_text("https://...").desired_width(f32::INFINITY));
                                });
                                ui.add_space(3.0);
                                ui.horizontal(|ui| {
                                    ui.add(TextEdit::singleline(&mut rpc.btn2_label).hint_text("Button 2 label").desired_width(150.0));
                                    ui.add(TextEdit::singleline(&mut rpc.btn2_url).hint_text("https://...").desired_width(f32::INFINITY));
                                });
                            });

                            // Live preview box
                            ui.add_space(10.0);
                            let verb = match rpc.kind {
                                1 => "Streaming",
                                2 => "Listening to",
                                3 => "Watching",
                                5 => "Competing in",
                                _ => "Playing",
                            };
                            Frame::none()
                                .fill(t.bg_floating)
                                .rounding(8.0)
                                .inner_margin(10.0)
                                .stroke(Stroke::new(1.0_f32, t.border_subtle))
                                .show(ui, |ui| {
                                    ui.set_width(ui.available_width());
                                    ui.label(RichText::new(format!("{verb} {}", if rpc.name.trim().is_empty() { "..." } else { rpc.name.trim() })).strong().size(13.5).color(t.header_primary));
                                    if !rpc.details.trim().is_empty() {
                                        ui.label(RichText::new(rpc.details.trim()).size(12.0).color(t.text_normal));
                                    }
                                    let mut st_line = rpc.state.trim().to_string();
                                    if rpc.party_current > 0 && rpc.party_max >= rpc.party_current {
                                        if !st_line.is_empty() {
                                            st_line.push(' ');
                                        }
                                        st_line.push_str(&format!("({} of {})", rpc.party_current, rpc.party_max));
                                    }
                                    if !st_line.is_empty() {
                                        ui.label(RichText::new(st_line).size(12.0).color(t.text_muted));
                                    }
                                    if rpc.show_timer {
                                        ui.label(RichText::new("00:01 elapsed").size(11.5).color(Color32::from_rgb(0x43, 0xb5, 0x81)));
                                    }
                                });
                        });

                        ui.add_space(12.0);
                        ui.horizontal(|ui| {
                            if ui.button("Clear Activity").on_hover_cursor(CursorIcon::PointingHand).clicked() {
                                do_clear = true;
                            }
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if ui
                                    .add(Button::new(RichText::new("Apply Live").color(Color32::WHITE)).fill(t.accent).rounding(8.0).min_size(vec2(100.0, 34.0)))
                                    .on_hover_cursor(CursorIcon::PointingHand)
                                    .clicked()
                                {
                                    do_apply = true;
                                }
                                if ui.button("Close").on_hover_cursor(CursorIcon::PointingHand).clicked() {
                                    close = true;
                                }
                            });
                        });
                    });
            });

        if do_online_apply {
            self.set_status("online", self.store.my_custom.clone());
            self.apply_custom_rpc();
        } else if do_apply {
            self.apply_custom_rpc();
        }
        if do_clear {
            self.clear_custom_rpc();
        }
        if close {
            self.crepuscolo.rpc_open = false;
        }
    }

    fn snippets_modal_ui(&mut self, ctx: &egui::Context) {
        if !self.crepuscolo.snippets_open {
            return;
        }
        let t = self.theme.clone();
        let screen = ctx.screen_rect();
        let mut close = ctx.input(|i| i.key_pressed(Key::Escape));
        let mut insert_text: Option<String> = None;
        let mut copy_text_val: Option<String> = None;
        let mut remove_idx: Option<usize> = None;
        let mut add_new = false;

        egui::Area::new(egui::Id::new("crepuscolo_snip_dim"))
            .order(Order::Foreground)
            .fixed_pos(screen.min)
            .show(ctx, |ui| {
                let (_, r) = ui.allocate_exact_size(screen.size(), Sense::click());
                ui.painter().rect_filled(screen, 0.0, Color32::from_black_alpha(170));
                close |= r.clicked();
            });

        egui::Area::new(egui::Id::new("crepuscolo_snip_modal"))
            .order(Order::Tooltip)
            .anchor(Align2::CENTER_CENTER, vec2(0.0, 0.0))
            .show(ctx, |ui| {
                Frame::none()
                    .fill(t.surface_high)
                    .rounding(12.0)
                    .stroke(Stroke::new(1.0_f32, super::modal_border(&t)))
                    .inner_margin(20.0)
                    .show(ui, |ui| {
                        ui.set_width(540.0);
                        ui.horizontal(|ui| {
                            ui.label(bold(&format!("Quick Snippets & Macros ({})", self.crepuscolo.snippets.len())).size(18.0).color(t.header_primary));
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if ui.button("Close").clicked() {
                                    close = true;
                                }
                            });
                        });
                        ui.label(
                            RichText::new("Click Insert to drop into the chat box, or type ;trigger directly in chat to auto-expand on send.")
                                .size(12.0)
                                .color(t.text_muted),
                        );
                        ui.add_space(8.0);
                        ui.add(TextEdit::singleline(&mut self.crepuscolo.snippet_search).hint_text("Search snippets...").desired_width(f32::INFINITY));
                        ui.add_space(8.0);

                        let q = self.crepuscolo.snippet_search.trim().to_lowercase();
                        ScrollArea::vertical().max_height(240.0).show(ui, |ui| {
                            for (i, s) in self.crepuscolo.snippets.iter().enumerate() {
                                if !q.is_empty()
                                    && !s.trigger.to_lowercase().contains(&q)
                                    && !s.title.to_lowercase().contains(&q)
                                    && !s.body.to_lowercase().contains(&q)
                                {
                                    continue;
                                }
                                Frame::none()
                                    .fill(t.bg_floating)
                                    .rounding(8.0)
                                    .inner_margin(8.0)
                                    .show(ui, |ui| {
                                        ui.set_width(ui.available_width());
                                        ui.horizontal(|ui| {
                                            ui.label(RichText::new(format!(";{}", s.trigger)).monospace().strong().color(t.accent));
                                            ui.label(RichText::new(&s.title).strong().color(t.header_primary));
                                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                                if ui.small_button("Delete").clicked() {
                                                    remove_idx = Some(i);
                                                }
                                                if ui.small_button("Copy").clicked() {
                                                    copy_text_val = Some(s.body.clone());
                                                }
                                                if ui
                                                    .add(Button::new(RichText::new("Insert").color(Color32::WHITE)).fill(t.accent))
                                                    .clicked()
                                                {
                                                    insert_text = Some(s.body.clone());
                                                }
                                            });
                                        });
                                        ui.label(RichText::new(&s.body).size(12.0).color(t.text_muted));
                                    });
                                ui.add_space(4.0);
                            }
                        });

                        ui.separator();
                        ui.label(bold("Add New Snippet").size(14.0).color(t.header_primary));
                        ui.horizontal(|ui| {
                            ui.add(TextEdit::singleline(&mut self.crepuscolo.snippet_new_trigger).hint_text("trigger (e.g. gg)").desired_width(130.0));
                            ui.add(TextEdit::singleline(&mut self.crepuscolo.snippet_new_title).hint_text("Title").desired_width(f32::INFINITY));
                        });
                        ui.add_space(4.0);
                        ui.add(TextEdit::multiline(&mut self.crepuscolo.snippet_new_body).hint_text("Message text...").desired_rows(2).desired_width(f32::INFINITY));
                        ui.add_space(6.0);
                        if ui
                            .add(Button::new(RichText::new("+ Save Snippet").color(Color32::WHITE)).fill(t.accent))
                            .on_hover_cursor(CursorIcon::PointingHand)
                            .clicked()
                        {
                            add_new = true;
                        }
                    });
            });

        if let Some(i) = remove_idx {
            if i < self.crepuscolo.snippets.len() {
                self.crepuscolo.snippets.remove(i);
                self.crepuscolo.save_snippets(self.config_dir.as_deref());
            }
        }
        if add_new {
            let trig = self.crepuscolo.snippet_new_trigger.trim().trim_start_matches(';').to_string();
            let body = self.crepuscolo.snippet_new_body.trim().to_string();
            if trig.is_empty() || body.is_empty() {
                self.toast("Enter both a trigger name and message body.", true);
            } else {
                let title = if self.crepuscolo.snippet_new_title.trim().is_empty() {
                    trig.clone()
                } else {
                    self.crepuscolo.snippet_new_title.trim().to_string()
                };
                self.crepuscolo.snippets.retain(|s| !s.trigger.eq_ignore_ascii_case(&trig));
                self.crepuscolo.snippets.push(SnippetItem { trigger: trig, title, body });
                self.crepuscolo.snippet_new_trigger.clear();
                self.crepuscolo.snippet_new_title.clear();
                self.crepuscolo.snippet_new_body.clear();
                self.crepuscolo.save_snippets(self.config_dir.as_deref());
                self.toast("Snippet saved.", false);
            }
        }
        if let Some(txt) = copy_text_val {
            ctx.copy_text(txt);
            self.toast("Snippet copied to clipboard.", false);
        }
        if let Some(txt) = insert_text {
            if let Some(ch) = self.current_channel {
                let entry = self.drafts.entry(ch).or_default();
                if !entry.is_empty() && !entry.ends_with(' ') && !entry.ends_with('\n') {
                    entry.push(' ');
                }
                entry.push_str(&txt);
                self.crepuscolo.snippets_open = false;
                self.toast("Snippet inserted into chat.", false);
            } else {
                ctx.copy_text(txt);
                self.toast("No active channel — snippet copied to clipboard.", false);
            }
        }
        if close {
            self.crepuscolo.snippets_open = false;
        }
    }

    fn build_channel_export(&self, ch: Id, fmt: &str) -> (String, String, usize) {
        let ch_name = self
            .store
            .channels
            .get(&ch)
            .and_then(|c| c.name.clone())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| format!("channel-{}", ch.0));
        let msgs = self.store.messages.get(&ch).map(|c| c.list.as_slice()).unwrap_or(&[]);
        let count = msgs.len();
        let body = match fmt {
            "json" => {
                let rows: Vec<serde_json::Value> = msgs
                    .iter()
                    .map(|m| {
                        serde_json::json!({
                            "id": m.id.0.to_string(),
                            "timestamp": m.timestamp,
                            "author": m.author.display_name(),
                            "author_id": m.author.id.0.to_string(),
                            "content": m.content,
                            "attachments": m.attachments.iter().map(|a| &a.url).collect::<Vec<_>>(),
                        })
                    })
                    .collect();
                serde_json::to_string_pretty(&serde_json::json!({
                    "channel": ch_name,
                    "channel_id": ch.0.to_string(),
                    "exported_by": "Crepuscolo",
                    "count": count,
                    "messages": rows,
                }))
                .unwrap_or_default()
            }
            "html" => {
                let esc = |s: &str| {
                    s.replace('&', "&amp;")
                        .replace('<', "&lt;")
                        .replace('>', "&gt;")
                        .replace('"', "&quot;")
                };
                let mut html = format!(
                    "<!DOCTYPE html><html><head><meta charset=\"utf-8\"><title>Crepuscolo Export — #{}</title>\
                     <style>body{{background:#150c0d;color:#f4ecec;font-family:system-ui,sans-serif;max-width:860px;margin:2rem auto;padding:0 1rem;}}\
                     h1{{color:#fff7f7;border-bottom:2px solid #a61c24;padding-bottom:.5rem;}}\
                     .msg{{background:#1b1012;border:1px solid #29181b;border-radius:8px;padding:10px 14px;margin:8px 0;}}\
                     .meta{{font-size:12px;color:#a38d8f;margin-bottom:4px;}}.author{{color:#ff7b7b;font-weight:700;margin-right:8px;}}\
                     .body{{white-space:pre-wrap;line-height:1.45;}}a{{color:#e86c6c;}}</style></head><body>\
                     <h1>#{} ({} messages)</h1>",
                    esc(&ch_name),
                    esc(&ch_name),
                    count
                );
                for m in msgs {
                    html.push_str(&format!(
                        "<div class=\"msg\"><div class=\"meta\"><span class=\"author\">{}</span>{}</div><div class=\"body\">{}</div>",
                        esc(m.author.display_name()),
                        esc(&m.timestamp),
                        esc(&m.content)
                    ));
                    for a in &m.attachments {
                        html.push_str(&format!("<div><a href=\"{}\">{}</a></div>", esc(&a.url), esc(&a.filename)));
                    }
                    html.push_str("</div>");
                }
                html.push_str("</body></html>");
                html
            }
            _ => {
                let mut md = format!("# #{ch_name}\n_Exported by Crepuscolo ({count} messages)_\n\n");
                for m in msgs {
                    md.push_str(&format!("**{}** `{}`\n{}\n", m.author.display_name(), m.timestamp, m.content));
                    for a in &m.attachments {
                        md.push_str(&format!("- [{}]({})\n", a.filename, a.url));
                    }
                    md.push('\n');
                }
                md
            }
        };
        (ch_name, body, count)
    }

    fn exporter_modal_ui(&mut self, ctx: &egui::Context) {
        if !self.crepuscolo.exporter_open {
            return;
        }
        let t = self.theme.clone();
        let screen = ctx.screen_rect();
        let mut close = ctx.input(|i| i.key_pressed(Key::Escape));
        let mut do_save = false;
        let mut do_copy = false;

        egui::Area::new(egui::Id::new("crepuscolo_exp_dim"))
            .order(Order::Foreground)
            .fixed_pos(screen.min)
            .show(ctx, |ui| {
                let (_, r) = ui.allocate_exact_size(screen.size(), Sense::click());
                ui.painter().rect_filled(screen, 0.0, Color32::from_black_alpha(170));
                close |= r.clicked();
            });

        let cur = self.current_channel;
        let (ch_name, count) = cur
            .map(|c| {
                let name = self
                    .store
                    .channels
                    .get(&c)
                    .and_then(|ch| ch.name.clone())
                    .unwrap_or_else(|| c.0.to_string());
                let n = self.store.messages.get(&c).map_or(0, |cm| cm.list.len());
                (name, n)
            })
            .unwrap_or_else(|| ("No channel selected".into(), 0));

        egui::Area::new(egui::Id::new("crepuscolo_exp_modal"))
            .order(Order::Tooltip)
            .anchor(Align2::CENTER_CENTER, vec2(0.0, 0.0))
            .show(ctx, |ui| {
                Frame::none()
                    .fill(t.surface_high)
                    .rounding(12.0)
                    .stroke(Stroke::new(1.0_f32, super::modal_border(&t)))
                    .inner_margin(22.0)
                    .show(ui, |ui| {
                        ui.set_width(460.0);
                        ui.label(bold("Chat Exporter").size(20.0).color(t.header_primary));
                        ui.label(
                            RichText::new(format!("Target: #{ch_name} ({count} loaded messages)"))
                                .size(13.0)
                                .color(t.text_muted),
                        );
                        ui.add_space(10.0);
                        ui.horizontal(|ui| {
                            ui.label(RichText::new("Format:").size(13.0).color(t.text_normal));
                            for (code, lbl) in [("md", "Markdown (.md)"), ("html", "Styled HTML (.html)"), ("json", "JSON (.json)")] {
                                if ui.selectable_label(self.crepuscolo.export_format == code, lbl).clicked() {
                                    self.crepuscolo.export_format = code.to_string();
                                }
                            }
                        });
                        ui.add_space(14.0);
                        ui.horizontal(|ui| {
                            if ui.add_enabled(cur.is_some() && count > 0, Button::new("Copy to Clipboard")).clicked() {
                                do_copy = true;
                            }
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if ui
                                    .add_enabled(
                                        cur.is_some() && count > 0,
                                        Button::new(RichText::new("Save to File…").color(Color32::WHITE))
                                            .fill(t.accent)
                                            .rounding(8.0)
                                            .min_size(vec2(120.0, 34.0)),
                                    )
                                    .on_hover_cursor(CursorIcon::PointingHand)
                                    .clicked()
                                {
                                    do_save = true;
                                }
                                if ui.button("Close").clicked() {
                                    close = true;
                                }
                            });
                        });
                    });
            });

        if let Some(ch) = cur {
            if do_copy {
                let (_, content, n) = self.build_channel_export(ch, &self.crepuscolo.export_format);
                ctx.copy_text(content);
                self.toast(format!("Copied {n} messages to clipboard."), false);
            }
            if do_save {
                let fmt = self.crepuscolo.export_format.clone();
                let (name, content, n) = self.build_channel_export(ch, &fmt);
                let safe_name: String = name.chars().map(|c| if c.is_alphanumeric() || c == '-' || c == '_' { c } else { '_' }).collect();
                let filename = format!("{safe_name}.{fmt}");
                if let Some(path) = rfd::FileDialog::new().set_file_name(&filename).save_file() {
                    match std::fs::write(&path, content) {
                        Ok(()) => {
                            self.toast(format!("Exported {n} messages to {}", path.display()), false);
                            self.crepuscolo.exporter_open = false;
                        }
                        Err(e) => self.toast(format!("Export failed: {e}"), true),
                    }
                }
            }
        }
        if close {
            self.crepuscolo.exporter_open = false;
        }
    }

    // -------------------------------------------------------------------------
    // Recent Discord Features: Drag-and-Drop Voice Moving, VC Status,
    // Duplicate Channel, Mass Move, Saved Bookmarks, Voice Emoji Reactions
    // -------------------------------------------------------------------------

    /// Move a guild member into `target_vc` via `PATCH /guilds/{gid}/members/{uid}`.
    pub fn move_voice_member(&mut self, gid: Id, uid: Id, target_vc: Id) {
        let uname = self
            .store
            .members
            .get(&(gid, uid))
            .and_then(|m| m.nick.clone())
            .or_else(|| self.store.users.get(&uid).map(|u| u.display_name().to_string()))
            .unwrap_or_else(|| uid.0.to_string());
        let cname = self
            .store
            .channels
            .get(&target_vc)
            .and_then(|c| c.name.clone())
            .unwrap_or_else(|| target_vc.0.to_string());
        self.api(
            "voice-move",
            reqwest::Method::PATCH,
            format!("/guilds/{gid}/members/{uid}"),
            Some(serde_json::json!({ "channel_id": target_vc.0.to_string() })),
        );
        self.toast(format!("Moved {uname} \u{2192} {cname}"), false);
    }

    /// Move every voice participant in other VCs of `gid` into `target_vc`.
    pub fn move_all_voice_to(&mut self, gid: Id, target_vc: Id) {
        let Some(gs) = self.store.guilds.get(&gid) else { return };
        let mut to_move = Vec::new();
        for &cid in &gs.channels {
            if cid == target_vc {
                continue;
            }
            if self.store.channels.get(&cid).is_some_and(|c| channel_kind::is_voice(c.kind)) {
                if let Some(users) = self.store.voice.get(&cid) {
                    to_move.extend(users.iter().copied());
                }
            }
        }
        if to_move.is_empty() {
            self.toast("No members in other voice channels to move.", false);
            return;
        }
        let count = to_move.len();
        for uid in to_move {
            self.api(
                "voice-move",
                reqwest::Method::PATCH,
                format!("/guilds/{gid}/members/{uid}"),
                Some(serde_json::json!({ "channel_id": target_vc.0.to_string() })),
            );
        }
        self.toast(format!("Moving {count} member(s) into this voice channel…"), false);
    }

    /// Disconnect every participant currently in voice channel `vc`.
    pub fn disconnect_all_in_voice(&mut self, gid: Id, vc: Id) {
        let users = self.store.voice.get(&vc).cloned().unwrap_or_default();
        if users.is_empty() {
            return;
        }
        let me = self.store.me_id();
        let count = users.len();
        for uid in users {
            if Some(uid) == me {
                self.leave_voice();
            } else {
                self.api(
                    "voice-move",
                    reqwest::Method::PATCH,
                    format!("/guilds/{gid}/members/{uid}"),
                    Some(serde_json::json!({ "channel_id": serde_json::Value::Null })),
                );
            }
        }
        self.toast(format!("Disconnecting {count} member(s) from voice…"), false);
    }

    /// Clone a server channel (`POST /guilds/{gid}/channels`), preserving settings & permissions.
    pub fn duplicate_channel(&mut self, gid: Id, ch: Id) {
        let Some(c) = self.store.channels.get(&ch).cloned() else { return };
        let base_name = c.name.as_deref().unwrap_or("channel");
        let new_name = format!("{base_name}-copy");
        let overwrites: Vec<serde_json::Value> = c
            .permission_overwrites
            .iter()
            .map(|ow| {
                serde_json::json!({
                    "id": ow.id.0.to_string(),
                    "type": ow.kind,
                    "allow": ow.allow,
                    "deny": ow.deny,
                })
            })
            .collect();
        let mut body = serde_json::json!({
            "name": new_name,
            "type": c.kind,
            "nsfw": c.nsfw,
            "rate_limit_per_user": c.rate_limit_per_user,
            "permission_overwrites": overwrites,
        });
        if let Some(p) = c.parent_id {
            body["parent_id"] = serde_json::json!(p.0.to_string());
        }
        if let Some(topic) = c.topic.filter(|s| !s.is_empty()) {
            body["topic"] = serde_json::json!(topic);
        }
        if let Some(br) = c.bitrate {
            body["bitrate"] = serde_json::json!(br);
        }
        self.api("dup-channel", reqwest::Method::POST, format!("/guilds/{gid}/channels"), Some(body));
        self.toast(format!("Duplicating #{base_name}…"), false);
    }

    /// Drag-and-drop overlay while dragging a voice participant onto another voice channel (or Disconnect).
    pub fn voice_member_drag_ui(
        &mut self,
        ui: &mut Ui,
        gid: Id,
        voice_targets: &[(Rect, Id, String)],
        can_move_members: bool,
        t: &Theme,
    ) {
        let Some((dgid, uid, src_vc)) = self.crepuscolo.voice_member_drag else { return };
        if dgid != gid {
            self.crepuscolo.voice_member_drag = None;
            return;
        }
        let (pos, released, down, escape) = ui.input(|i| {
            (
                i.pointer.interact_pos(),
                i.pointer.any_released(),
                i.pointer.primary_down(),
                i.key_pressed(Key::Escape),
            )
        });
        if escape || (!down && !released) {
            self.crepuscolo.voice_member_drag = None;
            return;
        }
        let Some(pos) = pos else { return };
        ui.ctx().set_cursor_icon(CursorIcon::Grabbing);

        // Edge auto-scrolling inside channel list.
        let clip = ui.clip_rect();
        let (top_edge, bottom_edge) = (clip.top() + 40.0, clip.bottom() - 56.0);
        if pos.y < top_edge {
            ui.scroll_with_delta(vec2(0.0, ((top_edge - pos.y) * 0.35).min(18.0)));
        } else if pos.y > bottom_edge && pos.y < clip.bottom() {
            ui.scroll_with_delta(vec2(0.0, -((pos.y - bottom_edge) * 0.35).min(18.0)));
        }

        let uname = self
            .store
            .members
            .get(&(gid, uid))
            .and_then(|m| m.nick.clone())
            .or_else(|| self.store.users.get(&uid).map(|u| u.display_name().to_string()))
            .unwrap_or_else(|| uid.0.to_string());

        let layer = ui.ctx().layer_painter(egui::LayerId::new(Order::Tooltip, egui::Id::new("voice_drag_layer")));

        // Bottom Disconnect drop zone inside sidebar clip rect.
        let disc_zone = Rect::from_min_max(pos2(clip.left() + 8.0, clip.bottom() - 40.0), pos2(clip.right() - 8.0, clip.bottom() - 8.0));
        let over_disc = disc_zone.contains(pos);
        layer.rect(
            disc_zone,
            8.0,
            if over_disc { Color32::from_rgb(0xd8, 0x3c, 0x3e) } else { Color32::from_rgba_unmultiplied(216, 60, 62, 70) },
            Stroke::new(1.5_f32, Color32::from_rgb(0xd8, 0x3c, 0x3e)),
        );
        layer.text(
            disc_zone.center(),
            Align2::CENTER_CENTER,
            "Drop here to Disconnect",
            medium(12.5),
            Color32::WHITE,
        );

        let hovered_vc = if over_disc {
            None
        } else {
            voice_targets
                .iter()
                .find(|(r, cid, _)| *cid != src_vc && r.expand2(vec2(4.0, 2.0)).contains(pos))
        };

        if let Some((r, _, vname)) = hovered_vc {
            let green = Color32::from_rgb(0x23, 0xa5, 0x5a);
            layer.rect(
                r.shrink2(vec2(6.0, 1.0)),
                8.0,
                Color32::from_rgba_unmultiplied(35, 165, 90, 48),
                Stroke::new(2.0_f32, green),
            );
            let pill_txt = format!("Move {uname} \u{2192} {vname}");
            let g = layer.layout_no_wrap(pill_txt, medium(13.0), Color32::WHITE);
            let bubble = Rect::from_min_size(pos + vec2(14.0, 6.0), g.size() + vec2(18.0, 10.0));
            layer.rect(bubble, 8.0, green, Stroke::new(1.0_f32, Color32::WHITE.gamma_multiply(0.3)));
            layer.galley(bubble.min + vec2(9.0, 5.0), g, Color32::WHITE);
        } else {
            let pill_txt = if over_disc {
                format!("Disconnect {uname}")
            } else {
                format!("\u{1F50A} {uname}")
            };
            let bg = if over_disc { Color32::from_rgb(0xd8, 0x3c, 0x3e) } else { t.bg_floating };
            let fg = if over_disc { Color32::WHITE } else { t.header_primary };
            let g = layer.layout_no_wrap(pill_txt, medium(13.0), fg);
            let bubble = Rect::from_min_size(pos + vec2(14.0, 6.0), g.size() + vec2(18.0, 10.0));
            layer.rect(bubble, 8.0, bg, Stroke::new(1.0_f32, t.accent));
            layer.galley(bubble.min + vec2(9.0, 5.0), g, fg);
        }
        ui.ctx().request_repaint();

        if released {
            self.crepuscolo.voice_member_drag = None;
            let is_me = Some(uid) == self.store.me_id();
            if over_disc {
                if is_me {
                    self.leave_voice();
                } else if can_move_members {
                    self.api(
                        "voice-move",
                        reqwest::Method::PATCH,
                        format!("/guilds/{gid}/members/{uid}"),
                        Some(serde_json::json!({ "channel_id": serde_json::Value::Null })),
                    );
                    self.toast(format!("Disconnected {uname} from voice."), false);
                }
            } else if let Some((_, target_vc, _)) = hovered_vc {
                if is_me && !can_move_members {
                    self.join_voice(*target_vc);
                } else {
                    self.move_voice_member(gid, uid, *target_vc);
                }
            }
        }
    }

    /// Set Voice Channel Status modal (`PUT /channels/{ch}/voice-status`).
    fn voice_status_modal_ui(&mut self, ctx: &egui::Context) {
        let Some((ch, _)) = self.crepuscolo.voice_status_modal.as_ref() else { return };
        let ch = *ch;
        let t = self.theme.clone();
        let screen = ctx.screen_rect();
        let mut close = ctx.input(|i| i.key_pressed(Key::Escape));
        let mut submit = false;
        let mut clear_status = false;

        egui::Area::new(egui::Id::new("crepuscolo_vcstatus_dim"))
            .order(Order::Foreground)
            .fixed_pos(screen.min)
            .show(ctx, |ui| {
                let (_, r) = ui.allocate_exact_size(screen.size(), Sense::click());
                ui.painter().rect_filled(screen, 0.0, Color32::from_black_alpha(170));
                close |= r.clicked();
            });

        let ch_name = self
            .store
            .channels
            .get(&ch)
            .and_then(|c| c.name.clone())
            .unwrap_or_else(|| ch.0.to_string());

        egui::Area::new(egui::Id::new("crepuscolo_vcstatus_modal"))
            .order(Order::Tooltip)
            .anchor(Align2::CENTER_CENTER, vec2(0.0, 0.0))
            .show(ctx, |ui| {
                Frame::none()
                    .fill(t.surface_high)
                    .rounding(12.0)
                    .stroke(Stroke::new(1.0_f32, super::modal_border(&t)))
                    .inner_margin(22.0)
                    .show(ui, |ui| {
                        ui.set_width(440.0);
                        ui.label(bold(&format!("Voice Channel Status — {ch_name}")).size(18.0).color(t.header_primary));
                        ui.label(RichText::new("Everyone in the server sees this status under the voice channel.").size(12.5).color(t.text_muted));
                        ui.add_space(10.0);
                        if let Some((_, ref mut draft)) = self.crepuscolo.voice_status_modal {
                            let te = ui.add(TextEdit::singleline(draft).hint_text("e.g. Playing Ranked, Chilling, Watching a movie…").desired_width(f32::INFINITY));
                            if te.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                                submit = true;
                            }
                            ui.add_space(8.0);
                            ui.horizontal_wrapped(|ui| {
                                for preset in ["🎮 Gaming", "🎵 Music", "💬 Chilling", "💻 Coding", "🍿 Watch Party"] {
                                    if ui.small_button(preset).clicked() {
                                        *draft = preset.to_string();
                                    }
                                }
                            });
                        }
                        ui.add_space(14.0);
                        ui.horizontal(|ui| {
                            if ui.button("Clear Status").clicked() {
                                clear_status = true;
                            }
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if ui
                                    .add(Button::new(RichText::new("Save Status").color(Color32::WHITE)).fill(t.accent).rounding(8.0).min_size(vec2(100.0, 34.0)))
                                    .clicked()
                                {
                                    submit = true;
                                }
                                if ui.button("Cancel").clicked() {
                                    close = true;
                                }
                            });
                        });
                    });
            });

        if clear_status {
            self.api("vc-status", reqwest::Method::PUT, format!("/channels/{ch}/voice-status"), Some(serde_json::json!({ "status": "" })));
            self.store.voice_channel_status.remove(&ch);
            self.crepuscolo.voice_status_modal = None;
            self.toast("Voice channel status cleared.", false);
        } else if submit {
            let text = self
                .crepuscolo
                .voice_status_modal
                .take()
                .map(|(_, s)| s.trim().to_string())
                .unwrap_or_default();
            self.api("vc-status", reqwest::Method::PUT, format!("/channels/{ch}/voice-status"), Some(serde_json::json!({ "status": text })));
            if text.is_empty() {
                self.store.voice_channel_status.remove(&ch);
            } else {
                self.store.voice_channel_status.insert(ch, text);
            }
            self.toast("Voice channel status updated.", false);
        } else if close {
            self.crepuscolo.voice_status_modal = None;
        }
    }

    /// Save (or remove) a message in local Bookmarks ("Save for Later").
    pub fn toggle_bookmark_message(&mut self, msg: &discord::model::Message) {
        if let Some(pos) = self.crepuscolo.bookmarks.iter().position(|b| b.message_id == msg.id.0) {
            self.crepuscolo.bookmarks.remove(pos);
            self.crepuscolo.save_bookmarks(self.config_dir.as_deref());
            self.toast("Removed message from Saved for Later.", false);
            return;
        }
        let ch_info = self.store.channels.get(&msg.channel_id);
        let guild_id = ch_info.and_then(|c| c.guild_id).map(|g| g.0);
        let channel_name = ch_info
            .and_then(|c| c.name.clone())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "DM".into());
        let mut content = msg.content.clone();
        if content.trim().is_empty() && !msg.attachments.is_empty() {
            content = msg.attachments.iter().map(|a| a.url.as_str()).collect::<Vec<_>>().join(" ");
        } else if content.trim().is_empty() {
            content = msg.gist().unwrap_or_default();
        }
        self.crepuscolo.bookmarks.insert(
            0,
            SavedBookmark {
                message_id: msg.id.0,
                channel_id: msg.channel_id.0,
                guild_id,
                channel_name,
                author: msg.author.display_name().to_string(),
                timestamp: msg.timestamp.clone(),
                content,
            },
        );
        self.crepuscolo.save_bookmarks(self.config_dir.as_deref());
        self.toast("Message saved to For Later (Bookmarks)!", false);
    }

    /// Send a real Discord Voice Channel Emoji Reaction (`POST /channels/{ch}/voice-channel-effects`).
    pub fn send_voice_reaction(&mut self, emoji: &str) {
        let Some(ch) = self.voice.as_ref().filter(|v| v.connected).map(|v| v.channel) else {
            self.toast("Join a voice channel to send voice reactions.", true);
            return;
        };
        let body = serde_json::json!({
            "emoji_name": emoji,
            "animation_type": 1,
            "animation_id": 0,
        });
        self.api("vc-effect", reqwest::Method::POST, format!("/channels/{ch}/voice-channel-effects"), Some(body));
        self.record_voice_effect(ch, self.store.me_id(), emoji.to_string());
    }

    pub fn record_voice_effect(&mut self, ch: Id, uid: Option<Id>, emoji: String) {
        self.crepuscolo.voice_effects.push((ch, uid, emoji, std::time::Instant::now()));
        if self.crepuscolo.voice_effects.len() > 24 {
            self.crepuscolo.voice_effects.remove(0);
        }
    }
}
