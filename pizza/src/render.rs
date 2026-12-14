//! Ekranlar: menü, bölünmüş tezgahlar (sol P1 | sağ P2), geri sayım ve süre sonu.
//!
//! Her şey 1920×1080'lik sanal düzlemde çizilir. Her oyuncunun yarısı (960 px)
//! dikeyde üçe ayrılır:
//!
//! | Bölge | y | İçerik |
//! |---|---|---|
//! | Üst bar (%15) | 0–162 | puan + seri, müşteri sipariş balonu; ortada ortak süre |
//! | Tezgah (%60) | 162–810 | hazırlanan kesir, pizza (daire) ya da iksir (dereceli kap) |
//! | Araçlar (%25) | 810–1080 | 2'ye/3'e/4'e/6'ya/8'e böl, TEMİZLE, SERVİS ET!; ortada MENÜ |
//!
//! Dokunulan dilimi bulma ([`tray_hit`]) de buradadır, çünkü çizimle aynı
//! geometriyi kullanmalıdır.

use std::f32::consts::TAU;

use crate::canvas::{hex, hexa, mix, v2, Align, Canvas, V2};
use crate::fractions::{Expr, Frac};
use crate::game::{Game, Player, State, Tray, CHEF_STREAK, COUNTDOWN, LOCK, OVER_LOCK, P_COLORS, P_NAMES, SERVE_ANIM};
use crate::orders::{Difficulty, DENOMS};

pub const W: f32 = 1920.0;
pub const H: f32 = 1080.0;
pub const HALF_W: f32 = 960.0;
pub const TOP_H: f32 = 162.0;
pub const BOT_Y: f32 = 810.0;
/// Bir oyuncunun araç panelinin genişliği.
const TOOLS_W: f32 = 820.0;
const MID_CY: f32 = 486.0;
const BOARD: u32 = 0x1E293B;
const INK: u32 = 0x0B1120;
const WHITE: u32 = 0xFFFFFF;
const YELLOW: u32 = 0xFACC15;
const GREEN: u32 = 0x7CFF6B;
const RED: u32 = 0xEF4444;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Theme {
    Pizza,
    Iksir,
}

impl Theme {
    pub fn word(self) -> &'static str {
        match self {
            Theme::Pizza => "PİZZA",
            Theme::Iksir => "İKSİR",
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Rect {
    pub const fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self { x, y, w, h }
    }
    pub fn contains(&self, p: V2) -> bool {
        p.x >= self.x && p.x <= self.x + self.w && p.y >= self.y && p.y <= self.y + self.h
    }
    pub fn cx(&self) -> f32 {
        self.x + self.w / 2.0
    }
    pub fn cy(&self) -> f32 {
        self.y + self.h / 2.0
    }
}

pub struct Buttons {
    pub modes: [Rect; 3],
    pub theme: Rect,
    pub duration: Rect,
    pub mute: Rect,
    pub quit: Rect,
    pub menu: Rect,
    pub again: Rect,
    pub to_menu: Rect,
}

impl Buttons {
    pub const fn get() -> Self {
        Self {
            modes: [Rect::new(180.0, 400.0, 480.0, 300.0), Rect::new(720.0, 400.0, 480.0, 300.0), Rect::new(1260.0, 400.0, 480.0, 300.0)],
            theme: Rect::new(285.0, H - 112.0, 400.0, 84.0),
            duration: Rect::new(715.0, H - 112.0, 340.0, 84.0),
            mute: Rect::new(1085.0, H - 112.0, 280.0, 84.0),
            quit: Rect::new(1395.0, H - 112.0, 240.0, 84.0),
            menu: Rect::new(874.0, 950.0, 172.0, 110.0),
            again: Rect::new(W / 2.0 - 520.0, H - 150.0, 500.0, 120.0),
            to_menu: Rect::new(W / 2.0 + 20.0, H - 150.0, 500.0, 120.0),
        }
    }
    /// Araç panelinin sol kenarı: paneller dış kenarlara yaslanır, ortada
    /// MENÜ düğmesine yer kalır.
    fn tools_x(p: usize) -> f32 {
        if p == 0 { 20.0 } else { W - 20.0 - TOOLS_W }
    }
    /// `i`. bölme düğmesi (`DENOMS[i]`).
    pub fn divide(p: usize, i: usize) -> Rect {
        Rect::new(Self::tools_x(p) + i as f32 * 166.0, 824.0, 156.0, 102.0)
    }
    pub fn clear(p: usize) -> Rect {
        Rect::new(Self::tools_x(p), 940.0, 250.0, 124.0)
    }
    pub fn serve(p: usize) -> Rect {
        Rect::new(Self::tools_x(p) + 262.0, 940.0, TOOLS_W - 262.0, 124.0)
    }
}

/// Bölme düğmesindeki ek: 2'ye, 3'e, 4'e, 6'ya, 8'e.
pub fn dative(d: u32) -> &'static str {
    match d {
        2 => "ye",
        6 | 9 => "ya",
        _ => "e",
    }
}

// ───────────────────────── tepsi geometrisi ─────────────────────────

/// Tepsilerin merkezi ve yarıçapı (`n` = 1 ya da 2).
pub fn tray_layout(p: usize, n: usize) -> Vec<(V2, f32)> {
    let ox = p as f32 * HALF_W;
    if n <= 1 {
        vec![(v2(ox + 595.0, MID_CY), 270.0)]
    } else {
        vec![(v2(ox + 410.0, MID_CY), 155.0), (v2(ox + 770.0, MID_CY), 155.0)]
    }
}

/// İksir kabının gövdesi: (x, üst, genişlik, yükseklik).
/// Kap tezgahın yüksekliğini kullanır; iki kap yan yana gelince daralır.
pub fn flask_rect(c: V2, r: f32) -> (f32, f32, f32, f32) {
    let (w, h) = ((r * 1.15).min(280.0), 470.0);
    (c.x - w / 2.0, c.y - h / 2.0 + 30.0, w, h)
}

