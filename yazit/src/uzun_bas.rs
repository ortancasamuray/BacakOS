//! Dokunmatikte uzun basış → bağlam menüsü.
//!
//! Slint masaüstünde uzun basışı tanımaz (yalnız Android'de), bu yüzden winit
//! dokunma olaylarına bakarız: parmak `SURE` boyunca `TOLERANS`tan fazla
//! kıpırdamazsa parmağın altındaki kelime seçilir, parmak kalkınca Office'teki
//! sağ tık menüsünün benzeri açılır. Olaylar Slint'e de iletilir; imleç
//! konumlandırma ve kaydırma olduğu gibi çalışır. Compositor bu uygulamada
//! kendi uzun basış menüsünü göstermez (`owns_long_press`).

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use slint::winit_030::winit::event::{TouchPhase, WindowEvent};
use slint::winit_030::{EventResult, WinitWindowAccessor};
use slint::ComponentHandle;

use crate::Uygulama;

const SURE: Duration = Duration::from_millis(500);
/// Mantıksal piksel.
const TOLERANS: f32 = 12.0;

#[derive(Default)]
struct Basis {
    /// İzlenen parmak ve basış noktası (mantıksal piksel).
    parmak: Option<(u64, f32, f32)>,
    /// Süre doldu: parmak kalkınca menü açılacak.
    doldu: bool,
    saat: slint::Timer,
}

pub fn bagla(ui: &Uygulama) {
    let basis = Rc::new(RefCell::new(Basis::default()));
    let zayif = ui.as_weak();
    ui.window().on_winit_window_event(move |pencere, olay| {
        if let WindowEvent::ScaleFactorChanged { .. } = olay {
            // Ekran ölçeği değişti: metin yeni çözünürlükte yeniden çizilsin.
            let zayif = zayif.clone();
            slint::Timer::single_shot(Duration::from_millis(50), move || {
                if let Some(ui) = zayif.upgrade() {
                    crate::olcegi_denetle(&ui);
                }
            });
            return EventResult::Propagate;
        }
        let WindowEvent::Touch(t) = olay else { return EventResult::Propagate };
        let olcek = pencere.scale_factor();
        let (x, y) = (t.location.x as f32 / olcek, t.location.y as f32 / olcek);
        let mut b = basis.borrow_mut();
        match t.phase {
            TouchPhase::Started => {
                if b.parmak.is_some() {
                    // İkinci parmak: uzun basış değil (kaydırma/yakınlaştırma).
                    b.saat.stop();
                    b.parmak = None;
                    b.doldu = false;
                    return EventResult::Propagate;
                }
                b.parmak = Some((t.id, x, y));
                b.doldu = false;
                let basis2 = Rc::downgrade(&basis);
                let zayif = zayif.clone();
                b.saat.start(slint::TimerMode::SingleShot, SURE, move || {
                    let (Some(basis), Some(ui)) = (basis2.upgrade(), zayif.upgrade()) else { return };
                    let mut b = basis.borrow_mut();
                    if b.parmak.is_some() {
                        b.doldu = true;
                        drop(b);
                        // Kelime şimdi seçilsin (geri bildirim); menü parmak kalkınca.
                        ui.invoke_kelime_sec();
                    }
                });
            }
            TouchPhase::Moved => {
                if let Some((id, x0, y0)) = b.parmak {
                    // Süre dolduktan sonra kıpırtı seçimi daraltmasın, sayfa kaymasın.
                    if id == t.id && b.doldu {
                        return EventResult::PreventDefault;
                    }
                    if id == t.id && !b.doldu && ((x - x0).powi(2) + (y - y0).powi(2)).sqrt() > TOLERANS {
                        b.saat.stop();
                        b.parmak = None;
                    }
                }
            }
            TouchPhase::Ended | TouchPhase::Cancelled => {
                if b.parmak.is_some_and(|(id, ..)| id == t.id) {
                    b.saat.stop();
                    b.parmak = None;
                    let ac = std::mem::take(&mut b.doldu) && t.phase == TouchPhase::Ended;
                    if ac {
                        // Bırakma olayı önce Slint'e ulaşsın (TextInput basılı
                        // durumdan çıksın), menü sonra açılsın.
                        let zayif = zayif.clone();
                        slint::Timer::single_shot(Duration::ZERO, move || {
                            if let Some(ui) = zayif.upgrade() {
                                ui.invoke_baglam_menu_ac(x, y, true);
                            }
                        });
                    }
                }
            }
        }
        EventResult::Propagate
    });
}
