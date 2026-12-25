#!/usr/bin/env bash
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"

VERSION="$(python3 -c '
import json
print(json.load(open("Extension/manifest.json", encoding="utf-8"))["version"])
')"
echo "=== Building LofyDownloader macOS Universal v${VERSION} ==="

rustup target add aarch64-apple-darwin x86_64-apple-darwin

echo "=== Building LofyBridge (arm64 + x86_64) ==="
(cd Desktop/rust/app && cargo build --release --target aarch64-apple-darwin)
(cd Desktop/rust/app && cargo build --release --target x86_64-apple-darwin)

echo "=== Building LofyDownloader (arm64 + x86_64) ==="
(cd Desktop/rust/lofy-desktop && cargo build --release --target aarch64-apple-darwin)
(cd Desktop/rust/lofy-desktop && cargo build --release --target x86_64-apple-darwin)

DIST="$ROOT/dist"
STAGE="$DIST/dmg-stage"
APP="$STAGE/LofyDownloader.app"
rm -rf "$DIST"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources/Extension"

echo "=== Creating Universal Mach-O binaries with lipo ==="
lipo -create \
  "Desktop/rust/lofy-desktop/target/aarch64-apple-darwin/release/LofyDownloader" \
  "Desktop/rust/lofy-desktop/target/x86_64-apple-darwin/release/LofyDownloader" \
  -output "$APP/Contents/MacOS/LofyDownloader"
chmod +x "$APP/Contents/MacOS/LofyDownloader"

lipo -create \
  "Desktop/rust/app/target/aarch64-apple-darwin/release/bridge" \
  "Desktop/rust/app/target/x86_64-apple-darwin/release/bridge" \
  -output "$APP/Contents/MacOS/LofyBridge"
chmod +x "$APP/Contents/MacOS/LofyBridge"

lipo -info "$APP/Contents/MacOS/LofyDownloader"
lipo -info "$APP/Contents/MacOS/LofyBridge"

echo "=== Copying Chrome & Firefox Extensions v${VERSION} ==="
mkdir -p "$APP/Contents/Resources/Extension-Firefox"
cp -R Extension/. "$APP/Contents/Resources/Extension/"
cp -R Extension-Firefox/. "$APP/Contents/Resources/Extension-Firefox/"

echo "=== Generating AppIcon.icns ==="
ICONSET="$DIST/AppIcon.iconset"
BASE_PNG="$DIST/icon_base.png"
mkdir -p "$ICONSET"
python3 - "$ROOT/Desktop/Lofy.ico" "$ROOT/Extension/128.png" "$BASE_PNG" << 'PY'
import struct, sys

ico_path, fallback_path, out_path = sys.argv[1], sys.argv[2], sys.argv[3]
data = open(ico_path, "rb").read()
best = None
if len(data) >= 6:
    count = struct.unpack_from("<H", data, 4)[0]
    for i in range(count):
        off = 6 + i * 16
        if off + 16 > len(data):
            break
        w_byte, h_byte, _, _, _, _, size, data_off = struct.unpack_from("<BBBBHHII", data, off)
        w = 256 if w_byte == 0 else w_byte
        h = 256 if h_byte == 0 else h_byte
        frame = data[data_off:data_off + size]
        if frame.startswith(b"\x89PNG"):
            score = w * h
            if best is None or score > best[0]:
                best = (score, frame)

if best is not None:
    open(out_path, "wb").write(best[1])
else:
    open(out_path, "wb").write(open(fallback_path, "rb").read())
PY

for sz in 16 32 128 256 512; do
  sips -z "$sz" "$sz" "$BASE_PNG" --out "$ICONSET/icon_${sz}x${sz}.png" >/dev/null
  sz2=$((sz * 2))
  sips -z "$sz2" "$sz2" "$BASE_PNG" --out "$ICONSET/icon_${sz}x${sz}@2x.png" >/dev/null
done
iconutil -c icns "$ICONSET" -o "$APP/Contents/Resources/AppIcon.icns"

echo "=== Writing Info.plist ==="
cat > "$APP/Contents/Info.plist" << EOF
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>CFBundleDevelopmentRegion</key>
    <string>en</string>
    <key>CFBundleDisplayName</key>
    <string>LofyDownloader</string>
    <key>CFBundleExecutable</key>
    <string>LofyDownloader</string>
    <key>CFBundleIconFile</key>
    <string>AppIcon</string>
    <key>CFBundleIdentifier</key>
    <string>com.lofy.downloader</string>
    <key>CFBundleInfoDictionaryVersion</key>
    <string>6.0</string>
    <key>CFBundleName</key>
    <string>LofyDownloader</string>
    <key>CFBundlePackageType</key>
    <string>APPL</string>
    <key>CFBundleShortVersionString</key>
    <string>${VERSION}</string>
    <key>CFBundleVersion</key>
    <string>${VERSION}</string>
    <key>LSMinimumSystemVersion</key>
    <string>12.0</string>
    <key>NSHighResolutionCapable</key>
    <true/>
</dict>
</plist>
EOF

echo "=== Ad-hoc signing LofyDownloader.app ==="
codesign --force --deep --sign - "$APP"
codesign --verify --verbose=2 "$APP"

echo "=== Smoke-testing LofyBridge (ping + version) ==="
python3 - "$APP/Contents/MacOS/LofyBridge" "$VERSION" << 'PY'
import json, struct, subprocess, sys

bridge, expected_ver = sys.argv[1], sys.argv[2]
origin = "chrome-extension://bnjngogjkdgjanamfaikiphkogpppjhi/"

