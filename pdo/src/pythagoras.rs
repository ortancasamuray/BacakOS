//! Pisagor soru ve çeldirici üretici.
//!
//! Her uzunluk **karesiyle** tutulur ([`Len`]): `10` → 100, `√13` → 13. Böylece
//! tam sayılar ve köklü ifadeler aynı türde, kayan nokta hatası olmadan
//! karşılaştırılır; tam kare olmayanlar ekranda `√n` diye yazılır.
//!
//! İki soru türü vardır:
//! * **Rampa** (`Kind::Ramp`): dik kenarlar `a` (yatay) ve `b` (dikey) verilir,
//!   kiriş hipotenüs `c = √(a² + b²)`.
//! * **Tabliye** (`Kind::Deck`, ters soru): hipotenüs `c` (çapraz destek) ve
//!   dikey kenar `b` verilir, kiriş yatay dik kenar `a = √(c² − b²)`.
//!
//! Çeldiriciler rastgele değil, öğrencilerin sık yaptığı hatalardan gelir:
//! dik kenarları toplamak (`a + b`), kareleri çıkarmak (`√(b² − a²)`), kök
//! almayı unutmak (`a² + b²`), kareleri almadan kök almak (`√(a + b)`), bir
//! eksik/fazla hesaplamak. Her hataya ağırlık verilir; sık görülenler daha sık çıkar.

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
            Difficulty::Kolay => "Özel üçgenler",
            Difficulty::Orta => "Büyük üçlüler, ters soru",
            Difficulty::Usta => "Köklü ifadeler",
        }
    }

    pub fn description(self) -> [&'static str; 2] {
        match self {
            Difficulty::Kolay => ["3-4-5, 6-8-10, 5-12-13", "hipotenüsü bul"],
            Difficulty::Orta => ["8-15-17, 7-24-25; bazen", "eksik dik kenarı bul"],
            Difficulty::Usta => ["√13 gibi kök sonuçlar", "ve ters sorular"],
        }
    }

    /// Bu sürede doğru seçen "hızlı" sayılır (turbo için).
    pub fn fast_secs(self) -> f32 {
        match self {
            Difficulty::Kolay => 8.0,
            Difficulty::Orta => 10.0,
            Difficulty::Usta => 12.0,
        }
    }
}

/// Bir uzunluk; karesiyle saklanır.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Len {
    pub sq: u32,
}

fn isqrt(n: u32) -> Option<u32> {
    let r = (n as f64).sqrt().round() as u32;
    (r * r == n).then_some(r)
}

