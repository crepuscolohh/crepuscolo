//! Linux: the desktop around the window, over D-Bus. Notifications you can
//! click (they open the chat they're about, and go away once you've read it
//! there), the unread count on the dock's icon, and the system's light / dark
//! theme, contrast and animation settings.
//!
//! It is all done on threads of its own, so a slow service never holds up the
//! window (or a slow portal, the notifications).

use std::collections::HashMap;
use std::sync::mpsc::{Receiver, Sender};
use std::sync::{Mutex, OnceLock, PoisonError};
use zbus::blocking::{Connection, MessageIterator, Proxy};
use zbus::zvariant::{OwnedValue, Value};

const NOTIFICATIONS: &str = "org.freedesktop.Notifications";
const PORTAL: &str = "org.freedesktop.portal.Desktop";
const PORTAL_SETTINGS: &str = "org.freedesktop.portal.Settings";

enum Ask {
    Notify { about: Option<u64>, title: String, body: String },
    /// Read elsewhere: its notification isn't news any more.
    Seen(u64),
    Badge { count: u32 },
    /// Clicked, or gone, says the notification service.
    Clicked(u32),
    Closed(u32),
}

/// What people chose in their system's settings.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Look {
    pub light: bool,
    pub animations: bool,
    pub high_contrast: bool,
}

/// Until the desktop has answered (or when it can't): dark, animated.
const UNKNOWN: Look = Look { light: false, animations: true, high_contrast: false };

static ASK: OnceLock<Mutex<Sender<Ask>>> = OnceLock::new();
static LOOK: Mutex<Look> = Mutex::new(UNKNOWN);
static CLICKED: Mutex<Option<Click>> = Mutex::new(None);

/// A notification was clicked: about this channel, if about one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Click(pub Option<u64>);

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

fn ask(what: Ask) {
    if let Some(tx) = ASK.get() {
        let _ = lock(tx).send(what);
    }
}

/// Connect to the desktop. `wake` is called when there's something to look at
/// ([`clicked`], [`look`]).
pub fn start(wake: impl Fn() + Clone + Send + 'static) {
    let (tx, rx) = std::sync::mpsc::channel();
    if ASK.set(Mutex::new(tx.clone())).is_err() {
        return;
    }
    let _ = std::thread::Builder::new().name("crepuscolo-desktop".into()).spawn(move || {
        if let Err(e) = run(&rx, tx, wake) {
            log::info!("desktop: no session bus ({e}): no notifications, dock badge or system theme");
        }
    });
}

/// Tell the person something; clicking it opens the channel it's `about`.
/// A newer one about the same channel takes its place.
pub fn notify(about: Option<u64>, title: &str, body: &str) {
    ask(Ask::Notify { about, title: title.into(), body: body.into() });
}

/// You've read this channel.
pub fn seen(channel: u64) {
    ask(Ask::Seen(channel));
}

/// The number on the dock's icon (0: none). Ubuntu's and KDE's docks show it.
pub fn set_badge(count: u32) {
    ask(Ask::Badge { count });
}

pub fn look() -> Look {
    *lock(&LOOK)
}

/// The last notification clicked, once.
pub fn clicked() -> Option<Click> {
    lock(&CLICKED).take()
}

