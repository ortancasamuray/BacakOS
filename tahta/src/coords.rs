//! Draggable "Koordinat ve yerel saat" panel (geography), three modes:
//!
//! * Enlem: a cross-section of the Earth, the latitude angle at the
//!   center, the parallel and its radius (r·cos φ), the height of Polaris
//!   above the horizon (= latitude); parallel length, 1° of longitude,
//!   rotation speed.
//! * Boylam ve yerel saat: the Earth seen from above the North Pole,
//!   lit from the left, meridians every 15° turning west → east; two
//!   places A and B, local time difference 4 min per degree.
//! * Saat dilimleri: 24 ideal 15° zones on a strip −180°..180°, the
//!   prime meridian and the date line, Türkiye (26°–45° D) on UTC+3
//!   (the 45° D meridian's local time), a place P's local vs zone time.
//!
//! Eight city buttons fill in coordinates in every mode. "Tahtaya bas"
//! stamps the figure (see `marks.rs`).

use bacak_dil::trt;
use std::f32::consts::{FRAC_PI_2, PI, TAU};

use glam::Vec2;

use crate::font_atlas::{FontAtlas, GlyphVertex};
use crate::ink::InkLine;
use crate::marks::{self, push_rich_in, Anchor, Mark, Style};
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

/// Equator length (km), rotation speed at the equator (km/h), km per
/// degree of a great circle.
pub const EQUATOR_KM: f32 = 40_076.0;
pub const EQUATOR_KMH: f32 = 1670.0;
pub const KM_PER_DEG: f32 = 111.32;
/// Türkiye's longitudes and the meridian of its common time.
const TR_WEST: f32 = 26.0;
const TR_EAST: f32 = 45.0;
const TR_MERIDIAN: f32 = 45.0;
/// Hours per second while playing (longitude mode).
const HOURS_PER_S: f32 = 1.5;

/// (name, latitude, longitude), whole degrees; + is north / east.
pub const CITIES: [(&str, f32, f32); 8] = [
    ("Londra", 51.0, 0.0),
    ("İstanbul", 41.0, 29.0),
    ("Ankara", 40.0, 33.0),
    ("Van", 38.0, 43.0),
    ("Gökçeada", 40.0, 26.0),
    ("New York", 41.0, -74.0),
    ("Tokyo", 36.0, 140.0),
    ("Rio", -23.0, -43.0),
];

const COLOR_PANEL_BG: [f32; 4] = [0.12, 0.13, 0.17, 0.96];
const COLOR_HEADER: [f32; 4] = [0.18, 0.19, 0.24, 1.0];
const COLOR_FIELD: [f32; 4] = [0.06, 0.07, 0.09, 1.0];
const COLOR_TEXT: [f32; 4] = [0.95, 0.95, 0.97, 1.0];
const COLOR_TEXT_DIM: [f32; 4] = [0.95, 0.95, 0.97, 0.55];
const COLOR_TEXT_OFF: [f32; 4] = [0.95, 0.95, 0.97, 0.3];
const COLOR_LINE: [f32; 4] = [0.85, 0.87, 0.92, 1.0];
const COLOR_AXIS: [f32; 4] = [0.85, 0.87, 0.92, 0.45];
const COLOR_GRID: [f32; 4] = [0.85, 0.87, 0.92, 0.25];
const COLOR_SUN: [f32; 4] = [1.0, 0.82, 0.25, 1.0];
const COLOR_RAY: [f32; 4] = [1.0, 0.82, 0.25, 0.7];
const COLOR_EARTH: [f32; 4] = [0.20, 0.45, 0.80, 0.55];
const COLOR_NIGHT: [f32; 4] = [0.02, 0.03, 0.08, 0.6];
const COLOR_A: [f32; 4] = [0.98, 0.62, 0.25, 1.0];
const COLOR_B: [f32; 4] = [0.45, 0.85, 0.55, 1.0];
const COLOR_DATE: [f32; 4] = [0.98, 0.40, 0.35, 1.0];
const COLOR_ZONE_A: [f32; 4] = [0.45, 0.72, 1.0, 0.16];
const COLOR_ZONE_B: [f32; 4] = [0.45, 0.72, 1.0, 0.06];
const COLOR_TR: [f32; 4] = [0.98, 0.62, 0.25, 0.45];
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

// --- Geography -------------------------------------------------------------

/// "41° K", "23° G", "0°".
pub fn lat_name(lat: f32) -> String {
    let d = lat.abs().round() as i32;
    if d == 0 {
        "0°".into()
    } else {
        format!("{d}° {}", crate::earth::degree_letter(if lat > 0.0 { "K" } else { "G" }))
    }
}

/// "29° D", "74° B", "0°", "180°".
pub fn lon_name(lon: f32) -> String {
    let d = lon.abs().round() as i32;
    if d == 0 || d == 180 {
        format!("{d}°")
    } else {
        format!("{d}° {}", crate::earth::degree_letter(if lon > 0.0 { "D" } else { "B" }))
    }
}

/// Length of the parallel at `lat` (km).
pub fn parallel_km(lat: f32) -> f32 {
    EQUATOR_KM * lat.to_radians().cos()
}

/// Distance between meridians 1° apart at `lat` (km).
pub fn degree_of_longitude_km(lat: f32) -> f32 {
    KM_PER_DEG * lat.to_radians().cos()
}

/// Rotation speed of the ground at `lat` (km/h).
pub fn rotation_kmh(lat: f32) -> f32 {
    EQUATOR_KMH * lat.to_radians().cos()
}

/// Local (solar) time at `lon_b` when it is `time_a` at `lon_a`; hours,
/// may run past 24 or below 0 (next / previous day).
pub fn local_time(time_a: f32, lon_a: f32, lon_b: f32) -> f32 {
    time_a + (lon_b - lon_a) / 15.0
}

/// The ideal 15° zone of a longitude: −12..=12 hours from UTC.
pub fn zone(lon: f32) -> i32 {
    ((lon / 15.0).round() as i32).clamp(-12, 12)
}

