//! Yazıt — BacakOS için Rust ve Slint ile yazılmış native kelime işlemci.

mod ajanda;
mod ayarlar;
mod belge;
mod cizelge;
mod sayfala;
mod izleme;
mod imla;
mod liste;
mod kenarlik;
mod birlestir;
mod bolum;
mod heceleme;
mod boyaci;
mod sablon;
mod denklem;
mod docx;
mod odt;
mod udf;
mod odt_sifre;
mod diller;
mod dosya;
mod cizim;
mod bul;
mod tasarim;
mod bicim;
mod gorunum;
mod ofis_sifre;
mod koruma;
mod kuantum;
mod kaynakca;
mod duzen;
mod eimza;
mod ekle;
mod nesne;
mod dosya_penceresi;
mod uzun_bas;
mod yazim;
mod yazdir;
mod tablo;
mod takvim;
mod sekme;
mod sunum;
mod zeka;

use bacak_sdk::dil::{tr, trf};
use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::Duration;

use slint::{ComponentHandle, Model, ModelRc, SharedString, VecModel};

use belge::{Belge, Bicim, Bilgi, BlokTuru, Hiza, Kaynak, Paragraf, Resim, Stil, Tur, YeniResim};
use yazim::Konum;

slint::include_modules!();

/// Kaydedilmemiş değişiklik sorusundan sonra yapılacak iş.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Eylem {
    /// Pencereyi kapat (kaydedilmemiş sekmeler sırayla sorulur).
    Kapat,
    /// Etkin sekmeyi kapat.
    SekmeKapat,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum YolModu {
    Ac,
    Kaydet,
    Resim,
    /// Dosyadan metin ekle.
    Metin,
    /// Kişi ekle (açık anahtar dosyası).
    AnahtarAl,
    /// Açık anahtarımı dışa aktar.
    AnahtarVer,
    /// Yazdır penceresinden PDF olarak kaydet.
    Pdf,
    /// Hesap Tablosu: farklı kaydet (.xlsx, .csv).
    TabloKaydet,
    /// Sunum: farklı kaydet (.pptx, .odp).
    SunumKaydet,
    /// Sunum: PDF olarak kaydet.
    SunumPdf,
    /// Sunum: resim ekle.
    SunumResim,
    /// Hesap Tablosu: resim ekle.
    TabloResim,
    /// Sunum: slayt arka plan resmi.
    SunumArka,
    /// Sunum: ses ya da video ekle.
    SunumMedya,
    /// Adres mektup: veri dosyası (.xlsx, .csv).
    BirlestirVeri,
}

/// Belge bir anlık görüntüsü (geri al).
#[derive(Clone)]
struct Anlik {
    paragraflar: Vec<Paragraf>,
    sayfa: belge::Sayfa,
    ust: Bilgi,
    alt: Bilgi,
    yorumlar: Vec<belge::Yorum>,
    imlec: Konum,
    capa: Konum,
}

struct Durum {
    model: Rc<VecModel<ParagrafVeri>>,
    /// Belgenin kendisi; Slint modeli bunun görünüşüdür.
    paragraflar: Vec<Paragraf>,
    /// Metin paragraflarının dizimi (blokta `None`).
    dizimler: Vec<Option<duzen::Dizim>>,
    /// Liste etiketleri ("2.", "•"); `liste::etiketleri_yenile` günceller.
    etiketler: Vec<Option<String>>,
    /// Kenarlık kutusu bayrakları; `kenarlik::yenile` günceller.
    kenar_bayraklari: Vec<i32>,
    /// Satırların sütundaki yeri (y, boy; mantıksal piksel): sürükleyerek seçim.
    yerler: Vec<(f32, f32)>,
    /// Satırların sayfalamasız boyu (sayfalama bunu kullanır).
    dogal: Vec<f32>,
    yakinlik: f32,
    ekran: f32,
    imlec: Konum,
    capa: Konum,
    /// Yukarı/aşağı giderken korunan yatay konum.
    hedef_x: Option<f32>,
    /// İmleçte seçimsiz basılan K/İ/A: yazılacak metnin biçimi.
    yazi_bicimi: Option<Bicim>,
    /// Seçim kutusu gösterilen satırlar (seçim değişince temizlenir).
    secili: Vec<usize>,
    /// Yazıt içinden kopyalanan biçimli paragraflar ve düz metni.
    pano: Option<(String, Vec<Paragraf>)>,
    geri: Vec<Anlik>,
    ileri: Vec<Anlik>,
    /// Son değişiklikten sonraki hal: bir sonraki değişiklikte geri yığınına girer.
    son: Option<Anlik>,
    /// Art arda yazma tek geri alma adımıdır: son değişiklik yazmaydı ve
    /// imleç o zamandan beri elle taşınmadı.
    yazi_suruyor: bool,
    /// Şimdiki değişiklik tek harf yazma mı (`geri_kaydet` okur).
    yazi_bayragi: bool,
    yol: Option<PathBuf>,
    degisik: bool,
    /// Soru ya da kayıt bittikten sonra yapılacak iş.
    bekleyen: Option<Eylem>,
    bildiri_saati: slint::Timer,
    /// Açılan DOCX'in özgün paketi (korumalı kayıt).
    kaynak: Option<Rc<Kaynak>>,
    ust: Bilgi,
    alt: Bilgi,
    sayfa: belge::Sayfa,
    /// Düzenleme penceresinde ne düzenleniyor.
    duzenlenen: Option<ekle::Duzen>,
    /// Bul ve değiştir çubuğu.
    bul: bul::Bul,
    /// Kaydederken uygulanacak şifreleme.
    sifre: dosya::Sifre,
    /// Kaydederken ML-DSA ile imzala.
    imzala: bool,
    /// Word belge koruması (varsa belge salt okunur).
    koruma: Option<ofis_sifre::Koruma>,
    koruma_degisti: bool,
    /// Değişiklik izleme açık.
    izle: bool,
    /// Değişikliklerin ve yorumların yazarı.
    yazar: String,
    /// Bu izleme oturumunun (ekleme, silme) izleri: ardışık yazılanlar birleşsin.
    oturum_izi: Option<(Rc<belge::Iz>, Rc<belge::Iz>)>,
    yorumlar: Vec<belge::Yorum>,
    yorum_secili: Option<u32>,
    yorum_goster: bool,
    /// Kaydedilmemiş değişiklik sorusu hangi bölüm için.
    soru_tur: sekme::Tur,
    /// Seçili tablo hücresi: (paragraf, satır, hücre).
    hucre: Option<(usize, usize, usize)>,
}

thread_local! {
    static DURUM: RefCell<Option<Durum>> = const { RefCell::new(None) };
}

/// UI iş parçacığındaki durumla çalışır. Ödünç kısa tutulmalı: içinden Slint
/// geri çağrısı tetikleyen bir şey yapılmamalı.
/// Kilitli içeriğin etkin dildeki adı; docx.rs birden çok nedeni ", " ile birleştirir.
fn etiket_adi(etiket: &str) -> String {
    let ad = |e| match e {
        "yorum" => tr("yorum").to_string(),
        "dipnot" => tr("dipnot").to_string(),
        e => tr(e).to_string(),
    };
    let tam = tr(etiket);
    if tam != etiket { tam.to_string() } else { etiket.split(", ").map(ad).collect::<Vec<_>>().join(", ") }
}

