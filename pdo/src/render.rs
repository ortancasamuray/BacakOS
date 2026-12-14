//! Ekranlar: menü, bölünmüş yarış ekranı (kanyon, dik üçgen, kiriş, araç,
//! kiriş kartları), geri sayım ve yarış sonu.
//!
//! Her şey 1920×1080'lik sanal düzlemde çizilir. Her oyuncunun yarısı 960
//! piksel; yarı içi koordinatlar `ox` (0 ya da 960) eklenerek ekrana taşınır.
//! Yarı dikeyde üçe bölünür: üst bar %12 (0–130), sahne %58 (130–756),
//! kiriş paneli %30 (756–1080).

use crate::canvas::{hex, hexa, mix, Align, Canvas};
use crate::game::{Game, Phase, State, COUNTDOWN, OVER_LOCK, P_COLORS, P_NAMES};
use crate::physics::{approach, crossing, failing, v2, waiting, Frame, Geom, Outcome, V2, HALF_W, SCENE_BOTTOM, SCENE_TOP};
use crate::pythagoras::{Difficulty, Kind, Len};

pub const W: f32 = 1920.0;
pub const H: f32 = 1080.0;
const PANEL_TOP: f32 = SCENE_BOTTOM;
const WHITE: u32 = 0xFFFFFF;
const YELLOW: u32 = 0xFACC15;
const INK: u32 = 0x0B1120;
const SKY: u32 = 0x1E293B;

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

/// Dokunulabilir alanlar (sanal düzlemde sabit).
pub struct Buttons {
    pub modes: [Rect; 3],
    pub length: Rect,
    pub mute: Rect,
    pub quit: Rect,
    pub hint: Rect,
    pub menu: Rect,
    pub again: Rect,
    pub to_menu: Rect,
}

impl Buttons {
    pub const fn get() -> Self {
        Self {
            modes: [Rect::new(180.0, 420.0, 480.0, 300.0), Rect::new(720.0, 420.0, 480.0, 300.0), Rect::new(1260.0, 420.0, 480.0, 300.0)],
            length: Rect::new(W / 2.0 - 580.0, H - 112.0, 420.0, 84.0),
            mute: Rect::new(W / 2.0 - 140.0, H - 112.0, 280.0, 84.0),
            quit: Rect::new(W / 2.0 + 160.0, H - 112.0, 280.0, 84.0),
            // panelin ortasındaki şerit (iki oyuncunun kartları arasında)
            hint: Rect::new(878.0, 778.0, 164.0, 140.0),
            menu: Rect::new(878.0, 936.0, 164.0, 120.0),
            again: Rect::new(W / 2.0 - 520.0, H - 160.0, 500.0, 120.0),
            to_menu: Rect::new(W / 2.0 + 20.0, H - 160.0, 500.0, 120.0),
        }
    }

    /// Oyuncunun 2×2 kiriş kartları.
    pub fn cards(p: usize) -> [Rect; 4] {
        let xs = if p == 0 { [30.0, 445.0] } else { [1085.0, 1500.0] };
        let ys = [778.0, 926.0];
        [
            Rect::new(xs[0], ys[0], 390.0, 136.0),
            Rect::new(xs[1], ys[0], 390.0, 136.0),
            Rect::new(xs[0], ys[1], 390.0, 136.0),
            Rect::new(xs[1], ys[1], 390.0, 136.0),
        ]
    }

    /// Bırakılan kart oyuncunun sahnesinde mi?
    pub fn in_scene(p: usize, pos: V2) -> bool {
        let ox = p as f32 * HALF_W;
        pos.y >= SCENE_TOP && pos.y < SCENE_BOTTOM && pos.x >= ox && pos.x < ox + HALF_W
    }
}

fn dec(x: f32) -> String {
    format!("{x:.1}").replace('.', ",")
}

fn fmt_time(t: f32) -> String {
    let m = (t / 60.0) as u32;
    let s = t - m as f32 * 60.0;
    let s = dec(s);
    if s.len() < 4 {
        format!("{m}:0{s}")
    } else {
        format!("{m}:{s}")
    }
}

fn meters(l: Len) -> String {
    format!("{} m", l.label())
}

