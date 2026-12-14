//! Düşük düzey çizim: tiny-skia tuvali, fontdue yazısı, şekiller, parça önbelleği.
//!
//! Her şey CPU'da 1920×1080'lik tek bir `Pixmap`e çizilir, sonra softbuffer
//! ile pencereye aktarılır. Pencere farklı boyuttaysa görüntü en-boy oranı
//! korunarak büyütülür/küçültülür (açılar çarpılmasın diye kenarlarda siyah
//! boşluk kalabilir); 4K'da her piksel 2×2 olur.

use std::collections::HashMap;

use tiny_skia::{
    Color, FillRule, GradientStop, LineCap, LineJoin, LinearGradient, Paint, Path, PathBuilder, Pixmap, Point,
    Rect as SkRect, SpreadMode, Stroke, Transform,
};

use crate::physics::V2;

/// Renkler tuvale **BGRA bayt sırasıyla** yazılır: tiny-skia "kırmızı"
/// kanalına mavi, "mavi" kanalına kırmızı konur. Böylece tuvalin baytları
/// pencere arabelleğinin (küçük-sonlu 0xXXRRGGBB) bayt düzeniyle aynı olur ve
/// ekrana aktarma düz bir kopya olur. PNG kaydederken `to_rgba_png` geri çevirir.
pub fn hex(c: u32) -> Color {
    Color::from_rgba8(c as u8, (c >> 8) as u8, (c >> 16) as u8, 255)
}

pub fn hexa(c: u32, a: f32) -> Color {
    let mut col = hex(c);
    col.set_alpha(a.clamp(0.0, 1.0));
    col
}

pub fn mix(a: Color, b: Color, t: f32) -> Color {
    let t = t.clamp(0.0, 1.0);
    let f = |x: f32, y: f32| x + (y - x) * t;
    Color::from_rgba(f(a.red(), b.red()), f(a.green(), b.green()), f(a.blue(), b.blue()), f(a.alpha(), b.alpha()))
        .unwrap_or(a)
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Align {
    Left,
    Center,
    Right,
}

const FONT_PATHS: &[&str] = &[
    "/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf",
    "/usr/share/fonts/truetype/noto/NotoSans-Bold.ttf",
    "/usr/share/fonts/opentype/noto/NotoSans-Bold.ttf",
    "/usr/share/fonts/truetype/liberation/LiberationSans-Bold.ttf",
    "/usr/share/fonts/truetype/freefont/FreeSansBold.ttf",
];

type Glyph = (fontdue::Metrics, Vec<u8>);

pub struct TextEngine {
    font: fontdue::Font,
    cache: HashMap<(char, u32), Glyph>,
}

impl TextEngine {
    pub fn load() -> Result<Self, String> {
        for p in FONT_PATHS {
            if let Ok(bytes) = std::fs::read(p) {
                if let Ok(font) = fontdue::Font::from_bytes(bytes, fontdue::FontSettings::default()) {
                    return Ok(Self { font, cache: HashMap::new() });
                }
            }
        }
        Err("Kalın yazı tipi bulunamadı (fonts-dejavu-core paketi kurulu olmalı)".into())
    }

    fn glyph(&mut self, c: char, px: u32) -> &Glyph {
        if self.cache.len() > 6000 {
            self.cache.clear();
        }
        let font = &self.font;
        self.cache.entry((c, px)).or_insert_with(|| font.rasterize(c, px as f32))
    }

    pub fn measure(&mut self, text: &str, px: f32) -> f32 {
        let size = px.round().max(1.0) as u32;
        text.chars().map(|c| self.glyph(c, size).0.advance_width).sum()
    }
}

pub struct Canvas {
    pub pm: Pixmap,
    pub text: TextEngine,
    /// Hazır çizilmiş parçalar (düğmeler, arka plan); boyut değişince silinir.
    cache: HashMap<String, Pixmap>,
}

/// Ön-çarpılmış RGBA kaynağı hedefin üzerine "over" kuralıyla yazar.
fn blit(dst: &mut Pixmap, src: &Pixmap, x: i32, y: i32) {
    let (dw, dh) = (dst.width() as i32, dst.height() as i32);
    let (sw, sh) = (src.width() as i32, src.height() as i32);
    let (x0, y0) = (x.max(0), y.max(0));
    let (x1, y1) = ((x + sw).min(dw), (y + sh).min(dh));
    if x0 >= x1 || y0 >= y1 {
        return;
    }
    let s = src.data();
    let d = dst.data_mut();
    let n = (x1 - x0) as usize * 4;
    for yy in y0..y1 {
        let so = (((yy - y) * sw + (x0 - x)) * 4) as usize;
        let doff = ((yy * dw + x0) * 4) as usize;
        for (dpx, spx) in d[doff..doff + n].chunks_exact_mut(4).zip(s[so..so + n].chunks_exact(4)) {
            let a = spx[3];
            if a == 0 {
                continue;
            }
            if a == 255 {
                dpx.copy_from_slice(spx);
            } else {
                let inv = 255 - a as u32;
                for k in 0..4 {
                    dpx[k] = (spx[k] as u32 + (dpx[k] as u32 * inv + 127) / 255).min(255) as u8;
                }
            }
        }
    }
}

fn paint(c: Color) -> Paint<'static> {
    let mut p = Paint::default();
    p.set_color(c);
    p.anti_alias = true;
    p
}

