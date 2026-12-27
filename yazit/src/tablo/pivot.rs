//! Pivot tablo: kaynak aralığı satır/sütun alanlarına göre gruplayıp özetler.

use bacak_sdk::dil::{tr, trf};
use std::collections::HashMap;

use super::*;
use model::{Hata, Pivot, Toplama};

/// Pivot hücresinin görünümü.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Gorunum {
    Duz,
    Baslik,
    AraToplam,
    GenelToplam,
}

/// Hesaplanan pivot: satır satır hücreler.
pub struct Cikti {
    pub satirlar: Vec<Vec<(Deger, Gorunum, bool)>>,
}

#[derive(Clone, Copy, Default)]
struct Birikim {
    toplam: f64,
    sayi: u32,
    dolu: u32,
    en_kucuk: f64,
    en_buyuk: f64,
}

impl Birikim {
    fn ekle(&mut self, d: &Deger) {
        match d {
            Deger::Bos => {}
            Deger::Sayi(x) => {
                if self.sayi == 0 {
                    self.en_kucuk = *x;
                    self.en_buyuk = *x;
                }
                self.toplam += x;
                self.sayi += 1;
                self.en_kucuk = self.en_kucuk.min(*x);
                self.en_buyuk = self.en_buyuk.max(*x);
                self.dolu += 1;
            }
            _ => self.dolu += 1,
        }
    }

    fn sonuc(&self, t: Toplama) -> Deger {
        match t {
            Toplama::Toplam => Deger::Sayi(self.toplam),
            Toplama::Say => Deger::Sayi(self.dolu as f64),
            Toplama::Ortalama if self.sayi == 0 => Deger::Hata(Hata::Bolme),
            Toplama::Ortalama => Deger::Sayi(self.toplam / self.sayi as f64),
            Toplama::EnBuyuk => Deger::Sayi(if self.sayi == 0 { 0.0 } else { self.en_buyuk }),
            Toplama::EnKucuk => Deger::Sayi(if self.sayi == 0 { 0.0 } else { self.en_kucuk }),
        }
    }
}

/// Kaynak aralığın alan adları (başlık satırı).
pub fn alan_adlari(k: &Kitap, si: usize, kaynak: &Aralik) -> Vec<String> {
    (kaynak.bas.sutun..=kaynak.son.sutun)
        .map(|c| {
            let m = suzgec::gorunen(k, si, Adres::yeni(kaynak.bas.satir, c));
            if m.is_empty() {
                trf("Sütun {}", &[&(c - kaynak.bas.sutun + 1)])
            } else {
                m
            }
        })
        .collect()
}

/// Değer alanının başlığı: "Toplam: Not".
pub fn deger_basligi(adlar: &[String], (alan, t): (u32, Toplama)) -> String {
    format!("{}: {}", t.ad(), adlar.get(alan as usize).map_or("", String::as_str))
}

/// Bir alanın sıralı benzersiz değerleri: (değer, görünen metin).
pub type Ogeler = Vec<(Deger, String)>;

/// Öğe sırası: sayılar, metinler (Türkçe), boşlar en sonda.
fn kiyas(a: &(Deger, String), b: &(Deger, String)) -> std::cmp::Ordering {
    match (&a.0, &b.0) {
        (Deger::Bos, Deger::Bos) => std::cmp::Ordering::Equal,
        (Deger::Bos, _) => std::cmp::Ordering::Greater,
        (_, Deger::Bos) => std::cmp::Ordering::Less,
        (x, y) => hesap::karsilastir(x, y).then_with(|| hesap::turkce_sira(&a.1, &b.1)),
    }
}

/// Kaynak kayıtları ve eksen alanlarının öğeleri.
pub struct Kayitlar {
    /// Alan başına öğeler (yalnız eksen alanlarında dolu).
    pub ogeler: HashMap<u32, Ogeler>,
    /// Kayıt başına: eksen alanı → öğe sırası.
    sira: Vec<HashMap<u32, usize>>,
    degerler: Vec<Vec<Deger>>,
}

pub fn kayitlar(k: &Kitap, p: &Pivot) -> Option<Kayitlar> {
    let si = k.sayfa_bul(&p.kaynak_sayfa)?;
    let a = p.kaynak;
    let eksen: Vec<u32> = p.satirlar.iter().copied().chain(p.sutun).collect();
    let mut gorulen: HashMap<u32, HashMap<String, usize>> = HashMap::new();
    let mut ogeler: HashMap<u32, Ogeler> = eksen.iter().map(|&f| (f, Vec::new())).collect();
    let mut ham_sira: Vec<HashMap<u32, usize>> = Vec::new();
    let mut degerler = Vec::new();
    let s = &k.sayfalar[si];
    for r in a.bas.satir + 1..=a.son.satir {
        // Tamamen boş satırlar kayıt sayılmaz.
        if (a.bas.sutun..=a.son.sutun).all(|c| s.hucre(Adres::yeni(r, c)).is_none_or(|h| matches!(h.icerik, Icerik::Bos))) {
            continue;
        }
        let mut sira = HashMap::new();
        for &f in &eksen {
            let adr = Adres::yeni(r, a.bas.sutun + f);
            let metin = suzgec::gorunen(k, si, adr);
            let g = gorulen.entry(f).or_default();
            let n = g.len();
            let i = *g.entry(metin.clone()).or_insert_with(|| {
                ogeler.get_mut(&f).unwrap().push((k.deger(si, adr), metin));
                n
            });
            sira.insert(f, i);
        }
        ham_sira.push(sira);
        degerler.push(p.degerler.iter().map(|&(f, _)| k.deger(si, Adres::yeni(r, a.bas.sutun + f))).collect());
    }
    // Öğeleri sırala, kayıtlardaki sıraları yeniden eşle.
    let mut eslem: HashMap<u32, Vec<usize>> = HashMap::new();
    for (f, v) in ogeler.iter_mut() {
        let mut d: Vec<(usize, (Deger, String))> = v.drain(..).enumerate().collect();
        d.sort_by(|x, y| kiyas(&x.1, &y.1));
        let mut e = vec![0; d.len()];
        for (yeni, (eski, _)) in d.iter().enumerate() {
            e[*eski] = yeni;
        }
        *v = d.into_iter().map(|(_, o)| o).collect();
        eslem.insert(*f, e);
    }
    let sira = ham_sira.into_iter().map(|m| m.into_iter().map(|(f, i)| (f, eslem[&f][i])).collect()).collect();
    Some(Kayitlar { ogeler, sira, degerler })
}

