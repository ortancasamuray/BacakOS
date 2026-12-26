//! PowerPoint PPTX okuma ve yazma.
//!
//! Okurken ana slayt → yerleşim → slayt kalıtımı (yer tutucu konumları, metin
//! stilleri, arka plan), tema renkleri ve yazı tipleri, şekil stilleri ve
//! gruplar çözülür; ana slaytın ve yerleşimin süs nesneleri (logo, çizgi…)
//! slayta katılır. Yazarken her değer açıkça yazılır; paket tek ana slayt ve
//! tek yerleşimle sıfırdan kurulur.

use bacak_sdk::dil::{tr, trf};
use std::collections::HashMap;
use std::io::{Read, Seek, Write};
use std::rc::Rc;

use roxmltree::{Document, Node};

use super::model::*;
use super::sekil::{Komut, Yol};

pub struct Okuma {
    pub sunum: Sunum,
    pub uyarilar: Vec<String>,
}

// ---------------------------------------------------------------- paket

struct Paket {
    dosyalar: HashMap<String, Vec<u8>>,
}

impl Paket {
    fn ac<R: Read + Seek>(r: R) -> Result<Paket, String> {
        let mut z = zip::ZipArchive::new(r).map_err(|e| trf("PPTX paketi okunamadı: {}", &[&e]))?;
        let mut dosyalar = HashMap::new();
        for i in 0..z.len() {
            let mut f = z.by_index(i).map_err(|e| e.to_string())?;
            if f.is_dir() {
                continue;
            }
            let mut v = Vec::new();
            f.read_to_end(&mut v).map_err(|e| e.to_string())?;
            dosyalar.insert(f.name().trim_start_matches('/').to_string(), v);
        }
        Ok(Paket { dosyalar })
    }

    fn metin(&self, yol: &str) -> Option<String> {
        self.dosyalar.get(yol).map(|b| String::from_utf8_lossy(b).trim_start_matches('\u{feff}').to_string())
    }

    /// Parçanın dış bağlantıları (TargetMode="External"): kimlik → adres.
    fn harici(&self, parca: &str) -> HashMap<String, String> {
        let (dizin, ad) = parca.rsplit_once('/').unwrap_or(("", parca));
        let rels = if dizin.is_empty() { format!("_rels/{ad}.rels") } else { format!("{dizin}/_rels/{ad}.rels") };
        let mut m = HashMap::new();
        let Some(x) = self.metin(&rels) else { return m };
        let Ok(d) = Document::parse(&x) else { return m };
        for r in d.descendants().filter(|n| n.tag_name().name() == "Relationship") {
            if let (Some(id), Some(h), Some("External")) = (r.attribute("Id"), r.attribute("Target"), r.attribute("TargetMode")) {
                m.insert(id.to_string(), h.to_string());
            }
        }
        m
    }

    /// Parçanın ilişkileri: kimlik → (mutlak hedef, tür sonu).
    fn iliskiler(&self, parca: &str) -> HashMap<String, (String, String)> {
        let (dizin, ad) = parca.rsplit_once('/').unwrap_or(("", parca));
        let rels = if dizin.is_empty() { format!("_rels/{ad}.rels") } else { format!("{dizin}/_rels/{ad}.rels") };
        let mut m = HashMap::new();
        let Some(x) = self.metin(&rels) else { return m };
        let Ok(d) = Document::parse(&x) else { return m };
        for r in d.descendants().filter(|n| n.has_tag_name("Relationship") || n.tag_name().name() == "Relationship") {
            let (Some(id), Some(hedef)) = (r.attribute("Id"), r.attribute("Target")) else { continue };
            if r.attribute("TargetMode") == Some("External") {
                continue;
            }
            let tur = r.attribute("Type").unwrap_or("").rsplit('/').next().unwrap_or("").to_string();
            m.insert(id.to_string(), (cozumle(dizin, hedef), tur));
        }
        m
    }
}

/// `dizin` içindeki göreli hedefi paket içi mutlak yola çevirir.
fn cozumle(dizin: &str, hedef: &str) -> String {
    if let Some(h) = hedef.strip_prefix('/') {
        return h.to_string();
    }
    let mut parcalar: Vec<&str> = if dizin.is_empty() { Vec::new() } else { dizin.split('/').collect() };
    for p in hedef.split('/') {
        match p {
            ".." => {
                parcalar.pop();
            }
            "." | "" => {}
            _ => parcalar.push(p),
        }
    }
    parcalar.join("/")
}

fn cocuk<'a, 'i>(n: Node<'a, 'i>, ad: &str) -> Option<Node<'a, 'i>> {
    n.children().find(|c| c.is_element() && c.tag_name().name() == ad)
}

fn cocuklar<'a, 'i: 'a>(n: Node<'a, 'i>, ad: &'a str) -> impl Iterator<Item = Node<'a, 'i>> + 'a {
    n.children().filter(move |c| c.is_element() && c.tag_name().name() == ad)
}

fn yol<'a, 'i>(n: Node<'a, 'i>, adlar: &[&str]) -> Option<Node<'a, 'i>> {
    let mut d = n;
    for a in adlar {
        d = cocuk(d, a)?;
    }
    Some(d)
}

fn sayi<T: std::str::FromStr>(n: Node, ad: &str) -> Option<T> {
    n.attribute(ad).and_then(|v| v.parse().ok())
}

fn bool_ozn(n: Node, ad: &str) -> Option<bool> {
    n.attribute(ad).map(|v| v == "1" || v == "true")
}

fn r_kimlik<'a>(n: Node<'a, '_>, ad: &str) -> Option<&'a str> {
    n.attributes().find(|a| a.name() == ad && a.namespace().is_some_and(|ns| ns.contains("relationships"))).map(|a| a.value())
}

// ---------------------------------------------------------------- tema ve renk

#[derive(Clone, Default)]
struct Tema {
    renkler: HashMap<String, u32>,
    baslik_font: Option<Rc<str>>,
    govde_font: Option<Rc<str>>,
    cizgi_kalinliklari: Vec<i64>,
    /// Temanın XML'i: `fillRef` dolgu stilleri (degradeler) gerektiğinde buradan okunur.
    xml: Rc<str>,
}

fn tema_oku(x: &str) -> Tema {
    let mut t = Tema { xml: x.into(), ..Tema::default() };
    let Ok(d) = Document::parse(x) else { return t };
    if let Some(cs) = d.descendants().find(|n| n.tag_name().name() == "clrScheme") {
        for c in cs.children().filter(Node::is_element) {
            if let Some(r) = temel_renk(c, &HashMap::new(), &HashMap::new(), None) {
                t.renkler.insert(c.tag_name().name().to_string(), r);
            }
        }
    }
    let font = |ad: &str| -> Option<Rc<str>> {
        d.descendants().find(|n| n.tag_name().name() == ad).and_then(|n| cocuk(n, "latin")).and_then(|l| l.attribute("typeface")).filter(|f| !f.is_empty()).map(Into::into)
    };
    t.baslik_font = font("majorFont");
    t.govde_font = font("minorFont");
    if let Some(l) = d.descendants().find(|n| n.tag_name().name() == "lnStyleLst") {
        t.cizgi_kalinliklari = cocuklar(l, "ln").map(|n| sayi(n, "w").unwrap_or(12_700)).collect();
    }
    t
}

const HAZIR_RENKLER: [(&str, u32); 16] = [
    ("black", 0x000000),
    ("white", 0xFFFFFF),
    ("red", 0xFF0000),
    ("green", 0x008000),
    ("blue", 0x0000FF),
    ("yellow", 0xFFFF00),
    ("gray", 0x808080),
    ("grey", 0x808080),
    ("orange", 0xFFA500),
    ("purple", 0x800080),
    ("navy", 0x000080),
    ("silver", 0xC0C0C0),
    ("maroon", 0x800000),
    ("olive", 0x808000),
    ("teal", 0x008080),
    ("lime", 0x00FF00),
];

/// Renk düğümünün (srgbClr, schemeClr…) değeri; değiştiriciler uygulanır.
fn temel_renk(n: Node, tema: &HashMap<String, u32>, harita: &HashMap<String, String>, ph: Option<u32>) -> Option<u32> {
    let el = if matches!(n.tag_name().name(), "srgbClr" | "schemeClr" | "sysClr" | "prstClr" | "scrgbClr" | "hslClr") {
        n
    } else {
        n.children().find(|c| matches!(c.tag_name().name(), "srgbClr" | "schemeClr" | "sysClr" | "prstClr" | "scrgbClr" | "hslClr"))?
    };
    let taban = match el.tag_name().name() {
        "srgbClr" => u32::from_str_radix(el.attribute("val")?, 16).ok()?,
        "sysClr" => el.attribute("lastClr").and_then(|v| u32::from_str_radix(v, 16).ok()).unwrap_or(if el.attribute("val") == Some("window") { 0xFFFFFF } else { 0 }),
        "prstClr" => HAZIR_RENKLER.iter().find(|(a, _)| Some(*a) == el.attribute("val")).map_or(0, |(_, r)| *r),
        "scrgbClr" => {
            let c = |a| ((sayi::<f64>(el, a).unwrap_or(0.0) / 100_000.0).clamp(0.0, 1.0) * 255.0).round() as u32;
            (c("r") << 16) | (c("g") << 8) | c("b")
        }
        "hslClr" => rgb_hsl(sayi::<f64>(el, "hue").unwrap_or(0.0) / 21_600_000.0, sayi::<f64>(el, "sat").unwrap_or(0.0) / 100_000.0, sayi::<f64>(el, "lum").unwrap_or(0.0) / 100_000.0),
        _ => {
            let ad = el.attribute("val")?;
            if ad == "phClr" {
                ph.unwrap_or(0)
            } else {
                let gercek = harita.get(ad).map(String::as_str).unwrap_or(match ad {
                    "bg1" => "lt1",
                    "tx1" => "dk1",
                    "bg2" => "lt2",
                    "tx2" => "dk2",
                    a => a,
                });
                *tema.get(gercek).unwrap_or(&0)
            }
        }
    };
    let mut r = taban;
    for m in el.children().filter(Node::is_element) {
        let v = sayi::<f64>(m, "val").unwrap_or(100_000.0) / 100_000.0;
        match m.tag_name().name() {
            "lumMod" => {
                let (h, s, l) = hsl(r);
                r = rgb_hsl(h, s, (l * v).clamp(0.0, 1.0));
            }
            "lumOff" => {
                let (h, s, l) = hsl(r);
                r = rgb_hsl(h, s, (l + v).clamp(0.0, 1.0));
            }
            "tint" => {
                let f = |c: u32| ((c as f64) + (255.0 - c as f64) * (1.0 - v)).round() as u32;
                r = (f((r >> 16) & 255) << 16) | (f((r >> 8) & 255) << 8) | f(r & 255);
            }
            "shade" => {
                let f = |c: u32| ((c as f64) * v).round() as u32;
                r = (f((r >> 16) & 255) << 16) | (f((r >> 8) & 255) << 8) | f(r & 255);
            }
            "satMod" => {
                let (h, s, l) = hsl(r);
                r = rgb_hsl(h, (s * v).clamp(0.0, 1.0), l);
            }
            _ => {}
        }
    }
    Some(r & 0xFF_FFFF)
}

// ---------------------------------------------------------------- metin stilleri

#[derive(Clone, Default, Debug)]
struct Duzey {
    punto: Option<u32>,
    kalin: Option<bool>,
    italik: Option<bool>,
    alti: Option<bool>,
    ustu: Option<bool>,
    renk: Option<u32>,
    font: Option<Rc<str>>,
    hiza: Option<Hiza>,
    madde: Option<Option<char>>,
    sol: Option<i64>,
    asili: Option<i64>,
    aralik: Option<f64>,
    once: Option<i64>,
    sonra: Option<i64>,
}

impl Duzey {
    fn uzerine(&mut self, o: &Duzey) {
        macro_rules! al {
            ($($a:ident),*) => {$( if o.$a.is_some() { self.$a = o.$a.clone(); } )*};
        }
        al!(punto, kalin, italik, alti, ustu, renk, font, hiza, madde, sol, asili, aralik, once, sonra);
    }

    fn bicim(&self) -> Bicim {
        Bicim {
            punto: self.punto.unwrap_or(1800),
            kalin: self.kalin.unwrap_or(false),
            italik: self.italik.unwrap_or(false),
            alti: self.alti.unwrap_or(false),
            ustu: self.ustu.unwrap_or(false),
            renk: self.renk.unwrap_or(0),
            yazi_tipi: self.font.clone(),
            kopru: None,
        }
    }
}

/// Dokuz düzeylik stil listesi.
type Liste = [Duzey; 9];

struct Baglam<'a> {
    paket: &'a Paket,
    tema: &'a Tema,
    harita: &'a HashMap<String, String>,
    uyarilar: &'a mut Vec<String>,
    /// Okunan her nesnenin `cNvPr id`si (çıktıyla aynı sırada; animasyon hedefleri için).
    kimlikler: Vec<u32>,
    /// Son `dolgu` çağrısının degradesi.
    son_degrade: Option<Rc<Degrade>>,
    /// Gruplar korunur (slaytta); hesap tablosu çizimlerinde açılır.
    grup_koru: bool,
    /// Okunan parçanın ilişkileri ve dış bağlantıları (köprüler için).
    parca: String,
    rels: HashMap<String, (String, String)>,
    harici: HashMap<String, String>,
    slayt_yollari: Vec<String>,
    /// Slayttaki tarih, alt bilgi, slayt no yer tutucuları.
    altbilgi: Option<AltBilgi>,
}

/// Elemanın kendi `cNvPr id`si.
fn kimlik(c: Node) -> u32 {
    c.descendants().find(|n| n.tag_name().name() == "cNvPr").and_then(|n| sayi(n, "id")).unwrap_or(0)
}

/// Bilinen tablo stilleri: kimlik → vurgu rengi adı.
fn tablo_stili(id: &str) -> Option<&'static str> {
    Some(match id.trim_matches(|c| c == '{' || c == '}').to_ascii_uppercase().as_str() {
        "5C22544A-7EE6-4342-B048-85BDC9FD1C3A" => "accent1",
        "21E4AEA4-8DFA-4A89-87EB-49C32662AFE8" => "accent2",
        "F5AB1C69-6EDB-4FF4-983F-18BD219EF322" => "accent3",
        "00A15C55-8517-42AA-B614-E9B94910E393" => "accent4",
        "7DF18680-E054-41AD-8BC1-D1AEF772440D" => "accent5",
        "93296810-A885-4BE3-A3E7-6D5BEEA58F35" => "accent6",
        "073A0DAA-6AF3-43AB-8588-CEC1D06C72B9" => "dk1",
        _ => return None,
    })
}

/// Rengi beyazla karıştırır (`t` rengin payı).
fn acik(r: u32, t: f64) -> u32 {
    let k = |s: u32| ((((r >> s) & 255) as f64 * t + 255.0 * (1.0 - t)).round() as u32) << s;
    k(16) | k(8) | k(0)
}

/// `a:p` paragraflarının düz metni (satırlar `\n`).
fn duz_paragraflar(govde: Node) -> String {
    let mut satirlar = Vec::new();
    for p in govde.children().filter(|n| n.tag_name().name() == "p") {
        let mut m = String::new();
        for d in p.descendants() {
            match d.tag_name().name() {
                "t" => m.push_str(d.text().unwrap_or("")),
                "br" => m.push('\n'),
                _ => {}
            }
        }
        satirlar.push(m);
    }
    while satirlar.last().is_some_and(|s| s.is_empty()) {
        satirlar.pop();
    }
    satirlar.join("\n")
}

/// `p:transition` (ya da mc:AlternateContent içindeki) geçiş.
fn gecis_oku(kok: Node) -> Option<Gecis> {
    let mut tr = None;
    for c in kok.children().filter(Node::is_element) {
        match c.tag_name().name() {
            "transition" => tr = Some(c),
            "AlternateContent" => {
                let secim = c.children().find(|n| n.tag_name().name() == "Choice");
                let yedek = c.children().find(|n| n.tag_name().name() == "Fallback");
                // Süre Choice'ta (p14:dur), tür çoğu zaman ikisinde de.
                let a = secim.and_then(|s| cocuk(s, "transition"));
                let b = yedek.and_then(|s| cocuk(s, "transition"));
                tr = a.or(b);
                if let (Some(a), Some(b)) = (a, b) {
                    let g1 = gecis_dugumu(a);
                    let g2 = gecis_dugumu(b);
                    return match (g1, g2) {
                        (Some(x), _) => Some(x),
                        (None, Some(y)) => Some(Gecis { sure: sure_oku(a).unwrap_or(y.sure), ..y }),
                        _ => None,
                    };
                }
            }
            _ => {}
        }
    }
    gecis_dugumu(tr?)
}

fn sure_oku(t: Node) -> Option<u32> {
    t.attributes().find(|a| a.name() == "dur").and_then(|a| a.value().parse().ok()).or(match t.attribute("spd") {
        Some("fast") => Some(500),
        Some("slow") => Some(1000),
        Some(_) => Some(750),
        None => None,
    })
}

fn gecis_dugumu(t: Node) -> Option<Gecis> {
    let c = t.children().find(Node::is_element)?;
    let tur = match c.tag_name().name() {
        "fade" | "dissolve" => GecisTur::Solma,
        "push" | "pan" => GecisTur::Itme,
        "cover" | "pull" | "reveal" | "ferris" | "conveyor" => GecisTur::Ortme,
        "wipe" | "strips" | "wedge" | "wheel" | "blinds" | "checker" | "comb" | "randomBar" | "circle" | "diamond" | "plus" => GecisTur::Silme,
        "split" | "doors" | "window" | "zoom" | "flythrough" => GecisTur::Bolme,
        _ => GecisTur::Solma,
    };
    Some(Gecis { tur, sure: sure_oku(t).unwrap_or(750).clamp(100, 10_000) })
}

/// `advTm`: kendiliğinden ilerleme süresi (ms).
fn otomatik_oku(kok: Node) -> Option<u32> {
    kok.children()
        .filter(Node::is_element)
        .flat_map(|c| c.descendants())
        .find(|n| n.tag_name().name() == "transition" && n.attribute("advTm").is_some())
        .and_then(|n| n.attribute("advTm")?.parse().ok())
}

fn efekt_coz(sinif: AnimSinif, preset: Option<u32>) -> Efekt {
    match (sinif, preset) {
        (AnimSinif::Vurgu, Some(8)) => Efekt::Don,
        (AnimSinif::Vurgu, Some(32) | Some(34) | Some(14)) => Efekt::Salla,
        (AnimSinif::Vurgu, Some(35) | Some(27) | Some(36)) => Efekt::Yanip,
        (AnimSinif::Vurgu, _) => Efekt::Nabiz,
        (_, Some(1)) => Efekt::Belir,
        (_, Some(2) | Some(3) | Some(12) | Some(47) | Some(42)) => Efekt::Ucarak,
        (_, Some(53) | Some(23) | Some(31) | Some(21)) => Efekt::Yakinlas,
        _ => Efekt::Solma,
    }
}

/// Ana tıklama dizisindeki animasyonlar sırasıyla: (hedef kimlik, animasyon).
fn zamanlama_oku(kok: Node) -> Vec<(u32, Anim)> {
    let mut v = Vec::new();
    let Some(ana) = kok.descendants().find(|n| n.tag_name().name() == "cTn" && n.attribute("nodeType") == Some("mainSeq")) else { return v };
    let gecikme = |c: Node| -> u32 { cocuk(c, "stCondLst").and_then(|s| cocuk(s, "cond")).and_then(|c| c.attribute("delay")?.parse().ok()).unwrap_or(0) };
    for e in ana.descendants().filter(|n| n.tag_name().name() == "cTn" && n.attribute("presetClass").is_some()) {
        let sinif = match e.attribute("presetClass") {
            Some("entr") => AnimSinif::Giris,
            Some("exit") => AnimSinif::Cikis,
            Some("emph") => AnimSinif::Vurgu,
            _ => continue,
        };
        let Some(hedef) = e.descendants().find(|n| n.tag_name().name() == "spTgt").and_then(|n| sayi::<u32>(n, "spid")) else { continue };
        let efekt = efekt_coz(sinif, sayi(e, "presetID"));
        let tetik = match e.attribute("nodeType") {
            Some("withEffect") => Tetik::Birlikte,
            Some("afterEffect") => Tetik::Sonra,
            _ => Tetik::Tik,
        };
        // Süre: davranışların (gecikme + süre × tekrar) en uzunu.
        let mut sure = 0u32;
        for c in e.descendants().filter(|n| n.tag_name().name() == "cTn" && *n != e) {
            let Some(d) = c.attribute("dur").and_then(|d| d.parse::<f64>().ok()) else { continue };
            let carpan = if c.attribute("autoRev") == Some("1") { 2.0 } else { 1.0 } * c.attribute("repeatCount").and_then(|r| r.parse::<f64>().ok()).map_or(1.0, |r| r / 1000.0);
            sure = sure.max((gecikme(c) as f64 + d * carpan).round() as u32);
        }
        let mut a = Anim::yeni(sinif, efekt, v.len() as u32 + 1);
        a.tetik = tetik;
        a.gecikme = gecikme(e);
        if sure > 1 {
            a.sure = sure.min(60_000);
        }
        v.push((hedef, a));
    }
    v
}

impl<'a> Baglam<'a> {
    fn yeni(paket: &'a Paket, tema: &'a Tema, harita: &'a HashMap<String, String>, uyarilar: &'a mut Vec<String>) -> Baglam<'a> {
        Baglam {
            paket,
            tema,
            harita,
            uyarilar,
            kimlikler: Vec::new(),
            son_degrade: None,
            grup_koru: false,
            parca: String::new(),
            rels: HashMap::new(),
            harici: HashMap::new(),
            slayt_yollari: Vec::new(),
            altbilgi: None,
        }
    }

    /// Okunacak parçanın ilişkilerini hazırlar.
    fn parcaya_gec(&mut self, p: &ParcaBaglami) {
        if self.parca != p.parca {
            self.parca = p.parca.to_string();
            self.rels = p.rels.clone();
            self.harici = self.paket.harici(p.parca);
        }
    }

    /// `a:hlinkClick` → bağlantı.
    fn kopru_oku(&self, h: Node) -> Option<Kopru> {
        let eylem = h.attribute("action").unwrap_or("");
        if let Some(j) = eylem.strip_prefix("ppaction://hlinkshowjump?jump=") {
            return match j {
                "firstslide" => Some(Kopru::Ilk),
                "lastslide" => Some(Kopru::Son),
                "nextslide" => Some(Kopru::Sonraki),
                "previousslide" => Some(Kopru::Onceki),
                _ => None,
            };
        }
        let rid = r_kimlik(h, "id").filter(|r| !r.is_empty())?;
        if eylem.contains("hlinksldjump") {
            let (hedef, _) = self.rels.get(rid)?;
            return self.slayt_yollari.iter().position(|y| y == hedef).map(Kopru::Slayt);
        }
        if !eylem.is_empty() && !eylem.starts_with("ppaction://hlinkfile") {
            return None;
        }
        self.harici.get(rid).map(|u| Kopru::Adres(u.as_str().into()))
    }

    /// Öğenin `cNvPr`'sindeki bağlantı.
    fn nesne_koprusu(&self, oge: Node) -> Option<Kopru> {
        let nv = oge.children().find(|n| n.tag_name().name().starts_with("nv"))?;
        let cnv = cocuk(nv, "cNvPr")?;
        cocuk(cnv, "hlinkClick").and_then(|h| self.kopru_oku(h))
    }
}

