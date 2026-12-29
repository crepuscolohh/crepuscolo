//! Crepuscolo built-in plugins (native ports of Vencord, BetterDiscord and
//! Crepuscolo-original plugins).

use super::auto_correct::map_outside_code;
use crate::{ActionOutcome, Cx, MessageAction, Plugin, PluginMeta, SettingDef};
use chrono::{DateTime, Local, TimeZone, Utc};
use discord::model::{Id, Message, OutgoingMessage};
use rand::Rng;
use regex::Regex;
use std::sync::OnceLock;

// ---------------------------------------------------------------------------
// Helpers shared with the client UI
// ---------------------------------------------------------------------------

/// Discord epoch: 2015-01-01T00:00:00Z in ms.
pub const DISCORD_EPOCH_MS: u64 = 1_420_070_400_000;

/// Decode a Discord Snowflake ID into its UTC creation timestamp.
pub fn snowflake_created_at(id: Id) -> Option<DateTime<Local>> {
    let ms = (id.0 >> 22).checked_add(DISCORD_EPOCH_MS)?;
    let secs = (ms / 1000) as i64;
    let nanos = ((ms % 1000) * 1_000_000) as u32;
    Utc.timestamp_opt(secs, nanos).single().map(|dt| dt.with_timezone(&Local))
}

/// Format an elapsed voice call duration for CallTimer.
pub fn format_call_timer(secs: u64, format: &str) -> String {
    let h = secs / 3600;
    let m = (secs % 3600) / 60;
    let s = secs % 60;
    if format == "human" {
        if h > 0 {
            format!("{h}h {m}m {s}s")
        } else if m > 0 {
            format!("{m}m {s}s")
        } else {
            format!("{s}s")
        }
    } else {
        format!("{h:02}:{m:02}:{s:02}")
    }
}

/// Format a display name according to ShowMeYourName's `mode`.
pub fn format_show_name(nick_or_display: &str, username: &str, mode: &str) -> String {
    if username.is_empty() || nick_or_display.eq_ignore_ascii_case(username) {
        return nick_or_display.to_string();
    }
    match mode {
        "user_only" => format!("@{username}"),
        "user_nick" => format!("@{username} ({nick_or_display})"),
        _ => format!("{nick_or_display} (@{username})"),
    }
}

/// Validate a Discord user token locally before attempting login.
pub fn clean_and_validate_token(raw: &str) -> Result<String, &'static str> {
    let mut t = raw.trim();
    for prefix in ["Bearer ", "Bot ", "Authorization:", "token="] {
        if let Some(rest) = t.strip_prefix(prefix) {
            t = rest.trim();
        }
    }
    t = t.trim_matches(|c| c == '"' || c == '\'' || c == '`').trim();
    if t.is_empty() {
        return Err("Paste a Discord account token first.");
    }
    if t.starts_with("mfa.") {
        if t.len() < 40 {
            return Err("MFA token looks too short.");
        }
        return Ok(t.to_string());
    }
    let parts: Vec<&str> = t.split('.').collect();
    if parts.len() != 3 || parts.iter().any(|p| p.is_empty()) {
        return Err("Invalid token format (expected 3 dot-separated parts or mfa.*).");
    }
    Ok(t.to_string())
}

/// Format an enhanced timestamp for BetterTimestamps.
pub fn format_better_timestamp(iso: &str, hour24: bool, show_seconds: bool, always_full_date: bool, show_relative: bool) -> Option<String> {
    let dt = DateTime::parse_from_rfc3339(iso).ok()?.with_timezone(&Local);
    let now = Local::now();
    let time_fmt = match (hour24, show_seconds) {
        (true, true) => "%H:%M:%S",
        (true, false) => "%H:%M",
        (false, true) => "%-I:%M:%S %p",
        (false, false) => "%-I:%M %p",
    };
    let time_str = dt.format(time_fmt).to_string();
    let today = now.date_naive();
    let msg_date = dt.date_naive();
    let mut out = if always_full_date || (today - msg_date).num_days() > 1 || msg_date > today {
        format!("{} {}", dt.format("%d/%m/%Y"), time_str)
    } else if msg_date == today {
        time_str
    } else {
        format!("Yesterday at {time_str}")
    };
    if show_relative {
        let diff = (now - dt).num_seconds().max(0);
        let rel = if diff < 60 {
            format!("{diff}s ago")
        } else if diff < 3600 {
            format!("{}m ago", diff / 60)
        } else if diff < 86400 {
            format!("{}h ago", diff / 3600)
        } else {
            format!("{}d ago", diff / 86400)
        };
        out.push_str(&format!(" ({rel})"));
    }
    Some(out)
}

fn is_combining_mark(c: char) -> bool {
    let cp = c as u32;
    matches!(cp, 0x0300..=0x036F | 0x1AB0..=0x1AFF | 0x1DC0..=0x1DFF | 0x20D0..=0x20FF | 0xFE20..=0xFE2F)
}

fn strip_zalgo(text: &str, max_marks: usize) -> String {
    let mut out = String::with_capacity(text.len());
    let mut run = 0usize;
    for ch in text.chars() {
        if is_combining_mark(ch) {
            if run < max_marks {
                out.push(ch);
            }
            run += 1;
        } else {
            run = 0;
            out.push(ch);
        }
    }
    out
}

fn mock_text(input: &str) -> String {
    let mut upper = false;
    input
        .chars()
        .map(|c| {
            if c.is_alphabetic() {
                upper = !upper;
                if upper {
                    c.to_uppercase().to_string()
                } else {
                    c.to_lowercase().to_string()
                }
            } else {
                c.to_string()
            }
        })
        .collect()
}

fn vapor_text(input: &str) -> String {
    input
        .chars()
        .map(|c| match c {
            ' ' => '\u{3000}',
            '!'..='~' => char::from_u32(c as u32 + 0xFEE0).unwrap_or(c),
            other => other,
        })
        .collect()
}

fn url_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"https?://[^\s<>]+").expect("valid url regex"))
}

fn urlencode(s: &str) -> String {
    url::form_urlencoded::byte_serialize(s.as_bytes()).collect()
}

// ---------------------------------------------------------------------------
// 1. AntiZalgo
// ---------------------------------------------------------------------------
pub struct AntiZalgo;

impl Plugin for AntiZalgo {
    fn meta(&self) -> PluginMeta {
        PluginMeta {
            id: "AntiZalgo",
            name: "AntiZalgo",
            description: "Strips excessive Unicode combining diacritics (Zalgo spam) from incoming messages while preserving normal accented letters.",
            authors: &["Crepuscolo"],
            vencord_equivalent: Some("AntiZalgo"),
            default_enabled: false,
        }
    }

    fn settings(&self) -> Vec<SettingDef> {
        vec![SettingDef::number(
            "maxCombiningMarks",
            "Max accents per character",
            "Keep up to this many combining diacritical marks per base letter (1 preserves normal accents).",
            1.0,
            0.0,
            10.0,
        )]
    }

