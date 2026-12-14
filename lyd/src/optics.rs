//! 2B ışın izleme: ışın–doğru parçası kesişimi, yansıma ve lazer yolu.
//!
//! Işın `o + t·d` (t > 0), doğru parçası `a + u·e` (e = b − a, 0 ≤ u ≤ 1).
//! İkisi eşitlenip iki boyutlu çapraz çarpımla (`×`) çözülür:
//!
//! ```text
//!   t = ((a − o) × e) / (d × e)      u = ((a − o) × d) / (d × e)
//! ```
//!
//! `d × e = 0` ise ışın parçaya paraleldir, kesişme yoktur.
//! Yansıma, birim yüzey normali `n` için `r = d − 2(d·n)n`; bu, gelme açısının
//! yansıma açısına eşit olmasının vektör biçimidir.

use std::ops::{Add, Mul, Neg, Sub};

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct V2 {
    pub x: f32,
    pub y: f32,
}

pub const fn v2(x: f32, y: f32) -> V2 {
    V2 { x, y }
}

impl V2 {
    pub fn dot(self, o: V2) -> f32 {
        self.x * o.x + self.y * o.y
    }
    /// İki boyutlu çapraz çarpım (z bileşeni).
    pub fn cross(self, o: V2) -> f32 {
        self.x * o.y - self.y * o.x
    }
    pub fn len(self) -> f32 {
        self.dot(self).sqrt()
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
    /// Ekran koordinatında (y aşağı) açıdan birim vektör.
    pub fn from_deg(deg: f32) -> V2 {
        let r = deg.to_radians();
        v2(r.cos(), r.sin())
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

/// Işının yansıdığı yüzeyde kendini yeniden kesmemesi için en küçük adım.
pub const EPS: f32 = 1e-3;

/// `o + t·d` ışınının `a–b` parçasını kestiği yer: `(t, u)`.
pub fn ray_segment(o: V2, d: V2, a: V2, b: V2) -> Option<(f32, f32)> {
    let e = b - a;
    let den = d.cross(e);
    if den.abs() < 1e-9 {
        return None;
    }
    let w = a - o;
    let t = w.cross(e) / den;
    let u = w.cross(d) / den;
    (t > EPS && (0.0..=1.0).contains(&u)).then_some((t, u))
}

/// Birim `d` yönlü ışının `c` merkezli `r` yarıçaplı çembere ilk değdiği `t`.
pub fn ray_circle(o: V2, d: V2, c: V2, r: f32) -> Option<f32> {
    let oc = o - c;
    let b = oc.dot(d);
    let k = oc.dot(oc) - r * r;
    let disc = b * b - k;
    if disc < 0.0 {
        return None;
    }
    let t = -b - disc.sqrt();
    (t > EPS).then_some(t)
}

/// `d` yönünü birim normal `n`e göre yansıtır: `r = d − 2(d·n)n`.
pub fn reflect(d: V2, n: V2) -> V2 {
    d - n * (2.0 * d.dot(n))
}

pub fn point_segment_dist(p: V2, a: V2, b: V2) -> f32 {
    let e = b - a;
    let l2 = e.dot(e);
    let t = if l2 > 1e-9 { ((p - a).dot(e) / l2).clamp(0.0, 1.0) } else { 0.0 };
    p.dist(a + e * t)
}

pub fn segments_intersect(a: V2, b: V2, c: V2, d: V2) -> bool {
    let r = b - a;
    let s = d - c;
    let den = r.cross(s);
    if den.abs() < 1e-9 {
        return false;
    }
    let t = (c - a).cross(s) / den;
    let u = (c - a).cross(r) / den;
    (0.0..=1.0).contains(&t) && (0.0..=1.0).contains(&u)
}

pub fn segment_segment_dist(a: V2, b: V2, c: V2, d: V2) -> f32 {
    if segments_intersect(a, b, c, d) {
        return 0.0;
    }
    point_segment_dist(a, c, d)
        .min(point_segment_dist(b, c, d))
        .min(point_segment_dist(c, a, b))
        .min(point_segment_dist(d, a, b))
}

pub fn point_rect_dist(p: V2, min: V2, max: V2) -> f32 {
    let dx = (min.x - p.x).max(0.0).max(p.x - max.x);
    let dy = (min.y - p.y).max(0.0).max(p.y - max.y);
    (dx * dx + dy * dy).sqrt()
}

pub fn rect_edges(min: V2, max: V2) -> [(V2, V2); 4] {
    let (a, b, c, d) = (min, v2(max.x, min.y), max, v2(min.x, max.y));
    [(a, b), (b, c), (c, d), (d, a)]
}

pub fn segment_rect_dist(a: V2, b: V2, min: V2, max: V2) -> f32 {
    if point_rect_dist(a, min, max) == 0.0 || point_rect_dist(b, min, max) == 0.0 {
        return 0.0;
    }
    rect_edges(min, max).iter().map(|&(c, d)| segment_segment_dist(a, b, c, d)).fold(f32::INFINITY, f32::min)
}

// ───────────────────────── lazer yolu ─────────────────────────

/// Işının durduğu ya da yansıdığı yüzey.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Surface {
    Mirror(usize),
    Wall,
    /// Oyuncunun kristali (indis kristalin sahibi).
    Crystal(usize),
    Emitter(usize),
    Border,
}

/// Bir aynadaki yansıma.
#[derive(Clone, Copy, Debug)]
pub struct Bounce {
    pub point: V2,
    /// Gelen ışına bakan birim yüzey normali.
    pub normal: V2,
    pub dir_in: V2,
    pub dir_out: V2,
    /// Gelme açısı (normal ile), derece. Yansıma açısı buna eşittir.
    pub incidence: f32,
}

#[derive(Clone, Debug, Default)]
pub struct Trace {
    pub points: Vec<V2>,
    pub bounces: Vec<Bounce>,
    pub end: Option<Surface>,
}

/// Işının çarpabileceği her şey.
#[derive(Clone, Debug, Default)]
pub struct Scene {
    pub mirrors: Vec<(V2, V2)>,
    pub walls: Vec<(V2, V2)>,
    pub crystals: Vec<(V2, f32)>,
    pub emitters: Vec<(V2, f32)>,
    pub min: V2,
    pub max: V2,
}

/// Bir lazerde en çok yansıma sayısı (oyun dengesi ve başarım için).
pub const MAX_BOUNCES: usize = 6;

fn exit_t(o: V2, d: V2, min: V2, max: V2) -> f32 {
    let mut t = f32::INFINITY;
    if d.x > 1e-9 {
        t = t.min((max.x - o.x) / d.x);
    } else if d.x < -1e-9 {
        t = t.min((min.x - o.x) / d.x);
    }
    if d.y > 1e-9 {
        t = t.min((max.y - o.y) / d.y);
    } else if d.y < -1e-9 {
        t = t.min((min.y - o.y) / d.y);
    }
    t.max(0.0)
}

/// `origin`den `dir` yönünde çıkan lazerin yolunu izler.
pub fn trace(scene: &Scene, origin: V2, dir: V2) -> Trace {
    let mut o = origin;
    let mut d = dir.norm();
    let mut out = Trace { points: vec![o], ..Default::default() };
    loop {
        let mut best = exit_t(o, d, scene.min, scene.max);
        let mut hit = Surface::Border;
        let mut seg = None;
        for (i, &(a, b)) in scene.mirrors.iter().enumerate() {
            if let Some((t, _)) = ray_segment(o, d, a, b) {
                if t < best {
                    (best, hit, seg) = (t, Surface::Mirror(i), Some((a, b)));
                }
            }
        }
        for &(a, b) in &scene.walls {
            if let Some((t, _)) = ray_segment(o, d, a, b) {
                if t < best {
                    (best, hit) = (t, Surface::Wall);
                }
            }
        }
        for (i, &(c, r)) in scene.crystals.iter().enumerate() {
            if let Some(t) = ray_circle(o, d, c, r) {
                if t < best {
                    (best, hit) = (t, Surface::Crystal(i));
                }
            }
        }
        for (i, &(c, r)) in scene.emitters.iter().enumerate() {
            if let Some(t) = ray_circle(o, d, c, r) {
                if t < best {
                    (best, hit) = (t, Surface::Emitter(i));
                }
            }
        }
        let p = o + d * best;
        out.points.push(p);
        match (hit, seg) {
            (Surface::Mirror(_), Some((a, b))) if out.bounces.len() < MAX_BOUNCES => {
                let mut n = (b - a).perp().norm();
                if n.dot(d) > 0.0 {
                    n = -n;
                }
                let r = reflect(d, n);
                let incidence = (-d).dot(n).clamp(-1.0, 1.0).acos().to_degrees();
                out.bounces.push(Bounce { point: p, normal: n, dir_in: d, dir_out: r, incidence });
                o = p;
                d = r;
            }
            _ => {
                out.end = Some(hit);
                return out;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: f32, b: f32) -> bool {
        (a - b).abs() < 1e-3
    }

    #[test]
    fn isin_parca_kesisimi() {
        let (t, u) = ray_segment(v2(0.0, 0.0), v2(1.0, 0.0), v2(5.0, -1.0), v2(5.0, 1.0)).unwrap();
        assert!(close(t, 5.0) && close(u, 0.5));
        // arkada kalan parça
        assert!(ray_segment(v2(0.0, 0.0), v2(1.0, 0.0), v2(-5.0, -1.0), v2(-5.0, 1.0)).is_none());
        // paralel
        assert!(ray_segment(v2(0.0, 0.0), v2(1.0, 0.0), v2(1.0, 1.0), v2(5.0, 1.0)).is_none());
        // ucu ıskalayan
        assert!(ray_segment(v2(0.0, 0.0), v2(1.0, 0.0), v2(5.0, 1.0), v2(5.0, 3.0)).is_none());
    }

    #[test]
    fn yansima_45_derece() {
        // Sağa giden ışın, 45° aynadan (normal (-1,-1)/√2) yukarı döner.
        let n = v2(-1.0, 1.0).norm();
        let r = reflect(v2(1.0, 0.0), n);
        assert!(close(r.x, 0.0) && close(r.y, 1.0));
    }

    #[test]
    fn gelme_acisi_yansima_acisina_esit() {
        let mut s = Scene { min: v2(-100.0, -100.0), max: v2(100.0, 100.0), ..Default::default() };
        let m = V2::from_deg(70.0) * 20.0;
        s.mirrors.push((v2(30.0, 0.0) - m, v2(30.0, 0.0) + m));
        let t = trace(&s, v2(0.0, 0.0), v2(1.0, 0.0));
        assert_eq!(t.bounces.len(), 1);
        let b = t.bounces[0];
        let out_angle = b.dir_out.dot(b.normal).clamp(-1.0, 1.0).acos().to_degrees();
        assert!(close(b.incidence, out_angle), "{} {}", b.incidence, out_angle);
        assert!(close(b.incidence, 20.0));
        assert_eq!(t.end, Some(Surface::Border));
    }

    #[test]
    fn yansima_siniri() {
        // İki paralel ayna arasında sekip duran ışın MAX_BOUNCES'ta durur.
        let mut s = Scene { min: v2(-1000.0, -1000.0), max: v2(1000.0, 1000.0), ..Default::default() };
        s.mirrors.push((v2(-10.0, -500.0), v2(-10.0, 500.0)));
        s.mirrors.push((v2(10.0, -500.0), v2(10.0, 500.0)));
        let t = trace(&s, v2(0.0, 0.0), v2(1.0, 0.1));
        assert_eq!(t.bounces.len(), MAX_BOUNCES);
        assert!(matches!(t.end, Some(Surface::Mirror(_))));
    }

    #[test]
    fn kristal_ve_duvar() {
        let mut s = Scene { min: v2(-100.0, -100.0), max: v2(100.0, 100.0), ..Default::default() };
        s.crystals.push((v2(50.0, 0.0), 5.0));
        assert_eq!(trace(&s, v2(0.0, 0.0), v2(1.0, 0.0)).end, Some(Surface::Crystal(0)));
        s.walls.push((v2(20.0, -5.0), v2(20.0, 5.0)));
        let t = trace(&s, v2(0.0, 0.0), v2(1.0, 0.0));
        assert_eq!(t.end, Some(Surface::Wall));
        assert!(close(t.points[1].x, 20.0));
    }

    #[test]
    fn parca_dikdortgen_uzakligi() {
        assert_eq!(segment_rect_dist(v2(-5.0, 0.0), v2(5.0, 0.0), v2(-1.0, -1.0), v2(1.0, 1.0)), 0.0);
        assert!(close(segment_rect_dist(v2(-5.0, 3.0), v2(5.0, 3.0), v2(-1.0, -1.0), v2(1.0, 1.0)), 2.0));
    }
}
