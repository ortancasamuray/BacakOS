//! Kartezyen düzlem: ekran pikseli ↔ tam sayı `(i32, i32)` dönüşümü ve
//! hedef (görev) üreteci.
//!
//! Dönüşüm iki adımdır:
//!
//! 1. [`window_to_virtual`]: pencerenin gerçek pikseli (1920×1080, 4K, ya da
//!    herhangi bir boyut) → 1920×1080'lik sanal düzlem. Görüntü en-boy oranı
//!    korunarak sığdırıldığından kenarlardaki siyah boşluklar hesaba katılır.
//! 2. [`Plane::snap`]: sanal nokta → en yakın tam sayı kesişimi. Düzlemin
//!    yarım birim dışına kadar dokunuş kabul edilir (kenardaki noktalara
//!    parmakla rahat ulaşılsın diye), daha uzağı `None`.
//!
//! Böylece tahta çözünürlüğü ne olursa olsun aynı dokunuş aynı kesişime düşer.

use std::fmt;

use crate::canvas::{v2, V2};

pub type P = (i32, i32);

/// Pencere pikselini 1920×1080 sanal düzleme çevirir (`present`'in tersi).
pub fn window_to_virtual(px: f64, py: f64, win_w: u32, win_h: u32) -> V2 {
    const VW: f32 = 1920.0;
    const VH: f32 = 1080.0;
    let (w, h) = (win_w.max(1) as f32, win_h.max(1) as f32);
    let k = (w / VW).min(h / VH);
    let (ox, oy) = ((w - VW * k) / 2.0, (h - VH * k) / 2.0);
    v2((px as f32 - ox) / k, (py as f32 - oy) / k)
}

/// Ekrandaki bir koordinat düzlemi: `min..=max` aralığı (iki eksende aynı),
/// `center` mantıksal ortanın ekrandaki yeri, `unit` bir birimin piksel boyu.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Plane {
    pub center: V2,
    pub unit: f32,
    pub min: i32,
    pub max: i32,
}

impl Plane {
    /// Düzlemi `(x, y, w, h)` alanına kare ızgara olarak sığdırır; kenarlarda
    /// eksen yazıları için yarım birim pay kalır.
    pub fn fit(x: f32, y: f32, w: f32, h: f32, min: i32, max: i32) -> Self {
        let span = (max - min) as f32 + 1.0;
        Self { center: v2(x + w / 2.0, y + h / 2.0), unit: w.min(h) / span, min, max }
    }

    fn mid(&self) -> f32 {
        (self.min + self.max) as f32 / 2.0
    }

    /// Mantıksal nokta → ekran (y yukarı doğru artar).
    pub fn to_screen(&self, (x, y): P) -> V2 {
        self.to_screen_f(x as f32, y as f32)
    }

    pub fn to_screen_f(&self, x: f32, y: f32) -> V2 {
        v2(self.center.x + (x - self.mid()) * self.unit, self.center.y - (y - self.mid()) * self.unit)
    }

    /// Ekran → mantıksal (kesirli).
    pub fn to_logical(&self, pos: V2) -> (f32, f32) {
        ((pos.x - self.center.x) / self.unit + self.mid(), -(pos.y - self.center.y) / self.unit + self.mid())
    }

    /// Dokunulan noktayı en yakın tam sayı kesişimine yuvarlar. Düzlemin
    /// yarım birimden fazla dışındaysa `None`.
    pub fn snap(&self, pos: V2) -> Option<P> {
        let (fx, fy) = self.to_logical(pos);
        let (lo, hi) = (self.min as f32 - 0.5, self.max as f32 + 0.5);
        if fx < lo || fx > hi || fy < lo || fy > hi {
            return None;
        }
        let r = |v: f32| (v.round() as i32).clamp(self.min, self.max);
        Some((r(fx), r(fy)))
    }
}

/// Koordinatı Türkçe yazımla gösterir: `(-3, 4)`.
pub fn fmt_p((x, y): P) -> String {
    format!("({x}, {y})")
}

// ───────────────────────── görevler ─────────────────────────

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Difficulty {
    Kolay,
    Orta,
    Usta,
}

