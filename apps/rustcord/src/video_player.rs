//! Discord's inline video player, natively: video attachments and embeds that
//! carry a real video file (`embed.video.proxy_url`). Windows' Media
//! Foundation reads the video straight from its address (streaming it, with
//! range requests for seeking), so playback starts without waiting for a
//! download and the file is never held in RustCord's memory. The picture is
//! decoded at real speed on one thread, the sound on another as the audio
//! output asks for it; play / pause, seeking, mute and a window-filling
//! mode are driven from the chat.
//!
//! One video plays at a time, like Discord.

use crate::audio::AudioPlayer;
use eframe::egui::{self, ColorImage};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{sync_channel, Receiver, SyncSender, TryRecvError};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Largest frame kept (bigger videos are scaled down while decoding).
const MAX_W: usize = 1280;
const MAX_H: usize = 720;
/// Decoded sound waiting to be played: this many blocks at most (~0.5 s).
const AUDIO_QUEUE: usize = 24;

#[derive(Default)]
struct Shared {
    /// Newest frame not yet shown.
    frame: Option<ColorImage>,
    position: f64,
    duration: Option<f64>,
    loading: bool,
    finished: bool,
    /// A first frame has been shown (the sound may start).
    started: bool,
    error: Option<String>,
    /// The sound, once its format is known: (channels, rate, blocks).
    audio: Option<(u16, u32, Receiver<(u64, Vec<f32>)>)>,
}

#[derive(Default)]
struct Ctl {
    stop: AtomicBool,
    paused: AtomicBool,
    /// Position (seconds) the picture should jump to.
    seek: Mutex<Option<f64>>,
    /// Bumped on every seek: sound decoded for an older position is dropped.
    audio_gen: AtomicU64,
    /// Where the sound should resume: (seconds, generation). Set when the
    /// picture has caught up with a seek, so the two restart together.
    audio_seek: Mutex<Option<(f64, u64)>>,
    #[cfg(target_os = "linux")]
    linux_pids: Mutex<Vec<u32>>,
}

#[cfg(target_os = "linux")]
impl Ctl {
    fn register_pid(&self, pid: u32) {
        if let Ok(mut list) = self.linux_pids.lock() {
            list.push(pid);
        }
    }

    fn unregister_pid(&self, pid: u32) {
        if let Ok(mut list) = self.linux_pids.lock() {
            list.retain(|&p| p != pid);
        }
    }

    fn kill_linux_children(&self) {
        if let Ok(mut list) = self.linux_pids.lock() {
            for pid in list.drain(..) {
                unsafe {
                    let _ = libc::kill(pid as libc::pid_t, libc::SIGTERM);
                }
            }
        }
    }
}

pub struct VideoState {
    pub playing: bool,
    pub loading: bool,
    pub position: f64,
    pub duration: Option<f64>,
    pub error: Option<String>,
}

pub struct VideoPlayer {
    pub url: String,
    shared: Arc<Mutex<Shared>>,
    ctl: Arc<Ctl>,
    pub texture: Option<egui::TextureHandle>,
    sink: Option<rodio::Player>,
    audio_started: bool,
    pub muted: bool,
    /// Fill the window (Discord's full-screen button).
    pub fullscreen: bool,
}

impl Drop for VideoPlayer {
    fn drop(&mut self) {
        self.ctl.stop.store(true, Ordering::Relaxed);
        #[cfg(target_os = "linux")]
        self.ctl.kill_linux_children();
        if let Some(s) = self.sink.take() {
            s.stop();
        }
    }
}

fn fit(w: usize, h: usize, rgba: Vec<u8>) -> ColorImage {
    let scale = (MAX_W as f32 / w as f32).min(MAX_H as f32 / h as f32);
    if scale >= 1.0 {
        return ColorImage::from_rgba_unmultiplied([w, h], &rgba);
    }
    let (nw, nh) = (((w as f32 * scale) as u32).max(1), ((h as f32 * scale) as u32).max(1));
    match image::RgbaImage::from_raw(w as u32, h as u32, rgba) {
        Some(img) => {
            let small = image::imageops::resize(&img, nw, nh, image::imageops::FilterType::Triangle);
            ColorImage::from_rgba_unmultiplied([nw as usize, nh as usize], small.as_raw())
        }
        None => ColorImage::new([1, 1], egui::Color32::BLACK),
    }
}

