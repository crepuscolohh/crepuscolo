//! AutoCorrect: automatically corrects common typos (EN & IT accents) and
//! turns ->, <-, <->, =>, -- and ... into clean typography outside code blocks.

use crate::{Cx, Plugin, PluginMeta, SettingDef};
use discord::model::OutgoingMessage;

pub struct AutoCorrect;

const TYPOS: &[(&str, &str)] = &[
    ("teh", "the"),
    ("adn", "and"),
    ("taht", "that"),
    ("recieve", "receive"),
    ("seperate", "separate"),
    ("occured", "occurred"),
    ("definately", "definitely"),
    ("becuase", "because"),
    ("perche'", "perché"),
    ("cosi'", "così"),
    ("piu'", "più"),
    ("puo'", "può"),
];

fn preserve_case(orig: &str, replacement: &str) -> String {
    if orig.chars().all(|c| !c.is_alphabetic() || c.is_uppercase()) && orig.chars().any(|c| c.is_alphabetic()) {
        replacement.to_uppercase()
    } else if orig.chars().next().is_some_and(|c| c.is_uppercase()) {
        let mut chars = replacement.chars();
        match chars.next() {
            Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
            None => String::new(),
        }
    } else {
        replacement.to_string()
    }
}

fn fix_segment(seg: &str, smart_typo: bool, common_typos: bool) -> String {
    let mut s = seg.to_string();
    if smart_typo {
        s = s
            .replace(" <-> ", " \u{2194} ")
            .replace(" -> ", " \u{2192} ")
            .replace(" <- ", " \u{2190} ")
            .replace(" => ", " \u{21D2} ")
            .replace(" -- ", " \u{2014} ")
            .replace("...", "\u{2026}");
    }
    if common_typos {
        let mut out = String::with_capacity(s.len());
        let mut word = String::new();
        let flush = |w: &mut String, out: &mut String| {
            if w.is_empty() {
                return;
            }
            let lower = w.to_lowercase();
            if let Some((_, rep)) = TYPOS.iter().find(|(k, _)| *k == lower) {
                out.push_str(&preserve_case(w, rep));
            } else {
                out.push_str(w);
            }
            w.clear();
        };
        for ch in s.chars() {
            if ch.is_alphanumeric() || ch == '\'' {
                word.push(ch);
            } else {
                flush(&mut word, &mut out);
                out.push(ch);
            }
        }
        flush(&mut word, &mut out);
        s = out;
    }
    s
}

/// Apply `f` only to parts of `input` outside ```code fences``` and `inline code`.
pub(crate) fn map_outside_code(input: &str, mut f: impl FnMut(&str) -> String) -> String {
    let mut out = String::with_capacity(input.len());
    let mut rest = input;
    let mut in_fence = false;
    let mut in_inline = false;
    while !rest.is_empty() {
        if !in_inline && rest.starts_with("```") {
            in_fence = !in_fence;
            out.push_str("```");
            rest = &rest[3..];
        } else if !in_fence && rest.starts_with('`') {
            in_inline = !in_inline;
            out.push('`');
            rest = &rest[1..];
        } else if in_fence || in_inline {
            let next = if in_fence { rest.find("```") } else { rest.find('`') }.unwrap_or(rest.len());
            out.push_str(&rest[..next]);
            rest = &rest[next..];
        } else {
            let next_tick = rest.find('`').unwrap_or(rest.len());
            let chunk = &rest[..next_tick];
            out.push_str(&f(chunk));
            rest = &rest[next_tick..];
        }
    }
    out
}

impl Plugin for AutoCorrect {
    fn meta(&self) -> PluginMeta {
        PluginMeta {
            id: "AutoCorrect",
            name: "AutoCorrect",
            description: "Automatically corrects common typos (EN & IT accents) and turns ->, <-, =>, -- and ... into clean typography outside code blocks.",
            authors: &["Crepuscolo"],
            vencord_equivalent: None,
            default_enabled: false,
        }
    }

    fn settings(&self) -> Vec<SettingDef> {
        vec![
            SettingDef::bool(
                "smartTypography",
                "Smart typography (-> \u{2192}, ... \u{2026}, -- \u{2014})",
                "Replace ASCII arrows, em-dashes and ellipses with Unicode symbols.",
                true,
            ),
            SettingDef::bool(
                "commonTypos",
                "Fix common typos & Italian accents",
                "Fix frequent spelling slips like teh \u{2192} the, perche' \u{2192} perch\u{00e9}, piu' \u{2192} pi\u{00f9}.",
                true,
            ),
        ]
    }

    fn before_send(&mut self, cx: &Cx, msg: &mut OutgoingMessage) -> bool {
        let smart = cx.settings.bool("smartTypography");
        let typos = cx.settings.bool("commonTypos");
        if smart || typos {
            msg.content = map_outside_code(&msg.content, |s| fix_segment(s, smart, typos));
        }
        true
    }
}
