//! Ekle sekmesinin nesneleri (şekil, grafik, metin kutusu, yazı sanatı,
//! denklem, form denetimleri), büyük harf, üst/alt bilgi ve sayfa numarası,
//! dosyadan metin; nesne düzenleme penceresi.

use bacak_sdk::dil::{tr, trf};
use std::path::Path;
use std::rc::Rc;

use slint::{Color, ComponentHandle, ModelRc, SharedString, VecModel};

use super::{
    araya, bildir, blok_koy, degisik_yap, durum, kaldir, koy, odakla, satir_sayisi, sayaci_guncelle, satir, tekil, CizimParca, CizimYazi,
    Uygulama,
};
use crate::belge::{self, Bilgi, BlokTuru, Hiza, Nesne, Ozgun, Paragraf, Resim, Tur, YeniResim};
use crate::nesne::{self, Cizim, CizimTuru, Grafik, GrafikTuru, PALET};
use crate::{denklem, docx, dosya};

/// Düzenleme penceresinde ne düzenleniyor.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Duzen {
    Nesne(usize),
    /// Üst (true) ya da alt bilgi.
    Bilgi(bool),
    /// Açılan kutuya listede olmayan değer.
    ListeDeger(usize),
    /// Tasarım sekmesinden özel filigran metni.
    Filigran,
    /// Yeni (None) ya da var olan yorumun metni.
    Yorum(Option<u32>),
    /// Yoruma yanıt (üst yorumun kimliği).
    Yanit(u32),
    /// Değişiklik ve yorum yazarının adı.
    Yazar,
}

/// Slint modeline giden görünüm.
pub struct Gorunum {
    /// 0 çizim/grafik, 1 denklem, 2 onay kutusu, 3 liste
    pub tur: i32,
    pub metin: String,
    pub deger: String,
    pub isaretli: bool,
    pub en: f32,
    pub boy: f32,
    pub parcalar: Vec<CizimParca>,
    pub yazilar: Vec<CizimYazi>,
    pub secenekler: Vec<SharedString>,
}

fn renk(r: Option<u32>) -> Color {
    match r {
        Some(r) => Color::from_rgb_u8((r >> 16) as u8, (r >> 8) as u8, r as u8),
        None => Color::from_argb_u8(0, 0, 0, 0),
    }
}

fn cizime(p: Vec<nesne::Parca>, y: Vec<nesne::Yazi>) -> (Vec<CizimParca>, Vec<CizimYazi>) {
    let parcalar = p
        .into_iter()
        .map(|p| CizimParca { yol: p.yol.into(), dolgu: renk(p.dolgu), cizgi: renk(p.cizgi), kalinlik: p.kalinlik })
        .collect();
    let yazilar = y
        .into_iter()
        .map(|y| CizimYazi {
            x: y.x,
            y: y.y,
            en: y.en,
            boy: y.boy,
            metin: y.metin.into(),
            punto: y.punto,
            renk: renk(Some(y.renk)),
            kalin: y.kalin,
            italik: y.italik,
            hiza: y.hiza,
            golge: y.golge,
            kontur: renk(y.kontur),
            kontur_var: y.kontur.is_some(),
            bos: y.bos,
        })
        .collect();
    (parcalar, yazilar)
}

pub fn gorunum(n: Option<&Nesne>) -> Gorunum {
    let mut g = Gorunum {
        tur: 0,
        metin: String::new(),
        deger: String::new(),
        isaretli: false,
        en: 0.0,
        boy: 0.0,
        parcalar: Vec::new(),
        yazilar: Vec::new(),
        secenekler: Vec::new(),
    };
    match n {
        None => {}
        Some(Nesne::Cizim(c)) => {
            (g.parcalar, g.yazilar) = { let (p, y) = c.cizim(); cizime(p, y) };
            (g.en, g.boy) = (c.en, c.boy);
        }
        Some(Nesne::Grafik(gr)) => {
            (g.parcalar, g.yazilar) = { let (p, y) = gr.cizim(); cizime(p, y) };
            (g.en, g.boy) = (nesne::GRAFIK_EN, nesne::GRAFIK_BOY);
        }
        Some(Nesne::Denklem(d)) => {
            g.tur = 1;
            g.metin = if d.trim().is_empty() { tr("Denklem yazmak için dokunun").into() } else { denklem::gorunum(d) };
        }
        Some(Nesne::Onay { isaretli, etiket }) => {
            g.tur = 2;
            g.metin = etiket.clone();
            g.isaretli = *isaretli;
        }
        Some(Nesne::Liste { etiket, secenekler, secili, .. }) => {
            g.tur = 3;
            g.metin = etiket.clone();
            g.deger = if secili.is_empty() { tr("Bir öğe seçin").into() } else { secili.clone() };
            g.secenekler = secenekler.iter().map(|s| s.as_str().into()).collect();
        }
        Some(Nesne::Alan { tarih, etiket, deger }) => {
            g.tur = 4;
            g.metin = etiket.clone();
            g.deger = if deger.is_empty() { nesne::alan_yonergesi(*tarih).into() } else { deger.clone() };
            g.isaretli = *tarih;
        }
    }
    g
}

