//! ODS (OpenDocument hesap tablosu) okuma ve yazma.
//!
//! Okunan ve yazılan: sayfalar, hücre değerleri ve formüller, hücre biçimleri
//! (yazı, dolgu, kenar, hizalama, sayı biçimi), sütun enleri, satır boyları,
//! gizli satır/sütun/sayfa, birleşik hücreler, köprüler, tanımlı adlar,
//! dondurulmuş bölmeler ve etkin sayfa. Grafik, resim, koşullu biçim, doğrulama,
//! pivot, mini grafik ve yazdırma ayarları ODS'ye aktarılmaz.

use bacak_sdk::dil::{tr, trf};
use std::collections::{BTreeMap, HashMap};
use std::io::{Cursor, Read, Seek, Write};
use std::rc::Rc;

use chrono::{NaiveDate, NaiveDateTime};
use roxmltree::{Document, Node};

use super::gorunus;
use super::model::*;
use super::{formul, suzgec};

const MIMETYPE: &str = "application/vnd.oasis.opendocument.spreadsheet";
const OFFICE: &str = "urn:oasis:names:tc:opendocument:xmlns:office:1.0";
const STYLE: &str = "urn:oasis:names:tc:opendocument:xmlns:style:1.0";
const TABLE: &str = "urn:oasis:names:tc:opendocument:xmlns:table:1.0";
const TEXT: &str = "urn:oasis:names:tc:opendocument:xmlns:text:1.0";
const FO: &str = "urn:oasis:names:tc:opendocument:xmlns:xsl-fo-compatible:1.0";
const NUMBER: &str = "urn:oasis:names:tc:opendocument:xmlns:datastyle:1.0";
const XLINK: &str = "http://www.w3.org/1999/xlink";
const CONFIG: &str = "urn:oasis:names:tc:opendocument:xmlns:config:1.0";
const TABLEOOO: &str = "http://openoffice.org/2009/table";

/// Paketin ODS olup olmadığı (`mimetype` dosyasından).
pub fn ods_mu(bayt: &[u8]) -> bool {
    if bayt.len() > 38 && &bayt[..4] == b"PK\x03\x04" && &bayt[30..38] == b"mimetype" {
        return bayt[38..].starts_with(MIMETYPE.as_bytes());
    }
    let Ok(mut z) = zip::ZipArchive::new(Cursor::new(bayt)) else { return false };
    let Ok(mut f) = z.by_name("mimetype") else { return false };
    let mut m = String::new();
    f.read_to_string(&mut m).is_ok() && m.trim() == MIMETYPE
}

// ================================================================== okuma

fn ad<'a>(n: &Node<'a, '_>) -> &'a str {
    n.tag_name().name()
}

fn oz<'a>(n: Node<'a, '_>, ns: &str, a: &str) -> Option<&'a str> {
    n.attribute((ns, a))
}

/// Uzunluk (cm, mm, in, pt, pc, px) → piksel (96 dpi).
fn piksel(u: &str) -> Option<f32> {
    let u = u.trim();
    let i = u.find(|c: char| c.is_ascii_alphabetic() || c == '%').unwrap_or(u.len());
    let n: f32 = u[..i].trim().parse().ok()?;
    Some(match &u[i..] {
        "cm" => n * 96.0 / 2.54,
        "mm" => n * 96.0 / 25.4,
        "in" => n * 96.0,
        "pt" => n * 96.0 / 72.0,
        "pc" => n * 16.0,
        "px" | "" => n,
        _ => return None,
    })
}

fn onaltilik(r: &str) -> Option<u32> {
    let r = r.trim().strip_prefix('#')?;
    (r.len() == 6).then(|| u32::from_str_radix(r, 16).ok()).flatten()
}

/// `0.06pt solid #000000` → kenar.
fn kenar_coz(v: &str) -> Option<Kenar> {
    if v.trim() == "none" || v.trim().is_empty() {
        return None;
    }
    let mut kalinlik = 1;
    let mut renk = 0;
    for p in v.split_whitespace() {
        if let Some(r) = onaltilik(p) {
            renk = r;
        } else if let Some(px) = piksel(p) {
            kalinlik = if px <= 1.4 { 1 } else if px <= 2.6 { 2 } else { 3 };
        } else if p == "double" {
            kalinlik = 3;
        }
    }
    Some(Kenar { kalinlik, renk })
}

/// Sayı stilinden Excel biçim kodu.
fn sayi_kodu(n: Node, stiller: &HashMap<String, Node>) -> String {
    let mut o = String::new();
    let tur = ad(&n);
    let uzun = |c: Node| oz(c, NUMBER, "style") == Some("long");
    for c in n.children().filter(Node::is_element) {
        match ad(&c) {
            "number" => {
                let ond: usize = oz(c, NUMBER, "decimal-places").or(oz(c, NUMBER, "min-decimal-places")).and_then(|v| v.parse().ok()).unwrap_or(0);
                let tam: usize = oz(c, NUMBER, "min-integer-digits").and_then(|v| v.parse().ok()).unwrap_or(1);
                if oz(c, NUMBER, "grouping") == Some("true") {
                    o.push_str("#,##");
                    o.push_str(&"0".repeat(tam.clamp(1, 4)));
                } else if tam == 0 {
                    o.push('#');
                } else {
                    o.push_str(&"0".repeat(tam.min(15)));
                }
                if ond > 0 {
                    o.push('.');
                    o.push_str(&"0".repeat(ond.min(15)));
                }
            }
            "scientific-number" => {
                let ond: usize = oz(c, NUMBER, "decimal-places").and_then(|v| v.parse().ok()).unwrap_or(2);
                let us: usize = oz(c, NUMBER, "min-exponent-digits").and_then(|v| v.parse().ok()).unwrap_or(2);
                o.push('0');
                if ond > 0 {
                    o.push('.');
                    o.push_str(&"0".repeat(ond.min(15)));
                }
                o.push_str("E+");
                o.push_str(&"0".repeat(us.clamp(1, 4)));
            }
            "fraction" => {
                let p: usize = oz(c, NUMBER, "min-denominator-digits").and_then(|v| v.parse().ok()).unwrap_or(1);
                o.push_str("# ");
                o.push_str(&"?".repeat(p.clamp(1, 4)));
                o.push('/');
                o.push_str(&"?".repeat(p.clamp(1, 4)));
            }
            "text" => {
                let t = c.text().unwrap_or("");
                if t == "%" || (t.chars().count() == 1 && " -/:.,()".contains(t)) {
                    o.push_str(t);
                } else if !t.is_empty() {
                    o.push('"');
                    o.push_str(&t.replace('"', ""));
                    o.push('"');
                }
            }
            "currency-symbol" => {
                let t = c.text().unwrap_or("");
                if !t.is_empty() {
                    o.push('"');
                    o.push_str(t);
                    o.push('"');
                }
            }
            "day" => o.push_str(if uzun(c) { "dd" } else { "d" }),
            "month" => o.push_str(match (oz(c, NUMBER, "textual") == Some("true"), uzun(c)) {
                (true, true) => "mmmm",
                (true, false) => "mmm",
                (false, true) => "mm",
                (false, false) => "m",
            }),
            "year" => o.push_str(if uzun(c) { "yyyy" } else { "yy" }),
            "day-of-week" => o.push_str(if uzun(c) { "dddd" } else { "ddd" }),
            "hours" => {
                if tur == "time-style" && oz(n, NUMBER, "truncate-on-overflow") == Some("false") {
                    o.push_str("[h]");
                } else {
                    o.push_str(if uzun(c) { "hh" } else { "h" });
                }
            }
            "minutes" => o.push_str(if uzun(c) { "mm" } else { "m" }),
            "seconds" => {
                o.push_str(if uzun(c) { "ss" } else { "s" });
                let ond: usize = oz(c, NUMBER, "decimal-places").and_then(|v| v.parse().ok()).unwrap_or(0);
                if ond > 0 {
                    o.push('.');
                    o.push_str(&"0".repeat(ond.min(3)));
                }
            }
            "am-pm" => o.push_str("AM/PM"),
            "text-content" => o.push('@'),
            _ => {}
        }
    }
    if tur == "boolean-style" {
        return String::new();
    }
    if let Some(r) = n.children().find(|c| ad(c) == "text-properties").and_then(|t| oz(t, FO, "color")).and_then(onaltilik) {
        if r == 0xFF0000 {
            o.insert_str(0, "[Red]");
        }
    }
    // Koşullu eşleme: artı değerler için ayrı stil (LibreOffice para biçimleri).
    let mut on = String::new();
    for m in n.children().filter(|c| ad(c) == "map") {
        let kosul = oz(m, STYLE, "condition").unwrap_or("").replace(' ', "");
        if let Some(s) = oz(m, STYLE, "apply-style-name").and_then(|a| stiller.get(a)) {
            if kosul == "value()>=0" || kosul == "value()>0" {
                on = sayi_kodu(*s, stiller);
            }
        }
    }
    if !on.is_empty() && !o.is_empty() {
        o = format!("{on};{o}");
    }
    o
}