    fn message_create(&mut self, cx: &Cx, msg: &mut Message) {
        let max = cx.settings.number("maxCombiningMarks").round().clamp(0.0, 10.0) as usize;
        if msg.content.chars().any(is_combining_mark) {
            msg.content = strip_zalgo(&msg.content, max);
        }
    }

    fn message_update(&mut self, cx: &Cx, _old: &Message, new: &mut Message) {
        self.message_create(cx, new);
    }
}

// ---------------------------------------------------------------------------
// 2. AutoCapitalize
// ---------------------------------------------------------------------------
pub struct AutoCapitalize;

impl Plugin for AutoCapitalize {
    fn meta(&self) -> PluginMeta {
        PluginMeta {
            id: "AutoCapitalize",
            name: "AutoCapitalize",
            description: "Automatically capitalizes the first letter of outgoing messages and sentences (skips URLs, commands, mentions and code).",
            authors: &["Crepuscolo"],
            vencord_equivalent: None,
            default_enabled: false,
        }
    }

    fn settings(&self) -> Vec<SettingDef> {
        vec![SettingDef::bool(
            "capitalizeSentences",
            "Capitalize after sentences (. ! ?)",
            "Also capitalize the first letter after sentence-ending punctuation.",
            true,
        )]
    }

    fn before_send(&mut self, cx: &Cx, msg: &mut OutgoingMessage) -> bool {
        let trimmed = msg.content.trim_start();
        if trimmed.starts_with('/') || trimmed.starts_with("http://") || trimmed.starts_with("https://") || trimmed.starts_with("```") {
            return true;
        }
        let after_sent = cx.settings.bool("capitalizeSentences");
        let mut need_cap = true;
        msg.content = map_outside_code(&msg.content, |seg| {
            let mut out = String::with_capacity(seg.len());
            let mut chars = seg.chars().peekable();
            while let Some(ch) = chars.next() {
                if need_cap && ch.is_alphabetic() {
                    // Don't capitalize inside a URL token
                    if out.ends_with("http://") || out.ends_with("https://") {
                        out.push(ch);
                        need_cap = false;
                        continue;
                    }
                    for u in ch.to_uppercase() {
                        out.push(u);
                    }
                    need_cap = false;
                } else {
                    out.push(ch);
                    if after_sent && matches!(ch, '.' | '!' | '?') && chars.peek().is_some_and(|n| n.is_whitespace()) {
                        need_cap = true;
                    } else if !ch.is_whitespace() && !matches!(ch, '.' | '!' | '?') {
                        need_cap = false;
                    }
                }
            }
            out
        });
        true
    }
}

// ---------------------------------------------------------------------------
// 3. FixCodeblocks
// ---------------------------------------------------------------------------
pub struct FixCodeblocks;

impl Plugin for FixCodeblocks {
    fn meta(&self) -> PluginMeta {
        PluginMeta {
            id: "FixCodeblocks",
            name: "FixCodeblocks",
            description: "Automatically closes unclosed triple-backtick (```) code fences before sending so code snippets never break in chat.",
            authors: &["Crepuscolo"],
            vencord_equivalent: Some("FixCodeblockGap"),
            default_enabled: false,
        }
    }

    fn before_send(&mut self, _cx: &Cx, msg: &mut OutgoingMessage) -> bool {
        if msg.content.matches("```").count() % 2 == 1 {
            if !msg.content.ends_with('\n') {
                msg.content.push('\n');
            }
            msg.content.push_str("```");
        }
        true
    }
}

// ---------------------------------------------------------------------------
// 4. QuickCommands
// ---------------------------------------------------------------------------
pub struct QuickCommands;

impl Plugin for QuickCommands {
    fn meta(&self) -> PluginMeta {
        PluginMeta {
            id: "QuickCommands",
            name: "QuickCommands",
            description: "Client-side text commands before send: /shrug, /tableflip, /unflip, /lenny, /disapprove, /me, /spoiler, /reverse, /clap, /vapor, /mock.",
            authors: &["Crepuscolo"],
            vencord_equivalent: None,
            default_enabled: false,
        }
    }

    fn settings(&self) -> Vec<SettingDef> {
        vec![SettingDef::bool(
            "mockContextAction",
            "Show 'Copy Mocked' in message menu",
            "Add a right-click action on messages to copy their text in aLtErNaTiNg CaPs.",
            true,
        )]
    }

    fn before_send(&mut self, _cx: &Cx, msg: &mut OutgoingMessage) -> bool {
        let trimmed = msg.content.trim();
        let (cmd, rest) = match trimmed.split_once(char::is_whitespace) {
            Some((c, r)) => (c, r.trim()),
            None => (trimmed, ""),
        };
        let suffix = |icon: &str| {
            if rest.is_empty() {
                icon.to_string()
            } else {
                format!("{rest} {icon}")
            }
        };
        let replaced = match cmd {
            "/shrug" => Some(suffix("¯\\_(ツ)_/¯")),
            "/tableflip" => Some(suffix("(╯°□°)╯︵ ┻━┻")),
            "/unflip" => Some(suffix("┬─┬ノ( º _ ºノ)")),
            "/lenny" => Some(suffix("( ͡° ͜ʖ ͡°)")),
            "/disapprove" => Some(suffix("ಠ_ಠ")),
            "/me" if !rest.is_empty() => Some(format!("*{rest}*")),
            "/spoiler" if !rest.is_empty() => Some(format!("||{rest}||")),
            "/reverse" if !rest.is_empty() => Some(rest.chars().rev().collect()),
            "/clap" if !rest.is_empty() => Some(rest.split_whitespace().collect::<Vec<_>>().join(" 👏 ")),
            "/vapor" if !rest.is_empty() => Some(vapor_text(rest)),
            "/mock" if !rest.is_empty() => Some(mock_text(rest)),
            _ => None,
        };
        if let Some(new_content) = replaced {
            msg.content = new_content;
        }
        true
    }

    fn message_actions(&self, cx: &Cx, msg: &Message) -> Vec<MessageAction> {
        if cx.settings.bool("mockContextAction") && !msg.content.trim().is_empty() {
            vec![MessageAction { id: "copy_mocked", label: "Copy Mocked".into(), danger: false }]
        } else {
            Vec::new()
        }
    }

    fn run_message_action(&mut self, _cx: &Cx, action: &str, msg: &mut Message) -> ActionOutcome {
        if action == "copy_mocked" {
            ActionOutcome::CopyText(mock_text(&msg.content))
        } else {
            ActionOutcome::Nothing
        }
    }
}

// ---------------------------------------------------------------------------
// 5. SpoilerAll
// ---------------------------------------------------------------------------
pub struct SpoilerAll;

impl Plugin for SpoilerAll {
    fn meta(&self) -> PluginMeta {
        PluginMeta {
            id: "SpoilerAll",
            name: "SpoilerAll",
            description: "Automatically wraps every outgoing message in ||spoilers|| (either whole message or every single word individually).",
            authors: &["Crepuscolo"],
            vencord_equivalent: None,
            default_enabled: false,
        }
    }