fn sira() -> u32 {
    (tekil() % 1_000_000_000) as u32 + 1000
}

/// Grafiğe yeni ilişki ve parça adı verir (kayıtta parça eklenir).
fn grafik_yenile(g: &mut Grafik) {
    let t = tekil();
    g.kimlik = format!("rIdYztG{t:x}");
    g.yeni = Some(format!("yazit-grafik-{t:x}.xml"));
}

fn nesne_koy(ui: &Uygulama, n: Nesne, duzenle: bool) {
    let ham = n.xml(sira());
    let mut p = Paragraf::nesne_blogu(n, ham);
    p.hiza = Hiza::Orta;
    let yer = blok_koy(ui, p);
    if duzenle {
        duzenle_ac(ui, yer);
    }
}

/// Bloğun nesnesini değiştirir; özgün XML yeniden üretilir.
fn nesne_guncelle(ui: &Uygulama, i: usize, n: Nesne) {
    let Some((i, mut p)) = satir(i as i32) else { return };
    let onceki = p.ozgun.first().map(|o| o.onceki.clone()).unwrap_or_default();
    p.etiket = n.ad().into();
    p.ozgun = vec![Rc::new(Ozgun { ham: n.xml(sira()), onceki, ..Default::default() })];
    p.nesne = Some(Rc::new(n));
    koy(i, p);
    degisik_yap(ui, true);
    sayaci_guncelle(ui);
}

/// Pencere kapanınca imleç nesnenin ardındaki paragrafa gider: sonraki ekleme
/// nesnenin altına düşer.
fn ardina_odakla(ui: &Uygulama, i: usize) {
    match satir(i as i32 + 1) {
        Some((k, p)) if p.duz_mu() => odakla(ui, k, 0),
        _ if satir(i as i32).is_some() => odakla(ui, i, 0),
        _ => {}
    }
}

fn nesne(i: usize) -> Option<Nesne> {
    satir(i as i32).and_then(|(_, p)| p.nesne.as_deref().cloned())
}

// ---------------------------------------------------------------- düzenleme penceresi

#[derive(Default)]
struct Pencere {
    baslik: &'static str,
    ipucu: String,
    metin_etiket: &'static str,
    metin: String,
    cok: bool,
    liste_etiket: &'static str,
    liste: String,
    renk: i32,
    boyut: i32,
    hiza: i32,
    semboller: bool,
}

fn pencere_ac(ui: &Uygulama, duzen: Duzen, p: Pencere) {
    durum(|d| d.duzenlenen = Some(duzen));
    ui.set_dz_baslik(p.baslik.into());
    ui.set_dz_ipucu(p.ipucu.into());
    ui.set_dz_metin_etiket(p.metin_etiket.into());
    ui.set_dz_metin(p.metin.into());
    ui.set_dz_cok(p.cok);
    ui.set_dz_liste_etiket(p.liste_etiket.into());
    ui.set_dz_liste(p.liste.into());
    ui.set_dz_renk(p.renk);
    ui.set_dz_boyut(p.boyut);
    ui.set_dz_hiza(p.hiza);
    ui.set_dz_semboller(p.semboller);
    ui.set_dz_acik(true);
}

fn hiza_sira(h: Hiza) -> i32 {
    match h {
        Hiza::Orta => 1,
        Hiza::Sag => 2,
        _ => 0,
    }
}

