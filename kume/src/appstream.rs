//! AppStream: uygulamaların adı, özeti, simgesi, ekran görüntüleri.
//!
//! Debian depoları için DEP-11 YAML (`/var/lib/swcatalog/yaml/*.yml.gz`),
//! Flatpak için `appstream.xml` okunur. DEP-11 blok biçimli, düzenli bir YAML
//! olduğundan girintiye dayalı küçük bir ayrıştırıcı yeter (bağımlılık yok).

use std::io::Read;
use std::path::{Path, PathBuf};

/// Bir AppStream bileşeni (uygulama).
#[derive(Clone, Debug, Default)]
pub struct Bilesen {
    pub tur: String,
    pub kimlik: String,
    /// Debian paketi ya da Flatpak ref'i (app/kimlik/mimari/dal).
    pub paket: String,
    pub ad: String,
    pub ozet: String,
    pub aciklama: String,
    pub kategoriler: Vec<String>,
    pub anahtarlar: Vec<String>,
    /// Diskteki simge dosyası.
    pub simge_yerel: Option<PathBuf>,
    /// İndirilecek simge adresi.
    pub simge_uzak: Option<String>,
    /// Simge temasındaki ad (kurulu uygulamalar için).
    pub simge_stok: Option<String>,
    pub ekranlar: Vec<Ekran>,
    pub site: String,
    pub lisans: String,
    pub gelistirici: String,
    pub masaustu: Option<String>,
    pub surum: String,
}

#[derive(Clone, Debug, Default)]
pub struct Ekran {
    /// Galeri için (~600 px genişlik).
    pub kucuk: String,
    /// Tam ekran görünüm için.
    pub buyuk: String,
    pub baslik: String,
}

// ---------------------------------------------------------------- YAML

/// Girintili YAML alt kümesinin ağacı.
#[derive(Clone, Debug, PartialEq)]
pub enum Dugum {
    Yok,
    Metin(String),
    Liste(Vec<Dugum>),
    Harita(Vec<(String, Dugum)>),
}

impl Dugum {
    pub fn al(&self, k: &str) -> &Dugum {
        match self {
            Dugum::Harita(v) => v.iter().find(|(a, _)| a == k).map(|(_, d)| d).unwrap_or(&Dugum::Yok),
            _ => &Dugum::Yok,
        }
    }
    pub fn metin(&self) -> Option<&str> {
        match self {
            Dugum::Metin(s) => Some(s),
            _ => None,
        }
    }
    pub fn liste(&self) -> &[Dugum] {
        match self {
            Dugum::Liste(v) => v,
            _ => &[],
        }
    }
    /// Yerelleştirilmiş harita: tr, sonra C, en, ilk değer.
    pub fn yerel(&self) -> Option<&Dugum> {
        let Dugum::Harita(v) = self else { return None };
        for d in ["tr", "tr_TR", "C", "en", "en_US", "en-GB"] {
            if let Some((_, x)) = v.iter().find(|(a, _)| a == d) {
                return Some(x);
            }
        }
        v.first().map(|(_, x)| x)
    }
    pub fn yerel_metin(&self) -> String {
        match self {
            Dugum::Metin(s) => s.clone(),
            d => d.yerel().and_then(|x| x.metin()).unwrap_or("").to_string(),
        }
    }
}

struct Ayristirici<'a> {
    /// (girinti, içerik); boş satır için içerik "".
    satirlar: Vec<(usize, &'a str)>,
    i: usize,
}

fn anahtar_satiri(t: &str) -> Option<(&str, &str)> {
    // Tırnaklı anahtar: 'no': … (YAML'da "no" mantıksal değer sayıldığından tırnaklanır).
    if let Some(q) = t.chars().next().filter(|c| *c == '\'' || *c == '"') {
        let son = t[1..].find(q)? + 1;
        let kalan = t[son + 1..].strip_prefix(':')?;
        if !kalan.is_empty() && !kalan.starts_with(' ') {
            return None;
        }
        return Some((&t[1..son], kalan.trim_start()));
    }
    let b = t.as_bytes();
    let mut j = 0;
    while j < b.len() && (b[j].is_ascii_alphanumeric() || matches!(b[j], b'_' | b'-' | b'@' | b'.')) {
        j += 1;
    }
    if j == 0 || j >= b.len() || b[j] != b':' {
        return None;
    }
    if j + 1 < b.len() && b[j + 1] != b' ' {
        return None;
    }
    Some((&t[..j], t[j + 1..].trim_start()))
}

