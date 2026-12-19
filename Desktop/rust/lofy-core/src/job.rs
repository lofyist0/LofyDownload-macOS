use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

/// Thread-safe cooperative cancellation token matching .NET `CancellationTokenSource`.
#[derive(Debug, Clone, Default)]
pub struct CancelToken {
    cancelled: Arc<AtomicBool>,
}

impl CancelToken {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn cancel(&self) {
        self.cancelled.store(true, Ordering::SeqCst);
    }

    pub fn is_cancelled(&self) -> bool {
        self.cancelled.load(Ordering::SeqCst)
    }
}

/// Download job metadata matching `LofyDownload.Job` (`Core.cs`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Job {
    pub id: String,
    pub url: String,
    pub mode: String,
    pub folder: PathBuf,
    pub quality: String,
    pub referrer: Option<String>,
    pub title: Option<String>,
    pub headers: BTreeMap<String, String>,
    pub file_path: Option<PathBuf>,
    pub error: Option<String>,
    pub state: String,
    pub detail: String,
    pub percent: i32,
}

impl Job {
    pub fn new(
        url: impl Into<String>,
        mode: impl Into<String>,
        folder: impl Into<PathBuf>,
        quality: impl Into<String>,
    ) -> Self {
        Self {
            id: uuid::Uuid::new_v4().simple().to_string(),
            url: url.into(),
            mode: mode.into(),
            folder: folder.into(),
            quality: quality.into(),
            referrer: None,
            title: None,
            headers: BTreeMap::new(),
            file_path: None,
            error: None,
            state: "Queued".to_owned(),
            detail: String::new(),
            percent: 0,
        }
    }

    /// Returns the file name of `file_path` when present, otherwise `url`.
    pub fn name(&self) -> String {
        match &self.file_path {
            Some(path) if !path.as_os_str().is_empty() => path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| self.url.clone()),
            _ => self.url.clone(),
        }
    }
}
