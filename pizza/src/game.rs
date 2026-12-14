//! Oyun durumu ve kuralları.
//!
//! ```text
//!  Menu ──mod seç──► Countdown (3-2-1, 3 sn) ──► Playing (90/120 sn) ──► TimeUp ── TEKRAR OYNA / ANA MENÜ
//!   ▲                                              │ MENÜ (iki dokunuş) / Esc
//!   └──────────────────────────────────────────────┘
//! ```
//!
//! `Playing` sırasında iki oyuncu birbirinden tamamen bağımsızdır: her
//! oyuncunun kendi tepsisi, sipariş sırası (iki oyuncuda aynı siparişler),
//! puanı, serisi ve ceza süresi vardır. Yanlış servis yalnız o oyuncuyu
//! 1,5 sn kilitler.

use crate::canvas::V2;
use crate::fractions::{compare_hint, Frac};
use crate::input::TouchEvent;
use crate::orders::{next_order, Difficulty, Order, DENOMS};
use crate::render::{tray_hit, Buttons, Theme};
use crate::sound::{praise, Cue, Sfx};

pub const COUNTDOWN: f32 = 3.0;
pub const LOCK: f32 = 1.5;
pub const OVER_LOCK: f32 = 1.5;
pub const SERVE_ANIM: f32 = 0.6;
pub const BASE_POINTS: u32 = 100;
/// Bu kadar doğru servisten sonra "Usta Şef" (1,5×) başlar.
pub const CHEF_STREAK: u32 = 3;

pub const P_COLORS: [(u32, u32); 2] = [(0x0077FF, 0x60A5FA), (0xFF5722, 0xFFB74D)];
pub const P_NAMES: [&str; 2] = ["1. OYUNCU", "2. OYUNCU"];

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum State {
    Menu,
    Countdown { t: f32 },
    Playing,
    TimeUp { t: f32 },
}

/// Bir tepsi (pizza ya da iksir kabı): `d` dilim, her dilim dolu/boş.
/// İksirde dolu dilimler hep alttan başlar (sıvı seviyesi).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Tray {
    pub filled: Vec<bool>,
}

impl Tray {
    pub fn new(d: u32) -> Self {
        Self { filled: vec![false; d.max(1) as usize] }
    }

    pub fn d(&self) -> u32 {
        self.filled.len() as u32
    }

    pub fn count(&self) -> u32 {
        self.filled.iter().filter(|&&f| f).count() as u32
    }

    pub fn value(&self) -> Frac {
        Frac::new(self.count(), self.d())
    }

    /// Aynı miktarı yeni dilim sayısıyla yeniden böler (`3/6` → `4/8`);
    /// miktar yeni dilimlere tam sığmıyorsa `None`.
    pub fn redivide(&self, d: u32) -> Option<Tray> {
        let v = self.value().with_denominator(d)?;
        let mut t = Tray::new(d);
        for f in t.filled.iter_mut().take(v.n as usize) {
            *f = true;
        }
        Some(t)
    }

    fn set_level(&mut self, level: usize) {
        for (i, f) in self.filled.iter_mut().enumerate() {
            *f = i < level;
        }
    }
}

/// Parmağın sürdürdüğü boyama: pizzada dokunulan dilimin tersine (dolu →
/// boşalt, boş → doldur), iksirde seviyeyi parmağa getirme.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Stroke {
    pub id: u64,
    pub fill: bool,
}

#[derive(Clone, Debug)]
pub struct Player {
    pub trays: Vec<Tray>,
    pub order_no: usize,
    pub score: u32,
    pub streak: u32,
    pub best_streak: u32,
    pub correct: u32,
    pub wrong: u32,
    /// Yanlış servis cezası (sn).
    pub lock: f32,
    pub strokes: Vec<Stroke>,
    /// Ekrandaki ileti: (ana satır, alt satır, renk, kalan sn).
    pub msg: Option<(String, String, u32, f32)>,
    /// Uçan puan yazıları: (yazı, geçen sn).
    pub popups: Vec<(String, f32)>,
    /// Doğru servis edilen tepsiler (sipariş balonuna uçarken çizilir).
    pub served: Option<(Vec<Tray>, f32)>,
    /// "Usta Şef" yazısının parlaması.
    pub chef_flash: f32,
    /// Hatalı servisler: "istenen → hazırlanan".
    pub missed: Vec<String>,
}

