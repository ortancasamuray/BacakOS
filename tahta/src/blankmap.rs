//! Draggable "Dilsiz harita" panel (geography): Türkiye's 81 provinces
//! and the world's countries (Natural Earth, public domain; see
//! `tools/harita/`). Tap a place to see its name, region / continent,
//! plate code, neighbors and the coordinates of the touch; color by the
//! seven regions / continents, names or plate codes, a coordinate grid,
//! zoom to one region (or Türkiye's neighbors), and a "find it on the
//! map" quiz. "Tahtaya bas" stamps the outlines (see `marks.rs`).

use glam::Vec2;

use crate::font_atlas::{FontAtlas, GlyphVertex};
use crate::ink::InkLine;
use crate::marks::{self, push_rich, Anchor, Mark, Style};
use crate::stroke::{push_circle, push_line, push_rect, Vertex};

const HEADER_H: f32 = 36.0;
const PADDING: f32 = 12.0;
const GAP: f32 = 6.0;
const VIEW_W: f32 = 820.0;
const VIEW_H: f32 = 586.0;
const SIDE_W: f32 = 380.0;
const BTN_H: f32 = 44.0;
const STAMP_W: f32 = 900.0;
const STAMP_H: f32 = 560.0;

static TURKIYE_BIN: &[u8] = include_bytes!("../assets/map/turkiye.bin");
static DUNYA_BIN: &[u8] = include_bytes!("../assets/map/dunya.bin");

pub const REGIONS: [&str; 7] = ["Marmara", "Ege", "Akdeniz", "İç Anadolu", "Karadeniz", "Doğu Anadolu", "Güneydoğu Anadolu"];
pub const CONTINENTS: [&str; 6] = ["Avrupa", "Asya", "Afrika", "Kuzey Amerika", "Güney Amerika", "Okyanusya"];
const REGION_COLORS: [[f32; 4]; 7] = [
    [0.55, 0.70, 0.95, 0.75],
    [0.55, 0.85, 0.75, 0.75],
    [0.98, 0.75, 0.45, 0.75],
    [0.95, 0.85, 0.50, 0.75],
    [0.50, 0.80, 0.55, 0.75],
    [0.80, 0.65, 0.95, 0.75],
    [0.95, 0.60, 0.55, 0.75],
];

pub struct Feature {
    pub name: String,
    pub group: usize,
    pub code: u8,
    /// Rings in (longitude, latitude).
    rings: Vec<Vec<Vec2>>,
    /// Fill triangles (outer rings only), lon/lat.
    tris: Vec<[Vec2; 3]>,
    min: Vec2,
    max: Vec2,
    /// A point well inside, for the label.
    label: Vec2,
}

pub struct MapData {
    pub features: Vec<Feature>,
    /// x scale of longitude (cos of the mid latitude for Türkiye).
    kx: f32,
}

fn parse(bytes: &[u8]) -> Option<Vec<(String, usize, u8, Vec<Vec<Vec2>>)>> {
    let mut i = 0usize;
    let mut take = |n: usize| -> Option<&[u8]> {
        let s = bytes.get(i..i + n)?;
        i += n;
        Some(s)
    };
    if take(4)? != b"HRT1" {
        return None;
    }
    let f32_at = |b: &[u8]| f32::from_le_bytes([b[0], b[1], b[2], b[3]]);
    let lon0 = f32_at(take(4)?);
    let lat0 = f32_at(take(4)?);
    let step = f32_at(take(4)?);
    let u16_of = |b: &[u8]| u16::from_le_bytes([b[0], b[1]]) as usize;
    let count = u16_of(take(2)?);
    let mut out = Vec::with_capacity(count);
    for _ in 0..count {
        let len = take(1)?[0] as usize;
        let name = String::from_utf8(take(len)?.to_vec()).ok()?;
        let group = take(1)?[0] as usize;
        let code = take(1)?[0];
        let rings_n = u16_of(take(2)?);
        let mut rings = Vec::with_capacity(rings_n);
        for _ in 0..rings_n {
            let n = u16_of(take(2)?);
            let mut ring = Vec::with_capacity(n);
            for _ in 0..n {
                let b = take(4)?;
                ring.push(Vec2::new(lon0 + u16_of(&b[0..2]) as f32 * step, lat0 + u16_of(&b[2..4]) as f32 * step));
            }
            rings.push(ring);
        }
        out.push((name, group, code, rings));
    }
    Some(out)
}

/// Even–odd point in polygon.
fn in_ring(ring: &[Vec2], p: Vec2) -> bool {
    let mut inside = false;
    let n = ring.len();
    let mut j = n - 1;
    for i in 0..n {
        let (a, b) = (ring[i], ring[j]);
        if (a.y > p.y) != (b.y > p.y) && p.x < (b.x - a.x) * (p.y - a.y) / (b.y - a.y) + a.x {
            inside = !inside;
        }
        j = i;
    }
    inside
}

fn signed_area(ring: &[Vec2]) -> f32 {
    let n = ring.len();
    (0..n).map(|i| ring[i].perp_dot(ring[(i + 1) % n])).sum::<f32>() / 2.0
}

