//! Native Linux/Debian screen and window capture for Go Live.
//!
//! Supports BOTH Linux display stacks cleanly:
//! - **X11 (Native `x11rb`)**: enumerates physical monitors via RandR 1.5 and visible titled
//!   application windows via EWMH `_NET_CLIENT_LIST`, generates live thumbnails, captures
//!   frames in pure Rust with automatic window-to-root fallback, and composites the real mouse
//!   cursor via XFixes `get_cursor_image`.
//! - **Wayland (`ashpd` XDG Desktop Portal + PipeWire)**: opens the native Debian GNOME/KDE
//!   ScreenCast portal, obtains the PipeWire remote FD and stream node ID, and streams BGRA
//!   frames through `gst-launch-1.0 pipewiresrc`.
//! - **System Audio**: best-effort desktop audio loopback via PipeWire (`pw-cat`), PulseAudio
//!   (`parec`), or GStreamer (`pulsesrc`), see `audio_linux.rs`.

use super::{AudioChunk, NativeSource, RawFrame, Settings, SourceId};
use std::io::Read;
use std::os::fd::AsRawFd;
use std::process::{Child, Command, Stdio};
use std::sync::{
    Arc,
    atomic::{AtomicBool, AtomicU64, Ordering},
    mpsc::{Receiver, SyncSender},
};
use std::time::{Duration, Instant};
use x11rb::connection::Connection;
use x11rb::protocol::randr::ConnectionExt as RandrExt;
use x11rb::protocol::xfixes::ConnectionExt as XfixesExt;
use x11rb::protocol::xproto::{Atom, AtomEnum, ConnectionExt as _, ImageFormat, MapState, Window};
use x11rb::rust_connection::RustConnection;

#[path = "audio_linux.rs"]
mod audio;

const MAX_SOURCES: usize = 64;
const MAX_NAME_BYTES: usize = 256;
const MAX_SOURCE_WIDTH: u32 = 7680;
const MAX_SOURCE_HEIGHT: u32 = 4320;
const MAX_FRAME_WIDTH: u32 = 3840;
const MAX_FRAME_HEIGHT: u32 = 2160;

/// Special `Display` ID representing an interactive Wayland / XDG Desktop Portal share.
const PORTAL_SOURCE_ID: u64 = 0xFFFF_FFFF_0000_0001;

fn bounded_name(mut name: String) -> String {
    if name.len() > MAX_NAME_BYTES {
        let mut end = MAX_NAME_BYTES;
        while !name.is_char_boundary(end) {
            end -= 1;
        }
        name.truncate(end);
        name.shrink_to_fit();
    }
    name
}

/// True when the desktop session is Wayland (even if the client itself uses XWayland).
pub(crate) fn is_wayland_session() -> bool {
    std::env::var_os("CREPUSCOLO_SESSION_WAYLAND").is_some()
        || std::env::var("XDG_SESSION_TYPE")
            .is_ok_and(|s| s.eq_ignore_ascii_case("wayland"))
        || std::env::var_os("WAYLAND_DISPLAY").is_some()
}

pub(crate) fn backend_name() -> &'static str {
    if is_wayland_session() {
        "Wayland Portal (PipeWire)"
    } else {
        "X11 Native (RandR + XFixes)"
    }
}

#[derive(Clone, Debug)]
struct X11Monitor {
    id: u64,
    name: String,
    x: i16,
    y: i16,
    width: u16,
    height: u16,
}

fn x11_monitors(conn: &RustConnection, screen_num: usize) -> Vec<X11Monitor> {
    let screen = &conn.setup().roots[screen_num];
    let root = screen.root;
    let mut monitors = Vec::new();

    if let Ok(cookie) = conn.randr_get_monitors(root, true) {
        if let Ok(reply) = cookie.reply() {
            let count = reply.monitors.len();
            for (idx, m) in reply.monitors.iter().enumerate() {
                if m.width == 0
                    || m.height == 0
                    || u32::from(m.width) > MAX_SOURCE_WIDTH
                    || u32::from(m.height) > MAX_SOURCE_HEIGHT
                {
                    continue;
                }
                let raw_name = conn
                    .get_atom_name(m.name)
                    .ok()
                    .and_then(|c| c.reply().ok())
                    .map(|r| String::from_utf8_lossy(&r.name).trim().to_string())
                    .filter(|s| !s.is_empty())
                    .unwrap_or_else(|| format!("Display {}", idx + 1));
                let label = if m.primary && count > 1 {
                    format!("{raw_name} • Primary ({}×{})", m.width, m.height)
                } else {
                    format!("{raw_name} ({}×{})", m.width, m.height)
                };
                monitors.push(X11Monitor {
                    id: (idx as u64) + 1,
                    name: bounded_name(label),
                    x: m.x,
                    y: m.y,
                    width: m.width,
                    height: m.height,
                });
            }
        }
    }

    if monitors.is_empty() && screen.width_in_pixels > 0 && screen.height_in_pixels > 0 {
        monitors.push(X11Monitor {
            id: 1,
            name: bounded_name(format!(
                "Primary Screen ({}×{})",
                screen.width_in_pixels, screen.height_in_pixels
            )),
            x: 0,
            y: 0,
            width: screen.width_in_pixels,
            height: screen.height_in_pixels,
        });
    }
    monitors
}