impl Baglam<'_> {
    fn renk(&self, n: Node, ph: Option<u32>) -> Option<u32> {
        temel_renk(n, &self.tema.renkler, self.harita, ph)
    }

    /// Temanın `i`. vurgu rengi (accent1–6, döngülü): grafik serilerinin varsayılanı.
    fn vurgu(&self, i: usize) -> Option<u32> {
        self.tema.renkler.get(&format!("accent{}", i % 6 + 1)).copied()
    }

    fn font(&self, ad: &str) -> Option<Rc<str>> {
        match ad {
            "+mj-lt" | "+mj-ea" | "+mj-cs" => self.tema.baslik_font.clone(),
            "+mn-lt" | "+mn-ea" | "+mn-cs" => self.tema.govde_font.clone(),
            "" => None,
            f => Some(f.into()),
        }
    }

    /// `rPr`/`defRPr` yazı özellikleri.
    fn yazi_ozellik(&self, n: Node, d: &mut Duzey) {
        if let Some(sz) = sayi::<u32>(n, "sz") {
            d.punto = Some(sz);
        }
        if let Some(b) = bool_ozn(n, "b") {
            d.kalin = Some(b);
        }
        if let Some(i) = bool_ozn(n, "i") {
            d.italik = Some(i);
        }
        if let Some(u) = n.attribute("u") {
            d.alti = Some(u != "none");
        }
        if let Some(s) = n.attribute("strike") {
            d.ustu = Some(s != "noStrike");
        }
        if let Some(f) = cocuk(n, "solidFill") {
            d.renk = self.renk(f, None);
        }
        if let Some(l) = cocuk(n, "latin").and_then(|l| l.attribute("typeface")) {
            d.font = self.font(l);
        }
    }

    /// `pPr`/`lvlNpPr` paragraf özellikleri.
    fn paragraf_ozellik(&self, n: Node, d: &mut Duzey) {
        d.hiza = match n.attribute("algn") {
            Some("ctr") => Some(Hiza::Orta),
            Some("r") => Some(Hiza::Sag),
            Some("just") | Some("dist") => Some(Hiza::IkiYana),
            Some("l") => Some(Hiza::Sol),
            _ => d.hiza,
        };
        if let Some(m) = sayi::<i64>(n, "marL") {
            d.sol = Some(m);
        }
        if let Some(i) = sayi::<i64>(n, "indent") {
            d.asili = Some(-i);
        }
        if let Some(a) = yol(n, &["lnSpc", "spcPct"]).and_then(|s| sayi::<f64>(s, "val")) {
            d.aralik = Some(a / 100_000.0);
        }
        if let Some(a) = yol(n, &["spcBef", "spcPts"]).and_then(|s| sayi::<i64>(s, "val")) {
            d.once = Some(a * 127);
        }
        if let Some(a) = yol(n, &["spcAft", "spcPts"]).and_then(|s| sayi::<i64>(s, "val")) {
            d.sonra = Some(a * 127);
        }
        if cocuk(n, "buNone").is_some() {
            d.madde = Some(None);
        } else if let Some(c) = cocuk(n, "buChar").and_then(|b| b.attribute("char")).and_then(|c| c.chars().next()) {
            // Wingdings vb. simge yazı tiplerindeki imler düz imle gösterilir.
            let c = if (c as u32) >= 0xF000 || c == '§' || c == 'Ø' || c == 'ü' || c == 'q' || c == 'n' || c == 'l' { '•' } else { c };
            d.madde = Some(Some(c));
        } else if cocuk(n, "buAutoNum").is_some() {
            d.madde = Some(Some('#'));
        }
        if let Some(r) = cocuk(n, "defRPr") {
            self.yazi_ozellik(r, d);
        }
    }

    /// `lstStyle`, `titleStyle` gibi listeleri `l` üstüne işler.
    fn liste_isle(&self, n: Node, l: &mut Liste) {
        for (i, d) in l.iter_mut().enumerate() {
            if let Some(p) = cocuk(n, &format!("lvl{}pPr", i + 1)) {
                let mut y = Duzey::default();
                self.paragraf_ozellik(p, &mut y);
                d.uzerine(&y);
            }
        }
    }
}

/// Gövde özellikleri (kalıtımla birikir).
#[derive(Clone, Default)]
struct Govde {
    yon: Option<u16>,
    dikey: Option<Dikey>,
    bosluk: [Option<i64>; 4],
    sar: Option<bool>,
    olcek: Option<f64>,
}

impl Govde {
    fn isle(&mut self, n: Node) {
        self.yon = match n.attribute("vert") {
            Some("vert") | Some("eaVert") => Some(90),
            Some("vert270") => Some(270),
            Some(_) => Some(0),
            None => self.yon,
        };
        self.dikey = match n.attribute("anchor") {
            Some("ctr") => Some(Dikey::Orta),
            Some("b") => Some(Dikey::Alt),
            Some("t") => Some(Dikey::Ust),
            _ => self.dikey,
        };
        for (i, a) in ["lIns", "tIns", "rIns", "bIns"].iter().enumerate() {
            if let Some(v) = sayi::<i64>(n, a) {
                self.bosluk[i] = Some(v);
            }
        }
        if let Some(w) = n.attribute("wrap") {
            self.sar = Some(w != "none");
        }
        if let Some(f) = cocuk(n, "normAutofit") {
            self.olcek = Some(sayi::<f64>(f, "fontScale").map_or(1.0, |v| v / 100_000.0));
        } else if cocuk(n, "noAutofit").is_some() || cocuk(n, "spAutoFit").is_some() {
            self.olcek = Some(1.0);
        }
    }
}

// ---------------------------------------------------------------- yer tutucular

#[derive(Clone)]
struct YerKaydi {
    tur: String,
    idx: Option<u32>,
    xfrm: Option<(i64, i64, i64, i64)>,
    liste: Liste,
    govde: Govde,
}

/// Parçadaki (ana slayt / yerleşim) yer tutucuların kayıtları.
fn yerleri_oku(b: &Baglam, agac: Node) -> Vec<YerKaydi> {
    let mut v = Vec::new();
    for sp in agac.descendants().filter(|n| n.tag_name().name() == "sp") {
        let Some(ph) = yol(sp, &["nvSpPr", "nvPr", "ph"]) else { continue };
        let mut liste: Liste = Default::default();
        let mut govde = Govde::default();
        if let Some(tx) = cocuk(sp, "txBody") {
            if let Some(l) = cocuk(tx, "lstStyle") {
                b.liste_isle(l, &mut liste);
            }
            if let Some(bp) = cocuk(tx, "bodyPr") {
                govde.isle(bp);
            }
        }
        v.push(YerKaydi {
            tur: ph.attribute("type").unwrap_or("obj").to_string(),
            idx: sayi(ph, "idx"),
            xfrm: cocuk(sp, "spPr").and_then(|s| cocuk(s, "xfrm")).and_then(xfrm_oku).map(|(x, y, w, h, ..)| (x, y, w, h)),
            liste,
            govde,
        });
    }
    v
}

fn ana_tur(t: &str) -> &str {
    match t {
        "ctrTitle" | "title" => "title",
        "subTitle" | "obj" | "body" => "body",
        t => t,
    }
}

fn yer_bul<'a>(v: &'a [YerKaydi], tur: &str, idx: Option<u32>, idx_once: bool) -> Option<&'a YerKaydi> {
    if idx_once {
        if let Some(i) = idx {
            if let Some(y) = v.iter().find(|y| y.idx == Some(i) && (tur == "obj" || ana_tur(&y.tur) == ana_tur(tur) || y.tur == "obj")) {
                return Some(y);
            }
        }
        if let Some(y) = v.iter().find(|y| y.tur == tur) {
            return Some(y);
        }
    }
    v.iter().find(|y| ana_tur(&y.tur) == ana_tur(tur))
}

// ---------------------------------------------------------------- şekiller

fn xfrm_oku(x: Node) -> Option<(i64, i64, i64, i64, f64, bool, bool)> {
    let off = cocuk(x, "off")?;
    let ext = cocuk(x, "ext")?;
    Some((
        sayi(off, "x").unwrap_or(0),
        sayi(off, "y").unwrap_or(0),
        sayi(ext, "cx").unwrap_or(0),
        sayi(ext, "cy").unwrap_or(0),
        sayi::<f64>(x, "rot").unwrap_or(0.0) / 60_000.0,
        bool_ozn(x, "flipH").unwrap_or(false),
        bool_ozn(x, "flipV").unwrap_or(false),
    ))
}

/// Grup dönüşümü: x' = x * sx + tx.
#[derive(Clone, Copy)]
struct Donusum {
    sx: f64,
    sy: f64,
    tx: f64,
    ty: f64,
}

impl Donusum {
    const BIRIM: Donusum = Donusum { sx: 1.0, sy: 1.0, tx: 0.0, ty: 0.0 };

    fn uygula(&self, n: &mut Nesne) {
        n.x = (n.x as f64 * self.sx + self.tx).round() as i64;
        n.y = (n.y as f64 * self.sy + self.ty).round() as i64;
        n.en = (n.en as f64 * self.sx).round() as i64;
        n.boy = (n.boy as f64 * self.sy).round() as i64;
    }
}

/// Bir slayt parçasının (ya da ana slayt/yerleşim) okunuşu.
struct ParcaBaglami<'a> {
    parca: &'a str,
    rels: HashMap<String, (String, String)>,
    /// Yer tutucu stil zinciri: yerleşim ve ana slayt kayıtları.
    yerlesim: &'a [YerKaydi],
    ana: &'a [YerKaydi],
    ana_stiller: &'a AnaStiller,
}

struct AnaStiller {
    baslik: Liste,
    govde: Liste,
    diger: Liste,
    varsayilan: Liste,
}