impl Player {
    fn new() -> Self {
        Self {
            trays: vec![Tray::new(1)],
            order_no: 0,
            score: 0,
            streak: 0,
            best_streak: 0,
            correct: 0,
            wrong: 0,
            lock: 0.0,
            strokes: Vec::new(),
            msg: None,
            popups: Vec::new(),
            served: None,
            chef_flash: 0.0,
            missed: Vec::new(),
        }
    }

    pub fn d(&self) -> u32 {
        self.trays[0].d()
    }

    /// Tepsilerin toplam değeri (ortak payda).
    pub fn made(&self) -> Frac {
        Frac::new(self.trays.iter().map(Tray::count).sum(), self.d())
    }

    pub fn is_chef(&self) -> bool {
        self.streak >= CHEF_STREAK
    }

    fn reset_trays(&mut self, n: usize, d: u32) {
        self.trays = vec![Tray::new(d); n];
        self.strokes.clear();
    }

    fn say(&mut self, main: impl Into<String>, sub: impl Into<String>, col: u32, secs: f32) {
        self.msg = Some((main.into(), sub.into(), col, secs));
    }
}

pub struct Game {
    pub state: State,
    pub difficulty: Difficulty,
    pub theme: Theme,
    /// Maç süresi (90 ya da 120 sn).
    pub duration: u32,
    pub remaining: f32,
    /// Ortak sipariş sırası (iki oyuncu aynı siparişleri sırayla alır).
    pub orders: Vec<Order>,
    pub players: [Player; 2],
    pub time: f32,
    /// Oyun başında "BAŞLA!" yazısı.
    pub go_flash: f32,
    pub menu_armed: f32,
    pub quit: bool,
    pub cues: Vec<Cue>,
    pub sound_on: bool,
    rng: fastrand::Rng,
    praise_n: u32,
    last_tick: i32,
}

impl Game {
    pub fn new(seed: u64) -> Self {
        Self {
            state: State::Menu,
            difficulty: Difficulty::Kolay,
            theme: Theme::Pizza,
            duration: 90,
            remaining: 90.0,
            orders: Vec::new(),
            players: [Player::new(), Player::new()],
            time: 0.0,
            go_flash: 0.0,
            menu_armed: 0.0,
            quit: false,
            cues: Vec::new(),
            sound_on: true,
            rng: fastrand::Rng::with_seed(seed),
            praise_n: 0,
            last_tick: -1,
        }
    }

    fn sfx(&mut self, s: Sfx) {
        self.cues.push(Cue::Sfx(s));
    }

    fn say(&mut self, text: &'static str) {
        self.cues.push(Cue::Say(text));
    }

    /// Menü yalnız bunlar değişince yeniden çizilir.
    pub fn menu_signature(&self) -> (bool, Theme, u32) {
        (self.sound_on, self.theme, self.duration)
    }

    pub fn order(&self, p: usize) -> &Order {
        &self.orders[self.players[p].order_no]
    }

    fn ensure_order(&mut self, i: usize) {
        while self.orders.len() <= i {
            let o = next_order(self.difficulty, self.orders.last(), &mut self.rng);
            self.orders.push(o);
        }
    }

    // ───────────────────────── geçişler ─────────────────────────

    pub fn start_match(&mut self, d: Difficulty) {
        self.difficulty = d;
        self.orders.clear();
        self.ensure_order(0);
        self.players = [Player::new(), Player::new()];
        for p in 0..2 {
            self.load_order(p);
        }
        self.remaining = self.duration as f32;
        self.menu_armed = 0.0;
        self.go_flash = 0.0;
        self.last_tick = -1;
        self.state = State::Countdown { t: 0.0 };
        self.sfx(Sfx::Beep);
        self.say("Üç");
    }

    /// Oyuncunun sıradaki siparişine göre boş tepsi hazırlar.
    fn load_order(&mut self, p: usize) {
        let i = self.players[p].order_no;
        self.ensure_order(i);
        let start_d = self.orders[i].start_d;
        let n = self.difficulty.trays();
        self.players[p].reset_trays(n, start_d);
    }

    pub fn go_menu(&mut self) {
        for pl in &mut self.players {
            pl.strokes.clear();
        }
        self.menu_armed = 0.0;
        self.state = State::Menu;
    }

