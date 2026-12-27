//! Draggable "Dünya'nın hareketleri" panel (geography), four modes:
//! the yearly orbit (the four key dates, seasons, axial tilt, perihelion
//! and aphelion), the lit half of the Earth on a date (circle of
//! illumination, tropics and polar circles, where the rays are vertical,
//! the noon sun angle at a chosen latitude), day length and noon sun
//! angle through the year, and a stick's shadow through the day (side
//! view plus a top view with the path of the shadow tip). "Tahtaya bas"
//! stamps the figure (see `marks.rs`).
//!
//! The declination follows a quarter sine between the key dates so that
//! 21 Mart / 23 Eylül give exactly 0° and 21 Haziran / 21 Aralık exactly
//! ±23°27', the values the curriculum uses; no refraction.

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
const LABEL_W: f32 = 130.0;
const STAMP_W: f32 = 900.0;
const STAMP_H: f32 = 560.0;

/// Axial tilt, 23°27'.
pub const TILT: f32 = 23.45;
/// Polar circles, 66°33'.
pub const POLAR: f32 = 90.0 - TILT;
/// Day of year (non-leap) of 21 Mart, 21 Haziran, 23 Eylül, 21 Aralık.
pub const KEY_DAYS: [f32; 4] = [80.0, 172.0, 266.0, 355.0];
const PERIHELION: f32 = 3.0;
const APHELION: f32 = 185.0;
/// Days per second (year modes) and hours per second (shadow) when playing.
const DAYS_PER_S: f32 = 20.0;
const HOURS_PER_S: f32 = 1.0;

const MONTH_DAYS: [u32; 12] = [31, 28, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31];
pub(crate) const MONTHS: [&str; 12] = ["Ocak", "Şubat", "Mart", "Nisan", "Mayıs", "Haziran", "Temmuz", "Ağustos", "Eylül", "Ekim", "Kasım", "Aralık"];
const MONTHS_SHORT: [&str; 12] = ["Oca", "Şub", "Mar", "Nis", "May", "Haz", "Tem", "Ağu", "Eyl", "Eki", "Kas", "Ara"];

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
const COLOR_RAY: [f32; 4] = [1.0, 0.82, 0.25, 0.85];
const COLOR_EARTH: [f32; 4] = [0.20, 0.45, 0.80, 0.85];
const COLOR_NIGHT: [f32; 4] = [0.02, 0.03, 0.08, 0.72];
const COLOR_PICK: [f32; 4] = [0.98, 0.62, 0.25, 1.0];
const COLOR_SOUTH: [f32; 4] = [0.45, 0.85, 0.55, 1.0];
const COLOR_GRID: [f32; 4] = [0.85, 0.87, 0.92, 0.12];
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

/// Which quarter of the year `day` is in (from 21 Mart), and how far
/// through it (0..1).
fn quarter(day: f32) -> (usize, f32) {
    let d = if day < KEY_DAYS[0] { day + 365.0 } else { day };
    for q in 0..4 {
        let start = KEY_DAYS[q];
        let end = if q == 3 { KEY_DAYS[0] + 365.0 } else { KEY_DAYS[q + 1] };
        if d < end || q == 3 {
            return (q, ((d - start) / (end - start)).clamp(0.0, 1.0));
        }
    }
    unreachable!()
}

/// Latitude where the noon sun is overhead (°, + north).
pub fn declination(day: f32) -> f32 {
    let (q, s) = quarter(day);
    let w = (s * FRAC_PI_2).sin();
    TILT * match q {
        0 => w,
        1 => (s * FRAC_PI_2).cos(),
        2 => -w,
        _ => -(s * FRAC_PI_2).cos(),
    }
}

/// Earth's place on the drawn orbit (radians; 21 Mart at the back = π/2,
/// 21 Haziran left = π, counterclockwise seen from the north).
fn orbit_angle(day: f32) -> f32 {
    let (q, s) = quarter(day);
    FRAC_PI_2 * (1.0 + q as f32 + s)
}

/// Hours between sunrise and sunset at latitude `lat` (°) on a day with
/// declination `dec` (°).
pub fn day_length(lat: f32, dec: f32) -> f32 {
    if lat.abs() >= 89.99 {
        return if lat * dec > 0.0 { 24.0 } else if dec == 0.0 { 12.0 } else { 0.0 };
    }
    let x = -lat.to_radians().tan() * dec.to_radians().tan();
    if x <= -1.0 {
        24.0
    } else if x >= 1.0 {
        0.0
    } else {
        2.0 * x.acos().to_degrees() / 15.0
    }
}

/// Noon sun altitude (°); ≤ 0 means it stays below the horizon.
pub fn noon_altitude(lat: f32, dec: f32) -> f32 {
    90.0 - (lat - dec).abs()
}

/// Sun direction in local (east, north, up) at solar time `hour`.
pub fn sun_enu(lat: f32, dec: f32, hour: f32) -> (f32, f32, f32) {
    let (p, d, h) = (lat.to_radians(), dec.to_radians(), ((hour - 12.0) * 15.0).to_radians());
    let east = -d.cos() * h.sin();
    let north = d.sin() * p.cos() - d.cos() * p.sin() * h.cos();
    let up = p.sin() * d.sin() + p.cos() * d.cos() * h.cos();
    (east, north, up)
}

/// Shadow tip of a 1 m vertical stick (east, north, in m), if the sun is up.
pub fn shadow(lat: f32, dec: f32, hour: f32) -> Option<Vec2> {
    let (e, n, u) = sun_enu(lat, dec, hour);
    (u > 1e-3).then(|| Vec2::new(-e, -n) / u)
}

/// "21 Haziran" for a day of year 1..=365.
pub fn date_name(day: f32) -> String {
    let mut d = (day.round() as i32 - 1).rem_euclid(365) as u32;
    for (m, len) in MONTH_DAYS.iter().enumerate() {
        if d < *len {
            return format!("{} {}", d + 1, MONTHS[m]);
        }
        d -= len;
    }
    unreachable!()
}

/// 23°27' style angle.
pub fn dms(deg: f32) -> String {
    let total = (deg.abs() * 60.0).round() as i32;
    let (d, m) = (total / 60, total % 60);
    let sign = if deg < 0.0 && total > 0 { "-" } else { "" };
    if m == 0 {
        format!("{sign}{d}°")
    } else {
        format!("{sign}{d}°{m}'")
    }
}