pub fn draw(c: &mut Canvas, g: &Game) {
    match g.state {
        State::Menu => draw_menu(c, g),
        _ => {
            draw_race(c, g);
            match g.state {
                State::Countdown { t } => draw_countdown(c, t),
                State::RaceFinished { winner, t } => draw_finish(c, g, winner, t),
                _ => {}
            }
        }
    }
}

// ───────────────────────── zemin ─────────────────────────

fn draw_background(c: &mut Canvas) {
    c.background("zemin", |c| {
        c.clear(hex(SKY));
        for p in 0..2 {
            let ox = p as f32 * HALF_W;
            c.vgrad(ox, SCENE_TOP, HALF_W, SCENE_BOTTOM - SCENE_TOP, 0.0, hex(0x0F172A), hex(0x334155));
            // uzak kanyon siluetleri
            let mut pts = vec![v2(ox, SCENE_BOTTOM)];
            for i in 0..=12 {
                let x = ox + i as f32 * 80.0;
                let y = 380.0 + ((i * 37 % 11) as f32) * 14.0 + if i % 2 == 0 { 40.0 } else { 0.0 };
                pts.push(v2(x, y));
            }
            pts.push(v2(ox + HALF_W, SCENE_BOTTOM));
            c.polygon(&pts, hexa(0x1E293B, 0.9));
            for i in 0..25 {
                let x = ox + ((i * 97) % 940) as f32 + 10.0;
                let y = SCENE_TOP + 20.0 + ((i * 53) % 200) as f32;
                c.circle(x, y, 1.6, hexa(WHITE, 0.5));
            }
            // üst bar ve panel
            c.rect(ox, 0.0, HALF_W, SCENE_TOP, hex(INK));
            c.rect(ox, SCENE_TOP - 4.0, HALF_W, 4.0, hex(P_COLORS[p].0));
            c.rect(ox, PANEL_TOP, HALF_W, H - PANEL_TOP, hex(0x111827));
            hazard(c, ox, PANEL_TOP, HALF_W, 12.0);
        }
        // orta ayraç
        c.rect(W / 2.0 - 5.0, 0.0, 10.0, H, hex(0x0B0F19));
        let mut y = 0.0;
        while y < H {
            c.rect(W / 2.0 - 3.0, y, 6.0, 18.0, hexa(YELLOW, 0.75));
            y += 36.0;
        }
    });
}

/// Sarı-siyah şantiye şeridi.
fn hazard(c: &mut Canvas, x: f32, y: f32, w: f32, h: f32) {
    c.rect(x, y, w, h, hex(0x111111));
    let mut k = x - h;
    while k < x + w {
        let pts = [v2(k.max(x), y + h), v2((k + h).clamp(x, x + w), y), v2((k + 2.0 * h).clamp(x, x + w), y), v2((k + h).clamp(x, x + w), y + h)];
        c.polygon(&pts, hex(YELLOW));
        k += 3.0 * h;
    }
}

// ───────────────────────── yarış ekranı ─────────────────────────

fn draw_race(c: &mut Canvas, g: &Game) {
    draw_background(c);
    for p in 0..2 {
        draw_scene(c, g, p);
        draw_bar(c, g, p);
        draw_cards(c, g, p);
    }
    draw_center_buttons(c, g);
}

fn steel(c: &mut Canvas, a: V2, b: V2, alpha: f32, locked: Option<u32>) {
    c.seg(a, b, 22.0, hexa(0x1F2937, alpha));
    c.seg(a, b, 15.0, hexa(0x94A3B8, alpha));
    c.seg(a, b, 3.0, hexa(0xE2E8F0, alpha));
    let len = a.dist(b);
    let d = (b - a).norm();
    let mut k = 16.0;
    while k < len - 8.0 {
        let p = a + d * k;
        c.circle(p.x, p.y, 3.0, hexa(0x475569, alpha));
        k += 34.0;
    }
    if let Some(col) = locked {
        c.seg(a + d.perp() * 6.0, b + d.perp() * 6.0, 4.0, hexa(col, alpha));
    }
}

fn label(c: &mut Canvas, s: &str, x: f32, y: f32, px: f32, col: u32, align: Align) {
    c.text_outline(s, x, y, px, hex(col), hex(INK), align);
}

fn right_angle(c: &mut Canvas, b: V2, dx: f32, dy: f32) {
    let k = 30.0;
    c.polyline(&[(b.x + dx * k, b.y), (b.x + dx * k, b.y + dy * k), (b.x, b.y + dy * k)], 3.5, hex(WHITE));
    c.circle(b.x + dx * k * 0.5, b.y + dy * k * 0.5, 3.0, hex(WHITE));
}

