//! Draggable "Harita ve topoğrafya" panel (geography), two modes:
//!
//! * Eş yükselti ve profil: a 15 × 7 cm topographic map of one of eight
//!   landforms (hill, saddle, ridge, valley, plateau, volcano + crater,
//!   coast with cliff and beach, sinkhole), contour lines by marching
//!   squares (every fifth one thicker, depressions with downhill ticks),
//!   hypsometric tints, summit mark, and a profile along A–B (both ends
//!   dragged on the map): heights, real distance at the map's scale,
//!   average slope, vertical exaggeration, line of sight A → B.
//! * Ölçek: fraction and line scale, map length → real length, area,
//!   plan / large / medium / small scale classes, Türkiye at that scale.
//!
//! "Tahtaya bas" stamps the figure (see `marks.rs`).

use std::collections::HashMap;

use glam::Vec2;

use crate::font_atlas::{FontAtlas, GlyphVertex};
use crate::ink::InkLine;
use crate::marks::{self, push_rich, Anchor, Mark, Style};
use crate::motion::num;
use crate::stroke::{push_circle, push_line, push_rect, Vertex};

const HEADER_H: f32 = 36.0;
const PADDING: f32 = 12.0;
const GAP: f32 = 6.0;
const VIEW_W: f32 = 820.0;
const VIEW_H: f32 = 586.0;
const SIDE_W: f32 = 380.0;
const BTN_H: f32 = 44.0;
const LABEL_W: f32 = 150.0;
const STAMP_W: f32 = 900.0;
const STAMP_H: f32 = 560.0;

/// The map is MAP_W × MAP_H cm; the height grid has GRID cells per cm.
pub const MAP_W: f32 = 15.0;
pub const MAP_H: f32 = 7.0;
const GRID: usize = 10;
const NX: usize = 150;
const NY: usize = 70;
/// Profile samples along A–B.
const SAMPLES: usize = 240;
/// Eye height above the ground for the line of sight (m).
const EYE: f32 = 2.0;

const INTERVALS: [f32; 4] = [25.0, 50.0, 100.0, 200.0];
const MAP_SCALES: [u32; 5] = [10_000, 25_000, 50_000, 100_000, 200_000];
const SCALES: [u32; 16] = [
    1_000, 2_000, 5_000, 10_000, 20_000, 25_000, 50_000, 100_000, 200_000, 250_000, 500_000, 1_000_000, 2_000_000, 5_000_000, 10_000_000, 20_000_000,
];
const SCALE_PRESETS: [u32; 8] = [1_000, 10_000, 25_000, 100_000, 500_000, 1_000_000, 5_000_000, 20_000_000];
/// Türkiye's east–west extent (km), for the scale example.
const TURKIYE_KM: f32 = 1565.0;

const COLOR_PANEL_BG: [f32; 4] = [0.12, 0.13, 0.17, 0.96];
const COLOR_HEADER: [f32; 4] = [0.18, 0.19, 0.24, 1.0];
const COLOR_FIELD: [f32; 4] = [0.06, 0.07, 0.09, 1.0];
const COLOR_TEXT: [f32; 4] = [0.95, 0.95, 0.97, 1.0];
const COLOR_TEXT_DIM: [f32; 4] = [0.95, 0.95, 0.97, 0.55];
const COLOR_TEXT_OFF: [f32; 4] = [0.95, 0.95, 0.97, 0.3];
const COLOR_LINE: [f32; 4] = [0.85, 0.87, 0.92, 1.0];
const COLOR_CONTOUR: [f32; 4] = [0.30, 0.18, 0.08, 1.0];
const COLOR_CONTOUR_PLAIN: [f32; 4] = [0.92, 0.80, 0.62, 1.0];
const COLOR_WATER: [f32; 4] = [0.35, 0.65, 1.0, 1.0];
const COLOR_PICK: [f32; 4] = [0.98, 0.45, 0.35, 1.0];
const COLOR_SEE: [f32; 4] = [0.45, 0.85, 0.55, 1.0];
const COLOR_PROFILE_FILL: [f32; 4] = [0.62, 0.48, 0.30, 0.55];
const COLOR_SEA_FILL: [f32; 4] = [0.20, 0.45, 0.80, 0.55];
const COLOR_GRID: [f32; 4] = [0.85, 0.87, 0.92, 0.12];
const COLOR_KEY_IDLE: [f32; 4] = [0.22, 0.24, 0.30, 1.0];
const COLOR_KEY_ACTIVE: [f32; 4] = [0.23, 0.51, 0.96, 1.0];
const COLOR_KEY_STAMP: [f32; 4] = [0.98, 0.55, 0.15, 1.0];
const COLOR_SLIDER: [f32; 4] = [0.45, 0.72, 1.0, 1.0];

/// Hypsometric bands: (upper limit m, color).
const BANDS: [(f32, [f32; 4]); 7] = [
    (0.0, [0.16, 0.38, 0.68, 1.0]),
    (200.0, [0.22, 0.50, 0.27, 1.0]),
    (500.0, [0.46, 0.64, 0.32, 1.0]),
    (800.0, [0.80, 0.76, 0.42, 1.0]),
    (1100.0, [0.80, 0.58, 0.32, 1.0]),
    (1400.0, [0.62, 0.42, 0.26, 1.0]),
    (f32::INFINITY, [0.50, 0.33, 0.22, 1.0]),
];

fn inked(color: [f32; 4]) -> Style {
    Style { color, ink: true }
}

fn screen(color: [f32; 4]) -> Style {
    Style { color, ink: false }
}

// --- Terrain ---------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Land {
    Hill,
    Saddle,
    Ridge,
    Valley,
    Plateau,
    Volcano,
    Coast,
    Sinkhole,
}

pub const LANDS: [(Land, &str); 8] = [
    (Land::Hill, "Tepe"),
    (Land::Saddle, "Boyun (geçit)"),
    (Land::Ridge, "Sırt"),
    (Land::Valley, "Vadi ve akarsu"),
    (Land::Plateau, "Plato"),
    (Land::Volcano, "Volkan ve krater"),
    (Land::Coast, "Kıyı"),
    (Land::Sinkhole, "Çukur (dolin)"),
];

fn gauss(x: f32, y: f32, cx: f32, cy: f32, sx: f32, sy: f32) -> f32 {
    (-((x - cx) / sx).powi(2) - ((y - cy) / sy).powi(2)).exp()
}

fn sigmoid(z: f32) -> f32 {
    1.0 / (1.0 + (-z).exp())
}

/// The valley's river: y (cm) at x.
fn river_y(x: f32) -> f32 {
    3.5 + 0.7 * (0.7 * x).sin()
}

/// The coastline's rough course (land is north / above it).
fn coast_y(x: f32) -> f32 {
    4.6 + 0.4 * (0.9 * x).sin()
}

