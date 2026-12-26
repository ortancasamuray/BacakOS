//! OpenDocument sunum (ODP) okuma ve yazma.
//!
//! Okurken stil kalıtımı (varsayılan stil → üst stiller → otomatik stil),
//! ana sayfa arka planı ve süsleri, `draw:transform` döndürmesi, listeler ve
//! tablolar çözülür. Yazarken her nesneye kendi otomatik stili verilir;
//! şekiller kendi yollarıyla (`draw:enhanced-path`) yazıldığından her
//! uygulamada aynı görünür.

use bacak_sdk::dil::{tr, trf};
use std::collections::HashMap;
use std::io::{Read, Seek, Write};
use std::rc::Rc;

use roxmltree::{Document, Node};

use super::model::*;
use super::pptx::{kac, Okuma};
use super::sekil::{self, Komut, Yol};

const MIMETYPE: &str = "application/vnd.oasis.opendocument.presentation";

pub fn odp_mi(bayt: &[u8]) -> bool {
    bayt.len() > 80 && bayt.starts_with(b"PK") && bayt[30..].starts_with(b"mimetype") && bayt[38..].starts_with(MIMETYPE.as_bytes())
}

// ---------------------------------------------------------------- ortak

/// "2.5cm", "10mm", "1in", "12pt", "96px" → EMU.
fn emu(s: &str) -> Option<i64> {
    let s = s.trim();
    let i = s.find(|c: char| c.is_ascii_alphabetic() || c == '%').unwrap_or(s.len());
    let v: f64 = s[..i].parse().ok()?;
    let k = match &s[i..] {
        "cm" => 360_000.0,
        "mm" => 36_000.0,
        "in" | "inch" => 914_400.0,
        "pt" => 12_700.0,
        "pc" => 152_400.0,
        "px" => 9_525.0,
        "" => 1.0,
        _ => return None,
    };
    Some((v * k).round() as i64)
}

fn cm(e: i64) -> String {
    let mut t = format!("{:.3}", e as f64 / 360_000.0);
    while t.contains('.') && (t.ends_with('0') || t.ends_with('.')) {
        t.pop();
    }
    format!("{t}cm")
}

fn renk(s: &str) -> Option<u32> {
    u32::from_str_radix(s.strip_prefix('#')?, 16).ok()
}

fn ad<'a>(n: Node<'a, '_>) -> &'a str {
    n.tag_name().name()
}

/// Ad alanı önemsenmeden öznitelik.
fn oz<'a>(n: Node<'a, '_>, ad: &str) -> Option<&'a str> {
    n.attributes().find(|a| a.name() == ad).map(|a| a.value())
}

fn oz_ns<'a>(n: Node<'a, '_>, ns: &str, ad: &str) -> Option<&'a str> {
    n.attributes().find(|a| a.name() == ad && a.namespace().is_some_and(|x| x.contains(ns))).map(|a| a.value())
}

// ---------------------------------------------------------------- stiller

/// Bir stilin düzleştirilmiş özellikleri ("graphic:draw:fill" gibi anahtarlarla).
type Ozellik = HashMap<String, String>;

#[derive(Default)]
struct Stiller {
    /// (aile, ad) → (üst stil, kendi özellikleri, liste stili adı)
    stiller: HashMap<(String, String), (Option<String>, Ozellik)>,
    varsayilan: HashMap<String, Ozellik>,
    /// Liste stili adı → düzey (1..) → madde imi (None: imsiz, Some('#'): sayı).
    listeler: HashMap<String, HashMap<u8, Option<char>>>,
    /// draw:fill-image adı → paket yolu
    dolgu_resimleri: HashMap<String, String>,
    /// Sayfa düzeni → (en, boy)
    duzenler: HashMap<String, (i64, i64)>,
    /// Ana sayfa adı → (sayfa düzeni, drawing-page stili)
    ana_sayfalar: Vec<(String, String, Option<String>)>,
}

fn ozellik_topla(n: Node) -> Ozellik {
    let mut o = Ozellik::new();
    for c in n.children().filter(Node::is_element) {
        let tur = match ad(c) {
            "graphic-properties" => "g",
            "paragraph-properties" => "p",
            "text-properties" => "t",
            "drawing-page-properties" => "d",
            "table-cell-properties" => "h",
            "table-column-properties" => "s",
            "table-row-properties" => "r",
            "chart-properties" => "c",
            _ => continue,
        };
        for a in c.attributes() {
            o.insert(format!("{tur}:{}", a.name()), a.value().to_string());
        }
    }
    o
}

impl Stiller {
    fn isle(&mut self, d: &Document) {
        for n in d.descendants().filter(Node::is_element) {
            match ad(n) {
                "style" if n.parent_element().is_some_and(|p| matches!(ad(p), "styles" | "automatic-styles")) => {
                    let (Some(a), Some(f)) = (oz(n, "name"), oz(n, "family")) else { continue };
                    self.stiller.insert((f.to_string(), a.to_string()), (oz(n, "parent-style-name").map(String::from), ozellik_topla(n)));
                    // Stil içindeki liste stili (ana sayfa anahat stilleri).
                    if let Some(l) = n.descendants().find(|c| ad(*c) == "list-style") {
                        self.liste_oku(l, &format!("@{f}:{a}"));
                    }
                }
                "default-style" => {
                    if let Some(f) = oz(n, "family") {
                        self.varsayilan.insert(f.to_string(), ozellik_topla(n));
                    }
                }
                "list-style" if oz(n, "name").is_some() => {
                    let a = oz(n, "name").unwrap_or("").to_string();
                    self.liste_oku(n, &a);
                }
                "fill-image" => {
                    if let (Some(a), Some(h)) = (oz(n, "name"), oz(n, "href")) {
                        self.dolgu_resimleri.insert(a.to_string(), h.to_string());
                    }
                }
                "page-layout" => {
                    if let (Some(a), Some(p)) = (oz(n, "name"), n.children().find(|c| ad(*c) == "page-layout-properties")) {
                        let w = oz(p, "page-width").and_then(emu).unwrap_or(GENIS.0);
                        let h = oz(p, "page-height").and_then(emu).unwrap_or(GENIS.1);
                        self.duzenler.insert(a.to_string(), (w, h));
                    }
                }
                "master-page" => {
                    if let Some(a) = oz(n, "name") {
                        self.ana_sayfalar.push((a.to_string(), oz(n, "page-layout-name").unwrap_or("").to_string(), oz(n, "style-name").map(String::from)));
                    }
                }
                _ => {}
            }
        }
    }

    fn liste_oku(&mut self, l: Node, ad_: &str) {
        let mut m = HashMap::new();
        for c in l.children().filter(Node::is_element) {
            let duzey: u8 = oz(c, "level").and_then(|v| v.parse().ok()).unwrap_or(1);
            let im = match ad(c) {
                "list-level-style-bullet" => oz(c, "bullet-char").and_then(|b| b.chars().next()).map(|ch| if (ch as u32) >= 0xE000 { '•' } else { ch }),
                "list-level-style-number" => Some('#'),
                _ => None,
            };
            m.insert(duzey, im);
        }
        self.listeler.insert(ad_.to_string(), m);
    }

    /// Stilin kalıtımla birleşmiş özellikleri.
    fn coz(&self, aile: &str, ad_: Option<&str>) -> Ozellik {
        let mut zincir = Vec::new();
        let mut a = ad_.map(String::from);
        while let Some(x) = a.take() {
            if zincir.len() > 20 {
                break;
            }
            if let Some((ust, o)) = self.stiller.get(&(aile.to_string(), x.clone())) {
                zincir.push(o);
                a = ust.clone();
            }
        }
        let mut o = self.varsayilan.get(aile).cloned().unwrap_or_default();
        for z in zincir.iter().rev() {
            for (k, v) in z.iter() {
                o.insert(k.clone(), v.clone());
            }
        }
        o
    }

    /// Stil zincirinde bulunan ilk liste stili (anahat stilleri için).
    fn zincir_listesi(&self, aile: &str, ad_: Option<&str>) -> Option<&HashMap<u8, Option<char>>> {
        let mut a = ad_.map(String::from);
        let mut n = 0;
        while let Some(x) = a.take() {
            n += 1;
            if n > 20 {
                break;
            }
            if let Some(l) = self.listeler.get(&format!("@{aile}:{x}")) {
                return Some(l);
            }
            a = self.stiller.get(&(aile.to_string(), x)).and_then(|(u, _)| u.clone());
        }
        None
    }
}

fn ust_uste(a: &Ozellik, b: &Ozellik) -> Ozellik {
    let mut o = a.clone();
    for (k, v) in b {
        o.insert(k.clone(), v.clone());
    }
    o
}

// ---------------------------------------------------------------- okuma

struct Okuyucu<'a> {
    st: &'a Stiller,
    dosyalar: &'a HashMap<String, Vec<u8>>,
    uyarilar: Vec<String>,
    /// Sayfa adları ("#Slayt 3" bağlantıları için).
    sayfa_adlari: Vec<String>,
}

fn bicim_oku(o: &Ozellik, taban: &Bicim) -> Bicim {
    let mut b = taban.clone();
    if let Some(v) = o.get("t:font-size") {
        if let Some(e) = emu(v) {
            b.punto = ((e as f64 / 127.0).round() as u32).max(100);
        }
    }
    if let Some(v) = o.get("t:font-weight") {
        b.kalin = v == "bold" || v.parse::<u32>().is_ok_and(|n| n >= 600);
    }
    if let Some(v) = o.get("t:font-style") {
        b.italik = v == "italic" || v == "oblique";
    }
    if let Some(v) = o.get("t:text-underline-style") {
        b.alti = v != "none";
    }
    if let Some(v) = o.get("t:text-line-through-style") {
        b.ustu = v != "none";
    }
    if let Some(r) = o.get("t:color").and_then(|v| renk(v)) {
        b.renk = r;
    }
    if let Some(f) = o.get("t:font-family").or(o.get("t:font-name")) {
        let f = f.trim_matches(|c| c == '\'' || c == '"');
        if !f.is_empty() {
            b.yazi_tipi = Some(f.into());
        }
    }
    b
}

fn paragraf_oku(o: &Ozellik, p: &mut Paragraf) {
    p.hiza = match o.get("p:text-align").map(String::as_str) {
        Some("center") => Hiza::Orta,
        Some("end") | Some("right") => Hiza::Sag,
        Some("justify") => Hiza::IkiYana,
        Some(_) => Hiza::Sol,
        None => p.hiza,
    };
    if let Some(v) = o.get("p:margin-left").and_then(|v| emu(v)) {
        p.sol = v;
    }
    if let Some(v) = o.get("p:text-indent").and_then(|v| emu(v)) {
        p.asili = -v;
    }
    if let Some(v) = o.get("p:margin-top").and_then(|v| emu(v)) {
        p.once = v;
    }
    if let Some(v) = o.get("p:margin-bottom").and_then(|v| emu(v)) {
        p.sonra = v;
    }
    if let Some(v) = o.get("p:line-height").and_then(|v| v.strip_suffix('%')).and_then(|v| v.parse::<f64>().ok()) {
        p.aralik = v / 100.0;
    }
}

/// "0.03cm solid #ffffff" → (renk, kalınlık); "none" → None.
fn kenar_coz(v: &str) -> Option<Option<(u32, i64)>> {
    if v.trim() == "none" {
        return Some(None);
    }
    let mut w = None;
    let mut r = None;
    for p in v.split_whitespace() {
        if let Some(c) = renk(p) {
            r = Some(c);
        } else if let Some(e) = emu(p) {
            w = Some(e);
        }
    }
    Some(Some((r?, w.unwrap_or(12_700).max(1))))
}

/// Düğümün içindeki bütün metin.
fn metni(n: Node) -> String {
    n.descendants().filter(|d| d.is_text()).filter_map(|d| d.text()).collect()
}

/// `text:p` paragraflarının düz metni.
fn paragraf_metinleri(n: Node) -> String {
    let mut v: Vec<String> = n.descendants().filter(|d| ad(*d) == "p").map(|p| {
        let mut m = String::new();
        for d in p.descendants() {
            if d.is_text() {
                m.push_str(d.text().unwrap_or(""));
            } else if ad(d) == "line-break" {
                m.push('\n');
            } else if ad(d) == "s" {
                m.push_str(&" ".repeat(oz(d, "c").and_then(|c| c.parse().ok()).unwrap_or(1)));
            } else if ad(d) == "tab" {
                m.push('\t');
            }
        }
        m
    }).collect();
    while v.last().is_some_and(|s| s.is_empty()) {
        v.pop();
    }
    v.join("\n")
}

fn gecis_oku(o: &Ozellik) -> Option<Gecis> {
    let tur = o.get("d:type")?;
    let tur = match tur.as_str() {
        "fade" => GecisTur::Solma,
        "pushWipe" => GecisTur::Itme,
        "slideWipe" => GecisTur::Ortme,
        "barnDoorWipe" | "zoom" | "irisWipe" => GecisTur::Bolme,
        _ => GecisTur::Silme,
    };
    let sure = o
        .get("d:dur")
        .and_then(|d| d.trim_end_matches('s').parse::<f64>().ok())
        .map(|s| (s * 1000.0) as u32)
        .or(match o.get("d:transition-speed").map(String::as_str) {
            Some("fast") => Some(500),
            Some("slow") => Some(1000),
            _ => Some(750),
        })
        .unwrap_or(750);
    Some(Gecis { tur, sure: sure.clamp(100, 10_000) })
}

/// `presentation:duration` (PT5S, PT00H00M05.5S) → ms.
fn iso_sure(v: &str) -> Option<u32> {
    let v = v.strip_prefix("PT")?;
    let (mut top, mut sayi) = (0.0f64, String::new());
    for c in v.chars() {
        match c {
            'H' | 'M' | 'S' => {
                let x: f64 = sayi.parse().ok()?;
                top += x * match c {
                    'H' => 3600.0,
                    'M' => 60.0,
                    _ => 1.0,
                };
                sayi.clear();
            }
            _ => sayi.push(c),
        }
    }
    Some((top * 1000.0).round() as u32)
}

/// smil süresi ("0.5s", "1s", "indefinite") → ms.
fn smil_ms(v: Option<&str>) -> Option<u32> {
    let v = v?.trim();
    let x: f64 = v.strip_suffix("ms").map(|x| x.parse::<f64>().ok().map(|x| x / 1000.0)).unwrap_or_else(|| v.trim_end_matches('s').parse().ok())?;
    Some((x * 1000.0).round().max(0.0) as u32)
}

