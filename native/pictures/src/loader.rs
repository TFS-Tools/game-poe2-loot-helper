//! Loads the pictures of the character page in the background and keeps them in memory.
use crate::art::ArtTables;
use crate::bundle::GameFiles;
use crate::{dds, find_game_dir, Picture, PictureRequest, Result};
use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

const RETRY: Duration = Duration::from_secs(60);
/// The pause doubles after each failure, up to 30 times the first one.
const MAX_PAUSE: u32 = 30;

#[derive(Default)]
struct Loaded {
    pictures: HashMap<String, Picture>,
    /// Keys that could not be read this time (unlike those the game has no picture for).
    failed: Vec<String>,
}

/// Item and gem pictures from the installed game. Only those on the character page are kept.
pub struct GamePictures {
    shared: Arc<Shared>,
}

#[derive(Default)]
struct Shared {
    state: Mutex<State>,
    /// `wanted` or `stopped` has changed.
    wake: Condvar,
}

#[derive(Default)]
struct State {
    wanted: Vec<PictureRequest>,
    /// None = the game has no picture for this key.
    known: HashMap<String, Option<Arc<Picture>>>,
    stopped: bool,
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// An error once the pictures are no longer needed: ends a running read.
    fn check(&self) -> Result<()> {
        if self.lock().stopped { Err("stopped".into()) } else { Ok(()) }
    }
}

impl GamePictures {
    /// `on_change` is called on the background thread when there are new pictures.
    pub fn new(log: impl Fn(&str) + Send + Sync + 'static, on_change: impl Fn() + Send + Sync + 'static) -> Self {
        let log = Arc::new(log);
        let read_log = log.clone();
        let read = move |items: &[PictureRequest], shared: &Shared| {
            let dir = find_game_dir().ok_or("no Path of Exile 2 installation was found")?;
            read_pictures(&dir, items, || shared.check(), &*read_log)
        };
        Self::start(read, move |line| log(line), on_change, RETRY)
    }

    fn start(
        read: impl Fn(&[PictureRequest], &Shared) -> Result<Loaded> + Send + 'static,
        log: impl Fn(&str) + Send + 'static,
        on_change: impl Fn() + Send + 'static,
        retry: Duration,
    ) -> Self {
        let shared = Arc::new(Shared::default());
        let own = shared.clone();
        std::thread::spawn(move || run(&own, read, log, on_change, retry));
        GamePictures { shared }
    }

    /// Sets what is on the page: drops all other pictures and reads the missing ones in the background.
    pub fn show(&self, wanted: Vec<PictureRequest>) {
        let mut state = self.shared.lock();
        state.known.retain(|key, _| wanted.iter().any(|w| w.key == *key));
        state.wanted = wanted;
        self.shared.wake.notify_one();
    }

    /// The picture, if it has been read and the game has one.
    pub fn get(&self, key: &str) -> Option<Arc<Picture>> {
        self.shared.lock().known.get(key)?.clone()
    }
}

/// Ends the thread; a running read stops at its next step.
impl Drop for GamePictures {
    fn drop(&mut self) {
        self.shared.lock().stopped = true;
        self.shared.wake.notify_one();
    }
}

fn run(shared: &Shared, read: impl Fn(&[PictureRequest], &Shared) -> Result<Loaded>, log: impl Fn(&str), on_change: impl Fn(), retry: Duration) {
    let mut failures = 0;
    let mut state = shared.lock();
    while !state.stopped {
        let items: Vec<_> = state.wanted.iter().filter(|w| !state.known.contains_key(&w.key)).cloned().collect();
        if items.is_empty() {
            state = shared.wake.wait(state).unwrap_or_else(PoisonError::into_inner);
            continue;
        }
        drop(state);
        let result = read(&items, shared);
        state = shared.lock();
        if state.stopped {
            return;
        }
        let failed = match result {
            Ok(mut loaded) => {
                let changed = !loaded.pictures.is_empty();
                // The page can have changed during the read.
                for PictureRequest { key, .. } in items {
                    if !loaded.failed.contains(&key) && state.wanted.iter().any(|w| w.key == key) {
                        let picture = loaded.pictures.remove(&key).map(Arc::new);
                        state.known.insert(key, picture);
                    }
                }
                if changed {
                    drop(state);
                    on_change();
                    state = shared.lock();
                }
                !loaded.failed.is_empty()
            }
            Err(e) => {
                log(&format!("pictures not available: {e}"));
                true
            }
        };
        if failed {
            let pause = retry * 2u32.saturating_pow(failures).min(MAX_PAUSE);
            failures += 1;
            state = shared.wake.wait_timeout_while(state, pause, |s| !s.stopped).unwrap_or_else(PoisonError::into_inner).0;
        } else {
            failures = 0;
        }
    }
}