fn liste_ogesi(t: &str) -> Option<&str> {
    if t == "-" {
        Some("")
    } else {
        t.strip_prefix("- ")
    }
}

fn tirnaksiz(s: &str) -> String {
    let s = s.trim_end();
    if s.len() >= 2 && s.starts_with('\'') && s.ends_with('\'') {
        return s[1..s.len() - 1].replace("''", "'");
    }
    if s.len() >= 2 && s.starts_with('"') && s.ends_with('"') {
        let mut o = String::with_capacity(s.len());
        let mut c = s[1..s.len() - 1].chars();
        while let Some(x) = c.next() {
            if x != '\\' {
                o.push(x);
                continue;
            }
            match c.next() {
                Some('n') => o.push('\n'),
                Some('t') => o.push('\t'),
                Some('u') => {
                    let h: String = c.by_ref().take(4).collect();
                    if let Some(ch) = u32::from_str_radix(&h, 16).ok().and_then(char::from_u32) {
                        o.push(ch);
                    }
                }
                Some(' ') | None => o.push(' '),
                Some(y) => o.push(y),
            }
        }
        return o;
    }
    s.to_string()
}

impl<'a> Ayristirici<'a> {
    fn new(metin: &'a str) -> Self {
        let satirlar = metin
            .lines()
            .filter(|l| !l.trim_start().starts_with('#'))
            .map(|l| {
                let t = l.trim_start_matches(' ');
                if t.trim().is_empty() {
                    (0, "")
                } else {
                    (l.len() - t.len(), t.trim_end())
                }
            })
            .collect();
        Ayristirici { satirlar, i: 0 }
    }

    fn bos_gec(&mut self) {
        while self.i < self.satirlar.len() && self.satirlar[self.i].1.is_empty() {
            self.i += 1;
        }
    }

    fn blok(&mut self, en_az: usize) -> Dugum {
        self.bos_gec();
        let Some(&(g, t)) = self.satirlar.get(self.i) else { return Dugum::Yok };
        if g < en_az {
            return Dugum::Yok;
        }
        if liste_ogesi(t).is_some() {
            self.liste(g)
        } else if anahtar_satiri(t).is_some() {
            self.harita(g)
        } else {
            self.i += 1;
            let mut s = t.to_string();
            self.devam(g.saturating_sub(1), &mut s);
            Dugum::Metin(tirnaksiz(&s))
        }
    }

    fn liste(&mut self, g: usize) -> Dugum {
        let mut v = Vec::new();
        loop {
            self.bos_gec();
            let Some(&(gg, t)) = self.satirlar.get(self.i) else { break };
            if gg != g {
                break;
            }
            let Some(kalan) = liste_ogesi(t) else { break };
            if kalan.is_empty() {
                self.i += 1;
                v.push(self.blok(g + 1));
            } else {
                // "- a: b" satırını g+2 girintili bir satır gibi işle.
                self.satirlar[self.i] = (g + 2, kalan);
                v.push(self.blok(g + 1));
            }
        }
        Dugum::Liste(v)
    }

    /// Düz/tırnaklı değerin derin girintili devam satırları.
    fn devam(&mut self, g: usize, s: &mut String) {
        loop {
            let mut j = self.i;
            let mut bos = 0;
            while j < self.satirlar.len() && self.satirlar[j].1.is_empty() {
                j += 1;
                bos += 1;
            }
            match self.satirlar.get(j) {
                Some(&(gg, t)) if gg > g => {
                    s.push_str(if bos > 0 { "\n" } else { " " });
                    s.push_str(t);
                    self.i = j + 1;
                }
                _ => break,
            }
        }
    }

