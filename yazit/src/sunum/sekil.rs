//! Hazır şekillerin yolları (PPTX `prst` adları) ve yol dönüşümleri.

use std::f64::consts::PI;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Komut {
    M(f64, f64),
    L(f64, f64),
    C(f64, f64, f64, f64, f64, f64),
    Z,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Yol(pub Vec<Komut>);

/// Ekle sekmesinin şekil galerisi: (prst, Türkçe ad).
// dil: tablo
pub const GALERI: [(&str, &str); 18] = [
    ("rect", "Dikdörtgen"),
    ("roundRect", "Yuvarlak köşeli dikdörtgen"),
    ("ellipse", "Elips"),
    ("triangle", "Üçgen"),
    ("rtTriangle", "Dik üçgen"),
    ("diamond", "Eşkenar dörtgen"),
    ("pentagon", "Beşgen"),
    ("hexagon", "Altıgen"),
    ("star5", "Yıldız"),
    ("rightArrow", "Sağ ok"),
    ("leftArrow", "Sol ok"),
    ("upArrow", "Yukarı ok"),
    ("downArrow", "Aşağı ok"),
    ("chevron", "Köşeli ok"),
    ("wedgeRoundRectCallout", "Konuşma balonu"),
    ("heart", "Kalp"),
    ("plus", "Artı"),
    ("parallelogram", "Paralelkenar"),
];

impl Yol {
    fn m(&mut self, x: f64, y: f64) {
        self.0.push(Komut::M(x, y));
    }
    fn l(&mut self, x: f64, y: f64) {
        self.0.push(Komut::L(x, y));
    }
    fn z(&mut self) {
        self.0.push(Komut::Z);
    }

    fn cokgen(&mut self, n: &[(f64, f64)]) {
        for (i, &(x, y)) in n.iter().enumerate() {
            if i == 0 {
                self.m(x, y)
            } else {
                self.l(x, y)
            }
        }
        self.z();
    }

    /// (cx, cy) merkezli rx×ry elips (dört kübik eğri).
    fn elips(&mut self, cx: f64, cy: f64, rx: f64, ry: f64) {
        let k = 0.552_284_75;
        self.m(cx + rx, cy);
        self.0.push(Komut::C(cx + rx, cy + ry * k, cx + rx * k, cy + ry, cx, cy + ry));
        self.0.push(Komut::C(cx - rx * k, cy + ry, cx - rx, cy + ry * k, cx - rx, cy));
        self.0.push(Komut::C(cx - rx, cy - ry * k, cx - rx * k, cy - ry, cx, cy - ry));
        self.0.push(Komut::C(cx + rx * k, cy - ry, cx + rx, cy - ry * k, cx + rx, cy));
        self.z();
    }

    /// Köşeleri r yarıçaplı dikdörtgen.
    fn yuvarlak(&mut self, x: f64, y: f64, w: f64, h: f64, r: f64) {
        let r = r.min(w / 2.0).min(h / 2.0);
        let k = 0.552_284_75 * r;
        self.m(x + r, y);
        self.l(x + w - r, y);
        self.0.push(Komut::C(x + w - r + k, y, x + w, y + r - k, x + w, y + r));
        self.l(x + w, y + h - r);
        self.0.push(Komut::C(x + w, y + h - r + k, x + w - r + k, y + h, x + w - r, y + h));
        self.l(x + r, y + h);
        self.0.push(Komut::C(x + r - k, y + h, x, y + h - r + k, x, y + h - r));
        self.l(x, y + r);
        self.0.push(Komut::C(x, y + r - k, x + r - k, y, x + r, y));
        self.z();
    }

    /// Her noktaya `f` uygular.
    pub fn donustur(&self, f: impl Fn(f64, f64) -> (f64, f64)) -> Yol {
        Yol(self
            .0
            .iter()
            .map(|k| match *k {
                Komut::M(x, y) => {
                    let (a, b) = f(x, y);
                    Komut::M(a, b)
                }
                Komut::L(x, y) => {
                    let (a, b) = f(x, y);
                    Komut::L(a, b)
                }
                Komut::C(x1, y1, x2, y2, x, y) => {
                    let (a1, b1) = f(x1, y1);
                    let (a2, b2) = f(x2, y2);
                    let (a, b) = f(x, y);
                    Komut::C(a1, b1, a2, b2, a, b)
                }
                Komut::Z => Komut::Z,
            })
            .collect())
    }

    pub fn svg(&self) -> String {
        fn n(s: &mut String, v: f64) {
            let mut t = format!("{v:.4}");
            while t.contains('.') && (t.ends_with('0') || t.ends_with('.')) {
                t.pop();
            }
            if t == "-0" {
                t = "0".into();
            }
            if !s.is_empty() && !s.ends_with(|c: char| c.is_ascii_alphabetic()) {
                s.push(' ');
            }
            s.push_str(&t);
        }
        let mut s = String::new();
        for k in &self.0 {
            match *k {
                Komut::M(x, y) => {
                    s.push('M');
                    n(&mut s, x);
                    n(&mut s, y);
                }
                Komut::L(x, y) => {
                    s.push('L');
                    n(&mut s, x);
                    n(&mut s, y);
                }
                Komut::C(a, b, c, d, x, y) => {
                    s.push('C');
                    for v in [a, b, c, d, x, y] {
                        n(&mut s, v);
                    }
                }
                Komut::Z => s.push('Z'),
            }
        }
        s
    }

    /// Birim karedeki (0..1) SVG yolunu okur (M, L, C, Z; büyük harf, mutlak).
    pub fn coz(s: &str) -> Yol {
        let mut v = Vec::new();
        let mut sayilar: Vec<f64> = Vec::new();
        let mut harf = ' ';
        let bitir = |harf: char, n: &mut Vec<f64>, v: &mut Vec<Komut>| {
            match harf {
                'M' => n.as_chunks::<2>().0.iter().enumerate().for_each(|(i, c)| v.push(if i == 0 { Komut::M(c[0], c[1]) } else { Komut::L(c[0], c[1]) })),
                'L' => n.as_chunks::<2>().0.iter().for_each(|c| v.push(Komut::L(c[0], c[1]))),
                'C' => n.as_chunks::<6>().0.iter().for_each(|c| v.push(Komut::C(c[0], c[1], c[2], c[3], c[4], c[5]))),
                'Z' => v.push(Komut::Z),
                _ => {}
            }
            n.clear();
        };
        let mut sayi = String::new();
        for ch in s.chars().chain(std::iter::once(' ')) {
            if ch.is_ascii_digit() || ch == '.' || (ch == '-' && sayi.is_empty()) || (ch == 'e' && !sayi.is_empty()) {
                sayi.push(ch);
                continue;
            }
            if !sayi.is_empty() {
                if let Ok(n) = sayi.parse() {
                    sayilar.push(n);
                }
                sayi.clear();
            }
            if ch == '-' {
                sayi.push(ch);
            } else if ch.is_ascii_alphabetic() {
                bitir(harf, &mut sayilar, &mut v);
                harf = ch.to_ascii_uppercase();
            }
        }
        bitir(harf, &mut sayilar, &mut v);
        Yol(v)
    }

    /// Yolun kutusu (min x, min y, max x, max y); boşsa None.
    pub fn kutu(&self) -> Option<(f64, f64, f64, f64)> {
        let mut k: Option<(f64, f64, f64, f64)> = None;
        let mut ekle = |x: f64, y: f64| {
            k = Some(match k {
                None => (x, y, x, y),
                Some((a, b, c, d)) => (a.min(x), b.min(y), c.max(x), d.max(y)),
            })
        };
        for c in &self.0 {
            match *c {
                Komut::M(x, y) | Komut::L(x, y) => ekle(x, y),
                Komut::C(a, b, c, d, x, y) => {
                    ekle(a, b);
                    ekle(c, d);
                    ekle(x, y);
                }
                Komut::Z => {}
            }
        }
        k
    }
}

/// `prst` şeklinin w×h kutudaki yolu (tanınmayan: dikdörtgen).
pub fn yol(prst: &str, w: f64, h: f64) -> Yol {
    let mut y = Yol::default();
    let k = w.min(h);
    match prst {
        "roundRect" | "flowChartAlternateProcess" => y.yuvarlak(0.0, 0.0, w, h, k * 0.166_67),
        "ellipse" => y.elips(w / 2.0, h / 2.0, w / 2.0, h / 2.0),
        "triangle" => y.cokgen(&[(w / 2.0, 0.0), (w, h), (0.0, h)]),
        "rtTriangle" => y.cokgen(&[(0.0, 0.0), (w, h), (0.0, h)]),
        "diamond" => y.cokgen(&[(w / 2.0, 0.0), (w, h / 2.0), (w / 2.0, h), (0.0, h / 2.0)]),
        "parallelogram" => {
            let a = k * 0.25;
            y.cokgen(&[(a, 0.0), (w, 0.0), (w - a, h), (0.0, h)])
        }
        "trapezoid" => {
            let a = k * 0.25;
            y.cokgen(&[(0.0, h), (a, 0.0), (w - a, 0.0), (w, h)])
        }
        "pentagon" => {
            let n: Vec<(f64, f64)> = (0..5)
                .map(|i| {
                    let a = -PI / 2.0 + i as f64 * 2.0 * PI / 5.0;
                    (w / 2.0 + w / 2.0 * a.cos(), h / 2.0 * 1.05 + h / 2.0 * 1.05 * a.sin())
                })
                .map(|(x, yy)| (x, yy.min(h)))
                .collect();
            y.cokgen(&n)
        }
        "hexagon" => {
            let a = k * 0.25;
            y.cokgen(&[(a, 0.0), (w - a, 0.0), (w, h / 2.0), (w - a, h), (a, h), (0.0, h / 2.0)])
        }
        "octagon" => {
            let a = k * 0.293;
            y.cokgen(&[(a, 0.0), (w - a, 0.0), (w, a), (w, h - a), (w - a, h), (a, h), (0.0, h - a), (0.0, a)])
        }
        "star5" => {
            let n: Vec<(f64, f64)> = (0..10)
                .map(|i| {
                    let a = -PI / 2.0 + i as f64 * PI / 5.0;
                    let r = if i % 2 == 0 { 1.0 } else { 0.382 };
                    (w / 2.0 + w / 2.0 * r * a.cos(), h * 0.525 + h * 0.525 * r * a.sin())
                })
                .collect();
            y.cokgen(&n)
        }
        "rightArrow" => {
            let (b, u) = (h * 0.25, w - k * 0.5);
            y.cokgen(&[(0.0, b), (u, b), (u, 0.0), (w, h / 2.0), (u, h), (u, h - b), (0.0, h - b)])
        }
        "leftArrow" => {
            let (b, u) = (h * 0.25, k * 0.5);
            y.cokgen(&[(w, b), (u, b), (u, 0.0), (0.0, h / 2.0), (u, h), (u, h - b), (w, h - b)])
        }
        "upArrow" => {
            let (b, u) = (w * 0.25, k * 0.5);
            y.cokgen(&[(b, h), (b, u), (0.0, u), (w / 2.0, 0.0), (w, u), (w - b, u), (w - b, h)])
        }
        "downArrow" => {
            let (b, u) = (w * 0.25, h - k * 0.5);
            y.cokgen(&[(b, 0.0), (b, u), (0.0, u), (w / 2.0, h), (w, u), (w - b, u), (w - b, 0.0)])
        }
        "chevron" => {
            let a = k * 0.5;
            y.cokgen(&[(0.0, 0.0), (w - a, 0.0), (w, h / 2.0), (w - a, h), (0.0, h), (a, h / 2.0)])
        }
        "plus" => {
            let a = k * 0.25;
            y.cokgen(&[(a, 0.0), (w - a, 0.0), (w - a, a), (w, a), (w, h - a), (w - a, h - a), (w - a, h), (a, h), (a, h - a), (0.0, h - a), (0.0, a), (a, a)])
        }
        "heart" => {
            y.m(w / 2.0, h * 0.25);
            y.0.push(Komut::C(w * 0.5, h * 0.05, w * 0.95, h * -0.05, w, h * 0.3));
            y.0.push(Komut::C(w * 1.02, h * 0.55, w * 0.7, h * 0.75, w / 2.0, h));
            y.0.push(Komut::C(w * 0.3, h * 0.75, w * -0.02, h * 0.55, 0.0, h * 0.3));
            y.0.push(Komut::C(w * 0.05, h * -0.05, w * 0.5, h * 0.05, w / 2.0, h * 0.25));
            y.z();
        }
        "wedgeRoundRectCallout" | "wedgeRectCallout" => {
            // Gövde üst %80; kuyruk sol altta.
            let gh = h * 0.8;
            let r = k * 0.12;
            let kk = 0.552_284_75 * r;
            y.m(r, 0.0);
            y.l(w - r, 0.0);
            y.0.push(Komut::C(w - r + kk, 0.0, w, r - kk, w, r));
            y.l(w, gh - r);
            y.0.push(Komut::C(w, gh - r + kk, w - r + kk, gh, w - r, gh));
            y.l(w * 0.42, gh);
            y.l(w * 0.2, h);
            y.l(w * 0.25, gh);
            y.l(r, gh);
            y.0.push(Komut::C(r - kk, gh, 0.0, gh - r + kk, 0.0, gh - r));
            y.l(0.0, r);
            y.0.push(Komut::C(0.0, r - kk, r - kk, 0.0, r, 0.0));
            y.z();
        }
        _ => y.cokgen(&[(0.0, 0.0), (w, 0.0), (w, h), (0.0, h)]),
    }
    y
}

/// Yerel (0..w, 0..h) noktayı çevirip `don` derece döndürerek (x, y) kutusuna taşır.
pub fn yerlestir(x: f64, y: f64, w: f64, h: f64, don: f64, yatay: bool, dikey: bool) -> impl Fn(f64, f64) -> (f64, f64) {
    let (s, c) = (don.to_radians().sin(), don.to_radians().cos());
    let (cx, cy) = (w / 2.0, h / 2.0);
    move |px, py| {
        let px = if yatay { w - px } else { px };
        let py = if dikey { h - py } else { py };
        let (dx, dy) = (px - cx, py - cy);
        (x + cx + dx * c - dy * s, y + cy + dx * s + dy * c)
    }
}

#[cfg(test)]
mod testler {
    use super::*;

    #[test]
    fn yol_okuma_yazma() {
        let y = Yol::coz("M0 0L1 0 L1,1 C0.5 1 0.5 1 0 1Z");
        assert_eq!(y.0.len(), 5);
        assert_eq!(y.0[3], Komut::C(0.5, 1.0, 0.5, 1.0, 0.0, 1.0));
        assert_eq!(Yol::coz(&y.svg()), y);
        let k = yol("star5", 100.0, 100.0).kutu().unwrap();
        assert!(k.0 >= -0.1 && k.2 <= 100.1 && k.3 <= 105.1, "{k:?}");
    }

    #[test]
    fn dondurme() {
        // 90° dönünce sol üst köşe sağ üste gider (merkez etrafında).
        let f = yerlestir(0.0, 0.0, 10.0, 10.0, 90.0, false, false);
        let (x, y) = f(0.0, 0.0);
        assert!((x - 10.0).abs() < 1e-9 && y.abs() < 1e-9, "{x} {y}");
    }
}
