//! Mini grafikler (sparkline): hücre içinde çizgi, sütun ve kazanç/kayıp.

use bacak_sdk::dil::{tr, trf};
use std::cell::RefCell;
use std::collections::HashMap;

use super::*;
use crate::sunum::ciz::Tuval;
use crate::sunum::sekil::{Komut, Yol};
use model::{MiniGrup, MiniOge, MiniTur};
use roxmltree::Node;

/// Excel'in mini grafik uzantısı.
pub const URI: &str = "{05C60535-1F16-4fd2-B633-F4F36F0B64E0}";
const X14: &str = "http://schemas.microsoft.com/office/spreadsheetml/2009/9/main";
const XM: &str = "http://schemas.microsoft.com/office/excel/2006/main";

thread_local! {
    static RESIMLER: RefCell<HashMap<String, slint::Image>> = RefCell::new(HashMap::new());
}

/// Öğenin değerleri (boş ve metin hücreler boşluk).
pub fn degerler(k: &Kitap, si: usize, oge: &MiniOge) -> Vec<Option<f64>> {
    let Some(e) = oge.ifade.as_deref() else { return Vec::new() };
    let Some((s, a)) = k.ifade_araligi(si, e) else { return Vec::new() };
    a.hucreler()
        .take(2000)
        .map(|h| match k.deger(s, h) {
            Deger::Sayi(n) if n.is_finite() => Some(n),
            _ => None,
        })
        .collect()
}

/// Sayfadaki mini grafiklerin hücre → (grup, öğe) haritası.
pub fn harita(s: &Sayfa) -> HashMap<Adres, (usize, usize)> {
    let mut m = HashMap::new();
    for (gi, g) in s.mini.iter().enumerate() {
        for (oi, o) in g.ogeler.iter().enumerate() {
            m.insert(o.konum, (gi, oi));
        }
    }
    m
}

/// Mini grafik resmi (`en`×`boy` piksel; `o` yakınlık).
pub fn resim(g: &MiniGrup, v: &[Option<f64>], en: f32, boy: f32, o: f32) -> Option<slint::Image> {
    let (w, h) = (en.round() as u32, boy.round() as u32);
    if w < 4 || h < 4 || v.iter().all(Option::is_none) {
        return None;
    }
    let anahtar = format!("{:?}|{:?}|{}|{}|{}", g.bicim(), v, w, h, o);
    if let Some(r) = RESIMLER.with(|m| m.borrow().get(&anahtar).cloned()) {
        return Some(r);
    }
    let t = ciz(g, v, w, h, o);
    let r = t.slint();
    RESIMLER.with(|m| {
        let mut m = m.borrow_mut();
        if m.len() > 1000 {
            m.clear();
        }
        m.insert(anahtar, r.clone());
    });
    Some(r)
}

