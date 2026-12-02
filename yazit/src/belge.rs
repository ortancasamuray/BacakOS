//! Belge modeli: paragraf listesi ve paragraf düzeyinde biçim.
//!
//! Biçim paragraf başınadır (kalın, italik, altı çizili, stil, hiza).
//!
//! Korumalı düzenleme: DOCX'ten gelen her paragraf özgün XML'ini ([`Ozgun`])
//! taşır. Yazıt'ın gösteremediği içerik (tablo, resim, köprü, karışık biçim…)
//! [`Tur::Blok`] ya da [`Tur::Kilitli`] olarak salt okunur kalır ve kaydederken
//! olduğu gibi geri yazılır; değişmeyen paragraf da birebir yazılır.

use std::rc::Rc;

pub use crate::nesne::Nesne;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Stil {
    #[default]
    Normal,
    Baslik1,
    Baslik2,
    Baslik3,
    Alinti,
    Madde,
}

impl Stil {
    pub const HEPSI: [Stil; 6] = [
        Stil::Normal,
        Stil::Baslik1,
        Stil::Baslik2,
        Stil::Baslik3,
        Stil::Alinti,
        Stil::Madde,
    ];

    pub fn sira(self) -> i32 {
        Self::HEPSI.iter().position(|s| *s == self).unwrap_or(0) as i32
    }

    pub fn sira_ile(i: i32) -> Stil {
        usize::try_from(i).ok().and_then(|i| Self::HEPSI.get(i).copied()).unwrap_or_default()
    }

    pub fn baslik_mi(self) -> bool {
        matches!(self, Stil::Baslik1 | Stil::Baslik2 | Stil::Baslik3)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Hiza {
    #[default]
    Sol,
    Orta,
    Sag,
    IkiYana,
}

impl Hiza {
    pub const HEPSI: [Hiza; 4] = [Hiza::Sol, Hiza::Orta, Hiza::Sag, Hiza::IkiYana];

    pub fn sira(self) -> i32 {
        Self::HEPSI.iter().position(|h| *h == self).unwrap_or(0) as i32
    }

    pub fn sira_ile(i: i32) -> Hiza {
        usize::try_from(i).ok().and_then(|i| Self::HEPSI.get(i).copied()).unwrap_or_default()
    }
}

/// Paragrafın düzenlenebilirliği.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Tur {
    /// Yazıt'ın tam gösterdiği, düzenlenebilir paragraf.
    #[default]
    Duz,
    /// Gösterilemeyen içerik taşıyan paragraf (resim, köprü, karışık biçim…):
    /// metni görünür ama salt okunur; kullanıcı isterse düzenlemeye açar.
    Kilitli,
    /// Paragraf olmayan blok (tablo, içindekiler…): yer tutucu, salt okunur.
    Blok,
}

impl Tur {
    pub fn sira(self) -> i32 {
        match self {
            Tur::Duz => 0,
            Tur::Kilitli => 1,
            Tur::Blok => 2,
        }
    }

    pub fn sira_ile(i: i32) -> Tur {
        match i {
            1 => Tur::Kilitli,
            2 => Tur::Blok,
            _ => Tur::Duz,
        }
    }
}

/// Blok paragrafın ne olduğu (görünümü buna göre çizilir).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum BlokTuru {
    /// Tablo, içindekiler…: metin önizlemeli yer tutucu.
    #[default]
    Genel,
    SayfaSonu,
    /// Yatay çizgi (alt kenarlıklı boş paragraf).
    Cizgi,
    Resim,
    /// Şekil, grafik, denklem, form denetimi… ([`Nesne`]).
    Nesne,
}

impl BlokTuru {
    pub fn sira(self) -> i32 {
        match self {
            BlokTuru::Genel => 0,
            BlokTuru::SayfaSonu => 1,
            BlokTuru::Cizgi => 2,
            BlokTuru::Resim => 3,
            BlokTuru::Nesne => 4,
        }
    }

    pub fn sira_ile(i: i32) -> BlokTuru {
        match i {
            1 => BlokTuru::SayfaSonu,
            2 => BlokTuru::Cizgi,
            3 => BlokTuru::Resim,
            4 => BlokTuru::Nesne,
            _ => BlokTuru::Genel,
        }
    }
}