    fn harita(&mut self, g: usize) -> Dugum {
        let mut v = Vec::new();
        loop {
            self.bos_gec();
            let Some(&(gg, t)) = self.satirlar.get(self.i) else { break };
            if gg != g {
                break;
            }
            let Some((k, kalan)) = anahtar_satiri(t) else { break };
            self.i += 1;
            let deger = if kalan.is_empty() {
                let mut j = self.i;
                while j < self.satirlar.len() && self.satirlar[j].1.is_empty() {
                    j += 1;
                }
                match self.satirlar.get(j) {
                    Some(&(gs, _)) if gs > g => self.blok(g + 1),
                    Some(&(gs, ts)) if gs == g && liste_ogesi(ts).is_some() => self.liste(g),
                    _ => Dugum::Yok,
                }
            } else if matches!(kalan, ">" | ">-" | ">+" | "|" | "|-" | "|+") {
                Dugum::Metin(self.blok_metni(g, kalan.starts_with('>')))
            } else {
                let mut s = kalan.to_string();
                self.devam(g, &mut s);
                Dugum::Metin(tirnaksiz(&s))
            };
            v.push((k.to_string(), deger));
        }
        Dugum::Harita(v)
    }

    fn blok_metni(&mut self, g: usize, katlanmis: bool) -> String {
        let mut o = String::new();
        let mut bos = 0;
        let mut ilk = true;
        while let Some(&(gg, t)) = self.satirlar.get(self.i) {
            if t.is_empty() {
                bos += 1;
                self.i += 1;
                continue;
            }
            if gg <= g {
                break;
            }
            if !ilk {
                if bos > 0 {
                    o.push_str(&"\n".repeat(if katlanmis { bos } else { bos + 1 }));
                } else {
                    o.push(if katlanmis { ' ' } else { '\n' });
                }
            }
            bos = 0;
            ilk = false;
            o.push_str(t);
            self.i += 1;
        }
        o
    }
}

/// Tek bir YAML belgesini (blok biçimli harita) ağaca çevirir.
pub fn yaml(metin: &str) -> Dugum {
    let mut a = Ayristirici::new(metin);
    a.blok(0)
}

/// AppStream açıklama işaretlemesini düz metne çevirir (<p>, <li>).
pub fn duz_metin(m: &str) -> String {
    let mut o = String::new();
    let mut i = 0;
    let b = m.as_bytes();
    while i < b.len() {
        if b[i] == b'<' {
            let Some(son) = m[i..].find('>') else { break };
            let etiket = m[i + 1..i + son].trim_start_matches('/').split_whitespace().next().unwrap_or("");
            let kapanis = m[i + 1..].starts_with('/');
            match (etiket, kapanis) {
                ("p", true) | ("ul", true) | ("ol", true) => o.push_str("\n\n"),
                ("li", false) => o.push_str("• "),
                ("li", true) => o.push('\n'),
                _ => {}
            }
            i += son + 1;
        } else {
            let son = m[i..].find('<').map(|x| i + x).unwrap_or(m.len());
            let parca = &m[i..son];
            // Katlanmış satır sonları boşluktur.
            let mut onceki_bosluk = o.ends_with(|c: char| c.is_whitespace()) || o.is_empty();
            for c in parca.chars() {
                if c.is_whitespace() {
                    if !onceki_bosluk {
                        o.push(' ');
                    }
                    onceki_bosluk = true;
                } else {
                    o.push(c);
                    onceki_bosluk = false;
                }
            }
            i = son;
        }
    }
    let o = o.replace("&amp;", "&").replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&#39;", "'").replace("&apos;", "'");
    let mut sonuc = String::new();
    for satir in o.lines() {
        let s = satir.trim();
        if s.is_empty() && (sonuc.is_empty() || sonuc.ends_with("\n\n")) {
            continue;
        }
        sonuc.push_str(s);
        sonuc.push('\n');
    }
    sonuc.trim().to_string()
}

fn yerel_liste(d: &Dugum) -> Vec<String> {
    match d {
        Dugum::Liste(v) => v.iter().filter_map(|x| x.metin().map(str::to_string)).collect(),
        d => d.yerel().map(|x| yerel_liste(x)).unwrap_or_default(),
    }
}

