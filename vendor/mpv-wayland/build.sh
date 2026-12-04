#!/usr/bin/env bash
set -euo pipefail

if [[ $# -ne 1 ]]; then
    echo "Usage: bash vendor/mpv-wayland/build.sh OUTPUT_DIRECTORY" >&2
    exit 2
fi

recipe=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)
mkdir -p -- "$1"
output=$(cd -- "$1" && pwd)
work=$(mktemp -d "$output/.mpv-wayland.XXXXXXXX")
trap 'rm -rf -- "$work"' EXIT

base=b0841e8c4d156b8403dc1876c4cbd9011eb583f3
patched_tree=d9b1911ad6db06abbe1c306e22da8335be34b73b
source="$work/source"
git init -q --object-format=sha1 "$source"
git -C "$source" fetch -q --no-tags --depth=1 https://github.com/mpv-player/mpv.git "$base"
git -C "$source" -c advice.detachedHead=false checkout -q --detach "$base"
git -C "$source" apply --index --whitespace=error "$recipe/embedded-wayland.patch"
git -C "$source" apply --index --whitespace=error "$recipe/wayland-fallback-teardown.patch"
git -C "$source" apply --index --whitespace=error "$recipe/wayland-pacing.patch"
git -C "$source" apply --index --whitespace=error "$recipe/wayland-shaders.patch"
git -C "$source" apply --index --whitespace=error "$recipe/wayland-shader-device.patch"
git -C "$source" apply --index --whitespace=error "$recipe/wayland-presentation-clock.patch"
if [[ $(git -C "$source" write-tree) != "$patched_tree" ]]; then
    echo "The Wayland libmpv patch does not reproduce the pinned source tree." >&2
    exit 1
fi

meson setup "$work/build" "$source" --buildtype=release \
    -Dcplayer=false -Dlibmpv=true -Dwayland=enabled -Ddmabuf-wayland=enabled \
    -Degl-wayland=enabled -Dvaapi=enabled -Dlua=disabled -Djavascript=disabled
meson compile -C "$work/build"

library="$work/build/libmpv.so.2"
nm -D --defined-only "$library" | awk '
    $NF ~ /^mpv_rustyfin_wayland_host_v2(@.*)?$/ { host = 1 }
    $NF ~ /^mpv_rustyfin_wayland_shader_v1(@.*)?$/ { shader = 1 }
    $NF ~ /^mpv_rustyfin_wayland_shader_auto_v1(@.*)?$/ { auto_device = 1 }
    END { exit !(host && shader && auto_device) }
'
install -m 644 -- "$library" "$work/libmpv-rustyfin.so.2"
strip --strip-unneeded "$work/libmpv-rustyfin.so.2"
mv -f -- "$work/libmpv-rustyfin.so.2" "$output/libmpv-rustyfin.so.2"