/// Satır yolu (öneki) ve sütun öğesi → değer birikimleri.
type Birikimler = HashMap<(Vec<usize>, Option<usize>), Vec<Birikim>>;

pub fn hesapla(k: &Kitap, p: &Pivot) -> Result<Cikti, &'static str> {
    if p.degerler.is_empty() {
        return Err(tr("En az bir değer alanı seçin."));
    }
    let si = k.sayfa_bul(&p.kaynak_sayfa).ok_or(tr("Pivot tablonun kaynak sayfası bulunamadı."))?;
    let adlar = alan_adlari(k, si, &p.kaynak);
    let kay = kayitlar(k, p).ok_or(tr("Pivot tablonun kaynak sayfası bulunamadı."))?;
    let m = p.degerler.len();
    let mut b: Birikimler = HashMap::new();
    for (sira, degerler) in kay.sira.iter().zip(&kay.degerler) {
        let yol: Vec<usize> = p.satirlar.iter().map(|f| sira[f]).collect();
        let sutun = p.sutun.map(|f| sira[&f]);
        for n in 0..=yol.len() {
            for c in [None, sutun] {
                let e = b.entry((yol[..n].to_vec(), c)).or_insert_with(|| vec![Birikim::default(); m]);
                for (i, d) in degerler.iter().enumerate() {
                    e[i].ekle(d);
                }
                if sutun.is_none() {
                    break;
                }
            }
        }
    }
    let sutun_ogeleri: Ogeler = p.sutun.map(|f| kay.ogeler[&f].clone()).unwrap_or_default();
    let nr = p.satirlar.len();
    let bos = || (Deger::Bos, Gorunum::Duz, false);
    let metin = |s: &str, g: Gorunum| (Deger::Metin(s.into()), g, false);
    // Bir satırın değer hücreleri.
    let degerler = |yol: &[usize], g: Gorunum| -> Vec<(Deger, Gorunum, bool)> {
        let al = |c: Option<usize>, i: usize| -> (Deger, Gorunum, bool) {
            let t = p.degerler[i].1;
            match b.get(&(yol.to_vec(), c)) {
                Some(e) => (e[i].sonuc(t), g, t == Toplama::Ortalama),
                None => (Deger::Bos, g, false),
            }
        };
        if p.sutun.is_some() {
            (0..sutun_ogeleri.len()).map(|c| al(Some(c), 0)).chain([al(None, 0)]).collect()
        } else {
            (0..m).map(|i| al(None, i)).collect()
        }
    };
    let mut satirlar = Vec::new();
    if let Some(sf) = p.sutun {
        let mut ust = vec![metin(&deger_basligi(&adlar, p.degerler[0]), Gorunum::Baslik)];
        ust.extend((1..nr.max(1)).map(|_| (Deger::Bos, Gorunum::Baslik, false)));
        ust.push(metin(&adlar[sf as usize], Gorunum::Baslik));
        ust.extend((0..sutun_ogeleri.len()).map(|_| (Deger::Bos, Gorunum::Baslik, false)));
        satirlar.push(ust);
        let mut ikinci: Vec<_> = p.satirlar.iter().map(|&f| metin(&adlar[f as usize], Gorunum::Baslik)).collect();
        ikinci.extend(sutun_ogeleri.iter().map(|(d, _)| (d.clone(), Gorunum::Baslik, false)));
        ikinci.push(metin(tr("Genel Toplam"), Gorunum::Baslik));
        satirlar.push(ikinci);
    } else {
        let mut ust: Vec<_> = p.satirlar.iter().map(|&f| metin(&adlar[f as usize], Gorunum::Baslik)).collect();
        ust.extend(p.degerler.iter().map(|&d| metin(&deger_basligi(&adlar, d), Gorunum::Baslik)));
        satirlar.push(ust);
    }
    let og = |i: usize| &kay.ogeler[&p.satirlar[i]];
    match nr {
        0 => {}
        1 => {
            for (a, (d, _)) in og(0).iter().enumerate() {
                if !b.contains_key(&(vec![a], None)) {
                    continue;
                }
                let mut r = vec![(d.clone(), Gorunum::Duz, false)];
                r.extend(degerler(&[a], Gorunum::Duz));
                satirlar.push(r);
            }
        }
        _ => {
            for (a, (d, ad)) in og(0).iter().enumerate() {
                if !b.contains_key(&(vec![a], None)) {
                    continue;
                }
                let mut ilk = true;
                for (c, (d2, _)) in og(1).iter().enumerate() {
                    if !b.contains_key(&(vec![a, c], None)) {
                        continue;
                    }
                    let mut r = vec![if ilk { (d.clone(), Gorunum::Duz, false) } else { bos() }, (d2.clone(), Gorunum::Duz, false)];
                    r.extend(degerler(&[a, c], Gorunum::Duz));
                    satirlar.push(r);
                    ilk = false;
                }
                let mut r = vec![metin(&trf("{} Toplam", &[&ad]), Gorunum::AraToplam), (Deger::Bos, Gorunum::AraToplam, false)];
                r.extend(degerler(&[a], Gorunum::AraToplam));
                satirlar.push(r);
            }
        }
    }
    let mut genel: Vec<_> = Vec::new();
    if nr > 0 {
        genel.push(metin(tr("Genel Toplam"), Gorunum::GenelToplam));
        genel.extend((1..nr).map(|_| (Deger::Bos, Gorunum::GenelToplam, false)));
    }
    genel.extend(degerler(&[], Gorunum::GenelToplam));
    satirlar.push(genel);
    Ok(Cikti { satirlar })
}

