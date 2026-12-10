//! Formül hesaplama: değerler, diziler, aralıklar ve işlevler.

use std::cell::Cell;
use std::rc::Rc;

use chrono::{Datelike, Duration, NaiveDate};

use super::formul::{AralikTuru, Basv, Ifade, Islec, ISLEVLER};
use super::gorunus::{self, genel, sira_tarih, tarih_sira};
use super::model::{buyuk, Adres, Aralik, Deger, Hata, Icerik, Kitap};

thread_local! {
    static DERINLIK: Cell<u32> = const { Cell::new(0) };
}

/// İç içe hesap sınırı (çok uzun başvuru zinciri yığını taşırmasın).
const AZAMI_DERINLIK: u32 = 1500;

impl Kitap {
    /// Hücrenin değeri (formülse hesaplanmış).
    pub fn deger(&self, sayfa: usize, a: Adres) -> Deger {
        let Some(h) = self.sayfalar.get(sayfa).and_then(|s| s.hucre(a)) else { return Deger::Bos };
        match &h.icerik {
            Icerik::Bos => Deger::Bos,
            Icerik::Sayi(n) => Deger::Sayi(*n),
            Icerik::Metin(m) => Deger::Metin(m.clone()),
            Icerik::Mantik(b) => Deger::Mantik(*b),
            Icerik::Hata(e) => Deger::Hata(*e),
            Icerik::Formul(e) => {
                if let Some(d) = self.onbellek.borrow().get(&(sayfa, a)) {
                    return d.clone();
                }
                let derinlik = DERINLIK.with(|d| d.get());
                if derinlik > AZAMI_DERINLIK {
                    return Deger::Hata(Hata::Dongu);
                }
                // Hesaplanırken kendine dönen başvuru #DÖNGÜ! görür.
                self.onbellek.borrow_mut().insert((sayfa, a), Deger::Hata(Hata::Dongu));
                DERINLIK.with(|d| d.set(derinlik + 1));
                let e = e.clone();
                let mut d = Hesap { kitap: self, sayfa, hucre: a }.skaler(&e);
                DERINLIK.with(|d| d.set(derinlik));
                if let Deger::Sayi(n) = d {
                    if !n.is_finite() {
                        d = Deger::Hata(Hata::Sayi);
                    }
                }
                self.onbellek.borrow_mut().insert((sayfa, a), d.clone());
                d
            }
        }
    }

    /// `hucre`deymiş gibi bir ifadeyi hesaplar (koşullu biçim, doğrulama).
    pub fn ifade_degeri(&self, sayfa: usize, hucre: Adres, e: &Ifade) -> Deger {
        Hesap { kitap: self, sayfa, hucre }.skaler(e)
    }

    /// İfade bir aralık başvurusuysa (sayfa, aralık).
    pub fn ifade_araligi(&self, sayfa: usize, e: &Ifade) -> Option<(usize, Aralik)> {
        match (Hesap { kitap: self, sayfa, hucre: Adres::default() }).arg(e) {
            Arg::A(s, a) => Some((s, a)),
            _ => None,
        }
    }

    /// İfadenin değerleri düz liste olarak (aralık ya da dizi; doğrulama listesi).
    pub fn ifade_listesi(&self, sayfa: usize, hucre: Adres, e: &Ifade) -> Vec<Deger> {
        let h = Hesap { kitap: self, sayfa, hucre };
        match h.arg(e) {
            Arg::A(s, ar) => ar.hucreler().take(5000).map(|a| self.deger(s, a)).collect(),
            Arg::Dizi(d) => d.iter().flatten().cloned().collect(),
            Arg::D(d) => vec![d],
        }
    }

    /// Bütün formülleri baştan hesaplar (satır sırasıyla; zincirler derinleşmesin).
    pub fn yeniden_hesapla(&self) {
        self.onbellek.borrow_mut().clear();
        for (i, s) in self.sayfalar.iter().enumerate() {
            let mut formuller: Vec<Adres> = s.hucreler.iter().filter(|(_, h)| matches!(h.icerik, Icerik::Formul(_))).map(|(a, _)| *a).collect();
            formuller.sort();
            for a in formuller {
                self.deger(i, a);
            }
        }
    }
}

/// İşlevlere giden bağımsız değişken.
#[derive(Clone, Debug)]
enum Arg {
    D(Deger),
    A(usize, Aralik),
    Dizi(Rc<Vec<Vec<Deger>>>),
}

/// Konumla erişilen iki boyutlu değerler (aralık ya da dizi).
enum Matris<'a> {
    A(&'a Kitap, usize, Aralik),
    D(Rc<Vec<Vec<Deger>>>),
}

impl Matris<'_> {
    fn satir_say(&self) -> usize {
        match self {
            Matris::A(_, _, a) => a.satir_sayisi() as usize,
            Matris::D(d) => d.len(),
        }
    }

    fn sutun_say(&self) -> usize {
        match self {
            Matris::A(_, _, a) => a.sutun_sayisi() as usize,
            Matris::D(d) => d.first().map_or(0, Vec::len),
        }
    }

    fn al(&self, r: usize, c: usize) -> Deger {
        match self {
            Matris::A(k, s, a) => k.deger(*s, Adres::yeni(a.bas.satir + r as u32, a.bas.sutun + c as u32)),
            Matris::D(d) => d.get(r).and_then(|x| x.get(c)).cloned().unwrap_or(Deger::Hata(Hata::Yok)),
        }
    }

    /// Tek satır ya da tek sütunsa düz liste.
    fn vektor(&self) -> Option<Vec<Deger>> {
        let (r, c) = (self.satir_say(), self.sutun_say());
        if r == 1 {
            Some((0..c).map(|j| self.al(0, j)).collect())
        } else if c == 1 {
            Some((0..r).map(|i| self.al(i, 0)).collect())
        } else {
            None
        }
    }
}

struct Hesap<'a> {
    kitap: &'a Kitap,
    sayfa: usize,
    hucre: Adres,
}

fn hata<T>(h: Hata) -> Result<T, Hata> {
    Err(h)
}

/// Değeri sayıya çevirir (işleçler ve işlevlerin doğrudan değişkenleri).
pub fn sayiya(d: &Deger) -> Result<f64, Hata> {
    match d {
        Deger::Bos => Ok(0.0),
        Deger::Sayi(n) => Ok(*n),
        Deger::Mantik(b) => Ok(if *b { 1.0 } else { 0.0 }),
        Deger::Metin(m) => {
            if m.trim().is_empty() {
                return hata(Hata::Deger);
            }
            gorunus::sayi_tani(m).map(|x| x.0).or_else(|| gorunus::tarih_tani(m).map(|x| x.0)).ok_or(Hata::Deger)
        }
        Deger::Hata(h) => Err(*h),
    }
}

pub fn metne(d: &Deger) -> Result<String, Hata> {
    match d {
        Deger::Bos => Ok(String::new()),
        Deger::Sayi(n) => Ok(genel(*n)),
        Deger::Mantik(b) => Ok(gorunus::mantik_metni(*b).into()),
        Deger::Metin(m) => Ok(m.to_string()),
        Deger::Hata(h) => Err(*h),
    }
}

fn mantiga(d: &Deger) -> Result<bool, Hata> {
    match d {
        Deger::Bos => Ok(false),
        Deger::Sayi(n) => Ok(*n != 0.0),
        Deger::Mantik(b) => Ok(*b),
        Deger::Metin(m) => match buyuk(m).as_str() {
            "DOĞRU" | "TRUE" => Ok(true),
            "YANLIŞ" | "FALSE" => Ok(false),
            _ => hata(Hata::Deger),
        },
        Deger::Hata(h) => Err(*h),
    }
}

pub fn kucuk(s: &str) -> String {
    s.chars()
        .flat_map(|c| match c {
            'I' => vec!['ı'],
            'İ' => vec!['i'],
            c => c.to_lowercase().collect(),
        })
        .collect()
}

/// Excel karşılaştırması: sayı < metin < mantık; metin büyük/küçük harf duyarsız.
pub fn karsilastir(a: &Deger, b: &Deger) -> std::cmp::Ordering {
    use std::cmp::Ordering;
    fn sira(d: &Deger) -> u8 {
        match d {
            Deger::Sayi(_) | Deger::Bos => 0,
            Deger::Metin(_) => 1,
            Deger::Mantik(_) => 2,
            Deger::Hata(_) => 3,
        }
    }
    let (a, b) = match (a, b) {
        (Deger::Bos, Deger::Metin(_)) => (Deger::metin(""), b.clone()),
        (Deger::Metin(_), Deger::Bos) => (a.clone(), Deger::metin("")),
        (Deger::Bos, Deger::Mantik(_)) => (Deger::Mantik(false), b.clone()),
        (Deger::Mantik(_), Deger::Bos) => (a.clone(), Deger::Mantik(false)),
        _ => (a.clone(), b.clone()),
    };
    match (&a, &b) {
        (Deger::Sayi(_) | Deger::Bos, Deger::Sayi(_) | Deger::Bos) => {
            let x = if let Deger::Sayi(n) = a { n } else { 0.0 };
            let y = if let Deger::Sayi(n) = b { n } else { 0.0 };
            x.partial_cmp(&y).unwrap_or(Ordering::Equal)
        }
        (Deger::Metin(x), Deger::Metin(y)) => turkce_sira(x, y),
        (Deger::Mantik(x), Deger::Mantik(y)) => x.cmp(y),
        _ => sira(&a).cmp(&sira(&b)),
    }
}

