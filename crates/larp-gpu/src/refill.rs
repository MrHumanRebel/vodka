//! Bounded upload heap growth, adapted from otormund's vodka #677 (a25f70de7d).
//! Keep the existing arena coordinator separate: making an arena can enter this one.

use std::sync::{Condvar, Mutex};
use std::thread::{self, ThreadId};
use std::time::Duration;

pub(super) struct Refill {
    owner: Mutex<Option<ThreadId>>,
    done: Condvar,
}

impl Refill {
    pub(super) const fn new() -> Self {
        Self {
            owner: Mutex::new(None),
            done: Condvar::new(),
        }
    }

    /// Only an outer None means a miss. Drop the pool lock before returning
    /// from `take`, and publish the new heap and first reservation in `grow`.
    pub(super) fn get_or_grow<T>(
        &self,
        limit: Duration,
        mut take: impl FnMut() -> Option<Option<T>>,
        grow: impl FnOnce() -> Option<T>,
    ) -> Option<T> {
        if let Some(result) = take() {
            return result;
        }
        let permit = self.begin(limit);
        // Recheck even after a timeout: a piece may have been returned.
        if let Some(result) = take() {
            return result;
        }
        // A timeout or driver callback uses the caller's committed-buffer
        // fallback. Never race another full heap or change its failure state.
        let _owner = permit?;
        grow()
    }

    pub(super) fn begin(&self, limit: Duration) -> Option<Permit<'_>> {
        let me = thread::current().id();
        let owner = self.owner.lock().unwrap_or_else(|e| e.into_inner());
        if *owner == Some(me) {
            return None;
        }
        let (mut owner, _) = self
            .done
            .wait_timeout_while(owner, limit, |o| o.is_some())
            .unwrap_or_else(|e| e.into_inner());
        if owner.is_some() {
            return None;
        }
        *owner = Some(me);
        Some(Permit(self))
    }
}

pub(super) struct Permit<'a>(&'a Refill);

impl Drop for Permit<'_> {
    fn drop(&mut self) {
        *self.0.owner.lock().unwrap_or_else(|e| e.into_inner()) = None;
        self.0.done.notify_one();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
    use std::sync::{Barrier, mpsc};

    const LIMIT: Duration = Duration::from_secs(2);

    #[test]
    fn simultaneous_misses_reuse_the_first_heap() {
        const N: usize = 8;
        let missed = Barrier::new(N);
        let refill = Refill::new();
        let pieces = Mutex::new(Vec::new());
        let allocations = AtomicUsize::new(0);
        let mut offsets = thread::scope(|scope| {
            let workers: Vec<_> = (0..N)
                .map(|_| {
                    scope.spawn(|| {
                        let mut first = true;
                        refill
                            .get_or_grow(
                                LIMIT,
                                || {
                                    let piece = pieces.lock().unwrap().pop();
                                    if first {
                                        first = false;
                                        missed.wait();
                                    }
                                    piece.map(Some)
                                },
                                || {
                                    allocations.fetch_add(1, Relaxed);
                                    // The creator reserves offset zero before publishing the rest.
                                    pieces.lock().unwrap().extend(1..N);
                                    Some(0)
                                },
                            )
                            .unwrap()
                    })
                })
                .collect();
            workers
                .into_iter()
                .map(|w| w.join().unwrap())
                .collect::<Vec<_>>()
        });
        assert_eq!(allocations.load(Relaxed), 1);
        offsets.sort_unstable();
        assert_eq!(offsets, (0..N).collect::<Vec<_>>());
    }

    #[test]
    fn timeout_rechecks_space_and_preserves_the_original_owner() {
        let refill = Refill::new();
        let owner = refill.begin(Duration::ZERO).unwrap();
        thread::scope(|scope| {
            scope
                .spawn(|| {
                    let never = || panic!("unexpected second allocation");
                    assert_eq!(
                        refill.get_or_grow(Duration::ZERO, || Some(Some(5)), never),
                        Some(5)
                    );
                    let mut attempts = [None, Some(Some(7))].into_iter();
                    assert_eq!(
                        refill.get_or_grow(Duration::ZERO, || attempts.next().unwrap(), never),
                        Some(7)
                    );
                    assert_eq!(refill.get_or_grow(Duration::ZERO, || None, never), None);
                    assert!(refill.begin(Duration::ZERO).is_none());
                })
                .join()
                .unwrap();
        });
        drop(owner);
        assert_eq!(
            refill.get_or_grow(Duration::ZERO, || None, || Some(9)),
            Some(9)
        );
    }

    #[test]
    fn reentry_and_refusal_do_not_start_another_growth() {
        let refill = Refill::new();
        let made = refill.get_or_grow(
            LIMIT,
            || None,
            || {
                let nested = refill.get_or_grow(LIMIT, || None, || panic!("recursive growth"));
                assert_eq!(nested, None::<usize>);
                assert!(refill.begin(Duration::ZERO).is_none());
                Some(3)
            },
        );
        assert_eq!(made, Some(3));
        assert_eq!(
            refill.get_or_grow(LIMIT, || Some(None), || panic!("refused")),
            None::<usize>
        );
    }

    #[test]
    fn failed_growth_releases_the_next_request() {
        let refill = Refill::new();
        let (tx, rx) = mpsc::channel();
        thread::scope(|scope| {
            let mut next = None;
            let failed = refill.get_or_grow(
                LIMIT,
                || None,
                || {
                    let gate = &refill;
                    next = Some(scope.spawn(move || {
                        gate.get_or_grow(
                            LIMIT,
                            || {
                                tx.send(()).unwrap();
                                None
                            },
                            || Some(1),
                        )
                    }));
                    rx.recv_timeout(LIMIT).unwrap();
                    None::<usize>
                },
            );
            assert_eq!(failed, None);
            assert_eq!(next.unwrap().join().unwrap(), Some(1));
        });
    }
}
