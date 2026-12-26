//! Excel çalışma kitabı (.xlsx, Office Open XML SpreadsheetML) okuma ve yazma.

use bacak_sdk::dil::{tr, trf};
use std::collections::HashMap;
use std::io::{Cursor, Read, Seek, Write};
use std::rc::Rc;

use roxmltree::{Document, Node};

use super::formul;
use super::gorunus;
use super::model::{Adres, Aralik, Capa, Cizim, Deger, Dikey, Dogrulama, Fark, Hata, Hucre, Icerik, Kenar, Kenarlar, Kitap, KosulTuru, Kosullu, OzelDolgu, OzgunPaket, OzgunSayfa, Sayfa, Stil, Yatay, DESENLER, SATIR_BOYU, SUTUN_ENI};

pub const ANA: &str = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";
const R: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";

pub type Sonuc<T> = Result<T, String>;

/// Okurken kaybolanların özeti (ör. çözülemeyen formüller).
#[derive(Default, Debug)]
pub struct Okuma {
    pub kitap: Kitap,
    pub uyarilar: Vec<String>,
}

#[cfg(test)]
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

/// Dosyadaki sütun eni (`width`, kenar payı dahil karakter) → piksel ve tersi
/// (Calibri 11, rakam eni 7 px; ekranda 8,43 görünen varsayılan en 9,140625 = 64 px).
pub fn en_piksel(w: f64) -> f32 {
    if w <= 0.0 {
        0.0
    } else {
        (w * 7.0).round() as f32
    }
}

pub fn piksel_en(px: f32) -> f64 {
    if px <= 0.0 {
        0.0
    } else {
        // Excel gibi 1/256'ya aşağı yuvarlanır (okununca aynı piksel; kayıt kaymaz).
        (((px as f64 / 7.0 * 256.0) + 1e-6).floor() / 256.0).max(0.0)
    }
}

/// `baseColWidth` (kenar paysız karakter) → varsayılan sütun eni pikseli.
fn taban_en_piksel(b: f64) -> f32 {
    (((b * 7.0 + 5.0) / 8.0).ceil() * 8.0) as f32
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

fn tema_oku(x: Option<&str>) -> Vec<u32> {
    let Some(x) = x else { return TEMA.to_vec() };
    let Ok(d) = Document::parse(x) else { return TEMA.to_vec() };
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

/// `<fill>` → (düz renk, desen/degrade). `dxf` içinde düz dolgunun rengi bgColor'dadır.
fn dolgu_oku(n: Node, tema: &[u32], dxf: bool) -> (Option<u32>, Option<OzelDolgu>) {
    if let Some(p) = ana(n, "patternFill") {
        let tur = p.attribute("patternType").unwrap_or(if dxf { "solid" } else { "none" });
        let on = ana(p, "fgColor").and_then(|c| renk(c, tema));
        let arka = ana(p, "bgColor").and_then(|c| renk(c, tema));
        return match tur {
            "none" => (None, None),
            "solid" => (if dxf { arka.or(on) } else { on.or(arka) }, None),
            t => match DESENLER.iter().position(|d| *d == t) {
                Some(i) => {
                    let (on, arka) = (on.unwrap_or(0), arka.unwrap_or(0xFFFFFF));
                    (Some(karisim(on, arka, desen_orani(i as u8))), Some(OzelDolgu::Desen { tur: i as u8, on, arka }))
                }
                None => (on.or(arka), None),
            },
        };
    }
    if let Some(g) = ana(n, "gradientFill") {
        let duraklar: Vec<(u16, u32)> = hepsi(g, "stop")
            .filter_map(|st| {
                let k = st.attribute("position").and_then(|v| v.parse::<f64>().ok()).unwrap_or(0.0);
                Some(((k.clamp(0.0, 1.0) * 1000.0).round() as u16, ana(st, "color").and_then(|c| renk(c, tema))?))
            })
            .collect();
        if duraklar.is_empty() {
            return (None, None);
        }
        let ilk = duraklar[0].1;
        let duraklar: Rc<[(u16, u32)]> = duraklar.into();
        if g.attribute("type") == Some("path") {
            let k = |a: &str| (g.attribute(a).and_then(|v| v.parse::<f64>().ok()).unwrap_or(0.0).clamp(0.0, 1.0) * 1000.0).round() as u16;
            return (Some(ilk), Some(OzelDolgu::Yol { kutu: [k("left"), k("top"), k("right"), k("bottom")], duraklar }));
        }
        let aci = g.attribute("degree").and_then(|v| v.parse::<f64>().ok()).unwrap_or(0.0).rem_euclid(360.0).round() as u16;
        return (Some(ilk), Some(OzelDolgu::Dogrusal { aci, duraklar }));
    }
    (None, None)
}

/// Desendeki ön renk payı (yaklaşık düz renk için).
pub fn desen_orani(tur: u8) -> f32 {
    match DESENLER.get(tur as usize).copied().unwrap_or("solid") {
        "solid" => 1.0,
        "mediumGray" => 0.5,
        "darkGray" => 0.75,
        "lightGray" => 0.25,
        "gray125" => 0.125,
        "gray0625" => 0.0625,
        n if n.starts_with("dark") => 0.5,
        _ => 0.25,
    }
}

pub fn karisim(a: u32, b: u32, t: f32) -> u32 {
    let k = |s: u32| (((((a >> s) & 255) as f32) * t + (((b >> s) & 255) as f32) * (1.0 - t)).round() as u32) << s;
    k(16) | k(8) | k(0)
}

/// `<dxf>` (koşullu biçim farkı).
fn dxf_oku(n: Node, tema: &[u32]) -> Fark {
    let mut f = Fark::default();
    if let Some(y) = ana(n, "font") {
        let var = |ad: &str| ana(y, ad).map(|e| e.attribute("val").is_none_or(|v| v != "0" && v != "false" && v != "none"));
        f.kalin = var("b");
        f.italik = var("i");
        f.alti = var("u");
        f.ustu = var("strike");
        f.renk = ana(y, "color").and_then(|c| renk(c, tema));
    }
    if let Some(d) = ana(n, "fill") {
        f.dolgu = dolgu_oku(d, tema, true).0;
    }
    if let Some(nf) = ana(n, "numFmt") {
        f.sayi = nf.attribute("formatCode").map(Rc::from);
    }
    f
}

/// styles.xml → cellXfs sırasıyla biçemler ve dxf farkları.
fn stiller_oku(x: &str, tema: &[u32]) -> (Vec<Stil>, Vec<Fark>) {
    let Ok(d) = Document::parse(x) else { return (vec![Stil::default()], Vec::new()) };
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
    let dolgular: Vec<(Option<u32>, Option<OzelDolgu>)> = ana(kok, "fills").map(|f| hepsi(f, "fill").map(|n| dolgu_oku(n, tema, false)).collect()).unwrap_or_default();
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
            if let Some((d, o)) = dolgular.get(sayi("fillId")) {
                s.dolgu = *d;
                s.ozel_dolgu = o.clone();
            }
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
                s.sigdir = h.attribute("shrinkToFit").is_some_and(|v| v == "1" || v == "true");
                s.girinti = h.attribute("indent").and_then(|v| v.parse::<u32>().ok()).unwrap_or(0).min(250) as u8;
                s.aci = h.attribute("textRotation").and_then(|v| v.parse::<u32>().ok()).unwrap_or(0).min(255) as u8;
                if h.attribute("horizontal") == Some("justify") || h.attribute("horizontal") == Some("distributed") {
                    s.yatay = Yatay::Sol;
                }
                if matches!(h.attribute("vertical"), Some("justify") | Some("distributed")) {
                    s.dikey = Dikey::Orta;
                }
            }
            s.kaynak = Some(v.len() as u32);
            v.push(s);
        }
    }
    if v.is_empty() {
        v.push(Stil::default());
    }
    let farklar = ana(kok, "dxfs").map(|d| hepsi(d, "dxf").map(|n| dxf_oku(n, tema)).collect()).unwrap_or_default();
    (v, farklar)
}

/// Paylaşılan metinler; zengin metinli olanların özgün `<si>` XML'i de.
fn paylasilan_oku(x: &str) -> (Vec<Rc<str>>, Vec<Option<String>>) {
    let Ok(d) = Document::parse(x) else { return (Vec::new(), Vec::new()) };
    let mut duz = Vec::new();
    let mut zengin = Vec::new();
    for si in hepsi(d.root_element(), "si") {
        let mut s = String::new();
        for t in si.descendants().filter(|n| n.tag_name().name() == "t") {
            // Fonetik okunuş (rPh) metne katılmaz.
            if t.ancestors().any(|a| a.tag_name().name() == "rPh") {
                continue;
            }
            s.push_str(t.text().unwrap_or(""));
        }
        duz.push(Rc::from(s.as_str()));
        zengin.push(si.children().any(|c| c.is_element() && c.tag_name().name() != "t").then(|| x[si.range()].to_string()));
    }
    (duz, zengin)
}

type Dosyalar = HashMap<String, Vec<u8>>;

fn metin_al(d: &Dosyalar, ad: &str) -> Option<String> {
    d.get(ad.trim_start_matches('/')).map(|b| String::from_utf8_lossy(b).trim_start_matches('\u{feff}').to_string())
}

/// `dizin` içindeki göreli hedefi paket içi yola çevirir.
fn yol_coz(dizin: &str, hedef: &str) -> String {
    if let Some(h) = hedef.strip_prefix('/') {
        return h.to_string();
    }
    let mut v: Vec<&str> = if dizin.is_empty() { Vec::new() } else { dizin.split('/').collect() };
    for p in hedef.split('/') {
        match p {
            ".." => {
                v.pop();
            }
            "." | "" => {}
            _ => v.push(p),
        }
    }
    v.join("/")
}

/// Parçanın ilişkileri: kimlik → (hedef, tür sonu, dış mı).
fn iliskiler(d: &Dosyalar, parca: &str) -> HashMap<String, (String, String, bool)> {
    let (dizin, ad) = parca.rsplit_once('/').unwrap_or(("", parca));
    let rels = if dizin.is_empty() { format!("_rels/{ad}.rels") } else { format!("{dizin}/_rels/{ad}.rels") };
    let mut m = HashMap::new();
    let Some(x) = metin_al(d, &rels) else { return m };
    let Ok(doc) = Document::parse(&x) else { return m };
    for r in doc.descendants().filter(|n| n.tag_name().name() == "Relationship") {
        let (Some(id), Some(h)) = (r.attribute("Id"), r.attribute("Target")) else { continue };
        let dis = r.attribute("TargetMode") == Some("External");
        let tur = r.attribute("Type").unwrap_or("").rsplit('/').next().unwrap_or("").to_string();
        m.insert(id.to_string(), (if dis { h.to_string() } else { yol_coz(dizin, h) }, tur, dis));
    }
    m
}

fn r_id<'a>(n: Node<'a, '_>) -> Option<&'a str> {
    n.attribute((R, "id")).or_else(|| n.attributes().find(|a| a.name() == "id" && a.namespace().is_some_and(|ns| ns.contains("relationships"))).map(|a| a.value()))
}

fn evet(v: Option<&str>) -> bool {
    v.is_some_and(|v| v == "1" || v == "true")
}

/// "A1:B3 D5" → aralıklar.
fn sqref(s: &str) -> Vec<Aralik> {
    s.split_whitespace().filter_map(Aralik::coz).collect()
}

pub fn oku(bayt: &[u8]) -> Sonuc<Okuma> {
    let mut zip = zip::ZipArchive::new(Cursor::new(bayt)).map_err(|e| trf("XLSX paketi okunamadı: {}", &[&e]))?;
    let mut sira: Vec<String> = Vec::new();
    let mut dosyalar: Dosyalar = HashMap::new();
    for i in 0..zip.len() {
        let mut f = zip.by_index(i).map_err(|e| trf("XLSX paketi okunamadı: {}", &[&e]))?;
        if f.is_dir() {
            continue;
        }
        let mut v = Vec::new();
        f.read_to_end(&mut v).map_err(|e| trf("XLSX paketi okunamadı: {}", &[&e]))?;
        let ad = f.name().trim_start_matches('/').to_string();
        sira.push(ad.clone());
        dosyalar.insert(ad, v);
    }
    let calisma_yolu = iliskiler(&dosyalar, "").into_values().find(|(_, t, _)| t == "officeDocument").map(|(h, ..)| h).unwrap_or_else(|| "xl/workbook.xml".into());
    let calisma = metin_al(&dosyalar, &calisma_yolu).ok_or(tr("xl/workbook.xml yok; bu bir Excel çalışma kitabı değil"))?;
    let wrels = iliskiler(&dosyalar, &calisma_yolu);
    let tur_yolu = |t: &str| wrels.values().find(|(_, tt, _)| tt == t).map(|(h, ..)| h.clone());
    let tema = tema_oku(tur_yolu("theme").and_then(|y| metin_al(&dosyalar, &y)).as_deref());
    let (stiller, farklar) = tur_yolu("styles").and_then(|y| metin_al(&dosyalar, &y)).map(|x| stiller_oku(&x, &tema)).unwrap_or_else(|| (vec![Stil::default()], Vec::new()));
    let (paylasilan, zengin) = tur_yolu("sharedStrings").and_then(|y| metin_al(&dosyalar, &y)).map(|x| paylasilan_oku(&x)).unwrap_or_default();

    let d = Document::parse(&calisma).map_err(|e| format!("workbook.xml bozuk: {e}"))?;
    let mut sayfalar_bilgi = Vec::new();
    let mut sayfa_rid = HashMap::new();
    if let Some(s) = ana(d.root_element(), "sheets") {
        for n in hepsi(s, "sheet") {
            let ad = n.attribute("name").unwrap_or(tr("Sayfa")).to_string();
            let id = r_id(n).unwrap_or("");
            let gizli = match n.attribute("state") {
                Some("hidden") => 1,
                Some("veryHidden") => 2,
                _ => 0,
            };
            if let Some((h, ..)) = wrels.get(id) {
                sayfa_rid.insert(h.clone(), id.to_string());
                sayfalar_bilgi.push((ad, h.clone(), gizli));
            }
        }
    }
    let etkin = ana(d.root_element(), "bookViews")
        .and_then(|b| ana(b, "workbookView"))
        .and_then(|w| w.attribute("activeTab"))
        .and_then(|t| t.parse::<usize>().ok())
        .unwrap_or(0);
    let tarih1904 = ana(d.root_element(), "workbookPr").is_some_and(|w| evet(w.attribute("date1904")));

    let mut kitap = Kitap::yeni();
    kitap.sayfalar.clear();
    let ozgun_stiller: Vec<Stil> = stiller.iter().map(|s| Stil { kaynak: None, ..s.clone() }).collect();
    let stil_sira: Vec<u32> = stiller.into_iter().map(|s| kitap.stil_ekle(s)).collect();
    let mut uyarilar = Vec::new();
    let cizim_paketi = crate::sunum::pptx::XlsxPaket::yeni(dosyalar);
    let dosyalar_ref = cizim_paketi.dosyalar_ref();
    for (ad, yol, gizli) in sayfalar_bilgi {
        let Some(x) = metin_al(dosyalar_ref, &yol) else { continue };
        let ortam = Ortam { paylasilan: &paylasilan, stil_sira: &stil_sira, farklar: &farklar, tema: &tema, tarih1904, dosyalar: dosyalar_ref, cizim: &cizim_paketi };
        let mut sayfa = sayfa_oku(&x, &ad, &yol, &ortam, &mut uyarilar)?;
        sayfa.gizli = gizli;
        sayfa.ozgun = Some(Rc::new(OzgunSayfa { yol: yol.clone(), xml: x }));
        kitap.sayfalar.push(sayfa);
    }
    pivotlari_oku(&mut kitap, dosyalar_ref);
    // Yazdırma alanı ve yinelenen satırlar (sayfaya bağlı tanımlı adlar).
    if let Some(dn) = ana(d.root_element(), "definedNames") {
        let adlar: Vec<&str> = ana(d.root_element(), "sheets").map(|s| hepsi(s, "sheet").map(|n| n.attribute("name").unwrap_or("")).collect()).unwrap_or_default();
        for n in hepsi(dn, "definedName") {
            let ad = n.attribute("name").unwrap_or("");
            if !ad.is_empty() && !ad.starts_with("_xlnm.") {
                let kapsam = n.attribute("localSheetId").and_then(|v| v.parse::<usize>().ok()).and_then(|i| adlar.get(i)).map(|s| s.to_string());
                let mut t = super::model::TanimliAd::yeni(ad, kapsam, n.text().unwrap_or("").trim());
                t.gizli = evet(n.attribute("hidden"));
                t.yorum = n.attribute("comment").unwrap_or("").to_string();
                kitap.adlar.push(t);
                continue;
            }
            let Some(sayfa) = n.attribute("localSheetId").and_then(|v| v.parse::<usize>().ok()).and_then(|i| adlar.get(i)) else { continue };
            let Some(s) = kitap.sayfalar.iter_mut().find(|s| s.ad == *sayfa) else { continue };
            let m = n.text().unwrap_or("");
            match n.attribute("name") {
                Some("_xlnm.Print_Area") => s.duzen.alan = basvuru_araligi(m),
                Some("_xlnm.Print_Titles") => s.duzen.tekrar = satir_basvurusu(m),
                _ => {}
            }
        }
    }
    if kitap.sayfalar.is_empty() {
        kitap.sayfalar.push(Sayfa::yeni("Sayfa1"));
    }
    let mut etkin = etkin.min(kitap.sayfalar.len() - 1);
    if kitap.sayfalar[etkin].gizli != 0 {
        etkin = kitap.sayfalar.iter().position(|s| s.gizli == 0).unwrap_or(0);
    }
    kitap.etkin = etkin;
    let mut metinler = HashMap::new();
    for (m, z) in paylasilan.iter().zip(zengin) {
        if let Some(z) = z {
            metinler.entry(m.clone()).or_insert(z);
        }
    }
    let mut dosyalar = cizim_paketi.dosyalar();
    let dosyalar: Vec<(String, Vec<u8>)> = sira.into_iter().filter_map(|a| dosyalar.remove(&a).map(|b| (a, b))).collect();
    kitap.ozgun = Some(Rc::new(OzgunPaket { dosyalar, stiller: ozgun_stiller, metinler, sayfa_rid }));
    kitap.yeniden_hesapla();
    Ok(Okuma { kitap, uyarilar })
}