/// Simge önbellek dizinleri (appstream paketinin apt kancası doldurur).
const SIMGE_DIZINLERI: [&str; 3] = ["/var/lib/swcatalog/icons", "/var/lib/app-info/icons", "/usr/share/swcatalog/icons"];

/// DEP-11 dosyasını (gz) okuyup bileşenleri `f`'ye verir.
pub fn dep11_dosyasi(yol: &Path, mut f: impl FnMut(Bilesen)) {
    let Ok(d) = std::fs::File::open(yol) else { return };
    let mut metin = String::new();
    let ok = if yol.extension().is_some_and(|e| e == "gz") {
        flate2::read::GzDecoder::new(d).read_to_string(&mut metin).is_ok()
    } else {
        std::io::BufReader::new(d).read_to_string(&mut metin).is_ok()
    };
    if !ok {
        return;
    }
    dep11(&metin, |b| f(b));
}

/// DEP-11 metnini (çok belgeli YAML) bileşenlere çevirir.
pub fn dep11(metin: &str, mut f: impl FnMut(Bilesen)) {
    let mut koken = String::new();
    let mut medya = String::new();
    let mut belgeler = metin.split("\n---\n");
    // İlk parça "---\nFile: DEP-11…" başlığıdır.
    if let Some(bas) = belgeler.next() {
        let b = yaml(bas.trim_start_matches("---\n"));
        koken = b.al("Origin").metin().unwrap_or("").to_string();
        medya = b.al("MediaBaseUrl").metin().unwrap_or("").trim_end_matches('/').to_string();
        if b.al("ID").metin().is_some() {
            if let Some(x) = dep11_bileseni(&b, &koken, &medya) {
                f(x);
            }
        }
    }
    for parca in belgeler {
        let b = yaml(parca);
        if let Some(x) = dep11_bileseni(&b, &koken, &medya) {
            f(x);
        }
    }
}

fn dep11_bileseni(b: &Dugum, koken: &str, medya: &str) -> Option<Bilesen> {
    let tur = b.al("Type").metin()?.to_string();
    let kimlik = b.al("ID").metin()?.to_string();
    let paket = b.al("Package").metin().unwrap_or("").to_string();
    let mut x = Bilesen {
        tur,
        kimlik,
        paket,
        ad: b.al("Name").yerel_metin(),
        ozet: b.al("Summary").yerel_metin(),
        aciklama: duz_metin(&b.al("Description").yerel_metin()),
        kategoriler: yerel_liste(b.al("Categories")),
        anahtarlar: yerel_liste(b.al("Keywords")),
        site: b.al("Url").al("homepage").metin().unwrap_or("").to_string(),
        lisans: b.al("ProjectLicense").metin().unwrap_or("").to_string(),
        ..Default::default()
    };
    x.gelistirici = match b.al("Developer").al("name") {
        Dugum::Yok => b.al("DeveloperName").yerel_metin(),
        d => d.yerel_metin(),
    };
    x.masaustu = b.al("Launchable").al("desktop-id").liste().first().and_then(|d| d.metin()).map(str::to_string);
    if let Some(r) = b.al("Releases").liste().first() {
        x.surum = r.al("version").metin().unwrap_or("").to_string();
    }
    let simge = b.al("Icon");
    // Yerel önbellek: en büyük boyu (128'e kadar) ara.
    let mut onbellek: Vec<(u32, String)> = simge
        .al("cached")
        .liste()
        .iter()
        .filter_map(|c| Some((c.al("width").metin()?.parse::<u32>().ok()?, c.al("name").metin()?.to_string())))
        .filter(|(w, _)| *w <= 128)
        .collect();
    onbellek.sort_by(|a, b| b.0.cmp(&a.0));
    'ara: for (w, ad) in &onbellek {
        for d in SIMGE_DIZINLERI {
            for boy in [format!("{w}x{w}"), format!("{w}x{w}@2")] {
                let y = Path::new(d).join(koken).join(boy).join(ad);
                if y.exists() {
                    x.simge_yerel = Some(y);
                    break 'ara;
                }
            }
        }
    }
    if !medya.is_empty() {
        let mut uzak: Vec<(u32, &str)> = simge
            .al("remote")
            .liste()
            .iter()
            .filter_map(|c| Some((c.al("width").metin()?.parse::<u32>().ok()?, c.al("url").metin()?)))
            .collect();
        uzak.sort_by_key(|(w, _)| (*w as i64 - 128).abs());
        if let Some((_, u)) = uzak.first() {
            x.simge_uzak = Some(tam_adres(medya, u));
        }
    }
    x.simge_stok = simge.al("stock").metin().map(str::to_string);
    for e in b.al("Screenshots").liste() {
        let mut kucukler: Vec<(u32, &str)> = e
            .al("thumbnails")
            .liste()
            .iter()
            .filter_map(|t| Some((t.al("width").metin()?.parse::<u32>().ok()?, t.al("url").metin()?)))
            .collect();
        kucukler.sort_by_key(|(w, _)| (*w as i64 - 624).abs());
        let buyuk = e.al("source-image").al("url").metin();
        let kucuk = kucukler.first().map(|(_, u)| *u).or(buyuk);
        let Some(kucuk) = kucuk else { continue };
        if medya.is_empty() {
            continue;
        }
        x.ekranlar.push(Ekran {
            kucuk: tam_adres(medya, kucuk),
            buyuk: tam_adres(medya, buyuk.unwrap_or(kucuk)),
            baslik: e.al("caption").yerel_metin(),
        });
    }
    Some(x)
}