/// Kare alanları ipucu: dik kenarın dışına küçük, silik bir kare.
fn hint_square(c: &mut Canvas, x: f32, y: f32, name: &str, value: Option<u32>, col: u32) {
    let s = 78.0;
    c.rrect(x, y, s, s, 6.0, hexa(col, 0.22));
    c.rrect_stroke(x, y, s, s, 6.0, 2.5, hexa(col, 0.7));
    c.text(&format!("{name}²"), x + s / 2.0, y + 24.0, 26.0, hexa(WHITE, 0.95), Align::Center);
    let v = value.map_or("?".to_string(), |v| v.to_string());
    c.text(&format!("= {v}"), x + s / 2.0, y + 56.0, 24.0, hexa(WHITE, 0.95), Align::Center);
}

fn cliff(c: &mut Canvas, pts: &[V2], top: f32, x0: f32, x1: f32) {
    c.polygon(pts, hex(0x7C5A3E));
    c.rect(x0, top, x1 - x0, 12.0, hex(0xC2A27A));
    // taş dokusu
    for i in 0..((x1 - x0) / 70.0) as usize {
        let x = x0 + 25.0 + i as f32 * 70.0;
        let y = top + 50.0 + ((i * 41) % 90) as f32;
        if y < SCENE_BOTTOM - 20.0 {
            c.rrect(x, y, 34.0, 12.0, 6.0, hex(0x6A4C34));
        }
    }
}