/// Dokunulan tepsi ve dilim. `drag` iken (parmak sürüklenirken) tepsinin
/// biraz dışı da en yakın dilime sayılır.
pub fn tray_hit(theme: Theme, p: usize, n: usize, d: u32, pos: V2, drag: bool) -> Option<(usize, usize)> {
    let d = d.max(1) as usize;
    let mut best: Option<(f32, usize, usize)> = None;
    for (ti, (c, r)) in tray_layout(p, n).into_iter().enumerate() {
        let hit = match theme {
            Theme::Pizza => {
                let dist = pos.dist(c) / r;
                let limit = if drag { 1.5 } else { 1.12 };
                (dist <= limit).then(|| {
                    let a = (pos.x - c.x).atan2(-(pos.y - c.y)).rem_euclid(TAU);
                    (dist, ((a / (TAU / d as f32)) as usize).min(d - 1))
                })
            }
            Theme::Iksir => {
                let (x, top, w, h) = flask_rect(c, r);
                let (mx, my) = if drag { (110.0, 160.0) } else { (28.0, 24.0) };
                let inside = pos.x >= x - mx && pos.x <= x + w + mx && pos.y >= top - my && pos.y <= top + h + my;
                inside.then(|| {
                    let k = ((top + h - pos.y) / (h / d as f32)).floor().clamp(0.0, d as f32 - 1.0) as usize;
                    ((pos.x - c.x).abs() / r, k)
                })
            }
        };
        if let Some((dist, slot)) = hit {
            if best.is_none_or(|b| dist < b.0) {
                best = Some((dist, ti, slot));
            }
        }
    }
    best.map(|(_, t, s)| (t, s))
}

// ───────────────────────── ana çizim ─────────────────────────

pub fn draw(c: &mut Canvas, g: &Game) {
    match g.state {
        State::Menu => draw_menu(c, g),
        _ => {
            draw_play(c, g);
            match g.state {
                State::Countdown { t } => draw_countdown(c, t),
                State::TimeUp { t } => draw_over(c, g, t),
                _ => {}
            }
        }
    }
}

fn draw_background(c: &mut Canvas) {
    c.background("zemin", |c| {
        c.clear(hex(BOARD));
        for p in 0..2 {
            let ox = p as f32 * HALF_W;
            let (body, _) = P_COLORS[p];
            // üst bar
            c.vgrad(ox, 0.0, HALF_W, TOP_H, 0.0, mix(hex(0x0F172A), hex(body), 0.28), hex(0x0F172A));
            c.rect(ox, TOP_H - 6.0, HALF_W, 6.0, hex(body));
            // tezgah: hafif karo deseni
            for i in 0..12 {
                for j in 0..8 {
                    let (x, y) = (ox + i as f32 * 80.0, TOP_H + j as f32 * 81.0);
                    if (i + j) % 2 == 0 {
                        c.rect(x, y, 80.0, 81.0, hexa(0x334155, 0.35));
                    }
                }
            }
            // alt araç paneli
            c.rect(ox, BOT_Y, HALF_W, H - BOT_Y, hex(0x0F172A));
            c.rect(ox, BOT_Y, HALF_W, 5.0, hexa(body, 0.8));
        }
        c.rect(W / 2.0 - 4.0, 0.0, 8.0, H, hex(0x020617));
    });
}

/// Tepsiler kıpırdamıyorsa (ceza sallantısı ya da servis canlandırması yok)
/// durağan sahneye girer.
fn trays_still(pl: &Player) -> bool {
    pl.lock <= 0.0 && pl.served.is_none()
}

/// Durağan sahnenin anahtarı: içindeki her parçanın durumunu kapsamalı.
fn scene_key(g: &Game) -> String {
    let mut k = format!("{:?}", g.theme);
    for (p, pl) in g.players.iter().enumerate() {
        let o = g.order(p);
        k.push_str(&format!(
            "|{p}:{}:{}:{}:{}:{:?}:{}:{}:{}",
            pl.score,
            pl.streak.min(CHEF_STREAK),
            pl.order_no,
            o.expr,
            o.locked_d,
            pl.lock > 0.0,
            g.state == State::Playing,
            trays_still(pl),
        ));
        for t in &pl.trays {
            k.push(':');
            k.push_str(&tray_key(t));
        }
    }
    k
}

fn draw_play(c: &mut Canvas, g: &Game) {
    c.layer(&scene_key(g), |c| {
        draw_background(c);
        for p in 0..2 {
            draw_half_still(c, g, p);
        }
    });
    for p in 0..2 {
        draw_half_live(c, g, p);
    }
    // ortak süre
    let left = g.remaining.ceil().max(0.0) as u32;
    let warn = g.state == State::Playing && left <= 10;
    let pulse = if warn { 0.5 + 0.5 * (g.time * 8.0).sin() } else { 0.0 };
    let (x, y, w, h) = (860.0, 10.0, 200.0, 142.0);
    c.rrect(x, y, w, h, 22.0, mix(hex(0x0F172A), hex(0xB91C1C), pulse * 0.8));
    c.rrect_stroke(x, y, w, h, 22.0, 4.0, hex(if warn { RED } else { YELLOW }));
    c.text_outline(&format!("{left}"), x + w / 2.0, y + 58.0, 76.0, hex(WHITE), hex(INK), Align::Center);
    c.text("saniye", x + w / 2.0, y + 116.0, 26.0, hexa(WHITE, 0.8), Align::Center);
    let b = Buttons::get().menu;
    let armed = g.menu_armed > 0.0;
    c.rrect(b.x, b.y, b.w, b.h, 14.0, if armed { hexa(0xDC2626, 0.95) } else { hexa(0x1E293B, 0.95) });
    c.rrect_stroke(b.x, b.y, b.w, b.h, 14.0, 3.0, hexa(WHITE, 0.6));
    c.text(if armed { "EMİN MİSİN?" } else { "MENÜ" }, b.cx(), b.cy(), if armed { 24.0 } else { 32.0 }, hex(WHITE), Align::Center);
    if g.go_flash > 0.0 {
        let a = (g.go_flash / 0.8).min(1.0);
        let s = 1.0 + (1.0 - a) * 0.4;
        c.text_outline("BAŞLA!", W / 2.0, H / 2.0, 170.0 * s, hexa(YELLOW, a), hexa(INK, a), Align::Center);
    }
}

// ───────────────────────── kesir yazısı ─────────────────────────

/// Üst üste kesir (pay / çizgi / payda); `x` orta. Genişliği döner.
fn frac_width(c: &mut Canvas, f: Frac, px: f32) -> f32 {
    let a = c.text.measure(&f.n.to_string(), px);
    let b = c.text.measure(&f.d.to_string(), px);
    a.max(b) + px * 0.35
}

fn draw_frac(c: &mut Canvas, f: Frac, x: f32, cy: f32, px: f32, col: u32, outline: Option<u32>) -> f32 {
    let w = frac_width(c, f, px);
    let (ny, dy) = (cy - px * 0.6, cy + px * 0.62);
    match outline {
        Some(o) => {
            c.text_outline(&f.n.to_string(), x, ny, px, hex(col), hex(o), Align::Center);
            c.text_outline(&f.d.to_string(), x, dy, px, hex(col), hex(o), Align::Center);
            c.rect(x - w / 2.0 - 2.0, cy - px * 0.06 - 2.0, w + 4.0, px * 0.12 + 4.0, hex(o));
        }
        None => {
            c.text(&f.n.to_string(), x, ny, px, hex(col), Align::Center);
            c.text(&f.d.to_string(), x, dy, px, hex(col), Align::Center);
        }
    }
    c.rect(x - w / 2.0, cy - px * 0.06, w, px * 0.12, hex(col));
    w
}

