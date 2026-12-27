//! Öğrenci Modu ve öğretmen giriş PIN'i — compositor tarafı (mantık:
//! [`crate::student`]).
//!
//! * **Öğrenci Modu** yalnız Turan giriş ekranındaki "Öğrenci Modu"
//!   düğmesiyle açılır: bacak-display-manager oturumu parolasız başlatır ve
//!   `BACAK_OGRENCI_BASLAT=1` koyar. O oturum baştan sona öğrenci modundadır:
//!   rıhtım ve uygulama menüsü yalnız politikadaki uygulamaları gösterir, her
//!   başlatma `bwrap` içindedir ([`BacakState::student_launch`]). Yeni pencere
//!   açan istemci ([`BacakState::student_gate_window`]): korumalı alandaysa ve
//!   programı izinliyse açılır; korumalı alanda izinsiz bir programsa penceresi
//!   mühürlenip süreci öldürülür; korumalı alanın dışındaysa (oturumla başlayan
//!   arka plan uygulamaları) mühürlenir ([`crate::wm::WindowManager::seal`]).
//!   Denetim Merkezi'nde yalnız görünüm/ses ayarları ve **Çıkış** vardır:
//!   PIN sormadan oturumu kapatır, Turan'a dönülür. Terminal hareketi ve
//!   PrintScreen çalışmaz, bildirimler gösterilmez.
//! * **Giriş PIN'i** (öğretmen oturumunda Masaüstü Ayarları → Güvenlik → "Giriş PIN'i"):
//!   dokunmatik rakam ekranında iki kez girilir, özeti
//!   `~/.config/bacak/giris-pin` dosyasına yazılır. Turan'da öğretmen bu PIN
//!   ile (ya da Bacak Onay QR'ı ile) parolasız girer; doğrulama ve yanlış
//!   denemede bekleme daemon'dadır.

use std::collections::HashSet;
use std::path::PathBuf;

use smithay::backend::renderer::element::memory::MemoryRenderBuffer;
use smithay::backend::renderer::gles::GlesRenderer;
use smithay::backend::renderer::Color32F;

use super::{Plugin, PluginCtx};
use crate::dil::tr;
use crate::render::BacakElements;
use crate::state::BacakState;
use crate::student::{self, PinRecord, Policy, SandboxEnv};
use crate::wm::{OutputId, Rect, WindowId};

pub type Label = Option<(MemoryRenderBuffer, usize, usize)>;

