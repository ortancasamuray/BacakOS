//! kargud — Kargu ayrıcalıklı servis süreci (root, systemd).
//!
//! Kullanım: kargud [/etc/kargu/kargu.conf]

use kargu::analiz::{Giris, Hat};
use kargu::ayar::{Ayar, Politika, VARSAYILAN_YOL};
use kargu::izin::Izinler;
use kargu::olay::{Olay, Tur};
use serde_json::json;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::sync::{Arc, RwLock};
use std::time::{Duration, Instant};

static DUR: AtomicBool = AtomicBool::new(false);

extern "C" fn sinyal(_: libc::c_int) {
    DUR.store(true, Ordering::SeqCst);
}

fn baslat<F: FnOnce() + Send + 'static>(ad: &str, f: F) {
    std::thread::Builder::new().name(ad.into()).spawn(f).unwrap_or_else(|e| panic!("{ad}: {e}"));
}

fn main() {
    let yol = std::env::args().nth(1).unwrap_or_else(|| VARSAYILAN_YOL.into());
    let ayar = match Ayar::oku(&yol) {
        Ok(a) => a,
        Err(e) => {
            eprintln!("kargud: ayar hatası: {e}");
            std::process::exit(2);
        }
    };
    let root = unsafe { libc::geteuid() } == 0;
    if !root {
        eprintln!("kargud: UYARI root değil — süreç/cihaz/fanotify izleme ve başka kullanıcıların port eşlemesi çalışmaz");
    }
    let _ = std::fs::create_dir_all(&ayar.durum_dizini);
    let _ = std::fs::write("/proc/self/oom_score_adj", "-900");
    unsafe {
        libc::signal(libc::SIGTERM, sinyal as *const () as libc::sighandler_t);
        libc::signal(libc::SIGINT, sinyal as *const () as libc::sighandler_t);
        libc::signal(libc::SIGPIPE, libc::SIG_IGN);
    }

    let tohum = kargu::cihaz::izin_listesini_tohumla(&ayar.izin_dosyasi);
    if tohum > 0 {
        eprintln!("kargud: izin listesine takılı {tohum} cihaz eklendi");
    }
    let izinler = Arc::new(RwLock::new(Izinler::oku(&ayar.izin_dosyasi)));
    let paylasim = kargu::ipc::Paylasim::yeni(ayar.clone(), &yol, izinler.clone());

    let (giris_tx, giris_rx) = mpsc::channel::<Giris>();
    let (olay_tx, olay_rx) = mpsc::channel::<Olay>();
    {
        let g = giris_tx.clone();
        baslat("aktarici", move || {
            for o in olay_rx {
                if g.send(Giris::Olay(o)).is_err() {
                    break;
                }
            }
        });
    }
    let mut hat = Hat::yeni(ayar.clone(), paylasim.clone(), giris_tx.clone());
    paylasim.giris_bagla(giris_tx.clone());

    if let Err(e) = kargu::ipc::sunucu_baslat(paylasim.clone()) {
        eprintln!("kargud: IPC soketi açılamadı ({}): {e}", ayar.soket);
    }

    // USB engelle: yeni cihazlar yetkisiz gelsin.
    let usb_eski = if ayar.usb_politika == Politika::Engelle && root {
        kargu::cihaz::varsayilan_yetkiyi_kapat()
    } else {
        Vec::new()
    };

    {
        let ag = kargu::ag::AgIzleyici::yeni(&ayar, olay_tx.clone(), izinler.clone());
        baslat("ag", move || ag.calis());
        let c = kargu::cihaz::CihazIzleyici::yeni(olay_tx.clone(), izinler.clone(), ayar.usb_politika);
        baslat("cihaz", move || c.calis());
        let s = kargu::surec::SurecIzleyici::yeni(
            olay_tx.clone(),
            izinler.clone(),
            ayar.calistirma_politikasi == Politika::Engelle,
        );
        baslat("surec", move || s.calis());
        let d = kargu::dosya::DosyaIzleyici::yeni(olay_tx.clone(), ayar.izlenen_dizinler.clone());
        baslat("dosya", move || d.calis());
        let h = kargu::sertlik::SertlikIzleyici::yeni(olay_tx.clone());
        baslat("sertlik", move || h.calis());
        if ayar.calistirma_politikasi == Politika::Engelle {
            let f = kargu::fanotify::CalistirmaDenetcisi::yeni(olay_tx.clone(), izinler.clone());
            baslat("fanotify", move || f.calis());
        }
    }
    let _ = olay_tx.send(Olay::yeni(
        Tur::KalkanDurumu,
        "baslangic",
        format!(
            "Kargu {} başladı (USB: {}, çalıştırma: {}, YZ: {})",
            env!("CARGO_PKG_VERSION"),
            ayar.usb_politika.ad(),
            ayar.calistirma_politikasi.ad(),
            if ayar.yz_etkin { ayar.yz_model.as_str() } else { "kapalı" }
        ),
        json!({"root": root, "izinli_cihaz": izinler.read().map(|i| i.cihaz.len()).unwrap_or(0)}),
    ));
    eprintln!("kargud: hazır — soket {}", ayar.soket);

    let mut son_ozet = Instant::now();
    loop {
        match giris_rx.recv_timeout(Duration::from_millis(500)) {
            Ok(g) => hat.isle(g),
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
        }
        if son_ozet.elapsed() >= Duration::from_secs(10) {
            hat.ozet();
            son_ozet = Instant::now();
        }
        if DUR.load(Ordering::SeqCst) || kargu::YENIDEN_BASLAT.load(Ordering::SeqCst) {
            break;
        }
    }
    // Düzgün kapanış: USB varsayılanı geri (fail-safe), soket silinir. Ayar
    // değişikliği yüzünden kendimiz yeniden başlıyorsak ve yeni ayar da engelle
    // ise geri yüklenmez: aradaki ~1 sn'de takılan cihaz yetkili gelmesin (yeni
    // örnek açılışta uzlaştırır).
    let engelle_suruyor = kargu::YENIDEN_BASLAT.load(Ordering::SeqCst)
        && Ayar::oku(&yol).is_ok_and(|a| a.usb_politika == Politika::Engelle);
    if !engelle_suruyor {
        kargu::cihaz::varsayilan_yetkiyi_geri_yukle(&usb_eski);
    }
    let _ = std::fs::remove_file(&ayar.soket);
    eprintln!("kargud: durdu");
}

