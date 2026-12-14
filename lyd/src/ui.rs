//! Ekranlar: menü, arena, üst gösterge, iletki, açı yardımcısı, kutlama, maç sonu.
//!
//! Her şey 1920×1080'lik sanal düzlemde çizilir (`render::Canvas` aynı boyutta).

use crate::game::{Game, State, HOLD_TIME, HIT_TIME, OVER_LOCK, P_COLORS, P_NAMES, SETUP_TIME, WIN_SCORE};
use crate::level::{shown_angle, Difficulty, Level, CRYSTAL_R, EMITTER_R, HANDLE_R, HUD_H, H, MIRROR_LEN, W};
use crate::optics::{v2, V2};
use crate::render::{hex, hexa, mix, Align, Canvas};

const BG: u32 = 0x0F172A;
const WHITE: u32 = 0xFFFFFF;
const YELLOW: u32 = 0xFACC15;
const SLATE: u32 = 0x334155;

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

/// Dokunulabilir düğmeler (sanal düzlemde sabit).
pub struct Buttons {
    pub modes: [Rect; 3],
    pub mute: Rect,
    pub quit: Rect,
    pub helper: Rect,
    pub menu: Rect,
    pub again: Rect,
    pub to_menu: Rect,
}

impl Buttons {
    pub const fn get() -> Self {
        Self {
            modes: [Rect::new(180.0, 400.0, 480.0, 330.0), Rect::new(720.0, 400.0, 480.0, 330.0), Rect::new(1260.0, 400.0, 480.0, 330.0)],
            mute: Rect::new(W / 2.0 - 295.0, H - 110.0, 280.0, 84.0),
            quit: Rect::new(W / 2.0 + 15.0, H - 110.0, 280.0, 84.0),
            // level::BUTTON_ZONE içinde
            helper: Rect::new(700.0, H - 84.0, 300.0, 68.0),
            menu: Rect::new(1020.0, H - 84.0, 200.0, 68.0),
            again: Rect::new(W / 2.0 - 520.0, H - 160.0, 500.0, 120.0),
            to_menu: Rect::new(W / 2.0 + 20.0, H - 160.0, 500.0, 120.0),
        }
    }
}

fn dec(x: f32) -> String {
    format!("{x:.1}").replace('.', ",")
}

pub fn draw(c: &mut Canvas, g: &Game) {
    match g.state {
        State::Menu => draw_menu(c, g),
        State::MatchOver { winner, t } => {
            draw_arena(c, g);
            draw_match_over(c, g, winner, t);
        }
        _ => {
            draw_arena(c, g);
            match g.state {
                State::LevelSetup { t } => draw_setup(c, g, t),
                State::TargetHit { t, .. } => draw_hit(c, g, t),
                _ => {}
            }
        }
    }
}

// ───────────────────────── arena ─────────────────────────

fn draw_background(c: &mut Canvas) {
    c.background("zemin", |c| {
        c.clear(hex(BG));
        // laboratuvar ızgarası
        let mut x = 0.0;
        while x <= W {
            c.line(x, HUD_H, x, H, 1.0, hexa(0x1E293B, 1.0));
            x += 60.0;
        }
        let mut y = HUD_H;
        while y <= H {
            c.line(0.0, y, W, y, 1.0, hexa(0x1E293B, 1.0));
            y += 60.0;
        }
        // oyuncu yarıları: hafif renk ve orta çizgi
        c.rect(0.0, HUD_H, W / 2.0, H - HUD_H, hexa(P_COLORS[0].0, 0.035));
        c.rect(W / 2.0, HUD_H, W / 2.0, H - HUD_H, hexa(P_COLORS[1].0, 0.035));
        let mut y = HUD_H + 10.0;
        while y < H {
            c.line(W / 2.0, y, W / 2.0, y + 18.0, 2.0, hexa(0x475569, 0.6));
            y += 36.0;
        }
        // üst gösterge şeridi
        c.rect(0.0, 0.0, W, HUD_H, hex(0x0B1120));
        c.line(0.0, HUD_H, W, HUD_H, 3.0, hex(0x1E3A5F));
    });
}

