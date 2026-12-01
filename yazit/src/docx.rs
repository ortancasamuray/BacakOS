//! DOCX (Office Open XML, WordprocessingML) okuma ve yazma.
//!
//! Okuma: `word/document.xml` içindeki paragraflar (tablo hücreleri ve içerik
//! denetimleri dahil, sırayla), `word/styles.xml` ile stil adları. Satır
//! (run) biçimleri paragraf düzeyine indirgenir: bütün satırlar kalınsa
//! paragraf kalındır.
//!
//! Yazma: Word, LibreOffice ve Yazıt'ın açtığı en küçük geçerli paket.

use std::collections::HashMap;
use std::io::{Read, Seek, Write};

use roxmltree::{Document, Node};

use crate::belge::{Belge, Hiza, Paragraf, Stil};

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

pub fn oku<R: Read + Seek>(okuyucu: R) -> Result<Belge, Hata> {
    let mut zip = zip::ZipArchive::new(okuyucu)?;
    let govde = zip_metin(&mut zip, "word/document.xml")?
        .ok_or(Hata::Bicim("Bu bir Word belgesi değil (word/document.xml yok)"))?;
    let stiller = zip_metin(&mut zip, "word/styles.xml")?.unwrap_or_default();
    oku_xml(&govde, &stiller)
}

fn zip_metin<R: Read + Seek>(zip: &mut zip::ZipArchive<R>, ad: &str) -> Result<Option<String>, Hata> {
    let mut dosya = match zip.by_name(ad) {
        Ok(d) => d,
        Err(zip::result::ZipError::FileNotFound) => return Ok(None),
        Err(e) => return Err(e.into()),
    };
    // Sıkıştırma bombasına karşı üst sınır.
    let mut s = String::new();
    (&mut dosya).take(256 << 20).read_to_string(&mut s)?;
    Ok(Some(s))
}

