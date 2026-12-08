#!/bin/sh
set -eu

work=$1
resources=$2
target=$3
root=$(cd "$(dirname "$0")/../.." && pwd)
mkdir -p "$resources/bin" "$resources/licenses"

uv python install --no-bin --install-dir "$work/python" 3.13
python=$(find "$work/python" -path '*/bin/python3.13' -print | head -n 1)
if [ -z "$python" ]; then
    printf '%s\n' 'UV не установил Python 3.13.' >&2
    exit 1
fi
/usr/bin/ditto "$(dirname "$(dirname "$python")")" "$resources/python"
uv pip install --only-binary :all: --python "$resources/python/bin/python3.13" \
    --target "$resources/python/lib/python3.13/site-packages" \
    -r "$root/requirements-vk.txt" -r "$root/requirements-youtube.txt"

deno_version=2.9.8
case "$target" in
    aarch64-apple-darwin) deno_sha=9f0bf660393da2eaff044cdc7444cb08c73f235849b61d224d825a194ce7c98e ;;
    x86_64-apple-darwin) deno_sha=4b2f5edd2639b7470f034238b321d7002d8dfb4726d8558f52c17afac370eb2c ;;
    *) exit 1 ;;
esac
curl -fsSL "https://github.com/denoland/deno/releases/download/v$deno_version/deno-$target.zip" -o "$work/deno.zip"
printf '%s  %s\n' "$deno_sha" "$work/deno.zip" | shasum -a 256 -c -
/usr/bin/unzip -q "$work/deno.zip" -d "$resources/bin"
curl -fsSL "https://raw.githubusercontent.com/denoland/deno/v$deno_version/LICENSE.md" \
    -o "$resources/licenses/Deno.md"

ffmpeg_version=8.1.4
ffmpeg_sha=8155bdaf6640bfcec206d543a152832d1737a225eb64edf7d9e4f912f0f04bac
ffmpeg_archive="$work/ffmpeg-$ffmpeg_version.tar.xz"
curl -fsSL "https://ffmpeg.org/releases/ffmpeg-$ffmpeg_version.tar.xz" -o "$ffmpeg_archive"
printf '%s  %s\n' "$ffmpeg_sha" "$ffmpeg_archive" | shasum -a 256 -c -
tar -xf "$ffmpeg_archive" -C "$work"
(
    cd "$work/ffmpeg-$ffmpeg_version"
    ./configure --disable-autodetect --enable-securetransport --disable-x86asm \
        --disable-doc --disable-ffplay --disable-ffprobe --disable-avdevice
    make -s -j "$(sysctl -n hw.logicalcpu)" ffmpeg
    install -m 755 ffmpeg "$resources/bin/ffmpeg"
    install -m 644 COPYING.LGPLv2.1 "$resources/licenses/FFmpeg.txt"
)

# Resources can contain executables and extension modules with existing signatures.
find "$resources" -type f \( -name '*.dylib' -o -name '*.so' -o -perm -111 \) -exec sh -eu -c '
    for path do
        if /usr/bin/file -b "$path" | /usr/bin/grep -q Mach-O; then
            /usr/bin/codesign --force --sign - "$path"
        fi
    done
' sh {} +

env PATH=/usr/bin:/bin "$resources/python/bin/python3.13" -IB -c 'import curl_cffi, vkpymusic, ytmusicapi, yt_dlp'
env PATH=/usr/bin:/bin "$resources/bin/deno" --version
env PATH=/usr/bin:/bin "$resources/bin/ffmpeg" -hide_banner -protocols | grep -qw https
