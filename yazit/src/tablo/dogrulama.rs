//! Veri doğrulama: kurallar, girişte denetim, giriş iletisi, geçersizleri işaretleme.

use bacak_sdk::dil::{tr, trf};
use std::cell::Cell;

use super::*;
use model::Dogrulama;
use slint::Model;

/// Pencere sıraları (Slint ile aynı).
const TURLER: [&str; 8] = ["none", "whole", "decimal", "list", "date", "time", "textLength", "custom"];
const ISLECLER: [&str; 8] = ["between", "notBetween", "equal", "notEqual", "greaterThan", "lessThan", "greaterThanOrEqual", "lessThanOrEqual"];
const HATA_TURLERI: [&str; 3] = ["stop", "warning", "information"];

thread_local! {
    /// Geçersiz veriler daire içinde gösteriliyor mu.
    static DAIRE: Cell<bool> = const { Cell::new(false) };
}

/// Hücreye uygulanan kural.
pub fn kural(s: &Sayfa, a: Adres) -> Option<&Dogrulama> {
    s.dogrulama.iter().find(|d| d.araliklar.iter().any(|r| r.icinde(a)))
}

/// Kuralın formülünü hücreye göre kaydırıp hesaplar.
fn hesapla(k: &Kitap, si: usize, d: &Dogrulama, f: &str, a: Adres) -> Option<Deger> {
    if f.trim().is_empty() {
        return None;
    }
    let e = formul::coz(f, false).ok()?;
    let kok = d.araliklar.first().map_or(a, |r| r.bas);
    let e = formul::kaydir(&e, a.satir as i64 - kok.satir as i64, a.sutun as i64 - kok.sutun as i64);
    Some(k.ifade_degeri(si, a, &e))
}

fn sayi(k: &Kitap, si: usize, d: &Dogrulama, f: &str, a: Adres) -> Option<f64> {
    match f.trim().parse::<f64>() {
        Ok(n) => Some(n),
        Err(_) => match hesapla(k, si, d, f, a)? {
            Deger::Sayi(n) => Some(n),
            _ => None,
        },
    }
}

/// Liste kuralının değerleri.
pub fn liste(k: &Kitap, si: usize, d: &Dogrulama, a: Adres) -> Vec<Deger> {
    let mut v: Vec<Deger> = match &d.formul {
        Some(e) => k.ifade_listesi(si, a, e),
        None => d
            .liste
            .iter()
            .map(|m| match gorunus::sayi_tani(m) {
                Some((n, _)) => Deger::Sayi(n),
                None => Deger::Metin(m.clone()),
            })
            .collect(),
    };
    v.retain(|d| !matches!(d, Deger::Bos) && !matches!(d, Deger::Metin(m) if m.trim().is_empty()));
    v
}

fn karsilastir(x: f64, islec: &str, a: Option<f64>, b: Option<f64>) -> bool {
    let Some(a) = a else { return true };
    let b = b.unwrap_or(a);
    let (alt, ust) = (a.min(b), a.max(b));
    match islec {
        "notBetween" => x < alt || x > ust,
        "equal" => x == a,
        "notEqual" => x != a,
        "greaterThan" => x > a,
        "lessThan" => x < a,
        "greaterThanOrEqual" => x >= a,
        "lessThanOrEqual" => x <= a,
        _ => x >= alt && x <= ust,
    }
}