/// Ear clipping of a simple ring (closing point may repeat the first).
fn triangulate(ring: &[Vec2]) -> Vec<[Vec2; 3]> {
    let mut pts: Vec<Vec2> = ring.to_vec();
    if pts.len() > 1 && pts[0] == pts[pts.len() - 1] {
        pts.pop();
    }
    if pts.len() < 3 {
        return Vec::new();
    }
    if signed_area(&pts) < 0.0 {
        pts.reverse();
    }
    let mut idx: Vec<usize> = (0..pts.len()).collect();
    let mut out = Vec::with_capacity(pts.len());
    let mut guard = 0;
    while idx.len() > 3 && guard < 4 * pts.len() + 16 {
        guard += 1;
        let n = idx.len();
        let mut clipped = false;
        for k in 0..n {
            let (ia, ib, ic) = (idx[(k + n - 1) % n], idx[k], idx[(k + 1) % n]);
            let (a, b, c) = (pts[ia], pts[ib], pts[ic]);
            if (b - a).perp_dot(c - b) <= 0.0 {
                continue;
            }
            let blocked = idx.iter().any(|&j| {
                if j == ia || j == ib || j == ic {
                    return false;
                }
                let p = pts[j];
                (b - a).perp_dot(p - a) >= 0.0 && (c - b).perp_dot(p - b) >= 0.0 && (a - c).perp_dot(p - c) >= 0.0
            });
            if !blocked {
                out.push([a, b, c]);
                idx.remove(k);
                clipped = true;
                break;
            }
        }
        if !clipped {
            // Degenerate (self-touching after simplification): clip anyway.
            let (a, b, c) = (pts[idx[0]], pts[idx[1]], pts[idx[2]]);
            out.push([a, b, c]);
            idx.remove(1);
        }
    }
    if idx.len() == 3 {
        out.push([pts[idx[0]], pts[idx[1]], pts[idx[2]]]);
    }
    out
}

fn seg_dist(p: Vec2, a: Vec2, b: Vec2) -> f32 {
    let ab = b - a;
    let t = ((p - a).dot(ab) / ab.length_squared().max(1e-12)).clamp(0.0, 1.0);
    p.distance(a + ab * t)
}

impl MapData {
    pub fn load(bytes: &[u8], kx: f32) -> Self {
        let raw = parse(bytes).unwrap_or_default();
        let features = raw
            .into_iter()
            .map(|(name, group, code, rings)| {
                let mut min = Vec2::splat(f32::INFINITY);
                let mut max = Vec2::splat(f32::NEG_INFINITY);
                for p in rings.iter().flatten() {
                    min = min.min(*p);
                    max = max.max(*p);
                }
                // Holes: rings inside another ring of the same feature.
                let hole: Vec<bool> = (0..rings.len())
                    .map(|i| (0..rings.len()).any(|j| j != i && rings[i].first().is_some_and(|p| in_ring(&rings[j], *p)) && signed_area(&rings[j]).abs() > signed_area(&rings[i]).abs()))
                    .collect();
                let tris = rings.iter().zip(&hole).filter(|(_, h)| !**h).flat_map(|(r, _)| triangulate(r)).collect();
                // Label: the point of the largest ring farthest from its edges.
                let big = (0..rings.len()).filter(|i| !hole[*i]).max_by(|&a, &b| signed_area(&rings[a]).abs().total_cmp(&signed_area(&rings[b]).abs()));
                let label = big.map_or((min + max) / 2.0, |bi| {
                    let r = &rings[bi];
                    let (rmin, rmax) = r.iter().fold((Vec2::splat(f32::INFINITY), Vec2::splat(f32::NEG_INFINITY)), |(a, b), p| (a.min(*p), b.max(*p)));
                    let mut best = (f32::NEG_INFINITY, (rmin + rmax) / 2.0);
                    for gy in 1..12 {
                        for gx in 1..12 {
                            let p = rmin + (rmax - rmin) * Vec2::new(gx as f32 / 12.0, gy as f32 / 12.0);
                            if !in_ring(r, p) {
                                continue;
                            }
                            let d = (0..r.len()).map(|k| seg_dist(Vec2::new(p.x * kx, p.y), Vec2::new(r[k].x * kx, r[k].y), Vec2::new(r[(k + 1) % r.len()].x * kx, r[(k + 1) % r.len()].y))).fold(f32::INFINITY, f32::min);
                            if d > best.0 {
                                best = (d, p);
                            }
                        }
                    }
                    best.1
                });
                Feature { name, group, code, rings, tris, min, max, label }
            })
            .collect();
        Self { features, kx }
    }

    /// Index of the feature containing `p` (lon/lat).
    pub fn hit(&self, p: Vec2) -> Option<usize> {
        self.features.iter().position(|f| {
            p.x >= f.min.x && p.x <= f.max.x && p.y >= f.min.y && p.y <= f.max.y && f.rings.iter().filter(|r| in_ring(r, p)).count() % 2 == 1
        })
    }

    /// Features whose borders come within `tol` degrees of feature `k`.
    pub fn neighbors(&self, k: usize, tol: f32) -> Vec<usize> {
        let f = &self.features[k];
        (0..self.features.len())
            .filter(|&j| {
                let g = &self.features[j];
                j != k
                    && g.min.x <= f.max.x + tol
                    && g.max.x >= f.min.x - tol
                    && g.min.y <= f.max.y + tol
                    && g.max.y >= f.min.y - tol
                    // A shared border, not a corner touching: several vertices close.
                    && f.rings.iter().flatten().filter(|a| g.rings.iter().flatten().any(|b| a.distance(*b) < tol)).take(3).count() >= 3
            })
            .collect()
    }

    /// Land neighbors; Türkiye's short border with Nahçıvan (Azerbaycan)
    /// is lost at 1:110m, so it is added by name.
    pub fn land_neighbors(&self, k: usize) -> Vec<usize> {
        let mut nb = self.neighbors(k, 0.15);
        if self.features[k].name == "Türkiye" {
            if let Some(az) = self.find("Azerbaycan") {
                if !nb.contains(&az) {
                    nb.push(az);
                }
            }
        }
        nb
    }

    pub fn find(&self, name: &str) -> Option<usize> {
        self.features.iter().position(|f| f.name == name)
    }
}

