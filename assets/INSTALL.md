# Installing kingsmerchant (KDE Plasma 6 Wayland)

There are ready-made packages for Arch, Debian, Kubuntu, Fedora KDE, openSUSE and
Bazzite: see the [README](../README.md#-install). GNOME (stock Ubuntu and Fedora)
and Cinnamon (Linux Mint) are not supported yet.

The steps below build from source and install the binary, the launcher entry, and
the icon into your user prefix (`~/.local`). Run from the repo root.

## 1. Build the release binary

```sh
cargo build --release
# → target/release/kingsmerchant
```

## 2. Install (binary + .desktop + icon)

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

## 3. Run

Launch **kingsmerchant** from the KDE app launcher (or just run `kingsmerchant`). It starts
hidden with a tray icon (a hooded merchant on a coin). Hover an item in POE2 and press
**Ctrl+C** to pop the price check; open **Settings** from the tray menu or the
gear button on the popup. Settings live in `~/.config/kingsmerchant/config.json` and
hot-reload when you edit them (only a realm change needs a restart).

## Access to `/dev/uinput`

The app types chat commands for you, such as `/hideout` or an invite. The Arch, `.deb`
and `.rpm` packages set this up, and so do most Steam packages.

With the AppImage or a source build, KDE may ask about **Remote Control** when the app
starts. Tick "Always allow" and choose **Allow**. If you would rather not be asked, or
the Whisper and Invite buttons do nothing, run this once and restart the app:

```sh
echo 'KERNEL=="uinput", SUBSYSTEM=="misc", TAG+="uaccess", OPTIONS+="static_node=uinput"' |
  sudo tee /etc/udev/rules.d/70-kingsmerchant-uinput.rules
sudo modprobe uinput
sudo udevadm control --reload
sudo udevadm trigger --action=change --sysname-match=uinput
```

## If the hotkeys do nothing

The app can also read the keyboard directly. For that, your user must be in the
`input` group:

```sh
sudo usermod -aG input "$USER"
```

On Bazzite, run `ujust add-user-to-input-group add` instead.

**Restart your computer** (logging out is often not enough), then switch on **Read the
keyboard directly** in Settings, next to the hotkeys.
