//! Hücre yorumları (Excel notları): köşe işareti, kart, ekle/düzenle/sil,
//! XLSX `comments` + VML parçası, yeni Excel'in yanıtlı yorumları (okuma).

use bacak_sdk::dil::tr;
use std::cell::RefCell;

use super::*;
use crate::sunum::ciz::Tuval;
use crate::sunum::sekil::{Komut, Yol};
use model::Yorum;
use roxmltree::{Document, Node};

thread_local! {
    static ISARET: RefCell<Option<(u32, slint::Image)>> = const { RefCell::new(None) };
}

/// Hücrenin sağ üst köşesindeki kırmızı üçgen (`boy` piksel).
pub fn isaret(boy: f32) -> slint::Image {
    let b = boy.round().max(3.0) as u32;
    if let Some(r) = ISARET.with(|m| m.borrow().as_ref().filter(|x| x.0 == b).map(|x| x.1.clone())) {
        return r;
    }
    let mut t = Tuval::yeni(b, b);
    let f = b as f64;
    t.yol(&Yol(vec![Komut::M(0.0, 0.0), Komut::L(f, 0.0), Komut::L(f, f), Komut::Z]), None, 0xD32F2F, 255);
    let r = t.slint();
    ISARET.with(|m| *m.borrow_mut() = Some((b, r.clone())));
    r
}

/// Kullanıcının adı (belge izleme ayarındaki yazar).
pub fn yazar() -> String {
    crate::durum(|d| d.yazar.clone())
}

// ------------------------------------------------------------------ XLSX

const SANIYE: &str = "[Threaded comment]";

/// Yanıtlı yorumun eski sürümler için yazılan metninden asıl yorum ve yanıtlar.
fn yanitli_metin(m: &str) -> String {
    let Some(i) = m.find("Comment:") else { return m.to_string() };
    m[i + "Comment:".len()..].lines().map(str::trim).filter(|l| !l.is_empty()).map(|l| if l == "Reply:" { "—" } else { l }).collect::<Vec<_>>().join("\n")
}

/// `comments` parçası → (hücre, yorum).
pub fn xlsx_oku(x: &str) -> Vec<(Adres, Yorum)> {
    let Ok(d) = Document::parse_with_options(x, roxmltree::ParsingOptions { allow_dtd: false, ..Default::default() }) else { return Vec::new() };
    let ad = |n: &Node, a: &str| n.tag_name().name() == a;
    let yazarlar: Vec<String> = d.descendants().filter(|n| ad(n, "author")).map(|n| n.text().unwrap_or("").to_string()).collect();
    let mut v = Vec::new();
    for c in d.descendants().filter(|n| ad(n, "comment")) {
        let Some(a) = c.attribute("ref").and_then(|r| Adres::coz(r.split(':').next().unwrap_or(r))) else { continue };
        let mut yazar = c.attribute("authorId").and_then(|i| i.parse::<usize>().ok()).and_then(|i| yazarlar.get(i)).cloned().unwrap_or_default();
        let metin: String = c
            .children()
            .filter(|n| ad(n, "text"))
            .flat_map(|t| t.descendants().filter(|n| ad(n, "t") && !n.ancestors().any(|a| ad(&a, "rPh"))).filter_map(|n| n.text()))
            .collect();
        let mut metin = metin.replace("\r\n", "\n");
        if metin.starts_with(SANIYE) {
            metin = yanitli_metin(&metin);
        }
        // Excel yorumun başına "Yazar:" satırı koyar.
        if !yazar.is_empty() {
            if let Some(r) = metin.strip_prefix(&format!("{yazar}:")) {
                metin = r.trim_start_matches(['\n', ' ']).to_string();
            }
        }
        if yazar.starts_with("tc=") {
            yazar.clear();
        }
        v.push((a, Yorum { yazar, metin: metin.trim_end().to_string() }));
    }
    v
}

