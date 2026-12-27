//! Hesap tablosunun veri modeli: kitap → sayfalar → hücreler.
//!
//! Adresler sıfırdan başlar (A1 = satır 0, sütun 0). Formüllerdeki
//! başvurular hedef hücrenin mutlak konumunu tutar; `$` yalnız kopyalarken
//! ve doldururken kaymayı belirler.

use bacak_sdk::dil::{tr, trf};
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

    /// Ekranda gösterilen ad: Türkçe arayüzde Türkçe, diğer dillerde İngilizce.
    pub fn yerel(self) -> &'static str {
        if super::formul::turkce_adlar() { self.tr() } else { self.en() }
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

/// Düz renk dışındaki dolgular.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum OzelDolgu {
    /// Excel deseni (`DESENLER` sırası), ön ve arka renk.
    Desen { tur: u8, on: u32, arka: u32 },
    /// Doğrusal degrade: açı (derece, saat yönünde, 0 = soldan sağa) ve
    /// duraklar (binde konum, renk).
    Dogrusal { aci: u16, duraklar: Rc<[(u16, u32)]> },
    /// Yol degradesi: iç dikdörtgen (sol, üst, sağ, alt; binde) içten dışa.
    Yol { kutu: [u16; 4], duraklar: Rc<[(u16, u32)]> },
}

/// SpreadsheetML desen adları (`OzelDolgu::Desen::tur` sırası).
pub const DESENLER: [&str; 18] = [
    "solid", "mediumGray", "darkGray", "lightGray", "darkHorizontal", "darkVertical", "darkDown", "darkUp", "darkGrid", "darkTrellis", "lightHorizontal", "lightVertical", "lightDown", "lightUp", "lightGrid",
    "lightTrellis", "gray125", "gray0625",
];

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
    /// Desen ya da degrade (varsa `dolgu`nun önüne geçer).
    pub ozel_dolgu: Option<OzelDolgu>,
    /// Girinti düzeyi (her düzey 3 karakter eni).
    pub girinti: u8,
    /// Sığmayan metni küçült.
    pub sigdir: bool,
    /// Metin açısı: 0–90 saat tersine, 91–180 saat yönünde (90 + derece), 255 dikey.
    pub aci: u8,
    /// Okunan dosyadaki cellXfs sırası: modelin tutmadığı özellikler (hücre
    /// kilidi, kesik kenar…) kaydederken oradan korunur.
    pub kaynak: Option<u32>,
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
            ozel_dolgu: None,
            girinti: 0,
            sigdir: false,
            aci: 0,
            kaynak: None,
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
    /// Açılışta görünen sol üst hücre (`topLeftCell`).
    pub sol_ust: Adres,
    /// 0 görünür, 1 gizli, 2 çok gizli (yalnız makroyla açılır).
    pub gizli: u8,
    pub sekme_rengi: Option<u32>,
    /// Kılavuz çizgileri gösterilsin mi.
    pub kilavuz: bool,
    /// Boş hücrelerin biçemi: sütun aralıkları (ilk, son, stil) ve satırlar.
    pub sutun_stil: Vec<(u32, u32, u32)>,
    pub satir_stil: BTreeMap<u32, u32>,
    /// Çizim katmanı: şekiller, resimler, grafikler.
    pub cizimler: Vec<Cizim>,
    pub kosullu: Vec<Kosullu>,
    pub dogrulama: Vec<Dogrulama>,
    /// Hücre köprüleri: adres → hedef ("#Sayfa!A1" ya da URL).
    pub kopruler: HashMap<Adres, Rc<str>>,
    /// Otomatik süzgeç (başlık satırındaki ▾ düğmeleri).
    pub suzgec: Option<Suzgec>,
    /// Yazdırma ayarları.
    pub duzen: SayfaDuzeni,
    /// Bu sayfadaki pivot tablolar.
    pub pivotlar: Vec<Pivot>,
    /// Doğrulama kuralları değişti (kaydederken yeniden yazılır).
    pub dogrulama_degisti: bool,
    /// Mini grafik grupları (sparkline).
    pub mini: Vec<MiniGrup>,
    pub mini_degisti: bool,
    /// Hücre yorumları (Excel notları).
    pub yorumlar: BTreeMap<Adres, Yorum>,
    pub yorum_degisti: bool,
    /// Okunan dosyadaki özgün parça (kaydederken korunacak bölümler için).
    pub ozgun: Option<Rc<OzgunSayfa>>,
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
            sol_ust: Adres::default(),
            gizli: 0,
            sekme_rengi: None,
            kilavuz: true,
            sutun_stil: Vec::new(),
            satir_stil: BTreeMap::new(),
            cizimler: Vec::new(),
            kosullu: Vec::new(),
            dogrulama: Vec::new(),
            kopruler: HashMap::new(),
            suzgec: None,
            duzen: SayfaDuzeni::default(),
            pivotlar: Vec::new(),
            mini: Vec::new(),
            mini_degisti: false,
            yorumlar: BTreeMap::new(),
            yorum_degisti: false,
            dogrulama_degisti: false,
            ozgun: None,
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

    /// Piksel noktanın çapası: (sütun, sütun içi px, satır, satır içi px).
    pub fn nokta_capasi(&self, x: f32, y: f32) -> (u32, f32, u32, f32) {
        let c = konumdaki(x, SUTUN_ENI, &self.sutun_en, AZAMI_SUTUN);
        let r = konumdaki(y, SATIR_BOYU, &self.satir_boy, AZAMI_SATIR);
        (c, (x - self.sutun_x(c)).max(0.0), r, (y - self.satir_y(r)).max(0.0))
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

    /// Boş hücrenin biçemi (satır biçemi, yoksa sütun biçemi).
    pub fn bos_stil(&self, a: Adres) -> u32 {
        if let Some(&s) = self.satir_stil.get(&a.satir) {
            return s;
        }
        self.sutun_stil.iter().find(|(b, s, _)| (*b..=*s).contains(&a.sutun)).map_or(0, |x| x.2)
    }

    /// Hücreyi içine alan birleşik aralık.
    pub fn birlesik_aralik(&self, a: Adres) -> Option<Aralik> {
        self.birlesik.iter().copied().find(|b| b.icinde(a))
    }
}

