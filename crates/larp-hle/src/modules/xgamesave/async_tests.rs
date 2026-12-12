use std::ptr::{null, null_mut};
use std::sync::mpsc;
use std::time::Duration;

use super::*;
use xasync::{
    E_ABORT, E_PENDING, XAsyncCancel, XAsyncGetStatus, XTaskQueueCloseHandle, XTaskQueueCreate,
    XTaskQueueDispatch,
};

const TIMEOUT: Duration = Duration::from_secs(10);

pub(super) fn block() -> AsyncBlock {
    AsyncBlock {
        queue: null(),
        context: null_mut(),
        callback: None,
        internal: [0; 4],
    }
}

fn update(slot: &Container, value: &[u8]) -> *mut Arc<Update> {
    let mut handle = null_mut();
    assert_eq!(
        create_update(null(), slot, c"Slot".as_ptr(), &mut handle),
        S_OK
    );
    assert_eq!(
        write_blob(
            null(),
            handle,
            c"value".as_ptr(),
            value.as_ptr(),
            value.len()
        ),
        S_OK
    );
    handle
}

// A real earlier operation holds the turn until explicitly released. The
// timeout only bounds a regression to synchronous submit, never orders work.
fn block_commits() -> mpsc::Sender<()> {
    let (entered, ready) = mpsc::channel();
    let (release, wait) = mpsc::channel();
    std::thread::spawn(move || {
        let _turn = saves_lock();
        if entered.send(()).is_ok() {
            let _ = wait.recv_timeout(TIMEOUT);
        }
    });
    ready.recv_timeout(TIMEOUT).unwrap();
    release
}

#[test]
fn pending_snapshots_commit_in_order_before_read_and_manual_completion() {
    extern "system" fn completed(block: *mut AsyncBlock) {
        let hr = submit_result(null(), block);
        // SAFETY: the test dispatches this manual callback with a live result slot.
        unsafe { (*block).context.cast::<HRESULT>().write(hr) };
    }

    let fixture = legacy_tests::Fixture::new();
    let provider = Provider {
        root: fixture.0.clone(),
    };
    let slot = provider.container("slot");
    let mut first = block();
    let mut second = block();
    let mut observed = E_PENDING;
    assert_eq!(XTaskQueueCreate(0, 0, &mut first.queue), S_OK);
    first.callback = Some(completed);
    first.context = (&raw mut observed).cast();
    let release = block_commits();
    let a = update(&slot, b"old");
    assert_eq!(
        write_blob(null(), a, c"kept".as_ptr(), b"abc".as_ptr(), 3),
        S_OK
    );
    assert_eq!(submit_async(null(), a, &mut first), S_OK);
    assert_eq!(delete_blob(null(), a, c"kept".as_ptr()), S_OK);
    close_update(null(), a);
    let b = update(&slot, b"new");
    assert_eq!(submit_async(null(), b, &mut first), E_INVALIDARG);
    assert_eq!(submit_async(null(), b, &mut second), S_OK);
    close_update(null(), b);
    assert_eq!(submit_result(null(), &mut first), E_PENDING);
    assert_eq!(XAsyncGetStatus(&mut second, false), E_PENDING);
    assert!(!slot.dir.exists());
    release.send(()).unwrap();

    // No status wait or callback dispatch before this read.
    assert_eq!(
        read(&slot, None).unwrap(),
        [
            ("kept".into(), b"abc".to_vec()),
            ("value".into(), b"new".to_vec()),
        ]
    );
    if disk_free(&fixture.0) >= QUOTA {
        assert_eq!(provider.remaining(), QUOTA - 6);
    }
    assert!(slot.dir.join("v2").is_dir());
    assert_eq!(XAsyncGetStatus(&mut second, true), S_OK);
    assert_eq!(XAsyncGetStatus(&mut first, true), S_OK);
    assert_eq!(observed, E_PENDING);
    assert!(XTaskQueueDispatch(first.queue, 1, 10_000));
    assert_eq!(observed, S_OK);
    assert!(!XTaskQueueDispatch(first.queue, 1, 0));
    XTaskQueueCloseHandle(first.queue);
}

#[test]
fn cancellation_does_not_undo_accepted_work_or_complete_a_reused_block() {
    let fixture = legacy_tests::Fixture::new();
    let slot = Provider {
        root: fixture.0.clone(),
    }
    .container("slot");
    let mut block = block();
    let release = block_commits();
    let a = update(&slot, b"accepted");
    assert_eq!(submit_async(null(), a, &mut block), S_OK);
    close_update(null(), a);
    XAsyncCancel(&mut block);
    assert_eq!(submit_result(null(), &mut block), E_ABORT);
    let late = xasync::pending_status(&mut block, null()).unwrap();
    XAsyncCancel(&mut block);
    let replacement = xasync::pending_status(&mut block, null()).unwrap();
    release.send(()).unwrap();
    assert_eq!(read(&slot, None).unwrap()[0].1, b"accepted");
    // Exercise the same finish path deterministically after reuse, regardless
    // of whether the disk worker has returned from its own finish yet.
    assert!(late(NO_ACCESS).is_none());
    assert_eq!(XAsyncGetStatus(&mut block, false), E_PENDING);
    assert!(replacement(S_OK).is_none());
    assert_eq!(submit_result(null(), &mut block), S_OK);
}

