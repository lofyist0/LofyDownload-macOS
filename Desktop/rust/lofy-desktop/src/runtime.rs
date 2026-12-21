use std::cmp::Ordering as CmpOrdering;
use std::fs;
#[cfg(unix)]
use std::os::unix::io::AsRawFd;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{mpsc, Arc, Condvar, Mutex};
use std::thread;
use std::time::Duration;

#[cfg(not(windows))]
use lofy_core::updates::fetch_latest_github_release;
use lofy_core::{atomic_write, channel, compare_versions, download, CancelToken, Job, ReleaseNote};
use uuid::Uuid;
#[cfg(windows)]
use windows_sys::Win32::Foundation::{CloseHandle, GetLastError, ERROR_ALREADY_EXISTS, HANDLE};
#[cfg(windows)]
use windows_sys::Win32::System::Threading::CreateMutexW;

const MAX_CONCURRENT_DOWNLOADS: usize = 2;
const SLOT_WAIT_POLL_MS: u64 = 100;
#[cfg(windows)]
const UPDATE_WAIT_POLL_MS: u64 = 1500;

/// Single-instance guard (`CreateMutexW` on Windows, advisory `flock` file on Unix/macOS).
#[cfg(windows)]
pub struct SingleInstance {
    handle: HANDLE,
}

#[cfg(windows)]
impl SingleInstance {
    /// Attempts to acquire the `"Local\\{pipe}"` named mutex.
    /// Returns `None` if another instance already holds it or creation fails.
    pub fn acquire(pipe: &str) -> Option<Self> {
        let wide: Vec<u16> = format!("Local\\{pipe}")
            .encode_utf16()
            .chain(std::iter::once(0))
            .collect();
        // SAFETY: `wide` is a NUL-terminated UTF-16 buffer that outlives `CreateMutexW`,
        // and `GetLastError` is called immediately afterward on the same thread.
        let (handle, last_err) = unsafe {
            let handle = CreateMutexW(std::ptr::null(), 1, wide.as_ptr());
            let last_err = GetLastError();
            (handle, last_err)
        };
        if handle.is_null() {
            return None;
        }
        if last_err == ERROR_ALREADY_EXISTS {
            // SAFETY: `handle` is a valid non-null Win32 handle opened by `CreateMutexW`.
            unsafe {
                CloseHandle(handle);
            }
            return None;
        }
        Some(Self { handle })
    }
}

#[cfg(windows)]
impl Drop for SingleInstance {
    fn drop(&mut self) {
        if !self.handle.is_null() {
            // SAFETY: `self.handle` is a valid non-null Win32 mutex handle owned exclusively by `Self`.
            unsafe {
                CloseHandle(self.handle);
            }
        }
    }
}

/// Single-instance advisory file lock guard on Unix/macOS.
#[cfg(unix)]
pub struct SingleInstance {
    _file: fs::File,
}

#[cfg(unix)]
impl SingleInstance {
    /// Attempts to acquire a non-blocking exclusive lock on `<temp>/{pipe}.lock`.
    pub fn acquire(pipe: &str) -> Option<Self> {
        let lock_path = std::env::temp_dir().join(format!("{pipe}.lock"));
        let file = fs::OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(lock_path)
            .ok()?;
        // SAFETY: `file.as_raw_fd()` is a valid open file descriptor for the lifetime of `file`.
        let rc = unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) };
        if rc != 0 {
            return None;
        }
        Some(Self { _file: file })
    }
}

/// Handles `--after-update <32-hex-uuid>` by writing `<home>/<nonce>.ready` with `channel::VERSION`.
pub fn handle_after_update(args: &[String], home: &Path) -> bool {
    if args.len() != 2 || args[0] != "--after-update" || args[1].len() != 32 {
        return false;
    }
    let Ok(nonce) = Uuid::parse_str(&args[1]) else {
        return false;
    };
    if fs::create_dir_all(home).is_ok() {
        let ready = home.join(format!("{}.ready", nonce.simple()));
        let _ = fs::write(ready, channel::VERSION);
    }
    true
}

/// Returns `<UserHome>/Downloads/LofyDownloader`.
pub fn default_destination() -> PathBuf {
    #[cfg(windows)]
    let home_env = std::env::var_os("USERPROFILE");
    #[cfg(not(windows))]
    let home_env = std::env::var_os("HOME");
    match home_env {
        Some(dir) => PathBuf::from(dir).join("Downloads").join("LofyDownloader"),
        None => PathBuf::from("Downloads").join("LofyDownloader"),
    }
}

