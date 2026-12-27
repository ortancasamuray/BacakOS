//! OpenDocument metin (ODT) okuma ve yazma.
//!
//! ODT, DOCX gibi aynı belge modeline ([`Belge`]) okunur. Yazıt'ın
//! gösteremediği öğeler (tablo, içindekiler, çizim, grafik) [`Tur::Blok`]
//! olur; özgün XML'leri başvurdukları otomatik stiller ve gömülü dosyalarla
//! birlikte [`OdfHam`] olarak saklanır ve ODT'ye kaydederken olduğu gibi
//! yazılır. DOCX'e kaydederken tablolar sade bir Word tablosuna, içindekiler
//! Word'ün içindekiler alanına dönüşür.
//!
//! Yazarken Yazıt'ın stilleri ODF'nin standart stillerine eşlenir (Başlık 1–3
//! → `Heading_20_1..3`, Alıntı → `Quotations`, Madde → madde listesi).

use bacak_sdk::dil::{tr, trf};
use std::collections::{HashMap, HashSet};
use std::io::{Cursor, Read, Seek, Write};
use std::rc::Rc;

use roxmltree::{Document, Node};

use crate::belge::{
    Alan, AlanTuru, Aralik, Belge, Bicim, Bilgi, BlokTuru, Dikey, Dilim, Filigran, Hiza, Kopru, Not, OdfHam, Paragraf, Resim, Sayfa, Stil,
    Durak, DurakTuru, Liste, Satir, Sutun, Tur, YeniResim, TWIP, VURGULAR,
};
use crate::cizim::Cizgi;
use crate::nesne::Nesne;

pub const MIMETYPE: &str = "application/vnd.oasis.opendocument.text";

const OFFICE: &str = "urn:oasis:names:tc:opendocument:xmlns:office:1.0";
const STYLE: &str = "urn:oasis:names:tc:opendocument:xmlns:style:1.0";
const TEXT: &str = "urn:oasis:names:tc:opendocument:xmlns:text:1.0";
const TABLE: &str = "urn:oasis:names:tc:opendocument:xmlns:table:1.0";
const DRAW: &str = "urn:oasis:names:tc:opendocument:xmlns:drawing:1.0";
const FO: &str = "urn:oasis:names:tc:opendocument:xmlns:xsl-fo-compatible:1.0";
const XLINK: &str = "http://www.w3.org/1999/xlink";
const SVG: &str = "urn:oasis:names:tc:opendocument:xmlns:svg-compatible:1.0";

/// Yazdığımız belgelerin kök öğesinde tanımlı ad alanları: özgün öğeler bu
/// öneklerle yazılıysa olduğu gibi taşınabilir.
const AD_ALANLARI: [(&str, &str); 24] = [
    ("office", OFFICE),
    ("style", STYLE),
    ("text", TEXT),
    ("table", TABLE),
    ("draw", DRAW),
    ("fo", FO),
    ("xlink", XLINK),
    ("svg", SVG),
    ("dc", "http://purl.org/dc/elements/1.1/"),
    ("meta", "urn:oasis:names:tc:opendocument:xmlns:meta:1.0"),
    ("number", "urn:oasis:names:tc:opendocument:xmlns:datastyle:1.0"),
    ("chart", "urn:oasis:names:tc:opendocument:xmlns:chart:1.0"),
    ("dr3d", "urn:oasis:names:tc:opendocument:xmlns:dr3d:1.0"),
    ("math", "http://www.w3.org/1998/Math/MathML"),
    ("form", "urn:oasis:names:tc:opendocument:xmlns:form:1.0"),
    ("script", "urn:oasis:names:tc:opendocument:xmlns:script:1.0"),
    ("ooo", "http://openoffice.org/2004/office"),
    ("ooow", "http://openoffice.org/2004/writer"),
    ("oooc", "http://openoffice.org/2004/calc"),
    ("loext", "urn:org:documentfoundation:names:experimental:office:xmlns:loext:1.0"),
    ("officeooo", "http://openoffice.org/2009/office"),
    ("tableooo", "http://openoffice.org/2009/table"),
    ("drawooo", "http://openoffice.org/2010/draw"),
    ("field", "urn:openoffice:names:experimental:ooo-ms-interop:xmlns:field:1.0"),
];

#[derive(Debug)]
pub enum Hata {
    Zip(zip::result::ZipError),
    Io(std::io::Error),
    Xml(roxmltree::Error),
    Bicim(String),
}

impl std::fmt::Display for Hata {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Hata::Zip(e) => f.write_str(&trf("ODT paketi okunamadı: {}", &[&e])),
            Hata::Io(e) => write!(f, "{e}"),
            Hata::Xml(e) => write!(f, "ODT XML'i bozuk: {e}"),
            Hata::Bicim(e) => write!(f, "{e}"),
        }
    }
}

impl From<zip::result::ZipError> for Hata {
    fn from(e: zip::result::ZipError) -> Self {
        Hata::Zip(e)
    }
}
impl From<std::io::Error> for Hata {
    fn from(e: std::io::Error) -> Self {
        Hata::Io(e)
    }
}
impl From<roxmltree::Error> for Hata {
    fn from(e: roxmltree::Error) -> Self {
        Hata::Xml(e)
    }
}

/// Paketin ODT olup olmadığı (`mimetype` dosyasından).
pub fn odt_mi(bayt: &[u8]) -> bool {
    // `mimetype` ilk dosya ve sıkıştırılmamış: yerel başlıktan hemen okunur.
    if bayt.len() > 38 && &bayt[..4] == b"PK\x03\x04" && &bayt[30..38] == b"mimetype" {
        return bayt[38..].starts_with(MIMETYPE.as_bytes());
    }
    let Ok(mut z) = zip::ZipArchive::new(Cursor::new(bayt)) else { return false };
    let Ok(mut f) = z.by_name("mimetype") else { return false };
    let mut m = String::new();
    f.read_to_string(&mut m).is_ok() && m.trim() == MIMETYPE
}

// ---------------------------------------------------------------- ölçüler

/// ODF uzunluğu → 96 dpi piksel.
fn px(s: &str) -> Option<f32> {
    let s = s.trim();
    let son = s.find(|c: char| c.is_ascii_alphabetic() || c == '%').unwrap_or(s.len());
    let (sayi, birim) = s.split_at(son);
    let v: f32 = sayi.trim().parse().ok()?;
    Some(match birim {
        "cm" => v * 96.0 / 2.54,
        "mm" => v * 96.0 / 25.4,
        "in" | "inch" => v * 96.0,
        "pt" => v * 96.0 / 72.0,
        "pc" => v * 16.0,
        "px" | "" => v,
        _ => return None,
    })
}

fn twip(s: &str) -> Option<i32> {
    px(s).map(|v| (v * TWIP).round() as i32)
}

fn cm(twip: f32) -> String {
    format!("{:.3}cm", twip / 566.929)
}

fn emu_cm(emu: i32) -> String {
    format!("{:.4}cm", emu as f32 / 360000.0)
}

fn cm_px(px: f32) -> String {
    format!("{:.3}cm", px * 2.54 / 96.0)
}

// ---------------------------------------------------------------- stiller

#[derive(Debug, Default, Clone)]
struct StilBilgi {
    ust: Option<String>,
    gorunen: Option<String>,
    paragraf: HashMap<String, String>,
    yazi: HashMap<String, String>,
    tablo: HashMap<String, String>,
    grafik: HashMap<String, String>,
    sutun_sayisi: Option<u8>,
    sutun_araligi: Option<String>,
    damla: Option<String>,
    /// Sekme durakları (sol girintiden, twip).
    duraklar: Vec<Durak>,
    otomatik: bool,
}

#[derive(Default)]
struct Stiller {
    /// (aile, ad) → bilgi
    harita: HashMap<(String, String), StilBilgi>,
    varsayilan: HashMap<String, StilBilgi>,
    /// Yazı tipi adı → aile.
    yazi_tipleri: HashMap<String, String>,
    /// Sayfa düzenleri (ad → özellikler) ve ana sayfaların düzeni.
    sayfa_duzenleri: HashMap<String, HashMap<String, String>>,
    sayfa_sutunlari: HashMap<String, (u8, Option<String>)>,
    /// Otomatik stillerin XML'i (aile, ad) → XML (özgün öğeler için).
    ham: HashMap<String, String>,
    /// Liste stili adı → Yazıt liste şeması.
    liste_semalari: HashMap<String, u8>,
}

/// text:list-style öğesinden en yakın Yazıt şeması.
fn liste_semasi(n: Node) -> u8 {
    let duzey = |k: &str| n.children().find(|c| c.is_element() && c.attribute((TEXT, "level")) == Some(k));
    let Some(d1) = duzey("1") else { return 0 };
    if !d1.has_tag_name((TEXT, "list-level-style-number")) {
        return 0;
    }
    if duzey("2").and_then(|d| d.attribute((TEXT, "display-levels"))).and_then(|v| v.parse::<u8>().ok()).unwrap_or(1) > 1 {
        return 6;
    }
    match d1.attribute((STYLE, "num-format")).unwrap_or("1") {
        "a" => 3,
        "A" => 4,
        "I" => 5,
        _ if d1.attribute((STYLE, "num-suffix")) == Some(")") => 2,
        _ => 1,
    }
}

/// fo:border… ve fo:background-color paragraf kenarlığına.
fn kenarlik_oku(p: &HashMap<String, String>) -> Option<crate::belge::Kenarlik> {
    use crate::belge::{ALT, SAG, SOL, UST};
    let mut k = crate::belge::Kenarlik { kalinlik: 4, ..Default::default() };
    let oku = |k: &mut crate::belge::Kenarlik, v: &str, bit: u8| {
        if v == "none" || v.is_empty() {
            return;
        }
        k.kenarlar |= bit;
        for t in v.split_whitespace() {
            if let Some(h) = t.strip_prefix('#') {
                k.renk = u32::from_str_radix(h, 16).unwrap_or(0);
            } else if let Some(pt) = t.strip_suffix("pt").and_then(|x| x.parse::<f32>().ok()) {
                k.kalinlik = (pt * 8.0).round().clamp(2.0, 96.0) as u8;
            } else if let Some(px) = px(t).filter(|_| t.ends_with("cm") || t.ends_with("mm") || t.ends_with("in")) {
                k.kalinlik = (px * 0.75 * 8.0).round().clamp(2.0, 96.0) as u8;
            }
        }
    };
    if let Some(v) = p.get("border") {
        oku(&mut k, v, UST | ALT | SOL | SAG);
    }
    for (ad, bit) in [("border-top", UST), ("border-bottom", ALT), ("border-left", SOL), ("border-right", SAG)] {
        if let Some(v) = p.get(ad) {
            if v == "none" {
                k.kenarlar &= !bit;
            } else {
                oku(&mut k, v, bit);
            }
        }
    }
    k.golge = p.get("background-color").and_then(|v| v.strip_prefix('#')).and_then(|h| u32::from_str_radix(h, 16).ok());
    (k.kenarlar != 0 || k.golge.is_some()).then_some(k)
}

/// Okurken listeler: grup sayacı, xml:id ve stile göre son grup (devam eden numaralama).
#[derive(Default)]
struct ListeOku {
    sayac: u32,
    kimlikler: HashMap<String, u32>,
    son: HashMap<String, u32>,
}

fn ozellikler(n: Node) -> HashMap<String, String> {
    n.attributes().map(|a| (a.name().to_string(), a.value().to_string())).collect()
}

impl Stiller {
    fn oku(&mut self, kok: Node, kaynak: &str, otomatik: bool) {
        for n in kok.descendants().filter(|n| n.is_element()) {
            let ad = n.tag_name().name();
            if n.tag_name().namespace() == Some(STYLE) && ad == "font-face" {
                if let (Some(a), Some(f)) = (n.attribute((STYLE, "name")), n.attribute((SVG, "font-family"))) {
                    self.yazi_tipleri.insert(a.to_string(), f.trim_matches(['\'', '"']).to_string());
                }
                continue;
            }
            if n.tag_name().namespace() == Some(STYLE) && ad == "page-layout" {
                let Some(a) = n.attribute((STYLE, "name")) else { continue };
                if let Some(pp) = n.children().find(|c| c.has_tag_name((STYLE, "page-layout-properties"))) {
                    let mut o = ozellikler(pp);
                    // Üst/alt bilgi alanı (yükseklik aradaki boşluğu da kapsar).
                    for (e, onek) in [("header-style", "header-"), ("footer-style", "footer-")] {
                        let hf = n.children().find(|c| c.has_tag_name((STYLE, e))).and_then(|c| c.children().find(|d| d.has_tag_name((STYLE, "header-footer-properties"))));
                        for (k, v) in hf.map(ozellikler).unwrap_or_default() {
                            o.insert(format!("{onek}{k}"), v);
                        }
                    }
                    self.sayfa_duzenleri.insert(a.to_string(), o);
                    if let Some(c) = pp.children().find(|c| c.has_tag_name((STYLE, "columns"))) {
                        let sayi = c.attribute((FO, "column-count")).and_then(|v| v.parse().ok()).unwrap_or(1);
                        self.sayfa_sutunlari.insert(a.to_string(), (sayi, c.attribute((FO, "column-gap")).map(str::to_string)));
                    }
                }
                continue;
            }
            let varsayilan = ad == "default-style";
            if n.tag_name().namespace() != Some(STYLE) || !(ad == "style" || varsayilan) {
                continue;
            }
            let aile = n.attribute((STYLE, "family")).unwrap_or("").to_string();
            let mut b = StilBilgi {
                ust: n.attribute((STYLE, "parent-style-name")).map(str::to_string),
                gorunen: n.attribute((STYLE, "display-name")).map(str::to_string),
                otomatik,
                ..Default::default()
            };
            for c in n.children().filter(|c| c.is_element()) {
                match c.tag_name().name() {
                    "paragraph-properties" => {
                        b.paragraf = ozellikler(c);
                        b.duraklar = c
                            .descendants()
                            .filter(|d| d.has_tag_name((STYLE, "tab-stop")))
                            .filter_map(|d| {
                                let tur = match d.attribute((STYLE, "type")) {
                                    Some("center") => DurakTuru::Orta,
                                    Some("right" | "char") => DurakTuru::Sag,
                                    _ => DurakTuru::Sol,
                                };
                                Some(Durak { konum: twip(d.attribute((STYLE, "position"))?)?, tur })
                            })
                            .collect();
                        if let Some(d) = c.children().find(|d| d.has_tag_name((STYLE, "drop-cap"))) {
                            b.damla = Some(d.attribute((STYLE, "length")).unwrap_or("1").to_string());
                        }
                    }
                    "text-properties" => b.yazi = ozellikler(c),
                    "table-properties" => b.tablo = ozellikler(c),
                    "graphic-properties" => b.grafik = ozellikler(c),
                    "section-properties" => {
                        if let Some(k) = c.children().find(|d| d.has_tag_name((STYLE, "columns"))) {
                            b.sutun_sayisi = k.attribute((FO, "column-count")).and_then(|v| v.parse().ok());
                            b.sutun_araligi = k.attribute((FO, "column-gap")).map(str::to_string);
                        }
                    }
                    _ => {}
                }
            }
            if let Some(ol) = n.attribute((STYLE, "default-outline-level")) {
                b.paragraf.insert("default-outline-level".into(), ol.into());
            }
            if varsayilan {
                self.varsayilan.insert(aile, b);
            } else if let Some(a) = n.attribute((STYLE, "name")) {
                if otomatik {
                    self.ham.insert(a.to_string(), kaynak[n.range()].to_string());
                }
                self.harita.insert((aile, a.to_string()), b);
            }
        }
        // Liste stilleri de otomatik olabilir (ham XML gerekli).
        for n in kok.descendants().filter(|n| n.has_tag_name((TEXT, "list-style"))) {
            if let Some(a) = n.attribute((STYLE, "name")) {
                self.liste_semalari.insert(a.to_string(), liste_semasi(n));
            }
            if let (true, Some(a)) = (otomatik, n.attribute((STYLE, "name"))) {
                self.ham.insert(a.to_string(), kaynak[n.range()].to_string());
            }
        }
    }

    fn bul(&self, aile: &str, ad: &str) -> Option<&StilBilgi> {
        self.harita.get(&(aile.to_string(), ad.to_string()))
    }

    /// Yapraktan köke stil zinciri.
    fn zincir(&self, aile: &str, ad: &str) -> Vec<(&str, &StilBilgi)> {
        let mut v = Vec::new();
        let mut ad = ad.to_string();
        for _ in 0..20 {
            let Some(((_, k), b)) = self.harita.get_key_value(&(aile.to_string(), ad.clone())) else { break };
            v.push((k.as_str(), b));
            match &b.ust {
                Some(u) => ad = u.clone(),
                None => break,
            }
        }
        v
    }

    fn paragraf_ozelligi(&self, ad: &str, anahtar: &str) -> Option<String> {
        self.zincir("paragraph", ad).iter().find_map(|(_, b)| b.paragraf.get(anahtar).cloned())
    }
}

/// Paragraf stilinin Yazıt stili (ve başlık düzeyi).
fn stil_turu(st: &Stiller, ad: &str) -> Stil {
    for (k, b) in st.zincir("paragraph", ad) {
        let ad = b.gorunen.as_deref().unwrap_or(k).replace("_20_", " ").to_lowercase();
        match ad.as_str() {
            "heading 1" | "title" | "başlık 1" => return Stil::Baslik1,
            "heading 2" | "subtitle" | "başlık 2" => return Stil::Baslik2,
            "heading 3" | "heading 4" | "heading 5" | "heading 6" | "başlık 3" => return Stil::Baslik3,
            "quotations" | "quote" | "alıntı" | "alıntılar" => return Stil::Alinti,
            _ => {}
        }
    }
    Stil::Normal
}

/// Yazıt'ın kendi görünüşünü verdiği temel stiller: yazı özellikleri alınmaz.
fn temel_stil_mi(ad: &str) -> bool {
    let a = ad.replace("_20_", " ").to_lowercase();
    matches!(
        a.as_str(),
        "standard" | "default paragraph style" | "text body" | "body text" | "title" | "subtitle" | "quotations" | "list" | "list contents"
            | "table contents" | "header" | "footer" | "footnote" | "endnote" | "caption" | "figure" | "illustration" | "table" | "index"
    ) || a.starts_with("heading")
        || a.starts_with("list ")
}

fn renk(v: &str) -> Option<u32> {
    let v = v.trim().strip_prefix('#')?;
    (v.len() == 6).then(|| u32::from_str_radix(v, 16).ok()).flatten()
}

fn en_yakin_vurgu(rgb: u32) -> u8 {
    let uzaklik = |a: u32, b: u32| {
        let f = |s: u32| ((a >> s) & 255) as i32 - ((b >> s) & 255) as i32;
        f(16).pow(2) + f(8).pow(2) + f(0).pow(2)
    };
    VURGULAR.iter().enumerate().min_by_key(|(_, (_, r, _))| uzaklik(rgb, *r)).map_or(0, |(i, _)| i as u8)
}

/// Stilin kendi yazı özelliklerini biçime işler.
fn yazi_uygula(b: &mut Bicim, t: &HashMap<String, String>, st: &Stiller, stil: Stil) {
    if let Some(v) = t.get("font-weight") {
        let kalin = v == "bold" || v.parse::<u32>().is_ok_and(|n| n >= 600);
        b.kalin_yap(kalin, stil);
    }
    if let Some(v) = t.get("font-style") {
        b.italik_yap(v == "italic" || v == "oblique", stil);
    }
    if let Some(v) = t.get("text-underline-style") {
        b.alti = v != "none";
    }
    if let Some(v) = t.get("text-line-through-style") {
        b.ustu = v != "none";
    }
    if let Some(r) = t.get("color").and_then(|v| renk(v)) {
        b.renk = Some(r);
    }
    if let Some(v) = t.get("background-color") {
        b.vurgu = renk(v).map(en_yakin_vurgu);
    }
    if let Some(p) = t.get("font-size").filter(|v| v.ends_with("pt")).and_then(|v| v.trim_end_matches("pt").trim().parse::<f32>().ok()) {
        b.punto = Some((p * 2.0).round() as u16);
    }
    let aile = t.get("font-name").and_then(|a| st.yazi_tipleri.get(a).cloned().or_else(|| Some(a.clone()))).or_else(|| t.get("font-family").map(|f| f.trim_matches(['\'', '"']).to_string()));
    if let Some(a) = aile.filter(|a| !a.is_empty()) {
        b.yazi_tipi = Some(Rc::from(a.as_str()));
    }
    if let Some(v) = t.get("text-position") {
        let ilk = v.split_whitespace().next().unwrap_or("");
        b.dikey = if ilk == "super" || ilk.trim_end_matches('%').parse::<f32>().is_ok_and(|n| n > 0.0) {
            Dikey::Ust
        } else if ilk == "sub" || ilk.trim_end_matches('%').parse::<f32>().is_ok_and(|n| n < 0.0) {
            Dikey::Alt
        } else {
            Dikey::Normal
        };
    }
}