fn stroke(width: f32) -> Stroke {
    Stroke { width, line_cap: LineCap::Round, line_join: LineJoin::Round, ..Default::default() }
}

pub fn rrect_path(x: f32, y: f32, w: f32, h: f32, r: f32) -> Option<Path> {
    let r = r.min(w / 2.0).min(h / 2.0).max(0.0);
    let k = r * 0.4477; // r × (1 − 0.5523): çeyrek dairenin kübik yaklaşımı
    let mut pb = PathBuilder::new();
    pb.move_to(x + r, y);
    pb.line_to(x + w - r, y);
    pb.cubic_to(x + w - k, y, x + w, y + k, x + w, y + r);
    pb.line_to(x + w, y + h - r);
    pb.cubic_to(x + w, y + h - k, x + w - k, y + h, x + w - r, y + h);
    pb.line_to(x + r, y + h);
    pb.cubic_to(x + k, y + h, x, y + h - k, x, y + h - r);
    pb.line_to(x, y + r);
    pb.cubic_to(x, y + k, x + k, y, x + r, y);
    pb.close();
    pb.finish()
}

impl Canvas {
    pub fn new(w: u32, h: u32, text: TextEngine) -> Self {
        Self { pm: Pixmap::new(w.max(1), h.max(1)).expect("tuval"), text, cache: HashMap::new() }
    }

    fn ensure_cached(&mut self, key: &str, w: u32, h: u32, draw: impl FnOnce(&mut Canvas)) {
        if self.cache.contains_key(key) {
            return;
        }
        if self.cache.len() > 400 {
            self.cache.clear();
        }
        let mut pm = Pixmap::new(w.max(1), h.max(1)).expect("parça");
        std::mem::swap(&mut self.pm, &mut pm);
        draw(self);
        std::mem::swap(&mut self.pm, &mut pm);
        self.cache.insert(key.to_string(), pm);
    }

    /// `key` ile önbellekteki parçayı (yoksa `draw` ile yerel koordinatta
    /// çizerek) `(x, y)` konumuna yapıştırır.
    pub fn sprite(&mut self, key: &str, w: f32, h: f32, x: f32, y: f32, draw: impl FnOnce(&mut Canvas)) {
        self.ensure_cached(key, w.ceil() as u32, h.ceil() as u32, draw);
        if let Some(src) = self.cache.get(key) {
            blit(&mut self.pm, src, x.round() as i32, y.round() as i32);
        }
    }

    /// Tuvalin tamamını önbellekteki opak arka planla doldurur.
    pub fn background(&mut self, key: &str, draw: impl FnOnce(&mut Canvas)) {
        let (w, h) = (self.pm.width(), self.pm.height());
        let key = format!("{key}@{w}x{h}");
        self.ensure_cached(&key, w, h, draw);
        if let Some(src) = self.cache.get(&key) {
            self.pm.data_mut().copy_from_slice(src.data());
        }
    }

    pub fn clear(&mut self, c: Color) {
        self.pm.fill(c);
    }

    pub fn fill_path(&mut self, path: &Path, c: Color) {
        self.pm.fill_path(path, &paint(c), FillRule::Winding, Transform::identity(), None);
    }

    pub fn stroke_path(&mut self, path: &Path, width: f32, c: Color) {
        self.pm.stroke_path(path, &paint(c), &stroke(width), Transform::identity(), None);
    }