struct Ortam<'a> {
    paylasilan: &'a [Rc<str>],
    stil_sira: &'a [u32],
    farklar: &'a [Fark],
    tema: &'a [u32],
    tarih1904: bool,
    dosyalar: &'a Dosyalar,
    cizim: &'a crate::sunum::pptx::XlsxPaket,
}

const EMU_PX: f32 = 9525.0;

fn kosul_oku(r: Node, farklar: &[Fark]) -> Option<(i32, bool, KosulTuru, Fark)> {
    let tur = r.attribute("type")?;
    let formuller: Vec<Option<Rc<formul::Ifade>>> = hepsi(r, "formula").map(|f| formul::coz(f.text().unwrap_or(""), false).ok().map(Rc::new)).collect();
    let k = match tur {
        "cellIs" => KosulTuru::Deger { islec: Rc::from(r.attribute("operator").unwrap_or("equal")), f1: formuller.first().cloned().flatten(), f2: formuller.get(1).cloned().flatten() },
        "expression" => KosulTuru::Formul(formuller.first().cloned().flatten()?),
        "containsText" | "notContainsText" | "beginsWith" | "endsWith" => KosulTuru::Metin { tur: Rc::from(tur), metin: Rc::from(r.attribute("text").unwrap_or("")) },
        "containsBlanks" | "notContainsBlanks" | "containsErrors" | "notContainsErrors" => KosulTuru::Bos { tur: Rc::from(tur) },
        "aboveAverage" => KosulTuru::Ortalama {
            ustunde: r.attribute("aboveAverage").is_none_or(|v| v != "0" && v != "false"),
            esit: evet(r.attribute("equalAverage")),
            sapma: r.attribute("stdDev").and_then(|v| v.parse().ok()).unwrap_or(0),
        },
        "top10" => KosulTuru::Ilk { alt: evet(r.attribute("bottom")), yuzde: evet(r.attribute("percent")), n: r.attribute("rank").and_then(|v| v.parse().ok()).unwrap_or(10) },
        "duplicateValues" | "uniqueValues" => KosulTuru::Yinelenen { tekil: tur == "uniqueValues" },
        "colorScale" => {
            let cs = ana(r, "colorScale")?;
            KosulTuru::RenkOlcegi(hepsi(cs, "color").filter_map(|c| renk(c, &TEMA)).collect())
        }
        "dataBar" => KosulTuru::VeriCubugu(ana(r, "dataBar").and_then(|b| ana(b, "color")).and_then(|c| renk(c, &TEMA)).unwrap_or(0x638EC6)),
        _ => KosulTuru::Bilinmeyen,
    };
    let fark = r.attribute("dxfId").and_then(|v| v.parse::<usize>().ok()).and_then(|i| farklar.get(i)).cloned().unwrap_or_default();
    Some((r.attribute("priority").and_then(|v| v.parse().ok()).unwrap_or(0), evet(r.attribute("stopIfTrue")), k, fark))
}

