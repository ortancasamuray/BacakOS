//! Paragraf metninin kendi yerleşimi ve çizimi.
//!
//! Slint'in TextInput'u tek biçimlidir; kelime düzeyinde biçim için paragrafı
//! kendimiz dizeriz: parley satırlara böler (biçim dilimleriyle), swash glifleri
//! çizer, sonuç Slint'e resim olarak gider. İmleç ve seçim kutuları da aynı
//! dizimden hesaplanır; böylece ekranda görünenle tıklanan yer birebir eşleşir.
//!
//! Koordinatlar: dizim fiziksel pikselle kurulur (yakınlık × ekran ölçeği);
//! dışarıya verilen konumlar mantıksal piksel (Slint `px`).

use std::cell::RefCell;
use std::collections::HashMap;

use parley::{
    Affinity, Alignment, AlignmentOptions, Cursor, FontContext, FontFamily, FontStyle, FontWeight, Layout,
    LayoutContext, LineHeight, PositionedLayoutItem, Selection, StyleProperty,
};
use swash::scale::image::Content;
use swash::scale::{Render, ScaleContext, Source, StrikeWith};
use swash::zeno::{Angle, Format, Transform, Vector};

use crate::belge::{Dikey, DurakTuru, Hiza, Paragraf, Stil, VURGULAR};

/// Glif ve süs rengi; `vurgu` saydam değilse arkası boyanır.
#[derive(Clone, Copy, PartialEq, Default, Debug)]
pub struct Firca {
    pub renk: [u8; 4],
    pub vurgu: [u8; 4],
}

/// Paragrafın çizim için gereken görünüşü (stilden gelen).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Gorunus {
    /// Mantıksal piksel, yakınlık 1'de.
    pub boy: f32,
    pub renk: u32,
}

/// Stilin yazı boyu (mantıksal piksel, yakınlık 1).
pub fn stil_boyu(stil: Stil) -> f32 {
    match stil {
        Stil::Baslik1 => 26.0,
        Stil::Baslik2 => 21.0,
        Stil::Baslik3 => 18.0,
        _ => 15.0,
    }
}

/// Satır yüksekliği yazı boyunun katı.
const SATIR: f32 = 1.25;

/// DOCX yazı tipi adı → sistemde bulunabilecek eşdeğerleri (ölçü uyumlu).
fn aile(ad: Option<&str>) -> String {
    let es = |ad: &str| -> &'static str {
        match ad.to_lowercase().as_str() {
            "calibri" => "Carlito",
            "cambria" => "Caladea",
            "arial" | "helvetica" => "Liberation Sans",
            "times new roman" | "times" => "Liberation Serif",
            "courier new" | "courier" => "Liberation Mono",
            _ => "",
        }
    };
    match ad {
        Some(ad) if !ad.is_empty() => {
            let ad = ad.replace('"', "");
            let e = es(&ad);
            if e.is_empty() {
                format!("\"{ad}\", sans-serif")
            } else {
                format!("\"{ad}\", \"{e}\", sans-serif")
            }
        }
        _ => "sans-serif".into(),
    }
}

