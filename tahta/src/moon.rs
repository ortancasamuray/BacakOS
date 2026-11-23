//! Draggable "Ay'ın hareketleri" panel (geography / science), four modes:
//!
//! * Evreler: top view of the Moon's orbit lit from the left, eight
//!   positions with how each looks from Earth, the current phase large,
//!   name, lit fraction, rough rise/set times.
//! * Eş zamanlı dönme: the Moon turns once per orbit (27,3 days), so one
//!   marked face always looks at Earth; optionally a ghost Moon that does
//!   not turn.
//! * Tutulmalar: schematic solar (new moon) and lunar (full moon)
//!   eclipses with umbra / penumbra; the Moon's height above the ecliptic
//!   (its orbit is tilted ~5°) decides total / partial / none; the tilted
//!   orbit and its nodes.
//! * Gelgit: tidal bulges from the Moon plus the Sun's smaller share;
//!   spring tides at new / full moon, neap tides at the quarters.
//!
//! Figures are schematic (not to scale). "Tahtaya bas" stamps them.

use std::f32::consts::{FRAC_PI_2, PI, TAU};

use glam::Vec2;

use crate::font_atlas::{FontAtlas, GlyphVertex};
use crate::ink::InkLine;
use crate::marks::{self, push_rich, Anchor, Mark, Style};
use crate::motion::num;
use crate::periodic::circle_points;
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

/// Synodic month (phases repeat) and sidereal month (one orbit), days.
pub const SYNODIC: f32 = 29.53;
pub const SIDEREAL: f32 = 27.32;
/// Moon's orbit tilt to the ecliptic, degrees.
pub const TILT: f32 = 5.1;
/// Eclipse limits (degrees of the Moon's distance from the shadow axis
/// at syzygy): Earth's umbra and penumbra radius at the Moon, the Moon's
/// radius; solar central / partial limits.
const UMBRA: f32 = 0.7;
const PENUMBRA: f32 = 1.25;
const MOON_R: f32 = 0.26;
const SOLAR_CENTRAL: f32 = 0.9;
const SOLAR_PARTIAL: f32 = 1.55;
/// Days per second when playing.
const DAYS_PER_S: f32 = 2.0;

const COLOR_PANEL_BG: [f32; 4] = [0.12, 0.13, 0.17, 0.96];
const COLOR_HEADER: [f32; 4] = [0.18, 0.19, 0.24, 1.0];
const COLOR_FIELD: [f32; 4] = [0.06, 0.07, 0.09, 1.0];
const COLOR_TEXT: [f32; 4] = [0.95, 0.95, 0.97, 1.0];
const COLOR_TEXT_DIM: [f32; 4] = [0.95, 0.95, 0.97, 0.55];
const COLOR_TEXT_OFF: [f32; 4] = [0.95, 0.95, 0.97, 0.3];
const COLOR_LINE: [f32; 4] = [0.85, 0.87, 0.92, 1.0];
const COLOR_AXIS: [f32; 4] = [0.85, 0.87, 0.92, 0.45];
const COLOR_SUN: [f32; 4] = [1.0, 0.82, 0.25, 1.0];
const COLOR_SUN_FILL: [f32; 4] = [1.0, 0.78, 0.2, 0.9];
const COLOR_RAY: [f32; 4] = [1.0, 0.82, 0.25, 0.7];
const COLOR_EARTH: [f32; 4] = [0.20, 0.45, 0.80, 0.9];
const COLOR_MOON_LIT: [f32; 4] = [0.92, 0.92, 0.86, 1.0];
const COLOR_MOON_DARK: [f32; 4] = [0.22, 0.23, 0.27, 1.0];
const COLOR_NIGHT: [f32; 4] = [0.02, 0.03, 0.08, 0.72];
const COLOR_PICK: [f32; 4] = [0.98, 0.62, 0.25, 1.0];
const COLOR_FACE: [f32; 4] = [0.98, 0.40, 0.35, 1.0];
const COLOR_WATER: [f32; 4] = [0.35, 0.65, 1.0, 0.75];
const COLOR_UMBRA: [f32; 4] = [0.0, 0.0, 0.0, 0.75];
const COLOR_PENUMBRA: [f32; 4] = [0.35, 0.37, 0.45, 0.45];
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

// --- Astronomy -------------------------------------------------------------

/// Phase angle (radians, 0 = new moon) at `age` days.
pub fn phase_angle(age: f32) -> f32 {
    TAU * (age / SYNODIC).rem_euclid(1.0)
}

/// Lit fraction of the disc as seen from Earth (0..1).
pub fn illumination(age: f32) -> f32 {
    (1.0 - phase_angle(age).cos()) / 2.0
}

/// Curriculum name of the phase at `age`.
/// The four main names hold within a day of the exact phase; between
/// them it is a crescent (under half lit) or gibbous.
pub fn phase_name(age: f32) -> &'static str {
    let q = (age / SYNODIC).rem_euclid(1.0) * 4.0;
    let nearest = q.round();
    if (q - nearest).abs() * SYNODIC / 4.0 <= 1.0 {
        return ["Yeni Ay", "İlk Dördün", "Dolunay", "Son Dördün"][nearest as usize % 4];
    }
    if illumination(age) < 0.5 {
        "Hilal"
    } else {
        "Şişkin Ay"
    }
}

fn waxing(age: f32) -> bool {
    (age / SYNODIC).rem_euclid(1.0) < 0.5
}

/// Rough local times (h) of moonrise, highest point and moonset: the
/// Moon rises with the Sun at new moon and ~50 min later each day.
pub fn rise_transit_set(age: f32) -> (f32, f32, f32) {
    let lag = 24.0 * (age / SYNODIC).rem_euclid(1.0);
    ((6.0 + lag).rem_euclid(24.0), (12.0 + lag).rem_euclid(24.0), (18.0 + lag).rem_euclid(24.0))
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Eclipse {
    None,
    Penumbral,
    Partial,
    Total,
}

/// Lunar eclipse at full moon with the Moon `beta` degrees off the ecliptic.
pub fn lunar_eclipse(beta: f32) -> Eclipse {
    let s = beta.abs();
    if s + MOON_R <= UMBRA {
        Eclipse::Total
    } else if s - MOON_R < UMBRA {
        Eclipse::Partial
    } else if s - MOON_R < PENUMBRA {
        Eclipse::Penumbral
    } else {
        Eclipse::None
    }
}

/// Solar eclipse (somewhere on Earth) at new moon, `beta` degrees off.
pub fn solar_eclipse(beta: f32) -> Eclipse {
    let s = beta.abs();
    if s < SOLAR_CENTRAL {
        Eclipse::Total
    } else if s < SOLAR_PARTIAL {
        Eclipse::Partial
    } else {
        Eclipse::None
    }
}

fn clock(h: f32) -> String {
    let total = (h.rem_euclid(24.0) * 60.0).round() as i32 % (24 * 60);
    format!("{:02}:{:02}", total / 60, total % 60)
}

// --- Panel -----------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Mode {
    Phases,
    Rotation,
    Eclipses,
    Tides,
}