    pub fn escape(&mut self) -> bool {
        if self.state == State::Menu {
            self.quit = true;
            true
        } else {
            self.go_menu();
            false
        }
    }

    pub fn toggle_theme(&mut self) {
        self.theme = match self.theme {
            Theme::Pizza => Theme::Iksir,
            Theme::Iksir => Theme::Pizza,
        };
    }

    pub fn toggle_duration(&mut self) {
        self.duration = if self.duration == 90 { 120 } else { 90 };
    }

    fn time_up(&mut self) {
        for pl in &mut self.players {
            pl.strokes.clear();
            pl.lock = 0.0;
        }
        self.state = State::TimeUp { t: 0.0 };
        self.sfx(Sfx::Gong);
        self.say("Süre bitti!");
    }

    /// Kazanan (berabere ise `None`).
    pub fn winner(&self) -> Option<usize> {
        let (a, b) = (self.players[0].score, self.players[1].score);
        match a.cmp(&b) {
            std::cmp::Ordering::Greater => Some(0),
            std::cmp::Ordering::Less => Some(1),
            std::cmp::Ordering::Equal => None,
        }
    }

    /// Süre sonu öğüdü: (söz, iyi mi). Kaybeden "daha hızlı", yanlışı olan
    /// "daha dikkatli" olmalıdır; ikisi birden de olabilir.
    pub fn end_message(&self, p: usize) -> (&'static str, bool) {
        let pl = &self.players[p];
        if pl.correct + pl.wrong == 0 {
            return ("Hiç servis yapmadın!", false);
        }
        let lost = self.winner().is_some_and(|w| w != p);
        match (lost, pl.wrong > 0) {
            (false, false) => ("Hiç yanlış yok!", true),
            (false, true) => ("Daha dikkatli olmalısın!", false),
            (true, false) => ("Hiç yanlış yok, daha hızlı olmalısın!", false),
            (true, true) => ("Daha hızlı ve daha dikkatli olmalısın!", false),
        }
    }

    // ───────────────────────── oyuncu eylemleri ─────────────────────────

    fn can_act(&self, p: usize) -> bool {
        self.state == State::Playing && self.players[p].lock <= 0.0
    }

    pub fn clear(&mut self, p: usize) {
        if !self.can_act(p) {
            return;
        }
        let d = self.players[p].d();
        let n = self.players[p].trays.len();
        self.players[p].reset_trays(n, d);
        self.sfx(Sfx::Tap);
    }

    /// Tepsileri `d` dilime yeniden böler (dolu miktar korunur).
    pub fn divide(&mut self, p: usize, d: u32) {
        if !self.can_act(p) {
            return;
        }
        let locked = self.order(p).locked_d;
        let pl = &mut self.players[p];
        if pl.d() == d {
            return;
        }
        if locked == Some(d) {
            pl.say(format!("{d}'lik dilim kilitli!"), "Denk bir kesirle hazırla.", 0xFF8C00, 1.6);
            self.sfx(Sfx::Wrong);
            return;
        }
        pl.strokes.clear();
        let new: Option<Vec<Tray>> = pl.trays.iter().map(|t| t.redivide(d)).collect();
        match new {
            Some(t) => pl.trays = t,
            None => {
                let made = pl.made();
                let n = pl.trays.len();
                pl.reset_trays(n, d);
                pl.say(format!("{made} → {d} dilime sığmaz"), "Tepsi boşaltıldı.", 0xFF8C00, 1.6);
            }
        }
        self.sfx(Sfx::Cut);
    }