/// Değer kurala uyuyor mu.
pub fn uyar_mi(k: &Kitap, si: usize, d: &Dogrulama, a: Adres, deger: &Deger) -> bool {
    if matches!(deger, Deger::Bos) {
        return true;
    }
    let iki = || (sayi(k, si, d, &d.f1, a), sayi(k, si, d, &d.f2, a));
    match &*d.tur {
        "whole" | "decimal" | "date" | "time" => {
            let Deger::Sayi(x) = deger else { return false };
            if &*d.tur == "whole" && x.fract() != 0.0 {
                return false;
            }
            let (p, q) = iki();
            karsilastir(*x, &d.islec, p, q)
        }
        "textLength" => {
            let n = match deger {
                Deger::Sayi(x) => formul::sayi_yaz(*x, true).chars().count(),
                Deger::Metin(m) => m.chars().count(),
                Deger::Mantik(b) => if *b { 4 } else { 5 },
                Deger::Hata(_) => return false,
                Deger::Bos => 0,
            };
            let (p, q) = iki();
            karsilastir(n as f64, &d.islec, p, q)
        }
        "list" => {
            let kucuk = |m: &str| m.trim().to_lowercase();
            liste(k, si, d, a).iter().any(|l| match (l, deger) {
                (Deger::Sayi(x), Deger::Sayi(y)) => (x - y).abs() < 1e-9,
                (Deger::Metin(x), Deger::Metin(y)) => kucuk(x) == kucuk(y),
                (Deger::Mantik(x), Deger::Mantik(y)) => x == y,
                (Deger::Sayi(x), Deger::Metin(y)) | (Deger::Metin(y), Deger::Sayi(x)) => gorunus::sayi_tani(y).is_some_and(|(n, _)| (n - x).abs() < 1e-9),
                _ => false,
            })
        }
        "custom" => match hesapla(k, si, d, &d.f1, a) {
            Some(Deger::Mantik(b)) => b,
            Some(Deger::Sayi(n)) => n != 0.0,
            _ => false,
        },
        _ => true,
    }
}

/// Kuralın Türkçe açıklaması ("1 ile 10 arasında bir tam sayı girin.").
pub fn aciklama(d: &Dogrulama) -> String {
    let g1 = gosterim(d, &d.f1);
    let g2 = gosterim(d, &d.f2);
    let ne = match &*d.tur {
        "whole" => tr("bir tam sayı"),
        "decimal" => tr("bir sayı"),
        "date" => tr("bir tarih"),
        "time" => tr("bir saat"),
        "textLength" => tr("uzunlukta bir metin"),
        "list" => return tr("Listedeki değerlerden birini girin.").into(),
        "custom" => return tr("Değer, kuralın formülünü sağlamıyor.").into(),
        _ => return String::new(),
    };
    let kosul = match &*d.islec {
        "notBetween" => trf("{} ile {} dışında", &[&g1, &g2]),
        "equal" => trf("{} değerine eşit", &[&g1]),
        "notEqual" => trf("{} değerinden farklı", &[&g1]),
        "greaterThan" => trf("{} değerinden büyük", &[&g1]),
        "lessThan" => trf("{} değerinden küçük", &[&g1]),
        "greaterThanOrEqual" => trf("en az {}", &[&g1]),
        "lessThanOrEqual" => trf("en çok {}", &[&g1]),
        _ => trf("{} ile {} arasında", &[&g1, &g2]),
    };
    trf("{} {} girin.", &[&kosul, &ne])
}

/// Kaydedilmiş formül metnini pencerede gösterilecek biçime çevirir.
pub fn gosterim(d: &Dogrulama, f: &str) -> String {
    let f = f.trim();
    if f.is_empty() {
        return String::new();
    }
    if let Some(ic) = f.strip_prefix('"').and_then(|m| m.strip_suffix('"')) {
        return ic.split(',').map(str::trim).collect::<Vec<_>>().join("; ");
    }
    if let Ok(n) = f.parse::<f64>() {
        let kod = match &*d.tur {
            "date" => gorunus::TARIH,
            "time" => gorunus::SAAT,
            _ => "",
        };
        return gorunus::bicimle(&Deger::Sayi(n), kod).metin.trim().to_string();
    }
    match formul::coz(f, false) {
        Ok(e) => format!("={}", formul::yaz(&e, true)),
        Err(_) => format!("={f}"),
    }
}