fn intern(conn: &RustConnection, name: &[u8]) -> Option<Atom> {
    conn.intern_atom(false, name)
        .ok()?
        .reply()
        .ok()
        .map(|r| r.atom)
        .filter(|&a| a != 0)
}

fn read_window_title(
    conn: &RustConnection,
    win: Window,
    net_wm_name: Option<Atom>,
    utf8_string: Option<Atom>,
) -> Option<String> {
    if let (Some(atom), Some(utf8)) = (net_wm_name, utf8_string) {
        if let Ok(cookie) = conn.get_property(false, win, atom, utf8, 0, 1024) {
            if let Ok(reply) = cookie.reply() {
                if !reply.value.is_empty() {
                    let s = String::from_utf8_lossy(&reply.value).trim().to_string();
                    if !s.is_empty() {
                        return Some(s);
                    }
                }
            }
        }
    }
    if let Ok(cookie) =
        conn.get_property(false, win, AtomEnum::WM_NAME, AtomEnum::STRING, 0, 1024)
    {
        if let Ok(reply) = cookie.reply() {
            if !reply.value.is_empty() {
                let s = String::from_utf8_lossy(&reply.value).trim().to_string();
                if !s.is_empty() {
                    return Some(s);
                }
            }
        }
    }
    None
}

fn x11_windows(conn: &RustConnection, screen_num: usize) -> Vec<NativeSource> {
    let root = conn.setup().roots[screen_num].root;
    let Some(net_client_list) = intern(conn, b"_NET_CLIENT_LIST") else {
        return Vec::new();
    };
    let net_wm_name = intern(conn, b"_NET_WM_NAME");
    let utf8_string = intern(conn, b"UTF8_STRING");
    let net_wm_type = intern(conn, b"_NET_WM_WINDOW_TYPE");
    let type_desktop = intern(conn, b"_NET_WM_WINDOW_TYPE_DESKTOP");
    let type_dock = intern(conn, b"_NET_WM_WINDOW_TYPE_DOCK");
    let type_splash = intern(conn, b"_NET_WM_WINDOW_TYPE_SPLASH");
    let net_wm_state = intern(conn, b"_NET_WM_STATE");
    let state_hidden = intern(conn, b"_NET_WM_STATE_HIDDEN");

    let Ok(cookie) = conn.get_property(false, root, net_client_list, AtomEnum::WINDOW, 0, 4096)
    else {
        return Vec::new();
    };
    let Ok(reply) = cookie.reply() else {
        return Vec::new();
    };
    let Some(wins) = reply.value32() else {
        return Vec::new();
    };

    let mut out = Vec::new();
    for win in wins {
        if win == 0 || win == root {
            continue;
        }
        let Some(attr) = conn.get_window_attributes(win).ok().and_then(|c| c.reply().ok()) else {
            continue;
        };
        if attr.map_state != MapState::VIEWABLE {
            continue;
        }
        // Skip desktop shells, panels/docks, and splash windows.
        if let Some(type_atom) = net_wm_type {
            if let Some(r) = conn
                .get_property(false, win, type_atom, AtomEnum::ATOM, 0, 16)
                .ok()
                .and_then(|c| c.reply().ok())
            {
                if r.value32().is_some_and(|mut it| {
                    it.any(|a| {
                        Some(a) == type_desktop || Some(a) == type_dock || Some(a) == type_splash
                    })
                }) {
                    continue;
                }
            }
        }
        // Skip minimized/hidden windows.
        if let (Some(state_atom), Some(hidden_atom)) = (net_wm_state, state_hidden) {
            if let Some(r) = conn
                .get_property(false, win, state_atom, AtomEnum::ATOM, 0, 32)
                .ok()
                .and_then(|c| c.reply().ok())
            {
                if r.value32()
                    .is_some_and(|mut it| it.any(|a| a == hidden_atom))
                {
                    continue;
                }
            }
        }
        let Some(geom) = conn.get_geometry(win).ok().and_then(|c| c.reply().ok()) else {
            continue;
        };
        if geom.width < 64
            || geom.height < 64
            || u32::from(geom.width) > MAX_SOURCE_WIDTH
            || u32::from(geom.height) > MAX_SOURCE_HEIGHT
        {
            continue;
        }
        let Some(title) = read_window_title(conn, win, net_wm_name, utf8_string) else {
            continue;
        };
        out.push(NativeSource {
            id: SourceId::Window(u64::from(win)),
            name: bounded_name(title),
        });
        if out.len() >= MAX_SOURCES {
            break;
        }
    }
    out
}