/// Bir stil düğümünün özelliklerini `st`ye uygular.
fn stil_uygula(st: &mut Stil, n: Node, sayilar: &HashMap<String, String>) {
    if let Some(v) = oz(n, STYLE, "data-style-name").and_then(|d| sayilar.get(d)) {
        st.sayi = Rc::from(v.as_str());
    }
    for c in n.children().filter(Node::is_element) {
        match ad(&c) {
            "text-properties" => {
                if let Some(w) = oz(c, FO, "font-weight") {
                    st.kalin = w == "bold" || w.parse::<u32>().is_ok_and(|x| x >= 600);
                }
                if let Some(v) = oz(c, FO, "font-style") {
                    st.italik = v == "italic" || v == "oblique";
                }
                if let Some(v) = oz(c, FO, "font-size").and_then(|v| v.strip_suffix("pt")).and_then(|v| v.parse::<f32>().ok()) {
                    st.boyut = (v * 10.0).round().clamp(10.0, 4090.0) as u16;
                }
                if let Some(v) = oz(c, FO, "color") {
                    st.renk = onaltilik(v);
                }
                if let Some(v) = oz(c, STYLE, "font-name").or(oz(c, FO, "font-family")) {
                    let v = v.trim_matches('\'');
                    st.aile = (!v.is_empty()).then(|| Rc::from(v));
                }
                if let Some(v) = oz(c, STYLE, "text-underline-style") {
                    st.alti = v != "none";
                }
                if let Some(v) = oz(c, STYLE, "text-line-through-style") {
                    st.ustu = v != "none";
                }
            }
            "table-cell-properties" => {
                if let Some(v) = oz(c, FO, "background-color") {
                    st.dolgu = onaltilik(v);
                }
                if let Some(v) = oz(c, FO, "border") {
                    let k = kenar_coz(v);
                    st.kenar = Kenarlar { sol: k, sag: k, ust: k, alt: k };
                }
                for (a, yer) in [("border-left", 0), ("border-right", 1), ("border-top", 2), ("border-bottom", 3)] {
                    if let Some(v) = oz(c, FO, a) {
                        let k = kenar_coz(v);
                        match yer {
                            0 => st.kenar.sol = k,
                            1 => st.kenar.sag = k,
                            2 => st.kenar.ust = k,
                            _ => st.kenar.alt = k,
                        }
                    }
                }
                if let Some(v) = oz(c, FO, "wrap-option") {
                    st.kaydir = v == "wrap";
                }
                if let Some(v) = oz(c, STYLE, "vertical-align") {
                    st.dikey = match v {
                        "top" => Dikey::Ust,
                        "middle" => Dikey::Orta,
                        _ => Dikey::Alt,
                    };
                }
                if let Some(v) = oz(c, STYLE, "shrink-to-fit") {
                    st.sigdir = v == "true";
                }
                if let Some(a) = oz(c, STYLE, "rotation-angle").and_then(|v| v.trim_end_matches("deg").parse::<f32>().ok()) {
                    let a = (a.round() as i32).rem_euclid(360);
                    st.aci = match a {
                        0..=90 => a as u8,
                        270..=359 => (90 + (360 - a)) as u8,
                        _ => st.aci,
                    };
                }
            }
            "paragraph-properties" => {
                if let Some(v) = oz(c, FO, "text-align") {
                    st.yatay = match v {
                        "start" | "left" => Yatay::Sol,
                        "center" => Yatay::Orta,
                        "end" | "right" => Yatay::Sag,
                        _ => st.yatay,
                    };
                }
                if let Some(px) = oz(c, FO, "margin-left").and_then(piksel) {
                    st.girinti = (px / 21.0).round().clamp(0.0, 15.0) as u8;
                }
            }
            _ => {}
        }
    }
}

/// Hücredeki metin (paragraflar satır satır; boşluk ve sekme öğeleri).
fn hucre_metni(c: Node, kopru: &mut Option<String>) -> Option<String> {
    let mut paragraflar = Vec::new();
    for p in c.children().filter(|n| ad(n) == "p" && n.tag_name().namespace() == Some(TEXT)) {
        let mut m = String::new();
        metin_topla(p, &mut m, kopru);
        paragraflar.push(m);
    }
    (!paragraflar.is_empty()).then(|| paragraflar.join("\n"))
}

fn metin_topla(n: Node, m: &mut String, kopru: &mut Option<String>) {
    for c in n.children() {
        if c.is_text() {
            m.push_str(c.text().unwrap_or(""));
            continue;
        }
        match ad(&c) {
            "s" => m.push_str(&" ".repeat(oz(c, TEXT, "c").and_then(|v| v.parse().ok()).unwrap_or(1usize).min(200))),
            "tab" => m.push('\t'),
            "line-break" => m.push('\n'),
            "a" => {
                if kopru.is_none() {
                    *kopru = oz(c, XLINK, "href").map(str::to_string);
                }
                metin_topla(c, m, kopru);
            }
            "annotation" | "note" => {}
            _ => metin_topla(c, m, kopru),
        }
    }
}

/// `2024-03-05` ya da `2024-03-05T14:30:00` → gün sırası.
fn tarih_degeri(v: &str) -> Option<f64> {
    let v = v.trim();
    if let Ok(t) = NaiveDateTime::parse_from_str(&v[..v.len().min(26)], "%Y-%m-%dT%H:%M:%S%.f") {
        let sn = t.time().signed_duration_since(chrono::NaiveTime::MIN).num_milliseconds() as f64 / 86_400_000.0;
        return Some(gorunus::tarih_sira(t.date()) + sn);
    }
    NaiveDate::parse_from_str(&v[..v.len().min(10)], "%Y-%m-%d").ok().map(gorunus::tarih_sira)
}

/// `PT12H30M15S` (ya da `P1DT2H`) → gün kesri.
fn sure_degeri(v: &str) -> Option<f64> {
    let v = v.trim();
    let (eksi, v) = match v.strip_prefix('-') {
        Some(x) => (true, x),
        None => (false, v),
    };
    let v = v.strip_prefix('P')?;
    let (gun, saat) = v.split_once('T').unwrap_or((v, ""));
    let mut toplam = 0.0;
    if let Some(d) = gun.strip_suffix('D') {
        toplam += d.parse::<f64>().ok()?;
    }
    let mut sayi = String::new();
    for c in saat.chars() {
        match c {
            'H' => toplam += sayi.parse::<f64>().ok()? / 24.0,
            'M' => toplam += sayi.parse::<f64>().ok()? / 1440.0,
            'S' => toplam += sayi.parse::<f64>().ok()? / 86400.0,
            _ => {
                sayi.push(c);
                continue;
            }
        }
        sayi.clear();
    }
    Some(if eksi { -toplam } else { toplam })
}

/// Satır ve sütun gruplarının içindeki satırlar/sütunlar (belge sırasıyla).
fn duz<'a, 'i>(n: Node<'a, 'i>, oge: &str, gruplar: &[&str], v: &mut Vec<Node<'a, 'i>>) {
    for c in n.children().filter(Node::is_element) {
        let a = ad(&c);
        if a == oge {
            v.push(c);
        } else if gruplar.contains(&a) {
            duz(c, oge, gruplar, v);
        }
    }
}

fn zip_metni(z: &mut zip::ZipArchive<Cursor<&[u8]>>, ad: &str) -> Option<String> {
    let mut f = z.by_name(ad).ok()?;
    let mut s = String::new();
    f.read_to_string(&mut s).ok()?;
    Some(s)
}

fn ayristir(x: &str) -> Result<Document<'_>, String> {
    Document::parse_with_options(x, roxmltree::ParsingOptions { allow_dtd: false, nodes_limit: u32::MAX, ..Default::default() }).map_err(|e| trf("XML okunamadı: {}", &[&e]))
}

/// Dondurulmuş bölme ve imleç ayarları (settings.xml).
#[derive(Default)]
struct Ayar {
    etkin: Option<String>,
    sayfalar: HashMap<String, (Adres, (u32, u32))>,
}

fn ayarlar_oku(x: &str) -> Ayar {
    let mut a = Ayar::default();
    let Ok(d) = ayristir(x) else { return a };
    let deger = |n: Node, ad_: &str| n.children().find(|c| ad(c) == "config-item" && oz(*c, CONFIG, "name") == Some(ad_)).and_then(|c| c.text()).map(str::to_string);
    for g in d.descendants().filter(|n| ad(n) == "config-item-map-indexed" && oz(*n, CONFIG, "name") == Some("Views")) {
        let Some(gorunum) = g.children().find(|c| ad(c) == "config-item-map-entry") else { continue };
        a.etkin = deger(gorunum, "ActiveTable");
        for t in gorunum.descendants().filter(|n| ad(n) == "config-item-map-named" && oz(*n, CONFIG, "name") == Some("Tables")) {
            for s in t.children().filter(|c| ad(c) == "config-item-map-entry") {
                let Some(isim) = oz(s, CONFIG, "name") else { continue };
                let sayi = |k: &str| deger(s, k).and_then(|v| v.parse::<u32>().ok()).unwrap_or(0);
                let imlec = Adres::yeni(sayi("CursorPositionY").min(AZAMI_SATIR - 1), sayi("CursorPositionX").min(AZAMI_SUTUN - 1));
                let satir = if sayi("VerticalSplitMode") == 2 { sayi("VerticalSplitPosition") } else { 0 };
                let sutun = if sayi("HorizontalSplitMode") == 2 { sayi("HorizontalSplitPosition") } else { 0 };
                a.sayfalar.insert(isim.to_string(), (imlec, (satir, sutun)));
            }
        }
    }
    a
}