/// Penceredeki değeri kaydedilecek formül metnine çevirir.
pub fn girdiden(tur: &str, m: &str) -> Result<String, String> {
    let m = m.trim();
    if m.is_empty() {
        return Ok(String::new());
    }
    if let Some(f) = m.strip_prefix('=').or((tur == "custom").then_some(m)) {
        let e = formul::coz(f, true).map_err(|e| trf("Formülde hata: {}", &[&e]))?;
        return Ok(formul::yaz(&e, false));
    }
    if tur == "list" {
        if m.contains('"') {
            return Err(tr("Liste değerlerinde çift tırnak kullanılamaz.").into());
        }
        let ic = m.split(';').map(str::trim).filter(|p| !p.is_empty()).collect::<Vec<_>>().join(",");
        if ic.chars().count() > 255 {
            return Err(tr("Liste en çok 255 karakter olabilir; uzun listeler için bir hücre aralığı (=A1:A20) kullanın.").into());
        }
        return Ok(format!("\"{ic}\""));
    }
    match gorunus::girdi_coz(m).0 {
        Icerik::Sayi(n) => Ok(formul::sayi_yaz(n, false)),
        _ => Err(trf("“{}” bir sayı, tarih ya da formül değil.", &[&m])),
    }
}

/// `a` aralığından `b`yi çıkarır (en çok dört parça).
fn cikar(a: Aralik, b: Aralik) -> Vec<Aralik> {
    let (r0, r1) = (a.bas.satir.max(b.bas.satir), a.son.satir.min(b.son.satir));
    let (c0, c1) = (a.bas.sutun.max(b.bas.sutun), a.son.sutun.min(b.son.sutun));
    if r0 > r1 || c0 > c1 {
        return vec![a];
    }
    let mut v = Vec::new();
    if a.bas.satir < r0 {
        v.push(Aralik::iki(a.bas, Adres::yeni(r0 - 1, a.son.sutun)));
    }
    if r1 < a.son.satir {
        v.push(Aralik::iki(Adres::yeni(r1 + 1, a.bas.sutun), a.son));
    }
    if a.bas.sutun < c0 {
        v.push(Aralik::iki(Adres::yeni(r0, a.bas.sutun), Adres::yeni(r1, c0 - 1)));
    }
    if c1 < a.son.sutun {
        v.push(Aralik::iki(Adres::yeni(r0, c1 + 1), Adres::yeni(r1, a.son.sutun)));
    }
    v
}

/// Aralıktaki kuralları kaldırır.
fn aralik_bosalt(s: &mut Sayfa, alan: Aralik) {
    for d in &mut s.dogrulama {
        d.araliklar = d.araliklar.iter().flat_map(|&r| cikar(r, alan)).collect();
    }
    s.dogrulama.retain(|d| !d.araliklar.is_empty());
    s.dogrulama_degisti = true;
}

// ------------------------------------------------------------------ giriş denetimi

/// Hücreye yazılacak değeri denetler: `Err(ileti)` girişi reddeder, `Ok(Some(ileti))`
/// kabul edip uyarır.
pub fn denetle(k: &Kitap, si: usize, a: Adres, deger: &Deger) -> Result<Option<String>, String> {
    let Some(d) = kural(&k.sayfalar[si], a) else { return Ok(None) };
    if !d.hata_goster || uyar_mi(k, si, d, a, deger) {
        return Ok(None);
    }
    let mut ileti = if d.hata_ileti.trim().is_empty() { trf("Bu değer hücrenin doğrulama kuralına uymuyor. {}", &[&aciklama(d)]) } else { d.hata_ileti.clone() };
    if !d.hata_baslik.trim().is_empty() {
        ileti = format!("{}: {ileti}", d.hata_baslik.trim());
    }
    match &*d.hata_turu {
        "warning" => Ok(Some(trf("Uyarı — {}", &[&ileti]))),
        "information" => Ok(Some(ileti)),
        _ => Err(ileti),
    }
}

// ------------------------------------------------------------------ gösterim

