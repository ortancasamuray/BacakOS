//! Çizim sekmesi: kalem ve fosforlu kalem izleri (mürekkep).
//!
//! Her iz bir paragrafa bağlıdır; noktaları paragrafın üstüne ve metin
//! sütununun soluna göre EMU cinsindendir (Word'deki gibi, metin akınca iz
//! paragrafıyla birlikte kayar). DOCX'te Word'ün serbest çizim şekli olarak
//! (`wps:wsp` + `a:custGeom`, metnin önünde, sarmasız) yazılır; Yazıt kendi
//! yazdığı izi `descr` işaretinden tanıyıp yeniden düzenlenebilir okur.

use bacak_sdk::dil::tr;
use roxmltree::Node;

/// EMU / piksel (96 dpi, yakınlık 1).
pub const EMU: f32 = 9525.0;
/// Yazıt'ın izlerini tanıdığı işaret (docPr `descr`).
pub const ISARET: &str = "yazit-murekkep";
const WP_NS: &str = "http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing";
const A_NS: &str = "http://schemas.openxmlformats.org/drawingml/2006/main";
const WPS_NS: &str = "http://schemas.microsoft.com/office/word/2010/wordprocessingShape";
/// Fosforlu kalemin saydamlığı (DrawingML alpha, 100000 = opak).
const FOSFOR_ALFA: u32 = 45000;

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Cizgi {
    /// EMU; metin sütununun soluna ve paragrafın üstüne göre.
    pub noktalar: Vec<(i32, i32)>,
    /// 0xRRGGBB
    pub renk: u32,
    /// Çizgi kalınlığı, EMU.
    pub kalinlik: i32,
    pub fosforlu: bool,
}

impl Cizgi {
    /// Noktaları kaplayan dikdörtgen: (sol, üst, sağ, alt).
    pub fn sinir(&self) -> (i32, i32, i32, i32) {
        let mut s = (i32::MAX, i32::MAX, i32::MIN, i32::MIN);
        for &(x, y) in &self.noktalar {
            s = (s.0.min(x), s.1.min(y), s.2.max(x), s.3.max(y));
        }
        if self.noktalar.is_empty() { (0, 0, 0, 0) } else { s }
    }

    pub fn kaydir(&self, dx: i32, dy: i32) -> Cizgi {
        Cizgi { noktalar: self.noktalar.iter().map(|&(x, y)| (x + dx, y + dy)).collect(), ..self.clone() }
    }