fn draw_arena(c: &mut Canvas, g: &Game) {
    draw_background(c);
    let l = &g.level;
    let t = g.clock;
    for w in &l.walls {
        let (min, max) = w.rect_at(t);
        let (fill, edge) = if w.moving() { (0x3F3F46, 0xFACC15) } else { (SLATE, 0x64748B) };
        c.rrect(min.x, min.y, max.x - min.x, max.y - min.y, 6.0, hex(fill));
        c.rrect_stroke(min.x, min.y, max.x - min.x, max.y - min.y, 6.0, 3.0, hexa(edge, 0.9));
    }
    for p in 0..2 {
        draw_crystal(c, g, p);
        draw_emitter(c, l, p, g.time);
    }
    for (i, m) in l.mirrors.iter().enumerate() {
        draw_mirror(c, m.owner, m.center, m.angle, g.grabs.is_held(i), !g.show_normals(), g.time);
    }
    if g.lasers_on() {
        let pulse = (g.time * 9.0).sin() * 0.5 + 0.5;
        for p in 0..2 {
            let (glow, core) = P_COLORS[p];
            c.laser(&g.traces[p].points, glow, core, pulse);
            if let Some(&end) = g.traces[p].points.last() {
                c.circle(end.x, end.y, 9.0 + 3.0 * pulse, hexa(core, 0.8));
                c.circle(end.x, end.y, 4.0, hex(WHITE));
            }
        }
        if g.show_normals() {
            for p in 0..2 {
                draw_angles(c, g, p);
            }
        }
    }
    for (i, m) in l.mirrors.iter().enumerate() {
        if g.grabs.is_held(i) {
            draw_protractor(c, m.owner, m.center, m.angle);
        }
    }
    for s in &g.sparks {
        c.circle(s.pos.x, s.pos.y, 3.0 + 5.0 * s.life, hexa(s.color, s.life.min(1.0)));
    }
    draw_hud(c, g);
    draw_bottom_buttons(c, g);
}

fn draw_crystal(c: &mut Canvas, g: &Game, p: usize) {
    let pos = g.level.crystals[p];
    // Kristal, onu vurması gereken oyuncunun renginde: turuncu ışın turuncu kristale.
    let (glow, core) = P_COLORS[1 - p];
    let wob = (g.time * 2.0 + p as f32).sin() * 3.0;
    c.circle(pos.x, pos.y, CRYSTAL_R + 18.0, hexa(glow, 0.12));
    let r = CRYSTAL_R + 6.0;
    let pts = [v2(pos.x, pos.y - r - wob), v2(pos.x + r * 0.72, pos.y), v2(pos.x, pos.y + r + wob), v2(pos.x - r * 0.72, pos.y)];
    c.polygon(&pts, hex(glow));
    let inner = [v2(pos.x, pos.y - r * 0.6), v2(pos.x + r * 0.42, pos.y), v2(pos.x, pos.y + r * 0.6), v2(pos.x - r * 0.42, pos.y)];
    c.polygon(&inner, hex(core));
    c.polygon(&[v2(pos.x, pos.y - r * 0.6), v2(pos.x + r * 0.42, pos.y), v2(pos.x, pos.y)], hexa(WHITE, 0.55));
    // rakibin kilit halkası
    let shooter = 1 - p;
    let h = g.hold[shooter];
    if h > 0.0 {
        let frac = (h / HOLD_TIME).min(1.0);
        c.ring(pos.x, pos.y, CRYSTAL_R + 26.0, 4.0, hexa(WHITE, 0.25));
        c.arc(pos, CRYSTAL_R + 26.0, -90.0, -90.0 + 360.0 * frac, 9.0, hex(P_COLORS[shooter].1));
    }
    c.text("HEDEF", pos.x, pos.y + CRYSTAL_R + 30.0, 20.0, hexa(core, 0.8), Align::Center);
}

fn draw_emitter(c: &mut Canvas, l: &Level, p: usize, time: f32) {
    let (pos, dir) = l.emitters[p];
    let (glow, core) = P_COLORS[p];
    let tip = pos + dir * (EMITTER_R + 10.0);
    c.seg(pos, tip, 26.0, hex(0x1E293B));
    c.seg(pos, tip, 14.0, hex(glow));
    c.circle(pos.x, pos.y, EMITTER_R, hex(0x1E293B));
    c.ring(pos.x, pos.y, EMITTER_R, 6.0, hex(glow));
    c.circle(pos.x, pos.y, 14.0 + (time * 6.0).sin() * 2.0, hex(core));
    c.text(if p == 0 { "1" } else { "2" }, pos.x, pos.y + EMITTER_R + 22.0, 26.0, hex(core), Align::Center);
}

