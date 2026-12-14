//! Pizza / İksir Ustası: dokunmatik tahtalar için iki kişilik bölünmüş ekran
//! kesirler oyunu.
//!
//! Kullanım:
//!   pizza                       tam ekran
//!   PIZZA_PENCERE=1 pizza       1600×900 pencerede (geliştirme)
//!   pizza --onizleme DİZİN      pencere açmadan örnek kareleri PNG olarak yazar
//!   pizza --anons-listesi       anons metinleri (tools/anons_uret.py için)
//!
//! Fare tek parmak gibi çalışır. Klavye: M ses, T tema (pizza/iksir),
//! S süre (90/120), menüde 1 2 3, Enter tekrar oyna, Esc menü/çıkış, F11 tam ekran.
//!
//! Ses: efektler program içinde üretilir, anonslar hazır kayıtlardan
//! (yoksa espeak-ng). `PIZZA_SESSIZ=1` ses aygıtını hiç açmaz. Menüdeki SES
//! düğmesinin durumu `~/.config/pizza/sessiz` dosyasıyla hatırlanır.

mod canvas;
mod fractions;
mod game;
mod input;
mod orders;
mod render;
mod sound;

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
use orders::Difficulty;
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
    drawn_menu: Option<(bool, render::Theme, u32)>,
    last_draw: Instant,
}