fn tam_adres(medya: &str, u: &str) -> String {
    if u.starts_with("http://") || u.starts_with("https://") {
        u.to_string()
    } else {
        format!("{medya}/{u}")
    }
}

/// Sistemdeki DEP-11 dosyaları.
pub fn dep11_dosyalari() -> Vec<PathBuf> {
    let mut v = Vec::new();
    let mut gorulen = std::collections::HashSet::new();
    for d in ["/var/lib/swcatalog/yaml", "/var/lib/app-info/yaml", "/usr/share/swcatalog/yaml"] {
        let Ok(rd) = std::fs::read_dir(d) else { continue };
        let mut yollar: Vec<_> = rd.flatten().map(|e| e.path()).collect();
        yollar.sort();
        for y in yollar {
            let ad = y.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            if (ad.ends_with(".yml.gz") || ad.ends_with(".yml")) && gorulen.insert(ad) {
                v.push(y);
            }
        }
    }
    v
}

// ---------------------------------------------------------------- Flatpak XML

fn dil<'a>(n: roxmltree::Node<'a, '_>) -> Option<&'a str> {
    n.attribute(("http://www.w3.org/XML/1998/namespace", "lang"))
}

/// Yerelleştirilmiş alt öğe: tr > dilsiz > ilk.
fn sec<'a, 'i>(c: roxmltree::Node<'a, 'i>, ad: &str) -> Option<roxmltree::Node<'a, 'i>> {
    let adaylar: Vec<_> = c.children().filter(|n| n.has_tag_name(ad)).collect();
    adaylar
        .iter()
        .find(|n| matches!(dil(**n), Some("tr") | Some("tr_TR")))
        .or_else(|| adaylar.iter().find(|n| dil(**n).is_none()))
        .or(adaylar.first())
        .copied()
}