/// The video's sound as an audio source: blocks arrive from the decoding
/// thread; silence while none is ready (never blocking the audio output),
/// and blocks decoded before the latest seek are skipped.
struct StreamSource {
    rx: Receiver<(u64, Vec<f32>)>,
    ctl: Arc<Ctl>,
    current: std::vec::IntoIter<f32>,
    channels: rodio::ChannelCount,
    rate: rodio::SampleRate,
}

impl Iterator for StreamSource {
    type Item = f32;

    fn next(&mut self) -> Option<f32> {
        loop {
            if let Some(s) = self.current.next() {
                return Some(s);
            }
            match self.rx.try_recv() {
                Ok((gen, block)) => {
                    if gen == self.ctl.audio_gen.load(Ordering::Relaxed) {
                        self.current = block.into_iter();
                    }
                }
                // Nothing decoded yet: a moment of silence, in whole frames
                // so the channels stay in step.
                Err(TryRecvError::Empty) => self.current = vec![0.0; self.channels.get() as usize * 256].into_iter(),
                Err(TryRecvError::Disconnected) => return None,
            }
        }
    }
}

impl rodio::Source for StreamSource {
    fn current_span_len(&self) -> Option<usize> {
        None
    }

    fn channels(&self) -> rodio::ChannelCount {
        self.channels
    }

    fn sample_rate(&self) -> rodio::SampleRate {
        self.rate
    }

    fn total_duration(&self) -> Option<Duration> {
        None
    }
}

impl VideoPlayer {
    /// Start playing `url`.
    pub fn start(ctx: &egui::Context, url: String, muted: bool) -> Self {
        let shared = Arc::new(Mutex::new(Shared { loading: true, ..Default::default() }));
        let ctl = Arc::new(Ctl::default());
        let (sh, c, ctx2, u) = (shared.clone(), ctl.clone(), ctx.clone(), url.clone());
        let _ = std::thread::Builder::new().name("rustcord-video".into()).spawn(move || {
            if let Err(e) = run(&u, &sh, &c, &ctx2) {
                if let Ok(mut s) = sh.lock() {
                    s.error = Some(e);
                    s.loading = false;
                }
                ctx2.request_repaint();
            }
        });
        Self { url, shared, ctl, texture: None, sink: None, audio_started: false, muted, fullscreen: false }
    }

    pub fn state(&self) -> VideoState {
        let s = self.shared.lock().unwrap_or_else(|e| e.into_inner());
        VideoState {
            playing: !self.ctl.paused.load(Ordering::Relaxed) && !s.finished && s.error.is_none(),
            loading: s.loading,
            position: s.position,
            duration: s.duration,
            error: s.error.clone(),
        }
    }

    /// Once a frame: show the newest picture and keep the sound in step.
    pub fn pump(&mut self, ctx: &egui::Context, audio: &mut AudioPlayer) {
        let (frame, sound, started, finished) = {
            let mut s = self.shared.lock().unwrap_or_else(|e| e.into_inner());
            (s.frame.take(), s.audio.take(), s.started, s.finished)
        };
        if let Some(img) = frame {
            match &mut self.texture {
                Some(t) => t.set(img, egui::TextureOptions::LINEAR),
                None => self.texture = Some(ctx.load_texture("rustcord-video", img, egui::TextureOptions::LINEAR)),
            }
        }
        if let Some((channels, rate, rx)) = sound {
            if let (Some(channels), Some(rate)) = (std::num::NonZero::new(channels), std::num::NonZero::new(rate)) {
                let source = StreamSource { rx, ctl: self.ctl.clone(), current: Vec::new().into_iter(), channels, rate };
                match audio.open_source_sink(source) {
                    Ok(sink) => {
                        sink.set_volume(if self.muted { 0.0 } else { 1.0 });
                        self.sink = Some(sink);
                        self.audio_started = false;
                    }
                    // No output device: picture only.
                    Err(e) => log::debug!("video: no audio for {}: {e}", crate::net_images::log_url(&self.url)),
                }
            }
        }
        if let Some(sink) = &self.sink {
            let paused = self.ctl.paused.load(Ordering::Relaxed);
            if started && !self.audio_started && !paused {
                self.audio_started = true;
                sink.play();
            }
            if finished && !sink.is_paused() {
                sink.pause();
            }
        }
    }

