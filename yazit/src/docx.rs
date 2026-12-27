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

use bacak_sdk::dil::{tr, trf};
use std::collections::{HashMap, HashSet};
use std::io::{Read, Seek, Write};
use std::rc::Rc;

use roxmltree::{Document, Node};

use crate::belge::{
    Alan, AlanTuru, Aralik, Belge, Bicim, Bilgi, BlokTuru, BolumTuru, Dikey, Dilim, Durak, DurakTuru, Filigran, Hiza, Iz, IzTuru, Kaynak, Kopru, Nesne, Ozgun, Paragraf, Resim, Satir, Sayfa, Stil, Sutun, Tur,
    VURGULAR,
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
            Hata::Zip(e) => f.write_str(&trf("DOCX paketi okunamadı: {}", &[&e])),
            Hata::Io(e) => write!(f, "{e}"),
            Hata::Xml(e) => f.write_str(&trf("DOCX içeriği bozuk: {}", &[&e])),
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

/// Paket bir Word belgesi mi.
pub fn docx_mi(bayt: &[u8]) -> bool {
    zip::ZipArchive::new(std::io::Cursor::new(bayt)).is_ok_and(|mut z| z.by_name("word/document.xml").is_ok())
}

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
            return Err(Hata::Bicim(tr("Belge çok büyük")));
        }
        parcalar.push((d.name().to_string(), icerik));
    }
    let metin = |ad: &str| {
        parcalar
            .iter()
            .find(|(a, _)| a == ad)
            .map(|(_, b)| String::from_utf8_lossy(b).into_owned())
    };
    let govde = metin("word/document.xml").ok_or(Hata::Bicim(tr("Bu bir Word belgesi değil (word/document.xml yok)")))?;
    let stiller = metin("word/styles.xml").unwrap_or_default();
    let bag = Baglam::paketten(&parcalar);
    let mut belge = oku_xml_ile(&govde, &stiller, &bag)?;
    resimleri_bagla(&mut belge, &parcalar);
    if let Some(a) = metin("word/settings.xml") {
        belge.koruma = koruma_oku(&a);
        belge.izle = izleme_ayari(&a);
        belge.heceleme = ayar_acik(&a, "autoHyphenation");
    }
    belge.yorumlar = bag.yorumlar.clone();
    if let Some(k) = belge.kaynak.as_mut() {
        let mut parcalar = parcalar;
        crate::kuantum::imzayi_ayikla(&mut parcalar);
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
        if ust {
            bilgi.filigran = filigran_oku(doc.root_element());
        }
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
                } else if metin.contains("Sayfa") || metin.contains(crate::belge::numara_kalibi(1).trim_matches(|c: char| !c.is_alphabetic())) {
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
        // İlk sayfa farklı ve onun kendi bilgisi yok: ikinci sayfadan başlar.
        if k.govde_son.contains("<w:titlePg/>") && !basvurular(&k.govde_son, etiket).iter().any(|(tur, _)| tur == "first") {
            bilgi.ilk_sayfa = 2;
        }
        if ust {
            belge.ust = bilgi;
        } else {
            belge.alt = bilgi;
        }
    }
}

