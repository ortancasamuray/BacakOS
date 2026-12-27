//! UYAP Doküman Formatı (UDF) okuma: mahkeme kararı, tebligat, dilekçe.
//!
//! Zip içinde `content.xml`: bütün metin tek CDATA havuzundadır; `elements`
//! altındaki öğeler bu metni konum ve uzunlukla (UTF-16 birimi, Java) gösterir.
//! Ölçüler punto, renkler işaretli ARGB, sekme durakları Swing'in `TabStop`
//! değerleridir. Biçim yalnız okunur; `sign.sgn` (e-imza) `eimza` ile denetlenir.

use bacak_sdk::dil::{tr, trf};
use std::collections::HashMap;
use std::io::{Cursor, Read};
use std::rc::Rc;

use base64::Engine;
use roxmltree::{Document, Node};

use crate::belge::{
    Alan, AlanTuru, Aralik, Belge, Bicim, BlokTuru, Dikey, Dilim, Durak, DurakTuru, Hiza, Liste, Paragraf, Resim, Satir, Sayfa, Stil, YeniResim, RESIM_KARAKTERI, VURGULAR,
};
use crate::eimza;
use crate::cizelge::{self, Birlesim, Hucre, Kenarlik, Tablo};

/// Sıkıştırma bombasına karşı üst sınır.
const SINIR: u64 = 256 << 20;
/// Word paragraf başına en çok 64 durak kabul eder.
const EN_COK_DURAK: usize = 64;
const EN_COK_SUTUN: usize = 63;

/// Zip paketinden bir dosya; yoksa `None`.
fn parca(bayt: &[u8], ad: &str) -> Option<Vec<u8>> {
    let mut z = zip::ZipArchive::new(Cursor::new(bayt)).ok()?;
    let f = z.by_name(ad).ok()?;
    let mut v = Vec::new();
    f.take(SINIR + 1).read_to_end(&mut v).ok()?;
    (v.len() as u64 <= SINIR).then_some(v)
}

/// Paket UDF mi (`content.xml`'in kökü `template`; ODT'ninki `document-content`).
pub fn udf_mi(bayt: &[u8]) -> bool {
    parca(bayt, "content.xml").is_some_and(|v| {
        let bas = String::from_utf8_lossy(&v[..v.len().min(1024)]).into_owned();
        bas.contains("<template")
    })
}

/// Belge, e-imzaları ve açılınca gösterilecek ileti.
pub fn oku(bayt: &[u8]) -> Result<(Belge, Vec<eimza::Imza>, String), String> {
    // Eski evrak sıkıştırılmamış XML de olabilir.
    let ham = match parca(bayt, "content.xml") {
        Some(v) => v,
        None if bayt.starts_with(b"PK") => return Err(tr("UYAP evrakının içeriği (content.xml) bulunamadı").into()),
        None => bayt.to_vec(),
    };
    let mut o = xml_oku(&String::from_utf8_lossy(&ham))?;
    let mut ileti = String::from(tr("UYAP evrakı açıldı; özgün dosya değiştirilmez."));
    let imzalar = parca(bayt, "sign.sgn").map(|s| eimza::dogrula(&s, &ham)).unwrap_or_default();
    if !imzalar.is_empty() {
        ileti.push_str(&trf(" {}. Ayrıntı: Koruma sekmesi, E-imzalar.", &[&eimza::ozet(&imzalar)]));
    }
    o.eksikler.dedup();
    if !o.eksikler.is_empty() {
        ileti.push_str(&trf(" Gösterilemeyen: {}.", &[&o.eksikler.join(", ")]));
    }
    Ok((o.belge, imzalar, ileti))
}

struct Okunan {
    belge: Belge,
    eksikler: Vec<&'static str>,
}

