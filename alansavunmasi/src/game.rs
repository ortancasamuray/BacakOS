//! Oyun durumu ve kuralları.
//!
//! ```text
//!  Menu ──mod seç──► TaskIntro (1,8 sn: görev kartı gelir) ──► Building
//!                        ▲                                       │ doğru şekil + ATEŞLE (ilk bitiren)
//!                        │                                       ▼
//!                        ├──── yeni görev ◄──── AttackAnimation (kule yükselir, taş uçar, kale hasar alır)
//!                        │                                       │ rakip kalenin canı 0
//!                        └── süre doldu (örnek gösterilir)       ▼
//!                                                           MatchOver ── TEKRAR OYNA / ANA MENÜ
//! ```
//!
//! `Building` sırasında iki oyuncu birbirinden bağımsızdır. Yanlış şekil
//! kırmızı parlayıp yıkılır ve o oyuncunun ızgarası 1,5 sn kilitlenir; rakip
//! çizmeye devam eder.

use crate::canvas::V2;
use crate::combat::{damage, Castle, ATTACK_TIME, FAST_BUILD, IMPACT};
use crate::grid::Grid;
use crate::input::TouchEvent;
use crate::render::{cell_at, cell_clamped, corner_at, corner_clamped, Buttons};
use crate::sound::{praise, Cue, Sfx};
use crate::tasks::{next_task, Difficulty, Drawn, Example, Task, Tool, Verdict};

pub const INTRO: f32 = 1.8;
pub const LOCK: f32 = 1.5;
pub const CRUMBLE: f32 = 1.2;
pub const OVER_LOCK: f32 = 1.5;

pub const P_COLORS: [(u32, u32); 2] = [(0x0077FF, 0x60A5FA), (0xFF5722, 0xFFB74D)];
pub const P_NAMES: [&str; 2] = ["1. OYUNCU", "2. OYUNCU"];

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum State {
    Menu,
    TaskIntro { t: f32 },
    Building,
    AttackAnimation { attacker: usize, crit: bool, t: f32 },
    MatchOver { winner: usize, t: f32 },
}

/// Dik üçgen: dik açı `a` köşesinde, dik kenarlar ızgara çizgileri üzerinde,
/// `b` karşı köşe (köşe koordinatları 0..=12, 0..=8).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Tri {
    pub a: (i32, i32),
    pub b: (i32, i32),
}

