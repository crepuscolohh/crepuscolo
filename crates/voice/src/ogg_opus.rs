//! Ogg Opus files, both ways. Reading: voice messages and many soundboard
//! sounds come this way, and rodio's decoders have no Opus. Ogg pages are
//! parsed here (no checksum check: the file comes over TLS from Discord's CDN)
//! and the packets go through the same libopus the calls use. Writing: the
//! voice messages recorded here.

use opus2::{Application, Bitrate, Channels, Decoder, Encoder, Signal};
use std::time::Duration;

const RATE: usize = 48_000;

/// The most of a soundboard sound that is decoded (Discord caps them at 5.2 s).
const MAX_SECONDS: usize = 30;

/// `(channels, interleaved 48 kHz f32 samples)` of a short sound, or None if
/// this isn't an Ogg Opus file RustCord can play (one or two channels).
pub fn decode_ogg_opus(bytes: &[u8]) -> Option<(u16, Vec<f32>)> {
    let file = OggOpus::open(bytes)?;
    let channels = file.channels();
    let pcm: Vec<f32> = file.take(MAX_SECONDS * RATE * channels as usize).collect();
    (!pcm.is_empty()).then_some((channels, pcm))
}

/// An Ogg Opus file being played: its samples (48 kHz, interleaved) are decoded
/// as they are asked for, so an hour of sound takes no more memory than its file.
pub struct OggOpus {
    decoder: Decoder,
    channels: usize,
    gain: f32,
    /// Each packet, and where its sound starts (samples per channel).
    packets: Vec<(usize, Vec<u8>)>,
    /// Sound at the start that isn't part of the recording (the encoder warming up).
    pre_skip: usize,
    /// Samples per channel in the recording.
    len: usize,
    /// The next packet to decode.
    next: usize,
    /// Interleaved samples decoded and not yet handed out, from `at` on.
    ready: Vec<f32>,
    at: usize,
    /// Samples (per channel) to throw away, and to hand out after that.
    skip: usize,
    left: usize,
}

impl OggOpus {
    pub fn open(bytes: &[u8]) -> Option<Self> {
        let (packets, end) = ogg_packets(bytes)?;
        let mut it = packets.into_iter();
        let head = it.next()?;
        if head.len() < 19 || &head[..8] != b"OpusHead" || !it.next()?.starts_with(b"OpusTags") {
            return None;
        }
        let (layout, channels) = match head[9] {
            1 => (Channels::Mono, 1),
            2 => (Channels::Stereo, 2),
            _ => return None,
        };
        let pre_skip = u16::from_le_bytes([head[10], head[11]]) as usize;
        let gain_db = i16::from_le_bytes([head[16], head[17]]) as f32 / 256.0;
        let mut total = 0;
        let packets: Vec<_> = it
            .filter_map(|p| {
                let start = total;
                total += opus2::packet::get_nb_samples(&p, RATE as u32).ok()?;
                Some((start, p))
            })
            .collect();
        // The last page says where the sound ends, within its last packet.
        let end = if (pre_skip..=total).contains(&end) && end > 0 { end } else { total };
        let len = end.saturating_sub(pre_skip);
        Some(Self {
            decoder: Decoder::new(RATE as u32, layout).ok()?,
            channels,
            gain: 10f32.powf(gain_db / 20.0),
            packets,
            pre_skip,
            len,
            next: 0,
            ready: Vec::new(),
            at: 0,
            skip: pre_skip,
            left: len,
        })
    }

    pub fn channels(&self) -> u16 {
        self.channels as u16
    }

    pub fn duration(&self) -> Duration {
        Duration::from_secs_f64(self.len as f64 / RATE as f64)
    }

    /// Go on from `to` (the end, if that's past it).
    pub fn seek(&mut self, to: Duration) {
        let to = ((to.as_secs_f64() * RATE as f64) as usize).min(self.len);
        let target = to + self.pre_skip;
        // Opus needs 80 ms of what came before to sound right again.
        let from = target.saturating_sub(RATE * 80 / 1000);
        self.next = self.packets.partition_point(|(start, _)| *start <= from).saturating_sub(1);
        self.skip = target - self.packets.get(self.next).map_or(target, |p| p.0);
        self.left = self.len - to;
        (self.at, self.ready) = (0, Vec::new());
        let _ = self.decoder.reset_state();
    }

