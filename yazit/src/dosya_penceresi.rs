//! Yazıt'ın kendi dosya penceresi: aç, kaydet, PDF, resim, anahtar.
//!
//! Dokunmatik dostudur: yerler (Ev, Belgeler, Masaüstü, İndirilenler,
//! Resimler, USB bellekler) tek dokunuşla, klasörler dokununca açılır.
//! Kaydederken dosya adı yazılır, biçim (uzantı) seçilir; aynı adda dosya
//! varsa üzerine yazmadan önce sorulur.

use bacak_sdk::dil::{tr, trf};
use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use slint::{ModelRc, SharedString, VecModel};

use crate::{DpOge, DpYer, Uygulama, YolModu};

/// Dosya adı yazılabilen (kaydetme) pencerede seçilebilecek biçimler: (etiket, uzantı).
// dil: tablo-blok
fn bicimler(mod_: YolModu) -> &'static [(&'static str, &'static str)] {
    match mod_ {
        YolModu::Kaydet => &[("Word belgesi (.docx)", "docx"), ("OpenDocument metni (.odt)", "odt"), ("Düz metin (.txt)", "txt"), ("Word şablonu (.dotx)", "dotx")],
        YolModu::Pdf => &[("PDF (.pdf)", "pdf")],
        YolModu::AnahtarVer => &[("Yazıt açık anahtarı (.yazit-anahtar)", "yazit-anahtar")],
        YolModu::TabloKaydet => &[("Excel çalışma kitabı (.xlsx)", "xlsx"), ("OpenDocument hesap tablosu (.ods)", "ods"), ("CSV, noktalı virgüllü (.csv)", "csv")],
        YolModu::SunumKaydet => &[("PowerPoint sunusu (.pptx)", "pptx"), ("OpenDocument sunusu (.odp)", "odp")],
        YolModu::SunumPdf => &[("PDF (.pdf)", "pdf")],
        _ => &[],
    }
}
// dil: son

/// Açarken listelenen dosya uzantıları.
fn acilanlar(mod_: YolModu) -> &'static [&'static str] {
    match mod_ {
        YolModu::Ac => &["docx", "odt", "dotx", "ott", "txt", "text", "md", "xlsx", "xlsm", "ods", "csv", "tsv", "pptx", "odp", "udf"],
        YolModu::Metin => &["docx", "odt", "udf", "txt", "text", "md"],
        YolModu::Resim | YolModu::SunumResim | YolModu::SunumArka | YolModu::TabloResim => &["png", "jpg", "jpeg", "gif", "bmp"],
        YolModu::SunumMedya => &["mp4", "m4v", "webm", "ogv", "mov", "avi", "mkv", "wmv", "mpg", "mpeg", "mp3", "m4a", "aac", "ogg", "oga", "opus", "wav", "flac", "wma"],
        YolModu::AnahtarAl => &["yazit-anahtar"],
        YolModu::BirlestirVeri => &["xlsx", "xlsm", "ods", "csv", "tsv"],
        _ => &[],
    }
}

fn baslik(mod_: YolModu) -> &'static str {
    match mod_ {
        YolModu::Ac => tr("Belge aç"),
        YolModu::Kaydet | YolModu::TabloKaydet | YolModu::SunumKaydet => tr("Farklı kaydet"),
        YolModu::Resim | YolModu::SunumResim | YolModu::TabloResim => tr("Resim ekle"),
        YolModu::SunumArka => tr("Arka plan resmi"),
        YolModu::SunumMedya => tr("Ses ya da video ekle"),
        YolModu::Metin => tr("Dosyadan metin"),
        YolModu::BirlestirVeri => tr("Adres mektup: veri dosyası (ilk satır alan adları)"),
        YolModu::AnahtarAl => tr("Kişi ekle: açık anahtar dosyası"),
        YolModu::AnahtarVer => tr("Açık anahtarı dışa aktar"),
        YolModu::Pdf | YolModu::SunumPdf => tr("PDF olarak kaydet"),
    }
}

fn kaydetme_mi(mod_: YolModu) -> bool {
    !bicimler(mod_).is_empty()
}