pub fn draw_mirror(c: &mut Canvas, owner: usize, center: V2, angle: f32, held: bool, label: bool, time: f32) {
    let (glow, core) = P_COLORS[owner];
    let a = if held { 0.22 } else { 0.07 + 0.03 * (time * 2.0 + center.x).sin() };
    c.circle(center.x, center.y, HANDLE_R, hexa(glow, a * 0.6));
    c.ring(center.x, center.y, HANDLE_R, if held { 5.0 } else { 3.0 }, hexa(core, if held { 0.9 } else { 0.4 }));
    let h = V2::from_deg(angle) * (MIRROR_LEN / 2.0);
    let (e0, e1) = (center - h, center + h);
    c.seg(e0, e1, 20.0, hex(glow));
    c.seg(e0, e1, 11.0, hex(0xE2E8F0));
    c.seg(e0 + h * 0.08, e1 - h * 0.08, 3.0, hex(WHITE));
    c.circle(center.x, center.y, 9.0, hex(glow));
    c.circle(center.x, center.y, 4.0, hex(WHITE));
    if label && !held {
        c.text(&format!("{}°", shown_angle(angle)), center.x, center.y + HANDLE_R - 22.0, 26.0, hexa(WHITE, 0.85), Align::Center);
    }
}

/// Ayna döndürülürken çevresinde canlı iletki ve büyük açı değeri.
fn draw_protractor(c: &mut Canvas, owner: usize, center: V2, angle: f32) {
    let (glow, core) = P_COLORS[owner];
    let r = 150.0;
    let shown = shown_angle(angle) as f32;
    // Ekranda yukarı yarım daire: gösterilen φ açısı ekran açısı −φ'dir.
    c.wedge(center, r, 0.0, -shown, hexa(core, 0.22));
    c.arc(center, r, 0.0, -180.0, 4.0, hexa(WHITE, 0.85));
    c.seg(center + v2(-r, 0.0), center + v2(r, 0.0), 2.0, hexa(WHITE, 0.5));
    for k in 0..=36 {
        let deg = k as f32 * 5.0;
        let major = k % 3 == 0;
        let dir = V2::from_deg(-deg);
        let len = if k % 9 == 0 { 22.0 } else if major { 14.0 } else { 7.0 };
        c.seg(center + dir * r, center + dir * (r - len), if major { 3.0 } else { 1.5 }, hexa(WHITE, 0.8));
        if k % 9 == 0 {
            let p = center + dir * (r + 22.0);
            c.text(&format!("{}", deg as u32), p.x, p.y, 20.0, hexa(WHITE, 0.9), Align::Center);
        }
    }
    let tip = center + V2::from_deg(-shown) * (r + 8.0);
    c.seg(center, tip, 4.0, hex(core));
    let above = center.y - r - 62.0;
    let ly = if above >= HUD_H + 40.0 { above } else { center.y + HANDLE_R + 48.0 };
    c.rrect(center.x - 80.0, ly - 36.0, 160.0, 72.0, 18.0, hexa(0x0B1120, 0.85));
    c.rrect_stroke(center.x - 80.0, ly - 36.0, 160.0, 72.0, 18.0, 3.0, hex(glow));
    c.text_outline(&format!("{}°", shown as u32), center.x, ly, 56.0, hex(WHITE), hex(glow), Align::Center);
}

/// Açı yardımcısı: yansıma noktasında kesikli normal, gelme ve yansıma açıları.
fn draw_angles(c: &mut Canvas, g: &Game, p: usize) {
    let core = P_COLORS[p].1;
    for b in &g.traces[p].bounces {
        let n = b.normal;
        c.dashed(b.point - n * 70.0, b.point + n * 95.0, 3.0, 9.0, hexa(WHITE, 0.9));
        let back = (-b.dir_in).deg();
        let nd = n.deg();
        let out = b.dir_out.deg();
        let arc_between = |c: &mut Canvas, from: f32, to: f32, r: f32| {
            let mut d = (to - from).rem_euclid(360.0);
            if d > 180.0 {
                d -= 360.0;
            }
            c.arc(b.point, r, from, from + d, 4.0, hex(core));
            V2::from_deg(from + d / 2.0)
        };
        let m1 = arc_between(c, nd, back, 48.0);
        let m2 = arc_between(c, nd, out, 56.0);
        let lbl = format!("{}°", b.incidence.round() as u32);
        // Küçük açılarda iki etiket birbirine yaklaşır; uzağa it.
        let push = (35.0 - b.incidence).max(0.0) * 2.6;
        let p1 = b.point + m1 * (92.0 + push);
        let p2 = b.point + m2 * (100.0 + push);
        c.text_outline(&lbl, p1.x, p1.y, 26.0, hex(WHITE), hex(0x0B1120), Align::Center);
        c.text_outline(&lbl, p2.x, p2.y, 26.0, hex(core), hex(0x0B1120), Align::Center);
    }
}