/// Türk alfabesi sırası (büyük/küçük harf duyarsız).
pub fn turkce_sira(a: &str, b: &str) -> std::cmp::Ordering {
    fn anahtar(c: char) -> (u32, u32) {
        const ALFABE: &str = "abcçdefgğhıijklmnoöprsştuüvyz";
        let k = kucuk(&c.to_string()).chars().next().unwrap_or(c);
        match ALFABE.chars().position(|x| x == k) {
            Some(i) => (1000 + i as u32 * 2, 0),
            None if k == 'q' => (1000 + 21 * 2 + 1, 0), // p ile r arası
            None if k == 'w' => (1000 + 25 * 2 + 1, 0),
            None if k == 'x' => (1000 + 26 * 2 + 1, 0),
            None => (k as u32, 0),
        }
    }
    let x: Vec<(u32, u32)> = a.chars().map(anahtar).collect();
    let y: Vec<(u32, u32)> = b.chars().map(anahtar).collect();
    x.cmp(&y)
}

/// Joker karakterli eşleşme (* ? ~), harf duyarsız.
fn joker(desen: &str, metin: &str) -> bool {
    let d: Vec<char> = kucuk(desen).chars().collect();
    let m: Vec<char> = kucuk(metin).chars().collect();
    fn es(d: &[char], m: &[char]) -> bool {
        match d.first() {
            None => m.is_empty(),
            Some('*') => (0..=m.len()).any(|i| es(&d[1..], &m[i..])),
            Some('?') => !m.is_empty() && es(&d[1..], &m[1..]),
            Some('~') if d.len() > 1 => m.first() == Some(&d[1]) && es(&d[2..], &m[1..]),
            Some(c) => m.first() == Some(c) && es(&d[1..], &m[1..]),
        }
    }
    es(&d, &m)
}

/// EĞERSAY ölçütü.
struct Olcut {
    islec: Islec,
    deger: Deger,
    joker: bool,
}

impl Olcut {
    fn yeni(d: &Deger) -> Olcut {
        match d {
            Deger::Metin(m) => {
                let m = m.to_string();
                let (islec, geri) = [(">=", Islec::BuyukEsit), ("<=", Islec::KucukEsit), ("<>", Islec::Farkli), (">", Islec::Buyuk), ("<", Islec::Kucuk), ("=", Islec::Esit)]
                    .iter()
                    .find_map(|(o, i)| m.strip_prefix(o).map(|g| (*i, g.to_string())))
                    .unwrap_or((Islec::Esit, m.clone()));
                let deger = if geri.is_empty() {
                    Deger::Bos
                } else if let Some((n, _)) = gorunus::sayi_tani(&geri).or_else(|| gorunus::tarih_tani(&geri).map(|(n, b)| (n, Some(b)))) {
                    Deger::Sayi(n)
                } else {
                    match buyuk(&geri).as_str() {
                        "DOĞRU" | "TRUE" => Deger::Mantik(true),
                        "YANLIŞ" | "FALSE" => Deger::Mantik(false),
                        _ => Deger::metin(geri.as_str()),
                    }
                };
                let joker = matches!(&deger, Deger::Metin(t) if t.contains(['*', '?']));
                Olcut { islec, deger, joker }
            }
            Deger::Bos => Olcut { islec: Islec::Esit, deger: Deger::Sayi(0.0), joker: false },
            d => Olcut { islec: Islec::Esit, deger: d.clone(), joker: false },
        }
    }

    fn uyar(&self, d: &Deger) -> bool {
        use std::cmp::Ordering::*;
        // Boş ölçüt: "=" boşları, "<>" doluları seçer.
        if matches!(self.deger, Deger::Bos) {
            let bos = matches!(d, Deger::Bos) || matches!(d, Deger::Metin(m) if m.is_empty());
            return match self.islec {
                Islec::Esit => bos,
                Islec::Farkli => !bos,
                _ => false,
            };
        }
        match (&self.deger, d) {
            (Deger::Metin(desen), _) if self.joker && matches!(self.islec, Islec::Esit | Islec::Farkli) => {
                let e = matches!(d, Deger::Metin(m) if joker(desen, m));
                if self.islec == Islec::Esit {
                    e
                } else {
                    !e
                }
            }
            (Deger::Sayi(_), Deger::Metin(m)) => {
                // Sayı ölçütü sayıya benzeyen metinle eşleşmez (Excel gibi); yalnız <> doğru.
                let _ = m;
                self.islec == Islec::Farkli
            }
            (Deger::Metin(_), Deger::Sayi(_)) | (Deger::Metin(_), Deger::Bos) => self.islec == Islec::Farkli,
            (_, Deger::Hata(_)) => false,
            (o, d) => {
                if matches!(o, Deger::Sayi(_)) && matches!(d, Deger::Bos) {
                    return self.islec == Islec::Farkli;
                }
                let k = karsilastir(d, o);
                match self.islec {
                    Islec::Esit => k == Equal,
                    Islec::Farkli => k != Equal,
                    Islec::Kucuk => k == Less,
                    Islec::Buyuk => k == Greater,
                    Islec::KucukEsit => k != Greater,
                    Islec::BuyukEsit => k != Less,
                    _ => false,
                }
            }
        }
    }
}

fn ikili_islem(op: Islec, a: &Deger, b: &Deger) -> Deger {
    use std::cmp::Ordering::*;
    match op {
        Islec::Topla | Islec::Cikar | Islec::Carp | Islec::Bol | Islec::Us => {
            let x = match sayiya(a) {
                Ok(x) => x,
                Err(h) => return Deger::Hata(h),
            };
            let y = match sayiya(b) {
                Ok(y) => y,
                Err(h) => return Deger::Hata(h),
            };
            match op {
                Islec::Topla => Deger::Sayi(x + y),
                Islec::Cikar => Deger::Sayi(x - y),
                Islec::Carp => Deger::Sayi(x * y),
                Islec::Bol if y == 0.0 => Deger::Hata(Hata::Bolme),
                Islec::Bol => Deger::Sayi(x / y),
                _ => {
                    if x == 0.0 && y == 0.0 {
                        return Deger::Hata(Hata::Sayi);
                    }
                    let s = x.powf(y);
                    if s.is_finite() {
                        Deger::Sayi(s)
                    } else if x == 0.0 && y < 0.0 {
                        Deger::Hata(Hata::Bolme)
                    } else {
                        Deger::Hata(Hata::Sayi)
                    }
                }
            }
        }
        Islec::Birlestir => match (metne(a), metne(b)) {
            (Ok(x), Ok(y)) => Deger::metin(x + &y),
            (Err(h), _) | (_, Err(h)) => Deger::Hata(h),
        },
        _ => {
            if let Deger::Hata(h) = a {
                return Deger::Hata(*h);
            }
            if let Deger::Hata(h) = b {
                return Deger::Hata(*h);
            }
            let k = karsilastir(a, b);
            Deger::Mantik(match op {
                Islec::Esit => k == Equal,
                Islec::Farkli => k != Equal,
                Islec::Kucuk => k == Less,
                Islec::Buyuk => k == Greater,
                Islec::KucukEsit => k != Greater,
                _ => k != Less,
            })
        }
    }
}

impl<'a> Hesap<'a> {
    fn sayfa_sira(&self, b: &Basv) -> Option<usize> {
        match &b.sayfa {
            None => Some(self.sayfa),
            Some(ad) => self.kitap.sayfa_bul(ad),
        }
    }

    /// Aralığı sayfanın kullanılan alanına kırpar (A:A gibi bütün sütunlar için).
    fn kirp(&self, sayfa: usize, ar: Aralik) -> Aralik {
        let k = self.kitap.sayfalar[sayfa].kullanilan().unwrap_or_default();
        let mut son = ar.son;
        son.satir = son.satir.min(k.satir.max(ar.bas.satir));
        son.sutun = son.sutun.min(k.sutun.max(ar.bas.sutun));
        Aralik { bas: ar.bas, son }
    }