/// Reads pictures from the game files. The index and the tables need much memory, so they are only kept for this one call.
fn read_pictures(dir: &Path, items: &[PictureRequest], check: impl Fn() -> Result<()>, log: &impl Fn(&str)) -> Result<Loaded> {
    let started = Instant::now();
    let mut game = GameFiles::open(dir)?;
    let art = ArtTables::read(&mut game, &check)?;
    let mut loaded = Loaded::default();
    let mut errors = Vec::new();
    for item in items {
        check()?;
        let Some(path) = art.choose(item, |p| game.exists(p)) else { continue };
        match game.read(path).and_then(|data| dds::decode(&data, path)) {
            Ok(picture) => {
                loaded.pictures.insert(item.key.clone(), picture);
            }
            Err(e) => {
                loaded.failed.push(item.key.clone());
                errors.push(e);
            }
        }
    }
    log(&format!("pictures: {} of {} read from the game in {} ms", loaded.pictures.len(), items.len(), started.elapsed().as_millis()));
    errors.iter().for_each(|e| log(&format!("picture: {e}")));
    Ok(loaded)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc::{channel, Receiver};

    const LONG: Duration = Duration::from_secs(10);
    const PAUSE: Duration = Duration::from_millis(150);

    fn want(keys: &[&str]) -> Vec<PictureRequest> {
        keys.iter().map(|k| PictureRequest { key: k.to_string(), base: Some("Heavy Belt".into()), ..Default::default() }).collect()
    }

    /// All wanted pictures are there; `width` tells them apart.
    fn all(items: &[PictureRequest]) -> Loaded {
        let picture = |i: &PictureRequest| (i.key.clone(), Picture { width: u32::from(i.key.as_bytes()[0]), height: 1, rgba: Vec::new() });
        Loaded { pictures: items.iter().map(picture).collect(), failed: Vec::new() }
    }

    /// Pictures with the given reader; the receivers get the keys of each read and one message per change.
    fn start(read: impl Fn(&[PictureRequest], &Shared) -> Result<Loaded> + Send + 'static) -> (GamePictures, Receiver<Vec<String>>, Receiver<()>) {
        let (read_tx, reads) = channel();
        let (change_tx, changes) = channel();
        let read = move |items: &[PictureRequest], shared: &Shared| {
            let _ = read_tx.send(items.iter().map(|i| i.key.clone()).collect());
            read(items, shared)
        };
        let p = GamePictures::start(read, |_| {}, move || change_tx.send(()).unwrap_or_default(), PAUSE);
        (p, reads, changes)
    }

    fn known(p: &GamePictures) -> String {
        ["A", "B"].into_iter().filter(|k| p.get(k).is_some_and(|x| x.width == u32::from(k.as_bytes()[0]))).collect()
    }

    #[test]
    fn reads_each_picture_once_also_if_the_game_has_none_for_it() {
        let (p, reads, changes) = start(|items, _| Ok(all(&items[..1])));
        p.show(want(&["A", "B"]));
        changes.recv_timeout(LONG).unwrap();
        p.show(want(&["A", "B"]));
        assert_eq!(reads.recv_timeout(LONG).unwrap(), ["A", "B"]);
        assert!(reads.recv_timeout(PAUSE * 2).is_err());
        assert!(changes.try_recv().is_err());
        assert_eq!(known(&p), "A");
    }

    #[test]
    fn also_reads_what_was_requested_while_a_read_was_running() {
        let (go, wait) = channel();
        let (p, reads, changes) = start(move |items, _| {
            wait.recv_timeout(LONG).unwrap();
            Ok(all(items))
        });
        p.show(want(&["A"]));
        assert_eq!(reads.recv_timeout(LONG).unwrap(), ["A"]);
        p.show(want(&["A", "B"]));
        go.send(()).unwrap();
        go.send(()).unwrap();
        assert_eq!(reads.recv_timeout(LONG).unwrap(), ["B"]);
        changes.recv_timeout(LONG).unwrap();
        changes.recv_timeout(LONG).unwrap();
        assert_eq!(known(&p), "AB");
    }

    #[test]
    fn forgets_pictures_that_are_no_longer_shown() {
        let (p, _reads, changes) = start(|items, _| Ok(all(items)));
        p.show(want(&["A", "B"]));
        changes.recv_timeout(LONG).unwrap();
        assert_eq!(known(&p), "AB");
        p.show(want(&["B"]));
        assert_eq!(known(&p), "B");
    }

    #[test]
    fn tries_again_by_itself_after_a_failure_with_growing_pauses() {
        let (p, reads, changes) = start(|_, _| Err("locked".into()));
        p.show(want(&["A"]));
        reads.recv_timeout(LONG).unwrap();
        let mut last = Instant::now();
        p.show(want(&["A"])); // does not shorten the pause
        for factor in [1, 2, 4] {
            reads.recv_timeout(LONG).unwrap();
            let pause = last.elapsed();
            last = Instant::now();
            // A little less is possible: the read before was noticed late.
            assert!(pause >= PAUSE * factor * 9 / 10, "{pause:?} for {factor}");
        }
        assert!(changes.try_recv().is_err());
        drop(p);
        // The thread ends at once, not after its pause, and with it the sender.
        assert_eq!(reads.recv_timeout(PAUSE * 4), Err(std::sync::mpsc::RecvTimeoutError::Disconnected));
    }

    #[test]
    fn shows_the_rest_and_retries_a_single_picture_that_could_not_be_read() {
        let (p, reads, changes) = start(|items, _| {
            let ok = if items.len() == 2 { &items[..1] } else { items };
            Ok(Loaded { failed: items[ok.len()..].iter().map(|i| i.key.clone()).collect(), ..all(ok) })
        });
        p.show(want(&["A", "B"]));
        changes.recv_timeout(LONG).unwrap();
        assert_eq!(known(&p), "A");
        changes.recv_timeout(LONG).unwrap();
        assert_eq!(known(&p), "AB");
        assert_eq!(reads.iter().take(2).collect::<Vec<_>>(), [vec!["A", "B"], vec!["B"]]);
    }

    #[test]
    fn stops_a_running_read_and_ignores_its_result() {
        let (p, reads, changes) = start(|items, shared| {
            while shared.check().is_ok() {
                std::thread::yield_now();
            }
            Ok(all(items))
        });
        p.show(want(&["A"]));
        reads.recv_timeout(LONG).unwrap();
        drop(p);
        assert_eq!(changes.recv_timeout(LONG), Err(std::sync::mpsc::RecvTimeoutError::Disconnected));
    }
}