fn zincir_uygula(b: &mut Bicim, st: &Stiller, aile: &str, ad: &str, stil: Stil, temeller_haric: bool) {
    for (k, s) in st.zincir(aile, ad).into_iter().rev() {
        if temeller_haric && !s.otomatik && temel_stil_mi(s.gorunen.as_deref().unwrap_or(k)) {
            continue;
        }
        yazi_uygula(b, &s.yazi, st, stil);
    }
}

// ---------------------------------------------------------------- okuma

struct Okuyucu<'a> {
    st: Stiller,
    dosyalar: &'a HashMap<String, Vec<u8>>,
    /// manifest: yol → ortam türü
    turler: HashMap<String, String>,
    kaynak: &'a str,
    resim_sira: u32,
    iz: IzDurumu,
    lo: ListeOku,
}

/// Okurken izlenen değişiklikler ve yorumlar.
#[derive(Default)]
struct IzDurumu {
    /// text:changed-region kimliği → (tür, iz, silinen metin).
    bolgeler: HashMap<String, (Option<crate::belge::IzTuru>, Rc<crate::belge::Iz>, String)>,
    /// Açık eklemeler (change-start … change-end).
    acik: Vec<(String, Rc<crate::belge::Iz>)>,
    /// Açık biçim değişiklikleri.
    acik_bicim: Vec<(String, Rc<crate::belge::Iz>)>,
    yorumlar: Vec<crate::belge::Yorum>,
    /// office:name → yorum kimliği.
    adlar: HashMap<String, u32>,
    /// Aralıklı açık yorum (annotation … annotation-end).
    acik_yorum: Option<(String, u32)>,
    /// Aralıksız yorum: ardından gelen yazıya bağlanır.
    nokta_yorum: Option<u32>,
    /// Yanıt → üstünün adı (üst yanıttan sonra da gelebilir).
    ust_adlari: Vec<(u32, String)>,
}

/// Paragraf içeriğini toplarken.
#[derive(Default)]
struct Toplanan {
    metin: String,
    dilimler: Vec<Dilim>,
    yer_imleri: Vec<String>,
    resimler: Vec<Paragraf>,
    /// Paragrafa bağlı (yüzen) çizimler: ayrı blok olur.
    cizimler: Vec<Paragraf>,
    murekkep: Vec<Rc<Cizgi>>,
    /// Paragrafın içinde satır içi korunacak nesne (çizim, metin kutusu…) var.
    nesne: bool,
}

impl Toplanan {
    fn ekle(&mut self, s: &str, b: &Bicim) {
        if s.is_empty() {
            return;
        }
        self.metin.push_str(s);
        match self.dilimler.last_mut() {
            Some(d) if d.bicim == *b => d.uzunluk += s.len(),
            _ => self.dilimler.push(Dilim { uzunluk: s.len(), bicim: b.clone() }),
        }
    }
}

fn ozel_mi(n: &Node, ns: &str, ad: &str) -> bool {
    n.tag_name().namespace() == Some(ns) && n.tag_name().name() == ad
}

fn duz_metin(n: Node) -> String {
    let mut s = String::new();
    for d in n.descendants() {
        if let Some(t) = d.text().filter(|_| d.is_text()) {
            s.push_str(t);
        } else if ozel_mi(&d, TEXT, "s") {
            let c = d.attribute((TEXT, "c")).and_then(|v| v.parse().ok()).unwrap_or(1usize);
            s.push_str(&" ".repeat(c.min(1000)));
        } else if ozel_mi(&d, TEXT, "tab") {
            s.push('\t');
        } else if ozel_mi(&d, TEXT, "line-break") || (ozel_mi(&d, TEXT, "p") || ozel_mi(&d, TEXT, "h")) && !s.is_empty() && !s.ends_with('\n') {
            s.push('\n');
        }
    }
    s.trim_end_matches('\n').to_string()
}

impl<'a> Okuyucu<'a> {
    /// Yazının etkin biçimi: açık ekleme, biçim değişikliği ve yorum.
    fn etkin(&mut self, b: &Bicim) -> Bicim {
        let mut e = b.clone();
        if let Some((_, iz)) = self.iz.acik.last() {
            e.iz = Some(iz.clone());
        }
        if let Some((_, iz)) = self.iz.acik_bicim.last() {
            // ODF önceki biçimi saklamaz: ret biçimi değiştirmez.
            e.bicim_izi = Some(Rc::new(crate::belge::BicimIzi { yazar: iz.yazar.clone(), tarih: iz.tarih.clone(), onceki: b.temiz() }));
        }
        e.yorum = self.iz.acik_yorum.as_ref().map(|(_, k)| *k).or_else(|| self.iz.nokta_yorum.take());
        e
    }

    /// text:tracked-changes bölgeleri.
    fn degisiklikleri_oku(&mut self, n: Node) {
        for bolge in n.children().filter(|c| c.has_tag_name((TEXT, "changed-region"))) {
            let Some(id) = bolge.attribute((TEXT, "id")).or_else(|| bolge.attribute(("http://www.w3.org/XML/1998/namespace", "id"))) else { continue };
            let Some(oge) = bolge.children().find(|c| c.is_element()) else { continue };
            let tur = match oge.tag_name().name() {
                "insertion" => Some(crate::belge::IzTuru::Ekleme),
                "deletion" => Some(crate::belge::IzTuru::Silme),
                "format-change" => None,
                _ => continue,
            };
            let bilgi = oge.children().find(|c| c.has_tag_name((OFFICE, "change-info")));
            let alan = |ad: &str| bilgi.and_then(|b| b.children().find(|c| c.tag_name().name() == ad)).map(duz_metin).unwrap_or_default();
            let mut tarih = alan("date");
            if !tarih.is_empty() && !tarih.ends_with('Z') && !tarih[10.min(tarih.len())..].contains(['+', '-']) {
                tarih.push('Z');
            }
            let silinen: String = oge.children().filter(|c| ozel_mi(c, TEXT, "p") || ozel_mi(c, TEXT, "h")).map(duz_metin).collect();
            let iz = crate::belge::Iz::yeni(tur.unwrap_or(crate::belge::IzTuru::Ekleme), &alan("creator"), &tarih);
            self.iz.bolgeler.insert(id.to_string(), (tur, iz, silinen));
        }
    }

    /// office:annotation: yorum ya da yanıt.
    fn yorum_oku(&mut self, c: Node) {
        const LOEXT: &str = "urn:org:documentfoundation:names:experimental:office:xmlns:loext:1.0";
        let alan = |ad: &str| c.children().find(|d| d.tag_name().name() == ad).map(duz_metin).unwrap_or_default();
        let metin = c.children().filter(|d| ozel_mi(d, TEXT, "p") || ozel_mi(d, TEXT, "h")).map(duz_metin).collect::<Vec<_>>().join("\n");
        let kimlik = self.iz.yorumlar.iter().map(|y| y.kimlik + 1).max().unwrap_or(0);
        let ad = c.attribute((OFFICE, "name")).map(str::to_string);
        let ust_adi = c.attribute((LOEXT, "parent-name")).map(str::to_string);
        let mut tarih = alan("date");
        if !tarih.is_empty() && !tarih.ends_with('Z') {
            tarih.push('Z');
        }
        let yazar = alan("creator");
        let bas_harf = {
            let b = alan("creator-initials");
            if b.is_empty() { yazar.split_whitespace().filter_map(|k| k.chars().next()).flat_map(char::to_uppercase).take(3).collect() } else { b }
        };
        self.iz.yorumlar.push(crate::belge::Yorum {
            kimlik,
            yazar,
            bas_harf,
            tarih,
            metin,
            cozuldu: c.attribute((LOEXT, "resolved")) == Some("true"),
            ..Default::default()
        });
        if let Some(a) = &ad {
            self.iz.adlar.insert(a.clone(), kimlik);
        }
        if let Some(u) = ust_adi {
            self.iz.ust_adlari.push((kimlik, u));
            return;
        }
        let aralikli = ad.as_ref().is_some_and(|a| {
            c.document().descendants().any(|d| ozel_mi(&d, OFFICE, "annotation-end") && d.attribute((OFFICE, "name")) == Some(a.as_str()))
        });
        match ad {
            Some(a) if aralikli => self.iz.acik_yorum = Some((a, kimlik)),
            _ => self.iz.nokta_yorum = Some(kimlik),
        }
    }

    /// Satır içi öğeleri gezer.
    fn icerik(&mut self, n: Node, b: &Bicim, stil: Stil, t: &mut Toplanan) {
        for c in n.children() {
            if c.is_text() {
                // ODF'de ardışık boşluklar tek boşluktur (text:s ile çoğaltılır).
                let ham = c.text().unwrap_or("");
                let mut s = String::with_capacity(ham.len());
                let mut onceki_bosluk = t.metin.ends_with(' ');
                for ch in ham.chars() {
                    let ch = if matches!(ch, '\n' | '\r' | '\t') { ' ' } else { ch };
                    if ch == ' ' && onceki_bosluk {
                        continue;
                    }
                    onceki_bosluk = ch == ' ';
                    s.push(ch);
                }
                t.ekle(&s, &self.etkin(b));
                continue;
            }
            if !c.is_element() {
                continue;
            }
            let ns = c.tag_name().namespace();
            let ad = c.tag_name().name();
            if ns == Some(TEXT) {
                match ad {
                    "s" => {
                        let k = c.attribute((TEXT, "c")).and_then(|v| v.parse().ok()).unwrap_or(1usize);
                        t.ekle(&" ".repeat(k.min(1000)), &self.etkin(b));
                    }
                    "tab" => t.ekle("\t", &self.etkin(b)),
                    "line-break" => t.ekle("\n", &self.etkin(b)),
                    "span" => {
                        let mut yb = b.clone();
                        if let Some(sa) = c.attribute((TEXT, "style-name")) {
                            zincir_uygula(&mut yb, &self.st, "text", sa, stil, false);
                        }
                        self.icerik(c, &yb, stil, t);
                    }
                    "a" => {
                        let mut yb = b.clone();
                        let href = c.attribute((XLINK, "href")).unwrap_or("");
                        yb.kopru = Some(Rc::new(match href.strip_prefix('#') {
                            Some(y) => Kopru { yer_imi: y.to_string(), ..Default::default() },
                            None => Kopru { adres: href.to_string(), ..Default::default() },
                        }));
                        if let Some(sa) = c.attribute((TEXT, "style-name")) {
                            zincir_uygula(&mut yb, &self.st, "text", sa, stil, false);
                        }
                        self.icerik(c, &yb, stil, t);
                    }
                    "note" => {
                        let son = c.attribute((TEXT, "note-class")) == Some("endnote");
                        let no = c.children().find(|d| d.has_tag_name((TEXT, "note-citation"))).map(duz_metin).unwrap_or_else(|| "1".into());
                        let metin = c.children().find(|d| d.has_tag_name((TEXT, "note-body"))).map(duz_metin).unwrap_or_default();
                        let mut yb = b.clone();
                        yb.dikey = Dikey::Ust;
                        yb.alan = Some(Alan::yeni(AlanTuru::Not(Not { son, metin, ..Default::default() })));
                        t.ekle(&no, &self.etkin(&yb));
                    }
                    "sequence" => {
                        let mut yb = b.clone();
                        let etiket = c.attribute((TEXT, "name")).unwrap_or(tr("Şekil")).to_string();
                        yb.alan = Some(Alan::yeni(AlanTuru::Sira { etiket, kod: String::new() }));
                        t.ekle(&duz_metin(c), &self.etkin(&yb));
                    }
                    "bookmark-ref" | "reference-ref" | "sequence-ref" => {
                        let mut yb = b.clone();
                        let yer_imi = c.attribute((TEXT, "ref-name")).unwrap_or("").to_string();
                        yb.alan = Some(Alan::yeni(AlanTuru::Basvuru { yer_imi, kod: String::new() }));
                        t.ekle(&duz_metin(c), &self.etkin(&yb));
                    }
                    "bookmark" | "bookmark-start" => {
                        if let Some(a) = c.attribute((TEXT, "name")) {
                            t.yer_imleri.push(a.to_string());
                        }
                    }
                    "change-start" => {
                        let id = c.attribute((TEXT, "change-id")).unwrap_or("").to_string();
                        match self.iz.bolgeler.get(&id).cloned() {
                            Some((Some(crate::belge::IzTuru::Ekleme), iz, _)) => self.iz.acik.push((id, iz)),
                            Some((None, iz, _)) => self.iz.acik_bicim.push((id, iz)),
                            _ => {}
                        }
                    }
                    "change-end" => {
                        let id = c.attribute((TEXT, "change-id")).unwrap_or("");
                        self.iz.acik.retain(|(k, _)| k != id);
                        self.iz.acik_bicim.retain(|(k, _)| k != id);
                    }
                    "change" => {
                        let id = c.attribute((TEXT, "change-id")).unwrap_or("");
                        if let Some((Some(crate::belge::IzTuru::Silme), iz, metin)) = self.iz.bolgeler.get(id).cloned() {
                            let mut yb = b.clone();
                            yb.iz = Some(iz);
                            yb.yorum = self.iz.acik_yorum.as_ref().map(|(_, k)| *k);
                            t.ekle(&metin, &yb);
                        }
                    }
                    "bookmark-end" | "soft-page-break" | "reference-mark-end" => {}
                    _ => self.icerik(c, b, stil, t),
                }
            } else if ns == Some(DRAW) && ad == "frame" && c.children().any(|d| d.has_tag_name((DRAW, "image"))) {
                match self.resim(c) {
                    Some(r) => t.resimler.push(r),
                    None => self.cizim(c, t),
                }
            } else if ns == Some(DRAW) {
                self.cizim(c, t);
            } else if ns == Some(OFFICE) && ad == "annotation" {
                self.yorum_oku(c);
            } else if ns == Some(OFFICE) && ad == "annotation-end" {
                let ad = c.attribute((OFFICE, "name")).unwrap_or("");
                if self.iz.acik_yorum.as_ref().is_some_and(|(a, _)| a == ad) {
                    self.iz.acik_yorum = None;
                }
            } else {
                self.icerik(c, b, stil, t);
            }
        }
    }

