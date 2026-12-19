# LofyDownloader (macOS Universal)

Pure Rust (egui/eframe) desktop media downloader and Chrome Native Messaging bridge (LofyBridge) built for macOS **Universal** (Apple Silicon rm64 + Intel x86_64), matching Windows 3.2.0.

## Download & Setup
1. Download LofyDownloader-macOS-Universal.dmg (or .zip) from [Releases](https://github.com/lofyist0/LofyDownload-macOS/releases/latest).
2. Drag LofyDownloader.app into **Applications**.
3. Run Setup-Tools.command to install yt-dlp and fmpeg via Homebrew and register the browser bridge (Chrome, Chromium, Brave, Edge, Arc).
4. In Chrome open chrome://extensions → enable **Developer mode** → **Load unpacked** → select Extension from the DMG (or /Applications/LofyDownloader.app/Contents/Resources/Extension).

## Notes
- Builds are ad-hoc signed. On first launch, right-click **Open** if Gatekeeper warns (or run xattr -dr com.apple.quarantine /Applications/LofyDownloader.app).
- Includes passive Chrome MV3 webRequest stream detection (HLS/DASH/MP4), browser header forwarding (Referer, Origin, User-Agent, Cookie, Accept-Language), and automatic HTTP 403 yt-dlp --impersonate chrome retry.