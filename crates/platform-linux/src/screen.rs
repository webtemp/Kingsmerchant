//! Reads the reward row under the cursor, for names POE2 will not copy.

use std::io::Write as _;
use std::os::unix::process::CommandExt as _;
use std::process::{Command, Stdio};
use std::time::Duration;

use anyhow::Context as _;
use x11rb::connection::Connection as _;
use x11rb::protocol::xproto::{ConnectionExt as _, ImageFormat};

use crate::clipboard::wait_within;

const READ_TIMEOUT: Duration = Duration::from_secs(3);

// In pixels of a 1440p game; the game scales its panels with the window height.
const DESIGN_HEIGHT: f32 = 1440.0;
const PANEL_WIDTH: f32 = 720.0;
const ABOVE: f32 = 40.0;
const BELOW: f32 = 95.0;
const TEXT_ABOVE_CURSOR: f32 = 27.0;
const TEXT_BELOW_CURSOR: f32 = 78.0;
const READ_SCALE: f32 = 3.0;

/// The part of the game's left panel around the cursor, as it was when taken.
pub struct RowShot {
    gray: Vec<u8>,
    width: usize,
    height: usize,
    cursor_y: f32,
    scale: f32,
}

/// Whether `tesseract` is installed.
pub fn can_read_screen() -> bool {
    std::env::var_os("PATH")
        .is_some_and(|path| std::env::split_paths(&path).any(|d| d.join("tesseract").is_file()))
}

/// `Ok(None)` when the cursor is not over the left panel.
pub fn shoot_row_under_cursor() -> anyhow::Result<Option<RowShot>> {
    let (conn, screen) = crate::x11::connect(None)?;
    let root = conn.setup().roots[screen].root;
    let window = conn.query_pointer(root)?.reply()?.child;
    if window == x11rb::NONE {
        return Ok(None);
    }
    let size = conn.get_geometry(window)?.reply()?;
    let pointer = conn.query_pointer(window)?.reply()?;
    let (x, y) = (f32::from(pointer.win_x), f32::from(pointer.win_y));
    let scale = f32::from(size.height) / DESIGN_HEIGHT;
    let width = (PANEL_WIDTH * scale).min(f32::from(size.width)) as u16;
    if !(0.0..f32::from(width)).contains(&x) || !(0.0..f32::from(size.height)).contains(&y) {
        return Ok(None);
    }
    let top = (y - ABOVE * scale).max(0.0) as u16;
    let bottom = (y + BELOW * scale).min(f32::from(size.height)) as u16;
    let height = bottom - top;
    let image = conn
        .get_image(
            ImageFormat::Z_PIXMAP,
            window,
            0,
            top as i16,
            width,
            height,
            u32::MAX,
        )?
        .reply()
        .context("reading the game window")?;
    let (width, height) = (usize::from(width), usize::from(height));
    anyhow::ensure!(
        image.depth >= 24 && image.data.len() == width * height * 4,
        "unexpected pixel format (depth {})",
        image.depth
    );
    Ok(Some(RowShot {
        gray: image.data.as_chunks().0.iter().copied().map(luma).collect(),
        width,
        height,
        cursor_y: y - f32::from(top),
        scale,
    }))
}

fn luma([b, g, r, _]: [u8; 4]) -> u8 {
    let [b, g, r] = [b, g, r].map(u32::from);
    ((r * 299 + g * 587 + b * 114) / 1000) as u8
}

impl RowShot {
    /// The lines that can belong to the hovered row, nearest the top first. Needs `tesseract`.
    pub fn read(&self) -> anyhow::Result<Vec<String>> {
        let factor = READ_SCALE / self.scale;
        let mut child = Command::new("tesseract")
            .args(["-", "-", "-l", "eng", "--dpi", "300", "--psm", "6", "tsv"])
            .env("OMP_THREAD_LIMIT", "1")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .process_group(0)
            .spawn()
            .context("failed to run `tesseract` (is it installed?)")?;
        let sent = child
            .stdin
            .take()
            .context("tesseract stdin unavailable")
            .and_then(|mut stdin| Ok(stdin.write_all(&self.enlarged(factor))?));
        let (status, out) =
            wait_within(child, READ_TIMEOUT).context("tesseract took too long to read")?;
        anyhow::ensure!(
            status.success(),
            "tesseract exited with {status} (is its English data installed?)"
        );
        sent?;
        let from = (self.cursor_y - TEXT_ABOVE_CURSOR * self.scale) * factor;
        let to = (self.cursor_y + TEXT_BELOW_CURSOR * self.scale) * factor;
        Ok(lines_between(&String::from_utf8_lossy(&out), from, to))
    }

