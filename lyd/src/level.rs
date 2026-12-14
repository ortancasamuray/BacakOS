//! Harita ve engel üretici.
//!
//! Oyun 1920×1080'lik sanal düzlemde geçer (üstteki %10 gösterge şeridi).
//! Her bölüm **çözülebilir** üretilir: önce her oyuncu için lazer topundan
//! karşı kristale giden bir yol tasarlanır, aynalar o yolun kırılma
//! noktalarına konur ve çözüm açıları zorluğun açı adımına (15°, 5°, 1°)
//! oturtulur. Engeller bu yollara değmeyecek yerlere yerleştirilir; birkaç
//! engel de "kestirme" (tek yansımalı) yolu kapatmaya çalışır. Sonunda aynalar
//! çözüm açılarına çevrilip iki lazer gerçekten izlenir; ikisi de hedefi
//! vurmazsa bölüm atılır ve yenisi denenir.

use crate::optics::{point_rect_dist, point_segment_dist, segment_rect_dist, trace, v2, Scene, Surface, Trace, V2};

pub const W: f32 = 1920.0;
pub const H: f32 = 1080.0;
/// Üst gösterge şeridi (%10).
pub const HUD_H: f32 = 108.0;
pub const MIRROR_LEN: f32 = 150.0;
/// Aynayı tutma halkasının yarıçapı (parmak buranın içinde inerse ayna tutulur).
pub const HANDLE_R: f32 = 100.0;
pub const CRYSTAL_R: f32 = 34.0;
pub const EMITTER_R: f32 = 36.0;
/// Alt ortadaki AÇI ve MENÜ düğmeleri; buraya ayna konmaz.
pub const BUTTON_ZONE: (V2, V2) = (v2(690.0, H - 96.0), v2(1230.0, H));

/// Aynaların konabileceği bölge: sol yarı 1. oyuncunun, sağ yarı 2. oyuncunun.
/// Tutma halkası orta çizgiyi geçmesin diye ortada boşluk bırakılır.
const ZONE_X: [(f32, f32); 2] = [(270.0, 845.0), (1075.0, 1650.0)];
const ZONE_Y: (f32, f32) = (HUD_H + 115.0, H - 115.0);
const CRYSTAL_X: [f32; 2] = [150.0, W - 150.0];
const EMITTER_X: [f32; 2] = [58.0, W - 58.0];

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
            Difficulty::Kolay => "Temel açılar",
            Difficulty::Orta => "Dar ve geniş açılar",
            Difficulty::Usta => "Serbest açı ve normal",
        }
    }

    pub fn description(self) -> [&'static str; 2] {
        match self {
            Difficulty::Kolay => ["Aynalar 15°'lik adımlarla", "döner; tek yansıma"],
            Difficulty::Orta => ["5°'lik adımlar; engellerin", "ardından 2 yansıma"],
            Difficulty::Usta => ["1° hassasiyet, hareketli", "engeller, yüzey normali"],
        }
    }

    /// Aynanın kilitlendiği açı adımı (derece).
    pub fn step(self) -> f32 {
        match self {
            Difficulty::Kolay => 15.0,
            Difficulty::Orta => 5.0,
            Difficulty::Usta => 1.0,
        }
    }

    fn bounces(self, rng: &mut fastrand::Rng) -> usize {
        match self {
            Difficulty::Kolay => 1,
            Difficulty::Orta => 2,
            Difficulty::Usta => 2 + rng.usize(0..2),
        }
    }

    /// (sabit engel, hareketli engel)
    fn walls(self) -> (usize, usize) {
        match self {
            Difficulty::Kolay => (2, 0),
            Difficulty::Orta => (4, 0),
            Difficulty::Usta => (3, 2),
        }
    }

    /// Usta'da yüzey normali ve açılar her zaman çizilir.
    pub fn normals_always(self) -> bool {
        self == Difficulty::Usta
    }
}

/// Açıyı `step` adımına oturtup [0, 180) aralığına getirir.
pub fn snap(deg: f32, step: f32) -> f32 {
    let a = (deg / step).round() * step;
    let a = a.rem_euclid(180.0);
    if a >= 179.999 {
        0.0
    } else {
        a
    }
}

