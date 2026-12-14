//! Denklem durumu, hamle doğrulayıcı ve denklem üreteci.
//!
//! Terazinin her kefesi bir [`Side`]: `x` kutu sayısı ve sabit. Pozitif sabit
//! `1` birimlik taşlar, negatif sabit balonlardır (her balon −1 birim çeker,
//! `3x − 2` = üç `x` kutusu + iki balon). Denklem iki kefe ve gizli çözümdür.
//!
//! Hamleler ([`Op`]) her zaman **iki kefeye birden** uygulanır, böylece
//! eşitlik korunur. Fiziksel olarak yapılamayan hamle reddedilir ([`Invalid`]):
//! olmayan taşı ya da `x` kutusunu çıkarmak, eşit paylaştırılamayanı bölmek.

use std::collections::{HashSet, VecDeque};
use std::fmt;

/// Bir kefede en çok bu kadar taş/balon olabilir (ekrana sığsın).
pub const MAX_C: i32 = 24;
/// Bir kefede en çok bu kadar `x` kutusu.
pub const MAX_X: i32 = 6;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub struct Side {
    /// `x` kutusu sayısı (katsayı)
    pub x: i32,
    /// sabit: pozitif → taş, negatif → balon
    pub c: i32,
}

impl Side {
    pub const fn new(x: i32, c: i32) -> Self {
        Self { x, c }
    }

    /// Kefenin gerçek ağırlığı (`x` değeri bilinirse).
    pub fn weight(&self, xv: i32) -> i32 {
        self.x * xv + self.c
    }

    pub fn stones(&self) -> i32 {
        self.c.max(0)
    }

    pub fn balloons(&self) -> i32 {
        (-self.c).max(0)
    }
}

/// `2x + 3`, `x`, `3x − 2`, `11`, `0` biçiminde yazar.
impl fmt::Display for Side {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        let xs = match self.x {
            0 => String::new(),
            1 => "x".to_string(),
            n => format!("{n}x"),
        };
        match (xs.is_empty(), self.c) {
            (true, c) => write!(f, "{c}"),
            (false, 0) => write!(f, "{xs}"),
            (false, c) if c > 0 => write!(f, "{xs} + {c}"),
            (false, c) => write!(f, "{xs} − {}", -c),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Equation {
    pub left: Side,
    pub right: Side,
}

impl fmt::Display for Equation {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "{} = {}", self.left, self.right)
    }
}

/// İki kefeye birden uygulanan işlem.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Op {
    /// İki kefeden de `n` taş çıkar.
    Sub(i32),
    /// İki kefeye de `n` taş ekle (balonları dengelemek için).
    Add(i32),
    /// İki kefeden de birer `x` kutusu çıkar.
    SubX,
    /// İki kefeyi de `n` eşit parçaya böl, birini bırak.
    Div(i32),
}

impl Op {
    /// İşlem panelindeki düğmeler (sıra: üst satır, alt satır).
    pub const PANEL: [Op; 9] = [Op::Sub(1), Op::Sub(2), Op::Sub(3), Op::SubX, Op::Add(1), Op::Add(2), Op::Add(3), Op::Div(2), Op::Div(3)];

    /// Düğme yazısı.
    pub fn label(&self) -> String {
        match self {
            Op::Sub(n) => format!("−{n}"),
            Op::Add(n) => format!("+{n}"),
            Op::SubX => "−x".to_string(),
            Op::Div(n) => format!("÷{n}"),
        }
    }

    /// Düğme altındaki açıklama.
    pub fn caption(&self) -> &'static str {
        match self {
            Op::Sub(_) => "iki kefeden taş",
            Op::Add(_) => "iki kefeye taş",
            Op::SubX => "iki kefeden x",
            Op::Div(_) => "iki kefeyi böl",
        }
    }
}

/// Reddedilen hamle ve nedeni.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Invalid {
    /// `side` kefesinde (0 sol, 1 sağ) `n` taş yok (`have` taş var).
    NoStones { side: usize, n: i32, have: i32 },
    /// `side` kefesinde `x` kutusu yok.
    NoX { side: usize },
    /// `side` kefesindeki `what` (`x` kutusu ya da taş/balon) sayısı `n`'ye bölünmüyor.
    NotDivisible { side: usize, n: i32, count: i32, what: Item },
    /// Kefe dolar.
    Full,
    /// Bölünecek bir şey yok (iki kefe de boş ya da yalnız tek `x`).
    Pointless,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Item {
    X,
    Stone,
    Balloon,
}

const SIDE_NAMES: [&str; 2] = ["Sol", "Sağ"];

