//! Excel çalışma kitabı (.xlsx, Office Open XML SpreadsheetML) okuma ve yazma.

use std::collections::HashMap;
use std::io::{Cursor, Read, Seek, Write};
use std::rc::Rc;

use roxmltree::{Document, Node};

use super::formul;
use super::gorunus;
use super::model::{Adres, Aralik, Deger, Dikey, Hata, Hucre, Icerik, Kenar, Kenarlar, Kitap, Sayfa, Stil, Yatay, SATIR_BOYU, SUTUN_ENI};

const ANA: &str = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";
const R: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";

pub type Sonuc<T> = Result<T, String>;

/// Okurken kaybolanların özeti (ör. çözülemeyen formüller).
#[derive(Default, Debug)]
pub struct Okuma {
    pub kitap: Kitap,
    pub uyarilar: Vec<String>,
}

fn parca(zip: &mut zip::ZipArchive<Cursor<&[u8]>>, ad: &str) -> Option<String> {
    let ad = ad.trim_start_matches('/');
    let mut f = zip.by_name(ad).ok()?;
    let mut s = String::new();
    f.read_to_string(&mut s).ok()?;
    Some(s)
}

fn ana<'a>(n: Node<'a, 'a>, ad: &str) -> Option<Node<'a, 'a>> {
    n.children().find(|c| c.is_element() && c.tag_name().name() == ad)
}

fn hepsi<'a>(n: Node<'a, 'a>, ad: &'a str) -> impl Iterator<Item = Node<'a, 'a>> + 'a {
    n.children().filter(move |c| c.is_element() && c.tag_name().name() == ad)
}

/// Excel sütun eni (karakter) → piksel ve tersi (Calibri 11, rakam eni 7 px).
pub fn en_piksel(w: f64) -> f32 {
    if w <= 0.0 {
        0.0
    } else {
        (w * 7.0 + 5.0).round() as f32
    }
}

pub fn piksel_en(px: f32) -> f64 {
    if px <= 0.0 {
        0.0
    } else {
        (((px as f64 - 5.0) / 7.0 * 256.0).round() / 256.0).max(0.0)
    }
}

const TEMA: [u32; 12] = [0xFFFFFF, 0x000000, 0xE7E6E6, 0x44546A, 0x4472C4, 0xED7D31, 0xA5A5A5, 0xFFC000, 0x5B9BD5, 0x70AD47, 0x0563C1, 0x954F72];

const ESKI_PALET: [u32; 56] = [
    0x000000, 0xFFFFFF, 0xFF0000, 0x00FF00, 0x0000FF, 0xFFFF00, 0xFF00FF, 0x00FFFF, 0x800000, 0x008000, 0x000080, 0x808000, 0x800080, 0x008080, 0xC0C0C0, 0x808080,
    0x9999FF, 0x993366, 0xFFFFCC, 0xCCFFFF, 0x660066, 0xFF8080, 0x0066CC, 0xCCCCFF, 0x000080, 0xFF00FF, 0xFFFF00, 0x00FFFF, 0x800080, 0x800000, 0x008080, 0x0000FF,
    0x00CCFF, 0xCCFFFF, 0xCCFFCC, 0xFFFF99, 0x99CCFF, 0xFF99CC, 0xCC99FF, 0xFFCC99, 0x3366FF, 0x33CCCC, 0x99CC00, 0xFFCC00, 0xFF9900, 0xFF6600, 0x666699, 0x969696,
    0x003366, 0x339966, 0x003300, 0x333300, 0x993300, 0x993366, 0x333399, 0x333333,
];

/// <color rgb|theme|indexed tint> → RGB.
fn renk(n: Node, tema: &[u32]) -> Option<u32> {
    let temel = if let Some(rgb) = n.attribute("rgb") {
        let h = rgb.trim_start_matches('#');
        let h = if h.len() == 8 { &h[2..] } else { h };
        u32::from_str_radix(h, 16).ok()?
    } else if let Some(t) = n.attribute("theme") {
        *tema.get(t.parse::<usize>().ok()?)?
    } else {
        let i = n.attribute("indexed")?;
        let i: usize = i.parse().ok()?;
        match i {
            0..=7 => ESKI_PALET[i],
            8..=63 => ESKI_PALET[i - 8],
            _ => return None, // sistem renkleri: varsayılan
        }
    };
    let tint: f64 = n.attribute("tint").and_then(|t| t.parse().ok()).unwrap_or(0.0);
    if tint == 0.0 {
        return Some(temel);
    }
    let kanal = |k: u32| -> u32 {
        let c = ((temel >> k) & 0xFF) as f64;
        let y = if tint < 0.0 { c * (1.0 + tint) } else { c + (255.0 - c) * tint };
        (y.round().clamp(0.0, 255.0) as u32) << k
    };
    Some(kanal(16) | kanal(8) | kanal(0))
}

fn tema_oku(zip: &mut zip::ZipArchive<Cursor<&[u8]>>) -> Vec<u32> {
    let Some(x) = parca(zip, "xl/theme/theme1.xml") else { return TEMA.to_vec() };
    let Ok(d) = Document::parse(&x) else { return TEMA.to_vec() };
    let Some(sema) = d.descendants().find(|n| n.tag_name().name() == "clrScheme") else { return TEMA.to_vec() };
    let renk_al = |ad: &str| -> Option<u32> {
        let n = ana(sema, ad)?;
        let c = n.children().find(|c| c.is_element())?;
        let v = c.attribute("val").or_else(|| c.attribute("lastClr"))?;
        u32::from_str_radix(v, 16).ok()
    };
    // Excel sırası: lt1, dk1, lt2, dk2, accent1..6, hlink, folHlink.
    let adlar = ["lt1", "dk1", "lt2", "dk2", "accent1", "accent2", "accent3", "accent4", "accent5", "accent6", "hlink", "folHlink"];
    adlar.iter().enumerate().map(|(i, a)| renk_al(a).unwrap_or(TEMA[i])).collect()
}

