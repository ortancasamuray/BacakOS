//! Kaynakça sekmesi (Euro-Office'teki "Kaynakça"): içindekiler tablosu,
//! dipnot ve son not, köprü, yer imi, resim yazısı, çapraz referans ve
//! figürler tablosu. Hepsi DOCX'te Word'ün kendi öğeleridir.

use bacak_sdk::dil::{tr, trf};
use std::cell::RefCell;
use std::rc::Rc;

use slint::{ModelRc, SharedString, VecModel};

use crate::belge::{self, Alan, AlanTuru, Bicim, BlokTuru, Dikey, Hiza, Kopru, Not, Paragraf, Tur};
use crate::yazim::{sirala, Konum};
use crate::{bildir, durum, Uygulama};

/// Resim yazısı etiketleri.
// dil: tablo
pub const ETIKETLER: [&str; 3] = ["Şekil", "Tablo", "Denklem"];

/// Açık pencerenin işi.
enum Pencere {
    /// Köprü: paragraf, aralık; `var` düzenlenen köprü vardı.
    Kopru { p: usize, a: usize, b: usize, var: bool },
    YerImi,
    /// Not metni: paragraf, alan kimliği; `yeni` iptalde not silinir.
    Not { p: usize, kimlik: u64, yeni: bool },
    ResimYazisi,
    Capraz,
    Figurler,
}

thread_local! {
    static PENCERE: RefCell<Option<Pencere>> = const { RefCell::new(None) };
    /// Listedeki seçeneklerin hedefleri (yer imi adı / paragraf).
    static HEDEFLER: RefCell<Vec<Hedef>> = const { RefCell::new(Vec::new()) };
}

#[derive(Clone)]
enum Hedef {
    YerImi(String),
    Paragraf(usize),
}

// ---------------------------------------------------------------- güncelleme

/// Alan metinlerini (dipnot numarası, çapraz referans) günceller ve notlar
/// listesini yeniler. Her değişiklikten sonra (`bitti`) çağrılır.
pub fn guncelle(ui: &Uygulama) {
    let alanli = durum(|d| d.paragraflar.iter().any(|p| p.dilimler.iter().any(|x| x.bicim.alan.is_some())));
    if !alanli {
        if ui.get_notlar().row_count() > 0 {
            ui.set_notlar(ModelRc::default());
        }
        return;
    }
    let degisen = durum(|d| {
        let degisen = belge::alanlari_guncelle(&mut d.paragraflar);
        // Aynı paragraftaki imleç/çapa, kendinden önceki alanların uzunluk farkı kadar kayar.
        for (i, farklar) in &degisen {
            for k in [&mut d.imlec, &mut d.capa] {
                if k.p == *i {
                    let kay: isize = farklar.iter().filter(|(son, _)| *son <= k.b).map(|(_, f)| *f).sum();
                    k.b = (k.b as isize + kay).max(0) as usize;
                }
            }
        }
        degisen.into_iter().map(|(i, _)| (i, d.paragraflar[i].clone())).collect::<Vec<_>>()
    });
    for (i, p) in degisen {
        crate::koy(i, p);
    }
    notlari_goster(ui);
}

use slint::Model;

/// Sayfanın altındaki dipnot ve son not listesi.
fn notlari_goster(ui: &Uygulama) {
    let liste: Vec<crate::NotVeri> = durum(|d| {
        let mut v = Vec::new();
        for (i, p) in d.paragraflar.iter().enumerate() {
            for (r, b) in p.araliklar() {
                if let Some(AlanTuru::Not(n)) = b.alan.as_deref().map(|a| &a.tur) {
                    v.push(crate::NotVeri {
                        son: n.son,
                        no: p.metin[r.clone()].into(),
                        metin: if n.metin.trim().is_empty() { tr("(boş not)").into() } else { n.metin.as_str().into() },
                        sira: i as i32,
                        bayt: r.start as i32,
                    });
                }
            }
        }
        // Önce dipnotlar, sonra son notlar (belgedeki sırayla).
        v.sort_by_key(|n| n.son);
        v
    });
    ui.set_notlar(ModelRc::new(VecModel::from(liste)));
}

// ---------------------------------------------------------------- pencere

#[derive(Default)]
struct Kurulum {
    baslik: &'static str,
    ipucu: String,
    alan1_etiket: &'static str,
    alan1: String,
    cok: bool,
    alan2_etiket: &'static str,
    alan2: String,
    secenekler: Vec<&'static str>,
    secenek: i32,
    liste_etiket: &'static str,
    tamam: &'static str,
    ek1: &'static str,
    ek2: &'static str,
}

fn ac(ui: &Uygulama, is: Pencere, k: Kurulum) {
    PENCERE.with(|p| *p.borrow_mut() = Some(is));
    ui.set_kd_baslik(k.baslik.into());
    ui.set_kd_ipucu(k.ipucu.into());
    ui.set_kd_alan1_etiket(k.alan1_etiket.into());
    ui.set_kd_alan1(k.alan1.into());
    ui.set_kd_cok(k.cok);
    ui.set_kd_alan2_etiket(k.alan2_etiket.into());
    ui.set_kd_alan2(k.alan2.into());
    let s: Vec<SharedString> = k.secenekler.iter().map(|s| (*s).into()).collect();
    ui.set_kd_secenekler(ModelRc::new(VecModel::from(s)));
    ui.set_kd_secenek(k.secenek);
    ui.set_kd_liste_etiket(k.liste_etiket.into());
    ui.set_kd_tamam_metin(if k.tamam.is_empty() { tr("Tamam") } else { k.tamam }.into());
    ui.set_kd_ek1(k.ek1.into());
    ui.set_kd_ek2(k.ek2.into());
    ui.set_kd_acik(true);
}