/// Sayfadaki animasyonlar sırasıyla: (hedef kimlik, animasyon).
fn animasyon_oku(sayfa: Node) -> Vec<(String, Anim)> {
    let mut v: Vec<(String, Anim)> = Vec::new();
    for e in sayfa.descendants().filter(|n| oz(*n, "preset-class").is_some()) {
        let sinif = match oz(e, "preset-class") {
            Some("entrance") => AnimSinif::Giris,
            Some("exit") => AnimSinif::Cikis,
            Some("emphasis") => AnimSinif::Vurgu,
            _ => continue,
        };
        let Some(h) = e.descendants().find_map(|n| oz(n, "targetElement")) else { continue };
        let p = oz(e, "preset-id").unwrap_or("");
        let efekt = match sinif {
            AnimSinif::Vurgu if p.contains("spin") => Efekt::Don,
            AnimSinif::Vurgu if p.contains("teeter") || p.contains("wave") => Efekt::Salla,
            AnimSinif::Vurgu if p.contains("blink") || p.contains("flicker") || p.contains("flash") => Efekt::Yanip,
            AnimSinif::Vurgu => Efekt::Nabiz,
            _ if p.ends_with("appear") || p.ends_with("disappear") => Efekt::Belir,
            _ if p.contains("fly") || p.contains("ascend") || p.contains("rise") || p.contains("descend") || p.contains("sink") => Efekt::Ucarak,
            _ if p.contains("zoom") || p.contains("grow") || p.contains("expand") || p.contains("contract") => Efekt::Yakinlas,
            _ => Efekt::Solma,
        };
        let tetik = match oz(e, "node-type") {
            Some("with-previous") => Tetik::Birlikte,
            Some("after-previous") => Tetik::Sonra,
            _ => Tetik::Tik,
        };
        let mut a = Anim::yeni(sinif, efekt, v.len() as u32 + 1);
        a.tetik = tetik;
        a.gecikme = smil_ms(oz(e, "begin")).unwrap_or(0);
        let mut sure = 0u32;
        for c in e.descendants().filter(|n| *n != e && oz(*n, "targetElement").is_some()) {
            let Some(d) = smil_ms(oz(c, "dur")) else { continue };
            let carpan = if oz(c, "autoReverse") == Some("true") { 2.0 } else { 1.0 } * oz(c, "repeatCount").and_then(|r| r.parse::<f64>().ok()).unwrap_or(1.0);
            sure = sure.max((smil_ms(oz(c, "begin")).unwrap_or(0) as f64 + d as f64 * carpan).round() as u32);
        }
        if sure > 1 {
            a.sure = sure.min(60_000);
        }
        v.push((h.to_string(), a));
    }
    v
}