fn ciz(g: &MiniGrup, v: &[Option<f64>], w: u32, h: u32, o: f32) -> Tuval {
    let mut t = Tuval::yeni(w, h);
    let (wf, hf) = (w as f64, h as f64);
    let (px, py) = (2.5 * o as f64, 3.0 * o as f64);
    let sayilar: Vec<f64> = v.iter().flatten().copied().collect();
    let (enk, enb) = sayilar.iter().fold((f64::MAX, f64::MIN), |(a, b), &x| (a.min(x), b.max(x)));
    let n = v.len();
    let ilk = v.iter().position(Option::is_some);
    let son = v.iter().rposition(Option::is_some);
    let enb_i = v.iter().position(|x| *x == Some(enb));
    let enk_i = v.iter().position(|x| *x == Some(enk));
    // Noktanın vurgu rengi (en yüksek > en düşük > ilk > son > negatif).
    let vurgu = |i: usize, x: f64| -> Option<u32> {
        if g.yuksek && Some(i) == enb_i {
            Some(g.yuksek_rengi)
        } else if g.dusuk && Some(i) == enk_i {
            Some(g.dusuk_rengi)
        } else if g.ilk && Some(i) == ilk {
            Some(g.ilk_rengi)
        } else if g.son && Some(i) == son {
            Some(g.son_rengi)
        } else if g.negatif && x < 0.0 {
            Some(g.negatif_rengi)
        } else {
            None
        }
    };
    match g.tur {
        MiniTur::Cizgi => {
            let x_ = |i: usize| if n <= 1 { wf / 2.0 } else { px + i as f64 * (wf - 2.0 * px) / (n - 1) as f64 };
            let y_ = |x: f64| if enb == enk { hf / 2.0 } else { py + (enb - x) / (enb - enk) * (hf - 2.0 * py) };
            let mut yol = Yol::default();
            let mut acik = false;
            for (i, x) in v.iter().enumerate() {
                match x {
                    Some(x) => {
                        yol.0.push(if acik { Komut::L(x_(i), y_(*x)) } else { Komut::M(x_(i), y_(*x)) });
                        acik = true;
                    }
                    None => acik = false,
                }
            }
            if g.eksen && enk < 0.0 && enb > 0.0 {
                t.dikdortgen(0.0, y_(0.0), wf, o as f64, g.eksen_rengi, 255);
            }
            let kalin = (g.cizgi_eni as f64 * 96.0 / 72.0 * o as f64).max(1.0);
            t.yol(&yol, Some(kalin), g.renk, 255);
            let r = (1.6 * o as f64).max(1.5);
            for (i, x) in v.iter().enumerate() {
                let Some(x) = *x else { continue };
                let renk = vurgu(i, x).or(g.isaretler.then_some(g.isaret_rengi));
                if let Some(c) = renk {
                    let (cx, cy) = (x_(i), y_(x));
                    let elmas = Yol(vec![Komut::M(cx, cy - r), Komut::L(cx + r, cy), Komut::L(cx, cy + r), Komut::L(cx - r, cy), Komut::Z]);
                    t.yol(&elmas, None, c, 255);
                }
            }
        }
        MiniTur::Sutun | MiniTur::KazancKayip => {
            let adim = (wf - 2.0 * px) / n.max(1) as f64;
            let cubuk = (adim * 0.8).max(1.0);
            let kk = g.tur == MiniTur::KazancKayip;
            // Sıfır çizgisinin yeri ve ölçek.
            let (alt, ust) = if kk { (-1.0, 1.0) } else { (enk.min(0.0), enb.max(0.0)) };
            let olcek = if ust > alt { (hf - 2.0 * py) / (ust - alt) } else { 0.0 };
            let sifir = py + ust * olcek;
            for (i, x) in v.iter().enumerate() {
                let Some(x) = *x else { continue };
                let d = if kk { x.signum() * if x == 0.0 { 0.0 } else { 1.0 } } else { x };
                let (y0, y1) = if d >= 0.0 { (sifir - d * olcek, sifir) } else { (sifir, sifir - d * olcek) };
                let boy = (y1 - y0).max(if x != 0.0 { 1.0 } else { 0.0 });
                if boy <= 0.0 {
                    continue;
                }
                let renk = vurgu(i, x).unwrap_or(g.renk);
                t.dikdortgen(px + i as f64 * adim + (adim - cubuk) / 2.0, y0, cubuk, boy, renk, 255);
            }
            if g.eksen && (kk || (enk < 0.0 && enb > 0.0)) {
                t.dikdortgen(0.0, sifir, wf, o as f64, g.eksen_rengi, 255);
            }
        }
    }
    t
}

// ------------------------------------------------------------------ XLSX

