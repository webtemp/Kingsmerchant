use std::collections::HashSet;

// `drop` lowers icons, in font sizes, until they sit level with the look's text.
pub(crate) fn add_font(
    fonts: &mut egui::FontDefinitions,
    variant: egui_phosphor::Variant,
    drop: f32,
) {
    egui_phosphor::add_to_fonts(fonts, variant);
    let level = egui::FontTweak {
        y_offset_factor: drop,
        ..Default::default()
    };
    let font = egui::FontData::from_static(variant.font_bytes()).tweak(level);
    fonts.font_data.insert("phosphor".to_owned(), font.into());
}

#[derive(Clone, Default)]
pub(crate) struct IconRegistry {
    seen: HashSet<String>,
    failed: HashSet<String>,
}

impl IconRegistry {
    fn note(&mut self, uri: &str, failed: bool) {
        if !self.seen.contains(uri) {
            self.seen.insert(uri.to_string());
        }
        if failed && !self.failed.contains(uri) {
            self.failed.insert(uri.to_string());
        }
    }

    fn take_stale(&mut self, keep: &[&str]) -> Vec<String> {
        let failed = std::mem::take(&mut self.failed);
        let mut stale = Vec::new();
        self.seen.retain(|uri| {
            let keeping = !failed.contains(uri) && keep.contains(&uri.as_str());
            if !keeping {
                stale.push(uri.clone());
            }
            keeping
        });
        stale
    }
}

pub(crate) fn centered(ui: &egui::Ui, uri: &str, rect: egui::Rect) {
    let image = egui::Image::new(uri).fit_to_exact_size(rect.size());
    let size = image
        .load_and_calc_size(ui, rect.size())
        .unwrap_or(rect.size());
    image.paint_at(ui, egui::Rect::from_center_size(rect.center(), size));
    track(ui.ctx(), uri);
}

pub(crate) fn track(ctx: &egui::Context, uri: &str) {
    let failed = ctx
        .try_load_image(uri, egui::load::SizeHint::default())
        .is_err();
    ctx.data_mut(|d| {
        d.get_temp_mut_or_default::<IconRegistry>(egui::Id::NULL)
            .note(uri, failed);
    });
}

/// The texture for a small icon once it has loaded; a failed one is retried on the next price check.
pub(crate) fn small_icon(ctx: &egui::Context, uri: &str) -> Option<egui::TextureId> {
    let options = egui::TextureOptions {
        mipmap_mode: Some(egui::TextureFilter::Linear),
        ..egui::TextureOptions::LINEAR
    };
    if let Ok(poll) = ctx.try_load_texture(uri, options, egui::load::SizeHint::default()) {
        return poll.texture_id();
    }
    ctx.data_mut(|d| {
        d.get_temp_mut_or_default::<IconRegistry>(egui::Id::NULL)
            .note(uri, true);
    });
    None
}

/// Drop every icon the UI has shown except `keep`, plus any that failed to load, so they refetch.
pub(crate) fn retain_icons(ctx: &egui::Context, keep: &[&str]) {
    let stale = ctx.data_mut(|d| {
        d.get_temp_mut_or_default::<IconRegistry>(egui::Id::NULL)
            .take_stale(keep)
    });
    for uri in &stale {
        ctx.forget_image(uri);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn icon_registry_keeps_reused_icons_and_drops_the_rest() {
        let mut reg = IconRegistry::default();
        for uri in ["a.png", "b.png", "c.png"] {
            reg.note(uri, false);
        }
        reg.note("b.png", false);
        let mut stale = reg.take_stale(&["b.png", "d.png"]);
        stale.sort();
        assert_eq!(stale, ["a.png", "c.png"]);
        assert_eq!(reg.take_stale(&["b.png"]).len(), 0);
    }

    #[test]
    fn icon_registry_drops_failed_icons_even_when_reused() {
        let mut reg = IconRegistry::default();
        reg.note("ok.png", false);
        reg.note("bad.png", true);
        assert_eq!(reg.take_stale(&["ok.png", "bad.png"]), ["bad.png"]);
        assert_eq!(reg.take_stale(&["ok.png", "bad.png"]).len(), 0);
    }
    #[test]
    fn shown_icons_are_tracked_and_failures_flagged() {
        let ctx = egui::Context::default();
        egui_extras::install_image_loaders(&ctx);
        let uri = "bytes://corrupt.png";
        ctx.include_bytes(uri, b"\x89PNG\r\n\x1a\nnot really a png".to_vec());
        let hint = egui::load::SizeHint::default();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        while ctx.try_load_image(uri, hint).is_ok() && std::time::Instant::now() < deadline {
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        for _ in 0..3 {
            ctx.run_pass(egui::RawInput::default(), |ctx| track(ctx, uri))
                .drop_without_applying_deltas();
        }
        let registry = || ctx.data(|d| d.get_temp::<IconRegistry>(egui::Id::NULL));
        let reg = registry().expect("registry created by showing an icon");
        assert!(reg.seen.contains(uri) && reg.failed.contains(uri));

        retain_icons(&ctx, &[uri]);
        let reg = registry().expect("registry persists");
        assert!(reg.seen.is_empty() && reg.failed.is_empty());
    }
}