// --- Panel -----------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Mode {
    Turkiye,
    World,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Names {
    Off,
    Name,
    Plate,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum BlankMapPress {
    Move,
    Close,
    Stamp,
    Other,
}

struct Quiz {
    target: usize,
    right: u32,
    wrong: u32,
    /// The last answer: (tapped, correct one, was it right).
    last: Option<(usize, usize, bool)>,
}

pub struct BlankMap {
    pub position: Vec2,
    mode: Mode,
    turkiye: MapData,
    world: MapData,
    /// Group filter per mode: None = all; Some(7) in the world = neighbors.
    filter: [Option<usize>; 2],
    selected: [Option<usize>; 2],
    touched: Option<Vec2>,
    tint: bool,
    names: Names,
    grid: bool,
    quiz: Option<Quiz>,
    seed: u64,
}

const COLOR_PANEL_BG: [f32; 4] = [0.12, 0.13, 0.17, 0.96];
const COLOR_HEADER: [f32; 4] = [0.18, 0.19, 0.24, 1.0];
const COLOR_FIELD: [f32; 4] = [0.06, 0.07, 0.09, 1.0];
const COLOR_SEA: [f32; 4] = [0.10, 0.17, 0.27, 1.0];
const COLOR_LAND: [f32; 4] = [0.62, 0.66, 0.58, 0.8];
const COLOR_DIM: [f32; 4] = [0.40, 0.42, 0.40, 0.35];
const COLOR_BORDER: [f32; 4] = [0.12, 0.12, 0.14, 1.0];
const COLOR_TEXT: [f32; 4] = [0.95, 0.95, 0.97, 1.0];
const COLOR_TEXT_DIM: [f32; 4] = [0.95, 0.95, 0.97, 0.55];
const COLOR_LABEL: [f32; 4] = [0.05, 0.05, 0.08, 1.0];
const COLOR_GRID: [f32; 4] = [0.85, 0.87, 0.92, 0.3];
const COLOR_PICK: [f32; 4] = [0.98, 0.55, 0.15, 0.95];
const COLOR_RIGHT: [f32; 4] = [0.35, 0.85, 0.45, 0.95];
const COLOR_WRONG: [f32; 4] = [0.95, 0.30, 0.30, 0.95];
const COLOR_KEY_IDLE: [f32; 4] = [0.22, 0.24, 0.30, 1.0];
const COLOR_KEY_ACTIVE: [f32; 4] = [0.23, 0.51, 0.96, 1.0];
const COLOR_KEY_STAMP: [f32; 4] = [0.98, 0.55, 0.15, 1.0];

fn inked(color: [f32; 4]) -> Style {
    Style { color, ink: true }
}

fn screen(color: [f32; 4]) -> Style {
    Style { color, ink: false }
}

impl BlankMap {
    pub fn new(screen_size: Vec2) -> Self {
        let mut b = Self {
            position: Vec2::ZERO,
            mode: Mode::Turkiye,
            turkiye: MapData::load(TURKIYE_BIN, 39f32.to_radians().cos()),
            world: MapData::load(DUNYA_BIN, 1.0),
            filter: [None, None],
            selected: [None, None],
            touched: None,
            tint: true,
            names: Names::Off,
            grid: false,
            quiz: None,
            seed: 0x9e37_79b9_7f4a_7c15,
        };
        let size = Vec2::new(b.panel_width(), b.panel_height());
        b.position = Vec2::new((screen_size.x - size.x) / 2.0, ((screen_size.y - 120.0 - size.y) / 2.0).max(12.0));
        b
    }

    fn mi(&self) -> usize {
        match self.mode {
            Mode::Turkiye => 0,
            Mode::World => 1,
        }
    }

    fn data(&self) -> &MapData {
        match self.mode {
            Mode::Turkiye => &self.turkiye,
            Mode::World => &self.world,
        }
    }

    fn groups(&self) -> Vec<&'static str> {
        match self.mode {
            Mode::Turkiye => {
                let mut g = vec!["Tümü"];
                g.extend(["Marmara", "Ege", "Akdeniz", "İç Anadolu", "Karadeniz", "Doğu Anadolu", "Güneydoğu"]);
                g
            }
            Mode::World => {
                let mut g = vec!["Tümü"];
                g.extend(CONTINENTS);
                g.push("Komşularımız");
                g
            }
        }
    }

    /// Features in the current filter.
    fn members(&self) -> Vec<usize> {
        let d = self.data();
        match (self.mode, self.filter[self.mi()]) {
            (_, None) => (0..d.features.len()).collect(),
            (Mode::World, Some(6)) => {
                let Some(tr) = d.find("Türkiye") else { return Vec::new() };
                let mut v = vec![tr];
                v.extend(d.land_neighbors(tr));
                v
            }
            (_, Some(g)) => (0..d.features.len()).filter(|&k| d.features[k].group == g).collect(),
        }
    }

    pub fn mode_name(&self) -> String {
        let place = match self.mode {
            Mode::Turkiye => "Türkiye",
            Mode::World => "Dünya",
        };
        match self.filter[self.mi()] {
            None => format!("{place} dilsiz haritası"),
            Some(g) => format!("{} dilsiz haritası", self.groups()[g + 1]),
        }
    }

    // --- Layout ----------------------------------------------------------

    fn slot_heights() -> [f32; 6] {
        let groups = 4.0 * BTN_H + 3.0 * GAP;
        [BTN_H, groups, VIEW_H - groups - 4.0 * BTN_H - 5.0 * GAP, BTN_H, BTN_H, BTN_H]
    }

    fn panel_width(&self) -> f32 {
        PADDING * 3.0 + VIEW_W + SIDE_W
    }

    fn panel_height(&self) -> f32 {
        HEADER_H + PADDING + VIEW_H + PADDING
    }

    fn header_rect(&self) -> (Vec2, Vec2) {
        (self.position + Vec2::new(0.0, self.panel_height() - HEADER_H), Vec2::new(self.panel_width(), HEADER_H))
    }

    fn close_rect(&self) -> (Vec2, Vec2) {
        (self.position + Vec2::new(self.panel_width() - HEADER_H, self.panel_height() - HEADER_H), Vec2::splat(HEADER_H))
    }

    fn view_rect(&self) -> (Vec2, Vec2) {
        (self.position + Vec2::new(PADDING, PADDING), Vec2::new(VIEW_W, VIEW_H))
    }

    fn slot_rect(&self, i: usize) -> (Vec2, Vec2) {
        let hs = Self::slot_heights();
        let y = self.position.y + PADDING + hs[..i].iter().sum::<f32>() + GAP * i as f32;
        (Vec2::new(self.position.x + PADDING * 2.0 + VIEW_W, y), Vec2::new(SIDE_W, hs[i]))
    }

    fn half(&self, slot: usize, j: usize) -> (Vec2, Vec2) {
        let (pos, size) = self.slot_rect(slot);
        let w = (size.x - GAP) / 2.0;
        (pos + Vec2::new(j as f32 * (w + GAP), 0.0), Vec2::new(w, size.y))
    }

    fn mode_rect(&self, k: usize) -> (Vec2, Vec2) {
        self.half(0, k)
    }

    fn group_rect(&self, k: usize) -> (Vec2, Vec2) {
        let (pos, size) = self.slot_rect(1);
        let w = (size.x - GAP) / 2.0;
        (pos + Vec2::new((k % 2) as f32 * (w + GAP), (k / 2) as f32 * (BTN_H + GAP)), Vec2::new(w, BTN_H))
    }

    fn stamp_rect(&self) -> (Vec2, Vec2) {
        self.slot_rect(5)
    }

    // --- Projection ------------------------------------------------------

    /// lon/lat → screen inside `rect`, fitting the filtered features.
    fn transform(&self, rect: (Vec2, Vec2)) -> impl Fn(Vec2) -> Vec2 {
        let d = self.data();
        let kx = d.kx;
        let members = self.members();
        let (mut min, mut max) = (Vec2::splat(f32::INFINITY), Vec2::splat(f32::NEG_INFINITY));
        for &k in &members {
            min = min.min(d.features[k].min);
            max = max.max(d.features[k].max);
        }
        if !min.is_finite() {
            (min, max) = (Vec2::new(-180.0, -60.0), Vec2::new(180.0, 85.0));
        }
        let pad = (max - min) * 0.04;
        let (min, max) = (min - pad, max + pad);
        let area = (rect.0 + Vec2::new(10.0, 44.0), rect.1 - Vec2::new(20.0, 54.0));
        let w = (max.x - min.x) * kx;
        let h = max.y - min.y;
        let s = (area.1.x / w).min(area.1.y / h);
        let off = area.0 + (area.1 - Vec2::new(w, h) * s) / 2.0;
        move |p: Vec2| off + Vec2::new((p.x - min.x) * kx, max.y - p.y) * s
    }

    fn inverse(&self, rect: (Vec2, Vec2), q: Vec2) -> Vec2 {
        // Two probes give the affine map.
        let t = self.transform(rect);
        let (o, ex, ey) = (t(Vec2::ZERO), t(Vec2::X), t(Vec2::Y));
        Vec2::new((q.x - o.x) / (ex.x - o.x), (q.y - o.y) / (ey.y - o.y))
    }

    // --- Input -----------------------------------------------------------

    pub fn contains(&self, p: Vec2) -> bool {
        rect_contains((self.position, Vec2::new(self.panel_width(), self.panel_height())), p)
    }

    pub fn drag_to(&mut self, p: Vec2, grab_offset: Vec2) {
        self.position = p - grab_offset;
    }

    fn next_random(&mut self) -> u64 {
        self.seed ^= self.seed << 13;
        self.seed ^= self.seed >> 7;
        self.seed ^= self.seed << 17;
        self.seed
    }

    /// A quiz target from the filter, big enough to tap.
    fn pick_target(&mut self) -> usize {
        let t = self.transform(self.view_rect());
        let d = self.data();
        let pool: Vec<usize> = self.members().into_iter().filter(|&k| {
            let f = &d.features[k];
            let (a, b) = (t(f.min), t(f.max));
            (b.x - a.x).abs() > 14.0 && (b.y - a.y).abs() > 10.0
        }).collect();
        let pool = if pool.is_empty() { self.members() } else { pool };
        let r = self.next_random() as usize;
        pool.get(r % pool.len().max(1)).copied().unwrap_or(0)
    }

    pub fn press_at(&mut self, p: Vec2, now: f64) -> BlankMapPress {
        if rect_contains(self.close_rect(), p) {
            return BlankMapPress::Close;
        }
        if rect_contains(self.header_rect(), p) {
            return BlankMapPress::Move;
        }
        if rect_contains(self.stamp_rect(), p) {
            return BlankMapPress::Stamp;
        }
        self.seed ^= (now * 1000.0) as u64 | 1;
        for (k, mode) in [Mode::Turkiye, Mode::World].into_iter().enumerate() {
            if rect_contains(self.mode_rect(k), p) {
                if self.mode != mode {
                    self.mode = mode;
                    self.quiz = None;
                    self.touched = None;
                }
                return BlankMapPress::Other;
            }
        }
        for k in 0..8 {
            if rect_contains(self.group_rect(k), p) {
                let i = self.mi();
                self.filter[i] = if k == 0 { None } else { Some(k - 1) };
                self.selected[i] = None;
                if self.quiz.is_some() {
                    let target = self.pick_target();
                    self.quiz = Some(Quiz { target, right: 0, wrong: 0, last: None });
                }
                return BlankMapPress::Other;
            }
        }
        if rect_contains(self.half(3, 0), p) {
            self.tint = !self.tint;
            return BlankMapPress::Other;
        }
        if rect_contains(self.half(3, 1), p) {
            self.names = match (self.names, self.mode) {
                (Names::Off, _) => Names::Name,
                (Names::Name, Mode::Turkiye) => Names::Plate,
                _ => Names::Off,
            };
            return BlankMapPress::Other;
        }
        if rect_contains(self.half(4, 0), p) {
            self.grid = !self.grid;
            return BlankMapPress::Other;
        }
        if rect_contains(self.half(4, 1), p) {
            self.quiz = match self.quiz {
                Some(_) => None,
                None => {
                    let target = self.pick_target();
                    Some(Quiz { target, right: 0, wrong: 0, last: None })
                }
            };
            return BlankMapPress::Other;
        }
        let view = self.view_rect();
        if rect_contains(view, p) {
            let ll = self.inverse(view, p);
            self.touched = Some(ll);
            let hit = self.data().hit(ll);
            let i = self.mi();
            if let (Some(k), Some(q)) = (hit, self.quiz.as_ref()) {
                let target = q.target;
                let ok = k == target;
                let next = self.pick_target();
                if let Some(q) = self.quiz.as_mut() {
                    if ok {
                        q.right += 1;
                    } else {
                        q.wrong += 1;
                    }
                    q.last = Some((k, target, ok));
                    q.target = next;
                }
            } else {
                self.selected[i] = hit;
            }
        }
        BlankMapPress::Other
    }

    // --- Scene -----------------------------------------------------------

    fn scene(&self, rect: (Vec2, Vec2), ink: bool) -> Vec<Mark> {
        let mut m = Vec::new();
        let t = self.transform(rect);
        let d = self.data();
        let members = self.members();
        let in_group = |k: usize| members.contains(&k);
        let sel = self.selected[self.mi()];
        // Sea; everything is kept inside this box.
        let (a, b) = (rect.0 + Vec2::new(4.0, 40.0), rect.0 + rect.1 - Vec2::new(4.0, 4.0));
        let inside = |p: Vec2| p.x >= a.x && p.x <= b.x && p.y >= a.y && p.y <= b.y;
        m.push(Mark::Tri { a, b: Vec2::new(b.x, a.y), c: b, style: screen(COLOR_SEA) });
        m.push(Mark::Tri { a, b, c: Vec2::new(a.x, b.y), style: screen(COLOR_SEA) });
        // Fills.
        let quiz_last = self.quiz.as_ref().and_then(|q| q.last);
        for (k, f) in d.features.iter().enumerate() {
            let mut color = if !in_group(k) {
                COLOR_DIM
            } else if self.tint && self.mode == Mode::Turkiye {
                REGION_COLORS[f.group % 7]
            } else if self.tint {
                REGION_COLORS[(f.group + 1) % 7]
            } else {
                COLOR_LAND
            };
            if sel == Some(k) && self.quiz.is_none() {
                color = COLOR_PICK;
            }
            if let Some((tapped, correct, ok)) = quiz_last {
                if k == correct {
                    color = if ok { COLOR_RIGHT } else { COLOR_PICK };
                } else if k == tapped && !ok {
                    color = COLOR_WRONG;
                }
            }
            for tri in &f.tris {
                let (p, q, r) = (t(tri[0]), t(tri[1]), t(tri[2]));
                if inside(p) && inside(q) && inside(r) {
                    m.push(Mark::Tri { a: p, b: q, c: r, style: screen(color) });
                    continue;
                }
                let poly = clip_to_box(&[p, q, r], a, b);
                for k in 1..poly.len().saturating_sub(1) {
                    m.push(Mark::Tri { a: poly[0], b: poly[k], c: poly[k + 1], style: screen(color) });
                }
            }
        }
        // Outlines: the filtered features are inked.
        for (k, f) in d.features.iter().enumerate() {
            let on = in_group(k);
            for r in &f.rings {
                let mut pts: Vec<Vec2> = r.iter().map(|p| t(*p)).collect();
                if pts.first() != pts.last() {
                    if let Some(p0) = pts.first().copied() {
                        pts.push(p0);
                    }
                }
                let len: f32 = pts.windows(2).map(|s| s[0].distance(s[1])).sum();
                if len < 3.0 {
                    continue;
                }
                let w = if sel == Some(k) { 2.4 } else { 1.0 };
                let style = if on { inked(if ink { COLOR_TEXT } else { COLOR_BORDER }) } else { screen(COLOR_BORDER) };
                // Only the parts inside the view.
                let mut run: Vec<Vec2> = Vec::new();
                for p in pts {
                    if inside(p) {
                        run.push(p);
                    } else {
                        if run.len() >= 2 {
                            m.push(Mark::line(std::mem::take(&mut run), w, style));
                        }
                        run.clear();
                    }
                }
                if run.len() >= 2 {
                    m.push(Mark::line(run, w, style));
                }
            }
        }
        // Grid.
        if self.grid {
            let (lo, hi) = (self.inverse(rect, rect.0 + Vec2::new(0.0, rect.1.y)), self.inverse(rect, rect.0 + Vec2::new(rect.1.x, 0.0)));
            let step = if hi.x - lo.x > 90.0 { 30.0 } else if hi.x - lo.x > 25.0 { 5.0 } else { 1.0 };
            let top = rect.0.y + 40.0;
            let bottom = rect.0.y + rect.1.y - 4.0;
            let mut lon = (lo.x / step).ceil() * step;
            while lon <= hi.x {
                let x = t(Vec2::new(lon, 0.0)).x;
                if x > rect.0.x + 4.0 && x < rect.0.x + rect.1.x - 4.0 {
                    m.push(Mark::dashed(vec![Vec2::new(x, top), Vec2::new(x, bottom)], 1.0, inked(COLOR_GRID)));
                    m.push(Mark::text(lon_label(lon), Vec2::new(x, bottom - 16.0), 11.0, inked(COLOR_TEXT_DIM), Anchor::Center));
                }
                lon += step;
            }
            let mut lat = (lo.y / step).ceil() * step;
            while lat <= hi.y {
                let y = t(Vec2::new(0.0, lat)).y;
                if y > top + 4.0 && y < bottom - 4.0 {
                    m.push(Mark::dashed(vec![Vec2::new(rect.0.x + 4.0, y), Vec2::new(rect.0.x + rect.1.x - 4.0, y)], 1.0, inked(COLOR_GRID)));
                    m.push(Mark::text(lat_label(lat), Vec2::new(rect.0.x + 8.0, y - 14.0), 11.0, inked(COLOR_TEXT_DIM), Anchor::Left));
                }
                lat += step;
            }
        }
        // Labels.
        if self.names != Names::Off && self.quiz.is_none() {
            for &k in &members {
                let f = &d.features[k];
                let (a, b) = (t(f.min), t(f.max));
                let size = (b - a).abs();
                let text = match self.names {
                    Names::Plate => format!("{:02}", f.code),
                    _ => f.name.clone(),
                };
                let h = if self.mode == Mode::Turkiye { 10.0 } else { 10.5 };
                let wide = text.chars().count() as f32 * h * 0.55;
                if (self.mode == Mode::World && size.x < wide * 0.8 && sel != Some(k)) || !inside(t(f.label)) {
                    continue;
                }
                m.push(Mark::text(text, t(f.label) + Vec2::new(0.0, -h * 0.5), h, inked(if ink { COLOR_TEXT } else { COLOR_LABEL }), Anchor::Center));
            }
        } else if let Some(k) = sel.filter(|_| self.quiz.is_none()) {
            let f = &d.features[k];
            m.push(Mark::text(f.name.clone(), t(f.label) + Vec2::new(0.0, -8.0), 14.0, inked(if ink { COLOR_TEXT } else { COLOR_LABEL }), Anchor::Center));
        }
        // Title / quiz prompt.
        let title = match &self.quiz {
            Some(q) => format!("Haritada bulun: {}", d.features[q.target].name),
            None => self.mode_name(),
        };
        m.push(Mark::text(title, Vec2::new(rect.0.x + rect.1.x / 2.0, rect.0.y + 10.0), 18.0, if self.quiz.is_some() { screen(COLOR_PICK) } else { inked(COLOR_TEXT) }, Anchor::Center));
        m
    }

    pub fn stamp_lines(&self, screen_size: Vec2, ink: [f32; 4]) -> Vec<InkLine> {
        let size = Vec2::new(STAMP_W.min(screen_size.x - 160.0), STAMP_H.min(screen_size.y - 240.0));
        let top_left = Vec2::new((screen_size.x - size.x) / 2.0, ((screen_size.y - 130.0 - size.y) / 2.0).max(20.0));
        marks::to_ink(&self.scene((top_left, size), true), ink)
    }

    // --- Drawing ---------------------------------------------------------

    fn result_lines(&self) -> Vec<(String, [f32; 4])> {
        let d = self.data();
        let mut out = Vec::new();
        if let Some(q) = &self.quiz {
            out.push((format!("Bulun: {}", d.features[q.target].name), COLOR_PICK));
            out.push((format!("Doğru {} · yanlış {}", q.right, q.wrong), COLOR_TEXT));
            if let Some((tapped, correct, ok)) = q.last {
                out.push((if ok { format!("Doğru: {}", d.features[correct].name) } else { format!("{} değil, turuncu: {}", d.features[tapped].name, d.features[correct].name) }, if ok { COLOR_RIGHT } else { COLOR_WRONG }));
            }
            out.push(("Bitirmek için \"Sınavı bitir\".".into(), COLOR_TEXT_DIM));
            return out;
        }
        match self.selected[self.mi()] {
            Some(k) => {
                let f = &d.features[k];
                match self.mode {
                    Mode::Turkiye => {
                        out.push((format!("{} ({:02})", f.name, f.code), COLOR_PICK));
                        out.push((format!("{} Bölgesi", REGIONS[f.group % 7]), COLOR_TEXT));
                        let mut nb: Vec<String> = d.neighbors(k, 0.02).into_iter().map(|j| d.features[j].name.clone()).collect();
                        nb.sort();
                        out.extend(wrap(&format!("Komşuları: {}", nb.join(", ")), 46).into_iter().map(|s| (s, COLOR_TEXT_DIM)));
                    }
                    Mode::World => {
                        out.push((f.name.clone(), COLOR_PICK));
                        out.push((CONTINENTS[f.group % 6].to_string(), COLOR_TEXT));
                        let mut nb: Vec<String> = d.land_neighbors(k).into_iter().map(|j| d.features[j].name.clone()).collect();
                        nb.sort();
                        if !nb.is_empty() {
                            out.extend(wrap(&format!("Kara komşuları: {}", nb.join(", ")), 46).into_iter().map(|s| (s, COLOR_TEXT_DIM)));
                        }
                    }
                }
            }
            None => {
                out.push(("Bir yere dokunun.".into(), COLOR_TEXT));
                out.push(("Bölge düğmeleri haritayı o bölgeye yaklaştırır.".into(), COLOR_TEXT_DIM));
            }
        }
        if let Some(ll) = self.touched {
            out.push((format!("Dokunulan nokta: {}, {}", lat_label(ll.y.round()), lon_label(ll.x.round())), COLOR_TEXT_DIM));
        }
        out.truncate(7);
        out
    }

    pub fn render(
        &self,
        font_atlas: &FontAtlas,
        out_vertices: &mut Vec<Vertex>,
        out_indices: &mut Vec<u32>,
        glyph_vertices: &mut Vec<GlyphVertex>,
        glyph_indices: &mut Vec<u32>,
    ) {
        let (v, i, gv, gi) = (out_vertices, out_indices, glyph_vertices, glyph_indices);
        push_rect(self.position, Vec2::new(self.panel_width(), self.panel_height()), COLOR_PANEL_BG, v, i);
        let (header_pos, header_size) = self.header_rect();
        push_rect(header_pos, header_size, COLOR_HEADER, v, i);
        font_atlas.push_text("Dilsiz harita", header_pos + Vec2::new(PADDING, 10.0), 16.0, COLOR_TEXT, gv, gi);
        let grip = header_pos + header_size / 2.0;
        for k in -1..=1 {
            push_circle(Vec2::new(grip.x + k as f32 * 10.0, grip.y), 2.0, COLOR_TEXT, 8, v, i);
        }
        let (close_pos, close_size) = self.close_rect();
        let c = close_pos + close_size / 2.0;
        let r = close_size.x * 0.2;
        push_line(c - Vec2::splat(r), c + Vec2::splat(r), 2.5, COLOR_TEXT, v, i);
        push_line(c + Vec2::new(-r, r), c + Vec2::new(r, -r), 2.5, COLOR_TEXT, v, i);

        let view = self.view_rect();
        push_rect(view.0, view.1, COLOR_FIELD, v, i);
        marks::draw(&self.scene(view, false), font_atlas, v, i, gv, gi);

        for (k, (mode, name)) in [(Mode::Turkiye, "Türkiye"), (Mode::World, "Dünya")].into_iter().enumerate() {
            button(self.mode_rect(k), name, if mode == self.mode { COLOR_KEY_ACTIVE } else { COLOR_KEY_IDLE }, font_atlas, v, i, gv, gi);
        }
        let current = self.filter[self.mi()].map_or(0, |g| g + 1);
        for (k, name) in self.groups().iter().enumerate() {
            button(self.group_rect(k), name, if k == current { COLOR_KEY_ACTIVE } else { COLOR_KEY_IDLE }, font_atlas, v, i, gv, gi);
        }
        let (rpos, rsize) = self.slot_rect(2);
        push_rect(rpos, rsize, COLOR_FIELD, v, i);
        for (k, (line, color)) in self.result_lines().iter().enumerate() {
            let mut h = 15.0;
            while font_atlas.measure(line, h) > rsize.x - 24.0 && h > 11.0 {
                h -= 0.5;
            }
            push_rich(font_atlas, line, rpos + Vec2::new(12.0, 10.0 + k as f32 * 24.0), h, *color, Anchor::Left, gv, gi);
        }
        let tint_label = if self.mode == Mode::Turkiye { "Bölge renkleri" } else { "Kıta renkleri" };
        button(self.half(3, 0), tint_label, if self.tint { COLOR_KEY_ACTIVE } else { COLOR_KEY_IDLE }, font_atlas, v, i, gv, gi);
        let names_label = match self.names {
            Names::Off => "Adlar: kapalı",
            Names::Name => "Adlar: açık",
            Names::Plate => "Plaka kodları",
        };
        button(self.half(3, 1), names_label, if self.names != Names::Off { COLOR_KEY_ACTIVE } else { COLOR_KEY_IDLE }, font_atlas, v, i, gv, gi);
        button(self.half(4, 0), "Koordinat ağı", if self.grid { COLOR_KEY_ACTIVE } else { COLOR_KEY_IDLE }, font_atlas, v, i, gv, gi);
        button(self.half(4, 1), if self.quiz.is_some() { "Sınavı bitir" } else { "Bul (sınav)" }, if self.quiz.is_some() { COLOR_KEY_ACTIVE } else { COLOR_KEY_IDLE }, font_atlas, v, i, gv, gi);
        button(self.stamp_rect(), "Tahtaya bas", COLOR_KEY_STAMP, font_atlas, v, i, gv, gi);
    }
}