/// ODS paketini okur; (kitap, uyarılar).
pub fn oku(bayt: &[u8]) -> Result<(Kitap, Vec<String>), String> {
    let mut z = zip::ZipArchive::new(Cursor::new(bayt)).map_err(|e| trf("ODS paketi açılamadı: {}", &[&e]))?;
    if zip_metni(&mut z, "META-INF/manifest.xml").is_some_and(|m| m.contains("encryption-data")) {
        return Err(tr("Bu ODS dosyası parolayla şifreli; parolalı ODS dosyaları henüz açılamıyor.").into());
    }
    let icerik = zip_metni(&mut z, "content.xml").ok_or("content.xml yok")?;
    let stiller_x = zip_metni(&mut z, "styles.xml").unwrap_or_default();
    let ayar = zip_metni(&mut z, "settings.xml").map(|x| ayarlar_oku(&x)).unwrap_or_default();
    let d = ayristir(&icerik)?;
    let ds = if stiller_x.is_empty() { None } else { ayristir(&stiller_x).ok() };
    let mut uyarilar = Vec::new();

    // Stiller: ad → düğüm (önce styles.xml, sonra content.xml'in otomatikleri).
    let mut sayi_dugumleri: HashMap<String, Node> = HashMap::new();
    let mut hucre_stilleri: HashMap<String, Node> = HashMap::new();
    let mut sutun_stilleri: HashMap<String, Node> = HashMap::new();
    let mut satir_stilleri: HashMap<String, Node> = HashMap::new();
    let mut tablo_stilleri: HashMap<String, Node> = HashMap::new();
    let mut varsayilan: Option<Node> = None;
    let kokler: Vec<Node> = ds.iter().map(|x| x.root_element()).chain([d.root_element()]).collect();
    for kok in &kokler {
        for bolum in kok.children().filter(|c| matches!(ad(c), "styles" | "automatic-styles")) {
            for s in bolum.children().filter(Node::is_element) {
                let isim = oz(s, STYLE, "name").unwrap_or("").to_string();
                if s.tag_name().namespace() == Some(NUMBER) {
                    sayi_dugumleri.insert(isim, s);
                    continue;
                }
                match (ad(&s), oz(s, STYLE, "family")) {
                    ("default-style", Some("table-cell")) => varsayilan = Some(s),
                    ("style", Some("table-cell")) => {
                        hucre_stilleri.insert(isim, s);
                    }
                    ("style", Some("table-column")) => {
                        sutun_stilleri.insert(isim, s);
                    }
                    ("style", Some("table-row")) => {
                        satir_stilleri.insert(isim, s);
                    }
                    ("style", Some("table")) => {
                        tablo_stilleri.insert(isim, s);
                    }
                    _ => {}
                }
            }
        }
    }
    let sayilar: HashMap<String, String> = sayi_dugumleri.iter().map(|(k, n)| (k.clone(), sayi_kodu(*n, &sayi_dugumleri))).collect();
    let mut temel = Stil::default();
    if let Some(v) = varsayilan {
        stil_uygula(&mut temel, v, &sayilar);
    }
    // Varsayılan yazı boyu Yazıt'ınki sayılır (stil farkı olarak yazılmasın).
    let temel_boyut = temel.boyut;
    let mut kitap = Kitap::yeni();
    kitap.sayfalar.clear();
    let mut stil_sira: HashMap<String, u32> = HashMap::new();
    fn coz(isim: &str, h: &HashMap<String, Node<'_, '_>>, sayilar: &HashMap<String, String>, temel: &Stil, derinlik: u32) -> Stil {
        let Some(n) = h.get(isim) else { return temel.clone() };
        let mut st = match oz(*n, STYLE, "parent-style-name") {
            Some(u) if derinlik < 20 && u != isim => coz(u, h, sayilar, temel, derinlik + 1),
            _ => temel.clone(),
        };
        stil_uygula(&mut st, *n, sayilar);
        st
    }
    let mut stil_al = |kitap: &mut Kitap, isim: Option<&str>| -> u32 {
        let Some(isim) = isim else { return 0 };
        if let Some(&i) = stil_sira.get(isim) {
            return i;
        }
        let mut st = coz(isim, &hucre_stilleri, &sayilar, &temel, 0);
        if st.boyut == temel_boyut {
            st.boyut = Stil::default().boyut;
        }
        let i = if st == Stil::default() { 0 } else { kitap.stil_ekle(st) };
        stil_sira.insert(isim.to_string(), i);
        i
    };

    let govde = d.root_element().children().find(|c| ad(c) == "body").and_then(|b| b.children().find(|c| ad(c) == "spreadsheet")).ok_or(tr("Hesap tablosu gövdesi yok"))?;
    let mut formul_hatasi = 0;
    for t in govde.children().filter(|c| ad(c) == "table" && c.tag_name().namespace() == Some(TABLE)) {
        let isim = oz(t, TABLE, "name").unwrap_or(tr("Sayfa")).to_string();
        let mut s = Sayfa::yeni(isim.clone());
        if let Some(ts) = oz(t, TABLE, "style-name").and_then(|n| tablo_stilleri.get(n)) {
            if let Some(p) = ts.children().find(|c| ad(c) == "table-properties") {
                if oz(p, TABLE, "display") == Some("false") {
                    s.gizli = 1;
                }
                s.sekme_rengi = oz(p, TABLEOOO, "tab-color").and_then(onaltilik);
            }
        }
        // Sütunlar
        let mut sutunlar = Vec::new();
        duz(t, "table-column", &["table-column-group", "table-header-columns", "table-columns"], &mut sutunlar);
        let mut c = 0u32;
        let mut sutun_varsayilan: Vec<(u32, u32, u32)> = Vec::new();
        for n in sutunlar {
            let tekrar: u32 = oz(n, TABLE, "number-columns-repeated").and_then(|v| v.parse().ok()).unwrap_or(1).max(1);
            if c >= AZAMI_SUTUN {
                break;
            }
            let son = (c + tekrar - 1).min(AZAMI_SUTUN - 1);
            let gizli = matches!(oz(n, TABLE, "visibility"), Some("collapse" | "filter"));
            let en = oz(n, TABLE, "style-name")
                .and_then(|st| sutun_stilleri.get(st))
                .and_then(|st| st.children().find(|x| ad(x) == "table-column-properties"))
                .and_then(|p| oz(p, STYLE, "column-width"))
                .and_then(piksel);
            if son - c < 2000 {
                for k in c..=son {
                    if gizli {
                        s.sutun_en.insert(k, 0.0);
                    } else if let Some(e) = en.filter(|e| (e - SUTUN_ENI).abs() > 0.5) {
                        s.sutun_en.insert(k, e.round());
                    }
                }
            }
            let ds_ = stil_al(&mut kitap, oz(n, TABLE, "default-cell-style-name"));
            sutun_varsayilan.push((c, son, ds_));
            if ds_ != 0 {
                s.sutun_stil.push((c, son, ds_));
            }
            c = son + 1;
        }
        let sutun_stili = |c: u32| sutun_varsayilan.iter().find(|(b, e, _)| (*b..=*e).contains(&c)).map_or(0, |x| x.2);
        // Satırlar
        let mut satirlar = Vec::new();
        duz(t, "table-row", &["table-row-group", "table-header-rows", "table-rows"], &mut satirlar);
        let mut r = 0u32;
        for n in satirlar {
            if r >= AZAMI_SATIR {
                break;
            }
            let tekrar: u32 = oz(n, TABLE, "number-rows-repeated").and_then(|v| v.parse().ok()).unwrap_or(1).max(1);
            let son_satir = (r + tekrar - 1).min(AZAMI_SATIR - 1);
            let gizli = matches!(oz(n, TABLE, "visibility"), Some("collapse" | "filter"));
            let boy = oz(n, TABLE, "style-name")
                .and_then(|st| satir_stilleri.get(st))
                .and_then(|st| st.children().find(|x| ad(x) == "table-row-properties"))
                .filter(|p| oz(*p, STYLE, "use-optimal-row-height") != Some("true"))
                .and_then(|p| oz(p, STYLE, "row-height"))
                .and_then(piksel);
            let hucreler: Vec<Node> = n.children().filter(|c| matches!(ad(c), "table-cell" | "covered-table-cell")).collect();
            let dolu = hucreler.iter().any(|h| h.has_children() || h.attribute((OFFICE, "value-type")).is_some() || h.attribute((TABLE, "formula")).is_some());
            if son_satir - r < 5000 || dolu {
                for k in r..=son_satir.min(r + 5000) {
                    if gizli {
                        s.satir_boy.insert(k, 0.0);
                    } else if let Some(b) = boy.filter(|b| (b - SATIR_BOYU).abs() > 0.5) {
                        s.satir_boy.insert(k, b.round());
                    }
                }
            }
            let satir_ds = oz(n, TABLE, "default-cell-style-name").map(|x| stil_al(&mut kitap, Some(x)));
            if let Some(ds_) = satir_ds.filter(|&x| x != 0) {
                if son_satir - r < 5000 {
                    for k in r..=son_satir {
                        s.satir_stil.insert(k, ds_);
                    }
                }
            }
            let mut c = 0u32;
            for h in hucreler {
                if c >= AZAMI_SUTUN {
                    break;
                }
                let tekrar: u32 = oz(h, TABLE, "number-columns-repeated").and_then(|v| v.parse().ok()).unwrap_or(1).max(1);
                let son_sutun = (c + tekrar - 1).min(AZAMI_SUTUN - 1);
                if ad(&h) == "covered-table-cell" {
                    c = son_sutun + 1;
                    continue;
                }
                let stil = match oz(h, TABLE, "style-name") {
                    Some(x) => stil_al(&mut kitap, Some(x)),
                    None => satir_ds.unwrap_or_else(|| sutun_stili(c)),
                };
                let mut kopru = None;
                let metin = hucre_metni(h, &mut kopru);
                if let Some(not) = h.children().find(|n| ad(n) == "annotation") {
                    let yazar = not.children().find(|n| ad(n) == "creator").and_then(|n| n.text()).unwrap_or("").to_string();
                    let mut bos = None;
                    if let Some(m) = hucre_metni(not, &mut bos).filter(|m| !m.trim().is_empty()) {
                        // Excel kökenli notların başındaki "Yazar:" satırı.
                        let m = match m.strip_prefix(&format!("{yazar}:")) {
                            Some(r) if !yazar.is_empty() => r.trim_start_matches(['\n', ' ']).to_string(),
                            _ => m,
                        };
                        s.yorumlar.insert(Adres::yeni(r, c), super::model::Yorum { yazar, metin: m });
                    }
                }
                let sayi = |a: &str| oz(h, OFFICE, a).and_then(|v| v.trim().parse::<f64>().ok());
                let mut ek_bicim: Option<&'static str> = None;
                let deger = match oz(h, OFFICE, "value-type") {
                    Some("float" | "percentage" | "currency") => sayi("value").map(Icerik::Sayi),
                    Some("date") => oz(h, OFFICE, "date-value").and_then(tarih_degeri).map(|v| {
                        ek_bicim = Some(if v.fract() != 0.0 { gorunus::TARIH_SAAT } else { gorunus::TARIH });
                        Icerik::Sayi(v)
                    }),
                    Some("time") => oz(h, OFFICE, "time-value").and_then(sure_degeri).map(|v| {
                        ek_bicim = Some(gorunus::SAAT_SN);
                        Icerik::Sayi(v)
                    }),
                    Some("boolean") => oz(h, OFFICE, "boolean-value").map(|v| Icerik::Mantik(v == "true" || v == "1")),
                    _ => None,
                };
                if oz(h, OFFICE, "value-type") == Some("percentage") {
                    ek_bicim = Some(gorunus::YUZDE);
                }
                let mut icerik = match (deger, &metin) {
                    (Some(d), _) => d,
                    (None, Some(m)) if !m.is_empty() => Icerik::Metin(Rc::from(m.as_str())),
                    _ => Icerik::Bos,
                };
                if let Some(f) = oz(h, TABLE, "formula") {
                    match formul::coz(&formul::odf_den(f), false) {
                        Ok(e) => icerik = Icerik::Formul(Rc::new(e)),
                        Err(_) => formul_hatasi += 1,
                    }
                }
                let mut stil = stil;
                if let Some(b) = ek_bicim {
                    if kitap.stil(stil).sayi.is_empty() {
                        let mut st = kitap.stil(stil).clone();
                        st.sayi = Rc::from(b);
                        stil = kitap.stil_ekle(st);
                    }
                }
                let yay_sutun: u32 = oz(h, TABLE, "number-columns-spanned").and_then(|v| v.parse().ok()).unwrap_or(1);
                let yay_satir: u32 = oz(h, TABLE, "number-rows-spanned").and_then(|v| v.parse().ok()).unwrap_or(1);
                if yay_sutun > 1 || yay_satir > 1 {
                    let son = Adres::yeni((r + yay_satir - 1).min(AZAMI_SATIR - 1), (c + yay_sutun - 1).min(AZAMI_SUTUN - 1));
                    s.birlesik.push(Aralik::iki(Adres::yeni(r, c), son));
                }
                let bos = matches!(icerik, Icerik::Bos);
                // Boş ve sütun/satır varsayılanıyla aynı biçimli hücre saklanmaz.
                let varsayilan_stil = satir_ds.unwrap_or_else(|| sutun_stili(c));
                if !bos || stil != varsayilan_stil {
                    let adet = (son_sutun - c + 1) as u64 * (son_satir - r + 1) as u64;
                    // Sayfa sonuna uzanan biçim dolgusu (LibreOffice binlerce sütun/satır tekrarlar) hücre sayılmaz.
                    if bos && (adet > 20_000 || son_sutun - c >= 256 || son_satir - r >= 2048) {
                        // Geniş biçimli boş alan: satır/sütun biçimi gibi sayılmaz, atlanır.
                    } else {
                        for rr in r..=son_satir.min(r + 2000) {
                            for cc in c..=son_sutun.min(c + 2000) {
                                let a = Adres::yeni(rr, cc);
                                s.koy(a, Hucre { icerik: icerik.clone(), stil });
                                if let Some(k) = &kopru {
                                    s.kopruler.insert(a, Rc::from(k.as_str()));
                                }
                            }
                        }
                    }
                }
                c = son_sutun + 1;
            }
            r = son_satir + 1;
        }
        // Sayfaya özel adlar
        if let Some(ne) = t.children().find(|c| ad(c) == "named-expressions") {
            adlar_oku(ne, Some(isim.clone()), &mut kitap.adlar);
        }
        if let Some((imlec, donuk)) = ayar.sayfalar.get(&isim) {
            s.imlec = *imlec;
            s.donuk = *donuk;
        }
        s.degisti();
        kitap.sayfalar.push(s);
    }
    if kitap.sayfalar.is_empty() {
        return Err(tr("Dosyada sayfa yok.").into());
    }
    if let Some(ne) = govde.children().find(|c| ad(c) == "named-expressions") {
        adlar_oku(ne, None, &mut kitap.adlar);
    }
    if let Some(e) = ayar.etkin.and_then(|a| kitap.sayfa_bul(&a)) {
        kitap.etkin = e;
    }
    if formul_hatasi > 0 {
        uyarilar.push(trf("{} formül çözülemedi; son hesaplanan değerleri gösteriliyor", &[&formul_hatasi]));
    }
    if govde.descendants().any(|n| matches!(ad(&n), "frame" | "custom-shape")) {
        uyarilar.push(tr("grafik ve resimler gösterilmiyor").into());
    }
    kitap.yeniden_hesapla();
    Ok((kitap, uyarilar))
}