/// Pivotu hesaplayıp sayfaya yazar (eski alanı temizler).
pub fn yaz(k: &mut Kitap, si: usize, pi: usize) -> Result<(), &'static str> {
    let p = k.sayfalar[si].pivotlar[pi].clone();
    let c = hesapla(k, &p)?;
    let baslik = k.stil_ekle(Stil { kalin: true, dolgu: Some(0xDDEBF7), ..Stil::default() });
    let ara = k.stil_ekle(Stil { kalin: true, ..Stil::default() });
    let ortalama = k.stil_ekle(Stil { sayi: "#,##0.00".into(), ..Stil::default() });
    let ortalama_kalin = k.stil_ekle(Stil { sayi: "#,##0.00".into(), kalin: true, ..Stil::default() });
    let ortalama_baslik = k.stil_ekle(Stil { sayi: "#,##0.00".into(), kalin: true, dolgu: Some(0xDDEBF7), ..Stil::default() });
    let s = &mut k.sayfalar[si];
    if let Some(a) = p.alan {
        for r in a.bas.satir..=a.son.satir {
            for col in a.bas.sutun..=a.son.sutun {
                s.hucreler.remove(&Adres::yeni(r, col));
            }
        }
    }
    let mut en = 0;
    for (i, satir) in c.satirlar.iter().enumerate() {
        en = en.max(satir.len());
        for (j, (d, g, ort)) in satir.iter().enumerate() {
            let stil = match (g, ort) {
                (Gorunum::Duz, false) => 0,
                (Gorunum::Duz, true) => ortalama,
                (Gorunum::AraToplam, false) => ara,
                (Gorunum::AraToplam, true) => ortalama_kalin,
                (_, false) => baslik,
                (_, true) => ortalama_baslik,
            };
            let icerik = match d {
                Deger::Bos => Icerik::Bos,
                Deger::Sayi(x) => Icerik::Sayi(*x),
                Deger::Metin(m) => Icerik::Metin(m.clone()),
                Deger::Mantik(b) => Icerik::Mantik(*b),
                Deger::Hata(h) => Icerik::Hata(*h),
            };
            if matches!(icerik, Icerik::Bos) && stil == 0 {
                continue;
            }
            s.hucreler.insert(Adres::yeni(p.hedef.satir + i as u32, p.hedef.sutun + j as u32), Hucre { icerik, stil });
        }
    }
    // Sütunlar metne göre genişler (daralmaz).
    for j in 0..en {
        let uzun = c.satirlar.iter().filter_map(|r| r.get(j)).map(|(d, ..)| match d {
            Deger::Metin(m) => m.chars().count(),
            Deger::Sayi(x) => sayi(*x).len().min(12),
            _ => 0,
        });
        let gerek = (uzun.max().unwrap_or(0) as f32 * 7.5 + 14.0).min(260.0);
        let col = p.hedef.sutun + j as u32;
        if gerek > s.sutun_eni(col) {
            s.sutun_en.insert(col, gerek);
        }
    }
    s.degisti();
    let alan = Aralik::iki(p.hedef, Adres::yeni(p.hedef.satir + c.satirlar.len() as u32 - 1, p.hedef.sutun + en.max(1) as u32 - 1));
    let p = &mut s.pivotlar[pi];
    p.alan = Some(alan);
    p.yeni = true;
    k.yeniden_hesapla();
    Ok(())
}

/// Kitaptaki bütün pivotları yeniler; yenilenen sayısı.
pub fn hepsini_yenile(k: &mut Kitap) -> usize {
    let mut n = 0;
    for si in 0..k.sayfalar.len() {
        for pi in 0..k.sayfalar[si].pivotlar.len() {
            if yaz(k, si, pi).is_ok() {
                n += 1;
            }
        }
    }
    n
}

#[cfg(test)]
mod testler {
    use super::*;

    fn kitap() -> Kitap {
        let mut k = Kitap::yeni();
        let s = &mut k.sayfalar[0];
        s.ad = "Veri".into();
        let satirlar: [(&str, &str, f64); 6] = [("Fatma", "9-A", 95.0), ("Ayşe", "9-B", 92.0), ("Ali", "9-A", 85.0), ("Ece", "9-B", 77.0), ("Can", "9-A", 70.0), ("Deniz", "9-C", 60.0)];
        for (c, b) in ["Ad", "Sınıf", "Not"].iter().enumerate() {
            s.icerik_koy(Adres::yeni(0, c as u32), Icerik::Metin((*b).into()));
        }
        for (r, (a, sn, n)) in satirlar.iter().enumerate() {
            let r = r as u32 + 1;
            s.icerik_koy(Adres::yeni(r, 0), Icerik::Metin((*a).into()));
            s.icerik_koy(Adres::yeni(r, 1), Icerik::Metin((*sn).into()));
            s.icerik_koy(Adres::yeni(r, 2), Icerik::Sayi(*n));
        }
        k.sayfalar.push(Sayfa::yeni("Pivot"));
        k
    }

    fn pivot(satirlar: Vec<u32>, sutun: Option<u32>, degerler: Vec<(u32, Toplama)>) -> Pivot {
        Pivot { ad: "P1".into(), kaynak_sayfa: "Veri".into(), kaynak: Aralik::iki(Adres::default(), Adres::yeni(6, 2)), hedef: Adres::yeni(2, 0), satirlar, sutun, degerler, alan: None, yeni: true, ozgun_yol: None }
    }

