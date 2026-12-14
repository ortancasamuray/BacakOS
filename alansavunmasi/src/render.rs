//! Ekranlar: menü, üst savaş şeridi (kaleler, can barları, ortak görev kartı),
//! bölünmüş inşa alanı (iki 12 × 8 ızgara, düğmeler) ve maç sonu.
//!
//! Her şey 1920×1080'lik sanal düzlemde çizilir. Üst %25 (0–270) savaş
//! şeridi, alt %75 (270–1080) iki oyuncunun inşa alanıdır.

use crate::canvas::{hex, hexa, mix, v2, Align, Canvas, V2};
use crate::combat::{debris, flight, projectile, rise, ATTACK_TIME, IMPACT, MAX_HP};
use crate::game::{Game, State, Tri, CRUMBLE, INTRO, OVER_LOCK, P_COLORS, P_NAMES, StrokeKind};
use crate::geometry_eval::analyze;
use crate::grid::{Grid, GH, GW};
use crate::tasks::{Difficulty, Example, Tool};

pub const W: f32 = 1920.0;
pub const H: f32 = 1080.0;
pub const HALF_W: f32 = 960.0;
pub const STRIP_H: f32 = 270.0;
pub const CELL: f32 = 72.0;
const GRID_Y: f32 = 326.0;
const GRID_X: f32 = 48.0;
const BOARD: u32 = 0x1E293B;
const LINE: u32 = 0x475569;
const INK: u32 = 0x0B1120;
const WHITE: u32 = 0xFFFFFF;
const YELLOW: u32 = 0xFACC15;
const GROUND: f32 = 252.0;
/// Bir oyuncunun alt düğme sırasının genişliği.
const ROW_W: f32 = 820.0;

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
    pub live: Rect,
    pub mute: Rect,
    pub quit: Rect,
    pub menu: Rect,
    pub again: Rect,
    pub to_menu: Rect,
}

impl Buttons {
    pub const fn get() -> Self {
        Self {
            modes: [Rect::new(180.0, 430.0, 480.0, 290.0), Rect::new(720.0, 430.0, 480.0, 290.0), Rect::new(1260.0, 430.0, 480.0, 290.0)],
            live: Rect::new(W / 2.0 - 600.0, H - 112.0, 440.0, 84.0),
            mute: Rect::new(W / 2.0 - 140.0, H - 112.0, 280.0, 84.0),
            quit: Rect::new(W / 2.0 + 160.0, H - 112.0, 280.0, 84.0),
            menu: Rect::new(874.0, 928.0, 172.0, 124.0),
            again: Rect::new(W / 2.0 - 520.0, H - 160.0, 500.0, 120.0),
            to_menu: Rect::new(W / 2.0 + 20.0, H - 160.0, 500.0, 120.0),
        }
    }
    /// Düğme sırasının sol kenarı: sıralar dış kenarlara yaslanır, ortada
    /// MENÜ düğmesine yer kalır.
    fn row_x(p: usize) -> f32 {
        if p == 0 { 20.0 } else { W - 20.0 - ROW_W }
    }
    pub fn clear(p: usize) -> Rect {
        Rect::new(Self::row_x(p), 928.0, 210.0, 124.0)
    }
    pub fn tool(p: usize) -> Rect {
        Rect::new(Self::row_x(p) + 220.0, 928.0, 230.0, 124.0)
    }
    pub fn fire(p: usize) -> Rect {
        Rect::new(Self::row_x(p) + 460.0, 928.0, ROW_W - 460.0, 124.0)
    }
}

// ───────────────────────── ızgara yerleşimi ─────────────────────────

pub fn grid_origin(p: usize) -> V2 {
    v2(p as f32 * HALF_W + GRID_X, GRID_Y)
}

/// Dokunulan hücre (ızgara dışında `None`).
pub fn cell_at(p: usize, pos: V2) -> Option<(i32, i32)> {
    let o = grid_origin(p);
    let (fx, fy) = ((pos.x - o.x) / CELL, (pos.y - o.y) / CELL);
    (fx >= 0.0 && fy >= 0.0 && fx < GW as f32 && fy < GH as f32).then(|| (fx as i32, fy as i32))
}

/// Sürüklerken ızgaradan taşan parmak en yakın kenar hücresine sayılır.
pub fn cell_clamped(p: usize, pos: V2) -> (i32, i32) {
    let o = grid_origin(p);
    let x = ((pos.x - o.x) / CELL).floor().clamp(0.0, GW as f32 - 1.0) as i32;
    let y = ((pos.y - o.y) / CELL).floor().clamp(0.0, GH as f32 - 1.0) as i32;
    (x, y)
}

/// En yakın ızgara köşesi (ızgaranın yarım hücre dışına kadar kabul edilir).
pub fn corner_at(p: usize, pos: V2) -> Option<(i32, i32)> {
    let o = grid_origin(p);
    let (fx, fy) = ((pos.x - o.x) / CELL, (pos.y - o.y) / CELL);
    (fx >= -0.5 && fy >= -0.5 && fx <= GW as f32 + 0.5 && fy <= GH as f32 + 0.5).then(|| corner_clamped(p, pos))
}

