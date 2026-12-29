//! Linux: one Crepuscolo at a time. A second launch brings the first one's
//! window up and leaves (two clients on one account fight over calls, the log
//! and the saved settings).
//!
//! The running one holds a lock in the session's private runtime folder (the
//! system lets go of it however the program ends) and listens on a socket
//! beside it. A restart starts the new program before the old one has gone: that
//! one is told to wait for the place instead ([`TAKE_OVER`]).

use std::fs::File;
use std::io::{Read, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// Set for a program started to replace the one that starts it.
pub const TAKE_OVER: &str = "CREPUSCOLO_TAKE_OVER";

/// How long a replacement waits for the old one to close.
const PATIENCE: Duration = Duration::from_secs(15);

/// How long the running one may take to answer.
const ANSWER: Duration = Duration::from_secs(3);

/// The place of the one running Crepuscolo.
pub struct Place {
    listener: UnixListener,
    /// Locked for as long as it's open.
    _lock: File,
}

fn socket() -> Option<PathBuf> {
    let dir = PathBuf::from(std::env::var_os("XDG_RUNTIME_DIR")?);
    dir.is_absolute().then(|| dir.join("crepuscolo.sock"))
}

/// Take the place. False: another Crepuscolo has it, and shows itself now.
/// (Where there's no runtime folder, everyone may run.)
pub fn claim() -> bool {
    let wait = std::env::var_os(TAKE_OVER).is_some();
    std::env::remove_var(TAKE_OVER);
    let Some(path) = socket() else { return true };
    match claim_at(&path, if wait { PATIENCE } else { Duration::ZERO }) {
        Ok(place) => {
            if let (Some(place), Ok(mut slot)) = (place, PLACE.lock()) {
                *slot = Some(place);
            }
            true
        }
        Err(Taken) => false,
    }
}

static PLACE: std::sync::Mutex<Option<Place>> = std::sync::Mutex::new(None);

/// Another one is running (and was asked to show itself).
#[derive(Debug)]
struct Taken;

/// `Ok(None)`: the place can't be kept here (no permission…): run without it.
fn claim_at(path: &Path, patience: Duration) -> Result<Option<Place>, Taken> {
    let Ok(lock) = File::options().create(true).truncate(false).write(true).open(path.with_extension("lock")) else { return Ok(None) };
    let deadline = Instant::now() + patience;
    loop {
        match lock.try_lock() {
            Ok(()) => {
                // (One that crashed leaves its socket behind.)
                let _ = std::fs::remove_file(path);
                return Ok(UnixListener::bind(path).ok().map(|listener| Place { listener, _lock: lock }));
            }
            Err(std::fs::TryLockError::Error(_)) => return Ok(None),
            Err(std::fs::TryLockError::WouldBlock) if patience.is_zero() => {
                show_running(path);
                return Err(Taken);
            }
            // The one being replaced won't go: go on beside it.
            Err(_) if Instant::now() >= deadline => return Ok(None),
            Err(_) => std::thread::sleep(Duration::from_millis(50)),
        }
    }
}

/// Ask the running one to show its window, and wait until it has heard.
fn show_running(path: &Path) {
    let deadline = Instant::now() + ANSWER;
    // (It may only just be starting.)
    while Instant::now() < deadline {
        if let Ok(mut s) = UnixStream::connect(path) {
            let _ = s.set_read_timeout(Some(ANSWER));
            if s.write_all(b"show").is_ok() && s.read(&mut [0; 2]).is_ok_and(|n| n > 0) {
                return;
            }
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// From now on, `show` is called whenever someone launches Crepuscolo again.
pub fn listen(show: impl Fn() + Send + 'static) {
    if let Some(place) = PLACE.lock().ok().and_then(|mut p| p.take()) {
        place.listen(show);
    }
}

impl Place {
    fn listen(self, show: impl Fn() + Send + 'static) {
        let _ = std::thread::Builder::new().name("crepuscolo-single".into()).spawn(move || {
            // (All of it: the lock goes when the place does.)
            let place = self;
            for mut stream in place.listener.incoming().flatten() {
                let _ = stream.set_read_timeout(Some(Duration::from_secs(1)));
                let mut asked = [0; 4];
                if stream.read_exact(&mut asked).is_ok() && &asked == b"show" {
                    show();
                    let _ = stream.write_all(b"ok");
                }
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;

    fn path(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("crepuscolo-single-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir.join("c.sock")
    }

    #[test]
    fn a_second_launch_shows_the_first() {
        let path = path("second");
        let first = claim_at(&path, Duration::ZERO).expect("free").expect("kept");
        let (tx, rx) = mpsc::channel();
        first.listen(move || {
            let _ = tx.send(());
        });
        assert!(claim_at(&path, Duration::ZERO).is_err(), "taken");
        rx.recv_timeout(Duration::from_secs(5)).expect("the first one hears of it");
        assert!(claim_at(&path, Duration::ZERO).is_err(), "still taken");
        rx.recv_timeout(Duration::from_secs(5)).expect("every time");
    }

    #[test]
    fn a_crash_leaves_the_place_free() {
        let path = path("crash");
        // The socket file of a program that is gone: nobody listens on it.
        drop(UnixListener::bind(&path).unwrap());
        assert!(path.exists());
        assert!(claim_at(&path, Duration::ZERO).expect("free").is_some());
    }

    #[test]
    fn a_restart_waits_for_the_old_one_and_doesnt_show_it() {
        let path = path("restart");
        let old = claim_at(&path, Duration::ZERO).unwrap().unwrap();
        let waited = std::thread::spawn({
            let path = path.clone();
            move || {
                let start = Instant::now();
                (claim_at(&path, Duration::from_secs(10)).expect("its turn").is_some(), start.elapsed())
            }
        });
        std::thread::sleep(Duration::from_millis(400));
        drop(old);
        let (kept, took) = waited.join().unwrap();
        assert!(kept && took >= Duration::from_millis(350) && took < Duration::from_secs(5), "{took:?}");
    }
}