impl Tri {
    pub fn legs(&self) -> (u32, u32) {
        ((self.b.0 - self.a.0).unsigned_abs(), (self.b.1 - self.a.1).unsigned_abs())
    }
    pub fn valid(&self) -> bool {
        let (w, h) = self.legs();
        w > 0 && h > 0
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum StrokeKind {
    Rect { start: (i32, i32) },
    Paint { value: bool, last: (i32, i32) },
    Tri { start: (i32, i32) },
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Stroke {
    pub id: u64,
    pub kind: StrokeKind,
    /// Dikdörtgen vuruşunun şu anki karşı köşesi (kenar ölçüleri için).
    pub end: (i32, i32),
}

#[derive(Clone, Debug)]
pub struct Builder {
    pub grid: Grid,
    pub tri: Option<Tri>,
    pub tool: Tool,
    pub stroke: Option<Stroke>,
    pub lock: f32,
    /// Yıkılan yanlış şekil: (hücreler, üçgen, geçen süre)
    pub crumble: Option<(Grid, Option<Tri>, f32)>,
    pub first_touch: Option<f32>,
    pub hits: u32,
    pub crits: u32,
    pub wrong: u32,
    pub missed: Vec<String>,
    missed_task: Option<u32>,
    /// Izgaranın üstündeki kısa yazı: (metin, renk, kalan süre)
    pub msg: Option<(String, u32, f32)>,
}

impl Builder {
    fn new() -> Self {
        Self {
            grid: Grid::default(),
            tri: None,
            tool: Tool::Rect,
            stroke: None,
            lock: 0.0,
            crumble: None,
            first_touch: None,
            hits: 0,
            crits: 0,
            wrong: 0,
            missed: Vec::new(),
            missed_task: None,
            msg: None,
        }
    }

    fn reset_drawing(&mut self, tool: Tool) {
        self.grid.clear();
        self.tri = None;
        self.stroke = None;
        self.tool = tool;
        self.first_touch = None;
        self.lock = 0.0;
    }

    pub fn drawn(&self) -> Drawn<'_> {
        match self.tri {
            Some(t) if self.tool == Tool::Triangle => {
                let (w, h) = t.legs();
                Drawn::Tri { w, h }
            }
            _ => Drawn::Cells(&self.grid),
        }
    }
}

pub struct Game {
    pub state: State,
    pub difficulty: Difficulty,
    pub task: Task,
    pub task_no: u32,
    pub task_time: f32,
    /// Süresi dolan görev; yeni görev girişinde örnek çözümüyle gösterilir.
    pub reveal: Option<Task>,
    pub castles: [Castle; 2],
    pub builders: [Builder; 2],
    /// Canlı alan/çevre sayacı (öğretmen menüde açar/kapatır).
    pub live: bool,
    pub time: f32,
    pub menu_armed: f32,
    pub quit: bool,
    pub cues: Vec<Cue>,
    pub sound_on: bool,
    rng: fastrand::Rng,
    praise_n: u32,
}

impl Game {
    pub fn new(seed: u64) -> Self {
        let mut rng = fastrand::Rng::with_seed(seed);
        let task = next_task(Difficulty::Kolay, None, &mut rng);
        Self {
            state: State::Menu,
            difficulty: Difficulty::Kolay,
            task,
            task_no: 0,
            task_time: 0.0,
            reveal: None,
            castles: [Castle::new(), Castle::new()],
            builders: [Builder::new(), Builder::new()],
            live: true,
            time: 0.0,
            menu_armed: 0.0,
            quit: false,
            cues: Vec::new(),
            sound_on: true,
            rng,
            praise_n: 0,
        }
    }

    fn sfx(&mut self, s: Sfx) {
        self.cues.push(Cue::Sfx(s));
    }

    fn say(&mut self, text: &'static str) {
        self.cues.push(Cue::Say(text));
    }

    pub fn menu_signature(&self) -> (bool, bool) {
        (self.sound_on, self.live)
    }

    /// Görev girişi; süre dolduysa örnek çözüm de gösterildiği için uzun.
    pub fn intro_len(&self) -> f32 {
        if self.reveal.is_some() {
            INTRO + 2.4
        } else {
            INTRO
        }
    }

    pub fn time_left(&self) -> f32 {
        (self.difficulty.task_time() - self.task_time).max(0.0)
    }

    // ───────────────────────── geçişler ─────────────────────────

    pub fn start_match(&mut self, d: Difficulty) {
        self.difficulty = d;
        self.castles = [Castle::new(), Castle::new()];
        self.builders = [Builder::new(), Builder::new()];
        self.task_no = 0;
        self.reveal = None;
        self.new_task();
    }

    fn new_task(&mut self) {
        self.task = next_task(self.difficulty, Some(&self.task), &mut self.rng);
        self.task_no += 1;
        self.task_time = 0.0;
        let tool = self.task.tools()[0];
        for b in &mut self.builders {
            b.reset_drawing(tool);
        }
        self.state = State::TaskIntro { t: 0.0 };
        self.sfx(Sfx::Beep);
        self.say("Yeni görev!");
    }

    pub fn go_menu(&mut self) {
        for b in &mut self.builders {
            b.stroke = None;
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

    // ───────────────────────── oyuncu eylemleri ─────────────────────────

    pub fn clear(&mut self, p: usize) {
        if self.state == State::Building && self.builders[p].lock <= 0.0 {
            let tool = self.builders[p].tool;
            let first = self.builders[p].first_touch;
            self.builders[p].reset_drawing(tool);
            self.builders[p].first_touch = first;
            self.sfx(Sfx::Tap);
        }
    }

    pub fn cycle_tool(&mut self, p: usize) {
        if self.state != State::Building {
            return;
        }
        let tools = self.task.tools();
        let b = &mut self.builders[p];
        if tools.len() > 1 && b.stroke.is_none() {
            let i = tools.iter().position(|&t| t == b.tool).unwrap_or(0);
            b.tool = tools[(i + 1) % tools.len()];
            self.sfx(Sfx::Tap);
        }
    }

    /// İNŞA ET / ATEŞLE!
    pub fn fire(&mut self, p: usize) {
        if self.state != State::Building || self.builders[p].lock > 0.0 {
            return;
        }
        self.builders[p].stroke = None;
        match self.task.judge(self.builders[p].drawn()) {
            Verdict::Empty => {
                self.builders[p].msg = Some(("Önce şekil çiz!".into(), 0xFACC15, 1.6));
                self.sfx(Sfx::Tap);
            }
            Verdict::Wrong(m) => {
                let task_no = self.task_no;
                let short = self.task.short();
                let b = &mut self.builders[p];
                b.wrong += 1;
                if b.missed_task != Some(task_no) {
                    b.missed_task = Some(task_no);
                    b.missed.push(short);
                }
                b.msg = Some((m, 0xFF6B6B, 2.6));
                b.lock = LOCK;
                b.crumble = Some((b.grid.clone(), b.tri, 0.0));
                b.grid.clear();
                b.tri = None;
                self.sfx(Sfx::Wrong);
                self.say("Yanlış şekil!");
            }
            Verdict::Ok => {
                let fast = self.builders[p].first_touch.is_some_and(|t0| self.time - t0 < FAST_BUILD);
                let crit = self.task.optimize() || fast;
                let (say, shown) = praise(self.praise_n);
                self.praise_n = self.praise_n.wrapping_add(1);
                let b = &mut self.builders[p];
                b.hits += 1;
                if crit {
                    b.crits += 1;
                }
                b.msg = Some((if crit { "KRİTİK VURUŞ!".to_string() } else { shown.to_string() }, 0x7CFF6B, 2.2));
                for o in &mut self.builders {
                    o.stroke = None;
                }
                self.state = State::AttackAnimation { attacker: p, crit, t: 0.0 };
                self.sfx(Sfx::Block);
                self.sfx(Sfx::Correct);
                self.say(if crit { "Kritik vuruş!" } else { say });
            }
        }
    }

    // ───────────────────────── dokunma ─────────────────────────

    pub fn touch(&mut self, ev: TouchEvent) {
        match ev {
            TouchEvent::Down { id, player, pos } => self.touch_down(id, player, pos),
            TouchEvent::Move { id, pos } => self.touch_move(id, pos),
            TouchEvent::Up { id } => self.touch_up(id),
        }
    }

    fn touch_down(&mut self, id: u64, p: usize, pos: V2) {
        let b = Buttons::get();
        match self.state {
            State::Menu => {
                if b.quit.contains(pos) {
                    self.quit = true;
                } else if b.mute.contains(pos) {
                    self.sound_on = !self.sound_on;
                    self.sfx(Sfx::Tap);
                } else if b.live.contains(pos) {
                    self.live = !self.live;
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
                if b.menu.contains(pos) {
                    if self.menu_armed > 0.0 {
                        self.go_menu();
                    } else {
                        self.menu_armed = 2.5;
                    }
                    return;
                }
                if self.state != State::Building {
                    return;
                }
                if Buttons::clear(p).contains(pos) {
                    self.clear(p);
                } else if Buttons::tool(p).contains(pos) {
                    self.cycle_tool(p);
                } else if Buttons::fire(p).contains(pos) {
                    self.fire(p);
                } else {
                    self.start_stroke(id, p, pos);
                }
            }
        }
    }

    fn start_stroke(&mut self, id: u64, p: usize, pos: V2) {
        let time = self.time;
        let b = &mut self.builders[p];
        if b.lock > 0.0 || b.stroke.is_some() {
            return;
        }
        let kind = match b.tool {
            Tool::Triangle => {
                let Some(c) = corner_at(p, pos) else { return };
                b.grid.clear();
                b.tri = Some(Tri { a: c, b: c });
                StrokeKind::Tri { start: c }
            }
            Tool::Rect => {
                let Some(c) = cell_at(p, pos) else { return };
                b.tri = None;
                b.grid.set_rect(c, c);
                StrokeKind::Rect { start: c }
            }
            Tool::Free => {
                let Some(c) = cell_at(p, pos) else { return };
                b.tri = None;
                let value = !b.grid.get(c.0, c.1);
                b.grid.set(c.0, c.1, value);
                StrokeKind::Paint { value, last: c }
            }
        };
        let end = match kind {
            StrokeKind::Rect { start } | StrokeKind::Tri { start } => start,
            StrokeKind::Paint { last, .. } => last,
        };
        b.stroke = Some(Stroke { id, kind, end });
        b.first_touch.get_or_insert(time);
    }

    fn touch_move(&mut self, id: u64, pos: V2) {
        for p in 0..2 {
            let b = &mut self.builders[p];
            let Some(s) = b.stroke.as_mut().filter(|s| s.id == id) else { continue };
            match &mut s.kind {
                StrokeKind::Rect { start } => {
                    let c = cell_clamped(p, pos);
                    s.end = c;
                    b.grid.set_rect(*start, c);
                }
                StrokeKind::Paint { value, last } => {
                    if let Some(c) = cell_at(p, pos) {
                        if c != *last {
                            b.grid.paint_line(*last, c, *value);
                            *last = c;
                        }
                    }
                }
                StrokeKind::Tri { start } => {
                    let c = corner_clamped(p, pos);
                    s.end = c;
                    b.tri = Some(Tri { a: *start, b: c });
                }
            }
        }
    }

    fn touch_up(&mut self, id: u64) {
        for b in &mut self.builders {
            if b.stroke.is_some_and(|s| s.id == id) {
                b.stroke = None;
                if b.tri.is_some_and(|t| !t.valid()) {
                    b.tri = None;
                }
            }
        }
    }

    // ───────────────────────── güncelleme ─────────────────────────

    pub fn update(&mut self, dt: f32) {
        let dt = dt.min(0.1);
        self.time += dt;
        self.menu_armed = (self.menu_armed - dt).max(0.0);
        for c in &mut self.castles {
            c.update(dt);
        }
        for b in &mut self.builders {
            b.lock = (b.lock - dt).max(0.0);
            if let Some(m) = &mut b.msg {
                m.2 -= dt;
                if m.2 <= 0.0 {
                    b.msg = None;
                }
            }
            if let Some(c) = &mut b.crumble {
                c.2 += dt;
                if c.2 >= CRUMBLE {
                    b.crumble = None;
                }
            }
        }
        match self.state {
            State::Menu => {}
            State::TaskIntro { t } => {
                let t = t + dt;
                if t >= self.intro_len() {
                    self.state = State::Building;
                    self.reveal = None;
                    self.sfx(Sfx::Gong);
                } else {
                    self.state = State::TaskIntro { t };
                }
            }
            State::Building => {
                self.task_time += dt;
                if self.task_time >= self.difficulty.task_time() {
                    self.reveal = Some(self.task.clone());
                    self.sfx(Sfx::Ko);
                    self.say("Süre bitti!");
                    self.new_task();
                    // "Yeni görev!" anonsu süre bitti anonsundan sonra gelir
                }
            }
            State::AttackAnimation { attacker, crit, t: t0 } => {
                let t = t0 + dt;
                if t0 < IMPACT && t >= IMPACT {
                    self.castles[1 - attacker].hit(damage(crit));
                    self.sfx(Sfx::SpecialHit);
                }
                if t >= ATTACK_TIME {
                    if self.castles[1 - attacker].fallen() {
                        self.state = State::MatchOver { winner: attacker, t: 0.0 };
                        self.sfx(Sfx::Fanfare);
                        self.say("Kale yıkıldı!");
                        self.say(if attacker == 0 { "Birinci oyuncu kazandı!" } else { "İkinci oyuncu kazandı!" });
                    } else {
                        self.new_task();
                    }
                } else {
                    if t0 < 0.6 && t >= 0.6 {
                        self.sfx(Sfx::SpecialCharge);
                    }
                    self.state = State::AttackAnimation { attacker, crit, t };
                }
            }
            State::MatchOver { winner, t } => self.state = State::MatchOver { winner, t: t + dt },
        }
    }

    pub fn end_message(&self, p: usize, winner: usize) -> (&'static str, Option<&'static str>) {
        if p != winner {
            ("Çok çalışmalısın!", None)
        } else if self.builders[p].wrong == 0 {
            ("TEBRİKLER!", None)
        } else {
            ("TEBRİKLER!", Some("Daha çok çalışmalısın!"))
        }
    }

    // ───────────────────────── önizleme/test yardımcıları ─────────────────────────

    /// p. oyuncunun ızgarasına görevin örnek çözümünü çizer.
    pub fn debug_solve(&mut self, p: usize) {
        let b = &mut self.builders[p];
        match &self.task.example {
            Example::Tri(w, h) => {
                b.tool = Tool::Triangle;
                b.grid.clear();
                b.tri = Some(Tri { a: (1, 7), b: (1 + *w as i32, 7 - *h as i32) });
            }
            _ => {
                if b.tool == Tool::Triangle {
                    b.tool = self.task.tools()[0];
                }
                b.tri = None;
                b.grid = self.task.example_grid().unwrap_or_default();
            }
        }
    }

    /// p. oyuncuya yanlış bir şekil çizdirir (örnekten bir kare eksik).
    pub fn debug_wrong(&mut self, p: usize) {
        self.debug_solve(p);
        let b = &mut self.builders[p];
        if let Some(t) = &mut b.tri {
            t.b.0 += 1;
        } else if let Some(c) = b.grid.filled().last() {
            b.grid.set(c.0, c.1, false);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::canvas::v2;
    use crate::render::grid_origin;
    use crate::render::CELL;

    fn run(g: &mut Game, secs: f32) {
        let mut t = 0.0;
        while t < secs {
            g.update(1.0 / 60.0);
            t += 1.0 / 60.0;
        }
    }

    fn building(seed: u64, d: Difficulty) -> Game {
        let mut g = Game::new(seed);
        g.start_match(d);
        run(&mut g, INTRO + 0.05);
        assert_eq!(g.state, State::Building);
        g
    }

    fn cell_pos(p: usize, x: i32, y: i32) -> V2 {
        let o = grid_origin(p);
        v2(o.x + (x as f32 + 0.5) * CELL, o.y + (y as f32 + 0.5) * CELL)
    }

    #[test]
    fn dogru_sekil_rakibe_hasar_verir() {
        let mut g = building(1, Difficulty::Kolay);
        g.debug_solve(1);
        g.fire(1);
        assert!(matches!(g.state, State::AttackAnimation { attacker: 1, .. }));
        run(&mut g, ATTACK_TIME + 0.1);
        assert_eq!(g.castles[0].hp, 75.0);
        assert_eq!(g.castles[1].hp, 100.0);
        assert!(matches!(g.state, State::TaskIntro { .. }));
        assert_eq!(g.task_no, 2);
    }

    #[test]
    fn yanlis_sekil_kilitler_rakip_devam_eder() {
        let mut g = building(2, Difficulty::Kolay);
        g.debug_wrong(0);
        g.fire(0);
        assert_eq!(g.state, State::Building);
        assert!(g.builders[0].lock > 0.0 && g.builders[0].wrong == 1);
        assert_eq!(g.builders[0].grid.count(), 0, "şekil yıkılır");
        // kilitliyken çizemez, rakip çizebilir
        g.touch(TouchEvent::Down { id: 1, player: 0, pos: cell_pos(0, 2, 2) });
        assert!(g.builders[0].stroke.is_none());
        g.touch(TouchEvent::Down { id: 2, player: 1, pos: cell_pos(1, 2, 2) });
        assert!(g.builders[1].stroke.is_some());
        run(&mut g, LOCK + 0.05);
        assert_eq!(g.builders[0].lock, 0.0);
    }

    #[test]
    fn surukleyerek_dikdortgen_ve_serbest_boyama() {
        let mut g = building(3, Difficulty::Kolay);
        g.touch(TouchEvent::Down { id: 1, player: 0, pos: cell_pos(0, 1, 1) });
        g.touch(TouchEvent::Move { id: 1, pos: cell_pos(0, 6, 4) });
        // aynı anda 2. oyuncu da çiziyor
        g.touch(TouchEvent::Down { id: 2, player: 1, pos: cell_pos(1, 0, 0) });
        g.touch(TouchEvent::Move { id: 2, pos: cell_pos(1, 2, 2) });
        g.touch(TouchEvent::Up { id: 1 });
        g.touch(TouchEvent::Up { id: 2 });
        assert_eq!(g.builders[0].grid.count(), 24);
        assert_eq!(g.builders[1].grid.count(), 9);
        // serbest araç: boş kareden başlayan vuruş boyar, dolu kareden başlayan siler
        g.cycle_tool(0);
        assert_eq!(g.builders[0].tool, Tool::Free);
        g.touch(TouchEvent::Down { id: 3, player: 0, pos: cell_pos(0, 1, 1) });
        g.touch(TouchEvent::Move { id: 3, pos: cell_pos(0, 6, 1) });
        g.touch(TouchEvent::Up { id: 3 });
        assert_eq!(g.builders[0].grid.count(), 18);
    }

    #[test]
    fn hizli_cizim_kritik_vurur_ve_mac_biter() {
        let mut g = building(4, Difficulty::Kolay);
        for _ in 0..3 {
            g.touch(TouchEvent::Down { id: 9, player: 0, pos: cell_pos(0, 0, 0) });
            g.touch(TouchEvent::Up { id: 9 });
            g.debug_solve(0);
            g.fire(0);
            assert!(matches!(g.state, State::AttackAnimation { crit: true, .. }));
            run(&mut g, ATTACK_TIME + INTRO + 0.2);
        }
        assert!(matches!(g.state, State::MatchOver { winner: 0, .. }), "3 kritik (35) kaleyi yıkar: {:?}", g.state);
        assert_eq!(g.castles[1].hp, 0.0);
        assert_eq!(g.end_message(0, 0), ("TEBRİKLER!", None));
        assert_eq!(g.end_message(1, 0), ("Çok çalışmalısın!", None));
    }

    #[test]
    fn sure_dolunca_ornek_gosterilir() {
        let mut g = building(5, Difficulty::Kolay);
        run(&mut g, Difficulty::Kolay.task_time() + 0.1);
        assert!(g.reveal.is_some());
        assert!(matches!(g.state, State::TaskIntro { .. }));
        assert_eq!(g.task_no, 2);
    }

    #[test]
    fn ucgen_koseden_koseye() {
        let mut g = building(6, Difficulty::Usta);
        while g.task.tools()[0] != Tool::Triangle {
            g.new_task();
            run(&mut g, INTRO + 0.05);
        }
        let o = grid_origin(1);
        g.touch(TouchEvent::Down { id: 4, player: 1, pos: v2(o.x + CELL, o.y + 7.0 * CELL) });
        g.touch(TouchEvent::Move { id: 4, pos: v2(o.x + 5.0 * CELL + 10.0, o.y + 4.0 * CELL - 8.0) });
        g.touch(TouchEvent::Up { id: 4 });
        assert_eq!(g.builders[1].tri.map(|t| t.legs()), Some((4, 3)));
    }
}
