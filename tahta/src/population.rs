//! Draggable "Nüfus" panel (geography), two modes:
//!
//! * Nüfus piramidi: 18 five-year age groups, men left, women right (% of
//!   the population), six ready examples (approximate), bands for 0–14 /
//!   15–64 / 65+, pyramid type, dependency ratio, median age; bars can be
//!   set by finger.
//! * Demografik dönüşüm: the five-stage model, birth and death rates (‰),
//!   natural increase, population growth, and a pyramid generated from the
//!   stage's rates (growth r = b − d, mortality rising with d).
//!
//! "Tahtaya bas" stamps the figure (see `marks.rs`).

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

pub const GROUPS: usize = 18;
/// Share of women in each age group (approximate, same for all examples).
const FEMALE: [f32; GROUPS] = [0.487, 0.487, 0.487, 0.488, 0.49, 0.49, 0.49, 0.49, 0.495, 0.5, 0.5, 0.505, 0.51, 0.53, 0.55, 0.58, 0.62, 0.67];

/// An example: name and the share (%) of each age group, both sexes.
fn presets() -> Vec<(&'static str, [f32; GROUPS])> {
    vec![
        ("Türkiye 1990", [10.6, 12.0, 12.0, 10.4, 9.2, 8.5, 7.4, 6.4, 5.3, 4.2, 3.6, 3.3, 2.6, 1.8, 1.2, 0.8, 0.4, 0.1]),
        ("Türkiye 2023", [6.4, 7.2, 7.8, 7.8, 7.6, 7.5, 7.5, 7.8, 7.4, 6.8, 6.1, 5.3, 4.6, 3.9, 2.9, 1.8, 1.0, 0.6]),
        ("Niger", [19.0, 16.0, 13.5, 11.0, 8.6, 7.0, 5.8, 4.7, 3.8, 3.0, 2.4, 1.8, 1.3, 0.9, 0.6, 0.4, 0.2, 0.1]),
        ("Hindistan", [7.8, 8.4, 8.8, 8.9, 8.9, 8.6, 8.1, 7.4, 6.6, 5.9, 5.1, 4.3, 3.6, 2.8, 2.0, 1.2, 0.6, 0.4]),
        ("Almanya", [4.7, 4.7, 4.6, 4.6, 5.2, 5.8, 6.6, 6.5, 6.3, 5.9, 7.2, 8.1, 7.1, 6.1, 5.0, 3.8, 4.1, 3.0]),
        ("Japonya", [3.4, 3.9, 4.2, 4.3, 4.6, 4.8, 5.0, 5.6, 6.2, 7.4, 7.3, 6.2, 5.9, 6.0, 7.4, 6.3, 4.8, 5.0]),
    ]
}

/// Men's and women's shares from both-sex shares.
fn split(total: &[f32; GROUPS]) -> ([f32; GROUPS], [f32; GROUPS]) {
    let mut men = [0.0; GROUPS];
    let mut women = [0.0; GROUPS];
    for k in 0..GROUPS {
        women[k] = total[k] * FEMALE[k];
        men[k] = total[k] - women[k];
    }
    (men, women)
}

pub fn group_label(k: usize) -> String {
    if k == GROUPS - 1 {
        "85+".into()
    } else {
        format!("{}-{}", 5 * k, 5 * k + 4)
    }
}

/// Figures of a pyramid (shares need not sum to 100; they are normalized).
#[derive(Debug)]
pub struct Figures {
    pub young: f32,
    pub working: f32,
    pub old: f32,
    pub dependency: f32,
    pub median_age: f32,
}

pub fn figures(men: &[f32; GROUPS], women: &[f32; GROUPS]) -> Figures {
    let both: Vec<f32> = (0..GROUPS).map(|k| men[k] + women[k]).collect();
    let total: f32 = both.iter().sum::<f32>().max(1e-6);
    let pct = |r: std::ops::Range<usize>| both[r].iter().sum::<f32>() / total * 100.0;
    let (young, working, old) = (pct(0..3), pct(3..13), pct(13..GROUPS));
    let mut acc = 0.0;
    let mut median_age = 0.0;
    for (k, b) in both.iter().enumerate() {
        let share = b / total * 100.0;
        if acc + share >= 50.0 {
            median_age = 5.0 * k as f32 + 5.0 * (50.0 - acc) / share.max(1e-6);
            break;
        }
        acc += share;
    }
    Figures { young, working, old, dependency: (young + old) / working.max(1e-6) * 100.0, median_age }
}