/// `<ext uri=…>` içindeki `x14:sparklineGroups`.
pub fn oku(ext: Node, renk: &dyn Fn(Node) -> Option<u32>) -> Vec<MiniGrup> {
    let ad = |n: &Node, a: &str| n.tag_name().name() == a;
    let mut v = Vec::new();
    for gn in ext.descendants().filter(|n| ad(n, "sparklineGroup")) {
        let evet = |a: &str| matches!(gn.attribute(a), Some("1" | "true"));
        let mut g = MiniGrup {
            tur: match gn.attribute("type") {
                Some("column") => MiniTur::Sutun,
                Some("stacked") => MiniTur::KazancKayip,
                _ => MiniTur::Cizgi,
            },
            isaretler: evet("markers"),
            yuksek: evet("high"),
            dusuk: evet("low"),
            ilk: evet("first"),
            son: evet("last"),
            negatif: evet("negative"),
            eksen: evet("displayXAxis"),
            cizgi_eni: gn.attribute("lineWeight").and_then(|x| x.parse().ok()).unwrap_or(0.75),
            ..MiniGrup::default()
        };
        for c in gn.children().filter(Node::is_element) {
            let Some(r) = renk(c) else { continue };
            match c.tag_name().name() {
                "colorSeries" => g.renk = r,
                "colorNegative" => g.negatif_rengi = r,
                "colorAxis" => g.eksen_rengi = r,
                "colorMarkers" => g.isaret_rengi = r,
                "colorFirst" => g.ilk_rengi = r,
                "colorLast" => g.son_rengi = r,
                "colorHigh" => g.yuksek_rengi = r,
                "colorLow" => g.dusuk_rengi = r,
                _ => {}
            }
        }
        for sp in gn.descendants().filter(|n| ad(n, "sparkline")) {
            let f = sp.children().find(|n| ad(n, "f")).and_then(|n| n.text()).unwrap_or("").trim();
            let Some(konum) = sp.children().find(|n| ad(n, "sqref")).and_then(|n| n.text()).and_then(|t| Adres::coz(t.trim())) else { continue };
            g.ogeler.push(MiniOge::yeni(konum, f));
        }
        if !g.ogeler.is_empty() {
            g.ozgun = Some(Rc::from(&ext.document().input_text()[gn.range()]));
            v.push(g);
        }
    }
    v
}

fn renk_xml(ad: &str, r: u32) -> String {
    format!("<x14:{ad} rgb=\"FF{r:06X}\"/>")
}

/// Mini grafik uzantısı (`<ext>`); grup yoksa boş.
pub fn ext_xml(s: &Sayfa) -> String {
    if s.mini.is_empty() {
        return String::new();
    }
    let mut o = format!("<ext uri=\"{URI}\" xmlns:x14=\"{X14}\"><x14:sparklineGroups xmlns:xm=\"{XM}\">");
    for g in &s.mini {
        let tur = match g.tur {
            MiniTur::Cizgi => "",
            MiniTur::Sutun => " type=\"column\"",
            MiniTur::KazancKayip => " type=\"stacked\"",
        };
        let b = |ad: &str, v: bool| if v { format!(" {ad}=\"1\"") } else { String::new() };
        if let Some(oz) = &g.ozgun {
            o.push_str(oz);
            continue;
        }
        o.push_str(&format!(
            "<x14:sparklineGroup{tur} displayEmptyCellsAs=\"gap\"{}{}{}{}{}{}{} lineWeight=\"{}\">",
            b("markers", g.isaretler),
            b("high", g.yuksek),
            b("low", g.dusuk),
            b("first", g.ilk),
            b("last", g.son),
            b("negative", g.negatif),
            b("displayXAxis", g.eksen),
            g.cizgi_eni
        ));
        for (ad, r) in [
            ("colorSeries", g.renk),
            ("colorNegative", g.negatif_rengi),
            ("colorAxis", g.eksen_rengi),
            ("colorMarkers", g.isaret_rengi),
            ("colorFirst", g.ilk_rengi),
            ("colorLast", g.son_rengi),
            ("colorHigh", g.yuksek_rengi),
            ("colorLow", g.dusuk_rengi),
        ] {
            o.push_str(&renk_xml(ad, r));
        }
        o.push_str("<x14:sparklines>");
        for s in &g.ogeler {
            o.push_str(&format!("<x14:sparkline><xm:f>{}</xm:f><xm:sqref>{}</xm:sqref></x14:sparkline>", xml_kac(&s.formul), s.konum.a1()));
        }
        o.push_str("</x14:sparklines></x14:sparklineGroup>");
    }
    o.push_str("</x14:sparklineGroups></ext>");
    o
}