fn xml_oku(xml: &str) -> Result<Okunan, String> {
    // XML'de geçersiz denetim karakterleri: konumlar kaymasın diye boşluk olur.
    let xml: String = xml
        .trim_start_matches('\u{feff}')
        .trim_start()
        .chars()
        .map(|c| if (c < ' ' && !matches!(c, '\t' | '\n' | '\r')) || matches!(c, '\u{fffe}' | '\u{ffff}') { ' ' } else { c })
        .collect();
    let doc = Document::parse(&xml).map_err(|e| trf("UYAP evrakının XML'i bozuk: {}", &[&e]))?;
    let kok = doc.root_element();
    if !kok.has_tag_name("template") {
        return Err(tr("bu bir UYAP evrakı (UDF) değil").into());
    }
    let cocuk = |ad: &str| kok.children().find(|c| c.has_tag_name(ad));
    let metin: String = cocuk("content").map(|c| c.children().filter_map(|t| t.text()).collect()).unwrap_or_default();
    let stiller = cocuk("styles").map(|s| s.children().filter(|c| c.is_element()).filter_map(|c| Some((c.attribute("name")?, c))).collect()).unwrap_or_default();
    let mut o = Okuyucu { havuz: metin.encode_utf16().collect(), stiller, resim_sira: 0, eksikler: Vec::new(), alan: 0 };

    let mut belge = Belge { sayfa: sayfa_oku(kok), ..Default::default() };
    o.alan = belge.sayfa.alan();
    if kok.descendants().any(|n| n.has_tag_name("bgImage") && n.attribute("bgImageData").is_some_and(|v| !v.trim().is_empty())) {
        o.eksikler.push(tr("arka plan resmi"));
    }
    let mut ps = Vec::new();
    if let Some(e) = cocuk("elements") {
        for n in e.children().filter(|c| c.is_element()) {
            match n.tag_name().name() {
                "header" => belge.ust = o.bilgi(n),
                "footer" => belge.alt = o.bilgi(n),
                _ => o.oge(n, &mut ps),
            }
        }
    }
    if ps.is_empty() && !metin.trim().is_empty() {
        // Biçim bölümü yok ya da boş: metin yine görünsün.
        ps = metin.trim_end().split('\n').map(Paragraf::yeni).collect();
    }
    if !ps.is_empty() {
        belge.paragraflar = ps;
    }
    Ok(Okunan { belge, eksikler: o.eksikler })
}

fn sayi(s: &str) -> Option<f32> {
    s.trim().parse::<f32>().ok().filter(|v| v.is_finite() && v.abs() < 20_000.0)
}

fn twip(punto: f32) -> i32 {
    (punto * 20.0).round() as i32
}

fn sayfa_oku(kok: Node) -> Sayfa {
    let mut s = Sayfa::default();
    let Some(p) = kok.descendants().find(|n| n.has_tag_name("pageFormat")) else { return s };
    if p.attribute("paperOrientation") == Some("0") {
        std::mem::swap(&mut s.en, &mut s.boy);
    }
    let kenar = |ad: &str, eski: u32, sinir: u32| p.attribute(ad).and_then(sayi).map_or(eski, |v| (twip(v).max(0) as u32).min(sinir));
    s.sol = kenar("leftMargin", s.sol, s.en * 2 / 5);
    s.sag = kenar("rightMargin", s.sag, s.en * 2 / 5);
    s.ust = kenar("topMargin", s.ust, s.boy * 2 / 5);
    s.alt = kenar("bottomMargin", s.alt, s.boy * 2 / 5);
    s
}

/// İşaretli ARGB → RGB.
fn renk(s: &str) -> Option<u32> {
    s.trim().parse::<i64>().ok().map(|v| v as u32 & 0xff_ffff)
}

/// Zemin rengine en yakın vurgu; beyazda vurgu yok.
fn vurgu(rgb: u32) -> Option<u8> {
    let k = |v: u32, i: u32| (v >> (16 - 8 * i) & 0xff) as i32;
    let uzaklik = |v: u32| (0..3).map(|i| (k(v, i) - k(rgb, i)).pow(2)).sum::<i32>();
    let (sira, d) = VURGULAR.iter().enumerate().map(|(i, v)| (i as u8, uzaklik(v.1))).min_by_key(|v| v.1)?;
    (uzaklik(0xff_ffff) > d).then_some(sira)
}

/// Numara türü → (şema, düzey). Düzey, istenen numara biçimini veren ilk düzeye çıkar.
fn numara(tur: &str, duzey: u8) -> (u8, u8) {
    use crate::liste::{duzey_bicimi, Tur};
    let bicim = if tur.contains("ROMAN_SMALL") {
        Tur::KucukRoma
    } else if tur.contains("ROMAN_BIG") {
        Tur::BuyukRoma
    } else if tur.contains("CHAR_SMALL") {
        Tur::KucukHarf
    } else if tur.contains("CHAR_BIG") {
        Tur::BuyukHarf
    } else {
        Tur::Arap
    };
    let ayrac = if tur.contains("PARENTHESIS") { ")" } else { "." };
    let ara = |tam: bool| (duzey..duzey + 3).flat_map(|d| (1..=5).map(move |s| (s, d))).find(|(s, d)| duzey_bicimi(*s, *d).0 == bicim && (!tam || duzey_bicimi(*s, *d).1 == ayrac));
    ara(true).or_else(|| ara(false)).unwrap_or((1, duzey))
}

struct Okuyucu<'a, 'i> {
    havuz: Vec<u16>,
    stiller: HashMap<&'a str, Node<'a, 'i>>,
    resim_sira: u32,
    eksikler: Vec<&'static str>,
    /// Yazı alanının eni (twip).
    alan: u32,
}