/// Monitors first, then visible titled windows (plus Wayland Portal entry when on Wayland).
pub(crate) fn sources() -> Result<Vec<NativeSource>, &'static str> {
    let mut out = Vec::with_capacity(16);
    let wayland = is_wayland_session();

    if wayland {
        out.push(NativeSource {
            id: SourceId::Display(PORTAL_SOURCE_ID),
            name: "Wayland Screen / Window (PipeWire Portal)".to_owned(),
        });
    }

    if let Ok((conn, screen_num)) = RustConnection::connect(None) {
        if !wayland {
            for m in x11_monitors(&conn, screen_num) {
                out.push(NativeSource {
                    id: SourceId::Display(m.id),
                    name: m.name,
                });
                if out.len() >= MAX_SOURCES {
                    return Ok(out);
                }
            }
        }
        for w in x11_windows(&conn, screen_num) {
            out.push(w);
            if out.len() >= MAX_SOURCES {
                break;
            }
        }
    } else if !wayland {
        return Err("Could not connect to X11 display or Wayland portal");
    }

    if out.is_empty() {
        return Err("No shareable screens or windows were found");
    }
    Ok(out)
}

/// The current native size of a source.
pub(crate) fn source_size(id: SourceId) -> Result<(u32, u32), &'static str> {
    match id {
        SourceId::Display(PORTAL_SOURCE_ID) => {
            if let Ok((conn, screen_num)) = RustConnection::connect(None) {
                if let Some(first) = x11_monitors(&conn, screen_num).first() {
                    return Ok((u32::from(first.width), u32::from(first.height)));
                }
            }
            Ok((1920, 1080))
        }
        SourceId::Display(mon_id) => {
            let (conn, screen_num) =
                RustConnection::connect(None).map_err(|_| "Could not connect to X11 display")?;
            let mon = x11_monitors(&conn, screen_num)
                .into_iter()
                .find(|m| m.id == mon_id)
                .ok_or("Selected display is no longer available")?;
            Ok((u32::from(mon.width), u32::from(mon.height)))
        }
        SourceId::Window(win_id) => {
            let (conn, _screen_num) =
                RustConnection::connect(None).map_err(|_| "Could not connect to X11 display")?;
            let win = u32::try_from(win_id).map_err(|_| "Invalid X11 window ID")?;
            let geom = conn
                .get_geometry(win)
                .ok()
                .and_then(|c| c.reply().ok())
                .ok_or("Selected window is no longer available")?;
            if geom.width < 2 || geom.height < 2 {
                return Err("Selected window dimensions are unavailable");
            }
            Ok((u32::from(geom.width), u32::from(geom.height)))
        }
        SourceId::Camera(_) => Err("A camera is not a screen source"),
    }
}

/// Convert raw X11 `get_image` bytes into opaque BGRA rows (`width * 4` bytes per row).
fn normalize_x11_image(raw: &[u8], width: u32, height: u32, dst: &mut Vec<u8>) -> Result<(), &'static str> {
    let pixels = (width as usize)
        .checked_mul(height as usize)
        .ok_or("Captured X11 dimensions overflow")?;
    let expected_bgra = pixels.checked_mul(4).ok_or("Captured X11 size overflow")?;
    let expected_bgr = pixels.checked_mul(3).ok_or("Captured X11 size overflow")?;

    dst.clear();
    dst.reserve_exact(expected_bgra);

    if raw.len() >= expected_bgra {
        dst.extend_from_slice(&raw[..expected_bgra]);
        for px in dst.chunks_exact_mut(4) {
            px[3] = 255;
        }
        Ok(())
    } else if raw.len() >= expected_bgr {
        for px in raw[..expected_bgr].chunks_exact(3) {
            dst.extend_from_slice(&[px[0], px[1], px[2], 255]);
        }
        Ok(())
    } else {
        Err("X11 returned an unsupported pixel format")
    }
}

