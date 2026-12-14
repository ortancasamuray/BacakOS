//! Oyun durumu ve kuralları.
//!
//! Genel akış:
//!
//! ```text
//!  Menu ──mod seç──► Countdown (3-2-1) ──► Racing ──biri bitişe ulaştı──► RaceFinished
//!   ▲                                                                       │
//!   └──────────────── ANA MENÜ ◄────────────────── TEKRAR OYNA ─► Countdown ┘
//! ```
//!
//! Yarışta her oyuncu **kendi** alt durumundadır (bölünmüş ekran, birbirini
//! beklemez):
//!
//! ```text
//!  Approach ──0,7 sn──► Choosing ──kiriş seçildi──► BridgeTesting
//!     ▲                    ▲                          │ doğru: kilitlenir, geçer (2,2 sn; turboda %40 kısa)
//!     │                    └── yanlış: 1,5 sn ceza ◄──┤ kısa: yetişmez, araç geri çekilir
//!     │                                               │ uzun: bükülür, kırılır
//!     └──────────── sonraki uçurum ◄──────────────────┘ (son uçurumdan sonra Done)
//! ```

use crate::input::{Drags, Release, TouchEvent};
use crate::physics::{outcome, Geom, Outcome, V2, APPROACH_TIME, CROSS_TIME, PENALTY_TIME, TURBO_FACTOR};
use crate::pythagoras::{course, Difficulty, Question};
use crate::render::Buttons;
use crate::sound::{praise, Cue, Sfx};

pub const COUNTDOWN: f32 = 3.0;
pub const OVER_LOCK: f32 = 1.5;
/// Turbo için üst üste hızlı ve hatasız geçilmesi gereken uçurum sayısı.
pub const TURBO_STREAK: u32 = 2;