    pub fn rect(&mut self, x: f32, y: f32, w: f32, h: f32, c: Color) {
        if let Some(r) = SkRect::from_xywh(x, y, w, h) {
            self.pm.fill_rect(r, &paint(c), Transform::identity(), None);
        }
    }

    pub fn vgrad(&mut self, x: f32, y: f32, w: f32, h: f32, r: f32, top: Color, bottom: Color) {
        let Some(path) = rrect_path(x, y, w, h, r) else { return };
        let Some(shader) = LinearGradient::new(
            Point::from_xy(x, y),
            Point::from_xy(x, y + h),
            vec![GradientStop::new(0.0, top), GradientStop::new(1.0, bottom)],
            SpreadMode::Pad,
            Transform::identity(),
        ) else {
            return;
        };
        let p = Paint { shader, anti_alias: true, ..Default::default() };
        self.pm.fill_path(&path, &p, FillRule::Winding, Transform::identity(), None);
    }

    pub fn rrect(&mut self, x: f32, y: f32, w: f32, h: f32, r: f32, c: Color) {
        if let Some(p) = rrect_path(x, y, w, h, r) {
            self.fill_path(&p, c);
        }
    }

    pub fn rrect_stroke(&mut self, x: f32, y: f32, w: f32, h: f32, r: f32, width: f32, c: Color) {
        if let Some(p) = rrect_path(x, y, w, h, r) {
            self.stroke_path(&p, width, c);
        }
    }

    pub fn circle(&mut self, cx: f32, cy: f32, r: f32, c: Color) {
        if let Some(p) = PathBuilder::from_circle(cx, cy, r.max(0.1)) {
            self.fill_path(&p, c);
        }
    }

    pub fn ring(&mut self, cx: f32, cy: f32, r: f32, width: f32, c: Color) {
        if let Some(p) = PathBuilder::from_circle(cx, cy, r.max(0.1)) {
            self.stroke_path(&p, width, c);
        }
    }

    pub fn line(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, width: f32, c: Color) {
        let mut pb = PathBuilder::new();
        pb.move_to(x1, y1);
        pb.line_to(x2 + 0.01, y2);
        if let Some(p) = pb.finish() {
            self.stroke_path(&p, width, c);
        }
    }

    pub fn polyline(&mut self, pts: &[(f32, f32)], width: f32, c: Color) {
        let mut pb = PathBuilder::new();
        for (i, &(x, y)) in pts.iter().enumerate() {
            if i == 0 {
                pb.move_to(x, y)
            } else {
                pb.line_to(x, y)
            }
        }
        if let Some(p) = pb.finish() {
            self.stroke_path(&p, width, c);
        }
    }

    /// Yazıyı `y` dikey merkezine hizalı çizer; genişliği döner.
    pub fn text(&mut self, s: &str, x: f32, y: f32, px: f32, c: Color, align: Align) -> f32 {
        let size = px.round().max(1.0) as u32;
        let w = self.text.measure(s, px);
        let mut pen = match align {
            Align::Left => x,
            Align::Center => x - w / 2.0,
            Align::Right => x - w,
        };
        let baseline = y + px * 0.36;
        let cu = c.to_color_u8();
        let (cr, cg, cb, ca) = (cu.red() as f32, cu.green() as f32, cu.blue() as f32, cu.alpha() as f32 / 255.0);
        let pw = self.pm.width() as i32;
        let ph = self.pm.height() as i32;
        let data = self.pm.data_mut();
        for ch in s.chars() {
            let (m, bmp) = self.text.glyph(ch, size);
            let gx = (pen + m.xmin as f32).round() as i32;
            let gy = (baseline - m.height as f32 - m.ymin as f32).round() as i32;
            for row in 0..m.height {
                let yy = gy + row as i32;
                if yy < 0 || yy >= ph {
                    continue;
                }
                for col in 0..m.width {
                    let cov = bmp[row * m.width + col];
                    if cov == 0 {
                        continue;
                    }
                    let xx = gx + col as i32;
                    if xx < 0 || xx >= pw {
                        continue;
                    }
                    let a = cov as f32 / 255.0 * ca;
                    let i = ((yy * pw + xx) * 4) as usize;
                    let inv = 1.0 - a;
                    data[i] = (cr * a + data[i] as f32 * inv) as u8;
                    data[i + 1] = (cg * a + data[i + 1] as f32 * inv) as u8;
                    data[i + 2] = (cb * a + data[i + 2] as f32 * inv) as u8;
                    data[i + 3] = (255.0 * a + data[i + 3] as f32 * inv) as u8;
                }
            }
            pen += m.advance_width;
        }
        w
    }

