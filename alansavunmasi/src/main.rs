//! Alan Savunması / Kale İnşası: dokunmatik tahtalar için iki kişilik bölünmüş
//! ekran alan ve çevre oyunu.
//!
//! Kullanım:
//!   alansavunmasi                     tam ekran
//!   ALAN_PENCERE=1 alansavunmasi      1600×900 pencerede (geliştirme)
//!   alansavunmasi --onizleme DİZİN    pencere açmadan örnek kareleri PNG olarak yazar
//!   alansavunmasi --anons-listesi     anons metinleri (tools/anons_uret.py için)
//!
//! Fare tek parmak gibi çalışır. Klavye: C canlı sayaç, M ses, menüde 1 2 3,
//! Enter tekrar oyna, Esc menü/çıkış, F11 tam ekran.
//!
//! Ses: efektler program içinde üretilir, anonslar hazır kayıtlardan
//! (yoksa espeak-ng). `ALAN_SESSIZ=1` ses aygıtını hiç açmaz. Menüdeki SES
//! düğmesinin durumu `~/.config/alansavunmasi/sessiz` dosyasıyla hatırlanır.

mod canvas;
mod combat;
mod game;
mod geometry_eval;
mod grid;
mod input;
mod render;
mod sound;
mod tasks;

use std::num::NonZeroU32;
use std::rc::Rc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use winit::application::ApplicationHandler;
use winit::dpi::{LogicalSize, PhysicalPosition};
use winit::event::{ElementState, MouseButton, TouchPhase, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::keyboard::{KeyCode, PhysicalKey};
use winit::window::{Fullscreen, Window, WindowId};

use game::{Game, State};
use canvas::{Canvas, TextEngine};
use input::{Phase, TouchRouter, MOUSE_ID};
use canvas::{v2, V2};
use tasks::Difficulty;
use render::{H, W};

const FRAME: Duration = Duration::from_micros(16_667);

struct Gfx {
    window: Rc<Window>,
    surface: softbuffer::Surface<Rc<Window>, Rc<Window>>,
}

struct App {
    gfx: Option<Gfx>,
    canvas: Canvas,
    game: Game,
    router: TouchRouter,
    size: (u32, u32),
    /// Pencere → sanal düzlem: (ölçek, x kayması, y kayması)
    view: (f32, f32, f32),
    cursor: PhysicalPosition<f64>,
    mouse_down: bool,
    last: Instant,
    next_frame: Instant,
    audio: Option<sound::Audio>,
    was_menu: bool,
    sound_on: bool,
    stats: Option<(Instant, u32, Duration)>,
    /// Menü hareketsizdir: yalnız bir şey değişince yeniden çizilir.
    dirty: bool,
    drawn_menu: Option<(bool, bool)>,
    last_draw: Instant,
}

impl App {
    fn resize(&mut self, w: u32, h: u32) {
        let (w, h) = (w.max(1), h.max(1));
        self.size = (w, h);
        let k = (w as f32 / W).min(h as f32 / H);
        self.view = (k, (w as f32 - W * k) / 2.0, (h as f32 - H * k) / 2.0);
        self.router.clear();
        for b in &mut self.game.builders {
            b.stroke = None;
        }
        if let Some(g) = &mut self.gfx {
            if let (Some(nw), Some(nh)) = (NonZeroU32::new(w), NonZeroU32::new(h)) {
                let _ = g.surface.resize(nw, nh);
            }
        }
    }

    fn to_virtual(&self, x: f64, y: f64) -> V2 {
        let (k, ox, oy) = self.view;
        v2((x as f32 - ox) / k, (y as f32 - oy) / k)
    }

    fn touch(&mut self, id: u64, phase: Phase, x: f64, y: f64) {
        self.dirty = true;
        let pos = self.to_virtual(x, y);
        if let Some(ev) = self.router.handle(id, phase, pos) {
            self.game.touch(ev);
        }
    }

    fn key(&mut self, code: KeyCode, el: &ActiveEventLoop) {
        self.dirty = true;
        let g = &mut self.game;
        match code {
            KeyCode::Escape => {
                if g.escape() {
                    el.exit();
                }
            }
            KeyCode::F11 => {
                if let Some(gfx) = &self.gfx {
                    let fs = gfx.window.fullscreen().is_some();
                    gfx.window.set_fullscreen(if fs { None } else { Some(Fullscreen::Borderless(None)) });
                }
            }
            KeyCode::KeyM => g.sound_on = !g.sound_on,
            KeyCode::KeyC => g.live = !g.live,
            KeyCode::Digit1 if g.state == State::Menu => g.start_match(Difficulty::Kolay),
            KeyCode::Digit2 if g.state == State::Menu => g.start_match(Difficulty::Orta),
            KeyCode::Digit3 if g.state == State::Menu => g.start_match(Difficulty::Usta),
            KeyCode::Enter => {
                if let State::MatchOver { t, .. } = g.state {
                    if t >= game::OVER_LOCK {
                        g.start_match(g.difficulty);
                    }
                }
            }
            _ => {}
        }
    }

    fn flush_audio(&mut self) {
        let in_menu = self.game.state == State::Menu;
        if let Some(a) = &self.audio {
            if in_menu && !self.was_menu {
                a.hush();
            }
            if self.game.sound_on {
                for cue in &self.game.cues {
                    a.play(cue);
                }
            }
        }
        self.game.cues.clear();
        self.was_menu = in_menu;
        if self.game.sound_on != self.sound_on {
            self.sound_on = self.game.sound_on;
            save_sound_setting(self.sound_on);
        }
    }

    fn frame(&mut self) {
        let now = Instant::now();
        let dt = (now - self.last).as_secs_f32();
        self.last = now;
        self.game.update(dt);
        self.flush_audio();
        let menu_sig = (self.game.state == State::Menu).then_some(self.game.menu_signature());
        // (pencere yeniden görünür olduğunda da dolsun diye saniyede bir yine çizilir)
        if menu_sig.is_some() && menu_sig == self.drawn_menu && !self.dirty && self.last_draw.elapsed() < Duration::from_secs(1) {
            return;
        }
        self.last_draw = now;
        self.drawn_menu = menu_sig;
        self.dirty = false;
        render::draw(&mut self.canvas, &self.game);
        let (w, h) = self.size;
        if let Some(g) = &mut self.gfx {
            if let Ok(mut buf) = g.surface.buffer_mut() {
                if buf.len() == (w * h) as usize {
                    self.canvas.present(&mut buf, w as usize, h as usize);
                    let _ = buf.present();
                }
            }
        }
        if let Some((since, frames, total)) = &mut self.stats {
            *frames += 1;
            *total += now.elapsed();
            if since.elapsed() >= Duration::from_secs(1) {
                let n = (*frames).max(1);
                eprintln!("{} kare/sn, kare başına {:.1} ms", n, total.as_secs_f64() * 1000.0 / n as f64);
                (*since, *frames, *total) = (Instant::now(), 0, Duration::ZERO);
            }
        }
    }
}

impl ApplicationHandler for App {
    fn resumed(&mut self, el: &ActiveEventLoop) {
        if self.gfx.is_some() {
            return;
        }
        let windowed = std::env::var_os("ALAN_PENCERE").is_some();
        let mut attrs = Window::default_attributes().with_title("Alan Savunması");
        #[cfg(target_os = "linux")]
        {
            use winit::platform::wayland::WindowAttributesExtWayland;
            attrs = attrs.with_name("alansavunmasi", "alansavunmasi");
        }
        attrs = if windowed {
            attrs.with_inner_size(LogicalSize::new(1600.0, 900.0))
        } else {
            attrs.with_fullscreen(Some(Fullscreen::Borderless(None)))
        };
        let window = Rc::new(el.create_window(attrs).expect("pencere açılamadı"));
        let context = softbuffer::Context::new(window.clone()).expect("softbuffer bağlamı");
        let surface = softbuffer::Surface::new(&context, window.clone()).expect("softbuffer yüzeyi");
        let size = window.inner_size();
        self.gfx = Some(Gfx { window: window.clone(), surface });
        self.resize(size.width, size.height);
        window.request_redraw();
    }

    fn window_event(&mut self, el: &ActiveEventLoop, _id: WindowId, event: WindowEvent) {
        match event {
            WindowEvent::CloseRequested => el.exit(),
            WindowEvent::Resized(s) => {
                self.dirty = true;
                self.resize(s.width, s.height);
            }
            WindowEvent::Touch(t) => {
                let phase = match t.phase {
                    TouchPhase::Started => Phase::Down,
                    TouchPhase::Moved => Phase::Move,
                    TouchPhase::Ended => Phase::Up,
                    TouchPhase::Cancelled => Phase::Cancel,
                };
                self.touch(t.id, phase, t.location.x, t.location.y);
            }
            WindowEvent::CursorMoved { position, .. } => {
                self.cursor = position;
                if self.mouse_down {
                    self.touch(MOUSE_ID, Phase::Move, position.x, position.y);
                }
            }
            WindowEvent::MouseInput { state, button: MouseButton::Left, .. } => {
                let pressed = state == ElementState::Pressed;
                if pressed && !self.router.mouse_allowed() {
                    return;
                }
                if pressed == self.mouse_down {
                    return;
                }
                self.mouse_down = pressed;
                let (x, y) = (self.cursor.x, self.cursor.y);
                self.touch(MOUSE_ID, if pressed { Phase::Down } else { Phase::Up }, x, y);
            }
            WindowEvent::KeyboardInput { event, .. } => {
                if event.state == ElementState::Pressed {
                    if let PhysicalKey::Code(code) = event.physical_key {
                        if !event.repeat {
                            self.key(code, el);
                        }
                    }
                }
            }
            WindowEvent::RedrawRequested => {
                self.frame();
                if self.game.quit {
                    el.exit();
                }
            }
            _ => {}
        }
    }

    fn about_to_wait(&mut self, el: &ActiveEventLoop) {
        let now = Instant::now();
        if now >= self.next_frame {
            if let Some(g) = &self.gfx {
                g.window.request_redraw();
            }
            self.next_frame += FRAME;
            if self.next_frame < now {
                self.next_frame = now + FRAME;
            }
        }
        el.set_control_flow(ControlFlow::WaitUntil(self.next_frame));
    }
}

fn mute_file() -> Option<std::path::PathBuf> {
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .map(std::path::PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| std::path::PathBuf::from(h).join(".config")))?;
    Some(base.join("alansavunmasi").join("sessiz"))
}