fn liste_koy(ui: &Uygulama, ogeler: Vec<(String, Hedef)>, secili: i32) {
    let adlar: Vec<SharedString> = ogeler.iter().map(|(a, _)| a.as_str().into()).collect();
    HEDEFLER.with(|h| *h.borrow_mut() = ogeler.into_iter().map(|(_, h)| h).collect());
    ui.set_kd_liste(ModelRc::new(VecModel::from(adlar)));
    ui.set_kd_secili(secili);
}

fn secili_hedef(ui: &Uygulama) -> Option<Hedef> {
    let i = ui.get_kd_secili();
    HEDEFLER.with(|h| (i >= 0).then(|| h.borrow().get(i as usize).cloned()).flatten())
}

fn kapat(ui: &Uygulama) {
    PENCERE.with(|p| *p.borrow_mut() = None);
    ui.set_kd_acik(false);
    ui.set_kd_liste(ModelRc::default());
    ui.set_odak_surum(ui.get_odak_surum() + 1);
}

pub fn iptal(ui: &Uygulama) {
    // Yeni eklenen notun metni girilmeden vazgeçilirse not da gider.
    let is = PENCERE.with(|p| p.borrow_mut().take());
    if let Some(Pencere::Not { p, kimlik, yeni: true }) = is {
        alani_sil(p, kimlik);
        crate::yazim::bitti(ui, false);
    }
    kapat(ui);
}

/// Seçenek (çip) değişti: listeyi yeniler.
pub fn secenek(ui: &Uygulama, i: i32) {
    ui.set_kd_secenek(i);
    let is = PENCERE.with(|p| match p.borrow().as_ref() {
        Some(Pencere::Kopru { .. }) => 0,
        Some(Pencere::Capraz) => 1,
        _ => -1,
    });
    match is {
        0 => kopru_listesi(ui),
        1 => capraz_listesi(ui),
        _ => {}
    }
}

pub fn tamam(ui: &Uygulama) {
    let Some(is) = PENCERE.with(|p| p.borrow_mut().take()) else { return kapat(ui) };
    let a1 = ui.get_kd_alan1().to_string();
    let a2 = ui.get_kd_alan2().to_string();
    match is {
        Pencere::Kopru { p, a, b, .. } => kopru_uygula(ui, p, a, b, &a1, &a2),
        Pencere::YerImi => return yer_imi_ekle(ui, &a1),
        Pencere::Not { p, kimlik, .. } => not_yaz(ui, p, kimlik, &a1),
        Pencere::ResimYazisi => resim_yazisi_ekle(ui, ui.get_kd_secenek(), &a1),
        Pencere::Capraz => capraz_ekle(ui),
        Pencere::Figurler => {
            let e = tr(ETIKETLER[ui.get_kd_secenek().clamp(0, 2) as usize]);
            kapat(ui);
            return tablo_koy(ui, Some(e));
        }
    }
    kapat(ui);
}

/// Ek düğmeler (1: Git/Kaldır, 2: Sil).
pub fn ek(ui: &Uygulama, n: i32) {
    let is = PENCERE.with(|p| p.borrow_mut().take());
    match is {
        Some(Pencere::Kopru { p, a, b, var: true }) if n == 1 => {
            // Köprüyü kaldır: metin kalır.
            if let Some((_, mut par)) = crate::satir(p as i32) {
                par.bicim_uygula(a..b, &|bc| bc.kopru = None);
                crate::koy(p, par);
                crate::yazim::bitti(ui, false);
            }
            kapat(ui);
        }
        Some(Pencere::YerImi) => {
            PENCERE.with(|p| *p.borrow_mut() = Some(Pencere::YerImi));
            match (n, secili_hedef(ui)) {
                (1, Some(Hedef::YerImi(ad))) => {
                    kapat(ui);
                    yer_imine_git(ui, &ad);
                }
                (2, Some(Hedef::YerImi(ad))) => yer_imi_sil(ui, &ad),
                _ => bildir(ui, tr("Önce listeden bir yer imi seçin.")),
            }
        }
        Some(Pencere::Not { p, kimlik, .. }) if n == 2 => {
            alani_sil(p, kimlik);
            crate::yazim::bitti(ui, false);
            kapat(ui);
        }
        other => {
            PENCERE.with(|p| *p.borrow_mut() = other);
        }
    }
}

/// Paragraftaki alanı (kimliğiyle) siler.
fn alani_sil(p: usize, kimlik: u64) {
    let Some((_, mut par)) = crate::satir(p as i32) else { return };
    let r = par.araliklar().find(|(_, b)| b.alan.as_ref().is_some_and(|a| a.kimlik == kimlik)).map(|(r, _)| r);
    if let Some(r) = r {
        par.aralik_sil(r.clone());
        crate::koy(p, par);
        durum(|d| {
            for k in [&mut d.imlec, &mut d.capa] {
                if k.p == p && k.b >= r.end {
                    k.b -= r.len();
                } else if k.p == p && k.b > r.start {
                    k.b = r.start;
                }
            }
        });
    }
}

// ---------------------------------------------------------------- köprü