fn kenar_oku(n: Option<Node>, tema: &[u32]) -> Option<Kenar> {
    let n = n?;
    let tur = n.attribute("style")?;
    let kalinlik = match tur {
        "thick" | "double" => 3,
        "medium" | "mediumDashed" | "mediumDashDot" | "mediumDashDotDot" | "slantDashDot" => 2,
        "none" => return None,
        _ => 1,
    };
    Some(Kenar { kalinlik, renk: ana(n, "color").and_then(|c| renk(c, tema)).unwrap_or(0) })
}

/// styles.xml → cellXfs sırasıyla biçemler.
fn stiller_oku(x: &str, tema: &[u32]) -> Vec<Stil> {
    let Ok(d) = Document::parse(x) else { return vec![Stil::default()] };
    let kok = d.root_element();
    let mut bicimler: HashMap<u32, String> = HashMap::new();
    if let Some(nf) = ana(kok, "numFmts") {
        for n in hepsi(nf, "numFmt") {
            if let (Some(i), Some(k)) = (n.attribute("numFmtId").and_then(|i| i.parse().ok()), n.attribute("formatCode")) {
                bicimler.insert(i, k.to_string());
            }
        }
    }
    struct Yazi {
        kalin: bool,
        italik: bool,
        alti: bool,
        ustu: bool,
        boyut: u16,
        aile: Option<Rc<str>>,
        renk: Option<u32>,
    }
    let yazilar: Vec<Yazi> = ana(kok, "fonts")
        .map(|f| {
            hepsi(f, "font")
                .map(|n| {
                    let var = |ad: &str| ana(n, ad).is_some_and(|e| e.attribute("val").is_none_or(|v| v != "0" && v != "false" && v != "none"));
                    Yazi {
                        kalin: var("b"),
                        italik: var("i"),
                        alti: var("u"),
                        ustu: var("strike"),
                        boyut: ana(n, "sz").and_then(|e| e.attribute("val")).and_then(|v| v.parse::<f64>().ok()).map_or(110, |v| (v * 10.0).round() as u16),
                        aile: ana(n, "name").and_then(|e| e.attribute("val")).map(Rc::from),
                        renk: ana(n, "color").and_then(|c| renk(c, tema)).filter(|&r| r != 0),
                    }
                })
                .collect()
        })
        .unwrap_or_default();
    let dolgular: Vec<Option<u32>> = ana(kok, "fills")
        .map(|f| {
            hepsi(f, "fill")
                .map(|n| {
                    let p = ana(n, "patternFill")?;
                    if p.attribute("patternType").is_none_or(|t| t == "none") {
                        return None;
                    }
                    ana(p, "fgColor").and_then(|c| renk(c, tema)).or_else(|| ana(p, "bgColor").and_then(|c| renk(c, tema)))
                })
                .collect()
        })
        .unwrap_or_default();
    let kenarlar: Vec<Kenarlar> = ana(kok, "borders")
        .map(|f| {
            hepsi(f, "border")
                .map(|n| Kenarlar {
                    sol: kenar_oku(ana(n, "left").or_else(|| ana(n, "start")), tema),
                    sag: kenar_oku(ana(n, "right").or_else(|| ana(n, "end")), tema),
                    ust: kenar_oku(ana(n, "top"), tema),
                    alt: kenar_oku(ana(n, "bottom"), tema),
                })
                .collect()
        })
        .unwrap_or_default();
    let mut v = Vec::new();
    if let Some(xfs) = ana(kok, "cellXfs") {
        for xf in hepsi(xfs, "xf") {
            let sayi = |ad: &str| xf.attribute(ad).and_then(|v| v.parse::<usize>().ok()).unwrap_or(0);
            let mut s = Stil::default();
            let nf = sayi("numFmtId") as u32;
            s.sayi = Rc::from(bicimler.get(&nf).map(String::as_str).or_else(|| gorunus::yerlesik(nf)).unwrap_or(""));
            if let Some(y) = yazilar.get(sayi("fontId")) {
                s.kalin = y.kalin;
                s.italik = y.italik;
                s.alti = y.alti;
                s.ustu = y.ustu;
                s.boyut = y.boyut;
                s.aile = y.aile.clone().filter(|a| &**a != "Calibri");
                s.renk = y.renk;
            }
            s.dolgu = dolgular.get(sayi("fillId")).copied().flatten();
            s.kenar = kenarlar.get(sayi("borderId")).copied().unwrap_or_default();
            if let Some(h) = ana(xf, "alignment") {
                s.yatay = match h.attribute("horizontal") {
                    Some("left") => Yatay::Sol,
                    Some("center") => Yatay::Orta,
                    Some("centerContinuous") => Yatay::Iki,
                    Some("right") => Yatay::Sag,
                    _ => Yatay::Genel,
                };
                s.dikey = match h.attribute("vertical") {
                    Some("center") => Dikey::Orta,
                    Some("top") => Dikey::Ust,
                    _ => Dikey::Alt,
                };
                s.kaydir = h.attribute("wrapText").is_some_and(|v| v == "1" || v == "true");
            }
            v.push(s);
        }
    }
    if v.is_empty() {
        v.push(Stil::default());
    }
    v
}

fn paylasilan_oku(x: &str) -> Vec<Rc<str>> {
    let Ok(d) = Document::parse(x) else { return Vec::new() };
    hepsi(d.root_element(), "si")
        .map(|si| {
            let mut s = String::new();
            for t in si.descendants().filter(|n| n.tag_name().name() == "t") {
                // Fonetik okunuş (rPh) metne katılmaz.
                if t.ancestors().any(|a| a.tag_name().name() == "rPh") {
                    continue;
                }
                s.push_str(t.text().unwrap_or(""));
            }
            Rc::from(s.as_str())
        })
        .collect()
}