pub fn goster(ui: &Uygulama) {
    let g = t(ui);
    let (ipucu, daireler) = hal(|h| {
        let s = h.sayfa();
        let o = h.yakinlik;
        let a = h.imlec;
        let ipucu = kural(s, a).filter(|d| d.giris_goster && !(d.giris_baslik.trim().is_empty() && d.giris_ileti.trim().is_empty())).map(|d| {
            let son = s.birlesik_aralik(a).map_or(a, |m| m.son);
            (s.sutun_x(a.sutun) * o + 12.0, s.satir_y(son.satir + 1) * o + 4.0, d.giris_baslik.clone(), d.giris_ileti.clone())
        });
        let mut daireler = Vec::new();
        if DAIRE.get() {
            let si = h.kitap.etkin;
            'dis: for d in &s.dogrulama {
                for r in &d.araliklar {
                    for (b, _) in s.hucreler.iter().filter(|(b, _)| r.icinde(**b)) {
                        if !uyar_mi(&h.kitap, si, d, *b, &h.kitap.deger(si, *b)) {
                            let (x, y) = (s.sutun_x(b.sutun) * o, s.satir_y(b.satir) * o);
                            daireler.push(HtKutu { x: x - 3.0, y: y - 2.0, w: s.sutun_eni(b.sutun) * o + 6.0, h: s.satir_boyu(b.satir) * o + 4.0, renk: Color::from_rgb_u8(0xe5, 0x39, 0x35) });
                            if daireler.len() >= 500 {
                                break 'dis;
                            }
                        }
                    }
                }
            }
        }
        (ipucu, daireler)
    });
    match ipucu {
        Some((x, y, b, m)) => {
            g.set_dv_ipucu_x(x);
            g.set_dv_ipucu_y(y);
            g.set_dv_ipucu_baslik(b.into());
            g.set_dv_ipucu_ileti(m.into());
            g.set_dv_ipucu_gorunur(true);
        }
        None => g.set_dv_ipucu_gorunur(false),
    }
    g.set_dv_daireler(model(daireler));
}

/// Geçersiz verileri daire içine al / daireleri kaldır.
pub fn daire(ui: &Uygulama, ac: bool) {
    DAIRE.set(ac);
    goster(ui);
    if ac && t(ui).get_dv_daireler().row_count() == 0 {
        crate::bildir(ui, tr("Doğrulama kuralına uymayan hücre yok."));
    }
}

// ------------------------------------------------------------------ pencere

pub fn ac(ui: &Uygulama) {
    let g = t(ui);
    let (d, alan) = hal(|h| (kural(h.sayfa(), h.imlec).cloned(), h.islem_araligi()));
    let d = d.unwrap_or(Dogrulama { tur: "none".into(), islec: "between".into(), bos_izin: true, acilir: true, giris_goster: true, hata_goster: true, hata_turu: "stop".into(), ..Default::default() });
    g.set_dv_aralik(alan.a1().into());
    g.set_dv_tur(TURLER.iter().position(|t| *t == &*d.tur).unwrap_or(0) as i32);
    g.set_dv_islec(ISLECLER.iter().position(|t| *t == &*d.islec).unwrap_or(0) as i32);
    g.set_dv_deger1(gosterim(&d, &d.f1).into());
    g.set_dv_deger2(gosterim(&d, &d.f2).into());
    g.set_dv_bos(d.bos_izin);
    g.set_dv_acilir(d.acilir);
    g.set_dv_giris_baslik(d.giris_baslik.as_str().into());
    g.set_dv_giris_ileti(d.giris_ileti.as_str().into());
    g.set_dv_hata_turu(HATA_TURLERI.iter().position(|t| *t == &*d.hata_turu).unwrap_or(0) as i32);
    g.set_dv_hata_baslik(d.hata_baslik.as_str().into());
    g.set_dv_hata_ileti(d.hata_ileti.as_str().into());
    g.set_dv_acik(true);
}

