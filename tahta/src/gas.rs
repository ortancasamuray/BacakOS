//! Draggable "Gaz yasaları" panel (chemistry), five modes: Boyle
//! (P·V = sabit), Charles (V/T = sabit), Gay-Lussac (P/T = sabit),
//! Avogadro (V/n = sabit) and the ideal gas equation PV = nRT. A cylinder
//! with a piston holds moving particles — as many as the moles, as fast as
//! √T — next to a pressure gauge and a thermometer; beside it the mode's
//! graph with the current state marked. Each mode has a slider for the
//! quantity that changes and sliders for the ones held constant. "Tahtaya
//! bas" stamps the current frame (see `marks.rs`).

use std::cell::Cell;
use std::f32::consts::PI;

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
const SIDE_W: f32 = 340.0;
const BTN_H: f32 = 44.0;
const LABEL_W: f32 = 150.0;
const STAMP_W: f32 = 900.0;
const STAMP_H: f32 = 560.0;

/// Gas constant, L·atm/(mol·K).
pub const R: f32 = 0.0821;
/// Particles drawn per mole, and at most.
const PER_MOL: f32 = 12.0;
const MAX_PARTICLES: usize = 48;
/// Particle speed in box widths per second at 300 K.
const BASE_SPEED: f32 = 0.35;

const COLOR_PANEL_BG: [f32; 4] = [0.12, 0.13, 0.17, 0.96];
const COLOR_HEADER: [f32; 4] = [0.18, 0.19, 0.24, 1.0];
const COLOR_FIELD: [f32; 4] = [0.06, 0.07, 0.09, 1.0];
const COLOR_TEXT: [f32; 4] = [0.95, 0.95, 0.97, 1.0];
const COLOR_TEXT_DIM: [f32; 4] = [0.95, 0.95, 0.97, 0.55];
const COLOR_LINE: [f32; 4] = [0.85, 0.87, 0.92, 1.0];
const COLOR_AXIS: [f32; 4] = [0.85, 0.87, 0.92, 0.45];
const COLOR_GAS: [f32; 4] = [0.40, 0.70, 1.0, 0.16];
const COLOR_PARTICLE: [f32; 4] = [0.45, 0.75, 1.0, 1.0];
const COLOR_CURVE: [f32; 4] = [0.40, 0.70, 1.0, 1.0];
const COLOR_POINT: [f32; 4] = [0.98, 0.40, 0.35, 1.0];
const COLOR_HOT: [f32; 4] = [0.98, 0.55, 0.15, 1.0];
const COLOR_ACCENT: [f32; 4] = [0.45, 0.85, 0.55, 1.0];
const COLOR_KEY_IDLE: [f32; 4] = [0.22, 0.24, 0.30, 1.0];
const COLOR_KEY_ACTIVE: [f32; 4] = [0.23, 0.51, 0.96, 1.0];
const COLOR_KEY_STAMP: [f32; 4] = [0.98, 0.55, 0.15, 1.0];
const COLOR_SLIDER: [f32; 4] = [0.45, 0.72, 1.0, 1.0];

fn inked(color: [f32; 4]) -> Style {
    Style { color, ink: true }
}

fn screen(color: [f32; 4]) -> Style {
    Style { color, ink: false }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Mode {
    Boyle,
    Charles,
    GayLussac,
    Avogadro,
    Ideal,
}

const MODES: [(Mode, &str); 5] = [
    (Mode::Boyle, "Boyle (P·V)"),
    (Mode::Charles, "Charles (V/T)"),
    (Mode::GayLussac, "Gay-Lussac (P/T)"),
    (Mode::Avogadro, "Avogadro (V/n)"),
    (Mode::Ideal, "İdeal gaz: PV = nRT"),
];

/// The four state variables.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Q {
    P,
    V,
    T,
    N,
}

/// One slider: the quantity, its range and step, decimals shown, and
/// whether the mode holds it constant.
#[derive(Clone, Copy, Debug)]
struct Spec {
    q: Q,
    min: f32,
    max: f32,
    step: f32,
    decimals: usize,
    fixed: bool,
}

const fn spec(q: Q, fixed: bool) -> Spec {
    match q {
        Q::P => Spec { q, min: 0.5, max: 4.0, step: 0.1, decimals: 1, fixed },
        Q::V => Spec { q, min: 2.0, max: 24.0, step: 0.5, decimals: 1, fixed },
        Q::T => Spec { q, min: 100.0, max: 600.0, step: 10.0, decimals: 0, fixed },
        Q::N => Spec { q, min: 0.25, max: 4.0, step: 0.25, decimals: 2, fixed },
    }
}

fn specs(mode: Mode) -> [Spec; 3] {
    match mode {
        Mode::Boyle => [spec(Q::V, false), spec(Q::T, true), spec(Q::N, true)],
        Mode::Charles => [spec(Q::T, false), spec(Q::P, true), spec(Q::N, true)],
        Mode::GayLussac => [spec(Q::T, false), spec(Q::V, true), spec(Q::N, true)],
        Mode::Avogadro => [spec(Q::N, false), spec(Q::P, true), spec(Q::T, true)],
        Mode::Ideal => [spec(Q::V, false), spec(Q::T, false), spec(Q::N, false)],
    }
}

