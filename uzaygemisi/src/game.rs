//! Oyun durumu ve kuralları.
//!
//! ```text
//!  Menu ──mod seç──► Countdown (3-2-1, 3 sn) ──► Combat (90/120 sn) ──► MatchOver ── TEKRAR OYNA / ANA MENÜ
//!   ▲                                              │ MENÜ (iki dokunuş) / Esc
//!   └──────────────────────────────────────────────┘
//! ```
//!
//! `Combat` sırasında iki oyuncu birbirinden bağımsızdır: her oyuncunun kendi
//! radarı, hedef sırası (iki oyuncuda aynı hedefler), puanı ve ceza süresi
//! vardır. Iskalama yalnız o oyuncunun radarını 1 sn kilitler.
//!
//! **Nişan ve ateş:** parmak radara inince nişangah en yakın tam sayı
//! kesişimine kilitlenir; parmak sürüklendikçe kesişimden kesişime atlar,
//! parmak kalkınca lazer ateşlenir. Kısa bir dokunuş da aynı anda nişan alıp
//! ateş eder. Parmak radarın dışına çıkıp orada kalkarsa atış yapılmaz.

use crate::cartesian::{fmt_p, miss_hint, next_task, Difficulty, Task, P};
use crate::input::TouchEvent;
use crate::render::{plane, Buttons};
use crate::sound::{praise, Cue, Sfx};

pub const COUNTDOWN: f32 = 3.0;
pub const LOCK: f32 = 1.0;
pub const OVER_LOCK: f32 = 1.5;
pub const POINTS: u32 = 100;
/// Lazerin hedefe varma süresi (yalnız görünüş; sonuç anında hesaplanır).
pub const LASER: f32 = 0.18;
/// Atış izinin ekranda kalma süresi.
pub const SHOT_LIFE: f32 = 1.4;

pub const P_COLORS: [(u32, u32); 2] = [(0x0077FF, 0x60A5FA), (0xFF5722, 0xFFB74D)];
pub const P_NAMES: [&str; 2] = ["1. OYUNCU", "2. OYUNCU"];

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum State {
    Menu,
    Countdown { t: f32 },
    Combat,
    MatchOver { t: f32 },
}

/// Parmağın tuttuğu nişan: `at` o an kilitlendiği kesişim (radar dışında `None`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Aim {
    pub id: u64,
    pub at: Option<P>,
}

/// Ateşlenmiş bir lazer ve sonucu.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shot {
    pub at: P,
    pub hit: bool,
    pub t: f32,
}

#[derive(Clone, Debug)]
pub struct Player {
    pub task_no: usize,
    pub score: u32,
    pub hits: u32,
    pub misses: u32,
    pub streak: u32,
    pub best_streak: u32,
    /// Iskalama cezası (sn).
    pub lock: f32,
    pub aim: Option<Aim>,
    pub shots: Vec<Shot>,
    /// Ekrandaki ileti: (ana satır, alt satır, renk, kalan sn).
    pub msg: Option<(String, String, u32, f32)>,
    /// Uçan puan yazıları: (yazı, nokta, geçen sn).
    pub popups: Vec<(String, P, f32)>,
    /// Iskalanan hedefler: "istenen → atış".
    pub missed: Vec<String>,
}

impl Player {
    fn new() -> Self {
        Self {
            task_no: 0,
            score: 0,
            hits: 0,
            misses: 0,
            streak: 0,
            best_streak: 0,
            lock: 0.0,
            aim: None,
            shots: Vec::new(),
            msg: None,
            popups: Vec::new(),
            missed: Vec::new(),
        }
    }
}

pub struct Game {
    pub state: State,
    pub difficulty: Difficulty,
    /// Maç süresi (90 ya da 120 sn).
    pub duration: u32,
    pub remaining: f32,
    /// Ortak hedef sırası.
    pub tasks: Vec<Task>,
    pub players: [Player; 2],
    pub time: f32,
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
            duration: 90,
            remaining: 90.0,
            tasks: Vec::new(),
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

    pub fn menu_signature(&self) -> (bool, u32) {
        (self.sound_on, self.duration)
    }

    pub fn task(&self, p: usize) -> &Task {
        &self.tasks[self.players[p].task_no]
    }

    fn ensure_task(&mut self, i: usize) {
        while self.tasks.len() <= i {
            let t = next_task(self.difficulty, self.tasks.last(), &mut self.rng);
            self.tasks.push(t);
        }
    }

    // ───────────────────────── geçişler ─────────────────────────

