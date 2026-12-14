//! Oyun durumu ve kuralları.
//!
//! ```text
//!  Menu ──mod seç──► Countdown (3-2-1) ──► Balancing (90/120 sn) ──► MatchOver ── TEKRAR OYNA / ANA MENÜ
//!   ▲                                        │   ▲
//!   │                                        ▼   │ 1,3 sn sonra yeni denklem
//!   │                         (oyuncu başına) SolvedEffect
//!   └────────────── MENÜ (iki dokunuş) / Esc ┘
//! ```
//!
//! `Balancing` maçın ortak durumudur; `SolvedEffect` her oyuncunun kendi
//! evresidir ([`Phase`]): biri denklemi çözüp kristal patlamasını izlerken
//! öbürü kendi terazisinde çalışmayı sürdürür. İki oyuncuya aynı denklemler
//! aynı sırayla gelir, herkes kendi hızında ilerler.
//!
//! **Hamle:** işlem düğmesine dokunulunca hamle önce doğrulanır
//! ([`Equation::apply`]). Geçerliyse önce sol kefe, kısa bir an sonra sağ kefe
//! değişir: arada terazi eğilir, sonra yine dengeye gelir (eşitliğin
//! korunumu gözle görülür). Geçersizse terazi sarsılır, kırmızı uyarı çıkar ve
//! oyuncu 1 sn bekler.

use crate::algebra::{next_equation, Difficulty, Equation, Op, Side};
use crate::input::TouchEvent;
use crate::render::{op_buttons, reset_button, Buttons};
use crate::scale_physics::{target_angle, Beam};
use crate::sound::{praise, Cue, Sfx};

pub const COUNTDOWN: f32 = 3.0;
pub const LOCK: f32 = 1.0;
pub const OVER_LOCK: f32 = 1.5;
pub const POINTS: u32 = 100;
/// Bir hamlenin canlandırma süresi ve sağ kefenin değiştiği an.
pub const OP_TIME: f32 = 0.5;
pub const OP_HALF: f32 = 0.22;
/// Kristal patlaması süresi; sonra yeni denklem.
pub const SOLVED_TIME: f32 = 1.3;

pub const P_COLORS: [(u32, u32); 2] = [(0x0077FF, 0x60A5FA), (0xFF5722, 0xFFB74D)];
pub const P_NAMES: [&str; 2] = ["1. OYUNCU", "2. OYUNCU"];

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum State {
    Menu,
    Countdown { t: f32 },
    Balancing,
    MatchOver { t: f32 },
}

/// Oyuncunun kendi evresi (yalnız `Balancing` sırasında anlamlı).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Phase {
    Balancing,
    SolvedEffect { t: f32 },
}

/// Süren hamle: önce sol kefe `to.left` olur, `OP_HALF`'ta sağ kefe de.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Anim {
    pub op: Op,
    pub from: Equation,
    pub to: Equation,
    pub t: f32,
}

impl Anim {
    /// O an kefelerde görünen: (sol, sağ).
    pub fn shown(&self) -> (Side, Side) {
        (self.to.left, if self.t < OP_HALF { self.from.right } else { self.to.right })
    }
}

#[derive(Clone, Debug)]
pub struct Player {
    pub eq_no: usize,
    /// Denklemin başlangıç hâli ve şu anki hâli.
    pub start: Equation,
    pub eq: Equation,
    /// Bu denklemde yapılan geçerli hamle sayısı.
    pub steps: u32,
    pub score: u32,
    pub solved: u32,
    pub wrong: u32,
    pub streak: u32,
    pub best_streak: u32,
    /// En kısa yoldan çözülen denklem sayısı.
    pub perfect: u32,
    /// Geçersiz hamle cezası (sn).
    pub lock: f32,
    pub phase: Phase,
    pub anim: Option<Anim>,
    /// Canlandırma sürerken basılan bir sonraki düğme.
    pub queued: Option<Op>,
    pub beam: Beam,
    /// Son basılan düğme (panel sırası) ve parlama süresi.
    pub pressed: Option<(usize, f32)>,
    /// Ekrandaki ileti: (ana satır, alt satır, renk, kalan sn).
    pub msg: Option<(String, String, u32, f32)>,
    /// Uçan puan yazıları: (yazı, geçen sn).
    pub popups: Vec<(String, f32)>,
    /// Geçersiz hamleler: "2x + 3 = 11 iken ÷2".
    pub mistakes: Vec<String>,
}