    fn settings(&self) -> Vec<SettingDef> {
        vec![SettingDef::select(
            "mode",
            "Spoiler mode",
            "How outgoing messages should be wrapped.",
            "whole",
            &[("whole", "Whole message"), ("word", "Word by word")],
        )]
    }

    fn before_send(&mut self, cx: &Cx, msg: &mut OutgoingMessage) -> bool {
        let trimmed = msg.content.trim();
        if trimmed.is_empty() || (trimmed.starts_with("||") && trimmed.ends_with("||")) {
            return true;
        }
        if cx.settings.text("mode") == "word" {
            msg.content = msg
                .content
                .split_whitespace()
                .map(|w| if w.starts_with("||") && w.ends_with("||") { w.to_string() } else { format!("||{w}||") })
                .collect::<Vec<_>>()
                .join(" ");
        } else {
            msg.content = format!("||{}||", msg.content);
        }
        true
    }
}

// ---------------------------------------------------------------------------
// 6. SilentMessageToggle
// ---------------------------------------------------------------------------
pub struct SilentMessageToggle;

impl Plugin for SilentMessageToggle {
    fn meta(&self) -> PluginMeta {
        PluginMeta {
            id: "SilentMessageToggle",
            name: "SilentMessageToggle",
            description: "Adds a button in the chat box to send messages silently without triggering push notifications.",
            authors: &["Crepuscolo"],
            vencord_equivalent: Some("SilentMessageToggle"),
            default_enabled: false,
        }
    }

    fn settings(&self) -> Vec<SettingDef> {
        vec![
            SettingDef::bool(
                "active",
                "Silent mode active",
                "Send outgoing messages with no notification pings (can be toggled directly from the chat bar).",
                false,
            ),
            SettingDef::bool(
                "autoDisable",
                "Auto-disable after sending",
                "Automatically turn silent mode back off after sending a single message.",
                true,
            ),
        ]
    }

    fn before_send(&mut self, cx: &Cx, msg: &mut OutgoingMessage) -> bool {
        if cx.settings.bool("active") {
            msg.flags |= 1 << 12; // SUPPRESS_NOTIFICATIONS
        }
        true
    }
}

// ---------------------------------------------------------------------------
// 7. AnonymiseFileNames
// ---------------------------------------------------------------------------
pub struct AnonymiseFileNames;

impl Plugin for AnonymiseFileNames {
    fn meta(&self) -> PluginMeta {
        PluginMeta {
            id: "AnonymiseFileNames",
            name: "AnonymiseFileNames",
            description: "Renames uploaded files before sending (keeping their extension) so private local filenames are never exposed.",
            authors: &["Crepuscolo"],
            vencord_equivalent: Some("AnonymiseFileNames"),
            default_enabled: false,
        }
    }

    fn settings(&self) -> Vec<SettingDef> {
        vec![
            SettingDef::select(
                "method",
                "Naming method",
                "How uploaded file names are generated.",
                "random",
                &[
                    ("random", "Random alphanumeric"),
                    ("timestamp", "Timestamp"),
                    ("consistent", "Fixed custom name"),
                ],
            ),
            SettingDef::number("randomLength", "Random name length", "Number of characters for random names.", 8.0, 4.0, 32.0),
            SettingDef::text_default("consistentName", "Fixed custom name", "Base name used when Naming method is set to Fixed custom name.", "file", "file", false),
        ]
    }

    fn before_send(&mut self, cx: &Cx, msg: &mut OutgoingMessage) -> bool {
        if msg.uploads.is_empty() {
            return true;
        }
        const ALPHA: &[u8] = b"abcdefghijklmnopqrstuvwxyz0123456789";
        let method = cx.settings.text("method");
        let len = cx.settings.number("randomLength").round().clamp(4.0, 32.0) as usize;
        let fixed = {
            let s = cx.settings.text("consistentName");
            if s.trim().is_empty() { "file".to_string() } else { s.trim().to_string() }
        };
        let mut rng = rand::thread_rng();
        for (idx, up) in msg.uploads.iter_mut().enumerate() {
            let ext = std::path::Path::new(&up.filename)
                .extension()
                .and_then(|e| e.to_str())
                .map(|e| format!(".{e}"))
                .unwrap_or_default();
            let stem = match method.as_str() {
                "timestamp" => format!("{}_{}", Utc::now().timestamp_millis(), idx),
                "consistent" => {
                    if idx == 0 {
                        fixed.clone()
                    } else {
                        format!("{fixed}_{idx}")
                    }
                }
                _ => (0..len).map(|_| ALPHA[rng.gen_range(0..ALPHA.len())] as char).collect(),
            };
            up.filename = format!("{stem}{ext}");
        }
        true
    }
}

// ---------------------------------------------------------------------------
// 8. CopyQuote
// ---------------------------------------------------------------------------
pub struct CopyQuote;

impl Plugin for CopyQuote {
    fn meta(&self) -> PluginMeta {
        PluginMeta {
            id: "CopyQuote",
            name: "CopyQuote",
            description: "Adds \"Copy Formatted Quote\" and \"Copy All URLs\" to every message's right-click menu.",
            authors: &["Crepuscolo"],
            vencord_equivalent: None,
            default_enabled: false,
        }
    }

    fn message_actions(&self, _cx: &Cx, msg: &Message) -> Vec<MessageAction> {
        let mut out = vec![MessageAction { id: "copy_quote", label: "Copy Formatted Quote".into(), danger: false }];
        if url_re().is_match(&msg.content) || !msg.attachments.is_empty() {
            out.push(MessageAction { id: "copy_urls", label: "Copy All URLs".into(), danger: false });
        }
        out
    }

    fn run_message_action(&mut self, _cx: &Cx, action: &str, msg: &mut Message) -> ActionOutcome {
        match action {
            "copy_quote" => {
                let link = match msg.guild_id {
                    Some(g) => format!("https://discord.com/channels/{}/{}/{}", g.0, msg.channel_id.0, msg.id.0),
                    None => format!("https://discord.com/channels/@me/{}/{}", msg.channel_id.0, msg.id.0),
                };
                let quoted: String = msg.content.lines().map(|l| format!("> {l}")).collect::<Vec<_>>().join("\n");
                ActionOutcome::CopyText(format!("{quoted}\n— {} ({link})", msg.author.display_name()))
            }
            "copy_urls" => {
                let mut urls: Vec<String> = url_re().find_iter(&msg.content).map(|m| m.as_str().to_string()).collect();
                for a in &msg.attachments {
                    if !a.url.is_empty() {
                        urls.push(a.url.clone());
                    }
                }
                ActionOutcome::CopyText(urls.join("\n"))
            }
            _ => ActionOutcome::Nothing,
        }
    }
}

// ---------------------------------------------------------------------------
// 9. TranslateMessage
// ---------------------------------------------------------------------------
pub struct TranslateMessage;

impl Plugin for TranslateMessage {
    fn meta(&self) -> PluginMeta {
        PluginMeta {
            id: "TranslateMessage",
            name: "TranslateMessage",
            description: "Adds \"Translate Message\" to every message's right-click menu (Google Translate or DeepL, auto-detects source language).",
            authors: &["Crepuscolo"],
            vencord_equivalent: Some("Translate"),
            default_enabled: false,
        }
    }