/// Curriculum name of the pyramid's shape.
pub fn pyramid_type(men: &[f32; GROUPS], women: &[f32; GROUPS]) -> &'static str {
    let f = figures(men, women);
    let base = men[0] + women[0];
    let next = men[1] + women[1];
    if f.young >= 30.0 {
        "Genişleyen piramit (genç nüfus)"
    } else if f.old >= 18.0 {
        "Daralan piramit (yaşlı nüfus)"
    } else if base < next {
        "Geçiş: taban daralmaya başlamış"
    } else {
        "Durağan piramit"
    }
}

// --- Demographic transition --------------------------------------------------

/// Birth and death rates (‰) at stage position `x` (0..5; stage = ⌊x⌋+1).
pub fn rates(x: f32) -> (f32, f32) {
    let x = x.clamp(0.0, 5.0);
    let smooth = |a: f32, b: f32, t: f32| {
        let t = t.clamp(0.0, 1.0);
        a + (b - a) * (t * t * (3.0 - 2.0 * t))
    };
    let birth = if x < 2.0 {
        40.0
    } else if x < 3.6 {
        smooth(40.0, 12.0, (x - 2.0) / 1.6)
    } else {
        smooth(12.0, 9.0, (x - 3.6) / 1.4)
    };
    let death = if x < 1.0 {
        38.0
    } else if x < 2.2 {
        smooth(38.0, 16.0, (x - 1.0) / 1.2)
    } else if x < 3.6 {
        smooth(16.0, 10.0, (x - 2.2) / 1.4)
    } else {
        smooth(10.0, 11.5, (x - 3.6) / 1.4)
    };
    (birth, death)
}

pub const STAGES: [(&str, &str); 5] = [
    ("1. evre: yüksek durağan", "Doğum ve ölüm çok yüksek, nüfus yavaş artar."),
    ("2. evre: erken genişleme", "Sağlık ve beslenme iyileşir, ölüm hızla düşer."),
    ("3. evre: geç genişleme", "Kentleşme, eğitim: doğum da düşmeye başlar."),
    ("4. evre: düşük durağan", "Doğum ve ölüm düşük, nüfus artışı durur."),
    ("5. evre: azalma", "Doğum ölümün altına iner, nüfus yaşlanır, azalır."),
];

pub fn stage_of(x: f32) -> usize {
    (x.clamp(0.0, 4.999) as usize).min(4)
}

/// A stable-population pyramid for stage position `x` (both sexes, %).
pub fn model_pyramid(x: f32) -> [f32; GROUPS] {
    let (b, d) = rates(x);
    // Schematic: growth a bit exaggerated so the shapes read; the high
    // death rates of the early stages are high mortality at all ages,
    // while the late rise of the death rate comes from ageing, not from
    // mortality (so it does not thin the young bars).
    let r = 1.5 * (b - d) / 1000.0;
    let mu = if x < 3.6 { ((d - 10.0) / 1000.0 * 1.3).max(0.0) } else { 0.0 };
    let mut out = [0.0; GROUPS];
    for (k, v) in out.iter_mut().enumerate() {
        let a = 5.0 * k as f32 + 2.5;
        let survive = (-mu * a - 0.0002 * ((0.085 * a).exp() - 1.0) / 0.085).exp();
        *v = survive * (-r * a).exp();
    }
    let total: f32 = out.iter().sum();
    for v in &mut out {
        *v *= 100.0 / total;
    }
    out
}

const COLOR_PANEL_BG: [f32; 4] = [0.12, 0.13, 0.17, 0.96];
const COLOR_HEADER: [f32; 4] = [0.18, 0.19, 0.24, 1.0];
const COLOR_FIELD: [f32; 4] = [0.06, 0.07, 0.09, 1.0];
const COLOR_TEXT: [f32; 4] = [0.95, 0.95, 0.97, 1.0];
const COLOR_TEXT_DIM: [f32; 4] = [0.95, 0.95, 0.97, 0.55];
const COLOR_TEXT_OFF: [f32; 4] = [0.95, 0.95, 0.97, 0.3];
const COLOR_LINE: [f32; 4] = [0.85, 0.87, 0.92, 1.0];
const COLOR_GRID: [f32; 4] = [0.85, 0.87, 0.92, 0.14];
const COLOR_MEN: [f32; 4] = [0.35, 0.62, 1.0, 0.85];
const COLOR_WOMEN: [f32; 4] = [0.98, 0.45, 0.60, 0.85];
const COLOR_BIRTH: [f32; 4] = [0.45, 0.85, 0.55, 1.0];
const COLOR_DEATH: [f32; 4] = [0.98, 0.40, 0.35, 1.0];
const COLOR_POP: [f32; 4] = [0.98, 0.75, 0.25, 1.0];
const COLOR_GROWTH: [f32; 4] = [0.45, 0.85, 0.55, 0.18];
const COLOR_TYPE: [f32; 4] = [0.98, 0.62, 0.25, 1.0];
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
    Pyramid,
    Transition,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum PopulationPress {
    Move,
    Close,
    Slider,
    /// Finger on a pyramid bar, editing it.
    Drag,
    Stamp,
    Other,
}

