//! Crepuscolo Bug Fixes / Releases Page & Restricted Admin Console.
//!
//! - The **Bug Fixes & Updates** page (`SettingsTab::BugFixes` + quick modal) is available to every
//!   Crepuscolo user and shows active broadcasts, fixed bugs, version releases with attached files
//!   (and SHA-256 verification), a built-in diagnostic bug reporter, and remote `feed.json` sync.
//! - The **Admin Console** (`SettingsTab::Admin` + quick modal via `Ctrl+Shift+A` or top-bar badge)
//!   is strictly restricted to one Discord account, chosen when building. Both UI visibility and every
//!   action handler enforce `is_crepuscolo_admin()`.

use crate::app::{RustCord, SettingsTab};
use crate::backend::Command;
use crate::style::{bold, overlay, Theme};
use discord::model::{channel_kind, Id, OutgoingMessage, Upload, UploadData};
use eframe::egui::{
    self, vec2, Align, Align2, Button, Color32, ComboBox, Frame, Key, Layout, Order, RichText,
    ScrollArea, Sense, Stroke, TextEdit, Ui,
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver};

/// The ONLY Discord user ID that sees and operates the Admin Console, set when
/// building (see build.rs). Builds made without one have no console.
const CREPUSCOLO_ADMIN_ID: Option<&str> = option_env!("CREPUSCOLO_ADMIN_ID");

