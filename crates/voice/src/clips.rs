// RustCord's own (MIT OR Apache-2.0). See crates/voice/NOTICE.md.
//! Sounds sent as part of your voice: a soundboard sound mixed into the 20 ms frames
//! that go out, after the microphone's processing (noise suppression would remove it)
//! and its send gate (it plays while you say nothing, and with the Push to Talk key up).
use crate::Frame;
use std::sync::{Arc, Mutex};

/// The longest a sound may be (Discord's are at most 5.2 s); the rest is cut off.
const MAX_SECONDS: usize = 10;

#[derive(Default)]
pub(crate) struct Clips {
    playing: Mutex<Vec<Clip>>,
}

/// One sound on its way out: 48 kHz mono, and how much of it has been sent.
struct Clip {
    samples: Vec<f32>,
    sent: usize,
}

impl Clips {
    /// Start sending a sound: interleaved samples at any rate, `gain` as `0.0..=1.0`.
    pub fn play(&self, samples: &[f32], channels: u16, rate: u32, gain: f32) {
        let channels = usize::from(channels);
        if channels == 0 || rate == 0 {
            return;
        }
        let gain = if gain.is_finite() { gain.clamp(0.0, 1.0) } else { 1.0 };
        let most = rate as usize * MAX_SECONDS;
        let mono = samples.chunks_exact(channels).take(most).map(|all| {
            let sample = all.iter().sum::<f32>() / channels as f32 * gain;
            if sample.is_finite() { sample.clamp(-1.0, 1.0) } else { 0.0 }
        });
        let samples: Vec<f32> = match crate::mic::Resampler::new(rate) {
            Some(mut resampler) => {
                let mut out = Vec::new();
                mono.for_each(|sample| resampler.process(sample, |s| out.push(s)));
                out
            }
            None => mono.collect(),
        };
        if !samples.is_empty() {
            self.lock().push(Clip { samples, sent: 0 });
        }
    }

    /// The next 20 ms to send: your voice (`None`: you say nothing) with the sounds
    /// playing, and whether any is. Muting (`silent`) ends them, as it does your voice.
    pub fn mix(&self, voice: Option<Frame>, silent: bool) -> (Option<Frame>, bool) {
        let mut playing = self.lock();
        if silent {
            playing.clear();
        }
        if playing.is_empty() {
            return (voice, false);
        }
        let mut frame = voice.unwrap_or([0.0; 960]);
        for clip in playing.iter_mut() {
            for (out, sample) in frame.iter_mut().zip(&clip.samples[clip.sent..]) {
                *out += sample;
            }
            clip.sent = (clip.sent + frame.len()).min(clip.samples.len());
        }
        playing.retain(|clip| clip.sent < clip.samples.len());
        (Some(frame), true)
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Vec<Clip>> {
        self.playing.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}

/// Puts sounds into a call's outgoing voice ([`crate::VoiceHandle::sounds`]). Outlives the
/// call harmlessly: sounds sent after it go nowhere.
#[derive(Clone)]
pub struct SoundSender(pub(crate) Arc<Clips>);
impl SoundSender {
    /// Send a decoded sound (interleaved samples) as part of your voice. Converting it
    /// takes a few milliseconds: call this off the UI and media threads.
    pub fn play(&self, samples: &[f32], channels: u16, rate: u32, gain: f32) {
        self.0.play(samples, channels, rate, gain);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn peak(frame: &Frame) -> f32 {
        frame.iter().fold(0.0, |p, s| p.max(s.abs()))
    }

    #[test]
    fn a_sound_goes_out_while_you_say_nothing() {
        let clips = Clips::default();
        clips.play(&[0.5; 960 * 2], 1, 48_000, 0.5);
        for _ in 0..2 {
            let (frame, playing) = clips.mix(None, false);
            assert!(playing);
            assert_eq!(peak(&frame.expect("the sound")), 0.25);
        }
        // Over: silence isn't sent.
        let (frame, playing) = clips.mix(None, false);
        assert!(frame.is_none() && !playing);
    }

    #[test]
    fn a_sound_joins_your_voice_and_other_sounds() {
        let clips = Clips::default();
        clips.play(&[0.25; 960], 1, 48_000, 1.0);
        clips.play(&[0.125; 480], 1, 48_000, 1.0);
        let (frame, _) = clips.mix(Some([0.5; 960]), false);
        let frame = frame.unwrap();
        assert_eq!((frame[0], frame[479], frame[480], frame[959]), (0.875, 0.875, 0.75, 0.75));
        // Your voice goes on without them.
        assert_eq!(clips.mix(Some([0.5; 960]), false).0, Some([0.5; 960]));
    }

    #[test]
    fn muting_ends_the_sound() {
        let clips = Clips::default();
        clips.play(&[0.5; 960 * 10], 1, 48_000, 1.0);
        assert!(clips.mix(None, false).1);
        let (frame, playing) = clips.mix(None, true);
        assert!(frame.is_none() && !playing);
        // It doesn't come back when you unmute.
        assert!(clips.mix(None, false).0.is_none());
    }

    #[test]
    fn any_format_becomes_48_khz_mono() {
        let clips = Clips::default();
        // Half a second of 44.1 kHz stereo, the left side twice as loud.
        let stereo: Vec<f32> = (0..22_050).flat_map(|_| [0.4, 0.2]).collect();
        clips.play(&stereo, 2, 44_100, 1.0);
        let mut frames = 0;
        let mut middle = 0.0;
        while let (Some(frame), true) = clips.mix(None, false) {
            frames += 1;
            if frames == 12 {
                middle = frame[480];
            }
        }
        assert_eq!(frames, 25);
        assert!((middle - 0.3).abs() < 0.01, "{middle}");
    }

    #[test]
    fn bad_sounds_are_ignored_and_long_ones_cut() {
        let clips = Clips::default();
        clips.play(&[], 2, 48_000, 1.0);
        clips.play(&[0.5; 960], 0, 48_000, 1.0);
        clips.play(&[0.5; 960], 1, 0, 1.0);
        assert!(clips.mix(None, false).0.is_none());
        clips.play(&[f32::NAN; 960], 1, 48_000, f32::NAN);
        assert_eq!(clips.mix(None, false).0.map(|f| peak(&f)), Some(0.0));
        clips.play(&vec![0.1; 48_000 * 60], 1, 48_000, 1.0);
        let sent = std::iter::from_fn(|| clips.mix(None, false).0).count();
        assert_eq!(sent, MAX_SECONDS * 50);
    }
}