/// Yanıtlı yorumlar (`threadedComments`) ve kişiler → (hücre, yorum); yanıtlar alt alta.
pub fn yanitli_oku(x: &str, kisiler: &HashMap<String, String>) -> Vec<(Adres, Yorum)> {
    let Ok(d) = Document::parse_with_options(x, roxmltree::ParsingOptions { allow_dtd: false, ..Default::default() }) else { return Vec::new() };
    let mut v: Vec<(Adres, Yorum)> = Vec::new();
    for c in d.descendants().filter(|n| n.tag_name().name() == "threadedComment") {
        let Some(a) = c.attribute("ref").and_then(Adres::coz) else { continue };
        let kisi = c.attribute("personId").and_then(|p| kisiler.get(p)).cloned().unwrap_or_default();
        let metin = c.children().find(|n| n.tag_name().name() == "text").and_then(|n| n.text()).unwrap_or("").replace("\r\n", "\n");
        match (c.attribute("parentId"), v.iter_mut().find(|(b, _)| *b == a)) {
            (Some(_), Some((_, y))) => {
                y.metin.push_str(&format!("\n— {}{}", if kisi.is_empty() { String::new() } else { format!("{kisi}: ") }, metin));
            }
            _ => v.push((a, Yorum { yazar: kisi, metin })),
        }
    }
    v
}

/// Kişiler parçası (persons) → kimlik → ad.
pub fn kisiler_oku(x: &str) -> HashMap<String, String> {
    let Ok(d) = Document::parse(x) else { return HashMap::new() };
    d.descendants().filter(|n| n.tag_name().name() == "person").filter_map(|n| Some((n.attribute("id")?.to_string(), n.attribute("displayName").unwrap_or("").to_string()))).collect()
}