    /// Word'e yazılacak `w:r` (metnin önünde, paragrafa bağlı şekil).
    pub fn xml(&self, sira: u32) -> String {
        let yari = self.kalinlik / 2;
        let (sol, ust, sag, alt) = self.sinir();
        let (x0, y0) = (sol - yari, ust - yari);
        let cx = (sag - sol + 2 * yari).max(1);
        let cy = (alt - ust + 2 * yari).max(1);
        let mut yol = String::new();
        for (k, &(x, y)) in self.noktalar.iter().enumerate() {
            let (px, py) = (x - x0, y - y0);
            let etiket = if k == 0 { "moveTo" } else { "lnTo" };
            yol.push_str(&format!(r#"<a:{etiket}><a:pt x="{px}" y="{py}"/></a:{etiket}>"#));
        }
        if self.noktalar.len() == 1 {
            // Tek nokta: Word'de görünsün diye sıfır uzunluklu çizgi.
            yol.push_str(&format!(r#"<a:lnTo><a:pt x="{}" y="{}"/></a:lnTo>"#, self.noktalar[0].0 - x0 + 1, self.noktalar[0].1 - y0));
        }
        let alfa = if self.fosforlu { format!(r#"<a:alpha val="{FOSFOR_ALFA}"/>"#) } else { String::new() };
        format!(
            concat!(
                r#"<w:r><w:drawing><wp:anchor xmlns:wp="{wp}" distT="0" distB="0" distL="0" distR="0" simplePos="0" relativeHeight="{yukseklik}" behindDoc="0" locked="0" layoutInCell="1" allowOverlap="1">"#,
                r#"<wp:simplePos x="0" y="0"/><wp:positionH relativeFrom="column"><wp:posOffset>{x0}</wp:posOffset></wp:positionH>"#,
                r#"<wp:positionV relativeFrom="paragraph"><wp:posOffset>{y0}</wp:posOffset></wp:positionV>"#,
                r#"<wp:extent cx="{cx}" cy="{cy}"/><wp:effectExtent l="0" t="0" r="0" b="0"/><wp:wrapNone/>"#,
                r#"<wp:docPr id="{sira}" name="Mürekkep {sira}" descr="{isaret}"/><wp:cNvGraphicFramePr/>"#,
                r#"<a:graphic xmlns:a="{a}"><a:graphicData uri="{wps}"><wps:wsp xmlns:wps="{wps}"><wps:cNvSpPr/><wps:spPr>"#,
                r#"<a:xfrm><a:off x="0" y="0"/><a:ext cx="{cx}" cy="{cy}"/></a:xfrm>"#,
                r#"<a:custGeom><a:avLst/><a:gdLst/><a:ahLst/><a:cxnLst/><a:rect l="0" t="0" r="r" b="b"/><a:pathLst><a:path w="{cx}" h="{cy}" fill="none">{yol}</a:path></a:pathLst></a:custGeom>"#,
                r#"<a:noFill/><a:ln w="{kalinlik}" cap="rnd"><a:solidFill><a:srgbClr val="{renk:06X}">{alfa}</a:srgbClr></a:solidFill><a:round/></a:ln>"#,
                r#"</wps:spPr><wps:bodyPr/></wps:wsp></a:graphicData></a:graphic></wp:anchor></w:drawing></w:r>"#,
            ),
            wp = WP_NS,
            a = A_NS,
            wps = WPS_NS,
            yukseklik = 251_660_000u32.wrapping_add(sira % 1_000_000),
            isaret = ISARET,
            kalinlik = self.kalinlik.max(1),
            renk = self.renk & 0xFF_FFFF,
            x0 = x0,
            y0 = y0,
            cx = cx,
            cy = cy,
            sira = sira,
            yol = yol,
            alfa = alfa,
        )
    }
}

fn ns<'a>(n: &Node<'a, '_>, uri: &str, ad: &str) -> bool {
    n.is_element() && n.tag_name().namespace() == Some(uri) && n.tag_name().name() == ad
}

fn ilk<'a, 'i>(n: Node<'a, 'i>, uri: &str, ad: &str) -> Option<Node<'a, 'i>> {
    n.descendants().find(|c| ns(c, uri, ad))
}

/// `w:drawing` Yazıt'ın yazdığı bir izse onu okur.
pub fn oku(cizim: Node) -> Option<Cizgi> {
    let capa = cizim.children().find(|c| ns(c, WP_NS, "anchor"))?;
    let doc = capa.children().find(|c| ns(c, WP_NS, "docPr"))?;
    if doc.attribute("descr") != Some(ISARET) {
        return None;
    }
    let konum = |ad: &str| -> Option<i32> {
        let k = capa.children().find(|c| ns(c, WP_NS, ad))?;
        k.children().find(|c| ns(c, WP_NS, "posOffset"))?.text()?.trim().parse().ok()
    };
    let (x0, y0) = (konum("positionH")?, konum("positionV")?);
    let yol = ilk(capa, A_NS, "path")?;
    let mut noktalar: Vec<(i32, i32)> = yol
        .descendants()
        .filter(|c| ns(c, A_NS, "pt"))
        .filter_map(|p| Some((p.attribute("x")?.parse::<i32>().ok()? + x0, p.attribute("y")?.parse::<i32>().ok()? + y0)))
        .collect();
    if noktalar.len() == 2 && (noktalar[1].0 - noktalar[0].0).abs() <= 1 && noktalar[1].1 == noktalar[0].1 {
        noktalar.pop();
    }
    if noktalar.is_empty() {
        return None;
    }
    let ln = ilk(capa, A_NS, "ln")?;
    let kalinlik = ln.attribute("w").and_then(|v| v.parse().ok()).unwrap_or(19050);
    let renk_ogesi = ilk(ln, A_NS, "srgbClr");
    let renk = renk_ogesi.and_then(|r| u32::from_str_radix(r.attribute("val")?, 16).ok()).unwrap_or(0);
    let fosforlu = renk_ogesi.is_some_and(|r| r.children().any(|c| ns(&c, A_NS, "alpha")));
    Some(Cizgi { noktalar, renk, kalinlik, fosforlu })
}

/// Ekranda çizilecek SVG yolu: noktaların orta noktalarından geçen
/// ikinci derece eğriler (titrek el çizgisi yumuşar).
pub fn svg_yolu(n: &[(f32, f32)]) -> String {
    use std::fmt::Write;
    let mut s = String::with_capacity(n.len() * 24);
    match n {
        [] => {}
        [a] => {
            let _ = write!(s, "M {:.1} {:.1} L {:.1} {:.1}", a.0, a.1, a.0 + 0.1, a.1);
        }
        [a, b] => {
            let _ = write!(s, "M {:.1} {:.1} L {:.1} {:.1}", a.0, a.1, b.0, b.1);
        }
        _ => {
            let _ = write!(s, "M {:.1} {:.1}", n[0].0, n[0].1);
            for w in n.windows(2).skip(1) {
                let (p, q) = (w[0], w[1]);
                let _ = write!(s, " Q {:.1} {:.1} {:.1} {:.1}", p.0, p.1, (p.0 + q.0) / 2.0, (p.1 + q.1) / 2.0);
            }
            let son = n[n.len() - 1];
            let _ = write!(s, " L {:.1} {:.1}", son.0, son.1);
        }
    }
    s
}

/// Noktanın kırık çizgiye uzaklığı `r`'den az mı (silgi).
pub fn yakin(n: &[(f32, f32)], p: (f32, f32), r: f32) -> bool {
    let r2 = r * r;
    let uzak2 = |a: (f32, f32), b: (f32, f32)| {
        let (dx, dy) = (b.0 - a.0, b.1 - a.1);
        let l = dx * dx + dy * dy;
        let t = if l == 0.0 { 0.0 } else { (((p.0 - a.0) * dx + (p.1 - a.1) * dy) / l).clamp(0.0, 1.0) };
        let (x, y) = (a.0 + t * dx - p.0, a.1 + t * dy - p.1);
        x * x + y * y
    };
    match n {
        [] => false,
        [a] => uzak2(*a, *a) <= r2,
        _ => n.windows(2).any(|w| uzak2(w[0], w[1]) <= r2),
    }
}

// ---------------------------------------------------------------- arayüz

use crate::{degisik_yap, durum, CizgiVeri, Uygulama};
use slint::{ComponentHandle, Model, SharedString, VecModel};
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Duration;

/// Şeritteki renkler (app.slint `cizim-renkleri` ile aynı sıra).
const RENKLER: [u32; 6] = [0x1F1F1F, 0xD32F2F, 0x1565C0, 0x2E7D32, 0xFFD600, 0x7B1FA2];
/// İnce/orta/kalın, yakınlık 1'de piksel.
const KALEM_KALINLIK: [f32; 3] = [2.0, 3.5, 6.0];
const FOSFOR_KALINLIK: [f32; 3] = [10.0, 16.0, 24.0];

#[derive(Default)]
struct Canli {
    /// Sayfa koordinatında noktalar (piksel, şimdiki yakınlıkta).
    noktalar: Vec<(f32, f32)>,
    renk: u32,
    kalinlik: f32,
    fosforlu: bool,
    silgi: bool,
    /// Silgi bu harekette bir şey sildi.
    sildi: bool,
}

thread_local! {
    static UI: RefCell<Option<slint::Weak<Uygulama>>> = const { RefCell::new(None) };
    static CANLI: RefCell<Option<Canli>> = const { RefCell::new(None) };
    static BEKLIYOR: Cell<bool> = const { Cell::new(false) };
    static MODEL: RefCell<Option<Rc<VecModel<CizgiVeri>>>> = const { RefCell::new(None) };
}

fn renk(rgb: u32, fosforlu: bool) -> slint::Color {
    let a = if fosforlu { 115 } else { 255 };
    slint::Color::from_argb_u8(a, (rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8)
}

/// Piksel noktalarından ekran öğesi (kutusu noktalar + kalınlık kadar).
fn veri(n: &[(f32, f32)], rgb: u32, kalinlik: f32, fosforlu: bool) -> CizgiVeri {
    let pay = kalinlik / 2.0 + 2.0;
    let (mut x0, mut y0, mut x1, mut y1) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
    for &(x, y) in n {
        (x0, y0, x1, y1) = (x0.min(x), y0.min(y), x1.max(x), y1.max(y));
    }
    let (ox, oy) = (x0 - pay, y0 - pay);
    let yerel: Vec<(f32, f32)> = n.iter().map(|&(x, y)| (x - ox, y - oy)).collect();
    CizgiVeri {
        x: ox,
        y: oy,
        en: (x1 - x0 + 2.0 * pay).max(1.0),
        boy: (y1 - y0 + 2.0 * pay).max(1.0),
        komut: SharedString::from(svg_yolu(&yerel)),
        renk: renk(rgb, fosforlu),
        kalinlik,
    }
}

/// Paragrafın izinin sayfadaki piksel noktaları.
fn piksel(c: &Cizgi, satir_y: f32, olcek: f32) -> Vec<(f32, f32)> {
    let x0 = crate::tasarim::sol_kenar() * olcek;
    c.noktalar.iter().map(|&(x, y)| (x0 + x as f32 / EMU * olcek, satir_y + y as f32 / EMU * olcek)).collect()
}

pub fn kur(ui: &Uygulama) {
    UI.with(|u| *u.borrow_mut() = Some(ui.as_weak()));
    let model = Rc::new(VecModel::default());
    ui.set_cizgiler(model.clone().into());
    MODEL.with(|m| *m.borrow_mut() = Some(model));
    ui.on_cizim_bas({
        let z = ui.as_weak();
        move |x, y| {
            if let Some(ui) = z.upgrade() {
                bas(&ui, x, y);
            }
        }
    });
    ui.on_cizim_surukle({
        let z = ui.as_weak();
        move |x, y| {
            if let Some(ui) = z.upgrade() {
                surukle(&ui, x, y);
            }
        }
    });
    ui.on_cizim_bitir({
        let z = ui.as_weak();
        move || {
            if let Some(ui) = z.upgrade() {
                bitir(&ui);
            }
        }
    });
    ui.on_cizim_temizle({
        let z = ui.as_weak();
        move || {
            if let Some(ui) = z.upgrade() {
                temizle(&ui);
            }
        }
    });
}

/// Satırların yeri, yakınlık ya da izler değişti: ekrandaki izler bir sonraki
/// olay döngüsünde yeniden kurulur (art arda gelen istekler birleşir).
pub fn yenile_iste() {
    if BEKLIYOR.with(|b| b.replace(true)) {
        return;
    }
    slint::Timer::single_shot(Duration::ZERO, || {
        BEKLIYOR.with(|b| b.set(false));
        yenile();
    });
}

fn yenile() {
    crate::liste::etiketleri_yenile();
    crate::kenarlik::yenile();
    let Some(ui) = UI.with(|u| u.borrow().as_ref().and_then(|z| z.upgrade())) else { return };
    crate::tasarim::numaralari_yenile(&ui);
    let olcek = ui.get_olcek();
    let (liste, alt) = durum(|d| {
        let mut liste = Vec::new();
        let mut alt: f32 = 0.0;
        for (p, &(sy, _)) in d.paragraflar.iter().zip(d.yerler.iter()) {
            for c in &p.murekkep {
                let n = piksel(c, sy, olcek);
                let k = c.kalinlik as f32 / EMU * olcek;
                let v = veri(&n, c.renk, k, c.fosforlu);
                alt = alt.max(v.y + v.boy);
                liste.push(v);
            }
        }
        (liste, alt)
    });
    ui.set_cizim_alt(alt);
    MODEL.with(|m| {
        if let Some(m) = m.borrow().as_ref() {
            // Aynıysa dokunma (satır yeri her değiştiğinde çağrılır).
            let ayni = m.row_count() == liste.len() && liste.iter().enumerate().all(|(i, v)| m.row_data(i).as_ref() == Some(v));
            if !ayni {
                m.set_vec(liste);
            }
        }
    });
}

fn bas(ui: &Uygulama, x: f32, y: f32) {
    let arac = ui.get_cizim_araci();
    let olcek = ui.get_olcek();
    let fosforlu = arac == 2;
    let (ri, ki) = if fosforlu {
        (ui.get_fosfor_renk(), ui.get_fosfor_kalinlik())
    } else {
        (ui.get_kalem_renk(), ui.get_kalem_kalinlik())
    };
    let tablo = if fosforlu { FOSFOR_KALINLIK } else { KALEM_KALINLIK };
    let c = Canli {
        noktalar: vec![(x, y)],
        renk: RENKLER[ri.clamp(0, 5) as usize],
        kalinlik: tablo[ki.clamp(0, 2) as usize] * olcek,
        fosforlu,
        silgi: arac == 3,
        sildi: false,
    };
    let silgi = c.silgi;
    CANLI.with(|k| *k.borrow_mut() = Some(c));
    if silgi {
        sil(ui, x, y);
    } else {
        canli_goster(ui);
    }
}

fn surukle(ui: &Uygulama, x: f32, y: f32) {
    let silgi = CANLI.with(|k| {
        let mut k = k.borrow_mut();
        let c = k.as_mut()?;
        if let Some(&(px, py)) = c.noktalar.last() {
            // El titremesiyle gelen çok yakın noktalar atlanır.
            if (px - x).hypot(py - y) < 1.5 {
                return None;
            }
        }
        c.noktalar.push((x, y));
        Some(c.silgi)
    });
    match silgi {
        Some(true) => sil(ui, x, y),
        Some(false) => canli_goster(ui),
        None => {}
    }
}

fn canli_goster(ui: &Uygulama) {
    let v = CANLI.with(|k| k.borrow().as_ref().map(|c| veri(&c.noktalar, c.renk, c.kalinlik, c.fosforlu)));
    if let Some(v) = v {
        ui.set_canli(v);
        ui.set_canli_var(true);
    }
}

/// Silgi: dokunulan izler silinir.
fn sil(ui: &Uygulama, x: f32, y: f32) {
    let olcek = ui.get_olcek();
    let yaricap = 10.0 * olcek.max(0.5);
    let sildi = durum(|d| {
        let mut sildi = false;
        let yerler = d.yerler.clone();
        for (p, &(sy, _)) in d.paragraflar.iter_mut().zip(yerler.iter()) {
            let once = p.murekkep.len();
            p.murekkep.retain(|c| !yakin(&piksel(c, sy, olcek), (x, y), yaricap + c.kalinlik as f32 / EMU * olcek / 2.0));
            sildi |= p.murekkep.len() != once;
        }
        sildi
    });
    if sildi {
        CANLI.with(|k| {
            if let Some(c) = k.borrow_mut().as_mut() {
                c.sildi = true;
            }
        });
        yenile_iste();
    }
}

fn bitir(ui: &Uygulama) {
    let Some(c) = CANLI.with(|k| k.borrow_mut().take()) else { return };
    ui.set_canli_var(false);
    if c.silgi {
        if c.sildi {
            degisik_yap(ui, true);
        }
        return;
    }
    let olcek = ui.get_olcek();
    let ust = c.noktalar.iter().map(|p| p.1).fold(f32::MAX, f32::min);
    // İz, üst ucunun bulunduğu paragrafa bağlanır; o düzenlenebilir değilse
    // (korumalı ya da blok) en yakın düz paragrafa.
    let yer = durum(|d| {
        let n = d.paragraflar.len().min(d.yerler.len());
        if n == 0 {
            return None;
        }
        let k = (0..n).rev().find(|&i| d.yerler[i].0 <= ust).unwrap_or(0);
        let duz = |i: &usize| d.paragraflar[*i].duz_mu();
        let i = (0..=k).rev().find(duz).or_else(|| (k + 1..n).find(duz))?;
        Some((i, d.yerler[i].0))
    });
    let Some((i, sy)) = yer else {
        crate::bildir(ui, tr("Çizim için düzenlenebilir bir paragraf yok."));
        yenile_iste();
        return;
    };
    let x0 = crate::tasarim::sol_kenar() * olcek;
    let noktalar = c
        .noktalar
        .iter()
        .map(|&(x, y)| (((x - x0) / olcek * EMU).round() as i32, ((y - sy) / olcek * EMU).round() as i32))
        .collect();
    let iz = Cizgi { noktalar, renk: c.renk, kalinlik: (c.kalinlik / olcek * EMU).round() as i32, fosforlu: c.fosforlu };
    durum(|d| d.paragraflar[i].murekkep.push(Rc::new(iz)));
    yenile_iste();
    degisik_yap(ui, true);
}

/// Bütün izleri siler.
fn temizle(ui: &Uygulama) {
    let vardi = durum(|d| {
        let vardi = d.paragraflar.iter().any(|p| !p.murekkep.is_empty());
        d.paragraflar.iter_mut().for_each(|p| p.murekkep.clear());
        vardi
    });
    if vardi {
        yenile_iste();
        degisik_yap(ui, true);
    } else {
        crate::bildir(ui, tr("Belgede çizim yok."));
    }
}

/// Paragraflar birleşirken alttakinin izleri üsttekinin konumuna taşınır.
pub fn kaydir_liste(liste: &[Rc<Cizgi>], dy_px: f32, olcek: f32) -> Vec<Rc<Cizgi>> {
    let dy = (dy_px / olcek.max(0.01) * EMU).round() as i32;
    liste.iter().map(|c| Rc::new(c.kaydir(0, dy))).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn docx_gidis_donus() {
        let c = Cizgi { noktalar: vec![(-9525, 100), (50000, 80000), (120000, 20000)], renk: 0xC00000, kalinlik: 28575, fosforlu: true };
        let xml = format!(r#"<w:r xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">{}</w:r>"#, &c.xml(7)[5..c.xml(7).len() - 6]);
        let belge = roxmltree::Document::parse(&xml).unwrap();
        let cizim = belge.root_element().children().find(|n| n.tag_name().name() == "drawing").unwrap();
        assert_eq!(oku(cizim), Some(c.clone()));
        let tek = Cizgi { noktalar: vec![(10, 10)], fosforlu: false, ..c };
        let xml = format!(r#"<w:r xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">{}</w:r>"#, &tek.xml(1)[5..tek.xml(1).len() - 6]);
        let belge = roxmltree::Document::parse(&xml).unwrap();
        let cizim = belge.root_element().children().find(|n| n.tag_name().name() == "drawing").unwrap();
        assert_eq!(oku(cizim), Some(tek));
    }

    #[test]
    fn silgi_isabeti() {
        let n = [(0.0, 0.0), (100.0, 0.0)];
        assert!(yakin(&n, (50.0, 5.0), 8.0));
        assert!(!yakin(&n, (50.0, 20.0), 8.0));
        assert!(yakin(&[(3.0, 3.0)], (5.0, 5.0), 4.0));
    }

    #[test]
    fn yol_yumusak() {
        assert_eq!(svg_yolu(&[(0.0, 0.0), (10.0, 0.0), (20.0, 10.0)]), "M 0.0 0.0 Q 10.0 0.0 15.0 5.0 L 20.0 10.0");
    }
}