def call(payload):
    raw = payload.encode("utf-8")
    frame = struct.pack("<I", len(raw)) + raw
    proc = subprocess.run([bridge, origin], input=frame, stdout=subprocess.PIPE, stderr=subprocess.PIPE, check=True)
    assert len(proc.stdout) >= 4, f"short reply: {proc.stdout!r}"
    rlen = struct.unpack("<I", proc.stdout[:4])[0]
    return json.loads(proc.stdout[4:4 + rlen].decode("utf-8"))

ping = call('"ping"')
print("BRIDGE_PING:", ping)
assert ping["ok"] is True, ping

ver = call('{"type":"version"}')
print("BRIDGE_VERSION:", ver)
assert ver["ok"] is True and ver["message"] == expected_ver, ver
PY

echo "=== Adding Applications link, Extension copy, Setup-Tools.command, and README ==="
ln -s /Applications "$STAGE/Applications"
cp -R Extension "$STAGE/Extension"
cp -R Extension-Firefox "$STAGE/Extension-Firefox"

cat > "$STAGE/Setup-Tools.command" << 'EOF'
#!/usr/bin/env bash
set -e
echo "=== LofyDownloader macOS Setup ==="

if ! command -v brew >/dev/null 2>&1; then
  echo "Homebrew is not installed."
  echo "Install Homebrew from https://brew.sh and re-run this script."
  echo "Press Enter to exit..."
  read -r _
  exit 1
fi

echo "Installing / checking yt-dlp and ffmpeg..."
brew list yt-dlp >/dev/null 2>&1 || brew install yt-dlp
brew list ffmpeg >/dev/null 2>&1 || brew install ffmpeg

if [ -d "/Applications/LofyDownloader.app" ]; then
  echo "Removing quarantine flag from /Applications/LofyDownloader.app..."
  xattr -dr com.apple.quarantine "/Applications/LofyDownloader.app" 2>/dev/null || true
  echo "Registering Chrome Native Messaging bridge..."
  "/Applications/LofyDownloader.app/Contents/MacOS/LofyBridge" install
else
  SCRIPT_DIR="$(cd "$(dirname "$0")" && pwd)"
  if [ -d "$SCRIPT_DIR/LofyDownloader.app" ]; then
    xattr -dr com.apple.quarantine "$SCRIPT_DIR/LofyDownloader.app" 2>/dev/null || true
    "$SCRIPT_DIR/LofyDownloader.app/Contents/MacOS/LofyBridge" install
  fi
fi

echo ""
echo "Done! Next:"
echo "1. Open LofyDownloader from /Applications"
echo "2. In Chrome open chrome://extensions -> Developer Mode -> Load unpacked"
echo "3. Select /Applications/LofyDownloader.app/Contents/Resources/Extension"
echo "   (or right-click LofyDownloader.app -> Show Package Contents -> Contents/Resources/Extension)"
echo "Press Enter to close..."
read -r _
EOF
chmod +x "$STAGE/Setup-Tools.command"

cat > "$STAGE/README-macOS.txt" << EOF
LofyDownloader v${VERSION} — macOS Universal (Apple Silicon + Intel)

TR — Kurulum:
1. LofyDownloader.app uygulamasını Applications klasörüne sürükle.
2. İlk açılışta macOS uyarı verirse: sağ tık > Aç (veya Terminal'de:
   xattr -dr com.apple.quarantine /Applications/LofyDownloader.app)
3. yt-dlp, FFmpeg ve tarayıcı bağlantısını kurmak için Setup-Tools.command dosyasına çift tıkla
   (Homebrew gerekir: https://brew.sh).
4. Chrome/Brave/Edge/Arc için chrome://extensions > Geliştirici modu > Paketlenmemiş öğe yükle
   ile bu DMG'deki Extension klasörünü (veya uygulama içindeki Contents/Resources/Extension) seç.

EN — Setup:
1. Drag LofyDownloader.app into Applications.
2. On first launch, if Gatekeeper warns, right-click > Open (or run:
   xattr -dr com.apple.quarantine /Applications/LofyDownloader.app)
3. Double-click Setup-Tools.command to install yt-dlp & ffmpeg via Homebrew and register the browser bridge.
4. Load the unpacked Chrome extension from the Extension folder (or Contents/Resources/Extension).
EOF

echo "=== Packaging DMG, ZIP, and Firefox XPI ==="
DMG_NAME="LofyDownloader-macOS-Universal.dmg"
ZIP_NAME="LofyDownloader-macOS-Universal.zip"
XPI_NAME="LofyDownloader-Firefox.xpi"

hdiutil create \
  -volname "LofyDownloader" \
  -srcfolder "$STAGE" \
  -ov \
  -format UDZO \
  "$DIST/$DMG_NAME"

(cd "$STAGE" && zip -qry "$DIST/$ZIP_NAME" LofyDownloader.app Extension Extension-Firefox Setup-Tools.command README-macOS.txt)
(cd "$ROOT/Extension-Firefox" && zip -qry "$DIST/$XPI_NAME" .)

(cd "$DIST" && shasum -a 256 "$DMG_NAME" "$ZIP_NAME" "$XPI_NAME" > SHA256SUMS.txt)
cat "$DIST/SHA256SUMS.txt"
ls -lh "$DIST/$DMG_NAME" "$DIST/$ZIP_NAME" "$DIST/$XPI_NAME"
echo "=== macOS build complete ==="
