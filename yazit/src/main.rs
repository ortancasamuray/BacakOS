//! Yazıt — BacakOS için Rust ve Slint ile yazılmış native kelime işlemci.

mod ayarlar;
mod belge;
mod docx;
mod dosya;
mod portal;
mod uzun_bas;

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::Duration;

use slint::{ComponentHandle, Model, ModelRc, SharedString, VecModel};

use belge::{Belge, Hiza, Paragraf, Stil};

slint::include_modules!();

/// Kaydedilmemiş değişiklik sorusundan sonra yapılacak iş.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Eylem {
    Yeni,
    Ac,
    Kapat,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum YolModu {
    Ac,
    Kaydet,
}

struct Durum {
    model: Rc<VecModel<ParagrafVeri>>,
    yol: Option<PathBuf>,
    degisik: bool,
    /// Soru ya da kayıt bittikten sonra yapılacak iş.
    bekleyen: Option<Eylem>,
    yol_modu: YolModu,
    /// Dosya seçici açıkken ikinci bir istek açılmasın.
    secici_acik: bool,
    bildiri_saati: slint::Timer,
}

thread_local! {
    static DURUM: RefCell<Option<Durum>> = const { RefCell::new(None) };
}

/// UI iş parçacığındaki durumla çalışır. Ödünç kısa tutulmalı: içinden Slint
/// geri çağrısı tetikleyen bir şey yapılmamalı.
fn durum<R>(f: impl FnOnce(&mut Durum) -> R) -> R {
    DURUM.with(|d| f(d.borrow_mut().as_mut().expect("durum kurulmadı")))
}

fn model() -> Rc<VecModel<ParagrafVeri>> {
    durum(|d| d.model.clone())
}

// ---------------------------------------------------------------- dönüşüm

fn veriye(p: &Paragraf) -> ParagrafVeri {
    ParagrafVeri {
        metin: p.metin.as_str().into(),
        stil: p.stil.sira(),
        hiza: p.hiza.sira(),
        kalin: p.kalin,
        italik: p.italik,
        alti: p.alti_cizili,
    }
}

fn paragrafa(v: &ParagrafVeri) -> Paragraf {
    Paragraf {
        metin: v.metin.to_string(),
        stil: Stil::sira_ile(v.stil),
        hiza: Hiza::sira_ile(v.hiza),
        kalin: v.kalin,
        italik: v.italik,
        alti_cizili: v.alti,
    }
}

fn belge_al() -> Belge {
    Belge::yeni(model().iter().map(|v| paragrafa(&v)).collect())
}

// ---------------------------------------------------------------- görünüm

fn odakla(ui: &Uygulama, sira: usize, bayt: i32) {
    ui.set_odak_sira(sira as i32);
    ui.set_odak_bayt(bayt);
    ui.set_odak_surum(ui.get_odak_surum().wrapping_add(1));
    ui.set_aktif(sira as i32);
}

fn sayaci_guncelle(ui: &Uygulama) {
    let s = belge_al().sayac();
    ui.set_sayac(format!("{} kelime  ·  {} karakter", s.kelime, s.karakter).into());
}

fn degisik_yap(ui: &Uygulama, degisik: bool) {
    durum(|d| d.degisik = degisik);
    ui.set_degisik(degisik);
}

fn bildir(ui: &Uygulama, metin: impl Into<SharedString>) {
    ui.set_bildiri(metin.into());
    let zayif = ui.as_weak();
    durum(|d| {
        d.bildiri_saati.start(slint::TimerMode::SingleShot, Duration::from_secs(4), move || {
            if let Some(ui) = zayif.upgrade() {
                ui.set_bildiri(SharedString::new());
            }
        })
    });
}

fn belge_yukle(ui: &Uygulama, belge: Belge, yol: Option<PathBuf>) {
    let satirlar: Vec<_> = belge.paragraflar.iter().map(veriye).collect();
    model().set_vec(satirlar);
    ui.set_dosya_adi(yol.as_deref().map_or_else(|| "Adsız belge".to_string(), dosya::ad).into());
    durum(|d| d.yol = yol);
    degisik_yap(ui, false);
    sayaci_guncelle(ui);
    odakla(ui, 0, 0);
}