fn sayfa_oku(x: &str, ad: &str, yol: &str, o: &Ortam, uyarilar: &mut Vec<String>) -> Sonuc<Sayfa> {
    let (paylasilan, stil_sira, tarih1904) = (o.paylasilan, o.stil_sira, o.tarih1904);
    let d = Document::parse_with_options(x, roxmltree::ParsingOptions { allow_dtd: false, nodes_limit: u32::MAX, ..Default::default() }).map_err(|e| trf("{} sayfası bozuk: {}", &[&ad, &e]))?;
    let kok = d.root_element();
    let rels = iliskiler(o.dosyalar, yol);
    let mut s = Sayfa::yeni(ad);
    let stil_al = |v: Option<&str>| v.and_then(|v| v.parse::<usize>().ok()).and_then(|i| stil_sira.get(i).copied()).unwrap_or(0);
    if let Some(pr) = ana(kok, "sheetPr") {
        s.sekme_rengi = ana(pr, "tabColor").and_then(|c| renk(c, o.tema));
    }
    if let Some(v) = ana(kok, "sheetViews").and_then(|v| ana(v, "sheetView")) {
        s.kilavuz = v.attribute("showGridLines").is_none_or(|g| g != "0" && g != "false");
        if let Some(a) = v.attribute("topLeftCell").and_then(Adres::coz) {
            s.sol_ust = a;
        }
        // Bölmeli görünümde etkin bölmenin seçimi.
        let etkin_bolme = ana(v, "pane").and_then(|p| p.attribute("activePane")).unwrap_or("topLeft");
        let secim = hepsi(v, "selection").find(|sel| sel.attribute("pane").unwrap_or("topLeft") == etkin_bolme).or_else(|| ana(v, "selection"));
        if let Some(a) = secim.and_then(|sel| sel.attribute("activeCell")).and_then(Adres::coz) {
            s.imlec = a;
        }
    }
    let varsayilan_en = ana(kok, "sheetFormatPr")
        .and_then(|f| f.attribute("defaultColWidth").and_then(|w| w.parse::<f64>().ok()).map(en_piksel).or_else(|| f.attribute("baseColWidth").and_then(|w| w.parse::<f64>().ok()).map(taban_en_piksel)))
        .unwrap_or(SUTUN_ENI);
    let varsayilan_boy = ana(kok, "sheetFormatPr").and_then(|f| f.attribute("defaultRowHeight")).and_then(|h| h.parse::<f32>().ok()).map_or(SATIR_BOYU, |pt| (pt * 96.0 / 72.0).round());
    if let Some(cols) = ana(kok, "cols") {
        for c in hepsi(cols, "col") {
            let min: u32 = c.attribute("min").and_then(|v| v.parse().ok()).unwrap_or(1).max(1);
            let max: u32 = c.attribute("max").and_then(|v| v.parse().ok()).unwrap_or(min).clamp(min, 16384);
            let gizli = evet(c.attribute("hidden"));
            let en = if gizli { 0.0 } else { c.attribute("width").and_then(|w| w.parse::<f64>().ok()).map_or(varsayilan_en, en_piksel) };
            if (en - SUTUN_ENI).abs() > 0.5 && max - min < 2000 {
                for k in min..=max {
                    s.sutun_en.insert(k - 1, en);
                }
            }
            let st = stil_al(c.attribute("style"));
            if st != 0 {
                s.sutun_stil.push((min - 1, max - 1, st));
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
            if evet(row.attribute("hidden")) {
                s.satir_boy.insert(r, 0.0);
            } else if let Some(ht) = row.attribute("ht").and_then(|h| h.parse::<f32>().ok()) {
                let px = (ht * 96.0 / 72.0).round();
                if (px - SATIR_BOYU).abs() > 0.5 {
                    s.satir_boy.insert(r, px);
                }
            } else if (varsayilan_boy - SATIR_BOYU).abs() > 0.5 {
                s.satir_boy.insert(r, varsayilan_boy);
            }
            if evet(row.attribute("customFormat")) {
                let st = stil_al(row.attribute("s"));
                if st != 0 {
                    s.satir_stil.insert(r, st);
                }
            }
            let mut sonraki_sutun = 0u32;
            for c in hepsi(row, "c") {
                let a = c.attribute("r").and_then(Adres::coz).unwrap_or(Adres::yeni(r, sonraki_sutun));
                sonraki_sutun = a.sutun + 1;
                // `s` yoksa ilk xf (kitabın varsayılan biçemi).
                let stil = stil_al(c.attribute("s").or(Some("0")));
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
                if !matches!(icerik, Icerik::Bos) || (c.attribute("s").is_some() && stil != 0) {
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
        uyarilar.push(trf("{}: {} formül çözülemedi, son hesaplanan değeri kaldı", &[&ad, &cozulemeyen]));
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
            // Bölmenin sol üstü: kaydırılmış kısım dondurulan satır/sütunlardan sonra başlar.
            if let Some(tl) = pane.attribute("topLeftCell").and_then(Adres::coz) {
                s.sol_ust = Adres::yeni(tl.satir.saturating_sub(y), tl.sutun.saturating_sub(x));
            }
        }
    }
    // Koşullu biçimler
    for cf in hepsi(kok, "conditionalFormatting") {
        let araliklar = sqref(cf.attribute("sqref").unwrap_or(""));
        if araliklar.is_empty() {
            continue;
        }
        for r in hepsi(cf, "cfRule") {
            if let Some((oncelik, dur, tur, fark)) = kosul_oku(r, o.farklar) {
                s.kosullu.push(Kosullu { araliklar: araliklar.clone(), oncelik, dur, tur, fark });
            }
        }
    }
    s.kosullu.sort_by_key(|k| k.oncelik);
    // Veri doğrulama
    if let Some(dv) = ana(kok, "dataValidations") {
        for n in hepsi(dv, "dataValidation") {
            let araliklar = sqref(n.attribute("sqref").unwrap_or(""));
            let metin = |a: &str| ana(n, a).and_then(|f| f.text()).unwrap_or("").trim().to_string();
            let nit = |a: &str| n.attribute(a).unwrap_or("").to_string();
            let mut d = Dogrulama {
                araliklar,
                tur: Rc::from(n.attribute("type").unwrap_or("none")),
                islec: Rc::from(n.attribute("operator").unwrap_or("between")),
                f1: metin("formula1"),
                f2: metin("formula2"),
                acilir: !evet(n.attribute("showDropDown")),
                bos_izin: evet(n.attribute("allowBlank")),
                giris_goster: evet(n.attribute("showInputMessage")),
                giris_baslik: nit("promptTitle"),
                giris_ileti: nit("prompt"),
                hata_goster: evet(n.attribute("showErrorMessage")),
                hata_turu: Rc::from(n.attribute("errorStyle").unwrap_or("stop")),
                hata_baslik: nit("errorTitle"),
                hata_ileti: nit("error"),
                ..Default::default()
            };
            d.liste_kur();
            s.dogrulama.push(d);
        }
    }
    // Köprüler
    if let Some(hl) = ana(kok, "hyperlinks") {
        for h in hepsi(hl, "hyperlink") {
            let Some(ar) = h.attribute("ref").and_then(Aralik::coz) else { continue };
            let hedef = match (r_id(h).and_then(|r| rels.get(r)), h.attribute("location")) {
                (Some((t, _, true)), _) => t.clone(),
                (_, Some(l)) => format!("#{l}"),
                _ => continue,
            };
            let hedef: Rc<str> = Rc::from(hedef.as_str());
            for a in ar.hucreler().take(10_000) {
                s.kopruler.insert(a, hedef.clone());
            }
        }
    }
    duzen_oku(kok, &mut s.duzen);
    // Otomatik süzgeç
    if let Some(af) = ana(kok, "autoFilter") {
        s.suzgec = super::suzgec::oku(af, x);
    }
    // Yorumlar: yanıtlı yorumlar (yeni Excel) önce, sonra klasik notlar.
    {
        let mut kisiler = HashMap::new();
        for (y, _) in o.dosyalar.iter().filter(|(y, _)| y.starts_with("xl/persons/") && y.ends_with(".xml")) {
            if let Some(x) = metin_al(o.dosyalar, y) {
                kisiler.extend(super::yorum::kisiler_oku(&x));
            }
        }
        for (h, tur, dis) in rels.values() {
            if *dis {
                continue;
            }
            if tur == "threadedComment" || tur == "threadedComments" {
                if let Some(x) = metin_al(o.dosyalar, h) {
                    s.yorumlar.extend(super::yorum::yanitli_oku(&x, &kisiler));
                }
            }
        }
        for (h, tur, dis) in rels.values() {
            if !*dis && tur == "comments" {
                if let Some(x) = metin_al(o.dosyalar, h) {
                    for (a, y) in super::yorum::xlsx_oku(&x) {
                        s.yorumlar.entry(a).or_insert(y);
                    }
                }
            }
        }
    }
    // Mini grafikler
    if let Some(el) = ana(kok, "extLst") {
        for e in el.children().filter(|c| c.is_element() && c.attribute("uri") == Some(super::mini::URI)) {
            s.mini.extend(super::mini::oku(e, &|n| renk(n, o.tema)));
        }
    }
    // Çizimler
    if let Some(cz) = ana(kok, "drawing").and_then(r_id).and_then(|r| rels.get(r)) {
        for c in o.cizim.cizimler(&cz.0, uyarilar) {
            use crate::sunum::pptx::XlsxCapa;
            let n = |(c, x, r, y): (u32, i64, u32, i64)| (c, x as f32 / EMU_PX, r, y as f32 / EMU_PX);
            let capa = match c.capa {
                XlsxCapa::Iki(a, z) => Capa::Iki { bas: n(a), son: n(z) },
                XlsxCapa::Tek(a, cx, cy) => Capa::Tek { bas: n(a), en: cx as f32 / EMU_PX, boy: cy as f32 / EMU_PX },
                XlsxCapa::Mutlak(x, y, cx, cy) => Capa::Mutlak { x: x as f32 / EMU_PX, y: y as f32 / EMU_PX, en: cx as f32 / EMU_PX, boy: cy as f32 / EMU_PX },
            };
            let (mut en, mut boy, mut nesneler) = (c.en, c.boy, c.nesneler);
            if c.boyutsuz {
                // Kutu çapadan: nesneler birim kutudan gerçek EMU boyuna.
                let (_, _, w, h) = s.capa_kutusu(&capa);
                let (yen, yboy) = (((w * EMU_PX) as i64).max(1), ((h * EMU_PX) as i64).max(1));
                for n in &mut nesneler {
                    n.x = n.x * yen / en.max(1);
                    n.y = n.y * yboy / boy.max(1);
                    n.en = n.en * yen / en.max(1);
                    n.boy = n.boy * yboy / boy.max(1);
                }
                en = yen;
                boy = yboy;
            }
            s.cizimler.push(Cizim { capa, en, boy, nesneler: Rc::new(nesneler), baglanti: c.baglanti.map(|b| Rc::from(b.as_str())), yeni: None });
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

/// Biçemin styles.xml parçaları: yazı, dolgu, kenar, sayı kodu ve hizalama.
struct StilParcalari {
    yazi: String,
    dolgu: Option<String>,
    kenar: String,
    sayi: Option<String>,
    hiza: Option<String>,
}

fn stil_parcalari(s: &Stil) -> StilParcalari {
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
    let duraklar = |d: &[(u16, u32)]| d.iter().map(|(k, r)| format!("<stop position=\"{}\"><color rgb=\"{}\"/></stop>", formul::sayi_yaz(*k as f64 / 1000.0, false), rgb(*r))).collect::<String>();
    let dolgu = match (&s.ozel_dolgu, s.dolgu) {
        (Some(OzelDolgu::Desen { tur, on, arka }), _) => Some(format!(
            "<fill><patternFill patternType=\"{}\"><fgColor rgb=\"{}\"/><bgColor rgb=\"{}\"/></patternFill></fill>",
            DESENLER.get(*tur as usize).copied().unwrap_or("solid"),
            rgb(*on),
            rgb(*arka)
        )),
        (Some(OzelDolgu::Dogrusal { aci, duraklar: d }), _) => Some(format!("<fill><gradientFill degree=\"{aci}\">{}</gradientFill></fill>", duraklar(d))),
        (Some(OzelDolgu::Yol { kutu, duraklar: d }), _) => {
            let k = |i: usize| formul::sayi_yaz(kutu[i] as f64 / 1000.0, false);
            Some(format!("<fill><gradientFill type=\"path\" left=\"{}\" right=\"{}\" top=\"{}\" bottom=\"{}\">{}</gradientFill></fill>", k(0), k(2), k(1), k(3), duraklar(d)))
        }
        (None, Some(r)) => Some(format!("<fill><patternFill patternType=\"solid\"><fgColor rgb=\"{}\"/><bgColor indexed=\"64\"/></patternFill></fill>", rgb(r))),
        (None, None) => None,
    };
    let kenar = format!("<border>{}{}{}{}<diagonal/></border>", kenar_xml("left", s.kenar.sol), kenar_xml("right", s.kenar.sag), kenar_xml("top", s.kenar.ust), kenar_xml("bottom", s.kenar.alt));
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
    let mut hiza = String::new();
    if let Some(h) = yatay {
        hiza.push_str(&format!(" horizontal=\"{h}\""));
    }
    if let Some(v) = dikey {
        hiza.push_str(&format!(" vertical=\"{v}\""));
    }
    if s.aci != 0 {
        hiza.push_str(&format!(" textRotation=\"{}\"", s.aci));
    }
    if s.kaydir {
        hiza.push_str(" wrapText=\"1\"");
    }
    if s.girinti != 0 {
        hiza.push_str(&format!(" indent=\"{}\"", s.girinti));
    }
    if s.sigdir {
        hiza.push_str(" shrinkToFit=\"1\"");
    }
    StilParcalari { yazi: f, dolgu, kenar, sayi: (!s.sayi.is_empty()).then(|| s.sayi.to_string()), hiza: (!hiza.is_empty()).then_some(hiza) }
}

/// Bir listeye tekil ekler, sırasını döndürür.
fn sira(v: &mut Vec<String>, s: String) -> usize {
    match v.iter().position(|x| *x == s) {
        Some(i) => i,
        None => {
            v.push(s);
            v.len() - 1
        }
    }
}

fn xf_xml(nf: u32, fi: usize, di: usize, ki: usize, hiza: Option<&str>) -> String {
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
    match hiza {
        Some(h) => xf.push_str(&format!(" applyAlignment=\"1\"><alignment{h}/></xf>")),
        None => xf.push_str("/>"),
    }
    xf
}

/// Sayı biçimi kodunun kimliği: yerleşikse onun, değilse `ozel` listesine eklenir.
fn bicim_kimligi(kod: Option<&str>, ozel: &mut Vec<(u32, String)>, ilk: u32) -> u32 {
    let Some(kod) = kod else { return 0 };
    if let Some(id) = (0..50).find(|&i| gorunus::yerlesik(i) == Some(kod) && i != 14 && i != 22) {
        return id;
    }
    if let Some((id, _)) = ozel.iter().find(|(_, k)| k == kod) {
        return *id;
    }
    let id = ilk + ozel.len() as u32;
    ozel.push((id, kod.to_string()));
    id
}

fn stiller_yaz(k: &Kitap) -> String {
    let mut yazilar: Vec<String> = Vec::new();
    let mut dolgular: Vec<String> = vec!["<fill><patternFill patternType=\"none\"/></fill>".into(), "<fill><patternFill patternType=\"gray125\"/></fill>".into()];
    let mut kenarlar: Vec<String> = Vec::new();
    let mut bicimler: Vec<(u32, String)> = Vec::new();
    let mut xfler = Vec::new();
    for s in &k.stiller {
        let p = stil_parcalari(s);
        let fi = sira(&mut yazilar, p.yazi);
        let di = p.dolgu.map_or(0, |d| sira(&mut dolgular, d));
        let ki = sira(&mut kenarlar, p.kenar);
        let nf = bicim_kimligi(p.sayi.as_deref(), &mut bicimler, 164);
        xfler.push(xf_xml(nf, fi, di, ki, p.hiza.as_deref()));
    }
    let mut o = format!("<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<styleSheet xmlns=\"{ANA}\">");
    if !bicimler.is_empty() {
        o.push_str(&format!("<numFmts count=\"{}\">", bicimler.len()));
        for (id, kod) in &bicimler {
            o.push_str(&format!("<numFmt numFmtId=\"{id}\" formatCode=\"{}\"/>", xml_kac(kod)));
        }
        o.push_str("</numFmts>");
    }
    o.push_str(&format!("<fonts count=\"{}\">{}</fonts>", yazilar.len(), yazilar.concat()));
    o.push_str(&format!("<fills count=\"{}\">{}</fills>", dolgular.len(), dolgular.concat()));
    o.push_str(&format!("<borders count=\"{}\">{}</borders>", kenarlar.len(), kenarlar.concat()));
    o.push_str("<cellStyleXfs count=\"1\"><xf numFmtId=\"0\" fontId=\"0\" fillId=\"0\" borderId=\"0\"/></cellStyleXfs>");
    o.push_str(&format!("<cellXfs count=\"{}\">{}</cellXfs>", xfler.len(), xfler.concat()));
    o.push_str("<cellStyles count=\"1\"><cellStyle name=\"Normal\" xfId=\"0\" builtinId=\"0\"/></cellStyles>");
    o.push_str("<dxfs count=\"0\"/><tableStyles count=\"0\" defaultTableStyle=\"TableStyleMedium2\" defaultPivotStyle=\"PivotStyleLight16\"/></styleSheet>");
    o
}

/// Özgün styles.xml'e yeni biçemleri ekler; model biçemi → cellXfs sırası.
fn stilleri_ekle(k: &Kitap, oz: &OzgunPaket, x: &str) -> Sonuc<(String, Vec<u32>)> {
    let d = Document::parse(x).map_err(|e| format!("styles.xml bozuk: {e}"))?;
    let kok = d.root_element();
    let say = |ad: &str| ana(kok, ad).map_or(0, |n| n.children().filter(Node::is_element).count());
    let (mut yazi_n, mut dolgu_n, mut kenar_n) = (say("fonts"), say("fills"), say("borders"));
    let azami_bicim = ana(kok, "numFmts").map_or(163, |n| hepsi(n, "numFmt").filter_map(|f| f.attribute("numFmtId")?.parse::<u32>().ok()).max().unwrap_or(163));
    let mut eslesme = vec![0u32; k.stiller.len()];
    let (mut yazilar, mut dolgular, mut kenarlar, mut bicimler, mut xfler) = (Vec::new(), Vec::new(), Vec::new(), Vec::<(u32, String)>::new(), Vec::new());
    let ozgun_bicimler: HashMap<String, u32> = ana(kok, "numFmts")
        .map(|n| hepsi(n, "numFmt").filter_map(|f| Some((f.attribute("formatCode")?.to_string(), f.attribute("numFmtId")?.parse().ok()?))).collect())
        .unwrap_or_default();
    let ozgun_xfler: Vec<Node> = ana(kok, "cellXfs").map(|n| hepsi(n, "xf").collect()).unwrap_or_default();
    let mut sonraki_xf = ozgun_xfler.len() as u32;
    let varsayilan = Stil::default();
    for (i, s) in k.stiller.iter().enumerate() {
        let sade = Stil { kaynak: None, ..s.clone() };
        // Değişmemiş özgün biçem: kendi xf'i.
        if let Some(x) = s.kaynak.filter(|&x| oz.stiller.get(x as usize) == Some(&sade) && (x as usize) < ozgun_xfler.len()) {
            eslesme[i] = x;
            continue;
        }
        // Modelin varsayılanı, özgün ilk xf'e eşitse.
        if sade == varsayilan && oz.stiller.first() == Some(&varsayilan) {
            eslesme[i] = 0;
            continue;
        }
        let p = stil_parcalari(s);
        let fi = yazi_n + sira(&mut yazilar, p.yazi);
        let di = p.dolgu.map_or(0, |dd| dolgu_n + sira(&mut dolgular, dd));
        let ki = kenar_n + sira(&mut kenarlar, p.kenar);
        let nf = match p.sayi.as_deref() {
            Some(kod) if ozgun_bicimler.contains_key(kod) => ozgun_bicimler[kod],
            kod => bicim_kimligi(kod, &mut bicimler, azami_bicim + 1),
        };
        let mut yeni = xf_xml(nf, fi, di, ki, p.hiza.as_deref());
        // Özgünden türemişse modelin tutmadığı kilit/gizleme korunur.
        if let Some(oxf) = s.kaynak.and_then(|x| ozgun_xfler.get(x as usize)) {
            if let Some(kr) = ana(*oxf, "protection") {
                let kx = &x[kr.range()];
                yeni = if yeni.ends_with("/>") && !yeni.contains("<alignment") {
                    format!("{} applyProtection=\"1\">{kx}</xf>", &yeni[..yeni.len() - 2])
                } else {
                    yeni.replacen(" applyAlignment=\"1\">", " applyAlignment=\"1\" applyProtection=\"1\">", 1).replacen("</xf>", &format!("{kx}</xf>"), 1)
                };
            }
        }
        xfler.push(yeni);
        eslesme[i] = sonraki_xf;
        sonraki_xf += 1;
    }
    yazi_n += yazilar.len();
    dolgu_n += dolgular.len();
    kenar_n += kenarlar.len();
    if xfler.is_empty() {
        return Ok((x.to_string(), eslesme));
    }
    // Ekleme: her listenin sonuna, count güncellenir.
    let mut eklemeler: Vec<(usize, usize, String)> = Vec::new();
    let liste = |ad: &str, yeni: &[String], toplam: usize, eklemeler: &mut Vec<(usize, usize, String)>| -> Sonuc<()> {
        if yeni.is_empty() {
            return Ok(());
        }
        let n = ana(kok, ad).ok_or_else(|| trf("styles.xml içinde {} yok", &[&ad]))?;
        let r = n.range();
        let govde = &x[r.clone()];
        let bas_son = govde.find('>').ok_or("styles.xml bozuk")? + 1;
        let mut bas = govde[..bas_son].to_string();
        bas = count_yaz(&bas, toplam);
        let ic = if govde[..bas_son].ends_with("/>") {
            bas = bas.trim_end_matches("/>").to_string() + ">";
            String::new()
        } else {
            let son = govde.rfind("</").ok_or("styles.xml bozuk")?;
            govde[bas_son..son].to_string()
        };
        let etiket = n.tag_name().name();
        let on = govde[1..].split(|c: char| c == ' ' || c == '>' || c == '/').next().unwrap_or(etiket).to_string();
        eklemeler.push((r.start, r.end, format!("{bas}{ic}{}</{on}>", yeni.concat())));
        Ok(())
    };
    liste("fonts", &yazilar, yazi_n, &mut eklemeler)?;
    liste("fills", &dolgular, dolgu_n, &mut eklemeler)?;
    liste("borders", &kenarlar, kenar_n, &mut eklemeler)?;
    liste("cellXfs", &xfler, sonraki_xf as usize, &mut eklemeler)?;
    let bicim_xml: Vec<String> = bicimler.iter().map(|(id, kod)| format!("<numFmt numFmtId=\"{id}\" formatCode=\"{}\"/>", xml_kac(kod))).collect();
    if !bicim_xml.is_empty() {
        if ana(kok, "numFmts").is_some() {
            let toplam = say("numFmts") + bicim_xml.len();
            liste("numFmts", &bicim_xml, toplam, &mut eklemeler)?;
        } else {
            let fonts = ana(kok, "fonts").ok_or(tr("styles.xml içinde fonts yok"))?;
            let p = fonts.range().start;
            eklemeler.push((p, p, format!("<numFmts count=\"{}\">{}</numFmts>", bicim_xml.len(), bicim_xml.concat())));
        }
    }
    eklemeler.sort_by_key(|e| e.0);
    let mut o = String::with_capacity(x.len() + 4096);
    let mut i = 0;
    for (a, b, m) in eklemeler {
        o.push_str(&x[i..a]);
        o.push_str(&m);
        i = b;
    }
    o.push_str(&x[i..]);
    Ok((o, eslesme))
}

/// Başlangıç etiketindeki count="…" değerini değiştirir (yoksa ekler).
fn count_yaz(etiket: &str, n: usize) -> String {
    if let Some(i) = etiket.find(" count=\"") {
        let j = etiket[i + 8..].find('"').map_or(etiket.len(), |j| i + 8 + j);
        format!("{} count=\"{n}\"{}", &etiket[..i], &etiket[j + 1..])
    } else {
        let son = if etiket.ends_with("/>") { etiket.len() - 2 } else { etiket.len() - 1 };
        format!("{} count=\"{n}\"{}", &etiket[..son], &etiket[son..])
    }
}

/// Paylaşılan metin tablosu (zengin metinler özgün XML'iyle).
struct Metinler<'a> {
    liste: Vec<String>,
    sozluk: HashMap<String, usize>,
    zengin: Option<&'a HashMap<Rc<str>, String>>,
    sayac: usize,
}

impl Metinler<'_> {
    fn sira(&mut self, m: &Rc<str>) -> usize {
        self.sayac += 1;
        if let Some(&i) = self.sozluk.get(&**m) {
            return i;
        }
        let xml = match self.zengin.and_then(|z| z.get(m)) {
            Some(x) => x.clone(),
            None => {
                let bosluk = if m.starts_with(' ') || m.ends_with(' ') || m.contains('\n') { " xml:space=\"preserve\"" } else { "" };
                format!("<si><t{bosluk}>{}</t></si>", xml_kac(m))
            }
        };
        self.liste.push(xml);
        self.sozluk.insert(m.to_string(), self.liste.len() - 1);
        self.liste.len() - 1
    }

    fn xml(&self) -> String {
        format!("<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<sst xmlns=\"{ANA}\" count=\"{}\" uniqueCount=\"{}\">{}</sst>", self.sayac, self.liste.len(), self.liste.concat())
    }
}

fn cols_xml(s: &Sayfa, xf: &[u32]) -> String {
    // Sütun enleri ve sütun biçemleri tek listede: her sütun ayrı ya da aralık.
    let mut sinirlar: Vec<u32> = s.sutun_en.keys().flat_map(|&c| [c, c + 1]).collect();
    for &(a, b, _) in &s.sutun_stil {
        sinirlar.push(a);
        sinirlar.push(b + 1);
    }
    if sinirlar.is_empty() {
        return String::new();
    }
    sinirlar.sort_unstable();
    sinirlar.dedup();
    let mut o = String::from("<cols>");
    for w in sinirlar.windows(2) {
        let (a, b) = (w[0], w[1] - 1);
        let en = s.sutun_en.get(&a).copied();
        if (a..=b).any(|c| s.sutun_en.get(&c).copied() != en) {
            continue;
        }
        let stil = s.sutun_stil.iter().find(|(x, y, _)| (*x..=*y).contains(&a)).map(|x| x.2);
        if en.is_none() && stil.is_none() {
            continue;
        }
        o.push_str(&format!("<col min=\"{}\" max=\"{}\"", a + 1, b + 1));
        match en {
            Some(e) if e <= 0.0 => o.push_str(" width=\"0\" hidden=\"1\" customWidth=\"1\""),
            Some(e) => o.push_str(&format!(" width=\"{}\" customWidth=\"1\"", formul::sayi_yaz(piksel_en(e), false))),
            None => o.push_str(&format!(" width=\"{}\"", formul::sayi_yaz(piksel_en(SUTUN_ENI), false))),
        }
        if let Some(st) = stil {
            o.push_str(&format!(" style=\"{}\"", xf.get(st as usize).copied().unwrap_or(0)));
        }
        o.push_str("/>");
    }
    o.push_str("</cols>");
    if o == "<cols></cols>" {
        String::new()
    } else {
        o
    }
}

fn sheetdata_xml(k: &Kitap, si: usize, xf: &[u32], metinler: &mut Metinler) -> String {
    let s = &k.sayfalar[si];
    let mut o = String::from("<sheetData>");
    let mut adresler: Vec<&Adres> = s.hucreler.keys().collect();
    adresler.sort();
    let mut satirlar: Vec<u32> = adresler.iter().map(|a| a.satir).chain(s.satir_boy.keys().copied()).chain(s.satir_stil.keys().copied()).collect();
    satirlar.sort_unstable();
    satirlar.dedup();
    let xf_al = |st: u32| xf.get(st as usize).copied().unwrap_or(0);
    let mut i = 0;
    for r in satirlar {
        o.push_str(&format!("<row r=\"{}\"", r + 1));
        if let Some(&st) = s.satir_stil.get(&r) {
            o.push_str(&format!(" s=\"{}\" customFormat=\"1\"", xf_al(st)));
        }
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
            let x = xf_al(h.stil);
            let st = if x != 0 { format!(" s=\"{x}\"") } else { String::new() };
            match &h.icerik {
                Icerik::Bos => o.push_str(&format!("<c r=\"{ref_}\"{st}/>")),
                Icerik::Sayi(n) => o.push_str(&format!("<c r=\"{ref_}\"{st}><v>{}</v></c>", sayi_dosya(*n))),
                Icerik::Metin(m) => {
                    let idx = metinler.sira(m);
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
    o
}

fn merge_xml(s: &Sayfa) -> String {
    if s.birlesik.is_empty() {
        return String::new();
    }
    let mut o = format!("<mergeCells count=\"{}\">", s.birlesik.len());
    for b in &s.birlesik {
        o.push_str(&format!("<mergeCell ref=\"{}\"/>", b.a1()));
    }
    o.push_str("</mergeCells>");
    o
}

fn pane_xml(s: &Sayfa) -> String {
    let (dy, dx) = s.donuk;
    if dy == 0 && dx == 0 {
        return String::new();
    }
    let sol_ust = Adres::yeni(dy + s.sol_ust.satir, dx + s.sol_ust.sutun).a1();
    let bolme = match (dx > 0, dy > 0) {
        (true, true) => "bottomRight",
        (true, false) => "topRight",
        _ => "bottomLeft",
    };
    let mut o = String::from("<pane");
    if dx > 0 {
        o.push_str(&format!(" xSplit=\"{dx}\""));
    }
    if dy > 0 {
        o.push_str(&format!(" ySplit=\"{dy}\""));
    }
    o.push_str(&format!(" topLeftCell=\"{sol_ust}\" activePane=\"{bolme}\" state=\"frozen\"/><selection pane=\"{bolme}\" activeCell=\"{0}\" sqref=\"{0}\"/>", s.imlec.a1()));
    o
}

fn dimension(s: &Sayfa) -> String {
    match s.kullanilan() {
        Some(a) => format!("<dimension ref=\"A1:{}\"/>", a.a1()),
        None => "<dimension ref=\"A1\"/>".into(),
    }
}

/// Sıfırdan sayfa XML'i.
fn sayfa_yaz(k: &Kitap, si: usize, xf: &[u32], metinler: &mut Metinler) -> String {
    let s = &k.sayfalar[si];
    let mut o = format!("<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<worksheet xmlns=\"{ANA}\" xmlns:r=\"{R}\">");
    let sigdir = if s.duzen.sigdir.is_some() { "<pageSetUpPr fitToPage=\"1\"/>" } else { "" };
    match s.sekme_rengi {
        Some(r) => o.push_str(&format!("<sheetPr><tabColor rgb=\"{}\"/>{sigdir}</sheetPr>", rgb(r))),
        None if !sigdir.is_empty() => o.push_str(&format!("<sheetPr>{sigdir}</sheetPr>")),
        None => {}
    }
    o.push_str(&dimension(s));
    o.push_str("<sheetViews><sheetView workbookViewId=\"0\"");
    if si == k.etkin {
        o.push_str(" tabSelected=\"1\"");
    }
    if !s.kilavuz {
        o.push_str(" showGridLines=\"0\"");
    }
    if s.sol_ust != Adres::default() && s.donuk == (0, 0) {
        o.push_str(&format!(" topLeftCell=\"{}\"", s.sol_ust.a1()));
    }
    let pane = pane_xml(s);
    if pane.is_empty() {
        o.push_str(&format!("><selection activeCell=\"{0}\" sqref=\"{0}\"/></sheetView></sheetViews>", s.imlec.a1()));
    } else {
        o.push_str(&format!(">{pane}</sheetView></sheetViews>"));
    }
    o.push_str("<sheetFormatPr defaultRowHeight=\"15\"/>");
    o.push_str(&cols_xml(s, xf));
    o.push_str(&sheetdata_xml(k, si, xf, metinler));
    o.push_str(&super::suzgec::xml(s));
    o.push_str(&merge_xml(s));
    o.push_str(&super::dogrulama::xml(s));
    o.push_str(&duzen_xml(&s.duzen).concat());
    o.push_str(&super::mini::extlst_xml(s, None));
    o.push_str("</worksheet>");
    o
}

/// CT_Worksheet öğe sırası (yeni öğeyi doğru yere koymak için).
const SAYFA_SIRASI: [&str; 39] = [
    "sheetPr", "dimension", "sheetViews", "sheetFormatPr", "cols", "sheetData", "sheetCalcPr", "sheetProtection", "protectedRanges", "scenarios", "autoFilter", "sortState", "dataConsolidate", "customSheetViews", "mergeCells", "phoneticPr",
    "conditionalFormatting", "dataValidations", "hyperlinks", "printOptions", "pageMargins", "pageSetup", "headerFooter", "rowBreaks", "colBreaks", "customProperties", "cellWatches", "ignoredErrors", "smartTags", "drawing",
    "legacyDrawing", "legacyDrawingHF", "drawingHF", "picture", "oleObjects", "controls", "webPublishItems", "tableParts", "extLst",
];

/// Özgün sayfa XML'inde hücreleri, sütunları, birleşikleri ve görünümü yeniler;
/// geri kalan her şey (koşullu biçim, doğrulama, çizim, koruma…) olduğu gibi kalır.
fn sayfa_yamala(k: &Kitap, si: usize, xml: &str, xf: &[u32], metinler: &mut Metinler) -> Option<String> {
    let s = &k.sayfalar[si];
    let d = Document::parse_with_options(xml, roxmltree::ParsingOptions { allow_dtd: false, nodes_limit: u32::MAX, ..Default::default() }).ok()?;
    let kok = d.root_element();
    // Önekli (x:worksheet) sayfalarda yeni öğeler önek ister: sıfırdan yazılır.
    if xml[kok.range()].starts_with("<") && xml[kok.range().start + 1..].split(|c: char| c.is_whitespace() || c == '>').next().is_some_and(|t| t.contains(':')) {
        return None;
    }
    let mut degisim: Vec<(usize, usize, String)> = Vec::new();
    let cocuklar: Vec<Node> = kok.children().filter(Node::is_element).collect();
    let bul = |ad: &str| cocuklar.iter().find(|n| n.tag_name().name() == ad).copied();
    // Yeni öğenin konumu: sırada kendinden sonra gelen ilk mevcut öğenin başı.
    let yer = |ad: &str| -> usize {
        let i = SAYFA_SIRASI.iter().position(|x| *x == ad).unwrap_or(0);
        for sonraki in &SAYFA_SIRASI[i + 1..] {
            if let Some(n) = bul(sonraki) {
                return n.range().start;
            }
        }
        xml[..kok.range().end].rfind("</").unwrap_or(kok.range().end)
    };
    let mut koy = |ad: &str, yeni: String| match bul(ad) {
        Some(n) => degisim.push((n.range().start, n.range().end, yeni)),
        None if !yeni.is_empty() => {
            let p = yer(ad);
            degisim.push((p, p, yeni));
        }
        None => {}
    };
    if s.mini_degisti {
        koy("extLst", super::mini::extlst_xml(s, bul("extLst").map(|n| (n, xml))));
    }
    koy("dimension", dimension(s));
    koy("cols", cols_xml(s, xf));
    koy("sheetData", sheetdata_xml(k, si, xf, metinler));
    koy("autoFilter", super::suzgec::xml(s));
    koy("mergeCells", merge_xml(s));
    if s.dogrulama_degisti {
        koy("dataValidations", super::dogrulama::xml(s));
    }
    if s.duzen.degisti {
        let [secenek, kenar, kurulum, bilgi] = duzen_xml(&s.duzen);
        koy("printOptions", secenek);
        koy("pageMargins", kenar);
        koy("pageSetup", kurulum);
        koy("headerFooter", bilgi);
        // Sayfaya sığdır: sheetPr/pageSetUpPr.
        let sigdir = if s.duzen.sigdir.is_some() { "<pageSetUpPr fitToPage=\"1\"/>" } else { "" };
        match bul("sheetPr") {
            Some(pr) => {
                if let Some(eski) = pr.children().find(|n| n.tag_name().name() == "pageSetUpPr") {
                    degisim.push((eski.range().start, eski.range().end, sigdir.to_string()));
                } else if !sigdir.is_empty() {
                    let govde = &xml[pr.range()];
                    if govde.ends_with("/>") {
                        degisim.push((pr.range().end - 2, pr.range().end, format!(">{sigdir}</sheetPr>")));
                    } else {
                        let p = pr.range().start + govde.rfind("</").unwrap_or(govde.len());
                        degisim.push((p, p, sigdir.to_string()));
                    }
                }
            }
            None if !sigdir.is_empty() => {
                let p = yer("sheetPr");
                degisim.push((p, p, format!("<sheetPr>{sigdir}</sheetPr>")));
            }
            None => {}
        }
    }
    // Sekme rengi
    if let Some(pr) = bul("sheetPr") {
        let tc = hepsi(pr, "tabColor").next();
        match (tc, s.sekme_rengi) {
            (Some(t), None) => degisim.push((t.range().start, t.range().end, String::new())),
            _ => {}
        }
    }
    // Görünüm: tabSelected, showGridLines, topLeftCell ve dondurma.
    if let Some(v) = bul("sheetViews").and_then(|v| hepsi(v, "sheetView").next()) {
        let r = v.range();
        let govde = &xml[r.clone()];
        let bas_son = govde.find('>')? + 1;
        let kapali = govde[..bas_son].ends_with("/>");
        let mut etiket = String::from("<sheetView");
        for a in v.attributes() {
            if matches!(a.name(), "tabSelected" | "showGridLines" | "topLeftCell") {
                continue;
            }
            let ad = match a.namespace() {
                Some(ns) if ns != ANA => {
                    let on = v.lookup_prefix(ns).unwrap_or("");
                    if on.is_empty() { a.name().to_string() } else { format!("{on}:{}", a.name()) }
                }
                _ => a.name().to_string(),
            };
            etiket.push_str(&format!(" {ad}=\"{}\"", xml_kac(a.value())));
        }
        if si == k.etkin {
            etiket.push_str(" tabSelected=\"1\"");
        }
        if !s.kilavuz {
            etiket.push_str(" showGridLines=\"0\"");
        }
        if s.sol_ust != Adres::default() && s.donuk == (0, 0) {
            etiket.push_str(&format!(" topLeftCell=\"{}\"", s.sol_ust.a1()));
        }
        // Dondurma değiştiyse bölme ve seçim yeniden yazılır.
        let eski_pane = hepsi(v, "pane").next();
        let eski_donuk = eski_pane.filter(|p| p.attribute("state").is_some_and(|st| st.starts_with("frozen"))).map(|p| {
            let n = |a: &str| p.attribute(a).and_then(|x| x.parse::<f64>().ok()).unwrap_or(0.0) as u32;
            (n("ySplit"), n("xSplit"))
        });
        let ic = if eski_donuk.unwrap_or((0, 0)) != s.donuk {
            let p = pane_xml(s);
            if p.is_empty() {
                format!("<selection activeCell=\"{0}\" sqref=\"{0}\"/>", s.imlec.a1())
            } else {
                p
            }
        } else if kapali {
            String::new()
        } else {
            govde[bas_son..govde.rfind("</")?].to_string()
        };
        let on = govde[1..].split(|c: char| c.is_whitespace() || c == '>' || c == '/').next().unwrap_or("sheetView").to_string();
        let _ = on;
        degisim.push((r.start, r.end, if ic.is_empty() { format!("{etiket}/>") } else { format!("{etiket}>{ic}</sheetView>") }));
    }
    degisim.sort_by_key(|x| (x.0, x.1));
    let mut o = String::with_capacity(xml.len() + 1024);
    let mut i = 0;
    for (a, b, m) in degisim {
        if a < i {
            continue;
        }
        o.push_str(&xml[i..a]);
        o.push_str(&m);
        i = b;
    }
    o.push_str(&xml[i..]);
    Some(o)
}

fn sayi_dosya(n: f64) -> String {
    if n.fract() == 0.0 && n.abs() < 1e15 {
        format!("{}", n as i64)
    } else {
        format!("{n}")
    }
}

pub fn yaz<Y: Write + Seek>(k: &Kitap, yazici: Y) -> Sonuc<()> {
    match &k.ozgun {
        Some(oz) => yaz_korumali(k, oz, yazici),
        None => yaz_sifirdan(k, yazici),
    }
}

fn zip_yaz<Y: Write + Seek>(yazici: Y, parcalar: Vec<(String, Vec<u8>)>) -> Sonuc<()> {
    let hata = |e: &dyn std::fmt::Display| trf("XLSX yazılamadı: {}", &[&e]);
    let mut zip = zip::ZipWriter::new(yazici);
    let secenek = zip::write::FileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    for (ad, icerik) in parcalar {
        zip.start_file(ad, secenek).map_err(|e| hata(&e))?;
        zip.write_all(&icerik).map_err(|e| hata(&e))?;
    }
    zip.finish().map_err(|e| hata(&e))?;
    Ok(())
}

fn yaz_sifirdan<Y: Write + Seek>(k: &Kitap, yazici: Y) -> Sonuc<()> {
    let mut parcalar: Vec<(String, String)> = Vec::new();
    let mut metinler = Metinler { liste: Vec::new(), sozluk: HashMap::new(), zengin: None, sayac: 0 };
    let xf: Vec<u32> = (0..k.stiller.len() as u32).collect();
    let mut ekler: Dosyalar = HashMap::new();
    let mut ek_sira: Vec<String> = Vec::new();
    let mut ek_turler: Vec<String> = Vec::new();
    let mut py = PivotYazimi { sonraki_id: 1, ..Default::default() };
    for i in 0..k.sayfalar.len() {
        let yol = format!("xl/worksheets/sheet{}.xml", i + 1);
        let (xml, turler) = cizimleri_bagla(k, i, &yol, sayfa_yaz(k, i, &xf, &mut metinler), &mut ekler, &mut ek_sira);
        ek_turler.extend(turler);
        let (xml, turler) = yorumlari_bagla(k, i, &yol, xml, &mut ekler, &mut ek_sira, true);
        ek_turler.extend(turler);
        ek_turler.extend(pivotlari_bagla(k, i, &yol, &mut ekler, &mut ek_sira, &mut py));
        parcalar.push((yol, xml));
    }
    parcalar.push(("xl/sharedStrings.xml".into(), metinler.xml()));
    parcalar.push(("xl/styles.xml".into(), stiller_yaz(k)));

    let mut cw = format!("<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<workbook xmlns=\"{ANA}\" xmlns:r=\"{R}\"><workbookPr/><bookViews><workbookView activeTab=\"{}\"/></bookViews><sheets>", k.etkin);
    let mut rels = String::from("<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">");
    let mut tur = String::from(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\"><Default Extension=\"rels\" ContentType=\"application/vnd.openxmlformats-package.relationships+xml\"/><Default Extension=\"xml\" ContentType=\"application/xml\"/><Override PartName=\"/xl/workbook.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml\"/><Override PartName=\"/xl/styles.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.spreadsheetml.styles+xml\"/><Override PartName=\"/xl/sharedStrings.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.spreadsheetml.sharedStrings+xml\"/><Override PartName=\"/docProps/core.xml\" ContentType=\"application/vnd.openxmlformats-package.core-properties+xml\"/><Override PartName=\"/docProps/app.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.extended-properties+xml\"/>",
    );
    for (i, s) in k.sayfalar.iter().enumerate() {
        let durum = match s.gizli {
            1 => " state=\"hidden\"",
            2 => " state=\"veryHidden\"",
            _ => "",
        };
        cw.push_str(&format!("<sheet name=\"{}\" sheetId=\"{}\"{durum} r:id=\"rId{}\"/>", xml_kac(&s.ad), i + 1, i + 1));
        rels.push_str(&format!(
            "<Relationship Id=\"rId{}\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet\" Target=\"worksheets/sheet{}.xml\"/>",
            i + 1,
            i + 1
        ));
        tur.push_str(&format!("<Override PartName=\"/xl/worksheets/sheet{}.xml\" ContentType=\"{SAYFA_TURU}\"/>", i + 1));
    }
    let n = k.sayfalar.len();
    cw.push_str("</sheets>");
    let adlar = yazdirma_adlari(k);
    if !adlar.is_empty() {
        cw.push_str(&format!("<definedNames>{adlar}</definedNames>"));
    }
    cw.push_str("<calcPr calcId=\"191029\" fullCalcOnLoad=\"1\"/>");
    if !py.onbellekler.is_empty() {
        cw.push_str("<pivotCaches>");
        for (id, yol) in &py.onbellekler {
            cw.push_str(&format!("<pivotCache cacheId=\"{id}\" r:id=\"rIdPv{id}\"/>"));
            rels.push_str(&format!("<Relationship Id=\"rIdPv{id}\" Type=\"{R}/pivotCacheDefinition\" Target=\"{}\"/>", yol.trim_start_matches("xl/")));
        }
        cw.push_str("</pivotCaches>");
    }
    cw.push_str("</workbook>");
    rels.push_str(&format!(
        "<Relationship Id=\"rId{}\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles\" Target=\"styles.xml\"/><Relationship Id=\"rId{}\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/sharedStrings\" Target=\"sharedStrings.xml\"/></Relationships>",
        n + 1,
        n + 2
    ));
    tur.push_str(&ek_turler.concat());
    tur.push_str("</Types>");
    let simdi = chrono::Utc::now().format("%Y-%m-%dT%H:%M:%SZ");
    let cekirdek = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<cp:coreProperties xmlns:cp=\"http://schemas.openxmlformats.org/package/2006/metadata/core-properties\" xmlns:dc=\"http://purl.org/dc/elements/1.1/\" xmlns:dcterms=\"http://purl.org/dc/terms/\" xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\"><dc:creator>Yazıt</dc:creator><dcterms:created xsi:type=\"dcterms:W3CDTF\">{simdi}</dcterms:created><dcterms:modified xsi:type=\"dcterms:W3CDTF\">{simdi}</dcterms:modified></cp:coreProperties>"
    );
    let uygulama = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<Properties xmlns=\"http://schemas.openxmlformats.org/officeDocument/2006/extended-properties\"><Application>Yazıt</Application></Properties>".to_string();
    let kok_rels = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\"><Relationship Id=\"rId1\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument\" Target=\"xl/workbook.xml\"/><Relationship Id=\"rId2\" Type=\"http://schemas.openxmlformats.org/package/2006/relationships/metadata/core-properties\" Target=\"docProps/core.xml\"/><Relationship Id=\"rId3\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/extended-properties\" Target=\"docProps/app.xml\"/></Relationships>".to_string();
    let mut hepsi_: Vec<(String, String)> = vec![
        ("[Content_Types].xml".into(), tur),
        ("_rels/.rels".into(), kok_rels),
        ("docProps/core.xml".into(), cekirdek),
        ("docProps/app.xml".into(), uygulama),
        ("xl/workbook.xml".into(), cw),
        ("xl/_rels/workbook.xml.rels".into(), rels),
    ];
    hepsi_.extend(parcalar);
    let mut hepsi_: Vec<(String, Vec<u8>)> = hepsi_.into_iter().map(|(a, b)| (a, b.into_bytes())).collect();
    hepsi_.extend(ek_sira.into_iter().filter_map(|y| ekler.remove(&y).map(|b| (y, b))));
    zip_yaz(yazici, hepsi_)
}

const SAYFA_TURU: &str = "application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml";
const SAYFA_ILISKISI: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet";

/// Açılan paketi koruyarak yazar: hücreler, biçemler, paylaşılan metinler ve
/// sayfa listesi yenilenir; çizimler, grafikler, resimler, koşullu biçimler,
/// doğrulamalar, korumalar, tanımlı adlar… olduğu gibi kalır.
fn yaz_korumali<Y: Write + Seek>(k: &Kitap, oz: &OzgunPaket, yazici: Y) -> Sonuc<()> {
    let mut dosyalar: HashMap<String, Vec<u8>> = oz.dosyalar.iter().cloned().collect();
    let mut sira: Vec<String> = oz.dosyalar.iter().map(|(a, _)| a.clone()).collect();
    let metin = |d: &HashMap<String, Vec<u8>>, ad: &str| d.get(ad).map(|b| String::from_utf8_lossy(b).trim_start_matches('\u{feff}').to_string());
    let calisma_yolu = iliskiler(&dosyalar, "").into_values().find(|(_, t, _)| t == "officeDocument").map(|(h, ..)| h).unwrap_or_else(|| "xl/workbook.xml".into());
    let (calisma_dizini, calisma_adi) = calisma_yolu.rsplit_once('/').unwrap_or(("", &calisma_yolu));
    let rels_yolu = format!("{calisma_dizini}/_rels/{calisma_adi}.rels");
    let wrels = iliskiler(&dosyalar, &calisma_yolu);
    let tur_yolu = |t: &str| wrels.values().find(|(_, tt, _)| tt == t).map(|(h, ..)| h.clone());

    // Biçemler
    let stil_yolu = tur_yolu("styles");
    let xf: Vec<u32> = match stil_yolu.as_ref().and_then(|y| metin(&dosyalar, y)) {
        Some(x) => {
            let (yeni, xf) = stilleri_ekle(k, oz, &x)?;
            dosyalar.insert(stil_yolu.clone().unwrap(), yeni.into_bytes());
            xf
        }
        None => return yaz_sifirdan(k, yazici),
    };

    // Sayfalar
    let mut metinler = Metinler { liste: Vec::new(), sozluk: HashMap::new(), zengin: Some(&oz.metinler), sayac: 0 };
    let wb = metin(&dosyalar, &calisma_yolu).ok_or("workbook.xml yok")?;
    let wd = Document::parse(&wb).map_err(|e| format!("workbook.xml bozuk: {e}"))?;
    // Özgün sayfalar: yol → (sheetId, özgün sıra).
    let mut ozgun_sayfalar: HashMap<String, (String, usize)> = HashMap::new();
    let mut azami_id = 0u32;
    if let Some(sh) = ana(wd.root_element(), "sheets") {
        for (i, n) in hepsi(sh, "sheet").enumerate() {
            let id = n.attribute("sheetId").unwrap_or("0").to_string();
            azami_id = azami_id.max(id.parse().unwrap_or(0));
            if let Some((h, ..)) = r_id(n).and_then(|r| wrels.get(r)) {
                ozgun_sayfalar.insert(h.clone(), (id, i));
            }
        }
    }
    let mut yeni_rels: Vec<(String, String)> = Vec::new(); // (rId, hedef)
    let mut py = PivotYazimi {
        sonraki_id: ana(wd.root_element(), "pivotCaches").map_or(0, |pc| hepsi(pc, "pivotCache").filter_map(|n| n.attribute("cacheId")?.parse::<u32>().ok()).max().unwrap_or(0)) + 1,
        ..Default::default()
    };
    let mut sayfa_satirlari = String::new();
    let mut kullanilan_yollar: Vec<String> = Vec::new();
    let mut eski_sira_yeni: HashMap<usize, usize> = HashMap::new();
    let mut azami_rid = wrels.keys().filter_map(|r| r.trim_start_matches("rId").parse::<u32>().ok()).max().unwrap_or(0);
    let mut yeni_tur: Vec<String> = Vec::new();
    for (i, s) in k.sayfalar.iter().enumerate() {
        let ozgun = s.ozgun.as_ref().filter(|o| ozgun_sayfalar.contains_key(&o.yol) && !kullanilan_yollar.contains(&o.yol));
        let (yol, rid, id) = match ozgun {
            Some(o) => {
                let (id, eski) = &ozgun_sayfalar[&o.yol];
                eski_sira_yeni.insert(*eski, i);
                let xml = sayfa_yamala(k, i, &o.xml, &xf, &mut metinler).unwrap_or_else(|| sayfa_yaz(k, i, &xf, &mut metinler));
                let (xml, turler) = cizimleri_bagla(k, i, &o.yol, xml, &mut dosyalar, &mut sira);
                yeni_tur.extend(turler);
                let (xml, turler) = yorumlari_bagla(k, i, &o.yol, xml, &mut dosyalar, &mut sira, false);
                yeni_tur.extend(turler);
                yeni_tur.extend(pivotlari_bagla(k, i, &o.yol, &mut dosyalar, &mut sira, &mut py));
                dosyalar.insert(o.yol.clone(), xml.into_bytes());
                (o.yol.clone(), oz.sayfa_rid.get(&o.yol).cloned().unwrap_or_default(), id.clone())
            }
            None => {
                let mut n = 1;
                let yol = loop {
                    let y = format!("{calisma_dizini}/worksheets/sheet{n}.xml");
                    if !dosyalar.contains_key(&y) {
                        break y;
                    }
                    n += 1;
                };
                azami_rid += 1;
                azami_id += 1;
                let rid = format!("rId{azami_rid}");
                let xml = sayfa_yaz(k, i, &xf, &mut metinler);
                sira.push(yol.clone());
                let (xml, turler) = cizimleri_bagla(k, i, &yol, xml, &mut dosyalar, &mut sira);
                yeni_tur.extend(turler);
                let (xml, turler) = yorumlari_bagla(k, i, &yol, xml, &mut dosyalar, &mut sira, true);
                yeni_tur.extend(turler);
                yeni_tur.extend(pivotlari_bagla(k, i, &yol, &mut dosyalar, &mut sira, &mut py));
                dosyalar.insert(yol.clone(), xml.into_bytes());
                yeni_rels.push((rid.clone(), format!("worksheets/sheet{n}.xml")));
                yeni_tur.push(format!("<Override PartName=\"/{yol}\" ContentType=\"{SAYFA_TURU}\"/>"));
                (yol, rid, azami_id.to_string())
            }
        };
        kullanilan_yollar.push(yol);
        let durum = match s.gizli {
            1 => " state=\"hidden\"",
            2 => " state=\"veryHidden\"",
            _ => "",
        };
        sayfa_satirlari.push_str(&format!("<sheet name=\"{}\" sheetId=\"{id}\"{durum} r:id=\"{rid}\"/>", xml_kac(&s.ad)));
    }
    // Silinen sayfalar: parçası, ilişkileri ve türü kalkar.
    let silinen: Vec<String> = ozgun_sayfalar.keys().filter(|y| !kullanilan_yollar.contains(y)).cloned().collect();
    let mut kaldirilan: Vec<String> = silinen.clone();
    // Hesap zinciri artık geçersiz.
    if let Some(cc) = tur_yolu("calcChain") {
        kaldirilan.push(cc);
    }
    // Yerini yenisi alan pivotların artık hiçbir tablonun kullanmadığı önbellekleri.
    let tablolar: Vec<String> = dosyalar.keys().filter(|y| y.contains("pivotTables/") && y.ends_with(".xml") && !y.contains("/_rels/")).cloned().collect();
    let kullanilan_onbellek: Vec<String> = tablolar.iter().flat_map(|t| iliskiler(&dosyalar, t).into_values().filter(|(_, tt, _)| tt == "pivotCacheDefinition").map(|(h, ..)| h)).collect();
    for c in py.eski_onbellekler.iter().filter(|c| !kullanilan_onbellek.contains(c)) {
        kaldirilan.extend(iliskiler(&dosyalar, c).into_values().filter(|(_, t, dis)| !dis && t == "pivotCacheRecords").map(|(h, ..)| h));
        kaldirilan.push(c.clone());
    }
    for y in &kaldirilan {
        dosyalar.remove(y);
        let (d, a) = y.rsplit_once('/').unwrap_or(("", y));
        dosyalar.remove(&format!("{d}/_rels/{a}.rels"));
    }
    // Paylaşılan metinler
    let ss_yolu = match tur_yolu("sharedStrings") {
        Some(y) => y,
        None => {
            azami_rid += 1;
            yeni_rels.push((format!("rId{azami_rid}"), "sharedStrings.xml".into()));
            yeni_tur.push("<Override PartName=\"/xl/sharedStrings.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.spreadsheetml.sharedStrings+xml\"/>".into());
            let y = format!("{calisma_dizini}/sharedStrings.xml");
            sira.push(y.clone());
            y
        }
    };
    dosyalar.insert(ss_yolu, metinler.xml().into_bytes());

    // workbook.xml: sayfa listesi, etkin sekme, tanımlı adların sayfa sırası, tam hesap.
    let kok = wd.root_element();
    let mut degisim: Vec<(usize, usize, String)> = Vec::new();
    if let Some(sh) = ana(kok, "sheets") {
        degisim.push((sh.range().start, sh.range().end, format!("<sheets>{sayfa_satirlari}</sheets>")));
    }
    let gorunur_etkin = k.etkin;
    if let Some(bv) = ana(kok, "bookViews").and_then(|b| ana(b, "workbookView")) {
        let r = bv.range();
        let govde = &wb[r.clone()];
        let son = govde.find('>').unwrap_or(govde.len() - 1) + 1;
        let mut etiket = String::from("<workbookView");
        for a in bv.attributes() {
            if matches!(a.name(), "activeTab" | "firstSheet") {
                continue;
            }
            let ad = match a.namespace() {
                Some(ns) if ns != ANA => {
                    let on = bv.lookup_prefix(ns).unwrap_or("");
                    if on.is_empty() { a.name().to_string() } else { format!("{on}:{}", a.name()) }
                }
                _ => a.name().to_string(),
            };
            etiket.push_str(&format!(" {ad}=\"{}\"", xml_kac(a.value())));
        }
        etiket.push_str(&format!(" activeTab=\"{gorunur_etkin}\""));
        let kapanis = if govde[..son].ends_with("/>") { "/>" } else { ">" };
        degisim.push((r.start, r.start + son, format!("{etiket}{kapanis}")));
    }
    let adlar = yazdirma_adlari(k);
    if let Some(dn) = ana(kok, "definedNames") {
        let mut o = String::from("<definedNames>");
        for n in hepsi(dn, "definedName") {
            let ham = &wb[n.range()];
            // Kullanıcı adları ve yazdırma adları modelden yeniden yazılır.
            if n.attribute("localSheetId").is_some() && matches!(n.attribute("name"), Some("_xlnm.Print_Area" | "_xlnm.Print_Titles")) {
                continue;
            }
            if !n.attribute("name").unwrap_or("").starts_with("_xlnm.") {
                continue;
            }
            match n.attribute("localSheetId").and_then(|v| v.parse::<usize>().ok()) {
                Some(eski) => {
                    let Some(yeni) = eski_sira_yeni.get(&eski) else { continue };
                    o.push_str(&ham.replacen(&format!("localSheetId=\"{eski}\""), &format!("localSheetId=\"{yeni}\""), 1));
                }
                None => o.push_str(ham),
            }
        }
        o.push_str(&adlar);
        o.push_str("</definedNames>");
        degisim.push((dn.range().start, dn.range().end, if o == "<definedNames></definedNames>" { String::new() } else { o }));
    } else if !adlar.is_empty() {
        if let Some(sh) = ana(kok, "sheets") {
            degisim.push((sh.range().end, sh.range().end, format!("<definedNames>{adlar}</definedNames>")));
        }
    }
    match ana(kok, "calcPr") {
        Some(cp) => {
            let r = cp.range();
            let govde = &wb[r.clone()];
            if !govde.contains("fullCalcOnLoad") {
                let son = govde.find("/>").or_else(|| govde.find('>')).unwrap_or(govde.len());
                degisim.push((r.start + son, r.start + son, " fullCalcOnLoad=\"1\"".into()));
            }
        }
        None => {
            // calcPr, definedNames'ten (ya da sheets'ten) sonra gelir.
            let sonra = ana(kok, "definedNames").or_else(|| ana(kok, "sheets"));
            if let Some(n) = sonra {
                degisim.push((n.range().end, n.range().end, "<calcPr fullCalcOnLoad=\"1\"/>".into()));
            }
        }
    }
    // Yeni pivot önbellekleri: workbook'ta pivotCaches (calcPr, oleSize, customWorkbookViews'ten sonra).
    let pc_eski = ana(kok, "pivotCaches");
    if !py.onbellekler.is_empty() || pc_eski.is_some() {
        let mut kayit = String::new();
        if let Some(pc) = pc_eski {
            for n in hepsi(pc, "pivotCache") {
                if r_id(n).and_then(|r| wrels.get(r)).is_some_and(|(h, _, dis)| !dis && kaldirilan.contains(h)) {
                    continue;
                }
                kayit.push_str(&wb[n.range()]);
            }
        }
        for (id, yol) in &py.onbellekler {
            azami_rid += 1;
            let rid = format!("rId{azami_rid}");
            kayit.push_str(&format!("<pivotCache cacheId=\"{id}\" r:id=\"{rid}\"/>"));
            let hedef = match yol.strip_prefix(&format!("{calisma_dizini}/")) {
                Some(g) if !calisma_dizini.is_empty() => g.to_string(),
                _ => format!("/{yol}"),
            };
            yeni_rels.push((rid, hedef));
        }
        match pc_eski {
            Some(pc) => degisim.push((pc.range().start, pc.range().end, if kayit.is_empty() { String::new() } else { format!("<pivotCaches>{kayit}</pivotCaches>") })),
            None => {
                let sonra = ["customWorkbookViews", "oleSize", "calcPr"].iter().find_map(|a| ana(kok, a)).or_else(|| ana(kok, "definedNames")).or_else(|| ana(kok, "sheets"));
                if let Some(n) = sonra {
                    degisim.push((n.range().end, n.range().end, format!("<pivotCaches>{kayit}</pivotCaches>")));
                }
            }
        }
    }
    degisim.sort_by_key(|x| x.0);
    let mut yeni_wb = String::with_capacity(wb.len() + 1024);
    let mut i = 0;
    for (a, b, m) in degisim {
        if a < i {
            continue;
        }
        yeni_wb.push_str(&wb[i..a]);
        yeni_wb.push_str(&m);
        i = b;
    }
    yeni_wb.push_str(&wb[i..]);
    dosyalar.insert(calisma_yolu.clone(), yeni_wb.into_bytes());

    // workbook ilişkileri: silinenler çıkar, yeniler eklenir.
    let rx = metin(&dosyalar, &rels_yolu).unwrap_or_default();
    let mut yeni_rx = String::from("<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">");
    if let Ok(rd) = Document::parse(&rx) {
        for r in rd.root_element().children().filter(Node::is_element) {
            let id = r.attribute("Id").unwrap_or("");
            if wrels.get(id).is_some_and(|(h, _, dis)| !dis && kaldirilan.contains(h)) {
                continue;
            }
            yeni_rx.push_str(&rx[r.range()]);
        }
    }
    for (rid, hedef) in &yeni_rels {
        let tur = if hedef.starts_with("worksheets/") {
            SAYFA_ILISKISI.to_string()
        } else if hedef.contains("pivotCache/") {
            format!("{R}/pivotCacheDefinition")
        } else {
            "http://schemas.openxmlformats.org/officeDocument/2006/relationships/sharedStrings".to_string()
        };
        yeni_rx.push_str(&format!("<Relationship Id=\"{rid}\" Type=\"{tur}\" Target=\"{hedef}\"/>"));
    }
    yeni_rx.push_str("</Relationships>");
    dosyalar.insert(rels_yolu, yeni_rx.into_bytes());

    // İçerik türleri
    if let Some(ct) = metin(&dosyalar, "[Content_Types].xml") {
        if let Ok(cd) = Document::parse(&ct) {
            let mut o = String::from("<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\">");
            // Yeni eklenenler aynı parçanın eski kaydının yerini alır.
            let yeni_parcalar: Vec<String> = yeni_tur.iter().filter_map(|t| t.split("PartName=\"").nth(1)?.split('"').next().map(str::to_string)).collect();
            for n in cd.root_element().children().filter(Node::is_element) {
                if n.attribute("PartName").is_some_and(|p| yeni_parcalar.iter().any(|y| y == p)) {
                    continue;
                }
                // Silinen parçaların (sayfalar, yerini yenisi alan pivotlar) türü de çıkar.
                if n.attribute("PartName").is_some_and(|p| kaldirilan.iter().any(|y| p.trim_start_matches('/') == y) || !dosyalar.contains_key(p.trim_start_matches('/'))) {
                    continue;
                }
                o.push_str(&ct[n.range()]);
            }
            o.push_str(&yeni_tur.concat());
            o.push_str("</Types>");
            dosyalar.insert("[Content_Types].xml".into(), o.into_bytes());
        }
    }
    let parcalar: Vec<(String, Vec<u8>)> = sira.into_iter().filter_map(|a| dosyalar.remove(&a).map(|b| (a, b))).collect();
    zip_yaz(yazici, parcalar)
}

// ------------------------------------------------------------------ eklenen çizimler

const CIZIM_TURU: &str = "application/vnd.openxmlformats-officedocument.drawing+xml";
const GRAFIK_TURU: &str = "application/vnd.openxmlformats-officedocument.drawingml.chart+xml";
const XDR: &str = "http://schemas.openxmlformats.org/drawingml/2006/spreadsheetDrawing";
const A_NS: &str = "http://schemas.openxmlformats.org/drawingml/2006/main";

fn bos_yol(d: &Dosyalar, kalip: impl Fn(u32) -> String) -> String {
    (1..).map(kalip).find(|y| !d.contains_key(y)).unwrap_or_default()
}

/// `$A$2` biçiminde mutlak başvuru.
fn mutlak(a: Adres) -> String {
    let s = a.a1();
    let i = s.find(|c: char| c.is_ascii_digit()).unwrap_or(s.len());
    format!("${}${}", &s[..i], &s[i..])
}

fn sayfa_basvurusu(ad: &str, bas: Adres, son: Adres) -> String {
    let ad = format!("'{}'", ad.replace('\'', "''"));
    if bas == son {
        format!("{ad}!{}", mutlak(bas))
    } else {
        format!("{ad}!{}:{}", mutlak(bas), mutlak(son))
    }
}

/// Kökün altında `ad` öğesini CT_Worksheet sırasındaki yerine koyar.
fn oge_ekle(xml: &str, ad: &str, oge: &str) -> String {
    let Ok(d) = Document::parse_with_options(xml, roxmltree::ParsingOptions { allow_dtd: false, nodes_limit: u32::MAX, ..Default::default() }) else { return xml.to_string() };
    let kok = d.root_element();
    let i = SAYFA_SIRASI.iter().position(|x| *x == ad).unwrap_or(0);
    let konum = kok
        .children()
        .filter(Node::is_element)
        .find(|n| SAYFA_SIRASI.iter().position(|x| *x == n.tag_name().name()).is_some_and(|j| j > i))
        .map(|n| n.range().start)
        .unwrap_or_else(|| xml[..kok.range().end].rfind("</").unwrap_or(kok.range().end));
    format!("{}{oge}{}", &xml[..konum], &xml[konum..])
}

/// İlişki dosyasına kayıt ekler (yoksa oluşturur).
fn iliski_ekle(d: &mut Dosyalar, sira: &mut Vec<String>, yol: &str, kayit: &str) {
    let x = metin_al(d, yol).unwrap_or_default();
    let yeni = match x.rfind("</Relationships>") {
        Some(p) => format!("{}{kayit}{}", &x[..p], &x[p..]),
        None => {
            sira.push(yol.to_string());
            format!("<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">{kayit}</Relationships>")
        }
    };
    d.insert(yol.to_string(), yeni.into_bytes());
}

/// Yazıt'ta eklenen grafik ve resimleri pakete yazar ve sayfaya bağlar.
/// Sayfada çizim parçası varsa yeniler onun sonuna eklenir. (Yeni sayfa XML'i, yeni içerik türleri.)
fn cizimleri_bagla(k: &Kitap, si: usize, sayfa_yolu: &str, mut xml: String, d: &mut Dosyalar, sira: &mut Vec<String>) -> (String, Vec<String>) {
    use crate::sunum::model::Tur;
    use crate::sunum::pptx::{grafik_xml, GrafikKaynak};
    use super::model::YeniCizim;
    let s = &k.sayfalar[si];
    if !s.cizimler.iter().any(|c| c.yeni.is_some()) {
        return (xml, Vec::new());
    }
    let mut turler = Vec::new();
    let (sd, sa) = sayfa_yolu.rsplit_once('/').unwrap_or(("", sayfa_yolu));
    let srels = format!("{sd}/_rels/{sa}.rels");
    let mevcut = Document::parse(&xml)
        .ok()
        .and_then(|doc| doc.root_element().children().find(|n| n.has_tag_name((ANA, "drawing"))).and_then(r_id).map(str::to_string))
        .and_then(|rid| iliskiler(d, sayfa_yolu).get(&rid).map(|(h, ..)| h.clone()))
        .filter(|y| d.contains_key(y));
    let cizim_yolu = mevcut.clone().unwrap_or_else(|| bos_yol(d, |n| format!("xl/drawings/drawing{n}.xml")));
    let (cd, ca) = cizim_yolu.rsplit_once('/').unwrap_or(("", &cizim_yolu));
    let crels = format!("{cd}/_rels/{ca}.rels");
    let eski_rels = metin_al(d, &crels).unwrap_or_default();
    let mut rid_no = 0;
    let mut yeni_rid = || loop {
        rid_no += 1;
        let r = format!("rIdYzt{rid_no}");
        if !eski_rels.contains(&format!("\"{r}\"")) {
            break r;
        }
    };
    let mut kayitlar = String::new();
    let mut capalar = String::new();
    for (i, c) in s.cizimler.iter().enumerate().filter(|(_, c)| c.yeni.is_some()) {
        let rid = yeni_rid();
        let kimlik = 5000 + i;
        let govde = match (c.yeni, c.nesneler.first().map(|n| &n.tur)) {
            (Some(YeniCizim::Grafik { veri, baslikli, kategorili }), Some(Tur::Grafik(g))) => {
                let ilk_satir = veri.bas.satir + u32::from(baslikli);
                let kaynak = GrafikKaynak {
                    kategori: kategorili.then(|| sayfa_basvurusu(&s.ad, Adres::yeni(ilk_satir, veri.bas.sutun), Adres::yeni(veri.son.satir, veri.bas.sutun))),
                    seriler: super::nesne::seri_sutunlari(k, si, veri, baslikli, kategorili)
                        .into_iter()
                        .map(|c| {
                            (
                                baslikli.then(|| sayfa_basvurusu(&s.ad, Adres::yeni(veri.bas.satir, c), Adres::yeni(veri.bas.satir, c))),
                                sayfa_basvurusu(&s.ad, Adres::yeni(ilk_satir, c), Adres::yeni(veri.son.satir, c)),
                            )
                        })
                        .collect(),
                };
                let yol = bos_yol(d, |n| format!("xl/charts/chart{n}.xml"));
                d.insert(yol.clone(), grafik_xml(g, Some(&kaynak)).into_bytes());
                sira.push(yol.clone());
                turler.push(format!("<Override PartName=\"/{yol}\" ContentType=\"{GRAFIK_TURU}\"/>"));
                kayitlar.push_str(&format!("<Relationship Id=\"{rid}\" Type=\"{R}/chart\" Target=\"../charts/{}\"/>", yol.rsplit('/').next().unwrap_or("")));
                format!(
                    r#"<xdr:graphicFrame macro=""><xdr:nvGraphicFramePr><xdr:cNvPr id="{kimlik}" name="Grafik {kimlik}"/><xdr:cNvGraphicFramePr/></xdr:nvGraphicFramePr><xdr:xfrm><a:off x="0" y="0"/><a:ext cx="0" cy="0"/></xdr:xfrm><a:graphic><a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/chart"><c:chart xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart" r:id="{rid}"/></a:graphicData></a:graphic></xdr:graphicFrame>"#
                )
            }
            (_, Some(Tur::Resim(r, _))) => {
                let uzanti = if r.uzanti == "jpeg" { "jpeg" } else { r.uzanti.as_str() };
                let yol = bos_yol(d, |n| format!("xl/media/yazit-resim{n}.{uzanti}"));
                d.insert(yol.clone(), r.bayt.clone());
                sira.push(yol.clone());
                turler.push(format!("<Override PartName=\"/{yol}\" ContentType=\"image/{uzanti}\"/>"));
                kayitlar.push_str(&format!("<Relationship Id=\"{rid}\" Type=\"{R}/image\" Target=\"../media/{}\"/>", yol.rsplit('/').next().unwrap_or("")));
                format!(
                    r#"<xdr:pic><xdr:nvPicPr><xdr:cNvPr id="{kimlik}" name="Resim {kimlik}"/><xdr:cNvPicPr><a:picLocks noChangeAspect="1"/></xdr:cNvPicPr></xdr:nvPicPr><xdr:blipFill><a:blip r:embed="{rid}"/><a:stretch><a:fillRect/></a:stretch></xdr:blipFill><xdr:spPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="{}" cy="{}"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></xdr:spPr></xdr:pic>"#,
                    c.en, c.boy
                )
            }
            _ => continue,
        };
        let (x, y, w, h) = s.capa_kutusu(&c.capa);
        let nokta = |etiket: &str, (sc, sx, sr, sy): (u32, f32, u32, f32)| {
            format!(
                "<xdr:{etiket}><xdr:col>{sc}</xdr:col><xdr:colOff>{}</xdr:colOff><xdr:row>{sr}</xdr:row><xdr:rowOff>{}</xdr:rowOff></xdr:{etiket}>",
                (sx * EMU_PX) as i64,
                (sy * EMU_PX) as i64
            )
        };
        capalar.push_str(&format!(
            r#"<xdr:twoCellAnchor editAs="oneCell" xmlns:xdr="{XDR}" xmlns:a="{A_NS}" xmlns:r="{R}">{}{}{govde}<xdr:clientData/></xdr:twoCellAnchor>"#,
            nokta("from", s.nokta_capasi(x, y)),
            nokta("to", s.nokta_capasi(x + w, y + h))
        ));
    }
    let cizim = match mevcut.as_ref().and_then(|y| metin_al(d, y)) {
        Some(x) => match x.rfind("</") {
            Some(p) => format!("{}{capalar}{}", &x[..p], &x[p..]),
            None => x,
        },
        None => {
            sira.push(cizim_yolu.clone());
            turler.push(format!("<Override PartName=\"/{cizim_yolu}\" ContentType=\"{CIZIM_TURU}\"/>"));
            format!("<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<xdr:wsDr xmlns:xdr=\"{XDR}\" xmlns:a=\"{A_NS}\">{capalar}</xdr:wsDr>")
        }
    };
    d.insert(cizim_yolu.clone(), cizim.into_bytes());
    iliski_ekle(d, sira, &crels, &kayitlar);
    if mevcut.is_none() {
        xml = oge_ekle(&xml, "drawing", &format!("<drawing xmlns:r=\"{R}\" r:id=\"rIdYztCizim\"/>"));
        iliski_ekle(d, sira, &srels, &format!("<Relationship Id=\"rIdYztCizim\" Type=\"{R}/drawing\" Target=\"../drawings/{ca}\"/>"));
    }
    (xml, turler)
}

// ------------------------------------------------------------------ pivot tablolar

const PIVOT_TABLO_TURU: &str = "application/vnd.openxmlformats-officedocument.spreadsheetml.pivotTable+xml";
const PIVOT_ONBELLEK_TURU: &str = "application/vnd.openxmlformats-officedocument.spreadsheetml.pivotCacheDefinition+xml";

/// Yazıt'ta oluşturulan ya da yeniden yazılan pivotları pakete yazar ve sayfaya bağlar;
/// yerini aldıkları özgün parçalar çıkar. `onbellekler`e (cacheId, xl/ altındaki yol) eklenir.
/// Kaydetme boyunca pivot önbellek kayıtları.
#[derive(Default)]
struct PivotYazimi {
    sonraki_id: u32,
    /// Yeni önbellekler: (cacheId, yol).
    onbellekler: Vec<(u32, String)>,
    /// Yerini yenisi alan tabloların önbellekleri.
    eski_onbellekler: Vec<String>,
}

/// Sayfanın yorum parçalarını yazar. `yeniden`: yeni pakette (ya da yeni sayfada) hep
/// yazılır; özgün sayfada yalnız yorumlar değiştiyse eski parçalar değiştirilir.
fn yorumlari_bagla(k: &Kitap, si: usize, sayfa_yolu: &str, mut xml: String, d: &mut Dosyalar, sira: &mut Vec<String>, yeniden: bool) -> (String, Vec<String>) {
    use super::yorum;
    let s = &k.sayfalar[si];
    let mut turler = Vec::new();
    if (yeniden && s.yorumlar.is_empty()) || (!yeniden && !s.yorum_degisti) {
        return (xml, turler);
    }
    let (sd, sa) = sayfa_yolu.rsplit_once('/').unwrap_or(("", sayfa_yolu));
    let srels = format!("{sd}/_rels/{sa}.rels");
    let rels = iliskiler(d, sayfa_yolu);
    let mut silinecek: Vec<String> = Vec::new();
    let parca_sil = |d: &mut Dosyalar, sira: &mut Vec<String>, h: &str| {
        d.remove(h);
        sira.retain(|a| a != h);
    };
    for (rid, (h, tur, dis)) in &rels {
        if !*dis && matches!(tur.as_str(), "comments" | "threadedComment" | "threadedComments") {
            silinecek.push(rid.clone());
            parca_sil(d, sira, h);
        }
    }
    // Eski VML: yalnız notlarsa kalkar; başka şekiller (denetimler) varsa notlar ayıklanır.
    let mut korunan_vml: Option<(String, String)> = None;
    let eski_lid = Document::parse(&xml).ok().and_then(|doc| doc.root_element().children().find(|n| n.has_tag_name((ANA, "legacyDrawing"))).map(|n| (r_id(n).map(str::to_string), n.range())));
    if let Some((Some(lid), aralik)) = eski_lid {
        if let Some((h, _, false)) = rels.get(&lid) {
            match metin_al(d, h).and_then(|x| yorum::vml_ayikla(&x)) {
                Some(kalan) => korunan_vml = Some((h.clone(), kalan)),
                None => {
                    silinecek.push(lid.clone());
                    let h = h.clone();
                    parca_sil(d, sira, &h);
                    xml.replace_range(aralik, "");
                }
            }
        }
    }
    if !silinecek.is_empty() {
        if let Some(x) = metin_al(d, &srels) {
            if let Ok(rd) = Document::parse(&x) {
                let mut o = String::from("<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">");
                for r in rd.root_element().children().filter(Node::is_element) {
                    if !silinecek.iter().any(|s| Some(s.as_str()) == r.attribute("Id")) {
                        o.push_str(&x[r.range()]);
                    }
                }
                o.push_str("</Relationships>");
                d.insert(srels.clone(), o.into_bytes());
            }
        }
    }
    if s.yorumlar.is_empty() {
        if let Some((y, kalan)) = korunan_vml {
            d.insert(y, kalan.into_bytes());
        }
        return (xml, turler);
    }
    let cyol = bos_yol(d, |n| format!("xl/comments{n}.xml"));
    d.insert(cyol.clone(), yorum::xlsx_yaz(s).into_bytes());
    sira.push(cyol.clone());
    iliski_ekle(d, sira, &srels, &format!("<Relationship Id=\"rIdYztYorum\" Type=\"{R}/comments\" Target=\"../{}\"/>", cyol.trim_start_matches("xl/")));
    turler.push(format!("<Override PartName=\"/{cyol}\" ContentType=\"application/vnd.openxmlformats-officedocument.spreadsheetml.comments+xml\"/>"));
    match korunan_vml {
        Some((y, kalan)) => {
            d.insert(y, yorum::vml_ekle(&kalan, s).into_bytes());
        }
        None => {
            let vyol = bos_yol(d, |n| format!("xl/drawings/vmlDrawing{n}.vml"));
            d.insert(vyol.clone(), yorum::vml_yaz(s, si as u32 + 1).into_bytes());
            sira.push(vyol.clone());
            iliski_ekle(d, sira, &srels, &format!("<Relationship Id=\"rIdYztVml\" Type=\"{R}/vmlDrawing\" Target=\"../{}\"/>", vyol.trim_start_matches("xl/")));
            xml = oge_ekle(&xml, "legacyDrawing", &format!("<legacyDrawing xmlns:r=\"{R}\" r:id=\"rIdYztVml\"/>"));
            turler.push(format!("<Override PartName=\"/{vyol}\" ContentType=\"application/vnd.openxmlformats-officedocument.vmlDrawing\"/>"));
        }
    }
    (xml, turler)
}

fn pivotlari_bagla(k: &Kitap, si: usize, sayfa_yolu: &str, d: &mut Dosyalar, sira: &mut Vec<String>, py: &mut PivotYazimi) -> Vec<String> {
    use super::pivot;
    let s = &k.sayfalar[si];
    let mut turler = Vec::new();
    if !s.pivotlar.iter().any(|p| p.yeni) {
        return turler;
    }
    let (sd, sa) = sayfa_yolu.rsplit_once('/').unwrap_or(("", sayfa_yolu));
    let srels = format!("{sd}/_rels/{sa}.rels");
    let eskiler: Vec<String> = s.pivotlar.iter().filter(|p| p.yeni).filter_map(|p| p.ozgun_yol.clone()).collect();
    if !eskiler.is_empty() {
        let silinecek: Vec<String> = iliskiler(d, sayfa_yolu).into_iter().filter(|(_, (h, _, dis))| !dis && eskiler.contains(h)).map(|(r, _)| r).collect();
        if let Some(x) = metin_al(d, &srels) {
            if let Ok(rd) = Document::parse(&x) {
                let mut o = String::from("<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">");
                for r in rd.root_element().children().filter(Node::is_element) {
                    if !silinecek.iter().any(|s| Some(s.as_str()) == r.attribute("Id")) {
                        o.push_str(&x[r.range()]);
                    }
                }
                o.push_str("</Relationships>");
                d.insert(srels.clone(), o.into_bytes());
            }
        }
        for y in &eskiler {
            py.eski_onbellekler.extend(iliskiler(d, y).into_values().filter(|(_, t, dis)| !dis && t == "pivotCacheDefinition").map(|(h, ..)| h));
            let (yd, ya) = y.rsplit_once('/').unwrap_or(("", y));
            let yr = format!("{yd}/_rels/{ya}.rels");
            d.remove(y);
            d.remove(&yr);
            sira.retain(|a| a != y && *a != yr);
        }
    }
    for p in s.pivotlar.iter().filter(|p| p.yeni && p.alan.is_some()) {
        let id = py.sonraki_id;
        let (Some(oxml), Some(txml)) = (pivot::xlsx_onbellek(k, p), pivot::xlsx_tablo(k, p, id)) else { continue };
        py.sonraki_id += 1;
        let oyol = bos_yol(d, |n| format!("xl/pivotCache/pivotCacheDefinition{n}.xml"));
        d.insert(oyol.clone(), oxml.into_bytes());
        sira.push(oyol.clone());
        let tyol = bos_yol(d, |n| format!("xl/pivotTables/pivotTable{n}.xml"));
        d.insert(tyol.clone(), txml.into_bytes());
        sira.push(tyol.clone());
        let oad = oyol.rsplit('/').next().unwrap_or("");
        let tad = tyol.rsplit('/').next().unwrap_or("");
        iliski_ekle(d, sira, &format!("xl/pivotTables/_rels/{tad}.rels"), &format!("<Relationship Id=\"rId1\" Type=\"{R}/pivotCacheDefinition\" Target=\"../pivotCache/{oad}\"/>"));
        iliski_ekle(d, sira, &srels, &format!("<Relationship Id=\"rIdYztPv{id}\" Type=\"{R}/pivotTable\" Target=\"../pivotTables/{tad}\"/>"));
        turler.push(format!("<Override PartName=\"/{oyol}\" ContentType=\"{PIVOT_ONBELLEK_TURU}\"/>"));
        turler.push(format!("<Override PartName=\"/{tyol}\" ContentType=\"{PIVOT_TABLO_TURU}\"/>"));
        py.onbellekler.push((id, oyol));
    }
    turler
}

/// Kitaptaki sayfaların pivot tablolarını okur.
fn pivotlari_oku(kitap: &mut Kitap, d: &Dosyalar) {
    for s in kitap.sayfalar.iter_mut() {
        let Some(oz) = s.ozgun.clone() else { continue };
        let mut hedefler: Vec<String> = iliskiler(d, &oz.yol).into_values().filter(|(_, t, dis)| !dis && t == "pivotTable").map(|(h, ..)| h).collect();
        hedefler.sort();
        for h in hedefler {
            let Some(tx) = metin_al(d, &h) else { continue };
            let Some(cx) = iliskiler(d, &h).into_values().find(|(_, t, _)| t == "pivotCacheDefinition").and_then(|(c, ..)| metin_al(d, &c)) else { continue };
            if let Some(p) = super::pivot::xlsx_oku(&tx, &cx, &s.ad, &h) {
                s.pivotlar.push(p);
            }
        }
    }
}

// ------------------------------------------------------------------ sayfa düzeni

/// Sayfanın yazdırma öğelerini okur.
fn duzen_oku(kok: Node, d: &mut super::model::SayfaDuzeni) {
    let sayi = |n: Node, ad: &str| n.attribute(ad).and_then(|v| v.parse::<f32>().ok());
    if let Some(m) = ana(kok, "pageMargins") {
        for (i, ad) in ["left", "right", "top", "bottom", "header", "footer"].iter().enumerate() {
            if let Some(v) = sayi(m, ad) {
                d.kenar[i] = v.clamp(0.0, 10.0);
            }
        }
    }
    let ps = ana(kok, "pageSetup");
    if let Some(p) = ps {
        d.yatay = p.attribute("orientation") == Some("landscape");
        if let Some(k) = sayi(p, "paperSize") {
            d.kagit = k as u32;
        }
        if let Some(o) = sayi(p, "scale") {
            d.olcek = (o as u32).clamp(10, 400);
        }
    }
    if ana(kok, "sheetPr").and_then(|p| ana(p, "pageSetUpPr")).is_some_and(|p| evet(p.attribute("fitToPage"))) {
        let al = |ad| ps.and_then(|p| sayi(p, ad)).map_or(1, |v| v as u32);
        d.sigdir = Some((al("fitToWidth"), al("fitToHeight")));
    }
    if let Some(po) = ana(kok, "printOptions") {
        d.kilavuz = evet(po.attribute("gridLines"));
        d.ortala_yatay = evet(po.attribute("horizontalCentered"));
        d.ortala_dikey = evet(po.attribute("verticalCentered"));
    }
    if let Some(hf) = ana(kok, "headerFooter") {
        d.ust_bilgi = ana(hf, "oddHeader").and_then(|n| n.text()).unwrap_or("").to_string();
        d.alt_bilgi = ana(hf, "oddFooter").and_then(|n| n.text()).unwrap_or("").to_string();
    }
}

/// (printOptions, pageMargins, pageSetup, headerFooter) öğeleri.
fn duzen_xml(d: &super::model::SayfaDuzeni) -> [String; 4] {
    let s = |v: f32| formul::sayi_yaz((v as f64 * 1000.0).round() / 1000.0, false);
    let secenek = if d.kilavuz || d.ortala_yatay || d.ortala_dikey {
        let mut o = String::from("<printOptions");
        if d.ortala_yatay {
            o.push_str(" horizontalCentered=\"1\"");
        }
        if d.ortala_dikey {
            o.push_str(" verticalCentered=\"1\"");
        }
        if d.kilavuz {
            o.push_str(" gridLines=\"1\"");
        }
        o.push_str("/>");
        o
    } else {
        String::new()
    };
    let k = &d.kenar;
    let kenar = format!("<pageMargins left=\"{}\" right=\"{}\" top=\"{}\" bottom=\"{}\" header=\"{}\" footer=\"{}\"/>", s(k[0]), s(k[1]), s(k[2]), s(k[3]), s(k[4]), s(k[5]));
    let mut kurulum = format!("<pageSetup paperSize=\"{}\" orientation=\"{}\"", d.kagit, if d.yatay { "landscape" } else { "portrait" });
    if d.olcek != 100 {
        kurulum.push_str(&format!(" scale=\"{}\"", d.olcek));
    }
    if let Some((w, h)) = d.sigdir {
        kurulum.push_str(&format!(" fitToWidth=\"{w}\" fitToHeight=\"{h}\""));
    }
    kurulum.push_str("/>");
    let bilgi = if d.ust_bilgi.is_empty() && d.alt_bilgi.is_empty() {
        String::new()
    } else {
        let mut o = String::from("<headerFooter>");
        if !d.ust_bilgi.is_empty() {
            o.push_str(&format!("<oddHeader>{}</oddHeader>", xml_kac(&d.ust_bilgi)));
        }
        if !d.alt_bilgi.is_empty() {
            o.push_str(&format!("<oddFooter>{}</oddFooter>", xml_kac(&d.alt_bilgi)));
        }
        o.push_str("</headerFooter>");
        o
    };
    [secenek, kenar, kurulum, bilgi]
}

/// `'Sayfa'!$A$1:$C$9` → aralık (ilk parça).
fn basvuru_araligi(m: &str) -> Option<Aralik> {
    let p = m.split(',').next()?;
    let a = p.rsplit_once('!').map_or(p, |(_, a)| a).replace('$', "");
    Aralik::coz(&a)
}

/// `'Sayfa'!$1:$2` → satırlar (0 tabanlı).
fn satir_basvurusu(m: &str) -> Option<(u32, u32)> {
    m.split(',').find_map(|p| {
        let a = p.rsplit_once('!').map_or(p, |(_, a)| a).replace('$', "");
        let (x, y) = a.split_once(':')?;
        let (x, y): (u32, u32) = (x.parse().ok()?, y.parse().ok()?);
        (x >= 1 && y >= x).then(|| (x - 1, y - 1))
    })
}

/// Tanımlı adlar (kullanıcı adları, yazdırma alanı ve yinelenen satırlar).
fn yazdirma_adlari(k: &Kitap) -> String {
    let mut o = String::new();
    for t in &k.adlar {
        let yerel = match &t.kapsam {
            Some(s) => match k.sayfa_bul(s) {
                Some(i) => format!(" localSheetId=\"{i}\""),
                None => continue,
            },
            None => String::new(),
        };
        let gizli = if t.gizli { " hidden=\"1\"" } else { "" };
        let yorum = if t.yorum.is_empty() { String::new() } else { format!(" comment=\"{}\"", xml_kac(&t.yorum)) };
        o.push_str(&format!("<definedName name=\"{}\"{yerel}{gizli}{yorum}>{}</definedName>", xml_kac(&t.ad), xml_kac(&t.formul)));
    }
    for (i, s) in k.sayfalar.iter().enumerate() {
        let ad = format!("'{}'", s.ad.replace('\'', "''"));
        if let Some(a) = s.duzen.alan {
            o.push_str(&format!("<definedName name=\"_xlnm.Print_Area\" localSheetId=\"{i}\">{}</definedName>", xml_kac(&format!("{ad}!{}:{}", mutlak(a.bas), mutlak(a.son)))));
        }
        if let Some((b, son)) = s.duzen.tekrar {
            o.push_str(&format!("<definedName name=\"_xlnm.Print_Titles\" localSheetId=\"{i}\">{}</definedName>", xml_kac(&format!("{ad}!${}:${}", b + 1, son + 1))));
        }
    }
    o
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
        assert_eq!(en_piksel(9.140625), 64.0);
        assert!((piksel_en(64.0) - 9.140625).abs() < 0.01);
        assert_eq!(taban_en_piksel(8.0), 64.0);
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

#[cfg(test)]
mod karsilastir {
    use super::*;

    /// Formül sonuçlarını dosyadaki önbellek değerleriyle karşılaştırır.
    /// YAZIT_XLSX=dosya.xlsx cargo test formul_karsilastir -- --ignored --nocapture
    #[test]
    #[ignore]
    fn formul_karsilastir() {
        let yol = std::env::var("YAZIT_XLSX").unwrap();
        let bayt = std::fs::read(&yol).unwrap();
        let o = oku(&bayt).unwrap();
        let k = o.kitap;
        let mut zip = zip::ZipArchive::new(Cursor::new(&bayt[..])).unwrap();
        let paylasilan = parca(&mut zip, "xl/sharedStrings.xml").map(|x| paylasilan_oku(&x).0).unwrap_or_default();
        let rels = parca(&mut zip, "xl/_rels/workbook.xml.rels").unwrap();
        let wb = parca(&mut zip, "xl/workbook.xml").unwrap();
        let rd = Document::parse(&rels).unwrap();
        let wd = Document::parse(&wb).unwrap();
        let mut toplam = 0;
        let mut farkli = 0;
        let mut islevler: HashMap<String, usize> = HashMap::new();
        let mut i = 0;
        for sh in wd.descendants().filter(|n| n.tag_name().name() == "sheet") {
            let id = sh.attributes().find(|a| a.name() == "id").unwrap().value();
            let hedef = rd.descendants().find(|n| n.attribute("Id") == Some(id)).unwrap().attribute("Target").unwrap();
            let x = parca(&mut zip, &format!("xl/{}", hedef.trim_start_matches("/xl/"))).unwrap();
            let d = Document::parse_with_options(&x, roxmltree::ParsingOptions { allow_dtd: false, nodes_limit: u32::MAX, ..Default::default() }).unwrap();
            let mut ornek = 0;
            for c in d.descendants().filter(|n| n.tag_name().name() == "c") {
                if ana(c, "f").is_none() {
                    continue;
                }
                let a = Adres::coz(c.attribute("r").unwrap()).unwrap();
                let v = ana(c, "v").and_then(|v| v.text()).unwrap_or("");
                let beklenen = match c.attribute("t").unwrap_or("n") {
                    "s" => Deger::metin(paylasilan[v.parse::<usize>().unwrap()].clone()),
                    "str" => Deger::metin(v),
                    "b" => Deger::Mantik(v == "1"),
                    "e" => Deger::Hata(Hata::coz(v).unwrap_or(Hata::Deger)),
                    _ => v.parse::<f64>().map_or(Deger::Bos, Deger::Sayi),
                };
                let bulunan = k.deger(i, a);
                toplam += 1;
                let ayni = match (&beklenen, &bulunan) {
                    (Deger::Sayi(x), Deger::Sayi(y)) => (x - y).abs() <= 1e-6 * x.abs().max(1.0),
                    (Deger::Metin(m), Deger::Bos) | (Deger::Bos, Deger::Metin(m)) => m.is_empty(),
                    (Deger::Sayi(x), Deger::Bos) => *x == 0.0,
                    (Deger::Hata(_), Deger::Hata(_)) => true,
                    (x, y) => x == y,
                };
                if !ayni {
                    farkli += 1;
                    let f = match &k.sayfalar[i].hucre(a).map(|h| &h.icerik) {
                        Some(Icerik::Formul(e)) => formul::yaz(e, false),
                        _ => "(formül yok)".into(),
                    };
                    for w in f.split(|c: char| !c.is_ascii_alphanumeric() && c != '.' && c != '_') {
                        if !w.is_empty() && w.chars().all(|c| c.is_ascii_uppercase() || c == '.' || c == '_') && w.len() > 2 {
                            *islevler.entry(w.to_string()).or_default() += 1;
                        }
                    }
                    if ornek < 6 {
                        ornek += 1;
                        println!("{}!{} {} | dosya {:?} | yazıt {:?}", k.sayfalar[i].ad, a.a1(), f, beklenen, bulunan);
                    }
                }
            }
            i += 1;
        }
        let mut v: Vec<_> = islevler.into_iter().collect();
        v.sort_by(|a, b| b.1.cmp(&a.1));
        println!("toplam {toplam}, farklı {farkli}");
        println!("{:?}", &v[..v.len().min(40)]);
    }
}

#[cfg(test)]
mod duzenle_kaydet {
    use super::*;

    /// YAZIT_XLSX=… YAZIT_CIKIS=… cargo test duzenleyip_kaydet -- --ignored
    #[test]
    #[ignore]
    fn duzenleyip_kaydet() {
        let yol = std::env::var("YAZIT_XLSX").unwrap();
        let mut k = oku(&std::fs::read(&yol).unwrap()).unwrap().kitap;
        // AYARLAR!B8 kalın değil + italik; yeni hücre; yeni sayfa; TAKVİM silinir; MART adı değişir.
        let a = Adres::coz("B8").unwrap();
        let h = k.sayfalar[0].hucre(a).cloned().unwrap();
        let mut st = k.stil(h.stil).clone();
        st.italik = true;
        st.dolgu = Some(0x00FF00);
        st.ozel_dolgu = None;
        let i = k.stil_ekle(st);
        k.sayfalar[0].koy(a, Hucre { icerik: Icerik::Metin("YAZIT DENEME".into()), stil: i });
        let yeni = k.stil_ekle(Stil { kalin: true, ..Stil::default() });
        k.sayfalar[0].koy(Adres::coz("A1").unwrap(), Hucre { icerik: Icerik::Sayi(42.0), stil: yeni });
        let mut s = Sayfa::yeni("YENİ SAYFA");
        s.icerik_koy(Adres::yeni(0, 0), Icerik::Metin("merhaba".into()));
        k.sayfalar.insert(2, s);
        let t = k.sayfa_bul("TAKVİM").unwrap();
        k.sayfalar.remove(t);
        let m = k.sayfa_bul("MART").unwrap();
        k.sayfalar[m].ad = "MART2".into();
        k.yeniden_hesapla();
        let c = std::env::var("YAZIT_CIKIS").unwrap();
        yaz(&k, std::fs::File::create(&c).unwrap()).unwrap();
        let k2 = oku(&std::fs::read(&c).unwrap()).unwrap().kitap;
        assert_eq!(k2.sayfalar.len(), k.sayfalar.len());
        assert_eq!(k2.sayfalar[2].ad, "YENİ SAYFA");
        let h2 = k2.sayfalar[0].hucre(a).unwrap();
        let st2 = k2.stil(h2.stil);
        assert!(st2.italik && st2.dolgu == Some(0x00FF00));
        assert!(k2.stil(k2.sayfalar[0].hucre(Adres::coz("A1").unwrap()).unwrap().stil).kalin);
        assert!(k2.sayfa_bul("TAKVİM").is_none());
        assert!(!k2.sayfalar[1].cizimler.is_empty());
    }
}