fn expr_width(c: &mut Canvas, e: &Expr, px: f32) -> f32 {
    let plus = c.text.measure(" + ", px);
    e.0.iter().map(|&f| frac_width(c, f, px)).sum::<f32>() + plus * (e.0.len() as f32 - 1.0).max(0.0)
}

/// Kesir ifadesi (`1/3 + 1/6`) ortası `x`'te.
fn draw_expr(c: &mut Canvas, e: &Expr, x: f32, cy: f32, px: f32, col: u32) {
    let plus = c.text.measure(" + ", px);
    let mut pen = x - expr_width(c, e, px) / 2.0;
    for (i, &f) in e.0.iter().enumerate() {
        if i > 0 {
            c.text("+", pen + plus / 2.0, cy, px, hex(col), Align::Center);
            pen += plus;
        }
        let w = frac_width(c, f, px);
        draw_frac(c, f, pen + w / 2.0, cy, px, col, None);
        pen += w;
    }
}

// ───────────────────────── pizza ─────────────────────────

fn polar(c: V2, r: f32, a: f32) -> V2 {
    v2(c.x + a.sin() * r, c.y - a.cos() * r)
}

fn wedge(cv: &mut Canvas, c: V2, r: f32, a0: f32, a1: f32, col: tiny_skia::Color) {
    let steps = (((a1 - a0) / TAU * 96.0).ceil() as usize).max(3);
    let mut pts = Vec::with_capacity(steps + 2);
    pts.push(c);
    for i in 0..=steps {
        pts.push(polar(c, r, a0 + (a1 - a0) * i as f32 / steps as f32));
    }
    cv.polygon(&pts, col);
}

fn sector(cv: &mut Canvas, c: V2, r: f32, a0: f32, a1: f32, d: u32, col: tiny_skia::Color) {
    if d <= 1 {
        cv.circle(c.x, c.y, r, col);
    } else {
        wedge(cv, c, r, a0, a1, col);
    }
}

/// Pepperoni yerleri (dilim açısına göre, sabit).
fn toppings(d: u32, i: usize) -> Vec<(f32, f32)> {
    let s = TAU / d as f32;
    let a0 = i as f32 * s;
    match d {
        1 => {
            let mut v = vec![(0.0, 0.0)];
            v.extend((0..6).map(|k| (k as f32 * TAU / 6.0 + 0.3, 0.56)));
            v
        }
        2 => vec![(a0 + s * 0.25, 0.6), (a0 + s * 0.5, 0.3), (a0 + s * 0.75, 0.62), (a0 + s * 0.52, 0.72)],
        3 => vec![(a0 + s * 0.3, 0.62), (a0 + s * 0.7, 0.6), (a0 + s * 0.5, 0.34)],
        4 | 6 => vec![(a0 + s * 0.32, 0.64), (a0 + s * 0.62, 0.38)],
        _ => vec![(a0 + s * 0.5, 0.6)],
    }
}

fn draw_pizza(cv: &mut Canvas, tray: &Tray, c: V2, r: f32, p: usize, alpha: f32) {
    let d = tray.d();
    let s = TAU / d as f32;
    let (_, light) = P_COLORS[p];
    // tabak
    cv.circle(c.x + 6.0, c.y + 10.0, r * 1.12, hexa(0x000000, 0.3 * alpha));
    cv.circle(c.x, c.y, r * 1.12, hexa(0xE2E8F0, alpha));
    cv.ring(c.x, c.y, r * 1.12, 5.0, hexa(light, alpha));
    cv.ring(c.x, c.y, r * 1.02, 3.0, hexa(0xCBD5E1, alpha));
    // boş dilimlerin hayaleti
    cv.circle(c.x, c.y, r, hexa(0xF1E3C8, 0.55 * alpha));
    for i in 0..d as usize {
        if !tray.filled[i] {
            continue;
        }
        let (a0, a1) = (i as f32 * s, (i + 1) as f32 * s);
        sector(cv, c, r, a0, a1, d, hexa(0xD97706, alpha));
        sector(cv, c, r * 0.89, a0, a1, d, hexa(0xC2410C, alpha));
        sector(cv, c, r * 0.85, a0, a1, d, hexa(0xFCD34D, alpha));
        for (a, k) in toppings(d, i) {
            let q = polar(c, r * k, a);
            let pr = r * 0.085;
            cv.circle(q.x, q.y, pr, hexa(0xB91C1C, alpha));
            cv.ring(q.x, q.y, pr, 2.5, hexa(0x7F1D1D, alpha));
            cv.circle(q.x - pr * 0.3, q.y - pr * 0.3, pr * 0.25, hexa(0xF87171, alpha));
        }
        // fesleğen
        let q = polar(c, r * 0.45, (i as f32 + 0.15) * s + if d == 1 { 1.0 } else { 0.0 });
        cv.circle(q.x, q.y, r * 0.03, hexa(0x15803D, alpha));
    }
    // dilim çizgileri
    if d > 1 {
        for i in 0..d as usize {
            let q = polar(c, r * 1.02, i as f32 * s);
            cv.line(c.x, c.y, q.x, q.y, (r * 0.026).max(4.0), hexa(INK, alpha));
        }
    }
    cv.ring(c.x, c.y, r, 3.0, hexa(0x92400E, 0.6 * alpha));
}

// ───────────────────────── iksir ─────────────────────────