    fn metinler(c: &Cikti) -> Vec<Vec<String>> {
        c.satirlar
            .iter()
            .map(|r| {
                r.iter()
                    .map(|(d, ..)| match d {
                        Deger::Sayi(x) => formul::sayi_yaz(*x, false),
                        Deger::Metin(m) => m.to_string(),
                        _ => String::new(),
                    })
                    .collect()
            })
            .collect()
    }

    #[test]
    fn tek_satir_alani() {
        let k = kitap();
        let c = hesapla(&k, &pivot(vec![1], None, vec![(2, Toplama::Toplam), (2, Toplama::Say)])).unwrap();
        assert_eq!(metinler(&c), vec![vec!["Sınıf", "Toplam: Not", "Say: Not"], vec!["9-A", "250", "3"], vec!["9-B", "169", "2"], vec!["9-C", "60", "1"], vec!["Genel Toplam", "479", "6"]]);
    }

    #[test]
    fn sutun_alani_ve_ara_toplam() {
        let k = kitap();
        let c = hesapla(&k, &pivot(vec![0], Some(1), vec![(2, Toplama::EnBuyuk)])).unwrap();
        let m = metinler(&c);
        assert_eq!(m[0], vec!["En büyük: Not", "Sınıf", "", "", ""]);
        assert_eq!(m[1], vec!["Ad", "9-A", "9-B", "9-C", "Genel Toplam"]);
        // Türkçe sıra: Ali, Ayşe, Can, Deniz, Ece, Fatma
        assert_eq!(m[2], vec!["Ali", "85", "", "", "85"]);
        assert_eq!(m.last().unwrap(), &vec!["Genel Toplam", "95", "92", "60", "95"]);
        let c = hesapla(&k, &pivot(vec![1, 0], None, vec![(2, Toplama::Ortalama)])).unwrap();
        let m = metinler(&c);
        assert_eq!(m[1], vec!["9-A", "Ali", "85"]);
        assert_eq!(&m[4][..2], &["9-A Toplam".to_string(), String::new()]);
        assert!(m[4][2].starts_with("83.33"), "{:?}", m[4]);
    }

    #[test]
    fn yazma_ve_yenileme() {
        let mut k = kitap();
        k.sayfalar[1].pivotlar.push(pivot(vec![1], None, vec![(2, Toplama::Toplam)]));
        yaz(&mut k, 1, 0).unwrap();
        assert_eq!(k.deger(1, Adres::yeni(3, 1)), Deger::Sayi(250.0));
        assert_eq!(k.sayfalar[1].pivotlar[0].alan, Some(Aralik::iki(Adres::yeni(2, 0), Adres::yeni(6, 1))));
        k.sayfalar[0].icerik_koy(Adres::yeni(1, 2), Icerik::Sayi(100.0));
        assert_eq!(hepsini_yenile(&mut k), 1);
        assert_eq!(k.deger(1, Adres::yeni(3, 1)), Deger::Sayi(255.0));
    }
}

// ------------------------------------------------------------------ pencere

/// Açık pivot penceresi.
struct Taslak {
    kaynak_sayfa: String,
    kaynak: Aralik,
    adlar: Vec<String>,
    /// Alan başına rol: 0 yok, 1 satır, 2 sütun, 3 değer.
    roller: Vec<u8>,
    toplama: Vec<Toplama>,
    /// Satır alanlarının seçilme sırası.
    satir_sira: Vec<u32>,
    /// Düzenlenen pivot (sayfa, sıra).
    duzenlenen: Option<(usize, usize)>,
}

thread_local! {
    static TASLAK: RefCell<Option<Taslak>> = const { RefCell::new(None) };
}

fn goster(ui: &Uygulama) {
    let g = t(ui);
    TASLAK.with(|ts| {
        let ts = ts.borrow();
        let Some(ts) = ts.as_ref() else {
            g.set_pivot_acik(false);
            return;
        };
        let v: Vec<crate::HtPivotAlan> = ts
            .adlar
            .iter()
            .enumerate()
            .map(|(i, ad)| crate::HtPivotAlan {
                ad: ad.as_str().into(),
                rol: ts.roller[i] as i32,
                toplama: ts.toplama[i].ad().into(),
                sira: ts.satir_sira.iter().position(|&f| f == i as u32).map_or(0, |p| p as i32 + 1),
            })
            .collect();
        g.set_pivot_alanlar(model(v));
        g.set_pivot_kaynak(format!("{}!{}", ts.kaynak_sayfa, ts.kaynak.a1()).into());
        g.set_pivot_duzenle(ts.duzenlenen.is_some());
        g.set_pivot_acik(true);
    });
}