pub fn oku(bayt: &[u8]) -> Sonuc<Okuma> {
    let mut zip = zip::ZipArchive::new(Cursor::new(bayt)).map_err(|e| format!("XLSX paketi okunamadı: {e}"))?;
    let calisma = parca(&mut zip, "xl/workbook.xml").ok_or("xl/workbook.xml yok; bu bir Excel çalışma kitabı değil")?;
    let iliski = parca(&mut zip, "xl/_rels/workbook.xml.rels").unwrap_or_default();
    let tema = tema_oku(&mut zip);
    let stiller = parca(&mut zip, "xl/styles.xml").map(|x| stiller_oku(&x, &tema)).unwrap_or_else(|| vec![Stil::default()]);
    let paylasilan = parca(&mut zip, "xl/sharedStrings.xml").map(|x| paylasilan_oku(&x)).unwrap_or_default();

    let hedefler: HashMap<String, String> = Document::parse(&iliski)
        .map(|d| {
            d.root_element()
                .children()
                .filter(|n| n.is_element())
                .filter_map(|n| {
                    let h = n.attribute("Target")?;
                    let h = if let Some(m) = h.strip_prefix('/') { m.to_string() } else { format!("xl/{h}") };
                    Some((n.attribute("Id")?.to_string(), h))
                })
                .collect()
        })
        .unwrap_or_default();
    let d = Document::parse(&calisma).map_err(|e| format!("workbook.xml bozuk: {e}"))?;
    let mut sayfalar_bilgi = Vec::new();
    if let Some(s) = ana(d.root_element(), "sheets") {
        for n in hepsi(s, "sheet") {
            let ad = n.attribute("name").unwrap_or("Sayfa").to_string();
            let id = n.attribute((R, "id")).or_else(|| n.attributes().find(|a| a.name() == "id").map(|a| a.value())).unwrap_or("");
            if let Some(h) = hedefler.get(id) {
                sayfalar_bilgi.push((ad, h.clone()));
            }
        }
    }
    let etkin = ana(d.root_element(), "bookViews")
        .and_then(|b| ana(b, "workbookView"))
        .and_then(|w| w.attribute("activeTab"))
        .and_then(|t| t.parse::<usize>().ok())
        .unwrap_or(0);
    let tarih1904 = ana(d.root_element(), "workbookPr").and_then(|w| w.attribute("date1904")).is_some_and(|v| v == "1" || v == "true");

    let mut kitap = Kitap::yeni();
    kitap.sayfalar.clear();
    let stil_sira: Vec<u32> = stiller.into_iter().map(|s| kitap.stil_ekle(s)).collect();
    let mut uyarilar = Vec::new();
    let sayfa_adlari: Vec<String> = sayfalar_bilgi.iter().map(|(a, _)| a.clone()).collect();
    for (ad, yol) in sayfalar_bilgi {
        let Some(x) = parca(&mut zip, &yol) else { continue };
        let sayfa = sayfa_oku(&x, &ad, &paylasilan, &stil_sira, tarih1904, &mut uyarilar)?;
        kitap.sayfalar.push(sayfa);
    }
    let _ = sayfa_adlari;
    if kitap.sayfalar.is_empty() {
        kitap.sayfalar.push(Sayfa::yeni("Sayfa1"));
    }
    kitap.etkin = etkin.min(kitap.sayfalar.len() - 1);
    kitap.yeniden_hesapla();
    Ok(Okuma { kitap, uyarilar })
}