const MODES: [(Mode, &str); 4] = [
    (Mode::Phases, "Evreler"),
    (Mode::Rotation, "Eş zamanlı dönme"),
    (Mode::Eclipses, "Tutulmalar"),
    (Mode::Tides, "Gelgit"),
];

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum MoonPress {
    Move,
    Close,
    Slider(usize),
    Stamp,
    Other,
}

pub struct Moon {
    pub position: Vec2,
    mode: Mode,
    /// Days since new moon (0..SYNODIC; in the rotation mode the same
    /// number counts days of the 27,3-day orbit).
    age: f32,
    /// Moon's distance from the ecliptic at syzygy (°), eclipses only.
    beta: f32,
    /// Southern hemisphere view / ghost Moon / shadow names / Sun's share.
    option: [bool; 4],
    running_since: Option<f64>,
}

impl Moon {
    pub fn new(screen_size: Vec2) -> Self {
        let mut m = Self {
            position: Vec2::ZERO,
            mode: Mode::Phases,
            age: SYNODIC / 4.0,
            beta: 0.3,
            option: [false, true, true, true],
            running_since: None,
        };
        let size = Vec2::new(m.panel_width(), m.panel_height());
        m.position = Vec2::new((screen_size.x - size.x) / 2.0, ((screen_size.y - 120.0 - size.y) / 2.0).max(12.0));
        m
    }

    fn mi(&self) -> usize {
        MODES.iter().position(|(m, _)| *m == self.mode).unwrap_or(0)
    }

    fn opt(&self) -> bool {
        self.option[self.mi()]
    }