/// Paragraf olarak duran resim.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Resim {
    /// Dosya içeriği (PNG, JPEG…); bulunamadıysa boş.
    pub veri: Vec<u8>,
    /// Belgedeki boyutu, 96 dpi piksel.
    pub en: f32,
    pub boy: f32,
    /// İlişki kimliği (`r:embed`).
    pub kimlik: String,
    /// Yazıt'ta eklendiyse: paket parçası ve ilişki kayıtta eklenir.
    pub yeni: Option<YeniResim>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct YeniResim {
    /// `word/media/` altındaki ad.
    pub ad: String,
    pub icerik_turu: String,
}

/// Paragrafın içe aktarıldığı andaki görünür hali: kayıtta bununla aynıysa
/// özgün XML birebir yazılır.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Imza {
    pub metin: String,
    pub stil: Stil,
    pub hiza: Hiza,
    pub kalin: bool,
    pub italik: bool,
    pub alti_cizili: bool,
    pub harf: String,
    pub buyuk: u8,
}

/// DOCX'teki özgün öğe. XML parçaları belgenin kök öğesindeki ad alanı
/// önekleriyle (w:, r:, wp:…) yazılıdır; yalnız aynı belgeye geri yazılır.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Ozgun {
    /// Öğenin tamamı (`<w:p>…</w:p>`, `<w:tbl>…</w:tbl>`).
    pub ham: String,
    pub imza: Imza,
    /// `w:pPr` çocukları: (yerel ad, XML).
    pub ppr: Vec<(String, String)>,
    /// İlk metinli satırın `w:rPr` çocukları.
    pub rpr: Vec<(String, String)>,
    /// Paragraftaki yer imleri (içindekiler/çapraz başvuru hedefleri):
    /// yeniden üretilen paragrafın başına ve sonuna konur.
    pub yer_imi_bas: Vec<String>,
    pub yer_imi_son: Vec<String>,
    /// Bu öğeden önce gövdede duran görünmez öğeler (gövde düzeyi yer imi…).
    pub onceki: Vec<String>,
    /// Büyük harf (drop cap) çerçeve paragrafı: birebir yazılırken önüne konur.
    pub on_ham: String,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Paragraf {
    pub metin: String,
    pub stil: Stil,
    pub hiza: Hiza,
    pub kalin: bool,
    pub italik: bool,
    pub alti_cizili: bool,
    pub tur: Tur,
    /// Kilitli/blok paragrafın açıklaması ("Tablo · 3×4", "resim, köprü").
    pub etiket: String,
    /// İlki bu paragrafın özgünü; sonrakiler birleştirmeyle silinen
    /// paragrafların özgünleri (yer imleri ve görünmez öğeleri kaybolmasın).
    pub ozgun: Vec<Rc<Ozgun>>,
    pub blok: BlokTuru,
    pub resim: Option<Rc<Resim>>,
    pub nesne: Option<Rc<Nesne>>,
    /// Büyük harf (drop cap): paragrafın başından ayrılan harf(ler) ve türü
    /// (0 yok, 1 metne bırakılmış, 2 kenar boşluğunda).
    pub harf: String,
    pub buyuk: u8,
}

impl Paragraf {
    pub fn yeni(metin: impl Into<String>) -> Self {
        Paragraf { metin: metin.into(), ..Default::default() }
    }

    /// Yazıt'ta eklenen blok: özgün XML'i kendisi üretilir.
    pub fn yeni_blok(blok: BlokTuru, ham: String, resim: Option<Rc<Resim>>) -> Paragraf {
        let etiket = match blok {
            BlokTuru::SayfaSonu => "Sayfa sonu",
            BlokTuru::Cizgi => "Yatay çizgi",
            BlokTuru::Resim => "Resim",
            BlokTuru::Nesne => "Nesne",
            BlokTuru::Genel => "Blok",
        };
        Paragraf {
            tur: Tur::Blok,
            etiket: etiket.into(),
            ozgun: vec![Rc::new(Ozgun { ham, ..Default::default() })],
            blok,
            resim,
            ..Default::default()
        }
    }

    /// Düzenlenebilir mi (kilitli ve blok paragraflar salt okunur).
    pub fn duz_mu(&self) -> bool {
        self.tur == Tur::Duz
    }