fn draw_scene(c: &mut Canvas, g: &Game, p: usize) {
    let r = &g.racers[p];
    let n = g.course.len();
    let idx = r.idx.min(n - 1);
    let q = &g.course[idx];
    let gm0 = g.geoms[idx];
    let ox = p as f32 * HALF_W;
    let t = |v: V2| v2(v.x + ox, v.y);
    let gm = Geom { a: t(gm0.a), b: t(gm0.b), c: t(gm0.c), ..gm0 };
    let (glow, light) = P_COLORS[p];

    // yakalar ve dere
    let lt = gm.left_top;
    cliff(c, &[v2(ox, lt), v2(gm.a.x, lt), v2(gm.a.x, SCENE_BOTTOM), v2(ox, SCENE_BOTTOM)], lt, ox, gm.a.x);
    let rt = gm.right_top;
    let right_end = ox + HALF_W - 12.0;
    cliff(c, &[v2(gm.b.x, rt), v2(right_end, rt), v2(right_end, SCENE_BOTTOM), v2(gm.b.x, SCENE_BOTTOM)], rt, gm.b.x, right_end);
    c.rect(gm.a.x, SCENE_BOTTOM - 22.0, gm.b.x - gm.a.x, 22.0, hexa(0x0EA5E9, 0.55));
    if idx == n - 1 {
        // bitiş bayrağı
        let fx = right_end - 60.0;
        c.rect(fx, rt - 110.0, 6.0, 110.0, hex(0xE5E7EB));
        for i in 0..4 {
            for j in 0..3 {
                let col = if (i + j) % 2 == 0 { 0x111111 } else { WHITE };
                c.rect(fx + 6.0 + i as f32 * 14.0, rt - 110.0 + j as f32 * 14.0, 14.0, 14.0, hex(col));
            }
        }
    }

    let built = matches!(r.phase, Phase::BridgeTesting { outcome: Outcome::Fits, .. }) || r.phase == Phase::Done;
    let ans = if built { meters(q.answer()) } else { "?".into() };
    let ans_col = if built { 0x7CFF6B } else { YELLOW };
    match q.kind {
        Kind::Ramp => {
            // yatay dik kenar (ölçü çizgisi), dikey dik kenar (yar), hipotenüs (kiriş)
            c.dashed(gm.a, gm.b, 3.0, 12.0, hexa(WHITE, 0.85));
            let m = (gm.a + gm.b) * 0.5;
            label(c, &format!("a = {}", meters(q.a)), m.x, m.y - 30.0, 40.0, WHITE, Align::Center);
            c.seg(gm.b + v2(14.0, 0.0), gm.c + v2(14.0, 0.0), 4.0, hex(YELLOW));
            let mb = (gm.b + gm.c) * 0.5;
            label(c, &format!("b = {}", meters(q.b)), gm.b.x + 26.0, mb.y - 24.0, 40.0, WHITE, Align::Left);
            right_angle(c, gm.b, -1.0, -1.0);
            if !built {
                c.dashed(gm.a, gm.c, 4.0, 14.0, hexa(YELLOW, 0.9));
            }
            // Hipotenüs yazısı aracın yolunda kalmasın: yeterince yüksek
            // üçgende içeri, basık üçgende dışarı yazılır.
            let mc = (gm.a + gm.c) * 0.5;
            let inward = (gm.c - gm.a).perp().norm(); // sağ-aşağı, üçgenin içi
            if gm.b.y - gm.c.y >= 220.0 {
                let lp = mc + inward * 44.0;
                label(c, &format!("c = {ans}"), lp.x, lp.y, 44.0, ans_col, Align::Left);
            } else {
                let lp = mc - inward * 44.0;
                label(c, &format!("c = {ans}"), lp.x, lp.y - 10.0, 44.0, ans_col, Align::Right);
            }
            if g.hint {
                hint_square(c, m.x - 39.0, gm.a.y + 18.0, "a", Some(q.a.sq), light);
                hint_square(c, gm.b.x + 30.0, mb.y + 10.0, "b", Some(q.b.sq), light);
            }
        }
        Kind::Deck => {
            // çapraz destek (hipotenüs) hazır; eksik olan yatay tabliye
            steel(c, gm.a, gm.c, 1.0, None);
            let mc = (gm.a + gm.c) * 0.5;
            label(c, &format!("c = {}", meters(q.c)), mc.x - 30.0, mc.y + 44.0, 40.0, WHITE, Align::Right);
            c.seg(gm.b + v2(14.0, 0.0), gm.c + v2(14.0, 0.0), 4.0, hex(YELLOW));
            let mb = (gm.b + gm.c) * 0.5;
            label(c, &format!("b = {}", meters(q.b)), gm.b.x + 26.0, mb.y - 24.0, 40.0, WHITE, Align::Left);
            right_angle(c, gm.b, -1.0, 1.0);
            if !built {
                c.dashed(gm.a, gm.b, 4.0, 14.0, hexa(YELLOW, 0.9));
            }
            let m = (gm.a + gm.b) * 0.5;
            label(c, &format!("a = {ans}"), m.x, m.y - 34.0, 44.0, ans_col, Align::Center);
            if g.hint {
                hint_square(c, m.x - 39.0, gm.a.y - 156.0, "a", None, light);
                hint_square(c, mc.x - 150.0, (mc.y + 76.0).min(SCENE_BOTTOM - 86.0), "c", Some(q.c.sq), light);
                hint_square(c, gm.b.x + 30.0, mb.y + 10.0, "b", Some(q.b.sq), light);
            }
        }
    }
    if g.hint {
        label(c, "a² + b² = c²", ox + 24.0, SCENE_TOP + 34.0, 34.0, light, Align::Left);
    }

    // araç ve kiriş
    let frame: Frame = match r.phase {
        Phase::Approach { t } => approach(&gm, t),
        Phase::Choosing => waiting(&gm, g.time + p as f32),
        Phase::BridgeTesting { card, outcome, t, dur } => match outcome {
            Outcome::Fits => crossing(&gm, t, dur),
            _ => failing(&gm, q.options[p][card], outcome, t),
        },
        Phase::Done => {
            let (s, e) = gm.beam_span();
            Frame { car: gm.exit_pos() + v2(-40.0, 0.0), car_alpha: 1.0, beam: vec![(s, e, 1.0)], locked: true, ..Default::default() }
        }
    };
    // Geri sayımda araç uçurum başında bekler.
    let frame = if matches!(g.state, State::Countdown { .. }) { waiting(&gm, 0.0) } else { frame };
    for &(a, b, al) in &frame.beam {
        steel(c, a, b, al, frame.locked.then_some(glow));
    }
    for &(pt, a) in &frame.dust {
        c.circle(pt.x, pt.y, 6.0 + 6.0 * (1.0 - a), hexa(0xD6C3A5, 0.6 * a));
    }
    let moving = matches!(r.phase, Phase::BridgeTesting { outcome: Outcome::Fits, .. });
    draw_car(c, frame.car, frame.car_angle, frame.car_alpha, frame.wheel, p, r.turbo && moving, g.time);

    if let Some((text, col, left)) = r.banner {
        let a = left.min(0.3) / 0.3;
        c.text_outline(text, ox + HALF_W / 2.0, SCENE_TOP + 70.0, 56.0, hexa(col, a), hexa(INK, a), Align::Center);
    }
}