    fn arg(&self, e: &Ifade) -> Arg {
        match e {
            Ifade::Basv(b) => match self.sayfa_sira(b) {
                Some(s) => Arg::A(s, Aralik::tek(b.adres())),
                None => Arg::D(Deger::Hata(Hata::Basv)),
            },
            Ifade::Aralik(a, b, tur) => match self.sayfa_sira(a) {
                Some(s) => {
                    let ar = Aralik::iki(a.adres(), b.adres());
                    Arg::A(s, if *tur == AralikTuru::Hucre { ar } else { self.kirp(s, ar) })
                }
                None => Arg::D(Deger::Hata(Hata::Basv)),
            },
            Ifade::Parantez(x) => self.arg(x),
            Ifade::Islev(sira, ad, arglar) => match sira {
                Some(i) => self.islev(ISLEVLER[*i].en, arglar),
                None => {
                    let _ = ad;
                    Arg::D(Deger::Hata(Hata::Ad))
                }
            },
            Ifade::Ikili(op, a, b) => {
                let (x, y) = (self.arg(a), self.arg(b));
                if self.dizi_mi(&x) || self.dizi_mi(&y) {
                    self.dizi_islem(&x, &y, |p, q| ikili_islem(*op, p, q))
                } else {
                    Arg::D(ikili_islem(*op, &self.arg_skaler(x), &self.arg_skaler(y)))
                }
            }
            Ifade::Eksi(x) => self.tekli(self.arg(x), |d| match sayiya(d) {
                Ok(n) => Deger::Sayi(-n),
                Err(h) => Deger::Hata(h),
            }),
            Ifade::Arti(x) => self.arg(x),
            Ifade::Yuzde(x) => self.tekli(self.arg(x), |d| match sayiya(d) {
                Ok(n) => Deger::Sayi(n / 100.0),
                Err(h) => Deger::Hata(h),
            }),
            Ifade::Sayi(n) => Arg::D(Deger::Sayi(*n)),
            Ifade::Metin(_) if e.bos_mu() => Arg::D(Deger::Bos),
            Ifade::Metin(m) => Arg::D(Deger::Metin(m.clone())),
            Ifade::Mantik(b) => Arg::D(Deger::Mantik(*b)),
            Ifade::Hata(h) => Arg::D(Deger::Hata(*h)),
            Ifade::Ad(ad) => {
                let Some(e) = self.kitap.ad_bul(ad, self.sayfa).and_then(|t| t.ifade.clone()) else { return Arg::D(Deger::Hata(Hata::Ad)) };
                let derinlik = DERINLIK.with(|d| d.get());
                if derinlik > 64 + AZAMI_DERINLIK {
                    return Arg::D(Deger::Hata(Hata::Dongu));
                }
                DERINLIK.with(|d| d.set(derinlik + 20));
                let a = self.arg(&e);
                DERINLIK.with(|d| d.set(derinlik));
                a
            }
        }
    }

    fn dizi_mi(&self, a: &Arg) -> bool {
        match a {
            Arg::A(_, ar) => !ar.tek_mi(),
            Arg::Dizi(_) => true,
            Arg::D(_) => false,
        }
    }