/// Belgedeki yer imleri (gizliler, `_` ile başlayanlar, hariç) ve paragrafları.
fn yer_imleri(gizli: bool) -> Vec<(String, usize)> {
    durum(|d| {
        let mut v = Vec::new();
        for (i, p) in d.paragraflar.iter().enumerate() {
            for ad in belge::paragraf_yer_imleri(p) {
                if (gizli || !ad.starts_with('_')) && !v.iter().any(|(a, _)| *a == ad) {
                    v.push((ad, i));
                }
            }
        }
        v
    })
}

/// İmleçteki köprünün aralığı (aynı köprülü ardışık dilimler).
fn kopru_araligi(p: &Paragraf, b: usize) -> Option<(usize, usize, Rc<Kopru>)> {
    let parcalar: Vec<_> = p.araliklar().collect();
    let k = parcalar.iter().position(|(r, bc)| bc.kopru.is_some() && r.start <= b && b <= r.end && !r.is_empty())?;
    let kopru = parcalar[k].1.kopru.clone()?;
    let ayni = |i: usize| parcalar[i].1.kopru.as_ref() == Some(&kopru);
    let mut bas = k;
    while bas > 0 && ayni(bas - 1) {
        bas -= 1;
    }
    let mut son = k;
    while son + 1 < parcalar.len() && ayni(son + 1) {
        son += 1;
    }
    Some((parcalar[bas].0.start, parcalar[son].0.end, kopru))
}

/// İmleç bir köprünün üstünde mi (bağlam menüsü).
pub fn imlecte_kopru() -> bool {
    durum(|d| d.paragraflar.get(d.imlec.p).and_then(|p| kopru_araligi(p, d.imlec.b)).is_some())
}

pub fn kopru_ac(ui: &Uygulama) {
    let (i, c) = crate::yazim::konum();
    let (a, b) = sirala(i, c);
    let Some((_, p)) = crate::satir(a.p as i32) else { return };
    if !p.duz_mu() {
        return bildir(ui, tr("Köprü yalnız düzenlenebilir paragrafa eklenir."));
    }
    let (bas, son, kopru) = match kopru_araligi(&p, a.b) {
        Some((x, y, k)) if a == b || (a.p == b.p && x <= a.b && b.b <= y) => (x, y, Some(k)),
        _ => (a.b, if a.p == b.p { b.b } else { p.metin.len() }, None),
    };
    let ic = kopru.as_ref().is_some_and(|k| k.adres.is_empty());
    ac(
        ui,
        Pencere::Kopru { p: a.p, a: bas, b: son, var: kopru.is_some() },
        Kurulum {
            baslik: tr("Köprü"),
            ipucu: tr("Web adresine ya da bu belgedeki bir yer imine bağlantı.").into(),
            alan1_etiket: tr("Görünen metin"),
            alan1: p.metin[bas..son].to_string(),
            alan2_etiket: tr("Adres"),
            alan2: kopru.as_ref().map(|k| k.adres.clone()).unwrap_or_default(),
            secenekler: vec![tr("Web adresi"), tr("Bu belgede")],
            secenek: ic as i32,
            liste_etiket: tr("Yer imi ya da başlık"),
            tamam: tr("Tamam"),
            ek1: if kopru.is_some() { tr("Köprüyü kaldır") } else { "" },
            ..Default::default()
        },
    );
    kopru_listesi(ui);
    if let Some(k) = kopru.filter(|k| k.adres.is_empty()) {
        let i = HEDEFLER.with(|h| h.borrow().iter().position(|x| matches!(x, Hedef::YerImi(a) if *a == k.yer_imi)));
        ui.set_kd_secili(i.map_or(-1, |i| i as i32));
    }
}

/// "Bu belgede": yer imleri ve başlıklar.
fn kopru_listesi(ui: &Uygulama) {
    if ui.get_kd_secenek() != 1 {
        return liste_koy(ui, Vec::new(), -1);
    }
    let mut v: Vec<(String, Hedef)> = yer_imleri(false).into_iter().map(|(a, _)| (trf("Yer imi: {}", &[&a]), Hedef::YerImi(a))).collect();
    v.extend(basliklar().into_iter().map(|(i, s, m)| (format!("{}{m}", "   ".repeat(s - 1)), Hedef::Paragraf(i))));
    liste_koy(ui, v, -1);
}

/// (paragraf, düzey 1-3, metin) başlıklar.
fn basliklar() -> Vec<(usize, usize, String)> {
    durum(|d| {
        d.paragraflar
            .iter()
            .enumerate()
            .filter(|(_, p)| p.tur != Tur::Blok && p.stil.baslik_mi() && !p.metin.trim().is_empty())
            .map(|(i, p)| (i, p.stil.sira() as usize, p.metin.trim().replace('\n', " ")))
            .collect()
    })
}

/// Paragrafın (verilen önekli) yer imi; yoksa eklenir. Düzenlenemeyen
/// paragrafa eklenemez.
fn yer_imi_sagla(i: usize, onek: &str) -> Option<String> {
    let (p_imleri, duz) = durum(|d| d.paragraflar.get(i).map(|p| (belge::paragraf_yer_imleri(p), p.duz_mu())))?;
    if let Some(a) = p_imleri.iter().find(|a| a.starts_with(onek)) {
        return Some(a.clone());
    }
    if !duz {
        return None;
    }
    let mevcut: Vec<String> = yer_imleri(true).into_iter().map(|(a, _)| a).collect();
    let ad = (1..).map(|n| format!("{onek}Yzt{n}")).find(|a| !mevcut.contains(a))?;
    let (_, mut p) = crate::satir(i as i32)?;
    p.yer_imleri.push(ad.clone());
    crate::koy(i, p);
    Some(ad)
}