impl Player {
    fn new(eq: Equation) -> Self {
        Self {
            eq_no: 0,
            start: eq,
            eq,
            steps: 0,
            score: 0,
            solved: 0,
            wrong: 0,
            streak: 0,
            best_streak: 0,
            perfect: 0,
            lock: 0.0,
            phase: Phase::Balancing,
            anim: None,
            queued: None,
            beam: Beam::default(),
            pressed: None,
            msg: None,
            popups: Vec::new(),
            mistakes: Vec::new(),
        }
    }

    /// Kefelerde o an görünen (canlandırma dahil).
    pub fn shown(&self) -> (Side, Side) {
        match &self.anim {
            Some(a) => a.shown(),
            None => (self.eq.left, self.eq.right),
        }
    }

    pub fn busy(&self) -> bool {
        self.anim.is_some() || matches!(self.phase, Phase::SolvedEffect { .. })
    }
}

pub struct Game {
    pub state: State,
    pub difficulty: Difficulty,
    /// Maç süresi (90 ya da 120 sn).
    pub duration: u32,
    pub remaining: f32,
    /// Ortak denklem sırası.
    pub equations: Vec<Equation>,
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
        let e = Equation::new(Side::new(2, 3), Side::new(0, 11));
        Self {
            state: State::Menu,
            difficulty: Difficulty::Kolay,
            duration: 90,
            remaining: 90.0,
            equations: vec![e],
            players: [Player::new(e), Player::new(e)],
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

    /// `x`'in gerçek değeri (terazinin eğimi için; ekranda gösterilmez).
    pub fn x_value(&self, p: usize) -> i32 {
        self.players[p].start.solution().unwrap_or(1)
    }

    fn equation(&mut self, i: usize) -> Equation {
        while self.equations.len() <= i {
            let e = next_equation(self.difficulty, self.equations.last(), &mut self.rng);
            self.equations.push(e);
        }
        self.equations[i]
    }

    /// Oyuncuya `i`. denklemi verir.
    pub fn set_equation(&mut self, p: usize, i: usize) {
        let e = self.equation(i);
        let pl = &mut self.players[p];
        pl.eq_no = i;
        pl.start = e;
        pl.eq = e;
        pl.steps = 0;
        pl.anim = None;
        pl.queued = None;
        pl.phase = Phase::Balancing;
    }

    // ───────────────────────── geçişler ─────────────────────────

    pub fn start_match(&mut self, d: Difficulty) {
        self.difficulty = d;
        self.equations.clear();
        let e = self.equation(0);
        self.players = [Player::new(e), Player::new(e)];
        self.remaining = self.duration as f32;
        self.menu_armed = 0.0;
        self.go_flash = 0.0;
        self.last_tick = -1;
        self.state = State::Countdown { t: 0.0 };
        self.sfx(Sfx::Beep);
        self.say("Üç");
    }

    pub fn go_menu(&mut self) {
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
            pl.lock = 0.0;
            pl.queued = None;
        }
        self.state = State::MatchOver { t: 0.0 };
        self.sfx(Sfx::Gong);
        self.say("Süre bitti!");
    }

    /// En çok denklem çözen kazanır (berabere ise `None`).
    pub fn winner(&self) -> Option<usize> {
        match self.players[0].solved.cmp(&self.players[1].solved) {
            std::cmp::Ordering::Greater => Some(0),
            std::cmp::Ordering::Less => Some(1),
            std::cmp::Ordering::Equal => None,
        }
    }

    /// Süre sonu öğüdü: (söz, iyi mi). Kaybeden "daha hızlı", geçersiz
    /// hamle yapan "daha dikkatli" olmalıdır.
    pub fn end_message(&self, p: usize) -> (&'static str, bool) {
        let pl = &self.players[p];
        if pl.solved + pl.wrong == 0 && pl.steps == 0 {
            return ("Hiç hamle yapmadın!", false);
        }
        let lost = self.winner().is_some_and(|w| w != p);
        match (lost, pl.wrong > 0) {
            (false, false) => ("Hiç geçersiz hamle yok!", true),
            (false, true) => ("Daha dikkatli olmalısın!", false),
            (true, false) => ("Hiç hata yok, daha hızlı olmalısın!", false),
            (true, true) => ("Daha hızlı ve daha dikkatli olmalısın!", false),
        }
    }

