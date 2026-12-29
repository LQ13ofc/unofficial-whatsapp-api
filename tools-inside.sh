#!/bin/sh
# Brings the static ffmpeg and ffplay that go inside the "-full" files, and checks what their publisher says of them.
# usage: tools-inside.sh FOLDER NAME   (NAME as in the releases: linux-x86_64, macos-arm64, windows-x86_64...)
set -eu
mkdir -p "$1"
cd "$1"

sum() { if command -v sha256sum >/dev/null; then sha256sum "$1"; else shasum -a 256 "$1"; fi | cut -d' ' -f1; }

# Downloads an address that may redirect, and checks it against the .sha256 beside where it ended.
bring() {
    end=$(curl -fsSL --retry 5 --retry-all-errors -o "$2" -w '%{url_effective}' "$1")
    want=$(curl -fsSL --retry 5 --retry-all-errors "$end.sha256" | cut -d' ' -f1 | tr -d '\r\n')
    [ "$(sum "$2")" = "$want" ] || { echo "$2 is not what was published: $end" >&2; exit 1; }
    echo "$end $want" >>FROM.txt
}

case "$2" in
windows-x86_64)
    bring https://www.gyan.dev/ffmpeg/builds/ffmpeg-release-essentials.zip all.zip
    7z e -y all.zip '*/bin/ffmpeg.exe' '*/bin/ffplay.exe' >/dev/null
    ffmpeg=ffmpeg.exe
    ;;
linux-*)
    # FFmpeg-Builds of BtbN: GPL, and with nothing that forbids giving it to others.
    case "$2" in *-arm64) name=ffmpeg-n8.1-latest-linuxarm64-gpl-8.1.tar.xz ;; *) name=ffmpeg-n8.1-latest-linux64-gpl-8.1.tar.xz ;; esac
    base=https://github.com/BtbN/FFmpeg-Builds/releases/download/latest
    curl -fsSL --retry 5 --retry-all-errors -o "$name" "$base/$name"
    want=$(curl -fsSL --retry 5 --retry-all-errors "$base/checksums.sha256" | awk -v n="$name" '$2 == n { print $1 }')
    [ "$(sum "$name")" = "$want" ] || { echo "$name is not what was published" >&2; exit 1; }
    echo "$base/$name $want" >>FROM.txt
    tar -xJf "$name" --strip-components=2 --wildcards '*/bin/ffmpeg' '*/bin/ffplay' || tar -xJf "$name" --strip-components=2 --wildcards '*/bin/ffmpeg'
    ffmpeg=ffmpeg
    ;;
*)
    os=${2%-*}
    case "$2" in *-arm64) arch=arm64 ;; *) arch=amd64 ;; esac
    for tool in ffmpeg ffplay; do
        bring "https://ffmpeg.martin-riedl.de/redirect/latest/$os/$arch/release/$tool.zip" "$tool.zip"
        unzip -oq "$tool.zip" "$tool"
        chmod +x "$tool"
    done
    ffmpeg=ffmpeg
    ;;
esac

"./$ffmpeg" -version >VERSION.txt
# A build marked nonfree may not be given to others.
if grep -q -- --enable-nonfree VERSION.txt; then
    # Not a failure: this system goes without the "-full" file.
    echo "::warning::the ffmpeg for $2 may not be distributed: no -full file for it"
    rm -f ffmpeg ffplay ffmpeg.exe ffplay.exe
    exit 0
fi
{
    echo "This program carries ffmpeg, and ffplay when one was published for this system. They are not part of it and are not under its license:"
    echo "FFmpeg (https://ffmpeg.org), under the GNU General Public License, version 3 or later"
    echo "(https://www.gnu.org/licenses/gpl-3.0.txt). Source: https://ffmpeg.org/download.html and the pages of who built them."
    echo
    echo "Built by (address and SHA-256 of what was brought):"
    cat FROM.txt
    echo
    cat VERSION.txt
} >FFMPEG-LICENSE.txt