    pub fn start_match(&mut self, d: Difficulty) {
        self.difficulty = d;
        self.tasks.clear();
        self.ensure_task(0);
        self.players = [Player::new(), Player::new()];
        self.remaining = self.duration as f32;
        self.menu_armed = 0.0;
        self.go_flash = 0.0;
        self.last_tick = -1;
        self.state = State::Countdown { t: 0.0 };
        self.sfx(Sfx::Beep);
        self.say("Üç");
    }

    pub fn go_menu(&mut self) {
        for pl in &mut self.players {
            pl.aim = None;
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

    pub fn toggle_duration(&mut self) {
        self.duration = if self.duration == 90 { 120 } else { 90 };
    }

    fn match_over(&mut self) {
        for pl in &mut self.players {
            pl.aim = None;
            pl.lock = 0.0;
        }
        self.state = State::MatchOver { t: 0.0 };
        self.sfx(Sfx::Gong);
        self.say("Süre bitti!");
    }

    /// En çok hedef imha eden kazanır (berabere ise `None`).
    pub fn winner(&self) -> Option<usize> {
        match self.players[0].hits.cmp(&self.players[1].hits) {
            std::cmp::Ordering::Greater => Some(0),
            std::cmp::Ordering::Less => Some(1),
            std::cmp::Ordering::Equal => None,
        }
    }

    /// Süre sonu öğüdü: (söz, iyi mi). Kaybeden "daha hızlı", ıskalayan
    /// "daha dikkatli" olmalıdır.
    pub fn end_message(&self, p: usize) -> (&'static str, bool) {
        let pl = &self.players[p];
        if pl.hits + pl.misses == 0 {
            return ("Hiç atış yapmadın!", false);
        }
        let lost = self.winner().is_some_and(|w| w != p);
        match (lost, pl.misses > 0) {
            (false, false) => ("Hiç ıska yok!", true),
            (false, true) => ("Daha dikkatli olmalısın!", false),
            (true, false) => ("Hiç ıska yok, daha hızlı olmalısın!", false),
            (true, true) => ("Daha hızlı ve daha dikkatli olmalısın!", false),
        }
    }

    // ───────────────────────── atış ─────────────────────────

    fn can_act(&self, p: usize) -> bool {
        self.state == State::Combat && self.players[p].lock <= 0.0
    }

    /// `at` kesişimine lazer ateşler.
    pub fn fire(&mut self, p: usize, at: P) {
        if !self.can_act(p) {
            return;
        }
        let task = *self.task(p);
        let want = task.answer();
        self.sfx(Sfx::Laser);
        let pl = &mut self.players[p];
        let hit = at == want;
        pl.shots.push(Shot { at, hit, t: 0.0 });
        if hit {
            pl.hits += 1;
            pl.score += POINTS;
            pl.streak += 1;
            pl.best_streak = pl.best_streak.max(pl.streak);
            pl.popups.push((format!("+{POINTS}"), at, 0.0));
            pl.task_no += 1;
            let (_, shown) = praise(self.praise_n);
            pl.msg = Some((format!("{shown}  {} imha edildi", fmt_p(at)), String::new(), 0x7CFF6B, 0.8));
            let next = pl.task_no;
            self.ensure_task(next);
            self.sfx(Sfx::Boom);
            // övgü her üç isabette bir: anons kuyruğu dolmasın
            if self.praise_n % 3 == 0 {
                self.say(praise(self.praise_n).0);
            }
            self.praise_n += 1;
        } else {
            pl.misses += 1;
            pl.streak = 0;
            pl.lock = LOCK;
            pl.aim = None;
            pl.missed.push(format!("{} istendi → {} vuruldu", task.short(), fmt_p(at)));
            pl.msg = Some((format!("Atış: {} — Hatalı!", fmt_p(at)), miss_hint(at, want).to_string(), 0xFF5252, LOCK + 0.6));
            self.sfx(Sfx::Wrong);
            self.say("Hatalı atış!");
        }
    }

    // ───────────────────────── dokunma ─────────────────────────

    fn snap(&self, p: usize, pos: crate::canvas::V2) -> Option<P> {
        plane(p, self.difficulty).snap(pos)
    }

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
                    if b.duration.contains(pos) {
                        self.toggle_duration();
                        self.sfx(Sfx::Tap);
                    } else if b.mute.contains(pos) {
                        self.sound_on = !self.sound_on;
                        self.sfx(Sfx::Tap);
                    } else if b.quit.contains(pos) {
                        self.quit = true;
                    }
                }
                State::MatchOver { t } => {
                    if t >= OVER_LOCK {
                        if b.again.contains(pos) {
                            self.start_match(self.difficulty);
                        } else if b.to_menu.contains(pos) {
                            self.go_menu();
                        }
                    }
                }
                State::Countdown { .. } | State::Combat => {
                    if b.menu.contains(pos) {
                        if self.menu_armed > 0.0 {
                            self.go_menu();
                        } else {
                            self.menu_armed = 2.5;
                            self.sfx(Sfx::Tap);
                        }
                        return;
                    }
                    if !self.can_act(player) || self.players[player].aim.is_some() {
                        return;
                    }
                    if let Some(at) = self.snap(player, pos) {
                        self.players[player].aim = Some(Aim { id, at: Some(at) });
                        self.sfx(Sfx::Tick);
                    }
                }
            },
            TouchEvent::Move { id, pos } => {
                for p in 0..2 {
                    let at = self.snap(p, pos);
                    if let Some(aim) = &mut self.players[p].aim {
                        if aim.id == id && aim.at != at {
                            aim.at = at;
                            if at.is_some() {
                                self.cues.push(Cue::Sfx(Sfx::Tick));
                            }
                        }
                    }
                }
            }
            TouchEvent::Up { id } => {
                for p in 0..2 {
                    if let Some(aim) = self.players[p].aim {
                        if aim.id == id {
                            self.players[p].aim = None;
                            if let Some(at) = aim.at {
                                self.fire(p, at);
                            }
                        }
                    }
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
            if let Some((_, _, _, left)) = &mut pl.msg {
                *left -= dt;
                if *left <= 0.0 {
                    pl.msg = None;
                }
            }
            for s in &mut pl.shots {
                s.t += dt;
            }
            pl.shots.retain(|s| s.t < SHOT_LIFE);
            for (_, _, t) in &mut pl.popups {
                *t += dt;
            }
            pl.popups.retain(|(_, _, t)| *t < 1.2);
        }
        match self.state {
            State::Menu => {}
            State::Countdown { t } => {
                let nt = t + dt;
                if nt >= COUNTDOWN {
                    self.state = State::Combat;
                    self.go_flash = 0.8;
                    self.sfx(Sfx::Fanfare);
                    self.say("Başla!");
                } else {
                    if nt.floor() > t.floor() {
                        self.sfx(Sfx::Beep);
                        self.say(if nt.floor() as i32 == 1 { "İki" } else { "Bir" });
                    }
                    self.state = State::Countdown { t: nt };
                }
            }
            State::Combat => {
                self.remaining -= dt;
                let left = self.remaining.ceil() as i32;
                if (1..=5).contains(&left) && left != self.last_tick {
                    self.last_tick = left;
                    self.sfx(Sfx::Beep);
                }
                if self.remaining <= 0.0 {
                    self.remaining = 0.0;
                    self.match_over();
                }
            }
            State::MatchOver { t } => {
                let nt = t + dt;
                if t < 1.6 && nt >= 1.6 {
                    match self.winner() {
                        Some(0) => self.say("Birinci oyuncu kazandı!"),
                        Some(_) => self.say("İkinci oyuncu kazandı!"),
                        None => self.say("Berabere!"),
                    }
                    self.sfx(Sfx::Fanfare);
                }
                self.state = State::MatchOver { t: nt };
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn combat(d: Difficulty) -> Game {
        let mut g = Game::new(42);
        g.start_match(d);
        for _ in 0..40 {
            g.update(0.1);
        }
        assert_eq!(g.state, State::Combat);
        g
    }

    fn tap(g: &mut Game, p: usize, id: u64, at: P) {
        let pos = plane(p, g.difficulty).to_screen(at);
        g.touch(TouchEvent::Down { id, player: p, pos });
        g.touch(TouchEvent::Up { id });
    }

    #[test]
    fn durum_makinesi() {
        let mut g = Game::new(1);
        assert_eq!(g.state, State::Menu);
        g.start_match(Difficulty::Kolay);
        assert!(matches!(g.state, State::Countdown { .. }));
        for _ in 0..40 {
            g.update(0.1);
        }
        assert_eq!(g.state, State::Combat);
        assert!(g.cues.contains(&Cue::Say("Başla!")));
        for _ in 0..(91 * 10) {
            g.update(0.1);
        }
        assert!(matches!(g.state, State::MatchOver { .. }));
        for _ in 0..20 {
            g.update(0.1);
        }
        assert!(g.cues.contains(&Cue::Say("Berabere!")));
    }

    #[test]
    fn isabet_puan_ve_yeni_hedef() {
        let mut g = combat(Difficulty::Orta);
        let want = g.task(0).answer();
        tap(&mut g, 0, 1, want);
        let pl = &g.players[0];
        assert_eq!((pl.hits, pl.score, pl.task_no), (1, 100, 1));
        assert!(pl.shots[0].hit);
        assert_ne!(g.task(0).answer(), want);
        assert_eq!(g.players[1].score, 0);
    }

    #[test]
    fn iskalama_kilitler() {
        let mut g = combat(Difficulty::Orta);
        let want = g.task(0).answer();
        let wrong = if want.0 < 5 { (want.0 + 1, want.1) } else { (want.0 - 1, want.1) };
        tap(&mut g, 0, 1, wrong);
        let pl = &g.players[0];
        assert_eq!((pl.misses, pl.lock > 0.0, pl.task_no), (1, true, 0));
        assert!(pl.msg.as_ref().unwrap().0.contains("Hatalı"));
        // kilitliyken ateş edilemez
        tap(&mut g, 0, 2, want);
        assert_eq!(g.players[0].hits, 0);
        // rakip etkilenmez
        let w1 = g.task(1).answer();
        tap(&mut g, 1, 3, w1);
        assert_eq!(g.players[1].hits, 1);
        for _ in 0..11 {
            g.update(0.1);
        }
        tap(&mut g, 0, 4, want);
        assert_eq!(g.players[0].hits, 1);
    }

    #[test]
    fn surukleyip_kaldirinca_ates() {
        let mut g = combat(Difficulty::Orta);
        let want = g.task(0).answer();
        let pl = plane(0, g.difficulty);
        let start = if want == (0, 0) { (1, 1) } else { (0, 0) };
        g.touch(TouchEvent::Down { id: 7, player: 0, pos: pl.to_screen(start) });
        assert_eq!(g.players[0].aim.unwrap().at, Some(start));
        g.touch(TouchEvent::Move { id: 7, pos: pl.to_screen_f(want.0 as f32 + 0.3, want.1 as f32 - 0.3) });
        assert_eq!(g.players[0].aim.unwrap().at, Some(want));
        assert_eq!(g.players[0].hits, 0, "kalkmadan ateş yok");
        g.touch(TouchEvent::Up { id: 7 });
        assert_eq!(g.players[0].hits, 1);
        // radar dışında kalkan parmak ateş etmez
        g.touch(TouchEvent::Down { id: 8, player: 0, pos: pl.to_screen((1, 1)) });
        g.touch(TouchEvent::Move { id: 8, pos: pl.to_screen_f(9.0, 0.0) });
        g.touch(TouchEvent::Up { id: 8 });
        assert_eq!(g.players[0].hits + g.players[0].misses, 1);
    }

    #[test]
    fn iki_oyuncu_ayni_anda() {
        let mut g = combat(Difficulty::Kolay);
        let (w0, w1) = (g.task(0).answer(), g.task(1).answer());
        assert_eq!(w0, w1, "iki oyuncuya aynı hedef");
        let (p0, p1) = (plane(0, g.difficulty), plane(1, g.difficulty));
        g.touch(TouchEvent::Down { id: 1, player: 0, pos: p0.to_screen(w0) });
        g.touch(TouchEvent::Down { id: 2, player: 1, pos: p1.to_screen(w1) });
        // 1. oyuncunun ikinci parmağı nişanı bozmaz
        g.touch(TouchEvent::Down { id: 3, player: 0, pos: p0.to_screen((0, 0)) });
        g.touch(TouchEvent::Up { id: 3 });
        g.touch(TouchEvent::Up { id: 2 });
        g.touch(TouchEvent::Up { id: 1 });
        assert_eq!((g.players[0].hits, g.players[1].hits), (1, 1));
        assert_eq!(g.players[0].misses, 0);
    }

    #[test]
    fn usta_donusum_hedefi() {
        let mut g = combat(Difficulty::Usta);
        g.tasks[0] = Task::ReflectX((-2, 4));
        tap(&mut g, 0, 1, (-2, 4));
        assert_eq!(g.players[0].misses, 1, "kaynağı vurmak ıskadır");
        for _ in 0..11 {
            g.update(0.1);
        }
        tap(&mut g, 0, 2, (-2, -4));
        assert_eq!(g.players[0].hits, 1);
    }

    #[test]
    fn sonuc_ogutleri() {
        let mut g = combat(Difficulty::Kolay);
        assert_eq!(g.end_message(0).0, "Hiç atış yapmadın!");
        for _ in 0..2 {
            let w = g.task(0).answer();
            tap(&mut g, 0, 1, w);
        }
        let w = g.task(1).answer();
        tap(&mut g, 1, 2, w);
        assert_eq!(g.end_message(0), ("Hiç ıska yok!", true));
        assert_eq!(g.end_message(1).0, "Hiç ıska yok, daha hızlı olmalısın!");
        let w = g.task(1).answer();
        tap(&mut g, 1, 3, if w == (0, 1) { (1, 0) } else { (0, 1) });
        assert_eq!(g.end_message(1).0, "Daha hızlı ve daha dikkatli olmalısın!");
    }
}
