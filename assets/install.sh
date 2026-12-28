#!/bin/sh
# Install kingsmerchant into ~/.local (binary + .desktop + icon). Run from the repo
# root after `cargo build --release`. See assets/INSTALL.md for details.
set -eu

repo_root=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
bin="$repo_root/target/release/kingsmerchant"

if [ ! -x "$bin" ]; then
    echo "error: $bin not found — run 'cargo build --release' first" >&2
    exit 1
fi

missing=
for pair in xclip:xclip wl-paste:wl-clipboard xdotool:xdotool xdg-open:xdg-utils; do
    command -v "${pair%%:*}" >/dev/null 2>&1 || missing="$missing ${pair#*:}"
done
if [ -n "$missing" ]; then
    echo "Installing required tools:$missing"
    # shellcheck disable=SC2086
    if command -v pacman >/dev/null 2>&1; then
        sudo pacman -S --needed $missing
    elif command -v apt-get >/dev/null 2>&1; then
        sudo apt-get install $missing
    elif command -v dnf >/dev/null 2>&1; then
        sudo dnf install $missing
    elif command -v zypper >/dev/null 2>&1; then
        sudo zypper install $missing
    else
        false
    fi || { echo "error: install these with your package manager, then run this again:$missing" >&2; exit 1; }
fi

install -Dm755 "$bin" "$HOME/.local/bin/kingsmerchant"
install -Dm644 "$repo_root/assets/kingsmerchant.desktop" \
    "$HOME/.local/share/applications/kingsmerchant.desktop"
install -Dm644 "$repo_root/assets/kingsmerchant.svg" \
    "$HOME/.local/share/icons/hicolor/scalable/apps/kingsmerchant.svg"

update-desktop-database "$HOME/.local/share/applications" 2>/dev/null || true
kbuildsycoca6 2>/dev/null || true

echo "Installed kingsmerchant to ~/.local."
case ":$PATH:" in
    *":$HOME/.local/bin:"*) ;;
    *) echo "note: add ~/.local/bin to your PATH to run 'kingsmerchant' directly." ;;
esac
echo "If global hotkeys don't work, add yourself to the 'input' group:"
echo "  sudo usermod -aG input \"\$USER\"   (then restart your computer)"