/// Çizimin hücrelere bağlanışı (konumlar piksel, %100).
#[derive(Clone, Debug, PartialEq)]
pub enum Capa {
    /// İki köşe: (sütun, sütun içi px, satır, satır içi px).
    Iki { bas: (u32, f32, u32, f32), son: (u32, f32, u32, f32) },
    /// Sol üst köşe ve boyut.
    Tek { bas: (u32, f32, u32, f32), en: f32, boy: f32 },
    Mutlak { x: f32, y: f32, en: f32, boy: f32 },
}

/// Sayfadaki bir çizim. `nesneler` sunum modelinde, kutusu (0, 0, en, boy) EMU.
#[derive(Clone, Debug)]
pub struct Cizim {
    pub capa: Capa,
    pub en: i64,
    pub boy: i64,
    pub nesneler: Rc<Vec<crate::sunum::model::Nesne>>,
    /// Tıklanınca gidilecek yer ("#Sayfa!A1" ya da URL).
    pub baglanti: Option<Rc<str>>,
    /// Yazıt'ta eklendi (kaydederken yeni çizim parçası yazılır); dosyadan gelenler `None`.
    pub yeni: Option<YeniCizim>,
}

/// Yazıt'ta eklenen çizimin kaynağı.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum YeniCizim {
    /// Hücrelerden grafik: veri aralığı, ilk satır seri adı mı, ilk sütun kategori mi.
    Grafik { veri: Aralik, baslikli: bool, kategorili: bool },
    Resim,
}