pub fn tamam(ui: &Uygulama) {
    let g = t(ui);
    let tur = TURLER.get(g.get_dv_tur() as usize).copied().unwrap_or("none");
    let islec = ISLECLER.get(g.get_dv_islec() as usize).copied().unwrap_or("between");
    let iki = matches!(islec, "between" | "notBetween") && !matches!(tur, "list" | "custom" | "none");
    let sonuc = (|| -> Result<Dogrulama, String> {
        let f1 = girdiden(tur, &g.get_dv_deger1())?;
        let f2 = if iki { girdiden(tur, &g.get_dv_deger2())? } else { String::new() };
        if tur != "none" && f1.is_empty() {
            return Err(match tur {
                "list" => tr("Liste için değerleri (; ile ayırarak) ya da bir aralık (=A1:A10) girin.").into(),
                "custom" => tr("Özel kural için bir formül girin.").into(),
                _ => tr("Bir değer girin.").into(),
            });
        }
        if iki && f2.is_empty() {
            return Err(tr("“Arasında” için en büyük değeri de girin.").into());
        }
        let mut d = Dogrulama {
            araliklar: Vec::new(),
            tur: tur.into(),
            islec: islec.into(),
            f1,
            f2,
            acilir: g.get_dv_acilir(),
            bos_izin: g.get_dv_bos(),
            giris_baslik: g.get_dv_giris_baslik().trim().to_string(),
            giris_ileti: g.get_dv_giris_ileti().trim().to_string(),
            hata_goster: true,
            hata_turu: HATA_TURLERI.get(g.get_dv_hata_turu() as usize).copied().unwrap_or("stop").into(),
            hata_baslik: g.get_dv_hata_baslik().trim().to_string(),
            hata_ileti: g.get_dv_hata_ileti().trim().to_string(),
            ..Default::default()
        };
        d.giris_goster = !(d.giris_baslik.is_empty() && d.giris_ileti.is_empty());
        d.liste_kur();
        Ok(d)
    })();
    let mut d = match sonuc {
        Ok(d) => d,
        Err(e) => return crate::bildir(ui, e),
    };
    hal(|h| {
        h.geri_kaydet();
        let alan = h.islem_araligi();
        let s = h.sayfa_mut();
        aralik_bosalt(s, alan);
        if &*d.tur != "none" || d.giris_goster {
            d.araliklar = vec![alan];
            s.dogrulama.push(d);
        }
    });
    g.set_dv_acik(false);
    degisti(ui);
}

pub fn temizle(ui: &Uygulama) {
    hal(|h| {
        h.geri_kaydet();
        let alan = h.islem_araligi();
        aralik_bosalt(h.sayfa_mut(), alan);
    });
    t(ui).set_dv_acik(false);
    crate::bildir(ui, tr("Seçimdeki doğrulama kuralları kaldırıldı."));
    degisti(ui);
}

// ------------------------------------------------------------------ XLSX

pub fn xml(s: &Sayfa) -> String {
    use super::xlsx::xml_kac;
    if s.dogrulama.is_empty() {
        return String::new();
    }
    let mut o = format!("<dataValidations count=\"{}\">", s.dogrulama.len());
    for d in &s.dogrulama {
        let tur = if d.tur.is_empty() { "none" } else { &d.tur };
        o.push_str(&format!("<dataValidation type=\"{tur}\""));
        if &*d.hata_turu != "stop" && !d.hata_turu.is_empty() {
            o.push_str(&format!(" errorStyle=\"{}\"", d.hata_turu));
        }
        if !matches!(tur, "list" | "custom" | "none") && &*d.islec != "between" && !d.islec.is_empty() {
            o.push_str(&format!(" operator=\"{}\"", d.islec));
        }
        if d.bos_izin {
            o.push_str(" allowBlank=\"1\"");
        }
        if tur == "list" && !d.acilir {
            o.push_str(" showDropDown=\"1\"");
        }
        if d.giris_goster {
            o.push_str(" showInputMessage=\"1\"");
        }
        if d.hata_goster {
            o.push_str(" showErrorMessage=\"1\"");
        }
        for (ad, m) in [("errorTitle", &d.hata_baslik), ("error", &d.hata_ileti), ("promptTitle", &d.giris_baslik), ("prompt", &d.giris_ileti)] {
            if !m.is_empty() {
                o.push_str(&format!(" {ad}=\"{}\"", xml_kac(m)));
            }
        }
        let sqref: Vec<String> = d.araliklar.iter().map(Aralik::a1).collect();
        o.push_str(&format!(" sqref=\"{}\">", sqref.join(" ")));
        if !d.f1.is_empty() {
            o.push_str(&format!("<formula1>{}</formula1>", xml_kac(&d.f1)));
        }
        if !d.f2.is_empty() {
            o.push_str(&format!("<formula2>{}</formula2>", xml_kac(&d.f2)));
        }
        o.push_str("</dataValidation>");
    }
    o.push_str("</dataValidations>");
    o
}

#[cfg(test)]
mod testler {
    use super::*;

