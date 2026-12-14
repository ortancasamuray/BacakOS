//! Ekranlar: menü, bölünmüş teraziler (sol P1 | sağ P2), geri sayım ve maç sonu.
//!
//! Her şey 1920×1080'lik sanal düzlemde çizilir. Her oyuncunun yarısı (960 px):
//!
//! | Bölge | y | İçerik |
//! |---|---|---|
//! | Üst bar (%15) | 0–162 | puan, denklem kartı (`2x + 3 = 11`); ortada ortak süre ve MENÜ |
//! | Orta alan (%55) | 162–756 | iki kefeli terazi: `x` kutuları, `1` taşları, balonlar |
//! | Alt alan (%30) | 756–1080 | eşitlik işlem paneli: −1 −2 −3 −x BAŞA / +1 +2 +3 ÷2 ÷3 |
//!
//! Terazi "Roberval" tipidir: kefeler kolun uçlarındaki dikmelerin üstünde
//! durur, kol eğilince kefeler yatay kalarak iner/çıkar; böylece ağırlıklar
//! yukarı doğru yığılabilir. Durağan sahne (zemin, üst bar, panel, ayak)
//! `Canvas::layer` ile önbellekte tutulur.

use std::f32::consts::TAU;

use crate::algebra::{Difficulty, Op, Side};
use crate::canvas::{hex, hexa, mix, v2, Align, Canvas, V2};
use crate::game::{Game, Phase, Player, State, COUNTDOWN, LOCK, OP_HALF, OVER_LOCK, P_COLORS, P_NAMES, SOLVED_TIME};

pub const W: f32 = 1920.0;
pub const H: f32 = 1080.0;
pub const HALF_W: f32 = 960.0;
pub const TOP_H: f32 = 162.0;
pub const MID_B: f32 = 756.0;
const SLATE: u32 = 0x1E293B;
const BRASS: u32 = 0xFFD600;
const BRASS_D: u32 = 0xB8860B;
const INK: u32 = 0x0B1120;
const WHITE: u32 = 0xFFFFFF;
const GREEN: u32 = 0x4ADE80;
const RED: u32 = 0xFF5252;
const BALLOON: u32 = 0xE879F9;

/// Terazi: dayanak noktası, kol yarı uzunluğu, dikme boyu.
const PIVOT_Y: f32 = 600.0;
const ARM: f32 = 290.0;
const POST: f32 = 34.0;
const PLATE_W: f32 = 330.0;
const PLATE_H: f32 = 44.0;
/// Yığın: x kutusu ve taş boyu.
const XS: f32 = 68.0;
const XGAP: f32 = 8.0;
const X_ROW: usize = 4;
const SS: f32 = 36.0;
const SGAP: f32 = 4.0;
const S_ROW: usize = 8;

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
            modes: [Rect::new(180.0, 440.0, 480.0, 300.0), Rect::new(720.0, 440.0, 480.0, 300.0), Rect::new(1260.0, 440.0, 480.0, 300.0)],
            duration: Rect::new(510.0, H - 112.0, 340.0, 84.0),
            mute: Rect::new(880.0, H - 112.0, 280.0, 84.0),
            quit: Rect::new(1190.0, H - 112.0, 240.0, 84.0),
            menu: Rect::new(874.0, 948.0, 172.0, 110.0),
            again: Rect::new(W / 2.0 - 520.0, H - 150.0, 500.0, 120.0),
            to_menu: Rect::new(W / 2.0 + 20.0, H - 150.0, 500.0, 120.0),
        }
    }
}

const BTN_W: f32 = 160.0;
const BTN_H: f32 = 136.0;
const BTN_GAP: f32 = 10.0;
/// Panelin dış kenardan uzaklığı; ortada MENÜ düğmesine yer kalır.
const PANEL_MARGIN: f32 = 20.0;
const ROW_Y: [f32; 2] = [772.0, 922.0];

fn btn(p: usize, row: usize, col: usize) -> Rect {
    let width = 5.0 * BTN_W + 4.0 * BTN_GAP;
    let x0 = if p == 0 { PANEL_MARGIN } else { W - PANEL_MARGIN - width };
    Rect::new(x0 + col as f32 * (BTN_W + BTN_GAP), ROW_Y[row], BTN_W, BTN_H)
}

/// İşlem düğmeleri, `Op::PANEL` sırasıyla: üst satır −1 −2 −3 −x, alt satır +1 +2 +3 ÷2 ÷3.
pub fn op_buttons(p: usize) -> [Rect; 9] {
    std::array::from_fn(|i| if i < 4 { btn(p, 0, i) } else { btn(p, 1, i - 4) })
}

/// Denklemi başa döndürme düğmesi (üst satırın sonu).
pub fn reset_button(p: usize) -> Rect {
    btn(p, 0, 4)
}

/// Üst bar yerleşimi (2. oyuncuda aynalı): (puan kutusu, denklem kartı).
fn top_rects(p: usize) -> (Rect, Rect) {
    if p == 0 {
        (Rect::new(14.0, 10.0, 226.0, 142.0), Rect::new(252.0, 10.0, 596.0, 142.0))
    } else {
        (Rect::new(1680.0, 10.0, 226.0, 142.0), Rect::new(1072.0, 10.0, 596.0, 142.0))
    }
}

