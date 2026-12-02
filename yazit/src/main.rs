//! Yazıt — BacakOS için Rust ve Slint ile yazılmış native kelime işlemci.

mod ayarlar;
mod belge;
mod denklem;
mod docx;
mod dosya;
mod ekle;
mod nesne;
mod portal;
mod uzun_bas;

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::Duration;

use slint::{ComponentHandle, Model, ModelRc, SharedString, VecModel};

use belge::{Belge, Bilgi, BlokTuru, Hiza, Kaynak, Nesne, Ozgun, Paragraf, Resim, Stil, Tur, YeniResim};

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
    Resim,
    /// Dosyadan metin ekle.
    Metin,
}

/// Slint modeline girmeyen paragraf ekleri (özgün XML, resim verisi).
#[derive(Clone, Default)]
struct Ek {
    ozgun: Vec<Rc<Ozgun>>,
    blok: BlokTuru,
    resim: Option<Rc<Resim>>,
    nesne: Option<Rc<Nesne>>,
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
    /// Açılan DOCX'in özgün paketi (korumalı kayıt).
    kaynak: Option<Rc<Kaynak>>,
    /// Paragrafların ekleri; `ParagrafVeri::kimlik` buraya sıra numarasıdır.
    ekler: Vec<Ek>,
    ust: Bilgi,
    alt: Bilgi,
    /// Düzenleme penceresinde ne düzenleniyor.
    duzenlenen: Option<ekle::Duzen>,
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
    let kimlik = if p.ozgun.is_empty() && p.resim.is_none() && p.nesne.is_none() && p.blok == BlokTuru::Genel {
        -1
    } else {
        durum(|d| {
            d.ekler.push(Ek { ozgun: p.ozgun.clone(), blok: p.blok, resim: p.resim.clone(), nesne: p.nesne.clone() });
            d.ekler.len() as i32 - 1
        })
    };
    let (resim, resim_en, resim_boy) = match &p.resim {
        Some(r) => (gorsel(&r.veri), r.en, r.boy),
        None => (slint::Image::default(), 0.0, 0.0),
    };
    let g = ekle::gorunum(p.nesne.as_deref());
    ParagrafVeri {
        metin: p.metin.as_str().into(),
        stil: p.stil.sira(),
        hiza: p.hiza.sira(),
        kalin: p.kalin,
        italik: p.italik,
        alti: p.alti_cizili,
        tur: p.tur.sira(),
        etiket: p.etiket.as_str().into(),
        kimlik,
        blok: p.blok.sira(),
        resim,
        resim_en: if p.nesne.is_some() { g.en } else { resim_en },
        resim_boy: if p.nesne.is_some() { g.boy } else { resim_boy },
        harf: p.harf.as_str().into(),
        buyuk: p.buyuk as i32,
        nesne_tur: g.tur,
        nesne_metin: g.metin.into(),
        nesne_deger: g.deger.into(),
        isaretli: g.isaretli,
        parcalar: ModelRc::new(VecModel::from(g.parcalar)),
        yazilar: ModelRc::new(VecModel::from(g.yazilar)),
        secenekler: ModelRc::new(VecModel::from(g.secenekler)),
    }
}

/// Ekranda gösterilecek resim; büyük fotoğraflar küçültülür (bellek).
fn gorsel(veri: &[u8]) -> slint::Image {
    let Ok(img) = image::load_from_memory(veri) else { return slint::Image::default() };
    let img = if img.width() > 1600 || img.height() > 1600 { img.thumbnail(1600, 1600) } else { img };
    let rgba = img.into_rgba8();
    let buf = slint::SharedPixelBuffer::<slint::Rgba8Pixel>::clone_from_slice(rgba.as_raw(), rgba.width(), rgba.height());
    slint::Image::from_rgba8(buf)
}

