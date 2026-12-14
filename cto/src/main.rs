//! Çarpım Dövüşü (cto): dokunmatik tahtalar için iki kişilik çarpım tablosu oyunu.
//!
//! Kullanım:
//!   cto                     tam ekran
//!   CTO_PENCERE=1 cto       1600×900 pencerede (geliştirme)
//!   cto --onizleme DİZİN    pencere açmadan örnek kareleri PNG olarak yazar
//!   cto --deneme-karakter DİZİN
//!                           geometrik dövüşçüden yeşil zeminli deneme pozları
//!                           (DİZİN/oyuncu1/*.png) üretir; görsel boru hattını sınamak için
//!
//! Karakter görselleri: bkz. sprite.rs ve assets/karakter/ISTEMLER.md
//!
//! Klavye (deneme için): 1. oyuncu Q W A S + E (özel), 2. oyuncu O P K L + I
//! (özel), Esc menü/çıkış, F11 tam ekran, M ses aç/kapa.
//!
//! Ses: efektler program içinde üretilir, anonslar espeak-ng (Türkçe) ile.
//! `CTO_SESSIZ=1` ses aygıtını hiç açmaz. Menüdeki SES düğmesinin durumu
//! `~/.config/cto/sessiz` dosyasıyla hatırlanır.

mod combat;
mod game;
mod input;
mod math_engine;
mod render;
mod sound;
mod sprite;
mod ui;

use std::num::NonZeroU32;
use std::rc::Rc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use winit::application::ApplicationHandler;
use winit::dpi::{LogicalSize, PhysicalPosition};
use winit::event::{ElementState, MouseButton, TouchPhase, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::keyboard::{KeyCode, PhysicalKey};
use winit::window::{Fullscreen, Window, WindowId};

use game::Game;
use input::{Phase, TouchRouter, MOUSE_ID};
use render::{Canvas, TextEngine};
use ui::Layout;

const FRAME: Duration = Duration::from_micros(16_667);

/// 4K gibi büyük ekranlarda tuval yarı çözünürlükte çizilip büyütülür.
fn render_factor(w: u32) -> u32 {
    if let Some(f) = std::env::var("CTO_OLCEK").ok().and_then(|v| v.parse::<u32>().ok()) {
        return f.clamp(1, 4);
    }
    if w > 2600 {
        2
    } else {
        1
    }
}

struct Gfx {
    window: Rc<Window>,
    surface: softbuffer::Surface<Rc<Window>, Rc<Window>>,
}

struct App {
    gfx: Option<Gfx>,
    canvas: Canvas,
    game: Game,
    router: TouchRouter,
    factor: u32,
    size: (u32, u32),
    cursor: PhysicalPosition<f64>,
    last: Instant,
    next_frame: Instant,
    audio: Option<sound::Audio>,
    was_menu: bool,
    sound_on: bool,
    /// CTO_OLCUM ortam değişkeni varsa saniyede bir kare/çizim süresi yazılır.
    stats: Option<(Instant, u32, Duration, Duration)>,
}

impl App {
    fn resize(&mut self, w: u32, h: u32) {
        let (w, h) = (w.max(1), h.max(1));
        self.size = (w, h);
        self.factor = render_factor(w);
        let (cw, ch) = (w / self.factor, h / self.factor);
        self.canvas.resize(cw, ch);
        self.game.set_layout(Layout::new(cw as f32, ch as f32));
        self.router.set_width(w as f32);
        self.router.clear();
        if let Some(g) = &mut self.gfx {
            if let (Some(nw), Some(nh)) = (NonZeroU32::new(w), NonZeroU32::new(h)) {
                let _ = g.surface.resize(nw, nh);
            }
        }
    }

    /// Fiziksel piksel konumundaki dokunuşu yönlendirir.
    fn touch(&mut self, id: u64, phase: Phase, x: f32, y: f32) {
        if let Some(press) = self.router.handle(id, phase, x, y) {
            let k = self.factor as f32;
            self.game.tap(press.side, press.x / k, press.y / k);
        }
    }

    fn key(&mut self, code: KeyCode, el: &ActiveEventLoop) {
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
            KeyCode::KeyQ => g.answer(0, 0),
            KeyCode::KeyW => g.answer(0, 1),
            KeyCode::KeyA => g.answer(0, 2),
            KeyCode::KeyS => g.answer(0, 3),
            KeyCode::KeyE => g.special(0),
            KeyCode::KeyO => g.answer(1, 0),
            KeyCode::KeyP => g.answer(1, 1),
            KeyCode::KeyK => g.answer(1, 2),
            KeyCode::KeyL => g.answer(1, 3),
            KeyCode::KeyI => g.special(1),
            KeyCode::Digit1 if g.state == game::State::Menu => g.start_match(math_engine::Difficulty::Kolay),
            KeyCode::Digit2 if g.state == game::State::Menu => g.start_match(math_engine::Difficulty::Orta),
            KeyCode::Digit3 if g.state == game::State::Menu => g.start_match(math_engine::Difficulty::Usta),
            KeyCode::Enter => {
                if let game::State::MatchOver { t, .. } = g.state {
                    if t >= game::OVER_LOCK {
                        g.start_match(g.difficulty);
                    }
                }
            }
            _ => {}
        }
    }

    /// Oyunun bıraktığı ses isteklerini çalar; SES ayarını kaydeder.
    fn flush_audio(&mut self) {
        let in_menu = self.game.state == game::State::Menu;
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
        ui::draw(&mut self.canvas, &self.game);
        let drawn = Instant::now();
        let (w, h) = self.size;
        if let Some(g) = &mut self.gfx {
            if let Ok(mut buf) = g.surface.buffer_mut() {
                if buf.len() == (w * h) as usize {
                    self.canvas.present(&mut buf, w as usize, h as usize);
                    let _ = buf.present();
                }
            }
        }
        if let Some((since, frames, draw_t, total_t)) = &mut self.stats {
            *frames += 1;
            *draw_t += drawn - now;
            *total_t += now.elapsed();
            if since.elapsed() >= Duration::from_secs(1) {
                let n = (*frames).max(1);
                eprintln!("{} kare/sn, çizim {:.1} ms, toplam {:.1} ms, tuval {}x{}", n, draw_t.as_secs_f64() * 1000.0 / n as f64, total_t.as_secs_f64() * 1000.0 / n as f64, self.canvas.pm.width(), self.canvas.pm.height());
                *since = Instant::now();
                *frames = 0;
                *draw_t = Duration::ZERO;
                *total_t = Duration::ZERO;
            }
        }
    }
}