// ---------------------------------------------------------------- düzenleme

fn satir(i: i32) -> Option<(usize, Paragraf)> {
    let i = usize::try_from(i).ok()?;
    model().row_data(i).map(|v| (i, paragrafa(&v)))
}

fn bol(ui: &Uygulama, i: i32, bayt: i32) {
    let Some((i, p)) = satir(i) else { return };
    let (ilk, ikinci) = belge::bol(&p, bayt.max(0) as usize);
    let m = model();
    m.set_row_data(i, veriye(&ilk));
    m.insert(i + 1, veriye(&ikinci));
    degisik_yap(ui, true);
    odakla(ui, i + 1, 0);
}

/// `i` paragrafını üsttekine ekler.
fn birlestir(ui: &Uygulama, i: i32) {
    let (Some((i, alt)), Some((_, ust))) = (satir(i), satir(i - 1)) else { return };
    let (p, yer) = belge::birlestir(&ust, &alt);
    let m = model();
    m.set_row_data(i - 1, veriye(&p));
    m.remove(i);
    degisik_yap(ui, true);
    sayaci_guncelle(ui);
    odakla(ui, i - 1, yer as i32);
}

/// Paragraf sonunda Delete: alttakini bu paragrafa çeker.
fn ileri_sil(ui: &Uygulama, i: i32, bayt: i32) -> bool {
    let Some((_, p)) = satir(i) else { return false };
    if (bayt.max(0) as usize) < p.metin.len() || satir(i + 1).is_none() {
        return false;
    }
    birlestir(ui, i + 1);
    true
}

fn git(ui: &Uygulama, i: i32, sona: bool) {
    let Some((i, p)) = satir(i) else { return };
    odakla(ui, i, if sona { p.metin.len() as i32 } else { 0 });
}

fn bicimle(ui: &Uygulama, tur: &str, deger: i32) {
    let Some((i, mut p)) = satir(ui.get_aktif()) else { return };
    match tur {
        "kalin" => p.kalin = !p.kalin,
        "italik" => p.italik = !p.italik,
        "alti" => p.alti_cizili = !p.alti_cizili,
        // Aynı stile yeniden basmak normale döndürür (başlık aç/kapa).
        "stil" => p.stil = if p.stil.sira() == deger { Stil::Normal } else { Stil::sira_ile(deger) },
        "hiza" => p.hiza = Hiza::sira_ile(deger),
        _ => return,
    }
    model().set_row_data(i, veriye(&p));
    degisik_yap(ui, true);
    odakla(ui, i, -1);
}

// ---------------------------------------------------------------- dosya

fn yeni(ui: &Uygulama) {
    if soru_gerekli(ui, Eylem::Yeni) {
        return;
    }
    belge_yukle(ui, Belge::default(), None);
}

fn ac(ui: &Uygulama) {
    if soru_gerekli(ui, Eylem::Ac) {
        return;
    }
    secici_ac(ui, YolModu::Ac);
}

fn yoldan_ac(ui: &Uygulama, yol: PathBuf) {
    match dosya::ac(&yol) {
        Ok(b) => belge_yukle(ui, b, Some(yol)),
        Err(e) => bildir(ui, e),
    }
}

/// Kaydeder; yol yoksa önce sorar. Başarılı kayıttan sonra bekleyen eylemi yapar.
fn kaydet(ui: &Uygulama) {
    match durum(|d| d.yol.clone()) {
        Some(yol) => yola_kaydet(ui, yol),
        None => secici_ac(ui, YolModu::Kaydet),
    }
}

fn farkli_kaydet(ui: &Uygulama) {
    secici_ac(ui, YolModu::Kaydet);
}

fn yola_kaydet(ui: &Uygulama, mut yol: PathBuf) {
    if yol.extension().is_none() {
        yol.set_extension("docx");
    }
    match dosya::kaydet(&belge_al(), &yol) {
        Ok(()) => {
            ui.set_dosya_adi(dosya::ad(&yol).into());
            durum(|d| d.yol = Some(yol));
            degisik_yap(ui, false);
            bekleyeni_yap(ui);
        }
        Err(e) => {
            durum(|d| d.bekleyen = None);
            bildir(ui, e);
        }
    }
}