/// Kullanıcının yazdığı adresi tamamlar (www.… → https://www.…).
fn adres_duzelt(a: &str) -> String {
    let a = a.trim();
    if a.is_empty() || a.contains("://") || a.starts_with("mailto:") || a.starts_with('#') {
        return a.to_string();
    }
    if a.contains('@') && !a.contains('/') {
        return format!("mailto:{a}");
    }
    format!("https://{a}")
}

fn kopru_uygula(ui: &Uygulama, i: usize, a: usize, b: usize, metin: &str, adres: &str) {
    let kopru = if ui.get_kd_secenek() == 1 {
        let ad = match secili_hedef(ui) {
            Some(Hedef::YerImi(ad)) => Some(ad),
            Some(Hedef::Paragraf(p)) => yer_imi_sagla(p, "_Toc"),
            None => None,
        };
        let Some(ad) = ad else { return bildir(ui, tr("Listeden bir yer imi ya da başlık seçin.")) };
        Kopru { yer_imi: ad, ..Default::default() }
    } else {
        let adres = adres_duzelt(adres);
        if adres.is_empty() {
            return bildir(ui, tr("Adres yazın."));
        }
        Kopru { adres, ..Default::default() }
    };
    let Some((_, mut p)) = crate::satir(i as i32) else { return };
    let kopru = Rc::new(kopru);
    let metin = metin.replace(['\r', '\n'], " ");
    let gorunen = if metin.trim().is_empty() {
        if kopru.adres.is_empty() { kopru.yer_imi.clone() } else { kopru.adres.clone() }
    } else {
        metin
    };
    let b = b.min(p.metin.len());
    if p.metin.get(a..b) == Some(gorunen.as_str()) {
        let k = kopru.clone();
        p.bicim_uygula(a..b, &move |bc| bc.kopru = Some(k.clone()));
    } else {
        let mut bc = p.yazma_bicimi(a);
        if a < b {
            bc = p.bicim_konumda(a + 1);
            p.aralik_sil(a..b);
        }
        bc.alan = None;
        bc.kopru = Some(kopru);
        p.araya(a, &gorunen, &bc);
    }
    crate::koy(i, p);
    durum(|d| {
        d.imlec = Konum { p: i, b: a + gorunen.len() };
        d.capa = d.imlec;
    });
    crate::yazim::bitti(ui, false);
}

/// Bağlam menüsünden: dış adres tarayıcıda, yer imi belgede açılır.
pub fn kopru_git(ui: &Uygulama) {
    let k = durum(|d| d.paragraflar.get(d.imlec.p).and_then(|p| kopru_araligi(p, d.imlec.b)).map(|x| x.2));
    let Some(k) = k else { return };
    if k.adres.is_empty() {
        return yer_imine_git(ui, &k.yer_imi);
    }
    let guvenli = ["http://", "https://", "mailto:", "ftp://"].iter().any(|o| k.adres.to_ascii_lowercase().starts_with(o));
    if !guvenli {
        return bildir(ui, trf("Bu adres açılmadı: {}", &[&k.adres]));
    }
    match std::process::Command::new("xdg-open").arg(&k.adres).spawn() {
        Ok(_) => bildir(ui, trf("Açılıyor: {}", &[&k.adres])),
        Err(e) => bildir(ui, trf("Adres açılamadı: {}", &[&e])),
    }
}

// ---------------------------------------------------------------- yer imi

pub fn yer_imi_ac(ui: &Uygulama) {
    ac(
        ui,
        Pencere::YerImi,
        Kurulum {
            baslik: tr("Yer imi"),
            ipucu: tr("Yer imi imlecin bulunduğu paragrafa eklenir. Ad harfle başlar, boşluk içermez.").into(),
            alan1_etiket: tr("Yer imi adı"),
            liste_etiket: tr("Belgedeki yer imleri"),
            tamam: tr("Ekle"),
            ek1: "Git",
            ek2: tr("Sil"),
            ..Default::default()
        },
    );
    yer_imi_listesi(ui);
}

fn yer_imi_listesi(ui: &Uygulama) {
    let v = yer_imleri(false).into_iter().map(|(a, _)| (a.clone(), Hedef::YerImi(a))).collect();
    liste_koy(ui, v, -1);
}

fn yer_imi_ekle(ui: &Uygulama, ad: &str) {
    let ad: String = ad.trim().chars().map(|c| if c.is_whitespace() { '_' } else { c }).filter(|c| c.is_alphanumeric() || *c == '_').take(40).collect();
    if !ad.chars().next().is_some_and(char::is_alphabetic) {
        PENCERE.with(|p| *p.borrow_mut() = Some(Pencere::YerImi));
        return bildir(ui, tr("Yer imi adı harfle başlamalı."));
    }
    let k = durum(|d| d.imlec);
    let Some((i, mut p)) = crate::satir(k.p as i32) else { return kapat(ui) };
    if !p.duz_mu() {
        PENCERE.with(|x| *x.borrow_mut() = Some(Pencere::YerImi));
        return bildir(ui, tr("Yer imi düzenlenebilir bir paragrafa eklenir."));
    }
    // Aynı adlı Yazıt yer imi başka paragraftaysa taşınır; özgün olan değiştirilemez.
    let eski = yer_imleri(true).into_iter().find(|(a, _)| *a == ad);
    if let Some((_, j)) = eski {
        let Some((_, mut q)) = crate::satir(j as i32) else { return };
        if !q.yer_imleri.contains(&ad) {
            PENCERE.with(|x| *x.borrow_mut() = Some(Pencere::YerImi));
            return bildir(ui, tr("Bu adda bir yer imi belgede zaten var."));
        }
        if j != i {
            q.yer_imleri.retain(|a| *a != ad);
            crate::koy(j, q);
            p = crate::satir(i as i32).map(|x| x.1).unwrap_or(p);
        }
    }
    if !p.yer_imleri.contains(&ad) {
        p.yer_imleri.push(ad.clone());
        crate::koy(i, p);
    }
    crate::yazim::bitti(ui, false);
    kapat(ui);
    bildir(ui, trf("“{}” yer imi eklendi.", &[&ad]));
}