/// `time` verilirse kabarcıklar da çizilir (durağan sahnede verilmez,
/// kabarcıklar her karede [`flask_bubbles`] ile eklenir).
fn draw_flask(cv: &mut Canvas, tray: &Tray, c: V2, r: f32, p: usize, alpha: f32, time: Option<f32>) {
    let d = tray.d();
    let (x, top, w, h) = flask_rect(c, r);
    let (_, light) = P_COLORS[p];
    let rad = w * 0.16;
    // boyun ve mantar
    let nw = w * 0.42;
    cv.rect(c.x - nw / 2.0, top - 46.0, nw, 50.0, hexa(0xBAE6FD, 0.35 * alpha));
    cv.rrect(c.x - nw / 2.0 - 6.0, top - 66.0, nw + 12.0, 32.0, 6.0, hexa(0xA16207, alpha));
    cv.rrect(x + 8.0, top + 12.0, w, h, rad, hexa(0x000000, 0.3 * alpha));
    cv.rrect(x, top, w, h, rad, hexa(0xE0F2FE, 0.14 * alpha));
    // sıvı
    let k = tray.count() as f32;
    let lh = h * k / d as f32;
    if lh > 0.5 {
        let ly = top + h - lh;
        cv.vgrad(x + 5.0, ly, w - 10.0, lh - 5.0, rad.min(lh / 2.0), hexa(0xC084FC, alpha), hexa(0x7C3AED, alpha));
        if lh > rad * 2.0 {
            cv.rect(x + 5.0, ly, w - 10.0, rad, hexa(0xC084FC, alpha));
        }
        cv.rect(x + 5.0, ly, w - 10.0, 6.0, hexa(0xF5D0FE, alpha));
        if let Some(t) = time {
            flask_bubbles(cv, tray, c, r, alpha, t);
        }
    }
    // dereceler
    for i in 1..d {
        let y = top + h - h * i as f32 / d as f32;
        cv.line(x + 4.0, y, x + w - 4.0, y, 2.0, hexa(WHITE, 0.45 * alpha));
        cv.line(x - 2.0, y, x + w * 0.28, y, 5.0, hexa(WHITE, 0.95 * alpha));
    }
    cv.rrect_stroke(x, top, w, h, rad, 5.0, hexa(WHITE, 0.9 * alpha));
    cv.rrect_stroke(x - 6.0, top - 6.0, w + 12.0, h + 12.0, rad + 4.0, 3.0, hexa(light, 0.8 * alpha));
    // parıltı
    cv.rect(x + w * 0.78, top + 20.0, 8.0, h * 0.45, hexa(WHITE, 0.25 * alpha));
}

fn tray_key(tray: &Tray) -> String {
    tray.filled.iter().map(|&f| if f { '1' } else { '0' }).collect()
}

fn draw_tray(cv: &mut Canvas, g: &Game, tray: &Tray, c: V2, r: f32, p: usize, alpha: f32) {
    match g.theme {
        // durağan pizza önbellekten (canlandırmada doğrudan çizilir)
        Theme::Pizza if alpha >= 1.0 => {
            let half = (r * 1.12 + 16.0).ceil();
            let size = (half * 2.0) as u32;
            let key = format!("pizza-{p}-{r}-{}", tray_key(tray));
            let (x, y) = ((c.x - half).round(), (c.y - half).round());
            cv.sprite(&key, x, y, size, size, |cv| draw_pizza(cv, tray, v2(x + half, y + half), r, p, 1.0));
        }
        Theme::Pizza => draw_pizza(cv, tray, c, r, p, alpha),
        Theme::Iksir => draw_flask(cv, tray, c, r, p, alpha, Some(g.time)),
    }
}

/// Durağan sahnedeki tepsi (iksirde kabarcıksız).
fn draw_tray_still(cv: &mut Canvas, g: &Game, tray: &Tray, c: V2, r: f32, p: usize) {
    match g.theme {
        Theme::Pizza => draw_tray(cv, g, tray, c, r, p, 1.0),
        Theme::Iksir => draw_flask(cv, tray, c, r, p, 1.0, None),
    }
}

fn flask_bubbles(cv: &mut Canvas, tray: &Tray, c: V2, r: f32, alpha: f32, time: f32) {
    let (x, top, w, h) = flask_rect(c, r);
    let lh = h * tray.count() as f32 / tray.d() as f32;
    let ly = top + h - lh;
    for i in 0..5 {
        let ph = (time * 0.6 + i as f32 * 0.21).fract();
        let by = top + h - 10.0 - ph * (lh - 20.0).max(0.0);
        let bx = x + w * (0.2 + 0.15 * i as f32) + (time * 3.0 + i as f32).sin() * 5.0;
        if lh > 0.5 && by > ly + 8.0 {
            cv.ring(bx, by, 5.0 + (i % 2) as f32 * 3.0, 2.0, hexa(0xF5D0FE, 0.7 * alpha));
        }
    }
}

// ───────────────────────── oyuncu yarısı ─────────────────────────

/// Üst bar yerleşimi (2. oyuncuda aynalı): (puan kutusu, sipariş balonu).
fn top_rects(p: usize) -> (Rect, Rect) {
    if p == 0 {
        (Rect::new(16.0, 11.0, 284.0, 140.0), Rect::new(312.0, 11.0, 536.0, 140.0))
    } else {
        (Rect::new(1620.0, 11.0, 284.0, 140.0), Rect::new(1072.0, 11.0, 536.0, 140.0))
    }
}

fn draw_customer(c: &mut Canvas, x: f32, y: f32, theme: Theme) {
    c.circle(x, y, 36.0, hex(0xFDBA74));
    c.circle(x - 12.0, y - 6.0, 5.0, hex(INK));
    c.circle(x + 12.0, y - 6.0, 5.0, hex(INK));
    c.polyline(&[(x - 14.0, y + 12.0), (x - 6.0, y + 19.0), (x + 6.0, y + 19.0), (x + 14.0, y + 12.0)], 4.0, hex(INK));
    match theme {
        Theme::Pizza => {
            // aşçı şapkası
            c.rrect(x - 26.0, y - 44.0, 52.0, 16.0, 4.0, hex(WHITE));
            c.circle(x - 16.0, y - 52.0, 14.0, hex(WHITE));
            c.circle(x + 2.0, y - 58.0, 16.0, hex(WHITE));
            c.circle(x + 18.0, y - 50.0, 13.0, hex(WHITE));
        }
        Theme::Iksir => {
            // büyücü şapkası
            c.polygon(&[v2(x - 40.0, y - 26.0), v2(x + 40.0, y - 26.0), v2(x + 6.0, y - 92.0)], hex(0x6D28D9));
            c.circle(x - 2.0, y - 52.0, 5.0, hex(YELLOW));
        }
    }
}

fn draw_topbar(c: &mut Canvas, g: &Game, p: usize) {
    let pl = &g.players[p];
    let (sb, ob) = top_rects(p);
    // puan (önbellekten; Usta Şef parıltısı her karede draw_half_live'da)
    let key = format!("puan-{p}-{}-{}", pl.score, pl.streak.min(CHEF_STREAK));
    c.sprite(&key, sb.x - 4.0, sb.y - 4.0, sb.w as u32 + 8, sb.h as u32 + 8, |c| draw_score(c, pl, p, sb));
    // sipariş balonu
    // anahtar siparişin kendisini içermeli: yeni maçta sıra numarası yeniden başlar
    let key = format!("balon-{p}-{}-{}-{:?}", pl.order_no, g.order(p).expr, g.theme);
    c.sprite(&key, ob.x - 4.0, ob.y - 4.0, ob.w as u32 + 14, ob.h as u32 + 30, |c| draw_bubble(c, g, p, ob));
}

