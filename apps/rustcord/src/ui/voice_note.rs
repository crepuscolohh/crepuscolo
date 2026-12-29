//! Voice messages: the recorder that takes the message box's place, and the
//! player a received one gets.

use super::chat::UiAction;
use crate::app::RustCord;
use crate::style::{icon, icon_font};
use discord::model::{message_flags, permissions, Attachment, Channel, Id, Upload, UploadData, VoiceMeta};
use eframe::egui::{self, pos2, vec2, Align2, Color32, CursorIcon, FontId, Frame, Key, Margin, Modifiers, Rect, Response, Sense, Stroke, Ui};
use voice::{NoteRecorder, VoiceNote};

/// Width of a waveform's bar, and the gap after it.
const BAR: f32 = 2.0;
const GAP: f32 = 2.0;
/// Quieter than this (dBFS) draws as silence.
const QUIET: f32 = -55.0;

/// The voice message being made in a channel.
pub struct VoiceDraft {
    pub channel: Id,
    stage: Stage,
}

enum Stage {
    Recording(NoteRecorder),
    /// Stopped: it can be heard (as `url`) before it is sent.
    Ready { note: VoiceNote, url: String },
}

/// A waveform as `n` bars, 0 to 1 high. (Discord's: base64, a byte per point.)
fn bars(waveform: &str, n: usize) -> Vec<f32> {
    use base64::Engine;
    fit(&base64::engine::general_purpose::STANDARD.decode(waveform).unwrap_or_default(), n)
}

/// `points` as `n` bars: each the loudest of the points it stands for.
fn fit(points: &[u8], n: usize) -> Vec<f32> {
    if points.is_empty() {
        return vec![0.0; n];
    }
    (0..n)
        .map(|i| {
            let from = i * points.len() / n;
            let to = ((i + 1) * points.len() / n).max(from + 1);
            f32::from(points[from..to].iter().copied().max().unwrap_or(0)) / 255.0
        })
        .collect()
}

/// How high the bar of a sound this loud (dBFS) is while recording, 0 to 1.
fn height(db: f32) -> f32 {
    (1.0 - db / QUIET).clamp(0.0, 1.0)
}

/// Upright bars across `rect`, those before `played` (0 to 1) in `on`.
fn paint_bars(ui: &Ui, rect: Rect, bars: &[f32], played: f32, on: Color32, off: Color32) {
    let edge = rect.left() + rect.width() * played;
    for (i, h) in bars.iter().enumerate() {
        let x = rect.left() + i as f32 * (BAR + GAP) + BAR / 2.0;
        let size = vec2(BAR, (rect.height() * h).max(BAR));
        ui.painter().rect_filled(Rect::from_center_size(pos2(x, rect.center().y), size), BAR / 2.0, if x < edge { on } else { off });
    }
}

/// How many bars fit in this width.
fn room(width: f32) -> usize {
    ((width + GAP) / (BAR + GAP)).max(0.0) as usize
}