/// Flatpak uzak deposunun appstream.xml'i (`/var/lib/flatpak/appstream/<uzak>/<mimari>/active/`).
pub fn flatpak_xml(dizin: &Path, mut f: impl FnMut(Bilesen)) {
    let gz = dizin.join("appstream.xml.gz");
    let mut metin = String::new();
    let ok = if let Ok(d) = std::fs::File::open(&gz) {
        flate2::read::GzDecoder::new(d).read_to_string(&mut metin).is_ok()
    } else {
        std::fs::read_to_string(dizin.join("appstream.xml")).map(|m| metin = m).is_ok()
    };
    if !ok {
        return;
    }
    let secenek = roxmltree::ParsingOptions { allow_dtd: true, ..Default::default() };
    let Ok(belge) = roxmltree::Document::parse_with_options(&metin, secenek) else { return };
    for c in belge.root_element().children().filter(|n| n.has_tag_name("component")) {
        let tur = c.attribute("type").unwrap_or("").to_string();
        if tur != "desktop-application" && tur != "desktop" {
            continue;
        }
        let metni = |n: Option<roxmltree::Node>| n.and_then(|n| n.text()).unwrap_or("").trim().to_string();
        let kimlik = metni(sec(c, "id"));
        let paket = metni(c.children().find(|n| n.has_tag_name("bundle")));
        if kimlik.is_empty() || paket.is_empty() {
            continue;
        }
        let mut x = Bilesen { tur: "desktop-application".into(), kimlik, paket, ad: metni(sec(c, "name")), ozet: metni(sec(c, "summary")), ..Default::default() };
        // Açıklama: <description> içindeki <p>/<li> (yerelleştirilmiş paragraflar xml:lang taşır).
        if let Some(d) = c.children().find(|n| n.has_tag_name("description")) {
            let mut o = String::new();
            let mut tr = String::new();
            for p in d.descendants().filter(|n| n.has_tag_name("p") || n.has_tag_name("li")) {
                let s: String = p.descendants().filter(|n| n.is_text()).filter_map(|n| n.text()).collect::<String>().split_whitespace().collect::<Vec<_>>().join(" ");
                let hedef = match dil(p) {
                    None => &mut o,
                    Some("tr") => &mut tr,
                    _ => continue,
                };
                if p.has_tag_name("li") {
                    hedef.push_str("• ");
                    hedef.push_str(&s);
                    hedef.push('\n');
                } else {
                    hedef.push_str(&s);
                    hedef.push_str("\n\n");
                }
            }
            x.aciklama = if tr.is_empty() { o } else { tr }.trim().to_string();
        }
        if let Some(k) = c.children().find(|n| n.has_tag_name("categories")) {
            x.kategoriler = k.children().filter(|n| n.has_tag_name("category")).filter_map(|n| n.text()).map(str::to_string).collect();
        }
        if let Some(k) = c.children().find(|n| n.has_tag_name("keywords")) {
            x.anahtarlar = k.children().filter(|n| n.has_tag_name("keyword") && dil(*n).is_none_or(|l| l == "tr")).filter_map(|n| n.text()).map(str::to_string).collect();
        }
        let mut simgeler: Vec<(u32, String)> = c
            .children()
            .filter(|n| n.has_tag_name("icon") && n.attribute("type") == Some("cached"))
            .filter_map(|n| Some((n.attribute("height").and_then(|h| h.parse().ok()).unwrap_or(64), n.text()?.to_string())))
            .collect();
        simgeler.sort_by_key(|(h, _)| (*h as i64 - 128).abs());
        for (h, ad) in &simgeler {
            let y = dizin.join("icons").join(format!("{h}x{h}")).join(ad);
            if y.exists() {
                x.simge_yerel = Some(y);
                break;
            }
        }
        x.simge_uzak = c.children().find(|n| n.has_tag_name("icon") && n.attribute("type") == Some("remote")).and_then(|n| n.text()).map(str::to_string);
        if let Some(s) = c.children().find(|n| n.has_tag_name("screenshots")) {
            for e in s.children().filter(|n| n.has_tag_name("screenshot")) {
                let resimler: Vec<_> = e.children().filter(|n| n.has_tag_name("image")).collect();
                let mut kucukler: Vec<(u32, &str)> = resimler
                    .iter()
                    .filter(|n| n.attribute("type") == Some("thumbnail"))
                    .filter_map(|n| Some((n.attribute("width")?.parse().ok()?, n.text()?)))
                    .collect();
                kucukler.sort_by_key(|(w, _)| (*w as i64 - 624).abs());
                let buyuk = resimler.iter().find(|n| n.attribute("type") == Some("source")).and_then(|n| n.text());
                let Some(kucuk) = kucukler.first().map(|(_, u)| *u).or(buyuk) else { continue };
                x.ekranlar.push(Ekran { kucuk: kucuk.trim().into(), buyuk: buyuk.unwrap_or(kucuk).trim().into(), baslik: metni(sec(e, "caption")) });
            }
        }
        x.site = c.children().find(|n| n.has_tag_name("url") && n.attribute("type") == Some("homepage")).and_then(|n| n.text()).unwrap_or("").trim().to_string();
        x.lisans = metni(c.children().find(|n| n.has_tag_name("project_license")));
        x.gelistirici = match c.children().find(|n| n.has_tag_name("developer")) {
            Some(d) => metni(sec(d, "name")),
            None => metni(sec(c, "developer_name")),
        };
        x.surum = c
            .children()
            .find(|n| n.has_tag_name("releases"))
            .and_then(|r| r.children().find(|n| n.has_tag_name("release")))
            .and_then(|r| r.attribute("version"))
            .unwrap_or("")
            .to_string();
        x.masaustu = c.children().find(|n| n.has_tag_name("launchable")).and_then(|n| n.text()).map(str::to_string);
        f(x);
    }
}

