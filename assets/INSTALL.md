# Installing kingsmerchant (KDE Plasma 6 Wayland)

There are ready-made packages for Arch, Debian, Kubuntu, Fedora KDE, openSUSE and
Bazzite: see the [README](../README.md#-install). GNOME (stock Ubuntu and Fedora)
and Cinnamon (Linux Mint) are not supported yet.

The steps below build from source and install the binary, the launcher entry, and
the icon into your user prefix (`~/.local`). Run from the repo root.

## 1. First: input group (global hotkeys)

kingsmerchant reads keyboards directly via evdev for the global Ctrl+C hotkey,
which needs membership in the `input` group:

```sh
sudo usermod -aG input "$USER"
```

Then **restart your computer**. Logging out is often not enough.

### Access to `/dev/uinput`

The Whisper and Invite buttons type through `/dev/uinput`. The `.deb` and `.rpm`
set this up, and so do most Steam packages. With the AppImage or a source build,
if the buttons do nothing, run this once and restart:

```sh
echo 'KERNEL=="uinput", GROUP="input", MODE="0660", OPTIONS+="static_node=uinput"' |
  sudo tee /etc/udev/rules.d/80-kingsmerchant-uinput.rules
```

## 2. Build the release binary

```sh
cargo build --release
# → target/release/kingsmerchant
```

## 3. Install (binary + .desktop + icon)

The helper script does all three. If `xclip`, `wl-clipboard`, `xdotool` or `xdg-utils` is
missing, it installs them with your package manager (asks for `sudo`):

```sh
./assets/install.sh
```

Or do it by hand (install `xclip`, `wl-clipboard`, `xdotool` and `xdg-utils` first):

```sh
# Binary onto your PATH
install -Dm755 target/release/kingsmerchant ~/.local/bin/kingsmerchant

# Launcher entry + icon
install -Dm644 assets/kingsmerchant.desktop ~/.local/share/applications/kingsmerchant.desktop
install -Dm644 assets/kingsmerchant.svg \
  ~/.local/share/icons/hicolor/scalable/apps/kingsmerchant.svg

# Refresh the launcher / icon caches (so KDE picks them up)
update-desktop-database ~/.local/share/applications 2>/dev/null || true
kbuildsycoca6 2>/dev/null || true
```

Make sure `~/.local/bin` is on your `PATH` (most distros add it automatically).
If you keep the binary elsewhere, edit the `Exec=` line in the installed
`kingsmerchant.desktop` to the absolute path.

## 4. Run

Launch **kingsmerchant** from the KDE app launcher (or just run `kingsmerchant`). It starts
hidden with a tray icon (a hooded merchant on a coin). Hover an item in POE2 and press
**Ctrl+C** to pop the price check; open **Settings** from the tray menu or the
gear button on the popup. Settings live in `~/.config/kingsmerchant/config.json` and
hot-reload when you edit them (only a realm change needs a restart).