/// Öğrenci kipinin compositor durumu (`BacakState::student`).
#[derive(Default)]
pub struct StudentState {
    pub active: bool,
    pub policy: Policy,
    /// İzinli ve kurulu uygulamalar (politika sırası) — uygulama menüsü.
    pub apps: Vec<String>,
    /// Rıhtımdakiler: `apps` içinden oyun olmayanlar (oyunlar yalnız menüde).
    pub dock: Vec<String>,
    /// Başlatılan `bwrap` süreçleri (korumalı alanların kökleri).
    pub roots: HashSet<u32>,
    /// Pencere açabilen izinli programlar (gerçek yollar).
    pub allowed_exes: HashSet<PathBuf>,
    pub pad: Option<Pad>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PadMode {
    /// İlk kullanım: yeni PIN.
    NewPin,
    /// Yeni PIN'in tekrarı.
    ConfirmPin,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PadKey {
    Digit(u8),
    Back,
    Ok,
    Cancel,
}

/// Yeni pencere için karar.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    Allow,
    /// Öğretmen penceresi: mod kapanana dek gizli.
    Seal,
    /// Korumalı alanda izinsiz program: pencere gizli, süreç öldürülür.
    Kill,
}

/// PIN ekranı.
pub struct Pad {
    pub output: OutputId,
    pub mode: PadMode,
    pub entered: String,
    pub first: Option<String>,
    pub message: String,
    pub error: bool,
    pub layout: PadLayout,
    pub title: Label,
    pub msg: Label,
    pub keys: Vec<Label>,
}

/// PIN ekranının yerleşimi (mantıksal piksel).
#[derive(Clone, Debug, PartialEq)]
pub struct PadLayout {
    pub screen: Rect,
    pub panel: Rect,
    pub title_y: f32,
    pub msg_y: f32,
    pub dots: Rect,
    pub keys: Vec<(Rect, PadKey)>,
    pub zoom: f32,
}

/// Ekranın ortasında; 1080 px yüksekliğe göre tasarlanıp ekrana ölçeklenir.
/// Düğmeler parmakla rahat basılacak boyuttadır (en az 120×92).
pub fn pad_layout(screen: Rect) -> PadLayout {
    const KW: f32 = 128.0;
    const KH: f32 = 96.0;
    const GAP: f32 = 14.0;
    const PAD: f32 = 28.0;
    const TITLE: f32 = 46.0;
    const MSG: f32 = 40.0;
    const DOTS: f32 = 54.0;
    const CANCEL: f32 = 76.0;
    let w = 3.0 * KW + 2.0 * GAP + 2.0 * PAD;
    let h = PAD + TITLE + MSG + DOTS + GAP + 4.0 * KH + 3.0 * GAP + GAP + CANCEL + PAD;
    let zoom = (screen.h / 1080.0).clamp(1.0, 2.5).min((screen.h - 40.0) / h).min((screen.w - 40.0) / w).max(0.4);
    let z = |v: f32| v * zoom;
    let (w, h) = (z(w), z(h));
    let panel = Rect::new(screen.x + (screen.w - w) / 2.0, screen.y + (screen.h - h) / 2.0, w, h);
    let x0 = panel.x + z(PAD);
    let inner = w - 2.0 * z(PAD);
    let title_y = panel.y + z(PAD);
    let msg_y = title_y + z(TITLE);
    let dots = Rect::new(x0, msg_y + z(MSG), inner, z(DOTS));
    let mut y = dots.y + dots.h + z(GAP);
    let order = [
        [PadKey::Digit(1), PadKey::Digit(2), PadKey::Digit(3)],
        [PadKey::Digit(4), PadKey::Digit(5), PadKey::Digit(6)],
        [PadKey::Digit(7), PadKey::Digit(8), PadKey::Digit(9)],
        [PadKey::Back, PadKey::Digit(0), PadKey::Ok],
    ];
    let mut keys = Vec::new();
    for row in order {
        for (c, k) in row.into_iter().enumerate() {
            keys.push((Rect::new(x0 + c as f32 * z(KW + GAP), y, z(KW), z(KH)), k));
        }
        y += z(KH + GAP);
    }
    keys.push((Rect::new(x0, y, inner, z(CANCEL)), PadKey::Cancel));
    PadLayout { screen, panel, title_y, msg_y, dots, keys, zoom }
}

fn key_text(k: PadKey) -> String {
    match k {
        PadKey::Digit(d) => d.to_string(),
        PadKey::Back => tr("Sil").into(),
        PadKey::Ok => tr("Tamam").into(),
        PadKey::Cancel => tr("İptal").into(),
    }
}

fn title_text(m: PadMode) -> &'static str {
    match m {
        PadMode::NewPin => tr("Giriş PIN'i belirleyin"),
        PadMode::ConfirmPin => tr("PIN'i yeniden girin"),
    }
}

fn default_message(m: PadMode) -> &'static str {
    match m {
        PadMode::NewPin => tr("6–8 rakam. Turan giriş ekranında parola yerine kullanılır."),
        PadMode::ConfirmPin => tr("Aynı PIN'i bir kez daha girin."),
    }
}

/// Fiziksel klavyedeki tuş (keysym) → PIN ekranı tuşu.
pub fn key_for_keysym(raw: u32) -> Option<PadKey> {
    match raw {
        0x30..=0x39 => Some(PadKey::Digit((raw - 0x30) as u8)),
        0xffb0..=0xffb9 => Some(PadKey::Digit((raw - 0xffb0) as u8)),
        0xff08 | 0xffff => Some(PadKey::Back),
        0xff0d | 0xff8d => Some(PadKey::Ok),
        0xff1b => Some(PadKey::Cancel),
        _ => None,
    }
}

fn kill(pid: u32) {
    // SAFETY: kill(2) yalnız sinyal gönderir.
    unsafe {
        libc::kill(pid as libc::pid_t, libc::SIGKILL);
    }
}