/// Loads the saved destination directory from `pref_path` when it exists, otherwise `default_destination()`.
pub fn load_destination(pref_path: &Path) -> PathBuf {
    if let Ok(s) = fs::read_to_string(pref_path) {
        let candidate = Path::new(&s);
        if candidate.is_dir() {
            return candidate.to_path_buf();
        }
    }
    default_destination()
}

/// Saves `folder` to `pref_path` atomically, creating parent directories if needed.
pub fn save_destination(pref_path: &Path, folder: &Path) -> Result<(), String> {
    create_parent_dir(pref_path)?;
    atomic_write(pref_path, &folder.to_string_lossy()).map_err(|e| e.to_string())
}

/// Loads automatic-update preference from `updates_path`, returning `true` unless line 2 is `"0"`.
pub fn load_auto_update(updates_path: &Path) -> bool {
    match fs::read_to_string(updates_path) {
        Ok(contents) => contents.lines().nth(1) != Some("0"),
        Err(_) => true,
    }
}

/// Atomically writes `"{repo}\n{0|1}"` to `updates_path`, creating parent directories if needed.
pub fn save_updates(updates_path: &Path, repo: &str, automatic: bool) -> Result<(), String> {
    create_parent_dir(updates_path)?;
    let flag = if automatic { "1" } else { "0" };
    atomic_write(updates_path, &format!("{repo}\n{flag}")).map_err(|e| e.to_string())
}

fn create_parent_dir(path: &Path) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
    }
    Ok(())
}

/// Events emitted by [`DownloadManager`] worker threads.
#[derive(Debug, Clone)]
pub enum DownloadEvent {
    Started {
        job_id: String,
    },
    Progress {
        job_id: String,
        percent: i32,
        detail: String,
    },
    Finished {
        job_id: String,
        file_path: PathBuf,
    },
    Failed {
        job_id: String,
        error: String,
        cancelled: bool,
    },
}

/// Bounded 2-slot download runner matching `App.cs` (`SemaphoreSlim(2)` + `running`).
pub struct DownloadManager {
    semaphore: Arc<(Mutex<usize>, Condvar)>,
    active_count: Arc<AtomicUsize>,
    tokens: Arc<Mutex<Vec<(String, CancelToken)>>>,
    tx: mpsc::Sender<DownloadEvent>,
}

impl DownloadManager {
    /// Creates a new [`DownloadManager`] and its [`DownloadEvent`] receiver.
    pub fn new() -> (Self, mpsc::Receiver<DownloadEvent>) {
        let (tx, rx) = mpsc::channel();
        let manager = Self {
            semaphore: Arc::new((Mutex::new(MAX_CONCURRENT_DOWNLOADS), Condvar::new())),
            active_count: Arc::new(AtomicUsize::new(0)),
            tokens: Arc::new(Mutex::new(Vec::new())),
            tx,
        };
        (manager, rx)
    }

    /// Enqueues `job` on a worker thread, returning its cooperative [`CancelToken`].
    pub fn enqueue(&self, job: Job) -> CancelToken {
        let cancel = CancelToken::new();
        let job_id = job.id.clone();

        self.active_count.fetch_add(1, Ordering::SeqCst);
        if let Ok(mut guard) = self.tokens.lock() {
            guard.push((job_id.clone(), cancel.clone()));
        }

        let semaphore = Arc::clone(&self.semaphore);
        let active_count = Arc::clone(&self.active_count);
        let tokens = Arc::clone(&self.tokens);
        let tx = self.tx.clone();
        let worker_cancel = cancel.clone();

        thread::spawn(move || {
            run_download_job(job, worker_cancel, semaphore, active_count, tokens, tx);
        });

        cancel
    }

    /// Returns total queued and active non-finished jobs (`running.Count`).
    pub fn active_count(&self) -> usize {
        self.active_count.load(Ordering::SeqCst)
    }

    /// Returns a shared handle to the active job counter.
    pub fn active_count_handle(&self) -> Arc<AtomicUsize> {
        Arc::clone(&self.active_count)
    }