#[cfg(test)]
mod testler {
    use super::*;

    const ORNEK: &str = "---\nFile: DEP-11\nOrigin: deneme\nMediaBaseUrl: https://m.example/media\n---\nType: desktop-application\nID: org.x.Y\nPackage: y\nName:\n  C: Why\n  tr: Neden\nSummary:\n  C: 'It''s fine'\nDescription:\n  C: >-\n    <p>Bir iki\n    üç.</p>\n\n    <ul>\n      <li>dört</li>\n    </ul>\nCategories:\n- Office\n- Education\nKeywords:\n  C:\n  - a\n  - b\nIcon:\n  stock: why\n  remote:\n  - url: o/x/icons/128x128/y.png\n    width: 128\n    height: 128\nScreenshots:\n- default: true\n  caption:\n    C: Main\n  thumbnails:\n  - url: s/1_624.png\n    width: 624\n    height: 400\n  source-image:\n    url: s/1.png\n    width: 1000\nUrl:\n  homepage: https://y.example\n---\nType: addon\nID: org.x.Z\nPackage: z\nName:\n  C: Zed\nSummary:\n  C: \"q \\\"t\\\"\"\n";

    #[test]
    fn dep11_okuma() {
        let mut v = Vec::new();
        dep11(ORNEK, |b| v.push(b));
        assert_eq!(v.len(), 2);
        let y = &v[0];
        assert_eq!(y.ad, "Neden");
        assert_eq!(y.ozet, "It's fine");
        assert_eq!(y.aciklama, "Bir iki üç.\n\n• dört");
        assert_eq!(y.kategoriler, ["Office", "Education"]);
        assert_eq!(y.anahtarlar, ["a", "b"]);
        assert_eq!(y.simge_stok.as_deref(), Some("why"));
        assert_eq!(y.simge_uzak.as_deref(), Some("https://m.example/media/o/x/icons/128x128/y.png"));
        assert_eq!(y.ekranlar.len(), 1);
        assert_eq!(y.ekranlar[0].kucuk, "https://m.example/media/s/1_624.png");
        assert_eq!(y.ekranlar[0].buyuk, "https://m.example/media/s/1.png");
        assert_eq!(y.site, "https://y.example");
        assert_eq!(v[1].tur, "addon");
        assert_eq!(v[1].ozet, "q \"t\"");
    }

    #[test]
    fn tirnakli_anahtar() {
        let d = yaml("Name:\n  C: Firefox ESR\n  'no': Firefox ESR\n  tr: Firefox\n");
        assert_eq!(d.al("Name").yerel_metin(), "Firefox");
        assert_eq!(d.al("Name").al("no").metin(), Some("Firefox ESR"));
    }

    #[test]
    fn duz_satir_devami() {
        let d = yaml("A:\n  C: uzun bir\n    satır devamı\nB: x\n");
        assert_eq!(d.al("A").yerel_metin(), "uzun bir satır devamı");
        assert_eq!(d.al("B").metin(), Some("x"));
    }
}
