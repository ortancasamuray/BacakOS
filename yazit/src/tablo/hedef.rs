//! Hedef arama: formül hücresi istenen değeri verene dek bir giriş hücresini değiştirir.

use bacak_sdk::dil::{tr, trf};
use super::*;

/// `degisen`e `x` yazıp `hedef`in değerini döner (yalnız gereken formüller hesaplanır).
fn dene(k: &mut Kitap, si: usize, hedef: Adres, degisen: Adres, x: f64) -> Option<f64> {
    k.sayfalar[si].icerik_koy(degisen, Icerik::Sayi(x));
    k.onbellek.borrow_mut().clear();
    match k.deger(si, hedef) {
        Deger::Sayi(y) if y.is_finite() => Some(y),
        _ => None,
    }
}

/// `f(x) = hedef_degeri` için `x`i arar; bulunan `x` hücrede kalır.
pub fn ara(k: &mut Kitap, si: usize, hedef: Adres, istenen: f64, degisen: Adres) -> Result<(f64, f64), &'static str> {
    let x0 = match k.deger(si, degisen) {
        Deger::Sayi(n) => n,
        Deger::Bos => 0.0,
        _ => return Err(tr("Değişecek hücre sayı içermeli.")),
    };
    let tolerans = 1e-7 * istenen.abs().max(1.0);
    let f = |k: &mut Kitap, x: f64| dene(k, si, hedef, degisen, x).map(|y| y - istenen);
    let bitir = |k: &mut Kitap, x: f64| -> Result<(f64, f64), &'static str> {
        let y = dene(k, si, hedef, degisen, x).ok_or(tr("Hedef hücre sayı vermiyor."))?;
        Ok((x, y))
    };
    // 1) Sekant
    let (mut a, mut fa) = (x0, f(k, x0).ok_or(tr("Hedef hücre sayı vermiyor."))?);
    if fa.abs() <= tolerans {
        return bitir(k, a);
    }
    let mut b = if x0 == 0.0 { 1.0 } else { x0 * 1.01 + 0.01 };
    if let Some(mut fb) = f(k, b) {
        for _ in 0..60 {
            if fb.abs() <= tolerans {
                return bitir(k, b);
            }
            if fb == fa {
                break;
            }
            let c = b - fb * (b - a) / (fb - fa);
            if !c.is_finite() {
                break;
            }
            let Some(fc) = f(k, c) else { break };
            (a, fa, b, fb) = (b, fb, c, fc);
        }
    }
    // 2) İşaret değişen aralık arayıp ikiye bölme
    let f0 = f(k, x0).ok_or(tr("Hedef hücre sayı vermiyor."))?;
    let mut aralik = None;
    'ara: for us in 0..12 {
        let adim = 10f64.powi(us) * x0.abs().max(1.0) * 0.1;
        for x in [x0 + adim, x0 - adim] {
            if let Some(fx) = f(k, x) {
                if fx.abs() <= tolerans {
                    return bitir(k, x);
                }
                if fx.signum() != f0.signum() {
                    aralik = Some(if x > x0 { (x0, f0, x) } else { (x, fx, x0) });
                    break 'ara;
                }
            }
        }
    }
    let Some((mut lo, mut flo, mut hi)) = aralik else {
        dene(k, si, hedef, degisen, x0);
        return Err(tr("Çözüm bulunamadı: hedef değere ulaşan bir giriş değeri yok gibi görünüyor."));
    };
    for _ in 0..200 {
        let m = (lo + hi) / 2.0;
        let Some(fm) = f(k, m) else { break };
        if fm.abs() <= tolerans || (hi - lo).abs() < 1e-12 * m.abs().max(1.0) {
            return bitir(k, m);
        }
        if fm.signum() == flo.signum() {
            lo = m;
            flo = fm;
        } else {
            hi = m;
        }
    }
    dene(k, si, hedef, degisen, x0);
    Err(tr("Çözüm bulunamadı."))
}

pub fn ac(ui: &Uygulama) {
    let g = t(ui);
    let (hedef, formul_mu) = hal(|h| (h.imlec.a1(), matches!(h.sayfa().hucre(h.imlec).map(|c| &c.icerik), Some(Icerik::Formul(_)))));
    g.set_ha_hedef(if formul_mu { hedef.into() } else { "".into() });
    g.set_ha_deger("".into());
    g.set_ha_degisen("".into());
    g.set_ha_acik(true);
}