/// Ekranda gösterilen açı: matematikteki gibi saat yönünün tersine, 0–179°.
pub fn shown_angle(deg: f32) -> u32 {
    ((-deg).rem_euclid(180.0).round() as u32) % 180
}

/// İki doğru açısı arasındaki fark (mod 180), 0–90°.
pub fn line_angle_diff(a: f32, b: f32) -> f32 {
    let d = (a - b).rem_euclid(180.0);
    d.min(180.0 - d)
}

#[derive(Clone, Debug)]
pub struct Mirror {
    pub owner: usize,
    pub center: V2,
    /// Aynanın doğrultusu, ekran koordinatında derece (0–180).
    pub angle: f32,
    /// Tasarlanan çözüm açısı.
    pub solution: f32,
}

impl Mirror {
    pub fn ends(&self) -> (V2, V2) {
        let h = V2::from_deg(self.angle) * (MIRROR_LEN / 2.0);
        (self.center - h, self.center + h)
    }
}

#[derive(Clone, Debug)]
pub struct Wall {
    pub center: V2,
    pub half: V2,
    /// Salınım genliği (0 ise sabit).
    pub swing: V2,
    pub speed: f32,
    pub phase: f32,
}

impl Wall {
    pub fn moving(&self) -> bool {
        self.swing.len() > 0.0
    }
    pub fn center_at(&self, t: f32) -> V2 {
        self.center + self.swing * (t * self.speed + self.phase).sin()
    }
    pub fn rect_at(&self, t: f32) -> (V2, V2) {
        let c = self.center_at(t);
        (c - self.half, c + self.half)
    }
}

#[derive(Clone, Debug)]
pub struct Level {
    /// Lazer topları: (konum, atış yönü).
    pub emitters: [(V2, V2); 2],
    /// `crystals[p]`: p. oyuncunun kristali; rakibin hedefi.
    pub crystals: [V2; 2],
    pub mirrors: Vec<Mirror>,
    pub walls: Vec<Wall>,
    /// Tasarlanan çözümdeki yansıma sayısı (oyuncu başına).
    pub bounces: [usize; 2],
}

impl Level {
    pub fn muzzle(&self, p: usize) -> V2 {
        let (pos, dir) = self.emitters[p];
        pos + dir * (EMITTER_R + 4.0)
    }

    pub fn scene(&self, t: f32) -> Scene {
        let mut s = Scene { min: v2(0.0, HUD_H), max: v2(W, H), ..Default::default() };
        s.mirrors = self.mirrors.iter().map(Mirror::ends).collect();
        for w in &self.walls {
            let (min, max) = w.rect_at(t);
            s.walls.extend(crate::optics::rect_edges(min, max));
        }
        s.crystals = self.crystals.iter().map(|&c| (c, CRYSTAL_R)).collect();
        s.emitters = self.emitters.iter().map(|&(c, _)| (c, EMITTER_R)).collect();
        s
    }

    /// İki lazerin `t` anındaki yolu.
    pub fn trace_both(&self, t: f32) -> [Trace; 2] {
        let s = self.scene(t);
        [0, 1].map(|p| trace(&s, self.muzzle(p), self.emitters[p].1))
    }

    /// p. oyuncunun lazeri rakip kristalde mi?
    pub fn on_target(tr: &Trace, p: usize) -> bool {
        tr.end == Some(Surface::Crystal(1 - p))
    }

    pub fn generate(d: Difficulty, rng: &mut fastrand::Rng) -> Level {
        for _ in 0..20_000 {
            if let Some(l) = try_generate(d, rng) {
                return l;
            }
        }
        // Buraya düşülmesi beklenmez (testler her zorlukta binlerce bölüm üretir).
        if d != Difficulty::Kolay {
            return Level::generate(Difficulty::Kolay, rng);
        }
        panic!("bölüm üretilemedi");
    }
}

