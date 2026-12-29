//! The cookies Discord gives this PC.
//!
//! Discord hands every new visitor two cookies that last five years
//! (`__dcfduid`, `__sdcfduid`) and expects them back: they are how it knows a
//! device it has seen before. A client that drops them is a new device at
//! every start, and one that logs in on Discord's page but then uses the
//! login without them looks like a second device with somebody else's login.
//! So Crepuscolo keeps what Discord's API sets and returns it, as any client
//! that takes part in cookies does, and the login page and the app share the
//! two that name the device.
//!
//! What this is not: a way past a check. Only the two device cookies pass
//! between the login page and the app. A cookie that says a *browser* passed
//! a check there (`cf_clearance`, `__cf_bm`) stays with the page: the app
//! didn't pass it.

use reqwest::header::{HeaderMap, HeaderValue, SET_COOKIE};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock, Mutex, MutexGuard, PoisonError};

/// The two that name the device.
pub const DEVICE: [&str; 2] = ["__dcfduid", "__sdcfduid"];
/// Discord's proof that you just typed your password or code: good for a few
/// minutes, so never on disk.
const NEVER_KEPT: &str = "__Secure-recent_mfa";

/// One of the device cookies, on its way between the login page and the app.
#[derive(Clone, Debug, PartialEq)]
pub struct DeviceCookie {
    pub name: String,
    pub value: String,
    /// Unix seconds.
    pub until: u64,
}

/// What the login page's device is to Discord.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Seen {
    Before,
    New,
    Unknown,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Kept {
    value: String,
    /// Unix seconds; `None` lasts until Crepuscolo closes.
    until: Option<u64>,
}

#[derive(Default)]
struct Jar {
    cookies: BTreeMap<String, Kept>,
    file: Option<PathBuf>,
}

#[derive(Default)]
pub struct Cookies(Mutex<Jar>);

static SHARED: LazyLock<Arc<Cookies>> = LazyLock::new(Default::default);

/// This PC's cookies: one set, whichever account is in use, as in a browser.
pub fn shared() -> Arc<Cookies> {
    SHARED.clone()
}

impl Cookies {
    /// Keep the lasting ones in `file` from now on, starting with those there.
    pub fn keep_in(&self, file: PathBuf) {
        let kept: BTreeMap<String, Kept> = std::fs::read(&file).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        let mut jar = self.jar();
        for (name, cookie) in kept {
            if cookie.until.is_some_and(|t| t > now()) && sendable(&name, &cookie.value) {
                jar.cookies.entry(name).or_insert(cookie);
            }
        }
        jar.file = Some(file);
    }

    /// The `Cookie` header for a request to Discord's API.
    pub fn header(&self) -> Option<HeaderValue> {
        let now = now();
        let jar = self.jar();
        let pairs: Vec<String> = jar.cookies.iter().filter(|(_, c)| c.until.is_none_or(|t| t > now)).map(|(n, c)| format!("{n}={}", c.value)).collect();
        let mut header = HeaderValue::from_str(&pairs.join("; ")).ok().filter(|_| !pairs.is_empty())?;
        header.set_sensitive(true);
        Some(header)
    }

    /// Take over what an answer of Discord's API sets.
    pub fn note(&self, headers: &HeaderMap) {
        let set = headers.get_all(SET_COOKIE).iter().filter_map(|v| cookie::Cookie::parse(v.to_str().ok()?).ok());
        let for_the_api = set.filter(|c| c.domain().is_none_or(|d| d == "discord.com") && c.path().is_none_or(reaches_the_api));
        self.put(for_the_api.map(|c| {
            let until = match (c.max_age(), c.expires_datetime()) {
                (Some(age), _) => Some(now().saturating_add_signed(age.whole_seconds())),
                (None, Some(at)) => Some(at.unix_timestamp().max(0) as u64),
                (None, None) => None,
            };
            (c.name().to_owned(), Kept { value: c.value().to_owned(), until })
        }));
    }