impl<'a, 'i> Okuyucu<'a, 'i> {
    /// Öğenin özelliği: kendisi, sonra `resolver` stil zinciri.
    fn kendi(&self, n: Node<'a, 'i>, ad: &str) -> Option<&'a str> {
        let mut n = n;
        for _ in 0..16 {
            if let Some(v) = n.attribute(ad) {
                return Some(v);
            }
            n = *self.stiller.get(n.attribute("resolver")?)?;
        }
        None
    }

    /// Metin parçasının özelliği: kendisinde yoksa paragrafından.
    fn oz(&self, n: Node<'a, 'i>, ad: &str) -> Option<&'a str> {
        self.kendi(n, ad).or_else(|| self.kendi(n.parent()?, ad))
    }

    fn parca_metni(&self, n: Node) -> String {
        let al = |ad: &str| n.attribute(ad).and_then(|v| v.trim().parse::<usize>().ok());
        let (Some(b), Some(u)) = (al("startOffset"), al("length")) else { return String::new() };
        let b = b.min(self.havuz.len());
        let s = b.saturating_add(u).min(self.havuz.len());
        String::from_utf16_lossy(&self.havuz[b..s]).replace(['\u{200b}', '\r'], "")
    }

    fn bicim(&self, n: Node<'a, 'i>) -> Bicim {
        let acik = |ad: &str| self.oz(n, ad) == Some("true");
        let aile = match self.oz(n, "family").unwrap_or("Times New Roman").trim() {
            // Java'nın mantıksal yazı tipleri.
            "Dialog" | "DialogInput" | "SansSerif" | "" => None,
            "Serif" => Some("Times New Roman"),
            "Monospaced" => Some("Courier New"),
            a => Some(a),
        };
        let punto = self.oz(n, "size").and_then(sayi).unwrap_or(12.0).clamp(1.0, 400.0);
        Bicim {
            kalin: acik("bold").then_some(true),
            italik: acik("italic").then_some(true),
            alti: acik("underline"),
            ustu: acik("strikethrough"),
            renk: self.oz(n, "foreground").and_then(renk).filter(|r| *r != 0),
            vurgu: self.oz(n, "background").and_then(renk).and_then(vurgu),
            punto: Some((punto * 2.0).round() as u16),
            yazi_tipi: aile.map(Rc::from),
            dikey: if acik("superscript") {
                Dikey::Ust
            } else if acik("subscript") {
                Dikey::Alt
            } else {
                Dikey::Normal
            },
            ..Default::default()
        }
    }

    fn resim(&mut self, n: Node) -> Option<Rc<Resim>> {
        let b64: String = n.attribute("imageData")?.split_whitespace().collect();
        let veri = base64::engine::general_purpose::STANDARD.decode(b64).ok()?;
        let (uzanti, tur) = match image::guess_format(&veri).ok()? {
            image::ImageFormat::Png => ("png", "image/png"),
            image::ImageFormat::Jpeg => ("jpeg", "image/jpeg"),
            image::ImageFormat::Gif => ("gif", "image/gif"),
            image::ImageFormat::Bmp => ("bmp", "image/bmp"),
            _ => return None,
        };
        let (gen, yuk) = image::ImageReader::new(Cursor::new(&veri)).with_guessed_format().ok()?.into_dimensions().ok()?;
        // Ölçü punto; yoksa resmin pikseli bir puntodur (Swing 72 dpi).
        let olcu = |ad: &str, yedek: u32| n.attribute(ad).and_then(sayi).filter(|v| *v > 0.0).unwrap_or(yedek as f32) * 4.0 / 3.0;
        self.resim_sira += 1;
        let mut r = Resim {
            en: olcu("width", gen),
            boy: olcu("height", yuk),
            kimlik: format!("rIdUdf{}", self.resim_sira),
            yeni: Some(YeniResim { ad: format!("udf-{}.{uzanti}", self.resim_sira), icerik_turu: tur.into() }),
            veri,
        };
        (r.en, r.boy) = r.sigdir(self.alan as f32 / crate::belge::TWIP);
        Some(Rc::new(r))
    }

    fn oge(&mut self, n: Node<'a, 'i>, ps: &mut Vec<Paragraf>) {
        match n.tag_name().name() {
            "paragraph" => self.paragraf(n, true, ps),
            "table" => match self.tablo(n) {
                Some(t) => ps.push(cizelge::paragraf(t)),
                None => self.icindekiler(n, ps),
            },
            "page-break" => {
                ps.push(Paragraf::yeni_blok(BlokTuru::SayfaSonu, crate::docx::sayfa_sonu_xml(), None));
                let mut ic = Vec::new();
                self.icindekiler(n, &mut ic);
                // Yer tutan boş paragraf yeni sayfayı aşağı itmesin.
                if ic.iter().any(|p| !p.metin.trim().is_empty() || p.tur != crate::belge::Tur::Duz) {
                    ps.append(&mut ic);
                }
            }
            _ => self.icindekiler(n, ps),
        }
    }

    fn icindekiler(&mut self, n: Node<'a, 'i>, ps: &mut Vec<Paragraf>) {
        for c in n.children().filter(|c| c.is_element()) {
            self.oge(c, ps);
        }
    }

    /// `blok`: yalnız resim taşıyan paragraf resim bloğu olabilir (hücrede olamaz).
    fn paragraf(&mut self, n: Node<'a, 'i>, blok: bool, ps: &mut Vec<Paragraf>) {
        let mut p = Paragraf::default();
        let mut resimler = Vec::new();
        for c in n.children().filter(|c| c.is_element()) {
            let mut bicim = self.bicim(c);
            let metin = if c.has_tag_name("image") {
                match self.resim(c) {
                    Some(r) => {
                        resimler.push(r.clone());
                        bicim.alan = Some(Alan::yeni(AlanTuru::Resim(r)));
                        RESIM_KARAKTERI.to_string()
                    }
                    None => {
                        self.eksikler.push(tr("resim"));
                        continue;
                    }
                }
            } else {
                self.parca_metni(c).replace(RESIM_KARAKTERI, "")
            };
            p.metin.push_str(&metin);
            p.dilimler.push(Dilim { uzunluk: metin.len(), bicim });
        }
        if p.dilimler.is_empty() {
            p.dilimler.push(Dilim { uzunluk: 0, bicim: self.bicim(n) });
        }
        // Paragrafın kendi satır sonu.
        if p.metin.ends_with('\n') {
            p.metin.pop();
        }
        p.duzelt();
        p.hiza = match self.kendi(n, "Alignment") {
            Some("1") => Hiza::Orta,
            Some("2") => Hiza::Sag,
            Some("3") => Hiza::IkiYana,
            _ => Hiza::Sol,
        };
        if blok && !resimler.is_empty() && p.metin.chars().all(|c| c == RESIM_KARAKTERI || c.is_whitespace()) {
            for r in resimler {
                let ham = crate::docx::resim_xml(&r.kimlik, 5000 + self.resim_sira, tr("Resim"), r.en, r.boy);
                ps.push(Paragraf { hiza: p.hiza, ..Paragraf::yeni_blok(BlokTuru::Resim, ham, Some(r)) });
            }
            return;
        }
        self.paragraf_bicimi(n, &mut p);
        ps.push(p);
    }

    fn paragraf_bicimi(&self, n: Node<'a, 'i>, p: &mut Paragraf) {
        let punto = |ad: &str| self.kendi(n, ad).and_then(sayi).unwrap_or(0.0);
        let dolu = |v: i32| (v != 0).then_some(v);
        let sol = punto("LeftIndent").max(0.0);
        let asili = punto("Hanging").max(0.0);
        p.aralik = Aralik {
            sol: dolu(twip(sol + asili)),
            sag: dolu(twip(punto("RightIndent").max(0.0))),
            once: Some(twip(punto("SpaceAbove").max(0.0)) as u32),
            sonra: Some(twip(punto("SpaceBelow").max(0.0)) as u32),
            satir: Some(Satir::Kat((240.0 * (1.0 + punto("LineSpacing").clamp(0.0, 9.0))).round() as u32)),
            ilk: dolu(twip(punto("FirstLineIndent") - asili)),
        };
        let duzey = self.kendi(n, "ListLevel").and_then(|v| v.parse::<u8>().ok()).unwrap_or(0).min(crate::liste::EN_COK_DUZEY - 2);
        // Yazıt'ın kendi listeleriyle karışmasın.
        let grup = 1000 + self.kendi(n, "ListId").and_then(|v| v.parse::<u32>().ok()).unwrap_or(0) % 100_000;
        let sema = if self.kendi(n, "Numbered") == Some("true") {
            Some(numara(self.kendi(n, "NumberType").unwrap_or(""), duzey))
        } else {
            (self.kendi(n, "Bulleted") == Some("true")).then_some((0, duzey))
        };
        if let Some((sema, duzey)) = sema {
            p.stil = Stil::Madde;
            p.liste = Some(Liste { sema, duzey, grup });
            (p.aralik.sol, p.aralik.ilk) = (None, None);
        }
        p.duraklar = duraklar(self.kendi(n, "TabSet"), sol, p.metin.matches('\t').count());
    }

    fn tablo(&mut self, n: Node<'a, 'i>) -> Option<Tablo> {
        let satirlar: Vec<Node> = n.children().filter(|c| c.has_tag_name("row")).collect();
        let yayilim = |h: Node, ad: [&str; 2]| ad.iter().find_map(|a| h.attribute(*a)).and_then(|v| v.trim().parse::<usize>().ok()).unwrap_or(1).max(1);
        let oranlar: Vec<f32> = n.attribute("columnSpans").map(|v| v.split(',').filter_map(sayi).map(|v| v.max(1.0)).collect()).unwrap_or_default();
        let bildirilen = n.attribute("columnCount").and_then(|v| v.trim().parse::<usize>().ok()).unwrap_or(EN_COK_SUTUN);
        // Satırlar ızgaraya yerleşir; `rowspan` alttaki satırlarda devam hücresi açar.
        let mut surenler: HashMap<usize, (usize, usize)> = HashMap::new(); // sütun → (kalan satır, yayılım)
        let mut izgara: Vec<Vec<Hucre>> = Vec::new();
        for s in &satirlar {
            let mut satir = Vec::new();
            let mut c = 0;
            let mut hucreler = s.children().filter(|h| h.has_tag_name("cell"));
            loop {
                if let Some((kalan, y)) = surenler.get_mut(&c) {
                    let y = *y;
                    satir.push(Hucre { yayilim: y as u16, dikey: Birlesim::Devam, ..Hucre::bos() });
                    *kalan -= 1;
                    if *kalan == 0 {
                        surenler.remove(&c);
                    }
                    c += y;
                    continue;
                }
                let Some(h) = hucreler.next() else {
                    // Sağda kalan süren hücreler.
                    match surenler.keys().filter(|k| **k > c).min() {
                        Some(k) => {
                            satir.push(Hucre { yayilim: (k - c) as u16, ..Hucre::bos() });
                            c = *k;
                            continue;
                        }
                        None => break,
                    }
                };
                if c >= EN_COK_SUTUN {
                    self.eksikler.push(tr("tablonun fazla sütunları"));
                    break;
                }
                let sagdaki = surenler.keys().filter(|k| **k > c).min().copied().unwrap_or(EN_COK_SUTUN);
                let y = yayilim(h, ["colspan", "colSpan"]).min(sagdaki - c).min(bildirilen.saturating_sub(c).max(1));
                let dusey = yayilim(h, ["rowspan", "rowSpan"]).min(satirlar.len());
                let mut paragraflar = Vec::new();
                for p in h.descendants().filter(|p| p.has_tag_name("paragraph")) {
                    self.paragraf(p, false, &mut paragraflar);
                }
                if paragraflar.is_empty() {
                    paragraflar.push(Paragraf::default());
                }
                let dolgu = ["fillColor", "background"].iter().find_map(|a| h.attribute(*a)).and_then(renk).filter(|r| *r != 0xff_ffff);
                satir.push(Hucre { paragraflar, yayilim: y as u16, dikey: if dusey > 1 { Birlesim::Bas } else { Birlesim::Yok }, dolgu, ozgun_pr: Vec::new() });
                if dusey > 1 {
                    surenler.insert(c, (dusey - 1, y));
                }
                c += y;
            }
            izgara.push(satir);
        }
        let genislik = |s: &[Hucre]| s.iter().map(|h| h.yayilim as usize).sum::<usize>();
        let sutun = izgara.iter().map(|s| genislik(s)).max().filter(|s| *s > 0)?;
        for s in &mut izgara {
            while genislik(s) < sutun {
                s.push(Hucre::bos());
            }
        }
        // Genişlikler oran sayılır: tablo yazı alanını doldurur.
        let oranlar = if oranlar.len() == sutun { oranlar } else { vec![1.0; sutun] };
        let toplam: f32 = oranlar.iter().sum();
        let yok = |v: Option<&str>| v == Some("borderNone");
        let hucreler: Vec<Node> = n.descendants().filter(|c| c.has_tag_name("cell")).collect();
        let cizgisiz = yok(n.attribute("border")) || hucreler.iter().all(|h| yok(h.attribute("border")) || h.attribute("borderSpec") == Some("0"));
        let mut t = Tablo::yeni(1, 1, self.alan);
        t.sutunlar = oranlar.iter().map(|o| (self.alan as f32 * o / toplam).round() as u32).collect();
        t.satirlar = izgara.into_iter().map(|hucreler| cizelge::Satir { hucreler, ozgun_pr: Vec::new() }).collect();
        t.kenarlik = match n.attribute("border") {
            _ if cizgisiz => Kenarlik::Yok,
            Some("borderOuter") => Kenarlik::Dis,
            _ => Kenarlik::Hepsi,
        };
        Some(t)
    }

    /// Üst/alt bilgi: tek satır yazı ve sayfa numarası.
    fn bilgi(&mut self, n: Node<'a, 'i>) -> crate::belge::Bilgi {
        let mut ps = Vec::new();
        self.icindekiler(n, &mut ps);
        if n.descendants().any(|c| c.has_tag_name("image")) {
            self.eksikler.push(tr("üst/alt bilgideki resim"));
        }
        let metin = |p: &Paragraf| p.metin.replace(RESIM_KARAKTERI, "").replace(['\t', '\n'], " ").trim().to_string();
        let ilk = ps.iter().find(|p| !metin(p).is_empty());
        crate::belge::Bilgi {
            hiza: ilk.map_or(Hiza::Sol, |p| p.hiza),
            metin: ps.iter().map(metin).filter(|m| !m.is_empty()).collect::<Vec<_>>().join(" "),
            // Numaranın yerini söyleyen kod (BSP32_…) belgelenmemiş: ortada gösterilir.
            numara: n.attribute("pageNumber-spec").map(|_| Hiza::Orta),
            ilk_sayfa: n.attribute("startPage").and_then(|v| v.trim().parse().ok()).unwrap_or(0),
            degisti: true,
            ..Default::default()
        }
    }
}

