//! Belge modeli: paragraf listesi; paragraf düzeyinde stil ve hiza, karakter
//! düzeyinde biçim ([`Dilim`]: metnin ardışık parçaları ve [`Bicim`]leri).
//!
//! Korumalı düzenleme: DOCX'ten gelen her paragraf özgün XML'ini ([`Ozgun`])
//! taşır. Yazıt'ın gösteremediği içerik (tablo, resim, köprü, karışık biçim…)
//! [`Tur::Blok`] ya da [`Tur::Kilitli`] olarak salt okunur kalır ve kaydederken
//! olduğu gibi geri yazılır; değişmeyen paragraf da birebir yazılır.

use bacak_sdk::dil::{tr, trf};
use std::rc::Rc;
use crate::cizim::Cizgi;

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
    /// Yazıt'ın düzenlediği tablo ([`crate::cizelge::Tablo`]).
    Tablo,
    /// Bölüm sonu: özgün XML'i önceki bölümün `w:sectPr`'si ([`crate::bolum`]).
    BolumSonu,
}

/// Bölümün nasıl başladığı (`w:type`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum BolumTuru {
    #[default]
    SonrakiSayfa,
    Surekli,
    CiftSayfa,
    TekSayfa,
}

impl BolumTuru {
    pub const HEPSI: [BolumTuru; 4] = [BolumTuru::SonrakiSayfa, BolumTuru::Surekli, BolumTuru::CiftSayfa, BolumTuru::TekSayfa];

    pub fn word(self) -> &'static str {
        match self {
            BolumTuru::SonrakiSayfa => "nextPage",
            BolumTuru::Surekli => "continuous",
            BolumTuru::CiftSayfa => "evenPage",
            BolumTuru::TekSayfa => "oddPage",
        }
    }

    /// `nextColumn` sürekli sayılır (sütun sonu gibi; sayfa açmaz).
    pub fn wordden(s: &str) -> BolumTuru {
        match s {
            "continuous" | "nextColumn" => BolumTuru::Surekli,
            "evenPage" => BolumTuru::CiftSayfa,
            "oddPage" => BolumTuru::TekSayfa,
            _ => BolumTuru::SonrakiSayfa,
        }
    }

    pub fn ad(self) -> &'static str {
        match self {
            BolumTuru::SonrakiSayfa => tr("Sonraki sayfa"),
            BolumTuru::Surekli => tr("Sürekli"),
            BolumTuru::CiftSayfa => tr("Çift sayfa"),
            BolumTuru::TekSayfa => tr("Tek sayfa"),
        }
    }

    pub fn yeni_sayfa(self) -> bool {
        self != BolumTuru::Surekli
    }
}

impl BlokTuru {
    pub fn sira(self) -> i32 {
        match self {
            BlokTuru::Genel => 0,
            BlokTuru::SayfaSonu => 1,
            BlokTuru::Cizgi => 2,
            BlokTuru::Resim => 3,
            BlokTuru::Nesne => 4,
            BlokTuru::Tablo => 5,
            BlokTuru::BolumSonu => 6,
        }
    }

    pub fn sira_ile(i: i32) -> BlokTuru {
        match i {
            1 => BlokTuru::SayfaSonu,
            2 => BlokTuru::Cizgi,
            3 => BlokTuru::Resim,
            4 => BlokTuru::Nesne,
            5 => BlokTuru::Tablo,
            6 => BlokTuru::BolumSonu,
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

// Boyutlar NaN olmaz.
impl Eq for Resim {}

impl Resim {
    /// En çok `en` genişliğe orantılı küçültülmüş boyut.
    pub fn sigdir(&self, en: f32) -> (f32, f32) {
        let k = (en / self.en.max(1.0)).min(1.0);
        (self.en * k, self.boy * k)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct YeniResim {
    /// `word/media/` altındaki ad.
    pub ad: String,
    pub icerik_turu: String,
}

/// Word'ün vurgu (fosforlu kalem) renkleri: (DOCX adı, RGB, Türkçe ad).
// dil: tablo
pub const VURGULAR: [(&str, u32, &str); 8] = [
    ("yellow", 0xffff00, "Sarı"),
    ("green", 0x00ff00, "Yeşil"),
    ("cyan", 0x00ffff, "Turkuaz"),
    ("magenta", 0xff00ff, "Pembe"),
    ("red", 0xff0000, "Kırmızı"),
    ("blue", 0x0000ff, "Mavi"),
    ("lightGray", 0xc0c0c0, "Gri"),
    ("darkYellow", 0x808000, "Koyu sarı"),
];

/// Üst/alt simge.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Dikey {
    #[default]
    Normal,
    Ust,
    Alt,
}

/// Karakter biçimi. `None` alanlar paragraf stilinden gelir (başlık kalın,
/// alıntı italik, punto stilin boyu).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Bicim {
    pub kalin: Option<bool>,
    pub italik: Option<bool>,
    pub alti: bool,
    pub ustu: bool,
    /// RGB.
    pub renk: Option<u32>,
    /// [`VURGULAR`] sırası.
    pub vurgu: Option<u8>,
    /// Yarım punto (DOCX `w:sz`): 22 = 11 pt.
    pub punto: Option<u16>,
    pub yazi_tipi: Option<Rc<str>>,
    pub dikey: Dikey,
    /// DOCX'teki özgün `w:rPr` çocukları: modelin tutmadığı özellikler
    /// (tema yazı tipi, harf aralığı, dil…) yazılırken korunur.
    pub ozgun: Option<Rc<Vec<(String, String)>>>,
    /// Köprü (dış adres ya da yer imi).
    pub kopru: Option<Rc<Kopru>>,
    /// Satır içi alan (dipnot başvurusu, numara, çapraz referans): metni
    /// Yazıt günceller, tek parça silinir.
    pub alan: Option<Rc<Alan>>,
    /// Değişiklik izleme: eklenen ya da silinen (silinen metin üstü çizili
    /// görünür, kabul edilince gider).
    pub iz: Option<Rc<Iz>>,
    /// Bağlı olduğu yorumun kimliği ([`Yorum::kimlik`]).
    pub yorum: Option<u32>,
    /// İzlenen biçim değişikliği: önceki biçim (DOCX `w:rPrChange`).
    pub bicim_izi: Option<Rc<BicimIzi>>,
}

/// İzlenen biçim değişikliği.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BicimIzi {
    pub yazar: String,
    pub tarih: String,
    /// Değişiklikten önceki biçim (izsiz).
    pub onceki: Bicim,
}

/// İzlenen paragraf biçimi değişikliği: önceki stil ve hizalama (`w:pPrChange`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParIzi {
    pub yazar: String,
    pub tarih: String,
    pub stil: Stil,
    pub hiza: Hiza,
    /// Okunan `w:pPrChange` öğesi (birebir yazılır).
    pub ham: Option<String>,
}

impl Bicim {
    /// İz, yorum ve biçim izi çıkarılmış hali (biçim karşılaştırması).
    pub fn temiz(&self) -> Bicim {
        Bicim { iz: None, yorum: None, bicim_izi: None, ..self.clone() }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IzTuru {
    Ekleme,
    Silme,
}

/// İzlenen değişiklik (DOCX `w:ins`/`w:del`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Iz {
    pub tur: IzTuru,
    pub yazar: String,
    /// ISO 8601 (`2026-12-09T10:00:00Z`); bilinmiyorsa boş.
    pub tarih: String,
    /// Okunan `w:id` (yazarken korunur).
    pub kimlik: Option<String>,
}

impl Iz {
    pub fn yeni(tur: IzTuru, yazar: &str, tarih: &str) -> Rc<Iz> {
        Rc::new(Iz { tur, yazar: yazar.to_string(), tarih: tarih.to_string(), kimlik: None })
    }
}

/// Yorum (DOCX `w:comment`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Yorum {
    pub kimlik: u32,
    pub yazar: String,
    pub bas_harf: String,
    pub tarih: String,
    pub metin: String,
    /// Okunan `w:comment` öğesi: metin değişmediyse birebir yazılır.
    pub ozgun: Option<(String, String)>,
    /// Yanıtladığı yorum (yanıtın metne kendi bağı yoktur).
    pub ust: Option<u32>,
    /// Çözüldü olarak işaretlendi.
    pub cozuldu: bool,
    /// Yorumun son paragrafının `w14:paraId`'si (yanıt/çözüldü bağı).
    pub para_id: Option<String>,
}

impl Yorum {
    /// Okunduğundan beri değişmedi.
    pub fn ozgun_xml(&self) -> Option<&str> {
        self.ozgun.as_ref().filter(|(m, _)| *m == self.metin).map(|(_, x)| x.as_str())
    }
}

/// Köprü: `adres` doluysa dış adres, değilse belgedeki `yer_imi`.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Kopru {
    pub adres: String,
    pub yer_imi: String,
    /// Okunan köprünün ilişki kimliği (adres değişmediyse korunur).
    pub rid: Option<String>,
}