/// Notification services read the text as markup: what people write isn't.
fn escaped(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

type Settings = HashMap<String, HashMap<String, OwnedValue>>;

/// The settings portal's answer (keys the desktop doesn't have are missing).
fn look_from(settings: &Settings) -> Look {
    let number = |key: &str| settings.get("org.freedesktop.appearance").and_then(|s| s.get(key)).and_then(|v| u32::try_from(v).ok());
    let animations = settings.get("org.gnome.desktop.interface").and_then(|s| s.get("enable-animations")).and_then(|v| bool::try_from(v).ok());
    Look {
        // 1: dark, 2: light, 0: no preference (GNOME's "Light").
        light: number("color-scheme").map_or(UNKNOWN.light, |n| n != 1),
        animations: animations.unwrap_or(UNKNOWN.animations) && number("reduced-motion") != Some(1),
        high_contrast: number("contrast") == Some(1),
    }
}

fn read_look(bus: &Connection) -> Option<Look> {
    let portal = Proxy::new(bus, PORTAL, "/org/freedesktop/portal/desktop", PORTAL_SETTINGS).ok()?;
    let settings: Settings = portal.call("ReadAll", &(&["org.freedesktop.appearance", "org.gnome.desktop.interface"][..],)).ok()?;
    Some(look_from(&settings))
}

/// Call `heard` with every signal of `interface`, for as long as the bus lives.
fn watch(bus: &Connection, interface: &str, heard: impl Fn(&zbus::Message) + Send + 'static) {
    let rule = format!("type='signal',interface='{interface}'");
    match MessageIterator::for_match_rule(rule.as_str(), bus, None) {
        Ok(signals) => {
            let _ = std::thread::Builder::new().name("crepuscolo-dbus".into()).spawn(move || signals.flatten().for_each(|m| heard(&m)));
        }
        Err(e) => log::debug!("desktop: can't listen to {interface}: {e}"),
    }
}

fn run(rx: &Receiver<Ask>, tx: Sender<Ask>, wake: impl Fn() + Clone + Send + 'static) -> zbus::Result<()> {
    let bus = Connection::session()?;

    let on_click = wake.clone();
    watch(&bus, NOTIFICATIONS, move |m| {
        let header = m.header();
        let what = match header.member().map(|n| n.as_str()) {
            Some("ActionInvoked") => m.body().deserialize::<(u32, String)>().map(|(id, _)| Ask::Clicked(id)),
            Some("NotificationClosed") => m.body().deserialize::<(u32, u32)>().map(|(id, _)| Ask::Closed(id)),
            _ => return,
        };
        if let Ok(what) = what {
            let _ = tx.send(what);
        }
    });

    // (On its own: the portal may take its time to start.)
    let portal = bus.clone();
    let _ = std::thread::Builder::new().name("crepuscolo-look".into()).spawn(move || {
        let show_look = {
            let bus = portal.clone();
            move || {
                if let Some(look) = read_look(&bus) {
                    if std::mem::replace(&mut *lock(&LOOK), look) != look {
                        wake();
                    }
                }
            }
        };
        show_look();
        watch(&portal, PORTAL_SETTINGS, move |_| show_look());
    });

    let service = Proxy::new(&bus, NOTIFICATIONS, "/org/freedesktop/Notifications", NOTIFICATIONS)?;
    // Asked for with the first notification: that may start the service.
    let mut markup: Option<bool> = None;
    // What is on screen: the notification about each channel (0: about none).
    let mut shown: HashMap<u64, u32> = HashMap::new();
    for what in rx {
        match what {
            Ask::Notify { about, title, body } => {
                let markup = *markup.get_or_insert_with(|| {
                    let can: zbus::Result<Vec<String>> = service.call("GetCapabilities", &());
                    can.is_ok_and(|c| c.iter().any(|c| c == "body-markup"))
                });
                let body = if markup { escaped(&body) } else { body };
                let slot = about.unwrap_or(0);
                let replaces = shown.get(&slot).copied().unwrap_or(0);
                // (A slice: D-Bus' type for a fixed array is a struct.)
                let actions = &["default", "Open"][..];
                let hints = HashMap::from([("desktop-entry", Value::from("crepuscolo")), ("category", Value::from("im.received"))]);
                let sent: zbus::Result<u32> = service.call("Notify", &("Crepuscolo", replaces, "crepuscolo", title, body, actions, hints, -1i32));
                match sent {
                    Ok(id) => {
                        shown.insert(slot, id);
                    }
                    Err(e) => log::info!("desktop: the notification couldn't be shown: {e}"),
                }
            }
            Ask::Seen(channel) => {
                if let Some(id) = shown.remove(&channel) {
                    let _: zbus::Result<()> = service.call("CloseNotification", &(id,));
                }
            }
            Ask::Clicked(id) => {
                if let Some(slot) = shown.iter().find(|(_, shown)| **shown == id).map(|(slot, _)| *slot) {
                    *lock(&CLICKED) = Some(Click((slot != 0).then_some(slot)));
                    on_click();
                }
            }
            Ask::Closed(id) => shown.retain(|_, shown| *shown != id),
            Ask::Badge { count } => {
                let props = HashMap::from([("count", Value::from(i64::from(count))), ("count-visible", Value::from(count > 0))]);
                let _ = bus.emit_signal(None::<&str>, "/dev/crepuscolo/Launcher", "com.canonical.Unity.LauncherEntry", "Update", &("application://crepuscolo.desktop", props));
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    fn settings(list: &[(&str, &str, Value)]) -> Settings {
        let mut out = Settings::new();
        for (space, key, value) in list {
            out.entry(space.to_string()).or_default().insert(key.to_string(), OwnedValue::try_from(value.try_clone().unwrap()).unwrap());
        }
        out
    }

    #[test]
    fn the_systems_look_is_read() {
        const A: &str = "org.freedesktop.appearance";
        const G: &str = "org.gnome.desktop.interface";
        assert_eq!(look_from(&settings(&[])), UNKNOWN);
        assert!(!look_from(&settings(&[(A, "color-scheme", Value::U32(1))])).light);
        assert!(look_from(&settings(&[(A, "color-scheme", Value::U32(2))])).light);
        // No preference: GNOME's own look, which is light.
        assert!(look_from(&settings(&[(A, "color-scheme", Value::U32(0))])).light);
        assert!(look_from(&settings(&[(A, "contrast", Value::U32(1))])).high_contrast);
        assert!(!look_from(&settings(&[(G, "enable-animations", Value::Bool(false))])).animations);
        assert!(!look_from(&settings(&[(A, "reduced-motion", Value::U32(1))])).animations);
    }

    #[test]
    fn what_people_write_isnt_markup() {
        assert_eq!(escaped("a < b && <img src=x>"), "a &lt; b &amp;&amp; &lt;img src=x&gt;");
    }

    /// The whole exchange, with a notification service of our own on a bus of
    /// its own (never the desktop's):
    /// `dbus-run-session -- cargo test -p rustcord -- --ignored desktop::`.
    #[test]
    #[ignore]
    fn notifications_are_clicked_replaced_and_taken_back() {
        #[derive(Clone, Default)]
        struct Service(std::sync::Arc<Mutex<Vec<String>>>);
        #[zbus::interface(name = "org.freedesktop.Notifications")]
        impl Service {
            fn get_capabilities(&self) -> Vec<String> {
                vec!["body-markup".into(), "actions".into()]
            }
            #[allow(clippy::too_many_arguments)]
            fn notify(&self, app: &str, replaces: u32, _icon: &str, title: &str, body: &str, actions: Vec<String>, _hints: HashMap<String, OwnedValue>, _timeout: i32) -> u32 {
                lock(&self.0).push(format!("{app}|{replaces}|{title}|{body}|{}", actions.join(",")));
                if replaces > 0 { replaces } else { 40 + lock(&self.0).len() as u32 }
            }
            fn close_notification(&self, id: u32) {
                lock(&self.0).push(format!("close {id}"));
            }
        }
        let service = Service::default();
        let bus = zbus::blocking::connection::Builder::session()
            .unwrap()
            .serve_at("/org/freedesktop/Notifications", service.clone())
            .unwrap()
            .name("org.freedesktop.Notifications")
            .unwrap()
            .build()
            .unwrap();
        // The dock.
        let (said, dock) = std::sync::mpsc::channel();
        let listener = Connection::session().unwrap();
        std::thread::spawn(move || {
            let rule = "type='signal',interface='com.canonical.Unity.LauncherEntry',member='Update'";
            for m in zbus::blocking::MessageIterator::for_match_rule(rule, &listener, None).unwrap().flatten() {
                let (uri, props): (String, HashMap<String, OwnedValue>) = m.body().deserialize().unwrap();
                let count = i64::try_from(&props["count"]).unwrap();
                let _ = said.send((uri, count, bool::try_from(&props["count-visible"]).unwrap()));
            }
        });

        let until = |what: &str, ok: &dyn Fn() -> bool| {
            for _ in 0..100 {
                if ok() {
                    return;
                }
                std::thread::sleep(Duration::from_millis(50));
            }
            panic!("never: {what}; heard {:?}", lock(&service.0));
        };
        start(|| {});
        notify(Some(7), "Pat", "a <b>");
        until("shown", &|| lock(&service.0).len() == 1);
        assert_eq!(lock(&service.0)[0], "Crepuscolo|0|Pat|a &lt;b&gt;|default,Open");
        notify(Some(7), "Pat", "again");
        until("shown again", &|| lock(&service.0).len() == 2);
        assert_eq!(lock(&service.0)[1], "Crepuscolo|41|Pat|again|default,Open", "in the first one's place");
        // Give the signal watcher a moment to be registered, then click.
        std::thread::sleep(Duration::from_millis(300));
        bus.emit_signal(None::<&str>, "/org/freedesktop/Notifications", "org.freedesktop.Notifications", "ActionInvoked", &(41u32, "default")).unwrap();
        until("clicked", &|| lock(&CLICKED).is_some());
        assert_eq!(clicked(), Some(Click(Some(7))));
        assert_eq!(clicked(), None);
        notify(Some(8), "Sam", "hi");
        until("the other", &|| lock(&service.0).len() == 3);
        seen(8);
        until("taken back", &|| lock(&service.0).last().is_some_and(|l| l == "close 43"));
        set_badge(5);
        assert_eq!(dock.recv_timeout(Duration::from_secs(5)).unwrap(), ("application://crepuscolo.desktop".into(), 5, true));
        set_badge(0);
        assert_eq!(dock.recv_timeout(Duration::from_secs(5)).unwrap(), ("application://crepuscolo.desktop".into(), 0, false));
    }
}