/// Draw the XFixes mouse cursor image onto a BGRA frame (origin = capture rect in root coords).
fn draw_x11_cursor(
    conn: &RustConnection,
    origin_x: i32,
    origin_y: i32,
    width: u32,
    height: u32,
    bgra: &mut [u8],
) {
    let Ok(cookie) = conn.xfixes_get_cursor_image() else {
        return;
    };
    let Ok(cur) = cookie.reply() else {
        return;
    };
    let cw = usize::from(cur.width);
    let ch = usize::from(cur.height);
    if cw == 0 || ch == 0 || cur.cursor_image.len() < cw * ch {
        return;
    }
    let left = i32::from(cur.x) - i32::from(cur.xhot) - origin_x;
    let top = i32::from(cur.y) - i32::from(cur.yhot) - origin_y;
    let fw = width as i32;
    let fh = height as i32;

    if left >= fw || top >= fh || left + (cw as i32) <= 0 || top + (ch as i32) <= 0 {
        return;
    }

    let stride = width as usize * 4;
    for cy in 0..ch {
        let dy = top + cy as i32;
        if dy < 0 || dy >= fh {
            continue;
        }
        let row_off = dy as usize * stride;
        let src_row = cy * cw;
        for cx in 0..cw {
            let dx = left + cx as i32;
            if dx < 0 || dx >= fw {
                continue;
            }
            // XFixes cursor pixels are premultiplied ARGB32.
            let argb = cur.cursor_image[src_row + cx];
            let a = (argb >> 24) & 0xff;
            if a == 0 {
                continue;
            }
            let r = (argb >> 16) & 0xff;
            let g = (argb >> 8) & 0xff;
            let b = argb & 0xff;
            let dst_off = row_off + dx as usize * 4;
            if a == 255 {
                bgra[dst_off] = b as u8;
                bgra[dst_off + 1] = g as u8;
                bgra[dst_off + 2] = r as u8;
                bgra[dst_off + 3] = 255;
            } else {
                let inv = 255 - a;
                let db = u32::from(bgra[dst_off]);
                let dg = u32::from(bgra[dst_off + 1]);
                let dr = u32::from(bgra[dst_off + 2]);
                bgra[dst_off] = (b + (db * inv + 127) / 255).min(255) as u8;
                bgra[dst_off + 1] = (g + (dg * inv + 127) / 255).min(255) as u8;
                bgra[dst_off + 2] = (r + (dr * inv + 127) / 255).min(255) as u8;
                bgra[dst_off + 3] = 255;
            }
        }
    }
}

#[derive(Clone, Copy)]
struct CachedMonitor {
    id: u64,
    x: i16,
    y: i16,
    width: u16,
    height: u16,
    fetched_at: Instant,
}