    pub fn mode_name(&self) -> &'static str {
        MODES[self.mi()].1
    }

    pub fn is_animating(&self) -> bool {
        self.running_since.is_some()
    }

    fn period(&self) -> f32 {
        if self.mode == Mode::Rotation {
            SIDEREAL
        } else {
            SYNODIC
        }
    }

    fn age_at(&self, now: f64) -> f32 {
        let dt = self.running_since.map_or(0.0, |s| (now - s).max(0.0) as f32);
        (self.age + dt * DAYS_PER_S).rem_euclid(self.period())
    }

    fn pause(&mut self, now: f64) {
        if self.running_since.is_some() {
            self.age = self.age_at(now);
            self.running_since = None;
        }
    }

    fn slider_used(&self, k: usize) -> bool {
        match k {
            0 => self.mode != Mode::Eclipses,
            _ => self.mode == Mode::Eclipses,
        }
    }

    fn option_label(&self) -> &'static str {
        match self.mode {
            Mode::Phases => "Güney yarım küre",
            Mode::Rotation => "Dönmeseydi",
            Mode::Eclipses => "Gölge adları",
            Mode::Tides => "Güneş etkisi",
        }
    }

    // --- Layout ----------------------------------------------------------

    fn slot_heights() -> [f32; 6] {
        let tabs = 2.0 * BTN_H + GAP;
        [tabs, BTN_H, BTN_H, VIEW_H - tabs - 4.0 * BTN_H - 5.0 * GAP, BTN_H, BTN_H]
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
        (pos + Vec2::new((k % 2) as f32 * (w + GAP), (k / 2) as f32 * (BTN_H + GAP)), Vec2::new(w, BTN_H))
    }

    fn slider_track(&self, k: usize) -> (f32, f32, f32) {
        let (pos, size) = self.slot_rect(1 + k);
        (pos.x + LABEL_W, pos.x + size.x - 20.0, pos.y + size.y / 2.0)
    }

    fn half(&self, slot: usize, j: usize) -> (Vec2, Vec2) {
        let (pos, size) = self.slot_rect(slot);
        let w = (size.x - GAP) / 2.0;
        (pos + Vec2::new(j as f32 * (w + GAP), 0.0), Vec2::new(w, size.y))
    }

    fn option_rect(&self) -> (Vec2, Vec2) {
        self.half(4, 0)
    }

    fn play_rect(&self) -> (Vec2, Vec2) {
        self.half(4, 1)
    }

    fn stamp_rect(&self) -> (Vec2, Vec2) {
        self.slot_rect(5)
    }

    // --- Input -----------------------------------------------------------

    pub fn contains(&self, p: Vec2) -> bool {
        rect_contains((self.position, Vec2::new(self.panel_width(), self.panel_height())), p)
    }

    pub fn drag_to(&mut self, p: Vec2, grab_offset: Vec2) {
        self.position = p - grab_offset;
    }

    pub fn press_at(&mut self, p: Vec2, now: f64) -> MoonPress {
        if rect_contains(self.close_rect(), p) {
            return MoonPress::Close;
        }
        if rect_contains(self.header_rect(), p) {
            return MoonPress::Move;
        }
        if rect_contains(self.stamp_rect(), p) {
            return MoonPress::Stamp;
        }
        if let Some(k) = (0..MODES.len()).find(|&k| rect_contains(self.mode_rect(k), p)) {
            if MODES[k].0 != self.mode {
                self.pause(now);
                self.mode = MODES[k].0;
                self.age = self.age.min(self.period() - 0.1);
            }
            return MoonPress::Other;
        }
        for k in 0..2 {
            if rect_contains(self.slot_rect(1 + k), p) && self.slider_used(k) {
                self.pause(now);
                self.set_slider(k, p.x);
                return MoonPress::Slider(k);
            }
        }
        if rect_contains(self.option_rect(), p) {
            let i = self.mi();
            self.option[i] = !self.option[i];
        } else if rect_contains(self.play_rect(), p) && self.mode != Mode::Eclipses {
            if self.running_since.is_some() {
                self.pause(now);
            } else {
                self.running_since = Some(now);
            }
        } else if self.mode == Mode::Phases {
            // Tapping one of the eight Moons goes to that phase.
            let view = self.view_rect();
            let (c, r) = phase_frame(view);
            for k in 0..8 {
                let a = PI + TAU * k as f32 / 8.0;
                let mp = c + Vec2::new(a.cos(), -a.sin()) * r;
                if mp.distance(p) < 30.0 {
                    self.pause(now);
                    self.age = SYNODIC * k as f32 / 8.0;
                }
            }
        }
        MoonPress::Other
    }

    pub fn set_slider(&mut self, k: usize, x: f32) {
        let (x0, x1, _) = self.slider_track(k);
        let u = ((x - x0) / (x1 - x0)).clamp(0.0, 1.0);
        if k == 0 {
            let p = self.period();
            let d = (u * p * 10.0).round() / 10.0;
            // The four main phases catch the finger.
            let keys = [0.0, p / 4.0, p / 2.0, 3.0 * p / 4.0, p];
            self.age = keys.iter().copied().find(|q| (q - d).abs() < 0.45).unwrap_or(d).rem_euclid(p);
        } else {
            self.beta = ((-1.0 + 2.0 * u) * TILT * 10.0).round() / 10.0;
        }
    }

    // --- Scenes ----------------------------------------------------------

    fn scene(&self, rect: (Vec2, Vec2), age: f32, ink: bool) -> Vec<Mark> {
        match self.mode {
            Mode::Phases => self.phases_scene(rect, age, ink),
            Mode::Rotation => self.rotation_scene(rect, age),
            Mode::Eclipses => self.eclipse_scene(rect),
            Mode::Tides => self.tides_scene(rect, age),
        }
    }

    fn phases_scene(&self, rect: (Vec2, Vec2), age: f32, _ink: bool) -> Vec<Mark> {
        let mut m = Vec::new();
        let (c, r) = phase_frame(rect);
        sun_rays(&mut m, rect, c, r + 60.0);
        m.push(Mark::line(circle_points(c, r, 72), 1.2, inked(COLOR_AXIS)));
        // Direction of the orbit (counterclockwise seen from the north).
        let at = |a: f32| c + Vec2::new(a.cos(), -a.sin()) * r;
        m.push(Mark::arrow(at(1.38 * PI), at(1.45 * PI), 2.0, inked(COLOR_LINE)));
        lit_body(&mut m, c, 30.0, Vec2::new(-1.0, 0.0), COLOR_EARTH);
        m.push(Mark::text("Dünya", c + Vec2::new(0.0, 36.0), 13.0, inked(COLOR_TEXT_DIM), Anchor::Center));
        let south = self.opt();
        let current = (0..8).find(|k| (age - SYNODIC * *k as f32 / 8.0).abs() < 0.05);
        for k in 0..8 {
            let kage = SYNODIC * k as f32 / 8.0;
            let a = PI + TAU * k as f32 / 8.0;
            let dir = Vec2::new(a.cos(), -a.sin());
            let on = current == Some(k);
            lit_body(&mut m, c + dir * r, if on { 17.0 } else { 13.0 }, Vec2::new(-1.0, 0.0), COLOR_MOON_LIT);
            if on {
                m.push(Mark::line(circle_points(c + dir * r, 22.0, 32), 2.0, inked(COLOR_PICK)));
            }
            // How it looks from Earth, outside the orbit.
            phase_disc(&mut m, c + dir * (r + 58.0), 15.0, kage, south, false);
        }
        if current.is_none() {
            let a = PI + phase_angle(age);
            let dir = Vec2::new(a.cos(), -a.sin());
            lit_body(&mut m, c + dir * r, 17.0, Vec2::new(-1.0, 0.0), COLOR_MOON_LIT);
            m.push(Mark::line(circle_points(c + dir * r, 22.0, 32), 2.0, inked(COLOR_PICK)));
        }
        // Large: the current phase.
        let big = rect.0 + Vec2::new(rect.1.x * 0.83, rect.1.y * 0.36);
        let br = (rect.1.x * 0.1).min(86.0);
        phase_disc(&mut m, big, br, age, south, true);
        m.push(Mark::text(phase_name(age), big + Vec2::new(0.0, br + 18.0), 20.0, inked(COLOR_PICK), Anchor::Center));
        let phase_word = if age < 0.3 || (age - SYNODIC / 2.0).abs() < 0.3 || age > SYNODIC - 0.3 { "" } else if waxing(age) { "(büyüyen)" } else { "(küçülen)" };
        m.push(Mark::text(phase_word, big + Vec2::new(0.0, br + 46.0), 14.0, inked(COLOR_TEXT_DIM), Anchor::Center));
        m.push(Mark::text(format!("Ay'ın yaşı {} gün", num(age, 1)), big + Vec2::new(0.0, -br - 34.0), 15.0, inked(COLOR_LINE), Anchor::Center));
        m.push(Mark::text(if south { "Güney yarım küreden" } else { "Türkiye'den görünüş" }, big + Vec2::new(0.0, br + 76.0), 13.0, inked(COLOR_TEXT_DIM), Anchor::Center));
        m
    }

    fn rotation_scene(&self, rect: (Vec2, Vec2), day: f32) -> Vec<Mark> {
        let mut m = Vec::new();
        let c = rect.0 + Vec2::new(rect.1.x * 0.42, rect.1.y * 0.52);
        let r = (rect.1.y * 0.36).min(rect.1.x * 0.3);
        m.push(Mark::line(circle_points(c, r, 72), 1.2, inked(COLOR_AXIS)));
        let at = |a: f32| c + Vec2::new(a.cos(), -a.sin()) * r;
        m.push(Mark::arrow(at(1.38 * PI), at(1.45 * PI), 2.0, inked(COLOR_LINE)));
        m.push(Mark::Dot { c, r: 26.0, style: screen(COLOR_EARTH), filled: true });
        m.push(Mark::line(circle_points(c, 26.0, 32), 2.0, inked(COLOR_LINE)));
        m.push(Mark::text("Dünya", c + Vec2::new(0.0, 32.0), 13.0, inked(COLOR_TEXT_DIM), Anchor::Center));
        let angle_of = |d: f32| PI + TAU * d / SIDEREAL;
        // Trail of earlier positions, every quarter of the orbit.
        for k in 0..4 {
            let d = SIDEREAL * k as f32 / 4.0;
            let gap = (d - day).rem_euclid(SIDEREAL).min((day - d).rem_euclid(SIDEREAL));
            if gap < 3.0 {
                continue;
            }
            face_moon(&mut m, c, at(angle_of(d)), 15.0, false, COLOR_AXIS);
        }
        face_moon(&mut m, c, at(angle_of(day)), 22.0, false, COLOR_LINE);
        if self.opt() {
            // A Moon that did not turn: its marked face keeps pointing left.
            let ghost = c + (at(angle_of(day)) - c) * 0.62;
            face_moon(&mut m, ghost, ghost + Vec2::new(-200.0, 0.0), 16.0, true, COLOR_AXIS);
            m.push(Mark::text("dönmeseydi", ghost + Vec2::new(0.0, 22.0), 12.0, inked(COLOR_TEXT_DIM), Anchor::Center));
        }
        let x = rect.0.x + rect.1.x * 0.79;
        let mut y = rect.0.y + 60.0;
        for (s, color) in [
            ("Kırmızı işaret Ay'ın", COLOR_FACE),
            ("hep aynı yüzü.", COLOR_FACE),
            ("", COLOR_TEXT),
            ("Dolanma: 27,3 gün", COLOR_TEXT),
            ("Dönme: 27,3 gün", COLOR_TEXT),
            ("Süreler eşit: Dünya'dan", COLOR_TEXT_DIM),
            ("hep aynı yüz görünür.", COLOR_TEXT_DIM),
        ] {
            m.push(Mark::text(s, Vec2::new(x, y), 15.0, inked(color), Anchor::Center));
            y += 26.0;
        }
        m.push(Mark::text(format!("{} gün", num(day, 1)), Vec2::new(rect.0.x + 18.0, rect.0.y + 14.0), 15.0, inked(COLOR_LINE), Anchor::Left));
        m
    }

    fn eclipse_scene(&self, rect: (Vec2, Vec2)) -> Vec<Mark> {
        let mut m = Vec::new();
        let names = self.opt();
        let box_h = rect.1.y * 0.66;
        let w = rect.1.x / 2.0;
        let top = rect.0.y + 36.0;
        let mid = top + box_h / 2.0;
        // --- Solar eclipse: Sun → Moon → Earth.
        {
            let x0 = rect.0.x;
            m.push(Mark::text("Güneş tutulması (Yeni Ay)", Vec2::new(x0 + w / 2.0, rect.0.y + 10.0), 15.0, inked(COLOR_LINE), Anchor::Center));
            let sun_c = Vec2::new(x0 + 34.0, mid);
            let (sr, mr, er) = (40.0, 10.0, 40.0);
            let k = er / SOLAR_CENTRAL; // px per degree at Earth
            let lim = (box_h / 2.0 - 30.0) / k;
            let earth_c = Vec2::new(x0 + w * 0.5 + 57.0 + er, mid);
            // The Moon sits so the Sun–Moon line passes β·k from Earth's center.
            let lever = (x0 + w * 0.5 - sun_c.x) / (earth_c.x - sun_c.x);
            let moon_c = Vec2::new(x0 + w * 0.5, mid - self.beta.clamp(-lim, lim) * k * lever);
            sun(&mut m, sun_c, sr);
            // Shadows behind the Moon along the Sun–Moon line.
            let axis = (moon_c - sun_c).normalize();
            let n = axis.perp();
            let dist = moon_c.distance(sun_c);
            let tip = moon_c + axis * (mr * dist / (sr - mr));
            let reach = earth_c.x + er + 10.0 - moon_c.x;
            let pen_r = |t: f32| mr + (mr + sr) * t / dist;
            let pen_end = moon_c + axis * reach;
            let (pa, pb) = (moon_c + n * mr, moon_c - n * mr);
            let (pc, pd) = (pen_end + n * pen_r(reach), pen_end - n * pen_r(reach));
            m.push(Mark::Tri { a: pa, b: pc, c: pd, style: screen(COLOR_PENUMBRA) });
            m.push(Mark::Tri { a: pa, b: pd, c: pb, style: screen(COLOR_PENUMBRA) });
            m.push(Mark::dashed(vec![pa, pc], 1.2, inked(COLOR_AXIS)));
            m.push(Mark::dashed(vec![pb, pd], 1.2, inked(COLOR_AXIS)));
            m.push(Mark::Tri { a: pa, b: tip, c: pb, style: screen(COLOR_UMBRA) });
            m.push(Mark::line(vec![pa, tip, pb], 1.4, inked(COLOR_LINE)));
            earth(&mut m, earth_c, er);
            moon_ball(&mut m, moon_c, mr, Vec2::new(-1.0, 0.0));
            m.push(Mark::text("Ay", moon_c + Vec2::new(0.0, -mr - 22.0), 13.0, inked(COLOR_TEXT_DIM), Anchor::Center));
            m.push(Mark::text("Dünya", earth_c + Vec2::new(0.0, er + 6.0), 13.0, inked(COLOR_TEXT_DIM), Anchor::Center));
            if names {
                m.push(Mark::text("Tam gölge", tip + Vec2::new(-14.0, 18.0), 12.0, inked(COLOR_TEXT), Anchor::Center));
                m.push(Mark::text("Yarı gölge", pen_end - n * pen_r(reach) + Vec2::new(-20.0, 6.0), 12.0, inked(COLOR_TEXT_DIM), Anchor::Center));
            }
            let e = solar_eclipse(self.beta);
            m.push(Mark::text(eclipse_text(e, true), Vec2::new(x0 + w / 2.0, top + box_h + 4.0), 14.0, inked(if e == Eclipse::None { COLOR_TEXT_DIM } else { COLOR_PICK }), Anchor::Center));
        }
        // --- Lunar eclipse: Sun → Earth → Moon.
        {
            let x0 = rect.0.x + w;
            m.push(Mark::line(vec![Vec2::new(x0, top - 10.0), Vec2::new(x0, top + box_h)], 1.0, screen(COLOR_AXIS)));
            m.push(Mark::text("Ay tutulması (Dolunay)", Vec2::new(x0 + w / 2.0, rect.0.y + 10.0), 15.0, inked(COLOR_LINE), Anchor::Center));
            let sun_c = Vec2::new(x0 + 34.0, mid);
            let (sr, er, mr) = (40.0, 28.0, 9.0);
            let k = mr / MOON_R; // px per degree at the Moon
            let lim = (box_h / 2.0 - 24.0) / k;
            let earth_c = Vec2::new(x0 + w * 0.42, mid);
            let moon_x = x0 + w - 44.0;
            let moon_c = Vec2::new(moon_x, mid - self.beta.clamp(-lim, lim) * k);
            sun(&mut m, sun_c, sr);
            let span = moon_x + 20.0 - earth_c.x;
            let at_moon = moon_x - earth_c.x;
            let ur = |t: f32| er + (UMBRA * k - er) * t / at_moon;
            let pr = |t: f32| er + (PENUMBRA * k - er) * t / at_moon;
            let (ea, eb) = (earth_c + Vec2::new(0.0, -er), earth_c + Vec2::new(0.0, er));
            let end = Vec2::new(earth_c.x + span, mid);
            let (pa, pb) = (end + Vec2::new(0.0, -pr(span)), end + Vec2::new(0.0, pr(span)));
            let (ua, ub) = (end + Vec2::new(0.0, -ur(span)), end + Vec2::new(0.0, ur(span)));
            m.push(Mark::Tri { a: ea, b: pa, c: pb, style: screen(COLOR_PENUMBRA) });
            m.push(Mark::Tri { a: ea, b: pb, c: eb, style: screen(COLOR_PENUMBRA) });
            m.push(Mark::Tri { a: ea, b: ua, c: ub, style: screen(COLOR_UMBRA) });
            m.push(Mark::Tri { a: ea, b: ub, c: eb, style: screen(COLOR_UMBRA) });
            m.push(Mark::dashed(vec![ea, pa], 1.2, inked(COLOR_AXIS)));
            m.push(Mark::dashed(vec![eb, pb], 1.2, inked(COLOR_AXIS)));
            m.push(Mark::line(vec![ea, ua], 1.4, inked(COLOR_LINE)));
            m.push(Mark::line(vec![eb, ub], 1.4, inked(COLOR_LINE)));
            earth(&mut m, earth_c, er);
            let e = lunar_eclipse(self.beta);
            let tint = match e {
                Eclipse::Total => [0.75, 0.32, 0.22, 1.0],
                Eclipse::Partial => [0.80, 0.60, 0.50, 1.0],
                _ => COLOR_MOON_LIT,
            };
            m.push(Mark::Dot { c: moon_c, r: mr, style: screen(tint), filled: true });
            m.push(Mark::line(circle_points(moon_c, mr, 24), 1.6, inked(COLOR_LINE)));
            m.push(Mark::text("Ay", moon_c + Vec2::new(0.0, -mr - 22.0), 13.0, inked(COLOR_TEXT_DIM), Anchor::Center));
            m.push(Mark::text("Dünya", earth_c + Vec2::new(0.0, er + 6.0), 13.0, inked(COLOR_TEXT_DIM), Anchor::Center));
            if names {
                m.push(Mark::text("Tam gölge", earth_c + Vec2::new(70.0, -7.0), 12.0, inked(COLOR_TEXT), Anchor::Center));
                m.push(Mark::text("Yarı gölge", Vec2::new(earth_c.x + 92.0, mid - pr(92.0) - 18.0), 12.0, inked(COLOR_TEXT_DIM), Anchor::Center));
            }
            m.push(Mark::text(eclipse_text(e, false), Vec2::new(x0 + w / 2.0, top + box_h + 4.0), 14.0, inked(if e == Eclipse::None { COLOR_TEXT_DIM } else { COLOR_PICK }), Anchor::Center));
        }
        // --- The tilted orbit and its nodes.
        let oc = Vec2::new(rect.0.x + rect.1.x / 2.0, rect.0.y + rect.1.y * 0.87);
        let (rx, ry) = (rect.1.x * 0.3, rect.1.y * 0.05);
        // The ecliptic plane seen obliquely, and the Moon's orbit crossing
        // it at the nodes: the near half above the plane (solid), the far
        // half below it (dashed).
        let ecl: Vec<Vec2> = (0..=64).map(|i| {
            let t = TAU * i as f32 / 64.0;
            oc + Vec2::new(rx * t.cos(), ry * t.sin())
        }).collect();
        for k in 0..64 {
            m.push(Mark::Tri { a: oc, b: ecl[k], c: ecl[k + 1], style: screen([1.0, 0.82, 0.25, 0.12]) });
        }
        m.push(Mark::line(ecl, 1.4, inked(COLOR_SUN)));
        let rm = rx * 0.68;
        let orbit_pt = |t: f32| oc + Vec2::new(rm * t.cos(), rm * t.sin() * (ry / rx - 0.3));
        let near: Vec<Vec2> = (0..=32).map(|i| orbit_pt(PI * i as f32 / 32.0)).collect();
        let far: Vec<Vec2> = (0..=32).map(|i| orbit_pt(PI + PI * i as f32 / 32.0)).collect();
        m.push(Mark::line(near, 1.8, inked(COLOR_LINE)));
        m.push(Mark::dashed(far, 1.4, inked(COLOR_LINE)));
        m.push(Mark::Dot { c: oc, r: 6.0, style: screen(COLOR_EARTH), filled: true });
        for s in [-1.0f32, 1.0] {
            let p = oc + Vec2::new(s * rm, 0.0);
            m.push(Mark::Dot { c: p, r: 4.0, style: inked(COLOR_PICK), filled: true });
            m.push(Mark::text("Düğüm", p + Vec2::new(s * 8.0, 2.0), 12.0, inked(COLOR_PICK), if s < 0.0 { Anchor::Right } else { Anchor::Left }));
        }
        m.push(Mark::text("Ay'ın yörüngesi (5° eğik)", orbit_pt(FRAC_PI_2) + Vec2::new(0.0, -20.0), 12.0, inked(COLOR_LINE), Anchor::Center));
        m.push(Mark::text("Dünya'nın yörünge düzlemi", oc + Vec2::new(rx * 0.62, ry + 2.0), 12.0, inked(COLOR_SUN), Anchor::Center));
        m
    }

    fn tides_scene(&self, rect: (Vec2, Vec2), age: f32) -> Vec<Mark> {
        let mut m = Vec::new();
        let c = rect.0 + Vec2::new(rect.1.x * 0.5, rect.1.y * 0.5);
        let er = (rect.1.y * 0.2).min(110.0);
        sun_rays(&mut m, rect, c, er + 70.0);
        let theta_m = PI + phase_angle(age);
        let moon_dir = Vec2::new(theta_m.cos(), -theta_m.sin());
        let (am, asun) = (26.0, if self.opt() { 12.0 } else { 0.0 });
        let level = |th: f32| er + 22.0 + am * (2.0 * (th - theta_m)).cos() + asun * (2.0 * (th - PI)).cos();
        let n = 120;
        let pts: Vec<Vec2> = (0..=n).map(|i| {
            let th = TAU * i as f32 / n as f32;
            c + Vec2::new(th.cos(), -th.sin()) * level(th)
        }).collect();
        for k in 0..n {
            let (a0, a1) = (TAU * k as f32 / n as f32, TAU * (k + 1) as f32 / n as f32);
            let (i0, i1) = (c + Vec2::new(a0.cos(), -a0.sin()) * er, c + Vec2::new(a1.cos(), -a1.sin()) * er);
            m.push(Mark::Tri { a: i0, b: pts[k], c: pts[k + 1], style: screen(COLOR_WATER) });
            m.push(Mark::Tri { a: i0, b: pts[k + 1], c: i1, style: screen(COLOR_WATER) });
        }
        m.push(Mark::line(pts, 2.0, inked(COLOR_WATER)));
        m.push(Mark::line(circle_points(c, er + 22.0, 72), 1.0, screen(COLOR_AXIS)));
        lit_body(&mut m, c, er, Vec2::new(-1.0, 0.0), COLOR_EARTH);
        m.push(Mark::text("Dünya", c + Vec2::new(0.0, -8.0), 15.0, inked(COLOR_TEXT), Anchor::Center));
        // High and low water marks.
        let (mut hi, mut lo) = (0.0f32, 0.0f32);
        let (mut hv, mut lv) = (f32::NEG_INFINITY, f32::INFINITY);
        for i in 0..360 {
            let th = TAU * i as f32 / 360.0;
            let v = level(th);
            if v > hv {
                hv = v;
                hi = th;
            }
            if v < lv {
                lv = v;
                lo = th;
            }
        }
        for (th, word) in [(hi, "Kabarma"), (hi + PI, "Kabarma"), (lo, "Alçalma"), (lo + PI, "Alçalma")] {
            let d = Vec2::new(th.cos(), -th.sin());
            let p = c + d * (level(th) + 24.0);
            let anchor = if d.x > 0.3 { Anchor::Left } else if d.x < -0.3 { Anchor::Right } else { Anchor::Center };
            m.push(Mark::text(word, p + Vec2::new(0.0, -8.0), 13.0, inked(if word == "Kabarma" { COLOR_WATER } else { COLOR_TEXT_DIM }), anchor));
        }
        // The Moon.
        let mr_dist = (rect.1.y * 0.43).min(rect.1.x * 0.4);
        let mc = c + moon_dir * mr_dist;
        moon_ball(&mut m, mc, 14.0, Vec2::new(-1.0, 0.0));
        m.push(Mark::text("Ay", mc + Vec2::new(0.0, 18.0), 13.0, inked(COLOR_TEXT_DIM), Anchor::Center));
        m.push(Mark::dashed(vec![c + moon_dir * (er + 50.0), mc - moon_dir * 20.0], 1.0, inked(COLOR_AXIS)));
        m.push(Mark::text(format!("{} - {} gün", phase_name(age), num(age, 1)), Vec2::new(rect.0.x + rect.1.x - 16.0, rect.0.y + 14.0), 15.0, inked(COLOR_LINE), Anchor::Right));
        m.push(Mark::text("Ölçeksiz, abartılı", Vec2::new(rect.0.x + rect.1.x - 16.0, rect.0.y + rect.1.y - 26.0), 12.0, screen(COLOR_TEXT_DIM), Anchor::Right));
        m
    }

    // --- Ink -------------------------------------------------------------

    pub fn stamp_lines(&self, screen_size: Vec2, ink: [f32; 4], now: f64) -> Vec<InkLine> {
        let size = Vec2::new(STAMP_W.min(screen_size.x - 160.0), STAMP_H.min(screen_size.y - 240.0));
        let top_left = Vec2::new((screen_size.x - size.x) / 2.0, ((screen_size.y - 130.0 - size.y) / 2.0).max(20.0));
        marks::to_ink(&self.scene((top_left, size), self.age_at(now), true), ink)
    }

    // --- Drawing ---------------------------------------------------------

    fn result_lines(&self, age: f32) -> Vec<(String, [f32; 4])> {
        match self.mode {
            Mode::Phases => {
                let (rise, transit, set) = rise_transit_set(age);
                vec![
                    (format!("{} · aydınlık %{}", phase_name(age), num(illumination(age) * 100.0, 0)), COLOR_PICK),
                    (format!("Doğuş ≈ {} · en yüksek ≈ {}", clock(rise), clock(transit)), COLOR_TEXT),
                    (format!("Batış ≈ {} (yaklaşık)", clock(set)), COLOR_TEXT),
                    ("Ay'ın hep yarısı aydınlıktır; Dünya'dan".into(), COLOR_TEXT_DIM),
                    ("bu yarının ne kadarı görünür, evreyi o".into(), COLOR_TEXT_DIM),
                    ("belirler. Evreler 29,5 günde tekrarlanır.".into(), COLOR_TEXT_DIM),
                    ("Ay her gün ~50 dk geç doğar.".into(), COLOR_TEXT_DIM),
                ]
            }
            Mode::Rotation => vec![
                (format!("Yörüngede {} gün (27,3 günde bir tur)", num(age, 1)), COLOR_TEXT),
                ("Ay kendi ekseni çevresinde de 27,3".into(), COLOR_TEXT),
                ("günde döner: eş zamanlı dönme.".into(), COLOR_TEXT),
                ("Bu yüzden Ay'ın arka yüzü Dünya'dan".into(), COLOR_TEXT_DIM),
                ("hiç görülmez.".into(), COLOR_TEXT_DIM),
                ("Evreler 29,5 günde tekrarlanır: bu sürede".into(), COLOR_TEXT_DIM),
                ("Dünya da Güneş çevresinde ilerler.".into(), COLOR_TEXT_DIM),
            ],
            Mode::Eclipses => vec![
                (format!("Ay, yörünge düzleminden {}° {}", num(self.beta.abs(), 1), if self.beta > 0.05 { "yukarıda" } else if self.beta < -0.05 { "aşağıda" } else { "(düğümde)" }), COLOR_TEXT),
                (format!("Yeni Ay: {}", eclipse_text(solar_eclipse(self.beta), true)), COLOR_PICK),
                (format!("Dolunay: {}", eclipse_text(lunar_eclipse(self.beta), false)), COLOR_PICK),
                ("Ay'ın yörüngesi 5° eğik olduğundan çoğu".into(), COLOR_TEXT_DIM),
                ("Yeni Ay ve Dolunay'da Ay gölgenin altından".into(), COLOR_TEXT_DIM),
                ("ya da üstünden geçer. Tutulma için Ay".into(), COLOR_TEXT_DIM),
                ("düğüm noktalarından birine yakın olmalı.".into(), COLOR_TEXT_DIM),
            ],
            Mode::Tides => {
                let f = (age / SYNODIC).rem_euclid(1.0) * 4.0;
                let off = (f - f.round()).abs();
                let kind = if f.round() as i32 % 2 == 0 && off < 0.25 {
                    ("En büyük gelgit: Ay ve Güneş aynı doğrultuda", COLOR_WATER)
                } else if f.round() as i32 % 2 == 1 && off < 0.25 {
                    ("En küçük gelgit: Ay ve Güneş dik açıda", COLOR_TEXT)
                } else {
                    ("Ara gelgit", COLOR_TEXT)
                };
                vec![
                    (kind.0.to_string(), kind.1),
                    ("Ay'ın çekimi Dünya'nın iki yanında".into(), COLOR_TEXT),
                    ("suyu kabartır: günde 2 kabarma, 2 alçalma".into(), COLOR_TEXT),
                    ("(yaklaşık 12 sa 25 dk arayla).".into(), COLOR_TEXT_DIM),
                    ("Güneş'in etkisi Ay'ınkinin yarısı kadardır.".into(), COLOR_TEXT_DIM),
                    ("Gelgit her gün ~50 dk gecikir.".into(), COLOR_TEXT_DIM),
                ]
            }
        }
    }

    fn slider_text(&self, k: usize, age: f32) -> String {
        if k == 0 {
            if self.mode == Mode::Rotation {
                format!("Gün {}", num(age, 1))
            } else {
                format!("Ay'ın yaşı {}", num(age, 1))
            }
        } else {
            format!("Yükseklik {}°", num(self.beta, 1))
        }
    }

    fn slider_fraction(&self, k: usize, age: f32) -> f32 {
        if k == 0 {
            age / self.period()
        } else {
            (self.beta / TILT + 1.0) / 2.0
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
        let (v, i, gv, gi) = (out_vertices, out_indices, glyph_vertices, glyph_indices);
        push_rect(self.position, Vec2::new(self.panel_width(), self.panel_height()), COLOR_PANEL_BG, v, i);
        let (header_pos, header_size) = self.header_rect();
        push_rect(header_pos, header_size, COLOR_HEADER, v, i);
        font_atlas.push_text("Ay'ın hareketleri", header_pos + Vec2::new(PADDING, 10.0), 16.0, COLOR_TEXT, gv, gi);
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
        let age = self.age_at(now);
        marks::draw(&self.scene(view, age, false), font_atlas, v, i, gv, gi);

        for (k, (mode, name)) in MODES.iter().enumerate() {
            button(self.mode_rect(k), name, if *mode == self.mode { COLOR_KEY_ACTIVE } else { COLOR_KEY_IDLE }, font_atlas, v, i, gv, gi);
        }
        for k in 0..2 {
            let (pos, size) = self.slot_rect(1 + k);
            push_rect(pos, size, COLOR_FIELD, v, i);
            let used = self.slider_used(k);
            font_atlas.push_text(&self.slider_text(k, age), pos + Vec2::new(12.0, 14.0), 16.0, if used { COLOR_TEXT } else { COLOR_TEXT_OFF }, gv, gi);
            let (x0, x1, y) = self.slider_track(k);
            let x = x0 + (x1 - x0) * self.slider_fraction(k, age).clamp(0.0, 1.0);
            let (fill, knob) = if used { (COLOR_SLIDER, COLOR_TEXT) } else { (COLOR_KEY_IDLE, COLOR_TEXT_OFF) };
            push_line(Vec2::new(x0, y), Vec2::new(x1, y), 4.0, COLOR_KEY_IDLE, v, i);
            if k == 1 {
                // Fill from the middle (0°) for the height slider.
                let xm = (x0 + x1) / 2.0;
                push_line(Vec2::new(xm, y), Vec2::new(x, y), 4.0, fill, v, i);
                push_line(Vec2::new(xm, y - 9.0), Vec2::new(xm, y + 9.0), 2.0, COLOR_TEXT_DIM, v, i);
            } else {
                push_line(Vec2::new(x0, y), Vec2::new(x, y), 4.0, fill, v, i);
                for q in 1..4 {
                    let tx = x0 + (x1 - x0) * q as f32 / 4.0;
                    push_line(Vec2::new(tx, y - 9.0), Vec2::new(tx, y + 9.0), 2.0, COLOR_TEXT_DIM, v, i);
                }
            }
            push_circle(Vec2::new(x, y), 11.0, knob, 20, v, i);
        }
        let (rpos, rsize) = self.slot_rect(3);
        push_rect(rpos, rsize, COLOR_FIELD, v, i);
        for (k, (line, color)) in self.result_lines(age).iter().enumerate() {
            let mut h = 15.0;
            while font_atlas.measure(line, h) > rsize.x - 24.0 && h > 11.0 {
                h -= 0.5;
            }
            push_rich(font_atlas, line, rpos + Vec2::new(12.0, 12.0 + k as f32 * 26.0), h, *color, Anchor::Left, gv, gi);
        }
        button(self.option_rect(), self.option_label(), if self.opt() { COLOR_KEY_ACTIVE } else { COLOR_KEY_IDLE }, font_atlas, v, i, gv, gi);
        let running = self.running_since.is_some();
        let play_color = if self.mode == Mode::Eclipses { COLOR_FIELD } else if running { COLOR_KEY_ACTIVE } else { COLOR_KEY_IDLE };
        button(self.play_rect(), if running { "Durdur" } else { "Başlat" }, play_color, font_atlas, v, i, gv, gi);
        button(self.stamp_rect(), "Tahtaya bas", COLOR_KEY_STAMP, font_atlas, v, i, gv, gi);
    }
}