fn center_x(p: usize) -> f32 {
    p as f32 * HALF_W + HALF_W / 2.0
}

/// Yazıyı `max_w` genişliğe sığacak boyuta küçültür.
fn fit(c: &mut Canvas, s: &str, px: f32, max_w: f32) -> f32 {
    px.min(px * max_w / c.text.measure(s, px).max(1.0))
}

fn ease(k: f32) -> f32 {
    let k = k.clamp(0.0, 1.0);
    k * k * (3.0 - 2.0 * k)
}

// ───────────────────────── ana çizim ─────────────────────────

pub fn draw(c: &mut Canvas, g: &Game) {
    match g.state {
        State::Menu => draw_menu(c, g),
        _ => {
            draw_play(c, g);
            match g.state {
                State::Countdown { t } => draw_countdown(c, t),
                State::MatchOver { t } => draw_over(c, g, t),
                _ => {}
            }
        }
    }
}

fn sparkles(c: &mut Canvas, n: usize, alpha: f32) {
    for i in 0..n {
        let x = ((i * 211 + 37) % 1913) as f32 + 3.0;
        let y = ((i * 97 + 11) % 1071) as f32 + 4.0;
        let r = if i % 7 == 0 { 2.0 } else { 1.2 };
        c.circle(x, y, r, hexa(0xFDE68A, alpha * if i % 3 == 0 { 0.6 } else { 0.25 }));
    }
}

/// Büyü çemberi (terazinin arkasında).
fn magic_circle(c: &mut Canvas, cx: f32, cy: f32, r: f32, col: u32, a: f32) {
    c.ring(cx, cy, r, 3.0, hexa(col, a));
    c.ring(cx, cy, r * 0.82, 2.0, hexa(col, a * 0.8));
    for i in 0..12 {
        let t = i as f32 / 12.0 * TAU;
        c.circle(cx + t.cos() * r * 0.91, cy + t.sin() * r * 0.91, 5.0, hexa(col, a));
    }
    let star: Vec<V2> = (0..5).map(|i| {
        let t = i as f32 * 2.0 / 5.0 * TAU - TAU / 4.0;
        v2(cx + t.cos() * r * 0.8, cy + t.sin() * r * 0.8)
    }).collect();
    for i in 0..5 {
        let (a1, b1) = (star[i], star[(i + 1) % 5]);
        c.line(a1.x, a1.y, b1.x, b1.y, 2.0, hexa(col, a * 0.7));
    }
}

fn draw_background(c: &mut Canvas) {
    c.background("zemin", |c| {
        c.clear(hex(SLATE));
        sparkles(c, 140, 0.7);
        for p in 0..2 {
            let ox = p as f32 * HALF_W;
            let (body, _) = P_COLORS[p];
            c.vgrad(ox, 0.0, HALF_W, TOP_H, 0.0, mix(hex(0x0F172A), hex(body), 0.28), hex(0x0F172A));
            c.rect(ox, TOP_H - 5.0, HALF_W, 5.0, hex(body));
            magic_circle(c, center_x(p), PIVOT_Y - 120.0, 250.0, 0x818CF8, 0.12);
            // işlem paneli zemini
            c.vgrad(ox, MID_B, HALF_W, H - MID_B, 0.0, hex(0x0F172A), hex(0x020617));
            c.rect(ox, MID_B, HALF_W, 4.0, hexa(body, 0.8));
            // terazi ayağı
            let cx = center_x(p);
            c.polygon(&[v2(cx - 16.0, PIVOT_Y), v2(cx + 16.0, PIVOT_Y), v2(cx + 70.0, 712.0), v2(cx - 70.0, 712.0)], hex(BRASS_D));
            c.polygon(&[v2(cx - 6.0, PIVOT_Y), v2(cx + 6.0, PIVOT_Y), v2(cx + 22.0, 712.0), v2(cx - 10.0, 712.0)], hexa(BRASS, 0.5));
            c.rrect(cx - 130.0, 708.0, 260.0, 30.0, 12.0, hex(BRASS_D));
            c.rrect(cx - 130.0, 708.0, 260.0, 10.0, 6.0, hexa(BRASS, 0.6));
        }
        c.rect(W / 2.0 - 4.0, 0.0, 8.0, H, hex(0x000000));
    });
}

// ───────────────────────── ağırlıklar ─────────────────────────

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    X,
    Stone,
    Balloon,
}

fn rows(n: i32, per: usize) -> f32 {
    ((n.max(0) as usize).div_ceil(per)) as f32
}