impl Invalid {
    /// Öğrenciye gösterilen neden.
    pub fn reason(&self) -> String {
        match *self {
            Invalid::NoStones { side, n, have } if have < 0 => {
                format!("{} kefede taş yok, {} balon var: −{n} yapılamaz!", SIDE_NAMES[side], -have)
            }
            Invalid::NoStones { side, n, have } => {
                format!("{} kefede {n} taş yok (yalnız {have} taş var)!", SIDE_NAMES[side])
            }
            Invalid::NoX { side } => format!("{} kefede x kutusu yok!", SIDE_NAMES[side]),
            Invalid::NotDivisible { side, n, count, what } => {
                let w = match what {
                    Item::X => "x kutusu",
                    Item::Stone => "taş",
                    Item::Balloon => "balon",
                };
                format!("{} kefedeki {count} {w} {n}'{} eşit bölünmez!", SIDE_NAMES[side], dative(n))
            }
            Invalid::Full => "Kefe taşar! Önce çıkarmayı dene.".to_string(),
            Invalid::Pointless => "Bölünecek bir şey yok!".to_string(),
        }
    }
}

/// "2'ye", "3'e" ekleri.
fn dative(n: i32) -> &'static str {
    match n % 10 {
        2 | 6 | 7 => "ye",
        3 | 4 | 5 | 8 | 0 | 1 => "e",
        _ => "a",
    }
}

impl Equation {
    pub const fn new(left: Side, right: Side) -> Self {
        Self { left, right }
    }

    /// Sol kefede yalnız tek `x`, sağda yalnız taşlar: çözüldü.
    pub fn solved(&self) -> bool {
        self.left == Side::new(1, 0) && self.right.x == 0
    }

    /// `x`'in değeri (denklemin tek çözümü; `left.x != right.x` olmalı).
    pub fn solution(&self) -> Option<i32> {
        let a = self.left.x - self.right.x;
        let b = self.right.c - self.left.c;
        (a != 0 && b % a == 0).then(|| b / a)
    }

    /// Hamleyi uygular ya da neden yapılamadığını söyler.
    pub fn apply(&self, op: Op) -> Result<Equation, Invalid> {
        let sides = [self.left, self.right];
        let mut out = sides;
        match op {
            Op::Sub(n) => {
                for (i, s) in sides.iter().enumerate() {
                    if s.c < n {
                        return Err(Invalid::NoStones { side: i, n, have: s.c });
                    }
                }
                for s in &mut out {
                    s.c -= n;
                }
            }
            Op::Add(n) => {
                if sides.iter().any(|s| s.c + n > MAX_C) {
                    return Err(Invalid::Full);
                }
                for s in &mut out {
                    s.c += n;
                }
            }
            Op::SubX => {
                for (i, s) in sides.iter().enumerate() {
                    if s.x < 1 {
                        return Err(Invalid::NoX { side: i });
                    }
                }
                for s in &mut out {
                    s.x -= 1;
                }
            }
            Op::Div(n) => {
                if self.solved() || sides.iter().all(|s| s.x == 0 && s.c == 0) {
                    return Err(Invalid::Pointless);
                }
                for (i, s) in sides.iter().enumerate() {
                    if s.x % n != 0 {
                        return Err(Invalid::NotDivisible { side: i, n, count: s.x, what: Item::X });
                    }
                    if s.c % n != 0 {
                        let what = if s.c < 0 { Item::Balloon } else { Item::Stone };
                        return Err(Invalid::NotDivisible { side: i, n, count: s.c.abs(), what });
                    }
                }
                for s in &mut out {
                    s.x /= n;
                    s.c /= n;
                }
            }
        }
        Ok(Equation::new(out[0], out[1]))
    }

    /// Bir sonraki akıllıca adım için ipucu.
    pub fn hint(&self) -> String {
        let (l, r) = (self.left, self.right);
        if r.x > 0 {
            "İpucu: iki kefeden de x çıkar (−x).".to_string()
        } else if l.c < 0 {
            format!("İpucu: {} balonu dengelemek için iki kefeye de {} taş ekle.", -l.c, -l.c)
        } else if l.c > 0 {
            format!("İpucu: soldaki {} taşı iki kefeden de çıkar.", l.c)
        } else if l.x > 1 {
            let n = if l.x % 2 == 0 { 2 } else { 3 };
            format!("İpucu: iki kefeyi de {n}'{} böl.", dative(n))
        } else {
            "İpucu: x yalnız kaldı!".to_string()
        }
    }

    /// En kısa çözüm yolunun adım sayısı (panel düğmeleriyle).
    pub fn min_steps(&self) -> Option<u32> {
        let mut seen = HashSet::new();
        let mut q = VecDeque::new();
        q.push_back((*self, 0u32));
        seen.insert(*self);
        while let Some((e, d)) = q.pop_front() {
            if e.solved() {
                return Some(d);
            }
            if d >= 16 {
                continue;
            }
            for op in Op::PANEL {
                if let Ok(n) = e.apply(op) {
                    if n.left.c.abs() <= MAX_C && n.right.c.abs() <= MAX_C && seen.insert(n) {
                        q.push_back((n, d + 1));
                    }
                }
            }
        }
        None
    }
}