pub fn oku_xml(govde: &str, stiller: &str) -> Result<Belge, Hata> {
    let stil_adlari = stil_adlari(stiller)?;
    let doc = Document::parse(govde)?;
    let body = doc
        .descendants()
        .find(|n| w(n, "body"))
        .ok_or(Hata::Bicim("Belge gövdesi (w:body) yok"))?;
    let mut paragraflar = Vec::new();
    blok_topla(body, &stil_adlari, &mut paragraflar);
    Ok(Belge::yeni(paragraflar))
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

/// Gövde, tablo hücresi ve içerik denetimi içindeki paragrafları sırayla toplar.
fn blok_topla(n: Node, adlar: &HashMap<String, String>, cikti: &mut Vec<Paragraf>) {
    for c in n.children().filter(|c| c.is_element()) {
        if w(&c, "p") {
            cikti.push(paragraf_oku(c, adlar));
        } else if w(&c, "tbl") || w(&c, "tr") || w(&c, "tc") || w(&c, "sdt") || w(&c, "sdtContent")
            || w(&c, "customXml") || w(&c, "ins") || w(&c, "smartTag")
        {
            blok_topla(c, adlar, cikti);
        }
    }
}

fn acik_mi(n: Option<Node>) -> Option<bool> {
    let n = n?;
    Some(!matches!(w_attr(&n, "val"), Some("0" | "false" | "off" | "none")))
}

fn paragraf_oku(p: Node, adlar: &HashMap<String, String>) -> Paragraf {
    let mut par = Paragraf::default();
    if let Some(ppr) = cocuk(p, "pPr") {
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

    let (mut hepsi_kalin, mut hepsi_italik, mut hepsi_alti, mut metinli) = (true, true, true, false);
    let mut metin = String::new();
    satirlari_gez(p, &mut |r| {
        let onceki = metin.len();
        for c in r.children().filter(|c| c.is_element()) {
            match c.tag_name().name() {
                "t" if w(&c, "t") => metin.push_str(c.text().unwrap_or("")),
                "tab" if w(&c, "tab") => metin.push('\t'),
                "br" | "cr" if w(&c, "br") || w(&c, "cr") => metin.push('\n'),
                "noBreakHyphen" => metin.push('\u{2011}'),
                "softHyphen" => metin.push('\u{ad}'),
                _ => {}
            }
        }
        if metin[onceki..].trim().is_empty() {
            return;
        }
        metinli = true;
        let rpr = cocuk(r, "rPr");
        let ozellik = |ad| rpr.and_then(|n| acik_mi(cocuk(n, ad))).unwrap_or(false);
        hepsi_kalin &= ozellik("b");
        hepsi_italik &= ozellik("i");
        hepsi_alti &= ozellik("u");
    });
    par.metin = metin;
    if metinli {
        // Başlık ve alıntı stilleri kendi kalın/italik görünümünü taşır.
        par.kalin = hepsi_kalin && !par.stil.baslik_mi();
        par.italik = hepsi_italik && par.stil != Stil::Alinti;
        par.alti_cizili = hepsi_alti;
    }
    par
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
        {
            satirlari_gez(c, f);
        }
    }
}

// ---------------------------------------------------------------- yazma

pub fn yaz<W: Write + Seek>(belge: &Belge, yazici: W) -> Result<(), Hata> {
    let mut zip = zip::ZipWriter::new(yazici);
    let secenek = zip::write::FileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    let dosyalar: [(&str, String); 6] = [
        ("[Content_Types].xml", ICERIK_TURLERI.into()),
        ("_rels/.rels", KOK_ILISKILER.into()),
        ("word/_rels/document.xml.rels", BELGE_ILISKILER.into()),
        ("word/styles.xml", STILLER.into()),
        ("word/numbering.xml", NUMARALAR.into()),
        ("word/document.xml", govde_xml(belge)),
    ];
    for (ad, icerik) in dosyalar {
        zip.start_file(ad, secenek)?;
        zip.write_all(icerik.as_bytes())?;
    }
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

pub fn govde_xml(belge: &Belge) -> String {
    let mut x = String::with_capacity(1024 + belge.paragraflar.len() * 128);
    x.push_str(r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>"#);
    x.push_str(r#"<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body>"#);
    for p in &belge.paragraflar {
        x.push_str("<w:p><w:pPr>");
        let stil_id = match p.stil {
            Stil::Normal => None,
            Stil::Baslik1 => Some("Heading1"),
            Stil::Baslik2 => Some("Heading2"),
            Stil::Baslik3 => Some("Heading3"),
            Stil::Alinti => Some("Quote"),
            Stil::Madde => Some("ListParagraph"),
        };
        if let Some(id) = stil_id {
            x.push_str(&format!(r#"<w:pStyle w:val="{id}"/>"#));
        }
        if p.stil == Stil::Madde {
            x.push_str(r#"<w:numPr><w:ilvl w:val="0"/><w:numId w:val="1"/></w:numPr>"#);
        }
        match p.hiza {
            Hiza::Sol => {}
            Hiza::Orta => x.push_str(r#"<w:jc w:val="center"/>"#),
            Hiza::Sag => x.push_str(r#"<w:jc w:val="right"/>"#),
            Hiza::IkiYana => x.push_str(r#"<w:jc w:val="both"/>"#),
        }
        x.push_str("</w:pPr>");
        if !p.metin.is_empty() {
            x.push_str("<w:r>");
            if p.kalin || p.italik || p.alti_cizili {
                x.push_str("<w:rPr>");
                if p.kalin {
                    x.push_str("<w:b/><w:bCs/>");
                }
                if p.italik {
                    x.push_str("<w:i/><w:iCs/>");
                }
                if p.alti_cizili {
                    x.push_str(r#"<w:u w:val="single"/>"#);
                }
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
            for c in p.metin.chars() {
                match c {
                    '\t' => {
                        bosalt(&mut parca, &mut x);
                        x.push_str("<w:tab/>");
                    }
                    '\n' => {
                        bosalt(&mut parca, &mut x);
                        x.push_str("<w:br/>");
                    }
                    '\r' => {}
                    c => parca.push(c),
                }
            }
            bosalt(&mut parca, &mut x);
            x.push_str("</w:r>");
        }
        x.push_str("</w:p>");
    }
    // A4, 2,5 cm kenar boşlukları.
    x.push_str(r#"<w:sectPr><w:pgSz w:w="11906" w:h="16838"/><w:pgMar w:top="1417" w:right="1417" w:bottom="1417" w:left="1417" w:header="708" w:footer="708" w:gutter="0"/></w:sectPr>"#);
    x.push_str("</w:body></w:document>");
    x
}

const ICERIK_TURLERI: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/><Override PartName="/word/styles.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.styles+xml"/><Override PartName="/word/numbering.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.numbering+xml"/></Types>"#;

const KOK_ILISKILER: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/></Relationships>"#;

const BELGE_ILISKILER: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles" Target="styles.xml"/><Relationship Id="rId2" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/numbering" Target="numbering.xml"/></Relationships>"#;

const STILLER: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:styles xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:docDefaults><w:rPrDefault><w:rPr><w:rFonts w:ascii="Noto Sans" w:hAnsi="Noto Sans" w:eastAsia="Noto Sans" w:cs="Noto Sans"/><w:sz w:val="22"/><w:szCs w:val="22"/><w:lang w:val="tr-TR"/></w:rPr></w:rPrDefault><w:pPrDefault><w:pPr><w:spacing w:after="120" w:line="276" w:lineRule="auto"/></w:pPr></w:pPrDefault></w:docDefaults><w:style w:type="paragraph" w:default="1" w:styleId="Normal"><w:name w:val="Normal"/><w:qFormat/></w:style><w:style w:type="paragraph" w:styleId="Heading1"><w:name w:val="heading 1"/><w:basedOn w:val="Normal"/><w:next w:val="Normal"/><w:qFormat/><w:pPr><w:keepNext/><w:spacing w:before="360" w:after="120"/><w:outlineLvl w:val="0"/></w:pPr><w:rPr><w:b/><w:bCs/><w:sz w:val="36"/><w:szCs w:val="36"/></w:rPr></w:style><w:style w:type="paragraph" w:styleId="Heading2"><w:name w:val="heading 2"/><w:basedOn w:val="Normal"/><w:next w:val="Normal"/><w:qFormat/><w:pPr><w:keepNext/><w:spacing w:before="240" w:after="120"/><w:outlineLvl w:val="1"/></w:pPr><w:rPr><w:b/><w:bCs/><w:sz w:val="30"/><w:szCs w:val="30"/></w:rPr></w:style><w:style w:type="paragraph" w:styleId="Heading3"><w:name w:val="heading 3"/><w:basedOn w:val="Normal"/><w:next w:val="Normal"/><w:qFormat/><w:pPr><w:keepNext/><w:spacing w:before="200" w:after="80"/><w:outlineLvl w:val="2"/></w:pPr><w:rPr><w:b/><w:bCs/><w:sz w:val="26"/><w:szCs w:val="26"/></w:rPr></w:style><w:style w:type="paragraph" w:styleId="Quote"><w:name w:val="Quote"/><w:basedOn w:val="Normal"/><w:qFormat/><w:pPr><w:ind w:left="720" w:right="720"/></w:pPr><w:rPr><w:i/><w:iCs/><w:color w:val="595959"/></w:rPr></w:style><w:style w:type="paragraph" w:styleId="ListParagraph"><w:name w:val="List Paragraph"/><w:basedOn w:val="Normal"/><w:qFormat/><w:pPr><w:ind w:left="720"/><w:contextualSpacing/></w:pPr></w:style></w:styles>"#;

const NUMARALAR: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:numbering xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:abstractNum w:abstractNumId="0"><w:multiLevelType w:val="singleLevel"/><w:lvl w:ilvl="0"><w:start w:val="1"/><w:numFmt w:val="bullet"/><w:lvlText w:val="•"/><w:lvlJc w:val="left"/><w:pPr><w:ind w:left="720" w:hanging="360"/></w:pPr></w:lvl></w:abstractNum><w:num w:numId="1"><w:abstractNumId w:val="0"/></w:num></w:numbering>"#;

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    fn ornek() -> Belge {
        Belge::yeni(vec![
            Paragraf { metin: "Başlık & <özel>".into(), stil: Stil::Baslik1, hiza: Hiza::Orta, ..Default::default() },
            Paragraf { metin: "Kalın\tsekme\nsatır".into(), kalin: true, italik: true, alti_cizili: true, hiza: Hiza::IkiYana, ..Default::default() },
            Paragraf::default(),
            Paragraf { metin: "madde".into(), stil: Stil::Madde, ..Default::default() },
            Paragraf { metin: "söz".into(), stil: Stil::Alinti, hiza: Hiza::Sag, ..Default::default() },
            Paragraf { metin: "  boşluklu  ".into(), stil: Stil::Baslik3, ..Default::default() },
        ])
    }

    #[test]
    fn gidis_donus() {
        let belge = ornek();
        let mut tampon = Cursor::new(Vec::new());
        yaz(&belge, &mut tampon).unwrap();
        tampon.set_position(0);
        assert_eq!(oku(tampon).unwrap(), belge);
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
        assert!(!p[1].kalin);
        assert_eq!(p[2].metin, "tam & kalın");
        assert!(p[2].kalin && !p[2].italik);
        assert_eq!(p[3].metin, "hücre");
        assert_eq!((p[4].stil, p[4].hiza), (Stil::Madde, Hiza::Sag));
    }

    #[test]
    fn docx_olmayan_dosya() {
        assert!(oku(Cursor::new(b"duz metin".to_vec())).is_err());
    }
}
