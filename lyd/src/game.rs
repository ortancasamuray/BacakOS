//! Oyun durumu ve kuralları.
//!
//! ```text
//!  Menu ──mod seç──► LevelSetup ──1,6 sn──► Playing ──ışın hedefte 0,5 sn──► TargetHit
//!   ▲                    ▲                     │                               │
//!   │                    └──────── 3 sn, kimse 5 puana ulaşmadıysa ◄───────────┘
//!   └── ANA MENÜ ◄── MatchOver ◄── 5 puan ya da 2 dakika doldu ◄───────────────┘
//! ```
//!
//! Lazerler her karede baştan izlenir (iki ışın, en çok 6 yansıma). Işın rakip
//! kristale değdiği sürece o oyuncunun "kilit" süresi dolar; 0,5 sn kesintisiz
//! tutan turu alır. Süre yalnız `Playing` durumunda akar.

use crate::input::{Grabs, TouchEvent};
use crate::level::{Difficulty, Level};
use crate::optics::{Trace, V2};
use crate::sound::{praise, Cue, Sfx};
use crate::ui::Buttons;

pub const MATCH_TIME: f32 = 120.0;
pub const WIN_SCORE: u32 = 5;
pub const HOLD_TIME: f32 = 0.5;
pub const SETUP_TIME: f32 = 1.6;
pub const HIT_TIME: f32 = 3.2;
pub const OVER_LOCK: f32 = 1.5;

/// (hâle, çekirdek) renkleri
pub const P_COLORS: [(u32, u32); 2] = [(0x0077FF, 0x38BDF8), (0xFF5722, 0xFFB74D)];
pub const P_NAMES: [&str; 2] = ["1. OYUNCU", "2. OYUNCU"];

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum State {
    Menu,
    LevelSetup { t: f32 },
    Playing,
    TargetHit { scorer: usize, t: f32 },
    MatchOver { winner: Option<usize>, t: f32 },
}

/// İsabet özeti (kutlama ekranında gösterilir).
#[derive(Clone, Debug)]
pub struct HitInfo {
    pub scorer: usize,
    /// Her yansımadaki gelme açısı (= yansıma açısı), derece.
    pub angles: Vec<f32>,
    pub secs: f32,
    pub praise: &'static str,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct PStats {
    pub hits: u32,
    pub bounces: u32,
    pub fastest: Option<f32>,
}

pub struct Spark {
    pub pos: V2,
    pub vel: V2,
    pub life: f32,
    pub color: u32,
}

pub struct Game {
    pub state: State,
    pub difficulty: Difficulty,
    pub level: Level,
    pub traces: [Trace; 2],
    /// Menünün arkasındaki çözülmüş süs bölümü (önbelleğe çizilir, değişmez).
    pub menu_level: Level,
    pub menu_traces: [Trace; 2],
    pub scores: [u32; 2],
    pub round: u32,
    pub time_left: f32,
    /// Canlandırmalar için genel saat.
    pub time: f32,
    /// Bölüm saati (hareketli engeller); yalnız oyunda akar.
    pub clock: f32,
    pub level_secs: f32,
    pub hold: [f32; 2],
    /// Açı yardımcısı (normal ve açılar).
    pub helper: bool,
    pub grabs: Grabs,
    pub hit: Option<HitInfo>,
    pub stats: [PStats; 2],
    pub sparks: Vec<Spark>,
    pub menu_armed: f32,
    pub quit: bool,
    pub cues: Vec<Cue>,
    pub sound_on: bool,
    /// Klavyeyle döndürmede seçili ayna (oyuncu başına sıra).
    pub key_sel: [usize; 2],
    rng: fastrand::Rng,
    last_tick: f32,
    praise_n: u32,
}

impl Game {
    pub fn new(seed: u64) -> Self {
        let mut rng = fastrand::Rng::with_seed(seed);
        // Menünün arkasında çözülmüş, ışınları sekerek giden bir bölüm durur.
        let mut level = Level::generate(Difficulty::Orta, &mut rng);
        for m in &mut level.mirrors {
            m.angle = m.solution;
        }
        let traces = level.trace_both(0.0);
        Self {
            state: State::Menu,
            difficulty: Difficulty::Kolay,
            menu_level: level.clone(),
            menu_traces: traces.clone(),
            level,
            traces,
            scores: [0; 2],
            round: 0,
            time_left: MATCH_TIME,
            time: 0.0,
            clock: 0.0,
            level_secs: 0.0,
            hold: [0.0; 2],
            helper: false,
            grabs: Grabs::default(),
            hit: None,
            stats: [PStats::default(); 2],
            sparks: Vec::new(),
            menu_armed: 0.0,
            quit: false,
            cues: Vec::new(),
            sound_on: true,
            key_sel: [0; 2],
            rng,
            last_tick: 0.0,
            praise_n: 0,
        }
    }

