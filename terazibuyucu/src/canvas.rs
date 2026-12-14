//! Düşük düzey çizim: tiny-skia tuvali, fontdue yazısı, şekiller, parça önbelleği.
//!
//! Her şey CPU'da 1920×1080'lik tek bir `Pixmap`e çizilir, sonra softbuffer
//! ile pencereye aktarılır. Pencere farklı boyuttaysa görüntü en-boy oranı
//! korunarak büyütülür/küçültülür (açılar çarpılmasın diye kenarlarda siyah
//! boşluk kalabilir); 4K'da her piksel 2×2 olur.

use std::collections::HashMap;
use std::ops::{Add, Mul, Neg, Sub};

use tiny_skia::{
    Color, FillRule, GradientStop, LineCap, LineJoin, LinearGradient, Paint, Path, PathBuilder, Pixmap, PixmapPaint,
    Point, Rect as SkRect, SpreadMode, Stroke, Transform,
};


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

#[allow(dead_code)]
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
    /// Çizim kayması: parça (`sprite`) çizilirken ekran koordinatları
    /// parçanın yerel koordinatlarına kaydırılır.
    shift: (f32, f32),
    /// Tam ekran durağan sahne (anahtar, görüntü): tek yuvalı önbellek.
    scene: Option<(String, Pixmap)>,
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
        Self { pm: Pixmap::new(w.max(1), h.max(1)).expect("tuval"), text, cache: HashMap::new(), shift: (0.0, 0.0), scene: None }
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

    /// Tuvalin tamamını önbellekteki opak arka planla doldurur.
    pub fn background(&mut self, key: &str, draw: impl FnOnce(&mut Canvas)) {
        let (w, h) = (self.pm.width(), self.pm.height());
        let key = format!("{key}@{w}x{h}");
        self.ensure_cached(&key, w, h, draw);
        if let Some(src) = self.cache.get(&key) {
            self.pm.data_mut().copy_from_slice(src.data());
        }
    }

    fn tf(&self) -> Transform {
        Transform::from_translate(self.shift.0, self.shift.1)
    }

    #[allow(dead_code)]
    /// `w × h` boyutlu, önbellekte tutulan saydam parçayı `(x, y)`'ye koyar.
    /// `draw` ekran koordinatlarıyla çizer (kayma burada ayarlanır); aynı
    /// anahtar yeniden istendiğinde çizilmez, yalnız kopyalanır.
    pub fn sprite(&mut self, key: &str, x: f32, y: f32, w: u32, h: u32, draw: impl FnOnce(&mut Canvas)) {
        let (x, y) = (x.round(), y.round());
        let saved = self.shift;
        self.shift = (saved.0 - x, saved.1 - y);
        self.ensure_cached(key, w, h, draw);
        self.shift = saved;
        if let Some(src) = self.cache.get(key) {
            self.pm.draw_pixmap(x.round() as i32, y.round() as i32, src.as_ref(), &PixmapPaint::default(), Transform::identity(), None);
        }
    }

    /// Durağan sahne: anahtar değişmediyse önceki görüntü kopyalanır, değiştiyse
    /// `draw` tuvale doğrudan çizer ve sonuç saklanır. Her karede yalnız
    /// canlanan parçalar bunun üstüne çizilir.
    pub fn layer(&mut self, key: &str, draw: impl FnOnce(&mut Canvas)) {
        let same = self.scene.as_ref().is_some_and(|(k, pm)| k == key && pm.width() == self.pm.width() && pm.height() == self.pm.height());
        if same {
            if let Some((_, src)) = &self.scene {
                self.pm.data_mut().copy_from_slice(src.data());
            }
            return;
        }
        draw(self);
        match &mut self.scene {
            Some((k, pm)) if pm.width() == self.pm.width() && pm.height() == self.pm.height() => {
                k.clear();
                k.push_str(key);
                pm.data_mut().copy_from_slice(self.pm.data());
            }
            _ => self.scene = Some((key.to_string(), self.pm.clone())),
        }
    }

    pub fn clear(&mut self, c: Color) {
        self.pm.fill(c);
    }

    pub fn fill_path(&mut self, path: &Path, c: Color) {
        self.pm.fill_path(path, &paint(c), FillRule::Winding, self.tf(), None);
    }

    pub fn stroke_path(&mut self, path: &Path, width: f32, c: Color) {
        self.pm.stroke_path(path, &paint(c), &stroke(width), self.tf(), None);
    }

    pub fn rect(&mut self, x: f32, y: f32, w: f32, h: f32, c: Color) {
        if let Some(r) = SkRect::from_xywh(x, y, w, h) {
            self.pm.fill_rect(r, &paint(c), self.tf(), None);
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
        self.pm.fill_path(&path, &p, FillRule::Winding, self.tf(), None);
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

    #[allow(dead_code)]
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
        let (x, y) = (x + self.shift.0, y + self.shift.1);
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

#[allow(dead_code)]
impl Canvas {
    pub fn seg(&mut self, a: V2, b: V2, width: f32, c: Color) {
        self.line(a.x, a.y, b.x, b.y, width, c);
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

// ───────────────────────── 2B vektör ─────────────────────────

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct V2 {
    pub x: f32,
    pub y: f32,
}

pub const fn v2(x: f32, y: f32) -> V2 {
    V2 { x, y }
}

#[allow(dead_code)]
impl V2 {
    pub fn len(self) -> f32 {
        (self.x * self.x + self.y * self.y).sqrt()
    }
    pub fn norm(self) -> V2 {
        let l = self.len();
        if l > 1e-9 {
            self * (1.0 / l)
        } else {
            V2::default()
        }
    }
    pub fn perp(self) -> V2 {
        v2(-self.y, self.x)
    }
    pub fn from_deg(deg: f32) -> V2 {
        let r = deg.to_radians();
        v2(r.cos(), r.sin())
    }
    pub fn rotate(self, deg: f32) -> V2 {
        let (s, c) = deg.to_radians().sin_cos();
        v2(self.x * c - self.y * s, self.x * s + self.y * c)
    }
    pub fn deg(self) -> f32 {
        self.y.atan2(self.x).to_degrees()
    }
    pub fn dist(self, o: V2) -> f32 {
        (self - o).len()
    }
}

impl Add for V2 {
    type Output = V2;
    fn add(self, o: V2) -> V2 {
        v2(self.x + o.x, self.y + o.y)
    }
}
impl Sub for V2 {
    type Output = V2;
    fn sub(self, o: V2) -> V2 {
        v2(self.x - o.x, self.y - o.y)
    }
}
impl Mul<f32> for V2 {
    type Output = V2;
    fn mul(self, k: f32) -> V2 {
        v2(self.x * k, self.y * k)
    }
}
impl Neg for V2 {
    type Output = V2;
    fn neg(self) -> V2 {
        v2(-self.x, -self.y)
    }
}