/// Sutherland–Hodgman: a convex polygon clipped to the box [lo, hi].
fn clip_to_box(poly: &[Vec2], lo: Vec2, hi: Vec2) -> Vec<Vec2> {
    let mut out = poly.to_vec();
    // (axis, bound, keep if coordinate >= bound?)
    for (axis, bound, keep_ge) in [(0, lo.x, true), (0, hi.x, false), (1, lo.y, true), (1, hi.y, false)] {
        let input = std::mem::take(&mut out);
        if input.is_empty() {
            break;
        }
        let c = |p: Vec2| if axis == 0 { p.x } else { p.y };
        let ok = |p: Vec2| if keep_ge { c(p) >= bound } else { c(p) <= bound };
        for k in 0..input.len() {
            let (cur, prev) = (input[k], input[(k + input.len() - 1) % input.len()]);
            let cross = |p: Vec2, q: Vec2| p + (q - p) * ((bound - c(p)) / (c(q) - c(p)));
            match (ok(prev), ok(cur)) {
                (true, true) => out.push(cur),
                (true, false) => out.push(cross(prev, cur)),
                (false, true) => {
                    out.push(cross(prev, cur));
                    out.push(cur);
                }
                (false, false) => {}
            }
        }
    }
    out
}

fn lat_label(lat: f32) -> String {
    let d = lat.abs().round() as i32;
    if d == 0 {
        "0°".into()
    } else {
        format!("{d}° {}", if lat > 0.0 { "K" } else { "G" })
    }
}