    /// Kalın kenarlı yazı (arka sıralardan okunurluk için).
    pub fn text_outline(&mut self, s: &str, x: f32, y: f32, px: f32, fill: Color, outline: Color, align: Align) -> f32 {
        let o = (px * 0.06).max(2.0);
        for (dx, dy) in [(-o, 0.0), (o, 0.0), (0.0, -o), (0.0, o), (-o * 0.7, -o * 0.7), (o * 0.7, -o * 0.7), (-o * 0.7, o * 0.7), (o * 0.7, o * 0.7)] {
            self.text(s, x + dx, y + dy, px, outline, align);
        }
        self.text(s, x, y, px, fill, align)
    }

    /// Tuvali `out_w × out_h` pencere arabelleğine (0RGB) oranı koruyarak
    /// sığdırır; dönen `(ölçek, x kayması, y kayması)` dokunuşları geri
    /// çevirmek içindir. Tuval BGRA düzeninde olduğundan aynı boyutta düz kopyadır.
    pub fn present(&self, out: &mut [u32], out_w: usize, out_h: usize) -> (f32, f32, f32) {
        let pw = self.pm.width() as usize;
        let ph = self.pm.height() as usize;
        let data = self.pm.data();
        let px = |c: &[u8]| u32::from_le_bytes([c[0], c[1], c[2], 0]);
        if pw == out_w && ph == out_h {
            for (o, c) in out.iter_mut().zip(data.chunks_exact(4)) {
                *o = px(c);
            }
            return (1.0, 0.0, 0.0);
        }
        let k = (out_w as f32 / pw as f32).min(out_h as f32 / ph as f32);
        let (dw, dh) = (((pw as f32 * k) as usize).min(out_w), ((ph as f32 * k) as usize).min(out_h));
        let (ox, oy) = ((out_w - dw) / 2, (out_h - dh) / 2);
        let xmap: Vec<usize> = (0..dw).map(|x| (x * pw / dw).min(pw - 1) * 4).collect();
        for y in 0..out_h {
            let orow = &mut out[y * out_w..(y + 1) * out_w];
            if y < oy || y >= oy + dh {
                orow.fill(0);
                continue;
            }
            let sy = ((y - oy) * ph / dh).min(ph - 1);
            let row = &data[sy * pw * 4..(sy + 1) * pw * 4];
            orow[..ox].fill(0);
            orow[ox + dw..].fill(0);
            for (o, &sx) in orow[ox..ox + dw].iter_mut().zip(xmap.iter()) {
                *o = px(&row[sx..sx + 4]);
            }
        }
        (k, ox as f32, oy as f32)
    }

    /// Önizleme için: BGRA tuvali gerçek renkleriyle PNG olarak kaydeder.
    pub fn save_png(&self, path: &str) -> Result<(), String> {
        let mut pm = self.pm.clone();
        for c in pm.data_mut().chunks_exact_mut(4) {
            c.swap(0, 2);
        }
        pm.save_png(path).map_err(|e| e.to_string())
    }
}

// ───────────────────────── geometri çizimleri ─────────────────────────

impl Canvas {
    pub fn seg(&mut self, a: V2, b: V2, width: f32, c: Color) {
        self.line(a.x, a.y, b.x, b.y, width, c);
    }

    /// Kesikli çizgi (yüzey normali için).
    pub fn dashed(&mut self, a: V2, b: V2, width: f32, dash: f32, c: Color) {
        let len = a.dist(b);
        if len < 1.0 {
            return;
        }
        let d = (b - a) * (1.0 / len);
        let mut t = 0.0;
        while t < len {
            let e = (t + dash).min(len);
            self.seg(a + d * t, a + d * e, width, c);
            t += dash * 2.0;
        }
    }

    pub fn polygon(&mut self, pts: &[V2], c: Color) {
        let mut pb = PathBuilder::new();
        for (i, p) in pts.iter().enumerate() {
            if i == 0 {
                pb.move_to(p.x, p.y)
            } else {
                pb.line_to(p.x, p.y)
            }
        }
        pb.close();
        if let Some(p) = pb.finish() {
            self.fill_path(&p, c);
        }
    }

}
