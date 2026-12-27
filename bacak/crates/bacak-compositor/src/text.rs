//! Minimal single-line text rasteriser for compositor overlays.
//!
//! This is deliberately tiny: the only consumer today is the alt+tab
//! task-switcher, which needs one short, truncated label per tile. No
//! shaping, no bidi, no wrapping — just left-to-right glyph advance
//! with a hard truncate when the line runs past `max_w`.
//!
//! Output is a tightly-packed `Abgr8888` buffer (`[R, G, B, A]` bytes
//! per pixel — that's what `GlesRenderer`'s `ImportMem` maps
//! `Fourcc::Abgr8888` to). Glyph coverage drives the alpha channel; the
//! RGB stays the caller-chosen constant so the label tints uniformly.
//!
//! Compiled only with the `runtime` feature (it pulls in `fontdue` and
//! is only ever drawn by the Smithay renderer).

#![cfg(feature = "runtime")]

use fontdue::{Font, FontSettings};

/// See the note where the plain path uses it.
fn coverage_lut() -> [u8; 256] {
    const COVERAGE_GAMMA: f32 = 0.72;
    let mut l = [0u8; 256];
    for (i, slot) in l.iter_mut().enumerate() {
        let v = (i as f32 / 255.0).powf(COVERAGE_GAMMA);
        *slot = (v * 255.0).round().clamp(0.0, 255.0) as u8;
    }
    l
}

/// Lines the UI font alone cannot draw — Arabic, Indic scripts, Chinese,
/// Korean — shaped with the system's fonts.
struct Shaper {
    /// Language it was made for: Chinese and Japanese share code points that
    /// are drawn differently.
    language: &'static str,
    fonts: cosmic_text::FontSystem,
    swash: cosmic_text::SwashCache,
}

/// Made on first use: finding the system's fonts takes a while, and with
/// Latin text it is never needed.
static SHAPER: std::sync::Mutex<Option<Shaper>> = std::sync::Mutex::new(None);

fn with_shaper<T>(f: impl FnOnce(&mut Shaper) -> T) -> Option<T> {
    let mut s = SHAPER.lock().ok()?;
    let language = bacak_dil::etkin();
    if s.as_ref().is_some_and(|s| s.language != language) {
        *s = None;
    }
    Some(f(s.get_or_insert_with(|| {
        let mut db = cosmic_text::fontdb::Database::new();
        db.load_system_fonts();
        db.set_sans_serif_family("DejaVu Sans");
        Shaper {
            language,
            fonts: cosmic_text::FontSystem::new_with_locale_and_db(language.replace('_', "-"), db),
            swash: cosmic_text::SwashCache::new(),
        }
    })))
}

/// Whether the installed fonts have every letter of `text`.
pub fn can_draw(text: &str) -> bool {
    if text.is_ascii() {
        return true;
    }
    with_shaper(|s| {
        let b = s.layout(text, 16.0, 20.0);
        let complete = b.layout_runs().all(|r| r.glyphs.iter().all(|g| g.glyph_id != 0));
        complete
    })
    .unwrap_or(false)
}

impl Shaper {
    fn layout(&mut self, text: &str, px: f32, line: f32) -> cosmic_text::Buffer {
        use cosmic_text::{Align, Attrs, Buffer, Family, Metrics, Shaping};
        let mut b = Buffer::new(&mut self.fonts, Metrics::new(px, line));
        b.set_size(&mut self.fonts, None, None);
        b.set_text(&mut self.fonts, text, &Attrs::new().family(Family::SansSerif), Shaping::Advanced, Some(Align::Left));
        b.shape_until_scroll(&mut self.fonts, false);
        b
    }

    fn width(&mut self, text: &str, px: f32) -> f32 {
        self.layout(text, px, px * 1.2).layout_runs().map(|r| r.line_w).fold(0.0, f32::max)
    }