/// "13:04", plus " (ertesi gün)" / " (önceki gün)" when it wraps.
pub fn clock_day(h: f32) -> String {
    let minutes = (h * 60.0).round() as i32;
    let day = minutes.div_euclid(24 * 60);
    let m = minutes.rem_euclid(24 * 60);
    let t = format!("{:02}:{:02}", m / 60, m % 60);
    match day {
        0 => t,
        d if d > 0 => trt("{} (ertesi gün)", &[&t]),
        _ => trt("{} (önceki gün)", &[&t]),
    }
}

fn clock(h: f32) -> String {
    let m = ((h * 60.0).round() as i32).rem_euclid(24 * 60);
    format!("{:02}:{:02}", m / 60, m % 60)
}

/// "1 sa 4 dk" / "64 dk".
fn duration(minutes: f32) -> String {
    let m = minutes.round() as i32;
    if m < 60 {
        trt("{} dk", &[&m])
    } else if m % 60 == 0 {
        trt("{} sa", &[&(m / 60)])
    } else {
        trt("{} sa {} dk", &[&(m / 60), &(m % 60)])
    }
}

fn thousands(n: u64) -> String {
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

/// Türkiye's common time: the zone of the 45° D meridian (UTC+3).
fn tr_zone() -> i32 {
    zone(TR_MERIDIAN)
}

fn zone_name(z: i32) -> String {
    match z {
        0 => "UTC".into(),
        z if z > 0 => trt("UTC+{}", &[&z]),
        z => trt("UTC−{}", &[&-z]),
    }
}

// --- Panel -----------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Mode {
    Latitude,
    Longitude,
    Zones,
}

const MODES: [(Mode, &str); 3] = [(Mode::Latitude, "Enlem"), (Mode::Longitude, "Boylam ve saat"), (Mode::Zones, "Saat dilimleri")];

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum CoordsPress {
    Move,
    Close,
    Slider(usize),
    Stamp,
    Other,
}

pub struct Coords {
    pub position: Vec2,
    mode: Mode,
    lat: f32,
    lon_a: f32,
    lon_b: f32,
    /// Local time at A (longitude mode).
    time_a: f32,
    lon_p: f32,
    /// UTC (zones mode).
    utc: f32,
    /// Polaris / city buttons set B (else A) / city clocks.
    option: [bool; 3],
    running_since: Option<f64>,
}

impl Coords {
    pub fn new(screen_size: Vec2) -> Self {
        let mut c = Self {
            position: Vec2::ZERO,
            mode: Mode::Latitude,
            lat: 41.0,
            lon_a: 26.0,
            lon_b: 45.0,
            time_a: 12.0,
            lon_p: 29.0,
            utc: 9.0,
            option: [true, true, true],
            running_since: None,
        };
        let size = Vec2::new(c.panel_width(), c.panel_height());
        c.position = Vec2::new((screen_size.x - size.x) / 2.0, ((screen_size.y - 120.0 - size.y) / 2.0).max(12.0));
        c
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

    /// The running clock: A's time (longitude) or UTC (zones).
    fn time_at(&self, now: f64) -> f32 {
        let dt = self.running_since.map_or(0.0, |s| (now - s).max(0.0) as f32 * HOURS_PER_S);
        let base = if self.mode == Mode::Zones { self.utc } else { self.time_a };
        (base + dt).rem_euclid(24.0)
    }

    fn pause(&mut self, now: f64) {
        if self.running_since.is_some() {
            let t = self.time_at(now);
            if self.mode == Mode::Zones {
                self.utc = t;
            } else {
                self.time_a = t;
            }
            self.running_since = None;
        }
    }

    fn slider_count(&self) -> usize {
        match self.mode {
            Mode::Latitude => 1,
            Mode::Longitude => 3,
            Mode::Zones => 2,
        }
    }

    fn option_label(&self) -> &'static str {
        match self.mode {
            Mode::Latitude => "Kutup Yıldızı",
            Mode::Longitude => {
                if self.opt() {
                    "Şehir → B"
                } else {
                    "Şehir → A"
                }
            }
            Mode::Zones => "Şehir saatleri",
        }
    }

    // --- Layout ----------------------------------------------------------

    fn slot_heights() -> [f32; 8] {
        let presets = 2.0 * BTN_H + GAP;
        [BTN_H, presets, BTN_H, BTN_H, BTN_H, VIEW_H - presets - 6.0 * BTN_H - 7.0 * GAP, BTN_H, BTN_H]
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
        let w = (size.x - 2.0 * GAP) / 3.0;
        (pos + Vec2::new(k as f32 * (w + GAP), 0.0), Vec2::new(w, BTN_H))
    }

    fn city_rect(&self, k: usize) -> (Vec2, Vec2) {
        let (pos, size) = self.slot_rect(1);
        let w = (size.x - 3.0 * GAP) / 4.0;
        (pos + Vec2::new((k % 4) as f32 * (w + GAP), (k / 4) as f32 * (BTN_H + GAP)), Vec2::new(w, BTN_H))
    }

    fn slider_track(&self, k: usize) -> (f32, f32, f32) {
        let (pos, size) = self.slot_rect(2 + k);
        (pos.x + LABEL_W, pos.x + size.x - 20.0, pos.y + size.y / 2.0)
    }

    fn half(&self, slot: usize, j: usize) -> (Vec2, Vec2) {
        let (pos, size) = self.slot_rect(slot);
        let w = (size.x - GAP) / 2.0;
        (pos + Vec2::new(j as f32 * (w + GAP), 0.0), Vec2::new(w, size.y))
    }

    fn option_rect(&self) -> (Vec2, Vec2) {
        self.half(6, 0)
    }

    fn play_rect(&self) -> (Vec2, Vec2) {
        self.half(6, 1)
    }

    fn stamp_rect(&self) -> (Vec2, Vec2) {
        self.slot_rect(7)
    }

    // --- Input -----------------------------------------------------------

    pub fn contains(&self, p: Vec2) -> bool {
        rect_contains((self.position, Vec2::new(self.panel_width(), self.panel_height())), p)
    }

    pub fn drag_to(&mut self, p: Vec2, grab_offset: Vec2) {
        self.position = p - grab_offset;
    }