pub struct Population {
    pub position: Vec2,
    mode: Mode,
    preset: usize,
    men: [f32; GROUPS],
    women: [f32; GROUPS],
    edited: bool,
    edit: bool,
    /// Stage position 0..5.
    stage_x: f32,
    /// Bar scale (% for the half width) held while a finger edits.
    frozen: Option<f32>,
}

impl Population {
    pub fn new(screen_size: Vec2) -> Self {
        let (men, women) = split(&presets()[1].1);
        let mut p = Self { position: Vec2::ZERO, mode: Mode::Pyramid, preset: 1, men, women, edited: false, edit: false, stage_x: 2.5, frozen: None };
        let size = Vec2::new(p.panel_width(), p.panel_height());
        p.position = Vec2::new((screen_size.x - size.x) / 2.0, ((screen_size.y - 120.0 - size.y) / 2.0).max(12.0));
        p
    }

    pub fn mode_name(&self) -> String {
        match self.mode {
            Mode::Pyramid => format!("{} nüfus piramidi", presets()[self.preset].0),
            Mode::Transition => "Demografik dönüşüm".into(),
        }
    }

    fn load(&mut self, k: usize) {
        self.preset = k;
        (self.men, self.women) = split(&presets()[k].1);
        self.edited = false;
    }

    // --- Layout ----------------------------------------------------------