    fn kural_(tur: &str, islec: &str, f1: &str, f2: &str) -> Dogrulama {
        let mut d = Dogrulama { araliklar: vec![Aralik::iki(Adres::default(), Adres::yeni(9, 0))], tur: tur.into(), islec: islec.into(), f1: f1.into(), f2: f2.into(), hata_goster: true, hata_turu: "stop".into(), ..Default::default() };
        d.liste_kur();
        d
    }

    #[test]
    fn kurallar() {
        let mut k = Kitap::yeni();
        k.sayfalar[0].icerik_koy(Adres::yeni(0, 3), Icerik::Sayi(50.0));
        let a = Adres::yeni(2, 0);
        let s = |x: f64| Deger::Sayi(x);
        let d = kural_("whole", "between", "1", "10");
        assert!(uyar_mi(&k, 0, &d, a, &s(5.0)));
        assert!(!uyar_mi(&k, 0, &d, a, &s(5.5)));
        assert!(!uyar_mi(&k, 0, &d, a, &s(11.0)));
        assert!(!uyar_mi(&k, 0, &d, a, &Deger::metin("beş")));
        assert!(uyar_mi(&k, 0, &d, a, &Deger::Bos));
        // Formül işlenen: $D$1 (50) değerinden küçük
        let d = kural_("decimal", "lessThan", "$D$1", "");
        assert!(uyar_mi(&k, 0, &d, a, &s(49.9)));
        assert!(!uyar_mi(&k, 0, &d, a, &s(50.0)));
        let d = kural_("list", "between", "\"Evet,Hayır\"", "");
        assert!(uyar_mi(&k, 0, &d, a, &Deger::metin("evet")));
        assert!(!uyar_mi(&k, 0, &d, a, &Deger::metin("Belki")));
        let d = kural_("textLength", "lessThanOrEqual", "3", "");
        assert!(uyar_mi(&k, 0, &d, a, &Deger::metin("abc")));
        assert!(!uyar_mi(&k, 0, &d, a, &Deger::metin("abcd")));
        // Özel: A sütunundaki değer kendi satırındaki D'den küçük olmalı (göreli kaydırma)
        let d = kural_("custom", "between", "A1<D1", "");
        k.sayfalar[0].icerik_koy(Adres::yeni(2, 3), Icerik::Sayi(10.0));
        k.sayfalar[0].icerik_koy(a, Icerik::Sayi(3.0));
        assert!(uyar_mi(&k, 0, &d, a, &s(3.0)));
        k.sayfalar[0].icerik_koy(a, Icerik::Sayi(30.0));
        assert!(!uyar_mi(&k, 0, &d, a, &s(30.0)));
    }

    #[test]
    fn girdi_ve_gosterim() {
        assert_eq!(girdiden("list", "Evet; Hayır ;").unwrap(), "\"Evet,Hayır\"");
        assert_eq!(girdiden("whole", "10").unwrap(), "10");
        assert_eq!(girdiden("decimal", "2,5").unwrap(), "2.5");
        assert_eq!(girdiden("date", "01.01.2026").unwrap(), "46023");
        assert_eq!(girdiden("list", "=$A$1:$A$5").unwrap(), "$A$1:$A$5");
        assert!(girdiden("whole", "on").is_err());
        let d = kural_("date", "between", "46023", "46387");
        assert_eq!(gosterim(&d, &d.f1), "01.01.2026");
        assert_eq!(aciklama(&d), "01.01.2026 ile 31.12.2026 arasında bir tarih girin.");
        let d = kural_("list", "between", "\"Evet,Hayır\"", "");
        assert_eq!(gosterim(&d, &d.f1), "Evet; Hayır");
    }

    #[test]
    fn aralik_cikarma() {
        let a = Aralik::iki(Adres::default(), Adres::yeni(9, 3));
        let p = cikar(a, Aralik::iki(Adres::yeni(2, 1), Adres::yeni(3, 2)));
        let alan: u32 = p.iter().map(|r| (r.son.satir - r.bas.satir + 1) * (r.son.sutun - r.bas.sutun + 1)).sum();
        assert_eq!(alan, 40 - 4);
        assert!(p.iter().all(|r| !r.icinde(Adres::yeni(2, 1))));
        assert_eq!(cikar(a, Aralik::iki(Adres::yeni(20, 0), Adres::yeni(21, 0))), vec![a]);
    }
}