    /// Decode the next packet that has something to hand out.
    fn refill(&mut self) -> Option<()> {
        loop {
            let (_, packet) = self.packets.get(self.next)?;
            self.next += 1;
            // (120 ms, the longest an Opus packet can be.)
            self.ready.resize(RATE * 120 / 1000 * self.channels, 0.0);
            let frames = self.decoder.decode_float(packet, &mut self.ready, false).unwrap_or(0);
            let skipped = self.skip.min(frames);
            self.skip -= skipped;
            let take = (frames - skipped).min(self.left);
            self.left -= take;
            self.ready.truncate((skipped + take) * self.channels);
            self.at = skipped * self.channels;
            if take > 0 {
                return Some(());
            }
            if self.left == 0 {
                return None;
            }
        }
    }
}

impl Iterator for OggOpus {
    type Item = f32;

    fn next(&mut self) -> Option<f32> {
        if self.at >= self.ready.len() {
            self.refill()?;
        }
        let sample = self.ready[self.at] * self.gain;
        self.at += 1;
        Some(sample)
    }
}

/// The packets of the first logical stream in an Ogg file, and where its last
/// page says the sound ends (samples per channel).
fn ogg_packets(bytes: &[u8]) -> Option<(Vec<Vec<u8>>, usize)> {
    let mut packets = Vec::new();
    let mut current = Vec::new();
    let mut pos = 0usize;
    let mut end = 0;
    let mut serial: Option<u32> = None;
    while pos + 27 <= bytes.len() && &bytes[pos..pos + 4] == b"OggS" {
        let granule = u64::from_le_bytes(bytes[pos + 6..pos + 14].try_into().ok()?);
        let page_serial = u32::from_le_bytes(bytes[pos + 14..pos + 18].try_into().ok()?);
        let segments = bytes[pos + 26] as usize;
        let table = pos + 27;
        let mut data = table + segments;
        if data > bytes.len() {
            break;
        }
        let ours = *serial.get_or_insert(page_serial) == page_serial;
        // (All ones: no packet ends on this page.)
        if ours && granule != u64::MAX {
            end = usize::try_from(granule).unwrap_or(0);
        }
        for i in 0..segments {
            let len = bytes[table + i] as usize;
            let stop = (data + len).min(bytes.len());
            if ours {
                current.extend_from_slice(&bytes[data..stop]);
                if len < 255 {
                    packets.push(std::mem::take(&mut current));
                }
            }
            data = stop;
        }
        pos = data;
    }
    (!packets.is_empty()).then_some((packets, end))
}

/// A recorded voice message, ready to send.
#[derive(Clone, Debug)]
pub struct VoiceNote {
    /// An Ogg Opus file: mono, 48 kHz, 32 kbit/s, as Discord's apps record.
    pub ogg: Vec<u8>,
    pub duration_secs: f32,
    /// How loud it is over its length, 0–255: a point every 100 ms, fewer when
    /// that would be more than 256.
    pub waveform: Vec<u8>,
}

/// Encodes a voice message as it is spoken.
pub struct NoteWriter {
    encoder: Encoder,
    pre_skip: usize,
    /// Encoded packets, 20 ms each.
    packets: Vec<Vec<u8>>,
    /// Energy of the frames of the 100 ms going on, and the level of the finished ones.
    energy: Vec<f32>,
    levels: Vec<f32>,
}

/// Frames (20 ms) per point of the waveform, and points at most.
const FRAMES_PER_POINT: usize = 5;
const MAX_POINTS: usize = 256;
/// Bytes in a packet at most (32 kbit/s is about 80), so that a second of them
/// always fits the 255 length entries of an Ogg page.
const MAX_PACKET: usize = 1000;