fn draw_score(c: &mut Canvas, pl: &Player, p: usize, sb: Rect) {
    let (body, light) = P_COLORS[p];
    let chef = pl.is_chef();
    c.rrect(sb.x, sb.y, sb.w, sb.h, 20.0, hexa(INK, 0.75));
    c.rrect_stroke(sb.x, sb.y, sb.w, sb.h, 20.0, 4.0, hex(if chef { YELLOW } else { body }));
    c.text(P_NAMES[p], sb.cx(), sb.y + 22.0, 22.0, hex(light), Align::Center);
    c.text_outline(&pl.score.to_string(), sb.cx(), sb.y + 70.0, 60.0, hex(WHITE), hex(INK), Align::Center);
    if chef {
        c.text_outline("USTA ŞEF ×1,5", sb.cx(), sb.y + 118.0, 28.0, hex(YELLOW), hex(INK), Align::Center);
    } else {
        c.text("SERİ", sb.x + 70.0, sb.y + 118.0, 24.0, hexa(WHITE, 0.8), Align::Center);
        for i in 0..CHEF_STREAK {
            let on = i < pl.streak;
            let x = sb.x + 140.0 + i as f32 * 40.0;
            c.circle(x, sb.y + 118.0, 13.0, if on { hex(YELLOW) } else { hexa(WHITE, 0.15) });
            c.ring(x, sb.y + 118.0, 13.0, 2.0, hexa(WHITE, 0.6));
        }
    }
}

fn draw_bubble(c: &mut Canvas, g: &Game, p: usize, ob: Rect) {
    let pl = &g.players[p];
    let (_, light) = P_COLORS[p];
    let order = g.order(p);
    c.rrect(ob.x + 5.0, ob.y + 7.0, ob.w, ob.h, 26.0, hexa(0x000000, 0.35));
    c.rrect(ob.x, ob.y, ob.w, ob.h, 26.0, hex(0xFFFBEB));
    // kuyruk tezgaha doğru
    let tx = ob.cx();
    c.polygon(&[v2(tx - 22.0, ob.y + ob.h - 2.0), v2(tx + 22.0, ob.y + ob.h - 2.0), v2(tx, ob.y + ob.h + 22.0)], hex(0xFFFBEB));
    c.rrect_stroke(ob.x, ob.y, ob.w, ob.h, 26.0, 4.0, hex(light));
    draw_customer(c, ob.x + 62.0, ob.y + 82.0, g.theme);
    c.text(&format!("SİPARİŞ {}", pl.order_no + 1), ob.x + 120.0, ob.y + 24.0, 22.0, hex(0x92400E), Align::Left);
    let px = if order.expr.is_sum() { 42.0 } else { 48.0 };
    let word_w = c.text.measure(g.theme.word(), 30.0);
    let ew = expr_width(c, &order.expr, px);
    let area = (ob.x + 120.0, ob.x + ob.w - 20.0);
    let total = ew + 24.0 + word_w;
    let x0 = (area.0 + area.1) / 2.0 - total / 2.0;
    draw_expr(c, &order.expr, x0 + ew / 2.0, ob.y + 88.0, px, INK);
    c.text(g.theme.word(), x0 + ew + 24.0, ob.y + 90.0, 30.0, hex(0xB45309), Align::Left);
}

fn draw_label(c: &mut Canvas, g: &Game, p: usize) {
    let pl = &g.players[p];
    let key = format!("tezgah-{p}-{}-{}-{}-{:?}", pl.made(), pl.lock > 0.0, pl.trays.len(), g.order(p).locked_d);
    c.sprite(&key, p as f32 * HALF_W + 10.0, 190.0, 220, 560, |c| draw_label_at(c, g, p));
}

fn draw_label_at(c: &mut Canvas, g: &Game, p: usize) {
    let pl = &g.players[p];
    let x = p as f32 * HALF_W + 118.0;
    let made = pl.made();
    c.rrect(x - 100.0, 196.0, 200.0, 300.0, 22.0, hexa(INK, 0.6));
    c.text("TEZGAH", x, 226.0, 24.0, hexa(WHITE, 0.75), Align::Center);
    let col = if pl.lock > 0.0 { 0xFCA5A5 } else { WHITE };
    draw_frac(c, made, x, 330.0, 70.0, col, Some(INK));
    let mut y = 440.0;
    if made.n > 0 && !made.is_reduced() {
        c.text(&format!("= {}", made.reduced()), x, y, 34.0, hex(YELLOW), Align::Center);
        y += 40.0;
    }
    if made.is_improper() && made.n > 0 {
        let (whole, rest) = made.mixed();
        let s = if rest.n == 0 { format!("{whole} tam") } else { format!("{whole} tam {}", rest.reduced()) };
        c.text(&s, x, y.min(476.0), 26.0, hex(0x7DD3FC), Align::Center);
    }
    if pl.trays.len() > 1 {
        c.text("2 tepsi", x, 530.0, 24.0, hexa(WHITE, 0.6), Align::Center);
    }
    if let Some(l) = g.order(p).locked_d {
        c.text(&format!("{l}'lik dilim"), x, 700.0, 24.0, hex(0xFDBA74), Align::Center);
        c.text("kilitli", x, 730.0, 24.0, hex(0xFDBA74), Align::Center);
    }
}

fn draw_padlock(c: &mut Canvas, x: f32, y: f32, s: f32, col: u32) {
    c.ring(x, y - s * 0.45, s * 0.42, s * 0.16, hex(col));
    c.rrect(x - s * 0.62, y - s * 0.4, s * 1.24, s * 0.95, s * 0.14, hex(col));
    c.circle(x, y + 0.05 * s, s * 0.13, hex(INK));
}

fn draw_buttons(c: &mut Canvas, g: &Game, p: usize) {
    let pl = &g.players[p];
    let enabled = g.state == State::Playing && pl.lock <= 0.0;
    let key = format!("dugmeler-{p}-{}-{:?}-{enabled}-{}", pl.d(), g.order(p).locked_d, pl.is_chef());
    let ox = p as f32 * HALF_W;
    c.sprite(&key, ox, BOT_Y, HALF_W as u32, (H - BOT_Y) as u32, |c| draw_buttons_at(c, g, p));
}