/// Pivot penceresini açar: imleç bir pivotun içindeyse onu düzenler.
pub fn ac(ui: &Uygulama) {
    let sonuc = hal(|h| -> Result<Taslak, &'static str> {
        let si = h.kitap.etkin;
        let imlec = h.imlec;
        if let Some(pi) = h.sayfa().pivotlar.iter().position(|p| p.alan.is_some_and(|a| a.icinde(imlec))) {
            let p = &h.sayfa().pivotlar[pi];
            let ksi = h.kitap.sayfa_bul(&p.kaynak_sayfa).ok_or("Pivot tablonun kaynak sayfası bulunamadı.")?;
            let adlar = alan_adlari(&h.kitap, ksi, &p.kaynak);
            let mut roller = vec![0u8; adlar.len()];
            let mut toplama = vec![Toplama::Toplam; adlar.len()];
            for &f in &p.satirlar {
                if let Some(r) = roller.get_mut(f as usize) {
                    *r = 1;
                }
            }
            if let Some(r) = p.sutun.and_then(|f| roller.get_mut(f as usize)) {
                *r = 2;
            }
            for &(f, tp) in &p.degerler {
                if let Some(r) = roller.get_mut(f as usize) {
                    *r = 3;
                    toplama[f as usize] = tp;
                }
            }
            return Ok(Taslak { kaynak_sayfa: p.kaynak_sayfa.clone(), kaynak: p.kaynak, adlar, roller, toplama, satir_sira: p.satirlar.clone(), duzenlenen: Some((si, pi)) });
        }
        let sec = h.secim();
        let kaynak = if sec.tek_mi() { gecerli_bolge(h) } else { sec };
        if kaynak.son.satir <= kaynak.bas.satir {
            return Err(tr("Pivot tablo için başlık satırı olan, en az iki satırlık bir veri alanı seçin."));
        }
        if kaynak.sutun_sayisi() > 200 {
            return Err(tr("Pivot tablo kaynağı en çok 200 sütun olabilir."));
        }
        let adlar = alan_adlari(&h.kitap, si, &kaynak);
        // Öneri: ilk metin sütunu satıra, son sayı sütunu değere.
        let mut roller = vec![0u8; adlar.len()];
        let ilk_veri = kaynak.bas.satir + 1;
        let tur = |c: u32| h.kitap.deger(si, Adres::yeni(ilk_veri, kaynak.bas.sutun + c));
        let mut satir_sira = Vec::new();
        if let Some(c) = (0..adlar.len() as u32).find(|&c| matches!(tur(c), Deger::Metin(_))) {
            roller[c as usize] = 1;
            satir_sira.push(c);
        }
        if let Some(c) = (0..adlar.len() as u32).rev().find(|&c| matches!(tur(c), Deger::Sayi(_)) && roller[c as usize] == 0) {
            roller[c as usize] = 3;
        }
        Ok(Taslak { kaynak_sayfa: h.sayfa().ad.clone(), kaynak, toplama: vec![Toplama::Toplam; adlar.len()], adlar, roller, satir_sira, duzenlenen: None })
    });
    match sonuc {
        Ok(ts) => {
            TASLAK.with(|t| *t.borrow_mut() = Some(ts));
            goster(ui);
        }
        Err(e) => crate::bildir(ui, e),
    }
}

/// Alanın rolünü değiştirir (aynı role yeniden basınca kaldırır).
pub fn rol(ui: &Uygulama, i: usize, rol: u8) {
    let ileti = TASLAK.with(|ts| {
        let mut ts = ts.borrow_mut();
        let ts = ts.as_mut()?;
        let eski = *ts.roller.get(i)?;
        let yeni = if eski == rol { 0 } else { rol };
        if yeni == 1 && ts.satir_sira.len() >= 2 {
            return Some(tr("En çok iki satır alanı seçilebilir."));
        }
        if yeni == 2 {
            // Tek sütun alanı.
            for r in ts.roller.iter_mut().filter(|r| **r == 2) {
                *r = 0;
            }
        }
        ts.roller[i] = yeni;
        ts.satir_sira.retain(|&f| f != i as u32);
        if yeni == 1 {
            ts.satir_sira.push(i as u32);
        }
        None
    });
    if let Some(e) = ileti {
        crate::bildir(ui, e);
    }
    goster(ui);
}

pub fn toplama(ui: &Uygulama, i: usize) {
    TASLAK.with(|ts| {
        if let Some(t) = ts.borrow_mut().as_mut().and_then(|ts| ts.toplama.get_mut(i)) {
            let n = Toplama::HEPSI.iter().position(|x| x == t).unwrap_or(0);
            *t = Toplama::HEPSI[(n + 1) % Toplama::HEPSI.len()];
        }
    });
    goster(ui);
}

pub fn vazgec(ui: &Uygulama) {
    TASLAK.with(|t| *t.borrow_mut() = None);
    goster(ui);
}

pub fn tamam(ui: &Uygulama) {
    let Some(ts) = TASLAK.with(|t| t.borrow_mut().take()) else { return };
    let degerler: Vec<(u32, Toplama)> = (0..ts.adlar.len()).filter(|&i| ts.roller[i] == 3).map(|i| (i as u32, ts.toplama[i])).collect();
    let sutun = (0..ts.adlar.len()).find(|&i| ts.roller[i] == 2).map(|i| i as u32);
    let hata = if degerler.is_empty() {
        Some(tr("En az bir değer alanı seçin."))
    } else if sutun.is_some() && degerler.len() > 1 {
        Some(tr("Sütun alanı varken tek değer alanı kullanılabilir."))
    } else if sutun.is_some() && ts.satir_sira.is_empty() {
        Some(tr("Sütun alanı için bir satır alanı da seçin."))
    } else {
        None
    };
    if let Some(e) = hata {
        TASLAK.with(|t| *t.borrow_mut() = Some(ts));
        return crate::bildir(ui, e);
    }
    let sonuc = hal(|h| -> Result<usize, &'static str> {
        h.geri_kaydet();
        let (si, pi) = match ts.duzenlenen {
            Some((si, pi)) => {
                let p = &mut h.kitap.sayfalar[si].pivotlar[pi];
                p.satirlar = ts.satir_sira.clone();
                p.sutun = sutun;
                p.degerler = degerler.clone();
                (si, pi)
            }
            None => {
                let ad = (1..).map(|n| format!("Pivot{n}")).find(|a| h.kitap.sayfa_bul(a).is_none()).unwrap_or_default();
                let si = h.kitap.etkin;
                let mut s = Sayfa::yeni(ad);
                let pno = h.kitap.sayfalar.iter().map(|s| s.pivotlar.len()).sum::<usize>() + 1;
                s.pivotlar.push(Pivot {
                    ad: format!("PivotTablo{pno}"),
                    kaynak_sayfa: ts.kaynak_sayfa.clone(),
                    kaynak: ts.kaynak,
                    hedef: Adres::yeni(2, 0),
                    satirlar: ts.satir_sira.clone(),
                    sutun,
                    degerler: degerler.clone(),
                    alan: None,
                    yeni: true,
                    ozgun_yol: None,
                });
                s.sutun_en.insert(0, 130.0);
                h.kitap.sayfalar.insert(si, s);
                (si, 0)
            }
        };
        match yaz(&mut h.kitap, si, pi) {
            Ok(()) => Ok(si),
            Err(e) => {
                if let Some(a) = h.geri.pop() {
                    h.kitap = a.kitap;
                }
                Err(e)
            }
        }
    });
    goster(ui);
    match sonuc {
        Ok(si) => {
            sayfa_sec(ui, si);
            degisti(ui);
        }
        Err(e) => crate::bildir(ui, e),
    }
}