    fn settings(&self) -> Vec<SettingDef> {
        vec![
            SettingDef::select(
                "service",
                "Translation service",
                "Which translator opens when clicking Translate Message.",
                "google",
                &[("google", "Google Translate"), ("deepl", "DeepL")],
            ),
            SettingDef::select(
                "targetLanguage",
                "Target language",
                "Language to translate messages into.",
                "it",
                &[
                    ("it", "Italiano"),
                    ("en", "English"),
                    ("es", "Espa\u{00f1}ol"),
                    ("fr", "Fran\u{00e7}ais"),
                    ("de", "Deutsch"),
                    ("pt", "Portugu\u{00ea}s"),
                ],
            ),
        ]
    }

    fn message_actions(&self, _cx: &Cx, msg: &Message) -> Vec<MessageAction> {
        if msg.content.trim().is_empty() {
            Vec::new()
        } else {
            vec![MessageAction { id: "translate_message", label: "Translate Message".into(), danger: false }]
        }
    }

    fn run_message_action(&mut self, cx: &Cx, action: &str, msg: &mut Message) -> ActionOutcome {
        if action != "translate_message" {
            return ActionOutcome::Nothing;
        }
        let lang = cx.settings.text("targetLanguage");
        let lang = if lang.is_empty() { "it" } else { lang.as_str() };
        let enc = urlencode(&msg.content);
        let url = if cx.settings.text("service") == "deepl" {
            format!("https://www.deepl.com/translator#auto/{lang}/{enc}")
        } else {
            format!("https://translate.google.com/?sl=auto&tl={lang}&text={enc}&op=translate")
        };
        ActionOutcome::OpenUrl(url)
    }
}

// ---------------------------------------------------------------------------
// 10. ReverseImageSearch
// ---------------------------------------------------------------------------
pub struct ReverseImageSearch;

fn first_image_url(msg: &Message) -> Option<String> {
    for a in &msg.attachments {
        let is_img = a.content_type.as_deref().is_some_and(|c| c.starts_with("image/"))
            || ["png", "jpg", "jpeg", "gif", "webp"].iter().any(|e| a.filename.to_ascii_lowercase().ends_with(e));
        if is_img && !a.url.is_empty() {
            return Some(a.url.clone());
        }
    }
    for e in &msg.embeds {
        if let Some(img) = &e.image {
            if !img.url.is_empty() {
                return Some(img.url.clone());
            }
        }
        if let Some(th) = &e.thumbnail {
            if !th.url.is_empty() {
                return Some(th.url.clone());
            }
        }
    }
    None
}

impl Plugin for ReverseImageSearch {
    fn meta(&self) -> PluginMeta {
        PluginMeta {
            id: "ReverseImageSearch",
            name: "ReverseImageSearch",
            description: "Adds \"Reverse Image Search\" (Google Lens, SauceNAO, TinEye, Yandex) to the right-click menu of messages containing images.",
            authors: &["Crepuscolo"],
            vencord_equivalent: Some("ReverseImageSearch"),
            default_enabled: false,
        }
    }

    fn settings(&self) -> Vec<SettingDef> {
        vec![SettingDef::select(
            "engine",
            "Search engine",
            "Which reverse image search service opens when clicked.",
            "lens",
            &[
                ("lens", "Google Lens"),
                ("saucenao", "SauceNAO"),
                ("tineye", "TinEye"),
                ("yandex", "Yandex Images"),
            ],
        )]
    }

    fn message_actions(&self, _cx: &Cx, msg: &Message) -> Vec<MessageAction> {
        if first_image_url(msg).is_some() {
            vec![MessageAction { id: "reverse_image_search", label: "Reverse Image Search".into(), danger: false }]
        } else {
            Vec::new()
        }
    }

    fn run_message_action(&mut self, cx: &Cx, action: &str, msg: &mut Message) -> ActionOutcome {
        if action != "reverse_image_search" {
            return ActionOutcome::Nothing;
        }
        let Some(img) = first_image_url(msg) else { return ActionOutcome::Nothing };
        let enc = urlencode(&img);
        let url = match cx.settings.text("engine").as_str() {
            "saucenao" => format!("https://saucenao.com/search.php?url={enc}"),
            "tineye" => format!("https://tineye.com/search?url={enc}"),
            "yandex" => format!("https://yandex.com/images/search?rpt=imageview&url={enc}"),
            _ => format!("https://lens.google.com/uploadbyurl?url={enc}"),
        };
        ActionOutcome::OpenUrl(url)
    }
}

// ---------------------------------------------------------------------------
// 11. ViewRaw
// ---------------------------------------------------------------------------
pub struct ViewRaw;

impl Plugin for ViewRaw {
    fn meta(&self) -> PluginMeta {
        PluginMeta {
            id: "ViewRaw",
            name: "ViewRaw",
            description: "Adds \"View Raw\" and \"Copy Raw Markdown\" to every message's right-click menu to inspect exact markdown, IDs and metadata.",
            authors: &["Crepuscolo"],
            vencord_equivalent: Some("ViewRaw"),
            default_enabled: false,
        }
    }

    fn message_actions(&self, _cx: &Cx, _msg: &Message) -> Vec<MessageAction> {
        vec![
            MessageAction { id: "view_raw", label: "View Raw".into(), danger: false },
            MessageAction { id: "copy_raw", label: "Copy Raw Markdown".into(), danger: false },
        ]
    }

    fn run_message_action(&mut self, _cx: &Cx, action: &str, msg: &mut Message) -> ActionOutcome {
        match action {
            "copy_raw" => ActionOutcome::CopyText(msg.content.clone()),
            "view_raw" => {
                let mut lines = vec![
                    format!("Message ID:  {}", msg.id.0),
                    format!("Channel ID:  {}", msg.channel_id.0),
                    format!("Server ID:   {}", msg.guild_id.map_or_else(|| "DM".into(), |g| g.0.to_string())),
                    format!("Author:      {} ({})", msg.author.username, msg.author.id.0),
                    format!("Created:     {}", msg.timestamp),
                ];
                if let Some(ed) = &msg.edited_timestamp {
                    lines.push(format!("Edited:      {ed}"));
                }
                lines.push(format!("Type:        {} | Flags: {} | Pinned: {}", msg.kind, msg.flags, msg.pinned));
                if !msg.attachments.is_empty() {
                    lines.push(format!("Attachments: {}", msg.attachments.len()));
                    for a in &msg.attachments {
                        lines.push(format!("  - {} ({} bytes): {}", a.filename, a.size, a.url));
                    }
                }
                if !msg.embeds.is_empty() {
                    lines.push(format!("Embeds:      {}", msg.embeds.len()));
                }
                if !msg.reactions.is_empty() {
                    lines.push(format!("Reactions:   {}", msg.reactions.len()));
                }
                lines.push(String::new());
                lines.push("--- RAW CONTENT ---".into());
                lines.push(msg.content.clone());
                if !msg.meta.edit_history.is_empty() {
                    lines.push(String::new());
                    lines.push("--- EDIT HISTORY ---".into());
                    for edit in &msg.meta.edit_history {
                        let ts = edit.timestamp.as_deref().unwrap_or("-");
                        lines.push(format!("[{ts}] {}", edit.content));
                    }
                }
                ActionOutcome::ShowTextModal {
                    title: format!("Raw Message {}", msg.id.0),
                    content: lines.join("\n"),
                }
            }
            _ => ActionOutcome::Nothing,
        }
    }
}

