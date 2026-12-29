//! Linux/Debian webcam capture via V4L2 (`/dev/video*`) + GStreamer (`v4l2src`) or FFmpeg.
//!
//! Feeds top-down BGRA frames into the exact same pipeline as Windows Media Foundation
//! so webcam preview, encoding (OpenH264), DAVE E2EE, and Discord call transmission work identically.

use super::RawFrame;
use std::io::Read;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
    mpsc::{Receiver, SyncSender},
};

const UNAVAILABLE: &str = "Cameras are unavailable on this Linux system";
const OPEN_FAILED: &str = "The camera could not be opened; install gstreamer1.0-plugins-good or ffmpeg";
const NOT_FOUND: &str = "The selected camera is not connected";

pub(crate) struct Device {
    pub id: u64,
    pub name: String,
}

fn id_of(dev_path: &str) -> u64 {
    dev_path
        .bytes()
        .fold(0xcbf2_9ce4_8422_2325u64, |hash, byte| {
            (hash ^ u64::from(byte)).wrapping_mul(0x0000_0100_0000_01b3)
        })
        .max(1)
}

fn enumerate_entries() -> Vec<(PathBuf, Device)> {
    let Ok(entries) = std::fs::read_dir("/sys/class/video4linux") else {
        return Vec::new();
    };
    let mut nodes: Vec<(u32, PathBuf, String)> = Vec::new();
    for entry in entries.flatten() {
        let fname = entry.file_name().to_string_lossy().to_string();
        let Some(num_str) = fname.strip_prefix("video") else {
            continue;
        };
        let Ok(num) = num_str.parse::<u32>() else {
            continue;
        };
        let dev_path = PathBuf::from(format!("/dev/{fname}"));
        if !dev_path.exists() {
            continue;
        }
        // V4L2 often creates paired metadata nodes with `index == 1`; prefer index 0 capture nodes.
        let index_path = entry.path().join("index");
        if let Ok(idx) = std::fs::read_to_string(&index_path) {
            if idx.trim() != "0" {
                continue;
            }
        }
        let name = std::fs::read_to_string(entry.path().join("name"))
            .ok()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| format!("Camera ({fname})"));
        nodes.push((num, dev_path, name));
    }
    nodes.sort_by_key(|(n, _, _)| *n);
    nodes
        .into_iter()
        .map(|(_, path, name)| {
            let id = id_of(&path.to_string_lossy());
            (path, Device { id, name })
        })
        .collect()
}

pub(crate) fn devices() -> Result<Vec<Device>, &'static str> {
    Ok(enumerate_entries().into_iter().map(|(_, d)| d).collect())
}

fn find_device(id: u64) -> Result<PathBuf, &'static str> {
    enumerate_entries()
        .into_iter()
        .find(|(_, d)| d.id == id)
        .map(|(p, _)| p)
        .ok_or(NOT_FOUND)
}

pub(crate) fn size(id: u64, want: (u32, u32)) -> Result<(u32, u32), &'static str> {
    let _path = find_device(id)?;
    let w = (want.0.clamp(320, 1280)) & !1;
    let h = (want.1.clamp(240, 720)) & !1;
    Ok((w, h))
}

pub(crate) struct Outputs {
    pub frames: SyncSender<RawFrame>,
    pub recycle: Receiver<Vec<u8>>,
    pub stop: Arc<AtomicBool>,
    pub pending: Arc<AtomicBool>,
    pub cancel: Arc<AtomicBool>,
}

pub(crate) struct Camera {
    halt: Arc<AtomicBool>,
    child_pid: Arc<std::sync::Mutex<Option<u32>>>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl Drop for Camera {
    fn drop(&mut self) {
        self.halt.store(true, Ordering::Release);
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
    // SAFETY: `pid` belongs to our spawned child process.
    unsafe {
        let _ = libc::kill(pid as libc::pid_t, libc::SIGTERM);
    }
}

fn spawn_camera_pipeline(dev: &PathBuf, width: u32, height: u32) -> Result<Child, &'static str> {
    let dev_str = dev.to_string_lossy().to_string();
    let caps = format!("video/x-raw,format=BGRA,width={width},height={height},framerate=30/1");
    if let Ok(child) = Command::new("gst-launch-1.0")
        .args([
            "-q",
            "v4l2src",
            &format!("device={dev_str}"),
            "!",
            "videoconvert",
            "!",
            "videoscale",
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
    {
        return Ok(child);
    }

    if let Ok(child) = Command::new("ffmpeg")
        .args([
            "-loglevel",
            "error",
            "-f",
            "v4l2",
            "-framerate",
            "30",
            "-video_size",
            &format!("{width}x{height}"),
            "-i",
            &dev_str,
            "-f",
            "rawvideo",
            "-pix_fmt",
            "bgra",
            "pipe:1",
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
    {
        return Ok(child);
    }

    Err(OPEN_FAILED)
}

impl Camera {
    pub(crate) fn start(id: u64, want: (u32, u32), outputs: Outputs) -> Result<Self, &'static str> {
        let dev = find_device(id)?;
        let (width, height) = ((want.0.clamp(320, 1280)) & !1, (want.1.clamp(240, 720)) & !1);
        let mut child = spawn_camera_pipeline(&dev, width, height)?;
        let stdout = child.stdout.take().ok_or(UNAVAILABLE)?;
        let pid = child.id();
        let halt = Arc::new(AtomicBool::new(false));
        let stopping = halt.clone();
        let child_pid = Arc::new(std::sync::Mutex::new(Some(pid)));

        let thread = std::thread::Builder::new()
            .name("crepuscolo-camera".into())
            .spawn(move || {
                camera_loop(stdout, child, width, height, outputs, &stopping);
            })
            .map_err(|_| UNAVAILABLE)?;

        Ok(Self {
            halt,
            child_pid,
            thread: Some(thread),
        })
    }
}

fn camera_loop(
    mut stdout: std::process::ChildStdout,
    mut child: Child,
    width: u32,
    height: u32,
    outputs: Outputs,
    halt: &AtomicBool,
) {
    let row_bytes = width as usize * 4;
    let frame_bytes = row_bytes * height as usize;

    while !halt.load(Ordering::Acquire) && !outputs.cancel.load(Ordering::Acquire) {
        let mut buf = outputs.recycle.try_recv().unwrap_or_default();
        buf.resize(frame_bytes, 0);
        if read_exact_or_stop(&mut stdout, &mut buf, halt, &outputs.cancel).is_err() {
            outputs.stop.store(true, Ordering::Release);
            break;
        }
        if outputs.pending.swap(true, Ordering::AcqRel) {
            continue;
        }
        for px in buf.chunks_exact_mut(4) {
            px[3] = 255;
        }
        if outputs
            .frames
            .try_send(RawFrame {
                width,
                height,
                stride: row_bytes,
                data: buf,
            })
            .is_err()
        {
            outputs.pending.store(false, Ordering::Release);
        }
    }

    let _ = child.kill();
    let _ = child.wait();
}

fn read_exact_or_stop(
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