/// `side` kefesindeki `kind` türünden `i`. nesnenin kefe üstüne göre merkezi
/// (kefenin üst kenarının ortası = (0, 0), yukarısı negatif y).
fn item_pos(side: Side, kind: Kind, i: usize) -> V2 {
    let xrows = rows(side.x, X_ROW);
    match kind {
        Kind::X => {
            let (r, col) = (i / X_ROW, i % X_ROW);
            let n = (side.x as usize - r * X_ROW).min(X_ROW).max(1);
            let x = (col as f32 - (n as f32 - 1.0) / 2.0) * (XS + XGAP);
            v2(x, -(r as f32 * (XS + XGAP) + XS / 2.0) - 2.0)
        }
        Kind::Stone => {
            let base = xrows * (XS + XGAP);
            let (r, col) = (i / S_ROW, i % S_ROW);
            let n = (side.stones() as usize - r * S_ROW).min(S_ROW).max(1);
            let x = (col as f32 - (n as f32 - 1.0) / 2.0) * (SS + SGAP);
            v2(x, -(base + r as f32 * (SS + SGAP) + SS / 2.0) - 2.0)
        }
        Kind::Balloon => {
            let top = xrows * (XS + XGAP);
            let n = side.balloons().max(1) as f32;
            v2((i as f32 - (n - 1.0) / 2.0) * 62.0, -(top + 120.0))
        }
    }
}

fn count(side: Side, kind: Kind) -> usize {
    (match kind {
        Kind::X => side.x,
        Kind::Stone => side.stones(),
        Kind::Balloon => side.balloons(),
    }) as usize
}

fn draw_xbox(c: &mut Canvas, q: V2, s: f32, p: usize, a: f32) {
    let (body, light) = P_COLORS[p];
    let (x, y) = (q.x - s / 2.0, q.y - s / 2.0);
    let draw = |c: &mut Canvas, a: f32| {
        c.rrect(x, y, s, s, 10.0, hexa(body, a));
        c.rrect(x + 5.0, y + 5.0, s - 10.0, s * 0.3, 6.0, hexa(light, 0.35 * a));
        c.rrect_stroke(x, y, s, s, 10.0, 3.0, mix(hexa(body, a), hexa(0x000000, a), 0.45));
        c.text_outline("x", q.x, q.y - 3.0, s * 0.72, hexa(WHITE, a), hexa(INK, a), Align::Center);
    };
    if a >= 0.999 {
        let key = format!("x{p}-{}", s as u32);
        c.sprite(&key, x - 4.0, y - 4.0, (s + 8.0) as u32, (s + 8.0) as u32, |c| draw(c, 1.0));
    } else {
        draw(c, a);
    }
}

fn draw_stone(c: &mut Canvas, q: V2, p: usize, a: f32) {
    let (_, light) = P_COLORS[p];
    let s = SS;
    let (x, y) = (q.x - s / 2.0, q.y - s / 2.0);
    let draw = |c: &mut Canvas, a: f32| {
        c.rrect(x, y, s, s, 12.0, hexa(light, a));
        c.rrect(x + 4.0, y + 3.0, s - 8.0, 9.0, 5.0, hexa(WHITE, 0.4 * a));
        c.rrect_stroke(x, y, s, s, 12.0, 2.5, hexa(INK, 0.6 * a));
        c.text("1", q.x, q.y + 1.0, 23.0, hexa(INK, a), Align::Center);
    };
    if a >= 0.999 {
        c.sprite(&format!("s{p}"), x - 3.0, y - 3.0, (s + 6.0) as u32, (s + 6.0) as u32, |c| draw(c, 1.0));
    } else {
        draw(c, a);
    }
}

fn draw_balloon(c: &mut Canvas, q: V2, anchor: V2, a: f32, t: f32) {
    let sway = (t * 2.0 + q.x * 0.05).sin() * 4.0;
    let b = v2(q.x + sway, q.y);
    c.line(b.x, b.y + 30.0, anchor.x, anchor.y, 2.0, hexa(0xE2E8F0, 0.7 * a));
    let pts: Vec<V2> = (0..24).map(|i| {
        let t = i as f32 / 24.0 * TAU;
        v2(b.x + t.cos() * 24.0, b.y + t.sin() * 29.0)
    }).collect();
    c.polygon(&pts, hexa(BALLOON, a));
    c.polygon(&[v2(b.x, b.y + 27.0), v2(b.x - 6.0, b.y + 35.0), v2(b.x + 6.0, b.y + 35.0)], hexa(BALLOON, a));
    c.circle(b.x - 8.0, b.y - 10.0, 6.0, hexa(WHITE, 0.45 * a));
    c.text_outline("−1", b.x, b.y, 22.0, hexa(WHITE, a), hexa(0x701A75, a), Align::Center);
}

/// Bir kefenin yükü: `from`→`to` geçişinde (`k` 0…1) kalanlar kayar, çıkanlar
/// yükselip söner, eklenenler yukarıdan düşer.
fn draw_load(c: &mut Canvas, plate: V2, from: Side, to: Side, k: f32, p: usize, time: f32, hide_x: bool) {
    let e = ease(k);
    for kind in [Kind::X, Kind::Stone, Kind::Balloon] {
        let (nf, nt) = (count(from, kind), count(to, kind));
        for i in 0..nf.max(nt) {
            let (pos, a) = if i < nf && i < nt {
                let (pf, pt) = (item_pos(from, kind, i), item_pos(to, kind, i));
                (pf + (pt - pf) * e, 1.0)
            } else if i < nf {
                let rise = if kind == Kind::Balloon { -160.0 } else { -70.0 };
                (item_pos(from, kind, i) + v2(0.0, rise * e), 1.0 - e)
            } else {
                (item_pos(to, kind, i) + v2(0.0, -80.0 * (1.0 - e)), e)
            };
            if a <= 0.01 {
                continue;
            }
            let q = plate + pos;
            match kind {
                Kind::X if !hide_x => draw_xbox(c, q, XS, p, a),
                Kind::X => {}
                Kind::Stone => draw_stone(c, q, p, a),
                Kind::Balloon => {
                    // ip yığının tepesine (x kutularına) bağlı
                    let anchor = plate + v2(pos.x * 0.6, pos.y + 118.0);
                    draw_balloon(c, q, anchor, a, time)
                }
            }
        }
    }
}