    /// Requests cancellation of all queued and active jobs.
    pub fn cancel_all(&self) {
        if let Ok(guard) = self.tokens.lock() {
            for (_, token) in guard.iter() {
                token.cancel();
            }
        }
        self.semaphore.1.notify_all();
    }
}

struct ActiveJobGuard {
    job_id: String,
    active_count: Arc<AtomicUsize>,
    tokens: Arc<Mutex<Vec<(String, CancelToken)>>>,
}

impl Drop for ActiveJobGuard {
    fn drop(&mut self) {
        if let Ok(mut guard) = self.tokens.lock() {
            if let Some(pos) = guard.iter().position(|(id, _)| id == &self.job_id) {
                guard.swap_remove(pos);
            }
        }
        self.active_count.fetch_sub(1, Ordering::SeqCst);
    }
}

struct SlotGuard {
    semaphore: Arc<(Mutex<usize>, Condvar)>,
}

impl Drop for SlotGuard {
    fn drop(&mut self) {
        let (lock, cvar) = &*self.semaphore;
        if let Ok(mut available) = lock.lock() {
            *available += 1;
            cvar.notify_one();
        }
    }
}

fn acquire_slot(
    semaphore: &Arc<(Mutex<usize>, Condvar)>,
    cancel: &CancelToken,
) -> Option<SlotGuard> {
    let (lock, cvar) = &**semaphore;
    let mut available = lock.lock().ok()?;
    loop {
        if cancel.is_cancelled() {
            return None;
        }
        if *available > 0 {
            *available -= 1;
            return Some(SlotGuard {
                semaphore: Arc::clone(semaphore),
            });
        }
        let (guard, _) = cvar
            .wait_timeout(available, Duration::from_millis(SLOT_WAIT_POLL_MS))
            .ok()?;
        available = guard;
    }
}

fn run_download_job(
    job: Job,
    cancel: CancelToken,
    semaphore: Arc<(Mutex<usize>, Condvar)>,
    active_count: Arc<AtomicUsize>,
    tokens: Arc<Mutex<Vec<(String, CancelToken)>>>,
    tx: mpsc::Sender<DownloadEvent>,
) {
    let job_id = job.id.clone();
    let active_guard = ActiveJobGuard {
        job_id: job_id.clone(),
        active_count,
        tokens,
    };

    let Some(slot_guard) = acquire_slot(&semaphore, &cancel) else {
        drop(active_guard);
        let _ = tx.send(DownloadEvent::Failed {
            job_id,
            error: "Cancelled".to_owned(),
            cancelled: true,
        });
        return;
    };

    if cancel.is_cancelled() {
        drop(slot_guard);
        drop(active_guard);
        let _ = tx.send(DownloadEvent::Failed {
            job_id,
            error: "Cancelled".to_owned(),
            cancelled: true,
        });
        return;
    }

    let _ = tx.send(DownloadEvent::Started {
        job_id: job_id.clone(),
    });

    let progress_tx = tx.clone();
    let progress_id = job_id.clone();
    let result = download(&job, &cancel, move |percent, detail| {
        let _ = progress_tx.send(DownloadEvent::Progress {
            job_id: progress_id.clone(),
            percent,
            detail: detail.to_owned(),
        });
    });

    drop(slot_guard);
    drop(active_guard);

    let event = if cancel.is_cancelled() {
        DownloadEvent::Failed {
            job_id,
            error: "Cancelled".to_owned(),
            cancelled: true,
        }
    } else {
        match result {
            Ok(file_path) => DownloadEvent::Finished { job_id, file_path },
            Err(error) => DownloadEvent::Failed {
                job_id,
                error,
                cancelled: false,
            },
        }
    };
    let _ = tx.send(event);
}

/// Events emitted by the self-update checker and installer (`Updates.cs`).
#[derive(Debug, Clone)]
pub enum UpdateEvent {
    Status(String),
    AvailablePrompt {
        note: ReleaseNote,
        changes: String,
    },
    #[cfg_attr(not(windows), allow(dead_code))]
    LaunchUpgradeAndExit,
    Finished,
}

struct UpdateCheckGuard {
    tx: mpsc::Sender<UpdateEvent>,
    launched: bool,
}

impl UpdateCheckGuard {
    fn new(tx: mpsc::Sender<UpdateEvent>) -> Self {
        Self {
            tx,
            launched: false,
        }
    }
}