fn xml_kac(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

/// Özgün `extLst`'in mini grafik dışındaki uzantılarıyla yeni `extLst`.
pub fn extlst_xml(s: &Sayfa, ozgun: Option<(Node, &str)>) -> String {
    let mut ic = String::new();
    if let Some((n, xml)) = ozgun {
        for e in n.children().filter(|c| c.is_element() && c.attribute("uri") != Some(URI)) {
            ic.push_str(&xml[e.range()]);
        }
    }
    ic.push_str(&ext_xml(s));
    if ic.is_empty() {
        String::new()
    } else {
        format!("<extLst>{ic}</extLst>")
    }
}

// ------------------------------------------------------------------ pencere

fn tur_sira(t: MiniTur) -> i32 {
    match t {
        MiniTur::Cizgi => 0,
        MiniTur::Sutun => 1,
        MiniTur::KazancKayip => 2,
    }
}

fn mutlak(h: &Hal, a: Aralik) -> String {
    let ad = &h.sayfa().ad;
    let sayfa = if ad.chars().all(|c| c.is_alphanumeric() || c == '_') { ad.clone() } else { format!("'{}'", ad.replace('\'', "''")) };
    if a.tek_mi() {
        format!("{sayfa}!{}", a.bas.a1())
    } else {
        format!("{sayfa}!{}:{}", a.bas.a1(), a.son.a1())
    }
}

/// Pencere: imleç bir mini grafikteyse grubunu düzenler, değilse seçimden yenisini önerir.
pub fn ac(ui: &Uygulama, tur: i32) {
    let g = t(ui);
    let (duzen, grup, veri, konum) = hal(|h| {
        let m = harita(h.sayfa());
        if let Some(&(gi, _)) = m.get(&h.imlec) {
            return (true, Some(h.sayfa().mini[gi].clone()), String::new(), String::new());
        }
        let a = h.islem_araligi();
        // Konum: çok sütunluysa sağdaki sütun (satır başına), tek sütunsa alttaki satır.
        let k = if a.sutun_sayisi() > 1 || a.satir_sayisi() == 1 {
            Aralik::iki(Adres::yeni(a.bas.satir, a.son.sutun + 1), Adres::yeni(a.son.satir, a.son.sutun + 1))
        } else {
            Aralik::tek(Adres::yeni(a.son.satir + 1, a.bas.sutun))
        };
        let ks = if k.tek_mi() { k.bas.a1() } else { format!("{}:{}", k.bas.a1(), k.son.a1()) };
        let vs = if a.tek_mi() { a.bas.a1() } else { format!("{}:{}", a.bas.a1(), a.son.a1()) };
        (false, None, vs, ks)
    });
    let gr = grup.unwrap_or_default();
    g.set_mg_duzen(duzen);
    g.set_mg_tur(if duzen { tur_sira(gr.tur) } else { tur });
    g.set_mg_veri(veri.into());
    g.set_mg_konum(konum.into());
    g.set_mg_isaret(gr.isaretler);
    g.set_mg_yuksek(gr.yuksek);
    g.set_mg_dusuk(gr.dusuk);
    g.set_mg_ilk(gr.ilk);
    g.set_mg_son(gr.son);
    g.set_mg_negatif(if duzen { gr.negatif } else { true });
    g.set_mg_acik(true);
}

fn secenekleri_al(g: &crate::Tablo, m: &mut MiniGrup) {
    m.tur = match g.get_mg_tur() {
        1 => MiniTur::Sutun,
        2 => MiniTur::KazancKayip,
        _ => MiniTur::Cizgi,
    };
    m.isaretler = g.get_mg_isaret();
    m.yuksek = g.get_mg_yuksek();
    m.dusuk = g.get_mg_dusuk();
    m.ilk = g.get_mg_ilk();
    m.son = g.get_mg_son();
    m.negatif = g.get_mg_negatif();
    m.eksen = m.tur != MiniTur::Cizgi || m.eksen;
}

/// Veri aralığını konum hücrelerine böler.
pub fn bol(veri: Aralik, konum: Aralik) -> Result<Vec<(Adres, Aralik)>, &'static str> {
    if konum.satir_sayisi() > 1 && konum.sutun_sayisi() > 1 {
        return Err(tr("Konum tek satır ya da tek sütun olmalı."));
    }
    let hucreler: Vec<Adres> = konum.hucreler().collect();
    let n = hucreler.len() as u32;
    if n == 1 {
        if veri.satir_sayisi() > 1 && veri.sutun_sayisi() > 1 {
            return Err(tr("Tek hücreye tek satır ya da tek sütunluk veri verilmeli."));
        }
        return Ok(vec![(hucreler[0], veri)]);
    }
    if veri.satir_sayisi() == n {
        return Ok(hucreler.into_iter().enumerate().map(|(i, a)| (a, Aralik::iki(Adres::yeni(veri.bas.satir + i as u32, veri.bas.sutun), Adres::yeni(veri.bas.satir + i as u32, veri.son.sutun)))).collect());
    }
    if veri.sutun_sayisi() == n {
        return Ok(hucreler.into_iter().enumerate().map(|(i, a)| (a, Aralik::iki(Adres::yeni(veri.bas.satir, veri.bas.sutun + i as u32), Adres::yeni(veri.son.satir, veri.bas.sutun + i as u32)))).collect());
    }
    Err(tr("Konumdaki hücre sayısı verinin satır ya da sütun sayısına eşit olmalı."))
}