    /// Play / pause (a finished video starts over).
    pub fn toggle(&mut self) {
        let finished = self.shared.lock().map(|s| s.finished).unwrap_or(false);
        if finished {
            self.seek_to(0.0);
            self.ctl.paused.store(false, Ordering::Relaxed);
            if let Some(s) = &self.sink {
                s.play();
            }
            return;
        }
        let paused = !self.ctl.paused.load(Ordering::Relaxed);
        self.ctl.paused.store(paused, Ordering::Relaxed);
        if let Some(s) = self.sink.as_ref().filter(|_| self.audio_started) {
            if paused {
                s.pause();
            } else {
                s.play();
            }
        }
    }

    /// Jump to `fraction` (0–1) of the video.
    pub fn seek(&mut self, fraction: f32) {
        let Some(d) = self.shared.lock().ok().and_then(|s| s.duration) else { return };
        self.seek_to(d * fraction.clamp(0.0, 1.0) as f64);
    }

    fn seek_to(&mut self, secs: f64) {
        // The sound falls silent now and resumes when the picture gets there.
        self.ctl.audio_gen.fetch_add(1, Ordering::Relaxed);
        if let Ok(mut s) = self.ctl.seek.lock() {
            *s = Some(secs);
        }
        if let Ok(mut s) = self.shared.lock() {
            s.position = secs;
        }
    }

    pub fn toggle_mute(&mut self) {
        self.muted = !self.muted;
        if let Some(s) = &self.sink {
            s.set_volume(if self.muted { 0.0 } else { 1.0 });
        }
    }
}

/// Where downloaded copies go when a video can't be streamed.
fn temp_dir() -> Option<std::path::PathBuf> {
    Some(directories::ProjectDirs::from("dev", "Crepuscolo", "Crepuscolo")?.cache_dir().join("video-tmp"))
}

/// Remove leftover downloaded copies (at start, and before a new one).
pub fn clear_temp() {
    if let Some(dir) = temp_dir() {
        crate::cache::remove_tree(&dir);
    }
}

/// A downloaded copy stops here (Discord's biggest uploads are 500 MB).
const MAX_VIDEO_DOWNLOAD: u64 = 1024 * 1024 * 1024;

/// The temporary copy's extension: the link's, when it is a video format
/// Windows plays (it picks the reader by it), else mp4. Never anything else.
fn video_extension(url: &str) -> &'static str {
    let ext = url.split(['?', '#']).next().and_then(|p| p.rsplit('.').next()).unwrap_or_default().to_ascii_lowercase();
    ["mp4", "m4v", "mov", "webm", "mkv", "avi"].into_iter().find(|e| *e == ext).unwrap_or("mp4")
}

/// Download `url` to a temporary file, in pieces (never whole in memory).
fn download_to_file(url: &str, stop: &AtomicBool) -> Result<String, String> {
    use std::io::Write;
    let dir = temp_dir().ok_or("no cache folder")?;
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let path = dir.join(format!("{:016x}.{}", rand::random::<u64>(), video_extension(url)));
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().map_err(|e| e.to_string())?;
    // (Errors without the address: attachment links are signed.)
    rt.block_on(async {
        let mut r = reqwest::get(url).await.and_then(|r| r.error_for_status()).map_err(|e| e.without_url().to_string())?;
        let mut file = std::fs::File::create(&path).map_err(|e| e.to_string())?;
        let mut written = 0u64;
        while let Some(piece) = r.chunk().await.map_err(|e| e.without_url().to_string())? {
            if stop.load(Ordering::Relaxed) {
                return Err("stopped".to_string());
            }
            written += piece.len() as u64;
            if written > MAX_VIDEO_DOWNLOAD {
                return Err("the video is too big to download".to_string());
            }
            file.write_all(&piece).map_err(|e| e.to_string())?;
        }
        Ok(())
    })?;
    Ok(path.to_string_lossy().into_owned())
}