impl BacakState {
    // ───────────────────────── giriş PIN'i / öğrenci oturumu ─────────────────────────

    /// Masaüstü Ayarları → "Giriş PIN'i" (öğretmen oturumunda): PIN belirle/değiştir.
    pub fn student_pin_setup(&mut self, out: OutputId) {
        if self.student.active {
            return; // öğrenci oturumunda PIN değiştirilemez
        }
        self.close_control_center();
        self.student_open_pad(out, PadMode::NewPin);
    }

    /// Politikayı yükler, izinli programları çözer (giriş ve açılışta).
    fn student_load_policy(&mut self) {
        let policy = Policy::load();
        let mut apps = Vec::new();
        let mut dock = Vec::new();
        let mut exes = HashSet::new();
        for app in &policy.apps {
            if let Some(argv) = crate::icons::resolve_gui_exec(app) {
                if let Some(p) = argv.first().and_then(|p| student::resolve_program(p)) {
                    exes.insert(p);
                    apps.push(app.clone());
                    if !crate::icons::is_game(app) {
                        dock.push(app.clone());
                    }
                }
            }
        }
        for e in &policy.extra_executables {
            if let Ok(p) = std::fs::canonicalize(e) {
                exes.insert(p);
            }
        }
        tracing::info!(uygulama = apps.len(), rihtim = dock.len(), program = exes.len(), "öğrenci politikası yüklendi");
        self.student.policy = policy;
        self.student.apps = apps;
        self.student.dock = dock;
        self.student.allowed_exes = exes;
    }

    /// Açılışta: oturum Turan'ın "Öğrenci Modu" düğmesiyle (parolasız)
    /// açıldıysa (`BACAK_OGRENCI_BASLAT=1`, bacak-display-manager koyar)
    /// bütün oturum öğrenci modundadır. Çıkış = oturumu kapatmak.
    pub fn student_restore_at_startup(&mut self) {
        if std::env::var_os(student::START_ENV).is_some_and(|v| v == "1") {
            self.student_load_policy();
            self.student.active = true;
            self.wm.seal_all();
            tracing::info!("oturum Turan'dan öğrenci modunda açıldı");
            start_wifi_guard(self.student.policy.clone());
        } else {
            // Önceki öğrenci oturumu Çıkış'a uğramadan bittiyse kopardığı
            // kablosuz bağlantıyı geri bırak.
            student_wifi_release(true);
        }
    }

    fn close_all_overlays_for_student(&mut self) {
        self.dock_close_menu();
        self.drop_apps_menu();
        self.close_control_center();
        self.close_overview();
        self.close_selection_menu();
        self.close_text_panel();
        self.wifi_panel = None;
        self.audio_panel = None;
        self.mic_panel = None;
        self.uzakel_panel = None;
        self.remote_desktop_panel = None;
    }

    // ───────────────────────── başlatma ─────────────────────────

    /// Öğrenci modunda uygulama başlatma: yalnız politikadakiler, `bwrap` içinde.
    pub fn student_launch(&mut self, app_id: &str) -> bool {
        let out = self.pointer_output().or_else(|| self.wm.primary_output());
        if !self.student.policy.allows_app(app_id) {
            if let Some(out) = out {
                self.show_toast(out, tr("Öğrenci Modu"), tr("Bu uygulama öğrenci modunda kapalı."));
            }
            return false;
        }
        let Some(argv) = crate::icons::resolve_gui_exec(app_id) else {
            tracing::warn!(app_id, "izinli uygulamanın .desktop Exec'i yok");
            return false;
        };
        let Some(env) = SandboxEnv::from_env(&self.student.policy) else {
            tracing::error!("korumalı alan kurulamadı: XDG_RUNTIME_DIR/WAYLAND_DISPLAY yok");
            return false;
        };
        student::prune_dead(&mut self.student.roots);
        match crate::launcher::spawn_detached_pid(&student::bwrap_argv(&argv, &env)) {
            Some(pid) => {
                self.student.roots.insert(pid);
                tracing::info!(app_id, pid, "öğrenci uygulaması korumalı alanda başlatıldı");
                true
            }
            None => {
                if let Some(out) = out {
                    self.show_toast(out, tr("Öğrenci Modu"), tr("Uygulama başlatılamadı (bwrap kurulu mu?)."));
                }
                false
            }
        }
    }