    pub fn press_at(&mut self, p: Vec2, now: f64) -> CoordsPress {
        if rect_contains(self.close_rect(), p) {
            return CoordsPress::Close;
        }
        if rect_contains(self.header_rect(), p) {
            return CoordsPress::Move;
        }
        if rect_contains(self.stamp_rect(), p) {
            return CoordsPress::Stamp;
        }
        if let Some(k) = (0..MODES.len()).find(|&k| rect_contains(self.mode_rect(k), p)) {
            if MODES[k].0 != self.mode {
                self.pause(now);
                self.mode = MODES[k].0;
            }
            return CoordsPress::Other;
        }
        if let Some(k) = (0..CITIES.len()).find(|&k| rect_contains(self.city_rect(k), p)) {
            let (_, lat, lon) = CITIES[k];
            match self.mode {
                Mode::Latitude => self.lat = lat,
                Mode::Longitude => {
                    if self.opt() {
                        self.lon_b = lon;
                    } else {
                        self.lon_a = lon;
                    }
                }
                Mode::Zones => self.lon_p = lon,
            }
            return CoordsPress::Other;
        }
        for k in 0..self.slider_count() {
            if rect_contains(self.slot_rect(2 + k), p) {
                self.pause(now);
                self.set_slider(k, p.x);
                return CoordsPress::Slider(k);
            }
        }
        if rect_contains(self.option_rect(), p) {
            let i = self.mi();
            self.option[i] = !self.option[i];
        } else if rect_contains(self.play_rect(), p) && self.mode != Mode::Latitude {
            if self.running_since.is_some() {
                self.pause(now);
            } else {
                self.running_since = Some(now);
            }
        }
        CoordsPress::Other
    }

    pub fn set_slider(&mut self, k: usize, x: f32) {
        let (x0, x1, _) = self.slider_track(k);
        let u = ((x - x0) / (x1 - x0)).clamp(0.0, 1.0);
        let lon = (-180.0 + 360.0 * u).round();
        let hour = (u * 96.0).round() / 4.0;
        match (self.mode, k) {
            (Mode::Latitude, _) => self.lat = (-90.0 + 180.0 * u).round(),
            (Mode::Longitude, 0) => self.lon_a = lon,
            (Mode::Longitude, 1) => self.lon_b = lon,
            (Mode::Longitude, _) => self.time_a = hour.min(23.75),
            (Mode::Zones, 0) => self.lon_p = lon,
            (Mode::Zones, _) => self.utc = hour.min(23.75),
        }
    }

    fn slider_text(&self, k: usize, t: f32) -> (String, f32) {
        match (self.mode, k) {
            (Mode::Latitude, 0) => (trt("Enlem {}", &[&lat_name(self.lat)]), (self.lat + 90.0) / 180.0),
            (Mode::Longitude, 0) => (format!("A {}", lon_name(self.lon_a)), (self.lon_a + 180.0) / 360.0),
            (Mode::Longitude, 1) => (format!("B {}", lon_name(self.lon_b)), (self.lon_b + 180.0) / 360.0),
            (Mode::Longitude, 2) => (trt("A'da {}", &[&clock(t)]), t / 24.0),
            (Mode::Zones, 0) => (format!("P {}", lon_name(self.lon_p)), (self.lon_p + 180.0) / 360.0),
            (Mode::Zones, 1) => (trt("UTC {}", &[&clock(t)]), t / 24.0),
            _ => (String::new(), 0.0),
        }
    }

    // --- Scenes ----------------------------------------------------------

    fn scene(&self, rect: (Vec2, Vec2), t: f32) -> Vec<Mark> {
        match self.mode {
            Mode::Latitude => self.latitude_scene(rect),
            Mode::Longitude => self.longitude_scene(rect, t),
            Mode::Zones => self.zones_scene(rect, t),
        }
    }