pub fn yenile(ui: &Uygulama) {
    let n = hal(|h| {
        if h.kitap.sayfalar.iter().all(|s| s.pivotlar.is_empty()) {
            return 0;
        }
        h.geri_kaydet();
        hepsini_yenile(&mut h.kitap)
    });
    if n == 0 {
        return crate::bildir(ui, tr("Kitapta pivot tablo yok."));
    }
    crate::bildir(ui, format!("{n} pivot tablo yenilendi."));
    degisti(ui);
}

// ------------------------------------------------------------------ XLSX

use super::xlsx::xml_kac;

fn sayi(x: f64) -> String {
    formul::sayi_yaz(x, false)
}

fn oge_xml(d: &Deger) -> String {
    match d {
        Deger::Bos => "<m/>".into(),
        Deger::Sayi(x) => format!("<n v=\"{}\"/>", sayi(*x)),
        Deger::Metin(m) => format!("<s v=\"{}\"/>", xml_kac(m)),
        Deger::Mantik(b) => format!("<b v=\"{}\"/>", u8::from(*b)),
        Deger::Hata(h) => format!("<e v=\"{}\"/>", h.en()),
    }
}

/// `pivotCacheDefinition` (kayıtsız; Excel açılışta yeniler).
pub fn xlsx_onbellek(k: &Kitap, p: &Pivot) -> Option<String> {
    let si = k.sayfa_bul(&p.kaynak_sayfa)?;
    let kay = kayitlar(k, p)?;
    let adlar = alan_adlari(k, si, &p.kaynak);
    let a = p.kaynak;
    let mut o = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<pivotCacheDefinition xmlns=\"{}\" xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\" saveData=\"0\" refreshOnLoad=\"1\" createdVersion=\"6\" refreshedVersion=\"6\" minRefreshableVersion=\"3\" recordCount=\"{}\"><cacheSource type=\"worksheet\"><worksheetSource ref=\"{}\" sheet=\"{}\"/></cacheSource><cacheFields count=\"{}\">",
        super::xlsx::ANA,
        kay.sira.len(),
        a.a1(),
        xml_kac(&p.kaynak_sayfa),
        adlar.len()
    );
    for (f, ad) in adlar.iter().enumerate() {
        let f = f as u32;
        o.push_str(&format!("<cacheField name=\"{}\" numFmtId=\"0\">", xml_kac(ad)));
        match kay.ogeler.get(&f) {
            Some(ogeler) => {
                let sayi_mi = ogeler.iter().all(|(d, _)| matches!(d, Deger::Sayi(_)));
                let bos_var = ogeler.iter().any(|(d, _)| matches!(d, Deger::Bos));
                let mut nit = String::new();
                if sayi_mi && !ogeler.is_empty() {
                    nit.push_str(" containsSemiMixedTypes=\"0\" containsString=\"0\" containsNumber=\"1\"");
                } else if ogeler.iter().any(|(d, _)| matches!(d, Deger::Sayi(_))) {
                    nit.push_str(" containsNumber=\"1\" containsMixedTypes=\"1\"");
                }
                if bos_var {
                    nit.push_str(" containsBlank=\"1\"");
                }
                o.push_str(&format!("<sharedItems{nit} count=\"{}\">", ogeler.len()));
                for (d, _) in ogeler {
                    o.push_str(&oge_xml(d));
                }
                o.push_str("</sharedItems>");
            }
            None => {
                // Değer alanı: sayıysa en küçük/en büyük.
                let v: Vec<Deger> = (a.bas.satir + 1..=a.son.satir).map(|r| k.deger(si, Adres::yeni(r, a.bas.sutun + f))).filter(|d| !matches!(d, Deger::Bos)).collect();
                let sayilar: Vec<f64> = v.iter().filter_map(|d| if let Deger::Sayi(x) = d { Some(*x) } else { None }).collect();
                if !v.is_empty() && sayilar.len() == v.len() {
                    let (mn, mx) = sayilar.iter().fold((f64::MAX, f64::MIN), |(a, b), &x| (a.min(x), b.max(x)));
                    o.push_str(&format!("<sharedItems containsSemiMixedTypes=\"0\" containsString=\"0\" containsNumber=\"1\" minValue=\"{}\" maxValue=\"{}\"/>", sayi(mn), sayi(mx)));
                } else {
                    o.push_str("<sharedItems/>");
                }
            }
        }
        o.push_str("</cacheField>");
    }
    o.push_str("</cacheFields></pivotCacheDefinition>");
    Some(o)
}

