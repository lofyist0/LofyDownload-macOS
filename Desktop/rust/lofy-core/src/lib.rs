//! Pure Rust port of `LofyDownload` `Core.cs`, `Updates.cs`, and `Channel.cs`.

pub mod channel;
pub mod fs_util;
pub mod image;
pub mod job;
pub mod media;
pub mod updates;

use std::fs;
use std::path::PathBuf;

pub use fs_util::{
    atomic_write, dotnet_split_ext, find_tool, find_tool_in_dirs, finish_file, home_dir, safe_name,
    valid_url,
};
pub use image::download_image;
pub use job::{CancelToken, Job};
pub use media::{media_download, media_download_with_tools, ToolPaths};
pub use updates::{compare_versions, ReleaseNote};

/// Top-level download dispatcher matching `Core.Download`.
pub fn download<F>(job: &Job, cancel: &CancelToken, report: F) -> Result<PathBuf, String>
where
    F: FnMut(i32, &str) + Send,
{
    if !valid_url(&job.url) {
        return Err("Enter a valid HTTP or HTTPS link.".to_owned());
    }
    fs::create_dir_all(&job.folder).map_err(|e| e.to_string())?;
    if job.mode != "Image" {
        return media_download(job, cancel, report);
    }
    download_image(job, cancel)
}