    /// Like [`TextRenderer::rasterize_line`], one line `height` high.
    fn rasterize(&mut self, text: &str, px: f32, height: usize, color: [u8; 3], max_w: usize) -> Option<(Vec<u8>, usize, usize)> {
        let mut shown = text.to_string();
        let mut width = self.width(&shown, px);
        let mut keep = text.chars().count();
        while width > max_w as f32 && keep > 1 {
            keep = ((keep as f32 * max_w as f32 / width) as usize).clamp(1, keep - 1);
            shown = text.chars().take(keep).chain(['\u{2026}']).collect();
            width = self.width(&shown, px);
        }
        let buffer = self.layout(&shown, px, height as f32);
        let w = (width.ceil() as usize + 1).min(max_w);
        let mut buf = vec![0u8; w * height * 4];
        let lut = coverage_lut();
        let ink = cosmic_text::Color::rgb(color[0], color[1], color[2]);
        buffer.draw(&mut self.fonts, &mut self.swash, ink, |x, y, _, _, c| {
            let (Ok(x), Ok(y)) = (usize::try_from(x), usize::try_from(y)) else { return };
            let cov = lut[c.a() as usize];
            if x >= w || y >= height || cov == 0 {
                return;
            }
            let i = (y * w + x) * 4;
            if cov >= buf[i + 3] {
                buf[i..i + 4].copy_from_slice(&[c.r(), c.g(), c.b(), cov]);
            }
        });
        buf.iter().skip(3).step_by(4).any(|a| *a > 0).then_some((buf, w, height))
    }
}

/// System font search path. Liberation Sans is the most reliably
/// present on Debian/Ubuntu (it's a base metric-compatible font);
/// the rest cover Arch / Fedora / minimal images. First hit wins.
const FONT_CANDIDATES: &[&str] = &[
    // DejaVu Sans first: unlike Liberation Sans it covers the keyboard symbol
    // glyphs (⇧ ↵ ⌫ arrows …) *and* full Turkish, so the whole UI — including
    // the on-screen keyboard — renders them instead of tofu boxes.
    "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
    "/usr/share/fonts/TTF/DejaVuSans.ttf",
    "/usr/share/fonts/dejavu/DejaVuSans.ttf",
    "/usr/share/fonts/truetype/noto/NotoSans-Regular.ttf",
    "/usr/share/fonts/noto/NotoSans-Regular.ttf",
    "/usr/share/fonts/truetype/liberation/LiberationSans-Regular.ttf",
    "/usr/share/fonts/truetype/freefont/FreeSans.ttf",
];

/// Fonts with full coverage of the keyboard glyphs (⇧ ↵ ⌫ ⌦ ↹ arrows ☺ ☰ ✕
/// … ₺ €). Liberation Sans — the default UI font — lacks these, so they'd
/// render as "tofu" boxes; the on-screen keyboard uses one of these instead.
/// DejaVu Sans covers every glyph we draw; Noto/FreeSans are fallbacks.
const SYMBOL_FONT_CANDIDATES: &[&str] = &[
    "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
    "/usr/share/fonts/TTF/DejaVuSans.ttf",
    "/usr/share/fonts/dejavu/DejaVuSans.ttf",
    "/usr/share/fonts/truetype/noto/NotoSans-Regular.ttf",
    "/usr/share/fonts/noto/NotoSans-Regular.ttf",
    "/usr/share/fonts/truetype/freefont/FreeSans.ttf",
];

/// A loaded UI font plus the one-line rasterise entry point.
pub struct TextRenderer {
    font: Font,
}

impl TextRenderer {
    /// Try every path in [`FONT_CANDIDATES`]. Returns `None` if no
    /// usable font is found — callers must treat text as optional
    /// (the switcher still draws colour-coded tiles without labels).
    pub fn load() -> Option<Self> {
        for path in FONT_CANDIDATES {
            let Ok(bytes) = std::fs::read(path) else { continue };
            match Font::from_bytes(bytes, FontSettings::default()) {
                Ok(font) => {
                    tracing::info!(font = path, "loaded UI font");
                    return Some(Self { font });
                }
                Err(err) => {
                    tracing::debug!(font = path, ?err, "font parse failed, trying next");
                }
            }
        }
        tracing::warn!("no UI font found — overlay labels disabled");
        None
    }

    /// Load a font with full keyboard-glyph coverage (see
    /// [`SYMBOL_FONT_CANDIDATES`]) for the on-screen keyboard. Falls back to
    /// the general UI font when none of the symbol fonts is installed (the OSK
    /// then shows tofu for a few control keys, but still works).
    pub fn load_symbol() -> Option<Self> {
        for path in SYMBOL_FONT_CANDIDATES {
            let Ok(bytes) = std::fs::read(path) else { continue };
            if let Ok(font) = Font::from_bytes(bytes, FontSettings::default()) {
                tracing::info!(font = path, "loaded OSK symbol font");
                return Some(Self { font });
            }
        }
        tracing::warn!("no symbol font found — OSK falls back to the UI font");
        Self::load()
    }

