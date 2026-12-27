//! "Hakkında" card: name, packaged version, licence and addresses.
//! Centered and modal like the "Aç" panel; "Kapat" at its bottom or a touch
//! outside closes it. Its other button opens the language grid. The addresses are plain text — the board runs full
//! screen, also in student mode, so nothing here opens a browser.

use bacak_dil::trt;
use glam::Vec2;

use crate::font_atlas::{FontAtlas, GlyphVertex};
use crate::stroke::{push_circle, push_line, push_rect, Vertex};

const PANEL: Vec2 = Vec2::new(620.0, 356.0);
const PADDING: f32 = 28.0;
const ICON: f32 = 112.0;
const CLOSE: Vec2 = Vec2::new(200.0, 56.0);
const LANGUAGE_W: f32 = 290.0;

const COLOR_SHADE: [f32; 4] = [0.0, 0.0, 0.0, 0.45];
const COLOR_PANEL_BG: [f32; 4] = [0.12, 0.13, 0.17, 1.0];
const COLOR_ACCENT: [f32; 4] = [0.23, 0.51, 0.96, 1.0];
const COLOR_BUTTON: [f32; 4] = [0.21, 0.23, 0.29, 1.0];
const COLOR_VERSION: [f32; 4] = [0.54, 0.71, 1.0, 1.0];
const COLOR_TEXT: [f32; 4] = [0.95, 0.95, 0.97, 1.0];
const COLOR_DETAIL: [f32; 4] = [0.95, 0.95, 0.97, 0.62];
const COLOR_BOARD: [f32; 4] = [0.227, 0.259, 0.337, 1.0];
const COLOR_FRAME: [f32; 4] = [0.33, 0.37, 0.47, 1.0];

/// `"0.1.0-39"`: the crate version and the Debian revision.
pub fn version() -> String {
    let revision = include_str!("../Cargo.toml").lines().find_map(|line| {
        let (key, value) = line.split_once('=')?;
        (key.trim() == "revision").then(|| value.trim().trim_matches('"'))
    });
    format!("{}-{}", env!("CARGO_PKG_VERSION"), revision.unwrap_or("0"))
}

fn rect(screen: Vec2) -> (Vec2, Vec2) {
    (((screen - PANEL) / 2.0).round(), PANEL)
}

fn close_rect(screen: Vec2) -> (Vec2, Vec2) {
    let (pos, size) = rect(screen);
    (Vec2::new(pos.x + (size.x + LANGUAGE_W + 16.0 - CLOSE.x) / 2.0, pos.y + size.y - CLOSE.y - 20.0), CLOSE)
}

fn inside((pos, size): (Vec2, Vec2), p: Vec2) -> bool {
    p.cmpge(pos).all() && p.cmple(pos + size).all()
}

fn language_rect(screen: Vec2) -> (Vec2, Vec2) {
    let (pos, size) = close_rect(screen);
    (pos - Vec2::new(LANGUAGE_W + 16.0, 0.0), Vec2::new(LANGUAGE_W, size.y))
}

// The language grid: "system language" and the languages, then "Kapat".
const COLUMNS: usize = 4;
const GAP: f32 = 10.0;

fn grid(screen: Vec2) -> ((Vec2, Vec2), Vec2) {
    let size = Vec2::new(760.0, 560.0).min(screen - Vec2::splat(24.0));
    let rows = (bacak_dil::DILLER.len() + 1).div_ceil(COLUMNS) as f32;
    let room = size - Vec2::new(PADDING * 2.0, PADDING * 2.0 + CLOSE.y + GAP);
    let cell = Vec2::new((room.x + GAP) / COLUMNS as f32, (room.y + GAP) / rows);
    ((((screen - size) / 2.0).round(), size), cell)
}

fn cell_rect(screen: Vec2, i: usize) -> (Vec2, Vec2) {
    let ((pos, _), cell) = grid(screen);
    (pos + Vec2::splat(PADDING) + Vec2::new((i % COLUMNS) as f32, (i / COLUMNS) as f32) * cell, cell - Vec2::splat(GAP))
}