fn lon_label(lon: f32) -> String {
    let d = lon.abs().round() as i32;
    if d == 0 || d == 180 {
        format!("{d}°")
    } else {
        format!("{d}° {}", if lon > 0.0 { "D" } else { "B" })
    }
}

/// Splits a line at spaces to at most `width` characters.
fn wrap(s: &str, width: usize) -> Vec<String> {
    let mut out = vec![String::new()];
    for word in s.split(' ') {
        let cur = out.last_mut().unwrap();
        if !cur.is_empty() && cur.chars().count() + 1 + word.chars().count() > width {
            out.push(word.to_string());
        } else {
            if !cur.is_empty() {
                cur.push(' ');
            }
            cur.push_str(word);
        }
    }
    out
}

#[allow(clippy::too_many_arguments)]
fn button(
    (pos, size): (Vec2, Vec2),
    label: &str,
    color: [f32; 4],
    font_atlas: &FontAtlas,
    out_vertices: &mut Vec<Vertex>,
    out_indices: &mut Vec<u32>,
    glyph_vertices: &mut Vec<GlyphVertex>,
    glyph_indices: &mut Vec<u32>,
) {
    push_rect(pos, size, color, out_vertices, out_indices);
    let mut h = 15.0;
    while font_atlas.measure(label, h) > size.x - 10.0 && h > 11.0 {
        h -= 0.5;
    }
    let w = font_atlas.measure(label, h);
    font_atlas.push_text(label, pos + Vec2::new((size.x - w) / 2.0, (size.y - h) / 2.0), h, COLOR_TEXT, glyph_vertices, glyph_indices);
}