fn rgba(rgb: u32) -> [u8; 4] {
    [(rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8, 255]
}

thread_local! {
    static KOYU: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// "Koyu belge": yazı renklerinin açıklığı ters çevrilir (ton korunur),
/// vurgu renkleri koyulaşır. Dosyadaki renkler değişmez.
pub fn koyu_ayarla(koyu: bool) {
    KOYU.with(|k| k.set(koyu));
}

pub fn koyu_mu() -> bool {
    KOYU.with(|k| k.get())
}

fn hsl(rgb: u32) -> (f32, f32, f32) {
    let [r, g, b, _] = rgba(rgb).map(|c| c as f32 / 255.0);
    let (en, ek) = (r.max(g).max(b), r.min(g).min(b));
    let l = (en + ek) / 2.0;
    if en == ek {
        return (0.0, 0.0, l);
    }
    let d = en - ek;
    let s = if l > 0.5 { d / (2.0 - en - ek) } else { d / (en + ek) };
    let h = if en == r {
        (g - b) / d + if g < b { 6.0 } else { 0.0 }
    } else if en == g {
        (b - r) / d + 2.0
    } else {
        (r - g) / d + 4.0
    };
    (h / 6.0, s, l)
}

fn hsl_rgb(h: f32, s: f32, l: f32) -> u32 {
    let ton = |p: f32, q: f32, mut t: f32| {
        t = t.rem_euclid(1.0);
        if t < 1.0 / 6.0 {
            p + (q - p) * 6.0 * t
        } else if t < 0.5 {
            q
        } else if t < 2.0 / 3.0 {
            p + (q - p) * (2.0 / 3.0 - t) * 6.0
        } else {
            p
        }
    };
    let (r, g, b) = if s == 0.0 {
        (l, l, l)
    } else {
        let q = if l < 0.5 { l * (1.0 + s) } else { l + s - l * s };
        let p = 2.0 * l - q;
        (ton(p, q, h + 1.0 / 3.0), ton(p, q, h), ton(p, q, h - 1.0 / 3.0))
    };
    let c = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u32;
    (c(r) << 16) | (c(g) << 8) | c(b)
}

/// Yazı rengi: koyu belgede açıklık ters (koyu gri yazı açık gri olur).
fn yazi_rengi(rgb: u32) -> [u8; 4] {
    if !koyu_mu() {
        return rgba(rgb);
    }
    let (h, s, l) = hsl(rgb);
    rgba(hsl_rgb(h, s, (1.0 - l).max(0.45)))
}

/// Vurgu (arka) rengi: koyu belgede koyulaşır, açık yazı okunur kalır.
/// Zemin rengi (koyu belgede koyulaştırılmış), önceden çarpılmamış RGBA.
/// Yorumlu metnin zemini.
pub const YORUM_ZEMINI: u32 = 0xFFF1B8;

/// İzlenen değişiklikte yazarın rengi (ad özetinden, okunaklı koyu tonlar).
pub fn yazar_rengi(yazar: &str) -> u32 {
    const RENKLER: [u32; 8] = [0xC0392B, 0x1F6FB2, 0x2E7D32, 0x8E44AD, 0xB9770E, 0x00838F, 0xAD1457, 0x5D4037];
    let h = yazar.bytes().fold(5381u32, |h, b| h.wrapping_mul(33) ^ b as u32);
    RENKLER[h as usize % RENKLER.len()]
}

pub fn zemin_rgba(rgb: u32) -> [u8; 4] {
    zemin_rengi(rgb)
}

fn zemin_rengi(rgb: u32) -> [u8; 4] {
    if !koyu_mu() {
        return rgba(rgb);
    }
    let (h, s, l) = hsl(rgb);
    rgba(hsl_rgb(h, s, l.min(0.32)))
}

/// (yazı tipi verisi, dizin, glif, boy, alt piksel, kalınlaştırma, eğiklik).
type GlifAnahtari = (u64, u32, u32, u32, u8, bool, bool);

struct Araclar {
    font: FontContext,
    dizim: LayoutContext<Firca>,
    olcek: ScaleContext,
    glifler: HashMap<GlifAnahtari, Option<swash::scale::image::Image>>,
}

thread_local! {
    static ARACLAR: RefCell<Option<Araclar>> = const { RefCell::new(None) };
}

fn araclar<R>(f: impl FnOnce(&mut Araclar) -> R) -> R {
    ARACLAR.with(|a| {
        let mut a = a.borrow_mut();
        let a = a.get_or_insert_with(|| Araclar {
            font: FontContext::new(),
            dizim: LayoutContext::new(),
            olcek: ScaleContext::new(),
            glifler: HashMap::new(),
        });
        if a.glifler.len() > 20_000 {
            a.glifler.clear();
        }
        f(a)
    })
}

/// Dizilmiş paragraf.
pub struct Dizim {
    layout: Layout<Firca>,
    /// Fiziksel piksel / mantıksal piksel.
    ekran: f32,
    /// Mantıksal piksel.
    pub en: f32,
    pub boy: f32,
    bos: bool,
    /// Metnin bayt uzunluğu.
    uzunluk: usize,
    /// Yazım hatalı kelimeler (bayt aralıkları): altı kırmızı dalgalı.
    pub dalgalar: Vec<std::ops::Range<usize>>,
    /// Biçimlendirme işaretleri açıkken boşluk, sekme ve satır sonları.
    isaretler: Vec<(usize, char)>,
    /// Boş paragrafta ¶ çizilecek (izlenen ya da işaretler açık).
    isaretli_bos: bool,
    /// Hecelemede konan yumuşak tirelerin özgün bayt konumları
    /// ([`crate::heceleme::ice`]); boşsa dizim metni paragraf metnidir.
    tireler: Vec<usize>,
    /// Satır içi resimler: dizim metnindeki yeri ve resim.
    resimler: Vec<(usize, std::rc::Rc<crate::belge::Resim>)>,
}

static ISARETLER: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Biçimlendirme işaretleri (¶, ·, →) gösterilsin mi.
pub fn isaretler_acik() -> bool {
    ISARETLER.load(std::sync::atomic::Ordering::Relaxed)
}

pub fn isaretler_ayarla(acik: bool) {
    ISARETLER.store(acik, std::sync::atomic::Ordering::Relaxed);
}

const ISARET_RENGI: u32 = 0x5b8bd6;

/// Paragrafı `en` (mantıksal piksel) genişliğe dizer. `yakinlik` sayfa
/// yakınlaştırması, `ekran` pencerenin ölçek katsayısı.
pub fn diz(p: &Paragraf, g: Gorunus, en: f32, yakinlik: f32, ekran: f32) -> Dizim {
    let olcek = yakinlik * ekran;
    // Boş paragrafta da bir satır olsun (imleç yüksekliği): görünmez boşluk.
    let bos = p.metin.is_empty();
    // Heceleme: kelimelere yumuşak tire (yalnız dizimde; konumlar eşlenir).
    let (tireli, tireler) = if !bos && p.tur == crate::belge::Tur::Duz && crate::heceleme::acik() {
        crate::heceleme::tirele(&p.metin)
    } else {
        (String::new(), Vec::new())
    };
    let ic = |b: usize| crate::heceleme::ice(&tireler, b);
    // İzlenen paragraf sonu: sonda yazarın renginde ¶.
    let mut metin = String::from(if bos { "\u{200b}" } else if tireler.is_empty() { &p.metin } else { &tireli });
    let goster = isaretler_acik() && p.tur != crate::belge::Tur::Blok;
    let pilcrow = p.isaret.as_ref().map(|iz| Some(iz.clone())).or(goster.then_some(None)).map(|iz| {
        let bas = metin.len();
        metin.push('¶');
        (bas..metin.len(), iz)
    });
    // Sekme glifi yok: aynı uzunlukta boşluk yazılır, harf aralığıyla
    // sonraki sekme durağına uzatılır (bayt konumları değişmez).
    let sekmeler: Vec<usize> = p.metin.match_indices('\t').map(|(i, _)| ic(i)).collect();
    if !sekmeler.is_empty() {
        metin = metin.replace('\t', " ");
    }
    // Satır içi resim: yerinde aynı uzunlukta (3 bayt), bölünmez boşluk.
    let resimler: Vec<_> = p
        .araliklar()
        .filter_map(|(r, b)| match b.alan.as_deref().map(|a| &a.tur) {
            Some(crate::belge::AlanTuru::Resim(x)) if p.metin[r.clone()].starts_with(crate::belge::RESIM_KARAKTERI) => Some((ic(r.start), x.clone())),
            _ => None,
        })
        .collect();
    for (i, _) in &resimler {
        metin.replace_range(*i..*i + 3, "\u{2007}");
    }
    // Resim satıra sığacak kadar küçültülür (mantıksal piksel, yakınlık 1).
    let resim_boyutu = |r: &crate::belge::Resim| r.sigdir(en / yakinlik);
    let pilcrow_var = pilcrow.is_some();
    let metin: &str = &metin;
    // Hecelenen paragrafta satır sonundaki tireye yer kalır.
    let tire_payi = if tireler.is_empty() { 0.0 } else { 0.4 * g.boy * olcek };
    let fiz_en = (en * ekran - tire_payi).max(1.0);
    let katsayi = crate::belge::Satir::katsayi(p.aralik.satir, SATIR, g.boy);
    let yap = |ekler: &[(usize, usize, f32)]| araclar(|a| {
        let mut b = a.dizim.ranged_builder(&mut a.font, metin, olcek, true);
        let ilk = p.dilimler.first().map(|d| d.bicim.clone()).unwrap_or_default();
        b.push_default(StyleProperty::FontSize(g.boy));
        b.push_default(StyleProperty::LineHeight(LineHeight::FontSizeRelative(katsayi)));
        b.push_default(StyleProperty::Brush(Firca { renk: yazi_rengi(g.renk), vurgu: [0; 4] }));
        b.push_default(FontFamily::Source(aile(ilk.yazi_tipi.as_deref()).into()));
        let araliklar: Vec<_> = if bos {
            vec![(0..metin.len(), ilk)]
        } else {
            p.araliklar().map(|(r, b)| (ic(r.start)..ic(r.end), b.clone())).collect()
        };
        for (r, bc) in araliklar {
            if r.is_empty() {
                continue;
            }
            let mut boy = bc.punto.map_or(g.boy, |v| v as f32 * 2.0 / 3.0);
            if bc.dikey != Dikey::Normal {
                boy *= 0.65;
                b.push(
                    StyleProperty::VerticalAlign(if bc.dikey == Dikey::Ust {
                        parley::VerticalAlign::SUPER
                    } else {
                        parley::VerticalAlign::SUB
                    }),
                    r.clone(),
                );
            }
            // Satır resme göre yükselir.
            if let Some((_, x)) = resimler.iter().find(|(i, _)| *i == r.start) {
                boy = boy.max(resim_boyutu(x).1 / katsayi * 1.12);
            }
            b.push(StyleProperty::FontSize(boy), r.clone());
            b.push(FontFamily::Source(aile(bc.yazi_tipi.as_deref()).into()), r.clone());
            if bc.kalin_mi(p.stil) {
                b.push(StyleProperty::FontWeight(FontWeight::BOLD), r.clone());
            }
            if bc.italik_mi(p.stil) {
                b.push(StyleProperty::FontStyle(FontStyle::Italic), r.clone());
            }
            // Köprü: rengi yoksa mavi ve altı çizili.
            let kopru = bc.kopru.is_some() && bc.renk.is_none();
            // İzlenen değişiklik: yazarın renginde, eklenen altı, silinen üstü çizili.
            let iz = bc.iz.as_ref();
            let iz_rengi = iz.map(|i| yazar_rengi(&i.yazar));
            if bc.alti || kopru || iz.is_some_and(|i| i.tur == crate::belge::IzTuru::Ekleme) {
                b.push(StyleProperty::Underline(true), r.clone());
            }
            if bc.ustu || iz.is_some_and(|i| i.tur == crate::belge::IzTuru::Silme) {
                b.push(StyleProperty::Strikethrough(true), r.clone());
            }
            let mut vurgu = bc.vurgu.and_then(|v| VURGULAR.get(v as usize)).map_or([0; 4], |(_, rgb, _)| zemin_rengi(*rgb));
            if vurgu[3] == 0 && bc.yorum.is_some() {
                vurgu = zemin_rengi(YORUM_ZEMINI);
            }
            let renk = yazi_rengi(iz_rengi.or(bc.renk).or(kopru.then_some(0x0563C1)).unwrap_or(g.renk));
            if vurgu[3] != 0 || bc.renk.is_some() || kopru || iz.is_some() {
                b.push(StyleProperty::Brush(Firca { renk, vurgu }), r.clone());
            }
            if bc.bicim_izi.is_some() && iz.is_none() {
                // Biçimi değişen metin: yazarın renginde, altı çizili.
                let renk = bc.bicim_izi.as_ref().map(|i| yazar_rengi(&i.yazar)).unwrap_or(g.renk);
                b.push(StyleProperty::Underline(true), r.clone());
                b.push(StyleProperty::UnderlineBrush(Some(Firca { renk: yazi_rengi(renk), vurgu: [0; 4] })), r.clone());
            }
        }
        if let Some((r, iz)) = &pilcrow {
            let r = r.clone();
            let renk = yazi_rengi(iz.as_ref().map_or(ISARET_RENGI, |iz| yazar_rengi(&iz.yazar)));
            b.push(StyleProperty::Brush(Firca { renk, vurgu: [0; 4] }), r.clone());
            b.push(StyleProperty::FontWeight(FontWeight::NORMAL), r.clone());
            b.push(StyleProperty::FontStyle(FontStyle::Normal), r.clone());
            b.push(StyleProperty::Underline(false), r.clone());
            if iz.as_ref().is_some_and(|iz| iz.tur == crate::belge::IzTuru::Silme) {
                b.push(StyleProperty::Strikethrough(true), r);
            }
        }
        for &(i, n, w) in ekler {
            b.push(StyleProperty::LetterSpacing(w), i..i + n);
        }
        b.build(metin)
    });
    // İlk satır ya da asılı girinti (dar hücrede yazıya yer kalsın).
    let girinti = p.satir_girintisi() as f32 / crate::belge::TWIP * olcek;
    let bol = |layout: &mut Layout<Firca>| {
        if girinti != 0.0 {
            layout.set_text_indent(girinti.abs().min(fiz_en * 0.7), parley::IndentOptions { hanging: girinti < 0.0, ..Default::default() });
        }
        layout.break_all_lines(Some(fiz_en));
    };
    let kutu = |layout: &Layout<Firca>, a: usize, b: usize| {
        Selection::new(Cursor::from_byte_index(layout, a, Affinity::Downstream), Cursor::from_byte_index(layout, b, Affinity::Upstream)).geometry(layout).into_iter().next().map(|(k, _)| k)
    };
    let mut layout = yap(&[]);
    bol(&mut layout);
    let mut ekler: Vec<(usize, usize, f32)> = Vec::new();
    if !resimler.is_empty() {
        for (i, r) in &resimler {
            if let Some(k) = kutu(&layout, *i, i + 3) {
                ekler.push((*i, 3, resim_boyutu(r).0 - (k.x1 - k.x0) as f32 / olcek));
            }
        }
        layout = yap(&ekler);
        bol(&mut layout);
    }
    if !sekmeler.is_empty() {
        // Durak: 1,27 cm (Word öntanımı); satır içinde önceki sekmelerin kayması eklenir.
        let durak = 0.5 * 96.0 * olcek;
        // Satır başlarının girintisi ölçülere girsin.
        layout.align(Alignment::Start, AlignmentOptions::default());
        // Paragrafın durakları yazı alanının solundan ölçülür; asılı girinti de duraktır.
        let kutu_sol = p.kutu_sol() as f32 / crate::belge::TWIP * olcek;
        let mut duraklar: Vec<(f32, DurakTuru)> = p.duraklar.iter().map(|d| (d.konum as f32 / crate::belge::TWIP * olcek - kutu_sol, d.tur)).collect();
        if girinti < 0.0 {
            duraklar.push((-girinti, DurakTuru::Sol));
            duraklar.sort_by(|a, b| a.0.total_cmp(&b.0));
        }
        let (mut satir_y, mut kayma) = (f64::NAN, 0.0f32);
        for (sira, &i) in sekmeler.iter().enumerate() {
            let s = Selection::new(Cursor::from_byte_index(&layout, i, Affinity::Downstream), Cursor::from_byte_index(&layout, i + 1, Affinity::Upstream));
            let Some((k, _)) = s.geometry(&layout).into_iter().next() else { continue };
            if k.y0 != satir_y {
                (satir_y, kayma) = (k.y0, 0.0);
            }
            let x = k.x0 as f32 + kayma;
            let bosluk = (k.x1 - k.x0) as f32;
            let hedef = match duraklar.iter().find(|(k, _)| *k > x + 0.5) {
                Some((k, DurakTuru::Sol)) => *k,
                Some((k, tur)) => {
                    // Sonraki sekmeye ya da satır sonuna kadarki yazı durağa ortalanır/dayanır.
                    let son = metin[i + 1..].find('\n').map_or(metin.len(), |j| i + 1 + j).min(sekmeler.get(sira + 1).copied().unwrap_or(usize::MAX));
                    let w = if son > i + 1 { kutu(&layout, i + 1, son).filter(|k| k.y0 == satir_y).map_or(0.0, |k| (k.x1 - k.x0) as f32) } else { 0.0 };
                    k - if *tur == DurakTuru::Orta { w / 2.0 } else { w }
                }
                None => {
                    let x = x + kutu_sol;
                    let mut hedef = ((x / durak).floor() + 1.0) * durak;
                    if hedef - x < bosluk * 0.5 {
                        hedef += durak;
                    }
                    hedef - kutu_sol
                }
            };
            let ek = (hedef - x - bosluk).max(0.0);
            kayma += ek;
            ekler.push((i, 1, ek / olcek));
        }
        layout = yap(&ekler);
        bol(&mut layout);
    }
    let hiza = match p.hiza {
        Hiza::Sol => Alignment::Start,
        Hiza::Orta => Alignment::Center,
        Hiza::Sag => Alignment::End,
        Hiza::IkiYana => Alignment::Justify,
    };
    layout.align(hiza, AlignmentOptions::default());
    let boy = layout.height() / ekran;
    let isaretler = if goster { p.metin.char_indices().filter(|(_, c)| matches!(c, ' ' | '\u{a0}' | '\t' | '\n')).map(|(i, c)| (ic(i), c)).collect() } else { Vec::new() };
    Dizim { layout, ekran, en, boy: boy.max(1.0), bos, uzunluk: p.metin.len(), dalgalar: Vec::new(), isaretler, isaretli_bos: bos && pilcrow_var, tireler, resimler }
}

/// Mantıksal piksel dikdörtgen.
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct Kutu {
    pub x: f32,
    pub y: f32,
    pub en: f32,
    pub boy: f32,
}

impl Dizim {
    /// Özgün bayt konumunun dizim metnindeki yeri.
    fn bayt(&self, b: usize) -> usize {
        if self.bos {
            0
        } else {
            crate::heceleme::ice(&self.tireler, b.min(self.uzunluk))
        }
    }

    /// Dizim metnindeki konumun özgün bayt karşılığı.
    fn ozgun(&self, i: usize) -> usize {
        crate::heceleme::disa(&self.tireler, i).min(self.uzunluk)
    }

    /// İmlecin kutusu (`bayt` konumunda).
    pub fn satir_sayisi(&self) -> usize {
        self.layout.lines().count()
    }

    /// Satırların üstü ve yüksekliği (mantıksal piksel): satır numaraları.
    pub fn satirlar(&self) -> Vec<(f32, f32)> {
        self.layout
            .lines()
            .map(|l| {
                let m = l.metrics();
                (m.block_min_coord / self.ekran, (m.block_max_coord - m.block_min_coord) / self.ekran)
            })
            .collect()
    }

    pub fn imlec(&self, bayt: usize) -> Kutu {
        let c = Cursor::from_byte_index(&self.layout, self.bayt(bayt), Affinity::Downstream);
        let k = c.geometry(&self.layout, 1.0);
        Kutu {
            x: k.x0 as f32 / self.ekran,
            y: k.y0 as f32 / self.ekran,
            en: 2.0,
            boy: ((k.y1 - k.y0) as f32 / self.ekran).max(4.0),
        }
    }

    /// Noktadaki bayt konumu.
    pub fn noktadan(&self, x: f32, y: f32) -> usize {
        if self.bos {
            return 0;
        }
        self.ozgun(Cursor::from_point(&self.layout, x * self.ekran, y * self.ekran).index())
    }

    /// Seçim kutuları (bayt aralığı).
    pub fn secim(&self, a: usize, b: usize) -> Vec<Kutu> {
        if self.bos || a == b {
            return Vec::new();
        }
        let s = Selection::new(
            Cursor::from_byte_index(&self.layout, self.bayt(a), Affinity::Downstream),
            Cursor::from_byte_index(&self.layout, self.bayt(b), Affinity::Upstream),
        );
        s.geometry(&self.layout)
            .into_iter()
            .map(|(k, _)| Kutu {
                x: k.x0 as f32 / self.ekran,
                y: k.y0 as f32 / self.ekran,
                en: ((k.x1 - k.x0) as f32 / self.ekran).max(3.0),
                boy: (k.y1 - k.y0) as f32 / self.ekran,
            })
            .collect()
    }

    /// Satır sayısı ve baytın bulunduğu satır.
    fn satir(&self, bayt: usize) -> (usize, usize) {
        let n = self.layout.lines().count();
        let b = self.bayt(bayt);
        let sira = self.layout.lines().position(|l| l.text_range().contains(&b)).unwrap_or(n.saturating_sub(1));
        (n, sira)
    }

    /// Bir satır yukarı/aşağı, `x` hizasında; paragrafın dışına çıkıyorsa `None`.
    pub fn satir_kaydir(&self, bayt: usize, x: f32, asagi: bool) -> Option<usize> {
        let (n, sira) = self.satir(bayt);
        let hedef = if asagi { sira + 1 } else { sira.checked_sub(1)? };
        if hedef >= n {
            return None;
        }
        let l = self.layout.lines().nth(hedef)?;
        let m = l.metrics();
        let y = (m.block_min_coord + m.block_max_coord) / 2.0;
        Some(self.ozgun(Cursor::from_point(&self.layout, x * self.ekran, y).index()))
    }

    /// İlk/son satırın `x` hizasındaki konumu (komşu paragraftan gelince).
    pub fn ucta(&self, x: f32, sonda: bool) -> usize {
        if self.bos {
            return 0;
        }
        let Some(l) = (if sonda { self.layout.lines().last() } else { self.layout.lines().next() }) else {
            return 0;
        };
        let m = l.metrics();
        self.ozgun(Cursor::from_point(&self.layout, x * self.ekran, (m.block_min_coord + m.block_max_coord) / 2.0).index())
    }

    /// İmlecin satırının başı/sonu.
    pub fn satir_ucu(&self, bayt: usize, sona: bool) -> usize {
        if self.bos {
            return 0;
        }
        let s = Selection::from_byte_index(&self.layout, self.bayt(bayt), Affinity::Downstream);
        let s = if sona { s.line_end(&self.layout, false) } else { s.line_start(&self.layout, false) };
        self.ozgun(s.focus().index())
    }

    /// Paragrafı fiziksel pikselde çizer (önceden çarpılmış RGBA).
    pub fn ciz(&self) -> slint::Image {
        let (en, boy, veri) = self.piksel();
        let buf = slint::SharedPixelBuffer::<slint::Rgba8Pixel>::clone_from_slice(&veri, en, boy);
        slint::Image::from_rgba8_premultiplied(buf)
    }

    /// (en, boy, önceden çarpılmış RGBA) fiziksel pikselde.
    pub fn piksel(&self) -> (u32, u32, Vec<u8>) {
        let en = (self.en * self.ekran).ceil().max(1.0) as u32;
        let boy = (self.boy * self.ekran).ceil().max(1.0) as u32;
        let mut tuval = Tuval { en, boy, veri: vec![0u8; (en * boy * 4) as usize] };
        if !self.bos || self.isaretli_bos {
            araclar(|a| self.ciz_icine(a, &mut tuval));
            self.resim_ciz(&mut tuval);
            self.dalga_ciz(&mut tuval);
            self.isaret_ciz(&mut tuval);
        }
        (en, boy, tuval.veri)
    }

    /// Yazım hatalarının altına kırmızı dalgalı çizgi.
    /// Boşlukta orta nokta, sekmede ok, satır sonunda kanca.
    fn isaret_ciz(&self, t: &mut Tuval) {
        let k = self.ekran.max(1.0);
        let r = ISARET_RENGI;
        let renk = [(r >> 16) as u8, (r >> 8) as u8, r as u8, 0xFF];
        for &(b, c) in &self.isaretler {
            let s = Selection::new(
                Cursor::from_byte_index(&self.layout, b, Affinity::Downstream),
                Cursor::from_byte_index(&self.layout, b + c.len_utf8(), Affinity::Upstream),
            );
            let Some((kutu, _)) = s.geometry(&self.layout).into_iter().next() else { continue };
            let (x0, x1, y0, y1) = (kutu.x0 as f32, kutu.x1 as f32, kutu.y0 as f32, kutu.y1 as f32);
            let orta = y0 + (y1 - y0) * 0.55;
            match c {
                '\t' => {
                    let (a, b) = (x0 + 2.0 * k, (x1 - 2.0 * k).max(x0 + 6.0 * k));
                    t.dikdortgen(a, orta, b - a, k, renk);
                    for i in 0..3 {
                        let d = i as f32 * k;
                        t.dikdortgen(b - d - k, orta - d, k, 2.0 * d + k, renk);
                    }
                }
                '\n' => {
                    let x = x0 + k;
                    t.dikdortgen(x + 4.0 * k, orta - 4.0 * k, k, 4.0 * k, renk);
                    t.dikdortgen(x, orta, 5.0 * k, k, renk);
                    t.dikdortgen(x + k, orta - k, k, 3.0 * k, renk);
                }
                _ => {
                    let n = (1.5 * k).round().max(1.0);
                    t.dikdortgen(((x0 + x1) / 2.0 - n / 2.0).round(), (orta - n / 2.0).round(), n, n, renk);
                }
            }
        }
    }

    fn dalga_ciz(&self, t: &mut Tuval) {
        const KIRMIZI: [u8; 4] = [0xE0, 0x24, 0x24, 0xFF];
        let k = self.ekran.max(1.0);
        for r in &self.dalgalar {
            let (a, b) = (self.bayt(r.start), self.bayt(r.end));
            if a >= b {
                continue;
            }
            let s = Selection::new(
                Cursor::from_byte_index(&self.layout, a, Affinity::Downstream),
                Cursor::from_byte_index(&self.layout, b, Affinity::Upstream),
            );
            for (kutu, _) in s.geometry(&self.layout) {
                // Satır kutusunun altına yakın, iki piksel genlikli dalga.
                let taban = kutu.y1 as f32 - 3.0 * k;
                let mut x = kutu.x0 as f32;
                while x < kutu.x1 as f32 {
                    let faz = ((x - kutu.x0 as f32) / k) as usize % 4;
                    let y = taban - [0.0, 0.8, 1.6, 0.8][faz] * k;
                    t.dikdortgen(x, y, k, k, KIRMIZI);
                    x += k;
                }
            }
        }
    }

    /// Satır içi resimler: altları satırın taban çizgisinde.
    fn resim_ciz(&self, t: &mut Tuval) {
        for (i, r) in &self.resimler {
            let s = Selection::new(Cursor::from_byte_index(&self.layout, *i, Affinity::Downstream), Cursor::from_byte_index(&self.layout, i + 3, Affinity::Upstream));
            let Some((k, _)) = s.geometry(&self.layout).into_iter().next() else { continue };
            let Some(satir) = self.layout.lines().find(|l| l.text_range().contains(i)) else { continue };
            let Ok(img) = image::load_from_memory(&r.veri) else { continue };
            let en = (k.x1 - k.x0) as f32;
            let boy = en * r.boy / r.en.max(1.0);
            let (gen, yuk) = ((en.round() as u32).clamp(1, 8000), (boy.round() as u32).clamp(1, 8000));
            let img = image::imageops::resize(&img.to_rgba8(), gen, yuk, image::imageops::FilterType::Triangle);
            let (x0, y0) = (k.x0.round() as i32, (satir.metrics().baseline - boy).round() as i32);
            for (x, y, p) in img.enumerate_pixels() {
                let [r, g, b, a] = p.0;
                t.karistir(x0 + x as i32, y0 + y as i32, [r, g, b, 255], a);
            }
        }
    }

    fn ciz_icine(&self, a: &mut Araclar, t: &mut Tuval) {
        let tl = crate::heceleme::TIRE.len_utf8();
        for line in self.layout.lines() {
            let m = line.metrics();
            // Yumuşak tireden bölünen satırın sonuna tire.
            let son = line.text_range().end;
            if self.tireler.iter().enumerate().any(|(k, &o)| o + tl * k + tl == son) {
                let son_run = line.items().filter_map(|i| if let PositionedLayoutItem::GlyphRun(g) = i { Some(g) } else { None }).last();
                if let Some(gr) = son_run {
                    let boy = gr.run().font_size();
                    let x = gr.offset() + gr.advance();
                    t.dikdortgen(x + boy * 0.04, gr.baseline() - boy * 0.3, boy * 0.3, (boy * 0.07).max(1.0), gr.style().brush.renk);
                }
            }
            for item in line.items() {
                let PositionedLayoutItem::GlyphRun(gr) = item else { continue };
                let stil = gr.style();
                let run = gr.run();
                // Vurgu (fosforlu kalem) satır kutusu boyunca.
                if stil.brush.vurgu[3] != 0 {
                    t.dikdortgen(gr.offset(), m.block_min_coord, gr.advance(), m.block_max_coord - m.block_min_coord, stil.brush.vurgu);
                }
                let font = run.font();
                let boy = run.font_size();
                let sentez = run.synthesis();
                let veri = font.data.data();
                let Some(fref) = swash::FontRef::from_index(veri, font.index as usize) else { continue };
                let kimlik = font.data.id();
                let coords: Vec<i16> = run.normalized_coords().iter().map(|c| c.to_bits()).collect();
                let mut scaler = a.olcek.builder(fref).size(boy).hint(false).normalized_coords(coords.iter()).build();
                let egik = sentez.skew().is_some();
                let kalin = sentez.embolden();
                for g in gr.positioned_glyphs() {
                    let alt = ((g.x.fract() * 4.0).floor() as u8).min(3);
                    let anahtar = (kimlik, font.index, g.id, boy.to_bits(), alt, kalin, egik);
                    let img = a
                        .glifler
                        .entry(anahtar)
                        .or_insert_with(|| {
                            let mut r = Render::new(&[
                                Source::ColorOutline(0),
                                Source::ColorBitmap(StrikeWith::BestFit),
                                Source::Outline,
                            ]);
                            r.format(Format::Alpha).offset(Vector::new(alt as f32 / 4.0, 0.0));
                            if kalin {
                                r.embolden(boy / 40.0);
                            }
                            if let Some(a) = sentez.skew() {
                                r.transform(Some(Transform::skew(Angle::from_degrees(a), Angle::ZERO)));
                            }
                            r.render(&mut scaler, g.id as u16)
                        })
                        .clone();
                    if let Some(img) = img {
                        t.glif(&img, g.x.floor() as i32, g.y.round() as i32, stil.brush.renk);
                    }
                }
                let fm = run.font_metrics();
                if let Some(d) = &stil.underline {
                    let kal = d.size.unwrap_or(fm.underline_size).max(1.0);
                    let y = gr.baseline() - d.offset.unwrap_or(fm.underline_offset);
                    t.dikdortgen(gr.offset(), y, gr.advance(), kal, d.brush.renk);
                }
                if let Some(d) = &stil.strikethrough {
                    let kal = d.size.unwrap_or(fm.strikethrough_size).max(1.0);
                    let y = gr.baseline() - d.offset.unwrap_or(fm.strikethrough_offset);
                    t.dikdortgen(gr.offset(), y, gr.advance(), kal, d.brush.renk);
                }
            }
        }
    }
}

/// Biçimi tek parça düz yazı (yazdırmada üst/alt bilgi, nesne yazıları).
pub struct DuzYazi<'a> {
    pub metin: &'a str,
    /// Mantıksal piksel.
    pub boy: f32,
    pub renk: u32,
    pub kalin: bool,
    pub italik: bool,
    pub aile: Option<&'a str>,
    pub hiza: Hiza,
}

/// Düz yazıyı dizer; `en` yoksa tek satır (ölçüsü kadar geniş).
pub fn duz_diz(y: &DuzYazi, en: Option<f32>, ekran: f32) -> Dizim {
    let bos = y.metin.is_empty();
    let metin: &str = if bos { "\u{200b}" } else { y.metin };
    let mut layout: Layout<Firca> = araclar(|a| {
        let mut b = a.dizim.ranged_builder(&mut a.font, metin, ekran, true);
        b.push_default(StyleProperty::FontSize(y.boy));
        b.push_default(StyleProperty::LineHeight(LineHeight::FontSizeRelative(SATIR)));
        b.push_default(StyleProperty::Brush(Firca { renk: rgba(y.renk), vurgu: [0; 4] }));
        b.push_default(FontFamily::Source(aile(y.aile).into()));
        if y.kalin {
            b.push_default(StyleProperty::FontWeight(FontWeight::BOLD));
        }
        if y.italik {
            b.push_default(StyleProperty::FontStyle(FontStyle::Italic));
        }
        b.build(metin)
    });
    layout.break_all_lines(en.map(|e| (e * ekran).max(1.0)));
    let en = en.unwrap_or_else(|| layout.full_width() / ekran + 1.0);
    let hiza = match y.hiza {
        Hiza::Sol => Alignment::Start,
        Hiza::Orta => Alignment::Center,
        Hiza::Sag => Alignment::End,
        Hiza::IkiYana => Alignment::Justify,
    };
    layout.align(hiza, AlignmentOptions::default());
    let boy = layout.height() / ekran;
    Dizim { layout, ekran, en, boy: boy.max(1.0), bos, uzunluk: metin.len(), dalgalar: Vec::new(), isaretler: Vec::new(), isaretli_bos: false, tireler: Vec::new(), resimler: Vec::new() }
}

/// Çok biçimli yazının bir parçası (slayt yazıları). Renk olduğu gibi
/// kullanılır (koyu belge dönüşümü yok).
pub struct ZenginDilim<'a> {
    pub metin: &'a str,
    /// Mantıksal piksel.
    pub boy: f32,
    pub renk: u32,
    pub kalin: bool,
    pub italik: bool,
    pub alti: bool,
    pub ustu: bool,
    pub aile: Option<&'a str>,
}