fn paragrafa(v: &ParagrafVeri) -> Paragraf {
    let ek = usize::try_from(v.kimlik).ok().and_then(|k| durum(|d| d.ekler.get(k).cloned())).unwrap_or_default();
    Paragraf {
        metin: v.metin.to_string(),
        stil: Stil::sira_ile(v.stil),
        hiza: Hiza::sira_ile(v.hiza),
        kalin: v.kalin,
        italik: v.italik,
        alti_cizili: v.alti,
        tur: Tur::sira_ile(v.tur),
        etiket: v.etiket.to_string(),
        ozgun: ek.ozgun,
        blok: ek.blok,
        resim: ek.resim,
        nesne: ek.nesne,
        harf: v.harf.to_string(),
        buyuk: v.buyuk.clamp(0, 2) as u8,
    }
}

fn belge_al() -> Belge {
    let mut b = Belge::yeni(model().iter().map(|v| paragrafa(&v)).collect());
    b.kaynak = durum(|d| d.kaynak.clone());
    (b.ust, b.alt) = durum(|d| (d.ust.clone(), d.alt.clone()));
    b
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
    durum(|d| {
        d.ekler.clear();
        d.kaynak = belge.kaynak.clone();
        d.ust = belge.ust.clone();
        d.alt = belge.alt.clone();
    });
    ekle::bilgileri_goster(ui);
    let satirlar: Vec<_> = belge.paragraflar.iter().map(veriye).collect();
    model().set_vec(satirlar);
    ui.set_dosya_adi(yol.as_deref().map_or_else(|| "Adsız belge".to_string(), dosya::ad).into());
    durum(|d| d.yol = yol);
    degisik_yap(ui, false);
    sayaci_guncelle(ui);
    let ilk = belge.paragraflar.iter().position(Paragraf::duz_mu).unwrap_or(0);
    odakla(ui, ilk, 0);
    if let Some(ozet) = belge.korunan_ozeti() {
        bildir(
            ui,
            format!("Bu belgede Yazıt'ın düzenleyemediği içerik var ({ozet}). Bu bölümler korunur, kaydedince olduğu gibi kalır."),
        );
    }
}

// ---------------------------------------------------------------- düzenleme

fn satir(i: i32) -> Option<(usize, Paragraf)> {
    let i = usize::try_from(i).ok()?;
    model().row_data(i).map(|v| (i, paragrafa(&v)))
}