struct Path {
    emitter: V2,
    points: Vec<V2>,
    mirrors: Vec<(V2, f32)>,
    target: V2,
}

fn in_zone(p: usize, c: V2) -> bool {
    let (x0, x1) = ZONE_X[p];
    (x0..=x1).contains(&c.x) && (ZONE_Y.0..=ZONE_Y.1).contains(&c.y)
}

fn rand_range(rng: &mut fastrand::Rng, a: f32, b: f32) -> f32 {
    a + rng.f32() * (b - a)
}

/// p. oyuncu için lazer topundan rakip kristale yol tasarlar.
fn design_path(p: usize, d: Difficulty, rng: &mut fastrand::Rng) -> Option<Path> {
    let dir0 = if p == 0 { v2(1.0, 0.0) } else { v2(-1.0, 0.0) };
    let emitter = v2(EMITTER_X[p], rand_range(rng, ZONE_Y.0 + 10.0, ZONE_Y.1 - 10.0));
    let mut o = emitter + dir0 * (EMITTER_R + 4.0);
    let mut dir = dir0;
    let mut points = vec![o];
    let mut mirrors = Vec::new();
    let n = d.bounces(rng);
    let toward = if p == 0 { 1.0 } else { -1.0 };
    for k in 0..n {
        let mut c = None;
        for _ in 0..30 {
            let cand = o + dir * rand_range(rng, 130.0, 1400.0);
            if in_zone(p, cand) {
                c = Some(cand);
                break;
            }
        }
        let c = c?;
        let last = k == n - 1;
        let alpha = dir.deg();
        let mut chosen = None;
        for _ in 0..40 {
            let theta = snap(rand_range(rng, 0.0, 180.0), d.step());
            let incidence = 90.0 - line_angle_diff(theta, alpha);
            if !(12.0..=75.0).contains(&incidence) {
                continue;
            }
            let nd = V2::from_deg(2.0 * theta - alpha);
            let ok = if last { nd.x * toward >= 0.35 } else { nd.y.abs() >= 0.35 };
            if ok {
                chosen = Some((theta, nd));
                break;
            }
        }
        let (theta, nd) = chosen?;
        mirrors.push((c, theta));
        points.push(c);
        o = c;
        dir = nd;
    }
    let cx = CRYSTAL_X[1 - p];
    let t = (cx - o.x) / dir.x;
    if t.is_nan() || t <= 0.0 {
        return None;
    }
    let target = o + dir * t;
    if !(HUD_H + 80.0..=H - 80.0).contains(&target.y) {
        return None;
    }
    points.push(target);
    Some(Path { emitter, points, mirrors, target })
}

fn wall_ok(w: &Wall, others: &[Wall], paths: &[&Path; 2], mirrors: &[Mirror], fixed: &[V2]) -> bool {
    let samples: Vec<f32> = if w.moving() { (0..16).map(|i| i as f32 * 0.4).collect() } else { vec![0.0] };
    for &t in &samples {
        let (min, max) = w.rect_at(t);
        if min.x < 220.0 || max.x > W - 220.0 || min.y < HUD_H + 20.0 || max.y > H - 20.0 {
            return false;
        }
        for path in paths {
            for seg in path.points.windows(2) {
                if segment_rect_dist(seg[0], seg[1], min, max) < 28.0 {
                    return false;
                }
            }
        }
        if mirrors.iter().any(|m| point_rect_dist(m.center, min, max) < MIRROR_LEN / 2.0 + 22.0) {
            return false;
        }
        if fixed.iter().any(|&c| point_rect_dist(c, min, max) < 70.0) {
            return false;
        }
        let (bmin, bmax) = BUTTON_ZONE;
        if max.x > bmin.x && min.x < bmax.x && max.y > bmin.y {
            return false;
        }
        for o in others {
            let (omin, omax) = o.rect_at(t);
            if max.x + 24.0 > omin.x && min.x - 24.0 < omax.x && max.y + 24.0 > omin.y && min.y - 24.0 < omax.y {
                return false;
            }
        }
    }
    true
}