pub fn corner_clamped(p: usize, pos: V2) -> (i32, i32) {
    let o = grid_origin(p);
    let x = ((pos.x - o.x) / CELL).round().clamp(0.0, GW as f32) as i32;
    let y = ((pos.y - o.y) / CELL).round().clamp(0.0, GH as f32) as i32;
    (x, y)
}

fn corner_pos(p: usize, c: (i32, i32)) -> V2 {
    let o = grid_origin(p);
    v2(o.x + c.0 as f32 * CELL, o.y + c.1 as f32 * CELL)
}

fn tri_pts(p: usize, t: Tri) -> [V2; 3] {
    [corner_pos(p, t.a), corner_pos(p, (t.b.0, t.a.1)), corner_pos(p, (t.a.0, t.b.1))]
}

fn castle_center(p: usize) -> V2 {
    v2(if p == 0 { 230.0 } else { W - 230.0 }, GROUND - 80.0)
}

pub fn draw(c: &mut Canvas, g: &Game) {
    match g.state {
        State::Menu => draw_menu(c, g),
        _ => {
            draw_play(c, g);
            if let State::MatchOver { winner, t } = g.state {
                draw_over(c, g, winner, t);
            }
        }
    }
}

// ───────────────────────── zemin ─────────────────────────

fn draw_background(c: &mut Canvas) {
    c.background("zemin", |c| {
        c.clear(hex(BOARD));
        // savaş şeridi: alacakaranlık göğü, tepeler, zemin
        c.vgrad(0.0, 0.0, W, STRIP_H, 0.0, hex(0x0B1026), hex(0x3B2F5C));
        for i in 0..40 {
            let x = ((i * 211) % 1900) as f32 + 10.0;
            let y = ((i * 67) % 150) as f32 + 10.0;
            c.circle(x, y, 1.5, hexa(WHITE, 0.45));
        }
        let mut hills = vec![v2(0.0, STRIP_H)];
        for i in 0..=24 {
            let x = i as f32 * 80.0;
            hills.push(v2(x, GROUND - 22.0 - ((i * 7 % 5) as f32) * 9.0));
        }
        hills.push(v2(W, STRIP_H));
        c.polygon(&hills, hex(0x1F3B2D));
        c.rect(0.0, GROUND, W, STRIP_H - GROUND, hex(0x2D4A36));
        // inşa alanı: mimar masası, ızgara kâğıdı
        c.rect(0.0, STRIP_H, W, 8.0, hex(0x0B0F19));
        for p in 0..2 {
            let ox = p as f32 * HALF_W;
            c.rect(ox, STRIP_H + 8.0, HALF_W, 4.0, hex(P_COLORS[p].0));
            let o = grid_origin(p);
            let (gw, gh) = (GW as f32 * CELL, GH as f32 * CELL);
            c.rrect(o.x - 10.0, o.y - 10.0, gw + 20.0, gh + 20.0, 12.0, hex(0x14203A));
            c.rect(o.x, o.y, gw, gh, hex(0x223153));
            for i in 0..=GW {
                let x = o.x + i as f32 * CELL;
                c.line(x, o.y, x, o.y + gh, if i % 4 == 0 { 3.0 } else { 2.0 }, hex(LINE));
            }
            for j in 0..=GH {
                let y = o.y + j as f32 * CELL;
                c.line(o.x, y, o.x + gw, y, if j % 4 == 0 { 3.0 } else { 2.0 }, hex(LINE));
            }
        }
        c.rect(W / 2.0 - 4.0, STRIP_H, 8.0, H - STRIP_H, hex(0x0B0F19));
    });
}

// ───────────────────────── kale ─────────────────────────

fn crenels(c: &mut Canvas, x: f32, y: f32, w: f32, col: u32) {
    let n = ((w / 18.0) as usize).max(2);
    let step = w / n as f32;
    for i in 0..n {
        if i % 2 == 0 {
            c.rect(x + i as f32 * step, y - 14.0, step, 14.0, hex(col));
        }
    }
}