fn bol(ui: &Uygulama, i: i32, bayt: i32) {
    let Some((i, p)) = satir(i) else { return };
    if !p.duz_mu() {
        // Korumalı içerik bölünmez: ardına boş paragraf açılır (tablodan sonra yazmak için).
        model().insert(i + 1, veriye(&Paragraf::default()));
        degisik_yap(ui, true);
        odakla(ui, i + 1, 0);
        return;
    }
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
    if !alt.duz_mu() || !ust.duz_mu() {
        // Korumalı içerikle birleştirilmez. Boş paragraf yine silinebilir.
        if alt.duz_mu() && alt.metin.is_empty() {
            model().remove(i);
            degisik_yap(ui, true);
            odakla(ui, i - 1, -1);
        } else if alt.duz_mu() && ust.tur == Tur::Blok && ust.blok != BlokTuru::Genel {
            // Resim/sayfa sonu/çizgi seçilir; bir daha Backspace onu siler.
            odakla(ui, i - 1, 0);
        } else if alt.duz_mu() {
            bildir(ui, "Üstteki bölüm korumalı; bu paragrafla birleştirilemez.");
        }
        return;
    }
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
    if (bayt.max(0) as usize) < p.metin.len() {
        return false;
    }
    let Some((_, alt)) = satir(i + 1) else { return false };
    if !alt.duz_mu() && p.duz_mu() && p.metin.is_empty() {
        // Korumalı bölümün önündeki boş paragraf silinir.
        model().remove(i as usize);
        degisik_yap(ui, true);
        odakla(ui, i as usize, -1);
        return true;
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
    if !p.duz_mu() {
        bildir(ui, korumali_aciklama(&p));
        return;
    }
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

fn korumali_aciklama(p: &Paragraf) -> String {
    if p.tur == Tur::Blok && p.blok != BlokTuru::Genel {
        return format!("{} seçildi. Silmek için Sil tuşuna basın ya da uzun basıp “Sil”i seçin.", p.etiket);
    }
    match p.tur {
        Tur::Blok => format!("{}: Yazıt'ta düzenlenemez, belgede olduğu gibi korunur.", p.etiket),
        _ => format!(
            "Bu paragrafta Yazıt'ın gösteremediği içerik var ({}). Düzenlemek için uzun basıp “Düzenlemeye aç”ı seçin.",
            p.etiket
        ),
    }
}

/// Korumalı paragrafı düzenlenebilir yapar. Değiştirilmedikçe özgünü birebir
/// yazılır; değiştirilirse gösterilemeyen içerik kaybolur (kullanıcıya söylenir).
fn kilidi_ac(ui: &Uygulama, i: i32) {
    let Some((i, mut p)) = satir(i) else { return };
    if p.tur != Tur::Kilitli {
        return;
    }
    let neden = std::mem::take(&mut p.etiket);
    p.tur = Tur::Duz;
    model().set_row_data(i, veriye(&p));
    odakla(ui, i, -1);
    bildir(ui, format!("Düzenlemeye açıldı. Bu paragrafı değiştirirseniz şunlar kaybolur: {neden}."));
}

// ---------------------------------------------------------------- ekle

/// Bloğu imlecin olduğu yere koyar: paragrafın ortasındaysa paragraf bölünür.
/// Arkasına yazmaya devam etmek için boş paragraf yoksa açılır.
/// Dönen değer bloğun sırası.
fn blok_koy(ui: &Uygulama, blok: Paragraf) -> usize {
    let m = model();
    let Some((i, p)) = satir(ui.get_aktif()) else {
        m.push(veriye(&blok));
        m.push(veriye(&Paragraf::default()));
        degisik_yap(ui, true);
        odakla(ui, m.row_count() - 1, 0);
        return m.row_count() - 2;
    };
    let bayt = (ui.get_imlec_bayt().max(0) as usize).min(p.metin.len());
    let yer = if !p.duz_mu() || (bayt >= p.metin.len() && !p.metin.is_empty()) {
        i + 1
    } else if bayt == 0 || p.metin.is_empty() {
        i
    } else {
        let (ilk, ikinci) = belge::bol(&p, bayt);
        m.set_row_data(i, veriye(&ilk));
        m.insert(i + 1, veriye(&ikinci));
        i + 1
    };
    m.insert(yer, veriye(&blok));
    let sonraki = satir(yer as i32 + 1).map(|(_, p)| p);
    if !sonraki.is_some_and(|p| p.duz_mu()) {
        m.insert(yer + 1, veriye(&Paragraf::default()));
    }
    degisik_yap(ui, true);
    sayaci_guncelle(ui);
    odakla(ui, yer + 1, 0);
    yer
}

fn blok_ekle(ui: &Uygulama, tur: i32) {
    let blok = match BlokTuru::sira_ile(tur) {
        BlokTuru::SayfaSonu => Paragraf::yeni_blok(BlokTuru::SayfaSonu, docx::sayfa_sonu_xml(), None),
        BlokTuru::Cizgi => Paragraf::yeni_blok(BlokTuru::Cizgi, docx::cizgi_xml(), None),
        _ => return,
    };
    blok_koy(ui, blok);
}

/// Belgede tekil kimlik: zamandan (yeniden açılan belgeye eklenen resimle çakışmasın).
fn tekil() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos() as u64)
}

const RESIM_SINIRI: u64 = 50 << 20;

fn resim_dosyasi(yol: &Path) -> Result<Resim, String> {
    use std::io::Read;
    let f = std::fs::File::open(yol).map_err(|e| format!("Resim açılamadı: {e}"))?;
    let mut veri = Vec::new();
    f.take(RESIM_SINIRI + 1).read_to_end(&mut veri).map_err(|e| format!("Resim okunamadı: {e}"))?;
    if veri.len() as u64 > RESIM_SINIRI {
        return Err("Resim çok büyük (en çok 50 MB).".into());
    }
    let (uzanti, tur) = match image::guess_format(&veri) {
        Ok(image::ImageFormat::Png) => ("png", "image/png"),
        Ok(image::ImageFormat::Jpeg) => ("jpeg", "image/jpeg"),
        Ok(image::ImageFormat::Gif) => ("gif", "image/gif"),
        Ok(image::ImageFormat::Bmp) => ("bmp", "image/bmp"),
        _ => return Err("Bu resim biçimi desteklenmiyor (PNG, JPEG, GIF, BMP).".into()),
    };
    let (en, boy) = image::ImageReader::new(std::io::Cursor::new(&veri))
        .with_guessed_format()
        .ok()
        .and_then(|r| r.into_dimensions().ok())
        .ok_or("Resim bozuk.")?;
    // Sayfa genişliğine (kenar boşlukları içi) sığdır.
    let olcek = (614.0 / en as f32).min(1.0);
    let t = tekil();
    Ok(Resim {
        veri,
        en: en as f32 * olcek,
        boy: boy as f32 * olcek,
        kimlik: format!("rIdYzt{t:x}"),
        yeni: Some(YeniResim { ad: format!("yazit-{t:x}.{uzanti}"), icerik_turu: tur.into() }),
    })
}