impl Drop for UpdateCheckGuard {
    fn drop(&mut self) {
        if !self.launched {
            let _ = self.tx.send(UpdateEvent::Finished);
        }
    }
}

/// Spawns a background update check matching `Updates.cs` `CheckUpdates`.
pub fn spawn_update_check(
    manual: bool,
    repo: String,
    home: PathBuf,
    auto_flag: Arc<AtomicBool>,
    idle_for_auto: Arc<AtomicBool>,
    active_count: Arc<AtomicUsize>,
    tx: mpsc::Sender<UpdateEvent>,
) {
    if !ReleaseNote::valid_repo(&repo) || (!manual && !auto_flag.load(Ordering::SeqCst)) {
        return;
    }
    thread::spawn(move || {
        #[allow(unused_mut)]
        let mut done_guard = UpdateCheckGuard::new(tx.clone());
        let _ = tx.send(UpdateEvent::Status("Checking GitHub Releases…".to_owned()));

        #[cfg(windows)]
        {
            let note = match ReleaseNote::read(&repo) {
                Ok(note) => note,
                Err(err) => {
                    let _ = tx.send(UpdateEvent::Status(format!("Update skipped. {err}")));
                    return;
                }
            };

            if matches!(
                compare_versions(&note.version, channel::VERSION),
                Some(CmpOrdering::Less | CmpOrdering::Equal)
            ) {
                let _ = tx.send(UpdateEvent::Status(format!(
                    "You're up to date (v{}, latest on GitHub: v{}).",
                    channel::VERSION,
                    note.version
                )));
                return;
            }

            let changes = format!("Version {}\n\n{}", note.version, note.notes);
            if !manual {
                let failed_file = home.join("failed-version.txt");
                if fs::read_to_string(&failed_file).ok().as_deref() == Some(note.version.as_str()) {
                    let _ = tx.send(UpdateEvent::Status(
                        "Previous update rolled back. Check manually to retry.".to_owned(),
                    ));
                    return;
                }
                done_guard.launched = run_update_install(
                    false,
                    repo,
                    home,
                    note,
                    auto_flag,
                    idle_for_auto,
                    active_count,
                    tx,
                );
                return;
            }

            let _ = tx.send(UpdateEvent::AvailablePrompt { note, changes });
        }

        #[cfg(not(windows))]
        {
            let _ = (
                &home,
                &auto_flag,
                &idle_for_auto,
                &active_count,
                &mut done_guard,
            );
            let info = match fetch_latest_github_release(&repo) {
                Ok(info) => info,
                Err(err) => {
                    let _ = tx.send(UpdateEvent::Status(format!("Update skipped. {err}")));
                    return;
                }
            };
            if matches!(
                compare_versions(&info.version, channel::VERSION),
                Some(CmpOrdering::Less | CmpOrdering::Equal)
            ) {
                let _ = tx.send(UpdateEvent::Status(format!(
                    "You're up to date (v{}, latest on GitHub: v{}).",
                    channel::VERSION,
                    info.version
                )));
                return;
            }
            if !manual {
                let _ = tx.send(UpdateEvent::Status(format!(
                    "Available: v{}. Check manually in Settings to download.",
                    info.version
                )));
                return;
            }
            let changes = format!("Version {}\n\n{}", info.version, info.notes);
            let note = ReleaseNote {
                version: info.version,
                sha256: info.html_url,
                signature: String::new(),
                notes: info.notes,
            };
            let _ = tx.send(UpdateEvent::AvailablePrompt { note, changes });
        }
    });
}

/// Spawns the verified download, idle-wait, SHA-256 re-check, and `--upgrade` launch (`Updates.cs`).
#[allow(clippy::too_many_arguments)]
pub fn spawn_update_install(
    manual: bool,
    repo: String,
    home: PathBuf,
    note: ReleaseNote,
    auto_flag: Arc<AtomicBool>,
    idle_for_auto: Arc<AtomicBool>,
    active_count: Arc<AtomicUsize>,
    tx: mpsc::Sender<UpdateEvent>,
) {
    thread::spawn(move || {
        let mut done_guard = UpdateCheckGuard::new(tx.clone());
        done_guard.launched = run_update_install(
            manual,
            repo,
            home,
            note,
            auto_flag,
            idle_for_auto,
            active_count,
            tx,
        );
    });
}

