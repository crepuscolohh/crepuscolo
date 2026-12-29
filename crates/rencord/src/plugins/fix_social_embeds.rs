//! FixSocialEmbeds: rewrites X/Twitter, Instagram, TikTok, Reddit and Bluesky
//! links to embed-fixing proxies before sending.

use super::auto_correct::map_outside_code;
use crate::{Cx, Plugin, PluginMeta, SettingDef};
use discord::model::{Id, OutgoingMessage};
use regex::Regex;
use std::sync::OnceLock;

pub struct FixSocialEmbeds;

fn url_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"https?://[^\s<>]+").expect("valid url regex"))
}

fn rewrite_url(raw: &str, cx: &Cx) -> String {
    let Ok(mut parsed) = url::Url::parse(raw) else {
        return raw.to_string();
    };
    let Some(host) = parsed.host_str().map(|h| h.to_ascii_lowercase()) else {
        return raw.to_string();
    };
    let path = parsed.path().to_string();

    if cx.settings.bool("twitter")
        && matches!(host.as_str(), "twitter.com" | "www.twitter.com" | "mobile.twitter.com" | "x.com" | "www.x.com")
        && path.contains("/status/")
    {
        let proxy = cx.settings.text("twitterProxy");
        let target = if proxy.is_empty() { "fxtwitter.com" } else { proxy.as_str() };
        if parsed.set_host(Some(target)).is_ok() {
            return parsed.to_string();
        }
    }
    if cx.settings.bool("instagram")
        && matches!(host.as_str(), "instagram.com" | "www.instagram.com")
        && (path.starts_with("/p/") || path.starts_with("/reel/") || path.starts_with("/reels/") || path.starts_with("/stories/"))
    {
        let proxy = cx.settings.text("instagramProxy");
        let target = if proxy.is_empty() { "ddinstagram.com" } else { proxy.as_str() };
        if parsed.set_host(Some(target)).is_ok() {
            return parsed.to_string();
        }
    }
    if cx.settings.bool("tiktok")
        && matches!(host.as_str(), "tiktok.com" | "www.tiktok.com" | "vm.tiktok.com" | "vt.tiktok.com")
    {
        let proxy = cx.settings.text("tiktokProxy");
        let target = if proxy.is_empty() { "vxtiktok.com" } else { proxy.as_str() };
        if parsed.set_host(Some(target)).is_ok() {
            return parsed.to_string();
        }
    }
    if cx.settings.bool("reddit")
        && matches!(host.as_str(), "reddit.com" | "www.reddit.com" | "old.reddit.com" | "new.reddit.com")
        && path.contains("/comments/")
    {
        if parsed.set_host(Some("rxddit.com")).is_ok() {
            return parsed.to_string();
        }
    }
    if cx.settings.bool("bluesky")
        && matches!(host.as_str(), "bsky.app" | "www.bsky.app")
        && path.contains("/post/")
    {
        if parsed.set_host(Some("fxbsky.app")).is_ok() {
            return parsed.to_string();
        }
    }

    raw.to_string()
}

fn transform(text: &str, cx: &Cx) -> String {
    map_outside_code(text, |seg| {
        url_re()
            .replace_all(seg, |caps: &regex::Captures| rewrite_url(&caps[0], cx))
            .into_owned()
    })
}

impl Plugin for FixSocialEmbeds {
    fn meta(&self) -> PluginMeta {
        PluginMeta {
            id: "FixSocialEmbeds",
            name: "FixSocialEmbeds",
            description: "Rewrites X/Twitter, Instagram, TikTok, Reddit and Bluesky links to embed-fixing proxies before sending.",
            authors: &["Crepuscolo"],
            vencord_equivalent: Some("FixSocialEmbeds"),
            default_enabled: false,
        }
    }

    fn settings(&self) -> Vec<SettingDef> {
        vec![
            SettingDef::bool("twitter", "Fix X / Twitter links", "Rewrite x.com and twitter.com post links.", true),
            SettingDef::select(
                "twitterProxy",
                "X / Twitter proxy",
                "Host used for Twitter/X posts.",
                "fxtwitter.com",
                &[
                    ("fxtwitter.com", "fxtwitter.com (FxTwitter)"),
                    ("vxtwitter.com", "vxtwitter.com (BetterTwitFix)"),
                    ("fixupx.com", "fixupx.com (FixupX)"),
                ],
            ),
            SettingDef::bool("instagram", "Fix Instagram links", "Rewrite Instagram posts, reels and stories.", true),
            SettingDef::select(
                "instagramProxy",
                "Instagram proxy",
                "Host used for Instagram links.",
                "ddinstagram.com",
                &[
                    ("ddinstagram.com", "ddinstagram.com (InstaFix)"),
                    ("instagramez.com", "instagramez.com (InstagramEZ)"),
                ],
            ),
            SettingDef::bool("tiktok", "Fix TikTok links", "Rewrite TikTok video links.", true),
            SettingDef::select(
                "tiktokProxy",
                "TikTok proxy",
                "Host used for TikTok links.",
                "vxtiktok.com",
                &[
                    ("vxtiktok.com", "vxtiktok.com (vxTikTok)"),
                    ("tnktok.com", "tnktok.com (OffTikTok)"),
                ],
            ),
            SettingDef::bool("reddit", "Fix Reddit links", "Rewrite reddit.com posts to rxddit.com.", true),
            SettingDef::bool("bluesky", "Fix Bluesky links", "Rewrite bsky.app posts to fxbsky.app.", true),
            SettingDef::bool("applyOnEdit", "Also fix when editing", "Rewrite social links when editing a message.", false),
        ]
    }

    fn before_send(&mut self, cx: &Cx, msg: &mut OutgoingMessage) -> bool {
        msg.content = transform(&msg.content, cx);
        true
    }

    fn before_edit(&mut self, cx: &Cx, _channel: Id, content: &mut String) -> bool {
        if cx.settings.bool("applyOnEdit") {
            *content = transform(content, cx);
        }
        true
    }
}
