//! DOCX (Office Open XML, WordprocessingML) okuma ve yazma.
//!
//! Okuma: `word/document.xml` gövdesindeki her öğe sırayla bir [`Paragraf`]
//! olur. Yazıt'ın tam gösterdiği paragraflar düzenlenebilir; gösteremediği
//! içerik taşıyanlar [`Tur::Kilitli`], paragraf olmayan bloklar (tablo,
//! içindekiler…) [`Tur::Blok`] olur. Her öğenin özgün XML'i ve paketin bütün
//! parçaları ([`Kaynak`]) saklanır.
//!
//! Yazma: kaynak varsa korumalı kayıt — paket olduğu gibi kopyalanır, yalnız
//! gövde yeniden kurulur: değişmeyen öğe birebir, değişen paragraf özgün
//! paragraf/satır özellikleriyle yazılır. Kaynak yoksa Word, LibreOffice ve
//! Yazıt'ın açtığı en küçük geçerli paket.

use std::collections::{HashMap, HashSet};
use std::io::{Read, Seek, Write};
use std::rc::Rc;

use roxmltree::{Document, Node};

use crate::belge::{
    Belge, Bicim, Bilgi, BlokTuru, Dikey, Dilim, Hiza, Kaynak, Nesne, Ozgun, Paragraf, Resim, Stil, Tur, VURGULAR,
};
use crate::{denklem, nesne};

const W: &str = "http://schemas.openxmlformats.org/wordprocessingml/2006/main";

#[derive(Debug)]
pub enum Hata {
    Zip(zip::result::ZipError),
    Io(std::io::Error),
    Xml(roxmltree::Error),
    Bicim(&'static str),
}

impl std::fmt::Display for Hata {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Hata::Zip(e) => write!(f, "DOCX paketi okunamadı: {e}"),
            Hata::Io(e) => write!(f, "{e}"),
            Hata::Xml(e) => write!(f, "DOCX içeriği bozuk: {e}"),
            Hata::Bicim(s) => write!(f, "{s}"),
        }
    }
}

impl std::error::Error for Hata {}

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

// ---------------------------------------------------------------- okuma

/// Sıkıştırma bombasına karşı parça başına ve toplam üst sınır.
const PARCA_SINIRI: u64 = 256 << 20;
const TOPLAM_SINIR: u64 = 1 << 30;

pub fn oku<R: Read + Seek>(okuyucu: R) -> Result<Belge, Hata> {
    let mut zip = zip::ZipArchive::new(okuyucu)?;
    let mut parcalar = Vec::with_capacity(zip.len());
    let mut toplam = 0u64;
    for i in 0..zip.len() {
        let mut d = zip.by_index(i)?;
        if d.is_dir() {
            continue;
        }
        let mut icerik = Vec::new();
        (&mut d).take(PARCA_SINIRI).read_to_end(&mut icerik)?;
        toplam += icerik.len() as u64;
        if toplam > TOPLAM_SINIR {
            return Err(Hata::Bicim("Belge çok büyük"));
        }
        parcalar.push((d.name().to_string(), icerik));
    }
    let metin = |ad: &str| {
        parcalar
            .iter()
            .find(|(a, _)| a == ad)
            .map(|(_, b)| String::from_utf8_lossy(b).into_owned())
    };
    let govde = metin("word/document.xml").ok_or(Hata::Bicim("Bu bir Word belgesi değil (word/document.xml yok)"))?;
    let stiller = metin("word/styles.xml").unwrap_or_default();
    let mut belge = oku_xml(&govde, &stiller)?;
    resimleri_bagla(&mut belge, &parcalar);
    if let Some(k) = belge.kaynak.as_mut() {
        Rc::get_mut(k).expect("yeni kaynak").parcalar = parcalar;
    }
    Ok(belge)
}

/// Resim paragraflarının dosya içeriğini ilişkilerden bulur.
fn resimleri_bagla(belge: &mut Belge, parcalar: &[(String, Vec<u8>)]) {
    let Some((_, rels)) = parcalar.iter().find(|(a, _)| a == "word/_rels/document.xml.rels") else { return };
    let rels = String::from_utf8_lossy(rels);
    let Ok(doc) = Document::parse(&rels) else { return };
    let hedef = |kimlik: &str| -> Option<String> {
        let n = doc.descendants().find(|n| n.tag_name().name() == "Relationship" && n.attribute("Id") == Some(kimlik))?;
        if n.attribute("TargetMode") == Some("External") {
            return None;
        }
        let t = n.attribute("Target")?;
        Some(match t.strip_prefix('/') {
            Some(mutlak) => mutlak.to_string(),
            None => parca_yolu("word", t),
        })
    };
    let parca = |kimlik: &str| hedef(kimlik).and_then(|ad| parcalar.iter().find(|(a, _)| *a == ad)).map(|(_, b)| b);
    for p in &mut belge.paragraflar {
        if let Some(r) = p.resim.as_mut() {
            let veri = parca(&r.kimlik).cloned();
            if let (Some(veri), Some(r)) = (veri, Rc::get_mut(r)) {
                r.veri = veri;
            }
        }
        let Some(Nesne::Grafik(g)) = p.nesne.as_mut().and_then(Rc::get_mut) else { continue };
        let tamam = parca(&g.kimlik).and_then(|b| g.parcadan(&String::from_utf8_lossy(b)));
        if tamam.is_none() {
            // Okunamayan grafik: korumalı paragraf olarak kalır.
            p.tur = Tur::Kilitli;
            p.blok = BlokTuru::Genel;
            p.nesne = None;
            p.etiket = "grafik".into();
        } else {
            p.etiket = g.tur.ad().into();
        }
    }
    bilgileri_oku(belge, parcalar, &hedef);
}

/// Son bölümün varsayılan üst/alt bilgisini gösterim için okur (değiştirilmedikçe özgünü kalır).
fn bilgileri_oku(belge: &mut Belge, parcalar: &[(String, Vec<u8>)], hedef: &dyn Fn(&str) -> Option<String>) {
    let Some(k) = belge.kaynak.clone() else { return };
    for (etiket, ust) in [("headerReference", true), ("footerReference", false)] {
        let Some(kimlik) = basvurular(&k.govde_son, etiket).into_iter().find(|(tur, _)| tur == "default").map(|(_, k)| k) else {
            continue;
        };
        let Some(xml) = hedef(&kimlik).and_then(|ad| parcalar.iter().find(|(a, _)| *a == ad)).map(|(_, b)| String::from_utf8_lossy(b).into_owned())
        else {
            continue;
        };
        let Ok(doc) = Document::parse(&xml) else { continue };
        let mut bilgi = Bilgi::default();
        let mut metinler = Vec::new();
        for p in doc.root_element().children().filter(|c| w(c, "p")) {
            let hiza = match cocuk(p, "pPr").and_then(|n| cocuk(n, "jc")).and_then(|n| w_attr(&n, "val")) {
                Some("center") => Hiza::Orta,
                Some("right" | "end") => Hiza::Sag,
                _ => Hiza::Sol,
            };
            let alanlar: String = p
                .descendants()
                .filter_map(|d| if w(&d, "fldSimple") { w_attr(&d, "instr").map(str::to_string) } else if w(&d, "instrText") { d.text().map(str::to_string) } else { None })
                .collect();
            let metin: String = p.descendants().filter(|d| w(d, "t")).filter_map(|d| d.text()).collect();
            if alanlar.contains("PAGE") {
                bilgi.numara = Some(hiza);
                bilgi.bicim = if alanlar.contains("NUMPAGES") {
                    2
                } else if metin.contains("Sayfa") {
                    1
                } else if metin.trim().starts_with('-') {
                    3
                } else {
                    0
                };
            } else if !metin.trim().is_empty() {
                bilgi.hiza = hiza;
                metinler.push(metin.trim().to_string());
            }
        }
        bilgi.metin = metinler.join(" ");
        if ust {
            belge.ust = bilgi;
        } else {
            belge.alt = bilgi;
        }
    }
}

/// `w:sectPr` içindeki üst/alt bilgi başvuruları: (tür, ilişki kimliği).
fn basvurular(govde_son: &str, etiket: &str) -> Vec<(String, String)> {
    let ac = format!("<w:{etiket}");
    let mut v = Vec::new();
    let mut kalan = govde_son;
    while let Some(i) = kalan.find(&ac) {
        let son = kalan[i..].find('>').map_or(kalan.len(), |j| i + j + 1);
        let etiket_metni = &kalan[i..son];
        let oz = |ad: &str| {
            let k = format!("{ad}=\"");
            etiket_metni.find(&k).map(|b| {
                let b = b + k.len();
                etiket_metni[b..].split('"').next().unwrap_or("").to_string()
            })
        };
        if let Some(kimlik) = oz("r:id") {
            v.push((oz("w:type").unwrap_or_else(|| "default".into()), kimlik));
        }
        kalan = &kalan[son..];
    }
    v
}

/// "word" + "../media/a.png" gibi göreli hedefi paket yoluna çevirir.
fn parca_yolu(taban: &str, hedef: &str) -> String {
    let mut parcalar: Vec<&str> = taban.split('/').filter(|s| !s.is_empty()).collect();
    for s in hedef.split('/') {
        match s {
            "" | "." => {}
            ".." => {
                parcalar.pop();
            }
            _ => parcalar.push(s),
        }
    }
    parcalar.join("/")
}