    /// Raw bytes of the first available UI font (see [`FONT_CANDIDATES`]), so
    /// other subsystems (e.g. the cosmic-text selection engine) can share the
    /// exact same face the overlays use. `None` if no system font is present.
    pub fn ui_font_bytes() -> Option<Vec<u8>> {
        FONT_CANDIDATES.iter().find_map(|p| std::fs::read(p).ok())
    }

    /// Construct directly from font bytes. Used by tests so they don't
    /// depend on a system font being installed.
    pub fn from_bytes(bytes: Vec<u8>) -> Option<Self> {
        Font::from_bytes(bytes, FontSettings::default())
            .ok()
            .map(|font| Self { font })
    }

    /// Load the user-chosen UI font (`compositor.json` `font`), falling back
    /// to [`load`] when `path` is empty, missing, or unparsable. Used at
    /// startup and whenever the Desktop Settings font picker changes the
    /// selection.
    pub fn load_with_override(path: &str) -> Option<Self> {
        let path = path.trim();
        if !path.is_empty() {
            if let Ok(bytes) = std::fs::read(path) {
                match Font::from_bytes(bytes, FontSettings::default()) {
                    Ok(font) => {
                        tracing::info!(font = path, "loaded UI font (user override)");
                        return Some(Self { font });
                    }
                    Err(err) => tracing::warn!(font = path, ?err, "configured font failed to parse; falling back"),
                }
            } else {
                tracing::warn!(font = path, "configured font not found; falling back");
            }
        }
        Self::load()
    }

    /// Scan standard font directories for `.ttf`/`.otf`/`.ttc` files,
    /// returning `(display name, absolute path)` pairs sorted by name. Backs
    /// the Desktop Settings font picker. A shallow recursive walk (depth ≤
    /// 4) — installed font packages never nest deeper than
    /// `<root>/truetype/<family>/<file>`.
    pub fn list_available_fonts() -> Vec<(String, String)> {
        let mut roots = vec![
            std::path::PathBuf::from("/usr/share/fonts"),
            std::path::PathBuf::from("/usr/local/share/fonts"),
        ];
        if let Ok(home) = std::env::var("HOME") {
            roots.push(std::path::PathBuf::from(&home).join(".local/share/fonts"));
            roots.push(std::path::PathBuf::from(&home).join(".fonts"));
        }
        let mut out: Vec<(String, String)> = Vec::new();
        for root in &roots {
            scan_font_dir(root, 0, &mut out);
        }
        out.sort_by(|a, b| a.0.cmp(&b.0));
        out.dedup_by(|a, b| a.0 == b.0);
        out
    }

    /// Whether `text` has letters this font lacks or that change shape.
    fn needs_shaping(&self, text: &str) -> bool {
        text.chars().any(|c| {
            !c.is_whitespace()
                && !c.is_control()
                && (matches!(c as u32, 0x590..=0x8ff | 0x900..=0xdff | 0xfb1d..=0xfdff | 0xfe70..=0xfeff)
                    || self.font.lookup_glyph_index(c) == 0)
        })
    }

    /// Pen advance of `text` at `px` (same measure `rasterize_line` fits by).
    pub fn text_width(&self, text: &str, px: f32) -> f32 {
        if self.needs_shaping(text) {
            return with_shaper(|s| s.width(text, px)).unwrap_or(0.0);
        }
        text.chars().map(|c| self.font.metrics(c, px).advance_width).sum()
    }

    /// Break a short label into at most two lines at word boundaries, so
    /// names sharing a first word ("LibreOffice Writer", "LibreOffice Calc")
    /// stay distinguishable. The second line may still be ellipsised by
    /// `rasterize_line`; a single over-long word is left to it as well.
    pub fn wrap_two_lines(&self, text: &str, px: f32, max_w: f32) -> (String, Option<String>) {
        wrap_two(text.trim(), max_w, |s| self.text_width(s, px))
    }