    pub fn serve(&mut self, p: usize) {
        if !self.can_act(p) {
            return;
        }
        let made = self.players[p].made();
        if made.n == 0 {
            self.players[p].say("Tepsi boş!", "Önce dilimleri doldur.", 0xFF8C00, 1.2);
            self.sfx(Sfx::Tap);
            return;
        }
        let order = self.order(p).clone();
        if order.accepts(made) {
            let pl = &mut self.players[p];
            let chef = pl.is_chef();
            let pts = if chef { BASE_POINTS * 3 / 2 } else { BASE_POINTS };
            pl.score += pts;
            pl.correct += 1;
            pl.streak += 1;
            pl.best_streak = pl.best_streak.max(pl.streak);
            pl.popups.push((format!("+{pts}"), 0.0));
            pl.served = Some((pl.trays.clone(), 0.0));
            pl.order_no += 1;
            let target = order.target();
            let sub = if made == target {
                String::new()
            } else {
                format!("{made} = {}", if order.expr.is_sum() { target.to_string() } else { order.expr.to_string() })
            };
            let entering_chef = pl.streak == CHEF_STREAK;
            if entering_chef {
                pl.chef_flash = 2.0;
                pl.say("USTA ŞEF!", "Şimdi her servis ×1,5 puan", 0xFACC15, 1.6);
            } else {
                let (_, shown) = praise(self.praise_n);
                pl.say(shown, sub, 0x7CFF6B, 1.0);
            }
            self.load_order(p);
            self.sfx(Sfx::Correct);
            if entering_chef {
                self.sfx(Sfx::Chef);
                self.say("Usta şef!");
            } else {
                // övgü her servise değil, üçte birine: anons kuyruğu dolmasın
                if self.praise_n % 3 == 0 {
                    self.say(praise(self.praise_n).0);
                }
            }
            self.praise_n += 1;
        } else {
            let pl = &mut self.players[p];
            pl.wrong += 1;
            pl.streak = 0;
            pl.lock = LOCK;
            pl.strokes.clear();
            pl.missed.push(format!("{} istendi → {made} yapıldı", order.expr));
            pl.say("YANLIŞ KESİR!", compare_hint(made, order.target()), 0xFF5252, LOCK);
            self.sfx(Sfx::Wrong);
            self.say("Yanlış kesir!");
        }
    }

    fn paint(&mut self, p: usize, id: u64, pos: V2, down: bool) {
        let theme = self.theme;
        let pl = &mut self.players[p];
        let Some(si) = pl.strokes.iter().position(|s| s.id == id) else { return };
        let n = pl.trays.len();
        let d = pl.d();
        let Some((ti, slot)) = tray_hit(theme, p, n, d, pos, !down) else { return };
        let tray = &mut pl.trays[ti];
        let changed = match theme {
            Theme::Pizza => {
                if down {
                    pl.strokes[si].fill = !tray.filled[slot];
                }
                let want = pl.strokes[si].fill;
                let old = tray.filled[slot];
                tray.filled[slot] = want;
                old != want
            }
            Theme::Iksir => {
                let level = tray.count() as usize;
                if down {
                    // en üst dolu dilime dokunmak onu boşaltır
                    pl.strokes[si].fill = slot + 1 != level;
                }
                let new = if pl.strokes[si].fill { slot + 1 } else { slot };
                tray.set_level(new);
                new != level
            }
        };
        if changed {
            self.sfx(if theme == Theme::Pizza { Sfx::Slice } else { Sfx::Pour });
        }
    }

    // ───────────────────────── dokunma ─────────────────────────

    pub fn touch(&mut self, ev: TouchEvent) {
        let b = Buttons::get();
        match ev {
            TouchEvent::Down { id, player, pos } => match self.state {
                State::Menu => {
                    for (i, r) in b.modes.iter().enumerate() {
                        if r.contains(pos) {
                            self.start_match(Difficulty::ALL[i]);
                            return;
                        }
                    }
                    if b.theme.contains(pos) {
                        self.toggle_theme();
                        self.sfx(Sfx::Tap);
                    } else if b.duration.contains(pos) {
                        self.toggle_duration();
                        self.sfx(Sfx::Tap);
                    } else if b.mute.contains(pos) {
                        self.sound_on = !self.sound_on;
                        self.sfx(Sfx::Tap);
                    } else if b.quit.contains(pos) {
                        self.quit = true;
                    }
                }
                State::TimeUp { t } => {
                    if t >= OVER_LOCK {
                        if b.again.contains(pos) {
                            self.start_match(self.difficulty);
                        } else if b.to_menu.contains(pos) {
                            self.go_menu();
                        }
                    }
                }
                State::Countdown { .. } | State::Playing => {
                    if b.menu.contains(pos) {
                        if self.menu_armed > 0.0 {
                            self.go_menu();
                        } else {
                            self.menu_armed = 2.5;
                            self.sfx(Sfx::Tap);
                        }
                        return;
                    }
                    if !self.can_act(player) {
                        return;
                    }
                    for (i, &d) in DENOMS.iter().enumerate() {
                        if Buttons::divide(player, i).contains(pos) {
                            self.divide(player, d);
                            return;
                        }
                    }
                    if Buttons::clear(player).contains(pos) {
                        self.clear(player);
                    } else if Buttons::serve(player).contains(pos) {
                        self.serve(player);
                    } else {
                        self.players[player].strokes.push(Stroke { id, fill: true });
                        self.paint(player, id, pos, true);
                        // tepsinin dışına inen parmak boyama başlatmaz
                        if tray_hit(self.theme, player, self.players[player].trays.len(), self.players[player].d(), pos, false).is_none() {
                            self.players[player].strokes.retain(|s| s.id != id);
                        }
                    }
                }
            },
            TouchEvent::Move { id, pos } => {
                if self.state == State::Playing {
                    for p in 0..2 {
                        if self.players[p].strokes.iter().any(|s| s.id == id) && self.players[p].lock <= 0.0 {
                            self.paint(p, id, pos, false);
                        }
                    }
                }
            }
            TouchEvent::Up { id } => {
                for pl in &mut self.players {
                    pl.strokes.retain(|s| s.id != id);
                }
            }
        }
    }