fn duzenle_ac(ui: &Uygulama, i: usize) {
    let Some(n) = nesne(i) else { return };
    let yok = Pencere { renk: -1, boyut: -1, hiza: -1, ..Default::default() };
    let p = match n {
        Nesne::Cizim(c) => match c.tur {
            CizimTuru::Sekil => Pencere {
                baslik: tr("Şekli düzenle"),
                metin_etiket: if nesne::cizgi_mi(c.geo) { "" } else { tr("Şeklin içindeki yazı") },
                metin: c.metin.clone(),
                renk: PALET.iter().position(|p| Some(*p) == c.dolgu.or(c.cizgi)).map_or(0, |k| k as i32),
                boyut: c.boyut_sirasi() as i32,
                ..yok
            },
            CizimTuru::Kutu => Pencere { baslik: tr("Metin kutusu"), metin_etiket: tr("Kutudaki metin"), metin: c.metin, cok: true, ..yok },
            CizimTuru::Sanat => Pencere { baslik: tr("Yazı sanatı"), metin_etiket: tr("Yazı"), metin: c.metin, cok: true, ..yok },
        },
        Nesne::Grafik(g) => Pencere {
            baslik: tr("Grafik verisi"),
            ipucu: tr("Her satıra bir etiket ve değer yazın, örneğin “Ocak: 12”.").into(),
            metin_etiket: tr("Başlık"),
            metin: g.baslik.clone(),
            liste_etiket: tr("Veriler"),
            liste: g.veri_metni(),
            ..yok
        },
        Nesne::Denklem(d) => Pencere {
            baslik: tr("Denklem"),
            ipucu: tr("^ üs, _ alt simge, / kesir, √ kök, ( ) gruplama. Örnek: x=(-b±√(b^2-4ac))/(2a)").into(),
            metin_etiket: tr("Denklem"),
            metin: d,
            semboller: true,
            ..yok
        },
        Nesne::Onay { etiket, .. } => Pencere { baslik: tr("Onay kutusu"), metin_etiket: tr("Kutunun yanındaki yazı"), metin: etiket, ..yok },
        Nesne::Liste { kutu, etiket, secenekler, .. } => Pencere {
            baslik: if kutu { tr("Açılan kutu") } else { tr("Açılır liste") },
            ipucu: if kutu { tr("Seçeneklerden biri seçilir ya da başka bir değer yazılabilir.") } else { tr("Yalnız seçeneklerden biri seçilebilir.") }.into(),
            metin_etiket: tr("Etiket"),
            metin: etiket,
            liste_etiket: tr("Seçenekler (her satıra bir tane)"),
            liste: secenekler.join("\n"),
            ..yok
        },
        Nesne::Alan { tarih, etiket, .. } => Pencere {
            baslik: if tarih { tr("Tarih alanı") } else { tr("Metin alanı") },
            ipucu: tr("Alanın önündeki yazı. Alanı doldurmak için kutusuna dokunun.").into(),
            metin_etiket: tr("Etiket"),
            metin: etiket,
            ..yok
        },
    };
    pencere_ac(ui, Duzen::Nesne(i), p);
}

fn dz_kapat(ui: &Uygulama) {
    ui.set_dz_acik(false);
    durum(|d| d.duzenlenen = None);
}

/// Boş bırakılan yeni denklem bloğu kaldırılır.
fn bos_denklemi_sil(ui: &Uygulama, i: usize) {
    if matches!(nesne(i), Some(Nesne::Denklem(d)) if d.trim().is_empty()) {
        crate::yazim::blok_sil(ui, i);
    }
}