impl Sayfa {
    /// Çizimin kutusu (piksel, %100).
    pub fn capa_kutusu(&self, c: &Capa) -> (f32, f32, f32, f32) {
        let nokta = |(sc, sx, sr, sy): (u32, f32, u32, f32)| (self.sutun_x(sc) + sx.min(self.sutun_eni(sc)), self.satir_y(sr) + sy.min(self.satir_boyu(sr)));
        match *c {
            Capa::Iki { bas, son } => {
                let (x0, y0) = nokta(bas);
                let (x1, y1) = nokta(son);
                (x0, y0, (x1 - x0).max(0.0), (y1 - y0).max(0.0))
            }
            Capa::Tek { bas, en, boy } => {
                let (x0, y0) = nokta(bas);
                (x0, y0, en, boy)
            }
            Capa::Mutlak { x, y, en, boy } => (x, y, en, boy),
        }
    }
}

/// Koşullu biçimin uyguladığı fark.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Fark {
    pub dolgu: Option<u32>,
    pub renk: Option<u32>,
    pub kalin: Option<bool>,
    pub italik: Option<bool>,
    pub alti: Option<bool>,
    pub ustu: Option<bool>,
    pub sayi: Option<Rc<str>>,
}

#[derive(Clone, Debug)]
pub enum KosulTuru {
    /// cellIs: işleç (between, equal, greaterThan…) ve bir ya da iki formül.
    Deger { islec: Rc<str>, f1: Option<Rc<Ifade>>, f2: Option<Rc<Ifade>> },
    /// expression: formül (aralığın sol üst hücresine göre).
    Formul(Rc<Ifade>),
    /// containsText/notContainsText/beginsWith/endsWith: metin.
    Metin { tur: Rc<str>, metin: Rc<str> },
    /// containsBlanks / notContainsBlanks / containsErrors / notContainsErrors.
    Bos { tur: Rc<str> },
    /// aboveAverage: üstünde mi, eşit dahil mi, std sapma.
    Ortalama { ustunde: bool, esit: bool, sapma: u32 },
    /// top10: en büyük/küçük n (yüzde ise %).
    Ilk { alt: bool, yuzde: bool, n: u32 },
    /// duplicateValues / uniqueValues.
    Yinelenen { tekil: bool },
    /// colorScale: (değer türü, renk) noktaları.
    RenkOlcegi(Vec<u32>),
    /// dataBar: renk.
    VeriCubugu(u32),
    Bilinmeyen,
}

#[derive(Clone, Debug)]
pub struct Kosullu {
    pub araliklar: Vec<Aralik>,
    pub oncelik: i32,
    pub dur: bool,
    pub tur: KosulTuru,
    pub fark: Fark,
}

/// Veri doğrulama kuralı (XLSX `dataValidation`).
#[derive(Clone, Debug, Default)]
pub struct Dogrulama {
    pub araliklar: Vec<Aralik>,
    /// "list", "whole", "decimal", "date", "time", "textLength", "custom" ya da "none".
    pub tur: Rc<str>,
    /// "between", "notBetween", "equal", "notEqual", "greaterThan", "lessThan",
    /// "greaterThanOrEqual", "lessThanOrEqual".
    pub islec: Rc<str>,
    /// XLSX formül metinleri (`=` olmadan, İngilizce).
    pub f1: String,
    pub f2: String,
    /// Liste için: sabit değerler ya da aralık formülü (`f1`den türer).
    pub formul: Option<Rc<Ifade>>,
    pub liste: Vec<Rc<str>>,
    pub acilir: bool,
    pub bos_izin: bool,
    pub giris_goster: bool,
    pub giris_baslik: String,
    pub giris_ileti: String,
    pub hata_goster: bool,
    /// "stop", "warning", "information".
    pub hata_turu: Rc<str>,
    pub hata_baslik: String,
    pub hata_ileti: String,
}

impl Dogrulama {
    /// `f1`den liste değerlerini ya da liste formülünü çıkarır.
    pub fn liste_kur(&mut self) {
        self.liste.clear();
        self.formul = None;
        if &*self.tur == "list" {
            if let Some(ic) = self.f1.strip_prefix('"').and_then(|m| m.strip_suffix('"')) {
                self.liste = ic.split(',').map(|p| Rc::from(p.trim())).collect();
            } else {
                self.formul = super::formul::coz(&self.f1, false).ok().map(Rc::new);
            }
        }
    }
}