    fn sfx(&mut self, s: Sfx) {
        self.cues.push(Cue::Sfx(s));
    }

    fn say(&mut self, text: &'static str) {
        self.cues.push(Cue::Say(text));
    }

    pub fn show_normals(&self) -> bool {
        self.helper || (self.difficulty.normals_always() && self.state != State::Menu)
    }

    pub fn lasers_on(&self) -> bool {
        matches!(self.state, State::Playing | State::TargetHit { .. } | State::Menu)
    }

    // ───────────────────────── geçişler ─────────────────────────

    pub fn start_match(&mut self, d: Difficulty) {
        self.difficulty = d;
        self.scores = [0; 2];
        self.stats = [PStats::default(); 2];
        self.round = 0;
        self.time_left = MATCH_TIME;
        self.helper = false;
        self.next_level();
        self.say("Hazır!");
    }

    fn next_level(&mut self) {
        self.round += 1;
        self.level = Level::generate(self.difficulty, &mut self.rng);
        self.grabs.clear();
        self.hold = [0.0; 2];
        self.clock = 0.0;
        self.level_secs = 0.0;
        self.hit = None;
        self.key_sel = [0; 2];
        self.traces = self.level.trace_both(0.0);
        self.state = State::LevelSetup { t: 0.0 };
    }

    pub fn go_menu(&mut self) {
        self.grabs.clear();
        self.sparks.clear();
        self.menu_armed = 0.0;
        self.hit = None;
        self.state = State::Menu;
    }

    fn score(&mut self, p: usize) {
        self.scores[p] += 1;
        let tr = &self.traces[p];
        let angles: Vec<f32> = tr.bounces.iter().map(|b| b.incidence).collect();
        let point = self.level.crystals[1 - p];
        let st = &mut self.stats[p];
        st.hits += 1;
        st.bounces += angles.len() as u32;
        st.fastest = Some(st.fastest.map_or(self.level_secs, |f| f.min(self.level_secs)));
        let (say, shown) = praise(angles.len(), self.praise_n);
        self.praise_n = self.praise_n.wrapping_add(1);
        self.hit = Some(HitInfo { scorer: p, angles, secs: self.level_secs, praise: shown });
        for i in 0..48 {
            let a = i as f32 * 7.5 + self.rng.f32() * 6.0;
            let sp = 180.0 + self.rng.f32() * 420.0;
            let color = if i % 3 == 0 { 0xFFFFFF } else { P_COLORS[p].1 };
            self.sparks.push(Spark { pos: point, vel: V2::from_deg(a) * sp, life: 0.6 + self.rng.f32() * 0.6, color });
        }
        self.grabs.clear();
        self.sfx(Sfx::Score);
        self.say(if p == 0 { "Birinci oyuncu vurdu!" } else { "İkinci oyuncu vurdu!" });
        if self.stats[0].hits + self.stats[1].hits == 1 {
            self.say("Gelme açısı, yansıma açısına eşit!");
        } else if self.scores[p] == WIN_SCORE - 1 {
            self.say("Maç sayısı!");
        } else {
            self.say(say);
        }
        self.state = State::TargetHit { scorer: p, t: 0.0 };
    }

    fn finish(&mut self, winner: Option<usize>) {
        self.grabs.clear();
        self.sfx(Sfx::Fanfare);
        self.say(match winner {
            Some(0) => "Birinci oyuncu kazandı!",
            Some(_) => "İkinci oyuncu kazandı!",
            None => "Berabere!",
        });
        self.state = State::MatchOver { winner, t: 0.0 };
    }