#[cfg(windows)]
struct TempUpdateCleanup {
    dir: PathBuf,
    setup: PathBuf,
    keep: bool,
}

#[cfg(windows)]
impl Drop for TempUpdateCleanup {
    fn drop(&mut self) {
        if !self.keep {
            let _ = fs::remove_file(&self.setup);
            let _ = fs::remove_dir(&self.dir);
        }
    }
}

#[cfg(windows)]
#[allow(clippy::too_many_arguments)]
fn run_update_install(
    manual: bool,
    repo: String,
    home: PathBuf,
    note: ReleaseNote,
    auto_flag: Arc<AtomicBool>,
    idle_for_auto: Arc<AtomicBool>,
    active_count: Arc<AtomicUsize>,
    tx: mpsc::Sender<UpdateEvent>,
) -> bool {
    if !manual && !auto_flag.load(Ordering::SeqCst) {
        return false;
    }
    let _ = tx.send(UpdateEvent::Status(format!(
        "Downloading verified release {}…",
        note.version
    )));

    let dir = home
        .join("Updates")
        .join(Uuid::new_v4().simple().to_string());
    if let Err(err) = fs::create_dir_all(&dir) {
        let _ = tx.send(UpdateEvent::Status(format!("Update skipped. {err}")));
        return false;
    }
    let setup = dir.join("LofyDownload-Setup.exe");
    let mut cleanup = TempUpdateCleanup {
        dir: dir.clone(),
        setup: setup.clone(),
        keep: false,
    };

    if let Err(err) = note.download(&repo, &setup) {
        let _ = tx.send(UpdateEvent::Status(format!("Update skipped. {err}")));
        return false;
    }

    let _ = tx.send(UpdateEvent::Status(
        "Ready. Waiting for downloads and edits to finish…".to_owned(),
    ));

    while active_count.load(Ordering::SeqCst) != 0
        || (!manual && !idle_for_auto.load(Ordering::SeqCst))
    {
        if !manual && !auto_flag.load(Ordering::SeqCst) {
            return false;
        }
        thread::sleep(Duration::from_millis(UPDATE_WAIT_POLL_MS));
    }
    if !manual && !auto_flag.load(Ordering::SeqCst) {
        return false;
    }

    let mut file = match fs::File::open(&setup) {
        Ok(f) => f,
        Err(err) => {
            let _ = tx.send(UpdateEvent::Status(format!("Update skipped. {err}")));
            return false;
        }
    };
    let digest = match ReleaseNote::hash(&mut file) {
        Ok(h) => h,
        Err(err) => {
            let _ = tx.send(UpdateEvent::Status(format!("Update skipped. {err}")));
            return false;
        }
    };
    drop(file);

    if digest != note.sha256 {
        let _ = tx.send(UpdateEvent::Status(
            "Update skipped. Update changed after verification.".to_owned(),
        ));
        return false;
    }
    if active_count.load(Ordering::SeqCst) > 0 {
        return false;
    }

    let pid = std::process::id().to_string();
    match Command::new(&setup)
        .arg("--upgrade")
        .arg(&pid)
        .current_dir(&dir)
        .spawn()
    {
        Ok(_) => {
            cleanup.keep = true;
            let _ = tx.send(UpdateEvent::LaunchUpgradeAndExit);
            true
        }
        Err(err) => {
            let _ = tx.send(UpdateEvent::Status(format!("Update skipped. {err}")));
            false
        }
    }
}