fn sayfa_oku(x: &str, ad: &str, paylasilan: &[Rc<str>], stil_sira: &[u32], tarih1904: bool, uyarilar: &mut Vec<String>) -> Sonuc<Sayfa> {
    let d = Document::parse_with_options(x, roxmltree::ParsingOptions { allow_dtd: false, nodes_limit: u32::MAX, ..Default::default() }).map_err(|e| format!("{ad} sayfası bozuk: {e}"))?;
    let kok = d.root_element();
    let mut s = Sayfa::yeni(ad);
    let varsayilan_en = ana(kok, "sheetFormatPr")
        .and_then(|f| f.attribute("defaultColWidth").and_then(|w| w.parse::<f64>().ok()).map(en_piksel).or_else(|| f.attribute("baseColWidth").and_then(|w| w.parse::<f64>().ok()).map(|b| en_piksel(b + 0.71))))
        .unwrap_or(SUTUN_ENI);
    let varsayilan_boy = ana(kok, "sheetFormatPr").and_then(|f| f.attribute("defaultRowHeight")).and_then(|h| h.parse::<f32>().ok()).map_or(SATIR_BOYU, |pt| (pt * 96.0 / 72.0).round());
    if let Some(cols) = ana(kok, "cols") {
        for c in hepsi(cols, "col") {
            let min: u32 = c.attribute("min").and_then(|v| v.parse().ok()).unwrap_or(1);
            let max: u32 = c.attribute("max").and_then(|v| v.parse().ok()).unwrap_or(min).min(16384);
            let gizli = c.attribute("hidden").is_some_and(|v| v == "1" || v == "true");
            let en = if gizli { 0.0 } else { c.attribute("width").and_then(|w| w.parse::<f64>().ok()).map_or(varsayilan_en, en_piksel) };
            if (en - SUTUN_ENI).abs() > 0.5 && max - min < 2000 {
                for k in min..=max {
                    s.sutun_en.insert(k - 1, en);
                }
            }
        }
    }
    // Varsayılandan farklı varsayılan en: kullanılan sütunlara uygula.
    let farkli_varsayilan = (varsayilan_en - SUTUN_ENI).abs() > 0.5;
    let mut paylasik: HashMap<String, (Adres, Rc<formul::Ifade>)> = HashMap::new();
    let mut cozulemeyen = 0;
    if let Some(veri) = ana(kok, "sheetData") {
        let mut sonraki_satir = 0u32;
        for row in hepsi(veri, "row") {
            let r: u32 = row.attribute("r").and_then(|v| v.parse::<u32>().ok()).map_or(sonraki_satir, |v| v - 1);
            sonraki_satir = r + 1;
            let gizli = row.attribute("hidden").is_some_and(|v| v == "1" || v == "true");
            if gizli {
                s.satir_boy.insert(r, 0.0);
            } else if let Some(ht) = row.attribute("ht").and_then(|h| h.parse::<f32>().ok()) {
                let px = (ht * 96.0 / 72.0).round();
                if (px - SATIR_BOYU).abs() > 0.5 {
                    s.satir_boy.insert(r, px);
                }
            } else if (varsayilan_boy - SATIR_BOYU).abs() > 0.5 {
                s.satir_boy.insert(r, varsayilan_boy);
            }
            let satir_stili: Option<u32> = row.attribute("s").filter(|_| row.attribute("customFormat").is_some_and(|v| v == "1")).and_then(|v| v.parse::<usize>().ok()).and_then(|i| stil_sira.get(i).copied());
            let _ = satir_stili;
            let mut sonraki_sutun = 0u32;
            for c in hepsi(row, "c") {
                let a = c.attribute("r").and_then(Adres::coz).unwrap_or(Adres::yeni(r, sonraki_sutun));
                sonraki_sutun = a.sutun + 1;
                let stil = c.attribute("s").and_then(|v| v.parse::<usize>().ok()).and_then(|i| stil_sira.get(i).copied()).unwrap_or(0);
                let tur = c.attribute("t").unwrap_or("n");
                let v = ana(c, "v").and_then(|v| v.text()).unwrap_or("");
                let deger = match tur {
                    "s" => v.parse::<usize>().ok().and_then(|i| paylasilan.get(i)).map_or(Icerik::Bos, |m| Icerik::Metin(m.clone())),
                    "inlineStr" => Icerik::Metin(Rc::from(ana(c, "is").map(|is| is.descendants().filter(|n| n.tag_name().name() == "t").filter_map(|t| t.text()).collect::<String>()).unwrap_or_default().as_str())),
                    "str" => Icerik::Metin(Rc::from(v)),
                    "b" => Icerik::Mantik(v == "1" || v == "true"),
                    "e" => Icerik::Hata(Hata::coz(v).unwrap_or(Hata::Deger)),
                    "d" => {
                        let tarih = chrono::NaiveDateTime::parse_from_str(v, "%Y-%m-%dT%H:%M:%S").ok().or_else(|| chrono::NaiveDate::parse_from_str(&v[..v.len().min(10)], "%Y-%m-%d").ok().and_then(|t| t.and_hms_opt(0, 0, 0)));
                        tarih.map_or(Icerik::Bos, |t| Icerik::Sayi(gorunus::tarih_sira(t.date()) + chrono::Timelike::num_seconds_from_midnight(&t) as f64 / 86400.0))
                    }
                    _ => v.parse::<f64>().map_or(Icerik::Bos, |n| Icerik::Sayi(if tarih1904 && !v.is_empty() && stil != 0 { n + 1462.0 } else { n })),
                };
                let mut icerik = deger.clone();
                if let Some(f) = ana(c, "f") {
                    let metin = f.text().unwrap_or("");
                    let ifade = if f.attribute("t") == Some("shared") {
                        let si = f.attribute("si").unwrap_or("").to_string();
                        if !metin.is_empty() {
                            match formul::coz(metin, false) {
                                Ok(e) => {
                                    let e = Rc::new(e);
                                    paylasik.insert(si, (a, e.clone()));
                                    Some(e)
                                }
                                Err(_) => None,
                            }
                        } else {
                            paylasik.get(&si).map(|(kok, e)| Rc::new(formul::kaydir(e, a.satir as i64 - kok.satir as i64, a.sutun as i64 - kok.sutun as i64)))
                        }
                    } else if metin.is_empty() {
                        None
                    } else {
                        formul::coz(metin, false).ok().map(Rc::new)
                    };
                    match ifade {
                        Some(e) => icerik = Icerik::Formul(e),
                        None if !metin.is_empty() || f.attribute("t") == Some("shared") => cozulemeyen += 1,
                        None => {}
                    }
                }
                if !matches!(icerik, Icerik::Bos) || stil != 0 {
                    s.hucreler.insert(a, Hucre { icerik, stil });
                }
            }
        }
    }
    if farkli_varsayilan {
        if let Some(k) = s.kullanilan() {
            for c in 0..=k.sutun.min(200) {
                s.sutun_en.entry(c).or_insert(varsayilan_en);
            }
        }
    }
    if cozulemeyen > 0 {
        uyarilar.push(format!("{ad}: {cozulemeyen} formül çözülemedi, son hesaplanan değeri kaldı"));
    }
    if let Some(m) = ana(kok, "mergeCells") {
        for mc in hepsi(m, "mergeCell") {
            if let Some(a) = mc.attribute("ref").and_then(Aralik::coz) {
                if !a.tek_mi() {
                    s.birlesik.push(a);
                }
            }
        }
    }
    if let Some(pane) = ana(kok, "sheetViews").and_then(|v| ana(v, "sheetView")).and_then(|v| ana(v, "pane")) {
        if pane.attribute("state").is_some_and(|st| st == "frozen" || st == "frozenSplit") {
            let x = pane.attribute("xSplit").and_then(|v| v.parse::<f64>().ok()).unwrap_or(0.0) as u32;
            let y = pane.attribute("ySplit").and_then(|v| v.parse::<f64>().ok()).unwrap_or(0.0) as u32;
            s.donuk = (y, x);
        }
    }
    s.degisti();
    Ok(s)
}