// ---------------------------------------------------------------------------
// 12. CopyIDs
// ---------------------------------------------------------------------------
pub struct CopyIDs;

impl Plugin for CopyIDs {
    fn meta(&self) -> PluginMeta {
        PluginMeta {
            id: "CopyIDs",
            name: "CopyIDs",
            description: "Adds quick \"Copy Author ID\" and \"Copy Message & Channel IDs\" entries directly to message right-click menus.",
            authors: &["Crepuscolo"],
            vencord_equivalent: Some("CopyUserURLs / DevIDs"),
            default_enabled: false,
        }
    }

    fn message_actions(&self, _cx: &Cx, _msg: &Message) -> Vec<MessageAction> {
        vec![
            MessageAction { id: "copy_author_id", label: "Copy Author ID".into(), danger: false },
            MessageAction { id: "copy_all_ids", label: "Copy Message & Channel IDs".into(), danger: false },
        ]
    }

    fn run_message_action(&mut self, _cx: &Cx, action: &str, msg: &mut Message) -> ActionOutcome {
        match action {
            "copy_author_id" => ActionOutcome::CopyText(msg.author.id.0.to_string()),
            "copy_all_ids" => {
                let mut s = String::new();
                if let Some(g) = msg.guild_id {
                    s.push_str(&format!("guild={} ", g.0));
                }
                s.push_str(&format!("channel={} message={} author={}", msg.channel_id.0, msg.id.0, msg.author.id.0));
                ActionOutcome::CopyText(s)
            }
            _ => ActionOutcome::Nothing,
        }
    }
}

// ---------------------------------------------------------------------------
// Client-integrated plugins (behaviour implemented in apps/rustcord)
// ---------------------------------------------------------------------------

macro_rules! client_plugin {
    ($struct_name:ident, $id:expr, $name:expr, $desc:expr, $vencord:expr, $default_enabled:expr, $settings:expr) => {
        pub struct $struct_name;
        impl Plugin for $struct_name {
            fn meta(&self) -> PluginMeta {
                PluginMeta {
                    id: $id,
                    name: $name,
                    description: $desc,
                    authors: &["Crepuscolo"],
                    vencord_equivalent: $vencord,
                    default_enabled: $default_enabled,
                }
            }
            fn settings(&self) -> Vec<SettingDef> {
                $settings
            }
        }
    };
}

client_plugin!(
    CallTimer,
    "CallTimer",
    "CallTimer",
    "Displays how long you have been in your current voice call inside the Voice Connected panel.",
    Some("CallTimer"),
    true,
    vec![SettingDef::select(
        "format",
        "Timer format",
        "How the elapsed call duration is displayed.",
        "stopwatch",
        &[("stopwatch", "Stopwatch (01:23:45)"), ("human", "Human (1h 23m 45s)")],
    )]
);

client_plugin!(
    VoiceLogs,
    "VoiceLogs",
    "VoiceLogs",
    "Records voice channel joins, leaves and moves during your session; inspect the log anytime from the Voice Panel or Top Bar.",
    Some("VoiceChannelLogs"),
    true,
    vec![
        SettingDef::number("maxEntries", "Max history entries", "How many recent voice activity lines to keep in memory.", 200.0, 20.0, 2000.0),
        SettingDef::bool("logAllServers", "Track all servers (not only current call)", "Log voice joins/leaves across every server you are in, or only your active voice channel.", false),
    ]
);

client_plugin!(
    FakeDeafen,
    "FakeDeafen",
    "FakeDeafen",
    "Makes you appear muted and/or deafened to others in voice calls while keeping your microphone and audio active.",
    Some("FakeDeafen"),
    false,
    vec![
        SettingDef::bool("active", "Active", "Spoof your voice state right now (can also be toggled quickly from the voice panel or voice menus).", false),
        SettingDef::bool("fakeMute", "Fake mute", "Show as muted to others in voice calls while your microphone stays active.", true),
        SettingDef::bool("fakeDeafen", "Fake deafen", "Show as deafened to others in voice calls while you can still hear everyone.", true),
        SettingDef::text("ignoreChannels", "Ignored channels", "Voice channel IDs where your real mute and deafen state is reported, comma separated.", "123456789012345678, ...", false),
    ]
);

client_plugin!(
    TokenLogin,
    "TokenLogin",
    "TokenLogin",
    "Log in directly with a Discord user token, add token accounts to Switch Accounts, and inspect token ID/creation date locally.",
    None,
    true,
    vec![
        SettingDef::bool("rememberByDefault", "Remember account by default", "Keep token logins in Switch Accounts (system keyring) by default.", true),
        SettingDef::bool("allowCopyActiveToken", "Show 'Copy Active Token' button", "Allow copying your own active session token from the Token Login dialog (always disabled in Streamer Mode).", false),
    ]
);

client_plugin!(
    MemberCount,
    "MemberCount",
    "MemberCount",
    "Displays the server's live Online and Total member counts at the top of the member list.",
    Some("MemberCount"),
    true,
    vec![
        SettingDef::bool("showOnline", "Show online count", "Display the number of currently online members.", true),
        SettingDef::bool("showTotal", "Show total members", "Display the total server member count.", true),
    ]
);

client_plugin!(
    VoiceEvents,
    "VoiceEvents",
    "VoiceEvents",
    "Shows a toast notification with the user's name whenever someone joins, leaves or starts streaming in your voice channel.",
    None,
    false,
    vec![
        SettingDef::bool("notifyJoin", "Notify on join", "Show a toast when someone joins your voice channel.", true),
        SettingDef::bool("notifyLeave", "Notify on leave", "Show a toast when someone leaves your voice channel.", true),
        SettingDef::bool("notifyStream", "Notify on Go Live", "Show a toast when someone in your call starts or stops streaming.", true),
    ]
);

client_plugin!(
    CreationDate,
    "CreationDate",
    "CreationDate",
    "Displays every user's Discord account creation date (from their Snowflake ID) and one-click Copy Avatar / Banner URL buttons in profile cards.",
    Some("ViewIcons"),
    true,
    vec![
        SettingDef::bool("showCreationDate", "Show account creation date", "Show when the Discord account was created on profile cards.", true),
        SettingDef::bool("showCopyAssetUrls", "Show Copy Avatar / Banner buttons", "Add quick buttons on profile cards to copy avatar and banner URLs.", true),
    ]
);

client_plugin!(
    MoreAccounts,
    "MoreAccounts",
    "MoreAccounts",
    "Raises the Switch Accounts limit from Discord's 5 up to 25 accounts and enables quick switching from the Top-Right Bar.",
    None,
    true,
    vec![SettingDef::number("maxAccounts", "Maximum saved accounts", "How many accounts can be kept in Switch Accounts at once (5-50).", 25.0, 5.0, 50.0)]
);