    // ───────────────────────── zaman ─────────────────────────

    pub fn update(&mut self, dt: f32) {
        let dt = dt.min(0.1);
        self.time += dt;
        self.menu_armed = (self.menu_armed - dt).max(0.0);
        self.go_flash = (self.go_flash - dt).max(0.0);
        for pl in &mut self.players {
            pl.lock = (pl.lock - dt).max(0.0);
            pl.chef_flash = (pl.chef_flash - dt).max(0.0);
            if let Some((_, _, _, left)) = &mut pl.msg {
                *left -= dt;
                if *left <= 0.0 {
                    pl.msg = None;
                }
            }
            for (_, t) in &mut pl.popups {
                *t += dt;
            }
            pl.popups.retain(|(_, t)| *t < 1.2);
            if let Some((_, t)) = &mut pl.served {
                *t += dt;
                if *t >= SERVE_ANIM {
                    pl.served = None;
                }
            }
        }
        match self.state {
            State::Menu => {}
            State::Countdown { t } => {
                let nt = t + dt;
                let (a, b) = (t.floor() as i32, nt.floor() as i32);
                if nt >= COUNTDOWN {
                    self.state = State::Playing;
                    self.go_flash = 0.8;
                    self.sfx(Sfx::Fanfare);
                    self.say("Başla!");
                } else {
                    if b > a {
                        self.sfx(Sfx::Beep);
                        self.say(if b == 1 { "İki" } else { "Bir" });
                    }
                    self.state = State::Countdown { t: nt };
                }
            }
            State::Playing => {
                self.remaining -= dt;
                let left = self.remaining.ceil() as i32;
                if (1..=5).contains(&left) && left != self.last_tick {
                    self.last_tick = left;
                    self.sfx(Sfx::Beep);
                }
                if self.remaining <= 0.0 {
                    self.remaining = 0.0;
                    self.time_up();
                }
            }
            State::TimeUp { t } => {
                let nt = t + dt;
                if t < 1.6 && nt >= 1.6 {
                    match self.winner() {
                        Some(0) => self.say("Birinci oyuncu kazandı!"),
                        Some(_) => self.say("İkinci oyuncu kazandı!"),
                        None => self.say("Berabere!"),
                    }
                    self.sfx(Sfx::Fanfare);
                }
                self.state = State::TimeUp { t: nt };
            }
        }
    }

    // ───────────────────────── önizleme/deneme yardımcıları ─────────────────────────

    /// Oyuncunun tepsisini siparişin örnek çözümüyle doldurur.
    pub fn debug_solve(&mut self, p: usize) {
        let Some(ex) = self.order(p).example() else { return };
        self.fill_value(p, ex);
    }

