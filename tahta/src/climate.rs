//! Draggable "İklim grafikleri" panel (geography): the temperature–
//! precipitation graph (monthly bars and a temperature line, dry months
//! where P < 2T), yearly figures, wettest season and a rule-based guess of
//! the climate type; eight ready examples (approximate long-term means)
//! whose values can be dragged by finger; and a mode comparing two places.
//! "Tahtaya bas" stamps the graph (see `marks.rs`).

use bacak_dil::trt;
use glam::Vec2;

use crate::font_atlas::{FontAtlas, GlyphVertex};
use crate::ink::InkLine;
use crate::marks::{self, push_rich_in, Anchor, Mark, Style};
use crate::motion::num;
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

const MONTHS: [&str; 12] = ["O", "Ş", "M", "N", "M", "H", "T", "A", "E", "E", "K", "A"];

/// First letter of the month; its number where the month names have none.
fn month_initial(k: usize) -> String {
    match bacak_dil::etkin() {
        "tr" => MONTHS[k].into(),
        "ar" | "hi" | "kn" | "ko" | "ml" | "zh_CN" | "zh_TW" => (k + 1).to_string(),
        _ => bacak_dil::tr(crate::earth::MONTHS[k]).chars().next().map(|c| c.to_uppercase().collect()).unwrap_or_default(),
    }
}

/// A place: name, monthly mean temperature (°C), monthly precipitation (mm).
#[derive(Clone, Debug, PartialEq)]
pub struct Place {
    pub name: String,
    pub t: [f32; 12],
    pub p: [f32; 12],
    pub edited: bool,
}

/// Ready examples, approximate long-term means.
fn presets() -> Vec<Place> {
    let mk = |name: &str, t: [f32; 12], p: [f32; 12]| Place { name: name.into(), t, p, edited: false };
    vec![
        mk("Rize", [7.0, 7.2, 8.8, 12.0, 16.0, 20.3, 23.0, 23.3, 20.2, 16.4, 12.2, 9.0], [235.0, 185.0, 150.0, 95.0, 95.0, 140.0, 150.0, 190.0, 260.0, 300.0, 270.0, 250.0]),
        mk("Antalya", [10.0, 10.8, 13.1, 16.5, 20.9, 25.8, 28.7, 28.5, 25.0, 20.3, 15.0, 11.5], [260.0, 160.0, 95.0, 45.0, 25.0, 8.0, 3.0, 3.0, 12.0, 80.0, 170.0, 270.0]),
        mk("Ankara", [0.3, 1.8, 6.0, 11.2, 15.9, 20.1, 23.6, 23.4, 18.9, 13.2, 6.9, 2.3], [42.0, 37.0, 39.0, 45.0, 50.0, 35.0, 15.0, 11.0, 18.0, 30.0, 33.0, 46.0]),
        mk("Erzurum", [-8.6, -7.0, -1.8, 5.7, 10.5, 15.0, 19.4, 19.6, 14.8, 8.1, 1.0, -5.4], [20.0, 25.0, 35.0, 55.0, 75.0, 50.0, 30.0, 20.0, 25.0, 45.0, 30.0, 22.0]),
        mk("Singapur", [26.5, 27.1, 27.6, 28.0, 28.3, 28.3, 27.9, 27.9, 27.6, 27.6, 27.0, 26.5], [240.0, 160.0, 180.0, 175.0, 170.0, 150.0, 160.0, 160.0, 165.0, 195.0, 260.0, 315.0]),
        mk("Mumbai", [24.0, 25.0, 27.0, 28.6, 30.0, 29.0, 27.6, 27.3, 27.6, 28.6, 27.5, 25.6], [1.0, 1.0, 0.0, 1.0, 15.0, 520.0, 840.0, 560.0, 320.0, 70.0, 15.0, 5.0]),
        mk("Kahire", [14.0, 15.3, 17.7, 21.5, 24.8, 27.3, 28.0, 28.0, 26.2, 23.7, 19.4, 15.6], [5.0, 4.0, 4.0, 1.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 3.0, 5.0]),
        mk("Londra", [5.2, 5.3, 7.6, 9.9, 13.3, 16.5, 18.7, 18.5, 15.7, 12.0, 8.0, 5.5], [55.0, 41.0, 42.0, 44.0, 49.0, 45.0, 45.0, 50.0, 49.0, 69.0, 59.0, 55.0]),
    ]
}