// ───────────────────────── oyun ekranı ─────────────────────────

fn scene_key(g: &Game) -> String {
    let mut k = format!("{:?}", g.difficulty);
    for pl in &g.players {
        k.push_str(&format!("|{}:{}:{}:{}:{}:{}", pl.score, pl.solved, pl.eq_no, pl.steps, pl.eq, pl.lock > 0.0));
    }
    k
}

fn draw_play(c: &mut Canvas, g: &Game) {
    c.layer(&scene_key(g), |c| {
        draw_background(c);
        for p in 0..2 {
            draw_still(c, g, p);
        }
    });
    for p in 0..2 {
        draw_live(c, g, p);
    }
    // ortak süre
    let left = g.remaining.ceil().max(0.0) as u32;
    let warn = g.state == State::Balancing && left <= 10;
    let pulse = if warn { 0.5 + 0.5 * (g.time * 8.0).sin() } else { 0.0 };
    let (x, y, w, h) = (860.0, 10.0, 200.0, 142.0);
    c.rrect(x, y, w, h, 22.0, mix(hex(0x020617), hex(0xB91C1C), pulse * 0.8));
    c.rrect_stroke(x, y, w, h, 22.0, 4.0, hex(if warn { RED } else { BRASS }));
    c.text_outline(&left.to_string(), x + w / 2.0, y + 58.0, 76.0, hex(WHITE), hex(INK), Align::Center);
    c.text("saniye", x + w / 2.0, y + 116.0, 26.0, hexa(WHITE, 0.8), Align::Center);
    let b = Buttons::get().menu;
    let armed = g.menu_armed > 0.0;
    c.rrect(b.x, b.y, b.w, b.h, 14.0, if armed { hexa(0xDC2626, 0.95) } else { hexa(0x334155, 0.95) });
    c.rrect_stroke(b.x, b.y, b.w, b.h, 14.0, 3.0, hexa(WHITE, 0.6));
    c.text(if armed { "EMİN MİSİN?" } else { "MENÜ" }, b.cx(), b.cy(), if armed { 22.0 } else { 26.0 }, hex(WHITE), Align::Center);
    if g.go_flash > 0.0 {
        let a = (g.go_flash / 0.8).min(1.0);
        let s = 1.0 + (1.0 - a) * 0.4;
        c.text_outline("DENGEYİ KUR!", W / 2.0, 430.0, 130.0 * s, hexa(BRASS, a), hexa(INK, a), Align::Center);
    }
}

fn op_colors(op: Op, p: usize) -> u32 {
    match op {
        Op::Sub(_) => 0x7C3AED,
        Op::SubX => P_COLORS[p].0,
        Op::Add(_) => 0x15803D,
        Op::Div(_) => 0x0E7490,
    }
}

/// Durağan: puan kutusu, denklem kartı, işlem paneli.
fn draw_still(c: &mut Canvas, g: &Game, p: usize) {
    let pl = &g.players[p];
    let (body, light) = P_COLORS[p];
    let (sb, cb) = top_rects(p);
    c.rrect(sb.x, sb.y, sb.w, sb.h, 20.0, hexa(INK, 0.8));
    c.rrect_stroke(sb.x, sb.y, sb.w, sb.h, 20.0, 4.0, hex(body));
    c.text(P_NAMES[p], sb.cx(), sb.y + 24.0, 22.0, hex(light), Align::Center);
    let s = pl.score.to_string();
    let spx = fit(c, &s, 58.0, sb.w - 30.0);
    c.text_outline(&s, sb.cx(), sb.y + 74.0, spx, hex(WHITE), hex(INK), Align::Center);
    c.text(&format!("ÇÖZÜLEN {}", pl.solved), sb.cx(), sb.y + 120.0, 24.0, hex(GREEN), Align::Center);
    // denklem kartı
    c.rrect(cb.x, cb.y, cb.w, cb.h, 22.0, hexa(0x0F172A, 0.95));
    c.rrect_stroke(cb.x, cb.y, cb.w, cb.h, 22.0, 4.0, hex(light));
    let head = if pl.steps == 0 {
        format!("DENKLEM {}", pl.eq_no + 1)
    } else {
        format!("DENKLEM {} · {} adım · başta: {}", pl.eq_no + 1, pl.steps, pl.start)
    };
    let hpx = fit(c, &head, 22.0, cb.w - 40.0);
    c.text(&head, cb.cx(), cb.y + 26.0, hpx, hexa(0xC4B5FD, 0.95), Align::Center);
    let e = pl.eq.to_string();
    let px = fit(c, &e, 72.0, cb.w - 40.0);
    c.text_outline(&e, cb.cx(), cb.y + 88.0, px, hex(BRASS), hex(INK), Align::Center);
    // işlem paneli (hiç değişmez: önbellekteki parça)
    let ox = p as f32 * HALF_W;
    c.sprite(&format!("panel{p}"), ox, MID_B, HALF_W as u32, (H - MID_B) as u32, |c| draw_panel(c, p));
    // kilit: kırmızı perde ve sönük panel (yanıp sönen çerçeve `draw_live`'da)
    if pl.lock > 0.0 {
        c.rect(ox, TOP_H, HALF_W, MID_B - TOP_H, hexa(0xDC2626, 0.16));
        c.rect(ox, MID_B, HALF_W, H - MID_B, hexa(0x020617, 0.5));
    }
}

