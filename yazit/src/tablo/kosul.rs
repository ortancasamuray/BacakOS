//! Koşullu biçimlendirme: hücreye uygulanan farkı bulur.
//!
//! Ortalama, ilk n, yineleme ve renk ölçeği gibi bütün aralığa bakan kurallar
//! için istatistikler bir çizim boyunca bir kez hesaplanır (`Kosullar`).

use std::cell::RefCell;
use std::cmp::Ordering;
use std::collections::HashMap;

use super::formul::{self, Ifade};
use super::hesap::{karsilastir, kucuk, metne};
use super::model::{Adres, Aralik, Deger, Fark, Kitap, KosulTuru, Kosullu};

/// Bütün aralığa bakan kuralın önceden hesaplanmış bilgisi.
enum Ozet {
    Ortalama { ort: f64, sapma: f64 },
    Esik(f64),
    Sayilar(HashMap<String, u32>),
    Olcek { min: f64, max: f64 },
}

pub struct Kosullar<'a> {
    kitap: &'a Kitap,
    sayfa: usize,
    ozet: RefCell<HashMap<usize, Option<Ozet>>>,
}

fn dogru_mu(d: &Deger) -> bool {
    match d {
        Deger::Mantik(b) => *b,
        Deger::Sayi(n) => *n != 0.0,
        _ => false,
    }
}

fn renk_karis(a: u32, b: u32, t: f64) -> u32 {
    let k = |s: u32| (((((a >> s) & 255) as f64) * (1.0 - t) + (((b >> s) & 255) as f64) * t).round() as u32) << s;
    k(16) | k(8) | k(0)
}

impl<'a> Kosullar<'a> {
    pub fn yeni(kitap: &'a Kitap, sayfa: usize) -> Self {
        Kosullar { kitap, sayfa, ozet: RefCell::new(HashMap::new()) }
    }

    /// Kuralın formülünü hücreye göre kaydırıp hesaplar.
    fn hesapla(&self, k: &Kosullu, e: &Ifade, a: Adres) -> Deger {
        let kok = k.araliklar.first().map_or(a, |r| r.bas);
        let e = formul::kaydir(e, a.satir as i64 - kok.satir as i64, a.sutun as i64 - kok.sutun as i64);
        self.kitap.ifade_degeri(self.sayfa, a, &e)
    }

    fn sayilar(&self, k: &Kosullu) -> Vec<f64> {
        let s = &self.kitap.sayfalar[self.sayfa];
        let mut v = Vec::new();
        for r in &k.araliklar {
            for (a, _) in s.hucreler.iter().filter(|(a, _)| r.icinde(**a)) {
                if let Deger::Sayi(n) = self.kitap.deger(self.sayfa, *a) {
                    v.push(n);
                }
            }
        }
        v
    }

    fn ozet_hesapla(&self, k: &Kosullu) -> Option<Ozet> {
        match &k.tur {
            KosulTuru::Ortalama { .. } => {
                let v = self.sayilar(k);
                if v.is_empty() {
                    return None;
                }
                let ort = v.iter().sum::<f64>() / v.len() as f64;
                let sapma = if v.len() > 1 { (v.iter().map(|x| (x - ort).powi(2)).sum::<f64>() / (v.len() - 1) as f64).sqrt() } else { 0.0 };
                Some(Ozet::Ortalama { ort, sapma })
            }
            KosulTuru::Ilk { alt, yuzde, n } => {
                let mut v = self.sayilar(k);
                if v.is_empty() {
                    return None;
                }
                v.sort_by(|a, b| if *alt { a.partial_cmp(b) } else { b.partial_cmp(a) }.unwrap_or(Ordering::Equal));
                let adet = if *yuzde { ((v.len() as f64 * *n as f64 / 100.0).floor() as usize).max(1) } else { *n as usize };
                Some(Ozet::Esik(v[adet.clamp(1, v.len()) - 1]))
            }
            KosulTuru::Yinelenen { .. } => {
                let s = &self.kitap.sayfalar[self.sayfa];
                let mut m: HashMap<String, u32> = HashMap::new();
                for r in &k.araliklar {
                    for (a, _) in s.hucreler.iter().filter(|(a, _)| r.icinde(**a)) {
                        let d = self.kitap.deger(self.sayfa, *a);
                        if !matches!(d, Deger::Bos) {
                            *m.entry(kucuk(&metne(&d).unwrap_or_default())).or_default() += 1;
                        }
                    }
                }
                Some(Ozet::Sayilar(m))
            }
            KosulTuru::RenkOlcegi(_) | KosulTuru::VeriCubugu(_) => {
                let v = self.sayilar(k);
                let min = v.iter().copied().fold(f64::INFINITY, f64::min);
                let max = v.iter().copied().fold(f64::NEG_INFINITY, f64::max);
                (min.is_finite() && max.is_finite()).then_some(Ozet::Olcek { min, max })
            }
            _ => None,
        }
    }