fn random_wall(rng: &mut fastrand::Rng, moving: bool) -> Wall {
    let vertical = rng.bool();
    let (long, thick) = (rand_range(rng, 60.0, 130.0), rand_range(rng, 14.0, 22.0));
    let half = if vertical { v2(thick, long) } else { v2(long, thick) };
    let center = v2(rand_range(rng, 300.0, W - 300.0), rand_range(rng, HUD_H + 120.0, H - 120.0));
    let swing = if moving {
        let a = rand_range(rng, 60.0, 120.0);
        if rng.bool() {
            v2(0.0, a)
        } else {
            v2(a, 0.0)
        }
    } else {
        v2(0.0, 0.0)
    };
    Wall { center, half, swing, speed: rand_range(rng, 0.6, 1.1), phase: rand_range(rng, 0.0, std::f32::consts::TAU) }
}

fn try_generate(d: Difficulty, rng: &mut fastrand::Rng) -> Option<Level> {
    let a = design_path(0, d, rng)?;
    let b = design_path(1, d, rng)?;
    let paths = [&a, &b];
    let mut mirrors: Vec<Mirror> = Vec::new();
    for (p, path) in paths.iter().enumerate() {
        for &(center, solution) in &path.mirrors {
            mirrors.push(Mirror { owner: p, center, angle: solution, solution });
        }
    }
    // Tutma halkaları çakışmasın, düğmelere taşmasın.
    for (i, m) in mirrors.iter().enumerate() {
        if mirrors[i + 1..].iter().any(|o| o.center.dist(m.center) < 2.0 * HANDLE_R + 12.0) {
            return None;
        }
        if point_rect_dist(m.center, BUTTON_ZONE.0, BUTTON_ZONE.1) < HANDLE_R + 6.0 {
            return None;
        }
    }
    let emitters = [(a.emitter, v2(1.0, 0.0)), (b.emitter, v2(-1.0, 0.0))];
    let crystals = [b.target, a.target];
    // Yollar başka aynaya, topa ya da kristale değmesin.
    for (p, path) in paths.iter().enumerate() {
        let own: Vec<V2> = path.mirrors.iter().map(|m| m.0).collect();
        for seg in path.points.windows(2) {
            for m in &mirrors {
                if own.contains(&m.center) && (m.center == seg[0] || m.center == seg[1]) {
                    continue;
                }
                if point_segment_dist(m.center, seg[0], seg[1]) < MIRROR_LEN / 2.0 + 18.0 {
                    return None;
                }
            }
            for (q, &(e, _)) in emitters.iter().enumerate() {
                if q != p && point_segment_dist(e, seg[0], seg[1]) < EMITTER_R + 14.0 {
                    return None;
                }
            }
            if point_segment_dist(crystals[p], seg[0], seg[1]) < CRYSTAL_R + 14.0 {
                return None;
            }
        }
        // Kendi topunun önüne kendi kristali gelmesin.
        if point_segment_dist(crystals[p], path.points[0], path.points[1]) < CRYSTAL_R + 14.0 {
            return None;
        }
    }

    // Engeller
    let fixed: Vec<V2> = emitters.iter().map(|e| e.0).chain(crystals).collect();
    let (n_fixed, n_moving) = d.walls();
    let mut walls: Vec<Wall> = Vec::new();
    // Önce kestirme yolu (ilk aynadan doğrudan hedefe) kapatmayı dene.
    if d != Difficulty::Kolay {
        for (p, path) in paths.iter().enumerate() {
            let (m0, target) = (path.mirrors[0].0, crystals[1 - p]);
            for k in 0..12 {
                let c = m0 + (target - m0) * (0.3 + 0.04 * k as f32);
                let horizontal = (target - m0).x.abs() > (target - m0).y.abs();
                let half = if horizontal { v2(16.0, rand_range(rng, 70.0, 120.0)) } else { v2(rand_range(rng, 70.0, 120.0), 16.0) };
                let w = Wall { center: c, half, swing: v2(0.0, 0.0), speed: 0.0, phase: 0.0 };
                if wall_ok(&w, &walls, &paths, &mirrors, &fixed) {
                    walls.push(w);
                    break;
                }
            }
        }
    }
    let mut tries = 0;
    while walls.iter().filter(|w| !w.moving()).count() < n_fixed && tries < 150 {
        tries += 1;
        let w = random_wall(rng, false);
        if wall_ok(&w, &walls, &paths, &mirrors, &fixed) {
            walls.push(w);
        }
    }
    if walls.len() < n_fixed {
        return None;
    }
    tries = 0;
    while walls.iter().filter(|w| w.moving()).count() < n_moving && tries < 300 {
        tries += 1;
        let w = random_wall(rng, true);
        if wall_ok(&w, &walls, &paths, &mirrors, &fixed) {
            walls.push(w);
        }
    }
    if walls.iter().filter(|w| w.moving()).count() < n_moving.min(1) {
        return None;
    }

    let mut level = Level { emitters, crystals, mirrors, walls, bounces: [a.mirrors.len(), b.mirrors.len()] };
    // Çözüm doğrulaması: aynalar çözüm açısındayken iki lazer de hedefte.
    for t in [0.0, 0.9, 2.1, 3.3, 4.6, 5.8] {
        let tr = level.trace_both(t);
        for p in 0..2 {
            if !Level::on_target(&tr[p], p) || tr[p].bounces.len() != level.bounces[p] {
                return None;
            }
        }
    }
    // Başlangıç açıları çözümden uzak; başlangıçta kimse hedefte değil.
    for m in &mut level.mirrors {
        loop {
            let a = snap(rand_range(rng, 0.0, 180.0), d.step());
            if line_angle_diff(a, m.solution) >= 25.0 {
                m.angle = a;
                break;
            }
        }
    }
    let tr = level.trace_both(0.0);
    if (0..2).any(|p| Level::on_target(&tr[p], p)) {
        return None;
    }
    Some(level)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn aci_oturtma() {
        assert_eq!(snap(44.0, 15.0), 45.0);
        assert_eq!(snap(179.0, 5.0), 0.0);
        assert_eq!(snap(-30.0, 15.0), 150.0);
        assert_eq!(snap(33.4, 1.0), 33.0);
        assert_eq!(shown_angle(-45.0), 45);
        assert_eq!(shown_angle(45.0), 135);
        assert_eq!(line_angle_diff(170.0, 10.0), 20.0);
    }

    #[test]
    fn her_bolum_cozulebilir() {
        for d in Difficulty::ALL {
            let mut rng = fastrand::Rng::with_seed(11);
            for _ in 0..150 {
                let mut l = Level::generate(d, &mut rng);
                assert!(l.mirrors.iter().all(|m| m.angle == snap(m.angle, d.step())));
                assert!(l.mirrors.iter().all(|m| m.solution == snap(m.solution, d.step())), "{d:?}");
                let tr = l.trace_both(0.0);
                assert!(!Level::on_target(&tr[0], 0) && !Level::on_target(&tr[1], 1));
                for m in &mut l.mirrors {
                    m.angle = m.solution;
                }
                let tr = l.trace_both(1.7);
                assert!(Level::on_target(&tr[0], 0) && Level::on_target(&tr[1], 1), "{d:?}");
                // aynalar kendi yarısında
                for m in &l.mirrors {
                    if m.owner == 0 {
                        assert!(m.center.x + HANDLE_R < W / 2.0);
                    } else {
                        assert!(m.center.x - HANDLE_R > W / 2.0);
                    }
                }
            }
        }
    }

    #[test]
    fn zorluga_gore_yansima_ve_engel() {
        let mut rng = fastrand::Rng::with_seed(3);
        let k = Level::generate(Difficulty::Kolay, &mut rng);
        assert_eq!(k.bounces, [1, 1]);
        let o = Level::generate(Difficulty::Orta, &mut rng);
        assert_eq!(o.bounces, [2, 2]);
        assert!(o.walls.len() >= 4);
        let u = Level::generate(Difficulty::Usta, &mut rng);
        assert!(u.walls.iter().any(Wall::moving));
    }
}