    /// Rasterise one line at `px` height into an `Abgr8888` buffer.
    ///
    /// * `color` is the straight-alpha RGB the glyphs tint to.
    /// * `max_w` hard-caps the width; glyphs that would cross it are
    ///   dropped (no ellipsis — keeps the math trivial).
    ///
    /// Returns `(rgba, width, height)`, or `None` for empty input or a
    /// degenerate font with no line metrics.
    pub fn rasterize_line(
        &self,
        text: &str,
        px: f32,
        color: [u8; 3],
        max_w: usize,
    ) -> Option<(Vec<u8>, usize, usize)> {
        let trimmed = text.trim();
        if trimmed.is_empty() || max_w == 0 {
            return None;
        }

        // A translation may be longer than the Turkish label the layout was
        // made for: draw it up to a third smaller before cutting it.
        let px = if crate::dil::ceviri_mi(text) {
            let fit = max_w as f32 / self.text_width(trimmed, px).max(1.0);
            px * (fit * 0.99).clamp(0.66, 1.0)
        } else {
            px
        };

        let lm = self.font.horizontal_line_metrics(px)?;
        if self.needs_shaping(trimmed) {
            let height = (lm.ascent - lm.descent).ceil().max(1.0) as usize;
            return with_shaper(|s| s.rasterize(trimmed, px, height, color, max_w)).flatten();
        }
        let ascent = lm.ascent.ceil() as i32;
        // `descent` is negative (below baseline). Total rows span the
        // full ascent + |descent| so descenders aren't clipped.
        let height = (lm.ascent - lm.descent).ceil().max(1.0) as usize;
        let baseline = ascent;

        // Decide the glyph sequence: the whole string if it fits, else
        // as many leading chars as fit *with room for an ellipsis*,
        // followed by '…'. Layout uses pen advance (matches the blit
        // loop below) so the two stay consistent.
        const ELLIPSIS: char = '\u{2026}';
        let chars: Vec<char> = trimmed.chars().collect();
        let advance = |c: char| self.font.metrics(c, px).advance_width;
        let full_adv: f32 = chars.iter().map(|&c| advance(c)).sum();

        let render_seq: Vec<char> = if full_adv <= max_w as f32 {
            chars
        } else {
            // Greedily fit leading chars, reserving the ellipsis width.
            let budget = (max_w as f32 - advance(ELLIPSIS)).max(0.0);
            let mut acc = 0.0_f32;
            let mut kept: Vec<char> = Vec::new();
            for &c in &chars {
                let a = advance(c);
                if acc + a > budget {
                    break;
                }
                acc += a;
                kept.push(c);
            }
            kept.push(ELLIPSIS);
            kept
        };

        // First pass: lay out, find the cropped width. The per-glyph
        // `right > max_w` break is a safety net for the rare glyph
        // whose ink box overruns its advance; normal truncation is
        // already handled above.
        struct Placed {
            bmp: Vec<u8>,
            gw: usize,
            gh: usize,
            ox: i32,
            oy: i32,
        }
        let mut placed: Vec<Placed> = Vec::new();
        let mut pen_x = 0.0_f32;
        for ch in render_seq {
            let (m, bmp) = self.font.rasterize(ch, px);
            let glyph_left = pen_x.round() as i32 + m.xmin;
            // Right edge this glyph would occupy.
            let right = glyph_left + m.width as i32;
            if right > max_w as i32 {
                break;
            }
            // Buffer-space top: baseline, minus how far the glyph rises
            // (ymin is the baseline→bottom distance; height adds the
            // body above that).
            let top = baseline - m.ymin - m.height as i32;
            placed.push(Placed {
                bmp,
                gw: m.width,
                gh: m.height,
                ox: glyph_left,
                oy: top,
            });
            pen_x += m.advance_width;
        }

        if placed.is_empty() {
            return None;
        }
        let width = placed
            .iter()
            .map(|p| p.ox + p.gw as i32)
            .max()
            .unwrap_or(0)
            .clamp(0, max_w as i32) as usize;
        if width == 0 {
            return None;
        }

        // Coverage gamma LUT. fontdue emits *linear* coverage; blended
        // straight over the dark UI, thin stems and small text come out
        // washed-out and patchy (the classic "grey mush" look). A gamma
        // < 1 lifts the low/mid coverage so glyph edges read crisp and
        // the text gains perceived weight without going blocky. Built
        // once per label (rasterisation is off the per-frame path).
        let lut = coverage_lut();

        // Second pass: blit coverage into the RGBA buffer.
        let mut buf = vec![0u8; width * height * 4];
        for p in &placed {
            for row in 0..p.gh {
                let by = p.oy + row as i32;
                if by < 0 || by as usize >= height {
                    continue;
                }
                for col in 0..p.gw {
                    let bx = p.ox + col as i32;
                    if bx < 0 || bx as usize >= width {
                        continue;
                    }
                    let cov = lut[p.bmp[row * p.gw + col] as usize];
                    if cov == 0 {
                        continue;
                    }
                    let idx = ((by as usize) * width + bx as usize) * 4;
                    buf[idx] = color[0];
                    buf[idx + 1] = color[1];
                    buf[idx + 2] = color[2];
                    // Max so overlapping glyph edges don't punch holes.
                    buf[idx + 3] = buf[idx + 3].max(cov);
                }
            }
        }
        Some((buf, width, height))
    }
}