/// Dilimleri tek paragraf olarak dizer; `satir` satır yüksekliği katsayısı.
pub fn zengin_diz(dilimler: &[ZenginDilim], hiza: Hiza, en: Option<f32>, satir: f32, ekran: f32) -> Dizim {
    let metin: String = dilimler.iter().map(|d| d.metin).collect();
    let bos = metin.is_empty();
    let metin = if bos { "\u{200b}".to_string() } else { metin };
    let ilk = dilimler.first();
    let mut layout: Layout<Firca> = araclar(|a| {
        let mut b = a.dizim.ranged_builder(&mut a.font, &metin, ekran, true);
        b.push_default(StyleProperty::FontSize(ilk.map_or(16.0, |d| d.boy)));
        b.push_default(StyleProperty::LineHeight(LineHeight::FontSizeRelative(satir)));
        b.push_default(StyleProperty::Brush(Firca { renk: rgba(ilk.map_or(0, |d| d.renk)), vurgu: [0; 4] }));
        b.push_default(FontFamily::Source(aile(ilk.and_then(|d| d.aile)).into()));
        let mut bas = 0;
        for d in dilimler {
            let r = bas..bas + d.metin.len();
            bas = r.end;
            if r.is_empty() {
                continue;
            }
            b.push(StyleProperty::FontSize(d.boy), r.clone());
            b.push(StyleProperty::Brush(Firca { renk: rgba(d.renk), vurgu: [0; 4] }), r.clone());
            b.push(FontFamily::Source(aile(d.aile).into()), r.clone());
            if d.kalin {
                b.push(StyleProperty::FontWeight(FontWeight::BOLD), r.clone());
            }
            if d.italik {
                b.push(StyleProperty::FontStyle(FontStyle::Italic), r.clone());
            }
            if d.alti {
                b.push(StyleProperty::Underline(true), r.clone());
            }
            if d.ustu {
                b.push(StyleProperty::Strikethrough(true), r.clone());
            }
        }
        b.build(&metin)
    });
    layout.break_all_lines(en.map(|e| (e * ekran).max(1.0)));
    let en = en.unwrap_or_else(|| layout.full_width() / ekran + 1.0);
    let hiza = match hiza {
        Hiza::Sol => Alignment::Start,
        Hiza::Orta => Alignment::Center,
        Hiza::Sag => Alignment::End,
        Hiza::IkiYana => Alignment::Justify,
    };
    layout.align(hiza, AlignmentOptions::default());
    let boy = layout.height() / ekran;
    let uzunluk = metin.len();
    Dizim { layout, ekran, en, boy: boy.max(1.0), bos, uzunluk, dalgalar: Vec::new(), isaretler: Vec::new(), isaretli_bos: false, tireler: Vec::new(), resimler: Vec::new() }
}