/// Letter of a compass direction (Turkish `K`, `D`, `G`, `B`) in the language
/// in use. Not in the catalog: the same letters are symbols of other things.
pub fn compass_letter(d: &'static str) -> &'static str {
    let letters = match bacak_dil::etkin() {
        "tr" => return d,
        "de" | "nl" => ["N", "O", if bacak_dil::etkin() == "nl" { "Z" } else { "S" }, "W"],
        "es" | "it" | "ca" | "oc" | "fr" => ["N", "E", "S", "O"],
        "pt" => ["N", "E", "S", "O"],
        "gl" => ["N", "L", "S", "O"],
        "ro" => ["N", "E", "S", "V"],
        "eu" => ["I", "E", "H", "M"],
        "sv" => ["N", "Ö", "S", "V"],
        "cs" => ["S", "V", "J", "Z"],
        "hu" => ["É", "K", "D", "Ny"],
        "ru" => ["С", "В", "Ю", "З"],
        "uk" => ["Пн", "Сх", "Пд", "Зх"],
        "ar" => ["ش", "ق", "ج", "غ"],
        "vi" => ["B", "Đ", "N", "T"],
        "ko" => ["북", "동", "남", "서"],
        "zh_CN" => ["北", "东", "南", "西"],
        "zh_TW" => ["北", "東", "南", "西"],
        "hi" => ["उ", "पू", "द", "प"],
        "kn" => ["ಉ", "ಪೂ", "ದ", "ಪ"],
        "ml" => ["വ", "കി", "തെ", "പ"],
        _ => ["N", "E", "S", "W"],
    };
    letters["KDGB".find(d).unwrap_or(0)]
}

/// The same after degrees: a Cyrillic "С" there would read as Celsius.
pub fn degree_letter(d: &'static str) -> &'static str {
    let k = "KDGB".find(d).unwrap_or(0);
    match bacak_dil::etkin() {
        "ru" => ["с. ш.", "в. д.", "ю. ш.", "з. д."][k],
        "uk" => ["пн. ш.", "сх. д.", "пд. ш.", "зх. д."][k],
        _ => compass_letter(d),
    }
}

/// "40° K", "23°27' G", "0°".
pub fn lat_name(lat: f32) -> String {
    if lat.abs() < 0.01 {
        "0°".into()
    } else {
        format!("{} {}", dms(lat.abs()), degree_letter(if lat > 0.0 { "K" } else { "G" }))
    }
}

/// "15 sa 30 dk".
fn hours_text(h: f32) -> String {
    let total = (h * 60.0).round() as i32;
    trt("{} sa {} dk", &[&(total / 60), &(total % 60)])
}

/// "15:30" (ink font has ':' too).
fn clock(h: f32) -> String {
    let total = (h.rem_euclid(24.0) * 60.0).round() as i32 % (24 * 60);
    format!("{:02}:{:02}", total / 60, total % 60)
}

fn season(day: f32, north: bool) -> usize {
    let (q, _) = quarter(day);
    let q = if north { q } else { (q + 2) % 4 };
    (q + 1) % 4
}

/// Season `k` counted from winter, inside a sentence.
pub fn season_name(k: usize) -> String {
    [bacak_dil::tr("kış"), bacak_dil::tr("ilkbahar"), bacak_dil::tr("yaz"), bacak_dil::tr("sonbahar")][k].to_string()
}

/// Eight-way compass name of a horizontal direction (east, north).
fn compass(v: Vec2) -> &'static str {
    let a = v.y.atan2(v.x).to_degrees().rem_euclid(360.0);
    const NAMES: [&str; 8] = ["doğu", "kuzeydoğu", "kuzey", "kuzeybatı", "batı", "güneybatı", "güney", "güneydoğu"];
    NAMES[((a + 22.5) / 45.0) as usize % 8]
}

/// A Turkish city near a latitude, for the result card.
fn city(lat: f32) -> Option<&'static str> {
    Some(match lat.round() as i32 {
        36 => "Antalya",
        37 => "Adana",
        38 => "İzmir",
        39 => "Kayseri",
        40 => "Ankara",
        41 => "İstanbul",
        42 => "Sinop",
        _ => return None,
    })
}

// --- Panel -----------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Mode {
    Orbit,
    Light,
    Daylight,
    Shadow,
}

const MODES: [(Mode, &str); 4] = [
    (Mode::Orbit, "Yıllık hareket"),
    (Mode::Light, "Aydınlanma"),
    (Mode::Daylight, "Gün uzunluğu"),
    (Mode::Shadow, "Gölge ve saat"),
];

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum EarthPress {
    Move,
    Close,
    Slider(usize),
    Stamp,
    Other,
}

pub struct Earth {
    pub position: Vec2,
    mode: Mode,
    /// Day of year (1..=365, fractional while playing), latitude (°),
    /// local solar time (h).
    day: f32,
    lat: f32,
    hour: f32,
    /// Mode-specific switch: perihelion/aphelion / parallel names /
    /// southern-hemisphere curve / shadow path.
    option: [bool; 4],
    /// Playing since (input clock); advances the day, or the hour in the
    /// shadow mode.
    running_since: Option<f64>,
}

impl Earth {
    pub fn new(screen_size: Vec2) -> Self {
        let mut e = Self {
            position: Vec2::ZERO,
            mode: Mode::Orbit,
            day: KEY_DAYS[1],
            lat: 40.0,
            hour: 15.0,
            option: [false, true, true, true],
            running_since: None,
        };
        let size = Vec2::new(e.panel_width(), e.panel_height());
        e.position = Vec2::new((screen_size.x - size.x) / 2.0, ((screen_size.y - 120.0 - size.y) / 2.0).max(12.0));
        e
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

    /// (day, hour) at `now`, with playback applied.
    fn state(&self, now: f64) -> (f32, f32) {
        let dt = self.running_since.map_or(0.0, |s| (now - s).max(0.0) as f32);
        if self.mode == Mode::Shadow {
            (self.day, (self.hour + dt * HOURS_PER_S).rem_euclid(24.0))
        } else {
            ((self.day - 1.0 + dt * DAYS_PER_S).rem_euclid(365.0) + 1.0, self.hour)
        }
    }

    fn pause(&mut self, now: f64) {
        if self.running_since.is_some() {
            (self.day, self.hour) = self.state(now);
            self.running_since = None;
        }
    }

    /// Which sliders the mode uses (date, latitude, hour).
    fn slider_used(&self, k: usize) -> bool {
        k < 2 || self.mode == Mode::Shadow
    }

    fn option_label(&self) -> &'static str {
        match self.mode {
            Mode::Orbit => "Günberi / Günöte",
            Mode::Light => "Paralel adları",
            Mode::Daylight => "Güney yarım küre",
            Mode::Shadow => "Gün boyu gölge",
        }
    }

    // --- Layout ----------------------------------------------------------