/// Satır içi alan. `kimlik` her alanı tekil yapar (yan yana iki dipnot
/// başvurusu tek dilimde birleşmesin).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Alan {
    pub kimlik: u64,
    pub tur: AlanTuru,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AlanTuru {
    /// Dipnot ya da (`son`) son not.
    Not(Not),
    /// Resim yazısı numarası (`SEQ etiket`); `kod` özgün yönerge.
    Sira { etiket: String, kod: String },
    /// Çapraz referans (`REF yer_imi`).
    Basvuru { yer_imi: String, kod: String },
    /// Satır içi küçük resim (metindeki karşılığı [`RESIM_KARAKTERI`]).
    Resim(Rc<Resim>),
}

pub const RESIM_KARAKTERI: char = '\u{fffc}';

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Not {
    pub son: bool,
    /// Notun metni (satırlar = paragraflar).
    pub metin: String,
    /// Okunan notun DOCX kimliği ve özgün öğesi: metin değişmediyse o yazılır.
    pub kimlik: Option<i32>,
    pub ozgun_metin: Option<String>,
    pub ham: Option<Rc<str>>,
}

impl Alan {
    pub fn yeni(tur: AlanTuru) -> Rc<Alan> {
        use std::sync::atomic::{AtomicU64, Ordering};
        static SAYAC: AtomicU64 = AtomicU64::new(1);
        Rc::new(Alan { kimlik: SAYAC.fetch_add(1, Ordering::Relaxed), tur })
    }

    pub fn not(&self) -> Option<&Not> {
        match &self.tur {
            AlanTuru::Not(n) => Some(n),
            _ => None,
        }
    }
}

impl Bicim {
    /// Ekranda kalın mı (stilin kendi kalınlığıyla).
    pub fn kalin_mi(&self, stil: Stil) -> bool {
        self.kalin.unwrap_or(stil.baslik_mi())
    }

    pub fn italik_mi(&self, stil: Stil) -> bool {
        self.italik.unwrap_or(stil == Stil::Alinti)
    }

    /// Kalınlığı `acik` yapar; stilin varsayılanıyla aynıysa açık değer tutulmaz.
    pub fn kalin_yap(&mut self, acik: bool, stil: Stil) {
        self.kalin = if acik == stil.baslik_mi() { None } else { Some(acik) };
    }

    pub fn italik_yap(&mut self, acik: bool, stil: Stil) {
        self.italik = if acik == (stil == Stil::Alinti) { None } else { Some(acik) };
    }
}

/// Paragraf metninin aynı biçimli ardışık parçası (bayt uzunluğu).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Dilim {
    pub uzunluk: usize,
    pub bicim: Bicim,
}

/// Paragrafın içe aktarıldığı andaki görünür hali: kayıtta bununla aynıysa
/// özgün XML birebir yazılır.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Imza {
    pub metin: String,
    pub stil: Stil,
    pub hiza: Hiza,
    pub dilimler: Vec<Dilim>,
    pub harf: String,
    pub buyuk: u8,
    pub murekkep: Vec<Rc<Cizgi>>,
    pub aralik: Aralik,
    pub yer_imleri: Vec<String>,
    pub isaret: Option<Rc<Iz>>,
    pub par_izi: Option<Rc<ParIzi>>,
    pub liste: Option<Liste>,
    pub kenarlik: Option<Kenarlik>,
}

/// Paragraf kenarlığı ve gölgelendirmesi (Word w:pBdr, w:shd). Aynı
/// kenarlıklı ardışık paragraflar tek kutuda birleşir.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Hash)]
pub struct Kenarlik {
    /// Bit 0 üst, 1 alt, 2 sol, 3 sağ.
    pub kenarlar: u8,
    /// 0xRRGGBB
    pub renk: u32,
    /// Çizgi kalınlığı, punto/8 (Word w:sz; 4 = 0,5 pt).
    pub kalinlik: u8,
    /// Dolgu rengi.
    pub golge: Option<u32>,
}

pub const UST: u8 = 1;
pub const ALT: u8 = 2;
pub const SOL: u8 = 4;
pub const SAG: u8 = 8;

/// Liste paragrafı (stil `Madde`): şema 0 madde işareti, 1.. numara
/// şemaları ([`crate::liste::SEMALAR`]); düzey 0–8; aynı gruptaki
/// paragraflar birlikte numaralanır (Word'deki w:numId).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Hash)]
pub struct Liste {
    pub sema: u8,
    pub duzey: u8,
    pub grup: u32,
}

/// Paragraf girintileri ve aralıkları (twip). `None`: belgedeki stilden
/// (Yazıt'ta stilin ekrandaki öntanımı).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Aralik {
    pub sol: Option<i32>,
    pub sag: Option<i32>,
    pub once: Option<u32>,
    pub sonra: Option<u32>,
    pub satir: Option<Satir>,
    /// İlk satır girintisi; eksi değer asılı girinti (ilk satır soldan taşar).
    pub ilk: Option<i32>,
}

/// Sekme durağının hizası.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DurakTuru {
    #[default]
    Sol,
    Orta,
    /// Ondalık durak da böyle hizalanır.
    Sag,
}

/// Sekme durağı (DOCX `w:tab`); konum yazı alanının solundan, twip.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Durak {
    pub konum: i32,
    pub tur: DurakTuru,
}

/// Satır aralığı (Word w:spacing w:line/w:lineRule).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Satir {
    /// Tek satırın katı, 240'ta (276 = 1,15).
    Kat(u32),
    /// Tam yükseklik (twip).
    Tam(u32),
    /// En az (twip).
    EnAz(u32),
}