fn yer_imi_sil(ui: &Uygulama, ad: &str) {
    let Some((_, j)) = yer_imleri(true).into_iter().find(|(a, _)| a == ad) else { return };
    let Some((_, mut q)) = crate::satir(j as i32) else { return };
    if !q.yer_imleri.iter().any(|a| a == ad) {
        return bildir(ui, tr("Bu yer imi birden çok paragrafa yayılıyor; Yazıt'ta silinemez."));
    }
    q.yer_imleri.retain(|a| a != ad);
    crate::koy(j, q);
    crate::yazim::bitti(ui, false);
    yer_imi_listesi(ui);
}

fn yer_imine_git(ui: &Uygulama, ad: &str) {
    match yer_imleri(true).into_iter().find(|(a, _)| a == ad) {
        Some((_, i)) => crate::odakla(ui, i, 0),
        None => bildir(ui, trf("“{}” yer imi bulunamadı.", &[&ad])),
    }
}

// ---------------------------------------------------------------- notlar

pub fn not_ekle(ui: &Uygulama, son: bool) {
    let (i, c) = crate::yazim::konum();
    let (_, b) = sirala(i, c);
    let Some((_, mut p)) = crate::satir(b.p as i32) else { return };
    if !p.duz_mu() {
        return bildir(ui, tr("Not yalnız düzenlenebilir paragrafa eklenir."));
    }
    let alan = Alan::yeni(AlanTuru::Not(Not { son, ..Default::default() }));
    let kimlik = alan.kimlik;
    let mut bc = p.yazma_bicimi(b.b);
    bc.alan = Some(alan);
    bc.kopru = None;
    bc.dikey = Dikey::Ust;
    p.araya(b.b, "*", &bc);
    crate::koy(b.p, p);
    durum(|d| {
        d.imlec = Konum { p: b.p, b: b.b + 1 };
        d.capa = d.imlec;
    });
    crate::yazim::bitti(ui, false);
    not_penceresi(ui, b.p, kimlik, true);
}

fn not_penceresi(ui: &Uygulama, p: usize, kimlik: u64, yeni: bool) {
    let not = durum(|d| {
        d.paragraflar.get(p)?.araliklar().find_map(|(r, b)| {
            let a = b.alan.as_ref().filter(|a| a.kimlik == kimlik)?;
            match &a.tur {
                AlanTuru::Not(n) => Some((n.clone(), d.paragraflar[p].metin[r].to_string())),
                _ => None,
            }
        })
    });
    let Some((n, no)) = not else { return };
    let baslik = if n.son { tr("Son not") } else { tr("Dipnot") };
    ac(
        ui,
        Pencere::Not { p, kimlik, yeni },
        Kurulum {
            baslik,
            ipucu: trf("{} numaralı {}. Word'de {}.", &[&no, &baslik.to_lowercase(), &if n.son { tr("belgenin sonunda") } else { tr("sayfanın altında") }]),
            alan1_etiket: tr("Not metni"),
            alan1: n.metin,
            cok: true,
            ek2: if yeni { "" } else { tr("Notu sil") },
            ..Default::default()
        },
    );
}

/// Notlar listesinde dokunulan not.
pub fn not_duzenle(ui: &Uygulama, sira: i32, bayt: i32) {
    let kimlik = durum(|d| {
        let p = d.paragraflar.get(sira as usize)?;
        p.araliklar().find(|(r, b)| r.start == bayt as usize && b.alan.is_some()).and_then(|(_, b)| b.alan.as_ref().map(|a| a.kimlik))
    });
    if let Some(k) = kimlik {
        not_penceresi(ui, sira as usize, k, false);
    }
}

fn not_yaz(ui: &Uygulama, p: usize, kimlik: u64, metin: &str) {
    let Some((_, mut par)) = crate::satir(p as i32) else { return };
    let metin = metin.trim_end().replace('\r', "");
    let mut degisti = false;
    for d in &mut par.dilimler {
        if let Some(a) = d.bicim.alan.clone().filter(|a| a.kimlik == kimlik) {
            if let AlanTuru::Not(n) = &a.tur {
                if n.metin != metin {
                    let mut yeni = n.clone();
                    yeni.metin = metin.clone();
                    d.bicim.alan = Some(Rc::new(Alan { kimlik, tur: AlanTuru::Not(yeni) }));
                    degisti = true;
                }
            }
        }
    }
    if degisti {
        crate::koy(p, par);
        crate::yazim::bitti(ui, false);
    }
}