fn rect_contains((top_left, size): (Vec2, Vec2), point: Vec2) -> bool {
    point.x >= top_left.x && point.x <= top_left.x + size.x && point.y >= top_left.y && point.y <= top_left.y + size.y
}

#[cfg(test)]
mod tests {
    use super::*;

    const SCREEN: Vec2 = Vec2::new(1920.0, 1080.0);

    #[test]
    fn data_loads_and_hits() {
        let tr = MapData::load(TURKIYE_BIN, 0.78);
        assert_eq!(tr.features.len(), 81);
        // Plates 1..81 in order, every province triangulated.
        for (k, f) in tr.features.iter().enumerate() {
            assert_eq!(f.code as usize, k + 1);
            assert!(!f.tris.is_empty(), "{}", f.name);
            assert!(f.group < 7);
        }
        // Ankara (39,93 K 32,86 D) and İzmir (38,42 K 27,14 D).
        assert_eq!(tr.hit(Vec2::new(32.86, 39.93)).map(|k| tr.features[k].name.as_str()), Some("Ankara"));
        assert_eq!(tr.hit(Vec2::new(27.14, 38.42)).map(|k| tr.features[k].name.as_str()), Some("İzmir"));
        // Each region's count.
        let count = |g: usize| tr.features.iter().filter(|f| f.group == g).count();
        assert_eq!([count(0), count(1), count(2), count(3), count(4), count(5), count(6)], [11, 8, 8, 13, 18, 14, 9]);
        // Kilis borders Gaziantep only.
        let kilis = tr.find("Kilis").unwrap();
        let nb: Vec<&str> = tr.neighbors(kilis, 0.02).into_iter().map(|j| tr.features[j].name.as_str()).collect();
        assert_eq!(nb, vec!["Gaziantep"]);
        let world = MapData::load(DUNYA_BIN, 1.0);
        assert!(world.features.len() > 150);
        assert_eq!(world.hit(Vec2::new(2.35, 48.86)).map(|k| world.features[k].name.as_str()), Some("Fransa"));
        let t = world.find("Türkiye").unwrap();
        let mut nb: Vec<&str> = world.land_neighbors(t).into_iter().map(|j| world.features[j].name.as_str()).collect();
        nb.sort();
        assert_eq!(nb.len(), 8, "{nb:?}");
        for n in ["Bulgaristan", "Gürcistan", "Irak", "Suriye", "Yunanistan", "İran", "Ermenistan", "Azerbaycan"] {
            assert!(nb.contains(&n), "{n}: {nb:?}");
        }
    }