/// Arazi aracı: alt orta noktası `pos`, `angle` derece eğimli.
fn draw_car(c: &mut Canvas, pos: V2, angle: f32, alpha: f32, wheel: f32, p: usize, flame: bool, time: f32) {
    if alpha <= 0.01 {
        return;
    }
    let (body, light) = P_COLORS[p];
    let tr = |x: f32, y: f32| pos + v2(x, y).rotate(angle);
    if flame {
        let f = 1.0 + (time * 40.0).sin() * 0.25;
        c.polygon(&[tr(-60.0, -44.0), tr(-60.0 - 70.0 * f, -36.0), tr(-60.0, -26.0)], hexa(body, 0.8 * alpha));
        c.polygon(&[tr(-60.0, -40.0), tr(-60.0 - 40.0 * f, -35.0), tr(-60.0, -30.0)], hexa(0xFDE047, alpha));
    }
    let shell = [tr(-60.0, -22.0), tr(60.0, -22.0), tr(62.0, -46.0), tr(24.0, -50.0), tr(10.0, -74.0), tr(-38.0, -74.0), tr(-48.0, -50.0), tr(-62.0, -46.0)];
    c.polygon(&shell, hexa(body, alpha));
    c.polygon(&[tr(2.0, -52.0), tr(10.0, -68.0), tr(-32.0, -68.0), tr(-40.0, -52.0)], hexa(0xBAE6FD, 0.85 * alpha));
    c.seg(tr(-62.0, -30.0), tr(62.0, -30.0), 4.0, hexa(light, alpha));
    c.circle(tr(56.0, -38.0).x, tr(56.0, -38.0).y, 5.0, hexa(0xFDE047, alpha));
    c.seg(tr(-44.0, -74.0), tr(-30.0, -86.0), 4.0, hexa(0x1F2937, alpha));
    c.seg(tr(-30.0, -86.0), tr(12.0, -86.0), 4.0, hexa(0x1F2937, alpha));
    for wx in [-34.0, 34.0] {
        let w = tr(wx, -18.0);
        c.circle(w.x, w.y, 19.0, hexa(0x111827, alpha));
        c.circle(w.x, w.y, 9.0, hexa(0xCBD5E1, alpha));
        for k in 0..2 {
            let d = V2::from_deg(wheel + k as f32 * 90.0) * 15.0;
            c.seg(w - d, w + d, 3.0, hexa(0x334155, alpha));
        }
    }
}

fn draw_bar(c: &mut Canvas, g: &Game, p: usize) {
    let ox = p as f32 * HALF_W;
    let r = &g.racers[p];
    let (body, light) = P_COLORS[p];
    let n = g.course.len();
    c.text_outline(P_NAMES[p], ox + 28.0, 36.0, 36.0, hex(light), hex(INK), Align::Left);
    // ilerleme: uçurumlar
    let (x0, x1) = (ox + 290.0, ox + 900.0);
    c.line(x0, 38.0, x1, 38.0, 6.0, hex(0x334155));
    if r.idx > 0 {
        let done_x = x0 + (x1 - x0) * (r.idx as f32 / n as f32);
        c.line(x0, 38.0, done_x, 38.0, 6.0, hex(body));
    }
    for i in 0..n {
        let x = x0 + (x1 - x0) * ((i as f32 + 0.5) / n as f32);
        if i < r.idx {
            c.circle(x, 38.0, 13.0, hex(body));
            c.text("✓", x, 38.0, 20.0, hex(WHITE), Align::Center);
        } else {
            c.circle(x, 38.0, 13.0, hex(0x1F2937));
            c.ring(x, 38.0, 13.0, 3.0, hex(if i == r.idx { light } else { 0x475569 }));
        }
    }
    // bitiş bayrağı
    for i in 0..3 {
        for j in 0..2 {
            let col = if (i + j) % 2 == 0 { 0x111111 } else { WHITE };
            c.rect(x1 + 4.0 + i as f32 * 8.0, 26.0 + j as f32 * 8.0, 8.0, 8.0, hex(col));
        }
    }
    let shown = r.finish.unwrap_or(g.race_time);
    c.text(&format!("Süre {}", fmt_time(shown)), ox + 28.0, 96.0, 34.0, hex(WHITE), Align::Left);
    if r.turbo {
        let a = 0.7 + 0.3 * (g.time * 10.0).sin();
        c.text_outline("TURBO!", ox + HALF_W / 2.0, 96.0, 38.0, hexa(0xFDE047, a), hex(body), Align::Center);
    } else if r.streak > 0 {
        c.text(&format!("KOMBO ×{}", r.streak), ox + HALF_W / 2.0, 96.0, 34.0, hex(light), Align::Center);
    }
    let shown_idx = (r.idx + 1).min(n);
    c.text(&format!("Uçurum {shown_idx}/{n}"), ox + HALF_W - 28.0, 96.0, 34.0, hex(WHITE), Align::Right);
}