    fn matris(&self, a: &Arg) -> Matris<'a> {
        match a {
            Arg::A(s, ar) => Matris::A(self.kitap, *s, *ar),
            Arg::Dizi(d) => Matris::D(d.clone()),
            Arg::D(d) => Matris::D(Rc::new(vec![vec![d.clone()]])),
        }
    }

    fn tekli(&self, a: Arg, f: impl Fn(&Deger) -> Deger) -> Arg {
        if self.dizi_mi(&a) {
            let m = self.matris(&a);
            Arg::Dizi(Rc::new((0..m.satir_say()).map(|r| (0..m.sutun_say()).map(|c| f(&m.al(r, c))).collect()).collect()))
        } else {
            Arg::D(f(&self.arg_skaler(a)))
        }
    }

    fn dizi_islem(&self, x: &Arg, y: &Arg, f: impl Fn(&Deger, &Deger) -> Deger) -> Arg {
        let (a, b) = (self.matris(x), self.matris(y));
        let r = a.satir_say().max(b.satir_say());
        let c = a.sutun_say().max(b.sutun_say());
        let al = |m: &Matris, i: usize, j: usize| {
            let i = if m.satir_say() == 1 { 0 } else { i };
            let j = if m.sutun_say() == 1 { 0 } else { j };
            if i < m.satir_say() && j < m.sutun_say() {
                m.al(i, j)
            } else {
                Deger::Hata(Hata::Yok)
            }
        };
        Arg::Dizi(Rc::new((0..r).map(|i| (0..c).map(|j| f(&al(&a, i, j), &al(&b, i, j))).collect()).collect()))
    }

    /// Tek değere indirir: aralıkta örtük kesişim (aynı satır/sütun).
    fn arg_skaler(&self, a: Arg) -> Deger {
        match a {
            Arg::D(d) => d,
            Arg::A(s, ar) if ar.tek_mi() => self.kitap.deger(s, ar.bas),
            Arg::A(s, ar) => {
                if ar.bas.sutun == ar.son.sutun && (ar.bas.satir..=ar.son.satir).contains(&self.hucre.satir) {
                    self.kitap.deger(s, Adres::yeni(self.hucre.satir, ar.bas.sutun))
                } else if ar.bas.satir == ar.son.satir && (ar.bas.sutun..=ar.son.sutun).contains(&self.hucre.sutun) {
                    self.kitap.deger(s, Adres::yeni(ar.bas.satir, self.hucre.sutun))
                } else {
                    Deger::Hata(Hata::Deger)
                }
            }
            Arg::Dizi(d) => d.first().and_then(|r| r.first()).cloned().unwrap_or(Deger::Hata(Hata::Deger)),
        }
    }

    pub fn skaler(&self, e: &Ifade) -> Deger {
        let a = self.arg(e);
        self.arg_skaler(a)
    }

    fn deger(&self, e: &Ifade) -> Deger {
        self.skaler(e)
    }

    fn sayi(&self, e: &Ifade) -> Result<f64, Hata> {
        sayiya(&self.deger(e))
    }

    fn sayi_ya(&self, arglar: &[Ifade], i: usize, varsayilan: f64) -> Result<f64, Hata> {
        match arglar.get(i) {
            Some(e) if !e.bos_mu() => self.sayi(e),
            _ => Ok(varsayilan),
        }
    }

    fn metin(&self, e: &Ifade) -> Result<String, Hata> {
        metne(&self.deger(e))
    }

    /// Aralıktaki (boş olmayan) hücrelerin değerleri.
    fn aralik_degerleri(&self, s: usize, ar: Aralik, f: &mut dyn FnMut(Deger) -> Result<(), Hata>) -> Result<(), Hata> {
        let sayfa = &self.kitap.sayfalar[s];
        let alan = ar.satir_sayisi() as u64 * ar.sutun_sayisi() as u64;
        if alan <= sayfa.hucreler.len() as u64 * 2 + 64 {
            for a in ar.hucreler() {
                if sayfa.hucreler.contains_key(&a) {
                    f(self.kitap.deger(s, a))?;
                }
            }
        } else {
            let mut adresler: Vec<Adres> = sayfa.hucreler.keys().copied().filter(|a| ar.icinde(*a)).collect();
            adresler.sort();
            for a in adresler {
                f(self.kitap.deger(s, a))?;
            }
        }
        Ok(())
    }

    /// TOPLA gibi işlevler için sayılar: aralıkta yalnız sayılar, doğrudan
    /// değişkende sayıya çevrilebilenler; hata yayılır.
    fn sayilar(&self, arglar: &[Ifade]) -> Result<Vec<f64>, Hata> {
        let mut v = Vec::new();
        for e in arglar {
            if e.bos_mu() {
                continue;
            }
            match self.arg(e) {
                Arg::A(s, ar) => self.aralik_degerleri(s, ar, &mut |d| {
                    match d {
                        Deger::Sayi(n) => v.push(n),
                        Deger::Hata(h) => return Err(h),
                        _ => {}
                    }
                    Ok(())
                })?,
                Arg::Dizi(d) => {
                    for x in d.iter().flatten() {
                        match x {
                            Deger::Sayi(n) => v.push(*n),
                            Deger::Hata(h) => return Err(*h),
                            _ => {}
                        }
                    }
                }
                Arg::D(Deger::Bos) => {}
                Arg::D(d) => v.push(sayiya(&d)?),
            }
        }
        Ok(v)
    }

    /// Bütün değerler (BAĞ_DEĞ_DOLU_SAY, BİRLEŞTİR…).
    fn hepsi(&self, arglar: &[Ifade]) -> Vec<Deger> {
        let mut v = Vec::new();
        for e in arglar {
            match self.arg(e) {
                Arg::A(s, ar) => {
                    let _ = self.aralik_degerleri(s, ar, &mut |d| {
                        v.push(d);
                        Ok(())
                    });
                }
                Arg::Dizi(d) => v.extend(d.iter().flatten().cloned()),
                Arg::D(d) => v.push(d),
            }
        }
        v
    }

    fn mantiklar(&self, arglar: &[Ifade]) -> Result<Vec<bool>, Hata> {
        let mut v = Vec::new();
        for e in arglar {
            match self.arg(e) {
                a @ (Arg::A(..) | Arg::Dizi(_)) => {
                    let m = self.matris(&a);
                    for r in 0..m.satir_say() {
                        for c in 0..m.sutun_say() {
                            match m.al(r, c) {
                                Deger::Mantik(b) => v.push(b),
                                Deger::Sayi(n) => v.push(n != 0.0),
                                Deger::Hata(h) => return Err(h),
                                _ => {}
                            }
                        }
                    }
                }
                Arg::D(d) => v.push(mantiga(&d)?),
            }
        }
        if v.is_empty() {
            return hata(Hata::Deger);
        }
        Ok(v)
    }

    /// ETOPLA / ÇOKETOPLA: ölçütlere uyan konumlar.
    fn uyan_konumlar(&self, ciftler: &[(Arg, Olcut)]) -> Result<(usize, usize, Vec<(usize, usize)>), Hata> {
        let Some((ilk, _)) = ciftler.first() else { return hata(Hata::Deger) };
        let m0 = self.matris(ilk);
        let (r, c) = (m0.satir_say(), m0.sutun_say());
        let mats: Vec<(Matris, &Olcut)> = ciftler.iter().map(|(a, o)| (self.matris(a), o)).collect();
        for (m, _) in &mats {
            if m.satir_say() != r || m.sutun_say() != c {
                return hata(Hata::Deger);
            }
        }
        let mut v = Vec::new();
        for i in 0..r {
            for j in 0..c {
                if mats.iter().all(|(m, o)| o.uyar(&m.al(i, j))) {
                    v.push((i, j));
                }
            }
        }
        Ok((r, c, v))
    }

    /// Ölçüt aralığı kırpıldıysa toplanacak aralık da aynı boya getirilir.
    fn esle(&self, a: &Arg, r: usize, c: usize) -> Arg {
        match a {
            Arg::A(s, ar) => Arg::A(*s, Aralik { bas: ar.bas, son: Adres::yeni(ar.bas.satir + r as u32 - 1, ar.bas.sutun + c as u32 - 1) }),
            x => x.clone(),
        }
    }

    fn ara_konum(&self, aranan: &Deger, liste: &[Deger], tur: i32) -> Option<usize> {
        use std::cmp::Ordering::*;
        match tur {
            0 => liste.iter().position(|d| match (aranan, d) {
                (Deger::Metin(a), Deger::Metin(b)) if a.contains(['*', '?']) => joker(a, b),
                _ => karsilastir(aranan, d) == Equal && std::mem::discriminant(aranan) == std::mem::discriminant(d),
            }),
            1 => {
                // Artan sıralı: aranandan küçük ya da eşit son öğe.
                let mut bulunan = None;
                for (i, d) in liste.iter().enumerate() {
                    if matches!(d, Deger::Bos) || std::mem::discriminant(d) != std::mem::discriminant(aranan) && !(matches!(d, Deger::Sayi(_)) && matches!(aranan, Deger::Sayi(_))) {
                        continue;
                    }
                    match karsilastir(d, aranan) {
                        Greater => break,
                        _ => bulunan = Some(i),
                    }
                }
                bulunan
            }
            _ => {
                let mut bulunan = None;
                for (i, d) in liste.iter().enumerate() {
                    match karsilastir(d, aranan) {
                        Less => break,
                        _ => bulunan = Some(i),
                    }
                }
                bulunan
            }
        }
    }

    fn istatistik(&self, arglar: &[Ifade], ornek: bool) -> Result<f64, Hata> {
        let v = self.sayilar(arglar)?;
        let n = v.len() as f64;
        if (ornek && v.len() < 2) || v.is_empty() {
            return hata(Hata::Bolme);
        }
        let ort = v.iter().sum::<f64>() / n;
        Ok(v.iter().map(|x| (x - ort).powi(2)).sum::<f64>() / if ornek { n - 1.0 } else { n })
    }

    fn islev(&self, ad: &str, a: &[Ifade]) -> Arg {
        match self.islev_ic(ad, a) {
            Ok(x) => x,
            Err(h) => Arg::D(Deger::Hata(h)),
        }
    }

    fn islev_ic(&self, ad: &str, a: &[Ifade]) -> Result<Arg, Hata> {
        let s = |d: f64| Ok(Arg::D(Deger::Sayi(d)));
        let m = |t: String| Ok(Arg::D(Deger::metin(t)));
        let b = |x: bool| Ok(Arg::D(Deger::Mantik(x)));
        let gerek = |n: usize| if a.len() < n { hata(Hata::Deger) } else { Ok(()) };
        match ad {
            // ------------------------------------------------ toplama, sayma
            "SUM" => s(self.sayilar(a)?.iter().sum()),
            "AVERAGE" => {
                let v = self.sayilar(a)?;
                if v.is_empty() {
                    return hata(Hata::Bolme);
                }
                s(v.iter().sum::<f64>() / v.len() as f64)
            }
            "MIN" => s(self.sayilar(a)?.into_iter().reduce(f64::min).unwrap_or(0.0)),
            "MAX" => s(self.sayilar(a)?.into_iter().reduce(f64::max).unwrap_or(0.0)),
            "COUNT" => s(self.hepsi(a).iter().filter(|d| matches!(d, Deger::Sayi(_))).count() as f64),
            "COUNTA" => s(self.hepsi(a).iter().filter(|d| !matches!(d, Deger::Bos)).count() as f64),
            "COUNTBLANK" => {
                gerek(1)?;
                match self.arg(&a[0]) {
                    Arg::A(sf, ar) => {
                        let mut dolu = 0u64;
                        self.aralik_degerleri(sf, ar, &mut |d| {
                            if !(matches!(d, Deger::Bos) || matches!(&d, Deger::Metin(t) if t.is_empty())) {
                                dolu += 1;
                            }
                            Ok(())
                        })?;
                        s((ar.satir_sayisi() as u64 * ar.sutun_sayisi() as u64 - dolu) as f64)
                    }
                    _ => hata(Hata::Deger),
                }
            }
            "PRODUCT" => s(self.sayilar(a)?.iter().product()),
            "SUMSQ" => s(self.sayilar(a)?.iter().map(|x| x * x).sum()),
            "MEDIAN" => {
                let mut v = self.sayilar(a)?;
                if v.is_empty() {
                    return hata(Hata::Sayi);
                }
                v.sort_by(|x, y| x.total_cmp(y));
                let n = v.len();
                s(if n % 2 == 1 { v[n / 2] } else { (v[n / 2 - 1] + v[n / 2]) / 2.0 })
            }
            "MODE" => {
                let v = self.sayilar(a)?;
                let mut en: Option<(f64, usize)> = None;
                for x in &v {
                    let k = v.iter().filter(|y| *y == x).count();
                    if k > 1 && en.is_none_or(|(_, e)| k > e) {
                        en = Some((*x, k));
                    }
                }
                en.map_or(hata(Hata::Yok), |(x, _)| s(x))
            }
            "STDEV" | "STDEV.S" => s(self.istatistik(a, true)?.sqrt()),
            "STDEVP" | "STDEV.P" => s(self.istatistik(a, false)?.sqrt()),
            "VAR" | "VAR.S" => s(self.istatistik(a, true)?),
            "VARP" => s(self.istatistik(a, false)?),
            "LARGE" | "SMALL" => {
                gerek(2)?;
                let mut v = self.sayilar(&a[..1])?;
                let k = self.sayi(&a[1])?.ceil() as usize;
                if k == 0 || k > v.len() {
                    return hata(Hata::Sayi);
                }
                v.sort_by(|x, y| x.total_cmp(y));
                s(if ad == "LARGE" { v[v.len() - k] } else { v[k - 1] })
            }
            "RANK" | "RANK.EQ" => {
                gerek(2)?;
                let x = self.sayi(&a[0])?;
                let v = self.sayilar(&a[1..2])?;
                let artan = self.sayi_ya(a, 2, 0.0)? != 0.0;
                if !v.contains(&x) {
                    return hata(Hata::Yok);
                }
                s(1.0 + v.iter().filter(|y| if artan { **y < x } else { **y > x }).count() as f64)
            }
            "SUMPRODUCT" => {
                let mats: Vec<Matris> = a.iter().map(|e| self.matris(&self.arg(e))).collect();
                let Some(ilk) = mats.first() else { return hata(Hata::Deger) };
                let (r, c) = (ilk.satir_say(), ilk.sutun_say());
                if mats.iter().any(|m| m.satir_say() != r || m.sutun_say() != c) {
                    return hata(Hata::Deger);
                }
                let mut t = 0.0;
                for i in 0..r {
                    for j in 0..c {
                        let mut p = 1.0;
                        for mm in &mats {
                            match mm.al(i, j) {
                                Deger::Sayi(n) => p *= n,
                                Deger::Mantik(_) if mats.len() == 1 => p = 0.0,
                                Deger::Hata(h) => return Err(h),
                                _ => p = 0.0,
                            }
                        }
                        t += p;
                    }
                }
                s(t)
            }
            "SUMIF" | "COUNTIF" | "AVERAGEIF" => {
                gerek(2)?;
                let ar = self.arg(&a[0]);
                let olcut = Olcut::yeni(&self.deger(&a[1]));
                let (r, c, uyan) = self.uyan_konumlar(&[(ar.clone(), olcut)])?;
                if ad == "COUNTIF" {
                    return s(uyan.len() as f64);
                }
                let hedef = match a.get(2) {
                    Some(e) => self.esle(&self.arg(e), r, c),
                    None => ar,
                };
                let hm = self.matris(&hedef);
                let v: Vec<f64> = uyan.iter().filter_map(|&(i, j)| if let Deger::Sayi(n) = hm.al(i, j) { Some(n) } else { None }).collect();
                if ad == "SUMIF" {
                    s(v.iter().sum())
                } else if v.is_empty() {
                    hata(Hata::Bolme)
                } else {
                    s(v.iter().sum::<f64>() / v.len() as f64)
                }
            }
            "SUMIFS" | "AVERAGEIFS" | "MAXIFS" | "MINIFS" | "COUNTIFS" => {
                let (hedef, ciftler) = if ad == "COUNTIFS" { (None, a) } else { (a.first(), a.get(1..).unwrap_or(&[])) };
                if ciftler.is_empty() || ciftler.len() % 2 != 0 {
                    return hata(Hata::Deger);
                }
                let c: Vec<(Arg, Olcut)> = ciftler.chunks(2).map(|p| (self.arg(&p[0]), Olcut::yeni(&self.deger(&p[1])))).collect();
                let (r, cc, uyan) = self.uyan_konumlar(&c)?;
                let Some(h) = hedef else { return s(uyan.len() as f64) };
                let hm = self.matris(&self.esle(&self.arg(h), r, cc));
                let v: Vec<f64> = uyan.iter().filter_map(|&(i, j)| if let Deger::Sayi(n) = hm.al(i, j) { Some(n) } else { None }).collect();
                match ad {
                    "SUMIFS" => s(v.iter().sum()),
                    "AVERAGEIFS" if v.is_empty() => hata(Hata::Bolme),
                    "AVERAGEIFS" => s(v.iter().sum::<f64>() / v.len() as f64),
                    "MAXIFS" => s(v.into_iter().reduce(f64::max).unwrap_or(0.0)),
                    _ => s(v.into_iter().reduce(f64::min).unwrap_or(0.0)),
                }
            }
            // ------------------------------------------------ mantık
            "IF" => {
                gerek(1)?;
                let kosul = mantiga(&self.deger(&a[0]))?;
                match (kosul, a.get(1), a.get(2)) {
                    (true, Some(e), _) | (false, _, Some(e)) if !e.bos_mu() => Ok(self.arg(e)),
                    (true, Some(_), _) | (false, _, Some(_)) => s(0.0),
                    (true, None, _) => b(true),
                    (false, _, None) => b(false),
                }
            }
            "IFERROR" | "IFNA" => {
                gerek(2)?;
                let d = self.deger(&a[0]);
                match d {
                    Deger::Hata(h) if ad == "IFERROR" || h == Hata::Yok => Ok(self.arg(&a[1])),
                    d => Ok(Arg::D(d)),
                }
            }
            "IFS" => {
                for p in a.chunks(2) {
                    if p.len() == 2 && mantiga(&self.deger(&p[0]))? {
                        return Ok(self.arg(&p[1]));
                    }
                }
                hata(Hata::Yok)
            }
            "AND" => b(self.mantiklar(a)?.iter().all(|x| *x)),
            "OR" => b(self.mantiklar(a)?.iter().any(|x| *x)),
            "XOR" => b(self.mantiklar(a)?.iter().filter(|x| **x).count() % 2 == 1),
            "NOT" => {
                gerek(1)?;
                b(!mantiga(&self.deger(&a[0]))?)
            }
            "TRUE" => b(true),
            "FALSE" => b(false),
            // ------------------------------------------------ matematik
            "ROUND" | "ROUNDUP" | "ROUNDDOWN" | "TRUNC" => {
                gerek(1)?;
                let x = self.sayi(&a[0])?;
                let n = self.sayi_ya(a, 1, 0.0)?.trunc() as i32;
                let k = 10f64.powi(n);
                let y: f64 = format!("{:.14e}", x * k).parse().unwrap_or(x * k);
                s(match ad {
                    "ROUND" => y.round(),
                    "ROUNDUP" => y.abs().ceil() * y.signum(),
                    _ => y.trunc(),
                } / k)
            }
            "INT" => s(self.sayi(a.first().ok_or(Hata::Deger)?)?.floor()),
            "ABS" => s(self.sayi(a.first().ok_or(Hata::Deger)?)?.abs()),
            "SQRT" => {
                let x = self.sayi(a.first().ok_or(Hata::Deger)?)?;
                if x < 0.0 {
                    hata(Hata::Sayi)
                } else {
                    s(x.sqrt())
                }
            }
            "POWER" => {
                gerek(2)?;
                Ok(Arg::D(ikili_islem(Islec::Us, &self.deger(&a[0]), &self.deger(&a[1]))))
            }
            "MOD" => {
                gerek(2)?;
                let (x, d) = (self.sayi(&a[0])?, self.sayi(&a[1])?);
                if d == 0.0 {
                    return hata(Hata::Bolme);
                }
                s(x - d * (x / d).floor())
            }
            "PI" => s(std::f64::consts::PI),
            "SIGN" => {
                let x = self.sayi(a.first().ok_or(Hata::Deger)?)?;
                s(if x > 0.0 { 1.0 } else if x < 0.0 { -1.0 } else { 0.0 })
            }
            "EXP" => s(self.sayi(a.first().ok_or(Hata::Deger)?)?.exp()),
            "LN" | "LOG10" | "LOG" => {
                let x = self.sayi(a.first().ok_or(Hata::Deger)?)?;
                if x <= 0.0 {
                    return hata(Hata::Sayi);
                }
                match ad {
                    "LN" => s(x.ln()),
                    "LOG10" => s(x.log10()),
                    _ => {
                        let taban = self.sayi_ya(a, 1, 10.0)?;
                        if taban <= 0.0 || taban == 1.0 {
                            return hata(Hata::Sayi);
                        }
                        s(x.ln() / taban.ln())
                    }
                }
            }
            "FACT" => {
                let x = self.sayi(a.first().ok_or(Hata::Deger)?)?.trunc();
                if !(0.0..=170.0).contains(&x) {
                    return hata(Hata::Sayi);
                }
                s((1..=x as u64).map(|k| k as f64).product())
            }
            "GCD" | "LCM" => {
                let v: Vec<u64> = self.sayilar(a)?.iter().map(|x| x.trunc().max(0.0) as u64).collect();
                fn obeb(mut x: u64, mut y: u64) -> u64 {
                    while y != 0 {
                        (x, y) = (y, x % y);
                    }
                    x
                }
                if ad == "GCD" {
                    s(v.into_iter().fold(0, obeb) as f64)
                } else {
                    s(v.into_iter().fold(1u64, |x, y| if x == 0 || y == 0 { 0 } else { x / obeb(x, y) * y }) as f64)
                }
            }
            "FLOOR" | "CEILING" => {
                gerek(1)?;
                let x = self.sayi(&a[0])?;
                let k = self.sayi_ya(a, 1, if x < 0.0 { -1.0 } else { 1.0 })?;
                if k == 0.0 {
                    return if ad == "FLOOR" { hata(Hata::Bolme) } else { s(0.0) };
                }
                if x > 0.0 && k < 0.0 {
                    return hata(Hata::Sayi);
                }
                let q: f64 = format!("{:.12e}", x / k).parse().unwrap_or(x / k);
                s(if ad == "FLOOR" { q.floor() } else { q.ceil() } * k)
            }
            "EVEN" | "ODD" => {
                let x = self.sayi(a.first().ok_or(Hata::Deger)?)?;
                let y = x.abs().ceil();
                let y = if ad == "EVEN" {
                    if y % 2.0 == 0.0 { y } else { y + 1.0 }
                } else if y % 2.0 == 1.0 {
                    y
                } else {
                    y + 1.0
                };
                s(y * if x < 0.0 { -1.0 } else { 1.0 })
            }
            "RAND" => s(rastgele()),
            "RANDBETWEEN" => {
                gerek(2)?;
                let (x, y) = (self.sayi(&a[0])?.ceil(), self.sayi(&a[1])?.floor());
                if y < x {
                    return hata(Hata::Sayi);
                }
                s((x + (rastgele() * (y - x + 1.0)).floor()).min(y))
            }
            // ------------------------------------------------ metin
            "CONCATENATE" | "CONCAT" => {
                let mut t = String::new();
                for d in if ad == "CONCAT" { self.hepsi(a) } else { a.iter().map(|e| self.deger(e)).collect() } {
                    t.push_str(&metne(&d)?);
                }
                m(t)
            }
            "TEXTJOIN" => {
                gerek(3)?;
                let ayr = self.metin(&a[0])?;
                let bos_gec = mantiga(&self.deger(&a[1]))?;
                let mut parca = Vec::new();
                for d in self.hepsi(&a[2..]) {
                    let t = metne(&d)?;
                    if !(bos_gec && t.is_empty()) {
                        parca.push(t);
                    }
                }
                m(parca.join(&ayr))
            }
            "LEFT" | "RIGHT" => {
                gerek(1)?;
                let t: Vec<char> = self.metin(&a[0])?.chars().collect();
                let n = self.sayi_ya(a, 1, 1.0)?;
                if n < 0.0 {
                    return hata(Hata::Deger);
                }
                let n = (n as usize).min(t.len());
                m(if ad == "LEFT" { t[..n].iter().collect() } else { t[t.len() - n..].iter().collect() })
            }
            "MID" => {
                gerek(3)?;
                let t: Vec<char> = self.metin(&a[0])?.chars().collect();
                let bas = self.sayi(&a[1])?;
                let n = self.sayi(&a[2])?;
                if bas < 1.0 || n < 0.0 {
                    return hata(Hata::Deger);
                }
                let bas = (bas as usize - 1).min(t.len());
                m(t[bas..(bas + n as usize).min(t.len())].iter().collect())
            }
            "LEN" => s(self.metin(a.first().ok_or(Hata::Deger)?)?.chars().count() as f64),
            "UPPER" => m(buyuk(&self.metin(a.first().ok_or(Hata::Deger)?)?)),
            "LOWER" => m(kucuk(&self.metin(a.first().ok_or(Hata::Deger)?)?)),
            "PROPER" => {
                let t = self.metin(a.first().ok_or(Hata::Deger)?)?;
                let mut o = String::new();
                let mut bas = true;
                for c in t.chars() {
                    if c.is_alphabetic() {
                        o.push_str(&if bas { buyuk(&c.to_string()) } else { kucuk(&c.to_string()) });
                        bas = false;
                    } else {
                        o.push(c);
                        bas = true;
                    }
                }
                m(o)
            }
            "TRIM" => m(self.metin(a.first().ok_or(Hata::Deger)?)?.split(' ').filter(|p| !p.is_empty()).collect::<Vec<_>>().join(" ")),
            "TEXT" => {
                gerek(2)?;
                let d = self.deger(&a[0]);
                let kod = turkce_bicim_kodu(&self.metin(&a[1])?);
                let d = match &d {
                    Deger::Metin(t) => gorunus::sayi_tani(t).map(|x| Deger::Sayi(x.0)).unwrap_or(d.clone()),
                    _ => d,
                };
                if let Deger::Hata(h) = d {
                    return Err(h);
                }
                m(gorunus::bicimle(&d, &kod).metin)
            }
            "VALUE" => {
                let d = self.deger(a.first().ok_or(Hata::Deger)?);
                match d {
                    Deger::Sayi(n) => s(n),
                    Deger::Bos => s(0.0),
                    Deger::Metin(t) => gorunus::sayi_tani(&t).map(|x| x.0).or_else(|| gorunus::tarih_tani(&t).map(|x| x.0)).map_or(hata(Hata::Deger), s),
                    Deger::Hata(h) => Err(h),
                    Deger::Mantik(_) => hata(Hata::Deger),
                }
            }
            "REPT" => {
                gerek(2)?;
                let t = self.metin(&a[0])?;
                let n = self.sayi(&a[1])?;
                if n < 0.0 || t.len() as f64 * n > 32767.0 {
                    return hata(Hata::Deger);
                }
                m(t.repeat(n as usize))
            }
            "SUBSTITUTE" => {
                gerek(3)?;
                let t = self.metin(&a[0])?;
                let eski = self.metin(&a[1])?;
                let yeni = self.metin(&a[2])?;
                if eski.is_empty() {
                    return m(t);
                }
                match a.get(3) {
                    None => m(t.replace(&eski, &yeni)),
                    Some(e) => {
                        let n = self.sayi(e)? as usize;
                        if n == 0 {
                            return hata(Hata::Deger);
                        }
                        match t.match_indices(&eski).nth(n - 1) {
                            Some((i, _)) => m(format!("{}{}{}", &t[..i], yeni, &t[i + eski.len()..])),
                            None => m(t),
                        }
                    }
                }
            }
            "REPLACE" => {
                gerek(4)?;
                let t: Vec<char> = self.metin(&a[0])?.chars().collect();
                let bas = self.sayi(&a[1])?;
                let n = self.sayi(&a[2])?;
                if bas < 1.0 || n < 0.0 {
                    return hata(Hata::Deger);
                }
                let bas = (bas as usize - 1).min(t.len());
                let son = (bas + n as usize).min(t.len());
                m(format!("{}{}{}", t[..bas].iter().collect::<String>(), self.metin(&a[3])?, t[son..].iter().collect::<String>()))
            }
            "FIND" | "SEARCH" => {
                gerek(2)?;
                let aranan = self.metin(&a[0])?;
                let icinde = self.metin(&a[1])?;
                let bas = self.sayi_ya(a, 2, 1.0)?;
                let k: Vec<char> = icinde.chars().collect();
                if bas < 1.0 || bas as usize > k.len() + 1 {
                    return hata(Hata::Deger);
                }
                let geri: String = k[bas as usize - 1..].iter().collect();
                let konum = if ad == "FIND" {
                    geri.find(&aranan).map(|i| geri[..i].chars().count())
                } else {
                    let g: Vec<char> = geri.chars().collect();
                    (0..=g.len()).find(|&i| (i..=g.len()).any(|j| joker(&aranan, &g[i..j].iter().collect::<String>())))
                };
                konum.map_or(hata(Hata::Deger), |i| s((i + bas as usize) as f64))
            }
            "EXACT" => {
                gerek(2)?;
                b(self.metin(&a[0])? == self.metin(&a[1])?)
            }
            "CHAR" => {
                let n = self.sayi(a.first().ok_or(Hata::Deger)?)? as u32;
                char::from_u32(n).filter(|_| (1..=65535).contains(&n)).map_or(hata(Hata::Deger), |c| m(c.to_string()))
            }
            "CODE" => self.metin(a.first().ok_or(Hata::Deger)?)?.chars().next().map_or(hata(Hata::Deger), |c| s(c as u32 as f64)),
            // ------------------------------------------------ tarih
            "TODAY" => s(gorunus::simdi_sira().floor()),
            "NOW" => s(gorunus::simdi_sira()),
            "DATE" => {
                gerek(3)?;
                let mut y = self.sayi(&a[0])?.trunc() as i64;
                if (0..1900).contains(&y) {
                    y += 1900;
                }
                let ay = self.sayi(&a[1])?.trunc() as i64;
                let gun = self.sayi(&a[2])?.trunc() as i64;
                let toplam_ay = y * 12 + ay - 1;
                let (yy, aa) = (toplam_ay.div_euclid(12), toplam_ay.rem_euclid(12) + 1);
                let t = NaiveDate::from_ymd_opt(yy as i32, aa as u32, 1).ok_or(Hata::Sayi)? + Duration::days(gun - 1);
                let n = tarih_sira(t);
                if n < 0.0 {
                    hata(Hata::Sayi)
                } else {
                    s(n)
                }
            }
            "TIME" => {
                gerek(3)?;
                let t = self.sayi(&a[0])?.trunc() * 3600.0 + self.sayi(&a[1])?.trunc() * 60.0 + self.sayi(&a[2])?.trunc();
                if t < 0.0 {
                    return hata(Hata::Sayi);
                }
                s((t / 86400.0).fract())
            }
            "YEAR" | "MONTH" | "DAY" | "WEEKDAY" => {
                gerek(1)?;
                let (t, _) = sira_tarih(self.sayi(&a[0])?).ok_or(Hata::Sayi)?;
                s(match ad {
                    "YEAR" => t.year() as f64,
                    "MONTH" => t.month() as f64,
                    "DAY" => t.day() as f64,
                    _ => {
                        let pzt = t.weekday().num_days_from_monday() as f64; // Pzt 0
                        match self.sayi_ya(a, 1, 1.0)? as i32 {
                            1 | 17 => (pzt + 1.0) % 7.0 + 1.0,
                            2 | 11 => pzt + 1.0,
                            3 => pzt,
                            _ => return hata(Hata::Sayi),
                        }
                    }
                })
            }
            "HOUR" | "MINUTE" | "SECOND" => {
                let x = self.sayi(a.first().ok_or(Hata::Deger)?)?;
                let (_, sn) = sira_tarih(x).ok_or(Hata::Sayi)?;
                s(match ad {
                    "HOUR" => sn / 3600,
                    "MINUTE" => (sn / 60) % 60,
                    _ => sn % 60,
                } as f64)
            }
            "DAYS" => {
                gerek(2)?;
                s(self.sayi(&a[0])?.trunc() - self.sayi(&a[1])?.trunc())
            }
            "EDATE" => {
                gerek(2)?;
                let (t, _) = sira_tarih(self.sayi(&a[0])?).ok_or(Hata::Sayi)?;
                let n = self.sayi(&a[1])?.trunc() as i32;
                let t = if n >= 0 { t.checked_add_months(chrono::Months::new(n as u32)) } else { t.checked_sub_months(chrono::Months::new((-n) as u32)) };
                t.map_or(hata(Hata::Sayi), |t| s(tarih_sira(t)))
            }
            "DATEDIF" => {
                gerek(3)?;
                let (t1, _) = sira_tarih(self.sayi(&a[0])?).ok_or(Hata::Sayi)?;
                let (t2, _) = sira_tarih(self.sayi(&a[1])?).ok_or(Hata::Sayi)?;
                if t2 < t1 {
                    return hata(Hata::Sayi);
                }
                let mut aylar = (t2.year() - t1.year()) * 12 + t2.month() as i32 - t1.month() as i32;
                if t2.day() < t1.day() {
                    aylar -= 1;
                }
                let birim = buyuk(&self.metin(&a[2])?);
                s(match birim.as_str() {
                    "Y" => (aylar / 12) as f64,
                    "M" => aylar as f64,
                    "D" => (t2 - t1).num_days() as f64,
                    "YM" => (aylar % 12) as f64,
                    "MD" => {
                        let ara = t1.checked_add_months(chrono::Months::new(aylar.max(0) as u32)).unwrap_or(t1);
                        (t2 - ara).num_days() as f64
                    }
                    "YD" => {
                        let ara = t1.checked_add_months(chrono::Months::new((aylar / 12 * 12).max(0) as u32)).unwrap_or(t1);
                        (t2 - ara).num_days() as f64
                    }
                    _ => return hata(Hata::Sayi),
                })
            }
            "NETWORKDAYS" => {
                gerek(2)?;
                let (x, y) = (self.sayi(&a[0])?.trunc(), self.sayi(&a[1])?.trunc());
                let tatil: Vec<f64> = if a.len() > 2 { self.sayilar(&a[2..3])?.iter().map(|t| t.trunc()).collect() } else { Vec::new() };
                let (bas, son, isaret) = if x <= y { (x, y, 1.0) } else { (y, x, -1.0) };
                let mut n = 0.0;
                let mut g = bas;
                while g <= son {
                    if let Some((t, _)) = sira_tarih(g) {
                        if t.weekday().num_days_from_monday() < 5 && !tatil.contains(&g) {
                            n += 1.0;
                        }
                    }
                    g += 1.0;
                }
                s(n * isaret)
            }
            // ------------------------------------------------ arama
            "VLOOKUP" | "HLOOKUP" => {
                gerek(3)?;
                let aranan = self.deger(&a[0]);
                if let Deger::Hata(h) = aranan {
                    return Err(h);
                }
                let tablo = self.matris(&self.arg(&a[1]));
                let k = self.sayi(&a[2])?.trunc() as usize;
                let yaklasik = match a.get(3) {
                    Some(e) if !e.bos_mu() => mantiga(&self.deger(e))?,
                    _ => true,
                };
                let dikey = ad == "VLOOKUP";
                let (n, gen) = if dikey { (tablo.satir_say(), tablo.sutun_say()) } else { (tablo.sutun_say(), tablo.satir_say()) };
                if k < 1 || k > gen {
                    return if k < 1 { hata(Hata::Deger) } else { hata(Hata::Basv) };
                }
                let ilk: Vec<Deger> = (0..n).map(|i| if dikey { tablo.al(i, 0) } else { tablo.al(0, i) }).collect();
                let i = self.ara_konum(&aranan, &ilk, if yaklasik { 1 } else { 0 }).ok_or(Hata::Yok)?;
                Ok(Arg::D(if dikey { tablo.al(i, k - 1) } else { tablo.al(k - 1, i) }))
            }
            "XLOOKUP" => {
                gerek(3)?;
                let aranan = self.deger(&a[0]);
                let liste = self.matris(&self.arg(&a[1])).vektor().ok_or(Hata::Deger)?;
                let donen = self.matris(&self.arg(&a[2]));
                let mod_ = self.sayi_ya(a, 4, 0.0)? as i32;
                let i = match mod_ {
                    0 | 2 => self.ara_konum(&aranan, &liste, 0),
                    -1 => liste.iter().enumerate().filter(|(_, d)| karsilastir(d, &aranan) != std::cmp::Ordering::Greater).max_by(|x, y| karsilastir(x.1, y.1)).map(|x| x.0),
                    _ => liste.iter().enumerate().filter(|(_, d)| karsilastir(d, &aranan) != std::cmp::Ordering::Less).min_by(|x, y| karsilastir(x.1, y.1)).map(|x| x.0),
                };
                match i {
                    Some(i) => Ok(Arg::D(if donen.sutun_say() == 1 || donen.satir_say() > 1 { donen.al(i, 0) } else { donen.al(0, i) })),
                    None => match a.get(3) {
                        Some(e) if !e.bos_mu() => Ok(self.arg(e)),
                        _ => hata(Hata::Yok),
                    },
                }
            }
            "LOOKUP" => {
                gerek(2)?;
                let aranan = self.deger(&a[0]);
                let liste = self.matris(&self.arg(&a[1]));
                let (ara, don) = match a.get(2) {
                    Some(e) => (liste.vektor().ok_or(Hata::Deger)?, self.matris(&self.arg(e)).vektor().ok_or(Hata::Deger)?),
                    None => {
                        let v = liste.vektor().ok_or(Hata::Deger)?;
                        (v.clone(), v)
                    }
                };
                let i = self.ara_konum(&aranan, &ara, 1).ok_or(Hata::Yok)?;
                Ok(Arg::D(don.get(i).cloned().unwrap_or(Deger::Hata(Hata::Yok))))
            }
            "MATCH" => {
                gerek(2)?;
                let aranan = self.deger(&a[0]);
                let liste = self.matris(&self.arg(&a[1])).vektor().ok_or(Hata::Yok)?;
                let tur = self.sayi_ya(a, 2, 1.0)?;
                let tur = if tur > 0.0 { 1 } else if tur < 0.0 { -1 } else { 0 };
                self.ara_konum(&aranan, &liste, tur).map_or(hata(Hata::Yok), |i| s(i as f64 + 1.0))
            }
            "INDEX" => {
                gerek(2)?;
                let ar = self.arg(&a[0]);
                let mm = self.matris(&ar);
                let mut r = self.sayi(&a[1])?.trunc() as i64;
                let mut c = self.sayi_ya(a, 2, 0.0)?.trunc() as i64;
                // Tek satırlı aralıkta ikinci değişken sütundur.
                if a.len() == 2 && mm.satir_say() == 1 {
                    c = r;
                    r = 1;
                }
                if r < 0 || c < 0 || r as usize > mm.satir_say() || c as usize > mm.sutun_say() {
                    return hata(Hata::Basv);
                }
                let c = if c == 0 && mm.sutun_say() == 1 { 1 } else { c };
                let r = if r == 0 && mm.satir_say() == 1 { 1 } else { r };
                match (&ar, r, c) {
                    (Arg::A(sf, x), r, c) if r > 0 && c > 0 => Ok(Arg::A(*sf, Aralik::tek(Adres::yeni(x.bas.satir + r as u32 - 1, x.bas.sutun + c as u32 - 1)))),
                    (Arg::A(sf, x), 0, c) => Ok(Arg::A(*sf, Aralik::iki(Adres::yeni(x.bas.satir, x.bas.sutun + c as u32 - 1), Adres::yeni(x.son.satir, x.bas.sutun + c as u32 - 1)))),
                    (Arg::A(sf, x), r, 0) => Ok(Arg::A(*sf, Aralik::iki(Adres::yeni(x.bas.satir + r as u32 - 1, x.bas.sutun), Adres::yeni(x.bas.satir + r as u32 - 1, x.son.sutun)))),
                    (_, r, c) if r > 0 && c > 0 => Ok(Arg::D(mm.al(r as usize - 1, c as usize - 1))),
                    _ => hata(Hata::Deger),
                }
            }
            "CHOOSE" => {
                gerek(2)?;
                let i = self.sayi(&a[0])?.trunc() as usize;
                if i < 1 || i >= a.len() {
                    return hata(Hata::Deger);
                }
                Ok(self.arg(&a[i]))
            }
            "ROW" | "COLUMN" => match a.first().map(|e| self.arg(e)) {
                None => s(if ad == "ROW" { self.hucre.satir + 1 } else { self.hucre.sutun + 1 } as f64),
                Some(Arg::A(_, ar)) => s(if ad == "ROW" { ar.bas.satir + 1 } else { ar.bas.sutun + 1 } as f64),
                Some(_) => hata(Hata::Deger),
            },
            "ROWS" | "COLUMNS" => {
                let mm = self.matris(&self.arg(a.first().ok_or(Hata::Deger)?));
                s(if ad == "ROWS" { mm.satir_say() } else { mm.sutun_say() } as f64)
            }
            // ------------------------------------------------ bilgi
            "ISBLANK" => b(matches!(self.deger(a.first().ok_or(Hata::Deger)?), Deger::Bos)),
            "ISNUMBER" => b(matches!(self.deger(a.first().ok_or(Hata::Deger)?), Deger::Sayi(_))),
            "ISTEXT" => b(matches!(self.deger(a.first().ok_or(Hata::Deger)?), Deger::Metin(_))),
            "ISERROR" => b(matches!(self.deger(a.first().ok_or(Hata::Deger)?), Deger::Hata(_))),
            "ISNA" => b(matches!(self.deger(a.first().ok_or(Hata::Deger)?), Deger::Hata(Hata::Yok))),
            "ISEVEN" | "ISODD" => {
                let x = self.sayi(a.first().ok_or(Hata::Deger)?)?.trunc().abs();
                b((x % 2.0 == 0.0) == (ad == "ISEVEN"))
            }
            "NA" => hata(Hata::Yok),
            _ => hata(Hata::Ad),
        }
    }
}