impl NoteWriter {
    pub fn new() -> Option<Self> {
        let mut encoder = Encoder::new(RATE as u32, Channels::Mono, Application::Audio).ok()?;
        encoder.set_bitrate(Bitrate::Bits(32_000)).ok()?;
        let _ = encoder.set_signal(Signal::Voice);
        let pre_skip = encoder.get_lookahead().ok()?.max(0) as usize;
        Some(Self { encoder, pre_skip, packets: Vec::new(), energy: Vec::new(), levels: Vec::new() })
    }

    /// The next 20 ms.
    pub fn push(&mut self, frame: &[f32; 960]) {
        self.encode(frame);
        self.energy.push(frame.iter().map(|s| s * s).sum::<f32>() / frame.len() as f32);
        if self.energy.len() == FRAMES_PER_POINT {
            self.close_point();
        }
    }

    fn encode(&mut self, frame: &[f32; 960]) {
        // (A packet that fails to encode is a moment of silence.)
        self.packets.push(self.encoder.encode_vec_float(frame, MAX_PACKET).unwrap_or_else(|_| vec![0xf8, 0xff, 0xfe]));
    }

    fn close_point(&mut self) {
        if !self.energy.is_empty() {
            self.levels.push((self.energy.iter().sum::<f32>() / self.energy.len() as f32).sqrt());
            self.energy.clear();
        }
    }

    /// Seconds recorded so far.
    pub fn seconds(&self) -> f32 {
        self.packets.len() as f32 * 0.02
    }

    /// The finished message (None if nothing was recorded).
    pub fn finish(mut self) -> Option<VoiceNote> {
        if self.packets.is_empty() {
            return None;
        }
        let samples = self.packets.len() * 960;
        self.close_point();
        // One more frame, for the tail the encoder still holds.
        self.encode(&[0.0; 960]);
        Some(VoiceNote {
            ogg: write_ogg(&self.packets, self.pre_skip, samples),
            duration_secs: samples as f32 / RATE as f32,
            waveform: waveform(&self.levels),
        })
    }
}

/// The levels as Discord draws them: the loudest moment at full height, unless
/// it was hardly a sound at all.
fn waveform(levels: &[f32]) -> Vec<u8> {
    let per_point = levels.len().div_ceil(MAX_POINTS).max(1);
    let points: Vec<f32> = levels.chunks(per_point).map(|c| c.iter().sum::<f32>() / c.len() as f32).collect();
    // About -40 dBFS.
    let top = points.iter().copied().fold(0.01, f32::max);
    points.iter().map(|p| (p / top * 255.0).round().clamp(0.0, 255.0) as u8).collect()
}

/// An Ogg Opus file of 20 ms mono packets, `samples` of which are the recording.
fn write_ogg(packets: &[Vec<u8>], pre_skip: usize, samples: usize) -> Vec<u8> {
    const FIRST: u8 = 2;
    const LAST: u8 = 4;
    let serial = {
        use std::hash::{BuildHasher, Hasher};
        std::collections::hash_map::RandomState::new().build_hasher().finish() as u32
    };
    let mut head = b"OpusHead\x01\x01".to_vec();
    head.extend((pre_skip as u16).to_le_bytes());
    head.extend((RATE as u32).to_le_bytes());
    head.extend([0, 0, 0]); // No gain; one mono or stereo stream.
    let vendor = b"libopus";
    let mut tags = b"OpusTags".to_vec();
    tags.extend((vendor.len() as u32).to_le_bytes());
    tags.extend(vendor);
    tags.extend(0u32.to_le_bytes());

    let mut out = Vec::with_capacity(packets.iter().map(|p| p.len() + 2).sum::<usize>() + 256);
    write_page(&mut out, serial, 0, FIRST, 0, &[head]);
    write_page(&mut out, serial, 1, 0, 0, &[tags]);
    // A page a second.
    let pages = packets.len().div_ceil(50);
    for (i, chunk) in packets.chunks(50).enumerate() {
        let last = i + 1 == pages;
        let granule = if last { pre_skip + samples } else { (i + 1) * 50 * 960 };
        write_page(&mut out, serial, i as u32 + 2, if last { LAST } else { 0 }, granule as u64, chunk);
    }
    out
}

