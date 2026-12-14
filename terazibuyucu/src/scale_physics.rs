//! Terazi kolunun eğimi: sönümlü yay.
//!
//! Kefelerdeki ağırlık farkı bir **hedef açı** verir (ağır kefe aşağı).
//! Kol bu açıya kritik altı sönümlü bir yay gibi gider: biraz salınır ve
//! oturur. Geçersiz hamlede kola bir sarsıntı verilir. Açı radyan cinsindendir;
//! pozitif açı = sağ kefe aşağıda (ekranda saat yönü).

/// En büyük eğim (≈ 12.6°).
pub const MAX_ANGLE: f32 = 0.22;
/// Yay sertliği (1/sn²) ve sönüm (1/sn): ~0,6 sn'de oturur, bir kez hafifçe salınır.
const STIFF: f32 = 70.0;
const DAMP: f32 = 9.0;
/// Sarsıntı süresi (sn).
pub const SHAKE: f32 = 0.6;
/// Kol bu açıdan küçükse ve neredeyse duruyorsa denge sayılır.
const LEVEL: f32 = 0.006;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Beam {
    pub angle: f32,
    pub vel: f32,
    /// Kalan sarsıntı süresi.
    pub shake: f32,
}

/// Ağırlık farkından hedef açı: küçük farklar belirgin, büyükler sınırda.
pub fn target_angle(left: i32, right: i32) -> f32 {
    let d = (right - left) as f32;
    MAX_ANGLE * (d / 5.0).tanh()
}

impl Beam {
    /// `dt` kadar ilerletir (kararlılık için küçük alt adımlarla).
    pub fn step(&mut self, target: f32, dt: f32) {
        let n = (dt / (1.0 / 240.0)).ceil().max(1.0) as usize;
        let h = dt / n as f32;
        for _ in 0..n {
            let acc = STIFF * (target - self.angle) - DAMP * self.vel;
            self.vel += acc * h;
            self.angle += self.vel * h;
        }
        self.angle = self.angle.clamp(-MAX_ANGLE * 1.3, MAX_ANGLE * 1.3);
        self.shake = (self.shake - dt).max(0.0);
    }

    /// Geçersiz hamle: kol sarsılır.
    pub fn kick(&mut self) {
        self.shake = SHAKE;
    }

    /// Çizilecek açı: eğim + sarsıntı titreşimi.
    pub fn shown(&self, time: f32) -> f32 {
        let k = self.shake / SHAKE;
        self.angle + (time * 42.0).sin() * 0.07 * k * k
    }

    /// Dengede mi (yatay ve durgun)?
    pub fn level(&self) -> bool {
        self.angle.abs() < LEVEL && self.vel.abs() < 0.05 && self.shake <= 0.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn agir_kefe_asagi() {
        assert!(target_angle(5, 8) > 0.0);
        assert!(target_angle(8, 5) < 0.0);
        assert_eq!(target_angle(7, 7), 0.0);
        assert!(target_angle(0, 100) <= MAX_ANGLE);
    }

    #[test]
    fn yay_hedefe_oturur_ve_dengeye_doner() {
        let mut b = Beam::default();
        let t = target_angle(3, 11);
        let mut peak: f32 = 0.0;
        for _ in 0..120 {
            b.step(t, 1.0 / 60.0);
            peak = peak.max(b.angle);
        }
        assert!((b.angle - t).abs() < 0.002, "{} {t}", b.angle);
        assert!(peak > t && peak < t * 1.3, "biraz salınır: {peak} {t}");
        for _ in 0..120 {
            b.step(0.0, 1.0 / 60.0);
        }
        assert!(b.level());
        b.kick();
        assert!(!b.level());
        assert!(b.shown(0.03) != 0.0);
        for _ in 0..60 {
            b.step(0.0, 1.0 / 60.0);
        }
        assert!(b.level());
    }

    #[test]
    fn buyuk_adimda_kararli() {
        let mut b = Beam::default();
        for _ in 0..50 {
            b.step(MAX_ANGLE, 0.1);
        }
        assert!((b.angle - MAX_ANGLE).abs() < 0.001);
    }
}