/// METNEÇEVİR'de Türkçe Excel kodları (gg.aa.yyyy, ss:dd, 0,00) Excel koduna çevrilir.
fn turkce_bicim_kodu(k: &str) -> String {
    let tirnak_disi_var = |harfler: &[char]| {
        let mut t = false;
        k.chars().any(|c| {
            if c == '"' {
                t = !t;
            }
            !t && harfler.contains(&c.to_ascii_lowercase())
        })
    };
    let mut s = k.to_string();
    if tirnak_disi_var(&['g', 'a']) {
        let mut o = String::new();
        let mut t = false;
        let k: Vec<char> = k.chars().collect();
        for (i, &c) in k.iter().enumerate() {
            if c == '"' {
                t = !t;
            }
            if t {
                o.push(c);
                continue;
            }
            o.push(match c.to_ascii_lowercase() {
                'g' => 'd',
                'a' => 'm',
                's' => 'h',
                // "dd" saatten sonra dakikadır; "n" saniye.
                'd' if k[..i].iter().any(|x| x.eq_ignore_ascii_case(&'s')) => 'm',
                'n' => 's',
                _ => c,
            });
        }
        s = o;
    }
    // Ondalık virgül: "0,00" ya da "#.##0,00"
    let son_nokta = s.rfind('.');
    let son_virgul = s.rfind(',');
    if let Some(v) = son_virgul {
        let arka = &s[v + 1..];
        if son_nokta.is_none_or(|n| n < v) && !arka.is_empty() && arka.starts_with(['0', '#']) && !s.contains(['d', 'm', 'y', 'h']) {
            s = s.chars().map(|c| match c { '.' => ',', ',' => '.', c => c }).collect();
        }
    }
    s
}

