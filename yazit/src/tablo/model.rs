//! Hesap tablosunun veri modeli: kitap → sayfalar → hücreler.
//!
//! Adresler sıfırdan başlar (A1 = satır 0, sütun 0). Formüllerdeki
//! başvurular hedef hücrenin mutlak konumunu tutar; `$` yalnız kopyalarken
//! ve doldururken kaymayı belirler.

use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap};
use std::rc::Rc;

use super::formul::Ifade;

pub const AZAMI_SATIR: u32 = 1_048_576;
pub const AZAMI_SUTUN: u32 = 16_384;
/// Excel'in varsayılan sütun eni (Calibri 11, 8,43 karakter) ve satır boyu, piksel.
pub const SUTUN_ENI: f32 = 64.0;
pub const SATIR_BOYU: f32 = 20.0;

#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Debug, Default)]
pub struct Adres {
    pub satir: u32,
    pub sutun: u32,
}

impl Adres {
    pub const fn yeni(satir: u32, sutun: u32) -> Adres {
        Adres { satir, sutun }
    }

    pub fn a1(self) -> String {
        format!("{}{}", sutun_adi(self.sutun), self.satir + 1)
    }

    /// "B7", "$B$7" → Adres.
    pub fn coz(s: &str) -> Option<Adres> {
        let s = s.trim().replace('$', "");
        let bol = s.find(|c: char| c.is_ascii_digit())?;
        let (h, r) = s.split_at(bol);
        let sutun = sutun_no(h)?;
        let satir: u32 = r.parse().ok()?;
        (1..=AZAMI_SATIR).contains(&satir).then(|| Adres::yeni(satir - 1, sutun))
    }
}

/// 0 → A, 25 → Z, 26 → AA.
pub fn sutun_adi(mut c: u32) -> String {
    let mut s = Vec::new();
    loop {
        s.push(b'A' + (c % 26) as u8);
        if c < 26 {
            break;
        }
        c = c / 26 - 1;
    }
    s.reverse();
    String::from_utf8(s).unwrap_or_default()
}

pub fn sutun_no(s: &str) -> Option<u32> {
    if s.is_empty() || s.len() > 3 || !s.bytes().all(|b| b.is_ascii_alphabetic()) {
        return None;
    }
    let mut n: u32 = 0;
    for b in s.bytes() {
        n = n * 26 + (b.to_ascii_uppercase() - b'A') as u32 + 1;
    }
    (1..=AZAMI_SUTUN).contains(&n).then(|| n - 1)
}

/// Dikdörtgen hücre aralığı (bas sol üst, son sağ alt; ikisi de dahil).
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Default)]
pub struct Aralik {
    pub bas: Adres,
    pub son: Adres,
}

impl Aralik {
    pub fn iki(a: Adres, b: Adres) -> Aralik {
        Aralik {
            bas: Adres::yeni(a.satir.min(b.satir), a.sutun.min(b.sutun)),
            son: Adres::yeni(a.satir.max(b.satir), a.sutun.max(b.sutun)),
        }
    }

    pub fn tek(a: Adres) -> Aralik {
        Aralik { bas: a, son: a }
    }

    pub fn icinde(&self, a: Adres) -> bool {
        (self.bas.satir..=self.son.satir).contains(&a.satir) && (self.bas.sutun..=self.son.sutun).contains(&a.sutun)
    }

    pub fn kesisir(&self, o: &Aralik) -> bool {
        self.bas.satir <= o.son.satir && o.bas.satir <= self.son.satir && self.bas.sutun <= o.son.sutun && o.bas.sutun <= self.son.sutun
    }

    pub fn satir_sayisi(&self) -> u32 {
        self.son.satir - self.bas.satir + 1
    }

    pub fn sutun_sayisi(&self) -> u32 {
        self.son.sutun - self.bas.sutun + 1
    }

    pub fn tek_mi(&self) -> bool {
        self.bas == self.son
    }

    pub fn a1(&self) -> String {
        if self.tek_mi() {
            self.bas.a1()
        } else {
            format!("{}:{}", self.bas.a1(), self.son.a1())
        }
    }

    /// "A1:C5" ya da "B2".
    pub fn coz(s: &str) -> Option<Aralik> {
        match s.split_once(':') {
            Some((a, b)) => Some(Aralik::iki(Adres::coz(a)?, Adres::coz(b)?)),
            None => Adres::coz(s).map(Aralik::tek),
        }
    }

