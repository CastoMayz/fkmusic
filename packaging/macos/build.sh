#!/bin/sh
set -eu

if [ "$(uname -s)" != Darwin ]; then
    printf '%s\n' 'Для упаковки нужна macOS.' >&2
    exit 1
fi
arch=$(uname -m)
case "$arch" in
    arm64) target=aarch64-apple-darwin ;;
    x86_64) target=x86_64-apple-darwin ;;
    *) printf 'Неподдерживаемая архитектура: %s\n' "$arch" >&2; exit 1 ;;
esac

cd "$(dirname "$0")/../.."
root=$PWD
export MACOSX_DEPLOYMENT_TARGET=14.0
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$root/target}"
cargo build --locked --release --target "$target" --bin fkmusic

version=$(sed -n 's/^version = "\([^"]*\)"$/\1/p' Cargo.toml)
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
app="$work/fkmusic.app"
resources="$app/Contents/Resources"
archive="fkmusic-macos-$arch.zip"
mkdir -p "$app/Contents/MacOS" "$resources" "$root/target/macos"
install -m 755 "$CARGO_TARGET_DIR/$target/release/fkmusic" "$app/Contents/MacOS/fkmusic"
install -m 644 "$root/packaging/macos/Info.plist" "$app/Contents/Info.plist"
install -m 644 "$root/assets/fonts/manrope/OFL.txt" "$resources/Manrope-OFL.txt"
if [ -f "$root/LICENSE" ]; then
    install -m 644 "$root/LICENSE" "$resources"
fi
"$root/packaging/macos/bundle-runtime.sh" "$work" "$resources" "$target"
/usr/libexec/PlistBuddy -c "Add :LSMinimumSystemVersion string $MACOSX_DEPLOYMENT_TARGET" \
    -c "Add :CFBundleShortVersionString string $version" \
    -c "Add :CFBundleVersion string $version" "$app/Contents/Info.plist"
plutil -lint "$app/Contents/Info.plist"
lipo "$app/Contents/MacOS/fkmusic" -verify_arch "$arch"
codesign --force --sign - "$app"
codesign --verify --deep --strict "$app"

/usr/bin/ditto -c -k --keepParent "$app" "$work/$archive"
mv -f "$work/$archive" "$root/target/macos/$archive"
(
    cd "$root/target/macos"
    shasum -a 256 "$archive" >"$archive.sha256"
)
printf 'Сборка готова: %s\n' "$root/target/macos/$archive"
