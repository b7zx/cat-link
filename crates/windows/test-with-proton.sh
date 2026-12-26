#!/bin/bash
# Runs the Windows tests on Linux with Proton, on a display nobody sees. Presses keys only in there.
#   crates/windows/test-with-proton.sh [PROTON FOLDER]
# Needs KDE's kwin_wayland, and `rustup target add x86_64-pc-windows-gnu`.
set -eu
if [ "${1:-}" = inside ]; then
    code=0
    for test in $CATLINK_TESTS; do timeout 60 "$CATLINK_WINE" "$test" --include-ignored $(case $test in *catlink_windows*) echo --test-threads=1 ;; esac) || code=1; done
    wineserver -k || true
    echo $code > "$CATLINK_RESULT"
    exit
fi
cd "$(dirname "$0")/../.."
proton=${1:-$(ls -d ~/.local/share/Steam/compatibilitytools.d/GE-Proton*/ | sort -V | tail -1)}
files=$(realpath "$proton")/files
home=$(mktemp -d /tmp/catlink-proton.XXXX)
trap 'rm -rf "$home"' EXIT
mkdir -m 700 "$home/run"
# Proton brings a Windows folder that's ready to use. Its links are relative, so they have to be made anew.
cp -r "$files/share/default_pfx" "$home/prefix"
(cd "$home/prefix" && find . -path ./dosdevices -prune -o -type l -lname '[!/]*' -print) | while read -r link; do
    ln -sfn "$(realpath -m "$files/share/default_pfx/$link")" "$home/prefix/$link"
done
mkdir -p "$home/prefix/dosdevices"
ln -sfn ../drive_c "$home/prefix/dosdevices/c:"
ln -sfn / "$home/prefix/dosdevices/z:"
CATLINK_TESTS=$(cargo test --no-run -p catlink-core -p catlink-chromium -p catlink-windows -p cat-link --lib --target x86_64-pc-windows-gnu 2>&1 |
    tee /dev/stderr | sed -n 's/.*(\(target.*\.exe\))/\1/p')
export CATLINK_TESTS CATLINK_WINE="$files/bin/wine" CATLINK_RESULT="$home/result"
export PATH="$files/bin:$PATH" WINEPREFIX="$home/prefix" WINEDLLOVERRIDES="mscoree,mshtml=;winemenubuilder.exe=d" WINEDEBUG=-all
export XDG_RUNTIME_DIR="$home/run"
env -u DISPLAY -u WAYLAND_DISPLAY dbus-run-session kwin_wayland --virtual --width 1280 --height 800 --xwayland \
    --socket catlink --exit-with-session "bash $PWD/crates/windows/test-with-proton.sh inside" 2> /dev/null || true
exit "$(cat "$home/result" 2> /dev/null || echo 1)"