/// The quantity each mode computes from the other three.
fn result_q(mode: Mode) -> Q {
    match mode {
        Mode::Boyle | Mode::GayLussac | Mode::Ideal => Q::P,
        Mode::Charles | Mode::Avogadro => Q::V,
    }
}

fn symbol(q: Q) -> &'static str {
    match q {
        Q::P => "P",
        Q::V => "V",
        Q::T => "T",
        Q::N => "n",
    }
}

fn unit(q: Q) -> &'static str {
    match q {
        Q::P => "atm",
        Q::V => "L",
        Q::T => "K",
        Q::N => "mol",
    }
}

/// P = nRT/V
pub fn pressure(n: f32, t: f32, v: f32) -> f32 {
    n * R * t / v
}

/// V = nRT/P
pub fn volume(n: f32, t: f32, p: f32) -> f32 {
    n * R * t / p
}

/// A round axis maximum ≥ `x`: 1, 2, 2.5 or 5 × 10^k.
pub fn nice_max(x: f32) -> f32 {
    let x = x.max(1e-3);
    let mag = 10f32.powf(x.log10().floor());
    for m in [1.0, 2.0, 2.5, 5.0, 10.0] {
        if m * mag >= x * 0.999 {
            return m * mag;
        }
    }
    10.0 * mag
}

/// Fractional part (positive).
fn frac(x: f32) -> f32 {
    x - x.floor()
}

/// Triangle wave 0 → 1 → 0 with period 2: a point bouncing between walls.
fn bounce(x: f32) -> f32 {
    1.0 - (x.rem_euclid(2.0) - 1.0).abs()
}