/// `document.xml` (ve `styles.xml`) metninden belge; kaynağın parça listesi boş kalır.
pub fn oku_xml(govde: &str, stiller: &str) -> Result<Belge, Hata> {
    let stil_adlari = stil_adlari(stiller)?;
    let doc = Document::parse(govde)?;
    let body = doc
        .descendants()
        .find(|n| w(n, "body"))
        .ok_or(Hata::Bicim("Belge gövdesi (w:body) yok"))?;

    // Gövdenin başı: kök öğe ad alanlarıyla birlikte; w: öneki başka bir
    // ada bağlıysa ya da tanımsızsa bizim ürettiğimiz w: öğeleri için eklenir.
    let body_bas = body.range().start;
    let acilis_sonu = govde[body_bas..].find('>').map(|i| body_bas + i + 1).ok_or(Hata::Bicim("w:body bozuk"))?;
    let mut govde_bas = govde[..acilis_sonu].to_string();
    if govde_bas.ends_with("/>") {
        // Boş gövde: <w:body/>
        govde_bas.truncate(govde_bas.len() - 2);
        govde_bas.push('>');
    }
    let kok = doc.root_element();
    if kok.lookup_namespace_uri(Some("w")) != Some(W) {
        let ad_sonu = kok.range().start + 1 + kok_etiket_uzunlugu(&govde[kok.range().start + 1..]);
        govde_bas.insert_str(ad_sonu, &format!(r#" xmlns:w="{W}""#));
    }

    let mut paragraflar = Vec::new();
    let mut gorunmez: Vec<String> = Vec::new();
    let mut govde_son = String::new();
    let cocuklar: Vec<Node> = body.children().filter(|c| c.is_element()).collect();
    // Büyük harf (drop cap) çerçeve paragrafı: sonraki paragrafla birleşir.
    let mut bekleyen_harf: Option<(Paragraf, u8)> = None;
    for (sira, c) in cocuklar.iter().enumerate() {
        let ham = &govde[c.range()];
        if w(c, "p") {
            let mut p = paragraf_oku(*c, govde, &stil_adlari);
            if let Some(o) = p.ozgun.first_mut() {
                Rc::get_mut(o).expect("yeni özgün").onceki = std::mem::take(&mut gorunmez);
            }
            if let Some((f, tur)) = bekleyen_harf.take() {
                if p.duz_mu() && !p.ozgun.is_empty() {
                    p.harf = f.metin.clone();
                    p.buyuk = tur;
                    let imza = p.imza();
                    let fo = &f.ozgun[0];
                    let o = Rc::get_mut(&mut p.ozgun[0]).expect("yeni özgün");
                    o.on_ham = fo.ham.clone();
                    o.onceki.splice(0..0, fo.onceki.iter().cloned());
                    o.imza = imza;
                } else {
                    paragraflar.push(f);
                }
            }
            let buyuk = cocuk(*c, "pPr")
                .and_then(|n| cocuk(n, "framePr"))
                .and_then(|f| w_attr(&f, "dropCap"))
                .and_then(|v| match v {
                    "drop" => Some(1),
                    "margin" => Some(2),
                    _ => None,
                });
            let harf_uygun = p.duz_mu() && (1..=3).contains(&p.metin.chars().count()) && !p.metin.contains('\n');
            if let (Some(tur), true, true) = (buyuk, harf_uygun, cocuklar.get(sira + 1).is_some_and(|n| w(n, "p"))) {
                bekleyen_harf = Some((p, tur));
                continue;
            }
            paragraflar.push(p);
        } else if w(c, "sectPr") && sira == cocuklar.len() - 1 {
            govde_son = ham.to_string();
        } else if let Some((etiket, metin)) = blok_tanimi(*c) {
            let ozgun = Ozgun { ham: ham.to_string(), onceki: std::mem::take(&mut gorunmez), ..Default::default() };
            paragraflar.push(Paragraf {
                metin,
                tur: Tur::Blok,
                etiket,
                ozgun: vec![Rc::new(ozgun)],
                ..Default::default()
            });
        } else {
            // Gövde düzeyi yer imi, izin işareti…: görünmez, sıradaki öğeyle yazılır.
            gorunmez.push(ham.to_string());
        }
    }
    govde_son.insert_str(0, &gorunmez.concat());

    let mut belge = Belge::yeni(paragraflar);
    belge.kaynak = Some(Rc::new(Kaynak { parcalar: Vec::new(), govde_bas, govde_son }));
    Ok(belge)
}

/// "w:document …" gibi bir açılış etiketinde öğe adının uzunluğu.
fn kok_etiket_uzunlugu(s: &str) -> usize {
    s.find(|c: char| c.is_whitespace() || c == '>' || c == '/').unwrap_or(s.len())
}

fn w(n: &Node, ad: &str) -> bool {
    n.is_element() && n.tag_name().name() == ad && n.tag_name().namespace() == Some(W)
}

fn w_attr<'a>(n: &Node<'a, '_>, ad: &str) -> Option<&'a str> {
    n.attribute((W, ad))
}

fn cocuk<'a, 'i>(n: Node<'a, 'i>, ad: &str) -> Option<Node<'a, 'i>> {
    n.children().find(|c| w(c, ad))
}

/// styleId → küçük harfli stil adı ("Balk1" → "heading 1").
fn stil_adlari(stiller: &str) -> Result<HashMap<String, String>, Hata> {
    let mut harita = HashMap::new();
    if stiller.trim().is_empty() {
        return Ok(harita);
    }
    let doc = Document::parse(stiller)?;
    for s in doc.descendants().filter(|n| w(n, "style")) {
        if let (Some(id), Some(ad)) = (w_attr(&s, "styleId"), cocuk(s, "name").and_then(|n| w_attr(&n, "val"))) {
            harita.insert(id.to_string(), ad.to_lowercase());
        }
    }
    Ok(harita)
}

fn stil_coz(id: &str, adlar: &HashMap<String, String>) -> Stil {
    let ad = adlar.get(id).cloned().unwrap_or_else(|| id.to_lowercase());
    let ad = ad.replace(' ', "");
    match ad.as_str() {
        "title" | "heading1" => Stil::Baslik1,
        "subtitle" | "heading2" => Stil::Baslik2,
        a if a.starts_with("heading") => Stil::Baslik3,
        "quote" | "intensequote" => Stil::Alinti,
        a if a.starts_with("listparagraph") || a.starts_with("listbullet") || a.starts_with("listnumber") => Stil::Madde,
        _ => Stil::Normal,
    }
}

/// Gövde düzeyinde görünür blok mu; öyleyse (etiket, önizleme metni).
fn blok_tanimi(n: Node) -> Option<(String, String)> {
    let ad = n.tag_name().name();
    let metin = || onizleme(n);
    if w(&n, "tbl") {
        let satir = n.children().filter(|c| w(c, "tr")).count();
        let sutun = n
            .children()
            .find(|c| w(c, "tr"))
            .map_or(0, |tr| tr.children().filter(|c| w(c, "tc")).count());
        return Some((format!("Tablo · {satir}×{sutun}"), metin()));
    }
    if w(&n, "sdt") {
        let galeri = n
            .descendants()
            .find(|d| w(d, "docPartGallery"))
            .and_then(|d| w_attr(&d, "val"))
            .unwrap_or("");
        let etiket = if galeri.contains("Table of Contents") {
            "İçindekiler"
        } else if galeri.contains("Cover") {
            "Kapak sayfası"
        } else {
            "İçerik denetimi"
        };
        return Some((etiket.into(), metin()));
    }
    // Metin taşıyan diğer bloklar (değişiklik izlemedeki paragraflar, altChunk…).
    let m = metin();
    if !m.is_empty() || matches!(ad, "altChunk" | "AlternateContent") {
        return Some(("Korunan içerik".into(), m));
    }
    None
}

/// Bloğun metni: paragraflar ve hücreler " · " ile, en çok ~300 karakter.
fn onizleme(n: Node) -> String {
    let mut parcalar: Vec<String> = Vec::new();
    let mut uzunluk = 0;
    for p in n.descendants().filter(|d| w(d, "p")) {
        let t: String = p
            .descendants()
            .filter(|d| w(d, "t") && !d.ancestors().any(|a| w(&a, "del")))
            .filter_map(|d| d.text())
            .collect();
        let t = t.trim();
        if t.is_empty() {
            continue;
        }
        uzunluk += t.chars().count();
        parcalar.push(t.to_string());
        if uzunluk > 300 {
            parcalar.push("…".into());
            break;
        }
    }
    parcalar.join(" · ")
}

fn acik_mi(n: Option<Node>) -> Option<bool> {
    let n = n?;
    Some(!matches!(w_attr(&n, "val"), Some("0" | "false" | "off" | "none")))
}

fn onaltilik(v: &str) -> Option<u32> {
    (v.len() == 6).then(|| u32::from_str_radix(v, 16).ok()).flatten()
}

/// `w:rPr` → karakter biçimi. Özgün çocuklar yazarken korunmak üzere saklanır.
fn bicim_oku(rpr: Node, kaynak: &str) -> Bicim {
    let ac = |ad| acik_mi(cocuk(rpr, ad));
    let deger = |ad| cocuk(rpr, ad).and_then(|n| w_attr(&n, "val"));
    let liste = cocuk_listesi(rpr, kaynak);
    Bicim {
        kalin: ac("b"),
        italik: ac("i"),
        alti: deger("u").is_some_and(|v| v != "none") || cocuk(rpr, "u").is_some_and(|n| w_attr(&n, "val").is_none()),
        ustu: ac("strike").unwrap_or(false) || ac("dstrike").unwrap_or(false),
        renk: deger("color").and_then(onaltilik),
        vurgu: deger("highlight").and_then(|v| VURGULAR.iter().position(|(ad, ..)| *ad == v)).map(|i| i as u8),
        punto: deger("sz").and_then(|v| v.parse().ok()).filter(|v| (2..=3276).contains(v)),
        yazi_tipi: cocuk(rpr, "rFonts")
            .and_then(|n| w_attr(&n, "ascii").or_else(|| w_attr(&n, "hAnsi")))
            .filter(|v| !v.is_empty())
            .map(Rc::from),
        dikey: match deger("vertAlign") {
            Some("superscript") => Dikey::Ust,
            Some("subscript") => Dikey::Alt,
            _ => Dikey::Normal,
        },
        ozgun: (!liste.is_empty()).then(|| Rc::new(liste)),
    }
}

/// Satırda (w:r) metin dışındaki öğenin kilit nedeni; sorunsuzsa `None`.
fn satir_ogesi_nedeni(c: Node) -> Option<&'static str> {
    if c.tag_name().namespace() != Some(W) {
        return Some(match c.tag_name().name() {
            "AlternateContent" => "resim",
            _ => "korunan içerik",
        });
    }
    match c.tag_name().name() {
        "rPr" | "t" | "tab" | "cr" | "lastRenderedPageBreak" | "noBreakHyphen" | "softHyphen" => None,
        // Sayfa/sütun sonu düz satır sonuna dönüşmesin.
        "br" => w_attr(&c, "type").filter(|t| *t != "textWrapping").map(|_| "sayfa sonu"),
        "drawing" | "pict" | "object" => Some("resim"),
        "fldChar" | "instrText" | "delInstrText" => Some("alan"),
        "footnoteReference" | "endnoteReference" | "footnoteRef" | "endnoteRef" | "separator"
        | "continuationSeparator" => Some("dipnot"),
        "commentReference" | "annotationRef" => Some("yorum"),
        "sym" => Some("simge"),
        "ptab" => Some("konumlu sekme"),
        "ruby" => Some("ruby metni"),
        "delText" => Some("değişiklik izleme"),
        _ => Some("korunan içerik"),
    }
}

/// Paragraf çocuğunun kilit nedeni (satır ve pPr dışındakiler).
fn paragraf_ogesi_nedeni(c: Node) -> Option<&'static str> {
    if c.tag_name().namespace() != Some(W) {
        return Some(match c.tag_name().name() {
            "oMath" | "oMathPara" => "formül",
            "AlternateContent" => "resim",
            _ => "korunan içerik",
        });
    }
    match c.tag_name().name() {
        "pPr" | "r" | "proofErr" | "bookmarkStart" | "bookmarkEnd" => None,
        "hyperlink" => Some("köprü"),
        "ins" | "del" | "moveFrom" | "moveTo" | "moveFromRangeStart" | "moveFromRangeEnd"
        | "moveToRangeStart" | "moveToRangeEnd" => Some("değişiklik izleme"),
        "fldSimple" => Some("alan"),
        "commentRangeStart" | "commentRangeEnd" => Some("yorum"),
        "sdt" | "customXml" | "smartTag" => Some("içerik denetimi"),
        _ => Some("korunan içerik"),
    }
}

fn cocuk_listesi(n: Node, kaynak: &str) -> Vec<(String, String)> {
    n.children()
        .filter(|c| c.is_element())
        .map(|c| (c.tag_name().name().to_string(), kaynak[c.range()].to_string()))
        .collect()
}

fn paragraf_oku(p: Node, kaynak: &str, adlar: &HashMap<String, String>) -> Paragraf {
    let mut par = Paragraf::default();
    let mut ozgun = Ozgun { ham: kaynak[p.range()].to_string(), ..Default::default() };
    let mut nedenler: Vec<&'static str> = Vec::new();
    let mut neden = |n: &'static str| {
        if !nedenler.contains(&n) {
            nedenler.push(n);
        }
    };

    if let Some(ppr) = cocuk(p, "pPr") {
        ozgun.ppr = cocuk_listesi(ppr, kaynak);
        if let Some(id) = cocuk(ppr, "pStyle").and_then(|n| w_attr(&n, "val")) {
            par.stil = stil_coz(id, adlar);
        }
        if cocuk(ppr, "numPr").is_some() && !par.stil.baslik_mi() {
            par.stil = Stil::Madde;
        }
        par.hiza = match cocuk(ppr, "jc").and_then(|n| w_attr(&n, "val")) {
            Some("center") => Hiza::Orta,
            Some("right" | "end") => Hiza::Sag,
            Some("both" | "distribute") => Hiza::IkiYana,
            _ => Hiza::Sol,
        };
    }
    for c in p.children().filter(|c| c.is_element()) {
        if w(&c, "bookmarkStart") {
            ozgun.yer_imi_bas.push(kaynak[c.range()].to_string());
        } else if w(&c, "bookmarkEnd") {
            ozgun.yer_imi_son.push(kaynak[c.range()].to_string());
        } else if let Some(n) = paragraf_ogesi_nedeni(c) {
            neden(n);
        }
    }

    let mut metin = String::new();
    let mut dilimler: Vec<Dilim> = Vec::new();
    let mut murekkep = Vec::new();
    satirlari_gez(p, &mut |r| {
        let onceki = metin.len();
        for c in r.children().filter(|c| c.is_element()) {
            // Yazıt'ın kalem izi kilit nedeni değildir.
            if w(&c, "drawing") {
                if let Some(iz) = crate::cizim::oku(c) {
                    murekkep.push(Rc::new(iz));
                    continue;
                }
            }
            if let Some(n) = satir_ogesi_nedeni(c) {
                neden(n);
            }
            match c.tag_name().name() {
                "t" if w(&c, "t") => metin.push_str(c.text().unwrap_or("")),
                "tab" if w(&c, "tab") => metin.push('\t'),
                "br" | "cr" if w(&c, "br") || w(&c, "cr") => metin.push('\n'),
                "noBreakHyphen" => metin.push('\u{2011}'),
                "softHyphen" => metin.push('\u{ad}'),
                _ => {}
            }
        }
        let bicim = cocuk(r, "rPr").map(|n| bicim_oku(n, kaynak)).unwrap_or_default();
        // Metinsiz satırın biçimi yine de tutulur: boş paragrafta yazılacak
        // metin onu alır.
        dilimler.push(Dilim { uzunluk: metin.len() - onceki, bicim });
    });
    par.metin = metin;
    par.dilimler = dilimler;
    par.murekkep = murekkep;
    par.duzelt();
    // Yalnız resim, sayfa sonu ya da çizgi olan paragraf Yazıt'ta kendisi gösterilir.
    // Şekil, grafik, denklem ve form denetimi de Yazıt'ın kendi bloklarıdır.
    let bos = par.metin.trim().is_empty();
    let form = (nedenler == ["içerik denetimi"]).then(|| nesne::form_oku(p))
    .flatten();
    let blok: Option<(BlokTuru, Option<Rc<Resim>>, Option<Nesne>)> = if let Some(n) = form {
        Some((BlokTuru::Nesne, None, Some(n)))
    } else if !bos {
        None
    } else if nedenler == ["sayfa sonu"] {
        Some((BlokTuru::SayfaSonu, None, None))
    } else if nedenler == ["resim"] {
        resim_oku(p)
            .map(|r| (BlokTuru::Resim, Some(Rc::new(r)), None))
            .or_else(|| nesne::cizim_oku(p).map(|c| (BlokTuru::Nesne, None, Some(Nesne::Cizim(c)))))
            .or_else(|| {
                nesne::grafik_kimligi(p).map(|k| {
                    (BlokTuru::Nesne, None, Some(Nesne::Grafik(nesne::Grafik { kimlik: k, ..Default::default() })))
                })
            })
    } else if nedenler == ["formül"] {
        denklem::oku(p).map(|d| (BlokTuru::Nesne, None, Some(Nesne::Denklem(d))))
    } else if nedenler.is_empty() && cocuk(p, "pPr").and_then(|n| cocuk(n, "pBdr")).and_then(|n| cocuk(n, "bottom")).is_some()
    {
        Some((BlokTuru::Cizgi, None, None))
    } else {
        None
    };
    if let Some((tur, resim, nesne)) = blok {
        let mut b = match nesne {
            Some(n) => Paragraf::nesne_blogu(n, String::new()),
            None => Paragraf::yeni_blok(tur, String::new(), resim),
        };
        b.hiza = par.hiza;
        par = Paragraf { ozgun: Vec::new(), ..b };
    } else if !nedenler.is_empty() {
        par.tur = Tur::Kilitli;
        par.etiket = nedenler.join(", ");
    }
    ozgun.imza = par.imza();
    par.ozgun = vec![Rc::new(ozgun)];
    par
}