fn adlar_oku(ne: Node, kapsam: Option<String>, adlar: &mut Vec<TanimliAd>) {
    for n in ne.children().filter(Node::is_element) {
        let Some(isim) = oz(n, TABLE, "name") else { continue };
        let f = match ad(&n) {
            "named-range" => oz(n, TABLE, "cell-range-address").map(formul::odf_basvuru),
            "named-expression" => oz(n, TABLE, "expression").map(formul::odf_den),
            _ => None,
        };
        if let Some(f) = f {
            adlar.push(TanimliAd::yeni(isim, kapsam.clone(), f));
        }
    }
}

// ================================================================== yazma

fn kac(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

fn uzunluk(px: f32) -> String {
    format!("{:.4}in", px / 96.0)
}

fn kenar_yaz(k: Option<Kenar>) -> String {
    match k {
        None => "none".into(),
        Some(k) => format!("{} solid #{:06x}", ["0.74pt", "0.74pt", "1.76pt", "2.49pt"][k.kalinlik.min(3) as usize], k.renk),
    }
}

/// Excel biçim kodunu ODF sayı stiline çevirir (`ad` stil adı); Genel için `None`.
fn sayi_stili(kod: &str, isim: &str) -> Option<String> {
    let kod = kod.split(';').next().unwrap_or("").trim();
    if kod.is_empty() || kod.eq_ignore_ascii_case("general") {
        return None;
    }
    let (renk, kod) = match kod.strip_prefix("[Red]").or_else(|| kod.strip_prefix("[RED]")) {
        Some(k) => (true, k),
        None => (false, kod),
    };
    let renk = if renk { "<style:text-properties fo:color=\"#ff0000\"/>" } else { "" };
    if kod == "@" {
        return Some(format!("<number:text-style style:name=\"{isim}\"><number:text-content/></number:text-style>"));
    }
    if gorunus::tarih_bicimi_mi(kod) {
        let k = kod.to_ascii_lowercase();
        let gunlu = k.contains(['d', 'y']) || (k.contains('m') && !k.contains('h') && !k.contains('s'));
        let mut o = String::new();
        let mut i = 0;
        let b: Vec<char> = kod.chars().collect();
        let mut saat_gecti = false;
        while i < b.len() {
            let c = b[i].to_ascii_lowercase();
            let mut n = 1;
            while i + n < b.len() && b[i + n].to_ascii_lowercase() == c && "dmyhs".contains(c) {
                n += 1;
            }
            let uzun = if n >= 2 { " number:style=\"long\"" } else { "" };
            match c {
                'd' if n >= 3 => o.push_str(&format!("<number:day-of-week{}/>", if n >= 4 { " number:style=\"long\"" } else { "" })),
                'd' => o.push_str(&format!("<number:day{uzun}/>")),
                'y' => o.push_str(&format!("<number:year{}/>", if n >= 3 { " number:style=\"long\"" } else { "" })),
                'h' => {
                    saat_gecti = true;
                    o.push_str(&format!("<number:hours{uzun}/>"));
                }
                's' => {
                    saat_gecti = true;
                    o.push_str(&format!("<number:seconds{uzun}/>"));
                }
                'm' if saat_gecti || (i + n < b.len() && b[i + n] == ':') || (i > 0 && b[i - 1] == ':') => o.push_str(&format!("<number:minutes{uzun}/>")),
                'm' if n >= 3 => o.push_str(&format!("<number:month number:textual=\"true\"{}/>", if n >= 4 { " number:style=\"long\"" } else { "" })),
                'm' => o.push_str(&format!("<number:month{uzun}/>")),
                '"' => {
                    let mut j = i + 1;
                    let mut t = String::new();
                    while j < b.len() && b[j] != '"' {
                        t.push(b[j]);
                        j += 1;
                    }
                    o.push_str(&format!("<number:text>{}</number:text>", kac(&t)));
                    n = j + 1 - i;
                }
                '\\' => {
                    if let Some(x) = b.get(i + 1) {
                        o.push_str(&format!("<number:text>{}</number:text>", kac(&x.to_string())));
                    }
                    n = 2;
                }
                '[' => {
                    let j = b[i..].iter().position(|&x| x == ']').map_or(b.len(), |p| i + p);
                    n = j + 1 - i;
                }
                _ if kod[kod.char_indices().nth(i).map_or(0, |x| x.0)..].to_ascii_uppercase().starts_with("AM/PM") => {
                    o.push_str("<number:am-pm/>");
                    n = 5;
                }
                _ => o.push_str(&format!("<number:text>{}</number:text>", kac(&b[i].to_string()))),
            }
            i += n;
        }
        let tur = if gunlu { "date-style" } else { "time-style" };
        let tasma = if kod.contains("[h]") { " number:truncate-on-overflow=\"false\"" } else { "" };
        return Some(format!("<number:{tur} style:name=\"{isim}\"{tasma}>{renk}{o}</number:{tur}>"));
    }
    // Sayı: önek/sonek metinleri, gruplama, ondalık, yüzde, bilimsel.
    let yuzde = kod.contains('%');
    let bilimsel = kod.to_ascii_uppercase().contains("E+");
    let mut on = String::new();
    let mut son = String::new();
    let mut govde = String::new();
    let mut sayi_basladi = false;
    let mut k = kod.chars().peekable();
    while let Some(c) = k.next() {
        let metin = match c {
            '"' => {
                let mut t = String::new();
                for d in k.by_ref() {
                    if d == '"' {
                        break;
                    }
                    t.push(d);
                }
                Some(t)
            }
            '\\' => k.next().map(|x| x.to_string()),
            '0' | '#' | '?' | ',' | '.' | 'E' | 'e' | '+' | '-' if sayi_basladi || matches!(c, '0' | '#' | '?') => {
                sayi_basladi = true;
                govde.push(c);
                None
            }
            '%' => None,
            '_' => {
                k.next();
                None
            }
            '*' => {
                k.next();
                None
            }
            '[' => {
                for d in k.by_ref() {
                    if d == ']' {
                        break;
                    }
                }
                None
            }
            x => Some(x.to_string()),
        };
        if let Some(t) = metin {
            if sayi_basladi {
                son.push_str(&t);
            } else {
                on.push_str(&t);
            }
        }
    }
    let ondalik = govde.split_once('.').map_or(0, |(_, d)| d.chars().take_while(|c| matches!(c, '0' | '#' | '?')).filter(|&c| c == '0').count());
    let tam = govde.split('.').next().unwrap_or("").chars().filter(|&c| c == '0').count();
    let grup = govde.split('.').next().unwrap_or("").contains(',');
    let metin_ogesi = |t: &str| if t.is_empty() { String::new() } else { format!("<number:text>{}</number:text>", kac(t)) };
    let sayi = if bilimsel {
        format!("<number:scientific-number number:decimal-places=\"{ondalik}\" number:min-integer-digits=\"{}\" number:min-exponent-digits=\"2\"/>", tam.max(1))
    } else {
        format!("<number:number number:decimal-places=\"{ondalik}\" number:min-decimal-places=\"{ondalik}\" number:min-integer-digits=\"{tam}\"{}/>", if grup { " number:grouping=\"true\"" } else { "" })
    };
    let tur = if yuzde { "percentage-style" } else { "number-style" };
    let yuzde_ek = if yuzde { "<number:text>%</number:text>" } else { "" };
    Some(format!("<number:{tur} style:name=\"{isim}\">{renk}{}{sayi}{yuzde_ek}{}</number:{tur}>", metin_ogesi(&on), metin_ogesi(&son)))
}

/// Desen ve degradenin ODS'de yerine geçecek düz rengi.
fn yaklasik_renk(d: &OzelDolgu) -> u32 {
    match d {
        OzelDolgu::Desen { tur, on, arka } => {
            let yogunluk = match DESENLER.get(*tur as usize).copied().unwrap_or("solid") {
                "solid" => 1.0,
                "darkGray" => 0.75,
                "lightGray" | "lightHorizontal" | "lightVertical" | "lightDown" | "lightUp" | "lightGrid" | "lightTrellis" => 0.25,
                "gray125" => 0.125,
                "gray0625" => 0.0625,
                _ => 0.5,
            };
            super::xlsx::karisim(*on, *arka, yogunluk)
        }
        OzelDolgu::Dogrusal { duraklar, .. } | OzelDolgu::Yol { duraklar, .. } => {
            let n = duraklar.len().max(1) as u32;
            let kanal = |k: u32| duraklar.iter().map(|d| (d.1 >> k) & 0xFF).sum::<u32>() / n;
            kanal(16) << 16 | kanal(8) << 8 | kanal(0)
        }
    }
}

fn hucre_stili(st: &Stil, isim: &str, sayi: Option<&str>) -> String {
    let mut o = format!("<style:style style:name=\"{isim}\" style:family=\"table-cell\" style:parent-style-name=\"Default\"");
    if let Some(n) = sayi {
        o.push_str(&format!(" style:data-style-name=\"{n}\""));
    }
    o.push('>');
    // Hücre özellikleri
    let mut h = String::new();
    if let Some(d) = st.ozel_dolgu.as_ref().map(yaklasik_renk).or(st.dolgu) {
        h.push_str(&format!(" fo:background-color=\"#{d:06x}\""));
    }
    let k = st.kenar;
    if k != Kenarlar::default() {
        if k.sol == k.sag && k.sag == k.ust && k.ust == k.alt {
            h.push_str(&format!(" fo:border=\"{}\"", kenar_yaz(k.sol)));
        } else {
            h.push_str(&format!(" fo:border-left=\"{}\" fo:border-right=\"{}\" fo:border-top=\"{}\" fo:border-bottom=\"{}\"", kenar_yaz(k.sol), kenar_yaz(k.sag), kenar_yaz(k.ust), kenar_yaz(k.alt)));
        }
    }
    if st.kaydir {
        h.push_str(" fo:wrap-option=\"wrap\"");
    }
    if st.sigdir {
        h.push_str(" style:shrink-to-fit=\"true\"");
    }
    h.push_str(match st.dikey {
        Dikey::Ust => " style:vertical-align=\"top\"",
        Dikey::Orta => " style:vertical-align=\"middle\"",
        Dikey::Alt => "",
    });
    if st.aci != 0 && st.aci != 255 {
        let a = if st.aci <= 90 { st.aci as i32 } else { 360 - (st.aci as i32 - 90) };
        h.push_str(&format!(" style:rotation-angle=\"{a}\""));
    }
    if st.yatay != Yatay::Genel {
        h.push_str(" style:text-align-source=\"fix\"");
    }
    if !h.is_empty() {
        o.push_str(&format!("<style:table-cell-properties{h}/>"));
    }
    // Paragraf özellikleri
    let hiza = match st.yatay {
        Yatay::Genel => None,
        Yatay::Sol => Some("start"),
        Yatay::Orta | Yatay::Iki => Some("center"),
        Yatay::Sag => Some("end"),
    };
    if hiza.is_some() || st.girinti > 0 {
        o.push_str("<style:paragraph-properties");
        if let Some(a) = hiza {
            o.push_str(&format!(" fo:text-align=\"{a}\""));
        }
        if st.girinti > 0 {
            o.push_str(&format!(" fo:margin-left=\"{}\"", uzunluk(st.girinti as f32 * 21.0)));
        }
        o.push_str("/>");
    }
    // Yazı özellikleri
    let mut y = String::new();
    if st.kalin {
        y.push_str(" fo:font-weight=\"bold\" style:font-weight-asian=\"bold\" style:font-weight-complex=\"bold\"");
    }
    if st.italik {
        y.push_str(" fo:font-style=\"italic\" style:font-style-asian=\"italic\" style:font-style-complex=\"italic\"");
    }
    if st.alti {
        y.push_str(" style:text-underline-style=\"solid\" style:text-underline-width=\"auto\" style:text-underline-color=\"font-color\"");
    }
    if st.ustu {
        y.push_str(" style:text-line-through-style=\"solid\" style:text-line-through-type=\"single\"");
    }
    if st.boyut != Stil::default().boyut {
        let p = st.boyut as f32 / 10.0;
        y.push_str(&format!(" fo:font-size=\"{p}pt\" style:font-size-asian=\"{p}pt\" style:font-size-complex=\"{p}pt\""));
    }
    if let Some(r) = st.renk {
        y.push_str(&format!(" fo:color=\"#{r:06x}\""));
    }
    if let Some(a) = &st.aile {
        y.push_str(&format!(" style:font-name=\"{0}\" fo:font-family=\"{0}\"", kac(a)));
    }
    if !y.is_empty() {
        o.push_str(&format!("<style:text-properties{y}/>"));
    }
    o.push_str("</style:style>");
    o
}

/// Hücre içeriği için değer öznitelikleri.
fn deger_oznitelikleri(d: &Deger, kod: &str) -> String {
    match d {
        Deger::Sayi(n) => {
            let k = kod.split(';').next().unwrap_or("");
            if gorunus::tarih_bicimi_mi(k) {
                let kl = k.to_ascii_lowercase();
                let gunlu = kl.contains(['d', 'y']) || (kl.contains('m') && !kl.contains('h') && !kl.contains('s'));
                if gunlu {
                    if let Some((t, sn)) = gorunus::sira_tarih(*n) {
                        let v = if sn == 0 { t.format("%Y-%m-%d").to_string() } else { format!("{}T{:02}:{:02}:{:02}", t.format("%Y-%m-%d"), sn / 3600, sn / 60 % 60, sn % 60) };
                        return format!(" office:value-type=\"date\" office:date-value=\"{v}\" calcext:value-type=\"date\"");
                    }
                } else if *n >= 0.0 {
                    let toplam = (n * 86400.0).round() as u64;
                    return format!(" office:value-type=\"time\" office:time-value=\"PT{}H{:02}M{:02}S\" calcext:value-type=\"time\"", toplam / 3600, toplam / 60 % 60, toplam % 60);
                }
            }
            let tur = if k.contains('%') { "percentage" } else { "float" };
            format!(" office:value-type=\"{tur}\" office:value=\"{n}\" calcext:value-type=\"{tur}\"")
        }
        Deger::Mantik(b) => format!(" office:value-type=\"boolean\" office:boolean-value=\"{b}\" calcext:value-type=\"boolean\""),
        Deger::Hata(_) => " office:value-type=\"string\" calcext:value-type=\"error\"".into(),
        Deger::Metin(_) => " office:value-type=\"string\" calcext:value-type=\"string\"".into(),
        Deger::Bos => String::new(),
    }
}

/// Metni ODF paragraflarına çevirir (art arda boşluk, sekme, satır sonu).
fn paragraflar(m: &str, kopru: Option<&str>) -> String {
    let mut o = String::new();
    for satir in m.split('\n') {
        let mut p = String::new();
        let mut bosluk = 0usize;
        let bosalt = |p: &mut String, bosluk: &mut usize| {
            if *bosluk > 0 {
                p.push(' ');
                if *bosluk > 1 {
                    p.push_str(&format!("<text:s text:c=\"{}\"/>", *bosluk - 1));
                }
                *bosluk = 0;
            }
        };
        for (i, c) in satir.chars().enumerate() {
            match c {
                ' ' if i == 0 => p.push_str("<text:s/>"),
                ' ' => bosluk += 1,
                '\t' => {
                    bosalt(&mut p, &mut bosluk);
                    p.push_str("<text:tab/>");
                }
                c => {
                    bosalt(&mut p, &mut bosluk);
                    p.push_str(&kac(&c.to_string()));
                }
            }
        }
        if bosluk > 0 {
            p.push_str(&format!("<text:s text:c=\"{bosluk}\"/>"));
        }
        match kopru {
            Some(k) => o.push_str(&format!("<text:p><text:a xlink:href=\"{}\" xlink:type=\"simple\">{p}</text:a></text:p>", kac(k))),
            None => o.push_str(&format!("<text:p>{p}</text:p>")),
        }
    }
    o
}

/// Kitabı ODS olarak yazar; ODS'ye aktarılamayan özellikleri döndürür.
pub fn yaz<W: Write + Seek>(k: &Kitap, w: W) -> Result<Vec<&'static str>, String> {
    let mut kayip: Vec<&'static str> = Vec::new();
    let mut kayip_ekle = |x: &'static str| {
        if !kayip.contains(&x) {
            kayip.push(x);
        }
    };
    for s in &k.sayfalar {
        if s.cizimler.iter().any(|c| c.nesneler.iter().any(|n| matches!(n.tur, crate::sunum::model::Tur::Grafik(_)))) {
            kayip_ekle(tr("grafikler"));
        }
        if s.cizimler.iter().any(|c| c.nesneler.iter().any(|n| !matches!(n.tur, crate::sunum::model::Tur::Grafik(_)))) {
            kayip_ekle(tr("resim ve şekiller"));
        }
        if !s.kosullu.is_empty() {
            kayip_ekle(tr("koşullu biçim"));
        }
        if !s.dogrulama.is_empty() {
            kayip_ekle(tr("veri doğrulama"));
        }
        if !s.pivotlar.is_empty() {
            kayip_ekle(tr("pivot tablolar (değerleri kalır)"));
        }
        if !s.mini.is_empty() {
            kayip_ekle(tr("mini grafikler"));
        }
        if s.suzgec.is_some() {
            kayip_ekle(tr("süzgeç"));
        }
    }
    if k.stiller.iter().any(|s| s.ozel_dolgu.is_some()) {
        kayip_ekle(tr("desen/degrade dolgular (düz renge çevrildi)"));
    }

    // Kullanılan biçimler → ce{i}, sayı stilleri → N{i}.
    let mut kullanilan: Vec<u32> = Vec::new();
    for s in &k.sayfalar {
        kullanilan.extend(s.hucreler.values().map(|h| h.stil));
        kullanilan.extend(s.sutun_stil.iter().map(|x| x.2));
        kullanilan.extend(s.satir_stil.values().copied());
    }
    kullanilan.sort_unstable();
    kullanilan.dedup();
    let mut oto = String::new();
    let mut sayi_adlari: HashMap<String, String> = HashMap::new();
    for &i in &kullanilan {
        let st = k.stil(i);
        let sayi = (!st.sayi.is_empty())
            .then(|| {
                if let Some(n) = sayi_adlari.get(st.sayi.as_ref()) {
                    return Some(n.clone());
                }
                let isim = format!("N{}", sayi_adlari.len() + 100);
                let x = sayi_stili(&st.sayi, &isim)?;
                oto.push_str(&x);
                sayi_adlari.insert(st.sayi.to_string(), isim.clone());
                Some(isim)
            })
            .flatten();
        if i != 0 || sayi.is_some() {
            oto.push_str(&hucre_stili(st, &format!("ce{i}"), sayi.as_deref()));
        }
    }
    let ce = |i: u32| if i == 0 && k.stil(0).sayi.is_empty() { "Default".to_string() } else { format!("ce{i}") };

    // Sütun/satır boyutu stilleri
    let mut sutun_adlari: BTreeMap<u32, String> = BTreeMap::new();
    let mut satir_adlari: BTreeMap<u32, String> = BTreeMap::new();
    let anahtar = |px: f32| (px * 100.0).round() as u32;
    for s in &k.sayfalar {
        for &e in s.sutun_en.values().chain([SUTUN_ENI].iter()) {
            let n = sutun_adlari.len();
            sutun_adlari.entry(anahtar(e)).or_insert_with(|| format!("co{n}"));
        }
        for &b in s.satir_boy.values().chain([SATIR_BOYU].iter()) {
            let n = satir_adlari.len();
            satir_adlari.entry(anahtar(b)).or_insert_with(|| format!("ro{n}"));
        }
    }
    for (e, isim) in &sutun_adlari {
        oto.push_str(&format!("<style:style style:name=\"{isim}\" style:family=\"table-column\"><style:table-column-properties fo:break-before=\"auto\" style:column-width=\"{}\"/></style:style>", uzunluk((*e as f32 / 100.0).max(0.0))));
    }
    for (b, isim) in &satir_adlari {
        let px = (*b as f32 / 100.0).max(0.0);
        let optimal = if (px - SATIR_BOYU).abs() < 0.01 { "true" } else { "false" };
        oto.push_str(&format!("<style:style style:name=\"{isim}\" style:family=\"table-row\"><style:table-row-properties style:row-height=\"{}\" fo:break-before=\"auto\" style:use-optimal-row-height=\"{optimal}\"/></style:style>", uzunluk(px)));
    }
    for (si, s) in k.sayfalar.iter().enumerate() {
        let renk = s.sekme_rengi.map(|r| format!(" tableooo:tab-color=\"#{r:06x}\"")).unwrap_or_default();
        oto.push_str(&format!("<style:style style:name=\"ta{si}\" style:family=\"table\" style:master-page-name=\"Default\"><style:table-properties table:display=\"{}\" style:writing-mode=\"lr-tb\"{renk}/></style:style>", s.gizli == 0));
    }

    let mut govde = String::new();
    let bos_hucre = Hucre::default();
    for (si, s) in k.sayfalar.iter().enumerate() {
        govde.push_str(&format!("<table:table table:name=\"{}\" table:style-name=\"ta{si}\">", kac(&s.ad)));
        let kul = s.kullanilan();
        let mut son_sutun = kul.map_or(0, |a| a.sutun);
        let mut son_satir = kul.map_or(0, |a| a.satir);
        for m in &s.birlesik {
            son_sutun = son_sutun.max(m.son.sutun);
            son_satir = son_satir.max(m.son.satir);
        }
        for a in s.yorumlar.keys() {
            son_sutun = son_sutun.max(a.sutun);
            son_satir = son_satir.max(a.satir);
        }
        if let Some((&c, _)) = s.sutun_en.iter().next_back() {
            son_sutun = son_sutun.max(c);
        }
        if let Some((&r, _)) = s.satir_boy.iter().next_back() {
            son_satir = son_satir.max(r);
        }
        // Sütun öğeleri biçimli sütunları da kapsar; hücreler yalnız kullanılan alana yazılır.
        let son_kolon = son_sutun.max(s.sutun_stil.iter().map(|x| x.1.min(1023)).max().unwrap_or(0));
        // Sütunlar (aynı en ve biçimdekiler tek öğe)
        let sutun = |c: u32| -> (String, String) {
            let e = s.sutun_en.get(&c).copied().unwrap_or(SUTUN_ENI);
            let ds_ = s.sutun_stil.iter().find(|(b, e, _)| (*b..=*e).contains(&c)).map_or(0, |x| x.2);
            (sutun_adlari.get(&anahtar(e)).cloned().unwrap_or_default(), ce(ds_))
        };
        let mut c = 0;
        while c <= son_kolon {
            let x = sutun(c);
            let mut n = 1;
            while c + n <= son_kolon && sutun(c + n) == x {
                n += 1;
            }
            let gizli = s.sutun_en.get(&c).is_some_and(|&e| e <= 0.0);
            let tekrar = if n > 1 { format!(" table:number-columns-repeated=\"{n}\"") } else { String::new() };
            let gorunurluk = if gizli { " table:visibility=\"collapse\"" } else { "" };
            govde.push_str(&format!("<table:table-column table:style-name=\"{}\"{tekrar}{gorunurluk} table:default-cell-style-name=\"{}\"/>", x.0, x.1));
            c += n;
        }
        // Satırlar
        let mut satirlar: BTreeMap<u32, BTreeMap<u32, (&Hucre, Adres)>> = BTreeMap::new();
        for (a, h) in &s.hucreler {
            satirlar.entry(a.satir).or_default().insert(a.sutun, (h, *a));
        }
        // Boş hücredeki yorum da hücre öğesi ister.
        for a in s.yorumlar.keys() {
            satirlar.entry(a.satir).or_default().entry(a.sutun).or_insert((&bos_hucre, *a));
        }
        let ortulu = |a: Adres| s.birlesik.iter().any(|m| m.icinde(a) && m.bas != a);
        let bos_satir_ozeti = |r: u32| -> (Option<f32>, Option<u32>) { (s.satir_boy.get(&r).copied(), s.satir_stil.get(&r).copied()) };
        let mut r = 0;
        while r <= son_satir {
            let ortulu_var = s.birlesik.iter().any(|m| m.bas.satir < r && r <= m.son.satir);
            if !satirlar.contains_key(&r) && !ortulu_var {
                // Boş satırlar art arda tek öğe.
                let x = bos_satir_ozeti(r);
                let mut n = 1;
                while r + n <= son_satir && !satirlar.contains_key(&(r + n)) && bos_satir_ozeti(r + n) == x && !s.birlesik.iter().any(|m| m.bas.satir < r + n && r + n <= m.son.satir) {
                    n += 1;
                }
                let boy = x.0.unwrap_or(SATIR_BOYU);
                let tekrar = if n > 1 { format!(" table:number-rows-repeated=\"{n}\"") } else { String::new() };
                let gorunurluk = if boy <= 0.0 { " table:visibility=\"collapse\"" } else { "" };
                let ds_ = x.1.map(|i| format!(" table:default-cell-style-name=\"{}\"", ce(i))).unwrap_or_default();
                govde.push_str(&format!("<table:table-row table:style-name=\"{}\"{tekrar}{gorunurluk}{ds_}><table:table-cell table:number-columns-repeated=\"{}\"/></table:table-row>", satir_adlari.get(&anahtar(boy)).cloned().unwrap_or_default(), son_sutun + 1));
                r += n;
                continue;
            }
            let boy = s.satir_boy.get(&r).copied().unwrap_or(SATIR_BOYU);
            let gorunurluk = if boy <= 0.0 { " table:visibility=\"collapse\"" } else { "" };
            let ds_ = s.satir_stil.get(&r).map(|i| format!(" table:default-cell-style-name=\"{}\"", ce(*i))).unwrap_or_default();
            govde.push_str(&format!("<table:table-row table:style-name=\"{}\"{gorunurluk}{ds_}>", satir_adlari.get(&anahtar(boy)).cloned().unwrap_or_default()));
            let bos = BTreeMap::new();
            let hucreler = satirlar.get(&r).unwrap_or(&bos);
            let mut c = 0;
            while c <= son_sutun {
                let a = Adres::yeni(r, c);
                if ortulu(a) {
                    govde.push_str("<table:covered-table-cell/>");
                    c += 1;
                    continue;
                }
                let Some(&(h, _)) = hucreler.get(&c) else {
                    // Art arda boş hücreler
                    let mut n = 1;
                    while c + n <= son_sutun && !hucreler.contains_key(&(c + n)) && !ortulu(Adres::yeni(r, c + n)) && s.birlesik.iter().all(|m| m.bas != Adres::yeni(r, c + n)) && s.birlesik.iter().all(|m| m.bas != a) {
                        n += 1;
                    }
                    let tekrar = if n > 1 { format!(" table:number-columns-repeated=\"{n}\"") } else { String::new() };
                    let yay = s.birlesik.iter().find(|m| m.bas == a).map(|m| format!(" table:number-columns-spanned=\"{}\" table:number-rows-spanned=\"{}\"", m.son.sutun - m.bas.sutun + 1, m.son.satir - m.bas.satir + 1)).unwrap_or_default();
                    govde.push_str(&format!("<table:table-cell{tekrar}{yay}/>"));
                    c += n;
                    continue;
                };
                let st = k.stil(h.stil);
                let mut o = format!("<table:table-cell table:style-name=\"{}\"", ce(h.stil));
                if let Some(m) = s.birlesik.iter().find(|m| m.bas == a) {
                    o.push_str(&format!(" table:number-columns-spanned=\"{}\" table:number-rows-spanned=\"{}\"", m.son.sutun - m.bas.sutun + 1, m.son.satir - m.bas.satir + 1));
                }
                if let Icerik::Formul(e) = &h.icerik {
                    o.push_str(&format!(" table:formula=\"of:={}\"", kac(&formul::yaz_odf(e))));
                }
                let d = k.deger(si, a);
                o.push_str(&deger_oznitelikleri(&d, &st.sayi));
                o.push('>');
                if let Some(y) = s.yorumlar.get(&a) {
                    o.push_str("<office:annotation>");
                    if !y.yazar.is_empty() {
                        o.push_str(&format!("<dc:creator>{}</dc:creator>", kac(&y.yazar)));
                    }
                    o.push_str(&paragraflar(&y.metin, None));
                    o.push_str("</office:annotation>");
                }
                let metin = match &d {
                    Deger::Bos => String::new(),
                    _ => suzgec::gorunen(k, si, a),
                };
                if !metin.is_empty() || matches!(d, Deger::Metin(_)) {
                    o.push_str(&paragraflar(&metin, s.kopruler.get(&a).map(|x| x.as_ref())));
                }
                o.push_str("</table:table-cell>");
                govde.push_str(&o);
                c += 1;
            }
            govde.push_str("</table:table-row>");
            r += 1;
        }
        let yerel: Vec<&TanimliAd> = k.adlar.iter().filter(|t| t.kapsam.as_deref() == Some(s.ad.as_str())).collect();
        govde.push_str(&adlar_xml(&yerel, &s.ad));
        govde.push_str("</table:table>");
    }
    let genel: Vec<&TanimliAd> = k.adlar.iter().filter(|t| t.kapsam.is_none()).collect();
    govde.push_str(&adlar_xml(&genel, k.sayfalar.first().map_or("Sayfa1", |s| s.ad.as_str())));

    let ns = format!(
        "xmlns:office=\"{OFFICE}\" xmlns:style=\"{STYLE}\" xmlns:text=\"{TEXT}\" xmlns:table=\"{TABLE}\" xmlns:fo=\"{FO}\" xmlns:number=\"{NUMBER}\" xmlns:xlink=\"{XLINK}\" xmlns:dc=\"http://purl.org/dc/elements/1.1/\" xmlns:tableooo=\"{TABLEOOO}\" xmlns:of=\"urn:oasis:names:tc:opendocument:xmlns:of:1.2\" xmlns:calcext=\"urn:org:documentfoundation:names:experimental:calc:xmlns:calcext:1.0\""
    );
    let icerik = format!("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<office:document-content {ns} office:version=\"1.3\"><office:automatic-styles>{oto}</office:automatic-styles><office:body><office:spreadsheet>{govde}</office:spreadsheet></office:body></office:document-content>");
    let stiller = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<office:document-styles {ns} office:version=\"1.3\"><office:styles><style:default-style style:family=\"table-cell\"><style:paragraph-properties style:tab-stop-distance=\"1.25cm\"/><style:text-properties style:font-name=\"Liberation Sans\" fo:font-size=\"11pt\" style:font-size-asian=\"11pt\" style:font-size-complex=\"11pt\"/></style:default-style><style:style style:name=\"Default\" style:family=\"table-cell\"/></office:styles><office:automatic-styles><style:page-layout style:name=\"pm1\"><style:page-layout-properties style:writing-mode=\"lr-tb\"/></style:page-layout></office:automatic-styles><office:master-styles><style:master-page style:name=\"Default\" style:page-layout-name=\"pm1\"/></office:master-styles></office:document-styles>"
    );
    let meta = format!("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<office:document-meta xmlns:office=\"{OFFICE}\" xmlns:meta=\"urn:oasis:names:tc:opendocument:xmlns:meta:1.0\" office:version=\"1.3\"><office:meta><meta:generator>Yazıt</meta:generator></office:meta></office:document-meta>");
    let ayarlar = ayarlar_xml(k);
    let manifest = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<manifest:manifest xmlns:manifest=\"urn:oasis:names:tc:opendocument:xmlns:manifest:1.0\" manifest:version=\"1.3\"><manifest:file-entry manifest:full-path=\"/\" manifest:version=\"1.3\" manifest:media-type=\"application/vnd.oasis.opendocument.spreadsheet\"/><manifest:file-entry manifest:full-path=\"content.xml\" manifest:media-type=\"text/xml\"/><manifest:file-entry manifest:full-path=\"styles.xml\" manifest:media-type=\"text/xml\"/><manifest:file-entry manifest:full-path=\"meta.xml\" manifest:media-type=\"text/xml\"/><manifest:file-entry manifest:full-path=\"settings.xml\" manifest:media-type=\"text/xml\"/></manifest:manifest>";

    let hata = |e: std::io::Error| e.to_string();
    let mut z = zip::ZipWriter::new(w);
    z.start_file("mimetype", zip::write::FileOptions::default().compression_method(zip::CompressionMethod::Stored)).map_err(|e| e.to_string())?;
    z.write_all(MIMETYPE.as_bytes()).map_err(hata)?;
    let sikistir = zip::write::FileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    for (yol, veri) in [("content.xml", icerik.as_str()), ("styles.xml", stiller.as_str()), ("meta.xml", meta.as_str()), ("settings.xml", ayarlar.as_str()), ("META-INF/manifest.xml", manifest)] {
        z.start_file(yol, sikistir).map_err(|e| e.to_string())?;
        z.write_all(veri.as_bytes()).map_err(hata)?;
    }
    z.finish().map_err(|e| e.to_string())?;
    Ok(kayip)
}