    fn latitude_scene(&self, rect: (Vec2, Vec2)) -> Vec<Mark> {
        let mut m = Vec::new();
        let r = (rect.1.y * 0.36).min(rect.1.x * 0.26);
        let c = rect.0 + Vec2::new(rect.1.x * 0.36, rect.1.y * 0.53);
        disc(&mut m, c, r, COLOR_EARTH);
        m.push(Mark::line(circle_points(c, r, 72), 2.4, inked(COLOR_LINE)));
        // Axis and equator.
        m.push(Mark::dashed(vec![c - Vec2::new(0.0, r + 26.0), c + Vec2::new(0.0, r + 26.0)], 1.4, inked(COLOR_AXIS)));
        m.push(Mark::text(crate::earth::compass_letter("K"), c - Vec2::new(0.0, r + 50.0), 15.0, inked(COLOR_LINE), Anchor::Center));
        m.push(Mark::text(crate::earth::compass_letter("G"), c + Vec2::new(0.0, r + 30.0), 15.0, inked(COLOR_LINE), Anchor::Center));
        m.push(Mark::line(vec![c - Vec2::new(r, 0.0), c + Vec2::new(r, 0.0)], 1.8, inked(COLOR_LINE)));
        m.push(Mark::text("Ekvator 0°", c + Vec2::new(-r + 10.0, 6.0), 13.0, inked(COLOR_TEXT_DIM), Anchor::Left));
        // Other parallels, dim.
        for l in [-60.0f32, -30.0, 30.0, 60.0] {
            let (s, co) = l.to_radians().sin_cos();
            m.push(Mark::line(vec![c + Vec2::new(-r * co, -r * s), c + Vec2::new(r * co, -r * s)], 1.0, screen(COLOR_GRID)));
        }
        // The point, its latitude angle and parallel.
        let phi = self.lat.to_radians();
        let p = c + Vec2::new(phi.cos(), -phi.sin()) * r;
        let on_axis = Vec2::new(c.x, p.y);
        if self.lat.abs() < 89.5 {
            m.push(Mark::dashed(vec![Vec2::new(c.x - (p.x - c.x), p.y), p], 1.6, inked(COLOR_A)));
            m.push(Mark::line(vec![on_axis, p], 2.0, inked(COLOR_B)));
            m.push(Mark::text("r·cos φ", (on_axis + p) / 2.0 + Vec2::new(0.0, if self.lat >= 0.0 { -22.0 } else { 6.0 }), 13.0, inked(COLOR_B), Anchor::Center));
            m.push(Mark::text(trt("{} paraleli", &[&lat_name(self.lat)]), Vec2::new(c.x - (p.x - c.x) - 10.0, p.y - 8.0), 13.0, inked(COLOR_A), Anchor::Right));
        }
        m.push(Mark::line(vec![c, p], 2.2, inked(COLOR_A)));
        if self.lat.abs() > 0.5 {
            let arc: Vec<Vec2> = (0..=20).map(|k| {
                let a = phi * k as f32 / 20.0;
                c + Vec2::new(a.cos(), -a.sin()) * 56.0
            }).collect();
            m.push(Mark::line(arc, 1.8, inked(COLOR_A)));
            let mid = phi / 2.0;
            m.push(Mark::text(format!("φ = {}", lat_name(self.lat)), c + Vec2::new(mid.cos(), -mid.sin()) * 64.0 + Vec2::new(4.0, -8.0), 14.0, inked(COLOR_A), Anchor::Left));
        }
        m.push(Mark::Dot { c: p, r: 6.0, style: inked(COLOR_A), filled: true });
        m.push(Mark::Dot { c, r: 3.0, style: inked(COLOR_LINE), filled: true });
        // Polaris: its height above the horizon equals the latitude.
        if self.opt() {
            if self.lat > 0.5 {
                let out = (p - c).normalize();
                let north = Vec2::new(-out.y, out.x) * if out.x >= 0.0 { 1.0 } else { -1.0 };
                let north = if north.y > 0.0 { -north } else { north };
                m.push(Mark::line(vec![p - north * 70.0, p + north * 110.0], 1.8, inked(COLOR_LINE)));
                m.push(Mark::text("Ufuk", p - north * 70.0 + Vec2::new(8.0, 0.0), 12.0, inked(COLOR_TEXT_DIM), Anchor::Left));
                let star = p + Vec2::new(0.0, -130.0);
                m.push(Mark::dashed(vec![p, star], 1.6, inked(COLOR_SUN)));
                star_mark(&mut m, star, 9.0);
                m.push(Mark::text("Kutup Yıldızı", star + Vec2::new(14.0, -8.0), 13.0, inked(COLOR_SUN), Anchor::Left));
                let a0 = north.y.atan2(north.x);
                let a1 = -FRAC_PI_2;
                let arc: Vec<Vec2> = (0..=16).map(|k| {
                    let a = a0 + (a1 - a0) * k as f32 / 16.0;
                    p + Vec2::new(a.cos(), a.sin()) * 44.0
                }).collect();
                m.push(Mark::line(arc, 1.6, inked(COLOR_SUN)));
                let mid = (a0 + a1) / 2.0;
                m.push(Mark::text(lat_name(self.lat), p + Vec2::new(mid.cos(), mid.sin()) * 56.0 + Vec2::new(0.0, -8.0), 13.0, inked(COLOR_SUN), Anchor::Center));
            } else if self.lat < -0.5 {
                m.push(Mark::text("Kutup Yıldızı güneyden görünmez", Vec2::new(rect.0.x + 18.0, rect.0.y + 14.0), 13.0, inked(COLOR_TEXT_DIM), Anchor::Left));
            }
        }
        // Numbers, right column.
        let x = rect.0.x + rect.1.x * 0.73;
        let mut y = rect.0.y + rect.1.y * 0.22;
        let mut line = |m: &mut Vec<Mark>, s: String, h: f32, color: [f32; 4], gap: f32| {
            m.push(Mark::text(s, Vec2::new(x, y), h, inked(color), Anchor::Left));
            y += gap;
        };
        line(&mut m, format!("φ = {}", lat_name(self.lat)), 22.0, COLOR_A, 44.0);
        line(&mut m, "Paralel uzunluğu".into(), 13.0, COLOR_TEXT_DIM, 20.0);
        line(&mut m, trt("{} km", &[&(thousands(parallel_km(self.lat).round() as u64))]), 17.0, COLOR_TEXT, 34.0);
        line(&mut m, "1° boylam arası".into(), 13.0, COLOR_TEXT_DIM, 20.0);
        line(&mut m, trt("{} km", &[&num(degree_of_longitude_km(self.lat), 1)]), 17.0, COLOR_TEXT, 34.0);
        line(&mut m, "1° enlem arası".into(), 13.0, COLOR_TEXT_DIM, 20.0);
        line(&mut m, "yaklaşık 111 km".into(), 17.0, COLOR_TEXT, 34.0);
        line(&mut m, "Dönüş hızı".into(), 13.0, COLOR_TEXT_DIM, 20.0);
        line(&mut m, trt("{} km/sa", &[&thousands(rotation_kmh(self.lat).round() as u64)]), 17.0, COLOR_TEXT, 34.0);
        m
    }