/// Pure authorization helper (unit-tested).
fn is_owner(id: Option<Id>, owner: Option<&str>) -> bool {
    let owner = owner.and_then(|o| o.parse::<u64>().ok()).filter(|o| *o != 0);
    owner.is_some_and(|owner| id == Some(Id(owner)))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum BroadcastSeverity {
    Info,
    Update,
    Warning,
    Critical,
}

impl BroadcastSeverity {
    pub fn label(self) -> &'static str {
        match self {
            Self::Info => "INFO",
            Self::Update => "UPDATE",
            Self::Warning => "WARNING",
            Self::Critical => "CRITICAL",
        }
    }

    pub fn icon(self) -> &'static str {
        match self {
            Self::Info => "\u{2139}\u{FE0F}",
            Self::Update => "\u{1F680}",
            Self::Warning => "\u{26A0}\u{FE0F}",
            Self::Critical => "\u{1F6A8}",
        }
    }

    pub fn color(self) -> Color32 {
        match self {
            Self::Info => Color32::from_rgb(0x58, 0x65, 0xf2),
            Self::Update => Color32::from_rgb(0x23, 0xa5, 0x5a),
            Self::Warning => Color32::from_rgb(0xf0, 0xb2, 0x32),
            Self::Critical => Color32::from_rgb(0xd8, 0x3c, 0x3e),
        }
    }

    pub fn embed_color(self) -> u32 {
        match self {
            Self::Info => 0x5865F2,
            Self::Update => 0x23A55A,
            Self::Warning => 0xF0B232,
            Self::Critical => 0xD83C3E,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum BugSeverity {
    Critical,
    High,
    Normal,
    Low,
}

impl BugSeverity {
    pub fn label(self) -> &'static str {
        match self {
            Self::Critical => "Critical",
            Self::High => "High",
            Self::Normal => "Normal",
            Self::Low => "Low",
        }
    }

    pub fn color(self) -> Color32 {
        match self {
            Self::Critical => Color32::from_rgb(0xd8, 0x3c, 0x3e),
            Self::High => Color32::from_rgb(0xe6, 0x7e, 0x22),
            Self::Normal => Color32::from_rgb(0x58, 0x65, 0xf2),
            Self::Low => Color32::from_rgb(0x74, 0x7f, 0x8d),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum BugStatus {
    Fixed,
    InProgress,
    Investigating,
}

impl BugStatus {
    pub fn label(self) -> &'static str {
        match self {
            Self::Fixed => "Fixed",
            Self::InProgress => "In Progress",
            Self::Investigating => "Investigating",
        }
    }

    pub fn next(self) -> Self {
        match self {
            Self::Investigating => Self::InProgress,
            Self::InProgress => Self::Fixed,
            Self::Fixed => Self::Investigating,
        }
    }

    pub fn color(self) -> Color32 {
        match self {
            Self::Fixed => Color32::from_rgb(0x23, 0xa5, 0x5a),
            Self::InProgress => Color32::from_rgb(0xf0, 0xb2, 0x32),
            Self::Investigating => Color32::from_rgb(0x9b, 0x59, 0xb6),
        }
    }
}

pub const BUG_CATEGORIES: &[&str] = &[
    "Fixed",
    "Feature",
    "RPC",
    "Voice/Video",
    "Linux/Debian",
    "Security",
    "Performance",
    "UI",
];

pub const RELEASE_CHANNELS: &[&str] = &["Stable", "Beta", "Hotfix", "Nightly"];

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct AttachedFileMeta {
    pub filename: String,
    pub size_bytes: u64,
    pub sha256: String,
    #[serde(default)]
    pub local_path: Option<String>,
    #[serde(default)]
    pub download_url: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct BroadcastItem {
    pub id: u64,
    pub title: String,
    pub message: String,
    pub severity: BroadcastSeverity,
    pub active: bool,
    pub show_banner: bool,
    pub created_at: String,
    pub author: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct BugFixItem {
    pub id: u64,
    pub title: String,
    pub description: String,
    pub version: String,
    pub category: String,
    pub severity: BugSeverity,
    pub status: BugStatus,
    #[serde(default)]
    pub component: String,
    #[serde(default)]
    pub pinned: bool,
    #[serde(default)]
    pub attachment: Option<AttachedFileMeta>,
    pub created_at: String,
    pub author: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ReleaseItem {
    pub id: u64,
    pub version: String,
    pub title: String,
    pub channel: String,
    pub notes: String,
    #[serde(default)]
    pub download_url: String,
    #[serde(default)]
    pub attachments: Vec<AttachedFileMeta>,
    pub created_at: String,
    pub author: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct CrepuscoloFeed {
    pub schema_version: u32,
    pub broadcasts: Vec<BroadcastItem>,
    pub bug_fixes: Vec<BugFixItem>,
    pub releases: Vec<ReleaseItem>,
}

impl Default for CrepuscoloFeed {
    fn default() -> Self {
        Self::seeded_default()
    }
}

impl CrepuscoloFeed {
    /// Pre-seeded changelog & bug fixes shipped with Crepuscolo 0.4.43 Linux.
    pub fn seeded_default() -> Self {
        Self {
            schema_version: 1,
            broadcasts: Vec::new(),
            bug_fixes: vec![
                BugFixItem {
                    id: 1001,
                    title: "Fixed Discord RPC (IPC Socket + Gateway Presence + Own Profile)".into(),
                    description: "Resolved READY presence overwrite that cleared RPC right after login, added in-memory base presence for Token Login sessions, added Store::set_own_presence so your own profile shows active RPC, accepted numeric client_id in IPC handshakes, and created automatic symlinks for Steam/Proton/Wine/Flatpak/Snap.".into(),
                    version: "0.4.43".into(),
                    category: "RPC".into(),
                    severity: BugSeverity::Critical,
                    status: BugStatus::Fixed,
                    component: "rpc.rs / backend.rs / store.rs".into(),
                    pinned: true,
                    attachment: None,
                    created_at: "2026-12-09 20:20".into(),
                    author: "Crepuscolo Admin".into(),
                },
                BugFixItem {
                    id: 1002,
                    title: "Voice Member Drag-and-Drop, Move To Submenu, VC Status & Animated Reactions".into(),
                    description: "Added modern Discord drag-and-drop moving of voice participants between voice channels (plus bottom Disconnect drop zone), Move To context submenu, live Voice Channel Status editing (VOICE_CHANNEL_STATUS_UPDATE), and floating animated Voice Emoji Reactions (VOICE_CHANNEL_EFFECT_SEND).".into(),
                    version: "0.4.43".into(),
                    category: "Feature".into(),
                    severity: BugSeverity::High,
                    status: BugStatus::Fixed,
                    component: "sidebar.rs / call.rs / moderation.rs".into(),
                    pinned: true,
                    attachment: None,
                    created_at: "2026-12-09 20:20".into(),
                    author: "Crepuscolo Admin".into(),
                },
                BugFixItem {
                    id: 1003,
                    title: "Native Linux Inline Video Player (GStreamer Video + Audio)".into(),
                    description: "Replaced the Windows-only stub with native Linux inline video and audio playback via gst-launch-1.0 and gst-discoverer-1.0 with aspect scaling, pause, mute, seek/replay, and clean process cleanup on close.".into(),
                    version: "0.4.43".into(),
                    category: "Voice/Video".into(),
                    severity: BugSeverity::High,
                    status: BugStatus::Fixed,
                    component: "video_player.rs".into(),
                    pinned: false,
                    attachment: None,
                    created_at: "2026-12-09 20:20".into(),
                    author: "Crepuscolo Admin".into(),
                },
                BugFixItem {
                    id: 1004,
                    title: "X11 RandR Monitor Cache & Wayland VRR Caps Negotiation Fix".into(),
                    description: "Cached X11 RandR monitor geometry for 2 seconds instead of querying IPC 60 times/sec during screen sharing, and removed rigid videorate/framerate caps on Wayland PipeWire so VRR and fractional-Hz monitors never stall.".into(),
                    version: "0.4.43".into(),
                    category: "Performance".into(),
                    severity: BugSeverity::High,
                    status: BugStatus::Fixed,
                    component: "capture_linux.rs".into(),
                    pinned: false,
                    attachment: None,
                    created_at: "2026-12-09 20:20".into(),
                    author: "Crepuscolo Admin".into(),
                },
                BugFixItem {
                    id: 1005,
                    title: "Debian Desktop Audio Loopback Auto-Fallback & X11 PTT Reconnect + F13-F24".into(),
                    description: "Added 80ms health check before committing to pw-cat so PulseAudio-only Debian systems seamlessly fall back to parec/pulsesrc. Push-to-Talk now auto-reconnects if X11/XWayland resets and supports F13-F24.".into(),
                    version: "0.4.43".into(),
                    category: "Linux/Debian".into(),
                    severity: BugSeverity::Normal,
                    status: BugStatus::Fixed,
                    component: "audio_linux.rs / hotkey.rs".into(),
                    pinned: false,
                    attachment: None,
                    created_at: "2026-12-09 20:20".into(),
                    author: "Crepuscolo Admin".into(),
                },
                BugFixItem {
                    id: 1006,
                    title: "Saved for Later (Bookmarks), Markdown Shortcuts & Top-Bar Overflow Guard".into(),
                    description: "Added right-click Save for Later bookmarks with Jump/Search modal, Ctrl+B/I/U/E and Ctrl+Shift+S Markdown composer shortcuts, and a top-right bar overflow guard so quick buttons never collide on narrow windows.".into(),
                    version: "0.4.43".into(),
                    category: "UI".into(),
                    severity: BugSeverity::Normal,
                    status: BugStatus::Fixed,
                    component: "chat.rs / crepuscolo.rs".into(),
                    pinned: false,
                    attachment: None,
                    created_at: "2026-12-09 20:20".into(),
                    author: "Crepuscolo Admin".into(),
                },
            ],
            releases: vec![ReleaseItem {
                id: 2004,
                version: "0.6.0".into(),
                title: "Crepuscolo 0.6.0 — A new look".into(),
                channel: "Stable".into(),
                notes: "- One frame around one page, and red only where it means something\n- One Tools button instead of the row of icons\n- A shorter message box: +, microphone and smiley".into(),
                download_url: "https://github.com/crepuscolohh/crepuscolo/releases/tag/v0.6.0".into(),
                attachments: Vec::new(),
                created_at: "2026-12-29 15:00".into(),
                author: "Crepuscolo Admin".into(),
            }, ReleaseItem {
                id: 2003,
                version: "0.5.1".into(),
                title: "Crepuscolo 0.5.1 — A warning before you log in".into(),
                channel: "Stable".into(),
                notes: "- A warning about account suspensions before Discord's login page opens, and what to do if it happens\n- Fewer requests to Discord: at startup, on hover, when opening a channel and when marking it read\n- Nothing more is sent once Discord has refused a login".into(),
                download_url: "https://github.com/crepuscolohh/crepuscolo/releases/tag/v0.5.1".into(),
                attachments: Vec::new(),
                created_at: "2026-12-29 12:00".into(),
                author: "Crepuscolo Admin".into(),
            }, ReleaseItem {
                id: 2002,
                version: "0.5.0".into(),
                title: "Crepuscolo 0.5.0 — Linux and Windows".into(),
                channel: "Stable".into(),
                notes: "- One accent colour, icon-only title bar tools and animations throughout\n- Inbox, events, onboarding, Discover, stage channels, voice messages and drafts\n- \"Play Sounds in My Voice\" for the soundboard\n- Windows installer".into(),
                download_url: "https://github.com/crepuscolohh/crepuscolo/releases/tag/v0.5.0".into(),
                attachments: Vec::new(),
                created_at: "2026-12-29 12:00".into(),
                author: "Crepuscolo Admin".into(),
            }, ReleaseItem {
                id: 2001,
                version: "0.4.43".into(),
                title: "Crepuscolo 0.4.43 — Native Linux / Debian Edition".into(),
                channel: "Stable".into(),
                notes: "- Native Linux/Debian screen sharing (X11 RandR+XFixes & Wayland PipeWire Portal + desktop audio + V4L2 webcam)\n- Fixed Discord RPC IPC + Custom Rich Presence Studio (Streaming, Buttons, Images, Steam/Proton symlinks)\n- Voice member drag-and-drop, Move To submenu, VC Status & floating animated Voice Reactions\n- Native Linux GStreamer inline video playback\n- Saved for Later bookmarks, Markdown shortcuts & 60 built-in plugins\n- Bug Fixes & Updates hub + Restricted Admin Console".into(),
                download_url: String::new(),
                attachments: Vec::new(),
                created_at: "2026-12-09 20:24".into(),
                author: "Crepuscolo Admin".into(),
            }],
        }
    }

    pub fn load(config_dir: Option<&Path>) -> Self {
        config_dir
            .and_then(|d| std::fs::read_to_string(d.join("feed.json")).ok())
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_else(Self::seeded_default)
    }

    pub fn save(&self, config_dir: Option<&Path>) {
        let Some(dir) = config_dir else { return };
        let _ = std::fs::create_dir_all(dir);
        if let Ok(json) = serde_json::to_string_pretty(self) {
            let _ = std::fs::write(dir.join("feed.json"), json);
        }
    }

    /// Merge items from a remote `feed.json` without duplicating existing IDs. Returns count of added items.
    pub fn merge_remote(&mut self, remote: CrepuscoloFeed) -> usize {
        let mut added = 0usize;
        for b in remote.broadcasts.into_iter().rev() {
            if !self.broadcasts.iter().any(|x| x.id == b.id) {
                self.broadcasts.insert(0, b);
                added += 1;
            }
        }
        for bf in remote.bug_fixes.into_iter().rev() {
            if !self.bug_fixes.iter().any(|x| x.id == bf.id) {
                self.bug_fixes.insert(0, bf);
                added += 1;
            }
        }
        for r in remote.releases.into_iter().rev() {
            if !self.releases.iter().any(|x| x.id == r.id) {
                self.releases.insert(0, r);
                added += 1;
            }
        }
        added
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct AdminConfig {
    pub default_channel_id: String,
    pub bug_report_channel_id: String,
    pub webhook_url: String,
    pub remote_feed_url: String,
    pub dismissed_broadcasts: Vec<u64>,
}

impl AdminConfig {
    pub fn load(config_dir: Option<&Path>) -> Self {
        let mut cfg: Self = config_dir
            .and_then(|d| std::fs::read_to_string(d.join("admin_config.json")).ok())
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default();
        if cfg.remote_feed_url.is_empty() {
            if let Ok(env_url) = std::env::var("CREPUSCOLO_FEED_URL") {
                cfg.remote_feed_url = env_url.trim().to_string();
            }
        }
        cfg
    }

    pub fn save(&self, config_dir: Option<&Path>) {
        let Some(dir) = config_dir else { return };
        let _ = std::fs::create_dir_all(dir);
        if let Ok(json) = serde_json::to_string_pretty(self) {
            let _ = std::fs::write(dir.join("admin_config.json"), json);
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct AdminAuditEntry {
    pub timestamp: String,
    pub action: String,
    pub details: String,
}

fn load_audit(config_dir: Option<&Path>) -> Vec<AdminAuditEntry> {
    config_dir
        .and_then(|d| std::fs::read_to_string(d.join("admin_audit.json")).ok())
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

fn save_audit(entries: &[AdminAuditEntry], config_dir: Option<&Path>) {
    let Some(dir) = config_dir else { return };
    let _ = std::fs::create_dir_all(dir);
    if let Ok(json) = serde_json::to_string_pretty(entries) {
        let _ = std::fs::write(dir.join("admin_audit.json"), json);
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BugFixesFilter {
    All,
    BugFixes,
    Releases,
    Broadcasts,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AdminTab {
    Broadcast,
    BugFix,
    Release,
    ServerTools,
    SystemControl,
    AuditLog,
}

enum AdminAsyncResult {
    WebhookDone(Result<String, String>),
    FeedSynced(Result<CrepuscoloFeed, String>),
}

pub struct AdminState {
    /// Floating Bug Fixes & Updates modal (for quick top-bar access).
    pub bug_fixes_open: bool,
    pub bug_fixes_filter: BugFixesFilter,
    pub bug_fixes_category: String,
    pub bug_fixes_search: String,
    pub bug_fixes_unread: bool,
    /// User Bug Reporter form (on Bug Fixes page).
    pub report_title: String,
    pub report_body: String,
    pub report_include_diag: bool,

    /// Restricted Admin Console modal & tab (ONLY usable when `is_crepuscolo_admin()`).
    pub modal_open: bool,
    pub tab: AdminTab,

    /// Persisted feed, config, and audit log.
    pub feed: CrepuscoloFeed,
    pub config: AdminConfig,
    pub audit: Vec<AdminAuditEntry>,
    pub audit_search: String,

    // --- Broadcast form ---
    pub bc_title: String,
    pub bc_message: String,
    pub bc_severity: BroadcastSeverity,
    pub bc_show_banner: bool,
    pub bc_mention: String, // "", "@here", "@everyone"
    pub bc_post_active_ch: bool,
    pub bc_post_webhook: bool,
    pub bc_post_selected_chs: bool,
    pub bc_selected_channels: HashSet<Id>,
    pub bc_channel_search: String,

    // --- BugFix form ---
    pub bf_title: String,
    pub bf_desc: String,
    pub bf_version: String,
    pub bf_category: String,
    pub bf_severity: BugSeverity,
    pub bf_status: BugStatus,
    pub bf_component: String,
    pub bf_pinned: bool,
    pub bf_attachment: Option<PathBuf>,
    pub bf_post_channel: bool,
    pub bf_post_webhook: bool,

    // --- New Version Release form ---
    pub rel_version: String,
    pub rel_title: String,
    pub rel_channel: String,
    pub rel_notes: String,
    pub rel_download_url: String,
    pub rel_attachments: Vec<AttachedFileMeta>,
    pub rel_also_banner: bool,
    pub rel_mention: String,
    pub rel_post_channel: bool,
    pub rel_post_webhook: bool,
    pub rel_post_multi: bool,

    // --- Server & Voice Power Tools ---
    pub purge_count: usize,
    pub purge_mine_only: bool,
    pub purge_confirm: bool,
    pub lockdown_reason: String,
    pub vc_target_id: Option<Id>,
    pub vc_status_draft: String,
    pub quick_embed_title: String,
    pub quick_embed_body: String,
    pub quick_embed_file: Option<PathBuf>,

    // --- System Control ---
    pub show_webhook_secret: bool,
    pub sync_busy: bool,

    async_rx: Option<Receiver<AdminAsyncResult>>,
}

impl AdminState {
    pub fn load(config_dir: Option<&Path>) -> Self {
        Self {
            bug_fixes_open: false,
            bug_fixes_filter: BugFixesFilter::All,
            bug_fixes_category: "All".into(),
            bug_fixes_search: String::new(),
            bug_fixes_unread: false,
            report_title: String::new(),
            report_body: String::new(),
            report_include_diag: true,

            modal_open: false,
            tab: AdminTab::Broadcast,

            feed: CrepuscoloFeed::load(config_dir),
            config: AdminConfig::load(config_dir),
            audit: load_audit(config_dir),
            audit_search: String::new(),

            bc_title: String::new(),
            bc_message: String::new(),
            bc_severity: BroadcastSeverity::Update,
            bc_show_banner: true,
            bc_mention: String::new(),
            bc_post_active_ch: false,
            bc_post_webhook: false,
            bc_post_selected_chs: false,
            bc_selected_channels: HashSet::new(),
            bc_channel_search: String::new(),

            bf_title: String::new(),
            bf_desc: String::new(),
            bf_version: env!("CARGO_PKG_VERSION").into(),
            bf_category: "Fixed".into(),
            bf_severity: BugSeverity::Normal,
            bf_status: BugStatus::Fixed,
            bf_component: String::new(),
            bf_pinned: false,
            bf_attachment: None,
            bf_post_channel: true,
            bf_post_webhook: false,

            rel_version: env!("CARGO_PKG_VERSION").into(),
            rel_title: String::new(),
            rel_channel: "Stable".into(),
            rel_notes: "- ".into(),
            rel_download_url: String::new(),
            rel_attachments: Vec::new(),
            rel_also_banner: true,
            rel_mention: String::new(),
            rel_post_channel: true,
            rel_post_webhook: false,
            rel_post_multi: false,

            purge_count: 10,
            purge_mine_only: false,
            purge_confirm: false,
            lockdown_reason: "Channel temporarily locked by Admin.".into(),
            vc_target_id: None,
            vc_status_draft: String::new(),
            quick_embed_title: String::new(),
            quick_embed_body: String::new(),
            quick_embed_file: None,

            show_webhook_secret: false,
            sync_busy: false,
            async_rx: None,
        }
    }
}

/// Format bytes in human-readable form (`1.42 MB`, `445 KB`, etc.).
pub fn format_bytes(n: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = 1024.0 * 1024.0;
    const GB: f64 = 1024.0 * 1024.0 * 1024.0;
    let f = n as f64;
    if f >= GB {
        format!("{:.2} GB", f / GB)
    } else if f >= MB {
        format!("{:.2} MB", f / MB)
    } else if f >= KB {
        format!("{:.1} KB", f / KB)
    } else {
        format!("{n} B")
    }
}

/// Compute SHA-256 hex digest of a file on disk without loading it all into RAM.
pub fn file_sha256(path: &Path) -> Result<(u64, String), String> {
    use std::io::Read;
    let mut f = std::fs::File::open(path).map_err(|e| format!("Cannot read file: {e}"))?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 64 * 1024];
    let mut total = 0u64;
    loop {
        let n = f.read(&mut buf).map_err(|e| format!("Read error: {e}"))?;
        if n == 0 {
            break;
        }
        total += n as u64;
        hasher.update(&buf[..n]);
    }
    let hex: String = hasher.finalize().iter().map(|b| format!("{b:02x}")).collect();
    Ok((total, hex))
}

fn inspect_attachment(path: &Path) -> Result<AttachedFileMeta, String> {
    let filename = path
        .file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .filter(|s| !s.is_empty())
        .ok_or_else(|| "Invalid filename".to_string())?;
    let (size_bytes, sha256) = file_sha256(path)?;
    Ok(AttachedFileMeta {
        filename,
        size_bytes,
        sha256,
        local_path: Some(path.to_string_lossy().into_owned()),
        download_url: None,
    })
}

fn next_feed_id() -> u64 {
    let ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(1, |d| d.as_millis() as u64);
    let r = (rand::random::<u16>() as u64) & 0x0FFF;
    (ms << 12) | r
}

fn now_display() -> String {
    chrono::Local::now().format("%Y-%m-%d %H:%M").to_string()
}

fn now_ms_u64() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64)
}

fn make_nonce() -> String {
    static SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    let n = SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed) & 0xFFF;
    Id(Id::from_timestamp_ms(now_ms_u64()).0 | n).to_string()
}

pub fn format_release_markdown(rel: &ReleaseItem, mention: &str) -> String {
    let mut out = String::new();
    if !mention.trim().is_empty() {
        out.push_str(mention.trim());
        out.push('\n');
    }
    out.push_str(&format!(
        "## \u{1F680} Crepuscolo v{} — {} `[{}]`\n",
        rel.version,
        if rel.title.trim().is_empty() { "New Release" } else { rel.title.trim() },
        rel.channel
    ));
    if !rel.notes.trim().is_empty() {
        out.push('\n');
        out.push_str(rel.notes.trim());
        out.push('\n');
    }
    if !rel.download_url.trim().is_empty() {
        out.push_str(&format!("\n\u{1F517} **Download:** {}\n", rel.download_url.trim()));
    }
    if !rel.attachments.is_empty() {
        out.push_str("\n\u{1F4CE} **Attached Files (SHA-256):**\n");
        for a in &rel.attachments {
            let short_hash: String = a.sha256.chars().take(16).collect();
            out.push_str(&format!(
                "- `{}` ({}) — `{}…`\n",
                a.filename,
                format_bytes(a.size_bytes),
                short_hash
            ));
        }
    }
    out.push_str(&format!("\n*Published via Crepuscolo Admin · {}*", rel.created_at));
    out
}

pub fn format_bugfix_markdown(bf: &BugFixItem) -> String {
    let mut out = format!(
        "### \u{1F41B} Bug Fix [{} · {} · v{}] — {}\n",
        bf.status.label(),
        bf.severity.label(),
        bf.version,
        bf.title
    );
    if !bf.component.trim().is_empty() {
        out.push_str(&format!("**Component:** `{}` | **Category:** `{}`\n", bf.component.trim(), bf.category));
    } else {
        out.push_str(&format!("**Category:** `{}`\n", bf.category));
    }
    if !bf.description.trim().is_empty() {
        out.push('\n');
        out.push_str(bf.description.trim());
        out.push('\n');
    }
    out.push_str(&format!("\n*Crepuscolo Changelog · {}*", bf.created_at));
    out
}

pub fn format_broadcast_markdown(bc: &BroadcastItem, mention: &str) -> String {
    let mut out = String::new();
    if !mention.trim().is_empty() {
        out.push_str(mention.trim());
        out.push('\n');
    }
    out.push_str(&format!(
        "## {} [{}] {}\n\n{}\n\n*Crepuscolo Broadcast · {}*",
        bc.severity.icon(),
        bc.severity.label(),
        bc.title,
        bc.message,
        bc.created_at
    ));
    out
}

fn allowed_feed_url(url: &str) -> bool {
    let Ok(u) = url::Url::parse(url) else { return false };
    if !u.username().is_empty() || u.password().is_some() {
        return false;
    }
    match u.scheme() {
        "https" => u.host().is_some(),
        "http" => matches!(u.host_str(), Some("127.0.0.1" | "localhost")),
        _ => false,
    }
}

fn allowed_webhook_url(url: &str) -> bool {
    let Ok(u) = url::Url::parse(url) else { return false };
    u.scheme() == "https"
        && matches!(
            u.host_str(),
            Some("discord.com" | "canary.discord.com" | "ptb.discord.com" | "discordapp.com")
        )
        && u.path().starts_with("/api/webhooks/")
}

impl RustCord {
    /// Strict check: ONLY the account this build was made for is Crepuscolo Admin.
    #[inline]
    pub fn is_crepuscolo_admin(&self) -> bool {
        is_owner(self.store.me_id(), CREPUSCOLO_ADMIN_ID)
    }

    /// Close admin surfaces whenever logging out or switching away from the admin account.
    pub fn reset_admin_access_guard(&mut self) {
        if !self.is_crepuscolo_admin() {
            self.admin.modal_open = false;
            if self.settings_tab == SettingsTab::Admin {
                self.settings_tab = SettingsTab::Account;
            }
        }
    }

    fn record_admin_audit(&mut self, action: impl Into<String>, details: impl Into<String>) {
        if !self.is_crepuscolo_admin() {
            return;
        }
        self.admin.audit.insert(
            0,
            AdminAuditEntry {
                timestamp: now_display(),
                action: action.into(),
                details: details.into(),
            },
        );
        if self.admin.audit.len() > 300 {
            self.admin.audit.truncate(300);
        }
        save_audit(&self.admin.audit, self.config_dir.as_deref());
    }

    /// Poll background webhook deliveries and remote `feed.json` sync results.
    pub fn poll_admin_tasks(&mut self) {
        self.reset_admin_access_guard();
        let mut results = Vec::new();
        let mut disconnected = false;
        if let Some(rx) = &self.admin.async_rx {
            loop {
                match rx.try_recv() {
                    Ok(r) => results.push(r),
                    Err(mpsc::TryRecvError::Empty) => break,
                    Err(mpsc::TryRecvError::Disconnected) => {
                        disconnected = true;
                        break;
                    }
                }
            }
        }
        if disconnected {
            self.admin.async_rx = None;
            self.admin.sync_busy = false;
        }
        for res in results {
            match res {
                AdminAsyncResult::WebhookDone(Ok(msg)) => {
                    self.toast(msg, false);
                }
                AdminAsyncResult::WebhookDone(Err(e)) => {
                    self.toast(format!("Webhook error: {e}"), true);
                }
                AdminAsyncResult::FeedSynced(Ok(remote)) => {
                    self.admin.sync_busy = false;
                    let added = self.admin.feed.merge_remote(remote);
                    self.admin.feed.save(self.config_dir.as_deref());
                    if added > 0 {
                        self.admin.bug_fixes_unread = true;
                        self.toast(format!("Synced {added} new update(s) into Bug Fixes & Updates!"), false);
                    } else {
                        self.toast("Bug Fixes & Updates feed is already up to date.", false);
                    }
                }
                AdminAsyncResult::FeedSynced(Err(e)) => {
                    self.admin.sync_busy = false;
                    self.toast(format!("Feed sync failed: {e}"), true);
                }
            }
        }
    }

    fn spawn_webhook_post(
        &mut self,
        webhook_url: String,
        content: String,
        embed: serde_json::Value,
        files: Vec<PathBuf>,
    ) {
        if !self.is_crepuscolo_admin() {
            return;
        }
        if !allowed_webhook_url(&webhook_url) {
            self.toast("Invalid Discord Webhook URL (must be https://discord.com/api/webhooks/...).", true);
            return;
        }
        let (tx, rx) = mpsc::channel();
        self.admin.async_rx = Some(rx);
        let ctx = self.ctx.clone();
        let _ = std::thread::Builder::new().name("crepuscolo-admin-wh".into()).spawn(move || {
            let rt = match tokio::runtime::Builder::new_current_thread().enable_all().build() {
                Ok(rt) => rt,
                Err(e) => {
                    let _ = tx.send(AdminAsyncResult::WebhookDone(Err(e.to_string())));
                    ctx.request_repaint();
                    return;
                }
            };
            let result = rt.block_on(async move {
                let client = reqwest::Client::builder()
                    .timeout(std::time::Duration::from_secs(120))
                    .build()
                    .map_err(|e| e.to_string())?;
                let payload = serde_json::json!({
                    "username": "Crepuscolo Admin",
                    "content": content,
                    "embeds": [embed],
                });
                let resp = if files.is_empty() {
                    client
                        .post(&webhook_url)
                        .json(&payload)
                        .send()
                        .await
                        .map_err(|e| e.to_string())?
                } else {
                    let mut form = reqwest::multipart::Form::new()
                        .text("payload_json", payload.to_string());
                    for (idx, path) in files.iter().enumerate() {
                        let fname = path
                            .file_name()
                            .map(|s| s.to_string_lossy().into_owned())
                            .unwrap_or_else(|| format!("attachment-{idx}"));
                        let bytes = std::fs::read(path).map_err(|e| format!("Failed reading {fname}: {e}"))?;
                        let part = reqwest::multipart::Part::bytes(bytes).file_name(fname);
                        form = form.part(format!("files[{idx}]"), part);
                    }
                    client
                        .post(&webhook_url)
                        .multipart(form)
                        .send()
                        .await
                        .map_err(|e| e.to_string())?
                };
                if resp.status().is_success() {
                    Ok("Published to Discord Webhook!".to_string())
                } else {
                    let code = resp.status();
                    let body = resp.text().await.unwrap_or_default();
                    Err(format!("HTTP {code}: {}", body.chars().take(160).collect::<String>()))
                }
            });
            let _ = tx.send(AdminAsyncResult::WebhookDone(result));
            ctx.request_repaint();
        });
    }

    pub fn sync_remote_feed(&mut self) {
        let url = self.admin.config.remote_feed_url.trim().to_string();
        if url.is_empty() {
            self.toast("No remote feed URL configured (local feed is active).", false);
            return;
        }
        if !allowed_feed_url(&url) {
            self.toast("Remote feed URL must use https:// (or localhost).", true);
            return;
        }
        self.admin.sync_busy = true;
        let (tx, rx) = mpsc::channel();
        self.admin.async_rx = Some(rx);
        let ctx = self.ctx.clone();
        let _ = std::thread::Builder::new().name("crepuscolo-feed-sync".into()).spawn(move || {
            let rt = match tokio::runtime::Builder::new_current_thread().enable_all().build() {
                Ok(rt) => rt,
                Err(e) => {
                    let _ = tx.send(AdminAsyncResult::FeedSynced(Err(e.to_string())));
                    ctx.request_repaint();
                    return;
                }
            };
            let result = rt.block_on(async move {
                let client = reqwest::Client::builder()
                    .timeout(std::time::Duration::from_secs(20))
                    .build()
                    .map_err(|e| e.to_string())?;
                let resp = client.get(&url).send().await.map_err(|e| e.to_string())?;
                if !resp.status().is_success() {
                    return Err(format!("HTTP {}", resp.status()));
                }
                let text = resp.text().await.map_err(|e| e.to_string())?;
                if text.len() > 2 * 1024 * 1024 {
                    return Err("Remote feed exceeds 2 MB safety limit".into());
                }
                serde_json::from_str::<CrepuscoloFeed>(&text).map_err(|e| format!("Invalid feed JSON: {e}"))
            });
            let _ = tx.send(AdminAsyncResult::FeedSynced(result));
            ctx.request_repaint();
        });
    }

    /// Resolve a target Discord channel: configured default channel ID if valid, else current open channel.
    fn admin_target_channel(&self) -> Option<Id> {
        self.admin
            .config
            .default_channel_id
            .trim()
            .parse::<u64>()
            .ok()
            .filter(|&n| n > 0)
            .map(Id)
            .or(self.current_channel)
    }

    fn send_admin_discord_message(&mut self, channel: Id, content: String, file_paths: &[PathBuf]) {
        if !self.is_crepuscolo_admin() {
            return;
        }
        let uploads: Vec<Upload> = file_paths
            .iter()
            .filter_map(|p| {
                if !p.is_file() {
                    return None;
                }
                let filename = p.file_name()?.to_string_lossy().into_owned();
                Some(Upload { filename, data: UploadData::Disk(p.clone()), voice: None })
            })
            .collect();
        let out = OutgoingMessage {
            channel_id: channel,
            content,
            nonce: make_nonce(),
            uploads,
            ..Default::default()
        };
        self.backend.send(Command::Send(out));
    }

    // -------------------------------------------------------------------------
    // Live Broadcast Top Banner (visible to all users whenever active)
    // -------------------------------------------------------------------------

    pub fn crepuscolo_broadcast_banner(&mut self, ctx: &egui::Context) {
        if self.screen != crate::app::Screen::Main {
            return;
        }
        let active = self
            .admin
            .feed
            .broadcasts
            .iter()
            .find(|b| b.active && b.show_banner && !self.admin.config.dismissed_broadcasts.contains(&b.id))
            .cloned();
        let Some(bc) = active else { return };

        let accent = bc.severity.color();
        let bg = accent.gamma_multiply(0.24).lerp_to_gamma(Color32::from_rgb(20, 21, 26), 0.45);
        let mut dismiss = false;
        let mut open_fixes = false;

        egui::TopBottomPanel::top("crepuscolo_broadcast_banner")
            .exact_height(34.0)
            .frame(
                Frame::none()
                    .fill(bg)
                    .inner_margin(egui::Margin::symmetric(12.0, 5.0))
                    .stroke(Stroke::new(1.0_f32, accent.gamma_multiply(0.55))),
            )
            .show(ctx, |ui| {
                ui.horizontal_centered(|ui| {
                    Frame::none()
                        .fill(accent)
                        .rounding(4.0)
                        .inner_margin(egui::Margin::symmetric(6.0, 1.0))
                        .show(ui, |ui| {
                            ui.label(bold(&format!("{} {}", bc.severity.icon(), bc.severity.label())).size(10.5).color(Color32::WHITE));
                        });
                    ui.add_space(6.0);
                    ui.label(bold(&bc.title).size(13.0).color(Color32::WHITE));
                    let preview: String = bc.message.replace('\n', " ").chars().take(120).collect();
                    if !preview.is_empty() {
                        ui.label(RichText::new("—").color(Color32::from_gray(190)));
                        ui.label(RichText::new(preview).size(12.5).color(Color32::from_gray(230)));
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui
                            .add(Button::new(RichText::new("\u{2715}").size(12.0).color(Color32::WHITE)).fill(Color32::TRANSPARENT))
                            .on_hover_text("Dismiss broadcast")
                            .clicked()
                        {
                            dismiss = true;
                        }
                        if ui
                            .add(Button::new(RichText::new("Bug Fixes & Updates").size(11.5).color(Color32::WHITE)).fill(accent).rounding(5.0))
                            .clicked()
                        {
                            open_fixes = true;
                        }
                    });
                });
            });

        if dismiss {
            self.admin.config.dismissed_broadcasts.push(bc.id);
            self.admin.config.save(self.config_dir.as_deref());
        }
        if open_fixes {
            self.admin.bug_fixes_open = true;
            self.admin.bug_fixes_unread = false;
        }
    }

    // -------------------------------------------------------------------------
    // Floating overlays (Bug Fixes quick modal + Restricted Admin Console modal)
    // -------------------------------------------------------------------------

    pub fn admin_overlays(&mut self, ctx: &egui::Context) {
        // Shortcut Ctrl+Shift+A opens Admin Console ONLY for the admin account.
        if self.is_crepuscolo_admin()
            && ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND | egui::Modifiers::SHIFT, Key::A))
        {
            self.admin.modal_open = !self.admin.modal_open;
        }
        self.bug_fixes_modal_ui(ctx);
        if self.is_crepuscolo_admin() {
            self.admin_modal_ui(ctx);
        } else {
            self.admin.modal_open = false;
        }
    }

    fn bug_fixes_modal_ui(&mut self, ctx: &egui::Context) {
        if !self.admin.bug_fixes_open {
            return;
        }
        let t = self.theme.clone();
        let screen = ctx.screen_rect();
        let mut close = ctx.input(|i| i.key_pressed(Key::Escape));

        egui::Area::new(egui::Id::new("crepuscolo_bf_dim"))
            .order(Order::Foreground)
            .fixed_pos(screen.min)
            .show(ctx, |ui| {
                let (_, r) = ui.allocate_exact_size(screen.size(), Sense::click());
                ui.painter().rect_filled(screen, 0.0, Color32::from_black_alpha(175));
                close |= r.clicked();
            });

        let w = (screen.width() - 80.0).clamp(520.0, 820.0);
        let h = (screen.height() - 90.0).clamp(440.0, 680.0);
        egui::Area::new(egui::Id::new("crepuscolo_bf_modal"))
            .order(Order::Tooltip)
            .anchor(Align2::CENTER_CENTER, vec2(0.0, 0.0))
            .show(ctx, |ui| {
                Frame::none()
                    .fill(t.surface_high)
                    .rounding(12.0)
                    .stroke(Stroke::new(1.0_f32, super::modal_border(&t)))
                    .inner_margin(20.0)
                    .show(ui, |ui| {
                        ui.set_width(w);
                        ui.set_max_height(h);
                        ui.horizontal(|ui| {
                            ui.label(bold("\u{1F41B} Crepuscolo Bug Fixes & Updates").size(19.0).color(t.header_primary));
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if ui.button("Close").clicked() {
                                    close = true;
                                }
                            });
                        });
                        ui.add_space(6.0);
                        ScrollArea::vertical().id_salt("bf_modal_scroll").max_height(h - 52.0).show(ui, |ui| {
                            self.bug_fixes_tab(ui, &t);
                        });
                    });
            });

        if close {
            self.admin.bug_fixes_open = false;
        }
    }

    fn admin_modal_ui(&mut self, ctx: &egui::Context) {
        if !self.is_crepuscolo_admin() || !self.admin.modal_open {
            return;
        }
        let t = self.theme.clone();
        let screen = ctx.screen_rect();
        let mut close = ctx.input(|i| i.key_pressed(Key::Escape));

        egui::Area::new(egui::Id::new("crepuscolo_admin_dim"))
            .order(Order::Foreground)
            .fixed_pos(screen.min)
            .show(ctx, |ui| {
                let (_, r) = ui.allocate_exact_size(screen.size(), Sense::click());
                ui.painter().rect_filled(screen, 0.0, Color32::from_black_alpha(180));
                close |= r.clicked();
            });

        let w = (screen.width() - 64.0).clamp(580.0, 900.0);
        let h = (screen.height() - 76.0).clamp(480.0, 720.0);
        egui::Area::new(egui::Id::new("crepuscolo_admin_modal"))
            .order(Order::Tooltip)
            .anchor(Align2::CENTER_CENTER, vec2(0.0, 0.0))
            .show(ctx, |ui| {
                Frame::none()
                    .fill(t.surface_high)
                    .rounding(12.0)
                    .stroke(Stroke::new(1.5_f32, Color32::from_rgb(0xd8, 0x3c, 0x3e)))
                    .inner_margin(20.0)
                    .show(ui, |ui| {
                        ui.set_width(w);
                        ui.set_max_height(h);
                        ui.horizontal(|ui| {
                            ui.label(bold("\u{1F451} Crepuscolo Admin Console").size(19.0).color(t.header_primary));
                            Frame::none()
                                .fill(Color32::from_rgb(0xd8, 0x3c, 0x3e))
                                .rounding(5.0)
                                .inner_margin(egui::Margin::symmetric(7.0, 2.0))
                                .show(ui, |ui| {
                                    ui.label(bold("OWNER ONLY").size(10.0).color(Color32::WHITE));
                                });
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if ui.button("Close").clicked() {
                                    close = true;
                                }
                            });
                        });
                        ui.add_space(6.0);
                        ScrollArea::vertical().id_salt("admin_modal_scroll").max_height(h - 52.0).show(ui, |ui| {
                            self.admin_tab(ui, &t);
                        });
                    });
            });

        if close {
            self.admin.modal_open = false;
        }
    }

    // =========================================================================
    // PUBLIC PAGE: BUG FIXES, RELEASES & BROADCASTS (SettingsTab::BugFixes)
    // =========================================================================

    pub fn bug_fixes_tab(&mut self, ui: &mut Ui, t: &Theme) {
        self.admin.bug_fixes_unread = false;
        let is_admin = self.is_crepuscolo_admin();

        // Top stats & actions bar
        Frame::none()
            .fill(t.bg_floating)
            .rounding(10.0)
            .stroke(Stroke::new(1.0_f32, t.border_subtle))
            .inner_margin(14.0)
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal_wrapped(|ui| {
                    ui.label(bold(concat!("Crepuscolo v", env!("CARGO_PKG_VERSION"))).size(16.0).color(t.header_primary));
                    ui.label(RichText::new("•").color(t.text_muted));
                    ui.label(
                        RichText::new(format!(
                            "{} Bug Fixes  ·  {} Releases  ·  {} Active Broadcasts",
                            self.admin.feed.bug_fixes.len(),
                            self.admin.feed.releases.len(),
                            self.admin.feed.broadcasts.iter().filter(|b| b.active).count()
                        ))
                        .size(12.5)
                        .color(t.text_muted),
                    );
                });
                ui.add_space(8.0);
                ui.horizontal_wrapped(|ui| {
                    let sync_lbl = if self.admin.sync_busy { "Syncing..." } else { "\u{1F504} Sync Remote Feed" };
                    if ui.add_enabled(!self.admin.sync_busy, Button::new(sync_lbl)).clicked() {
                        self.sync_remote_feed();
                    }
                    if ui.button("\u{1F4E5} Export Changelog (.md)").clicked() {
                        let md = self.render_full_changelog_md();
                        if let Some(path) = rfd::FileDialog::new()
                            .set_file_name(format!("Crepuscolo-Changelog-{}.md", env!("CARGO_PKG_VERSION")))
                            .save_file()
                        {
                            match std::fs::write(&path, md) {
                                Ok(()) => self.toast(format!("Changelog exported to {}", path.display()), false),
                                Err(e) => self.toast(format!("Export failed: {e}"), true),
                            }
                        }
                    }
                    if is_admin {
                        if ui
                            .add(
                                Button::new(RichText::new("\u{1F451} Open Admin Console").color(Color32::WHITE))
                                    .fill(Color32::from_rgb(0xd8, 0x3c, 0x3e))
                                    .rounding(6.0),
                            )
                            .clicked()
                        {
                            self.admin.bug_fixes_open = false;
                            self.admin.modal_open = true;
                        }
                    }
                });
            });

        ui.add_space(10.0);

        // Filter bar & search
        ui.horizontal_wrapped(|ui| {
            for (flt, lbl) in [
                (BugFixesFilter::All, "All Updates"),
                (BugFixesFilter::BugFixes, "\u{1F41B} Bug Fixes"),
                (BugFixesFilter::Releases, "\u{1F680} Releases"),
                (BugFixesFilter::Broadcasts, "\u{1F4E2} Broadcasts"),
            ] {
                let sel = self.admin.bug_fixes_filter == flt;
                if ui
                    .add(
                        Button::new(RichText::new(lbl).color(if sel { Color32::WHITE } else { t.text_normal }))
                            .fill(if sel { t.accent } else { t.bg_floating })
                            .rounding(6.0),
                    )
                    .clicked()
                {
                    self.admin.bug_fixes_filter = flt;
                }
            }
        });
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            ui.add(
                TextEdit::singleline(&mut self.admin.bug_fixes_search)
                    .hint_text("Search bug fixes, versions, components, announcements…")
                    .desired_width((ui.available_width() - 140.0).max(180.0)),
            );
            ComboBox::from_id_salt("bf_cat_filter")
                .selected_text(&self.admin.bug_fixes_category)
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut self.admin.bug_fixes_category, "All".into(), "All Categories");
                    for &c in BUG_CATEGORIES {
                        ui.selectable_value(&mut self.admin.bug_fixes_category, c.into(), c);
                    }
                });
        });

        ui.add_space(10.0);
        let q = self.admin.bug_fixes_search.trim().to_lowercase();
        let cat = self.admin.bug_fixes_category.clone();
        let filter = self.admin.bug_fixes_filter;

        // 1. Broadcasts section
        if matches!(filter, BugFixesFilter::All | BugFixesFilter::Broadcasts) {
            let items: Vec<BroadcastItem> = self
                .admin
                .feed
                .broadcasts
                .iter()
                .filter(|b| {
                    q.is_empty()
                        || b.title.to_lowercase().contains(&q)
                        || b.message.to_lowercase().contains(&q)
                })
                .cloned()
                .collect();
            if !items.is_empty() {
                ui.label(bold("\u{1F4E2} BROADCASTS & ANNOUNCEMENTS").size(12.0).color(t.text_muted));
                ui.add_space(4.0);
                for bc in items {
                    let c = bc.severity.color();
                    Frame::none()
                        .fill(t.bg_floating)
                        .rounding(crate::style::MENU_ROUND)
                        .stroke(Stroke::new(1.0_f32, c.gamma_multiply(0.6)))
                        .inner_margin(12.0)
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.horizontal_wrapped(|ui| {
                                badge_pill(ui, &format!("{} {}", bc.severity.icon(), bc.severity.label()), c);
                                if bc.active {
                                    badge_pill(ui, "LIVE", Color32::from_rgb(0x23, 0xa5, 0x5a));
                                }
                                ui.label(bold(&bc.title).size(14.5).color(t.header_primary));
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    ui.label(RichText::new(&bc.created_at).size(11.0).color(t.text_muted));
                                });
                            });
                            ui.add_space(4.0);
                            ui.label(RichText::new(&bc.message).size(13.0).color(t.text_normal));
                        });
                    ui.add_space(6.0);
                }
                ui.add_space(6.0);
            }
        }

        // 2. Releases section
        if matches!(filter, BugFixesFilter::All | BugFixesFilter::Releases) {
            let releases: Vec<ReleaseItem> = self
                .admin
                .feed
                .releases
                .iter()
                .filter(|r| {
                    q.is_empty()
                        || r.version.to_lowercase().contains(&q)
                        || r.title.to_lowercase().contains(&q)
                        || r.notes.to_lowercase().contains(&q)
                })
                .cloned()
                .collect();
            if !releases.is_empty() {
                ui.label(bold("\u{1F680} VERSION RELEASES").size(12.0).color(t.text_muted));
                ui.add_space(4.0);
                let mut open_path: Option<String> = None;
                let mut copy_hash: Option<String> = None;
                for rel in releases {
                    Frame::none()
                        .fill(t.bg_floating)
                        .rounding(crate::style::MENU_ROUND)
                        .stroke(Stroke::new(1.0_f32, t.accent.gamma_multiply(0.55)))
                        .inner_margin(14.0)
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.horizontal_wrapped(|ui| {
                                badge_pill(ui, &format!("v{}", rel.version), t.accent);
                                badge_pill(ui, &rel.channel, Color32::from_rgb(0x23, 0xa5, 0x5a));
                                ui.label(bold(&rel.title).size(15.0).color(t.header_primary));
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    ui.label(RichText::new(format!("{} · {}", rel.author, rel.created_at)).size(11.0).color(t.text_muted));
                                });
                            });
                            ui.add_space(6.0);
                            ui.label(RichText::new(&rel.notes).size(13.0).color(t.text_normal));
                            if !rel.download_url.is_empty() {
                                ui.add_space(6.0);
                                if ui.hyperlink_to(format!("\u{1F517} Download: {}", rel.download_url), &rel.download_url).clicked() {}
                            }
                            if !rel.attachments.is_empty() {
                                ui.add_space(8.0);
                                ui.label(bold("\u{1F4CE} Attached Release Files").size(11.5).color(t.text_muted));
                                ui.add_space(3.0);
                                for att in &rel.attachments {
                                    Frame::none()
                                        .fill(overlay(0.08))
                                        .rounding(6.0)
                                        .inner_margin(8.0)
                                        .show(ui, |ui| {
                                            ui.horizontal_wrapped(|ui| {
                                                ui.label(bold(&att.filename).size(12.5).color(t.header_primary));
                                                ui.label(RichText::new(format!("({})", format_bytes(att.size_bytes))).size(11.5).color(t.text_muted));
                                                let short: String = att.sha256.chars().take(12).collect();
                                                ui.label(RichText::new(format!("SHA-256: {short}…")).monospace().size(11.0).color(t.text_muted));
                                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                                    if ui.small_button("Copy SHA-256").clicked() {
                                                        copy_hash = Some(att.sha256.clone());
                                                    }
                                                    if let Some(url) = att.download_url.as_ref().filter(|s| !s.is_empty()) {
                                                        if ui.small_button("Download").clicked() {
                                                            open_path = Some(url.clone());
                                                        }
                                                    } else if let Some(lp) = att.local_path.as_ref().filter(|s| Path::new(s).exists()) {
                                                        if ui.small_button("Open File").clicked() {
                                                            open_path = Some(lp.clone());
                                                        }
                                                    }
                                                });
                                            });
                                        });
                                    ui.add_space(3.0);
                                }
                            }
                        });
                    ui.add_space(8.0);
                }
                if let Some(h) = copy_hash {
                    ui.ctx().copy_text(h);
                    self.toast("SHA-256 checksum copied!", false);
                }
                if let Some(p) = open_path {
                    open_external_target(&p);
                }
            }
        }

        // 3. Bug Fixes section
        if matches!(filter, BugFixesFilter::All | BugFixesFilter::BugFixes) {
            let mut fixes: Vec<BugFixItem> = self
                .admin
                .feed
                .bug_fixes
                .iter()
                .filter(|bf| {
                    (cat == "All" || bf.category.eq_ignore_ascii_case(&cat))
                        && (q.is_empty()
                            || bf.title.to_lowercase().contains(&q)
                            || bf.description.to_lowercase().contains(&q)
                            || bf.version.to_lowercase().contains(&q)
                            || bf.component.to_lowercase().contains(&q))
                })
                .cloned()
                .collect();
            fixes.sort_by_key(|b| !b.pinned);

            ui.label(bold(&format!("\u{1F41B} BUG FIXES ({})", fixes.len())).size(12.0).color(t.text_muted));
            ui.add_space(4.0);
            if fixes.is_empty() {
                ui.label(RichText::new("No bug fixes match the current filter.").color(t.text_muted));
            } else {
                for bf in fixes {
                    Frame::none()
                        .fill(t.bg_floating)
                        .rounding(crate::style::MENU_ROUND)
                        .stroke(Stroke::new(1.0_f32, t.border_subtle))
                        .inner_margin(12.0)
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.horizontal_wrapped(|ui| {
                                if bf.pinned {
                                    badge_pill(ui, "\u{1F4CC} PINNED", Color32::from_rgb(0x9b, 0x59, 0xb6));
                                }
                                badge_pill(ui, bf.status.label(), bf.status.color());
                                badge_pill(ui, bf.severity.label(), bf.severity.color());
                                badge_pill(ui, &bf.category, Color32::from_rgb(0x4e, 0x50, 0x58));
                                badge_pill(ui, &format!("v{}", bf.version), t.accent);
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    ui.label(RichText::new(&bf.created_at).size(11.0).color(t.text_muted));
                                });
                            });
                            ui.add_space(5.0);
                            ui.label(bold(&bf.title).size(14.5).color(t.header_primary));
                            if !bf.component.is_empty() {
                                ui.label(RichText::new(format!("Component: {}", bf.component)).monospace().size(11.5).color(t.text_muted));
                            }
                            ui.add_space(3.0);
                            ui.label(RichText::new(&bf.description).size(13.0).color(t.text_normal));
                            if let Some(att) = &bf.attachment {
                                ui.add_space(5.0);
                                ui.horizontal(|ui| {
                                    ui.label(RichText::new(format!("\u{1F4CE} {} ({})", att.filename, format_bytes(att.size_bytes))).size(12.0).color(t.text_muted));
                                    if let Some(lp) = att.local_path.as_ref().filter(|s| Path::new(s).exists()) {
                                        if ui.small_button("Open").clicked() {
                                            open_external_target(lp);
                                        }
                                    }
                                });
                            }
                        });
                    ui.add_space(6.0);
                }
            }
        }

        // 4. Built-in User Bug Reporter (safe sanitized diagnostics)
        ui.add_space(10.0);
        egui::CollapsingHeader::new(bold("\u{1F4DD} Report a Bug (with Safe System Diagnostics)").size(13.5).color(t.header_primary))
            .default_open(false)
            .show(ui, |ui| {
                ui.add(
                    TextEdit::singleline(&mut self.admin.report_title)
                        .hint_text("Short bug summary…")
                        .desired_width(f32::INFINITY),
                );
                ui.add_space(4.0);
                ui.add(
                    TextEdit::multiline(&mut self.admin.report_body)
                        .hint_text("Steps to reproduce, expected vs actual behavior…")
                        .desired_rows(3)
                        .desired_width(f32::INFINITY),
                );
                ui.checkbox(&mut self.admin.report_include_diag, "Attach safe diagnostics (OS, session, version, plugins, IPC status — never tokens)");
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    if ui.button("Copy Formatted Report").clicked() {
                        let rep = self.build_user_bug_report();
                        ui.ctx().copy_text(rep);
                        self.toast("Bug report copied to clipboard!", false);
                    }
                    let report_ch = self
                        .admin
                        .config
                        .bug_report_channel_id
                        .trim()
                        .parse::<u64>()
                        .ok()
                        .filter(|&n| n > 0)
                        .map(Id);
                    if let Some(cid) = report_ch {
                        if ui
                            .add(Button::new(RichText::new("Send to Bug Reports Channel").color(Color32::WHITE)).fill(t.accent))
                            .clicked()
                        {
                            if self.admin.report_title.trim().is_empty() {
                                self.toast("Enter a bug summary first.", true);
                            } else {
                                let rep = self.build_user_bug_report();
                                self.send_message(cid, rep);
                                self.admin.report_title.clear();
                                self.admin.report_body.clear();
                                self.toast("Bug report sent!", false);
                            }
                        }
                    }
                });
            });
    }

    fn build_user_bug_report(&self) -> String {
        let mut out = format!(
            "### \u{1F41B} Bug Report: {}\n\n{}\n",
            if self.admin.report_title.trim().is_empty() { "Untitled" } else { self.admin.report_title.trim() },
            self.admin.report_body.trim()
        );
        if self.admin.report_include_diag {
            let session = if std::env::var_os("WAYLAND_DISPLAY").is_some() { "Wayland" } else { "X11" };
            let ipc = crate::rpc::active_ipc_endpoint().unwrap_or_else(|| "inactive".into());
            out.push_str(&format!(
                "\n**Diagnostics:**\n```\nCrepuscolo: v{} ({})\nSession:    {}\nPlugins:    {}/{}\nRPC IPC:    {}\nGuilds:     {}\n```",
                env!("CARGO_PKG_VERSION"),
                std::env::consts::OS,
                session,
                self.rencord.enabled_count(),
                self.rencord.entries().len(),
                ipc,
                self.store.guilds.len()
            ));
        }
        out
    }

    fn render_full_changelog_md(&self) -> String {
        let mut md = format!("# Crepuscolo Changelog & Bug Fixes (v{})\n\n", env!("CARGO_PKG_VERSION"));
        if !self.admin.feed.releases.is_empty() {
            md.push_str("## Releases\n\n");
            for r in &self.admin.feed.releases {
                md.push_str(&format_release_markdown(r, ""));
                md.push_str("\n\n---\n\n");
            }
        }
        if !self.admin.feed.bug_fixes.is_empty() {
            md.push_str("## Bug Fixes\n\n");
            for b in &self.admin.feed.bug_fixes {
                md.push_str(&format_bugfix_markdown(b));
                md.push_str("\n\n");
            }
        }
        md
    }

    // =========================================================================
    // RESTRICTED ADMIN CONSOLE (ONLY THE ADMIN ACCOUNT)
    // =========================================================================

    pub fn admin_tab(&mut self, ui: &mut Ui, t: &Theme) {
        if !self.is_crepuscolo_admin() {
            Frame::none()
                .fill(Color32::from_rgba_unmultiplied(216, 60, 62, 32))
                .rounding(8.0)
                .stroke(Stroke::new(1.0_f32, Color32::from_rgb(0xd8, 0x3c, 0x3e)))
                .inner_margin(16.0)
                .show(ui, |ui| {
                    ui.label(bold("\u{1F512} Access Denied").size(16.0).color(Color32::from_rgb(0xd8, 0x3c, 0x3e)));
                    ui.label(RichText::new("The Crepuscolo Admin Console is restricted to the authorized owner account.").color(t.text_muted));
                });
            return;
        }

        let me_name = self.store.me.as_ref().map(|u| u.display_name().to_string()).unwrap_or_else(|| "Admin".into());
        Frame::none()
            .fill(Color32::from_rgba_unmultiplied(216, 60, 62, 26))
            .rounding(10.0)
            .stroke(Stroke::new(1.0_f32, Color32::from_rgb(0xd8, 0x3c, 0x3e).gamma_multiply(0.65)))
            .inner_margin(12.0)
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal_wrapped(|ui| {
                    ui.label(bold(&format!("\u{1F451} Authenticated Admin: {me_name}")).size(14.5).color(t.header_primary));
                    badge_pill(ui, &format!("ID: {}", CREPUSCOLO_ADMIN_ID.unwrap_or("none")), Color32::from_rgb(0x23, 0xa5, 0x5a));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui.small_button("\u{1F41B} Preview Bug Fixes Page").clicked() {
                            self.admin.modal_open = false;
                            self.admin.bug_fixes_open = true;
                        }
                    });
                });
            });

        ui.add_space(10.0);

        // 6 Admin Sub-Tabs
        ui.horizontal_wrapped(|ui| {
            for (tab, lbl) in [
                (AdminTab::Broadcast, "\u{1F4E2} Broadcast"),
                (AdminTab::BugFix, "\u{1F41B} Publish BugFix"),
                (AdminTab::Release, "\u{1F680} New Version + File"),
                (AdminTab::ServerTools, "\u{1F6E1} Server & Voice"),
                (AdminTab::SystemControl, "\u{2699} System & Feed"),
                (AdminTab::AuditLog, "\u{1F4DC} Audit Log"),
            ] {
                let sel = self.admin.tab == tab;
                if ui
                    .add(
                        Button::new(RichText::new(lbl).color(if sel { Color32::WHITE } else { t.text_normal }))
                            .fill(if sel { Color32::from_rgb(0xd8, 0x3c, 0x3e) } else { t.bg_floating })
                            .rounding(7.0),
                    )
                    .clicked()
                {
                    self.admin.tab = tab;
                    self.admin.purge_confirm = false;
                }
            }
        });

        ui.add_space(10.0);
        ui.separator();
        ui.add_space(8.0);

        match self.admin.tab {
            AdminTab::Broadcast => self.admin_broadcast_panel(ui, t),
            AdminTab::BugFix => self.admin_bugfix_panel(ui, t),
            AdminTab::Release => self.admin_release_panel(ui, t),
            AdminTab::ServerTools => self.admin_server_tools_panel(ui, t),
            AdminTab::SystemControl => self.admin_system_panel(ui, t),
            AdminTab::AuditLog => self.admin_audit_panel(ui, t),
        }
    }

    // --- Admin Sub-Tab 1: Broadcast ------------------------------------------

    fn admin_broadcast_panel(&mut self, ui: &mut Ui, t: &Theme) {
        ui.label(bold("\u{1F4E2} Send Global Broadcast / Announcement").size(16.0).color(t.header_primary));
        ui.label(RichText::new("Publishes a live banner in Crepuscolo, adds it to Bug Fixes & Updates, and optionally blasts selected Discord channels & webhooks.").size(12.0).color(t.text_muted));
        ui.add_space(8.0);

        ui.horizontal(|ui| {
            ui.label(bold("Title:").size(13.0));
            ui.add(TextEdit::singleline(&mut self.admin.bc_title).hint_text("e.g. Important Update / Server Maintenance").desired_width(f32::INFINITY));
        });
        ui.add_space(5.0);
        ui.label(bold("Message:").size(13.0));
        ui.add(TextEdit::multiline(&mut self.admin.bc_message).hint_text("Write your broadcast announcement…").desired_rows(4).desired_width(f32::INFINITY));
        ui.add_space(6.0);

        ui.horizontal_wrapped(|ui| {
            ui.label("Severity:");
            for sev in [BroadcastSeverity::Info, BroadcastSeverity::Update, BroadcastSeverity::Warning, BroadcastSeverity::Critical] {
                let on = self.admin.bc_severity == sev;
                if ui
                    .add(Button::new(RichText::new(format!("{} {}", sev.icon(), sev.label())).size(11.5).color(Color32::WHITE)).fill(if on { sev.color() } else { t.bg_floating }).rounding(6.0))
                    .clicked()
                {
                    self.admin.bc_severity = sev;
                }
            }
            ui.add_space(10.0);
            ui.label("Ping:");
            ComboBox::from_id_salt("admin_bc_ping")
                .selected_text(if self.admin.bc_mention.is_empty() { "None" } else { &self.admin.bc_mention })
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut self.admin.bc_mention, String::new(), "None");
                    ui.selectable_value(&mut self.admin.bc_mention, "@here".into(), "@here");
                    ui.selectable_value(&mut self.admin.bc_mention, "@everyone".into(), "@everyone");
                });
        });

        ui.add_space(6.0);
        ui.checkbox(&mut self.admin.bc_show_banner, "Show Live Top Broadcast Banner inside Crepuscolo");
        ui.checkbox(&mut self.admin.bc_post_active_ch, "Also post to Default / Active Discord Channel");
        ui.checkbox(&mut self.admin.bc_post_webhook, "Also post rich Embed to configured Discord Webhook");
        ui.checkbox(&mut self.admin.bc_post_selected_chs, "Also blast multiple selected Discord channels below");

        if self.admin.bc_post_selected_chs {
            self.admin_multi_channel_picker(ui, t);
        }

        ui.add_space(10.0);
        if ui
            .add(
                Button::new(RichText::new("\u{1F4E2} Publish Broadcast Now").strong().color(Color32::WHITE))
                    .fill(self.admin.bc_severity.color())
                    .min_size(vec2(210.0, 36.0))
                    .rounding(8.0),
            )
            .clicked()
        {
            self.admin_execute_broadcast();
        }

        // Manage existing broadcasts
        if !self.admin.feed.broadcasts.is_empty() {
            ui.add_space(16.0);
            ui.separator();
            ui.add_space(6.0);
            ui.label(bold(&format!("Published Broadcasts ({})", self.admin.feed.broadcasts.len())).size(13.5).color(t.header_primary));
            ui.add_space(4.0);
            let mut toggle_id: Option<u64> = None;
            let mut reshow_id: Option<u64> = None;
            let mut delete_id: Option<u64> = None;
            for bc in &self.admin.feed.broadcasts {
                Frame::none()
                    .fill(t.bg_floating)
                    .rounding(7.0)
                    .inner_margin(9.0)
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal_wrapped(|ui| {
                            badge_pill(ui, bc.severity.label(), bc.severity.color());
                            ui.label(bold(&bc.title).size(13.0).color(t.header_primary));
                            ui.label(RichText::new(&bc.created_at).size(11.0).color(t.text_muted));
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if ui.small_button("Delete").clicked() {
                                    delete_id = Some(bc.id);
                                }
                                if ui.small_button("Re-show Banner").clicked() {
                                    reshow_id = Some(bc.id);
                                }
                                if ui.small_button(if bc.active { "Deactivate" } else { "Activate" }).clicked() {
                                    toggle_id = Some(bc.id);
                                }
                            });
                        });
                    });
                ui.add_space(4.0);
            }
            if let Some(id) = toggle_id {
                if let Some(b) = self.admin.feed.broadcasts.iter_mut().find(|x| x.id == id) {
                    b.active = !b.active;
                }
                self.admin.feed.save(self.config_dir.as_deref());
                self.record_admin_audit("Toggle Broadcast", format!("Broadcast #{id}"));
            }
            if let Some(id) = reshow_id {
                self.admin.config.dismissed_broadcasts.retain(|&x| x != id);
                if let Some(b) = self.admin.feed.broadcasts.iter_mut().find(|x| x.id == id) {
                    b.active = true;
                    b.show_banner = true;
                }
                self.admin.config.save(self.config_dir.as_deref());
                self.admin.feed.save(self.config_dir.as_deref());
                self.toast("Broadcast banner restored!", false);
            }
            if let Some(id) = delete_id {
                self.admin.feed.broadcasts.retain(|x| x.id != id);
                self.admin.feed.save(self.config_dir.as_deref());
                self.record_admin_audit("Delete Broadcast", format!("Broadcast #{id}"));
            }
        }
    }

    fn admin_execute_broadcast(&mut self) {
        if !self.is_crepuscolo_admin() {
            return;
        }
        let title = self.admin.bc_title.trim().to_string();
        let message = self.admin.bc_message.trim().to_string();
        if title.is_empty() || message.is_empty() {
            self.toast("Enter both a broadcast title and message.", true);
            return;
        }
        let item = BroadcastItem {
            id: next_feed_id(),
            title: title.clone(),
            message: message.clone(),
            severity: self.admin.bc_severity,
            active: true,
            show_banner: self.admin.bc_show_banner,
            created_at: now_display(),
            author: self.store.me.as_ref().map(|u| u.display_name().to_string()).unwrap_or_else(|| "Admin".into()),
        };
        let md = format_broadcast_markdown(&item, &self.admin.bc_mention);
        self.admin.feed.broadcasts.insert(0, item.clone());
        self.admin.feed.save(self.config_dir.as_deref());
        self.admin.bug_fixes_unread = true;

        let mut targets: Vec<Id> = Vec::new();
        if self.admin.bc_post_active_ch {
            if let Some(cid) = self.admin_target_channel() {
                targets.push(cid);
            }
        }
        if self.admin.bc_post_selected_chs {
            for &cid in &self.admin.bc_selected_channels {
                if !targets.contains(&cid) {
                    targets.push(cid);
                }
            }
        }
        for &cid in &targets {
            self.send_admin_discord_message(cid, md.clone(), &[]);
        }
        if self.admin.bc_post_webhook {
            let wh = self.admin.config.webhook_url.trim().to_string();
            let embed = serde_json::json!({
                "title": format!("{} [{}] {}", item.severity.icon(), item.severity.label(), item.title),
                "description": item.message,
                "color": item.severity.embed_color(),
                "footer": { "text": format!("Crepuscolo Broadcast · {}", item.created_at) },
            });
            self.spawn_webhook_post(wh, self.admin.bc_mention.clone(), embed, Vec::new());
        }

        self.record_admin_audit(
            "Publish Broadcast",
            format!("[{}] '{}' -> {} channel(s), webhook={}", item.severity.label(), title, targets.len(), self.admin.bc_post_webhook),
        );
        self.admin.bc_title.clear();
        self.admin.bc_message.clear();
        self.toast(format!("Broadcast published! ({} Discord channel(s))", targets.len()), false);
    }

    // --- Admin Sub-Tab 2: Publish BugFix -------------------------------------

    fn admin_bugfix_panel(&mut self, ui: &mut Ui, t: &Theme) {
        ui.label(bold("\u{1F41B} Publish Bug Fix Entry").size(16.0).color(t.header_primary));
        ui.label(RichText::new("Adds a bug fix card to the public Bug Fixes page and optionally announces it on Discord with an optional screenshot/file.").size(12.0).color(t.text_muted));
        ui.add_space(8.0);

        ui.horizontal(|ui| {
            ui.label(bold("Title:").size(13.0));
            ui.add(TextEdit::singleline(&mut self.admin.bf_title).hint_text("e.g. Fixed screen share audio crackling on PipeWire").desired_width(f32::INFINITY));
        });
        ui.add_space(5.0);
        ui.horizontal_wrapped(|ui| {
            ui.label("Version:");
            ui.add(TextEdit::singleline(&mut self.admin.bf_version).desired_width(80.0));
            ui.label("Component:");
            ui.add(TextEdit::singleline(&mut self.admin.bf_component).hint_text("e.g. voice / rpc / ui").desired_width(150.0));
            ui.label("Category:");
            ComboBox::from_id_salt("admin_bf_cat")
                .selected_text(&self.admin.bf_category)
                .show_ui(ui, |ui| {
                    for &c in BUG_CATEGORIES {
                        ui.selectable_value(&mut self.admin.bf_category, c.into(), c);
                    }
                });
        });
        ui.add_space(5.0);
        ui.horizontal_wrapped(|ui| {
            ui.label("Severity:");
            for sev in [BugSeverity::Critical, BugSeverity::High, BugSeverity::Normal, BugSeverity::Low] {
                let on = self.admin.bf_severity == sev;
                if ui
                    .add(Button::new(RichText::new(sev.label()).size(11.5).color(Color32::WHITE)).fill(if on { sev.color() } else { t.bg_floating }).rounding(6.0))
                    .clicked()
                {
                    self.admin.bf_severity = sev;
                }
            }
            ui.add_space(8.0);
            ui.label("Status:");
            for st in [BugStatus::Fixed, BugStatus::InProgress, BugStatus::Investigating] {
                let on = self.admin.bf_status == st;
                if ui
                    .add(Button::new(RichText::new(st.label()).size(11.5).color(Color32::WHITE)).fill(if on { st.color() } else { t.bg_floating }).rounding(6.0))
                    .clicked()
                {
                    self.admin.bf_status = st;
                }
            }
        });
        ui.add_space(5.0);
        ui.label(bold("Description:").size(13.0));
        ui.add(TextEdit::multiline(&mut self.admin.bf_desc).hint_text("Explain what was broken and how it was fixed…").desired_rows(3).desired_width(f32::INFINITY));
        ui.add_space(5.0);

        ui.horizontal_wrapped(|ui| {
            if ui.button("\u{1F4CE} Attach Screenshot / File").clicked() {
                if let Some(p) = rfd::FileDialog::new().set_title("Attach file to Bug Fix").pick_file() {
                    self.admin.bf_attachment = Some(p);
                }
            }
            if let Some(p) = &self.admin.bf_attachment {
                let fname = p.file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
                ui.label(RichText::new(format!("Attached: {fname}")).size(12.0).color(t.header_primary));
                if ui.small_button("Remove").clicked() {
                    self.admin.bf_attachment = None;
                }
            }
        });
        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            ui.checkbox(&mut self.admin.bf_pinned, "Pin to top of Bug Fixes page");
            ui.checkbox(&mut self.admin.bf_post_channel, "Post to Default / Active Discord Channel");
            ui.checkbox(&mut self.admin.bf_post_webhook, "Post Embed to Webhook");
        });
        ui.add_space(8.0);
        if ui
            .add(
                Button::new(RichText::new("\u{1F41B} Publish Bug Fix").strong().color(Color32::WHITE))
                    .fill(Color32::from_rgb(0x23, 0xa5, 0x5a))
                    .min_size(vec2(180.0, 36.0))
                    .rounding(8.0),
            )
            .clicked()
        {
            self.admin_execute_publish_bugfix();
        }

        // Manage existing bug fixes
        ui.add_space(14.0);
        ui.separator();
        ui.add_space(6.0);
        ui.label(bold(&format!("Manage Existing Bug Fixes ({})", self.admin.feed.bug_fixes.len())).size(13.5).color(t.header_primary));
        ui.add_space(4.0);
        let mut cycle_status: Option<u64> = None;
        let mut toggle_pin: Option<u64> = None;
        let mut delete_bf: Option<u64> = None;
        for bf in &self.admin.feed.bug_fixes {
            Frame::none()
                .fill(t.bg_floating)
                .rounding(7.0)
                .inner_margin(8.0)
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal_wrapped(|ui| {
                        badge_pill(ui, bf.status.label(), bf.status.color());
                        badge_pill(ui, &format!("v{}", bf.version), t.accent);
                        ui.label(bold(&bf.title).size(12.5).color(t.header_primary));
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if ui.small_button("Delete").clicked() {
                                delete_bf = Some(bf.id);
                            }
                            if ui.small_button(if bf.pinned { "Unpin" } else { "Pin" }).clicked() {
                                toggle_pin = Some(bf.id);
                            }
                            if ui.small_button("Cycle Status").clicked() {
                                cycle_status = Some(bf.id);
                            }
                        });
                    });
                });
            ui.add_space(4.0);
        }
        if let Some(id) = cycle_status {
            if let Some(b) = self.admin.feed.bug_fixes.iter_mut().find(|x| x.id == id) {
                b.status = b.status.next();
            }
            self.admin.feed.save(self.config_dir.as_deref());
            self.record_admin_audit("Update BugFix Status", format!("BugFix #{id}"));
        }
        if let Some(id) = toggle_pin {
            if let Some(b) = self.admin.feed.bug_fixes.iter_mut().find(|x| x.id == id) {
                b.pinned = !b.pinned;
            }
            self.admin.feed.save(self.config_dir.as_deref());
        }
        if let Some(id) = delete_bf {
            self.admin.feed.bug_fixes.retain(|x| x.id != id);
            self.admin.feed.save(self.config_dir.as_deref());
            self.record_admin_audit("Delete BugFix", format!("BugFix #{id}"));
        }
    }

    fn admin_execute_publish_bugfix(&mut self) {
        if !self.is_crepuscolo_admin() {
            return;
        }
        let title = self.admin.bf_title.trim().to_string();
        if title.is_empty() {
            self.toast("Enter a bug fix title first.", true);
            return;
        }
        let mut files = Vec::new();
        let attachment = if let Some(path) = self.admin.bf_attachment.clone() {
            match inspect_attachment(&path) {
                Ok(meta) => {
                    files.push(path);
                    Some(meta)
                }
                Err(e) => {
                    self.toast(e, true);
                    return;
                }
            }
        } else {
            None
        };
        let bf = BugFixItem {
            id: next_feed_id(),
            title: title.clone(),
            description: self.admin.bf_desc.trim().to_string(),
            version: if self.admin.bf_version.trim().is_empty() {
                env!("CARGO_PKG_VERSION").into()
            } else {
                self.admin.bf_version.trim().to_string()
            },
            category: self.admin.bf_category.clone(),
            severity: self.admin.bf_severity,
            status: self.admin.bf_status,
            component: self.admin.bf_component.trim().to_string(),
            pinned: self.admin.bf_pinned,
            attachment,
            created_at: now_display(),
            author: self.store.me.as_ref().map(|u| u.display_name().to_string()).unwrap_or_else(|| "Admin".into()),
        };
        let md = format_bugfix_markdown(&bf);
        self.admin.feed.bug_fixes.insert(0, bf.clone());
        self.admin.feed.save(self.config_dir.as_deref());
        self.admin.bug_fixes_unread = true;

        if self.admin.bf_post_channel {
            if let Some(cid) = self.admin_target_channel() {
                self.send_admin_discord_message(cid, md, &files);
            } else {
                self.toast("Bug fix saved locally; select a channel to post on Discord.", false);
            }
        }
        if self.admin.bf_post_webhook {
            let wh = self.admin.config.webhook_url.trim().to_string();
            let embed = serde_json::json!({
                "title": format!("\u{1F41B} [{} · v{}] {}", bf.status.label(), bf.version, bf.title),
                "description": bf.description,
                "color": 0x23A55A,
                "fields": [
                    { "name": "Category", "value": bf.category, "inline": true },
                    { "name": "Severity", "value": bf.severity.label(), "inline": true },
                ],
                "footer": { "text": format!("Crepuscolo Bug Fixes · {}", bf.created_at) },
            });
            self.spawn_webhook_post(wh, String::new(), embed, files);
        }

        self.record_admin_audit("Publish BugFix", format!("[v{}] {}", bf.version, title));
        self.admin.bf_title.clear();
        self.admin.bf_desc.clear();
        self.admin.bf_component.clear();
        self.admin.bf_attachment = None;
        self.toast("Bug fix published!", false);
    }

    // --- Admin Sub-Tab 3: New Version Release + File Attachments -------------

    fn admin_release_panel(&mut self, ui: &mut Ui, t: &Theme) {
        ui.label(bold("\u{1F680} Publish New Version Announcement + File Attachment").size(16.0).color(t.header_primary));
        ui.label(RichText::new("Attach installer binaries (.deb, CrepuscoloSetup, .tar.gz, etc.) with automatic SHA-256 checksums, update the Releases page, pop an update banner, and upload directly to Discord.").size(12.0).color(t.text_muted));
        ui.add_space(8.0);

        ui.horizontal_wrapped(|ui| {
            ui.label("Version:");
            ui.add(TextEdit::singleline(&mut self.admin.rel_version).hint_text("0.4.44").desired_width(90.0));
            ui.label("Channel:");
            ComboBox::from_id_salt("admin_rel_ch")
                .selected_text(&self.admin.rel_channel)
                .show_ui(ui, |ui| {
                    for &ch in RELEASE_CHANNELS {
                        ui.selectable_value(&mut self.admin.rel_channel, ch.into(), ch);
                    }
                });
            ui.label("Ping:");
            ComboBox::from_id_salt("admin_rel_ping")
                .selected_text(if self.admin.rel_mention.is_empty() { "None" } else { &self.admin.rel_mention })
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut self.admin.rel_mention, String::new(), "None");
                    ui.selectable_value(&mut self.admin.rel_mention, "@here".into(), "@here");
                    ui.selectable_value(&mut self.admin.rel_mention, "@everyone".into(), "@everyone");
                });
        });
        ui.add_space(5.0);
        ui.horizontal(|ui| {
            ui.label("Release Title:");
            ui.add(TextEdit::singleline(&mut self.admin.rel_title).hint_text("e.g. Crepuscolo 0.4.44 — Linux Screen Share & RPC Update").desired_width(f32::INFINITY));
        });
        ui.add_space(5.0);
        ui.horizontal(|ui| {
            ui.label("External Download URL (optional):");
            ui.add(TextEdit::singleline(&mut self.admin.rel_download_url).hint_text("https://github.com/.../releases/latest").desired_width(f32::INFINITY));
        });
        ui.add_space(5.0);
        ui.horizontal(|ui| {
            ui.label(bold("Changelog / Release Notes:").size(13.0));
            for (lbl, snippet) in [
                ("+ Feature", "\n- \u{2728} **New:** "),
                ("+ Fix", "\n- \u{1F41B} **Fix:** "),
                ("+ Perf", "\n- \u{26A1} **Perf:** "),
                ("+ Security", "\n- \u{1F512} **Security:** "),
            ] {
                if ui.small_button(lbl).clicked() {
                    self.admin.rel_notes.push_str(snippet);
                }
            }
        });
        ui.add(TextEdit::multiline(&mut self.admin.rel_notes).desired_rows(5).desired_width(f32::INFINITY));

        ui.add_space(8.0);
        Frame::none()
            .fill(t.bg_floating)
            .rounding(crate::style::MENU_ROUND)
            .stroke(Stroke::new(1.0_f32, t.border_subtle))
            .inner_margin(10.0)
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal_wrapped(|ui| {
                    ui.label(bold(&format!("\u{1F4CE} Release File Attachments ({})", self.admin.rel_attachments.len())).size(13.0).color(t.header_primary));
                    if ui.button("+ Pick File(s) from Disk").clicked() {
                        if let Some(paths) = rfd::FileDialog::new()
                            .set_title("Select release file(s) to attach (.deb, Setup, .tar.gz, etc.)")
                            .pick_files()
                        {
                            for p in paths {
                                match inspect_attachment(&p) {
                                    Ok(meta) => {
                                        if !self.admin.rel_attachments.iter().any(|a| a.local_path == meta.local_path) {
                                            self.admin.rel_attachments.push(meta);
                                        }
                                    }
                                    Err(e) => self.toast(e, true),
                                }
                            }
                        }
                    }
                    if ui.button("\u{1F4E6} Quick Attach dist/").on_hover_text("Automatically find .deb / Setup / .tar.gz in local dist/ build folder").clicked() {
                        self.admin_quick_attach_dist();
                    }
                });
                if !self.admin.rel_attachments.is_empty() {
                    ui.add_space(6.0);
                    let mut remove_idx: Option<usize> = None;
                    for (idx, att) in self.admin.rel_attachments.iter().enumerate() {
                        ui.horizontal_wrapped(|ui| {
                            ui.label(bold(&att.filename).size(12.5).color(t.header_primary));
                            ui.label(RichText::new(format!("({})", format_bytes(att.size_bytes))).size(11.5).color(t.text_muted));
                            if att.size_bytes > 10 * 1024 * 1024 {
                                ui.label(RichText::new("\u{26A0} >10 MB (needs Nitro/Boost on standard Discord channels)").size(11.0).color(Color32::from_rgb(0xf0, 0xb2, 0x32)));
                            }
                            let short: String = att.sha256.chars().take(12).collect();
                            ui.label(RichText::new(format!("SHA-256: {short}…")).monospace().size(11.0).color(t.text_muted));
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if ui.small_button("Remove").clicked() {
                                    remove_idx = Some(idx);
                                }
                            });
                        });
                    }
                    if let Some(i) = remove_idx {
                        self.admin.rel_attachments.remove(i);
                    }
                } else {
                    ui.label(RichText::new("No files attached yet. Click '+ Pick File(s) from Disk' to attach an installer, .deb, .tar.gz, or archive.").size(11.5).color(t.text_muted));
                }
            });

        ui.add_space(6.0);
        ui.checkbox(&mut self.admin.rel_also_banner, "Also trigger a live 'New Version Available' Broadcast Banner");
        ui.checkbox(&mut self.admin.rel_post_channel, "Upload announcement + attached file(s) to Default / Active Discord Channel");
        ui.checkbox(&mut self.admin.rel_post_multi, "Also upload to Multi-Channel Broadcast selection");
        ui.checkbox(&mut self.admin.rel_post_webhook, "Also upload rich Embed + attached file(s) to configured Webhook");
        if self.admin.rel_post_multi {
            self.admin_multi_channel_picker(ui, t);
        }

        ui.add_space(10.0);
        if ui
            .add(
                Button::new(RichText::new("\u{1F680} Publish New Version & Upload File(s)").strong().color(Color32::WHITE))
                    .fill(t.accent)
                    .min_size(vec2(260.0, 38.0))
                    .rounding(8.0),
            )
            .clicked()
        {
            self.admin_execute_publish_release();
        }

        // Manage published releases
        if !self.admin.feed.releases.is_empty() {
            ui.add_space(14.0);
            ui.separator();
            ui.add_space(6.0);
            ui.label(bold(&format!("Published Releases ({})", self.admin.feed.releases.len())).size(13.5).color(t.header_primary));
            ui.add_space(4.0);
            let mut del_rel: Option<u64> = None;
            let mut reannounce_rel: Option<ReleaseItem> = None;
            for r in &self.admin.feed.releases {
                Frame::none()
                    .fill(t.bg_floating)
                    .rounding(7.0)
                    .inner_margin(8.0)
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal_wrapped(|ui| {
                            badge_pill(ui, &format!("v{}", r.version), t.accent);
                            badge_pill(ui, &r.channel, Color32::from_rgb(0x23, 0xa5, 0x5a));
                            ui.label(bold(&r.title).size(12.5).color(t.header_primary));
                            ui.label(RichText::new(format!("({} file(s))", r.attachments.len())).size(11.5).color(t.text_muted));
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if ui.small_button("Delete").clicked() {
                                    del_rel = Some(r.id);
                                }
                                if ui.small_button("Re-post to Current Channel").clicked() {
                                    reannounce_rel = Some(r.clone());
                                }
                            });
                        });
                    });
                ui.add_space(4.0);
            }
            if let Some(id) = del_rel {
                self.admin.feed.releases.retain(|x| x.id != id);
                self.admin.feed.save(self.config_dir.as_deref());
                self.record_admin_audit("Delete Release", format!("Release #{id}"));
            }
            if let Some(rel) = reannounce_rel {
                if let Some(cid) = self.admin_target_channel() {
                    let md = format_release_markdown(&rel, "");
                    let paths: Vec<PathBuf> = rel
                        .attachments
                        .iter()
                        .filter_map(|a| a.local_path.as_ref().map(PathBuf::from))
                        .filter(|p| p.is_file())
                        .collect();
                    self.send_admin_discord_message(cid, md, &paths);
                    self.record_admin_audit("Re-post Release", format!("v{} to channel {}", rel.version, cid));
                    self.toast(format!("Re-posted v{} to Discord!", rel.version), false);
                } else {
                    self.toast("Open a Discord channel or set a Default Channel ID first.", true);
                }
            }
        }
    }

    fn admin_quick_attach_dist(&mut self) {
        let mut candidates = Vec::new();
        if let Ok(exe) = std::env::current_exe() {
            if let Some(dir) = exe.parent() {
                candidates.push(dir.to_path_buf());
                if let Some(p) = dir.parent() {
                    candidates.push(p.join("dist"));
                }
            }
        }
        if let Ok(cwd) = std::env::current_dir() {
            candidates.push(cwd.join("dist"));
        }
        if let Some(home) = std::env::var_os("HOME") {
            candidates.push(PathBuf::from(home).join(".gemini/antigravity/scratch/crepuscolo/dist"));
        }

        let mut attached = 0usize;
        for dir in candidates {
            let Ok(rd) = std::fs::read_dir(&dir) else { continue };
            for entry in rd.flatten() {
                let p = entry.path();
                let name = entry.file_name().to_string_lossy().into_owned();
                if p.is_file()
                    && (name.ends_with(".deb") || name.ends_with(".tar.gz") || name.starts_with("CrepuscoloSetup-"))
                    && !name.ends_with(".sha256")
                {
                    if let Ok(meta) = inspect_attachment(&p) {
                        if !self.admin.rel_attachments.iter().any(|a| a.filename == meta.filename) {
                            self.admin.rel_attachments.push(meta);
                            attached += 1;
                        }
                    }
                }
            }
            if attached > 0 {
                break;
            }
        }
        if attached > 0 {
            self.toast(format!("Attached {attached} release artifact(s) from dist/."), false);
        } else {
            self.toast("No dist/ release files found automatically; pick files manually.", true);
        }
    }

    fn admin_execute_publish_release(&mut self) {
        if !self.is_crepuscolo_admin() {
            return;
        }
        let version = self.admin.rel_version.trim().to_string();
        if version.is_empty() {
            self.toast("Enter a version number (e.g. 0.4.44).", true);
            return;
        }
        let title = if self.admin.rel_title.trim().is_empty() {
            format!("Crepuscolo {version}")
        } else {
            self.admin.rel_title.trim().to_string()
        };
        let rel = ReleaseItem {
            id: next_feed_id(),
            version: version.clone(),
            title: title.clone(),
            channel: self.admin.rel_channel.clone(),
            notes: self.admin.rel_notes.trim().to_string(),
            download_url: self.admin.rel_download_url.trim().to_string(),
            attachments: self.admin.rel_attachments.clone(),
            created_at: now_display(),
            author: self.store.me.as_ref().map(|u| u.display_name().to_string()).unwrap_or_else(|| "Admin".into()),
        };
        let md = format_release_markdown(&rel, &self.admin.rel_mention);
        let file_paths: Vec<PathBuf> = rel
            .attachments
            .iter()
            .filter_map(|a| a.local_path.as_ref().map(PathBuf::from))
            .filter(|p| p.is_file())
            .collect();

        self.admin.feed.releases.insert(0, rel.clone());
        if self.admin.rel_also_banner {
            self.admin.feed.broadcasts.insert(
                0,
                BroadcastItem {
                    id: next_feed_id(),
                    title: format!("New Version v{version} Released!"),
                    message: format!("{title} — Open Bug Fixes & Updates to view changelog and attached files."),
                    severity: BroadcastSeverity::Update,
                    active: true,
                    show_banner: true,
                    created_at: now_display(),
                    author: rel.author.clone(),
                },
            );
        }
        self.admin.feed.save(self.config_dir.as_deref());
        self.admin.bug_fixes_unread = true;

        let mut targets: Vec<Id> = Vec::new();
        if self.admin.rel_post_channel {
            if let Some(cid) = self.admin_target_channel() {
                targets.push(cid);
            }
        }
        if self.admin.rel_post_multi {
            for &cid in &self.admin.bc_selected_channels {
                if !targets.contains(&cid) {
                    targets.push(cid);
                }
            }
        }
        for &cid in &targets {
            self.send_admin_discord_message(cid, md.clone(), &file_paths);
        }
        if self.admin.rel_post_webhook {
            let wh = self.admin.config.webhook_url.trim().to_string();
            let embed = serde_json::json!({
                "title": format!("\u{1F680} Crepuscolo v{} — {} [{}]", rel.version, rel.title, rel.channel),
                "description": rel.notes,
                "color": 0x5865F2,
                "footer": { "text": format!("Crepuscolo Release · {} file(s) · {}", file_paths.len(), rel.created_at) },
            });
            self.spawn_webhook_post(wh, self.admin.rel_mention.clone(), embed, file_paths.clone());
        }

        self.record_admin_audit(
            "Publish New Version",
            format!("v{version} ({} file(s)) -> {} channel(s), webhook={}", file_paths.len(), targets.len(), self.admin.rel_post_webhook),
        );
        self.admin.rel_title.clear();
        self.admin.rel_notes = "- ".into();
        self.admin.rel_attachments.clear();
        self.toast(
            format!("Published v{version} with {} file(s) to {} channel(s)!", file_paths.len(), targets.len()),
            false,
        );
    }

    // --- Admin Sub-Tab 4: Server & Voice Power Tools -------------------------

    fn admin_server_tools_panel(&mut self, ui: &mut Ui, t: &Theme) {
        let cur_ch = self.current_channel;
        let cur_guild = cur_ch
            .and_then(|c| self.store.channels.get(&c))
            .and_then(|c| c.guild_id)
            .or(self.current_guild);
        let ch_name = cur_ch
            .and_then(|c| self.store.channels.get(&c))
            .and_then(|c| c.name.clone())
            .unwrap_or_else(|| "(no channel open)".into());

        ui.label(bold(&format!("\u{1F6E1} Active Channel Controls — #{ch_name}")).size(15.5).color(t.header_primary));
        ui.add_space(6.0);

        // 1. Channel Lockdown & Unlock
        Frame::none()
            .fill(t.bg_floating)
            .rounding(crate::style::MENU_ROUND)
            .inner_margin(10.0)
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(bold("\u{1F512} Channel Lockdown").size(13.0).color(t.header_primary));
                ui.add(TextEdit::singleline(&mut self.admin.lockdown_reason).hint_text("Lockdown notice posted to channel…").desired_width(f32::INFINITY));
                ui.add_space(5.0);
                ui.horizontal_wrapped(|ui| {
                    let can = cur_ch.is_some() && cur_guild.is_some();
                    if ui
                        .add_enabled(can, Button::new(RichText::new("\u{1F512} Lock Channel (@everyone)").color(Color32::WHITE)).fill(Color32::from_rgb(0xd8, 0x3c, 0x3e)))
                        .clicked()
                    {
                        if let (Some(cid), Some(gid)) = (cur_ch, cur_guild) {
                            self.admin_set_channel_lock(cid, gid, true);
                        }
                    }
                    if ui
                        .add_enabled(can, Button::new(RichText::new("\u{1F513} Unlock Channel").color(Color32::WHITE)).fill(Color32::from_rgb(0x23, 0xa5, 0x5a)))
                        .clicked()
                    {
                        if let (Some(cid), Some(gid)) = (cur_ch, cur_guild) {
                            self.admin_set_channel_lock(cid, gid, false);
                        }
                    }
                });
            });

        ui.add_space(8.0);

        // 2. Quick Slowmode Presets
        Frame::none()
            .fill(t.bg_floating)
            .rounding(crate::style::MENU_ROUND)
            .inner_margin(10.0)
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(bold("\u{23F1} Instant Channel Slowmode").size(13.0).color(t.header_primary));
                ui.add_space(4.0);
                ui.horizontal_wrapped(|ui| {
                    for (lbl, secs) in [("Off", 0u32), ("5s", 5), ("10s", 10), ("30s", 30), ("1m", 60), ("5m", 300), ("15m", 900), ("1h", 3600)] {
                        if ui.add_enabled(cur_ch.is_some(), Button::new(lbl)).clicked() {
                            if let Some(cid) = cur_ch {
                                self.backend.send(Command::EditChannel {
                                    channel: cid,
                                    patch: serde_json::json!({ "rate_limit_per_user": secs }),
                                });
                                self.record_admin_audit("Set Slowmode", format!("#{ch_name} -> {lbl}"));
                                self.toast(format!("Slowmode set to {lbl} in #{ch_name}."), false);
                            }
                        }
                    }
                });
            });

        ui.add_space(8.0);

        // 3. Bulk Message Purge
        Frame::none()
            .fill(t.bg_floating)
            .rounding(crate::style::MENU_ROUND)
            .inner_margin(10.0)
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(bold("\u{1F9F9} Bulk Message Purge (Cached Recent Messages)").size(13.0).color(t.header_primary));
                ui.horizontal_wrapped(|ui| {
                    for n in [5usize, 10, 25, 50] {
                        let on = self.admin.purge_count == n;
                        if ui.selectable_label(on, format!("{n} msgs")).clicked() {
                            self.admin.purge_count = n;
                            self.admin.purge_confirm = false;
                        }
                    }
                    ui.checkbox(&mut self.admin.purge_mine_only, "Only my messages");
                });
                ui.add_space(4.0);
                if !self.admin.purge_confirm {
                    if ui
                        .add_enabled(cur_ch.is_some(), Button::new(format!("Purge Last {} Messages…", self.admin.purge_count)))
                        .clicked()
                    {
                        self.admin.purge_confirm = true;
                    }
                } else {
                    ui.horizontal(|ui| {
                        if ui
                            .add(Button::new(RichText::new(format!("CONFIRM DELETE {} MESSAGES", self.admin.purge_count)).color(Color32::WHITE)).fill(Color32::from_rgb(0xd8, 0x3c, 0x3e)))
                            .clicked()
                        {
                            self.admin.purge_confirm = false;
                            if let Some(cid) = cur_ch {
                                self.admin_purge_messages(cid);
                            }
                        }
                        if ui.button("Cancel").clicked() {
                            self.admin.purge_confirm = false;
                        }
                    });
                }
            });

        ui.add_space(8.0);

        // 4. Voice Channel Power Control Center
        Frame::none()
            .fill(t.bg_floating)
            .rounding(crate::style::MENU_ROUND)
            .inner_margin(10.0)
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(bold("\u{1F50A} Voice Channel Power Control Center").size(13.0).color(t.header_primary));
                let vcs: Vec<(Id, String, usize)> = cur_guild
                    .and_then(|gid| self.store.guilds.get(&gid))
                    .map(|gs| {
                        gs.channels
                            .iter()
                            .filter_map(|&cid| {
                                let ch = self.store.channels.get(&cid)?;
                                if matches!(ch.kind, channel_kind::GUILD_VOICE | channel_kind::GUILD_STAGE_VOICE) {
                                    let count = self.store.voice.get(&cid).map_or(0, Vec::len);
                                    Some((cid, ch.name.clone().unwrap_or_else(|| "Voice".into()), count))
                                } else {
                                    None
                                }
                            })
                            .collect()
                    })
                    .unwrap_or_default();

                if vcs.is_empty() {
                    ui.label(RichText::new("Select a server with voice channels to use VC admin controls.").size(12.0).color(t.text_muted));
                } else {
                    if self.admin.vc_target_id.is_none_or(|id| !vcs.iter().any(|(c, _, _)| *c == id)) {
                        self.admin.vc_target_id = Some(vcs[0].0);
                    }
                    let sel_id = self.admin.vc_target_id.unwrap();
                    let sel_label = vcs
                        .iter()
                        .find(|(c, _, _)| *c == sel_id)
                        .map(|(_, n, cnt)| format!("\u{1F50A} {n} ({cnt})"))
                        .unwrap_or_else(|| "Voice".into());
                    ComboBox::from_id_salt("admin_vc_pick")
                        .selected_text(sel_label)
                        .show_ui(ui, |ui| {
                            for (cid, name, cnt) in &vcs {
                                ui.selectable_value(&mut self.admin.vc_target_id, Some(*cid), format!("\u{1F50A} {name} ({cnt})"));
                            }
                        });
                    ui.add_space(6.0);
                    ui.horizontal_wrapped(|ui| {
                        if ui.button("Move All Here").clicked() {
                            if let Some(gid) = cur_guild {
                                self.move_all_voice_to(gid, sel_id);
                                self.record_admin_audit("VC Move All", format!("-> VC {sel_id}"));
                            }
                        }
                        if ui.button("Disconnect All").clicked() {
                            if let Some(gid) = cur_guild {
                                self.disconnect_all_in_voice(gid, sel_id);
                                self.record_admin_audit("VC Disconnect All", format!("VC {sel_id}"));
                            }
                        }
                        if ui.button("Server Mute All").clicked() {
                            if let Some(gid) = cur_guild {
                                self.admin_vc_mute_all(gid, sel_id, true);
                            }
                        }
                        if ui.button("Server Unmute All").clicked() {
                            if let Some(gid) = cur_guild {
                                self.admin_vc_mute_all(gid, sel_id, false);
                            }
                        }
                    });
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        ui.add(TextEdit::singleline(&mut self.admin.vc_status_draft).hint_text("Set VC status…").desired_width((ui.available_width() - 120.0).max(140.0)));
                        if ui.button("Apply Status").clicked() {
                            let st = self.admin.vc_status_draft.trim().to_string();
                            self.api("vc-status", reqwest::Method::PUT, format!("/channels/{sel_id}/voice-status"), Some(serde_json::json!({ "status": st })));
                            if st.is_empty() {
                                self.store.voice_channel_status.remove(&sel_id);
                            } else {
                                self.store.voice_channel_status.insert(sel_id, st.clone());
                            }
                            self.record_admin_audit("Set VC Status", format!("VC {sel_id}: '{st}'"));
                            self.toast("Voice channel status updated.", false);
                        }
                    });
                }
            });

        ui.add_space(8.0);

        // 5. Quick Formatted Notice + Optional Attachment
        Frame::none()
            .fill(t.bg_floating)
            .rounding(crate::style::MENU_ROUND)
            .inner_margin(10.0)
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(bold("\u{2728} Quick Styled Notice + File to Current Channel").size(13.0).color(t.header_primary));
                ui.add(TextEdit::singleline(&mut self.admin.quick_embed_title).hint_text("Header title…").desired_width(f32::INFINITY));
                ui.add_space(3.0);
                ui.add(TextEdit::multiline(&mut self.admin.quick_embed_body).hint_text("Message body…").desired_rows(2).desired_width(f32::INFINITY));
                ui.add_space(4.0);
                ui.horizontal_wrapped(|ui| {
                    if ui.button("\u{1F4CE} Attach File").clicked() {
                        if let Some(p) = rfd::FileDialog::new().pick_file() {
                            self.admin.quick_embed_file = Some(p);
                        }
                    }
                    if let Some(p) = &self.admin.quick_embed_file {
                        ui.label(RichText::new(p.file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default()).size(11.5).color(t.text_muted));
                        if ui.small_button("×").clicked() {
                            self.admin.quick_embed_file = None;
                        }
                    }
                    if ui
                        .add_enabled(cur_ch.is_some(), Button::new(RichText::new("Send Styled Notice").color(Color32::WHITE)).fill(t.accent))
                        .clicked()
                    {
                        if let Some(cid) = cur_ch {
                            let content = format!(
                                "### \u{1F451} {}\n> {}\n*Sent via Crepuscolo Admin · {}*",
                                if self.admin.quick_embed_title.trim().is_empty() { "Notice" } else { self.admin.quick_embed_title.trim() },
                                self.admin.quick_embed_body.trim().replace('\n', "\n> "),
                                now_display()
                            );
                            let files: Vec<PathBuf> = self.admin.quick_embed_file.take().into_iter().collect();
                            self.send_admin_discord_message(cid, content, &files);
                            self.record_admin_audit("Styled Notice", format!("Channel #{ch_name}"));
                            self.admin.quick_embed_title.clear();
                            self.admin.quick_embed_body.clear();
                            self.toast("Styled notice sent!", false);
                        }
                    }
                });
            });
    }

    fn admin_set_channel_lock(&mut self, cid: Id, gid: Id, lock: bool) {
        if !self.is_crepuscolo_admin() {
            return;
        }
        // SEND_MESSAGES = 1 << 11 (2048)
        let body = if lock {
            serde_json::json!({ "type": 0, "allow": "0", "deny": "2048" })
        } else {
            serde_json::json!({ "type": 0, "allow": "0", "deny": "0" })
        };
        self.api("admin-lock", reqwest::Method::PUT, format!("/channels/{cid}/permissions/{gid}"), Some(body));
        let notice = if lock {
            format!("\u{1F512} **Channel Locked** — {}", self.admin.lockdown_reason.trim())
        } else {
            "\u{1F513} **Channel Unlocked** — You may chat again.".to_string()
        };
        self.send_admin_discord_message(cid, notice, &[]);
        self.record_admin_audit(if lock { "Lock Channel" } else { "Unlock Channel" }, format!("Channel {cid}"));
        self.toast(if lock { "Channel locked." } else { "Channel unlocked." }, false);
    }

    fn admin_purge_messages(&mut self, cid: Id) {
        if !self.is_crepuscolo_admin() {
            return;
        }
        let me = self.store.me_id();
        let ids: Vec<Id> = self
            .store
            .messages
            .get(&cid)
            .map(|cm| {
                cm.list
                    .iter()
                    .rev()
                    .filter(|m| !m.meta.deleted && (!self.admin.purge_mine_only || Some(m.author.id) == me))
                    .take(self.admin.purge_count)
                    .map(|m| m.id)
                    .collect()
            })
            .unwrap_or_default();
        if ids.is_empty() {
            self.toast("No matching cached messages to purge.", true);
            return;
        }
        let count = ids.len();
        if count >= 2 && !self.admin.purge_mine_only {
            let str_ids: Vec<String> = ids.iter().map(|id| id.to_string()).collect();
            self.api("admin-purge", reqwest::Method::POST, format!("/channels/{cid}/messages/bulk-delete"), Some(serde_json::json!({ "messages": str_ids })));
        } else {
            for id in ids {
                self.backend.send(Command::Delete { channel: cid, id });
            }
        }
        self.record_admin_audit("Bulk Purge", format!("Deleted {count} message(s) in {cid}"));
        self.toast(format!("Requested deletion of {count} message(s)."), false);
    }

    fn admin_vc_mute_all(&mut self, gid: Id, vc: Id, mute: bool) {
        if !self.is_crepuscolo_admin() {
            return;
        }
        let me = self.store.me_id();
        let users: Vec<Id> = self
            .store
            .voice
            .get(&vc)
            .cloned()
            .unwrap_or_default()
            .into_iter()
            .filter(|&u| Some(u) != me)
            .collect();
        let count = users.len();
        for uid in users {
            self.api("admin-vcmute", reqwest::Method::PATCH, format!("/guilds/{gid}/members/{uid}"), Some(serde_json::json!({ "mute": mute })));
        }
        self.record_admin_audit(if mute { "VC Server Mute All" } else { "VC Server Unmute All" }, format!("{count} member(s) in {vc}"));
        self.toast(format!("{} {count} user(s).", if mute { "Server-muted" } else { "Server-unmuted" }), false);
    }

    // --- Admin Sub-Tab 5: Live System, Feed & RPC Control --------------------

    fn admin_system_panel(&mut self, ui: &mut Ui, t: &Theme) {
        ui.label(bold("\u{2699} Feed Sync, Channels & Webhook Configuration").size(15.5).color(t.header_primary));
        ui.add_space(6.0);

        let mut dirty = false;
        Frame::none()
            .fill(t.bg_floating)
            .rounding(crate::style::MENU_ROUND)
            .inner_margin(10.0)
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.label("Default Announcement Channel ID:");
                    dirty |= ui.add(TextEdit::singleline(&mut self.admin.config.default_channel_id).hint_text("Discord channel snowflake ID (or leave empty for active)").desired_width(210.0)).changed();
                    if ui.small_button("Use Current").clicked() {
                        if let Some(cid) = self.current_channel {
                            self.admin.config.default_channel_id = cid.to_string();
                            dirty = true;
                        }
                    }
                });
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    ui.label("Bug Reports Channel ID:");
                    dirty |= ui.add(TextEdit::singleline(&mut self.admin.config.bug_report_channel_id).hint_text("Channel ID for user bug reports").desired_width(210.0)).changed();
                    if ui.small_button("Use Current").clicked() {
                        if let Some(cid) = self.current_channel {
                            self.admin.config.bug_report_channel_id = cid.to_string();
                            dirty = true;
                        }
                    }
                });
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    ui.label("Discord Webhook URL:");
                    dirty |= ui
                        .add(
                            TextEdit::singleline(&mut self.admin.config.webhook_url)
                                .password(!self.admin.show_webhook_secret)
                                .hint_text("https://discord.com/api/webhooks/…")
                                .desired_width((ui.available_width() - 180.0).max(160.0)),
                        )
                        .changed();
                    if ui.small_button(if self.admin.show_webhook_secret { "Hide" } else { "Show" }).clicked() {
                        self.admin.show_webhook_secret = !self.admin.show_webhook_secret;
                    }
                    if ui.small_button("Test").clicked() {
                        let wh = self.admin.config.webhook_url.trim().to_string();
                        let embed = serde_json::json!({
                            "title": "\u{2705} Crepuscolo Admin Webhook Connected",
                            "description": "Webhook test succeeded from Crepuscolo Admin Console.",
                            "color": 0x23A55A,
                        });
                        self.spawn_webhook_post(wh, String::new(), embed, Vec::new());
                    }
                });
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    ui.label("Remote Feed HTTPS URL (feed.json):");
                    dirty |= ui.add(TextEdit::singleline(&mut self.admin.config.remote_feed_url).hint_text("https://raw.githubusercontent.com/.../feed.json").desired_width((ui.available_width() - 95.0).max(160.0))).changed();
                    if ui.add_enabled(!self.admin.sync_busy, Button::new("Sync Now")).clicked() {
                        self.sync_remote_feed();
                    }
                });
                ui.add_space(6.0);
                ui.horizontal_wrapped(|ui| {
                    if ui.button("\u{1F4E4} Export feed.json (for hosting)").clicked() {
                        if let Some(path) = rfd::FileDialog::new().set_file_name("feed.json").save_file() {
                            if let Ok(json) = serde_json::to_string_pretty(&self.admin.feed) {
                                match std::fs::write(&path, json) {
                                    Ok(()) => {
                                        self.record_admin_audit("Export feed.json", path.display().to_string());
                                        self.toast(format!("Exported feed.json to {}", path.display()), false);
                                    }
                                    Err(e) => self.toast(format!("Export failed: {e}"), true),
                                }
                            }
                        }
                    }
                    if ui.button("\u{1F4E5} Import feed.json").clicked() {
                        if let Some(path) = rfd::FileDialog::new().add_filter("JSON", &["json"]).pick_file() {
                            match std::fs::read_to_string(&path).and_then(|s| serde_json::from_str::<CrepuscoloFeed>(&s).map_err(|e| std::io::Error::other(e))) {
                                Ok(imported) => {
                                    let added = self.admin.feed.merge_remote(imported);
                                    self.admin.feed.save(self.config_dir.as_deref());
                                    self.record_admin_audit("Import feed.json", format!("Merged {added} items"));
                                    self.toast(format!("Imported {added} new item(s) into feed!"), false);
                                }
                                Err(e) => self.toast(format!("Import failed: {e}"), true),
                            }
                        }
                    }
                });
            });
        if dirty {
            self.admin.config.save(self.config_dir.as_deref());
        }

        ui.add_space(10.0);

        // 1-Click Admin RPC Presets
        Frame::none()
            .fill(t.bg_floating)
            .rounding(crate::style::MENU_ROUND)
            .inner_margin(10.0)
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(bold("\u{1F3AE} 1-Click Admin Rich Presence Presets").size(13.0).color(t.header_primary));
                ui.add_space(4.0);
                ui.horizontal_wrapped(|ui| {
                    for (btn, name, details, state) in [
                        ("\u{1F451} Crepuscolo Admin", "Crepuscolo Admin Console", "Managing Crepuscolo", "Native Linux Client"),
                        ("\u{1F4BB} Developing", concat!("Crepuscolo v", env!("CARGO_PKG_VERSION")), "Building new features", "Rust + Linux"),
                        ("\u{1F41B} Bug Hunting", "Crepuscolo QA", "Fixing bugs & testing", "60 Plugins Active"),
                        ("\u{1F680} Deploying Update", "Crepuscolo Release", "Pushing new version", "Debian / Zorin OS"),
                    ] {
                        if ui.button(btn).clicked() {
                            self.rencord.set_enabled_by_id("CustomRPC", true);
                            self.crepuscolo.custom_rpc.enabled = true;
                            self.crepuscolo.custom_rpc.kind = 0;
                            self.crepuscolo.custom_rpc.name = name.into();
                            self.crepuscolo.custom_rpc.details = details.into();
                            self.crepuscolo.custom_rpc.state = state.into();
                            self.crepuscolo.custom_rpc.show_timer = true;
                            self.crepuscolo.custom_rpc.save(self.config_dir.as_deref());
                            self.apply_custom_rpc();
                            self.record_admin_audit("RPC Preset", name);
                        }
                    }
                });
            });

        ui.add_space(10.0);

        // Live Client Diagnostics & Maintenance Actions
        Frame::none()
            .fill(t.bg_floating)
            .rounding(crate::style::MENU_ROUND)
            .inner_margin(10.0)
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(bold("\u{1F527} Live Client Diagnostics & Power Actions").size(13.0).color(t.header_primary));
                ui.add_space(4.0);
                let cached_msgs: usize = self.store.messages.values().map(|c| c.list.len()).sum();
                let ipc = crate::rpc::active_ipc_endpoint().unwrap_or_else(|| "inactive".into());
                ui.label(
                    RichText::new(format!(
                        "Guilds: {}  ·  Channels: {}  ·  Users: {}  ·  Cached Messages: {}  ·  Plugins: {}/{}\nRPC IPC: {}",
                        self.store.guilds.len(),
                        self.store.channels.len(),
                        self.store.users.len(),
                        cached_msgs,
                        self.rencord.enabled_count(),
                        self.rencord.entries().len(),
                        ipc,
                    ))
                    .monospace()
                    .size(11.5)
                    .color(t.text_muted),
                );
                ui.add_space(6.0);
                ui.horizontal_wrapped(|ui| {
                    if ui.button("\u{1F504} Force Gateway Reconnect").clicked() {
                        if let Some(tok) = self.token.clone() {
                            let acc = self.account;
                            self.start_session_direct(acc, tok);
                            self.record_admin_audit("Gateway Reconnect", "Forced manual session reconnect");
                            self.toast("Reconnecting to Discord Gateway…", false);
                        }
                    }
                    if ui.button("\u{1F9F9} Flush Image & Video Cache").clicked() {
                        self.ctx.forget_all_images();
                        std::thread::spawn(crate::video_player::clear_temp);
                        crate::diagnostics::release_unused_memory();
                        self.record_admin_audit("Flush Cache", "Cleared textures, video temp, and trimmed heap");
                        self.toast("Image & video temp caches cleared!", false);
                    }
                    if ui.button(if self.perf.on { "\u{1F4CA} Hide Perf HUD" } else { "\u{1F4CA} Show Perf HUD" }).clicked() {
                        self.perf.on = !self.perf.on;
                    }
                    if ui.button("\u{1F4D1} Open Request Log").clicked() {
                        self.prefs.experiments.request_log = true;
                        self.request_log.open = true;
                    }
                    if ui.button("\u{1F4C2} Open Config Folder").clicked() {
                        if let Some(dir) = &self.config_dir {
                            open_external_target(&dir.to_string_lossy());
                        }
                    }
                });
            });
    }

    // --- Admin Sub-Tab 6: Audit Log ------------------------------------------

    fn admin_audit_panel(&mut self, ui: &mut Ui, t: &Theme) {
        ui.horizontal(|ui| {
            ui.label(bold(&format!("\u{1F4DC} Admin Audit Log ({})", self.admin.audit.len())).size(15.0).color(t.header_primary));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui.small_button("Clear Log").clicked() {
                    self.admin.audit.clear();
                    save_audit(&self.admin.audit, self.config_dir.as_deref());
                }
                if ui.small_button("Export Log").clicked() {
                    if let Some(path) = rfd::FileDialog::new().set_file_name("crepuscolo-admin-audit.txt").save_file() {
                        let text: String = self
                            .admin
                            .audit
                            .iter()
                            .map(|e| format!("[{}] {} — {}\n", e.timestamp, e.action, e.details))
                            .collect();
                        let _ = std::fs::write(&path, text);
                        self.toast(format!("Audit log exported to {}", path.display()), false);
                    }
                }
            });
        });
        ui.add_space(4.0);
        ui.add(TextEdit::singleline(&mut self.admin.audit_search).hint_text("Filter audit entries…").desired_width(f32::INFINITY));
        ui.add_space(6.0);
        let q = self.admin.audit_search.trim().to_lowercase();
        if self.admin.audit.is_empty() {
            ui.label(RichText::new("No admin actions recorded yet.").color(t.text_muted));
        } else {
            for e in &self.admin.audit {
                if !q.is_empty() && !e.action.to_lowercase().contains(&q) && !e.details.to_lowercase().contains(&q) {
                    continue;
                }
                Frame::none()
                    .fill(t.bg_floating)
                    .rounding(6.0)
                    .inner_margin(7.0)
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal_wrapped(|ui| {
                            ui.label(RichText::new(&e.timestamp).monospace().size(11.0).color(t.text_muted));
                            badge_pill(ui, &e.action, t.accent);
                            ui.label(RichText::new(&e.details).size(12.5).color(t.text_normal));
                        });
                    });
                ui.add_space(3.0);
            }
        }
    }

    // --- Shared Multi-Channel Picker for Broadcasts & Releases ---------------

    fn admin_multi_channel_picker(&mut self, ui: &mut Ui, t: &Theme) {
        ui.add_space(4.0);
        Frame::none()
            .fill(t.bg_floating)
            .rounding(crate::style::MENU_ROUND)
            .inner_margin(8.0)
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.label(bold(&format!("Selected Target Channels: {}", self.admin.bc_selected_channels.len())).size(12.0).color(t.header_primary));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui.small_button("Clear Selection").clicked() {
                            self.admin.bc_selected_channels.clear();
                        }
                    });
                });
                ui.add(TextEdit::singleline(&mut self.admin.bc_channel_search).hint_text("Filter servers/channels…").desired_width(f32::INFINITY));
                ui.add_space(4.0);
                let q = self.admin.bc_channel_search.trim().to_lowercase();
                let mut list: Vec<(Id, String)> = Vec::new();
                for gs in self.store.guilds.values() {
                    let gname = &gs.guild.name;
                    for &cid in &gs.channels {
                        let Some(ch) = self.store.channels.get(&cid) else { continue };
                        if !matches!(ch.kind, channel_kind::GUILD_TEXT | channel_kind::GUILD_ANNOUNCEMENT) {
                            continue;
                        }
                        let cname = ch.name.as_deref().unwrap_or("channel");
                        let label = format!("{gname} / #{cname}");
                        if q.is_empty() || label.to_lowercase().contains(&q) {
                            list.push((cid, label));
                        }
                    }
                }
                list.sort_by(|a, b| a.1.cmp(&b.1));
                ScrollArea::vertical().id_salt("admin_multi_ch_scroll").max_height(130.0).show(ui, |ui| {
                    for (cid, label) in list.into_iter().take(80) {
                        let mut checked = self.admin.bc_selected_channels.contains(&cid);
                        if ui.checkbox(&mut checked, label).changed() {
                            if checked {
                                self.admin.bc_selected_channels.insert(cid);
                            } else {
                                self.admin.bc_selected_channels.remove(&cid);
                            }
                        }
                    }
                });
            });
    }
}