fn kac(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

/// `comments` parçası.
pub fn xlsx_yaz(s: &Sayfa) -> String {
    let mut yazarlar: Vec<&str> = s.yorumlar.values().map(|y| y.yazar.as_str()).collect();
    yazarlar.sort_unstable();
    yazarlar.dedup();
    let mut o = String::from("<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<comments xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\"><authors>");
    for y in &yazarlar {
        o.push_str(&format!("<author>{}</author>", kac(y)));
    }
    o.push_str("</authors><commentList>");
    for (a, y) in &s.yorumlar {
        let i = yazarlar.iter().position(|x| *x == y.yazar).unwrap_or(0);
        o.push_str(&format!("<comment ref=\"{}\" authorId=\"{i}\" shapeId=\"0\"><text>", a.a1()));
        o.push_str(&format!("<r><rPr><sz val=\"9\"/><color indexed=\"81\"/><rFont val=\"Tahoma\"/><family val=\"2\"/></rPr><t xml:space=\"preserve\">{}</t></r></text></comment>", kac(&y.metin)));
    }
    o.push_str("</commentList></comments>");
    o
}

const VML_TURU: &str = "<v:shapetype id=\"_x0000_t202\" coordsize=\"21600,21600\" o:spt=\"202\" path=\"m,l,21600r21600,l21600,xe\"><v:stroke joinstyle=\"miter\"/><v:path gradientshapeok=\"t\" o:connecttype=\"rect\"/></v:shapetype>";

/// Yorum kutularının VML şekilleri (kimlikler `ilk_kimlik`ten başlar).
fn vml_sekilleri(s: &Sayfa, ilk_kimlik: u32) -> String {
    let mut o = String::new();
    for (n, a) in s.yorumlar.keys().enumerate() {
        let (r, c) = (a.satir, a.sutun);
        let ust = r.saturating_sub(1);
        o.push_str(&format!(
            "<v:shape id=\"_x0000_s{}\" type=\"#_x0000_t202\" style=\"position:absolute;margin-left:80pt;margin-top:2pt;width:120pt;height:60pt;z-index:{};visibility:hidden\" fillcolor=\"#ffffe1\" o:insetmode=\"auto\"><v:fill color2=\"#ffffe1\"/><v:shadow on=\"t\" color=\"black\" obscured=\"t\"/><v:path o:connecttype=\"none\"/><v:textbox style=\"mso-direction-alt:auto\"><div style=\"text-align:left\"></div></v:textbox><x:ClientData ObjectType=\"Note\"><x:MoveWithCells/><x:SizeWithCells/><x:Anchor>{}, 15, {ust}, 10, {}, 15, {}, 4</x:Anchor><x:AutoFill>False</x:AutoFill><x:Row>{r}</x:Row><x:Column>{c}</x:Column></x:ClientData></v:shape>",
            ilk_kimlik + n as u32,
            n + 1,
            c + 1,
            c + 3,
            ust + 4
        ));
    }
    o
}

/// Yeni VML parçası (`blok`: idmap numarası, sayfa başına farklı).
pub fn vml_yaz(s: &Sayfa, blok: u32) -> String {
    format!(
        "<xml xmlns:v=\"urn:schemas-microsoft-com:vml\" xmlns:o=\"urn:schemas-microsoft-com:office:office\" xmlns:x=\"urn:schemas-microsoft-com:office:excel\"><o:shapelayout v:ext=\"edit\"><o:idmap v:ext=\"edit\" data=\"{blok}\"/></o:shapelayout>{VML_TURU}{}</xml>",
        vml_sekilleri(s, blok * 1024 + 1)
    )
}

/// Var olan VML'den yorum şekillerini çıkarır; başka şekil kalmazsa `None`.
pub fn vml_ayikla(x: &str) -> Option<String> {
    let mut o = String::with_capacity(x.len());
    let mut kalan = x;
    let mut baska = false;
    while let Some(i) = kalan.find("<v:shape ") {
        let Some(j) = kalan[i..].find("</v:shape>").map(|j| i + j + "</v:shape>".len()) else { break };
        o.push_str(&kalan[..i]);
        let sekil = &kalan[i..j];
        if !sekil.contains("ObjectType=\"Note\"") {
            baska = true;
            o.push_str(sekil);
        }
        kalan = &kalan[j..];
    }
    o.push_str(kalan);
    baska.then_some(o)
}

/// Var olan (başka şekiller de içeren) VML'e yorum şekillerini ekler.
pub fn vml_ekle(x: &str, s: &Sayfa) -> String {
    let blok = x.find("data=\"").and_then(|i| x[i + 6..].split(|c: char| !c.is_ascii_digit()).next()).and_then(|v| v.parse::<u32>().ok()).unwrap_or(1);
    let mut sekiller = String::new();
    if !x.contains("_x0000_t202") {
        sekiller.push_str(VML_TURU);
    }
    // Kimlikler bloğun ikinci yarısından: var olan denetimlerle çakışmasın.
    sekiller.push_str(&vml_sekilleri(s, blok * 1024 + 512));
    match x.rfind("</xml>") {
        Some(i) => format!("{}{sekiller}{}", &x[..i], &x[i..]),
        None => format!("{x}{sekiller}"),
    }
}

// ------------------------------------------------------------------ arayüz

/// İmleçteki yorumun kartı.
pub fn goster(ui: &Uygulama) {
    let g = t(ui);
    let kart = hal(|h| {
        let y = h.sayfa().yorumlar.get(&h.imlec)?.clone();
        let ar = h.sayfa().birlesik_aralik(h.imlec).unwrap_or(Aralik::tek(h.imlec));
        let (x, yy, w, _) = h.kutu(ar);
        Some((y, x + w + 6.0, yy))
    });
    match kart {
        Some((y, x, yy)) => {
            g.set_yr_kart_yazar(y.yazar.into());
            g.set_yr_kart_metin(y.metin.into());
            g.set_yr_kart_x(x);
            g.set_yr_kart_y(yy);
            g.set_yr_kart(true);
        }
        None => g.set_yr_kart(false),
    }
}

pub fn ac(ui: &Uygulama) {
    let g = t(ui);
    let (adres, var) = hal(|h| (h.imlec.a1(), h.sayfa().yorumlar.get(&h.imlec).cloned()));
    g.set_yr_hucre(adres.into());
    g.set_yr_metin(var.as_ref().map_or(String::new(), |y| y.metin.clone()).into());
    g.set_yr_var(var.is_some());
    g.set_yr_acik(true);
}

pub fn kaydet(ui: &Uygulama) {
    let g = t(ui);
    let metin = g.get_yr_metin().trim_end().to_string();
    if metin.trim().is_empty() {
        return sil(ui);
    }
    let yazar = yazar();
    hal(|h| {
        h.geri_kaydet();
        let a = h.imlec;
        let s = h.sayfa_mut();
        let eski_yazar = s.yorumlar.get(&a).map(|y| y.yazar.clone());
        s.yorumlar.insert(a, Yorum { yazar: eski_yazar.filter(|y| !y.is_empty()).unwrap_or(yazar), metin });
        s.yorum_degisti = true;
    });
    g.set_yr_acik(false);
    degisti(ui);
}

/// İmleçteki (ya da seçimdeki) yorumları siler.
pub fn sil(ui: &Uygulama) {
    let n = hal(|h| {
        let sec = h.islem_araligi();
        let var = h.sayfa().yorumlar.keys().filter(|a| sec.icinde(**a)).count();
        if var == 0 {
            return 0;
        }
        h.geri_kaydet();
        let s = h.sayfa_mut();
        s.yorumlar.retain(|a, _| !sec.icinde(*a));
        s.yorum_degisti = true;
        var
    });
    t(ui).set_yr_acik(false);
    if n == 0 {
        crate::bildir(ui, tr("Seçimde yorum yok."));
    } else {
        degisti(ui);
    }
}

#[cfg(test)]
mod testler {
    use super::*;

    #[test]
    fn xlsx_gidis_donus() {
        let mut s = Sayfa::yeni("S");
        s.yorumlar.insert(Adres::yeni(1, 1), Yorum { yazar: "Ayşe".into(), metin: "Kontrol et\n<önemli>".into() });
        s.yorumlar.insert(Adres::yeni(0, 3), Yorum { yazar: String::new(), metin: "adsız".into() });
        let v = xlsx_oku(&xlsx_yaz(&s));
        assert_eq!(v.len(), 2);
        let b2 = v.iter().find(|(a, _)| *a == Adres::yeni(1, 1)).unwrap();
        assert_eq!(b2.1.yazar, "Ayşe");
        assert_eq!(b2.1.metin, "Kontrol et\n<önemli>");
        assert_eq!(v.iter().find(|(a, _)| *a == Adres::yeni(0, 3)).unwrap().1.metin, "adsız");
        // VML: notlar ayıklanır, başka şekil yoksa parça kalkar.
        let vml = vml_yaz(&s, 1);
        assert_eq!(vml.matches("ObjectType=\"Note\"").count(), 2);
        assert!(vml_ayikla(&vml).is_none());
        let karisik = vml.replace("</xml>", "<v:shape id=\"_x0000_s1100\"><x:ClientData ObjectType=\"Button\"/></v:shape></xml>");
        let kalan = vml_ayikla(&karisik).unwrap();
        assert!(kalan.contains("Button") && !kalan.contains("Note"));
        let yeni = vml_ekle(&kalan, &s);
        assert_eq!(yeni.matches("ObjectType=\"Note\"").count(), 2);
        assert!(yeni.contains("Button"));
    }

    #[test]
    fn yanitli_yorum() {
        let eski = "[Threaded comment]\n\nYour version of Excel allows you to read this threaded comment; however...\n\nComment:\n    İlk not\nReply:\n    Cevap";
        assert_eq!(yanitli_metin(eski), "İlk not\n—\nCevap");
        let kisiler = kisiler_oku("<personList><person displayName=\"Ali Kaya\" id=\"{P1}\"/></personList>");
        let v = yanitli_oku("<ThreadedComments><threadedComment ref=\"A1\" id=\"{1}\" personId=\"{P1}\"><text>Soru</text></threadedComment><threadedComment ref=\"A1\" id=\"{2}\" parentId=\"{1}\" personId=\"{P1}\"><text>Yanıt</text></threadedComment></ThreadedComments>", &kisiler);
        assert_eq!(v.len(), 1);
        assert_eq!(v[0].1.yazar, "Ali Kaya");
        assert_eq!(v[0].1.metin, "Soru\n— Ali Kaya: Yanıt");
    }
}