const R_NS: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const A_NS: &str = "http://schemas.openxmlformats.org/drawingml/2006/main";
const WP_NS: &str = "http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing";
/// EMU / piksel (96 dpi).
const EMU: f32 = 9525.0;

/// Paragraftaki tek satır içi/bağlı resim (DrawingML `a:blip`).
fn resim_oku(p: Node) -> Option<Resim> {
    let mut bliplar = p.descendants().filter(|d| d.tag_name().namespace() == Some(A_NS) && d.tag_name().name() == "blip");
    let blip = bliplar.next()?;
    if bliplar.next().is_some() {
        return None;
    }
    let kimlik = blip.attribute((R_NS, "embed"))?;
    let cerceve = blip
        .ancestors()
        .find(|a| a.tag_name().namespace() == Some(WP_NS) && matches!(a.tag_name().name(), "inline" | "anchor"))?;
    let kapsam = cerceve.children().find(|c| c.tag_name().namespace() == Some(WP_NS) && c.tag_name().name() == "extent")?;
    let olcu = |ad| kapsam.attribute(ad).and_then(|v: &str| v.parse::<f32>().ok()).map(|v| v / EMU);
    Some(Resim { en: olcu("cx")?, boy: olcu("cy")?, kimlik: kimlik.to_string(), ..Default::default() })
}

/// Yazıt'ın eklediği sayfa sonu.
pub fn sayfa_sonu_xml() -> String {
    r#"<w:p><w:r><w:br w:type="page"/></w:r></w:p>"#.into()
}

/// Yazıt'ın eklediği yatay çizgi (alt kenarlıklı boş paragraf).
pub fn cizgi_xml() -> String {
    r#"<w:p><w:pPr><w:pBdr><w:bottom w:val="single" w:sz="8" w:space="1" w:color="808080"/></w:pBdr></w:pPr></w:p>"#.into()
}

/// Ortalanmış satır içi resim paragrafı. `kimlik`: ilişki, `sira`: belgede tekil çizim numarası.
pub fn resim_xml(kimlik: &str, sira: u32, ad: &str, en: f32, boy: f32) -> String {
    let (cx, cy) = ((en * EMU).round() as u64, (boy * EMU).round() as u64);
    let mut ad_k = String::new();
    kacir(ad, &mut ad_k);
    format!(
        r#"<w:p><w:pPr><w:jc w:val="center"/></w:pPr><w:r><w:drawing><wp:inline xmlns:wp="{WP_NS}" distT="0" distB="0" distL="0" distR="0"><wp:extent cx="{cx}" cy="{cy}"/><wp:docPr id="{sira}" name="Resim {sira}" descr="{ad_k}"/><wp:cNvGraphicFramePr><a:graphicFrameLocks xmlns:a="{A_NS}" noChangeAspect="1"/></wp:cNvGraphicFramePr><a:graphic xmlns:a="{A_NS}"><a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/picture"><pic:pic xmlns:pic="http://schemas.openxmlformats.org/drawingml/2006/picture"><pic:nvPicPr><pic:cNvPr id="{sira}" name="{ad_k}"/><pic:cNvPicPr/></pic:nvPicPr><pic:blipFill><a:blip xmlns:r="{R_NS}" r:embed="{kimlik}"/><a:stretch><a:fillRect/></a:stretch></pic:blipFill><pic:spPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="{cx}" cy="{cy}"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></pic:spPr></pic:pic></a:graphicData></a:graphic></wp:inline></w:drawing></w:r></w:p>"#
    )
}

/// Paragrafın satırlarını (w:r) gezer: köprü, değişiklik izleme ve alan
/// sarmalayıcılarının içine iner; silinmiş metne ve iç içe metin kutularına
/// inmez.
fn satirlari_gez<'a, 'i>(n: Node<'a, 'i>, f: &mut impl FnMut(Node<'a, 'i>)) {
    for c in n.children().filter(|c| c.is_element()) {
        if w(&c, "r") {
            f(c);
        } else if w(&c, "hyperlink") || w(&c, "ins") || w(&c, "smartTag") || w(&c, "fldSimple")
            || w(&c, "sdt") || w(&c, "sdtContent") || w(&c, "customXml") || w(&c, "bdo") || w(&c, "dir")
            || w(&c, "moveTo")
        {
            satirlari_gez(c, f);
        }
    }
}

// ---------------------------------------------------------------- yazma

pub fn yaz<Y: Write + Seek>(belge: &Belge, yazici: Y) -> Result<(), Hata> {
    match &belge.kaynak {
        Some(k) if !k.parcalar.is_empty() => yaz_korumali(belge, k, yazici),
        _ => yaz_yeni(belge, yazici),
    }
}

fn secenek() -> zip::write::FileOptions {
    zip::write::FileOptions::default().compression_method(zip::CompressionMethod::Deflated)
}

/// Yazıt'ta eklenen (pakete henüz girmemiş) resimler; aynı resim bir kez.
fn yeni_resimler(belge: &Belge) -> Vec<&Resim> {
    let mut gorulen = HashSet::new();
    belge
        .paragraflar
        .iter()
        .filter_map(|p| p.resim.as_deref())
        .filter(|r| r.yeni.is_some() && gorulen.insert(r.kimlik.clone()))
        .collect()
}

fn resim_iliskisi(r: &Resim) -> String {
    let ad = r.yeni.as_ref().map_or("", |y| y.ad.as_str());
    format!(
        r#"<Relationship Id="{}" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/image" Target="media/{ad}"/>"#,
        r.kimlik
    )
}

/// Kayıtta pakete eklenen parça (resim, grafik, üst/alt bilgi).
struct EkParca {
    yol: String,
    iliski: String,
    /// `[Content_Types].xml` girdisi (`Default` ya da `Override`).
    tur: String,
    veri: Vec<u8>,
    /// Sıkıştırılmadan (resimler zaten sıkıştırılmış).
    ham: bool,
}

const ILISKI: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";

fn hiza_jc(h: Hiza) -> &'static str {
    match h {
        Hiza::Sol => "",
        Hiza::Orta => r#"<w:jc w:val="center"/>"#,
        Hiza::Sag => r#"<w:jc w:val="right"/>"#,
        Hiza::IkiYana => r#"<w:jc w:val="both"/>"#,
    }
}