    fn enlarged(&self, factor: f32) -> Vec<u8> {
        let width = (self.width as f32 * factor) as usize;
        let height = (self.height as f32 * factor) as usize;
        let at = |x: usize, y: usize| f32::from(self.gray[y * self.width + x]);
        let source = |i: usize, len: usize| {
            let pos = ((i as f32 + 0.5) / factor - 0.5).clamp(0.0, (len - 1) as f32);
            let low = pos as usize;
            (low, (low + 1).min(len - 1), pos.fract())
        };
        let mut pgm = format!("P5\n{width} {height}\n255\n").into_bytes();
        for y in 0..height {
            let (y0, y1, fy) = source(y, self.height);
            for x in 0..width {
                let (x0, x1, fx) = source(x, self.width);
                let top = at(x0, y0) * (1.0 - fx) + at(x1, y0) * fx;
                let bottom = at(x0, y1) * (1.0 - fx) + at(x1, y1) * fx;
                pgm.push((top * (1.0 - fy) + bottom * fy).round() as u8);
            }
        }
        pgm
    }
}

fn lines_between(tsv: &str, from: f32, to: f32) -> Vec<String> {
    let mut lines: Vec<([&str; 3], Vec<f32>, Vec<&str>)> = Vec::new();
    for row in tsv.lines() {
        let cells: Vec<&str> = row.split('\t').collect();
        let &[level, _, block, par, line, _, _, top, _, height, _, text] = cells.as_slice() else {
            continue;
        };
        let (Ok(top), Ok(height)) = (top.parse::<f32>(), height.parse::<f32>()) else {
            continue;
        };
        if level != "5" || text.trim().is_empty() {
            continue;
        }
        let key = [block, par, line];
        if lines.last().is_none_or(|(last, ..)| *last != key) {
            lines.push((key, Vec::new(), Vec::new()));
        }
        if let Some((_, middles, words)) = lines.last_mut() {
            middles.push(top + height / 2.0);
            words.push(text.trim());
        }
    }
    let mut found: Vec<(f32, String)> = lines
        .into_iter()
        .map(|(_, mut middles, words)| {
            middles.sort_by(f32::total_cmp);
            (middles[middles.len() / 2], words.join(" "))
        })
        .filter(|(middle, _)| (from..=to).contains(middle))
        .collect();
    found.sort_by(|a, b| a.0.total_cmp(&b.0));
    found.into_iter().map(|(_, text)| text).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_only_the_lines_near_the_cursor() {
        let word = |line: u32, top: u32, text: &str| {
            format!("5\t1\t1\t1\t{line}\t1\t0\t{top}\t50\t20\t90\t{text}\n")
        };
        let tsv = [
            "level\tpage_num\tblock_num\tpar_num\tline_num\tword_num\tleft\ttop\twidth\theight\tconf\ttext\n".to_string(),
            word(1, 10, "above"),
            word(2, 100, "1x"),
            word(2, 102, "Masterwork"),
            word(2, 101, "Rune"),
            word(3, 300, "below"),
        ]
        .concat();
        assert_eq!(lines_between(&tsv, 60.0, 200.0), ["1x Masterwork Rune"]);
    }

    #[test]
    fn enlarges_to_a_readable_picture() {
        let shot = RowShot {
            gray: vec![0, 255, 0, 255],
            width: 2,
            height: 2,
            cursor_y: 0.0,
            scale: 1.0,
        };
        let pgm = shot.enlarged(3.0);
        assert!(pgm.starts_with(b"P5\n6 6\n255\n"));
        let pixels = &pgm[pgm.len() - 36..];
        assert_eq!((pixels[0], pixels[5]), (0, 255));
    }
}
