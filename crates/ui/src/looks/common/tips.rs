use crate::HotkeySlot;

pub(crate) const LEAGUE: &str = "\
The league whose listings you see. Until you pick one yourself, it follows the current league.";
pub(crate) const SELLERS: &str = "Which listings a search asks for. Hover an option to see more.";
pub(crate) const REALM: &str = "\
The platform you play on. A change applies after a restart.";
pub(crate) const TOLERANCE: &str = "\
How far below your item's rolls a listing may be. 0% finds the same rolls or better; more also \
finds slightly worse items. The item on screen is searched again.";
pub(crate) const PRICING: &str = "\
How the big price is worked out from the cheapest listings.

P25: the price a quarter of the way up the 10 cheapest. A quarter of them ask less, the rest ask more.

Median: the middle price of the cheapest 3, 5 or 10.

Trimmed average: the 8 cheapest without the lowest and the highest, averaged.";
pub(crate) const MEDIAN: &str = "\
How many of the cheapest listings to take the middle price of. Fewer gives a lower price that \
should sell faster.";
pub(crate) const REUSE: &str = "\
Checking the same item again within this time shows the last result instead of asking the trade \
site, which limits how often you may search. 0 always asks. A crafted item is always searched again.";
pub(crate) const IMPLICITS: &str = "\
Starts every price check with the implicit mods left out of the search. You can still tick them \
on each item. Most implicits come with the base type, so they rarely change the price.";
pub(crate) const SESSION: &str = "\
Your login cookie from www.pathofexile.com. Only the hideout teleport needs it; prices work \
without it. Treat it like a password. It is only sent to pathofexile.com.";
pub(crate) const CLOUDFLARE: &str = "\
Only for when searches fail with a Cloudflare bot check. Sends requests the way Chrome does, and \
needs the cf_clearance cookie. Leave it off if searches work.";
pub(crate) const CLEARANCE: &str = "\
The cookie Cloudflare gives your browser after its check. It is in the same list as POESESSID, \
works only with your IP address, and expires after a few hours.";
pub(crate) const POSITION: &str = "\
Where the popup opens. Dragging any empty part of the popup keeps it at that spot.";
pub(crate) const FIXED: &str = "\
Where the popup sits, in pixels from the left and the top of the screen. Wider and narrower looks \
keep the same middle. Easier: drag the popup.";
pub(crate) const OPACITY: &str = "\
How solid the popup's background is. Lower lets the game show through.";
pub(crate) const PRESETS: &str = "\
Replaces all the colours and the opacity of this look. The other looks keep theirs.";
pub(crate) const FOCUS: &str = "\
Price checks and macros only work while the game is the active window, so the same keys stay free \
in other programs. The settings hotkey always works.";
pub(crate) const DIRECT_KEYS: &str = "\
Only for when your hotkeys don't work. Click it to see what it does and how to set it up. Nothing \
changes until you confirm.";
pub(crate) const MACRO: &str = "\
The chat line this key types in the game, such as /hideout. Switch it off and it types nothing.";
pub(crate) const LOG_LEVEL: &str = "\
How much the app writes to its log. Only useful for finding a problem. A change applies after a \
restart.";
pub(crate) const UPDATES: &str = "\
Asks GitHub once a day whether there is a newer version, and tells you here and when the game \
starts. It never downloads or installs anything by itself.";
pub(crate) const READ_REWARDS: &str = "\
For rewards the game won't copy, such as the Runeshape Combinations of an expedition remnant. When \
nothing is copied, the app reads the row under your mouse off the screen and prices it. The \
picture never leaves your computer.";
pub(crate) const GET_UPDATE: &str = "Opens the download page in your browser.";
pub(crate) const PERF: &str = "\
Writes the frame rate, the slowest frame and the number of resizes to the log every second, if the \
log level is Info, Debug or Trace. For tracking down lag; leave it off otherwise.";
pub(crate) const CONFIG_FILE: &str = "\
All settings are saved here. You can also edit it by hand while the app runs. It holds your \
POESESSID, so don't share it.";

// Hue, saturation and brightness.
pub(crate) const SHADES: [&str; 3] = [
    "Which colour it is: red, yellow, green, blue and so on.",
    "How strong the colour is. All the way left takes the colour out.",
    "How light the colour is. All the way left is black.",
];
pub(crate) const HEX: &str =
    "The colour as a web code, such as #ff7d3b. You can type or paste one.";

// What each option does, by its config id.

pub(crate) fn pricing(id: &str) -> &'static str {
    match id {
        "p25" => {
            "The price a quarter of the way up the 10 cheapest listings. Near the cheap end, and \
             one or two fake listings hardly move it."
        }
        "median" => {
            "The middle price of the cheapest 3, 5 or 10 listings: half of them ask less, half \
             ask more."
        }
        "trimmed" => {
            "Takes the 8 cheapest listings, drops the lowest and the highest, and averages the \
             rest. Jumps up when a few of them cost far more than the others."
        }
        _ => "",
    }
}

pub(crate) fn median_size(id: &str) -> &'static str {
    match id {
        "3" => "The middle of the 3 cheapest. The lowest price, but two fake listings fool it.",
        "5" => "The middle of the 5 cheapest. Takes three fake listings to fool it.",
        "10" => "The middle of the 10 cheapest. The highest price, so it may sell slowly.",
        _ => "",
    }
}

pub(crate) fn sellers(id: &str) -> &'static str {
    match id {
        "securable" => "Listings you can buy at once, even while the seller is offline.",
        "online" => "Sellers who are online now. You whisper them and trade in person.",
        "available" => "Instant buyout, plus sellers who are online now.",
        "any" => "Everything, also from offline sellers you may not be able to reach.",
        _ => "",
    }
}

pub(crate) fn position(id: &str) -> &'static str {
    match id {
        "center" => "Opens over the middle of the game.",
        "fixed" => "Always opens at the same spot. Drag the popup to set it.",
        _ => "",
    }
}

pub(crate) fn log_level(id: &str) -> &'static str {
    match id {
        "auto" => "The normal setting: only errors.",
        "off" => "Writes nothing.",
        "error" => "Only what failed.",
        "warn" => "Errors, and things that look wrong.",
        "info" => "Also what the app is doing, such as each search.",
        "debug" => "Much more detail. Use it when reporting a bug.",
        "trace" => "Everything. Makes a very large log.",
        _ => "",
    }
}

pub(crate) fn hotkey(slot: HotkeySlot) -> &'static str {
    match slot {
        HotkeySlot::Quick => {
            "Prices the item under your mouse. If you pick another key than Ctrl+C, the app \
             copies the item for you."
        }
        HotkeySlot::Close => "Closes the price popup.",
        HotkeySlot::Settings => {
            "Opens these settings from anywhere, also while the game isn't the active window."
        }
        HotkeySlot::Macro => {
            "Types a chat line in the game. By default it takes you to your hideout."
        }
        HotkeySlot::Macro2 => {
            "Types a second chat line in the game. By default it exits to character selection."
        }
    }
}