struct Hal {
    mod_: YolModu,
    klasor: PathBuf,
    yerler: Vec<PathBuf>,
    ogeler: Vec<(String, bool)>,
    bicim: usize,
    /// Üzerine yazılması onaylanacak dosya (ikinci dokunuşta yazılır).
    uzerine: Option<PathBuf>,
}

thread_local! {
    static HAL: RefCell<Option<Hal>> = const { RefCell::new(None) };
    /// Bu oturumda en son kullanılan klasör.
    static SON: RefCell<Option<PathBuf>> = const { RefCell::new(None) };
}

fn hal<R>(f: impl FnOnce(&mut Hal) -> R) -> Option<R> {
    HAL.with(|h| h.borrow_mut().as_mut().map(f))
}

fn ev() -> PathBuf {
    std::env::var_os("HOME").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("/"))
}

/// `~/.config/user-dirs.dirs`'ten kullanıcı klasörü (Belgeler, Masaüstü…).
pub fn kullanici_dizini(anahtar: &str, varsayilan: &str) -> PathBuf {
    let ev = ev();
    let ayar = std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from).unwrap_or_else(|| ev.join(".config")).join("user-dirs.dirs");
    if let Ok(m) = std::fs::read_to_string(ayar) {
        for satir in m.lines() {
            if let Some(deger) = satir.trim().strip_prefix(&format!("XDG_{anahtar}_DIR=")) {
                let d = deger.trim_matches('"').replace("$HOME", &ev.to_string_lossy());
                let d = PathBuf::from(d);
                if d != ev {
                    return d;
                }
            }
        }
    }
    ev.join(varsayilan)
}

/// Yerler: (yol, ad, tür). Yalnız var olanlar; USB bellekler /media ve /run/media'dan.
fn yerleri_bul(belge_klasoru: Option<&Path>) -> Vec<(PathBuf, String, i32)> {
    let ev = ev();
    let mut v = vec![(ev.clone(), tr("Ev").to_string(), 0)];
    for (anahtar, varsayilan, ad, tur) in [
        ("DOCUMENTS", tr("Belgeler"), tr("Belgeler"), 1),
        ("DESKTOP", tr("Masaüstü"), tr("Masaüstü"), 2),
        ("DOWNLOAD", tr("İndirilenler"), tr("İndirilenler"), 3),
        ("PICTURES", tr("Resimler"), tr("Resimler"), 4),
    ] {
        let d = kullanici_dizini(anahtar, varsayilan);
        if d.is_dir() && !v.iter().any(|(y, ..)| *y == d) {
            v.push((d, ad.to_string(), tur));
        }
    }
    if let Some(b) = belge_klasoru.filter(|b| b.is_dir() && !v.iter().any(|(y, ..)| y == b)) {
        v.push((b.to_path_buf(), tr("Belgenin klasörü").to_string(), 5));
    }
    let kullanici = std::env::var("USER").unwrap_or_default();
    for kok in [PathBuf::from("/media").join(&kullanici), PathBuf::from("/run/media").join(&kullanici)] {
        let Ok(rd) = std::fs::read_dir(&kok) else { continue };
        let mut takili: Vec<PathBuf> = rd.filter_map(|e| e.ok()).map(|e| e.path()).filter(|p| p.is_dir()).collect();
        takili.sort();
        for p in takili {
            let ad = p.file_name().map(|a| a.to_string_lossy().into_owned()).unwrap_or_default();
            v.push((p, ad, 6));
        }
    }
    v
}

fn gorunen_yol(p: &Path) -> String {
    let ev = ev();
    match p.strip_prefix(&ev) {
        Ok(geri) if geri.as_os_str().is_empty() => tr("Ev").into(),
        Ok(geri) => format!("Ev / {}", geri.to_string_lossy().replace('/', " / ")),
        Err(_) => p.display().to_string(),
    }
}

fn boyut_metni(b: u64) -> String {
    match b {
        0..1024 => format!("{b} B"),
        1024..1_048_576 => format!("{} KB", b.div_ceil(1024)),
        _ => format!("{:.1} MB", b as f64 / 1_048_576.0).replace('.', ","),
    }
}

