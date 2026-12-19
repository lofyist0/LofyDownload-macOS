fn main() {
    #[cfg(windows)]
    {
        println!("cargo:rerun-if-changed=../../Lofy.ico");
        let pkg = env!("CARGO_PKG_VERSION");
        let parts: Vec<u64> = pkg
            .split('.')
            .filter_map(|p| p.parse::<u64>().ok())
            .collect();
        let (maj, min, pat) = (
            parts.first().copied().unwrap_or(0),
            parts.get(1).copied().unwrap_or(0),
            parts.get(2).copied().unwrap_or(0),
        );
        let file_ver_num = (maj << 48) | (min << 32) | (pat << 16);
        let file_ver_str = format!("{pkg}.0");

        let mut res = winresource::WindowsResource::new();
        res.set_icon("../../Lofy.ico");
        res.set_version_info(winresource::VersionInfo::FILEVERSION, file_ver_num);
        res.set_version_info(winresource::VersionInfo::PRODUCTVERSION, file_ver_num);
        res.set("FileVersion", &file_ver_str);
        res.set("ProductVersion", &file_ver_str);
        if let Err(err) = res.compile() {
            println!("cargo:warning=winresource skipped icon embedding: {err}");
        }
    }
}