// ------------------------------------------------------------------ yazma

pub fn xml_kac(s: &str) -> String {
    let mut o = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => o.push_str("&amp;"),
            '<' => o.push_str("&lt;"),
            '>' => o.push_str("&gt;"),
            '"' => o.push_str("&quot;"),
            '\t' | '\n' | '\r' => o.push(c),
            c if (c as u32) < 0x20 || c == '\u{FFFE}' || c == '\u{FFFF}' => {}
            c => o.push(c),
        }
    }
    o
}

fn rgb(r: u32) -> String {
    format!("FF{:06X}", r & 0xFFFFFF)
}

struct StilYazici {
    yazilar: Vec<String>,
    dolgular: Vec<String>,
    kenarlar: Vec<String>,
    bicimler: Vec<(u32, String)>,
    xf: Vec<String>,
}

fn kenar_xml(ad: &str, k: Option<Kenar>) -> String {
    match k {
        None => format!("<{ad}/>"),
        Some(k) => format!(
            "<{ad} style=\"{}\"><color rgb=\"{}\"/></{ad}>",
            match k.kalinlik {
                3 => "thick",
                2 => "medium",
                _ => "thin",
            },
            rgb(k.renk)
        ),
    }
}

fn stiller_yaz(k: &Kitap) -> String {
    let mut y = StilYazici {
        yazilar: Vec::new(),
        dolgular: vec!["<fill><patternFill patternType=\"none\"/></fill>".into(), "<fill><patternFill patternType=\"gray125\"/></fill>".into()],
        kenarlar: Vec::new(),
        bicimler: Vec::new(),
        xf: Vec::new(),
    };
    fn sira(v: &mut Vec<String>, s: String) -> usize {
        match v.iter().position(|x| *x == s) {
            Some(i) => i,
            None => {
                v.push(s);
                v.len() - 1
            }
        }
    }
    for s in &k.stiller {
        let mut f = String::from("<font>");
        if s.kalin {
            f.push_str("<b/>");
        }
        if s.italik {
            f.push_str("<i/>");
        }
        if s.ustu {
            f.push_str("<strike/>");
        }
        if s.alti {
            f.push_str("<u/>");
        }
        f.push_str(&format!("<sz val=\"{}\"/>", formul::sayi_yaz(s.boyut as f64 / 10.0, false)));
        match s.renk {
            Some(r) => f.push_str(&format!("<color rgb=\"{}\"/>", rgb(r))),
            None => f.push_str("<color theme=\"1\"/>"),
        }
        f.push_str(&format!("<name val=\"{}\"/><family val=\"2\"/>", xml_kac(s.aile.as_deref().unwrap_or("Calibri"))));
        if s.aile.is_none() {
            f.push_str("<scheme val=\"minor\"/>");
        }
        f.push_str("</font>");
        let fi = sira(&mut y.yazilar, f);
        let di = match s.dolgu {
            None => 0,
            Some(r) => sira(&mut y.dolgular, format!("<fill><patternFill patternType=\"solid\"><fgColor rgb=\"{}\"/><bgColor indexed=\"64\"/></patternFill></fill>", rgb(r))),
        };
        let kn = format!(
            "<border>{}{}{}{}<diagonal/></border>",
            kenar_xml("left", s.kenar.sol),
            kenar_xml("right", s.kenar.sag),
            kenar_xml("top", s.kenar.ust),
            kenar_xml("bottom", s.kenar.alt)
        );
        let ki = sira(&mut y.kenarlar, kn);
        let nf = if s.sayi.is_empty() {
            0
        } else if let Some(id) = (0..50).find(|&i| gorunus::yerlesik(i) == Some(&*s.sayi) && i != 14 && i != 22) {
            id
        } else if let Some((id, _)) = y.bicimler.iter().find(|(_, k)| **k == *s.sayi) {
            *id
        } else {
            let id = 164 + y.bicimler.len() as u32;
            y.bicimler.push((id, s.sayi.to_string()));
            id
        };
        let mut xf = format!("<xf numFmtId=\"{nf}\" fontId=\"{fi}\" fillId=\"{di}\" borderId=\"{ki}\" xfId=\"0\"");
        if nf != 0 {
            xf.push_str(" applyNumberFormat=\"1\"");
        }
        if fi != 0 {
            xf.push_str(" applyFont=\"1\"");
        }
        if di != 0 {
            xf.push_str(" applyFill=\"1\"");
        }
        if ki != 0 {
            xf.push_str(" applyBorder=\"1\"");
        }
        let yatay = match s.yatay {
            Yatay::Genel => None,
            Yatay::Sol => Some("left"),
            Yatay::Orta => Some("center"),
            Yatay::Sag => Some("right"),
            Yatay::Iki => Some("centerContinuous"),
        };
        let dikey = match s.dikey {
            Dikey::Alt => None,
            Dikey::Orta => Some("center"),
            Dikey::Ust => Some("top"),
        };
        if yatay.is_some() || dikey.is_some() || s.kaydir {
            xf.push_str(" applyAlignment=\"1\"><alignment");
            if let Some(h) = yatay {
                xf.push_str(&format!(" horizontal=\"{h}\""));
            }
            if let Some(v) = dikey {
                xf.push_str(&format!(" vertical=\"{v}\""));
            }
            if s.kaydir {
                xf.push_str(" wrapText=\"1\"");
            }
            xf.push_str("/></xf>");
        } else {
            xf.push_str("/>");
        }
        y.xf.push(xf);
    }
    let mut o = format!("<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<styleSheet xmlns=\"{ANA}\">");
    if !y.bicimler.is_empty() {
        o.push_str(&format!("<numFmts count=\"{}\">", y.bicimler.len()));
        for (id, k) in &y.bicimler {
            o.push_str(&format!("<numFmt numFmtId=\"{id}\" formatCode=\"{}\"/>", xml_kac(k)));
        }
        o.push_str("</numFmts>");
    }
    o.push_str(&format!("<fonts count=\"{}\">{}</fonts>", y.yazilar.len(), y.yazilar.concat()));
    o.push_str(&format!("<fills count=\"{}\">{}</fills>", y.dolgular.len(), y.dolgular.concat()));
    o.push_str(&format!("<borders count=\"{}\">{}</borders>", y.kenarlar.len(), y.kenarlar.concat()));
    o.push_str("<cellStyleXfs count=\"1\"><xf numFmtId=\"0\" fontId=\"0\" fillId=\"0\" borderId=\"0\"/></cellStyleXfs>");
    o.push_str(&format!("<cellXfs count=\"{}\">{}</cellXfs>", y.xf.len(), y.xf.concat()));
    o.push_str("<cellStyles count=\"1\"><cellStyle name=\"Normal\" xfId=\"0\" builtinId=\"0\"/></cellStyles>");
    o.push_str("<dxfs count=\"0\"/><tableStyles count=\"0\" defaultTableStyle=\"TableStyleMedium2\" defaultPivotStyle=\"PivotStyleLight16\"/></styleSheet>");
    o
}