fn draw_panel(c: &mut Canvas, p: usize) {
    c.vgrad(p as f32 * HALF_W, MID_B, HALF_W, H - MID_B, 0.0, hex(0x0F172A), hex(0x020617));
    c.rect(p as f32 * HALF_W, MID_B, HALF_W, 4.0, hexa(P_COLORS[p].0, 0.8));
    for (i, r) in op_buttons(p).iter().enumerate() {
        let op = Op::PANEL[i];
        let col = op_colors(op, p);
        c.vgrad(r.x, r.y, r.w, r.h, 22.0, mix(hex(col), hex(WHITE), 0.12), mix(hex(col), hex(0x000000), 0.35));
        c.rrect_stroke(r.x, r.y, r.w, r.h, 22.0, 3.0, hexa(WHITE, 0.75));
        c.text_outline(&op.label(), r.cx(), r.y + 56.0, 64.0, hex(WHITE), hex(INK), Align::Center);
        let cpx = fit(c, op.caption(), 19.0, r.w - 14.0);
        c.text(op.caption(), r.cx(), r.y + 112.0, cpx, hexa(WHITE, 0.9), Align::Center);
    }
    let r = reset_button(p);
    c.vgrad(r.x, r.y, r.w, r.h, 22.0, hex(0x475569), hex(0x1E293B));
    c.rrect_stroke(r.x, r.y, r.w, r.h, 22.0, 3.0, hexa(WHITE, 0.6));
    c.text_outline("↺", r.cx(), r.y + 52.0, 58.0, hex(WHITE), hex(INK), Align::Center);
    c.text("BAŞA DÖN", r.cx(), r.y + 108.0, 22.0, hexa(WHITE, 0.9), Align::Center);
}

/// Kolun uçları: (sol uç, sağ uç).
fn beam_ends(p: usize, angle: f32) -> (V2, V2) {
    let (s, co) = angle.sin_cos();
    let piv = v2(center_x(p), PIVOT_Y);
    (piv + v2(-ARM * co, -ARM * s), piv + v2(ARM * co, ARM * s))
}

/// Kefenin üst kenarının ortası (yük buradan yukarı yığılır).
fn plate_top(end: V2) -> V2 {
    v2(end.x, end.y - POST - PLATE_H)
}

