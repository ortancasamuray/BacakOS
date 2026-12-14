//! Kesir denklik motoru.
//!
//! Kesirler pay/payda olarak `(u32, u32)` tutulur; karşılaştırmalar çapraz
//! çarpımla `u64` üzerinde yapılır, böylece kayan nokta yuvarlaması yoktur.
//! `2/4`, `4/8` ve `1/2` aynı değerdir ([`Frac::equiv`]); toplama sonucu
//! EBOB ile sadeleştirilir.

use std::cmp::Ordering;
use std::fmt;

/// En büyük ortak bölen (Öklid). `gcd(0, 0) = 0`.
pub fn gcd(mut a: u32, mut b: u32) -> u32 {
    while b != 0 {
        (a, b) = (b, a % b);
    }
    a
}

/// En küçük ortak kat. Taşma olmasın diye `u64`.
pub fn lcm(a: u32, b: u32) -> u64 {
    if a == 0 || b == 0 {
        return 0;
    }
    a as u64 / gcd(a, b) as u64 * b as u64
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Frac {
    pub n: u32,
    pub d: u32,
}

impl Frac {
    /// Payda 0 olamaz.
    pub const fn new(n: u32, d: u32) -> Self {
        assert!(d != 0, "payda sıfır olamaz");
        Self { n, d }
    }

    pub fn from_pair((n, d): (u32, u32)) -> Self {
        Self::new(n, d)
    }

    /// En sade biçim (`0/x` → `0/1`).
    pub fn reduced(self) -> Self {
        if self.n == 0 {
            return Self { n: 0, d: 1 };
        }
        let g = gcd(self.n, self.d);
        Self { n: self.n / g, d: self.d / g }
    }

    pub fn is_reduced(self) -> bool {
        self.reduced() == self
    }

    /// Değer eşitliği (denk kesirler): `a/b = c/d ⇔ a·d = c·b`.
    pub fn equiv(self, o: Frac) -> bool {
        self.n as u64 * o.d as u64 == o.n as u64 * self.d as u64
    }

    pub fn add(self, o: Frac) -> Frac {
        let d = lcm(self.d, o.d);
        let n = self.n as u64 * (d / self.d as u64) + o.n as u64 * (d / o.d as u64);
        let g = gcd64(n, d);
        let (n, d) = if n == 0 { (0, 1) } else { (n / g, d / g) };
        Frac { n: u32::try_from(n).expect("kesir taştı"), d: u32::try_from(d).expect("kesir taştı") }
    }

    /// Kesri `d` paydalı denk kesre genişletir/sadeleştirir; tam
    /// bölünmüyorsa (ör. `1/2` → üçte birler) `None`.
    pub fn with_denominator(self, d: u32) -> Option<Frac> {
        let n = self.n as u64 * d as u64;
        (n % self.d as u64 == 0).then(|| Frac { n: (n / self.d as u64) as u32, d })
    }

    /// Bileşik kesir mi (pay ≥ payda, ör. `5/4`)?
    pub fn is_improper(self) -> bool {
        self.n >= self.d
    }

    /// Tam kısım ve kalan: `5/4` → `(1, 1/4)`.
    pub fn mixed(self) -> (u32, Frac) {
        (self.n / self.d, Frac { n: self.n % self.d, d: self.d })
    }

}

fn gcd64(mut a: u64, mut b: u64) -> u64 {
    while b != 0 {
        (a, b) = (b, a % b);
    }
    a
}

impl PartialOrd for Frac {
    fn partial_cmp(&self, o: &Self) -> Option<Ordering> {
        Some(self.cmp(o))
    }
}

impl Ord for Frac {
    /// Değere göre sıralar (`1/2` ile `2/4` eşit sayılır).
    fn cmp(&self, o: &Self) -> Ordering {
        (self.n as u64 * o.d as u64).cmp(&(o.n as u64 * self.d as u64))
    }
}

impl fmt::Display for Frac {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}/{}", self.n, self.d)
    }
}

/// Bir siparişin terimleri: tek kesir ya da toplam (`1/3 + 1/6`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Expr(pub Vec<Frac>);

impl Expr {
    pub fn single(f: Frac) -> Self {
        Self(vec![f])
    }

    pub fn total(&self) -> Frac {
        self.0.iter().fold(Frac::new(0, 1), |a, &b| a.add(b))
    }