fn sayfa_yaz(k: &Kitap, si: usize, paylasilan: &mut Vec<String>, sozluk: &mut HashMap<String, usize>) -> String {
    let s = &k.sayfalar[si];
    let mut o = format!("<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<worksheet xmlns=\"{ANA}\" xmlns:r=\"{R}\">");
    let alan = match s.kullanilan() {
        Some(a) => format!("A1:{}", a.a1()),
        None => "A1".into(),
    };
    o.push_str(&format!("<dimension ref=\"{alan}\"/>"));
    o.push_str("<sheetViews><sheetView workbookViewId=\"0\"");
    if si == k.etkin {
        o.push_str(" tabSelected=\"1\"");
    }
    let (dy, dx) = s.donuk;
    if dy > 0 || dx > 0 {
        let sol_ust = Adres::yeni(dy, dx).a1();
        let bolme = match (dx > 0, dy > 0) {
            (true, true) => "bottomRight",
            (true, false) => "topRight",
            _ => "bottomLeft",
        };
        o.push_str("><pane");
        if dx > 0 {
            o.push_str(&format!(" xSplit=\"{dx}\""));
        }
        if dy > 0 {
            o.push_str(&format!(" ySplit=\"{dy}\""));
        }
        o.push_str(&format!(" topLeftCell=\"{sol_ust}\" activePane=\"{bolme}\" state=\"frozen\"/><selection pane=\"{bolme}\"/></sheetView></sheetViews>"));
    } else {
        o.push_str("/></sheetViews>");
    }
    o.push_str("<sheetFormatPr defaultRowHeight=\"15\"/>");
    if !s.sutun_en.is_empty() {
        o.push_str("<cols>");
        for (&c, &en) in &s.sutun_en {
            if en <= 0.0 {
                o.push_str(&format!("<col min=\"{0}\" max=\"{0}\" width=\"0\" hidden=\"1\" customWidth=\"1\"/>", c + 1));
            } else {
                o.push_str(&format!("<col min=\"{0}\" max=\"{0}\" width=\"{1}\" customWidth=\"1\"/>", c + 1, formul::sayi_yaz(piksel_en(en), false)));
            }
        }
        o.push_str("</cols>");
    }
    o.push_str("<sheetData>");
    let mut adresler: Vec<&Adres> = s.hucreler.keys().collect();
    adresler.sort();
    let mut satirlar: Vec<u32> = adresler.iter().map(|a| a.satir).chain(s.satir_boy.keys().copied()).collect();
    satirlar.sort_unstable();
    satirlar.dedup();
    let mut i = 0;
    for r in satirlar {
        o.push_str(&format!("<row r=\"{}\"", r + 1));
        if let Some(&boy) = s.satir_boy.get(&r) {
            if boy <= 0.0 {
                o.push_str(" hidden=\"1\"");
            } else {
                o.push_str(&format!(" ht=\"{}\" customHeight=\"1\"", formul::sayi_yaz((boy as f64 * 72.0 / 96.0 * 100.0).round() / 100.0, false)));
            }
        }
        o.push('>');
        while i < adresler.len() && adresler[i].satir == r {
            let a = *adresler[i];
            i += 1;
            let h = &s.hucreler[&a];
            let ref_ = a.a1();
            let st = if h.stil != 0 { format!(" s=\"{}\"", h.stil) } else { String::new() };
            match &h.icerik {
                Icerik::Bos => o.push_str(&format!("<c r=\"{ref_}\"{st}/>")),
                Icerik::Sayi(n) => o.push_str(&format!("<c r=\"{ref_}\"{st}><v>{}</v></c>", sayi_dosya(*n))),
                Icerik::Metin(m) => {
                    let m = m.to_string();
                    let idx = *sozluk.entry(m.clone()).or_insert_with(|| {
                        paylasilan.push(m);
                        paylasilan.len() - 1
                    });
                    o.push_str(&format!("<c r=\"{ref_}\"{st} t=\"s\"><v>{idx}</v></c>"));
                }
                Icerik::Mantik(b) => o.push_str(&format!("<c r=\"{ref_}\"{st} t=\"b\"><v>{}</v></c>", u8::from(*b))),
                Icerik::Hata(e) => o.push_str(&format!("<c r=\"{ref_}\"{st} t=\"e\"><v>{}</v></c>", e.en())),
                Icerik::Formul(e) => {
                    let f = xml_kac(&formul::yaz(e, false));
                    match k.deger(si, a) {
                        Deger::Sayi(n) => o.push_str(&format!("<c r=\"{ref_}\"{st}><f>{f}</f><v>{}</v></c>", sayi_dosya(n))),
                        Deger::Metin(m) => o.push_str(&format!("<c r=\"{ref_}\"{st} t=\"str\"><f>{f}</f><v>{}</v></c>", xml_kac(&m))),
                        Deger::Mantik(b) => o.push_str(&format!("<c r=\"{ref_}\"{st} t=\"b\"><f>{f}</f><v>{}</v></c>", u8::from(b))),
                        Deger::Hata(h) => o.push_str(&format!("<c r=\"{ref_}\"{st} t=\"e\"><f>{f}</f><v>{}</v></c>", h.en())),
                        Deger::Bos => o.push_str(&format!("<c r=\"{ref_}\"{st}><f>{f}</f></c>")),
                    }
                }
            }
        }
        o.push_str("</row>");
    }
    o.push_str("</sheetData>");
    if !s.birlesik.is_empty() {
        o.push_str(&format!("<mergeCells count=\"{}\">", s.birlesik.len()));
        for b in &s.birlesik {
            o.push_str(&format!("<mergeCell ref=\"{}\"/>", b.a1()));
        }
        o.push_str("</mergeCells>");
    }
    o.push_str("<pageMargins left=\"0.7\" right=\"0.7\" top=\"0.75\" bottom=\"0.75\" header=\"0.3\" footer=\"0.3\"/></worksheet>");
    o
}

