//! What the app does in quick succession, sent to Discord once: read marks
//! while you move through channels, mute and deafen clicked back and forth,
//! the member search behind an "@" being typed. Each waits a moment, and only
//! the newest goes out.

use discord::model::Id;
use std::collections::HashMap;
use std::sync::Mutex;
use std::time::Duration;
use tokio::time::Instant;

/// Read marks (`Command::Ack`): one per channel waits [`ReadMarks::WAIT`], and
/// the messages read meanwhile move it on instead of sending one each.
#[derive(Default)]
pub struct ReadMarks {
    /// Per channel: which wait sends it, and up to which message.
    waiting: Mutex<(u64, HashMap<Id, (u64, Id)>)>,
}

impl ReadMarks {
    pub const WAIT: Duration = Duration::from_secs(3);

    /// `channel` is read up to `msg`: the turn to wait for and [`take`] it
    /// with. `None`: a mark for it waits already, and names this message now.
    ///
    /// [`take`]: Self::take
    pub fn wait(&self, channel: Id, msg: Id) -> Option<u64> {
        let mut w = self.waiting.lock().unwrap();
        if let Some((_, waiting)) = w.1.get_mut(&channel) {
            *waiting = msg;
            return None;
        }
        w.0 += 1;
        let turn = w.0;
        w.1.insert(channel, (turn, msg));
        Some(turn)
    }

    /// The message to mark now that the wait is over, unless it was let go
    /// meanwhile.
    pub fn take(&self, channel: Id, turn: u64) -> Option<Id> {
        let mut w = self.waiting.lock().unwrap();
        w.1.get(&channel).filter(|(t, _)| *t == turn)?;
        w.1.remove(&channel).map(|(_, msg)| msg)
    }

    /// Every mark still waiting: the app closes, and they go at once.
    pub fn take_all(&self) -> Vec<(Id, Id)> {
        self.waiting.lock().unwrap().1.drain().map(|(channel, (_, msg))| (channel, msg)).collect()
    }

    /// The mark waiting for `channel` isn't wanted any more ("Mark Unread",
    /// or one that goes at once).
    pub fn let_go(&self, channel: Id) {
        self.waiting.lock().unwrap().1.remove(&channel);
    }
}

/// Mute and deafen in a call: the first change goes at once, those within
/// [`VoiceToggles::GAP`] of it as one, with the state they end in.
#[derive(Default)]
pub struct VoiceToggles {
    next: Option<Instant>,
    pending: bool,
}

impl VoiceToggles {
    const GAP: Duration = Duration::from_millis(750);

    /// The state changed at `now`: whether to send it already.
    pub fn send_now(&mut self, now: Instant) -> bool {
        self.pending = self.next.is_some_and(|at| now < at);
        if !self.pending {
            self.next = Some(now + Self::GAP);
        }
        !self.pending
    }

    /// When the change held back has to go (then ask [`Self::send_now`]).
    pub fn deadline(&self) -> Option<Instant> {
        self.next.filter(|_| self.pending)
    }
}

/// The member searches of "@" lists and pickers: sent once typing pauses, not
/// at every letter, and the same one again only after a minute. (The gateway
/// ends a session that sends more than 120 messages a minute.)
#[derive(Default)]
pub struct MemberSearch {
    /// The one waiting to go: what it asks, when, and its task.
    waiting: Option<((Id, String), Instant, Option<tokio::task::AbortHandle>)>,
    /// When the last one went.
    went: Option<Instant>,
    asked: HashMap<(Id, String), Instant>,
}

impl MemberSearch {
    const QUIET: Duration = Duration::from_millis(200);
    /// (Leaves room for everything else that goes there.)
    const GAP: Duration = Duration::from_millis(750);
    const KEPT: Duration = Duration::from_secs(60);