fn eclipse_text(e: Eclipse, solar: bool) -> &'static str {
    match (e, solar) {
        (Eclipse::None, _) => "tutulma olmaz",
        (Eclipse::Total, true) => "tam Güneş tutulması",
        (Eclipse::Partial, true) => "parçalı Güneş tutulması",
        (Eclipse::Total, false) => "tam Ay tutulması",
        (Eclipse::Partial, false) => "parçalı Ay tutulması",
        (Eclipse::Penumbral, _) => "yarı gölge tutulması",
    }
}

/// Orbit center and radius of the phases figure.
fn phase_frame(rect: (Vec2, Vec2)) -> (Vec2, f32) {
    let c = rect.0 + Vec2::new(rect.1.x * 0.36, rect.1.y * 0.52);
    (c, (rect.1.y * 0.29).min(rect.1.x * 0.21))
}

/// Parallel sunlight from the left edge up to `x_end` around `c`.
fn sun_rays(m: &mut Vec<Mark>, rect: (Vec2, Vec2), c: Vec2, reach: f32) {
    let x0 = rect.0.x + 14.0;
    for k in [-2, -1, 1, 2] {
        let y = c.y + k as f32 * reach * 0.42;
        if y < rect.0.y + 30.0 || y > rect.0.y + rect.1.y - 20.0 {
            continue;
        }
        m.push(Mark::arrow(Vec2::new(x0, y), Vec2::new(x0 + 60.0, y), 1.6, inked(COLOR_RAY)));
    }
    m.push(Mark::text("Güneş ışınları", Vec2::new(x0, rect.0.y + 12.0), 14.0, inked(COLOR_SUN), Anchor::Left));
}