impl Okuyucu<'_> {
    /// Bağlantı adresi: "#Sayfa adı" slayt, öbürü dış adres.
    fn kopru(&self, href: &str) -> Option<Kopru> {
        let href = href.trim();
        if href.is_empty() {
            return None;
        }
        match href.strip_prefix('#') {
            Some(ad_) => self.sayfa_adlari.iter().position(|a| a == ad_).map(Kopru::Slayt),
            None => Some(Kopru::Adres(href.into())),
        }
    }

    /// Nesnenin dokunma olayı (`presentation:event-listener`).
    fn olay_oku(&self, c: Node) -> Option<Kopru> {
        let ol = c.children().find(|n| ad(*n) == "event-listeners")?.children().find(|n| ad(*n) == "event-listener" && oz(*n, "event-name").is_some_and(|e| e.ends_with("click")))?;
        match oz(ol, "action").unwrap_or("") {
            "first-page" => Some(Kopru::Ilk),
            "last-page" => Some(Kopru::Son),
            "previous-page" => Some(Kopru::Onceki),
            "next-page" => Some(Kopru::Sonraki),
            "show" => oz(ol, "href").and_then(|h| self.kopru(h)),
            _ => None,
        }
    }

    /// Gömülü formül nesnesi (MathML).
    fn denklem_oku(&self, href: &str) -> Option<Denklem> {
        let dizin = href.trim_start_matches("./").trim_end_matches('/');
        let x = String::from_utf8_lossy(self.dosyalar.get(&format!("{dizin}/content.xml"))?).into_owned();
        let d = Document::parse(&x).ok()?;
        let math = d.descendants().find(|n| ad(*n) == "math")?;
        let metin = crate::denklem::mathml_oku(math);
        let ilk = math.descendants().find(|n| ad(*n) == "mrow");
        let renk_ = ilk.and_then(|m| oz(m, "mathcolor")).and_then(renk).unwrap_or(0);
        let punto = ilk.and_then(|m| oz(m, "mathsize")).and_then(|v| v.strip_suffix("pt")).and_then(|v| v.parse::<f64>().ok()).map_or(2800, |v| (v * 100.0).round() as u32);
        Some(Denklem { metin, punto, renk: renk_ })
    }

    /// Gömülü grafik nesnesi (`Object N/content.xml`, chart:chart).
    fn grafik_oku(&self, href: &str) -> Option<Grafik> {
        let dizin = href.trim_start_matches("./").trim_end_matches('/');
        let x = String::from_utf8_lossy(self.dosyalar.get(&format!("{dizin}/content.xml"))?).into_owned();
        let d = Document::parse(&x).ok()?;
        let mut st = Stiller::default();
        st.isle(&d);
        let ch = d.descendants().find(|n| ad(*n) == "chart" && oz(*n, "class").is_some())?;
        let alan = ch.descendants().find(|n| ad(*n) == "plot-area");
        let alan_o = st.coz("chart", alan.and_then(|a| oz(a, "style-name")));
        let tur = match oz(ch, "class").unwrap_or("") {
            "chart:bar" => {
                if alan_o.get("c:vertical").is_some_and(|v| v == "true") {
                    GrafikTur::Cubuk
                } else {
                    GrafikTur::Sutun
                }
            }
            "chart:circle" | "chart:ring" => GrafikTur::Pasta,
            "chart:line" | "chart:area" | "chart:scatter" | "chart:radar" | "chart:filled-radar" | "chart:stock" => GrafikTur::Cizgi,
            _ => GrafikTur::Sutun,
        };
        let tablo = ch.descendants().find(|n| ad(*n) == "table")?;
        fn hucreler<'a, 'i>(r: Node<'a, 'i>) -> Vec<Node<'a, 'i>> {
            r.children().filter(|c| ad(*c) == "table-cell").collect()
        }
        let mut adlar: Vec<String> = Vec::new();
        if let Some(bas) = tablo.descendants().find(|n| ad(*n) == "table-header-rows").and_then(|h| h.children().find(|c| ad(*c) == "table-row")) {
            adlar = hucreler(bas).into_iter().skip(1).map(metni).collect();
        }
        let mut kategoriler = Vec::new();
        let mut degerler: Vec<Vec<f64>> = vec![Vec::new(); adlar.len()];
        if let Some(govde) = tablo.descendants().find(|n| ad(*n) == "table-rows") {
            for r in govde.children().filter(|c| ad(*c) == "table-row") {
                let h = hucreler(r);
                kategoriler.push(h.first().map(|c| metni(*c)).unwrap_or_default());
                for (i, c) in h.iter().skip(1).enumerate() {
                    if degerler.len() <= i {
                        degerler.resize(i + 1, Vec::new());
                        adlar.resize(i + 1, trf("Seri {}", &[&(i + 1)]));
                    }
                    let v = oz(*c, "value").and_then(|v| v.parse().ok()).or_else(|| metni(*c).replace(',', ".").trim().parse().ok()).unwrap_or(0.0);
                    degerler[i].push(v);
                }
            }
        }
        let seri_dugumleri: Vec<Node> = ch.descendants().filter(|n| ad(*n) == "series").collect();
        let mut seriler = Vec::new();
        for (i, (a, v)) in adlar.into_iter().zip(degerler).enumerate() {
            let o = st.coz("chart", seri_dugumleri.get(i).and_then(|s| oz(*s, "style-name")));
            let rk = if tur == GrafikTur::Cizgi { o.get("g:stroke-color").or(o.get("g:fill-color")) } else { o.get("g:fill-color") };
            seriler.push(Seri { ad: a, degerler: v, renk: rk.and_then(|r| renk(r)).unwrap_or(GRAFIK_RENKLERI[i % GRAFIK_RENKLERI.len()]), tur: None });
        }
        let mut dilim_renkleri = Vec::new();
        if let Some(s0) = seri_dugumleri.first() {
            for dp in s0.children().filter(|c| ad(*c) == "data-point") {
                let say: usize = oz(dp, "repeated").and_then(|v| v.parse().ok()).unwrap_or(1).min(1000);
                let o = st.coz("chart", oz(dp, "style-name"));
                for _ in 0..say {
                    let k = dilim_renkleri.len();
                    dilim_renkleri.push(o.get("g:fill-color").and_then(|r| renk(r)).unwrap_or(GRAFIK_RENKLERI[k % GRAFIK_RENKLERI.len()]));
                }
            }
        }
        if tur != GrafikTur::Pasta {
            dilim_renkleri.clear();
        }
        let baslik = ch.children().find(|n| ad(*n) == "title").map(metni).unwrap_or_default();
        let yazi_rengi = ch
            .descendants()
            .find(|n| ad(*n) == "axis")
            .and_then(|a| st.coz("chart", oz(a, "style-name")).get("t:color").and_then(|r| renk(r)))
            .unwrap_or(0x595959);
        let mut g = Grafik { baglar: None, tur, baslik, kategoriler, seriler, dilim_renkleri, gosterge: ch.children().any(|n| ad(n) == "legend"), yazi_rengi };
        g.duzelt();
        Some(g)
    }

    fn resim(&self, yol: &str) -> Option<Rc<Resim>> {
        Resim::yeni(self.dosyalar.get(yol.trim_start_matches("./"))?.clone())
    }

    /// Metin düğümlerini dilimlere ekler.
    fn dilimler(&self, n: Node, b: &Bicim, cikti: &mut Vec<Dilim>) {
        let ekle = |cikti: &mut Vec<Dilim>, m: &str, b: &Bicim| match cikti.last_mut() {
            Some(son) if son.bicim == *b => son.metin.push_str(m),
            _ => cikti.push(Dilim { metin: m.to_string(), bicim: b.clone() }),
        };
        for c in n.children() {
            if c.is_text() {
                let t: String = c.text().unwrap_or("").chars().map(|ch| if ch == '\n' || ch == '\r' || ch == '\t' { ' ' } else { ch }).collect();
                if !t.is_empty() {
                    ekle(cikti, &t, b);
                }
                continue;
            }
            match ad(c) {
                "span" | "a" => {
                    let bb = bicim_oku(&self.st.coz("text", oz(c, "style-name")), b);
                    // Varsayılan "text" stili tabanı ezmesin: yalnız kendi zinciri.
                    let mut bb = if oz(c, "style-name").is_some() { bb } else { b.clone() };
                    if ad(c) == "a" {
                        bb.kopru = oz(c, "href").and_then(|h| self.kopru(h));
                    }
                    self.dilimler(c, &bb, cikti);
                }
                "s" => ekle(cikti, &" ".repeat(oz(c, "c").and_then(|v| v.parse().ok()).unwrap_or(1)), b),
                "tab" => ekle(cikti, "\t", b),
                "line-break" => ekle(cikti, "\n", b),
                _ => {}
            }
        }
    }

    /// `text:p` ve `text:list` çocuklarını paragraflara çevirir.
    #[allow(clippy::too_many_arguments)]
    fn paragraflar(&self, n: Node, kutu: &Ozellik, kutu_aile: &str, kutu_stili: Option<&str>, duzey: Option<u8>, liste: Option<&str>, cikti: &mut Vec<Paragraf>) {
        let taban_b = bicim_oku(kutu, &Bicim::default());
        for c in n.children().filter(Node::is_element) {
            match ad(c) {
                "p" | "h" => {
                    let ps = self.st.coz("paragraph", oz(c, "style-name"));
                    let o = ust_uste(kutu, &ps);
                    let b = bicim_oku(&o, &taban_b);
                    let mut p = Paragraf { bos_bicim: b.clone(), ..Paragraf::default() };
                    paragraf_oku(kutu, &mut p);
                    paragraf_oku(&ps, &mut p);
                    if let Some(d) = duzey {
                        p.duzey = d.saturating_sub(1).min(8);
                        let im = liste
                            .and_then(|l| self.st.listeler.get(l))
                            .or_else(|| self.st.zincir_listesi(kutu_aile, kutu_stili))
                            .and_then(|m| m.get(&d).copied())
                            .unwrap_or(Some('•'));
                        p.madde = im;
                        if p.madde.is_some() && p.sol == 0 {
                            p.sol = 342_900 * d as i64;
                            p.asili = 342_900;
                        }
                    }
                    self.dilimler(c, &b, &mut p.dilimler);
                    cikti.push(p);
                }
                "list" => {
                    let l = oz(c, "style-name").or(liste);
                    let d = duzey.map_or(1, |d| d + 1);
                    for item in c.children().filter(|x| matches!(ad(*x), "list-item" | "list-header")) {
                        let dd = if ad(item) == "list-header" { None } else { Some(d) };
                        self.paragraflar(item, kutu, kutu_aile, kutu_stili, dd.or(Some(d)), l, cikti);
                        if ad(item) == "list-header" {
                            if let Some(son) = cikti.last_mut() {
                                son.madde = None;
                            }
                        }
                    }
                }
                _ => {}
            }
        }
    }

    fn yazi(&self, n: Node, o: &Ozellik, aile: &str, stil: Option<&str>) -> Yazi {
        let mut ps = Vec::new();
        self.paragraflar(n, o, aile, stil, None, None, &mut ps);
        let mut y = Yazi::default();
        if !ps.is_empty() {
            y.paragraflar = ps;
        } else {
            y.paragraflar[0].bos_bicim = bicim_oku(o, &Bicim::default());
        }
        y.dikey = match o.get("g:textarea-vertical-align").map(String::as_str) {
            Some("middle") => Dikey::Orta,
            Some("bottom") => Dikey::Alt,
            _ => Dikey::Ust,
        };
        for (i, k) in ["g:padding-left", "g:padding-top", "g:padding-right", "g:padding-bottom"].iter().enumerate() {
            if let Some(v) = o.get(*k).and_then(|v| emu(v)) {
                y.bosluk[i] = v;
            }
        }
        if o.get("g:wrap-option").is_some_and(|v| v == "no-wrap") {
            y.sar = false;
        }
        y
    }

    fn dolgu_cizgi(&self, o: &Ozellik, n: &mut Nesne) {
        n.dolgu = match o.get("g:fill").map(String::as_str) {
            Some("solid") => o.get("g:fill-color").and_then(|v| renk(v)).or(Some(0x729FCF)),
            Some("gradient") => o.get("g:fill-color").and_then(|v| renk(v)).or(Some(0x729FCF)),
            Some("bitmap") => {
                if let Some(r) = o.get("g:fill-image-name").and_then(|a| self.st.dolgu_resimleri.get(a)).and_then(|y| self.resim(y)) {
                    if matches!(n.tur, Tur::Sekil(_)) {
                        n.tur = Tur::Resim(r, [0.0; 4]);
                    }
                }
                None
            }
            Some("none") | None => None,
            Some(_) => o.get("g:fill-color").and_then(|v| renk(v)),
        };
        n.cizgi = match o.get("g:stroke").map(String::as_str) {
            Some("none") | None => None,
            Some(_) => {
                let r = o.get("g:stroke-color").and_then(|v| renk(v)).unwrap_or(0x3465A4);
                let w = o.get("g:stroke-width").and_then(|v| emu(v)).unwrap_or(0).max(9_525);
                Some((r, w))
            }
        };
    }

    /// Konum ve döndürme: (x, y, en, boy, derece).
    fn konum(n: Node) -> (i64, i64, i64, i64, f64) {
        let w = oz(n, "width").and_then(emu).unwrap_or(0);
        let h = oz(n, "height").and_then(emu).unwrap_or(0);
        let mut x = oz_ns(n, "svg", "x").and_then(emu).unwrap_or(0);
        let mut y = oz_ns(n, "svg", "y").and_then(emu).unwrap_or(0);
        let mut don = 0.0;
        if let Some(t) = oz(n, "transform") {
            let (mut aci, mut tx, mut ty) = (0.0f64, 0.0f64, 0.0f64);
            for parca in t.split(')') {
                let parca = parca.trim();
                let Some((k, a)) = parca.split_once('(') else { continue };
                let v: Vec<&str> = a.split([' ', ',']).filter(|s| !s.is_empty()).collect();
                match k.trim() {
                    "rotate" => aci = v.first().and_then(|s| s.parse().ok()).unwrap_or(0.0),
                    "translate" => {
                        tx = v.first().and_then(|s| emu(s)).unwrap_or(0) as f64;
                        ty = v.get(1).and_then(|s| emu(s)).unwrap_or(0) as f64;
                    }
                    _ => {}
                }
            }
            let (s, c) = aci.sin_cos();
            let (hw, hh) = (w as f64 / 2.0, h as f64 / 2.0);
            let cx = tx + hw * c + hh * s;
            let cy = ty - hw * s + hh * c;
            x = (cx - hw).round() as i64;
            y = (cy - hh).round() as i64;
            don = (-aci.to_degrees()).rem_euclid(360.0);
            if (don - 360.0).abs() < 1e-6 {
                don = 0.0;
            }
        }
        (x, y, w, h, don)
    }

    fn nesneler(&mut self, kap: Node, ana_mi: bool, cikti: &mut Vec<Nesne>) {
        for c in kap.children().filter(Node::is_element) {
            if ana_mi && (oz(c, "class").is_some() || oz(c, "placeholder") == Some("true")) {
                continue;
            }
            if let Some(n) = self.nesne(c, cikti) {
                cikti.push(n);
            }
        }
    }

    fn nesne(&mut self, c: Node, cikti: &mut Vec<Nesne>) -> Option<Nesne> {
        if ad(c) == "a" {
            // draw:a: içindeki nesne bağlantıyla.
            let ic = c.children().find(Node::is_element)?;
            let mut n = self.nesne(ic, cikti)?;
            n.kopru = oz(c, "href").and_then(|h| self.kopru(h)).or(n.kopru);
            return Some(n);
        }
        let mut n = self.nesne_ic(c, cikti)?;
        if n.kopru.is_none() {
            n.kopru = self.olay_oku(c);
        }
        Some(n)
    }

    fn nesne_ic(&mut self, c: Node, cikti: &mut Vec<Nesne>) -> Option<Nesne> {
        let (aile, stil) = match oz_ns(c, "presentation", "style-name") {
            Some(s) => ("presentation", Some(s)),
            None => ("graphic", oz_ns(c, "draw", "style-name")),
        };
        let o = self.st.coz(aile, stil);
        let yer = match oz(c, "class") {
            Some("title") => Some(YerTutucu::Baslik),
            Some("subtitle") => Some(YerTutucu::AltBaslik),
            Some("outline") => Some(YerTutucu::Icerik),
            _ => None,
        };
        let bos_yer = oz(c, "placeholder") == Some("true");
        let (x, y, w, h, don) = Self::konum(c);
        match ad(c) {
            "g" => {
                let mut v = Vec::new();
                self.nesneler(c, false, &mut v);
                let _ = cikti;
                if v.is_empty() {
                    return None;
                }
                let (g, (gx, gy, gw, gh)) = Grup::kur(v);
                Some(Nesne::yeni(Tur::Grup(Rc::new(g)), gx, gy, gw, gh))
            }
            "frame" => {
                let ic = c.children().find(Node::is_element)?;
                let h = if h == 0 { ic.attribute(("urn:oasis:names:tc:opendocument:xmlns:drawing:1.0", "min-height")).and_then(emu).or(oz(ic, "min-height").and_then(emu)).unwrap_or(0) } else { h };
                let mut n = match ad(ic) {
                    "text-box" => {
                        let mut n = Nesne::yeni(Tur::Sekil("rect".into()), x, y, w, h);
                        let mut yz = self.yazi(ic, &o, aile, stil);
                        if bos_yer {
                            // Boş yer tutucu: ipucu metni yazı sayılmaz, biçimi kalır.
                            yz.paragraflar.truncate(1);
                            yz.paragraflar[0].dilimler.clear();
                        }
                        n.yazi = Some(yz);
                        self.dolgu_cizgi(&o, &mut n);
                        n.yer = yer;
                        n
                    }
                    "image" => {
                        let tur = match oz(ic, "href").and_then(|h| self.resim(h)) {
                            Some(r) => Tur::Resim(r, [0.0; 4]),
                            None => {
                                if bos_yer {
                                    return None;
                                }
                                self.uyarilar.push(tr("desteklenmeyen biçimde resim (SVG/EMF)").into());
                                Tur::Bilinmeyen(tr("Resim (desteklenmeyen biçim)").into())
                            }
                        };
                        let mut n = Nesne::yeni(tur, x, y, w, h);
                        n.cizgi = None;
                        n
                    }
                    "table" => {
                        let mut sutunlar = Vec::new();
                        for k in ic.descendants().filter(|d| ad(*d) == "table-column") {
                            let s = self.st.coz("table-column", oz(k, "style-name"));
                            let say: usize = oz(k, "number-columns-repeated").and_then(|v| v.parse().ok()).unwrap_or(1);
                            for _ in 0..say.min(64) {
                                sutunlar.push(s.get("s:column-width").and_then(|v| emu(v)).unwrap_or(0));
                            }
                        }
                        let mut satirlar = Vec::new();
                        let mut kenar = None;
                        let mut kenar_bulundu = false;
                        for r in ic.descendants().filter(|d| ad(*d) == "table-row") {
                            let rs = self.st.coz("table-row", oz(r, "style-name"));
                            let boy = rs.get("r:row-height").or(rs.get("r:min-row-height")).and_then(|v| emu(v)).unwrap_or(370_840);
                            let mut hucreler = Vec::new();
                            for hc in r.children().filter(|d| ad(*d) == "table-cell" || ad(*d) == "covered-table-cell") {
                                if ad(hc) == "covered-table-cell" {
                                    hucreler.push(Hucre { ortulu: true, ..Hucre::default() });
                                    continue;
                                }
                                let hs = self.st.coz("table-cell", oz(hc, "style-name"));
                                let mut taban = Ozellik::new();
                                taban.insert("t:font-size".into(), "18pt".into());
                                let ho = ust_uste(&taban, &hs);
                                let yazi = self.yazi(hc, &ho, "table-cell", oz(hc, "style-name"));
                                let dolgu = hs.get("g:fill-color").filter(|_| hs.get("g:fill").is_none_or(|f| f != "none")).or(hs.get("h:background-color")).and_then(|v| renk(v));
                                if !kenar_bulundu {
                                    let k = ["p:border", "h:border", "p:border-top", "h:border-top", "p:border-left", "h:border-left"].iter().find_map(|a| hs.get(*a)).and_then(|v| kenar_coz(v));
                                    if let Some(k) = k {
                                        kenar = k;
                                        kenar_bulundu = true;
                                    }
                                }
                                let rs: usize = oz(hc, "number-rows-spanned").and_then(|v| v.parse().ok()).unwrap_or(1).max(1);
                                let cs: usize = oz(hc, "number-columns-spanned").and_then(|v| v.parse().ok()).unwrap_or(1).max(1);
                                hucreler.push(Hucre { yazi, dolgu, birlesik: (rs > 1 || cs > 1).then_some((rs, cs)), ortulu: false });
                            }
                            satirlar.push((boy, hucreler));
                        }
                        let n_sutun = satirlar.iter().map(|(_, h)| h.len()).max().unwrap_or(0);
                        if sutunlar.len() < n_sutun || sutunlar.iter().all(|w| *w == 0) {
                            sutunlar = vec![w / n_sutun.max(1) as i64; n_sutun];
                        }
                        if satirlar.iter().map(|(b, _)| b).sum::<i64>() == 0 {
                            let b = h / satirlar.len().max(1) as i64;
                            satirlar.iter_mut().for_each(|s| s.0 = b);
                        }
                        if !kenar_bulundu {
                            kenar = Some((0x9CA3AF, 6_350));
                        }
                        Nesne::yeni(Tur::Tablo(Rc::new(Tablo { sutunlar, satirlar, kenar })), x, y, w, h)
                    }
                    "object" | "object-ole" => {
                        if bos_yer {
                            return None;
                        }
                        if let Some(g) = oz(ic, "href").and_then(|h| self.grafik_oku(h)) {
                            return Some(Nesne::yeni(Tur::Grafik(Rc::new(g)), x, y, w, h));
                        }
                        if let Some(d) = oz(ic, "href").and_then(|h| self.denklem_oku(h)) {
                            return Some(Nesne::yeni(Tur::Denklem(Rc::new(d)), x, y, w, h));
                        }
                        self.uyarilar.push(tr("grafik ya da gömülü nesne").into());
                        Nesne::yeni(Tur::Bilinmeyen(tr("Gömülü nesne — Yazıt'ta henüz gösterilemiyor").into()), x, y, w, h)
                    }
                    "plugin" => {
                        let href = oz(ic, "href").unwrap_or("").trim_start_matches("./");
                        let uzanti = href.rsplit('.').next().unwrap_or("").to_lowercase();
                        match self.dosyalar.get(href) {
                            Some(bayt) if !href.is_empty() => {
                                let video = Medya::tur_bul(&uzanti).unwrap_or(true);
                                let poster = c.children().find(|d| ad(*d) == "image").and_then(|im| oz(im, "href")).and_then(|h| self.resim(h));
                                let dongu = ic.children().any(|p| ad(p) == "param" && oz(p, "name") == Some("Loop") && oz(p, "value") == Some("true"));
                                Nesne::yeni(Tur::Medya(Rc::new(Medya { bayt: bayt.as_slice().into(), uzanti, video, poster, oto: false, dongu })), x, y, w, h)
                            }
                            _ => {
                                self.uyarilar.push(tr("dışarıya bağlı ses/görüntü").into());
                                Nesne::yeni(Tur::Bilinmeyen(tr("Ses / görüntü").into()), x, y, w, h)
                            }
                        }
                    }
                    _ => return None,
                };
                n.don = don;
                if matches!(n.tur, Tur::Resim(..)) {
                    self.dolgu_cizgi_yalniz_cizgi(&o, &mut n);
                }
                Some(n)
            }
            "custom-shape" | "rect" | "ellipse" | "polygon" | "path" => {
                let geo = c.children().find(|d| ad(*d) == "enhanced-geometry");
                let tur = match ad(c) {
                    "rect" => Tur::Sekil(if oz(c, "corner-radius").is_some() { "roundRect" } else { "rect" }.into()),
                    "ellipse" => Tur::Sekil("ellipse".into()),
                    "polygon" => match cokgen_yolu(c) {
                        Some(s) => Tur::Ozel(s.into()),
                        None => Tur::Sekil("rect".into()),
                    },
                    "path" => match oz(c, "d").zip(oz(c, "viewBox")).and_then(|(d, v)| birim_yol(d, v)) {
                        Some(s) => Tur::Ozel(s.into()),
                        None => Tur::Sekil("rect".into()),
                    },
                    _ => geo.map_or(Tur::Sekil("rect".into()), geometri_turu),
                };
                let mut n = Nesne::yeni(tur, x, y, w, h);
                n.don = don;
                if let Some(g) = geo {
                    n.yatay_cevir = oz(g, "mirror-horizontal") == Some("true");
                    n.dikey_cevir = oz(g, "mirror-vertical") == Some("true");
                }
                self.dolgu_cizgi(&o, &mut n);
                let yazi = self.yazi(c, &o, aile, stil);
                if n.yazi_alabilir() {
                    n.yazi = Some(yazi);
                }
                n.yer = yer;
                Some(n)
            }
            "line" | "connector" => {
                let x1 = oz(c, "x1").and_then(emu).unwrap_or(0);
                let y1 = oz(c, "y1").and_then(emu).unwrap_or(0);
                let x2 = oz(c, "x2").and_then(emu).unwrap_or(0);
                let y2 = oz(c, "y2").and_then(emu).unwrap_or(0);
                let mut n = Nesne::yeni(Tur::Cizgi, x1.min(x2), y1.min(y2), (x2 - x1).abs(), (y2 - y1).abs());
                n.yatay_cevir = x2 < x1;
                n.dikey_cevir = y2 < y1;
                self.dolgu_cizgi(&o, &mut n);
                n.dolgu = None;
                n.cizgi = Some(n.cizgi.unwrap_or((0, 12_700)));
                Some(n)
            }
            _ => None,
        }
    }

    fn dolgu_cizgi_yalniz_cizgi(&self, o: &Ozellik, n: &mut Nesne) {
        let mut k = Nesne::yeni(Tur::Cizgi, 0, 0, 0, 0);
        self.dolgu_cizgi(o, &mut k);
        n.cizgi = k.cizgi;
    }

    fn arka(&self, o: &Ozellik) -> Option<Arka> {
        match o.get("d:fill").map(String::as_str) {
            Some("solid") | Some("gradient") => o.get("d:fill-color").and_then(|v| renk(v)).map(Arka::Renk),
            Some("bitmap") => o.get("d:fill-image-name").and_then(|a| self.st.dolgu_resimleri.get(a)).and_then(|y| self.resim(y)).map(Arka::Resim),
            Some("none") => Some(Arka::Renk(0xFFFFFF)),
            _ => None,
        }
    }
}