/// Pivot tablo değer alanının özetleme işlevi.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Toplama {
    Toplam,
    Say,
    Ortalama,
    EnBuyuk,
    EnKucuk,
}

impl Toplama {
    pub const HEPSI: [Toplama; 5] = [Toplama::Toplam, Toplama::Say, Toplama::Ortalama, Toplama::EnBuyuk, Toplama::EnKucuk];

    pub fn ad(self) -> &'static str {
        match self {
            Toplama::Toplam => tr("Toplam"),
            Toplama::Say => "Say",
            Toplama::Ortalama => "Ortalama",
            Toplama::EnBuyuk => tr("En büyük"),
            Toplama::EnKucuk => tr("En küçük"),
        }
    }

    /// XLSX `dataField/@subtotal`.
    pub fn xlsx(self) -> &'static str {
        match self {
            Toplama::Toplam => "sum",
            Toplama::Say => "count",
            Toplama::Ortalama => "average",
            Toplama::EnBuyuk => "max",
            Toplama::EnKucuk => "min",
        }
    }

    pub fn xlsx_oku(s: &str) -> Toplama {
        match s {
            "count" | "countNums" => Toplama::Say,
            "average" => Toplama::Ortalama,
            "max" => Toplama::EnBuyuk,
            "min" => Toplama::EnKucuk,
            _ => Toplama::Toplam,
        }
    }
}

/// Pivot tablo: kaynak aralığın (ilk satır başlık) alanları satır, sütun ve
/// değer olarak özetlenir; sonuç bu sayfada `hedef`ten başlayarak yazılır.
#[derive(Clone, Debug, PartialEq)]
pub struct Pivot {
    pub ad: String,
    pub kaynak_sayfa: String,
    pub kaynak: Aralik,
    pub hedef: Adres,
    /// Alan sırası (kaynaktaki sütun farkı).
    pub satirlar: Vec<u32>,
    pub sutun: Option<u32>,
    pub degerler: Vec<(u32, Toplama)>,
    /// Son yazılan alan (yenilerken temizlenir).
    pub alan: Option<Aralik>,
    /// Yazıt'ta oluşturuldu ya da yeniden yazıldı: tanımı kaydederken üretilir.
    pub yeni: bool,
    /// Dosyadan okunduysa pivotTable parçasının yolu.
    pub ozgun_yol: Option<String>,
}

/// Yazdırma ayarları (XLSX `pageMargins`, `pageSetup`, `printOptions`, `headerFooter`,
/// `_xlnm.Print_Area`, `_xlnm.Print_Titles`).
#[derive(Clone, Debug, PartialEq)]
pub struct SayfaDuzeni {
    /// İnç: sol, sağ, üst, alt, üst bilgi, alt bilgi.
    pub kenar: [f32; 6],
    pub yatay: bool,
    /// Excel kâğıt kodu: 9 A4, 8 A3, 11 A5, 1 Letter, 5 Legal.
    pub kagit: u32,
    /// Yüzde (10–400).
    pub olcek: u32,
    /// Sayfaya sığdır: (en sayfa, boy sayfa); 0 serbest.
    pub sigdir: Option<(u32, u32)>,
    pub kilavuz: bool,
    pub ortala_yatay: bool,
    pub ortala_dikey: bool,
    /// Yazdırma alanı.
    pub alan: Option<Aralik>,
    /// Her sayfada yinelenen satırlar (ilk, son).
    pub tekrar: Option<(u32, u32)>,
    /// Excel üst/alt bilgi kodları (&L &C &R, &P &N &D &T &A &F).
    pub ust_bilgi: String,
    pub alt_bilgi: String,
    /// Kullanıcı değiştirdi (yoksa özgün öğeler olduğu gibi kalır).
    pub degisti: bool,
}

impl Default for SayfaDuzeni {
    fn default() -> Self {
        SayfaDuzeni {
            kenar: [0.7, 0.7, 0.75, 0.75, 0.3, 0.3],
            yatay: false,
            kagit: 9,
            olcek: 100,
            sigdir: None,
            kilavuz: false,
            ortala_yatay: false,
            ortala_dikey: false,
            alan: None,
            tekrar: None,
            ust_bilgi: String::new(),
            alt_bilgi: String::new(),
            degisti: false,
        }
    }
}