// ───────────────────────── zorluk ve üreteç ─────────────────────────

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Difficulty {
    Kolay,
    Orta,
    Usta,
}

impl Difficulty {
    pub const ALL: [Difficulty; 3] = [Difficulty::Kolay, Difficulty::Orta, Difficulty::Usta];

    pub fn label(&self) -> &'static str {
        match self {
            Difficulty::Kolay => "KOLAY",
            Difficulty::Orta => "ORTA",
            Difficulty::Usta => "USTA",
        }
    }

    pub fn subtitle(&self) -> &'static str {
        match self {
            Difficulty::Kolay => "Tek adımlı",
            Difficulty::Orta => "İki adımlı",
            Difficulty::Usta => "İki tarafta x",
        }
    }

    pub fn examples(&self) -> [&'static str; 2] {
        match self {
            Difficulty::Kolay => ["x + 4 = 9", "3x = 12"],
            Difficulty::Orta => ["2x + 3 = 11", "3x − 2 = 10"],
            Difficulty::Usta => ["3x + 2 = x + 10", "4x + 1 = 2x + 9"],
        }
    }
}

/// Sonraki denklem; `prev` ile aynısı gelmez.
pub fn next_equation(d: Difficulty, prev: Option<&Equation>, rng: &mut fastrand::Rng) -> Equation {
    loop {
        let e = match d {
            Difficulty::Kolay => kolay(rng),
            Difficulty::Orta => orta(rng),
            Difficulty::Usta => usta(rng),
        };
        if Some(&e) != prev && within_limits(&e) {
            return e;
        }
    }
}

fn within_limits(e: &Equation) -> bool {
    [e.left, e.right].iter().all(|s| s.x <= MAX_X && s.c.abs() <= MAX_C && s.x >= 0) && e.solution().is_some_and(|x| x >= 1)
}

fn kolay(rng: &mut fastrand::Rng) -> Equation {
    let x = rng.i32(1..=9);
    match rng.u32(0..10) {
        // x + a = b
        0..=4 => {
            let a = rng.i32(1..=6);
            Equation::new(Side::new(1, a), Side::new(0, x + a))
        }
        // a·x = b
        5..=8 => {
            let a = if rng.bool() { 2 } else { 3 };
            let x = rng.i32(1..=6);
            Equation::new(Side::new(a, 0), Side::new(0, a * x))
        }
        // x − a = b (balonlar)
        _ => {
            let a = rng.i32(1..=3);
            let x = rng.i32(a + 1..=9);
            Equation::new(Side::new(1, -a), Side::new(0, x - a))
        }
    }
}

fn orta(rng: &mut fastrand::Rng) -> Equation {
    let a = [2, 2, 3, 3, 4][rng.usize(0..5)];
    let x = rng.i32(1..=5);
    if rng.u32(0..10) < 7 {
        // a·x + b = c
        let b = rng.i32(1..=6);
        Equation::new(Side::new(a, b), Side::new(0, a * x + b))
    } else {
        // a·x − b = c
        let b = rng.i32(1..=3);
        let x = x.max(b / a + 1);
        Equation::new(Side::new(a, -b), Side::new(0, a * x - b))
    }
}