fn draw_hud(c: &mut Canvas, g: &Game) {
    for p in 0..2 {
        let (glow, core) = P_COLORS[p];
        let (x, align, dir) = if p == 0 { (36.0, Align::Left, 1.0) } else { (W - 36.0, Align::Right, -1.0) };
        c.text_outline(P_NAMES[p], x, 34.0, 36.0, hex(core), hex(0x0B1120), align);
        for i in 0..WIN_SCORE {
            let cx = x + dir * (16.0 + i as f32 * 40.0);
            if i < g.scores[p] {
                c.circle(cx, 80.0, 14.0, hex(glow));
                c.circle(cx, 80.0, 7.0, hex(core));
            } else {
                c.ring(cx, 80.0, 13.0, 3.0, hexa(core, 0.5));
            }
        }
        c.text_outline(&g.scores[p].to_string(), x + dir * 330.0, 56.0, 80.0, hex(WHITE), hex(glow), Align::Center);
    }
    let secs = g.time_left.max(0.0).ceil() as u32;
    let tc = if g.time_left <= 10.0 && g.state == State::Playing { 0xF87171 } else { WHITE };
    c.text(&format!("{}:{:02}", secs / 60, secs % 60), W / 2.0, 36.0, 52.0, hex(tc), Align::Center);
    let task = format!("TUR {} · {} · Işını karşı kristalde yarım saniye tut", g.round.max(1), g.difficulty.label());
    c.text(&task, W / 2.0, 84.0, 26.0, hexa(WHITE, 0.85), Align::Center);
}

fn draw_bottom_buttons(c: &mut Canvas, g: &Game) {
    if matches!(g.state, State::MatchOver { .. }) {
        return;
    }
    let b = Buttons::get();
    let on = g.show_normals();
    let forced = g.difficulty.normals_always();
    let r = b.helper;
    c.rrect(r.x, r.y, r.w, r.h, 18.0, if on { hexa(0x22C55E, 0.45) } else { hexa(0x1E293B, 0.92) });
    c.rrect_stroke(r.x, r.y, r.w, r.h, 18.0, 3.0, hexa(WHITE, 0.6));
    let label = if forced { "AÇILAR: HEP AÇIK" } else if on { "AÇILAR: AÇIK" } else { "AÇILAR: KAPALI" };
    c.text(label, r.cx(), r.cy(), 26.0, hex(WHITE), Align::Center);
    let r = b.menu;
    let armed = g.menu_armed > 0.0;
    c.rrect(r.x, r.y, r.w, r.h, 18.0, if armed { hexa(0xDC2626, 0.85) } else { hexa(0x1E293B, 0.92) });
    c.rrect_stroke(r.x, r.y, r.w, r.h, 18.0, 3.0, hexa(WHITE, 0.6));
    c.text(if armed { "EMİN MİSİN?" } else { "MENÜ" }, r.cx(), r.cy(), 28.0, hex(WHITE), Align::Center);
}

// ───────────────────────── geçiş ekranları ─────────────────────────

fn draw_setup(c: &mut Canvas, g: &Game, t: f32) {
    let a = if t < SETUP_TIME - 0.3 { 1.0 } else { (SETUP_TIME - t) / 0.3 };
    let (cx, cy) = (W / 2.0, H / 2.0);
    c.rrect(cx - 380.0, cy - 150.0, 760.0, 300.0, 30.0, hexa(0x0B1120, 0.85 * a));
    c.rrect_stroke(cx - 380.0, cy - 150.0, 760.0, 300.0, 30.0, 4.0, hexa(YELLOW, a));
    c.text_outline(&format!("TUR {}", g.round), cx, cy - 70.0, 90.0, hexa(YELLOW, a), hexa(0x0B1120, a), Align::Center);
    c.text("Hazır!", cx, cy + 10.0, 48.0, hexa(WHITE, a), Align::Center);
    let [b0, b1] = g.level.bounces;
    let hint = if b0 == b1 { format!("Önerilen: {b0} yansıma") } else { format!("Önerilen: mavi {b0}, turuncu {b1} yansıma") };
    c.text(&hint, cx, cy + 80.0, 34.0, hexa(WHITE, 0.85 * a), Align::Center);
}