/// Kale: `cx` orta, `ground` taban; `hp` 0–1 hasarı belirler.
fn draw_castle(c: &mut Canvas, cx: f32, ground: f32, p: usize, hp: f32, shake: f32, flash: f32, time: f32) {
    let (body, light) = P_COLORS[p];
    let sx = if shake > 0.0 { (time * 70.0).sin() * 9.0 * shake / 0.5 } else { 0.0 };
    let cx = cx + sx;
    let stone = 0x64748B;
    let dark = 0x475569;
    let dmg = 1.0 - hp;
    // yıkıldıkça kuleler kısalır
    let tower_h = 150.0 * (1.0 - dmg * 0.55);
    let keep_h = 128.0 * (1.0 - dmg * 0.6);
    let wall_h = 78.0 * (1.0 - dmg * 0.35);
    // sur
    c.rect(cx - 130.0, ground - wall_h, 260.0, wall_h, hex(stone));
    crenels(c, cx - 130.0, ground - wall_h, 260.0, stone);
    // ana kule
    c.rect(cx - 46.0, ground - keep_h, 92.0, keep_h, hex(dark));
    crenels(c, cx - 46.0, ground - keep_h, 92.0, dark);
    // yan kuleler
    for dx in [-130.0, 130.0 - 64.0] {
        c.rect(cx + dx, ground - tower_h, 64.0, tower_h, hex(stone));
        crenels(c, cx + dx, ground - tower_h, 64.0, stone);
        c.rect(cx + dx + 24.0, ground - tower_h + 34.0, 16.0, 26.0, hex(0x1E293B));
        c.rect(cx + dx, ground - tower_h + 6.0, 64.0, 8.0, hex(body));
    }
    // kapı
    c.rrect(cx - 26.0, ground - 54.0, 52.0, 54.0, 24.0, hex(0x1E1B18));
    c.rect(cx - 26.0, ground - 30.0, 52.0, 30.0, hex(0x1E1B18));
    // bayrak
    if hp > 0.0 {
        let fy = ground - keep_h - 14.0;
        c.rect(cx - 2.0, fy - 60.0, 4.0, 60.0, hex(0xE5E7EB));
        let wave = (time * 4.0).sin() * 5.0;
        c.polygon(&[v2(cx + 2.0, fy - 60.0), v2(cx + 50.0, fy - 50.0 + wave), v2(cx + 2.0, fy - 38.0)], hex(body));
    }
    // çatlaklar ve duman
    if dmg > 0.2 {
        c.polyline(&[(cx - 100.0, ground - wall_h + 10.0), (cx - 88.0, ground - wall_h + 30.0), (cx - 96.0, ground - wall_h + 48.0)], 3.0, hex(0x1E293B));
    }
    if dmg > 0.45 {
        c.polyline(&[(cx + 70.0, ground - wall_h + 6.0), (cx + 82.0, ground - wall_h + 28.0), (cx + 74.0, ground - 20.0)], 3.0, hex(0x1E293B));
        for i in 0..3 {
            let k = ((time * 0.5 + i as f32 / 3.0) % 1.0) as f32;
            c.circle(cx - 20.0 + i as f32 * 20.0 + k * 30.0, ground - keep_h - 20.0 - k * 70.0, 10.0 + k * 16.0, hexa(0x94A3B8, 0.45 * (1.0 - k)));
        }
    }
    if hp <= 0.0 {
        for i in 0..9 {
            let x = cx - 140.0 + i as f32 * 34.0;
            c.circle(x, ground - 8.0, 16.0 + (i % 3) as f32 * 4.0, hex(stone));
        }
    }
    if flash > 0.0 {
        c.rect(cx - 140.0, ground - tower_h - 20.0, 280.0, tower_h + 20.0, hexa(WHITE, flash / 0.25 * 0.5));
    }
    let _ = light;
}

fn draw_hp(c: &mut Canvas, g: &Game, p: usize) {
    let (body, light) = P_COLORS[p];
    let x = if p == 0 { 40.0 } else { W - 420.0 };
    let shown = g.castles[p].shown / MAX_HP;
    c.text_outline(P_NAMES[p], x, 28.0, 32.0, hex(light), hex(INK), Align::Left);
    let hp_txt = format!("{:.0} / 100", g.castles[p].hp);
    c.text_outline(&hp_txt, x + 380.0, 28.0, 30.0, hex(WHITE), hex(INK), Align::Right);
    c.rrect(x, 50.0, 380.0, 30.0, 15.0, hex(0x1F2937));
    if shown > 0.001 {
        let col = if shown > 0.5 { 0x22C55E } else if shown > 0.25 { 0xF59E0B } else { 0xEF4444 };
        c.rrect(x + 3.0, 53.0, 374.0 * shown, 24.0, 12.0, hex(col));
    }
    c.rrect_stroke(x, 50.0, 380.0, 30.0, 15.0, 3.0, hex(body));
}

// ───────────────────────── görev kartı ─────────────────────────

fn draw_card(c: &mut Canvas, g: &Game) {
    let slide = match g.state {
        State::TaskIntro { t } => {
            let k = (t / 0.45).min(1.0);
            (1.0 - k) * (1.0 - k) * -240.0
        }
        _ => 0.0,
    };
    let (x, y, w, h) = (560.0, 14.0 + slide, 800.0, 182.0);
    c.rrect(x + 6.0, y + 8.0, w, h, 22.0, hexa(0x000000, 0.45));
    c.vgrad(x, y, w, h, 22.0, hex(0xFEF3C7), hex(0xFCD98A));
    c.rrect_stroke(x, y, w, h, 22.0, 5.0, hex(0x7C4A1E));
    c.text(&format!("GÖREV {}  ·  {}", g.task_no, g.difficulty.label()), x + 26.0, y + 28.0, 26.0, hex(0x7C4A1E), Align::Left);
    let left = g.time_left();
    let urgent = left < 10.0 && g.state == State::Building;
    c.text(&format!("{}:{:02}", left as u32 / 60, left as u32 % 60), x + w - 26.0, y + 28.0, 28.0, hex(if urgent { 0xDC2626 } else { 0x7C4A1E }), Align::Right);
    if g.task.optimize() {
        c.rrect(x + w / 2.0 - 110.0, y + 12.0, 220.0, 34.0, 17.0, hex(0xDC2626));
        c.text("KRİTİK +10", x + w / 2.0, y + 29.0, 24.0, hex(WHITE), Align::Center);
    }
    let (l1, l2) = g.task.lines();
    c.text(&l1, x + w / 2.0, y + 86.0, 52.0, hex(0x1E293B), Align::Center);
    c.text(&l2, x + w / 2.0, y + 140.0, 42.0, hex(0x1E293B), Align::Center);
    let frac = left / g.difficulty.task_time();
    c.rrect(x + 24.0, y + h - 18.0, w - 48.0, 8.0, 4.0, hexa(0x7C4A1E, 0.25));
    c.rrect(x + 24.0, y + h - 18.0, (w - 48.0) * frac, 8.0, 4.0, hex(if urgent { 0xDC2626 } else { 0x7C4A1E }));
}