fn card_face(c: &mut Canvas, w: f32, h: f32, text: &str, disabled: bool) {
    c.vgrad(0.0, 0.0, w, h, 18.0, hex(0xCBD5E1), hex(0x64748B));
    c.rrect_stroke(1.5, 1.5, w - 3.0, h - 3.0, 18.0, 3.0, hex(0x1F2937));
    // I profilli kiriş simgesi
    c.rect(18.0, h - 26.0, w - 36.0, 6.0, hexa(0x334155, 0.6));
    c.rect(18.0, 16.0, w - 36.0, 6.0, hexa(0x334155, 0.6));
    for i in 0..6 {
        let x = 30.0 + i as f32 * (w - 60.0) / 5.0;
        c.circle(x, h - 23.0, 3.0, hex(0x475569));
    }
    c.text_outline(text, w / 2.0, h / 2.0 + 2.0, 64.0, hex(WHITE), hex(INK), Align::Center);
    if disabled {
        c.rrect(0.0, 0.0, w, h, 18.0, hexa(0x450A0A, 0.72));
        c.line(30.0, 20.0, w - 30.0, h - 20.0, 8.0, hex(0xEF4444));
        c.line(w - 30.0, 20.0, 30.0, h - 20.0, 8.0, hex(0xEF4444));
    }
}

fn draw_cards(c: &mut Canvas, g: &Game, p: usize) {
    let r = &g.racers[p];
    let rects = Buttons::cards(p);
    let idx = r.idx.min(g.course.len() - 1);
    let q = &g.course[idx];
    let hidden = matches!(g.state, State::Countdown { .. });
    let drag = g.drags.of(p);
    for (i, rc) in rects.iter().enumerate() {
        let text = if hidden { "?".to_string() } else { meters(q.options[p][i]) };
        let disabled = !hidden && r.disabled[i];
        let key = format!("kart:{text}:{disabled}");
        let dragging = drag.is_some_and(|d| d.card == i && d.moved);
        c.sprite(&key, rc.w, rc.h, rc.x, rc.y, |c| card_face(c, rc.w, rc.h, &text, disabled));
        let active = r.phase == Phase::Choosing && g.state == State::Racing;
        if !active || dragging {
            c.rrect(rc.x, rc.y, rc.w, rc.h, 18.0, hexa(0x0B1120, if dragging { 0.7 } else { 0.45 }));
        }
        if let Phase::BridgeTesting { card, outcome, .. } = r.phase {
            if card == i {
                let col = if outcome == Outcome::Fits { 0x22C55E } else { 0xEF4444 };
                c.rrect_stroke(rc.x - 3.0, rc.y - 3.0, rc.w + 6.0, rc.h + 6.0, 20.0, 6.0, hex(col));
            }
        }
    }
    if let Some(d) = drag {
        if d.moved {
            let rc = rects[d.card];
            let text = meters(q.options[p][d.card]);
            let key = format!("kart:{text}:false");
            c.sprite(&key, rc.w, rc.h, d.pos.x - rc.w / 2.0, d.pos.y - rc.h / 2.0, |c| card_face(c, rc.w, rc.h, &text, false));
            c.rrect_stroke(d.pos.x - rc.w / 2.0, d.pos.y - rc.h / 2.0, rc.w, rc.h, 18.0, 5.0, hex(P_COLORS[p].1));
        }
    }
}