fn run(url: &str, shared: &Arc<Mutex<Shared>>, ctl: &Arc<Ctl>, ctx: &egui::Context) -> Result<(), String> {
    // Stream it; if Windows can't open the address itself, fall back to a
    // downloaded copy on disk.
    let mut source = url.to_string();
    let mut audio_running = false;
    loop {
        if !audio_running {
            audio_running = true;
            spawn_audio(source.clone(), shared.clone(), ctl.clone());
        }
        match play_once(&source, shared, ctl, ctx) {
            Ok(()) => {}
            Err(e) => {
                let never_started = shared.lock().map(|s| !s.started).unwrap_or(false);
                if never_started && source == url && !ctl.stop.load(Ordering::Relaxed) {
                    log::info!("video: couldn't stream ({e}); downloading it instead");
                    clear_temp();
                    source = download_to_file(url, &ctl.stop).map_err(|e| format!("Couldn't load the video: {e}"))?;
                    audio_running = false;
                    continue;
                }
                return Err(format!("Couldn't play the video: {e}"));
            }
        }
        if ctl.stop.load(Ordering::Relaxed) {
            return Ok(());
        }
        // The end: wait for a replay (a seek).
        if let Ok(mut s) = shared.lock() {
            s.finished = true;
            s.loading = false;
        }
        ctx.request_repaint();
        loop {
            if ctl.stop.load(Ordering::Relaxed) {
                return Ok(());
            }
            if ctl.seek.lock().map(|s| s.is_some()).unwrap_or(false) {
                break;
            }
            std::thread::sleep(Duration::from_millis(30));
        }
        if let Ok(mut s) = shared.lock() {
            s.finished = false;
        }
    }
}

/// The sound thread: decodes blocks into a small queue the audio output
/// drains; a full queue (paused, or simply ahead) makes it wait.
#[cfg(windows)]
fn spawn_audio(source: String, shared: Arc<Mutex<Shared>>, ctl: Arc<Ctl>) {
    let _ = std::thread::Builder::new().name("rustcord-video-audio".into()).spawn(move || {
        let (tx, rx) = sync_channel::<(u64, Vec<f32>)>(AUDIO_QUEUE);
        let mut rx = Some(rx);
        let gen = std::cell::Cell::new(ctl.audio_gen.load(Ordering::Relaxed));
        let stopped = || ctl.stop.load(Ordering::Relaxed);
        let mut seek = || {
            let (secs, g) = ctl.audio_seek.lock().ok()?.take()?;
            gen.set(g);
            Some((secs * 10_000_000.0) as i64)
        };
        let mut on_format = |channels: u16, rate: u32| {
            if let (Some(rx), Ok(mut s)) = (rx.take(), shared.lock()) {
                s.audio = Some((channels, rate, rx));
            }
        };
        let send = |tx: &SyncSender<(u64, Vec<f32>)>, mut block: (u64, Vec<f32>)| -> bool {
            // Wait for room without blocking for good (stop / seek stay prompt).
            loop {
                if stopped() {
                    return false;
                }
                match tx.try_send(block) {
                    Ok(()) => return true,
                    Err(std::sync::mpsc::TrySendError::Full(b)) => {
                        // A seek is waiting: this block is stale anyway.
                        if ctl.audio_seek.lock().map(|s| s.is_some()).unwrap_or(false) {
                            return true;
                        }
                        block = b;
                        std::thread::sleep(Duration::from_millis(10));
                    }
                    Err(std::sync::mpsc::TrySendError::Disconnected(_)) => return false,
                }
            }
        };
        let mut on_chunk = |pcm: Vec<f32>| {
            if stopped() {
                return false;
            }
            if pcm.is_empty() {
                return true;
            }
            send(&tx, (gen.get(), pcm))
        };
        if let Err(e) = crate::video::mp4_audio_stream(crate::video::MediaSrc::Url(&source), &mut seek, &mut on_format, &mut on_chunk) {
            log::debug!("video: no sound ({e})");
        }
    });
}

#[cfg(target_os = "linux")]
mod linux_gst {
    use super::*;
    use std::io::Read;
    use std::process::{Child, Command, Stdio};

    pub(super) struct ProbeInfo {
        pub width: usize,
        pub height: usize,
        pub fps: u32,
        pub duration: Option<f64>,
    }

    pub(super) fn to_gst_uri(source: &str) -> String {
        if source.starts_with("http://") || source.starts_with("https://") || source.starts_with("file://") {
            return source.to_string();
        }
        let encoded = source.replace('%', "%25").replace(' ', "%20").replace('#', "%23");
        format!("file://{encoded}")
    }