// ───────────────────────── inşa alanı ─────────────────────────

/// Blok görünümlü hücre (kenarları ışıklı/gölgeli).
fn block(c: &mut Canvas, x: f32, y: f32, s: f32, col: u32, light: u32, alpha: f32) {
    c.rect(x + 2.0, y + 2.0, s - 4.0, s - 4.0, hexa(col, alpha));
    c.rect(x + 2.0, y + 2.0, s - 4.0, 7.0, hexa(light, alpha));
    c.rect(x + 2.0, y + 2.0, 7.0, s - 4.0, hexa(light, alpha * 0.8));
    c.rect(x + 2.0, y + s - 9.0, s - 4.0, 7.0, hexa(mix_u(col, 0x000000, 0.35), alpha));
    c.rect(x + s - 9.0, y + 2.0, 7.0, s - 4.0, hexa(mix_u(col, 0x000000, 0.25), alpha));
}

fn mix_u(a: u32, b: u32, t: f32) -> u32 {
    let ch = |s: u32| {
        let x = ((a >> s) & 0xFF) as f32;
        let y = ((b >> s) & 0xFF) as f32;
        ((x + (y - x) * t).round() as u32) << s
    };
    ch(16) | ch(8) | ch(0)
}

fn draw_cells(c: &mut Canvas, p: usize, grid: &Grid, col: u32, light: u32, alpha: f32, off: V2) {
    let o = grid_origin(p);
    for (x, y) in grid.filled() {
        block(c, o.x + x as f32 * CELL + off.x, o.y + y as f32 * CELL + off.y, CELL, col, light, alpha);
    }
}

fn draw_tri(c: &mut Canvas, p: usize, t: Tri, col: u32, alpha: f32, off: V2, labels: bool) {
    let pts = tri_pts(p, t).map(|q| q + off);
    c.polygon(&pts, hexa(col, 0.6 * alpha));
    for i in 0..3 {
        c.seg(pts[i], pts[(i + 1) % 3], 5.0, hexa(WHITE, alpha));
    }
    // dik açı işareti
    let a = pts[0];
    let sx = (pts[1].x - a.x).signum() * 22.0;
    let sy = (pts[2].y - a.y).signum() * 22.0;
    if sx != 0.0 && sy != 0.0 {
        c.polyline(&[(a.x + sx, a.y), (a.x + sx, a.y + sy), (a.x, a.y + sy)], 3.0, hexa(WHITE, alpha));
    }
    if labels {
        let (w, h) = t.legs();
        if w > 0 {
            let m = (pts[0] + pts[1]) * 0.5;
            c.text_outline(&w.to_string(), m.x, m.y - sy.signum() * 30.0, 40.0, hex(YELLOW), hex(INK), Align::Center);
        }
        if h > 0 {
            let m = (pts[0] + pts[2]) * 0.5;
            c.text_outline(&h.to_string(), m.x - sx.signum() * 30.0, m.y, 40.0, hex(YELLOW), hex(INK), Align::Center);
        }
    }
}

/// 3B kule: şekil `depth` kadar sol üste doğru yükselir. Ara katmanlar düz
/// dolgu (hücre başına tek dikdörtgen), yalnız en üst kat kabartma bloktur;
/// tahtada büyük şekillerde de kare süresi düşük kalsın.
fn draw_tower(c: &mut Canvas, g: &Game, p: usize, depth: f32) {
    let (body, light) = P_COLORS[p];
    let b = &g.builders[p];
    let dir = v2(-0.45, -0.9);
    let o = grid_origin(p);
    let steps = 5;
    let tri = b.tri.filter(|_| b.tool == Tool::Triangle);
    for i in 0..=steps {
        let k = i as f32 / steps as f32;
        let off = dir * (depth * k);
        if i == steps {
            match tri {
                Some(t) => draw_tri(c, p, t, body, 1.0, off, false),
                None => draw_cells(c, p, &b.grid, body, light, 1.0, off),
            }
            continue;
        }
        let col = mix_u(body, 0x000000, 0.55 - 0.25 * k);
        match tri {
            Some(t) => c.polygon(&tri_pts(p, t).map(|q| q + off), hex(col)),
            None => {
                for (x, y) in b.grid.filled() {
                    c.rect(o.x + x as f32 * CELL + off.x, o.y + y as f32 * CELL + off.y, CELL, CELL, hex(col));
                }
            }
        }
    }
}