/// Yearly figures of a place.
pub struct Stats {
    pub mean_t: f32,
    pub min_t: f32,
    pub max_t: f32,
    pub total_p: f32,
    /// Months with P < 2T (Gaussen).
    pub dry: [bool; 12],
    /// Index of the wettest season: 0 kış, 1 ilkbahar, 2 yaz, 3 sonbahar.
    pub wettest: usize,
}

pub fn stats(pl: &Place) -> Stats {
    let mean_t = pl.t.iter().sum::<f32>() / 12.0;
    let min_t = pl.t.iter().copied().fold(f32::INFINITY, f32::min);
    let max_t = pl.t.iter().copied().fold(f32::NEG_INFINITY, f32::max);
    let total_p = pl.p.iter().sum();
    let mut dry = [false; 12];
    for k in 0..12 {
        dry[k] = pl.p[k] < 2.0 * pl.t[k];
    }
    let seasons = season_totals(pl);
    let wettest = (0..4).max_by(|&a, &b| seasons[a].total_cmp(&seasons[b])).unwrap_or(0);
    Stats { mean_t, min_t, max_t, total_p, dry, wettest }
}

/// Precipitation of Aralık–Şubat, Mart–Mayıs, Haziran–Ağustos, Eylül–Kasım.
fn season_totals(pl: &Place) -> [f32; 4] {
    let s = |a: usize, b: usize, c: usize| pl.p[a] + pl.p[b] + pl.p[c];
    [s(11, 0, 1), s(2, 3, 4), s(5, 6, 7), s(8, 9, 10)]
}

#[cfg(test)]
pub const SEASONS: [&str; 4] = ["kış", "ilkbahar", "yaz", "sonbahar"];

/// A simple, curriculum-style guess of the climate type.
pub fn climate_type(pl: &Place) -> &'static str {
    let s = stats(pl);
    let seasons = season_totals(pl);
    let wettest_month = pl.p.iter().copied().fold(0.0, f32::max);
    let low_months = pl.p.iter().filter(|&&p| p < 60.0).count();
    if s.max_t < 0.0 {
        return "Kutup iklimi";
    }
    if s.max_t < 10.0 {
        return "Tundra iklimi";
    }
    if s.total_p < 250.0 {
        return "Çöl iklimi";
    }
    if s.min_t >= 18.0 {
        return if low_months == 0 {
            "Ekvatoral iklim"
        } else if wettest_month > 300.0 && low_months >= 3 {
            "Muson iklimi"
        } else {
            "Savan iklimi"
        };
    }
    if s.min_t > 0.0 && seasons[2] / 3.0 < 30.0 && seasons[2] * 3.0 < seasons[0] {
        return "Akdeniz iklimi";
    }
    if s.min_t > 0.0 && s.max_t - s.min_t < 20.0 && pl.p.iter().all(|&p| p >= 40.0) {
        return "Karadeniz (ılıman okyanusal) iklimi";
    }
    if s.min_t < -3.0 {
        return "Sert karasal iklim";
    }
    if s.total_p < 500.0 {
        return "Step (yarı kurak karasal) iklimi";
    }
    "Karasal iklim"
}

