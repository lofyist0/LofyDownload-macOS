//! Pure Rust port of `LofyDownload.Bridge` (`Bridge.cs` + `Origin.cs`).

pub mod appearance;
pub mod host;
pub mod order;
pub mod protocol;
pub mod registry;

pub use appearance::{default_appearance_path, read_appearance, read_appearance_from};
pub use host::{run_host, run_host_cli, spawn_desktop_app};
pub use order::Order;
pub use protocol::{is_ping_or_appearance, is_version_query, read_frame, write_reply};
#[cfg(not(windows))]
pub use registry::FIREFOX_REG_KEY;
pub use registry::{install_host, remove_host, CHROME_REG_KEY, CHROMIUM_REG_KEY, DEFAULT_REG_KEYS};

/// Allowed Chrome extension origin matching `LofyDownload.Origin.Value`.
pub const ORIGIN_VALUE: &str = "chrome-extension://bnjngogjkdgjanamfaikiphkogpppjhi/";

/// Allowed Firefox extension ID for WebExtension native messaging.
pub const FIREFOX_EXTENSION_ID: &str = "lofydownloader@lofy.dev";