client_plugin!(
    AutoIdleMute,
    "AutoIdleMute",
    "AutoIdleMute",
    "Automatically mutes, deafens, or enables FakeDeafen after a configurable number of idle minutes while connected to voice.",
    None,
    false,
    vec![
        SettingDef::number("idleMinutes", "Idle timeout (minutes)", "Minutes with no keyboard or mouse input in Crepuscolo before triggering.", 10.0, 1.0, 120.0),
        SettingDef::select(
            "idleAction",
            "Action on idle",
            "What to toggle automatically when the idle timeout is reached.",
            "mute",
            &[
                ("mute", "Mute microphone"),
                ("deafen", "Mute & deafen"),
                ("fake_deafen", "Activate FakeDeafen"),
            ],
        ),
    ]
);

client_plugin!(
    BetterFolders,
    "BetterFolders",
    "BetterFolders",
    "Automatically closes other open server folders whenever you expand a folder in the server rail.",
    None,
    false,
    vec![SettingDef::bool("closeOthers", "Close other folders automatically", "Keep only one server folder expanded at a time.", true)]
);

client_plugin!(
    CleanComposer,
    "CleanComposer",
    "CleanComposer",
    "Hides clutter buttons (Nitro Gift, Stickers, GIF or Apps) from the message box for a cleaner chat bar.",
    None,
    false,
    vec![
        SettingDef::bool("hideGift", "Hide Nitro Gift button", "Remove the gift box button from the chat bar.", true),
        SettingDef::bool("hideSticker", "Hide Sticker button", "Remove the sticker picker button.", false),
        SettingDef::bool("hideGif", "Hide GIF button", "Remove the GIF picker button.", false),
        SettingDef::bool("hideApps", "Hide Apps button", "Remove the Apps launcher button.", false),
    ]
);

client_plugin!(
    CustomTopBar,
    "CustomTopBar",
    "CustomTopBar",
    "Shows the customizable Crepuscolo Quick Action Bar in the top-right title bar (click the Customize button on the bar to toggle each tool).",
    None,
    true,
    vec![SettingDef::bool("showPillFrame", "Draw framed pill container", "Wrap the top-right quick buttons inside a subtle bordered pill strip.", true)]
);

client_plugin!(
    BetterTimestamps,
    "BetterTimestamps",
    "BetterTimestamps",
    "Enhances message timestamps with seconds, full dates (even for today's messages) and optional relative time.",
    Some("ShowSeconds"),
    false,
    vec![
        SettingDef::bool("showSeconds", "Show seconds", "Display HH:MM:SS instead of HH:MM.", true),
        SettingDef::bool("alwaysFullDate", "Always show full date", "Show DD/MM/YYYY even on messages from today or yesterday.", false),
        SettingDef::bool("showRelative", "Append relative time", "Show e.g. \"(5m ago)\" next to the timestamp.", false),
    ]
);

client_plugin!(
    CharacterCounter,
    "CharacterCounter",
    "CharacterCounter",
    "Shows a live character counter (e.g. 120 / 2000) in the chat box that highlights when approaching or exceeding Discord's limit.",
    None,
    false,
    vec![
        SettingDef::number("limit", "Character limit", "2000 for standard accounts, 4000 for Nitro.", 2000.0, 500.0, 4000.0),
        SettingDef::bool("onlyWhenTyping", "Only show while typing", "Hide the counter when the message box is empty.", false),
    ]
);

client_plugin!(
    FollowVoiceUser,
    "FollowVoiceUser",
    "FollowVoiceUser",
    "Automatically moves you into the same voice channel whenever a chosen target User ID joins or switches voice channels.",
    Some("FollowUser"),
    false,
    vec![
        SettingDef::text("targetUserId", "Target User ID", "Discord User ID of the person to follow across voice channels (right-click their message -> Copy Author ID).", "e.g. 123456789012345678", false),
        SettingDef::bool("onlyWhenInVoice", "Only follow while already in a voice channel", "Avoid automatically joining voice if you are not currently in a call.", true),
    ]
);

client_plugin!(
    ServerInfo,
    "ServerInfo",
    "ServerInfo",
    "Adds a Server Info button to the server header displaying Server ID, creation date, channels, roles, boosts and quick copy tools.",
    Some("ServerInfo"),
    true,
    Vec::new()
);

client_plugin!(
    ShowMeYourName,
    "ShowMeYourName",
    "ShowMeYourName",
    "Shows a user's real @username next to their server nickname in chat so you always know who is talking.",
    Some("ShowMeYourName"),
    false,
    vec![
        SettingDef::select(
            "mode",
            "Display format",
            "How nicknames and @usernames are combined.",
            "nick_user",
            &[
                ("nick_user", "Nickname (@username)"),
                ("user_nick", "@username (Nickname)"),
                ("user_only", "@username only"),
            ],
        ),
        SettingDef::bool("inReplies", "Apply to reply previews", "Also format usernames in reply bars.", true),
    ]
);

client_plugin!(
    NoBlockedMessages,
    "NoBlockedMessages",
    "NoBlockedMessages",
    "Completely hides messages from blocked users instead of rendering \"1 blocked message\" placeholder bars in chat.",
    Some("NoBlockedMessages"),
    false,
    vec![SettingDef::bool("hideIgnored", "Hide replies to blocked users", "Also suppress reply previews referencing messages from blocked users.", true)]
);

client_plugin!(
    ShowHiddenChannels,
    "ShowHiddenChannels",
    "ShowHiddenChannels",
    "Shows hidden server channels in the sidebar with a lock badge and displays their topic, creation date and access roles on click.",
    Some("ShowHiddenChannels"),
    false,
    vec![
        SettingDef::bool("showVoiceChannels", "Show hidden voice channels", "Also reveal locked voice and stage channels you cannot join.", true),
        SettingDef::bool("showTopic", "Show channel topic & permissions", "Display the channel's topic, slowmode, creation date and role access list when clicked.", true),
    ]
);

client_plugin!(
    MessageClickActions,
    "MessageClickActions",
    "MessageClickActions",
    "Double-click your messages to edit, double-click others' messages to reply, hold Backspace + click to delete, or use the quick delete button on hover.",
    Some("MessageClickActions"),
    false,
    vec![
        SettingDef::bool("enableDoubleClickToEdit", "Double-click to edit", "Double-click any of your own messages to start editing.", true),
        SettingDef::bool("enableDoubleClickToReply", "Double-click to reply", "Double-click someone else's message to reply to it.", true),
        SettingDef::bool("enableDeleteOnClick", "Backspace + click to delete", "Hold Backspace and click a message you can delete to remove it immediately.", true),
        SettingDef::bool("showQuickDeleteButton", "Quick Delete in hover bar", "Show a red trash button directly on the message hover toolbar.", true),
    ]
);

