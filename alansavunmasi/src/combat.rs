//! Kale savaşı: can, hasar, mermi yolu, sarsıntı ve kırıntılar.
//!
//! Saldırı canlandırması (`AttackAnimation`) zaman çizelgesi:
//!
//! ```text
//! 0,0 ─ 0,6  şekil 3B kuleye dönüşür (bloklar yükselir)
//! 0,6 ─ 1,5  taş, kulenin ortasından rakip kaleye kavis çizerek uçar
//! 1,5        çarpma: can düşer, kale sarsılır, kırıntılar saçılır
//! 1,5 ─ 2,6  hasar yazısı yükselir; sonra yeni görev ya da maç sonu
//! ```

use crate::canvas::{v2, V2};

pub const MAX_HP: f32 = 100.0;
pub const DAMAGE: f32 = 25.0;
pub const CRIT_BONUS: f32 = 10.0;
/// Bu sürenin altında (ilk dokunuştan ATEŞLE'ye) çizilen şekil kritik vurur.
pub const FAST_BUILD: f32 = 3.0;

pub const RISE: f32 = 0.6;
pub const IMPACT: f32 = 1.5;
pub const ATTACK_TIME: f32 = 2.6;

pub fn damage(crit: bool) -> f32 {
    DAMAGE + if crit { CRIT_BONUS } else { 0.0 }
}

#[derive(Clone, Debug)]
pub struct Castle {
    pub hp: f32,
    /// Can barında gösterilen değer (yavaşça `hp`ye iner).
    pub shown: f32,
    pub shake: f32,
    pub flash: f32,
}

impl Castle {
    pub fn new() -> Self {
        Self { hp: MAX_HP, shown: MAX_HP, shake: 0.0, flash: 0.0 }
    }

    pub fn hit(&mut self, dmg: f32) {
        self.hp = (self.hp - dmg).max(0.0);
        self.shake = 0.5;
        self.flash = 0.25;
    }

    pub fn update(&mut self, dt: f32) {
        self.shake = (self.shake - dt).max(0.0);
        self.flash = (self.flash - dt).max(0.0);
        let k = (dt * 3.0).min(1.0);
        self.shown += (self.hp - self.shown) * k;
        if (self.shown - self.hp).abs() < 0.05 {
            self.shown = self.hp;
        }
    }

    pub fn fallen(&self) -> bool {
        self.hp <= 0.0
    }
}

/// Merminin `k` (0–1) anındaki yeri: yukarı doğru kavis çizen ikinci dereceden Bezier.
pub fn projectile(from: V2, to: V2, k: f32) -> V2 {
    let k = k.clamp(0.0, 1.0);
    let top = from.y.min(to.y) - 320.0;
    let c = v2((from.x + to.x) * 0.5, top);
    let u = 1.0 - k;
    from * (u * u) + c * (2.0 * u * k) + to * (k * k)
}

/// Saldırı anındaki mermi ilerlemesi (uçuş dışında `None`).
pub fn flight(t: f32) -> Option<f32> {
    (RISE..IMPACT).contains(&t).then(|| (t - RISE) / (IMPACT - RISE))
}

/// Kulenin yükselme oranı (0–1).
pub fn rise(t: f32) -> f32 {
    let k = (t / RISE).clamp(0.0, 1.0);
    1.0 - (1.0 - k) * (1.0 - k)
}

/// Çarpmada saçılan kırıntılar: (konum, saydamlık); `seed` sabit desen verir.
pub fn debris(at: V2, t: f32, seed: u64) -> Vec<(V2, f32)> {
    if !(0.0..1.0).contains(&t) {
        return Vec::new();
    }
    let mut rng = fastrand::Rng::with_seed(seed);
    (0..14)
        .map(|_| {
            let vx = rng.f32() * 520.0 - 260.0;
            let vy = -rng.f32() * 420.0 - 80.0;
            let p = at + v2(vx * t, vy * t + 700.0 * t * t);
            (p, 1.0 - t)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hasar_ve_can() {
        let mut c = Castle::new();
        c.hit(damage(false));
        assert_eq!(c.hp, 75.0);
        c.hit(damage(true));
        assert_eq!(c.hp, 40.0);
        c.hit(damage(true));
        c.hit(damage(true));
        assert!(c.fallen() && c.hp == 0.0);
        for _ in 0..300 {
            c.update(1.0 / 60.0);
        }
        assert_eq!(c.shown, 0.0);
    }

    #[test]
    fn mermi_yolu() {
        let (a, b) = (v2(300.0, 600.0), v2(1700.0, 160.0));
        assert!(projectile(a, b, 0.0).dist(a) < 0.01);
        assert!(projectile(a, b, 1.0).dist(b) < 0.01);
        assert!(projectile(a, b, 0.5).y < 160.0, "kavis yukarıdan geçer");
        assert!(flight(0.3).is_none() && flight(1.0).is_some() && flight(2.0).is_none());
    }
}