pub fn tamam(ui: &Uygulama) {
    let g = t(ui);
    let sonuc = hal(|h| -> Result<(), String> {
        let imlec = h.imlec;
        let m = harita(h.sayfa());
        if g.get_mg_duzen() {
            let Some(&(gi, _)) = m.get(&imlec) else { return Err(tr("Mini grafik bulunamadı.").into()) };
            h.geri_kaydet();
            let s = h.sayfa_mut();
            secenekleri_al(&g, &mut s.mini[gi]);
            s.mini[gi].ozgun = None;
            s.mini_degisti = true;
            return Ok(());
        }
        let coz = |m: &str| Aralik::coz(&m.trim().trim_start_matches('=').replace('$', "").to_uppercase());
        let veri = coz(&g.get_mg_veri()).ok_or(tr("Veri aralığı geçerli değil (ör. B2:F7)."))?;
        let konum = coz(&g.get_mg_konum()).ok_or(tr("Konum geçerli değil (ör. G2:G7)."))?;
        let parcalar = bol(veri, konum)?;
        h.geri_kaydet();
        let mut grup = MiniGrup::default();
        secenekleri_al(&g, &mut grup);
        for (a, v) in parcalar {
            let f = mutlak(h, v);
            grup.ogeler.push(MiniOge::yeni(a, &f));
        }
        let yeni: std::collections::HashSet<Adres> = grup.ogeler.iter().map(|o| o.konum).collect();
        let s = h.sayfa_mut();
        // Aynı hücrelerdeki eski mini grafikler kalkar.
        for gr in &mut s.mini {
            let once = gr.ogeler.len();
            gr.ogeler.retain(|o| !yeni.contains(&o.konum));
            if gr.ogeler.len() != once {
                gr.ozgun = None;
            }
        }
        s.mini.retain(|g| !g.ogeler.is_empty());
        s.mini.push(grup);
        s.mini_degisti = true;
        Ok(())
    });
    match sonuc {
        Ok(()) => {
            g.set_mg_acik(false);
            degisti(ui);
        }
        Err(e) => crate::bildir(ui, e),
    }
}

/// Seçimdeki (düzenlemede imleçteki grubun) mini grafikleri kaldırır.
pub fn kaldir(ui: &Uygulama) {
    let g = t(ui);
    let duzen = g.get_mg_duzen();
    let sayi = hal(|h| {
        let imlec = h.imlec;
        let sec = h.islem_araligi();
        let m = harita(h.sayfa());
        let hedef: Option<usize> = if duzen { m.get(&imlec).map(|x| x.0) } else { None };
        let var = h.sayfa().mini.iter().enumerate().any(|(gi, g)| Some(gi) == hedef || g.ogeler.iter().any(|o| sec.icinde(o.konum)));
        if !var {
            return 0;
        }
        h.geri_kaydet();
        let s = h.sayfa_mut();
        let mut n = 0;
        let mut gi = 0;
        s.mini.retain_mut(|g| {
            let once = g.ogeler.len();
            if Some(gi) == hedef {
                g.ogeler.clear();
            } else {
                g.ogeler.retain(|o| !sec.icinde(o.konum));
            }
            if g.ogeler.len() != once {
                g.ozgun = None;
            }
            n += once - g.ogeler.len();
            gi += 1;
            !g.ogeler.is_empty()
        });
        s.mini_degisti = true;
        n
    });
    g.set_mg_acik(false);
    if sayi == 0 {
        crate::bildir(ui, tr("Seçimde mini grafik yok."));
    } else {
        crate::bildir(ui, trf("{} mini grafik kaldırıldı.", &[&sayi]));
        degisti(ui);
    }
}

