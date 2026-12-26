//! Tanımlı adlar: ad kutusu, Adlar penceresi.

use bacak_sdk::dil::{tr, trf};
use super::*;
use model::{ad_esit, TanimliAd};

/// Excel ad kuralları: harf, _ ya da \ ile başlar; harf, rakam, _ . \ içerir;
/// hücre adresine benzemez.
pub fn ad_gecerli(ad: &str) -> Result<(), &'static str> {
    let mut k = ad.chars();
    let Some(ilk) = k.next() else { return Err(tr("Ad boş olamaz.")) };
    if !(ilk.is_alphabetic() || ilk == '_' || ilk == '\\') {
        return Err(tr("Ad bir harf ya da alt çizgiyle başlamalı."));
    }
    if !k.all(|c| c.is_alphanumeric() || matches!(c, '_' | '.' | '\\')) {
        return Err(tr("Adda boşluk ya da işaret olamaz (alt çizgi kullanın)."));
    }
    if ad.chars().count() > 255 {
        return Err(tr("Ad en çok 255 karakter olabilir."));
    }
    let b = ad.to_uppercase();
    if Adres::coz(&b).is_some() || Aralik::coz(&b).is_some() || matches!(b.as_str(), "R" | "C" | "TRUE" | "FALSE" | "DOĞRU" | "YANLIŞ") {
        return Err(tr("Ad bir hücre adresine benzememeli (ör. A1, R, C)."));
    }
    if b.starts_with('R') && b[1..].chars().next().is_some_and(|c| c.is_ascii_digit()) || b.starts_with('C') && b[1..].chars().all(|c| c.is_ascii_digit()) {
        return Err(tr("Ad bir hücre adresine benzememeli (ör. R1C1)."));
    }
    Ok(())
}

/// Seçimin mutlak başvurusu (`'Sayfa'!$A$1:$B$5`).
fn secim_basvurusu(h: &Hal) -> String {
    let a = h.islem_araligi();
    let ad = &h.sayfa().ad;
    let sayfa = if ad.chars().all(|c| c.is_alphanumeric() || c == '_') { ad.clone() } else { format!("'{}'", ad.replace('\'', "''")) };
    let m = |x: Adres| {
        let s = x.a1();
        let i = s.find(|c: char| c.is_ascii_digit()).unwrap_or(s.len());
        format!("${}${}", &s[..i], &s[i..])
    };
    if a.tek_mi() {
        format!("{sayfa}!{}", m(a.bas))
    } else {
        format!("{sayfa}!{}:{}", m(a.bas), m(a.son))
    }
}

/// Adın gösterdiği aralık.
pub fn araligi(k: &Kitap, t: &TanimliAd, sayfa: usize) -> Option<(usize, Aralik)> {
    k.ifade_araligi(sayfa, t.ifade.as_deref()?)
}

/// Ad kutusu: var olan ada gider; geçerli yeni bir adsa seçimi o adla tanımlar.
/// Ad işlenmediyse `false`.
pub fn ad_kutusu(ui: &Uygulama, m: &str) -> bool {
    let si = hal(|h| h.kitap.etkin);
    if let Some(hedef) = hal(|h| h.kitap.ad_bul(m, si).cloned().map(|t| araligi(&h.kitap, &t, si))) {
        match hedef {
            Some((s, a)) => {
                if s != si {
                    sayfa_sec(ui, s);
                }
                sec(ui, a.bas, a.son);
            }
            None => crate::bildir(ui, trf("“{}” adı bir aralık göstermiyor.", &[&m])),
        }
        return true;
    }
    if Aralik::coz(&m.to_uppercase()).is_some() || m.contains('!') || ad_gecerli(m).is_err() {
        return false;
    }
    hal(|h| {
        h.geri_kaydet();
        let f = secim_basvurusu(h);
        h.kitap.adlar.push(TanimliAd::yeni(m, None, f));
    });
    crate::bildir(ui, trf("“{}” adı seçime verildi.", &[&m]));
    degisti(ui);
    true
}

/// Seçim bir adın aralığıysa o ad (ad kutusunda gösterilir).
pub fn secim_adi(h: &Hal) -> Option<String> {
    let si = h.kitap.etkin;
    let sec = h.islem_araligi();
    if sec.tek_mi() {
        return None;
    }
    h.kitap.adlar.iter().filter(|t| t.kapsam.as_deref().is_none_or(|k| k == h.sayfa().ad)).find(|t| araligi(&h.kitap, t, si) == Some((si, sec))).map(|t| t.ad.clone())
}