const COLOR_PANEL_BG: [f32; 4] = [0.12, 0.13, 0.17, 0.96];
const COLOR_HEADER: [f32; 4] = [0.18, 0.19, 0.24, 1.0];
const COLOR_FIELD: [f32; 4] = [0.06, 0.07, 0.09, 1.0];
const COLOR_TEXT: [f32; 4] = [0.95, 0.95, 0.97, 1.0];
const COLOR_TEXT_DIM: [f32; 4] = [0.95, 0.95, 0.97, 0.55];
const COLOR_LINE: [f32; 4] = [0.85, 0.87, 0.92, 1.0];
const COLOR_GRID: [f32; 4] = [0.85, 0.87, 0.92, 0.14];
const COLOR_BAR: [f32; 4] = [0.35, 0.65, 1.0, 0.75];
const COLOR_BAR_B: [f32; 4] = [0.45, 0.85, 0.55, 0.7];
const COLOR_TEMP: [f32; 4] = [0.98, 0.40, 0.35, 1.0];
const COLOR_TEMP_B: [f32; 4] = [0.98, 0.75, 0.25, 1.0];
const COLOR_DRY: [f32; 4] = [0.98, 0.75, 0.25, 0.14];
const COLOR_TYPE: [f32; 4] = [0.98, 0.62, 0.25, 1.0];
const COLOR_KEY_IDLE: [f32; 4] = [0.22, 0.24, 0.30, 1.0];
const COLOR_KEY_ACTIVE: [f32; 4] = [0.23, 0.51, 0.96, 1.0];
const COLOR_KEY_STAMP: [f32; 4] = [0.98, 0.55, 0.15, 1.0];

fn inked(color: [f32; 4]) -> Style {
    Style { color, ink: true }
}