fn write_page(out: &mut Vec<u8>, serial: u32, number: u32, flags: u8, granule: u64, packets: &[Vec<u8>]) {
    // Each packet's length in bytes of up to 255, the last of them under it.
    let lacing: Vec<u8> = packets.iter().flat_map(|p| std::iter::repeat_n(255, p.len() / 255).chain([(p.len() % 255) as u8])).collect();
    debug_assert!(lacing.len() <= 255);
    let start = out.len();
    out.extend(b"OggS\0");
    out.push(flags);
    out.extend(granule.to_le_bytes());
    out.extend(serial.to_le_bytes());
    out.extend(number.to_le_bytes());
    out.extend([0; 4]);
    out.push(lacing.len() as u8);
    out.extend(&lacing);
    packets.iter().for_each(|p| out.extend(p));
    let sum = crc(&out[start..]);
    out[start + 22..start + 26].copy_from_slice(&sum.to_le_bytes());
}

/// Ogg's checksum: CRC-32 with the usual polynomial, neither reflected nor inverted.
fn crc(bytes: &[u8]) -> u32 {
    bytes.iter().fold(0u32, |c, b| (0..8).fold(c ^ (u32::from(*b) << 24), |c, _| if c & 0x8000_0000 != 0 { (c << 1) ^ 0x04c1_1db7 } else { c << 1 }))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One Ogg page holding `packets` (each under 255 bytes).
    fn page(serial: u32, seq: u32, packets: &[&[u8]]) -> Vec<u8> {
        let mut p = b"OggS".to_vec();
        p.push(0);
        p.push(if seq == 0 { 2 } else { 0 });
        p.extend_from_slice(&0u64.to_le_bytes());
        p.extend_from_slice(&serial.to_le_bytes());
        p.extend_from_slice(&seq.to_le_bytes());
        p.extend_from_slice(&0u32.to_le_bytes());
        p.push(packets.len() as u8);
        for pk in packets {
            p.push(pk.len() as u8);
        }
        for pk in packets {
            p.extend_from_slice(pk);
        }
        p
    }

    #[test]
    fn decodes_an_encoded_ogg_opus_stream() {
        // 100 ms of a 440 Hz tone, encoded with the same libopus.
        let mut enc = opus2::Encoder::new(48_000, Channels::Mono, opus2::Application::Audio).unwrap();
        let mut head = b"OpusHead".to_vec();
        head.extend_from_slice(&[1, 1]);
        head.extend_from_slice(&312u16.to_le_bytes());
        head.extend_from_slice(&48_000u32.to_le_bytes());
        head.extend_from_slice(&0i16.to_le_bytes());
        head.push(0);
        let mut file = page(7, 0, &[&head]);
        file.extend(page(7, 1, &[b"OpusTags\0\0\0\0\0\0\0\0"]));
        let mut seq = 2;
        for f in 0..5 {
            let pcm: Vec<f32> = (0..960).map(|i| ((f * 960 + i) as f32 * 440.0 * std::f32::consts::TAU / 48_000.0).sin() * 0.5).collect();
            let mut packet = vec![0u8; 250];
            let n = enc.encode_float(&pcm, &mut packet).unwrap();
            packet.truncate(n);
            file.extend(page(7, seq, &[&packet]));
            seq += 1;
        }
        let (channels, pcm) = decode_ogg_opus(&file).expect("decodes");
        assert_eq!(channels, 1);
        assert_eq!(pcm.len(), 5 * 960 - 312);
        assert!(pcm.iter().any(|s| s.abs() > 0.2), "the tone survives");
        assert!(decode_ogg_opus(b"ID3\x03 not ogg").is_none());
    }

    /// `seconds` of a tone that is quiet in its first half and loud in its second.
    fn tone(seconds: f32) -> Vec<f32> {
        let n = (seconds * 48_000.0) as usize;
        (0..n).map(|i| (i as f32 * 440.0 * std::f32::consts::TAU / 48_000.0).sin() * if i < n / 2 { 0.05 } else { 0.5 }).collect()
    }

    fn note(seconds: f32) -> VoiceNote {
        let mut writer = NoteWriter::new().unwrap();
        for frame in tone(seconds).chunks(960) {
            let mut f = [0f32; 960];
            f[..frame.len()].copy_from_slice(frame);
            writer.push(&f);
        }
        writer.finish().unwrap()
    }

    fn rms(pcm: &[f32]) -> f32 {
        (pcm.iter().map(|s| s * s).sum::<f32>() / pcm.len().max(1) as f32).sqrt()
    }

    #[test]
    fn a_recorded_note_plays_back_whole() {
        // Longer than the 30 s a soundboard sound may last.
        let note = note(42.0);
        assert!((note.duration_secs - 42.0).abs() < 0.03, "{}", note.duration_secs);
        let mut file = OggOpus::open(&note.ogg).expect("opens");
        assert_eq!(file.channels(), 1);
        assert!((file.duration().as_secs_f32() - 42.0).abs() < 0.03, "{:?}", file.duration());
        let pcm: Vec<f32> = file.by_ref().collect();
        assert!((pcm.len() as f32 / 48_000.0 - 42.0).abs() < 0.03, "{}", pcm.len());
        assert!(rms(&pcm[..48_000]) < 0.06 && rms(&pcm[41 * 48_000..]) > 0.25);
        // Around 32 kbit/s, as Discord's own apps record.
        assert!(note.ogg.len() < 42 * 6_000, "{} bytes", note.ogg.len());
        // RUSTCORD_NOTE=<file>: keep it, to try in another player.
        if let Ok(path) = std::env::var("RUSTCORD_NOTE") {
            std::fs::write(path, &note.ogg).unwrap();
        }
    }

    #[test]
    fn seeking_lands_where_asked() {
        let note = note(10.0);
        let mut file = OggOpus::open(&note.ogg).unwrap();
        file.seek(std::time::Duration::from_secs(8));
        let rest: Vec<f32> = file.by_ref().collect();
        assert!((rest.len() as f32 / 48_000.0 - 2.0).abs() < 0.03, "{}", rest.len());
        assert!(rms(&rest) > 0.25, "the loud half");
        // And back.
        file.seek(std::time::Duration::from_secs(1));
        assert!(rms(&file.by_ref().take(48_000).collect::<Vec<_>>()) < 0.06, "the quiet half");
        file.seek(std::time::Duration::from_secs(99));
        assert_eq!(file.next(), None);
    }

    #[test]
    fn pages_carry_the_checksum_players_verify() {
        let note = note(1.0);
        let mut pos = 0;
        let (mut pages, mut last) = (0, 0);
        while pos < note.ogg.len() {
            assert_eq!(&note.ogg[pos..pos + 4], b"OggS");
            let n = note.ogg[pos + 26] as usize;
            let len = 27 + n + note.ogg[pos + 27..pos + 27 + n].iter().map(|b| *b as usize).sum::<usize>();
            let mut page = note.ogg[pos..pos + len].to_vec();
            let sum = u32::from_le_bytes(page[22..26].try_into().unwrap());
            page[22..26].fill(0);
            assert_eq!(crc(&page), sum, "page {pages}");
            last = page[5];
            pages += 1;
            pos += len;
        }
        assert!(pages >= 3);
        assert_eq!(last & 4, 4, "the last page says so");
        // The checksum itself, against a page of libogg's.
        assert_eq!(crc(b"123456789"), 0x89a1_897f);
    }

    #[test]
    fn the_waveform_follows_the_voice() {
        let short = note(3.0);
        assert_eq!(short.waveform.len(), 30, "one point per 100 ms");
        assert!(short.waveform[3] < 80 && short.waveform[25] > 200, "{:?}", short.waveform);
        let long = note(60.0);
        assert!(long.waveform.len() <= 256 && long.waveform.len() > 128, "{}", long.waveform.len());
        assert!(long.waveform[5] < 80 && *long.waveform.last().unwrap() > 200);
        // Silence is flat, not raised to full height.
        let mut quiet = NoteWriter::new().unwrap();
        (0..50).for_each(|_| quiet.push(&[0.0; 960]));
        assert!(quiet.finish().unwrap().waveform.iter().all(|v| *v == 0));
        assert!(NoteWriter::new().unwrap().finish().is_none(), "nothing was said");
    }
}