/// Grab one BGRA frame of an X11 monitor or window.
fn capture_x11_once(
    conn: &RustConnection,
    screen_num: usize,
    source: SourceId,
    draw_cursor: bool,
    mut buf: Vec<u8>,
    mut cached_mon: Option<&mut Option<CachedMonitor>>,
) -> Result<RawFrame, &'static str> {
    let screen = &conn.setup().roots[screen_num];
    let root = screen.root;
    let root_w = i32::from(screen.width_in_pixels);
    let root_h = i32::from(screen.height_in_pixels);

    let (raw_bytes, width, height, origin_x, origin_y) = match source {
        SourceId::Display(mon_id) => {
            let (mx, my, mw, mh) = if let Some(cm) = cached_mon
                .as_deref()
                .and_then(|c| c.as_ref())
                .filter(|c| c.id == mon_id && c.fetched_at.elapsed() < Duration::from_secs(2))
            {
                (cm.x, cm.y, cm.width, cm.height)
            } else {
                let mon = x11_monitors(conn, screen_num)
                    .into_iter()
                    .find(|m| m.id == mon_id)
                    .ok_or("Selected display is no longer available")?;
                if let Some(slot) = cached_mon.as_deref_mut() {
                    *slot = Some(CachedMonitor {
                        id: mon_id,
                        x: mon.x,
                        y: mon.y,
                        width: mon.width,
                        height: mon.height,
                        fetched_at: Instant::now(),
                    });
                }
                (mon.x, mon.y, mon.width, mon.height)
            };
            let x0 = i32::from(mx).clamp(0, root_w.saturating_sub(1));
            let y0 = i32::from(my).clamp(0, root_h.saturating_sub(1));
            let w = i32::from(mw)
                .min(root_w - x0)
                .min(MAX_FRAME_WIDTH as i32);
            let h = i32::from(mh)
                .min(root_h - y0)
                .min(MAX_FRAME_HEIGHT as i32);
            if w < 2 || h < 2 {
                if let Some(slot) = cached_mon.as_deref_mut() {
                    *slot = None;
                }
                return Err("Selected display is off-screen");
            }
            let img = match conn
                .get_image(
                    ImageFormat::Z_PIXMAP,
                    root,
                    x0 as i16,
                    y0 as i16,
                    w as u16,
                    h as u16,
                    !0,
                )
                .ok()
                .and_then(|c| c.reply().ok())
            {
                Some(img) => img,
                None => {
                    if let Some(slot) = cached_mon.as_deref_mut() {
                        *slot = None;
                    }
                    return Err("X11 display capture failed");
                }
            };
            (img.data, w as u32, h as u32, x0, y0)
        }
        SourceId::Window(win_id) => {
            let win = u32::try_from(win_id).map_err(|_| "Invalid X11 window ID")?;
            let geom = conn
                .get_geometry(win)
                .ok()
                .and_then(|c| c.reply().ok())
                .ok_or("Selected window closed")?;
            let w = u32::from(geom.width).min(MAX_FRAME_WIDTH);
            let h = u32::from(geom.height).min(MAX_FRAME_HEIGHT);
            if w < 2 || h < 2 {
                return Err("Selected window is minimized or empty");
            }
            let pos = conn
                .translate_coordinates(win, root, 0, 0)
                .ok()
                .and_then(|c| c.reply().ok())
                .map(|r| (i32::from(r.dst_x), i32::from(r.dst_y)))
                .unwrap_or((0, 0));

            // Prefer capturing the window drawable directly (works even when overlapped on compositors).
            if let Some(img) = conn
                .get_image(ImageFormat::Z_PIXMAP, win, 0, 0, w as u16, h as u16, !0)
                .ok()
                .and_then(|c| c.reply().ok())
            {
                (img.data, w, h, pos.0, pos.1)
            } else {
                // Fallback: capture the visible region of the window from the root window.
                let x0 = pos.0.clamp(0, root_w.saturating_sub(1));
                let y0 = pos.1.clamp(0, root_h.saturating_sub(1));
                let x1 = (pos.0 + w as i32).clamp(x0, root_w);
                let y1 = (pos.1 + h as i32).clamp(y0, root_h);
                let cw = (x1 - x0).min(MAX_FRAME_WIDTH as i32);
                let ch = (y1 - y0).min(MAX_FRAME_HEIGHT as i32);
                if cw < 2 || ch < 2 {
                    return Err("Selected window is off-screen");
                }
                let img = conn
                    .get_image(
                        ImageFormat::Z_PIXMAP,
                        root,
                        x0 as i16,
                        y0 as i16,
                        cw as u16,
                        ch as u16,
                        !0,
                    )
                    .ok()
                    .and_then(|c| c.reply().ok())
                    .ok_or("X11 window capture failed")?;
                (img.data, cw as u32, ch as u32, x0, y0)
            }
        }
        SourceId::Camera(_) => return Err("A camera is not a screen source"),
    };

    normalize_x11_image(&raw_bytes, width, height, &mut buf)?;
    if draw_cursor {
        draw_x11_cursor(conn, origin_x, origin_y, width, height, &mut buf);
    }

    Ok(RawFrame {
        width,
        height,
        stride: width as usize * 4,
        data: buf,
    })
}

/// One still of a source for the Share Picker thumbnail.
pub(crate) fn thumbnail(id: SourceId) -> Option<RawFrame> {
    if id == SourceId::Display(PORTAL_SOURCE_ID) || matches!(id, SourceId::Camera(_)) {
        return None;
    }
    let (conn, screen_num) = RustConnection::connect(None).ok()?;
    capture_x11_once(&conn, screen_num, id, false, Vec::new(), None).ok()
}

pub(crate) struct Outputs {
    pub frames: SyncSender<RawFrame>,
    pub recycle: Receiver<Vec<u8>>,
    pub audio: Option<tokio::sync::mpsc::Sender<AudioChunk>>,
    pub stop: Arc<AtomicBool>,
    pub ready: Arc<AtomicBool>,
    pub audio_epoch: Arc<AtomicU64>,
    pub pending: Arc<AtomicBool>,
    pub cancel: Arc<AtomicBool>,
}