fn alan(komut: &str) -> String {
    format!(r#"<w:fldSimple w:instr=" {komut} "><w:r><w:t>1</w:t></w:r></w:fldSimple>"#)
}

/// Üst/alt bilgi parçası.
fn bilgi_xml(b: &Bilgi, ust: bool) -> String {
    let kok = if ust { "hdr" } else { "ftr" };
    let mut x = format!(r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:{kok} xmlns:w="{W}">"#);
    let mut bos = true;
    if !b.metin.trim().is_empty() {
        x.push_str(&format!(r#"<w:p><w:pPr>{}</w:pPr><w:r><w:t xml:space="preserve">"#, hiza_jc(b.hiza)));
        kacir(b.metin.trim(), &mut x);
        x.push_str("</w:t></w:r></w:p>");
        bos = false;
    }
    if let Some(h) = b.numara {
        let metin = |t: &str| format!(r#"<w:r><w:t xml:space="preserve">{t}</w:t></w:r>"#);
        let govde = match b.bicim {
            1 => metin("Sayfa ") + &alan("PAGE"),
            2 => metin("Sayfa ") + &alan("PAGE") + &metin(" / ") + &alan("NUMPAGES"),
            3 => metin("- ") + &alan("PAGE") + &metin(" -"),
            _ => alan("PAGE"),
        };
        x.push_str(&format!("<w:p><w:pPr>{}</w:pPr>{govde}</w:p>", hiza_jc(h)));
        bos = false;
    }
    if bos {
        x.push_str("<w:p/>");
    }
    x.push_str(&format!("</w:{kok}>"));
    x
}

/// Pakete eklenecek parçalar ve son bölümün değişen üst/alt bilgi başvuruları
/// (`None`: başvuru kaldırılır). `yeni`: kaynaksız belge (bütün bilgiler yazılır).
fn ek_parcalar(belge: &Belge, yeni: bool) -> (Vec<EkParca>, Vec<(&'static str, Option<String>)>) {
    let mut ekler = Vec::new();
    for r in yeni_resimler(belge) {
        let Some(y) = &r.yeni else { continue };
        let uzanti = y.ad.rsplit('.').next().unwrap_or("").to_ascii_lowercase();
        ekler.push(EkParca {
            yol: format!("word/media/{}", y.ad),
            iliski: resim_iliskisi(r),
            tur: format!(r#"<Default Extension="{uzanti}" ContentType="{}"/>"#, y.icerik_turu),
            veri: r.veri.clone(),
            ham: true,
        });
    }
    let mut gorulen = HashSet::new();
    for p in &belge.paragraflar {
        let Some(Nesne::Grafik(g)) = p.nesne.as_deref() else { continue };
        let Some(ad) = &g.yeni else { continue };
        if !gorulen.insert(g.kimlik.clone()) {
            continue;
        }
        ekler.push(EkParca {
            yol: format!("word/charts/{ad}"),
            iliski: format!(r#"<Relationship Id="{}" Type="{ILISKI}/chart" Target="charts/{ad}"/>"#, g.kimlik),
            tur: format!(r#"<Override PartName="/word/charts/{ad}" ContentType="application/vnd.openxmlformats-officedocument.drawingml.chart+xml"/>"#),
            veri: g.parca_xml().into_bytes(),
            ham: false,
        });
    }
    let zaman = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos() as u64);
    let mut basvuru = Vec::new();
    for (b, ust) in [(&belge.ust, true), (&belge.alt, false)] {
        let (etiket, tur, kisa) = if ust { ("headerReference", "header", "Ust") } else { ("footerReference", "footer", "Alt") };
        if !(b.degisti || yeni) {
            continue;
        }
        if b.bos_mu() {
            if !yeni {
                basvuru.push((etiket, None));
            }
            continue;
        }
        let (ad, kimlik) = if yeni { (format!("{tur}1.xml"), format!("rId{kisa}")) } else { (format!("{tur}-yazit-{zaman:x}.xml"), format!("rIdYzt{kisa}{zaman:x}")) };
        ekler.push(EkParca {
            yol: format!("word/{ad}"),
            iliski: format!(r#"<Relationship Id="{kimlik}" Type="{ILISKI}/{tur}" Target="{ad}"/>"#),
            tur: format!(r#"<Override PartName="/word/{ad}" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.{tur}+xml"/>"#),
            veri: bilgi_xml(b, ust).into_bytes(),
            ham: false,
        });
        basvuru.push((etiket, Some(kimlik)));
    }
    (ekler, basvuru)
}

/// İçerik türleri listesine eksik girdileri ekler (aynı uzantı/parça iki kez girmez).
fn turleri_ekle(mevcut: &str, girdiler: &[String]) -> String {
    let kucuk = mevcut.to_ascii_lowercase();
    let mut eklenen: Vec<String> = Vec::new();
    for g in girdiler {
        let anahtar = g.split('"').nth(1).unwrap_or("").to_ascii_lowercase();
        let var = if g.starts_with("<Default") {
            kucuk.contains(&format!("extension=\"{anahtar}\""))
        } else {
            kucuk.contains(&format!("partname=\"{anahtar}\""))
        };
        if !var && !eklenen.iter().any(|e| e.split('"').nth(1).unwrap_or("").eq_ignore_ascii_case(&anahtar)) {
            eklenen.push(g.clone());
        }
    }
    kapanistan_once(mevcut, &eklenen.concat())
}

/// Son bölümün (`w:sectPr`) varsayılan üst/alt bilgi başvurularını değiştirir.
fn bolum_duzenle(govde_son: &str, basvuru: &[(&str, Option<String>)]) -> String {
    if basvuru.is_empty() {
        return govde_son.to_string();
    }
    let mut s = govde_son.to_string();
    for (etiket, _) in basvuru {
        let ac = format!("<w:{etiket}");
        let mut i = 0;
        while let Some(j) = s[i..].find(&ac) {
            let b = i + j;
            let e = s[b..].find('>').map_or(s.len(), |k| b + k + 1);
            let t = &s[b..e];
            if t.contains(r#"w:type="default""#) || !t.contains("w:type=") {
                s.replace_range(b..e, "");
                i = b;
            } else {
                i = e;
            }
        }
    }
    let yeni: String = basvuru
        .iter()
        .filter_map(|(etiket, k)| k.as_ref().map(|k| format!(r#"<w:{etiket} xmlns:r="{R_NS}" w:type="default" r:id="{k}"/>"#)))
        .collect();
    if yeni.is_empty() {
        return s;
    }
    match s.find("<w:sectPr") {
        Some(b) => {
            let e = s[b..].find('>').map_or(s.len(), |k| b + k + 1);
            if s[..e].ends_with("/>") {
                s.replace_range(e - 2..e, &format!(">{yeni}</w:sectPr>"));
            } else {
                s.insert_str(e, &yeni);
            }
            s
        }
        None => format!("{s}<w:sectPr>{yeni}</w:sectPr>"),
    }
}

fn ek_parcalari_yaz<Y: Write + Seek>(ekler: &[EkParca], zip: &mut zip::ZipWriter<Y>) -> Result<(), Hata> {
    for e in ekler {
        let secim = if e.ham { zip::write::FileOptions::default().compression_method(zip::CompressionMethod::Stored) } else { secenek() };
        zip.start_file(e.yol.as_str(), secim)?;
        zip.write_all(&e.veri)?;
    }
    Ok(())
}

fn yaz_yeni<Y: Write + Seek>(belge: &Belge, yazici: Y) -> Result<(), Hata> {
    let (ekler, basvuru) = ek_parcalar(belge, true);
    let iliskiler: String = ekler.iter().map(|e| e.iliski.as_str()).collect();
    let turler: Vec<String> = ekler.iter().map(|e| e.tur.clone()).collect();
    let mut zip = zip::ZipWriter::new(yazici);
    let dosyalar: [(&str, String); 6] = [
        ("[Content_Types].xml", turleri_ekle(ICERIK_TURLERI, &turler)),
        ("_rels/.rels", KOK_ILISKILER.into()),
        ("word/_rels/document.xml.rels", kapanistan_once(BELGE_ILISKILER, &iliskiler)),
        ("word/styles.xml", STILLER.into()),
        ("word/numbering.xml", numaralar_xml(0, 1)),
        ("word/document.xml", govde_xml_basvurulu(belge, &basvuru)),
    ];
    for (ad, icerik) in dosyalar {
        zip.start_file(ad, secenek())?;
        zip.write_all(icerik.as_bytes())?;
    }
    ek_parcalari_yaz(&ekler, &mut zip)?;
    zip.finish()?;
    Ok(())
}

fn kacir(s: &str, cikti: &mut String) {
    for c in s.chars() {
        match c {
            '&' => cikti.push_str("&amp;"),
            '<' => cikti.push_str("&lt;"),
            '>' => cikti.push_str("&gt;"),
            '"' => cikti.push_str("&quot;"),
            // XML 1.0'da geçersiz denetim karakterleri atılır.
            c if (c as u32) < 0x20 && !matches!(c, '\t' | '\n' | '\r') => {}
            '\u{fffe}' | '\u{ffff}' => {}
            c => cikti.push(c),
        }
    }
}

/// Stil → styleId. Belgenin kendi kimlikleri ("Balk1") önce; yoksa
/// standart kimlik kullanılır ve tanımı styles.xml'e eklenmek üzere not edilir.
struct StilKimlik {
    var: HashMap<Stil, String>,
    eksik: HashSet<Stil>,
    madde: bool,
    num_id: u32,
    /// Yazılan kalem izi sayısı (docPr kimliği).
    murekkep: u32,
}

impl StilKimlik {
    fn standart() -> Self {
        StilKimlik { var: HashMap::new(), eksik: HashSet::new(), madde: false, num_id: 1, murekkep: 0 }
    }

    fn belgeden(stiller: &str, num_id: u32) -> Self {
        let mut var = HashMap::new();
        if let Ok(adlar) = stil_adlari(stiller) {
            let mut liste: Vec<_> = adlar.into_iter().collect();
            liste.sort();
            for (id, ad) in liste {
                let stil = match ad.replace(' ', "").as_str() {
                    "heading1" => Stil::Baslik1,
                    "heading2" => Stil::Baslik2,
                    "heading3" => Stil::Baslik3,
                    "quote" => Stil::Alinti,
                    "listparagraph" => Stil::Madde,
                    _ => continue,
                };
                var.entry(stil).or_insert(id);
            }
        }
        StilKimlik { var, eksik: HashSet::new(), madde: false, num_id, murekkep: 0 }
    }

    fn id(&mut self, stil: Stil) -> Option<String> {
        if stil == Stil::Madde {
            self.madde = true;
        }
        let standart = standart_id(stil)?;
        Some(self.var.get(&stil).cloned().unwrap_or_else(|| {
            self.eksik.insert(stil);
            standart.to_string()
        }))
    }
}

fn standart_id(stil: Stil) -> Option<&'static str> {
    match stil {
        Stil::Normal => None,
        Stil::Baslik1 => Some("Heading1"),
        Stil::Baslik2 => Some("Heading2"),
        Stil::Baslik3 => Some("Heading3"),
        Stil::Alinti => Some("Quote"),
        Stil::Madde => Some("ListParagraph"),
    }
}

/// OOXML şemasındaki w:pPr ve w:rPr çocuk sırası (Word sırasız öğeyi bozuk sayar).
const PPR_SIRA: &[&str] = &[
    "pStyle", "keepNext", "keepLines", "pageBreakBefore", "framePr", "widowControl", "numPr",
    "suppressLineNumbers", "pBdr", "shd", "tabs", "suppressAutoHyphens", "kinsoku", "wordWrap",
    "overflowPunct", "topLinePunct", "autoSpaceDE", "autoSpaceDN", "bidi", "adjustRightInd",
    "snapToGrid", "spacing", "ind", "contextualSpacing", "mirrorIndents", "suppressOverlap", "jc",
    "textDirection", "textAlignment", "textboxTightWrap", "outlineLvl", "divId", "cnfStyle", "rPr",
    "sectPr", "pPrChange",
];
const RPR_SIRA: &[&str] = &[
    "rStyle", "rFonts", "b", "bCs", "i", "iCs", "caps", "smallCaps", "strike", "dstrike", "outline",
    "shadow", "emboss", "imprint", "noProof", "snapToGrid", "vanish", "webHidden", "color", "spacing",
    "w", "kern", "position", "sz", "szCs", "highlight", "u", "effect", "bdr", "shd", "fitText",
    "vertAlign", "rtl", "cs", "em", "lang", "eastAsianLayout", "specVanish", "oMath", "rPrChange",
];

/// Özellik listesinden `kaldir` adlarını çıkarır, `ekle`yi ekler, şema sırasına dizer.
fn ozellik_duzenle(
    liste: &[(String, String)],
    kaldir: &[&str],
    ekle: Vec<(&str, String)>,
    sira: &[&str],
) -> Vec<(String, String)> {
    let mut yeni: Vec<(String, String)> = liste.iter().filter(|(ad, _)| !kaldir.contains(&ad.as_str())).cloned().collect();
    yeni.extend(ekle.into_iter().map(|(a, x)| (a.to_string(), x)));
    // Bilinmeyen öğeler (genişletmeler) yerinde kalsın: sondaki değişiklik
    // izleme öğesinden önce.
    let yer = |ad: &str| sira.iter().position(|s| *s == ad).unwrap_or(sira.len() - 2);
    yeni.sort_by_key(|(ad, _)| yer(ad));
    yeni
}

/// Karakter biçiminin `w:rPr` çocukları. Özgün özelliklerden modelin
/// değiştirmediği öğeler olduğu gibi kalır (tema yazı tipi, `w:bCs`…).
fn rpr_listesi(b: &Bicim) -> Vec<(String, String)> {
    let bos = Vec::new();
    let ozgun = b.ozgun.as_deref().unwrap_or(&bos);
    // Özgünün kendi okunuşu: hangi alanın değiştiği buna göre anlaşılır.
    let once = ozgun_bicimi(ozgun);
    let (mut kaldir, mut ekle): (Vec<&str>, Vec<(&str, String)>) = (Vec::new(), Vec::new());
    let bayrak = |v: Option<bool>, ad: &'static str, cs: &'static str, kaldir: &mut Vec<&str>, ekle: &mut Vec<(&str, String)>| {
        kaldir.extend([ad, cs]);
        match v {
            Some(true) => ekle.extend([(ad, format!("<w:{ad}/>")), (cs, format!("<w:{cs}/>"))]),
            Some(false) => ekle.extend([(ad, format!(r#"<w:{ad} w:val="0"/>"#)), (cs, format!(r#"<w:{cs} w:val="0"/>"#))]),
            None => {}
        }
    };
    if b.kalin != once.kalin {
        bayrak(b.kalin, "b", "bCs", &mut kaldir, &mut ekle);
    }
    if b.italik != once.italik {
        bayrak(b.italik, "i", "iCs", &mut kaldir, &mut ekle);
    }
    if b.alti != once.alti {
        kaldir.push("u");
        if b.alti {
            ekle.push(("u", r#"<w:u w:val="single"/>"#.into()));
        }
    }
    if b.ustu != once.ustu {
        kaldir.extend(["strike", "dstrike"]);
        if b.ustu {
            ekle.push(("strike", "<w:strike/>".into()));
        }
    }
    if b.renk != once.renk {
        kaldir.push("color");
        if let Some(r) = b.renk {
            ekle.push(("color", format!(r#"<w:color w:val="{r:06X}"/>"#)));
        }
    }
    if b.vurgu != once.vurgu {
        kaldir.push("highlight");
        if let Some((ad, ..)) = b.vurgu.and_then(|v| VURGULAR.get(v as usize)) {
            ekle.push(("highlight", format!(r#"<w:highlight w:val="{ad}"/>"#)));
        }
    }
    if b.punto != once.punto {
        kaldir.extend(["sz", "szCs"]);
        if let Some(v) = b.punto {
            ekle.extend([("sz", format!(r#"<w:sz w:val="{v}"/>"#)), ("szCs", format!(r#"<w:szCs w:val="{v}"/>"#))]);
        }
    }
    if b.yazi_tipi != once.yazi_tipi {
        kaldir.push("rFonts");
        if let Some(ad) = &b.yazi_tipi {
            let mut e = String::new();
            kacir(ad, &mut e);
            ekle.push(("rFonts", format!(r#"<w:rFonts w:ascii="{e}" w:hAnsi="{e}" w:cs="{e}"/>"#)));
        }
    }
    if b.dikey != once.dikey {
        kaldir.push("vertAlign");
        match b.dikey {
            Dikey::Ust => ekle.push(("vertAlign", r#"<w:vertAlign w:val="superscript"/>"#.into())),
            Dikey::Alt => ekle.push(("vertAlign", r#"<w:vertAlign w:val="subscript"/>"#.into())),
            Dikey::Normal => {}
        }
    }
    if kaldir.is_empty() {
        return ozgun.clone();
    }
    ozellik_duzenle(ozgun, &kaldir, ekle, RPR_SIRA)
}

/// Özgün `w:rPr` çocuk listesinin biçimi (XML'i yeniden ayrıştırarak).
fn ozgun_bicimi(liste: &[(String, String)]) -> Bicim {
    if liste.is_empty() {
        return Bicim::default();
    }
    let ic: String = liste.iter().map(|(_, x)| x.as_str()).collect();
    let xml = format!(r#"<w:rPr xmlns:w="{W}">{ic}</w:rPr>"#);
    match Document::parse(&xml) {
        Ok(d) => Bicim { ozgun: None, ..bicim_oku(d.root_element(), &xml) },
        Err(_) => Bicim::default(),
    }
}

/// Tek biçimli metin parçası → `<w:r>`.
fn satir_xml(metin: &str, bicim: &Bicim, x: &mut String) {
    x.push_str("<w:r>");
    let rpr = rpr_listesi(bicim);
    if !rpr.is_empty() {
        x.push_str("<w:rPr>");
        rpr.iter().for_each(|(_, e)| x.push_str(e));
        x.push_str("</w:rPr>");
    }
    let mut parca = String::new();
    let bosalt = |parca: &mut String, x: &mut String| {
        if !parca.is_empty() {
            x.push_str(r#"<w:t xml:space="preserve">"#);
            kacir(parca, x);
            x.push_str("</w:t>");
            parca.clear();
        }
    };
    for c in metin.chars() {
        match c {
            '\t' => {
                bosalt(&mut parca, x);
                x.push_str("<w:tab/>");
            }
            '\n' => {
                bosalt(&mut parca, x);
                x.push_str("<w:br/>");
            }
            '\r' => {}
            c => parca.push(c),
        }
    }
    bosalt(&mut parca, x);
    x.push_str("</w:r>");
}

fn paragraf_xml(p: &Paragraf, o: Option<&Ozgun>, ids: &mut StilKimlik, yer_imleri: bool, x: &mut String) {
    let mut p = p.clone();
    p.duzelt();
    let p = &p;
    // Paragraf özellikleri: değişmediyse özgünü olduğu gibi.
    let stil_degisti = o.is_none_or(|o| o.imza.stil != p.stil);
    let hiza_degisti = o.is_none_or(|o| o.imza.hiza != p.hiza);
    let bos = Vec::new();
    let ppr_ozgun = o.map_or(&bos, |o| &o.ppr);
    let mut kaldir: Vec<&str> = Vec::new();
    let mut ekle: Vec<(&str, String)> = Vec::new();
    if !yer_imleri {
        // Bölüm sonu yalnız özgünü ilk yazan paragrafta kalır (bölünen
        // paragrafın iki yarısı da taşımasın).
        kaldir.push("sectPr");
    }
    if stil_degisti {
        kaldir.extend(["pStyle", "numPr"]);
        if let Some(id) = ids.id(p.stil) {
            let mut e = String::new();
            kacir(&id, &mut e);
            ekle.push(("pStyle", format!(r#"<w:pStyle w:val="{e}"/>"#)));
        }
        if p.stil == Stil::Madde {
            ekle.push(("numPr", format!(r#"<w:numPr><w:ilvl w:val="0"/><w:numId w:val="{}"/></w:numPr>"#, ids.num_id)));
        }
    }
    if hiza_degisti {
        kaldir.push("jc");
        match p.hiza {
            Hiza::Sol => {}
            Hiza::Orta => ekle.push(("jc", r#"<w:jc w:val="center"/>"#.into())),
            Hiza::Sag => ekle.push(("jc", r#"<w:jc w:val="right"/>"#.into())),
            Hiza::IkiYana => ekle.push(("jc", r#"<w:jc w:val="both"/>"#.into())),
        }
    }
    let ppr = ozellik_duzenle(ppr_ozgun, &kaldir, ekle, PPR_SIRA);

    if p.buyuk != 0 && !p.harf.is_empty() {
        x.push_str(&format!(
            r#"<w:p><w:pPr><w:keepNext/><w:framePr w:dropCap="{}" w:lines="3" w:wrap="around" w:vAnchor="text" w:hAnchor="text"/><w:spacing w:after="0" w:line="827" w:lineRule="exact"/><w:textAlignment w:val="baseline"/></w:pPr><w:r><w:rPr><w:position w:val="-6"/><w:sz w:val="98"/><w:szCs w:val="98"/></w:rPr><w:t>"#,
            if p.buyuk == 2 { "margin" } else { "drop" }
        ));
        kacir(&p.harf, x);
        x.push_str("</w:t></w:r></w:p>");
    }
    x.push_str("<w:p>");
    if !ppr.is_empty() {
        x.push_str("<w:pPr>");
        ppr.iter().for_each(|(_, e)| x.push_str(e));
        x.push_str("</w:pPr>");
    }
    if let (Some(o), true) = (o, yer_imleri) {
        o.yer_imi_bas.iter().for_each(|e| x.push_str(e));
    }
    for iz in &p.murekkep {
        ids.murekkep += 1;
        // Belgedeki öbür şekillerle çakışmayacak kimlik aralığı.
        x.push_str(&iz.xml(1_900_000_000 + ids.murekkep));
    }
    for (r, bicim) in p.araliklar() {
        if !r.is_empty() {
            satir_xml(&p.metin[r], bicim, x);
        }
    }
    if let (Some(o), true) = (o, yer_imleri) {
        o.yer_imi_son.iter().for_each(|e| x.push_str(e));
    }
    x.push_str("</w:p>");
}

fn govde_xml_basvurulu(belge: &Belge, basvuru: &[(&str, Option<String>)]) -> String {
    let mut x = String::with_capacity(1024 + belge.paragraflar.len() * 128);
    x.push_str(r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>"#);
    x.push_str(r#"<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body>"#);
    let mut ids = StilKimlik::standart();
    for p in &belge.paragraflar {
        match (p.tur, p.ozgun.first()) {
            // Yazıt'ın eklediği blok (resim, sayfa sonu…) kendi XML'iyle.
            (Tur::Blok, Some(o)) => x.push_str(&o.ham),
            (Tur::Blok, None) => {}
            _ => paragraf_xml(p, None, &mut ids, false, &mut x),
        }
    }
    // A4, 2,5 cm kenar boşlukları.
    x.push_str("<w:sectPr>");
    for (etiket, kimlik) in basvuru {
        if let Some(k) = kimlik {
            x.push_str(&format!(r#"<w:{etiket} xmlns:r="{R_NS}" w:type="default" r:id="{k}"/>"#));
        }
    }
    x.push_str(r#"<w:pgSz w:w="11906" w:h="16838"/><w:pgMar w:top="1417" w:right="1417" w:bottom="1417" w:left="1417" w:header="708" w:footer="708" w:gutter="0"/></w:sectPr>"#);
    x.push_str("</w:body></w:document>");
    x
}

fn imlec(o: &Rc<Ozgun>) -> *const Ozgun {
    Rc::as_ptr(o)
}

/// Kaynaklı belgenin gövdesi. Değişmeyen öğe özgün XML'iyle birebir yazılır;
/// aynı özgünü paylaşan (bölünmüş) paragraflardan yalnız biri birebir olabilir.
fn korumali_govde(belge: &Belge, k: &Kaynak, ids: &mut StilKimlik, basvuru: &[(&str, Option<String>)]) -> String {
    let mut x = String::with_capacity(k.govde_bas.len() + k.govde_son.len() + belge.paragraflar.len() * 256);
    x.push_str(&k.govde_bas);

    // 1. geçiş: birebir yazılacaklar (her özgün için ilk uygun paragraf).
    let mut birebir_ozgun: HashSet<*const Ozgun> = HashSet::new();
    let birebir: Vec<bool> = belge
        .paragraflar
        .iter()
        .map(|p| {
            let Some(o) = p.ozgun.first() else { return false };
            let uygun = p.tur == Tur::Blok || p.imza() == o.imza;
            uygun && birebir_ozgun.insert(imlec(o))
        })
        .collect();

    // 2. geçiş. Bir özgünün görünmez öğeleri ve yer imleri bir kez yazılır.
    let mut aktarilan: HashSet<*const Ozgun> = HashSet::new();
    for (p, &bire) in belge.paragraflar.iter().zip(&birebir) {
        // Sahipsiz kalan (birebir yazılmayacak) özgünlerin artıkları.
        let mut artik_yer_imi = |o: &Rc<Ozgun>, x: &mut String, yer_imi: bool| {
            if birebir_ozgun.contains(&imlec(o)) || !aktarilan.insert(imlec(o)) {
                return false;
            }
            o.onceki.iter().for_each(|e| x.push_str(e));
            if yer_imi {
                o.yer_imi_bas.iter().chain(&o.yer_imi_son).for_each(|e| x.push_str(e));
            }
            true
        };
        for ek in p.ozgun.iter().skip(1) {
            artik_yer_imi(ek, &mut x, true);
        }
        let Some(o) = p.ozgun.first() else {
            if p.tur != Tur::Blok {
                paragraf_xml(p, None, ids, false, &mut x);
            }
            continue;
        };
        if bire {
            aktarilan.insert(imlec(o));
            o.onceki.iter().for_each(|e| x.push_str(e));
            x.push_str(&o.on_ham);
            x.push_str(&o.ham);
        } else if p.tur != Tur::Blok {
            let yer_imleri = artik_yer_imi(o, &mut x, false);
            paragraf_xml(p, Some(o), ids, yer_imleri, &mut x);
        }
    }
    x.push_str(&bolum_duzenle(&k.govde_son, basvuru));
    x.push_str("</w:body>");
    // Kök öğenin kapanışı: açılış etiketindeki ad.
    let kok_ad = k
        .govde_bas
        .match_indices('<')
        .map(|(i, _)| &k.govde_bas[i + 1..])
        .find(|s| !s.starts_with('?') && !s.starts_with('!'))
        .map(|s| &s[..kok_etiket_uzunlugu(s)])
        .unwrap_or("w:document");
    x.push_str(&format!("</{kok_ad}>"));
    x
}

fn yaz_korumali<Y: Write + Seek>(belge: &Belge, k: &Kaynak, yazici: Y) -> Result<(), Hata> {
    let metin = |ad: &str| {
        k.parcalar.iter().find(|(a, _)| a == ad).map(|(_, b)| String::from_utf8_lossy(b).into_owned())
    };
    let stiller = metin("word/styles.xml");
    let numaralar = metin("word/numbering.xml");

    // Yeni madde listesi için boş numara kimlikleri.
    let (soyut_id, num_id) = numaralar.as_deref().map_or((0, 1), bos_numara_kimlikleri);
    let mut ids = StilKimlik::belgeden(stiller.as_deref().unwrap_or(""), num_id);
    let (ekler, basvuru) = ek_parcalar(belge, false);
    let govde = korumali_govde(belge, k, &mut ids, &basvuru);

    let mut degisen: HashMap<&str, String> = HashMap::new();
    degisen.insert("word/document.xml", govde);
    let mut yeni_parcalar: Vec<(&str, String)> = Vec::new();
    let mut tur_ekle: Vec<&str> = Vec::new();
    let mut iliski_ekle: Vec<&str> = Vec::new();

    if !ids.eksik.is_empty() {
        let mut eksikler: Vec<Stil> = ids.eksik.iter().copied().collect();
        eksikler.sort_by_key(|s| s.sira());
        let tanimlar: String = eksikler.iter().filter_map(|s| stil_tanimi(*s)).collect();
        match &stiller {
            Some(s) => {
                degisen.insert("word/styles.xml", kapanistan_once(s, &tanimlar));
            }
            None => {
                yeni_parcalar.push(("word/styles.xml", STILLER.into()));
                tur_ekle.push(r#"<Override PartName="/word/styles.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.styles+xml"/>"#);
                iliski_ekle.push(r#"<Relationship Id="rIdYazitStil" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles" Target="styles.xml"/>"#);
            }
        }
    }
    if ids.madde {
        match &numaralar {
            Some(n) => {
                if let Some(yeni) = numara_ekle(n, soyut_id, num_id) {
                    degisen.insert("word/numbering.xml", yeni);
                }
            }
            None => {
                yeni_parcalar.push(("word/numbering.xml", numaralar_xml(soyut_id, num_id)));
                tur_ekle.push(r#"<Override PartName="/word/numbering.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.numbering+xml"/>"#);
                iliski_ekle.push(r#"<Relationship Id="rIdYazitNumara" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/numbering" Target="numbering.xml"/>"#);
            }
        }
    }
    if !tur_ekle.is_empty() || !ekler.is_empty() {
        if let Some(t) = metin("[Content_Types].xml") {
            let girdiler: Vec<String> = tur_ekle.iter().map(|t| t.to_string()).chain(ekler.iter().map(|e| e.tur.clone())).collect();
            degisen.insert("[Content_Types].xml", turleri_ekle(&t, &girdiler));
        }
        let ek = iliski_ekle.concat() + &ekler.iter().map(|e| e.iliski.as_str()).collect::<String>();
        match metin("word/_rels/document.xml.rels") {
            Some(r) => {
                degisen.insert("word/_rels/document.xml.rels", kapanistan_once(&r, &ek));
            }
            None => yeni_parcalar.push(("word/_rels/document.xml.rels", kapanistan_once(BELGE_ILISKILER_BOS, &ek))),
        }
    }

    let mut zip = zip::ZipWriter::new(yazici);
    for (ad, icerik) in &k.parcalar {
        zip.start_file(ad.as_str(), secenek())?;
        match degisen.get(ad.as_str()) {
            Some(yeni) => zip.write_all(yeni.as_bytes())?,
            None => zip.write_all(icerik)?,
        }
    }
    for (ad, icerik) in yeni_parcalar {
        zip.start_file(ad, secenek())?;
        zip.write_all(icerik.as_bytes())?;
    }
    ek_parcalari_yaz(&ekler, &mut zip)?;
    zip.finish()?;
    Ok(())
}

/// Kök öğenin kapanış etiketinden önce `ek` ekler.
fn kapanistan_once(xml: &str, ek: &str) -> String {
    match xml.rfind("</") {
        Some(i) => format!("{}{}{}", &xml[..i], ek, &xml[i..]),
        None => xml.to_string(),
    }
}

/// numbering.xml'de kullanılmayan (abstractNumId, numId).
fn bos_numara_kimlikleri(xml: &str) -> (u32, u32) {
    let Ok(doc) = Document::parse(xml) else { return (90_000, 90_000) };
    let en_buyuk = |ad: &str, oz: &str| {
        doc.descendants()
            .filter(|n| w(n, ad))
            .filter_map(|n| w_attr(&n, oz)?.parse::<u32>().ok())
            .max()
            .map_or(0, |m| m + 1)
    };
    (en_buyuk("abstractNum", "abstractNumId"), en_buyuk("num", "numId").max(1))
}

const NUMARA_SOYUT: &str = r#"<w:multiLevelType w:val="singleLevel"/><w:lvl w:ilvl="0"><w:start w:val="1"/><w:numFmt w:val="bullet"/><w:lvlText w:val="•"/><w:lvlJc w:val="left"/><w:pPr><w:ind w:left="720" w:hanging="360"/></w:pPr></w:lvl>"#;

/// Belgenin numbering.xml'ine madde listesi tanımı ekler: soyut tanımlar
/// şema gereği w:num öğelerinden önce gelir.
fn numara_ekle(xml: &str, soyut_id: u32, num_id: u32) -> Option<String> {
    let doc = Document::parse(xml).ok()?;
    let soyut = format!(r#"<w:abstractNum xmlns:w="{W}" w:abstractNumId="{soyut_id}">{NUMARA_SOYUT}</w:abstractNum>"#);
    let num = format!(r#"<w:num xmlns:w="{W}" w:numId="{num_id}"><w:abstractNumId w:val="{soyut_id}"/></w:num>"#);
    let kok = doc.root_element();
    let ilk_num = kok.children().find(|c| w(c, "num") || w(c, "numIdMacAtCleanup")).map(|c| c.range().start);
    let son_num = kok.children().rfind(|c| w(c, "num")).map(|c| c.range().end);
    let mut s = xml.to_string();
    match (ilk_num, son_num) {
        (Some(ilk), Some(son)) => {
            s.insert_str(son, &num);
            s.insert_str(ilk, &soyut);
            Some(s)
        }
        _ => Some(kapanistan_once(xml, &(soyut + &num))),
    }
}

fn numaralar_xml(soyut_id: u32, num_id: u32) -> String {
    format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:numbering xmlns:w="{W}"><w:abstractNum w:abstractNumId="{soyut_id}">{NUMARA_SOYUT}</w:abstractNum><w:num w:numId="{num_id}"><w:abstractNumId w:val="{soyut_id}"/></w:num></w:numbering>"#
    )
}

/// Belgede olmayan stilin tanımı (kendi ad alanı bildirimiyle).
fn stil_tanimi(stil: Stil) -> Option<String> {
    let govde = match stil {
        Stil::Normal => return None,
        Stil::Baslik1 => r#"w:styleId="Heading1"><w:name w:val="heading 1"/><w:basedOn w:val="Normal"/><w:next w:val="Normal"/><w:qFormat/><w:pPr><w:keepNext/><w:spacing w:before="360" w:after="120"/><w:outlineLvl w:val="0"/></w:pPr><w:rPr><w:b/><w:bCs/><w:sz w:val="36"/><w:szCs w:val="36"/></w:rPr>"#,
        Stil::Baslik2 => r#"w:styleId="Heading2"><w:name w:val="heading 2"/><w:basedOn w:val="Normal"/><w:next w:val="Normal"/><w:qFormat/><w:pPr><w:keepNext/><w:spacing w:before="240" w:after="120"/><w:outlineLvl w:val="1"/></w:pPr><w:rPr><w:b/><w:bCs/><w:sz w:val="30"/><w:szCs w:val="30"/></w:rPr>"#,
        Stil::Baslik3 => r#"w:styleId="Heading3"><w:name w:val="heading 3"/><w:basedOn w:val="Normal"/><w:next w:val="Normal"/><w:qFormat/><w:pPr><w:keepNext/><w:spacing w:before="200" w:after="80"/><w:outlineLvl w:val="2"/></w:pPr><w:rPr><w:b/><w:bCs/><w:sz w:val="26"/><w:szCs w:val="26"/></w:rPr>"#,
        Stil::Alinti => r#"w:styleId="Quote"><w:name w:val="Quote"/><w:basedOn w:val="Normal"/><w:qFormat/><w:pPr><w:ind w:left="720" w:right="720"/></w:pPr><w:rPr><w:i/><w:iCs/><w:color w:val="595959"/></w:rPr>"#,
        Stil::Madde => r#"w:styleId="ListParagraph"><w:name w:val="List Paragraph"/><w:basedOn w:val="Normal"/><w:qFormat/><w:pPr><w:ind w:left="720"/><w:contextualSpacing/></w:pPr>"#,
    };
    Some(format!(r#"<w:style xmlns:w="{W}" w:type="paragraph" {govde}</w:style>"#))
}

const ICERIK_TURLERI: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/><Override PartName="/word/styles.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.styles+xml"/><Override PartName="/word/numbering.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.numbering+xml"/></Types>"#;

const KOK_ILISKILER: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/></Relationships>"#;

const BELGE_ILISKILER: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles" Target="styles.xml"/><Relationship Id="rId2" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/numbering" Target="numbering.xml"/></Relationships>"#;

const BELGE_ILISKILER_BOS: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"></Relationships>"#;

const STILLER: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:styles xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:docDefaults><w:rPrDefault><w:rPr><w:rFonts w:ascii="Noto Sans" w:hAnsi="Noto Sans" w:eastAsia="Noto Sans" w:cs="Noto Sans"/><w:sz w:val="22"/><w:szCs w:val="22"/><w:lang w:val="tr-TR"/></w:rPr></w:rPrDefault><w:pPrDefault><w:pPr><w:spacing w:after="120" w:line="276" w:lineRule="auto"/></w:pPr></w:pPrDefault></w:docDefaults><w:style w:type="paragraph" w:default="1" w:styleId="Normal"><w:name w:val="Normal"/><w:qFormat/></w:style><w:style w:type="paragraph" w:styleId="Heading1"><w:name w:val="heading 1"/><w:basedOn w:val="Normal"/><w:next w:val="Normal"/><w:qFormat/><w:pPr><w:keepNext/><w:spacing w:before="360" w:after="120"/><w:outlineLvl w:val="0"/></w:pPr><w:rPr><w:b/><w:bCs/><w:sz w:val="36"/><w:szCs w:val="36"/></w:rPr></w:style><w:style w:type="paragraph" w:styleId="Heading2"><w:name w:val="heading 2"/><w:basedOn w:val="Normal"/><w:next w:val="Normal"/><w:qFormat/><w:pPr><w:keepNext/><w:spacing w:before="240" w:after="120"/><w:outlineLvl w:val="1"/></w:pPr><w:rPr><w:b/><w:bCs/><w:sz w:val="30"/><w:szCs w:val="30"/></w:rPr></w:style><w:style w:type="paragraph" w:styleId="Heading3"><w:name w:val="heading 3"/><w:basedOn w:val="Normal"/><w:next w:val="Normal"/><w:qFormat/><w:pPr><w:keepNext/><w:spacing w:before="200" w:after="80"/><w:outlineLvl w:val="2"/></w:pPr><w:rPr><w:b/><w:bCs/><w:sz w:val="26"/><w:szCs w:val="26"/></w:rPr></w:style><w:style w:type="paragraph" w:styleId="Quote"><w:name w:val="Quote"/><w:basedOn w:val="Normal"/><w:qFormat/><w:pPr><w:ind w:left="720" w:right="720"/></w:pPr><w:rPr><w:i/><w:iCs/><w:color w:val="595959"/></w:rPr></w:style><w:style w:type="paragraph" w:styleId="ListParagraph"><w:name w:val="List Paragraph"/><w:basedOn w:val="Normal"/><w:qFormat/><w:pPr><w:ind w:left="720"/><w:contextualSpacing/></w:pPr></w:style></w:styles>"#;

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    fn ornek() -> Belge {
        let kia = Bicim { kalin: Some(true), italik: Some(true), alti: true, ..Default::default() };
        let mut karisik = Paragraf::yeni("düz kalın kırmızı 12pt yazı tipi üst");
        karisik.bicim_uygula(4..10, &|b| b.kalin = Some(true));
        karisik.bicim_uygula(11..20, &|b| {
            b.renk = Some(0xC00000);
            b.ustu = true;
            b.vurgu = Some(0);
        });
        karisik.bicim_uygula(21..25, &|b| b.punto = Some(24));
        karisik.bicim_uygula(26..35, &|b| b.yazi_tipi = Some("Liberation Serif".into()));
        karisik.bicim_uygula(36..40, &|b| b.dikey = Dikey::Ust);
        Belge::yeni(vec![
            Paragraf { stil: Stil::Baslik1, hiza: Hiza::Orta, ..Paragraf::yeni("Başlık & <özel>") },
            Paragraf { hiza: Hiza::IkiYana, ..Paragraf::bicimli("Kalın\tsekme\nsatır", kia) },
            Paragraf::default(),
            Paragraf { stil: Stil::Madde, ..Paragraf::yeni("madde") },
            Paragraf { stil: Stil::Alinti, hiza: Hiza::Sag, ..Paragraf::yeni("söz") },
            Paragraf { stil: Stil::Baslik3, ..Paragraf::yeni("  boşluklu  ") },
            karisik,
        ])
    }

    #[test]
    fn gidis_donus() {
        let belge = ornek();
        let mut tampon = Cursor::new(Vec::new());
        yaz(&belge, &mut tampon).unwrap();
        tampon.set_position(0);
        assert_eq!(oku(tampon).unwrap().gorunen(), belge.gorunen());
    }

    #[test]
    fn word_belgesi_okuma() {
        // Türkçe Word: stil kimlikleri yerelleştirilmiş, karışık biçimli satırlar,
        // köprü, silinmiş metin, tablo.
        let stiller = format!(
            r#"<w:styles xmlns:w="{W}">
              <w:style w:type="paragraph" w:styleId="Balk2"><w:name w:val="heading 2"/></w:style>
            </w:styles>"#
        );
        let govde = format!(
            r#"<w:document xmlns:w="{W}"><w:body>
              <w:p><w:pPr><w:pStyle w:val="Balk2"/></w:pPr><w:r><w:t>Bölüm</w:t></w:r></w:p>
              <w:p>
                <w:r><w:rPr><w:b/></w:rPr><w:t xml:space="preserve">yarı </w:t></w:r>
                <w:r><w:t>düz</w:t></w:r>
                <w:hyperlink><w:r><w:rPr><w:b/></w:rPr><w:t> bağ</w:t></w:r></w:hyperlink>
                <w:del><w:r><w:delText>silinen</w:delText></w:r></w:del>
              </w:p>
              <w:p><w:r><w:rPr><w:b/><w:i w:val="0"/></w:rPr><w:t>tam &amp; kalın</w:t></w:r></w:p>
              <w:tbl><w:tr><w:tc><w:p><w:r><w:t>hücre</w:t></w:r></w:p></w:tc></w:tr></w:tbl>
              <w:p><w:pPr><w:numPr><w:numId w:val="3"/></w:numPr><w:jc w:val="end"/></w:pPr><w:r><w:t>liste</w:t></w:r></w:p>
              <w:sectPr/>
            </w:body></w:document>"#
        );
        let b = oku_xml(&govde, &stiller).unwrap();
        let p = &b.paragraflar;
        assert_eq!(p.len(), 5);
        assert_eq!((p[0].metin.as_str(), p[0].stil), ("Bölüm", Stil::Baslik2));
        assert_eq!(p[1].metin, "yarı düz bağ");
        // Satır biçimleri ayrı dilimler.
        let k: Vec<_> = p[1].araliklar().map(|(r, b)| (&p[1].metin[r], b.kalin)).collect();
        assert_eq!(k, vec![("yarı ", Some(true)), ("düz", None), (" bağ", Some(true))]);
        assert_eq!(p[2].metin, "tam & kalın");
        assert_eq!((p[2].dilimler[0].bicim.kalin, p[2].dilimler[0].bicim.italik), (Some(true), Some(false)));
        assert_eq!(p[3].metin, "hücre");
        assert_eq!((p[4].stil, p[4].hiza), (Stil::Madde, Hiza::Sag));
    }

    #[test]
    fn docx_olmayan_dosya() {
        assert!(oku(Cursor::new(b"duz metin".to_vec())).is_err());
    }

    // ------------------------------------------------ korumalı kayıt

    const KOK: &str = r#"<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:wp="http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing" xmlns:w14="http://schemas.microsoft.com/office/word/2010/wordml">"#;

    fn paket(govde: &str, ekler: &[(&str, &str)]) -> Vec<u8> {
        let mut t = Cursor::new(Vec::new());
        {
            let mut z = zip::ZipWriter::new(&mut t);
            let mut parcalar: Vec<(&str, String)> = vec![
                ("[Content_Types].xml", ICERIK_TURLERI.replace(r#"<Override PartName="/word/numbering.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.numbering+xml"/>"#, "")),
                ("_rels/.rels", KOK_ILISKILER.into()),
                ("word/_rels/document.xml.rels", r#"<?xml version="1.0"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles" Target="styles.xml"/></Relationships>"#.into()),
                ("word/document.xml", format!(r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>{KOK}<w:body>{govde}</w:body></w:document>"#)),
            ];
            for (ad, icerik) in ekler {
                parcalar.push((ad, icerik.to_string()));
            }
            for (ad, icerik) in parcalar {
                z.start_file(ad, secenek()).unwrap();
                z.write_all(icerik.as_bytes()).unwrap();
            }
            z.finish().unwrap();
        }
        t.into_inner()
    }

    fn ac_bayt(b: Vec<u8>) -> Belge {
        oku(Cursor::new(b)).unwrap()
    }

    fn kaydet_bayt(b: &Belge) -> Vec<u8> {
        let mut t = Cursor::new(Vec::new());
        yaz(b, &mut t).unwrap();
        t.into_inner()
    }

    fn parca(b: &[u8], ad: &str) -> Option<Vec<u8>> {
        let mut z = zip::ZipArchive::new(Cursor::new(b)).unwrap();
        let mut d = z.by_name(ad).ok()?;
        let mut v = Vec::new();
        d.read_to_end(&mut v).unwrap();
        Some(v)
    }

    fn parca_metin(b: &[u8], ad: &str) -> String {
        String::from_utf8(parca(b, ad).unwrap()).unwrap()
    }

    /// Gövde çocukları (boşluksuz), karşılaştırma için.
    fn govde_ogeleri(xml: &str) -> Vec<String> {
        let d = Document::parse(xml).unwrap();
        let body = d.descendants().find(|n| w(n, "body")).unwrap();
        body.children().filter(|c| c.is_element()).map(|c| xml[c.range()].to_string()).collect()
    }

    const ZENGIN: &str = concat!(
        r#"<w:bookmarkStart w:id="9" w:name="govde"/>"#,
        r#"<w:p><w:pPr><w:spacing w:after="240"/><w:ind w:left="567"/></w:pPr><w:bookmarkStart w:id="0" w:name="_Toc1"/><w:r><w:rPr><w:rFonts w:ascii="Times New Roman" w:hAnsi="Times New Roman"/><w:color w:val="C00000"/><w:sz w:val="28"/></w:rPr><w:t>Kırmızı yazı</w:t></w:r><w:bookmarkEnd w:id="0"/></w:p>"#,
        r#"<w:tbl><w:tblPr><w:tblW w:w="0" w:type="auto"/></w:tblPr><w:tr><w:tc><w:p><w:r><w:t>A1</w:t></w:r></w:p></w:tc><w:tc><w:p><w:r><w:t>B1</w:t></w:r></w:p></w:tc></w:tr></w:tbl>"#,
        r#"<w:p><w:r><w:t xml:space="preserve">Bir </w:t></w:r><w:r><w:rPr><w:b/></w:rPr><w:t>kalın</w:t></w:r><w:r><w:t xml:space="preserve"> kelime</w:t></w:r></w:p>"#,
        r#"<w:p><w:r><w:t>Resim: </w:t></w:r><w:r><w:drawing><wp:inline><wp:extent cx="1" cy="1"/></wp:inline></w:drawing></w:r></w:p>"#,
        r#"<w:p><w:hyperlink r:id="rId5"><w:r><w:t>bağlantı</w:t></w:r></w:hyperlink></w:p>"#,
        r#"<w:p w14:paraId="1A2B3C4D"><w:r><w:t>Sade paragraf</w:t></w:r></w:p>"#,
        r#"<w:sectPr><w:pgSz w:w="11906" w:h="16838"/><w:headerReference w:type="default" r:id="rId7"/></w:sectPr>"#,
    );

    fn zengin_paket() -> Vec<u8> {
        paket(
            ZENGIN,
            &[
                ("word/styles.xml", r#"<w:styles xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:style w:type="paragraph" w:styleId="Balk1"><w:name w:val="heading 1"/></w:style></w:styles>"#),
                ("word/header1.xml", "<w:hdr/>"),
                ("word/media/image1.png", "\u{89}PNG ikili"),
            ],
        )
    }

    #[test]
    fn korumali_okuma_turleri() {
        let b = ac_bayt(zengin_paket());
        let t: Vec<_> = b.paragraflar.iter().map(|p| (p.tur, p.etiket.as_str(), p.metin.as_str())).collect();
        assert_eq!(
            t,
            vec![
                (Tur::Duz, "", "Kırmızı yazı"),
                (Tur::Blok, "Tablo · 1×2", "A1 · B1"),
                (Tur::Duz, "", "Bir kalın kelime"),
                (Tur::Kilitli, "resim", "Resim: "),
                (Tur::Kilitli, "köprü", "bağlantı"),
                (Tur::Duz, "", "Sade paragraf"),
            ]
        );
        assert!(b.korunan_ozeti().is_some());
    }

    #[test]
    fn degismeyen_belge_birebir_yazilir() {
        let ozgun = zengin_paket();
        let cikti = kaydet_bayt(&ac_bayt(ozgun.clone()));
        // Gövde öğeleri birebir aynı (görünmez yer imi dahil).
        assert_eq!(
            govde_ogeleri(&parca_metin(&cikti, "word/document.xml")),
            govde_ogeleri(&parca_metin(&ozgun, "word/document.xml"))
        );
        // Diğer parçalar bayt bayt aynı.
        for ad in ["word/styles.xml", "word/header1.xml", "word/media/image1.png", "[Content_Types].xml", "word/_rels/document.xml.rels"] {
            assert_eq!(parca(&cikti, ad), parca(&ozgun, ad), "{ad}");
        }
        // Kök öğe ve ad alanları korunur.
        assert!(parca_metin(&cikti, "word/document.xml").contains(r#"xmlns:w14="http://schemas.microsoft.com/office/word/2010/wordml""#));
    }

    #[test]
    fn duzenlenen_paragraf_ozelliklerini_korur() {
        let mut b = ac_bayt(zengin_paket());
        let p = &mut b.paragraflar[0];
        let bc = p.bicim_konumda(0);
        p.aralik_sil(0..p.metin.len());
        p.araya(0, "Kırmızı ve büyük", &bc);
        p.bicim_uygula(0..p.metin.len(), &|b| b.kalin = Some(true));
        b.paragraflar[5].hiza = Hiza::Orta;
        let cikti = kaydet_bayt(&b);
        let og = govde_ogeleri(&parca_metin(&cikti, "word/document.xml"));
        let p0 = &og[1];
        assert!(p0.contains("Kırmızı ve büyük"), "{p0}");
        assert!(p0.contains(r#"<w:spacing w:after="240"/><w:ind w:left="567"/>"#), "{p0}");
        // Şema sırası: rFonts, b, bCs, color, sz.
        assert!(p0.contains(r#"<w:rPr><w:rFonts w:ascii="Times New Roman" w:hAnsi="Times New Roman"/><w:b/><w:bCs/><w:color w:val="C00000"/><w:sz w:val="28"/></w:rPr>"#), "{p0}");
        // Yer imi korunur.
        assert!(p0.contains(r#"<w:bookmarkStart w:id="0" w:name="_Toc1"/>"#) && p0.contains(r#"<w:bookmarkEnd w:id="0"/>"#), "{p0}");
        assert!(og[6].contains(r#"<w:jc w:val="center"/>"#), "{}", og[6]);
        // Tablo, kilitli paragraflar ve bölüm özellikleri birebir.
        let ozgun = govde_ogeleri(&parca_metin(&zengin_paket(), "word/document.xml"));
        assert_eq!(og[0], ozgun[0]);
        assert_eq!(&og[2..6], &ozgun[2..6]);
        assert_eq!(og.last(), ozgun.last());
        assert_eq!(og.len(), ozgun.len());
    }

    #[test]
    fn bolunen_paragraf_yer_imini_tekrarlamaz() {
        let mut b = ac_bayt(zengin_paket());
        let (ilk, ikinci) = crate::belge::bol(&b.paragraflar[0], "Kırmızı".len());
        b.paragraflar.splice(0..1, [ilk, ikinci]);
        let xml = parca_metin(&kaydet_bayt(&b), "word/document.xml");
        assert_eq!(xml.matches(r#"w:name="_Toc1""#).count(), 1);
        assert_eq!(xml.matches("<w:sectPr").count(), 1);
        // İkinci yarı da özgün yazı tipini taşır.
        assert_eq!(xml.matches("Times New Roman").count(), 2 * 2);
        Document::parse(&xml).unwrap();
    }

    #[test]
    fn belgenin_stil_kimligi_kullanilir_eksik_stil_eklenir() {
        let mut b = ac_bayt(zengin_paket());
        b.paragraflar[5].stil = Stil::Baslik1;
        b.paragraflar[0].stil = Stil::Alinti;
        let cikti = kaydet_bayt(&b);
        let xml = parca_metin(&cikti, "word/document.xml");
        assert!(xml.contains(r#"<w:pStyle w:val="Balk1"/>"#));
        assert!(xml.contains(r#"<w:pStyle w:val="Quote"/>"#));
        let stiller = parca_metin(&cikti, "word/styles.xml");
        assert!(stiller.contains(r#"w:styleId="Quote""#));
        assert!(!stiller.contains(r#"w:styleId="Heading1""#));
        Document::parse(&stiller).unwrap();
        // Yeniden açınca stiller doğru çözülür.
        let b2 = ac_bayt(cikti);
        assert_eq!((b2.paragraflar[5].stil, b2.paragraflar[0].stil), (Stil::Baslik1, Stil::Alinti));
    }

    #[test]
    fn madde_icin_numaralandirma_eklenir() {
        // numbering.xml yok: parça, içerik türü ve ilişki eklenir.
        let mut b = ac_bayt(zengin_paket());
        b.paragraflar[5].stil = Stil::Madde;
        let cikti = kaydet_bayt(&b);
        assert!(parca_metin(&cikti, "word/numbering.xml").contains(r#"w:numId="1""#));
        assert!(parca_metin(&cikti, "[Content_Types].xml").contains("/word/numbering.xml"));
        assert!(parca_metin(&cikti, "word/_rels/document.xml.rels").contains(r#"Target="numbering.xml""#));
        assert_eq!(ac_bayt(cikti).paragraflar[5].stil, Stil::Madde);

        // Var olan numbering.xml: yeni kimlikler, soyut tanım w:num'lardan önce.
        let num = r#"<w:numbering xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:abstractNum w:abstractNumId="4"/><w:num w:numId="7"><w:abstractNumId w:val="4"/></w:num></w:numbering>"#;
        let mut b = ac_bayt(paket(r#"<w:p><w:r><w:t>x</w:t></w:r></w:p>"#, &[("word/numbering.xml", num)]));
        b.paragraflar[0].stil = Stil::Madde;
        let cikti = kaydet_bayt(&b);
        let n = parca_metin(&cikti, "word/numbering.xml");
        Document::parse(&n).unwrap();
        let soyut = n.find(r#"w:abstractNumId="5""#).unwrap();
        let ilk_num = n.find("<w:num ").unwrap();
        assert!(soyut < ilk_num, "{n}");
        assert!(n.contains(r#"<w:num xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main" w:numId="8"><w:abstractNumId w:val="5"/></w:num></w:numbering>"#), "{n}");
        assert!(parca_metin(&cikti, "word/document.xml").contains(r#"<w:numId w:val="8"/>"#));
    }

    #[test]
    fn kalem_izi_gidis_donus() {
        use crate::cizim::Cizgi;
        let iz = Cizgi { noktalar: vec![(0, 0), (95250, 47625)], renk: 0x1565C0, kalinlik: 33337, fosforlu: false };
        let mut p = Paragraf::yeni("izli paragraf");
        p.murekkep.push(Rc::new(iz.clone()));
        let b = Belge::yeni(vec![p, Paragraf::yeni("izsiz")]);
        let geri = ac_bayt(kaydet_bayt(&b));
        assert_eq!(geri.paragraflar[0].tur, Tur::Duz);
        assert_eq!(geri.paragraflar[0].metin, "izli paragraf");
        assert_eq!(geri.paragraflar[0].murekkep.iter().map(|c| (**c).clone()).collect::<Vec<_>>(), vec![iz]);
        assert!(geri.paragraflar[1].murekkep.is_empty());
        // Değişmeden yeniden kaydedilince iz birebir kalır.
        let ikinci = ac_bayt(kaydet_bayt(&geri));
        assert_eq!(ikinci.gorunen(), geri.gorunen());
    }

    #[test]
    fn karisik_bicimli_paragraf_duzenlenir() {
        let mut b = ac_bayt(zengin_paket());
        let p = &mut b.paragraflar[2];
        assert_eq!(p.tur, Tur::Duz);
        let son = p.metin.len();
        p.araya(son, "!", &p.bicim_konumda(son));
        let og = govde_ogeleri(&parca_metin(&kaydet_bayt(&b), "word/document.xml"));
        // Kelimenin kalınlığı yalnız kendisinde kalır.
        assert!(og[3].contains(r#"<w:r><w:rPr><w:b/></w:rPr><w:t xml:space="preserve">kalın</w:t></w:r>"#), "{}", og[3]);
        assert!(og[3].contains(r#"<w:r><w:t xml:space="preserve"> kelime!</w:t></w:r>"#), "{}", og[3]);
        assert_eq!(og[3].matches("<w:b/>").count(), 1, "{}", og[3]);

        // Başlık stilinin satırdaki açık kalınlığı (model başlıkta kalını ayrıca tutmaz) korunur.
        let mut b = ac_bayt(paket(r#"<w:p><w:pPr><w:pStyle w:val="Heading1"/></w:pPr><w:r><w:rPr><w:b/></w:rPr><w:t>Başlık</w:t></w:r></w:p>"#, &[]));
        b.paragraflar[0].metin.push('!');
        let xml = parca_metin(&kaydet_bayt(&b), "word/document.xml");
        assert!(xml.contains("<w:b/>") && xml.contains("Başlık!"), "{xml}");
    }

    // 1×1 PNG
    const PNG: &[u8] = &[
        0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0x00, 0x00, 0x00, 0x0d, 0x49, 0x48, 0x44, 0x52, 0x00, 0x00, 0x00,
        0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00, 0x00, 0x1f, 0x15, 0xc4, 0x89, 0x00, 0x00, 0x00, 0x0d, 0x49,
        0x44, 0x41, 0x54, 0x78, 0x9c, 0x63, 0xf8, 0xcf, 0xc0, 0xf0, 0x1f, 0x00, 0x05, 0x00, 0x01, 0xff, 0x89, 0x99, 0x3d,
        0x1d, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45, 0x4e, 0x44, 0xae, 0x42, 0x60, 0x82,
    ];

    fn yeni_resim(kimlik: &str) -> Paragraf {
        let r = Resim {
            veri: PNG.to_vec(),
            en: 200.0,
            boy: 100.0,
            kimlik: kimlik.into(),
            yeni: Some(crate::belge::YeniResim { ad: format!("{kimlik}.png"), icerik_turu: "image/png".into() }),
        };
        Paragraf::yeni_blok(BlokTuru::Resim, resim_xml(kimlik, 7, "a.png", 200.0, 100.0), Some(Rc::new(r)))
    }

    fn eklenen_bloklar_dogrula(cikti: &[u8]) {
        let b = ac_bayt(cikti.to_vec());
        let bloklar: Vec<_> = b.paragraflar.iter().filter(|p| p.blok != BlokTuru::Genel).map(|p| p.blok).collect();
        assert_eq!(bloklar, [BlokTuru::Resim, BlokTuru::SayfaSonu, BlokTuru::Cizgi]);
        let r = b.paragraflar.iter().find_map(|p| p.resim.clone()).unwrap();
        assert_eq!((r.veri.as_slice(), r.en.round(), r.boy.round()), (PNG, 200.0, 100.0));
        assert!(parca_metin(cikti, "[Content_Types].xml").to_lowercase().contains(r#"extension="png""#));
        assert_eq!(parca_metin(cikti, "[Content_Types].xml").to_lowercase().matches(r#"extension="png""#).count(), 1);
    }

    #[test]
    fn resim_sayfa_sonu_cizgi_yeni_belgede() {
        let mut b = Belge::yeni(vec![Paragraf::yeni("Önce")]);
        b.paragraflar.push(yeni_resim("rIdYzt1"));
        b.paragraflar.push(Paragraf::yeni_blok(BlokTuru::SayfaSonu, sayfa_sonu_xml(), None));
        b.paragraflar.push(Paragraf::yeni_blok(BlokTuru::Cizgi, cizgi_xml(), None));
        b.paragraflar.push(Paragraf::yeni("Sonra"));
        let cikti = kaydet_bayt(&b);
        assert_eq!(parca(&cikti, "word/media/rIdYzt1.png").as_deref(), Some(PNG));
        eklenen_bloklar_dogrula(&cikti);
    }

    #[test]
    fn resim_sayfa_sonu_cizgi_korumali_belgede() {
        let mut b = ac_bayt(zengin_paket());
        let n = b.paragraflar.len();
        b.paragraflar.insert(1, yeni_resim("rIdYzt2"));
        b.paragraflar.insert(2, Paragraf::yeni_blok(BlokTuru::SayfaSonu, sayfa_sonu_xml(), None));
        b.paragraflar.insert(3, Paragraf::yeni_blok(BlokTuru::Cizgi, cizgi_xml(), None));
        let cikti = kaydet_bayt(&b);
        assert!(parca_metin(&cikti, "word/_rels/document.xml.rels").contains(r#"Id="rIdYzt2""#));
        eklenen_bloklar_dogrula(&cikti);
        // Yeniden kaydedince resim bir daha eklenmez, belge aynı kalır.
        let b2 = ac_bayt(cikti.clone());
        assert_eq!(b2.paragraflar.len(), n + 3);
        let cikti2 = kaydet_bayt(&b2);
        assert_eq!(parca_metin(&cikti2, "word/document.xml"), parca_metin(&cikti, "word/document.xml"));
        assert_eq!(parca_metin(&cikti2, "word/_rels/document.xml.rels"), parca_metin(&cikti, "word/_rels/document.xml.rels"));
    }

    fn nesneler() -> Vec<Paragraf> {
        use crate::nesne::{Cizim, Grafik, GrafikTuru};
        let mut g = Grafik::ornek(GrafikTuru::Pasta);
        g.kimlik = "rIdYztG1".into();
        g.yeni = Some("yazit-grafik-1.xml".into());
        let nesneler = vec![
            Nesne::Cizim(Cizim::sekil(8, 0x4472C4, 1)),
            Nesne::Cizim(Cizim::kutu(1, "Kutudaki yazı".into())),
            Nesne::Cizim(Cizim::sanat(3, "Başlık".into())),
            Nesne::Grafik(g),
            Nesne::Denklem("x=(-b±√(b^2-4ac))/(2a)".into()),
            Nesne::Onay { isaretli: true, etiket: "Okudum".into() },
            Nesne::Liste { kutu: false, etiket: "Sınıf".into(), secenekler: vec!["9-A".into(), "9-B".into()], secili: "9-B".into() },
            Nesne::Liste { kutu: true, etiket: "Ders".into(), secenekler: vec!["Fizik".into()], secili: "Kimya".into() },
        ];
        nesneler
            .into_iter()
            .enumerate()
            .map(|(k, n)| {
                let ham = n.xml(100 + k as u32);
                Paragraf::nesne_blogu(n, ham)
            })
            .collect()
    }

    fn nesneleri_dogrula(cikti: &[u8]) {
        let b = ac_bayt(cikti.to_vec());
        let okunan: Vec<Nesne> = b.paragraflar.iter().filter_map(|p| p.nesne.as_deref().cloned()).collect();
        let beklenen: Vec<Nesne> = nesneler().iter().filter_map(|p| p.nesne.as_deref().cloned()).collect();
        assert_eq!(okunan.len(), beklenen.len());
        for (o, b) in okunan.iter().zip(&beklenen) {
            match (o, b) {
                // Grafiğin ilişki kimliği okunurken parçadan gelir.
                (Nesne::Grafik(o), Nesne::Grafik(b)) => {
                    assert_eq!((o.tur, &o.baslik, &o.etiketler, &o.degerler), (b.tur, &b.baslik, &b.etiketler, &b.degerler));
                }
                _ => assert_eq!(o, b),
            }
        }
        // Büyük harf
        let p = b.paragraflar.iter().find(|p| p.buyuk != 0).expect("büyük harf okunmadı");
        assert_eq!((p.harf.as_str(), p.metin.as_str(), p.buyuk), ("B", "ir varmış bir yokmuş.", 1));
        // Üst/alt bilgi
        assert_eq!(b.ust.metin, "Fizik dersi");
        assert_eq!(b.alt.numara, Some(Hiza::Orta));
        let tur = parca_metin(cikti, "[Content_Types].xml");
        assert!(tur.contains("drawingml.chart+xml"));
        assert!(tur.contains("wordprocessingml.header+xml") && tur.contains("wordprocessingml.footer+xml"));
    }

    fn ekle_hepsi(b: &mut Belge, yer: usize) {
        let mut p = Paragraf::yeni("ir varmış bir yokmuş.");
        p.harf = "B".into();
        p.buyuk = 1;
        b.paragraflar.insert(yer, p);
        for (k, n) in nesneler().into_iter().enumerate() {
            b.paragraflar.insert(yer + 1 + k, n);
        }
        b.ust = Bilgi { metin: "Fizik dersi".into(), hiza: Hiza::Sag, degisti: true, ..Default::default() };
        b.alt = Bilgi { numara: Some(Hiza::Orta), bicim: 2, degisti: true, ..Default::default() };
    }

    #[test]
    fn nesneler_buyuk_harf_bilgiler_yeni_belgede() {
        let mut b = Belge::yeni(vec![Paragraf::yeni("Önce"), Paragraf::yeni("Sonra")]);
        ekle_hepsi(&mut b, 1);
        let cikti = kaydet_bayt(&b);
        nesneleri_dogrula(&cikti);
        assert!(parca(&cikti, "word/charts/yazit-grafik-1.xml").is_some());
    }

    #[test]
    fn nesneler_buyuk_harf_bilgiler_korumali_belgede() {
        let mut b = ac_bayt(zengin_paket());
        ekle_hepsi(&mut b, 1);
        let cikti = kaydet_bayt(&b);
        nesneleri_dogrula(&cikti);
        // Yeniden kaydedince grafik/üst bilgi bir daha eklenmez, belge aynı kalır.
        let b2 = ac_bayt(cikti.clone());
        let cikti2 = kaydet_bayt(&b2);
        assert_eq!(parca_metin(&cikti2, "word/document.xml"), parca_metin(&cikti, "word/document.xml"));
        assert_eq!(parca_metin(&cikti2, "word/_rels/document.xml.rels"), parca_metin(&cikti, "word/_rels/document.xml.rels"));
        assert_eq!(parca_metin(&cikti2, "[Content_Types].xml"), parca_metin(&cikti, "[Content_Types].xml"));
    }

    #[test]
    fn birlestirilen_paragrafin_yer_imleri_kalir() {
        let mut b = ac_bayt(zengin_paket());
        // Sade paragrafı (5) ilk paragrafla birleştiriyormuş gibi: yer imli ilk paragraf silinir.
        let (p, _) = crate::belge::birlestir(&b.paragraflar[5], &b.paragraflar[0]);
        b.paragraflar[5] = p;
        b.paragraflar.remove(0);
        let xml = parca_metin(&kaydet_bayt(&b), "word/document.xml");
        assert_eq!(xml.matches(r#"w:name="_Toc1""#).count(), 1);
        assert_eq!(xml.matches(r#"w:name="govde""#).count(), 1);
        Document::parse(&xml).unwrap();
    }

    /// Gerçek belgelerle: `YAZIT_DOCX=a.docx:b.docx cargo test gercek -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn gercek_belgeler() {
        let yollar = std::env::var("YAZIT_DOCX").unwrap_or_default();
        for yol in yollar.split(':').filter(|y| !y.is_empty()) {
            let ozgun = std::fs::read(yol).unwrap();
            let b = ac_bayt(ozgun.clone());
            let turler = |t| b.paragraflar.iter().filter(|p| p.tur == t).count();
            println!("{yol}: {} öğe, {} düz, {} kilitli, {} blok", b.paragraflar.len(), turler(Tur::Duz), turler(Tur::Kilitli), turler(Tur::Blok));
            for p in b.paragraflar.iter().filter(|p| p.tur != Tur::Duz).take(8) {
                println!("   {:?} [{}] {}", p.tur, p.etiket, p.metin.chars().take(50).collect::<String>());
            }
            // Değiştirmeden kaydet: gövde ve parçalar aynı.
            let cikti = kaydet_bayt(&b);
            assert_eq!(govde_ogeleri(&parca_metin(&cikti, "word/document.xml")), govde_ogeleri(&parca_metin(&ozgun, "word/document.xml")), "{yol}");
            let mut z = zip::ZipArchive::new(Cursor::new(&ozgun)).unwrap();
            let adlar: Vec<String> = z.file_names().map(String::from).collect();
            for ad in adlar.iter().filter(|a| *a != "word/document.xml" && !a.ends_with('/')) {
                let mut v = Vec::new();
                z.by_name(ad).unwrap().read_to_end(&mut v).unwrap();
                assert_eq!(parca(&cikti, ad).as_deref(), Some(v.as_slice()), "{yol}: {ad}");
            }
            // Her düz paragrafı değiştir, başlık + madde ver: geçerli XML, yeniden açılır.
            let mut b2 = b.clone();
            for (i, p) in b2.paragraflar.iter_mut().enumerate().filter(|(_, p)| p.tur == Tur::Duz) {
                p.metin.push_str(" (düzenlendi)");
                p.duzelt();
                if i % 3 == 0 { p.stil = Stil::Madde; } else if i % 3 == 1 { p.stil = Stil::Baslik2; }
                if !p.stil.baslik_mi() {
                    let n = p.metin.len();
                    p.bicim_uygula(0..n / 2, &|b| b.kalin = Some(b.kalin != Some(true)));
                }
            }
            let cikti2 = kaydet_bayt(&b2);
            for ad in ["word/document.xml", "word/styles.xml", "word/numbering.xml", "[Content_Types].xml", "word/_rels/document.xml.rels"] {
                if let Some(v) = parca(&cikti2, ad) {
                    Document::parse(std::str::from_utf8(&v).unwrap()).unwrap_or_else(|e| panic!("{yol}: {ad}: {e}"));
                }
            }
            let b3 = ac_bayt(cikti2);
            assert_eq!(b3.gorunen(), b2.gorunen(), "{yol}");
            std::fs::write(format!("/tmp/claude-1000/-home-os5-Dev-bacakos/8b0f204f-b7ac-44bc-89ec-0dc65f7b2537/scratchpad/duzenlenmis-{}.docx", b.paragraflar.len()), kaydet_bayt(&b2)).unwrap();
        }
    }
}