fn fan(c: Vec2, r: f32, a0: f32, a1: f32, color: [f32; 4]) -> Vec<Mark> {
    let n = 28;
    (0..n)
        .map(|k| {
            let p = |j: usize| {
                let a = a0 + (a1 - a0) * j as f32 / n as f32;
                c + Vec2::new(a.cos(), a.sin()) * r
            };
            Mark::Tri { a: c, b: p(k), c: p(k + 1), style: screen(color) }
        })
        .collect()
}

/// A body lit from direction `to_sun`: colored disc, night half, outline,
/// terminator.
fn lit_body(m: &mut Vec<Mark>, c: Vec2, r: f32, to_sun: Vec2, color: [f32; 4]) {
    let s = to_sun.y.atan2(to_sun.x);
    m.extend(fan(c, r, 0.0, TAU, color));
    m.extend(fan(c, r, s + FRAC_PI_2, s + 1.5 * PI, COLOR_NIGHT));
    m.push(Mark::line(circle_points(c, r, 28), 1.6, inked(COLOR_LINE)));
    let across = Vec2::new(-to_sun.y, to_sun.x);
    m.push(Mark::line(vec![c + across * r, c - across * r], 1.0, inked(COLOR_AXIS)));
}

fn moon_ball(m: &mut Vec<Mark>, c: Vec2, r: f32, to_sun: Vec2) {
    lit_body(m, c, r, to_sun, COLOR_MOON_LIT);
}