    fn longitude_scene(&self, rect: (Vec2, Vec2), t: f32) -> Vec<Mark> {
        let mut m = Vec::new();
        let r = (rect.1.y * 0.37).min(rect.1.x * 0.27);
        let c = rect.0 + Vec2::new(rect.1.x * 0.42, rect.1.y * 0.53);
        // Sunlight from the left; night on the right.
        for k in [-2.0f32, -1.0, 1.0, 2.0] {
            let y = c.y + k * r * 0.45;
            m.push(Mark::arrow(Vec2::new(rect.0.x + 14.0, y), Vec2::new(rect.0.x + 70.0, y), 1.6, inked(COLOR_RAY)));
        }
        m.push(Mark::text("Güneş ışınları", Vec2::new(rect.0.x + 14.0, rect.0.y + 12.0), 14.0, inked(COLOR_SUN), Anchor::Left));
        disc(&mut m, c, r, COLOR_EARTH);
        let n = 36;
        for k in 0..n {
            let (a0, a1) = (-FRAC_PI_2 + PI * k as f32 / n as f32, -FRAC_PI_2 + PI * (k + 1) as f32 / n as f32);
            m.push(Mark::Tri { a: c, b: c + Vec2::new(a0.cos(), a0.sin()) * r, c: c + Vec2::new(a1.cos(), a1.sin()) * r, style: screen(COLOR_NIGHT) });
        }
        m.push(Mark::line(circle_points(c, r, 72), 2.4, inked(COLOR_LINE)));
        m.push(Mark::dashed(vec![c - Vec2::new(0.0, r), c + Vec2::new(0.0, r)], 1.2, inked(COLOR_AXIS)));
        // Screen direction of a meridian (math angle, y up).
        let angle = |lon: f32| PI + (local_time(t, self.lon_a, lon) - 12.0) * 15f32.to_radians();
        let dir = |lon: f32| {
            let a = angle(lon);
            Vec2::new(a.cos(), -a.sin())
        };
        for k in 0..24 {
            let lon = -180.0 + 15.0 * k as f32;
            let d = dir(lon);
            let prime = k == 12;
            m.push(Mark::line(vec![c + d * 8.0, c + d * r], if prime { 2.2 } else { 1.0 }, if prime { inked(COLOR_LINE) } else { screen(COLOR_GRID) }));
            if k % 2 == 0 {
                let at = c + d * (r + 26.0);
                let anchor = if d.x > 0.35 { Anchor::Left } else if d.x < -0.35 { Anchor::Right } else { Anchor::Center };
                m.push(Mark::text(lon_name(lon), at + Vec2::new(0.0, -7.0), 12.0, inked(if prime { COLOR_LINE } else { COLOR_TEXT_DIM }), anchor));
            }
        }
        // Local time of day around the rim.
        for (h, s) in [(12.0f32, "12:00"), (18.0, "18:00"), (0.0, "24:00"), (6.0, "06:00")] {
            let a = PI + (h - 12.0) * 15f32.to_radians();
            let d = Vec2::new(a.cos(), -a.sin());
            m.push(Mark::text(s, c + d * r * 0.88 + Vec2::new(0.0, -7.0), 12.0, screen(COLOR_TEXT_DIM), Anchor::Center));
        }
        m.push(Mark::Dot { c, r: 4.0, style: inked(COLOR_LINE), filled: true });
        m.push(Mark::text(crate::earth::compass_letter("K"), c + Vec2::new(8.0, 4.0), 13.0, inked(COLOR_LINE), Anchor::Left));
        // Direction of rotation (west → east, counterclockwise).
        let rim = |a: f32| c + Vec2::new(a.cos(), -a.sin()) * (r + 64.0);
        m.push(Mark::line((0..=10).map(|k| rim(0.08 * PI + 0.1 * PI * k as f32 / 10.0)).collect(), 1.8, inked(COLOR_LINE)));
        m.push(Mark::arrow(rim(0.17 * PI), rim(0.19 * PI), 1.8, inked(COLOR_LINE)));
        // A, B and the angle between them.
        let (da, db) = (dir(self.lon_a), dir(self.lon_b));
        for (d, name, lon, color) in [(da, "A", self.lon_a, COLOR_A), (db, "B", self.lon_b, COLOR_B)] {
            m.push(Mark::line(vec![c, c + d * r], 2.6, inked(color)));
            m.push(Mark::Dot { c: c + d * r, r: 6.0, style: inked(color), filled: true });
            // Mid-radius, beside its own line (away from the rim labels).
            let side = if name == "A" { 1.0 } else { -1.0 };
            let at = c + d * r * 0.52 + d.perp() * 15.0 * side;
            m.push(Mark::text(format!("{name} {}", clock(local_time(t, self.lon_a, lon))), at + Vec2::new(0.0, -8.0), 14.0, inked(color), Anchor::Center));
        }
        let dl = self.lon_b - self.lon_a;
        if dl.abs() > 0.5 {
            let (a0, a1) = (angle(self.lon_a), angle(self.lon_b));
            let arc: Vec<Vec2> = (0..=24).map(|k| {
                let a = a0 + (a1 - a0) * k as f32 / 24.0;
                c + Vec2::new(a.cos(), -a.sin()) * r * 0.3
            }).collect();
            m.push(Mark::line(arc, 1.6, inked(COLOR_LINE)));
        }
        // Summary, right column.
        let x = rect.0.x + rect.1.x - 16.0;
        let tb = local_time(t, self.lon_a, self.lon_b);
        let items = [
            (trt("Boylam farkı {}°", &[&num(dl.abs(), 0)]), 16.0, COLOR_TEXT),
            (trt("Saat farkı {}", &[&(duration(dl.abs() * 4.0))]), 16.0, COLOR_TEXT),
            (format!("A {}", clock(t)), 16.0, COLOR_A),
            (format!("B {}", clock_day(tb)), 16.0, COLOR_B),
        ];
        let mut y = rect.0.y + 14.0;
        for (s, h, color) in items {
            m.push(Mark::text(s, Vec2::new(x, y), h, inked(color), Anchor::Right));
            y += 28.0;
        }
        m
    }