fn resim_ekle_yoldan(ui: &Uygulama, yol: &Path) {
    match resim_dosyasi(yol) {
        Ok(r) => {
            let sira = (tekil() % 1_000_000_000) as u32 + 1000;
            let ad = yol.file_name().map(|a| a.to_string_lossy().into_owned()).unwrap_or_default();
            let ham = docx::resim_xml(&r.kimlik, sira, &ad, r.en, r.boy);
            let mut p = Paragraf::yeni_blok(BlokTuru::Resim, ham, Some(Rc::new(r)));
            p.hiza = Hiza::Orta;
            blok_koy(ui, p);
        }
        Err(e) => bildir(ui, e),
    }
}

/// İmlecin yerine (seçim varsa onun yerine) metin koyar.
fn metin_ekle(ui: &Uygulama, ek: &str) {
    let Some((i, mut p)) = satir(ui.get_aktif()) else { return };
    if !p.duz_mu() {
        let yeni = Paragraf { metin: ek.to_string(), ..Default::default() };
        model().insert(i + 1, veriye(&yeni));
        degisik_yap(ui, true);
        sayaci_guncelle(ui);
        odakla(ui, i + 1, ek.len() as i32);
        return;
    }
    let sinir = |b: i32| {
        let mut b = (b.max(0) as usize).min(p.metin.len());
        while !p.metin.is_char_boundary(b) {
            b -= 1;
        }
        b
    };
    let (a, c) = (sinir(ui.get_capa_bayt()), sinir(ui.get_imlec_bayt()));
    let (bas, son) = (a.min(c), a.max(c));
    p.metin.replace_range(bas..son, ek);
    model().set_row_data(i, veriye(&p));
    degisik_yap(ui, true);
    sayaci_guncelle(ui);
    odakla(ui, i, (bas + ek.len()) as i32);
}

fn blok_sil(ui: &Uygulama, i: i32) {
    let Some((i, p)) = satir(i) else { return };
    if p.tur != Tur::Blok {
        return;
    }
    let m = model();
    m.remove(i);
    if m.row_count() == 0 {
        m.push(veriye(&Paragraf::default()));
    }
    degisik_yap(ui, true);
    sayaci_guncelle(ui);
    odakla(ui, i.min(m.row_count() - 1), 0);
}

const AYLAR: [&str; 12] =
    ["Ocak", "Şubat", "Mart", "Nisan", "Mayıs", "Haziran", "Temmuz", "Ağustos", "Eylül", "Ekim", "Kasım", "Aralık"];
const GUNLER: [&str; 7] = ["Pazartesi", "Salı", "Çarşamba", "Perşembe", "Cuma", "Cumartesi", "Pazar"];