fn durum<R>(f: impl FnOnce(&mut Durum) -> R) -> R {
    DURUM.with(|d| f(d.borrow_mut().as_mut().expect("durum kurulmadı")))
}

// ---------------------------------------------------------------- belge deposu

/// Metin alanının genişliği (mantıksal piksel, yakınlık 1): sayfanın yazı
/// alanından paragrafın girintileri (Slint satırıyla aynı hesap) düşülür.
pub(crate) fn metin_eni(p: &Paragraf) -> f32 {
    let mut en = tasarim::metin_alani();
    if p.tur == Tur::Kilitli || (p.tur == Tur::Blok && p.blok == BlokTuru::Genel) {
        en -= 16.0;
    }
    if p.stil == Stil::Alinti {
        en -= 32.0 + 3.0 + 8.0;
    }
    en -= liste::sol_pay(p);
    if p.buyuk != 0 && !p.harf.is_empty() {
        en -= harf_eni(p) + 8.0;
    }
    if p.duz_mu() {
        let (_, sag, ..) = tasarim::etkin(p);
        en -= (p.kutu_sol() + sag.max(0)) as f32 / belge::TWIP;
    }
    en.max(40.0)
}

/// Büyük harf sütunu (yakınlık 1).
pub(crate) fn harf_eni(p: &Paragraf) -> f32 {
    if p.buyuk == 0 || p.harf.is_empty() {
        return 0.0;
    }
    let kalin = p.bicim_konumda(0).kalin_mi(p.stil);
    duzen::olc(&p.harf, duzen::stil_boyu(p.stil) * 3.2, kalin).max(if p.buyuk == 2 { 44.0 } else { 0.0 }) + 6.0
}

/// Kendimizin dizdiği paragraf mı (çizilen bloklar değil).
fn metinli(p: &Paragraf) -> bool {
    !(p.tur == Tur::Blok && p.blok != BlokTuru::Genel)
}

pub(crate) fn dizim_kur(p: &Paragraf, yakinlik: f32, ekran: f32) -> Option<duzen::Dizim> {
    if !metinli(p) {
        return None;
    }
    let soluk = p.stil == Stil::Alinti || p.tur == Tur::Blok;
    let boy = if p.tur == Tur::Blok { 15.0 * 0.85 } else { duzen::stil_boyu(p.stil) };
    let g = duzen::Gorunus { boy, renk: if soluk { 0x595959 } else { 0x1a1c22 } };
    let mut d = duzen::diz(p, g, metin_eni(p) * yakinlik, yakinlik, ekran);
    d.dalgalar = imla::hatalar(p);
    Some(d)
}

/// Durumdaki `i` paragrafının Slint görünüşü.
fn veriye(d: &Durum, i: usize) -> ParagrafVeri {
    let p = &d.paragraflar[i];
    let (resim, resim_en, resim_boy) = match &p.resim {
        Some(r) => (gorsel(&r.veri), r.en, r.boy),
        None => (slint::Image::default(), 0.0, 0.0),
    };
    let g = ekle::gorunum(p.nesne.as_deref());
    let mut hucreler = Vec::new();
    let (goruntu, metin_en, metin_boy, satirlar) = match (d.dizimler.get(i).and_then(Option::as_ref), &p.tablo) {
        (_, Some(t)) if p.blok == BlokTuru::Tablo => {
            let y = cizelge::diz(t, metin_eni(p), d.yakinlik, d.ekran);
            hucreler = y
                .kutular
                .iter()
                .map(|k| HucreYeri { x: k.x, y: k.y, en: k.en, boy: k.boy, satir: k.satir as i32, hucre: k.hucre as i32 })
                .collect();
            (y.ciz(t), y.en, y.boy, Vec::new())
        }
        (Some(z), _) => {
            let satirlar = if p.tur == Tur::Blok { Vec::new() } else { z.satirlar().into_iter().map(|(y, boy)| SatirYeri { y, boy }).collect() };
            (z.ciz(), z.en, z.boy, satirlar)
        }
        (None, _) => (slint::Image::default(), 0.0, 0.0, Vec::new()),
    };
    // Sürekli satır numaralamasında ilk numara: önceki satırlar + 1.
    let satir_ilk = 1 + d.paragraflar[..i].iter().zip(&d.dizimler).map(|(p, z)| tasarim::numarali_satir(p, z.as_ref())).sum::<i32>();
    ParagrafVeri {
        stil: p.stil.sira(),
        hiza: p.hiza.sira(),
        goruntu,
        metin_en,
        metin_boy,
        secimler: ModelRc::new(VecModel::from(secim_kutulari(d, i))),
        bulunanlar: ModelRc::new(VecModel::from(bul::kutular(d, i))),
        tur: p.tur.sira(),
        etiket: etiket_adi(&p.etiket).into(),
        blok: p.blok.sira(),
        resim,
        resim_en: if p.nesne.is_some() { g.en } else { resim_en },
        resim_boy: if p.nesne.is_some() { g.boy } else { resim_boy },
        harf: p.harf.as_str().into(),
        buyuk: p.buyuk as i32,
        harf_en: harf_eni(p),
        nesne_tur: g.tur,
        nesne_metin: g.metin.into(),
        nesne_deger: g.deger.into(),
        isaretli: g.isaretli,
        parcalar: ModelRc::new(VecModel::from(g.parcalar)),
        yazilar: ModelRc::new(VecModel::from(g.yazilar)),
        secenekler: ModelRc::new(VecModel::from(g.secenekler)),
        satirlar: ModelRc::new(VecModel::from(satirlar)),
        satir_ilk,
        girinti_sol: p.kutu_sol() as f32 / belge::TWIP,
        isaret: d.etiketler.get(i).cloned().flatten().unwrap_or_default().into(),
        liste_sema: p.liste_bilgisi().map_or(-1, |l| l.sema as i32),
        kenar: d.kenar_bayraklari.get(i).copied().unwrap_or(0),
        kenar_renk: p.kenarlik.map_or(slint::Color::from_argb_u8(0, 0, 0, 0), |k| slint::Color::from_rgb_u8((k.renk >> 16) as u8, (k.renk >> 8) as u8, k.renk as u8)),
        kenar_kalin: p.kenarlik.as_ref().map_or(1.0, kenarlik::kalinlik_px),
        golge: p.kenarlik.and_then(|k| k.golge).map_or(slint::Color::from_argb_u8(0, 0, 0, 0), |g| slint::Color::from_rgb_u8((g >> 16) as u8, (g >> 8) as u8, g as u8)),
        girinti_sag: tasarim::etkin(p).1.max(0) as f32 / belge::TWIP,
        satir_kat: match p.aralik.satir {
            Some(belge::Satir::Kat(k)) => ((k * 100 + 120) / 240) as i32,
            _ => 0,
        },
        isaret_en: p.liste_bilgisi().map_or(16.0, liste::etiket_eni),
        liste_girinti: p.liste_bilgisi().map_or(0.0, |l| l.duzey.min(liste::EN_COK_DUZEY) as f32 * liste::DUZEY_GIRINTISI),
        bosluk_once: tasarim::etkin(p).2 as f32 / belge::TWIP,
        bosluk_sonra: tasarim::etkin(p).3 as f32 / belge::TWIP,
        hucreler: ModelRc::new(VecModel::from(hucreler)),
    }
}