/// Üst bilgideki filigran (VML `v:textpath` yazılı şekil).
fn filigran_oku(kok: Node) -> Option<Filigran> {
    let yol = kok.descendants().find(|d| d.tag_name().name() == "textpath" && d.attribute("string").is_some())?;
    let metin = yol.attribute("string")?.trim().to_string();
    if metin.is_empty() {
        return None;
    }
    let sekil = yol.parent()?;
    let capraz = sekil.attribute("style").is_some_and(|s| s.replace(' ', "").contains("rotation:315"));
    Some(Filigran { metin, capraz })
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
#[cfg(test)]
pub fn oku_xml(govde: &str, stiller: &str) -> Result<Belge, Hata> {
    oku_xml_ile(govde, stiller, &Baglam::default())
}

pub fn oku_xml_ile(govde: &str, stiller: &str, bag: &Baglam) -> Result<Belge, Hata> {
    let stil_adlari = stil_adlari(stiller)?;
    let doc = Document::parse(govde)?;
    let body = doc
        .descendants()
        .find(|n| w(n, "body"))
        .ok_or(Hata::Bicim(tr("Belge gövdesi (w:body) yok")))?;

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
            // Paragraf sonundaki bölüm sonu ayrı blok olur; yazarken geri girer.
            let bolum = cocuk(*c, "pPr").and_then(|n| cocuk(n, "sectPr")).map(|n| n.range());
            let mut p = paragraf_oku(*c, govde, &stil_adlari, bag);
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
            if let (Some(tur), true, true, None) = (buyuk, harf_uygun, cocuklar.get(sira + 1).is_some_and(|n| w(n, "p")), &bolum) {
                bekleyen_harf = Some((p, tur));
                continue;
            }
            if let Some(r) = bolum {
                let sect = &govde[r.clone()];
                let (bas, son) = (r.start - c.range().start, r.end - c.range().start);
                if let Some(o) = p.ozgun.first_mut().and_then(Rc::get_mut) {
                    if o.ham.get(bas..son) == Some(sect) {
                        o.ham.replace_range(bas..son, "");
                    }
                    o.ppr.retain(|(ad, _)| ad != "sectPr");
                }
                paragraflar.push(p);
                paragraflar.push(crate::bolum::blok(sect.to_string()));
                continue;
            }
            paragraflar.push(p);
        } else if w(c, "sectPr") && sira == cocuklar.len() - 1 {
            govde_son = ham.to_string();
        } else if let Some(t) = w(c, "tbl").then(|| tablo_oku(*c, govde, &stil_adlari, bag)).flatten() {
            let mut p = crate::cizelge::paragraf(t);
            p.ozgun = vec![Rc::new(Ozgun { ham: ham.to_string(), onceki: std::mem::take(&mut gorunmez), ..Default::default() })];
            paragraflar.push(p);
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

    // Dipnot numaraları ve alan metinleri; özgün imza buna göre (açılan
    // belge değişmiş sayılmasın).
    let degisen = crate::belge::alanlari_guncelle(&mut paragraflar);
    for (i, _) in degisen {
        let imza = paragraflar[i].imza();
        if let Some(o) = paragraflar[i].ozgun.first_mut().and_then(Rc::get_mut) {
            o.imza = imza;
        }
    }
    let mut belge = Belge::yeni(paragraflar);
    belge.sayfa = sayfa_oku(kok, cocuklar.last().copied().filter(|c| w(c, "sectPr")));
    belge.kaynak = Some(Rc::new(Kaynak { parcalar: Vec::new(), govde_bas, govde_son }));
    Ok(belge)
}

/// Son bölümün sayfa boyutu, kenarları, satır numaraları ve sayfa rengi.
fn sayfa_oku(kok: Node, bolum: Option<Node>) -> Sayfa {
    let mut s = Sayfa::default();
    let sayi = |n: &Node, ad: &str| w_attr(n, ad).and_then(|v| v.split('.').next()?.parse::<i64>().ok()).map(|v| v.unsigned_abs() as u32);
    if let Some(b) = bolum {
        if let Some(n) = cocuk(b, "pgSz") {
            s.en = sayi(&n, "w").filter(|v| *v > 1000).unwrap_or(s.en);
            s.boy = sayi(&n, "h").filter(|v| *v > 1000).unwrap_or(s.boy);
        }
        if let Some(n) = cocuk(b, "pgMar") {
            s.ust = sayi(&n, "top").unwrap_or(s.ust);
            s.alt = sayi(&n, "bottom").unwrap_or(s.alt);
            s.sol = sayi(&n, "left").unwrap_or(s.sol);
            s.sag = sayi(&n, "right").unwrap_or(s.sag);
        }
        s.satir_no = cocuk(b, "lnNumType").is_some();
        if let Some(n) = cocuk(b, "cols") {
            s.sutun = sutun_oku(n);
        }
        s.tur = cocuk(b, "type").and_then(|n| w_attr(&n, "val").map(BolumTuru::wordden)).unwrap_or_default();
    }
    s.renk = kok.children().find(|c| w(c, "background")).and_then(|n| w_attr(&n, "color")).and_then(onaltilik);
    s
}

/// `w:cols`: sayı, aralık, eşit değilse sütun enleri.
fn sutun_oku(n: Node) -> Sutun {
    let sayi = |n: &Node, ad: &str| w_attr(n, ad).and_then(|v| v.split('.').next()?.parse::<u32>().ok());
    let mut s = Sutun { sayi: sayi(&n, "num").unwrap_or(1).clamp(1, 45) as u8, bosluk: sayi(&n, "space").unwrap_or(720), enler: Vec::new() };
    if matches!(w_attr(&n, "equalWidth"), Some("0" | "false" | "off")) {
        let sutunlar: Vec<Node> = n.children().filter(|c| w(c, "col")).collect();
        s.enler = sutunlar.iter().filter_map(|c| sayi(c, "w")).collect();
        if let Some(b) = sutunlar.first().and_then(|c| sayi(c, "space")) {
            s.bosluk = b;
        }
        if !s.enler.is_empty() {
            s.sayi = s.enler.len().min(45) as u8;
        }
    }
    s
}

/// Sütun öğesi (tek sütunda yok).
fn sutun_xml(s: &Sayfa) -> Option<String> {
    let k = &s.sutun;
    if k.sayi <= 1 {
        return None;
    }
    if k.enler.is_empty() {
        return Some(format!(r#"<w:cols w:num="{}" w:space="{}"/>"#, k.sayi, k.bosluk));
    }
    let yerler = k.yerler(s.alan());
    let mut x = format!(r#"<w:cols w:num="{}" w:space="{}" w:equalWidth="0">"#, yerler.len(), k.bosluk);
    for (i, (_, en)) in yerler.iter().enumerate() {
        if i + 1 < yerler.len() {
            x.push_str(&format!(r#"<w:col w:w="{en}" w:space="{}"/>"#, k.bosluk));
        } else {
            x.push_str(&format!(r#"<w:col w:w="{en}"/>"#));
        }
    }
    x.push_str("</w:cols>");
    Some(x)
}

/// Bölüm özelliklerinin sayfa öğeleri (`w:sectPr` çocukları).
fn sayfa_ogeleri(s: &Sayfa, ozgun_kenar: Option<&str>) -> Vec<(&'static str, String)> {
    // Üst/alt bilgi uzaklığı ve cilt payı özgünden kalır.
    let ek = |ad: &str, varsayilan: &str| {
        ozgun_kenar
            .and_then(|k| ozellik_degeri(k, &format!("w:{ad}")))
            .unwrap_or_else(|| varsayilan.to_string())
    };
    let yon = if s.yatay() { r#" w:orient="landscape""# } else { "" };
    let mut v = Vec::new();
    if s.tur != BolumTuru::SonrakiSayfa {
        v.push(("type", format!(r#"<w:type w:val="{}"/>"#, s.tur.word())));
    }
    v.extend([
        ("pgSz", format!(r#"<w:pgSz w:w="{}" w:h="{}"{yon}/>"#, s.en, s.boy)),
        (
            "pgMar",
            format!(
                r#"<w:pgMar w:top="{}" w:right="{}" w:bottom="{}" w:left="{}" w:header="{}" w:footer="{}" w:gutter="{}"/>"#,
                s.ust,
                s.sag,
                s.alt,
                s.sol,
                ek("header", "708"),
                ek("footer", "708"),
                ek("gutter", "0")
            ),
        ),
    ]);
    if s.satir_no {
        v.push(("lnNumType", r#"<w:lnNumType w:countBy="1" w:restart="continuous"/>"#.to_string()));
    }
    if let Some(x) = sutun_xml(s) {
        v.push(("cols", x));
    }
    v
}

/// Açılış etiketindeki özelliğin değeri (`w:header="708"` → "708").
fn ozellik_degeri(etiket: &str, ad: &str) -> Option<String> {
    let i = etiket.find(&format!(" {ad}=\""))? + ad.len() + 3;
    let j = etiket[i..].find('"')?;
    Some(etiket[i..i + j].to_string())
}

/// `w:sectPr` çocuklarının şema sırası.
const BOLUM_SIRA: &[&str] = &[
    "headerReference", "footerReference", "footnotePr", "endnotePr", "type", "pgSz", "pgMar", "paperSrc", "pgBorders",
    "lnNumType", "pgNumType", "cols", "formProt", "vAlign", "noEndnote", "titlePg", "textDirection", "bidi",
    "rtlGutter", "docGrid", "printerSettings", "bilinmeyen", "sectPrChange",
];

/// Kök öğenin ad alanı bildirimleri (gövde parçalarını ayrıştırmak için).
fn ad_alanlari(govde_bas: &str) -> String {
    // XML bildirimi ve yorumlardan sonraki ilk öğe kök öğedir.
    let mut b = 0;
    while let Some(j) = govde_bas[b..].find('<') {
        b += j;
        if !govde_bas[b..].starts_with("<?") && !govde_bas[b..].starts_with("<!") {
            break;
        }
        b += 1;
    }
    let son = govde_bas[b..].find('>').map_or(govde_bas.len(), |e| b + e);
    let etiket = &govde_bas[b..son];
    let mut cikti = String::new();
    let mut i = 0;
    while let Some(j) = etiket[i..].find("xmlns") {
        let k = i + j;
        let Some(t1) = etiket[k..].find('"') else { break };
        let Some(t2) = etiket[k + t1 + 1..].find('"') else { break };
        let e = k + t1 + 1 + t2 + 1;
        cikti.push(' ');
        cikti.push_str(&etiket[k..e]);
        i = e;
    }
    cikti
}

/// Son bölümün sayfa öğelerini (boyut, kenar, satır numarası) değiştirir.
fn bolum_sayfasi(govde_son: &str, govde_bas: &str, s: &Sayfa) -> String {
    let sarmal_bas = format!("<yazit-sarmal{}>", ad_alanlari(govde_bas));
    let xml = format!("{sarmal_bas}{govde_son}</yazit-sarmal>");
    let Ok(doc) = Document::parse(&xml) else { return govde_son.to_string() };
    let Some(bolum) = doc.root_element().children().rfind(|c| w(c, "sectPr")) else {
        let ic: String = sayfa_ogeleri(s, None).into_iter().map(|(_, x)| x).collect();
        return format!("{govde_son}<w:sectPr>{ic}</w:sectPr>");
    };
    let liste = cocuk_listesi(bolum, &xml);
    let ozgun_kenar = liste.iter().find(|(ad, _)| ad == "pgMar").map(|(_, x)| x.clone());
    let mut kaldir = vec!["pgSz", "pgMar"];
    let mut ekle = sayfa_ogeleri(s, ozgun_kenar.as_deref());
    let numara_vardi = liste.iter().any(|(ad, _)| ad == "lnNumType");
    if numara_vardi && s.satir_no {
        // Özgün numaralama (aralık, başlangıç) korunur.
        ekle.retain(|(ad, _)| *ad != "lnNumType");
    } else {
        kaldir.push("lnNumType");
    }
    let tur = cocuk(bolum, "type").and_then(|n| w_attr(&n, "val").map(BolumTuru::wordden)).unwrap_or_default();
    if tur == s.tur {
        // Tür değişmedi: özgünü (nextColumn vb.) kalır.
        ekle.retain(|(ad, _)| *ad != "type");
    } else {
        kaldir.push("type");
    }
    if cocuk(bolum, "cols").map(sutun_oku) == Some(s.sutun.clone()) {
        // Sütunlar değişmedi: özgünü (ayırıcı çizgi vb.) kalır.
        ekle.retain(|(ad, _)| *ad != "cols");
    } else {
        kaldir.push("cols");
    }
    let yeni = ozellik_duzenle(&liste, &kaldir, ekle, BOLUM_SIRA);
    let r = bolum.range();
    let fark = sarmal_bas.len();
    let (b, e) = (r.start - fark, r.end - fark);
    let ham = &govde_son[b..e];
    let acilis_son = ham.find('>').map_or(ham.len(), |i| i + 1);
    let mut acilis = ham[..acilis_son].to_string();
    if acilis.ends_with("/>") {
        acilis.truncate(acilis.len() - 2);
        acilis.push('>');
    }
    let ic: String = yeni.into_iter().map(|(_, x)| x).collect();
    format!("{}{acilis}{ic}</w:sectPr>{}", &govde_son[..b], &govde_son[e..])
}

/// Bölüm XML'i ayrıştırılırken kullanılan ad alanları.
const BOLUM_AD_ALANLARI: &str = r#"<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:w14="http://schemas.microsoft.com/office/word/2010/wordml" xmlns:w15="http://schemas.microsoft.com/office/word/2012/wordml" xmlns:mc="http://schemas.openxmlformats.org/markup-compatibility/2006">"#;

/// Bölüm sonu bloğunun `w:sectPr`'sinden sayfa özellikleri.
pub fn bolum_oku(sectpr: &str) -> Sayfa {
    let xml = format!("{BOLUM_AD_ALANLARI}{sectpr}</w:document>");
    let Ok(doc) = Document::parse(&xml) else { return Sayfa::default() };
    let b = doc.root_element().children().find(|c| w(c, "sectPr"));
    sayfa_oku(doc.root_element(), b)
}

/// `w:sectPr`'nin sayfa özelliklerini değiştirir (başvurular ve bilinmeyenler kalır).
pub fn bolum_yaz(sectpr: &str, s: &Sayfa) -> String {
    if sectpr.trim().is_empty() {
        let ic: String = sayfa_ogeleri(s, None).into_iter().map(|(_, x)| x).collect();
        return format!("<w:sectPr>{ic}</w:sectPr>");
    }
    bolum_sayfasi(sectpr, BOLUM_AD_ALANLARI, s)
}

/// Gövde sonundaki (son bölümün) `w:sectPr`'si.
pub fn son_bolum(govde_son: &str) -> Option<String> {
    let b = govde_son.find("<w:sectPr")?;
    let acilis = govde_son[b..].find('>').map(|i| b + i + 1)?;
    if govde_son[..acilis].ends_with("/>") {
        return Some(govde_son[b..acilis].to_string());
    }
    let e = govde_son[b..].find("</w:sectPr>").map(|i| b + i + "</w:sectPr>".len())?;
    Some(govde_son[b..e].to_string())
}

/// Paragraf XML'inin `w:pPr`'sine bölüm özelliklerini koyar (`w:pPrChange`'den önce).
fn ppr_icine(p: &str, sect: &str) -> Option<String> {
    let b = p.match_indices("<w:p").map(|(i, _)| i).find(|&i| matches!(p.as_bytes().get(i + 4), Some(b'>' | b' ' | b'/')))?;
    let ac_son = p[b..].find('>').map(|i| b + i + 1)?;
    if p[..ac_son].ends_with("/>") {
        let acilis = &p[b..ac_son - 2];
        return Some(format!("{}{acilis}><w:pPr>{sect}</w:pPr></w:p>{}", &p[..b], &p[ac_son..]));
    }
    let geri = &p[ac_son..];
    if let Some(kalan) = geri.strip_prefix("<w:pPr/>") {
        return Some(format!("{}<w:pPr>{sect}</w:pPr>{kalan}", &p[..ac_son]));
    }
    if !(geri.starts_with("<w:pPr>") || geri.starts_with("<w:pPr ")) {
        return Some(format!("{}<w:pPr>{sect}</w:pPr>{geri}", &p[..ac_son]));
    }
    let kapanis = ac_son + geri.find("</w:pPr>")?;
    let yer = p[ac_son..kapanis].find("<w:pPrChange").map_or(kapanis, |i| ac_son + i);
    Some(format!("{}{sect}{}", &p[..yer], &p[yer..]))
}

/// Bölüm sonu bloğunu yazar: önceki öğe paragrafsa (`p_bas`'tan başlayan)
/// onun `w:pPr`'sine girer, değilse boş paragraf olur.
fn bolum_sonu_yaz(x: &mut String, p_bas: Option<usize>, sect: &str, basvuru: &[(&str, Option<String>)]) {
    let sect = if basvuru.iter().any(|(_, k)| k.is_some()) { bolum_duzenle(sect, basvuru) } else { sect.to_string() };
    if let Some(b) = p_bas.filter(|&b| b < x.len() && (x.ends_with("</w:p>") || x.ends_with("/>"))) {
        if let Some(yeni) = ppr_icine(&x[b..], &sect) {
            x.truncate(b);
            x.push_str(&yeni);
            return;
        }
    }
    x.push_str(&format!("<w:p><w:pPr>{sect}</w:pPr></w:p>"));
}

/// Sayfa rengini (`w:background`) gövde başına koyar ya da kaldırır.
fn govde_basi_rengi(govde_bas: &str, renk: Option<u32>) -> String {
    let mut s = govde_bas.to_string();
    if let Some(b) = s.find("<w:background") {
        let acilis = s[b..].find('>').map_or(s.len(), |i| b + i + 1);
        let e = if s[..acilis].ends_with("/>") {
            acilis
        } else {
            s[b..].find("</w:background>").map_or(acilis, |i| b + i + "</w:background>".len())
        };
        s.replace_range(b..e, "");
    }
    if let (Some(r), Some(i)) = (renk, s.rfind("<w:body")) {
        s.insert_str(i, &format!(r#"<w:background w:color="{r:06X}"/>"#));
    }
    s
}

/// Word sayfa rengini ancak `w:displayBackgroundShape` varsa gösterir.
fn ayarlara_zemin(ayarlar: &str) -> Option<String> {
    if ayarlar.contains("displayBackgroundShape") {
        return None;
    }
    let doc = Document::parse(ayarlar).ok()?;
    // Şemada ondan önce gelebilenler.
    const ONCE: [&str; 6] = ["writeProtection", "view", "zoom", "removePersonalInformation", "removeDateAndTime", "doNotDisplayPageBoundaries"];
    let kok = doc.root_element();
    let yer = match kok.children().filter(|c| c.is_element()).find(|c| !ONCE.contains(&c.tag_name().name())) {
        Some(c) => c.range().start,
        None => ayarlar.rfind("</")?,
    };
    Some(format!("{}<w:displayBackgroundShape/>{}", &ayarlar[..yer], &ayarlar[yer..]))
}

fn koruma_oku(ayarlar: &str) -> Option<crate::ofis_sifre::Koruma> {
    let doc = Document::parse(ayarlar).ok()?;
    let n = doc.root_element().children().find(|c| w(c, "documentProtection"))?;
    crate::ofis_sifre::Koruma::oku(&n)
}

/// `w:settings` içinde `documentProtection`'dan önce gelebilen öğeler (şema sırası).
const KORUMADAN_ONCE: [&str; 34] = [
    "writeProtection", "view", "zoom", "removePersonalInformation", "removeDateAndTime", "doNotDisplayPageBoundaries",
    "displayBackgroundShape", "printPostScriptOverText", "printFractionalCharacterWidth", "printFormsData", "embedTrueTypeFonts",
    "embedSystemFonts", "saveSubsetFonts", "saveFormsData", "mirrorMargins", "alignBordersAndEdges", "bordersDoNotSurroundHeader",
    "bordersDoNotSurroundFooter", "gutterAtTop", "hideSpellingErrors", "hideGrammaticalErrors", "activeWritingStyle", "proofState",
    "formsDesign", "attachedTemplate", "linkStyles", "stylePaneFormatFilter", "stylePaneSortMethod", "documentType", "mailMerge",
    "revisionView", "trackRevisions", "doNotTrackMoves", "doNotTrackFormatting",
];

/// Ayarlardaki belge korumasını değiştirir (`None`: kaldırır).
fn ayarlara_koruma(ayarlar: &str, koruma: Option<&crate::ofis_sifre::Koruma>) -> Option<String> {
    let doc = Document::parse(ayarlar).ok()?;
    let kok = doc.root_element();
    let mut s = ayarlar.to_string();
    if let Some(eski) = kok.children().find(|c| w(c, "documentProtection")) {
        s.replace_range(eski.range(), "");
    }
    let Some(k) = koruma else { return Some(s) };
    let doc = Document::parse(&s).ok()?;
    let kok = doc.root_element();
    let yer = match kok.children().filter(|c| c.is_element()).find(|c| !KORUMADAN_ONCE.contains(&c.tag_name().name())) {
        Some(c) => c.range().start,
        None => s.rfind("</")?,
    };
    // Kök `w` önekini tanımlamıyorsa (olağan dışı) ad alanıyla yazılır.
    let oge = if kok.lookup_prefix(W) == Some("w") {
        k.xml()
    } else {
        k.xml().replacen("<w:documentProtection", r#"<w:documentProtection xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main""#, 1)
    };
    Some(format!("{}{}{}", &s[..yer], oge, &s[yer..]))
}

/// settings.xml'de değişiklik izleme açık mı.
fn izleme_ayari(ayarlar: &str) -> bool {
    ayar_acik(ayarlar, "trackRevisions")
}

/// settings.xml'de açık/kapalı bir ayar (`w:val` yoksa açık).
fn ayar_acik(ayarlar: &str, ad: &str) -> bool {
    Document::parse(ayarlar).is_ok_and(|d| d.root_element().children().any(|c| w(&c, ad) && w_attr(&c, "val").is_none_or(|v| v != "false" && v != "0")))
}

/// `w:autoHyphenation`'dan önce gelebilen öğeler (şema sırası).
fn hecelemeden_once(ad: &str) -> bool {
    KORUMADAN_ONCE.contains(&ad) || matches!(ad, "documentProtection" | "autoFormatOverride" | "styleLockTheme" | "styleLockQFSet" | "defaultTabStop")
}

/// settings.xml'de `w:autoHyphenation` açılır ya da kaldırılır.
fn ayarlara_heceleme(ayarlar: &str, acik: bool) -> Option<String> {
    let doc = Document::parse(ayarlar).ok()?;
    let kok = doc.root_element();
    let mut s = ayarlar.to_string();
    if let Some(eski) = kok.children().find(|c| w(c, "autoHyphenation")) {
        s.replace_range(eski.range(), "");
    }
    if !acik {
        return Some(s);
    }
    let doc = Document::parse(&s).ok()?;
    let kok = doc.root_element();
    let yer = match kok.children().filter(|c| c.is_element()).find(|c| !hecelemeden_once(c.tag_name().name())) {
        Some(c) => c.range().start,
        None => s.rfind("</")?,
    };
    let oge = if kok.lookup_prefix(W) == Some("w") { "<w:autoHyphenation/>".to_string() } else { format!(r#"<w:autoHyphenation xmlns:w="{W}"/>"#) };
    Some(format!("{}{}{}", &s[..yer], oge, &s[yer..]))
}

/// settings.xml'de `w:trackRevisions` açılır ya da kaldırılır.
fn ayarlara_izleme(ayarlar: &str, acik: bool) -> Option<String> {
    let doc = Document::parse(ayarlar).ok()?;
    let kok = doc.root_element();
    let mut s = ayarlar.to_string();
    if let Some(eski) = kok.children().find(|c| w(c, "trackRevisions")) {
        s.replace_range(eski.range(), "");
    }
    if !acik {
        return Some(s);
    }
    let doc = Document::parse(&s).ok()?;
    let kok = doc.root_element();
    let once = &KORUMADAN_ONCE[..31];
    let yer = match kok.children().filter(|c| c.is_element()).find(|c| !once.contains(&c.tag_name().name())) {
        Some(c) => c.range().start,
        None => s.rfind("</")?,
    };
    let oge = if kok.lookup_prefix(W) == Some("w") { "<w:trackRevisions/>".to_string() } else { format!(r#"<w:trackRevisions xmlns:w="{W}"/>"#) };
    Some(format!("{}{}{}", &s[..yer], oge, &s[yer..]))
}

const YORUM_TURU: &str = r#"<Override PartName="/word/comments.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.comments+xml"/>"#;
const YORUM_ILISKISI: &str = r#"<Relationship Id="rIdYazitYorum" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/comments" Target="comments.xml"/>"#;

const YANIT_TURU: &str = r#"<Override PartName="/word/commentsExtended.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.commentsExtended+xml"/>"#;
const YANIT_ILISKISI: &str = r#"<Relationship Id="rIdYazitYanit" Type="http://schemas.microsoft.com/office/2011/relationships/commentsExtended" Target="commentsExtended.xml"/>"#;
const W14: &str = "http://schemas.microsoft.com/office/word/2010/wordml";

/// Yorumun son paragrafının kimliği (`w14:paraId`); okunmadıysa üretilir.
fn para_kimligi(y: &crate::belge::Yorum) -> String {
    y.para_id.clone().unwrap_or_else(|| format!("{:08X}", 0x5A00_0000u32 + y.kimlik))
}

/// Yanıtı ya da çözüldü bilgisi olan yorum (commentsExtended gerekir).
fn genisletilmis(belge: &Belge, y: &crate::belge::Yorum) -> bool {
    y.ust.is_some() || y.cozuldu || belge.yorumlar.iter().any(|z| z.ust == Some(y.kimlik))
}

/// Birebir yazılabilecek özgün `w:comment` (paraId gerekip yoksa yeniden yazılır).
fn yorum_birebir<'a>(belge: &Belge, y: &'a crate::belge::Yorum) -> Option<&'a str> {
    y.ozgun_xml().filter(|_| y.para_id.is_some() || !genisletilmis(belge, y))
}

/// Yazılacak commentsExtended.xml (yanıt bağları, çözüldü). Değişiklik yoksa `None`.
fn yanit_parcasi(belge: &Belge, ozgun: Option<&str>, kullanilan: &HashSet<u32>) -> Option<String> {
    let liste: Vec<&crate::belge::Yorum> = belge.yorumlar.iter().filter(|y| kullanilan.contains(&y.kimlik)).collect();
    let ust_kimligi = |y: &crate::belge::Yorum| y.ust.and_then(|u| liste.iter().find(|z| z.kimlik == u)).map(|z| para_kimligi(z));
    let yeni: Vec<(String, Option<String>, bool)> = liste
        .iter()
        .filter(|y| y.para_id.is_some() || genisletilmis(belge, y))
        .map(|y| (para_kimligi(y), ust_kimligi(y), y.cozuldu))
        .collect();
    match ozgun {
        Some(o) => {
            let doc = Document::parse(o).ok()?;
            let oz = |n: &Node, ad: &str| n.attributes().find(|a| a.name() == ad).map(|a| a.value().to_string());
            let eski: Vec<(String, Option<String>, bool)> = doc
                .descendants()
                .filter(|n| n.tag_name().name() == "commentEx")
                .filter_map(|n| Some((oz(&n, "paraId")?, oz(&n, "paraIdParent"), oz(&n, "done").is_some_and(|v| v == "1" || v == "true"))))
                .filter(|(pid, ..)| yeni.iter().any(|(y, ..)| y == pid) || liste.iter().any(|y| y.para_id.as_deref() == Some(pid.as_str())))
                .collect();
            if eski == yeni {
                return None;
            }
        }
        None if yeni.iter().all(|(_, u, d)| u.is_none() && !d) => return None,
        None => {}
    }
    let mut x = String::from(r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w15:commentsEx xmlns:mc="http://schemas.openxmlformats.org/markup-compatibility/2006" xmlns:w15="http://schemas.microsoft.com/office/word/2012/wordml" mc:Ignorable="w15">"#);
    for (pid, ust, bitti) in yeni {
        x.push_str(&format!(r#"<w15:commentEx w15:paraId="{pid}""#));
        if let Some(u) = ust {
            x.push_str(&format!(r#" w15:paraIdParent="{u}""#));
        }
        x.push_str(&format!(r#" w15:done="{}"/>"#, if bitti { 1 } else { 0 }));
    }
    x.push_str("</w15:commentsEx>");
    Some(x)
}

/// Yazılacak comments.xml: belgede başvurulan yorumlar. Değişiklik yoksa `None`.
fn yorum_parcasi(belge: &Belge, ozgun: Option<&str>, kullanilan: &HashSet<u32>) -> Option<String> {
    let liste: Vec<&crate::belge::Yorum> = belge.yorumlar.iter().filter(|y| kullanilan.contains(&y.kimlik)).collect();
    let (bas, ozgun_ids): (String, Vec<u32>) = match ozgun {
        Some(o) => {
            let doc = Document::parse(o).ok()?;
            let kok = doc.root_element();
            let ilk = kok.children().find(|c| c.is_element()).map(|c| c.range().start);
            let bas = match ilk {
                Some(i) => o[..i].to_string(),
                None => {
                    // Boş kök (<w:comments/> ya da <w:comments></w:comments>).
                    let t = o[..kok.range().end].trim_end().to_string();
                    let t = t.strip_suffix("</w:comments>").map(str::to_string).unwrap_or(t);
                    t.strip_suffix("/>").map(|x| format!("{x}>")).unwrap_or(t)
                }
            };
            let ids = kok.children().filter(|c| w(c, "comment")).filter_map(|c| w_attr(&c, "id")?.parse().ok()).collect();
            (bas, ids)
        }
        None => {
            if liste.is_empty() {
                return None;
            }
            (format!(r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:comments xmlns:w="{W}">"#), Vec::new())
        }
    };
    let degismedi = liste.len() == ozgun_ids.len()
        && liste.iter().zip(&ozgun_ids).all(|(y, id)| y.kimlik == *id && yorum_birebir(belge, y).is_some());
    if ozgun.is_some() && degismedi {
        return None;
    }
    let mut x = bas;
    for y in liste {
        match yorum_birebir(belge, y) {
            Some(o) => x.push_str(o),
            None => {
                x.push_str(&format!(r#"<w:comment w:id="{}" w:author=""#, y.kimlik));
                kacir(&y.yazar, &mut x);
                x.push_str(r#"" w:date=""#);
                kacir(&y.tarih, &mut x);
                x.push_str(r#"" w:initials=""#);
                kacir(&y.bas_harf, &mut x);
                x.push_str(r#"">"#);
                let satirlar: Vec<&str> = y.metin.split('\n').collect();
                for (n, satir) in satirlar.iter().enumerate() {
                    if n + 1 == satirlar.len() {
                        x.push_str(&format!(r#"<w:p xmlns:w14="{W14}" w14:paraId="{}">"#, para_kimligi(y)));
                    } else {
                        x.push_str("<w:p>");
                    }
                    if n == 0 {
                        x.push_str("<w:r><w:annotationRef/></w:r>");
                    }
                    x.push_str(r#"<w:r><w:t xml:space="preserve">"#);
                    kacir(satir, &mut x);
                    x.push_str("</w:t></w:r></w:p>");
                }
                x.push_str("</w:comment>");
            }
        }
    }
    x.push_str("</w:comments>");
    Some(x)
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
        return Some((trf("Tablo · {}×{}", &[&satir, &sutun]), metin()));
    }
    if w(&n, "sdt") {
        let galeri = n
            .descendants()
            .find(|d| w(d, "docPartGallery"))
            .and_then(|d| w_attr(&d, "val"))
            .unwrap_or("");
        let etiket = if galeri.contains("Table of Contents") {
            tr("İçindekiler")
        } else if galeri.contains("Cover") {
            tr("Kapak sayfası")
        } else {
            tr("İçerik denetimi")
        };
        return Some((etiket.into(), metin()));
    }
    // Metin taşıyan diğer bloklar (değişiklik izlemedeki paragraflar, altChunk…).
    let m = metin();
    if !m.is_empty() || matches!(ad, "altChunk" | "AlternateContent") {
        return Some((tr("Korunan içerik").into(), m));
    }
    None
}

/// Düzenlenebilir tablo: hücrelerde yalnız düz paragraflar varsa (iç içe
/// tablo, içerik denetimi, resimli/korumalı paragraf yoksa).
fn tablo_oku(tbl: Node, kaynak: &str, adlar: &HashMap<String, String>, bag: &Baglam) -> Option<crate::cizelge::Tablo> {
    use crate::cizelge::{Birlesim, Hucre, Kenarlik, Satir, Tablo};
    let mut t = Tablo::default();
    let mut stilli = false;
    let mut kenar: Option<Kenarlik> = None;
    for c in tbl.children().filter(|c| c.is_element()) {
        if w(&c, "tblPr") {
            t.ozgun_pr = cocuk_listesi(c, kaynak);
            stilli = cocuk(c, "tblStyle").is_some();
            kenar = cocuk(c, "tblBorders").map(|b| {
                let var = |ad: &str| cocuk(b, ad).and_then(|n| w_attr(&n, "val")).is_some_and(|v| !matches!(v, "nil" | "none"));
                let dis = var("top") || var("bottom") || var("left") || var("start");
                match (var("insideH"), var("insideV"), dis) {
                    (true, true, _) => Kenarlik::Hepsi,
                    (true, false, _) => Kenarlik::Yatay,
                    (false, false, true) => Kenarlik::Dis,
                    _ => Kenarlik::Yok,
                }
            });
        } else if w(&c, "tblGrid") {
            t.sutunlar = c.children().filter(|g| w(g, "gridCol")).map(|g| w_attr(&g, "w").and_then(|v| v.parse::<f32>().ok()).unwrap_or(1440.0).max(1.0) as u32).collect();
        } else if w(&c, "tr") {
            let mut satir = Satir::default();
            for h in c.children().filter(|h| h.is_element()) {
                if w(&h, "trPr") {
                    satir.ozgun_pr = cocuk_listesi(h, kaynak);
                } else if w(&h, "tblPrEx") {
                    return None;
                } else if w(&h, "tc") {
                    let mut hucre = Hucre { yayilim: 1, ..Default::default() };
                    for e in h.children().filter(|e| e.is_element()) {
                        if w(&e, "tcPr") {
                            hucre.ozgun_pr = cocuk_listesi(e, kaynak);
                            hucre.yayilim = cocuk(e, "gridSpan").and_then(|g| w_attr(&g, "val")).and_then(|v| v.parse().ok()).unwrap_or(1).max(1);
                            if let Some(v) = cocuk(e, "vMerge") {
                                hucre.dikey = if w_attr(&v, "val") == Some("restart") { Birlesim::Bas } else { Birlesim::Devam };
                            }
                            if cocuk(e, "hMerge").is_some() {
                                return None;
                            }
                            hucre.dolgu = cocuk(e, "shd").and_then(|d| w_attr(&d, "fill")).filter(|f| *f != "auto").and_then(onaltilik);
                        } else if w(&e, "p") {
                            let p = paragraf_oku(e, kaynak, adlar, bag);
                            if !p.duz_mu() || p.buyuk != 0 || p.dilimler.iter().any(|d| d.bicim.yorum.is_some()) {
                                return None;
                            }
                            hucre.paragraflar.push(p);
                        } else {
                            return None;
                        }
                    }
                    satir.hucreler.push(hucre);
                } else {
                    return None;
                }
            }
            if satir.hucreler.is_empty() {
                return None;
            }
            t.satirlar.push(satir);
        } else if !matches!(c.tag_name().name(), "bookmarkStart" | "bookmarkEnd") {
            return None;
        }
    }
    if t.satirlar.is_empty() {
        return None;
    }
    t.baslik = t.satirlar[0].ozgun_pr.iter().any(|(ad, x)| ad == "tblHeader" && !x.contains("w:val=\"0\"") && !x.contains("w:val=\"false\""));
    t.kenarlik = kenar.unwrap_or(if stilli { Kenarlik::Hepsi } else { Kenarlik::Yok });
    t.okunan_kenarlik = Some(t.kenarlik);
    t.duzelt();
    t.degisti = false;
    Some(t)
}

const TBLPR_SIRA: &[&str] = &[
    "tblStyle", "tblpPr", "tblOverlap", "bidiVisual", "tblStyleRowBandSize", "tblStyleColBandSize", "tblW", "jc",
    "tblCellSpacing", "tblInd", "tblBorders", "shd", "tblLayout", "tblCellMar", "tblLook", "tblCaption", "tblDescription", "tblPrChange",
];
const TRPR_SIRA: &[&str] = &[
    "cnfStyle", "divId", "gridBefore", "gridAfter", "wBefore", "wAfter", "cantSplit", "trHeight", "tblHeader", "tblCellSpacing", "jc",
    "hidden", "ins", "del", "trPrChange",
];
const TCPR_SIRA: &[&str] = &[
    "cnfStyle", "tcW", "gridSpan", "hMerge", "vMerge", "tcBorders", "shd", "noWrap", "tcMar", "textDirection", "tcFitText", "vAlign",
    "hideMark", "headers", "cellIns", "cellDel", "cellMerge", "tcPrChange",
];

fn kenarlik_xml(k: crate::cizelge::Kenarlik) -> String {
    use crate::cizelge::Kenarlik;
    let (dis, ic_y, ic_d) = match k {
        Kenarlik::Hepsi => (true, true, true),
        Kenarlik::Dis => (true, false, false),
        Kenarlik::Yatay => (true, true, false),
        Kenarlik::Yok => (false, false, false),
    };
    let oge = |ad: &str, var: bool| {
        if var {
            format!(r#"<w:{ad} w:val="single" w:sz="4" w:space="0" w:color="auto"/>"#)
        } else {
            format!(r#"<w:{ad} w:val="nil"/>"#)
        }
    };
    let yatay_dis = dis;
    let dikey_dis = dis && k != Kenarlik::Yatay;
    format!(
        "<w:tblBorders>{}{}{}{}{}{}</w:tblBorders>",
        oge("top", yatay_dis),
        oge("left", dikey_dis),
        oge("bottom", yatay_dis),
        oge("right", dikey_dis),
        oge("insideH", ic_y),
        oge("insideV", ic_d)
    )
}

fn liste_yaz(liste: &[(String, String)], x: &mut String) {
    liste.iter().for_each(|(_, e)| x.push_str(e));
}

/// Tablonun `w:tbl` XML'i. Hücre paragrafları değişmediyse özgün XML'iyle.
fn tablo_xml(t: &crate::cizelge::Tablo, ids: &mut StilKimlik, x: &mut String) {
    use crate::cizelge::Birlesim;
    x.push_str("<w:tbl><w:tblPr>");
    let mut kaldir: Vec<&str> = Vec::new();
    let mut ekle: Vec<(&str, String)> = Vec::new();
    if t.ozgun_pr.is_empty() {
        ekle.push(("tblW", r#"<w:tblW w:w="0" w:type="auto"/>"#.into()));
        ekle.push(("tblLook", r#"<w:tblLook w:val="04A0" w:firstRow="1" w:lastRow="0" w:firstColumn="1" w:lastColumn="0" w:noHBand="0" w:noVBand="1"/>"#.into()));
    }
    if t.okunan_kenarlik != Some(t.kenarlik) {
        kaldir.push("tblBorders");
        ekle.push(("tblBorders", kenarlik_xml(t.kenarlik)));
    }
    liste_yaz(&ozellik_duzenle(&t.ozgun_pr, &kaldir, ekle, TBLPR_SIRA), x);
    x.push_str("</w:tblPr><w:tblGrid>");
    for w in &t.sutunlar {
        x.push_str(&format!(r#"<w:gridCol w:w="{w}"/>"#));
    }
    x.push_str("</w:tblGrid>");
    let mut kullanilan: HashSet<*const Ozgun> = HashSet::new();
    for (r, satir) in t.satirlar.iter().enumerate() {
        x.push_str("<w:tr>");
        let baslik = t.baslik && r == 0;
        let ekle_tr: Vec<(&str, String)> = if baslik { vec![("tblHeader", "<w:tblHeader/>".into())] } else { Vec::new() };
        let trpr = ozellik_duzenle(&satir.ozgun_pr, &["tblHeader"], ekle_tr, TRPR_SIRA);
        if !trpr.is_empty() {
            x.push_str("<w:trPr>");
            liste_yaz(&trpr, x);
            x.push_str("</w:trPr>");
        }
        let baslar = t.baslangiclar(r);
        for (k, h) in satir.hucreler.iter().enumerate() {
            let c = baslar[k];
            let en: u32 = t.sutunlar.iter().skip(c).take(h.yayilim.max(1) as usize).sum();
            let mut ekle_tc: Vec<(&str, String)> = vec![("tcW", format!(r#"<w:tcW w:w="{en}" w:type="dxa"/>"#))];
            if h.yayilim > 1 {
                ekle_tc.push(("gridSpan", format!(r#"<w:gridSpan w:val="{}"/>"#, h.yayilim)));
            }
            match h.dikey {
                Birlesim::Bas => ekle_tc.push(("vMerge", r#"<w:vMerge w:val="restart"/>"#.into())),
                Birlesim::Devam => ekle_tc.push(("vMerge", "<w:vMerge/>".into())),
                Birlesim::Yok => {}
            }
            if let Some(d) = h.dolgu {
                ekle_tc.push(("shd", format!(r#"<w:shd w:val="clear" w:color="auto" w:fill="{d:06X}"/>"#)));
            }
            let tcpr = ozellik_duzenle(&h.ozgun_pr, &["tcW", "gridSpan", "hMerge", "vMerge", "shd"], ekle_tc, TCPR_SIRA);
            x.push_str("<w:tc><w:tcPr>");
            liste_yaz(&tcpr, x);
            x.push_str("</w:tcPr>");
            let bos = [crate::belge::Paragraf::default()];
            let paragraflar: &[crate::belge::Paragraf] = if h.paragraflar.is_empty() || h.dikey == Birlesim::Devam { &bos } else { &h.paragraflar };
            for p in paragraflar {
                match p.ozgun.first() {
                    Some(o) if p.imza() == o.imza && kullanilan.insert(imlec(o)) => {
                        o.onceki.iter().for_each(|e| x.push_str(e));
                        x.push_str(&o.ham);
                    }
                    o => paragraf_xml(p, o.map(|o| &**o), ids, false, x),
                }
            }
            x.push_str("</w:tc>");
        }
        x.push_str("</w:tr>");
    }
    x.push_str("</w:tbl>");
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

/// w:pBdr ve w:shd.
fn kenarlik_oku(ppr: Node) -> Option<crate::belge::Kenarlik> {
    let mut k = crate::belge::Kenarlik { kalinlik: 4, ..Default::default() };
    if let Some(b) = cocuk(ppr, "pBdr") {
        for (ad, bit) in [("top", crate::belge::UST), ("bottom", crate::belge::ALT), ("left", crate::belge::SOL), ("right", crate::belge::SAG)] {
            let Some(n) = cocuk(b, ad).or_else(|| cocuk(b, if ad == "left" { "start" } else if ad == "right" { "end" } else { ad })) else { continue };
            if matches!(w_attr(&n, "val"), None | Some("nil" | "none")) {
                continue;
            }
            k.kenarlar |= bit;
            if let Some(s) = w_attr(&n, "sz").and_then(|v| v.parse::<u32>().ok()) {
                k.kalinlik = s.clamp(2, 96) as u8;
            }
            if let Some(r) = w_attr(&n, "color").and_then(onaltilik) {
                k.renk = r;
            }
        }
    }
    k.golge = cocuk(ppr, "shd").and_then(|n| w_attr(&n, "fill")).and_then(onaltilik);
    (k.kenarlar != 0 || k.golge.is_some()).then_some(k)
}

fn onaltilik(v: &str) -> Option<u32> {
    (v.len() == 6).then(|| u32::from_str_radix(v, 16).ok()).flatten()
}

/// `w:rPr` → karakter biçimi. Özgün çocuklar yazarken korunmak üzere saklanır.
fn bicim_oku(rpr: Node, kaynak: &str) -> Bicim {
    let ac = |ad| acik_mi(cocuk(rpr, ad));
    let deger = |ad| cocuk(rpr, ad).and_then(|n| w_attr(&n, "val"));
    let liste: Vec<(String, String)> = cocuk_listesi(rpr, kaynak).into_iter().filter(|(ad, _)| ad != "rPrChange").collect();
    let bicim_izi = cocuk(rpr, "rPrChange").map(|d| {
        Rc::new(crate::belge::BicimIzi {
            yazar: w_attr(&d, "author").unwrap_or("").to_string(),
            tarih: w_attr(&d, "date").unwrap_or("").to_string(),
            onceki: cocuk(d, "rPr").map(|i| bicim_oku(i, kaynak)).unwrap_or_default(),
        })
    });
    Bicim {
        bicim_izi,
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
        ..Default::default()
    }
}

/// Satırda (w:r) metin dışındaki öğenin kilit nedeni; sorunsuzsa `None`.
fn satir_ogesi_nedeni(c: Node) -> Option<&'static str> {
    if c.tag_name().namespace() != Some(W) {
        return Some(match c.tag_name().name() {
            "AlternateContent" => "resim",
            _ => tr("korunan içerik"),
        });
    }
    match c.tag_name().name() {
        "rPr" | "t" | "tab" | "cr" | "lastRenderedPageBreak" | "noBreakHyphen" | "softHyphen" => None,
        // Sayfa/sütun sonu düz satır sonuna dönüşmesin.
        "br" => w_attr(&c, "type").filter(|t| *t != "textWrapping").map(|_| tr("sayfa sonu")),
        "drawing" | "pict" | "object" => Some("resim"),
        "fldChar" | "instrText" | "delInstrText" => Some("alan"),
        "footnoteReference" | "endnoteReference" | "footnoteRef" | "endnoteRef" | "separator"
        | "continuationSeparator" => Some("dipnot"),
        "commentReference" | "delText" => None,
        "annotationRef" => Some("yorum"),
        "sym" => Some("simge"),
        "ptab" => Some(tr("konumlu sekme")),
        "ruby" => Some(tr("ruby metni")),
        _ => Some(tr("korunan içerik")),
    }
}

/// Paragraf çocuğunun kilit nedeni (satır ve pPr dışındakiler).
fn paragraf_ogesi_nedeni(c: Node) -> Option<&'static str> {
    if c.tag_name().namespace() != Some(W) {
        return Some(match c.tag_name().name() {
            "oMath" | "oMathPara" => tr("formül"),
            "AlternateContent" => "resim",
            _ => tr("korunan içerik"),
        });
    }
    match c.tag_name().name() {
        "pPr" | "r" | "proofErr" | "bookmarkStart" | "bookmarkEnd" => None,
        "hyperlink" => Some(tr("köprü")),
        "ins" | "del" | "moveFrom" | "moveTo" | "moveFromRangeStart" | "moveFromRangeEnd"
        | "moveToRangeStart" | "moveToRangeEnd" => Some(tr("değişiklik izleme")),
        "fldSimple" => Some("alan"),
        "commentRangeStart" | "commentRangeEnd" => Some("yorum"),
        "sdt" | "customXml" | "smartTag" => Some(tr("içerik denetimi")),
        _ => Some(tr("korunan içerik")),
    }
}

fn cocuk_listesi(n: Node, kaynak: &str) -> Vec<(String, String)> {
    n.children()
        .filter(|c| c.is_element())
        .map(|c| (c.tag_name().name().to_string(), kaynak[c.range()].to_string()))
        .collect()
}

/// `w:ind` (left/start, right/end) ve `w:spacing` (before, after).
fn aralik_oku(ppr: Node) -> Aralik {
    let tam = |n: &Node, ad: &str| w_attr(n, ad).and_then(|v| v.split('.').next()?.parse::<i32>().ok());
    let mut a = Aralik::default();
    if let Some(n) = cocuk(ppr, "ind") {
        a.sol = tam(&n, "left").or_else(|| tam(&n, "start"));
        a.sag = tam(&n, "right").or_else(|| tam(&n, "end"));
        a.ilk = tam(&n, "hanging").filter(|v| *v > 0).map(|v| -v).or_else(|| tam(&n, "firstLine").filter(|v| *v > 0));
    }
    if let Some(n) = cocuk(ppr, "spacing") {
        a.once = tam(&n, "before").map(|v| v.max(0) as u32);
        a.sonra = tam(&n, "after").map(|v| v.max(0) as u32);
        a.satir = tam(&n, "line").map(|v| {
            let v = v.max(0) as u32;
            match w_attr(&n, "lineRule") {
                Some("exact") => Satir::Tam(v),
                Some("atLeast") => Satir::EnAz(v),
                _ => Satir::Kat(v),
            }
        });
    }
    a
}

/// `w:tabs`: silinen (`clear`) ve çizgi (`bar`) durakları atlanır.
fn duraklar_oku(ppr: Node) -> Vec<Durak> {
    let Some(n) = cocuk(ppr, "tabs") else { return Vec::new() };
    let mut v: Vec<Durak> = n
        .children()
        .filter(|c| w(c, "tab"))
        .filter_map(|c| {
            let tur = match w_attr(&c, "val")? {
                "left" | "start" | "num" => DurakTuru::Sol,
                "center" => DurakTuru::Orta,
                "right" | "end" | "decimal" => DurakTuru::Sag,
                _ => return None,
            };
            Some(Durak { konum: w_attr(&c, "pos")?.parse().ok()?, tur })
        })
        .collect();
    v.sort_by_key(|d| d.konum);
    v
}

fn duraklar_xml(v: &[Durak]) -> String {
    let ic: String = v
        .iter()
        .map(|d| {
            let tur = match d.tur {
                DurakTuru::Sol => "left",
                DurakTuru::Orta => "center",
                DurakTuru::Sag => "right",
            };
            format!(r#"<w:tab w:val="{tur}" w:pos="{}"/>"#, d.konum)
        })
        .collect();
    format!("<w:tabs>{ic}</w:tabs>")
}

/// Boş öğede (`<w:ind w:left="1"/>`) bir özelliği koyar ya da kaldırır.
fn oznitelik(oge: &str, ad: &str, deger: Option<String>) -> String {
    let mut s = oge.to_string();
    let ara = format!(" {ad}=\"");
    if let Some(i) = s.find(&ara) {
        if let Some(j) = s[i + ara.len()..].find('"') {
            s.replace_range(i..i + ara.len() + j + 1, "");
        }
    }
    if let Some(d) = deger {
        let ad_sonu = s[1..].find([' ', '/', '>']).map_or(s.len(), |i| i + 1);
        s.insert_str(ad_sonu, &format!(" {ad}=\"{d}\""));
    }
    s
}

/// Değişen girinti/aralık değerlerini özgün `w:ind`/`w:spacing` öğelerine
/// işler (asılı girinti, satır aralığı gibi öbür özellikler kalır).
fn aralik_ogeleri(ppr: &[(String, String)], once: Aralik, a: Aralik, kaldir: &mut Vec<&str>, ekle: &mut Vec<(&str, String)>) {
    let degistir = |ad: &'static str, alanlar: &[(bool, &str, &[&str], Option<String>)], kaldir: &mut Vec<&str>, ekle: &mut Vec<(&str, String)>| {
        if alanlar.iter().all(|(degisti, ..)| !degisti) {
            return;
        }
        let mut oge = ppr.iter().find(|(n, _)| n == ad).map_or_else(|| format!("<w:{ad}/>"), |(_, x)| x.clone());
        if !oge.ends_with("/>") {
            // Beklenmedik içerikli öğe: dokunulmaz.
            return;
        }
        for (degisti, oz, esler, deger) in alanlar {
            if *degisti {
                for e in *esler {
                    oge = oznitelik(&oge, e, None);
                }
                oge = oznitelik(&oge, oz, deger.clone());
            }
        }
        kaldir.push(ad);
        if oge != format!("<w:{ad}/>") {
            ekle.push((ad, oge));
        }
    };
    degistir(
        "ind",
        &[
            (once.sol != a.sol, "w:left", &["w:start"], a.sol.map(|v| v.to_string())),
            (once.sag != a.sag, "w:right", &["w:end"], a.sag.map(|v| v.to_string())),
            (once.ilk != a.ilk, "w:firstLine", &["w:firstLineChars"], a.ilk.filter(|v| *v > 0).map(|v| v.to_string())),
            (once.ilk != a.ilk, "w:hanging", &["w:hangingChars"], a.ilk.filter(|v| *v < 0).map(|v| (-v).to_string())),
        ],
        kaldir,
        ekle,
    );
    degistir(
        "spacing",
        &[
            (once.once != a.once, "w:before", &["w:beforeAutospacing", "w:beforeLines"], a.once.map(|v| v.to_string())),
            (once.sonra != a.sonra, "w:after", &["w:afterAutospacing", "w:afterLines"], a.sonra.map(|v| v.to_string())),
            (
                once.satir != a.satir,
                "w:line",
                &[],
                a.satir.map(|s| match s {
                    Satir::Kat(v) | Satir::Tam(v) | Satir::EnAz(v) => v.to_string(),
                }),
            ),
            (
                once.satir != a.satir,
                "w:lineRule",
                &[],
                a.satir.map(|s| match s {
                    Satir::Kat(_) => "auto",
                    Satir::Tam(_) => "exact",
                    Satir::EnAz(_) => "atLeast",
                }.to_string()),
            ),
        ],
        kaldir,
        ekle,
    );
}

/// Okurken paketin öbür parçalarından gelenler: köprü adresleri ve notlar.
#[derive(Default)]
pub struct Baglam {
    /// İlişki kimliği → dış adres (köprüler).
    pub adresler: HashMap<String, String>,
    /// (son not mu, kimlik) → (düz metin, özgün öğe).
    pub notlar: HashMap<(bool, i32), (String, Rc<str>)>,
    /// comments.xml'deki yorumlar.
    pub yorumlar: Vec<crate::belge::Yorum>,
    /// Gövdedeki yorum aralıkları (kimlik, başlangıç, bitiş; bayt): ilk
    /// paragrafta bir kez çıkarılır.
    yorum_araliklari: std::cell::RefCell<Option<Vec<(u32, usize, usize)>>>,
    /// numbering.xml: numId → Yazıt liste şeması.
    pub numaralar: HashMap<u32, u8>,
}

/// `w:ins`/`w:del` öğesinden iz.
fn iz_oku(n: Node, tur: IzTuru) -> Rc<Iz> {
    Rc::new(Iz {
        tur,
        yazar: w_attr(&n, "author").unwrap_or("").to_string(),
        tarih: w_attr(&n, "date").unwrap_or("").to_string(),
        kimlik: w_attr(&n, "id").map(str::to_string),
    })
}

impl Baglam {
    /// Belgedeki yorum aralıkları (bilinen yorumlar), bir kez hesaplanır.
    fn yorum_araliklari_al(&self, p: Node) -> Vec<(u32, usize, usize)> {
        if self.yorumlar.is_empty() {
            return Vec::new();
        }
        self.yorum_araliklari
            .borrow_mut()
            .get_or_insert_with(|| {
                let mut baslar: HashMap<u32, usize> = HashMap::new();
                let mut v = Vec::new();
                for n in p.document().descendants() {
                    let id = || w_attr(&n, "id").and_then(|v| v.parse::<u32>().ok());
                    if w(&n, "commentRangeStart") {
                        if let Some(id) = id() {
                            baslar.insert(id, n.range().end);
                        }
                    } else if w(&n, "commentRangeEnd") {
                        if let Some((id, a)) = id().and_then(|id| baslar.remove(&id).map(|a| (id, a))) {
                            // Yanıtların aralığı üst yorumunkiyle aynıdır; bağ üsttedir.
                            if self.yorumlar.iter().any(|y| y.kimlik == id && y.ust.is_none()) {
                                v.push((id, a, n.range().start));
                            }
                        }
                    }
                }
                v.sort_by_key(|x| x.1);
                v
            })
            .clone()
    }
    fn paketten(parcalar: &[(String, Vec<u8>)]) -> Baglam {
        let mut b = Baglam::default();
        let metin = |ad: &str| parcalar.iter().find(|(a, _)| a == ad).map(|(_, x)| String::from_utf8_lossy(x).into_owned());
        b.numaralar = metin("word/numbering.xml").map(|x| numara_semalari(&x)).unwrap_or_default();
        if let Some(r) = metin("word/_rels/document.xml.rels") {
            if let Ok(doc) = Document::parse(&r) {
                for n in doc.descendants().filter(|n| n.tag_name().name() == "Relationship") {
                    if n.attribute("Type").is_some_and(|t| t.ends_with("/hyperlink")) {
                        if let (Some(id), Some(t)) = (n.attribute("Id"), n.attribute("Target")) {
                            b.adresler.insert(id.to_string(), t.to_string());
                        }
                    }
                }
            }
        }
        for (son, ad, oge) in [(false, "word/footnotes.xml", "footnote"), (true, "word/endnotes.xml", "endnote")] {
            let Some(x) = metin(ad) else { continue };
            let Ok(doc) = Document::parse(&x) else { continue };
            for n in doc.root_element().children().filter(|c| w(c, oge) && w_attr(c, "type").is_none()) {
                let Some(id) = w_attr(&n, "id").and_then(|v| v.parse::<i32>().ok()) else { continue };
                let satirlar: Vec<String> = n
                    .children()
                    .filter(|c| w(c, "p"))
                    .map(|p| {
                        let mut s = String::new();
                        for d in p.descendants() {
                            if w(&d, "t") {
                                s.push_str(d.text().unwrap_or(""));
                            } else if w(&d, "tab") {
                                s.push('\t');
                            }
                        }
                        s
                    })
                    .collect();
                let duz = satirlar.join("\n").trim_start().to_string();
                b.notlar.insert((son, id), (duz, Rc::from(&x[n.range()])));
            }
        }
        if let Some(x) = metin("word/comments.xml") {
            if let Ok(doc) = Document::parse(&x) {
                for n in doc.root_element().children().filter(|c| w(c, "comment")) {
                    let Some(kimlik) = w_attr(&n, "id").and_then(|v| v.parse::<u32>().ok()) else { continue };
                    let metin = n
                        .children()
                        .filter(|c| w(c, "p"))
                        .map(|p| {
                            let mut s = String::new();
                            for d in p.descendants() {
                                if w(&d, "t") {
                                    s.push_str(d.text().unwrap_or(""));
                                } else if w(&d, "tab") {
                                    s.push('\t');
                                }
                            }
                            s
                        })
                        .collect::<Vec<_>>()
                        .join("\n");
                    let para_id = n
                        .children()
                        .rfind(|c| w(c, "p"))
                        .and_then(|p| p.attributes().find(|a| a.name() == "paraId").map(|a| a.value().to_string()));
                    b.yorumlar.push(crate::belge::Yorum {
                        kimlik,
                        yazar: w_attr(&n, "author").unwrap_or("").to_string(),
                        bas_harf: w_attr(&n, "initials").unwrap_or("").to_string(),
                        tarih: w_attr(&n, "date").unwrap_or("").to_string(),
                        ozgun: Some((metin.clone(), x[n.range()].to_string())),
                        metin,
                        para_id,
                        ..Default::default()
                    });
                }
            }
        }
        // Yanıtlar ve çözüldü bilgisi (Word 2013+ `commentsExtended.xml`).
        if let Some(x) = metin("word/commentsExtended.xml") {
            if let Ok(doc) = Document::parse(&x) {
                let ozellik = |n: &Node, ad: &str| n.attributes().find(|a| a.name() == ad).map(|a| a.value().to_string());
                let kimlik_bul = |yorumlar: &[crate::belge::Yorum], pid: &str| {
                    yorumlar.iter().find(|y| y.para_id.as_deref() == Some(pid)).map(|y| y.kimlik)
                };
                for n in doc.descendants().filter(|c| c.tag_name().name() == "commentEx") {
                    let Some(pid) = ozellik(&n, "paraId") else { continue };
                    let ust = ozellik(&n, "paraIdParent").and_then(|u| kimlik_bul(&b.yorumlar, &u));
                    let bitti = ozellik(&n, "done").is_some_and(|v| v == "1" || v == "true");
                    if let Some(y) = b.yorumlar.iter_mut().find(|y| y.para_id.as_deref() == Some(pid.as_str())) {
                        y.ust = ust.filter(|u| *u != y.kimlik);
                        y.cozuldu = bitti;
                    }
                }
            }
        }
        b
    }
}

/// Yazıt'ın tanıdığı alan yönergesi: SEQ (numara) ve REF (çapraz referans).
fn alan_kodu(kod: &str) -> Option<AlanTuru> {
    let mut k = kod.split_whitespace();
    let tur = k.next()?.to_ascii_uppercase();
    let ad = k.next().unwrap_or("").trim_matches('"').to_string();
    if ad.is_empty() || ad.starts_with('\\') {
        return None;
    }
    match tur.as_str() {
        "SEQ" => Some(AlanTuru::Sira { etiket: ad, kod: kod.trim().to_string() }),
        "REF" => Some(AlanTuru::Basvuru { yer_imi: ad, kod: kod.trim().to_string() }),
        _ => None,
    }
}

/// Yalnız satırlardan oluşan köprü (öbürleri korunur).
fn kopru_oku(h: Node, bag: &Baglam) -> Option<Rc<Kopru>> {
    if h.children().filter(|c| c.is_element()).any(|c| !(w(&c, "r") || w(&c, "proofErr"))) || !h.children().any(|c| w(&c, "r")) {
        return None;
    }
    let rid = h.attribute((R_NS, "id"));
    let adres = match rid {
        Some(r) => bag.adresler.get(r)?.clone(),
        None => String::new(),
    };
    let yer_imi = w_attr(&h, "anchor").unwrap_or("").to_string();
    if adres.is_empty() && yer_imi.is_empty() {
        return None;
    }
    Some(Rc::new(Kopru { adres, yer_imi, rid: rid.map(str::to_string) }))
}

fn paragraf_oku(p: Node, kaynak: &str, adlar: &HashMap<String, String>, bag: &Baglam) -> Paragraf {
    let mut par = Paragraf::default();
    let mut ozgun = Ozgun { ham: kaynak[p.range()].to_string(), ..Default::default() };
    let mut nedenler: Vec<&'static str> = Vec::new();
    let mut neden = |n: &'static str| {
        if !nedenler.contains(&n) {
            nedenler.push(n);
        }
    };

    let stil_hiza = |ppr: Node| {
        let mut stil = cocuk(ppr, "pStyle").and_then(|n| w_attr(&n, "val")).map_or(Stil::Normal, |id| stil_coz(id, adlar));
        if cocuk(ppr, "numPr").is_some() && !stil.baslik_mi() {
            stil = Stil::Madde;
        }
        let hiza = match cocuk(ppr, "jc").and_then(|n| w_attr(&n, "val")) {
            Some("center") => Hiza::Orta,
            Some("right" | "end") => Hiza::Sag,
            Some("both" | "distribute") => Hiza::IkiYana,
            _ => Hiza::Sol,
        };
        (stil, hiza)
    };
    if let Some(ppr) = cocuk(p, "pPr") {
        ozgun.ppr = cocuk_listesi(ppr, kaynak).into_iter().filter(|(ad, _)| ad != "pPrChange").collect();
        (par.stil, par.hiza) = stil_hiza(ppr);
        if let (Stil::Madde, Some(np)) = (par.stil, cocuk(ppr, "numPr")) {
            let sayi = |ad: &str| cocuk(np, ad).and_then(|n| w_attr(&n, "val")).and_then(|v| v.parse::<u32>().ok());
            let grup = sayi("numId").unwrap_or(0);
            if let Some(&sema) = bag.numaralar.get(&grup) {
                let duzey = sayi("ilvl").unwrap_or(0).min(crate::liste::EN_COK_DUZEY as u32) as u8;
                // Madde işaretleri sayılmaz: hepsi tek grup.
                par.liste = Some(crate::belge::Liste { sema, duzey, grup: if sema == 0 { 0 } else { grup } });
            }
        }
        par.par_izi = cocuk(ppr, "pPrChange").map(|d| {
            let (stil, hiza) = cocuk(d, "pPr").map_or((Stil::Normal, Hiza::Sol), stil_hiza);
            Rc::new(crate::belge::ParIzi {
                yazar: w_attr(&d, "author").unwrap_or("").to_string(),
                tarih: w_attr(&d, "date").unwrap_or("").to_string(),
                stil,
                hiza,
                ham: Some(kaynak[d.range()].to_string()),
            })
        });
        par.aralik = aralik_oku(ppr);
        par.duraklar = duraklar_oku(ppr);
        par.kenarlik = kenarlik_oku(ppr);
        if let Some(rpr) = cocuk(ppr, "rPr") {
            par.isaret = cocuk(rpr, "ins").map(|n| iz_oku(n, IzTuru::Ekleme)).or_else(|| cocuk(rpr, "del").map(|n| iz_oku(n, IzTuru::Silme)));
            if cocuk(rpr, "moveFrom").is_some() || cocuk(rpr, "moveTo").is_some() {
                neden(tr("değişiklik izleme"));
            }
        }
    }
    let yorum_araliklari = bag.yorum_araliklari_al(p);
    let mut izler: HashMap<roxmltree::NodeId, Rc<Iz>> = HashMap::new();
    // Paragrafın içinde açılıp kapanan yer imleri Yazıt'ın olur; öbürleri
    // (paragraflara yayılan) özgün öğe olarak kalır.
    let kapananlar: HashSet<&str> = p.children().filter(|c| w(c, "bookmarkEnd")).filter_map(|c| w_attr(&c, "id")).collect();
    let mut ici: HashSet<&str> = HashSet::new();
    for c in p.children().filter(|c| c.is_element()) {
        if w(&c, "bookmarkStart") {
            let id = w_attr(&c, "id").unwrap_or("");
            let ad = w_attr(&c, "name").unwrap_or("");
            if kapananlar.contains(id) && !ad.is_empty() {
                ici.insert(id);
                if ad != "_GoBack" && !par.yer_imleri.iter().any(|x| x == ad) {
                    par.yer_imleri.push(ad.to_string());
                }
            } else {
                ozgun.yer_imi_bas.push(kaynak[c.range()].to_string());
            }
        } else if w(&c, "bookmarkEnd") {
            if !ici.contains(w_attr(&c, "id").unwrap_or("")) {
                ozgun.yer_imi_son.push(kaynak[c.range()].to_string());
            }
        } else if w(&c, "hyperlink") {
            if kopru_oku(c, bag).is_none() {
                neden(tr("köprü"));
            }
        } else if w(&c, "fldSimple") {
            if w_attr(&c, "instr").and_then(alan_kodu).is_none() || !c.descendants().any(|d| w(&d, "r")) {
                neden("alan");
            }
        } else if w(&c, "ins") || w(&c, "del") {
            // Yalnız satırları saran izlenen değişiklik düzenlenebilir.
            let sade = c.children().filter(|x| x.is_element()).all(|x| w(&x, "r") || w(&x, "commentRangeStart") || w(&x, "commentRangeEnd"));
            if !sade || c.descendants().any(|d| w(&d, "fldChar") || w(&d, "instrText") || w(&d, "delInstrText")) {
                neden(tr("değişiklik izleme"));
            }
        } else if w(&c, "commentRangeStart") || w(&c, "commentRangeEnd") {
            let id = w_attr(&c, "id").and_then(|v| v.parse::<u32>().ok());
            if !id.is_some_and(|id| bag.yorumlar.iter().any(|y| y.kimlik == id)) {
                neden("yorum");
            }
        } else if let Some(n) = paragraf_ogesi_nedeni(c) {
            neden(n);
        }
    }

    let mut metin = String::new();
    let mut dilimler: Vec<Dilim> = Vec::new();
    let mut murekkep = Vec::new();
    // Köprüler ve basit alanlar düğüm başına tek Rc (ardışık satırlar birleşsin).
    let mut kopruler: HashMap<roxmltree::NodeId, Option<Rc<Kopru>>> = HashMap::new();
    let mut basit_alanlar: HashMap<roxmltree::NodeId, Option<Rc<Alan>>> = HashMap::new();
    // Karmaşık alan (fldChar): yönerge toplanırken / sonuç yazılırken.
    let mut yonerge: Option<String> = None;
    let mut sonuc: Option<Option<Rc<Alan>>> = None;
    let mut alan_sorunu = false;
    satirlari_gez(p, &mut |r| {
        let onceki = metin.len();
        let ust = |ad: &str| r.ancestors().skip(1).take_while(|a| *a != p).find(|a| w(a, ad));
        let kopru = ust("hyperlink").and_then(|h| kopruler.entry(h.id()).or_insert_with(|| kopru_oku(h, bag)).clone());
        let iz = ust("ins")
            .map(|n| (n, IzTuru::Ekleme))
            .or_else(|| ust("del").map(|n| (n, IzTuru::Silme)))
            .map(|(n, tur)| izler.entry(n.id()).or_insert_with(|| iz_oku(n, tur)).clone());
        let konum = r.range().start;
        let yorum = yorum_araliklari.iter().rev().find(|(_, a, b)| *a <= konum && konum < *b).map(|(k, _, _)| *k);
        let mut alan = ust("fldSimple").and_then(|f| {
            basit_alanlar.entry(f.id()).or_insert_with(|| w_attr(&f, "instr").and_then(alan_kodu).map(Alan::yeni)).clone()
        });
        if alan.is_none() {
            if let Some(Some(a)) = &sonuc {
                alan = Some(a.clone());
            }
        }
        let mut not: Option<Rc<Alan>> = None;
        for c in r.children().filter(|c| c.is_element()) {
            if w(&c, "fldChar") {
                match w_attr(&c, "fldCharType") {
                    Some("begin") => {
                        if yonerge.is_some() || sonuc.is_some() {
                            alan_sorunu = true;
                        }
                        yonerge = Some(String::new());
                    }
                    Some("separate") => {
                        let a = yonerge.take().and_then(|k| alan_kodu(&k)).map(Alan::yeni);
                        if a.is_none() {
                            alan_sorunu = true;
                        }
                        sonuc = Some(a);
                    }
                    Some("end") => {
                        if yonerge.take().is_some() {
                            // Sonucu olmayan alan: korunur.
                            alan_sorunu = true;
                        }
                        sonuc = None;
                    }
                    _ => alan_sorunu = true,
                }
                continue;
            }
            if w(&c, "instrText") {
                if let Some(y) = yonerge.as_mut() {
                    y.push_str(c.text().unwrap_or(""));
                } else {
                    alan_sorunu = true;
                }
                continue;
            }
            if w(&c, "footnoteReference") || w(&c, "endnoteReference") {
                let son = w(&c, "endnoteReference");
                let id = w_attr(&c, "id").and_then(|v| v.parse::<i32>().ok());
                match id.and_then(|i| bag.notlar.get(&(son, i)).map(|n| (i, n))) {
                    Some((i, (duz, ham))) if w_attr(&c, "customMarkFollows").is_none() => {
                        not = Some(Alan::yeni(AlanTuru::Not(crate::belge::Not {
                            son,
                            metin: duz.clone(),
                            kimlik: Some(i),
                            ozgun_metin: Some(duz.clone()),
                            ham: Some(ham.clone()),
                        })));
                    }
                    _ => neden("dipnot"),
                }
                continue;
            }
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
                "t" | "delText" if w(&c, "t") || w(&c, "delText") => metin.push_str(c.text().unwrap_or("")),
                "tab" if w(&c, "tab") => metin.push('\t'),
                "br" | "cr" if w(&c, "br") || w(&c, "cr") => metin.push('\n'),
                "noBreakHyphen" => metin.push('\u{2011}'),
                "softHyphen" => metin.push('\u{ad}'),
                _ => {}
            }
        }
        let mut bicim = cocuk(r, "rPr").map(|n| bicim_oku(n, kaynak)).unwrap_or_default();
        bicim.kopru = kopru;
        bicim.iz = iz;
        bicim.yorum = yorum;
        if let Some(n) = not {
            // Dipnot başvurusu: numarası sonra verilir; üst simge görünür.
            metin.truncate(onceki);
            metin.push('*');
            bicim.alan = Some(n);
            bicim.dikey = Dikey::Ust;
        } else if yonerge.is_none() {
            bicim.alan = alan;
        }
        // Metinsiz satırın biçimi yine de tutulur: boş paragrafta yazılacak
        // metin onu alır.
        dilimler.push(Dilim { uzunluk: metin.len() - onceki, bicim });
    });
    if alan_sorunu || yonerge.is_some() || sonuc.is_some() {
        neden("alan");
    }
    par.metin = metin;
    par.dilimler = dilimler;
    par.murekkep = murekkep;
    par.duzelt();
    // Yalnız resim, sayfa sonu ya da çizgi olan paragraf Yazıt'ta kendisi gösterilir.
    // Şekil, grafik, denklem ve form denetimi de Yazıt'ın kendi bloklarıdır.
    let bos = par.metin.trim().is_empty();
    let form = (nedenler == [tr("içerik denetimi")]).then(|| nesne::form_oku(p))
    .flatten();
    let blok: Option<(BlokTuru, Option<Rc<Resim>>, Option<Nesne>)> = if let Some(n) = form {
        Some((BlokTuru::Nesne, None, Some(n)))
    } else if !bos {
        None
    } else if nedenler == [tr("sayfa sonu")] {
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
    } else if nedenler == [tr("formül")] {
        denklem::oku(p).map(|d| (BlokTuru::Nesne, None, Some(Nesne::Denklem(d))))
    } else if nedenler.is_empty() && par.kenarlik.is_some_and(|k| k.kenarlar == crate::belge::ALT && k.golge.is_none()) {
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
            || w(&c, "moveTo") || w(&c, "del")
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
    let hucredekiler = belge.paragraflar.iter().filter_map(|p| p.tablo.as_deref()).flat_map(|t| &t.satirlar).flat_map(|s| &s.hucreler).flat_map(|h| &h.paragraflar);
    belge
        .paragraflar
        .iter()
        .chain(hucredekiler)
        .flat_map(|p| {
            p.resim.as_deref().into_iter().chain(p.dilimler.iter().filter_map(|d| match d.bicim.alan.as_deref().map(|a| &a.tur) {
                Some(AlanTuru::Resim(r)) => Some(&**r),
                _ => None,
            }))
        })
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
            0 => alan("PAGE"),
            b => {
                // "Sayfa 1 / N" kalıbını metin ve alan parçalarına böl.
                let kalip = crate::belge::numara_kalibi(b);
                let mut parcalar = String::new();
                let mut bas = 0;
                for (i, c) in kalip.char_indices().filter(|(_, c)| matches!(c, '1' | 'N')) {
                    if i > bas {
                        parcalar += &metin(&kalip[bas..i]);
                    }
                    parcalar += &alan(if c == '1' { "PAGE" } else { "NUMPAGES" });
                    bas = i + 1;
                }
                if bas < kalip.len() {
                    parcalar += &metin(&kalip[bas..]);
                }
                parcalar
            }
        };
        x.push_str(&format!("<w:p><w:pPr>{}</w:pPr>{govde}</w:p>", hiza_jc(h)));
        bos = false;
    }
    if let Some(f) = &b.filigran {
        x.push_str(&filigran_xml(f));
        bos = false;
    }
    if bos {
        x.push_str("<w:p/>");
    }
    x.push_str(&format!("</w:{kok}>"));
    x
}

/// Word'ün filigranı: üst bilgide sayfaya göre ortalanmış VML yazı şekli.
fn filigran_xml(f: &Filigran) -> String {
    let mut metin = String::new();
    kacir(&f.metin, &mut metin);
    // Word'ün kendi oranı: yazı uzadıkça şekil genişler.
    let harf = f.metin.chars().count().max(1) as f32;
    let (en, boy): (f32, f32) = if f.capraz { (harf * 52.0, 90.0) } else { (harf * 60.0, 100.0) };
    let (en, boy) = (en.min(470.0), boy.min(470.0 / harf * 1.7).max(40.0));
    let donus = if f.capraz { "rotation:315;" } else { "" };
    format!(
        concat!(
            r#"<w:p><w:pPr><w:pStyle w:val="Header"/></w:pPr><w:r><w:rPr><w:noProof/></w:rPr>"#,
            r#"<w:pict xmlns:v="urn:schemas-microsoft-com:vml" xmlns:o="urn:schemas-microsoft-com:office:office">"#,
            r#"<v:shapetype id="_x0000_t136" coordsize="21600,21600" o:spt="136" adj="10800" path="m@7,l@8,m@5,21600l@6,21600e">"#,
            r#"<v:formulas><v:f eqn="sum #0 0 10800"/><v:f eqn="prod #0 2 1"/><v:f eqn="sum 21600 0 @1"/><v:f eqn="sum 0 0 @2"/><v:f eqn="sum 21600 0 @3"/><v:f eqn="if @0 @3 0"/><v:f eqn="if @0 21600 @1"/><v:f eqn="if @0 0 @2"/><v:f eqn="if @0 @4 21600"/><v:f eqn="mid @5 @6"/><v:f eqn="mid @8 @5"/><v:f eqn="mid @7 @8"/><v:f eqn="mid @6 @7"/><v:f eqn="sum @6 0 @5"/></v:formulas>"#,
            r#"<v:path textpathok="t" o:connecttype="custom" o:connectlocs="@9,0;@10,10800;@11,21600;@12,10800" o:connectangles="270,180,90,0"/>"#,
            r##"<v:textpath on="t" fitshape="t"/><v:handles><v:h position="#0,bottomRight" xrange="6629,14971"/></v:handles><o:lock v:ext="edit" text="t" shapetype="t"/></v:shapetype>"##,
            r##"<v:shape id="PowerPlusWaterMarkObject1" o:spid="_x0000_s2049" type="#_x0000_t136" style="position:absolute;margin-left:0;margin-top:0;width:{en:.0}pt;height:{boy:.0}pt;{donus}z-index:-251657216;mso-position-horizontal:center;mso-position-horizontal-relative:margin;mso-position-vertical:center;mso-position-vertical-relative:margin" o:allowincell="f" fillcolor="silver" stroked="f">"##,
            r#"<v:fill opacity=".5"/><v:textpath style="font-family:&quot;Calibri&quot;;font-size:1pt" string="{metin}"/></v:shape></w:pict></w:r></w:p>"#,
        ),
        en = en,
        boy = boy,
        donus = donus,
        metin = metin,
    )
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

/// Not parçalarının ilişki ve içerik türü girdileri.
const NOT_PARCALARI: [(bool, &str, &str, &str); 2] = [
    (false, "word/footnotes.xml", "footnotes", "rIdYztDipnot"),
    (true, "word/endnotes.xml", "endnotes", "rIdYztSonnot"),
];

fn not_iliskisi(tur: &str, id: &str) -> String {
    format!(r#"<Relationship Id="{id}" Type="{ILISKI}/{tur}" Target="{tur}.xml"/>"#)
}

fn not_turu(tur: &str) -> String {
    format!(r#"<Override PartName="/word/{tur}.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.{tur}+xml"/>"#)
}

fn kopru_iliskileri(ids: &StilKimlik) -> String {
    ids.kopru_iliskileri
        .iter()
        .map(|(id, adres)| {
            let mut a = String::new();
            kacir(adres, &mut a);
            format!(r#"<Relationship Id="{id}" Type="{ILISKI}/hyperlink" Target="{a}" TargetMode="External"/>"#)
        })
        .collect()
}

fn yaz_yeni<Y: Write + Seek>(belge: &Belge, yazici: Y) -> Result<(), Hata> {
    let (ekler, basvuru) = ek_parcalar(belge, true);
    let (govde, ids) = govde_ve_kimlikler(belge, &basvuru);
    let mut iliskiler: String = ekler.iter().map(|e| e.iliski.as_str()).collect();
    let mut turler: Vec<String> = ekler.iter().map(|e| e.tur.clone()).collect();
    iliskiler.push_str(&kopru_iliskileri(&ids));
    let mut not_dosyalari: Vec<(&str, String)> = Vec::new();
    for (son, ad, tur, id) in NOT_PARCALARI {
        if let Some(x) = not_parcasi(None, son, &govde, &ids.notlar) {
            iliskiler.push_str(&not_iliskisi(tur, id));
            turler.push(not_turu(tur));
            not_dosyalari.push((ad, x));
        }
    }
    let yorumlar = yorum_parcasi(belge, None, &ids.yorum_acik);
    if yorumlar.is_some() {
        iliskiler.push_str(YORUM_ILISKISI);
        turler.push(YORUM_TURU.into());
    }
    let yanitlar = yorumlar.as_ref().and_then(|_| yanit_parcasi(belge, None, &ids.yorum_acik));
    if yanitlar.is_some() {
        iliskiler.push_str(YANIT_ILISKISI);
        turler.push(YANIT_TURU.into());
    }
    let ayarlar = yeni_ayarlar(belge);
    if ayarlar.is_some() {
        iliskiler.push_str(r#"<Relationship Id="rIdAyar" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/settings" Target="settings.xml"/>"#);
        turler.push(AYARLAR_TURU.into());
    }
    let mut zip = zip::ZipWriter::new(yazici);
    let mut dosyalar: Vec<(&str, String)> = vec![
        ("[Content_Types].xml", turleri_ekle(ICERIK_TURLERI, &turler)),
        ("_rels/.rels", KOK_ILISKILER.into()),
        ("word/_rels/document.xml.rels", kapanistan_once(BELGE_ILISKILER, &iliskiler)),
        ("word/styles.xml", STILLER.into()),
        ("word/numbering.xml", numaralar_xml(&ids.numara_tanimlari())),
        ("word/document.xml", govde),
    ];
    dosyalar.extend(not_dosyalari);
    if let Some(a) = ayarlar {
        dosyalar.push(("word/settings.xml", a));
    }
    if let Some(y) = yorumlar {
        dosyalar.push(("word/comments.xml", y));
    }
    if let Some(y) = yanitlar {
        dosyalar.push(("word/commentsExtended.xml", y));
    }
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
    /// Belgenin numbering.xml'indeki listeler (numId → şema) ve Yazıt'ın
    /// açtığı yeni listeler (şema, grup, numId); ilk boş soyut kimlik.
    belge_numaralari: HashMap<u32, u8>,
    yeni_numaralar: Vec<(u8, u32, u32)>,
    soyut_id: u32,
    /// Yazılan kalem izi sayısı (docPr kimliği).
    murekkep: u32,
    /// Yeni köprü ilişkileri (kimlik, adres) ve kimlik öneki.
    kopru_iliskileri: Vec<(String, String)>,
    zaman: u64,
    /// Sonraki boş not kimliği (dipnot, son not) ve kullanılanlar.
    not_sayaci: [i32; 2],
    not_kullanilan: HashSet<(bool, i32)>,
    /// Yazılacak not öğeleri: (son not mu, kimlik, yeni XML; `None` özgünü kalır).
    notlar: Vec<(bool, i32, Option<String>)>,
    /// Yazıt'ın yazdığı yer imi sayısı (w:id).
    yer_imi: u32,
    /// Yazılan izlenen değişiklik sayısı (yeni w:id).
    iz: u32,
    /// Yorumlar: belgede bilinenler, son göründükleri paragraf, aralığı
    /// açılanlar/kapananlar ve yazılan paragrafın sırası.
    yorum_var: HashSet<u32>,
    yorum_son: HashMap<u32, usize>,
    yorum_acik: HashSet<u32>,
    yorum_kapali: HashSet<u32>,
    /// Üst yorum → yanıtları (aralık işaretleri üstünkiyle birlikte yazılır).
    yanitlar: HashMap<u32, Vec<u32>>,
    par_sira: usize,
}

impl StilKimlik {
    /// Yorum aralıklarını yazmak için belgeyi tanır.
    fn yorum_hazirla(&mut self, belge: &Belge) {
        self.yorum_var = belge.yorumlar.iter().map(|y| y.kimlik).collect();
        self.yanitlar.clear();
        for y in &belge.yorumlar {
            if let Some(u) = y.ust.filter(|u| self.yorum_var.contains(u)) {
                self.yanitlar.entry(u).or_default().push(y.kimlik);
            }
        }
        for (i, p) in belge.paragraflar.iter().enumerate() {
            for d in &p.dilimler {
                if let Some(k) = d.bicim.yorum {
                    self.yorum_son.insert(k, i);
                }
            }
        }
    }

    /// Birebir yazılan XML'deki yorum işaretleri (yeniden yazılmasınlar).
    fn ham_tara(&mut self, ham: &str) {
        if !ham.contains("comment") {
            return;
        }
        for (oge, kume) in [("commentRangeStart", 0), ("commentReference", 0), ("commentRangeEnd", 1)] {
            for (i, _) in ham.match_indices(oge) {
                let etiket = &ham[i..ham[i..].find('>').map_or(ham.len(), |e| i + e)];
                let Some(id) = etiket.split("id=\"").nth(1).and_then(|s| s.split('"').next()).and_then(|v| v.parse::<u32>().ok()) else { continue };
                if kume == 0 {
                    self.yorum_acik.insert(id);
                } else {
                    self.yorum_kapali.insert(id);
                }
            }
        }
    }

    fn bos() -> Self {
        StilKimlik {
            var: HashMap::new(),
            eksik: HashSet::new(),
            madde: false,
            num_id: 1,
            belge_numaralari: HashMap::new(),
            yeni_numaralar: Vec::new(),
            soyut_id: 0,
            murekkep: 0,
            kopru_iliskileri: Vec::new(),
            zaman: std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos() as u64),
            not_sayaci: [1, 1],
            not_kullanilan: HashSet::new(),
            notlar: Vec::new(),
            yer_imi: 0,
            iz: 0,
            yorum_var: HashSet::new(),
            yorum_son: HashMap::new(),
            yorum_acik: HashSet::new(),
            yorum_kapali: HashSet::new(),
            yanitlar: HashMap::new(),
            par_sira: 0,
        }
    }

    /// Köprünün ilişki kimliği (yer imine giden köprüde yok).
    fn kopru_kimligi(&mut self, k: &Kopru) -> Option<String> {
        if k.adres.is_empty() {
            return None;
        }
        if let Some(r) = &k.rid {
            return Some(r.clone());
        }
        if let Some((id, _)) = self.kopru_iliskileri.iter().find(|(_, a)| *a == k.adres) {
            return Some(id.clone());
        }
        let id = format!("rIdYztK{:x}{}", self.zaman & 0xffff_ffff, self.kopru_iliskileri.len() + 1);
        self.kopru_iliskileri.push((id.clone(), k.adres.clone()));
        Some(id)
    }

    /// Notun kimliği; yeni ya da değişmiş notun XML'i kaydedilir.
    fn not_kimligi(&mut self, n: &crate::belge::Not) -> i32 {
        let s = n.son as usize;
        let degismedi = n.ozgun_metin.as_deref() == Some(n.metin.as_str()) && n.ham.is_some();
        let id = match n.kimlik {
            Some(i) if !self.not_kullanilan.contains(&(n.son, i)) => i,
            _ => {
                let i = self.not_sayaci[s];
                self.not_sayaci[s] += 1;
                i
            }
        };
        self.not_kullanilan.insert((n.son, id));
        let ozgunu = degismedi && n.kimlik == Some(id);
        self.notlar.push((n.son, id, (!ozgunu).then(|| not_xml(n.son, id, &n.metin))));
        id
    }
}

/// Dipnot/son not öğesi (satırlar paragraf olur).
fn not_xml(son: bool, id: i32, metin: &str) -> String {
    let (oge, isaret) = if son { ("endnote", "endnoteRef") } else { ("footnote", "footnoteRef") };
    let mut x = format!(r#"<w:{oge} w:id="{id}">"#);
    for (k, satir) in metin.split('\n').enumerate() {
        x.push_str(r#"<w:p><w:pPr><w:spacing w:after="0"/></w:pPr>"#);
        if k == 0 {
            x.push_str(&format!(r#"<w:r><w:rPr><w:vertAlign w:val="superscript"/><w:sz w:val="20"/></w:rPr><w:{isaret}/></w:r>"#));
            x.push_str(r#"<w:r><w:rPr><w:sz w:val="20"/></w:rPr><w:t xml:space="preserve"> </w:t></w:r>"#);
        }
        if !satir.is_empty() {
            x.push_str(r#"<w:r><w:rPr><w:sz w:val="20"/></w:rPr><w:t xml:space="preserve">"#);
            kacir(satir, &mut x);
            x.push_str("</w:t></w:r>");
        }
        x.push_str("</w:p>");
    }
    x.push_str(&format!("</w:{oge}>"));
    x
}

/// Gövdede başvurulan not kimlikleri.
fn basvurulan_notlar(govde: &str, son: bool) -> HashSet<i32> {
    let etiket = if son { "<w:endnoteReference" } else { "<w:footnoteReference" };
    let mut v = HashSet::new();
    let mut kalan = govde;
    while let Some(i) = kalan.find(etiket) {
        let e = kalan[i..].find('>').map_or(kalan.len(), |j| i + j);
        if let Some(d) = ozellik_degeri(&kalan[i..e], "w:id").and_then(|d| d.parse().ok()) {
            v.insert(d);
        }
        kalan = &kalan[e..];
    }
    v
}

/// Not parçası: özgündeki ayırıcılar ve başvurulan notlar kalır, değişen ve
/// yeni notlar yazılır. Değişiklik yoksa `None`.
fn not_parcasi(ozgun: Option<&str>, son: bool, govde: &str, notlar: &[(bool, i32, Option<String>)]) -> Option<String> {
    let oge = if son { "endnote" } else { "footnote" };
    let basvurulan = basvurulan_notlar(govde, son);
    let yeniler: Vec<(i32, &String)> = notlar.iter().filter(|n| n.0 == son).filter_map(|n| n.2.as_ref().map(|x| (n.1, x))).collect();
    let yeni_kimlik: HashSet<i32> = yeniler.iter().map(|(i, _)| *i).collect();
    match ozgun {
        Some(o) => {
            let doc = Document::parse(o).ok()?;
            let kok = doc.root_element();
            let ilk = kok.children().find(|c| c.is_element());
            let bas_son = ilk.map_or_else(|| o.rfind("</").unwrap_or(o.len()), |c| c.range().start);
            let mut x = o[..bas_son].to_string();
            if x.ends_with("/>") {
                x.truncate(x.len() - 2);
                x.push('>');
            }
            let mut atildi = false;
            for c in kok.children().filter(|c| c.is_element()) {
                let id = w_attr(&c, "id").and_then(|v| v.parse::<i32>().ok());
                let ayirici = w_attr(&c, "type").is_some();
                let kalsin = ayirici || id.is_some_and(|i| basvurulan.contains(&i) && !yeni_kimlik.contains(&i));
                if kalsin {
                    x.push_str(&o[c.range()]);
                } else {
                    atildi = true;
                }
            }
            if !atildi && yeniler.is_empty() {
                return None;
            }
            yeniler.iter().for_each(|(_, y)| x.push_str(y));
            x.push_str(&format!("</w:{oge}s>"));
            Some(x)
        }
        None if !yeniler.is_empty() => {
            let ayirici = |id: i32, tur: &str, ic: &str| {
                format!(r#"<w:{oge} w:type="{tur}" w:id="{id}"><w:p><w:pPr><w:spacing w:after="0" w:line="240" w:lineRule="auto"/></w:pPr><w:r><w:{ic}/></w:r></w:p></w:{oge}>"#)
            };
            let mut x = format!(r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><w:{oge}s xmlns:w="{W}">"#);
            x.push_str(&ayirici(-1, "separator", "separator"));
            x.push_str(&ayirici(0, "continuationSeparator", "continuationSeparator"));
            yeniler.iter().for_each(|(_, y)| x.push_str(y));
            x.push_str(&format!("</w:{oge}s>"));
            Some(x)
        }
        None => None,
    }
}

/// Özgün not parçasındaki en büyük kimlikten sonraki.
fn sonraki_not_kimligi(ozgun: Option<&str>) -> i32 {
    let mut en = 0;
    if let Some(o) = ozgun {
        let mut kalan = o;
        while let Some(i) = kalan.find(" w:id=\"") {
            let k = &kalan[i + 7..];
            let j = k.find('"').unwrap_or(0);
            if let Ok(v) = k[..j].parse::<i32>() {
                en = en.max(v);
            }
            kalan = &k[j..];
        }
    }
    en + 1
}

impl StilKimlik {
    fn standart() -> Self {
        StilKimlik { var: HashMap::new(), eksik: HashSet::new(), madde: false, num_id: 1, ..StilKimlik::bos() }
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
        StilKimlik { var, eksik: HashSet::new(), madde: false, num_id, ..StilKimlik::bos() }
    }

    /// Liste paragrafının (numId, ilvl) değerleri; yeni liste gerekirse not edilir.
    fn numara(&mut self, l: crate::belge::Liste) -> (u32, u8) {
        self.madde = true;
        if self.belge_numaralari.get(&l.grup) == Some(&l.sema) {
            return (l.grup, l.duzey);
        }
        if l.sema == 0 {
            return (self.num_id, l.duzey);
        }
        let num = match self.yeni_numaralar.iter().find(|(s, g, _)| *s == l.sema && *g == l.grup) {
            Some(&(_, _, n)) => n,
            None => {
                let n = self.num_id + 1 + self.yeni_numaralar.len() as u32;
                self.yeni_numaralar.push((l.sema, l.grup, n));
                n
            }
        };
        (num, l.duzey)
    }

    /// Yazılacak numara tanımları: (soyut tanımlar, w:num öğeleri).
    fn numara_tanimlari(&self) -> (String, String) {
        let mut soyut = soyut_tanim(self.soyut_id, 0);
        let mut num = format!(r#"<w:num xmlns:w="{W}" w:numId="{}"><w:abstractNumId w:val="{}"/></w:num>"#, self.num_id, self.soyut_id);
        let mut semalar: Vec<u8> = self.yeni_numaralar.iter().map(|x| x.0).collect();
        semalar.sort();
        semalar.dedup();
        for s in &semalar {
            soyut.push_str(&soyut_tanim(self.soyut_id + *s as u32, *s));
        }
        for (s, _, n) in &self.yeni_numaralar {
            num.push_str(&format!(r#"<w:num xmlns:w="{W}" w:numId="{n}"><w:abstractNumId w:val="{}"/></w:num>"#, self.soyut_id + *s as u32));
        }
        (soyut, num)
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
/// İzlenen değişiklik öğesinin `w:id`, `w:author`, `w:date` öznitelikleri.
fn iz_oznitelikleri(yazar: &str, tarih: &str) -> String {
    use std::sync::atomic::{AtomicU32, Ordering};
    static SIRA: AtomicU32 = AtomicU32::new(0x7800_0000);
    let mut x = format!(r#" w:id="{}" w:author=""#, SIRA.fetch_add(1, Ordering::Relaxed));
    kacir(yazar, &mut x);
    x.push('"');
    if !tarih.is_empty() {
        x.push_str(r#" w:date=""#);
        kacir(tarih, &mut x);
        x.push('"');
    }
    x
}

fn rpr_listesi(b: &Bicim) -> Vec<(String, String)> {
    let mut liste = rpr_listesi_ic(b);
    if let Some(iz) = &b.bicim_izi {
        // Önceki biçim: `w:rPrChange` rPr'nin son çocuğu.
        let mut e = format!("<w:rPrChange{}><w:rPr>", iz_oznitelikleri(&iz.yazar, &iz.tarih));
        rpr_listesi_ic(&iz.onceki).iter().for_each(|(_, x)| e.push_str(x));
        e.push_str("</w:rPr></w:rPrChange>");
        liste.retain(|(ad, _)| ad != "rPrChange");
        liste.push(("rPrChange".into(), e));
    }
    liste
}

fn rpr_listesi_ic(b: &Bicim) -> Vec<(String, String)> {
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
/// Bir dilim: düz metin, dipnot başvurusu ya da alan (SEQ, REF).
fn parca_xml(metin: &str, bicim: &Bicim, ids: &mut StilKimlik, x: &mut String) {
    let Some(alan) = &bicim.alan else {
        let mut b = bicim.clone();
        let stilli = b.ozgun.as_ref().is_some_and(|o| o.iter().any(|(ad, _)| ad == "rStyle"));
        if b.kopru.is_some() && b.renk.is_none() && !b.alti && !stilli {
            // Köprü görünüşü (stil yoksa da mavi, altı çizili).
            b.renk = Some(0x0563C1);
            b.alti = true;
        }
        return satir_xml(metin, &b, x);
    };
    match &alan.tur {
        AlanTuru::Not(n) => {
            let id = ids.not_kimligi(n);
            let mut b = bicim.clone();
            b.dikey = Dikey::Ust;
            x.push_str("<w:r><w:rPr>");
            rpr_listesi(&b).iter().for_each(|(_, e)| x.push_str(e));
            x.push_str("</w:rPr>");
            x.push_str(&format!(r#"<w:{} w:id="{id}"/></w:r>"#, if n.son { "endnoteReference" } else { "footnoteReference" }));
        }
        AlanTuru::Resim(r) => {
            let p = resim_xml(&r.kimlik, 7000 + alan.kimlik as u32, tr("Resim"), r.en, r.boy);
            if let (Some(b), Some(s)) = (p.find("<w:r>"), p.rfind("</w:p>")) {
                x.push_str(&p[b..s]);
            }
        }
        AlanTuru::Sira { etiket, kod } | AlanTuru::Basvuru { yer_imi: etiket, kod } => {
            let kod = if kod.is_empty() {
                match &alan.tur {
                    AlanTuru::Sira { .. } => format!(r" SEQ {etiket} \* ARABIC "),
                    _ => format!(r" REF {etiket} \h "),
                }
            } else {
                format!(" {kod} ")
            };
            x.push_str(r#"<w:fldSimple w:instr=""#);
            kacir(&kod, x);
            x.push_str(r#"">"#);
            let mut b = bicim.clone();
            b.alan = None;
            b.kopru = None;
            satir_xml(metin, &b, x);
            x.push_str("</w:fldSimple>");
        }
    }
}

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
    let stil_degisti = o.is_none_or(|o| o.imza.stil != p.stil || o.imza.liste != p.liste_bilgisi());
    let hiza_degisti = o.is_none_or(|o| o.imza.hiza != p.hiza);
    let bos = Vec::new();
    let ppr_ozgun = o.map_or(&bos, |o| &o.ppr);
    let mut kaldir: Vec<&str> = Vec::new();
    let mut ekle: Vec<(&str, String)> = Vec::new();
    if o.is_none_or(|o| o.imza.kenarlik != p.kenarlik) {
        kaldir.extend(["pBdr", "shd"]);
        if let Some(k) = p.kenarlik {
            let mut e = String::new();
            for (ad, bit) in [("top", crate::belge::UST), ("left", crate::belge::SOL), ("bottom", crate::belge::ALT), ("right", crate::belge::SAG)] {
                if k.kenarlar & bit != 0 {
                    e.push_str(&format!(r#"<w:{ad} w:val="single" w:sz="{}" w:space="{}" w:color="{:06X}"/>"#, k.kalinlik, if bit & (crate::belge::SOL | crate::belge::SAG) != 0 { 4 } else { 1 }, k.renk));
                }
            }
            if !e.is_empty() {
                ekle.push(("pBdr", format!("<w:pBdr>{e}</w:pBdr>")));
            }
            if let Some(g) = k.golge {
                ekle.push(("shd", format!(r#"<w:shd w:val="clear" w:color="auto" w:fill="{g:06X}"/>"#)));
            }
        }
    }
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
        if let Some(l) = p.liste_bilgisi() {
            let (num, ilvl) = ids.numara(l);
            ekle.push(("numPr", format!(r#"<w:numPr><w:ilvl w:val="{ilvl}"/><w:numId w:val="{num}"/></w:numPr>"#)));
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
    let once = o.map_or_else(Aralik::default, |o| o.imza.aralik);
    aralik_ogeleri(ppr_ozgun, once, p.aralik, &mut kaldir, &mut ekle);
    if !p.duraklar.is_empty() && !ppr_ozgun.iter().any(|(ad, _)| ad == "tabs") {
        ekle.push(("tabs", duraklar_xml(&p.duraklar)));
    }
    if let Some(iz) = &p.par_izi {
        // Önceki paragraf biçimi.
        let e = iz.ham.clone().unwrap_or_else(|| {
            let mut e = format!("<w:pPrChange{}><w:pPr>", iz_oznitelikleri(&iz.yazar, &iz.tarih));
            if let Some(id) = ids.id(iz.stil) {
                e.push_str(r#"<w:pStyle w:val=""#);
                kacir(&id, &mut e);
                e.push_str(r#""/>"#);
            }
            if iz.stil == Stil::Madde {
                e.push_str(&format!(r#"<w:numPr><w:ilvl w:val="0"/><w:numId w:val="{}"/></w:numPr>"#, ids.num_id));
            }
            match iz.hiza {
                Hiza::Sol => {}
                Hiza::Orta => e.push_str(r#"<w:jc w:val="center"/>"#),
                Hiza::Sag => e.push_str(r#"<w:jc w:val="right"/>"#),
                Hiza::IkiYana => e.push_str(r#"<w:jc w:val="both"/>"#),
            }
            e.push_str("</w:pPr></w:pPrChange>");
            e
        });
        ekle.push(("pPrChange", e));
    }
    let mut ppr = ozellik_duzenle(ppr_ozgun, &kaldir, ekle, PPR_SIRA);
    let isaret_ozgun = o.and_then(|o| o.imza.isaret.clone());
    if p.isaret != isaret_ozgun {
        // Paragraf işaretinin izi değişti: eskisi çıkar, yenisi rPr'nin başına.
        for (ad, xml) in &mut ppr {
            if ad == "rPr" {
                for etiket in ["<w:ins ", "<w:del "] {
                    if let Some(i) = xml.find(etiket) {
                        if let Some(son) = xml[i..].find("/>") {
                            xml.replace_range(i..i + son + 2, "");
                        }
                    }
                }
            }
        }
        ppr.retain(|(ad, xml)| ad != "rPr" || xml.trim_end_matches(' ') != "<w:rPr></w:rPr>");
        if let Some(iz) = &p.isaret {
            let ad = if iz.tur == IzTuru::Ekleme { "ins" } else { "del" };
            let oge = format!("<w:{ad}{}/>", iz_oznitelikleri(&iz.yazar, &iz.tarih));
            match ppr.iter_mut().find(|(a, _)| a == "rPr") {
                Some((_, xml)) if xml.starts_with("<w:rPr>") => xml.insert_str(7, &oge),
                Some((_, xml)) => *xml = format!("<w:rPr>{oge}</w:rPr>"),
                None => ppr = ozellik_duzenle(&ppr, &[], vec![("rPr", format!("<w:rPr>{oge}</w:rPr>"))], PPR_SIRA),
            }
        }
    }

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
    // Yazıt'ın yer imleri: paragrafın başından sonuna (resim yazısında
    // etiket ve numaranın sonuna).
    let ilk_imi = ids.yer_imi;
    for ad in &p.yer_imleri {
        ids.yer_imi += 1;
        x.push_str(&format!(r#"<w:bookmarkStart w:id="{}" w:name=""#, 880_000 + ids.yer_imi));
        kacir(ad, x);
        x.push_str(r#""/>"#);
    }
    let imleri_kapat = |x: &mut String| {
        for k in ilk_imi + 1..=ilk_imi + p.yer_imleri.len() as u32 {
            x.push_str(&format!(r#"<w:bookmarkEnd w:id="{}"/>"#, 880_000 + k));
        }
    };
    let kapsam = if p.yer_imleri.is_empty() { None } else { crate::belge::etiket_kapsami(p) };
    for iz in &p.murekkep {
        ids.murekkep += 1;
        // Belgedeki öbür şekillerle çakışmayacak kimlik aralığı.
        x.push_str(&iz.xml(1_900_000_000 + ids.murekkep));
    }
    let parcalar: Vec<(std::ops::Range<usize>, &Bicim)> = p.araliklar().filter(|(r, _)| !r.is_empty()).collect();
    let mut k = 0;
    while k < parcalar.len() {
        // Aynı köprüdeki ardışık parçalar tek w:hyperlink içinde.
        let kopru = parcalar[k].1.kopru.clone();
        let son = match &kopru {
            Some(kp) => parcalar[k..].iter().position(|(_, b)| b.kopru.as_ref() != Some(kp)).map_or(parcalar.len(), |n| k + n),
            None => k + 1,
        };
        if let Some(kp) = &kopru {
            x.push_str("<w:hyperlink");
            if let Some(id) = ids.kopru_kimligi(kp) {
                x.push_str(&format!(r#" xmlns:r="{R_NS}" r:id="{id}""#));
            }
            if !kp.yer_imi.is_empty() {
                x.push_str(r#" w:anchor=""#);
                kacir(&kp.yer_imi, x);
                x.push('"');
            }
            x.push_str(r#" w:history="1">"#);
        }
        for j in k..son {
            let (r, bicim) = &parcalar[j];
            let yorum = bicim.yorum.filter(|n| ids.yorum_var.contains(n));
            if let Some(n) = yorum {
                if ids.yorum_acik.insert(n) {
                    x.push_str(&format!(r#"<w:commentRangeStart w:id="{n}"/>"#));
                    for y in ids.yanitlar.get(&n).cloned().unwrap_or_default() {
                        ids.yorum_acik.insert(y);
                        x.push_str(&format!(r#"<w:commentRangeStart w:id="{y}"/>"#));
                    }
                }
            }
            match &bicim.iz {
                Some(iz) => {
                    ids.iz += 1;
                    let ad = if iz.tur == IzTuru::Ekleme { "ins" } else { "del" };
                    x.push_str(&format!(r#"<w:{ad} w:id="{}" w:author=""#, 0x7000_0000u32 + ids.iz));
                    kacir(&iz.yazar, x);
                    x.push('"');
                    if !iz.tarih.is_empty() {
                        x.push_str(r#" w:date=""#);
                        kacir(&iz.tarih, x);
                        x.push('"');
                    }
                    x.push('>');
                    let mut ic = String::new();
                    parca_xml(&p.metin[r.clone()], bicim, ids, &mut ic);
                    if iz.tur == IzTuru::Silme {
                        ic = ic.replace("<w:t ", "<w:delText ").replace("<w:t>", "<w:delText>").replace("</w:t>", "</w:delText>");
                    }
                    x.push_str(&ic);
                    x.push_str(&format!("</w:{ad}>"));
                }
                None => parca_xml(&p.metin[r.clone()], bicim, ids, x),
            }
            if kapsam == Some(r.end) {
                imleri_kapat(x);
            }
            if let Some(n) = yorum {
                let devam = parcalar.get(j + 1).is_some_and(|(_, b)| b.yorum == Some(n));
                if !devam && ids.yorum_son.get(&n) == Some(&ids.par_sira) && ids.yorum_kapali.insert(n) {
                    x.push_str(&format!(r#"<w:commentRangeEnd w:id="{n}"/><w:r><w:commentReference w:id="{n}"/></w:r>"#));
                    for y in ids.yanitlar.get(&n).cloned().unwrap_or_default() {
                        ids.yorum_kapali.insert(y);
                        x.push_str(&format!(r#"<w:commentRangeEnd w:id="{y}"/><w:r><w:commentReference w:id="{y}"/></w:r>"#));
                    }
                }
            }
        }
        if kopru.is_some() {
            x.push_str("</w:hyperlink>");
        }
        k = son;
    }
    if kapsam.is_none() || !parcalar.iter().any(|(r, _)| Some(r.end) == kapsam) {
        imleri_kapat(x);
    }
    if let (Some(o), true) = (o, yer_imleri) {
        o.yer_imi_son.iter().for_each(|e| x.push_str(e));
    }
    x.push_str("</w:p>");
}

/// Notlar ve köprüler için yazım kimlikleriyle.
fn govde_ve_kimlikler(belge: &Belge, basvuru: &[(&str, Option<String>)]) -> (String, StilKimlik) {
    let mut x = String::with_capacity(1024 + belge.paragraflar.len() * 128);
    x.push_str(r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>"#);
    x.push_str(r#"<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">"#);
    if let Some(r) = belge.sayfa.renk {
        x.push_str(&format!(r#"<w:background w:color="{r:06X}"/>"#));
    }
    x.push_str("<w:body>");
    let mut ids = StilKimlik::standart();
    ids.yorum_hazirla(belge);
    let mut p_bas: Option<usize> = None;
    for (sira, p) in belge.paragraflar.iter().enumerate() {
        ids.par_sira = sira;
        if p.blok == BlokTuru::BolumSonu && p.tur == Tur::Blok {
            let sect = p.ozgun.first().map_or("", |o| o.ham.as_str());
            bolum_sonu_yaz(&mut x, p_bas.take(), sect, basvuru);
            continue;
        }
        p_bas = (p.tablo.is_none()).then_some(x.len());
        match (p.tur, p.ozgun.first()) {
            (Tur::Blok, _) if p.tablo.as_ref().is_some_and(|t| t.degisti || p.ozgun.is_empty()) => {
                tablo_xml(p.tablo.as_deref().expect("tablo"), &mut ids, &mut x)
            }
            // Yazıt'ın eklediği blok (resim, sayfa sonu…) kendi XML'iyle.
            (Tur::Blok, Some(o)) => {
                ids.ham_tara(&o.ham);
                x.push_str(&o.ham)
            }
            (Tur::Blok, None) => {}
            _ => paragraf_xml(p, None, &mut ids, false, &mut x),
        }
    }
    // A4, 2,5 cm kenar boşlukları.
    let ilk_farkli = [&belge.ust, &belge.alt].iter().any(|b| b.ilk_sayfa > 1 && !b.bos_mu());
    x.push_str("<w:sectPr>");
    for (etiket, kimlik) in basvuru {
        if let Some(k) = kimlik {
            x.push_str(&format!(r#"<w:{etiket} xmlns:r="{R_NS}" w:type="default" r:id="{k}"/>"#));
            // İlk sayfa farklıysa (`w:titlePg`) ilk sayfada da görünen bilgi ayrıca bağlanır.
            let b = if *etiket == "headerReference" { &belge.ust } else { &belge.alt };
            if ilk_farkli && b.ilk_sayfa < 2 {
                x.push_str(&format!(r#"<w:{etiket} xmlns:r="{R_NS}" w:type="first" r:id="{k}"/>"#));
            }
        }
    }
    sayfa_ogeleri(&belge.sayfa, None).iter().for_each(|(_, e)| x.push_str(e));
    if ilk_farkli {
        x.push_str("<w:titlePg/>");
    }
    x.push_str("</w:sectPr>");
    x.push_str("</w:body></w:document>");
    (x, ids)
}

/// Birebir yazılacak paragrafın yorum işaretleri modelle tutarlı mı: eklenen
/// yanıtın işareti eksik ya da silinen yanıtınki fazla değil.
fn yanitlar_tutarli(belge: &Belge, p: &Paragraf, ham: &str) -> bool {
    if p.tur != Tur::Duz || !ham.contains("comment") {
        return true;
    }
    let isaretli = |id: u32| ham.contains(&format!(r#"commentRangeStart w:id="{id}""#)) || ham.contains(&format!(r#"commentReference w:id="{id}""#));
    let ustler: HashSet<u32> = p.dilimler.iter().filter_map(|d| d.bicim.yorum).collect();
    let eksik = belge.yorumlar.iter().any(|y| y.ust.is_some_and(|u| ustler.contains(&u) && isaretli(u)) && !isaretli(y.kimlik));
    let fazla = ham.match_indices(r#"commentReference w:id=""#).any(|(i, e)| {
        let bas = i + e.len();
        ham[bas..].split('"').next().and_then(|v| v.parse::<u32>().ok()).is_some_and(|id| !belge.yorumlar.iter().any(|y| y.kimlik == id))
    });
    !eksik && !fazla
}

fn imlec(o: &Rc<Ozgun>) -> *const Ozgun {
    Rc::as_ptr(o)
}

/// Kaynaklı belgenin gövdesi. Değişmeyen öğe özgün XML'iyle birebir yazılır;
/// aynı özgünü paylaşan (bölünmüş) paragraflardan yalnız biri birebir olabilir.
fn korumali_govde(belge: &Belge, k: &Kaynak, ids: &mut StilKimlik, basvuru: &[(&str, Option<String>)]) -> String {
    let mut x = String::with_capacity(k.govde_bas.len() + k.govde_son.len() + belge.paragraflar.len() * 256);
    if belge.sayfa.degisti {
        x.push_str(&govde_basi_rengi(&k.govde_bas, belge.sayfa.renk));
    } else {
        x.push_str(&k.govde_bas);
    }

    // 1. geçiş: birebir yazılacaklar (her özgün için ilk uygun paragraf).
    let mut birebir_ozgun: HashSet<*const Ozgun> = HashSet::new();
    let birebir: Vec<bool> = belge
        .paragraflar
        .iter()
        .map(|p| {
            let Some(o) = p.ozgun.first() else { return false };
            let uygun = (p.tur == Tur::Blok && !p.tablo.as_ref().is_some_and(|t| t.degisti)) || (p.tur != Tur::Blok && p.imza() == o.imza);
            uygun && yanitlar_tutarli(belge, p, &o.ham) && birebir_ozgun.insert(imlec(o))
        })
        .collect();

    // 2. geçiş. Bir özgünün görünmez öğeleri ve yer imleri bir kez yazılır.
    let mut aktarilan: HashSet<*const Ozgun> = HashSet::new();
    ids.yorum_hazirla(belge);
    let mut p_bas: Option<usize> = None;
    for (sira, (p, &bire)) in belge.paragraflar.iter().zip(&birebir).enumerate() {
        ids.par_sira = sira;
        if p.blok == BlokTuru::BolumSonu && p.tur == Tur::Blok {
            let sect = p.ozgun.first().map_or("", |o| o.ham.as_str());
            bolum_sonu_yaz(&mut x, p_bas.take(), sect, basvuru);
            continue;
        }
        p_bas = None;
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
            if let Some(t) = &p.tablo {
                tablo_xml(t, ids, &mut x);
            } else if p.tur != Tur::Blok {
                p_bas = Some(x.len());
                paragraf_xml(p, None, ids, false, &mut x);
            }
            continue;
        };
        if bire {
            aktarilan.insert(imlec(o));
            o.onceki.iter().for_each(|e| {
                ids.ham_tara(e);
                x.push_str(e)
            });
            ids.ham_tara(&o.on_ham);
            ids.ham_tara(&o.ham);
            x.push_str(&o.on_ham);
            if p.tablo.is_none() {
                p_bas = Some(x.len());
            }
            x.push_str(&o.ham);
        } else if let Some(t) = &p.tablo {
            artik_yer_imi(o, &mut x, false);
            tablo_xml(t, ids, &mut x);
        } else if p.tur != Tur::Blok {
            let yer_imleri = artik_yer_imi(o, &mut x, false);
            p_bas = Some(x.len());
            paragraf_xml(p, Some(o), ids, yer_imleri, &mut x);
        }
    }
    let son = if belge.sayfa.degisti { bolum_sayfasi(&k.govde_son, &k.govde_bas, &belge.sayfa) } else { k.govde_son.clone() };
    x.push_str(&bolum_duzenle(&son, basvuru));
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
    ids.soyut_id = soyut_id;
    ids.belge_numaralari = numaralar.as_deref().map(numara_semalari).unwrap_or_default();
    let (ekler, basvuru) = ek_parcalar(belge, false);
    ids.not_sayaci = [sonraki_not_kimligi(metin("word/footnotes.xml").as_deref()), sonraki_not_kimligi(metin("word/endnotes.xml").as_deref())];
    let govde = korumali_govde(belge, k, &mut ids, &basvuru);

    let mut degisen: HashMap<&str, String> = HashMap::new();
    let mut yeni_parcalar: Vec<(&str, String)> = Vec::new();
    let mut tur_ekle: Vec<&str> = Vec::new();
    let mut iliski_ekle: Vec<&str> = Vec::new();
    // Not parçaları ve köprü ilişkileri (sahipli metin).
    let mut ek_iliski = kopru_iliskileri(&ids);
    let mut ek_tur: Vec<String> = Vec::new();
    for (son, ad, tur, id) in NOT_PARCALARI {
        let ozgun = metin(ad);
        if let Some(x) = not_parcasi(ozgun.as_deref(), son, &govde, &ids.notlar) {
            if ozgun.is_some() {
                degisen.insert(ad, x);
            } else {
                yeni_parcalar.push((ad, x));
                ek_iliski.push_str(&not_iliskisi(tur, id));
                ek_tur.push(not_turu(tur));
            }
        }
    }
    degisen.insert("word/document.xml", govde);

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
                if let Some(yeni) = numara_ekle(n, &ids.numara_tanimlari()) {
                    degisen.insert("word/numbering.xml", yeni);
                }
            }
            None => {
                yeni_parcalar.push(("word/numbering.xml", numaralar_xml(&ids.numara_tanimlari())));
                tur_ekle.push(r#"<Override PartName="/word/numbering.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.numbering+xml"/>"#);
                iliski_ekle.push(r#"<Relationship Id="rIdYazitNumara" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/numbering" Target="numbering.xml"/>"#);
            }
        }
    }
    // Üst/alt bilgideki ve notlardaki yorumlar da başvurulmuş sayılır.
    for (ad, icerik) in &k.parcalar {
        if ["word/header", "word/footer", "word/footnotes", "word/endnotes"].iter().any(|b| ad.starts_with(b)) {
            ids.ham_tara(&String::from_utf8_lossy(icerik));
        }
    }
    match metin("word/comments.xml") {
        Some(o) => {
            if let Some(y) = yorum_parcasi(belge, Some(&o), &ids.yorum_acik) {
                degisen.insert("word/comments.xml", y);
            }
        }
        None => {
            if let Some(y) = yorum_parcasi(belge, None, &ids.yorum_acik) {
                yeni_parcalar.push(("word/comments.xml", y));
                tur_ekle.push(YORUM_TURU);
                iliski_ekle.push(YORUM_ILISKISI);
            }
        }
    }
    match metin("word/commentsExtended.xml") {
        Some(o) => {
            if let Some(y) = yanit_parcasi(belge, Some(&o), &ids.yorum_acik) {
                degisen.insert("word/commentsExtended.xml", y);
            }
        }
        None => {
            if let Some(y) = yanit_parcasi(belge, None, &ids.yorum_acik) {
                yeni_parcalar.push(("word/commentsExtended.xml", y));
                tur_ekle.push(YANIT_TURU);
                iliski_ekle.push(YANIT_ILISKISI);
            }
        }
    }
    let zemin = belge.sayfa.degisti && belge.sayfa.renk.is_some();
    let izle_farkli = metin("word/settings.xml").map_or(belge.izle, |a| izleme_ayari(&a) != belge.izle);
    let hece_farkli = metin("word/settings.xml").map_or(belge.heceleme, |a| ayar_acik(&a, "autoHyphenation") != belge.heceleme);
    if zemin || belge.koruma_degisti || izle_farkli || hece_farkli {
        match metin("word/settings.xml") {
            Some(a) => {
                let mut yeni = a.clone();
                if hece_farkli {
                    if let Some(y) = ayarlara_heceleme(&yeni, belge.heceleme) {
                        yeni = y;
                    }
                }
                if izle_farkli {
                    if let Some(y) = ayarlara_izleme(&yeni, belge.izle) {
                        yeni = y;
                    }
                }
                if zemin {
                    if let Some(y) = ayarlara_zemin(&yeni) {
                        yeni = y;
                    }
                }
                if belge.koruma_degisti {
                    if let Some(y) = ayarlara_koruma(&yeni, belge.koruma.as_ref()) {
                        yeni = y;
                    }
                }
                if yeni != a {
                    degisen.insert("word/settings.xml", yeni);
                }
            }
            None if !zemin && belge.koruma.is_none() && !belge.izle && !belge.heceleme => {}
            None => {
                yeni_parcalar.push(("word/settings.xml", yeni_ayarlar(belge).unwrap_or_else(|| AYARLAR_ZEMINLI.into())));
                tur_ekle.push(AYARLAR_TURU);
                iliski_ekle.push(r#"<Relationship Id="rIdYazitAyar" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/settings" Target="settings.xml"/>"#);
            }
        }
    }
    if !tur_ekle.is_empty() || !ekler.is_empty() || !ek_iliski.is_empty() || !ek_tur.is_empty() {
        if let Some(t) = metin("[Content_Types].xml") {
            let girdiler: Vec<String> =
                tur_ekle.iter().map(|t| t.to_string()).chain(ekler.iter().map(|e| e.tur.clone())).chain(ek_tur.iter().cloned()).collect();
            degisen.insert("[Content_Types].xml", turleri_ekle(&t, &girdiler));
        }
        let ek = iliski_ekle.concat() + &ekler.iter().map(|e| e.iliski.as_str()).collect::<String>() + &ek_iliski;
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

/// Yazıt liste şemasının dokuz düzeyli Word tanımı.
fn soyut_tanim(id: u32, sema: u8) -> String {
    use crate::liste::{duzey_bicimi, hukuki, Tur, MADDELER};
    let mut x = format!(r#"<w:abstractNum xmlns:w="{W}" w:abstractNumId="{id}"><w:multiLevelType w:val="hybridMultilevel"/>"#);
    for d in 0..9u8 {
        let (tur, ayrac) = duzey_bicimi(sema, d);
        let metin = if tur == Tur::Madde {
            MADDELER[d as usize % 3].to_string()
        } else if hukuki(sema) {
            (1..=d + 1).map(|k| format!("%{k}.")).collect()
        } else {
            format!("%{}{ayrac}", d + 1)
        };
        let sol = 720 + 360 * d as u32;
        x.push_str(&format!(
            r#"<w:lvl w:ilvl="{d}"><w:start w:val="1"/><w:numFmt w:val="{}"/><w:lvlText w:val="{metin}"/><w:lvlJc w:val="left"/><w:pPr><w:ind w:left="{sol}" w:hanging="360"/></w:pPr></w:lvl>"#,
            tur.word()
        ));
    }
    x.push_str("</w:abstractNum>");
    x
}

/// numbering.xml'deki listelerin Yazıt şeması (numId → şema): ilk iki
/// düzeyin biçimine ve metnine göre en yakın şema.
fn numara_semalari(xml: &str) -> HashMap<u32, u8> {
    let Ok(doc) = Document::parse(xml) else { return HashMap::new() };
    let kok = doc.root_element();
    let mut soyutlar: HashMap<&str, u8> = HashMap::new();
    for a in kok.children().filter(|c| w(c, "abstractNum")) {
        let Some(id) = w_attr(&a, "abstractNumId") else { continue };
        let duzey = |n: &str| {
            a.children().find(|c| w(c, "lvl") && w_attr(c, "ilvl") == Some(n)).map(|l| {
                let al = |ad: &str| cocuk(l, ad).and_then(|c| w_attr(&c, "val")).unwrap_or("").to_string();
                (al("numFmt"), al("lvlText"))
            })
        };
        let (b0, m0) = duzey("0").unwrap_or_default();
        let (_, m1) = duzey("1").unwrap_or_default();
        let sema = match b0.as_str() {
            "bullet" | "none" | "" => 0,
            _ if m1.contains("%1") => 6,
            "lowerLetter" => 3,
            "upperLetter" => 4,
            "upperRoman" => 5,
            _ if m0.ends_with(')') => 2,
            _ => 1,
        };
        soyutlar.insert(id, sema);
    }
    kok.children()
        .filter(|c| w(c, "num"))
        .filter_map(|n| {
            let id = w_attr(&n, "numId")?.parse::<u32>().ok()?;
            let soyut = cocuk(n, "abstractNumId").and_then(|c| w_attr(&c, "val"))?;
            Some((id, *soyutlar.get(soyut)?))
        })
        .collect()
}

/// Belgenin numbering.xml'ine liste tanımları ekler: soyut tanımlar
/// şema gereği w:num öğelerinden önce gelir.
fn numara_ekle(xml: &str, (soyut, num): &(String, String)) -> Option<String> {
    let doc = Document::parse(xml).ok()?;
    let (soyut, num) = (soyut.clone(), num.clone());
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

fn numaralar_xml((soyut, num): &(String, String)) -> String {
    format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:numbering xmlns:w="{W}">{soyut}{num}</w:numbering>"#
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

const AYARLAR_ZEMINLI: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:settings xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:displayBackgroundShape/></w:settings>"#;

/// Yeni belgenin ayarları (gerekmiyorsa `None`).
fn yeni_ayarlar(belge: &Belge) -> Option<String> {
    let zemin = belge.sayfa.renk.is_some();
    if !zemin && belge.koruma.is_none() && !belge.izle && !belge.heceleme {
        return None;
    }
    let mut ic = String::new();
    if zemin {
        ic.push_str("<w:displayBackgroundShape/>");
    }
    if belge.izle {
        ic.push_str("<w:trackRevisions/>");
    }
    if let Some(k) = &belge.koruma {
        ic.push_str(&k.xml());
    }
    if belge.heceleme {
        ic.push_str("<w:autoHyphenation/>");
    }
    Some(format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:settings xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">{ic}</w:settings>"#
    ))
}

const AYARLAR_TURU: &str = r#"<Override PartName="/word/settings.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.settings+xml"/>"#;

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
        // İzlenen silme metinde kalır (üstü çizili görünür).
        assert_eq!(p[1].metin, "yarı düz bağsilinen");
        assert_eq!(p[1].gorunen_metin(), "yarı düz bağ");
        // Satır biçimleri ayrı dilimler.
        let k: Vec<_> = p[1].araliklar().map(|(r, b)| (&p[1].metin[r], b.kalin)).collect();
        assert_eq!(k, vec![("yarı ", Some(true)), ("düz", None), (" bağ", Some(true)), ("silinen", None)]);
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

    /// Belge ilişkilerine ek girdilerle paket.
    fn paket_iliskili(govde: &str, iliskiler: &str, ekler: &[(&str, &str)]) -> Vec<u8> {
        let mut t = Cursor::new(Vec::new());
        {
            let mut z = zip::ZipWriter::new(&mut t);
            let rels = format!(
                r#"<?xml version="1.0"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles" Target="styles.xml"/>{iliskiler}</Relationships>"#
            );
            let mut parcalar: Vec<(&str, String)> = vec![
                ("[Content_Types].xml", ICERIK_TURLERI.into()),
                ("_rels/.rels", KOK_ILISKILER.into()),
                ("word/_rels/document.xml.rels", rels),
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

    // ------------------------------------------------ değişiklik izleme, yorumlar

    const IZLI: &str = concat!(
        r#"<w:p><w:r><w:t xml:space="preserve">Sınav </w:t></w:r><w:ins w:id="1" w:author="Ali" w:date="2026-01-02T03:04:05Z"><w:r><w:t>yarın</w:t></w:r></w:ins>"#,
        r#"<w:del w:id="2" w:author="Ali" w:date="2026-01-02T03:04:05Z"><w:r><w:delText>bugün</w:delText></w:r></w:del><w:r><w:t xml:space="preserve"> saat </w:t></w:r>"#,
        r#"<w:commentRangeStart w:id="0"/><w:r><w:t>10</w:t></w:r><w:commentRangeEnd w:id="0"/><w:r><w:commentReference w:id="0"/></w:r></w:p>"#,
        r#"<w:p><w:r><w:t>İkinci</w:t></w:r></w:p>"#,
    );
    const YORUMLAR: &str = r#"<w:comments xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:comment w:id="0" w:author="Veli" w:date="2026-01-03T00:00:00Z" w:initials="V"><w:p><w:r><w:annotationRef/></w:r><w:r><w:t>Saat kesin mi?</w:t></w:r></w:p></w:comment></w:comments>"#;

    #[test]
    fn izli_ve_yorumlu_paragraf_duzenlenebilir() {
        let girdi = paket(IZLI, &[("word/comments.xml", YORUMLAR)]);
        let b = ac_bayt(girdi.clone());
        let p = &b.paragraflar[0];
        assert_eq!(p.tur, Tur::Duz, "{}", p.etiket);
        assert_eq!(p.metin, "Sınav yarınbugün saat 10");
        let iz = |b: usize| p.iz_konumda(b).map(|i| (i.tur, i.yazar.clone()));
        assert_eq!(iz(p.metin.find("yarın").unwrap()), Some((IzTuru::Ekleme, "Ali".into())));
        assert_eq!(iz(p.metin.find("bugün").unwrap()), Some((IzTuru::Silme, "Ali".into())));
        assert_eq!(iz(0), None);
        let yorumlu: String = p.araliklar().filter(|(_, b)| b.yorum == Some(0)).map(|(r, _)| &p.metin[r]).collect();
        assert_eq!(yorumlu, "10");
        assert_eq!(b.yorumlar.len(), 1);
        assert_eq!((b.yorumlar[0].yazar.as_str(), b.yorumlar[0].metin.as_str()), ("Veli", "Saat kesin mi?"));
        // Değişmeyen belge birebir; comments.xml yeniden yazılmaz.
        let cikti = kaydet_bayt(&b);
        assert_eq!(govde_ogeleri(&parca_metin(&cikti, "word/document.xml")), govde_ogeleri(&parca_metin(&girdi, "word/document.xml")));
        assert_eq!(parca_metin(&cikti, "word/comments.xml"), YORUMLAR);
    }

    #[test]
    fn izli_paragraf_duzenlenince_yeniden_yazilir() {
        let mut b = ac_bayt(paket(IZLI, &[("word/comments.xml", YORUMLAR)]));
        let mut p = b.paragraflar[0].clone();
        p.araya(0, "Not: ", &Bicim { iz: Some(Iz::yeni(IzTuru::Ekleme, "Ayşe", "2026-12-09T00:00:00Z")), ..Default::default() });
        b.paragraflar[0] = p;
        b.izle = true;
        let cikti = kaydet_bayt(&b);
        let xml = parca_metin(&cikti, "word/document.xml");
        assert!(xml.contains(r#"w:author="Ayşe""#) && xml.contains("<w:delText"), "{xml}");
        assert_eq!(xml.matches("commentRangeStart").count(), 1);
        assert_eq!(xml.matches("commentRangeEnd").count(), 1);
        assert!(parca_metin(&cikti, "word/settings.xml").contains("trackRevisions"));
        let b2 = ac_bayt(cikti);
        let p2 = &b2.paragraflar[0];
        assert_eq!(p2.metin, "Not: Sınav yarınbugün saat 10");
        assert_eq!(p2.iz_konumda(0).map(|i| i.yazar.as_str()), Some("Ayşe"));
        assert_eq!(p2.iz_konumda(p2.metin.find("bugün").unwrap()).map(|i| i.tur), Some(IzTuru::Silme));
        assert!(b2.izle);
        assert_eq!(b2.yorumlar.len(), 1);
    }

    #[test]
    fn yeni_yorum_ve_silinen_yorum() {
        // Yeni belgede yorum: comments.xml, ilişki ve içerik türü eklenir.
        let mut p = Paragraf::yeni("merhaba dünya");
        p.bicim_uygula(0..7, &|b| b.yorum = Some(3));
        let mut b = Belge::yeni(vec![p, Paragraf::yeni("son")]);
        b.yorumlar.push(crate::belge::Yorum { kimlik: 3, yazar: "Ayşe".into(), bas_harf: "A".into(), tarih: "2026-12-09T00:00:00Z".into(), metin: "iki\nsatır".into(), ozgun: None, ..Default::default() });
        let cikti = kaydet_bayt(&b);
        assert!(parca_metin(&cikti, "[Content_Types].xml").contains("comments+xml"));
        assert!(parca_metin(&cikti, "word/_rels/document.xml.rels").contains("comments.xml"));
        let b2 = ac_bayt(cikti);
        assert_eq!(b2.yorumlar[0].metin, "iki\nsatır");
        let p2 = &b2.paragraflar[0];
        assert_eq!(p2.araliklar().find(|(_, b)| b.yorum.is_some()).map(|(r, _)| r), Some(0..7));
        // Korumalı belgede yorum kaldırılınca comments.xml'den de çıkar.
        let mut b = ac_bayt(paket(IZLI, &[("word/comments.xml", YORUMLAR)]));
        let mut p = b.paragraflar[0].clone();
        let n = p.metin.len();
        p.bicim_uygula(0..n, &|b| b.yorum = None);
        b.paragraflar[0] = p;
        b.yorumlar.clear();
        let cikti = kaydet_bayt(&b);
        assert!(!parca_metin(&cikti, "word/document.xml").contains("comment"));
        assert!(!parca_metin(&cikti, "word/comments.xml").contains("w:comment "));
    }

    #[test]
    fn yanit_ve_cozuldu_gidis_donus() {
        let mut p = Paragraf::yeni("merhaba dünya");
        p.bicim_uygula(0..7, &|b| b.yorum = Some(0));
        let mut b = Belge::yeni(vec![p]);
        let y = |kimlik, ust, metin: &str| crate::belge::Yorum { kimlik, yazar: "Ayşe".into(), bas_harf: "A".into(), tarih: "2026-12-09T00:00:00Z".into(), metin: metin.into(), ust, ..Default::default() };
        b.yorumlar.push(crate::belge::Yorum { cozuldu: true, ..y(0, None, "soru") });
        b.yorumlar.push(y(1, Some(0), "yanıt"));
        let cikti = kaydet_bayt(&b);
        let govde = parca_metin(&cikti, "word/document.xml");
        assert_eq!(govde.matches("commentReference").count(), 2);
        let ext = parca_metin(&cikti, "word/commentsExtended.xml");
        roxmltree::Document::parse(&ext).unwrap();
        roxmltree::Document::parse(&parca_metin(&cikti, "word/comments.xml")).unwrap();
        assert!(ext.contains("paraIdParent") && ext.contains(r#"w15:done="1""#));
        assert!(parca_metin(&cikti, "[Content_Types].xml").contains("commentsExtended+xml"));
        let b2 = ac_bayt(cikti);
        assert_eq!(b2.yorumlar.len(), 2);
        assert!(b2.yorumlar[0].cozuldu && b2.yorumlar[0].ust.is_none());
        assert_eq!(b2.yorumlar[1].ust, Some(0));
        // Yanıtın aralığı üstünün bağını ezmez.
        assert_eq!(b2.paragraflar[0].araliklar().find(|(_, b)| b.yorum.is_some()).map(|(_, b)| b.yorum), Some(Some(0)));
        // Korumalı yazımda yeni yanıt: paragraf yeniden yazılır, işaretleri eklenir.
        let mut b3 = b2.clone();
        b3.yorumlar.push(y(2, Some(0), "ikinci yanıt"));
        let cikti = kaydet_bayt(&b3);
        assert_eq!(parca_metin(&cikti, "word/document.xml").matches("commentReference").count(), 3);
        let b4 = ac_bayt(cikti);
        assert_eq!(b4.yorumlar.iter().filter(|y| y.ust == Some(0)).count(), 2);
        // Değişmeyen belge: commentsExtended yeniden yazılmaz.
        let ilk = kaydet_bayt(&b2);
        let tekrar = kaydet_bayt(&ac_bayt(ilk.clone()));
        assert_eq!(parca_metin(&ilk, "word/commentsExtended.xml"), parca_metin(&tekrar, "word/commentsExtended.xml"));
    }

    #[test]
    fn bicim_ve_paragraf_izi_gidis_donus() {
        use crate::belge::{BicimIzi, Iz, IzTuru, ParIzi};
        let mut p = Paragraf::yeni("kalın oldu");
        p.bicim_uygula(0..5, &|b| {
            b.kalin = Some(true);
            b.bicim_izi = Some(Rc::new(BicimIzi { yazar: "Ali".into(), tarih: "2026-12-09T00:00:00Z".into(), onceki: Bicim::default() }));
        });
        p.hiza = Hiza::Orta;
        p.par_izi = Some(Rc::new(ParIzi { yazar: "Ali".into(), tarih: "2026-12-09T00:00:00Z".into(), stil: Stil::Normal, hiza: Hiza::Sol, ham: None }));
        p.isaret = Some(Iz::yeni(IzTuru::Ekleme, "Ali", "2026-12-09T00:00:00Z"));
        let b = Belge::yeni(vec![p, Paragraf::yeni("ikinci")]);
        let cikti = kaydet_bayt(&b);
        let govde = parca_metin(&cikti, "word/document.xml");
        roxmltree::Document::parse(&govde).unwrap();
        assert!(govde.contains("<w:rPrChange") && govde.contains("<w:pPrChange"));
        assert!(govde.contains("<w:pPr><w:jc") || govde.contains("<w:jc"));
        let b2 = ac_bayt(cikti);
        let p2 = &b2.paragraflar[0];
        assert!(p2.par_izi.as_ref().is_some_and(|i| i.hiza == Hiza::Sol));
        assert!(p2.isaret.as_ref().is_some_and(|i| i.tur == IzTuru::Ekleme));
        assert!(p2.araliklar().next().is_some_and(|(_, b)| b.bicim_izi.is_some() && b.kalin == Some(true)));
        // Ret: kalınlık ve hiza eski haline, iz kalkar.
        let mut p3 = p2.clone();
        assert!(p3.izleri_coz(0..p3.metin.len(), false));
        assert!(p3.par_izi_coz(false));
        assert_eq!(p3.hiza, Hiza::Sol);
        assert!(p3.dilimler.iter().all(|d| d.bicim.kalin != Some(true) && d.bicim.bicim_izi.is_none()));
        // Korumalı yazımda: iz çözülünce rPrChange/pPrChange gider.
        let mut b3 = b2.clone();
        b3.paragraflar[0] = p3;
        b3.paragraflar[0].isaret = None;
        let govde = parca_metin(&kaydet_bayt(&b3), "word/document.xml");
        assert!(!govde.contains("rPrChange") && !govde.contains("pPrChange") && !govde.contains("<w:ins "));
    }

    // ------------------------------------------------ tablo

    const TABLO: &str = concat!(
        r#"<w:tbl><w:tblPr><w:tblStyle w:val="TableGrid"/><w:tblW w:w="0" w:type="auto"/><w:tblLook w:val="04A0"/></w:tblPr>"#,
        r#"<w:tblGrid><w:gridCol w:w="3000"/><w:gridCol w:w="3000"/><w:gridCol w:w="3000"/></w:tblGrid>"#,
        r#"<w:tr><w:trPr><w:tblHeader/></w:trPr><w:tc><w:tcPr><w:tcW w:w="6000" w:type="dxa"/><w:gridSpan w:val="2"/><w:shd w:val="clear" w:color="auto" w:fill="FFF2CC"/></w:tcPr><w:p><w:r><w:rPr><w:b/></w:rPr><w:t>Ad</w:t></w:r></w:p></w:tc>"#,
        r#"<w:tc><w:tcPr><w:tcW w:w="3000" w:type="dxa"/><w:vMerge w:val="restart"/><w:vAlign w:val="center"/></w:tcPr><w:p><w:r><w:t>Not</w:t></w:r></w:p></w:tc></w:tr>"#,
        r#"<w:tr><w:tc><w:tcPr><w:tcW w:w="3000" w:type="dxa"/></w:tcPr><w:p><w:r><w:t>Ali</w:t></w:r></w:p></w:tc><w:tc><w:tcPr><w:tcW w:w="3000" w:type="dxa"/></w:tcPr><w:p><w:r><w:t>Veli</w:t></w:r></w:p></w:tc>"#,
        r#"<w:tc><w:tcPr><w:tcW w:w="3000" w:type="dxa"/><w:vMerge/></w:tcPr><w:p/></w:tc></w:tr></w:tbl>"#,
        r#"<w:p><w:r><w:t>Son</w:t></w:r></w:p>"#,
    );

    #[test]
    fn izli_tablo_hucresi_duzenlenebilir() {
        let tablo = concat!(
            r#"<w:tbl><w:tblPr><w:tblW w:w="0" w:type="auto"/></w:tblPr><w:tblGrid><w:gridCol w:w="4000"/></w:tblGrid>"#,
            r#"<w:tr><w:tc><w:p><w:r><w:t>elma </w:t></w:r><w:del w:id="1" w:author="Ali" w:date="2026-12-09T00:00:00Z"><w:r><w:delText>armut</w:delText></w:r></w:del>"#,
            r#"<w:ins w:id="2" w:author="Ali" w:date="2026-12-09T00:00:00Z"><w:r><w:t>kiraz</w:t></w:r></w:ins></w:p></w:tc></w:tr></w:tbl>"#
        );
        let b = ac_bayt(paket(tablo, &[]));
        let t = b.paragraflar[0].tablo.as_ref().expect("tablo düzenlenebilir");
        let h = &t.satirlar[0].hucreler[0];
        assert!(h.izli_mi());
        assert_eq!(h.gorunen_metin(), "elma kiraz");
        // Hücre değişince izler yeniden yazılır.
        let mut b2 = b.clone();
        let mut t2 = (**t).clone();
        t2.hucre_metni_izli(0, 0, "elma kiraz!", None);
        crate::cizelge::guncelle(&mut b2.paragraflar[0], t2);
        let govde = parca_metin(&kaydet_bayt(&b2), "word/document.xml");
        assert!(govde.contains("<w:del ") && govde.contains("<w:ins ") && govde.contains("armut"));
    }

    #[test]
    fn tablo_okunur_degismeyen_birebir() {
        use crate::cizelge::{Birlesim, Kenarlik};
        let girdi = paket(TABLO, &[]);
        let b = ac_bayt(girdi.clone());
        let p = &b.paragraflar[0];
        assert_eq!(p.blok, BlokTuru::Tablo);
        let t = p.tablo.as_ref().unwrap();
        assert_eq!(t.sutunlar, vec![3000; 3]);
        assert!(t.baslik);
        assert_eq!(t.kenarlik, Kenarlik::Hepsi);
        assert_eq!((t.satirlar[0].hucreler[0].yayilim, t.satirlar[0].hucreler[0].dolgu), (2, Some(0xFFF2CC)));
        assert_eq!(t.satirlar[0].hucreler[1].dikey, Birlesim::Bas);
        assert_eq!(t.satirlar[1].hucreler[2].dikey, Birlesim::Devam);
        assert_eq!(p.metin, "Ad · Not · Ali · Veli");
        // Değişmeyen tablo özgün XML'iyle yazılır.
        let cikti = kaydet_bayt(&b);
        assert_eq!(govde_ogeleri(&parca_metin(&cikti, "word/document.xml"))[0], govde_ogeleri(&parca_metin(&girdi, "word/document.xml"))[0]);
    }

    #[test]
    fn tablo_duzenlenip_yazilir() {
        use crate::cizelge::{Birlesim, Kenarlik};
        let mut b = ac_bayt(paket(TABLO, &[]));
        let mut t = b.paragraflar[0].tablo.as_deref().cloned().unwrap();
        assert!(t.hucre_metni_koy(1, 0, "Ayşe\nYılmaz"));
        t.satir_ekle(1, true);
        t.kenarlik_koy(Kenarlik::Yatay);
        crate::cizelge::guncelle(&mut b.paragraflar[0], t);
        let cikti = kaydet_bayt(&b);
        let xml = parca_metin(&cikti, "word/document.xml");
        assert!(xml.contains(r#"<w:insideV w:val="nil"/>"#), "{xml}");
        assert!(xml.contains("<w:vAlign w:val=\"center\"/>"), "bilinmeyen hücre özelliği korunur");
        assert!(xml.contains("<w:b/>"), "dokunulmayan hücre birebir");
        let b2 = ac_bayt(cikti);
        let t2 = b2.paragraflar[0].tablo.as_ref().unwrap();
        assert_eq!(t2.satirlar.len(), 3);
        assert_eq!(t2.kenarlik, Kenarlik::Yatay);
        assert_eq!(t2.hucre(1, 0).unwrap().metin(), "Ayşe\nYılmaz");
        // Alta eklenen satır dikey birleşime katıldı.
        assert_eq!(t2.satirlar[2].hucreler[2].dikey, Birlesim::Devam);
        assert!(t2.baslik);
        assert_eq!(b2.paragraflar[1].metin, "Son");
    }

    #[test]
    fn yeni_tablo_yeni_belgede() {
        let mut t = crate::cizelge::Tablo::yeni(2, 2, 6000);
        t.hucre_metni_koy(0, 0, "x");
        t.birlestir_sag(1, 0);
        let b = Belge::yeni(vec![crate::cizelge::paragraf(t), Paragraf::yeni("son")]);
        let b2 = ac_bayt(kaydet_bayt(&b));
        let t2 = b2.paragraflar[0].tablo.as_ref().unwrap();
        assert_eq!(t2.satirlar[1].hucreler.len(), 1);
        assert_eq!(t2.satirlar[1].hucreler[0].yayilim, 2);
        assert_eq!(t2.hucre(0, 0).unwrap().metin(), "x");
    }

    #[test]
    fn karmasik_tablo_korunur() {
        let ic_ice = r#"<w:tbl><w:tr><w:tc><w:tbl><w:tr><w:tc><w:p/></w:tc></w:tr></w:tbl><w:p/></w:tc></w:tr></w:tbl>"#;
        let b = ac_bayt(paket(ic_ice, &[]));
        assert_eq!(b.paragraflar[0].blok, BlokTuru::Genel);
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
        // Yer imi korunur (paragraf içindeki yer imi Yazıt'ın olur, kimliği yenilenir).
        assert!(p0.contains(r#"<w:bookmarkStart w:id="880001" w:name="_Toc1"/>"#) && p0.ends_with(r#"<w:bookmarkEnd w:id="880001"/></w:p>"#), "{p0}");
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
    fn sayfa_duzeni_yeni_belgede() {
        use crate::belge::Filigran;
        let mut b = ornek();
        b.sayfa = Sayfa { en: 16838, boy: 11906, ust: 720, alt: 720, sol: 1080, sag: 1080, satir_no: true, renk: Some(0xE3F2FD), degisti: true, ..Default::default() };
        b.ust.filigran = Some(Filigran { metin: "TASLAK".into(), capraz: true });
        b.ust.degisti = true;
        let bayt = kaydet_bayt(&b);
        let govde = parca_metin(&bayt, "word/document.xml");
        assert!(govde.contains(r#"<w:pgSz w:w="16838" w:h="11906" w:orient="landscape"/>"#), "{govde}");
        assert!(govde.contains(r#"<w:background w:color="E3F2FD"/>"#));
        assert!(parca_metin(&bayt, "word/settings.xml").contains("<w:displayBackgroundShape/>"));
        let geri = ac_bayt(bayt);
        assert_eq!(Sayfa { degisti: false, ..b.sayfa.clone() }, geri.sayfa);
        assert_eq!(geri.ust.filigran, Some(Filigran { metin: "TASLAK".into(), capraz: true }));
    }

    #[test]
    fn ara_bolum_birebir_korunur_ve_degisince_yazilir() {
        let govde = r#"<w:p><w:pPr><w:jc w:val="center"/><w:sectPr><w:pgSz w:w="16838" w:h="11906" w:orient="landscape"/><w:cols w:space="708"/></w:sectPr></w:pPr><w:r><w:t>yatay</w:t></w:r></w:p><w:p><w:r><w:t>dikey</w:t></w:r></w:p><w:sectPr><w:type w:val="nextPage"/><w:pgSz w:w="11906" w:h="16838"/></w:sectPr>"#;
        let b = ac_bayt(paket(govde, &[]));
        assert_eq!(b.paragraflar.len(), 3);
        assert!(crate::bolum::bolum_mu(&b.paragraflar[1]));
        assert_eq!(b.paragraflar[0].metin, "yatay");
        assert!(crate::bolum::sayfasi(&b.paragraflar[1]).yatay());
        let ayni = parca_metin(&kaydet_bayt(&b), "word/document.xml");
        assert!(ayni.contains(govde), "{ayni}");
        // Paragraf değişince bölüm sonu yeniden yazılan paragrafa girer.
        let mut b2 = b.clone();
        b2.paragraflar[0].araya(5, " sayfa", &Bicim::default());
        let x = parca_metin(&kaydet_bayt(&b2), "word/document.xml");
        assert_eq!(x.matches("<w:sectPr").count(), 2, "{x}");
        let geri = ac_bayt(kaydet_bayt(&b2));
        assert_eq!(geri.paragraflar[0].metin, "yatay sayfa");
        assert!(crate::bolum::bolum_mu(&geri.paragraflar[1]));
        assert_eq!(geri.paragraflar[0].hiza, Hiza::Orta);
    }

    #[test]
    fn sayfa_duzeni_kaynakli_belgede_ozgunu_korur() {
        let b = ac_bayt(zengin_paket());
        assert_eq!((b.sayfa.en, b.sayfa.boy, b.sayfa.satir_no, b.sayfa.renk), (11906, 16838, false, None));
        // Değişmeyince bölüm özellikleri birebir kalır.
        let ayni = parca_metin(&kaydet_bayt(&b), "word/document.xml");
        assert!(ayni.contains(r#"<w:sectPr><w:pgSz w:w="11906" w:h="16838"/><w:headerReference w:type="default" r:id="rId7"/></w:sectPr>"#), "{ayni}");
        let mut b = b;
        b.sayfa.sol = 2880;
        b.sayfa.sag = 2880;
        b.sayfa.satir_no = true;
        b.sayfa.renk = Some(0xFFF8DC);
        b.sayfa.degisti = true;
        let bayt = kaydet_bayt(&b);
        let govde = parca_metin(&bayt, "word/document.xml");
        // Üst bilgi başvurusu kalır, sayfa öğeleri şema sırasıyla arkasından gelir.
        assert!(
            govde.contains(r#"<w:sectPr><w:headerReference w:type="default" r:id="rId7"/><w:pgSz w:w="11906" w:h="16838"/><w:pgMar w:top="1417" w:right="2880" w:bottom="1417" w:left="2880" w:header="708" w:footer="708" w:gutter="0"/><w:lnNumType w:countBy="1" w:restart="continuous"/></w:sectPr>"#),
            "{govde}"
        );
        assert!(govde.contains(r#"<w:background w:color="FFF8DC"/><w:body>"#), "{govde}");
        let geri = ac_bayt(bayt);
        assert_eq!((geri.sayfa.sol, geri.sayfa.satir_no, geri.sayfa.renk), (2880, true, Some(0xFFF8DC)));
        // Rengi kaldırınca arka plan da gider.
        let mut g = geri;
        g.sayfa.renk = None;
        g.sayfa.degisti = true;
        assert!(!parca_metin(&kaydet_bayt(&g), "word/document.xml").contains("w:background"));
    }

    #[test]
    fn girinti_ve_aralik() {
        use crate::belge::{Aralik, Sutun};
        let govde = r#"<w:p><w:pPr><w:spacing w:before="100" w:beforeAutospacing="1" w:line="360" w:lineRule="auto"/><w:ind w:start="720" w:hanging="360"/></w:pPr><w:r><w:t>asılı</w:t></w:r></w:p><w:p><w:r><w:t>sade</w:t></w:r></w:p><w:sectPr><w:pgSz w:w="11906" w:h="16838"/><w:cols w:num="2" w:space="567" w:sep="1"/></w:sectPr>"#;
        let mut b = ac_bayt(paket(govde, &[]));
        assert_eq!(b.paragraflar[0].aralik, Aralik { ilk: Some(-360), sol: Some(720), sag: None, once: Some(100), sonra: None, satir: Some(crate::belge::Satir::Kat(360)) });
        assert_eq!(b.sayfa.sutun, Sutun { sayi: 2, bosluk: 567, enler: Vec::new() });
        // Sütunlar değişmeden başka sayfa ayarı değişince özgün w:cols (ayırıcı) kalır.
        b.sayfa.satir_no = true;
        b.sayfa.degisti = true;
        b.paragraflar[0].aralik.sol = Some(1134);
        b.paragraflar[0].aralik.once = Some(240);
        b.paragraflar[1].aralik.sag = Some(567);
        b.paragraflar[1].aralik.sonra = Some(0);
        let x = parca_metin(&kaydet_bayt(&b), "word/document.xml");
        // Asılı girinti ve satır aralığı kalır; autospacing before'u ezmesin diye gider.
        assert!(x.contains(r#"<w:spacing w:before="240" w:line="360" w:lineRule="auto"/><w:ind w:left="1134" w:hanging="360"/>"#), "{x}");
        assert!(x.contains(r#"<w:pPr><w:spacing w:after="0"/><w:ind w:right="567"/></w:pPr>"#), "{x}");
        assert!(x.contains(r#"<w:cols w:num="2" w:space="567" w:sep="1"/>"#), "{x}");
        let geri = ac_bayt(kaydet_bayt(&b));
        assert_eq!(geri.paragraflar[1].aralik, Aralik { sol: None, sag: Some(567), once: None, sonra: Some(0), satir: None, ilk: None });
        // Değeri öntanıma döndürmek özelliği kaldırır.
        let mut g = geri;
        g.paragraflar[1].aralik = Aralik::default();
        let x = parca_metin(&kaydet_bayt(&g), "word/document.xml");
        assert!(x.contains("<w:p><w:r><w:t>sade</w:t></w:r></w:p>") || x.contains(r#"<w:p><w:r><w:t xml:space="preserve">sade</w:t></w:r></w:p>"#), "{x}");
    }

    #[test]
    fn sutun_hazirlari() {
        use crate::belge::Sutun;
        let mut b = ornek();
        let alan = b.sayfa.alan();
        b.sayfa.sutun = Sutun::hazir(3, alan);
        b.sayfa.degisti = true;
        assert_eq!(b.sayfa.sutun_sira(), Some(3));
        let yerler = b.sayfa.sutun.yerler(alan);
        assert_eq!(yerler.last().map(|(x, e)| x + e), Some(alan));
        let x = parca_metin(&kaydet_bayt(&b), "word/document.xml");
        assert!(x.contains(r#"<w:cols w:num="2" w:space="720" w:equalWidth="0"><w:col w:w=""#), "{x}");
        let geri = ac_bayt(kaydet_bayt(&b));
        assert_eq!(geri.sayfa.sutun_sira(), Some(3));
        // Kâğıt yataya dönünce sütun oranları korunur.
        let mut y = geri.sayfa.clone();
        std::mem::swap(&mut y.en, &mut y.boy);
        assert_eq!(y.sutun_sira(), Some(3));
        assert_eq!(Sutun::hazir(2, alan).yerler(alan).len(), 3);
    }

    #[test]
    fn kopru_gidis_donus() {
        use crate::belge::Kopru;
        let govde = r#"<w:p><w:r><w:t xml:space="preserve">Bkz. </w:t></w:r><w:hyperlink r:id="rId9" w:history="1"><w:r><w:rPr><w:rStyle w:val="Hyperlink"/></w:rPr><w:t>site</w:t></w:r></w:hyperlink><w:r><w:t xml:space="preserve"> ve </w:t></w:r><w:hyperlink w:anchor="Giris"><w:r><w:t>giriş</w:t></w:r></w:hyperlink></w:p><w:p><w:bookmarkStart w:id="3" w:name="Giris"/><w:r><w:t>Giriş</w:t></w:r><w:bookmarkEnd w:id="3"/></w:p>"#;
        let rel = r#"<Relationship Id="rId9" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/hyperlink" Target="https://ornek.org/a?b=1&amp;c=2" TargetMode="External"/>"#;
        let mut b = ac_bayt(paket_iliskili(govde, rel, &[]));
        let p = &b.paragraflar[0];
        assert_eq!(p.tur, Tur::Duz, "{}", p.etiket);
        assert_eq!(p.bicim_konumda(6).kopru.as_deref().map(|k| k.adres.as_str()), Some("https://ornek.org/a?b=1&c=2"));
        assert_eq!(p.bicim_konumda(15).kopru.as_deref().map(|k| k.yer_imi.as_str()), Some("Giris"));
        assert_eq!(b.paragraflar[1].yer_imleri, vec!["Giris".to_string()]);
        // Düzenleyince köprüler ilişkileriyle yazılır; yenisi ilişki ekler.
        let yeni = Rc::new(Kopru { adres: "https://pardus.org.tr".into(), ..Default::default() });
        let p = &mut b.paragraflar[0];
        p.araya(p.metin.len(), " Pardus", &Bicim { kopru: Some(yeni), ..Default::default() });
        let cikti = kaydet_bayt(&b);
        let x = parca_metin(&cikti, "word/document.xml");
        assert!(x.contains(r#"r:id="rId9" w:history="1"><w:r><w:rPr><w:rStyle w:val="Hyperlink"/></w:rPr><w:t xml:space="preserve">site</w:t></w:r></w:hyperlink>"#), "{x}");
        assert!(x.contains(r#"<w:hyperlink w:anchor="Giris" w:history="1">"#), "{x}");
        let r = parca_metin(&cikti, "word/_rels/document.xml.rels");
        assert!(r.contains(r#"Target="https://pardus.org.tr" TargetMode="External""#), "{r}");
        let geri = ac_bayt(cikti);
        let p = &geri.paragraflar[0];
        assert!(p.metin.ends_with(" Pardus"));
        assert_eq!(p.bicim_konumda(p.metin.len()).kopru.as_deref().map(|k| k.adres.as_str()), Some("https://pardus.org.tr"));
    }

    #[test]
    fn dipnot_ve_alanlar() {
        let govde = r#"<w:p><w:r><w:t>Metin</w:t></w:r><w:r><w:rPr><w:rStyle w:val="FootnoteReference"/></w:rPr><w:footnoteReference w:id="2"/></w:r><w:r><w:t xml:space="preserve"> ve son</w:t></w:r><w:r><w:endnoteReference w:id="1"/></w:r></w:p><w:p><w:bookmarkStart w:id="5" w:name="_Ref1"/><w:r><w:t xml:space="preserve">Şekil </w:t></w:r><w:r><w:fldChar w:fldCharType="begin"/></w:r><w:r><w:instrText xml:space="preserve"> SEQ Şekil \* ARABIC </w:instrText></w:r><w:r><w:fldChar w:fldCharType="separate"/></w:r><w:r><w:t>7</w:t></w:r><w:r><w:fldChar w:fldCharType="end"/></w:r><w:bookmarkEnd w:id="5"/><w:r><w:t>: Harita</w:t></w:r></w:p><w:p><w:r><w:t xml:space="preserve">Bkz. </w:t></w:r><w:fldSimple w:instr=" REF _Ref1 \h "><w:r><w:t>eski</w:t></w:r></w:fldSimple></w:p><w:p><w:r><w:fldChar w:fldCharType="begin"/></w:r><w:r><w:instrText> PAGE </w:instrText></w:r><w:r><w:fldChar w:fldCharType="separate"/></w:r><w:r><w:t>1</w:t></w:r><w:r><w:fldChar w:fldCharType="end"/></w:r></w:p>"#;
        let dip = r#"<w:footnotes xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:footnote w:type="separator" w:id="-1"><w:p><w:r><w:separator/></w:r></w:p></w:footnote><w:footnote w:type="continuationSeparator" w:id="0"><w:p><w:r><w:continuationSeparator/></w:r></w:p></w:footnote><w:footnote w:id="2"><w:p><w:r><w:footnoteRef/></w:r><w:r><w:t xml:space="preserve"> Kaynak: MEB.</w:t></w:r></w:p></w:footnote><w:footnote w:id="3"><w:p><w:r><w:t>sahipsiz</w:t></w:r></w:p></w:footnote></w:footnotes>"#;
        let son = r#"<w:endnotes xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:endnote w:id="1"><w:p><w:r><w:t>Son not.</w:t></w:r></w:p></w:endnote></w:endnotes>"#;
        let ozgun = paket_iliskili(govde, "", &[("word/footnotes.xml", dip), ("word/endnotes.xml", son)]);
        let mut b = ac_bayt(ozgun.clone());
        let t: Vec<_> = b.paragraflar.iter().map(|p| (p.tur, p.metin.as_str())).collect();
        // Dipnot 1, son not i; SEQ Yazıt'ça numaralanır (7 → 1), REF yer iminin etiketini gösterir.
        assert_eq!(t[0], (Tur::Duz, "Metin1 ve soni"));
        assert_eq!(t[1], (Tur::Duz, "Şekil 1: Harita"));
        assert_eq!(t[2], (Tur::Duz, "Bkz. Şekil 1"));
        assert_eq!(t[3].0, Tur::Kilitli);
        // Değişmeyen paragraf özgün yazılır (açılırken numaralama değişiklik sayılmaz).
        let x = parca_metin(&kaydet_bayt(&b), "word/document.xml");
        assert!(x.contains(r#"<w:footnoteReference w:id="2"/>"#) && x.contains("<w:instrText"), "{x}");
        // Yeni dipnot: kimlik 4; sahipsiz not 3 atılır, ayırıcılar kalır.
        let p = &mut b.paragraflar[2];
        let not = Alan::yeni(AlanTuru::Not(crate::belge::Not { metin: "Yeni not\nikinci satır".into(), ..Default::default() }));
        p.araya(p.metin.len(), "*", &Bicim { alan: Some(not), dikey: Dikey::Ust, ..Default::default() });
        crate::belge::alanlari_guncelle(&mut b.paragraflar);
        assert_eq!(b.paragraflar[2].metin, "Bkz. Şekil 12");
        let cikti = kaydet_bayt(&b);
        let x = parca_metin(&cikti, "word/document.xml");
        assert!(x.contains(r#"<w:fldSimple w:instr=" REF _Ref1 \h "><w:r><w:t xml:space="preserve">Şekil 1</w:t></w:r></w:fldSimple>"#), "{x}");
        assert!(x.contains(r#"<w:vertAlign w:val="superscript"/></w:rPr><w:footnoteReference w:id="4"/>"#), "{x}");
        let d = parca_metin(&cikti, "word/footnotes.xml");
        assert!(d.contains(r#"w:type="separator""#) && d.contains(r#"<w:footnote w:id="2">"#) && !d.contains("sahipsiz"), "{d}");
        assert!(d.contains(r#"<w:footnote w:id="4">"#) && d.contains("ikinci satır"), "{d}");
        // Son notlar değişmedi.
        assert_eq!(parca_metin(&cikti, "word/endnotes.xml"), son);
        let geri = ac_bayt(cikti);
        assert_eq!(geri.paragraflar[2].metin, "Bkz. Şekil 12");
        let n = geri.paragraflar[2].bicim_konumda(geri.paragraflar[2].metin.len()).alan.unwrap();
        assert!(matches!(&n.tur, AlanTuru::Not(n) if n.metin == "Yeni not\nikinci satır"));
    }

    #[test]
    fn yeni_belgede_not_parcalari() {
        let mut b = ornek();
        let not = Alan::yeni(AlanTuru::Not(crate::belge::Not { son: true, metin: "bir".into(), ..Default::default() }));
        let p = &mut b.paragraflar[0];
        p.araya(3, "*", &Bicim { alan: Some(not), ..Default::default() });
        let cikti = kaydet_bayt(&b);
        assert!(parca_metin(&cikti, "word/endnotes.xml").contains(r#"<w:endnote w:id="1">"#));
        assert!(parca_metin(&cikti, "[Content_Types].xml").contains("/word/endnotes.xml"));
        assert!(parca_metin(&cikti, "word/_rels/document.xml.rels").contains(r#"Target="endnotes.xml""#));
        assert!(zip::ZipArchive::new(Cursor::new(cikti.clone())).unwrap().by_name("word/footnotes.xml").is_err());
        let geri = ac_bayt(cikti);
        assert!(geri.paragraflar[0].metin.contains('i'));
    }

    #[test]
    fn belge_korumasi_gidis_donus() {
        use crate::ofis_sifre::Koruma;
        // Yeni belge.
        let mut b = ornek();
        b.koruma = Some(Koruma::yeni("readOnly", "abc"));
        let mut t = Cursor::new(Vec::new());
        yaz(&b, &mut t).unwrap();
        let geri = ac_bayt(t.into_inner());
        assert!(geri.koruma.as_ref().unwrap().dogrula("abc"));
        assert_eq!(geri.koruma.as_ref().unwrap().tur, "readOnly");
        // Açılmış belgede kaldırma: ayarların geri kalanı korunur.
        let mut g = geri.clone();
        g.koruma = None;
        g.koruma_degisti = true;
        let mut t = Cursor::new(Vec::new());
        yaz(&g, &mut t).unwrap();
        let bayt = t.into_inner();
        assert!(!parca_metin(&bayt, "word/settings.xml").contains("documentProtection"));
        assert!(ac_bayt(bayt).koruma.is_none());
        // Şema sırası: proofState'ten sonra, compat'tan önce.
        let a = r#"<w:settings xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:zoom w:percent="100"/><w:proofState w:spelling="clean"/><w:defaultTabStop w:val="708"/></w:settings>"#;
        let y = ayarlara_koruma(a, Some(&Koruma::yeni("forms", ""))).unwrap();
        assert!(y.contains(r#"<w:proofState w:spelling="clean"/><w:documentProtection w:edit="forms" w:enforcement="1"/><w:defaultTabStop"#), "{y}");
        assert_eq!(ayarlara_koruma(&y, None).unwrap(), a);
    }

    #[test]
    fn ayarlara_zemin_sirasi() {
        let a = r#"<w:settings xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:zoom w:percent="100"/><w:proofState w:spelling="clean"/></w:settings>"#;
        let y = ayarlara_zemin(a).unwrap();
        assert!(y.contains(r#"<w:zoom w:percent="100"/><w:displayBackgroundShape/><w:proofState"#), "{y}");
        assert_eq!(ayarlara_zemin(&y), None);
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
        let bloklar: Vec<_> = b.paragraflar.iter().filter(|p| !matches!(p.blok, BlokTuru::Genel | BlokTuru::Tablo)).map(|p| p.blok).collect();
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
            Nesne::Alan { tarih: false, etiket: "Okul".into(), deger: "Atatürk Ortaokulu".into() },
            Nesne::Alan { tarih: true, etiket: "Tarih".into(), deger: String::new() },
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

    #[test]
    fn cok_duzeyli_liste_gidis_donus() {
        use crate::belge::Liste;
        let lp = |m: &str, sema, duzey, grup| Paragraf { stil: Stil::Madde, liste: Some(Liste { sema, duzey, grup }), ..Paragraf::yeni(m) };
        let b = Belge::yeni(vec![lp("bir", 1, 0, 1), lp("alt", 1, 1, 1), Paragraf::yeni("ara"), lp("iki", 1, 0, 1), lp("h", 6, 0, 2), lp("h2", 6, 2, 2), lp("m", 0, 1, 0)]);
        let cikti = kaydet_bayt(&b);
        let n = String::from_utf8(parca(&cikti, "word/numbering.xml").unwrap()).unwrap();
        assert!(n.contains(r#"w:lvlText w:val="%1.%2.%3.""#), "{n}");
        let b2 = ac_bayt(cikti.clone());
        let ls: Vec<_> = b2.paragraflar.iter().map(|p| p.liste_bilgisi().map(|l| (l.sema, l.duzey))).collect();
        assert_eq!(ls, [Some((1, 0)), Some((1, 1)), None, Some((1, 0)), Some((6, 0)), Some((6, 2)), Some((0, 1))]);
        let e = crate::liste::etiketler(&b2.paragraflar);
        assert_eq!(e[3].as_deref(), Some("2."));
        assert_eq!(e[5].as_deref(), Some("1.1.1."));
        // Düzenlenmeden yeniden kayıtta (korumalı yol) numaralar korunur.
        let b3 = ac_bayt(kaydet_bayt(&b2));
        assert_eq!(crate::liste::etiketler(&b3.paragraflar), e);
        // Düzey değişince yeniden yazılır.
        let mut b4 = b3.clone();
        b4.paragraflar[1].liste = Some(Liste { duzey: 0, ..b4.paragraflar[1].liste.unwrap() });
        let b5 = ac_bayt(kaydet_bayt(&b4));
        assert_eq!(crate::liste::etiketler(&b5.paragraflar)[1].as_deref(), Some("2."));
    }

    #[test]
    fn satir_araligi_gidis_donus() {
        use crate::belge::{Aralik, Satir};
        let ap = |m: &str, s| Paragraf { aralik: Aralik { satir: Some(s), ..Aralik::default() }, ..Paragraf::yeni(m) };
        let b = Belge::yeni(vec![ap("kat", Satir::Kat(276)), ap("tam", Satir::Tam(400)), ap("enaz", Satir::EnAz(320)), Paragraf::yeni("yok")]);
        let b2 = ac_bayt(kaydet_bayt(&b));
        let s: Vec<_> = b2.paragraflar.iter().map(|p| p.aralik.satir).collect();
        assert_eq!(s, [Some(Satir::Kat(276)), Some(Satir::Tam(400)), Some(Satir::EnAz(320)), None]);
        // Korumalı yolda değiştirme: kural ve değer birlikte yazılır.
        let mut b3 = b2.clone();
        b3.paragraflar[1].aralik.satir = Some(Satir::Kat(480));
        b3.paragraflar[0].aralik.satir = None;
        let b4 = ac_bayt(kaydet_bayt(&b3));
        assert_eq!(b4.paragraflar[1].aralik.satir, Some(Satir::Kat(480)));
        assert_eq!(b4.paragraflar[0].aralik.satir, None);
    }

    #[test]
    fn kenarlik_gidis_donus() {
        use crate::belge::{Kenarlik, ALT, UST};
        let k = Kenarlik { kenarlar: 15, renk: 0x1F4E79, kalinlik: 8, golge: Some(0xFFF2CC) };
        let kp = |m: &str, k| Paragraf { kenarlik: Some(k), ..Paragraf::yeni(m) };
        let b = Belge::yeni(vec![kp("kutu", k), kp("kutu2", k), kp("alt", Kenarlik { kenarlar: UST | ALT, golge: None, ..k }), Paragraf::yeni("yok"), kp("gölge", Kenarlik { kenarlar: 0, renk: 0, kalinlik: 4, golge: Some(0xFFF2CC) })]);
        let cikti = kaydet_bayt(&b);
        let x = parca_metin(&cikti, "word/document.xml");
        assert!(x.contains(r#"<w:pBdr><w:top w:val="single" w:sz="8" w:space="1" w:color="1F4E79"/>"#), "{x}");
        let b2 = ac_bayt(cikti);
        let ks: Vec<_> = b2.paragraflar.iter().map(|p| p.kenarlik).collect();
        assert_eq!(ks, b.paragraflar.iter().map(|p| p.kenarlik).collect::<Vec<_>>());
        // Korumalı yolda kaldırma.
        let mut b3 = b2.clone();
        b3.paragraflar[0].kenarlik = None;
        assert_eq!(ac_bayt(kaydet_bayt(&b3)).paragraflar[0].kenarlik, None);
    }
}
