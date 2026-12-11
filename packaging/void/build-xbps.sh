#!/bin/sh
# Builds the Void Linux package from the binary tarball, on Void (or in a Void container):
#   packaging/void/build-xbps.sh Lapse-2.4.0-x86_64.tar.gz out-dir
# Leaves lapse-<version>_1.x86_64.xbps and a repository index in out-dir, so it installs with
#   xbps-install --repository=out-dir lapse
set -e

tarball="$(realpath "$1")"
out="$(realpath -m "${2:-.}")"
version="$(basename "$tarball" | sed -n 's/^Lapse-\(.*\)-x86_64\.tar\.gz$/\1/p')"
[ -n "$version" ] || { echo "not a Lapse binary tarball: $tarball" >&2; exit 1; }

work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
tar -xzf "$tarball" -C "$work"
src="$work/Lapse-$version-x86_64"
dest="$work/destdir"
install -Dm755 "$src/lapse" "$dest/usr/bin/lapse"
install -Dm644 "$src/lapse.desktop" "$dest/usr/share/applications/lapse.desktop"
install -Dm644 "$src/icon.png" "$dest/usr/share/icons/hicolor/512x512/apps/lapse.png"
install -Dm644 "$src/lapse.svg" "$dest/usr/share/icons/hicolor/scalable/apps/lapse.svg"
install -Dm644 "$src/lapse-symbolic.svg" "$dest/usr/share/icons/hicolor/symbolic/apps/lapse-symbolic.svg"
install -Dm644 "$src/LICENSE" "$dest/usr/share/licenses/lapse/LICENSE"

# The libraries are loaded while Lapse runs, so they are listed by hand.
# Void's "ffmpeg" is an old 4.4 placeholder; ffmpeg6 provides /usr/bin/ffmpeg.
deps="glibc>=2.35 alsa-lib>=0 dbus-libs>=0 libglvnd>=0 libX11>=0 libXcursor>=0 libXi>=0
      libxkbcommon>=0 libXrandr>=0 wayland>=0 ffmpeg6>=0 gpu-screen-recorder>=0 mpv>=0
      xdg-desktop-portal>=0"

mkdir -p "$out"
cd "$out"
xbps-create -A x86_64 -n "lapse-${version}_1" \
    -s "Save the last moments of your game and trim clips" \
    -l "GPL-3.0-only" -H "https://github.com/canersin/Lapse" \
    -m "Ersin Can Karaca <canersinkaraca@gmail.com>" \
    -D "$(echo $deps)" \
    "$dest"
xbps-rindex -a "$out/lapse-${version}_1.x86_64.xbps"