/// Height (m) at map point (x, y) in cm, y down.
pub fn height(land: Land, x: f32, y: f32) -> f32 {
    match land {
        Land::Hill => {
            // Steep east side, gentle west side.
            let sx = if x < 8.0 { 3.0 } else { 1.4 };
            100.0 + 900.0 * gauss(x, y, 8.0, 3.5, sx, 1.9)
        }
        Land::Saddle => 100.0 + 750.0 * gauss(x, y, 4.5, 3.6, 1.9, 1.7) + 900.0 * gauss(x, y, 10.5, 3.4, 1.9, 1.7),
        Land::Ridge => {
            let (p0, p1) = (Vec2::new(2.5, 5.8), Vec2::new(12.5, 1.2));
            let d = p1 - p0;
            let t = ((Vec2::new(x, y) - p0).dot(d) / d.length_squared()).clamp(0.0, 1.0);
            let perp = (Vec2::new(x, y) - (p0 + d * t)).length();
            let taper = (1.0 - (2.0 * t - 1.0).powi(2)).max(0.0).sqrt();
            100.0 + 800.0 * taper * (-(perp / 1.1).powi(2)).exp() + 120.0 * gauss(x, y, 7.5, 3.5, 1.5, 1.5)
        }
        Land::Valley => 40.0 + 55.0 * x + 110.0 * (y - river_y(x)).abs(),
        Land::Plateau => {
            let r = (((x - 7.5) / 5.0).powi(2) + ((y - 3.5) / 2.4).powi(2)).sqrt();
            150.0 + 650.0 * sigmoid((1.0 - r) / 0.06) + 40.0 * gauss(x, y, 6.5, 3.2, 1.2, 0.8)
        }
        Land::Volcano => {
            let r = ((x - 7.5).powi(2) + (y - 3.5).powi(2)).sqrt();
            100.0 + 1300.0 * (1.0 - r / 5.2).max(0.0).powf(1.4) - 450.0 * gauss(x, y, 7.5, 3.5, 0.6, 0.6)
        }
        Land::Coast => {
            let d = coast_y(x) - y;
            let gentle = 55.0 * d;
            let cliff = 260.0 * sigmoid(d / 0.07) - 20.0 + 60.0 * d;
            let s = sigmoid((x - 7.5) / 0.6);
            (1.0 - s) * gentle + s * cliff + 300.0 * gauss(x, y, 4.0, 1.0, 2.5, 1.3) + 400.0 * gauss(x, y, 11.5, 1.2, 2.0, 1.2)
        }
        Land::Sinkhole => 700.0 + 25.0 * x - 30.0 * y - 260.0 * gauss(x, y, 7.5, 3.5, 1.1, 0.9) - 150.0 * gauss(x, y, 11.0, 2.2, 0.6, 0.6),
    }
}

/// Default profile ends (cm) for a landform.
fn default_ends(land: Land) -> (Vec2, Vec2) {
    let (a, b) = match land {
        Land::Hill | Land::Saddle | Land::Plateau | Land::Volcano => ((1.5, 3.5), (13.5, 3.5)),
        Land::Ridge => ((5.5, 1.0), (9.5, 6.3)),
        Land::Valley => ((7.0, 0.5), (7.0, 6.5)),
        Land::Coast => ((3.0, 6.6), (12.0, 0.5)),
        Land::Sinkhole => ((2.0, 4.5), (13.0, 3.0)),
    };
    (Vec2::new(a.0, a.1), Vec2::new(b.0, b.1))
}

/// Heights on the (NX+1) × (NY+1) grid, row-major.
pub fn grid(land: Land) -> Vec<f32> {
    let mut g = Vec::with_capacity((NX + 1) * (NY + 1));
    for j in 0..=NY {
        for i in 0..=NX {
            g.push(height(land, i as f32 / GRID as f32, j as f32 / GRID as f32));
        }
    }
    g
}

/// Contour polylines at `level` (cm coordinates) and whether each closes.
pub fn contours(g: &[f32], level: f32) -> Vec<(Vec<Vec2>, bool)> {
    let at = |i: usize, j: usize| g[j * (NX + 1) + i];
    let pt = |i: usize, j: usize| Vec2::new(i as f32, j as f32) / GRID as f32;
    // Edge ids: horizontal edge from (i, j) = 2k, vertical = 2k + 1.
    let hid = |i: usize, j: usize| 2 * (j * (NX + 1) + i) as u32;
    let vid = |i: usize, j: usize| 2 * (j * (NX + 1) + i) as u32 + 1;
    let lerp = |p: Vec2, q: Vec2, a: f32, b: f32| p + (q - p) * ((level - a) / (b - a)).clamp(0.0, 1.0);
    let mut segs: Vec<((u32, Vec2), (u32, Vec2))> = Vec::new();
    for j in 0..NY {
        for i in 0..NX {
            let v = [at(i, j), at(i + 1, j), at(i + 1, j + 1), at(i, j + 1)];
            let above = v.map(|x| x >= level);
            if above.iter().all(|&a| a) || above.iter().all(|&a| !a) {
                continue;
            }
            // Crossings on top, right, bottom, left.
            let edges = [
                (hid(i, j), pt(i, j), pt(i + 1, j), v[0], v[1]),
                (vid(i + 1, j), pt(i + 1, j), pt(i + 1, j + 1), v[1], v[2]),
                (hid(i, j + 1), pt(i + 1, j + 1), pt(i, j + 1), v[2], v[3]),
                (vid(i, j), pt(i, j + 1), pt(i, j), v[3], v[0]),
            ];
            let mut cross: Vec<(usize, (u32, Vec2))> = Vec::new();
            for (k, &(id, p, q, a, b)) in edges.iter().enumerate() {
                if (a >= level) != (b >= level) {
                    cross.push((k, (id, lerp(p, q, a, b))));
                }
            }
            if cross.len() == 2 {
                segs.push((cross[0].1, cross[1].1));
            } else if cross.len() == 4 {
                let center = v.iter().sum::<f32>() / 4.0 >= level;
                let c = |k: usize| cross[k].1;
                // Pair the crossings so the side matching the center joins.
                if above[0] == center {
                    segs.push((c(0), c(1)));
                    segs.push((c(2), c(3)));
                } else {
                    segs.push((c(0), c(3)));
                    segs.push((c(1), c(2)));
                }
            }
        }
    }
    let mut adj: HashMap<u32, Vec<usize>> = HashMap::new();
    for (k, (a, b)) in segs.iter().enumerate() {
        adj.entry(a.0).or_default().push(k);
        adj.entry(b.0).or_default().push(k);
    }
    let mut used = vec![false; segs.len()];
    let mut out = Vec::new();
    let walk = |start: usize, from: u32, used: &mut Vec<bool>| {
        let (a, b) = segs[start];
        let (first, mut cur) = if a.0 == from { (a, b) } else { (b, a) };
        let mut pts = vec![first.1, cur.1];
        used[start] = true;
        loop {
            let next = adj[&cur.0].iter().copied().find(|&k| !used[k]);
            let Some(k) = next else { break };
            used[k] = true;
            let (a, b) = segs[k];
            cur = if a.0 == cur.0 { b } else { a };
            pts.push(cur.1);
        }
        let closed = cur.0 == first.0;
        (pts, closed)
    };
    // Open chains start at the map edge (an end with one segment).
    let starts: Vec<(u32, usize)> = adj.iter().filter(|(_, v)| v.len() == 1).map(|(&e, v)| (e, v[0])).collect();
    for (e, k) in starts {
        if !used[k] {
            out.push(walk(k, e, &mut used));
        }
    }
    for k in 0..segs.len() {
        if !used[k] {
            out.push(walk(k, segs[k].0 .0, &mut used));
        }
    }
    out
}