    pub fn is_sum(&self) -> bool {
        self.0.len() > 1
    }
}

impl fmt::Display for Expr {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (i, t) in self.0.iter().enumerate() {
            if i > 0 {
                write!(f, " + ")?;
            }
            write!(f, "{t}")?;
        }
        Ok(())
    }
}

/// Hazırlanan ile istenen karşılaştırması (yanlış serviste gösterilir):
/// ortak paydaya genişletilmiş iki kesir ve aradaki işaret.
pub fn compare_hint(made: Frac, want: Frac) -> String {
    let d = lcm(made.d, want.d) as u32;
    let a = made.with_denominator(d).unwrap_or(made);
    let b = want.with_denominator(d).unwrap_or(want);
    let sign = match made.cmp(&want) {
        Ordering::Less => "<",
        Ordering::Greater => ">",
        Ordering::Equal => "=",
    };
    let show = |orig: Frac, wide: Frac| if orig == wide { format!("{orig}") } else { format!("{orig} (= {wide})") };
    format!("{} {sign} {}", show(made, a), show(want, b))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn f(n: u32, d: u32) -> Frac {
        Frac::new(n, d)
    }

    #[test]
    fn ebob_ve_ekok() {
        assert_eq!(gcd(12, 18), 6);
        assert_eq!(gcd(7, 0), 7);
        assert_eq!(gcd(0, 0), 0);
        assert_eq!(lcm(4, 6), 12);
        assert_eq!(lcm(3, 6), 6);
    }

    #[test]
    fn sadelestirme() {
        assert_eq!(f(4, 8).reduced(), f(1, 2));
        assert_eq!(f(6, 6).reduced(), f(1, 1));
        assert_eq!(f(0, 8).reduced(), f(0, 1));
        assert!(f(3, 4).is_reduced());
        assert!(!f(2, 4).is_reduced());
    }

    #[test]
    fn denk_kesirler() {
        assert!(f(2, 4).equiv(f(4, 8)));
        assert!(f(1, 2).equiv(f(3, 6)));
        assert!(f(2, 3).equiv(f(4, 6)));
        assert!(!f(1, 3).equiv(f(3, 8)));
        assert!(f(0, 4).equiv(f(0, 3)));
        assert!(f(5, 4).equiv(f(10, 8)));
        assert_eq!(f(1, 2).cmp(&f(2, 4)), Ordering::Equal);
        assert!(f(3, 8) < f(1, 2));
    }

    #[test]
    fn toplama() {
        assert_eq!(f(1, 3).add(f(1, 6)), f(1, 2));
        assert_eq!(f(1, 2).add(f(1, 4)), f(3, 4));
        assert_eq!(f(3, 4).add(f(1, 2)), f(5, 4));
        assert_eq!(f(1, 2).add(f(1, 2)), f(1, 1));
        assert_eq!(f(0, 3).add(f(0, 8)), f(0, 1));
        assert_eq!(Expr(vec![f(1, 3), f(1, 6), f(1, 2)]).total(), f(1, 1));
    }

    #[test]
    fn paydaya_genisletme() {
        assert_eq!(f(1, 2).with_denominator(8), Some(f(4, 8)));
        assert_eq!(f(6, 8).with_denominator(4), Some(f(3, 4)));
        assert_eq!(f(1, 2).with_denominator(3), None);
        assert_eq!(f(0, 2).with_denominator(3), Some(f(0, 3)));
    }

    #[test]
    fn bilesik_kesir() {
        assert!(f(5, 4).is_improper());
        assert!(!f(3, 4).is_improper());
        assert_eq!(f(5, 4).mixed(), (1, f(1, 4)));
        assert_eq!(f(8, 4).mixed(), (2, f(0, 4)));
    }

    #[test]
    fn karsilastirma_ipucu() {
        assert_eq!(compare_hint(f(3, 8), f(1, 2)), "3/8 < 1/2 (= 4/8)");
        assert_eq!(compare_hint(f(2, 3), f(1, 2)), "2/3 (= 4/6) > 1/2 (= 3/6)");
    }

    #[test]
    fn yazi() {
        assert_eq!(Expr(vec![f(1, 3), f(1, 6)]).to_string(), "1/3 + 1/6");
    }
}
