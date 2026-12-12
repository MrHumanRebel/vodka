//! One FIFO for synchronous access and accepted background commits.
//! The mutex protects admission and turn changes only, never disk I/O.

use std::collections::VecDeque;
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use super::xasync::{self, Background as Task};
use super::{HRESULT, S_OK};

struct Job {
    ticket: u64,
    // Publishes status and returns any work that can run title code.
    run: Box<dyn FnOnce(Turn<'_>) -> Option<Task> + Send>,
}

#[derive(Default)]
struct State {
    issued: u64,
    finished: u64,
    last_save: u64,
    deadline: Option<Instant>,
    pending: VecDeque<Job>,
    draining: bool,
}

pub(super) struct Order {
    state: Mutex<State>,
    changed: Condvar,
    // Host dispatch is never inline. Tests can inject launch failures.
    launch: fn(Task) -> Result<(), Task>,
}

impl Default for Order {
    fn default() -> Self {
        Self {
            state: Mutex::default(),
            changed: Condvar::new(),
            launch: xasync::background,
        }
    }
}

pub(super) struct Turn<'a>(&'a Order);

impl Order {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    #[cfg(test)]
    pub(super) fn admission_locked(&self) -> bool {
        matches!(
            self.state.try_lock(),
            Err(std::sync::TryLockError::WouldBlock)
        )
    }

    fn wait(&self, ticket: u64) -> Turn<'_> {
        let _ready = self
            .changed
            .wait_while(self.lock(), |s| s.finished != ticket)
            .unwrap_or_else(|e| e.into_inner());
        Turn(self)
    }

    pub(super) fn enter(&self) -> Turn<'_> {
        let mut state = self.lock();
        let ticket = state.issued;
        state.issued += 1;
        drop(state);
        self.wait(ticket)
    }

    /// Register under the ticket lock. As soon as registration publishes
    /// E_PENDING, cancellation may run a callback that reads or deletes.
    /// It cannot acquire a ticket ahead of this save. Registration itself
    /// must only register the call, never run a completion.
    pub(super) fn schedule<F>(
        self: &Arc<Self>,
        register: impl FnOnce() -> Result<F, HRESULT>,
        apply: impl FnOnce(Turn<'_>) -> HRESULT + Send + 'static,
    ) -> HRESULT
    where
        F: FnOnce(HRESULT) -> Option<Task> + Send + 'static,
    {
        let mut state = self.lock();
        let publish = match register() {
            Ok(publish) => publish,
            Err(hr) => return hr,
        };
        let start_drainer = || {
            let order = self.clone();
            (self.launch)(Box::new(move || order.drain()))
        };
        if state.deadline.is_some() || (!state.draining && start_drainer().is_err()) {
            // No ticket was issued. The block is registered, so report
            // failure through the exact call, even if it was already canceled.
            drop(state);
            if let Some(deliver) = publish(xasync::E_ABORT) {
                deliver();
            }
            return S_OK;
        }

        let ticket = state.issued;
        state.issued += 1;
        state.last_save = state.issued;
        state.draining = true;
        state.pending.push_back(Job {
            ticket,
            run: Box::new(move |turn| publish(apply(turn))),
        });
        S_OK
    }

    fn drain(&self) {
        let mut deferred = Vec::new();
        loop {
            let mut state = self.lock();
            let Some(job) = state.pending.pop_front() else {
                // Retire atomically with the empty check. The next submission
                // will start its own drainer even if a fallback blocks here.
                state.draining = false;
                break;
            };
            drop(state);
            if let Some(deliver) = (job.run)(self.wait(job.ticket))
                && let Err(deliver) = (self.launch)(deliver)
            {
                deferred.push(deliver);
            }
        }
        // Every result is published and the drainer has retired. A refused
        // callback can now wait for a later status or reenter the FIFO.
        for deliver in deferred {
            deliver();
        }
    }

    /// A later console handler may consume the signal and keep playing.
    /// Wait only for the saves accepted so far and leave admission open.
    pub(super) fn flush(&self, grace: Duration) -> bool {
        let state = self.lock();
        let through = state.last_save;
        let (state, _) = self.changed
            .wait_timeout_while(state, grace, |s| s.finished < through)
            .unwrap_or_else(|e| e.into_inner());
        state.finished >= through
    }

    /// Seal admission and wait only through the last accepted commit. Even
    /// concurrent or repeated exit paths share one absolute deadline.
    pub(super) fn shutdown(&self, grace: Duration) -> bool {
        let mut state = self.lock();
        let deadline = *state.deadline.get_or_insert_with(|| Instant::now() + grace);
        let (state, _) = self
            .changed
            .wait_timeout_while(
                state,
                deadline.saturating_duration_since(Instant::now()),
                |s| s.finished < s.last_save,
            )
            .unwrap_or_else(|e| e.into_inner());
        state.finished >= state.last_save
    }
}