fn draw_center_buttons(c: &mut Canvas, g: &Game) {
    let b = Buttons::get();
    let r = b.hint;
    c.rrect(r.x, r.y, r.w, r.h, 18.0, if g.hint { hexa(0x22C55E, 0.55) } else { hex(0x1E293B) });
    c.rrect_stroke(r.x, r.y, r.w, r.h, 18.0, 3.0, hexa(WHITE, 0.6));
    c.text("KARE", r.cx(), r.y + 34.0, 28.0, hex(WHITE), Align::Center);
    c.text("ALANLARI", r.cx(), r.y + 66.0, 24.0, hex(WHITE), Align::Center);
    c.text(if g.hint { "AÇIK" } else { "KAPALI" }, r.cx(), r.y + 106.0, 26.0, hex(if g.hint { 0xBBF7D0 } else { 0x94A3B8 }), Align::Center);
    let r = b.menu;
    let armed = g.menu_armed > 0.0;
    c.rrect(r.x, r.y, r.w, r.h, 18.0, if armed { hexa(0xDC2626, 0.9) } else { hex(0x1E293B) });
    c.rrect_stroke(r.x, r.y, r.w, r.h, 18.0, 3.0, hexa(WHITE, 0.6));
    if armed {
        c.text("EMİN", r.cx(), r.cy() - 18.0, 28.0, hex(WHITE), Align::Center);
        c.text("MİSİN?", r.cx(), r.cy() + 18.0, 28.0, hex(WHITE), Align::Center);
    } else {
        c.text("MENÜ", r.cx(), r.cy(), 32.0, hex(WHITE), Align::Center);
    }
}

fn draw_countdown(c: &mut Canvas, t: f32) {
    let k = (COUNTDOWN - t).ceil().max(1.0) as u32;
    let f = t.fract();
    let size = 230.0 * (1.15 - 0.15 * f);
    for p in 0..2 {
        let cx = p as f32 * HALF_W + HALF_W / 2.0;
        c.circle(cx, 420.0, 150.0, hexa(INK, 0.75));
        c.text_outline(&k.to_string(), cx, 420.0, size, hex(YELLOW), hex(P_COLORS[p].0), Align::Center);
        c.text("Hazır ol!", cx, 610.0, 44.0, hex(WHITE), Align::Center);
    }
}

// ───────────────────────── yarış sonu ─────────────────────────

fn draw_finish(c: &mut Canvas, g: &Game, winner: usize, t: f32) {
    c.rect(0.0, 0.0, W, H, hexa(0x060A16, 0.9 * (t / 0.4).min(1.0)));
    c.text_outline(&format!("{} KAZANDI!", P_NAMES[winner]), W / 2.0, 110.0, 104.0, hex(YELLOW), hex(P_COLORS[winner].0), Align::Center);
    c.text(&format!("Mod: {} ({})  ·  {} uçurum", g.difficulty.label(), g.difficulty.subtitle(), g.course.len()), W / 2.0, 200.0, 36.0, hexa(WHITE, 0.85), Align::Center);
    let n = g.course.len();
    for p in 0..2 {
        let r = &g.racers[p];
        let light = P_COLORS[p].1;
        let x = if p == 0 { W * 0.26 } else { W * 0.74 };
        let mut y = 300.0;
        c.text_outline(P_NAMES[p], x, y, 56.0, hex(light), hex(INK), Align::Center);
        y += 66.0;
        let (msg, more) = g.end_message(p, winner);
        let col = if p == winner { YELLOW } else { 0xFF8C00 };
        c.text_outline(msg, x, y, 46.0, hex(col), hex(INK), Align::Center);
        y += 48.0;
        if let Some(m) = more {
            c.text(m, x, y, 34.0, hex(0xFF8C00), Align::Center);
        }
        y += 56.0;
        let rows = [
            match r.finish {
                Some(f) => format!("Süre: {}", fmt_time(f)),
                None => format!("Geçilen: {}/{} uçurum", r.idx.min(n), n),
            },
            format!("Doğru kiriş: {}", r.correct),
            format!("Yanlış kiriş: {}", r.wrong),
        ];
        for row in rows {
            c.text(&row, x, y, 38.0, hex(WHITE), Align::Center);
            y += 52.0;
        }
        y += 10.0;
        if r.correct + r.wrong == 0 {
            c.text("Hiç kiriş seçmedin!", x, y, 34.0, hex(0xFF8C00), Align::Center);
        } else if r.missed.is_empty() {
            c.text("Hiç yanlış yok!", x, y, 34.0, hex(0x7CFF6B), Align::Center);
        } else {
            c.text("Tekrar çalış (verilenler → kiriş):", x, y, 30.0, hex(0xFF8C00), Align::Center);
            y += 46.0;
            for &i in r.missed.iter().take(3) {
                c.text(&g.course[i].summary(), x, y, 34.0, hex(WHITE), Align::Center);
                y += 44.0;
            }
        }
    }
    let enabled = t >= OVER_LOCK;
    let b = Buttons::get();
    for (rc, text, col) in [(b.again, "TEKRAR OYNA", 0x22C55E), (b.to_menu, "ANA MENÜ", 0x64748B)] {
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
        (b.length, format!("PARKUR: {} UÇURUM", g.length), 0x334155),
        (b.mute, if g.sound_on { "SES: AÇIK".to_string() } else { "SES: KAPALI".to_string() }, if g.sound_on { 0x1C5A3E } else { 0x2A3140 }),
        (b.quit, "ÇIKIŞ".to_string(), 0xB91C1C),
    ];
    for (r, text, col) in rows {
        c.rrect(r.x, r.y, r.w, r.h, 20.0, hex(col));
        c.rrect_stroke(r.x, r.y, r.w, r.h, 20.0, 3.0, hexa(WHITE, 0.7));
        c.text(&text, r.cx(), r.cy(), 32.0, hex(WHITE), Align::Center);
    }
}