impl Baglam<'_> {
    fn resim_al(&mut self, p: &ParcaBaglami, rid: &str) -> Option<Rc<Resim>> {
        let (hedef, _) = p.rels.get(rid)?;
        let bayt = self.paket.dosyalar.get(hedef)?;
        Resim::yeni(bayt.clone())
    }

    /// `a:gradFill` → degrade.
    fn degrade(&self, c: Node) -> Option<Degrade> {
        self.degrade_ph(c, None)
    }

    /// `ph`: tema stilinin yer tutucu rengi (`phClr`).
    fn degrade_ph(&self, c: Node, ph: Option<u32>) -> Option<Degrade> {
        let mut duraklar: Vec<(f64, u32)> = c
            .descendants()
            .filter(|n| n.tag_name().name() == "gs")
            .filter_map(|g| Some((sayi::<f64>(g, "pos").unwrap_or(0.0) / 100_000.0, self.renk(g, ph)?)))
            .collect();
        if duraklar.is_empty() {
            return None;
        }
        duraklar.sort_by(|a, b| a.0.total_cmp(&b.0));
        let yol = cocuk(c, "path").is_some();
        let aci = cocuk(c, "lin").and_then(|l| sayi::<f64>(l, "ang")).unwrap_or(if yol { 0.0 } else { 5_400_000.0 }) / 60_000.0;
        Some(Degrade { aci, yol, duraklar })
    }

    fn dolgu(&mut self, p: &ParcaBaglami, sppr: Node, stil_dolgu: Option<u32>) -> (Option<u32>, Option<Rc<Resim>>, bool) {
        self.son_degrade = None;
        for c in sppr.children().filter(Node::is_element) {
            match c.tag_name().name() {
                "noFill" => return (None, None, true),
                "solidFill" => return (self.renk(c, None), None, true),
                "gradFill" => {
                    self.son_degrade = self.degrade(c).map(Rc::new);
                    // İlk ve son durağın ortalaması.
                    let duraklar: Vec<u32> = c.descendants().filter(|n| n.tag_name().name() == "gs").filter_map(|g| self.renk(g, None)).collect();
                    let r = match (duraklar.first(), duraklar.last()) {
                        (Some(&a), Some(&b)) => {
                            let o = |k: u32| (((a >> k) & 255) + ((b >> k) & 255)) / 2;
                            Some((o(16) << 16) | (o(8) << 8) | o(0))
                        }
                        _ => None,
                    };
                    return (r, None, true);
                }
                "blipFill" => {
                    let r = cocuk(c, "blip").and_then(|b| r_kimlik(b, "embed")).and_then(|rid| self.resim_al(p, rid));
                    return (None, r, true);
                }
                "pattFill" => return (cocuk(c, "bgClr").and_then(|b| self.renk(b, None)), None, true),
                "grpFill" => return (None, None, false),
                _ => {}
            }
        }
        (stil_dolgu, None, false)
    }

    fn cizgi(&self, sppr: Node, stil: Option<(u32, i64)>) -> Option<(u32, i64)> {
        let Some(ln) = cocuk(sppr, "ln") else { return stil };
        if cocuk(ln, "noFill").is_some() {
            return None;
        }
        let w = sayi::<i64>(ln, "w").or(stil.map(|s| s.1)).unwrap_or(12_700);
        match cocuk(ln, "solidFill").and_then(|f| self.renk(f, None)) {
            Some(r) => Some((r, w)),
            None => stil.map(|(r, _)| (r, w)),
        }
    }

    /// `p:style` `fillRef` temanın degrade dolgu stilini gösteriyorsa o degrade.
    fn stil_degradesi(&self, sp: Node, ph: u32) -> Option<Degrade> {
        let f = cocuk(cocuk(sp, "style")?, "fillRef")?;
        let idx = sayi::<usize>(f, "idx")?;
        if !(1..1000).contains(&idx) {
            return None;
        }
        let d = Document::parse(&self.tema.xml).ok()?;
        let liste = d.descendants().find(|n| n.tag_name().name() == "fillStyleLst")?;
        let st = liste.children().filter(Node::is_element).nth(idx - 1)?;
        (st.tag_name().name() == "gradFill").then(|| self.degrade_ph(st, Some(ph))).flatten()
    }

    /// `p:style` başvuruları: (dolgu, çizgi, yazı rengi).
    fn stil(&self, sp: Node) -> (Option<u32>, Option<(u32, i64)>, Option<u32>) {
        let Some(st) = cocuk(sp, "style") else { return (None, None, None) };
        let dolgu = cocuk(st, "fillRef").filter(|f| sayi::<u32>(*f, "idx").unwrap_or(0) > 0).and_then(|f| self.renk(f, None));
        let cizgi = cocuk(st, "lnRef").filter(|f| sayi::<u32>(*f, "idx").unwrap_or(0) > 0).and_then(|f| {
            let idx = sayi::<usize>(f, "idx").unwrap_or(1);
            let w = self.tema.cizgi_kalinliklari.get(idx.saturating_sub(1)).copied().unwrap_or(12_700);
            self.renk(f, None).map(|r| (r, w))
        });
        let yazi = cocuk(st, "fontRef").and_then(|f| self.renk(f, None));
        (dolgu, cizgi, yazi)
    }

    /// `txBody` → Yazi. `liste` kalıtılmış stil, `govde` kalıtılmış gövde.
    fn yazi(&self, tx: Node, mut liste: Liste, mut govde: Govde, yazi_rengi: Option<u32>) -> Yazi {
        if let Some(bp) = cocuk(tx, "bodyPr") {
            govde.isle(bp);
        }
        if let Some(l) = cocuk(tx, "lstStyle") {
            self.liste_isle(l, &mut liste);
        }
        if let Some(r) = yazi_rengi {
            for d in liste.iter_mut() {
                if d.renk.is_none() {
                    d.renk = Some(r);
                }
            }
        }
        let mut paragraflar = Vec::new();
        for p in cocuklar(tx, "p") {
            let ppr = cocuk(p, "pPr");
            let duzey = ppr.and_then(|n| sayi::<usize>(n, "lvl")).unwrap_or(0).min(8);
            let mut d = liste[duzey].clone();
            if let Some(pp) = ppr {
                let mut y = Duzey::default();
                self.paragraf_ozellik(pp, &mut y);
                d.uzerine(&y);
            }
            let mut dilimler: Vec<Dilim> = Vec::new();
            for c in p.children().filter(Node::is_element) {
                match c.tag_name().name() {
                    "r" | "fld" => {
                        let mut rd = d.clone();
                        if let Some(rpr) = cocuk(c, "rPr") {
                            let mut y = Duzey::default();
                            self.yazi_ozellik(rpr, &mut y);
                            rd.uzerine(&y);
                        }
                        let metin: String = cocuk(c, "t").and_then(|t| t.text()).unwrap_or("").to_string();
                        let mut bicim = rd.bicim();
                        bicim.kopru = cocuk(c, "rPr").and_then(|r| cocuk(r, "hlinkClick")).and_then(|h| self.kopru_oku(h));
                        match dilimler.last_mut() {
                            Some(son) if son.bicim == bicim => son.metin.push_str(&metin),
                            _ => dilimler.push(Dilim { metin, bicim }),
                        }
                    }
                    "br" => match dilimler.last_mut() {
                        Some(son) => son.metin.push('\n'),
                        None => dilimler.push(Dilim { metin: "\n".into(), bicim: d.bicim() }),
                    },
                    _ => {}
                }
            }
            let mut bos = d.clone();
            if let Some(e) = cocuk(p, "endParaRPr") {
                let mut y = Duzey::default();
                self.yazi_ozellik(e, &mut y);
                bos.uzerine(&y);
            }
            paragraflar.push(Paragraf {
                dilimler,
                hiza: d.hiza.unwrap_or_default(),
                madde: d.madde.flatten(),
                duzey: duzey as u8,
                sol: d.sol.unwrap_or(0),
                asili: d.asili.unwrap_or(0),
                aralik: d.aralik.unwrap_or(1.0),
                once: d.once.unwrap_or(0),
                sonra: d.sonra.unwrap_or(0),
                bos_bicim: bos.bicim(),
            });
        }
        if paragraflar.is_empty() {
            paragraflar.push(Paragraf { bos_bicim: liste[0].bicim(), ..Paragraf::default() });
        }
        Yazi {
            paragraflar,
            dikey: govde.dikey.unwrap_or_default(),
            bosluk: [govde.bosluk[0].unwrap_or(91_440), govde.bosluk[1].unwrap_or(45_720), govde.bosluk[2].unwrap_or(91_440), govde.bosluk[3].unwrap_or(45_720)],
            sar: govde.sar.unwrap_or(true),
            olcek: govde.olcek.unwrap_or(1.0),
            yon: govde.yon.unwrap_or(0),
        }
    }

    fn agac(&mut self, p: &ParcaBaglami, agac: Node, d: Donusum, yer_tutucular: bool, cikti: &mut Vec<Nesne>) {
        self.parcaya_gec(p);
        for c in agac.children().filter(Node::is_element) {
            match c.tag_name().name() {
                "sp" | "cxnSp" => {
                    if let Some(n) = self.sekil(p, c, yer_tutucular) {
                        let mut n = n;
                        d.uygula(&mut n);
                        cikti.push(n);
                        self.kimlikler.push(kimlik(c));
                    }
                }
                "pic" => {
                    if let Some(mut n) = self.resim(p, c) {
                        d.uygula(&mut n);
                        cikti.push(n);
                        self.kimlikler.push(kimlik(c));
                    }
                }
                "grpSp" if self.grup_koru => {
                    let Some(x) = cocuk(c, "grpSpPr").and_then(|g| cocuk(g, "xfrm")) else { continue };
                    let (ox, oy, ew, eh, don, ..) = xfrm_oku(x).unwrap_or((0, 0, 1, 1, 0.0, false, false));
                    let (cx, cy) = cocuk(x, "chOff").map_or((ox, oy), |n| (sayi(n, "x").unwrap_or(0), sayi(n, "y").unwrap_or(0)));
                    let (cw, chh) = cocuk(x, "chExt").map_or((ew, eh), |n| (sayi(n, "cx").unwrap_or(1), sayi(n, "cy").unwrap_or(1)));
                    let bas = self.kimlikler.len();
                    let mut cocuklar = Vec::new();
                    self.agac(p, c, Donusum::BIRIM, yer_tutucular, &mut cocuklar);
                    self.kimlikler.truncate(bas);
                    if cocuklar.is_empty() {
                        continue;
                    }
                    let mut n = Nesne::yeni(Tur::Grup(Rc::new(Grup { ic: (cx, cy, cw.max(1), chh.max(1)), cocuklar })), ox, oy, ew.max(1), eh.max(1));
                    n.don = don;
                    n.kopru = self.nesne_koprusu(c);
                    d.uygula(&mut n);
                    cikti.push(n);
                    self.kimlikler.push(kimlik(c));
                }
                "grpSp" => {
                    let Some(x) = cocuk(c, "grpSpPr").and_then(|g| cocuk(g, "xfrm")) else { continue };
                    let (ox, oy, ew, eh, ..) = xfrm_oku(x).unwrap_or((0, 0, 1, 1, 0.0, false, false));
                    let ch = cocuk(x, "chOff");
                    let ce = cocuk(x, "chExt");
                    let (cx, cy) = ch.map_or((ox, oy), |n| (sayi(n, "x").unwrap_or(0), sayi(n, "y").unwrap_or(0)));
                    let (cw, chh) = ce.map_or((ew, eh), |n| (sayi(n, "cx").unwrap_or(1), sayi(n, "cy").unwrap_or(1)));
                    let sx = if cw == 0 { 1.0 } else { ew as f64 / cw as f64 };
                    let sy = if chh == 0 { 1.0 } else { eh as f64 / chh as f64 };
                    // İç: x_parent = ox + (x - cx) * sx; sonra dış dönüşüm.
                    let ic = Donusum { sx, sy, tx: ox as f64 - cx as f64 * sx, ty: oy as f64 - cy as f64 * sy };
                    let birlesik = Donusum { sx: ic.sx * d.sx, sy: ic.sy * d.sy, tx: ic.tx * d.sx + d.tx, ty: ic.ty * d.sy + d.ty };
                    let bas = self.kimlikler.len();
                    self.agac(p, c, birlesik, yer_tutucular, cikti);
                    // Gruba verilen animasyon bütün parçalarına.
                    let gid = kimlik(c);
                    self.kimlikler[bas..].iter_mut().for_each(|k| *k = gid);
                }
                "graphicFrame" => {
                    if let Some(mut n) = self.cerceve(p, c) {
                        d.uygula(&mut n);
                        cikti.push(n);
                        self.kimlikler.push(kimlik(c));
                    }
                }
                "AlternateContent" => {
                    // Denklem (a14:m) mc:Choice'ta; öbürleri mc:Fallback'teki (çoğu zaman resim) ile.
                    let secim = c.children().find(|n| n.tag_name().name() == "Choice");
                    if let Some(mut n) = secim.and_then(|ch| self.denklem_oku(ch)) {
                        d.uygula(&mut n);
                        cikti.push(n);
                        self.kimlikler.push(secim.map(kimlik).unwrap_or(0));
                    } else if let Some(f) = c.children().find(|n| n.tag_name().name() == "Fallback") {
                        self.agac(p, f, d, yer_tutucular, cikti);
                    }
                }
                _ => {}
            }
        }
    }

    fn sekil(&mut self, p: &ParcaBaglami, sp: Node, yer_tutucular: bool) -> Option<Nesne> {
        let nv = sp.children().find(|n| n.tag_name().name().starts_with("nv"))?;
        let ph = yol(nv, &["nvPr", "ph"]);
        if ph.is_some() && !yer_tutucular {
            return None;
        }
        let ph_tur = ph.map(|n| n.attribute("type").unwrap_or("obj").to_string());
        let ph_idx = ph.and_then(|n| sayi::<u32>(n, "idx"));
        // Tarih, altbilgi, slayt no yer tutucuları boşsa atlanır.
        let sppr = cocuk(sp, "spPr")?;
        let yer_kaydi = ph_tur.as_deref().and_then(|t| yer_bul(p.yerlesim, t, ph_idx, true));
        let ana_kaydi = ph_tur.as_deref().and_then(|t| yer_bul(p.ana, t, ph_idx, false));
        let xf = cocuk(sppr, "xfrm").and_then(xfrm_oku);
        let (x, y, w, h, don, yc, dc) = match xf {
            Some(v) => v,
            None => {
                let (x, y, w, h) = yer_kaydi.and_then(|k| k.xfrm).or(ana_kaydi.and_then(|k| k.xfrm))?;
                (x, y, w, h, 0.0, false, false)
            }
        };
        let (stil_dolgu, stil_cizgi, stil_yazi) = self.stil(sp);
        let geo = if let Some(g) = cocuk(sppr, "prstGeom") {
            g.attribute("prst").unwrap_or("rect").to_string()
        } else if cocuk(sppr, "custGeom").is_some() {
            "custGeom".to_string()
        } else {
            "rect".to_string()
        };
        let cizgi_mi = sp.tag_name().name() == "cxnSp" || geo == "line" || geo.contains("Connector");
        let tur = if cizgi_mi {
            Tur::Cizgi
        } else if geo == "custGeom" {
            match cocuk(sppr, "custGeom").and_then(ozel_yol) {
                Some(s) => Tur::Ozel(s.into()),
                None => Tur::Sekil("rect".into()),
            }
        } else {
            Tur::Sekil(geo.as_str().into())
        };
        let (dolgu, dolgu_resmi, acik) = self.dolgu(p, sppr, stil_dolgu);
        let mut degrade = self.son_degrade.take();
        if !acik && dolgu.is_some() {
            degrade = self.stil_degradesi(sp, dolgu.unwrap_or(0)).map(Rc::new);
        }
        let cizgi = self.cizgi(sppr, stil_cizgi.or(if cizgi_mi { Some((0, 12_700)) } else { None }));
        let mut n = Nesne::yeni(tur, x, y, w, h);
        n.degrade = degrade;
        n.don = don;
        n.yatay_cevir = yc;
        n.dikey_cevir = dc;
        n.dolgu = dolgu;
        n.cizgi = cizgi;
        // Resim dolgulu şekil resim olarak alınır.
        if let Some(r) = dolgu_resmi {
            n.tur = Tur::Resim(r, [0.0; 4]);
            n.dolgu = None;
        }
        if let Some(tx) = cocuk(sp, "txBody") {
            let (mut liste, mut govde) = (taban_liste(p.ana_stiller, ph_tur.as_deref()), Govde::default());
            for k in [ana_kaydi, yer_kaydi].into_iter().flatten() {
                for (i, d) in liste.iter_mut().enumerate() {
                    d.uzerine(&k.liste[i]);
                }
                let g = &k.govde;
                govde.dikey = g.dikey.or(govde.dikey);
                govde.yon = g.yon.or(govde.yon);
                for i in 0..4 {
                    govde.bosluk[i] = g.bosluk[i].or(govde.bosluk[i]);
                }
                govde.sar = g.sar.or(govde.sar);
                govde.olcek = g.olcek.or(govde.olcek);
            }
            if matches!(n.tur, Tur::Sekil(_) | Tur::Ozel(_)) {
                n.yazi = Some(self.yazi(tx, liste, govde, stil_yazi));
            }
        }
        n.yer = match ph_tur.as_deref() {
            Some("title") | Some("ctrTitle") => Some(YerTutucu::Baslik),
            Some("subTitle") => Some(YerTutucu::AltBaslik),
            Some("body") | Some("obj") => Some(YerTutucu::Icerik),
            Some(t @ ("dt" | "ftr" | "sldNum")) if yer_tutucular => {
                // Slaytın alt bilgisi: nesne olarak alınmaz, sununun ayarına geçer.
                let metin = n.yazi.as_ref().map(Yazi::duz_metin).unwrap_or_default().trim().to_string();
                let a = self.altbilgi.get_or_insert_with(AltBilgi::default);
                match t {
                    "dt" => {
                        a.tarih = true;
                        let alan = sp.descendants().any(|f| f.tag_name().name() == "fld" && f.attribute("type").is_some_and(|t| t.starts_with("datetime")));
                        a.tarih_metni = if alan { String::new() } else { metin };
                    }
                    "ftr" => {
                        a.altbilgi = !metin.is_empty();
                        a.metin = metin;
                    }
                    _ => a.numara = true,
                }
                return None;
            }
            Some("dt") | Some("ftr") | Some("sldNum") | Some("hdr") => {
                if n.yazi.as_ref().is_none_or(Yazi::bos_mu) {
                    return None;
                }
                None
            }
            Some("pic") | Some("chart") | Some("tbl") | Some("media") | Some("clipArt") | Some("dgm") => {
                // Boş içerik yer tutucusu: gösterilmez.
                if n.yazi.as_ref().is_none_or(Yazi::bos_mu) {
                    return None;
                }
                None
            }
            _ => None,
        };
        n.kopru = self.nesne_koprusu(sp);
        Some(n)
    }

    /// mc:Choice içindeki denklem kutusu (`a14:m`).
    fn denklem_oku(&self, secim: Node) -> Option<Nesne> {
        let sp = secim.children().find(|n| n.tag_name().name() == "sp")?;
        if !sp.descendants().any(|n| n.tag_name().name() == "oMath") {
            return None;
        }
        let metin = crate::denklem::oku(sp)?;
        let (x, y, w, h, don, ..) = cocuk(sp, "spPr").and_then(|s| cocuk(s, "xfrm")).and_then(xfrm_oku)?;
        let rpr = sp.descendants().find(|n| n.tag_name().name() == "rPr" && n.tag_name().namespace().is_some_and(|ns| ns.contains("drawingml")));
        let punto = rpr.and_then(|r| sayi::<u32>(r, "sz")).unwrap_or(2800);
        let renk = rpr.and_then(|r| cocuk(r, "solidFill")).and_then(|f| self.renk(f, None)).unwrap_or(0);
        let mut n = Nesne::yeni(Tur::Denklem(Rc::new(Denklem { metin, punto, renk })), x, y, w, h);
        n.don = don;
        Some(n)
    }

    fn resim(&mut self, p: &ParcaBaglami, pic: Node) -> Option<Nesne> {
        let sppr = cocuk(pic, "spPr")?;
        let (x, y, w, h, don, yc, dc) = cocuk(sppr, "xfrm").and_then(xfrm_oku)?;
        let bf = cocuk(pic, "blipFill")?;
        let rid = cocuk(bf, "blip").and_then(|b| r_kimlik(b, "embed"));
        let kirp = cocuk(bf, "srcRect").map_or([0.0; 4], |s| {
            let k = |a| sayi::<f64>(s, a).unwrap_or(0.0) / 100_000.0;
            [k("l"), k("t"), k("r"), k("b")]
        });
        let poster = rid.and_then(|r| self.resim_al(p, r));
        let tur = if let Some(m) = self.medya_oku(p, pic, poster.clone()) {
            Tur::Medya(Rc::new(m))
        } else {
            match poster {
                Some(r) => Tur::Resim(r, kirp),
                None => {
                    self.uyarilar.push(tr("desteklenmeyen biçimde resim (EMF/WMF/SVG)").into());
                    Tur::Bilinmeyen(tr("Resim (desteklenmeyen biçim)").into())
                }
            }
        };
        let mut n = Nesne::yeni(tur, x, y, w, h);
        if !matches!(n.tur, Tur::Medya(_)) {
            n.kopru = self.nesne_koprusu(pic);
        }
        n.don = don;
        n.yatay_cevir = yc;
        n.dikey_cevir = dc;
        n.cizgi = self.cizgi(sppr, None);
        Some(n)
    }

    /// `p:pic` ses/video ise medya: gömülü dosya (p14:media r:embed, yoksa
    /// a:videoFile/a:audioFile r:link paket içindeyse).
    fn medya_oku(&mut self, p: &ParcaBaglami, pic: Node, poster: Option<Rc<Resim>>) -> Option<super::model::Medya> {
        let nvpr = yol(pic, &["nvPicPr", "nvPr"])?;
        let (dugum, video) = match (cocuk(nvpr, "videoFile"), cocuk(nvpr, "audioFile")) {
            (Some(v), _) => (v, true),
            (None, Some(a)) => (a, false),
            _ => return None,
        };
        let gomulu = nvpr.descendants().find(|n| n.tag_name().name() == "media").and_then(|m| r_kimlik(m, "embed"));
        let hedef = gomulu.or_else(|| r_kimlik(dugum, "link")).and_then(|r| p.rels.get(r)).map(|(h, _)| h.clone());
        let Some(bayt) = hedef.as_ref().and_then(|h| self.paket.dosyalar.get(h)).cloned() else {
            self.uyarilar.push(tr("dışarıya bağlı ses/video").into());
            return None;
        };
        let uzanti = hedef.as_deref().and_then(|h| h.rsplit('.').next()).unwrap_or(if video { "mp4" } else { "mp3" }).to_lowercase();
        Some(super::model::Medya { bayt: bayt.into(), uzanti, video, poster, oto: false, dongu: false })
    }

    fn cerceve(&mut self, p: &ParcaBaglami, gf: Node) -> Option<Nesne> {
        let (x, y, w, h, ..) = cocuk(gf, "xfrm").and_then(xfrm_oku)?;
        let veri = yol(gf, &["graphic", "graphicData"])?;
        let uri = veri.attribute("uri").unwrap_or("");
        let tur = if let Some(tbl) = cocuk(veri, "tbl") {
            let sutunlar: Vec<i64> = cocuk(tbl, "tblGrid").map(|g| cocuklar(g, "gridCol").map(|c| sayi(c, "w").unwrap_or(0)).collect()).unwrap_or_default();
            let tpr = cocuk(tbl, "tblPr");
            let ilk_satir = tpr.and_then(|t| bool_ozn(t, "firstRow")).unwrap_or(false);
            let bantli = tpr.and_then(|t| bool_ozn(t, "bandRow")).unwrap_or(false);
            let vurgu = tpr
                .and_then(|t| cocuk(t, "tableStyleId"))
                .and_then(|n| n.text())
                .and_then(tablo_stili)
                .map(|ad| self.tema.renkler.get(ad).copied().unwrap_or(0x4472C4));
            let mut satirlar = Vec::new();
            let mut liste: Liste = Default::default();
            for d in liste.iter_mut() {
                d.punto = Some(1800);
                d.renk = self.tema.renkler.get("dk1").copied();
                d.font = self.tema.govde_font.clone();
            }
            let mut kenar = None;
            let mut kenar_bulundu = false;
            for (ri, tr) in cocuklar(tbl, "tr").enumerate() {
                let boy = sayi(tr, "h").unwrap_or(370_840);
                let baslik = ilk_satir && ri == 0 && vurgu.is_some();
                let mut l = liste.clone();
                if baslik {
                    for d in l.iter_mut() {
                        d.renk = self.tema.renkler.get("lt1").copied().or(Some(0xFFFFFF));
                        d.kalin = Some(true);
                    }
                }
                let mut hucreler = Vec::new();
                for tc in cocuklar(tr, "tc") {
                    let yazi = cocuk(tc, "txBody").map(|t| self.yazi(t, l.clone(), Govde::default(), None)).unwrap_or_default();
                    let tcpr = cocuk(tc, "tcPr");
                    let acik_dolgu = tcpr.and_then(|p| cocuk(p, "solidFill")).and_then(|f| self.renk(f, None));
                    let dolgusuz = tcpr.and_then(|p| cocuk(p, "noFill")).is_some();
                    let dolgu = acik_dolgu.or_else(|| {
                        let v = vurgu.filter(|_| !dolgusuz)?;
                        if baslik {
                            return Some(v);
                        }
                        let sira = ri - usize::from(ilk_satir);
                        Some(if bantli && sira % 2 == 0 { acik(v, 0.4) } else { acik(v, 0.2) })
                    });
                    if !kenar_bulundu {
                        if let Some(tp) = tcpr {
                            for ad in ["lnL", "lnR", "lnT", "lnB"] {
                                if let Some(ln) = cocuk(tp, ad) {
                                    if cocuk(ln, "noFill").is_some() {
                                        kenar_bulundu = true;
                                    } else if let Some(r) = cocuk(ln, "solidFill").and_then(|f| self.renk(f, None)) {
                                        kenar = Some((r, sayi(ln, "w").unwrap_or(12_700)));
                                        kenar_bulundu = true;
                                    }
                                    if kenar_bulundu {
                                        break;
                                    }
                                }
                            }
                        }
                    }
                    let rs = sayi::<usize>(tc, "rowSpan").unwrap_or(1).max(1);
                    let cs = sayi::<usize>(tc, "gridSpan").unwrap_or(1).max(1);
                    let ortulu = bool_ozn(tc, "hMerge") == Some(true) || bool_ozn(tc, "vMerge") == Some(true);
                    hucreler.push(Hucre { yazi, dolgu, birlesik: (rs > 1 || cs > 1).then_some((rs, cs)), ortulu });
                }
                satirlar.push((boy, hucreler));
            }
            if !kenar_bulundu {
                kenar = Some(if vurgu.is_some() { (self.tema.renkler.get("lt1").copied().unwrap_or(0xFFFFFF), 12_700) } else { (0x9CA3AF, 6_350) });
            }
            Tur::Tablo(Rc::new(Tablo { sutunlar, satirlar, kenar }))
        } else if uri.ends_with("/chart") {
            match self.grafik_oku(p, veri) {
                Some(g) => {
                    let (dolgu, cizgi) = self.grafik_zemini(p, veri);
                    return Some(Nesne { dolgu, cizgi, ..Nesne::yeni(Tur::Grafik(Rc::new(g)), x, y, w, h) });
                }
                None => {
                    self.uyarilar.push("grafik".into());
                    Tur::Bilinmeyen(tr("Grafik — okunamadı").into())
                }
            }
        } else if uri.ends_with("/diagram") {
            self.uyarilar.push("SmartArt".into());
            Tur::Bilinmeyen(tr("SmartArt — Yazıt'ta gösterilemiyor").into())
        } else {
            self.uyarilar.push(tr("gömülü nesne").into());
            Tur::Bilinmeyen(tr("Gömülü nesne").into())
        };
        Some(Nesne::yeni(tur, x, y, w, h))
    }

    /// Grafik alanının düz zemin rengi ve çerçevesi (`c:chartSpace/c:spPr`, yalnız RGB).
    fn grafik_zemini(&self, p: &ParcaBaglami, veri: Node) -> Zemin {
        let oku = || -> Option<Zemin> {
            let rid = veri.children().find(|c| c.tag_name().name() == "chart").and_then(|c| r_kimlik(c, "id"))?;
            let x = self.paket.metin(&p.rels.get(rid)?.0)?;
            let d = Document::parse(&x).ok()?;
            let sp = cocuk(d.root_element(), "spPr")?;
            let rgb = |n: Node| cocuk(n, "solidFill").and_then(|f| cocuk(f, "srgbClr")).and_then(|c| c.attribute("val")).and_then(|v| u32::from_str_radix(v, 16).ok());
            let cizgi = cocuk(sp, "ln").and_then(|ln| rgb(ln).map(|r| (r, sayi::<i64>(ln, "w").unwrap_or(9525))));
            Some((rgb(sp), cizgi))
        };
        oku().unwrap_or((None, None))
    }

    fn grafik_oku(&mut self, p: &ParcaBaglami, veri: Node) -> Option<Grafik> {
        let rid = veri.children().find(|c| c.tag_name().name() == "chart").and_then(|c| r_kimlik(c, "id"))?;
        let (hedef, _) = p.rels.get(rid)?;
        let x = self.paket.metin(hedef)?;
        let d = Document::parse(&x).ok()?;
        let kok = d.root_element();
        let chart = cocuk(kok, "chart")?;
        let alan = cocuk(chart, "plotArea")?;
        // Birleşik grafik: her tür öğesi kendi serilerini getirir; ilki grafiğin türü.
        let govdeler: Vec<(GrafikTur, Node)> = alan
            .children()
            .filter(Node::is_element)
            .filter_map(|c| {
                let t = match c.tag_name().name() {
                    "barChart" | "bar3DChart" => {
                        if cocuk(c, "barDir").and_then(|b| b.attribute("val")) == Some("bar") {
                            GrafikTur::Cubuk
                        } else {
                            GrafikTur::Sutun
                        }
                    }
                    "lineChart" | "line3DChart" | "areaChart" | "area3DChart" | "scatterChart" | "radarChart" | "stockChart" => GrafikTur::Cizgi,
                    "pieChart" | "pie3DChart" | "doughnutChart" | "ofPieChart" => GrafikTur::Pasta,
                    _ => return None,
                };
                Some((t, c))
            })
            .collect();
        let tur = govdeler.first()?.0;
        let noktalar = |n: Option<Node>| -> Vec<String> {
            let Some(n) = n else { return Vec::new() };
            let say = n.descendants().find(|d| d.tag_name().name() == "ptCount").and_then(|c| sayi::<usize>(c, "val")).unwrap_or(0);
            let mut v = vec![String::new(); say.min(10_000)];
            for pt in n.descendants().filter(|d| d.tag_name().name() == "pt") {
                let i: usize = sayi(pt, "idx").unwrap_or(v.len());
                let m = cocuk(pt, "v").and_then(|c| c.text()).unwrap_or("").to_string();
                if i >= v.len() && i < 10_000 {
                    v.resize(i + 1, String::new());
                }
                if i < v.len() {
                    v[i] = m;
                }
            }
            v
        };
        let mut seriler = Vec::new();
        let mut kategoriler = Vec::new();
        let mut dilim_renkleri = Vec::new();
        let mut baglar = GrafikBaglari::default();
        let formul = |n: Option<Node>| n.and_then(|n| n.descendants().find(|d| d.tag_name().name() == "f")).and_then(|f| f.text()).map(|t| t.trim().to_string()).filter(|t| !t.is_empty());
        let tum_seriler: Vec<(GrafikTur, Node)> = govdeler.iter().flat_map(|(t, g)| cocuklar(*g, "ser").map(move |s| (*t, s))).collect();
        for (si, (seri_turu, ser)) in tum_seriler.into_iter().enumerate() {
            let ad = cocuk(ser, "tx").map(|t| t.descendants().filter(|n| matches!(n.tag_name().name(), "v" | "t")).filter_map(|n| n.text()).collect::<String>()).unwrap_or_else(|| trf("Seri {}", &[&(si + 1)]));
            let sppr = cocuk(ser, "spPr");
            // Düz renk, degradenin orta rengi ya da çizgi rengi.
            let renk = sppr
                .and_then(|s| {
                    cocuk(s, "solidFill").and_then(|f| self.renk(f, None)).or_else(|| cocuk(s, "gradFill").and_then(|g| self.degrade(g)).map(|d| d.renk(0.5))).or_else(|| cocuk(s, "ln").and_then(|l| cocuk(l, "solidFill")).and_then(|f| self.renk(f, None)))
                })
                .unwrap_or_else(|| self.vurgu(si).unwrap_or(GRAFIK_RENKLERI[si % GRAFIK_RENKLERI.len()]));
            if kategoriler.is_empty() {
                kategoriler = noktalar(cocuk(ser, "cat"));
            }
            if baglar.kategori.is_none() {
                baglar.kategori = formul(cocuk(ser, "cat"));
            }
            baglar.seriler.push((formul(cocuk(ser, "tx")), formul(cocuk(ser, "val"))));
            let degerler: Vec<f64> = noktalar(cocuk(ser, "val")).iter().map(|s| s.trim().parse().unwrap_or(0.0)).collect();
            if si == 0 {
                for dpt in cocuklar(ser, "dPt") {
                    let i: usize = cocuk(dpt, "idx").and_then(|c| sayi(c, "val")).unwrap_or(0);
                    if let Some(r) = cocuk(dpt, "spPr").and_then(|s| cocuk(s, "solidFill")).and_then(|f| self.renk(f, None)) {
                        if i < 1000 {
                            if dilim_renkleri.len() <= i {
                                dilim_renkleri.resize(i + 1, 0);
                                for (k, d) in dilim_renkleri.iter_mut().enumerate() {
                                    if *d == 0 {
                                        *d = GRAFIK_RENKLERI[k % GRAFIK_RENKLERI.len()];
                                    }
                                }
                            }
                            dilim_renkleri[i] = r;
                        }
                    }
                }
            }
            seriler.push(Seri { ad, degerler, renk, tur: (seri_turu != tur).then_some(seri_turu) });
        }
        if kategoriler.is_empty() {
            let n = seriler.iter().map(|s| s.degerler.len()).max().unwrap_or(0);
            kategoriler = (1..=n).map(|i| i.to_string()).collect();
        }
        let baslik_d = cocuk(chart, "title");
        let mut baslik = baslik_d.map(|t| t.descendants().filter(|n| n.tag_name().name() == "t").filter_map(|n| n.text()).collect::<String>()).unwrap_or_default();
        let silindi = cocuk(chart, "autoTitleDeleted").and_then(|n| n.attribute("val")).is_some_and(|v| v == "1" || v == "true");
        if baslik.is_empty() && baslik_d.is_some() && !silindi && seriler.len() == 1 {
            baslik = seriler[0].ad.clone();
        }
        let yazi_rengi = kok
            .children()
            .find(|n| n.tag_name().name() == "txPr")
            .and_then(|t| t.descendants().find(|n| n.tag_name().name() == "defRPr"))
            .and_then(|r| cocuk(r, "solidFill"))
            .and_then(|f| self.renk(f, None))
            .unwrap_or(0x595959);
        let baglar = baglar.seriler.iter().any(|(_, v)| v.is_some()).then(|| Rc::new(baglar));
        let mut g = Grafik { baglar, tur, baslik, kategoriler, seriler, dilim_renkleri, gosterge: cocuk(chart, "legend").is_some(), yazi_rengi };
        g.duzelt();
        Some(g)
    }

    fn arka(&mut self, p: &ParcaBaglami, csld: Node) -> Option<Arka> {
        let bg = cocuk(csld, "bg")?;
        if let Some(bp) = cocuk(bg, "bgPr") {
            let (r, resim, _) = self.dolgu(p, bp, None);
            if let Some(res) = resim {
                return Some(Arka::Resim(res));
            }
            return r.map(Arka::Renk);
        }
        if let Some(br) = cocuk(bg, "bgRef") {
            return self.renk(br, None).map(Arka::Renk);
        }
        None
    }
}