    /// Maç sonunda oyuncuya yazılacak söz.
    pub fn end_message(&self, p: usize, winner: Option<usize>) -> &'static str {
        match winner {
            None => "BERABERE!",
            Some(w) if w == p => "TEBRİKLER!",
            Some(_) => "Çok çalışmalısın!",
        }
    }

    // ───────────────────────── girdi ─────────────────────────

    pub fn touch(&mut self, ev: TouchEvent) {
        match ev {
            TouchEvent::Down { id, player, pos } => self.touch_down(id, player, pos),
            TouchEvent::Move { id, pos } => {
                if matches!(self.state, State::Playing | State::LevelSetup { .. }) {
                    if self.grabs.drag(id, pos, &mut self.level.mirrors, self.difficulty.step()).is_some() {
                        self.tick();
                    }
                }
            }
            TouchEvent::Up { id } => {
                self.grabs.release(id);
            }
        }
    }

    fn tick(&mut self) {
        // Usta'da 1°'lik adımlar çok sık tıklamasın.
        if self.time - self.last_tick > 0.045 {
            self.last_tick = self.time;
            self.sfx(Sfx::Tick);
        }
    }

    fn touch_down(&mut self, id: u64, player: usize, pos: V2) {
        let b = Buttons::get();
        match self.state {
            State::Menu => {
                if b.quit.contains(pos) {
                    self.quit = true;
                } else if b.mute.contains(pos) {
                    self.sound_on = !self.sound_on;
                    self.sfx(Sfx::Tap);
                } else if let Some(i) = b.modes.iter().position(|r| r.contains(pos)) {
                    self.sfx(Sfx::Tap);
                    self.start_match(Difficulty::ALL[i]);
                }
            }
            State::MatchOver { t, .. } => {
                if t < OVER_LOCK {
                    return;
                }
                if b.again.contains(pos) {
                    self.sfx(Sfx::Tap);
                    self.start_match(self.difficulty);
                } else if b.to_menu.contains(pos) {
                    self.go_menu();
                }
            }
            _ => {
                if b.helper.contains(pos) {
                    self.helper = !self.helper;
                    self.sfx(Sfx::Tap);
                    return;
                }
                if b.menu.contains(pos) {
                    if self.menu_armed > 0.0 {
                        self.go_menu();
                    } else {
                        self.menu_armed = 2.5;
                    }
                    return;
                }
                if matches!(self.state, State::Playing | State::LevelSetup { .. })
                    && self.grabs.try_grab(id, player, pos, &self.level.mirrors).is_some()
                {
                    self.sfx(Sfx::Tap);
                }
            }
        }
    }

    /// Esc: menüde çıkış, oyunda menüye dönüş. Çıkılacaksa `true`.
    pub fn escape(&mut self) -> bool {
        if self.state == State::Menu {
            self.quit = true;
            true
        } else {
            self.go_menu();
            false
        }
    }

    /// Klavyeyle deneme: oyuncunun seçili aynasını bir adım döndürür.
    pub fn key_rotate(&mut self, p: usize, dir: f32) {
        if !matches!(self.state, State::Playing | State::LevelSetup { .. }) {
            return;
        }
        let step = self.difficulty.step();
        let own: Vec<usize> = (0..self.level.mirrors.len()).filter(|&i| self.level.mirrors[i].owner == p).collect();
        if let Some(&i) = own.get(self.key_sel[p] % own.len().max(1)) {
            let m = &mut self.level.mirrors[i];
            m.angle = crate::level::snap(m.angle + dir * step, step);
            self.tick();
        }
    }

    pub fn key_select(&mut self, p: usize) {
        self.key_sel[p] = self.key_sel[p].wrapping_add(1);
    }

    // ───────────────────────── güncelleme ─────────────────────────

    pub fn update(&mut self, dt: f32) {
        let dt = dt.min(0.1);
        self.time += dt;
        self.menu_armed = (self.menu_armed - dt).max(0.0);
        for s in &mut self.sparks {
            s.pos = s.pos + s.vel * dt;
            s.vel = s.vel * (1.0 - 2.2 * dt);
            s.life -= dt;
        }
        self.sparks.retain(|s| s.life > 0.0);

        match self.state {
            State::Menu => {}
            State::LevelSetup { t } => {
                let t = t + dt;
                if t >= SETUP_TIME {
                    self.state = State::Playing;
                    self.sfx(Sfx::Gong);
                    if self.round == 1 {
                        self.say("Başla!");
                    }
                } else {
                    self.state = State::LevelSetup { t };
                }
            }
            State::Playing => self.update_playing(dt),
            State::TargetHit { scorer, t } => {
                let t = t + dt;
                if t < HIT_TIME {
                    self.state = State::TargetHit { scorer, t };
                } else if self.scores[scorer] >= WIN_SCORE {
                    self.finish(Some(scorer));
                } else {
                    self.next_level();
                }
            }
            State::MatchOver { winner, t } => self.state = State::MatchOver { winner, t: t + dt },
        }
    }

    fn update_playing(&mut self, dt: f32) {
        self.clock += dt;
        self.level_secs += dt;
        let before = self.time_left;
        self.time_left -= dt;
        if before > 10.0 && self.time_left <= 10.0 {
            self.say("Son on saniye!");
        }
        if before <= 5.0 && before.ceil() != self.time_left.ceil() && self.time_left > 0.0 {
            self.sfx(Sfx::Beep);
        }
        self.traces = self.level.trace_both(self.clock);
        for p in 0..2 {
            if Level::on_target(&self.traces[p], p) {
                if self.hold[p] == 0.0 {
                    self.sfx(Sfx::Lock);
                }
                self.hold[p] += dt;
            } else {
                self.hold[p] = 0.0;
            }
        }
        // İkisi aynı karede dolarsa daha uzun tutan alır.
        let ready: Vec<usize> = (0..2).filter(|&p| self.hold[p] >= HOLD_TIME).collect();
        if let Some(&p) = ready.iter().max_by(|&&a, &&b| self.hold[a].total_cmp(&self.hold[b])) {
            self.score(p);
            return;
        }
        if self.time_left <= 0.0 {
            self.time_left = 0.0;
            self.say("Süre bitti!");
            let w = match self.scores[0].cmp(&self.scores[1]) {
                std::cmp::Ordering::Greater => Some(0),
                std::cmp::Ordering::Less => Some(1),
                std::cmp::Ordering::Equal => None,
            };
            self.finish(w);
        }
    }

    /// Önizleme/test: p. oyuncunun aynalarını çözüm açısına çevirir.
    pub fn debug_solve(&mut self, p: usize) {
        for m in &mut self.level.mirrors {
            if m.owner == p {
                m.angle = m.solution;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::optics::v2;

    fn run(g: &mut Game, secs: f32) {
        let mut t = 0.0;
        while t < secs {
            g.update(1.0 / 60.0);
            t += 1.0 / 60.0;
        }
    }

    #[test]
    fn isin_yarim_saniye_tutulunca_puan() {
        let mut g = Game::new(9);
        g.start_match(Difficulty::Kolay);
        run(&mut g, SETUP_TIME + 0.05);
        assert_eq!(g.state, State::Playing);
        g.debug_solve(0);
        run(&mut g, 0.3);
        assert_eq!(g.state, State::Playing);
        assert!(g.hold[0] > 0.2);
        run(&mut g, 0.3);
        assert!(matches!(g.state, State::TargetHit { scorer: 0, .. }));
        assert_eq!(g.scores, [1, 0]);
        let h = g.hit.as_ref().unwrap();
        assert_eq!(h.angles.len(), 1);
        assert!(g.cues.contains(&Cue::Say("Birinci oyuncu vurdu!")));
        run(&mut g, HIT_TIME + 0.05);
        assert!(matches!(g.state, State::LevelSetup { .. }));
        assert_eq!(g.round, 2);
    }

    #[test]
    fn bes_puan_kazandirir() {
        let mut g = Game::new(4);
        g.start_match(Difficulty::Orta);
        for _ in 0..WIN_SCORE {
            run(&mut g, SETUP_TIME + 0.05);
            g.debug_solve(1);
            run(&mut g, HOLD_TIME + 0.1);
            assert!(matches!(g.state, State::TargetHit { scorer: 1, .. }), "{:?}", g.state);
            run(&mut g, HIT_TIME + 0.05);
        }
        assert!(matches!(g.state, State::MatchOver { winner: Some(1), .. }));
        assert_eq!(g.end_message(1, Some(1)), "TEBRİKLER!");
        assert_eq!(g.end_message(0, Some(1)), "Çok çalışmalısın!");
    }

    #[test]
    fn sure_bitince_berabere() {
        let mut g = Game::new(2);
        g.start_match(Difficulty::Kolay);
        run(&mut g, SETUP_TIME + 0.05);
        g.time_left = 0.5;
        run(&mut g, 0.6);
        assert!(matches!(g.state, State::MatchOver { winner: None, .. }));
        assert!(g.cues.contains(&Cue::Say("Süre bitti!")));
    }

    #[test]
    fn iki_oyuncu_ayni_anda_doker() {
        let mut g = Game::new(5);
        g.start_match(Difficulty::Kolay);
        run(&mut g, SETUP_TIME + 0.05);
        let m0 = g.level.mirrors.iter().position(|m| m.owner == 0).unwrap();
        let m1 = g.level.mirrors.iter().position(|m| m.owner == 1).unwrap();
        let (c0, c1) = (g.level.mirrors[m0].center, g.level.mirrors[m1].center);
        g.touch(TouchEvent::Down { id: 1, player: 0, pos: c0 + v2(80.0, 0.0) });
        g.touch(TouchEvent::Down { id: 2, player: 1, pos: c1 + v2(80.0, 0.0) });
        // rakibin aynasına dokunan parmak bir şey tutmaz
        g.touch(TouchEvent::Down { id: 3, player: 1, pos: c0 });
        assert!(g.grabs.is_held(m0) && g.grabs.is_held(m1));
        let (a0, a1) = (g.level.mirrors[m0].angle, g.level.mirrors[m1].angle);
        g.touch(TouchEvent::Move { id: 1, pos: c0 + V2::from_deg(45.0) * 80.0 });
        g.touch(TouchEvent::Move { id: 2, pos: c1 + V2::from_deg(-30.0) * 80.0 });
        assert_eq!(g.level.mirrors[m0].angle, crate::level::snap(a0 + 45.0, 15.0));
        assert_eq!(g.level.mirrors[m1].angle, crate::level::snap(a1 - 30.0, 15.0));
    }
}
