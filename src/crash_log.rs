//! the app's log: what it says as it runs goes to `~/.peptide/peptide.log` as well as wherever it went before (a
//! terminal, when there is one), so a person whose app misbehaved has a file to send. a crash writes what went wrong
//! there too, and the page is told; a crash before the window is up, or the window failing to open, is shown in a
//! dialog, since an app opened from the desktop has nowhere else to say it.

use std::io::Write;
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};

/// the log a person can send in
pub fn path() -> PathBuf { crate::platform::peptide_home_dir().join("peptide.log") }

/// told of a crash on another thread (the gui shows it), set once the window is up
static ON_CRASH: OnceLock<Box<dyn Fn(String) + Send + Sync>> = OnceLock::new();
static FILE: OnceLock<Mutex<std::fs::File>> = OnceLock::new();

pub fn on_crash(f: impl Fn(String) + Send + Sync + 'static) { let _ = ON_CRASH.set(Box::new(f)); }

/// start the log, for a run of the app's window
pub fn start() {
    let path = path();
    if let Some(dir) = path.parent() { let _ = std::fs::create_dir_all(dir); }
    // (one run's log and the one before it: a log is for the run that went wrong, and should not grow without end)
    if std::fs::metadata(&path).is_ok() { let _ = std::fs::rename(&path, path.with_file_name("peptide.previous.log")); }
    let Ok(file) = std::fs::OpenOptions::new().create(true).write(true).truncate(true).open(&path) else { return };
    let Ok(copy) = file.try_clone() else { return };
    let _ = FILE.set(Mutex::new(copy));
    tee_stderr(file);
    eprintln!("peptide {} started {}", env!("CARGO_PKG_VERSION"), stamp());
    let default = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let thread = std::thread::current();
        let name = thread.name().unwrap_or("a worker").to_string();
        let said = info.payload().downcast_ref::<&str>().map(|s| s.to_string())
            .or_else(|| info.payload().downcast_ref::<String>().cloned()).unwrap_or_else(|| "no message".into());
        let at = info.location().map(|l| format!("{}:{}", l.file(), l.line())).unwrap_or_default();
        let trace = std::backtrace::Backtrace::force_capture();
        // (straight to the file as well: the copy to it runs on a thread, which a crash may not let finish)
        if let Some(f) = FILE.get() { if let Ok(mut f) = f.lock() { let _ = writeln!(f, "\ncrash on {name} at {at}: {said}\n{trace}"); let _ = f.flush(); } }
        default(info);
        // (a crash of the main thread ends the app, page and all: only a dialog can still say so)
        if name == "main" { crash_dialog(&format!("{said} ({at})")); } else if let Some(tell) = ON_CRASH.get() { tell(format!("{said} ({at})")); }
    }));
}

/// the app could not start: said in a dialog, with where the log is
pub fn fail_dialog(said: &str) { dialog("Peptide Couldn't Start", said); }
/// the app is about to end on its own: said the same way
pub fn crash_dialog(said: &str) { dialog("Peptide Stopped Working", said); }
fn dialog(title: &str, said: &str) {
    eprintln!("{said}");
    let _ = rfd::MessageDialog::new()
        .set_level(rfd::MessageLevel::Error)
        .set_title(title)
        .set_description(format!("{said}\n\nThe log is at {}", path().display()))
        .show();
}

/// show the log in the system's file browser
pub fn reveal() {
    let path = path();
    #[cfg(target_os = "macos")]
    let _ = std::process::Command::new("open").arg("-R").arg(&path).spawn();
    #[cfg(windows)]
    let _ = std::process::Command::new("explorer").arg(format!("/select,{}", path.display())).spawn();
    #[cfg(all(unix, not(target_os = "macos")))]
    let _ = std::process::Command::new("xdg-open").arg(path.parent().unwrap_or(&path)).spawn();
}

fn stamp() -> String {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| format!("at {} s since 1970", d.as_secs())).unwrap_or_default()
}

/// what is written to stderr goes to the log too. on unix stderr is put through a pipe a thread copies to both; on
/// windows the app's window has no stderr of its own, so the log becomes it
#[cfg(unix)]
fn tee_stderr(file: std::fs::File) {
    use std::io::Read;
    use std::os::fd::FromRawFd;
    let mut fds = [0i32; 2];
    // SAFETY: plain pipe/dup calls on this process's own descriptors; each new descriptor is owned once taken.
    unsafe {
        if libc::pipe(fds.as_mut_ptr()) != 0 { return; }
        let was = libc::dup(2);
        if was < 0 || libc::dup2(fds[1], 2) < 0 { return; }
        libc::close(fds[1]);
        let mut from = std::fs::File::from_raw_fd(fds[0]);
        let mut to = std::fs::File::from_raw_fd(was);
        let mut file = file;
        let _ = std::thread::Builder::new().name("log".into()).spawn(move || {
            let mut buf = [0u8; 8192];
            while let Ok(n) = from.read(&mut buf) {
                if n == 0 { break; }
                let _ = to.write_all(&buf[..n]);
                let _ = file.write_all(&buf[..n]);
            }
        });
    }
}

#[cfg(windows)]
fn tee_stderr(file: std::fs::File) {
    use std::os::windows::io::IntoRawHandle;
    use windows_sys::Win32::System::Console::{GetStdHandle, SetStdHandle, STD_ERROR_HANDLE};
    // SAFETY: reads and sets this process's own standard handle; the file's handle is given up to it for good.
    unsafe {
        let now = GetStdHandle(STD_ERROR_HANDLE);
        if now.is_null() || now as isize == -1 { SetStdHandle(STD_ERROR_HANDLE, file.into_raw_handle() as _); }
    }
}

#[cfg(not(any(unix, windows)))]
fn tee_stderr(_file: std::fs::File) {}