fn draw_buttons_at(c: &mut Canvas, g: &Game, p: usize) {
    let pl = &g.players[p];
    let (body, light) = P_COLORS[p];
    let enabled = g.state == State::Playing && pl.lock <= 0.0;
    let al = if enabled { 1.0 } else { 0.45 };
    let locked = g.order(p).locked_d;
    for (i, &d) in DENOMS.iter().enumerate() {
        let r = Buttons::divide(p, i);
        let active = pl.d() == d;
        let is_locked = locked == Some(d);
        let (top, bot) = if is_locked {
            (0x3F1D1D, 0x2A1414)
        } else if active {
            (light, body)
        } else {
            (0x475569, 0x334155)
        };
        c.vgrad(r.x, r.y, r.w, r.h, 18.0, hexa(top, al), hexa(bot, al));
        c.rrect_stroke(r.x, r.y, r.w, r.h, 18.0, if active { 5.0 } else { 3.0 }, hexa(WHITE, if active { al } else { 0.5 * al }));
        if is_locked {
            c.text(&format!("{d}'{}", dative(d)), r.cx() - 24.0, r.y + 40.0, 36.0, hexa(0x9CA3AF, al), Align::Center);
            draw_padlock(c, r.x + r.w - 30.0, r.y + 44.0, 26.0, 0xFDBA74);
            c.text("KİLİTLİ", r.cx(), r.y + 80.0, 22.0, hexa(0xFDBA74, al), Align::Center);
        } else {
            c.text_outline(&format!("{d}'{}", dative(d)), r.cx(), r.y + 40.0, 44.0, hexa(WHITE, al), hexa(INK, al), Align::Center);
            c.text("BÖL", r.cx(), r.y + 80.0, 24.0, hexa(WHITE, 0.9 * al), Align::Center);
        }
    }
    let r = Buttons::clear(p);
    c.vgrad(r.x, r.y, r.w, r.h, 24.0, hexa(0x64748B, al), hexa(0x334155, al));
    c.rrect_stroke(r.x, r.y, r.w, r.h, 24.0, 3.0, hexa(WHITE, 0.6 * al));
    c.text("TEMİZLE", r.cx(), r.cy(), 40.0, hexa(WHITE, al), Align::Center);
    let r = Buttons::serve(p);
    c.vgrad(r.x, r.y, r.w, r.h, 26.0, hexa(0x4ADE80, al), hexa(0x15803D, al));
    c.rrect_stroke(r.x, r.y, r.w, r.h, 26.0, 5.0, hexa(if pl.is_chef() { YELLOW } else { WHITE }, al));
    c.text_outline("SERVİS ET!", r.cx(), r.cy(), 58.0, hexa(WHITE, al), hexa(0x14532D, al), Align::Center);
}

/// Oyuncu yarısının durağan kısmı (sahne önbelleğine girer).
fn draw_half_still(c: &mut Canvas, g: &Game, p: usize) {
    let pl: &Player = &g.players[p];
    draw_topbar(c, g, p);
    draw_label(c, g, p);
    if trays_still(pl) {
        for (tray, &(ctr, r)) in pl.trays.iter().zip(&tray_layout(p, pl.trays.len())) {
            draw_tray_still(c, g, tray, ctr, r, p);
        }
    }
    draw_buttons(c, g, p);
}

/// Her karede çizilenler: sallanan/uçan tepsiler, kabarcıklar, parlamalar,
/// puan yazıları, iletiler.
fn draw_half_live(c: &mut Canvas, g: &Game, p: usize) {
    let pl: &Player = &g.players[p];
    let (sb, _) = top_rects(p);
    if pl.chef_flash > 0.0 {
        let a = (pl.chef_flash / 2.0).min(1.0);
        c.rrect_stroke(sb.x - 6.0, sb.y - 6.0, sb.w + 12.0, sb.h + 12.0, 24.0, 6.0 + 6.0 * a, hexa(YELLOW, a));
    }
    if pl.is_chef() {
        let glow = 0.5 + 0.5 * (g.time * 6.0).sin();
        c.rrect_stroke(sb.x, sb.y, sb.w, sb.h, 20.0, 4.0, hexa(WHITE, 0.5 * glow));
    }
    let layout = tray_layout(p, pl.trays.len());
    if trays_still(pl) {
        if g.theme == Theme::Iksir {
            for (tray, &(ctr, r)) in pl.trays.iter().zip(&layout) {
                flask_bubbles(c, tray, ctr, r, 1.0, g.time);
            }
        }
    } else {
        draw_trays_moving(c, g, p, &layout);
    }
    draw_overlays(c, pl, &layout);
}

fn draw_trays_moving(c: &mut Canvas, g: &Game, p: usize, layout: &[(V2, f32)]) {
    let pl: &Player = &g.players[p];
    // yanlış serviste tabak sallanır ve kırmızı yanıp söner
    let shake = if pl.lock > 0.0 { (g.time * 55.0).sin() * 12.0 * (pl.lock / LOCK) } else { 0.0 };
    let fresh = pl.served.as_ref().map_or(1.0, |(_, t)| (t / SERVE_ANIM).min(1.0));
    for (tray, &(ctr, r)) in pl.trays.iter().zip(layout) {
        let ctr = ctr + v2(shake, (1.0 - fresh) * 60.0);
        draw_tray(c, g, tray, ctr, r, p, fresh);
        if pl.lock > 0.0 {
            let blink = 0.5 + 0.5 * (g.time * 18.0).sin();
            let a = 0.45 * blink * (pl.lock / LOCK).min(1.0) + 0.1;
            match g.theme {
                Theme::Pizza => c.circle(ctr.x, ctr.y, r * 1.12, hexa(RED, a)),
                Theme::Iksir => {
                    let (x, top, w, h) = flask_rect(ctr, r);
                    c.rrect(x - 10.0, top - 10.0, w + 20.0, h + 20.0, 24.0, hexa(RED, a));
                }
            }
        }
    }
    // servis edilen tepsiler sipariş balonuna uçar
    if let Some((trays, t)) = &pl.served {
        let k = (t / SERVE_ANIM).min(1.0);
        let e = k * k;
        let (_, ob) = top_rects(p);
        let to = v2(ob.cx(), ob.cy());
        for (tray, &(ctr, r)) in trays.iter().zip(layout) {
            let pos = ctr + (to - ctr) * e;
            draw_tray(c, g, tray, pos, r * (1.0 - 0.75 * e), p, 1.0 - k * 0.8);
        }
    }
}

