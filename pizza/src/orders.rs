//! Müşteri siparişleri ve zorluk modları.
//!
//! * **Kolay:** paydası 2, 3, 4 olan basit kesirler (`1/2`, `2/3`, `3/4`);
//!   tepsi bütün (bölünmemiş) gelir, öğrenci paydayı kendisi seçer.
//! * **Orta:** denk kesirler. Tepsi siparişin paydasından farklı dilimlenmiş
//!   gelir (`1/2` istenir, tepsi 8 dilim) ve siparişin kendi paydası kilitlidir:
//!   öğrenci genişletmek ya da sadeleştirmek zorundadır.
//! * **Usta:** toplama (`1/3 + 1/6`) ve bileşik kesirler (`5/4`); iki tepsi
//!   vardır, değer iki tepsinin toplamıdır.
//!
//! Her oyuncu aynı sipariş sırasını görür (adil yarış); sıra maç başında
//! tohumdan üretilir, gerektikçe uzatılır.

use crate::fractions::{lcm, Expr, Frac};

/// Bölme düğmelerindeki paydalar.
pub const DENOMS: [u32; 5] = [2, 3, 4, 6, 8];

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
            Difficulty::Kolay => "Basit kesirler",
            Difficulty::Orta => "Denk kesirler",
            Difficulty::Usta => "Toplama ve bileşik",
        }
    }

    pub fn description(self) -> [&'static str; 2] {
        match self {
            Difficulty::Kolay => ["Paydalar 2, 3, 4", "1/2   2/3   3/4"],
            Difficulty::Orta => ["1/2 iste, 8 dilimle yap", "Sipariş paydası kilitli"],
            Difficulty::Usta => ["1/3 + 1/6     5/4", "İki tepsi"],
        }
    }

    pub fn trays(self) -> usize {
        if self == Difficulty::Usta {
            2
        } else {
            1
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Order {
    /// İstenen: tek kesir ya da toplam.
    pub expr: Expr,
    /// Tepsinin geldiği dilim sayısı (1 = bölünmemiş).
    pub start_d: u32,
    /// Bu siparişte kullanılamayan payda (Orta).
    pub locked_d: Option<u32>,
}

impl Order {
    pub fn target(&self) -> Frac {
        self.expr.total()
    }

    /// Hazırlanan değer siparişi karşılıyor mu (denk kesirler dahil)?
    pub fn accepts(&self, made: Frac) -> bool {
        made.n > 0 && made.equiv(self.target())
    }

    /// Örnek çözüm: hangi paydayla kaç dilim (kilitli paydadan kaçınarak).
    pub fn example(&self) -> Option<Frac> {
        let t = self.target();
        std::iter::once(t.reduced().d)
            .chain(DENOMS)
            .filter(|&d| Some(d) != self.locked_d && d > 0)
            .find_map(|d| t.with_denominator(d))
    }
}

fn pick<T: Copy>(v: &[T], rng: &mut fastrand::Rng) -> T {
    v[rng.usize(..v.len())]
}

fn kolay(rng: &mut fastrand::Rng) -> Order {
    const POOL: [(u32, u32); 6] = [(1, 2), (1, 3), (2, 3), (1, 4), (3, 4), (1, 4)];
    let f = Frac::from_pair(pick(&POOL, rng));
    Order { expr: Expr::single(f), start_d: 1, locked_d: None }
}

/// Orta modun tüm geçerli siparişleri: (kesir, tepsi paydası).
pub fn orta_pool() -> Vec<(Frac, u32)> {
    let mut v = Vec::new();
    for b in DENOMS {
        for a in 1..b {
            let f = Frac::new(a, b);
            let q = f.reduced().d;
            for d in DENOMS {
                if d % q == 0 && d != b {
                    v.push((f, d));
                }
            }
        }
    }
    v
}

fn orta(rng: &mut fastrand::Rng) -> Order {
    let pool = orta_pool();
    // Çoğunlukla sade kesir istenir ve tepsi daha çok dilimli gelir (genişletme);
    // arada sade olmayan sipariş + az dilimli tepsi (sadeleştirme).
    let want_simplify = rng.f32() < 0.3;
    let cands: Vec<_> = pool
        .into_iter()
        .filter(|(f, d)| if want_simplify { !f.is_reduced() && *d < f.d } else { f.is_reduced() && *d > f.d })
        .collect();
    let (f, d) = pick(&cands, rng);
    Order { expr: Expr::single(f), start_d: d, locked_d: Some(f.d) }
}

/// Usta toplama siparişleri: ortak payda bölme düğmelerinde olmalı, toplam ≤ 2.
pub fn usta_sums() -> Vec<(Frac, Frac)> {
    let mut v = Vec::new();
    for b in DENOMS {
        for d in DENOMS {
            if b > d || !DENOMS.contains(&(lcm(b, d) as u32)) {
                continue;
            }
            for a in 1..b {
                for c in 1..d {
                    let (x, y) = (Frac::new(a, b), Frac::new(c, d));
                    if x.is_reduced() && y.is_reduced() && x.add(y) <= Frac::new(2, 1) {
                        v.push((x, y));
                    }
                }
            }
        }
    }
    v
}

fn usta(rng: &mut fastrand::Rng) -> Order {
    if rng.bool() {
        let sums = usta_sums();
        // farklı paydalı toplamlar daha öğretici: çoğunlukla onlardan seç
        let diff: Vec<_> = sums.iter().copied().filter(|(x, y)| x.d != y.d).collect();
        let (x, y) = if rng.f32() < 0.8 { pick(&diff, rng) } else { pick(&sums, rng) };
        let (x, y) = if rng.bool() { (x, y) } else { (y, x) };
        Order { expr: Expr(vec![x, y]), start_d: 1, locked_d: None }
    } else {
        // 1 ile 2 arasında bileşik kesir (ör. 5/4, 3/2, 7/6)
        let d = pick(&DENOMS, rng);
        let opts: Vec<u32> = (d + 1..2 * d).filter(|&n| Frac::new(n, d).is_reduced()).collect();
        let n = pick(&opts, rng);
        Order { expr: Expr::single(Frac::new(n, d)), start_d: 1, locked_d: None }
    }
}

/// Yeni sipariş; aynı istek art arda gelmez.
pub fn next_order(diff: Difficulty, prev: Option<&Order>, rng: &mut fastrand::Rng) -> Order {
    for _ in 0..20 {
        let o = match diff {
            Difficulty::Kolay => kolay(rng),
            Difficulty::Orta => orta(rng),
            Difficulty::Usta => usta(rng),
        };
        if prev.is_none_or(|p| p.expr != o.expr) {
            return o;
        }
    }
    kolay(rng)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn her_siparis_dugmelerle_yapilabilir() {
        let mut rng = fastrand::Rng::with_seed(5);
        for diff in Difficulty::ALL {
            let mut prev: Option<Order> = None;
            for _ in 0..500 {
                let o = next_order(diff, prev.as_ref(), &mut rng);
                let t = o.target();
                let ex = o.example().unwrap_or_else(|| panic!("{diff:?} {} yapılamaz", o.expr));
                assert!(ex.equiv(t));
                assert!(ex.d == 1 || DENOMS.contains(&ex.d));
                assert_ne!(Some(ex.d), o.locked_d);
                // tepsilere sığmalı
                assert!(ex.n <= ex.d * diff.trays() as u32, "{diff:?} {}", o.expr);
                assert!(t.n > 0);
                if let Some(p) = &prev {
                    assert_ne!(p.expr, o.expr);
                }
                prev = Some(o);
            }
        }
    }

    #[test]
    fn kolay_basit_kesir() {
        let mut rng = fastrand::Rng::with_seed(1);
        for _ in 0..100 {
            let o = next_order(Difficulty::Kolay, None, &mut rng);
            let t = o.target();
            assert!([2, 3, 4].contains(&t.d) && t.n < t.d && t.is_reduced());
            assert_eq!(o.start_d, 1);
        }
    }

    #[test]
    fn orta_tepsi_farkli_paydali_gelir() {
        let mut rng = fastrand::Rng::with_seed(2);
        for _ in 0..200 {
            let o = next_order(Difficulty::Orta, None, &mut rng);
            let t = o.expr.0[0];
            assert_ne!(o.start_d, t.d);
            assert_eq!(o.locked_d, Some(t.d));
            // tepsinin dilimleriyle tam yapılabilmeli
            assert!(t.with_denominator(o.start_d).is_some(), "{t} @ {}", o.start_d);
        }
        assert!(orta_pool().contains(&(Frac::new(1, 2), 8)));
        assert!(orta_pool().contains(&(Frac::new(2, 4), 8)));
    }

    #[test]
    fn usta_toplamlari() {
        let s = usta_sums();
        assert!(s.contains(&(Frac::new(1, 6), Frac::new(1, 3))) || s.contains(&(Frac::new(1, 3), Frac::new(1, 6))));
        // 1/3 + 1/4 → 12'lik: düğme yok
        assert!(!s.iter().any(|(x, y)| (x.d, y.d) == (3, 4) || (x.d, y.d) == (4, 3)));
        let mut rng = fastrand::Rng::with_seed(3);
        let mut improper = 0;
        for _ in 0..200 {
            let o = next_order(Difficulty::Usta, None, &mut rng);
            if o.target().is_improper() {
                improper += 1;
            }
        }
        assert!(improper > 40);
    }

    #[test]
    fn kabul() {
        let o = Order { expr: Expr::single(Frac::new(2, 4)), start_d: 8, locked_d: Some(4) };
        assert!(o.accepts(Frac::new(4, 8)));
        assert!(o.accepts(Frac::new(1, 2)));
        assert!(!o.accepts(Frac::new(3, 8)));
        assert_eq!(o.example(), Some(Frac::new(1, 2)));
        let s = Order { expr: Expr(vec![Frac::new(1, 3), Frac::new(1, 6)]), start_d: 1, locked_d: None };
        assert!(s.accepts(Frac::new(3, 6)));
        assert!(!s.accepts(Frac::new(2, 9)));
        assert!(!Order { expr: Expr::single(Frac::new(0, 2)), start_d: 1, locked_d: None }.accepts(Frac::new(0, 4)));
    }
}