pub(crate) struct Capture {
    halt: Arc<AtomicBool>,
    child_pid: Arc<std::sync::Mutex<Option<u32>>>,
    thread: Option<std::thread::JoinHandle<()>>,
    audio: Option<audio::Audio>,
}

impl Drop for Capture {
    fn drop(&mut self) {
        self.halt.store(true, Ordering::Release);
        self.audio.take();
        if let Ok(mut guard) = self.child_pid.lock() {
            if let Some(pid) = guard.take() {
                kill_pid(pid);
            }
        }
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

#[allow(unsafe_code)]
fn kill_pid(pid: u32) {
    // SAFETY: `pid` is a child process spawned by this capture session.
    unsafe {
        let _ = libc::kill(pid as libc::pid_t, libc::SIGTERM);
    }
}

impl Capture {
    pub(crate) fn start(settings: Settings, outputs: Outputs) -> Result<Self, &'static str> {
        if settings.width == 0
            || settings.height == 0
            || settings.width > MAX_FRAME_WIDTH
            || settings.height > MAX_FRAME_HEIGHT
            || settings.fps == 0
        {
            return Err("Invalid screen capture settings");
        }

        let Outputs {
            frames,
            recycle,
            audio,
            stop,
            ready,
            audio_epoch,
            pending,
            cancel,
        } = outputs;

        let halt = Arc::new(AtomicBool::new(false));
        let child_pid = Arc::new(std::sync::Mutex::new(None));

        let thread = if settings.source == SourceId::Display(PORTAL_SOURCE_ID) {
            let halt_w = halt.clone();
            let pid_w = child_pid.clone();
            let (started_tx, started_rx) = std::sync::mpsc::sync_channel::<Result<(), &'static str>>(1);
            let t = std::thread::Builder::new()
                .name("crepuscolo-wayland-capture".into())
                .spawn(move || {
                    wayland_portal_loop(
                        settings, frames, recycle, stop, pending, cancel, halt_w, pid_w, started_tx,
                    );
                })
                .map_err(|_| "Could not start Wayland screen capture thread")?;
            // Wait up to 60s for user interaction with the system ScreenCast portal dialog.
            match started_rx.recv_timeout(Duration::from_secs(60)) {
                Ok(Ok(())) => t,
                Ok(Err(err)) => {
                    halt.store(true, Ordering::Release);
                    let _ = t.join();
                    return Err(err);
                }
                Err(_) => {
                    halt.store(true, Ordering::Release);
                    return Err("Wayland screen share portal timed out or was cancelled");
                }
            }
        } else {
            // Verify X11 connection and source before starting the worker thread.
            let (conn, screen_num) =
                RustConnection::connect(None).map_err(|_| "Could not connect to X11 display")?;
            let _ = conn.xfixes_query_version(5, 0);
            let halt_w = halt.clone();
            std::thread::Builder::new()
                .name("crepuscolo-x11-capture".into())
                .spawn(move || {
                    x11_capture_loop(
                        conn, screen_num, settings, frames, recycle, stop, pending, cancel, halt_w,
                    );
                })
                .map_err(|_| "Could not start X11 screen capture thread")?
        };

        // Desktop audio loopback is best effort so video always continues even without PipeWire/Pulse.
        let audio = audio.and_then(|send| audio::Audio::start(send, ready, audio_epoch).ok());

        Ok(Self {
            halt,
            child_pid,
            thread: Some(thread),
            audio,
        })
    }
}

#[allow(clippy::too_many_arguments)]
fn x11_capture_loop(
    conn: RustConnection,
    screen_num: usize,
    settings: Settings,
    frames: SyncSender<RawFrame>,
    recycle: Receiver<Vec<u8>>,
    stop: Arc<AtomicBool>,
    pending: Arc<AtomicBool>,
    cancel: Arc<AtomicBool>,
    halt: Arc<AtomicBool>,
) {
    let interval = Duration::from_secs_f64(1.0 / f64::from(settings.fps.max(1)));
    let mut next_frame = Instant::now();
    let mut consecutive_errors = 0u32;
    let mut cached_mon: Option<CachedMonitor> = None;

    while !halt.load(Ordering::Acquire)
        && !cancel.load(Ordering::Acquire)
        && !stop.load(Ordering::Acquire)
    {
        let now = Instant::now();
        if now < next_frame {
            let wait = (next_frame - now).min(Duration::from_millis(16));
            std::thread::sleep(wait);
            continue;
        }
        next_frame = (next_frame + interval).max(now + interval / 2);

        if pending.swap(true, Ordering::AcqRel) {
            continue;
        }

        let buf = recycle.try_recv().unwrap_or_default();
        match capture_x11_once(
            &conn,
            screen_num,
            settings.source,
            settings.cursor,
            buf,
            Some(&mut cached_mon),
        ) {
            Ok(frame) => {
                consecutive_errors = 0;
                if frames.try_send(frame).is_err() {
                    pending.store(false, Ordering::Release);
                }
            }
            Err(err) => {
                pending.store(false, Ordering::Release);
                consecutive_errors += 1;
                if consecutive_errors >= 15 {
                    log::warn!("x11 capture stopping after repeated errors: {err}");
                    stop.store(true, Ordering::Release);
                    break;
                }
                std::thread::sleep(Duration::from_millis(40));
            }
        }
    }
}

#[allow(unsafe_code)]
fn dup_inheritable_fd(fd: std::os::fd::RawFd) -> Result<i32, &'static str> {
    // SAFETY: `fd` is a valid open descriptor owned by `OwnedFd`; `libc::dup` creates a new
    // descriptor without `FD_CLOEXEC`, which we close in the parent right after spawning.
    let duped = unsafe { libc::dup(fd) };
    if duped < 0 {
        return Err("Could not duplicate PipeWire portal file descriptor");
    }
    unsafe {
        let _ = libc::fcntl(duped, libc::F_SETFD, 0);
    }
    Ok(duped)
}