fn earth(m: &mut Vec<Mark>, c: Vec2, r: f32) {
    lit_body(m, c, r, Vec2::new(-1.0, 0.0), COLOR_EARTH);
}

fn sun(m: &mut Vec<Mark>, c: Vec2, r: f32) {
    m.push(Mark::Dot { c, r, style: screen(COLOR_SUN_FILL), filled: true });
    m.push(Mark::line(circle_points(c, r, 32), 2.0, inked(COLOR_SUN)));
    m.push(Mark::text("Güneş", c + Vec2::new(0.0, r + 6.0), 13.0, inked(COLOR_SUN), Anchor::Center));
}

/// The Moon's face as seen from Earth at `age`: dark disc, lit part, and
/// for ink the outline plus the terminator curve. Northern view: the
/// waxing Moon is lit on the right.
fn phase_disc(m: &mut Vec<Mark>, c: Vec2, r: f32, age: f32, south: bool, big: bool) {
    let ph = phase_angle(age);
    let wax = ph < PI;
    let flip = if south { -1.0 } else { 1.0 };
    m.push(Mark::Dot { c, r, style: screen(COLOR_MOON_DARK), filled: true });
    let n = 24;
    let limb = |t: f32| -> Vec2 {
        let x = if wax { r * t.cos() } else { -r * t.cos() };
        c + Vec2::new(flip * x, r * t.sin())
    };
    let term = |t: f32| -> Vec2 {
        let x = if wax { r * ph.cos() * t.cos() } else { -r * ph.cos() * t.cos() };
        c + Vec2::new(flip * x, r * t.sin())
    };
    for k in 0..n {
        let (t0, t1) = (-FRAC_PI_2 + PI * k as f32 / n as f32, -FRAC_PI_2 + PI * (k + 1) as f32 / n as f32);
        let (a, b, cc, d) = (limb(t0), limb(t1), term(t1), term(t0));
        m.push(Mark::Tri { a, b, c: cc, style: screen(COLOR_MOON_LIT) });
        m.push(Mark::Tri { a, b: cc, c: d, style: screen(COLOR_MOON_LIT) });
    }
    m.push(Mark::line(circle_points(c, r, 32), if big { 2.2 } else { 1.2 }, inked(COLOR_LINE)));
    // Terminator (skip when it is on the limb: new / full moon).
    if ph.cos().abs() < 0.97 {
        let curve: Vec<Vec2> = (0..=n).map(|k| term(-FRAC_PI_2 + PI * k as f32 / n as f32)).collect();
        m.push(Mark::line(curve, if big { 2.0 } else { 1.0 }, inked(COLOR_LINE)));
    }
    // Ink: hatch the dark side of the big disc so the stamp reads.
    if big {
        let mut y = -r + 8.0;
        while y < r - 4.0 {
            let half = (r * r - y * y).sqrt();
            let t = (y / r).asin();
            let tx = term(t).x;
            let lx = c.x + if (flip > 0.0) == wax { -half } else { half };
            if (tx - lx).abs() > 4.0 {
                m.push(Mark::line(vec![Vec2::new(lx, c.y + y), Vec2::new(tx, c.y + y)], 1.0, Style { color: [0.0; 4], ink: true }));
            }
            y += 9.0;
        }
    }
}