    fn slot_heights() -> [f32; 7] {
        let tabs = 2.0 * BTN_H + GAP;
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

    pub fn press_at(&mut self, p: Vec2, now: f64) -> EarthPress {
        if rect_contains(self.close_rect(), p) {
            return EarthPress::Close;
        }
        if rect_contains(self.header_rect(), p) {
            return EarthPress::Move;
        }
        if rect_contains(self.stamp_rect(), p) {
            return EarthPress::Stamp;
        }
        if let Some(k) = (0..MODES.len()).find(|&k| rect_contains(self.mode_rect(k), p)) {
            if MODES[k].0 != self.mode {
                self.pause(now);
                self.mode = MODES[k].0;
            }
            return EarthPress::Other;
        }
        for k in 0..3 {
            if rect_contains(self.slot_rect(1 + k), p) && self.slider_used(k) {
                self.pause(now);
                self.set_slider(k, p.x);
                return EarthPress::Slider(k);
            }
        }
        if rect_contains(self.option_rect(), p) {
            let i = self.mi();
            self.option[i] = !self.option[i];
        } else if rect_contains(self.play_rect(), p) {
            if self.running_since.is_some() {
                self.pause(now);
            } else {
                self.running_since = Some(now);
            }
        } else if self.mode == Mode::Orbit {
            // Tapping one of the four Earths jumps to its date.
            let view = self.view_rect();
            if let Some(&d) = KEY_DAYS.iter().find(|&&d| orbit_point(view, d).distance(p) < 48.0) {
                self.pause(now);
                self.day = d;
            }
        }
        EarthPress::Other
    }

    pub fn set_slider(&mut self, k: usize, x: f32) {
        let (x0, x1, _) = self.slider_track(k);
        let u = ((x - x0) / (x1 - x0)).clamp(0.0, 1.0);
        match k {
            0 => {
                let d = (1.0 + u * 364.0).round();
                // The key dates catch the finger (a pixel is ~1,6 days).
                self.day = KEY_DAYS.iter().copied().find(|k| (k - d).abs() <= 3.0).unwrap_or(d);
            }
            1 => {
                let l = (-90.0 + u * 180.0).round();
                self.lat = [TILT, -TILT, POLAR, -POLAR].into_iter().find(|s| (s - l).abs() < 0.5).unwrap_or(l);
            }
            _ => self.hour = (u * 96.0).round() / 4.0,
        }
    }

    // --- Scenes ----------------------------------------------------------

    fn scene(&self, rect: (Vec2, Vec2), day: f32, hour: f32, ink: bool) -> Vec<Mark> {
        match self.mode {
            Mode::Orbit => self.orbit_scene(rect, day),
            Mode::Light => self.light_scene(rect, day, ink),
            Mode::Daylight => self.daylight_scene(rect, day),
            Mode::Shadow => self.shadow_scene(rect, day, hour),
        }
    }

    fn orbit_scene(&self, rect: (Vec2, Vec2), day: f32) -> Vec<Mark> {
        let mut m = Vec::new();
        let (c, rx, ry) = orbit_frame(rect);
        let ellipse: Vec<Vec2> = (0..=96).map(|i| {
            let a = TAU * i as f32 / 96.0;
            c + Vec2::new(rx * a.cos(), -ry * a.sin())
        }).collect();
        m.push(Mark::line(ellipse, 1.4, inked(COLOR_AXIS)));
        // Direction of the yearly motion, on the front of the orbit.
        let at = |a: f32| c + Vec2::new(rx * a.cos(), -ry * a.sin());
        m.push(Mark::arrow(at(1.55 * PI), at(1.62 * PI), 2.0, inked(COLOR_LINE)));
        sun(&mut m, c, 36.0);
        let axis = Vec2::new(TILT.to_radians().sin(), -TILT.to_radians().cos());
        let labels: [(&str, &str, Vec2, Anchor); 4] = [
            ("21 Mart", "Ekinoks", Vec2::new(0.0, -78.0), Anchor::Center),
            ("21 Haziran", "Gündönümü", Vec2::new(-46.0, -14.0), Anchor::Right),
            ("23 Eylül", "Ekinoks", Vec2::new(0.0, 50.0), Anchor::Center),
            ("21 Aralık", "Gündönümü", Vec2::new(46.0, -14.0), Anchor::Left),
        ];
        let current = KEY_DAYS.iter().any(|&d| (d - day).abs() < 0.5);
        for (k, &d) in KEY_DAYS.iter().enumerate() {
            let p = orbit_point(rect, d);
            let on = (d - day).abs() < 0.5;
            earth_icon(&mut m, p, if on { 30.0 } else { 26.0 }, (c - p).normalize(), axis, on);
            let (date, name, off, anchor) = labels[k];
            let color = if on { COLOR_PICK } else { COLOR_LINE };
            m.push(Mark::text(date, p + off, 15.0, inked(color), anchor));
            m.push(Mark::text(name, p + off + Vec2::new(0.0, 20.0), 13.0, inked(COLOR_TEXT_DIM), anchor));
        }
        if !current {
            let p = orbit_point(rect, day);
            earth_icon(&mut m, p, 30.0, (c - p).normalize(), axis, true);
            let below = p.y > c.y;
            m.push(Mark::text(date_name(day), p + Vec2::new(0.0, if below { 40.0 } else { -58.0 }), 15.0, inked(COLOR_PICK), Anchor::Center));
        }
        if self.opt() {
            for (d, name, km) in [(PERIHELION, "Günberi (3 Ocak)", "147 milyon km"), (APHELION, "Günöte (4 Temmuz)", "152 milyon km")] {
                let p = orbit_point(rect, d);
                let dir = (p - c).normalize();
                m.push(Mark::Dot { c: p, r: 4.0, style: inked(COLOR_SOUTH), filled: true });
                m.push(Mark::dashed(vec![c + dir * 44.0, p - dir * 34.0], 1.2, inked(COLOR_SOUTH)));
                let lab = c + (p - c) * 0.55 + Vec2::new(0.0, 6.0);
                m.push(Mark::text(name, lab, 13.0, inked(COLOR_SOUTH), Anchor::Center));
                m.push(Mark::text(km, lab + Vec2::new(0.0, 18.0), 12.0, inked(COLOR_SOUTH), Anchor::Center));
            }
        }
        m.push(Mark::text("Eksen eğikliği 23°27'", rect.0 + Vec2::new(rect.1.x - 16.0, 14.0), 14.0, inked(COLOR_TEXT_DIM), Anchor::Right));
        m
    }

    fn light_scene(&self, rect: (Vec2, Vec2), day: f32, ink: bool) -> Vec<Mark> {
        let dec = declination(day);
        let mut m = Vec::new();
        let r = (rect.1.y * 0.34).min(rect.1.x * 0.25);
        let c = rect.0 + Vec2::new(rect.1.x * 0.46, rect.1.y * 0.52);
        let (sd, cd) = dec.to_radians().sin_cos();
        // North along the axis; `w` across it (east–west chords).
        let u = Vec2::new(-sd, -cd);
        let w = Vec2::new(cd, -sd);
        // Body, night half, outline.
        m.extend(fan(c, r, 0.0, TAU, COLOR_EARTH));
        m.extend(fan(c, r, -FRAC_PI_2, FRAC_PI_2, COLOR_NIGHT));
        m.push(Mark::line(circle_points(c, r, 72), 2.4, inked(COLOR_LINE)));
        // Rays from the left, one of them at the center (vertical there).
        let x_start = rect.0.x + 18.0;
        for k in -3..=3 {
            let dy = k as f32 * r * 0.27;
            let hit = Vec2::new(c.x - (r * r - dy * dy).sqrt(), c.y + dy);
            let strong = k == 0;
            m.push(Mark::arrow(Vec2::new(x_start, hit.y), hit, if strong { 2.6 } else { 1.4 }, inked(if strong { COLOR_SUN } else { COLOR_RAY })));
        }
        m.push(Mark::text("Güneş ışınları", Vec2::new(x_start, c.y - r - 30.0), 15.0, inked(COLOR_SUN), Anchor::Left));
        // Circle of illumination.
        m.push(Mark::dashed(vec![c - Vec2::new(0.0, r + 16.0), c + Vec2::new(0.0, r + 16.0)], 1.8, inked(COLOR_LINE)));
        // Left of the terminator's end that the axis leans away from.
        let y = if dec >= 0.0 { r + 4.0 } else { -r - 20.0 };
        m.push(Mark::text("Aydınlanma çemberi", c + Vec2::new(-8.0, y), 13.0, inked(COLOR_TEXT_DIM), Anchor::Right));
        m.push(Mark::text("Gündüz", c + Vec2::new(-r * 0.55, -r * 0.08), 15.0, screen(COLOR_TEXT), Anchor::Center));
        m.push(Mark::text("Gece", c + Vec2::new(r * 0.55, -r * 0.08), 15.0, screen(COLOR_TEXT_DIM), Anchor::Center));
        // Axis.
        m.push(Mark::line(vec![c - u * r * 1.22, c + u * r * 1.22], 2.0, inked(COLOR_LINE)));
        m.push(Mark::text(compass_letter("K"), c + u * (r * 1.22 + 6.0) + Vec2::new(0.0, -18.0), 15.0, inked(COLOR_LINE), Anchor::Center));
        m.push(Mark::text(compass_letter("G"), c - u * (r * 1.22 + 6.0) + Vec2::new(0.0, 2.0), 15.0, inked(COLOR_LINE), Anchor::Center));
        // Parallels.
        let chord = |lat: f32| {
            let (s, co) = lat.to_radians().sin_cos();
            (c + u * r * s - w * r * co, c + u * r * s + w * r * co)
        };
        let named = [
            (POLAR, "Kuzey Kutup Dairesi"),
            (TILT, "Yengeç Dönencesi"),
            (0.0, "Ekvator"),
            (-TILT, "Oğlak Dönencesi"),
            (-POLAR, "Güney Kutup Dairesi"),
        ];
        for (lat, name) in named {
            let (a, b) = chord(lat);
            if lat == 0.0 {
                m.push(Mark::line(vec![a, b], 1.6, inked(COLOR_LINE)));
            } else {
                m.push(Mark::dashed(vec![a, b], 1.2, inked(COLOR_AXIS)));
            }
            if self.opt() {
                let label = if lat == 0.0 { format!("{name} 0°") } else { format!("{name} {}", dms(lat.abs())) };
                m.push(Mark::text(label, Vec2::new(clear_x(c, r, b, b.y - 8.0), b.y - 8.0), 13.0, inked(COLOR_TEXT_DIM), Anchor::Left));
            }
        }
        // Where the rays are vertical.
        let sub = c - Vec2::new(r, 0.0);
        m.push(Mark::Dot { c: sub, r: 5.0, style: inked(COLOR_SUN), filled: !ink });
        m.push(Mark::text(trt("Işınlar dik: {}", &[&lat_name(dec)]), Vec2::new(x_start + 4.0, sub.y + if self.lat >= dec { 8.0 } else { -24.0 }), 14.0, inked(COLOR_SUN), Anchor::Left));
        // The chosen latitude: its parallel, day part bright.
        let (a, b) = chord(self.lat);
        let (sl, cl) = self.lat.to_radians().sin_cos();
        if cl > 1e-3 {
            let s_term = r * sl * dec.to_radians().tan();
            let t = ((s_term + r * cl) / (2.0 * r * cl)).clamp(0.0, 1.0);
            let split = a + (b - a) * t;
            if t > 0.0 {
                m.push(Mark::line(vec![a, split], 3.2, inked(COLOR_PICK)));
            }
            if t < 1.0 {
                m.push(Mark::dashed(vec![split, b], 2.4, inked(COLOR_PICK)));
            }
        }
        // Noon point on the sun side and its sun angle.
        let p = a;
        let h = noon_altitude(self.lat, dec);
        m.push(Mark::Dot { c: p, r: 5.0, style: inked(COLOR_PICK), filled: !ink });
        if h > 0.5 && cl > 1e-3 {
            let normal = (p - c).normalize();
            let tangent = Vec2::new(-normal.y, normal.x);
            m.push(Mark::line(vec![p - tangent * 54.0, p + tangent * 54.0], 1.6, inked(COLOR_PICK)));
            // The ray into p.
            m.push(Mark::arrow(p - Vec2::new(110.0, 0.0), p, 2.0, inked(COLOR_PICK)));
            // Arc from the ray's back direction (−x) to the nearer tangent half.
            let back = Vec2::new(-1.0, 0.0);
            let t_dir = if tangent.dot(back) > 0.0 { tangent } else { -tangent };
            let a0 = back.y.atan2(back.x);
            let mut a1 = t_dir.y.atan2(t_dir.x);
            while a1 - a0 > PI {
                a1 -= TAU;
            }
            while a0 - a1 > PI {
                a1 += TAU;
            }
            let arc: Vec<Vec2> = (0..=16).map(|i| {
                let a = a0 + (a1 - a0) * i as f32 / 16.0;
                p + Vec2::new(a.cos(), a.sin()) * 34.0
            }).collect();
            m.push(Mark::line(arc, 1.6, inked(COLOR_PICK)));
            let mid = (a0 + a1) / 2.0;
            m.push(Mark::text(format!("{}", dms(h)), p + Vec2::new(mid.cos(), mid.sin()) * 46.0 + Vec2::new(-4.0, -8.0), 14.0, inked(COLOR_PICK), Anchor::Right));
        }
        // Inside the disc above the chord's sun-side end (the right side
        // holds the parallel names).
        let at = a + w * 26.0 + Vec2::new(0.0, -22.0);
        let at = if (at - c).length() > r - 8.0 { a + w * 26.0 + Vec2::new(0.0, 6.0) } else { at };
        m.push(Mark::text(lat_name(self.lat), at, 14.0, inked(COLOR_PICK), Anchor::Left));
        m.push(Mark::text(date_name(day), rect.0 + Vec2::new(rect.1.x - 16.0, 14.0), 16.0, inked(COLOR_LINE), Anchor::Right));
        m
    }

    fn daylight_scene(&self, rect: (Vec2, Vec2), day: f32) -> Vec<Mark> {
        let mut m = Vec::new();
        let left = rect.0.x + 70.0;
        let right = rect.0.x + rect.1.x - 30.0;
        let top_area = (rect.0.y + 52.0, rect.0.y + rect.1.y * 0.47);
        let bottom_area = (rect.0.y + rect.1.y * 0.58, rect.0.y + rect.1.y - 46.0);
        let x_of = |d: f32| left + (right - left) * (d - 1.0) / 364.0;
        let curves: Vec<(f32, [f32; 4])> = if self.opt() && self.lat.abs() > 0.01 {
            vec![(self.lat, COLOR_SLIDER), (-self.lat, COLOR_SOUTH)]
        } else {
            vec![(self.lat, COLOR_SLIDER)]
        };
        let graph = |m: &mut Vec<Mark>, (y0, y1): (f32, f32), max: f32, ticks: &[f32], title: &str, f: &dyn Fn(f32, f32) -> f32, unit: &str| {
            let y_of = |v: f32| y1 - (y1 - y0) * v / max;
            for &t in ticks {
                m.push(Mark::line(vec![Vec2::new(left, y_of(t)), Vec2::new(right, y_of(t))], 1.0, screen(COLOR_GRID)));
                m.push(Mark::text(num(t, 0), Vec2::new(left - 8.0, y_of(t) - 7.0), 13.0, inked(COLOR_TEXT_DIM), Anchor::Right));
            }
            m.push(Mark::line(vec![Vec2::new(left, y0 - 8.0), Vec2::new(left, y1), Vec2::new(right, y1)], 1.6, inked(COLOR_LINE)));
            m.push(Mark::text(title, Vec2::new(left + 6.0, y0 - 34.0), 15.0, inked(COLOR_LINE), Anchor::Left));
            // Month boundaries and names.
            let mut start = 1.0;
            for (k, len) in MONTH_DAYS.iter().enumerate() {
                let x = x_of(start);
                m.push(Mark::line(vec![Vec2::new(x, y1), Vec2::new(x, y1 + 5.0)], 1.2, inked(COLOR_LINE)));
                m.push(Mark::text(MONTHS_SHORT[k], Vec2::new(x_of(start + *len as f32 / 2.0), y1 + 8.0), 12.0, inked(COLOR_TEXT_DIM), Anchor::Center));
                start += *len as f32;
            }
            for (lat, color) in &curves {
                let dec_lat = *lat;
                let pts: Vec<Vec2> = (0..=146).map(|i| {
                    let d = 1.0 + 364.0 * i as f32 / 146.0;
                    Vec2::new(x_of(d), y_of(f(dec_lat, declination(d)).clamp(0.0, max)))
                }).collect();
                m.push(Mark::line(pts, 2.6, inked(*color)));
            }
            // Today.
            let x = x_of(day);
            m.push(Mark::dashed(vec![Vec2::new(x, y0 - 6.0), Vec2::new(x, y1)], 1.2, inked(COLOR_PICK)));
            for (k, (lat, color)) in curves.iter().enumerate() {
                let v = f(*lat, declination(day));
                let p = Vec2::new(x, y_of(v.clamp(0.0, max)));
                m.push(Mark::Dot { c: p, r: 5.0, style: inked(*color), filled: true });
                let text = if unit == "h" { hours_text(v) } else if v <= 0.0 { "doğmaz".to_string() } else { dms(v) };
                let flip = x > (left + right) / 2.0;
                m.push(Mark::text(text, p + Vec2::new(if flip { -10.0 } else { 10.0 }, -22.0 + k as f32 * 30.0), 14.0, inked(*color), if flip { Anchor::Right } else { Anchor::Left }));
            }
        };
        graph(&mut m, top_area, 24.0, &[0.0, 6.0, 12.0, 18.0, 24.0], "Gün uzunluğu (saat)", &|lat, dec| day_length(lat, dec), "h");
        graph(&mut m, bottom_area, 90.0, &[0.0, 30.0, 60.0, 90.0], "Öğle güneş açısı (°)", &|lat, dec| noon_altitude(lat, dec), "°");
        // Legend.
        let mut lx = rect.0.x + rect.1.x - 20.0;
        for (lat, color) in curves.iter().rev() {
            let text = lat_name(*lat);
            m.push(Mark::text(text.clone(), Vec2::new(lx, rect.0.y + 14.0), 14.0, inked(*color), Anchor::Right));
            lx -= 14.0 * 0.62 * text.chars().count() as f32 + 34.0;
        }
        m
    }

    fn shadow_scene(&self, rect: (Vec2, Vec2), day: f32, hour: f32) -> Vec<Mark> {
        let dec = declination(day);
        let lat = self.lat;
        let mut m = Vec::new();
        let (e, n, up) = sun_enu(lat, dec, hour);
        let alt = up.clamp(-1.0, 1.0).asin().to_degrees();
        // Side view: stick, ray, shadow.
        let ground = rect.0.y + rect.1.y * 0.62;
        let foot = Vec2::new(rect.0.x + 120.0, ground);
        let stick = 130.0;
        let side_right = rect.0.x + rect.1.x * 0.5 - 10.0;
        m.push(Mark::text("Yandan", Vec2::new(rect.0.x + 18.0, rect.0.y + 14.0), 15.0, inked(COLOR_TEXT_DIM), Anchor::Left));
        m.push(Mark::line(vec![Vec2::new(rect.0.x + 30.0, ground), Vec2::new(side_right, ground)], 2.0, inked(COLOR_LINE)));
        let top = foot - Vec2::new(0.0, stick);
        m.push(Mark::line(vec![foot, top], 4.0, inked(COLOR_LINE)));
        m.push(Mark::text("1 m", foot + Vec2::new(-10.0, -stick / 2.0 - 8.0), 14.0, inked(COLOR_LINE), Anchor::Right));
        if alt > 0.3 {
            let len = stick / alt.to_radians().tan();
            let max = side_right - foot.x - 6.0;
            let tip = foot + Vec2::new(len.min(max), 0.0);
            if len <= max {
                m.push(Mark::line(vec![foot, tip], 6.0, inked(COLOR_PICK)));
            } else {
                // Longer than the view: cut, with an arrow head.
                m.push(Mark::arrow(foot, tip, 6.0, inked(COLOR_PICK)));
            }
            // The ray down through the top of the stick (screen y is down).
            let dir = Vec2::new(alt.to_radians().cos(), alt.to_radians().sin());
            let back = (130.0f32).min((top.y - rect.0.y - 50.0) / dir.y.max(1e-3)).min((top.x - rect.0.x - 50.0) / dir.x.max(1e-3));
            let from = top - dir * back;
            let hit = if len <= max { tip } else { top + dir * (max / dir.x.max(1e-3)) };
            m.push(Mark::arrow(from, hit, 1.8, inked(COLOR_SUN)));
            sun(&mut m, from - dir * 30.0, 16.0);
            if len <= max {
                let arc: Vec<Vec2> = (0..=12).map(|i| {
                    let a = PI - alt.to_radians() * i as f32 / 12.0;
                    tip + Vec2::new(a.cos(), -a.sin()) * 40.0
                }).collect();
                m.push(Mark::line(arc, 1.4, inked(COLOR_SUN)));
                m.push(Mark::text(dms(alt.round()), tip + Vec2::new(-50.0, -32.0), 14.0, inked(COLOR_SUN), Anchor::Right));
            }
            let text = trt("Gölge {} m", &[&(num(len / stick, if len <= max { 2 } else { 1 }))]);
            m.push(Mark::text(text, Vec2::new((foot.x + tip.x) / 2.0, ground + 14.0), 15.0, inked(COLOR_PICK), Anchor::Center));
        } else {
            m.push(Mark::text("Güneş ufkun altında", Vec2::new((foot.x + side_right) / 2.0, ground + 14.0), 15.0, inked(COLOR_TEXT_DIM), Anchor::Center));
        }
        m.push(Mark::text(trt("Saat {}", &[&clock(hour)]), Vec2::new(rect.0.x + 18.0, rect.0.y + 40.0), 16.0, inked(COLOR_PICK), Anchor::Left));
        // Top view: compass, stick at the center, shadow tip path.
        let c = rect.0 + Vec2::new(rect.1.x * 0.75, rect.1.y * 0.5);
        let rr = (rect.1.y * 0.36).min(rect.1.x * 0.22);
        let scale = rr / 2.5; // px per m; shadows over 2,5 m are clipped.
        m.push(Mark::text("Yukarıdan", Vec2::new(c.x - rr - 24.0, rect.0.y + 14.0), 15.0, inked(COLOR_TEXT_DIM), Anchor::Left));
        m.push(Mark::line(circle_points(c, rr, 64), 1.4, inked(COLOR_AXIS)));
        for (d, name) in [(Vec2::new(0.0, -1.0), "K"), (Vec2::new(1.0, 0.0), "D"), (Vec2::new(0.0, 1.0), "G"), (Vec2::new(-1.0, 0.0), "B")] {
            m.push(Mark::dashed(vec![c + d * 10.0, c + d * rr], 1.0, inked(COLOR_AXIS)));
            let at = c + d * (rr + 16.0) + Vec2::new(0.0, -8.0);
            m.push(Mark::text(compass_letter(name), at, 15.0, inked(COLOR_LINE), Anchor::Center));
        }
        let to_screen = |v: Vec2| -> Vec2 {
            let v = if v.length() > 2.5 { v * (2.5 / v.length()) } else { v };
            c + Vec2::new(v.x, -v.y) * scale
        };
        if self.opt() {
            let mut path: Vec<Vec2> = Vec::new();
            for i in 0..=192 {
                let t = 24.0 * i as f32 / 192.0;
                match shadow(lat, dec, t).filter(|s| s.length() <= 2.5) {
                    Some(s) => path.push(to_screen(s)),
                    None => {
                        if path.len() >= 2 {
                            m.push(Mark::dashed(std::mem::take(&mut path), 1.4, inked(COLOR_SLIDER)));
                        }
                        path.clear();
                    }
                }
            }
            if path.len() >= 2 {
                m.push(Mark::dashed(path, 1.4, inked(COLOR_SLIDER)));
            }
            for t in [9.0, 12.0, 15.0] {
                if let Some(s) = shadow(lat, dec, t).filter(|s| s.length() <= 2.5) {
                    let p = to_screen(s);
                    m.push(Mark::Dot { c: p, r: 3.0, style: inked(COLOR_SLIDER), filled: true });
                    m.push(Mark::text(num(t, 0), p + Vec2::new(8.0, -2.0), 12.0, inked(COLOR_SLIDER), Anchor::Left));
                }
            }
        }
        m.push(Mark::Dot { c, r: 5.0, style: inked(COLOR_LINE), filled: true });
        if let Some(s) = shadow(lat, dec, hour) {
            let tip = to_screen(s);
            if tip.distance(c) > 2.0 {
                m.push(Mark::line(vec![c, tip], 5.0, inked(COLOR_PICK)));
            }
            // Where the sun stands (opposite the shadow).
            let toward = Vec2::new(e, -n).normalize_or_zero();
            if toward != Vec2::ZERO {
                sun(&mut m, c + toward * (rr - 30.0), 12.0);
            }
        }
        m
    }

    // --- Ink -------------------------------------------------------------

    pub fn stamp_lines(&self, screen_size: Vec2, ink: [f32; 4], now: f64) -> Vec<InkLine> {
        let size = Vec2::new(STAMP_W.min(screen_size.x - 160.0), STAMP_H.min(screen_size.y - 240.0));
        let top_left = Vec2::new((screen_size.x - size.x) / 2.0, ((screen_size.y - 130.0 - size.y) / 2.0).max(20.0));
        let (day, hour) = self.state(now);
        marks::to_ink(&self.scene((top_left, size), day, hour, true), ink)
    }

    // --- Drawing ---------------------------------------------------------

    fn result_lines(&self, day: f32, hour: f32) -> Vec<(String, [f32; 4])> {
        let dec = declination(day);
        let lat = self.lat;
        let mut out = vec![
            (trt("{}: Kuzey'de {}, Güney'de {}", &[&date_name(day), &season_name(season(day, true)), &season_name(season(day, false))]), COLOR_TEXT),
            (trt("Işınlar dik: {}", &[&lat_name(dec)]), COLOR_SUN),
        ];
        let place = match city(lat) {
            Some(c) => format!("{} ({c})", lat_name(lat)),
            None => lat_name(lat),
        };
        let len = day_length(lat, dec);
        let len_text = if len >= 24.0 { "24 saat (kutup gündüzü)".to_string() } else if len <= 0.0 { "0 (kutup gecesi)".to_string() } else { hours_text(len) };
        out.push((trt("{}: gündüz {}", &[&place, &len_text]), COLOR_TEXT));
        let h = noon_altitude(lat, dec);
        out.push((if h > 0.0 { trt("Öğle güneş açısı: 90° − |{} − {}| = {}", &[&dms(lat), &dms(dec), &dms(h)]) } else { "Güneş gün boyu doğmaz.".into() }, COLOR_PICK));
        match self.mode {
            Mode::Shadow => {
                let (_, _, up) = sun_enu(lat, dec, hour);
                if let Some(s) = shadow(lat, dec, hour) {
                    out.push((trt("Saat {}: Güneş yüksekliği {}", &[&clock(hour), &dms(up.asin().to_degrees().round())]), COLOR_TEXT));
                    out.push((trt("1 m çubuğun gölgesi {} m, yönü {}", &[&num(s.length(), 2), &compass(s)]), COLOR_TEXT));
                } else {
                    out.push((trt("Saat {}: Güneş ufkun altında", &[&clock(hour)]), COLOR_TEXT_DIM));
                }
                if len > 0.0 && len < 24.0 {
                    out.push((trt("Doğuş {} · batış {} (yerel saat)", &[&(clock(12.0 - len / 2.0)), &(clock(12.0 + len / 2.0))]), COLOR_TEXT_DIM));
                }
                let noon_dir = if lat > dec + 0.01 { "kuzeye" } else if lat < dec - 0.01 { "güneye" } else { "" };
                out.push((if noon_dir.is_empty() { "Öğlen gölge oluşmaz (ışınlar dik).".into() } else { trt("Öğlen gölge {} düşer, en kısadır.", &[&noon_dir]) }, COLOR_TEXT_DIM));
            }
            Mode::Orbit => {
                out.push(("Eksen eğik olduğu için ışınların geliş".into(), COLOR_TEXT_DIM));
                out.push(("açısı ve gün uzunluğu yıl boyu değişir:".into(), COLOR_TEXT_DIM));
                out.push(("mevsimler oluşur. Dörtlerden birine".into(), COLOR_TEXT_DIM));
                out.push(("dokununca o tarihe gidilir.".into(), COLOR_TEXT_DIM));
            }
            Mode::Light => {
                out.push(("Ekvator'da gece ve gündüz hep eşittir.".into(), COLOR_TEXT_DIM));
                out.push(("Ekinokslarda aydınlanma çemberi".into(), COLOR_TEXT_DIM));
                out.push(("kutuplardan geçer, her yerde 12 saat.".into(), COLOR_TEXT_DIM));
                out.push(("Turuncu çizginin kesiksiz yeri gündüz.".into(), COLOR_TEXT_DIM));
            }
            Mode::Daylight => {
                out.push(("Kutuplara gidildikçe gün uzunluğu".into(), COLOR_TEXT_DIM));
                out.push(("farkı artar; Ekvator'da hep 12 saat.".into(), COLOR_TEXT_DIM));
                out.push(("Yarım kürelerde mevsimler terstir.".into(), COLOR_TEXT_DIM));
            }
        }
        out
    }

    fn slider_text(&self, k: usize, day: f32, hour: f32) -> String {
        match k {
            0 => date_name(day),
            1 => lat_name(self.lat),
            _ => trt("Saat {}", &[&clock(hour)]),
        }
    }

    fn slider_fraction(&self, k: usize, day: f32, hour: f32) -> f32 {
        match k {
            0 => (day - 1.0) / 364.0,
            1 => (self.lat + 90.0) / 180.0,
            _ => hour / 24.0,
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
        font_atlas.push_title("Dünya'nın hareketleri", header_pos + Vec2::new(PADDING, 10.0), gv, gi);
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
        let (day, hour) = self.state(now);
        marks::draw(&self.scene(view, day, hour, false), font_atlas, v, i, gv, gi);

        for (k, (mode, name)) in MODES.iter().enumerate() {
            button(self.mode_rect(k), name, if *mode == self.mode { COLOR_KEY_ACTIVE } else { COLOR_KEY_IDLE }, font_atlas, v, i, gv, gi);
        }
        for k in 0..3 {
            let (pos, size) = self.slot_rect(1 + k);
            push_rect(pos, size, COLOR_FIELD, v, i);
            let used = self.slider_used(k);
            font_atlas.push_text(&self.slider_text(k, day, hour), pos + Vec2::new(12.0, 14.0), 16.0, if used { COLOR_TEXT } else { COLOR_TEXT_OFF }, gv, gi);
            let (x0, x1, y) = self.slider_track(k);
            let x = x0 + (x1 - x0) * self.slider_fraction(k, day, hour).clamp(0.0, 1.0);
            let (fill, knob) = if used { (COLOR_SLIDER, COLOR_TEXT) } else { (COLOR_KEY_IDLE, COLOR_TEXT_OFF) };
            push_line(Vec2::new(x0, y), Vec2::new(x1, y), 4.0, COLOR_KEY_IDLE, v, i);
            push_line(Vec2::new(x0, y), Vec2::new(x, y), 4.0, fill, v, i);
            if k == 0 {
                // Ticks at the key dates.
                for d in KEY_DAYS {
                    let tx = x0 + (x1 - x0) * (d - 1.0) / 364.0;
                    push_line(Vec2::new(tx, y - 9.0), Vec2::new(tx, y + 9.0), 2.0, COLOR_TEXT_DIM, v, i);
                }
            }
            push_circle(Vec2::new(x, y), 11.0, knob, 20, v, i);
        }
        let (rpos, rsize) = self.slot_rect(4);
        push_rect(rpos, rsize, COLOR_FIELD, v, i);
        for (k, (line, color)) in self.result_lines(day, hour).iter().enumerate() {
            let mut h = 15.0;
            while font_atlas.measure(line, h) > rsize.x - 24.0 && h > 11.0 {
                h -= 0.5;
            }
            push_rich_in(font_atlas, line, rpos + Vec2::new(12.0, 12.0 + k as f32 * 26.0), h, rsize.x - 24.0, *color, gv, gi);
        }
        button(self.option_rect(), self.option_label(), if self.opt() { COLOR_KEY_ACTIVE } else { COLOR_KEY_IDLE }, font_atlas, v, i, gv, gi);
        let running = self.running_since.is_some();
        button(self.play_rect(), if running { "Durdur" } else { "Başlat" }, if running { COLOR_KEY_ACTIVE } else { COLOR_KEY_IDLE }, font_atlas, v, i, gv, gi);
        button(self.stamp_rect(), "Tahtaya bas", COLOR_KEY_STAMP, font_atlas, v, i, gv, gi);
    }
}

/// Left edge for a label at the right end `b` of a chord: just clear of
/// the circle (c, r) over the label's height (cap top at `top`).
fn clear_x(c: Vec2, r: f32, b: Vec2, top: f32) -> f32 {
    let (y0, y1) = (top - 2.0, top + 18.0);
    let dy = if (y0..=y1).contains(&c.y) { 0.0 } else { (y0 - c.y).abs().min((y1 - c.y).abs()) };
    b.x.max(c.x + (r * r - dy * dy).max(0.0).sqrt()) + 12.0
}

/// Orbit center and radii inside `rect`.
fn orbit_frame(rect: (Vec2, Vec2)) -> (Vec2, f32, f32) {
    let c = rect.0 + rect.1 / 2.0 + Vec2::new(0.0, 12.0);
    (c, rect.1.x * 0.34, rect.1.y * 0.30)
}

fn orbit_point(rect: (Vec2, Vec2), day: f32) -> Vec2 {
    let (c, rx, ry) = orbit_frame(rect);
    let a = orbit_angle(day);
    c + Vec2::new(rx * a.cos(), -ry * a.sin())
}

/// Screen-only filled sector of a disc, angles in screen radians.
fn fan(c: Vec2, r: f32, a0: f32, a1: f32, color: [f32; 4]) -> Vec<Mark> {
    let n = 36;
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

fn sun(m: &mut Vec<Mark>, c: Vec2, r: f32) {
    m.push(Mark::Dot { c, r, style: screen(COLOR_SUN_FILL), filled: true });
    m.push(Mark::line(circle_points(c, r, 28), 2.0, inked(COLOR_SUN)));
    for k in 0..8 {
        let a = TAU * k as f32 / 8.0 + 0.2;
        let d = Vec2::new(a.cos(), a.sin());
        m.push(Mark::line(vec![c + d * (r + 5.0), c + d * (r + 5.0 + r * 0.45)], 2.0, inked(COLOR_SUN)));
    }
}

/// A small Earth at `p`: lit half toward `to_sun`, tilted `axis`.
fn earth_icon(m: &mut Vec<Mark>, p: Vec2, r: f32, to_sun: Vec2, axis: Vec2, bright: bool) {
    let s = to_sun.y.atan2(to_sun.x);
    m.extend(fan(p, r, 0.0, TAU, COLOR_EARTH));
    m.extend(fan(p, r, s + FRAC_PI_2, s + 1.5 * PI, COLOR_NIGHT));
    let color = if bright { COLOR_PICK } else { COLOR_LINE };
    m.push(Mark::line(circle_points(p, r, 32), if bright { 2.4 } else { 1.6 }, inked(color)));
    let across = Vec2::new(-to_sun.y, to_sun.x);
    m.push(Mark::line(vec![p + across * r, p - across * r], 1.2, inked(COLOR_AXIS)));
    m.push(Mark::line(vec![p - axis * r * 1.45, p + axis * r * 1.45], 1.6, inked(COLOR_LINE)));
    let eq = Vec2::new(-axis.y, axis.x);
    m.push(Mark::dashed(vec![p - eq * r, p + eq * r], 1.0, inked(COLOR_LINE)));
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
    fn key_dates_and_declination() {
        assert_eq!(date_name(KEY_DAYS[0]), "21 Mart");
        assert_eq!(date_name(KEY_DAYS[1]), "21 Haziran");
        assert_eq!(date_name(KEY_DAYS[2]), "23 Eylül");
        assert_eq!(date_name(KEY_DAYS[3]), "21 Aralık");
        assert_eq!(date_name(1.0), "1 Ocak");
        assert_eq!(date_name(365.0), "31 Aralık");
        assert!(declination(80.0).abs() < 1e-4);
        assert!((declination(172.0) - TILT).abs() < 1e-4);
        assert!(declination(266.0).abs() < 1e-4);
        assert!((declination(355.0) + TILT).abs() < 1e-4);
        // Winter around New Year, summer in July.
        assert!(declination(10.0) < -20.0 && declination(200.0) > 18.0);
        assert_eq!(dms(TILT), "23°27'");
        assert_eq!(dms(POLAR), "66°33'");
        assert_eq!(lat_name(-TILT), "23°27' G");
    }

    #[test]
    fn day_length_and_sun_angle() {
        // Ankara (40° K) on 21 Haziran: ~14 h 51 min; 21 Aralık the reverse.
        let summer = day_length(40.0, TILT);
        assert!((summer - 14.85).abs() < 0.05, "{summer}");
        assert!((day_length(40.0, -TILT) - (24.0 - summer)).abs() < 1e-3);
        // Equinox and equator: 12 h everywhere / always.
        assert!((day_length(40.0, 0.0) - 12.0).abs() < 1e-4);
        assert!((day_length(0.0, TILT) - 12.0).abs() < 1e-4);
        // Polar day north of the polar circle in June, night in the south.
        assert_eq!(day_length(70.0, TILT), 24.0);
        assert_eq!(day_length(-70.0, TILT), 0.0);
        assert_eq!(day_length(90.0, 10.0), 24.0);
        // Noon sun: 90 − |φ − δ|.
        assert!((noon_altitude(40.0, TILT) - 73.45).abs() < 1e-4);
        assert!((noon_altitude(40.0, -TILT) - 26.55).abs() < 1e-4);
        // At noon the sun model agrees and a 1 m stick casts 1/tan h.
        let (_, _, up) = sun_enu(40.0, 0.0, 12.0);
        assert!((up.asin().to_degrees() - 50.0).abs() < 1e-3);
        let s = shadow(40.0, 0.0, 12.0).unwrap();
        assert!((s.length() - 1.0 / 50f32.to_radians().tan()).abs() < 1e-3);
        assert_eq!(compass(s), "kuzey");
        // Equator at an equinox noon: no shadow; morning shadow points west.
        assert!(shadow(0.0, 0.0, 12.0).unwrap().length() < 1e-3);
        assert_eq!(compass(shadow(0.0, 0.0, 9.0).unwrap()), "batı");
        assert!(shadow(40.0, 0.0, 3.0).is_none());
    }

    #[test]
    fn panel_sliders_play_and_stamp() {
        let mut e = Earth::new(SCREEN);
        assert!(e.position.x >= 0.0 && e.position.x + e.panel_width() <= SCREEN.x);
        assert!(e.position.y + e.panel_height() <= SCREEN.y - 75.0);
        // The date slider catches the key dates.
        let (x0, x1, y) = e.slider_track(0);
        let near_june = x0 + (x1 - x0) * (170.0 - 1.0) / 364.0;
        assert_eq!(e.press_at(Vec2::new(near_june, y), 0.0), EarthPress::Slider(0));
        assert_eq!(e.day, 172.0);
        // Latitude snaps to the tropic.
        let (x0, x1, _) = e.slider_track(1);
        e.set_slider(1, x0 + (x1 - x0) * (113.0 / 180.0));
        assert_eq!(e.lat, TILT);
        // The hour slider is off outside the shadow mode.
        let (x0, _, y) = e.slider_track(2);
        assert_eq!(e.press_at(Vec2::new(x0 + 5.0, y), 0.0), EarthPress::Other);
        // Playing advances the date, pausing keeps it.
        let c = |r: (Vec2, Vec2)| r.0 + r.1 / 2.0;
        e.press_at(c(e.play_rect()), 10.0);
        assert!(e.is_animating());
        e.press_at(c(e.play_rect()), 11.0);
        assert!(!e.is_animating());
        assert_eq!(e.day, 172.0 + DAYS_PER_S);
        // Tapping the 21 Aralık Earth goes there.
        e.press_at(orbit_point(e.view_rect(), KEY_DAYS[3]), 12.0);
        assert_eq!(e.day, KEY_DAYS[3]);
        for k in 0..MODES.len() {
            e.press_at(c(e.mode_rect(k)), 0.0);
            assert_eq!(e.mode, MODES[k].0);
            for opt in [false, true] {
                e.option[k] = opt;
                for (lat, day, hour) in [(40.0, 172.0, 15.0), (-70.0, 355.0, 6.0), (0.0, 80.0, 12.0), (90.0, 1.0, 23.0), (TILT, 266.0, 9.25)] {
                    e.lat = lat;
                    e.day = day;
                    e.hour = hour;
                    let marks = e.scene((Vec2::new(510.0, 200.0), Vec2::new(STAMP_W, STAMP_H)), day, hour, true);
                    assert_eq!(marks::missing_glyphs(&marks), vec![], "{:?}", e.mode);
                    let lines = e.stamp_lines(SCREEN, [1.0; 4], 0.0);
                    assert!(lines.len() > 5, "{:?}", e.mode);
                    for l in &lines {
                        for p in &l.points {
                            assert!(p.x.is_finite() && p.y.is_finite());
                            assert!(p.x >= 0.0 && p.x <= SCREEN.x && p.y >= 0.0 && p.y <= SCREEN.y - 70.0, "{:?} {lat} {day}: {p:?}", e.mode);
                        }
                    }
                    assert!(e.result_lines(day, hour).len() >= 6);
                }
            }
        }
    }
}