/// `TabSet` ("konum:hiza:öncü,…", sol girintiden punto) → duraklar. Swing son
/// duraktan sonraki her sekmede 5 punto, hiç durak yoksa 72 puntonun katına
/// ilerler; metindeki sekme sayısı kadar durak eklenerek aynısı sağlanır.
fn duraklar(tabset: Option<&str>, sol: f32, sekme: usize) -> Vec<Durak> {
    if sekme == 0 {
        return Vec::new();
    }
    let durak = |punto: f32, tur| Durak { konum: twip(sol + punto), tur };
    let mut v: Vec<(f32, DurakTuru)> = tabset
        .unwrap_or("")
        .split(',')
        .filter_map(|d| {
            let mut k = d.split(':');
            let konum = sayi(k.next()?)?;
            // Swing: 0 sol, 1 sağ, 2 orta, 4 ondalık.
            let tur = match k.next().map(str::trim) {
                Some("1" | "4") => DurakTuru::Sag,
                Some("2") => DurakTuru::Orta,
                _ => DurakTuru::Sol,
            };
            Some((konum, tur))
        })
        .collect();
    v.sort_by(|a, b| a.0.total_cmp(&b.0));
    v.truncate(EN_COK_DURAK);
    let (bas, adim) = v.last().map_or((0.0, 72.0), |d| (d.0, 5.0));
    let ek = sekme.min(EN_COK_DURAK - v.len());
    v.extend((1..=ek).map(|k| (bas + adim * k as f32, DurakTuru::Sol)));
    v.into_iter().map(|(k, t)| durak(k, t)).collect()
}