    #[test]
    fn clipping_keeps_the_part_inside() {
        let tri = [Vec2::new(-5.0, 5.0), Vec2::new(5.0, -5.0), Vec2::new(5.0, 5.0)];
        let poly = clip_to_box(&tri, Vec2::ZERO, Vec2::splat(10.0));
        let area: f32 = (1..poly.len() - 1).map(|k| (poly[k] - poly[0]).perp_dot(poly[k + 1] - poly[0]).abs() / 2.0).sum();
        // The part of the triangle in the first quadrant: x + y ≥ 0 within 0..5.
        assert!((area - 25.0).abs() < 1e-3, "{area}");
        assert!(clip_to_box(&[Vec2::splat(-3.0), Vec2::new(-1.0, -3.0), Vec2::new(-2.0, -1.0)], Vec2::ZERO, Vec2::ONE).is_empty());
    }

    #[test]
    fn triangulation_covers_a_concave_ring() {
        let ring = [Vec2::new(0.0, 0.0), Vec2::new(4.0, 0.0), Vec2::new(4.0, 4.0), Vec2::new(2.0, 1.0), Vec2::new(0.0, 4.0), Vec2::new(0.0, 0.0)];
        let tris = triangulate(&ring);
        assert_eq!(tris.len(), 3);
        let area: f32 = tris.iter().map(|t| ((t[1] - t[0]).perp_dot(t[2] - t[0]) / 2.0).abs()).sum();
        assert!((area - signed_area(&ring[..5]).abs()).abs() < 1e-4);
    }