/// Heights along A–B (cm), SAMPLES + 1 values.
pub fn profile(land: Land, a: Vec2, b: Vec2) -> Vec<f32> {
    (0..=SAMPLES).map(|k| {
        let p = a + (b - a) * (k as f32 / SAMPLES as f32);
        height(land, p.x, p.y)
    }).collect()
}

/// Can an observer at the first sample see the last one (both EYE m up)?
pub fn visible(prof: &[f32]) -> bool {
    let n = prof.len() - 1;
    let (h0, h1) = (prof[0] + EYE, prof[n] + EYE);
    (1..n).all(|k| prof[k] <= h0 + (h1 - h0) * k as f32 / n as f32)
}

/// "50.000"
pub fn thousands(n: u64) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (k, c) in s.chars().enumerate() {
        if k > 0 && (s.len() - k) % 3 == 0 {
            out.push('.');
        }
        out.push(c);
    }
    out
}

/// "620 m", "3,1 km", "1.250 km".
pub fn length_text(m: f32) -> String {
    if m < 1000.0 {
        format!("{} m", num(m, if m < 10.0 { 1 } else { 0 }))
    } else {
        let km = m / 1000.0;
        if km >= 1000.0 {
            format!("{} km", thousands(km.round() as u64))
        } else {
            let t = num(km, if km < 10.0 { 2 } else if km < 100.0 { 1 } else { 0 });
            let t = if t.contains(',') { t.trim_end_matches('0').trim_end_matches(',').to_string() } else { t };
            format!("{t} km")
        }
    }
}

/// Map scale class (curriculum's grouping).
pub fn scale_class(denominator: u32) -> &'static str {
    match denominator {
        0..=20_000 => "Plan",
        20_001..=200_000 => "Büyük ölçekli harita",
        200_001..=500_000 => "Orta ölçekli harita",
        _ => "Küçük ölçekli harita",
    }
}

// --- Panel -----------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Mode {
    Contour,
    Scale,
}

const MODES: [(Mode, &str); 2] = [(Mode::Contour, "Eş yükselti ve profil"), (Mode::Scale, "Ölçek")];

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum TopoPress {
    Move,
    Close,
    Slider(usize),
    /// Dragging profile end 0 (A) or 1 (B).
    Handle(usize),
    Stamp,
    Other,
}

pub struct Topo {
    pub position: Vec2,
    mode: Mode,
    land: Land,
    ends: [Vec2; 2],
    interval_i: usize,
    map_scale_i: usize,
    scale_i: usize,
    length_cm: f32,
    /// Hypsometric tints, height labels.
    tint: bool,
    labels: bool,
    /// Cached height grid of `land`.
    grid: Vec<f32>,
}

impl Topo {
    pub fn new(screen_size: Vec2) -> Self {
        let land = Land::Hill;
        let (a, b) = default_ends(land);
        let mut t = Self {
            position: Vec2::ZERO,
            mode: Mode::Contour,
            land,
            ends: [a, b],
            interval_i: 2,
            map_scale_i: 2,
            scale_i: 6,
            length_cm: 4.0,
            tint: true,
            labels: true,
            grid: grid(land),
        };
        let size = Vec2::new(t.panel_width(), t.panel_height());
        t.position = Vec2::new((screen_size.x - size.x) / 2.0, ((screen_size.y - 120.0 - size.y) / 2.0).max(12.0));
        t
    }