#[cfg(test)]
mod testler {
    use super::*;
    use std::io::Write;

    const PNG: &str = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==";

    /// Metin parçalarından UDF üretir: `{n}` yer tutucusu n. parçanın konumu ve uzunluğu olur.
    fn belge(parcalar: &[&str], ogeler: &str) -> String {
        let mut x = ogeler.to_string();
        let mut bas = 0;
        for (i, p) in parcalar.iter().enumerate() {
            let u = p.encode_utf16().count();
            x = x.replace(&format!("{{{i}}}"), &format!(r#"startOffset="{bas}" length="{u}""#));
            bas += u;
        }
        format!(
            r#"<?xml version="1.0" encoding="UTF-8" ?>

<template format_id="1.8" ><content><![CDATA[{}]]></content><properties><pageFormat mediaSizeName="1" leftMargin="70.86" rightMargin="42.5" topMargin="70.86" bottomMargin="70.86" paperOrientation="1"/></properties><elements>{x}</elements><styles><style name="hvl-default" size="12" family="Times New Roman" Alignment="0"/><style name="edf_1" resolver="hvl-default" bold="true"/></styles></template>"#,
            parcalar.concat()
        )
    }

    fn oku_xml(parcalar: &[&str], ogeler: &str) -> Belge {
        xml_oku(&belge(parcalar, ogeler)).unwrap_or_else(|e| panic!("{e}")).belge
    }

    #[test]
    fn metin_bicim_ve_stil_zinciri() {
        // Emoji UTF-16'da iki birim: sonraki konumlar kaymamalı.
        let b = oku_xml(
            &["😀 T.C.", "\n", "kırmızı", "\n"],
            r#"<paragraph Alignment="1" resolver="hvl-default"><content resolver="edf_1" size="11" {0}/><content resolver="hvl-default" {1}/></paragraph>
            <paragraph Alignment="3" resolver="hvl-default" FirstLineIndent="35.4375" SpaceAbove="1.0" LineSpacing="0.5"><content foreground="-65536" underline="true" {2}/><content {3}/></paragraph>"#,
        );
        assert_eq!(b.paragraflar.len(), 2);
        let (a, k) = (&b.paragraflar[0], &b.paragraflar[1]);
        assert_eq!((a.metin.as_str(), a.hiza), ("😀 T.C.", Hiza::Orta));
        let bc = &a.dilimler[0].bicim;
        assert_eq!((bc.kalin, bc.punto, bc.yazi_tipi.as_deref()), (Some(true), Some(22), Some("Times New Roman")));
        assert_eq!((k.metin.as_str(), k.hiza), ("kırmızı", Hiza::IkiYana));
        assert_eq!((k.dilimler[0].bicim.renk, k.dilimler[0].bicim.alti, k.dilimler[0].bicim.punto), (Some(0xff0000), true, Some(24)));
        assert_eq!((k.aralik.ilk, k.aralik.once, k.aralik.satir), (Some(709), Some(20), Some(Satir::Kat(360))));
        assert_eq!((b.sayfa.sol, b.sayfa.sag), (1417, 850));
    }

    #[test]
    fn duraklar_ve_asili_girinti() {
        let b = oku_xml(&["ESAS NO\t\t: 1\n"], r#"<paragraph TabSet="183.0:0:0" Hanging="184.0" LeftIndent="0.0"><content {0}/></paragraph>"#);
        let p = &b.paragraflar[0];
        assert_eq!(p.duraklar.iter().map(|d| d.konum).collect::<Vec<_>>(), [3660, 3760, 3860]);
        assert_eq!((p.aralik.sol, p.aralik.ilk, p.kutu_sol(), p.satir_girintisi()), (Some(3680), Some(-3680), 0, -3680));
        assert_eq!(duraklar(Some("83.0:2:0"), 0.0, 1)[0], Durak { konum: 1660, tur: DurakTuru::Orta });
        assert_eq!(duraklar(None, 10.0, 2).iter().map(|d| d.konum).collect::<Vec<_>>(), [1640, 3080]);
        assert_eq!(duraklar(Some("83.0:2:0"), 0.0, 500).len(), EN_COK_DURAK);
    }

    #[test]
    fn resim_satir_ici_ve_blok() {
        let b = oku_xml(
            &["x", " imzalıdır\n", "x", "\n"],
            &format!(r#"<paragraph><image imageData="{PNG}" {{0}}/><content {{1}}/></paragraph><paragraph Alignment="1"><image imageData="{PNG}" width="75" height="30" {{2}}/><content {{3}}/></paragraph>"#),
        );
        assert_eq!(b.paragraflar[0].metin, "\u{fffc} imzalıdır");
        assert!(matches!(b.paragraflar[0].dilimler[0].bicim.alan.as_deref().map(|a| &a.tur), Some(AlanTuru::Resim(_))));
        let r = b.paragraflar[1].resim.as_ref().unwrap();
        assert_eq!((b.paragraflar[1].blok, r.en, r.boy), (BlokTuru::Resim, 100.0, 40.0));
        assert!(b.duz_metin().starts_with(" imzalıdır\n"));
        // DOCX ve ODT'ye resimler de geçer.
        let mut t = Cursor::new(Vec::new());
        crate::docx::yaz(&b, &mut t).unwrap();
        let v = t.into_inner();
        assert!(parca(&v, "word/media/udf-1.png").is_some() && parca(&v, "word/media/udf-2.png").is_some());
        assert_eq!(String::from_utf8(parca(&v, "word/document.xml").unwrap()).unwrap().matches("<w:drawing>").count(), 2);
        let mut t = Cursor::new(Vec::new());
        crate::odt::yaz(&b, &mut t).unwrap();
        assert!(parca(&t.into_inner(), "Pictures/resim2.png").is_some());
    }

    #[test]
    fn tablo_birlesimleri() {
        let h = |i: usize, ek: &str| format!(r#"<cell {ek}><paragraph><content {{{i}}}/></paragraph></cell>"#);
        let b = oku_xml(
            &["a\n", "b\n", "c\n", "d\n", "e\n"],
            &format!(
                r#"<table columnCount="3" columnSpans="100,100,200" border="borderCell"><row>{}{}</row><row>{}{}</row><row>{}</row></table>"#,
                h(0, r#"rowspan="2""#), h(1, r#"colspan="2""#), h(2, r#"fillColor="-256""#), h(3, ""), h(4, r#"colspan="9""#)
            ),
        );
        let t = b.paragraflar[0].tablo.as_ref().unwrap();
        let ozet: Vec<Vec<(String, u16, Birlesim)>> = t.satirlar.iter().map(|s| s.hucreler.iter().map(|h| (h.metin(), h.yayilim, h.dikey)).collect()).collect();
        use Birlesim::*;
        assert_eq!(ozet[0], [("a".into(), 1, Bas), ("b".into(), 2, Yok)]);
        assert_eq!(ozet[1], [(String::new(), 1, Devam), ("c".into(), 1, Yok), ("d".into(), 1, Yok)]);
        assert_eq!(t.satirlar[1].hucreler[1].dolgu, Some(0xffff00));
        assert_eq!(t.satirlar.iter().map(|s| s.hucreler.iter().map(|h| h.yayilim).sum::<u16>()).max(), Some(t.sutunlar.len() as u16));
    }

    #[test]
    fn liste_sayfa_sonu_ve_bilgiler() {
        let b = oku_xml(
            &["Üst\n", "bir\n", "iki\n", "\u{200b}", "son\n", "\n"],
            r#"<header startPage="2"><paragraph Alignment="1"><content {0}/></paragraph></header>
            <paragraph Numbered="true" ListId="1" ListLevel="0" NumberType="NUMBER_TYPE_CHAR_SMALL_PARENTHESIS"><content {1}/></paragraph>
            <paragraph Numbered="true" ListId="1" ListLevel="0" NumberType="NUMBER_TYPE_CHAR_SMALL_PARENTHESIS"><content {2}/></paragraph>
            <page-break><paragraph><content {3}/></paragraph></page-break><paragraph><content {4}/></paragraph>
            <footer pageNumber-spec="BSP32_40"><paragraph><content {5}/></paragraph></footer>"#,
        );
        assert_eq!(crate::liste::etiketler(&b.paragraflar)[..2], [Some("a)".to_string()), Some("b)".to_string())]);
        assert_eq!(b.paragraflar[2].blok, BlokTuru::SayfaSonu);
        assert_eq!((b.paragraflar.len(), b.paragraflar[3].metin.as_str()), (4, "son"));
        assert_eq!((b.ust.metin.as_str(), b.ust.hiza, b.ust.ilk_sayfa), ("Üst", Hiza::Orta, 2));
        assert_eq!((b.alt.numara, b.alt.ilk_sayfa), (Some(Hiza::Orta), 0));
        // "İlk sayfada yok" DOCX'te de korunur, sayfa numarası ilk sayfada kalır.
        let mut t = Cursor::new(Vec::new());
        crate::docx::yaz(&b, &mut t).unwrap();
        let g = crate::docx::oku(Cursor::new(t.into_inner())).unwrap();
        assert_eq!((g.ust.metin.as_str(), g.ust.ilk_sayfa, g.alt.ilk_sayfa), ("Üst", 2, 0));
        for (tur, son) in [("NUMBER_TYPE_NUMBER_DOT", "1."), ("NUMBER_TYPE_ROMAN_BIG_DOT", "I."), ("NUMBER_TYPE_ROMAN_SMALL_PARENTHESIS", "i)"), ("NUMBER_TYPE_CHAR_BIG_DOT", "A.")] {
            let (s, d) = numara(tur, 0);
            let (t, a) = crate::liste::duzey_bicimi(s, d);
            assert_eq!(format!("{}{a}", crate::liste::sayi_yaz(1, t)), son);
        }
    }

    #[test]
    fn paket_acilir_uzerine_yazilmaz() {
        let mut z = zip::ZipWriter::new(Cursor::new(Vec::new()));
        for (ad, v) in [("content.xml", belge(&["merhaba\n"], "<paragraph><content {0}/></paragraph>")), ("sign.sgn", "imza".into())] {
            z.start_file(ad, zip::write::FileOptions::default()).unwrap();
            z.write_all(v.as_bytes()).unwrap();
        }
        let v = z.finish().unwrap().into_inner();
        assert!(udf_mi(&v));
        let yol = std::env::temp_dir().join(format!("yazit-udf-{}.udf", std::process::id()));
        std::fs::write(&yol, &v).unwrap();
        let a = crate::dosya::ac(&yol, None).unwrap();
        assert_eq!(a.belge.paragraflar[0].metin, "merhaba");
        assert!(a.bilgi.unwrap().contains("E-İMZA GEÇERSİZ"));
        assert!(a.eimza.len() == 1 && !a.eimza[0].gecerli());
        assert!(crate::dosya::kaydet(&a.belge, &yol, &crate::dosya::Sifre::Yok, false).is_err());
        assert_eq!(std::fs::read(&yol).unwrap(), v);
        std::fs::remove_file(&yol).unwrap();
        // Bozuk girdiler hata verir, çökmez.
        assert!(oku(b"PK\x03\x04bozuk").is_err());
        assert!(oku(b"<html/>").is_err());
        let b = oku_xml(&["kısa"], r#"<paragraph><content startOffset="99" length="5"/><content startOffset="2" length="18446744073709551615"/></paragraph>"#);
        assert_eq!(b.paragraflar[0].metin, "sa");
    }
}
