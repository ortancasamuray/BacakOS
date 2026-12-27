//! CPU-rasterized real-font atlas — all of tahta's text: the text box,
//! the address bar and toasts (it replaced a hand-rolled 5x7 dot-matrix
//! font that only had uppercase-looking letters and no punctuation).
//!
//! Glyphs are rasterized the first time a text needs them into a single R8
//! coverage bitmap, shelf-packed; `renderer.rs` copies the changed rows to
//! the GPU before each frame (`upload`). Characters the embedded font lacks
//! come from the system's fonts, and Arabic and Indic scripts are shaped
//! (`bacak_dil::yazi`).
//!
//! `push_text` and `measure` show the translation of the text they get, made
//! smaller where it is much wider than the Turkish the panels were laid out
//! for. The `_raw` versions are for text the user typed.
//!
//! Font choice: DejaVu Sans, not Noto Sans (tahta's other embedded font
//! choice, e.g. `bacak-belge`) — `fontdue::Font::horizontal_kern` only
//! reads a TrueType font's *legacy* `kern` table, never modern `GPOS`
//! kerning. NotoSans-Regular.ttf ships kerning as GPOS-only (verified: no
//! `kern` table at all), so kerning would've silently been a no-op with
//! that font. DejaVu Sans carries both, so fontdue's kerning actually
//! fires.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use bacak_dil::yazi::Yazici;
use glam::Vec2;

/// Embedded, not loaded from the system at runtime — tahta ships this in
/// its own binary/.deb rather than depending on `fonts-dejavu-core` being
/// installed. Bitstream Vera license, see `assets/fonts/DEJAVU-LICENSE.txt`.
const FONT_BYTES: &[u8] = include_bytes!("../assets/fonts/DejaVuSans.ttf");

/// Pixel size glyphs are rasterized at — text is always drawn scaled
/// down from this, so it stays comfortably above the text box's biggest
/// on-screen use (the ~30px display line) to look crisp.
const RASTER_PX: f32 = 64.0;

const ATLAS_WIDTH: u32 = 2048;
const ATLAS_HEIGHT: u32 = 2048;

/// fontdue's rasterized coverage is linear — blended straight over a
/// dark UI, thin stems and small text read washed-out/patchy. Same fix
/// `bacak-compositor/src/text.rs` uses: a gamma LUT below 1 lifts low/mid
/// coverage so edges stay crisp. Built once, not per-frame.
const COVERAGE_GAMMA: f32 = 0.72;

#[derive(Clone, Copy)]
struct Glyph {
    uv_min: Vec2,
    uv_max: Vec2,
    /// Rasterized size and baseline-relative bottom-left bearing, in
    /// `RASTER_PX`-space pixels (fontdue's `xmin`/`ymin`).
    size: Vec2,
    bearing: Vec2,
}

/// A laid-out line at `RASTER_PX`: the glyphs' (font, index, x, y up).
struct Line {
    glyphs: Vec<(u16, u16, f32, f32)>,
    width: f32,
}

struct Inner {
    pixels: Vec<u8>, // R8, row-major, `ATLAS_WIDTH` x `ATLAS_HEIGHT`.
    /// Rows changed since the last upload.
    dirty: Option<(u32, u32)>,
    /// Shelf packing: where the next glyph goes and the row's height.
    cursor: (u32, u32),
    row_height: u32,
    /// The atlas filled up; it starts over with the next frame.
    full: bool,
    glyphs: HashMap<(u16, u16), Glyph>,
    lines: HashMap<String, Rc<Line>>,
    writer: Yazici,
}

pub struct FontAtlas {
    inner: RefCell<Inner>,
    /// For `horizontal_kern` and the glyph index per character.
    font: fontdue::Font,
    gamma_lut: [u8; 256],
}

#[repr(C)]
#[derive(Copy, Clone, Debug, bytemuck::Pod, bytemuck::Zeroable)]
pub struct GlyphVertex {
    pub position: [f32; 2],
    pub uv: [f32; 2],
    pub color: [f32; 4],
}

impl GlyphVertex {
    pub const ATTRIBS: [wgpu::VertexAttribute; 3] = wgpu::vertex_attr_array![0 => Float32x2, 1 => Float32x2, 2 => Float32x4];