    // ───────────────────────── pencere kapısı ─────────────────────────

    pub fn student_verdict(&self, pid: Option<u32>) -> Verdict {
        if !self.student.active {
            return Verdict::Allow;
        }
        let Some(pid) = pid else { return Verdict::Seal };
        if !student::in_sandbox(pid, &self.student.roots) {
            return Verdict::Seal;
        }
        let exe = student::exe_of(pid).and_then(|e| std::fs::canonicalize(&e).ok().or(Some(e)));
        match exe {
            Some(e) if self.student.allowed_exes.contains(&e) => Verdict::Allow,
            _ => Verdict::Kill,
        }
    }

    /// Pencereyi mühürler ve odağı geri verir: `wm.open` yeni pencereyi
    /// odaklamıştı; mühürlenince odak kimsede kalmaz, öğrencinin penceresi
    /// odaksız (yarı saydam) çizilir ve klavye girdisi kaybolurdu.
    pub fn student_seal_window(&mut self, id: WindowId) -> bool {
        let ws = self.wm.get(id).map(|w| w.workspace).ok();
        let new = self.wm.seal(id);
        if let Some(ws) = ws {
            self.auto_focus_workspace(ws);
        }
        new
    }

    /// Yeni pencere: karar uygulanır. Pencere mühürlendiyse `true`.
    pub fn student_gate_window(&mut self, id: WindowId, pid: Option<u32>) -> bool {
        match self.student_verdict(pid) {
            Verdict::Allow => false,
            Verdict::Seal => {
                self.student_seal_window(id);
                tracing::info!(window = id, ?pid, "öğrenci modu: korumalı alan dışı pencere mühürlendi");
                true
            }
            Verdict::Kill => {
                self.student_seal_window(id);
                let exe = pid.and_then(student::exe_of);
                if let Some(p) = pid {
                    kill(p);
                }
                tracing::warn!(window = id, ?pid, ?exe, "öğrenci modu: izinsiz program kapatıldı");
                if let Some(out) = self.pointer_output().or_else(|| self.wm.primary_output()) {
                    self.show_toast(out, tr("Öğrenci Modu"), tr("İzin verilmeyen bir pencere kapatıldı."));
                }
                true
            }
        }
    }

    /// Öğrenci modunda katman yüzeyi (panel, kaplama) yalnız korumalı alan
    /// dışından açılabilir.
    pub fn student_blocks_layer(&self, pid: Option<u32>) -> bool {
        self.student.active && pid.is_none_or(|p| student::in_sandbox(p, &self.student.roots))
    }

    // ───────────────────────── PIN ekranı ─────────────────────────

    pub fn student_open_pad(&mut self, out: OutputId, mode: PadMode) {
        self.close_all_overlays_for_student();
        let screen = self.wm.output(out).map(|o| o.bounds).unwrap_or(Rect::new(0.0, 0.0, 1920.0, 1080.0));
        self.student.pad = Some(Pad {
            output: out,
            mode,
            entered: String::new(),
            first: None,
            message: default_message(mode).into(),
            error: false,
            layout: pad_layout(screen),
            title: None,
            msg: None,
            keys: Vec::new(),
        });
        self.student_rebuild_pad();
    }

    fn student_rebuild_pad(&mut self) {
        let text = self.text.as_ref();
        let Some(pad) = self.student.pad.as_mut() else { return };
        let z = pad.layout.zoom;
        let inner = (pad.layout.panel.w - z * 56.0).max(1.0) as usize;
        const INK: [u8; 3] = [236, 240, 248];
        const SUB: [u8; 3] = [178, 188, 206];
        const ERR: [u8; 3] = [255, 138, 128];
        pad.title = crate::state::cc_rasterize(text, title_text(pad.mode), z * 24.0, INK, inner);
        pad.msg = crate::state::cc_rasterize(text, &pad.message, z * 16.0, if pad.error { ERR } else { SUB }, inner);
        pad.keys = pad
            .layout
            .keys
            .iter()
            .map(|(r, k)| {
                let px = if matches!(k, PadKey::Digit(_)) { 38.0 } else { 24.0 };
                crate::state::cc_rasterize(text, &key_text(*k), z * px, INK, (r.w - 8.0).max(1.0) as usize)
            })
            .collect();
    }