/// SVG yolunu `olcek` ile büyütüp alfa maskesi olarak çizer: (maske, sol, üst,
/// en, boy). `cizgi` verilirse (yol biriminde kalınlık) kontur, yoksa dolgu.
pub fn yol_maskesi(yol: &str, olcek: f32, cizgi: Option<f32>) -> (Vec<u8>, i32, i32, u32, u32) {
    use swash::zeno::{Fill, Mask, Stroke};
    let mut m = Mask::new(yol);
    m.format(Format::Alpha).transform(Some(Transform::scale(olcek, olcek)));
    match cizgi {
        Some(k) => m.style(Stroke::new(k.max(0.1))),
        None => m.style(Fill::NonZero),
    };
    let (veri, p) = m.render();
    (veri, p.left, p.top, p.width, p.height)
}

/// Mantıksal piksel genişliği (büyük harf gibi tek parça yazılar için).
pub fn olc(metin: &str, boy: f32, kalin: bool) -> f32 {
    if metin.is_empty() {
        return 0.0;
    }
    let mut layout: Layout<Firca> = araclar(|a| {
        let mut b = a.dizim.ranged_builder(&mut a.font, metin, 1.0, true);
        b.push_default(StyleProperty::FontSize(boy));
        b.push_default(FontFamily::Source("sans-serif".into()));
        if kalin {
            b.push_default(StyleProperty::FontWeight(FontWeight::BOLD));
        }
        b.build(metin)
    });
    layout.break_all_lines(None);
    layout.full_width()
}