    pub fn layout() -> wgpu::VertexBufferLayout<'static> {
        wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<GlyphVertex>() as wgpu::BufferAddress,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &Self::ATTRIBS,
        }
    }
}

pub fn embedded_font() -> fontdue::Font {
    fontdue::Font::from_bytes(FONT_BYTES, fontdue::FontSettings::default()).expect("bundled DejaVuSans.ttf failed to parse")
}

impl FontAtlas {
    pub fn new() -> Self {
        let font = embedded_font();
        let mut gamma_lut = [0u8; 256];
        for (i, slot) in gamma_lut.iter_mut().enumerate() {
            let v = (i as f32 / 255.0).powf(COVERAGE_GAMMA);
            *slot = (v * 255.0).round().clamp(0.0, 255.0) as u8;
        }
        let inner = Inner {
            pixels: vec![0; (ATLAS_WIDTH * ATLAS_HEIGHT) as usize],
            dirty: Some((0, ATLAS_HEIGHT)),
            cursor: (0, 0),
            row_height: 0,
            full: false,
            glyphs: HashMap::new(),
            lines: HashMap::new(),
            writer: Yazici::yeni(font.clone(), false),
        };
        Self { inner: RefCell::new(inner), font, gamma_lut }
    }

    pub fn size(&self) -> (u32, u32) {
        (ATLAS_WIDTH, ATLAS_HEIGHT)
    }

    /// Hands the rows changed since the last call to `write`: (first row,
    /// row count, their pixels). Returns whether the atlas had filled up —
    /// this frame may miss glyphs and has to be drawn again.
    pub fn upload(&self, write: impl FnOnce(u32, u32, &[u8])) -> bool {
        let mut a = self.inner.borrow_mut();
        if let Some((from, to)) = a.dirty.take() {
            write(from, to - from, &a.pixels[(from * ATLAS_WIDTH) as usize..(to * ATLAS_WIDTH) as usize]);
        }
        let full = std::mem::take(&mut a.full);
        if full {
            a.pixels.fill(0);
            a.dirty = Some((0, ATLAS_HEIGHT));
            a.cursor = (0, 0);
            a.row_height = 0;
            a.glyphs.clear();
        }
        full
    }

    fn line(&self, text: &str) -> Rc<Line> {
        let mut a = self.inner.borrow_mut();
        if let Some(l) = a.lines.get(text) {
            return l.clone();
        }
        // Plain text in the embedded font is laid out here, with kerning.
        let plain = text.chars().all(|c| !complex(c) && (c.is_whitespace() || self.font.lookup_glyph_index(c) != 0));
        let line = Rc::new(if plain {
            let mut width = 0.0;
            let mut prev = None;
            let mut glyphs = Vec::new();
            for ch in text.chars() {
                if let Some(p) = prev {
                    width += self.font.horizontal_kern(p, ch, RASTER_PX).unwrap_or(0.0);
                }
                prev = Some(ch);
                glyphs.push((0, self.font.lookup_glyph_index(ch), width, 0.0));
                width += self.font.metrics(ch, RASTER_PX).advance_width;
            }
            Line { glyphs, width }
        } else {
            let s = a.writer.satir(text, RASTER_PX as u32);
            Line { glyphs: s.yerler.iter().map(|y| (y.font, y.glif, y.x, y.y)).collect(), width: s.genislik }
        });
        if a.lines.len() > 4000 {
            a.lines.clear();
        }
        a.lines.insert(text.to_string(), line.clone());
        line
    }

