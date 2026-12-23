//! A single bounded recovery worker. The UI captures shared roots, never bytes.
use crate::app::Tab;
use guinea_core::TextBuffer;
use guinea_io::recovery::{Checkpoint, Recovered, Store};
use std::{
    path::PathBuf,
    sync::mpsc::{self, Receiver, SyncSender},
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

enum Request {
    Checkpoint {
        drafts: Vec<Checkpoint>,
        open: Vec<u64>,
    },
    Stop {
        discard_recovered: bool,
    },
    /// Hot exit: write every dirty draft and stop without discarding.
    Keep {
        drafts: Vec<Checkpoint>,
        open: Vec<u64>,
        /// The first load was not shown yet: its drafts stay where they are.
        unseen: bool,
    },
}
pub enum Outcome {
    Loaded(Vec<Recovered>, Vec<String>),
    /// Where each unsaved document's draft is now.
    Saved(Vec<(u64, PathBuf)>),
    Error(String),
}
enum Reply {
    /// The folder of this editor's own drafts; the first load follows.
    Opened(PathBuf),
    Outcome(Outcome),
    Stopped(Result<(), String>),
    Kept(Result<Vec<(u64, PathBuf)>, String>),
}
type Key = (
    u64,
    u64,
    bool,
    guinea_core::TextEncoding,
    bool,
    Option<PathBuf>,
);

/// Drafts up to this size are checkpointed at most once a second.
const SMALL_DRAFT: u64 = 1024 * 1024;
/// At this size (the largest draft the store accepts) the interval reaches
/// its maximum.
const LARGE_DRAFT: u64 = guinea_io::recovery::MAX_DRAFT_BYTES;
const MIN_INTERVAL: Duration = Duration::from_secs(1);
const MAX_INTERVAL: Duration = Duration::from_secs(30);

/// Shortest time between two checkpoints that rewrite `bytes` of drafts.
/// Every checkpoint rewrites, hashes and syncs each changed draft in full, so
/// a large document edited continuously used to be written once a second
/// (64 MiB: about 4 GB a minute, each new file scanned again by antivirus
/// software). The interval grows linearly from 1 s at 1 MiB to 30 s at
/// 64 MiB; small drafts keep the one-second window.
pub(crate) fn checkpoint_interval(bytes: u64) -> Duration {
    if bytes <= SMALL_DRAFT {
        return MIN_INTERVAL;
    }
    let span = (LARGE_DRAFT - SMALL_DRAFT) as f64;
    let share = ((bytes.min(LARGE_DRAFT) - SMALL_DRAFT) as f64 / span).clamp(0.0, 1.0);
    MIN_INTERVAL + (MAX_INTERVAL - MIN_INTERVAL).mul_f64(share)
}
pub struct Recovery {
    sender: Option<SyncSender<Request>>,
    receiver: Option<Receiver<Reply>>,
    worker: Option<JoinHandle<()>>,
    loaded: bool,
    pending: bool,
    last: Instant,
    key: Vec<Key>,
    /// Folder of this editor's own drafts, once known.
    pub folder: Option<PathBuf>,
    pub enabled: bool,
    pub failed: bool,
}
impl Default for Recovery {
    fn default() -> Self {
        Self {
            sender: None,
            receiver: None,
            worker: None,
            loaded: false,
            pending: false,
            last: Instant::now(),
            key: Vec::new(),
            folder: None,
            enabled: false,
            failed: false,
        }
    }
}
fn directory(preferences: Option<PathBuf>) -> Option<PathBuf> {
    if let Some(path) = std::env::var_os("GUINEANOTE_RECOVERY_DIR") {
        return Some(path.into());
    }
    // Explicit preferences roots (including PTY fixtures) stay self-contained.
    if std::env::var_os("GUINEANOTE_PREFERENCES").is_some() {
        return preferences.and_then(|p| p.parent().map(|p| p.join("recovery")));
    }
    #[cfg(windows)]
    let base = std::env::var_os("LOCALAPPDATA").map(PathBuf::from);
    #[cfg(not(windows))]
    let base = std::env::var_os("XDG_STATE_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|p| PathBuf::from(p).join(".local/state")));
    base.map(|p| p.join("GuineaNote/recovery"))
}
impl Recovery {
    pub fn start(preferences: Option<PathBuf>, enabled: bool) -> Self {
        if !enabled {
            return Self::default();
        }
        Self::start_at(directory(preferences))
    }
    /// Starts the worker on an explicit store directory.
    pub(crate) fn start_at(path: Option<PathBuf>) -> Self {
        let (tx, rx) = mpsc::sync_channel::<Request>(1);
        let (reply, receiver) = mpsc::sync_channel(4);
        let worker = thread::spawn(move || {
            let load = crate::trace::span("recovery_load");
            let opened = path
                .ok_or_else(|| std::io::Error::other("No private recovery directory available"))
                .and_then(|path| Store::open(&path));
            let (mut store, recovered, warnings) = match opened {
                Ok(result) => result,
                Err(error) => {
                    let _ = reply.send(Reply::Outcome(Outcome::Error(error.to_string())));
                    return;
                }
            };
            drop(load);
            if reply
                .send(Reply::Opened(store.folder().to_path_buf()))
                .and_then(|()| reply.send(Reply::Outcome(Outcome::Loaded(recovered, warnings))))
                .is_err()
            {
                return;
            }
            while let Ok(request) = rx.recv() {
                match request {
                    Request::Checkpoint { drafts, open } => {
                        let _span = crate::trace::span("recovery_checkpoint");
                        let outcome = match store.checkpoint(drafts, &open) {
                            Ok(()) => Outcome::Saved(store.drafts()),
                            Err(error) => Outcome::Error(error.to_string()),
                        };
                        if reply.send(Reply::Outcome(outcome)).is_err() {
                            break;
                        }
                    }
                    Request::Keep {
                        drafts,
                        open,
                        unseen,
                    } => {
                        let _span = crate::trace::span("recovery_keep");
                        let kept = store.keep(drafts, &open, unseen).map_err(|e| e.to_string());
                        let done = kept.is_ok();
                        if reply.send(Reply::Kept(kept)).is_err() || done {
                            break;
                        }
                    }
                    Request::Stop { discard_recovered } => {
                        let _span = crate::trace::span("recovery_discard");
                        let _ = reply.send(Reply::Stopped(
                            store.discard(discard_recovered).map_err(|e| e.to_string()),
                        ));
                        break;
                    }
                }
            }
            // Disconnect/panic preserves checkpoints. Only explicit Stop discards.
        });
        Self {
            sender: Some(tx),
            receiver: Some(receiver),
            worker: Some(worker),
            pending: true,
            last: Instant::now() - Duration::from_secs(2),
            enabled: true,
            ..Self::default()
        }
    }
    pub fn busy(&self) -> bool {
        self.pending
    }
    pub fn poll(&mut self) -> Option<Outcome> {
        let result = match self.receiver.as_ref()?.try_recv() {
            Ok(Reply::Opened(folder)) => {
                self.folder = Some(folder);
                return None;
            }
            Ok(Reply::Outcome(outcome)) => Some(outcome),
            Ok(Reply::Stopped(_) | Reply::Kept(_)) => None,
            Err(mpsc::TryRecvError::Empty) => return None,
            Err(mpsc::TryRecvError::Disconnected) => {
                self.sender.take()?;
                Some(Outcome::Error(
                    "Recovery worker stopped; save your changes".into(),
                ))
            }
        };
        self.pending = false;
        if let Some(outcome) = &result {
            if matches!(outcome, Outcome::Loaded(..)) {
                self.loaded = true;
            }
            self.failed = matches!(outcome, Outcome::Error(_));
            if self.failed {
                self.key.clear();
            }
        }
        result
    }
    pub fn checkpoint(&mut self, tabs: &[Tab]) {
        if !self.enabled || self.pending || self.last.elapsed() < MIN_INTERVAL {
            return;
        }
        let sources = tabs
            .iter()
            .filter(|t| t.review_source.is_none())
            .collect::<Vec<_>>();
        let key = sources
            .iter()
            .map(|t| {
                (
                    t.document.id,
                    t.document.revision(),
                    t.document.bom,
                    t.document.encoding,
                    t.document.is_dirty(),
                    t.document.path.clone(),
                )
            })
            .collect::<Vec<_>>();
        if key == self.key {
            return;
        }
        // Only dirty documents that changed since the last checkpoint are
        // rewritten; the store skips the others.
        let changed: u64 = sources
            .iter()
            .zip(&key)
            .filter(|(tab, entry)| tab.document.is_dirty() && !self.key.contains(entry))
            .map(|(tab, _)| tab.document.buffer().len_bytes() as u64)
            .sum();
        if self.last.elapsed() < checkpoint_interval(changed) {
            return;
        }
        let Some(sender) = &self.sender else {
            return;
        };
        let open = sources.iter().map(|t| t.document.id).collect();
        let drafts = sources
            .iter()
            .filter(|t| t.document.is_dirty())
            .map(|t| Checkpoint::capture(&t.document))
            .collect();
        if sender
            .try_send(Request::Checkpoint { drafts, open })
            .is_ok()
        {
            self.key = key;
            self.pending = true;
            self.last = Instant::now();
        }
    }
    /// Hot exit: synchronously writes every unsaved (non-review) tab as a
    /// draft and stops the worker without discarding, so the drafts reopen on
    /// the next launch. Returns each document id with its draft file. On an
    /// error nothing is stopped: crash recovery keeps running.
    pub fn keep(&mut self, tabs: &[Tab]) -> Result<Vec<(u64, PathBuf)>, String> {
        if !self.enabled || self.failed {
            return Err("Recovery is unavailable".into());
        }
        let (Some(sender), Some(receiver)) = (&self.sender, &self.receiver) else {
            return Err("Recovery is unavailable".into());
        };
        let sources = tabs
            .iter()
            .filter(|t| t.review_source.is_none())
            .collect::<Vec<_>>();
        let open = sources.iter().map(|t| t.document.id).collect();
        let drafts = sources
            .iter()
            .filter(|t| t.document.is_dirty())
            .map(|t| Checkpoint::capture(&t.document))
            .collect();
        sender
            .send(Request::Keep {
                drafts,
                open,
                unseen: !self.loaded,
            })
            .map_err(|_| "Recovery worker stopped".to_string())?;
        loop {
            match receiver.recv() {
                Ok(Reply::Kept(Ok(kept))) => {
                    self.sender = None;
                    self.pending = false;
                    if let Some(worker) = self.worker.take() {
                        worker.join().map_err(|_| "Recovery worker panicked")?;
                    }
                    return Ok(kept);
                }
                Ok(Reply::Kept(Err(error))) => {
                    self.pending = false;
                    self.key.clear();
                    return Err(error);
                }
                // An earlier checkpoint's answer (or the first load) arriving
                // now changes nothing: drafts not shown yet stay on disk
                // (`unseen`), where the session goes on naming them.
                Ok(_) => continue,
                Err(_) => {
                    self.sender = None;
                    return Err("Recovery worker stopped".into());
                }
            }
        }
    }
    /// Ends like a killed process: nothing is discarded, the locks go.
    #[cfg(test)]
    pub fn abandon(&mut self) {
        self.sender = None;
        self.receiver = None;
        if let Some(worker) = self.worker.take() {
            worker.join().unwrap();
        }
    }
    pub fn finish(&mut self) -> Result<(), String> {
        if let Some(sender) = self.sender.take()
            && sender
                .send(Request::Stop {
                    discard_recovered: self.loaded,
                })
                .is_ok()
            && let Some(receiver) = &self.receiver
        {
            while let Ok(reply) = receiver.recv() {
                if let Reply::Stopped(result) = reply {
                    result?;
                    break;
                }
            }
        }
        if let Some(worker) = self.worker.take() {
            worker.join().map_err(|_| "Recovery worker panicked")?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn checkpoint_interval_grows_with_the_bytes_rewritten() {
        const MIB: u64 = 1024 * 1024;
        assert_eq!(checkpoint_interval(0), Duration::from_secs(1));
        assert_eq!(checkpoint_interval(MIB), Duration::from_secs(1));
        let ten = checkpoint_interval(10 * MIB);
        assert!(
            ten > Duration::from_secs(4) && ten < Duration::from_secs(6),
            "{ten:?}"
        );
        assert_eq!(checkpoint_interval(64 * MIB), Duration::from_secs(30));
        // Larger drafts are refused by the store; the interval stays capped.
        assert_eq!(checkpoint_interval(u64::MAX), Duration::from_secs(30));
        let mut previous = Duration::ZERO;
        for mib in 0..=64 {
            let interval = checkpoint_interval(mib * MIB);
            assert!(interval >= previous);
            previous = interval;
        }
    }
}