pub fn bul(ui: &Uygulama) {
    let g = t(ui);
    let hucre = |m: &str| Adres::coz(&m.trim().trim_start_matches('=').replace('$', "").to_uppercase());
    let sonuc = (|| -> Result<String, String> {
        let hedef = hucre(&g.get_ha_hedef()).ok_or(tr("Hedef hücre geçerli bir adres değil (ör. C10)."))?;
        let degisen = hucre(&g.get_ha_degisen()).ok_or(tr("Değişecek hücre geçerli bir adres değil (ör. B2)."))?;
        let istenen = match gorunus::girdi_coz(g.get_ha_deger().trim()).0 {
            Icerik::Sayi(n) => n,
            _ => return Err(tr("Hedef değer bir sayı olmalı.").into()),
        };
        hal(|h| -> Result<String, String> {
            let si = h.kitap.etkin;
            let s = h.sayfa();
            if !matches!(s.hucre(hedef).map(|c| &c.icerik), Some(Icerik::Formul(_))) {
                return Err(tr("Hedef hücre bir formül içermeli.").into());
            }
            if matches!(s.hucre(degisen).map(|c| &c.icerik), Some(Icerik::Formul(_))) {
                return Err(tr("Değişecek hücre formül değil, bir sayı içermeli.").into());
            }
            let kod = s.hucre(degisen).map(|c| h.kitap.stil(c.stil).sayi.clone()).unwrap_or_default();
            h.geri_kaydet();
            match ara(&mut h.kitap, si, hedef, istenen, degisen) {
                Ok((x, y)) => {
                    // Gürültüyü at: 12 anlamlı basamak.
                    let x = format!("{x:.12e}").parse::<f64>().unwrap_or(x);
                    h.kitap.sayfalar[si].icerik_koy(degisen, Icerik::Sayi(x));
                    h.kitap.yeniden_hesapla();
                    let gx = gorunus::bicimle(&Deger::Sayi(x), &kod).metin;
                    let gy = gorunus::bicimle(&Deger::Sayi(y), "").metin;
                    Ok(trf("Çözüm bulundu: {} = {} ({} = {}). Geri al ile eski değere dönülür.", &[&degisen.a1(), &gx.trim(), &hedef.a1(), &gy.trim()]))
                }
                Err(e) => {
                    if let Some(a) = h.geri.pop() {
                        h.kitap = a.kitap;
                    }
                    h.kitap.yeniden_hesapla();
                    Err(e.into())
                }
            }
        })
    })();
    match sonuc {
        Ok(m) => {
            g.set_ha_acik(false);
            crate::bildir(ui, m);
            degisti(ui);
        }
        Err(e) => crate::bildir(ui, e),
    }
}

#[cfg(test)]
mod testler {
    use super::*;

    #[test]
    fn dogrusal_ve_dogrusal_olmayan() {
        let mut k = Kitap::yeni();
        // B1 = A1*3+4 ; hedef 100 → A1 = 32
        k.sayfalar[0].icerik_koy(Adres::yeni(0, 0), Icerik::Sayi(1.0));
        let e = formul::coz("A1*3+4", true).unwrap();
        k.sayfalar[0].icerik_koy(Adres::yeni(0, 1), Icerik::Formul(Rc::new(e)));
        let (x, y) = ara(&mut k, 0, Adres::yeni(0, 1), 100.0, Adres::yeni(0, 0)).unwrap();
        assert!((x - 32.0).abs() < 1e-6 && (y - 100.0).abs() < 1e-5);
        // B2 = A2^2 ; hedef 2 → √2
        let e = formul::coz("A2^2", true).unwrap();
        k.sayfalar[0].icerik_koy(Adres::yeni(1, 1), Icerik::Formul(Rc::new(e)));
        let (x, _) = ara(&mut k, 0, Adres::yeni(1, 1), 2.0, Adres::yeni(1, 0)).unwrap();
        assert!((x.abs() - 2f64.sqrt()).abs() < 1e-5, "{x}");
        // Ulaşılamaz: A3^2 = -1
        let e = formul::coz("A3^2", true).unwrap();
        k.sayfalar[0].icerik_koy(Adres::yeni(2, 1), Icerik::Formul(Rc::new(e)));
        k.sayfalar[0].icerik_koy(Adres::yeni(2, 0), Icerik::Sayi(5.0));
        assert!(ara(&mut k, 0, Adres::yeni(2, 1), -1.0, Adres::yeni(2, 0)).is_err());
        assert_eq!(k.deger(0, Adres::yeni(2, 0)), Deger::Sayi(5.0));
        // Ortalama: C1 = ORTALAMA(D1:D3), D3 değişir → ortalama 80 olsun
        for (r, v) in [(0, 70.0), (1, 90.0), (2, 0.0)] {
            k.sayfalar[0].icerik_koy(Adres::yeni(r, 3), Icerik::Sayi(v));
        }
        let e = formul::coz("ORTALAMA(D1:D3)", true).unwrap();
        k.sayfalar[0].icerik_koy(Adres::yeni(0, 2), Icerik::Formul(Rc::new(e)));
        let (x, _) = ara(&mut k, 0, Adres::yeni(0, 2), 80.0, Adres::yeni(2, 3)).unwrap();
        assert!((x - 80.0).abs() < 1e-6);
    }
}
