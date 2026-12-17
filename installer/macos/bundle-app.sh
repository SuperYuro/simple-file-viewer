#!/usr/bin/env bash
# Assemble a minimal .app bundle for macOS distribution.
#
# The app dlopen()s libpdfium.dylib from its own directory at runtime
# (see src/pdf.rs), so the library is placed next to the executable inside
# Contents/MacOS/. The bundle is ad-hoc signed (no Developer ID required);
# this is enough to run on Apple Silicon.
#
# Usage:
#   bundle-app.sh --binary PATH --dylib PATH --version X.Y.Z --out PATH.app

set -euo pipefail

usage() {
	cat >&2 <<EOF
Usage: $(basename "$0") --binary PATH --dylib PATH --version X.Y.Z --out PATH
  --binary   path to the built simple-file-viewer executable
  --dylib    path to libpdfium.dylib (downloaded by build.rs next to the exe)
  --version  bundle version (CFBundleShortVersionString / CFBundleVersion)
  --out      output path of the .app bundle (created/replaced)
EOF
	exit 2
}

binary="" dylib="" version="" out=""
while [[ $# -gt 0 ]]; do
	case "$1" in
	--binary) binary="$2"; shift 2 ;;
	--dylib) dylib="$2"; shift 2 ;;
	--version) version="$2"; shift 2 ;;
	--out) out="$2"; shift 2 ;;
	*) usage ;;
	esac
done

[[ -n "$binary" && -n "$dylib" && -n "$version" && -n "$out" ]] || usage
[[ -f "$binary" ]] || { echo "error: binary not found: $binary" >&2; exit 1; }
[[ -f "$dylib" ]] || { echo "error: dylib not found: $dylib" >&2; exit 1; }

bundle="${out%/}"
rm -rf "$bundle"
mkdir -p "$bundle/Contents/MacOS" "$bundle/Contents/Resources"

cp "$binary" "$bundle/Contents/MacOS/simple-file-viewer"
chmod +x "$bundle/Contents/MacOS/simple-file-viewer"
cp "$dylib" "$bundle/Contents/MacOS/libpdfium.dylib"

cat >"$bundle/Contents/Info.plist" <<EOF
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
	<key>CFBundleName</key>
	<string>Simple File Viewer</string>
	<key>CFBundleDisplayName</key>
	<string>Simple File Viewer</string>
	<key>CFBundleExecutable</key>
	<string>simple-file-viewer</string>
	<key>CFBundleIdentifier</key>
	<string>io.github.superyuro.simple-file-viewer</string>
	<key>CFBundleInfoDictionaryVersion</key>
	<string>6.0</string>
	<key>CFBundlePackageType</key>
	<string>APPL</string>
	<key>CFBundleShortVersionString</key>
	<string>${version}</string>
	<key>CFBundleVersion</key>
	<string>${version}</string>
	<key>LSMinimumSystemVersion</key>
	<string>11.0</string>
	<key>NSHighResolutionCapable</key>
	<true/>
	<key>LSApplicationCategoryType</key>
	<string>public.app-category.productivity</string>
</dict>
</plist>
EOF

# Ad-hoc signatures: the dylib first, then the bundle (signs the main
# executable). No Developer ID / notarization, so users must allow the app
# once via right-click -> Open (Gatekeeper).
codesign --force --sign - "$bundle/Contents/MacOS/libpdfium.dylib"
codesign --force --sign - "$bundle"

echo "Created $bundle (version ${version})"