    pub fn imza(&self) -> Imza {
        Imza {
            metin: self.metin.clone(),
            stil: self.stil,
            hiza: self.hiza,
            kalin: self.kalin,
            italik: self.italik,
            alti_cizili: self.alti_cizili,
            harf: self.harf.clone(),
            buyuk: self.buyuk,
        }
    }

    /// Yazıt'ta eklenen nesne bloğu.
    pub fn nesne_blogu(n: Nesne, ham: String) -> Paragraf {
        let mut p = Paragraf::yeni_blok(BlokTuru::Nesne, ham, None);
        p.etiket = n.ad().into();
        p.nesne = Some(Rc::new(n));
        p
    }

    /// Büyük harfi kaldırır: harf metnin başına döner.
    pub fn buyuk_kaldir(&mut self) {
        self.metin.insert_str(0, &std::mem::take(&mut self.harf));
        self.buyuk = 0;
    }

    /// Bu paragrafın ardından Enter ile açılan paragrafın biçimi: başlıktan
    /// sonra normal metin gelir, madde listesi sürer. Özgün paragraf
    /// özellikleri (girinti, aralık, yazı tipi) yeni paragrafa da geçer.
    pub fn ardil(&self) -> Paragraf {
        if !self.duz_mu() {
            return Paragraf::default();
        }
        Paragraf {
            metin: String::new(),
            stil: if self.stil.baslik_mi() { Stil::Normal } else { self.stil },
            hiza: if self.stil.baslik_mi() { Hiza::Sol } else { self.hiza },
            kalin: !self.stil.baslik_mi() && self.kalin,
            italik: self.italik,
            alti_cizili: self.alti_cizili,
            tur: Tur::Duz,
            etiket: String::new(),
            ozgun: if self.stil.baslik_mi() { Vec::new() } else { self.ozgun.iter().take(1).cloned().collect() },
            blok: BlokTuru::Genel,
            resim: None,
            nesne: None,
            harf: String::new(),
            buyuk: 0,
        }
    }
}

/// Açılan DOCX paketinin özgün parçaları: kayıtta `word/document.xml`
/// dışındakiler (resimler, üst/alt bilgi, dipnotlar, yorumlar…) olduğu gibi
/// geri yazılır.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Kaynak {
    /// Zip içindeki sırasıyla (ad, içerik).
    pub parcalar: Vec<(String, Vec<u8>)>,
    /// `document.xml`'in başı: XML bildirimi, kök öğe (ad alanlarıyla) ve
    /// `<w:body>` açılışı.
    pub govde_bas: String,
    /// Gövdenin sonundaki görünmez öğeler ve son bölüm özellikleri (`w:sectPr`).
    pub govde_son: String,
}

/// Sayfa numarasının yazılışı.
pub const NUMARA_BICIMLERI: [&str; 4] = ["1", "Sayfa 1", "Sayfa 1 / N", "- 1 -"];

/// Üst ya da alt bilgi (bütün sayfalarda).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Bilgi {
    pub metin: String,
    pub hiza: Hiza,
    /// Sayfa numarası bu bilgideyse konumu.
    pub numara: Option<Hiza>,
    pub bicim: usize,
    /// Yazıt'ta değiştirildi: kayıtta yeniden yazılır (yoksa özgünü kalır).
    pub degisti: bool,
}

impl Bilgi {
    pub fn bos_mu(&self) -> bool {
        self.metin.trim().is_empty() && self.numara.is_none()
    }