impl ApplicationHandler for App {
    fn resumed(&mut self, el: &ActiveEventLoop) {
        if self.gfx.is_some() {
            return;
        }
        let windowed = std::env::var_os("CTO_PENCERE").is_some();
        let mut attrs = Window::default_attributes().with_title("Çarpım Dövüşü");
        #[cfg(target_os = "linux")]
        {
            use winit::platform::wayland::WindowAttributesExtWayland;
            attrs = attrs.with_name("cto", "cto");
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
            WindowEvent::Resized(s) => self.resize(s.width, s.height),
            WindowEvent::Touch(t) => {
                let phase = match t.phase {
                    TouchPhase::Started => Phase::Down,
                    TouchPhase::Moved => Phase::Move,
                    TouchPhase::Ended => Phase::Up,
                    TouchPhase::Cancelled => Phase::Cancel,
                };
                self.touch(t.id, phase, t.location.x as f32, t.location.y as f32);
            }
            WindowEvent::CursorMoved { position, .. } => self.cursor = position,
            WindowEvent::MouseInput { state, button: MouseButton::Left, .. } => {
                if !self.router.mouse_allowed() {
                    return;
                }
                let (x, y) = (self.cursor.x as f32, self.cursor.y as f32);
                let phase = if state == ElementState::Pressed { Phase::Down } else { Phase::Up };
                self.touch(MOUSE_ID, phase, x, y);
            }
            WindowEvent::KeyboardInput { event, .. } => {
                if event.state == ElementState::Pressed && !event.repeat {
                    if let PhysicalKey::Code(code) = event.physical_key {
                        self.key(code, el);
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
    Some(base.join("cto").join("sessiz"))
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
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let (w, h) = (1920u32, 1080u32);
    let mut canvas = Canvas::new(w, h, TextEngine::load()?);
    canvas.sprites = sprite::load_all();
    let mut g = Game::new(Layout::new(w as f32, h as f32), 7);
    let step = |g: &mut Game, secs: f32| {
        let mut t = 0.0;
        while t < secs {
            g.update(1.0 / 60.0);
            t += 1.0 / 60.0;
        }
    };
    let mut save = |g: &Game, name: &str| -> Result<(), String> {
        ui::draw(&mut canvas, g);
        let path = format!("{dir}/{name}.png");
        canvas.save_png(&path)?;
        println!("{path}");
        Ok(())
    };

    step(&mut g, 0.3);
    if std::env::var_os("CTO_OLCUM").is_some() {
        let mut g2 = Game::new(Layout::new(w as f32, h as f32), 3);
        g2.start_match(math_engine::Difficulty::Kolay);
        step(&mut g2, 3.0);
        let mut c2 = Canvas::new(w, h, TextEngine::load()?);
        let mut out = vec![0u32; (w * h) as usize];
        let t0 = Instant::now();
        for _ in 0..60 {
            g2.update(1.0 / 60.0);
            ui::draw(&mut c2, &g2);
        }
        let t1 = Instant::now();
        for _ in 0..60 {
            c2.present(&mut out, w as usize, h as usize);
        }
        eprintln!("çizim {:.2} ms/kare, kopya {:.2} ms/kare", (t1 - t0).as_secs_f64() * 1000.0 / 60.0, t1.elapsed().as_secs_f64() * 1000.0 / 60.0);
    }
    save(&g, "01-menu")?;
    g.start_match(math_engine::Difficulty::Orta);
    step(&mut g, 0.4);
    save(&g, "02-tur-basi")?;
    step(&mut g, 2.3);
    // 2. oyuncu yanlış yapıp sersemler, 1. oyuncu hızlı doğru cevaplar.
    step(&mut g, 0.6);
    if let Some(i) = g.wrong_index(1) {
        g.answer(1, i);
    }
    step(&mut g, 0.3);
    if let Some(i) = g.correct_index(0) {
        g.answer(0, i);
    }
    step(&mut g, 0.2);
    save(&g, "03-sersem-ve-blok-penceresi")?;
    step(&mut g, combat::BLOCK_WINDOW - 0.2 + game::IMPACT_AT + 0.05);
    save(&g, "04-agir-tekme")?;
    step(&mut g, 2.0);
    // Blok örneği
    if let Some(i) = g.correct_index(1) {
        g.answer(1, i);
    }
    step(&mut g, 0.15);
    if let Some(i) = g.correct_index(0) {
        g.answer(0, i);
    }
    step(&mut g, 0.1);
    save(&g, "05-blok")?;
    step(&mut g, 1.5);
    g.debug_fill_super(0);
    step(&mut g, 0.2);
    save(&g, "06-ozel-hazir")?;
    g.special(0);
    step(&mut g, 0.6);
    save(&g, "07-enerji-dalgasi")?;
    // Turu bitir
    while !matches!(g.state, game::State::RoundEnd { .. }) {
        if g.state == game::State::Fighting && g.exchange == game::Exchange::Asking {
            if let Some(i) = g.correct_index(0) {
                g.answer(0, i);
            }
        }
        g.update(1.0 / 60.0);
    }
    step(&mut g, 1.0);
    save(&g, "08-tur-sonu")?;
    while !matches!(g.state, game::State::MatchOver { .. }) {
        if g.state == game::State::Fighting && g.exchange == game::Exchange::Asking {
            let p = if fastrand::u8(0..4) == 0 { 1 } else { 0 };
            let i = if fastrand::u8(0..5) == 0 { g.wrong_index(p) } else { g.correct_index(p) };
            if let Some(i) = i {
                g.answer(p, i);
            }
        }
        g.update(1.0 / 60.0);
    }
    step(&mut g, 2.0);
    save(&g, "09-mac-sonu")?;
    Ok(())
}

/// Geometrik dövüşçüyü her pozda 1024×1024 yeşil zemine çizip PNG kaydeder.
fn sample_sprites(dir: &str) -> Result<(), String> {
    use combat::{AttackKind, Fighter, Pose};
    let out = format!("{dir}/oyuncu1");
    std::fs::create_dir_all(&out).map_err(|e| e.to_string())?;
    let mut c = Canvas::new(1024, 1024, TextEngine::load()?);
    let poses = [
        (Pose::Idle, 0.0),
        (Pose::WindUp(AttackKind::QuickPunch), 0.3),
        (Pose::Attack(AttackKind::HeavyKick), 0.25),
        (Pose::Attack(AttackKind::QuickPunch), 0.25),
        (Pose::Block, 0.0),
        (Pose::Hit, 0.1),
        (Pose::Stunned, 0.0),
        (Pose::Special, 0.4),
        (Pose::Victory, 0.0),
        (Pose::Ko, 0.0),
    ];
    for (pose, t) in poses {
        let mut f = Fighter::new();
        f.set_pose(pose, 0.0);
        f.pose_t = t;
        c.clear(render::hex(0x00FF00));
        // Yıldız/kalkan gibi efektler oyunda üstüne ayrıca çizilir; burada
        // yalnız gövde olsun diye bekleme anında (time = 0) çizilir.
        render::draw_fighter(&mut c, &f, 0, 430.0, 960.0, 700.0, 1.0, 0.0, 0.0);
        let path = format!("{out}/{}.png", sprite::pose_file(pose));
        c.save_png(&path)?;
        println!("{path}");
    }
    Ok(())
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.iter().any(|a| a == "--anons-listesi") {
        // tools/anons_uret.py için: "<dosya>\t<metin>"
        for (text, file) in sound::PHRASES {
            println!("{file}\t{text}");
        }
        return;
    }
    if let Some(i) = args.iter().position(|a| a == "--deneme-karakter") {
        let dir = args.get(i + 1).map(String::as_str).unwrap_or("cto-deneme-karakter");
        if let Err(e) = sample_sprites(dir) {
            eprintln!("cto: {e}");
            std::process::exit(1);
        }
        return;
    }
    if let Some(i) = args.iter().position(|a| a == "--onizleme") {
        let dir = args.get(i + 1).map(String::as_str).unwrap_or("cto-onizleme");
        if let Err(e) = preview(dir) {
            eprintln!("cto: {e}");
            std::process::exit(1);
        }
        return;
    }

    let text = match TextEngine::load() {
        Ok(t) => t,
        Err(e) => {
            eprintln!("cto: {e}");
            std::process::exit(1);
        }
    };
    let event_loop = EventLoop::new().expect("olay döngüsü");
    let now = Instant::now();
    let mut canvas = Canvas::new(1920, 1080, text);
    canvas.sprites = sprite::load_all();
    let sound_on = !mute_file().is_some_and(|f| f.exists());
    let audio = if std::env::var_os("CTO_SESSIZ").is_some() { None } else { sound::Audio::open() };
    let mut game = Game::new(Layout::new(1920.0, 1080.0), seed());
    game.sound_on = sound_on;
    let mut app = App {
        audio,
        was_menu: true,
        sound_on,
        gfx: None,
        canvas,
        game,
        router: TouchRouter::new(1920.0),
        factor: 1,
        size: (1920, 1080),
        cursor: PhysicalPosition::new(0.0, 0.0),
        last: now,
        next_frame: now,
        stats: std::env::var_os("CTO_OLCUM").map(|_| (now, 0, Duration::ZERO, Duration::ZERO)),
    };
    if let Err(e) = event_loop.run_app(&mut app) {
        eprintln!("cto: {e}");
    }
}