/// Pencereyi açar.
pub fn ac(ui: &Uygulama, mod_: YolModu, belge_yolu: Option<PathBuf>, onerilen_ad: &str) {
    let belge_klasoru = belge_yolu.as_deref().and_then(Path::parent).map(Path::to_path_buf);
    let yerler = yerleri_bul(belge_klasoru.as_deref());
    let klasor = belge_klasoru
        .clone()
        .filter(|k| k.is_dir())
        .or_else(|| SON.with(|s| s.borrow().clone()).filter(|k| k.is_dir()))
        .or_else(|| {
            let d = if matches!(mod_, YolModu::Resim | YolModu::SunumResim | YolModu::SunumArka | YolModu::TabloResim) {
                kullanici_dizini("PICTURES", tr("Resimler"))
            } else if mod_ == YolModu::SunumMedya {
                kullanici_dizini("VIDEOS", tr("Videolar"))
            } else {
                kullanici_dizini("DOCUMENTS", tr("Belgeler"))
            };
            d.is_dir().then_some(d)
        })
        .unwrap_or_else(ev);
    // Önerilen adın biçimi seçili gelir; ad uzantısız gösterilir.
    let liste = bicimler(mod_);
    let yol = Path::new(onerilen_ad);
    let uzanti = yol.extension().and_then(|e| e.to_str()).map(str::to_lowercase);
    let bicim = uzanti.as_deref().and_then(|u| liste.iter().position(|(_, e)| *e == u)).unwrap_or(0);
    let ad = if uzanti.as_deref().is_some_and(|u| liste.iter().any(|(_, e)| *e == u)) {
        yol.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default()
    } else {
        onerilen_ad.to_string()
    };
    ui.set_dp_yerler(ModelRc::new(VecModel::from(yerler.iter().map(|(_, ad, tur)| DpYer { ad: ad.into(), tur: *tur }).collect::<Vec<_>>())));
    ui.set_dp_baslik(baslik(mod_).into());
    ui.set_dp_kaydet(kaydetme_mi(mod_));
    ui.set_dp_bicimler(ModelRc::new(VecModel::from(liste.iter().map(|(e, _)| SharedString::from(tr(e))).collect::<Vec<_>>())));
    ui.set_dp_bicim(bicim as i32);
    ui.set_dp_ad(ad.into());
    ui.set_dp_klasor_girdi(false);
    HAL.with(|h| {
        *h.borrow_mut() = Some(Hal { mod_, klasor: klasor.clone(), yerler: yerler.into_iter().map(|(y, ..)| y).collect(), ogeler: Vec::new(), bicim, uzerine: None })
    });
    git(ui, klasor);
    ui.set_dp_acik(true);
}