impl SayfaDuzeni {
    /// Kâğıdın inç ölçüsü (yöne göre).
    pub fn kagit_inc(&self) -> (f32, f32) {
        let (en, boy) = match self.kagit {
            8 => (11.69, 16.54),
            11 => (5.83, 8.27),
            1 => (8.5, 11.0),
            5 => (8.5, 14.0),
            _ => (8.27, 11.69),
        };
        if self.yatay {
            (boy, en)
        } else {
            (en, boy)
        }
    }
}

/// Otomatik süzgeç: alanın ilk satırı başlıktır.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Suzgec {
    pub alan: Aralik,
    /// Sütun ofseti → görünmesine izin verilen değerler (görünen metin; "" boş).
    pub sutunlar: BTreeMap<u32, Vec<String>>,
    /// Anlaşılmayan sütun koşulları (özel, ilk 10, renk…): ham `filterColumn`.
    pub diger: BTreeMap<u32, String>,
    /// Süzgecin gizlediği satırların önceki özel boyları.
    pub eski_boy: BTreeMap<u32, f32>,
}

/// Okunan sayfanın özgün XML'i ve parça yolu.
#[derive(Debug)]
pub struct OzgunSayfa {
    pub yol: String,
    pub xml: String,
}

/// Okunan paketin tamamı (kaydederken yeniden üretilmeyen parçalar korunur).
#[derive(Debug, Default)]
pub struct OzgunPaket {
    pub dosyalar: Vec<(String, Vec<u8>)>,
    /// Özgün cellXfs biçemleri (kaynak alanı boş), sırasıyla.
    pub stiller: Vec<Stil>,
    /// Paylaşılan metin → özgün `<si>` XML'i (zengin metin korunur).
    pub metinler: HashMap<Rc<str>, String>,
    /// Sayfa parça yolu → workbook ilişki kimliği.
    pub sayfa_rid: HashMap<String, String>,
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
    /// Açılan XLSX paketi (yoksa sıfırdan yazılır).
    pub ozgun: Option<Rc<OzgunPaket>>,
    /// Tanımlı adlar (yazdırma adları dışında).
    pub adlar: Vec<TanimliAd>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum MiniTur {
    #[default]
    Cizgi,
    Sutun,
    KazancKayip,
}

/// Mini grafiğin hücresi ve veri başvurusu.
#[derive(Clone, Debug)]
pub struct MiniOge {
    pub konum: Adres,
    /// XLSX formül metni (`Sayfa1!B2:F2`).
    pub formul: String,
    pub ifade: Option<Rc<Ifade>>,
}

impl MiniOge {
    pub fn yeni(konum: Adres, formul: &str) -> MiniOge {
        MiniOge { konum, formul: formul.to_string(), ifade: super::formul::coz(formul, false).ok().map(Rc::new) }
    }
}

/// Aynı biçimi paylaşan mini grafikler (Excel `sparklineGroup`).
#[derive(Clone, Debug)]
pub struct MiniGrup {
    pub tur: MiniTur,
    pub renk: u32,
    pub negatif_rengi: u32,
    pub eksen_rengi: u32,
    pub isaret_rengi: u32,
    pub ilk_rengi: u32,
    pub son_rengi: u32,
    pub yuksek_rengi: u32,
    pub dusuk_rengi: u32,
    pub isaretler: bool,
    pub yuksek: bool,
    pub dusuk: bool,
    pub ilk: bool,
    pub son: bool,
    pub negatif: bool,
    pub eksen: bool,
    /// Çizgi kalınlığı (punto).
    pub cizgi_eni: f32,
    pub ogeler: Vec<MiniOge>,
    /// Dosyadaki özgün grup XML'i (değişmediyse).
    pub ozgun: Option<Rc<str>>,
}

impl Default for MiniGrup {
    fn default() -> MiniGrup {
        // Excel'in varsayılan mini grafik renkleri.
        MiniGrup {
            tur: MiniTur::Cizgi,
            renk: 0x376092,
            negatif_rengi: 0xD00000,
            eksen_rengi: 0x000000,
            isaret_rengi: 0xD00000,
            ilk_rengi: 0xD00000,
            son_rengi: 0xD00000,
            yuksek_rengi: 0xD00000,
            dusuk_rengi: 0xD00000,
            isaretler: false,
            yuksek: false,
            dusuk: false,
            ilk: false,
            son: false,
            negatif: false,
            eksen: false,
            cizgi_eni: 0.75,
            ogeler: Vec::new(),
            ozgun: None,
        }
    }
}

impl MiniGrup {
    /// Çizimi etkileyen biçim (resim önbelleği anahtarı).
    pub fn bicim(&self) -> (MiniTur, [u32; 8], [bool; 7], u32) {
        (
            self.tur,
            [self.renk, self.negatif_rengi, self.eksen_rengi, self.isaret_rengi, self.ilk_rengi, self.son_rengi, self.yuksek_rengi, self.dusuk_rengi],
            [self.isaretler, self.yuksek, self.dusuk, self.ilk, self.son, self.negatif, self.eksen],
            (self.cizgi_eni * 100.0) as u32,
        )
    }
}

/// Hücre yorumu.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Yorum {
    pub yazar: String,
    pub metin: String,
}