    fn student_set_message(&mut self, msg: impl Into<String>, error: bool) {
        if let Some(p) = self.student.pad.as_mut() {
            p.message = msg.into();
            p.error = error;
        }
        self.student_rebuild_pad();
    }

    /// PIN ekranı açıkken her basış ekranındır (kalıcı pencere).
    pub fn student_pad_press(&mut self, x: f32, y: f32) -> bool {
        let Some(pad) = self.student.pad.as_ref() else { return false };
        if let Some(&(_, k)) = pad.layout.keys.iter().find(|(r, _)| r.contains(x, y)) {
            self.student_pad_key(k);
        }
        true
    }

    pub fn student_pad_key(&mut self, key: PadKey) {
        let Some(pad) = self.student.pad.as_mut() else { return };
        let out = pad.output;
        match key {
            PadKey::Digit(d) => {
                if pad.entered.len() < student::PIN_MAX {
                    pad.entered.push((b'0' + d) as char);
                }
                if pad.error {
                    pad.error = false;
                    pad.message = default_message(pad.mode).into();
                    self.student_rebuild_pad();
                }
            }
            PadKey::Back => {
                pad.entered.pop();
            }
            PadKey::Cancel => {
                self.student.pad = None;
            }
            PadKey::Ok => match pad.mode {
                PadMode::NewPin => {
                    if student::valid_pin(&pad.entered) {
                        pad.first = Some(std::mem::take(&mut pad.entered));
                        pad.mode = PadMode::ConfirmPin;
                        pad.message = default_message(PadMode::ConfirmPin).into();
                        pad.error = false;
                        self.student_rebuild_pad();
                    } else {
                        pad.entered.clear();
                        self.student_set_message(tr("PIN 6 ile 8 rakam arasında olmalı."), true);
                    }
                }
                PadMode::ConfirmPin => {
                    if pad.first.as_deref() == Some(pad.entered.as_str()) {
                        let rec = PinRecord::new(&pad.entered, student::random_salt());
                        match student::save_pin(&rec) {
                            Ok(()) => {
                                self.student.pad = None;
                                tracing::info!("giriş PIN'i kaydedildi");
                                self.show_toast(out, tr("Giriş PIN'i kaydedildi"), tr("Turan giriş ekranında \"PIN ile Giriş\" ile kullanabilirsiniz."));
                            }
                            Err(e) => {
                                tracing::error!(error = %e, "öğrenci PIN'i kaydedilemedi");
                                self.student_set_message(tr("PIN kaydedilemedi."), true);
                            }
                        }
                    } else {
                        pad.entered.clear();
                        pad.first = None;
                        pad.mode = PadMode::NewPin;
                        self.student_set_message(tr("PIN'ler aynı değil, baştan girin."), true);
                    }
                }
            },
        }
    }

}

pub struct StudentPlugin;