    fn glyph(&self, font: u16, index: u16) -> Option<Glyph> {
        let mut a = self.inner.borrow_mut();
        if let Some(g) = a.glyphs.get(&(font, index)) {
            return Some(*g);
        }
        let g = a.writer.glif(font, index, RASTER_PX as u32);
        let (w, h) = (g.width as u32, g.height as u32);
        if a.cursor.0 + w > ATLAS_WIDTH {
            a.cursor = (0, a.cursor.1 + a.row_height + 1);
            a.row_height = 0;
        }
        let (px, py) = a.cursor;
        if py + h > ATLAS_HEIGHT || w > ATLAS_WIDTH {
            a.full = true;
            return None;
        }
        for row in 0..g.height {
            let to = (py as usize + row) * ATLAS_WIDTH as usize + px as usize;
            for (i, &coverage) in g.bitmap[row * g.width..(row + 1) * g.width].iter().enumerate() {
                a.pixels[to + i] = self.gamma_lut[coverage as usize];
            }
        }
        if h > 0 {
            let (from, to) = a.dirty.unwrap_or((py, py + h));
            a.dirty = Some((from.min(py), to.max(py + h)));
        }
        a.cursor.0 += w + 1;
        a.row_height = a.row_height.max(h);
        let atlas = Vec2::new(ATLAS_WIDTH as f32, ATLAS_HEIGHT as f32);
        let glyph = Glyph {
            uv_min: Vec2::new(px as f32, py as f32) / atlas,
            uv_max: Vec2::new((px + w) as f32, (py + h) as f32) / atlas,
            size: Vec2::new(w as f32, h as f32),
            bearing: Vec2::new(g.xmin as f32, g.ymin as f32),
        };
        a.glyphs.insert((font, index), glyph);
        Some(glyph)
    }

    /// Draws `text` as it is, left-to-right so its rasterized cap-height
    /// maps onto `pixel_height`, with `top_left.y + pixel_height` as the
    /// baseline — returning the horizontal advance.
    pub fn push_text_raw(&self, text: &str, top_left: Vec2, pixel_height: f32, color: [f32; 4], out_vertices: &mut Vec<GlyphVertex>, out_indices: &mut Vec<u32>) -> f32 {
        let scale = pixel_height / RASTER_PX;
        let baseline_y = top_left.y + pixel_height;
        let line = self.line(text);
        for &(font, index, x, y) in &line.glyphs {
            let Some(glyph) = self.glyph(font, index).filter(|g| g.size.x > 0.0 && g.size.y > 0.0) else { continue };
            let gx = top_left.x + (x + glyph.bearing.x) * scale;
            let gy = baseline_y - (y + glyph.bearing.y + glyph.size.y) * scale;
            let gw = glyph.size.x * scale;
            let gh = glyph.size.y * scale;
            let base = out_vertices.len() as u32;
            out_vertices.push(GlyphVertex { position: [gx, gy], uv: [glyph.uv_min.x, glyph.uv_min.y], color });
            out_vertices.push(GlyphVertex { position: [gx, gy + gh], uv: [glyph.uv_min.x, glyph.uv_max.y], color });
            out_vertices.push(GlyphVertex { position: [gx + gw, gy], uv: [glyph.uv_max.x, glyph.uv_min.y], color });
            out_vertices.push(GlyphVertex { position: [gx + gw, gy + gh], uv: [glyph.uv_max.x, glyph.uv_max.y], color });
            out_indices.extend_from_slice(&[base, base + 1, base + 2, base + 2, base + 1, base + 3]);
        }
        line.width * scale
    }

    /// The advance `push_text_raw` would return.
    pub fn measure_raw(&self, text: &str, pixel_height: f32) -> f32 {
        self.line(text).width * pixel_height / RASTER_PX
    }

    /// Draws the translation of `text`; see `push_text_raw`.
    pub fn push_text(&self, text: &str, top_left: Vec2, pixel_height: f32, color: [f32; 4], out_vertices: &mut Vec<GlyphVertex>, out_indices: &mut Vec<u32>) -> f32 {
        let (shown, scale) = fitted(text, pixel_height, |t| self.measure_raw(t, pixel_height));
        // Smaller text keeps its middle where the full-size one had it.
        let at = top_left + Vec2::new(0.0, pixel_height * (1.0 - scale) * 0.6);
        self.push_text_raw(shown, at, pixel_height * scale, color, out_vertices, out_indices)
    }