fn rastgele() -> f64 {
    let mut b = [0u8; 8];
    let _ = getrandom::fill(&mut b);
    (u64::from_le_bytes(b) >> 11) as f64 / (1u64 << 53) as f64
}

#[cfg(test)]
mod testler {
    use super::super::formul;
    use super::super::model::{Kitap, Sayfa};
    use super::*;

    fn kitap(hucreler: &[(&str, &str)]) -> Kitap {
        let mut k = Kitap::yeni();
        k.sayfalar.push(Sayfa::yeni("Not Defteri"));
        for (a, g) in hucreler {
            let (s, a) = match a.split_once('!') {
                Some((s, a)) => (k.sayfa_bul(s).unwrap(), a),
                None => (0, *a),
            };
            let icerik = if let Some(f) = g.strip_prefix('=') { Icerik::Formul(Rc::new(formul::coz(f, true).unwrap())) } else { gorunus::girdi_coz(g).0 };
            k.sayfalar[s].icerik_koy(Adres::coz(a).unwrap(), icerik);
        }
        k.yeniden_hesapla();
        k
    }

    fn d(k: &Kitap, a: &str) -> Deger {
        k.deger(0, Adres::coz(a).unwrap())
    }

    fn n(k: &Kitap, a: &str) -> f64 {
        match d(k, a) {
            Deger::Sayi(x) => x,
            x => panic!("{a}: {x:?}"),
        }
    }