impl Drop for Turn<'_> {
    fn drop(&mut self) {
        self.0.lock().finished += 1;
        self.0.changed.notify_all();
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::mpsc;

    use super::*;
    use crate::modules::xasync::{
        AsyncBlock, XAsyncGetStatus, XTaskQueueCloseHandle, XTaskQueueCreate, XTaskQueueTerminate,
    };
    use crate::modules::xgamesave::{
        Provider, Update, async_tests::block, legacy_tests::Fixture, read,
    };

    const TIMEOUT: Duration = Duration::from_secs(10);

    fn callback(f: impl FnOnce(HRESULT) + Send + 'static) -> impl FnOnce(HRESULT) -> Option<Task> {
        move |hr| -> Option<Task> { Some(Box::new(move || f(hr))) }
    }

    // Admit the real drainer, then refuse every delivery without losing it.
    fn launch_first(launches: &AtomicUsize, task: Task) -> Result<(), Task> {
        if launches.fetch_add(1, Ordering::Relaxed) == 0 {
            xasync::background(task)
        } else {
            Err(task)
        }
    }

    #[test]
    fn a_console_signal_waits_only_for_accepted_writes_and_does_not_seal_admission() {
        let order = Order::default();
        let turn = order.enter();
        assert!(order.flush(Duration::ZERO)); // no save pending
        order.lock().last_save = 1;
        assert!(!order.flush(Duration::ZERO));
        drop(turn);
        assert!(order.flush(Duration::ZERO));
        assert!(order.lock().deadline.is_none());
    }

    #[test]
    fn rejected_launch_completes_outside_the_lock_without_a_ticket() {
        let order = Arc::new(Order {
            launch: Err,
            ..Order::default()
        });
        let (send, received) = mpsc::channel();
        let check = order.clone();
        assert_eq!(
            order.schedule(
                || Ok(callback(move |hr| {
                    assert!(check.state.try_lock().is_ok());
                    send.send(hr).unwrap();
                })),
                |_| unreachable!(),
            ),
            S_OK
        );
        assert_eq!(received.recv_timeout(TIMEOUT).unwrap(), xasync::E_ABORT);
        assert_eq!(order.lock().issued, 0);
        let _reader = order.enter();
        assert!(order.shutdown(Duration::ZERO));
    }

    #[test]
    fn one_drainer_for_a_backlog_even_when_completion_launches_fail() {
        const COUNT: usize = 512;
        static LAUNCHES: AtomicUsize = AtomicUsize::new(0);
        let order = Arc::new(Order {
            launch: |task| launch_first(&LAUNCHES, task),
            ..Order::default()
        });
        let prior = order.enter();
        let (writes, written) = mpsc::channel();
        let (send, received) = mpsc::channel();
        for i in 0..COUNT {
            let writes = writes.clone();
            let send = send.clone();
            let check = order.clone();
            assert_eq!(
                order.schedule(
                    || Ok(move |hr| -> Option<Task> {
                        if i != 0 {
                            send.send((i, hr)).unwrap();
                            return None;
                        }
                        Some(Box::new(move || {
                            // The refused callback reenters behind every other save.
                            let _reader = check.enter();
                            send.send((i, hr)).unwrap();
                        }))
                    }),
                    move |_turn| {
                        writes.send(i).unwrap();
                        S_OK
                    },
                ),
                S_OK
            );
        }
        assert_eq!(LAUNCHES.load(Ordering::Relaxed), 1);
        assert!(written.try_recv().is_err());
        drop(prior);
        for i in 0..COUNT {
            assert_eq!(written.recv_timeout(TIMEOUT).unwrap(), i);
        }
        for i in 1..COUNT {
            assert_eq!(received.recv_timeout(TIMEOUT).unwrap(), (i, S_OK));
        }
        assert_eq!(received.recv_timeout(TIMEOUT).unwrap(), (0, S_OK));
        // One drainer, one refused callback, no work items for status alone.
        assert_eq!(LAUNCHES.load(Ordering::Relaxed), 2);
        assert!(order.shutdown(TIMEOUT));
    }

    #[test]
    fn refused_immediate_callback_can_wait_for_a_later_refused_completion() {
        static LAUNCHES: AtomicUsize = AtomicUsize::new(0);
        type Context = (*mut AsyncBlock, mpsc::Sender<(HRESULT, HRESULT)>);
        extern "system" fn completed(block: *mut AsyncBlock) {
            // SAFETY: each callback owns its context. Both blocks stay live
            // until termination has waited for the two callbacks to return.
            let (other, send) = *unsafe { Box::from_raw((*block).context.cast::<Context>()) };
            let _ = send.send((XAsyncGetStatus(block, false), XAsyncGetStatus(other, true)));
        }

        let order = Arc::new(Order {
            launch: |task| launch_first(&LAUNCHES, task),
            ..Order::default()
        });
        let prior = order.enter();
        let (send, received) = mpsc::channel();
        let mut queue = std::ptr::null();
        assert_eq!(XTaskQueueCreate(3, 3, &mut queue), S_OK);
        let a = Box::into_raw(Box::new(block()));
        let b = Box::into_raw(Box::new(block()));
        for (this, other, hr) in [(a, b, S_OK), (b, a, xasync::E_INVALIDARG)] {
            let context: Box<Context> = Box::new((other, send.clone()));
            // SAFETY: uniquely owned until registration.
            unsafe {
                (*this).queue = queue;
                (*this).callback = Some(completed);
                (*this).context = Box::into_raw(context).cast();
            }
            assert_eq!(
                order.schedule(|| xasync::pending_status(this, std::ptr::null()), move |_| hr),
                S_OK
            );
        }
        drop(prior);
        assert_eq!(received.recv_timeout(TIMEOUT).unwrap(), (S_OK, xasync::E_INVALIDARG));
        assert_eq!(received.recv_timeout(TIMEOUT).unwrap(), (xasync::E_INVALIDARG, S_OK));
        assert_eq!(LAUNCHES.load(Ordering::Relaxed), 3);
        assert_eq!(XTaskQueueTerminate(queue, true, std::ptr::null_mut(), None), S_OK);
        XTaskQueueCloseHandle(queue);
        // SAFETY: neither block has outstanding work.
        unsafe {
            drop(Box::from_raw(a));
            drop(Box::from_raw(b));
        }
    }

    #[test]
    fn refused_status_only_termination_reenters_after_the_backlog() {
        static LAUNCHES: AtomicUsize = AtomicUsize::new(0);
        type Context = (Arc<Order>, mpsc::Sender<bool>);
        extern "system" fn terminated(context: *mut std::ffi::c_void) {
            // SAFETY: the termination callback owns this context.
            let (order, send) = *unsafe { Box::from_raw(context.cast::<Context>()) };
            let retired = !order.lock().draining;
            let _reader = order.enter();
            let _ = send.send(retired);
        }

        let order = Arc::new(Order {
            launch: |task| launch_first(&LAUNCHES, task),
            ..Order::default()
        });
        let prior = order.enter();
        let mut first = block();
        assert_eq!(XTaskQueueCreate(0, 0, &mut first.queue), S_OK);
        assert_eq!(
            order.schedule(|| xasync::pending_status(&mut first, std::ptr::null()), |_| S_OK),
            S_OK
        );
        let (send, received) = mpsc::channel();
        let context: Box<Context> = Box::new((order.clone(), send));
        assert_eq!(
            XTaskQueueTerminate(
                first.queue,
                false,
                Box::into_raw(context).cast(),
                Some(terminated),
            ),
            S_OK
        );
        let (done, result) = mpsc::channel();
        assert_eq!(
            order.schedule(
                || Ok(move |hr| {
                    done.send(hr).unwrap();
                    None
                }),
                |_| S_OK,
            ),
            S_OK
        );
        assert!(received.try_recv().is_err());
        drop(prior);
        assert_eq!(result.recv_timeout(TIMEOUT).unwrap(), S_OK);
        assert!(received.recv_timeout(TIMEOUT).unwrap());
        assert_eq!(LAUNCHES.load(Ordering::Relaxed), 2);
        assert_eq!(XAsyncGetStatus(&mut first, false), S_OK);
        assert_eq!(XTaskQueueTerminate(first.queue, true, std::ptr::null_mut(), None), S_OK);
        XTaskQueueCloseHandle(first.queue);
    }

    #[test]
    fn stalled_commit_cannot_extend_the_shared_shutdown_deadline() {
        let order = Arc::new(Order::default());
        let (started, running) = mpsc::channel();
        let (release, wait) = mpsc::channel();
        let (finish, result) = mpsc::channel();
        assert_eq!(
            order.schedule(
                || Ok(callback(move |hr| finish.send(hr).unwrap())),
                move |_turn| {
                    started.send(()).unwrap();
                    wait.recv_timeout(TIMEOUT).unwrap();
                    S_OK
                },
            ),
            S_OK
        );
        running.recv_timeout(TIMEOUT).unwrap();
        let closing = order.clone();
        let (send, received) = mpsc::channel();
        let shutdown = std::thread::spawn(move || {
            let first = closing.shutdown(Duration::from_millis(20));
            let again = closing.shutdown(TIMEOUT);
            send.send((first, again)).unwrap();
        });
        assert_eq!(received.recv_timeout(TIMEOUT / 2).unwrap(), (false, false));
        shutdown.join().unwrap();
        assert!(result.try_recv().is_err());
        release.send(()).unwrap();
        assert_eq!(result.recv_timeout(TIMEOUT).unwrap(), S_OK);
        assert!(order.shutdown(Duration::ZERO));
    }

    #[test]
    fn shutdown_drains_a_queued_commit_without_waiting_for_its_callback() {
        let order = Arc::new(Order::default());
        let fixture = Fixture::new();
        let slot = Provider {
            root: fixture.0.clone(),
        }
        .container("drain");
        let update = Update {
            name: slot.name.clone(),
            dir: slot.dir.clone(),
            display: None,
            changes: vec![("value".into(), Some(b"saved".to_vec()))],
        };
        let prior = order.enter();
        let (release, wait) = mpsc::channel();
        let (started, running) = mpsc::channel();
        assert_eq!(
            order.schedule(
                || Ok(callback(move |hr| {
                    started.send(hr).unwrap();
                    let _ = wait.recv_timeout(TIMEOUT);
                })),
                move |turn| update.apply(turn),
            ),
            S_OK
        );

        let closing = order.clone();
        let (end, ended) = mpsc::channel();
        let shutdown = std::thread::spawn(move || {
            end.send(closing.shutdown(TIMEOUT)).unwrap();
        });
        let deadline = Instant::now() + TIMEOUT;
        while order.lock().deadline.is_none() {
            assert!(Instant::now() < deadline);
            std::thread::yield_now();
        }
        assert!(ended.try_recv().is_err());
        let (send, rejected) = mpsc::channel();
        assert_eq!(
            order.schedule(
                || Ok(callback(move |hr| send.send(hr).unwrap())),
                |_| unreachable!(),
            ),
            S_OK
        );
        assert_eq!(rejected.recv_timeout(TIMEOUT).unwrap(), xasync::E_ABORT);
        drop(prior);
        assert_eq!(running.recv_timeout(TIMEOUT).unwrap(), S_OK);
        assert!(ended.recv_timeout(TIMEOUT).unwrap());
        release.send(()).unwrap();
        shutdown.join().unwrap();
        assert_eq!(read(&slot, None).unwrap()[0].1, b"saved");

        // A later synchronous operation is outside the shutdown fence.
        let _reader = order.enter();
        assert!(order.shutdown(Duration::ZERO));
    }
}