    /// Draws `text` no wider than `room`: Turkish at `height`, as laid out; a
    /// translation as large as the room allows, up to `BUTTON_TEXT`.
    pub fn in_room<'a>(&self, text: &'a str, height: f32, room: f32) -> (&'a str, f32, f32) {
        let (shown, source) = bacak_dil::yazi::gosterim(text);
        let height = match source {
            None => height,
            Some(_) => {
                let height = height.max(BUTTON_TEXT);
                height * (room / self.measure_raw(shown, height).max(1.0)).min(1.0)
            }
        };
        (shown, height, self.measure_raw(shown, height))
    }

    /// Draws `label` in the middle of a button.
    #[allow(clippy::too_many_arguments)]
    pub fn push_centered(&self, label: &str, pos: Vec2, size: Vec2, height: f32, color: [f32; 4], out_vertices: &mut Vec<GlyphVertex>, out_indices: &mut Vec<u32>) {
        let (shown, h, w) = self.in_room(label, height, size.x - 10.0);
        self.push_text_raw(shown, pos + Vec2::new((size.x - w) / 2.0, (size.y - h) / 2.0), h, color, out_vertices, out_indices);
    }

    /// Draws a panel title; a translation may be wider than the Turkish, up to
    /// the space left of the drag dots.
    pub fn push_title(&self, title: &str, pos: Vec2, out_vertices: &mut Vec<GlyphVertex>, out_indices: &mut Vec<u32>) {
        const HEIGHT: f32 = 16.0;
        const ROOM: f32 = 240.0;
        let (shown, h, _) = self.in_room(title, HEIGHT, self.measure_raw(title, HEIGHT).max(ROOM));
        self.push_text_raw(shown, pos + Vec2::new(0.0, (HEIGHT - h) * 0.6), h, [0.95, 0.95, 0.97, 1.0], out_vertices, out_indices);
    }

    /// The advance `push_text` would return, without generating any
    /// geometry — for callers that need to know the width up front.
    pub fn measure(&self, text: &str, pixel_height: f32) -> f32 {
        let (shown, scale) = fitted(text, pixel_height, |t| self.measure_raw(t, pixel_height));
        self.measure_raw(shown, pixel_height * scale)
    }
}

/// Height of button and panel text.
pub const BUTTON_TEXT: f32 = 15.0;

/// The translation of `text` and how much smaller than `height` to draw it
/// so that it takes about the room of the Turkish text.
pub fn fitted(text: &str, height: f32, width: impl Fn(&str) -> f32) -> (&str, f32) {
    let (shown, source) = bacak_dil::yazi::gosterim(text);
    let scale = source.map_or(1.0, |s| bacak_dil::yazi::sigdir(width(shown), width(&s), height));
    (shown, scale)
}

/// Scripts whose letters change shape or order next to each other.
fn complex(c: char) -> bool {
    matches!(c as u32, 0x590..=0xdff | 0xfb1d..=0xfdff | 0xfe70..=0xfeff)
}

/// Word-wraps the translation of `text` to lines no wider than `max_w`;
/// Chinese may break between any two characters.
pub fn wrap(text: &str, max_w: f32, measure: impl Fn(&str) -> f32) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    let mut current = String::new();
    for piece in bacak_dil::yazi::parcala(bacak_dil::tr(text)) {
        let candidate = format!("{current}{piece}");
        if !current.trim().is_empty() && measure(candidate.trim_end()) > max_w {
            lines.push(current.trim_end().to_string());
            current = piece;
        } else {
            current = candidate;
        }
    }
    if !current.trim().is_empty() {
        lines.push(current.trim_end().to_string());
    }
    lines
}

/// `text` cut to fit `max_w` (as measured by `measure`): while editing the
/// end stays visible (where the cursor is), otherwise the start, with "…"
/// marking the cut.
pub fn fit_text(text: &str, max_w: f32, keep_end: bool, measure: impl Fn(&str) -> f32) -> String {
    if measure(text) <= max_w {
        return text.to_string();
    }
    let chars: Vec<char> = bacak_dil::tr(text).chars().collect();
    for n in (0..chars.len()).rev() {
        let cut: String = if keep_end {
            std::iter::once('…').chain(chars[chars.len() - n..].iter().copied()).collect()
        } else {
            chars[..n].iter().copied().chain(std::iter::once('…')).collect()
        };
        if measure(&cut) <= max_w {
            return cut;
        }
    }
    "…".to_string()
}

#[cfg(test)]
mod tests {
    use super::fit_text;

    // One unit per character.
    fn w(t: &str) -> f32 {
        t.chars().count() as f32
    }

    #[test]
    fn long_text_is_cut_at_the_cursor_end_only_while_editing() {
        assert_eq!(fit_text("eba.gov.tr", 20.0, true, w), "eba.gov.tr");
        assert_eq!(fit_text("https://eba.gov.tr/ders", 10.0, false, w), "https://e…");
        assert_eq!(fit_text("https://eba.gov.tr/ders", 10.0, true, w), "…v.tr/ders");
    }
}
