//! Ekran yerleşimi (dokunma alanları) ve ekranların çizimi.
//!
//! Üst %55: arena (can/süper çubukları, tur, soru, dövüşçüler).
//! Alt %45: sol yarı 1. oyuncunun, sağ yarı 2. oyuncunun paneli; her
//! panelde 2×2 cevap düğmesi ve dış kenarda ÖZEL SALDIRI düğmesi.

use crate::combat::{Pose, COMBO_FOR_SUPER, MAX_HP, STUN_TIME};
use crate::game::{Effect, EffectKind, Exchange, Game, State, OVER_LOCK, P_COLORS, P_NAMES, ROUND_START_TIME, SPECIAL_CHARGE, SPECIAL_HIT_AT};
use crate::math_engine::Difficulty;
use crate::render::{draw_energy, draw_fighter, fighter_offset, hex, hexa, mix, Align, Canvas};

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Rect {
    pub fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self { x, y, w, h }
    }

    pub fn contains(&self, px: f32, py: f32) -> bool {
        px >= self.x && px < self.x + self.w && py >= self.y && py < self.y + self.h
    }

    pub fn cx(&self) -> f32 {
        self.x + self.w * 0.5
    }

    pub fn cy(&self) -> f32 {
        self.y + self.h * 0.5
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Layout {
    pub w: f32,
    pub h: f32,
    /// 1920×1080'e göre ölçek.
    pub s: f32,
    pub arena: Rect,
    pub panels: [Rect; 2],
    pub answers: [[Rect; 4]; 2],
    pub special: [Rect; 2],
    pub menu_modes: [Rect; 3],
    pub quit: Rect,
    pub pause: Rect,
    pub mute: Rect,
    pub over_buttons: [Rect; 2],
    pub fighter_x: [f32; 2],
    pub floor_y: f32,
    pub fighter_h: f32,
    pub question_y: f32,
}

impl Layout {
    pub fn new(w: f32, h: f32) -> Self {
        let s = (w / 1920.0).min(h / 1080.0);
        let arena_h = (h * 0.55).round();
        let arena = Rect::new(0.0, 0.0, w, arena_h);
        let pw = w / 2.0;
        let ph = h - arena_h;
        let panels = [Rect::new(0.0, arena_h, pw, ph), Rect::new(pw, arena_h, pw, ph)];

        let pad = 20.0 * s;
        let header = 70.0 * s;
        let gap = 18.0 * s;
        let mut answers = [[Rect::default(); 4]; 2];
        let mut special = [Rect::default(); 2];
        for p in 0..2 {
            let pr = panels[p];
            // Orta çizgiye yakın kenarda geniş boşluk: iki el çarpışmasın ve
            // alttaki MENÜ düğmesi panellerin arasına sığsın.
            let mid = 105.0 * s;
            let (lpad, rpad) = if p == 0 { (pad, mid) } else { (mid, pad) };
            let inner = Rect::new(pr.x + lpad, pr.y + header, pr.w - lpad - rpad, pr.h - header - pad);
            let sp_w = inner.w * 0.24;
            let (sp_x, grid_x) = if p == 0 { (inner.x, inner.x + sp_w + gap) } else { (inner.x + inner.w - sp_w, inner.x) };
            special[p] = Rect::new(sp_x, inner.y, sp_w, inner.h);
            let gw = inner.w - sp_w - gap;
            let bw = (gw - gap) / 2.0;
            let bh = (inner.h - gap) / 2.0;
            for i in 0..4 {
                let (cx, cy) = ((i % 2) as f32, (i / 2) as f32);
                answers[p][i] = Rect::new(grid_x + cx * (bw + gap), inner.y + cy * (bh + gap), bw, bh);
            }
        }

        let mw = w * 0.27;
        let mh = h * 0.30;
        let mgap = w * 0.035;
        let mx0 = (w - (3.0 * mw + 2.0 * mgap)) / 2.0;
        let mut menu_modes = [Rect::default(); 3];
        for (i, r) in menu_modes.iter_mut().enumerate() {
            *r = Rect::new(mx0 + i as f32 * (mw + mgap), h * 0.36, mw, mh);
        }

        let bw = 500.0 * s;
        let bh = 120.0 * s;
        Self {
            w,
            h,
            s,
            arena,
            panels,
            answers,
            special,
            menu_modes,
            quit: Rect::new(w / 2.0 + 15.0 * s, h - 104.0 * s, 280.0 * s, 84.0 * s),
            mute: Rect::new(w / 2.0 - 295.0 * s, h - 104.0 * s, 280.0 * s, 84.0 * s),
            pause: Rect::new(w / 2.0 - 88.0 * s, h - 84.0 * s, 176.0 * s, 64.0 * s),
            over_buttons: [Rect::new(w / 2.0 - bw - 30.0 * s, h - bh - 50.0 * s, bw, bh), Rect::new(w / 2.0 + 30.0 * s, h - bh - 50.0 * s, bw, bh)],
            fighter_x: [w * 0.22, w * 0.78],
            floor_y: arena_h * 0.955,
            fighter_h: h * 0.245,
            question_y: 214.0 * s,
        }
    }
}

const BG: u32 = 0x120C2E;
const WHITE: u32 = 0xFFFFFF;
const YELLOW: u32 = 0xFFD23F;
const GOOD: u32 = 0x2ECC40;
const BAD: u32 = 0xFF3B30;
const PANEL_BG: [u32; 2] = [0x0E1F45, 0x45140E];
const BTN_TOP: [u32; 2] = [0x4D9BFF, 0xFF7A52];
const BTN_BOT: [u32; 2] = [0x1C5BB8, 0xB8341A];

pub fn draw(c: &mut Canvas, g: &Game) {
    match g.state {
        State::Menu => draw_menu(c, g),
        _ => {
            draw_arena(c, g);
            draw_hud(c, g);
            let (sx, sy) = shake_offset(g);
            for e in &g.effects {
                draw_effect(c, e, sx, sy);
            }
            draw_panels(c, g);
            if !matches!(g.state, State::MatchOver { .. }) {
                draw_pause(c, g);
            }
            match g.state {
                State::RoundStart { t } => draw_round_start(c, g, t),
                State::RoundEnd { t, winner } => draw_round_end(c, g, t, winner),
                State::MatchOver { winner, t } => draw_match_over(c, g, winner, t),
                _ => {}
            }
        }
    }
}

// ───────────────────────── menü ─────────────────────────

fn draw_menu(c: &mut Canvas, g: &Game) {
    let l = g.layout;
    let s = l.s;
    c.background("menu", |c| draw_menu_static(c, l));
    // Sahne süsü: iki dövüşçü kenarlarda bekliyor.
    let demo = crate::combat::Fighter::new();
    draw_fighter(c, &demo, 0, l.w * 0.09, l.h * 0.33, l.h * 0.22, 1.0, g.time, 0.0);
    draw_fighter(c, &demo, 1, l.w * 0.91, l.h * 0.33, l.h * 0.22, -1.0, g.time, 1.7);

    let colors = [0x2ECC71, 0xF39C12, 0xE74C3C];
    for (i, d) in Difficulty::ALL.iter().enumerate() {
        let r = l.menu_modes[i];
        let bob = (g.time * 2.5 + i as f32).sin() * 5.0 * s;
        let col = colors[i];
        let d = *d;
        c.sprite(&format!("mode{i}"), r.w + 12.0 * s, r.h + 14.0 * s, r.x, r.y + bob, |c| {
            let (w, h) = (r.w, r.h);
            c.rrect(8.0 * s, 10.0 * s, w, h, 36.0 * s, hexa(0x000000, 0.35));
            c.vgrad(0.0, 0.0, w, h, 36.0 * s, mix(hex(col), hex(WHITE), 0.25), hex(col));
            c.rrect_stroke(3.0 * s, 3.0 * s, w - 6.0 * s, h - 6.0 * s, 34.0 * s, 6.0 * s, hex(WHITE));
            c.text_outline(d.label(), w / 2.0, h * 0.27, 92.0 * s, hex(WHITE), hex(0x202020), Align::Center);
            c.text(d.range_text(), w / 2.0, h * 0.58, 76.0 * s, hex(0x141414), Align::Center);
            c.text(d.description(), w / 2.0, h * 0.83, 32.0 * s, hex(0x141414), Align::Center);
        });
    }

    let m = l.mute;
    let on = g.sound_on;
    c.rrect(m.x, m.y, m.w, m.h, 20.0 * s, if on { hexa(0x2ECC71, 0.35) } else { hexa(0xFFFFFF, 0.12) });
    c.rrect_stroke(m.x, m.y, m.w, m.h, 20.0 * s, 3.0 * s, hexa(0xFFFFFF, 0.7));
    c.text(if on { "SES: AÇIK" } else { "SES: KAPALI" }, m.cx(), m.cy(), 38.0 * s, hex(WHITE), Align::Center);
}

fn draw_menu_static(c: &mut Canvas, l: Layout) {
    let s = l.s;
    c.clear(hex(BG));
    c.vgrad(0.0, 0.0, l.w, l.h, 0.0, hex(0x2A1B6B), hex(0x0D0824));
    c.text_outline("ÇARPIM DÖVÜŞÜ", l.w / 2.0, l.h * 0.13, 130.0 * s, hex(YELLOW), hex(0x3A1400), Align::Center);
    c.text("Çarpım tablosu ile iki kişilik dövüş — dokun ve başla!", l.w / 2.0, l.h * 0.255, 44.0 * s, hex(WHITE), Align::Center);

    let q = l.quit;
    c.rrect(q.x, q.y, q.w, q.h, 20.0 * s, hexa(0xFFFFFF, 0.12));
    c.rrect_stroke(q.x, q.y, q.w, q.h, 20.0 * s, 3.0 * s, hexa(0xFFFFFF, 0.7));
    c.text("ÇIKIŞ", q.cx(), q.cy(), 40.0 * s, hex(WHITE), Align::Center);

    let lines = [
        "Sol yarı 1. oyuncunun, sağ yarı 2. oyuncunun.  Doğru cevaba ilk dokunan saldırır!",
        "1,5 sn altı: AĞIR TEKME  •  1,5–3 sn: HIZLI YUMRUK  •  Rakip 0,5 sn içinde bilirse: BLOK!",
        "Yanlış cevap: 1,5 sn sersemleme   •   Üst üste 3 doğru: ÖZEL SALDIRI   •   2 turu alan kazanır",
    ];
    for (i, t) in lines.iter().enumerate() {
        c.text(t, l.w / 2.0, l.h * (0.725 + i as f32 * 0.06), 34.0 * s, hexa(WHITE, 0.92), Align::Center);
    }
}

// ───────────────────────── arena ─────────────────────────

fn shake_offset(g: &Game) -> (f32, f32) {
    if g.shake <= 0.0 {
        return (0.0, 0.0);
    }
    let a = g.shake * 30.0 * g.layout.s;
    ((g.time * 90.0).sin() * a, (g.time * 73.0).cos() * a * 0.6)
}

fn draw_arena(c: &mut Canvas, g: &Game) {
    let l = g.layout;
    let s = l.s;
    let a = l.arena;
    c.background("arena", |c| draw_arena_static(c, l));
    // Tribün ışıkları
    for i in 0..9 {
        let x = l.w * (0.06 + i as f32 * 0.11);
        let tw = 0.25 + 0.15 * (g.time * 1.3 + i as f32).sin();
        c.circle(x, a.h * 0.42, 10.0 * s, hexa(0xFFFFFF, tw));
    }
    let (sx, sy) = shake_offset(g);
    let gap = l.fighter_x[1] - l.fighter_x[0];
    let reach = l.fighter_h * 0.62;
    for p in 0..2 {
        let f = &g.fighters[p];
        let facing = if p == 0 { 1.0 } else { -1.0 };
        let (lunge, knock) = fighter_offset(f);
        // Hazır görsellerde ayak bileği gövdeye yakın: rakibe ulaşmak için daha çok atılır.
        let dash = if c.sprites[p].is_some() { 0.78 } else { 0.5 };
        let x = l.fighter_x[p] + facing * ((gap - reach) * dash * lunge - knock * l.fighter_h / 100.0) + sx;
        draw_fighter(c, f, p, x, l.floor_y + sy, l.fighter_h, facing, g.time, p as f32 * 1.7);
    }

    if let State::SpecialAttack { attacker, t, .. } = g.state {
        draw_special(c, g, attacker, t);
    }
}

/// Arena ve panellerin değişmeyen zemini (bir kez çizilir).
fn draw_arena_static(c: &mut Canvas, l: Layout) {
    let s = l.s;
    let a = l.arena;
    c.clear(hex(BG));
    c.vgrad(a.x, a.y, a.w, a.h, 0.0, hex(0x3B2A8C), hex(0x15103A));
    c.circle(l.w * 0.5, l.floor_y - l.fighter_h * 0.9, l.fighter_h * 0.55, hexa(0xFFE9A8, 0.10));
    let fy = l.floor_y;
    c.rect(0.0, fy, l.w, a.h - fy, hex(0x2B1F5E));
    c.rect(0.0, fy, l.w, 4.0 * s, hex(0x8C7BFF));
    for p in 0..2 {
        let pr = l.panels[p];
        c.rect(pr.x, pr.y, pr.w, pr.h, hex(PANEL_BG[p]));
        c.rect(pr.x, pr.y, pr.w, 6.0 * s, hex(P_COLORS[p]));
    }
}

fn draw_special(c: &mut Canvas, g: &Game, attacker: usize, t: f32) {
    let l = g.layout;
    let u = l.fighter_h / 100.0;
    let facing = if attacker == 0 { 1.0 } else { -1.0 };
    let color = if attacker == 0 { 0x5CE1FF } else { 0xFF5CF0 };
    // Arena kararır, dalga öne çıkar.
    let dark = if t < SPECIAL_HIT_AT { 0.35 * (t / 0.2).min(1.0) } else { 0.35 * (1.0 - (t - SPECIAL_HIT_AT) / 0.4).max(0.0) };
    c.rect(0.0, 0.0, l.w, l.arena.h, hexa(0x000000, dark));
    let start = (l.fighter_x[attacker] + facing * 40.0 * u, l.floor_y - 66.0 * u);
    let end = (l.fighter_x[1 - attacker], l.floor_y - 60.0 * u);
    if t < SPECIAL_CHARGE {
        let k = t / SPECIAL_CHARGE;
        draw_energy(c, start.0, start.1, (6.0 + 12.0 * k) * u, color, g.time);
    } else if t < SPECIAL_HIT_AT {
        let k = (t - SPECIAL_CHARGE) / (SPECIAL_HIT_AT - SPECIAL_CHARGE);
        let x = start.0 + (end.0 - start.0) * k;
        for i in 1..6 {
            let tx = x - facing * i as f32 * 22.0 * u;
            if (tx - start.0) * facing > 0.0 {
                c.circle(tx, start.1 + (g.time * 40.0 + i as f32).sin() * 2.0 * u, (16.0 - i as f32 * 2.4) * u, hexa(color, 0.45 / i as f32));
            }
        }
        draw_energy(c, x, start.1, 18.0 * u, color, g.time);
    } else {
        let k = ((t - SPECIAL_HIT_AT) / 0.5).min(1.0);
        for i in 0..3 {
            c.ring(end.0, end.1, (20.0 + 70.0 * k + i as f32 * 14.0) * u, (6.0 * (1.0 - k) + 1.0) * u, hexa(color, (1.0 - k) * 0.9));
        }
    }
}

fn draw_effect(c: &mut Canvas, e: &Effect, sx: f32, sy: f32) {
    let k = e.t / e.dur;
    match &e.kind {
        EffectKind::Text { text, size, color } => {
            let alpha = if k > 0.7 { 1.0 - (k - 0.7) / 0.3 } else { 1.0 };
            let pop = if k < 0.12 { 0.7 + 0.3 * k / 0.12 } else { 1.0 };
            let y = e.y - k * size * 1.1;
            c.text_outline(text, e.x + sx, y + sy, size * pop, hexa(*color, alpha), hexa(0x101010, alpha), Align::Center);
        }
        EffectKind::Burst { color, radius } => {
            let r = radius * (0.3 + k);
            let alpha = 1.0 - k;
            c.star(e.x + sx, e.y + sy, r, r * 0.45, 8, k * 0.6, hexa(*color, alpha * 0.85));
            c.ring(e.x + sx, e.y + sy, r * 1.1, 6.0, hexa(WHITE, alpha));
        }
    }
}

// ───────────────────────── üst gösterge ─────────────────────────

fn draw_hud(c: &mut Canvas, g: &Game) {
    let l = g.layout;
    let s = l.s;
    let margin = 24.0 * s;
    let bar_w = l.w / 2.0 - margin - 120.0 * s;
    let bar_h = 50.0 * s;
    for p in 0..2 {
        let f = &g.fighters[p];
        let x = if p == 0 { margin } else { l.w - margin - bar_w };
        let y = 18.0 * s;
        c.rrect(x - 4.0 * s, y - 4.0 * s, bar_w + 8.0 * s, bar_h + 8.0 * s, 14.0 * s, hex(0x0A0A14));
        c.rrect(x, y, bar_w, bar_h, 11.0 * s, hex(0x3A1010));
        let ratio = (f.hp / MAX_HP).clamp(0.0, 1.0);
        let ghost = (f.shown_hp / MAX_HP).clamp(0.0, 1.0);
        let col = if ratio > 0.5 { 0x3DDC5A } else if ratio > 0.25 { 0xFFD23F } else { 0xFF4136 };
        // 1. oyuncu çubuğu ortaya doğru, 2. oyuncu dışa doğru boşalır (klasik dövüş düzeni)
        let fill = |c: &mut Canvas, r: f32, color| {
            let w = bar_w * r;
            let fx = if p == 0 { x + bar_w - w } else { x };
            if w > 1.0 {
                c.rrect(fx, y, w, bar_h, 11.0 * s, color);
            }
        };
        fill(c, ghost, hexa(WHITE, 0.85));
        fill(c, ratio, hex(col));
        c.rrect_stroke(x, y, bar_w, bar_h, 11.0 * s, 3.0 * s, hex(WHITE));
        let hp_txt = format!("{}", f.hp.ceil() as i32);
        let (tx, al) = if p == 0 { (x + 18.0 * s, Align::Left) } else { (x + bar_w - 18.0 * s, Align::Right) };
        c.text_outline(&hp_txt, tx, y + bar_h / 2.0, 36.0 * s, hex(WHITE), hex(0x101010), al);

        // İsim + tur pulları
        let ny = 98.0 * s;
        let (nx, nal) = if p == 0 { (x, Align::Left) } else { (x + bar_w, Align::Right) };
        c.text_outline(P_NAMES[p], nx, ny, 36.0 * s, hex(P_COLORS[p]), hex(WHITE), nal);
        for i in 0..2 {
            let off = (bar_w - 40.0 * s - i as f32 * 52.0 * s) * if p == 0 { 1.0 } else { -1.0 };
            let px = if p == 0 { x + off } else { x + bar_w + off };
            let won = f.round_wins > i;
            c.circle(px, ny, 19.0 * s, hex(0x0A0A14));
            c.circle(px, ny, 15.0 * s, if won { hex(YELLOW) } else { hex(0x3A3A55) });
            if won {
                c.star(px, ny, 11.0 * s, 5.0 * s, 5, 0.0, hex(0xFF8C00));
            }
        }

        // Süper güç çubuğu: 3 dilim
        let sy = 132.0 * s;
        let sw = l.w * 0.2;
        let sh = 26.0 * s;
        let sx0 = if p == 0 { x + 210.0 * s } else { x + bar_w - 210.0 * s - sw };
        let ready = f.super_ready();
        let (lx, lal) = if p == 0 { (x, Align::Left) } else { (x + bar_w, Align::Right) };
        c.text("SÜPER", lx, sy + sh / 2.0, 30.0 * s, if ready { hex(YELLOW) } else { hexa(WHITE, 0.8) }, lal);
        let seg = (sw - 2.0 * 6.0 * s) / COMBO_FOR_SUPER as f32;
        for i in 0..COMBO_FOR_SUPER {
            let idx = if p == 0 { i } else { COMBO_FOR_SUPER - 1 - i };
            let rx = sx0 + i as f32 * (seg + 6.0 * s);
            let on = f.super_meter > idx;
            let col = if ready {
                mix(hex(YELLOW), hex(WHITE), ((g.time * 8.0).sin() * 0.5 + 0.5) * 0.6)
            } else if on {
                hex(0x5CE1FF)
            } else {
                hex(0x2A2A44)
            };
            c.rrect(rx, sy, seg, sh, 7.0 * s, col);
            c.rrect_stroke(rx, sy, seg, sh, 7.0 * s, 2.0 * s, hexa(WHITE, 0.8));
        }
    }

    // Orta: tur sayacı
    let cx = l.w / 2.0;
    let cy = 100.0 * s;
    let low = g.round_timer < 10.0;
    c.circle(cx, cy, 50.0 * s, hex(0x0A0A14));
    c.circle(cx, cy, 44.0 * s, if low { hex(0x7A1010) } else { hex(0x241A55) });
    c.text_outline(&format!("{}", g.round_timer.ceil() as i32), cx, cy, 52.0 * s, hex(WHITE), hex(0x101010), Align::Center);
    c.text(&format!("TUR {}", g.round), cx, cy + 66.0 * s, 28.0 * s, hex(YELLOW), Align::Center);

    // Soru kutusu
    let show_q = g.state == State::Fighting;
    if let (true, Some(q)) = (show_q, &g.question) {
        let qy = l.question_y + 20.0 * s;
        let qw = 560.0 * s;
        let qh = 116.0 * s;
        let block = matches!(g.exchange, Exchange::BlockWindow { .. });
        let border = if block { mix(hex(WHITE), hex(0x5CE1FF), (g.time * 20.0).sin() * 0.5 + 0.5) } else { hex(WHITE) };
        c.rrect(cx - qw / 2.0 + 6.0 * s, qy - qh / 2.0 + 8.0 * s, qw, qh, 26.0 * s, hexa(0x000000, 0.4));
        c.rrect(cx - qw / 2.0, qy - qh / 2.0, qw, qh, 26.0 * s, hex(0xFFFDF2));
        c.rrect_stroke(cx - qw / 2.0, qy - qh / 2.0, qw, qh, 26.0 * s, 6.0 * s, border);
        let txt = format!("{} = ?", q.fact.text());
        c.text(&txt, cx, qy, 92.0 * s, hex(0x141414), Align::Center);
        if q.is_review {
            let bw = 190.0 * s;
            c.rrect(cx - bw / 2.0, qy - qh / 2.0 - 22.0 * s, bw, 40.0 * s, 20.0 * s, hex(0xFF8C00));
            c.text("TEKRAR", cx, qy - qh / 2.0 - 2.0 * s, 28.0 * s, hex(WHITE), Align::Center);
        }
    }
}

fn draw_pause(c: &mut Canvas, g: &Game) {
    let l = g.layout;
    let s = l.s;
    let r = l.pause;
    let armed = g.pause_armed > 0.0;
    c.rrect(r.x, r.y, r.w, r.h, 14.0 * s, if armed { hex(0xC0392B) } else { hex(0x2A2A44) });
    c.rrect_stroke(r.x, r.y, r.w, r.h, 14.0 * s, 3.0 * s, hexa(WHITE, 0.8));
    c.text(if armed { "EMİN MİSİN?" } else { "MENÜ" }, r.cx(), r.cy(), if armed { 26.0 * s } else { 32.0 * s }, hex(WHITE), Align::Center);
}

// ───────────────────────── paneller ─────────────────────────

fn draw_panels(c: &mut Canvas, g: &Game) {
    let l = g.layout;
    let s = l.s;
    let active = g.state == State::Fighting;
    let q = g.question.as_ref();
    for p in 0..2 {
        let pr = l.panels[p];
        let f = &g.fighters[p];

        // Başlık: isim dış kenarda, sorunun kopyası iç kenarda
        let hy = pr.y + 42.0 * s;
        let (nx, nal, qx, qal) = if p == 0 {
            (pr.x + 24.0 * s, Align::Left, pr.x + pr.w - 40.0 * s, Align::Right)
        } else {
            (pr.x + pr.w - 24.0 * s, Align::Right, pr.x + 40.0 * s, Align::Left)
        };
        c.text(P_NAMES[p], nx, hy, 38.0 * s, hex(P_COLORS[p]), nal);
        let in_block_window = matches!(g.exchange, Exchange::BlockWindow { attacker, blocked: false, .. } if attacker != p) && active;
        if in_block_window && !f.is_stunned() {
            let blink = (g.time * 16.0).sin() > 0.0;
            c.text("ÇABUK! BLOK İÇİN CEVAPLA", qx, hy, 36.0 * s, if blink { hex(0x5CE1FF) } else { hex(WHITE) }, qal);
        } else if let (Some(q), true) = (q, active) {
            c.text(&format!("{} = ?", q.fact.text()), qx, hy, 46.0 * s, hex(WHITE), qal);
        }

        let can_press = active && matches!(g.exchange, Exchange::Asking | Exchange::BlockWindow { .. }) && !g.answered[p] && !f.is_stunned();
        for i in 0..4 {
            let r = l.answers[p][i];
            let (flash_t, flash_ok) = g.button_flash[p][i];
            // 0 basılabilir, 1 soluk, 2 doğru, 3 yanlış
            let variant = if flash_t > 0.0 { if flash_ok { 2 } else { 3 } } else if can_press { 0 } else { 1 };
            let label = match (q, active) {
                (Some(q), true) => q.options[p][i].to_string(),
                _ => "?".to_string(),
            };
            let key = format!("btn{p}:{label}:{variant}");
            c.sprite(&key, r.w + 12.0 * s, r.h + 16.0 * s, r.x, r.y, |c| draw_answer_button(c, p, r.w, r.h, s, &label, variant));
        }

        // Grid üzerine durum katmanı
        let g0 = l.answers[p][0];
        let g3 = l.answers[p][3];
        let grid = (g0.x, g0.y, g3.x + g3.w - g0.x, g3.y + g3.h - g0.y);
        if f.is_stunned() && matches!(g.state, State::Fighting | State::SpecialAttack { .. }) {
            c.rrect(grid.0, grid.1, grid.2, grid.3, 28.0 * s, hexa(0x000000, 0.62));
            let cx = grid.0 + grid.2 / 2.0;
            let cy = grid.1 + grid.3 / 2.0;
            c.text_outline("SERSEMLEDİN!", cx, cy - 30.0 * s, 64.0 * s, hex(YELLOW), hex(0x101010), Align::Center);
            for k in 0..3 {
                let a = g.time * 5.0 + k as f32 * 2.09;
                c.star(cx + a.cos() * 220.0 * s, cy - 30.0 * s + a.sin() * 30.0 * s, 22.0 * s, 9.0 * s, 5, a, hex(0xFFE45C));
            }
            let bw = grid.2 * 0.6;
            let k = f.stun / STUN_TIME;
            c.rrect(cx - bw / 2.0, cy + 40.0 * s, bw, 24.0 * s, 12.0 * s, hexa(WHITE, 0.25));
            c.rrect(cx - bw / 2.0, cy + 40.0 * s, bw * k, 24.0 * s, 12.0 * s, hex(YELLOW));
        } else if g.answered[p] && active {
            c.rrect(grid.0, grid.1, grid.2, grid.3, 28.0 * s, hexa(0x000000, 0.35));
            let txt = if matches!(f.pose, Pose::Block) { "BLOK!" } else { "DOĞRU!" };
            c.text_outline(txt, grid.0 + grid.2 / 2.0, grid.1 + grid.3 / 2.0, 90.0 * s, hex(0x7CFF6B), hex(0x0B3A0B), Align::Center);
        }

        draw_special_button(c, g, p);
    }
    // Orta ayırıcı
    let pr = l.panels[1];
    c.rect(pr.x - 4.0 * s, pr.y, 8.0 * s, pr.h, hex(WHITE));
}

fn draw_answer_button(c: &mut Canvas, p: usize, w: f32, h: f32, s: f32, label: &str, variant: u8) {
    let (top, bot) = match variant {
        2 | 3 => {
            let col = if variant == 2 { GOOD } else { BAD };
            (hex(col), mix(hex(col), hex(0x000000), 0.25))
        }
        0 => (hex(BTN_TOP[p]), hex(BTN_BOT[p])),
        _ => (mix(hex(BTN_TOP[p]), hex(0x30303A), 0.6), mix(hex(BTN_BOT[p]), hex(0x20202A), 0.6)),
    };
    let press = if variant >= 2 { 4.0 * s } else { 0.0 };
    let bright = variant != 1;
    c.rrect(6.0 * s, 9.0 * s, w, h, 28.0 * s, hexa(0x000000, 0.45));
    c.vgrad(press, press, w, h, 28.0 * s, top, bot);
    c.rrect_stroke(press + 2.5 * s, press + 2.5 * s, w - 5.0 * s, h - 5.0 * s, 26.0 * s, 5.0 * s, hexa(WHITE, if bright { 1.0 } else { 0.4 }));
    let px = (h * 0.6).min(130.0 * s);
    c.text_outline(label, w / 2.0 + press, h / 2.0 + press, px, hexa(WHITE, if bright { 1.0 } else { 0.6 }), hexa(0x101010, 0.9), Align::Center);
}

fn draw_special_button(c: &mut Canvas, g: &Game, p: usize) {
    let l = g.layout;
    let s = l.s;
    let r = l.special[p];
    let f = &g.fighters[p];
    let ready = f.super_ready();
    let usable = ready && g.state == State::Fighting && g.exchange == Exchange::Asking && !f.is_stunned();
    let rad = 30.0 * s;
    c.rrect(r.x + 6.0 * s, r.y + 9.0 * s, r.w, r.h, rad, hexa(0x000000, 0.45));
    if ready {
        let pulse = (g.time * 6.0).sin() * 0.5 + 0.5;
        // Parlama halkaları
        for i in 0..3 {
            let grow = (i as f32 * 8.0 + pulse * 10.0) * s;
            c.rrect_stroke(r.x - grow, r.y - grow, r.w + grow * 2.0, r.h + grow * 2.0, rad + grow, 4.0 * s, hexa(YELLOW, 0.5 - i as f32 * 0.15));
        }
        c.vgrad(r.x, r.y, r.w, r.h, rad, mix(hex(0xFFF3A0), hex(WHITE), pulse * 0.5), hex(0xFF9F1C));
        c.rrect_stroke(r.x, r.y, r.w, r.h, rad, 6.0 * s, hex(WHITE));
        let alpha = if usable { 1.0 } else { 0.55 };
        draw_energy(c, r.cx(), r.y + r.h * 0.3, 26.0 * s, if p == 0 { 0x5CE1FF } else { 0xFF5CF0 }, g.time);
        c.text_outline("ÖZEL", r.cx(), r.y + r.h * 0.62, 50.0 * s, hexa(WHITE, alpha), hexa(0x5A1F00, alpha), Align::Center);
        c.text_outline("SALDIRI", r.cx(), r.y + r.h * 0.8, 40.0 * s, hexa(WHITE, alpha), hexa(0x5A1F00, alpha), Align::Center);
    } else {
        let meter = f.super_meter;
        c.sprite(&format!("sp{p}:{meter}"), r.w + 1.0, r.h + 1.0, r.x, r.y, |c| {
            let (w, h) = (r.w, r.h);
            c.vgrad(0.0, 0.0, w, h, rad, hex(0x3A3A4E), hex(0x24242F));
            c.rrect_stroke(2.0 * s, 2.0 * s, w - 4.0 * s, h - 4.0 * s, rad, 4.0 * s, hexa(WHITE, 0.35));
            c.text("ÖZEL", w / 2.0, h * 0.16, 38.0 * s, hexa(WHITE, 0.6), Align::Center);
            // Dikey dolum: alttan yukarı 3 dilim
            let seg_h = h * 0.17;
            for i in 0..COMBO_FOR_SUPER {
                let y = h * 0.86 - (i + 1) as f32 * (seg_h + 8.0 * s);
                let on = meter > i;
                c.rrect(w * 0.2, y, w * 0.6, seg_h, 10.0 * s, if on { hex(0x5CE1FF) } else { hexa(WHITE, 0.12) });
            }
            c.text(&format!("{}/{}", meter, COMBO_FOR_SUPER), w / 2.0, h * 0.93, 30.0 * s, hexa(WHITE, 0.7), Align::Center);
        });
    }
}

// ───────────────────────── tur başı / sonu / maç sonu ─────────────────────────

fn banner(c: &mut Canvas, g: &Game, text: &str, y: f32, px: f32, color: u32, appear: f32) {
    let l = g.layout;
    let pop = if appear < 0.15 { 0.6 + 0.4 * appear / 0.15 } else { 1.0 };
    c.text_outline(text, l.w / 2.0, y, px * l.s * pop, hex(color), hex(0x1A0A00), Align::Center);
}

fn draw_round_start(c: &mut Canvas, g: &Game, t: f32) {
    let l = g.layout;
    c.rect(0.0, 0.0, l.w, l.arena.h, hexa(0x000000, 0.35));
    let y = l.arena.h * 0.48;
    if t < ROUND_START_TIME * 0.55 {
        let last = g.fighters.iter().all(|f| f.round_wins == 1);
        let txt = if last { "SON TUR".to_string() } else { format!("TUR {}", g.round) };
        banner(c, g, &txt, y, 150.0, YELLOW, t);
        c.text(&format!("{}  •  {}", g.difficulty.label(), g.difficulty.description()), l.w / 2.0, y + 110.0 * l.s, 40.0 * l.s, hex(WHITE), Align::Center);
    } else {
        banner(c, g, "DÖVÜŞ!", y, 190.0, 0xFF5A36, t - ROUND_START_TIME * 0.55);
    }
}

fn draw_round_end(c: &mut Canvas, g: &Game, t: f32, winner: Option<usize>) {
    let l = g.layout;
    c.rect(0.0, 0.0, l.w, l.arena.h, hexa(0x000000, 0.3 * (t / 0.3).min(1.0)));
    let y = l.arena.h * 0.42;
    match winner {
        Some(w) => {
            banner(c, g, "TUR BİTTİ!", y, 130.0, YELLOW, t);
            if t > 0.5 {
                c.text_outline(&format!("{} TURU ALDI", P_NAMES[w]), l.w / 2.0, y + 120.0 * l.s, 64.0 * l.s, hex(P_COLORS[w]), hex(WHITE), Align::Center);
            }
        }
        None => banner(c, g, "BERABERE!", y, 130.0, YELLOW, t),
    }
}

fn draw_match_over(c: &mut Canvas, g: &Game, winner: usize, t: f32) {
    let l = g.layout;
    let s = l.s;
    c.rect(0.0, 0.0, l.w, l.h, hexa(0x0A0620, 0.86 * (t / 0.4).min(1.0)));
    c.text_outline(&format!("{} KAZANDI!", P_NAMES[winner]), l.w / 2.0, l.h * 0.1, 120.0 * s, hex(YELLOW), hex(P_COLORS[winner]), Align::Center);
    c.text(&format!("Mod: {} ({})", g.difficulty.label(), g.difficulty.range_text()), l.w / 2.0, l.h * 0.19, 38.0 * s, hexa(WHITE, 0.85), Align::Center);

    // Kazanan ortada zafer pozunda
    let f = &g.fighters[winner];
    draw_fighter(c, f, winner, l.w / 2.0, l.h * 0.62, l.h * 0.33, if winner == 0 { 1.0 } else { -1.0 }, g.time, 0.0);
    for i in 0..10 {
        let a = g.time * 0.8 + i as f32 * 0.628;
        let r = l.h * 0.22;
        c.star(l.w / 2.0 + a.cos() * r * 1.4, l.h * 0.45 + a.sin() * r * 0.6, 14.0 * s, 6.0 * s, 5, a, hexa(YELLOW, 0.8));
    }

    for p in 0..2 {
        let st = &g.fighters[p].stats;
        let x = if p == 0 { l.w * 0.2 } else { l.w * 0.8 };
        let mut y = l.h * 0.27;
        c.text_outline(P_NAMES[p], x, y, 54.0 * s, hex(P_COLORS[p]), hex(WHITE), Align::Center);
        y += 62.0 * s;
        let (msg, more) = g.end_message(p, winner);
        let col = if p == winner { YELLOW } else { 0xFF8C00 };
        c.text_outline(msg, x, y, 44.0 * s, hex(col), hex(0x101010), Align::Center);
        y += 50.0 * s;
        if let Some(m) = more {
            c.text(m, x, y, 36.0 * s, hex(0xFF8C00), Align::Center);
        }
        y += 58.0 * s;
        let total = st.correct + st.wrong;
        let acc = if total > 0 { st.correct * 100 / total } else { 0 };
        let rows = [
            format!("Doğru: {}", st.correct),
            format!("Yanlış: {}", st.wrong),
            format!("Başarı: %{}", acc),
            format!("En uzun seri: {}", st.best_streak),
            match st.fastest {
                Some(f) => format!("En hızlı: {:.1} sn", f),
                None => "En hızlı: —".into(),
            },
        ];
        for row in rows {
            c.text(&row, x, y, 38.0 * s, hex(WHITE), Align::Center);
            y += 50.0 * s;
        }
        y += 14.0 * s;
        if st.correct + st.wrong == 0 {
            c.text("Hiç cevap vermedin!", x, y, 36.0 * s, hex(0xFF8C00), Align::Center);
        } else if st.missed.is_empty() {
            c.text("Hiç yanlış yok!", x, y, 36.0 * s, hex(0x7CFF6B), Align::Center);
        } else {
            c.text("Tekrar çalış:", x, y, 36.0 * s, hex(0xFF8C00), Align::Center);
            y += 50.0 * s;
            let items: Vec<String> = st.missed.iter().take(6).map(|&(a, b)| format!("{}×{}={}", a, b, a * b)).collect();
            for chunk in items.chunks(2) {
                c.text(&chunk.join("    "), x, y, 36.0 * s, hex(WHITE), Align::Center);
                y += 46.0 * s;
            }
        }
    }

    let enabled = t >= OVER_LOCK;
    for (i, label) in ["TEKRAR OYNA", "ANA MENÜ"].iter().enumerate() {
        let r = l.over_buttons[i];
        let col = if i == 0 { 0x2ECC71 } else { 0x5D6D7E };
        let a = if enabled { 1.0 } else { 0.4 };
        c.vgrad(r.x, r.y, r.w, r.h, 30.0 * s, hexa(col, a), mix(hexa(col, a), hexa(0x000000, a), 0.3));
        c.rrect_stroke(r.x, r.y, r.w, r.h, 30.0 * s, 5.0 * s, hexa(WHITE, a));
        c.text_outline(label, r.cx(), r.cy(), 54.0 * s, hexa(WHITE, a), hexa(0x101010, a), Align::Center);
    }
}