impl Plugin for StudentPlugin {
    fn id(&self) -> &'static str {
        "student"
    }

    fn z(&self) -> i32 {
        200
    }

    fn input_z(&self) -> i32 {
        200
    }

    fn on_pointer_press(&self, ctx: &mut PluginCtx, gx: f64, gy: f64) -> bool {
        ctx.state().student_pad_press(gx as f32, gy as f32)
    }

    fn on_touch_press(&self, ctx: &mut PluginCtx, tx: f32, ty: f32, _slot: i32) -> bool {
        ctx.state().student_pad_press(tx, ty)
    }

    fn render(
        &self,
        state: &BacakState,
        renderer: &mut GlesRenderer,
        output: OutputId,
        scale: i32,
        off_x: i32,
        off_y: i32,
        out: &mut Vec<BacakElements>,
    ) {
        let Some(p) = state.student.pad.as_ref() else { return };
        if p.output != output {
            return;
        }
        use crate::render::{cc_blit_label, cc_card};
        let l = &p.layout;
        let z = l.zoom;
        let center = |lbl: &Label, r: Rect| {
            let (w, h) = lbl.as_ref().map(|(_, w, h)| (*w as f32, *h as f32)).unwrap_or((0.0, 0.0));
            (r.x + (r.w - w) / 2.0, r.y + (r.h - h) / 2.0)
        };
        // öne çizilen önce (bkz. render_uzakel_panel)
        let (tx, ty) = center(&p.title, Rect::new(l.panel.x, l.title_y, l.panel.w, z * 40.0));
        cc_blit_label(out, renderer, &p.title, tx, ty, scale, off_x, off_y);
        let (mx, my) = center(&p.msg, Rect::new(l.panel.x, l.msg_y, l.panel.w, z * 34.0));
        cc_blit_label(out, renderer, &p.msg, mx, my, scale, off_x, off_y);
        for ((r, _), lbl) in l.keys.iter().zip(&p.keys) {
            let (kx, ky) = center(lbl, *r);
            cc_blit_label(out, renderer, lbl, kx, ky, scale, off_x, off_y);
        }
        // girilen rakamlar: dolu noktalar, en az 4 yuva
        let n = p.entered.len();
        let slots = n.max(student::PIN_MIN);
        let (d, gap) = (z * 22.0, z * 18.0);
        let total = slots as f32 * d + (slots - 1) as f32 * gap;
        let x0 = l.dots.x + (l.dots.w - total) / 2.0;
        let cy = l.dots.y + (l.dots.h - d) / 2.0;
        for i in 0..slots {
            let r = Rect::new(x0 + i as f32 * (d + gap), cy, d, d);
            let col = if i < n { Color32F::new(0.93, 0.95, 0.98, 1.0) } else { Color32F::new(1.0, 1.0, 1.0, 0.16) };
            cc_card(out, renderer, r, col, d / 2.0, scale, off_x, off_y);
        }
        for (r, k) in &l.keys {
            let col = match k {
                PadKey::Ok => Color32F::new(0.13, 0.62, 0.36, 0.95),
                PadKey::Cancel => Color32F::new(0.80, 0.25, 0.25, 0.60),
                PadKey::Back => Color32F::new(1.0, 1.0, 1.0, 0.10),
                PadKey::Digit(_) => Color32F::new(1.0, 1.0, 1.0, 0.16),
            };
            cc_card(out, renderer, *r, col, z * 16.0, scale, off_x, off_y);
        }
        cc_card(out, renderer, l.panel, Color32F::new(0.05, 0.08, 0.13, 0.97), z * 26.0, scale, off_x, off_y);
        // arkadaki her şeyi karart
        cc_card(out, renderer, l.screen, Color32F::new(0.0, 0.0, 0.0, 0.55), 0.0, scale, off_x, off_y);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pin_ekrani_ekrana_sigar_ve_dugmeler_buyuk() {
        for (w, h) in [(1920.0, 1080.0), (3840.0, 2160.0), (1280.0, 800.0), (1024.0, 600.0)] {
            let l = pad_layout(Rect::new(0.0, 0.0, w, h));
            assert!(l.panel.x >= 0.0 && l.panel.y >= 0.0 && l.panel.x + l.panel.w <= w && l.panel.y + l.panel.h <= h, "{w}×{h}");
            assert_eq!(l.keys.len(), 13);
            for (r, _) in &l.keys {
                assert!(r.x >= l.panel.x && r.x + r.w <= l.panel.x + l.panel.w + 0.5);
                assert!(r.y + r.h <= l.panel.y + l.panel.h + 0.5);
            }
            // çakışmayan düğmeler
            for (i, (a, _)) in l.keys.iter().enumerate() {
                for (b, _) in &l.keys[i + 1..] {
                    let overlap = a.x < b.x + b.w && b.x < a.x + a.w && a.y < b.y + b.h && b.y < a.y + a.h;
                    assert!(!overlap, "{w}×{h}");
                }
            }
            if h >= 1080.0 {
                let (r, _) = l.keys[0];
                assert!(r.w >= 120.0 && r.h >= 90.0, "parmak için büyük: {r:?}");
            }
        }
    }

    #[test]
    fn klavye_tuslari() {
        assert_eq!(key_for_keysym(0x35), Some(PadKey::Digit(5)));
        assert_eq!(key_for_keysym(0xffb7), Some(PadKey::Digit(7)));
        assert_eq!(key_for_keysym(0xff08), Some(PadKey::Back));
        assert_eq!(key_for_keysym(0xff0d), Some(PadKey::Ok));
        assert_eq!(key_for_keysym(0xff1b), Some(PadKey::Cancel));
        assert_eq!(key_for_keysym(0x61), None);
    }
}