/// Değişiklik varsa soruyu gösterir ve eylemi bekletir; true dönerse çağıran durur.
fn soru_gerekli(ui: &Uygulama, eylem: Eylem) -> bool {
    if !durum(|d| d.degisik) {
        return false;
    }
    durum(|d| d.bekleyen = Some(eylem));
    ui.set_soru_penceresi(true);
    true
}

fn soru_cevap(ui: &Uygulama, cevap: i32) {
    ui.set_soru_penceresi(false);
    match cevap {
        0 => kaydet(ui),
        1 => {
            degisik_yap(ui, false);
            bekleyeni_yap(ui);
        }
        _ => durum(|d| d.bekleyen = None),
    }
}

fn bekleyeni_yap(ui: &Uygulama) {
    match durum(|d| d.bekleyen.take()) {
        Some(Eylem::Yeni) => belge_yukle(ui, Belge::default(), None),
        Some(Eylem::Ac) => secici_ac(ui, YolModu::Ac),
        Some(Eylem::Kapat) => {
            let _ = ui.hide();
            let _ = slint::quit_event_loop();
        }
        None => {}
    }
}

/// Portal dosya seçicisini arka planda açar; portal yoksa yol giriş penceresine düşer.
fn secici_ac(ui: &Uygulama, mod_: YolModu) {
    if durum(|d| std::mem::replace(&mut d.secici_acik, true)) {
        return;
    }
    let onerilen = durum(|d| d.yol.as_deref().map(dosya::ad)).unwrap_or_else(|| "Adsız belge.docx".into());
    let zayif = ui.as_weak();
    std::thread::spawn(move || {
        let secim = match mod_ {
            YolModu::Ac => portal::ac_sec(),
            YolModu::Kaydet => portal::kaydet_sec(&onerilen),
        };
        let _ = zayif.upgrade_in_event_loop(move |ui| {
            durum(|d| d.secici_acik = false);
            match secim {
                portal::Secim::Dosya(yol) => yol_secildi(&ui, mod_, yol),
                portal::Secim::Vazgecildi => durum(|d| d.bekleyen = None),
                portal::Secim::PortalYok => yol_penceresi(&ui, mod_),
            }
        });
    });
}

fn yol_penceresi(ui: &Uygulama, mod_: YolModu) {
    durum(|d| d.yol_modu = mod_);
    let baslangic = durum(|d| d.yol.clone()).unwrap_or_else(|| {
        let ev = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default();
        if mod_ == YolModu::Kaydet { ev.join("Adsız belge.docx") } else { ev.join("") }
    });
    ui.set_yol_basligi(if mod_ == YolModu::Ac { "Belge aç" } else { "Farklı kaydet" }.into());
    ui.set_yol_metni(baslangic.display().to_string().into());
    ui.set_yol_penceresi(true);
}

fn yol_secildi(ui: &Uygulama, mod_: YolModu, yol: PathBuf) {
    match mod_ {
        YolModu::Ac => yoldan_ac(ui, yol),
        YolModu::Kaydet => yola_kaydet(ui, yol),
    }
}

fn yol_onay(ui: &Uygulama, metin: &str) {
    let metin = metin.trim();
    if metin.is_empty() {
        return;
    }
    let yol = genislet(metin);
    let mod_ = durum(|d| d.yol_modu);
    if mod_ == YolModu::Ac && !yol.is_file() {
        bildir(ui, format!("Dosya bulunamadı: {}", yol.display()));
        return;
    }
    ui.set_yol_penceresi(false);
    yol_secildi(ui, mod_, yol);
}

fn genislet(metin: &str) -> PathBuf {
    match metin.strip_prefix("~/") {
        Some(geri) => std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default().join(geri),
        None => PathBuf::from(metin),
    }
}

// ---------------------------------------------------------------- kurulum