/// A 32 px round button.
fn round(ui: &Ui, id: egui::Id, center: egui::Pos2, glyph: &str, fill: Color32, ink: Color32, tip: &str) -> Response {
    let r = Rect::from_center_size(center, vec2(32.0, 32.0));
    let b = ui.interact(r, id, Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
    ui.painter().circle_filled(center, 16.0, if b.hovered() { fill.gamma_multiply(1.15) } else { fill });
    ui.painter().text(center, Align2::CENTER_CENTER, glyph, icon_font(16.0), ink);
    b.on_hover_text(tip)
}

/// The seconds as "0:07".
fn clock(secs: f32) -> String {
    crate::audio::fmt_time(std::time::Duration::from_secs_f32(secs.max(0.0)))
}

impl RustCord {
    /// Whether you may send voice messages here.
    pub(super) fn can_send_voice_note(&self, channel: &Channel) -> bool {
        let need = permissions::SEND_VOICE_MESSAGES | permissions::ATTACH_FILES;
        self.store.channel_perms(channel).map_or(true, |p| p & need == need)
    }

    pub(super) fn start_voice_note(&mut self, channel: Id) {
        let wake = self.ctx.clone();
        self.voice_draft = Some(VoiceDraft { channel, stage: Stage::Recording(NoteRecorder::start(move || wake.request_repaint())) });
    }

    /// Stop recording. What was said stays, to be heard, sent or thrown away.
    pub fn stop_voice_note(&mut self) {
        let Some(VoiceDraft { channel, stage }) = self.voice_draft.take() else { return };
        let stage = match stage {
            Stage::Recording(recorder) => {
                let error = recorder.error();
                match recorder.finish() {
                    Some(note) => {
                        static COUNTER: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
                        let url = format!("voice-note://{}", COUNTER.fetch_add(1, std::sync::atomic::Ordering::Relaxed));
                        self.audio.remember(url.clone(), note.ogg.as_slice().into());
                        Stage::Ready { note, url }
                    }
                    None => {
                        self.toast(error.unwrap_or("Nothing was recorded"), true);
                        return;
                    }
                }
            }
            ready => ready,
        };
        self.voice_draft = Some(VoiceDraft { channel, stage });
    }

    /// Stop if need be, and send it.
    fn send_voice_note(&mut self) {
        self.stop_voice_note();
        let Some(VoiceDraft { channel, stage: Stage::Ready { note, url } }) = self.voice_draft.take() else { return };
        self.audio.stop(&url);
        let reply = self.reply.take().filter(|r| r.channel == channel);
        let mut out = self.outgoing(channel, String::new(), reply.as_ref());
        out.flags |= message_flags::VOICE_MESSAGE;
        out.uploads = vec![Upload {
            filename: "voice-message.ogg".into(),
            data: UploadData::Memory(note.ogg.into()),
            voice: Some(VoiceMeta { duration_secs: note.duration_secs, waveform: note.waveform }),
        }];
        if !self.rencord.before_send(&mut out) {
            self.toast("A Crepuscolo plugin blocked this message.", false);
            return;
        }
        // (Discord refuses a voice message with text, which a plugin may add.)
        out.content.clear();
        self.send_out(out, reply.as_ref());
    }

    /// The recorder, where the message box would be. False: nothing is being
    /// recorded in this channel.
    pub(super) fn voice_note_bar(&mut self, ui: &mut Ui, ch: Id) -> bool {
        let Some(draft) = self.voice_draft.as_ref().filter(|d| d.channel == ch) else { return false };
        let t = self.theme.clone();
        let (recording, secs, failed) = match &draft.stage {
            Stage::Recording(r) => (true, r.elapsed().as_secs_f32(), r.error().is_some() || r.elapsed() >= voice::MAX_NOTE),
            Stage::Ready { note, .. } => (false, note.duration_secs, false),
        };
        let (mut cancel, mut stop, mut send, mut play, mut seek) = (false, failed, false, false, None);
        Frame::none()
            .fill(t.input_bg)
            .stroke(Stroke::new(1.0_f32, t.border_subtle))
            .rounding(8.0)
            .inner_margin(Margin::same(1.0))
            .show(ui, |ui| {
                let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), 56.0), Sense::hover());
                let mid = row.center().y;
                let id = egui::Id::new(("voice_note", ch.0));
                cancel = round(ui, id.with("cancel"), pos2(row.left() + 28.0, mid), icon::DELETE, Color32::TRANSPARENT, t.danger, "Discard (Esc)").clicked();
                send = round(ui, id.with("send"), pos2(row.right() - 28.0, mid), "", t.accent, Color32::WHITE, "Send voice message (Enter)").clicked();
                super::chat::paint_plane(ui.painter(), pos2(row.right() - 28.0, mid), Color32::WHITE);
                let mut left = row.left() + 56.0;
                let mut played = 1.0;
                if recording {
                    // A red light, breathing.
                    let beat = (ui.input(|i| i.time) * 3.0).sin() as f32 * 0.25 + 0.75;
                    ui.painter().circle_filled(pos2(left + 8.0, mid), 5.0, t.danger.gamma_multiply(beat));
                    left += 24.0;
                    let at = pos2(row.right() - 68.0, mid);
                    stop |= round(ui, id.with("stop"), at, "", t.bg_hover, t.header_primary, "Stop and listen").clicked();
                    ui.painter().rect_filled(Rect::from_center_size(at, vec2(11.0, 11.0)), 2.0, t.header_primary);
                } else if let Stage::Ready { url, .. } = &draft.stage {
                    let st = self.audio.state(url);
                    let glyph = if st.playing { icon::PAUSE } else { icon::PLAY };
                    play = round(ui, id.with("play"), pos2(left + 16.0, mid), glyph, t.bg_hover, t.header_primary, if st.playing { "Pause" } else { "Play" }).clicked();
                    left += 44.0;
                    played = st.position.as_secs_f32() / secs.max(0.01);
                    if st.playing {
                        ui.ctx().request_repaint();
                    }
                }
                let time = ui.painter().text(pos2(left, mid), Align2::LEFT_CENTER, clock(secs), FontId::monospace(13.0), t.text_normal);
                let wave = Rect::from_min_max(pos2(time.right() + 12.0, row.top() + 14.0), pos2(row.right() - if recording { 96.0 } else { 56.0 }, row.bottom() - 14.0));
                let n = room(wave.width());
                match &draft.stage {
                    Stage::Recording(r) => {
                        // The last few seconds, running in from the right.
                        let levels = r.levels();
                        let skip = levels.len().saturating_sub(n);
                        let mut heights = vec![0.0; n - (levels.len() - skip)];
                        heights.extend(levels[skip..].iter().map(|db| height(*db)));
                        paint_bars(ui, wave, &heights, 1.0, t.text_normal, t.text_normal);
                    }
                    Stage::Ready { note, .. } => {
                        paint_bars(ui, wave, &fit(&note.waveform, n), played, t.accent, t.interactive_normal);
                        let r = ui.interact(wave, id.with("seek"), Sense::click_and_drag()).on_hover_cursor(CursorIcon::PointingHand);
                        seek = r.interact_pointer_pos().filter(|_| r.clicked() || r.dragged()).map(|p| (p.x - wave.left()) / wave.width());
                    }
                }
            });
        // Enter and Escape, unless they're for something else on screen.
        let composer = egui::Id::new(("composer", ch.0));
        if ui.memory(|m| m.focused().map_or(true, |f| f == composer)) && self.context_menu.is_none() && !self.settings_open {
            send |= ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Enter));
            cancel |= ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape));
        }
        let url = match &draft.stage {
            Stage::Ready { url, .. } => Some(url.clone()),
            Stage::Recording(_) => None,
        };
        if cancel {
            if let Some(url) = &url {
                self.audio.stop(url);
            }
            self.voice_draft = None;
            self.compose.focus_composer = true;
        } else if send {
            self.send_voice_note();
            self.compose.focus_composer = true;
        } else if stop {
            self.stop_voice_note();
        } else if let Some(url) = url {
            if play {
                self.audio_toggle(&url);
            }
            if let Some(at) = seek {
                self.audio.seek(&url, at);
            }
        }
        true
    }

    /// A voice message: play, its waveform (click to skip there), its length.
    pub(super) fn voice_note_card(&self, ui: &mut Ui, a: &Attachment, waveform: &str, actions: &mut Vec<UiAction>) {
        let t = &self.theme;
        let st = self.audio.state(&a.url);
        let total = a.duration_secs.unwrap_or_else(|| st.duration.map_or(0.0, |d| d.as_secs_f32()));
        let (card, _) = ui.allocate_exact_size(vec2(ui.available_width().min(300.0), 48.0), Sense::hover());
        ui.painter().rect(card, 24.0, if t.gradient.is_some() { t.bg_hover } else { t.bg_secondary }, Stroke::new(1.0_f32, t.border_subtle));
        let mid = card.center().y;
        let id = egui::Id::new(("voice_card", &a.url));
        let at = pos2(card.left() + 24.0, mid);
        let play = round(ui, id.with("play"), at, if st.loading { "" } else if st.playing { icon::PAUSE } else { icon::PLAY }, t.accent, Color32::WHITE, if st.playing { "Pause" } else { "Play" });
        if st.loading {
            egui::Spinner::new().size(16.0).color(Color32::WHITE).paint_at(ui, Rect::from_center_size(at, vec2(16.0, 16.0)));
        }
        if play.clicked() {
            actions.push(UiAction::AudioToggle(a.url.clone()));
        }
        // What's left of it while it plays, like Discord.
        let position = st.position.as_secs_f32();
        let time = ui.painter().text(pos2(card.right() - 16.0, mid), Align2::RIGHT_CENTER, clock(total - position), FontId::monospace(12.0), t.text_normal);
        let wave = Rect::from_min_max(pos2(card.left() + 52.0, card.top() + 11.0), pos2(time.left() - 12.0, card.bottom() - 11.0));
        let played = if total > 0.0 { position / total } else { 0.0 };
        paint_bars(ui, wave, &bars(waveform, room(wave.width())), played, t.accent, t.interactive_normal);
        let r = ui.interact(wave, id.with("seek"), Sense::click_and_drag()).on_hover_cursor(CursorIcon::PointingHand);
        if let Some(p) = r.interact_pointer_pos().filter(|_| r.clicked() || r.dragged()) {
            actions.push(UiAction::AudioSeek(a.url.clone(), (p.x - wave.left()) / wave.width()));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_waveform_fits_the_bars_there_is_room_for() {
        // 0, 128, 255, 64.
        let four = "AID/QA==";
        assert_eq!(bars(four, 4), [0.0, 128.0 / 255.0, 1.0, 64.0 / 255.0]);
        // Fewer bars: the loudest of what each stands for.
        assert_eq!(bars(four, 2), [128.0 / 255.0, 1.0]);
        // More: points are held.
        assert_eq!(bars(four, 8), [0.0, 0.0, 128.0 / 255.0, 128.0 / 255.0, 1.0, 1.0, 64.0 / 255.0, 64.0 / 255.0]);
        // Nonsense from someone's client is flat.
        assert_eq!(bars("%%%", 3), [0.0; 3]);
        assert_eq!(bars("", 3), [0.0; 3]);
        assert!(bars(four, 0).is_empty());
    }

    #[test]
    fn loud_is_tall_and_silence_is_flat() {
        assert_eq!(height(f32::NEG_INFINITY), 0.0);
        assert_eq!(height(-90.0), 0.0);
        assert_eq!(height(0.0), 1.0);
        assert!(height(-20.0) > height(-40.0));
    }
}
