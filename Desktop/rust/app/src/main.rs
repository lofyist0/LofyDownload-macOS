use std::path::{Path, PathBuf};
use std::process::ExitCode;

fn resolve_app_root() -> PathBuf {
    let exe_dir = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(Path::to_path_buf))
        .unwrap_or_else(|| PathBuf::from("."));
    let target_dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("target");
    if exe_dir.starts_with(&target_dir) {
        return PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."));
    }
    exe_dir
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args_os()
        .skip(1)
        .map(|s| s.to_string_lossy().into_owned())
        .collect();
    let root = resolve_app_root();
    let code = lofy_bridge_core::run_host_cli(&args, &root);
    ExitCode::from((code & 0xff) as u8)
}