fn taban_liste(a: &AnaStiller, ph: Option<&str>) -> Liste {
    let mut l = a.varsayilan.clone();
    let ust = match ph {
        Some("title") | Some("ctrTitle") => &a.baslik,
        Some("body") | Some("subTitle") | Some("obj") => &a.govde,
        Some(_) => &a.diger,
        None => return l,
    };
    for (i, d) in l.iter_mut().enumerate() {
        d.uzerine(&ust[i]);
    }
    l
}

/// `custGeom` ilk yolunu birim kareye çevirir.
fn ozel_yol(g: Node) -> Option<String> {
    let liste = cocuk(g, "pathLst")?;
    let mut y = Yol::default();
    for p in cocuklar(liste, "path") {
        let w = sayi::<f64>(p, "w").unwrap_or(1.0).max(1.0);
        let h = sayi::<f64>(p, "h").unwrap_or(1.0).max(1.0);
        let nokta = |n: Node| (sayi::<f64>(n, "x").unwrap_or(0.0) / w, sayi::<f64>(n, "y").unwrap_or(0.0) / h);
        for c in p.children().filter(Node::is_element) {
            let pt: Vec<(f64, f64)> = cocuklar(c, "pt").map(nokta).collect();
            match (c.tag_name().name(), pt.as_slice()) {
                ("moveTo", [a, ..]) => y.0.push(Komut::M(a.0, a.1)),
                ("lnTo", [a, ..]) => y.0.push(Komut::L(a.0, a.1)),
                ("cubicBezTo", [a, b, c]) => y.0.push(Komut::C(a.0, a.1, b.0, b.1, c.0, c.1)),
                ("quadBezTo", [a, b]) => y.0.push(Komut::C(a.0, a.1, a.0, a.1, b.0, b.1)),
                ("close", _) => y.0.push(Komut::Z),
                _ => {}
            }
        }
    }
    (!y.0.is_empty()).then(|| y.svg())
}

// ---------------------------------------------------------------- XLSX çizimleri

/// XLSX çizim bağlantı noktası: (sütun, sütun içi EMU, satır, satır içi EMU).
pub type XlsxNokta = (u32, i64, u32, i64);

#[derive(Debug, Clone)]
pub enum XlsxCapa {
    Iki(XlsxNokta, XlsxNokta),
    Tek(XlsxNokta, i64, i64),
    Mutlak(i64, i64, i64, i64),
}

/// Çizim parçasındaki bir bağlantının öğeleri: nesneler (0, 0, en, boy) kutusuna taşınmış.
pub struct XlsxCizim {
    pub capa: XlsxCapa,
    pub en: i64,
    pub boy: i64,
    pub nesneler: Vec<Nesne>,
    pub baglanti: Option<String>,
    /// Dosyada boyut yoktu (grafik çerçevesi): kutu çapadan alınmalı.
    pub boyutsuz: bool,
}

/// Paylaşılan paket: bir kez açılır, sayfaların çizimleri ondan okunur.
pub struct XlsxPaket {
    paket: Paket,
    tema: Tema,
}

impl XlsxPaket {
    pub fn yeni(dosyalar: HashMap<String, Vec<u8>>) -> XlsxPaket {
        let paket = Paket { dosyalar };
        let tema = paket
            .iliskiler("xl/workbook.xml")
            .values()
            .find(|(_, t)| t == "theme")
            .and_then(|(h, _)| paket.metin(h))
            .map(|x| tema_oku(&x))
            .unwrap_or_default();
        XlsxPaket { paket, tema }
    }

    pub fn dosyalar(self) -> HashMap<String, Vec<u8>> {
        self.paket.dosyalar
    }

    pub fn dosyalar_ref(&self) -> &HashMap<String, Vec<u8>> {
        &self.paket.dosyalar
    }

    /// `parca` (ör. xl/drawings/drawing1.xml) içindeki görünür çizimler.
    pub fn cizimler(&self, parca: &str, uyarilar: &mut Vec<String>) -> Vec<XlsxCizim> {
        let Some(x) = self.paket.metin(parca) else { return Vec::new() };
        let Ok(d) = Document::parse(&x) else { return Vec::new() };
        let harita = HashMap::new();
        // Köprüler (dış bağlantılar dahil).
        let (dizin, ad) = parca.rsplit_once('/').unwrap_or(("", parca));
        let mut kopruler: HashMap<String, String> = HashMap::new();
        if let Some(rx) = self.paket.metin(&format!("{dizin}/_rels/{ad}.rels")) {
            if let Ok(rd) = Document::parse(&rx) {
                for r in rd.descendants().filter(|n| n.tag_name().name() == "Relationship") {
                    if r.attribute("Type").is_some_and(|t| t.ends_with("/hyperlink")) {
                        if let (Some(id), Some(h)) = (r.attribute("Id"), r.attribute("Target")) {
                            kopruler.insert(id.to_string(), h.to_string());
                        }
                    }
                }
            }
        }
        let mut b = Baglam::yeni(&self.paket, &self.tema, &harita, uyarilar);
        let mut ana_stiller = AnaStiller { baslik: Default::default(), govde: Default::default(), diger: Default::default(), varsayilan: Default::default() };
        for d in ana_stiller.varsayilan.iter_mut() {
            d.punto = Some(1100);
            d.renk = self.tema.renkler.get("dk1").copied();
            d.font = self.tema.govde_font.clone();
        }
        let pb = ParcaBaglami { parca, rels: self.paket.iliskiler(parca), yerlesim: &[], ana: &[], ana_stiller: &ana_stiller };
        let _ = pb.parca;
        let nokta = |n: Option<Node>| -> Option<XlsxNokta> {
            let n = n?;
            let v = |a: &str| cocuk(n, a).and_then(|c| c.text()).and_then(|t| t.trim().parse::<i64>().ok()).unwrap_or(0);
            Some((v("col").max(0) as u32, v("colOff"), v("row").max(0) as u32, v("rowOff")))
        };
        let mut v = Vec::new();
        for capa in d.root_element().children().filter(Node::is_element) {
            let tur = capa.tag_name().name();
            let ext = cocuk(capa, "ext").map(|e| (sayi::<i64>(e, "cx").unwrap_or(0), sayi::<i64>(e, "cy").unwrap_or(0)));
            let c = match tur {
                "twoCellAnchor" => match (nokta(cocuk(capa, "from")), nokta(cocuk(capa, "to"))) {
                    (Some(a), Some(z)) => XlsxCapa::Iki(a, z),
                    _ => continue,
                },
                "oneCellAnchor" => match (nokta(cocuk(capa, "from")), ext) {
                    (Some(a), Some((cx, cy))) => XlsxCapa::Tek(a, cx, cy),
                    _ => continue,
                },
                "absoluteAnchor" => {
                    let pos = cocuk(capa, "pos");
                    let (cx, cy) = ext.unwrap_or((0, 0));
                    XlsxCapa::Mutlak(pos.and_then(|p| sayi(p, "x")).unwrap_or(0), pos.and_then(|p| sayi(p, "y")).unwrap_or(0), cx, cy)
                }
                _ => continue,
            };
            // Bağlantının asıl öğesi (AlternateContent ise Choice/Fallback içinden).
            let mut ust = capa.children().filter(Node::is_element).find(|n| matches!(n.tag_name().name(), "sp" | "pic" | "grpSp" | "graphicFrame" | "cxnSp" | "AlternateContent"));
            if let Some(ac) = ust.filter(|n| n.tag_name().name() == "AlternateContent") {
                let ic = ac.children().filter(Node::is_element).find(|n| n.tag_name().name() == "Fallback").or_else(|| ac.children().filter(Node::is_element).find(|n| n.tag_name().name() == "Choice"));
                ust = ic.and_then(|i| i.children().filter(Node::is_element).find(|n| matches!(n.tag_name().name(), "sp" | "pic" | "grpSp" | "graphicFrame" | "cxnSp")));
            }
            let Some(ust) = ust else { continue };
            let cnv = ust.descendants().find(|n| n.tag_name().name() == "cNvPr");
            if cnv.and_then(|n| bool_ozn(n, "hidden")).unwrap_or(false) {
                continue;
            }
            let baglanti = cnv.and_then(|n| cocuk(n, "hlinkClick")).and_then(|h| r_kimlik(h, "id")).and_then(|r| kopruler.get(r).cloned());
            let xf = match ust.tag_name().name() {
                "grpSp" => cocuk(ust, "grpSpPr").and_then(|g| cocuk(g, "xfrm")),
                "graphicFrame" => cocuk(ust, "xfrm"),
                _ => cocuk(ust, "spPr").and_then(|g| cocuk(g, "xfrm")),
            };
            let kutu = xf.and_then(xfrm_oku).map(|(x, y, w, h, ..)| (x, y, w, h)).filter(|k| k.2 > 0 && k.3 > 0);
            // Tek öğeyi kendi ağacından okumak için geçici bir ebeveyn yok: öğenin ebeveyni üzerinde
            // yalnız bu öğeyi işleyen küçük bir döngü.
            let mut nesneler = Vec::new();
            b.tek_oge(&pb, ust, &mut nesneler);
            if nesneler.is_empty() {
                continue;
            }
            const BIRIM: i64 = 1_000_000;
            let (kx, ky, kw, kh) = match kutu {
                Some(k) => k,
                None if nesneler.len() == 1 => {
                    let n = &mut nesneler[0];
                    (n.x, n.y, n.en.max(1), n.boy.max(1))
                }
                None => {
                    let x0 = nesneler.iter().map(|n| n.x).min().unwrap_or(0);
                    let y0 = nesneler.iter().map(|n| n.y).min().unwrap_or(0);
                    let x1 = nesneler.iter().map(|n| n.x + n.en).max().unwrap_or(1);
                    let y1 = nesneler.iter().map(|n| n.y + n.boy).max().unwrap_or(1);
                    (x0, y0, (x1 - x0).max(1), (y1 - y0).max(1))
                }
            };
            let boyutsuz = kw <= 1 && kh <= 1;
            let (kw, kh) = if boyutsuz { (BIRIM, BIRIM) } else { (kw, kh) };
            for n in &mut nesneler {
                n.x -= kx;
                n.y -= ky;
                if n.en <= 0 && n.boy <= 0 {
                    n.en = kw;
                    n.boy = kh;
                }
            }
            v.push(XlsxCizim { capa: c, en: kw, boy: kh, nesneler, baglanti, boyutsuz });
        }
        v
    }
}

impl Baglam<'_> {
    /// Tek DrawingML öğesini (sp, pic, grpSp, graphicFrame, cxnSp) okur.
    fn tek_oge(&mut self, p: &ParcaBaglami, oge: Node, cikti: &mut Vec<Nesne>) {
        match oge.tag_name().name() {
            "sp" | "cxnSp" => {
                if let Some(n) = self.sekil(p, oge, true) {
                    cikti.push(n);
                }
            }
            "pic" => {
                if let Some(n) = self.resim(p, oge) {
                    cikti.push(n);
                }
            }
            "graphicFrame" => {
                if let Some(n) = self.cerceve(p, oge) {
                    cikti.push(n);
                }
            }
            "grpSp" => {
                let Some(x) = cocuk(oge, "grpSpPr").and_then(|g| cocuk(g, "xfrm")) else { return };
                let (ox, oy, ew, eh, ..) = xfrm_oku(x).unwrap_or((0, 0, 1, 1, 0.0, false, false));
                let (cx, cy) = cocuk(x, "chOff").map_or((ox, oy), |n| (sayi(n, "x").unwrap_or(0), sayi(n, "y").unwrap_or(0)));
                let (cw, chh) = cocuk(x, "chExt").map_or((ew, eh), |n| (sayi(n, "cx").unwrap_or(1), sayi(n, "cy").unwrap_or(1)));
                let sx = if cw == 0 { 1.0 } else { ew as f64 / cw as f64 };
                let sy = if chh == 0 { 1.0 } else { eh as f64 / chh as f64 };
                let d = Donusum { sx, sy, tx: ox as f64 - cx as f64 * sx, ty: oy as f64 - cy as f64 * sy };
                self.agac(p, oge, d, true, cikti);
            }
            _ => {}
        }
    }
}

// ---------------------------------------------------------------- okuma

pub fn oku(bayt: &[u8]) -> Result<Okuma, String> {
    let paket = Paket::ac(std::io::Cursor::new(bayt))?;
    let mut uyarilar = Vec::new();
    let sunum_yolu = paket
        .iliskiler("")
        .values()
        .find(|(_, t)| t == "officeDocument")
        .map(|(h, _)| h.clone())
        .unwrap_or_else(|| "ppt/presentation.xml".into());
    let sx = paket.metin(&sunum_yolu).ok_or(tr("ppt/presentation.xml yok: bu bir PowerPoint dosyası değil"))?;
    let sd = Document::parse(&sx).map_err(|e| format!("presentation.xml bozuk: {e}"))?;
    let kok = sd.root_element();
    let mut sunum = Sunum::default();
    if let Some(sz) = cocuk(kok, "sldSz") {
        sunum.en = sayi(sz, "cx").unwrap_or(GENIS.0);
        sunum.boy = sayi(sz, "cy").unwrap_or(GENIS.1);
    }
    let srels = paket.iliskiler(&sunum_yolu);
    let slayt_yollari: Vec<String> = cocuk(kok, "sldIdLst")
        .map(|l| cocuklar(l, "sldId").filter_map(|s| r_kimlik(s, "id")).filter_map(|r| srels.get(r).map(|(h, _)| h.clone())).collect())
        .unwrap_or_default();

    // Asıl slayt: ilk slaydın ana slaydı (süsleri sununun asıl slaydına geçer).
    let mut asil_yolu: Option<String> = None;
    let mut asil_yerleri: Vec<(YerTutucu, (i64, i64, i64, i64))> = Vec::new();
    let mut slayt_altbilgileri: Vec<Option<AltBilgi>> = Vec::new();
    // Önbellek: ana slayt / yerleşim çözümlemeleri.
    for sy in &slayt_yollari {
        let Some(x) = paket.metin(sy) else { continue };
        let Ok(d) = Document::parse(&x) else {
            uyarilar.push(trf("{} okunamadı", &[&sy]));
            continue;
        };
        let rels = paket.iliskiler(sy);
        let yerlesim_yolu = rels.values().find(|(_, t)| t == "slideLayout").map(|(h, _)| h.clone()).unwrap_or_default();
        let yrels = paket.iliskiler(&yerlesim_yolu);
        let ana_yolu = yrels.values().find(|(_, t)| t == "slideMaster").map(|(h, _)| h.clone()).unwrap_or_default();
        let arels = paket.iliskiler(&ana_yolu);
        let tema = arels.values().find(|(_, t)| t == "theme").and_then(|(h, _)| paket.metin(h)).map(|x| tema_oku(&x)).unwrap_or_default();
        let ax = paket.metin(&ana_yolu).unwrap_or_default();
        let yx = paket.metin(&yerlesim_yolu).unwrap_or_default();
        let ad = Document::parse(&ax).ok();
        let yd = Document::parse(&yx).ok();
        let mut harita: HashMap<String, String> = HashMap::new();
        if let Some(cm) = ad.as_ref().and_then(|d| d.descendants().find(|n| n.tag_name().name() == "clrMap")) {
            for a in cm.attributes() {
                harita.insert(a.name().to_string(), a.value().to_string());
            }
        }
        let mut b = Baglam::yeni(&paket, &tema, &harita, &mut uyarilar);
        b.grup_koru = true;
        b.slayt_yollari = slayt_yollari.clone();
        // Ana stiller
        let mut ana_stiller = AnaStiller { baslik: Default::default(), govde: Default::default(), diger: Default::default(), varsayilan: Default::default() };
        for d in ana_stiller.varsayilan.iter_mut() {
            d.punto = Some(1800);
            d.renk = tema.renkler.get(harita.get("tx1").map(String::as_str).unwrap_or("dk1")).copied();
            d.font = tema.govde_font.clone();
        }
        if let Some(dts) = cocuk(kok, "defaultTextStyle") {
            b.liste_isle(dts, &mut ana_stiller.varsayilan);
        }
        if let Some(ts) = ad.as_ref().and_then(|d| d.descendants().find(|n| n.tag_name().name() == "txStyles")) {
            if let Some(n) = cocuk(ts, "titleStyle") {
                b.liste_isle(n, &mut ana_stiller.baslik);
            }
            if let Some(n) = cocuk(ts, "bodyStyle") {
                b.liste_isle(n, &mut ana_stiller.govde);
            }
            if let Some(n) = cocuk(ts, "otherStyle") {
                b.liste_isle(n, &mut ana_stiller.diger);
            }
        }
        let ana_agac = ad.as_ref().and_then(|d| d.descendants().find(|n| n.tag_name().name() == "spTree"));
        let yer_agac = yd.as_ref().and_then(|d| d.descendants().find(|n| n.tag_name().name() == "spTree"));
        let ana_yerler = ana_agac.map(|a| yerleri_oku(&b, a)).unwrap_or_default();
        let yerlesim_yerleri = yer_agac.map(|a| yerleri_oku(&b, a)).unwrap_or_default();
        let kok_s = d.root_element();
        let csld = cocuk(kok_s, "cSld");
        let goster_ana = |k: Option<Node>| k.and_then(|k| bool_ozn(k, "showMasterSp")).unwrap_or(true);
        let mut slayt = Slayt { gizli: kok_s.attribute("show") == Some("0"), ..Slayt::default() };
        // Arka plan: slayt → yerleşim → ana slayt.
        let pb_s = ParcaBaglami { parca: sy, rels: rels.clone(), yerlesim: &yerlesim_yerleri, ana: &ana_yerler, ana_stiller: &ana_stiller };
        let pb_y = ParcaBaglami { parca: &yerlesim_yolu, rels: yrels.clone(), yerlesim: &[], ana: &[], ana_stiller: &ana_stiller };
        let pb_a = ParcaBaglami { parca: &ana_yolu, rels: arels.clone(), yerlesim: &[], ana: &[], ana_stiller: &ana_stiller };
        let arka = csld
            .and_then(|c| b.arka(&pb_s, c))
            .or_else(|| yd.as_ref().and_then(|d| d.descendants().find(|n| n.tag_name().name() == "cSld")).and_then(|c| b.arka(&pb_y, c)))
            .or_else(|| ad.as_ref().and_then(|d| d.descendants().find(|n| n.tag_name().name() == "cSld")).and_then(|c| b.arka(&pb_a, c)));
        slayt.arka = arka.unwrap_or(Arka::Renk(tema.renkler.get(harita.get("bg1").map(String::as_str).unwrap_or("lt1")).copied().unwrap_or(0xFFFFFF)));
        // Ana slayt ve yerleşim süsleri.
        let yd_kok = yd.as_ref().map(|d| d.root_element());
        if asil_yolu.is_none() {
            asil_yolu = Some(ana_yolu.clone());
            let a_csld = ad.as_ref().and_then(|d| d.descendants().find(|n| n.tag_name().name() == "cSld"));
            sunum.asil.arka = a_csld.and_then(|c| b.arka(&pb_a, c)).unwrap_or(Arka::Renk(tema.renkler.get(harita.get("bg1").map(String::as_str).unwrap_or("lt1")).copied().unwrap_or(0xFFFFFF)));
            if let Some(a) = ana_agac {
                let bas = b.kimlikler.len();
                b.agac(&pb_a, a, Donusum::BIRIM, false, &mut sunum.asil.nesneler);
                b.kimlikler.truncate(bas);
            }
            for (yer, tur) in [(YerTutucu::Baslik, "title"), (YerTutucu::Icerik, "body")] {
                if let Some(k) = yer_bul(&ana_yerler, tur, None, false).and_then(|k| k.xfrm) {
                    asil_yerleri.push((yer, k));
                }
            }
        }
        if asil_yolu.as_deref() == Some(ana_yolu.as_str()) {
            slayt.asil_gizle = !(goster_ana(Some(kok_s)) && goster_ana(yd_kok));
        } else if goster_ana(Some(kok_s)) && goster_ana(yd_kok) {
            if let Some(a) = ana_agac {
                b.agac(&pb_a, a, Donusum::BIRIM, false, &mut slayt.nesneler);
            }
        }
        if goster_ana(Some(kok_s)) {
            if let Some(a) = yer_agac {
                b.agac(&pb_y, a, Donusum::BIRIM, false, &mut slayt.nesneler);
            }
        }
        let taban = slayt.nesneler.len();
        b.altbilgi = None;
        if let Some(a) = csld.and_then(|c| cocuk(c, "spTree")) {
            b.agac(&pb_s, a, Donusum::BIRIM, true, &mut slayt.nesneler);
        }
        slayt_altbilgileri.push(b.altbilgi.take());
        let _ = pb_s.parca;
        // Animasyonlar: hedef kimlikler slaytın kendi nesneleri arasında aranır.
        for (hedef, a) in zamanlama_oku(kok_s) {
            let eslesen: Vec<usize> = (taban..slayt.nesneler.len()).filter(|&i| b.kimlikler.get(i) == Some(&hedef)).collect();
            // Gruptan açılan parçalar birlikte oynar.
            for (k, i) in eslesen.into_iter().enumerate() {
                let n = &mut slayt.nesneler[i];
                if n.animler.iter().any(|x| x.sinif == a.sinif) {
                    continue;
                }
                n.animler.push(if k == 0 { a } else { Anim { tetik: Tetik::Birlikte, ..a } });
            }
        }
        slayt.sirala();
        slayt.gecis = gecis_oku(kok_s);
        slayt.otomatik = otomatik_oku(kok_s);
        // Konuşmacı notları
        if let Some((ny, _)) = rels.values().find(|(_, t)| t == "notesSlide") {
            if let Some(nd) = paket.metin(ny).and_then(|x| Document::parse(&x).ok().map(|d| d.descendants().filter(|n| n.tag_name().name() == "sp").find(|sp| yol(*sp, &["nvSpPr", "nvPr", "ph"]).is_some_and(|ph| ph.attribute("type") == Some("body"))).and_then(|sp| cocuk(sp, "txBody")).map(duz_paragraflar))) {
                slayt.notlar = nd.unwrap_or_default();
            }
        }
        sunum.slaytlar.push(slayt);
    }
    if sunum.slaytlar.is_empty() {
        sunum = Sunum { en: sunum.en, boy: sunum.boy, ..Sunum::yeni() };
    }
    // Alt bilgi: herhangi bir slayttaki; ilk (başlık) slaytta yoksa orada gizli.
    if let Some(a) = slayt_altbilgileri.iter().flatten().next() {
        sunum.altbilgi = AltBilgi {
            baslikta_gizle: slayt_altbilgileri.first().is_some_and(Option::is_none) && sunum.slaytlar.first().is_some_and(super::ciz::baslik_slayti),
            ..a.clone()
        };
    }
    sunum.asil_kur();
    for (yer, (x, y, w, h)) in asil_yerleri {
        if let Some(n) = sunum.asil.nesneler.iter_mut().find(|n| n.yer == Some(yer)) {
            (n.x, n.y, n.en, n.boy) = (x, y, w, h);
        }
    }
    uyarilar.sort();
    uyarilar.dedup();
    Ok(Okuma { sunum, uyarilar })
}

// ---------------------------------------------------------------- yazma

pub fn kac(s: &str) -> String {
    let mut o = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => o.push_str("&amp;"),
            '<' => o.push_str("&lt;"),
            '>' => o.push_str("&gt;"),
            '"' => o.push_str("&quot;"),
            c if (c as u32) < 0x20 && c != '\t' && c != '\n' && c != '\r' => {}
            c => o.push(c),
        }
    }
    o
}