    fn ozetle<R>(&self, i: usize, k: &Kosullu, f: impl FnOnce(&Ozet) -> R) -> Option<R> {
        if !self.ozet.borrow().contains_key(&i) {
            let o = self.ozet_hesapla(k);
            self.ozet.borrow_mut().insert(i, o);
        }
        self.ozet.borrow().get(&i).and_then(|o| o.as_ref()).map(f)
    }

    /// Kural hücrede tutuyorsa uygulanacak fark.
    fn kural(&self, i: usize, k: &Kosullu, a: Adres) -> Option<Fark> {
        let d = self.kitap.deger(self.sayfa, a);
        let tutar = match &k.tur {
            KosulTuru::Deger { islec, f1, f2 } => {
                let v1 = f1.as_ref().map(|e| self.hesapla(k, e, a));
                let v2 = f2.as_ref().map(|e| self.hesapla(k, e, a));
                let c = |v: &Option<Deger>| v.as_ref().map(|v| karsilastir(&d, v));
                match &**islec {
                    "between" | "notBetween" => {
                        let (Some(x), Some(y)) = (&v1, &v2) else { return None };
                        let (alt, ust) = if karsilastir(x, y) == Ordering::Greater { (y, x) } else { (x, y) };
                        let ic = karsilastir(&d, alt) != Ordering::Less && karsilastir(&d, ust) != Ordering::Greater;
                        ic == (&**islec == "between")
                    }
                    "equal" => c(&v1) == Some(Ordering::Equal),
                    "notEqual" => c(&v1).is_some_and(|o| o != Ordering::Equal),
                    "greaterThan" => c(&v1) == Some(Ordering::Greater),
                    "lessThan" => c(&v1) == Some(Ordering::Less),
                    "greaterThanOrEqual" => c(&v1).is_some_and(|o| o != Ordering::Less),
                    "lessThanOrEqual" => c(&v1).is_some_and(|o| o != Ordering::Greater),
                    _ => false,
                }
            }
            KosulTuru::Formul(e) => dogru_mu(&self.hesapla(k, e, a)),
            KosulTuru::Metin { tur, metin } => {
                let Ok(m) = metne(&d) else { return None };
                let (m, aranan) = (kucuk(&m), kucuk(metin));
                match &**tur {
                    "containsText" => m.contains(&aranan),
                    "notContainsText" => !m.contains(&aranan),
                    "beginsWith" => m.starts_with(&aranan),
                    "endsWith" => m.ends_with(&aranan),
                    _ => false,
                }
            }
            KosulTuru::Bos { tur } => {
                let bos = match &d {
                    Deger::Bos => true,
                    Deger::Metin(m) => m.trim().is_empty(),
                    _ => false,
                };
                let hata = matches!(d, Deger::Hata(_));
                match &**tur {
                    "containsBlanks" => bos,
                    "notContainsBlanks" => !bos,
                    "containsErrors" => hata,
                    "notContainsErrors" => !hata,
                    _ => false,
                }
            }
            KosulTuru::Ortalama { ustunde, esit, sapma } => {
                let Deger::Sayi(n) = d else { return None };
                self.ozetle(i, k, |o| {
                    let Ozet::Ortalama { ort, sapma: s } = o else { return false };
                    let esik = if *ustunde { ort + *sapma as f64 * s } else { ort - *sapma as f64 * s };
                    match (*ustunde, *esit) {
                        (true, true) => n >= esik,
                        (true, false) => n > esik,
                        (false, true) => n <= esik,
                        (false, false) => n < esik,
                    }
                })?
            }
            KosulTuru::Ilk { alt, .. } => {
                let Deger::Sayi(n) = d else { return None };
                self.ozetle(i, k, |o| match o {
                    Ozet::Esik(e) => {
                        if *alt {
                            n <= *e
                        } else {
                            n >= *e
                        }
                    }
                    _ => false,
                })?
            }
            KosulTuru::Yinelenen { tekil } => {
                if matches!(d, Deger::Bos) {
                    return None;
                }
                let anahtar = kucuk(&metne(&d).unwrap_or_default());
                self.ozetle(i, k, |o| match o {
                    Ozet::Sayilar(m) => (m.get(&anahtar).copied().unwrap_or(0) > 1) != *tekil,
                    _ => false,
                })?
            }
            KosulTuru::RenkOlcegi(renkler) => {
                let Deger::Sayi(n) = d else { return None };
                if renkler.len() < 2 {
                    return None;
                }
                let r = self.ozetle(i, k, |o| {
                    let Ozet::Olcek { min, max } = o else { return renkler[0] };
                    let t = if max > min { ((n - min) / (max - min)).clamp(0.0, 1.0) } else { 0.5 };
                    if renkler.len() >= 3 {
                        if t < 0.5 {
                            renk_karis(renkler[0], renkler[1], t * 2.0)
                        } else {
                            renk_karis(renkler[1], renkler[2], (t - 0.5) * 2.0)
                        }
                    } else {
                        renk_karis(renkler[0], renkler[1], t)
                    }
                })?;
                return Some(Fark { dolgu: Some(r), ..Fark::default() });
            }
            KosulTuru::VeriCubugu(_) | KosulTuru::Bilinmeyen => false,
        };
        tutar.then(|| k.fark.clone())
    }

