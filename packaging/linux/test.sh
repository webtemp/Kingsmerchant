#!/usr/bin/env bash
# docker run --rm --cap-add SYS_ADMIN -v "$PWD":/src:ro debian:13 /src/packaging/linux/test.sh
set -euo pipefail

src=$(cd "$(dirname "$0")/../.." && pwd)
dist=$src/dist
source /etc/os-release
export DEBIAN_FRONTEND=noninteractive
cd "$(mktemp -d)"

fail() {
    echo "::error::$PRETTY_NAME: $*"
    exit 1
}

definitions=$HOME/.cache/kingsmerchant/definitions
mkdir -p "$definitions"
cp "$src/crates/trade-api/tests/fixtures/api/data_stats.json" "$definitions/stats.json"
cp "$src/crates/trade-api/tests/fixtures/api/data_items.json" "$definitions/items.json"
echo '{"result":[{"id":"Currency","label":"Currency","entries":[{"id":"divine","text":"Divine Orb"}]}]}' \
    > "$definitions/static.json"

# No network, or the app would contact the trade site. Without Wayland it must stop at connecting.
starts() {
    local output
    output=$(unshare --net timeout 30 "$@" 2>&1 || true)
    grep -q "connect to Wayland" <<< "$output" || fail "$* does not start: $output"
}

install -m755 "$dist"/kingsmerchant-*.AppImage app.AppImage
./app.AppImage --appimage-extract > /dev/null
missing=$(ldd squashfs-root/usr/bin/* | sed -n 's/^\s*\(\S*\) .*not found.*/\1/p' | sort -u)
for lib in $missing; do
    case $lib in
    libxkbcommon.so.0 | libwayland-client.so.0) ;; # every KDE desktop has these
    *) fail "the AppImage lacks $lib" ;;
    esac
done

case " $ID ${ID_LIKE:-} " in
*" debian "*)
    apt-get update
    apt-get install -y "$dist"/*.deb
    remove=(apt-get purge -y)
    ;;
*" fedora "*)
    dnf install -y "$dist"/*.rpm
    remove=(dnf remove -y)
    ;;
*suse*)
    zypper --non-interactive install --allow-unsigned-rpm "$dist"/*.rpm
    remove=(zypper --non-interactive remove)
    ;;
esac

files=(
    /usr/bin/kingsmerchant
    /usr/share/applications/kingsmerchant.desktop
    /usr/share/icons/hicolor/scalable/apps/kingsmerchant.svg
    /usr/share/licenses/kingsmerchant/{LICENSE-MIT,GPL-3.0.txt,fonts}
    /usr/lib/udev/rules.d/80-kingsmerchant-uinput.rules
)
ls -d "${files[@]}" /usr/share/licenses/kingsmerchant/fonts/*
if ldd /usr/bin/kingsmerchant | grep "not found"; then fail "missing libraries"; fi
for lib in libwayland-client.so.0 libEGL.so.1; do
    grep -q "$lib" <(ldconfig -p) || fail "the package does not install $lib"
done
for tool in xclip wl-paste xdotool xdg-open; do
    command -v "$tool" || fail "the package does not install $tool"
done
starts kingsmerchant
starts squashfs-root/AppRun

"${remove[@]}" kingsmerchant
for file in "${files[@]}"; do
    [ ! -e "$file" ] || fail "$file is left after removing the package"
done
echo "$PRETTY_NAME: OK"
