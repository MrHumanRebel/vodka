use anyhow::{Context, Result, ensure};
use std::{ffi::OsStr, process::Stdio};

pub(crate) fn open(target: &OsStr) -> Result<()> {
    let mut child = super::command("/usr/bin/xdg-open")
        .arg(target)
        .stdin(Stdio::null())
        .env_remove("BASH_ENV")
        .env_remove("ENV")
        .spawn()
        .context("Install xdg-utils to open links and folders")?;
    // Desktop handlers may keep the helper alive until the application exits.
    // Report immediate errors and always reap long-lived helpers off the UI thread.
    if let Some(status) = child.try_wait()? {
        ensure!(status.success(), "xdg-open failed: {status}");
    } else {
        std::thread::spawn(move || match child.wait() {
            Ok(s) if s.success() => {}
            result => eprintln!("xdg-open failed: {result:?}"),
        });
    }
    Ok(())
}

pub(crate) fn startup_error(app: &tauri::AppHandle, message: String) {
    use tauri_plugin_dialog::{DialogExt, MessageDialogKind};
    let handle = app.clone();
    app.dialog()
        .message(message)
        .kind(MessageDialogKind::Error)
        .show(move |_| handle.exit(1));
}