fn draw_overlays(c: &mut Canvas, pl: &Player, layout: &[(V2, f32)]) {
    let center = v2(layout.iter().map(|(v, _)| v.x).sum::<f32>() / layout.len() as f32, MID_CY);
    for (s, t) in &pl.popups {
        let a = (1.0 - t / 1.2).clamp(0.0, 1.0);
        c.text_outline(s, center.x, center.y - 120.0 - t * 120.0, 84.0, hexa(YELLOW, a), hexa(INK, a), Align::Center);
    }
    if let Some((main, sub, col, left)) = &pl.msg {
        let a = (left / 0.3).min(1.0);
        let bw = 600.0;
        let bh = if sub.is_empty() { 96.0 } else { 150.0 };
        let y = MID_CY - bh / 2.0;
        c.rrect(center.x - bw / 2.0, y, bw, bh, 22.0, hexa(INK, 0.82 * a));
        c.rrect_stroke(center.x - bw / 2.0, y, bw, bh, 22.0, 4.0, hexa(*col, a));
        let fit = |c: &mut Canvas, t: &str, px: f32| px.min(px * (bw - 50.0) / c.text.measure(t, px).max(1.0));
        let mpx = fit(c, main, 56.0);
        c.text_outline(main, center.x, y + 50.0, mpx, hexa(*col, a), hexa(INK, a), Align::Center);
        if !sub.is_empty() {
            let spx = fit(c, sub, 36.0);
            c.text(sub, center.x, y + 112.0, spx, hexa(WHITE, a), Align::Center);
        }
    }
}

// ───────────────────────── geri sayım ─────────────────────────

fn draw_countdown(c: &mut Canvas, t: f32) {
    c.rect(0.0, TOP_H, W, BOT_Y - TOP_H, hexa(0x060A16, 0.55));
    let n = (COUNTDOWN - t).ceil().max(1.0) as u32;
    let k = t.fract();
    let s = 1.4 - 0.4 * k.min(1.0);
    c.text_outline(&n.to_string(), W / 2.0, MID_CY - 20.0, 260.0 * s, hexa(YELLOW, 1.0 - k * 0.5), hex(INK), Align::Center);
    c.text_outline("Siparişleri oku, hazırlan!", W / 2.0, MID_CY + 170.0, 50.0, hex(WHITE), hex(INK), Align::Center);
}

// ───────────────────────── süre sonu ─────────────────────────

fn draw_over(c: &mut Canvas, g: &Game, t: f32) {
    c.rect(0.0, 0.0, W, H, hexa(0x060A16, 0.92 * (t / 0.4).min(1.0)));
    let title = match g.winner() {
        Some(w) => (format!("{} KAZANDI!", P_NAMES[w]), P_COLORS[w].0),
        None => ("BERABERE!".to_string(), 0x64748B),
    };
    c.text_outline("SÜRE BİTTİ!", W / 2.0, 70.0, 56.0, hex(0xFF8C00), hex(INK), Align::Center);
    c.text_outline(&title.0, W / 2.0, 160.0, 104.0, hex(YELLOW), hex(title.1), Align::Center);
    let d = g.difficulty;
    c.text(&format!("Mod: {} ({})  ·  {}  ·  {} sn", d.label(), d.subtitle(), g.theme.word(), g.duration), W / 2.0, 245.0, 34.0, hexa(WHITE, 0.85), Align::Center);
    for p in 0..2 {
        let pl = &g.players[p];
        let x = if p == 0 { W * 0.26 } else { W * 0.74 };
        let mut y = 330.0;
        c.text_outline(P_NAMES[p], x, y, 52.0, hex(P_COLORS[p].1), hex(INK), Align::Center);
        y += 80.0;
        c.text_outline(&format!("{} puan", pl.score), x, y, 76.0, hex(WHITE), hex(INK), Align::Center);
        y += 80.0;
        for row in [
            format!("Doğru servis: {}", pl.correct),
            format!("Yanlış servis: {}", pl.wrong),
            format!("En uzun seri: {}{}", pl.best_streak, if pl.best_streak >= CHEF_STREAK { "  (Usta Şef!)" } else { "" }),
        ] {
            c.text(&row, x, y, 36.0, hex(WHITE), Align::Center);
            y += 48.0;
        }
        y += 14.0;
        let (advice, good) = g.end_message(p);
        c.text_outline(advice, x, y, 34.0, hex(if good { GREEN } else { 0xFF8C00 }), hex(INK), Align::Center);
        if !pl.missed.is_empty() {
            y += 46.0;
            c.text("Tekrar çalış:", x, y, 28.0, hexa(WHITE, 0.8), Align::Center);
            y += 38.0;
            for m in pl.missed.iter().rev().take(3) {
                c.text(m, x, y, 26.0, hex(WHITE), Align::Center);
                y += 34.0;
            }
        }
    }
    let enabled = t >= OVER_LOCK;
    let bt = Buttons::get();
    for (rc, text, col) in [(bt.again, "TEKRAR OYNA", 0x22C55E), (bt.to_menu, "ANA MENÜ", 0x64748B)] {
        let a = if enabled { 1.0 } else { 0.4 };
        c.vgrad(rc.x, rc.y, rc.w, rc.h, 30.0, hexa(col, a), mix(hexa(col, a), hexa(0x000000, a), 0.3));
        c.rrect_stroke(rc.x, rc.y, rc.w, rc.h, 30.0, 5.0, hexa(WHITE, a));
        c.text_outline(text, rc.cx(), rc.cy(), 54.0, hexa(WHITE, a), hexa(0x101010, a), Align::Center);
    }
}

// ───────────────────────── menü ─────────────────────────

fn draw_menu(c: &mut Canvas, g: &Game) {
    let key = match g.theme {
        Theme::Pizza => "menu-pizza",
        Theme::Iksir => "menu-iksir",
    };
    let theme = g.theme;
    c.background(key, |c| draw_menu_static(c, theme));
    let b = Buttons::get();
    let rows = [
        (b.theme, format!("TEMA: {}", g.theme.word()), 0x7C2D12),
        (b.duration, format!("SÜRE: {} sn", g.duration), 0x1E3A5F),
        (b.mute, (if g.sound_on { "SES: AÇIK" } else { "SES: KAPALI" }).to_string(), if g.sound_on { 0x1C5A3E } else { 0x2A3140 }),
        (b.quit, "ÇIKIŞ".to_string(), 0xB91C1C),
    ];
    for (r, text, col) in rows {
        c.rrect(r.x, r.y, r.w, r.h, 20.0, hex(col));
        c.rrect_stroke(r.x, r.y, r.w, r.h, 20.0, 3.0, hexa(WHITE, 0.7));
        c.text(&text, r.cx(), r.cy(), 32.0, hex(WHITE), Align::Center);
    }
}

fn demo_tray(d: u32, k: usize) -> Tray {
    let mut t = Tray::new(d);
    for f in t.filled.iter_mut().take(k) {
        *f = true;
    }
    t
}