fn dz_tamam(ui: &Uygulama) {
    let Some(duzen) = durum(|d| d.duzenlenen) else { return dz_kapat(ui) };
    let metin = ui.get_dz_metin().to_string();
    let liste = ui.get_dz_liste().to_string();
    dz_kapat(ui);
    match duzen {
        Duzen::Nesne(i) => {
            let Some(n) = nesne(i) else { return };
            let yeni = match n {
                Nesne::Cizim(mut c) => {
                    if c.tur == CizimTuru::Sekil {
                        c.metin = metin.trim().to_string();
                        let r = PALET[ui.get_dz_renk().clamp(0, 7) as usize];
                        let kopya = Cizim::sekil(c.geo, r, ui.get_dz_boyut().clamp(0, 2) as usize);
                        (c.dolgu, c.cizgi, c.en, c.boy) = (kopya.dolgu, kopya.cizgi, kopya.en, kopya.boy);
                    } else {
                        c.metin_degistir(metin.trim_end().to_string());
                    }
                    Nesne::Cizim(c)
                }
                Nesne::Grafik(mut g) => {
                    let (e, d) = Grafik::veriyi_oku(&liste);
                    if e.is_empty() {
                        bildir(ui, tr("Veri okunamadı: her satıra “Etiket: değer” yazın. Önceki veri korundu."));
                    } else {
                        (g.etiketler, g.degerler) = (e, d);
                    }
                    g.baslik = metin.trim().to_string();
                    grafik_yenile(&mut g);
                    Nesne::Grafik(g)
                }
                Nesne::Denklem(_) => {
                    if metin.trim().is_empty() {
                        crate::yazim::blok_sil(ui, i);
                        return;
                    }
                    Nesne::Denklem(metin.trim().to_string())
                }
                Nesne::Onay { isaretli, .. } => Nesne::Onay { isaretli, etiket: metin.trim().to_string() },
                Nesne::Liste { kutu, secili, .. } => {
                    let secenekler: Vec<String> = liste.lines().map(str::trim).filter(|s| !s.is_empty()).map(String::from).collect();
                    let secili = if kutu || secenekler.contains(&secili) { secili } else { String::new() };
                    Nesne::Liste { kutu, etiket: metin.trim().to_string(), secenekler, secili }
                }
                Nesne::Alan { tarih, deger, .. } => Nesne::Alan { tarih, etiket: metin.trim().to_string(), deger },
            };
            nesne_guncelle(ui, i, yeni);
            ardina_odakla(ui, i);
        }
        Duzen::Bilgi(ust) => {
            let hiza = match ui.get_dz_hiza() {
                1 => Hiza::Orta,
                2 => Hiza::Sag,
                _ => Hiza::Sol,
            };
            durum(|d| {
                let b = if ust { &mut d.ust } else { &mut d.alt };
                b.metin = metin.trim().to_string();
                b.hiza = hiza;
                b.degisti = true;
            });
            bilgi_degisti(ui);
        }
        Duzen::Filigran => crate::tasarim::filigran_koy(ui, &metin),
        Duzen::Yorum(k) => crate::izleme::yorum_yazildi(ui, k, &metin),
        Duzen::Yanit(k) => crate::izleme::yanit_yazildi(ui, k, &metin),
        Duzen::Yazar => crate::izleme::yazar_koy(ui, &metin),
        Duzen::ListeDeger(i) => match nesne(i) {
            Some(Nesne::Liste { kutu, etiket, secenekler, .. }) => {
                nesne_guncelle(ui, i, Nesne::Liste { kutu, etiket, secenekler, secili: metin.trim().to_string() });
            }
            Some(Nesne::Alan { tarih, etiket, .. }) => {
                let mut deger = metin.trim().replace('\n', " ");
                if tarih && !deger.is_empty() {
                    match nesne::iso_tarih(&deger) {
                        Some(iso) => deger = format!("{}.{}.{}", &iso[8..10], &iso[5..7], &iso[..4]),
                        None => {
                            bildir(ui, tr("Tarih gg.aa.yyyy biçiminde olmalı (örnek: 10.12.2026)."));
                            return;
                        }
                    }
                }
                nesne_guncelle(ui, i, Nesne::Alan { tarih, etiket, deger });
            }
            _ => {}
        },
    }
}

// ---------------------------------------------------------------- üst/alt bilgi

fn bilgi_degisti(ui: &Uygulama) {
    degisik_yap(ui, true);
    bilgileri_goster(ui);
}

pub fn bilgileri_goster(ui: &Uygulama) {
    let (ust, alt) = durum(|d| (d.ust.clone(), d.alt.clone()));
    let goster = |b: &Bilgi| -> (SharedString, i32, SharedString, i32) {
        (b.metin.as_str().into(), hiza_sira(b.hiza), b.numara_metni().into(), b.numara.map_or(1, hiza_sira))
    };
    let (m, h, n, nh) = goster(&ust);
    ui.set_ust_metin(m);
    ui.set_ust_hiza(h);
    ui.set_ust_no(n);
    ui.set_ust_no_hiza(nh);
    ui.set_ust_no_bicim(ust.bicim.min(3) as i32);
    ui.set_ust_ilk(ust.ilk_sayfa as i32);
    let (m, h, n, nh) = goster(&alt);
    ui.set_alt_metin(m);
    ui.set_alt_hiza(h);
    ui.set_alt_no(n);
    ui.set_alt_no_hiza(nh);
    ui.set_alt_no_bicim(alt.bicim.min(3) as i32);
    ui.set_alt_ilk(alt.ilk_sayfa as i32);
}