    pub(super) fn parse_gst_discoverer(text: &str) -> ProbeInfo {
        let mut width = 0usize;
        let mut height = 0usize;
        let mut fps = 24u32;
        let mut duration: Option<f64> = None;

        for line in text.lines() {
            let t = line.trim();
            if let Some(rest) = t.strip_prefix("Duration:") {
                let parts: Vec<&str> = rest.trim().split(':').collect();
                if parts.len() == 3 {
                    if let (Ok(h), Ok(m), Ok(s)) = (
                        parts[0].parse::<f64>(),
                        parts[1].parse::<f64>(),
                        parts[2].parse::<f64>(),
                    ) {
                        let total = h * 3600.0 + m * 60.0 + s;
                        if total.is_finite() && total > 0.0 && total < 86_400.0 {
                            duration = Some(total);
                        }
                    }
                }
            } else if width == 0 {
                if let Some(rest) = t.strip_prefix("Width:") {
                    if let Ok(v) = rest.trim().parse::<usize>() {
                        if v >= 2 && v <= 16_384 {
                            width = v;
                        }
                    }
                }
            } else if height == 0 {
                if let Some(rest) = t.strip_prefix("Height:") {
                    if let Ok(v) = rest.trim().parse::<usize>() {
                        if v >= 2 && v <= 16_384 {
                            height = v;
                        }
                    }
                }
            }
            if let Some(rest) = t.strip_prefix("Frame rate:") {
                if let Some((num, den)) = rest.trim().split_once('/') {
                    if let (Ok(n), Ok(d)) = (num.trim().parse::<f64>(), den.trim().parse::<f64>()) {
                        if d > 0.0 && n > 0.0 {
                            fps = (n / d).round().clamp(12.0, 30.0) as u32;
                        }
                    }
                }
            }
        }

        if width == 0 || height == 0 {
            width = 854;
            height = 480;
        }
        let scale = (MAX_W as f64 / width as f64).min(MAX_H as f64 / height as f64).min(1.0);
        let out_w = (((width as f64 * scale).round() as usize) & !1).max(2);
        let out_h = (((height as f64 * scale).round() as usize) & !1).max(2);
        ProbeInfo { width: out_w, height: out_h, fps, duration }
    }

    fn probe_video(uri: &str) -> ProbeInfo {
        let out = Command::new("gst-discoverer-1.0")
            .env("LC_ALL", "C")
            .args(["-v", uri])
            .stdin(Stdio::null())
            .stderr(Stdio::null())
            .output();
        match out {
            Ok(o) if o.status.success() => parse_gst_discoverer(&String::from_utf8_lossy(&o.stdout)),
            _ => ProbeInfo { width: 854, height: 480, fps: 24, duration: None },
        }
    }

    fn reap(child: &mut Child, ctl: &Ctl) {
        let pid = child.id();
        let _ = child.kill();
        let _ = child.wait();
        ctl.unregister_pid(pid);
    }

    fn read_exact_or_stop(reader: &mut impl Read, mut buf: &mut [u8], stop: &AtomicBool) -> bool {
        while !buf.is_empty() {
            if stop.load(Ordering::Relaxed) {
                return false;
            }
            match reader.read(buf) {
                Ok(0) => return false,
                Ok(n) => buf = &mut buf[n..],
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
                Err(_) => return false,
            }
        }
        true
    }