    /// Ekranda numaranın görünüşü (Yazıt sayfalamaz: 1. sayfa).
    pub fn numara_metni(&self) -> String {
        if self.numara.is_none() {
            return String::new();
        }
        NUMARA_BICIMLERI[self.bicim.min(3)].replace('N', "1")
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Belge {
    pub paragraflar: Vec<Paragraf>,
    /// DOCX'ten açıldıysa özgün paket (korumalı kayıt için).
    pub kaynak: Option<Rc<Kaynak>>,
    pub ust: Bilgi,
    pub alt: Bilgi,
}

impl Default for Belge {
    /// Boş belge bile bir paragraf içerir: imlecin duracağı yer.
    fn default() -> Self {
        Belge { paragraflar: vec![Paragraf::default()], kaynak: None, ust: Bilgi::default(), alt: Bilgi::default() }
    }
}

impl Belge {
    pub fn yeni(mut paragraflar: Vec<Paragraf>) -> Self {
        if paragraflar.is_empty() {
            paragraflar.push(Paragraf::default());
        }
        Belge { paragraflar, kaynak: None, ust: Bilgi::default(), alt: Bilgi::default() }
    }

    /// Görünen içerik (testlerde özgün XML'siz karşılaştırma için).
    #[cfg(test)]
    pub fn gorunen(&self) -> Vec<(Imza, Tur)> {
        self.paragraflar.iter().map(|p| (p.imza(), p.tur)).collect()
    }

    /// Korunan içeriğin özeti ("2 tablo, 3 korumalı paragraf"); yoksa `None`.
    pub fn korunan_ozeti(&self) -> Option<String> {
        // Yazıt'ın kendisinin gösterdiği bloklar (resim, sayfa sonu, çizgi) sayılmaz.
        let blok = self.paragraflar.iter().filter(|p| p.tur == Tur::Blok && p.blok == BlokTuru::Genel).count();
        let kilitli = self.paragraflar.iter().filter(|p| p.tur == Tur::Kilitli).count();
        let mut parcalar = Vec::new();
        if blok > 0 {
            parcalar.push(format!("{blok} blok (tablo vb.)"));
        }
        if kilitli > 0 {
            parcalar.push(format!("{kilitli} korumalı paragraf"));
        }
        (!parcalar.is_empty()).then(|| parcalar.join(", "))
    }

    /// Düz metin: her satır bir paragraf.
    pub fn duz_metinden(metin: &str) -> Self {
        let metin = metin.strip_prefix('\u{feff}').unwrap_or(metin);
        Belge::yeni(metin.lines().map(Paragraf::yeni).collect())
    }

    pub fn duz_metin(&self) -> String {
        let mut s = String::new();
        for p in &self.paragraflar {
            if p.stil == Stil::Madde {
                s.push_str("• ");
            }
            s.push_str(&p.harf);
            s.push_str(&p.metin);
            if let Some(n) = &p.nesne {
                s.push_str(&n.duz_metin());
            }
            s.push('\n');
        }
        s
    }

    pub fn sayac(&self) -> Sayac {
        let mut sayac = Sayac::default();
        for p in &self.paragraflar {
            sayac.karakter += p.harf.chars().count() + p.metin.chars().count();
            sayac.kelime += format!("{}{}", p.harf, p.metin).split_whitespace().count();
        }
        sayac
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Sayac {
    pub kelime: usize,
    pub karakter: usize,
}

/// `bayt` konumunu `metin` içinde geçerli bir karakter sınırına çeker.
pub fn sinira_cek(metin: &str, bayt: usize) -> usize {
    let mut b = bayt.min(metin.len());
    while !metin.is_char_boundary(b) {
        b -= 1;
    }
    b
}

/// Paragrafı `bayt` konumundan ikiye böler; ikinci yarı ardıl biçimini alır.
/// Paragrafın başında bölünürse biçim yeni (üstteki boş) paragrafa geçmez:
/// başlığın önüne boş satır açmak başlığı korur.
pub fn bol(p: &Paragraf, bayt: usize) -> (Paragraf, Paragraf) {
    let b = sinira_cek(&p.metin, bayt);
    if b == 0 && !p.metin.is_empty() {
        let ust = Paragraf { metin: String::new(), ..p.ardil() };
        return (ust, p.clone());
    }
    let ilk = Paragraf { metin: p.metin[..b].to_string(), ..p.clone() };
    let ikinci = Paragraf { metin: p.metin[b..].to_string(), ..p.ardil() };
    (ilk, ikinci)
}

/// `alt` paragrafını `ust` paragrafın sonuna ekler. Dönen değer birleşen
/// metindeki ek yerinin bayt konumu (imleç oraya konur).
pub fn birlestir(ust: &Paragraf, alt: &Paragraf) -> (Paragraf, usize) {
    let ek_yeri = ust.metin.len();
    let ust_bos = ust.metin.is_empty() && ust.harf.is_empty();
    let mut p = if ust_bos { alt.clone() } else { ust.clone() };
    // Alttakinin büyük harfi sıradan metne döner.
    p.metin = if ust_bos { alt.metin.clone() } else { format!("{}{}{}", ust.metin, alt.harf, alt.metin) };
    // Silinen paragrafın özgünü ek olarak kalır: yer imleri kaybolmasın.
    let (kalan, giden) = if ust.metin.is_empty() { (alt, ust) } else { (ust, alt) };
    p.ozgun = kalan.ozgun.iter().chain(giden.ozgun.iter()).cloned().collect();
    (p, ek_yeri)
}

/// Bayt konumundaki (ya da hemen solundaki) kelimenin bayt aralığı; kelime
/// yoksa boş aralık. Uzun basışta parmağın altındaki kelimeyi seçmek için.
pub fn kelime_araligi(metin: &str, bayt: usize) -> (usize, usize) {
    let bayt = sinira_cek(metin, bayt);
    let harf = |c: char| c.is_alphanumeric() || c == '_' || c == '\'' || c == '’';
    let bas = metin[..bayt]
        .char_indices()
        .rev()
        .take_while(|&(_, c)| harf(c))
        .last()
        .map_or(bayt, |(i, _)| i);
    let son = metin[bayt..]
        .char_indices()
        .find(|&(_, c)| !harf(c))
        .map_or(metin.len(), |(i, _)| bayt + i);
    (bas, son)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bolme_ve_birlestirme() {
        let p = Paragraf { metin: "Merhaba dünya".into(), kalin: true, ..Default::default() };
        let (a, b) = bol(&p, 8);
        assert_eq!(a.metin, "Merhaba ");
        assert_eq!(b.metin, "dünya");
        assert!(b.kalin);
        let (c, yer) = birlestir(&a, &b);
        assert_eq!(c, p);
        assert_eq!(yer, 8);
    }

    #[test]
    fn karakter_ortasindan_bolme() {
        let p = Paragraf::yeni("ğü");
        let (a, b) = bol(&p, 1); // 'ğ' iki bayt
        assert_eq!(a.metin, "");
        assert_eq!(b.metin, "ğü");
    }

    #[test]
    fn basliktan_sonra_normal() {
        let p = Paragraf { metin: "Giriş".into(), stil: Stil::Baslik1, hiza: Hiza::Orta, ..Default::default() };
        let (a, b) = bol(&p, p.metin.len());
        assert_eq!(a.stil, Stil::Baslik1);
        assert_eq!(b.stil, Stil::Normal);
        assert_eq!(b.hiza, Hiza::Sol);
        // Başında Enter: başlık aşağı kayar, üstte normal boş satır.
        let (ust, alt) = bol(&p, 0);
        assert_eq!(ust.stil, Stil::Normal);
        assert_eq!(alt, p);
    }

    #[test]
    fn bos_paragrafa_birlestirme_alttakinin_bicimini_alir() {
        let ust = Paragraf::default();
        let alt = Paragraf { metin: "x".into(), stil: Stil::Alinti, ..Default::default() };
        let (p, yer) = birlestir(&ust, &alt);
        assert_eq!(p, alt);
        assert_eq!(yer, 0);
    }

    #[test]
    fn duz_metin_ve_sayac() {
        let b = Belge::duz_metinden("\u{feff}bir iki\r\nüç\n");
        assert_eq!(b.paragraflar.len(), 2);
        assert_eq!(b.paragraflar[0].metin, "bir iki");
        assert_eq!(b.sayac(), Sayac { kelime: 3, karakter: 9 });
        assert_eq!(Belge::duz_metinden("").paragraflar.len(), 1);
    }

    #[test]
    fn kelime_araligi_turkce() {
        let m = "Merhaba güzel dünya.";
        assert_eq!(kelime_araligi(m, 0), (0, 7));
        assert_eq!(kelime_araligi(m, 10), (8, 14)); // "güzel" içinde (ü iki bayt)
        assert_eq!(kelime_araligi(m, 7), (0, 7)); // kelime sonundaki boşluk
        assert_eq!(&m[kelime_araligi(m, 18).0..kelime_araligi(m, 18).1], "dünya");
        assert_eq!(kelime_araligi("  ", 1), (1, 1));
        assert_eq!(kelime_araligi("", 0), (0, 0));
    }
}