fn grid_close_rect(screen: Vec2) -> (Vec2, Vec2) {
    let ((pos, size), _) = grid(screen);
    (Vec2::new(pos.x + (size.x - CLOSE.x) / 2.0, pos.y + size.y - CLOSE.y - PADDING), CLOSE)
}

/// Which of its two pages the open card shows.
#[derive(Default)]
pub struct About {
    languages: bool,
}

impl About {
    /// Handles a touch; `false` when it closes the card.
    pub fn press_at(&mut self, screen: Vec2, p: Vec2) -> bool {
        if self.languages {
            if let Some(i) = (0..=bacak_dil::DILLER.len()).find(|&i| inside(cell_rect(screen, i), p)) {
                bacak_dil::sec(if i == 0 { "" } else { bacak_dil::DILLER[i - 1].0 });
                self.languages = false;
            } else if inside(grid_close_rect(screen), p) || !inside(grid(screen).0, p) {
                self.languages = false;
            }
            return true;
        }
        if inside(language_rect(screen), p) {
            self.languages = true;
            return true;
        }
        !inside(close_rect(screen), p) && inside(rect(screen), p)
    }
}

fn button((pos, size): (Vec2, Vec2), label: &str, h: f32, color: [f32; 4], font: &FontAtlas, out_v: &mut Vec<Vertex>, out_i: &mut Vec<u32>, glyph_v: &mut Vec<GlyphVertex>, glyph_i: &mut Vec<u32>) {
    push_rect(pos, size, color, out_v, out_i);
    let h = h * ((size.x - 12.0) / font.measure(label, h)).min(1.0);
    let w = font.measure(label, h);
    font.push_text(label, pos + (size - Vec2::new(w, h)) / 2.0, h, COLOR_TEXT, glyph_v, glyph_i);
}

/// The app icon (`tahta.svg`) from the board's own shapes.
fn draw_icon(pos: Vec2, out_v: &mut Vec<Vertex>, out_i: &mut Vec<u32>) {
    let k = ICON / 64.0;
    let at = |x: f32, y: f32| pos + Vec2::new(x, y) * k;
    push_line(at(28.0, 46.0), at(22.0, 58.0), 4.0 * k, COLOR_FRAME, out_v, out_i);
    push_line(at(36.0, 46.0), at(42.0, 58.0), 4.0 * k, COLOR_FRAME, out_v, out_i);
    push_rect(at(6.0, 10.0), Vec2::new(52.0, 36.0) * k, COLOR_FRAME, out_v, out_i);
    push_rect(at(9.0, 13.0), Vec2::new(46.0, 30.0) * k, COLOR_BOARD, out_v, out_i);
    // The icon's pen stroke: two cubic Béziers, the second one smooth.
    let curves = [[(16.0, 34.0), (22.0, 20.0), (30.0, 20.0), (34.0, 28.0)], [(34.0, 28.0), (38.0, 36.0), (46.0, 34.0), (50.0, 20.0)]];
    for c in curves {
        let [a, b, d, e] = c.map(|(x, y)| at(x, y));
        let point = |t: f32| {
            let u = 1.0 - t;
            a * u * u * u + b * 3.0 * u * u * t + d * 3.0 * u * t * t + e * t * t * t
        };
        for i in 0..14 {
            let (p, q) = (point(i as f32 / 14.0), point((i + 1) as f32 / 14.0));
            push_line(p, q, 3.0 * k, COLOR_TEXT, out_v, out_i);
            push_circle(q, 1.5 * k, COLOR_TEXT, 10, out_v, out_i);
        }
    }
    push_circle(at(50.0, 20.0), 3.5 * k, COLOR_ACCENT, 20, out_v, out_i);
}