impl App {
    fn resize(&mut self, w: u32, h: u32) {
        let (w, h) = (w.max(1), h.max(1));
        self.size = (w, h);
        let k = (w as f32 / W).min(h as f32 / H);
        self.view = (k, (w as f32 - W * k) / 2.0, (h as f32 - H * k) / 2.0);
        self.router.clear();
        for p in &mut self.game.players {
            p.strokes.clear();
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
            KeyCode::KeyT if g.state == State::Menu => g.toggle_theme(),
            KeyCode::KeyS if g.state == State::Menu => g.toggle_duration(),
            KeyCode::Digit1 if g.state == State::Menu => g.start_match(Difficulty::Kolay),
            KeyCode::Digit2 if g.state == State::Menu => g.start_match(Difficulty::Orta),
            KeyCode::Digit3 if g.state == State::Menu => g.start_match(Difficulty::Usta),
            KeyCode::Enter => {
                if let State::TimeUp { t } = g.state {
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
        let windowed = std::env::var_os("PIZZA_PENCERE").is_some();
        let mut attrs = Window::default_attributes().with_title("Pizza / İksir Ustası");
        #[cfg(target_os = "linux")]
        {
            use winit::platform::wayland::WindowAttributesExtWayland;
            attrs = attrs.with_name("pizza", "pizza");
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
    Some(base.join("pizza").join("sessiz"))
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
    use fractions::{Expr, Frac};
    use input::TouchEvent;
    use orders::Order;
    use render::{tray_layout, Theme};
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let mut canvas = Canvas::new(W as u32, H as u32, TextEngine::load()?);
    let step = |g: &mut Game, secs: f32| {
        let mut t = 0.0;
        while t < secs {
            g.update(1.0 / 60.0);
            t += 1.0 / 60.0;
        }
    };
    let mut save = |g: &Game, name: &str| -> Result<(), String> {
        render::draw(&mut canvas, g);
        let path = format!("{dir}/{name}.png");
        canvas.save_png(&path)?;
        println!("{path}");
        Ok(())
    };
    if std::env::var_os("PIZZA_OLCUM").is_some() {
        let mut c3 = Canvas::new(W as u32, H as u32, TextEngine::load()?);
        for theme in [Theme::Pizza, Theme::Iksir] {
            let mut gm = Game::new(3);
            gm.theme = theme;
            let t0 = Instant::now();
            for _ in 0..60 {
                gm.update(1.0 / 60.0);
                render::draw(&mut c3, &gm);
            }
            eprintln!("{theme:?} menü: {:.2} ms/kare", t0.elapsed().as_secs_f64() * 1000.0 / 60.0);
            for d in Difficulty::ALL {
                gm.start_match(d);
                step(&mut gm, game::COUNTDOWN + 1.0);
                gm.fill_value(0, Frac::new(5, 8));
                gm.fill_value(1, Frac::new(2, 3));
                let t0 = Instant::now();
                for _ in 0..60 {
                    gm.update(1.0 / 60.0);
                    render::draw(&mut c3, &gm);
                }
                eprintln!("{theme:?} {d:?} oyun: {:.2} ms/kare", t0.elapsed().as_secs_f64() * 1000.0 / 60.0);
            }
        }
    }

    let mut g = Game::new(7);
    step(&mut g, 0.3);
    save(&g, "01-menu")?;
    g.start_match(Difficulty::Kolay);
    step(&mut g, 1.4);
    save(&g, "02-geri-sayim")?;
    step(&mut g, game::COUNTDOWN);
    // 1. oyuncu dörde bölüp iki dilim sürüklüyor, 2. oyuncu sekize bölmüş
    g.divide(0, 4);
    let (c0, r0) = tray_layout(0, 1)[0];
    g.touch(TouchEvent::Down { id: 1, player: 0, pos: c0 + v2(r0 * 0.5, -r0 * 0.5) });
    g.touch(TouchEvent::Move { id: 1, pos: c0 + v2(r0 * 0.5, r0 * 0.5) });
    g.fill_value(1, Frac::new(3, 8));
    save(&g, "03-dilimleme")?;
    g.touch(TouchEvent::Up { id: 1 });
    g.debug_solve(0);
    g.serve(0);
    step(&mut g, 0.25);
    let i = g.players[1].order_no;
    g.orders[i] = Order { expr: Expr::single(Frac::new(1, 2)), start_d: 1, locked_d: None };
    g.serve(1);
    step(&mut g, 0.2);
    save(&g, "04-dogru-ve-yanlis-servis")?;
    // seri: 1. oyuncu Usta Şef
    for _ in 0..3 {
        g.debug_solve(0);
        g.serve(0);
        step(&mut g, 0.3);
    }
    step(&mut g, game::LOCK);
    g.divide(1, 6);
    g.fill_value(1, Frac::new(4, 6));
    step(&mut g, 0.6);
    save(&g, "05-usta-sef")?;
    // Orta: sipariş paydası kilitli, tepsi farklı dilimli gelir
    let mut o = Game::new(11);
    o.start_match(Difficulty::Orta);
    step(&mut o, game::COUNTDOWN + 0.1);
    let k = o.order(0).target().with_denominator(o.players[0].d()).map_or(0, |f| f.n);
    o.fill_value(0, Frac::new(k.saturating_sub(1).max(1), o.players[0].d()));
    if let Some(l) = o.order(1).locked_d {
        o.divide(1, l);
    }
    save(&o, "06-orta-denk-kesir")?;
    // İksir teması
    o.theme = Theme::Iksir;
    o.fill_value(1, Frac::new(3, 4));
    step(&mut o, 2.0);
    save(&o, "07-orta-iksir")?;
    // Usta: toplama ve bileşik kesir, iki tepsi
    let mut u = Game::new(21);
    u.start_match(Difficulty::Usta);
    step(&mut u, game::COUNTDOWN + 0.1);
    u.orders[0] = Order { expr: Expr(vec![Frac::new(1, 3), Frac::new(1, 6)]), start_d: 1, locked_d: None };
    u.orders.push(Order { expr: Expr::single(Frac::new(5, 4)), start_d: 1, locked_d: None });
    u.players[1].order_no = 1;
    u.fill_value(0, Frac::new(3, 6));
    u.fill_value(1, Frac::new(5, 4));
    save(&u, "08-usta-pizza")?;
    u.theme = Theme::Iksir;
    save(&u, "09-usta-iksir")?;
    // süre bitti
    let mut f = Game::new(9);
    f.start_match(Difficulty::Kolay);
    step(&mut f, game::COUNTDOWN + 0.1);
    for n in 0..6 {
        f.debug_solve(0);
        f.serve(0);
        if n % 2 == 0 {
            f.debug_solve(1);
            f.serve(1);
        }
    }
    f.fill_value(1, Frac::new(1, 8));
    f.serve(1);
    let rest = f.remaining + 3.0;
    step(&mut f, rest);
    save(&f, "10-sure-bitti")?;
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
        let dir = args.get(i + 1).map(String::as_str).unwrap_or("pizza-onizleme");
        if let Err(e) = preview(dir) {
            eprintln!("pizza: {e}");
            std::process::exit(1);
        }
        return;
    }

    let text = match TextEngine::load() {
        Ok(t) => t,
        Err(e) => {
            eprintln!("pizza: {e}");
            std::process::exit(1);
        }
    };
    let event_loop = EventLoop::new().expect("olay döngüsü");
    let now = Instant::now();
    let sound_on = !mute_file().is_some_and(|f| f.exists());
    let audio = if std::env::var_os("PIZZA_SESSIZ").is_some() { None } else { sound::Audio::open() };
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
        stats: std::env::var_os("PIZZA_OLCUM").map(|_| (now, 0, Duration::ZERO)),
        dirty: true,
        drawn_menu: None,
        last_draw: now,
    };
    if let Err(e) = event_loop.run_app(&mut app) {
        eprintln!("pizza: {e}");
    }
}