    fn zones_scene(&self, rect: (Vec2, Vec2), utc: f32) -> Vec<Mark> {
        let mut m = Vec::new();
        let x0 = rect.0.x + 20.0;
        let w = rect.1.x - 40.0;
        let top = rect.0.y + 70.0;
        let h = rect.1.y * 0.5;
        let x_of = |lon: f32| x0 + w * (lon + 180.0) / 360.0;
        m.push(Mark::text("Saat dilimleri (her biri 15°)", Vec2::new(x0, rect.0.y + 12.0), 15.0, inked(COLOR_LINE), Anchor::Left));
        for z in -12..=12 {
            let (a, b) = (((z as f32) * 15.0 - 7.5).max(-180.0), ((z as f32) * 15.0 + 7.5).min(180.0));
            let col = if z % 2 == 0 { COLOR_ZONE_A } else { COLOR_ZONE_B };
            let (p, q) = (Vec2::new(x_of(a), top), Vec2::new(x_of(b), top + h));
            m.push(Mark::Tri { a: p, b: Vec2::new(q.x, p.y), c: q, style: screen(col) });
            m.push(Mark::Tri { a: p, b: q, c: Vec2::new(p.x, q.y), style: screen(col) });
            if z > -12 {
                m.push(Mark::line(vec![Vec2::new(x_of(a), top), Vec2::new(x_of(a), top + h)], 1.0, inked(COLOR_GRID)));
            }
            let label = if z == 0 { "0".to_string() } else if z > 0 { format!("+{z}") } else { format!("-{}", -z) };
            m.push(Mark::text(label, Vec2::new(x_of(z as f32 * 15.0), top - 20.0), 11.0, inked(COLOR_TEXT_DIM), Anchor::Center));
        }
        m.push(Mark::line(vec![Vec2::new(x0, top), Vec2::new(x0 + w, top), Vec2::new(x0 + w, top + h), Vec2::new(x0, top + h), Vec2::new(x0, top)], 1.4, inked(COLOR_LINE)));
        // Prime meridian and the date line.
        m.push(Mark::line(vec![Vec2::new(x_of(0.0), top - 4.0), Vec2::new(x_of(0.0), top + h + 4.0)], 2.2, inked(COLOR_LINE)));
        m.push(Mark::text("Başlangıç meridyeni", Vec2::new(x_of(0.0) - 6.0, top + h + 8.0), 12.0, inked(COLOR_TEXT_DIM), Anchor::Right));
        for lon in [-180.0f32, 180.0] {
            m.push(Mark::dashed(vec![Vec2::new(x_of(lon), top - 4.0), Vec2::new(x_of(lon), top + h + 4.0)], 2.0, inked(COLOR_DATE)));
        }
        m.push(Mark::text("Tarih değiştirme çizgisi (180°)", Vec2::new(x0 + w, top + h + 8.0), 12.0, inked(COLOR_DATE), Anchor::Right));
        // Türkiye.
        let (ta, tb) = (x_of(TR_WEST), x_of(TR_EAST));
        let ty = top + h * 0.3;
        m.push(Mark::Tri { a: Vec2::new(ta, ty), b: Vec2::new(tb, ty), c: Vec2::new(tb, ty + 26.0), style: screen(COLOR_TR) });
        m.push(Mark::Tri { a: Vec2::new(ta, ty), b: Vec2::new(tb, ty + 26.0), c: Vec2::new(ta, ty + 26.0), style: screen(COLOR_TR) });
        m.push(Mark::line(vec![Vec2::new(ta, ty), Vec2::new(tb, ty), Vec2::new(tb, ty + 26.0), Vec2::new(ta, ty + 26.0), Vec2::new(ta, ty)], 1.6, inked(COLOR_A)));
        m.push(Mark::text("Türkiye", Vec2::new(tb + 6.0, ty + 6.0), 13.0, inked(COLOR_A), Anchor::Left));
        m.push(Mark::dashed(vec![Vec2::new(tb, ty - 18.0), Vec2::new(tb, ty)], 1.2, inked(COLOR_A)));
        m.push(Mark::text(lon_name(45.0), Vec2::new(tb, ty - 34.0), 11.0, inked(COLOR_A), Anchor::Center));
        // City clocks (zone time).
        if self.opt() {
            let shown = CITIES.iter().filter(|(name, _, _)| !matches!(*name, "Ankara" | "Van" | "Gökçeada"));
            for (k, (name, _, lon)) in shown.enumerate() {
                let z = if (TR_WEST..=TR_EAST).contains(lon) { tr_zone() } else { zone(*lon) };
                let x = x_of(*lon);
                let y = top + h * 0.58 + (k % 3) as f32 * 36.0;
                m.push(Mark::Dot { c: Vec2::new(x, y), r: 3.5, style: inked(COLOR_LINE), filled: true });
                m.push(Mark::text(format!("{name} {}", clock(utc + z as f32)), Vec2::new(x, y + 6.0), 12.0, inked(COLOR_TEXT), Anchor::Center));
            }
        }
        // The place P.
        let xp = x_of(self.lon_p);
        m.push(Mark::line(vec![Vec2::new(xp, top - 2.0), Vec2::new(xp, top + h + 2.0)], 2.4, inked(COLOR_B)));
        m.push(Mark::text("P", Vec2::new(xp, top + h * 0.12), 15.0, inked(COLOR_B), Anchor::Center));
        // Readout under the strip.
        let p_zone = zone(self.lon_p);
        let in_tr = (TR_WEST..=TR_EAST).contains(&self.lon_p);
        let used_zone = if in_tr { tr_zone() } else { p_zone };
        let local = utc + self.lon_p / 15.0;
        let ry = top + h + 44.0;
        let lines = [
            (trt("Greenwich (UTC) {}", &[&clock(utc)]), COLOR_TEXT),
            (trt("P {}: yerel saat {}", &[&lon_name(self.lon_p), &clock_day(local)]), COLOR_B),
            (trt("P'nin saat dilimi {}: {}", &[&zone_name(used_zone), &(clock_day(utc + used_zone as f32))]), COLOR_B),
        ];
        for (k, (s, color)) in lines.iter().enumerate() {
            m.push(Mark::text(s.clone(), Vec2::new(x0, ry + k as f32 * 26.0), 15.0, inked(*color), Anchor::Left));
        }
        m
    }

    // --- Ink -------------------------------------------------------------

    pub fn stamp_lines(&self, screen_size: Vec2, ink: [f32; 4], now: f64) -> Vec<InkLine> {
        let size = Vec2::new(STAMP_W.min(screen_size.x - 160.0), STAMP_H.min(screen_size.y - 240.0));
        let top_left = Vec2::new((screen_size.x - size.x) / 2.0, ((screen_size.y - 130.0 - size.y) / 2.0).max(20.0));
        marks::to_ink(&self.scene((top_left, size), self.time_at(now)), ink)
    }

    // --- Drawing ---------------------------------------------------------