fn sayi_dosya(n: f64) -> String {
    if n.fract() == 0.0 && n.abs() < 1e15 {
        format!("{}", n as i64)
    } else {
        format!("{n}")
    }
}

pub fn yaz<Y: Write + Seek>(k: &Kitap, yazici: Y) -> Sonuc<()> {
    let hata = |e: &dyn std::fmt::Display| format!("XLSX yazılamadı: {e}");
    let mut zip = zip::ZipWriter::new(yazici);
    let secenek = zip::write::FileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    let mut parcalar: Vec<(String, String)> = Vec::new();
    let mut paylasilan = Vec::new();
    let mut sozluk = HashMap::new();
    for i in 0..k.sayfalar.len() {
        parcalar.push((format!("xl/worksheets/sheet{}.xml", i + 1), sayfa_yaz(k, i, &mut paylasilan, &mut sozluk)));
    }
    let mut ss = format!("<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<sst xmlns=\"{ANA}\" count=\"{0}\" uniqueCount=\"{0}\">", paylasilan.len());
    for m in &paylasilan {
        let bosluk = if m.starts_with(' ') || m.ends_with(' ') || m.contains('\n') { " xml:space=\"preserve\"" } else { "" };
        ss.push_str(&format!("<si><t{bosluk}>{}</t></si>", xml_kac(m)));
    }
    ss.push_str("</sst>");
    parcalar.push(("xl/sharedStrings.xml".into(), ss));
    parcalar.push(("xl/styles.xml".into(), stiller_yaz(k)));

    let mut cw = format!("<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<workbook xmlns=\"{ANA}\" xmlns:r=\"{R}\"><workbookPr/><bookViews><workbookView activeTab=\"{}\"/></bookViews><sheets>", k.etkin);
    let mut rels = String::from("<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">");
    let mut tur = String::from(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\"><Default Extension=\"rels\" ContentType=\"application/vnd.openxmlformats-package.relationships+xml\"/><Default Extension=\"xml\" ContentType=\"application/xml\"/><Override PartName=\"/xl/workbook.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml\"/><Override PartName=\"/xl/styles.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.spreadsheetml.styles+xml\"/><Override PartName=\"/xl/sharedStrings.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.spreadsheetml.sharedStrings+xml\"/><Override PartName=\"/docProps/core.xml\" ContentType=\"application/vnd.openxmlformats-package.core-properties+xml\"/><Override PartName=\"/docProps/app.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.extended-properties+xml\"/>",
    );
    for (i, s) in k.sayfalar.iter().enumerate() {
        cw.push_str(&format!("<sheet name=\"{}\" sheetId=\"{}\" r:id=\"rId{}\"/>", xml_kac(&s.ad), i + 1, i + 1));
        rels.push_str(&format!(
            "<Relationship Id=\"rId{}\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet\" Target=\"worksheets/sheet{}.xml\"/>",
            i + 1,
            i + 1
        ));
        tur.push_str(&format!("<Override PartName=\"/xl/worksheets/sheet{}.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml\"/>", i + 1));
    }
    let n = k.sayfalar.len();
    cw.push_str("</sheets><calcPr calcId=\"191029\" fullCalcOnLoad=\"1\"/></workbook>");
    rels.push_str(&format!(
        "<Relationship Id=\"rId{}\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles\" Target=\"styles.xml\"/><Relationship Id=\"rId{}\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/sharedStrings\" Target=\"sharedStrings.xml\"/></Relationships>",
        n + 1,
        n + 2
    ));
    tur.push_str("</Types>");
    let simdi = chrono::Utc::now().format("%Y-%m-%dT%H:%M:%SZ");
    let cekirdek = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<cp:coreProperties xmlns:cp=\"http://schemas.openxmlformats.org/package/2006/metadata/core-properties\" xmlns:dc=\"http://purl.org/dc/elements/1.1/\" xmlns:dcterms=\"http://purl.org/dc/terms/\" xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\"><dc:creator>Yazıt</dc:creator><dcterms:created xsi:type=\"dcterms:W3CDTF\">{simdi}</dcterms:created><dcterms:modified xsi:type=\"dcterms:W3CDTF\">{simdi}</dcterms:modified></cp:coreProperties>"
    );
    let uygulama = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<Properties xmlns=\"http://schemas.openxmlformats.org/officeDocument/2006/extended-properties\"><Application>Yazıt</Application></Properties>".to_string();
    let kok_rels = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\"><Relationship Id=\"rId1\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument\" Target=\"xl/workbook.xml\"/><Relationship Id=\"rId2\" Type=\"http://schemas.openxmlformats.org/package/2006/relationships/metadata/core-properties\" Target=\"docProps/core.xml\"/><Relationship Id=\"rId3\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/extended-properties\" Target=\"docProps/app.xml\"/></Relationships>".to_string();
    let mut hepsi: Vec<(String, String)> = vec![
        ("[Content_Types].xml".into(), tur),
        ("_rels/.rels".into(), kok_rels),
        ("docProps/core.xml".into(), cekirdek),
        ("docProps/app.xml".into(), uygulama),
        ("xl/workbook.xml".into(), cw),
        ("xl/_rels/workbook.xml.rels".into(), rels),
    ];
    hepsi.extend(parcalar);
    for (ad, icerik) in hepsi {
        zip.start_file(ad, secenek).map_err(|e| hata(&e))?;
        zip.write_all(icerik.as_bytes()).map_err(|e| hata(&e))?;
    }
    zip.finish().map_err(|e| hata(&e))?;
    Ok(())
}