/// `pivotTableDefinition` (tablo düzeni, çıktı alanıyla aynı).
pub fn xlsx_tablo(k: &Kitap, p: &Pivot, onbellek_no: u32) -> Option<String> {
    let si = k.sayfa_bul(&p.kaynak_sayfa)?;
    let kay = kayitlar(k, p)?;
    let adlar = alan_adlari(k, si, &p.kaynak);
    let alan = p.alan?;
    let nr = p.satirlar.len();
    let m = p.degerler.len();
    let (fhr, fdr) = match (p.sutun, m) {
        (Some(_), _) => (1, 2),
        (None, 1) => (1, 1),
        _ => (0, 1),
    };
    let mut o = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<pivotTableDefinition xmlns=\"{}\" name=\"{}\" cacheId=\"{onbellek_no}\" applyNumberFormats=\"0\" applyBorderFormats=\"0\" applyFontFormats=\"0\" applyPatternFormats=\"0\" applyAlignmentFormats=\"0\" applyWidthHeightFormats=\"1\" dataCaption=\"Değerler\" grandTotalCaption=\"Genel Toplam\" updatedVersion=\"6\" minRefreshableVersion=\"3\" useAutoFormatting=\"1\" itemPrintTitles=\"1\" createdVersion=\"6\" indent=\"0\" compact=\"0\" compactData=\"0\" outline=\"0\" outlineData=\"0\" multipleFieldFilters=\"0\"><location ref=\"{}\" firstHeaderRow=\"{fhr}\" firstDataRow=\"{fdr}\" firstDataCol=\"{nr}\"/><pivotFields count=\"{}\">",
        super::xlsx::ANA,
        xml_kac(&p.ad),
        alan.a1(),
        adlar.len()
    );
    for f in 0..adlar.len() as u32 {
        let eksen = if p.satirlar.contains(&f) {
            Some("axisRow")
        } else if p.sutun == Some(f) {
            Some("axisCol")
        } else {
            None
        };
        let veri = if p.degerler.iter().any(|&(d, _)| d == f) { " dataField=\"1\"" } else { "" };
        match eksen {
            Some(e) => {
                let n = kay.ogeler.get(&f).map_or(0, Vec::len);
                o.push_str(&format!("<pivotField axis=\"{e}\"{veri} compact=\"0\" outline=\"0\" showAll=\"0\"><items count=\"{}\">", n + 1));
                for i in 0..n {
                    o.push_str(&format!("<item x=\"{i}\"/>"));
                }
                o.push_str("<item t=\"default\"/></items></pivotField>");
            }
            None => o.push_str(&format!("<pivotField{veri} compact=\"0\" outline=\"0\" showAll=\"0\"/>")),
        }
    }
    o.push_str("</pivotFields>");
    let x = |v: usize| if v == 0 { "<x/>".to_string() } else { format!("<x v=\"{v}\"/>") };
    // Satırlar
    if nr > 0 {
        o.push_str(&format!("<rowFields count=\"{nr}\">"));
        for f in &p.satirlar {
            o.push_str(&format!("<field x=\"{f}\"/>"));
        }
        o.push_str("</rowFields>");
    }
    let mut ogeler = Vec::new();
    let mut yollar: Vec<Vec<usize>> = kay.sira.iter().map(|s| p.satirlar.iter().map(|f| s[f]).collect()).collect();
    yollar.sort();
    yollar.dedup();
    match nr {
        0 => ogeler.push("<i/>".to_string()),
        1 => ogeler.extend(yollar.iter().map(|y| format!("<i>{}</i>", x(y[0])))),
        _ => {
            let mut onceki: Option<usize> = None;
            for y in &yollar {
                if onceki.is_some_and(|a| a != y[0]) {
                    ogeler.push(format!("<i t=\"default\">{}</i>", x(onceki.unwrap())));
                }
                if onceki == Some(y[0]) {
                    ogeler.push(format!("<i r=\"1\">{}</i>", x(y[1])));
                } else {
                    ogeler.push(format!("<i>{}{}</i>", x(y[0]), x(y[1])));
                }
                onceki = Some(y[0]);
            }
            if let Some(a) = onceki {
                ogeler.push(format!("<i t=\"default\">{}</i>", x(a)));
            }
        }
    }
    if nr > 0 {
        ogeler.push("<i t=\"grand\"><x/></i>".into());
    }
    o.push_str(&format!("<rowItems count=\"{}\">{}</rowItems>", ogeler.len(), ogeler.concat()));
    // Sütunlar
    let mut sutunlar = Vec::new();
    if let Some(c) = p.sutun {
        o.push_str(&format!("<colFields count=\"1\"><field x=\"{c}\"/></colFields>"));
        let n = kay.ogeler.get(&c).map_or(0, Vec::len);
        sutunlar.extend((0..n).map(|i| format!("<i>{}</i>", x(i))));
        sutunlar.push("<i t=\"grand\"><x/></i>".into());
    } else if m > 1 {
        o.push_str("<colFields count=\"1\"><field x=\"-2\"/></colFields>");
        sutunlar.extend((0..m).map(|i| if i == 0 { "<i><x/></i>".to_string() } else { format!("<i i=\"{i}\"><x v=\"{i}\"/></i>") }));
    } else {
        sutunlar.push("<i/>".into());
    }
    o.push_str(&format!("<colItems count=\"{}\">{}</colItems>", sutunlar.len(), sutunlar.concat()));
    o.push_str(&format!("<dataFields count=\"{m}\">"));
    for &(f, t) in &p.degerler {
        let bicim = if t == Toplama::Ortalama { " numFmtId=\"4\"" } else { "" };
        o.push_str(&format!("<dataField name=\"{}\" fld=\"{f}\" subtotal=\"{}\" baseField=\"0\" baseItem=\"0\"{bicim}/>", xml_kac(&deger_basligi(&adlar, (f, t))), t.xlsx()));
    }
    o.push_str("</dataFields><pivotTableStyleInfo name=\"PivotStyleLight16\" showRowHeaders=\"1\" showColHeaders=\"1\" showRowStripes=\"0\" showColStripes=\"0\" showLastColumn=\"1\"/></pivotTableDefinition>");
    Some(o)
}