fn save_sound_setting(on: bool) {
    let Some(f) = mute_file() else { return };
    if on {
        let _ = std::fs::remove_file(&f);
    } else {
        if let Some(d) = f.parent() {
            let _ = std::fs::create_dir_all(d);
        }
        let _ = std::fs::write(&f, b"");
    }
}

fn seed() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_nanos() as u64).unwrap_or(1)
}

/// Pencere açmadan örnek oyun anlarını PNG olarak kaydeder.
fn preview(dir: &str) -> Result<(), String> {
    use input::TouchEvent;
    use render::{grid_origin, CELL};
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let mut canvas = Canvas::new(W as u32, H as u32, TextEngine::load()?);
    let step = |g: &mut Game, secs: f32| {
        let mut t = 0.0;
        while t < secs {
            g.update(1.0 / 60.0);
            t += 1.0 / 60.0;
        }
    };
    let cell = |p: usize, x: f32, y: f32| {
        let o = grid_origin(p);
        v2(o.x + (x + 0.5) * CELL, o.y + (y + 0.5) * CELL)
    };
    let mut save = |g: &Game, name: &str| -> Result<(), String> {
        render::draw(&mut canvas, g);
        let path = format!("{dir}/{name}.png");
        canvas.save_png(&path)?;
        println!("{path}");
        Ok(())
    };
    if std::env::var_os("ALAN_OLCUM").is_some() {
        let mut gm = Game::new(3);
        let mut c3 = Canvas::new(W as u32, H as u32, TextEngine::load()?);
        let t0 = Instant::now();
        for _ in 0..60 {
            gm.update(1.0 / 60.0);
            render::draw(&mut c3, &gm);
        }
        eprintln!("menü: {:.2} ms/kare", t0.elapsed().as_secs_f64() * 1000.0 / 60.0);
        gm.start_match(Difficulty::Orta);
        step(&mut gm, game::INTRO + 0.1);
        gm.debug_solve(0);
        gm.debug_solve(1);
        let t0 = Instant::now();
        for _ in 0..60 {
            gm.update(1.0 / 60.0);
            render::draw(&mut c3, &gm);
        }
        eprintln!("inşa: {:.2} ms/kare", t0.elapsed().as_secs_f64() * 1000.0 / 60.0);
        gm.fire(0);
        let t0 = Instant::now();
        for _ in 0..60 {
            gm.update(1.0 / 60.0);
            render::draw(&mut c3, &gm);
        }
        eprintln!("saldırı: {:.2} ms/kare", t0.elapsed().as_secs_f64() * 1000.0 / 60.0);
    }

    let mut g = Game::new(7);
    step(&mut g, 0.3);
    save(&g, "01-menu")?;
    g.start_match(Difficulty::Kolay);
    step(&mut g, 0.6);
    save(&g, "02-gorev-girisi")?;
    step(&mut g, game::INTRO);
    // 1. oyuncu dikdörtgen sürüklüyor, 2. oyuncu serbest boyuyor
    g.touch(TouchEvent::Down { id: 1, player: 0, pos: cell(0, 2.0, 1.0) });
    g.touch(TouchEvent::Move { id: 1, pos: cell(0, 7.0, 4.0) });
    g.cycle_tool(1);
    g.touch(TouchEvent::Down { id: 2, player: 1, pos: cell(1, 1.0, 2.0) });
    for (x, y) in [(5.0, 2.0), (5.0, 5.0), (3.0, 5.0)] {
        g.touch(TouchEvent::Move { id: 2, pos: cell(1, x, y) });
    }
    step(&mut g, 2.0);
    save(&g, "03-cizim")?;
    g.touch(TouchEvent::Up { id: 1 });
    g.touch(TouchEvent::Up { id: 2 });
    g.fire(1);
    step(&mut g, 0.25);
    save(&g, "04-yanlis-sekil-yikilir")?;
    g.debug_solve(0);
    g.fire(0);
    step(&mut g, 1.1);
    save(&g, "05-kule-ve-tas")?;
    step(&mut g, 0.6);
    save(&g, "06-carpma")?;
    // Orta: en kısa çevre görevi; Usta: tek parça şekil ve dik üçgen
    let mut o = Game::new(11);
    o.start_match(Difficulty::Orta);
    for _ in 0..30 {
        if o.task.optimize() {
            break;
        }
        o.start_match(Difficulty::Orta);
    }
    step(&mut o, game::INTRO + 0.1);
    o.debug_solve(1);
    o.touch(TouchEvent::Down { id: 3, player: 0, pos: cell(0, 0.0, 0.0) });
    o.touch(TouchEvent::Move { id: 3, pos: cell(0, 7.0, 1.0) });
    save(&o, "07-orta-en-kisa-cevre")?;
    let mut u = Game::new(21);
    u.start_match(Difficulty::Usta);
    for _ in 0..30 {
        if matches!(u.task.kind, tasks::Kind::Shape { .. }) {
            break;
        }
        u.start_match(Difficulty::Usta);
    }
    step(&mut u, game::INTRO + 0.1);
    u.debug_solve(0);
    u.debug_wrong(1);
    save(&u, "08-usta-birlesik-sekil")?;
    for _ in 0..30 {
        if matches!(u.task.kind, tasks::Kind::Triangle { .. }) {
            break;
        }
        u.start_match(Difficulty::Usta);
    }
    step(&mut u, game::INTRO + 0.1);
    u.debug_solve(0);
    let o1 = grid_origin(1);
    u.touch(TouchEvent::Down { id: 5, player: 1, pos: v2(o1.x + 2.0 * CELL, o1.y + 6.0 * CELL) });
    u.touch(TouchEvent::Move { id: 5, pos: v2(o1.x + 8.0 * CELL, o1.y + 2.0 * CELL) });
    save(&u, "09-usta-dik-ucgen")?;
    // süre doldu: örnek çözüm
    let mut s = Game::new(4);
    s.start_match(Difficulty::Orta);
    step(&mut s, game::INTRO + Difficulty::Orta.task_time() + 1.0);
    save(&s, "10-sure-doldu-ornek")?;
    // maç sonu
    let mut f = Game::new(9);
    f.start_match(Difficulty::Kolay);
    for k in 0..5 {
        let wait = f.intro_len() + 4.0;
        step(&mut f, wait);
        if k == 1 {
            f.debug_wrong(0);
            f.fire(0);
            step(&mut f, game::LOCK + 0.1);
        }
        let p = if k == 2 { 1 } else { 0 };
        f.debug_solve(p);
        f.fire(p);
        step(&mut f, combat::ATTACK_TIME + 0.1);
        if matches!(f.state, State::MatchOver { .. }) {
            break;
        }
    }
    step(&mut f, 2.0);
    save(&f, "11-mac-sonu")?;
    Ok(())
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.iter().any(|a| a == "--anons-listesi") {
        for (text, file) in sound::PHRASES {
            println!("{file}\t{text}");
        }
        return;
    }
    if let Some(i) = args.iter().position(|a| a == "--onizleme") {
        let dir = args.get(i + 1).map(String::as_str).unwrap_or("alansavunmasi-onizleme");
        if let Err(e) = preview(dir) {
            eprintln!("alansavunmasi: {e}");
            std::process::exit(1);
        }
        return;
    }

    let text = match TextEngine::load() {
        Ok(t) => t,
        Err(e) => {
            eprintln!("alansavunmasi: {e}");
            std::process::exit(1);
        }
    };
    let event_loop = EventLoop::new().expect("olay döngüsü");
    let now = Instant::now();
    let sound_on = !mute_file().is_some_and(|f| f.exists());
    let audio = if std::env::var_os("ALAN_SESSIZ").is_some() { None } else { sound::Audio::open() };
    let mut game = Game::new(seed());
    game.sound_on = sound_on;
    let mut app = App {
        gfx: None,
        canvas: Canvas::new(W as u32, H as u32, text),
        game,
        router: TouchRouter::new(),
        size: (1920, 1080),
        view: (1.0, 0.0, 0.0),
        cursor: PhysicalPosition::new(0.0, 0.0),
        mouse_down: false,
        last: now,
        next_frame: now,
        audio,
        was_menu: true,
        sound_on,
        stats: std::env::var_os("ALAN_OLCUM").map(|_| (now, 0, Duration::ZERO)),
        dirty: true,
        drawn_menu: None,
        last_draw: now,
    };
    if let Err(e) = event_loop.run_app(&mut app) {
        eprintln!("alansavunmasi: {e}");
    }
}
