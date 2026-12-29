//! Linux/Debian system-audio loopback for Go Live screen sharing.
//!
//! Captures desktop output (48 kHz stereo f32le) using whichever tool is installed:
//!   1. PipeWire (`pw-cat -r -P stream.capture.sink=true`, standard on Debian 12+/Ubuntu 22.10+/Zorin 17+)
//!   2. PulseAudio (`parec -d @DEFAULT_MONITOR@`, standard on Debian 11 / PulseAudio setups)
//!   3. GStreamer (`gst-launch-1.0 pulsesrc device=@DEFAULT_MONITOR@`)
//!
//! System audio is best-effort: if no loopback daemon is running, the video stream still works.

use crate::screen::{AudioChunk, MAX_AUDIO_SAMPLES};
use std::io::Read;
use std::process::{Child, Command, Stdio};
use std::sync::{
    Arc,
    atomic::{AtomicBool, AtomicU64, Ordering},
};
use tokio::sync::mpsc::Sender;

/// 20 ms of 48 kHz stereo audio = 960 frames * 2 channels = 1920 f32 samples (7680 bytes).
const CHUNK_SAMPLES: usize = 960 * 2;
const CHUNK_BYTES: usize = CHUNK_SAMPLES * 4;

pub(super) struct Audio {
    stop: Arc<AtomicBool>,
    child_pid: Arc<std::sync::Mutex<Option<u32>>>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl Audio {
    pub(super) fn start(
        send: Sender<AudioChunk>,
        ready: Arc<AtomicBool>,
        audio_epoch: Arc<AtomicU64>,
    ) -> Result<Self, &'static str> {
        let mut child = spawn_loopback()?;
        let stdout = child
            .stdout
            .take()
            .ok_or("System audio capture produced no stdout")?;
        let pid = child.id();
        let stop = Arc::new(AtomicBool::new(false));
        let stop_flag = stop.clone();
        let child_pid = Arc::new(std::sync::Mutex::new(Some(pid)));

        let thread = std::thread::Builder::new()
            .name("crepuscolo-stream-audio".into())
            .spawn(move || {
                read_loop(stdout, child, &send, &stop_flag, &ready, &audio_epoch);
            })
            .map_err(|_| "Could not start Linux system audio capture thread")?;

        Ok(Self {
            stop,
            child_pid,
            thread: Some(thread),
        })
    }
}

impl Drop for Audio {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Ok(mut guard) = self.child_pid.lock() {
            if let Some(pid) = guard.take() {
                kill_pid(pid);
            }
        }
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

#[allow(unsafe_code)]
fn kill_pid(pid: u32) {
    // SAFETY: `pid` is a child process spawned by this struct and not yet reaped.
    unsafe {
        let _ = libc::kill(pid as libc::pid_t, libc::SIGTERM);
    }
}

fn try_spawn_and_verify(cmd: &mut Command, label: &str) -> Option<Child> {
    let mut child = cmd
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    // Give the backend 80ms to connect to PipeWire/PulseAudio: if the binary is installed
    // but its daemon is not running (e.g. `pw-cat` on a PulseAudio-only Debian system),
    // it exits immediately so we can cleanly fall through to the next candidate.
    std::thread::sleep(std::time::Duration::from_millis(80));
    match child.try_wait() {
        Ok(None) => {
            log::info!("screen audio: capturing desktop monitor via {label}");
            Some(child)
        }
        Ok(Some(status)) => {
            log::debug!("screen audio: {label} exited immediately ({status}); trying next backend");
            None
        }
        Err(_) => {
            let _ = child.kill();
            let _ = child.wait();
            None
        }
    }
}

fn spawn_loopback() -> Result<Child, &'static str> {
    // 1. PipeWire native monitor capture (Debian 12/13, Ubuntu 24.04, Zorin OS 18).
    if let Some(child) = try_spawn_and_verify(
        Command::new("pw-cat").args([
            "-r",
            "--rate",
            "48000",
            "--channels",
            "2",
            "--format",
            "f32",
            "--latency",
            "20ms",
            "-P",
            "stream.capture.sink=true",
            "-",
        ]),
        "pw-cat (PipeWire)",
    ) {
        return Ok(child);
    }

    // 2. PulseAudio / pipewire-pulse monitor capture.
    if let Some(child) = try_spawn_and_verify(
        Command::new("parec").args([
            "--raw",
            "--format=float32le",
            "--rate=48000",
            "--channels=2",
            "--latency-msec=20",
            "-d",
            "@DEFAULT_MONITOR@",
        ]),
        "parec (PulseAudio)",
    ) {
        return Ok(child);
    }

    // 3. GStreamer fallback via pulsesrc default sink monitor.
    if let Some(child) = try_spawn_and_verify(
        Command::new("gst-launch-1.0").args([
            "-q",
            "pulsesrc",
            "device=@DEFAULT_MONITOR@",
            "!",
            "audio/x-raw,format=F32LE,rate=48000,channels=2",
            "!",
            "fdsink",
            "fd=1",
        ]),
        "gst-launch-1.0 pulsesrc",
    ) {
        return Ok(child);
    }

    Err("No Linux desktop audio capture backend available (install pipewire-audio-client-libraries or pulseaudio-utils)")
}

fn read_loop(
    mut stdout: std::process::ChildStdout,
    mut child: Child,
    send: &Sender<AudioChunk>,
    stop: &AtomicBool,
    ready: &AtomicBool,
    audio_epoch: &AtomicU64,
) {
    let mut raw = vec![0u8; CHUNK_BYTES];
    let mut filled = 0usize;

    while !stop.load(Ordering::Acquire) && !send.is_closed() {
        match stdout.read(&mut raw[filled..]) {
            Ok(0) => break,
            Ok(n) => {
                filled += n;
                if filled < CHUNK_BYTES {
                    continue;
                }
                filled = 0;
                if !ready.load(Ordering::Acquire) {
                    continue;
                }
                let mut samples = Vec::with_capacity(CHUNK_SAMPLES.min(MAX_AUDIO_SAMPLES));
                for bytes in raw.chunks_exact(4).take(MAX_AUDIO_SAMPLES) {
                    let s = f32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]);
                    samples.push(if s.is_finite() { s.clamp(-1.0, 1.0) } else { 0.0 });
                }
                let chunk = AudioChunk {
                    samples,
                    epoch: audio_epoch.load(Ordering::Acquire),
                };
                let _ = send.try_send(chunk);
            }
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(_) => break,
        }
    }

    let _ = child.kill();
    let _ = child.wait();
}
