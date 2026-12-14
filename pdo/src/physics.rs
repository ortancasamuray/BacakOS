//! Sahne geometrisi, araç hareketi ve köprü canlandırmaları.
//!
//! Her oyuncunun yarısı 960 piksel genişliğindedir; koordinatlar o yarıya
//! göredir (çizerken 1. oyuncu için +0, 2. oyuncu için +960 eklenir).
//! Üçgen, gerçek oranları korunarak yarıya sığacak biçimde ölçeklenir; seçilen
//! kiriş de **aynı ölçekle** çizilir. Böylece kısa kiriş gerçekten karşıya
//! yetişmez, uzun kiriş gerçekten taşar.
//!
//! Canlandırmalar saf işlevlerdir: `(geometri, t) → Frame`. Oyun mantığı
//! yalnızca zamanı ilerletir; test etmesi ve çizmesi kolaydır.

use std::ops::{Add, Mul, Neg, Sub};

use crate::pythagoras::{Kind, Len, Question};

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct V2 {
    pub x: f32,
    pub y: f32,
}

pub const fn v2(x: f32, y: f32) -> V2 {
    V2 { x, y }
}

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

/// Yarının genişliği ve sahne bölgesi (üst bar %12, sahne %58, panel %30).
pub const HALF_W: f32 = 960.0;
pub const SCENE_TOP: f32 = 130.0;
pub const SCENE_BOTTOM: f32 = 756.0;

/// Kiriş kurulup geçilme süresi; turboda %40 kısa.
pub const CROSS_TIME: f32 = 2.2;
pub const TURBO_FACTOR: f32 = 0.6;
/// Yanlış kirişte kaybedilen süre.
pub const PENALTY_TIME: f32 = 1.5;
/// Yeni uçuruma gelme.
pub const APPROACH_TIME: f32 = 0.7;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    Fits,
    Short,
    Long,
}

pub fn outcome(chosen: Len, answer: Len) -> Outcome {
    match chosen.sq.cmp(&answer.sq) {
        std::cmp::Ordering::Equal => Outcome::Fits,
        std::cmp::Ordering::Less => Outcome::Short,
        std::cmp::Ordering::Greater => Outcome::Long,
    }
}

/// Bir uçurumun yarı içindeki geometrisi.
#[derive(Clone, Copy, Debug)]
pub struct Geom {
    pub kind: Kind,
    /// Sol yakanın kenarı (kirişin başladığı yer).
    pub a: V2,
    /// Dik açının köşesi.
    pub b: V2,
    /// Üçüncü köşe: rampada yüksek yakanın kenarı, tabliyede çapraz desteğin dibi.
    pub c: V2,
    /// metre → piksel
    pub scale: f32,
    /// Sol ve sağ yakanın üst yüzeyi (y).
    pub left_top: f32,
    pub right_top: f32,
}

impl Geom {
    pub fn new(q: &Question) -> Geom {
        let (a, b) = (q.a.value(), q.b.value());
        match q.kind {
            Kind::Ramp => {
                let base = 610.0;
                let scale = (460.0 / a).min(330.0 / b);
                let pa = v2(170.0, base);
                let pb = v2(pa.x + a * scale, base);
                let pc = v2(pb.x, base - b * scale);
                Geom { kind: q.kind, a: pa, b: pb, c: pc, scale, left_top: base, right_top: pc.y }
            }
            Kind::Deck => {
                let top = 440.0;
                let scale = (460.0 / a).min(290.0 / b);
                let pa = v2(170.0, top);
                let pb = v2(pa.x + a * scale, top);
                let pc = v2(pb.x, top + b * scale);
                Geom { kind: q.kind, a: pa, b: pb, c: pc, scale, left_top: top, right_top: top }
            }
        }
    }

    /// Kirişin doğru konumu: başlangıç ve bitiş.
    pub fn beam_span(&self) -> (V2, V2) {
        match self.kind {
            Kind::Ramp => (self.a, self.c),
            Kind::Deck => (self.a, self.b),
        }
    }