fn main() -> Result<(), slint::PlatformError> {
    // Dock ve uygulama menüsü pencereyi bu kimlikle .desktop dosyasına eşler.
    let _ = slint::set_xdg_app_id("yazit");

    let ui = Uygulama::new()?;
    bacak_sdk_slint::tema_bagla!(ui, BacakTema);

    let satirlar = Rc::new(VecModel::<ParagrafVeri>::default());
    ui.set_paragraflar(ModelRc::from(satirlar.clone()));
    DURUM.with(|d| {
        *d.borrow_mut() = Some(Durum {
            model: satirlar,
            yol: None,
            degisik: false,
            bekleyen: None,
            yol_modu: YolModu::Ac,
            secici_acik: false,
            bildiri_saati: slint::Timer::default(),
        })
    });

    macro_rules! bagla {
        ($kayit:ident, |$ui:ident $(, $a:ident : $t:ty)*| $govde:expr) => {{
            let zayif = ui.as_weak();
            ui.$kayit(move |$($a: $t),*| {
                let $ui = zayif.unwrap();
                $govde
            });
        }};
    }
    bagla!(on_bol, |ui, i: i32, bayt: i32| bol(&ui, i, bayt));
    bagla!(on_birlestir, |ui, i: i32| birlestir(&ui, i));
    bagla!(on_ileri_sil, |ui, i: i32, bayt: i32| ileri_sil(&ui, i, bayt));
    bagla!(on_git, |ui, i: i32, sona: bool| git(&ui, i, sona));
    bagla!(on_degisti, |ui, _i: i32, _metin: SharedString| {
        degisik_yap(&ui, true);
        sayaci_guncelle(&ui);
    });
    bagla!(on_bicim, |ui, tur: SharedString, deger: i32| bicimle(&ui, &tur, deger));
    bagla!(on_yeni, |ui| yeni(&ui));
    bagla!(on_ac, |ui| ac(&ui));
    bagla!(on_kaydet, |ui| kaydet(&ui));
    bagla!(on_farkli_kaydet, |ui| farkli_kaydet(&ui));
    bagla!(on_yol_onay, |ui, metin: SharedString| yol_onay(&ui, &metin));
    bagla!(on_yol_iptal, |ui| {
        ui.set_yol_penceresi(false);
        durum(|d| d.bekleyen = None);
    });
    bagla!(on_soru_cevap, |ui, cevap: i32| soru_cevap(&ui, cevap));
    ui.on_kelime_araligi(|metin, bayt| {
        let (bas, son) = belge::kelime_araligi(&metin, bayt.max(0) as usize);
        Aralik { bas: bas as i32, son: son as i32 }
    });
    uzun_bas::bagla(&ui);
    ui.set_cubuk_altta(ayarlar::cubuk_altta());
    bagla!(on_cubuk_konum, |ui, altta: bool| {
        if let Err(e) = ayarlar::cubuk_kaydet(altta) {
            bildir(&ui, format!("Ayar kaydedilemedi: {e}"));
        }
    });

    let zayif = ui.as_weak();
    ui.window().on_close_requested(move || {
        let ui = zayif.unwrap();
        if soru_gerekli(&ui, Eylem::Kapat) {
            slint::CloseRequestResponse::KeepWindowShown
        } else {
            slint::CloseRequestResponse::HideWindow
        }
    });

    // `yazit belge.docx`: varsa aç, yoksa o yola kaydedilecek boş belge.
    match std::env::args_os().nth(1).map(PathBuf::from) {
        Some(yol) if yol.exists() => yoldan_ac(&ui, yol),
        Some(yol) => belge_yukle(&ui, Belge::default(), Some(mutlak(&yol))),
        None => belge_yukle(&ui, Belge::default(), None),
    }
    if model().row_count() == 0 {
        belge_yukle(&ui, Belge::default(), None);
    }
    // Pencere boyutlanmadan yapılan ilk odak, kutuyu görünür alana getirmek için
    // sayfayı kaydırır; pencere göründükten sonra yeniden odakla (tepeye döner).
    let zayif = ui.as_weak();
    slint::Timer::single_shot(Duration::from_millis(150), move || {
        if let Some(ui) = zayif.upgrade() {
            odakla(&ui, 0, 0);
        }
    });

    ui.run()
}

fn mutlak(yol: &Path) -> PathBuf {
    std::path::absolute(yol).unwrap_or_else(|_| yol.to_path_buf())
}