/// Tanımlı ad: `ad` → formül (çoğunlukla bir aralık başvurusu).
#[derive(Clone, Debug)]
pub struct TanimliAd {
    pub ad: String,
    /// Sayfaya özel adın sayfası; `None` bütün kitap.
    pub kapsam: Option<String>,
    /// XLSX formül metni (`=` olmadan, İngilizce).
    pub formul: String,
    pub ifade: Option<Rc<Ifade>>,
    pub gizli: bool,
    pub yorum: String,
}

impl TanimliAd {
    pub fn yeni(ad: impl Into<String>, kapsam: Option<String>, formul: impl Into<String>) -> TanimliAd {
        let formul = formul.into();
        let ifade = super::formul::coz(&formul, false).ok().map(Rc::new);
        TanimliAd { ad: ad.into(), kapsam, formul, ifade, gizli: false, yorum: String::new() }
    }
}

/// Ad karşılaştırması büyük/küçük harf duyarsız.
pub fn ad_esit(a: &str, b: &str) -> bool {
    a.chars().count() == b.chars().count() && a.chars().zip(b.chars()).all(|(x, y)| x == y || x.to_uppercase().eq(y.to_uppercase()))
}

/// "Sayfa1", "Sheet1", "Tabelle1"…: yeni sayfanın etkin dildeki adı.
pub fn varsayilan_sayfa_adi(n: usize) -> String {
    trf("Sayfa{}", &[&n])
}

impl Default for Kitap {
    fn default() -> Kitap {
        Kitap::yeni()
    }
}

impl Kitap {
    pub fn yeni() -> Kitap {
        let mut k = Kitap { sayfalar: vec![Sayfa::yeni(varsayilan_sayfa_adi(1))], etkin: 0, stiller: Vec::new(), stil_sira: HashMap::new(), onbellek: RefCell::default(), ozgun: None, adlar: Vec::new() };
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
    /// Sayfada geçerli tanımlı ad (sayfaya özel olan önce).
    pub fn ad_bul(&self, ad: &str, sayfa: usize) -> Option<&TanimliAd> {
        let sayfa_adi = self.sayfalar.get(sayfa).map(|s| s.ad.as_str());
        self.adlar
            .iter()
            .find(|t| ad_esit(&t.ad, ad) && t.kapsam.is_some() && t.kapsam.as_deref() == sayfa_adi)
            .or_else(|| self.adlar.iter().find(|t| ad_esit(&t.ad, ad) && t.kapsam.is_none()))
    }

    pub fn yeni_sayfa_adi(&self) -> String {
        (1..).map(|n| varsayilan_sayfa_adi(n)).find(|a| self.sayfa_bul(a).is_none()).unwrap_or_default()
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