    pub(super) fn spawn_audio(source: String, shared: Arc<Mutex<Shared>>, ctl: Arc<Ctl>) {
        let _ = std::thread::Builder::new().name("rustcord-video-audio".into()).spawn(move || {
            let uri = to_gst_uri(&source);
            let (tx, rx) = sync_channel::<(u64, Vec<f32>)>(AUDIO_QUEUE);
            let mut rx = Some(rx);
            let mut gen = ctl.audio_gen.load(Ordering::Relaxed);
            let mut skip_secs = 0.0_f64;

            const CHUNK_SAMPLES: usize = 960 * 2; // 20 ms at 48 kHz stereo
            const CHUNK_BYTES: usize = CHUNK_SAMPLES * 4;

            let send_block = |tx: &SyncSender<(u64, Vec<f32>)>, mut block: (u64, Vec<f32>)| -> bool {
                loop {
                    if ctl.stop.load(Ordering::Relaxed) {
                        return false;
                    }
                    match tx.try_send(block) {
                        Ok(()) => return true,
                        Err(std::sync::mpsc::TrySendError::Full(b)) => {
                            if ctl.audio_seek.lock().map(|s| s.is_some()).unwrap_or(false) {
                                return true;
                            }
                            block = b;
                            std::thread::sleep(Duration::from_millis(10));
                        }
                        Err(std::sync::mpsc::TrySendError::Disconnected(_)) => return false,
                    }
                }
            };

            loop {
                if ctl.stop.load(Ordering::Relaxed) {
                    return;
                }
                let Ok(mut child) = Command::new("gst-launch-1.0")
                    .args([
                        "-q",
                        "uridecodebin",
                        &format!("uri={uri}"),
                        "!",
                        "audioconvert",
                        "!",
                        "audioresample",
                        "!",
                        "audio/x-raw,format=F32LE,channels=2,rate=48000",
                        "!",
                        "fdsink",
                        "fd=1",
                    ])
                    .stdin(Stdio::null())
                    .stdout(Stdio::piped())
                    .stderr(Stdio::null())
                    .spawn()
                else {
                    return;
                };
                ctl.register_pid(child.id());
                let Some(mut stdout) = child.stdout.take() else {
                    reap(&mut child, &ctl);
                    return;
                };

                let mut raw = vec![0u8; CHUNK_BYTES];
                let mut skip_chunks = (skip_secs * 50.0).round() as usize;
                let mut sought = false;

                while !ctl.stop.load(Ordering::Relaxed) {
                    if let Some((secs, g)) = ctl.audio_seek.lock().ok().and_then(|mut s| s.take()) {
                        skip_secs = secs;
                        gen = g;
                        sought = true;
                        break;
                    }
                    if !read_exact_or_stop(&mut stdout, &mut raw, &ctl.stop) {
                        break;
                    }
                    if skip_chunks > 0 {
                        skip_chunks -= 1;
                        continue;
                    }
                    if let Some(rx_inner) = rx.take() {
                        if let Ok(mut s) = shared.lock() {
                            s.audio = Some((2, 48_000, rx_inner));
                        }
                    }
                    let mut pcm = Vec::with_capacity(CHUNK_SAMPLES);
                    for bytes in raw.chunks_exact(4) {
                        let v = f32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]);
                        pcm.push(if v.is_finite() { v.clamp(-1.0, 1.0) } else { 0.0 });
                    }
                    if !send_block(&tx, (gen, pcm)) {
                        reap(&mut child, &ctl);
                        return;
                    }
                }
                reap(&mut child, &ctl);
                if sought {
                    continue;
                }
                // Wait for either stop or a seek/replay request.
                loop {
                    if ctl.stop.load(Ordering::Relaxed) {
                        return;
                    }
                    if let Some((secs, g)) = ctl.audio_seek.lock().ok().and_then(|mut s| s.take()) {
                        skip_secs = secs;
                        gen = g;
                        break;
                    }
                    std::thread::sleep(Duration::from_millis(30));
                }
            }
        });
    }

    pub(super) fn play_once(source: &str, shared: &Arc<Mutex<Shared>>, ctl: &Arc<Ctl>, ctx: &egui::Context) -> Result<(), String> {
        let uri = to_gst_uri(source);
        let info = probe_video(&uri);
        if let Some(dur) = info.duration {
            if let Ok(mut s) = shared.lock() {
                s.duration = Some(dur);
            }
        }
        let frame_bytes = info.width * info.height * 4;
        let caps = format!(
            "video/x-raw,format=RGBA,width={},height={},framerate={}/1",
            info.width, info.height, info.fps
        );

        let mut skip_secs = ctl.seek.lock().ok().and_then(|mut s| s.take()).unwrap_or(0.0);
        if skip_secs > 0.0 || shared.lock().map(|s| s.started).unwrap_or(false) {
            if let Ok(mut a) = ctl.audio_seek.lock() {
                *a = Some((skip_secs, ctl.audio_gen.load(Ordering::Relaxed)));
            }
        }

        loop {
            if ctl.stop.load(Ordering::Relaxed) {
                return Ok(());
            }
            let mut child = Command::new("gst-launch-1.0")
                .args([
                    "-q",
                    "uridecodebin",
                    &format!("uri={uri}"),
                    "!",
                    "videoconvert",
                    "!",
                    "videoscale",
                    "!",
                    "videorate",
                    "!",
                    &caps,
                    "!",
                    "fdsink",
                    "fd=1",
                ])
                .stdin(Stdio::null())
                .stdout(Stdio::piped())
                .stderr(Stdio::null())
                .spawn()
                .map_err(|_| "Install gstreamer1.0-tools and gstreamer1.0-plugins-good to play videos inline.".to_string())?;
            ctl.register_pid(child.id());
            let Some(mut stdout) = child.stdout.take() else {
                reap(&mut child, ctl);
                return Err("GStreamer video pipeline produced no output.".into());
            };

            let mut frame_idx = 0u64;
            let mut shown_any = false;
            let mut clock: Option<(Instant, f64)> = None;
            let mut sought_to: Option<f64> = None;

            loop {
                if ctl.stop.load(Ordering::Relaxed) {
                    reap(&mut child, ctl);
                    return Ok(());
                }
                if let Some(target) = ctl.seek.lock().ok().and_then(|mut s| s.take()) {
                    sought_to = Some(target);
                    break;
                }
                let mut raw = vec![0u8; frame_bytes];
                if !read_exact_or_stop(&mut stdout, &mut raw, &ctl.stop) {
                    break;
                }
                let secs = frame_idx as f64 / f64::from(info.fps);
                frame_idx += 1;
                if secs + 0.02 < skip_secs {
                    continue;
                }
                let (t0, s0) = match clock {
                    Some(c) => c,
                    None => {
                        let c = (Instant::now(), secs);
                        clock = Some(c);
                        c
                    }
                };
                let due = Duration::from_secs_f64((secs - s0).max(0.0));
                while t0.elapsed() < due {
                    if ctl.stop.load(Ordering::Relaxed) {
                        reap(&mut child, ctl);
                        return Ok(());
                    }
                    if ctl.seek.lock().map(|s| s.is_some()).unwrap_or(false) {
                        break;
                    }
                    std::thread::sleep((due - t0.elapsed().min(due)).min(Duration::from_millis(15)));
                }
                let img = fit(info.width, info.height, raw);
                if let Ok(mut s) = shared.lock() {
                    s.loading = false;
                    s.started = true;
                    s.frame = Some(img);
                    s.position = secs;
                }
                shown_any = true;
                ctx.request_repaint();

                if ctl.paused.load(Ordering::Relaxed) {
                    while ctl.paused.load(Ordering::Relaxed)
                        && !ctl.stop.load(Ordering::Relaxed)
                        && !ctl.seek.lock().map(|s| s.is_some()).unwrap_or(false)
                    {
                        std::thread::sleep(Duration::from_millis(20));
                    }
                    clock = None;
                }
            }

            reap(&mut child, ctl);

            if let Some(target) = sought_to {
                skip_secs = target;
                if let Ok(mut a) = ctl.audio_seek.lock() {
                    *a = Some((skip_secs, ctl.audio_gen.load(Ordering::Relaxed)));
                }
                continue;
            }
            if !shown_any && !ctl.stop.load(Ordering::Relaxed) {
                return Err("GStreamer could not decode this video stream.".into());
            }
            return Ok(());
        }
    }
}