fn shape_center(g: &Game, p: usize) -> V2 {
    let b = &g.builders[p];
    if let (Some(t), Tool::Triangle) = (b.tri, b.tool) {
        let pts = tri_pts(p, t);
        return (pts[0] + pts[1] + pts[2]) * (1.0 / 3.0);
    }
    let o = grid_origin(p);
    let (mut sx, mut sy, mut n) = (0.0, 0.0, 0.0);
    for (x, y) in b.grid.filled() {
        sx += x as f32 + 0.5;
        sy += y as f32 + 0.5;
        n += 1.0;
    }
    if n == 0.0 {
        return o + v2(GW as f32 * CELL / 2.0, GH as f32 * CELL / 2.0);
    }
    v2(o.x + sx / n * CELL, o.y + sy / n * CELL)
}

fn draw_half(c: &mut Canvas, g: &Game, p: usize) {
    let (body, light) = P_COLORS[p];
    let b = &g.builders[p];
    let ox = p as f32 * HALF_W;
    let o = grid_origin(p);
    let (gw, gh) = (GW as f32 * CELL, GH as f32 * CELL);
    let attack = match g.state {
        State::AttackAnimation { attacker, t, .. } => Some((attacker, t)),
        _ => None,
    };

    // üst satır: canlı sayaç ve kilit
    let tri_mode = b.tool == Tool::Triangle;
    if g.live {
        let info = match b.tri {
            Some(t) if tri_mode => {
                let (w, h) = t.legs();
                let a2 = w * h;
                let area = if a2 % 2 == 0 { format!("{}", a2 / 2) } else { format!("{},5", a2 / 2) };
                format!("Alan: {w} × {h} ÷ 2 = {area} br²")
            }
            _ => {
                let a = analyze(&b.grid);
                let mut s = format!("Alan: {} br²   Çevre: {} br", a.area, a.perimeter);
                if a.components > 1 {
                    s.push_str(&format!("   ({} parça!)", a.components));
                }
                s
            }
        };
        c.text(&info, ox + GRID_X, 298.0, 30.0, hex(light), Align::Left);
    } else {
        c.text("Canlı sayaç kapalı: alanı kendin hesapla", ox + GRID_X, 298.0, 26.0, hexa(WHITE, 0.55), Align::Left);
    }
    if b.lock > 0.0 {
        c.text(&format!("KİLİTLİ {:.1} sn", b.lock).replace('.', ","), ox + HALF_W - 30.0, 298.0, 30.0, hex(0xFF6B6B), Align::Right);
    }

    // köşe noktaları (üçgen aracı)
    if tri_mode && g.state == State::Building {
        for j in 0..=GH {
            for i in 0..=GW {
                c.circle(o.x + i as f32 * CELL, o.y + j as f32 * CELL, 5.0, hexa(light, 0.75));
            }
        }
    }

    // çizim / kule
    match attack {
        Some((a, t)) if a == p => draw_tower(c, g, p, rise(t) * CELL * 0.5),
        _ => match b.tri {
            Some(t) if tri_mode => draw_tri(c, p, t, body, 1.0, v2(0.0, 0.0), true),
            _ => draw_cells(c, p, &b.grid, body, light, 1.0, v2(0.0, 0.0)),
        },
    }

    // dikdörtgen sürüklerken kenar ölçüleri
    if let Some(s) = b.stroke {
        if let StrokeKind::Rect { start } = s.kind {
            let (x0, x1) = (start.0.min(s.end.0), start.0.max(s.end.0));
            let (y0, y1) = (start.1.min(s.end.1), start.1.max(s.end.1));
            let (w, h) = (x1 - x0 + 1, y1 - y0 + 1);
            let rx = o.x + x0 as f32 * CELL;
            let ry = o.y + y0 as f32 * CELL;
            c.rrect_stroke(rx, ry, w as f32 * CELL, h as f32 * CELL, 4.0, 5.0, hex(YELLOW));
            let ty = if y0 == 0 { ry + 30.0 } else { ry - 26.0 };
            c.text_outline(&w.to_string(), rx + w as f32 * CELL / 2.0, ty, 42.0, hex(YELLOW), hex(INK), Align::Center);
            let tx = if x0 == 0 { rx + 30.0 } else { rx - 26.0 };
            c.text_outline(&h.to_string(), tx, ry + h as f32 * CELL / 2.0, 42.0, hex(YELLOW), hex(INK), Align::Center);
        }
    }

    // yıkılan yanlış şekil
    if let Some((grid, tri, t)) = &b.crumble {
        let k = t / CRUMBLE;
        let flash = *t < 0.3;
        let a = 1.0 - k;
        let mut rng = fastrand::Rng::with_seed(p as u64 * 977 + 3);
        if let Some(tr) = tri {
            let off = v2(0.0, if flash { 0.0 } else { (k * k) * 300.0 });
            draw_tri(c, p, *tr, 0xEF4444, a, off, false);
        }
        for (x, y) in grid.filled() {
            let delay = rng.f32() * 0.3;
            let kk = ((k - 0.2 - delay) / 0.6).clamp(0.0, 1.0);
            let off = v2((rng.f32() - 0.5) * 60.0 * kk, kk * kk * 420.0);
            let col = if flash && (t * 20.0) as i32 % 2 == 0 { 0xFFFFFF } else { 0xEF4444 };
            block(c, o.x + x as f32 * CELL + off.x, o.y + y as f32 * CELL + off.y, CELL, col, 0xFCA5A5, a);
        }
    }
    if b.lock > 0.0 {
        c.rect(o.x, o.y, gw, gh, hexa(0x7F1D1D, 0.25));
    }

    // giriş ya da rakip saldırırken ızgara karartılır
    match g.state {
        State::TaskIntro { t } => {
            c.rect(o.x, o.y, gw, gh, hexa(0x0B1120, 0.55));
            if let Some(r) = &g.reveal {
                match &r.example {
                    Example::Tri(w, h) => {
                        let tr = Tri { a: (1, 7), b: (1 + *w as i32, 7 - *h as i32) };
                        draw_tri(c, p, tr, 0x94A3B8, 1.0, v2(0.0, 0.0), true);
                    }
                    _ => {
                        if let Some(eg) = r.example_grid() {
                            draw_cells(c, p, &eg, 0x64748B, 0x94A3B8, 0.9, v2(0.0, 0.0));
                        }
                    }
                }
                c.rrect(o.x + 20.0, o.y + 12.0, gw - 40.0, 100.0, 16.0, hexa(INK, 0.9));
                c.text_outline("SÜRE DOLDU! Örnek çözüm:", o.x + gw / 2.0, o.y + 42.0, 38.0, hex(0xFF8C00), hex(INK), Align::Center);
                let (l1, l2) = r.lines();
                c.text(&format!("{l1} {l2}"), o.x + gw / 2.0, o.y + 86.0, 26.0, hex(WHITE), Align::Center);
                c.rrect(o.x + gw / 2.0 - 120.0, o.y + gh - 64.0, 240.0, 60.0, 16.0, hexa(INK, 0.9));
                c.text_outline(&r.example_text(), o.x + gw / 2.0, o.y + gh - 34.0, 40.0, hex(YELLOW), hex(INK), Align::Center);
            } else {
                let a = (1.0 - (t / INTRO)).clamp(0.3, 1.0);
                c.text_outline(&format!("GÖREV {}", g.task_no), o.x + gw / 2.0, o.y + gh / 2.0 - 30.0, 96.0, hexa(YELLOW, a), hexa(INK, a), Align::Center);
                c.text("Görev kartını oku!", o.x + gw / 2.0, o.y + gh / 2.0 + 50.0, 40.0, hexa(WHITE, a), Align::Center);
            }
        }
        State::AttackAnimation { attacker, .. } if attacker != p => {
            c.rect(o.x, o.y, gw, gh, hexa(0x0B1120, 0.45));
        }
        _ => {}
    }

    if let Some((m, col, left)) = &b.msg {
        let a = (left / 0.3).min(1.0);
        c.text_outline(m, o.x + gw / 2.0, o.y + gh / 2.0, 52.0, hexa(*col, a), hexa(INK, a), Align::Center);
    }

    // düğmeler
    let enabled = g.state == State::Building && b.lock <= 0.0;
    let al = if enabled { 1.0 } else { 0.4 };
    let r = Buttons::clear(p);
    c.vgrad(r.x, r.y, r.w, r.h, 22.0, hexa(0x64748B, al), hexa(0x334155, al));
    c.rrect_stroke(r.x, r.y, r.w, r.h, 22.0, 3.0, hexa(WHITE, 0.6 * al));
    c.text("TEMİZLE", r.cx(), r.cy(), 38.0, hexa(WHITE, al), Align::Center);
    let r = Buttons::tool(p);
    let multi = g.task.tools().len() > 1;
    c.vgrad(r.x, r.y, r.w, r.h, 22.0, hexa(0x1E3A5F, al), hexa(0x172554, al));
    c.rrect_stroke(r.x, r.y, r.w, r.h, 22.0, 3.0, hexa(WHITE, 0.6 * al));
    c.text(if multi { "ARAÇ (değiştir)" } else { "ARAÇ" }, r.cx(), r.y + 34.0, 24.0, hexa(0xBFDBFE, al), Align::Center);
    c.text(b.tool.label(), r.cx(), r.y + 82.0, 30.0, hexa(WHITE, al), Align::Center);
    let r = Buttons::fire(p);
    c.vgrad(r.x, r.y, r.w, r.h, 22.0, hexa(light, al), hexa(body, al));
    c.rrect_stroke(r.x, r.y, r.w, r.h, 22.0, 4.0, hexa(WHITE, al));
    let fpx = 33.0f32.min(33.0 * (r.w - 28.0) / c.text.measure("İNŞA ET / ATEŞLE!", 33.0).max(1.0));
    c.text_outline("İNŞA ET / ATEŞLE!", r.cx(), r.cy(), fpx, hexa(WHITE, al), hexa(INK, al), Align::Center);
}