client_plugin!(
    RelationshipNotifier,
    "RelationshipNotifier",
    "RelationshipNotifier",
    "Notifies you when someone removes you as a friend, cancels a friend request, or kicks/bans you from a server.",
    Some("RelationshipNotifier"),
    false,
    vec![
        SettingDef::bool("friends", "Friend removals", "Notify when a friend removes you.", true),
        SettingDef::bool("friendRequestCancels", "Cancelled friend requests", "Notify when a pending friend request is cancelled or declined.", true),
        SettingDef::bool("servers", "Server removals", "Notify when a server disappears from your list (kick, ban or deletion).", true),
    ]
);

client_plugin!(
    RoleColorEverywhere,
    "RoleColorEverywhere",
    "RoleColorEverywhere",
    "Applies each member's highest server role color to reply previews and typing indicators in chat.",
    Some("RoleColorEverywhere"),
    false,
    vec![
        SettingDef::bool("colorReplies", "Color reply preview author names", "Tint the author name above replied messages with their highest server role color.", true),
        SettingDef::bool("colorTyping", "Color typing indicator names", "Tint usernames in the 'is typing...' bar using their server role color.", true),
    ]
);

client_plugin!(
    BypassLeavingWarning,
    "BypassLeavingWarning",
    "BypassLeavingWarning",
    "Skips the \"Leaving Crepuscolo\" dialog for external links (all links or a custom list of trusted domains).",
    Some("Untrack / SkipExternalWarning"),
    false,
    vec![
        SettingDef::bool("skipAll", "Skip warning for all external links", "Open any clicked URL immediately without showing the confirmation dialog.", false),
        SettingDef::text_default(
            "extraTrustedDomains",
            "Extra trusted domains",
            "Comma-separated domains always opened without asking when 'Skip all' is off.",
            "github.com, youtube.com, youtu.be, twitch.tv, reddit.com, steamcommunity.com",
            "github.com, youtube.com, ...",
            false,
        ),
    ]
);

client_plugin!(
    ReadAllNotifications,
    "ReadAllNotifications",
    "ReadAllNotifications",
    "Adds a compact \"Read All\" button at the top of the server list to clear all unread badges in one click.",
    Some("ReadAllNotificationsButton"),
    true,
    vec![SettingDef::bool("includeDms", "Also mark DMs as read", "Clear unread indicators on Direct Messages and Group DMs too.", true)]
);

client_plugin!(
    VoiceDisconnectAlert,
    "VoiceDisconnectAlert",
    "VoiceDisconnectAlert",
    "Shows a prominent toast notification if you are moved to another voice channel or disconnected from a call.",
    None,
    false,
    vec![
        SettingDef::bool("notifyOnMove", "Alert when moved to another channel", "Show a toast showing which voice channel you were moved to.", true),
        SettingDef::bool("notifyOnDisconnect", "Alert when disconnected from voice", "Show a warning toast when your voice session ends unexpectedly.", true),
    ]
);

client_plugin!(
    HideDMs,
    "HideDMs",
    "HideDMs",
    "Hides the Direct Messages list in the Home sidebar to keep private conversations off-screen.",
    None,
    false,
    vec![SettingDef::bool("onlyInStreamerMode", "Only hide while Streamer Mode is active", "When enabled, DMs stay visible normally and automatically hide whenever Streamer Mode is turned on.", false)]
);

client_plugin!(
    BlurNSFW,
    "BlurNSFW",
    "BlurNSFW",
    "Covers image and video attachments in NSFW channels (or all channels) behind a click-to-reveal spoiler overlay.",
    None,
    false,
    vec![SettingDef::bool("blurAllChannels", "Cover media in ALL channels", "Apply the click-to-reveal shield to every channel, not only age-restricted (NSFW) ones.", false)]
);

// ---------------------------------------------------------------------------
// Crepuscolo Expansion Pack (Plugins 51–60)
// ---------------------------------------------------------------------------

/// Transform outgoing message text according to `TextTransformer`'s selected mode.
pub fn transform_text(input: &str, mode: &str) -> String {
    match mode {
        "mocking" => {
            let mut upper = false;
            input
                .chars()
                .map(|c| {
                    if c.is_alphabetic() {
                        upper = !upper;
                        if upper {
                            c.to_uppercase().next().unwrap_or(c)
                        } else {
                            c.to_lowercase().next().unwrap_or(c)
                        }
                    } else {
                        c
                    }
                })
                .collect()
        }
        "smallcaps" => input
            .chars()
            .map(|c| match c.to_ascii_lowercase() {
                'a' => 'ᴀ',
                'b' => 'ʙ',
                'c' => 'ᴄ',
                'd' => 'ᴅ',
                'e' => 'ᴇ',
                'f' => 'ꜰ',
                'g' => 'ɢ',
                'h' => 'ʜ',
                'i' => 'ɪ',
                'j' => 'ᴊ',
                'k' => 'ᴋ',
                'l' => 'ʟ',
                'm' => 'ᴍ',
                'n' => 'ɴ',
                'o' => 'ᴏ',
                'p' => 'ᴘ',
                'q' => 'ǫ',
                'r' => 'ʀ',
                's' => 'ꜱ',
                't' => 'ᴛ',
                'u' => 'ᴜ',
                'v' => 'ᴠ',
                'w' => 'ᴡ',
                'x' => 'x',
                'y' => 'ʏ',
                'z' => 'ᴢ',
                _ => c,
            })
            .collect(),
        "vaporwave" => input
            .chars()
            .map(|c| match c {
                '!'..='~' => char::from_u32(c as u32 + 0xFEE0).unwrap_or(c),
                ' ' => '\u{3000}',
                _ => c,
            })
            .collect(),
        "spoilers" => input
            .split_whitespace()
            .map(|w| format!("||{w}||"))
            .collect::<Vec<_>>()
            .join(" "),
        "clap" => input.split_whitespace().collect::<Vec<_>>().join(" 👏 "),
        "reverse" => input.chars().rev().collect(),
        _ => input.to_string(),
    }
}

/// Returns true if a message looks like spam based on configured keywords or excessive repetition.
pub fn is_spam_message(content: &str, blocked_phrases: &[String], max_repeat_run: usize) -> bool {
    let lower = content.to_lowercase();
    if blocked_phrases
        .iter()
        .map(|s| s.trim().to_lowercase())
        .filter(|s| !s.is_empty())
        .any(|p| lower.contains(&p))
    {
        return true;
    }
    if max_repeat_run >= 6 {
        let mut last: Option<char> = None;
        let mut run = 0usize;
        for ch in content.chars() {
            if Some(ch) == last && !ch.is_whitespace() {
                run += 1;
                if run >= max_repeat_run {
                    return true;
                }
            } else {
                last = Some(ch);
                run = 1;
            }
        }
    }
    false
}

pub struct TextTransformer;

impl Plugin for TextTransformer {
    fn meta(&self) -> PluginMeta {
        PluginMeta {
            id: "TextTransformer",
            name: "TextTransformer",
            description: "Stylize outgoing messages outside code blocks (Mocking Case, Small Caps, Vaporwave, Spoiler Words, Clap, Reverse).",
            authors: &["Crepuscolo"],
            vencord_equivalent: None,
            default_enabled: false,
        }
    }