/// A Moon at `p` with a marked face pointing at `target` (or, for the
/// ghost, pointing that way regardless).
fn face_moon(m: &mut Vec<Mark>, target: Vec2, p: Vec2, r: f32, ghost: bool, color: [f32; 4]) {
    let (c, toward) = if ghost { (target, (p - target).normalize_or_zero()) } else { (p, (target - p).normalize_or_zero()) };
    m.push(Mark::Dot { c, r, style: screen(COLOR_MOON_DARK), filled: true });
    let line = circle_points(c, r, 28);
    if ghost {
        m.push(Mark::dashed(line, 1.4, inked(color)));
    } else {
        m.push(Mark::line(line, 1.8, inked(color)));
    }
    // The marked face: a red cap on the near side.
    let a = toward.y.atan2(toward.x);
    let cap: Vec<Vec2> = (0..=10).map(|k| {
        let t = a - 0.6 + 1.2 * k as f32 / 10.0;
        c + Vec2::new(t.cos(), t.sin()) * r
    }).collect();
    m.push(Mark::line(cap, 4.0, inked(COLOR_FACE)));
    m.push(Mark::line(vec![c, c + toward * r * 0.7], 1.6, inked(COLOR_FACE)));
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
    fn phases_and_times() {
        assert_eq!(phase_name(0.0), "Yeni Ay");
        assert_eq!(phase_name(SYNODIC / 4.0), "İlk Dördün");
        assert_eq!(phase_name(SYNODIC / 2.0), "Dolunay");
        assert_eq!(phase_name(3.0 * SYNODIC / 4.0), "Son Dördün");
        assert_eq!(phase_name(SYNODIC - 0.2), "Yeni Ay");
        assert_eq!(phase_name(4.0), "Hilal");
        assert_eq!(phase_name(8.9), "Şişkin Ay");
        assert_eq!(phase_name(8.0), "İlk Dördün");
        assert_eq!(phase_name(25.0), "Hilal");
        assert!(illumination(0.0) < 1e-6);
        assert!((illumination(SYNODIC / 2.0) - 1.0).abs() < 1e-6);
        assert!((illumination(SYNODIC / 4.0) - 0.5).abs() < 1e-4);
        assert!(waxing(5.0) && !waxing(20.0));
        // Full moon rises at sunset, first quarter at noon.
        assert!((rise_transit_set(SYNODIC / 2.0).0 - 18.0).abs() < 1e-3);
        assert!((rise_transit_set(SYNODIC / 4.0).0 - 12.0).abs() < 1e-3);
    }

    #[test]
    fn eclipses_need_the_moon_near_a_node() {
        assert_eq!(lunar_eclipse(0.0), Eclipse::Total);
        assert_eq!(lunar_eclipse(0.6), Eclipse::Partial);
        assert_eq!(lunar_eclipse(1.2), Eclipse::Penumbral);
        assert_eq!(lunar_eclipse(-3.0), Eclipse::None);
        assert_eq!(solar_eclipse(0.3), Eclipse::Total);
        assert_eq!(solar_eclipse(-1.2), Eclipse::Partial);
        assert_eq!(solar_eclipse(5.0), Eclipse::None);
    }

    #[test]
    fn panel_presses_and_stamps() {
        let mut mo = Moon::new(SCREEN);
        assert!(mo.position.x >= 0.0 && mo.position.x + mo.panel_width() <= SCREEN.x);
        assert!(mo.position.y + mo.panel_height() <= SCREEN.y - 75.0);
        assert!(Moon::slot_heights()[3] > 180.0);
        let c = |r: (Vec2, Vec2)| r.0 + r.1 / 2.0;
        // The age slider catches full moon.
        let (x0, x1, y) = mo.slider_track(0);
        mo.press_at(Vec2::new(x0 + (x1 - x0) * 0.49, y), 0.0);
        assert_eq!(mo.age, SYNODIC / 2.0);
        // The height slider is off outside eclipses.
        let (x0, _, y) = mo.slider_track(1);
        assert_eq!(mo.press_at(Vec2::new(x0 + 3.0, y), 0.0), MoonPress::Other);
        // Tapping the bottom Moon (first quarter) in the phases figure.
        let (oc, r) = phase_frame(mo.view_rect());
        mo.press_at(oc + Vec2::new(0.0, r), 0.0);
        assert!((mo.age - SYNODIC / 4.0).abs() < 1e-4);
        // Playing advances the age.
        mo.press_at(c(mo.play_rect()), 1.0);
        mo.press_at(c(mo.play_rect()), 2.0);
        assert!((mo.age - (SYNODIC / 4.0 + DAYS_PER_S)).abs() < 1e-3);
        for k in 0..MODES.len() {
            mo.press_at(c(mo.mode_rect(k)), 3.0);
            assert_eq!(mo.mode, MODES[k].0);
            for opt in [false, true] {
                mo.option[k] = opt;
                for (age, beta) in [(0.0, 0.0), (5.3, 1.0), (SYNODIC / 2.0, -0.6), (22.0, 5.1), (27.0, -5.1)] {
                    mo.age = age.min(mo.period() - 0.1);
                    mo.beta = beta;
                    let marks = mo.scene((Vec2::new(510.0, 200.0), Vec2::new(STAMP_W, STAMP_H)), mo.age, true);
                    assert_eq!(marks::missing_glyphs(&marks), vec![], "{:?}", mo.mode);
                    let lines = mo.stamp_lines(SCREEN, [1.0; 4], 0.0);
                    assert!(lines.len() > 5);
                    for l in &lines {
                        for p in &l.points {
                            assert!(p.x.is_finite() && p.x >= 0.0 && p.x <= SCREEN.x && p.y >= 0.0 && p.y <= SCREEN.y - 70.0, "{:?}: {p:?}", mo.mode);
                        }
                    }
                    assert!(mo.result_lines(mo.age).len() >= 6);
                }
            }
        }
    }
}