    fn slot_heights() -> [f32; 6] {
        let presets = 3.0 * BTN_H + 2.0 * GAP;
        [BTN_H, presets, BTN_H, VIEW_H - presets - 4.0 * BTN_H - 5.0 * GAP, BTN_H, BTN_H]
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

    fn slider_track(&self) -> (f32, f32, f32) {
        let (pos, size) = self.slot_rect(2);
        (pos.x + LABEL_W, pos.x + size.x - 20.0, pos.y + size.y / 2.0)
    }

    fn option_rect(&self) -> (Vec2, Vec2) {
        self.half(4, 0)
    }

    fn reset_rect(&self) -> (Vec2, Vec2) {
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

    pub fn press_at(&mut self, p: Vec2) -> PopulationPress {
        if rect_contains(self.close_rect(), p) {
            return PopulationPress::Close;
        }
        if rect_contains(self.header_rect(), p) {
            return PopulationPress::Move;
        }
        if rect_contains(self.stamp_rect(), p) {
            return PopulationPress::Stamp;
        }
        for (k, mode) in [Mode::Pyramid, Mode::Transition].into_iter().enumerate() {
            if rect_contains(self.mode_rect(k), p) {
                self.mode = mode;
                return PopulationPress::Other;
            }
        }
        if let Some(k) = (0..presets().len()).find(|&k| rect_contains(self.preset_rect(k), p)) {
            self.load(k);
            self.mode = Mode::Pyramid;
            return PopulationPress::Other;
        }
        if rect_contains(self.slot_rect(2), p) && self.mode == Mode::Transition {
            self.set_slider(p.x);
            return PopulationPress::Slider;
        }
        if self.mode == Mode::Pyramid {
            if rect_contains(self.option_rect(), p) {
                self.edit = !self.edit;
                return PopulationPress::Other;
            }
            if rect_contains(self.reset_rect(), p) {
                self.load(self.preset);
                return PopulationPress::Other;
            }
            if self.edit && rect_contains(pyramid_frame(self.view_rect()).area(), p) {
                self.frozen = Some(self.scale());
                self.drag(p);
                return PopulationPress::Drag;
            }
        }
        PopulationPress::Other
    }

    pub fn set_slider(&mut self, x: f32) {
        let (x0, x1, _) = self.slider_track();
        self.stage_x = (((x - x0) / (x1 - x0)).clamp(0.0, 1.0) * 50.0).round() / 10.0;
    }

    pub fn drag(&mut self, p: Vec2) {
        if !self.edit {
            return;
        }
        let f = pyramid_frame(self.view_rect());
        let scale = self.frozen.unwrap_or_else(|| self.scale());
        let k = (((f.bottom - p.y) / f.row).floor() as i32).clamp(0, GROUPS as i32 - 1) as usize;
        let dx = (p.x - f.cx).abs() - f.gap;
        let v = ((dx / f.half_w).clamp(0.0, 1.0) * scale * 10.0).round() / 10.0;
        if p.x < f.cx {
            self.men[k] = v;
        } else {
            self.women[k] = v;
        }
        self.edited = true;
    }

    pub fn release(&mut self) {
        self.frozen = None;
    }

    /// % shown by a full half-width bar: the next even number above the
    /// widest bar.
    fn scale(&self) -> f32 {
        scale_for(self.men.iter().chain(self.women.iter()).copied().fold(0.0, f32::max))
    }

    // --- Scenes ----------------------------------------------------------

    fn scene(&self, rect: (Vec2, Vec2)) -> Vec<Mark> {
        match self.mode {
            Mode::Pyramid => self.pyramid_scene(rect),
            Mode::Transition => self.transition_scene(rect),
        }
    }

    fn pyramid_scene(&self, rect: (Vec2, Vec2)) -> Vec<Mark> {
        let mut m = Vec::new();
        let f = pyramid_frame(rect);
        let scale = self.frozen.unwrap_or_else(|| self.scale());
        let name = if self.edited { format!("{} (düzenlendi)", presets()[self.preset].0) } else { presets()[self.preset].0.to_string() };
        m.push(Mark::text(name, Vec2::new(f.cx, rect.0.y + 10.0), 18.0, inked(COLOR_TEXT), Anchor::Center));
        draw_pyramid(&mut m, &f, &self.men, &self.women, scale, true);
        // Age bands with their shares.
        let fig = figures(&self.men, &self.women);
        for (from, to, label, share) in [(0usize, 3usize, "0-14", fig.young), (3, 13, "15-64", fig.working), (13, GROUPS, "65+", fig.old)] {
            let (y0, y1) = (f.bottom - f.row * to as f32, f.bottom - f.row * from as f32);
            let x = f.cx + f.gap + f.half_w + 20.0;
            m.push(Mark::line(vec![Vec2::new(x, y0 + 2.0), Vec2::new(x + 6.0, y0 + 2.0), Vec2::new(x + 6.0, y1 - 2.0), Vec2::new(x, y1 - 2.0)], 1.4, inked(COLOR_TEXT_DIM)));
            m.push(Mark::text(label, Vec2::new(x + 14.0, (y0 + y1) / 2.0 - 18.0), 13.0, inked(COLOR_TEXT_DIM), Anchor::Left));
            m.push(Mark::text(format!("%{}", num(share, 1)), Vec2::new(x + 14.0, (y0 + y1) / 2.0 + 0.0), 14.0, inked(COLOR_TEXT), Anchor::Left));
        }
        m
    }

    fn transition_scene(&self, rect: (Vec2, Vec2)) -> Vec<Mark> {
        let mut m = Vec::new();
        let left = rect.0.x + 60.0;
        let right = rect.0.x + rect.1.x * 0.6;
        let top = rect.0.y + 86.0;
        let bottom = rect.0.y + rect.1.y - 60.0;
        let x_of = |x: f32| left + (right - left) * x / 5.0;
        let y_of = |v: f32| bottom - (bottom - top) * v / 50.0;
        m.push(Mark::text("Demografik dönüşüm", Vec2::new((left + right) / 2.0, rect.0.y + 10.0), 18.0, inked(COLOR_TEXT), Anchor::Center));
        // Natural increase shaded between the curves.
        let n = 100;
        let sample = |i: usize| 5.0 * i as f32 / n as f32;
        for i in 0..n {
            let (x0, x1) = (sample(i), sample(i + 1));
            let ((b0, d0), (b1, d1)) = (rates(x0), rates(x1));
            let (p0, p1, q1, q0) = (Vec2::new(x_of(x0), y_of(b0)), Vec2::new(x_of(x1), y_of(b1)), Vec2::new(x_of(x1), y_of(d1)), Vec2::new(x_of(x0), y_of(d0)));
            m.push(Mark::Tri { a: p0, b: p1, c: q1, style: screen(COLOR_GROWTH) });
            m.push(Mark::Tri { a: p0, b: q1, c: q0, style: screen(COLOR_GROWTH) });
        }
        for v in [0.0f32, 10.0, 20.0, 30.0, 40.0, 50.0] {
            m.push(Mark::line(vec![Vec2::new(left, y_of(v)), Vec2::new(right, y_of(v))], 1.0, screen(COLOR_GRID)));
            m.push(Mark::text(num(v, 0), Vec2::new(left - 8.0, y_of(v) - 7.0), 12.0, inked(COLOR_TEXT_DIM), Anchor::Right));
        }
        m.push(Mark::text("‰", Vec2::new(left - 8.0, top - 28.0), 13.0, screen(COLOR_TEXT_DIM), Anchor::Right));
        m.push(Mark::line(vec![Vec2::new(left, top - 8.0), Vec2::new(left, bottom), Vec2::new(right, bottom)], 1.6, inked(COLOR_LINE)));
        for s in 0..5 {
            if s > 0 {
                m.push(Mark::dashed(vec![Vec2::new(x_of(s as f32), top - 8.0), Vec2::new(x_of(s as f32), bottom)], 1.0, inked(COLOR_TEXT_DIM)));
            }
            m.push(Mark::text(format!("{}", s + 1), Vec2::new(x_of(s as f32 + 0.5), bottom + 8.0), 15.0, inked(COLOR_TEXT), Anchor::Center));
        }
        m.push(Mark::text("evre", Vec2::new(right, bottom + 30.0), 12.0, inked(COLOR_TEXT_DIM), Anchor::Right));
        let curve = |f: &dyn Fn(f32) -> f32| -> Vec<Vec2> { (0..=n).map(|i| Vec2::new(x_of(sample(i)), y_of(f(sample(i))))).collect() };
        m.push(Mark::line(curve(&|x| rates(x).0), 2.6, inked(COLOR_BIRTH)));
        m.push(Mark::line(curve(&|x| rates(x).1), 2.6, inked(COLOR_DEATH)));
        // Population (relative), integral of the natural increase.
        let mut pop = vec![1.0f32];
        for i in 0..n {
            let (b, d) = rates(sample(i));
            let last = *pop.last().unwrap();
            pop.push(last * (1.0 + (b - d) / 1000.0 * 6.0));
        }
        let (pmin, pmax) = pop.iter().fold((f32::INFINITY, 0.0f32), |(a, b), &v| (a.min(v), b.max(v)));
        let pop_pts: Vec<Vec2> = pop.iter().enumerate().map(|(i, v)| Vec2::new(x_of(sample(i)), y_of(4.0 + 40.0 * (v - pmin) / (pmax - pmin)))).collect();
        m.push(Mark::dashed(pop_pts, 2.0, inked(COLOR_POP)));
        // Legend.
        let ly = rect.0.y + 42.0;
        for (k, (s, color)) in [("Doğum hızı", COLOR_BIRTH), ("Ölüm hızı", COLOR_DEATH), ("Nüfus", COLOR_POP)].iter().enumerate() {
            let x = left + k as f32 * 130.0;
            m.push(Mark::line(vec![Vec2::new(x, ly + 7.0), Vec2::new(x + 22.0, ly + 7.0)], 2.4, screen(*color)));
            m.push(Mark::text(*s, Vec2::new(x + 28.0, ly), 12.0, screen(*color), Anchor::Left));
        }
        // Names on the curves themselves (the stamp is one color).
        m.push(Mark::text("doğum", Vec2::new(x_of(0.5), y_of(40.0) - 20.0), 13.0, inked(COLOR_BIRTH), Anchor::Center));
        m.push(Mark::text("ölüm", Vec2::new(x_of(0.5), y_of(38.0) + 6.0), 13.0, inked(COLOR_DEATH), Anchor::Center));
        m.push(Mark::text("nüfus", Vec2::new(x_of(4.75), y_of(46.0) - 18.0), 13.0, inked(COLOR_POP), Anchor::Center));
        // Where we are.
        let x = x_of(self.stage_x);
        let (b, d) = rates(self.stage_x);
        m.push(Mark::line(vec![Vec2::new(x, top - 8.0), Vec2::new(x, bottom)], 2.0, inked(COLOR_TYPE)));
        m.push(Mark::Dot { c: Vec2::new(x, y_of(b)), r: 5.0, style: inked(COLOR_BIRTH), filled: true });
        m.push(Mark::Dot { c: Vec2::new(x, y_of(d)), r: 5.0, style: inked(COLOR_DEATH), filled: true });
        // The stage's pyramid.
        let total = model_pyramid(self.stage_x);
        let (men, women) = (total.map(|v| v / 2.0), total.map(|v| v / 2.0));
        let pr = (Vec2::new(rect.0.x + rect.1.x * 0.63, rect.0.y + 40.0), Vec2::new(rect.1.x * 0.37, rect.1.y - 70.0));
        let f = PyramidFrame::new(pr, 30.0, false);
        let mx = men.iter().copied().fold(0.0, f32::max);
        draw_pyramid(&mut m, &f, &men, &women, scale_for(mx), false);
        m.push(Mark::text(STAGES[stage_of(self.stage_x)].0, Vec2::new(f.cx, rect.0.y + 10.0), 14.0, inked(COLOR_TYPE), Anchor::Center));
        m
    }

    pub fn stamp_lines(&self, screen_size: Vec2, ink: [f32; 4]) -> Vec<InkLine> {
        let size = Vec2::new(STAMP_W.min(screen_size.x - 160.0), STAMP_H.min(screen_size.y - 240.0));
        let top_left = Vec2::new((screen_size.x - size.x) / 2.0, ((screen_size.y - 130.0 - size.y) / 2.0).max(20.0));
        marks::to_ink(&self.scene((top_left, size)), ink)
    }

    // --- Drawing ---------------------------------------------------------

    fn result_lines(&self) -> Vec<(String, [f32; 4])> {
        match self.mode {
            Mode::Pyramid => {
                let f = figures(&self.men, &self.women);
                vec![
                    (pyramid_type(&self.men, &self.women).to_string(), COLOR_TYPE),
                    (format!("Genç (0-14) %{} · yaşlı (65+) %{}", num(f.young, 1), num(f.old, 1)), COLOR_TEXT),
                    (format!("Çalışma çağı (15-64) %{}", num(f.working, 1)), COLOR_TEXT),
                    (format!("Bağımlılık oranı: {} (100 çalışana)", num(f.dependency, 0)), COLOR_TEXT),
                    (format!("Ortanca yaş ≈ {}", num(f.median_age, 0)), COLOR_TEXT),
                    (if self.edited { "Değerler düzenlendi.".into() } else { "Yaklaşık değerler.".into() }, COLOR_TEXT_DIM),
                    (if self.edit { "Çubuğu parmakla uzatın ya da kısaltın.".into() } else { "Düzenlemek için alttaki düğmeye dokunun.".into() }, COLOR_TEXT_DIM),
                ]
            }
            Mode::Transition => {
                let (b, d) = rates(self.stage_x);
                let st = STAGES[stage_of(self.stage_x)];
                vec![
                    (st.0.to_string(), COLOR_TYPE),
                    (st.1.to_string(), COLOR_TEXT_DIM),
                    (format!("Doğum hızı ‰{} · ölüm hızı ‰{}", num(b, 0), num(d, 0)), COLOR_TEXT),
                    (format!("Doğal artış ‰{} (%{})", num(b - d, 1), num((b - d) / 10.0, 2)), if b >= d { COLOR_BIRTH } else { COLOR_DEATH }),
                    ("Sağdaki şematik piramit bu hızlardan üretildi.".into(), COLOR_TEXT_DIM),
                    ("Türkiye bugün 3. evreden 4. evreye".into(), COLOR_TEXT_DIM),
                    ("geçmektedir; Japonya 5. evrededir.".into(), COLOR_TEXT_DIM),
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
        font_atlas.push_text("Nüfus", header_pos + Vec2::new(PADDING, 10.0), 16.0, COLOR_TEXT, gv, gi);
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

        for (k, (mode, name)) in [(Mode::Pyramid, "Nüfus piramidi"), (Mode::Transition, "Demografik dönüşüm")].into_iter().enumerate() {
            button(self.mode_rect(k), name, if mode == self.mode { COLOR_KEY_ACTIVE } else { COLOR_KEY_IDLE }, font_atlas, v, i, gv, gi);
        }
        for (k, (name, _)) in presets().iter().enumerate() {
            let active = self.mode == Mode::Pyramid && k == self.preset;
            button(self.preset_rect(k), name, if active { COLOR_KEY_ACTIVE } else { COLOR_KEY_IDLE }, font_atlas, v, i, gv, gi);
        }
        let (pos, size) = self.slot_rect(2);
        push_rect(pos, size, COLOR_FIELD, v, i);
        let used = self.mode == Mode::Transition;
        font_atlas.push_text(&format!("Evre {}", stage_of(self.stage_x) + 1), pos + Vec2::new(12.0, 14.0), 16.0, if used { COLOR_TEXT } else { COLOR_TEXT_OFF }, gv, gi);
        let (x0, x1, y) = self.slider_track();
        let x = x0 + (x1 - x0) * self.stage_x / 5.0;
        push_line(Vec2::new(x0, y), Vec2::new(x1, y), 4.0, COLOR_KEY_IDLE, v, i);
        push_line(Vec2::new(x0, y), Vec2::new(x, y), 4.0, if used { COLOR_SLIDER } else { COLOR_KEY_IDLE }, v, i);
        for s in 1..5 {
            let tx = x0 + (x1 - x0) * s as f32 / 5.0;
            push_line(Vec2::new(tx, y - 9.0), Vec2::new(tx, y + 9.0), 2.0, COLOR_TEXT_DIM, v, i);
        }
        push_circle(Vec2::new(x, y), 11.0, if used { COLOR_TEXT } else { COLOR_TEXT_OFF }, 20, v, i);
        let (rpos, rsize) = self.slot_rect(3);
        push_rect(rpos, rsize, COLOR_FIELD, v, i);
        for (k, (line, color)) in self.result_lines().iter().enumerate() {
            let mut h = 15.0;
            while font_atlas.measure(line, h) > rsize.x - 24.0 && h > 11.0 {
                h -= 0.5;
            }
            push_rich(font_atlas, line, rpos + Vec2::new(12.0, 10.0 + k as f32 * 25.0), h, *color, Anchor::Left, gv, gi);
        }
        if self.mode == Mode::Pyramid {
            button(self.option_rect(), if self.edit { "Düzenle: açık" } else { "Düzenle: kapalı" }, if self.edit { COLOR_KEY_ACTIVE } else { COLOR_KEY_IDLE }, font_atlas, v, i, gv, gi);
            button(self.reset_rect(), "Değerleri sıfırla", COLOR_KEY_IDLE, font_atlas, v, i, gv, gi);
        }
        button(self.stamp_rect(), "Tahtaya bas", COLOR_KEY_STAMP, font_atlas, v, i, gv, gi);
    }
}

fn scale_for(max_share: f32) -> f32 {
    ((max_share / 2.0).ceil() * 2.0).max(2.0)
}

/// Geometry of a drawn pyramid.
struct PyramidFrame {
    cx: f32,
    /// Half gap for the age labels in the middle.
    gap: f32,
    half_w: f32,
    bottom: f32,
    row: f32,
    top: f32,
    labels: bool,
}

impl PyramidFrame {
    fn new(rect: (Vec2, Vec2), gap: f32, labels: bool) -> Self {
        let top = rect.0.y + 34.0;
        let bottom = rect.0.y + rect.1.y - 44.0;
        Self { cx: rect.0.x + rect.1.x / 2.0, gap, half_w: rect.1.x / 2.0 - gap - 8.0, bottom, row: (bottom - top) / GROUPS as f32, top, labels }
    }

    fn area(&self) -> (Vec2, Vec2) {
        (Vec2::new(self.cx - self.gap - self.half_w, self.top), Vec2::new(2.0 * (self.gap + self.half_w), self.bottom - self.top))
    }
}

/// The big pyramid of the pyramid mode, leaving room right for the bands.
fn pyramid_frame(rect: (Vec2, Vec2)) -> PyramidFrame {
    PyramidFrame::new((rect.0 + Vec2::new(10.0, 10.0), Vec2::new(rect.1.x - 120.0, rect.1.y - 10.0)), 30.0, true)
}

fn draw_pyramid(m: &mut Vec<Mark>, f: &PyramidFrame, men: &[f32; GROUPS], women: &[f32; GROUPS], scale: f32, big: bool) {
    let w_of = |v: f32| f.half_w * (v / scale).clamp(0.0, 1.0);
    for k in 0..GROUPS {
        let (y1, y0) = (f.bottom - f.row * k as f32, f.bottom - f.row * (k + 1) as f32 + 1.0);
        for (v, sign, color) in [(men[k], -1.0f32, COLOR_MEN), (women[k], 1.0, COLOR_WOMEN)] {
            let x0 = f.cx + sign * f.gap;
            let x1 = x0 + sign * w_of(v);
            if (x1 - x0).abs() < 0.5 {
                continue;
            }
            let (a, b) = (Vec2::new(x0.min(x1), y0), Vec2::new(x0.max(x1), y1));
            m.push(Mark::Tri { a, b: Vec2::new(b.x, a.y), c: b, style: screen(color) });
            m.push(Mark::Tri { a, b, c: Vec2::new(a.x, b.y), style: screen(color) });
            m.push(Mark::line(vec![Vec2::new(x0, y0), Vec2::new(x1, y0), Vec2::new(x1, y1), Vec2::new(x0, y1)], 1.2, inked(color)));
        }
        if f.labels && (big || k % 3 == 0) {
            m.push(Mark::text(group_label(k), Vec2::new(f.cx, y0 + (f.row - 11.0) / 2.0 - 1.0), 11.0, inked(COLOR_TEXT_DIM), Anchor::Center));
        }
    }
    // % axis both ways.
    let step = if scale > 8.0 { 4.0 } else { 2.0 };
    let mut t = 0.0;
    while t <= scale + 1e-3 {
        for sign in [-1.0f32, 1.0] {
            let x = f.cx + sign * (f.gap + w_of(t));
            m.push(Mark::line(vec![Vec2::new(x, f.bottom), Vec2::new(x, f.bottom + 5.0)], 1.2, inked(COLOR_LINE)));
            m.push(Mark::line(vec![Vec2::new(x, f.top), Vec2::new(x, f.bottom)], 1.0, screen(COLOR_GRID)));
            if big || t == scale {
                m.push(Mark::text(num(t, 0), Vec2::new(x, f.bottom + 8.0), 11.0, inked(COLOR_TEXT_DIM), Anchor::Center));
            }
        }
        t += step;
    }
    for sign in [-1.0f32, 1.0] {
        let x0 = f.cx + sign * f.gap;
        m.push(Mark::line(vec![Vec2::new(x0, f.top), Vec2::new(x0, f.bottom), Vec2::new(x0 + sign * f.half_w, f.bottom)], 1.4, inked(COLOR_LINE)));
    }
    m.push(Mark::text("Erkek %", Vec2::new(f.cx - f.gap - f.half_w / 2.0, f.bottom + 26.0), 13.0, inked(COLOR_MEN), Anchor::Center));
    m.push(Mark::text("Kadın %", Vec2::new(f.cx + f.gap + f.half_w / 2.0, f.bottom + 26.0), 13.0, inked(COLOR_WOMEN), Anchor::Center));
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
    fn examples_and_figures() {
        let ps = presets();
        for (name, v) in &ps {
            let s: f32 = v.iter().sum();
            assert!((s - 100.0).abs() < 2.5, "{name}: {s}");
        }
        let kind = |k: usize| {
            let (m, w) = split(&ps[k].1);
            pyramid_type(&m, &w)
        };
        assert_eq!(kind(0), "Genişleyen piramit (genç nüfus)");
        assert_eq!(kind(1), "Geçiş: taban daralmaya başlamış");
        assert_eq!(kind(2), "Genişleyen piramit (genç nüfus)");
        assert_eq!(kind(4), "Daralan piramit (yaşlı nüfus)");
        assert_eq!(kind(5), "Daralan piramit (yaşlı nüfus)");
        let (m, w) = split(&ps[1].1);
        let f = figures(&m, &w);
        assert!((f.young - 21.4).abs() < 0.2 && (f.old - 10.2).abs() < 0.2, "{f:?}");
        assert!(f.median_age > 30.0 && f.median_age < 37.0, "{f:?}");
        let (m, w) = split(&ps[2].1);
        assert!(figures(&m, &w).median_age < 18.0);
        assert!(figures(&m, &w).dependency > 90.0);
        assert_eq!(group_label(0), "0-4");
        assert_eq!(group_label(17), "85+");
    }

    #[test]
    fn transition_model() {
        // Stage 1: both high, nearly equal; stage 2: the biggest gap;
        // stage 5: deaths above births.
        let (b1, d1) = rates(0.5);
        assert!(b1 > 35.0 && (b1 - d1).abs() < 5.0);
        let (b2, d2) = rates(2.0);
        assert!(b2 - d2 > 20.0);
        let (b5, d5) = rates(4.8);
        assert!(d5 > b5);
        // The generated pyramids: wide base early, narrow base late.
        let early = model_pyramid(2.0);
        let late = model_pyramid(4.9);
        assert!(early[0] > 2.0 * early[8]);
        assert!(late[0] < late[6]);
        assert_eq!(stage_of(0.0), 0);
        assert_eq!(stage_of(5.0), 4);
    }

    #[test]
    fn panel_editing_and_stamps() {
        let mut p = Population::new(SCREEN);
        assert!(p.position.x >= 0.0 && p.position.x + p.panel_width() <= SCREEN.x);
        assert!(p.position.y + p.panel_height() <= SCREEN.y - 75.0);
        assert!(Population::slot_heights()[3] > 170.0);
        let c = |r: (Vec2, Vec2)| r.0 + r.1 / 2.0;
        let f = pyramid_frame(p.view_rect());
        let on_bar = Vec2::new(f.cx + f.gap + f.half_w * 0.5, f.bottom - f.row * 0.5);
        assert_eq!(p.press_at(on_bar), PopulationPress::Other);
        p.press_at(c(p.option_rect()));
        assert_eq!(p.press_at(on_bar), PopulationPress::Drag);
        assert!((p.women[0] - p.frozen.unwrap() * 0.5).abs() < 0.11);
        assert!(p.edited);
        p.release();
        p.press_at(c(p.reset_rect()));
        assert!(!p.edited);
        // Stage slider only in the transition mode.
        let (x0, x1, y) = p.slider_track();
        assert_eq!(p.press_at(Vec2::new(x1, y)), PopulationPress::Other);
        p.press_at(c(p.mode_rect(1)));
        assert_eq!(p.press_at(Vec2::new(x0 + (x1 - x0) * 0.42, y)), PopulationPress::Slider);
        assert!((p.stage_x - 2.1).abs() < 1e-4);
        for mode in [Mode::Pyramid, Mode::Transition] {
            p.mode = mode;
            for k in 0..presets().len() {
                p.load(k);
                p.stage_x = k as f32 * 0.99;
                let marks = p.scene((Vec2::new(510.0, 200.0), Vec2::new(STAMP_W, STAMP_H)));
                assert_eq!(marks::missing_glyphs(&marks), vec![], "{}", p.mode_name());
                let lines = p.stamp_lines(SCREEN, [1.0; 4]);
                assert!(lines.len() > 20);
                for l in &lines {
                    for q in &l.points {
                        assert!(q.x >= 0.0 && q.x <= SCREEN.x && q.y >= 0.0 && q.y <= SCREEN.y - 70.0, "{}: {q:?}", p.mode_name());
                    }
                }
                assert_eq!(p.result_lines().len(), 7);
            }
        }
    }
}