    fn settings(&self) -> Vec<SettingDef> {
        vec![SettingDef::select(
            "mode",
            "Transform style",
            "Transformation applied to outgoing messages (outside code blocks and URLs).",
            "mocking",
            &[
                ("none", "Off (None)"),
                ("mocking", "MoCkInG CaSe"),
                ("smallcaps", "ꜱᴍᴀʟʟ ᴄᴀᴘꜱ"),
                ("vaporwave", "Ｖａｐｏｒｗａｖｅ"),
                ("spoilers", "||Spoiler|| ||Every|| ||Word||"),
                ("clap", "Clap 👏 Between 👏 Words"),
                ("reverse", "esreveR"),
            ],
        )]
    }

    fn before_send(&mut self, cx: &Cx, msg: &mut OutgoingMessage) -> bool {
        let mode = cx.settings.text("mode");
        if mode.is_empty() || mode == "none" || msg.content.trim().is_empty() {
            return true;
        }
        msg.content = map_outside_code(&msg.content, |seg| {
            // Preserve links and Discord mentions/custom emojis untouched.
            if seg.contains("http://") || seg.contains("https://") || seg.contains("<@") || seg.contains("<:") {
                seg.split(' ')
                    .map(|tok| {
                        if tok.starts_with("http://")
                            || tok.starts_with("https://")
                            || (tok.starts_with('<') && tok.ends_with('>'))
                        {
                            tok.to_string()
                        } else {
                            transform_text(tok, &mode)
                        }
                    })
                    .collect::<Vec<_>>()
                    .join(" ")
            } else {
                transform_text(seg, &mode)
            }
        });
        true
    }
}

client_plugin!(
    CustomRPC,
    "CustomRPC",
    "Custom Rich Presence Studio",
    "Set a custom Discord activity (Playing, Listening, Watching, Competing) with details, state, and a live elapsed timer straight from Crepuscolo.",
    None,
    true,
    vec![SettingDef::bool("autoApply", "Auto-apply saved presence on connect", "Automatically restore your saved Custom RPC activity whenever Crepuscolo connects.", true)]
);

client_plugin!(
    QuickSnippets,
    "QuickSnippets",
    "Quick Snippets & Macros",
    "Save reusable message templates and quick replies, insert them from the Snippets button, or type ;trigger to auto-expand on send.",
    None,
    true,
    vec![SettingDef::bool("autoExpandTrigger", "Auto-expand ;triggers on send", "Automatically replace `;name` tokens with their saved snippet text before sending.", true)]
);

client_plugin!(
    ChatExporter,
    "ChatExporter",
    "Chat Exporter",
    "Export loaded channel or DM history cleanly to Markdown (.md), styled HTML (.html), or structured JSON (.json).",
    None,
    true,
    vec![SettingDef::select(
        "defaultFormat",
        "Default export format",
        "Format preselected in the Chat Exporter dialog.",
        "md",
        &[("md", "Markdown (.md)"), ("html", "Styled HTML (.html)"), ("json", "JSON (.json)")],
    )]
);

client_plugin!(
    QuickScreenshot,
    "QuickScreenshot",
    "Quick Screenshot & Share",
    "Capture your primary Linux/Windows screen in one click and attach it directly as a PNG to the current chat composer.",
    None,
    true,
    vec![SettingDef::number("maxWidth", "Max screenshot width (px)", "Downscale huge displays to at most this width (1920 = Full HD, 3840 = 4K).", 1920.0, 640.0, 3840.0)]
);

client_plugin!(
    FocusMode,
    "FocusMode",
    "Focus / Zen Mode",
    "Distraction-free chat mode: hides the server bar and member sidebar (and optionally mutes notification sounds) with one click or Ctrl+Shift+F.",
    None,
    true,
    vec![SettingDef::bool("muteCues", "Mute sound cues while in Focus Mode", "Silence notification sounds while Focus Mode is active.", true)]
);

client_plugin!(
    StreamQualityBoost,
    "StreamQualityBoost",
    "Stream Quality Boost & HUD",
    "Defaults Go Live screen sharing to 1080p60/1440p60 and displays a live resolution, FPS, bitrate, and encoder HUD overlay.",
    None,
    true,
    vec![
        SettingDef::select(
            "defaultPreset",
            "Default Go Live preset",
            "Resolution & FPS preselected when opening the Screen Share picker.",
            "1080p60",
            &[("1080p60", "1080p • 60 FPS"), ("1440p60", "1440p • 60 FPS"), ("source60", "Native Source • 60 FPS"), ("720p30", "720p • 30 FPS")],
        ),
        SettingDef::bool("showHud", "Show live FPS/bitrate HUD", "Render live resolution, FPS, kbps, and encoder badges on active streams.", true),
    ]
);

client_plugin!(
    QuickAudioControls,
    "QuickAudioControls",
    "Quick Audio & Stream Panel",
    "Adds a fast Audio & Voice control popover in the top-right bar for mic/speaker volume, Noise Suppression, Echo Cancellation, and Push-to-Talk.",
    None,
    true,
    vec![]
);

client_plugin!(
    UserNotes,
    "UserNotes",
    "Local User Notes",
    "Attach private local sticky notes to any Discord user profile (saved locally in ~/.config/crepuscolo/notes.json, never sent to Discord).",
    None,
    true,
    vec![]
);

client_plugin!(
    AntiSpamFilter,
    "AntiSpamFilter",
    "Anti-Spam & Scam Filter",
    "Hides incoming messages matching scam/spam phrases or extreme character spam directly in chat.",
    None,
    false,
    vec![
        SettingDef::text_default(
            "phrases",
            "Blocked spam phrases",
            "One phrase per line (case-insensitive). Matching incoming messages are hidden from chat.",
            "free nitro\nsteam gift 50\nclaim your nitro\ndiscord-nitro.gift",
            "free nitro\nsteam gift 50",
            true,
        ),
        SettingDef::number("maxRepeatChars", "Max repeated character run", "Hide messages with this many identical consecutive characters (0 disables).", 18.0, 0.0, 100.0),
    ]
);

#[cfg(test)]
mod expansion_tests {
    use super::*;

    #[test]
    fn text_transformer_modes_work() {
        assert_eq!(transform_text("hello", "mocking"), "HeLlO");
        assert_eq!(transform_text("hi", "smallcaps"), "ʜɪ");
        assert_eq!(transform_text("a b", "clap"), "a 👏 b");
        assert_eq!(transform_text("abc", "reverse"), "cba");
        assert_eq!(transform_text("hi there", "spoilers"), "||hi|| ||there||");
    }

    #[test]
    fn spam_filter_catches_phrases_and_character_floods() {
        let phrases = vec!["free nitro".to_string()];
        assert!(is_spam_message("Claim your FREE NITRO now!", &phrases, 18));
        assert!(is_spam_message("aaaaaaaaaaaaaaaaaaaa", &phrases, 18));
        assert!(!is_spam_message("Normal conversation message!", &phrases, 18));
    }
}