// ------------------------------------------------------------------ pencere

fn goster(ui: &Uygulama) {
    let g = t(ui);
    let v: Vec<crate::HtAd> = hal(|h| {
        h.kitap
            .adlar
            .iter()
            .filter(|t| !t.gizli)
            .map(|t| crate::HtAd {
                ad: t.ad.as_str().into(),
                kapsam: t.kapsam.clone().unwrap_or_else(|| tr("Kitap").into()).into(),
                basvuru: gosterim(&t.formul).into(),
            })
            .collect()
    });
    g.set_tad_liste(model(v));
}

fn gosterim(f: &str) -> String {
    match formul::coz(f, false) {
        Ok(e) => format!("={}", formul::yaz(&e, true)),
        Err(_) => format!("={f}"),
    }
}

/// Görünen adlar listesindeki sıra → `adlar` sırası.
fn gercek_sira(h: &Hal, i: usize) -> Option<usize> {
    h.kitap.adlar.iter().enumerate().filter(|(_, t)| !t.gizli).nth(i).map(|(j, _)| j)
}

/// Adlar penceresi; `yeni` ise seçimden yeni ad önerir.
pub fn ac(ui: &Uygulama, yeni: bool) {
    let g = t(ui);
    if yeni {
        let (oneri_ad, basv) = hal(|h| {
            let a = h.islem_araligi();
            // Seçimin hemen üstündeki başlık (metin) ad olarak önerilir.
            let ust = (a.bas.satir > 0).then(|| Adres::yeni(a.bas.satir - 1, a.bas.sutun));
            let oner = ust
                .filter(|&u| matches!(h.kitap.deger(h.kitap.etkin, u), Deger::Metin(_)))
                .map(|u| suzgec::gorunen(&h.kitap, h.kitap.etkin, u).chars().map(|c| if c.is_alphanumeric() { c } else { '_' }).collect::<String>())
                .filter(|o| ad_gecerli(o).is_ok() && h.kitap.ad_bul(o, h.kitap.etkin).is_none())
                .unwrap_or_default();
            (oner, format!("={}", secim_basvurusu(h)))
        });
        g.set_tad_ad(oneri_ad.into());
        g.set_tad_basvuru(basv.into());
        g.set_tad_sayfa(false);
    } else {
        g.set_tad_ad("".into());
        g.set_tad_basvuru(hal(|h| format!("={}", secim_basvurusu(h))).into());
        g.set_tad_sayfa(false);
    }
    g.set_tad_secili(-1);
    goster(ui);
    g.set_tad_acik(true);
}

pub fn sec_(ui: &Uygulama, i: usize) {
    let g = t(ui);
    let Some(t_) = hal(|h| gercek_sira(h, i).map(|j| h.kitap.adlar[j].clone())) else { return };
    g.set_tad_ad(t_.ad.as_str().into());
    g.set_tad_basvuru(gosterim(&t_.formul).into());
    g.set_tad_sayfa(t_.kapsam.is_some());
    g.set_tad_secili(i as i32);
}

pub fn kaydet(ui: &Uygulama) {
    let g = t(ui);
    let ad = g.get_tad_ad().trim().to_string();
    let basv = g.get_tad_basvuru().trim().to_string();
    let secili = g.get_tad_secili();
    let sonuc = hal(|h| -> Result<(), String> {
        ad_gecerli(&ad)?;
        let f = basv.strip_prefix('=').unwrap_or(&basv);
        let e = formul::coz(f, true).map_err(|e| trf("Başvuruda hata: {}", &[&e]))?;
        let kapsam = g.get_tad_sayfa().then(|| h.sayfa().ad.clone());
        let duzenlenen = if secili >= 0 { gercek_sira(h, secili as usize) } else { None };
        if h.kitap.adlar.iter().enumerate().any(|(j, t)| Some(j) != duzenlenen && ad_esit(&t.ad, &ad) && t.kapsam == kapsam) {
            return Err(trf("“{}” adı bu kapsamda zaten var.", &[&ad]));
        }
        h.geri_kaydet();
        let mut yeni = TanimliAd::yeni(ad.clone(), kapsam, formul::yaz(&e, false));
        match duzenlenen {
            Some(j) => {
                let eski = std::mem::replace(&mut h.kitap.adlar[j], yeni.clone());
                yeni.yorum = eski.yorum;
                h.kitap.adlar[j].yorum = yeni.yorum;
            }
            None => h.kitap.adlar.push(yeni),
        }
        Ok(())
    });
    match sonuc {
        Ok(()) => {
            g.set_tad_secili(-1);
            g.set_tad_ad("".into());
            goster(ui);
            degisti(ui);
        }
        Err(e) => crate::bildir(ui, e),
    }
}