    pub fn mode_name(&self) -> &'static str {
        match self.mode {
            Mode::Contour => LANDS.iter().find(|(l, _)| *l == self.land).map_or("Harita", |(_, n)| *n),
            Mode::Scale => "Ölçek",
        }
    }

    fn set_land(&mut self, land: Land) {
        self.land = land;
        self.grid = grid(land);
        let (a, b) = default_ends(land);
        self.ends = [a, b];
    }

    fn interval(&self) -> f32 {
        INTERVALS[self.interval_i]
    }

    fn map_scale(&self) -> u32 {
        MAP_SCALES[self.map_scale_i]
    }

    fn scale(&self) -> u32 {
        SCALES[self.scale_i]
    }

    // --- Layout ----------------------------------------------------------

    fn slot_heights() -> [f32; 7] {
        let presets = 4.0 * BTN_H + 3.0 * GAP;
        [BTN_H, presets, BTN_H, BTN_H, VIEW_H - presets - 5.0 * BTN_H - 6.0 * GAP, BTN_H, BTN_H]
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

    fn preset_rect(&self, k: usize) -> (Vec2, Vec2) {
        let (pos, size) = self.slot_rect(1);
        let w = (size.x - GAP) / 2.0;
        (pos + Vec2::new((k % 2) as f32 * (w + GAP), (k / 2) as f32 * (BTN_H + GAP)), Vec2::new(w, BTN_H))
    }

    fn slider_track(&self, k: usize) -> (f32, f32, f32) {
        let (pos, size) = self.slot_rect(2 + k);
        (pos.x + LABEL_W, pos.x + size.x - 20.0, pos.y + size.y / 2.0)
    }

    fn stamp_rect(&self) -> (Vec2, Vec2) {
        self.slot_rect(6)
    }

    // --- Input -----------------------------------------------------------

    pub fn contains(&self, p: Vec2) -> bool {
        rect_contains((self.position, Vec2::new(self.panel_width(), self.panel_height())), p)
    }

    pub fn drag_to(&mut self, p: Vec2, grab_offset: Vec2) {
        self.position = p - grab_offset;
    }

    pub fn press_at(&mut self, p: Vec2) -> TopoPress {
        if rect_contains(self.close_rect(), p) {
            return TopoPress::Close;
        }
        if rect_contains(self.header_rect(), p) {
            return TopoPress::Move;
        }
        if rect_contains(self.stamp_rect(), p) {
            return TopoPress::Stamp;
        }
        if let Some(k) = (0..MODES.len()).find(|&k| rect_contains(self.mode_rect(k), p)) {
            self.mode = MODES[k].0;
            return TopoPress::Other;
        }
        if let Some(k) = (0..8).find(|&k| rect_contains(self.preset_rect(k), p)) {
            match self.mode {
                Mode::Contour => self.set_land(LANDS[k].0),
                Mode::Scale => self.scale_i = SCALES.iter().position(|&s| s == SCALE_PRESETS[k]).unwrap_or(0),
            }
            return TopoPress::Other;
        }
        for k in 0..2 {
            if rect_contains(self.slot_rect(2 + k), p) {
                self.set_slider(k, p.x);
                return TopoPress::Slider(k);
            }
        }
        if self.mode == Mode::Contour {
            if rect_contains(self.half(5, 0), p) {
                self.tint = !self.tint;
                return TopoPress::Other;
            }
            if rect_contains(self.half(5, 1), p) {
                self.labels = !self.labels;
                return TopoPress::Other;
            }
            let (origin, px) = map_frame(self.view_rect());
            if rect_contains((origin, Vec2::new(MAP_W, MAP_H) * px), p) {
                // The nearer end follows the finger.
                let cm = (p - origin) / px;
                let k = if self.ends[0].distance(cm) <= self.ends[1].distance(cm) { 0 } else { 1 };
                self.drag_handle(k, p);
                return TopoPress::Handle(k);
            }
        }
        TopoPress::Other
    }

    pub fn drag_handle(&mut self, k: usize, p: Vec2) {
        let (origin, px) = map_frame(self.view_rect());
        let cm = ((p - origin) / px).clamp(Vec2::ZERO, Vec2::new(MAP_W, MAP_H));
        // Keep the two ends apart so the profile has a length.
        if cm.distance(self.ends[1 - k]) > 0.3 {
            self.ends[k] = cm;
        }
    }

    pub fn set_slider(&mut self, k: usize, x: f32) {
        let (x0, x1, _) = self.slider_track(k);
        let u = ((x - x0) / (x1 - x0)).clamp(0.0, 1.0);
        let pick = |n: usize| (u * (n - 1) as f32).round() as usize;
        match (self.mode, k) {
            (Mode::Contour, 0) => self.interval_i = pick(INTERVALS.len()),
            (Mode::Contour, _) => self.map_scale_i = pick(MAP_SCALES.len()),
            (Mode::Scale, 0) => self.scale_i = pick(SCALES.len()),
            (Mode::Scale, _) => self.length_cm = (1.0 + u * 59.0).round() / 2.0,
        }
    }

    fn slider_fraction(&self, k: usize) -> f32 {
        let f = |i: usize, n: usize| i as f32 / (n - 1) as f32;
        match (self.mode, k) {
            (Mode::Contour, 0) => f(self.interval_i, INTERVALS.len()),
            (Mode::Contour, _) => f(self.map_scale_i, MAP_SCALES.len()),
            (Mode::Scale, 0) => f(self.scale_i, SCALES.len()),
            (Mode::Scale, _) => (self.length_cm * 2.0 - 1.0) / 59.0,
        }
    }

    fn slider_text(&self, k: usize) -> String {
        match (self.mode, k) {
            (Mode::Contour, 0) => format!("Aralık {} m", num(self.interval(), 0)),
            (Mode::Contour, _) => format!("1/{}", thousands(self.map_scale() as u64)),
            (Mode::Scale, 0) => format!("1/{}", thousands(self.scale() as u64)),
            (Mode::Scale, _) => format!("Harita {} cm", num(self.length_cm, 1)),
        }
    }

    // --- Scenes ----------------------------------------------------------

    fn scene(&self, rect: (Vec2, Vec2), ink: bool) -> Vec<Mark> {
        match self.mode {
            Mode::Contour => self.contour_scene(rect, ink),
            Mode::Scale => self.scale_scene(rect),
        }
    }

    fn levels(&self) -> Vec<f32> {
        let (lo, hi) = self.grid.iter().fold((f32::INFINITY, f32::NEG_INFINITY), |(a, b), &h| (a.min(h), b.max(h)));
        let e = self.interval();
        let first = (lo.max(0.0) / e).ceil() as i32;
        let last = (hi / e).floor() as i32;
        (first..=last).map(|k| k as f32 * e).filter(|&l| l > lo && l < hi).collect()
    }

    fn contour_scene(&self, rect: (Vec2, Vec2), ink: bool) -> Vec<Mark> {
        let mut m = Vec::new();
        let (origin, px) = map_frame(rect);
        let to_screen = |p: Vec2| origin + p * px;
        let size = Vec2::new(MAP_W, MAP_H) * px;
        let cell = px / GRID as f32;
        // Tints: runs of equal band per grid row.
        if self.tint {
            let band = |h: f32| BANDS.iter().position(|(top, _)| h < *top).unwrap_or(BANDS.len() - 1);
            for j in 0..NY {
                let mut i = 0;
                while i < NX {
                    let hc = |i: usize| (self.grid[j * (NX + 1) + i] + self.grid[(j + 1) * (NX + 1) + i + 1]) / 2.0;
                    let b = band(hc(i));
                    let start = i;
                    while i < NX && band(hc(i)) == b {
                        i += 1;
                    }
                    let tl = origin + Vec2::new(start as f32 * cell, j as f32 * cell);
                    let br = origin + Vec2::new(i as f32 * cell, (j + 1) as f32 * cell);
                    let mut col = BANDS[b].1;
                    col[3] = 0.85;
                    m.push(Mark::Tri { a: tl, b: Vec2::new(br.x, tl.y), c: br, style: screen(col) });
                    m.push(Mark::Tri { a: tl, b: br, c: Vec2::new(tl.x, br.y), style: screen(col) });
                }
            }
        }
        let frame = vec![origin, origin + Vec2::new(size.x, 0.0), origin + size, origin + Vec2::new(0.0, size.y), origin];
        m.push(Mark::line(frame, 1.6, inked(COLOR_LINE)));
        let contour_color = if self.tint { COLOR_CONTOUR } else { COLOR_CONTOUR_PLAIN };
        let e = self.interval();
        let mut placed: Vec<Vec2> = Vec::new();
        for level in self.levels() {
            let index = (level / (5.0 * e)).fract().abs() < 1e-4;
            let coast = level == 0.0;
            for (pts, closed) in contours(&self.grid, level) {
                let sp: Vec<Vec2> = pts.iter().map(|&p| to_screen(p)).collect();
                let w = if coast { 2.6 } else if index { 2.2 } else { 1.2 };
                let len: f32 = sp.windows(2).map(|s| s[0].distance(s[1])).sum();
                if len < 6.0 {
                    continue;
                }
                m.push(Mark::line(sp.clone(), w, inked(if coast { COLOR_WATER } else { contour_color })));
                // Depression: ticks pointing downhill.
                if closed {
                    let c = pts.iter().copied().sum::<Vec2>() / pts.len() as f32;
                    if height(self.land, c.x, c.y) < level {
                        let mut acc = 0.0;
                        for k in 1..pts.len() {
                            acc += sp[k].distance(sp[k - 1]);
                            if acc >= 22.0 {
                                acc = 0.0;
                                let p = pts[k];
                                let gr = Vec2::new(
                                    height(self.land, p.x + 0.02, p.y) - height(self.land, p.x - 0.02, p.y),
                                    height(self.land, p.x, p.y + 0.02) - height(self.land, p.x, p.y - 0.02),
                                );
                                let down = -gr.normalize_or_zero();
                                m.push(Mark::line(vec![sp[k], sp[k] + down * 7.0], 1.4, inked(contour_color)));
                            }
                        }
                    }
                }
                // A label where no other label is near.
                let spot = [2, 1, 3, 0].iter().map(|q| sp[sp.len() * q / 4]).find(|p| placed.iter().all(|o| o.distance(*p) > 44.0));
                if let (true, Some(mid)) = (self.labels && len > 110.0, spot) {
                    placed.push(mid);
                    m.push(Mark::text(num(level, 0), mid + Vec2::new(3.0, -15.0), 12.0, inked(if self.tint { COLOR_TEXT } else { contour_color }), Anchor::Left));
                }
            }
        }
        // Landform extras.
        if self.land == Land::Valley {
            let river: Vec<Vec2> = (0..=60).map(|k| {
                let x = MAP_W * k as f32 / 60.0;
                to_screen(Vec2::new(x, river_y(x)))
            }).collect();
            m.push(Mark::line(river, 2.4, inked(COLOR_WATER)));
            let p = to_screen(Vec2::new(2.2, river_y(2.2)));
            m.push(Mark::arrow(p + Vec2::new(40.0, 22.0), p + Vec2::new(-10.0, 22.0), 1.6, inked(COLOR_WATER)));
            m.push(Mark::text("Akarsu", p + Vec2::new(15.0, 28.0), 13.0, inked(COLOR_WATER), Anchor::Center));
        }
        if self.land == Land::Coast {
            m.push(Mark::text("Deniz", to_screen(Vec2::new(7.5, 6.3)), 15.0, inked(COLOR_WATER), Anchor::Center));
            m.push(Mark::text("Alçak kıyı", to_screen(Vec2::new(2.5, coast_y(2.5) + 0.25)), 13.0, inked(COLOR_TEXT), Anchor::Center));
            m.push(Mark::text("Falez", to_screen(Vec2::new(12.0, coast_y(12.0) + 0.25)), 13.0, inked(COLOR_TEXT), Anchor::Center));
        }
        // Summit.
        let (top_k, top_h) = self.grid.iter().enumerate().fold((0, f32::NEG_INFINITY), |acc, (k, &h)| if h > acc.1 { (k, h) } else { acc });
        let (ti, tj) = (top_k % (NX + 1), top_k / (NX + 1));
        let top = to_screen(Vec2::new(ti as f32, tj as f32) / GRID as f32);
        // Only a real summit, not the highest edge of a slope.
        let inner = ti > 2 && ti < NX - 2 && tj > 2 && tj < NY - 2;
        let tri = vec![top + Vec2::new(0.0, -6.0), top + Vec2::new(5.5, 4.0), top + Vec2::new(-5.5, 4.0), top + Vec2::new(0.0, -6.0)];
        if inner {
            m.push(Mark::line(tri, 1.8, inked(COLOR_TEXT)));
            m.push(Mark::text(num(top_h, 0), top + Vec2::new(8.0, -4.0), 13.0, inked(COLOR_TEXT), Anchor::Left));
        }
        // Profile line A–B.
        let (a, b) = (to_screen(self.ends[0]), to_screen(self.ends[1]));
        m.push(Mark::line(vec![a, b], 2.4, inked(COLOR_PICK)));
        for (p, name, other) in [(a, "A", b), (b, "B", a)] {
            m.push(Mark::Dot { c: p, r: 7.0, style: inked(COLOR_PICK), filled: !ink });
            let away = (p - other).normalize_or_zero();
            m.push(Mark::text(name, p + away * 28.0 + Vec2::new(0.0, -8.0), 15.0, inked(COLOR_PICK), Anchor::Center));
        }
        if !ink {
            m.push(Mark::Dot { c: a, r: 18.0, style: screen(COLOR_PICK), filled: false });
            m.push(Mark::Dot { c: b, r: 18.0, style: screen(COLOR_PICK), filled: false });
        }
        m.push(Mark::text(format!("Ölçek 1/{}   Eş yükselti aralığı {} m", thousands(self.map_scale() as u64), num(e, 0)), rect.0 + Vec2::new(20.0, 10.0), 14.0, inked(COLOR_TEXT_DIM), Anchor::Left));
        self.profile_marks(&mut m, rect, origin.y + size.y);
        m
    }

    /// Real horizontal length of A–B (m).
    fn ab_meters(&self) -> f32 {
        self.ends[0].distance(self.ends[1]) * self.map_scale() as f32 / 100.0
    }

    fn profile_marks(&self, m: &mut Vec<Mark>, rect: (Vec2, Vec2), map_bottom: f32) {
        let prof = profile(self.land, self.ends[0], self.ends[1]);
        let left = rect.0.x + 64.0;
        let right = rect.0.x + rect.1.x - 24.0;
        let top = map_bottom + 34.0;
        let bottom = rect.0.y + rect.1.y - 24.0;
        if bottom - top < 40.0 {
            return;
        }
        let (lo, hi) = prof.iter().fold((f32::INFINITY, f32::NEG_INFINITY), |(a, b), &h| (a.min(h), b.max(h)));
        let step = if hi - lo.min(0.0) > 900.0 { 500.0 } else if hi - lo.min(0.0) > 400.0 { 200.0 } else { 100.0 };
        let y_lo = (lo.min(0.0) / 100.0).floor() * 100.0;
        let y_hi = (hi / step - 0.02).ceil() * step;
        let y_of = |h: f32| bottom - (bottom - top) * (h - y_lo) / (y_hi - y_lo);
        let x_of = |k: usize| left + (right - left) * k as f32 / SAMPLES as f32;
        // Axes and ticks.
        let mut t = (y_lo / step).ceil() * step;
        while t <= y_hi + 1.0 {
            m.push(Mark::line(vec![Vec2::new(left, y_of(t)), Vec2::new(right, y_of(t))], 1.0, screen(COLOR_GRID)));
            m.push(Mark::text(num(t, 0), Vec2::new(left - 8.0, y_of(t) - 7.0), 12.0, inked(COLOR_TEXT_DIM), Anchor::Right));
            t += step;
        }
        m.push(Mark::line(vec![Vec2::new(left, top - 6.0), Vec2::new(left, bottom), Vec2::new(right, bottom)], 1.6, inked(COLOR_LINE)));
        m.push(Mark::text("m", Vec2::new(left - 8.0, top - 26.0), 12.0, inked(COLOR_TEXT_DIM), Anchor::Right));
        // Fill under the profile (sea below 0).
        for k in 0..SAMPLES {
            let (p, q) = (Vec2::new(x_of(k), y_of(prof[k])), Vec2::new(x_of(k + 1), y_of(prof[k + 1])));
            let (pb, qb) = (Vec2::new(p.x, bottom), Vec2::new(q.x, bottom));
            m.push(Mark::Tri { a: p, b: q, c: qb, style: screen(COLOR_PROFILE_FILL) });
            m.push(Mark::Tri { a: p, b: qb, c: pb, style: screen(COLOR_PROFILE_FILL) });
            if prof[k] < 0.0 || prof[k + 1] < 0.0 {
                let z = y_of(0.0);
                m.push(Mark::Tri { a: Vec2::new(p.x, z), b: Vec2::new(q.x, z), c: Vec2::new(q.x, p.y.max(z)), style: screen(COLOR_SEA_FILL) });
            }
        }
        if y_lo < 0.0 {
            m.push(Mark::dashed(vec![Vec2::new(left, y_of(0.0)), Vec2::new(right, y_of(0.0))], 1.2, inked(COLOR_WATER)));
        }
        let pts: Vec<Vec2> = (0..=SAMPLES).map(|k| Vec2::new(x_of(k), y_of(prof[k]))).collect();
        m.push(Mark::line(pts, 2.4, inked(COLOR_LINE)));
        // Where the line crosses each contour.
        let levels = self.levels();
        for k in 0..SAMPLES {
            for &l in &levels {
                if (prof[k] < l) != (prof[k + 1] < l) {
                    let s = (l - prof[k]) / (prof[k + 1] - prof[k]);
                    let x = x_of(k) + (x_of(k + 1) - x_of(k)) * s;
                    m.push(Mark::Dot { c: Vec2::new(x, y_of(l)), r: 2.5, style: screen(COLOR_PICK), filled: true });
                }
            }
        }
        // Line of sight.
        let see = visible(&prof);
        let (sa, sb) = (Vec2::new(left, y_of(prof[0] + EYE)), Vec2::new(right, y_of(prof[SAMPLES] + EYE)));
        m.push(Mark::dashed(vec![sa, sb], 1.4, inked(if see { COLOR_SEE } else { COLOR_PICK })));
        m.push(Mark::text("A", Vec2::new(left + 6.0, bottom + 4.0), 13.0, inked(COLOR_PICK), Anchor::Left));
        m.push(Mark::text("B", Vec2::new(right - 6.0, bottom + 4.0), 13.0, inked(COLOR_PICK), Anchor::Right));
        m.push(Mark::text(length_text(self.ab_meters()), Vec2::new((left + right) / 2.0, bottom + 4.0), 12.0, inked(COLOR_TEXT_DIM), Anchor::Center));
        m.push(Mark::text(format!("Profil A-B (dikey abartma ×{})", num(self.exaggeration(&prof, right - left, bottom - top, y_hi - y_lo), 0)), Vec2::new(left + 6.0, top - 26.0), 13.0, inked(COLOR_TEXT_DIM), Anchor::Left));
    }

    /// How much taller the profile is drawn than true scale.
    fn exaggeration(&self, _prof: &[f32], w_px: f32, h_px: f32, range_m: f32) -> f32 {
        let horiz = w_px / self.ab_meters().max(1.0);
        let vert = h_px / range_m.max(1.0);
        (vert / horiz).max(1.0)
    }

    fn scale_scene(&self, rect: (Vec2, Vec2)) -> Vec<Mark> {
        let mut m = Vec::new();
        let d = self.scale();
        let x0 = rect.0.x + 40.0;
        let w = rect.1.x - 80.0;
        let y = |f: f32| rect.0.y + rect.1.y * f;
        let unit_m = d as f32 / 100.0;
        m.push(Mark::text(format!("Kesir ölçek 1/{}", thousands(d as u64)), Vec2::new(x0, y(0.04)), 24.0, inked(COLOR_TEXT), Anchor::Left));
        m.push(Mark::text(format!("Haritada 1 cm = gerçekte {} cm = {}", thousands(d as u64), length_text(unit_m)), Vec2::new(x0, y(0.04) + 38.0), 16.0, inked(COLOR_TEXT_DIM), Anchor::Left));
        // Line scale: one subdivided cm left of 0, five cm to the right.
        let cm = 80.0;
        let base = y(0.30);
        let zero = x0 + 20.0 + cm;
        m.push(Mark::text("Çizgi ölçek (1 bölme = 1 cm)", Vec2::new(x0, base - 52.0), 15.0, inked(COLOR_TEXT_DIM), Anchor::Left));
        let bar_h = 12.0;
        for k in -1..5 {
            let xa = zero + k as f32 * cm;
            if k >= 0 && k % 2 == 0 {
                m.push(Mark::Tri { a: Vec2::new(xa, base), b: Vec2::new(xa + cm, base), c: Vec2::new(xa + cm, base + bar_h), style: screen(COLOR_LINE) });
                m.push(Mark::Tri { a: Vec2::new(xa, base), b: Vec2::new(xa + cm, base + bar_h), c: Vec2::new(xa, base + bar_h), style: screen(COLOR_LINE) });
            }
        }
        for s in 0..5 {
            if s % 2 == 0 {
                let xa = zero - cm + s as f32 * cm / 5.0;
                let xb = xa + cm / 5.0;
                m.push(Mark::Tri { a: Vec2::new(xa, base), b: Vec2::new(xb, base), c: Vec2::new(xb, base + bar_h), style: screen(COLOR_LINE) });
                m.push(Mark::Tri { a: Vec2::new(xa, base), b: Vec2::new(xb, base + bar_h), c: Vec2::new(xa, base + bar_h), style: screen(COLOR_LINE) });
            }
        }
        let (l, r) = (zero - cm, zero + 5.0 * cm);
        m.push(Mark::line(vec![Vec2::new(l, base), Vec2::new(r, base), Vec2::new(r, base + bar_h), Vec2::new(l, base + bar_h), Vec2::new(l, base)], 1.6, inked(COLOR_LINE)));
        for s in 1..5 {
            let x = zero - cm + s as f32 * cm / 5.0;
            m.push(Mark::line(vec![Vec2::new(x, base), Vec2::new(x, base + bar_h * 0.5)], 1.2, inked(COLOR_LINE)));
        }
        for k in -1..=5 {
            let x = zero + k as f32 * cm;
            m.push(Mark::line(vec![Vec2::new(x, base - 6.0), Vec2::new(x, base + bar_h)], 1.6, inked(COLOR_LINE)));
            let v = (k as f32).abs() * unit_m;
            let label = if k == 0 { "0".to_string() } else { length_text(v) };
            m.push(Mark::text(label, Vec2::new(x, base - 28.0), 13.0, inked(COLOR_TEXT), Anchor::Center));
        }
        // Map length → real length.
        let my = y(0.52);
        let avail = w - 40.0;
        let full = self.length_cm * cm;
        let shrink = (avail / full).min(1.0);
        let (a, b) = (Vec2::new(x0 + 20.0, my), Vec2::new(x0 + 20.0 + full * shrink, my));
        m.push(Mark::line(vec![a, b], 4.0, inked(COLOR_PICK)));
        for p in [a, b] {
            m.push(Mark::line(vec![p - Vec2::new(0.0, 10.0), p + Vec2::new(0.0, 10.0)], 2.0, inked(COLOR_PICK)));
        }
        let note = if shrink < 1.0 { " (küçültülmüş)" } else { "" };
        m.push(Mark::text(format!("Haritada {} cm{note}", num(self.length_cm, 1)), Vec2::new(a.x, my - 36.0), 15.0, inked(COLOR_PICK), Anchor::Left));
        m.push(Mark::text(format!("Gerçek uzunluk = {} cm × {} = {}", num(self.length_cm, 1), thousands(d as u64), length_text(self.length_cm * unit_m)), Vec2::new(a.x, my + 18.0), 16.0, inked(COLOR_TEXT), Anchor::Left));
        // Scale classes on a log axis.
        let cy = y(0.76);
        let (lo, hi) = (3.0f32, (2e7f32).log10());
        let x_of = |den: f32| x0 + w * (den.log10() - lo) / (hi - lo);
        let classes = [(1e3, 2e4, "Plan"), (2e4, 2e5, "Büyük ölçekli"), (2e5, 5e5, "Orta"), (5e5, 2e7, "Küçük ölçekli")];
        for (k, (a_den, b_den, name)) in classes.iter().enumerate() {
            let (xa, xb) = (x_of(*a_den), x_of(*b_den));
            let shade = [0.45, 0.72, 1.0, 0.16 + 0.12 * (k % 2) as f32];
            m.push(Mark::Tri { a: Vec2::new(xa, cy), b: Vec2::new(xb, cy), c: Vec2::new(xb, cy + 30.0), style: screen(shade) });
            m.push(Mark::Tri { a: Vec2::new(xa, cy), b: Vec2::new(xb, cy + 30.0), c: Vec2::new(xa, cy + 30.0), style: screen(shade) });
            m.push(Mark::line(vec![Vec2::new(xa, cy), Vec2::new(xa, cy + 30.0)], 1.4, inked(COLOR_LINE)));
            m.push(Mark::text(*name, Vec2::new((xa + xb) / 2.0, cy + 8.0), 13.0, inked(COLOR_TEXT), Anchor::Center));
        }
        m.push(Mark::line(vec![Vec2::new(x0, cy), Vec2::new(x0 + w, cy), Vec2::new(x0 + w, cy + 30.0), Vec2::new(x0, cy + 30.0), Vec2::new(x0, cy)], 1.4, inked(COLOR_LINE)));
        for (den, label) in [(2e4, "1/20.000"), (2e5, "1/200.000"), (5e5, "1/500.000")] {
            m.push(Mark::text(label, Vec2::new(x_of(den), cy + 36.0), 11.0, inked(COLOR_TEXT_DIM), Anchor::Center));
        }
        let mx = x_of(d as f32);
        m.push(Mark::arrow(Vec2::new(mx, cy - 26.0), Vec2::new(mx, cy - 2.0), 2.4, inked(COLOR_PICK)));
        m.push(Mark::text("← ayrıntı artar", Vec2::new(x0, cy - 24.0), 13.0, screen(COLOR_TEXT_DIM), Anchor::Left));
        m.push(Mark::text("gösterilen alan genişler →", Vec2::new(x0 + w, cy - 24.0), 13.0, screen(COLOR_TEXT_DIM), Anchor::Right));
        // Türkiye at this scale.
        let tr_cm = TURKIYE_KM * 100_000.0 / d as f32;
        let tr = if tr_cm >= 100.0 { format!("{} m", num(tr_cm / 100.0, if tr_cm < 1000.0 { 1 } else { 0 })) } else { format!("{} cm", num(tr_cm, 1)) };
        m.push(Mark::text(format!("Türkiye doğu-batı yaklaşık 1.565 km: bu ölçekte haritada {tr}"), Vec2::new(x0, y(0.93)), 15.0, inked(COLOR_TEXT_DIM), Anchor::Left));
        m
    }

    // --- Ink -------------------------------------------------------------

    pub fn stamp_lines(&self, screen_size: Vec2, ink: [f32; 4]) -> Vec<InkLine> {
        let size = Vec2::new(STAMP_W.min(screen_size.x - 160.0), STAMP_H.min(screen_size.y - 240.0));
        let top_left = Vec2::new((screen_size.x - size.x) / 2.0, ((screen_size.y - 130.0 - size.y) / 2.0).max(20.0));
        marks::to_ink(&self.scene((top_left, size), true), ink)
    }

    // --- Drawing ---------------------------------------------------------

    fn result_lines(&self) -> Vec<(String, [f32; 4])> {
        match self.mode {
            Mode::Contour => {
                let prof = profile(self.land, self.ends[0], self.ends[1]);
                let (ha, hb) = (prof[0], prof[SAMPLES]);
                let dist = self.ab_meters();
                let dh = hb - ha;
                let top = prof.iter().copied().fold(f32::NEG_INFINITY, f32::max);
                let see = visible(&prof);
                let h = |v: f32| if v < 0.0 { "deniz".to_string() } else { format!("{} m", num(v, 0)) };
                vec![
                    (format!("A {} · B {} · fark {} m", h(ha), h(hb), num(dh.abs(), 0)), COLOR_TEXT),
                    (format!("AB haritada {} cm → gerçekte {}", num(self.ends[0].distance(self.ends[1]), 1), length_text(dist)), COLOR_TEXT),
                    (format!("Ortalama eğim = {} / {} = %{}", num(dh.abs(), 0), num(dist, 0), num(dh.abs() / dist.max(1.0) * 100.0, 1)), COLOR_TEXT),
                    (format!("Profilde en yüksek nokta: {} m", num(top, 0)), COLOR_TEXT),
                    (if see { "A'dan B görülür.".to_string() } else { "A'dan B görülmez (arada yükselti var).".to_string() }, if see { COLOR_SEE } else { COLOR_PICK }),
                ]
            }
            Mode::Scale => {
                let d = self.scale() as f32;
                let km2 = d * d / 1e10;
                let area = if km2 < 0.01 { format!("{} m²", num(km2 * 1e6, 0)) } else if km2 < 100.0 { format!("{} km²", num(km2, 2)) } else { format!("{} km²", thousands(km2.round() as u64)) };
                vec![
                    (scale_class(self.scale()).to_string(), COLOR_SLIDER),
                    (format!("Haritada 1 cm² = gerçekte {area}"), COLOR_TEXT),
                    ("Payda küçüldükçe ölçek büyür,".into(), COLOR_TEXT_DIM),
                    ("ayrıntı artar, gösterilen alan küçülür.".into(), COLOR_TEXT_DIM),
                    ("Gerçek = Harita × Payda".into(), COLOR_TEXT_DIM),
                ]
            }
        }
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
        font_atlas.push_text("Harita ve topoğrafya", header_pos + Vec2::new(PADDING, 10.0), 16.0, COLOR_TEXT, gv, gi);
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

        for (k, (mode, name)) in MODES.iter().enumerate() {
            button(self.mode_rect(k), name, if *mode == self.mode { COLOR_KEY_ACTIVE } else { COLOR_KEY_IDLE }, font_atlas, v, i, gv, gi);
        }
        for k in 0..8 {
            let (label, active) = match self.mode {
                Mode::Contour => (LANDS[k].1.to_string(), LANDS[k].0 == self.land),
                Mode::Scale => (format!("1/{}", thousands(SCALE_PRESETS[k] as u64)), SCALE_PRESETS[k] == self.scale()),
            };
            button(self.preset_rect(k), &label, if active { COLOR_KEY_ACTIVE } else { COLOR_KEY_IDLE }, font_atlas, v, i, gv, gi);
        }
        for k in 0..2 {
            let (pos, size) = self.slot_rect(2 + k);
            push_rect(pos, size, COLOR_FIELD, v, i);
            font_atlas.push_text(&self.slider_text(k), pos + Vec2::new(12.0, 14.0), 16.0, COLOR_TEXT, gv, gi);
            let (x0, x1, y) = self.slider_track(k);
            let x = x0 + (x1 - x0) * self.slider_fraction(k).clamp(0.0, 1.0);
            push_line(Vec2::new(x0, y), Vec2::new(x1, y), 4.0, COLOR_KEY_IDLE, v, i);
            push_line(Vec2::new(x0, y), Vec2::new(x, y), 4.0, COLOR_SLIDER, v, i);
            push_circle(Vec2::new(x, y), 11.0, COLOR_TEXT, 20, v, i);
        }
        let (rpos, rsize) = self.slot_rect(4);
        push_rect(rpos, rsize, COLOR_FIELD, v, i);
        for (k, (line, color)) in self.result_lines().iter().enumerate() {
            let mut h = 15.0;
            while font_atlas.measure(line, h) > rsize.x - 24.0 && h > 11.0 {
                h -= 0.5;
            }
            push_rich(font_atlas, line, rpos + Vec2::new(12.0, 10.0 + k as f32 * 24.0), h, *color, Anchor::Left, gv, gi);
        }
        if self.mode == Mode::Contour {
            button(self.half(5, 0), "Renkli", if self.tint { COLOR_KEY_ACTIVE } else { COLOR_KEY_IDLE }, font_atlas, v, i, gv, gi);
            button(self.half(5, 1), "Yükselti değerleri", if self.labels { COLOR_KEY_ACTIVE } else { COLOR_KEY_IDLE }, font_atlas, v, i, gv, gi);
        } else {
            let (pos, _) = self.slot_rect(5);
            font_atlas.push_text("Hazır ölçeklere ya da kaydırıcıya dokunun", pos + Vec2::new(8.0, 14.0), 14.0, COLOR_TEXT_OFF, gv, gi);
        }
        button(self.stamp_rect(), "Tahtaya bas", COLOR_KEY_STAMP, font_atlas, v, i, gv, gi);
    }
}