/// `i` paragrafındaki seçim kutuları.
fn secim_kutulari(d: &Durum, i: usize) -> Vec<SecimKutu> {
    let (a, b) = yazim::sirala(d.imlec, d.capa);
    if a == b || i < a.p || i > b.p {
        return Vec::new();
    }
    let p = &d.paragraflar[i];
    let bas = if i == a.p { a.b } else { 0 };
    let son = if i == b.p { b.b } else { p.metin.len() };
    match d.dizimler.get(i).and_then(Option::as_ref) {
        Some(z) => {
            let mut k = z.secim(bas, son);
            // Paragraf sonu da seçiliyse (sonraki paragrafa uzanan seçim) boş satır görünsün.
            if k.is_empty() && i < b.p {
                let c = z.imlec(p.metin.len());
                k.push(duzen::Kutu { x: c.x, y: c.y, en: 6.0, boy: c.boy });
            }
            k.into_iter().map(|k| SecimKutu { x: k.x, y: k.y, en: k.en, boy: k.boy }).collect()
        }
        // Çizilen blok seçimin içindeyse işaret olarak boş olmayan bir liste.
        None => vec![SecimKutu::default()],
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

fn satir_sayisi() -> usize {
    durum(|d| d.paragraflar.len())
}

/// `i` paragrafının kopyası.
fn satir(i: i32) -> Option<(usize, Paragraf)> {
    let i = usize::try_from(i).ok()?;
    durum(|d| d.paragraflar.get(i).cloned()).map(|p| (i, p))
}

/// Paragrafı değiştirir (dizim ve görünüm yenilenir).
fn koy(i: usize, mut p: Paragraf) {
    p.duzelt();
    let (m, v) = durum(|d| {
        let z = dizim_kur(&p, d.yakinlik, d.ekran);
        d.paragraflar[i] = p;
        d.dizimler[i] = z;
        (d.model.clone(), veriye(d, i))
    });
    m.set_row_data(i, v);
    cizim::yenile_iste();
}

/// `i` sırasına paragraf ekler.
fn araya(i: usize, mut p: Paragraf) {
    p.duzelt();
    let (m, v) = durum(|d| {
        let z = dizim_kur(&p, d.yakinlik, d.ekran);
        d.paragraflar.insert(i, p);
        d.dizimler.insert(i, z);
        if i <= d.etiketler.len() {
            d.etiketler.insert(i, None);
        }
        if i <= d.kenar_bayraklari.len() {
            d.kenar_bayraklari.insert(i, 0);
        }
        if i <= d.yerler.len() {
            d.yerler.insert(i, (0.0, 0.0));
        }
        (d.model.clone(), veriye(d, i))
    });
    m.insert(i, v);
    cizim::yenile_iste();
}

fn kaldir(i: usize) {
    let m = durum(|d| {
        d.paragraflar.remove(i);
        d.dizimler.remove(i);
        if i < d.etiketler.len() {
            d.etiketler.remove(i);
        }
        if i < d.kenar_bayraklari.len() {
            d.kenar_bayraklari.remove(i);
        }
        if i < d.yerler.len() {
            d.yerler.remove(i);
        }
        d.model.clone()
    });
    m.remove(i);
    cizim::yenile_iste();
}

fn sona(p: Paragraf) {
    araya(satir_sayisi(), p);
}

/// Bütün belgeyi değiştirir.
fn hepsini_koy(mut liste: Vec<Paragraf>) {
    if liste.is_empty() {
        liste.push(Paragraf::default());
    }
    liste.iter_mut().for_each(Paragraf::duzelt);
    let (m, satirlar) = durum(|d| {
        d.dizimler = liste.iter().map(|p| dizim_kur(p, d.yakinlik, d.ekran)).collect();
        d.paragraflar = liste;
        d.etiketler = liste::etiketler(&d.paragraflar);
        d.kenar_bayraklari = kenarlik::bayraklar(&d.paragraflar);
        d.yerler.clear();
        d.secili.clear();
        let n = d.paragraflar.len();
        d.imlec = d.imlec.min_konum(n);
        d.capa = d.imlec;
        (d.model.clone(), (0..n).map(|i| veriye(d, i)).collect::<Vec<_>>())
    });
    m.set_vec(satirlar);
    cizim::yenile_iste();
}

/// Yakınlık ya da ekran ölçeği değişti: bütün paragraflar yeniden dizilir.
pub(crate) fn yeniden_diz() {
    let (m, satirlar) = durum(|d| {
        d.dizimler = d.paragraflar.iter().map(|p| dizim_kur(p, d.yakinlik, d.ekran)).collect();
        (d.model.clone(), (0..d.paragraflar.len()).map(|i| veriye(d, i)).collect::<Vec<_>>())
    });
    for (i, v) in satirlar.into_iter().enumerate() {
        m.set_row_data(i, v);
    }
    cizim::yenile_iste();
}

/// Yakınlık ya da ekran ölçeği değiştiyse paragraflar yeniden dizilir.
fn olcegi_denetle(ui: &Uygulama) {
    let (olcek, ekran) = (ui.get_olcek(), ui.window().scale_factor());
    let degisti = durum(|d| {
        let degisti = (d.yakinlik - olcek).abs() > 1e-4 || (d.ekran - ekran).abs() > 1e-4;
        d.yakinlik = olcek;
        d.ekran = ekran;
        degisti
    });
    if degisti {
        yeniden_diz();
        yazim::imleci_goster(ui);
    }
}

/// Belgenin düz metni (yapay zekâya bağlam): paragraflar ve nesnelerin yazısı.
pub(crate) fn belge_duz_metni() -> String {
    durum(|d| {
        d.paragraflar
            .iter()
            .map(|p| if metinli(p) { p.metin.clone() } else { p.nesne.as_ref().map(|n| n.duz_metin()).unwrap_or_default() })
            .collect::<Vec<_>>()
            .join("\n")
    })
}

fn belge_al() -> Belge {
    let mut b = Belge::yeni(durum(|d| d.paragraflar.clone()));
    b.kaynak = durum(|d| d.kaynak.clone());
    (b.ust, b.alt, b.sayfa) = durum(|d| (d.ust.clone(), d.alt.clone(), d.sayfa.clone()));
    (b.koruma, b.koruma_degisti) = durum(|d| (d.koruma.clone(), d.koruma_degisti));
    (b.yorumlar, b.izle) = durum(|d| (d.yorumlar.clone(), d.izle));
    b.heceleme = heceleme::acik();
    b
}

// ---------------------------------------------------------------- görünüm

/// İmleci `sira` paragrafının `bayt` konumuna koyar (seçim kalkar) ve
/// girdiye odak verir. `bayt < 0`: aynı paragraftaysa yerinde kalır, değilse sona.
fn odakla(ui: &Uygulama, sira: usize, bayt: i32) {
    let k = durum(|d| {
        let sira = sira.min(d.paragraflar.len().saturating_sub(1));
        let uzunluk = d.paragraflar.get(sira).map_or(0, |p| p.metin.len());
        let b = if bayt >= 0 {
            bayt as usize
        } else if d.imlec.p == sira {
            d.imlec.b
        } else {
            uzunluk
        };
        Konum { p: sira, b: belge::sinira_cek(&d.paragraflar[sira].metin, b) }
    });
    yazim::imlec_koy(ui, k, false);
    ui.set_odak_surum(ui.get_odak_surum().wrapping_add(1));
}

fn sayaci_guncelle(ui: &Uygulama) {
    let s = durum(|d| belge::sayac(&d.paragraflar));
    ui.set_sayac(trf("{} kelime  ·  {} karakter", &[&s.kelime, &s.karakter]).into());
}

/// Belge değişti: geri alma yığınına önceki hal girer.
fn degisik_yap(ui: &Uygulama, degisik: bool) {
    // Korumalı belgede değişiklik geri çevrilir.
    if degisik && durum(|d| d.koruma.is_some()) {
        yazim::son_hale_don(ui);
        bildir(ui, tr("Belge korumalı: düzenlemek için Koruma sekmesinden “Korumayı kaldır”ı seçin."));
        return;
    }
    if degisik {
        yazim::geri_kaydet();
    }
    let onceki = durum(|d| std::mem::replace(&mut d.degisik, degisik));
    ui.set_degisik(degisik);
    if onceki != degisik {
        sekme::goster(ui);
    }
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

fn belge_yukle(ui: &Uygulama, mut belge: Belge, yol: Option<PathBuf>) {
    let son = belge.sayfa.tur;
    bolum::etiketleri_yenile(&mut belge.paragraflar, son);
    durum(|d| {
        d.kaynak = belge.kaynak.clone();
        d.ust = belge.ust.clone();
        d.alt = belge.alt.clone();
        d.sayfa = belge.sayfa.clone();
        d.koruma = belge.koruma.clone();
        d.koruma_degisti = false;
        d.yorumlar = belge.yorumlar.clone();
        d.izle = belge.izle;
        heceleme::ayarla(belge.heceleme);
        d.oturum_izi = None;
        d.yorum_secili = None;
        d.sifre = dosya::Sifre::Yok;
        d.imzala = false;
        d.imlec = Konum::default();
        d.capa = Konum::default();
        d.geri.clear();
        d.ileri.clear();
        d.son = None;
        d.yazi_bicimi = None;
    });
    ekle::bilgileri_goster(ui);
    izleme::goster(ui);
    // Yazı alanı önce: paragraflar doğru enle dizilsin.
    tasarim::goster(ui);
    hepsini_koy(belge.paragraflar.clone());
    bul::yenile(ui);
    kaynakca::guncelle(ui);
    gorunum::basliklari_guncelle(ui);
    ui.set_dosya_adi(yol.as_deref().map_or_else(|| tr("Adsız belge").to_string(), dosya::ad).into());
    durum(|d| d.yol = yol);
    degisik_yap(ui, false);
    yazim::geri_baslat();
    sayaci_guncelle(ui);
    sekme::goster(ui);
    let ilk = belge.paragraflar.iter().position(Paragraf::duz_mu).unwrap_or(0);
    odakla(ui, ilk, 0);
    koruma::sifirla(ui);
    if let Some(ozet) = belge.korunan_ozeti() {
        bildir(
            ui,
            trf("Bu belgede Yazıt'ın düzenleyemediği içerik var ({}). Bu bölümler korunur, kaydedince olduğu gibi kalır.", &[&ozet]),
        );
    }
}

// ---------------------------------------------------------------- korumalı içerik

fn korumali_aciklama(p: &Paragraf) -> String {
    if p.tur == Tur::Blok && p.blok != BlokTuru::Genel {
        return trf("{} seçildi. Silmek için Sil tuşuna basın ya da uzun basıp “Sil”i seçin.", &[&etiket_adi(&p.etiket)]);
    }
    match p.tur {
        Tur::Blok => trf("{}: Yazıt'ta düzenlenemez, belgede olduğu gibi korunur.", &[&etiket_adi(&p.etiket)]),
        _ => trf("Bu paragrafta Yazıt'ın gösteremediği içerik var ({}). Düzenlemek için uzun basıp “Düzenlemeye aç”ı seçin.", &[&etiket_adi(&p.etiket)]),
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
    koy(i, p);
    odakla(ui, i, -1);
    bildir(ui, trf("Düzenlemeye açıldı. Bu paragrafı değiştirirseniz şunlar kaybolur: {}.", &[&neden]));
}

// ---------------------------------------------------------------- ekle

/// Bloğu imlecin olduğu yere koyar: paragrafın ortasındaysa paragraf bölünür.
/// Arkasına yazmaya devam etmek için boş paragraf yoksa açılır.
/// Dönen değer bloğun sırası.
fn blok_koy(ui: &Uygulama, blok: Paragraf) -> usize {
    let k = durum(|d| d.imlec);
    let Some((i, p)) = satir(k.p as i32) else {
        sona(blok);
        sona(Paragraf::default());
        let n = satir_sayisi();
        degisik_yap(ui, true);
        odakla(ui, n - 1, 0);
        return n - 2;
    };
    let bayt = k.b.min(p.metin.len());
    let yer = if !p.duz_mu() || (bayt >= p.metin.len() && !p.metin.is_empty()) {
        i + 1
    } else if bayt == 0 || p.metin.is_empty() {
        i
    } else {
        let (ilk, ikinci) = belge::bol(&p, bayt);
        koy(i, ilk);
        araya(i + 1, ikinci);
        i + 1
    };
    araya(yer, blok);
    let sonraki = satir(yer as i32 + 1).map(|(_, p)| p);
    if !sonraki.is_some_and(|p| p.duz_mu()) {
        araya(yer + 1, Paragraf::default());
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
    let f = std::fs::File::open(yol).map_err(|e| trf("Resim açılamadı: {}", &[&e]))?;
    let mut veri = Vec::new();
    f.take(RESIM_SINIRI + 1).read_to_end(&mut veri).map_err(|e| trf("Resim okunamadı: {}", &[&e]))?;
    if veri.len() as u64 > RESIM_SINIRI {
        return Err(tr("Resim çok büyük (en çok 50 MB).").into());
    }
    let (uzanti, tur) = match image::guess_format(&veri) {
        Ok(image::ImageFormat::Png) => ("png", "image/png"),
        Ok(image::ImageFormat::Jpeg) => ("jpeg", "image/jpeg"),
        Ok(image::ImageFormat::Gif) => ("gif", "image/gif"),
        Ok(image::ImageFormat::Bmp) => ("bmp", "image/bmp"),
        _ => return Err(tr("Bu resim biçimi desteklenmiyor (PNG, JPEG, GIF, BMP).").into()),
    };
    let (en, boy) = image::ImageReader::new(std::io::Cursor::new(&veri))
        .with_guessed_format()
        .ok()
        .and_then(|r| r.into_dimensions().ok())
        .ok_or(tr("Resim bozuk."))?;
    // Sayfa genişliğine (kenar boşlukları içi) sığdır.
    let olcek = (tasarim::metin_alani() / en as f32).min(1.0);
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

use tablo::gorunus::{AYLAR, GUNLER};

fn tarih_secenekleri() -> Vec<SharedString> {
    use chrono::{Datelike, Timelike};
    let n = chrono::Local::now();
    let ay = tr(AYLAR[n.month0() as usize]);
    let gun = tr(GUNLER[n.weekday().num_days_from_monday() as usize]);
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
    sekme::yeni(ui, sekme::Tur::Metin);
}

fn ac(ui: &Uygulama) {
    secici_ac(ui, YolModu::Ac);
}

fn yoldan_ac(ui: &Uygulama, yol: PathBuf) {
    match dosya::ac(&yol, None) {
        Ok(a) => acilisi_yukle(ui, a, yol),
        Err(dosya::AcHata::ParolaGerekli) => koruma::parola_sor(ui, yol),
        Err(e) => bildir(ui, e.to_string()),
    }
}

fn acilisi_yukle(ui: &Uygulama, a: dosya::Acilis, yol: PathBuf) {
    if sablon::sablon_dosyasi_mi(&yol) {
        // Şablon: adsız yeni belge (özgün dosyanın üzerine yazılmaz).
        return sekme::yeni_belgeyle(ui, a.belge);
    }
    sekme::yer_ac(ui, sekme::Tur::Metin);
    belge_yukle(ui, a.belge, Some(yol));
    koruma::acildi(ui, a.sifre, a.imza, a.eksik_alicilar);
    koruma::eimza_koy(ui, a.eimza);
    if let Some(b) = a.bilgi {
        bildir(ui, b);
    }
}

/// Kaydeder; yol yoksa önce sorar. Başarılı kayıttan sonra bekleyen eylemi yapar.
fn kaydet(ui: &Uygulama) {
    match durum(|d| d.yol.clone()) {
        // UDF yalnız okunur: özgün evrak değişmesin diye başka biçimde kaydedilir.
        Some(yol) if dosya::Bicim::yoldan(&yol) == dosya::Bicim::Udf => {
            bildir(ui, tr("UYAP evrakının (.udf) üzerine yazılmaz: Word, ODT ya da düz metin olarak kaydedin."));
            secici_ac(ui, YolModu::Kaydet);
        }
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
    let (sifre, imzala) = durum(|d| (d.sifre.clone(), d.imzala));
    match dosya::kaydet(&belge_al(), &yol, &sifre, imzala) {
        Ok(kayip) => {
            if !kayip.is_empty() {
                bildir(ui, trf("Kaydedildi; bu biçimde saklanamayanlar: {}.", &[&kayip.join(", ")]));
            }
            koruma::kaydedildi(ui);
            if sablon::sablon_dosyasi_mi(&yol) {
                sablon::listele(ui);
                if kayip.is_empty() {
                    bildir(ui, tr("Şablon kaydedildi: başlangıç ekranında “Şablondan başla” altında."));
                }
            }
            ui.set_dosya_adi(dosya::ad(&yol).into());
            durum(|d| d.yol = Some(yol));
            degisik_yap(ui, false);
            sekme::goster(ui);
            bekleyeni_yap(ui);
        }
        Err(e) => {
            durum(|d| d.bekleyen = None);
            bildir(ui, e);
        }
    }
}

/// Etkin sekmede değişiklik varsa soruyu gösterir ve eylemi bekletir; true dönerse çağıran durur.
fn soru_gerekli(ui: &Uygulama, eylem: Eylem) -> bool {
    let tur = sekme::etkin_tur().unwrap_or(sekme::Tur::Metin);
    let degisik = match tur {
        sekme::Tur::Tablo => tablo::degisik_mi(),
        sekme::Tur::Sunum => sunum::degisik_mi(),
        sekme::Tur::Metin => durum(|d| d.degisik),
    };
    if !degisik {
        return false;
    }
    durum(|d| {
        d.bekleyen = Some(eylem);
        d.soru_tur = tur;
    });
    let ad = match tur {
        sekme::Tur::Tablo => tablo::dosya_adi(),
        sekme::Tur::Sunum => sunum::dosya_adi(),
        sekme::Tur::Metin => ui.get_dosya_adi().to_string(),
    };
    ui.set_soru_adi(ad.into());
    ui.set_soru_penceresi(true);
    true
}

fn soru_cevap(ui: &Uygulama, cevap: i32) {
    ui.set_soru_penceresi(false);
    let tur = durum(|d| d.soru_tur);
    match cevap {
        0 if tur == sekme::Tur::Tablo => tablo_kaydet(ui),
        0 if tur == sekme::Tur::Sunum => sunum_kaydet(ui),
        0 => kaydet(ui),
        1 => {
            match tur {
                sekme::Tur::Tablo => {
                    tablo::degisikligi_unut();
                    sekme::goster(ui);
                }
                sekme::Tur::Sunum => {
                    sunum::degisikligi_unut();
                    sekme::goster(ui);
                }
                sekme::Tur::Metin => degisik_yap(ui, false),
            }
            bekleyeni_yap(ui);
        }
        _ => durum(|d| d.bekleyen = None),
    }
}

fn bekleyeni_yap(ui: &Uygulama) {
    match durum(|d| d.bekleyen.take()) {
        Some(Eylem::SekmeKapat) => sekme::etkini_kapat(ui),
        Some(Eylem::Kapat) => {
            if kapatilabilir(ui) {
                let _ = ui.hide();
                let _ = slint::quit_event_loop();
            }
        }
        None => {}
    }
}

/// Sekmenin × düğmesi.
fn sekme_kapat(ui: &Uygulama, i: usize) {
    sekme::sec(ui, i);
    if !soru_gerekli(ui, Eylem::SekmeKapat) {
        sekme::etkini_kapat(ui);
    }
}

/// Pencere kapanabilir mi: kaydedilmemiş sekme varsa ona geçip sorar.
fn kapatilabilir(ui: &Uygulama) -> bool {
    match sekme::degisik_sekme() {
        Some(i) => {
            sekme::sec(ui, i);
            !soru_gerekli(ui, Eylem::Kapat)
        }
        None => true,
    }
}

// ---------------------------------------------------------------- Hesap Tablosu dosyası

fn tablo_yeni(ui: &Uygulama) {
    sekme::yeni(ui, sekme::Tur::Tablo);
}

fn tablo_ac(ui: &Uygulama) {
    secici_ac(ui, YolModu::Ac);
}

fn tablo_kaydet(ui: &Uygulama) {
    match tablo::yol().filter(|y| tablo::tablo_dosyasi_mi(y)) {
        Some(y) => tablo_yola_kaydet(ui, y),
        None => secici_ac(ui, YolModu::TabloKaydet),
    }
}

fn tablo_farkli_kaydet(ui: &Uygulama) {
    secici_ac(ui, YolModu::TabloKaydet);
}

fn tablo_yola_kaydet(ui: &Uygulama, yol: PathBuf) {
    if tablo::yola_kaydet(ui, yol) {
        bekleyeni_yap(ui);
    } else {
        durum(|d| d.bekleyen = None);
    }
}

// ---------------------------------------------------------------- Sunum dosyası

fn sunum_kaydet(ui: &Uygulama) {
    match sunum::yol().filter(|y| sunum::sunum_dosyasi_mi(y)) {
        Some(y) => sunum_yola_kaydet(ui, y),
        None => secici_ac(ui, YolModu::SunumKaydet),
    }
}

fn sunum_yola_kaydet(ui: &Uygulama, yol: PathBuf) {
    if sunum::yola_kaydet(ui, yol) {
        bekleyeni_yap(ui);
    } else {
        durum(|d| d.bekleyen = None);
    }
}

/// Yazıt'ın dosya penceresini açar (konum, dosya adı ve biçim seçilir).
fn secici_ac(ui: &Uygulama, mod_: YolModu) {
    let bolum = ui.global::<Yazit>().get_bolum();
    let tablo = mod_ == YolModu::TabloKaydet || (mod_ == YolModu::Ac && bolum == 1);
    let sunu = matches!(mod_, YolModu::SunumKaydet | YolModu::SunumPdf) || (mod_ == YolModu::Ac && bolum == 2);
    let belge_yolu = if sunu {
        sunum::yol()
    } else if tablo {
        tablo::yol()
    } else if matches!(mod_, YolModu::SunumResim | YolModu::SunumArka | YolModu::TabloResim | YolModu::SunumMedya) {
        None
    } else {
        durum(|d| d.yol.clone())
    };
    let onerilen = match mod_ {
        YolModu::TabloKaydet => tablo::onerilen_ad(),
        YolModu::SunumKaydet => sunum::onerilen_ad(),
        YolModu::SunumPdf => sunum::onerilen_pdf_adi(),
        YolModu::Kaydet if belge_yolu.as_deref().is_some_and(|y| dosya::Bicim::yoldan(y) == dosya::Bicim::Udf) => {
            belge_yolu.as_deref().map(|y| dosya::ad(&y.with_extension("docx"))).unwrap_or_default()
        }
        YolModu::Kaydet => belge_yolu.as_deref().map(dosya::ad).unwrap_or_else(|| tr("Adsız belge.docx").into()),
        YolModu::Pdf => yazdir::onerilen_pdf_adi(),
        YolModu::AnahtarVer => koruma::onerilen_anahtar_adi(),
        _ => String::new(),
    };
    dosya_penceresi::ac(ui, mod_, belge_yolu, &onerilen);
}

fn yol_secildi(ui: &Uygulama, mod_: YolModu, yol: PathBuf) {
    match mod_ {
        YolModu::Ac if sekme::acik_sekmeye_gec(ui, &yol) => {}
        YolModu::Ac if tablo::tablo_dosyasi_mi(&yol) => tablo::yoldan_ac(ui, yol),
        YolModu::Ac if sunum::sunum_dosyasi_mi(&yol) => sunum::yoldan_ac(ui, yol),
        YolModu::SunumKaydet => sunum_yola_kaydet(ui, yol),
        YolModu::SunumPdf => sunum::pdf_yola(ui, &yol),
        YolModu::SunumResim => sunum::resim_ekle_yoldan(ui, &yol),
        YolModu::TabloResim => tablo::resim_ekle_yoldan(ui, &yol),
        YolModu::SunumArka => sunum::arka_resmi_yoldan(ui, &yol),
        YolModu::SunumMedya => sunum::medya_ekle_yoldan(ui, &yol),
        YolModu::Ac => yoldan_ac(ui, yol),
        YolModu::TabloKaydet => tablo_yola_kaydet(ui, yol),
        YolModu::Kaydet => yola_kaydet(ui, yol),
        YolModu::Resim => resim_ekle_yoldan(ui, &yol),
        YolModu::Metin => ekle::dosyadan_metin(ui, &yol),
        YolModu::AnahtarAl => koruma::kisi_ekle_yoldan(ui, &yol),
        YolModu::AnahtarVer => koruma::anahtar_ver_yola(ui, &yol),
        YolModu::Pdf => yazdir::pdf_yola(ui, &yol),
        YolModu::BirlestirVeri => birlestir::veri_yukle(ui, &yol),
    }
}

// ---------------------------------------------------------------- kurulum

fn main() -> Result<(), slint::PlatformError> {
    bacak_sdk::dil::baslat(diller::KATALOGLAR);
    // Dock ve uygulama menüsü pencereyi bu kimlikle .desktop dosyasına eşler.
    let _ = slint::set_xdg_app_id("yazit");

    let ui = Uygulama::new()?;
    gorunum::kur(&ui);
    tablo::kur(&ui);
    sunum::kur(&ui);
    sekme::kur(&ui);
    zeka::kur(&ui);
    takvim::kur(&ui);
    ajanda::kur(&ui);

    let satirlar = Rc::new(VecModel::<ParagrafVeri>::default());
    ui.set_paragraflar(ModelRc::from(satirlar.clone()));
    bicim::kur(&ui);
    DURUM.with(|d| {
        *d.borrow_mut() = Some(Durum {
            model: satirlar,
            paragraflar: Vec::new(),
            dizimler: Vec::new(),
            etiketler: Vec::new(),
            kenar_bayraklari: Vec::new(),
            yerler: Vec::new(),
            dogal: Vec::new(),
            yakinlik: 1.0,
            ekran: 1.0,
            imlec: Konum::default(),
            capa: Konum::default(),
            hedef_x: None,
            yazi_bicimi: None,
            secili: Vec::new(),
            pano: None,
            geri: Vec::new(),
            ileri: Vec::new(),
            son: None,
            yazi_suruyor: false,
            yazi_bayragi: false,
            yol: None,
            degisik: false,
            bekleyen: None,
            bildiri_saati: slint::Timer::default(),
            kaynak: None,
            ust: Bilgi::default(),
            alt: Bilgi::default(),
            sayfa: belge::Sayfa::default(),
            duzenlenen: None,
            hucre: None,
            bul: bul::Bul::default(),
            sifre: dosya::Sifre::Yok,
            imzala: false,
            koruma: None,
            koruma_degisti: false,
            izle: false,
            yazar: izleme::varsayilan_yazar(),
            oturum_izi: None,
            yorumlar: Vec::new(),
            yorum_secili: None,
            yorum_goster: true,
            soru_tur: sekme::Tur::Metin,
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
    bagla!(on_tus, |ui, metin: SharedString, shift: bool, ctrl: bool| yazim::tus(&ui, &metin, shift, ctrl));
    bagla!(on_yaz, |ui, metin: SharedString| yazim::yaz(&ui, &metin));
    bagla!(on_bas, |ui, i: i32, x: f32, y: f32, shift: bool| yazim::bas(&ui, i, x, y, shift));
    bagla!(on_surukle, |ui, i: i32, x: f32, y: f32| yazim::surukle(&ui, i, x, y));
    bagla!(on_cift_tik, |ui, i: i32, x: f32, y: f32| yazim::cift_tik(&ui, i, x, y));
    bagla!(on_imla, |ui, k: SharedString| imla::komut(&ui, &k));
    bagla!(on_liste, |ui, k: SharedString| liste::komut(&ui, &k));
    bagla!(on_boyaci, |ui| boyaci::al(&ui));
    bagla!(on_sablon, |ui, n: i32| sablon::ac(&ui, n));
    bagla!(on_adres_mektup, |ui, k: SharedString| birlestir::komut(&ui, &k));
    bagla!(on_sablon_kaydet, |ui| {
        let (yol, ad) = sablon::kaydet_oner();
        dosya_penceresi::ac(&ui, YolModu::Kaydet, Some(yol), &ad);
    });
    sablon::listele(&ui);
    bagla!(on_isaretler, |ui| {
        let acik = !duzen::isaretler_acik();
        duzen::isaretler_ayarla(acik);
        ui.set_isaretler_acik(acik);
        let _ = ayarlar::yaz("bicim-isaretleri", if acik { "1" } else { "0" });
        yeniden_diz();
    });
    bagla!(on_heceleme, |ui| {
        let acik = !heceleme::acik();
        heceleme::ayarla(acik);
        ui.set_heceleme_acik(acik);
        yeniden_diz();
        degisik_yap(&ui, true);
        bildir(&ui, if acik { tr("Otomatik heceleme açık: satır sonundaki kelimeler hecesinden bölünür.") } else { tr("Otomatik heceleme kapalı.") });
    });
    duzen::isaretler_ayarla(ayarlar::bayrak("bicim-isaretleri", false));
    ui.set_isaretler_acik(duzen::isaretler_acik());
    bagla!(on_birak, |ui| boyaci::birak(&ui));
    bagla!(on_kenar_komut, |ui, k: SharedString| kenarlik::komut(&ui, &k));
    ui.set_liste_ornekleri(ModelRc::new(VecModel::from(liste::ornekler())));
    ui.set_liste_semalari(ModelRc::new(VecModel::from(liste::SEMALAR.iter().map(|s| SharedString::from(*s)).collect::<Vec<_>>())));
    bagla!(on_sag_tik, |ui, i: i32, x: f32, y: f32| yazim::sag_tik(&ui, i, x, y));
    bagla!(on_tikla_satir, |ui, i: i32| yazim::tikla_satir(&ui, i));
    bagla!(on_hucre_sec, |ui, i: i32, r: i32, k: i32| cizelge::sec(&ui, i, r, k));
    bagla!(on_hucre_yaz, |ui, metin: SharedString| cizelge::yaz(&ui, &metin));
    bagla!(on_hucre_bitir, |ui| cizelge::bitir(&ui));
    bagla!(on_hucre_gec, |ui, ileri: bool| cizelge::gec(&ui, ileri));
    bagla!(on_tablo, |ui, k: SharedString| cizelge::komut(&ui, &k));
    bagla!(on_sona_git, |ui| yazim::sona_git(&ui));
    bagla!(on_komut, |ui, k: SharedString| yazim::komut(&ui, &k));
    bagla!(on_olcek_degisti, |ui, _olcek: f32| olcegi_denetle(&ui));
    ui.on_satir_yeri(|i, y, h, dogal| {
        let Ok(i) = usize::try_from(i) else { return };
        durum(|d| {
            let n = d.paragraflar.len();
            if d.yerler.len() < n {
                d.yerler.resize(n, (0.0, 0.0));
            }
            if d.dogal.len() != n {
                d.dogal.resize(n, 0.0);
            }
            if let Some(yer) = d.yerler.get_mut(i) {
                *yer = (y, h);
            }
            if let Some(b) = d.dogal.get_mut(i) {
                *b = dogal;
            }
        });
        cizim::yenile_iste();
        sayfala::iste();
    });
    sayfala::kur(&ui);
    bagla!(on_izleme, |ui, k: SharedString| izleme::komut(&ui, &k));
    izleme::goster(&ui);
    cizim::kur(&ui);
    bagla!(on_tasarim, |ui, tur: SharedString, deger: i32| tasarim::uygula(&ui, &tur, deger));
    bagla!(on_bul_ac, |ui| bul::ac(&ui));
    bagla!(on_bul_kapat, |ui| bul::kapat(&ui));
    bagla!(on_bul_ara, |ui, metin: SharedString| bul::metin(&ui, &metin));
    bagla!(on_bul_git, |ui, yon: i32| bul::git(&ui, yon));
    bagla!(on_bul_secenek, |ui, tur: SharedString| bul::secenek(&ui, &tur));
    bagla!(on_bul_degistir, |ui, yeni: SharedString| bul::degistir(&ui, &yeni));
    bagla!(on_bul_tumunu, |ui, yeni: SharedString| bul::tumunu_degistir(&ui, &yeni));
    bagla!(on_karakter, |ui, tur: SharedString, deger: i32| bicim::islem(&ui, &tur, deger));
    bagla!(on_kaynakca, |ui, k: SharedString| match k.as_str() {
        "icindekiler" => kaynakca::icindekiler_ekle(&ui),
        "icindekiler-yenile" => kaynakca::icindekiler_yenile(&ui),
        "icindekiler-kaldir" => kaynakca::icindekiler_kaldir(&ui),
        "dipnot" => kaynakca::not_ekle(&ui, false),
        "son-not" => kaynakca::not_ekle(&ui, true),
        "dipnotlara-git" => kaynakca::notlara_git(&ui, false),
        "son-notlara-git" => kaynakca::notlara_git(&ui, true),
        "notlari-sil" => kaynakca::notlari_sil(&ui),
        "kopru" => kaynakca::kopru_ac(&ui),
        "kopru-git" => kaynakca::kopru_git(&ui),
        "yer-imi" => kaynakca::yer_imi_ac(&ui),
        "resim-yazisi" => kaynakca::resim_yazisi_ac(&ui),
        "capraz" => kaynakca::capraz_ac(&ui),
        "figurler" => kaynakca::figurler_ac(&ui),
        "figurler-yenile" => kaynakca::figurler_yenile(&ui),
        _ => {}
    });
    bagla!(on_not_duzenle, |ui, sira: i32, bayt: i32| kaynakca::not_duzenle(&ui, sira, bayt));
    bagla!(on_gorunum, |ui, ne: SharedString| gorunum::islem(&ui, &ne));
    bagla!(on_yazdir, |ui, ne: SharedString| yazdir::islem(&ui, &ne));
    bagla!(on_baslik_sec, |ui, sira: i32| gorunum::baslik_sec(&ui, sira));
    bagla!(on_cetvel_kenar, |ui, tur: SharedString, px: f32| gorunum::cetvel_kenar(&ui, &tur, px));
    bagla!(on_koruma, |ui, ne: SharedString| koruma::islem(&ui, &ne));
    bagla!(on_kr_tamam, |ui| koruma::tamam(&ui));
    bagla!(on_kr_iptal, |ui| koruma::iptal(&ui));
    bagla!(on_kr_ek, |ui, n: i32| koruma::ek(&ui, n));
    bagla!(on_kr_kisi_sec, |ui, i: i32| koruma::kisi_sec(&ui, i));
    bagla!(on_kr_kisi_sil, |ui, i: i32| koruma::kisi_sil(&ui, i));
    bagla!(on_kd_tamam, |ui| kaynakca::tamam(&ui));
    bagla!(on_kd_iptal, |ui| kaynakca::iptal(&ui));
    bagla!(on_kd_ek, |ui, n: i32| kaynakca::ek(&ui, n));
    bagla!(on_kd_secenek_sec, |ui, n: i32| kaynakca::secenek(&ui, n));
    bagla!(on_aralik, |ui, tur: SharedString, yon: i32| tasarim::aralik_degistir(&ui, &tur, yon));
    bagla!(on_filigran_ozel, |ui| ekle::filigran_sor(&ui));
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
    bagla!(on_bicim, |ui, tur: SharedString, deger: i32| yazim::bicimle(&ui, &tur, deger));
    bagla!(on_blok_ekle, |ui, tur: i32| blok_ekle(&ui, tur));
    bagla!(on_bolum_ekle, |ui, tur: i32| bolum::ekle(&ui, belge::BolumTuru::HEPSI[tur.clamp(0, 3) as usize]));
    bagla!(on_resim_ekle, |ui| secici_ac(&ui, YolModu::Resim));
    bagla!(on_metin_ekle, |ui, ek: SharedString| {
        yazim::metin_koy(&ui, &ek, false, true);
        ui.set_odak_surum(ui.get_odak_surum().wrapping_add(1));
    });
    // Menü satırı yok edilmeden önce işleyici bitsin (bkz. kilidi_ac).
    bagla!(on_blok_sil, |ui, i: i32| {
        let zayif = ui.as_weak();
        slint::Timer::single_shot(Duration::ZERO, move || {
            if let Some(ui) = zayif.upgrade() {
                if let Ok(i) = usize::try_from(i) {
                    yazim::blok_sil(&ui, i);
                }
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
    bagla!(on_dp_yer_sec, |ui, i: i32| dosya_penceresi::yer_sec(&ui, i));
    bagla!(on_dp_oge_sec, |ui, i: i32| dosya_penceresi::oge_sec(&ui, i));
    bagla!(on_dp_yukari, |ui| dosya_penceresi::yukari(&ui));
    bagla!(on_dp_bicim_sec, |ui, i: i32| dosya_penceresi::bicim_sec(&ui, i));
    bagla!(on_dp_ad_degisti, |ui| dosya_penceresi::ad_degisti(&ui));
    bagla!(on_dp_yeni_klasor, |ui, ad: SharedString| dosya_penceresi::yeni_klasor(&ui, &ad));
    bagla!(on_dp_onay, |ui| dosya_penceresi::onay(&ui));
    bagla!(on_dp_vazgec, |ui| dosya_penceresi::vazgec(&ui));
    bagla!(on_soru_cevap, |ui, cevap: i32| soru_cevap(&ui, cevap));
    uzun_bas::bagla(&ui);
    imla::baslat(&ui);
    ui.set_cubuk_altta(ayarlar::cubuk_altta());
    bagla!(on_cubuk_konum, |ui, altta: bool| {
        if let Err(e) = ayarlar::cubuk_kaydet(altta) {
            bildir(&ui, trf("Ayar kaydedilemedi: {}", &[&e]));
        }
    });

    let zayif = ui.as_weak();
    ui.window().on_close_requested(move || {
        let ui = zayif.unwrap();
        if kapatilabilir(&ui) {
            slint::CloseRequestResponse::HideWindow
        } else {
            slint::CloseRequestResponse::KeepWindowShown
        }
    });

    // `yazit a.docx b.xlsx …`: her dosya kendi sekmesinde; olmayan .docx o yola
    // kaydedilecek boş belge. `--metin`/`--tablo`/`--sunum` boş belgeyle başlar,
    // `--ajanda` ajandayı açar.
    belge_yukle(&ui, Belge::default(), None);
    for arg in std::env::args_os().skip(1) {
        let yol = PathBuf::from(&arg);
        if arg == "--metin" {
            sekme::yeni(&ui, sekme::Tur::Metin);
        } else if arg == "--tablo" {
            sekme::yeni(&ui, sekme::Tur::Tablo);
        } else if arg == "--sunum" {
            sekme::yeni(&ui, sekme::Tur::Sunum);
        } else if arg == "--ajanda" {
            ajanda::ac(&ui);
        } else if sekme::acik_sekmeye_gec(&ui, &mutlak(&yol)) {
        } else if tablo::tablo_dosyasi_mi(&yol) {
            if yol.exists() {
                tablo::yoldan_ac(&ui, mutlak(&yol));
            } else {
                sekme::yeni(&ui, sekme::Tur::Tablo);
            }
        } else if sunum::sunum_dosyasi_mi(&yol) {
            if yol.exists() {
                sunum::yoldan_ac(&ui, mutlak(&yol));
            } else {
                sekme::yeni(&ui, sekme::Tur::Sunum);
            }
        } else if yol.exists() {
            yoldan_ac(&ui, mutlak(&yol));
        } else {
            sekme::yer_ac(&ui, sekme::Tur::Metin);
            belge_yukle(&ui, Belge::default(), Some(mutlak(&yol)));
            sekme::goster(&ui);
        }
    }
    bacak_sdk_slint::dil_bagla!(ui, BacakDil, |ui: Uygulama| {
        sablon::listele(&ui);
        bildir(&ui, tr("Dil değişti; bazı listeler Yazıt yeniden açılınca yenilenir.").to_string());
    });
    ui.global::<Yazit>().set_surum(bacak_sdk_slint::bacak_sdk::surum!().into());
    ui.global::<Yazit>().on_baglanti_ac(|a| bacak_sdk_slint::bacak_sdk::hakkinda::adres_ac(&a));
    // Dosyasız açılış (ya da hiçbiri açılamadı): önce Metin mi Hesap Tablosu mu seçilir.
    if sekme::bos_mu() {
        ui.global::<Yazit>().set_baslangic(true);
    }
    if satir_sayisi() == 0 {
        belge_yukle(&ui, Belge::default(), None);
    }
    // Pencere boyutlanmadan yapılan ilk odak, kutuyu görünür alana getirmek için
    // sayfayı kaydırır; pencere göründükten sonra yeniden odakla (tepeye döner).
    let zayif = ui.as_weak();
    slint::Timer::single_shot(Duration::from_millis(150), move || {
        if let Some(ui) = zayif.upgrade() {
            olcegi_denetle(&ui);
            // Seçim ekranında ya da Hesap Tablosu'nda ekran klavyesi açılmasın.
            if !ui.global::<Yazit>().get_baslangic() && ui.global::<Yazit>().get_bolum() == 0 {
                odakla(&ui, 0, 0);
            }
        }
    });

    ui.run()
}

fn mutlak(yol: &Path) -> PathBuf {
    std::path::absolute(yol).unwrap_or_else(|_| yol.to_path_buf())
}