/// Yazının glif dış hatları SVG yolu olarak (dolgulu çizilir): ortası
/// `merkez`te, `aci` derece saatin tersine döndürülmüş. Yazılım çizicisi
/// yazıyı döndüremediği için filigran böyle çizilir.
pub fn yazi_yolu(metin: &str, boy: f32, merkez: (f32, f32), aci: f32) -> String {
    use std::fmt::Write;
    use swash::zeno::{Command, PathData};
    if metin.trim().is_empty() {
        return String::new();
    }
    araclar(|a| {
        let mut b = a.dizim.ranged_builder(&mut a.font, metin, 1.0, true);
        b.push_default(StyleProperty::FontSize(boy));
        b.push_default(FontFamily::Source("sans-serif".into()));
        b.push_default(StyleProperty::FontWeight(FontWeight::BOLD));
        let mut layout: Layout<Firca> = b.build(metin);
        layout.break_all_lines(None);
        let (en, yuk) = (layout.full_width(), layout.height());
        let (sin, cos) = aci.to_radians().sin_cos();
        // Yazı kutusunun ortasına göre döndürüp merkeze taşır (ekranda y aşağı).
        let donustur = |x: f32, y: f32| {
            let (dx, dy) = (x - en / 2.0, y - yuk / 2.0);
            (merkez.0 + dx * cos + dy * sin, merkez.1 - dx * sin + dy * cos)
        };
        let mut yol = String::new();
        for line in layout.lines() {
            for item in line.items() {
                let PositionedLayoutItem::GlyphRun(gr) = item else { continue };
                let run = gr.run();
                let font = run.font();
                let Some(fref) = swash::FontRef::from_index(font.data.data(), font.index as usize) else { continue };
                let coords: Vec<i16> = run.normalized_coords().iter().map(|c| c.to_bits()).collect();
                let mut scaler = a.olcek.builder(fref).size(run.font_size()).hint(false).normalized_coords(coords.iter()).build();
                let kalin = run.synthesis().embolden();
                for g in gr.positioned_glyphs() {
                    let Some(mut dis) = scaler.scale_outline(g.id as u16) else { continue };
                    if kalin {
                        dis.embolden(run.font_size() / 40.0, run.font_size() / 40.0);
                    }
                    // Dış hat y yukarı; glifin taban çizgisi noktasına göre.
                    let nokta = |v: swash::zeno::Vector| donustur(g.x + v.x, g.y - v.y);
                    for k in dis.path().commands() {
                        let _ = match k {
                            Command::MoveTo(v) => {
                                let (x, y) = nokta(v);
                                write!(yol, "M{x:.1} {y:.1}")
                            }
                            Command::LineTo(v) => {
                                let (x, y) = nokta(v);
                                write!(yol, "L{x:.1} {y:.1}")
                            }
                            Command::QuadTo(c, v) => {
                                let ((cx, cy), (x, y)) = (nokta(c), nokta(v));
                                write!(yol, "Q{cx:.1} {cy:.1} {x:.1} {y:.1}")
                            }
                            Command::CurveTo(c1, c2, v) => {
                                let ((ax, ay), (bx, by), (x, y)) = (nokta(c1), nokta(c2), nokta(v));
                                write!(yol, "C{ax:.1} {ay:.1} {bx:.1} {by:.1} {x:.1} {y:.1}")
                            }
                            Command::Close => write!(yol, "Z"),
                        };
                    }
                }
            }
        }
        yol
    })
}