fn draw_menu_static(c: &mut Canvas) {
    c.vgrad(0.0, 0.0, W, H, 0.0, hex(0x0F172A), hex(SKY));
    // süs: iki yaka ve rampa
    c.polygon(&[v2(0.0, 950.0), v2(300.0, 950.0), v2(300.0, H), v2(0.0, H)], hex(0x7C5A3E));
    c.polygon(&[v2(1620.0, 870.0), v2(W, 870.0), v2(W, H), v2(1620.0, H)], hex(0x7C5A3E));
    c.rect(0.0, 950.0, 300.0, 10.0, hex(0xC2A27A));
    c.rect(1620.0, 870.0, 300.0, 10.0, hex(0xC2A27A));
    hazard(c, 0.0, 0.0, W, 14.0);
    c.text_outline("PİSAGOR KÖPRÜSÜ", W / 2.0, 140.0, 112.0, hex(WHITE), hex(0x0077FF), Align::Center);
    c.text("Doğru kirişi seç, köprünü kur, karşıya ilk sen geç!", W / 2.0, 240.0, 42.0, hex(0x7DD3FC), Align::Center);
    c.text_outline("a² + b² = c²", W / 2.0, 330.0, 64.0, hex(YELLOW), hex(INK), Align::Center);
    let b = Buttons::get();
    let colors = [0x16A34A, 0x0284C7, 0x9333EA];
    for (i, d) in Difficulty::ALL.iter().enumerate() {
        let r = b.modes[i];
        let col = colors[i];
        c.vgrad(r.x, r.y, r.w, r.h, 30.0, hex(col), mix(hex(col), hex(0x000000), 0.45));
        c.rrect_stroke(r.x, r.y, r.w, r.h, 30.0, 5.0, hexa(WHITE, 0.9));
        c.text_outline(d.label(), r.cx(), r.y + 66.0, 70.0, hex(WHITE), hex(INK), Align::Center);
        c.text(d.subtitle(), r.cx(), r.y + 140.0, 34.0, hex(WHITE), Align::Center);
        let [d1, d2] = d.description();
        c.text(d1, r.cx(), r.y + 200.0, 30.0, hexa(WHITE, 0.9), Align::Center);
        c.text(d2, r.cx(), r.y + 242.0, 30.0, hexa(WHITE, 0.9), Align::Center);
    }
    c.text("Sol yarı 1. oyuncu (mavi), sağ yarı 2. oyuncu (turuncu). Kirişe dokun ya da uçuruma sürükle.", W / 2.0, 775.0, 30.0, hexa(WHITE, 0.9), Align::Center);
    c.text("Kısa ya da uzun kiriş 1,5 saniye kaybettirir; iki hızlı doğru üst üste TURBO açar.", W / 2.0, 822.0, 30.0, hexa(WHITE, 0.9), Align::Center);
}