    /// Tepsiyi `f` paydasına böler, `f.n` dilim doldurur.
    pub fn fill_value(&mut self, p: usize, f: Frac) {
        let n = self.players[p].trays.len();
        self.players[p].reset_trays(n, f.d);
        let mut left = f.n as usize;
        for t in &mut self.players[p].trays {
            let k = left.min(t.filled.len());
            t.set_level(k);
            left -= k;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::canvas::v2;
    use crate::fractions::Expr;
    use crate::render::tray_layout;

    fn playing(d: Difficulty) -> Game {
        let mut g = Game::new(42);
        g.start_match(d);
        for _ in 0..40 {
            g.update(0.1);
        }
        assert_eq!(g.state, State::Playing);
        g
    }

    fn set_order(g: &mut Game, p: usize, f: Frac) {
        let i = g.players[p].order_no;
        g.orders[i] = Order { expr: Expr::single(f), start_d: 1, locked_d: None };
    }

    #[test]
    fn durum_makinesi() {
        let mut g = Game::new(1);
        assert_eq!(g.state, State::Menu);
        g.start_match(Difficulty::Kolay);
        assert!(matches!(g.state, State::Countdown { .. }));
        for _ in 0..200 {
            g.update(1.0 / 60.0);
        }
        assert_eq!(g.state, State::Playing);
        assert!(g.cues.contains(&Cue::Say("Başla!")));
        for _ in 0..(91 * 10) {
            g.update(0.1);
        }
        assert!(matches!(g.state, State::TimeUp { .. }));
        assert_eq!(g.remaining, 0.0);
        for _ in 0..20 {
            g.update(0.1);
        }
        assert!(g.cues.contains(&Cue::Say("Berabere!")));
    }

    #[test]
    fn denk_kesir_servisi_kabul_edilir_ve_puanlanir() {
        let mut g = playing(Difficulty::Kolay);
        set_order(&mut g, 0, Frac::new(2, 4));
        g.fill_value(0, Frac::new(4, 8));
        g.serve(0);
        assert_eq!(g.players[0].score, 100);
        assert_eq!(g.players[0].order_no, 1);
        assert_eq!(g.players[0].made().n, 0, "yeni boş tepsi");
        assert_eq!(g.players[1].score, 0);
    }

    #[test]
    fn usta_sef_seriden_sonra_bucuk_kat() {
        let mut g = playing(Difficulty::Kolay);
        for _ in 0..4 {
            g.debug_solve(1);
            g.serve(1);
        }
        // 3 × 100 + 1 × 150
        assert_eq!(g.players[1].score, 450);
        assert!(g.players[1].is_chef());
        assert!(g.cues.contains(&Cue::Say("Usta şef!")));
    }

    #[test]
    fn yanlis_servis_kilitler_ve_seriyi_bozar() {
        let mut g = playing(Difficulty::Kolay);
        g.debug_solve(0);
        g.serve(0);
        set_order(&mut g, 0, Frac::new(1, 2));
        g.fill_value(0, Frac::new(3, 8));
        g.serve(0);
        let pl = &g.players[0];
        assert_eq!((pl.score, pl.streak, pl.wrong), (100, 0, 1));
        assert!(pl.lock > 0.0);
        assert_eq!(pl.msg.as_ref().unwrap().1, "3/8 < 1/2 (= 4/8)");
        // kilitliyken servis ve bölme işlemez; rakip etkilenmez
        g.serve(0);
        g.divide(0, 2);
        assert_eq!(g.players[0].wrong, 1);
        assert_eq!(g.players[0].d(), 8);
        g.debug_solve(1);
        g.serve(1);
        assert_eq!(g.players[1].score, 100);
        for _ in 0..16 {
            g.update(0.1);
        }
        g.divide(0, 4);
        assert_eq!(g.players[0].d(), 4);
    }

    #[test]
    fn sonuc_ogutleri() {
        let mut g = playing(Difficulty::Kolay);
        assert_eq!(g.end_message(0).0, "Hiç servis yapmadın!");
        // 1. oyuncu hatasız kazanır, 2. oyuncu hatasız kaybeder
        for _ in 0..2 {
            g.debug_solve(0);
            g.serve(0);
        }
        g.debug_solve(1);
        g.serve(1);
        assert_eq!(g.end_message(0), ("Hiç yanlış yok!", true));
        assert_eq!(g.end_message(1).0, "Hiç yanlış yok, daha hızlı olmalısın!");
        // 2. oyuncu yanlış yapar
        set_order(&mut g, 1, Frac::new(1, 2));
        g.fill_value(1, Frac::new(1, 3));
        g.serve(1);
        assert_eq!(g.end_message(1).0, "Daha hızlı ve daha dikkatli olmalısın!");
        // kazanan da yanlış yaparsa
        for _ in 0..16 {
            g.update(0.1);
        }
        set_order(&mut g, 0, Frac::new(1, 2));
        g.fill_value(0, Frac::new(1, 3));
        g.serve(0);
        assert_eq!(g.end_message(0).0, "Daha dikkatli olmalısın!");
    }

    #[test]
    fn bolme_miktari_korur() {
        let mut g = playing(Difficulty::Kolay);
        g.fill_value(0, Frac::new(3, 6));
        g.divide(0, 8);
        assert_eq!(g.players[0].made(), Frac::new(4, 8));
        g.divide(0, 2);
        assert_eq!(g.players[0].made(), Frac::new(1, 2));
        g.divide(0, 3);
        assert_eq!(g.players[0].made(), Frac::new(0, 3), "sığmayınca boşaltılır");
    }

    #[test]
    fn orta_kilitli_payda() {
        let mut g = playing(Difficulty::Orta);
        let o = g.order(0).clone();
        let locked = o.locked_d.unwrap();
        assert_eq!(g.players[0].d(), o.start_d);
        g.divide(0, locked);
        assert_eq!(g.players[0].d(), o.start_d);
        g.debug_solve(0);
        g.serve(0);
        assert_eq!(g.players[0].score, 100);
    }

    #[test]
    fn usta_iki_tepsi_toplami() {
        let mut g = playing(Difficulty::Usta);
        let i = g.players[0].order_no;
        g.orders[i] = Order { expr: Expr::single(Frac::new(5, 4)), start_d: 1, locked_d: None };
        g.fill_value(0, Frac::new(5, 4));
        assert_eq!(g.players[0].trays.len(), 2);
        assert_eq!(g.players[0].trays[0].count(), 4);
        assert_eq!(g.players[0].trays[1].count(), 1);
        g.serve(0);
        assert_eq!(g.players[0].score, 100);
    }

    #[test]
    fn iki_oyuncu_ayni_anda_dokunur() {
        let mut g = playing(Difficulty::Kolay);
        g.divide(0, 4);
        g.divide(1, 4);
        let (c0, r0) = tray_layout(0, 1)[0];
        let (c1, r1) = tray_layout(1, 1)[0];
        // sağ üst çeyrek (0. dilim) — iki parmak aynı anda iner, sürükler
        g.touch(TouchEvent::Down { id: 10, player: 0, pos: c0 + v2(r0 * 0.4, -r0 * 0.5) });
        g.touch(TouchEvent::Down { id: 20, player: 1, pos: c1 + v2(r1 * 0.4, -r1 * 0.5) });
        g.touch(TouchEvent::Move { id: 10, pos: c0 + v2(r0 * 0.5, r0 * 0.4) });
        g.touch(TouchEvent::Move { id: 20, pos: c1 + v2(-r1 * 0.5, r1 * 0.4) });
        assert_eq!(g.players[0].made(), Frac::new(2, 4));
        assert_eq!(g.players[1].trays[0].filled, vec![true, false, true, false]);
        g.touch(TouchEvent::Up { id: 10 });
        g.touch(TouchEvent::Up { id: 20 });
        // dolu dilimden başlayan vuruş boşaltır
        g.touch(TouchEvent::Down { id: 11, player: 0, pos: c0 + v2(r0 * 0.4, -r0 * 0.5) });
        assert_eq!(g.players[0].made(), Frac::new(1, 4));
    }

    #[test]
    fn iksir_seviyesi() {
        let mut g = playing(Difficulty::Kolay);
        g.theme = Theme::Iksir;
        g.divide(0, 4);
        let (c, r) = tray_layout(0, 1)[0];
        let (_, top, _, h) = crate::render::flask_rect(c, r);
        let slot_y = |k: f32| top + h - (k + 0.5) * h / 4.0;
        g.touch(TouchEvent::Down { id: 1, player: 0, pos: v2(c.x, slot_y(2.0)) });
        assert_eq!(g.players[0].made(), Frac::new(3, 4));
        g.touch(TouchEvent::Up { id: 1 });
        g.touch(TouchEvent::Down { id: 2, player: 0, pos: v2(c.x, slot_y(2.0)) });
        assert_eq!(g.players[0].made(), Frac::new(2, 4), "en üst dilime dokunmak boşaltır");
    }
}