/// Dosyadaki pivot tanımını okur (`varsayilan_sayfa` kaynak sayfa adı yoksa).
pub fn xlsx_oku(tablo: &str, onbellek: &str, varsayilan_sayfa: &str, yol: &str) -> Option<Pivot> {
    use roxmltree::Document;
    let t = Document::parse(tablo).ok()?;
    let c = Document::parse(onbellek).ok()?;
    let bul = |d: &'_ Document<'_>, ad: &str| d.descendants().find(|n| n.tag_name().name() == ad).map(|n| n.id());
    let tk = t.root_element();
    let kaynak_n = c.get_node(bul(&c, "worksheetSource")?)?;
    let kaynak = Aralik::coz(&kaynak_n.attribute("ref")?.replace('$', ""))?;
    let kaynak_sayfa = kaynak_n.attribute("sheet").unwrap_or(varsayilan_sayfa).to_string();
    let alanlar = |ad: &str| -> Vec<u32> {
        tk.children()
            .find(|n| n.tag_name().name() == ad)
            .map(|n| n.children().filter(|f| f.tag_name().name() == "field").filter_map(|f| f.attribute("x")?.parse::<i64>().ok()).filter(|&x| x >= 0).map(|x| x as u32).collect())
            .unwrap_or_default()
    };
    let mut satirlar = alanlar("rowFields");
    satirlar.truncate(2);
    let sutun = alanlar("colFields").first().copied();
    let degerler: Vec<(u32, Toplama)> = tk
        .children()
        .find(|n| n.tag_name().name() == "dataFields")
        .map(|n| n.children().filter(|f| f.tag_name().name() == "dataField").filter_map(|f| Some((f.attribute("fld")?.parse().ok()?, Toplama::xlsx_oku(f.attribute("subtotal").unwrap_or("sum"))))).collect())
        .unwrap_or_default();
    let alan = tk.children().find(|n| n.tag_name().name() == "location").and_then(|n| Aralik::coz(n.attribute("ref")?));
    Some(Pivot {
        ad: tk.attribute("name").unwrap_or("PivotTablo").to_string(),
        kaynak_sayfa,
        kaynak,
        hedef: alan.map_or(Adres::default(), |a| a.bas),
        satirlar,
        sutun,
        degerler,
        alan,
        yeni: false,
        ozgun_yol: Some(yol.to_string()),
    })
}

#[cfg(test)]
mod xlsx_testleri {
    use super::*;
    use std::io::{Cursor, Read};

    fn parcalar(b: &[u8]) -> Vec<(String, String)> {
        let mut z = zip::ZipArchive::new(Cursor::new(b)).unwrap();
        (0..z.len())
            .map(|i| {
                let mut f = z.by_index(i).unwrap();
                let mut s = String::new();
                let _ = f.read_to_string(&mut s);
                (f.name().to_string(), s)
            })
            .collect()
    }

    fn yaz(k: &Kitap) -> Vec<u8> {
        let mut c = Cursor::new(Vec::new());
        super::super::xlsx::yaz(k, &mut c).unwrap();
        c.into_inner()
    }

    #[test]
    fn gidis_donus_onbellek_birikmez() {
        let mut k = testler_kitap();
        k.sayfalar[1].pivotlar.push(Pivot { ad: "PivotTablo1".into(), kaynak_sayfa: "Veri".into(), kaynak: Aralik::iki(Adres::default(), Adres::yeni(6, 2)), hedef: Adres::yeni(2, 0), satirlar: vec![1, 0], sutun: None, degerler: vec![(2, Toplama::Ortalama)], alan: None, yeni: true, ozgun_yol: None });
        yaz_(&mut k);
        let mut b = yaz(&k);
        for _ in 0..2 {
            let mut k2 = super::super::xlsx::oku(&b).unwrap().kitap;
            let p = &k2.sayfalar[1].pivotlar[0];
            assert!(!p.yeni);
            assert_eq!((p.satirlar.clone(), p.sutun, p.degerler.clone()), (vec![1, 0], None, vec![(2, Toplama::Ortalama)]));
            assert_eq!(p.alan, Some(Aralik::iki(Adres::yeni(2, 0), Adres::yeni(12, 2))));
            assert_eq!(hepsini_yenile(&mut k2), 1);
            b = yaz(&k2);
            let pr = parcalar(&b);
            let say = |on: &str| pr.iter().filter(|(a, _)| a.starts_with(on) && a.ends_with(".xml")).count();
            assert_eq!(say("xl/pivotCache/"), 1);
            assert_eq!(say("xl/pivotTables/pivotTable"), 1);
            let tur = &pr.iter().find(|(a, _)| a == "[Content_Types].xml").unwrap().1;
            assert_eq!(tur.matches("pivotTable1.xml").count(), 1, "{tur}");
            let wb = &pr.iter().find(|(a, _)| a == "xl/workbook.xml").unwrap().1;
            assert_eq!(wb.matches("<pivotCache ").count(), 1, "{wb}");
            for (a, x) in &pr {
                if a.ends_with(".xml") || a.ends_with(".rels") {
                    roxmltree::Document::parse(x).unwrap_or_else(|e| panic!("{a}: {e}"));
                }
            }
        }
    }

    fn yaz_(k: &mut Kitap) {
        super::yaz(k, 1, 0).unwrap();
    }

    fn testler_kitap() -> Kitap {
        let mut k = Kitap::yeni();
        let s = &mut k.sayfalar[0];
        s.ad = "Veri".into();
        for (c, b) in ["Ad", "Sınıf", "Not"].iter().enumerate() {
            s.icerik_koy(Adres::yeni(0, c as u32), Icerik::Metin((*b).into()));
        }
        for (r, (a, sn, n)) in [("Fatma", "9-A", 95.0), ("Ayşe", "9-B", 92.0), ("Ali", "9-A", 85.0), ("Ece", "9-B", 77.0), ("Can", "9-A", 70.0), ("Deniz", "9-C", 60.0)].iter().enumerate() {
            let r = r as u32 + 1;
            s.icerik_koy(Adres::yeni(r, 0), Icerik::Metin((*a).into()));
            s.icerik_koy(Adres::yeni(r, 1), Icerik::Metin((*sn).into()));
            s.icerik_koy(Adres::yeni(r, 2), Icerik::Sayi(*n));
        }
        k.sayfalar.push(Sayfa::yeni("Pivot"));
        k
    }
}