impl Len {
    pub fn int(n: u32) -> Len {
        Len { sq: n * n }
    }
    pub fn from_sq(sq: u32) -> Len {
        Len { sq }
    }
    pub fn value(self) -> f32 {
        (self.sq as f32).sqrt()
    }
    pub fn as_int(self) -> Option<u32> {
        isqrt(self.sq)
    }
    /// "10" ya da "√13"
    pub fn label(self) -> String {
        match self.as_int() {
            Some(n) => n.to_string(),
            None => format!("√{}", self.sq),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// Hipotenüs soruluyor.
    Ramp,
    /// Yatay dik kenar soruluyor (hipotenüs ve dikey kenar verili).
    Deck,
}

#[derive(Clone, Debug)]
pub struct Question {
    pub kind: Kind,
    /// Yatay dik kenar
    pub a: Len,
    /// Dikey dik kenar
    pub b: Len,
    /// Hipotenüs
    pub c: Len,
    /// Oyuncu başına ayrı karıştırılmış dört kiriş (yan yana duran öğrenciler
    /// birbirinin dokunduğu yeri kopyalamasın).
    pub options: [[Len; 4]; 2],
}

impl Question {
    pub fn answer(&self) -> Len {
        match self.kind {
            Kind::Ramp => self.c,
            Kind::Deck => self.a,
        }
    }

    pub fn correct_index(&self, p: usize) -> usize {
        self.options[p].iter().position(|&o| o == self.answer()).unwrap_or(0)
    }

    /// "a = 6, b = 8 → c = 10" biçiminde özet (tekrar çalış listesi).
    pub fn summary(&self) -> String {
        match self.kind {
            Kind::Ramp => format!("{}, {} → {}", self.a.label(), self.b.label(), self.c.label()),
            Kind::Deck => format!("{}, {} → {}", self.c.label(), self.b.label(), self.a.label()),
        }
    }
}

const EASY: &[(u32, u32, u32)] = &[(3, 4, 5), (6, 8, 10), (9, 12, 15), (5, 12, 13), (12, 16, 20), (15, 20, 25), (4, 3, 5), (8, 6, 10)];
const MEDIUM: &[(u32, u32, u32)] = &[
    (8, 15, 17),
    (15, 8, 17),
    (7, 24, 25),
    (24, 7, 25),
    (20, 21, 29),
    (12, 35, 37),
    (10, 24, 26),
    (9, 40, 41),
    (12, 9, 15),
    (5, 12, 13),
    (16, 12, 20),
];

/// Soru için olası yanlış kirişler (ağırlıklı).
fn mistakes(kind: Kind, a: Len, b: Len, c: Len) -> Vec<(Len, u32)> {
    let mut v = Vec::new();
    let near = |x: Len, v: &mut Vec<(Len, u32)>| match x.as_int() {
        Some(n) => {
            v.push((Len::int(n + 1), 3));
            if n > 1 {
                v.push((Len::int(n - 1), 3));
            }
            v.push((Len::int(n + 2), 1));
        }
        None => {
            v.push((Len::from_sq(x.sq + 1), 4));
            v.push((Len::from_sq(x.sq.saturating_sub(1)), 4));
            v.push((Len::from_sq(x.sq + 2), 1));
        }
    };
    match kind {
        Kind::Ramp => {
            if let (Some(ai), Some(bi)) = (a.as_int(), b.as_int()) {
                v.push((Len::int(ai + bi), 6)); // dik kenarları topladı
                if ai + bi > 1 {
                    v.push((Len::int(ai + bi - 1), 3));
                }
                v.push((Len::from_sq(ai + bi), 2)); // kare almadan kök
                v.push((Len::int(ai.max(bi) + 1), 2));
            }
            v.push((Len::from_sq(a.sq.abs_diff(b.sq)), 5)); // kareleri çıkardı
            if a.sq + b.sq <= 400 {
                v.push((Len::int(a.sq + b.sq), 2)); // kök almayı unuttu
            }
            near(c, &mut v);
        }
        Kind::Deck => {
            v.push((Len::from_sq(c.sq + b.sq), 6)); // çıkarmak yerine topladı
            if let (Some(ci), Some(bi)) = (c.as_int(), b.as_int()) {
                v.push((Len::int(ci - bi), 5)); // hipotenüsten kenarı çıkardı
                v.push((Len::int(ci + bi), 1));
                v.push((Len::int(ci - 1), 2));
            }
            if c.sq - b.sq <= 400 {
                v.push((Len::int(c.sq - b.sq), 3)); // kök almayı unuttu
            }
            near(a, &mut v);
        }
    }
    v
}

fn pick_options(kind: Kind, a: Len, b: Len, c: Len, rng: &mut fastrand::Rng) -> [Len; 4] {
    let answer = if kind == Kind::Ramp { c } else { a };
    let mut pool: Vec<(Len, u32)> = mistakes(kind, a, b, c)
        .into_iter()
        .filter(|(l, _)| l.sq > 0 && *l != answer && *l != a && *l != b && *l != c)
        .collect();
    let mut out = vec![answer];
    while out.len() < 4 && !pool.is_empty() {
        let total: u32 = pool.iter().map(|x| x.1).sum();
        let mut r = rng.u32(0..total);
        let i = pool
            .iter()
            .position(|x| {
                if r < x.1 {
                    true
                } else {
                    r -= x.1;
                    false
                }
            })
            .unwrap_or(0);
        let (l, _) = pool.swap_remove(i);
        if !out.contains(&l) {
            out.push(l);
        }
    }
    // Yedek: hiçbir hata kalmazsa yakın değerler.
    let mut k = 1;
    while out.len() < 4 {
        let l = Len::from_sq(answer.sq + k * 3);
        if !out.contains(&l) {
            out.push(l);
        }
        k += 1;
    }
    [out[0], out[1], out[2], out[3]]
}

fn shuffled(o: [Len; 4], rng: &mut fastrand::Rng) -> [Len; 4] {
    let mut v = o;
    rng.shuffle(&mut v);
    v
}

pub fn question(d: Difficulty, rng: &mut fastrand::Rng) -> Question {
    let (kind, a, b, c) = match d {
        Difficulty::Kolay => {
            let (a, b, c) = EASY[rng.usize(0..EASY.len())];
            (Kind::Ramp, Len::int(a), Len::int(b), Len::int(c))
        }
        Difficulty::Orta => {
            let (a, b, c) = MEDIUM[rng.usize(0..MEDIUM.len())];
            let kind = if rng.u8(0..100) < 45 { Kind::Deck } else { Kind::Ramp };
            (kind, Len::int(a), Len::int(b), Len::int(c))
        }
        Difficulty::Usta => {
            if rng.u8(0..100) < 40 {
                // c ve b tam sayı, a = √(c² − b²) kök
                loop {
                    let c = rng.u32(3..10);
                    let b = rng.u32(1..c);
                    let a2 = c * c - b * b;
                    if isqrt(a2).is_none() {
                        break (Kind::Deck, Len::from_sq(a2), Len::int(b), Len::int(c));
                    }
                }
            } else {
                loop {
                    let a = rng.u32(1..8);
                    let b = rng.u32(1..8);
                    let c2 = a * a + b * b;
                    if isqrt(c2).is_none() {
                        break (Kind::Ramp, Len::int(a), Len::int(b), Len::from_sq(c2));
                    }
                }
            }
        }
    };
    let base = pick_options(kind, a, b, c, rng);
    Question { kind, a, b, c, options: [shuffled(base, rng), shuffled(base, rng)] }
}

/// Yarış parkuru: iki oyuncu da aynı soruları aynı sırayla görür.
pub fn course(d: Difficulty, n: usize, rng: &mut fastrand::Rng) -> Vec<Question> {
    let mut out: Vec<Question> = Vec::new();
    let mut guard = 0;
    while out.len() < n {
        let q = question(d, rng);
        guard += 1;
        let dup = out.iter().any(|o| o.kind == q.kind && o.a == q.a && o.b == q.b);
        if !dup || guard > 200 {
            out.push(q);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uzunluk_gosterimi() {
        assert_eq!(Len::int(10).label(), "10");
        assert_eq!(Len::from_sq(13).label(), "√13");
        assert_eq!(Len::from_sq(49).label(), "7");
        assert!((Len::from_sq(13).value() - 3.6056).abs() < 1e-3);
    }

    #[test]
    fn secenekler_tek_dogru_ve_farkli() {
        let mut rng = fastrand::Rng::with_seed(4);
        for d in Difficulty::ALL {
            for _ in 0..400 {
                let q = question(d, &mut rng);
                assert_eq!(q.a.sq + q.b.sq, q.c.sq, "Pisagor sağlanmalı");
                for p in 0..2 {
                    let o = q.options[p];
                    assert_eq!(o.iter().filter(|&&x| x == q.answer()).count(), 1);
                    for i in 0..4 {
                        assert!(o[i].sq > 0);
                        for j in i + 1..4 {
                            assert_ne!(o[i], o[j], "{d:?} {o:?}");
                        }
                    }
                }
                let mut s0 = q.options[0];
                let mut s1 = q.options[1];
                s0.sort_by_key(|l| l.sq);
                s1.sort_by_key(|l| l.sq);
                assert_eq!(s0, s1, "iki oyuncu aynı kirişleri görür");
            }
        }
    }

    #[test]
    fn zorluga_uygun_sorular() {
        let mut rng = fastrand::Rng::with_seed(8);
        for _ in 0..200 {
            let k = question(Difficulty::Kolay, &mut rng);
            assert_eq!(k.kind, Kind::Ramp);
            assert!(k.c.as_int().is_some());
            let u = question(Difficulty::Usta, &mut rng);
            assert!(u.answer().as_int().is_none(), "Usta cevabı köklü: {}", u.answer().label());
        }
        let mut deck = 0;
        for _ in 0..200 {
            if question(Difficulty::Orta, &mut rng).kind == Kind::Deck {
                deck += 1;
            }
        }
        assert!((50..150).contains(&deck), "Orta'da ters soru oranı: {deck}");
    }

    #[test]
    fn celdiriciler_sik_hatalardan() {
        // 2 ve 3 dik kenarlı rampa: √13 doğru; 5 (a+b), √5 (b²−a²), 13 (kök unutuldu)… olası
        let m = mistakes(Kind::Ramp, Len::int(2), Len::int(3), Len::from_sq(13));
        let has = |l: Len| m.iter().any(|x| x.0 == l);
        assert!(has(Len::int(5)) && has(Len::from_sq(5)) && has(Len::int(13)) && has(Len::from_sq(12)) && has(Len::from_sq(14)));
        // ters soru: c = 10, b = 8 → a = 6; 2 (c−b), √164 (topladı), 36 (kök unutuldu)
        let m = mistakes(Kind::Deck, Len::int(6), Len::int(8), Len::int(10));
        let has = |l: Len| m.iter().any(|x| x.0 == l);
        assert!(has(Len::int(2)) && has(Len::from_sq(164)) && has(Len::int(36)));
    }

    #[test]
    fn parkur_tekrarsiz() {
        let mut rng = fastrand::Rng::with_seed(1);
        let c = course(Difficulty::Kolay, 5, &mut rng);
        assert_eq!(c.len(), 5);
        for i in 0..5 {
            for j in i + 1..5 {
                assert!(!(c[i].a == c[j].a && c[i].b == c[j].b));
            }
        }
    }
}