impl Satir {
    /// Yazı boyuna göre satır yüksekliği katsayısı (`tek`: tek satırın katsayısı).
    pub fn katsayi(s: Option<Satir>, tek: f32, boy_px: f32) -> f32 {
        let px = |tw: u32| tw as f32 / 15.0 / boy_px.max(1.0);
        match s {
            None => tek,
            Some(Satir::Kat(k)) => tek * k.clamp(60, 2400) as f32 / 240.0,
            Some(Satir::Tam(tw)) => px(tw).max(0.3),
            Some(Satir::EnAz(tw)) => px(tw).max(tek),
        }
    }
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
    /// Metnin biçim parçaları; uzunlukları toplamı `metin.len()`. Boş
    /// paragrafta tek, sıfır uzunluklu dilim yazılacak metnin biçimini taşır.
    pub dilimler: Vec<Dilim>,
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
    /// Çizim sekmesinin kalem izleri (paragrafa bağlı).
    pub murekkep: Vec<Rc<Cizgi>>,
    /// Sol/sağ girinti, öncesinde/sonrasında boşluk.
    pub aralik: Aralik,
    /// Yazıt'ta eklenen yer imleri (paragrafın tamamı; resim yazısında
    /// etiket ve numara).
    pub yer_imleri: Vec<String>,
    /// ODT'den gelen, Yazıt'ın gösteremediği öğe (tablo, içindekiler,
    /// çizim): ODT'ye kaydederken olduğu gibi yazılır.
    pub odf: Option<Rc<OdfHam>>,
    /// Düzenlenebilir tablo (blok `Tablo`).
    pub tablo: Option<Rc<crate::cizelge::Tablo>>,
    /// Paragraf işareti izlenen değişiklik (eklenen/silinen paragraf sonu).
    pub isaret: Option<Rc<Iz>>,
    /// İzlenen stil/hizalama değişikliği.
    pub par_izi: Option<Rc<ParIzi>>,
    /// Liste ayrıntısı (yalnız stil `Madde` iken anlamlı; yoksa düz madde).
    pub liste: Option<Liste>,
    pub kenarlik: Option<Kenarlik>,
    /// Sekme durakları, konuma göre sıralı (boşsa 1,27 cm'de bir).
    pub duraklar: Vec<Durak>,
}

/// ODT'deki özgün öğe ve ihtiyaç duyduğu otomatik stiller, paket dosyaları.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct OdfHam {
    /// Öğenin XML'i (standart ODF önekleriyle).
    pub xml: String,
    /// Başvurduğu otomatik stiller: (ad, XML).
    pub stiller: Vec<(String, String)>,
    /// Gömülü dosyalar (nesneler): (paket yolu, veri, ortam türü).
    pub dosyalar: Vec<(String, Vec<u8>, String)>,
}

impl Paragraf {
    pub fn yeni(metin: impl Into<String>) -> Self {
        let metin: String = metin.into();
        Paragraf { dilimler: vec![Dilim { uzunluk: metin.len(), bicim: Bicim::default() }], metin, ..Default::default() }
    }

    /// Tek biçimli paragraf.
    #[cfg(test)]
    pub fn bicimli(metin: impl Into<String>, bicim: Bicim) -> Self {
        let metin: String = metin.into();
        Paragraf { dilimler: vec![Dilim { uzunluk: metin.len(), bicim }], metin, ..Default::default() }
    }

    /// Dilimleri bayt aralıklarıyla gezer.
    pub fn araliklar(&self) -> impl Iterator<Item = (std::ops::Range<usize>, &Bicim)> {
        let mut bas = 0;
        self.dilimler.iter().map(move |d| {
            let r = bas..bas + d.uzunluk;
            bas += d.uzunluk;
            (r, &d.bicim)
        })
    }

    /// Dilimleri metinle tutarlı yapar: eksik/fazla uzunluk düzeltilir, aynı
    /// biçimli komşular birleşir, boş dilimler atılır (boş paragrafta biri kalır).
    pub fn duzelt(&mut self) {
        let toplam: usize = self.dilimler.iter().map(|d| d.uzunluk).sum();
        let n = self.metin.len();
        if toplam < n {
            match self.dilimler.last_mut() {
                Some(d) => d.uzunluk += n - toplam,
                None => self.dilimler.push(Dilim { uzunluk: n, bicim: Bicim::default() }),
            }
        } else if toplam > n {
            let mut fazla = toplam - n;
            for d in self.dilimler.iter_mut().rev() {
                let k = fazla.min(d.uzunluk);
                d.uzunluk -= k;
                fazla -= k;
                if fazla == 0 {
                    break;
                }
            }
        }
        let ilk = self.dilimler.first().map(|d| d.bicim.clone()).unwrap_or_default();
        let mut yeni: Vec<Dilim> = Vec::with_capacity(self.dilimler.len());
        for d in self.dilimler.drain(..) {
            if d.uzunluk == 0 {
                continue;
            }
            match yeni.last_mut() {
                Some(o) if o.bicim == d.bicim => o.uzunluk += d.uzunluk,
                _ => yeni.push(d),
            }
        }
        if yeni.is_empty() {
            yeni.push(Dilim { uzunluk: 0, bicim: ilk });
        }
        self.dilimler = yeni;
    }

    /// `bayt` konumunda yazılacak metnin biçimi: solundaki karakterinki
    /// (paragraf başında ilk dilimin).
    pub fn bicim_konumda(&self, bayt: usize) -> Bicim {
        let mut son = None;
        for (r, b) in self.araliklar() {
            if bayt > r.start && bayt <= r.end {
                return b.clone();
            }
            son.get_or_insert(b);
        }
        son.cloned().unwrap_or_default()
    }

    /// Dilimleri `bayt` konumunda ikiye ayırır (sınırda bir şey yapmaz).
    fn ayir(&mut self, bayt: usize) {
        let mut bas = 0;
        for k in 0..self.dilimler.len() {
            let son = bas + self.dilimler[k].uzunluk;
            if bayt > bas && bayt < son {
                let mut ikinci = self.dilimler[k].clone();
                ikinci.uzunluk = son - bayt;
                self.dilimler[k].uzunluk = bayt - bas;
                self.dilimler.insert(k + 1, ikinci);
                return;
            }
            bas = son;
        }
    }

    /// `bayt` konumuna `biçim`le metin koyar.
    pub fn araya(&mut self, bayt: usize, ek: &str, bicim: &Bicim) {
        let bayt = sinira_cek(&self.metin, bayt);
        if ek.is_empty() {
            return;
        }
        self.ayir(bayt);
        let mut bas = 0;
        let mut yer = self.dilimler.len();
        for (k, d) in self.dilimler.iter().enumerate() {
            if bas >= bayt {
                yer = k;
                break;
            }
            bas += d.uzunluk;
        }
        self.metin.insert_str(bayt, ek);
        self.dilimler.insert(yer, Dilim { uzunluk: ek.len(), bicim: bicim.clone() });
        self.duzelt();
    }

    /// Bayt aralığını siler. Paragraf boşalırsa silinen ilk karakterin biçimi kalır.
    pub fn aralik_sil(&mut self, r: std::ops::Range<usize>) {
        let (a, b) = self.alana_genislet(r);
        if a >= b {
            return;
        }
        let kalan = self.bicim_konumda(a + 1);
        self.ayir(a);
        self.ayir(b);
        let mut bas = 0;
        for d in &mut self.dilimler {
            let son = bas + d.uzunluk;
            if bas >= a && son <= b {
                d.uzunluk = 0;
            }
            bas = son;
        }
        self.metin.replace_range(a..b, "");
        if self.metin.is_empty() {
            self.dilimler = vec![Dilim { uzunluk: 0, bicim: kalan }];
        }
        self.duzelt();
    }