/// Klasöre girer ve içeriğini listeler.
fn git(ui: &Uygulama, klasor: PathBuf) {
    let Some((mod_, bicim, yerler)) = hal(|h| (h.mod_, h.bicim, h.yerler.clone())) else { return };
    let uzantilar: Vec<&str> = match bicimler(mod_).get(bicim) {
        Some((_, e)) => vec![e],
        None => acilanlar(mod_).to_vec(),
    };
    let mut klasorler: Vec<(String, String)> = Vec::new();
    let mut dosyalar: Vec<(String, String)> = Vec::new();
    let mut uyari = String::new();
    match std::fs::read_dir(&klasor) {
        Ok(rd) => {
            for e in rd.filter_map(|e| e.ok()).take(5000) {
                let ad = e.file_name().to_string_lossy().into_owned();
                if ad.starts_with('.') {
                    continue;
                }
                let yol = e.path();
                let Ok(md) = std::fs::metadata(&yol) else { continue };
                if md.is_dir() {
                    klasorler.push((ad, String::new()));
                } else if yol.extension().and_then(|x| x.to_str()).is_some_and(|x| uzantilar.contains(&x.to_lowercase().as_str())) {
                    let tarih = md.modified().ok().map(|t| chrono::DateTime::<chrono::Local>::from(t).format("%d.%m.%Y %H:%M").to_string()).unwrap_or_default();
                    dosyalar.push((ad, format!("{}  ·  {tarih}", boyut_metni(md.len()))));
                }
            }
        }
        Err(e) => uyari = trf("Bu klasör açılamadı: {}", &[&e]),
    }
    let sira = |a: &(String, String), b: &(String, String)| a.0.to_lowercase().cmp(&b.0.to_lowercase());
    klasorler.sort_by(sira);
    dosyalar.sort_by(sira);
    let mut ogeler = Vec::with_capacity(klasorler.len() + dosyalar.len());
    let mut model = Vec::with_capacity(ogeler.capacity());
    for (ad, bilgi) in klasorler {
        model.push(DpOge { ad: ad.as_str().into(), bilgi: bilgi.into(), klasor: true });
        ogeler.push((ad, true));
    }
    for (ad, bilgi) in dosyalar {
        model.push(DpOge { ad: ad.as_str().into(), bilgi: bilgi.into(), klasor: false });
        ogeler.push((ad, false));
    }
    let bos = if kaydetme_mi(mod_) { tr("Bu klasörde bu biçimde dosya yok.") } else { tr("Bu klasörde açılabilecek dosya yok.") };
    ui.set_dp_bos_metni(bos.into());
    ui.set_dp_ogeler(ModelRc::new(VecModel::from(model)));
    ui.set_dp_klasor(gorunen_yol(&klasor).into());
    ui.set_dp_yer(yerler.iter().position(|y| *y == klasor).map_or(-1, |i| i as i32));
    ui.set_dp_uyari(uyari.into());
    ui.set_dp_onay_metni(tr("Kaydet").into());
    hal(|h| {
        h.klasor = klasor;
        h.ogeler = ogeler;
        h.uzerine = None;
    });
}

pub fn yer_sec(ui: &Uygulama, i: i32) {
    if let Some(Some(y)) = hal(|h| h.yerler.get(i as usize).cloned()) {
        git(ui, y);
    }
}

pub fn yukari(ui: &Uygulama) {
    if let Some(Some(u)) = hal(|h| h.klasor.parent().map(Path::to_path_buf)) {
        git(ui, u);
    }
}

pub fn oge_sec(ui: &Uygulama, i: i32) {
    let Some(Some((ad, klasor, yol, mod_))) = hal(|h| h.ogeler.get(i as usize).map(|(a, k)| (a.clone(), *k, h.klasor.join(a), h.mod_))) else { return };
    if klasor {
        git(ui, yol);
    } else if kaydetme_mi(mod_) {
        // Var olan dosyaya dokununca adı alınır (üzerine yazmak için).
        let ad = Path::new(&ad).file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or(ad);
        ui.set_dp_ad(ad.into());
        ad_degisti(ui);
    } else {
        bitir(ui, mod_, yol);
    }
}

pub fn bicim_sec(ui: &Uygulama, i: i32) {
    let Some((mod_, klasor)) = hal(|h| (h.mod_, h.klasor.clone())) else { return };
    if (i as usize) < bicimler(mod_).len() {
        hal(|h| h.bicim = i as usize);
        ui.set_dp_bicim(i);
        git(ui, klasor);
    }
}

/// Ad değişince üzerine yazma sorusu düşer.
pub fn ad_degisti(ui: &Uygulama) {
    if hal(|h| h.uzerine.take()).flatten().is_some() {
        ui.set_dp_uyari("".into());
        ui.set_dp_onay_metni(tr("Kaydet").into());
    }
}

pub fn yeni_klasor(ui: &Uygulama, ad: &str) {
    let ad = ad.trim();
    if ad.is_empty() || ad.contains('/') || ad == "." || ad == ".." {
        ui.set_dp_uyari(tr("Klasör adı boş olamaz, \"/\" içeremez.").into());
        return;
    }
    let Some(klasor) = hal(|h| h.klasor.clone()) else { return };
    let yeni = klasor.join(ad);
    match std::fs::create_dir(&yeni) {
        Ok(()) => {
            ui.set_dp_klasor_girdi(false);
            git(ui, yeni);
        }
        Err(e) => ui.set_dp_uyari(trf("Klasör oluşturulamadı: {}", &[&e]).into()),
    }
}