const TURLER: [(&str, &str); 22] = [
    ("rectangle", "rect"),
    ("round-rectangle", "roundRect"),
    ("ellipse", "ellipse"),
    ("circle", "ellipse"),
    ("isosceles-triangle", "triangle"),
    ("right-triangle", "rtTriangle"),
    ("diamond", "diamond"),
    ("pentagon", "pentagon"),
    ("hexagon", "hexagon"),
    ("octagon", "octagon"),
    ("star5", "star5"),
    ("right-arrow", "rightArrow"),
    ("left-arrow", "leftArrow"),
    ("up-arrow", "upArrow"),
    ("down-arrow", "downArrow"),
    ("chevron", "chevron"),
    ("round-rectangular-callout", "wedgeRoundRectCallout"),
    ("rectangular-callout", "wedgeRectCallout"),
    ("heart", "heart"),
    ("cross", "plus"),
    ("parallelogram", "parallelogram"),
    ("trapezoid", "trapezoid"),
];

fn geometri_turu(g: Node) -> Tur {
    let t = oz(g, "type").unwrap_or("rectangle");
    if let Some((_, p)) = TURLER.iter().find(|(o, _)| *o == t) {
        return Tur::Sekil((*p).into());
    }
    if let Some(p) = t.strip_prefix("ooxml-") {
        return Tur::Sekil(p.into());
    }
    if let (Some(d), Some(v)) = (oz(g, "enhanced-path"), oz(g, "viewBox")) {
        if let Some(s) = birim_yol(d, v) {
            return Tur::Ozel(s.into());
        }
    }
    Tur::Sekil("rect".into())
}

/// viewBox'lı mutlak yolu (M L C Z, N) birim kareye çevirir; desteklenmeyen
/// komut ya da formül varsa None.
fn birim_yol(d: &str, v: &str) -> Option<String> {
    if d.contains('?') || d.chars().any(|c| c.is_ascii_alphabetic() && !matches!(c, 'M' | 'L' | 'C' | 'Z' | 'N' | 'F' | 'S' | 'e')) {
        return None;
    }
    let v: Vec<f64> = v.split_whitespace().filter_map(|s| s.parse().ok()).collect();
    let [vx, vy, vw, vh] = v[..] else { return None };
    if vw <= 0.0 || vh <= 0.0 {
        return None;
    }
    let temiz: String = d.chars().map(|c| if matches!(c, 'N' | 'F' | 'S') { ' ' } else { c }).collect();
    let y = Yol::coz(&temiz).donustur(|x, y| ((x - vx) / vw, (y - vy) / vh));
    (!y.0.is_empty()).then(|| y.svg())
}

fn cokgen_yolu(c: Node) -> Option<String> {
    let noktalar: Vec<(f64, f64)> = oz(c, "points")?
        .split_whitespace()
        .filter_map(|p| {
            let (a, b) = p.split_once(',')?;
            Some((a.parse().ok()?, b.parse().ok()?))
        })
        .collect();
    let mut d = String::new();
    for (i, (x, y)) in noktalar.iter().enumerate() {
        d.push_str(&format!("{}{x} {y}", if i == 0 { 'M' } else { 'L' }));
    }
    d.push('Z');
    birim_yol(&d, oz(c, "viewBox")?)
}

fn zip_oku<R: Read + Seek>(r: R) -> Result<HashMap<String, Vec<u8>>, String> {
    let mut z = zip::ZipArchive::new(r).map_err(|e| trf("ODP paketi okunamadı: {}", &[&e]))?;
    let mut m = HashMap::new();
    for i in 0..z.len() {
        let mut f = z.by_index(i).map_err(|e| e.to_string())?;
        if f.is_dir() {
            continue;
        }
        let mut v = Vec::new();
        f.read_to_end(&mut v).map_err(|e| e.to_string())?;
        m.insert(f.name().to_string(), v);
    }
    Ok(m)
}

pub fn oku(bayt: &[u8]) -> Result<Okuma, String> {
    let dosyalar = zip_oku(std::io::Cursor::new(bayt))?;
    if dosyalar.get("META-INF/manifest.xml").is_some_and(|m| String::from_utf8_lossy(m).contains("encryption-data")) {
        return Err(tr("Bu sunum parolayla şifrelenmiş; Yazıt şifreli ODP sunumlarını henüz açamıyor.").into());
    }
    let metin = |a: &str| dosyalar.get(a).map(|b| String::from_utf8_lossy(b).into_owned());
    let icerik = metin("content.xml").ok_or(tr("content.xml yok: bu bir ODP dosyası değil"))?;
    let stiller_x = metin("styles.xml").unwrap_or_default();
    let cd = Document::parse(&icerik).map_err(|e| format!("content.xml bozuk: {e}"))?;
    let sd = Document::parse(&stiller_x).ok();
    let mut st = Stiller::default();
    if let Some(d) = &sd {
        st.isle(d);
    }
    st.isle(&cd);
    let mut o = Okuyucu { st: &st, dosyalar: &dosyalar, uyarilar: Vec::new(), sayfa_adlari: Vec::new() };
    let mut sunum = Sunum::default();
    let sunum_d = cd.descendants().find(|n| ad(*n) == "presentation").ok_or(tr("office:presentation yok: bu bir sunum değil"))?;
    o.sayfa_adlari = sunum_d.children().filter(|n| ad(*n) == "page").map(|p| oz(p, "name").unwrap_or("").to_string()).collect();
    // Alt bilgi bildirimleri: ad → metin (tarihte: sabit mi).
    let mut altbilgi_metni: HashMap<String, String> = HashMap::new();
    let mut tarihler: HashMap<String, (bool, String)> = HashMap::new();
    for d in sunum_d.children().filter(Node::is_element) {
        match ad(d) {
            "footer-decl" => {
                altbilgi_metni.insert(oz(d, "name").unwrap_or("").to_string(), d.descendants().filter(|n| n.is_text()).filter_map(|n| n.text()).collect());
            }
            "date-time-decl" => {
                tarihler.insert(oz(d, "name").unwrap_or("").to_string(), (oz(d, "source") == Some("fixed"), d.descendants().filter(|n| n.is_text()).filter_map(|n| n.text()).collect()));
            }
            _ => {}
        }
    }
    let mut asil_adi: Option<String> = None;
    let mut slayt_altbilgileri: Vec<Option<AltBilgi>> = Vec::new();
    let mut ilk = true;
    for sayfa in sunum_d.children().filter(|n| ad(*n) == "page") {
        let ana_ad = oz(sayfa, "master-page-name").unwrap_or("");
        let ana = st.ana_sayfalar.iter().find(|(a, _, _)| a == ana_ad).or(st.ana_sayfalar.first());
        if ilk {
            if let Some(&(w, h)) = ana.and_then(|(_, d, _)| st.duzenler.get(d)) {
                // cm yuvarlamasından gelen küçük farklar bilinen ölçülere oturtulur.
                let otur = |v: i64| [GENIS.0, GENIS.1, DORT_UC.0, 10_080_625, 5_670_550].into_iter().find(|k| (k - v).abs() < 1_000).unwrap_or(v);
                sunum.en = otur(w);
                sunum.boy = otur(h);
            }
            ilk = false;
        }
        let mut sl = Slayt::default();
        let sayfa_o = st.coz("drawing-page", oz_ns(sayfa, "draw", "style-name"));
        let ana_o = st.coz("drawing-page", ana.and_then(|(_, _, s)| s.as_deref()));
        sl.arka = o.arka(&sayfa_o).or_else(|| o.arka(&ana_o)).unwrap_or_default();
        if sayfa_o.get("d:visibility").is_some_and(|v| v == "hidden") {
            sl.gizli = true;
        }
        sl.gecis = gecis_oku(&sayfa_o);
        if sayfa_o.get("d:transition-type").is_some_and(|t| t == "automatic") {
            sl.otomatik = sayfa_o.get("d:duration").and_then(|d| iso_sure(d)).or(Some(0));
        }
        let ana_goster = sayfa_o.get("d:background-objects-visible").is_none_or(|v| v != "false");
        let ana_dugum = sd.as_ref().and_then(|d| d.descendants().find(|n| ad(*n) == "master-page" && oz(*n, "name") == ana.map(|a| a.0.as_str())));
        if asil_adi.is_none() {
            // İlk sayfanın ana sayfası sununun asıl slaydı olur.
            asil_adi = Some(ana.map(|a| a.0.clone()).unwrap_or_default());
            sunum.asil.arka = o.arka(&ana_o).unwrap_or_default();
            if let Some(m) = ana_dugum {
                o.nesneler(m, true, &mut sunum.asil.nesneler);
                for c in m.children().filter(Node::is_element) {
                    let yer = match oz(c, "class") {
                        Some("title") => YerTutucu::Baslik,
                        Some("outline") => YerTutucu::Icerik,
                        _ => continue,
                    };
                    let (x, y, w, h, _) = Okuyucu::konum(c);
                    let mut n = Nesne::yeni(Tur::Sekil("rect".into()), x, y, w, h);
                    n.yer = Some(yer);
                    if let Some(tb) = c.children().find(|d| ad(*d) == "text-box") {
                        let (aile, stil) = ("presentation", oz_ns(c, "presentation", "style-name"));
                        let mut yz = o.yazi(tb, &st.coz(aile, stil), aile, stil);
                        yz.paragraflar.truncate(1);
                        yz.paragraflar[0].dilimler.clear();
                        n.yazi = Some(yz);
                    }
                    sunum.asil.nesneler.push(n);
                }
            }
        }
        if asil_adi.as_deref() == ana.map(|a| a.0.as_str()) {
            sl.asil_gizle = !ana_goster;
        } else if ana_goster {
            if let Some(m) = ana_dugum {
                let mut v = Vec::new();
                o.nesneler(m, true, &mut v);
                sl.nesneler.extend(v);
            }
        }
        // Alt bilgi
        let goster = |a: &str| sayfa_o.get(a).is_some_and(|v| v == "true");
        let mut ab = AltBilgi::default();
        if goster("d:display-footer") {
            if let Some(m) = oz(sayfa, "use-footer-name").and_then(|n| altbilgi_metni.get(n)) {
                ab.altbilgi = !m.trim().is_empty();
                ab.metin = m.clone();
            }
        }
        if goster("d:display-date-time") {
            ab.tarih = true;
            if let Some((sabit, m)) = oz(sayfa, "use-date-time-name").and_then(|n| tarihler.get(n)) {
                ab.tarih_metni = if *sabit { m.clone() } else { String::new() };
            }
        }
        ab.numara = goster("d:display-page-number");
        slayt_altbilgileri.push(ab.var().then_some(ab));
        let taban = sl.nesneler.len();
        let mut kimlikler: Vec<Option<String>> = Vec::new();
        for c in sayfa.children().filter(Node::is_element) {
            if ad(c) == "notes" {
                if let Some(f) = c.descendants().find(|n| ad(*n) == "frame" && oz(*n, "class") == Some("notes")) {
                    sl.notlar = paragraf_metinleri(f);
                }
                continue;
            }
            if matches!(ad(c), "forms" | "par" | "seq" | "animations") {
                continue;
            }
            let mut v = Vec::new();
            if let Some(n) = o.nesne(c, &mut v) {
                v.push(n);
            }
            let k = oz(c, "id").map(String::from);
            kimlikler.extend(std::iter::repeat_n(k, v.len()));
            sl.nesneler.extend(v);
        }
        for (hedef, a) in animasyon_oku(sayfa) {
            let eslesen: Vec<usize> = kimlikler.iter().enumerate().filter(|(_, k)| k.as_deref() == Some(hedef.as_str())).map(|(i, _)| taban + i).collect();
            for (k, i) in eslesen.into_iter().enumerate() {
                let n = &mut sl.nesneler[i];
                if n.animler.iter().any(|x| x.sinif == a.sinif) {
                    continue;
                }
                n.animler.push(if k == 0 { a } else { Anim { tetik: Tetik::Birlikte, ..a } });
            }
        }
        sl.sirala();
        sunum.slaytlar.push(sl);
    }
    if sunum.slaytlar.is_empty() {
        sunum = Sunum { en: sunum.en, boy: sunum.boy, ..Sunum::yeni() };
    }
    if let Some(a) = slayt_altbilgileri.iter().flatten().next() {
        sunum.altbilgi = AltBilgi {
            baslikta_gizle: slayt_altbilgileri.first().is_some_and(Option::is_none) && sunum.slaytlar.first().is_some_and(super::ciz::baslik_slayti),
            ..a.clone()
        };
    }
    sunum.asil_kur();
    let mut uyarilar = o.uyarilar;
    uyarilar.sort();
    uyarilar.dedup();
    Ok(Okuma { sunum, uyarilar })
}

// ---------------------------------------------------------------- yazma

const KOK_NS: &str = r#"xmlns:office="urn:oasis:names:tc:opendocument:xmlns:office:1.0" xmlns:style="urn:oasis:names:tc:opendocument:xmlns:style:1.0" xmlns:text="urn:oasis:names:tc:opendocument:xmlns:text:1.0" xmlns:table="urn:oasis:names:tc:opendocument:xmlns:table:1.0" xmlns:draw="urn:oasis:names:tc:opendocument:xmlns:drawing:1.0" xmlns:fo="urn:oasis:names:tc:opendocument:xmlns:xsl-fo-compatible:1.0" xmlns:xlink="http://www.w3.org/1999/xlink" xmlns:dc="http://purl.org/dc/elements/1.1/" xmlns:meta="urn:oasis:names:tc:opendocument:xmlns:meta:1.0" xmlns:svg="urn:oasis:names:tc:opendocument:xmlns:svg-compatible:1.0" xmlns:presentation="urn:oasis:names:tc:opendocument:xmlns:presentation:1.0" xmlns:loext="urn:org:documentfoundation:names:experimental:office:xmlns:loext:1.0" xmlns:smil="urn:oasis:names:tc:opendocument:xmlns:smil-compatible:1.0" xmlns:anim="urn:oasis:names:tc:opendocument:xmlns:animation:1.0" xmlns:chart="urn:oasis:names:tc:opendocument:xmlns:chart:1.0" xmlns:script="urn:oasis:names:tc:opendocument:xmlns:script:1.0" xmlns:dom="http://www.w3.org/2001/xml-events" xmlns:number="urn:oasis:names:tc:opendocument:xmlns:datastyle:1.0" office:version="1.3""#;

