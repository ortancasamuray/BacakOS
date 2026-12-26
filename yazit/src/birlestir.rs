//! Adres mektup birleştirme: XLSX/CSV veri dosyasının ilk satırı alan
//! adlarıdır; belgedeki «Alan» yazıları her kayıt için değeriyle değişir ve
//! kayıtlar ayrı sayfalarda yeni bir belgede toplanır.

use bacak_sdk::dil::{tr, trf};
use std::cell::RefCell;
use std::path::Path;
use std::rc::Rc;

use slint::{ModelRc, SharedString, VecModel};

use crate::belge::{Belge, BlokTuru, Paragraf};
use crate::tablo::model::{Adres, Kitap};
use crate::{bildir, Uygulama};

pub struct Veri {
    pub ad: String,
    pub basliklar: Vec<String>,
    pub kayitlar: Vec<Vec<String>>,
}

thread_local! {
    static VERI: RefCell<Option<Rc<Veri>>> = const { RefCell::new(None) };
}

/// Kitabın ilk sayfası: ilk satır başlık, boş satırlar atlanır.
pub fn kitaptan(k: &Kitap, ad: &str) -> Result<Veri, String> {
    let s = k.sayfalar.first().ok_or(tr("Veri dosyasında sayfa yok."))?;
    let son = s.kullanilan().ok_or(tr("Veri dosyası boş."))?;
    let metin = |r: u32, c: u32| {
        let a = Adres { satir: r, sutun: c };
        let stil = s.hucre(a).map_or(0, |h| h.stil);
        crate::tablo::gorunus::bicimle(&k.deger(0, a), &k.stil(stil).sayi).metin.trim().to_string()
    };
    let mut basliklar: Vec<String> = (0..=son.sutun).map(|c| metin(0, c)).collect();
    while basliklar.last().is_some_and(String::is_empty) {
        basliklar.pop();
    }
    if basliklar.is_empty() {
        return Err(tr("İlk satırda alan adları (Ad, Soyad…) olmalı.").into());
    }
    for (i, b) in basliklar.iter_mut().enumerate() {
        if b.is_empty() {
            *b = crate::tablo::model::sutun_adi(i as u32);
        }
    }
    let kayitlar: Vec<Vec<String>> = (1..=son.satir)
        .map(|r| (0..basliklar.len() as u32).map(|c| metin(r, c)).collect::<Vec<_>>())
        .filter(|k| k.iter().any(|x| !x.is_empty()))
        .collect();
    if kayitlar.is_empty() {
        return Err(tr("Başlık satırının altında kayıt yok.").into());
    }
    Ok(Veri { ad: ad.to_string(), basliklar, kayitlar })
}

pub fn dosyadan(yol: &Path) -> Result<Veri, String> {
    let bayt = std::fs::read(yol).map_err(|e| trf("{} açılamadı: {}", &[&crate::dosya::ad(yol), &e]))?;
    let ad = crate::dosya::ad(yol);
    let uzanti = yol.extension().and_then(|e| e.to_str()).map(str::to_lowercase).unwrap_or_default();
    let kitap = if matches!(uzanti.as_str(), "csv" | "tsv" | "txt") {
        crate::tablo::csv::oku(&bayt, &ad)
    } else if uzanti == "ods" {
        crate::tablo::ods::oku(&bayt).map_err(|e| trf("{} okunamadı: {}", &[&ad, &e]))?.0
    } else {
        crate::tablo::xlsx::oku(&bayt).map_err(|e| trf("{} okunamadı: {}", &[&ad, &e]))?.kitap
    };
    kitaptan(&kitap, &ad)
}

fn arayuzu_guncelle(ui: &Uygulama) {
    let v = VERI.with(|x| x.borrow().clone());
    let (ad, alanlar, sayi) = match &v {
        Some(v) => (v.ad.clone(), v.basliklar.clone(), v.kayitlar.len() as i32),
        None => (String::new(), Vec::new(), 0),
    };
    ui.set_ab_dosya(ad.into());
    ui.set_ab_sayi(sayi);
    ui.set_ab_alanlar(ModelRc::new(VecModel::from(alanlar.into_iter().map(SharedString::from).collect::<Vec<_>>())));
}

pub fn veri_yukle(ui: &Uygulama, yol: &Path) {
    match dosyadan(yol) {
        Ok(v) => {
            bildir(ui, trf("{}: {} kayıt, {} alan. Alanları Adres mektup menüsünden ekleyin.", &[&v.ad, &v.kayitlar.len(), &v.basliklar.len()]));
            VERI.with(|x| *x.borrow_mut() = Some(Rc::new(v)));
        }
        Err(e) => bildir(ui, e),
    }
    arayuzu_guncelle(ui);
}

/// Paragraftaki «Alan» yazılarını kaydın değerleriyle değiştirir (biçim korunur).
pub fn doldur(p: &mut Paragraf, basliklar: &[String], kayit: &[String]) -> bool {
    let mut degisti = false;
    let mut ara = 0;
    while let Some(i) = p.metin[ara..].find('«').map(|i| i + ara) {
        let Some(j) = p.metin[i..].find('»').map(|j| i + j) else { break };
        let ad = p.metin[i + '«'.len_utf8()..j].trim().to_string();
        let son = j + '»'.len_utf8();
        match basliklar.iter().position(|b| b.eq_ignore_ascii_case(&ad) || crate::imla::kucuk(b) == crate::imla::kucuk(&ad)) {
            Some(k) => {
                let deger = kayit.get(k).cloned().unwrap_or_default();
                crate::bul::yerine(p, i..son, &deger);
                ara = i + deger.len();
                degisti = true;
            }
            None => ara = son,
        }
    }
    degisti
}