    #[test]
    fn temel() {
        let k = kitap(&[("A1", "10"), ("A2", "20"), ("A3", "ali"), ("A4", "=TOPLA(A1:A3)"), ("A5", "=ORTALAMA(A1:A2)*2"), ("A6", "=A1/0"), ("A7", "=A3+1"), ("A8", "=A9"), ("A9", "=A8"), ("B1", "=-2^2"), ("B2", "=10%*A1"), ("B3", "=\"a\"&1,5&DOĞRU")]);
        assert_eq!(n(&k, "A4"), 30.0);
        assert_eq!(n(&k, "A5"), 30.0);
        assert_eq!(d(&k, "A6"), Deger::Hata(Hata::Bolme));
        assert_eq!(d(&k, "A7"), Deger::Hata(Hata::Deger));
        assert_eq!(d(&k, "A8"), Deger::Hata(Hata::Dongu));
        assert_eq!(n(&k, "B1"), 4.0);
        assert_eq!(n(&k, "B2"), 1.0);
        assert_eq!(d(&k, "B3"), Deger::metin("a1,5DOĞRU"));
    }

    #[test]
    fn kosullu_ve_arama() {
        let k = kitap(&[
            ("A1", "elma"), ("B1", "5"), ("A2", "armut"), ("B2", "7"), ("A3", "elma"), ("B3", "3"), ("A4", "kiraz"), ("B4", "10"),
            ("C1", "=ETOPLA(A1:A4;\"elma\";B1:B4)"), ("C2", "=EĞERSAY(B1:B4;\">4\")"), ("C3", "=ÇOKETOPLA(B1:B4;A1:A4;\"e*\";B1:B4;\"<5\")"),
            ("C4", "=DÜŞEYARA(\"kiraz\";A1:B4;2;YANLIŞ)"), ("C5", "=İNDİS(B1:B4;KAÇINCI(\"armut\";A1:A4;0))"), ("C6", "=DÜŞEYARA(\"yok\";A1:B4;2;0)"),
            ("C7", "=TOPLA.ÇARPIM((B1:B4>4)*B1:B4)"), ("C8", "=EĞER(TOPLA(B:B)>20;\"çok\";\"az\")"), ("C9", "=EĞERHATA(C6;\"-\")"),
            ("D2", "='Not Defteri'!A1+1"), ("D3", "=RANK(B4;B1:B4)"), ("D4", "=BÜYÜK(B1:B4;2)"), ("D5", "=ORTANCA(B1:B4)"),
        ]);
        assert_eq!(n(&k, "C1"), 8.0);
        assert_eq!(n(&k, "C2"), 3.0);
        assert_eq!(n(&k, "C3"), 3.0);
        assert_eq!(n(&k, "C4"), 10.0);
        assert_eq!(n(&k, "C5"), 7.0);
        assert_eq!(d(&k, "C6"), Deger::Hata(Hata::Yok));
        assert_eq!(n(&k, "C7"), 22.0);
        assert_eq!(d(&k, "C8"), Deger::metin("çok"));
        assert_eq!(d(&k, "C9"), Deger::metin("-"));
        assert_eq!(d(&k, "D2"), Deger::Sayi(1.0));
        assert_eq!(n(&k, "D3"), 1.0);
        assert_eq!(n(&k, "D4"), 7.0);
        assert_eq!(n(&k, "D5"), 6.0);
    }