    /// The device cookies, for the login page.
    pub fn device(&self) -> Vec<DeviceCookie> {
        let (jar, now) = (self.jar(), now());
        DEVICE
            .iter()
            .filter_map(|name| {
                let c = jar.cookies.get(*name)?;
                let until = c.until.filter(|t| *t > now)?;
                Some(DeviceCookie { name: (*name).to_owned(), value: c.value.clone(), until })
            })
            .collect()
    }

    /// The device cookies the login page was given; anything else is left
    /// there. Says whether they are the ones the app had.
    pub fn adopt(&self, from_page: impl IntoIterator<Item = DeviceCookie>) -> Seen {
        let (had, page): (_, Vec<_>) = (self.device(), from_page.into_iter().filter(|c| DEVICE.contains(&c.name.as_str())).collect());
        let seen = match page.iter().find(|c| c.name == DEVICE[0]) {
            None => Seen::Unknown,
            Some(c) if had.iter().any(|h| h.name == c.name && h.value == c.value) => Seen::Before,
            Some(_) => Seen::New,
        };
        self.put(page.into_iter().map(|c| (c.name, Kept { value: c.value, until: Some(c.until) })));
        seen
    }

    fn put(&self, cookies: impl Iterator<Item = (String, Kept)>) {
        let mut jar = self.jar();
        let before = lasting(&jar.cookies);
        for (name, cookie) in cookies {
            if cookie.until.is_some_and(|t| t <= now()) || !sendable(&name, &cookie.value) {
                jar.cookies.remove(&name);
            } else {
                jar.cookies.insert(name, cookie);
            }
        }
        let after = lasting(&jar.cookies);
        if let Some(file) = jar.file.as_deref().filter(|_| before != after) {
            if let Err(e) = write_private(file, &serde_json::to_vec(&after).unwrap_or_default()) {
                log::warn!("device: couldn't keep Discord's cookies ({e}); the next start is a new device to it");
            }
        }
    }

    fn jar(&self) -> MutexGuard<'_, Jar> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// Those that outlive a run.
fn lasting(cookies: &BTreeMap<String, Kept>) -> BTreeMap<String, Kept> {
    cookies.iter().filter(|(n, c)| c.until.is_some() && *n != NEVER_KEPT).map(|(n, c)| (n.clone(), c.clone())).collect()
}

/// Whether a cookie for `path` goes with requests to `/api/v9/…`.
fn reaches_the_api(path: &str) -> bool {
    matches!(path, "/" | "/api" | "/api/") || !path.starts_with('/')
}

/// Whether `name=value` can stand in a `Cookie` header (RFC 6265's characters).
fn sendable(name: &str, value: &str) -> bool {
    !name.is_empty()
        && name.bytes().all(|b| b.is_ascii_graphic() && !b"()<>@,;:\\\"/[]?={}".contains(&b))
        && value.bytes().all(|b| b.is_ascii_graphic() && !b",;\\".contains(&b))
}

/// Written beside it and moved into place; only this user can read it.
fn write_private(file: &Path, bytes: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    let tmp = file.with_extension("tmp");
    let mut how = std::fs::OpenOptions::new();
    how.write(true).create(true).truncate(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut how, 0o600);
    how.open(&tmp)?.write_all(bytes)?;
    std::fs::rename(&tmp, file)
}

fn now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn answer(set: &[&str]) -> HeaderMap {
        let mut h = HeaderMap::new();
        for s in set {
            h.append("set-cookie", s.parse().unwrap());
        }
        h
    }

    fn sent(c: &Cookies) -> String {
        c.header().map(|h| h.to_str().unwrap().to_owned()).unwrap_or_default()
    }