/// "Dipnotlara git" / "Son notlara git": sayfanın altındaki listeye.
pub fn notlara_git(ui: &Uygulama, son: bool) {
    let var = durum(|d| d.paragraflar.iter().any(|p| p.dilimler.iter().any(|x| x.bicim.alan.as_deref().and_then(Alan::not).is_some_and(|n| n.son == son))));
    if !var {
        return bildir(ui, if son { tr("Belgede son not yok.") } else { tr("Belgede dipnot yok.") });
    }
    ui.set_notlara_git(ui.get_notlara_git() + 1);
}

pub fn notlari_sil(ui: &Uygulama) {
    let (m, n) = durum(|d| {
        let mut sayi = 0;
        let mut degisen = Vec::new();
        for (i, p) in d.paragraflar.iter().enumerate() {
            if !p.duz_mu() {
                continue;
            }
            let notlar: Vec<_> = p.araliklar().filter(|(_, b)| b.alan.as_deref().and_then(Alan::not).is_some()).map(|(r, _)| r).collect();
            if notlar.is_empty() {
                continue;
            }
            let mut q = p.clone();
            for r in notlar.iter().rev() {
                q.aralik_sil(r.clone());
            }
            sayi += notlar.len();
            degisen.push((i, q));
        }
        (degisen, sayi)
    });
    if n == 0 {
        return bildir(ui, tr("Belgede silinecek not yok."));
    }
    for (i, q) in m {
        crate::koy(i, q);
    }
    durum(|d| {
        let n = d.paragraflar.get(d.imlec.p).map_or(0, |p| p.metin.len());
        d.imlec.b = d.imlec.b.min(n);
        d.capa = d.imlec;
    });
    crate::yazim::bitti(ui, false);
    bildir(ui, trf("{} not silindi.", &[&n]));
}

// ---------------------------------------------------------------- resim yazısı

pub fn resim_yazisi_ac(ui: &Uygulama) {
    ac(
        ui,
        Pencere::ResimYazisi,
        Kurulum {
            baslik: tr("Resim yazısı"),
            ipucu: tr("İmlecin bulunduğu paragrafın altına numaralı yazı eklenir (Şekil 1: …). Numaralar kendiliğinden güncellenir.").into(),
            alan1_etiket: tr("Yazı"),
            secenekler: ETIKETLER.iter().map(|e| tr(e)).collect(),
            secenek: 0,
            ..Default::default()
        },
    );
}

fn resim_yazisi_ekle(ui: &Uygulama, etiket: i32, yazi: &str) {
    let etiket = tr(ETIKETLER[etiket.clamp(0, 2) as usize]);
    let k = durum(|d| d.imlec);
    let bc = Bicim { italik: Some(true), punto: Some(18), renk: Some(0x44546A), ..Default::default() };
    let mut p = Paragraf::yeni("");
    p.hiza = Hiza::Orta;
    p.dilimler[0].bicim = bc.clone();
    p.araya(0, &format!("{etiket} "), &bc);
    let n = p.metin.len();
    let alan = Alan::yeni(AlanTuru::Sira { etiket: etiket.to_string(), kod: String::new() });
    p.araya(n, "#", &Bicim { alan: Some(alan), ..bc.clone() });
    let yazi = yazi.trim().replace(['\r', '\n'], " ");
    if !yazi.is_empty() {
        let n = p.metin.len();
        p.araya(n, &format!(": {yazi}"), &bc);
    }
    let yer = (k.p + 1).min(crate::satir_sayisi());
    crate::araya(yer, p);
    durum(|d| {
        d.imlec = Konum { p: yer, b: d.paragraflar[yer].metin.len() };
        d.capa = d.imlec;
    });
    crate::yazim::bitti(ui, false);
}

// ---------------------------------------------------------------- çapraz referans

pub fn capraz_ac(ui: &Uygulama) {
    let k = durum(|d| d.imlec);
    if !crate::satir(k.p as i32).is_some_and(|(_, p)| p.duz_mu()) {
        return bildir(ui, tr("Çapraz referans düzenlenebilir bir paragrafa eklenir."));
    }
    ac(
        ui,
        Pencere::Capraz,
        Kurulum {
            baslik: tr("Çapraz referans"),
            ipucu: tr("Seçtiğiniz yerin metni imlece eklenir; o yer değişince kendiliğinden güncellenir.").into(),
            secenekler: vec![tr("Başlık"), tr("Şekil"), tr("Tablo"), tr("Denklem"), tr("Yer imi")],
            secenek: 0,
            liste_etiket: tr("Neye başvurulsun?"),
            tamam: tr("Ekle"),
            ..Default::default()
        },
    );
    capraz_listesi(ui);
}

fn capraz_listesi(ui: &Uygulama) {
    let s = ui.get_kd_secenek();
    let v: Vec<(String, Hedef)> = match s {
        0 => basliklar().into_iter().map(|(i, d, m)| (format!("{}{m}", "   ".repeat(d - 1)), Hedef::Paragraf(i))).collect(),
        1..=3 => resim_yazilari(tr(ETIKETLER[(s - 1) as usize])).into_iter().map(|(i, m)| (m, Hedef::Paragraf(i))).collect(),
        _ => durum(|d| {
            // Yalnız Yazıt'ın yer imleri: metni Yazıt hesaplar.
            let mut v = Vec::new();
            for p in &d.paragraflar {
                for a in p.yer_imleri.iter().filter(|a| !a.starts_with('_')) {
                    v.push((a.clone(), Hedef::YerImi(a.clone())));
                }
            }
            v
        }),
    };
    liste_koy(ui, v, -1);
}