#[cfg(not(windows))]
#[allow(clippy::too_many_arguments)]
fn run_update_install(
    _manual: bool,
    repo: String,
    _home: PathBuf,
    note: ReleaseNote,
    _auto_flag: Arc<AtomicBool>,
    _idle_for_auto: Arc<AtomicBool>,
    _active_count: Arc<AtomicUsize>,
    tx: mpsc::Sender<UpdateEvent>,
) -> bool {
    let url = if note.sha256.starts_with("https://github.com/") {
        note.sha256
    } else {
        format!("https://github.com/{repo}/releases/tag/v{}", note.version)
    };
    let opener = if cfg!(target_os = "macos") {
        "open"
    } else {
        "xdg-open"
    };
    match Command::new(opener).arg(&url).spawn() {
        Ok(_) => {
            let _ = tx.send(UpdateEvent::Status(
                "Opened GitHub Releases in your browser.".to_owned(),
            ));
        }
        Err(err) => {
            let _ = tx.send(UpdateEvent::Status(format!("Update skipped. {err}")));
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_test_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("lofy-runtime-{tag}-{}", Uuid::new_v4()));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn after_update_validates_nonce_and_writes_ready_file() {
        let home = temp_test_dir("after-update");
        let valid_upper = "0123456789ABCDEF0123456789ABCDEF";
        let hyphenated = "01234567-89ab-cdef-0123-456789abcdef";

        assert!(!handle_after_update(&[], &home));
        assert!(!handle_after_update(&["--after-update".to_owned()], &home));
        assert!(!handle_after_update(
            &["--other".to_owned(), valid_upper.to_owned()],
            &home,
        ));
        assert!(!handle_after_update(
            &["--after-update".to_owned(), hyphenated.to_owned()],
            &home,
        ));
        assert!(!handle_after_update(
            &["--after-update".to_owned(), "z".repeat(32)],
            &home,
        ));

        let nested_home = home.join("nested");
        assert!(handle_after_update(
            &["--after-update".to_owned(), valid_upper.to_owned()],
            &nested_home,
        ));
        let ready = nested_home.join(format!("{}.ready", valid_upper.to_ascii_lowercase()));
        assert_eq!(fs::read_to_string(ready).unwrap(), channel::VERSION);

        let _ = fs::remove_dir_all(&home);
    }

    #[test]
    fn single_instance_rejects_duplicate_until_dropped() {
        let pipe = format!("LofyRuntimeTest-{}", Uuid::new_v4().simple());
        let first = SingleInstance::acquire(&pipe);
        assert!(first.is_some());

        let duplicate = SingleInstance::acquire(&pipe);
        assert!(duplicate.is_none());

        drop(first);

        let reacquired = SingleInstance::acquire(&pipe);
        assert!(reacquired.is_some());
    }

    #[test]
    fn destination_round_trip_and_fallback() {
        let root = temp_test_dir("dest");
        let pref = root.join("cfg").join("destination.txt");
        let target = root.join("SavedHere");
        fs::create_dir_all(&target).unwrap();

        assert_eq!(load_destination(&pref), default_destination());

        save_destination(&pref, &target).unwrap();
        assert_eq!(load_destination(&pref), target);

        fs::remove_dir_all(&target).unwrap();
        assert_eq!(load_destination(&pref), default_destination());

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn auto_update_preference_round_trip() {
        let root = temp_test_dir("updates");
        let updates = root.join("cfg").join("updates.txt");

        assert!(load_auto_update(&updates));

        save_updates(&updates, "owner/repo", false).unwrap();
        assert_eq!(fs::read_to_string(&updates).unwrap(), "owner/repo\n0");
        assert!(!load_auto_update(&updates));

        save_updates(&updates, "owner/repo", true).unwrap();
        assert_eq!(fs::read_to_string(&updates).unwrap(), "owner/repo\n1");
        assert!(load_auto_update(&updates));

        fs::write(&updates, "owner/repo").unwrap();
        assert!(load_auto_update(&updates));

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn download_manager_tracks_active_count_and_cancels() {
        let (manager, rx) = DownloadManager::new();
        let active_handle = manager.active_count_handle();
        assert_eq!(manager.active_count(), 0);

        let root = temp_test_dir("dl");
        let mut tokens = Vec::new();
        for _ in 0..3 {
            let job = Job::new("not-a-valid-url", "Video", &root, "Best");
            tokens.push(manager.enqueue(job));
        }
        manager.cancel_all();
        assert!(tokens.iter().all(CancelToken::is_cancelled));

        let mut terminal = 0;
        while terminal < 3 {
            match rx.recv_timeout(Duration::from_secs(5)).unwrap() {
                DownloadEvent::Finished { .. } | DownloadEvent::Failed { .. } => {
                    terminal += 1;
                }
                DownloadEvent::Started { .. } | DownloadEvent::Progress { .. } => {}
            }
        }

        assert_eq!(manager.active_count(), 0);
        assert_eq!(active_handle.load(Ordering::SeqCst), 0);
        let _ = fs::remove_dir_all(&root);
    }
}