#[test]
fn cancellation_during_registration_cannot_read_or_delete_ahead_of_the_save() {
    type Context = (
        Container,
        mpsc::Sender<(HRESULT, bool)>,
        mpsc::Sender<(bool, HRESULT)>,
    );
    extern "system" fn canceled(block: *mut AsyncBlock) {
        // SAFETY: only this immediate callback takes the boxed context.
        let (slot, entered, done) = *unsafe { Box::from_raw((*block).context.cast::<Context>()) };
        let _ = entered.send((submit_result(null(), block), SAVES.admission_locked()));
        let saved = read(&slot, None)
            .is_ok_and(|blobs| blobs == [("value".into(), b"new".to_vec())]);
        let removed = delete(slot.dir.parent().unwrap(), &slot.name);
        let _ = done.send((saved, removed));
    }

    let fixture = legacy_tests::Fixture::new();
    let slot = Provider {
        root: fixture.0.clone(),
    }
    .container("slot");
    let snapshot = Update {
        name: slot.name.clone(),
        dir: slot.dir.clone(),
        display: None,
        changes: vec![("value".into(), Some(b"new".to_vec()))],
    };
    let (entered, callback) = mpsc::channel();
    let (done, result) = mpsc::channel();
    let mut queue = null();
    assert_eq!(XTaskQueueCreate(3, 3, &mut queue), S_OK);
    let context: Box<Context> = Box::new((slot, entered, done));
    let block = Box::into_raw(Box::new(AsyncBlock {
        queue,
        context: Box::into_raw(context).cast(),
        callback: Some(canceled),
        internal: [0; 4],
    }));
    let address = block as usize;
    let (published, registered) = mpsc::channel();
    let cancel = std::thread::spawn(move || {
        registered.recv_timeout(TIMEOUT).unwrap();
        XAsyncCancel(address as *mut AsyncBlock);
    });
    // Stop precisely after publication and before the ticket is issued.
    // The callback observes cancellation but cannot yet enter the FIFO.
    assert_eq!(
        SAVES.schedule(
            || {
                let finish = xasync::pending_status(block, (&raw const SUBMIT).cast())?;
                published.send(()).unwrap();
                assert_eq!(callback.recv_timeout(TIMEOUT).unwrap(), (E_ABORT, true));
                Ok(finish)
            },
            move |turn| snapshot.apply(turn),
        ),
        S_OK
    );
    assert_eq!(result.recv_timeout(TIMEOUT).unwrap(), (true, S_OK));
    cancel.join().unwrap();
    // SAFETY: cancellation and its callback have returned. A late finish
    // can only observe that the original call has already been claimed.
    drop(unsafe { Box::from_raw(block) });
    XTaskQueueCloseHandle(queue);
    assert!(!container_dir(&fixture.0, "slot").exists());
}

#[cfg(windows)]
#[test]
fn failed_commit_reports_its_hresult_and_keeps_the_previous_version() {
    use std::fs;
    use std::os::windows::fs::OpenOptionsExt;

    let fixture = legacy_tests::Fixture::new();
    let slot = Provider {
        root: fixture.0.clone(),
    }
    .container("slot");
    commit(&slot.dir, 1, "slot", "", &[("value", Source::Data(b"old"))]).unwrap();
    let staged = slot.dir.join("v2.new");
    fs::create_dir(&staged).unwrap();
    let lock = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .share_mode(0)
        .open(staged.join("busy"))
        .unwrap();
    let mut block = block();
    let a = update(&slot, b"new");
    assert_eq!(submit_async(null(), a, &mut block), S_OK);
    close_update(null(), a);
    assert_eq!(XAsyncGetStatus(&mut block, true), NO_ACCESS);
    assert_eq!(submit_result(null(), &mut block), NO_ACCESS);
    drop(lock);
    assert_eq!(read(&slot, None).unwrap()[0].1, b"old");
}

#[test]
fn immediate_completion_can_wait_for_another_submit_and_delete() {
    type Context = (Container, mpsc::Sender<(HRESULT, HRESULT, HRESULT)>);
    extern "system" fn completed(outer: *mut AsyncBlock) {
        // SAFETY: the single completion owns the context and the outer block.
        let (slot, send) = *unsafe { Box::from_raw((*outer).context.cast::<Context>()) };
        let first = submit_result(null(), outer);
        let mut inner = block();
        let next = Arc::new(Update {
            name: slot.name.clone(),
            dir: slot.dir.clone(),
            display: None,
            changes: Vec::new(),
        });
        let start = submit_async(null(), &next, &mut inner);
        // Delete must follow the accepted nested save even before its status
        // is consumed. Otherwise that save can resurrect the deleted slot.
        let removed = delete(slot.dir.parent().unwrap(), &slot.name);
        let second = if start < 0 {
            start
        } else {
            XAsyncGetStatus(&mut inner, true)
        };
        // SAFETY: the test transferred this Box to the completion.
        drop(unsafe { Box::from_raw(outer) });
        let _ = send.send((first, second, removed));
    }

    let fixture = legacy_tests::Fixture::new();
    let slot = Provider {
        root: fixture.0.clone(),
    }
    .container("slot");
    let a = update(&slot, b"start");
    let (send, received) = mpsc::channel();
    let mut queue = null();
    assert_eq!(XTaskQueueCreate(3, 3, &mut queue), S_OK);
    let context: Box<Context> = Box::new((slot, send));
    let outer = Box::into_raw(Box::new(AsyncBlock {
        queue,
        context: Box::into_raw(context).cast(),
        callback: Some(completed),
        internal: [0; 4],
    }));
    assert_eq!(submit_async(null(), a, outer), S_OK);
    close_update(null(), a);
    assert_eq!(received.recv_timeout(TIMEOUT).unwrap(), (S_OK, S_OK, S_OK));
    assert!(!container_dir(&fixture.0, "slot").exists());
    XTaskQueueCloseHandle(queue);
}
