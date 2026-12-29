//! KeywordNotify: notifies you with a toast alert whenever an incoming message
//! contains any keyword from your custom watchlist.

use crate::{Plugin, PluginMeta, SettingDef};

pub struct KeywordNotify;

/// Returns the first matched watchlist keyword found in `content`.
pub fn find_match(content: &str, raw_keywords: &str, whole_word: bool) -> Option<String> {
    if content.is_empty() || raw_keywords.trim().is_empty() {
        return None;
    }
    let hay = content.to_lowercase();
    for kw in raw_keywords.split(',').map(str::trim).filter(|k| !k.is_empty()) {
        let needle = kw.to_lowercase();
        if !whole_word {
            if hay.contains(&needle) {
                return Some(kw.to_string());
            }
        } else {
            let mut start = 0;
            while let Some(pos) = hay[start..].find(&needle) {
                let abs = start + pos;
                let end = abs + needle.len();
                let left_ok = abs == 0
                    || !hay[..abs].chars().next_back().is_some_and(|c| c.is_alphanumeric() || c == '_');
                let right_ok = end == hay.len()
                    || !hay[end..].chars().next().is_some_and(|c| c.is_alphanumeric() || c == '_');
                if left_ok && right_ok {
                    return Some(kw.to_string());
                }
                start = abs + needle.chars().next().map_or(1, char::len_utf8);
            }
        }
    }
    None
}

impl Plugin for KeywordNotify {
    fn meta(&self) -> PluginMeta {
        PluginMeta {
            id: "KeywordNotify",
            name: "KeywordNotify",
            description: "Notifies you with a toast alert whenever an incoming message contains any keyword from your custom watchlist.",
            authors: &["Crepuscolo"],
            vencord_equivalent: Some("KeywordNotify"),
            default_enabled: false,
        }
    }

    fn settings(&self) -> Vec<SettingDef> {
        vec![
            SettingDef::text(
                "keywords",
                "Watchlist keywords (comma-separated)",
                "Trigger an alert when any of these words appear in chat (case-insensitive).",
                "crepuscolo, giveaway, drop",
                false,
            ),
            SettingDef::bool("wholeWord", "Match whole words only", "Avoid partial matches inside longer words.", true),
            SettingDef::bool("ignoreSelf", "Ignore own messages", "Do not notify for messages you sent yourself.", true),
        ]
    }
}