    /// Aralık bir alanın içine düşüyorsa alanın tamamına genişler.
    pub fn alana_genislet(&self, r: std::ops::Range<usize>) -> (usize, usize) {
        let (mut a, mut b) = (sinira_cek(&self.metin, r.start), sinira_cek(&self.metin, r.end.max(r.start)));
        if a >= b {
            return (a, b);
        }
        for (d, bc) in self.araliklar() {
            if bc.alan.is_some() && d.start < b && d.end > a {
                a = a.min(d.start);
                b = b.max(d.end);
            }
        }
        (a, b)
    }

    /// `bayt`ta yazılacak metnin biçimi: alan sürmez; köprü yalnız köprünün
    /// içinde yazılırsa sürer.
    pub fn yazma_bicimi(&self, bayt: usize) -> Bicim {
        let mut bc = self.bicim_konumda(bayt);
        // Notun üst simgesi ardından yazılana geçmez.
        if bc.alan.take().is_some_and(|a| a.not().is_some()) {
            bc.dikey = Dikey::Normal;
        }
        if bc.kopru.is_some() {
            let sonraki = self.metin[bayt.min(self.metin.len())..].chars().next().map(|c| self.bicim_konumda(bayt + c.len_utf8()));
            if sonraki.and_then(|s| s.kopru) != bc.kopru {
                bc.kopru = None;
            }
        }
        bc
    }

    /// Aralıktaki dilimlerin biçimini değiştirir.
    pub fn bicim_uygula(&mut self, r: std::ops::Range<usize>, f: &dyn Fn(&mut Bicim)) {
        if self.metin.is_empty() {
            self.dilimler.iter_mut().for_each(|d| f(&mut d.bicim));
            return;
        }
        let (a, b) = (sinira_cek(&self.metin, r.start), sinira_cek(&self.metin, r.end));
        if a >= b {
            return;
        }
        self.ayir(a);
        self.ayir(b);
        let mut bas = 0;
        for d in &mut self.dilimler {
            let son = bas + d.uzunluk;
            if bas >= a && son <= b {
                f(&mut d.bicim);
            }
            bas = son;
        }
        self.duzelt();
    }

    /// Aralıktaki her dilim koşulu sağlıyor mu (boş aralıkta konumdaki biçim).
    pub fn hepsi(&self, r: std::ops::Range<usize>, f: &dyn Fn(&Bicim) -> bool) -> bool {
        if r.start >= r.end {
            return f(&self.bicim_konumda(r.start));
        }
        self.araliklar().filter(|(d, _)| d.start < r.end && d.end > r.start).all(|(_, b)| f(b))
    }

    /// Aralığın kopyası (metin ve dilimler).
    pub fn kes(&self, r: std::ops::Range<usize>) -> Paragraf {
        let (a, b) = (sinira_cek(&self.metin, r.start), sinira_cek(&self.metin, r.end.max(r.start)));
        // Kalem izleri paragrafın kendisinde kalır, parçaya geçmez.
        let mut p = Paragraf {
            metin: self.metin[a..b].to_string(),
            dilimler: Vec::new(),
            murekkep: Vec::new(),
            yer_imleri: Vec::new(),
            ..self.clone()
        };
        for (d, bicim) in self.araliklar() {
            let (s, e) = (d.start.max(a), d.end.min(b));
            if s < e {
                p.dilimler.push(Dilim { uzunluk: e - s, bicim: bicim.clone() });
            }
        }
        if p.dilimler.is_empty() {
            p.dilimler.push(Dilim { uzunluk: 0, bicim: self.bicim_konumda(a) });
        }
        p.duzelt();
        p
    }

    /// Başka paragrafın metnini ve dilimlerini sona ekler.
    pub fn sona_ekle(&mut self, diger: &Paragraf) {
        if diger.metin.is_empty() {
            return;
        }
        if self.metin.is_empty() {
            self.dilimler.clear();
        }
        self.metin.push_str(&diger.metin);
        self.dilimler.extend(diger.dilimler.iter().cloned());
        self.duzelt();
    }

    /// Yazıt'ta eklenen blok: özgün XML'i kendisi üretilir.
    pub fn yeni_blok(blok: BlokTuru, ham: String, resim: Option<Rc<Resim>>) -> Paragraf {
        let etiket = match blok {
            BlokTuru::SayfaSonu => tr("Sayfa sonu"),
            BlokTuru::Cizgi => tr("Yatay çizgi"),
            BlokTuru::Resim => tr("Resim"),
            BlokTuru::Nesne => tr("Nesne"),
            BlokTuru::Tablo => tr("Tablo"),
            BlokTuru::BolumSonu => tr("Bölüm sonu"),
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
            dilimler: self.dilimler.clone(),
            harf: self.harf.clone(),
            buyuk: self.buyuk,
            murekkep: self.murekkep.clone(),
            aralik: self.aralik,
            yer_imleri: self.yer_imleri.clone(),
            isaret: self.isaret.clone(),
            par_izi: self.par_izi.clone(),
            liste: self.liste_bilgisi(),
            kenarlik: self.kenarlik,
        }
    }

    /// `bayt`taki karakterin izi (soldaki değil, sağdaki karakter).
    pub fn iz_konumda(&self, bayt: usize) -> Option<&Rc<Iz>> {
        self.araliklar().find(|(r, _)| bayt >= r.start && bayt < r.end).and_then(|(_, b)| b.iz.as_ref())
    }

    /// İzli silme: aralıktaki metin silindi diye işaretlenir; `yazar`ın
    /// izlenen eklemesi gerçekten silinir. Aralığın yeni sonunu döndürür.
    pub fn izli_sil(&mut self, r: std::ops::Range<usize>, silme: &Rc<Iz>) -> usize {
        let (a, b) = self.alana_genislet(r);
        if a >= b {
            return b;
        }
        let parcalar: Vec<(std::ops::Range<usize>, Option<Rc<Iz>>)> = self
            .araliklar()
            .filter(|(d, _)| d.start < b && d.end > a)
            .map(|(d, bc)| (d.start.max(a)..d.end.min(b), bc.iz.clone()))
            .collect();
        let mut son = b;
        for (d, iz) in parcalar.into_iter().rev() {
            match iz {
                Some(i) if i.tur == IzTuru::Ekleme && i.yazar == silme.yazar => {
                    son -= d.len();
                    self.aralik_sil(d);
                }
                Some(i) if i.tur == IzTuru::Silme => {}
                _ => self.bicim_uygula(d, &|bc| bc.iz = Some(silme.clone())),
            }
        }
        son
    }