fn tarih_secenekleri() -> Vec<SharedString> {
    use chrono::{Datelike, Timelike};
    let n = chrono::Local::now();
    let ay = AYLAR[n.month0() as usize];
    let gun = GUNLER[n.weekday().num_days_from_monday() as usize];
    [
        format!("{:02}.{:02}.{}", n.day(), n.month(), n.year()),
        format!("{} {ay} {}", n.day(), n.year()),
        format!("{} {ay} {} {gun}", n.day(), n.year()),
        format!("{:02}:{:02}", n.hour(), n.minute()),
        format!("{:02}.{:02}.{} {:02}:{:02}", n.day(), n.month(), n.year(), n.hour(), n.minute()),
    ]
    .into_iter()
    .map(SharedString::from)
    .collect()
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
            YolModu::Resim => portal::resim_sec(),
            YolModu::Metin => portal::metin_sec(),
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
    let belge_yolu = durum(|d| d.yol.clone()).filter(|_| matches!(mod_, YolModu::Ac | YolModu::Kaydet));
    let baslangic = belge_yolu.unwrap_or_else(|| {
        let ev = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default();
        match mod_ {
            YolModu::Kaydet => ev.join("Adsız belge.docx"),
            YolModu::Resim => ev.join("Resimler/"),
            YolModu::Metin => ev.join("Belgeler/"),
            YolModu::Ac => ev.join(""),
        }
    });
    ui.set_yol_basligi(
        match mod_ {
            YolModu::Ac => "Belge aç",
            YolModu::Kaydet => "Farklı kaydet",
            YolModu::Resim => "Resim ekle",
            YolModu::Metin => "Dosyadan metin",
        }
        .into(),
    );
    ui.set_yol_metni(baslangic.display().to_string().into());
    ui.set_yol_penceresi(true);
}

fn yol_secildi(ui: &Uygulama, mod_: YolModu, yol: PathBuf) {
    match mod_ {
        YolModu::Ac => yoldan_ac(ui, yol),
        YolModu::Kaydet => yola_kaydet(ui, yol),
        YolModu::Resim => resim_ekle_yoldan(ui, &yol),
        YolModu::Metin => ekle::dosyadan_metin(ui, &yol),
    }
}

fn yol_onay(ui: &Uygulama, metin: &str) {
    let metin = metin.trim();
    if metin.is_empty() {
        return;
    }
    let yol = genislet(metin);
    let mod_ = durum(|d| d.yol_modu);
    if mod_ != YolModu::Kaydet && !yol.is_file() {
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
            kaynak: None,
            ekler: Vec::new(),
            ust: Bilgi::default(),
            alt: Bilgi::default(),
            duzenlenen: None,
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
    // Menü satırının işleyicisi bitmeden satırı yok etmemek için bir sonraki
    // olay döngüsünde (satır `tur`a bağlı; değişince menüden kalkar).
    bagla!(on_kilidi_ac, |ui, i: i32| {
        let zayif = ui.as_weak();
        slint::Timer::single_shot(Duration::ZERO, move || {
            if let Some(ui) = zayif.upgrade() {
                kilidi_ac(&ui, i);
            }
        });
    });
    bagla!(on_korumaliya_dokunuldu, |ui, i: i32| {
        if let Some((_, p)) = satir(i) {
            bildir(&ui, korumali_aciklama(&p));
        }
    });
    bagla!(on_degisti, |ui, i: i32, _metin: SharedString| {
        // Salt okunur bölümde araç çubuğu komutu (kes/yapıştır) bir şey değiştirmez.
        if satir(i).is_some_and(|(_, p)| !p.duz_mu()) {
            return;
        }
        degisik_yap(&ui, true);
        sayaci_guncelle(&ui);
    });
    bagla!(on_bicim, |ui, tur: SharedString, deger: i32| bicimle(&ui, &tur, deger));
    bagla!(on_blok_ekle, |ui, tur: i32| blok_ekle(&ui, tur));
    bagla!(on_resim_ekle, |ui| secici_ac(&ui, YolModu::Resim));
    bagla!(on_metin_ekle, |ui, ek: SharedString| metin_ekle(&ui, &ek));
    // Menü satırı yok edilmeden önce işleyici bitsin (bkz. kilidi_ac).
    bagla!(on_blok_sil, |ui, i: i32| {
        let zayif = ui.as_weak();
        slint::Timer::single_shot(Duration::ZERO, move || {
            if let Some(ui) = zayif.upgrade() {
                blok_sil(&ui, i);
            }
        });
    });
    ekle::bagla(&ui);
    bagla!(on_dosyadan_metin, |ui| secici_ac(&ui, YolModu::Metin));
    bagla!(on_tarihleri_hazirla, |ui| ui.set_tarihler(ModelRc::new(VecModel::from(tarih_secenekleri()))));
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