pub const P_COLORS: [(u32, u32); 2] = [(0x0077FF, 0x60A5FA), (0xFF5722, 0xFFB74D)];
pub const P_NAMES: [&str; 2] = ["1. OYUNCU", "2. OYUNCU"];

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum State {
    Menu,
    Countdown { t: f32 },
    Racing,
    RaceFinished { winner: usize, t: f32 },
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Phase {
    Approach { t: f32 },
    Choosing,
    /// Köprü denemesi: geçiş ya da çökme canlandırması.
    BridgeTesting { card: usize, outcome: Outcome, t: f32, dur: f32 },
    Done,
}

#[derive(Clone, Debug)]
pub struct Racer {
    pub idx: usize,
    pub phase: Phase,
    /// Bu uçurumda geçen düşünme süresi.
    pub q_time: f32,
    pub q_wrong: bool,
    pub streak: u32,
    pub turbo: bool,
    pub correct: u32,
    pub wrong: u32,
    /// Bu uçurumda denenip düşen kartlar.
    pub disabled: [bool; 4],
    /// Yanlış yapılan uçurumlar (parkurdaki sıra).
    pub missed: Vec<usize>,
    pub finish: Option<f32>,
    /// Ekranda kısa süre görünen yazı: (metin, renk, kalan süre)
    pub banner: Option<(&'static str, u32, f32)>,
}

impl Racer {
    fn new() -> Self {
        Self {
            idx: 0,
            phase: Phase::Choosing,
            q_time: 0.0,
            q_wrong: false,
            streak: 0,
            turbo: false,
            correct: 0,
            wrong: 0,
            disabled: [false; 4],
            missed: Vec::new(),
            finish: None,
            banner: None,
        }
    }
}

pub struct Game {
    pub state: State,
    pub difficulty: Difficulty,
    pub course: Vec<Question>,
    pub geoms: Vec<Geom>,
    /// Parkurdaki uçurum sayısı (5 ya da 7).
    pub length: usize,
    pub racers: [Racer; 2],
    pub race_time: f32,
    /// Kare alanları ipucu.
    pub hint: bool,
    pub drags: Drags,
    pub time: f32,
    pub menu_armed: f32,
    pub quit: bool,
    pub cues: Vec<Cue>,
    pub sound_on: bool,
    rng: fastrand::Rng,
    praise_n: u32,
    said_last: bool,
}

impl Game {
    pub fn new(seed: u64) -> Self {
        let mut rng = fastrand::Rng::with_seed(seed);
        let course = course(Difficulty::Kolay, 5, &mut rng);
        let geoms = course.iter().map(Geom::new).collect();
        Self {
            state: State::Menu,
            difficulty: Difficulty::Kolay,
            course,
            geoms,
            length: 5,
            racers: [Racer::new(), Racer::new()],
            race_time: 0.0,
            hint: false,
            drags: Drags::default(),
            time: 0.0,
            menu_armed: 0.0,
            quit: false,
            cues: Vec::new(),
            sound_on: true,
            rng,
            praise_n: 0,
            said_last: false,
        }
    }

    fn sfx(&mut self, s: Sfx) {
        self.cues.push(Cue::Sfx(s));
    }

    fn say(&mut self, text: &'static str) {
        self.cues.push(Cue::Say(text));
    }

    /// Menünün yeniden çizilmesi gerekip gerekmediğini anlamak için.
    pub fn menu_signature(&self) -> (bool, usize) {
        (self.sound_on, self.length)
    }

    // ───────────────────────── geçişler ─────────────────────────

    pub fn start_race(&mut self, d: Difficulty) {
        self.difficulty = d;
        self.course = course(d, self.length, &mut self.rng);
        self.geoms = self.course.iter().map(Geom::new).collect();
        self.racers = [Racer::new(), Racer::new()];
        self.race_time = 0.0;
        self.drags.clear();
        self.said_last = false;
        self.state = State::Countdown { t: 0.0 };
        self.sfx(Sfx::Beep);
        self.say("Üç");
    }

    pub fn go_menu(&mut self) {
        self.drags.clear();
        self.menu_armed = 0.0;
        self.state = State::Menu;
    }

    /// p. oyuncu kartı seçti.
    pub fn choose(&mut self, p: usize, card: usize) {
        if self.state != State::Racing {
            return;
        }
        let r = &self.racers[p];
        if r.phase != Phase::Choosing || r.disabled[card] {
            return;
        }
        let q = &self.course[r.idx];
        let chosen = q.options[p][card];
        let out = outcome(chosen, q.answer());
        let fast = self.difficulty.fast_secs();
        let r = &mut self.racers[p];
        let mut cues = Vec::new();
        match out {
            Outcome::Fits => {
                r.correct += 1;
                if r.q_time <= fast && !r.q_wrong {
                    r.streak += 1;
                } else {
                    r.streak = 0;
                }
                let was = r.turbo;
                r.turbo = r.streak >= TURBO_STREAK;
                let dur = CROSS_TIME * if r.turbo { TURBO_FACTOR } else { 1.0 };
                r.phase = Phase::BridgeTesting { card, outcome: out, t: 0.0, dur };
                let (say, shown) = praise(self.praise_n);
                self.praise_n = self.praise_n.wrapping_add(1);
                r.banner = Some((shown, 0x7CFF6B, 1.4));
                cues.push(Cue::Sfx(Sfx::Block));
                cues.push(Cue::Sfx(Sfx::Correct));
                if r.turbo && !was {
                    r.banner = Some(("TURBO!", P_COLORS[p].1, 1.4));
                    cues.push(Cue::Sfx(Sfx::SpecialCharge));
                    cues.push(Cue::Say("Turbo!"));
                } else {
                    cues.push(Cue::Say(say));
                }
            }
            Outcome::Short | Outcome::Long => {
                r.wrong += 1;
                r.q_wrong = true;
                r.streak = 0;
                r.turbo = false;
                r.disabled[card] = true;
                if !r.missed.contains(&r.idx) {
                    r.missed.push(r.idx);
                }
                r.phase = Phase::BridgeTesting { card, outcome: out, t: 0.0, dur: PENALTY_TIME };
                if out == Outcome::Short {
                    r.banner = Some(("KİRİŞ KISA KALDI!", 0xFFD23F, 1.5));
                    cues.push(Cue::Sfx(Sfx::Wrong));
                    cues.push(Cue::Say("Kiriş kısa kaldı!"));
                } else {
                    r.banner = Some(("KİRİŞ ÇOK UZUN!", 0xFFD23F, 1.5));
                    cues.push(Cue::Sfx(Sfx::SpecialHit));
                    cues.push(Cue::Say("Kiriş çok uzun!"));
                }
            }
        }
        self.cues.extend(cues);
        self.drags.drop_player(p);
    }

    // ───────────────────────── girdi ─────────────────────────

    pub fn touch(&mut self, ev: TouchEvent) {
        match ev {
            TouchEvent::Down { id, player, pos } => self.touch_down(id, player, pos),
            TouchEvent::Move { id, pos } => self.drags.moved(id, pos),
            TouchEvent::Up { id } => {
                if let Some(Release::Choose { player, card }) = self.drags.release(id, Buttons::in_scene) {
                    self.choose(player, card);
                }
            }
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
                } else if b.length.contains(pos) {
                    self.length = if self.length == 5 { 7 } else { 5 };
                    self.sfx(Sfx::Tap);
                } else if let Some(i) = b.modes.iter().position(|r| r.contains(pos)) {
                    self.sfx(Sfx::Tap);
                    self.start_race(Difficulty::ALL[i]);
                }
            }
            State::RaceFinished { t, .. } => {
                if t < OVER_LOCK {
                    return;
                }
                if b.again.contains(pos) {
                    self.sfx(Sfx::Tap);
                    self.start_race(self.difficulty);
                } else if b.to_menu.contains(pos) {
                    self.go_menu();
                }
            }
            State::Countdown { .. } | State::Racing => {
                if b.hint.contains(pos) {
                    self.hint = !self.hint;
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
                if self.state == State::Racing && self.racers[player].phase == Phase::Choosing {
                    let cards = Buttons::cards(player);
                    if let Some(i) = cards.iter().position(|r| r.contains(pos)) {
                        if !self.racers[player].disabled[i] {
                            self.drags.grab(id, player, i, pos);
                        }
                    }
                }
            }
        }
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

    // ───────────────────────── güncelleme ─────────────────────────

    pub fn update(&mut self, dt: f32) {
        let dt = dt.min(0.1);
        self.time += dt;
        self.menu_armed = (self.menu_armed - dt).max(0.0);
        for r in &mut self.racers {
            if let Some(b) = &mut r.banner {
                b.2 -= dt;
                if b.2 <= 0.0 {
                    r.banner = None;
                }
            }
        }
        match self.state {
            State::Menu => {}
            State::Countdown { t: t0 } => {
                let t = t0 + dt;
                for (k, word) in [(1.0, "İki"), (2.0, "Bir")] {
                    if t0 < k && t >= k {
                        self.sfx(Sfx::Beep);
                        self.say(word);
                    }
                }
                if t >= COUNTDOWN {
                    self.state = State::Racing;
                    self.sfx(Sfx::Gong);
                    self.say("Başla!");
                } else {
                    self.state = State::Countdown { t };
                }
            }
            State::Racing => self.update_racing(dt),
            State::RaceFinished { winner, t } => self.state = State::RaceFinished { winner, t: t + dt },
        }
    }

    fn update_racing(&mut self, dt: f32) {
        self.race_time += dt;
        let n = self.course.len();
        let mut finished = None;
        let mut last_cliff = false;
        for p in 0..2 {
            let r = &mut self.racers[p];
            match r.phase {
                Phase::Approach { t } => {
                    let t = t + dt;
                    r.phase = if t >= APPROACH_TIME { Phase::Choosing } else { Phase::Approach { t } };
                }
                Phase::Choosing => r.q_time += dt,
                Phase::BridgeTesting { card, outcome, t, dur } => {
                    let t = t + dt;
                    if t < dur {
                        r.phase = Phase::BridgeTesting { card, outcome, t, dur };
                    } else if outcome == Outcome::Fits {
                        r.idx += 1;
                        r.q_time = 0.0;
                        r.q_wrong = false;
                        r.disabled = [false; 4];
                        if r.idx >= n {
                            r.phase = Phase::Done;
                            r.finish = Some(self.race_time);
                            finished.get_or_insert(p);
                        } else {
                            r.phase = Phase::Approach { t: 0.0 };
                            if r.idx == n - 1 {
                                last_cliff = true;
                            }
                        }
                    } else {
                        r.phase = Phase::Choosing;
                    }
                }
                Phase::Done => {}
            }
        }
        if last_cliff && !self.said_last {
            self.said_last = true;
            self.say("Son uçurum!");
        }
        if let Some(w) = finished {
            self.drags.clear();
            self.sfx(Sfx::Fanfare);
            self.say(if w == 0 { "Birinci oyuncu kazandı!" } else { "İkinci oyuncu kazandı!" });
            self.state = State::RaceFinished { winner: w, t: 0.0 };
        }
    }

    /// Yarış sonu sözü: (ana söz, ek satır).
    pub fn end_message(&self, p: usize, winner: usize) -> (&'static str, Option<&'static str>) {
        if p != winner {
            ("Çok çalışmalısın!", None)
        } else if self.racers[p].wrong == 0 {
            ("TEBRİKLER!", None)
        } else {
            ("TEBRİKLER!", Some("Daha çok çalışmalısın!"))
        }
    }

    /// Önizleme/test: p. oyuncu doğru kartı seçer.
    pub fn debug_correct(&mut self, p: usize) {
        let i = self.course[self.racers[p].idx.min(self.course.len() - 1)].correct_index(p);
        self.choose(p, i);
    }

    /// Önizleme/test: p. oyuncu yanlış (kısa ya da uzun) bir kart seçer.
    pub fn debug_wrong(&mut self, p: usize, want: Outcome) -> bool {
        let q = &self.course[self.racers[p].idx];
        let ans = q.answer();
        let pick = (0..4).find(|&i| !self.racers[p].disabled[i] && outcome(q.options[p][i], ans) == want);
        match pick {
            Some(i) => {
                self.choose(p, i);
                true
            }
            None => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::physics::v2;

    fn run(g: &mut Game, secs: f32) {
        let mut t = 0.0;
        while t < secs {
            g.update(1.0 / 60.0);
            t += 1.0 / 60.0;
        }
    }

    fn started(seed: u64) -> Game {
        let mut g = Game::new(seed);
        g.start_race(Difficulty::Kolay);
        run(&mut g, COUNTDOWN + 0.05);
        assert_eq!(g.state, State::Racing);
        g
    }

    #[test]
    fn dogru_kiris_sonraki_ucuruma_gecirir() {
        let mut g = started(1);
        g.debug_correct(0);
        assert!(matches!(g.racers[0].phase, Phase::BridgeTesting { outcome: Outcome::Fits, .. }));
        run(&mut g, CROSS_TIME + 0.05);
        assert_eq!(g.racers[0].idx, 1);
        assert_eq!(g.racers[1].idx, 0, "rakip beklemez, etkilenmez");
        run(&mut g, APPROACH_TIME + 0.05);
        assert_eq!(g.racers[0].phase, Phase::Choosing);
    }

    #[test]
    fn yanlis_kiris_ceza_ve_kart_kapanir() {
        let mut g = started(2);
        let ok = g.debug_wrong(1, Outcome::Short) || g.debug_wrong(1, Outcome::Long);
        assert!(ok);
        let Phase::BridgeTesting { card, .. } = g.racers[1].phase else { panic!() };
        assert!(g.racers[1].disabled[card]);
        g.choose(1, g.course[0].correct_index(1)); // ceza sürerken seçilemez
        assert!(matches!(g.racers[1].phase, Phase::BridgeTesting { outcome: Outcome::Short | Outcome::Long, .. }));
        run(&mut g, PENALTY_TIME + 0.05);
        assert_eq!(g.racers[1].phase, Phase::Choosing);
        assert_eq!(g.racers[1].wrong, 1);
        assert_eq!(g.racers[1].missed, vec![0]);
    }

    #[test]
    fn turbo_iki_hizli_dogrudan_sonra() {
        let mut g = started(3);
        g.debug_correct(0);
        assert!(!g.racers[0].turbo);
        run(&mut g, CROSS_TIME + APPROACH_TIME + 0.1);
        g.debug_correct(0);
        assert!(g.racers[0].turbo);
        let Phase::BridgeTesting { dur, .. } = g.racers[0].phase else { panic!() };
        assert!((dur - CROSS_TIME * TURBO_FACTOR).abs() < 1e-4, "geçiş %40 kısa");
        assert!(g.cues.contains(&Cue::Say("Turbo!")));
    }

    #[test]
    fn ilk_bitiren_kazanir() {
        let mut g = started(4);
        for _ in 0..g.length {
            g.debug_correct(1);
            run(&mut g, CROSS_TIME + APPROACH_TIME + 0.1);
        }
        assert!(matches!(g.state, State::RaceFinished { winner: 1, .. }));
        assert!(g.racers[1].finish.is_some());
        assert_eq!(g.end_message(1, 1), ("TEBRİKLER!", None));
        assert_eq!(g.end_message(0, 1), ("Çok çalışmalısın!", None));
    }

    #[test]
    fn dokunarak_ve_surukleyerek_secim() {
        let mut g = started(5);
        let c = Buttons::cards(0)[2];
        let p = v2(c.cx(), c.cy());
        g.touch(TouchEvent::Down { id: 7, player: 0, pos: p });
        g.touch(TouchEvent::Up { id: 7 });
        assert!(matches!(g.racers[0].phase, Phase::BridgeTesting { card: 2, .. }));
        // 2. oyuncu kartı sahneye sürükler
        let c = Buttons::cards(1)[1];
        g.touch(TouchEvent::Down { id: 8, player: 1, pos: v2(c.cx(), c.cy()) });
        g.touch(TouchEvent::Move { id: 8, pos: v2(1400.0, 450.0) });
        g.touch(TouchEvent::Up { id: 8 });
        assert!(matches!(g.racers[1].phase, Phase::BridgeTesting { card: 1, .. }));
    }
}