fn adlar_xml(adlar: &[&TanimliAd], ilk_sayfa: &str) -> String {
    if adlar.is_empty() {
        return String::new();
    }
    let taban = format!("${}.$A$1", if ilk_sayfa.chars().all(|c| c.is_alphanumeric() || c == '_') { ilk_sayfa.to_string() } else { format!("'{}'", ilk_sayfa.replace('\'', "''")) });
    let mut o = String::from("<table:named-expressions>");
    for t in adlar {
        let Some(e) = &t.ifade else { continue };
        match formul::odf_aralik(e) {
            Some(a) => o.push_str(&format!("<table:named-range table:name=\"{}\" table:base-cell-address=\"{}\" table:cell-range-address=\"{}\"/>", kac(&t.ad), kac(&taban), kac(&a))),
            None => o.push_str(&format!("<table:named-expression table:name=\"{}\" table:base-cell-address=\"{}\" table:expression=\"of:={}\"/>", kac(&t.ad), kac(&taban), kac(&formul::yaz_odf(e)))),
        }
    }
    o.push_str("</table:named-expressions>");
    o
}

fn ayarlar_xml(k: &Kitap) -> String {
    let oge = |ad: &str, tur: &str, v: &str| format!("<config:config-item config:name=\"{ad}\" config:type=\"{tur}\">{v}</config:config-item>");
    let mut tablolar = String::new();
    for s in &k.sayfalar {
        let (dr, dc) = s.donuk;
        tablolar.push_str(&format!("<config:config-item-map-entry config:name=\"{}\">", kac(&s.ad)));
        tablolar.push_str(&oge("CursorPositionX", "int", &s.imlec.sutun.to_string()));
        tablolar.push_str(&oge("CursorPositionY", "int", &s.imlec.satir.to_string()));
        tablolar.push_str(&oge("HorizontalSplitMode", "short", if dc > 0 { "2" } else { "0" }));
        tablolar.push_str(&oge("VerticalSplitMode", "short", if dr > 0 { "2" } else { "0" }));
        tablolar.push_str(&oge("HorizontalSplitPosition", "int", &dc.to_string()));
        tablolar.push_str(&oge("VerticalSplitPosition", "int", &dr.to_string()));
        tablolar.push_str(&oge("ActiveSplitRange", "short", "2"));
        tablolar.push_str(&oge("PositionLeft", "int", "0"));
        tablolar.push_str(&oge("PositionRight", "int", &dc.to_string()));
        tablolar.push_str(&oge("PositionTop", "int", "0"));
        tablolar.push_str(&oge("PositionBottom", "int", &dr.to_string()));
        tablolar.push_str(&oge("ShowGrid", "boolean", if s.kilavuz { "true" } else { "false" }));
        tablolar.push_str("</config:config-item-map-entry>");
    }
    let etkin = k.sayfalar.get(k.etkin).map_or(String::new(), |s| kac(&s.ad));
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<office:document-settings xmlns:office=\"{OFFICE}\" xmlns:config=\"{CONFIG}\" office:version=\"1.3\"><office:settings><config:config-item-set config:name=\"ooo:view-settings\"><config:config-item-map-indexed config:name=\"Views\"><config:config-item-map-entry>{}<config:config-item-map-named config:name=\"Tables\">{tablolar}</config:config-item-map-named>{}</config:config-item-map-entry></config:config-item-map-indexed></config:config-item-set></office:settings></office:document-settings>",
        oge("ViewId", "string", "view1"),
        oge("ActiveTable", "string", &etkin)
    )
}