/// (paragraf, metin) bu etiketli resim yazıları.
fn resim_yazilari(etiket: &str) -> Vec<(usize, String)> {
    durum(|d| {
        d.paragraflar
            .iter()
            .enumerate()
            .filter(|(_, p)| p.dilimler.iter().any(|x| matches!(x.bicim.alan.as_deref().map(|a| &a.tur), Some(AlanTuru::Sira { etiket: e, .. }) if e == etiket)))
            .map(|(i, p)| (i, p.metin.trim().replace('\n', " ")))
            .collect()
    })
}

fn capraz_ekle(ui: &Uygulama) {
    let ad = match secili_hedef(ui) {
        Some(Hedef::YerImi(a)) => Some(a),
        Some(Hedef::Paragraf(i)) => yer_imi_sagla(i, "_Ref"),
        None => return bildir(ui, tr("Listeden bir yer seçin.")),
    };
    let Some(ad) = ad else { return bildir(ui, tr("Bu yer düzenlenemediği için başvurulamaz.")) };
    let (i, c) = crate::yazim::konum();
    let (_, b) = sirala(i, c);
    let Some((_, mut p)) = crate::satir(b.p as i32) else { return };
    let mut bc = p.yazma_bicimi(b.b);
    bc.kopru = None;
    bc.alan = Some(Alan::yeni(AlanTuru::Basvuru { yer_imi: ad, kod: String::new() }));
    p.araya(b.b, "?", &bc);
    crate::koy(b.p, p);
    durum(|d| {
        d.imlec = Konum { p: b.p, b: b.b + 1 };
        d.capa = d.imlec;
    });
    // bitti → guncelle: "?" başvurulan metne döner, imleç kayar.
    crate::yazim::bitti(ui, false);
}

// ---------------------------------------------------------------- içindekiler ve figürler tablosu

// dil: tablo
pub const ICINDEKILER: &str = "İçindekiler";
// dil: tablo
pub const FIGURLER: &str = "Figürler tablosu";

/// Tablonun etiketi: `None` içindekiler, `Some(e)` e etiketli figürler.
fn tablo_turu(p: &Paragraf) -> Option<Option<String>> {
    if p.tur != Tur::Blok {
        return None;
    }
    if p.etiket == ICINDEKILER {
        return Some(None);
    }
    if p.etiket == FIGURLER {
        let ham = p.ozgun.first().map(|o| o.ham.as_str()).unwrap_or("");
        let e = ham.split("\\c &quot;").nth(1).and_then(|s| s.split("&quot;").next()).unwrap_or(tr("Şekil"));
        return Some(Some(e.to_string()));
    }
    None
}