/// Gömülü grafik nesnesinin content.xml'i (verileri yerel tabloda).
fn grafik_icerik(g: &Grafik, en: i64, boy: i64) -> String {
    let n = g.kategoriler.len();
    let pasta = g.tur == GrafikTur::Pasta;
    let mut st = String::new();
    let mut stil = |ad: &str, ic: String| st.push_str(&format!(r#"<style:style style:name="{ad}" style:family="chart">{ic}</style:style>"#));
    let yr = renk_s(g.yazi_rengi);
    stil("chG", r#"<style:graphic-properties draw:stroke="none" draw:fill="none"/>"#.into());
    stil("chT", format!(r#"<style:text-properties fo:font-size="18pt" fo:font-weight="bold" fo:color="{yr}"/>"#));
    stil("chL", format!(r#"<style:graphic-properties draw:stroke="none" draw:fill="none"/><style:text-properties fo:font-size="12pt" fo:color="{yr}"/>"#));
    stil("chP", format!(r#"<style:chart-properties chart:vertical="{}" chart:right-angled-axes="true"/>"#, if g.tur == GrafikTur::Cubuk { "true" } else { "false" }));
    stil("chA", format!(r##"<style:chart-properties chart:display-label="{}"/><style:graphic-properties svg:stroke-color="#bfbfbf"/><style:text-properties fo:font-size="12pt" fo:color="{yr}"/>"##, if pasta { "false" } else { "true" }));
    stil("chI", r##"<style:graphic-properties svg:stroke-color="#d9d9d9"/>"##.into());
    for (i, sr) in g.seriler.iter().enumerate() {
        let r = renk_s(sr.renk);
        let ic = if g.tur == GrafikTur::Cizgi {
            format!(r#"<style:chart-properties chart:symbol-type="named-symbol" chart:symbol-name="circle" chart:symbol-width="0.2cm" chart:symbol-height="0.2cm"/><style:graphic-properties draw:stroke="solid" svg:stroke-width="0.079cm" svg:stroke-color="{r}" draw:fill-color="{r}"/>"#)
        } else {
            format!(r#"<style:graphic-properties draw:stroke="none" draw:fill="solid" draw:fill-color="{r}"/>"#)
        };
        stil(&format!("chS{i}"), ic);
    }
    if pasta {
        for i in 0..n {
            stil(&format!("chD{i}"), format!(r##"<style:graphic-properties draw:stroke="solid" svg:stroke-color="#ffffff" draw:fill="solid" draw:fill-color="{}"/>"##, renk_s(g.dilim_rengi(i))));
        }
    }
    let sinif = match g.tur {
        GrafikTur::Sutun | GrafikTur::Cubuk => "chart:bar",
        GrafikTur::Cizgi => "chart:line",
        GrafikTur::Pasta => "chart:circle",
    };
    let ns = if pasta { g.seriler.len().min(1) } else { g.seriler.len() };
    let son_sutun = super::pptx::sutun_harfi(ns.max(1));
    let mut govde = String::new();
    if !g.baslik.is_empty() {
        govde.push_str(&format!(r#"<chart:title chart:style-name="chT"><text:p>{}</text:p></chart:title>"#, kac(&g.baslik)));
    }
    if g.gosterge {
        govde.push_str(r#"<chart:legend chart:legend-position="bottom" chart:style-name="chL"/>"#);
    }
    govde.push_str(&format!(
        r#"<chart:plot-area chart:style-name="chP" table:cell-range-address="local-table.$A$1:.${son_sutun}${}" chart:data-source-has-labels="both"><chart:axis chart:dimension="x" chart:name="primary-x" chart:style-name="chA"><chart:categories table:cell-range-address="local-table.$A$2:.$A${}"/></chart:axis><chart:axis chart:dimension="y" chart:name="primary-y" chart:style-name="chA">{}</chart:axis>"#,
        n + 1,
        n + 1,
        if pasta { "" } else { r#"<chart:grid chart:class="major" chart:style-name="chI"/>"# }
    ));
    for i in 0..ns {
        let h = super::pptx::sutun_harfi(i + 1);
        govde.push_str(&format!(r#"<chart:series chart:style-name="chS{i}" chart:class="{sinif}" chart:values-cell-range-address="local-table.${h}$2:.${h}${}" chart:label-cell-address="local-table.${h}$1">"#, n + 1));
        if pasta {
            for k in 0..n {
                govde.push_str(&format!(r#"<chart:data-point chart:style-name="chD{k}"/>"#));
            }
        } else if n > 0 {
            govde.push_str(&format!(r#"<chart:data-point chart:repeated="{n}"/>"#));
        }
        govde.push_str("</chart:series>");
    }
    govde.push_str(r#"<chart:wall chart:style-name="chG"/><chart:floor chart:style-name="chG"/></chart:plot-area>"#);
    // Yerel veri tablosu
    let hucre_m = |m: &str| format!(r#"<table:table-cell office:value-type="string"><text:p>{}</text:p></table:table-cell>"#, kac(m));
    govde.push_str(&format!(r#"<table:table table:name="local-table"><table:table-header-columns><table:table-column/></table:table-header-columns><table:table-columns><table:table-column table:number-columns-repeated="{}"/></table:table-columns><table:table-header-rows><table:table-row><table:table-cell><text:p/></table:table-cell>"#, ns.max(1)));
    for sr in g.seriler.iter().take(ns) {
        govde.push_str(&hucre_m(&sr.ad));
    }
    govde.push_str("</table:table-row></table:table-header-rows><table:table-rows>");
    for (c, k) in g.kategoriler.iter().enumerate() {
        govde.push_str("<table:table-row>");
        govde.push_str(&hucre_m(k));
        for sr in g.seriler.iter().take(ns) {
            let v = sr.degerler.get(c).copied().unwrap_or(0.0);
            govde.push_str(&format!(r#"<table:table-cell office:value-type="float" office:value="{v}"><text:p>{}</text:p></table:table-cell>"#, super::ciz::sayi_yazisi(v)));
        }
        govde.push_str("</table:table-row>");
    }
    govde.push_str("</table:table-rows></table:table>");
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?><office:document-content {KOK_NS}><office:automatic-styles>{st}</office:automatic-styles><office:body><office:chart><chart:chart svg:width="{}" svg:height="{}" chart:class="{sinif}" chart:style-name="chG">{govde}</chart:chart></office:chart></office:body></office:document-content>"#,
        cm(en),
        cm(boy)
    )
}

fn animasyon_xml(sl: &Slayt, kimlik: &[Option<String>]) -> String {
    let adimlar: Vec<Adim> = sl
        .adimlar()
        .into_iter()
        .map(|a| Adim { ogeler: a.ogeler.into_iter().filter(|o| kimlik.get(o.nesne).is_some_and(Option::is_some)).collect(), ..a })
        .filter(|a| !a.ogeler.is_empty())
        .collect();
    if adimlar.is_empty() {
        return String::new();
    }
    let sn = |ms: u32| format!("{}s", ms as f64 / 1000.0);
    let mut s = String::from(r#"<anim:par presentation:node-type="timing-root"><anim:seq presentation:node-type="main-sequence">"#);
    for adim in &adimlar {
        s.push_str(&format!(r#"<anim:par smil:begin="{}">"#, if adim.oto { "0s" } else { "next" }));
        for o in &adim.ogeler {
            let g = o.anim;
            let id = kimlik[o.nesne].clone().unwrap_or_default();
            let d = sn(g.sure.max(1));
            let son = sn(g.sure.max(1).saturating_sub(1));
            let gorunurluk = |bas: &str, deger: &str| format!(r#"<anim:set smil:begin="{bas}" smil:dur="0.001s" smil:fill="hold" smil:targetElement="{id}" smil:attributeName="visibility" smil:to="{deger}"/>"#);
            let solma = |mod_: &str| format!(r#"<anim:transitionFilter smil:dur="{d}" smil:targetElement="{id}" smil:type="fade" smil:subtype="crossfade"{mod_}/>"#);
            let canlan = |a: &str, v: &str| format!(r#"<anim:animate smil:dur="{d}" smil:fill="hold" smil:targetElement="{id}" smil:attributeName="{a}" smil:values="{v}" smil:keyTimes="0;1" presentation:additive="base"/>"#);
            let donus = |by: &str, dur: String, ek: &str| format!(r#"<anim:animateTransform smil:dur="{dur}" smil:fill="hold" smil:targetElement="{id}" svg:type="rotate" smil:by="{by}"{ek}/>"#);
            let (sinif, preset, alt, ic) = match (g.sinif, g.efekt) {
                (AnimSinif::Giris, Efekt::Solma) => ("entrance", "ooo-entrance-fade-in", "", format!("{}{}", gorunurluk("0s", "visible"), solma(""))),
                (AnimSinif::Giris, Efekt::Ucarak) => ("entrance", "ooo-entrance-fly-in", r#" presentation:preset-sub-type="from-bottom""#, format!("{}{}{}", gorunurluk("0s", "visible"), canlan("x", "x;x"), canlan("y", "1+height/2;y"))),
                (AnimSinif::Giris, Efekt::Yakinlas) => ("entrance", "ooo-entrance-zoom", r#" presentation:preset-sub-type="in""#, format!("{}{}{}{}", gorunurluk("0s", "visible"), canlan("width", "0;width"), canlan("height", "0;height"), solma(""))),
                (AnimSinif::Giris, _) => ("entrance", "ooo-entrance-appear", "", gorunurluk("0s", "visible")),
                (AnimSinif::Cikis, Efekt::Solma) => ("exit", "ooo-exit-fade-out", "", format!("{}{}", solma(r#" smil:mode="out""#), gorunurluk(&son, "hidden"))),
                (AnimSinif::Cikis, Efekt::Ucarak) => ("exit", "ooo-exit-fly-out", r#" presentation:preset-sub-type="from-bottom""#, format!("{}{}{}", canlan("x", "x;x"), canlan("y", "y;1+height/2"), gorunurluk(&son, "hidden"))),
                (AnimSinif::Cikis, Efekt::Yakinlas) => ("exit", "ooo-exit-zoom", r#" presentation:preset-sub-type="out""#, format!("{}{}{}{}", canlan("width", "width;0"), canlan("height", "height;0"), solma(r#" smil:mode="out""#), gorunurluk(&son, "hidden"))),
                (AnimSinif::Cikis, _) => ("exit", "ooo-exit-disappear", "", gorunurluk("0s", "hidden")),
                (_, Efekt::Don) => ("emphasis", "ooo-emphasis-spin", "", donus("360", d.clone(), "")),
                (_, Efekt::Salla) => ("emphasis", "ooo-emphasis-teeter", "", donus("6", sn((g.sure / 4).max(1)), r#" smil:autoReverse="true" smil:repeatCount="2""#)),
                (_, Efekt::Yanip) => (
                    "emphasis",
                    "ooo-emphasis-blink",
                    "",
                    format!(r#"<anim:set smil:dur="{}" smil:autoReverse="true" smil:repeatCount="3" smil:targetElement="{id}" smil:attributeName="visibility" smil:to="hidden"/>"#, sn((g.sure / 6).max(1))),
                ),
                (_, _) => (
                    "emphasis",
                    "ooo-emphasis-pulse",
                    "",
                    format!(r#"<anim:animateTransform smil:dur="{}" smil:autoReverse="true" smil:fill="hold" smil:targetElement="{id}" svg:type="scale" smil:to="1.1,1.1"/>"#, sn((g.sure / 2).max(1))),
                ),
            };
            let tur = match g.tetik {
                Tetik::Tik if !adim.oto => "on-click",
                Tetik::Sonra | Tetik::Tik => "after-previous",
                Tetik::Birlikte => "with-previous",
            };
            s.push_str(&format!(
                r#"<anim:par smil:begin="{}"><anim:par smil:begin="{}" smil:fill="hold" presentation:node-type="{tur}" presentation:preset-class="{sinif}" presentation:preset-id="{preset}"{alt}>{ic}</anim:par></anim:par>"#,
                sn(o.bas - g.gecikme),
                sn(g.gecikme)
            ));
        }
        s.push_str("</anim:par>");
    }
    s.push_str("</anim:seq></anim:par>");
    s
}

fn renk_s(r: u32) -> String {
    format!("#{r:06x}")
}

fn pt(punto: u32) -> String {
    let v = punto as f64 / 100.0;
    if v.fract() == 0.0 { format!("{v:.0}pt") } else { format!("{v}pt") }
}

#[derive(Default)]
struct Yazici {
    otomatik: String,
    sayac: HashMap<&'static str, u32>,
    /// Aynı özellikli stiller paylaşılır: (önek, özellik dizgisi) → ad.
    ortak: HashMap<(String, String), String>,
    resimler: Vec<(usize, String, Rc<Resim>)>,
    dolgu_resimleri: Vec<(String, String)>,
    /// Gömülü nesneler: (dizin, content.xml, tür).
    nesne_dosyalari: Vec<(String, String, &'static str)>,
    /// Ses ve video dosyaları.
    ortam: Vec<(usize, String, Rc<Medya>)>,
    /// Stil adlarının öneki (asıl sayfa stilleri styles.xml'de ayrı adlarla).
    on: &'static str,
    /// Yazılan slayt ve slayt sayısı (göreli bağlantılar için).
    slayt: usize,
    slayt_sayisi: usize,
}

impl Yazici {
    fn stil(&mut self, onek: &'static str, aile: &str, ic: String) -> String {
        if let Some(a) = self.ortak.get(&(onek.to_string(), ic.clone())) {
            return a.clone();
        }
        let n = self.sayac.entry(onek).or_insert(0);
        *n += 1;
        let ad = format!("{}{onek}{n}", self.on);
        self.otomatik.push_str(&format!(r#"<style:style style:name="{ad}" style:family="{aile}">{ic}</style:style>"#));
        self.ortak.insert((onek.to_string(), ic), ad.clone());
        ad
    }

    fn ortam_yolu(&mut self, m: &Rc<Medya>) -> String {
        let a = Rc::as_ptr(m) as usize;
        if let Some((_, y, _)) = self.ortam.iter().find(|(k, _, _)| *k == a) {
            return y.clone();
        }
        let y = format!("Media/ortam{}.{}", self.ortam.len() + 1, m.uzanti);
        self.ortam.push((a, y.clone(), m.clone()));
        y
    }

    /// Bağlantının adresi (slaytlar "#Slayt N" sayfa adıyla).
    fn kopru_href(&self, k: &Kopru) -> String {
        match k {
            Kopru::Adres(a) => a.to_string(),
            k => format!("#Slayt {}", k.hedef(self.slayt, self.slayt_sayisi.max(1)).unwrap_or(0) + 1),
        }
    }

    /// Nesneye dokununca yapılacak iş.
    fn olay_xml(&self, k: &Kopru) -> String {
        let (eylem, href) = match k {
            Kopru::Ilk => ("first-page", None),
            Kopru::Son => ("last-page", None),
            Kopru::Onceki => ("previous-page", None),
            Kopru::Sonraki => ("next-page", None),
            k => ("show", Some(self.kopru_href(k))),
        };
        let href = href.map_or(String::new(), |h| format!(r#" xlink:href="{}" xlink:type="simple""#, kac(&h)));
        format!(r#"<office:event-listeners><presentation:event-listener script:event-name="dom:click" presentation:action="{eylem}"{href}/></office:event-listeners>"#)
    }

    fn resim_yolu(&mut self, r: &Rc<Resim>) -> String {
        let a = Rc::as_ptr(r) as usize;
        if let Some((_, y, _)) = self.resimler.iter().find(|(k, _, _)| *k == a) {
            return y.clone();
        }
        let y = format!("Pictures/resim{}.{}", self.resimler.len() + 1, if r.uzanti == "jpeg" { "jpg" } else { &r.uzanti });
        self.resimler.push((a, y.clone(), r.clone()));
        y
    }

    fn metin_ozellik(b: &Bicim) -> String {
        let mut s = format!(r#"<style:text-properties fo:font-size="{0}" style:font-size-asian="{0}" style:font-size-complex="{0}" fo:color="{1}" fo:font-weight="{2}" style:font-weight-asian="{2}" style:font-weight-complex="{2}" fo:font-style="{3}" style:font-style-asian="{3}" style:font-style-complex="{3}""#,
            pt(b.punto), renk_s(b.renk), if b.kalin { "bold" } else { "normal" }, if b.italik { "italic" } else { "normal" });
        s.push_str(&format!(r#" style:text-underline-style="{}""#, if b.alti { "solid" } else { "none" }));
        if b.alti {
            s.push_str(r#" style:text-underline-width="auto" style:text-underline-color="font-color""#);
        }
        s.push_str(&format!(r#" style:text-line-through-style="{}""#, if b.ustu { "solid" } else { "none" }));
        if let Some(f) = &b.yazi_tipi {
            s.push_str(&format!(r#" fo:font-family="'{}'""#, kac(f)));
        }
        s.push_str("/>");
        s
    }

    fn paragraf_stili(&mut self, p: &Paragraf) -> String {
        let hiza = match p.hiza {
            Hiza::Sol => "start",
            Hiza::Orta => "center",
            Hiza::Sag => "end",
            Hiza::IkiYana => "justify",
        };
        let ic = format!(
            r#"<style:paragraph-properties fo:text-align="{hiza}" fo:margin-left="{}" fo:margin-right="0cm" fo:text-indent="{}" fo:margin-top="{}" fo:margin-bottom="{}" fo:line-height="{}%"/>{}"#,
            cm(p.sol),
            cm(-p.asili),
            cm(p.once),
            cm(p.sonra),
            (p.aralik * 100.0).round(),
            Self::metin_ozellik(p.bicim())
        );
        self.stil("P", "paragraph", ic)
    }

    fn liste_stili(&mut self, im: char) -> String {
        let anahtar = format!("liste:{im}");
        if let Some(a) = self.ortak.get(&("L".into(), anahtar.clone())) {
            return a.clone();
        }
        let n = self.sayac.entry("L").or_insert(0);
        *n += 1;
        let ad = format!("{}L{n}", self.on);
        let mut s = format!(r#"<text:list-style style:name="{ad}">"#);
        for d in 1..=9 {
            let ozl = r#"<style:list-level-properties text:list-level-position-and-space-mode="label-alignment"><style:list-level-label-alignment text:label-followed-by="listtab"/></style:list-level-properties>"#;
            if im == '#' {
                s.push_str(&format!(r#"<text:list-level-style-number text:level="{d}" style:num-suffix="." style:num-format="1">{ozl}</text:list-level-style-number>"#));
            } else {
                s.push_str(&format!(r#"<text:list-level-style-bullet text:level="{d}" text:bullet-char="{}">{ozl}</text:list-level-style-bullet>"#, kac(&im.to_string())));
            }
        }
        s.push_str("</text:list-style>");
        self.otomatik.push_str(&s);
        self.ortak.insert(("L".into(), anahtar), ad.clone());
        ad
    }

    fn metin_xml(&mut self, y: &Yazi) -> String {
        let mut s = String::new();
        for p in &y.paragraflar {
            let ps = self.paragraf_stili(p);
            let mut ic = String::new();
            for d in &p.dilimler {
                let ts = self.stil("T", "text", Self::metin_ozellik(&d.bicim));
                let mut m = String::new();
                for (i, satir) in d.metin.split('\n').enumerate() {
                    if i > 0 {
                        m.push_str("<text:line-break/>");
                    }
                    // Ardışık boşluklar text:s ile korunur.
                    let mut onceki_bosluk = true;
                    for ch in satir.chars() {
                        match ch {
                            '\t' => m.push_str("<text:tab/>"),
                            ' ' if onceki_bosluk => m.push_str("<text:s/>"),
                            c => m.push_str(&kac(&c.to_string())),
                        }
                        onceki_bosluk = ch == ' ';
                    }
                }
                let span = format!(r#"<text:span text:style-name="{ts}">{m}</text:span>"#);
                match &d.bicim.kopru {
                    Some(k) => ic.push_str(&format!(r#"<text:a xlink:type="simple" xlink:href="{}">{span}</text:a>"#, kac(&self.kopru_href(k)))),
                    None => ic.push_str(&span),
                }
            }
            let para = format!(r#"<text:p text:style-name="{ps}">{ic}</text:p>"#);
            match p.madde {
                Some(im) => {
                    let ls = self.liste_stili(im);
                    let d = p.duzey as usize;
                    s.push_str(&format!(r#"<text:list text:style-name="{ls}">"#));
                    s.push_str(&"<text:list-item><text:list>".repeat(d));
                    s.push_str(&format!("<text:list-item>{para}</text:list-item>"));
                    s.push_str(&"</text:list></text:list-item>".repeat(d));
                    s.push_str("</text:list>");
                }
                None => s.push_str(&para),
            }
        }
        s
    }

    fn grafik_ozellik(&mut self, n: &Nesne, y: Option<&Yazi>) -> String {
        let mut s = String::from("<style:graphic-properties");
        match n.dolgu {
            Some(r) => s.push_str(&format!(r#" draw:fill="solid" draw:fill-color="{}""#, renk_s(r))),
            None => s.push_str(r#" draw:fill="none""#),
        }
        match n.cizgi {
            Some((r, w)) => s.push_str(&format!(r#" draw:stroke="solid" svg:stroke-color="{}" svg:stroke-width="{}""#, renk_s(r), cm(w))),
            None => s.push_str(r#" draw:stroke="none""#),
        }
        if let Some(y) = y {
            let dikey = match y.dikey {
                Dikey::Ust => "top",
                Dikey::Orta => "middle",
                Dikey::Alt => "bottom",
            };
            s.push_str(&format!(
                r#" draw:textarea-vertical-align="{dikey}" draw:textarea-horizontal-align="justify" fo:padding-left="{}" fo:padding-top="{}" fo:padding-right="{}" fo:padding-bottom="{}" draw:auto-grow-height="false" draw:auto-grow-width="false" fo:wrap-option="{}""#,
                cm(y.bosluk[0]),
                cm(y.bosluk[1]),
                cm(y.bosluk[2]),
                cm(y.bosluk[3]),
                if y.sar { "wrap" } else { "no-wrap" }
            ));
            if y.olcek < 0.999 {
                s.push_str(r#" draw:fit-to-size="false" style:shrink-to-fit="true""#);
            }
        }
        s.push_str("/>");
        s
    }

    /// svg:x/y ya da döndürmeli draw:transform.
    fn konum(n: &Nesne) -> String {
        let (w, h) = (n.en.max(0), n.boy.max(0));
        if n.don == 0.0 {
            return format!(r#"svg:x="{}" svg:y="{}" svg:width="{}" svg:height="{}""#, cm(n.x), cm(n.y), cm(w), cm(h));
        }
        let aci = -n.don.to_radians();
        let (s, c) = aci.sin_cos();
        let (hw, hh) = (w as f64 / 2.0, h as f64 / 2.0);
        let (cx, cy) = (n.x as f64 + hw, n.y as f64 + hh);
        let tx = cx - (hw * c + hh * s);
        let ty = cy - (-hw * s + hh * c);
        format!(r#"svg:width="{}" svg:height="{}" draw:transform="rotate ({aci:.6}) translate ({} {})""#, cm(w), cm(h), cm(tx.round() as i64), cm(ty.round() as i64))
    }

    fn nesne(&mut self, n: &Nesne, kayip: &mut Vec<String>) -> String {
        let mut x = self.nesne_ic(n, kayip);
        if let (Some(k), Some(i)) = (&n.kopru, x.rfind("</")) {
            let olay = self.olay_xml(k);
            x.insert_str(i, &olay);
        }
        x
    }

    fn nesne_ic(&mut self, n: &Nesne, kayip: &mut Vec<String>) -> String {
        let konum = Self::konum(n);
        match &n.tur {
            Tur::Sekil(p) if n.yazi.is_some() && &**p == "rect" && n.dolgu.is_none() && n.cizgi.is_none() && n.yer.is_some() => {
                let y = n.yazi.as_ref().unwrap();
                let g = self.grafik_ozellik(n, Some(y));
                let gs = self.stil("pr", "presentation", g);
                let sinif = match n.yer {
                    Some(YerTutucu::Baslik) => "title",
                    Some(YerTutucu::AltBaslik) => "subtitle",
                    _ => "outline",
                };
                let bos = if y.bos_mu() { r#" presentation:placeholder="true""# } else { "" };
                let metin = if y.bos_mu() { String::new() } else { self.metin_xml(y) };
                // Boş yer tutucunun biçimi ilk paragrafın stilinde saklanır.
                let metin = if metin.is_empty() { self.metin_xml(&Yazi { paragraflar: vec![y.paragraflar[0].clone()], ..y.clone() }) } else { metin };
                format!(r#"<draw:frame presentation:style-name="{gs}" draw:layer="layout" {konum} presentation:class="{sinif}"{bos} presentation:user-transformed="true"><draw:text-box>{metin}</draw:text-box></draw:frame>"#)
            }
            Tur::Sekil(_) | Tur::Ozel(_) => {
                let y = n.yazi.clone().unwrap_or_default();
                let g = self.grafik_ozellik(n, Some(&y));
                let gs = self.stil("gr", "graphic", g);
                let (tur, yol) = match &n.tur {
                    Tur::Sekil(p) => {
                        let t = TURLER.iter().find(|(_, x)| *x == &**p).map(|(o, _)| o.to_string()).unwrap_or(format!("ooxml-{p}"));
                        (t, sekil::yol(p, 21_600.0, 21_600.0))
                    }
                    Tur::Ozel(s) => ("non-primitive".to_string(), Yol::coz(s).donustur(|a, b| (a * 21_600.0, b * 21_600.0))),
                    _ => unreachable!(),
                };
                let mut d = String::new();
                for k in &yol.0 {
                    let r = |v: f64| v.round() as i64;
                    match *k {
                        Komut::M(x, y) => d.push_str(&format!("M {} {} ", r(x), r(y))),
                        Komut::L(x, y) => d.push_str(&format!("L {} {} ", r(x), r(y))),
                        Komut::C(a, b, c, e, x, y) => d.push_str(&format!("C {} {} {} {} {} {} ", r(a), r(b), r(c), r(e), r(x), r(y))),
                        Komut::Z => d.push_str("Z "),
                    }
                }
                d.push('N');
                let ayna = format!(
                    "{}{}",
                    if n.yatay_cevir { r#" draw:mirror-horizontal="true""# } else { "" },
                    if n.dikey_cevir { r#" draw:mirror-vertical="true""# } else { "" }
                );
                let sinif = match n.yer {
                    Some(YerTutucu::Baslik) => r#" presentation:class="title""#,
                    Some(YerTutucu::AltBaslik) => r#" presentation:class="subtitle""#,
                    Some(YerTutucu::Icerik) => r#" presentation:class="outline""#,
                    None => "",
                };
                let metin = if y.bos_mu() { String::new() } else { self.metin_xml(&y) };
                let metin = if metin.is_empty() { self.metin_xml(&Yazi { paragraflar: vec![y.paragraflar[0].clone()], ..y.clone() }) } else { metin };
                format!(
                    r#"<draw:custom-shape draw:style-name="{gs}" draw:layer="layout" {konum}{sinif}>{metin}<draw:enhanced-geometry svg:viewBox="0 0 21600 21600" draw:type="{tur}"{ayna} draw:enhanced-path="{d}"/></draw:custom-shape>"#
                )
            }
            Tur::Cizgi => {
                let f = sekil::yerlestir(n.x as f64, n.y as f64, n.en as f64, n.boy as f64, n.don, n.yatay_cevir, n.dikey_cevir);
                let (x1, y1) = f(0.0, 0.0);
                let (x2, y2) = f(n.en as f64, n.boy as f64);
                let g = self.grafik_ozellik(&Nesne { dolgu: None, cizgi: Some(n.cizgi.unwrap_or((0, 12_700))), ..n.clone() }, None);
                let gs = self.stil("gr", "graphic", g);
                let r = |v: f64| cm(v.round() as i64);
                format!(r#"<draw:line draw:style-name="{gs}" draw:layer="layout" svg:x1="{}" svg:y1="{}" svg:x2="{}" svg:y2="{}"><text:p/></draw:line>"#, r(x1), r(y1), r(x2), r(y2))
            }
            Tur::Resim(r, kirp) => {
                let yol = self.resim_yolu(r);
                let mut g = self.grafik_ozellik(&Nesne { dolgu: None, ..n.clone() }, None);
                if kirp.iter().any(|v| *v != 0.0) {
                    // fo:clip: üst, sağ, alt, sol — resmin kendi ölçüsünde.
                    if let Some((pw, ph)) = r.olcu() {
                        let (w, h) = (pw as f64 * 9_525.0, ph as f64 * 9_525.0);
                        let k = |v: f64, t: f64| cm((v * t).round() as i64);
                        g = g.replacen("/>", &format!(r#" fo:clip="rect({}, {}, {}, {})"/>"#, k(kirp[1], h), k(kirp[2], w), k(kirp[3], h), k(kirp[0], w)), 1);
                    }
                }
                let gs = self.stil("gr", "graphic", g);
                format!(r#"<draw:frame draw:style-name="{gs}" draw:layer="layout" {konum}><draw:image xlink:href="{yol}" xlink:type="simple" xlink:show="embed" xlink:actuate="onLoad"><text:p/></draw:image></draw:frame>"#)
            }
            Tur::Tablo(t) => {
                let mut s = format!(r#"<draw:frame draw:layer="layout" {konum}><table:table>"#);
                for w in &t.sutunlar {
                    let cs = self.stil("co", "table-column", format!(r#"<style:table-column-properties style:column-width="{}"/>"#, cm(*w)));
                    s.push_str(&format!(r#"<table:table-column table:style-name="{cs}"/>"#));
                }
                for (h, hucreler) in &t.satirlar {
                    let rs = self.stil("ro", "table-row", format!(r#"<style:table-row-properties style:row-height="{}"/>"#, cm(*h)));
                    s.push_str(&format!(r#"<table:table-row table:style-name="{rs}">"#));
                    for i in 0..t.sutunlar.len() {
                        let hc = hucreler.get(i).cloned().unwrap_or_default();
                        if hc.ortulu {
                            s.push_str("<table:covered-table-cell/>");
                            continue;
                        }
                        let dolgu = match hc.dolgu {
                            Some(r) => format!(r#"<style:graphic-properties draw:fill="solid" draw:fill-color="{}"/>"#, renk_s(r)),
                            None => r#"<style:graphic-properties draw:fill="none"/>"#.into(),
                        };
                        let kenar = match t.kenar {
                            Some((r, w)) => format!(r#"<style:paragraph-properties fo:border="{}pt solid {}"/>"#, (w as f64 / EMU_PT * 100.0).round() / 100.0, renk_s(r)),
                            None => r#"<style:paragraph-properties fo:border="none"/>"#.into(),
                        };
                        let hs = self.stil("ce", "table-cell", format!("{dolgu}{kenar}"));
                        let m = self.metin_xml(&hc.yazi);
                        let kapsam = match hc.birlesik {
                            Some((rs, cs)) => format!(r#" table:number-rows-spanned="{rs}" table:number-columns-spanned="{cs}""#),
                            None => String::new(),
                        };
                        s.push_str(&format!(r#"<table:table-cell table:style-name="{hs}"{kapsam}>{m}</table:table-cell>"#));
                    }
                    s.push_str("</table:table-row>");
                }
                s.push_str("</table:table></draw:frame>");
                s
            }
            Tur::Grafik(g) => {
                let dizin = format!("Object {}", self.nesne_dosyalari.len() + 1);
                self.nesne_dosyalari.push((dizin.clone(), grafik_icerik(g, n.en, n.boy), "application/vnd.oasis.opendocument.chart"));
                format!(r#"<draw:frame draw:layer="layout" {konum}><draw:object xlink:href="./{dizin}" xlink:type="simple" xlink:show="embed" xlink:actuate="onLoad"/></draw:frame>"#)
            }
            Tur::Grup(_) => {
                let mut x = String::from(r#"<draw:g>"#);
                for c in n.grup_cocuklari() {
                    x.push_str(&self.nesne(&c, kayip));
                }
                x.push_str("</draw:g>");
                x
            }
            Tur::Medya(m) => {
                let yol = self.ortam_yolu(m);
                let poster = m.poster.as_ref().map(|r| self.resim_yolu(r));
                let mut x = format!(
                    r#"<draw:frame draw:layer="layout" {konum}><draw:plugin xlink:href="{yol}" xlink:type="simple" xlink:show="embed" xlink:actuate="onLoad" draw:mime-type="application/vnd.sun.star.media"><draw:param draw:name="Loop" draw:value="{}"/><draw:param draw:name="Mute" draw:value="false"/><draw:param draw:name="VolumeDB" draw:value="0"/><draw:param draw:name="Zoom" draw:value="fit"/></draw:plugin>"#,
                    m.dongu
                );
                if let Some(p) = poster {
                    x.push_str(&format!(r#"<draw:image xlink:href="{p}" xlink:type="simple" xlink:show="embed" xlink:actuate="onLoad"/>"#));
                }
                x.push_str("</draw:frame>");
                x
            }
            Tur::Denklem(d) => {
                let dizin = format!("Object {}", self.nesne_dosyalari.len() + 1);
                let belge = crate::denklem::mathml_belge(&d.metin).replacen("<semantics><mrow>", &format!(r#"<semantics><mrow mathcolor="{}" mathsize="{}">"#, renk_s(d.renk), pt(d.punto)), 1);
                self.nesne_dosyalari.push((dizin.clone(), belge, "application/vnd.oasis.opendocument.formula"));
                let resim = self.resim_yolu(&super::pptx::denklem_png(d));
                format!(r#"<draw:frame draw:layer="layout" {konum}><draw:object xlink:href="./{dizin}" xlink:type="simple" xlink:show="embed" xlink:actuate="onLoad"/><draw:image xlink:href="{resim}" xlink:type="simple" xlink:show="embed" xlink:actuate="onLoad"/></draw:frame>"#)
            }
            Tur::Bilinmeyen(ad) => {
                kayip.push(ad.split(" —").next().unwrap_or(ad).to_lowercase());
                String::new()
            }
        }
    }

    fn sayfa_stili(&mut self, sl: &Slayt, gosterim: [bool; 3]) -> String {
        let mut ic = format!(
            r#"<style:drawing-page-properties presentation:background-visible="true" presentation:background-objects-visible="{}" presentation:display-date-time="{}" presentation:display-footer="{}" presentation:display-page-number="{}""#,
            !sl.asil_gizle,
            gosterim[0],
            gosterim[1],
            gosterim[2]
        );
        match &sl.arka {
            Arka::Renk(r) => ic.push_str(&format!(r#" draw:fill="solid" draw:fill-color="{}""#, renk_s(*r))),
            Arka::Resim(r) => {
                let yol = self.resim_yolu(r);
                let ad = match self.dolgu_resimleri.iter().find(|(_, y)| *y == yol) {
                    Some((a, _)) => a.clone(),
                    None => {
                        let a = format!("Arka{}", self.dolgu_resimleri.len() + 1);
                        self.dolgu_resimleri.push((a.clone(), yol));
                        a
                    }
                };
                ic.push_str(&format!(r#" draw:fill="bitmap" draw:fill-image-name="{ad}" style:repeat="stretch" draw:background-size="full""#));
            }
        }
        if sl.gizli {
            ic.push_str(r#" presentation:visibility="hidden""#);
        }
        if let Some(g) = &sl.gecis {
            let (tur, alt) = match g.tur {
                GecisTur::Solma => ("fade", "crossfade"),
                GecisTur::Itme => ("pushWipe", "fromRight"),
                GecisTur::Ortme => ("slideWipe", "fromRight"),
                GecisTur::Silme => ("barWipe", "leftToRight"),
                GecisTur::Bolme => ("barnDoorWipe", "vertical"),
            };
            let hiz = if g.sure <= 500 {
                "fast"
            } else if g.sure <= 900 {
                "medium"
            } else {
                "slow"
            };
            ic.push_str(&format!(r#" presentation:transition-speed="{hiz}" smil:type="{tur}" smil:subtype="{alt}" smil:dur="{}s""#, g.sure as f64 / 1000.0));
        }
        if let Some(ms) = sl.otomatik {
            ic.push_str(&format!(r#" presentation:transition-type="automatic" presentation:duration="PT{}S""#, ms as f64 / 1000.0));
        }
        ic.push_str("/>");
        self.stil("dp", "drawing-page", ic)
    }
}

/// Yazar; dönüş değeri kaydedilemeyen nesnelerin listesi.
pub fn yaz<W: Write + Seek>(s: &Sunum, w: W) -> Result<Vec<String>, String> {
    let mut y = Yazici { slayt_sayisi: s.slaytlar.len(), ..Yazici::default() };
    let mut kayip = Vec::new();
    let mut sayfalar = String::new();
    // Alt bilgi bildirimleri.
    let ab = &s.altbilgi;
    if ab.altbilgi && !ab.metin.trim().is_empty() {
        sayfalar.push_str(&format!(r#"<presentation:footer-decl presentation:name="ftr1">{}</presentation:footer-decl>"#, kac(&ab.metin)));
    }
    if ab.tarih {
        if ab.tarih_metni.trim().is_empty() {
            sayfalar.push_str(r#"<presentation:date-time-decl presentation:name="dtd1" presentation:source="current" style:data-style-name="D1"/>"#);
        } else {
            sayfalar.push_str(&format!(r#"<presentation:date-time-decl presentation:name="dtd1" presentation:source="fixed">{}</presentation:date-time-decl>"#, kac(&ab.tarih_metni)));
        }
    }
    for (i, sl) in s.slaytlar.iter().enumerate() {
        y.slayt = i;
        let m = super::ciz::altbilgi_metinleri(s, i);
        let dp = y.sayfa_stili(sl, [m[0].is_some(), m[1].is_some(), m[2].is_some()]);
        let mut ic = String::new();
        let mut kimlik: Vec<Option<String>> = vec![None; sl.nesneler.len()];
        for (ni, n) in sl.nesneler.iter().enumerate() {
            let mut x = y.nesne(n, &mut kayip);
            if !n.animler.is_empty() && !x.is_empty() {
                let id = format!("id{}_{}", i + 1, ni + 1);
                if let Some(b) = x.find(' ') {
                    x.insert_str(b, &format!(r#" draw:id="{id}" xml:id="{id}""#));
                    kimlik[ni] = Some(id);
                }
            }
            ic.push_str(&x);
        }
        ic.push_str(&animasyon_xml(sl, &kimlik));
        if !sl.notlar.trim().is_empty() {
            let p: String = sl.notlar.split('\n').map(|s| if s.is_empty() { "<text:p/>".to_string() } else { format!("<text:p>{}</text:p>", kac(s)) }).collect();
            ic.push_str(&format!(
                r#"<presentation:notes><draw:page-thumbnail draw:layer="layout" svg:width="14.848cm" svg:height="8.35cm" svg:x="3.075cm" svg:y="2.257cm" draw:page-number="{}" presentation:class="page"/><draw:frame draw:layer="layout" svg:width="16.799cm" svg:height="13.364cm" svg:x="2.1cm" svg:y="11.288cm" presentation:class="notes" presentation:placeholder="false"><draw:text-box>{p}</draw:text-box></draw:frame></presentation:notes>"#,
                i + 1
            ));
        }
        let kullan = format!(
            "{}{}",
            if m[1].is_some() { r#" presentation:use-footer-name="ftr1""# } else { "" },
            if m[0].is_some() { r#" presentation:use-date-time-name="dtd1""# } else { "" }
        );
        sayfalar.push_str(&format!(r#"<draw:page draw:name="Slayt {}" draw:style-name="{dp}" draw:master-page-name="Varsayilan"{kullan}>{ic}</draw:page>"#, i + 1));
    }
    let tarih_stili = r#"<number:date-style style:name="D1"><number:day number:style="long"/><number:text>.</number:text><number:month number:style="long"/><number:text>.</number:text><number:year number:style="long"/></number:date-style>"#;
    let icerik = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?><office:document-content {KOK_NS}><office:automatic-styles>{tarih_stili}{}</office:automatic-styles><office:body><office:presentation>{sayfalar}</office:presentation></office:body></office:document-content>"#,
        y.otomatik
    );
    // Asıl sayfa: stilleri styles.xml'de, ayrı adlarla.
    y.otomatik.clear();
    y.ortak.clear();
    y.on = "M";
    let asil_arka = y.sayfa_stili(&Slayt { arka: s.asil.arka.clone(), ..Slayt::default() }, [false; 3]);
    let mut asil_ic = String::new();
    for n in &s.asil.nesneler {
        match n.yer {
            Some(_) => {
                let bos = Nesne { yazi: n.yazi.as_ref().map(|y0| Yazi { paragraflar: vec![Paragraf { dilimler: Vec::new(), ..y0.paragraflar[0].clone() }], ..y0.clone() }), ..n.clone() };
                asil_ic.push_str(&y.nesne(&bos, &mut kayip).replace(r#"draw:layer="layout""#, r#"draw:layer="backgroundobjects""#));
            }
            None => asil_ic.push_str(&y.nesne(n, &mut kayip).replace(r#"draw:layer="layout""#, r#"draw:layer="backgroundobjects""#)),
        }
    }
    let ak = super::ciz::altbilgi_kutulari(s.en, s.boy);
    let ab_renk = super::ciz::altbilgi_rengi(s.slaytlar.first().unwrap_or(&s.asil));
    for (j, (sinif, ic, hiza)) in [("date-time", "<presentation:date-time/>", "start"), ("footer", "<presentation:footer/>", "center"), ("page-number", "<text:page-number>&lt;number&gt;</text:page-number>", "end")].iter().enumerate() {
        let st = y.stil(
            "pr",
            "presentation",
            format!(r#"<style:graphic-properties draw:fill="none" draw:stroke="none" draw:textarea-vertical-align="middle"/><style:paragraph-properties fo:text-align="{hiza}"/><style:text-properties fo:font-size="12pt" fo:color="{}"/>"#, renk_s(ab_renk)),
        );
        let (x, yy, w, h) = ak[j];
        asil_ic.push_str(&format!(
            r#"<draw:frame presentation:style-name="{st}" draw:layer="backgroundobjects" svg:x="{}" svg:y="{}" svg:width="{}" svg:height="{}" presentation:class="{sinif}"><draw:text-box><text:p>{ic}</text:p></draw:text-box></draw:frame>"#,
            cm(x),
            cm(yy),
            cm(w),
            cm(h)
        ));
    }
    let asil_otomatik = std::mem::take(&mut y.otomatik);
    let dolgular: String = y.dolgu_resimleri.iter().map(|(a, yol)| format!(r#"<draw:fill-image draw:name="{a}" xlink:href="{yol}" xlink:type="simple" xlink:show="embed" xlink:actuate="onLoad"/>"#)).collect();
    let stiller = format!(
        r##"<?xml version="1.0" encoding="UTF-8"?><office:document-styles {KOK_NS}><office:styles>{dolgular}<style:default-style style:family="graphic"><style:graphic-properties draw:fill="none" draw:stroke="none"/><style:paragraph-properties fo:text-align="start"/><style:text-properties fo:font-size="18pt" fo:color="#000000" fo:language="tr" fo:country="TR"/></style:default-style></office:styles><office:automatic-styles><style:page-layout style:name="PM1"><style:page-layout-properties fo:margin-top="0cm" fo:margin-bottom="0cm" fo:margin-left="0cm" fo:margin-right="0cm" fo:page-width="{}" fo:page-height="{}" style:print-orientation="landscape"/></style:page-layout>{asil_otomatik}</office:automatic-styles><office:master-styles><draw:layer-set><draw:layer draw:name="layout"/><draw:layer draw:name="background"/><draw:layer draw:name="backgroundobjects"/><draw:layer draw:name="controls"/><draw:layer draw:name="measurelines"/></draw:layer-set><style:master-page style:name="Varsayilan" style:page-layout-name="PM1" draw:style-name="{asil_arka}">{asil_ic}</style:master-page></office:master-styles></office:document-styles>"##,
        cm(s.en),
        cm(s.boy)
    );
    let simdi = chrono::Local::now().format("%Y-%m-%dT%H:%M:%S");
    let meta = format!(r#"<?xml version="1.0" encoding="UTF-8"?><office:document-meta {KOK_NS}><office:meta><meta:generator>Yazıt</meta:generator><meta:creation-date>{simdi}</meta:creation-date><dc:date>{simdi}</dc:date></office:meta></office:document-meta>"#);
    let mut manifest = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?><manifest:manifest xmlns:manifest="urn:oasis:names:tc:opendocument:xmlns:manifest:1.0" manifest:version="1.3"><manifest:file-entry manifest:full-path="/" manifest:version="1.3" manifest:media-type="{MIMETYPE}"/><manifest:file-entry manifest:full-path="content.xml" manifest:media-type="text/xml"/><manifest:file-entry manifest:full-path="styles.xml" manifest:media-type="text/xml"/><manifest:file-entry manifest:full-path="meta.xml" manifest:media-type="text/xml"/>"#
    );
    for (_, yol, r) in &y.resimler {
        manifest.push_str(&format!(r#"<manifest:file-entry manifest:full-path="{yol}" manifest:media-type="{}"/>"#, r.mime()));
    }
    for (dizin, _, tur) in &y.nesne_dosyalari {
        manifest.push_str(&format!(
            r#"<manifest:file-entry manifest:full-path="{dizin}/" manifest:version="1.3" manifest:media-type="{tur}"/><manifest:file-entry manifest:full-path="{dizin}/content.xml" manifest:media-type="text/xml"/><manifest:file-entry manifest:full-path="{dizin}/styles.xml" manifest:media-type="text/xml"/>"#
        ));
    }
    for (_, yol, m) in &y.ortam {
        manifest.push_str(&format!(r#"<manifest:file-entry manifest:full-path="{yol}" manifest:media-type="{}"/>"#, m.mime()));
    }
    manifest.push_str("</manifest:manifest>");
    let mut z = zip::ZipWriter::new(w);
    let duz = zip::write::FileOptions::default().compression_method(zip::CompressionMethod::Stored);
    let sik = zip::write::FileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    let h = |e: zip::result::ZipError| e.to_string();
    let g = |e: std::io::Error| e.to_string();
    z.start_file("mimetype", duz).map_err(h)?;
    z.write_all(MIMETYPE.as_bytes()).map_err(g)?;
    for (ad, veri) in [("content.xml", icerik.as_bytes()), ("styles.xml", stiller.as_bytes()), ("meta.xml", meta.as_bytes())] {
        z.start_file(ad, sik).map_err(h)?;
        z.write_all(veri).map_err(g)?;
    }
    for (_, yol, r) in &y.resimler {
        z.start_file(yol.as_str(), duz).map_err(h)?;
        z.write_all(&r.bayt).map_err(g)?;
    }
    for (_, yol, m) in &y.ortam {
        z.start_file(yol.as_str(), duz).map_err(h)?;
        z.write_all(&m.bayt).map_err(g)?;
    }
    for (dizin, icerik, _) in &y.nesne_dosyalari {
        z.start_file(format!("{dizin}/content.xml"), sik).map_err(h)?;
        z.write_all(icerik.as_bytes()).map_err(g)?;
        z.start_file(format!("{dizin}/styles.xml"), sik).map_err(h)?;
        z.write_all(format!(r#"<?xml version="1.0" encoding="UTF-8"?><office:document-styles {KOK_NS}><office:styles/></office:document-styles>"#).as_bytes()).map_err(g)?;
    }
    z.start_file("META-INF/manifest.xml", sik).map_err(h)?;
    z.write_all(manifest.as_bytes()).map_err(g)?;
    z.finish().map_err(h)?;
    kayip.sort();
    kayip.dedup();
    Ok(kayip)
}

#[cfg(test)]
mod testler {
    use super::*;

    #[test]
    fn yeni_ozellikler_gidis_donus() {
        use crate::sunum::pptx::testler::{yeni_ozellikler, yeni_ozellikler_denetle};
        let s = yeni_ozellikler();
        let mut v = std::io::Cursor::new(Vec::new());
        let kayip = yaz(&s, &mut v).unwrap();
        assert!(kayip.is_empty(), "{kayip:?}");
        let o = oku(v.get_ref()).unwrap();
        yeni_ozellikler_denetle(&s, &o.sunum);
    }

    #[test]
    fn gidis_donus() {
        let mut s = Sunum::yeni();
        s.slaytlar[0].nesneler[0].yazi.as_mut().unwrap().paragraflar[0].dilimler.push(Dilim { metin: "Başlık  & <iki boşluk>".into(), bicim: Bicim { punto: 4400, kalin: true, renk: 0x1F2937, yazi_tipi: Some("DejaVu Sans".into()), ..Bicim::default() } });
        let mut ikinci = s.yeni_slayt(Yerlesim::BaslikVeIcerik, &TEMALAR[2]);
        let p = &mut ikinci.nesneler[1].yazi.as_mut().unwrap().paragraflar;
        p[0].dilimler.push(Dilim { metin: "Bir".into(), bicim: Bicim { punto: 2400, italik: true, ..Bicim::default() } });
        let mut p2 = p[0].clone();
        p2.dilimler[0].metin = "İki\nalt".into();
        p2.duzey = 1;
        p2.madde = Some('–');
        p.push(p2);
        let mut sekil = Nesne::yeni(Tur::Sekil("star5".into()), 1_000_000, 2_000_000, 900_000, 800_000);
        sekil.dolgu = Some(0xFFC000);
        sekil.cizgi = Some((0x7F6000, 25_400));
        sekil.don = 30.0;
        sekil.yatay_cevir = true;
        ikinci.nesneler.push(sekil);
        let mut c = Nesne::yeni(Tur::Cizgi, 100_000, 200_000, 1_000_000, 500_000);
        c.cizgi = Some((0xFF0000, 38_100));
        c.dikey_cevir = true;
        ikinci.nesneler.push(c);
        let mut oz = Nesne::yeni(Tur::Ozel("M0 0L1 0L0.5 1Z".into()), 6_000_000, 1_000_000, 1_000_000, 1_000_000);
        oz.dolgu = Some(0x00B050);
        ikinci.nesneler.push(oz);
        let png = {
            let mut v = Vec::new();
            image::RgbImage::from_pixel(4, 3, image::Rgb([10, 200, 30])).write_to(&mut std::io::Cursor::new(&mut v), image::ImageFormat::Png).unwrap();
            v
        };
        let r = Resim::yeni(png).unwrap();
        ikinci.nesneler.push(Nesne::yeni(Tur::Resim(r.clone(), [0.0; 4]), 3_000_000, 3_000_000, 1_200_000, 900_000));
        ikinci.arka = Arka::Resim(r);
        let mut tb = Tablo { sutunlar: vec![1_000_000, 2_000_000], satirlar: Vec::new(), kenar: Some((0xFFFFFF, 12_700)) };
        for satir in 0..2 {
            let hucreler = (0..2)
                .map(|k| {
                    let mut y = Yazi::default();
                    y.paragraflar[0].dilimler.push(Dilim { metin: format!("H{satir}{k}"), bicim: Bicim::default() });
                    Hucre { yazi: y, dolgu: (satir == 0).then_some(0x4472C4), ..Hucre::default() }
                })
                .collect();
            tb.satirlar.push((370_800, hucreler));
        }
        assert!(tb.birlestir((0, 0), (1, 0)));
        ikinci.nesneler.push(Nesne::yeni(Tur::Tablo(Rc::new(tb)), 500_000, 4_000_000, 3_000_000, 741_600));
        ikinci.nesneler.push(Nesne::yeni(Tur::Grafik(Rc::new(Grafik { baslik: "Notlar & ortalama".into(), ..Grafik::ornek(GrafikTur::Cizgi, 0x333333) })), 1_000_000, 1_000_000, 4_000_000, 3_000_000));
        let mut pasta = Grafik::ornek(GrafikTur::Pasta, 0x333333);
        pasta.dilim_renkleri = (0..4).map(|i| pasta.dilim_rengi(i)).collect();
        ikinci.nesneler.push(Nesne::yeni(Tur::Grafik(Rc::new(pasta)), 1_000_000, 1_000_000, 4_000_000, 3_000_000));
        ikinci.gizli = true;
        ikinci.notlar = "Önce gezegenleri say.\n\nSonra <soru> sor.".into();
        ikinci.gecis = Some(Gecis { tur: GecisTur::Bolme, sure: 1200 });
        animler_ekle(&mut ikinci);
        ikinci.otomatik = Some(2500);
        s.slaytlar.push(ikinci);

        let mut v = std::io::Cursor::new(Vec::new());
        assert!(yaz(&s, &mut v).unwrap().is_empty());
        let v = v.into_inner();
        assert!(odp_mi(&v));
        let o = oku(&v).unwrap();
        assert!(o.uyarilar.is_empty(), "{:?}", o.uyarilar);
        let t = o.sunum;
        assert_eq!((t.en, t.boy), (s.en, s.boy));
        assert_eq!(t.slaytlar.len(), 2);
        assert!(t.slaytlar[1].gizli && !t.slaytlar[0].gizli);
        assert!(matches!(t.slaytlar[1].arka, Arka::Resim(_)));
        assert_eq!(t.slaytlar[0].arka, Arka::Renk(0xFFFFFF));
        assert_eq!(t.baslik(0), "Başlık  & <iki boşluk>");
        let (a, b) = (&s.slaytlar[1], &t.slaytlar[1]);
        assert_eq!(a.notlar, b.notlar);
        assert_eq!(a.gecis, b.gecis);
        assert_eq!(tests_anim_ozeti(a), tests_anim_ozeti(b));
        assert_eq!(b.otomatik, Some(2500));
        assert_eq!(t.slaytlar[0].otomatik, None);
        for (a, b) in s.slaytlar.iter().zip(&t.slaytlar) {
            assert_eq!(a.nesneler.len(), b.nesneler.len());
            for (x, y) in a.nesneler.iter().zip(&b.nesneler) {
                let yakin = |p: i64, q: i64| (p - q).abs() <= 400;
                assert!(yakin(x.x, y.x) && yakin(x.y, y.y) && yakin(x.en, y.en) && yakin(x.boy, y.boy), "{:?} {:?}", (x.x, x.y, x.en, x.boy), (y.x, y.y, y.en, y.boy));
                match (&x.tur, &y.tur) {
                    (Tur::Tablo(p), Tur::Tablo(q)) => {
                        let m = |t: &Tablo| t.satirlar.iter().map(|(_, r)| r.iter().map(|c| if c.ortulu { (String::new(), None, None, true) } else { (c.yazi.duz_metin(), c.dolgu, c.birlesik, false) }).collect::<Vec<_>>()).collect::<Vec<_>>();
                        assert_eq!(m(p), m(q));
                        assert_eq!(p.kenar, q.kenar);
                    }
                    _ => assert_eq!(x.tur, y.tur),
                }
                assert_eq!(x.dolgu, y.dolgu);
                assert_eq!(x.cizgi.map(|c| c.0), y.cizgi.map(|c| c.0));
                assert!((x.don - y.don).abs() < 1e-3, "{} {}", x.don, y.don);
                assert_eq!((x.yatay_cevir, x.dikey_cevir), (y.yatay_cevir, y.dikey_cevir));
                assert_eq!(x.yer, y.yer);
                if let (Some(p), Some(q)) = (&x.yazi, &y.yazi) {
                    assert_eq!(p.paragraflar.len(), q.paragraflar.len(), "{:?}", q);
                    for (pp, qq) in p.paragraflar.iter().zip(&q.paragraflar) {
                        assert_eq!(pp.metin(), qq.metin());
                        assert_eq!(pp.madde, qq.madde);
                        assert_eq!(pp.duzey, qq.duzey);
                        assert_eq!(pp.hiza, qq.hiza);
                        assert_eq!(pp.bicim(), qq.bicim());
                    }
                    assert_eq!(p.dikey, q.dikey);
                }
            }
        }
    }

    #[test]
    fn olcu() {
        assert_eq!(emu("2.54cm"), Some(914_400));
        assert_eq!(emu("1in"), Some(914_400));
        assert_eq!(emu("18pt"), Some(228_600));
        assert_eq!(cm(914_400), "2.54cm");
    }

    /// Elle: YAZIT_ODP=dosya.odp YAZIT_CIKIS=önek cargo test elle_odp -- --ignored --nocapture
    #[test]
    #[ignore]
    fn elle_odp() {
        let yol = std::env::var("YAZIT_ODP").unwrap();
        let o = oku(&std::fs::read(&yol).unwrap()).unwrap();
        println!("{} slayt, uyarılar: {:?}", o.sunum.slaytlar.len(), o.uyarilar);
        if let Ok(c) = std::env::var("YAZIT_CIKIS") {
            for i in 0..o.sunum.slaytlar.len() {
                let t = super::super::ciz::ciz(&o.sunum, i, 960, &Default::default());
                image::RgbImage::from_raw(t.en, t.boy, t.rgb()).unwrap().save(format!("{c}-{}.png", i + 1)).unwrap();
            }
        }
    }
}