/// Recursive helper for [`TextRenderer::list_available_fonts`].
fn scan_font_dir(dir: &std::path::Path, depth: u32, out: &mut Vec<(String, String)>) {
    if depth > 4 {
        return;
    }
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    for ent in rd.flatten() {
        let path = ent.path();
        if path.is_dir() {
            scan_font_dir(&path, depth + 1, out);
            continue;
        }
        let is_font = path
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.eq_ignore_ascii_case("ttf") || e.eq_ignore_ascii_case("otf") || e.eq_ignore_ascii_case("ttc"))
            .unwrap_or(false);
        if !is_font {
            continue;
        }
        let Some(name) = path.file_stem().and_then(|s| s.to_str()) else { continue };
        if name.is_empty() {
            continue;
        }
        out.push((name.to_string(), path.to_string_lossy().into_owned()));
    }
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn complex_scripts_are_shaped() {
        let Some(tr) = font_or_skip() else { return };
        for s in ["العربية", "हिन्दी", "简体中文"] {
            if !can_draw(s) {
                continue; // no such font installed
            }
            let (buf, w, h) = tr.rasterize_line(s, 26.0, [255, 255, 255], 400).unwrap();
            assert_eq!(buf.len(), w * h * 4);
            assert!(w > 20, "{s}: {w}");
            let (_, cut, _) = tr.rasterize_line(s, 26.0, [255, 255, 255], w / 2).unwrap();
            assert!(cut <= w / 2);
        }
    }

    /// Best-effort: load whatever system font exists. Skipped (returns
    /// early, test passes vacuously) on a font-less CI image rather
    /// than failing — the production path already treats text as
    /// optional.
    fn font_or_skip() -> Option<TextRenderer> {
        TextRenderer::load()
    }

    #[test]
    fn empty_input_yields_none() {
        let Some(tr) = font_or_skip() else { return };
        assert!(tr.rasterize_line("", 18.0, [255, 255, 255], 200).is_none());
        assert!(tr.rasterize_line("   ", 18.0, [255, 255, 255], 200).is_none());
        assert!(tr.rasterize_line("x", 18.0, [255, 255, 255], 0).is_none());
    }

    #[test]
    fn produces_rgba_buffer_of_expected_size() {
        let Some(tr) = font_or_skip() else { return };
        let (buf, w, h) = tr
            .rasterize_line("Firefox", 18.0, [230, 230, 240], 400)
            .expect("non-empty label should rasterize");
        assert_eq!(buf.len(), w * h * 4);
        assert!(w > 0 && h > 0);
        // At least one pixel must have non-zero coverage, otherwise the
        // glyph blit silently produced nothing.
        assert!(buf.chunks_exact(4).any(|px| px[3] > 0));
        // RGB is the constant we asked for wherever alpha is set.
        for px in buf.chunks_exact(4) {
            if px[3] > 0 {
                assert_eq!([px[0], px[1], px[2]], [230, 230, 240]);
            }
        }
    }

    #[test]
    fn width_never_exceeds_max() {
        let Some(tr) = font_or_skip() else { return };
        let (_, w, _) = tr
            .rasterize_line(
                "a very long window title that should get truncated hard",
                18.0,
                [255, 255, 255],
                120,
            )
            .expect("some glyphs should fit");
        assert!(w <= 120, "width {w} exceeded max 120");
    }

    #[test]
    fn short_text_is_not_truncated() {
        let Some(tr) = font_or_skip() else { return };
        // Rendered with a generous cap → must match the natural width
        // when capped just above it (no ellipsis path taken).
        let (_, w_big, _) = tr
            .rasterize_line("Term", 18.0, [255, 255, 255], 4000)
            .expect("fits");
        let (_, w_fit, _) = tr
            .rasterize_line("Term", 18.0, [255, 255, 255], w_big + 8)
            .expect("fits");
        assert_eq!(w_big, w_fit, "short text should not be reflowed");
    }

    #[test]
    fn overflowing_text_truncates_below_natural_width() {
        let Some(tr) = font_or_skip() else { return };
        let long = "an extremely long window title that will not fit at all";
        let (_, natural, _) = tr
            .rasterize_line(long, 18.0, [255, 255, 255], 100_000)
            .expect("fits at huge cap");
        let (_, capped, _) = tr
            .rasterize_line(long, 18.0, [255, 255, 255], 150)
            .expect("ellipsis path still renders");
        assert!(capped <= 150, "capped width {capped} exceeded 150");
        assert!(
            capped < natural,
            "expected truncation: capped {capped} >= natural {natural}"
        );
    }
}

