<div align="center">

<img src="assets/kingsmerchant.svg" width="120" alt="Kingsmerchant logo" />

# Kingsmerchant

**A fast, native Path of Exile 2 price-check overlay for Linux.**
Built for KDE Plasma 6 on Wayland — no Electron, no browser, no stolen focus.

[![CI](https://github.com/webtemp/Kingsmerchant/actions/workflows/ci.yml/badge.svg)](https://github.com/webtemp/Kingsmerchant/actions/workflows/ci.yml)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE-MIT)
![KDE Plasma 6](https://img.shields.io/badge/KDE-Plasma%206-1d99f3?logo=kde&logoColor=white)
![Wayland](https://img.shields.io/badge/Wayland-wlr--layer--shell-44cc11)
![Rust 1.98+](https://img.shields.io/badge/Rust-1.98%2B-dea584?logo=rust&logoColor=white)

<img src="assets/screenshots/demo.gif" width="760" alt="A belt is priced at 5 divine with Ctrl+C, then at 25 divine with one more mod added" />

</div>

---

Hover an item in game, press **Ctrl+C**, and a translucent popup shows the
price estimate and the cheapest live listings — each with one-click
**Whisper / Invite / Hideout / Trade** actions. POE2 keeps keyboard focus the
whole time, and the overlay stays hidden until your first copy.

## ✨ Features

- ⚡ **Instant price check** — Ctrl+C on a hovered item shows a price estimate
  and cheapest listings, sampled live from the official trade API.
- 🖱️ **One-click trade actions** — Whisper, Invite, Hideout, and Trade per
  listing (copied to your clipboard, since Wayland blocks typing into POE2).
  Instant-Buyout listings also get **Teleport to hideout** when a `POESESSID`
  is set.
- 🎚️ **Detailed stat filters** — a live panel with a toggle per mod, per-mod
  minimum rolls, price range, rarity/resistance handling, and misc flags. Edits
  re-run the search automatically.
- 🔮 **What should I craft?** — add or swap a mod on a rare or magic item to see
  what it would sell for, or let the app try promising mods, ten at a time, and rank
  them by the price they add. It compares prices, not your odds of rolling them.
  Market look only.
- 💱 **Bulk currency exchange** — stackables are priced from the trades players
  made on the in-game Currency Exchange in the last full hour, with poe2scout for the history.
- 🤖 **ML price estimate** — a poeprices.info machine-learning badge for rares,
  alongside the estimate from live listings.
- 🧮 **Your kind of price** — P25 of the 10 cheapest listings by default, or the
  median of the cheapest 3, 5 or 10, or a trimmed average. Pick it in Settings.
- 🖼️ **Seven looks** — pick the layout you like in game; it changes at once and
  keeps your item loaded (see [Looks](#️-looks)).
- 🎨 **Theme manager** — accent colours + popup opacity from Settings or
  `config.json`, with built-in presets. Each look keeps its own colours.
- 🔨 **Craft of Exile link** — open the current item in the
  [Craft of Exile](https://www.craftofexile.com/?game=poe2) simulator.
- 🔗 **Open on trade site** — deep-link the exact search, every filter included.
- 🏆 **League aware** — auto-resolves the current league at startup; pin one
  from the selector and it follows rollovers until you pick.
- 🪶 **Native & lightweight** — a small Rust binary on a focus-less
  `wlr-layer-shell` surface. Takes no keyboard focus, hidden until first copy.

## 📸 Screenshots

<div align="center">
<img src="assets/screenshots/market.png" width="480" alt="Price check in the Market look: price estimate, stat filters and the cheapest listings" /><br/><sub><b>Market</b>, the default look</sub>
</div>

### 🔮 What should I craft?

<div align="center">
<img src="assets/screenshots/craft.png" width="480" alt="A crossbow worth 2 chaos, with the suffixes that would raise its price the most" /><br/><sub>A crossbow worth 2 chaos, and what one more suffix could make it worth</sub>
</div>

1. Copy a rare or magic item with a free prefix or suffix. You can change its
   mods first, to plan from a better roll.
2. Click **What should I craft?**. In one to two minutes it looks at more expensive
   items like yours and tries the ten most promising mods, each at the best tier the
   item level allows.
3. Click a result to put it on the item and see those listings. **Try More** tests
   the next ten, and **Ask Again** looks for the next free slot.

Corrupted items can't be crafted on, but you can still swap their mods to compare
prices.

Essence, desecrated and league mods are included and labelled. Half of the trade
site's request limit stays free for your own searches.

One item in the other looks, with sample data. Switch between them in game.

<table>
  <tr>
    <td align="center"><img src="assets/screenshots/trade-site.png" height="440" alt="Trade Site look" /><br/><sub><b>Trade Site</b></sub></td>
    <td align="center"><img src="assets/screenshots/ledger.png" height="440" alt="Ledger look" /><br/><sub><b>Ledger</b></sub></td>
  </tr>
  <tr>
    <td align="center"><img src="assets/screenshots/two-pane.png" width="440" alt="Two-Pane look" /><br/><sub><b>Two-Pane</b></sub></td>
    <td align="center"><img src="assets/screenshots/strip.png" width="380" alt="Strip look" /><br/><sub><b>Strip</b></sub></td>
  </tr>
  <tr>
    <td align="center"><img src="assets/screenshots/dial.png" width="440" alt="Dial look" /><br/><sub><b>Dial</b></sub></td>
    <td align="center"><img src="assets/screenshots/floating.png" width="440" alt="Floating look" /><br/><sub><b>Floating</b></sub></td>
  </tr>
</table>

<div align="center">
<img src="assets/screenshots/looks.png" width="720" alt="The in-game look picker" /><br/><sub><b>Pick a look in game</b></sub>
</div>

## ⚡ Install

You need **KDE Plasma 6 on Wayland**. GNOME (stock Ubuntu and Fedora) and
Cinnamon (Linux Mint) are **not supported yet**.

#### Debian, Kubuntu, Fedora KDE, openSUSE

Download the `.deb` or `.rpm` from the
[latest release](https://github.com/webtemp/Kingsmerchant/releases/latest), then
run the line for your distro in the download folder:

```sh
# Debian 13+, Kubuntu 26.04+
sudo apt install ./kingsmerchant_*_amd64.deb

# Fedora KDE
sudo dnf install ./kingsmerchant-*.x86_64.rpm

# openSUSE Tumbleweed
sudo zypper install --allow-unsigned-rpm ./kingsmerchant-*.x86_64.rpm
```

#### Bazzite and other distros (AppImage)

Download the `.AppImage` from the
[latest release](https://github.com/webtemp/Kingsmerchant/releases/latest), then:

```sh
chmod +x kingsmerchant-*.AppImage
./kingsmerchant-*.AppImage
```

If KDE asks about **Remote Control**, tick "Always allow" and choose **Allow**: the
app types chat commands for you. If the Whisper and Invite buttons do nothing, do the
[`/dev/uinput` step](assets/INSTALL.md#access-to-devuinput).

#### Arch Linux (and Arch-based: Manjaro, EndeavourOS, CachyOS, Garuda)

One command builds and installs the package — it pulls the build deps, compiles,
installs via `pacman`, and adds a **launcher + icon to your app menu**:

```sh
sudo pacman -S --needed base-devel git
git clone https://github.com/webtemp/Kingsmerchant.git
cd Kingsmerchant
./build arch
```

`./build arch` wraps `makepkg -si` in [`packaging/arch`](packaging/arch). Update
later with `git pull && ./build arch`.
The full walkthrough (and AUR notes) is in
[`assets/INSTALL.md`](assets/INSTALL.md).

#### From source

```sh
cargo run --release
```

To add it to your app menu, run `cargo build --release && ./assets/install.sh`.
The script also installs `xclip`, `wl-clipboard`, `xdotool` and `xdg-utils` if
they are missing.

`cargo run` launches the overlay (the `kingsmerchant` binary is the workspace
default). Alt-tab into POE2, hover an item, and press **Ctrl+C**.

`POE_LEAGUE` / `POE_REALM` override the configured league/realm for a single
run; `RUST_LOG=debug` turns on detailed logging.

### Requirements

- Linux with **KDE Plasma 6 on Wayland** (uses `wlr-layer-shell`).
- **`xclip`** + **`xdotool`** and a running **XWayland** (always present while a
  Proton game runs). `xclip` reads POE2's clipboard; `xdotool` detects the
  focused POE2 window. Without `xdotool` the Ctrl+C gate never fires.
- **`wl-clipboard`** (`wl-paste`) to paste from your browser into Settings.
- **`tesseract`** with its English data (optional) to price rewards POE2 will not
  copy, such as the Runeshape Combinations list: turn it on in **Settings** under
  **Experimental**, then hover a row and press Ctrl+C.
- **`xdg-utils`** (`xdg-open`) for the trade-site / Craft of Exile links.
- **glibc 2.39+** on x86_64 for the `.deb`, `.rpm` and AppImage. The packages
  install the tools above for you; the AppImage brings all but `xdg-open`.
- The Rust toolchain (**1.98+**), plus **`cmake`**, **`clang`**, `git` and a C toolchain, to build
  from source (BoringSSL is built for the Cloudflare-bypass transport). On Arch,
  `./build arch` pulls these in automatically.

## ⌨️ Usage

| Hotkey            | Action                                             |
| ----------------- | -------------------------------------------------- |
| **Ctrl+C**        | Price-check the hovered item (opens the popup)     |
| **F5**            | Run the hideout chat macro (`/hideout` by default) |
| **F2**            | Run the second chat macro (`/exit` by default)     |
| **Escape**        | Close the popup                                    |
| **Drag** any empty part | Move the popup; where you drop it is remembered |

All hotkeys are rebindable in **Settings** (the gear icon, or the tray menu).
By default they only fire while POE2 is focused, so Ctrl+C elsewhere isn't
hijacked.

If the hotkeys do nothing, the app can
[read the keyboard directly](assets/INSTALL.md#if-the-hotkeys-do-nothing) instead.

## 🖼️ Looks

Click the palette icon at the top of the popup, or the **Look** button in
Settings, then click a card. The look changes at once and is saved.

| Look           | What it is                                                          |
| -------------- | ------------------------------------------------------------------- |
| **Market**     | Dressed like the game's own trade window. The default.              |
| **Trade Site** | Laid out like the official trade site. If you know its search page. |
| **Two-Pane**   | Prices on the left, filters on the right. For frequent traders.     |
| **Strip**      | A slim price bar with sections that fold away. For a tidy screen.   |
| **Ledger**     | A bright paper sales form with big figures. For easy reading.       |
| **Dial**       | Every listing on one price dial. For judging the market by eye.     |
| **Floating**   | Loose panels, game showing between them. If you dislike windows.    |

## ⚙️ Configuration

Settings live at `~/.config/kingsmerchant/config.json` (honouring
`XDG_CONFIG_HOME`). Seeded on first run, editable from the in-app Settings
panel, and **hot-reloaded** on disk change — hand edits apply live.

<details>
<summary><b>Notable config fields</b></summary>

| Field                      | Meaning                                                       |
| -------------------------- | ------------------------------------------------------------ |
| `league` / `league_pinned` | Trade league; empty + unpinned = auto-resolve at startup     |
| `trade_status`             | Which listings to search (`securable` / `online` / …)        |
| `filter_min_percent`       | How tightly per-mod filter minimums are seeded from the roll |
| `pricing`                  | How the big price is worked out: `p25`, `median` or `trimmed` |
| `median_size`              | How many of the cheapest listings `median` uses: 3, 5 or 10 |
| `hotkey_*`                 | Rebindable hotkeys (e.g. `"Ctrl+C"`, `"F5"`, `"Escape"`)     |
| `update_check`             | Ask GitHub once a day whether there is a newer version (`true` / `false`) |
| `read_rewards_on_screen`   | Price rewards POE2 will not copy by reading the screen (`true` / `false`) |
| `key_source`               | How hotkeys are noticed: `x11`, or `evdev` to read the keyboard directly |
| `poesessid`                | Trade-site session cookie — only for the Teleport button     |
| `look`                     | `market`, `trade-site`, `two-pane`, `strip`, `ledger`, `dial` or `floating` |
| `unfold`                   | What the Strip look opens with: `listings`, `filters`, `item` or `price` |
| `theme`                    | The current look's accent colours + popup opacity (see below) |
| `look_themes`              | The colours of the looks not in use                          |

</details>

<details>
<summary><b>Theme block</b></summary>

The `theme` block holds `#rrggbb` accent colours and an `opacity` (`0.0`–`1.0`,
lower = more see-through to the game). A colour left at the default below means
the look's own colour; the rarity/frame colours are fixed because they mirror
the in-game item colours.

```jsonc
"theme": {
  "accent_gold":    "#e6c25a",  // headline price / accents
  "affix_blue":     "#8a8af0",  // rolled-mod text
  "online_dot":     "#4cd137",  // online / valid indicator
  "header_bg":      "#17171c",  // inset item cards
  "overlay_fill":   "#2c2e36",  // popup background
  "overlay_stroke": "#50525e",  // popup border
  "opacity": 1.0
}
```

</details>

## 🧩 Under the hood

<details>
<summary><b>Platform notes</b></summary>

- **Hotkeys** are read as raw XInput2 key events from XWayland, which gets every key
  while the game is focused. The app's own windows add the keys they get. While another
  Wayland window is focused, KDE only passes on Escape, the F keys and combinations with
  Ctrl, Alt or Meta (**System Settings > Legacy X11 App Support**). A key that a KDE
  shortcut uses is not seen at all.
- **Read the keyboard directly** in Settings reads `/dev/input/by-id/*-event-kbd` via
  evdev instead. It sees every key in every window, but needs the `input` group.
- **Typing** goes through a virtual keyboard on `/dev/uinput`, or through X11 (XTest)
  if that can't be opened. KDE asks before it allows the second.
- **Clipboard** reads the **X11** CLIPBOARD selection directly (via `xclip`).
  POE2 runs under Proton, so it is an X11/XWayland client; reading the same
  XWayland server is the most direct path and avoids KWin's flaky X11↔Wayland
  bridge.
- **Never write the clipboard while testing.** The app only reads, deliberately:
  any process that takes clipboard *ownership* (`wl-copy`, `xclip -i`, a
  clipboard manager) fights KWin's XWayland sync and makes POE2's copies read
  stale/empty. Test with a real in-game copy.

</details>

<details>
<summary><b>Architecture</b></summary>

A Cargo workspace split into focused crates, each unit-tested in isolation:

| Crate                   | Responsibility                                                              |
| ----------------------- | -------------------------------------------------------------------------- |
| `app`                   | The `kingsmerchant` binary — a thin entry point that launches the overlay. |
| `crates/parser`         | Parse POE2's "Copy Item" clipboard text into a structured `Item`.          |
| `crates/trade-api`      | Price an `Item` against the official trade API (search/fetch, bulk exchange, rate-limit gating, poeprices.info estimates) over a mockable HTTP seam. |
| `crates/ui`             | The egui price-check view + app logic, windowing-agnostic.                 |
| `crates/overlay`        | Drives the `ui` on focus-less `wlr-layer-shell` surfaces (popup + settings). |
| `crates/platform-linux` | Linux glue: X11 or evdev hotkeys, X11 clipboard, chat typing, tray.        |

The network and OS boundaries sit behind traits, so the parsing, query-building,
and rate-limit logic are exercised by the test suite without touching the
network or a real Wayland session.

</details>

<details>
<summary><b>Development</b></summary>

```sh
cargo test --workspace                                  # run the full suite
cargo clippy --workspace --all-targets -- -D warnings   # lint
cargo fmt --all                                         # format
```

For a tight edit loop, keep a watcher running in one terminal and code in
another — it re-lints and relaunches the overlay on every save:

```sh
cargo install cargo-watch     # once
cargo watch -x clippy -x run  # lint, then run, on each change
```

CI runs fmt, clippy (`-D warnings`), tests, doc, and an MSRV check on every push
and pull request.

</details>

## Disclaimer

Kingsmerchant is an unofficial, fan-made tool. It is not affiliated with,
endorsed by, or associated with Grinding Gear Games. Path of Exile is a
trademark of Grinding Gear Games.

## License

The source code is licensed under [MIT](LICENSE-MIT). Built binaries also contain
[`wreq-util`](https://crates.io/crates/wreq-util), which is GPL-3.0, so they are
distributed under the GPL-3.0.

The bundled fonts stay under the SIL Open Font License 1.1; each look's licence
texts sit next to its fonts in `crates/ui/src/looks`.