#[cfg(test)]
mod testler {
    use super::*;

    #[test]
    fn formul_cevirisi() {
        assert_eq!(formul::odf_den("of:=SUM([.A1:.B2];1)"), "SUM(A1:B2,1)");
        assert_eq!(formul::odf_den("of:=[$Sayfa2.$A$1]+['Ders notları'.B3:.C4]"), "Sayfa2!$A$1+'Ders notları'!B3:C4");
        assert_eq!(formul::odf_den("of:=IF([.A1]>0;\"a;b\";\"x\"\"y\")"), "IF(A1>0,\"a;b\",\"x\"\"y\")");
        assert_eq!(formul::odf_den("of:=COM.MICROSOFT.XLOOKUP([.A1];[.B1:.B3];[.C1:.C3])"), "XLOOKUP(A1,B1:B3,C1:C3)");
        let e = formul::coz("SUM(Veri!A1:B2,3)*IF(TRUE,1,2)", false).unwrap();
        assert_eq!(formul::yaz_odf(&e), "SUM([$Veri.A1:.B2];3)*IF(TRUE();1;2)");
        // Gidiş-dönüş
        let geri = formul::coz(&formul::odf_den(&format!("of:={}", formul::yaz_odf(&e))), false).unwrap();
        assert_eq!(formul::yaz(&geri, false), formul::yaz(&e, false));
    }