fn screen(color: [f32; 4]) -> Style {
    Style { color, ink: false }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Mode {
    Graph,
    Compare,
}

/// What a drag on the graph edits.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Edit {
    Off,
    Precip,
    Temp,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum ClimatePress {
    Move,
    Close,
    /// Finger on the graph, editing values.
    Drag,
    Stamp,
    Other,
}

/// Axis ranges: temperature min/max (°C) and precipitation max (mm).
#[derive(Clone, Copy, PartialEq, Debug)]
struct Axes {
    t0: f32,
    t1: f32,
    p1: f32,
}

pub struct Climate {
    pub position: Vec2,
    mode: Mode,
    places: Vec<Place>,
    /// Shown place (graph mode) / the compared pair.
    a: usize,
    b: usize,
    edit: Edit,
    /// City buttons set B (compare mode).
    to_b: bool,
    /// Axes held while a finger edits, so the scale does not run away.
    frozen: Option<Axes>,
}

impl Climate {
    pub fn new(screen_size: Vec2) -> Self {
        let mut c = Self {
            position: Vec2::ZERO,
            mode: Mode::Graph,
            places: presets(),
            a: 1,
            b: 0,
            edit: Edit::Off,
            to_b: true,
            frozen: None,
        };
        let size = Vec2::new(c.panel_width(), c.panel_height());
        c.position = Vec2::new((screen_size.x - size.x) / 2.0, ((screen_size.y - 120.0 - size.y) / 2.0).max(12.0));
        c
    }

    pub fn mode_name(&self) -> String {
        match self.mode {
            Mode::Graph => trt("{} iklim grafiği", &[&self.places[self.a].name]),
            Mode::Compare => trt("{} ve {} iklim grafiği", &[&self.places[self.a].name, &self.places[self.b].name]),
        }
    }

    // --- Layout ----------------------------------------------------------

    fn slot_heights() -> [f32; 5] {
        let presets = 4.0 * BTN_H + 3.0 * GAP;
        [BTN_H, presets, VIEW_H - presets - 3.0 * BTN_H - 4.0 * GAP, BTN_H, BTN_H]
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

    fn place_rect(&self, k: usize) -> (Vec2, Vec2) {
        let (pos, size) = self.slot_rect(1);
        let w = (size.x - GAP) / 2.0;
        (pos + Vec2::new((k % 2) as f32 * (w + GAP), (k / 2) as f32 * (BTN_H + GAP)), Vec2::new(w, BTN_H))
    }

    fn option_rect(&self) -> (Vec2, Vec2) {
        self.half(3, 0)
    }

    fn reset_rect(&self) -> (Vec2, Vec2) {
        self.half(3, 1)
    }

    fn stamp_rect(&self) -> (Vec2, Vec2) {
        self.slot_rect(4)
    }

    // --- Input -----------------------------------------------------------

    pub fn contains(&self, p: Vec2) -> bool {
        rect_contains((self.position, Vec2::new(self.panel_width(), self.panel_height())), p)
    }

    pub fn drag_to(&mut self, p: Vec2, grab_offset: Vec2) {
        self.position = p - grab_offset;
    }

    pub fn press_at(&mut self, p: Vec2) -> ClimatePress {
        if rect_contains(self.close_rect(), p) {
            return ClimatePress::Close;
        }
        if rect_contains(self.header_rect(), p) {
            return ClimatePress::Move;
        }
        if rect_contains(self.stamp_rect(), p) {
            return ClimatePress::Stamp;
        }
        for (k, mode) in [Mode::Graph, Mode::Compare].into_iter().enumerate() {
            if rect_contains(self.mode_rect(k), p) {
                self.mode = mode;
                return ClimatePress::Other;
            }
        }
        if let Some(k) = (0..self.places.len()).find(|&k| rect_contains(self.place_rect(k), p)) {
            if self.mode == Mode::Compare && self.to_b {
                self.b = k;
            } else {
                self.a = k;
            }
            return ClimatePress::Other;
        }
        if rect_contains(self.option_rect(), p) {
            match self.mode {
                Mode::Graph => {
                    self.edit = match self.edit {
                        Edit::Off => Edit::Precip,
                        Edit::Precip => Edit::Temp,
                        Edit::Temp => Edit::Off,
                    }
                }
                Mode::Compare => self.to_b = !self.to_b,
            }
            return ClimatePress::Other;
        }
        if rect_contains(self.reset_rect(), p) {
            let fresh = presets();
            for k in [self.a, self.b] {
                self.places[k] = fresh[k].clone();
            }
            return ClimatePress::Other;
        }
        if self.mode == Mode::Graph && self.edit != Edit::Off && rect_contains(graph_rect(self.view_rect()), p) {
            self.frozen = Some(self.axes());
            self.drag(p);
            return ClimatePress::Drag;
        }
        ClimatePress::Other
    }

    /// Sets the value under the finger for the month it is over.
    pub fn drag(&mut self, p: Vec2) {
        if self.edit == Edit::Off {
            return;
        }
        let (pos, size) = graph_rect(self.view_rect());
        let ax = self.frozen.unwrap_or_else(|| self.axes());
        let k = (((p.x - pos.x) / size.x * 12.0).floor() as i32).clamp(0, 11) as usize;
        let u = ((pos.y + size.y - p.y) / size.y).clamp(0.0, 1.0);
        let pl = &mut self.places[self.a];
        match self.edit {
            Edit::Precip => pl.p[k] = (u * ax.p1 / 5.0).round() * 5.0,
            Edit::Temp => pl.t[k] = ((ax.t0 + u * (ax.t1 - ax.t0)) * 2.0).round() / 2.0,
            Edit::Off => {}
        }
        pl.edited = true;
    }

    pub fn release(&mut self) {
        self.frozen = None;
    }

    /// Axes fitting the shown place(s).
    fn axes(&self) -> Axes {
        let shown: Vec<&Place> = match self.mode {
            Mode::Graph => vec![&self.places[self.a]],
            Mode::Compare => vec![&self.places[self.a], &self.places[self.b]],
        };
        let tmin = shown.iter().flat_map(|p| p.t).fold(f32::INFINITY, f32::min);
        let tmax = shown.iter().flat_map(|p| p.t).fold(f32::NEG_INFINITY, f32::max);
        let pmax = shown.iter().flat_map(|p| p.p).fold(0.0, f32::max);
        let t0 = ((tmin / 10.0).floor() * 10.0).min(0.0);
        let t1 = ((tmax / 10.0).ceil() * 10.0).max(30.0);
        let n = ((t1 - t0) / 10.0).round().max(1.0);
        let step = [10.0, 20.0, 25.0, 50.0, 100.0, 150.0, 200.0, 250.0].into_iter().find(|s| s * n >= pmax * 1.05).unwrap_or(300.0);
        Axes { t0, t1, p1: step * n }
    }

    // --- Scene -----------------------------------------------------------

    fn scene(&self, rect: (Vec2, Vec2)) -> Vec<Mark> {
        let mut m = Vec::new();
        let ax = self.frozen.unwrap_or_else(|| self.axes());
        let (pos, size) = graph_rect(rect);
        let (left, right, top, bottom) = (pos.x, pos.x + size.x, pos.y, pos.y + size.y);
        let y_t = |t: f32| bottom - size.y * (t - ax.t0) / (ax.t1 - ax.t0);
        let y_p = |p: f32| bottom - size.y * p / ax.p1;
        let col_w = size.x / 12.0;
        let x_mid = |k: usize| left + col_w * (k as f32 + 0.5);
        let a = &self.places[self.a];
        let compare = self.mode == Mode::Compare;
        // Title.
        let title = if compare {
            trt("{} ve {}", &[&a.name, &self.places[self.b].name])
        } else {
            trt("{}: {}", &[&a.name, &climate_type(a)])
        };
        m.push(Mark::text(title, Vec2::new(rect.0.x + rect.1.x / 2.0, rect.0.y + 12.0), 18.0, inked(COLOR_TEXT), Anchor::Center));
        // Dry months (graph mode).
        if !compare {
            let st = stats(a);
            for k in 0..12 {
                if st.dry[k] {
                    let (x0, x1) = (left + col_w * k as f32, left + col_w * (k + 1) as f32);
                    m.push(Mark::Tri { a: Vec2::new(x0, top), b: Vec2::new(x1, top), c: Vec2::new(x1, bottom), style: screen(COLOR_DRY) });
                    m.push(Mark::Tri { a: Vec2::new(x0, top), b: Vec2::new(x1, bottom), c: Vec2::new(x0, bottom), style: screen(COLOR_DRY) });
                }
            }
        }
        // Grid and both axes.
        let n = ((ax.t1 - ax.t0) / 10.0).round() as i32;
        for j in 0..=n {
            let t = ax.t0 + 10.0 * j as f32;
            let y = y_t(t);
            m.push(Mark::line(vec![Vec2::new(left, y), Vec2::new(right, y)], if t == 0.0 { 1.4 } else { 1.0 }, if t == 0.0 { inked(COLOR_LINE) } else { screen(COLOR_GRID) }));
            m.push(Mark::text(num(t, 0), Vec2::new(left - 8.0, y - 7.0), 12.0, inked(COLOR_TEMP), Anchor::Right));
            let pv = ax.p1 * j as f32 / n as f32;
            m.push(Mark::text(num(pv, 0), Vec2::new(right + 8.0, y - 7.0), 12.0, inked(COLOR_BAR), Anchor::Left));
        }
        m.push(Mark::line(vec![Vec2::new(left, top - 8.0), Vec2::new(left, bottom), Vec2::new(right, bottom), Vec2::new(right, top - 8.0)], 1.6, inked(COLOR_LINE)));
        m.push(Mark::text("°C", Vec2::new(left - 8.0, top - 30.0), 13.0, inked(COLOR_TEMP), Anchor::Right));
        m.push(Mark::text("mm", Vec2::new(right + 8.0, top - 30.0), 13.0, inked(COLOR_BAR), Anchor::Left));
        for k in 0..12 {
            m.push(Mark::text(month_initial(k), Vec2::new(x_mid(k), bottom + 8.0), 13.0, inked(COLOR_TEXT_DIM), Anchor::Center));
        }
        // Bars.
        let series: Vec<(&Place, [f32; 4], [f32; 4])> = if compare {
            vec![(a, COLOR_BAR, COLOR_TEMP), (&self.places[self.b], COLOR_BAR_B, COLOR_TEMP_B)]
        } else {
            vec![(a, COLOR_BAR, COLOR_TEMP)]
        };
        let bars = series.len() as f32;
        for (j, (pl, bar, _)) in series.iter().enumerate() {
            let bw = col_w * 0.7 / bars;
            for k in 0..12 {
                let x0 = left + col_w * k as f32 + col_w * 0.15 + bw * j as f32;
                let (x1, y) = (x0 + bw, y_p(pl.p[k].min(ax.p1)));
                if bottom - y > 0.5 {
                    m.push(Mark::Tri { a: Vec2::new(x0, y), b: Vec2::new(x1, y), c: Vec2::new(x1, bottom), style: screen(*bar) });
                    m.push(Mark::Tri { a: Vec2::new(x0, y), b: Vec2::new(x1, bottom), c: Vec2::new(x0, bottom), style: screen(*bar) });
                    m.push(Mark::line(vec![Vec2::new(x0, bottom), Vec2::new(x0, y), Vec2::new(x1, y), Vec2::new(x1, bottom)], 1.4, inked(*bar)));
                }
            }
        }
        // Temperature lines.
        for (pl, _, temp) in &series {
            let pts: Vec<Vec2> = (0..12).map(|k| Vec2::new(x_mid(k), y_t(pl.t[k]))).collect();
            m.push(Mark::line(pts.clone(), 2.6, inked(*temp)));
            for p in pts {
                m.push(Mark::Dot { c: p, r: 4.0, style: inked(*temp), filled: true });
            }
        }
        // Legend.
        let ly = bottom + 34.0;
        let mut lx = left;
        for (pl, bar, temp) in &series {
            m.push(Mark::line(vec![Vec2::new(lx, ly + 7.0), Vec2::new(lx + 24.0, ly + 7.0)], 2.6, inked(*temp)));
            m.push(Mark::text(trt("{} sıcaklık", &[&pl.name]), Vec2::new(lx + 30.0, ly), 13.0, inked(*temp), Anchor::Left));
            lx += 190.0;
            m.push(Mark::line(vec![Vec2::new(lx, ly + 14.0), Vec2::new(lx, ly), Vec2::new(lx + 14.0, ly), Vec2::new(lx + 14.0, ly + 14.0)], 1.4, inked(*bar)));
            m.push(Mark::text(trt("{} yağış", &[&pl.name]), Vec2::new(lx + 20.0, ly), 13.0, inked(*bar), Anchor::Left));
            lx += 180.0;
        }
        if !compare {
            m.push(Mark::text("Sarı: kurak ay (P < 2T)", Vec2::new(right, ly), 12.0, screen(COLOR_TEMP_B), Anchor::Right));
        }
        m
    }

    pub fn stamp_lines(&self, screen_size: Vec2, ink: [f32; 4]) -> Vec<InkLine> {
        let size = Vec2::new(STAMP_W.min(screen_size.x - 160.0), STAMP_H.min(screen_size.y - 240.0));
        let top_left = Vec2::new((screen_size.x - size.x) / 2.0, ((screen_size.y - 130.0 - size.y) / 2.0).max(20.0));
        marks::to_ink(&self.scene((top_left, size)), ink)
    }

    // --- Drawing ---------------------------------------------------------

    fn result_lines(&self) -> Vec<(String, [f32; 4])> {
        let summary = |pl: &Place| -> Vec<(String, [f32; 4])> {
            let s = stats(pl);
            vec![
                (trt("{}: {}", &[&pl.name, &climate_type(pl)]), COLOR_TYPE),
                (trt("Ortalama {} °C · fark {} °C", &[&num(s.mean_t, 1), &(num(s.max_t - s.min_t, 1))]), COLOR_TEXT),
                (trt("Yağış {} mm · en çok {}", &[&num(s.total_p, 0), &crate::earth::season_name(s.wettest)]), COLOR_TEXT),
            ]
        };
        match self.mode {
            Mode::Graph => {
                let pl = &self.places[self.a];
                let s = stats(pl);
                let mut out = summary(pl);
                let dry = s.dry.iter().filter(|&&d| d).count();
                out.push((trt("Kurak ay: {} (P < 2T)", &[&dry]), COLOR_TEXT));
                out.push((trt("En sıcak {} °C · en soğuk {} °C", &[&num(s.max_t, 1), &num(s.min_t, 1)]), COLOR_TEXT_DIM));
                out.push((if pl.edited { "Değerler düzenlendi.".into() } else { "Yaklaşık uzun yıllar ortalaması.".into() }, COLOR_TEXT_DIM));
                out.push((match self.edit {
                    Edit::Off => "Düzenlemek için alttaki düğmeye dokunun.".into(),
                    Edit::Precip => "Grafikte parmakla yağışı ayarlayın.".into(),
                    Edit::Temp => "Grafikte parmakla sıcaklığı ayarlayın.".into(),
                }, COLOR_TEXT_DIM));
                out.push(("Tip, basit kurallarla yapılmış bir tahmindir.".into(), COLOR_TEXT_DIM));
                out
            }
            Mode::Compare => {
                let mut out = summary(&self.places[self.a]);
                out.push((String::new(), COLOR_TEXT));
                out.extend(summary(&self.places[self.b]));
                out.push((String::new(), COLOR_TEXT));
                out.push((trt("Şehir düğmeleri {} seçer.", &[&(if self.to_b { "B'yi" } else { "A'yı" })]), COLOR_TEXT_DIM));
                out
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
        font_atlas.push_title("İklim grafikleri", header_pos + Vec2::new(PADDING, 10.0), gv, gi);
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
        marks::draw(&self.scene(view), font_atlas, v, i, gv, gi);

        for (k, (mode, name)) in [(Mode::Graph, "Sıcaklık–yağış"), (Mode::Compare, "Karşılaştır")].into_iter().enumerate() {
            button(self.mode_rect(k), name, if mode == self.mode { COLOR_KEY_ACTIVE } else { COLOR_KEY_IDLE }, font_atlas, v, i, gv, gi);
        }
        for (k, pl) in self.places.iter().enumerate() {
            let active = k == self.a || (self.mode == Mode::Compare && k == self.b);
            let label = if self.mode == Mode::Compare && k == self.a {
                format!("A: {}", pl.name)
            } else if self.mode == Mode::Compare && k == self.b {
                format!("B: {}", pl.name)
            } else {
                pl.name.clone()
            };
            button(self.place_rect(k), &label, if active { COLOR_KEY_ACTIVE } else { COLOR_KEY_IDLE }, font_atlas, v, i, gv, gi);
        }
        let (rpos, rsize) = self.slot_rect(2);
        push_rect(rpos, rsize, COLOR_FIELD, v, i);
        for (k, (line, color)) in self.result_lines().iter().enumerate() {
            let mut h = 15.0;
            while font_atlas.measure(line, h) > rsize.x - 24.0 && h > 11.0 {
                h -= 0.5;
            }
            push_rich_in(font_atlas, line, rpos + Vec2::new(12.0, 10.0 + k as f32 * 25.0), h, rsize.x - 24.0, *color, gv, gi);
        }
        let (label, on) = match (self.mode, self.edit) {
            (Mode::Graph, Edit::Off) => ("Düzenle: kapalı", false),
            (Mode::Graph, Edit::Precip) => ("Düzenle: yağış", true),
            (Mode::Graph, Edit::Temp) => ("Düzenle: sıcaklık", true),
            (Mode::Compare, _) => (if self.to_b { "Şehir → B" } else { "Şehir → A" }, true),
        };
        button(self.option_rect(), label, if on { COLOR_KEY_ACTIVE } else { COLOR_KEY_IDLE }, font_atlas, v, i, gv, gi);
        button(self.reset_rect(), "Değerleri sıfırla", COLOR_KEY_IDLE, font_atlas, v, i, gv, gi);
        button(self.stamp_rect(), "Tahtaya bas", COLOR_KEY_STAMP, font_atlas, v, i, gv, gi);
    }
}

/// The plot area inside a view/stamp rect.
fn graph_rect(rect: (Vec2, Vec2)) -> (Vec2, Vec2) {
    (rect.0 + Vec2::new(70.0, 74.0), rect.1 - Vec2::new(140.0, 74.0 + 76.0))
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
    fn examples_get_their_climate_types() {
        let p = presets();
        let ty = |name: &str| climate_type(p.iter().find(|x| x.name == name).unwrap());
        assert_eq!(ty("Rize"), "Karadeniz (ılıman okyanusal) iklimi");
        assert_eq!(ty("Londra"), "Karadeniz (ılıman okyanusal) iklimi");
        assert_eq!(ty("Antalya"), "Akdeniz iklimi");
        assert_eq!(ty("Ankara"), "Step (yarı kurak karasal) iklimi");
        assert_eq!(ty("Erzurum"), "Sert karasal iklim");
        assert_eq!(ty("Singapur"), "Ekvatoral iklim");
        assert_eq!(ty("Mumbai"), "Muson iklimi");
        assert_eq!(ty("Kahire"), "Çöl iklimi");
        let antalya = stats(&p[1]);
        assert_eq!(SEASONS[antalya.wettest], "kış");
        assert!(antalya.dry[6] && !antalya.dry[0]);
        assert_eq!(SEASONS[stats(&p[5]).wettest], "yaz");
        assert!((stats(&p[2]).total_p - 401.0).abs() < 1.0);
    }

    #[test]
    fn editing_by_finger() {
        let mut c = Climate::new(SCREEN);
        let center = |r: (Vec2, Vec2)| r.0 + r.1 / 2.0;
        let (gpos, gsize) = graph_rect(c.view_rect());
        let july = Vec2::new(gpos.x + gsize.x * 6.5 / 12.0, gpos.y + gsize.y * 0.5);
        // Off: a tap on the graph does nothing.
        assert_eq!(c.press_at(july), ClimatePress::Other);
        c.press_at(center(c.option_rect()));
        assert_eq!(c.edit, Edit::Precip);
        assert_eq!(c.press_at(july), ClimatePress::Drag);
        let ax = c.frozen.unwrap();
        assert!((c.places[1].p[6] - (ax.p1 / 2.0 / 5.0).round() * 5.0).abs() < 1e-3);
        assert!(c.places[1].edited);
        c.release();
        c.press_at(center(c.reset_rect()));
        assert_eq!(c.places[1], presets()[1]);
        // Compare: the city buttons pick B.
        c.press_at(center(c.mode_rect(1)));
        c.press_at(center(c.place_rect(5)));
        assert_eq!((c.a, c.b), (1, 5));
    }

    #[test]
    fn every_view_stamps_inside_the_screen() {
        let mut c = Climate::new(SCREEN);
        assert!(c.position.x >= 0.0 && c.position.x + c.panel_width() <= SCREEN.x);
        assert!(c.position.y + c.panel_height() <= SCREEN.y - 75.0);
        for mode in [Mode::Graph, Mode::Compare] {
            c.mode = mode;
            for a in 0..8 {
                c.a = a;
                c.b = (a + 3) % 8;
                let marks = c.scene((Vec2::new(510.0, 200.0), Vec2::new(STAMP_W, STAMP_H)));
                assert_eq!(marks::missing_glyphs(&marks), vec![], "{}", c.mode_name());
                let lines = c.stamp_lines(SCREEN, [1.0; 4]);
                assert!(lines.len() > 20);
                for l in &lines {
                    for p in &l.points {
                        assert!(p.x >= 0.0 && p.x <= SCREEN.x && p.y >= 0.0 && p.y <= SCREEN.y - 70.0, "{}: {p:?}", c.mode_name());
                    }
                }
                assert!(c.result_lines().len() >= 6);
            }
        }
    }
}
