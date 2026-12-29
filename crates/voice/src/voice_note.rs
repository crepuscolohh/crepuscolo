//! Recording a voice message: the microphone chosen in settings, through the same
//! volume, noise suppression and gain control as a call, into an Ogg Opus file.

use crate::audio::{Gate, open_input_stream};
use crate::ogg_opus::{NoteWriter, VoiceNote};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

/// Recording stops by itself after this long (Discord's limit is 20 minutes).
pub const MAX_NOTE: Duration = Duration::from_secs(20 * 60);

/// Levels kept for the live meter.
const LEVELS: usize = 256;

#[derive(Default)]
struct State {
    writer: Option<NoteWriter>,
    /// Level of the last frames (dBFS), the newest last.
    levels: std::collections::VecDeque<f32>,
    error: Option<&'static str>,
}

/// A voice message being recorded. Dropping it throws it away.
pub struct NoteRecorder {
    state: Arc<Mutex<State>>,
    stop: Arc<AtomicBool>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl NoteRecorder {
    /// Open the microphone and start. `wake` is called as the level changes.
    pub fn start(wake: impl Fn() + Send + 'static) -> Self {
        let state = Arc::new(Mutex::new(State { writer: NoteWriter::new(), ..Default::default() }));
        let stop = Arc::new(AtomicBool::new(false));
        let (shared, stopped) = (state.clone(), stop.clone());
        let thread = std::thread::Builder::new()
            .name("rustcord-voice-note".into())
            .spawn(move || {
                if let Err(e) = record(&shared, &stopped, &wake) {
                    log::warn!("voice message: {e}");
                    lock(&shared).error = Some(e);
                    wake();
                }
            })
            .ok();
        if thread.is_none() {
            lock(&state).error = Some("Could not start recording");
        }
        Self { state, stop, thread }
    }

    /// How long it is so far.
    pub fn elapsed(&self) -> Duration {
        Duration::from_secs_f32(lock(&self.state).writer.as_ref().map_or(0.0, NoteWriter::seconds))
    }

    /// The level of the last frames (20 ms each, dBFS), the newest last.
    pub fn levels(&self) -> Vec<f32> {
        lock(&self.state).levels.iter().copied().collect()
    }

    /// Why nothing is being recorded, if nothing is.
    pub fn error(&self) -> Option<&'static str> {
        lock(&self.state).error
    }

    /// Stop, and take what was recorded (None: nothing was).
    pub fn finish(mut self) -> Option<VoiceNote> {
        self.stop.store(true, Ordering::Release);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
        lock(&self.state).writer.take().and_then(NoteWriter::finish)
    }
}

impl Drop for NoteRecorder {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
    }
}

fn lock(state: &Mutex<State>) -> std::sync::MutexGuard<'_, State> {
    state.lock().unwrap_or_else(PoisonError::into_inner)
}

fn record(state: &Mutex<State>, stop: &AtomicBool, wake: &impl Fn()) -> Result<(), &'static str> {
    let (gate, revision) = Gate::open_now();
    let host = cpal::default_host();
    let (mut wanted, _) = crate::settings::wanted_devices();
    let (_stream, mut frames, _) = open_input_stream(&host, &mut wanted, &gate, revision)?;
    let mut processing = crate::settings::Processing::default();
    let mut heard = Instant::now();
    while !stop.load(Ordering::Acquire) {
        let mut any = false;
        while let Ok(mut frame) = frames.pop() {
            processing.apply(&mut frame);
            let mut s = lock(state);
            let State { writer, levels, .. } = &mut *s;
            let Some(writer) = writer.as_mut().filter(|w| w.seconds() < MAX_NOTE.as_secs_f32()) else { return Ok(()) };
            writer.push(&frame);
            if levels.len() == LEVELS {
                levels.pop_front();
            }
            levels.push_back(crate::activity::level_db(&frame));
            any = true;
        }
        if any {
            heard = Instant::now();
            wake();
        } else if heard.elapsed() > Duration::from_secs(5) {
            return Err("The microphone gives no sound");
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Two seconds of this computer's microphone:
    /// `cargo test -p voice --lib -- --ignored --nocapture records_the_microphone`.
    #[test]
    #[ignore]
    fn records_the_microphone() {
        let rec = NoteRecorder::start(|| {});
        std::thread::sleep(Duration::from_secs(2));
        assert_eq!(rec.error(), None);
        println!("elapsed {:?}, {} levels", rec.elapsed(), rec.levels().len());
        let note = rec.finish().expect("something was recorded");
        println!("{} bytes, {} s, waveform {:?}", note.ogg.len(), note.duration_secs, note.waveform);
        assert!((1.0..2.5).contains(&note.duration_secs));
    }
}