/// Map origin (top-left, screen) and px per cm inside a view/stamp rect.
fn map_frame(rect: (Vec2, Vec2)) -> (Vec2, f32) {
    let px = ((rect.1.x - 40.0) / MAP_W).min((rect.1.y - 200.0) / MAP_H);
    (rect.0 + Vec2::new((rect.1.x - MAP_W * px) / 2.0, 34.0), px)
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
    fn numbers_and_scale() {
        assert_eq!(thousands(50_000), "50.000");
        assert_eq!(thousands(1_000_000), "1.000.000");
        assert_eq!(thousands(999), "999");
        assert_eq!(length_text(500.0), "500 m");
        assert_eq!(length_text(3100.0), "3,1 km");
        assert_eq!(length_text(1000.0), "1 km");
        assert_eq!(length_text(2250.0), "2,25 km");
        assert_eq!(length_text(1_565_000.0), "1.565 km");
        assert_eq!(scale_class(10_000), "Plan");
        assert_eq!(scale_class(50_000), "Büyük ölçekli harita");
        assert_eq!(scale_class(250_000), "Orta ölçekli harita");
        assert_eq!(scale_class(1_000_000), "Küçük ölçekli harita");
    }

    #[test]
    fn contours_close_around_a_hill_and_mark_a_crater() {
        let g = grid(Land::Hill);
        // A 500 m line around the 1000 m summit: one closed ring.
        let c = contours(&g, 500.0);
        assert_eq!(c.len(), 1);
        assert!(c[0].1, "closed");
        // Every point is on the 500 m level.
        for p in &c[0].0 {
            assert!((height(Land::Hill, p.x, p.y) - 500.0).abs() < 25.0, "{p:?}");
        }
        // Volcano: the crater's inner ring encloses lower ground.
        let g = grid(Land::Volcano);
        let rings = contours(&g, 1000.0);
        assert!(rings.len() >= 2, "{}", rings.len());
        let inner = rings.iter().any(|(pts, closed)| {
            let c = pts.iter().copied().sum::<Vec2>() / pts.len() as f32;
            *closed && height(Land::Volcano, c.x, c.y) < 1000.0
        });
        assert!(inner);
        // Coast: there is sea and a coastline.
        let g = grid(Land::Coast);
        assert!(g.iter().any(|&h| h < 0.0));
        assert!(!contours(&g, 0.0).is_empty());
    }

    #[test]
    fn profile_and_line_of_sight() {
        // Across the hill: the summit blocks the view.
        let (a, b) = default_ends(Land::Hill);
        let prof = profile(Land::Hill, a, b);
        assert!(!visible(&prof));
        assert!(prof.iter().copied().fold(0.0, f32::max) > 950.0);
        // Up the gentle side only: visible.
        let prof = profile(Land::Hill, Vec2::new(2.0, 3.5), Vec2::new(7.0, 3.5));
        assert!(visible(&prof));
        assert!(visible(&[100.0, 120.0, 150.0]));
        assert!(!visible(&[100.0, 300.0, 100.0]));
    }

    #[test]
    fn panel_presses_and_stamps() {
        let mut t = Topo::new(SCREEN);
        assert!(t.position.x >= 0.0 && t.position.x + t.panel_width() <= SCREEN.x);
        assert!(t.position.y + t.panel_height() <= SCREEN.y - 75.0);
        assert!(Topo::slot_heights()[4] >= 120.0, "{}", Topo::slot_heights()[4]);
        let c = |r: (Vec2, Vec2)| r.0 + r.1 / 2.0;
        // Dragging on the map moves the nearer end.
        let (origin, px) = map_frame(t.view_rect());
        let p = origin + Vec2::new(2.0, 1.0) * px;
        assert_eq!(t.press_at(p), TopoPress::Handle(0));
        assert!(t.ends[0].distance(Vec2::new(2.0, 1.0)) < 1e-3);
        // Sliders pick from the lists.
        let (x0, x1, y) = t.slider_track(0);
        t.press_at(Vec2::new(x1, y));
        assert_eq!(t.interval(), 200.0);
        t.press_at(Vec2::new(x0, y));
        assert_eq!(t.interval(), 25.0);
        for mode in 0..2 {
            t.press_at(c(t.mode_rect(mode)));
            for k in 0..8 {
                t.press_at(c(t.preset_rect(k)));
                for (tint, labels) in [(true, true), (false, false)] {
                    t.tint = tint;
                    t.labels = labels;
                    let marks = t.scene((Vec2::new(510.0, 200.0), Vec2::new(STAMP_W, STAMP_H)), true);
                    assert_eq!(marks::missing_glyphs(&marks), vec![], "{}", t.mode_name());
                    let lines = t.stamp_lines(SCREEN, [1.0; 4]);
                    assert!(lines.len() > 5);
                    for l in &lines {
                        for p in &l.points {
                            assert!(p.x >= 0.0 && p.x <= SCREEN.x && p.y >= 0.0 && p.y <= SCREEN.y - 70.0, "{}: {p:?}", t.mode_name());
                        }
                    }
                    assert_eq!(t.result_lines().len(), 5);
                }
            }
        }
        // The scale mode's length slider.
        t.press_at(c(t.mode_rect(1)));
        let (_, x1, y) = t.slider_track(1);
        t.press_at(Vec2::new(x1, y));
        assert_eq!(t.length_cm, 30.0);
    }
}