#[cfg(target_os = "linux")]
fn spawn_audio(source: String, shared: Arc<Mutex<Shared>>, ctl: Arc<Ctl>) {
    linux_gst::spawn_audio(source, shared, ctl);
}

#[cfg(not(any(windows, target_os = "linux")))]
fn spawn_audio(_: String, _: Arc<Mutex<Shared>>, _: Arc<Ctl>) {}

/// Decode from the start (or the pending seek) to the end, at real speed.
#[cfg(windows)]
fn play_once(source: &str, shared: &Arc<Mutex<Shared>>, ctl: &Arc<Ctl>, ctx: &egui::Context) -> Result<(), String> {
    use std::cell::Cell;
    // (wall clock, video time) that frames are paced against.
    let clock: Cell<Option<(Instant, f64)>> = Cell::new(None);
    // After a seek: frames before this are decoded but not shown, and the
    // sound restarts at the first one that is.
    let skip_until = Cell::new(0.0f64);
    let sync_audio = Cell::new(false);
    let stopped = || ctl.stop.load(Ordering::Relaxed);
    let seek_pending = || ctl.seek.lock().map(|s| s.is_some()).unwrap_or(false);
    let mut seek = || {
        let s = ctl.seek.lock().ok()?.take()?;
        clock.set(None);
        skip_until.set(s);
        sync_audio.set(true);
        Some((s * 10_000_000.0) as i64)
    };
    let mut on_duration = |d: i64| {
        if let Ok(mut s) = shared.lock() {
            s.duration = Some(d as f64 / 10_000_000.0);
        }
    };
    let mut on_frame = |ts: i64, img: ColorImage| {
        if stopped() {
            return false;
        }
        let secs = ts as f64 / 10_000_000.0;
        if secs + 0.02 < skip_until.get() {
            return true;
        }
        if sync_audio.replace(false) {
            if let Ok(mut a) = ctl.audio_seek.lock() {
                *a = Some((secs, ctl.audio_gen.load(Ordering::Relaxed)));
            }
        }
        let (t0, s0) = match clock.get() {
            Some(c) => c,
            None => {
                let c = (Instant::now(), secs);
                clock.set(Some(c));
                c
            }
        };
        // Wait for this frame's time (in short naps, so stop / seek are prompt).
        let due = Duration::from_secs_f64((secs - s0).max(0.0));
        while t0.elapsed() < due {
            if stopped() {
                return false;
            }
            if seek_pending() {
                return true;
            }
            std::thread::sleep((due - t0.elapsed().min(due)).min(Duration::from_millis(15)));
        }
        if let Ok(mut s) = shared.lock() {
            s.loading = false;
            s.started = true;
            s.frame = Some(img);
            s.position = secs;
        }
        ctx.request_repaint();
        // Paused: hold this frame.
        if ctl.paused.load(Ordering::Relaxed) {
            while ctl.paused.load(Ordering::Relaxed) && !stopped() && !seek_pending() {
                std::thread::sleep(Duration::from_millis(20));
            }
            clock.set(None);
        }
        !stopped()
    };
    crate::video::mp4_frames_ctl(crate::video::MediaSrc::Url(source), &fit, &mut seek, &mut on_duration, &mut on_frame)
}