    fn place(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("crepuscolo-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir.join("device.json")
    }

    fn device_cookie(name: &str, value: &str) -> DeviceCookie {
        DeviceCookie { name: name.into(), value: value.into(), until: now() + 1000 }
    }

    #[test]
    fn what_discord_sets_is_sent_back() {
        let c = Cookies::default();
        assert_eq!(c.header(), None);
        c.note(&answer(&["__dcfduid=aa1; Max-Age=157680000; Path=/; Secure; HttpOnly", "_cfuvid=bb2; path=/; domain=.discord.com"]));
        assert_eq!(sent(&c), "__dcfduid=aa1; _cfuvid=bb2");
        // A newer value replaces it; an expired one goes, however it says so.
        c.note(&answer(&["__dcfduid=cc3; Max-Age=60; Path=/"]));
        assert_eq!(sent(&c), "__dcfduid=cc3; _cfuvid=bb2");
        c.note(&answer(&["__dcfduid=x; Max-Age=0; Path=/", "_cfuvid=x; Expires=Thu, 01 Jan 1970 00:00:00 GMT; Path=/"]));
        assert_eq!(c.header(), None);
    }

    #[test]
    fn cookies_for_elsewhere_are_not_sent_to_the_api() {
        let c = Cookies::default();
        c.note(&answer(&["a=1; Path=/billing", "b=2; Path=/; Domain=example.com", "c=3; Path=/api", "d=4; Path=/ap"]));
        assert_eq!(sent(&c), "c=3");
    }

    /// The point of it: after a restart Discord sees the device it knows.
    #[test]
    fn the_device_is_the_same_after_a_restart() {
        let file = place("restart");
        let c = Cookies::default();
        c.keep_in(file.clone());
        c.note(&answer(&["__dcfduid=aa1; Max-Age=157680000; Path=/", "_cfuvid=bb2; Path=/", "__Secure-recent_mfa=proof; Max-Age=300; Path=/"]));
        assert!(sent(&c).contains("proof"));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(std::fs::metadata(&file).unwrap().permissions().mode() & 0o777, 0o600);
        }
        let again = Cookies::default();
        again.keep_in(file.clone());
        // Not the one meant for a single visit, nor the proof of a password
        // just typed.
        assert_eq!(sent(&again), "__dcfduid=aa1");
        // A damaged file is as good as none.
        std::fs::write(&file, "{").unwrap();
        let fresh = Cookies::default();
        fresh.keep_in(file.clone());
        assert_eq!(fresh.header(), None);
        fresh.note(&answer(&["__dcfduid=dd4; Max-Age=60; Path=/"]));
        assert!(std::fs::read_to_string(&file).unwrap().contains("dd4"));
        let _ = std::fs::remove_dir_all(file.parent().unwrap());
    }

    #[test]
    fn the_login_page_and_the_app_are_one_device() {
        let c = Cookies::default();
        let page = [device_cookie("__dcfduid", "aa1"), device_cookie("__sdcfduid", "bb2")];
        assert_eq!((c.adopt([]), c.adopt(page.clone()), c.adopt(page)), (Seen::Unknown, Seen::New, Seen::Before));
        assert_eq!(sent(&c), "__dcfduid=aa1; __sdcfduid=bb2");
        assert_eq!(c.device().iter().map(|d| d.value.as_str()).collect::<Vec<_>>(), ["aa1", "bb2"]);
    }

    /// What a browser proved about itself on the page isn't the app's to use.
    #[test]
    fn a_browsers_clearance_stays_with_the_page() {
        let c = Cookies::default();
        c.adopt([device_cookie("cf_clearance", "x"), device_cookie("__cf_bm", "y"), device_cookie("__dcfduid", "aa1")]);
        assert_eq!(sent(&c), "__dcfduid=aa1");
        c.note(&answer(&["_cfuvid=z; Path=/"]));
        assert_eq!(c.device().len(), 1);
    }

    #[test]
    fn values_that_would_break_the_header_are_left_out() {
        let c = Cookies::default();
        c.adopt([device_cookie("__dcfduid", "a; b=c"), device_cookie("__sdcfduid", "ok\r\nx: y")]);
        assert_eq!(c.header(), None);
    }
}