fn bilgi_duzenle(ui: &Uygulama, ust: bool) {
    let b = durum(|d| if ust { d.ust.clone() } else { d.alt.clone() });
    let kaynakli = durum(|d| d.kaynak.is_some()) && !b.degisti;
    pencere_ac(
        ui,
        Duzen::Bilgi(ust),
        Pencere {
            baslik: if ust { tr("Üst bilgi") } else { tr("Alt bilgi") },
            ipucu: trf("Her sayfanın {} görünür.{}", &[&if ust { tr("üstünde") } else { tr("altında") }, &if kaynakli { tr(" Değiştirirseniz belgenin özgün bilgisinin yerine bu yazılır.") } else { "" }]),
            metin_etiket: tr("Yazı"),
            metin: b.metin.clone(),
            hiza: hiza_sira(b.hiza),
            renk: -1,
            boyut: -1,
            ..Default::default()
        },
    );
}

/// Tek metin kutulu pencere (yorum, yazar adı).
pub fn metin_sor(ui: &Uygulama, duzen: Duzen, baslik: &'static str, ipucu: &str, etiket: &'static str, metin: String) {
    pencere_ac(
        ui,
        duzen,
        Pencere { baslik, ipucu: ipucu.into(), metin_etiket: etiket, metin, cok: matches!(duzen, Duzen::Yorum(_) | Duzen::Yanit(_)), renk: -1, boyut: -1, hiza: -1, ..Default::default() },
    );
}

/// Tasarım sekmesi: kendi filigran metni.
pub fn filigran_sor(ui: &Uygulama) {
    let simdiki = durum(|d| d.ust.filigran.as_ref().map(|f| f.metin.clone())).unwrap_or_default();
    pencere_ac(
        ui,
        Duzen::Filigran,
        Pencere {
            baslik: tr("Filigran"),
            ipucu: tr("Her sayfanın ortasında soluk görünür. Boş bırakırsanız filigran kaldırılır.").into(),
            metin_etiket: tr("Yazı"),
            metin: simdiki,
            renk: -1,
            boyut: -1,
            hiza: -1,
            ..Default::default()
        },
    );
}

/// 0-2 üstte sol/orta/sağ, 3-5 altta; -1 kaldır.
fn sayfa_numarasi(ui: &Uygulama, konum: i32) {
    durum(|d| {
        let onceki = (d.ust.numara, d.alt.numara);
        let hizalar = [Hiza::Sol, Hiza::Orta, Hiza::Sag];
        let (u, a) = match konum {
            0..=2 => (Some(hizalar[konum as usize]), None),
            3..=5 => (None, Some(hizalar[konum as usize - 3])),
            _ => (None, None),
        };
        let bicim = d.ust.bicim.max(d.alt.bicim);
        if onceki.0 != u {
            d.ust.numara = u;
            d.ust.degisti = true;
        }
        if onceki.1 != a {
            d.alt.numara = a;
            d.alt.degisti = true;
        }
        d.ust.bicim = bicim;
        d.alt.bicim = bicim;
    });
    bilgi_degisti(ui);
}

fn numara_bicimi(ui: &Uygulama, b: i32) {
    durum(|d| {
        if d.ust.numara.is_none() && d.alt.numara.is_none() {
            d.alt.numara = Some(Hiza::Orta);
        }
        for bilgi in [&mut d.ust, &mut d.alt] {
            bilgi.bicim = b.clamp(0, 3) as usize;
            if bilgi.numara.is_some() {
                bilgi.degisti = true;
            }
        }
    });
    bilgi_degisti(ui);
}

// ---------------------------------------------------------------- büyük harf

fn buyuk_harf(ui: &Uygulama, tur: i32) {
    let Some((i, mut p)) = satir(ui.get_aktif()) else { return };
    if !p.duz_mu() {
        bildir(ui, tr("Büyük harf yalnız metin paragrafına uygulanır."));
        return;
    }
    if tur == 0 {
        p.buyuk_kaldir();
    } else {
        if p.harf.is_empty() {
            let Some(c) = p.metin.chars().next().filter(|c| c.is_alphanumeric()) else {
                bildir(ui, tr("Paragraf bir harfle başlamıyor."));
                return;
            };
            p.harf = c.to_string();
            p.aralik_sil(0..c.len_utf8());
        }
        p.buyuk = tur.clamp(1, 2) as u8;
    }
    koy(i, p);
    degisik_yap(ui, true);
    odakla(ui, i, 0);
}