impl Difficulty {
    pub const ALL: [Difficulty; 3] = [Difficulty::Kolay, Difficulty::Orta, Difficulty::Usta];

    pub fn label(self) -> &'static str {
        match self {
            Difficulty::Kolay => "KOLAY",
            Difficulty::Orta => "ORTA",
            Difficulty::Usta => "USTA",
        }
    }

    pub fn subtitle(self) -> &'static str {
        match self {
            Difficulty::Kolay => "1. bölge",
            Difficulty::Orta => "4 bölge, negatifler",
            Difficulty::Usta => "Simetri ve öteleme",
        }
    }

    pub fn description(self) -> [&'static str; 2] {
        match self {
            Difficulty::Kolay => ["Koordinatlar 0 … 6", "HEDEF: (4, 2)"],
            Difficulty::Orta => ["Koordinatlar −5 … 5", "HEDEF: (−3, 4)"],
            Difficulty::Usta => ["X/Y eksenine göre simetri", "öteleme: 3 sola, 4 yukarı"],
        }
    }

    /// Düzlemin aralığı.
    pub fn range(self) -> (i32, i32) {
        match self {
            Difficulty::Kolay => (0, 6),
            _ => (-5, 5),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Task {
    /// Doğrudan nokta.
    Point(P),
    /// X eksenine göre simetri: `(a, b) → (a, −b)`.
    ReflectX(P),
    /// Y eksenine göre simetri: `(a, b) → (−a, b)`.
    ReflectY(P),
    /// Orijine göre simetri: `(a, b) → (−a, −b)`.
    ReflectO(P),
    /// Öteleme: `(a, b) → (a + dx, b + dy)`.
    Translate(P, i32, i32),
}

impl Task {
    /// Vurulması gereken nokta.
    pub fn answer(&self) -> P {
        match *self {
            Task::Point(p) => p,
            Task::ReflectX((a, b)) => (a, -b),
            Task::ReflectY((a, b)) => (-a, b),
            Task::ReflectO((a, b)) => (-a, -b),
            Task::Translate((a, b), dx, dy) => (a + dx, b + dy),
        }
    }

    /// Dönüşümün kaynağı (düzlemde soluk işaretle gösterilir).
    pub fn source(&self) -> Option<P> {
        match *self {
            Task::Point(_) => None,
            Task::ReflectX(p) | Task::ReflectY(p) | Task::ReflectO(p) | Task::Translate(p, _, _) => Some(p),
        }
    }

    /// Hedef kartının satırları.
    pub fn lines(&self) -> (String, Option<String>) {
        match *self {
            Task::Point(p) => (format!("HEDEF: {}", fmt_p(p)), None),
            Task::ReflectX(p) => (format!("{} noktasının", fmt_p(p)), Some("X eksenine göre simetriğini vur".into())),
            Task::ReflectY(p) => (format!("{} noktasının", fmt_p(p)), Some("Y eksenine göre simetriğini vur".into())),
            Task::ReflectO(p) => (format!("{} noktasının", fmt_p(p)), Some("orijine göre simetriğini vur".into())),
            Task::Translate(p, dx, dy) => (format!("{} noktasını", fmt_p(p)), Some(format!("{} ötele", shift_words(dx, dy)))),
        }
    }

    /// Kısa yazım (süre sonu "tekrar çalış" listesi için).
    pub fn short(&self) -> String {
        match *self {
            Task::Point(p) => fmt_p(p),
            Task::ReflectX(p) => format!("{} X-simetrisi", fmt_p(p)),
            Task::ReflectY(p) => format!("{} Y-simetrisi", fmt_p(p)),
            Task::ReflectO(p) => format!("{} orijin simetrisi", fmt_p(p)),
            Task::Translate(p, dx, dy) => format!("{} öteleme ({dx:+}, {dy:+})", fmt_p(p)),
        }
    }
}

/// "3 birim sola, 4 birim yukarı".
pub fn shift_words(dx: i32, dy: i32) -> String {
    let mut parts = Vec::new();
    if dx != 0 {
        parts.push(format!("{} birim {}", dx.abs(), if dx > 0 { "sağa" } else { "sola" }));
    }
    if dy != 0 {
        parts.push(format!("{} birim {}", dy.abs(), if dy > 0 { "yukarı" } else { "aşağı" }));
    }
    parts.join(", ")
}

/// Iskalamada öğretici ipucu: hangi bileşen yanlış?
pub fn miss_hint(shot: P, want: P) -> &'static str {
    let (sx, sy) = shot;
    let (wx, wy) = want;
    if (sx, sy) == (wy, wx) {
        "x ile y yer değiştirmiş! Önce x (yatay), sonra y (dikey)."
    } else if sx == wx {
        "x doğru, y yanlış."
    } else if sy == wy {
        "y doğru, x yanlış."
    } else if (sx, sy) == (-wx, -wy) || (sx == -wx && sy != wy) || (sy == -wy && sx != wx) {
        "İşaretlere dikkat: eksi sol ve aşağı!"
    } else {
        "x ve y ikisi de yanlış."
    }
}

fn rand_in(rng: &mut fastrand::Rng, lo: i32, hi: i32) -> i32 {
    rng.i32(lo..=hi)
}

fn kolay(rng: &mut fastrand::Rng) -> Task {
    // (0, 0) çok kolay: çoğunlukla iki bileşeni de sıfırdan farklı nokta
    let lo = if rng.f32() < 0.15 { 0 } else { 1 };
    Task::Point((rand_in(rng, lo, 6), rand_in(rng, 1, 6)))
}

fn orta(rng: &mut fastrand::Rng) -> Task {
    // dört bölgeyi eşit sıklıkta dolaş; ara sıra eksen üstünde nokta
    let nz = |rng: &mut fastrand::Rng| rand_in(rng, 1, 5) * if rng.bool() { 1 } else { -1 };
    let (mut x, mut y) = (nz(rng), nz(rng));
    if rng.f32() < 0.15 {
        if rng.bool() {
            x = 0
        } else {
            y = 0
        }
    }
    Task::Point((x, y))
}

fn usta(rng: &mut fastrand::Rng) -> Task {
    let nz = |rng: &mut fastrand::Rng| rand_in(rng, 1, 5) * if rng.bool() { 1 } else { -1 };
    loop {
        let p = (nz(rng), nz(rng));
        let t = match rng.u32(0..8) {
            0 | 1 => Task::ReflectX(p),
            2 | 3 => Task::ReflectY(p),
            4 => Task::ReflectO(p),
            _ => {
                let (dx, dy) = (rand_in(rng, -4, 4), rand_in(rng, -4, 4));
                if dx == 0 && dy == 0 {
                    continue;
                }
                Task::Translate(p, dx, dy)
            }
        };
        let a = t.answer();
        if (-5..=5).contains(&a.0) && (-5..=5).contains(&a.1) && a != p {
            return t;
        }
    }
}

/// Yeni hedef; aynı nokta art arda gelmez.
pub fn next_task(diff: Difficulty, prev: Option<&Task>, rng: &mut fastrand::Rng) -> Task {
    loop {
        let t = match diff {
            Difficulty::Kolay => kolay(rng),
            Difficulty::Orta => orta(rng),
            Difficulty::Usta => usta(rng),
        };
        if prev.is_none_or(|p| p.answer() != t.answer()) {
            return t;
        }
    }
}

impl fmt::Display for Task {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (a, b) = self.lines();
        match b {
            Some(b) => write!(f, "{a} {b}"),
            None => write!(f, "{a}"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plane() -> Plane {
        Plane::fit(30.0, 210.0, 900.0, 860.0, -5, 5)
    }

    #[test]
    fn ekran_koordinat_gidis_donus() {
        let pl = plane();
        for x in -5..=5 {
            for y in -5..=5 {
                let s = pl.to_screen((x, y));
                assert_eq!(pl.snap(s), Some((x, y)));
                // birim boyunun %40'ı kadar kayan dokunuş da aynı kesişime düşer
                let d = pl.unit * 0.4;
                assert_eq!(pl.snap(s + v2(d, -d)), Some((x, y)));
            }
        }
        // orijin alanın ortasında, y yukarı artar
        assert_eq!(pl.to_screen((0, 0)), pl.center);
        assert!(pl.to_screen((0, 3)).y < pl.center.y);
        assert!(pl.to_screen((-2, 0)).x < pl.center.x);
    }

    #[test]
    fn duzlem_disi_kabul_edilmez() {
        let pl = plane();
        assert_eq!(pl.snap(pl.to_screen_f(5.4, 0.0)), Some((5, 0)));
        assert_eq!(pl.snap(pl.to_screen_f(5.7, 0.0)), None);
        assert_eq!(pl.snap(pl.to_screen_f(0.0, -5.7)), None);
    }

    #[test]
    fn kolay_duzlem_pozitif() {
        let pl = Plane::fit(30.0, 210.0, 900.0, 860.0, 0, 6);
        assert_eq!(pl.snap(pl.to_screen((0, 0))), Some((0, 0)));
        assert_eq!(pl.snap(pl.to_screen((6, 6))), Some((6, 6)));
        assert_eq!(pl.snap(pl.to_screen_f(-0.7, 2.0)), None);
    }

    #[test]
    fn cozunurlukten_bagimsiz() {
        let pl = plane();
        let target = pl.to_screen((-3, 4));
        // aynı fiziksel orandaki dokunuş 1080p, 4K ve 1280×1024'te aynı kesişim
        for (w, h) in [(1920u32, 1080u32), (3840, 2160), (1280, 1024), (2560, 1440)] {
            let k = (w as f32 / 1920.0).min(h as f32 / 1080.0);
            let (ox, oy) = ((w as f32 - 1920.0 * k) / 2.0, (h as f32 - 1080.0 * k) / 2.0);
            let (px, py) = ((target.x * k + ox) as f64, (target.y * k + oy) as f64);
            let v = window_to_virtual(px, py, w, h);
            assert_eq!(pl.snap(v), Some((-3, 4)), "{w}×{h}");
        }
    }

    #[test]
    fn donusumler() {
        assert_eq!(Task::ReflectX((-2, 4)).answer(), (-2, -4));
        assert_eq!(Task::ReflectY((-2, 4)).answer(), (2, 4));
        assert_eq!(Task::ReflectO((-2, 4)).answer(), (2, -4));
        assert_eq!(Task::Translate((1, -2), -3, 4).answer(), (-2, 2));
        assert_eq!(shift_words(-3, 4), "3 birim sola, 4 birim yukarı");
        assert_eq!(shift_words(2, 0), "2 birim sağa");
        assert_eq!(Task::Translate((1, -2), -3, 4).lines().1.unwrap(), "3 birim sola, 4 birim yukarı ötele");
        assert_eq!(Task::Point((-3, 4)).lines().0, "HEDEF: (-3, 4)");
    }

    #[test]
    fn uretec_araliklari() {
        let mut rng = fastrand::Rng::with_seed(9);
        for d in Difficulty::ALL {
            let (lo, hi) = d.range();
            let mut prev: Option<Task> = None;
            for _ in 0..500 {
                let t = next_task(d, prev.as_ref(), &mut rng);
                let a = t.answer();
                assert!((lo..=hi).contains(&a.0) && (lo..=hi).contains(&a.1), "{d:?} {t:?}");
                if let Some(s) = t.source() {
                    assert!((lo..=hi).contains(&s.0) && (lo..=hi).contains(&s.1));
                    assert_ne!(s, a);
                }
                if let Some(p) = prev {
                    assert_ne!(p.answer(), a);
                }
                assert_eq!(d == Difficulty::Usta, t.source().is_some());
                prev = Some(t);
            }
        }
    }

    #[test]
    fn ipuclari() {
        assert!(miss_hint((4, -3), (-3, 4)).contains("yer değiştirmiş"));
        assert_eq!(miss_hint((2, 1), (2, 5)), "x doğru, y yanlış.");
        assert_eq!(miss_hint((3, 5), (2, 5)), "y doğru, x yanlış.");
        assert!(miss_hint((3, -2), (-3, 2)).contains("İşaret"));
    }
}