impl About {
    pub fn render(&self, screen: Vec2, font: &FontAtlas, out_v: &mut Vec<Vertex>, out_i: &mut Vec<u32>, glyph_v: &mut Vec<GlyphVertex>, glyph_i: &mut Vec<u32>) {
        push_rect(Vec2::ZERO, screen, COLOR_SHADE, out_v, out_i);
        if self.languages {
            let ((pos, size), _) = grid(screen);
            push_rect(pos - Vec2::splat(1.0), size + Vec2::splat(2.0), COLOR_FRAME, out_v, out_i);
            push_rect(pos, size, COLOR_PANEL_BG, out_v, out_i);
            let chosen = bacak_dil::secili();
            for (i, (code, name)) in std::iter::once(("", "Sistem dili")).chain(bacak_dil::DILLER.iter().copied()).enumerate() {
                let color = if code == chosen { COLOR_ACCENT } else { COLOR_BUTTON };
                button(cell_rect(screen, i), name, 18.0, color, font, out_v, out_i, glyph_v, glyph_i);
            }
            button(grid_close_rect(screen), "Kapat", 22.0, COLOR_BUTTON, font, out_v, out_i, glyph_v, glyph_i);
            return;
        }
        let (pos, size) = rect(screen);
        push_rect(pos - Vec2::splat(1.0), size + Vec2::splat(2.0), COLOR_FRAME, out_v, out_i);
        push_rect(pos, size, COLOR_PANEL_BG, out_v, out_i);
        draw_icon(pos + Vec2::splat(PADDING), out_v, out_i);

        let x = pos.x + PADDING + ICON + 24.0;
        let mut y = pos.y + PADDING;
        let version = trt("Sürüm {}", &[&version()]);
        for (text, height, color, step) in [
            ("Tahta", 32.0, COLOR_TEXT, 44.0),
            (version.as_str(), 18.0, COLOR_VERSION, 34.0),
            ("Etkileşimli tahtalar için ders tahtası.", 19.0, COLOR_TEXT, 36.0),
            ("Özgür yazılımdır: GNU GPL 3.0 ya da sonraki sürümleri", 15.0, COLOR_DETAIL, 26.0),
            ("github.com/ortancasamuray/BacakOS", 15.0, COLOR_DETAIL, 26.0),
            ("www.anadolupanteri.org.tr", 15.0, COLOR_DETAIL, 26.0),
        ] {
            font.push_text(text, Vec2::new(x, y), height, color, glyph_v, glyph_i);
            y += step;
        }

        let language = format!("Dil / Language: {}", bacak_dil::etkin_ad());
        button(language_rect(screen), &language, 18.0, COLOR_BUTTON, font, out_v, out_i, glyph_v, glyph_i);
        button(close_rect(screen), "Kapat", 22.0, COLOR_ACCENT, font, out_v, out_i, glyph_v, glyph_i);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn closes_from_its_button_and_from_outside_only() {
        let screen = Vec2::new(1920.0, 1080.0);
        let middle = |(pos, size): (Vec2, Vec2)| pos + size / 2.0;
        let mut a = About::default();
        assert!(!a.press_at(screen, middle(close_rect(screen))));
        assert!(!a.press_at(screen, Vec2::new(20.0, 20.0)));
        assert!(a.press_at(screen, rect(screen).0 + Vec2::splat(PADDING)));
        // The language grid closes back to the card.
        assert!(a.press_at(screen, middle(language_rect(screen))) && a.languages);
        assert!(a.press_at(screen, middle(grid_close_rect(screen))) && !a.languages);
        let small = Vec2::new(800.0, 480.0);
        let (pos, size) = cell_rect(small, bacak_dil::DILLER.len());
        assert!(pos.y + size.y < grid_close_rect(small).0.y && size.y > 25.0);
    }

    #[test]
    fn texts_fit_the_card_and_the_font_has_their_letters() {
        let font = FontAtlas::new();
        let room = PANEL.x - PADDING * 2.0 - ICON - 24.0;
        assert!(font.measure("Özgür yazılımdır: GNU GPL 3.0 ya da sonraki sürümleri", 15.0) <= room);
        assert!(font.measure("Etkileşimli tahtalar için ders tahtası.", 19.0) <= room);
        assert!(!version().ends_with("-0"));
    }
}