/// Her karede: terazi, kefeler, yük, etkiler, ileti.
fn draw_live(c: &mut Canvas, g: &Game, p: usize) {
    let pl: &Player = &g.players[p];
    let (_, light) = P_COLORS[p];
    let cx = center_x(p);
    let ox = p as f32 * HALF_W;
    let angle = pl.beam.shown(g.time);
    let (le, re) = beam_ends(p, angle);
    let level = pl.beam.level() && pl.anim.is_none();
    // kol
    if level {
        let glow = 0.25 + 0.12 * (g.time * 3.0).sin();
        c.line(le.x, le.y, re.x, re.y, 40.0, hexa(GREEN, glow));
    }
    for e in [le, re] {
        c.rect(e.x - 7.0, e.y - POST, 14.0, POST, hex(BRASS_D));
    }
    c.line(le.x, le.y, re.x, re.y, 20.0, hex(BRASS_D));
    c.line(le.x, le.y - 3.0, re.x, re.y - 3.0, 8.0, hex(BRASS));
    c.circle(cx, PIVOT_Y, 20.0, hex(BRASS));
    c.circle(cx, PIVOT_Y, 9.0, hex(BRASS_D));
    // dayanak üstünde denge göstergesi
    let needle_col = if level { GREEN } else { 0xF87171 };
    let tip = v2(cx + (angle * 2.0).sin() * 70.0, PIVOT_Y - (angle * 2.0).cos() * 70.0);
    c.line(cx, PIVOT_Y, tip.x, tip.y, 6.0, hex(needle_col));
    c.circle(tip.x, tip.y, 8.0, hex(needle_col));
    // kefeler ve yük
    let (from, to, kl, kr) = match &pl.anim {
        Some(a) => (a.from, a.to, (a.t / 0.2).min(1.0), ((a.t - OP_HALF) / 0.2).clamp(0.0, 1.0)),
        None => (pl.eq, pl.eq, 1.0, 1.0),
    };
    let solving = match pl.phase {
        Phase::SolvedEffect { t } => Some(t),
        Phase::Balancing => None,
    };
    for (side, end) in [(0, le), (1, re)] {
        let top = plate_top(end);
        let (f, t, k) = if side == 0 { (from.left, to.left, kl) } else { (from.right, to.right, kr) };
        let shown = if k >= 1.0 { t } else if side == 0 || k > 0.0 { t } else { f };
        let plate_col = if level { mix(hex(BRASS), hex(GREEN), 0.35) } else { hex(BRASS) };
        c.rrect(top.x - PLATE_W / 2.0, top.y, PLATE_W, PLATE_H, 14.0, plate_col);
        c.rrect(top.x - PLATE_W / 2.0, top.y, PLATE_W, 10.0, 6.0, hexa(WHITE, 0.35));
        c.rrect_stroke(top.x - PLATE_W / 2.0, top.y, PLATE_W, PLATE_H, 14.0, 3.0, hex(BRASS_D));
        let lbl = shown.to_string();
        let lpx = fit(c, &lbl, 32.0, PLATE_W - 30.0);
        c.text(&lbl, top.x, top.y + PLATE_H / 2.0 + 2.0, lpx, hex(INK), Align::Center);
        let hide_x = side == 0 && solving.is_some_and(|t| t > 0.08);
        draw_load(c, top, f, t, k, p, g.time, hide_x);
    }
    // çözüm: x kutusu patlar, içinden kristal çıkar
    if let Some(t) = solving {
        let top = plate_top(le);
        let q = top + item_pos(pl.eq.left, Kind::X, 0);
        let k = t / SOLVED_TIME;
        let x = pl.eq.right.c;
        if k < 0.45 {
            let a = 1.0 - k / 0.45;
            let d = k * 260.0;
            let (body, _) = P_COLORS[p];
            c.rrect(q.x - XS / 2.0 - d, q.y - XS / 2.0 + d * 0.5, XS / 2.0, XS, 8.0, hexa(body, a));
            c.rrect(q.x + d, q.y - XS / 2.0 + d * 0.5, XS / 2.0, XS, 8.0, hexa(body, a));
        }
        let rise = ease(k / 0.6) * 150.0;
        let cq = v2(q.x, q.y - rise);
        let glow = 0.5 + 0.3 * (g.time * 12.0).sin();
        let fade = if k > 0.85 { (1.0 - k) / 0.15 } else { 1.0 };
        c.circle(cq.x, cq.y, 70.0 + 20.0 * glow, hexa(0x67E8F9, 0.25 * fade));
        for i in 0..8 {
            let ang = i as f32 / 8.0 * TAU + g.time * 1.5;
            let r1 = 50.0 + k * 90.0;
            c.line(cq.x + ang.cos() * 40.0, cq.y + ang.sin() * 40.0, cq.x + ang.cos() * r1, cq.y + ang.sin() * r1, 4.0, hexa(0xFDE68A, 0.8 * fade));
        }
        c.polygon(&[v2(cq.x, cq.y - 52.0), v2(cq.x + 32.0, cq.y - 8.0), v2(cq.x, cq.y + 52.0), v2(cq.x - 32.0, cq.y - 8.0)], hexa(0x22D3EE, fade));
        c.polygon(&[v2(cq.x, cq.y - 52.0), v2(cq.x + 32.0, cq.y - 8.0), v2(cq.x, cq.y - 8.0)], hexa(0xCFFAFE, fade));
        c.polygon(&[v2(cq.x - 32.0, cq.y - 8.0), v2(cq.x, cq.y + 52.0), v2(cq.x, cq.y - 8.0)], hexa(0x0891B2, fade));
        c.text_outline(&format!("x = {x}"), cq.x, cq.y - 90.0, 62.0, hexa(BRASS, fade), hexa(INK, fade), Align::Center);
    }
    for (s, t) in &pl.popups {
        let a = (1.0 - t / 1.2).clamp(0.0, 1.0);
        c.text_outline(s, cx + 240.0, 330.0 - t * 80.0, 64.0, hexa(BRASS, a), hexa(INK, a), Align::Center);
    }
    // kilit
    if pl.lock > 0.0 {
        let blink = 0.5 + 0.5 * (g.time * 16.0).sin();
        let a = (pl.lock / LOCK).min(1.0);
        c.rrect_stroke(ox + 6.0, TOP_H + 4.0, HALF_W - 12.0, H - TOP_H - 10.0, 16.0, 8.0, hexa(RED, (0.4 + 0.6 * blink) * a));
    }
    // basılan düğme parlaması
    if let Some((i, t)) = pl.pressed {
        let r = op_buttons(p)[i];
        c.rrect(r.x, r.y, r.w, r.h, 22.0, hexa(WHITE, 0.45 * (t / 0.25)));
        c.rrect_stroke(r.x - 3.0, r.y - 3.0, r.w + 6.0, r.h + 6.0, 24.0, 5.0, hexa(light, t / 0.25));
    }
    if let Some((main, sub, col, left)) = &pl.msg {
        let a = (left / 0.3).min(1.0);
        let (bw, bh) = (900.0, if sub.is_empty() { 72.0 } else { 116.0 });
        let x = cx - bw / 2.0;
        let y = MID_B - bh - 10.0;
        c.rrect(x, y, bw, bh, 20.0, hexa(INK, 0.88 * a));
        c.rrect_stroke(x, y, bw, bh, 20.0, 4.0, hexa(*col, a));
        let mpx = fit(c, main, 40.0, bw - 40.0);
        c.text_outline(main, cx, y + 38.0, mpx, hexa(*col, a), hexa(INK, a), Align::Center);
        if !sub.is_empty() {
            let spx = fit(c, sub, 28.0, bw - 40.0);
            c.text(sub, cx, y + 86.0, spx, hexa(WHITE, a), Align::Center);
        }
    }
}