fn draw_menu_static(c: &mut Canvas, theme: Theme) {
    c.vgrad(0.0, 0.0, W, H, 0.0, hex(0x0F172A), hex(BOARD));
    // süs: iki yanda örnek tepsi (sol 3/4, sağ 6/8)
    let (l, r) = (demo_tray(4, 3), demo_tray(8, 6));
    match theme {
        Theme::Pizza => {
            draw_pizza(c, &l, v2(150.0, 210.0), 110.0, 0, 1.0);
            draw_pizza(c, &r, v2(W - 150.0, 210.0), 110.0, 1, 1.0);
        }
        Theme::Iksir => {
            draw_flask(c, &l, v2(150.0, 200.0), 110.0, 0, 1.0, Some(0.0));
            draw_flask(c, &r, v2(W - 150.0, 200.0), 110.0, 1, 1.0, Some(0.0));
        }
    }
    draw_frac(c, Frac::new(3, 4), 330.0, 210.0, 52.0, 0x60A5FA, Some(INK));
    c.text_outline("=", W - 330.0 - 70.0, 210.0, 52.0, hex(WHITE), hex(INK), Align::Center);
    draw_frac(c, Frac::new(6, 8), W - 330.0, 210.0, 52.0, 0xFFB74D, Some(INK));
    let title = match theme {
        Theme::Pizza => "PİZZA USTASI",
        Theme::Iksir => "İKSİR USTASI",
    };
    c.text_outline(title, W / 2.0, 100.0, 112.0, hex(WHITE), hex(0x0077FF), Align::Center);
    c.text_outline("Kesir Mutfağı", W / 2.0, 190.0, 56.0, hex(0xFFB74D), hex(INK), Align::Center);
    c.text("Müşterinin istediği kesri tepsinde hazırla, SERVİS ET!", W / 2.0, 268.0, 38.0, hex(0x7DD3FC), Align::Center);
    c.text_outline("1/2 = 2/4 = 4/8     denk kesirler de kabul!", W / 2.0, 335.0, 44.0, hex(YELLOW), hex(INK), Align::Center);
    let b = Buttons::get();
    let colors = [0x16A34A, 0x0284C7, 0x9333EA];
    for (i, d) in Difficulty::ALL.iter().enumerate() {
        let r = b.modes[i];
        let col = colors[i];
        c.vgrad(r.x, r.y, r.w, r.h, 30.0, hex(col), mix(hex(col), hex(0x000000), 0.45));
        c.rrect_stroke(r.x, r.y, r.w, r.h, 30.0, 5.0, hexa(WHITE, 0.9));
        c.text_outline(d.label(), r.cx(), r.y + 64.0, 70.0, hex(WHITE), hex(INK), Align::Center);
        c.text(d.subtitle(), r.cx(), r.y + 136.0, 34.0, hex(WHITE), Align::Center);
        let [d1, d2] = d.description();
        c.text(d1, r.cx(), r.y + 198.0, 30.0, hexa(WHITE, 0.9), Align::Center);
        c.text(d2, r.cx(), r.y + 244.0, 30.0, hexa(WHITE, 0.9), Align::Center);
    }
    c.text("Sol yarı 1. oyuncu (mavi), sağ yarı 2. oyuncu (turuncu). Paydayı seç, dilimlere dokun ya da parmağını sürükle.", W / 2.0, 770.0, 28.0, hexa(WHITE, 0.9), Align::Center);
    c.text("Doğru servis +100 puan; üst üste 3 doğru = USTA ŞEF, sonraki her doğru ×1,5. Yanlış servis 1,5 sn bekletir.", W / 2.0, 815.0, 28.0, hexa(WHITE, 0.9), Align::Center);
    c.text("Süre bitince en çok puanı olan kazanır.", W / 2.0, 860.0, 28.0, hexa(WHITE, 0.9), Align::Center);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dugmeler_yarida_ve_cakismiyor() {
        for p in 0..2 {
            let ox = p as f32 * HALF_W;
            let mut all: Vec<Rect> = (0..5).map(|i| Buttons::divide(p, i)).collect();
            all.push(Buttons::clear(p));
            all.push(Buttons::serve(p));
            for (i, a) in all.iter().enumerate() {
                assert!(a.x >= ox && a.x + a.w <= ox + HALF_W, "yarı dışında");
                assert!(a.y >= BOT_Y && a.y + a.h <= H);
                for b in &all[i + 1..] {
                    let sep = a.x + a.w <= b.x || b.x + b.w <= a.x || a.y + a.h <= b.y || b.y + b.h <= a.y;
                    assert!(sep);
                }
            }
        }
    }

    #[test]
    fn menu_altta_ortada_ve_dugmelerle_cakismaz() {
        let m = Buttons::get().menu;
        assert!(m.y >= BOT_Y && m.y + m.h <= H);
        assert!(m.x < W / 2.0 && m.x + m.w > W / 2.0);
        for p in 0..2 {
            let mut all: Vec<Rect> = (0..5).map(|i| Buttons::divide(p, i)).collect();
            all.push(Buttons::clear(p));
            all.push(Buttons::serve(p));
            for r in all {
                assert!(r.x + r.w + 8.0 <= m.x || r.x >= m.x + m.w + 8.0, "{r:?}");
            }
        }
    }

    #[test]
    fn tepsiler_tezgah_icinde() {
        for p in 0..2 {
            for n in 1..=2 {
                for (c, r) in tray_layout(p, n) {
                    let ox = p as f32 * HALF_W;
                    assert!(c.x - r * 1.12 >= ox + 225.0 && c.x + r * 1.12 <= ox + HALF_W);
                    assert!(c.y - r * 1.12 >= TOP_H && c.y + r * 1.12 <= BOT_Y);
                    let (x, top, w, h) = flask_rect(c, r);
                    assert!(top - 66.0 >= TOP_H + 20.0 && top + h + 12.0 <= BOT_Y && x >= ox + 225.0 && x + w <= ox + HALF_W);
                }
            }
        }
    }

    #[test]
    fn pizza_dilim_acisi() {
        let (c, r) = tray_layout(0, 1)[0];
        let hit = |dx: f32, dy: f32| tray_hit(Theme::Pizza, 0, 1, 8, c + v2(dx * r, dy * r), false);
        assert_eq!(hit(0.1, -0.8), Some((0, 0)));
        assert_eq!(hit(0.8, 0.1), Some((0, 2)));
        assert_eq!(hit(-0.1, 0.8), Some((0, 4)));
        assert_eq!(hit(-0.1, -0.8), Some((0, 7)));
        assert_eq!(hit(1.3, 0.0), None);
        assert_eq!(tray_hit(Theme::Pizza, 0, 1, 8, c + v2(1.3 * r, 0.0), true), Some((0, 2)));
    }

    #[test]
    fn ekler() {
        assert_eq!(DENOMS.map(|d| format!("{d}'{}", dative(d))), ["2'ye", "3'e", "4'e", "6'ya", "8'e"]);
    }
}