fn usta(rng: &mut fastrand::Rng) -> Equation {
    let c = rng.i32(1..=2);
    let k = [1, 2, 2, 3][rng.usize(0..4)];
    let a = c + k;
    let x = rng.i32(1..=5);
    let b = rng.i32(0..=5);
    let d = b + k * x;
    Equation::new(Side::new(a, b), Side::new(c, d))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn eq(a: i32, b: i32, c: i32, d: i32) -> Equation {
        Equation::new(Side::new(a, b), Side::new(c, d))
    }

    #[test]
    fn yazim() {
        assert_eq!(eq(2, 3, 0, 11).to_string(), "2x + 3 = 11");
        assert_eq!(eq(3, -2, 0, 10).to_string(), "3x − 2 = 10");
        assert_eq!(eq(3, 2, 1, 10).to_string(), "3x + 2 = x + 10");
        assert_eq!(eq(1, 0, 0, 4).to_string(), "x = 4");
        assert_eq!(eq(0, 0, 0, 0).to_string(), "0 = 0");
    }

    #[test]
    fn iki_adimli_cozum() {
        let e = eq(2, 3, 0, 11);
        let e = e.apply(Op::Sub(3)).unwrap();
        assert_eq!(e, eq(2, 0, 0, 8));
        assert!(!e.solved());
        let e = e.apply(Op::Div(2)).unwrap();
        assert_eq!(e, eq(1, 0, 0, 4));
        assert!(e.solved());
        assert_eq!(e.solution(), Some(4));
    }

    #[test]
    fn balonlar_ve_iki_tarafta_x() {
        let e = eq(3, -2, 0, 10).apply(Op::Add(2)).unwrap();
        assert_eq!(e, eq(3, 0, 0, 12));
        let e = eq(3, 2, 1, 10).apply(Op::SubX).unwrap().apply(Op::Sub(2)).unwrap().apply(Op::Div(2)).unwrap();
        assert_eq!(e, eq(1, 0, 0, 4));
        assert!(e.solved());
    }

    #[test]
    fn gecersiz_hamleler() {
        // tek sayı ikiye bölünmez
        assert_eq!(eq(2, 3, 0, 11).apply(Op::Div(2)), Err(Invalid::NotDivisible { side: 0, n: 2, count: 3, what: Item::Stone }));
        assert_eq!(eq(2, 0, 0, 7).apply(Op::Div(2)), Err(Invalid::NotDivisible { side: 1, n: 2, count: 7, what: Item::Stone }));
        assert_eq!(eq(3, 0, 0, 12).apply(Op::Div(2)), Err(Invalid::NotDivisible { side: 0, n: 2, count: 3, what: Item::X }));
        // olmayan ağırlık
        assert_eq!(eq(2, 1, 0, 11).apply(Op::Sub(2)), Err(Invalid::NoStones { side: 0, n: 2, have: 1 }));
        assert_eq!(eq(2, -2, 0, 10).apply(Op::Sub(1)), Err(Invalid::NoStones { side: 0, n: 1, have: -2 }));
        assert_eq!(eq(2, 3, 0, 11).apply(Op::SubX), Err(Invalid::NoX { side: 1 }));
        assert_eq!(eq(1, 0, 0, 4).apply(Op::Div(2)), Err(Invalid::Pointless));
        assert_eq!(eq(1, 20, 0, 24).apply(Op::Add(3)), Err(Invalid::Full));
        // nedenler Türkçe
        assert_eq!(eq(2, 3, 0, 11).apply(Op::Div(2)).unwrap_err().reason(), "Sol kefedeki 3 taş 2'ye eşit bölünmez!");
        assert_eq!(eq(3, 0, 0, 12).apply(Op::Div(3)).map(|e| e.to_string()), Ok("x = 4".to_string()));
    }

    #[test]
    fn hamleler_esitligi_korur() {
        let mut rng = fastrand::Rng::with_seed(5);
        for d in Difficulty::ALL {
            for _ in 0..200 {
                let e = next_equation(d, None, &mut rng);
                let x = e.solution().unwrap();
                for op in Op::PANEL {
                    if let Ok(n) = e.apply(op) {
                        assert_eq!(n.left.weight(x), n.right.weight(x), "{e} {op:?}");
                        assert_eq!(n.solution(), Some(x));
                    }
                }
            }
        }
    }

    #[test]
    fn uretec_modlara_uygun_ve_cozulebilir() {
        let mut rng = fastrand::Rng::with_seed(9);
        for d in Difficulty::ALL {
            let mut prev = None;
            for _ in 0..300 {
                let e = next_equation(d, prev.as_ref(), &mut rng);
                assert_ne!(Some(e), prev);
                let steps = e.min_steps().unwrap_or_else(|| panic!("çözülemez: {e}"));
                match d {
                    Difficulty::Kolay => {
                        assert_eq!(e.right.x, 0);
                        assert!(steps <= 3, "{e}: {steps}"); // x + 6 = 9 → −3, −3
                        assert!(e.left.c == 0 || e.left.x == 1, "{e}");
                    }
                    Difficulty::Orta => {
                        assert_eq!(e.right.x, 0);
                        assert!(e.left.x >= 2 && e.left.c != 0, "{e}");
                    }
                    Difficulty::Usta => {
                        assert!(e.right.x >= 1 && e.left.x > e.right.x, "{e}");
                    }
                }
                assert!(steps <= 9, "{e}: {steps}");
                prev = Some(e);
            }
        }
    }

    #[test]
    fn en_kisa_yol_ve_ipucu() {
        assert_eq!(eq(2, 3, 0, 11).min_steps(), Some(2));
        assert_eq!(eq(3, 2, 1, 10).min_steps(), Some(3));
        assert_eq!(eq(1, 0, 0, 4).min_steps(), Some(0));
        assert_eq!(eq(4, 0, 0, 20).min_steps(), Some(2));
        assert!(eq(3, 2, 1, 10).hint().contains("−x"));
        assert!(eq(3, -2, 0, 10).hint().contains("2 taş ekle"));
        assert!(eq(4, 0, 0, 20).hint().contains("2'ye"));
    }
}