// ---------------------------------------------------------------- dosyadan metin

fn resim_veriden(r: &Resim) -> Option<Resim> {
    let (uzanti, tur) = match image::guess_format(&r.veri).ok()? {
        image::ImageFormat::Png => ("png", "image/png"),
        image::ImageFormat::Jpeg => ("jpeg", "image/jpeg"),
        image::ImageFormat::Gif => ("gif", "image/gif"),
        image::ImageFormat::Bmp => ("bmp", "image/bmp"),
        _ => return None,
    };
    let t = tekil();
    Some(Resim {
        veri: r.veri.clone(),
        en: r.en,
        boy: r.boy,
        kimlik: format!("rIdYzt{t:x}"),
        yeni: Some(YeniResim { ad: format!("yazit-{t:x}.{uzanti}"), icerik_turu: tur.into() }),
    })
}

/// Başka bir belgenin içeriğini imlecin olduğu yere ekler. Paket bağları
/// (stil, ilişki) taşınamadığından metin ve Yazıt'ın tanıdığı biçim alınır.
pub fn dosyadan_metin(ui: &Uygulama, yol: &Path) {
    let belge = match dosya::ac(yol, None) {
        Ok(a) => a.belge,
        Err(dosya::AcHata::ParolaGerekli) => return bildir(ui, tr("Bu belge parolayla şifreli: önce kendisini açın.")),
        Err(e) => return bildir(ui, e.to_string()),
    };
    let (mut atlanan, mut sade) = (0, 0);
    let mut yeniler: Vec<Paragraf> = Vec::new();
    for p in belge.paragraflar {
        match (p.tur, p.blok) {
            (Tur::Blok, BlokTuru::Resim) => match p.resim.as_deref().and_then(resim_veriden) {
                Some(r) => {
                    let ham = docx::resim_xml(&r.kimlik, sira(), tr("Resim"), r.en, r.boy);
                    let mut b = Paragraf::yeni_blok(BlokTuru::Resim, ham, Some(Rc::new(r)));
                    b.hiza = p.hiza;
                    yeniler.push(b);
                }
                None => atlanan += 1,
            },
            (Tur::Blok, BlokTuru::SayfaSonu) => yeniler.push(Paragraf::yeni_blok(BlokTuru::SayfaSonu, docx::sayfa_sonu_xml(), None)),
            (Tur::Blok, BlokTuru::Cizgi) => yeniler.push(Paragraf::yeni_blok(BlokTuru::Cizgi, docx::cizgi_xml(), None)),
            (Tur::Blok, BlokTuru::Nesne) => match p.nesne.as_deref().cloned() {
                Some(mut n) => {
                    if let Nesne::Grafik(g) = &mut n {
                        grafik_yenile(g);
                    }
                    let ham = n.xml(sira());
                    yeniler.push(Paragraf::nesne_blogu(n, ham));
                }
                None => atlanan += 1,
            },
            (Tur::Blok, _) => atlanan += 1,
            // Metni olmayan korumalı paragraf (birden çok resim…): boş satır olmasın.
            (Tur::Kilitli, _) if p.metin.trim().is_empty() => atlanan += 1,
            (tur, _) => {
                sade += usize::from(tur == Tur::Kilitli);
                yeniler.push(Paragraf {
                    metin: p.metin,
                    stil: p.stil,
                    hiza: p.hiza,
                    aralik: p.aralik,
                    duraklar: p.duraklar,
                    // Karakter biçimi kalır; başka paketin özgün satır özellikleri
                    // (stil başvurusu…) bu belgede anlamsız olabilir.
                    dilimler: p
                        .dilimler
                        .into_iter()
                        .map(|mut d| {
                            d.bicim.ozgun = None;
                            d
                        })
                        .collect(),
                    harf: p.harf,
                    buyuk: p.buyuk,
                    ..Default::default()
                });
            }
        }
    }
    if yeniler.is_empty() {
        return bildir(ui, tr("Dosyada eklenecek metin bulunamadı."));
    }
    let sayi = yeniler.len();
    let k = durum(|d| d.imlec);
    let (yer, son) = match satir(k.p as i32) {
        Some((i, p)) if p.duz_mu() && !p.metin.is_empty() => {
            let bayt = k.b.min(p.metin.len());
            let (ilk, ikinci) = belge::bol(&p, bayt);
            if bayt == 0 {
                (i, None)
            } else if bayt >= p.metin.len() {
                (i + 1, None)
            } else {
                koy(i, ilk);
                (i + 1, Some(ikinci))
            }
        }
        Some((i, p)) if p.duz_mu() => {
            // Boş paragrafın yerine.
            kaldir(i);
            (i, None)
        }
        Some((i, _)) => (i + 1, None),
        None => (satir_sayisi(), None),
    };
    for (k, p) in yeniler.into_iter().enumerate() {
        araya(yer + k, p);
    }
    if let Some(ikinci) = son {
        araya(yer + sayi, ikinci);
    }
    if satir_sayisi() == 0 {
        araya(0, Paragraf::default());
    }
    degisik_yap(ui, true);
    sayaci_guncelle(ui);
    let hedef = (yer + sayi - 1).min(satir_sayisi() - 1);
    let bayt = satir(hedef as i32).map_or(0, |(_, p)| p.metin.len() as i32);
    odakla(ui, hedef, bayt);
    let mut ileti = trf("{} paragraf eklendi.", &[&sayi]);
    if sade > 0 {
        ileti.push_str(&trf(" {} paragraf yalnız metin olarak alındı.", &[&sade]));
    }
    if atlanan > 0 {
        ileti.push_str(&trf(" {} bölüm (tablo, resim vb.) alınamadı.", &[&atlanan]));
    }
    bildir(ui, ileti);
}