fn badge_pill(ui: &mut Ui, text: &str, bg: Color32) {
    Frame::none()
        .fill(bg)
        .rounding(4.0)
        .inner_margin(egui::Margin::symmetric(6.0, 1.5))
        .show(ui, |ui| {
            ui.label(bold(text).size(10.5).color(Color32::WHITE));
        });
}

fn open_external_target(target: &str) {
    #[cfg(target_os = "linux")]
    let _ = std::process::Command::new("xdg-open").arg(target).spawn();
    #[cfg(target_os = "macos")]
    let _ = std::process::Command::new("open").arg(target).spawn();
    #[cfg(windows)]
    // (Not `cmd /C start`: it would run what follows an & in the address.)
    let _ = std::process::Command::new("explorer").arg(target).spawn();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn admin_id_gate_allows_only_configured_owner() {
        let owner = Some("123456789012345678");
        assert!(is_owner(Some(Id(123456789012345678)), owner));
        assert!(!is_owner(None, owner));
        assert!(!is_owner(Some(Id(0)), owner));
        assert!(!is_owner(Some(Id(123456789012345677)), owner));
        assert!(!is_owner(Some(Id(123456789012345679)), owner));
        // A build made without an owner has nobody in it.
        for nobody in [None, Some(""), Some("0"), Some("me")] {
            assert!(!is_owner(None, nobody) && !is_owner(Some(Id(0)), nobody) && !is_owner(Some(Id(123456789012345678)), nobody));
        }
    }

    #[test]
    fn feed_merge_deduplicates_and_preserves_entries() {
        let mut local = CrepuscoloFeed::seeded_default();
        let before_fixes = local.bug_fixes.len();
        let remote = CrepuscoloFeed {
            schema_version: 1,
            broadcasts: vec![BroadcastItem {
                id: 9001,
                title: "Maintenance".into(),
                message: "Restarting gateway".into(),
                severity: BroadcastSeverity::Warning,
                active: true,
                show_banner: true,
                created_at: "2026-12-09 20:30".into(),
                author: "Admin".into(),
            }],
            bug_fixes: vec![
                // Duplicate of existing seeded ID 1001 should not be added twice
                local.bug_fixes[0].clone(),
                BugFixItem {
                    id: 9002,
                    title: "New Fix".into(),
                    description: "Fixed edge case".into(),
                    version: "0.4.44".into(),
                    category: "Fixed".into(),
                    severity: BugSeverity::High,
                    status: BugStatus::Fixed,
                    component: "ui".into(),
                    pinned: false,
                    attachment: None,
                    created_at: "2026-12-09 20:31".into(),
                    author: "Admin".into(),
                },
            ],
            releases: Vec::new(),
        };
        assert_eq!(local.merge_remote(remote.clone()), 2);
        assert_eq!(local.bug_fixes.len(), before_fixes + 1);
        assert_eq!(local.broadcasts.len(), 1);
        // Second merge adds 0 duplicates
        assert_eq!(local.merge_remote(remote), 0);
    }

    #[test]
    fn markdown_release_announcement_includes_sha256_and_attachments() {
        let rel = ReleaseItem {
            id: 1,
            version: "0.4.44".into(),
            title: "Linux Mega Update".into(),
            channel: "Stable".into(),
            notes: "- Added Admin Console\n- Added Bug Fixes Page".into(),
            download_url: "https://example.com/crepuscolo.deb".into(),
            attachments: vec![AttachedFileMeta {
                filename: "crepuscolo_0.4.44_amd64.deb".into(),
                size_bytes: 18 * 1024 * 1024,
                sha256: "abcdef0123456789abcdef0123456789abcdef0123456789abcdef0123456789".into(),
                local_path: None,
                download_url: None,
            }],
            created_at: "2026-12-09 20:35".into(),
            author: "Admin".into(),
        };
        let md = format_release_markdown(&rel, "@everyone");
        assert!(md.starts_with("@everyone\n## "));
        assert!(md.contains("v0.4.44"));
        assert!(md.contains("crepuscolo_0.4.44_amd64.deb"));
        assert!(md.contains("18.00 MB"));
        assert!(md.contains("abcdef0123456789"));
    }

    #[test]
    fn webhook_and_feed_url_validators_enforce_safe_schemes() {
        assert!(allowed_webhook_url("https://discord.com/api/webhooks/123/abc"));
        assert!(!allowed_webhook_url("http://discord.com/api/webhooks/123/abc"));
        assert!(!allowed_webhook_url("https://evil.example/api/webhooks/123/abc"));
        assert!(allowed_feed_url("https://raw.githubusercontent.com/user/repo/main/feed.json"));
        assert!(allowed_feed_url("http://127.0.0.1:8080/feed.json"));
        assert!(!allowed_feed_url("http://example.com/feed.json"));
    }
}