// ───────────────────────── geri sayım ─────────────────────────

fn draw_countdown(c: &mut Canvas, t: f32) {
    c.rect(0.0, TOP_H, W, H - TOP_H, hexa(0x020617, 0.6));
    let n = (COUNTDOWN - t).ceil().max(1.0) as u32;
    let k = t.fract();
    let s = 1.4 - 0.4 * k.min(1.0);
    c.text_outline(&n.to_string(), W / 2.0, 520.0, 260.0 * s, hexa(BRASS, 1.0 - k * 0.5), hex(INK), Align::Center);
    c.text_outline("İki kefeye hep aynı işlemi yap, x'i yalnız bırak!", W / 2.0, 720.0, 48.0, hex(WHITE), hex(INK), Align::Center);
}

// ───────────────────────── maç sonu ─────────────────────────

fn draw_over(c: &mut Canvas, g: &Game, t: f32) {
    c.rect(0.0, 0.0, W, H, hexa(0x020617, 0.92 * (t / 0.4).min(1.0)));
    let title = match g.winner() {
        Some(w) => (format!("{} KAZANDI!", P_NAMES[w]), P_COLORS[w].0),
        None => ("BERABERE!".to_string(), 0x64748B),
    };
    c.text_outline("SÜRE BİTTİ!", W / 2.0, 70.0, 56.0, hex(0xFF8C00), hex(INK), Align::Center);
    c.text_outline(&title.0, W / 2.0, 160.0, 104.0, hex(BRASS), hex(title.1), Align::Center);
    let d = g.difficulty;
    c.text(&format!("Mod: {} ({})  ·  {} sn", d.label(), d.subtitle(), g.duration), W / 2.0, 245.0, 34.0, hexa(WHITE, 0.85), Align::Center);
    for p in 0..2 {
        let pl = &g.players[p];
        let x = if p == 0 { W * 0.26 } else { W * 0.74 };
        let mut y = 330.0;
        c.text_outline(P_NAMES[p], x, y, 52.0, hex(P_COLORS[p].1), hex(INK), Align::Center);
        y += 80.0;
        c.text_outline(&format!("{} denklem çözüldü", pl.solved), x, y, 64.0, hex(WHITE), hex(INK), Align::Center);
        y += 76.0;
        for row in [
            format!("Puan: {}", pl.score),
            format!("En kısa yoldan çözülen: {}", pl.perfect),
            format!("Geçersiz hamle: {}", pl.wrong),
        ] {
            c.text(&row, x, y, 36.0, hex(WHITE), Align::Center);
            y += 48.0;
        }
        y += 14.0;
        let (advice, good) = g.end_message(p);
        c.text_outline(advice, x, y, 34.0, hex(if good { GREEN } else { 0xFF8C00 }), hex(INK), Align::Center);
        if !pl.mistakes.is_empty() {
            y += 46.0;
            c.text("Tekrar çalış:", x, y, 28.0, hexa(WHITE, 0.8), Align::Center);
            y += 38.0;
            for m in pl.mistakes.iter().rev().take(3) {
                let px = fit(c, m, 26.0, 860.0);
                c.text(m, x, y, px, hex(WHITE), Align::Center);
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
    c.background("menu", draw_menu_static);
    let b = Buttons::get();
    let rows = [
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

fn draw_menu_static(c: &mut Canvas) {
    c.clear(hex(SLATE));
    sparkles(c, 200, 0.9);
    magic_circle(c, W / 2.0, 200.0, 190.0, 0x818CF8, 0.18);
    // süs: iki yanda x kutuları ve taşlar
    for (i, q) in [v2(140.0, 150.0), v2(220.0, 150.0)].iter().enumerate() {
        draw_xbox(c, *q, 70.0, i % 2, 1.0);
    }
    for i in 0..3 {
        draw_stone(c, v2(120.0 + i as f32 * 44.0, 220.0), 0, 1.0);
    }
    for i in 0..4 {
        draw_stone(c, v2(W - 250.0 + i as f32 * 44.0, 150.0), 1, 1.0);
    }
    draw_balloon(c, v2(W - 150.0, 210.0), v2(W - 160.0, 290.0), 1.0, 0.0);
    c.text_outline("TERAZİ BÜYÜCÜSÜ", W / 2.0, 110.0, 108.0, hex(BRASS), hex(0x7C3AED), Align::Center);
    c.text_outline("Denklem Dengesi", W / 2.0, 200.0, 56.0, hex(0xC4B5FD), hex(INK), Align::Center);
    c.text("Her iki kefeye hep aynı işlemi yap: terazi dengede kalsın, x yalnız kalsın!", W / 2.0, 285.0, 36.0, hex(0x7DD3FC), Align::Center);
    c.text_outline("x kutusu = bilinmeyen   ·   taş = +1   ·   balon = −1", W / 2.0, 360.0, 42.0, hex(WHITE), hex(INK), Align::Center);
    let b = Buttons::get();
    let colors = [0x16A34A, 0x0284C7, 0x9333EA];
    for (i, d) in Difficulty::ALL.iter().enumerate() {
        let r = b.modes[i];
        let col = colors[i];
        c.vgrad(r.x, r.y, r.w, r.h, 30.0, hex(col), mix(hex(col), hex(0x000000), 0.45));
        c.rrect_stroke(r.x, r.y, r.w, r.h, 30.0, 5.0, hexa(WHITE, 0.9));
        c.text_outline(d.label(), r.cx(), r.y + 64.0, 70.0, hex(WHITE), hex(INK), Align::Center);
        c.text(d.subtitle(), r.cx(), r.y + 136.0, 34.0, hex(WHITE), Align::Center);
        let [d1, d2] = d.examples();
        c.text(d1, r.cx(), r.y + 198.0, 34.0, hex(0xFDE68A), Align::Center);
        c.text(d2, r.cx(), r.y + 246.0, 34.0, hex(0xFDE68A), Align::Center);
    }
    c.text("Sol yarı 1. oyuncu (mavi), sağ yarı 2. oyuncu (turuncu). Sol kefede x tek başına kalınca denklem çözülür: +100 puan.", W / 2.0, 800.0, 27.0, hexa(WHITE, 0.9), Align::Center);
    c.text("Olmayan taşı çıkarmak ya da eşit bölünmeyeni bölmek geçersizdir: terazi sarsılır, 1 sn bekletir.", W / 2.0, 845.0, 27.0, hexa(WHITE, 0.9), Align::Center);
    c.text("Süre bitince en çok denklem çözen kazanır.", W / 2.0, 890.0, 27.0, hexa(WHITE, 0.9), Align::Center);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::algebra::MAX_C;
    use crate::scale_physics::MAX_ANGLE;

    #[test]
    fn dugmeler_yarida_ve_alt_alanda() {
        for p in 0..2 {
            let ox = p as f32 * HALF_W;
            let mut all: Vec<Rect> = op_buttons(p).to_vec();
            all.push(reset_button(p));
            for (i, r) in all.iter().enumerate() {
                assert!(r.x >= ox && r.x + r.w <= ox + HALF_W, "{p} {i}");
                assert!(r.y >= MID_B && r.y + r.h <= H);
                // parmakla rahat dokunulur
                assert!(r.w >= 150.0 && r.h >= 120.0);
                for (j, o) in all.iter().enumerate() {
                    if i != j {
                        let overlap = r.x < o.x + o.w && o.x < r.x + r.w && r.y < o.y + o.h && o.y < r.y + r.h;
                        assert!(!overlap, "{i} {j}");
                    }
                }
            }
        }
    }

    #[test]
    fn menu_altta_ortada_ve_dugmelerle_cakismaz() {
        let m = Buttons::get().menu;
        assert!(m.y >= MID_B && m.y + m.h <= H);
        assert!(m.x < W / 2.0 && m.x + m.w > W / 2.0);
        for p in 0..2 {
            let mut all: Vec<Rect> = op_buttons(p).to_vec();
            all.push(reset_button(p));
            for r in all {
                assert!(r.x + r.w + 8.0 <= m.x || r.x >= m.x + m.w + 8.0, "{r:?}");
            }
        }
    }

    #[test]
    fn ust_bar_cakismaz() {
        let menu = Buttons::get().menu;
        for p in 0..2 {
            let (sb, cb) = top_rects(p);
            let ox = p as f32 * HALF_W;
            for r in [sb, cb] {
                assert!(r.x >= ox && r.x + r.w <= ox + HALF_W && r.y + r.h <= TOP_H);
                assert!(r.x + r.w <= 860.0 || r.x >= 1060.0, "süre kutusuyla çakışır");
                assert!(r.x + r.w <= menu.x || r.x >= menu.x + menu.w);
            }
        }
    }

    #[test]
    fn kefeler_yarida_ve_yuk_ust_bara_tasmaz() {
        for p in 0..2 {
            for a in [-MAX_ANGLE * 1.3, 0.0, MAX_ANGLE * 1.3] {
                let (l, r) = beam_ends(p, a);
                let ox = p as f32 * HALF_W;
                assert!(l.x - PLATE_W / 2.0 >= ox && r.x + PLATE_W / 2.0 <= ox + HALF_W);
                // olağan en ağır yük: 5 x kutusu + 24 taş
                let side = Side::new(5, MAX_C);
                for e in [l, r] {
                    let top = plate_top(e);
                    let hi = top + item_pos(side, Kind::Stone, MAX_C as usize - 1);
                    assert!(hi.y - SS / 2.0 > TOP_H, "{a}: {}", hi.y);
                    assert!(top.y + PLATE_H < MID_B);
                }
            }
        }
    }
}
