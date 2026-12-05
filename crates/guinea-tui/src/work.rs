//! Shared admission for CPU-heavy preview/search work, across all tabs.
use std::sync::{
    OnceLock,
    atomic::{AtomicUsize, Ordering},
    mpsc::{self, SyncSender},
};
static ACTIVE: AtomicUsize = AtomicUsize::new(0);
pub struct Permit;
impl Permit {
    pub fn acquire() -> Option<Self> {
        // Construct the permit only after the increment: dropping an unused
        // `Permit` would decrement the counter.
        if increment_below(&ACTIVE, 2) {
            Some(Self)
        } else {
            None
        }
    }
}

/// Atomically increments `counter` if it is below `limit`; returns whether it
/// did. A compare-exchange loop works on every supported toolchain (the
/// `fetch_update` name is deprecated from Rust 1.99, `try_update` is newer
/// than the 1.98 minimum).
pub fn increment_below(counter: &AtomicUsize, limit: usize) -> bool {
    let mut current = counter.load(Ordering::Acquire);
    while current < limit {
        match counter.compare_exchange_weak(
            current,
            current + 1,
            Ordering::AcqRel,
            Ordering::Acquire,
        ) {
            Ok(_) => return true,
            Err(actual) => current = actual,
        }
    }
    false
}
impl Drop for Permit {
    fn drop(&mut self) {
        ACTIVE.fetch_sub(1, Ordering::Release);
    }
}

type Garbage = Box<dyn std::any::Any + Send>;
static RECLAIM: OnceLock<SyncSender<Garbage>> = OnceLock::new();
/// Evict large cached rows on a bounded consumer. On overload the caller keeps
/// ownership and retries, rather than creating threads or blocking the input.
pub fn reclaim<T: Send + 'static>(item: T) -> Result<(), T> {
    let tx = RECLAIM.get_or_init(|| {
        let (tx, rx) = mpsc::sync_channel::<Garbage>(8);
        std::thread::spawn(move || {
            for item in rx {
                drop(item);
            }
        });
        tx
    });
    tx.try_send(Box::new(item)).map_err(|e| {
        let item = match e {
            mpsc::TrySendError::Full(item) | mpsc::TrySendError::Disconnected(item) => item,
        };
        match item.downcast::<T>() {
            Ok(item) => *item,
            Err(_) => unreachable!("original cache type"),
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn increment_below_stops_at_the_limit() {
        let counter = AtomicUsize::new(0);
        assert!(increment_below(&counter, 2));
        assert!(increment_below(&counter, 2));
        assert!(!increment_below(&counter, 2));
        assert_eq!(counter.load(Ordering::Acquire), 2);
    }
}