/// Belgenin her kayıt için doldurulmuş kopyaları, aralarında sayfa sonu.
pub fn birlesik(b: &Belge, v: &Veri) -> Belge {
    let mut ps = Vec::new();
    for (n, kayit) in v.kayitlar.iter().enumerate() {
        if n > 0 {
            ps.push(Paragraf::yeni_blok(BlokTuru::SayfaSonu, crate::docx::sayfa_sonu_xml(), None));
        }
        for p in &b.paragraflar {
            let mut p = p.clone();
            if let Some(t) = &p.tablo {
                let mut t = (**t).clone();
                let mut d = false;
                for s in &mut t.satirlar {
                    for h in &mut s.hucreler {
                        for hp in &mut h.paragraflar {
                            d |= doldur(hp, &v.basliklar, kayit);
                        }
                    }
                }
                if d {
                    p.tablo = Some(Rc::new(t));
                    p.ozgun.clear();
                }
            } else if p.duz_mu() {
                doldur(&mut p, &v.basliklar, kayit);
            }
            ps.push(p);
        }
    }
    let mut yeni = Belge::yeni(ps);
    (yeni.ust, yeni.alt, yeni.sayfa) = (b.ust.clone(), b.alt.clone(), b.sayfa.clone());
    yeni.sayfa.degisti = true;
    yeni
}

pub fn komut(ui: &Uygulama, k: &str) {
    match k {
        "veri" => crate::secici_ac(ui, crate::YolModu::BirlestirVeri),
        "kaldir" => {
            VERI.with(|x| *x.borrow_mut() = None);
            arayuzu_guncelle(ui);
        }
        "birlestir" => {
            let Some(v) = VERI.with(|x| x.borrow().clone()) else { return bildir(ui, tr("Önce veri dosyası seçin (XLSX ya da CSV).")) };
            let b = crate::belge_al();
            if !b.paragraflar.iter().any(|p| p.metin.contains('«')) && !b.paragraflar.iter().any(|p| p.tablo.is_some()) {
                return bildir(ui, tr("Belgede «Alan» yok: Adres mektup menüsünden alan ekleyin."));
            }
            let n = v.kayitlar.len();
            crate::sekme::yeni_belgeyle(ui, birlesik(&b, &v));
            bildir(ui, trf("{} kayıt birleştirildi: her biri ayrı sayfada. Yazdırabilir ya da PDF olarak kaydedebilirsiniz.", &[&n]));
        }
        _ => {
            if let Some(i) = k.strip_prefix("alan:").and_then(|n| n.parse::<usize>().ok()) {
                let ad = VERI.with(|x| x.borrow().as_ref().and_then(|v| v.basliklar.get(i).cloned()));
                if let Some(ad) = ad {
                    crate::yazim::metin_koy(ui, &format!("«{ad}»"), false, false);
                }
            }
        }
    }
}

#[cfg(test)]
mod testler {
    use super::*;

    #[test]
    fn csv_ile_birlestirme() {
        let k = crate::tablo::csv::oku("Ad;Soyad;Sınıf\nAli;Kaya;5-A\n;;\nAyşe;Demir;6-B\n".as_bytes(), "v.csv");
        let v = kitaptan(&k, "v.csv").unwrap();
        assert_eq!(v.basliklar, ["Ad", "Soyad", "Sınıf"]);
        assert_eq!(v.kayitlar.len(), 2);
        let mut p = Paragraf::yeni("Sayın «Ad» «SOYAD» («sınıf», «Yok»)");
        p.bicim_uygula(6..12, &|b| b.kalin = Some(true));
        let b = Belge::yeni(vec![p]);
        let m = birlesik(&b, &v);
        assert_eq!(m.paragraflar.len(), 3);
        assert_eq!(m.paragraflar[0].metin, "Sayın Ali Kaya (5-A, «Yok»)");
        assert_eq!(m.paragraflar[0].bicim_konumda(7).kalin, Some(true));
        assert_eq!(m.paragraflar[0].bicim_konumda(11).kalin, None);
        assert_eq!(m.paragraflar[1].blok, BlokTuru::SayfaSonu);
        assert_eq!(m.paragraflar[2].metin, "Sayın Ayşe Demir (6-B, «Yok»)");
        // Özgün XML'i olan (açılmış) belgede de doldurulan metin yazılır.
        let mut t = std::io::Cursor::new(Vec::new());
        crate::docx::yaz(&b, &mut t).unwrap();
        let acilan = crate::docx::oku(std::io::Cursor::new(t.into_inner())).unwrap();
        let mut t = std::io::Cursor::new(Vec::new());
        crate::docx::yaz(&birlesik(&acilan, &v), &mut t).unwrap();
        let geri = crate::docx::oku(std::io::Cursor::new(t.into_inner())).unwrap();
        let metinler: Vec<&str> = geri.paragraflar.iter().map(|p| p.metin.as_str()).collect();
        assert_eq!(metinler, ["Sayın Ali Kaya (5-A, «Yok»)", "", "Sayın Ayşe Demir (6-B, «Yok»)"]);
    }
}
