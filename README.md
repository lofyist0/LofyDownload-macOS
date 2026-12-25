# LofyDownloader (macOS Universal)

Pure Rust (`egui`/`eframe`) desktop media downloader and browser Native Messaging bridge (`LofyBridge`) built for macOS **Universal** (Apple Silicon `arm64` + Intel `x86_64`).

## What's New in v3.4.0
- **Animated Hashira Elemental Effects:** Live background and foreground particle animations unique to each of the 9 Hashira themes (Giyu rain & ripples, Rengoku fire & embers, Shinobu fluttering butterflies, Tengen soundwaves & starbursts, Mitsuri sakura petals & hearts, Muichiro drifting mist, Gyomei levitating mineral shards & prayer dust, Sanemi wind gusts & tumbling leaves, Obanai slithering serpent ribbons).
- **7 ColorHunt Dark Themes:** Deep Ocean, Sunset Retro, Emerald Forest, Crimson Rose, Midnight Indigo, Cyberpunk Neon, and Warm Espresso synced across desktop and browser extensions.
- **Firefox Support:** Full Firefox Native Messaging host registration (`lofydownloader@lofy.dev`), Firefox MV3 extension (`Extension-Firefox`), and packaged `LofyDownloader-Firefox.xpi`.

## Download & Setup
1. Download `LofyDownloader-macOS-Universal.dmg` (or `.zip`) from [Releases](https://github.com/lofyist0/LofyDownload-macOS/releases/latest).
2. Drag `LofyDownloader.app` into **Applications**.
3. Run `Setup-Tools.command` to install `yt-dlp` and `ffmpeg` via Homebrew and register the browser bridge (Chrome, Chromium, Brave, Edge, Arc, Firefox).
4. **Chrome / Chromium / Brave / Edge / Arc:** Open `chrome://extensions` → enable **Developer mode** → **Load unpacked** → select `Extension` from the DMG (or `/Applications/LofyDownloader.app/Contents/Resources/Extension`).
5. **Firefox:**
   - For temporary testing in standard Firefox: open `about:debugging#/runtime/this-firefox` → **Load Temporary Add-on…** → select `Extension-Firefox/manifest.json`.
   - For permanent unsigned install: use **Firefox Developer Edition** with `xpinstall.signatures.required = false` and install `LofyDownloader-Firefox.xpi` (or self-sign the `.xpi` on AMO).

## Notes
- Builds are ad-hoc signed. On first launch, right-click **Open** if Gatekeeper warns (or run `xattr -dr com.apple.quarantine /Applications/LofyDownloader.app`).
- Includes passive MV3 `webRequest` stream detection (HLS/DASH/MP4), browser header forwarding (`Referer`, `Origin`, `User-Agent`, `Cookie`, `Accept-Language`), and automatic HTTP 403 `yt-dlp --impersonate chrome` retry.