fn draw_attack(c: &mut Canvas, g: &Game) {
    let State::AttackAnimation { attacker, crit, t } = g.state else { return };
    let (body, light) = P_COLORS[attacker];
    let from = shape_center(g, attacker) + v2(-0.45, -0.9) * (CELL * 0.5);
    let to = castle_center(1 - attacker);
    if let Some(k) = flight(t) {
        for i in (1..7).rev() {
            let q = projectile(from, to, k - i as f32 * 0.025);
            c.circle(q.x, q.y, 16.0 - i as f32 * 2.0, hexa(light, 0.5 - i as f32 * 0.06));
        }
        let q = projectile(from, to, k);
        c.circle(q.x, q.y, 24.0, hexa(light, 0.45));
        c.circle(q.x, q.y, 17.0, hex(0x78716C));
        c.circle(q.x - 5.0, q.y - 5.0, 6.0, hex(0xA8A29E));
        c.ring(q.x, q.y, 17.0, 3.0, hex(body));
    }
    if t >= IMPACT {
        let k = (t - IMPACT) / (ATTACK_TIME - IMPACT);
        for (q, a) in debris(to, k, 7) {
            c.circle(q.x, q.y, 8.0, hexa(0x78716C, a));
        }
        if k < 0.25 {
            c.circle(to.x, to.y, 60.0 + k * 300.0, hexa(0xFDE047, 0.6 * (1.0 - k * 4.0)));
        }
        let dmg = crate::combat::damage(crit);
        let txt = if crit { format!("KRİTİK −{dmg:.0}") } else { format!("−{dmg:.0}") };
        c.text_outline(&txt, to.x, 165.0 - k * 50.0, 64.0, hexa(if crit { 0xFDE047 } else { WHITE }, 1.0 - k * 0.6), hexa(0xB91C1C, 1.0 - k * 0.6), Align::Center);
    }
}