    /// Aracın uçurum başında beklediği yer (alt orta noktası).
    pub fn wait_pos(&self) -> V2 {
        v2(self.a.x - 70.0, self.left_top)
    }

    /// Karşı yakada aracın gideceği son nokta.
    pub fn exit_pos(&self) -> V2 {
        v2(HALF_W - 90.0, self.right_top)
    }
}

/// Bir karelik görünüm.
#[derive(Clone, Debug, Default)]
pub struct Frame {
    /// Aracın alt orta noktası, eğimi (derece) ve görünürlüğü.
    pub car: V2,
    pub car_angle: f32,
    pub car_alpha: f32,
    /// Teker dönüşü (derece).
    pub wheel: f32,
    /// Kiriş parçaları: (baş, son, saydamlık).
    pub beam: Vec<(V2, V2, f32)>,
    /// Kiriş yerine oturdu mu (oyuncu rengiyle parlar).
    pub locked: bool,
    /// Toz/kıvılcım noktaları.
    pub dust: Vec<(V2, f32)>,
}

fn ease(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn lerp(a: V2, b: V2, t: f32) -> V2 {
    a + (b - a) * t
}

fn phase(t: f32, from: f32, to: f32) -> f32 {
    ((t - from) / (to - from)).clamp(0.0, 1.0)
}

/// Aracın bir yol üzerindeki konumu ve eğimi.
fn along(path: &[V2], f: f32) -> (V2, f32) {
    let total: f32 = path.windows(2).map(|w| w[0].dist(w[1])).sum();
    let mut d = f.clamp(0.0, 1.0) * total;
    for w in path.windows(2) {
        let l = w[0].dist(w[1]);
        if d <= l || l == 0.0 {
            let k = if l > 0.0 { d / l } else { 0.0 };
            return (lerp(w[0], w[1], k), (w[1] - w[0]).deg());
        }
        d -= l;
    }
    let n = path.len();
    (path[n - 1], (path[n - 1] - path[n - 2]).deg())
}

/// Kiriş yukarıdan sallanarak iner: `k` 0 → 1.
fn dropping_beam(start: V2, dir: V2, len: f32, k: f32) -> (V2, V2) {
    let ang = (1.0 - ease(k)) * -40.0;
    let lift = (1.0 - ease(k)) * 120.0;
    let s = start + v2(0.0, -lift);
    (s, s + dir.rotate(ang) * len)
}

/// Yeni uçuruma soldan gelme.
pub fn approach(g: &Geom, t: f32) -> Frame {
    let k = ease(t / APPROACH_TIME);
    let from = v2(-60.0, g.left_top);
    let car = lerp(from, g.wait_pos(), k);
    Frame { car, car_alpha: (t / 0.2).min(1.0), wheel: car.x * 2.0, ..Default::default() }
}

/// Bekleme: araç uçurum başında, motor hafif titrer.
pub fn waiting(g: &Geom, time: f32) -> Frame {
    let car = g.wait_pos() + v2(0.0, (time * 30.0).sin() * 0.8);
    Frame { car, car_alpha: 1.0, wheel: g.wait_pos().x * 2.0, ..Default::default() }
}

/// Doğru kiriş: iner, kilitlenir, araç hızlanarak geçer ve sağdan çıkar.
pub fn crossing(g: &Geom, t: f32, dur: f32) -> Frame {
    let u = t / dur;
    let (s, e) = g.beam_span();
    let dir = (e - s).norm();
    let len = s.dist(e);
    let kb = phase(u, 0.0, 0.22);
    let (b0, b1) = dropping_beam(s, dir, len, kb);
    let path = [g.wait_pos(), s, e, g.exit_pos()];
    // hızlanarak (ivmeli) ilerle
    let m = phase(u, 0.25, 0.92);
    let (car, ang) = along(&path, m.powf(1.6));
    let alpha = 1.0 - phase(u, 0.86, 1.0);
    let mut dust = Vec::new();
    if (0.2..0.3).contains(&u) {
        for i in 0..6 {
            let k = i as f32 / 5.0;
            dust.push((lerp(s, e, k) + v2(0.0, -6.0), (0.3 - u) * 10.0));
        }
    }
    let wheel = path[0].dist(car) * 2.2;
    Frame { car, car_angle: ang, car_alpha: alpha, wheel, beam: vec![(b0, b1, 1.0)], locked: kb >= 1.0, dust }
}

/// Yanlış kiriş (PENALTY_TIME): kısa kiriş yetişmez ve düşer, araç kayıp geri
/// çekilir; uzun kiriş sığmaz, bükülüp kırılır ve parçaları uçuruma düşer.
pub fn failing(g: &Geom, chosen: Len, out: Outcome, t: f32) -> Frame {
    let u = t / PENALTY_TIME;
    let (s, e) = g.beam_span();
    let dir = (e - s).norm();
    let true_len = s.dist(e);
    let len = (chosen.value() * g.scale).clamp(30.0, true_len * 1.45);
    let wait = g.wait_pos();
    let kb = phase(u, 0.0, 0.2);
    let mut f = Frame { car: wait, car_alpha: 1.0, wheel: wait.x * 2.0, ..Default::default() };
    match out {
        Outcome::Short => {
            // 1) kiriş iner, 2) araç kirişe çıkar, 3) ucu boşta kalan kiriş
            // eğilir, araç kayarak geri çekilir, 4) kiriş uçuruma düşer
            let (b0, b1) = dropping_beam(s, dir, len, kb);
            let drive = ease(phase(u, 0.22, 0.42));
            let sag = ease(phase(u, 0.42, 0.55));
            let back = ease(phase(u, 0.5, 0.78));
            let fall = phase(u, 0.72, 1.0);
            let ang = sag * 16.0 + ease(fall) * 60.0;
            let drop = v2(0.0, fall * fall * 420.0);
            let bdir = dir.rotate(ang);
            if kb < 1.0 {
                f.beam.push((b0, b1, 1.0));
            } else {
                f.beam.push((s + drop, s + bdir * len + drop, 1.0 - phase(u, 0.85, 1.0)));
            }
            // araç yolu: yakadan kiriş başına, sonra kiriş üstünde 0,35 boy
            let ground = wait.dist(s);
            let d = (ground + len * 0.35) * drive * (1.0 - back);
            if d <= ground {
                f.car = lerp(wait, s, d / ground.max(1.0));
                f.car_angle = 0.0;
            } else {
                f.car = s + bdir * (d - ground);
                f.car_angle = bdir.deg();
            }
            f.wheel = d * 2.2;
            if (0.42..0.6).contains(&u) {
                f.dust.push((s + bdir * len, 1.0 - phase(u, 0.42, 0.6)));
            }
        }
        Outcome::Long => {
            // 1) uzun kiriş havada iner, 2) iki yakanın arasına sığmaz: uçları
            // yaklaştıkça ortası yukarı bükülür, 3) ortadan kırılır, parçalar düşer
            let up = -dir.perp();
            if kb < 1.0 {
                let (b0, b1) = dropping_beam(s, dir, len, kb);
                f.beam.push((b0, b1, 1.0));
            } else {
                let bend = ease(phase(u, 0.2, 0.5));
                let chord = len + (true_len - len) * bend;
                let h = ((len * 0.5).powi(2) - (chord * 0.5).powi(2)).max(0.0).sqrt().min(true_len * 0.2);
                let mid = s + dir * (chord * 0.5) + up * h;
                let end = s + dir * chord;
                let brk = phase(u, 0.5, 1.0);
                let g2 = v2(0.0, brk * brk * 520.0);
                let a = 1.0 - phase(u, 0.8, 1.0);
                let spread = dir * (brk * 70.0);
                let p1 = mid.rotate_about(s, brk * 35.0) + g2 - spread;
                let p2 = mid.rotate_about(end, -brk * 35.0) + g2 + spread;
                f.beam.push((s + g2 - spread, p1, a));
                f.beam.push((p2, end + g2 + spread, a));
                if (0.48..0.66).contains(&u) {
                    let k = 1.0 - phase(u, 0.48, 0.66);
                    for i in 0..8 {
                        let ang = i as f32 * 45.0;
                        f.dust.push((mid + V2::from_deg(ang) * (12.0 + (1.0 - k) * 40.0), k));
                    }
                }
            }
            // araç sarsılır
            f.car = wait + v2(((u * 60.0).sin() * 3.0) * (1.0 - u), 0.0);
        }
        Outcome::Fits => {}
    }
    f
}

trait RotateAbout {
    fn rotate_about(self, pivot: V2, deg: f32) -> V2;
}

impl RotateAbout for V2 {
    fn rotate_about(self, pivot: V2, deg: f32) -> V2 {
        pivot + (self - pivot).rotate(deg)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pythagoras::{Difficulty, Kind};

    fn q(kind: Kind, a: u32, b: u32, c: u32) -> Question {
        let o = [Len::int(c), Len::int(c + 1), Len::int(c - 1), Len::int(a + b)];
        Question { kind, a: Len::int(a), b: Len::int(b), c: Len::int(c), options: [o, o] }
    }

    #[test]
    fn sonuc_karsilastirma() {
        assert_eq!(outcome(Len::int(10), Len::int(10)), Outcome::Fits);
        assert_eq!(outcome(Len::from_sq(13), Len::int(4)), Outcome::Short);
        assert_eq!(outcome(Len::int(5), Len::from_sq(13)), Outcome::Long);
    }

    #[test]
    fn ucgen_gercek_oranda_ve_yariya_sigar() {
        let mut rng = fastrand::Rng::with_seed(3);
        for d in Difficulty::ALL {
            for _ in 0..300 {
                let qq = crate::pythagoras::question(d, &mut rng);
                let g = Geom::new(&qq);
                for p in [g.a, g.b, g.c] {
                    assert!(p.x >= 0.0 && p.x <= HALF_W - 150.0, "{p:?}");
                    assert!(p.y >= SCENE_TOP + 60.0 && p.y <= SCENE_BOTTOM - 10.0, "{p:?}");
                }
                // ölçek oranı korur
                let ab = g.a.dist(g.b) / g.scale;
                let bc = g.b.dist(g.c) / g.scale;
                assert!((ab - qq.a.value()).abs() < 1e-2 && (bc - qq.b.value()).abs() < 1e-2);
                let (s, e) = g.beam_span();
                assert!((s.dist(e) / g.scale - qq.answer().value()).abs() < 1e-2);
            }
        }
    }

    #[test]
    fn dogru_kiris_gecilir() {
        let g = Geom::new(&q(Kind::Ramp, 6, 8, 10));
        let f0 = crossing(&g, 0.0, CROSS_TIME);
        assert!(!f0.locked);
        let mid = crossing(&g, CROSS_TIME * 0.5, CROSS_TIME);
        assert!(mid.locked);
        let (s, e) = g.beam_span();
        assert!((mid.beam[0].0.dist(s)) < 1.0 && (mid.beam[0].1.dist(e)) < 1.0);
        let end = crossing(&g, CROSS_TIME, CROSS_TIME);
        assert!(end.car.dist(g.exit_pos()) < 1.0 && end.car_alpha < 0.01);
    }

    #[test]
    fn kisa_ve_uzun_kiris() {
        let g = Geom::new(&q(Kind::Deck, 6, 8, 10));
        let short = failing(&g, Len::int(4), Outcome::Short, PENALTY_TIME * 0.25);
        let (s, e) = g.beam_span();
        assert!(short.beam[0].1.dist(e) > 30.0, "kısa kiriş karşıya yetişmez");
        let back = failing(&g, Len::int(4), Outcome::Short, PENALTY_TIME);
        assert!(back.car.dist(g.wait_pos()) < 1.0, "araç geri çekilir");
        let long = failing(&g, Len::int(14), Outcome::Long, PENALTY_TIME * 0.8);
        assert_eq!(long.beam.len(), 2, "uzun kiriş ikiye kırılır");
        let _ = s;
    }
}