// ---------------------------------------------------------------- bağlama

pub fn bagla(ui: &Uygulama) {
    ui.set_sekil_yollari(ModelRc::new(VecModel::from(
        (0..nesne::SEKILLER.len()).map(|g| SharedString::from(nesne::onizleme(g))).collect::<Vec<_>>(),
    )));
    ui.set_sekil_adlari(ModelRc::new(VecModel::from(
        nesne::SEKILLER.iter().map(|s| SharedString::from(tr(s.0))).collect::<Vec<_>>(),
    )));
    ui.set_denklem_adlari(ModelRc::new(VecModel::from(
        denklem::HAZIR.iter().map(|d| SharedString::from(tr(d.0))).collect::<Vec<_>>(),
    )));
    ui.set_denklem_gorunumleri(ModelRc::new(VecModel::from(
        denklem::HAZIR.iter().map(|d| SharedString::from(denklem::gorunum(d.1))).collect::<Vec<_>>(),
    )));
    ui.set_palet(ModelRc::new(VecModel::from(PALET.iter().map(|r| renk(Some(*r))).collect::<Vec<_>>())));

    macro_rules! bag {
        ($kayit:ident, |$ui:ident $(, $a:ident : $t:ty)*| $govde:expr) => {{
            let zayif = ui.as_weak();
            ui.$kayit(move |$($a: $t),*| {
                let $ui = zayif.unwrap();
                $govde
            });
        }};
    }
    bag!(on_sekil_ekle, |ui, geo: i32| {
        let geo = (geo.max(0) as usize).min(nesne::SEKILLER.len() - 1);
        nesne_koy(&ui, Nesne::Cizim(Cizim::sekil(geo, PALET[0], 1)), false);
    });
    bag!(on_grafik_ekle, |ui, tur: i32| {
        let mut g = Grafik::ornek(GrafikTuru::HEPSI[(tur.max(0) as usize).min(5)]);
        grafik_yenile(&mut g);
        nesne_koy(&ui, Nesne::Grafik(g), true);
    });
    bag!(on_kutu_ekle, |ui, stil: i32| {
        let stil = (stil.max(0) as usize).min(nesne::KUTULAR.len() - 1);
        nesne_koy(&ui, Nesne::Cizim(Cizim::kutu(stil, tr("Metninizi buraya yazın.").into())), true);
    });
    bag!(on_sanat_ekle, |ui, stil: i32| {
        let stil = (stil.max(0) as usize).min(nesne::SANATLAR.len() - 1);
        nesne_koy(&ui, Nesne::Cizim(Cizim::sanat(stil, tr("Yazı Sanatı").into())), true);
    });
    bag!(on_denklem_ekle, |ui, k: i32| {
        match usize::try_from(k).ok().and_then(|k| denklem::HAZIR.get(k)) {
            Some((_, d)) => nesne_koy(&ui, Nesne::Denklem(d.to_string()), false),
            None => nesne_koy(&ui, Nesne::Denklem(String::new()), true),
        }
    });
    bag!(on_onay_ekle, |ui| nesne_koy(&ui, Nesne::Onay { isaretli: false, etiket: tr("Seçenek").into() }, true));
    bag!(on_alan_ekle, |ui, tarih: bool| {
        nesne_koy(&ui, Nesne::Alan { tarih, etiket: if tarih { tr("Tarih") } else { tr("Adı Soyadı") }.into(), deger: String::new() }, true);
    });
    bag!(on_alan_doldur, |ui, i: i32| {
        let Some(Nesne::Alan { tarih, deger, .. }) = nesne(i.max(0) as usize) else { return };
        let deger = if tarih && deger.is_empty() { bugun() } else { deger };
        pencere_ac(
            &ui,
            Duzen::ListeDeger(i as usize),
            Pencere {
                baslik: if tarih { tr("Tarih") } else { tr("Alanı doldur") },
                ipucu: if tarih { tr("gg.aa.yyyy biçiminde (örnek: 10.12.2026).") } else { "" }.into(),
                metin_etiket: tr("Değer"),
                metin: deger,
                renk: -1,
                boyut: -1,
                hiza: -1,
                ..Default::default()
            },
        );
    });
    bag!(on_liste_ekle, |ui, kutu: bool| {
        let secenekler = [tr("Birinci seçenek"), tr("İkinci seçenek"), tr("Üçüncü seçenek")].map(String::from).to_vec();
        nesne_koy(&ui, Nesne::Liste { kutu, etiket: tr("Seçim").into(), secenekler, secili: String::new() }, true);
    });
    bag!(on_nesne_duzenle, |ui, i: i32| {
        // Menü satırının işleyicisi bitsin (bkz. kilidi_ac).
        let zayif = ui.as_weak();
        slint::Timer::single_shot(std::time::Duration::ZERO, move || {
            if let Some(ui) = zayif.upgrade() {
                duzenle_ac(&ui, i.max(0) as usize);
            }
        });
    });
    bag!(on_onay_degistir, |ui, i: i32| {
        if let Some(Nesne::Onay { isaretli, etiket }) = nesne(i.max(0) as usize) {
            nesne_guncelle(&ui, i as usize, Nesne::Onay { isaretli: !isaretli, etiket });
        }
    });
    bag!(on_liste_sec, |ui, i: i32, deger: SharedString| {
        if let Some(Nesne::Liste { kutu, etiket, secenekler, .. }) = nesne(i.max(0) as usize) {
            nesne_guncelle(&ui, i as usize, Nesne::Liste { kutu, etiket, secenekler, secili: deger.to_string() });
        }
    });
    bag!(on_liste_baska, |ui, i: i32| {
        let Some(Nesne::Liste { secili, .. }) = nesne(i.max(0) as usize) else { return };
        pencere_ac(
            &ui,
            Duzen::ListeDeger(i as usize),
            Pencere { baslik: tr("Başka değer"), metin_etiket: tr("Değer"), metin: secili, renk: -1, boyut: -1, hiza: -1, ..Default::default() },
        );
    });
    bag!(on_buyuk_harf, |ui, tur: i32| buyuk_harf(&ui, tur));
    bag!(on_sayfa_numarasi, |ui, konum: i32| sayfa_numarasi(&ui, konum));
    bag!(on_numara_bicimi, |ui, b: i32| numara_bicimi(&ui, b));
    bag!(on_bilgi_duzenle, |ui, ust: bool| bilgi_duzenle(&ui, ust));
    bag!(on_dz_tamam, |ui| dz_tamam(&ui));
    bag!(on_dz_iptal, |ui| {
        let duzen = durum(|d| d.duzenlenen);
        dz_kapat(&ui);
        if let Some(Duzen::Nesne(i)) = duzen {
            bos_denklemi_sil(&ui, i);
            ardina_odakla(&ui, i);
        }
    });
}

/// Bugünün tarihi (gg.aa.yyyy, yerel saat).
fn bugun() -> String {
    std::process::Command::new("date").arg("+%d.%m.%Y").output().ok().map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string()).filter(|s| s.len() == 10).unwrap_or_default()
}