fn draw_hit(c: &mut Canvas, g: &Game, t: f32) {
    let Some(h) = &g.hit else { return };
    let a = (t / 0.25).min(1.0) * ((HIT_TIME - t) / 0.3).clamp(0.0, 1.0);
    let (glow, core) = P_COLORS[h.scorer];
    let (cx, cy) = (W / 2.0, H / 2.0 - 20.0);
    let lines = h.angles.len() as f32;
    let bh = 290.0 + lines * 46.0;
    let top = cy - bh / 2.0;
    c.rrect(cx - 470.0, top, 940.0, bh, 30.0, hexa(0x0B1120, 0.9 * a));
    c.rrect_stroke(cx - 470.0, top, 940.0, bh, 30.0, 5.0, hexa(glow, a));
    c.text_outline(&format!("{} VURDU!", P_NAMES[h.scorer]), cx, top + 60.0, 64.0, hexa(core, a), hexa(0x0B1120, a), Align::Center);
    c.text(h.praise, cx, top + 122.0, 40.0, hexa(YELLOW, a), Align::Center);
    c.text(&format!("{} yansıma · {} sn", h.angles.len(), dec(h.secs)), cx, top + 172.0, 32.0, hexa(WHITE, 0.85 * a), Align::Center);
    for (i, ang) in h.angles.iter().enumerate() {
        let d = ang.round() as u32;
        c.text(&format!("{}. ayna: gelme {}° = yansıma {}°", i + 1, d, d), cx, top + 222.0 + i as f32 * 46.0, 32.0, hexa(WHITE, a), Align::Center);
    }
    c.text("Gelme açısı = Yansıma açısı", cx, top + bh - 40.0, 34.0, hexa(0x7DD3FC, a), Align::Center);
}

// ───────────────────────── menü ─────────────────────────

fn draw_menu(c: &mut Canvas, g: &Game) {
    // Menünün tamamı (ses düğmesi dışında) bir kez çizilip önbellekten kopyalanır.
    c.background("menu", |c| draw_menu_static(c, g));
    let b = Buttons::get();
    let m = b.mute;
    let on = g.sound_on;
    c.rrect(m.x, m.y, m.w, m.h, 20.0, hex(if on { 0x1C5A3E } else { 0x2A3140 }));
    c.rrect_stroke(m.x, m.y, m.w, m.h, 20.0, 3.0, hexa(WHITE, 0.7));
    c.text(if on { "SES: AÇIK" } else { "SES: KAPALI" }, m.cx(), m.cy(), 38.0, hex(WHITE), Align::Center);
}

fn draw_menu_static(c: &mut Canvas, g: &Game) {
    draw_background(c);
    let l = &g.menu_level;
    for w in &l.walls {
        let (min, max) = w.rect_at(0.0);
        c.rrect(min.x, min.y, max.x - min.x, max.y - min.y, 6.0, hex(SLATE));
    }
    for p in 0..2 {
        draw_emitter(c, l, p, g.time);
    }
    for m in &l.mirrors {
        draw_mirror(c, m.owner, m.center, m.angle, false, false, 0.0);
    }
    for p in 0..2 {
        c.laser(&g.menu_traces[p].points, P_COLORS[p].0, P_COLORS[p].1, 0.5);
    }
    c.rect(0.0, 0.0, W, H, hexa(BG, 0.72));
    c.text_outline("LAZER YANSITMA DÜELLOSU", W / 2.0, 150.0, 96.0, hex(WHITE), hex(P_COLORS[0].0), Align::Center);
    c.text("Aynanı döndür, ışınını karşıdaki kristale yansıt!", W / 2.0, 250.0, 40.0, hex(0x7DD3FC), Align::Center);
    c.text("Sol yarı 1. oyuncu (mavi), sağ yarı 2. oyuncu (turuncu) · 5 isabet ya da 2 dakika", W / 2.0, 315.0, 30.0, hexa(WHITE, 0.8), Align::Center);
    let b = Buttons::get();
    let colors = [0x22C55E, 0x0EA5E9, 0xA855F7];
    for (i, d) in Difficulty::ALL.iter().enumerate() {
        let r = b.modes[i];
        let bob = 0.0;
        let col = colors[i];
        c.vgrad(r.x, r.y + bob, r.w, r.h, 30.0, hexa(col, 0.95), mix(hex(col), hex(0x000000), 0.45));
        c.rrect_stroke(r.x, r.y + bob, r.w, r.h, 30.0, 5.0, hexa(WHITE, 0.9));
        c.text_outline(d.label(), r.cx(), r.y + bob + 70.0, 72.0, hex(WHITE), hex(0x0B1120), Align::Center);
        c.text(d.subtitle(), r.cx(), r.y + bob + 150.0, 36.0, hex(WHITE), Align::Center);
        let [d1, d2] = d.description();
        c.text(d1, r.cx(), r.y + bob + 220.0, 30.0, hexa(WHITE, 0.9), Align::Center);
        c.text(d2, r.cx(), r.y + bob + 262.0, 30.0, hexa(WHITE, 0.9), Align::Center);
    }
    c.text("Aynayı halkasından tut ve parmağını çevirerek döndür. İki oyuncu aynı anda oynar.", W / 2.0, 800.0, 30.0, hexa(WHITE, 0.85), Align::Center);
    c.text("Açı yardımı düğmesi yüzey normalini ve gelme/yansıma açılarını gösterir.", W / 2.0, 850.0, 30.0, hexa(WHITE, 0.85), Align::Center);
    let q = b.quit;
    c.rrect(q.x, q.y, q.w, q.h, 20.0, hexa(0xDC2626, 0.75));
    c.rrect_stroke(q.x, q.y, q.w, q.h, 20.0, 3.0, hexa(WHITE, 0.7));
    c.text("ÇIKIŞ", q.cx(), q.cy(), 40.0, hex(WHITE), Align::Center);
}