    /// Aralıktaki izleri kabul eder (`kabul`) ya da reddeder. Değiştiyse `true`.
    pub fn izleri_coz(&mut self, r: std::ops::Range<usize>, kabul: bool) -> bool {
        let parcalar: Vec<(std::ops::Range<usize>, IzTuru)> = self
            .araliklar()
            .filter(|(d, bc)| d.start < r.end.max(r.start + 1) && d.end > r.start && bc.iz.is_some())
            .map(|(d, bc)| (d, bc.iz.as_ref().map(|i| i.tur).expect("iz")))
            .collect();
        // Önce biçim izleri (silmeler aralıkları kaydırmadan).
        let son = r.end.max(r.start + 1).min(self.metin.len());
        let bicimli = self.araliklar().any(|(d, bc)| d.start < son && d.end > r.start && bc.bicim_izi.is_some());
        if bicimli {
            if kabul {
                self.bicim_uygula(r.start..son, &|bc| bc.bicim_izi = None);
            } else {
                self.bicim_uygula(r.start..son, &|bc| {
                    if let Some(iz) = bc.bicim_izi.take() {
                        let mut eski = iz.onceki.clone();
                        eski.iz = bc.iz.take();
                        eski.yorum = bc.yorum;
                        eski.kopru = bc.kopru.take();
                        eski.alan = bc.alan.take();
                        *bc = eski;
                    }
                });
            }
        }
        for (d, tur) in parcalar.iter().rev() {
            if (tur == &IzTuru::Ekleme) == kabul {
                self.bicim_uygula(d.clone(), &|bc| bc.iz = None);
            } else {
                self.aralik_sil(d.clone());
            }
        }
        !parcalar.is_empty() || bicimli
    }

    /// Paragraf biçimi izini çözer (ret önceki stile/hizaya döndürür).
    pub fn par_izi_coz(&mut self, kabul: bool) -> bool {
        let Some(iz) = self.par_izi.take() else { return false };
        if !kabul {
            self.stil = iz.stil;
            self.hiza = iz.hiza;
        }
        true
    }

    /// Paragrafta izlenen değişiklik var mı.
    pub fn izli_mi(&self) -> bool {
        self.isaret.is_some() || self.par_izi.is_some() || self.dilimler.iter().any(|d| d.bicim.iz.is_some() || d.bicim.bicim_izi.is_some())
    }

    /// Silinmiş (üstü çizili kalan) metin var mı.
    fn silinmis_var(&self) -> bool {
        self.dilimler.iter().any(|d| d.bicim.iz.as_ref().is_some_and(|i| i.tur == IzTuru::Silme))
    }

    /// Silinmiş metin çıkarılmış hali (düz metin dışa aktarımı, sayım).
    pub fn gorunen_metin(&self) -> String {
        if !self.silinmis_var() {
            return self.metin.clone();
        }
        self.araliklar()
            .filter(|(_, b)| !b.iz.as_ref().is_some_and(|i| i.tur == IzTuru::Silme))
            .map(|(r, _)| &self.metin[r])
            .collect()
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
        let harf = std::mem::take(&mut self.harf);
        let bicim = self.bicim_konumda(0);
        self.araya(0, &harf, &bicim);
        self.buyuk = 0;
    }

    /// Bu paragrafın ardından Enter ile açılan paragrafın biçimi: başlıktan
    /// sonra normal metin gelir, madde listesi sürer. Özgün paragraf
    /// özellikleri (girinti, aralık, yazı tipi) yeni paragrafa da geçer.
    /// Liste paragrafıysa liste bilgisi (düz madde için varsayılan).
    pub fn liste_bilgisi(&self) -> Option<Liste> {
        (self.stil == Stil::Madde).then(|| self.liste.unwrap_or_default())
    }

    pub fn ardil(&self) -> Paragraf {
        if !self.duz_mu() {
            return Paragraf::default();
        }
        let stil = if self.stil.baslik_mi() { Stil::Normal } else { self.stil };
        // Yazı tipi, punto, renk sürer; başlığın kalınlığı normal metne geçmez.
        let mut bicim = self.yazma_bicimi(self.metin.len());
        if self.stil.baslik_mi() {
            bicim.kalin = None;
            bicim.punto = None;
        }
        Paragraf {
            metin: String::new(),
            stil,
            hiza: if self.stil.baslik_mi() { Hiza::Sol } else { self.hiza },
            dilimler: vec![Dilim { uzunluk: 0, bicim }],
            tur: Tur::Duz,
            etiket: String::new(),
            ozgun: if self.stil.baslik_mi() { Vec::new() } else { self.ozgun.iter().take(1).cloned().collect() },
            blok: BlokTuru::Genel,
            resim: None,
            nesne: None,
            harf: String::new(),
            buyuk: 0,
            murekkep: Vec::new(),
            aralik: if self.stil.baslik_mi() { Aralik::default() } else { self.aralik },
            yer_imleri: Vec::new(),
            odf: None,
            tablo: None,
            isaret: None,
            par_izi: None,
            liste: if stil == Stil::Madde { self.liste } else { None },
            kenarlik: if self.stil.baslik_mi() { None } else { self.kenarlik },
            duraklar: if self.stil.baslik_mi() { Vec::new() } else { self.duraklar.clone() },
        }
    }

    /// Yazının kutusunun sol girintisi (twip): asılı girintide ilk satırın başı.
    pub fn kutu_sol(&self) -> i32 {
        let sol = self.aralik.sol.unwrap_or(0).max(0);
        // Liste paragrafında asılı girinti etiketin yeridir; onu Yazıt çizer.
        if self.stil == Stil::Madde { sol } else { (sol + self.aralik.ilk.unwrap_or(0).min(0)).max(0) }
    }

    /// Kutu içindeki satır girintisi (twip): artı ilk satırda, eksi öbür satırlarda.
    pub fn satir_girintisi(&self) -> i32 {
        if self.stil == Stil::Madde {
            return 0;
        }
        match self.aralik.ilk.unwrap_or(0) {
            i if i > 0 => i,
            i if i < 0 => self.kutu_sol() - self.aralik.sol.unwrap_or(0).max(0),
            _ => 0,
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
const NUMARA_BICIMLERI: [&str; 4] = ["1", "Sayfa 1", "Sayfa 1 / N", "- 1 -"];

/// Numara biçiminin etkin dildeki kalıbı: "1" sayfa numarası, "N" toplam.
pub fn numara_kalibi(bicim: usize) -> &'static str {
    match bicim {
        b @ (1 | 2) => tr(NUMARA_BICIMLERI[b]),
        b => NUMARA_BICIMLERI[b.min(3)],
    }
}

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
    /// Filigran (Word'deki gibi üst bilginin içinde, her sayfada).
    pub filigran: Option<Filigran>,
    /// Göründüğü ilk sayfa (0 ya da 1: hepsi; 2: ilk sayfada yok, Word `w:titlePg`).
    pub ilk_sayfa: u32,
    /// ODT'den açıldıysa özgün üst/alt bilgi (resim, şekil, tablo dahil):
    /// değiştirilmedikçe ODT'ye olduğu gibi yazılır.
    pub odf: Option<Rc<OdfHam>>,
}

/// Sayfanın ortasında soluk yazı (TASLAK, GİZLİ…).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Filigran {
    pub metin: String,
    /// Çapraz (Word'de 315°) ya da yatay.
    pub capraz: bool,
}

/// Hazır filigranlar.
// dil: tablo
pub const FILIGRANLAR: [&str; 5] = ["TASLAK", "GİZLİ", "ÖRNEK", "ACELE", "KOPYALAMAYIN"];

/// Sayfa düzeni (son bölümün `w:sectPr`'si ve `w:background`). Ölçüler
/// twip (1/1440 inç; 15 twip = 1 piksel, 96 dpi).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sayfa {
    pub en: u32,
    pub boy: u32,
    pub ust: u32,
    pub alt: u32,
    pub sol: u32,
    pub sag: u32,
    /// Satır numaraları (sürekli).
    pub satir_no: bool,
    /// Sayfa rengi (0xRRGGBB).
    pub renk: Option<u32>,
    pub sutun: Sutun,
    /// Bölümün başlangıcı (son bölümde: önceki bölüm sonundan sonra).
    pub tur: BolumTuru,
    /// Yazıt'ta değiştirildi: kayıtta bölüm özellikleri yeniden yazılır.
    pub degisti: bool,
}