    #[test]
    fn metin_ve_tarih() {
        let k = kitap(&[
            ("A1", "15.03.2023"), ("A2", "=YIL(A1)"), ("A3", "=METNEÇEVİR(A1;\"gg.aa.yyyy\")"), ("A4", "=TARİH(2023;14;1)"), ("A5", "=ETARİHLİ(A1;TARİH(2024;3;14);\"Y\")"),
            ("A6", "=HAFTANINGÜNÜ(A1;2)"), ("B1", "=BÜYÜKHARF(\"istanbul\")"), ("B2", "=PARÇAAL(\"Yazıt\";2;3)"), ("B3", "=YERİNEKOY(\"a-b-c\";\"-\";\"+\")"),
            ("B4", "=METNEÇEVİR(1234,5;\"#.##0,00\")"), ("B5", "=YUVARLA(2,675;2)"), ("B6", "=MBUL(\"zı\";\"Yazıt\")"), ("B7", "=KIRP(\"  a   b \")"),
            ("B8", "=SAYIYAÇEVİR(\"1.234,5\")"), ("B9", "=MOD(-3;2)"),
        ]);
        assert_eq!(n(&k, "A2"), 2023.0);
        assert_eq!(d(&k, "A3"), Deger::metin("15.03.2023"));
        assert_eq!(n(&k, "A4"), tarih_sira(NaiveDate::from_ymd_opt(2024, 2, 1).unwrap()));
        assert_eq!(n(&k, "A5"), 0.0);
        assert_eq!(n(&k, "A6"), 3.0);
        assert_eq!(d(&k, "B1"), Deger::metin("İSTANBUL"));
        assert_eq!(d(&k, "B2"), Deger::metin("azı"));
        assert_eq!(d(&k, "B3"), Deger::metin("a+b+c"));
        assert_eq!(d(&k, "B4"), Deger::metin("1.234,50"));
        assert_eq!(n(&k, "B5"), 2.68);
        assert_eq!(n(&k, "B6"), 3.0);
        assert_eq!(d(&k, "B7"), Deger::metin("a b"));
        assert_eq!(n(&k, "B8"), 1234.5);
        assert_eq!(n(&k, "B9"), 1.0);
    }

    #[test]
    fn uzun_zincir() {
        let mut v: Vec<(String, String)> = vec![("A1".into(), "1".into())];
        for i in 2..=5000 {
            v.push((format!("A{i}"), format!("=A{}+1", i - 1)));
        }
        let r: Vec<(&str, &str)> = v.iter().map(|(a, b)| (a.as_str(), b.as_str())).collect();
        let k = kitap(&r);
        assert_eq!(n(&k, "A5000"), 5000.0);
    }
}