    pub fn hucreler(&self) -> impl Iterator<Item = Adres> + '_ {
        (self.bas.satir..=self.son.satir).flat_map(move |r| (self.bas.sutun..=self.son.sutun).map(move |c| Adres::yeni(r, c)))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Hata {
    Bolme,
    Yok,
    Ad,
    Basv,
    Deger,
    Sayi,
    Bos,
    Dongu,
}

impl Hata {
    /// Türkçe Excel'in gösterdiği ad.
    pub fn tr(self) -> &'static str {
        match self {
            Hata::Bolme => "#SAYI/0!",
            Hata::Yok => "#YOK",
            Hata::Ad => "#AD?",
            Hata::Basv => "#BAŞV!",
            Hata::Deger => "#DEĞER!",
            Hata::Sayi => "#SAYI!",
            Hata::Bos => "#BOŞ!",
            Hata::Dongu => "#DÖNGÜ!",
        }
    }

    /// Dosyada saklanan (İngilizce) ad.
    pub fn en(self) -> &'static str {
        match self {
            Hata::Bolme => "#DIV/0!",
            Hata::Yok => "#N/A",
            Hata::Ad => "#NAME?",
            Hata::Basv | Hata::Dongu => "#REF!",
            Hata::Deger => "#VALUE!",
            Hata::Sayi => "#NUM!",
            Hata::Bos => "#NULL!",
        }
    }

    pub fn coz(s: &str) -> Option<Hata> {
        let s = s.trim().to_uppercase();
        [Hata::Bolme, Hata::Yok, Hata::Ad, Hata::Basv, Hata::Deger, Hata::Sayi, Hata::Bos, Hata::Dongu]
            .into_iter()
            .find(|h| s == h.en() || s == h.tr())
    }
}

/// Hesaplanmış değer.
#[derive(Clone, Debug, PartialEq, Default)]
pub enum Deger {
    #[default]
    Bos,
    Sayi(f64),
    Metin(Rc<str>),
    Mantik(bool),
    Hata(Hata),
}

impl Deger {
    pub fn metin(s: impl Into<Rc<str>>) -> Deger {
        Deger::Metin(s.into())
    }
}