/// Kaydet düğmesi (ya da adda Enter).
pub fn onay(ui: &Uygulama) {
    let Some((mod_, klasor, mut bicim, uzerine)) = hal(|h| (h.mod_, h.klasor.clone(), h.bicim, h.uzerine.clone())) else { return };
    let liste = bicimler(mod_);
    let yazilan = ui.get_dp_ad().trim().to_string();
    if yazilan.is_empty() {
        ui.set_dp_uyari(tr("Dosya adını yazın.").into());
        return;
    }
    // Adda klasör de yazılabilir (~/Belgeler/ödev, ../yedek/ödev).
    let ham = match yazilan.strip_prefix("~/") {
        Some(geri) => ev().join(geri),
        None => klasor.join(&yazilan),
    };
    let (dizin, ad) = (ham.parent().map(Path::to_path_buf).unwrap_or(klasor), ham.file_name().map(|a| a.to_string_lossy().into_owned()).unwrap_or_default());
    if ad.is_empty() || ad == "." || ad == ".." {
        ui.set_dp_uyari(tr("Geçerli bir dosya adı yazın.").into());
        return;
    }
    // Adda bilinen bir uzantı yazıldıysa o biçim seçilir.
    let govde = match Path::new(&ad).extension().and_then(|e| e.to_str()).map(str::to_lowercase) {
        Some(u) if liste.iter().any(|(_, e)| *e == u) => {
            bicim = liste.iter().position(|(_, e)| *e == u).unwrap_or(bicim);
            Path::new(&ad).file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default()
        }
        _ => ad,
    };
    let Some((_, uzanti)) = liste.get(bicim) else { return };
    let yol = dizin.join(format!("{govde}.{uzanti}"));
    if bicim != hal(|h| h.bicim).unwrap_or(bicim) {
        hal(|h| h.bicim = bicim);
        ui.set_dp_bicim(bicim as i32);
    }
    if !dizin.is_dir() {
        ui.set_dp_uyari(trf("Klasör yok: {}", &[&gorunen_yol(&dizin)]).into());
        return;
    }
    if yol.is_dir() {
        ui.set_dp_uyari(tr("Bu adda bir klasör var; başka bir ad yazın.").into());
        return;
    }
    if yol.exists() && uzerine.as_deref() != Some(yol.as_path()) {
        let ad = yol.file_name().map(|a| a.to_string_lossy().into_owned()).unwrap_or_default();
        ui.set_dp_uyari(trf("“{}” zaten var. Üzerine yazmak için yeniden dokunun.", &[&ad]).into());
        ui.set_dp_onay_metni(tr("Üzerine yaz").into());
        hal(|h| h.uzerine = Some(yol));
        return;
    }
    bitir(ui, mod_, yol);
}

fn bitir(ui: &Uygulama, mod_: YolModu, yol: PathBuf) {
    if let Some(k) = yol.parent() {
        SON.with(|s| *s.borrow_mut() = Some(k.to_path_buf()));
    }
    kapat(ui);
    crate::yol_secildi(ui, mod_, yol);
}

fn kapat(ui: &Uygulama) {
    ui.set_dp_acik(false);
    ui.set_dp_ogeler(ModelRc::new(Rc::new(VecModel::<DpOge>::default())));
    HAL.with(|h| *h.borrow_mut() = None);
}

pub fn vazgec(ui: &Uygulama) {
    kapat(ui);
    crate::durum(|d| d.bekleyen = None);
}

#[cfg(test)]
mod testler {
    use super::*;

    #[test]
    fn boyut_yazimi() {
        assert_eq!(boyut_metni(512), "512 B");
        assert_eq!(boyut_metni(1500), "2 KB");
        assert_eq!(boyut_metni(3 * 1_048_576 + 104_858), "3,1 MB");
    }

    #[test]
    fn bicim_listeleri() {
        assert!(kaydetme_mi(YolModu::Kaydet) && kaydetme_mi(YolModu::Pdf) && !kaydetme_mi(YolModu::Ac));
        assert_eq!(bicimler(YolModu::Kaydet).iter().map(|(_, e)| *e).collect::<Vec<_>>(), ["docx", "odt", "txt", "dotx"]);
        assert!(acilanlar(YolModu::Ac).contains(&"odt"));
    }
}