    fn result_lines(&self, t: f32) -> Vec<(String, [f32; 4])> {
        match self.mode {
            Mode::Latitude => vec![
                (trt("Enlem {}: Ekvator'a açısal uzaklık", &[&lat_name(self.lat)]), COLOR_TEXT),
                (trt("Kutup Yıldızı'nın ufuktan yüksekliği = enlem{}", &[&(if self.lat > 0.5 { format!(" ({})", lat_name(self.lat)) } else { String::new() })]), COLOR_SUN),
                ("Enlem arttıkça (kutuplara doğru):".into(), COLOR_TEXT_DIM),
                ("· güneş ışınlarının geliş açısı ve sıcaklık azalır,".into(), COLOR_TEXT_DIM),
                ("· gece-gündüz süre farkı artar,".into(), COLOR_TEXT_DIM),
                ("· paraleller kısalır, dönüş hızı azalır,".into(), COLOR_TEXT_DIM),
                ("· yerçekimi artar (basıklık).".into(), COLOR_TEXT_DIM),
            ],
            Mode::Longitude => {
                let dl = self.lon_b - self.lon_a;
                let tb = local_time(t, self.lon_a, self.lon_b);
                let side = if dl > 0.5 { "doğuda: saati ileri" } else if dl < -0.5 { "batıda: saati geri" } else { "aynı meridyende" };
                vec![
                    (trt("Boylam farkı = |{} − {}| = {}°", &[&num(self.lon_b, 0), &num(self.lon_a, 0), &num(dl.abs(), 0)]), COLOR_TEXT),
                    (trt("Saat farkı = {}° × 4 dk = {}", &[&num(dl.abs(), 0), &(duration(dl.abs() * 4.0))]), COLOR_TEXT),
                    (trt("B, A'nın {}", &[&side]), COLOR_B),
                    (trt("A {} iken B {}", &[&clock(t), &clock_day(tb)]), COLOR_B),
                    ("Dünya 24 saatte 360° döner: 1° = 4 dk.".into(), COLOR_TEXT_DIM),
                    ("Türkiye 26°–45° D: 19° fark, 76 dk.".into(), COLOR_TEXT_DIM),
                    ("Güneş Türkiye'de önce doğuda doğar.".into(), COLOR_TEXT_DIM),
                ]
            }
            Mode::Zones => {
                let in_tr = (TR_WEST..=TR_EAST).contains(&self.lon_p);
                let local = t + self.lon_p / 15.0;
                let used = if in_tr { tr_zone() } else { zone(self.lon_p) };
                let diff = (t + used as f32 - local) * 60.0;
                vec![
                    (trt("P'de yerel saat {}, dilim saati {}", &[&clock(local), &(clock(t + used as f32))]), COLOR_B),
                    (trt("Fark {} ({})", &[&duration(diff.abs()), &(if diff >= 0.0 { "dilim saati ileri" } else { "dilim saati geri" })]), COLOR_TEXT),
                    ("Türkiye ortak saati UTC+3: 45° D".into(), COLOR_A),
                    ("meridyeninin yerel saati.".into(), COLOR_A),
                    ("İstanbul'da (29° D) güneş öğlesi 13:04.".into(), COLOR_TEXT_DIM),
                    ("180° çizgisini batıya geçen bir gün ileri,".into(), COLOR_TEXT_DIM),
                    ("doğuya geçen bir gün geri alır.".into(), COLOR_TEXT_DIM),
                ]
            }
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
        font_atlas.push_title("Koordinat ve yerel saat", header_pos + Vec2::new(PADDING, 10.0), gv, gi);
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
        let t = self.time_at(now);
        marks::draw(&self.scene(view, t), font_atlas, v, i, gv, gi);

        for (k, (mode, name)) in MODES.iter().enumerate() {
            button(self.mode_rect(k), name, if *mode == self.mode { COLOR_KEY_ACTIVE } else { COLOR_KEY_IDLE }, font_atlas, v, i, gv, gi);
        }
        for (k, (name, _, _)) in CITIES.iter().enumerate() {
            button(self.city_rect(k), name, COLOR_KEY_IDLE, font_atlas, v, i, gv, gi);
        }
        for k in 0..3 {
            let (pos, size) = self.slot_rect(2 + k);
            push_rect(pos, size, COLOR_FIELD, v, i);
            if k >= self.slider_count() {
                continue;
            }
            let (text, frac) = self.slider_text(k, t);
            font_atlas.push_text(&text, pos + Vec2::new(12.0, 14.0), 16.0, COLOR_TEXT, gv, gi);
            let (x0, x1, y) = self.slider_track(k);
            let x = x0 + (x1 - x0) * frac.clamp(0.0, 1.0);
            push_line(Vec2::new(x0, y), Vec2::new(x1, y), 4.0, COLOR_KEY_IDLE, v, i);
            push_line(Vec2::new(x0, y), Vec2::new(x, y), 4.0, COLOR_SLIDER, v, i);
            push_circle(Vec2::new(x, y), 11.0, COLOR_TEXT, 20, v, i);
        }
        let (rpos, rsize) = self.slot_rect(5);
        push_rect(rpos, rsize, COLOR_FIELD, v, i);
        for (k, (line, color)) in self.result_lines(t).iter().enumerate() {
            let mut h = 15.0;
            while font_atlas.measure(line, h) > rsize.x - 24.0 && h > 11.0 {
                h -= 0.5;
            }
            push_rich_in(font_atlas, line, rpos + Vec2::new(12.0, 10.0 + k as f32 * 25.0), h, rsize.x - 24.0, *color, gv, gi);
        }
        button(self.option_rect(), self.option_label(), if self.opt() { COLOR_KEY_ACTIVE } else { COLOR_KEY_IDLE }, font_atlas, v, i, gv, gi);
        let running = self.running_since.is_some();
        if self.mode == Mode::Latitude {
            let (pos, _) = self.play_rect();
            font_atlas.push_text("Şehre dokunun", pos + Vec2::new(12.0, 14.0), 14.0, COLOR_TEXT_OFF, gv, gi);
        } else {
            button(self.play_rect(), if running { "Durdur" } else { "Saati işlet" }, if running { COLOR_KEY_ACTIVE } else { COLOR_KEY_IDLE }, font_atlas, v, i, gv, gi);
        }
        button(self.stamp_rect(), "Tahtaya bas", COLOR_KEY_STAMP, font_atlas, v, i, gv, gi);
    }
}

/// A smooth screen-only filled disc.
fn disc(m: &mut Vec<Mark>, c: Vec2, r: f32, color: [f32; 4]) {
    let n = 72;
    for k in 0..n {
        let (a0, a1) = (TAU * k as f32 / n as f32, TAU * (k + 1) as f32 / n as f32);
        m.push(Mark::Tri { a: c, b: c + Vec2::new(a0.cos(), a0.sin()) * r, c: c + Vec2::new(a1.cos(), a1.sin()) * r, style: screen(color) });
    }
}

/// A five-pointed star outline (ink) at `c`.
fn star_mark(m: &mut Vec<Mark>, c: Vec2, r: f32) {
    let pts: Vec<Vec2> = (0..=10).map(|k| {
        let a = -FRAC_PI_2 + TAU * k as f32 / 10.0;
        let rr = if k % 2 == 0 { r } else { r * 0.45 };
        c + Vec2::new(a.cos(), a.sin()) * rr
    }).collect();
    m.push(Mark::line(pts, 1.6, inked(COLOR_SUN)));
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
    font_atlas.push_centered(label, pos, size, h, COLOR_TEXT, glyph_vertices, glyph_indices);
}

fn rect_contains((top_left, size): (Vec2, Vec2), point: Vec2) -> bool {
    point.x >= top_left.x && point.x <= top_left.x + size.x && point.y >= top_left.y && point.y <= top_left.y + size.y
}

#[cfg(test)]
mod tests {
    use super::*;