    /// Çizim öğesi: Yazıt'ın kalem iziyse mürekkebe, yüzen çizimse ayrı
    /// bloğa; satır içiyse paragraf olduğu gibi korunur.
    fn cizim(&mut self, c: Node, t: &mut Toplanan) {
        if let Some(iz) = self.murekkep(c) {
            t.murekkep.push(Rc::new(iz));
            return;
        }
        if c.attribute((TEXT, "anchor-type")).unwrap_or("paragraph") == "as-char" {
            t.nesne = true;
            return;
        }
        let Some(h) = self.ham(c) else {
            t.nesne = true;
            return;
        };
        let mut p = Paragraf::yeni_blok(BlokTuru::Genel, String::new(), None);
        p.ozgun.clear();
        p.etiket = tr("Çizim").into();
        p.metin = duz_metin(c);
        // Gövdede yüzen çizim bir paragrafa bağlı durmalı.
        p.odf = Some(Rc::new(OdfHam { xml: format!(r#"<text:p text:style-name="Standard">{}</text:p>"#, h.xml), ..(*h).clone() }));
        p.duzelt();
        t.cizimler.push(p);
    }

    /// Yazıt'ın yazdığı kalem izi (svg:desc'te işaret): EMU noktaları.
    fn murekkep(&self, c: Node) -> Option<Cizgi> {
        let isaretli = c.children().any(|d| (d.has_tag_name((SVG, "desc")) || d.has_tag_name((SVG, "title"))) && duz_metin(d).trim() == crate::cizim::ISARET);
        if !isaretli {
            return None;
        }
        const EMU: f32 = 360000.0; // cm başına
        let cm_emu = |a: &str| c.attribute((SVG, a)).and_then(px).map(|v| v * 2.54 / 96.0 * EMU);
        let (x, y, en, boy) = (cm_emu("x").unwrap_or(0.0), cm_emu("y").unwrap_or(0.0), cm_emu("width")?, cm_emu("height")?);
        let sayilar = |s: &str| -> Vec<f32> { s.split(|ch: char| !(ch.is_ascii_digit() || ch == '.' || ch == '-')).filter_map(|v| v.parse().ok()).collect() };
        // Yol koordinat uzayı: viewBox ya da LibreOffice'in alt görünüm boyutu.
        let gorunum = |n: Node| -> Option<(f32, f32)> {
            let v = sayilar(n.attribute((SVG, "viewBox")).unwrap_or(""));
            if v.len() == 4 && v[2] > 0.0 && v[3] > 0.0 {
                return Some((v[2], v[3]));
            }
            let a = n.attributes().find(|a| a.name() == "sub-view-size")?;
            let v = sayilar(a.value());
            (v.len() == 2 && v[0] > 0.0 && v[1] > 0.0).then(|| (v[0], v[1]))
        };
        let (ham, (ge, gb)): (Vec<f32>, (f32, f32)) = if ozel_mi(&c, DRAW, "polyline") {
            (sayilar(c.attribute((DRAW, "points"))?), gorunum(c)?)
        } else if ozel_mi(&c, DRAW, "path") {
            (sayilar(c.attribute((SVG, "d"))?), gorunum(c)?)
        } else {
            let g = c.children().find(|d| d.has_tag_name((DRAW, "enhanced-geometry")))?;
            (sayilar(g.attribute((DRAW, "enhanced-path"))?), gorunum(g)?)
        };
        let noktalar: Vec<(i32, i32)> = ham.as_chunks::<2>().0.iter().map(|n| ((x + n[0] / ge * en).round() as i32, (y + n[1] / gb * boy).round() as i32)).collect();
        if noktalar.is_empty() {
            return None;
        }
        let g = c.attribute((DRAW, "style-name")).and_then(|a| self.st.bul("graphic", a)).map(|b| b.grafik.clone()).unwrap_or_default();
        let renk = g.get("stroke-color").and_then(|v| renk(v)).unwrap_or(0);
        let kalinlik = g.get("stroke-width").and_then(|v| px(v)).map_or(19050, |v| (v * 2.54 / 96.0 * EMU).round() as i32);
        let saydam = |a: &str| g.get(a).and_then(|v| v.trim_end_matches('%').parse::<f32>().ok()).is_some_and(|v| v < 90.0);
        Some(Cizgi { noktalar, renk, kalinlik: kalinlik.max(1), fosforlu: saydam("stroke-opacity") || saydam("opacity") })
    }

    /// Resim çerçevesi → resim bloğu (Yazıt'ın gösterebildiği biçimlerde).
    fn resim(&mut self, cerceve: Node) -> Option<Paragraf> {
        let img = cerceve.children().find(|c| c.has_tag_name((DRAW, "image")))?;
        if cerceve.children().any(|c| c.has_tag_name((DRAW, "object")) || c.has_tag_name((DRAW, "object-ole"))) {
            return None;
        }
        let yol = img.attribute((XLINK, "href"))?.trim_start_matches("./");
        let veri = self.dosyalar.get(yol)?.clone();
        let (uzanti, tur) = match image::guess_format(&veri).ok()? {
            image::ImageFormat::Png => ("png", "image/png"),
            image::ImageFormat::Jpeg => ("jpeg", "image/jpeg"),
            image::ImageFormat::Gif => ("gif", "image/gif"),
            image::ImageFormat::Bmp => ("bmp", "image/bmp"),
            _ => return None,
        };
        let (genis, gboy) = image::ImageReader::new(Cursor::new(&veri)).with_guessed_format().ok()?.into_dimensions().ok()?;
        let en = cerceve.attribute((SVG, "width")).and_then(px).unwrap_or(genis as f32);
        let boy = cerceve.attribute((SVG, "height")).and_then(px).unwrap_or(gboy as f32);
        self.resim_sira += 1;
        let sira = self.resim_sira;
        let kimlik = format!("rIdOdt{sira}");
        let ad = format!("odt-{sira}.{uzanti}");
        let ham = crate::docx::resim_xml(&kimlik, 5000 + sira, &ad, en, boy);
        let r = Resim { veri, en, boy, kimlik, yeni: Some(YeniResim { ad, icerik_turu: tur.into() }) };
        Some(Paragraf::yeni_blok(BlokTuru::Resim, ham, Some(Rc::new(r))))
    }

    /// Öğe standart öneklerle mi yazılmış (olduğu gibi taşınabilir mi).
    fn tasinir(&self, n: Node) -> bool {
        n.descendants().filter(|d| d.is_element()).all(|d| {
            let uygun = |uri: Option<&str>| {
                uri.is_none_or(|u| AD_ALANLARI.iter().find(|(_, x)| *x == u).is_some_and(|(onek, _)| d.lookup_prefix(u) == Some(*onek)))
            };
            uygun(d.tag_name().namespace()) && d.attributes().all(|a| uygun(a.namespace()))
        })
    }

    /// Özgün öğe: XML'i, başvurduğu otomatik stiller ve gömülü dosyalar.
    fn ham(&self, n: Node) -> Option<Rc<OdfHam>> {
        if !self.tasinir(n) {
            return None;
        }
        let mut stiller = Vec::new();
        let mut gorulen = HashSet::new();
        let mut dosyalar = Vec::new();
        for d in n.descendants().filter(|d| d.is_element()) {
            for a in d.attributes() {
                if a.name().ends_with("style-name") || a.name() == "list-style-name" {
                    let ad = a.value();
                    if gorulen.insert(ad.to_string()) {
                        if let Some(x) = self.st.ham.get(ad) {
                            stiller.push((ad.to_string(), x.clone()));
                        }
                    }
                }
                if a.namespace() == Some(XLINK) && a.name() == "href" {
                    let yol = a.value().trim_start_matches("./").trim_end_matches('/');
                    for (dy, v) in self.dosyalar.iter().filter(|(dy, _)| *dy == yol || dy.starts_with(&format!("{yol}/"))) {
                        let tur = self.turler.get(dy.as_str()).cloned().unwrap_or_default();
                        dosyalar.push((dy.clone(), v.clone(), tur));
                    }
                    // Alt nesnenin dizin girdisi (manifest'te ortam türüyle).
                    if let Some(t) = self.turler.get(&format!("{yol}/")) {
                        dosyalar.push((format!("{yol}/"), Vec::new(), t.clone()));
                    }
                }
            }
        }
        Some(Rc::new(OdfHam { xml: self.kaynak[n.range()].to_string(), stiller, dosyalar }))
    }

    fn paragraf(&mut self, n: Node, liste: bool, cikti: &mut Vec<Paragraf>) {
        let stil_adi = n.attribute((TEXT, "style-name")).unwrap_or("");
        let mut stil = if ozel_mi(&n, TEXT, "h") {
            match n.attribute((TEXT, "outline-level")).and_then(|v| v.parse::<u8>().ok()).unwrap_or(1) {
                1 => Stil::Baslik1,
                2 => Stil::Baslik2,
                _ => Stil::Baslik3,
            }
        } else {
            stil_turu(&self.st, stil_adi)
        };
        if liste && !stil.baslik_mi() {
            stil = Stil::Madde;
        }
        let ozellik = |a: &str| self.st.paragraf_ozelligi(stil_adi, a);
        if ozellik("break-before").as_deref() == Some("page") {
            cikti.push(Paragraf::yeni_blok(BlokTuru::SayfaSonu, crate::docx::sayfa_sonu_xml(), None));
        }
        let hiza = match ozellik("text-align").as_deref() {
            Some("center") => Hiza::Orta,
            Some("end" | "right") => Hiza::Sag,
            Some("justify") => Hiza::IkiYana,
            _ => Hiza::Sol,
        };
        // Girinti ve aralık yalnız doğrudan biçimden (otomatik stil).
        let mut aralik = Aralik::default();
        let mut cizgi = false;
        let mut duraklar = Vec::new();
        let mut kenarlik = None;
        if let Some(b) = self.st.bul("paragraph", stil_adi).filter(|b| b.otomatik) {
            let p = &b.paragraf;
            aralik.sol = p.get("margin-left").and_then(|v| twip(v)).filter(|v| *v != 0);
            aralik.sag = p.get("margin-right").and_then(|v| twip(v)).filter(|v| *v != 0);
            aralik.ilk = p.get("text-indent").and_then(|v| twip(v)).filter(|v| *v != 0);
            duraklar = b.duraklar.iter().map(|d| Durak { konum: d.konum + aralik.sol.unwrap_or(0), tur: d.tur }).collect();
            aralik.once = p.get("margin-top").and_then(|v| twip(v)).map(|v| v.max(0) as u32);
            aralik.sonra = p.get("margin-bottom").and_then(|v| twip(v)).map(|v| v.max(0) as u32);
            aralik.satir = match (p.get("line-height"), p.get("line-height-at-least")) {
                (Some(v), _) if v.ends_with('%') => v.trim_end_matches('%').parse::<f32>().ok().map(|y| Satir::Kat((y * 2.4).round() as u32)),
                (Some(v), _) => twip(v).map(|t| Satir::Tam(t.max(0) as u32)),
                (None, Some(v)) => twip(v).map(|t| Satir::EnAz(t.max(0) as u32)),
                _ => None,
            };
            cizgi = p.get("border-bottom").is_some_and(|v| v != "none") && p.get("border-top").is_none_or(|v| v == "none") && p.get("border").is_none();
            kenarlik = kenarlik_oku(p);
        }
        let mut taban = Bicim::default();
        zincir_uygula(&mut taban, &self.st, "paragraph", stil_adi, stil, true);
        let mut t = Toplanan::default();
        self.icerik(n, &taban, stil, &mut t);
        if t.nesne {
            // Çizim, metin kutusu, grafik: paragraf olduğu gibi korunur.
            let mut p = Paragraf::yeni_blok(BlokTuru::Genel, String::new(), None);
            p.ozgun.clear();
            p.etiket = tr("Çizim").into();
            p.metin = duz_metin(n);
            p.odf = self.ham(n);
            if p.odf.is_some() || !p.metin.is_empty() {
                p.duzelt();
                cikti.append(&mut t.resimler);
                cikti.push(p);
                return;
            }
        }
        // Yüzen çizimler: paragrafın metni yoksa paragraf olduğu gibi korunur,
        // varsa çizimler ayrı blok olur ve metin düzenlenebilir kalır.
        if !t.cizimler.is_empty() && t.metin.trim().is_empty() && t.resimler.is_empty() {
            let mut p = Paragraf::yeni_blok(BlokTuru::Genel, String::new(), None);
            p.ozgun.clear();
            p.etiket = tr("Çizim").into();
            p.metin = t.cizimler.iter().map(|c| c.metin.as_str()).filter(|m| !m.is_empty()).collect::<Vec<_>>().join("\n");
            p.odf = self.ham(n);
            if p.odf.is_some() {
                p.duzelt();
                cikti.push(p);
                return;
            }
        }
        cikti.append(&mut t.cizimler);
        for mut r in t.resimler.drain(..) {
            r.hiza = if hiza == Hiza::Sol { Hiza::Orta } else { hiza };
            cikti.push(r);
        }
        if t.metin.is_empty() && cizgi && t.murekkep.is_empty() {
            cikti.push(Paragraf::yeni_blok(BlokTuru::Cizgi, crate::docx::cizgi_xml(), None));
            return;
        }
        let bos_resimli = t.metin.trim().is_empty() && t.murekkep.is_empty() && cikti.last().is_some_and(|p| p.blok == BlokTuru::Resim) && t.dilimler.iter().all(|d| d.bicim.alan.is_none());
        if bos_resimli {
            return;
        }
        if t.dilimler.is_empty() {
            t.dilimler.push(Dilim { uzunluk: 0, bicim: taban });
        }
        let mut p = Paragraf { metin: t.metin, stil, hiza, dilimler: t.dilimler, aralik, duraklar, kenarlik, yer_imleri: t.yer_imleri, murekkep: t.murekkep, ..Default::default() };
        // Paragraf sonunda açık kalan ekleme: paragraf sonu da eklenmiş.
        p.isaret = self.iz.acik.last().map(|(_, iz)| iz.clone());
        p.duzelt();
        // Büyük harf (drop cap): ilk harf(ler) ayrılır.
        if let Some(uzunluk) = self.st.zincir("paragraph", stil_adi).iter().find_map(|(_, b)| b.damla.clone()) {
            let n = if uzunluk == "word" { p.metin.split_whitespace().next().map_or(1, |w| w.chars().count()) } else { uzunluk.parse().unwrap_or(1) };
            let bayt = p.metin.char_indices().nth(n).map_or(p.metin.len(), |(i, _)| i);
            if bayt > 0 && bayt < p.metin.len() {
                let (ilk, mut geri) = crate::belge::bol(&p, bayt);
                geri.harf = ilk.metin;
                geri.buyuk = 1;
                p = geri;
            }
        }
        cikti.push(p);
    }

    /// En üst listede şema ve grup belirlenir; iç listeler düzeyi artırır.
    fn liste(&mut self, n: Node, cikti: &mut Vec<Paragraf>, ust: Option<Liste>) {
        let l = match ust {
            Some(u) => Liste { duzey: (u.duzey + 1).min(crate::liste::EN_COK_DUZEY), ..u },
            None => {
                let stil = n.attribute((TEXT, "style-name")).unwrap_or("").to_string();
                let sema = self.st.liste_semalari.get(&stil).copied().unwrap_or(0);
                let devam = n
                    .attribute((TEXT, "continue-list"))
                    .and_then(|k| self.lo.kimlikler.get(k).copied())
                    .or_else(|| (n.attribute((TEXT, "continue-numbering")) == Some("true")).then(|| self.lo.son.get(&stil).copied()).flatten());
                let grup = if sema == 0 {
                    0
                } else {
                    devam.unwrap_or_else(|| {
                        self.lo.sayac += 1;
                        self.lo.sayac
                    })
                };
                if let Some(k) = n.attribute(("http://www.w3.org/XML/1998/namespace", "id")) {
                    self.lo.kimlikler.insert(k.to_string(), grup);
                }
                self.lo.son.insert(stil, grup);
                Liste { sema, duzey: 0, grup }
            }
        };
        for oge in n.children().filter(|c| c.has_tag_name((TEXT, "list-item")) || c.has_tag_name((TEXT, "list-header"))) {
            let madde = oge.has_tag_name((TEXT, "list-item"));
            for c in oge.children().filter(|c| c.is_element()) {
                if ozel_mi(&c, TEXT, "p") || ozel_mi(&c, TEXT, "h") {
                    self.paragraf(c, madde, cikti);
                    if let Some(p) = cikti.last_mut().filter(|p| madde && p.stil == Stil::Madde) {
                        p.liste = Some(l);
                    }
                } else if ozel_mi(&c, TEXT, "list") {
                    self.liste(c, cikti, Some(l));
                } else {
                    self.govde_ogesi(c, cikti);
                }
            }
        }
    }

    fn tablo(&mut self, n: Node) -> Paragraf {
        let satirlar = tablo_hucreleri(n);
        let sutun = satirlar.iter().map(Vec::len).max().unwrap_or(0);
        // Birleşik hücresiz, iç içe tablosuz tablo düzenlenebilir; değişmezse özgünüyle yazılır.
        let duz = !n.descendants().skip(1).any(|d| {
            d.has_tag_name((TABLE, "table")) || d.attribute((TABLE, "number-columns-spanned")).is_some() || d.attribute((TABLE, "number-rows-spanned")).is_some()
        }) && !satirlar.is_empty();
        if duz {
            let mut t = crate::cizelge::Tablo::metinden(&satirlar, crate::cizelge::varsayilan_en());
            t.okunan_kenarlik = Some(t.kenarlik);
            t.baslik = n.children().any(|c| c.has_tag_name((TABLE, "table-header-rows")));
            t.degisti = false;
            let mut p = crate::cizelge::paragraf(t);
            p.ozgun = vec![Rc::new(crate::belge::Ozgun { ham: tablo_docx(&satirlar), ..Default::default() })];
            p.odf = self.ham(n);
            return p;
        }
        let mut p = Paragraf::yeni_blok(BlokTuru::Genel, tablo_docx(&satirlar), None);
        p.etiket = trf("Tablo · {}×{}", &[&satirlar.len(), &sutun]);
        p.metin = onizleme(satirlar.iter().flatten().flat_map(|h| h.lines()));
        p.odf = self.ham(n);
        p.duzelt();
        p
    }

    fn dizin(&mut self, n: Node, etiket: &str) -> Paragraf {
        let govde = n.children().find(|c| c.has_tag_name((TEXT, "index-body")));
        let satirlar: Vec<String> = govde
            .map(|g| g.descendants().filter(|d| ozel_mi(d, TEXT, "p")).map(|d| duz_metin(d).replace('\t', " ")).filter(|s| !s.trim().is_empty()).collect())
            .unwrap_or_default();
        let figur = (etiket == crate::kaynakca::FIGURLER).then(|| n.descendants().find_map(|d| d.attribute((TEXT, "caption-sequence-name"))).unwrap_or(tr("Şekil")).to_string());
        let mut p = Paragraf::yeni_blok(BlokTuru::Genel, dizin_docx(figur.as_deref()), None);
        p.etiket = etiket.into();
        p.metin = format!("{etiket}\n{}", satirlar.join("\n"));
        p.odf = self.ham(n);
        p.duzelt();
        p
    }

    fn govde_ogesi(&mut self, c: Node, cikti: &mut Vec<Paragraf>) {
        if !c.is_element() {
            return;
        }
        let ns = c.tag_name().namespace();
        match (ns, c.tag_name().name()) {
            (Some(TEXT), "p" | "h") => self.paragraf(c, false, cikti),
            (Some(TEXT), "list") => self.liste(c, cikti, None),
            (Some(TABLE), "table") => cikti.push(self.tablo(c)),
            (Some(TEXT), "table-of-content") => cikti.push(self.dizin(c, crate::kaynakca::ICINDEKILER)),
            (Some(TEXT), "illustration-index" | "table-index") => cikti.push(self.dizin(c, crate::kaynakca::FIGURLER)),
            (Some(TEXT), "section" | "index-body") => {
                for d in c.children() {
                    self.govde_ogesi(d, cikti);
                }
            }
            (Some(TEXT), "alphabetical-index" | "bibliography" | "object-index" | "user-index") => {
                let mut p = self.dizin(c, tr("Dizin"));
                p.ozgun.clear();
                cikti.push(p);
            }
            (Some(TEXT), "sequence-decls" | "variable-decls" | "user-field-decls" | "tracked-changes" | "soft-page-break") => {}
            (Some(OFFICE), "forms") => {}
            (Some(DRAW), _) => {
                let mut p = Paragraf::yeni_blok(BlokTuru::Genel, String::new(), None);
                p.ozgun.clear();
                p.etiket = tr("Çizim").into();
                p.odf = self.ham(c);
                p.duzelt();
                cikti.push(p);
            }
            _ => {
                for d in c.children() {
                    self.govde_ogesi(d, cikti);
                }
            }
        }
    }
}

fn onizleme<'a>(parcalar: impl Iterator<Item = &'a str>) -> String {
    let mut v: Vec<&str> = Vec::new();
    let mut n = 0;
    for p in parcalar.map(str::trim).filter(|p| !p.is_empty()) {
        n += p.chars().count();
        v.push(p);
        if n > 300 {
            v.push("…");
            break;
        }
    }
    v.join(" · ")
}

/// Tablonun hücre metinleri (satır satır; birleşik hücreler boş).
fn tablo_hucreleri(n: Node) -> Vec<Vec<String>> {
    let mut satirlar = Vec::new();
    for s in n.descendants().filter(|d| d.has_tag_name((TABLE, "table-row"))) {
        // İç içe tablonun satırları dıştakinin hücresinde metin olarak kalır.
        if s.ancestors().filter(|a| a.has_tag_name((TABLE, "table"))).count() > 1 {
            continue;
        }
        let tekrar = s.attribute((TABLE, "number-rows-repeated")).and_then(|v| v.parse().ok()).unwrap_or(1usize).min(100);
        let mut hucreler = Vec::new();
        for h in s.children().filter(|c| c.has_tag_name((TABLE, "table-cell")) || c.has_tag_name((TABLE, "covered-table-cell"))) {
            let k = h.attribute((TABLE, "number-columns-repeated")).and_then(|v| v.parse().ok()).unwrap_or(1usize).min(64);
            let m = if h.has_tag_name((TABLE, "covered-table-cell")) { String::new() } else { duz_metin(h) };
            hucreler.extend(std::iter::repeat_n(m, k));
        }
        // Sondaki boş tekrarlar (hesap tablosu artıkları) atılır.
        while hucreler.len() > 1 && hucreler.last().is_some_and(|h: &String| h.is_empty()) {
            hucreler.pop();
        }
        for _ in 0..tekrar {
            satirlar.push(hucreler.clone());
        }
    }
    satirlar
}

fn kacir(s: &str) -> String {
    let mut x = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => x.push_str("&amp;"),
            '<' => x.push_str("&lt;"),
            '>' => x.push_str("&gt;"),
            '"' => x.push_str("&quot;"),
            c if (c as u32) < 0x20 && !matches!(c, '\t' | '\n' | '\r') => {}
            c => x.push(c),
        }
    }
    x
}

/// Hücre metinlerinden sade Word tablosu (ince kenarlıklı, eşit sütunlar).
pub fn tablo_docx(satirlar: &[Vec<String>]) -> String {
    let sutun = satirlar.iter().map(Vec::len).max().unwrap_or(1).max(1);
    let en = 9000 / sutun;
    let kenar = |a: &str| format!(r#"<w:{a} w:val="single" w:sz="4" w:space="0" w:color="auto"/>"#);
    let mut x = String::from(r#"<w:tbl><w:tblPr><w:tblW w:w="0" w:type="auto"/><w:tblBorders>"#);
    for a in ["top", "left", "bottom", "right", "insideH", "insideV"] {
        x.push_str(&kenar(a));
    }
    x.push_str(r#"</w:tblBorders><w:tblLook w:val="04A0"/></w:tblPr><w:tblGrid>"#);
    for _ in 0..sutun {
        x.push_str(&format!(r#"<w:gridCol w:w="{en}"/>"#));
    }
    x.push_str("</w:tblGrid>");
    for s in satirlar {
        x.push_str("<w:tr>");
        for k in 0..sutun {
            x.push_str(&format!(r#"<w:tc><w:tcPr><w:tcW w:w="{en}" w:type="dxa"/></w:tcPr>"#));
            let h = s.get(k).map(String::as_str).unwrap_or("");
            for satir in h.split('\n') {
                if satir.is_empty() {
                    x.push_str("<w:p/>");
                } else {
                    x.push_str(&format!(r#"<w:p><w:r><w:t xml:space="preserve">{}</w:t></w:r></w:p>"#, kacir(satir)));
                }
            }
            x.push_str("</w:tc>");
        }
        x.push_str("</w:tr>");
    }
    x.push_str("</w:tbl>");
    x
}

/// Word içindekiler alanı (Word açılışta yeniler).
fn dizin_docx(figur: Option<&str>) -> String {
    let (galeri, kod, baslik) = match figur {
        None => ("Table of Contents", r#"TOC \o "1-3" \h \z \u"#.to_string(), true),
        Some(e) => ("Table of Figures", format!(r#"TOC \h \z \c "{e}""#), false),
    };
    let mut x = format!(r#"<w:sdt><w:sdtPr><w:docPartObj><w:docPartGallery w:val="{galeri}"/><w:docPartUnique/></w:docPartObj></w:sdtPr><w:sdtContent>"#);
    if baslik {
        x.push_str(r#"<w:p><w:pPr><w:keepNext/><w:spacing w:before="240" w:after="120"/></w:pPr><w:r><w:rPr><w:b/><w:sz w:val="32"/></w:rPr><w:t>İçindekiler</w:t></w:r></w:p>"#);
    }
    x.push_str(&format!(
        r#"<w:p><w:r><w:fldChar w:fldCharType="begin" w:dirty="true"/></w:r><w:r><w:instrText xml:space="preserve"> {} </w:instrText></w:r><w:r><w:fldChar w:fldCharType="separate"/></w:r><w:r><w:t>Alanı güncelleyin.</w:t></w:r><w:r><w:fldChar w:fldCharType="end"/></w:r></w:p>"#,
        kacir(&kod)
    ));
    x.push_str("</w:sdtContent></w:sdt>");
    x
}

/// Word tablosu XML'inden hücre metinleri (kaba tarama: satır, hücre, paragraf).
fn docx_hucreleri(ham: &str) -> Vec<Vec<String>> {
    let parcala = |s: &str, ac: &str, kapa: &str| -> Vec<String> {
        let mut v = Vec::new();
        let mut kalan = s;
        while let Some(i) = kalan.find(ac) {
            let geri = &kalan[i..];
            // "<w:tc" "<w:tcPr" ile karışmasın.
            let sonraki = geri.as_bytes().get(ac.len()).copied();
            if !matches!(sonraki, Some(b'>' | b' ' | b'/')) {
                kalan = &geri[ac.len()..];
                continue;
            }
            let Some(j) = geri.find(kapa) else { break };
            v.push(geri[..j].to_string());
            kalan = &geri[j + kapa.len()..];
        }
        v
    };
    let metin = |s: &str| -> String {
        let mut cikti = String::new();
        for p in parcala(s, "<w:p", "</w:p>") {
            let mut satir = String::new();
            let mut kalan = p.as_str();
            while let Some(i) = kalan.find("<w:t") {
                let geri = &kalan[i + 4..];
                if !geri.starts_with('>') && !geri.starts_with(' ') {
                    kalan = geri;
                    continue;
                }
                let Some(b) = geri.find('>') else { break };
                let Some(j) = geri.find("</w:t>") else { break };
                if b < j {
                    satir.push_str(&geri[b + 1..j]);
                }
                kalan = &geri[j..];
            }
            if !cikti.is_empty() {
                cikti.push('\n');
            }
            cikti.push_str(&satir.replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&apos;", "'").replace("&amp;", "&"));
        }
        cikti
    };
    parcala(ham, "<w:tr", "</w:tr>").iter().map(|s| parcala(s, "<w:tc", "</w:tc>").iter().map(|h| metin(h)).collect()).collect()
}

fn bilgi_oku(okuyucu: &mut Okuyucu, n: Node) -> Bilgi {
    let mut b = Bilgi::default();
    for p in n.children().filter(|c| ozel_mi(c, TEXT, "p") || ozel_mi(c, TEXT, "h")) {
        let stil = p.attribute((TEXT, "style-name")).unwrap_or("");
        let hiza = match okuyucu.st.paragraf_ozelligi(stil, "text-align").as_deref() {
            Some("center") => Hiza::Orta,
            Some("end" | "right") => Hiza::Sag,
            _ => Hiza::Sol,
        };
        if let Some(s) = p.descendants().find(|d| ozel_mi(d, DRAW, "custom-shape") && d.attribute((DRAW, "name")).is_some_and(|a| a.starts_with("PowerPlusWaterMarkObject"))) {
            let metin = duz_metin(s);
            if !metin.trim().is_empty() {
                b.filigran = Some(Filigran { metin: metin.trim().to_string(), capraz: s.attribute((DRAW, "transform")).is_some_and(|t| t.contains("rotate")) });
            }
        }
        let numarali = p.descendants().any(|d| ozel_mi(&d, TEXT, "page-number"));
        // Filigran ve çizimler dışındaki metin.
        let mut metin = String::new();
        for d in p.descendants() {
            if d.ancestors().any(|a| a.tag_name().namespace() == Some(DRAW)) {
                continue;
            }
            if let Some(t) = d.text().filter(|_| d.is_text()) {
                if d.parent().is_some_and(|u| ozel_mi(&u, TEXT, "page-number") || ozel_mi(&u, TEXT, "page-count")) {
                    metin.push(if d.parent().is_some_and(|u| ozel_mi(&u, TEXT, "page-count")) { '\u{2}' } else { '\u{1}' });
                } else {
                    metin.push_str(t);
                }
            } else if ozel_mi(&d, TEXT, "s") || ozel_mi(&d, TEXT, "tab") {
                metin.push(' ');
            }
        }
        if numarali {
            b.numara = Some(hiza);
            // "Sayfa 1 / N", "- 1 -", "Sayfa 1", "1" biçimlerinden hangisi.
            let duz = metin.trim();
            // Belge başka bir dilde yazılmış olabilir: etkin dilin kalıbı da denenir.
            let yerel = |b: usize| crate::belge::numara_kalibi(b).replacen('1', "\u{1}", 1).replace('N', "\u{2}");
            let (bicim, kalan) = [
                (yerel(2), 2),
                ("Sayfa \u{1} / \u{2}".into(), 2),
                ("Sayfa \u{1} /\u{2}".into(), 2),
                ("- \u{1} -".into(), 3),
                (yerel(1), 1),
                ("Sayfa \u{1}".into(), 1),
                ("\u{1}".into(), 0),
            ]
                .iter()
                .find_map(|(k, b): &(String, usize)| duz.find(k.as_str()).map(|i| (*b, format!("{}{}", &duz[..i], &duz[i + k.len()..]))))
                .unwrap_or((0, duz.replace(['\u{1}', '\u{2}'], "")));
            b.bicim = bicim;
            let kalan = kalan.trim().to_string();
            if !kalan.is_empty() {
                b.metin = kalan;
                b.hiza = hiza;
            }
        } else if !metin.trim().is_empty() {
            if !b.metin.is_empty() {
                b.metin.push(' ');
            }
            b.metin.push_str(metin.trim());
            b.hiza = hiza;
        }
    }
    // Özgünü saklanır: Yazıt'ta değiştirilmedikçe olduğu gibi yazılır.
    b.odf = okuyucu.ham(n);
    b.degisti = b.odf.is_none();
    b
}

pub fn oku<R: Read + Seek>(okuyucu: R) -> Result<Belge, Hata> {
    let mut z = zip::ZipArchive::new(okuyucu)?;
    let mut dosyalar: HashMap<String, Vec<u8>> = HashMap::new();
    let mut toplam = 0u64;
    for i in 0..z.len() {
        let mut f = z.by_index(i)?;
        if f.is_dir() {
            continue;
        }
        toplam += f.size();
        if toplam > 512 << 20 {
            return Err(Hata::Bicim(tr("ODT paketi çok büyük.").into()));
        }
        let mut v = Vec::with_capacity(f.size() as usize);
        f.read_to_end(&mut v)?;
        dosyalar.insert(f.name().to_string(), v);
    }
    if dosyalar.contains_key("META-INF/manifest.xml") && manifest_sifreli(&dosyalar["META-INF/manifest.xml"]) {
        return Err(Hata::Bicim("SIFRELI".into()));
    }
    let metin = |ad: &str| -> Result<String, Hata> {
        dosyalar.get(ad).map(|v| String::from_utf8_lossy(v).into_owned()).ok_or_else(|| Hata::Bicim(trf("ODT paketinde {} yok.", &[&ad])))
    };
    let icerik = metin("content.xml")?;
    let stiller = metin("styles.xml").unwrap_or_default();
    let turler = dosyalar.get("META-INF/manifest.xml").map(|m| manifest_turleri(&String::from_utf8_lossy(m))).unwrap_or_default();
    let secenek = || roxmltree::ParsingOptions { allow_dtd: false, ..Default::default() };
    let icerik_doc = Document::parse_with_options(&icerik, secenek())?;
    let stil_doc = if stiller.is_empty() { None } else { Some(Document::parse_with_options(&stiller, secenek())?) };

    let mut st = Stiller::default();
    if let Some(d) = &stil_doc {
        for c in d.root_element().children().filter(|c| c.is_element()) {
            let otomatik = c.has_tag_name((OFFICE, "automatic-styles"));
            if otomatik || c.has_tag_name((OFFICE, "styles")) || c.has_tag_name((OFFICE, "font-face-decls")) {
                // styles.xml'in otomatik stilleri gövdede kullanılmaz (üst/alt bilgi için).
                st.oku(c, &stiller, false);
            }
        }
    }
    for c in icerik_doc.root_element().children().filter(|c| c.is_element()) {
        let otomatik = c.has_tag_name((OFFICE, "automatic-styles"));
        if otomatik || c.has_tag_name((OFFICE, "font-face-decls")) {
            st.oku(c, &icerik, otomatik);
        }
    }

    let mut ok = Okuyucu { st, dosyalar: &dosyalar, turler, kaynak: &icerik, resim_sira: 0, iz: IzDurumu::default(), lo: ListeOku::default() };
    let govde = icerik_doc
        .root_element()
        .descendants()
        .find(|n| n.has_tag_name((OFFICE, "text")))
        .ok_or_else(|| Hata::Bicim(tr("Bu bir metin belgesi değil (office:text yok).").into()))?;
    let izler = govde.children().find(|c| c.has_tag_name((TEXT, "tracked-changes")));
    if let Some(n) = izler {
        ok.degisiklikleri_oku(n);
    }
    let mut paragraflar = Vec::new();
    for c in govde.children() {
        ok.govde_ogesi(c, &mut paragraflar);
    }
    let mut belge = Belge::yeni(paragraflar);
    belge.izle = izler.is_some_and(|n| n.attribute((TEXT, "track-changes")) != Some("false"));
    // Heceleme: öntanımlı ya da Standard paragraf stilinde fo:hyphenate.
    let hece = |b: &StilBilgi| b.yazi.get("hyphenate").map(String::as_str) == Some("true");
    belge.heceleme = ok.st.varsayilan.get("paragraph").is_some_and(hece) || ok.st.harita.get(&("paragraph".to_string(), "Standard".to_string())).is_some_and(hece);
    belge.yorumlar = std::mem::take(&mut ok.iz.yorumlar);
    for (kimlik, ad) in std::mem::take(&mut ok.iz.ust_adlari) {
        let ust = ok.iz.adlar.get(&ad).copied().filter(|u| *u != kimlik);
        if let Some(y) = belge.yorumlar.iter_mut().find(|y| y.kimlik == kimlik) {
            y.ust = ust;
        }
    }

    // Sayfa düzeni, üst/alt bilgi: ilk ana sayfa.
    if let Some(d) = &stil_doc {
        if let Some(ana) = d.descendants().find(|n| n.has_tag_name((STYLE, "master-page"))) {
            let duzen = ana.attribute((STYLE, "page-layout-name")).unwrap_or("");
            if let Some(o) = ok.st.sayfa_duzenleri.get(duzen).cloned() {
                belge.sayfa = sayfa_oku(&o, ok.st.sayfa_sutunlari.get(duzen));
                // Gövde üst/alt bilgi alanının ardından başlar.
                let alan = |onek: &str, bosluk: &str| {
                    let t = |a: &str| o.get(&format!("{onek}{a}")).and_then(|v| twip(v)).unwrap_or(0).max(0) as u32;
                    t("min-height").max(t("height")).max(t(bosluk))
                };
                if ana.children().any(|c| c.has_tag_name((STYLE, "header"))) {
                    belge.sayfa.ust += alan("header-", "margin-bottom");
                }
                if ana.children().any(|c| c.has_tag_name((STYLE, "footer"))) {
                    belge.sayfa.alt += alan("footer-", "margin-top");
                }
            }
            // Üst/alt bilginin hiza stilleri styles.xml'in otomatik stillerinde.
            let mut bst = Stiller::default();
            for c in d.root_element().children().filter(|c| c.is_element()) {
                bst.oku(c, &stiller, c.has_tag_name((OFFICE, "automatic-styles")));
            }
            let mut bo = Okuyucu { st: bst, dosyalar: &dosyalar, turler: ok.turler.clone(), kaynak: &stiller, resim_sira: 0, iz: IzDurumu::default(), lo: ListeOku::default() };
            if let Some(u) = ana.children().find(|c| c.has_tag_name((STYLE, "header"))) {
                belge.ust = bilgi_oku(&mut bo, u);
            }
            if let Some(a) = ana.children().find(|c| c.has_tag_name((STYLE, "footer"))) {
                belge.alt = bilgi_oku(&mut bo, a);
            }
        }
        belge.sayfa.satir_no = d
            .descendants()
            .find(|n| n.has_tag_name((TEXT, "linenumbering-configuration")))
            .and_then(|n| n.attribute((TEXT, "number-lines")))
            == Some("true");
    }
    Ok(belge)
}

fn sayfa_oku(o: &HashMap<String, String>, sutun: Option<&(u8, Option<String>)>) -> Sayfa {
    let mut s = Sayfa::default();
    let t = |a: &str| o.get(a).and_then(|v| twip(v)).map(|v| v.max(0) as u32);
    if let (Some(en), Some(boy)) = (t("page-width"), t("page-height")) {
        if en > 1000 && boy > 1000 {
            (s.en, s.boy) = (en, boy);
        }
    }
    s.ust = t("margin-top").unwrap_or(s.ust);
    s.alt = t("margin-bottom").unwrap_or(s.alt);
    s.sol = t("margin-left").unwrap_or(s.sol);
    s.sag = t("margin-right").unwrap_or(s.sag);
    s.renk = o.get("background-color").and_then(|v| renk(v)).filter(|r| *r != 0xffffff);
    if let Some((sayi, aralik)) = sutun.filter(|(n, _)| *n > 1) {
        s.sutun = Sutun { sayi: *sayi, bosluk: aralik.as_deref().and_then(twip).map_or(720, |v| v.max(0) as u32), enler: Vec::new() };
    }
    s.degisti = true;
    s
}

fn manifest_turleri(m: &str) -> HashMap<String, String> {
    let Ok(d) = Document::parse(m) else { return HashMap::new() };
    const MF: &str = "urn:oasis:names:tc:opendocument:xmlns:manifest:1.0";
    d.descendants()
        .filter(|n| n.has_tag_name((MF, "file-entry")))
        .filter_map(|n| Some((n.attribute((MF, "full-path"))?.to_string(), n.attribute((MF, "media-type")).unwrap_or("").to_string())))
        .collect()
}

fn manifest_sifreli(m: &[u8]) -> bool {
    String::from_utf8_lossy(m).contains("encryption-data")
}

// ---------------------------------------------------------------- yazma

struct Yazici<'a> {
    belge: &'a Belge,
    /// Otomatik stiller: anahtar (özellikler) → ad; sırayla XML.
    p_adlari: HashMap<String, String>,
    t_adlari: HashMap<String, String>,
    otomatik: Vec<String>,
    ek_stil_adlari: HashSet<String>,
    /// Paket dosyaları: (yol, veri, ortam türü).
    dosyalar: Vec<(String, Vec<u8>, String)>,
    resim_adlari: HashMap<*const Resim, String>,
    iz_stilleri: HashMap<(u32, i32, bool), String>,
    iz_sayac: u32,
    not_sayac: u32,
    cerceve_sayac: u32,
    tablo_sayac: u32,
    diziler: Vec<String>,
    /// Kaydedilemeyen içerik (uyarı için).
    kayip: HashSet<&'static str>,
    /// İzlenen değişikliklerin bölgeleri (text:changed-region).
    degisiklikler: Vec<String>,
    /// Yazılan yorumlar (annotation adı tekrarlanmasın).
    yorum_yazilan: HashSet<u32>,
    /// Eklenen paragraf sonunun bitişi: sonraki paragrafın başında yazılır.
    bekleyen_son: Option<usize>,
}

fn degisiklik_bilgisi(iz: &crate::belge::Iz) -> String {
    bilgi(&iz.yazar, &iz.tarih)
}

fn bilgi(yazar: &str, tarih: &str) -> String {
    let tarih = if tarih.is_empty() { "1970-01-01T00:00:00".to_string() } else { tarih.trim_end_matches('Z').to_string() };
    format!("<office:change-info><dc:creator>{}</dc:creator><dc:date>{}</dc:date></office:change-info>", kacir(yazar), kacir(&tarih))
}

fn sayfa_sonu_stili() -> &'static str {
    "YzKirma"
}

impl<'a> Yazici<'a> {
    fn p_stil(&mut self, ust: &str, par: &str, yazi: &str) -> String {
        let anahtar = format!("{ust}|{par}|{yazi}");
        if let Some(a) = self.p_adlari.get(&anahtar) {
            return a.clone();
        }
        let ad = format!("YzP{}", self.p_adlari.len() + 1);
        let mut x = format!(r#"<style:style style:name="{ad}" style:family="paragraph" style:parent-style-name="{ust}">"#);
        if !par.is_empty() {
            x.push_str(par);
        }
        if !yazi.is_empty() {
            x.push_str(&format!("<style:text-properties {yazi}/>"));
        }
        x.push_str("</style:style>");
        self.otomatik.push(x);
        self.p_adlari.insert(anahtar, ad.clone());
        ad
    }

    fn t_stil(&mut self, yazi: &str) -> String {
        if let Some(a) = self.t_adlari.get(yazi) {
            return a.clone();
        }
        let ad = format!("YzT{}", self.t_adlari.len() + 1);
        self.otomatik.push(format!(r#"<style:style style:name="{ad}" style:family="text"><style:text-properties {yazi}/></style:style>"#));
        self.t_adlari.insert(yazi.to_string(), ad.clone());
        ad
    }

    fn ham_ekle(&mut self, h: &OdfHam, x: &mut String) {
        x.push_str(&h.xml);
        for (ad, s) in &h.stiller {
            if self.ek_stil_adlari.insert(ad.clone()) {
                self.otomatik.push(s.clone());
            }
        }
        for d in &h.dosyalar {
            if !self.dosyalar.iter().any(|(y, ..)| *y == d.0) {
                self.dosyalar.push(d.clone());
            }
        }
    }

    fn resim_yolu(&mut self, r: &Rc<Resim>) -> Option<String> {
        let anahtar = Rc::as_ptr(r);
        if let Some(y) = self.resim_adlari.get(&anahtar) {
            return Some(y.clone());
        }
        let (uzanti, tur) = match image::guess_format(&r.veri).ok()? {
            image::ImageFormat::Png => ("png", "image/png"),
            image::ImageFormat::Jpeg => ("jpg", "image/jpeg"),
            image::ImageFormat::Gif => ("gif", "image/gif"),
            image::ImageFormat::Bmp => ("bmp", "image/bmp"),
            _ => return None,
        };
        let yol = format!("Pictures/resim{}.{uzanti}", self.resim_adlari.len() + 1);
        self.dosyalar.push((yol.clone(), r.veri.clone(), tur.into()));
        self.resim_adlari.insert(anahtar, yol.clone());
        Some(yol)
    }

    fn cerceve(&mut self, yol: &str, en: f32, boy: f32, x: &mut String) {
        self.cerceve_sayac += 1;
        x.push_str(&format!(
            r#"<draw:frame draw:style-name="YzCerceve" draw:name="Resim{}" text:anchor-type="as-char" svg:width="{}" svg:height="{}" draw:z-index="0"><draw:image xlink:href="{yol}" xlink:type="simple" xlink:show="embed" xlink:actuate="onLoad"/></draw:frame>"#,
            self.cerceve_sayac,
            cm_px(en),
            cm_px(boy)
        ));
    }

    /// Biçimin ODF yazı özellikleri (paragraf stilinden farklı olanlar).
    fn yazi_ozellikleri(b: &Bicim) -> String {
        let mut v: Vec<String> = Vec::new();
        if let Some(k) = b.kalin {
            let w = if k { "bold" } else { "normal" };
            v.push(format!(r#"fo:font-weight="{w}" style:font-weight-asian="{w}" style:font-weight-complex="{w}""#));
        }
        if let Some(i) = b.italik {
            let s = if i { "italic" } else { "normal" };
            v.push(format!(r#"fo:font-style="{s}" style:font-style-asian="{s}" style:font-style-complex="{s}""#));
        }
        let kopru = b.kopru.is_some();
        if b.alti && !kopru {
            v.push(r#"style:text-underline-style="solid" style:text-underline-width="auto" style:text-underline-color="font-color""#.into());
        }
        if b.ustu {
            v.push(r#"style:text-line-through-style="solid" style:text-line-through-type="single""#.into());
        }
        if let Some(r) = b.renk {
            v.push(format!(r##"fo:color="#{r:06x}""##));
        }
        if let Some((_, r, _)) = b.vurgu.and_then(|i| VURGULAR.get(i as usize)) {
            v.push(format!(r##"fo:background-color="#{r:06x}""##));
        }
        if let Some(p) = b.punto {
            let pt = p as f32 / 2.0;
            v.push(format!(r#"fo:font-size="{pt}pt" style:font-size-asian="{pt}pt" style:font-size-complex="{pt}pt""#));
        }
        if let Some(a) = &b.yazi_tipi {
            let a = kacir(a);
            v.push(format!(r#"fo:font-family="'{a}'" style:font-family-asian="'{a}'" style:font-family-complex="'{a}'""#));
        }
        match b.dikey {
            Dikey::Ust => v.push(r#"style:text-position="super 58%""#.into()),
            Dikey::Alt => v.push(r#"style:text-position="sub 58%""#.into()),
            Dikey::Normal => {}
        }
        v.join(" ")
    }

    /// Metin: boşluk, sekme ve satır sonları ODF öğeleriyle.
    fn metin_yaz(s: &str, x: &mut String, onceki_bosluk: &mut bool) {
        let mut bosluk = 0usize;
        let bosalt = |bosluk: &mut usize, x: &mut String, onceki: &mut bool| {
            if *bosluk == 0 {
                return;
            }
            // İlk boşluk düz yazılabilir (öncesi boşluk değilse); kalanlar text:s.
            let mut n = *bosluk;
            if !*onceki {
                x.push(' ');
                n -= 1;
            }
            if n == 1 {
                x.push_str("<text:s/>");
            } else if n > 1 {
                x.push_str(&format!(r#"<text:s text:c="{n}"/>"#));
            }
            *bosluk = 0;
            *onceki = true;
        };
        for c in s.chars() {
            match c {
                ' ' => bosluk += 1,
                '\t' => {
                    bosalt(&mut bosluk, x, onceki_bosluk);
                    x.push_str("<text:tab/>");
                    *onceki_bosluk = true;
                }
                '\n' => {
                    bosalt(&mut bosluk, x, onceki_bosluk);
                    x.push_str("<text:line-break/>");
                    *onceki_bosluk = true;
                }
                c => {
                    bosalt(&mut bosluk, x, onceki_bosluk);
                    x.push_str(&kacir(&c.to_string()));
                    *onceki_bosluk = false;
                }
            }
        }
        // Paragraf sonundaki boşluklar da korunsun.
        if bosluk > 0 {
            if !*onceki_bosluk {
                x.push(' ');
                bosluk -= 1;
            }
            if bosluk > 0 {
                x.push_str(&format!(r#"<text:s text:c="{bosluk}"/>"#));
            }
            *onceki_bosluk = true;
        }
    }

    fn not_yaz(&mut self, n: &Not, gosterim: &str, x: &mut String) {
        self.not_sayac += 1;
        let (sinif, stil) = if n.son { ("endnote", "Endnote") } else { ("footnote", "Footnote") };
        x.push_str(&format!(r#"<text:note text:id="ftn{}" text:note-class="{sinif}"><text:note-citation>{}</text:note-citation><text:note-body>"#, self.not_sayac, kacir(gosterim)));
        for satir in n.metin.split('\n') {
            x.push_str(&format!(r#"<text:p text:style-name="{stil}">"#));
            let mut b = false;
            Self::metin_yaz(satir, x, &mut b);
            x.push_str("</text:p>");
        }
        x.push_str("</text:note-body></text:note>");
    }

    /// Biçim değişikliği bölgesi; numarası döner.
    fn bicim_bolgesi(&mut self, yazar: &str, tarih: &str) -> usize {
        let no = self.degisiklikler.len() + 1;
        self.degisiklikler.push(format!(
            r#"<text:changed-region xml:id="ct{no}" text:id="ct{no}"><text:format-change>{}</text:format-change></text:changed-region>"#,
            bilgi(yazar, tarih)
        ));
        no
    }

    fn satirlar_yaz(&mut self, p: &Paragraf, x: &mut String) {
        if let Some(no) = self.bekleyen_son.take() {
            x.push_str(&format!(r#"<text:change-end text:change-id="ct{no}"/>"#));
        }
        let par_bicimi = p.par_izi.as_ref().map(|iz| self.bicim_bolgesi(&iz.yazar, &iz.tarih));
        if let Some(no) = par_bicimi {
            x.push_str(&format!(r#"<text:change-start text:change-id="ct{no}"/>"#));
        }
        self.satirlar_yaz_ic(p, x);
        if let Some(no) = par_bicimi {
            x.push_str(&format!(r#"<text:change-end text:change-id="ct{no}"/>"#));
        }
        if let Some(iz) = p.isaret.as_ref().filter(|i| i.tur == crate::belge::IzTuru::Ekleme) {
            // Eklenen paragraf sonu: bu paragrafın sonundan sonrakinin başına.
            let no = self.degisiklikler.len() + 1;
            self.degisiklikler.push(format!(
                r#"<text:changed-region xml:id="ct{no}" text:id="ct{no}"><text:insertion>{}</text:insertion></text:changed-region>"#,
                degisiklik_bilgisi(iz)
            ));
            x.push_str(&format!(r#"<text:change-start text:change-id="ct{no}"/>"#));
            self.bekleyen_son = Some(no);
        }
    }

    fn satirlar_yaz_ic(&mut self, p: &Paragraf, x: &mut String) {
        let mut onceki = false;
        if !p.harf.is_empty() {
            Self::metin_yaz(&p.harf, x, &mut onceki);
        }
        let mut acik_yorum: Option<u32> = None;
        for (r, b) in p.araliklar() {
            if r.is_empty() {
                continue;
            }
            if acik_yorum.is_some() && b.yorum != acik_yorum {
                x.push_str(&format!(r#"<office:annotation-end office:name="yz{}"/>"#, acik_yorum.take().unwrap_or_default()));
            }
            let parca = &p.metin[r];
            if let Some(a) = &b.alan {
                match &a.tur {
                    AlanTuru::Not(n) => {
                        self.not_yaz(n, parca, x);
                        onceki = false;
                        continue;
                    }
                    AlanTuru::Resim(r) => {
                        if let Some(yol) = self.resim_yolu(r) {
                            self.cerceve(&yol, r.en, r.boy, x);
                        }
                        onceki = false;
                        continue;
                    }
                    AlanTuru::Sira { etiket, .. } => {
                        if !self.diziler.contains(etiket) {
                            self.diziler.push(etiket.clone());
                        }
                        let e = kacir(etiket);
                        x.push_str(&format!(r#"<text:sequence text:name="{e}" text:formula="ooow:{e}+1" style:num-format="1">{}</text:sequence>"#, kacir(parca)));
                        onceki = false;
                        continue;
                    }
                    AlanTuru::Basvuru { yer_imi, .. } => {
                        x.push_str(&format!(r#"<text:bookmark-ref text:reference-format="text" text:ref-name="{}">{}</text:bookmark-ref>"#, kacir(yer_imi), kacir(parca)));
                        onceki = false;
                        continue;
                    }
                }
            }
            // Yorum: aralığın başında not, paragraftaki son parçasında bitiş.
            let yorum = b.yorum.and_then(|k| self.belge.yorumlar.iter().find(|y| y.kimlik == k));
            if let Some(y) = yorum {
                if self.yorum_yazilan.insert(y.kimlik) {
                    acik_yorum = Some(y.kimlik);
                    x.push_str(&format!(
                        r#"<office:annotation office:name="yz{}"{}><dc:creator>{}</dc:creator><dc:date>{}</dc:date>"#,
                        y.kimlik,
                        if y.cozuldu { r#" loext:resolved="true""# } else { "" },
                        kacir(&y.yazar),
                        kacir(y.tarih.trim_end_matches('Z'))
                    ));
                    for satir in y.metin.split('\n') {
                        x.push_str(&format!("<text:p>{}</text:p>", kacir(satir)));
                    }
                    x.push_str("</office:annotation>");
                    // Yanıtlar: aynı yerde, üstüne bağlı notlar.
                    let yanitlar: Vec<_> = self.belge.yorumlar.iter().filter(|z| z.ust == Some(y.kimlik)).collect();
                    for z in yanitlar {
                        x.push_str(&format!(
                            r#"<office:annotation office:name="yz{}" loext:parent-name="yz{}"{}><dc:creator>{}</dc:creator><dc:date>{}</dc:date>"#,
                            z.kimlik,
                            y.kimlik,
                            if z.cozuldu { r#" loext:resolved="true""# } else { "" },
                            kacir(&z.yazar),
                            kacir(z.tarih.trim_end_matches('Z'))
                        ));
                        for satir in z.metin.split('\n') {
                            x.push_str(&format!("<text:p>{}</text:p>", kacir(satir)));
                        }
                        x.push_str("</office:annotation>");
                    }
                }
            }
            // İzlenen değişiklik: eklenen metin işaretler arasında, silinen
            // metin bölgede saklanır.
            if let Some(iz) = &b.iz {
                let no = self.degisiklikler.len() + 1;
                match iz.tur {
                    crate::belge::IzTuru::Silme => {
                        self.degisiklikler.push(format!(
                            r#"<text:changed-region xml:id="ct{no}" text:id="ct{no}"><text:deletion>{}<text:p>{}</text:p></text:deletion></text:changed-region>"#,
                            degisiklik_bilgisi(iz),
                            kacir(parca)
                        ));
                        x.push_str(&format!(r#"<text:change text:change-id="ct{no}"/>"#));
                        onceki = false;
                        continue;
                    }
                    crate::belge::IzTuru::Ekleme => {
                        self.degisiklikler.push(format!(
                            r#"<text:changed-region xml:id="ct{no}" text:id="ct{no}"><text:insertion>{}</text:insertion></text:changed-region>"#,
                            degisiklik_bilgisi(iz)
                        ));
                        x.push_str(&format!(r#"<text:change-start text:change-id="ct{no}"/>"#));
                    }
                }
            }
            let mut ekleme_no = b.iz.as_ref().filter(|i| i.tur == crate::belge::IzTuru::Ekleme).map(|_| self.degisiklikler.len());
            if let (None, Some(iz)) = (&b.iz, &b.bicim_izi) {
                let no = self.bicim_bolgesi(&iz.yazar, &iz.tarih);
                x.push_str(&format!(r#"<text:change-start text:change-id="ct{no}"/>"#));
                ekleme_no = Some(no);
            }
            let ozellik = Self::yazi_ozellikleri(b);
            if let Some(k) = &b.kopru {
                let hedef = if k.adres.is_empty() { format!("#{}", k.yer_imi) } else { k.adres.clone() };
                x.push_str(&format!(r#"<text:a xlink:type="simple" xlink:href="{}" text:style-name="Internet_20_link" text:visited-style-name="Visited_20_Internet_20_Link">"#, kacir(&hedef)));
            }
            if ozellik.is_empty() {
                Self::metin_yaz(parca, x, &mut onceki);
            } else {
                let ad = self.t_stil(&ozellik);
                x.push_str(&format!(r#"<text:span text:style-name="{ad}">"#));
                Self::metin_yaz(parca, x, &mut onceki);
                x.push_str("</text:span>");
            }
            if b.kopru.is_some() {
                x.push_str("</text:a>");
            }
            if let Some(no) = ekleme_no {
                x.push_str(&format!(r#"<text:change-end text:change-id="ct{no}"/>"#));
            }
        }
        if let Some(k) = acik_yorum {
            x.push_str(&format!(r#"<office:annotation-end office:name="yz{k}"/>"#));
        }
    }

    fn paragraf_ozellikleri(p: &Paragraf, kirma: bool, ek: &str) -> String {
        let mut v: Vec<String> = Vec::new();
        match p.hiza {
            Hiza::Sol => {}
            Hiza::Orta => v.push(r#"fo:text-align="center""#.into()),
            Hiza::Sag => v.push(r#"fo:text-align="end""#.into()),
            Hiza::IkiYana => v.push(r#"fo:text-align="justify""#.into()),
        }
        let a = p.aralik;
        if let Some(s) = a.sol {
            v.push(format!(r#"fo:margin-left="{}""#, cm(s as f32)));
        }
        if let Some(s) = a.sag {
            v.push(format!(r#"fo:margin-right="{}""#, cm(s as f32)));
        }
        if let Some(s) = a.ilk {
            v.push(format!(r#"fo:text-indent="{}""#, cm(s as f32)));
        }
        if let Some(s) = a.once {
            v.push(format!(r#"fo:margin-top="{}""#, cm(s as f32)));
        }
        if let Some(s) = a.sonra {
            v.push(format!(r#"fo:margin-bottom="{}""#, cm(s as f32)));
        }
        if let Some(k) = p.kenarlik {
            use crate::belge::{ALT, SAG, SOL, UST};
            let cizgi = format!("{:.2}pt solid #{:06X}", k.kalinlik as f32 / 8.0, k.renk);
            for (ad, bit) in [("top", UST), ("bottom", ALT), ("left", SOL), ("right", SAG)] {
                v.push(format!(r#"fo:border-{ad}="{}""#, if k.kenarlar & bit != 0 { cizgi.as_str() } else { "none" }));
            }
            if k.kenarlar != 0 {
                v.push(r#"fo:padding="0.05cm""#.into());
            }
            if let Some(g) = k.golge {
                v.push(format!(r##"fo:background-color="#{g:06X}""##));
            }
        }
        match a.satir {
            Some(Satir::Kat(k)) => v.push(format!(r#"fo:line-height="{}%""#, (k as f32 / 2.4).round())),
            Some(Satir::Tam(t)) => v.push(format!(r#"fo:line-height="{}""#, cm(t as f32))),
            Some(Satir::EnAz(t)) => v.push(format!(r#"style:line-height-at-least="{}""#, cm(t as f32))),
            None => {}
        }
        if kirma {
            v.push(r#"fo:break-before="page""#.into());
        }
        if !ek.is_empty() {
            v.push(ek.into());
        }
        let damla = (p.buyuk != 0 && !p.harf.is_empty())
            .then(|| format!(r#"<style:drop-cap style:lines="3" style:length="{}" style:distance="0.1cm"/>"#, p.harf.chars().count()));
        // ODF'de duraklar paragrafın sol girintisinden ölçülür.
        let duraklar = (!p.duraklar.is_empty()).then(|| {
            let ic: String = p
                .duraklar
                .iter()
                .map(|d| {
                    let tur = match d.tur {
                        DurakTuru::Sol => "left",
                        DurakTuru::Orta => "center",
                        DurakTuru::Sag => "right",
                    };
                    format!(r#"<style:tab-stop style:position="{}" style:type="{tur}"/>"#, cm((d.konum - a.sol.unwrap_or(0)) as f32))
                })
                .collect();
            format!("<style:tab-stops>{ic}</style:tab-stops>")
        });
        // Şema sırası: önce duraklar, sonra büyük harf.
        let icerik = (duraklar.is_some() || damla.is_some()).then(|| format!("{}{}", duraklar.unwrap_or_default(), damla.unwrap_or_default()));
        if v.is_empty() && icerik.is_none() {
            return String::new();
        }
        match icerik {
            Some(d) => format!("<style:paragraph-properties {}>{d}</style:paragraph-properties>", v.join(" ")),
            None => format!("<style:paragraph-properties {}/>", v.join(" ")),
        }
    }

    fn paragraf_yaz(&mut self, p: &Paragraf, kirma: bool, x: &mut String) {
        let (etiket, ust, duzey) = match p.stil {
            Stil::Baslik1 => ("h", "Heading_20_1", 1),
            Stil::Baslik2 => ("h", "Heading_20_2", 2),
            Stil::Baslik3 => ("h", "Heading_20_3", 3),
            Stil::Alinti => ("p", "Quotations", 0),
            Stil::Madde => ("p", "List_20_Bullet", 0),
            Stil::Normal => ("p", "Standard", 0),
        };
        let par = Self::paragraf_ozellikleri(p, kirma, "");
        let ad = if par.is_empty() { ust.to_string() } else { self.p_stil(ust, &par, "") };
        if etiket == "h" {
            x.push_str(&format!(r#"<text:h text:style-name="{ad}" text:outline-level="{duzey}">"#));
        } else {
            x.push_str(&format!(r#"<text:p text:style-name="{ad}">"#));
        }
        for y in &p.yer_imleri {
            x.push_str(&format!(r#"<text:bookmark-start text:name="{}"/>"#, kacir(y)));
        }
        for iz in &p.murekkep {
            self.iz_yaz(iz, x);
        }
        self.satirlar_yaz(p, x);
        for y in &p.yer_imleri {
            x.push_str(&format!(r#"<text:bookmark-end text:name="{}"/>"#, kacir(y)));
        }
        x.push_str(if etiket == "h" { "</text:h>" } else { "</text:p>" });
        // Word'den gelen kilitli paragrafın içindeki öğeler yazıya dönüşmez.
        if p.tur == Tur::Kilitli {
            for (anahtar, ad) in [("resim", tr("satır içi resimler")), ("yorum", tr("yorumlar")), (tr("formül"), tr("Word formülleri")), ("dipnot", tr("Word dipnotları")), (tr("değişiklik"), tr("izlenen değişiklikler"))] {
                if p.etiket.contains(anahtar) {
                    self.kayip.insert(ad);
                }
            }
        }
    }

    /// Kalem izi: paragrafa bağlı, metnin önünde çoklu çizgi (Yazıt geri
    /// okusun diye svg:desc'te işaret).
    fn iz_yaz(&mut self, iz: &Cizgi, x: &mut String) {
        if iz.noktalar.is_empty() {
            return;
        }
        let anahtar = (iz.renk & 0xff_ffff, iz.kalinlik.max(1), iz.fosforlu);
        let stil = match self.iz_stilleri.get(&anahtar) {
            Some(a) => a.clone(),
            None => {
                let ad = format!("YzIz{}", self.iz_stilleri.len() + 1);
                let saydam = if iz.fosforlu { r#" svg:stroke-opacity="45%""# } else { "" };
                self.otomatik.push(format!(
                    r##"<style:style style:name="{ad}" style:family="graphic"><style:graphic-properties draw:stroke="solid" svg:stroke-color="#{:06x}" svg:stroke-width="{}"{saydam} svg:stroke-linecap="round" draw:stroke-linejoin="round" draw:fill="none" draw:shadow="hidden" style:run-through="foreground" style:wrap="run-through" style:number-wrapped-paragraphs="no-limit" style:vertical-pos="from-top" style:vertical-rel="paragraph" style:horizontal-pos="from-left" style:horizontal-rel="paragraph" style:flow-with-text="false"/></style:style>"##,
                    anahtar.0,
                    emu_cm(anahtar.1)
                ));
                self.iz_stilleri.insert(anahtar, ad.clone());
                ad
            }
        };
        let (sol, ust, sag, alt) = iz.sinir();
        let (en, boy) = ((sag - sol).max(1), (alt - ust).max(1));
        let noktalar: Vec<String> = if iz.noktalar.len() == 1 {
            vec!["0,0".into(), "1,0".into()]
        } else {
            iz.noktalar.iter().map(|&(a, b)| format!("{},{}", a - sol, b - ust)).collect()
        };
        self.iz_sayac += 1;
        x.push_str(&format!(
            r#"<draw:polyline text:anchor-type="paragraph" draw:z-index="{}" draw:name="Mürekkep {}" draw:style-name="{stil}" svg:x="{}" svg:y="{}" svg:width="{}" svg:height="{}" svg:viewBox="0 0 {en} {boy}" draw:points="{}"><svg:desc>{}</svg:desc></draw:polyline>"#,
            self.iz_sayac,
            self.iz_sayac,
            emu_cm(sol),
            emu_cm(ust),
            emu_cm(en),
            emu_cm(boy),
            noktalar.join(" "),
            crate::cizim::ISARET
        ));
    }

    /// Düz metin satırlarını paragraf olarak.
    fn duz_paragraflar(&mut self, metin: &str, kirma: bool, x: &mut String) {
        for (i, satir) in metin.split('\n').enumerate() {
            let ad = if i == 0 && kirma { sayfa_sonu_stili().to_string() } else { "Standard".to_string() };
            x.push_str(&format!(r#"<text:p text:style-name="{ad}">"#));
            let mut b = false;
            Self::metin_yaz(satir, x, &mut b);
            x.push_str("</text:p>");
        }
    }

    fn hucreler_tablosu(&mut self, satirlar: &[Vec<String>], x: &mut String) {
        self.tablo_sayac += 1;
        let sutun = satirlar.iter().map(Vec::len).max().unwrap_or(1).max(1);
        x.push_str(&format!(r#"<table:table table:name="Tablo{}" table:style-name="YzTablo"><table:table-column table:style-name="YzSutun" table:number-columns-repeated="{sutun}"/>"#, self.tablo_sayac));
        for s in satirlar {
            x.push_str("<table:table-row>");
            for k in 0..sutun {
                x.push_str(r#"<table:table-cell table:style-name="YzHucre" office:value-type="string">"#);
                for satir in s.get(k).map(String::as_str).unwrap_or("").split('\n') {
                    x.push_str(r#"<text:p text:style-name="Table_20_Contents">"#);
                    let mut b = false;
                    Self::metin_yaz(satir, x, &mut b);
                    x.push_str("</text:p>");
                }
                x.push_str("</table:table-cell>");
            }
            x.push_str("</table:table-row>");
        }
        x.push_str("</table:table>");
    }

    /// Otomatik stil (aile, özellik XML'i); aynısı bir kez yazılır.
    fn o_stil(&mut self, aile: &str, ozellik: &str) -> String {
        let anahtar = format!("@{aile}|{ozellik}");
        if let Some(a) = self.p_adlari.get(&anahtar) {
            return a.clone();
        }
        let ad = format!("YzO{}", self.p_adlari.len() + 1);
        self.otomatik.push(format!(r#"<style:style style:name="{ad}" style:family="{aile}">{ozellik}</style:style>"#));
        self.p_adlari.insert(anahtar, ad.clone());
        ad
    }

    /// Yazıt tablosu: sütun genişlikleri, birleşimler, dolgular ve kenarlıklar.
    fn tablo_yaz(&mut self, t: &crate::cizelge::Tablo, x: &mut String) {
        use crate::cizelge::{Birlesim, Kenarlik};
        self.tablo_sayac += 1;
        let cm = |twip: u32| twip as f32 / 567.0;
        let toplam: u32 = t.sutunlar.iter().sum();
        let ts = self.o_stil("table", &format!(r#"<style:table-properties style:width="{:.3}cm" table:align="left" fo:margin-top="0.2cm" fo:margin-bottom="0.2cm"/>"#, cm(toplam)));
        x.push_str(&format!(r#"<table:table table:name="Tablo{}" table:style-name="{ts}">"#, self.tablo_sayac));
        for w in &t.sutunlar {
            let cs = self.o_stil("table-column", &format!(r#"<style:table-column-properties style:column-width="{:.3}cm"/>"#, cm(*w)));
            x.push_str(&format!(r#"<table:table-column table:style-name="{cs}"/>"#));
        }
        let n_satir = t.satirlar.len();
        let n_sutun = t.sutun_sayisi();
        let cizgi = "0.5pt solid #000000";
        for (r, satir) in t.satirlar.iter().enumerate() {
            if t.baslik && r == 0 {
                x.push_str("<table:table-header-rows>");
            }
            x.push_str("<table:table-row>");
            let baslar = t.baslangiclar(r);
            for (k, h) in satir.hucreler.iter().enumerate() {
                let span = h.yayilim.max(1) as usize;
                if h.dikey == Birlesim::Devam {
                    for _ in 0..span {
                        x.push_str("<table:covered-table-cell/>");
                    }
                    continue;
                }
                let c = baslar[k];
                let son_r = if h.dikey == Birlesim::Bas { t.birlesim_sonu(r, k) } else { r };
                let (ust, alt, sol, sag) = (r == 0, son_r + 1 == n_satir, c == 0, c + span == n_sutun);
                let kenar = |var: bool| if var { cizgi } else { "none" };
                let mut oz = match t.kenarlik {
                    Kenarlik::Hepsi => format!(r#"fo:border="{cizgi}""#),
                    Kenarlik::Dis => format!(r#"fo:border-top="{}" fo:border-bottom="{}" fo:border-left="{}" fo:border-right="{}""#, kenar(ust), kenar(alt), kenar(sol), kenar(sag)),
                    Kenarlik::Yatay => format!(r#"fo:border-top="{cizgi}" fo:border-bottom="{cizgi}" fo:border-left="none" fo:border-right="none""#),
                    Kenarlik::Yok => r#"fo:border="none""#.to_string(),
                };
                if let Some(d) = h.dolgu {
                    oz.push_str(&format!(r##" fo:background-color="#{d:06x}""##));
                }
                let hs = self.o_stil("table-cell", &format!(r#"<style:table-cell-properties fo:padding="0.1cm" {oz}/>"#));
                x.push_str(&format!(r#"<table:table-cell table:style-name="{hs}" office:value-type="string""#));
                if span > 1 {
                    x.push_str(&format!(r#" table:number-columns-spanned="{span}""#));
                }
                if son_r > r {
                    x.push_str(&format!(r#" table:number-rows-spanned="{}""#, son_r - r + 1));
                }
                x.push('>');
                for p in &h.paragraflar {
                    self.paragraf_yaz(p, false, x);
                }
                if h.paragraflar.is_empty() {
                    x.push_str(r#"<text:p text:style-name="Standard"/>"#);
                }
                x.push_str("</table:table-cell>");
                for _ in 1..span {
                    x.push_str("<table:covered-table-cell/>");
                }
            }
            x.push_str("</table:table-row>");
            if t.baslik && r == 0 {
                x.push_str("</table:table-header-rows>");
            }
        }
        x.push_str("</table:table>");
    }

    fn dizin_yaz(&mut self, p: &Paragraf, x: &mut String) {
        let figur = p.etiket == crate::kaynakca::FIGURLER;
        let satirlar: Vec<&str> = p.metin.lines().skip(1).filter(|s| !s.trim().is_empty()).collect();
        let (oge, kaynak, baslik) = if figur {
            ("illustration-index", r#"<text:illustration-index-source text:caption-sequence-name="Şekil"><text:index-title-template text:style-name="Illustration_20_Index_20_Heading">Figürler tablosu</text:index-title-template><text:illustration-index-entry-template text:style-name="Illustration_20_Index_20_1"><text:index-entry-text/><text:index-entry-tab-stop style:type="right" style:leader-char="."/><text:index-entry-page-number/></text:illustration-index-entry-template></text:illustration-index-source>"#.to_string(), tr("Figürler tablosu"))
        } else {
            let mut k = String::from(r#"<text:table-of-content-source text:outline-level="3"><text:index-title-template text:style-name="Contents_20_Heading">İçindekiler</text:index-title-template>"#);
            for d in 1..=3 {
                k.push_str(&format!(r#"<text:table-of-content-entry-template text:outline-level="{d}" text:style-name="Contents_20_{d}"><text:index-entry-link-start text:style-name="Index_20_Link"/><text:index-entry-chapter/><text:index-entry-text/><text:index-entry-link-end/><text:index-entry-tab-stop style:type="right" style:leader-char="."/><text:index-entry-page-number/></text:table-of-content-entry-template>"#));
            }
            k.push_str("</text:table-of-content-source>");
            ("table-of-content", k, tr("İçindekiler"))
        };
        self.tablo_sayac += 1;
        x.push_str(&format!(r#"<text:{oge} text:name="{baslik}{}" text:protected="true">{kaynak}<text:index-body><text:index-title text:name="{baslik}{}_Baslik"><text:p text:style-name="Contents_20_Heading">{baslik}</text:p></text:index-title>"#, self.tablo_sayac, self.tablo_sayac));
        for s in satirlar {
            let girinti = s.len() - s.trim_start().len();
            let duzey = (girinti / 6 + 1).min(3);
            x.push_str(&format!(r#"<text:p text:style-name="Contents_20_{duzey}">{}</text:p>"#, kacir(s.trim())));
        }
        x.push_str(&format!("</text:index-body></text:{oge}>"));
    }

    fn nesne_yaz(&mut self, p: &Paragraf, kirma: bool, x: &mut String) {
        let ust = if kirma { sayfa_sonu_stili() } else { "Standard" };
        let hiza = match p.hiza {
            Hiza::Sol => "",
            Hiza::Sag => r#"<style:paragraph-properties fo:text-align="end"/>"#,
            _ => r#"<style:paragraph-properties fo:text-align="center"/>"#,
        };
        let ad = if hiza.is_empty() { ust.to_string() } else { self.p_stil(ust, hiza, "") };
        match p.nesne.as_deref() {
            Some(Nesne::Cizim(_) | Nesne::Grafik(_)) => match crate::yazdir::nesne_png(p) {
                Some((veri, en, boy)) => {
                    let r = Rc::new(Resim { veri, en, boy, ..Default::default() });
                    let yol = self.resim_yolu(&r).unwrap_or_default();
                    x.push_str(&format!(r#"<text:p text:style-name="{ad}">"#));
                    self.cerceve(&yol, en, boy, x);
                    x.push_str("</text:p>");
                }
                None => {
                    self.kayip.insert(tr("çizim"));
                }
            },
            Some(Nesne::Denklem(d)) => {
                let t = self.t_stil(r#"fo:font-style="italic" fo:font-family="'Noto Serif'""#);
                x.push_str(&format!(r#"<text:p text:style-name="{}"><text:span text:style-name="{t}">{}</text:span></text:p>"#, self.p_stil(ust, r#"<style:paragraph-properties fo:text-align="center"/>"#, ""), kacir(&crate::denklem::gorunum(d))));
            }
            Some(Nesne::Onay { isaretli, etiket }) => {
                x.push_str(&format!(r#"<text:p text:style-name="{ust}">{} {}</text:p>"#, if *isaretli { "☑" } else { "☐" }, kacir(etiket)));
            }
            Some(n @ (Nesne::Liste { .. } | Nesne::Alan { .. })) => {
                let m = n.duz_metin();
                x.push_str(&format!(r#"<text:p text:style-name="{ust}">{}</text:p>"#, kacir(&m)));
            }
            None => {}
        }
    }

    fn blok_yaz(&mut self, p: &Paragraf, kirma: bool, x: &mut String) {
        match p.blok {
            BlokTuru::Cizgi => {
                let ad = self.p_stil(
                    if kirma { sayfa_sonu_stili() } else { "Standard" },
                    r#"<style:paragraph-properties fo:border-bottom="0.75pt solid #808080" fo:padding-bottom="0.05cm" fo:margin-bottom="0.2cm" fo:border-top="none" fo:border-left="none" fo:border-right="none"/>"#,
                    "",
                );
                x.push_str(&format!(r#"<text:p text:style-name="{ad}"/>"#));
            }
            BlokTuru::Resim => {
                let Some(r) = &p.resim else { return };
                match self.resim_yolu(r) {
                    Some(yol) => {
                        let tmp = Paragraf { hiza: if p.hiza == Hiza::Sol { Hiza::Sol } else { p.hiza }, ..Default::default() };
                        let par = Self::paragraf_ozellikleri(&tmp, kirma, "");
                        let ad = if par.is_empty() { "Standard".to_string() } else { self.p_stil("Standard", &par, "") };
                        x.push_str(&format!(r#"<text:p text:style-name="{ad}">"#));
                        self.cerceve(&yol, r.en, r.boy, x);
                        x.push_str("</text:p>");
                    }
                    None => {
                        self.kayip.insert(tr("resim"));
                    }
                }
            }
            BlokTuru::Nesne => self.nesne_yaz(p, kirma, x),
            BlokTuru::Tablo => {
                if kirma {
                    x.push_str(&format!(r#"<text:p text:style-name="{}"/>"#, sayfa_sonu_stili()));
                }
                match (&p.odf, &p.tablo) {
                    (Some(h), Some(t)) if !t.degisti => self.ham_ekle(&h.clone(), x),
                    (_, Some(t)) => self.tablo_yaz(&t.clone(), x),
                    (Some(h), None) => self.ham_ekle(&h.clone(), x),
                    (None, None) => {}
                }
            }
            BlokTuru::SayfaSonu | BlokTuru::BolumSonu => {}
            BlokTuru::Genel => {
                if kirma {
                    x.push_str(&format!(r#"<text:p text:style-name="{}"/>"#, sayfa_sonu_stili()));
                }
                if let Some(h) = &p.odf {
                    self.ham_ekle(&h.clone(), x);
                } else if p.etiket == crate::kaynakca::ICINDEKILER || p.etiket == crate::kaynakca::FIGURLER {
                    self.dizin_yaz(p, x);
                } else if let Some(h) = p.ozgun.first().filter(|o| o.ham.contains("<w:tbl")) {
                    let satirlar = docx_hucreleri(&h.ham);
                    self.hucreler_tablosu(&satirlar, x);
                } else if !p.metin.is_empty() {
                    self.duz_paragraflar(&p.metin, false, x);
                }
            }
        }
    }

    fn govde(&mut self) -> String {
        let mut x = String::new();
        let mut kirma = false;
        // Açık listeler (her biri için öğe açık mı) ve açık listenin şema/grubu.
        let mut yigin: Vec<bool> = Vec::new();
        let mut acik: Option<(u8, u32)> = None;
        // Grubun son liste kimliği: araya giren paragraftan sonra numara sürer.
        let mut kimlikler: HashMap<u32, String> = HashMap::new();
        let kapat = |yigin: &mut Vec<bool>, x: &mut String| {
            while let Some(oge) = yigin.pop() {
                if oge {
                    x.push_str("</text:list-item>");
                }
                x.push_str("</text:list>");
            }
        };
        // Bölüm sonu ODT'de sayfa sonu olur (bölümün kendi sayfa ayarı yazılmaz).
        let gecisler = crate::bolum::gecisler(&self.belge.paragraflar, self.belge.sayfa.tur);
        for (sira, p) in self.belge.paragraflar.iter().enumerate() {
            if let Some(g) = gecisler[sira] {
                kirma |= g.yeni_sayfa();
                if crate::bolum::sayfasi(p) != (Sayfa { tur: crate::bolum::sayfasi(p).tur, degisti: false, renk: None, ..self.belge.sayfa.clone() }) {
                    self.kayip.insert(tr("bölümlerin ayrı sayfa düzeni"));
                }
                continue;
            }
            let l = if p.tur == Tur::Blok { None } else { p.liste_bilgisi() };
            if acik.is_some() && l.map(|l| (l.sema, l.grup)) != acik {
                kapat(&mut yigin, &mut x);
                acik = None;
            }
            if p.tur == Tur::Blok {
                if p.blok == BlokTuru::SayfaSonu {
                    kirma = true;
                    continue;
                }
                self.blok_yaz(p, kirma, &mut x);
                kirma = false;
                continue;
            }
            if let Some(l) = l {
                let d = l.duzey.min(crate::liste::EN_COK_DUZEY) as usize;
                while yigin.len() > d + 1 {
                    if yigin.pop() == Some(true) {
                        x.push_str("</text:list-item>");
                    }
                    x.push_str("</text:list>");
                }
                if yigin.len() == d + 1 && yigin[d] {
                    x.push_str("</text:list-item>");
                    yigin[d] = false;
                }
                while yigin.len() < d + 1 {
                    if yigin.is_empty() {
                        let kimlik = format!("yzl{}_{}", l.grup, kimlikler.len());
                        let devam = match kimlikler.get(&l.grup) {
                            Some(k) if l.sema != 0 => format!(r#" text:continue-list="{k}""#),
                            _ => String::new(),
                        };
                        x.push_str(&format!(r#"<text:list xml:id="{kimlik}" text:style-name="YzListe{}"{devam}>"#, l.sema));
                        kimlikler.insert(l.grup, kimlik);
                        acik = Some((l.sema, l.grup));
                    } else {
                        if let Some(oge) = yigin.last_mut().filter(|o| !**o) {
                            x.push_str("<text:list-item>");
                            *oge = true;
                        }
                        x.push_str("<text:list>");
                    }
                    yigin.push(false);
                }
                x.push_str("<text:list-item>");
                yigin[d] = true;
                self.paragraf_yaz(p, kirma, &mut x);
            } else {
                self.paragraf_yaz(p, kirma, &mut x);
            }
            kirma = false;
        }
        kapat(&mut yigin, &mut x);
        if kirma {
            x.push_str(&format!(r#"<text:p text:style-name="{}"/>"#, sayfa_sonu_stili()));
        }
        x
    }
}

/// Yazıt liste şemalarının ODF liste stilleri (YzListe0…).
fn liste_stilleri() -> String {
    use crate::liste::{duzey_bicimi, hukuki, Tur, MADDELER, SEMALAR};
    let mut x = String::new();
    for s in 0..SEMALAR.len() as u8 {
        x.push_str(&format!(r#"<text:list-style style:name="YzListe{s}">"#));
        for d in 0..9u8 {
            let (tur, ayrac) = duzey_bicimi(s, d);
            let sol = 0.635 * (d as f32 + 1.0);
            let ozellik = format!(
                r#"<style:list-level-properties text:list-level-position-and-space-mode="label-alignment"><style:list-level-label-alignment text:label-followed-by="listtab" text:list-tab-stop-position="{sol:.3}cm" fo:text-indent="-0.635cm" fo:margin-left="{sol:.3}cm"/></style:list-level-properties>"#
            );
            if tur == Tur::Madde {
                x.push_str(&format!(r#"<text:list-level-style-bullet text:level="{}" text:bullet-char="{}">{ozellik}</text:list-level-style-bullet>"#, d + 1, MADDELER[d as usize % 3]));
            } else {
                let goster = if hukuki(s) { format!(r#" text:display-levels="{}""#, d + 1) } else { String::new() };
                x.push_str(&format!(
                    r#"<text:list-level-style-number text:level="{}" style:num-format="{}" style:num-suffix="{ayrac}"{goster}>{ozellik}</text:list-level-style-number>"#,
                    d + 1,
                    tur.odf()
                ));
            }
        }
        x.push_str("</text:list-style>");
    }
    x
}

fn kok_ad_alanlari() -> String {
    AD_ALANLARI.iter().map(|(o, u)| format!(r#" xmlns:{o}="{u}""#)).collect()
}

const SABIT_OTOMATIK: &str = concat!(
    r#"<style:style style:name="YzKirma" style:family="paragraph" style:parent-style-name="Standard"><style:paragraph-properties fo:break-before="page"/></style:style>"#,
    r#"<style:style style:name="YzCerceve" style:family="graphic"><style:graphic-properties style:vertical-pos="top" style:vertical-rel="baseline" fo:padding="0cm" fo:border="none" style:mirror="none" fo:clip="rect(0cm, 0cm, 0cm, 0cm)"/></style:style>"#,
    r#"<style:style style:name="YzTablo" style:family="table"><style:table-properties style:width="17cm" table:align="margins" fo:margin-top="0.2cm" fo:margin-bottom="0.2cm"/></style:style>"#,
    r#"<style:style style:name="YzSutun" style:family="table-column"/>"#,
    r#"<style:style style:name="YzHucre" style:family="table-cell"><style:table-cell-properties fo:padding="0.1cm" fo:border="0.5pt solid #000000"/></style:style>"#,
);

/// Ortak stiller: Yazıt'ın ekrandaki görünüşüne yakın.
const ORTAK_STILLER: &str = concat!(
    r#"<style:default-style style:family="paragraph"><style:paragraph-properties fo:orphans="2" fo:widows="2" style:writing-mode="page"/><style:text-properties style:font-name="Carlito" fo:font-family="Carlito, 'Liberation Sans', sans-serif" fo:font-size="11pt" fo:language="tr" fo:country="TR" style:font-size-asian="11pt" style:font-size-complex="11pt"/></style:default-style>"#,
    r#"<style:default-style style:family="graphic"><style:graphic-properties draw:shadow-offset-x="0.3cm" draw:shadow-offset-y="0.3cm"/></style:default-style>"#,
    r#"<style:style style:name="Standard" style:family="paragraph" style:class="text"><style:paragraph-properties fo:margin-top="0cm" fo:margin-bottom="0.212cm" fo:line-height="115%"/></style:style>"#,
    r#"<style:style style:name="Heading" style:family="paragraph" style:parent-style-name="Standard" style:next-style-name="Standard" style:class="text"><style:paragraph-properties fo:margin-top="0.423cm" fo:margin-bottom="0.212cm" fo:keep-with-next="always"/><style:text-properties fo:font-weight="bold" style:font-weight-asian="bold" style:font-weight-complex="bold"/></style:style>"#,
    r#"<style:style style:name="Heading_20_1" style:display-name="Heading 1" style:family="paragraph" style:parent-style-name="Heading" style:next-style-name="Standard" style:default-outline-level="1" style:class="text"><style:paragraph-properties fo:margin-top="0.847cm"/><style:text-properties fo:font-size="19.5pt" style:font-size-asian="19.5pt" style:font-size-complex="19.5pt"/></style:style>"#,
    r#"<style:style style:name="Heading_20_2" style:display-name="Heading 2" style:family="paragraph" style:parent-style-name="Heading" style:next-style-name="Standard" style:default-outline-level="2" style:class="text"><style:paragraph-properties fo:margin-top="0.635cm"/><style:text-properties fo:font-size="15.75pt" style:font-size-asian="15.75pt" style:font-size-complex="15.75pt"/></style:style>"#,
    r#"<style:style style:name="Heading_20_3" style:display-name="Heading 3" style:family="paragraph" style:parent-style-name="Heading" style:next-style-name="Standard" style:default-outline-level="3" style:class="text"><style:paragraph-properties fo:margin-top="0.635cm"/><style:text-properties fo:font-size="13.5pt" style:font-size-asian="13.5pt" style:font-size-complex="13.5pt"/></style:style>"#,
    r##"<style:style style:name="Quotations" style:family="paragraph" style:parent-style-name="Standard" style:class="html"><style:paragraph-properties fo:margin-left="1.2cm" fo:padding-left="0.2cm" fo:border-left="1.5pt solid #1f7ae0"/><style:text-properties fo:color="#595959" fo:font-style="italic" style:font-style-asian="italic" style:font-style-complex="italic"/></style:style>"##,
    r#"<style:style style:name="List_20_Bullet" style:display-name="List Bullet" style:family="paragraph" style:parent-style-name="Standard" style:class="list"><style:paragraph-properties fo:margin-bottom="0.053cm"/></style:style>"#,
    r#"<style:style style:name="Table_20_Contents" style:display-name="Table Contents" style:family="paragraph" style:parent-style-name="Standard" style:class="extra"><style:paragraph-properties fo:margin-bottom="0cm"/></style:style>"#,
    r##"<style:style style:name="Header" style:family="paragraph" style:parent-style-name="Standard" style:class="extra"><style:text-properties fo:font-size="9pt" fo:color="#595959"/></style:style>"##,
    r##"<style:style style:name="Footer" style:family="paragraph" style:parent-style-name="Standard" style:class="extra"><style:text-properties fo:font-size="9pt" fo:color="#595959"/></style:style>"##,
    r#"<style:style style:name="Footnote" style:family="paragraph" style:parent-style-name="Standard" style:class="extra"><style:paragraph-properties fo:margin-left="0.6cm" fo:text-indent="-0.6cm" fo:margin-bottom="0cm"/><style:text-properties fo:font-size="10pt"/></style:style>"#,
    r#"<style:style style:name="Endnote" style:family="paragraph" style:parent-style-name="Standard" style:class="extra"><style:paragraph-properties fo:margin-left="0.6cm" fo:text-indent="-0.6cm" fo:margin-bottom="0cm"/><style:text-properties fo:font-size="10pt"/></style:style>"#,
    r#"<style:style style:name="Contents_20_Heading" style:display-name="Contents Heading" style:family="paragraph" style:parent-style-name="Heading" style:class="index"><style:text-properties fo:font-size="16pt"/></style:style>"#,
    r#"<style:style style:name="Contents_20_1" style:display-name="Contents 1" style:family="paragraph" style:parent-style-name="Standard" style:class="index"><style:paragraph-properties fo:margin-left="0cm"><style:tab-stops><style:tab-stop style:position="16cm" style:type="right" style:leader-style="dotted" style:leader-text="."/></style:tab-stops></style:paragraph-properties></style:style>"#,
    r#"<style:style style:name="Contents_20_2" style:display-name="Contents 2" style:family="paragraph" style:parent-style-name="Standard" style:class="index"><style:paragraph-properties fo:margin-left="0.5cm"><style:tab-stops><style:tab-stop style:position="15.5cm" style:type="right" style:leader-style="dotted" style:leader-text="."/></style:tab-stops></style:paragraph-properties></style:style>"#,
    r#"<style:style style:name="Contents_20_3" style:display-name="Contents 3" style:family="paragraph" style:parent-style-name="Standard" style:class="index"><style:paragraph-properties fo:margin-left="1cm"><style:tab-stops><style:tab-stop style:position="15cm" style:type="right" style:leader-style="dotted" style:leader-text="."/></style:tab-stops></style:paragraph-properties></style:style>"#,
    r#"<style:style style:name="Illustration_20_Index_20_Heading" style:display-name="Figure Index Heading" style:family="paragraph" style:parent-style-name="Heading" style:class="index"/>"#,
    r#"<style:style style:name="Illustration_20_Index_20_1" style:display-name="Figure Index 1" style:family="paragraph" style:parent-style-name="Standard" style:class="index"/>"#,
    r##"<style:style style:name="Internet_20_link" style:display-name="Internet link" style:family="text"><style:text-properties fo:color="#0563c1" style:text-underline-style="solid" style:text-underline-width="auto" style:text-underline-color="font-color"/></style:style>"##,
    r##"<style:style style:name="Visited_20_Internet_20_Link" style:display-name="Visited Internet Link" style:family="text"><style:text-properties fo:color="#800080" style:text-underline-style="solid" style:text-underline-width="auto" style:text-underline-color="font-color"/></style:style>"##,
    r#"<style:style style:name="Index_20_Link" style:display-name="Index Link" style:family="text"/>"#,
    r#"<text:notes-configuration text:note-class="footnote" text:citation-style-name="Footnote_20_Symbol" style:num-format="1" text:start-value="0" text:footnotes-position="page" text:start-numbering-at="document"/>"#,
    r#"<text:notes-configuration text:note-class="endnote" style:num-format="i" text:start-value="0"/>"#,
);

fn bilgi_xml(b: &Bilgi, ust: bool, sayfa: &Sayfa, otomatik: &mut Vec<String>, dosyalar: &mut Vec<Dosya>) -> String {
    if let (false, Some(h)) = (b.degisti, &b.odf) {
        for (ad, x) in &h.stiller {
            if !otomatik.iter().any(|o| o.contains(&format!(r#"style:name="{ad}""#))) {
                otomatik.push(x.clone());
            }
        }
        for d in &h.dosyalar {
            if !dosyalar.iter().any(|(y, ..)| *y == d.0) {
                dosyalar.push(d.clone());
            }
        }
        return h.xml.clone();
    }
    let etiket = if ust { "header" } else { "footer" };
    let stil = if ust { "Header" } else { "Footer" };
    let numara = b.numara.map(|h| {
        let bicim = crate::belge::numara_kalibi(b.bicim);
        let sayfa_no = r#"<text:page-number text:select-page="current">1</text:page-number>"#;
        let toplam = r#"<text:page-count>1</text:page-count>"#;
        (bicim.replacen('1', "\u{1}", 1).replace('N', "\u{2}").replace('\u{1}', sayfa_no).replace('\u{2}', toplam), h)
    });
    if b.metin.is_empty() && numara.is_none() && b.filigran.is_none() {
        return String::new();
    }
    let hiza_stili = |h: Hiza, otomatik: &mut Vec<String>| -> String {
        let (ad, deger) = match (h, ust) {
            (Hiza::Orta, true) => ("YzUO", "center"),
            (Hiza::Sag, true) => ("YzUS", "end"),
            (Hiza::Orta, false) => ("YzAO", "center"),
            (Hiza::Sag, false) => ("YzAS", "end"),
            _ => return stil.to_string(),
        };
        let x = format!(r#"<style:style style:name="{ad}" style:family="paragraph" style:parent-style-name="{stil}"><style:paragraph-properties fo:text-align="{deger}"/></style:style>"#);
        if !otomatik.contains(&x) {
            otomatik.push(x);
        }
        ad.to_string()
    };
    let mut x = format!("<style:{etiket}>");
    let filigran = b.filigran.as_ref().filter(|_| ust).map(|f| filigran_xml(f, sayfa, otomatik)).unwrap_or_default();
    let ayni = numara.as_ref().is_some_and(|(_, h)| *h == b.hiza) || b.metin.is_empty() || numara.is_none();
    if ayni {
        let h = numara.as_ref().map_or(b.hiza, |(_, h)| if b.metin.is_empty() { *h } else { b.hiza });
        x.push_str(&format!(r#"<text:p text:style-name="{}">{filigran}"#, hiza_stili(h, otomatik)));
        x.push_str(&kacir(&b.metin));
        if let Some((n, _)) = &numara {
            if !b.metin.is_empty() {
                x.push(' ');
            }
            x.push_str(n);
        }
        x.push_str("</text:p>");
    } else {
        let (n, nh) = numara.unwrap_or_default();
        x.push_str(&format!(r#"<text:p text:style-name="{}">{filigran}{}</text:p>"#, hiza_stili(b.hiza, otomatik), kacir(&b.metin)));
        x.push_str(&format!(r#"<text:p text:style-name="{}">{n}</text:p>"#, hiza_stili(nh, otomatik)));
    }
    x.push_str(&format!("</style:{etiket}>"));
    x
}

/// LibreOffice'in filigranı: üst bilgiye bağlı, sayfa içeriğinin ortasında
/// yazı şekli (boyutlar DOCX'teki filigranla aynı).
fn filigran_xml(f: &Filigran, s: &Sayfa, otomatik: &mut Vec<String>) -> String {
    let stil = concat!(
        r##"<style:style style:name="YzFiligran" style:family="graphic"><style:graphic-properties draw:stroke="none" svg:stroke-width="0cm" draw:fill="solid" draw:fill-color="#c0c0c0" draw:opacity="50%" draw:textarea-vertical-align="top" draw:auto-grow-height="false" draw:auto-grow-width="false" fo:wrap-option="wrap" style:run-through="background" style:wrap="run-through" style:number-wrapped-paragraphs="no-limit" style:vertical-pos="middle" style:vertical-rel="page-content" style:horizontal-pos="center" style:horizontal-rel="page-content" draw:wrap-influence-on-position="once-concurrent" style:flow-with-text="false"/><style:paragraph-properties style:writing-mode="lr-tb"/></style:style>"##,
        r#"<style:style style:name="YzFiligranYazi" style:family="paragraph"><style:text-properties fo:font-family="Carlito" fo:font-size="1pt"/></style:style>"#
    );
    if !otomatik.iter().any(|o| o.contains("YzFiligran")) {
        otomatik.push(stil.to_string());
    }
    let harf = f.metin.chars().count().max(1) as f32;
    let (en, boy): (f32, f32) = if f.capraz { (harf * 52.0, 90.0) } else { (harf * 60.0, 100.0) };
    let (en, boy) = (en.min(470.0), boy.min(470.0 / harf * 1.7).max(40.0));
    // pt → px
    let (en, boy) = (en * 96.0 / 72.0, boy * 96.0 / 72.0);
    let donus = if f.capraz {
        // Döndürme sol üst köşe çevresinde, sonra öteleme (içerik alanına göre).
        let icerik_en = s.en.saturating_sub(s.sol + s.sag) as f32 / TWIP;
        let icerik_boy = s.boy.saturating_sub(s.ust + s.alt) as f32 / TWIP;
        let a = std::f32::consts::FRAC_PI_4;
        let (sin, cos) = a.sin_cos();
        let x0 = icerik_en / 2.0 - (en * cos + boy * sin) / 2.0;
        let y0 = icerik_boy / 2.0 - (boy * cos - en * sin) / 2.0;
        format!(r#" draw:transform="rotate ({a}) translate ({} {})""#, cm_px(x0), cm_px(y0))
    } else {
        String::new()
    };
    format!(
        concat!(
            r#"<draw:custom-shape text:anchor-type="char" draw:z-index="0" draw:name="PowerPlusWaterMarkObject1" draw:style-name="YzFiligran" svg:width="{}" svg:height="{}"{}><text:p text:style-name="YzFiligranYazi">{}</text:p>"#,
            r#"<draw:enhanced-geometry draw:text-path="true" draw:text-path-mode="shape" draw:text-path-scale="path" draw:text-path-same-letter-heights="false" svg:viewBox="0 0 21600 21600" draw:text-areas="0 0 21600 21600" draw:type="fontwork-plain-text" draw:modifiers="10800" draw:enhanced-path="M ?f3 0 L ?f5 0 N M ?f6 21600 L ?f7 21600 N">"#,
            r#"<draw:equation draw:name="f0" draw:formula="$0 -10800"/><draw:equation draw:name="f1" draw:formula="?f0 *2"/><draw:equation draw:name="f2" draw:formula="abs(?f1 )"/><draw:equation draw:name="f3" draw:formula="if(?f1 ,0,?f2 )"/><draw:equation draw:name="f4" draw:formula="21600-?f2 "/><draw:equation draw:name="f5" draw:formula="if(?f1 ,?f4 ,21600)"/><draw:equation draw:name="f6" draw:formula="if(?f1 ,?f2 ,0)"/><draw:equation draw:name="f7" draw:formula="if(?f1 ,21600,?f4 )"/>"#,
            r#"<draw:handle draw:handle-position="$0 21600" draw:handle-range-x-minimum="6629" draw:handle-range-x-maximum="14971"/></draw:enhanced-geometry></draw:custom-shape>"#
        ),
        cm_px(en),
        cm_px(boy),
        donus,
        kacir(&f.metin)
    )
}

/// styles.xml ve üst/alt bilginin gömülü dosyaları.
fn stiller_xml(belge: &Belge) -> (String, Vec<Dosya>) {
    let s = &belge.sayfa;
    let mut otomatik: Vec<String> = Vec::new();
    let mut dosyalar = Vec::new();
    let ust = bilgi_xml(&belge.ust, true, s, &mut otomatik, &mut dosyalar);
    let alt = bilgi_xml(&belge.alt, false, s, &mut otomatik, &mut dosyalar);
    let yon = if s.en > s.boy { "landscape" } else { "portrait" };
    let renk = s.renk.map(|r| format!(r##" fo:background-color="#{r:06x}" draw:fill="solid" draw:fill-color="#{r:06x}" draw:opacity="100%""##)).unwrap_or_default();
    let sutun = if s.sutun.sayi > 1 {
        format!(r#"<style:columns fo:column-count="{}" fo:column-gap="{}"/>"#, s.sutun.sayi, cm(s.sutun.bosluk as f32))
    } else {
        String::new()
    };
    // Üst/alt bilgi kenar boşluğunun ilk yarısına, gövde kenar boşluğunun
    // sonuna (Word'ün üst bilgi uzaklığı gibi).
    let (ust_var, alt_var) = (!ust.is_empty(), !alt.is_empty());
    let (ust_kenar, alt_kenar) = (if ust_var { s.ust / 2 } else { s.ust }, if alt_var { s.alt / 2 } else { s.alt });
    let bilgi_stili = |e: &str, kenar: &str, var: bool, alan: u32| {
        if !var {
            return String::new();
        }
        format!(
            r#"<style:{e}-style><style:header-footer-properties fo:min-height="{}" fo:margin-left="0cm" fo:margin-right="0cm" fo:{kenar}="{}" style:dynamic-spacing="true"/></style:{e}-style>"#,
            cm(alan as f32),
            cm(alan.saturating_sub(120) as f32)
        )
    };
    let satir_no = if s.satir_no {
        r#"<text:linenumbering-configuration text:number-lines="true" text:offset="0.5cm" style:num-format="1" text:number-position="left" text:increment="1" text:restart-on-page="false" text:count-empty-lines="false"/>"#
    } else {
        r#"<text:linenumbering-configuration text:number-lines="false" text:offset="0.5cm" style:num-format="1" text:number-position="left" text:increment="5"/>"#
    };
    let xml = format!(
        concat!(
            r#"<?xml version="1.0" encoding="UTF-8"?><office:document-styles{} office:version="1.3">"#,
            r#"<office:styles>{}{}</office:styles>"#,
            r#"<office:automatic-styles><style:page-layout style:name="YzSayfa"><style:page-layout-properties fo:page-width="{}" fo:page-height="{}" style:print-orientation="{}" fo:margin-top="{}" fo:margin-bottom="{}" fo:margin-left="{}" fo:margin-right="{}" style:num-format="1"{}>{}</style:page-layout-properties>{}{}</style:page-layout>{}</office:automatic-styles>"#,
            r#"<office:master-styles><style:master-page style:name="Standard" style:page-layout-name="YzSayfa">{}{}</style:master-page></office:master-styles></office:document-styles>"#
        ),
        kok_ad_alanlari(),
        if belge.heceleme { ORTAK_STILLER.replacen(r#" fo:language="tr""#, r#" fo:hyphenate="true" fo:language="tr""#, 1) } else { ORTAK_STILLER.to_string() },
        satir_no,
        cm(s.en as f32),
        cm(s.boy as f32),
        yon,
        cm(ust_kenar as f32),
        cm(alt_kenar as f32),
        cm(s.sol as f32),
        cm(s.sag as f32),
        renk,
        sutun,
        bilgi_stili("header", "margin-bottom", ust_var, s.ust - ust_kenar),
        bilgi_stili("footer", "margin-top", alt_var, s.alt - alt_kenar),
        otomatik.concat(),
        ust,
        alt
    );
    (xml, dosyalar)
}

const META_XML: &str = concat!(
    r#"<?xml version="1.0" encoding="UTF-8"?><office:document-meta xmlns:office="urn:oasis:names:tc:opendocument:xmlns:office:1.0" xmlns:meta="urn:oasis:names:tc:opendocument:xmlns:meta:1.0" office:version="1.3">"#,
    r#"<office:meta><meta:generator>Yazıt/0.1 (BacakOS)</meta:generator></office:meta></office:document-meta>"#
);

/// Paket dosyaları (yol, veri, ortam türü) ve aktarılamayan içerik.
/// Paket dosyası: (yol, veri, ortam türü).
type Dosya = (String, Vec<u8>, String);

fn paket(belge: &Belge) -> (Vec<Dosya>, Vec<&'static str>) {
    let mut y = Yazici {
        belge,
        p_adlari: HashMap::new(),
        t_adlari: HashMap::new(),
        otomatik: Vec::new(),
        ek_stil_adlari: HashSet::new(),
        dosyalar: Vec::new(),
        resim_adlari: HashMap::new(),
        iz_stilleri: HashMap::new(),
        iz_sayac: 0,
        not_sayac: 0,
        cerceve_sayac: 0,
        tablo_sayac: 0,
        diziler: Vec::new(),
        kayip: HashSet::new(),
        degisiklikler: Vec::new(),
        yorum_yazilan: HashSet::new(),
        bekleyen_son: None,
    };
    let govde = y.govde();
    let izler = if y.degisiklikler.is_empty() && !belge.izle {
        String::new()
    } else {
        format!(r#"<text:tracked-changes text:track-changes="{}">{}</text:tracked-changes>"#, belge.izle, y.degisiklikler.concat())
    };
    let (stil_xml, bilgi_dosyalari) = stiller_xml(belge);
    let mut diziler = String::new();
    for d in ["Illustration", "Table", "Text", "Drawing", "Figure"].iter().map(|s| s.to_string()).chain(y.diziler.iter().cloned()) {
        if !diziler.contains(&format!(r#"text:name="{}""#, kacir(&d))) {
            diziler.push_str(&format!(r#"<text:sequence-decl text:display-outline-level="0" text:name="{}"/>"#, kacir(&d)));
        }
    }
    let icerik = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?><office:document-content{} office:version="1.3"><office:automatic-styles>{}{}{}</office:automatic-styles><office:body><office:text>{}<text:sequence-decls>{}</text:sequence-decls>{}</office:text></office:body></office:document-content>"#,
        kok_ad_alanlari(),
        SABIT_OTOMATIK,
        liste_stilleri(),
        y.otomatik.concat(),
        izler,
        diziler,
        govde
    );
    let mut dosyalar = vec![
        ("content.xml".to_string(), icerik.into_bytes(), "text/xml".to_string()),
        ("styles.xml".to_string(), stil_xml.into_bytes(), "text/xml".to_string()),
        ("meta.xml".to_string(), META_XML.as_bytes().to_vec(), "text/xml".to_string()),
    ];
    for d in bilgi_dosyalari {
        if !y.dosyalar.iter().any(|(yol, ..)| *yol == d.0) {
            y.dosyalar.push(d);
        }
    }
    dosyalar.append(&mut y.dosyalar);
    let mut kayip: Vec<&'static str> = y.kayip.into_iter().collect();
    kayip.sort_unstable();
    (dosyalar, kayip)
}

fn manifest(dosyalar: &[(String, Vec<u8>, String)]) -> String {
    let mut m = String::from(concat!(
        r#"<?xml version="1.0" encoding="UTF-8"?><manifest:manifest xmlns:manifest="urn:oasis:names:tc:opendocument:xmlns:manifest:1.0" manifest:version="1.3">"#,
        r#"<manifest:file-entry manifest:full-path="/" manifest:version="1.3" manifest:media-type="application/vnd.oasis.opendocument.text"/>"#
    ));
    for (yol, _, tur) in dosyalar {
        m.push_str(&format!(r#"<manifest:file-entry manifest:full-path="{}" manifest:media-type="{}"/>"#, kacir(yol), kacir(tur)));
    }
    m.push_str("</manifest:manifest>");
    m
}

/// Belgeyi ODT olarak yazar; ODT'ye aktarılamayan içerik türlerini döndürür
/// (kalem izleri…).
pub fn yaz<Y: Write + Seek>(belge: &Belge, yazici: Y) -> Result<Vec<&'static str>, Hata> {
    let (dosyalar, kayip) = paket(belge);
    let mut z = zip::ZipWriter::new(yazici);
    // mimetype ilk ve sıkıştırılmadan.
    z.start_file("mimetype", zip::write::FileOptions::default().compression_method(zip::CompressionMethod::Stored))?;
    z.write_all(MIMETYPE.as_bytes())?;
    let sikistir = zip::write::FileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    for (yol, veri, tur) in &dosyalar {
        if yol.ends_with('/') {
            continue;
        }
        let resim = tur.starts_with("image/") && !tur.contains("svg");
        z.start_file(yol.as_str(), if resim { sikistir.compression_method(zip::CompressionMethod::Stored) } else { sikistir })?;
        z.write_all(veri)?;
    }
    z.start_file("META-INF/manifest.xml", sikistir)?;
    z.write_all(manifest(&dosyalar).as_bytes())?;
    z.finish()?;
    Ok(kayip)
}

#[cfg(test)]
mod testler {
    use super::*;

    fn gidis_donus(b: &Belge) -> Belge {
        let mut t = Cursor::new(Vec::new());
        yaz(b, &mut t).unwrap();
        let v = t.into_inner();
        assert!(odt_mi(&v));
        oku(Cursor::new(v)).unwrap()
    }

    #[test]
    fn olcu_cevirme() {
        assert!((px("2.54cm").unwrap() - 96.0).abs() < 0.01);
        assert!((px("72pt").unwrap() - 96.0).abs() < 0.01);
        assert_eq!(twip("1in"), Some(1440));
        assert_eq!(px("130%"), None);
    }

    #[test]
    fn paragraflar_ve_bicim_gidis_donus() {
        let kalin = Bicim { kalin: Some(true), renk: Some(0xc00000), ..Default::default() };
        let mut p = Paragraf::yeni("Düz  metin\tsekme ");
        p.dilimler = vec![Dilim { uzunluk: 5, bicim: Bicim::default() }, Dilim { uzunluk: p.metin.len() - 5, bicim: kalin.clone() }];
        p.hiza = Hiza::IkiYana;
        p.aralik = Aralik { sol: Some(567), sag: None, once: Some(240), sonra: Some(120), satir: None, ilk: Some(-300) };
        p.duraklar = vec![Durak { konum: 1134, tur: DurakTuru::Sol }, Durak { konum: 5670, tur: DurakTuru::Orta }];
        let belge = Belge::yeni(vec![
            Paragraf { metin: "Başlık".into(), stil: Stil::Baslik1, ..Paragraf::yeni("Başlık") },
            p,
            Paragraf { stil: Stil::Madde, ..Paragraf::yeni("bir") },
            Paragraf { stil: Stil::Madde, ..Paragraf::yeni("iki") },
            Paragraf { stil: Stil::Alinti, ..Paragraf::yeni("alıntı") },
            Paragraf::yeni_blok(BlokTuru::SayfaSonu, String::new(), None),
            Paragraf { stil: Stil::Baslik2, ..Paragraf::yeni("İkinci") },
            Paragraf::yeni_blok(BlokTuru::Cizgi, String::new(), None),
            Paragraf { metin: "x2".into(), dilimler: vec![Dilim { uzunluk: 1, bicim: Bicim::default() }, Dilim { uzunluk: 1, bicim: Bicim { dikey: Dikey::Ust, ..Default::default() } }], ..Default::default() },
        ]);
        let geri = gidis_donus(&belge);
        let ozet = |b: &Belge| b.paragraflar.iter().map(|p| (p.metin.clone(), p.stil, p.tur, p.blok, p.hiza)).collect::<Vec<_>>();
        assert_eq!(ozet(&geri), ozet(&belge));
        assert_eq!(geri.paragraflar[1].dilimler, belge.paragraflar[1].dilimler);
        assert_eq!(geri.paragraflar[1].aralik, belge.paragraflar[1].aralik);
        assert_eq!(geri.paragraflar[1].duraklar, belge.paragraflar[1].duraklar);
        assert_eq!(geri.paragraflar[8].dilimler, belge.paragraflar[8].dilimler);
    }

    #[test]
    fn sayfa_bilgi_not_kopru() {
        let mut b = Belge::yeni(vec![]);
        b.sayfa = Sayfa { en: 16838, boy: 11906, sol: 1134, sag: 1134, ust: 1000, alt: 1000, satir_no: true, renk: Some(0xfff2cc), ..Default::default() };
        b.ust = Bilgi { metin: "Okul".into(), hiza: Hiza::Orta, ..Default::default() };
        b.alt = Bilgi { numara: Some(Hiza::Sag), bicim: 2, ..Default::default() };
        let not = Bicim { dikey: Dikey::Ust, alan: Some(Alan::yeni(AlanTuru::Not(Not { metin: "Not metni".into(), ..Default::default() }))), ..Default::default() };
        let kopru = Bicim { kopru: Some(Rc::new(Kopru { adres: "https://pardus.org.tr".into(), ..Default::default() })), ..Default::default() };
        b.paragraflar = vec![Paragraf {
            metin: "Pardus1 site".into(),
            dilimler: vec![
                Dilim { uzunluk: 6, bicim: Bicim::default() },
                Dilim { uzunluk: 1, bicim: not },
                Dilim { uzunluk: 1, bicim: Bicim::default() },
                Dilim { uzunluk: 4, bicim: kopru },
            ],
            ..Default::default()
        }];
        let g = gidis_donus(&b);
        assert_eq!((g.sayfa.en, g.sayfa.boy, g.sayfa.sol, g.sayfa.satir_no, g.sayfa.renk), (16838, 11906, 1134, true, Some(0xfff2cc)));
        assert!(g.sayfa.ust.abs_diff(1000) <= 2 && g.sayfa.alt.abs_diff(1000) <= 2, "{} {}", g.sayfa.ust, g.sayfa.alt);
        assert_eq!((g.ust.metin.as_str(), g.ust.hiza), ("Okul", Hiza::Orta));
        assert_eq!((g.alt.numara, g.alt.bicim), (Some(Hiza::Sag), 2));
        let p = &g.paragraflar[0];
        assert_eq!(p.metin, "Pardus1 site");
        let n = p.dilimler.iter().find_map(|d| d.bicim.alan.as_ref().and_then(|a| a.not().cloned())).unwrap();
        assert_eq!(n.metin, "Not metni");
        assert_eq!(p.dilimler.last().unwrap().bicim.kopru.as_ref().unwrap().adres, "https://pardus.org.tr");
    }

    #[test]
    fn murekkep_gidis_donus() {
        let iz = Cizgi { noktalar: vec![(36000, 72000), (180000, 90000), (360000, 36000)], renk: 0xc00000, kalinlik: 28575, fosforlu: true };
        let mut p = Paragraf { stil: Stil::Baslik1, ..Paragraf::yeni("Başlık") };
        p.murekkep = vec![Rc::new(iz.clone())];
        let g = gidis_donus(&Belge::yeni(vec![p]));
        assert_eq!(g.paragraflar.len(), 1);
        let p = &g.paragraflar[0];
        assert_eq!((p.metin.as_str(), p.stil, p.tur), ("Başlık", Stil::Baslik1, Tur::Duz));
        let o = &p.murekkep[0];
        assert_eq!((o.renk, o.fosforlu), (iz.renk, true));
        assert!(o.kalinlik.abs_diff(iz.kalinlik) < 50);
        for (a, b) in o.noktalar.iter().zip(&iz.noktalar) {
            assert!(a.0.abs_diff(b.0) < 50 && a.1.abs_diff(b.1) < 50, "{a:?} {b:?}");
        }
    }

    #[test]
    fn docx_tablosu_odt_ye() {
        let ham = r#"<w:tbl><w:tblPr/><w:tr><w:tc><w:tcPr/><w:p><w:r><w:t>A1</w:t></w:r></w:p></w:tc><w:tc><w:p><w:r><w:t xml:space="preserve">B &amp; 1</w:t></w:r></w:p></w:tc></w:tr><w:tr><w:tc><w:p/></w:tc><w:tc><w:p><w:r><w:t>B2</w:t></w:r></w:p></w:tc></w:tr></w:tbl>"#;
        assert_eq!(docx_hucreleri(ham), vec![vec!["A1".to_string(), "B & 1".into()], vec!["".into(), "B2".into()]]);
        let mut p = Paragraf::yeni_blok(BlokTuru::Genel, ham.into(), None);
        p.etiket = "Tablo · 2×2".into();
        let g = gidis_donus(&Belge::yeni(vec![p, Paragraf::yeni("son")]));
        let t = &g.paragraflar[0];
        assert_eq!((t.tur, t.etiket.as_str()), (Tur::Blok, "Tablo · 2×2"));
        assert!(t.odf.as_ref().unwrap().xml.starts_with("<table:table"));
        assert!(t.ozgun[0].ham.contains("<w:t xml:space=\"preserve\">B &amp; 1</w:t>"));
        // ODT'den gelen tablo ODT'ye olduğu gibi yazılır.
        let g2 = gidis_donus(&g);
        assert_eq!(g2.paragraflar[0].odf.as_ref().unwrap().xml, t.odf.as_ref().unwrap().xml);
    }

    #[test]
    fn tablo_odt_gidis_donus() {
        let mut t = crate::cizelge::Tablo::yeni(2, 3, 9000);
        t.hucre_metni_koy(0, 0, "Başlık");
        t.hucre_metni_koy(1, 2, "son");
        t.birlestir_sag(0, 1);
        t.baslik_koy(true);
        let b = Belge::yeni(vec![crate::cizelge::paragraf(t), Paragraf::yeni("metin")]);
        let mut c = std::io::Cursor::new(Vec::new());
        yaz(&b, &mut c).unwrap();
        let b2 = oku(std::io::Cursor::new(c.into_inner())).unwrap();
        // Birleşik hücreli tablo ODT'den düzenlenemez blok olarak gelir; metni korunur.
        assert_eq!(b2.paragraflar[0].tur, Tur::Blok);
        assert!(b2.paragraflar[0].metin.contains("Başlık") && b2.paragraflar[0].metin.contains("son"), "{}", b2.paragraflar[0].metin);
        // Birleşimsiz tablo düzenlenebilir döner.
        let mut d = crate::cizelge::Tablo::yeni(2, 2, 6000);
        d.hucre_metni_koy(1, 1, "d");
        let b = Belge::yeni(vec![crate::cizelge::paragraf(d)]);
        let mut c = std::io::Cursor::new(Vec::new());
        yaz(&b, &mut c).unwrap();
        let b3 = oku(std::io::Cursor::new(c.into_inner())).unwrap();
        let t3 = b3.paragraflar[0].tablo.as_ref().expect("düzenlenebilir");
        assert_eq!(t3.hucre(1, 1).unwrap().metin(), "d");
    }

    #[test]
    fn izler_ve_yorumlar_odt() {
        use crate::belge::{Iz, IzTuru, Yorum};
        let mut p = Paragraf::yeni("eski yeni metin");
        p.bicim_uygula(0..5, &|b| b.iz = Some(Iz::yeni(IzTuru::Silme, "Ali", "2026-12-09T00:00:00Z")));
        p.bicim_uygula(5..9, &|b| b.iz = Some(Iz::yeni(IzTuru::Ekleme, "Ali", "2026-12-09T00:00:00Z")));
        p.bicim_uygula(10..15, &|b| b.yorum = Some(1));
        let mut b = Belge::yeni(vec![p]);
        b.yorumlar.push(Yorum { kimlik: 1, yazar: "Veli".into(), metin: "bak".into(), ..Default::default() });
        b.izle = true;
        let mut c = std::io::Cursor::new(Vec::new());
        yaz(&b, &mut c).unwrap();
        let mut z = zip::ZipArchive::new(std::io::Cursor::new(c.into_inner())).unwrap();
        let mut icerik = String::new();
        std::io::Read::read_to_string(&mut z.by_name("content.xml").unwrap(), &mut icerik).unwrap();
        roxmltree::Document::parse(&icerik).unwrap();
        assert!(icerik.contains(r#"text:track-changes="true""#));
        assert!(icerik.contains("<text:deletion>") && icerik.contains("<text:p>eski </text:p>"));
        assert!(icerik.contains("<text:change-start") && icerik.contains("<text:change-end"));
        assert!(icerik.contains(r#"<office:annotation office:name="yz1">"#) && icerik.contains(r#"<office:annotation-end office:name="yz1"/>"#));
    }

    #[test]
    fn izler_ve_yorumlar_odt_gidis_donus() {
        use crate::belge::{BicimIzi, Iz, IzTuru, Yorum};
        let mut p = Paragraf::yeni("eski yeni metin kalın");
        p.bicim_uygula(0..5, &|b| b.iz = Some(Iz::yeni(IzTuru::Silme, "Ali", "2026-12-09T00:00:00Z")));
        p.bicim_uygula(5..9, &|b| b.iz = Some(Iz::yeni(IzTuru::Ekleme, "Ali", "2026-12-09T00:00:00Z")));
        p.bicim_uygula(10..15, &|b| b.yorum = Some(1));
        let k = p.metin.find("kalın").unwrap();
        p.bicim_uygula(k..p.metin.len(), &|b| {
            b.kalin = Some(true);
            b.bicim_izi = Some(Rc::new(BicimIzi { yazar: "Ali".into(), tarih: "2026-12-09T00:00:00Z".into(), onceki: Bicim::default() }));
        });
        p.isaret = Some(Iz::yeni(IzTuru::Ekleme, "Ali", "2026-12-09T00:00:00Z"));
        let mut b = Belge::yeni(vec![p, Paragraf::yeni("ikinci")]);
        b.yorumlar.push(Yorum { kimlik: 1, yazar: "Veli".into(), tarih: "2026-12-09T00:00:00Z".into(), metin: "bak".into(), cozuldu: true, ..Default::default() });
        b.yorumlar.push(Yorum { kimlik: 2, yazar: "Ali".into(), tarih: "2026-12-09T00:00:00Z".into(), metin: "tamam".into(), ust: Some(1), ..Default::default() });
        b.izle = true;
        let mut c = std::io::Cursor::new(Vec::new());
        yaz(&b, &mut c).unwrap();
        let b2 = oku(std::io::Cursor::new(c.into_inner())).unwrap();
        assert!(b2.izle);
        let p2 = &b2.paragraflar[0];
        assert_eq!(p2.metin, "eski yeni metin kalın");
        assert_eq!(p2.gorunen_metin(), "yeni metin kalın");
        let iz_turu = |b: usize| p2.iz_konumda(b).map(|i| i.tur);
        assert_eq!(iz_turu(0), Some(IzTuru::Silme));
        assert_eq!(iz_turu(5), Some(IzTuru::Ekleme));
        assert_eq!(iz_turu(10), None);
        assert!(p2.araliklar().any(|(r, b)| r.start == 10 && b.yorum.is_some()));
        assert!(p2.araliklar().any(|(r, b)| r.start == k && b.bicim_izi.is_some()));
        assert!(p2.isaret.as_ref().is_some_and(|i| i.tur == IzTuru::Ekleme));
        assert!(b2.paragraflar[1].iz_konumda(0).is_none());
        assert_eq!(b2.yorumlar.len(), 2);
        assert!(b2.yorumlar[0].cozuldu);
        assert_eq!(b2.yorumlar[1].ust, Some(b2.yorumlar[0].kimlik));
        assert_eq!(b2.yorumlar[1].metin, "tamam");
    }

    #[test]
    fn cok_duzeyli_liste_odt_gidis_donus() {
        use crate::belge::Liste;
        let lp = |m: &str, sema, duzey, grup| Paragraf { stil: Stil::Madde, liste: Some(Liste { sema, duzey, grup }), ..Paragraf::yeni(m) };
        let b = Belge::yeni(vec![lp("bir", 2, 0, 1), lp("alt", 2, 2, 1), lp("alt2", 2, 1, 1), Paragraf::yeni("ara"), lp("iki", 2, 0, 1), lp("A", 4, 0, 2), lp("m", 0, 1, 0)]);
        let b2 = gidis_donus(&b);
        let ls: Vec<_> = b2.paragraflar.iter().map(|p| p.liste_bilgisi().map(|l| (l.sema, l.duzey))).collect();
        assert_eq!(ls, [Some((2, 0)), Some((2, 2)), Some((2, 1)), None, Some((2, 0)), Some((4, 0)), Some((0, 1))]);
        assert_eq!(crate::liste::etiketler(&b2.paragraflar), crate::liste::etiketler(&b.paragraflar));
    }

    #[test]
    fn satir_araligi_odt_gidis_donus() {
        use crate::belge::{Aralik, Satir};
        let ap = |m: &str, s| Paragraf { aralik: Aralik { satir: Some(s), ..Aralik::default() }, ..Paragraf::yeni(m) };
        let b = Belge::yeni(vec![ap("kat", Satir::Kat(360)), ap("tam", Satir::Tam(400)), ap("enaz", Satir::EnAz(320)), Paragraf::yeni("yok")]);
        let s: Vec<_> = gidis_donus(&b).paragraflar.iter().map(|p| p.aralik.satir).collect();
        assert_eq!(s, [Some(Satir::Kat(360)), Some(Satir::Tam(400)), Some(Satir::EnAz(320)), None]);
    }

    #[test]
    fn kenarlik_odt_gidis_donus() {
        use crate::belge::{Kenarlik, ALT, SOL};
        let k = Kenarlik { kenarlar: 15, renk: 0x1F4E79, kalinlik: 8, golge: Some(0xFFF2CC) };
        let kp = |m: &str, k| Paragraf { kenarlik: Some(k), ..Paragraf::yeni(m) };
        let b = Belge::yeni(vec![kp("kutu", k), kp("sol", Kenarlik { kenarlar: SOL | ALT, golge: None, ..k }), Paragraf::yeni("yok"), kp("gölge", Kenarlik { kenarlar: 0, renk: 0, kalinlik: 4, golge: Some(0xFFF2CC) })]);
        let ks: Vec<_> = gidis_donus(&b).paragraflar.iter().map(|p| p.kenarlik).collect();
        assert_eq!(ks, b.paragraflar.iter().map(|p| p.kenarlik).collect::<Vec<_>>());
    }
}