/// Particle `i` in the unit box at simulation phase `phase`.
pub fn particle(i: usize, phase: f32) -> Vec2 {
    let fi = i as f32;
    let start = Vec2::new(frac(fi * 0.618_034 + 0.13), frac(fi * 0.414_214 + 0.71));
    let a = fi * 2.399_963;
    let speed = 0.6 + 0.8 * frac(fi * 0.754_878 + 0.3);
    let p = start + Vec2::new(a.cos(), a.sin()) * speed * phase;
    Vec2::new(bounce(p.x), bounce(p.y))
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum GasPress {
    Move,
    Close,
    Slider(usize),
    Stamp,
    Other,
}

pub struct Gas {
    pub position: Vec2,
    mode: Mode,
    /// Current P, V, T, n (the computed one is overwritten on every change).
    p: f32,
    v: f32,
    t: f32,
    n: f32,
    /// Also show temperatures in °C.
    celsius: bool,
    running: bool,
    /// Particle phase and the input-clock time it was last advanced; moved
    /// on in `render` so a temperature change speeds particles up without
    /// making them jump.
    phase: Cell<f32>,
    last: Cell<Option<f64>>,
}

impl Gas {
    pub fn new(screen_size: Vec2) -> Self {
        let mut g = Self {
            position: Vec2::ZERO,
            mode: Mode::Boyle,
            p: 1.0,
            v: 10.0,
            t: 300.0,
            n: 1.0,
            celsius: false,
            running: true,
            phase: Cell::new(0.0),
            last: Cell::new(None),
        };
        g.solve();
        let size = Vec2::new(g.panel_width(), g.panel_height());
        g.position = Vec2::new((screen_size.x - size.x) / 2.0, ((screen_size.y - 120.0 - size.y) / 2.0).max(12.0));
        g
    }

    fn get(&self, q: Q) -> f32 {
        match q {
            Q::P => self.p,
            Q::V => self.v,
            Q::T => self.t,
            Q::N => self.n,
        }
    }

    fn set(&mut self, q: Q, x: f32) {
        match q {
            Q::P => self.p = x,
            Q::V => self.v = x,
            Q::T => self.t = x,
            Q::N => self.n = x,
        }
    }

    /// Recomputes the mode's dependent quantity.
    fn solve(&mut self) {
        match result_q(self.mode) {
            Q::P => self.p = pressure(self.n, self.t, self.v),
            _ => self.v = volume(self.n, self.t, self.p),
        }
    }

    fn set_mode(&mut self, mode: Mode) {
        self.mode = mode;
        // The sliders show only their range: pull the inputs back into it.
        for s in specs(mode) {
            let x = self.get(s.q).clamp(s.min, s.max);
            self.set(s.q, (x / s.step).round() * s.step);
        }
        self.solve();
    }

    pub fn is_animating(&self) -> bool {
        self.running
    }

    /// Advances the particle phase to `now` (input clock).
    fn advance(&self, now: f64) {
        if let Some(last) = self.last.get() {
            if self.running {
                let dt = (now - last).clamp(0.0, 0.25) as f32;
                self.phase.set(self.phase.get() + dt * BASE_SPEED * (self.t / 300.0).sqrt());
            }
        }
        self.last.set(Some(now));
    }

    /// Axis maxima (P, V) for the gauge, the cylinder and the graph: the
    /// largest value the mode can reach with the held quantities as set.
    fn axis_max(&self) -> (f32, f32) {
        let (pmax_v, vmax_v) = (spec(Q::P, false).max, spec(Q::V, false).max);
        match self.mode {
            Mode::Boyle => (nice_max(pressure(self.n, self.t, spec(Q::V, false).min)), vmax_v),
            Mode::Ideal => (nice_max(pressure(self.n, (self.t + 150.0).min(600.0), spec(Q::V, false).min)), vmax_v),
            Mode::GayLussac => (nice_max(pressure(self.n, spec(Q::T, false).max, self.v)), vmax_v),
            Mode::Charles => (pmax_v, nice_max(volume(self.n, spec(Q::T, false).max, self.p))),
            Mode::Avogadro => (pmax_v, nice_max(volume(spec(Q::N, false).max, self.t, self.p))),
        }
    }

    fn temp_text(&self, t: f32) -> String {
        if self.celsius {
            format!("{} K ({} °C)", num(t, 0), num(t - 273.0, 0))
        } else {
            format!("{} K", num(t, 0))
        }
    }

    // --- Layout (as in `waves.rs`) -------------------------------------------

    fn slot_heights() -> [f32; 7] {
        let tabs = 3.0 * BTN_H + 2.0 * GAP;
        [tabs, BTN_H, BTN_H, BTN_H, VIEW_H - tabs - 5.0 * BTN_H - 6.0 * GAP, BTN_H, BTN_H]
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

    fn mode_rect(&self, k: usize) -> (Vec2, Vec2) {
        let (pos, size) = self.slot_rect(0);
        let w = (size.x - GAP) / 2.0;
        // The ideal gas tab spans the last row.
        if k == MODES.len() - 1 && k % 2 == 0 {
            return (pos + Vec2::new(0.0, (k / 2) as f32 * (BTN_H + GAP)), Vec2::new(size.x, BTN_H));
        }
        (pos + Vec2::new((k % 2) as f32 * (w + GAP), (k / 2) as f32 * (BTN_H + GAP)), Vec2::new(w, BTN_H))
    }

    fn slider_track(&self, k: usize) -> (f32, f32, f32) {
        let (pos, size) = self.slot_rect(1 + k);
        (pos.x + LABEL_W + 20.0, pos.x + size.x - 20.0, pos.y + size.y * 0.62)
    }

    fn half(&self, slot: usize, j: usize) -> (Vec2, Vec2) {
        let (pos, size) = self.slot_rect(slot);
        let w = (size.x - GAP) / 2.0;
        (pos + Vec2::new(j as f32 * (w + GAP), 0.0), Vec2::new(w, size.y))
    }

    fn option_rect(&self) -> (Vec2, Vec2) {
        self.half(5, 0)
    }

    fn play_rect(&self) -> (Vec2, Vec2) {
        self.half(5, 1)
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

    pub fn press_at(&mut self, p: Vec2) -> GasPress {
        if rect_contains(self.close_rect(), p) {
            return GasPress::Close;
        }
        if rect_contains(self.header_rect(), p) {
            return GasPress::Move;
        }
        if rect_contains(self.stamp_rect(), p) {
            return GasPress::Stamp;
        }
        if let Some(k) = (0..MODES.len()).find(|&k| rect_contains(self.mode_rect(k), p)) {
            self.set_mode(MODES[k].0);
            return GasPress::Other;
        }
        for k in 0..3 {
            if rect_contains(self.slot_rect(1 + k), p) {
                self.set_slider(k, p.x);
                return GasPress::Slider(k);
            }
        }
        if rect_contains(self.option_rect(), p) {
            self.celsius = !self.celsius;
        } else if rect_contains(self.play_rect(), p) {
            self.running = !self.running;
        }
        GasPress::Other
    }

    pub fn set_slider(&mut self, k: usize, x: f32) {
        let s = specs(self.mode)[k];
        let (x0, x1, _) = self.slider_track(k);
        let val = s.min + ((s.max - s.min) * ((x - x0) / (x1 - x0)).clamp(0.0, 1.0) / s.step).round() * s.step;
        self.set(s.q, val);
        self.solve();
    }

    // --- Scene -----------------------------------------------------------

    fn scene(&self, rect: (Vec2, Vec2), phase: f32) -> Vec<Mark> {
        let mut m = Vec::new();
        let split = rect.0.x + 330.0;
        self.apparatus(&mut m, (rect.0, Vec2::new(split - rect.0.x, rect.1.y)), phase);
        self.graph(&mut m, (Vec2::new(split + 70.0, rect.0.y + 70.0), Vec2::new(rect.0.x + rect.1.x - split - 110.0, rect.1.y - 160.0)));
        m
    }

    /// Cylinder, piston, particles, gauge and thermometer.
    fn apparatus(&self, m: &mut Vec<Mark>, rect: (Vec2, Vec2), phase: f32) {
        let (pmax, vmax) = self.axis_max();
        // Thermometer at the far left, then the cylinder, then the gauge whose
        // pipe runs down and into the cylinder's side — nothing crosses.
        let left = rect.0.x + 80.0;
        let width = 160.0;
        let right = left + width;
        let bottom = rect.0.y + rect.1.y - 90.0;
        let full_h = rect.1.y - 230.0;
        let gas_h = (self.v / vmax).clamp(0.04, 1.0) * full_h;
        let top = bottom - gas_h;
        let wall_top = bottom - full_h - 30.0;
        // Walls and floor.
        m.push(Mark::line(vec![Vec2::new(left, wall_top), Vec2::new(left, bottom), Vec2::new(right, bottom), Vec2::new(right, wall_top)], 3.0, inked(COLOR_LINE)));
        // Gas tint (screen only) and particles.
        let (a, b, c, d) = (Vec2::new(left, top), Vec2::new(right, top), Vec2::new(right, bottom), Vec2::new(left, bottom));
        m.push(Mark::Tri { a, b, c, style: screen(COLOR_GAS) });
        m.push(Mark::Tri { a, b: c, c: d, style: screen(COLOR_GAS) });
        let count = ((self.n * PER_MOL).round() as usize).clamp(1, MAX_PARTICLES);
        let r = 5.0;
        for i in 0..count {
            let u = particle(i, phase);
            let pos = Vec2::new(left + 3.0 + r + u.x * (width - 6.0 - 2.0 * r), top + 3.0 + r + u.y * (gas_h - 6.0 - 2.0 * r).max(0.0));
            m.push(Mark::Dot { c: pos, r, style: inked(COLOR_PARTICLE), filled: true });
        }
        // Piston and rod.
        let ph = 16.0;
        let piston = [Vec2::new(left + 2.0, top - ph), Vec2::new(right - 2.0, top - ph), Vec2::new(right - 2.0, top), Vec2::new(left + 2.0, top)];
        m.push(Mark::line(vec![piston[0], piston[1], piston[2], piston[3], piston[0]], 2.6, inked(COLOR_LINE)));
        let mid = (left + right) / 2.0;
        m.push(Mark::line(vec![Vec2::new(mid, top - ph), Vec2::new(mid, rect.0.y + 24.0)], 3.0, inked(COLOR_LINE)));
        match self.mode {
            // Constant pressure: a weight rides on the piston.
            Mode::Charles | Mode::Avogadro => {
                let (w0, w1) = (Vec2::new(mid - 34.0, top - ph - 34.0), Vec2::new(mid + 34.0, top - ph));
                m.push(Mark::line(vec![w0, Vec2::new(w1.x, w0.y), w1, Vec2::new(w0.x, w1.y), w0], 2.2, inked(COLOR_HOT)));
                m.push(Mark::text("P sabit", Vec2::new(mid, top - ph - 64.0), 15.0, inked(COLOR_HOT), Anchor::Center));
            }
            // Constant volume: the piston is pinned.
            Mode::GayLussac => {
                for x in [left - 14.0, right + 2.0] {
                    m.push(Mark::line(vec![Vec2::new(x, top - ph - 4.0), Vec2::new(x + 12.0, top - ph - 4.0)], 3.0, inked(COLOR_HOT)));
                }
                m.push(Mark::text("V sabit", Vec2::new(mid, top - ph - 34.0), 15.0, inked(COLOR_HOT), Anchor::Center));
            }
            Mode::Boyle => {
                m.push(Mark::text("T sabit", Vec2::new(mid, top - ph - 34.0), 15.0, inked(COLOR_HOT), Anchor::Center));
            }
            Mode::Ideal => {}
        }
        m.push(Mark::text(format!("V = {} L", num(self.v, 1)), Vec2::new(mid, bottom + 14.0), 16.0, inked(COLOR_LINE), Anchor::Center));
        m.push(Mark::text(format!("n = {} mol", num(self.n, 2)), Vec2::new(mid, bottom + 40.0), 15.0, inked(COLOR_TEXT_DIM), Anchor::Center));

        // Gauge: 240° dial, 0 at lower left, pmax at lower right.
        let gc = Vec2::new(right + 62.0, rect.0.y + 90.0);
        let gr = 44.0;
        m.push(Mark::line(crate::periodic::circle_points(gc, gr, 40), 2.2, inked(COLOR_LINE)));
        let ang = |f: f32| PI * (5.0 / 6.0) + f * PI * (4.0 / 3.0);
        for k in 0..=4 {
            let a = ang(k as f32 / 4.0);
            let dir = Vec2::new(a.cos(), a.sin());
            m.push(Mark::line(vec![gc + dir * (gr - 8.0), gc + dir * gr], 1.6, inked(COLOR_LINE)));
        }
        let a = ang((self.p / pmax).clamp(0.0, 1.0));
        m.push(Mark::arrow(gc, gc + Vec2::new(a.cos(), a.sin()) * (gr - 10.0), 2.2, inked(COLOR_POINT)));
        m.push(Mark::Dot { c: gc, r: 3.0, style: inked(COLOR_LINE), filled: true });
        // Pipe from the gauge into the cylinder.
        m.push(Mark::line(vec![Vec2::new(gc.x, gc.y + gr), Vec2::new(gc.x, (bottom - 20.0).max(gc.y + gr + 10.0)), Vec2::new(right, (bottom - 20.0).max(gc.y + gr + 10.0))], 2.0, inked(COLOR_LINE)));
        m.push(Mark::text(format!("P = {} atm", num(self.p, 2)), gc + Vec2::new(0.0, -gr - 26.0), 15.0, inked(COLOR_LINE), Anchor::Center));

        // Thermometer.
        let tx = rect.0.x + 34.0;
        let (t_top, t_bot) = (rect.0.y + 200.0, bottom - 30.0);
        m.push(Mark::line(vec![Vec2::new(tx - 7.0, t_top), Vec2::new(tx - 7.0, t_bot), Vec2::new(tx + 7.0, t_bot), Vec2::new(tx + 7.0, t_top), Vec2::new(tx - 7.0, t_top)], 1.8, inked(COLOR_LINE)));
        m.push(Mark::line(crate::periodic::circle_points(Vec2::new(tx, t_bot + 12.0), 13.0, 24), 1.8, inked(COLOR_LINE)));
        m.push(Mark::Dot { c: Vec2::new(tx, t_bot + 12.0), r: 9.0, style: screen(COLOR_HOT), filled: true });
        let level = t_bot - (self.t / spec(Q::T, false).max).clamp(0.0, 1.0) * (t_bot - t_top - 6.0);
        m.push(Mark::line(vec![Vec2::new(tx, t_bot + 4.0), Vec2::new(tx, level)], 6.0, inked(COLOR_HOT)));
        m.push(Mark::text(self.temp_text(self.t), Vec2::new(rect.0.x + 10.0, t_top - 30.0), 14.0, inked(COLOR_HOT), Anchor::Left));
    }

    /// Axes with round ticks; returns the point mapper.
    fn axes(m: &mut Vec<Mark>, area: (Vec2, Vec2), xq: Q, xmax: f32, yq: Q, ymax: f32) -> impl Fn(f32, f32) -> Vec2 {
        let (o, size) = (Vec2::new(area.0.x, area.0.y + area.1.y), area.1);
        m.push(Mark::arrow(o, o + Vec2::new(size.x + 24.0, 0.0), 1.6, inked(COLOR_AXIS)));
        m.push(Mark::arrow(o, o - Vec2::new(0.0, size.y + 24.0), 1.6, inked(COLOR_AXIS)));
        m.push(Mark::text(format!("{} ({})", symbol(xq), unit(xq)), o + Vec2::new(size.x + 30.0, -8.0), 15.0, inked(COLOR_LINE), Anchor::Left));
        m.push(Mark::text(format!("{} ({})", symbol(yq), unit(yq)), o - Vec2::new(0.0, size.y + 48.0), 15.0, inked(COLOR_LINE), Anchor::Center));
        for k in 1..=4 {
            let f = k as f32 / 4.0;
            let x = o.x + f * size.x;
            m.push(Mark::line(vec![Vec2::new(x, o.y), Vec2::new(x, o.y + 6.0)], 1.4, inked(COLOR_AXIS)));
            m.push(Mark::text(tick(xmax * f), Vec2::new(x, o.y + 10.0), 13.0, inked(COLOR_TEXT_DIM), Anchor::Center));
            let y = o.y - f * size.y;
            m.push(Mark::line(vec![Vec2::new(o.x - 6.0, y), Vec2::new(o.x, y)], 1.4, inked(COLOR_AXIS)));
            m.push(Mark::text(tick(ymax * f), Vec2::new(o.x - 10.0, y - 7.0), 13.0, inked(COLOR_TEXT_DIM), Anchor::Right));
        }
        m.push(Mark::text("0", o + Vec2::new(-10.0, 4.0), 13.0, inked(COLOR_TEXT_DIM), Anchor::Right));
        move |x: f32, y: f32| Vec2::new(o.x + x / xmax * size.x, o.y - y / ymax * size.y)
    }

    fn graph(&self, m: &mut Vec<Mark>, area: (Vec2, Vec2)) {
        let (pmax, vmax) = self.axis_max();
        let tmax = spec(Q::T, false).max;
        let nmax = spec(Q::N, false).max;
        let (n, t, v, p) = (self.n, self.t, self.v, self.p);
        // Current point with dashed projections onto both axes.
        let mark_point = |m: &mut Vec<Mark>, pt: &dyn Fn(f32, f32) -> Vec2, x: f32, y: f32| {
            let c = pt(x, y);
            m.push(Mark::dashed(vec![pt(x, 0.0), c, pt(0.0, y)], 1.2, inked(COLOR_POINT)));
            m.push(Mark::Dot { c, r: 7.0, style: inked(COLOR_POINT), filled: true });
        };
        match self.mode {
            Mode::Boyle | Mode::Ideal => {
                let pt = Self::axes(m, area, Q::V, vmax, Q::P, pmax);
                let curve = |tt: f32| -> Vec<Vec2> {
                    let v0 = (n * R * tt / pmax).max(spec(Q::V, false).min * 0.5);
                    (0..=80).map(|i| {
                        let vv = v0 + (vmax - v0) * i as f32 / 80.0;
                        pt(vv, pressure(n, tt, vv))
                    }).collect()
                };
                if self.mode == Mode::Ideal {
                    // Neighbouring isotherms: hotter gas presses harder.
                    for dt in [-150.0f32, 150.0] {
                        let tt = t + dt;
                        if (spec(Q::T, false).min..=tmax).contains(&tt) {
                            m.push(Mark::dashed(curve(tt), 1.4, inked(COLOR_AXIS)));
                            let lv = vmax * 0.92;
                            m.push(Mark::text(format!("{} K", num(tt, 0)), pt(lv, pressure(n, tt, lv)) + Vec2::new(0.0, -22.0), 13.0, inked(COLOR_TEXT_DIM), Anchor::Center));
                        }
                    }
                }
                m.push(Mark::line(curve(t), 2.8, inked(COLOR_CURVE)));
                mark_point(m, &pt, v, p);
                let label = if self.mode == Mode::Boyle { "P·V = sabit".to_string() } else { format!("T = {} K", num(t, 0)) };
                m.push(Mark::text(label, pt(vmax * 0.62, pressure(n, t, vmax * 0.62)) + Vec2::new(0.0, -34.0), 15.0, inked(COLOR_CURVE), Anchor::Center));
            }
            Mode::Charles => {
                let pt = Self::axes(m, area, Q::T, tmax, Q::V, vmax);
                let tmin = spec(Q::T, false).min;
                // Below the slider range the line is the extrapolation to 0 K.
                m.push(Mark::dashed(vec![pt(0.0, 0.0), pt(tmin, volume(n, tmin, p))], 1.6, inked(COLOR_CURVE)));
                m.push(Mark::line(vec![pt(tmin, volume(n, tmin, p)), pt(tmax, volume(n, tmax, p))], 2.8, inked(COLOR_CURVE)));
                mark_point(m, &pt, t, v);
                m.push(Mark::text("V/T = sabit", pt(tmax * 0.55, volume(n, tmax * 0.55, p)) + Vec2::new(-14.0, -34.0), 15.0, inked(COLOR_CURVE), Anchor::Right));
                m.push(Mark::text("0 K = -273 °C", pt(0.0, 0.0) + Vec2::new(12.0, -26.0), 13.0, inked(COLOR_TEXT_DIM), Anchor::Left));
            }
            Mode::GayLussac => {
                let pt = Self::axes(m, area, Q::T, tmax, Q::P, pmax);
                let tmin = spec(Q::T, false).min;
                m.push(Mark::dashed(vec![pt(0.0, 0.0), pt(tmin, pressure(n, tmin, v))], 1.6, inked(COLOR_CURVE)));
                m.push(Mark::line(vec![pt(tmin, pressure(n, tmin, v)), pt(tmax, pressure(n, tmax, v))], 2.8, inked(COLOR_CURVE)));
                mark_point(m, &pt, t, p);
                m.push(Mark::text("P/T = sabit", pt(tmax * 0.55, pressure(n, tmax * 0.55, v)) + Vec2::new(-14.0, -34.0), 15.0, inked(COLOR_CURVE), Anchor::Right));
                m.push(Mark::text("0 K = -273 °C", pt(0.0, 0.0) + Vec2::new(12.0, -26.0), 13.0, inked(COLOR_TEXT_DIM), Anchor::Left));
            }
            Mode::Avogadro => {
                let pt = Self::axes(m, area, Q::N, nmax, Q::V, vmax);
                m.push(Mark::line(vec![pt(0.0, 0.0), pt(nmax, volume(nmax, t, p))], 2.8, inked(COLOR_CURVE)));
                mark_point(m, &pt, n, v);
                m.push(Mark::text("V/n = sabit", pt(nmax * 0.55, volume(nmax * 0.55, t, p)) + Vec2::new(-14.0, -34.0), 15.0, inked(COLOR_CURVE), Anchor::Right));
            }
        }
    }

    // --- Ink -------------------------------------------------------------

    pub fn stamp_lines(&self, screen_size: Vec2, ink: [f32; 4]) -> Vec<InkLine> {
        let size = Vec2::new(STAMP_W.min(screen_size.x - 160.0), STAMP_H.min(screen_size.y - 240.0));
        let top_left = Vec2::new((screen_size.x - size.x) / 2.0, ((screen_size.y - 130.0 - size.y) / 2.0).max(20.0));
        marks::to_ink(&self.scene((top_left, size), self.phase.get()), ink)
    }

    pub fn mode_name(&self) -> &'static str {
        match self.mode {
            Mode::Boyle => "Boyle yasası",
            Mode::Charles => "Charles yasası",
            Mode::GayLussac => "Gay-Lussac yasası",
            Mode::Avogadro => "Avogadro yasası",
            Mode::Ideal => "İdeal gaz denklemi",
        }
    }

    // --- Drawing ---------------------------------------------------------

    fn result_lines(&self) -> Vec<(String, [f32; 4])> {
        let (p, v, t, n) = (self.p, self.v, self.t, self.n);
        match self.mode {
            Mode::Boyle => vec![
                (format!("P = nRT/V = {} atm", num(p, 2)), COLOR_TEXT),
                (format!("P·V = {} atm·L (sabit)", num(p * v, 2)), COLOR_TEXT),
                ("P_1·V_1 = P_2·V_2".into(), COLOR_ACCENT),
                ("T ve n sabitken P ile V ters orantılı.".into(), COLOR_TEXT_DIM),
            ],
            Mode::Charles => vec![
                (format!("V = nRT/P = {} L", num(v, 2)), COLOR_TEXT),
                (format!("V/T = {} L/K (sabit)", num(v / t, 4)), COLOR_TEXT),
                ("V_1/T_1 = V_2/T_2  (T kelvin)".into(), COLOR_ACCENT),
                ("P ve n sabitken V ile T doğru orantılı.".into(), COLOR_TEXT_DIM),
            ],
            Mode::GayLussac => vec![
                (format!("P = nRT/V = {} atm", num(p, 2)), COLOR_TEXT),
                (format!("P/T = {} atm/K (sabit)", num(p / t, 4)), COLOR_TEXT),
                ("P_1/T_1 = P_2/T_2  (T kelvin)".into(), COLOR_ACCENT),
                ("V ve n sabitken P ile T doğru orantılı.".into(), COLOR_TEXT_DIM),
            ],
            Mode::Avogadro => vec![
                (format!("V = nRT/P = {} L", num(v, 2)), COLOR_TEXT),
                (format!("V/n = {} L/mol (sabit)", num(v / n, 2)), COLOR_TEXT),
                ("V_1/n_1 = V_2/n_2".into(), COLOR_ACCENT),
                ("Eşit hacimde eşit sayıda tanecik.".into(), COLOR_TEXT_DIM),
            ],
            Mode::Ideal => vec![
                (format!("P = nRT/V = {} atm", num(p, 2)), COLOR_TEXT),
                ("R = 0,0821 L·atm/(mol·K)".into(), COLOR_TEXT),
                (format!("T = {} K = {} °C", num(t, 0), num(t - 273.0, 0)), COLOR_ACCENT),
                ("NŞA (0 °C, 1 atm): 1 mol = 22,4 L".into(), COLOR_TEXT_DIM),
            ],
        }
    }

    pub fn render(
        &self,
        now: f64,
        font_atlas: &FontAtlas,
        out_vertices: &mut Vec<Vertex>,
        out_indices: &mut Vec<u32>,
        glyph_vertices: &mut Vec<GlyphVertex>,
        glyph_indices: &mut Vec<u32>,
    ) {
        self.advance(now);
        let (v, i, gv, gi) = (out_vertices, out_indices, glyph_vertices, glyph_indices);
        push_rect(self.position, Vec2::new(self.panel_width(), self.panel_height()), COLOR_PANEL_BG, v, i);
        let (header_pos, header_size) = self.header_rect();
        push_rect(header_pos, header_size, COLOR_HEADER, v, i);
        font_atlas.push_text("Gaz yasaları", header_pos + Vec2::new(PADDING, 10.0), 16.0, COLOR_TEXT, gv, gi);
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
        marks::draw(&self.scene(view, self.phase.get()), font_atlas, v, i, gv, gi);

        for (k, (mode, name)) in MODES.iter().enumerate() {
            button(self.mode_rect(k), name, if *mode == self.mode { COLOR_KEY_ACTIVE } else { COLOR_KEY_IDLE }, font_atlas, v, i, gv, gi);
        }
        for (k, s) in specs(self.mode).iter().enumerate() {
            let (pos, size) = self.slot_rect(1 + k);
            push_rect(pos, size, COLOR_FIELD, v, i);
            let val = self.get(s.q);
            let shown = if s.q == Q::T { self.temp_text(val) } else { format!("{} {}", num(val, s.decimals), unit(s.q)) };
            let label = format!("{} = {shown}", symbol(s.q));
            push_rich(font_atlas, &label, pos + Vec2::new(12.0, 6.0), 15.0, COLOR_TEXT, Anchor::Left, gv, gi);
            if s.fixed {
                font_atlas.push_text("sabit", Vec2::new(pos.x + size.x - 56.0, pos.y + 6.0), 13.0, COLOR_TEXT_DIM, gv, gi);
            }
            let (x0, x1, y) = self.slider_track(k);
            let x = x0 + (x1 - x0) * (val - s.min) / (s.max - s.min);
            push_line(Vec2::new(x0, y), Vec2::new(x1, y), 4.0, COLOR_KEY_IDLE, v, i);
            push_line(Vec2::new(x0, y), Vec2::new(x, y), 4.0, if s.fixed { COLOR_TEXT_DIM } else { COLOR_SLIDER }, v, i);
            push_circle(Vec2::new(x, y), 10.0, COLOR_TEXT, 20, v, i);
        }
        let (rpos, rsize) = self.slot_rect(4);
        push_rect(rpos, rsize, COLOR_FIELD, v, i);
        for (k, (line, color)) in self.result_lines().iter().enumerate() {
            push_rich(font_atlas, line, rpos + Vec2::new(12.0, 12.0 + k as f32 * 26.0), 15.0, *color, Anchor::Left, gv, gi);
        }
        button(self.option_rect(), "°C göster", if self.celsius { COLOR_KEY_ACTIVE } else { COLOR_KEY_IDLE }, font_atlas, v, i, gv, gi);
        button(self.play_rect(), if self.running { "Durdur" } else { "Başlat" }, if self.running { COLOR_KEY_ACTIVE } else { COLOR_KEY_IDLE }, font_atlas, v, i, gv, gi);
        button(self.stamp_rect(), "Tahtaya bas", COLOR_KEY_STAMP, font_atlas, v, i, gv, gi);
    }
}

/// Short number for axis labels: no trailing ",0".
fn tick(x: f32) -> String {
    let s = num(x, 2);
    let s = s.trim_end_matches('0').trim_end_matches(',');
    s.to_string()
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
    fn gas_laws() {
        // 1 mol at 273 K and 1 atm: 22,4 L.
        assert!((volume(1.0, 273.0, 1.0) - 22.41).abs() < 0.02);
        // Boyle: halving V doubles P.
        assert!((pressure(1.0, 300.0, 5.0) - 2.0 * pressure(1.0, 300.0, 10.0)).abs() < 1e-4);
        // Charles: doubling T (K) doubles V.
        assert!((volume(1.0, 600.0, 1.0) - 2.0 * volume(1.0, 300.0, 1.0)).abs() < 1e-4);
        assert_eq!(nice_max(24.6), 25.0);
        assert_eq!(nice_max(12.3), 20.0);
        assert_eq!(nice_max(4.0), 5.0);
        assert_eq!(nice_max(0.9), 1.0);
    }

    #[test]
    fn particles_stay_in_the_box() {
        for i in 0..MAX_PARTICLES {
            for ph in [0.0, 0.37, 5.0, 123.4] {
                let p = particle(i, ph);
                assert!((0.0..=1.0).contains(&p.x) && (0.0..=1.0).contains(&p.y), "{i} at {ph}: {p:?}");
            }
        }
        assert_ne!(particle(3, 1.0), particle(3, 1.5), "they move");
    }

    #[test]
    fn each_mode_holds_its_constants() {
        let mut g = Gas::new(SCREEN);
        let c = |r: (Vec2, Vec2)| r.0 + r.1 / 2.0;
        let track = |g: &Gas, k: usize, f: f32| {
            let (x0, x1, y) = g.slider_track(k);
            Vec2::new(x0 + (x1 - x0) * f, y)
        };
        // Boyle: P·V stays put while V moves.
        g.press_at(c(g.mode_rect(0)));
        let pv = g.p * g.v;
        assert_eq!(g.press_at(track(&g, 0, 0.2)), GasPress::Slider(0));
        assert!((g.p * g.v - pv).abs() < 1e-3);
        // Charles: V/T stays put while T moves.
        g.press_at(c(g.mode_rect(1)));
        let vt = g.v / g.t;
        g.press_at(track(&g, 0, 0.9));
        assert!((g.v / g.t - vt).abs() < 1e-5);
        // Gay-Lussac: P/T.
        g.press_at(c(g.mode_rect(2)));
        let pt = g.p / g.t;
        g.press_at(track(&g, 0, 0.1));
        assert!((g.p / g.t - pt).abs() < 1e-5);
        // Avogadro: V/n.
        g.press_at(c(g.mode_rect(3)));
        let vn = g.v / g.n;
        g.press_at(track(&g, 0, 1.0));
        assert!((g.v / g.n - vn).abs() < 1e-4);
        // Ideal: PV = nRT always.
        g.press_at(c(g.mode_rect(4)));
        for (k, f) in [(0, 0.3), (1, 0.7), (2, 0.5)] {
            g.press_at(track(&g, k, f));
            assert!((g.p * g.v - g.n * R * g.t).abs() < 1e-3);
        }
    }

    #[test]
    fn panel_fits_animates_and_stamps() {
        let mut g = Gas::new(SCREEN);
        assert!(g.position.y + g.panel_height() <= SCREEN.y - 75.0);
        assert!(Gas::slot_heights()[4] > 110.0);
        // The phase follows the clock while running, faster when hotter.
        g.advance(10.0);
        g.advance(10.2);
        let cold = g.phase.get();
        assert!(cold > 0.0);
        g.t = 600.0;
        g.advance(10.4);
        assert!(g.phase.get() - cold > cold * 1.3);
        let c = |r: (Vec2, Vec2)| r.0 + r.1 / 2.0;
        g.press_at(c(g.play_rect()));
        assert!(!g.is_animating());
        let held = g.phase.get();
        g.advance(11.0);
        assert_eq!(g.phase.get(), held, "paused");
        g.press_at(c(g.option_rect()));
        assert!(g.celsius);
        assert_eq!(g.press_at(c(g.stamp_rect())), GasPress::Stamp);
        for k in 0..MODES.len() {
            g.set_mode(MODES[k].0);
            for (n, t) in [(0.25, 100.0), (4.0, 600.0), (1.0, 300.0)] {
                g.n = n;
                g.t = t;
                g.solve();
                let marks = g.scene((Vec2::new(510.0, 200.0), Vec2::new(STAMP_W, STAMP_H)), 2.0);
                assert_eq!(marks::missing_glyphs(&marks), vec![], "{:?}", g.mode);
                let lines = g.stamp_lines(SCREEN, [1.0; 4]);
                assert!(lines.len() > 10, "{:?}", g.mode);
                for l in &lines {
                    for p in &l.points {
                        assert!(p.x >= 0.0 && p.x <= SCREEN.x && p.y >= 0.0 && p.y <= SCREEN.y - 70.0, "{:?} n={n} T={t}: {p:?}", g.mode);
                    }
                }
            }
        }
    }
}