// ───────────────────────── maç sonu ─────────────────────────

fn draw_match_over(c: &mut Canvas, g: &Game, winner: Option<usize>, t: f32) {
    c.rect(0.0, 0.0, W, H, hexa(0x060A16, 0.88 * (t / 0.4).min(1.0)));
    match winner {
        Some(w) => {
            c.text_outline(&format!("{} KAZANDI!", P_NAMES[w]), W / 2.0, 120.0, 110.0, hex(YELLOW), hex(P_COLORS[w].0), Align::Center);
        }
        None => {
            c.text_outline("BERABERE!", W / 2.0, 120.0, 110.0, hex(YELLOW), hex(0x475569), Align::Center);
        }
    }
    c.text(&format!("Mod: {} ({})  ·  Skor {} – {}", g.difficulty.label(), g.difficulty.subtitle(), g.scores[0], g.scores[1]), W / 2.0, 215.0, 36.0, hexa(WHITE, 0.85), Align::Center);
    for p in 0..2 {
        let core = P_COLORS[p].1;
        let x = if p == 0 { W * 0.27 } else { W * 0.73 };
        let mut y = 330.0;
        c.text_outline(P_NAMES[p], x, y, 58.0, hex(core), hex(0x0B1120), Align::Center);
        y += 70.0;
        let msg = g.end_message(p, winner);
        let col = if winner == Some(p) || winner.is_none() { YELLOW } else { 0xFF8C00 };
        c.text_outline(msg, x, y, 46.0, hex(col), hex(0x0B1120), Align::Center);
        y += 80.0;
        let st = &g.stats[p];
        let avg = if st.hits > 0 { dec(st.bounces as f32 / st.hits as f32) } else { "—".into() };
        let rows = [
            format!("İsabet: {}", st.hits),
            format!("Toplam yansıma: {}", st.bounces),
            format!("İsabet başına yansıma: {avg}"),
            match st.fastest {
                Some(f) => format!("En hızlı isabet: {} sn", dec(f)),
                None => "En hızlı isabet: —".into(),
            },
        ];
        for row in rows {
            c.text(&row, x, y, 38.0, hex(WHITE), Align::Center);
            y += 56.0;
        }
    }
    let enabled = t >= OVER_LOCK;
    let b = Buttons::get();
    for (r, label, col) in [(b.again, "TEKRAR OYNA", 0x22C55E), (b.to_menu, "ANA MENÜ", 0x64748B)] {
        let a = if enabled { 1.0 } else { 0.4 };
        c.vgrad(r.x, r.y, r.w, r.h, 30.0, hexa(col, a), mix(hexa(col, a), hexa(0x000000, a), 0.3));
        c.rrect_stroke(r.x, r.y, r.w, r.h, 30.0, 5.0, hexa(WHITE, a));
        c.text_outline(label, r.cx(), r.cy(), 54.0, hexa(WHITE, a), hexa(0x101010, a), Align::Center);
    }
}