#[cfg(target_os = "linux")]
fn play_once(source: &str, shared: &Arc<Mutex<Shared>>, ctl: &Arc<Ctl>, ctx: &egui::Context) -> Result<(), String> {
    linux_gst::play_once(source, shared, ctl, ctx)
}

#[cfg(not(any(windows, target_os = "linux")))]
fn play_once(_: &str, _: &Arc<Mutex<Shared>>, _: &Arc<Ctl>, _: &egui::Context) -> Result<(), String> {
    Err("Inline video playback is supported on Windows and Linux.".into())
}

/// Is this attachment a video Discord would play inline?
pub fn is_video(filename: &str, content_type: Option<&str>) -> bool {
    if content_type.is_some_and(|c| c.starts_with("video/")) {
        return true;
    }
    let f = filename.to_ascii_lowercase();
    [".mp4", ".mov", ".webm", ".m4v"].iter().any(|e| f.ends_with(e))
}

/// "1:05" / "1:02:03".
pub fn fmt_time(secs: f64) -> String {
    let s = secs.max(0.0) as u64;
    if s >= 3600 {
        format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
    } else {
        format!("{}:{:02}", s / 60, s % 60)
    }
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::linux_gst::{parse_gst_discoverer, to_gst_uri};

    #[test]
    fn parses_gst_discoverer_dimensions_fps_and_duration() {
        let sample = "\
  Duration: 0:01:25.500000000
      Width: 1920
      Height: 1080
      Frame rate: 60/1
";
        let info = parse_gst_discoverer(sample);
        assert_eq!(info.width, 1280);
        assert_eq!(info.height, 720);
        assert_eq!(info.fps, 30);
        assert!((info.duration.unwrap() - 85.5).abs() < 0.01);
    }

    #[test]
    fn builds_file_and_https_uris() {
        assert_eq!(to_gst_uri("https://cdn.discordapp.com/a.mp4"), "https://cdn.discordapp.com/a.mp4");
        assert_eq!(to_gst_uri("/tmp/my video #1.mp4"), "file:///tmp/my%20video%20%231.mp4");
    }
}