    const SCREEN: Vec2 = Vec2::new(1920.0, 1080.0);

    #[test]
    fn latitude_numbers() {
        assert!((parallel_km(0.0) - EQUATOR_KM).abs() < 1e-3);
        assert!((parallel_km(60.0) - EQUATOR_KM / 2.0).abs() < 1.0);
        assert!((degree_of_longitude_km(60.0) - 55.66).abs() < 0.01);
        assert!(rotation_kmh(90.0).abs() < 1e-3);
        assert_eq!(lat_name(41.0), "41° K");
        assert_eq!(lat_name(-23.0), "23° G");
        assert_eq!(lon_name(-74.0), "74° B");
        assert_eq!(lon_name(180.0), "180°");
    }

    #[test]
    fn local_time_and_zones() {
        // Türkiye's ends: 19° → 76 minutes; the east is ahead.
        let t = local_time(12.0, 26.0, 45.0);
        assert!((t - (12.0 + 76.0 / 60.0)).abs() < 1e-4);
        assert_eq!(clock_day(t), "13:16");
        // Tokyo 10:00 → New York (74° B) the evening before.
        let ny = local_time(10.0, 140.0, -74.0);
        assert_eq!(clock_day(ny), "19:44 (önceki gün)");
        assert_eq!(clock_day(23.5 + 1.0), "00:30 (ertesi gün)");
        assert_eq!(zone(29.0), 2);
        assert_eq!(zone(45.0), 3);
        assert_eq!(zone(-74.0), -5);
        assert_eq!(zone(180.0), 12);
        assert_eq!(zone_name(-5), "UTC−5");
        // Istanbul's solar noon on UTC+3.
        let noon_utc = 12.0 - 29.0 / 15.0;
        assert_eq!(clock(noon_utc + 3.0), "13:04");
        assert_eq!(duration(64.0), "1 sa 4 dk");
        assert_eq!(duration(76.0), "1 sa 16 dk");
    }

    #[test]
    fn panel_presses_and_stamps() {
        let mut co = Coords::new(SCREEN);
        assert!(co.position.x >= 0.0 && co.position.x + co.panel_width() <= SCREEN.x);
        assert!(co.position.y + co.panel_height() <= SCREEN.y - 75.0);
        assert!(Coords::slot_heights()[5] > 160.0);
        let c = |r: (Vec2, Vec2)| r.0 + r.1 / 2.0;
        // City buttons fill in the latitude, then B's longitude.
        co.press_at(c(co.city_rect(6)), 0.0);
        assert_eq!(co.lat, 36.0);
        co.press_at(c(co.mode_rect(1)), 0.0);
        co.press_at(c(co.city_rect(5)), 0.0);
        assert_eq!(co.lon_b, -74.0);
        co.press_at(c(co.option_rect()), 0.0);
        co.press_at(c(co.city_rect(1)), 0.0);
        assert_eq!(co.lon_a, 29.0);
        // The clock runs and pauses.
        co.press_at(c(co.play_rect()), 1.0);
        co.press_at(c(co.play_rect()), 3.0);
        assert!((co.time_a - (12.0 + 2.0 * HOURS_PER_S)).abs() < 1e-3);
        // Sliders.
        let (x0, x1, y) = co.slider_track(0);
        co.press_at(Vec2::new(x1, y), 0.0);
        assert_eq!(co.lon_a, 180.0);
        co.press_at(Vec2::new(x0, y), 0.0);
        assert_eq!(co.lon_a, -180.0);
        for k in 0..MODES.len() {
            co.press_at(c(co.mode_rect(k)), 0.0);
            assert_eq!(co.mode, MODES[k].0);
            for opt in [false, true] {
                co.option[k] = opt;
                for (lat, la, lb, t) in [(41.0, 26.0, 45.0, 12.0), (-90.0, 140.0, -74.0, 23.75), (90.0, -180.0, 180.0, 0.0), (0.0, 0.0, 0.0, 6.0), (-35.0, 33.0, -43.0, 18.5)] {
                    co.lat = lat;
                    co.lon_a = la;
                    co.lon_b = lb;
                    co.lon_p = lb;
                    co.time_a = t;
                    co.utc = t;
                    let marks = co.scene((Vec2::new(510.0, 200.0), Vec2::new(STAMP_W, STAMP_H)), t);
                    assert_eq!(marks::missing_glyphs(&marks), vec![], "{:?}", co.mode);
                    let lines = co.stamp_lines(SCREEN, [1.0; 4], 0.0);
                    assert!(lines.len() > 5);
                    for l in &lines {
                        for p in &l.points {
                            assert!(p.x.is_finite() && p.x >= 0.0 && p.x <= SCREEN.x && p.y >= 0.0 && p.y <= SCREEN.y - 70.0, "{:?}: {p:?}", co.mode);
                        }
                    }
                    assert_eq!(co.result_lines(t).len(), 7);
                }
            }
        }
    }
}
