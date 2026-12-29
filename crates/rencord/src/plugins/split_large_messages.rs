//! SplitLargeMessages: automatically splits messages exceeding the character
//! limit into multiple messages while preserving code blocks.

use crate::{Plugin, PluginMeta, SettingDef};

pub struct SplitLargeMessages;

/// Split `text` into chunks of at most `max_len` chars, keeping triple-backtick
/// code fences balanced across chunk boundaries.
pub fn split_message(text: &str, max_len: usize) -> Vec<String> {
    let limit = max_len.clamp(200, 4000);
    if text.chars().count() <= limit {
        return vec![text.to_string()];
    }

    let mut chunks: Vec<String> = Vec::new();
    let mut current = String::new();
    let mut active_fence: Option<String> = None;

    for line in text.split_inclusive('\n') {
        let trimmed = line.trim_start();
        let fence_line = if let Some(rest) = trimmed.strip_prefix("```") {
            Some(rest.trim().to_string())
        } else {
            None
        };

        let close_cost = if active_fence.is_some() { 4 } else { 0 };
        if !current.is_empty() && current.chars().count() + line.chars().count() + close_cost > limit {
            if active_fence.is_some() {
                if !current.ends_with('\n') {
                    current.push('\n');
                }
                current.push_str("```");
            }
            chunks.push(current.trim_end_matches('\n').to_string());
            current = String::new();
            if let Some(lang) = &active_fence {
                current.push_str("```");
                current.push_str(lang);
                current.push('\n');
            }
        }

        // Handle a single line longer than limit
        if line.chars().count() + close_cost > limit {
            let mut rem = line;
            while !rem.is_empty() {
                let avail = limit.saturating_sub(current.chars().count() + close_cost).max(1);
                let mut take_bytes = rem.len();
                let mut count = 0;
                let mut last_space = None;
                for (bi, ch) in rem.char_indices() {
                    if count >= avail {
                        take_bytes = last_space.unwrap_or(bi);
                        break;
                    }
                    if ch == ' ' {
                        last_space = Some(bi + 1);
                    }
                    count += 1;
                }
                if take_bytes == 0 {
                    take_bytes = rem.chars().next().map_or(rem.len(), char::len_utf8);
                }
                current.push_str(&rem[..take_bytes]);
                rem = &rem[take_bytes..];
                if !rem.is_empty() {
                    if active_fence.is_some() {
                        current.push_str("\n```");
                    }
                    chunks.push(current);
                    current = String::new();
                    if let Some(lang) = &active_fence {
                        current.push_str("```");
                        current.push_str(lang);
                        current.push('\n');
                    }
                }
            }
        } else {
            current.push_str(line);
        }

        if let Some(lang) = fence_line {
            if active_fence.is_some() {
                active_fence = None;
            } else {
                active_fence = Some(lang);
            }
        }
    }

    if !current.is_empty() {
        chunks.push(current.trim_end_matches('\n').to_string());
    }
    chunks
}

impl Plugin for SplitLargeMessages {
    fn meta(&self) -> PluginMeta {
        PluginMeta {
            id: "SplitLargeMessages",
            name: "SplitLargeMessages",
            description: "Automatically splits messages exceeding the character limit into multiple messages while preserving code blocks.",
            authors: &["Crepuscolo"],
            vencord_equivalent: Some("SplitLargeMessages"),
            default_enabled: false,
        }
    }

    fn settings(&self) -> Vec<SettingDef> {
        vec![SettingDef::number(
            "maxLength",
            "Max chunk length",
            "Maximum characters per message (2000 for standard accounts, 4000 for Nitro).",
            2000.0,
            500.0,
            4000.0,
        )]
    }
}