const NS: &str = r#"xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main""#;
const XML_BAS: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n";

fn renk_xml(r: u32) -> String {
    format!(r#"<a:solidFill><a:srgbClr val="{r:06X}"/></a:solidFill>"#)
}

/// Bağlantı yazıcısı: bağlantı → `a:hlinkClick` öğesi.
type KopruYaz<'a> = dyn FnMut(&Kopru) -> String + 'a;

fn rpr(etiket: &str, b: &Bicim) -> String {
    rpr_k(etiket, b, &mut |_| String::new())
}

fn rpr_k(etiket: &str, b: &Bicim, kp: &mut KopruYaz) -> String {
    let mut s = format!(r#"<a:{etiket} lang="tr-TR" sz="{}""#, b.punto.clamp(100, 400_000));
    if b.kalin {
        s.push_str(r#" b="1""#);
    }
    if b.italik {
        s.push_str(r#" i="1""#);
    }
    if b.alti {
        s.push_str(r#" u="sng""#);
    }
    if b.ustu {
        s.push_str(r#" strike="sngStrike""#);
    }
    s.push_str(r#" dirty="0">"#);
    s.push_str(&renk_xml(b.renk));
    if let Some(f) = &b.yazi_tipi {
        s.push_str(&format!(r#"<a:latin typeface="{0}"/><a:cs typeface="{0}"/>"#, kac(f)));
    }
    if let Some(k) = &b.kopru {
        s.push_str(&kp(k));
    }
    s.push_str(&format!("</a:{etiket}>"));
    s
}

fn yazi_xml(y: &Yazi, etiket: &str, olcek_yaz: bool, kp: &mut KopruYaz) -> String {
    let mut s = format!("<{etiket}>");
    let anchor = match y.dikey {
        Dikey::Ust => "t",
        Dikey::Orta => "ctr",
        Dikey::Alt => "b",
    };
    s.push_str(&format!(
        r#"<a:bodyPr{} wrap="{}" lIns="{}" tIns="{}" rIns="{}" bIns="{}" anchor="{anchor}" rtlCol="0">"#,
        match y.yon {
            90 => r#" vert="vert""#,
            270 => r#" vert="vert270""#,
            _ => "",
        },
        if y.sar { "square" } else { "none" },
        y.bosluk[0],
        y.bosluk[1],
        y.bosluk[2],
        y.bosluk[3]
    ));
    if olcek_yaz && y.olcek < 0.999 {
        s.push_str(&format!(r#"<a:normAutofit fontScale="{}"/>"#, (y.olcek * 100_000.0).round() as i64));
    } else {
        s.push_str("<a:noAutofit/>");
    }
    s.push_str("</a:bodyPr><a:lstStyle/>");
    for p in &y.paragraflar {
        s.push_str("<a:p>");
        let algn = match p.hiza {
            Hiza::Sol => "l",
            Hiza::Orta => "ctr",
            Hiza::Sag => "r",
            Hiza::IkiYana => "just",
        };
        s.push_str(&format!(r#"<a:pPr marL="{}" indent="{}" algn="{algn}""#, p.sol, -p.asili));
        if p.duzey > 0 {
            s.push_str(&format!(r#" lvl="{}""#, p.duzey.min(8)));
        }
        s.push('>');
        s.push_str(&format!(r#"<a:lnSpc><a:spcPct val="{}"/></a:lnSpc>"#, (p.aralik * 100_000.0).round() as i64));
        s.push_str(&format!(r#"<a:spcBef><a:spcPts val="{}"/></a:spcBef>"#, p.once / 127));
        s.push_str(&format!(r#"<a:spcAft><a:spcPts val="{}"/></a:spcAft>"#, p.sonra / 127));
        match p.madde {
            None => s.push_str("<a:buNone/>"),
            Some('#') => s.push_str(r#"<a:buFont typeface="+mj-lt"/><a:buAutoNum type="arabicPeriod"/>"#),
            Some(c) => s.push_str(&format!(r#"<a:buFont typeface="Arial"/><a:buChar char="{}"/>"#, kac(&c.to_string()))),
        }
        s.push_str("</a:pPr>");
        for d in &p.dilimler {
            for (i, parca) in d.metin.split('\n').enumerate() {
                if i > 0 {
                    s.push_str(&format!("<a:br>{}</a:br>", rpr("rPr", &d.bicim)));
                }
                if !parca.is_empty() {
                    s.push_str(&format!("<a:r>{}<a:t>{}</a:t></a:r>", rpr_k("rPr", &d.bicim, kp), kac(parca)));
                }
            }
        }
        s.push_str(&rpr("endParaRPr", p.bicim()));
        s.push_str("</a:p>");
    }
    s.push_str(&format!("</{etiket}>"));
    s
}

fn xfrm_xml(n: &Nesne, etiket: &str) -> String {
    let mut s = format!("<{etiket}");
    if n.don != 0.0 {
        s.push_str(&format!(r#" rot="{}""#, (n.don.rem_euclid(360.0) * 60_000.0).round() as i64));
    }
    if n.yatay_cevir {
        s.push_str(r#" flipH="1""#);
    }
    if n.dikey_cevir {
        s.push_str(r#" flipV="1""#);
    }
    s.push_str(&format!(r#"><a:off x="{}" y="{}"/><a:ext cx="{}" cy="{}"/></{etiket}>"#, n.x, n.y, n.en.max(0), n.boy.max(0)));
    s
}

fn cizgi_xml(c: Option<(u32, i64)>) -> String {
    match c {
        Some((r, w)) => format!(r#"<a:ln w="{w}">{}</a:ln>"#, renk_xml(r)),
        None => "<a:ln><a:noFill/></a:ln>".into(),
    }
}

/// Birim karedeki yolu custGeom olarak yazar.
fn ozel_xml(svg: &str) -> String {
    const B: f64 = 100_000.0;
    let y = Yol::coz(svg);
    let mut s = format!(r#"<a:custGeom><a:avLst/><a:gdLst/><a:ahLst/><a:cxnLst/><a:rect l="0" t="0" r="r" b="b"/><a:pathLst><a:path w="{B}" h="{B}">"#);
    let pt = |x: f64, y: f64| format!(r#"<a:pt x="{}" y="{}"/>"#, (x * B).round() as i64, (y * B).round() as i64);
    for k in &y.0 {
        match *k {
            Komut::M(x, yy) => s.push_str(&format!("<a:moveTo>{}</a:moveTo>", pt(x, yy))),
            Komut::L(x, yy) => s.push_str(&format!("<a:lnTo>{}</a:lnTo>", pt(x, yy))),
            Komut::C(a, b, c, d, x, yy) => s.push_str(&format!("<a:cubicBezTo>{}{}{}</a:cubicBezTo>", pt(a, b), pt(c, d), pt(x, yy))),
            Komut::Z => s.push_str("<a:close/>"),
        }
    }
    s.push_str("</a:path></a:pathLst></a:custGeom>");
    s
}

struct Medya {
    /// (Rc adresi, paket yolu, resim)
    liste: Vec<(usize, String, Rc<Resim>)>,
    /// Ses ve video dosyaları.
    ortam: Vec<(usize, String, Rc<super::model::Medya>)>,
}

impl Medya {
    fn ortam_ekle(&mut self, m: &Rc<super::model::Medya>) -> String {
        let a = Rc::as_ptr(m) as usize;
        if let Some((_, y, _)) = self.ortam.iter().find(|(k, _, _)| *k == a) {
            return y.clone();
        }
        let y = format!("ppt/media/media{}.{}", self.ortam.len() + 1, m.uzanti);
        self.ortam.push((a, y.clone(), m.clone()));
        y
    }

    fn ekle(&mut self, r: &Rc<Resim>) -> String {
        let a = Rc::as_ptr(r) as usize;
        if let Some((_, y, _)) = self.liste.iter().find(|(k, _, _)| *k == a) {
            return y.clone();
        }
        let y = format!("ppt/media/image{}.{}", self.liste.len() + 1, if r.uzanti == "jpeg" { "jpeg" } else { &r.uzanti });
        self.liste.push((a, y.clone(), r.clone()));
        y
    }
}

/// Grafik zemini: dolgu ve (çizgi rengi, kalınlık EMU).
type Zemin = (Option<u32>, Option<(u32, i64)>);

/// Bir slaydın ilişkisi: (kimlik, tür, hedef).
type Iliski = (String, String, String);

/// Grafik ve gömülü çalışma kitabı için sütun harfi (0 → A).
pub fn sutun_harfi(c: usize) -> String {
    crate::tablo::model::Adres::yeni(0, c as u32).a1().trim_end_matches('1').to_string()
}

fn yazi_ozellikleri(boy: u32, renk: u32, kalin: bool) -> String {
    format!(
        r#"<c:txPr><a:bodyPr/><a:lstStyle/><a:p><a:pPr><a:defRPr sz="{boy}"{}><a:solidFill><a:srgbClr val="{renk:06X}"/></a:solidFill></a:defRPr></a:pPr><a:endParaRPr lang="tr-TR"/></a:p></c:txPr>"#,
        if kalin { r#" b="1""# } else { "" },
    )
}

/// `c:chartSpace` belgesi (veriler önbellekte; düzenleme için gömülü kitaba başvurur).
/// Grafiğin hücre başvuruları (hesap tablosundaki grafik için).
pub struct GrafikKaynak {
    pub kategori: Option<String>,
    /// Seri adı hücresi (yoksa ad düz yazılır) ve değer aralığı.
    pub seriler: Vec<(Option<String>, String)>,
}

pub fn grafik_xml(g: &Grafik, kaynak: Option<&GrafikKaynak>) -> String {
    let n = g.kategoriler.len();
    let srgb = |r: u32| format!(r#"<a:srgbClr val="{r:06X}"/>"#);
    let kategori_ref = match kaynak {
        Some(k) => k.kategori.clone(),
        None => Some(format!("Sayfa1!$A$2:$A${}", n + 1)),
    };
    let kategori = if let Some(f) = kategori_ref {
        let mut s = format!(r#"<c:cat><c:strRef><c:f>{}</c:f><c:strCache><c:ptCount val="{n}"/>"#, kac(&f));
        for (i, k) in g.kategoriler.iter().enumerate() {
            s.push_str(&format!(r#"<c:pt idx="{i}"><c:v>{}</c:v></c:pt>"#, kac(k)));
        }
        s.push_str("</c:strCache></c:strRef></c:cat>");
        s
    } else {
        String::new()
    };
    let mut seriler = String::new();
    for (si, sr) in g.seriler.iter().enumerate() {
        let h = sutun_harfi(si + 1);
        let (ad_ref, deger_ref) = match kaynak {
            Some(k) => k.seriler.get(si).cloned().unwrap_or((None, String::new())),
            None => (Some(format!("Sayfa1!${h}$1")), format!("Sayfa1!${h}$2:${h}${}", n + 1)),
        };
        let tx = match ad_ref {
            Some(f) => format!(r#"<c:strRef><c:f>{}</c:f><c:strCache><c:ptCount val="1"/><c:pt idx="0"><c:v>{}</c:v></c:pt></c:strCache></c:strRef>"#, kac(&f), kac(&sr.ad)),
            None => format!("<c:v>{}</c:v>", kac(&sr.ad)),
        };
        seriler.push_str(&format!(r#"<c:ser><c:idx val="{si}"/><c:order val="{si}"/><c:tx>{tx}</c:tx>"#));
        match g.tur {
            GrafikTur::Cizgi => seriler.push_str(&format!(
                r#"<c:spPr><a:ln w="28575" cap="rnd"><a:solidFill>{0}</a:solidFill><a:round/></a:ln></c:spPr><c:marker><c:symbol val="circle"/><c:size val="5"/><c:spPr><a:solidFill>{0}</a:solidFill><a:ln><a:noFill/></a:ln></c:spPr></c:marker>"#,
                srgb(sr.renk)
            )),
            GrafikTur::Pasta => {
                for i in 0..n {
                    seriler.push_str(&format!(
                        r#"<c:dPt><c:idx val="{i}"/><c:bubble3D val="0"/><c:spPr><a:solidFill>{}</a:solidFill><a:ln w="19050"><a:solidFill><a:srgbClr val="FFFFFF"/></a:solidFill></a:ln></c:spPr></c:dPt>"#,
                        srgb(g.dilim_rengi(i))
                    ));
                }
            }
            _ => seriler.push_str(&format!(r#"<c:spPr><a:solidFill>{}</a:solidFill></c:spPr><c:invertIfNegative val="0"/>"#, srgb(sr.renk))),
        }
        seriler.push_str(&kategori);
        seriler.push_str(&format!(r#"<c:val><c:numRef><c:f>{}</c:f><c:numCache><c:formatCode>General</c:formatCode><c:ptCount val="{n}"/>"#, kac(&deger_ref)));
        for (i, v) in sr.degerler.iter().enumerate().take(n) {
            seriler.push_str(&format!(r#"<c:pt idx="{i}"><c:v>{v}</c:v></c:pt>"#));
        }
        seriler.push_str("</c:numCache></c:numRef></c:val>");
        if g.tur == GrafikTur::Cizgi {
            seriler.push_str(r#"<c:smooth val="0"/>"#);
        }
        seriler.push_str("</c:ser>");
        if g.tur == GrafikTur::Pasta {
            break;
        }
    }
    let eksen_yazi = yazi_ozellikleri(1200, g.yazi_rengi, false);
    let eksenler = format!(
        r#"<c:catAx><c:axId val="50010001"/><c:scaling><c:orientation val="minMax"/></c:scaling><c:delete val="0"/><c:axPos val="{}"/><c:numFmt formatCode="General" sourceLinked="1"/><c:majorTickMark val="none"/><c:minorTickMark val="none"/><c:tickLblPos val="nextTo"/><c:spPr><a:ln w="9525"><a:solidFill><a:srgbClr val="BFBFBF"/></a:solidFill></a:ln></c:spPr>{eksen_yazi}<c:crossAx val="50010002"/><c:crosses val="autoZero"/><c:auto val="1"/><c:lblAlgn val="ctr"/><c:lblOffset val="100"/><c:noMultiLvlLbl val="0"/></c:catAx><c:valAx><c:axId val="50010002"/><c:scaling><c:orientation val="minMax"/></c:scaling><c:delete val="0"/><c:axPos val="{}"/><c:majorGridlines><c:spPr><a:ln w="9525"><a:solidFill><a:srgbClr val="D9D9D9"/></a:solidFill></a:ln></c:spPr></c:majorGridlines><c:numFmt formatCode="General" sourceLinked="1"/><c:majorTickMark val="none"/><c:minorTickMark val="none"/><c:tickLblPos val="nextTo"/><c:spPr><a:ln><a:noFill/></a:ln></c:spPr>{eksen_yazi}<c:crossAx val="50010001"/><c:crosses val="autoZero"/><c:crossBetween val="between"/></c:valAx>"#,
        if g.tur == GrafikTur::Cubuk { "l" } else { "b" },
        if g.tur == GrafikTur::Cubuk { "b" } else { "l" },
    );
    let govde = match g.tur {
        GrafikTur::Sutun | GrafikTur::Cubuk => format!(
            r#"<c:barChart><c:barDir val="{}"/><c:grouping val="clustered"/><c:varyColors val="0"/>{seriler}<c:gapWidth val="150"/><c:axId val="50010001"/><c:axId val="50010002"/></c:barChart>{eksenler}"#,
            if g.tur == GrafikTur::Cubuk { "bar" } else { "col" }
        ),
        GrafikTur::Cizgi => format!(r#"<c:lineChart><c:grouping val="standard"/><c:varyColors val="0"/>{seriler}<c:marker val="1"/><c:axId val="50010001"/><c:axId val="50010002"/></c:lineChart>{eksenler}"#),
        GrafikTur::Pasta => format!(r#"<c:pieChart><c:varyColors val="1"/>{seriler}<c:firstSliceAng val="0"/></c:pieChart>"#),
    };
    let baslik = if g.baslik.is_empty() {
        r#"<c:autoTitleDeleted val="1"/>"#.to_string()
    } else {
        format!(
            r#"<c:title><c:tx><c:rich><a:bodyPr/><a:lstStyle/><a:p><a:pPr><a:defRPr sz="1800" b="1"/></a:pPr><a:r><a:rPr lang="tr-TR" sz="1800" b="1"><a:solidFill>{}</a:solidFill></a:rPr><a:t>{}</a:t></a:r></a:p></c:rich></c:tx><c:overlay val="0"/></c:title><c:autoTitleDeleted val="0"/>"#,
            srgb(g.yazi_rengi),
            kac(&g.baslik)
        )
    };
    let gosterge = if g.gosterge { format!(r#"<c:legend><c:legendPos val="b"/><c:overlay val="0"/>{}</c:legend>"#, yazi_ozellikleri(1200, g.yazi_rengi, false)) } else { String::new() };
    format!(
        r#"{XML_BAS}<c:chartSpace xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><c:date1904 val="0"/><c:lang val="tr-TR"/><c:roundedCorners val="0"/><c:chart>{baslik}<c:plotArea><c:layout/>{govde}<c:spPr><a:noFill/><a:ln><a:noFill/></a:ln></c:spPr></c:plotArea>{gosterge}<c:plotVisOnly val="1"/><c:dispBlanksAs val="gap"/></c:chart>{}{}{}</c:chartSpace>"#,
        // Hesap tablosundaki grafik beyaz zeminli ve ince çerçeveli.
        if kaynak.is_some() {
            r#"<c:spPr><a:solidFill><a:srgbClr val="FFFFFF"/></a:solidFill><a:ln w="9525"><a:solidFill><a:srgbClr val="D9D9D9"/></a:solidFill></a:ln></c:spPr>"#
        } else {
            r#"<c:spPr><a:noFill/><a:ln><a:noFill/></a:ln></c:spPr>"#
        },
        yazi_ozellikleri(1200, g.yazi_rengi, false),
        if kaynak.is_some() { "" } else { r#"<c:externalData r:id="rId1"><c:autoUpdate val="0"/></c:externalData>"# }
    )
}

/// Grafiğin verileriyle XLSX (PowerPoint'te "Verileri düzenle" için).
fn grafik_kitabi(g: &Grafik) -> Vec<u8> {
    use crate::tablo::model::{Adres, Icerik, Kitap};
    let mut k = Kitap::yeni();
    let sf = &mut k.sayfalar[0];
    for (si, sr) in g.seriler.iter().enumerate() {
        sf.icerik_koy(Adres::yeni(0, si as u32 + 1), Icerik::Metin(sr.ad.as_str().into()));
        for (i, v) in sr.degerler.iter().enumerate() {
            sf.icerik_koy(Adres::yeni(i as u32 + 1, si as u32 + 1), Icerik::Sayi(*v));
        }
    }
    for (i, c) in g.kategoriler.iter().enumerate() {
        sf.icerik_koy(Adres::yeni(i as u32 + 1, 0), Icerik::Metin(c.as_str().into()));
    }
    let mut v = std::io::Cursor::new(Vec::new());
    let _ = crate::tablo::xlsx::yaz(&k, &mut v);
    v.into_inner()
}

/// Tıklamayla giriş animasyonları (`p:timing`); `yazilan`: nesne yazıldı mı.
fn zamanlama_xml(sl: &Slayt, kimlikler: &[u32]) -> String {
    let yazilan: Vec<bool> = kimlikler.iter().map(|k| *k != 0).collect();
    let adimlar: Vec<Adim> = sl
        .adimlar()
        .into_iter()
        .map(|a| Adim { ogeler: a.ogeler.into_iter().filter(|o| yazilan.get(o.nesne).copied().unwrap_or(false)).collect(), ..a })
        .filter(|a| !a.ogeler.is_empty())
        .collect();
    if adimlar.is_empty() {
        return String::new();
    }
    let mut id = 2u32;
    let mut yeni = || {
        id += 1;
        id
    };
    let mut xml = String::new();
    let mut bld = String::new();
    let mut bld_yazilan: Vec<usize> = Vec::new();
    for adim in &adimlar {
        let dis = yeni();
        let kosul = if adim.oto { r#"<p:cond delay="indefinite"/><p:cond evt="onBegin" delay="0"><p:tn val="2"/></p:cond>"# } else { r#"<p:cond delay="indefinite"/>"# };
        xml.push_str(&format!(r#"<p:par><p:cTn id="{dis}" fill="hold"><p:stCondLst>{kosul}</p:stCondLst><p:childTnLst>"#));
        for o in &adim.ogeler {
            let (i, g) = (o.nesne, o.anim);
            let spid = kimlikler.get(i).copied().unwrap_or(0);
            let sure = g.sure.max(1);
            let hedef = format!(r#"<p:tgtEl><p:spTgt spid="{spid}"/></p:tgtEl>"#);
            let gorunurluk = |id: u32, gecikme: u32, deger: &str| {
                format!(
                    r#"<p:set><p:cBhvr><p:cTn id="{id}" dur="1" fill="hold"><p:stCondLst><p:cond delay="{gecikme}"/></p:stCondLst></p:cTn>{hedef}<p:attrNameLst><p:attrName>style.visibility</p:attrName></p:attrNameLst></p:cBhvr><p:to><p:strVal val="{deger}"/></p:to></p:set>"#
                )
            };
            let anim = |id: u32, ad: &str, bas: &str, son: &str| {
                format!(
                    r#"<p:anim calcmode="lin" valueType="num"><p:cBhvr additive="base"><p:cTn id="{id}" dur="{sure}" fill="hold"/>{hedef}<p:attrNameLst><p:attrName>{ad}</p:attrName></p:attrNameLst></p:cBhvr><p:tavLst><p:tav tm="0"><p:val><p:strVal val="{bas}"/></p:val></p:tav><p:tav tm="100000"><p:val><p:strVal val="{son}"/></p:val></p:tav></p:tavLst></p:anim>"#
                )
            };
            let solma = |id: u32, yon: &str| format!(r#"<p:animEffect transition="{yon}" filter="fade"><p:cBhvr><p:cTn id="{id}" dur="{sure}"/>{hedef}</p:cBhvr></p:animEffect>"#);
            let don = |id: u32, by: i64, dur: u32, ek: &str| format!(r#"<p:animRot by="{by}"><p:cBhvr><p:cTn id="{id}" dur="{dur}" fill="hold"{ek}/>{hedef}<p:attrNameLst><p:attrName>r</p:attrName></p:attrNameLst></p:cBhvr></p:animRot>"#);
            let (sinif, preset, alt, ic) = match (g.sinif, g.efekt) {
                (AnimSinif::Giris, Efekt::Solma) => ("entr", 10, 0, format!("{}{}", gorunurluk(yeni(), 0, "visible"), solma(yeni(), "in"))),
                (AnimSinif::Giris, Efekt::Ucarak) => ("entr", 2, 4, format!("{}{}{}", gorunurluk(yeni(), 0, "visible"), anim(yeni(), "ppt_x", "#ppt_x", "#ppt_x"), anim(yeni(), "ppt_y", "1+#ppt_h/2", "#ppt_y"))),
                (AnimSinif::Giris, Efekt::Yakinlas) => ("entr", 53, 16, format!("{}{}{}{}", gorunurluk(yeni(), 0, "visible"), anim(yeni(), "ppt_w", "0", "#ppt_w"), anim(yeni(), "ppt_h", "0", "#ppt_h"), solma(yeni(), "in"))),
                (AnimSinif::Giris, _) => ("entr", 1, 0, gorunurluk(yeni(), 0, "visible")),
                (AnimSinif::Cikis, Efekt::Solma) => ("exit", 10, 0, format!("{}{}", solma(yeni(), "out"), gorunurluk(yeni(), sure - 1, "hidden"))),
                (AnimSinif::Cikis, Efekt::Ucarak) => ("exit", 2, 4, format!("{}{}{}", anim(yeni(), "ppt_x", "#ppt_x", "#ppt_x"), anim(yeni(), "ppt_y", "#ppt_y", "1+#ppt_h/2"), gorunurluk(yeni(), sure - 1, "hidden"))),
                (AnimSinif::Cikis, Efekt::Yakinlas) => ("exit", 53, 16, format!("{}{}{}{}", anim(yeni(), "ppt_w", "#ppt_w", "0"), anim(yeni(), "ppt_h", "#ppt_h", "0"), solma(yeni(), "out"), gorunurluk(yeni(), sure - 1, "hidden"))),
                (AnimSinif::Cikis, _) => ("exit", 1, 0, gorunurluk(yeni(), 0, "hidden")),
                (_, Efekt::Don) => ("emph", 8, 0, don(yeni(), 21_600_000, sure, "")),
                (_, Efekt::Salla) => ("emph", 32, 0, don(yeni(), 360_000, (sure / 4).max(1), r#" autoRev="1" repeatCount="2000""#)),
                (_, Efekt::Yanip) => (
                    "emph",
                    35,
                    0,
                    format!(
                        r#"<p:set><p:cBhvr><p:cTn id="{}" dur="{}" autoRev="1" repeatCount="3000" fill="hold"/>{hedef}<p:attrNameLst><p:attrName>style.visibility</p:attrName></p:attrNameLst></p:cBhvr><p:to><p:strVal val="hidden"/></p:to></p:set>"#,
                        yeni(),
                        (sure / 6).max(1)
                    ),
                ),
                (_, _) => ("emph", 26, 0, format!(r#"<p:animScale><p:cBhvr><p:cTn id="{}" dur="{}" autoRev="1" fill="hold"/>{hedef}</p:cBhvr><p:by x="110000" y="110000"/></p:animScale>"#, yeni(), (sure / 2).max(1))),
            };
            let tur = match g.tetik {
                Tetik::Tik if !adim.oto => "clickEffect",
                Tetik::Sonra | Tetik::Tik => "afterEffect",
                Tetik::Birlikte => "withEffect",
            };
            let (b, c) = (yeni(), yeni());
            let taban = o.bas - g.gecikme;
            xml.push_str(&format!(
                r#"<p:par><p:cTn id="{b}" fill="hold"><p:stCondLst><p:cond delay="{taban}"/></p:stCondLst><p:childTnLst><p:par><p:cTn id="{c}" presetID="{preset}" presetClass="{sinif}" presetSubtype="{alt}" fill="hold" grpId="0" nodeType="{tur}"><p:stCondLst><p:cond delay="{}"/></p:stCondLst><p:childTnLst>{ic}</p:childTnLst></p:cTn></p:par></p:childTnLst></p:cTn></p:par>"#,
                g.gecikme
            ));
            if !bld_yazilan.contains(&i) {
                bld_yazilan.push(i);
                match sl.nesneler[i].tur {
                    Tur::Sekil(_) | Tur::Ozel(_) => bld.push_str(&format!(r#"<p:bldP spid="{spid}" grpId="0" animBg="1"/>"#)),
                    Tur::Tablo(_) | Tur::Grafik(_) => bld.push_str(&format!(r#"<p:bldGraphic spid="{spid}" grpId="0"><p:bldAsOne/></p:bldGraphic>"#)),
                    _ => {}
                }
            }
        }
        xml.push_str("</p:childTnLst></p:cTn></p:par>");
    }
    let bld = if bld.is_empty() { String::new() } else { format!("<p:bldLst>{bld}</p:bldLst>") };
    format!(
        r#"<p:timing><p:tnLst><p:par><p:cTn id="1" dur="indefinite" restart="never" nodeType="tmRoot"><p:childTnLst><p:seq concurrent="1" nextAc="seek"><p:cTn id="2" dur="indefinite" nodeType="mainSeq"><p:childTnLst>{xml}</p:childTnLst></p:cTn><p:prevCondLst><p:cond evt="onPrev" delay="0"><p:tgtEl><p:sldTgt/></p:tgtEl></p:cond></p:prevCondLst><p:nextCondLst><p:cond evt="onNext" delay="0"><p:tgtEl><p:sldTgt/></p:tgtEl></p:cond></p:nextCondLst></p:seq></p:childTnLst></p:cTn></p:par></p:tnLst>{bld}</p:timing>"#
    )
}

fn gecis_xml(g: Option<&Gecis>, otomatik: Option<u32>) -> String {
    let adv = otomatik.map_or(String::new(), |ms| format!(r#" advTm="{ms}""#));
    let Some(g) = g else {
        return format!("<p:transition{adv}/>");
    };
    let spd = if g.sure <= 500 {
        "fast"
    } else if g.sure <= 900 {
        "med"
    } else {
        "slow"
    };
    let ic = match g.tur {
        GecisTur::Solma => "<p:fade/>",
        GecisTur::Itme => r#"<p:push dir="l"/>"#,
        GecisTur::Ortme => r#"<p:cover dir="l"/>"#,
        GecisTur::Silme => r#"<p:wipe dir="r"/>"#,
        GecisTur::Bolme => r#"<p:split orient="vert" dir="out"/>"#,
    };
    format!(
        r#"<mc:AlternateContent xmlns:mc="http://schemas.openxmlformats.org/markup-compatibility/2006"><mc:Choice xmlns:p14="http://schemas.microsoft.com/office/powerpoint/2010/main" Requires="p14"><p:transition spd="{spd}" p14:dur="{}"{adv}>{ic}</p:transition></mc:Choice><mc:Fallback><p:transition spd="{spd}"{adv}>{ic}</p:transition></mc:Fallback></mc:AlternateContent>"#,
        g.sure
    )
}

fn kenar_xml(k: Option<(u32, i64)>) -> String {
    ["lnL", "lnR", "lnT", "lnB"]
        .iter()
        .map(|ad| match k {
            Some((r, w)) => format!(r#"<a:{ad} w="{w}" cap="flat" cmpd="sng" algn="ctr"><a:solidFill><a:srgbClr val="{r:06X}"/></a:solidFill><a:prstDash val="solid"/></a:{ad}>"#),
            None => format!(r#"<a:{ad} w="12700"><a:noFill/></a:{ad}>"#),
        })
        .collect()
}

/// Slayt belgesi, ilişkileri ve slayttaki grafikler.
/// Bir parçanın (slayt ya da asıl slayt) nesnelerini yazar; ilişkileri toplar.
struct ParcaYazici<'a> {
    medya: &'a mut Medya,
    grafikler: &'a mut Vec<Rc<Grafik>>,
    kayip: &'a mut Vec<String>,
    rels: Vec<Iliski>,
    /// İlk boş ilişki numarası (rId1 yerleşim; asıl slaytta rId2 tema da).
    rid_bas: usize,
    sayac: u32,
    icerik_sayac: u32,
}

impl ParcaYazici<'_> {
    fn rid(&mut self, tur: String, hedef: String) -> String {
        if let Some((id, _, _)) = self.rels.iter().find(|(_, t, h)| *h == hedef && *t == tur) {
            return id.clone();
        }
        let id = format!("rId{}", self.rels.len() + self.rid_bas);
        self.rels.push((id.clone(), tur, hedef));
        id
    }

    fn resim_rid(&mut self, r: &Rc<Resim>) -> String {
        let yol = self.medya.ekle(r);
        self.rid(format!("{R_BELGE}/image"), format!("../media/{}", yol.rsplit('/').next().unwrap_or("")))
    }

    fn yeni_kimlik(&mut self) -> u32 {
        self.sayac += 1;
        self.sayac
    }

    fn kopru_xml(&mut self, k: &Kopru) -> String {
        match k {
            Kopru::Adres(a) => {
                let id = self.rid(format!("{R_BELGE}/hyperlink"), a.to_string());
                format!(r#"<a:hlinkClick r:id="{id}"/>"#)
            }
            Kopru::Slayt(i) => {
                let id = self.rid(format!("{R_BELGE}/slide"), format!("slide{}.xml", i + 1));
                format!(r#"<a:hlinkClick r:id="{id}" action="ppaction://hlinksldjump"/>"#)
            }
            Kopru::Ilk => r#"<a:hlinkClick r:id="" action="ppaction://hlinkshowjump?jump=firstslide"/>"#.into(),
            Kopru::Son => r#"<a:hlinkClick r:id="" action="ppaction://hlinkshowjump?jump=lastslide"/>"#.into(),
            Kopru::Onceki => r#"<a:hlinkClick r:id="" action="ppaction://hlinkshowjump?jump=previousslide"/>"#.into(),
            Kopru::Sonraki => r#"<a:hlinkClick r:id="" action="ppaction://hlinkshowjump?jump=nextslide"/>"#.into(),
        }
    }

    /// `p:cNvPr` (nesnenin bağlantısıyla).
    fn cnvpr(&mut self, id: u32, ad: &str, n: &Nesne) -> String {
        match &n.kopru {
            Some(k) => {
                let h = self.kopru_xml(k);
                format!(r#"<p:cNvPr id="{id}" name="{ad} {id}">{h}</p:cNvPr>"#)
            }
            None => format!(r#"<p:cNvPr id="{id}" name="{ad} {id}"/>"#),
        }
    }

    fn yazi(&mut self, y: &Yazi, etiket: &str, olcek: bool) -> String {
        let mut kp = |k: &Kopru| self.kopru_xml(k);
        yazi_xml(y, etiket, olcek, &mut kp)
    }

    /// Nesneyi yazar; yazılan kimlik (yazılamadıysa 0).
    fn nesne(&mut self, n: &Nesne, s: &mut String) -> u32 {
        let id = self.yeni_kimlik();
        match &n.tur {
            Tur::Sekil(_) | Tur::Ozel(_) => {
                let (ad, ph) = match n.yer {
                    Some(YerTutucu::Baslik) => (tr("Başlık"), r#"<p:ph type="title"/>"#.to_string()),
                    Some(YerTutucu::AltBaslik) => (tr("Alt başlık"), r#"<p:ph type="subTitle" idx="1"/>"#.to_string()),
                    Some(YerTutucu::Icerik) => {
                        self.icerik_sayac += 1;
                        (tr("İçerik"), format!(r#"<p:ph idx="{}"/>"#, self.icerik_sayac))
                    }
                    None => (tr("Şekil"), String::new()),
                };
                let txbox = n.yer.is_none() && n.dolgu.is_none() && n.cizgi.is_none() && n.yazi.is_some() && matches!(&n.tur, Tur::Sekil(p) if &**p == "rect");
                let cnv = self.cnvpr(id, ad, n);
                s.push_str(&format!(r#"<p:sp><p:nvSpPr>{cnv}<p:cNvSpPr{}/><p:nvPr>{ph}</p:nvPr></p:nvSpPr><p:spPr>"#, if txbox { r#" txBox="1""# } else { "" }));
                s.push_str(&xfrm_xml(n, "a:xfrm"));
                match &n.tur {
                    Tur::Sekil(p) => s.push_str(&format!(r#"<a:prstGeom prst="{}"><a:avLst/></a:prstGeom>"#, kac(p))),
                    Tur::Ozel(y) => s.push_str(&ozel_xml(y)),
                    _ => {}
                }
                s.push_str(&n.dolgu.map_or("<a:noFill/>".to_string(), renk_xml));
                s.push_str(&cizgi_xml(n.cizgi));
                s.push_str("</p:spPr>");
                let y = n.yazi.clone().unwrap_or_default();
                let tx = self.yazi(&y, "p:txBody", true);
                s.push_str(&tx);
                s.push_str("</p:sp>");
            }
            Tur::Cizgi => {
                let cnv = self.cnvpr(id, tr("Çizgi"), n);
                s.push_str(&format!(r#"<p:cxnSp><p:nvCxnSpPr>{cnv}<p:cNvCxnSpPr/><p:nvPr/></p:nvCxnSpPr><p:spPr>"#));
                s.push_str(&xfrm_xml(n, "a:xfrm"));
                s.push_str(r#"<a:prstGeom prst="line"><a:avLst/></a:prstGeom>"#);
                s.push_str(&cizgi_xml(Some(n.cizgi.unwrap_or((0, 12_700)))));
                s.push_str("</p:spPr></p:cxnSp>");
            }
            Tur::Resim(r, kirp) => {
                let rid = self.resim_rid(r);
                let cnv = self.cnvpr(id, tr("Resim"), n);
                s.push_str(&format!(r#"<p:pic><p:nvPicPr>{cnv}<p:cNvPicPr><a:picLocks noChangeAspect="1"/></p:cNvPicPr><p:nvPr/></p:nvPicPr><p:blipFill><a:blip r:embed="{rid}"/>"#));
                let k = |v: f64| (v * 100_000.0).round() as i64;
                if kirp.iter().any(|v| *v != 0.0) {
                    s.push_str(&format!(r#"<a:srcRect l="{}" t="{}" r="{}" b="{}"/>"#, k(kirp[0]), k(kirp[1]), k(kirp[2]), k(kirp[3])));
                }
                s.push_str("<a:stretch><a:fillRect/></a:stretch></p:blipFill><p:spPr>");
                s.push_str(&xfrm_xml(n, "a:xfrm"));
                s.push_str(r#"<a:prstGeom prst="rect"><a:avLst/></a:prstGeom>"#);
                if n.cizgi.is_some() {
                    s.push_str(&cizgi_xml(n.cizgi));
                }
                s.push_str("</p:spPr></p:pic>");
            }
            Tur::Tablo(t) => {
                s.push_str(&format!(r#"<p:graphicFrame><p:nvGraphicFramePr><p:cNvPr id="{id}" name="Tablo {id}"/><p:cNvGraphicFramePr><a:graphicFrameLocks noGrp="1"/></p:cNvGraphicFramePr><p:nvPr/></p:nvGraphicFramePr>"#));
                s.push_str(&xfrm_xml(&Nesne { don: 0.0, yatay_cevir: false, dikey_cevir: false, ..n.clone() }, "p:xfrm"));
                s.push_str(r#"<a:graphic><a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/table"><a:tbl><a:tblPr><a:tableStyleId>{2D5ABB26-0587-4C30-8999-92F81FD0307C}</a:tableStyleId></a:tblPr><a:tblGrid>"#);
                for w in &t.sutunlar {
                    s.push_str(&format!(r#"<a:gridCol w="{w}"/>"#));
                }
                s.push_str("</a:tblGrid>");
                for (ri, (h, hucreler)) in t.satirlar.iter().enumerate() {
                    s.push_str(&format!(r#"<a:tr h="{h}">"#));
                    for i in 0..t.sutunlar.len() {
                        let hc = hucreler.get(i).cloned().unwrap_or_default();
                        let mut oz = String::new();
                        if let Some((rs, cs)) = hc.birlesik {
                            if rs > 1 {
                                oz.push_str(&format!(r#" rowSpan="{rs}""#));
                            }
                            if cs > 1 {
                                oz.push_str(&format!(r#" gridSpan="{cs}""#));
                            }
                        }
                        if hc.ortulu {
                            let (kr, kc) = t.koken(ri, i);
                            if kc < i {
                                oz.push_str(r#" hMerge="1""#);
                            }
                            if kr < ri {
                                oz.push_str(r#" vMerge="1""#);
                            }
                        }
                        s.push_str(&format!("<a:tc{oz}>"));
                        let tx = self.yazi(&hc.yazi, "a:txBody", false);
                        s.push_str(&tx);
                        s.push_str(&format!("<a:tcPr>{}{}</a:tcPr></a:tc>", kenar_xml(t.kenar), hc.dolgu.map_or("<a:noFill/>".to_string(), renk_xml)));
                    }
                    s.push_str("</a:tr>");
                }
                s.push_str("</a:tbl></a:graphicData></a:graphic></p:graphicFrame>");
            }
            Tur::Grafik(gr) => {
                self.grafikler.push(gr.clone());
                let no = self.grafikler.len();
                let rid = self.rid(format!("{R_BELGE}/chart"), format!("../charts/chart{no}.xml"));
                s.push_str(&format!(r#"<p:graphicFrame><p:nvGraphicFramePr><p:cNvPr id="{id}" name="Grafik {id}"/><p:cNvGraphicFramePr/><p:nvPr/></p:nvGraphicFramePr>"#));
                s.push_str(&xfrm_xml(&Nesne { don: 0.0, yatay_cevir: false, dikey_cevir: false, ..n.clone() }, "p:xfrm"));
                s.push_str(&format!(r#"<a:graphic><a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/chart"><c:chart xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart" r:id="{rid}"/></a:graphicData></a:graphic></p:graphicFrame>"#));
            }
            Tur::Grup(g) => {
                let cnv = self.cnvpr(id, tr("Grup"), n);
                let (cx, cy, cw, ch) = g.ic;
                let mut x = xfrm_xml(n, "a:xfrm");
                x = x.replace("</a:xfrm>", &format!(r#"<a:chOff x="{cx}" y="{cy}"/><a:chExt cx="{cw}" cy="{ch}"/></a:xfrm>"#));
                s.push_str(&format!(r#"<p:grpSp><p:nvGrpSpPr>{cnv}<p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr>{x}</p:grpSpPr>"#));
                for c in &g.cocuklar {
                    self.nesne(c, s);
                }
                s.push_str("</p:grpSp>");
            }
            Tur::Medya(m) => {
                let dosya = self.medya.ortam_ekle(m);
                let ad = dosya.rsplit('/').next().unwrap_or("").to_string();
                let tur = if m.video { "video" } else { "audio" };
                let baglanti = self.rid(format!("{R_BELGE}/{tur}"), format!("../media/{ad}"));
                let gomulu = self.rid("http://schemas.microsoft.com/office/2007/relationships/media".into(), format!("../media/{ad}"));
                let poster = m.poster.clone().unwrap_or_else(|| poster_resmi(m));
                let rid = self.resim_rid(&poster);
                let etiket = if m.video { "a:videoFile" } else { "a:audioFile" };
                s.push_str(&format!(
                    r#"<p:pic><p:nvPicPr><p:cNvPr id="{id}" name="{} {id}"><a:hlinkClick r:id="" action="ppaction://media"/></p:cNvPr><p:cNvPicPr><a:picLocks noChangeAspect="1"/></p:cNvPicPr><p:nvPr><{etiket} r:link="{baglanti}"/><p:extLst><p:ext uri="{{DAA4B4D4-6D71-4841-9C94-3DA1E494CCC2}}"><p14:media xmlns:p14="http://schemas.microsoft.com/office/powerpoint/2010/main" r:embed="{gomulu}"/></p:ext></p:extLst></p:nvPr></p:nvPicPr><p:blipFill><a:blip r:embed="{rid}"/><a:stretch><a:fillRect/></a:stretch></p:blipFill><p:spPr>"#,
                    if m.video { tr("Video") } else { tr("Ses") }
                ));
                s.push_str(&xfrm_xml(n, "a:xfrm"));
                s.push_str(r#"<a:prstGeom prst="rect"><a:avLst/></a:prstGeom></p:spPr></p:pic>"#);
            }
            Tur::Denklem(d) => {
                let rpr = format!(r#"<a:rPr lang="tr-TR" sz="{}" i="1">{}<a:latin typeface="Cambria Math"/></a:rPr>"#, d.punto.clamp(100, 400_000), renk_xml(d.renk));
                let omml = crate::denklem::omml_yaz(&d.metin).replace("<m:r>", &format!("<m:r>{rpr}"));
                let resim = denklem_resmi(d);
                let rid = self.resim_rid(&resim);
                let xf = xfrm_xml(n, "a:xfrm");
                s.push_str(&format!(
                    r#"<mc:AlternateContent xmlns:mc="http://schemas.openxmlformats.org/markup-compatibility/2006"><mc:Choice xmlns:a14="http://schemas.microsoft.com/office/drawing/2010/main" Requires="a14"><p:sp><p:nvSpPr><p:cNvPr id="{id}" name="Denklem {id}"/><p:cNvSpPr txBox="1"/><p:nvPr/></p:nvSpPr><p:spPr>{xf}<a:prstGeom prst="rect"><a:avLst/></a:prstGeom><a:noFill/></p:spPr><p:txBody><a:bodyPr wrap="none" lIns="0" tIns="0" rIns="0" bIns="0" anchor="ctr"><a:noAutofit/></a:bodyPr><a:lstStyle/><a:p><a:pPr algn="ctr"/><a14:m><m:oMathPara xmlns:m="{}"><m:oMathParaPr><m:jc m:val="centerGroup"/></m:oMathParaPr><m:oMath>{omml}</m:oMath></m:oMathPara></a14:m><a:endParaRPr lang="tr-TR" sz="{}"/></a:p></p:txBody></p:sp></mc:Choice><mc:Fallback><p:sp><p:nvSpPr><p:cNvPr id="{id}" name="Denklem {id}"/><p:cNvSpPr txBox="1"/><p:nvPr/></p:nvSpPr><p:spPr>{xf}<a:prstGeom prst="rect"><a:avLst/></a:prstGeom><a:blipFill><a:blip r:embed="{rid}"/><a:stretch><a:fillRect/></a:stretch></a:blipFill></p:spPr><p:txBody><a:bodyPr/><a:lstStyle/><a:p><a:endParaRPr lang="tr-TR"/></a:p></p:txBody></p:sp></mc:Fallback></mc:AlternateContent>"#,
                    crate::denklem::M_NS,
                    d.punto.clamp(100, 400_000)
                ));
            }
            Tur::Bilinmeyen(ad) => {
                self.kayip.push(ad.split(" —").next().unwrap_or(ad).to_lowercase());
                self.sayac -= 1;
                return 0;
            }
        }
        id
    }
}

/// Denklemin PNG resmi (PowerPoint'in ve LibreOffice'in yedek görünümü).
pub fn denklem_png(d: &Denklem) -> Rc<Resim> {
    denklem_resmi(d)
}

fn denklem_resmi(d: &Denklem) -> Rc<Resim> {
    let t = super::ciz::denklem_tuvali(&d.metin, d.punto as f64 / 100.0 * 2.0, d.renk).t;
    png_resim(&t)
}

/// Medyanın posteri yoksa düz zemin üstüne oynat düğmesi.
pub fn poster_resmi(m: &super::model::Medya) -> Rc<Resim> {
    let mut n = Nesne::yeni(Tur::Medya(Rc::new(super::model::Medya { bayt: Rc::from(Vec::new()), uzanti: m.uzanti.clone(), video: m.video, poster: None, oto: false, dongu: false })), 0, 0, 320, 180);
    n.cizgi = None;
    png_resim(&super::ciz::nesneler_tuvali(&[n], 320, 180, 1.0))
}

pub fn png_resim(t: &super::ciz::Tuval) -> Rc<Resim> {
    let mut rgba = t.veri.clone();
    for p in rgba.as_chunks_mut::<4>().0 {
        let a = p[3] as u32;
        if a > 0 && a < 255 {
            for c in &mut p[..3] {
                *c = ((*c as u32 * 255) / a).min(255) as u8;
            }
        }
    }
    let mut v = Vec::new();
    if let Some(img) = image::RgbaImage::from_raw(t.en.max(1), t.boy.max(1), rgba) {
        let _ = img.write_to(&mut std::io::Cursor::new(&mut v), image::ImageFormat::Png);
    }
    Resim::yeni(v).unwrap_or_else(|| Rc::new(Resim { bayt: Vec::new(), uzanti: "png".into() }))
}

/// Alt bilgi yer tutucuları (tarih, alt bilgi, slayt no).
fn altbilgi_xml(s: &Sunum, i: usize, sayac: &mut u32) -> String {
    let metinler = super::ciz::altbilgi_metinleri(s, i);
    let kutular = super::ciz::altbilgi_kutulari(s.en, s.boy);
    let renk = super::ciz::altbilgi_rengi(&s.slaytlar[i]);
    let rpr = format!(r#"<a:rPr lang="tr-TR" sz="1200">{}</a:rPr>"#, renk_xml(renk));
    let mut x = String::new();
    for (j, m) in metinler.iter().enumerate() {
        let Some(m) = m else { continue };
        *sayac += 1;
        let id = *sayac;
        let (bx, by, bw, bh) = kutular[j];
        let (ad, ph, algn) = [(tr("Tarih"), r#"<p:ph type="dt" sz="half" idx="10"/>"#, "l"), (tr("Alt bilgi"), r#"<p:ph type="ftr" sz="quarter" idx="11"/>"#, "ctr"), (tr("Slayt numarası"), r#"<p:ph type="sldNum" sz="quarter" idx="12"/>"#, "r")][j];
        let govde = match j {
            0 if s.altbilgi.tarih_metni.trim().is_empty() => format!(r#"<a:fld id="{{B6F15528-21DE-4FAA-801E-634DDDAF4B2B}}" type="datetime1">{rpr}<a:t>{}</a:t></a:fld>"#, kac(m)),
            2 => format!(r#"<a:fld id="{{B6F15528-21DE-4FAA-801E-634DDDAF4B2C}}" type="slidenum">{rpr}<a:t>{}</a:t></a:fld>"#, kac(m)),
            _ => format!("<a:r>{rpr}<a:t>{}</a:t></a:r>", kac(m)),
        };
        x.push_str(&format!(
            r#"<p:sp><p:nvSpPr><p:cNvPr id="{id}" name="{ad} {id}"/><p:cNvSpPr><a:spLocks noGrp="1"/></p:cNvSpPr><p:nvPr>{ph}</p:nvPr></p:nvSpPr><p:spPr><a:xfrm><a:off x="{bx}" y="{by}"/><a:ext cx="{bw}" cy="{bh}"/></a:xfrm></p:spPr><p:txBody><a:bodyPr anchor="ctr"/><a:lstStyle/><a:p><a:pPr algn="{algn}"/>{govde}</a:p></p:txBody></p:sp>"#
        ));
    }
    x
}

fn slayt_xml(sun: &Sunum, si: usize, medya: &mut Medya, grafikler: &mut Vec<Rc<Grafik>>, notlar: Option<usize>, kayip: &mut Vec<String>) -> (String, Vec<Iliski>) {
    let sl = &sun.slaytlar[si];
    let mut py = ParcaYazici { medya, grafikler, kayip, rels: Vec::new(), rid_bas: 2, sayac: 1, icerik_sayac: 0 };
    let mut s = format!("{XML_BAS}<p:sld {NS}{}{}><p:cSld>", if sl.gizli { r#" show="0""# } else { "" }, if sl.asil_gizle { r#" showMasterSp="0""# } else { "" });
    s.push_str(&arka_xml(&sl.arka, &mut py));
    s.push_str(r#"<p:spTree><p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="0" cy="0"/><a:chOff x="0" y="0"/><a:chExt cx="0" cy="0"/></a:xfrm></p:grpSpPr>"#);
    let mut kimlikler = Vec::new();
    for n in &sl.nesneler {
        kimlikler.push(py.nesne(n, &mut s));
    }
    s.push_str(&altbilgi_xml(sun, si, &mut py.sayac));
    s.push_str("</p:spTree></p:cSld><p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr>");
    if sl.gecis.is_some() || sl.otomatik.is_some() {
        s.push_str(&gecis_xml(sl.gecis.as_ref(), sl.otomatik));
    }
    s.push_str(&zamanlama_xml(sl, &kimlikler));
    s.push_str("</p:sld>");
    let mut rels = py.rels;
    if let Some(k) = notlar {
        rels.push((format!("rId{}", rels.len() + 2), format!("{R_BELGE}/notesSlide"), format!("../notesSlides/notesSlide{k}.xml")));
    }
    (s, rels)
}

fn arka_xml(a: &Arka, py: &mut ParcaYazici) -> String {
    match a {
        Arka::Renk(r) => format!("<p:bg><p:bgPr>{}<a:effectLst/></p:bgPr></p:bg>", renk_xml(*r)),
        Arka::Resim(r) => {
            let id = py.resim_rid(r);
            format!(r#"<p:bg><p:bgPr><a:blipFill dpi="0" rotWithShape="1"><a:blip r:embed="{id}"/><a:srcRect/><a:stretch><a:fillRect/></a:stretch></a:blipFill><a:effectLst/></p:bgPr></p:bg>"#)
        }
    }
}

fn not_paragraflari(metin: &str) -> String {
    metin.split('\n').map(|s| if s.is_empty() { r#"<a:p><a:endParaRPr lang="tr-TR"/></a:p>"#.to_string() } else { format!(r#"<a:p><a:r><a:rPr lang="tr-TR"/><a:t>{}</a:t></a:r></a:p>"#, kac(s)) }).collect()
}

const AGAC_BAS: &str = r#"<p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="0" cy="0"/><a:chOff x="0" y="0"/><a:chExt cx="0" cy="0"/></a:xfrm></p:grpSpPr>"#;

fn notlar_xml(metin: &str) -> String {
    format!(
        r#"{XML_BAS}<p:notes {NS}><p:cSld><p:spTree>{AGAC_BAS}<p:sp><p:nvSpPr><p:cNvPr id="2" name="Slayt Resmi"/><p:cNvSpPr><a:spLocks noGrp="1" noRot="1" noChangeAspect="1"/></p:cNvSpPr><p:nvPr><p:ph type="sldImg"/></p:nvPr></p:nvSpPr><p:spPr/></p:sp><p:sp><p:nvSpPr><p:cNvPr id="3" name="Notlar"/><p:cNvSpPr><a:spLocks noGrp="1"/></p:cNvSpPr><p:nvPr><p:ph type="body" idx="1"/></p:nvPr></p:nvSpPr><p:spPr/><p:txBody><a:bodyPr/><a:lstStyle/>{}</p:txBody></p:sp></p:spTree></p:cSld><p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr></p:notes>"#,
        not_paragraflari(metin)
    )
}

fn not_ana_xml() -> String {
    format!(
        r#"{XML_BAS}<p:notesMaster {NS}><p:cSld><p:bg><p:bgRef idx="1001"><a:schemeClr val="bg1"/></p:bgRef></p:bg><p:spTree>{AGAC_BAS}<p:sp><p:nvSpPr><p:cNvPr id="2" name="Slayt Resmi"/><p:cNvSpPr><a:spLocks noGrp="1" noRot="1" noChangeAspect="1"/></p:cNvSpPr><p:nvPr><p:ph type="sldImg" idx="2"/></p:nvPr></p:nvSpPr><p:spPr><a:xfrm><a:off x="685800" y="1143000"/><a:ext cx="5486400" cy="3086100"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom><a:noFill/><a:ln w="12700"><a:solidFill><a:prstClr val="black"/></a:solidFill></a:ln></p:spPr></p:sp><p:sp><p:nvSpPr><p:cNvPr id="3" name="Notlar"/><p:cNvSpPr><a:spLocks noGrp="1"/></p:cNvSpPr><p:nvPr><p:ph type="body" sz="quarter" idx="3"/></p:nvPr></p:nvSpPr><p:spPr><a:xfrm><a:off x="685800" y="4400550"/><a:ext cx="5486400" cy="3600450"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></p:spPr><p:txBody><a:bodyPr vert="horz" lIns="91440" tIns="45720" rIns="91440" bIns="45720" rtlCol="0"/><a:lstStyle/><a:p><a:endParaRPr lang="tr-TR"/></a:p></p:txBody></p:sp></p:spTree></p:cSld><p:clrMap bg1="lt1" tx1="dk1" bg2="lt2" tx2="dk2" accent1="accent1" accent2="accent2" accent3="accent3" accent4="accent4" accent5="accent5" accent6="accent6" hlink="hlink" folHlink="folHlink"/><p:notesStyle><a:lvl1pPr marL="0" algn="l" defTabSz="914400" rtl="0" eaLnBrk="1" latinLnBrk="0" hangingPunct="1"><a:defRPr sz="1200" kern="1200"><a:solidFill><a:schemeClr val="tx1"/></a:solidFill><a:latin typeface="+mn-lt"/><a:ea typeface="+mn-ea"/><a:cs typeface="+mn-cs"/></a:defRPr></a:lvl1pPr></p:notesStyle></p:notesMaster>"#
    )
}

fn rels_xml(iliskiler: &[(&str, &str, String)]) -> String {
    let mut s = format!(r#"{XML_BAS}<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">"#);
    for (id, tur, hedef) in iliskiler {
        let dis = if tur.ends_with("/hyperlink") { r#" TargetMode="External""# } else { "" };
        s.push_str(&format!(r#"<Relationship Id="{id}" Type="{tur}" Target="{}"{dis}/>"#, kac(hedef)));
    }
    s.push_str("</Relationships>");
    s
}

const R_BELGE: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";

fn tema_xml() -> String {
    let renk = |ad: &str, v: &str| format!(r#"<a:{ad}><a:srgbClr val="{v}"/></a:{ad}>"#);
    let dolgu3 = r#"<a:solidFill><a:schemeClr val="phClr"/></a:solidFill>"#.repeat(3);
    let cizgi = |w: u32| format!(r#"<a:ln w="{w}" cap="flat" cmpd="sng" algn="ctr"><a:solidFill><a:schemeClr val="phClr"/></a:solidFill><a:prstDash val="solid"/><a:miter lim="800000"/></a:ln>"#);
    format!(
        r#"{XML_BAS}<a:theme xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" name="Yazıt"><a:themeElements><a:clrScheme name="Yazıt">{}{}{}{}{}{}{}{}{}{}{}{}</a:clrScheme><a:fontScheme name="Yazıt"><a:majorFont><a:latin typeface="Calibri Light"/><a:ea typeface=""/><a:cs typeface=""/></a:majorFont><a:minorFont><a:latin typeface="Calibri"/><a:ea typeface=""/><a:cs typeface=""/></a:minorFont></a:fontScheme><a:fmtScheme name="Yazıt"><a:fillStyleLst>{dolgu3}</a:fillStyleLst><a:lnStyleLst>{}{}{}</a:lnStyleLst><a:effectStyleLst><a:effectStyle><a:effectLst/></a:effectStyle><a:effectStyle><a:effectLst/></a:effectStyle><a:effectStyle><a:effectLst/></a:effectStyle></a:effectStyleLst><a:bgFillStyleLst>{dolgu3}</a:bgFillStyleLst></a:fmtScheme></a:themeElements><a:objectDefaults/><a:extraClrSchemeLst/></a:theme>"#,
        renk("dk1", "000000"),
        renk("lt1", "FFFFFF"),
        renk("dk2", "44546A"),
        renk("lt2", "E7E6E6"),
        renk("accent1", "4472C4"),
        renk("accent2", "ED7D31"),
        renk("accent3", "A5A5A5"),
        renk("accent4", "FFC000"),
        renk("accent5", "5B9BD5"),
        renk("accent6", "70AD47"),
        renk("hlink", "0563C1"),
        renk("folHlink", "954F72"),
        cizgi(6350),
        cizgi(12700),
        cizgi(19050),
    )
}

fn yer_tutucu_sp(id: u32, ad: &str, ph: &str, x: i64, y: i64, w: i64, h: i64) -> String {
    format!(
        r#"<p:sp><p:nvSpPr><p:cNvPr id="{id}" name="{ad}"/><p:cNvSpPr><a:spLocks noGrp="1"/></p:cNvSpPr><p:nvPr>{ph}</p:nvPr></p:nvSpPr><p:spPr><a:xfrm><a:off x="{x}" y="{y}"/><a:ext cx="{w}" cy="{h}"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></p:spPr><p:txBody><a:bodyPr/><a:lstStyle/><a:p><a:endParaRPr lang="tr-TR"/></a:p></p:txBody></p:sp>"#
    )
}

/// Yazar; dönüş değeri kaydedilemeyen nesnelerin listesi.
pub fn yaz<W: Write + Seek>(sun: &Sunum, w: W) -> Result<Vec<String>, String> {
    let mut z = zip::ZipWriter::new(w);
    let sec = zip::write::FileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    let koy = |z: &mut zip::ZipWriter<W>, ad: &str, veri: &[u8]| -> Result<(), String> {
        z.start_file(ad, sec).map_err(|e| e.to_string())?;
        z.write_all(veri).map_err(|e| e.to_string())
    };
    let mut medya = Medya { liste: Vec::new(), ortam: Vec::new() };
    let mut kayip = Vec::new();
    let n = sun.slaytlar.len();
    let mut slaytlar = Vec::new();
    let mut grafikler: Vec<Rc<Grafik>> = Vec::new();
    // Notlu slaytlar: (slayt sırası, not dosyası no).
    let mut notlu: Vec<(usize, usize)> = Vec::new();
    for (i, sl) in sun.slaytlar.iter().enumerate() {
        let not_no = (!sl.notlar.trim().is_empty()).then(|| {
            notlu.push((i, notlu.len() + 1));
            notlu.len()
        });
        slaytlar.push(slayt_xml(sun, i, &mut medya, &mut grafikler, not_no, &mut kayip));
    }
    // Asıl slayt: arka plan, yer tutucular, süsler ve alt bilgi yer tutucuları.
    let (w, h) = (sun.en, sun.boy);
    let mut asil_py = ParcaYazici { medya: &mut medya, grafikler: &mut grafikler, kayip: &mut kayip, rels: Vec::new(), rid_bas: 3, sayac: 1, icerik_sayac: 0 };
    let asil_arka = arka_xml(&sun.asil.arka, &mut asil_py);
    let yer_kutusu = |yer: YerTutucu, v: (i64, i64, i64, i64)| sun.asil_yeri(yer).map_or(v, |n| (n.x, n.y, n.en, n.boy));
    let (bx, by, bw, bh) = yer_kutusu(YerTutucu::Baslik, (w / 16, h / 20, w * 7 / 8, h * 18 / 100));
    let (ix, iy, iw, ih) = yer_kutusu(YerTutucu::Icerik, (w / 16, h * 27 / 100, w * 7 / 8, h * 63 / 100));
    let mut yerler = format!("{}{}", yer_tutucu_sp(2, tr("Başlık"), r#"<p:ph type="title"/>"#, bx, by, bw, bh), yer_tutucu_sp(3, tr("İçerik"), r#"<p:ph type="body" idx="1"/>"#, ix, iy, iw, ih));
    let ak = super::ciz::altbilgi_kutulari(w, h);
    for (j, (ad, ph)) in [(tr("Tarih"), r#"<p:ph type="dt" sz="half" idx="10"/>"#), (tr("Alt bilgi"), r#"<p:ph type="ftr" sz="quarter" idx="11"/>"#), (tr("Slayt numarası"), r#"<p:ph type="sldNum" sz="quarter" idx="12"/>"#)].iter().enumerate() {
        yerler.push_str(&yer_tutucu_sp(4 + j as u32, ad, ph, ak[j].0, ak[j].1, ak[j].2, ak[j].3));
    }
    asil_py.sayac = 10;
    let mut susler = String::new();
    for n in sun.asil.nesneler.iter().filter(|n| n.yer.is_none()) {
        asil_py.nesne(n, &mut susler);
    }
    let asil_rels = std::mem::take(&mut asil_py.rels);
    let stil = |yer: YerTutucu, varsayilan: u32| -> String {
        let b = sun.asil_yeri(yer).and_then(|n| n.yazi.as_ref()).map(|y| y.paragraflar[0].bicim().clone());
        match b {
            Some(b) => {
                let mut x = format!(r#"<a:defRPr sz="{}" kern="1200"{}{}>{}"#, b.punto, if b.kalin { r#" b="1""# } else { "" }, if b.italik { r#" i="1""# } else { "" }, renk_xml(b.renk));
                if let Some(f) = &b.yazi_tipi {
                    x.push_str(&format!(r#"<a:latin typeface="{}"/>"#, kac(f)));
                }
                x.push_str("</a:defRPr>");
                x
            }
            None => format!(r#"<a:defRPr sz="{varsayilan}" kern="1200"><a:solidFill><a:schemeClr val="tx1"/></a:solidFill></a:defRPr>"#),
        }
    };
    let (baslik_stili, govde_stili) = (stil(YerTutucu::Baslik, 4400), stil(YerTutucu::Icerik, 2800));
    // [Content_Types].xml
    let mut ct = format!(
        r#"{XML_BAS}<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Default Extension="png" ContentType="image/png"/><Default Extension="jpeg" ContentType="image/jpeg"/><Default Extension="gif" ContentType="image/gif"/><Default Extension="bmp" ContentType="image/bmp"/>{}<Override PartName="/ppt/presentation.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.presentation.main+xml"/><Override PartName="/ppt/slideMasters/slideMaster1.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.slideMaster+xml"/><Override PartName="/ppt/slideLayouts/slideLayout1.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.slideLayout+xml"/><Override PartName="/ppt/theme/theme1.xml" ContentType="application/vnd.openxmlformats-officedocument.theme+xml"/><Override PartName="/ppt/presProps.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.presProps+xml"/><Override PartName="/ppt/viewProps.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.viewProps+xml"/><Override PartName="/ppt/tableStyles.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.tableStyles+xml"/><Override PartName="/docProps/core.xml" ContentType="application/vnd.openxmlformats-package.core-properties+xml"/><Override PartName="/docProps/app.xml" ContentType="application/vnd.openxmlformats-officedocument.extended-properties+xml"/>"#,
        {
            let mut uz: Vec<(String, String)> = medya.ortam.iter().map(|(_, _, m)| (m.uzanti.clone(), m.mime())).collect();
            uz.sort();
            uz.dedup_by(|a, b| a.0 == b.0);
            uz.retain(|(u, _)| !matches!(u.as_str(), "png" | "jpeg" | "gif" | "bmp" | "xml" | "rels"));
            uz.iter().map(|(u, m)| format!(r#"<Default Extension="{u}" ContentType="{m}"/>"#)).collect::<String>()
        }
    );
    for i in 1..=n {
        ct.push_str(&format!(r#"<Override PartName="/ppt/slides/slide{i}.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.slide+xml"/>"#));
    }
    for i in 1..=grafikler.len() {
        ct.push_str(&format!(r#"<Override PartName="/ppt/charts/chart{i}.xml" ContentType="application/vnd.openxmlformats-officedocument.drawingml.chart+xml"/>"#));
    }
    if !grafikler.is_empty() {
        ct.push_str(r#"<Default Extension="xlsx" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet"/>"#);
    }
    if !notlu.is_empty() {
        ct.push_str(r#"<Override PartName="/ppt/notesMasters/notesMaster1.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.notesMaster+xml"/><Override PartName="/ppt/theme/theme2.xml" ContentType="application/vnd.openxmlformats-officedocument.theme+xml"/>"#);
        for (_, k) in &notlu {
            ct.push_str(&format!(r#"<Override PartName="/ppt/notesSlides/notesSlide{k}.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.notesSlide+xml"/>"#));
        }
    }
    ct.push_str("</Types>");
    koy(&mut z, "[Content_Types].xml", ct.as_bytes())?;
    koy(
        &mut z,
        "_rels/.rels",
        rels_xml(&[
            ("rId1", &format!("{R_BELGE}/officeDocument"), "ppt/presentation.xml".into()),
            ("rId2", "http://schemas.openxmlformats.org/package/2006/relationships/metadata/core-properties", "docProps/core.xml".into()),
            ("rId3", &format!("{R_BELGE}/extended-properties"), "docProps/app.xml".into()),
        ])
        .as_bytes(),
    )?;
    let simdi = chrono::Local::now().format("%Y-%m-%dT%H:%M:%SZ");
    koy(
        &mut z,
        "docProps/core.xml",
        format!(r#"{XML_BAS}<cp:coreProperties xmlns:cp="http://schemas.openxmlformats.org/package/2006/metadata/core-properties" xmlns:dc="http://purl.org/dc/elements/1.1/" xmlns:dcterms="http://purl.org/dc/terms/" xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance"><dc:creator>Yazıt</dc:creator><dcterms:created xsi:type="dcterms:W3CDTF">{simdi}</dcterms:created><dcterms:modified xsi:type="dcterms:W3CDTF">{simdi}</dcterms:modified></cp:coreProperties>"#).as_bytes(),
    )?;
    koy(
        &mut z,
        "docProps/app.xml",
        format!(r#"{XML_BAS}<Properties xmlns="http://schemas.openxmlformats.org/officeDocument/2006/extended-properties"><Application>Yazıt</Application><Slides>{n}</Slides><PresentationFormat>Özel</PresentationFormat></Properties>"#).as_bytes(),
    )?;
    // presentation.xml
    let mut p = format!(r#"{XML_BAS}<p:presentation {NS} saveSubsetFonts="1"><p:sldMasterIdLst><p:sldMasterId id="2147483648" r:id="rId1"/></p:sldMasterIdLst>"#);
    if !notlu.is_empty() {
        p.push_str(r#"<p:notesMasterIdLst><p:notesMasterId r:id="rId6"/></p:notesMasterIdLst>"#);
    }
    p.push_str("<p:sldIdLst>");
    for i in 0..n {
        p.push_str(&format!(r#"<p:sldId id="{}" r:id="rId{}"/>"#, 256 + i, 10 + i));
    }
    p.push_str(&format!(
        r#"</p:sldIdLst><p:sldSz cx="{}" cy="{}"/><p:notesSz cx="6858000" cy="9144000"/><p:defaultTextStyle><a:defPPr><a:defRPr lang="tr-TR"/></a:defPPr><a:lvl1pPr marL="0" algn="l" defTabSz="914400"><a:defRPr sz="1800" kern="1200"><a:solidFill><a:schemeClr val="tx1"/></a:solidFill></a:defRPr></a:lvl1pPr></p:defaultTextStyle></p:presentation>"#,
        sun.en, sun.boy
    ));
    koy(&mut z, "ppt/presentation.xml", p.as_bytes())?;
    let mut prels: Vec<(String, String, String)> = vec![
        ("rId1".into(), format!("{R_BELGE}/slideMaster"), "slideMasters/slideMaster1.xml".into()),
        ("rId2".into(), format!("{R_BELGE}/presProps"), "presProps.xml".into()),
        ("rId3".into(), format!("{R_BELGE}/viewProps"), "viewProps.xml".into()),
        ("rId4".into(), format!("{R_BELGE}/theme"), "theme/theme1.xml".into()),
        ("rId5".into(), format!("{R_BELGE}/tableStyles"), "tableStyles.xml".into()),
    ];
    if !notlu.is_empty() {
        prels.push(("rId6".into(), format!("{R_BELGE}/notesMaster"), "notesMasters/notesMaster1.xml".into()));
    }
    for i in 0..n {
        prels.push((format!("rId{}", 10 + i), format!("{R_BELGE}/slide"), format!("slides/slide{}.xml", i + 1)));
    }
    let prels_ref: Vec<(&str, &str, String)> = prels.iter().map(|(a, b, c)| (a.as_str(), b.as_str(), c.clone())).collect();
    koy(&mut z, "ppt/_rels/presentation.xml.rels", rels_xml(&prels_ref).as_bytes())?;
    koy(&mut z, "ppt/presProps.xml", format!("{XML_BAS}<p:presentationPr {NS}/>").as_bytes())?;
    koy(
        &mut z,
        "ppt/viewProps.xml",
        format!(r#"{XML_BAS}<p:viewPr {NS}><p:normalViewPr><p:restoredLeft sz="15620"/><p:restoredTop sz="94660"/></p:normalViewPr><p:gridSpacing cx="72008" cy="72008"/></p:viewPr>"#).as_bytes(),
    )?;
    koy(&mut z, "ppt/tableStyles.xml", format!(r#"{XML_BAS}<a:tblStyleLst xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" def="{{5C22544A-7EE6-4342-B048-85BDC9FD1C3A}}"/>"#).as_bytes())?;
    koy(&mut z, "ppt/theme/theme1.xml", tema_xml().as_bytes())?;
    // Ana slayt ve yerleşim: başlık ve gövde yer tutucuları.
    let agac_bas = r#"<p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="0" cy="0"/><a:chOff x="0" y="0"/><a:chExt cx="0" cy="0"/></a:xfrm></p:grpSpPr>"#;
    koy(
        &mut z,
        "ppt/slideMasters/slideMaster1.xml",
        format!(
            r#"{XML_BAS}<p:sldMaster {NS}><p:cSld>{asil_arka}<p:spTree>{agac_bas}{yerler}{susler}</p:spTree></p:cSld><p:clrMap bg1="lt1" tx1="dk1" bg2="lt2" tx2="dk2" accent1="accent1" accent2="accent2" accent3="accent3" accent4="accent4" accent5="accent5" accent6="accent6" hlink="hlink" folHlink="folHlink"/><p:sldLayoutIdLst><p:sldLayoutId id="2147483649" r:id="rId1"/></p:sldLayoutIdLst><p:txStyles><p:titleStyle><a:lvl1pPr algn="l">{baslik_stili}</a:lvl1pPr></p:titleStyle><p:bodyStyle><a:lvl1pPr marL="228600" indent="-228600"><a:buFont typeface="Arial"/><a:buChar char="•"/>{govde_stili}</a:lvl1pPr></p:bodyStyle><p:otherStyle><a:lvl1pPr><a:defRPr sz="1800" kern="1200"><a:solidFill><a:schemeClr val="tx1"/></a:solidFill></a:defRPr></a:lvl1pPr></p:otherStyle></p:txStyles></p:sldMaster>"#
        )
        .as_bytes(),
    )?;
    koy(
        &mut z,
        "ppt/slideMasters/_rels/slideMaster1.xml.rels",
        {
            let mut r: Vec<(String, String, String)> = vec![("rId1".into(), format!("{R_BELGE}/slideLayout"), "../slideLayouts/slideLayout1.xml".into()), ("rId2".into(), format!("{R_BELGE}/theme"), "../theme/theme1.xml".into())];
            r.extend(asil_rels.iter().cloned());
            let rr: Vec<(&str, &str, String)> = r.iter().map(|(a, b, c)| (a.as_str(), b.as_str(), c.clone())).collect();
            rels_xml(&rr)
        }
        .as_bytes(),
    )?;
    koy(
        &mut z,
        "ppt/slideLayouts/slideLayout1.xml",
        format!(r#"{XML_BAS}<p:sldLayout {NS} type="obj" preserve="1"><p:cSld name="Başlık ve İçerik"><p:spTree>{agac_bas}{yerler}</p:spTree></p:cSld><p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr></p:sldLayout>"#).as_bytes(),
    )?;
    koy(&mut z, "ppt/slideLayouts/_rels/slideLayout1.xml.rels", rels_xml(&[("rId1", &format!("{R_BELGE}/slideMaster"), "../slideMasters/slideMaster1.xml".into())]).as_bytes())?;
    for (i, (xml, rels)) in slaytlar.iter().enumerate() {
        koy(&mut z, &format!("ppt/slides/slide{}.xml", i + 1), xml.as_bytes())?;
        let mut r: Vec<(String, String, String)> = vec![("rId1".into(), format!("{R_BELGE}/slideLayout"), "../slideLayouts/slideLayout1.xml".into())];
        r.extend(rels.iter().cloned());
        let rr: Vec<(&str, &str, String)> = r.iter().map(|(a, b, c)| (a.as_str(), b.as_str(), c.clone())).collect();
        koy(&mut z, &format!("ppt/slides/_rels/slide{}.xml.rels", i + 1), rels_xml(&rr).as_bytes())?;
    }
    for (_, yol, r) in &medya.liste {
        koy(&mut z, yol, &r.bayt)?;
    }
    for (_, yol, m) in &medya.ortam {
        koy(&mut z, yol, &m.bayt)?;
    }
    for (i, g) in grafikler.iter().enumerate() {
        let no = i + 1;
        koy(&mut z, &format!("ppt/charts/chart{no}.xml"), grafik_xml(g, None).as_bytes())?;
        koy(&mut z, &format!("ppt/embeddings/Microsoft_Excel_Worksheet{no}.xlsx"), &grafik_kitabi(g))?;
        koy(
            &mut z,
            &format!("ppt/charts/_rels/chart{no}.xml.rels"),
            rels_xml(&[("rId1", &format!("{R_BELGE}/package"), format!("../embeddings/Microsoft_Excel_Worksheet{no}.xlsx"))]).as_bytes(),
        )?;
    }
    if !notlu.is_empty() {
        koy(&mut z, "ppt/notesMasters/notesMaster1.xml", not_ana_xml().as_bytes())?;
        koy(&mut z, "ppt/notesMasters/_rels/notesMaster1.xml.rels", rels_xml(&[("rId1", &format!("{R_BELGE}/theme"), "../theme/theme2.xml".into())]).as_bytes())?;
        koy(&mut z, "ppt/theme/theme2.xml", tema_xml().as_bytes())?;
        for (si, k) in &notlu {
            koy(&mut z, &format!("ppt/notesSlides/notesSlide{k}.xml"), notlar_xml(&sun.slaytlar[*si].notlar).as_bytes())?;
            koy(
                &mut z,
                &format!("ppt/notesSlides/_rels/notesSlide{k}.xml.rels"),
                rels_xml(&[
                    ("rId1", &format!("{R_BELGE}/notesMaster"), "../notesMasters/notesMaster1.xml".into()),
                    ("rId2", &format!("{R_BELGE}/slide"), format!("../slides/slide{}.xml", si + 1)),
                ])
                .as_bytes(),
            )?;
        }
    }
    z.finish().map_err(|e| e.to_string())?;
    kayip.sort();
    kayip.dedup();
    Ok(kayip)
}

#[cfg(test)]
pub(crate) mod testler {
    use super::*;

    fn ornek() -> Sunum {
        let mut s = Sunum::yeni();
        let t = &mut s.slaytlar[0].nesneler[0];
        t.yazi.as_mut().unwrap().paragraflar[0].dilimler.push(Dilim { metin: "Güneş Sistemi & <Gezegenler>".into(), bicim: Bicim { punto: 4400, kalin: true, renk: 0x1F2937, ..Bicim::default() } });
        let ikinci = s.yeni_slayt(Yerlesim::BaslikVeIcerik, &TEMALAR[1]);
        s.slaytlar.push(ikinci);
        let p = &mut s.slaytlar[1].nesneler[1].yazi.as_mut().unwrap().paragraflar;
        p[0].dilimler.push(Dilim { metin: "Merkür".into(), bicim: Bicim { punto: 2400, ..Bicim::default() } });
        let mut p2 = p[0].clone();
        p2.dilimler[0].metin = "Venüs\nikinci satır".into();
        p2.duzey = 1;
        p.push(p2);
        let mut sekil = Nesne::yeni(Tur::Sekil("star5".into()), 100_000, 200_000, 900_000, 800_000);
        sekil.dolgu = Some(0xFFC000);
        sekil.cizgi = Some((0x7F6000, 25_400));
        sekil.don = 30.0;
        s.slaytlar[1].nesneler.push(sekil);
        let mut c = Nesne::yeni(Tur::Cizgi, 0, 0, 1_000_000, 500_000);
        c.cizgi = Some((0xFF0000, 38_100));
        c.dikey_cevir = true;
        s.slaytlar[1].nesneler.push(c);
        let png = {
            let mut v = Vec::new();
            image::RgbImage::from_pixel(4, 3, image::Rgb([10, 200, 30])).write_to(&mut std::io::Cursor::new(&mut v), image::ImageFormat::Png).unwrap();
            v
        };
        let r = Resim::yeni(png).unwrap();
        s.slaytlar[1].nesneler.push(Nesne::yeni(Tur::Resim(r.clone(), [0.1, 0.0, 0.0, 0.2]), 3_000_000, 3_000_000, 1_200_000, 900_000));
        s.slaytlar[0].arka = Arka::Resim(r);
        let mut tb = Tablo { sutunlar: vec![1_000_000, 2_000_000], satirlar: Vec::new(), kenar: Some((0xFFFFFF, 12_700)) };
        for satir in 0..2 {
            let hucreler = (0..2)
                .map(|k| {
                    let mut y = Yazi::default();
                    y.paragraflar[0].dilimler.push(Dilim { metin: format!("H{satir}{k}"), bicim: Bicim::default() });
                    Hucre { yazi: y, dolgu: (satir == 0).then_some(0x4472C4), ..Hucre::default() }
                })
                .collect();
            tb.satirlar.push((370_840, hucreler));
        }
        assert!(tb.birlestir((1, 0), (1, 1)));
        s.slaytlar[1].nesneler.push(Nesne::yeni(Tur::Tablo(Rc::new(tb)), 500_000, 4_000_000, 3_000_000, 741_680));
        let mut oz = Nesne::yeni(Tur::Ozel("M0 0L1 0L0.5 1Z".into()), 6_000_000, 1_000_000, 1_000_000, 1_000_000);
        oz.dolgu = Some(0x00B050);
        s.slaytlar[1].nesneler.push(oz);
        s.slaytlar[1].nesneler.push(Nesne::yeni(Tur::Grafik(Rc::new(Grafik { baslik: "Notlar & ortalama".into(), ..Grafik::ornek(GrafikTur::Sutun, 0x333333) })), 1_000_000, 1_000_000, 4_000_000, 3_000_000));
        s.slaytlar[1].gizli = true;
        s.slaytlar[1].notlar = "Önce gezegenleri say.\n\nSonra <soru> sor.".into();
        s.slaytlar[1].gecis = Some(Gecis { tur: GecisTur::Itme, sure: 1200 });
        animler_ekle(&mut s.slaytlar[1]);
        s.slaytlar[0].otomatik = Some(4000);
        s
    }

    /// Asıl slayt, alt bilgi, grup, bağlantı, denklem ve medyalı sunu.
    pub(crate) fn yeni_ozellikler() -> Sunum {
        let mut s = Sunum::yeni();
        let ikinci = s.yeni_slayt(Yerlesim::BaslikVeIcerik, &TEMALAR[0]);
        s.slaytlar.push(ikinci);
        s.asil.arka = Arka::Renk(0xEEF2FF);
        for sl in &mut s.slaytlar {
            sl.arka = Arka::Renk(0xEEF2FF);
        }
        let mut serit = Nesne::yeni(Tur::Sekil("rect".into()), 0, 0, s.en, 200_000);
        serit.dolgu = Some(0xFF0000);
        s.asil.nesneler.push(serit);
        s.altbilgi = AltBilgi { tarih: true, tarih_metni: "11.12.2026".into(), altbilgi: true, metin: "Fen Bilimleri".into(), numara: true, baslikta_gizle: true };
        let sl = &mut s.slaytlar[1];
        let mut a = Nesne::yeni(Tur::Sekil("rect".into()), 1_000_000, 2_000_000, 1_000_000, 800_000);
        a.dolgu = Some(0x00FF00);
        let mut b = Nesne::yeni(Tur::Sekil("ellipse".into()), 2_500_000, 2_200_000, 900_000, 900_000);
        b.dolgu = Some(0x0000FF);
        let (gr, (x, y, w, h)) = Grup::kur(vec![a, b]);
        sl.nesneler.push(Nesne::yeni(Tur::Grup(Rc::new(gr)), x, y, w, h));
        let mut dugme = Nesne::yeni(Tur::Sekil("roundRect".into()), 6_000_000, 2_000_000, 1_500_000, 600_000);
        dugme.dolgu = Some(0x333333);
        dugme.kopru = Some(Kopru::Slayt(0));
        sl.nesneler.push(dugme);
        let mut site = Nesne::yeni(Tur::Sekil("rect".into()), 6_000_000, 3_000_000, 1_500_000, 600_000);
        site.dolgu = Some(0x444444);
        site.kopru = Some(Kopru::Adres("https://www.eba.gov.tr/".into()));
        sl.nesneler.push(site);
        let mut son = Nesne::yeni(Tur::Sekil("rect".into()), 6_000_000, 4_000_000, 1_500_000, 600_000);
        son.dolgu = Some(0x555555);
        son.kopru = Some(Kopru::Son);
        sl.nesneler.push(son);
        let d = Denklem { metin: "a^2+b^2=c^2".into(), punto: 3200, renk: 0x112233 };
        sl.nesneler.push(Nesne::yeni(Tur::Denklem(Rc::new(d)), 1_000_000, 4_500_000, 2_000_000, 600_000));
        let m = super::super::model::Medya { bayt: Rc::from(b"\x00\x00\x00\x18ftypmp42sahte video".as_slice()), uzanti: "mp4".into(), video: true, poster: None, oto: false, dongu: false };
        sl.nesneler.push(Nesne::yeni(Tur::Medya(Rc::new(m)), 8_000_000, 4_500_000, 1_600_000, 900_000));
        s
    }

    /// Yeni özellikler gidiş-dönüşte korunur.
    pub(crate) fn yeni_ozellikler_denetle(s: &Sunum, t: &Sunum) {
        assert_eq!(t.altbilgi, s.altbilgi);
        assert_eq!(t.asil.arka, Arka::Renk(0xEEF2FF));
        assert!(t.asil.nesneler.iter().any(|n| n.yer.is_none() && n.dolgu == Some(0xFF0000)), "asıl süsü");
        assert!(t.asil.nesneler.iter().any(|n| n.yer == Some(YerTutucu::Baslik)));
        // Süs slaytlara düzleştirilmez.
        assert!(!t.slaytlar[1].nesneler.iter().any(|n| n.dolgu == Some(0xFF0000)));
        let n = &t.slaytlar[1].nesneler;
        let grup = n.iter().find(|n| matches!(n.tur, Tur::Grup(_))).expect("grup");
        let cocuklar = grup.grup_cocuklari();
        assert_eq!(cocuklar.len(), 2);
        assert_eq!(cocuklar[1].dolgu, Some(0x0000FF));
        // ODP cm'yi yuvarlar.
        assert!((cocuklar[0].x - 1_000_000).abs() < 1_000 && (cocuklar[0].y - 2_000_000).abs() < 1_000 && (cocuklar[0].en - 1_000_000).abs() < 1_000, "{:?}", (cocuklar[0].x, cocuklar[0].y, cocuklar[0].en));
        let kopru = |r: u32| n.iter().find(|n| n.dolgu == Some(r)).and_then(|n| n.kopru.clone());
        assert_eq!(kopru(0x333333), Some(Kopru::Slayt(0)));
        assert_eq!(kopru(0x444444), Some(Kopru::Adres("https://www.eba.gov.tr/".into())));
        assert_eq!(kopru(0x555555), Some(Kopru::Son));
        let d = n.iter().find_map(|n| if let Tur::Denklem(d) = &n.tur { Some(d.clone()) } else { None }).expect("denklem");
        assert_eq!(d.metin, "a^2+b^2=c^2");
        assert_eq!(d.renk, 0x112233);
        let m = n.iter().find_map(|n| if let Tur::Medya(m) = &n.tur { Some(m.clone()) } else { None }).expect("medya");
        assert!(m.video);
        assert_eq!(&*m.bayt, b"\x00\x00\x00\x18ftypmp42sahte video");
    }

    /// Elle deneme için örnek: YAZIT_ORNEK=/yol/ornek.pptx cargo test ornek_yaz -- --ignored
    #[test]
    #[ignore]
    fn ornek_yaz() {
        let mut s = yeni_ozellikler();
        if let Ok(v) = std::env::var("YAZIT_VIDEO") {
            for n in &mut s.slaytlar[1].nesneler {
                if let Tur::Medya(m) = &mut n.tur {
                    Rc::make_mut(m).bayt = std::fs::read(&v).unwrap().into();
                }
            }
        }
        let yol = std::env::var("YAZIT_ORNEK").unwrap();
        let f = std::fs::File::create(&yol).unwrap();
        if yol.ends_with(".odp") {
            super::super::odp::yaz(&s, f).unwrap();
        } else {
            yaz(&s, f).unwrap();
        }
    }

    #[test]
    fn yeni_ozellikler_gidis_donus() {
        let s = yeni_ozellikler();
        let mut v = std::io::Cursor::new(Vec::new());
        let kayip = yaz(&s, &mut v).unwrap();
        assert!(kayip.is_empty(), "{kayip:?}");
        let o = oku(v.get_ref()).unwrap();
        yeni_ozellikler_denetle(&s, &o.sunum);
    }

    #[test]
    fn gidis_donus() {
        let s = ornek();
        let mut v = std::io::Cursor::new(Vec::new());
        let kayip = yaz(&s, &mut v).unwrap();
        assert!(kayip.is_empty());
        let o = oku(v.get_ref()).unwrap();
        assert!(o.uyarilar.is_empty(), "{:?}", o.uyarilar);
        let t = o.sunum;
        assert_eq!((t.en, t.boy), (s.en, s.boy));
        assert_eq!(t.slaytlar.len(), 2);
        assert!(t.slaytlar[1].gizli);
        assert!(matches!(t.slaytlar[0].arka, Arka::Resim(_)));
        assert_eq!(t.baslik(0), "Güneş Sistemi & <Gezegenler>");
        let a = &s.slaytlar[1];
        let b = &t.slaytlar[1];
        assert_eq!(a.notlar, b.notlar);
        assert_eq!(a.gecis, b.gecis);
        assert_eq!(t.slaytlar[0].notlar, "");
        assert_eq!(tests_anim_ozeti(a), tests_anim_ozeti(b));
        assert_eq!(t.slaytlar[0].otomatik, Some(4000));
        assert_eq!(a.adimlar().len(), b.adimlar().len());
        assert!(b.adimlar()[0].oto);
        assert_eq!(a.nesneler.len(), b.nesneler.len());
        for (x, y) in a.nesneler.iter().zip(&b.nesneler) {
            assert_eq!((x.x, x.y, x.en, x.boy), (y.x, y.y, y.en, y.boy));
            match (&x.tur, &y.tur) {
                (Tur::Tablo(a), Tur::Tablo(b)) => {
                    assert_eq!(a.sutunlar, b.sutunlar);
                    let m = |t: &Tablo| t.satirlar.iter().map(|(h, r)| (*h, r.iter().map(|c| if c.ortulu { (String::new(), None, None, true) } else { (c.yazi.duz_metin(), c.dolgu, c.birlesik, false) }).collect::<Vec<_>>())).collect::<Vec<_>>();
                    assert_eq!(m(a), m(b));
                    assert_eq!(a.kenar, b.kenar);
                }
                _ => assert_eq!(x.tur, y.tur, "tür"),
            }
            assert_eq!(x.dolgu, y.dolgu);
            assert_eq!(x.cizgi, y.cizgi);
            assert!((x.don - y.don).abs() < 1e-6);
            assert_eq!(x.dikey_cevir, y.dikey_cevir);
            assert_eq!(x.yer, y.yer);
            if let (Some(p), Some(q)) = (&x.yazi, &y.yazi) {
                assert_eq!(p.paragraflar.len(), q.paragraflar.len());
                for (pp, qq) in p.paragraflar.iter().zip(&q.paragraflar) {
                    assert_eq!(pp.metin(), qq.metin());
                    assert_eq!(pp.madde, qq.madde);
                    assert_eq!(pp.duzey, qq.duzey);
                    // Yazı tipi verilmemişse tema yazı tipi (Calibri) okunur.
                    let mut b = qq.bicim().clone();
                    if pp.bicim().yazi_tipi.is_none() {
                        b.yazi_tipi = None;
                    }
                    assert_eq!(pp.bicim(), &b);
                }
            }
        }
    }

    #[test]
    fn bilinmeyen_kayip() {
        let mut s = Sunum::yeni();
        s.slaytlar[0].nesneler.push(Nesne::yeni(Tur::Bilinmeyen("Grafik — x".into()), 0, 0, 10, 10));
        let mut v = std::io::Cursor::new(Vec::new());
        assert_eq!(yaz(&s, &mut v).unwrap(), vec!["grafik".to_string()]);
    }

    #[test]
    fn renk_degistiriciler() {
        let x = r#"<a:solidFill xmlns:a="a"><a:schemeClr val="accent1"><a:lumMod val="75000"/></a:schemeClr></a:solidFill>"#;
        let d = Document::parse(x).unwrap();
        let mut tema = HashMap::new();
        tema.insert("accent1".to_string(), 0x4472C4u32);
        let r = temel_renk(d.root_element(), &tema, &HashMap::new(), None).unwrap();
        assert_eq!(r, 0x2F5597);
    }

    /// Elle: YAZIT_PPTX=dosya.pptx cargo test elle_pptx -- --ignored --nocapture
    #[test]
    #[ignore]
    fn elle_pptx() {
        let yol = std::env::var("YAZIT_PPTX").unwrap();
        let o = oku(&std::fs::read(&yol).unwrap()).unwrap();
        println!("{} slayt, uyarılar: {:?}", o.sunum.slaytlar.len(), o.uyarilar);
        for (i, s) in o.sunum.slaytlar.iter().enumerate() {
            println!("{}: {} nesne, başlık {:?}", i + 1, s.nesneler.len(), o.sunum.baslik(i));
        }
        if let Ok(c) = std::env::var("YAZIT_CIKIS") {
            for i in 0..o.sunum.slaytlar.len() {
                let t = super::super::ciz::ciz(&o.sunum, i, 960, &Default::default());
                let img = image::RgbImage::from_raw(t.en, t.boy, t.rgb()).unwrap();
                img.save(format!("{c}-{}.png", i + 1)).unwrap();
            }
        }
    }
}
