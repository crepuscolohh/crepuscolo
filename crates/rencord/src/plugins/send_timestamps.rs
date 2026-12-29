//! SendTimestamps: converts @now, relative durations (in 30m, in 2h), HH:MM
//! and YYYY-MM-DD HH:MM into Discord dynamic timestamps.

use super::auto_correct::map_outside_code;
use crate::{Cx, Plugin, PluginMeta, SettingDef};
use chrono::{Duration, Local, NaiveDate, NaiveDateTime, NaiveTime, TimeZone};
use discord::model::{Id, OutgoingMessage};
use regex::Regex;
use std::sync::OnceLock;

pub struct SendTimestamps;

fn rel_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"(?i)\bin\s+(\d+)\s*(s|sec|secs|m|min|mins|h|hr|hrs|hour|hours|d|day|days)\b").expect("valid rel regex"))
}

fn datetime_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"\b(\d{4})-(\d{2})-(\d{2})[ T](\d{1,2}):(\d{2})\b").expect("valid datetime regex"))
}

fn clock_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"\b([01]?\d|2[0-3]):([0-5]\d)\b").expect("valid clock regex"))
}

fn convert_segment(seg: &str, style: &str, convert_rel: bool, convert_clock: bool) -> String {
    let style = if style.is_empty() { "f" } else { style };
    let now = Local::now();
    let mut s = seg.replace("@now", &format!("<t:{}:{style}>", now.timestamp()));

    if convert_rel {
        s = rel_re()
            .replace_all(&s, |caps: &regex::Captures| {
                let n: i64 = caps[1].parse().unwrap_or(0);
                let unit = caps[2].to_ascii_lowercase();
                let delta = match unit.as_str() {
                    "s" | "sec" | "secs" => Duration::seconds(n),
                    "m" | "min" | "mins" => Duration::minutes(n),
                    "h" | "hr" | "hrs" | "hour" | "hours" => Duration::hours(n),
                    _ => Duration::days(n),
                };
                format!("<t:{}:R>", (now + delta).timestamp())
            })
            .into_owned();
    }

    s = datetime_re()
        .replace_all(&s, |caps: &regex::Captures| {
            let (Ok(y), Ok(mo), Ok(d), Ok(h), Ok(mi)) = (
                caps[1].parse::<i32>(),
                caps[2].parse::<u32>(),
                caps[3].parse::<u32>(),
                caps[4].parse::<u32>(),
                caps[5].parse::<u32>(),
            ) else {
                return caps[0].to_string();
            };
            let Some(date) = NaiveDate::from_ymd_opt(y, mo, d) else { return caps[0].to_string() };
            let Some(time) = NaiveTime::from_hms_opt(h, mi, 0) else { return caps[0].to_string() };
            let ndt = NaiveDateTime::new(date, time);
            match Local.from_local_datetime(&ndt).earliest() {
                Some(dt) => format!("<t:{}:{style}>", dt.timestamp()),
                None => caps[0].to_string(),
            }
        })
        .into_owned();

    if convert_clock {
        // Avoid rewriting times inside URLs (e.g. ://) or already formatted <t:...>
        let mut out = String::with_capacity(s.len());
        let mut last = 0;
        for m in clock_re().find_iter(&s) {
            out.push_str(&s[last..m.start()]);
            let before = &s[..m.start()];
            let inside_url = before.rfind(|c: char| c.is_whitespace()).map_or(before, |i| &before[i..]).contains("://");
            let inside_tag = before.ends_with("<t:") || before.ends_with(':');
            if inside_url || inside_tag {
                out.push_str(m.as_str());
            } else if let Some(caps) = clock_re().captures(m.as_str()) {
                let (Ok(h), Ok(mi)) = (caps[1].parse::<u32>(), caps[2].parse::<u32>()) else {
                    out.push_str(m.as_str());
                    last = m.end();
                    continue;
                };
                if let Some(time) = NaiveTime::from_hms_opt(h, mi, 0) {
                    let ndt = NaiveDateTime::new(now.date_naive(), time);
                    if let Some(dt) = Local.from_local_datetime(&ndt).earliest() {
                        out.push_str(&format!("<t:{}:t>", dt.timestamp()));
                    } else {
                        out.push_str(m.as_str());
                    }
                } else {
                    out.push_str(m.as_str());
                }
            }
            last = m.end();
        }
        out.push_str(&s[last..]);
        s = out;
    }

    s
}

impl Plugin for SendTimestamps {
    fn meta(&self) -> PluginMeta {
        PluginMeta {
            id: "SendTimestamps",
            name: "SendTimestamps",
            description: "Converts @now, relative durations (in 30m, in 2h), HH:MM and YYYY-MM-DD HH:MM into Discord dynamic timestamps.",
            authors: &["Crepuscolo"],
            vencord_equivalent: Some("SendTimestamps"),
            default_enabled: false,
        }
    }

    fn settings(&self) -> Vec<SettingDef> {
        vec![
            SettingDef::select(
                "style",
                "Default style",
                "Discord timestamp format for @now and full dates.",
                "f",
                &[
                    ("t", "Short Time (16:20)"),
                    ("T", "Long Time (16:20:30)"),
                    ("d", "Short Date (20/04/2026)"),
                    ("D", "Long Date (20 April 2026)"),
                    ("f", "Short Date/Time (default)"),
                    ("F", "Long Date/Time"),
                    ("R", "Relative (in 30 minutes)"),
                ],
            ),
            SettingDef::bool("convertRelative", "Convert relative durations", "Turn `in 30m`, `in 2h`, `in 3d` into `<t:...:R>`.", true),
            SettingDef::bool("convertClock", "Convert HH:MM times", "Turn `18:30` into today's `<t:...:t>` in your local timezone.", true),
            SettingDef::bool("applyOnEdit", "Apply when editing", "Also convert timestamps when editing messages.", false),
        ]
    }

    fn before_send(&mut self, cx: &Cx, msg: &mut OutgoingMessage) -> bool {
        let style = cx.settings.text("style");
        let rel = cx.settings.bool("convertRelative");
        let clock = cx.settings.bool("convertClock");
        msg.content = map_outside_code(&msg.content, |s| convert_segment(s, &style, rel, clock));
        true
    }

    fn before_edit(&mut self, cx: &Cx, _channel: Id, content: &mut String) -> bool {
        if cx.settings.bool("applyOnEdit") {
            let style = cx.settings.text("style");
            let rel = cx.settings.bool("convertRelative");
            let clock = cx.settings.bool("convertClock");
            *content = map_outside_code(content, |s| convert_segment(s, &style, rel, clock));
        }
        true
    }
}