fn draw_play(c: &mut Canvas, g: &Game) {
    draw_background(c);
    for p in 0..2 {
        let cs = &g.castles[p];
        draw_castle(c, castle_center(p).x, GROUND, p, cs.shown / MAX_HP, cs.shake, cs.flash, g.time);
        draw_hp(c, g, p);
    }
    draw_card(c, g);
    for p in 0..2 {
        draw_half(c, g, p);
    }
    draw_attack(c, g);
    // MENÜ: altta, iki düğme sırasının ortasında
    let b = Buttons::get().menu;
    let armed = g.menu_armed > 0.0;
    c.rrect(b.x, b.y, b.w, b.h, 16.0, if armed { hexa(0xDC2626, 0.95) } else { hexa(0x334155, 0.95) });
    c.rrect_stroke(b.x, b.y, b.w, b.h, 16.0, 3.0, hexa(WHITE, 0.6));
    c.text(if armed { "EMİN MİSİN?" } else { "MENÜ" }, b.cx(), b.cy(), if armed { 24.0 } else { 32.0 }, hex(WHITE), Align::Center);
}

// ───────────────────────── maç sonu ─────────────────────────

fn draw_over(c: &mut Canvas, g: &Game, winner: usize, t: f32) {
    c.rect(0.0, 0.0, W, H, hexa(0x060A16, 0.9 * (t / 0.4).min(1.0)));
    c.text_outline(&format!("{} KAZANDI!", P_NAMES[winner]), W / 2.0, 110.0, 104.0, hex(YELLOW), hex(P_COLORS[winner].0), Align::Center);
    c.text(&format!("Mod: {} ({})  ·  {} görev", g.difficulty.label(), g.difficulty.subtitle(), g.task_no), W / 2.0, 200.0, 36.0, hexa(WHITE, 0.85), Align::Center);
    for p in 0..2 {
        let b = &g.builders[p];
        let x = if p == 0 { W * 0.26 } else { W * 0.74 };
        let mut y = 300.0;
        c.text_outline(P_NAMES[p], x, y, 56.0, hex(P_COLORS[p].1), hex(INK), Align::Center);
        y += 66.0;
        let (msg, more) = g.end_message(p, winner);
        c.text_outline(msg, x, y, 46.0, hex(if p == winner { YELLOW } else { 0xFF8C00 }), hex(INK), Align::Center);
        y += 48.0;
        if let Some(m) = more {
            c.text(m, x, y, 34.0, hex(0xFF8C00), Align::Center);
        }
        y += 56.0;
        for row in [
            format!("Kale canı: {:.0} / 100", g.castles[p].hp),
            format!("Doğru şekil: {}  (kritik {})", b.hits, b.crits),
            format!("Yanlış şekil: {}", b.wrong),
        ] {
            c.text(&row, x, y, 38.0, hex(WHITE), Align::Center);
            y += 52.0;
        }
        y += 10.0;
        if b.hits + b.wrong == 0 {
            c.text("Hiç şekil göndermedin!", x, y, 34.0, hex(0xFF8C00), Align::Center);
        } else if b.missed.is_empty() {
            c.text("Hiç yanlış yok!", x, y, 34.0, hex(0x7CFF6B), Align::Center);
        } else {
            c.text("Tekrar çalış:", x, y, 30.0, hex(0xFF8C00), Align::Center);
            y += 42.0;
            for m in b.missed.iter().rev().take(3) {
                c.text(m, x, y, 24.0, hex(WHITE), Align::Center);
                y += 36.0;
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
        (b.live, if g.live { "CANLI SAYAÇ: AÇIK" } else { "CANLI SAYAÇ: KAPALI" }, if g.live { 0x1C5A3E } else { 0x2A3140 }),
        (b.mute, if g.sound_on { "SES: AÇIK" } else { "SES: KAPALI" }, if g.sound_on { 0x1C5A3E } else { 0x2A3140 }),
        (b.quit, "ÇIKIŞ", 0xB91C1C),
    ];
    for (r, text, col) in rows {
        c.rrect(r.x, r.y, r.w, r.h, 20.0, hex(col));
        c.rrect_stroke(r.x, r.y, r.w, r.h, 20.0, 3.0, hexa(WHITE, 0.7));
        c.text(text, r.cx(), r.cy(), 32.0, hex(WHITE), Align::Center);
    }
}

fn draw_menu_static(c: &mut Canvas) {
    c.vgrad(0.0, 0.0, W, H, 0.0, hex(0x0F172A), hex(BOARD));
    // süs: köşelerde ızgara ve iki kale
    for i in 0..8 {
        for j in 0..4 {
            c.rrect_stroke(40.0 + i as f32 * 40.0, 120.0 + j as f32 * 40.0, 40.0, 40.0, 0.0, 1.5, hexa(LINE, 0.6));
            c.rrect_stroke(W - 360.0 + i as f32 * 40.0, 120.0 + j as f32 * 40.0, 40.0, 40.0, 0.0, 1.5, hexa(LINE, 0.6));
        }
    }
    for (x, y) in [(2, 1), (3, 1), (2, 2), (3, 2), (4, 2)] {
        block(c, 40.0 + x as f32 * 40.0, 120.0 + y as f32 * 40.0, 40.0, P_COLORS[0].0, P_COLORS[0].1, 1.0);
    }
    for (x, y) in [(3, 1), (4, 1), (5, 1), (4, 2)] {
        block(c, W - 360.0 + x as f32 * 40.0, 120.0 + y as f32 * 40.0, 40.0, P_COLORS[1].0, P_COLORS[1].1, 1.0);
    }
    draw_castle(c, 190.0, H - 16.0, 0, 1.0, 0.0, 0.0, 0.0);
    draw_castle(c, W - 190.0, H - 16.0, 1, 1.0, 0.0, 0.0, 0.0);
    c.text_outline("ALAN SAVUNMASI", W / 2.0, 110.0, 112.0, hex(WHITE), hex(0x0077FF), Align::Center);
    c.text_outline("Kale İnşası", W / 2.0, 205.0, 56.0, hex(0xFFB74D), hex(INK), Align::Center);
    c.text("Görevdeki şekli ızgarada çiz, İNŞA ET / ATEŞLE ile rakip kaleyi vur!", W / 2.0, 280.0, 38.0, hex(0x7DD3FC), Align::Center);
    c.text_outline("Alan = a × b      Çevre = 2 × (a + b)", W / 2.0, 355.0, 48.0, hex(YELLOW), hex(INK), Align::Center);
    let b = Buttons::get();
    let colors = [0x16A34A, 0x0284C7, 0x9333EA];
    for (i, d) in Difficulty::ALL.iter().enumerate() {
        let r = b.modes[i];
        let col = colors[i];
        c.vgrad(r.x, r.y, r.w, r.h, 30.0, hex(col), mix(hex(col), hex(0x000000), 0.45));
        c.rrect_stroke(r.x, r.y, r.w, r.h, 30.0, 5.0, hexa(WHITE, 0.9));
        c.text_outline(d.label(), r.cx(), r.y + 64.0, 70.0, hex(WHITE), hex(INK), Align::Center);
        c.text(d.subtitle(), r.cx(), r.y + 136.0, 32.0, hex(WHITE), Align::Center);
        let [d1, d2] = d.description();
        c.text(d1, r.cx(), r.y + 194.0, 28.0, hexa(WHITE, 0.9), Align::Center);
        c.text(d2, r.cx(), r.y + 234.0, 28.0, hexa(WHITE, 0.9), Align::Center);
    }
    c.text("Sol yarı 1. oyuncu (mavi), sağ yarı 2. oyuncu (turuncu). Parmağını sürükle: dikdörtgen tara ya da kare boya.", W / 2.0, 775.0, 28.0, hexa(WHITE, 0.9), Align::Center);
    c.text("Doğru şekil 25 hasar; en kısa çevre/en büyük alan ya da 3 sn altı +10 KRİTİK. Yanlış şekil 1,5 sn kilitler.", W / 2.0, 818.0, 28.0, hexa(WHITE, 0.9), Align::Center);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn menu_altta_ortada_ve_dugmelerle_cakismaz() {
        let m = Buttons::get().menu;
        assert!(m.y >= GRID_Y + GH as f32 * CELL && m.y + m.h <= H);
        assert!(m.x < W / 2.0 && m.x + m.w > W / 2.0);
        for p in 0..2 {
            let ox = p as f32 * HALF_W;
            for r in [Buttons::clear(p), Buttons::tool(p), Buttons::fire(p)] {
                assert!(r.x >= ox && r.x + r.w <= ox + HALF_W, "{r:?}");
                assert!(r.x + r.w + 8.0 <= m.x || r.x >= m.x + m.w + 8.0, "{r:?}");
            }
        }
    }
}