/// Hücreye girilen şey.
#[derive(Clone, Debug, Default)]
pub enum Icerik {
    #[default]
    Bos,
    Sayi(f64),
    Metin(Rc<str>),
    Mantik(bool),
    Hata(Hata),
    Formul(Rc<Ifade>),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub enum Yatay {
    #[default]
    Genel,
    Sol,
    Orta,
    Sag,
    /// Seçim boyunca ortala (Excel centerContinuous); okurken Orta sayılır.
    Iki,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub enum Dikey {
    #[default]
    Alt,
    Orta,
    Ust,
}

/// Kenar çizgisi: kalınlık 1 ince, 2 orta, 3 kalın; renk RGB.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Kenar {
    pub kalinlik: u8,
    pub renk: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub struct Kenarlar {
    pub sol: Option<Kenar>,
    pub sag: Option<Kenar>,
    pub ust: Option<Kenar>,
    pub alt: Option<Kenar>,
}

/// Hücre biçemi. Kitapta tekil tutulur, hücre sırasını saklar.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Stil {
    pub kalin: bool,
    pub italik: bool,
    pub alti: bool,
    pub ustu: bool,
    /// Yazı boyu, punto × 10 (110 = 11 pt).
    pub boyut: u16,
    pub aile: Option<Rc<str>>,
    /// RGB.
    pub renk: Option<u32>,
    pub dolgu: Option<u32>,
    pub yatay: Yatay,
    pub dikey: Dikey,
    pub kaydir: bool,
    /// Sayı biçimi kodu (Excel söz dizimi); boş = Genel.
    pub sayi: Rc<str>,
    pub kenar: Kenarlar,
}

impl Default for Stil {
    fn default() -> Stil {
        Stil {
            kalin: false,
            italik: false,
            alti: false,
            ustu: false,
            boyut: 110,
            aile: None,
            renk: None,
            dolgu: None,
            yatay: Yatay::Genel,
            dikey: Dikey::Alt,
            kaydir: false,
            sayi: Rc::from(""),
            kenar: Kenarlar::default(),
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct Hucre {
    pub icerik: Icerik,
    /// `Kitap::stiller` içindeki sıra; 0 varsayılan.
    pub stil: u32,
}

#[derive(Clone, Debug)]
pub struct Sayfa {
    pub ad: String,
    pub hucreler: HashMap<Adres, Hucre>,
    /// Varsayılandan farklı sütun enleri / satır boyları (piksel, %100).
    pub sutun_en: BTreeMap<u32, f32>,
    pub satir_boy: BTreeMap<u32, f32>,
    /// Birleştirilmiş hücreler.
    pub birlesik: Vec<Aralik>,
    /// Dondurulmuş satır ve sütun sayısı.
    pub donuk: (u32, u32),
    /// Etkin hücre (sayfalar arasında geçerken hatırlanır).
    pub imlec: Adres,
    /// Kullanılan alanın sağ alt köşesi (önbellek; `None` boş sayfa).
    kullanilan: RefCell<Option<Option<Adres>>>,
}

impl Sayfa {
    pub fn yeni(ad: impl Into<String>) -> Sayfa {
        Sayfa {
            ad: ad.into(),
            hucreler: HashMap::new(),
            sutun_en: BTreeMap::new(),
            satir_boy: BTreeMap::new(),
            birlesik: Vec::new(),
            donuk: (0, 0),
            imlec: Adres::default(),
            kullanilan: RefCell::new(None),
        }
    }

    pub fn hucre(&self, a: Adres) -> Option<&Hucre> {
        self.hucreler.get(&a)
    }

    /// Hücreyi koyar; içerik boş ve biçem varsayılansa siler.
    pub fn koy(&mut self, a: Adres, h: Hucre) {
        if matches!(h.icerik, Icerik::Bos) && h.stil == 0 {
            self.hucreler.remove(&a);
        } else {
            self.hucreler.insert(a, h);
        }
        self.kullanilan.replace(None);
    }

    pub fn icerik_koy(&mut self, a: Adres, icerik: Icerik) {
        let stil = self.hucre(a).map_or(0, |h| h.stil);
        self.koy(a, Hucre { icerik, stil });
    }

    pub fn degisti(&self) {
        self.kullanilan.replace(None);
    }

    /// Dolu ya da biçemli son hücre (sağ alt).
    pub fn kullanilan(&self) -> Option<Adres> {
        if let Some(k) = *self.kullanilan.borrow() {
            return k;
        }
        let mut k: Option<Adres> = None;
        for a in self.hucreler.keys() {
            let m = k.get_or_insert(*a);
            m.satir = m.satir.max(a.satir);
            m.sutun = m.sutun.max(a.sutun);
        }
        for b in &self.birlesik {
            let m = k.get_or_insert(b.son);
            m.satir = m.satir.max(b.son.satir);
            m.sutun = m.sutun.max(b.son.sutun);
        }
        self.kullanilan.replace(Some(k));
        k
    }

    pub fn sutun_eni(&self, c: u32) -> f32 {
        self.sutun_en.get(&c).copied().unwrap_or(SUTUN_ENI)
    }

    pub fn satir_boyu(&self, r: u32) -> f32 {
        self.satir_boy.get(&r).copied().unwrap_or(SATIR_BOYU)
    }

    /// Sütunun sol kenarı (piksel, %100).
    pub fn sutun_x(&self, c: u32) -> f32 {
        let mut x = c as f32 * SUTUN_ENI;
        for (&k, &en) in self.sutun_en.range(..c) {
            let _ = k;
            x += en - SUTUN_ENI;
        }
        x
    }

    pub fn satir_y(&self, r: u32) -> f32 {
        let mut y = r as f32 * SATIR_BOYU;
        for (_, &boy) in self.satir_boy.range(..r) {
            y += boy - SATIR_BOYU;
        }
        y
    }

    /// x konumundaki sütun (piksel, %100).
    pub fn x_sutun(&self, x: f32) -> u32 {
        konumdaki(x, SUTUN_ENI, &self.sutun_en, AZAMI_SUTUN)
    }

    pub fn y_satir(&self, y: f32) -> u32 {
        konumdaki(y, SATIR_BOYU, &self.satir_boy, AZAMI_SATIR)
    }

    /// Hücreyi içine alan birleşik aralık.
    pub fn birlesik_aralik(&self, a: Adres) -> Option<Aralik> {
        self.birlesik.iter().copied().find(|b| b.icinde(a))
    }
}

/// Varsayılan boy ve istisnalarla verilen eksende konumun düştüğü sıra.
fn konumdaki(konum: f32, varsayilan: f32, istisna: &BTreeMap<u32, f32>, azami: u32) -> u32 {
    if konum <= 0.0 {
        return 0;
    }
    let mut bas = 0u32;
    let mut y = 0.0f32;
    for (&k, &boy) in istisna {
        // k'ya kadar varsayılan boylar.
        let ara = (k - bas) as f32 * varsayilan;
        if konum < y + ara {
            return (bas + ((konum - y) / varsayilan) as u32).min(azami - 1);
        }
        y += ara;
        if konum < y + boy {
            return k;
        }
        y += boy;
        bas = k + 1;
    }
    (bas + ((konum - y) / varsayilan) as u32).min(azami - 1)
}

#[derive(Clone, Debug)]
pub struct Kitap {
    pub sayfalar: Vec<Sayfa>,
    pub etkin: usize,
    pub stiller: Vec<Stil>,
    stil_sira: HashMap<Stil, u32>,
    /// Hesaplanmış formül değerleri; her değişiklikte yenilenir.
    pub onbellek: RefCell<HashMap<(usize, Adres), Deger>>,
}

impl Default for Kitap {
    fn default() -> Kitap {
        Kitap::yeni()
    }
}

impl Kitap {
    pub fn yeni() -> Kitap {
        let mut k = Kitap { sayfalar: vec![Sayfa::yeni("Sayfa1")], etkin: 0, stiller: Vec::new(), stil_sira: HashMap::new(), onbellek: RefCell::default() };
        k.stil_ekle(Stil::default());
        k
    }

    pub fn stil(&self, i: u32) -> &Stil {
        self.stiller.get(i as usize).unwrap_or(&self.stiller[0])
    }

    /// Biçemi tekil olarak ekler, sırasını döndürür.
    pub fn stil_ekle(&mut self, s: Stil) -> u32 {
        if let Some(&i) = self.stil_sira.get(&s) {
            return i;
        }
        let i = self.stiller.len() as u32;
        self.stil_sira.insert(s.clone(), i);
        self.stiller.push(s);
        i
    }

    pub fn sayfa_bul(&self, ad: &str) -> Option<usize> {
        let ad = buyuk(ad);
        self.sayfalar.iter().position(|s| buyuk(&s.ad) == ad)
    }

    /// "Sayfa2", "Sayfa3"… içinden boş ad.
    pub fn yeni_sayfa_adi(&self) -> String {
        (1..).map(|n| format!("Sayfa{n}")).find(|a| self.sayfa_bul(a).is_none()).unwrap_or_default()
    }
}

/// Türkçe büyük harf (i → İ, ı → I).
pub fn buyuk(s: &str) -> String {
    s.chars()
        .flat_map(|c| match c {
            'i' => vec!['İ'],
            'ı' => vec!['I'],
            c => c.to_uppercase().collect(),
        })
        .collect()
}

/// Türkçe harfleri ASCII'ye indirip büyütür (klavyesi Türkçe olmayan için: EGER).
pub fn sade(s: &str) -> String {
    buyuk(s)
        .chars()
        .map(|c| match c {
            'İ' => 'I',
            'Ğ' => 'G',
            'Ü' => 'U',
            'Ş' => 'S',
            'Ö' => 'O',
            'Ç' => 'C',
            c => c,
        })
        .collect()
}

#[cfg(test)]
mod testler {
    use super::*;

    #[test]
    fn sutun_adlari() {
        for (n, a) in [(0, "A"), (25, "Z"), (26, "AA"), (51, "AZ"), (52, "BA"), (701, "ZZ"), (702, "AAA"), (16383, "XFD")] {
            assert_eq!(sutun_adi(n), a);
            assert_eq!(sutun_no(a), Some(n));
        }
        assert_eq!(Adres::coz("$C$12"), Some(Adres::yeni(11, 2)));
        assert_eq!(Adres::coz("A0"), None);
    }

    #[test]
    fn konumdan_sira() {
        let mut s = Sayfa::yeni("S");
        s.sutun_en.insert(1, 100.0);
        assert_eq!(s.sutun_x(2), 164.0);
        assert_eq!(s.x_sutun(63.0), 0);
        assert_eq!(s.x_sutun(64.0), 1);
        assert_eq!(s.x_sutun(163.0), 1);
        assert_eq!(s.x_sutun(164.0), 2);
        assert_eq!(s.y_satir(41.0), 2);
    }
}