fn kacir(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

/// Tablo bloğu: `w:sdt` içinde TOC alanı; girdiler yer imlerine köprü.
/// Sayfa numaraları Word açılışta alanı güncelleyince gelir (`w:dirty`).
fn tablo_blogu(figur: Option<&str>) -> Paragraf {
    let (girdiler, baslik, kod, galeri): (Vec<(usize, usize, String)>, String, String, &str) = match figur {
        None => (basliklar(), tr(ICINDEKILER).to_string(), r#"TOC \o "1-3" \h \z \u"#.to_string(), "Table of Contents"),
        Some(e) => (
            resim_yazilari(e).into_iter().map(|(i, m)| (i, 1, m)).collect(),
            format!("{} ({e})", tr(FIGURLER)),
            format!(r#"TOC \h \z \c "{e}""#),
            "Table of Figures",
        ),
    };
    // Girdilere yer imi (yoksa eklenir).
    let girdiler: Vec<(usize, String, Option<String>)> = girdiler.into_iter().map(|(i, d, m)| (d, m, yer_imi_sagla(i, "_Toc"))).collect();
    let mut x = format!(r#"<w:sdt><w:sdtPr><w:docPartObj><w:docPartGallery w:val="{galeri}"/><w:docPartUnique/></w:docPartObj></w:sdtPr><w:sdtContent>"#);
    if figur.is_none() {
        x.push_str(&format!(
            r#"<w:p><w:pPr><w:keepNext/><w:spacing w:before="240" w:after="120"/></w:pPr><w:r><w:rPr><w:b/><w:sz w:val="32"/></w:rPr><w:t>{}</w:t></w:r></w:p>"#,
            tr(ICINDEKILER)
        ));
    }
    let alan_bas = format!(
        r#"<w:r><w:fldChar w:fldCharType="begin" w:dirty="true"/></w:r><w:r><w:instrText xml:space="preserve"> {} </w:instrText></w:r><w:r><w:fldChar w:fldCharType="separate"/></w:r>"#,
        kacir(&kod)
    );
    let alan_son = r#"<w:r><w:fldChar w:fldCharType="end"/></w:r>"#;
    let mut metin = String::new();
    if girdiler.is_empty() {
        let bos = if figur.is_none() { tr("Belgede başlık yok.") } else { tr("Belgede bu etiketli resim yazısı yok.") };
        x.push_str(&format!(r#"<w:p>{alan_bas}<w:r><w:t>{bos}</w:t></w:r>{alan_son}</w:p>"#));
        metin.push_str(bos);
    }
    let n = girdiler.len();
    for (k, (d, m, imi)) in girdiler.iter().enumerate() {
        x.push_str(&format!(
            r#"<w:p><w:pPr><w:tabs><w:tab w:val="right" w:leader="dot" w:pos="9350"/></w:tabs><w:spacing w:after="60"/><w:ind w:left="{}"/></w:pPr>"#,
            (d - 1) * 440
        ));
        if k == 0 {
            x.push_str(&alan_bas);
        }
        match imi {
            Some(a) => x.push_str(&format!(r#"<w:hyperlink w:anchor="{}" w:history="1"><w:r><w:t xml:space="preserve">{}</w:t></w:r></w:hyperlink>"#, kacir(a), kacir(m))),
            None => x.push_str(&format!(r#"<w:r><w:t xml:space="preserve">{}</w:t></w:r>"#, kacir(m))),
        }
        if k + 1 == n {
            x.push_str(alan_son);
        }
        x.push_str("</w:p>");
        if !metin.is_empty() {
            metin.push('\n');
        }
        metin.push_str(&"      ".repeat(d - 1));
        metin.push_str(m);
    }
    x.push_str("</w:sdtContent></w:sdt>");
    let mut p = Paragraf::yeni_blok(BlokTuru::Genel, x, None);
    p.etiket = if figur.is_none() { ICINDEKILER.into() } else { FIGURLER.into() };
    p.metin = format!("{baslik}\n{metin}");
    p.duzelt();
    p
}

/// İçindekiler (`None`) ya da figürler tablosu: varsa yenilenir, yoksa imlece eklenir.
fn tablo_koy(ui: &Uygulama, figur: Option<&str>) {
    let var = durum(|d| d.paragraflar.iter().position(|p| tablo_turu(p).is_some_and(|t| t.as_deref() == figur)));
    match var {
        Some(_) => yenile_tur(ui, Some(figur.map(str::to_string))),
        None => {
            let blok = tablo_blogu(figur);
            crate::blok_koy(ui, blok);
            crate::yazim::bitti(ui, false);
        }
    }
}

pub fn icindekiler_ekle(ui: &Uygulama) {
    tablo_koy(ui, None);
}

/// `tur`: `None` bütün tablolar; `Some(None)` içindekiler; `Some(Some(e))` o figürler.
fn yenile_tur(ui: &Uygulama, tur: Option<Option<String>>) {
    let tablolar: Vec<(usize, Option<String>)> = durum(|d| {
        d.paragraflar.iter().enumerate().filter_map(|(i, p)| tablo_turu(p).map(|t| (i, t))).filter(|(_, t)| tur.as_ref().is_none_or(|x| x == t)).collect()
    });
    if tablolar.is_empty() {
        return bildir(ui, tr("Yenilenecek tablo yok."));
    }
    for (i, t) in &tablolar {
        let blok = tablo_blogu(t.as_deref());
        crate::koy(*i, blok);
    }
    crate::yazim::bitti(ui, false);
    bildir(ui, if tablolar.len() == 1 { tr("Tablo yenilendi.").to_string() } else { trf("{} tablo yenilendi.", &[&tablolar.len()]) });
}

pub fn icindekiler_yenile(ui: &Uygulama) {
    yenile_tur(ui, Some(None));
}

pub fn icindekiler_kaldir(ui: &Uygulama) {
    let var = durum(|d| d.paragraflar.iter().rposition(|p| tablo_turu(p).is_some_and(|t| t.is_none())));
    let Some(_) = var else { return bildir(ui, tr("Belgede içindekiler tablosu yok.")) };
    loop {
        let i = durum(|d| d.paragraflar.iter().rposition(|p| tablo_turu(p).is_some_and(|t| t.is_none())));
        let Some(i) = i else { break };
        crate::kaldir(i);
    }
    if crate::satir_sayisi() == 0 {
        crate::araya(0, Paragraf::default());
    }
    durum(|d| {
        let p = d.imlec.p.min(d.paragraflar.len() - 1);
        d.imlec = Konum { p, b: d.imlec.b.min(d.paragraflar[p].metin.len()) };
        d.capa = d.imlec;
    });
    crate::yazim::bitti(ui, false);
}

pub fn figurler_ac(ui: &Uygulama) {
    ac(
        ui,
        Pencere::Figurler,
        Kurulum {
            baslik: tr("Figürler tablosu"),
            ipucu: tr("Seçilen etiketli resim yazılarının listesi imlece eklenir; varsa yenilenir.").into(),
            secenekler: ETIKETLER.iter().map(|e| tr(e)).collect(),
            secenek: 0,
            tamam: tr("Ekle"),
            ..Default::default()
        },
    );
}

pub fn figurler_yenile(ui: &Uygulama) {
    let var = durum(|d| d.paragraflar.iter().any(|p| tablo_turu(p).is_some_and(|t| t.is_some())));
    if !var {
        return bildir(ui, tr("Belgede figürler tablosu yok."));
    }
    let turler: Vec<Option<String>> = durum(|d| d.paragraflar.iter().filter_map(tablo_turu).filter(Option::is_some).collect());
    for t in turler {
        let blok_yerleri: Vec<usize> = durum(|d| d.paragraflar.iter().enumerate().filter(|(_, p)| tablo_turu(p).as_ref() == Some(&t)).map(|(i, _)| i).collect());
        for i in blok_yerleri {
            crate::koy(i, tablo_blogu(t.as_deref()));
        }
    }
    crate::yazim::bitti(ui, false);
    bildir(ui, tr("Figürler tablosu yenilendi."));
}