/// Greedy two-line word wrap over a width measure (font-free, testable).
fn wrap_two(text: &str, max_w: f32, width: impl Fn(&str) -> f32) -> (String, Option<String>) {
    if width(text) <= max_w {
        return (text.to_string(), None);
    }
    let words: Vec<&str> = text.split_whitespace().collect();
    let mut first = 0;
    for n in 1..words.len() {
        if width(&words[..n].join(" ")) <= max_w {
            first = n;
        } else {
            break;
        }
    }
    if first == 0 {
        return (text.to_string(), None);
    }
    (words[..first].join(" "), Some(words[first..].join(" ")))
}

#[cfg(test)]
mod wrap_tests {
    use super::wrap_two;
    fn w(s: &str) -> f32 {
        s.chars().count() as f32
    }

    #[test]
    fn labels_wrap_on_words() {
        assert_eq!(wrap_two("Altay", 10.0, w), ("Altay".into(), None));
        assert_eq!(
            wrap_two("LibreOffice Writer", 12.0, w),
            ("LibreOffice".into(), Some("Writer".into()))
        );
        assert_eq!(
            wrap_two("GDebi Package Installer", 14.0, w),
            ("GDebi Package".into(), Some("Installer".into()))
        );
        // One long word: nothing to break, the rasteriser ellipsises it.
        assert_eq!(wrap_two("Uzunbirkelimeadı", 6.0, w), ("Uzunbirkelimeadı".into(), None));
    }
}

/// Sort key that orders names the Turkish way: case-insensitive (`I`→`ı`,
/// `İ`→`i`) and with ç ğ ı ö ş ü right after c g h o s u, instead of after
/// `z` as plain code-point order puts them ("Çizim" was listed after "Zar").
/// Ties fall back to the original string so the order stays total.
pub fn turkish_sort_key(s: &str) -> (Vec<u32>, String) {
    const ALFABE: &str = "abcçdefgğhıijklmnoöprsştuüvwxyz";
    let key = s
        .chars()
        .flat_map(|c| -> Vec<char> {
            match c {
                'I' => vec!['ı'],
                'İ' => vec!['i'],
                c => c.to_lowercase().collect(),
            }
        })
        .map(|c| match ALFABE.chars().position(|a| a == c) {
            // Letters first-class: digits/punctuation (< 'a') sort before them,
            // other scripts after, both by code point.
            Some(i) => 0x60 + i as u32,
            None if (c as u32) < 0x60 => c as u32,
            None => 0x1_0000 + c as u32,
        })
        .collect();
    (key, s.to_string())
}

#[cfg(test)]
mod turkish_sort_tests {
    use super::turkish_sort_key as k;
    #[test]
    fn turkish_order() {
        let mut v = vec!["Zar", "Çizim", "Cetvel", "İletki", "Işık", "Ödev", "Oyun", "şema", "Sınav", "Ütü", "Uzay", "2048"];
        v.sort_by_key(|s| k(s));
        assert_eq!(v, ["2048", "Cetvel", "Çizim", "Işık", "İletki", "Oyun", "Ödev", "Sınav", "şema", "Uzay", "Ütü", "Zar"]);
    }
}