    #[test]
    fn sure_ve_tarih() {
        assert_eq!(sure_degeri("PT12H30M00S"), Some(0.5 + 30.0 / 1440.0));
        assert_eq!(tarih_degeri("2024-03-05"), Some(gorunus::tarih_sira(NaiveDate::from_ymd_opt(2024, 3, 5).unwrap())));
        assert!((tarih_degeri("2024-03-05T12:00:00").unwrap().fract() - 0.5).abs() < 1e-9);
    }

    #[test]
    fn sayi_bicimleri() {
        for kod in ["0.00", "#,##0", "0%", "0.00%", "dd.mm.yyyy", "hh:mm:ss", "#,##0.00\\ \"₺\"", "@", "0.00E+00", "d mmmm yyyy"] {
            let x = sayi_stili(kod, "N1").unwrap();
            let sar = format!("<a xmlns:number=\"{NUMBER}\" xmlns:style=\"{STYLE}\" xmlns:fo=\"{FO}\">{x}</a>");
            let d = Document::parse(&sar).unwrap();
            let n = d.root_element().first_element_child().unwrap();
            let geri = sayi_kodu(n, &HashMap::new());
            let beklenen = match kod {
                "#,##0.00\\ \"₺\"" => "#,##0.00\" ₺\"",
                k => k,
            };
            assert_eq!(geri, beklenen, "{kod}");
        }
        assert!(sayi_stili("", "N1").is_none());
    }