/// Sayfa adı değişince başvurular.
pub fn sayfa_adi_degisti(k: &mut Kitap, eski: &str, yeni: &str) {
    for s in &mut k.sayfalar {
        let mut degisti = false;
        for g in &mut s.mini {
            for o in &mut g.ogeler {
                if let Some(e) = &o.ifade {
                    let e2 = formul::sayfa_adi_degistir(e, eski, yeni);
                    let f = formul::yaz(&e2, false);
                    if f != o.formul {
                        o.formul = f;
                        o.ifade = Some(Rc::new(e2));
                        g.ozgun = None;
                        degisti = true;
                    }
                }
            }
        }
        s.mini_degisti |= degisti;
    }
}

#[cfg(test)]
mod testler {
    use super::*;

    #[test]
    fn bolme() {
        let a = |m: &str| Aralik::coz(m).unwrap();
        let p = bol(a("B2:F4"), a("G2:G4")).unwrap();
        assert_eq!(p.len(), 3);
        assert_eq!(p[1], (Adres::coz("G3").unwrap(), a("B3:F3")));
        let p = bol(a("B2:D6"), a("B7:D7")).unwrap();
        assert_eq!(p[2], (Adres::coz("D7").unwrap(), a("D2:D6")));
        assert!(bol(a("B2:D6"), a("G2:H3")).is_err());
        assert!(bol(a("B2:D6"), a("G2:G3")).is_err());
    }

    #[test]
    fn xml_gidis_donus() {
        let mut s = Sayfa::yeni("Veri");
        let mut g = MiniGrup { tur: MiniTur::Sutun, yuksek: true, ..MiniGrup::default() };
        g.ogeler.push(MiniOge::yeni(Adres::coz("G2").unwrap(), "Veri!B2:F2"));
        s.mini.push(g);
        let x = format!("<worksheet xmlns:x14=\"{X14}\" xmlns:xm=\"{XM}\"><extLst><ext uri=\"{{78C0D931-6437-407d-A8EE-F0AAD7539E65}}\"><x14:conditionalFormattings/></ext></extLst></worksheet>");
        let d = roxmltree::Document::parse(&x).unwrap();
        let el = d.root_element().first_element_child().unwrap();
        let yeni = extlst_xml(&s, Some((el, &x)));
        assert!(yeni.contains("conditionalFormattings") && yeni.contains("type=\"column\""));
        let sar = format!("<w xmlns:x14=\"{X14}\">{yeni}</w>");
        let d = roxmltree::Document::parse(&sar).unwrap();
        let ext = d.descendants().find(|n| n.attribute("uri") == Some(URI)).unwrap();
        let geri = oku(ext, &|n| n.attribute("rgb").and_then(|r| u32::from_str_radix(&r[2..], 16).ok()));
        assert_eq!(geri.len(), 1);
        assert_eq!(geri[0].tur, MiniTur::Sutun);
        assert!(geri[0].yuksek && !geri[0].dusuk);
        assert_eq!(geri[0].ogeler[0].formul, "Veri!B2:F2");
        assert_eq!(geri[0].renk, MiniGrup::default().renk);
    }

    #[test]
    fn degerler_ve_resim() {
        let mut k = Kitap::yeni();
        for (c, v) in [3.0, -1.0, 5.0].iter().enumerate() {
            k.sayfalar[0].icerik_koy(Adres::yeni(0, c as u32), Icerik::Sayi(*v));
        }
        let o = MiniOge::yeni(Adres::yeni(0, 4), "Sayfa1!A1:D1");
        let v = degerler(&k, 0, &o);
        assert_eq!(v, vec![Some(3.0), Some(-1.0), Some(5.0), None]);
        for tur in [MiniTur::Cizgi, MiniTur::Sutun, MiniTur::KazancKayip] {
            let g = MiniGrup { tur, isaretler: true, ..MiniGrup::default() };
            let t = ciz(&g, &v, 60, 20, 1.0);
            assert!(t.veri.chunks(4).any(|p| p[3] > 0), "{tur:?} boş");
        }
    }
}