    // ───────────────────────── hamle ─────────────────────────

    fn can_act(&self, p: usize) -> bool {
        self.state == State::Balancing && self.players[p].lock <= 0.0
    }

    /// İşlem düğmesine basıldı.
    pub fn press(&mut self, p: usize, op: Op) {
        if !self.can_act(p) {
            return;
        }
        if let Some(i) = Op::PANEL.iter().position(|o| *o == op) {
            self.players[p].pressed = Some((i, 0.25));
        }
        let pl = &mut self.players[p];
        if matches!(pl.phase, Phase::SolvedEffect { .. }) {
            return;
        }
        if pl.anim.is_some() {
            pl.queued = Some(op);
            return;
        }
        self.apply(p, op);
    }

    fn apply(&mut self, p: usize, op: Op) {
        let pl = &mut self.players[p];
        match pl.eq.apply(op) {
            Ok(to) => {
                pl.anim = Some(Anim { op, from: pl.eq, to, t: 0.0 });
                pl.eq = to;
                pl.steps += 1;
                pl.msg = None;
                self.sfx(Sfx::Clink);
            }
            Err(why) => {
                pl.wrong += 1;
                pl.streak = 0;
                pl.lock = LOCK;
                pl.queued = None;
                pl.beam.kick();
                pl.mistakes.push(format!("{} iken {}", pl.eq, op.label()));
                pl.msg = Some((format!("Geçersiz hamle: {}", why.reason()), pl.eq.hint(), 0xFF5252, LOCK + 0.8));
                self.sfx(Sfx::Wrong);
                self.say("Geçersiz hamle!");
            }
        }
    }

    /// Denklemi başlangıç hâline döndürür (ceza yok).
    pub fn reset(&mut self, p: usize) {
        if !self.can_act(p) || self.players[p].busy() {
            return;
        }
        let pl = &mut self.players[p];
        if pl.eq == pl.start {
            return;
        }
        pl.anim = Some(Anim { op: Op::Add(0), from: pl.eq, to: pl.start, t: 0.0 });
        pl.eq = pl.start;
        pl.steps = 0;
        pl.msg = None;
        self.sfx(Sfx::Tap);
    }

    fn solved(&mut self, p: usize) {
        let pl = &mut self.players[p];
        let x = pl.eq.right.c;
        let best = pl.start.min_steps().unwrap_or(pl.steps);
        pl.solved += 1;
        pl.score += POINTS;
        pl.streak += 1;
        pl.best_streak = pl.best_streak.max(pl.streak);
        pl.phase = Phase::SolvedEffect { t: 0.0 };
        pl.popups.push((format!("+{POINTS}"), 0.0));
        let sub = if pl.steps <= best {
            pl.perfect += 1;
            format!("{} adımda, en kısa yoldan!", pl.steps)
        } else {
            format!("{} adımda çözdün (en kısası {best} adım)", pl.steps)
        };
        let (_, shown) = praise(self.praise_n);
        pl.msg = Some((format!("{shown}  x = {x}"), sub, 0x7CFF6B, SOLVED_TIME + 0.3));
        self.sfx(Sfx::Crystal);
        if self.praise_n % 2 == 0 {
            self.say(praise(self.praise_n).0);
        }
        self.praise_n += 1;
    }

    // ───────────────────────── dokunma ─────────────────────────