    /// When a search for `what` goes, asked for at `now` (the one still
    /// waiting gives way to it). `None`: it went already.
    pub fn at(&mut self, what: (Id, String), now: Instant) -> Option<Instant> {
        if let Some((before, at, task)) = self.waiting.take() {
            if at > now {
                self.asked.remove(&before);
                if let Some(task) = task {
                    task.abort();
                }
            } else {
                self.went = Some(at);
            }
        }
        self.asked.retain(|_, at| now.saturating_duration_since(*at) < Self::KEPT);
        if self.asked.contains_key(&what) {
            return None;
        }
        let at = self.went.map_or(now, |went| went + Self::GAP).max(now + Self::QUIET);
        self.asked.insert(what.clone(), at);
        self.waiting = Some((what, at, None));
        Some(at)
    }

    /// The task that sends the search [`Self::at`] just timed.
    pub fn sent_by(&mut self, task: tokio::task::AbortHandle) {
        if let Some(w) = &mut self.waiting {
            w.2 = Some(task);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_channel_read_in_steps_is_marked_once() {
        let marks = ReadMarks::default();
        let turn = marks.wait(Id(1), Id(10)).unwrap();
        assert_eq!(marks.wait(Id(1), Id(11)), None);
        assert_eq!(marks.wait(Id(1), Id(12)), None);
        // Another channel has its own.
        let other = marks.wait(Id(2), Id(20)).unwrap();
        assert_eq!(marks.take(Id(1), turn), Some(Id(12)));
        assert_eq!(marks.take(Id(1), turn), None);
        assert_eq!(marks.take(Id(2), other), Some(Id(20)));
        // What is read afterwards is a new mark.
        let turn = marks.wait(Id(1), Id(13)).unwrap();
        // Closing the app: that one goes at once, and only once.
        assert_eq!(marks.take_all(), [(Id(1), Id(13))]);
        assert_eq!(marks.take(Id(1), turn), None);
    }

    #[test]
    fn marked_unread_meanwhile_the_channel_stays_unread() {
        let marks = ReadMarks::default();
        let turn = marks.wait(Id(1), Id(10)).unwrap();
        marks.let_go(Id(1));
        // Read again: the first wait doesn't send the second one's early.
        let again = marks.wait(Id(1), Id(9)).unwrap();
        assert_eq!(marks.take(Id(1), turn), None);
        assert_eq!(marks.take(Id(1), again), Some(Id(9)));
    }

    #[test]
    fn toggling_back_and_forth_sends_the_first_and_the_last() {
        let (mut t, start) = (VoiceToggles::default(), Instant::now());
        let after = |ms| start + Duration::from_millis(ms);
        assert!(t.send_now(start));
        assert_eq!(t.deadline(), None);
        for ms in [100, 200, 300] {
            assert!(!t.send_now(after(ms)));
        }
        assert_eq!(t.deadline(), Some(after(750)));
        assert!(t.send_now(after(750)));
        assert_eq!(t.deadline(), None);
        // Alone again later: at once.
        assert!(t.send_now(after(5000)));
    }

    #[test]
    fn a_name_being_typed_is_searched_once() {
        let (mut s, start) = (MemberSearch::default(), Instant::now());
        let after = |ms| start + Duration::from_millis(ms);
        let what = |q: &str| (Id(1), q.to_string());
        // "c", "cl", "cli" 100 ms apart: each gives way to the next.
        assert_eq!(s.at(what("c"), start), Some(after(200)));
        assert_eq!(s.at(what("cl"), after(100)), Some(after(300)));
        assert_eq!(s.at(what("cli"), after(200)), Some(after(400)));
        // A pause, then one more letter and back again: "cli" went already.
        assert_eq!(s.at(what("clip"), after(1000)), Some(after(1200)));
        assert_eq!(s.at(what("cli"), after(1300)), None);
        // Close to the last one that went, the next keeps its distance.
        assert_eq!(s.at(what("x"), after(1400)), Some(after(1950)));
        // A minute later the same one may go again.
        assert!(s.at(what("cli"), after(61_000)).is_some());
    }
}