impl Default for Sayfa {
    /// A4, 2,5 cm kenar boşlukları.
    fn default() -> Self {
        Sayfa { en: 11906, boy: 16838, ust: 1417, alt: 1417, sol: 1417, sag: 1417, satir_no: false, renk: None, sutun: Sutun::default(), tur: BolumTuru::SonrakiSayfa, degisti: false }
    }
}

/// Sütunlar (`w:cols`). `enler` boşsa sütunlar eşit; doluysa her sütunun
/// eni (twip), aralarında `bosluk`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sutun {
    pub sayi: u8,
    pub bosluk: u32,
    pub enler: Vec<u32>,
}

impl Default for Sutun {
    fn default() -> Self {
        Sutun { sayi: 1, bosluk: 720, enler: Vec::new() }
    }
}

/// Sütun hazırları: (ad, açıklama). Sol/Sağ: dar sütun o yanda.
pub const SUTUNLAR: [(&str, &str); 5] = [
    ("Bir", "Tek sütun"),
    ("İki", "Eşit iki sütun"),
    ("Üç", "Eşit üç sütun"),
    ("Sol", "Solda dar sütun"),
    ("Sağ", "Sağda dar sütun"),
];

impl Sutun {
    /// `SUTUNLAR` sırasındaki hazır; `alan` yazı alanının eni (twip).
    pub fn hazir(sira: usize, alan: u32) -> Sutun {
        let bosluk = 720;
        let dar = ((alan.saturating_sub(bosluk)) as f32 * 0.32).round() as u32;
        let genis = alan.saturating_sub(bosluk + dar);
        match sira {
            1 => Sutun { sayi: 2, bosluk, enler: Vec::new() },
            2 => Sutun { sayi: 3, bosluk, enler: Vec::new() },
            3 => Sutun { sayi: 2, bosluk, enler: vec![dar, genis] },
            4 => Sutun { sayi: 2, bosluk, enler: vec![genis, dar] },
            _ => Sutun::default(),
        }
    }

    /// Sütunlar: (sol kenara göre başlangıç, en) twip; `alan`a sığdırılır.
    pub fn yerler(&self, alan: u32) -> Vec<(u32, u32)> {
        let n = self.sayi.max(1) as u32;
        let bosluk = if n > 1 { self.bosluk.min(alan / (2 * n)) } else { 0 };
        let net = alan.saturating_sub(bosluk * (n - 1));
        let enler: Vec<u32> = if self.enler.len() == n as usize && self.enler.iter().sum::<u32>() > 0 {
            // Kâğıt/kenar değişince oranlar korunur.
            let top: u32 = self.enler.iter().sum();
            self.enler.iter().map(|e| (*e as u64 * net as u64 / top as u64) as u32).collect()
        } else {
            vec![net / n; n as usize]
        };
        let mut x = 0;
        enler
            .into_iter()
            .map(|e| {
                let yer = (x, e);
                x += e + bosluk;
                yer
            })
            .collect()
    }
}

/// Twip / piksel (96 dpi).
pub const TWIP: f32 = 15.0;

/// Kâğıt boyutları: (ad, açıklama, en, boy) dikey, twip.
pub const BOYUTLAR: [(&str, &str, u32, u32); 6] = [
    ("A4", "21 × 29,7 cm", 11906, 16838),
    ("A5", "14,8 × 21 cm", 8391, 11906),
    ("A3", "29,7 × 42 cm", 16838, 23811),
    ("B5", "17,6 × 25 cm", 9979, 14175),
    ("Letter", "21,6 × 27,9 cm", 12240, 15840),
    ("Legal", "21,6 × 35,6 cm", 12240, 20160),
];

/// Kenar boşlukları: (ad, açıklama, [üst, alt, sol, sağ]) twip.
pub const KENARLAR: [(&str, &str, [u32; 4]); 4] = [
    ("Normal", "Her yanda 2,5 cm", [1417, 1417, 1417, 1417]),
    ("Dar", "Her yanda 1,27 cm", [720, 720, 720, 720]),
    ("Orta", "Üst/alt 2,54 · sol/sağ 1,91 cm", [1440, 1440, 1080, 1080]),
    ("Geniş", "Üst/alt 2,54 · sol/sağ 5,08 cm", [1440, 1440, 2880, 2880]),
];

impl Sayfa {
    pub fn yatay(&self) -> bool {
        self.en > self.boy
    }

    /// Kenar boşlukları arasındaki alan (twip).
    pub fn alan(&self) -> u32 {
        self.en.saturating_sub(self.sol + self.sag)
    }

    /// Yazının aktığı alanın (ilk sütunun) genişliği (piksel, yakınlık 1).
    pub fn metin_eni(&self) -> f32 {
        let en = self.sutun.yerler(self.alan()).first().map_or(self.alan(), |y| y.1);
        (en as f32 / TWIP).max(80.0)
    }

    /// Sütun düzeninin `SUTUNLAR` sırası (bilinmiyorsa `None`).
    pub fn sutun_sira(&self) -> Option<usize> {
        let alan = self.alan();
        let yerler = self.sutun.yerler(alan);
        (0..SUTUNLAR.len()).find(|&i| {
            let h = Sutun::hazir(i, alan).yerler(alan);
            h.len() == yerler.len() && h.iter().zip(&yerler).all(|(a, b)| a.0.abs_diff(b.0) <= 30 && a.1.abs_diff(b.1) <= 30)
        })
    }

    /// Kâğıt boyutunun `BOYUTLAR` sırası (bilinmiyorsa `None`).
    pub fn boyut(&self) -> Option<usize> {
        let (k, u) = (self.en.min(self.boy), self.en.max(self.boy));
        BOYUTLAR.iter().position(|b| b.2.abs_diff(k) <= 20 && b.3.abs_diff(u) <= 20)
    }

    pub fn kenar(&self) -> Option<usize> {
        KENARLAR.iter().position(|k| k.2 == [self.ust, self.alt, self.sol, self.sag])
    }
}

impl Bilgi {
    pub fn bos_mu(&self) -> bool {
        self.metin.trim().is_empty() && self.numara.is_none() && self.filigran.is_none()
    }