// ───────────────────────── kablosuz ağ bekçisi ─────────────────────────

/// Öğrenci oturumu boyunca yalnız politikadaki kablosuz ağlara
/// (`wifi_networks`, varsayılan FATİH) bağlı kalınmasını sağlar: 5 sn'de bir
/// bakar, izinsiz ağı koparır, kayıtlı izinli ağ görünüyorsa (en çok dakikada
/// bir) ona bağlanır. Öğrenci Denetim Merkezi'nde Wi-Fi ayarı göremez;
/// öğretmen FATİH ağını kendi oturumunda bir kez kaydetmiş olmalıdır.
fn start_wifi_guard(policy: Policy) {
    if policy.wifi_networks.is_empty() {
        return;
    }
    tracing::info!(aglar = ?policy.wifi_networks, "öğrenci modu: yalnız izinli kablosuz ağlar");
    let spawned = std::thread::Builder::new().name("ogrenci-wifi".into()).spawn(move || {
        use crate::controls::{student_wifi_tick, WifiGuard};
        let allowed = |ssid: &str| policy.allows_wifi(ssid);
        let mut last_try: Option<std::time::Instant> = None;
        let mut last = None;
        loop {
            let try_connect = last_try.is_none_or(|t| t.elapsed() >= std::time::Duration::from_secs(60));
            let r = student_wifi_tick(&allowed, try_connect);
            match &r {
                WifiGuard::Disconnected(ssid) => {
                    tracing::warn!(ssid, "öğrenci modu: izinsiz kablosuz ağdan koparıldı");
                    mark_wifi_taken();
                }
                WifiGuard::Connected(ssid, ok) => {
                    last_try = Some(std::time::Instant::now());
                    tracing::info!(ssid, ok, "öğrenci modu: izinli kablosuz ağa bağlanma");
                    mark_wifi_taken();
                }
                WifiGuard::Unmanaged if last.as_ref() != Some(&r) => {
                    tracing::warn!("öğrenci modu: kablosuz aygıt NetworkManager'da değil; ağ kısıtı uygulanamıyor");
                }
                _ => {}
            }
            last = Some(r);
            std::thread::sleep(std::time::Duration::from_secs(5));
        }
    });
    if let Err(e) = spawned {
        tracing::error!(error = %e, "kablosuz ağ bekçisi başlatılamadı");
    }
}

/// Bekçi aygıta dokundu: Çıkış'ta / sonraki öğretmen oturumunda geri bırakılacak.
fn mark_wifi_taken() {
    if let Some(p) = student::wifi_marker_path() {
        if let Some(dir) = p.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let _ = std::fs::write(&p, b"");
    }
}

/// Bekçinin aldığı kablosuz aygıtı NetworkManager'ın kendiliğinden
/// bağlanmasına geri bırakır (işaret varsa). `background`: açılışta
/// compositor'ı bekletmemek için ayrı iş parçacığında.
pub fn student_wifi_release(background: bool) {
    let Some(p) = student::wifi_marker_path() else { return };
    if !p.exists() {
        return;
    }
    let _ = std::fs::remove_file(&p);
    tracing::info!("öğrenci modunun kopardığı kablosuz bağlantı geri bırakılıyor");
    if background {
        let _ = std::thread::Builder::new()
            .name("ogrenci-wifi-birak".into())
            .spawn(crate::controls::wifi_release_to_autoconnect);
    } else {
        crate::controls::wifi_release_to_autoconnect();
    }
}