pub fn sil(ui: &Uygulama, i: usize) {
    hal(|h| {
        if let Some(j) = gercek_sira(h, i) {
            h.geri_kaydet();
            h.kitap.adlar.remove(j);
        }
    });
    t(ui).set_tad_secili(-1);
    goster(ui);
    degisti(ui);
}

pub fn git(ui: &Uygulama, i: usize) {
    let si = hal(|h| h.kitap.etkin);
    let hedef = hal(|h| gercek_sira(h, i).and_then(|j| araligi(&h.kitap, &h.kitap.adlar[j], si)));
    match hedef {
        Some((s, a)) => {
            t(ui).set_tad_acik(false);
            if s != si {
                sayfa_sec(ui, s);
            }
            sec(ui, a.bas, a.son);
        }
        None => crate::bildir(ui, tr("Bu ad bir aralık göstermiyor.")),
    }
}

/// Sayfa adı değişince adların formülleri ve kapsamları.
pub fn sayfa_adi_degisti(k: &mut Kitap, eski: &str, yeni: &str) {
    for t in &mut k.adlar {
        if let Some(e) = &t.ifade {
            let e = formul::sayfa_adi_degistir(e, eski, yeni);
            t.formul = formul::yaz(&e, false);
            t.ifade = Some(Rc::new(e));
        }
        if t.kapsam.as_deref() == Some(eski) {
            t.kapsam = Some(yeni.to_string());
        }
    }
}

pub fn sayfa_silindi(k: &mut Kitap, ad: &str) {
    k.adlar.retain(|t| t.kapsam.as_deref() != Some(ad));
    for t in &mut k.adlar {
        if let Some(e) = &t.ifade {
            let e = formul::sayfa_silindi(e, ad);
            t.formul = formul::yaz(&e, false);
            t.ifade = Some(Rc::new(e));
        }
    }
}

#[cfg(test)]
mod testler {
    use super::*;

    #[test]
    fn ad_kurallari() {
        assert!(ad_gecerli("Notlar").is_ok());
        assert!(ad_gecerli("öğrenci_listesi").is_ok());
        assert!(ad_gecerli("_x.1").is_ok());
        assert!(ad_gecerli("A1").is_err());
        assert!(ad_gecerli("ab cd").is_err());
        assert!(ad_gecerli("1abc").is_err());
        assert!(ad_gecerli("R1C1").is_err());
        assert!(ad_gecerli("C").is_err());
        assert!(ad_gecerli("XFD100").is_err());
    }

    #[test]
    fn adla_hesap() {
        let mut k = Kitap::yeni();
        k.sayfalar[0].ad = "Veri".into();
        for r in 0..3 {
            k.sayfalar[0].icerik_koy(Adres::yeni(r, 0), Icerik::Sayi((r + 1) as f64 * 10.0));
        }
        k.adlar.push(TanimliAd::yeni("Puanlar", None, "Veri!$A$1:$A$3"));
        k.adlar.push(TanimliAd::yeni("Oran", None, "0.5"));
        k.adlar.push(TanimliAd::yeni("Kendi", None, "Kendi+1"));
        let e = formul::coz("TOPLA(puanlar)*Oran", true).unwrap();
        k.sayfalar[0].icerik_koy(Adres::yeni(5, 0), Icerik::Formul(Rc::new(e)));
        k.yeniden_hesapla();
        assert_eq!(k.deger(0, Adres::yeni(5, 0)), Deger::Sayi(30.0));
        let e = formul::coz("Kendi", true).unwrap();
        assert!(matches!(k.ifade_degeri(0, Adres::yeni(6, 0), &e), Deger::Hata(_)));
        assert_eq!(araligi(&k, &k.adlar[0].clone(), 0), Some((0, Aralik::iki(Adres::default(), Adres::yeni(2, 0)))));
        sayfa_adi_degisti(&mut k, "Veri", "Sınav");
        assert_eq!(k.adlar[0].formul, "Sınav!$A$1:$A$3");
    }
}