    /// Numara biçiminin kalıbı (menüde seçili biçim); numara yoksa boş.
    pub fn numara_metni(&self) -> String {
        if self.numara.is_none() {
            return String::new();
        }
        numara_kalibi(self.bicim).to_string()
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Belge {
    pub paragraflar: Vec<Paragraf>,
    /// DOCX'ten açıldıysa özgün paket (korumalı kayıt için).
    pub kaynak: Option<Rc<Kaynak>>,
    pub ust: Bilgi,
    pub alt: Bilgi,
    pub sayfa: Sayfa,
    /// Word belge koruması (`w:documentProtection`).
    pub koruma: Option<crate::ofis_sifre::Koruma>,
    /// Koruma Yazıt'ta değişti: kayıtta ayarlar yeniden yazılır.
    pub koruma_degisti: bool,
    pub yorumlar: Vec<Yorum>,
    /// Değişiklik izleme açık (DOCX `w:trackRevisions`).
    pub izle: bool,
    /// Otomatik heceleme (DOCX `w:autoHyphenation`, ODT `fo:hyphenate`).
    pub heceleme: bool,
}

impl Default for Belge {
    /// Boş belge bile bir paragraf içerir: imlecin duracağı yer.
    fn default() -> Self {
        Belge { paragraflar: vec![Paragraf::default()], kaynak: None, ust: Bilgi::default(), alt: Bilgi::default(), sayfa: Sayfa::default(), koruma: None, koruma_degisti: false, yorumlar: Vec::new(), izle: false, heceleme: false }
    }
}

impl Belge {
    pub fn yeni(mut paragraflar: Vec<Paragraf>) -> Self {
        if paragraflar.is_empty() {
            paragraflar.push(Paragraf::default());
        }
        Belge { paragraflar, kaynak: None, ust: Bilgi::default(), alt: Bilgi::default(), sayfa: Sayfa::default(), koruma: None, koruma_degisti: false, yorumlar: Vec::new(), izle: false, heceleme: false }
    }

    /// Görünen içerik (testlerde özgün XML'siz karşılaştırma için).
    #[cfg(test)]
    /// Dilimlerin özgün XML'i karşılaştırılmaz (okununca yeniden dolar).
    pub fn gorunen(&self) -> Vec<(Imza, Tur)> {
        self.paragraflar
            .iter()
            .map(|p| {
                let mut q = p.clone();
                q.duzelt();
                q.dilimler.iter_mut().for_each(|d| d.bicim.ozgun = None);
                q.duzelt();
                (q.imza(), q.tur)
            })
            .collect()
    }

    /// Korunan içeriğin özeti ("2 tablo, 3 korumalı paragraf"); yoksa `None`.
    pub fn korunan_ozeti(&self) -> Option<String> {
        // Yazıt'ın kendisinin gösterdiği bloklar (resim, sayfa sonu, çizgi) sayılmaz.
        let blok = self.paragraflar.iter().filter(|p| p.tur == Tur::Blok && p.blok == BlokTuru::Genel).count();
        let kilitli = self.paragraflar.iter().filter(|p| p.tur == Tur::Kilitli).count();
        let mut parcalar = Vec::new();
        if blok > 0 {
            parcalar.push(trf("{} blok (tablo vb.)", &[&blok]));
        }
        if kilitli > 0 {
            parcalar.push(trf("{} korumalı paragraf", &[&kilitli]));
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
        let etiketler = crate::liste::etiketler(&self.paragraflar);
        for (p, e) in self.paragraflar.iter().zip(etiketler) {
            if let Some(e) = e {
                s.push_str(&"\t".repeat(p.liste_bilgisi().map_or(0, |l| l.duzey as usize)));
                s.push_str(&e);
                s.push(' ');
            }
            s.push_str(&p.harf);
            // Silinmiş (izlenen) metin düz metne girmez.
            s.push_str(&p.gorunen_metin().replace(RESIM_KARAKTERI, ""));
            if let Some(n) = &p.nesne {
                s.push_str(&n.duz_metin());
            }
            s.push('\n');
        }
        s
    }

    #[cfg(test)]
    pub fn sayac(&self) -> Sayac {
        sayac(&self.paragraflar)
    }
}

/// Kelime ve karakter sayısı.
pub fn sayac(paragraflar: &[Paragraf]) -> Sayac {
    let mut sayac = Sayac::default();
    for p in paragraflar {
        let metin = if p.izli_mi() { p.gorunen_metin() } else { p.metin.clone() };
        sayac.karakter += p.harf.chars().count() + metin.chars().count();
        sayac.kelime += format!("{}{}", p.harf, metin).split_whitespace().count();
    }
    sayac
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
    let mut ilk = p.kes(0..b);
    ilk.murekkep = p.murekkep.clone();
    ilk.yer_imleri = p.yer_imleri.clone();
    let mut ikinci = p.kes(b..p.metin.len());
    let ardil = p.ardil();
    if b >= p.metin.len() {
        // Sonda Enter: yeni paragraf ardıl biçimiyle (başlıktan sonra normal).
        ikinci.dilimler = ardil.dilimler.clone();
    }
    // Özgün paragraf işareti ikinci yarıda kalır.
    ilk.isaret = None;
    let ikinci = Paragraf { metin: ikinci.metin, dilimler: ikinci.dilimler, isaret: p.isaret.clone(), ..ardil };
    (ilk, ikinci)
}

/// `alt` paragrafını `ust` paragrafın sonuna ekler. Dönen değer birleşen
/// metindeki ek yerinin bayt konumu (imleç oraya konur).
pub fn birlestir(ust: &Paragraf, alt: &Paragraf) -> (Paragraf, usize) {
    let ek_yeri = ust.metin.len();
    let ust_bos = ust.metin.is_empty() && ust.harf.is_empty();
    let mut p = if ust_bos { alt.clone() } else { ust.clone() };
    if !ust_bos {
        // Alttakinin büyük harfi sıradan metne döner.
        let mut a = alt.clone();
        if !a.harf.is_empty() {
            a.buyuk_kaldir();
        }
        p.sona_ekle(&a);
    }
    // Silinen paragrafın özgünü ek olarak kalır: yer imleri kaybolmasın.
    let (kalan, giden) = if ust.metin.is_empty() { (alt, ust) } else { (ust, alt) };
    p.ozgun = kalan.ozgun.iter().chain(giden.ozgun.iter()).cloned().collect();
    // Alttakinin izlerini çağıran üstün konumuna göre kaydırmış olmalı.
    p.murekkep = ust.murekkep.iter().chain(alt.murekkep.iter()).cloned().collect();
    p.yer_imleri = ust.yer_imleri.iter().chain(alt.yer_imleri.iter()).cloned().collect();
    // Birleşen paragrafın işareti alttakinin işaretidir.
    p.isaret = alt.isaret.clone();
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

/// Özgün yer imi öğelerinden (`<w:bookmarkStart … w:name="ad"/>`) adlar.
pub fn yer_imi_adlari(ogeler: &[String]) -> impl Iterator<Item = String> + '_ {
    ogeler.iter().filter(|e| e.contains("bookmarkStart")).filter_map(|e| {
        let i = e.find("w:name=\"")? + 8;
        let j = e[i..].find('"')?;
        Some(e[i..i + j].replace("&amp;", "&").replace("&quot;", "\"").replace("&lt;", "<").replace("&gt;", ">").replace("&apos;", "'"))
    })
}

/// Paragrafın yer imi adları: Yazıt'ınkiler ve özgün öğedekiler.
pub fn paragraf_yer_imleri(p: &Paragraf) -> Vec<String> {
    let mut v = p.yer_imleri.clone();
    for o in &p.ozgun {
        v.extend(yer_imi_adlari(&o.yer_imi_bas));
    }
    v
}

/// Küçük Roma rakamı (son notlar: i, ii, iii…).
pub fn roma(mut n: usize) -> String {
    const R: [(usize, &str); 13] =
        [(1000, "m"), (900, "cm"), (500, "d"), (400, "cd"), (100, "c"), (90, "xc"), (50, "l"), (40, "xl"), (10, "x"), (9, "ix"), (5, "v"), (4, "iv"), (1, "i")];
    let mut s = String::new();
    for (d, h) in R {
        while n >= d {
            s.push_str(h);
            n -= d;
        }
    }
    s
}

/// Resim yazısı paragrafının başvurulan kısmı: başından ilk numara alanının
/// sonuna ("Şekil 3"); numara yoksa `None`.
pub fn etiket_kapsami(p: &Paragraf) -> Option<usize> {
    p.araliklar().find(|(_, b)| matches!(b.alan.as_deref().map(|a| &a.tur), Some(AlanTuru::Sira { .. }))).map(|(r, _)| r.end)
}

/// SEQ yönergesini Yazıt numaralayabilir mi (bölüm numarası, yeniden
/// başlatma gibi anahtarlar yoksa).
fn sira_basit(kod: &str) -> bool {
    !kod.split_whitespace().skip(2).any(|k| matches!(k.to_ascii_lowercase().as_str(), "\\r" | "\\s" | "\\c" | "\\h" | "\\n"))
}

/// Dipnot/son not numaraları, resim yazısı numaraları ve çapraz referans
/// metinleri. Yalnız düzenlenebilir paragrafların metni değişir; değişen
/// paragrafların sırası ve her birinde (alan sonu eski konumu, uzunluk farkı)
/// döner (imleç kaydırmak için).
pub fn alanlari_guncelle(paragraflar: &mut [Paragraf]) -> Vec<(usize, Vec<(usize, isize)>)> {
    // 1. numaralar
    let mut dip = 0usize;
    let mut son = 0usize;
    let mut siralar: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
    let mut yeni: Vec<Vec<Option<String>>> = Vec::with_capacity(paragraflar.len());
    for p in paragraflar.iter() {
        if p.tur == Tur::Blok {
            // Tablodaki dipnotlar da sayılır.
            for o in &p.ozgun {
                dip += o.ham.matches("<w:footnoteReference").count();
                son += o.ham.matches("<w:endnoteReference").count();
            }
            yeni.push(Vec::new());
            continue;
        }
        let mut v = Vec::new();
        for (_, b) in p.araliklar() {
            v.push(b.alan.as_deref().and_then(|a| match &a.tur {
                AlanTuru::Not(n) if n.son => {
                    son += 1;
                    Some(roma(son))
                }
                AlanTuru::Not(_) => {
                    dip += 1;
                    Some(dip.to_string())
                }
                AlanTuru::Sira { etiket, kod } => {
                    let n = siralar.entry(etiket.clone()).or_insert(0);
                    *n += 1;
                    (kod.is_empty() || sira_basit(kod)).then(|| n.to_string())
                }
                AlanTuru::Basvuru { .. } | AlanTuru::Resim(_) => None,
            }));
        }
        yeni.push(v);
    }
    let mut degisen = Vec::new();
    let uygula = |paragraflar: &mut [Paragraf], i: usize, metinler: &[Option<String>], degisen: &mut Vec<(usize, Vec<(usize, isize)>)>| {
        let p = &paragraflar[i];
        if !p.duz_mu() {
            return;
        }
        let mut metin = String::new();
        let mut dilimler = Vec::new();
        let mut farklar = Vec::new();
        for ((r, b), y) in p.araliklar().zip(metinler) {
            let eski = &p.metin[r.clone()];
            let parca = match y {
                Some(y) if b.alan.is_some() && y != eski => {
                    farklar.push((r.end, y.len() as isize - eski.len() as isize));
                    y.as_str()
                }
                _ => eski,
            };
            metin.push_str(parca);
            dilimler.push(Dilim { uzunluk: parca.len(), bicim: b.clone() });
        }
        if !farklar.is_empty() {
            let p = &mut paragraflar[i];
            p.metin = metin;
            p.dilimler = dilimler;
            degisen.push((i, farklar));
        }
    };
    for (i, m) in yeni.iter().enumerate() {
        uygula(paragraflar, i, m, &mut degisen);
    }
    // 2. çapraz referanslar (numaralar güncellendikten sonra): Yazıt'ın
    // yer imleri paragraf metnini, resim yazısında etiket ve numarayı gösterir.
    let mut metinler: std::collections::HashMap<String, String> = std::collections::HashMap::new();
    for p in paragraflar.iter() {
        let kapsam = etiket_kapsami(p).unwrap_or(p.metin.len());
        let m: String = p.metin[..kapsam].trim().chars().take(120).collect();
        for ad in &p.yer_imleri {
            metinler.insert(ad.clone(), m.clone());
        }
    }
    for i in 0..paragraflar.len() {
        let p = &paragraflar[i];
        if !p.duz_mu() || !p.araliklar().any(|(_, b)| matches!(b.alan.as_deref().map(|a| &a.tur), Some(AlanTuru::Basvuru { .. }))) {
            continue;
        }
        let m: Vec<Option<String>> = p
            .araliklar()
            .map(|(_, b)| match b.alan.as_deref().map(|a| &a.tur) {
                Some(AlanTuru::Basvuru { yer_imi, .. }) => metinler.get(yer_imi).cloned().map(|t| if t.is_empty() { "?".into() } else { t }),
                _ => None,
            })
            .collect();
        uygula(paragraflar, i, &m, &mut degisen);
    }
    degisen
}

#[cfg(test)]
mod tests {
    #[test]
    fn izli_silme_ve_kabul_ret() {
        let silme = Iz::yeni(IzTuru::Silme, "Ayşe", "2026-12-09T10:00:00Z");
        let ekleme = Iz::yeni(IzTuru::Ekleme, "Ayşe", "2026-12-09T10:00:00Z");
        let mut p = Paragraf::yeni("bir iki üç");
        // Kendi eklemesi gerçekten silinir, öbürü işaretlenir.
        p.araya(4, "yeni ", &Bicim { iz: Some(ekleme.clone()), ..Default::default() });
        assert_eq!(p.metin, "bir yeni iki üç");
        let son = p.izli_sil(4..12, &silme);
        assert_eq!(p.metin, "bir iki üç");
        assert_eq!(son, 7);
        assert_eq!(p.iz_konumda(4).map(|i| i.tur), Some(IzTuru::Silme));
        assert_eq!(p.gorunen_metin(), "bir  üç");
        assert!(p.izli_mi());
        let mut kabul = p.clone();
        assert!(kabul.izleri_coz(0..kabul.metin.len(), true));
        assert_eq!(kabul.metin, "bir  üç");
        let mut ret = p.clone();
        assert!(ret.izleri_coz(0..ret.metin.len(), false));
        assert_eq!(ret.metin, "bir iki üç");
        assert!(!ret.izli_mi());
        // Başka yazarın eklemesi silinmez, işaretlenir.
        let mut q = Paragraf::yeni("ab");
        q.araya(1, "X", &Bicim { iz: Some(Iz::yeni(IzTuru::Ekleme, "Ali", "")), ..Default::default() });
        q.izli_sil(1..2, &silme);
        assert_eq!(q.metin, "aXb");
        assert_eq!(q.iz_konumda(1).map(|i| i.tur), Some(IzTuru::Silme));
    }

    use super::*;

    #[test]
    fn bolme_ve_birlestirme() {
        let kalin = Bicim { kalin: Some(true), ..Default::default() };
        let p = Paragraf::bicimli("Merhaba dünya", kalin.clone());
        let (a, b) = bol(&p, 8);
        assert_eq!(a.metin, "Merhaba ");
        assert_eq!(b.metin, "dünya");
        assert_eq!(b.dilimler, vec![Dilim { uzunluk: 6, bicim: kalin }]);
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
        let p = Paragraf { stil: Stil::Baslik1, hiza: Hiza::Orta, ..Paragraf::yeni("Giriş") };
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
        let alt = Paragraf { stil: Stil::Alinti, ..Paragraf::yeni("x") };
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

// ---------------------------------------------------------------- alanlar