    #[test]
    fn panel_taps_quiz_and_stamps() {
        let mut b = BlankMap::new(SCREEN);
        assert!(b.position.x >= 0.0 && b.position.x + b.panel_width() <= SCREEN.x);
        assert!(b.position.y + b.panel_height() <= SCREEN.y - 75.0);
        let c = |r: (Vec2, Vec2)| r.0 + r.1 / 2.0;
        // Tapping Ankara selects it.
        let t = b.transform(b.view_rect());
        let ankara = t(Vec2::new(32.86, 39.93));
        b.press_at(ankara, 1.0);
        assert_eq!(b.selected[0].map(|k| b.turkiye.features[k].name.as_str()), Some("Ankara"));
        let ll = b.touched.unwrap();
        assert!((ll - Vec2::new(32.86, 39.93)).length() < 0.05, "{ll:?}");
        // Quiz: tapping the target counts as right.
        b.press_at(c(b.half(4, 1)), 2.0);
        let target = b.quiz.as_ref().unwrap().target;
        let spot = t(b.turkiye.features[target].label);
        b.press_at(spot, 3.0);
        assert_eq!(b.quiz.as_ref().unwrap().right, 1);
        // Region filter zooms; neighbors filter in the world.
        b.press_at(c(b.half(4, 1)), 4.0);
        b.press_at(c(b.group_rect(1)), 4.0);
        assert_eq!(b.members().len(), 11);
        b.press_at(c(b.mode_rect(1)), 5.0);
        b.press_at(c(b.group_rect(7)), 5.0);
        assert!(b.members().len() >= 8);
        for mode in [Mode::Turkiye, Mode::World] {
            b.mode = mode;
            for f in [None, Some(0), Some(3), Some(6)] {
                b.filter[b.mi()] = f;
                for (names, grid) in [(Names::Name, true), (Names::Plate, false), (Names::Off, true)] {
                    b.names = names;
                    b.grid = grid;
                    let marks = b.scene((Vec2::new(510.0, 200.0), Vec2::new(STAMP_W, STAMP_H)), true);
                    assert_eq!(marks::missing_glyphs(&marks), vec![], "{}", b.mode_name());
                    let lines = b.stamp_lines(SCREEN, [1.0; 4]);
                    assert!(lines.len() > 5);
                    for l in &lines {
                        for p in &l.points {
                            assert!(p.x >= 0.0 && p.x <= SCREEN.x && p.y >= 0.0 && p.y <= SCREEN.y - 70.0, "{}: {p:?}", b.mode_name());
                        }
                    }
                }
            }
        }
    }
}