    pub fn touch(&mut self, ev: TouchEvent) {
        let b = Buttons::get();
        let TouchEvent::Down { player, pos, .. } = ev else { return };
        match self.state {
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
            State::Countdown { .. } | State::Balancing => {
                if b.menu.contains(pos) {
                    if self.menu_armed > 0.0 {
                        self.go_menu();
                    } else {
                        self.menu_armed = 2.5;
                        self.sfx(Sfx::Tap);
                    }
                    return;
                }
                for (i, r) in op_buttons(player).iter().enumerate() {
                    if r.contains(pos) {
                        self.press(player, Op::PANEL[i]);
                        return;
                    }
                }
                if reset_button(player).contains(pos) {
                    self.reset(player);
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
        let active = self.state == State::Balancing;
        for p in 0..2 {
            let xv = self.x_value(p);
            let pl = &mut self.players[p];
            pl.lock = (pl.lock - dt).max(0.0);
            if let Some((_, t)) = &mut pl.pressed {
                *t -= dt;
                if *t <= 0.0 {
                    pl.pressed = None;
                }
            }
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
            let (l, r) = pl.shown();
            pl.beam.step(target_angle(l.weight(xv), r.weight(xv)), dt);
            let mut finished = false;
            if let Some(a) = &mut pl.anim {
                a.t += dt;
                finished = a.t >= OP_TIME;
            }
            if finished {
                pl.anim = None;
                if pl.eq.solved() {
                    if active {
                        self.solved(p);
                    }
                } else if let Some(op) = self.players[p].queued.take() {
                    if active {
                        self.apply(p, op);
                    }
                }
            }
            if let Phase::SolvedEffect { t } = self.players[p].phase {
                let nt = t + dt;
                if nt >= SOLVED_TIME {
                    let next = self.players[p].eq_no + 1;
                    self.set_equation(p, next);
                } else {
                    self.players[p].phase = Phase::SolvedEffect { t: nt };
                }
            }
        }
        match self.state {
            State::Menu => {}
            State::Countdown { t } => {
                let nt = t + dt;
                if nt >= COUNTDOWN {
                    self.state = State::Balancing;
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
            State::Balancing => {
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

    fn eq(a: i32, b: i32, c: i32, d: i32) -> Equation {
        Equation::new(Side::new(a, b), Side::new(c, d))
    }

    fn run(g: &mut Game, secs: f32) {
        let mut t = 0.0;
        while t < secs {
            g.update(0.05);
            t += 0.05;
        }
    }

    fn started(d: Difficulty) -> Game {
        let mut g = Game::new(3);
        g.start_match(d);
        run(&mut g, COUNTDOWN + 0.1);
        assert_eq!(g.state, State::Balancing);
        g
    }

    fn give(g: &mut Game, p: usize, e: Equation) {
        let i = g.players[p].eq_no;
        g.equations[i] = e;
        g.set_equation(p, i);
    }

    #[test]
    fn durum_makinesi() {
        let mut g = Game::new(1);
        assert_eq!(g.state, State::Menu);
        g.start_match(Difficulty::Orta);
        assert!(matches!(g.state, State::Countdown { .. }));
        run(&mut g, COUNTDOWN + 0.1);
        assert_eq!(g.state, State::Balancing);
        run(&mut g, 91.0);
        assert!(matches!(g.state, State::MatchOver { .. }));
        g.go_menu();
        assert_eq!(g.state, State::Menu);
    }

    #[test]
    fn iki_adimda_cozum_puan_ve_yeni_denklem() {
        let mut g = started(Difficulty::Orta);
        give(&mut g, 0, eq(2, 3, 0, 11));
        g.press(0, Op::Sub(3));
        assert_eq!(g.players[0].eq, eq(2, 0, 0, 8));
        run(&mut g, OP_TIME + 0.05);
        g.press(0, Op::Div(2));
        run(&mut g, OP_TIME + 0.05);
        let pl = &g.players[0];
        assert_eq!(pl.solved, 1);
        assert_eq!(pl.score, POINTS);
        assert_eq!(pl.perfect, 1);
        assert!(matches!(pl.phase, Phase::SolvedEffect { .. }));
        assert!(pl.msg.as_ref().unwrap().0.contains("x = 4"));
        run(&mut g, SOLVED_TIME);
        let pl = &g.players[0];
        assert_eq!(pl.eq_no, 1);
        assert_eq!(pl.phase, Phase::Balancing);
        assert_eq!(pl.eq, g.equations[1]);
        // 2. oyuncu etkilenmedi
        assert_eq!(g.players[1].eq_no, 0);
        assert_eq!(g.players[1].score, 0);
    }

    #[test]
    fn gecersiz_hamle_kilitler_ve_sarsar() {
        let mut g = started(Difficulty::Orta);
        give(&mut g, 1, eq(2, 3, 0, 11));
        g.press(1, Op::Div(2));
        let pl = &g.players[1];
        assert_eq!(pl.wrong, 1);
        assert!(pl.lock > 0.0 && pl.beam.shake > 0.0);
        assert_eq!(pl.eq, eq(2, 3, 0, 11));
        assert!(pl.msg.as_ref().unwrap().0.contains("2'ye eşit bölünmez"));
        assert!(g.cues.contains(&Cue::Say("Geçersiz hamle!")));
        // kilitliyken hamle yok sayılır
        g.press(1, Op::Sub(3));
        assert_eq!(g.players[1].eq, eq(2, 3, 0, 11));
        run(&mut g, LOCK + 0.05);
        g.press(1, Op::Sub(3));
        assert_eq!(g.players[1].eq, eq(2, 0, 0, 8));
        assert_eq!(g.players[1].mistakes, vec!["2x + 3 = 11 iken ÷2".to_string()]);
    }

    #[test]
    fn terazi_hamlede_egilir_sonra_dengeye_gelir() {
        let mut g = started(Difficulty::Orta);
        give(&mut g, 0, eq(2, 3, 0, 11));
        run(&mut g, 1.0);
        assert!(g.players[0].beam.level());
        g.press(0, Op::Sub(3));
        run(&mut g, 0.15);
        // sol kefe hafifledi: sağ kefe aşağı
        assert!(g.players[0].beam.angle > 0.03, "{}", g.players[0].beam.angle);
        run(&mut g, 1.6);
        assert!(g.players[0].beam.level(), "{:?}", g.players[0].beam);
    }

    #[test]
    fn canlandirmada_basilan_siraya_girer() {
        let mut g = started(Difficulty::Usta);
        give(&mut g, 0, eq(3, 2, 1, 10));
        g.press(0, Op::SubX);
        g.press(0, Op::Sub(2));
        assert_eq!(g.players[0].eq, eq(2, 2, 0, 10));
        run(&mut g, OP_TIME + 0.05);
        assert_eq!(g.players[0].eq, eq(2, 0, 0, 8));
        run(&mut g, OP_TIME + 0.05);
        g.press(0, Op::Div(2));
        run(&mut g, OP_TIME + 0.05);
        assert_eq!(g.players[0].solved, 1);
    }

    #[test]
    fn basa_donus() {
        let mut g = started(Difficulty::Orta);
        give(&mut g, 0, eq(2, 3, 0, 11));
        g.press(0, Op::Sub(1));
        run(&mut g, OP_TIME + 0.05);
        g.reset(0);
        assert_eq!(g.players[0].eq, eq(2, 3, 0, 11));
        assert_eq!(g.players[0].steps, 0);
        assert_eq!(g.players[0].wrong, 0);
    }

    #[test]
    fn iki_oyuncu_dokunarak_ayni_anda() {
        let mut g = started(Difficulty::Kolay);
        give(&mut g, 0, eq(1, 4, 0, 9));
        give(&mut g, 1, eq(1, 4, 0, 9));
        let b0 = op_buttons(0)[2]; // −3
        let b1 = op_buttons(1)[0]; // −1
        g.touch(TouchEvent::Down { id: 1, player: 0, pos: crate::canvas::v2(b0.cx(), b0.cy()) });
        g.touch(TouchEvent::Down { id: 2, player: 1, pos: crate::canvas::v2(b1.cx(), b1.cy()) });
        assert_eq!(g.players[0].eq, eq(1, 1, 0, 6));
        assert_eq!(g.players[1].eq, eq(1, 3, 0, 8));
    }

    #[test]
    fn sonuc_ogutleri() {
        let mut g = started(Difficulty::Kolay);
        g.players[0].solved = 4;
        g.players[1].solved = 2;
        assert_eq!(g.end_message(0), ("Hiç geçersiz hamle yok!", true));
        assert_eq!(g.end_message(1).0, "Hiç hata yok, daha hızlı olmalısın!");
        g.players[1].wrong = 2;
        assert_eq!(g.end_message(1).0, "Daha hızlı ve daha dikkatli olmalısın!");
        g.players[0].wrong = 1;
        assert_eq!(g.end_message(0).0, "Daha dikkatli olmalısın!");
    }
}