struct Tuval {
    en: u32,
    boy: u32,
    veri: Vec<u8>,
}

impl Tuval {
    /// Önceden çarpılmış "üstüne" karışım.
    fn karistir(&mut self, x: i32, y: i32, renk: [u8; 4], alfa: u8) {
        if x < 0 || y < 0 || x >= self.en as i32 || y >= self.boy as i32 || alfa == 0 {
            return;
        }
        let i = ((y as u32 * self.en + x as u32) * 4) as usize;
        let a = alfa as u32 * renk[3] as u32 / 255;
        let ters = 255 - a;
        for (k, r) in renk.iter().take(3).enumerate() {
            let c = *r as u32 * a / 255;
            self.veri[i + k] = (c + self.veri[i + k] as u32 * ters / 255) as u8;
        }
        self.veri[i + 3] = (a + self.veri[i + 3] as u32 * ters / 255) as u8;
    }

    fn dikdortgen(&mut self, x: f32, y: f32, en: f32, boy: f32, renk: [u8; 4]) {
        let (x0, y0) = (x.round() as i32, y.round() as i32);
        let (x1, y1) = ((x + en).round() as i32, (y + boy).round().max(y0 as f32 + 1.0) as i32);
        for yy in y0..y1 {
            for xx in x0..x1 {
                self.karistir(xx, yy, renk, 255);
            }
        }
    }