    /// Veri çubuğu: hücre eninin (başlangıç, bitiş) oranı ve renk. Excel gibi en kısa
    /// %10, en uzun %90; eksi değer varsa sıfır ekseni aralığa göre yerleşir.
    pub fn cubuk(&self, a: Adres) -> Option<(f32, f32, u32)> {
        let s = &self.kitap.sayfalar[self.sayfa];
        for (i, k) in s.kosullu.iter().enumerate() {
            let KosulTuru::VeriCubugu(renk) = k.tur else { continue };
            if !k.araliklar.iter().any(|r: &Aralik| r.icinde(a)) {
                continue;
            }
            let Deger::Sayi(n) = self.kitap.deger(self.sayfa, a) else { return None };
            return self.ozetle(i, k, |o| {
                let Ozet::Olcek { min, max } = o else { return None };
                let (alt, ust) = (min.min(0.0), max.max(0.0));
                if ust - alt <= 0.0 {
                    return Some((0.0, 0.1, renk));
                }
                if alt < 0.0 {
                    let eksen = (-alt / (ust - alt)) as f32;
                    let t = ((n - alt) / (ust - alt)) as f32;
                    return Some((eksen.min(t), eksen.max(t), if n < 0.0 { 0xFF0000 } else { renk }));
                }
                let t = ((n - *min) / (*max - *min).max(1e-12)).clamp(0.0, 1.0) as f32;
                Some((0.0, if *max > *min { 0.1 + 0.8 * t } else { 0.9 }, renk))
            })?;
        }
        None
    }

    /// Hücreye uygulanacak birleşik fark (öncelik sırasıyla; önceki kural kazanır).
    pub fn fark(&self, a: Adres) -> Option<Fark> {
        let s = &self.kitap.sayfalar[self.sayfa];
        let mut sonuc: Option<Fark> = None;
        for (i, k) in s.kosullu.iter().enumerate() {
            if !k.araliklar.iter().any(|r: &Aralik| r.icinde(a)) {
                continue;
            }
            if let Some(f) = self.kural(i, k, a) {
                let o = sonuc.get_or_insert_with(Fark::default);
                o.dolgu = o.dolgu.or(f.dolgu);
                o.renk = o.renk.or(f.renk);
                o.kalin = o.kalin.or(f.kalin);
                o.italik = o.italik.or(f.italik);
                o.alti = o.alti.or(f.alti);
                o.ustu = o.ustu.or(f.ustu);
                o.sayi = o.sayi.clone().or(f.sayi);
                if k.dur {
                    break;
                }
            }
        }
        sonuc
    }
}