#[allow(unsafe_code)]
fn close_raw_fd(fd: i32) {
    // SAFETY: `fd` was returned by `dup_inheritable_fd` and is closed once.
    unsafe {
        let _ = libc::close(fd);
    }
}

#[allow(clippy::too_many_arguments)]
fn wayland_portal_loop(
    settings: Settings,
    frames: SyncSender<RawFrame>,
    recycle: Receiver<Vec<u8>>,
    stop: Arc<AtomicBool>,
    pending: Arc<AtomicBool>,
    cancel: Arc<AtomicBool>,
    halt: Arc<AtomicBool>,
    child_pid: Arc<std::sync::Mutex<Option<u32>>>,
    started_tx: SyncSender<Result<(), &'static str>>,
) {
    let Ok(rt) = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
    else {
        let _ = started_tx.send(Err("Could not initialize Wayland portal runtime"));
        stop.store(true, Ordering::Release);
        return;
    };

    let portal_res = rt.block_on(async {
        use ashpd::desktop::{
            PersistMode,
            screencast::{CursorMode, Screencast, SourceType},
        };
        let proxy = Screencast::new()
            .await
            .map_err(|_| "XDG Desktop Portal ScreenCast service is unavailable")?;
        let session = proxy
            .create_session()
            .await
            .map_err(|_| "Could not create Wayland screencast session")?;
        let cursor_mode = if settings.cursor {
            CursorMode::Embedded
        } else {
            CursorMode::Hidden
        };
        proxy
            .select_sources(
                &session,
                cursor_mode,
                SourceType::Monitor | SourceType::Window,
                false,
                None,
                PersistMode::DoNot,
            )
            .await
            .map_err(|_| "Could not configure Wayland screencast sources")?;
        let response = proxy
            .start(&session, None)
            .await
            .map_err(|_| "Wayland screen share request failed")?
            .response()
            .map_err(|_| "Wayland screen share was cancelled")?;
        let stream = response
            .streams()
            .first()
            .ok_or("No stream returned by Wayland portal")?;
        let node_id = stream.pipe_wire_node_id();
        let pw_fd = proxy
            .open_pipe_wire_remote(&session)
            .await
            .map_err(|_| "Could not open PipeWire remote from Wayland portal")?;
        Ok::<_, &'static str>((session, pw_fd, node_id))
    });

    let (_session, pw_fd, node_id) = match portal_res {
        Ok(v) => v,
        Err(e) => {
            let _ = started_tx.send(Err(e));
            stop.store(true, Ordering::Release);
            return;
        }
    };

    let dup_fd = match dup_inheritable_fd(pw_fd.as_raw_fd()) {
        Ok(fd) => fd,
        Err(e) => {
            let _ = started_tx.send(Err(e));
            stop.store(true, Ordering::Release);
            return;
        }
    };

    let width = settings.width;
    let height = settings.height;
    // Omit `videorate` and strict `framerate=N/1` caps so VRR and fractional-Hz
    // Wayland monitors (e.g. 59.94Hz, 143.98Hz) never stall GStreamer caps negotiation.
    // The upstream encoder thread paces output frames to `settings.fps`.
    let caps = format!("video/x-raw,format=BGRA,width={width},height={height}");

    let spawn_res = Command::new("gst-launch-1.0")
        .args([
            "-q",
            "pipewiresrc",
            &format!("fd={dup_fd}"),
            &format!("path={node_id}"),
            "do-timestamp=true",
            "!",
            "videoconvert",
            "!",
            "videoscale",
            "add-borders=true",
            "!",
            &caps,
            "!",
            "fdsink",
            "fd=1",
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn();

    // Parent no longer needs the dup'd FD once the child has inherited it.
    close_raw_fd(dup_fd);

    let mut child: Child = match spawn_res {
        Ok(c) => c,
        Err(_) => {
            let _ = started_tx.send(Err(
                "Wayland screen sharing requires gstreamer1.0-pipewire and gstreamer1.0-tools",
            ));
            stop.store(true, Ordering::Release);
            return;
        }
    };

    if let Ok(mut guard) = child_pid.lock() {
        *guard = Some(child.id());
    }
    let Some(mut stdout) = child.stdout.take() else {
        let _ = child.kill();
        let _ = child.wait();
        let _ = started_tx.send(Err("PipeWire pipeline produced no output stream"));
        stop.store(true, Ordering::Release);
        return;
    };

    let _ = started_tx.send(Ok(()));

    let row_bytes = width as usize * 4;
    let frame_bytes = row_bytes * height as usize;
    while !halt.load(Ordering::Acquire) && !cancel.load(Ordering::Acquire) {
        let mut buf = recycle.try_recv().unwrap_or_default();
        buf.resize(frame_bytes, 0);
        if read_exact_frame(&mut stdout, &mut buf, &halt, &cancel).is_err() {
            stop.store(true, Ordering::Release);
            break;
        }
        if pending.swap(true, Ordering::AcqRel) {
            continue;
        }
        for px in buf.chunks_exact_mut(4) {
            px[3] = 255;
        }
        if frames
            .try_send(RawFrame {
                width,
                height,
                stride: row_bytes,
                data: buf,
            })
            .is_err()
        {
            pending.store(false, Ordering::Release);
        }
    }

    let _ = child.kill();
    let _ = child.wait();
}

fn read_exact_frame(
    reader: &mut impl Read,
    mut buf: &mut [u8],
    halt: &AtomicBool,
    cancel: &AtomicBool,
) -> Result<(), ()> {
    while !buf.is_empty() {
        if halt.load(Ordering::Acquire) || cancel.load(Ordering::Acquire) {
            return Err(());
        }
        match reader.read(buf) {
            Ok(0) => return Err(()),
            Ok(n) => buf = &mut buf[n..],
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(_) => return Err(()),
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn source_names_end_on_utf8_boundaries() {
        let name = bounded_name(format!("{}é", "a".repeat(MAX_NAME_BYTES - 1)));
        assert_eq!(name.len(), MAX_NAME_BYTES - 1);
    }

    #[test]
    fn normalizes_x11_bgrx_to_opaque_bgra() {
        let raw = vec![10u8, 20, 30, 0, 40, 50, 60, 0];
        let mut out = Vec::new();
        normalize_x11_image(&raw, 2, 1, &mut out).unwrap();
        assert_eq!(out, vec![10, 20, 30, 255, 40, 50, 60, 255]);
    }

    #[test]
    fn live_x11_enumerates_and_captures_thumbnail_when_display_available() {
        if std::env::var_os("DISPLAY").is_none() || is_wayland_session() {
            return;
        }
        let list = sources().expect("should enumerate X11 sources");
        assert!(!list.is_empty(), "expected at least one X11 monitor");
        let first = &list[0];
        let (w, h) = source_size(first.id).expect("source size");
        assert!(w >= 64 && h >= 64);
        let thumb = thumbnail(first.id).expect("thumbnail frame from primary X11 display");
        assert!(thumb.width >= 64 && thumb.height >= 64);
        assert_eq!(thumb.data.len(), thumb.stride * thumb.height as usize);
        eprintln!(
            "Linux X11 live capture verified: {} sources, first='{}' ({}x{}), thumb={}x{}",
            list.len(),
            first.name,
            w,
            h,
            thumb.width,
            thumb.height
        );
    }
}
