//! Düşük düzey çizim: tiny-skia tuvali, fontdue yazısı, dövüşçü ve efektler.
//!
//! Her şey CPU'da tek bir `Pixmap`e çizilir, sonra softbuffer ile pencereye
//! kopyalanır. 4K ekranlarda tuval yarı çözünürlükte tutulup 2× büyütülür.

use std::collections::HashMap;

use tiny_skia::{
    Color, FillRule, GradientStop, LineCap, LineJoin, LinearGradient, Paint, Path, PathBuilder, Pixmap, Point,
    Rect as SkRect, SpreadMode, Stroke, Transform,
};

use crate::combat::{AttackKind, Fighter, Pose};
use crate::sprite::SpriteSet;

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
    /// PNG dövüşçü görselleri (yoksa geometrik çizim).
    pub sprites: [Option<SpriteSet>; 2],
}

/// Ön-çarpılmış RGBA kaynağı hedefin üzerine "over" kuralıyla yazar.
fn blit(dst: &mut Pixmap, src: &Pixmap, x: i32, y: i32) {
    blit_tint(dst, src, x, y, 0.0);
}

/// `white` > 0 ise kaynak beyaza doğru karıştırılır (darbe parlaması).
fn blit_tint(dst: &mut Pixmap, src: &Pixmap, x: i32, y: i32, white: f32) {
    let wk = (white.clamp(0.0, 1.0) * 256.0) as u32;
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
        let sp = &s[so..so + n];
        let dp = &mut d[doff..doff + n];
        for (dpx, spx) in dp.chunks_exact_mut(4).zip(sp.chunks_exact(4)) {
            let a = spx[3];
            if a == 0 {
                continue;
            }
            let mut s = [spx[0], spx[1], spx[2], a];
            if wk > 0 {
                for v in s.iter_mut().take(3) {
                    *v = (*v as u32 + (((a as u32 - (*v as u32).min(a as u32)) * wk) >> 8)) as u8;
                }
            }
            if a == 255 {
                dpx.copy_from_slice(&s);
            } else {
                let inv = 255 - a as u32;
                for k in 0..4 {
                    dpx[k] = (s[k] as u32 + (dpx[k] as u32 * inv + 127) / 255).min(255) as u8;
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
        Self { pm: Pixmap::new(w.max(1), h.max(1)).expect("tuval"), text, cache: HashMap::new(), sprites: [None, None] }
    }

    /// Oyuncunun PNG pozunu ayak çapası `(x, floor)` olacak biçimde çizer;
    /// görsel yoksa `None`. Dönen dikdörtgen: (sol, üst, genişlik, yükseklik).
    pub fn sprite_pose(&mut self, p: usize, pose: Pose, height: f32, mirror: bool, x: f32, floor: f32, white: f32) -> Option<(f32, f32, f32, f32)> {
        let set = self.sprites.get_mut(p)?.as_mut()?;
        let pl = set.get(pose, height, mirror)?;
        let (px, py) = (x + pl.dx, floor + pl.dy);
        blit_tint(&mut self.pm, pl.pm, px.round() as i32, py.round() as i32, white);
        Some((px, py, pl.pm.width() as f32, pl.pm.height() as f32))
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

    pub fn resize(&mut self, w: u32, h: u32) {
        let (w, h) = (w.max(1), h.max(1));
        if w != self.pm.width() || h != self.pm.height() {
            self.pm = Pixmap::new(w, h).expect("tuval");
            self.cache.clear();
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

    pub fn oval(&mut self, cx: f32, cy: f32, rx: f32, ry: f32, c: Color) {
        if let Some(r) = SkRect::from_xywh(cx - rx, cy - ry, rx * 2.0, ry * 2.0) {
            if let Some(p) = PathBuilder::from_oval(r) {
                self.fill_path(&p, c);
            }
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

    pub fn star(&mut self, cx: f32, cy: f32, r_out: f32, r_in: f32, n: usize, rot: f32, c: Color) {
        let mut pb = PathBuilder::new();
        for i in 0..n * 2 {
            let r = if i % 2 == 0 { r_out } else { r_in };
            let a = rot + i as f32 * std::f32::consts::PI / n as f32 - std::f32::consts::FRAC_PI_2;
            let (x, y) = (cx + a.cos() * r, cy + a.sin() * r);
            if i == 0 {
                pb.move_to(x, y)
            } else {
                pb.line_to(x, y)
            }
        }
        pb.close();
        if let Some(p) = pb.finish() {
            self.fill_path(&p, c);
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

    /// Tuvali pencere arabelleğine (0RGB) kopyalar; boyut farklıysa en yakın
    /// komşuyla büyütür. Tuval zaten BGRA düzeninde olduğundan bu bir kopyadır.
    pub fn present(&self, out: &mut [u32], out_w: usize, out_h: usize) {
        let pw = self.pm.width() as usize;
        let ph = self.pm.height() as usize;
        let data = self.pm.data();
        let px = |c: &[u8]| u32::from_le_bytes([c[0], c[1], c[2], 0]);
        if pw == out_w && ph == out_h {
            for (o, c) in out.iter_mut().zip(data.chunks_exact(4)) {
                *o = px(c);
            }
            return;
        }
        let xmap: Vec<usize> = (0..out_w).map(|x| (x * pw / out_w).min(pw - 1) * 4).collect();
        for y in 0..out_h {
            let sy = (y * ph / out_h).min(ph - 1);
            let row = &data[sy * pw * 4..(sy + 1) * pw * 4];
            let orow = &mut out[y * out_w..(y + 1) * out_w];
            for (o, &sx) in orow.iter_mut().zip(xmap.iter()) {
                *o = px(&row[sx..sx + 4]);
            }
        }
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

// ───────────────────────── dövüşçü ─────────────────────────

pub struct FighterStyle {
    pub body: u32,
    pub dark: u32,
    pub accent: u32,
    pub glove: u32,
}

pub const STYLES: [FighterStyle; 2] = [
    FighterStyle { body: 0x2F80ED, dark: 0x0B1F45, accent: 0xFFD23F, glove: 0xFFD23F },
    FighterStyle { body: 0xF2552C, dark: 0x3D0E06, accent: 0x3DDC97, glove: 0x3DDC97 },
];

const SKIN: u32 = 0xFFD3A1;

type P = (f32, f32);

struct Skel {
    hip: P,
    neck: P,
    head: P,
    f_elbow: P,
    f_hand: P,
    b_elbow: P,
    b_hand: P,
    f_knee: P,
    f_foot: P,
    b_knee: P,
    b_foot: P,
}

fn lerp(a: P, b: P, t: f32) -> P {
    (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t)
}

/// Saldırının uzama eğrisi: hızlı çıkış, kısa tutuş, geri çekilme.
pub fn attack_extension(t: f32) -> f32 {
    if t < 0.2 {
        t / 0.2
    } else if t < 0.38 {
        1.0
    } else {
        (1.0 - (t - 0.38) / 0.2).max(0.0)
    }
}

fn skeleton(pose: Pose, t: f32, time: f32, phase: f32) -> Skel {
    let b = (time * 4.0 + phase).sin() * 1.2;
    let mut s = Skel {
        hip: (0.0, -46.0 + b * 0.5),
        neck: (2.0, -76.0 + b),
        head: (3.0, -89.0 + b),
        f_elbow: (14.0, -64.0 + b),
        f_hand: (21.0, -77.0 + b),
        b_elbow: (6.0, -61.0 + b),
        b_hand: (13.0, -72.0 + b),
        f_knee: (10.0, -24.0),
        f_foot: (14.0, 0.0),
        b_knee: (-8.0, -24.0),
        b_foot: (-15.0, 0.0),
    };
    match pose {
        Pose::Idle => {}
        Pose::WindUp(kind) => {
            let k = (t / 0.25).min(1.0);
            s.hip.1 += 3.0 * k;
            s.neck = (s.neck.0 - 4.0 * k, s.neck.1 + 3.0 * k);
            s.head = (s.head.0 - 5.0 * k, s.head.1 + 3.0 * k);
            if kind == AttackKind::HeavyKick {
                s.f_knee = lerp(s.f_knee, (14.0, -36.0), k);
                s.f_foot = lerp(s.f_foot, (6.0, -16.0), k);
            } else {
                s.f_hand = lerp(s.f_hand, (8.0, -70.0), k);
                s.f_elbow = lerp(s.f_elbow, (2.0, -62.0), k);
            }
        }
        Pose::Attack(kind) => {
            let e = attack_extension(t);
            if kind == AttackKind::HeavyKick {
                s.f_knee = lerp(s.f_knee, (24.0, -46.0), e);
                s.f_foot = lerp(s.f_foot, (48.0, -58.0), e);
                s.neck = lerp(s.neck, (-6.0, -74.0), e);
                s.head = lerp(s.head, (-9.0, -86.0), e);
                s.hip = lerp(s.hip, (-2.0, -44.0), e);
            } else {
                s.f_elbow = lerp(s.f_elbow, (30.0, -73.0), e);
                s.f_hand = lerp(s.f_hand, (50.0, -76.0), e);
                s.neck = lerp(s.neck, (8.0, -75.0), e);
                s.head = lerp(s.head, (10.0, -88.0), e);
                s.b_foot = lerp(s.b_foot, (-20.0, 0.0), e);
            }
        }
        Pose::Block => {
            s.f_elbow = (12.0, -72.0);
            s.f_hand = (17.0, -88.0);
            s.b_elbow = (10.0, -62.0);
            s.b_hand = (16.0, -74.0);
            s.neck = (-1.0, -74.0);
            s.head = (-2.0, -87.0);
        }
        Pose::Hit => {
            let k = (1.0 - t / 0.45).clamp(0.0, 1.0);
            s.neck = (2.0 - 10.0 * k, -75.0);
            s.head = (3.0 - 14.0 * k, -86.0);
            s.f_elbow = (4.0, -76.0);
            s.f_hand = (8.0 + 4.0 * k, -92.0);
            s.b_elbow = (-8.0, -74.0);
            s.b_hand = (-14.0, -88.0);
        }
        Pose::Stunned => {
            let sw = (time * 5.0).sin() * 5.0;
            s.neck = (2.0 + sw, -74.0);
            s.head = (3.0 + sw * 1.4, -87.0);
            s.f_elbow = (10.0 + sw * 0.5, -58.0);
            s.f_hand = (13.0 + sw * 0.5, -46.0);
            s.b_elbow = (2.0 + sw * 0.5, -58.0);
            s.b_hand = (4.0 + sw * 0.5, -45.0);
            s.f_knee = (8.0, -22.0);
            s.b_knee = (-6.0, -22.0);
        }
        Pose::Special => {
            let k = (t / 0.3).min(1.0);
            s.f_elbow = lerp(s.f_elbow, (22.0, -68.0), k);
            s.f_hand = lerp(s.f_hand, (36.0, -68.0), k);
            s.b_elbow = lerp(s.b_elbow, (18.0, -62.0), k);
            s.b_hand = lerp(s.b_hand, (34.0, -62.0), k);
            s.neck = lerp(s.neck, (6.0, -74.0), k);
            s.head = lerp(s.head, (7.0, -87.0), k);
            s.f_knee = (14.0, -22.0);
            s.f_foot = (22.0, 0.0);
            s.b_knee = (-12.0, -22.0);
            s.b_foot = (-22.0, 0.0);
        }
        Pose::Victory => {
            let j = (time * 5.0).sin().abs() * 10.0;
            s.hip.1 -= j;
            s.neck = (0.0, -76.0 - j);
            s.head = (0.0, -90.0 - j);
            s.f_elbow = (12.0, -92.0 - j);
            s.f_hand = (16.0, -110.0 - j);
            s.b_elbow = (-10.0, -92.0 - j);
            s.b_hand = (-14.0, -110.0 - j);
            s.f_knee = (8.0, -24.0 - j);
            s.f_foot = (10.0, -j);
            s.b_knee = (-8.0, -24.0 - j);
            s.b_foot = (-10.0, -j);
        }
        Pose::Ko => {
            s.hip = (-6.0, -12.0);
            s.neck = (-14.0, -40.0);
            s.head = (-18.0, -53.0);
            s.f_knee = (8.0, -18.0);
            s.f_foot = (24.0, -2.0);
            s.b_knee = (4.0, -14.0);
            s.b_foot = (20.0, 0.0);
            s.f_elbow = (-4.0, -24.0);
            s.f_hand = (6.0, -10.0);
            s.b_elbow = (-20.0, -24.0);
            s.b_hand = (-24.0, -8.0);
        }
    }
    s
}

/// Çizgi film tarzı geometrik dövüşçü. `facing`: +1 sağa, −1 sola bakar.
#[allow(clippy::too_many_arguments)]
pub fn draw_fighter(c: &mut Canvas, f: &Fighter, p: usize, x: f32, floor: f32, height: f32, facing: f32, time: f32, phase: f32) {
    if c.sprites[p].is_some() && draw_fighter_sprite(c, f, p, x, floor, height, facing, time, phase) {
        return;
    }
    let style = &STYLES[p];
    let u = height / 100.0;
    let sk = skeleton(f.pose, f.pose_t, time, phase);
    let tp = |p: P| (x + p.0 * u * facing, floor + p.1 * u);
    let flash = f.flash;
    let tint = |col: u32| mix(hex(col), hex(0xFFFFFF), flash * 0.8);
    let outline = hex(style.dark);

    // Gölge
    c.oval(x, floor + 2.0 * u, 26.0 * u, 5.0 * u, hexa(0x000000, 0.35));

    let limb = |c: &mut Canvas, a: P, b: P, d: P, col: Color| {
        let (a, b, d) = (tp(a), tp(b), tp(d));
        c.polyline(&[a, b, d], 12.0 * u, outline);
        c.polyline(&[a, b, d], 7.5 * u, col);
    };

    let body = tint(style.body);
    let back_col = mix(body, hex(0x000000), 0.25);

    // Arka bacak ve kol
    limb(c, sk.hip, sk.b_knee, sk.b_foot, back_col);
    let bf = tp(sk.b_foot);
    c.circle(bf.0, bf.1 - 2.0 * u, 5.5 * u, outline);
    limb(c, sk.neck, sk.b_elbow, sk.b_hand, back_col);
    let bh = tp(sk.b_hand);
    c.circle(bh.0, bh.1, 7.5 * u, outline);
    c.circle(bh.0, bh.1, 5.8 * u, mix(tint(style.glove), hex(0x000000), 0.2));

    // Gövde
    let (h, n) = (tp(sk.hip), tp(sk.neck));
    c.line(h.0, h.1, n.0, n.1, 24.0 * u, outline);
    c.line(h.0, h.1, n.0, n.1, 19.0 * u, body);
    // Kuşak
    c.line(h.0 - 7.0 * u, h.1 - 2.0 * u, h.0 + 7.0 * u, h.1 - 2.0 * u, 5.0 * u, hex(style.accent));

    // Baş
    let hd = tp(sk.head);
    c.circle(hd.0, hd.1, 12.0 * u, outline);
    c.circle(hd.0, hd.1, 10.2 * u, tint(SKIN));
    // Saç bandı ve uçları
    c.line(hd.0 - 10.0 * u, hd.1 - 4.0 * u, hd.0 + 10.0 * u, hd.1 - 4.0 * u, 4.0 * u, hex(style.accent));
    let tail = (time * 6.0 + phase).sin() * 2.0 * u;
    c.line(hd.0 - 10.0 * u * facing, hd.1 - 4.0 * u, hd.0 - 18.0 * u * facing, hd.1 - 1.0 * u + tail, 3.0 * u, hex(style.accent));
    // Gözler
    let ex = hd.0 + 4.0 * u * facing;
    let ey = hd.1 - 0.5 * u;
    let eye = hex(0x1A1A1A);
    match f.pose {
        Pose::Ko | Pose::Stunned => {
            for dx in [-2.5, 2.5] {
                let cx = ex + dx * u;
                c.line(cx - 1.4 * u, ey - 1.4 * u, cx + 1.4 * u, ey + 1.4 * u, 1.1 * u, eye);
                c.line(cx - 1.4 * u, ey + 1.4 * u, cx + 1.4 * u, ey - 1.4 * u, 1.1 * u, eye);
            }
        }
        Pose::Victory => {
            for dx in [-2.5, 2.5] {
                let cx = ex + dx * u;
                c.polyline(&[(cx - 1.6 * u, ey + 0.6 * u), (cx, ey - 1.2 * u), (cx + 1.6 * u, ey + 0.6 * u)], 1.0 * u, eye);
            }
        }
        _ => {
            c.circle(ex - 2.5 * u, ey, 1.4 * u, eye);
            c.circle(ex + 2.5 * u, ey, 1.4 * u, eye);
        }
    }
    // Ağız
    let my = hd.1 + 5.0 * u;
    match f.pose {
        Pose::Hit | Pose::Stunned | Pose::Ko => c.circle(ex, my, 1.6 * u, eye),
        _ => c.line(ex - 2.0 * u, my, ex + 2.0 * u, my, 1.0 * u, eye),
    }

    // Ön bacak ve kol
    limb(c, sk.hip, sk.f_knee, sk.f_foot, body);
    let ff = tp(sk.f_foot);
    c.circle(ff.0, ff.1 - 2.0 * u, 5.5 * u, outline);
    limb(c, sk.neck, sk.f_elbow, sk.f_hand, body);
    let fh = tp(sk.f_hand);
    c.circle(fh.0, fh.1, 8.0 * u, outline);
    c.circle(fh.0, fh.1, 6.3 * u, tint(style.glove));

    match f.pose {
        Pose::Block => {
            // Yarı saydam kalkan
            let sx = x + 28.0 * u * facing;
            let sy = floor - 66.0 * u;
            c.oval(sx, sy, 9.0 * u, 34.0 * u, hexa(0x5CE1FF, 0.28));
            let mut pb = PathBuilder::new();
            pb.move_to(sx - 3.0 * u * facing, sy - 34.0 * u);
            pb.quad_to(sx + 12.0 * u * facing, sy, sx - 3.0 * u * facing, sy + 34.0 * u);
            if let Some(p) = pb.finish() {
                c.stroke_path(&p, 3.0 * u, hexa(0xBFF4FF, 0.9));
            }
        }
        Pose::Stunned | Pose::Ko => {
            for i in 0..3 {
                let a = time * 4.0 + i as f32 * 2.094;
                let sx = hd.0 + a.cos() * 16.0 * u;
                let sy = hd.1 - 14.0 * u + a.sin() * 4.5 * u;
                c.star(sx, sy, 4.5 * u, 2.0 * u, 5, a, hex(0xFFE45C));
            }
        }
        Pose::WindUp(_) => {
            // Güç toplama parıltısı
            let r = (6.0 + (time * 20.0).sin() * 1.5) * u;
            let p = if matches!(f.pose, Pose::WindUp(AttackKind::HeavyKick)) { ff } else { fh };
            c.ring(p.0, p.1, r + 4.0 * u, 2.0 * u, hexa(style.accent, 0.8));
        }
        Pose::Attack(_) => {
            let e = attack_extension(f.pose_t);
            if e > 0.6 {
                let p = if matches!(f.pose, Pose::Attack(AttackKind::HeavyKick)) { ff } else { fh };
                for i in 1..4 {
                    let d = i as f32 * 9.0 * u * facing;
                    c.circle(p.0 - d, p.1, (7.0 - i as f32 * 1.5) * u, hexa(0xFFFFFF, 0.35 / i as f32));
                }
            }
        }
        _ => {}
    }
}

/// PNG görselli dövüşçü ve pozun üstündeki efektler.
#[allow(clippy::too_many_arguments)]
fn draw_fighter_sprite(c: &mut Canvas, f: &Fighter, p: usize, x: f32, floor: f32, height: f32, facing: f32, time: f32, phase: f32) -> bool {
    let u = height / 100.0;
    let lift = match f.pose {
        Pose::Idle => (time * 4.0 + phase).sin().abs() * 0.8 * u,
        Pose::Victory => (time * 5.0).sin().abs() * 9.0 * u,
        _ => 0.0,
    };
    c.oval(x, floor + 2.0 * u, 26.0 * u, 5.0 * u, hexa(0x000000, 0.35));
    // Hazır görseller genelde ince yapılı: geometrik dövüşçüden biraz uzun çizilir.
    let Some((_, top, _, _)) = c.sprite_pose(p, f.pose, height * 1.1, facing < 0.0, x, floor - lift, f.flash * 0.8) else {
        return false;
    };
    let style = &STYLES[p];
    match f.pose {
        Pose::Block => {
            let sx = x + 30.0 * u * facing;
            let sy = floor - 64.0 * u;
            c.oval(sx, sy, 9.0 * u, 36.0 * u, hexa(0x5CE1FF, 0.28));
            let mut pb = PathBuilder::new();
            pb.move_to(sx - 3.0 * u * facing, sy - 36.0 * u);
            pb.quad_to(sx + 12.0 * u * facing, sy, sx - 3.0 * u * facing, sy + 36.0 * u);
            if let Some(path) = pb.finish() {
                c.stroke_path(&path, 3.0 * u, hexa(0xBFF4FF, 0.9));
            }
        }
        Pose::Stunned | Pose::Ko => {
            let hx = x;
            let hy = top + 4.0 * u;
            for i in 0..3 {
                let a = time * 4.0 + i as f32 * 2.094;
                c.star(hx + a.cos() * 16.0 * u, hy + a.sin() * 4.5 * u, 4.5 * u, 2.0 * u, 5, a, hex(0xFFE45C));
            }
        }
        Pose::WindUp(_) => {
            let r = (8.0 + (time * 20.0).sin() * 1.5) * u;
            c.ring(x + 22.0 * u * facing, floor - 70.0 * u, r, 2.0 * u, hexa(style.accent, 0.8));
        }
        _ => {}
    }
    true
}

/// Saldırı sırasında dövüşçünün rakibe doğru ne kadar ilerlediği (0..1) ve
/// darbe alanın geri savrulması (piksel, ağırlık birimiyle).
pub fn fighter_offset(f: &Fighter) -> (f32, f32) {
    match f.pose {
        Pose::Attack(_) => (attack_extension(f.pose_t), 0.0),
        Pose::Hit => (0.0, 16.0 * (1.0 - f.pose_t / 0.45).max(0.0)),
        _ => (0.0, 0.0),
    }
}

/// Parlak enerji topu.
pub fn draw_energy(c: &mut Canvas, x: f32, y: f32, r: f32, color: u32, time: f32) {
    let w = 1.0 + (time * 30.0).sin() * 0.08;
    c.circle(x, y, r * 1.9 * w, hexa(color, 0.18));
    c.circle(x, y, r * 1.4 * w, hexa(color, 0.35));
    c.circle(x, y, r * 1.05, hexa(color, 0.85));
    c.circle(x, y, r * 0.62, hexa(0xFFFFFF, 0.95));
    for i in 0..6 {
        let a = time * 9.0 + i as f32 * 1.047;
        c.line(x + a.cos() * r * 0.9, y + a.sin() * r * 0.9, x + a.cos() * r * 1.6, y + a.sin() * r * 1.6, r * 0.12, hexa(0xFFFFFF, 0.7));
    }
}