#[cfg(test)]
mod testler {
    use super::*;

    #[test]
    fn gidis_donus() {
        let mut k = Kitap::yeni();
        k.sayfalar.push(Sayfa::yeni("Not Defteri"));
        let kalin = k.stil_ekle(Stil { kalin: true, dolgu: Some(0xFFEE00), sayi: Rc::from(gorunus::PARA), yatay: Yatay::Orta, kenar: Kenarlar { alt: Some(Kenar { kalinlik: 2, renk: 0x112233 }), ..Default::default() }, ..Stil::default() });
        let s = &mut k.sayfalar[0];
        s.icerik_koy(Adres::yeni(0, 0), Icerik::Metin("Ad <ş>".into()));
        s.koy(Adres::yeni(0, 1), Hucre { icerik: Icerik::Sayi(1250.5), stil: kalin });
        s.icerik_koy(Adres::yeni(1, 1), Icerik::Formul(Rc::new(formul::coz("=EĞER(B1>1000;TOPLA(B1;'Not Defteri'!A1);\"az\")", true).unwrap())));
        s.icerik_koy(Adres::yeni(2, 0), Icerik::Mantik(true));
        s.sutun_en.insert(0, 120.0);
        s.satir_boy.insert(2, 40.0);
        s.birlesik.push(Aralik::coz("C1:D2").unwrap());
        s.donuk = (1, 0);
        k.sayfalar[1].icerik_koy(Adres::yeni(0, 0), Icerik::Sayi(3.0));
        k.yeniden_hesapla();
        let mut c = Cursor::new(Vec::new());
        yaz(&k, &mut c).unwrap();
        let o = oku(c.get_ref()).unwrap();
        assert!(o.uyarilar.is_empty(), "{:?}", o.uyarilar);
        let k2 = o.kitap;
        assert_eq!(k2.sayfalar.len(), 2);
        assert_eq!(k2.sayfalar[1].ad, "Not Defteri");
        let s2 = &k2.sayfalar[0];
        assert!(matches!(&s2.hucre(Adres::yeni(0, 0)).unwrap().icerik, Icerik::Metin(m) if &**m == "Ad <ş>"));
        let h = s2.hucre(Adres::yeni(0, 1)).unwrap();
        let st = k2.stil(h.stil);
        assert!(st.kalin && st.dolgu == Some(0xFFEE00) && &*st.sayi == gorunus::PARA && st.yatay == Yatay::Orta);
        assert_eq!(st.kenar.alt, Some(Kenar { kalinlik: 2, renk: 0x112233 }));
        assert_eq!(k2.deger(0, Adres::yeni(1, 1)), Deger::Sayi(1253.5));
        assert_eq!((s2.sutun_eni(0) - 120.0).abs() < 1.0, true);
        assert_eq!(s2.satir_boyu(2), 40.0);
        assert_eq!(s2.birlesik, vec![Aralik::coz("C1:D2").unwrap()]);
        assert_eq!(s2.donuk, (1, 0));
        assert_eq!(gorunus::girdi_metni(&s2.hucre(Adres::yeni(1, 1)).unwrap().icerik, ""), "=EĞER(B1>1000;TOPLA(B1;'Not Defteri'!A1);\"az\")");
    }

    #[test]
    fn en_cevirme() {
        assert_eq!(en_piksel(8.43), 64.0);
        assert!((piksel_en(64.0) - 8.43).abs() < 0.01);
    }

    /// YAZIT_XLSX=dosya.xlsx cargo test elle_xlsx -- --ignored --nocapture
    #[test]
    #[ignore]
    fn elle_xlsx() {
        let yol = std::env::var("YAZIT_XLSX").unwrap();
        let o = oku(&std::fs::read(&yol).unwrap()).unwrap();
        println!("uyarılar: {:?}", o.uyarilar);
        for (i, s) in o.kitap.sayfalar.iter().enumerate() {
            println!("== {} ({} hücre, {:?})", s.ad, s.hucreler.len(), s.kullanilan());
            let mut a: Vec<_> = s.hucreler.keys().collect();
            a.sort();
            for a in a.iter().take(40) {
                let h = &s.hucreler[a];
                println!("{} {:?} = {:?}", a.a1(), gorunus::girdi_metni(&h.icerik, &o.kitap.stil(h.stil).sayi), gorunus::bicimle(&o.kitap.deger(i, **a), &o.kitap.stil(h.stil).sayi).metin);
            }
        }
        if let Ok(c) = std::env::var("YAZIT_CIKIS") {
            yaz(&o.kitap, std::fs::File::create(c).unwrap()).unwrap();
        }
    }
}