    fn glif(&mut self, img: &swash::scale::image::Image, x: i32, y: i32, renk: [u8; 4]) {
        let p = img.placement;
        let (sol, ust) = (x + p.left, y - p.top);
        match img.content {
            Content::Mask => {
                for gy in 0..p.height as i32 {
                    for gx in 0..p.width as i32 {
                        let a = img.data[(gy * p.width as i32 + gx) as usize];
                        self.karistir(sol + gx, ust + gy, renk, a);
                    }
                }
            }
            Content::Color => {
                for gy in 0..p.height as i32 {
                    for gx in 0..p.width as i32 {
                        let i = ((gy * p.width as i32 + gx) * 4) as usize;
                        let c = [img.data[i], img.data[i + 1], img.data[i + 2], 255];
                        self.karistir(sol + gx, ust + gy, c, img.data[i + 3]);
                    }
                }
            }
            Content::SubpixelMask => {}
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn sekme_duraga_hizalanir() {
        let g = super::Gorunus { boy: 15.0, renk: 0 };
        let x = |m: &str| {
            let p = crate::belge::Paragraf::yeni(m);
            let d = super::diz(&p, g, 600.0, 1.0, 1.0);
            d.imlec(m.find('Z').unwrap()).x
        };
        // Durak 48 px'in katı; kısa ve uzun ön metin aynı durağa.
        assert!((x("a\tZ") - 48.0).abs() < 1.0, "{}", x("a\tZ"));
        assert!((x("abcd\tZ") - 48.0).abs() < 1.0);
        assert!((x("a\t\tZ") - 96.0).abs() < 1.0);
    }

    use super::*;
    use crate::belge::{Bicim, Dilim};

    #[test]
    fn heceleme_satiri_boler_konumlar_ozgun_kalir() {
        let g = super::Gorunus { boy: 15.0, renk: 0 };
        let m = "öğretmenlerimizden arkadaşlarımıza";
        let p = crate::belge::Paragraf::yeni(m);
        crate::heceleme::ayarla(false);
        let duz = super::diz(&p, g, 120.0, 1.0, 1.0);
        crate::heceleme::ayarla(true);
        let tireli = super::diz(&p, g, 120.0, 1.0, 1.0);
        crate::heceleme::ayarla(false);
        // Hecelenince ilk satıra kelimenin bir kısmı sığar.
        assert!(duz.satir_ucu(0, true) >= "öğretmenlerimizden".len());
        let uc = tireli.satir_ucu(0, true);
        assert!(uc > 0 && uc < "öğretmenlerimizden".len(), "{uc}");
        assert!(m.is_char_boundary(uc));
        // İmleç ve nokta eşlemesi özgün baytlarla.
        let b = m.find("arka").unwrap();
        let k = tireli.imlec(b);
        assert_eq!(tireli.noktadan(k.x + 0.5, k.y + k.boy / 2.0), b);
        assert_eq!(tireli.secim(0, m.len()).len(), tireli.satir_sayisi());
    }

    fn g() -> Gorunus {
        Gorunus { boy: 15.0, renk: 0x1a1c22 }
    }

    #[test]
    fn yol_maskesi_yeri() {
        // 10..30 × 20..40 kare, 2 kat: 20..60 × 40..80.
        let (m, sol, ust, en, boy) = yol_maskesi("M10 20 L30 20 L30 40 L10 40 Z", 2.0, None);
        assert_eq!((sol, ust, en, boy), (20, 40, 40, 40));
        assert!(m.iter().all(|a| *a == 255));
        // Kontur kalınlığı da ölçeklenir: 1 birim → 2 piksel civarı.
        let (_, _, _, en, _) = yol_maskesi("M0 0 L0 10", 2.0, Some(1.0));
        assert!((2..=4).contains(&en), "{en}");
    }

    #[test]
    fn koyu_belge_renkleri() {
        assert_eq!(hsl_rgb(hsl(0x1565C0).0, hsl(0x1565C0).1, hsl(0x1565C0).2), 0x1565C0);
        koyu_ayarla(true);
        let y = yazi_rengi(0x1a1c22);
        assert!(y[0] > 200 && y[2] > 200, "koyu yazı açılır: {y:?}");
        let v = zemin_rengi(0xFFFF00);
        assert!(v[0] < 180 && v[2] < 20, "sarı vurgu koyulaşır: {v:?}");
        koyu_ayarla(false);
        assert_eq!(yazi_rengi(0x1a1c22), rgba(0x1a1c22));
    }

    #[test]
    fn dizim_ve_imlec() {
        let p = Paragraf::yeni("Merhaba dünya, bu bir deneme paragrafıdır ve satırlara bölünmelidir.");
        let d = diz(&p, g(), 120.0, 1.0, 1.0);
        assert!(d.boy > 30.0, "birden çok satır: {}", d.boy);
        let bas = d.imlec(0);
        assert!(bas.x.abs() < 1.0 && bas.y.abs() < 1.0);
        // İkinci satıra tıklayınca baştaki bayt olmaz; aşağı inince geri döner.
        let b = d.noktadan(5.0, bas.boy * 1.5);
        assert!(b > 0);
        let asagi = d.satir_kaydir(0, 0.0, true).unwrap();
        assert!(asagi > 0);
        assert_eq!(d.satir_kaydir(asagi, 0.0, false), Some(0));
        assert_eq!(d.satir_kaydir(0, 0.0, false), None);
        assert!(!d.secim(0, 7).is_empty());
        let img = d.ciz();
        assert_eq!(img.size().width, 120);
    }

    #[test]
    fn bos_paragraf_bir_satir() {
        let d = diz(&Paragraf::default(), g(), 200.0, 1.0, 2.0);
        assert!(d.boy > 10.0);
        assert_eq!(d.noktadan(50.0, 5.0), 0);
        assert_eq!(d.ciz().size().width, 400);
    }

    #[test]
    fn karisik_bicim_dizilir() {
        let mut p = Paragraf::yeni("kalın ve büyük");
        p.dilimler = vec![
            Dilim { uzunluk: 6, bicim: Bicim { kalin: Some(true), ..Default::default() } },
            Dilim { uzunluk: 4, bicim: Bicim::default() },
            Dilim { uzunluk: 7, bicim: Bicim { punto: Some(48), ..Default::default() } },
        ];
        let tek = diz(&Paragraf::yeni("kalın ve büyük"), g(), 400.0, 1.0, 1.0);
        let d = diz(&p, g(), 400.0, 1.0, 1.0);
        assert!(d.boy > tek.boy, "büyük punto satırı yükseltir");
        assert!(d.imlec(p.metin.len()).x > tek.imlec(p.metin.len()).x);
    }
}