    #[test]
    fn gidis_donus() {
        let mut k = Kitap::yeni();
        k.sayfalar[0].ad = "Notlar".into();
        k.sayfalar.push(Sayfa::yeni("Özet sayfa"));
        let kalin = k.stil_ekle(Stil { kalin: true, dolgu: Some(0xFFEE00), yatay: Yatay::Orta, kenar: Kenarlar { alt: Some(Kenar { kalinlik: 2, renk: 0x112233 }), ..Default::default() }, ..Stil::default() });
        let tarih = k.stil_ekle(Stil { sayi: Rc::from(gorunus::TARIH), ..Stil::default() });
        let yuzde = k.stil_ekle(Stil { sayi: Rc::from("0.0%"), italik: true, boyut: 140, ..Stil::default() });
        let s = &mut k.sayfalar[0];
        s.koy(Adres::yeni(0, 0), Hucre { icerik: Icerik::Metin("Ad  Soyad".into()), stil: kalin });
        s.icerik_koy(Adres::yeni(1, 0), Icerik::Metin("İki\nsatır".into()));
        s.icerik_koy(Adres::yeni(1, 1), Icerik::Sayi(12.5));
        s.icerik_koy(Adres::yeni(2, 1), Icerik::Sayi(7.0));
        s.icerik_koy(Adres::yeni(3, 1), Icerik::Formul(Rc::new(formul::coz("SUM(B2:B3)", false).unwrap())));
        s.koy(Adres::yeni(4, 1), Hucre { icerik: Icerik::Sayi(45356.0), stil: tarih });
        s.koy(Adres::yeni(5, 1), Hucre { icerik: Icerik::Sayi(0.125), stil: yuzde });
        s.icerik_koy(Adres::yeni(6, 1), Icerik::Mantik(true));
        s.birlesik.push(Aralik::iki(Adres::yeni(0, 0), Adres::yeni(0, 2)));
        s.sutun_en.insert(0, 150.0);
        s.satir_boy.insert(2, 0.0);
        s.donuk = (1, 0);
        s.kopruler.insert(Adres::yeni(1, 0), Rc::from("https://example.org"));
        s.yorumlar.insert(Adres::yeni(1, 1), super::super::model::Yorum { yazar: "Ayşe".into(), metin: "Kontrol\nedildi".into() });
        s.yorumlar.insert(Adres::yeni(8, 3), super::super::model::Yorum { yazar: String::new(), metin: "boş hücre".into() });
        k.sayfalar[1].icerik_koy(Adres::yeni(0, 0), Icerik::Formul(Rc::new(formul::coz("Notlar!B4*2", false).unwrap())));
        k.sayfalar[1].gizli = 1;
        k.adlar.push(TanimliAd::yeni("Puanlar", None, "Notlar!$B$2:$B$3"));
        k.etkin = 0;
        k.yeniden_hesapla();

        let mut v = Cursor::new(Vec::new());
        assert!(yaz(&k, &mut v).unwrap().is_empty());
        let bayt = v.into_inner();
        assert!(ods_mu(&bayt));
        let (g, uyari) = oku(&bayt).unwrap();
        assert!(uyari.is_empty(), "{uyari:?}");
        assert_eq!(g.sayfalar.len(), 2);
        assert_eq!(g.sayfalar[1].ad, "Özet sayfa");
        assert_eq!(g.sayfalar[1].gizli, 1);
        let s = &g.sayfalar[0];
        let ic = |r, c| s.hucre(Adres::yeni(r, c)).map(|h| h.icerik.clone());
        assert!(matches!(ic(0, 0), Some(Icerik::Metin(m)) if &*m == "Ad  Soyad"));
        assert!(matches!(ic(1, 0), Some(Icerik::Metin(m)) if &*m == "İki\nsatır"));
        assert!(matches!(ic(3, 1), Some(Icerik::Formul(_))));
        assert_eq!(g.deger(0, Adres::yeni(3, 1)), Deger::Sayi(19.5));
        assert_eq!(g.deger(1, Adres::yeni(0, 0)), Deger::Sayi(39.0));
        assert_eq!(g.deger(0, Adres::yeni(4, 1)), Deger::Sayi(45356.0));
        assert_eq!(&*g.stil(s.hucre(Adres::yeni(4, 1)).unwrap().stil).sayi, gorunus::TARIH);
        let st = g.stil(s.hucre(Adres::yeni(5, 1)).unwrap().stil);
        assert_eq!((&*st.sayi, st.italik, st.boyut), ("0.0%", true, 140));
        assert!(matches!(ic(6, 1), Some(Icerik::Mantik(true))));
        let st = g.stil(s.hucre(Adres::yeni(0, 0)).unwrap().stil);
        assert!(st.kalin && st.dolgu == Some(0xFFEE00) && st.yatay == Yatay::Orta);
        assert_eq!(st.kenar.alt.map(|k| (k.kalinlik, k.renk)), Some((2, 0x112233)));
        assert_eq!(s.birlesik, vec![Aralik::iki(Adres::yeni(0, 0), Adres::yeni(0, 2))]);
        assert_eq!(s.sutun_en.get(&0), Some(&150.0));
        assert_eq!(s.satir_boy.get(&2), Some(&0.0));
        assert_eq!(s.donuk, (1, 0));
        assert_eq!(s.kopruler.get(&Adres::yeni(1, 0)).map(|x| x.as_ref()), Some("https://example.org"));
        assert_eq!(g.adlar.len(), 1);
        assert_eq!(g.adlar[0].formul, "Notlar!$B$2:$B$3");
        assert_eq!(s.yorumlar.get(&Adres::yeni(1, 1)), Some(&super::super::model::Yorum { yazar: "Ayşe".into(), metin: "Kontrol\nedildi".into() }));
        assert_eq!(s.yorumlar.get(&Adres::yeni(8, 3)).map(|y| y.metin.as_str()), Some("boş hücre"));
        assert!(s.hucre(Adres::yeni(8, 3)).is_none_or(|h| matches!(h.icerik, Icerik::Bos)));
    }
}

