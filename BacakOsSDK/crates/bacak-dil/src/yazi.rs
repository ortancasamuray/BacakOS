//! Text for applications that draw it themselves: characters the main font
//! lacks come from a system font (found with fontconfig), complex scripts
//! are shaped and right-to-left runs reordered.

use std::collections::HashMap;
use std::rc::Rc;

use ab_glyph::{Font as _, PxScale, ScaleFont as _};

/// A drawn glyph: coverage bitmap and its place relative to the pen on the
/// baseline (as in fontdue: `ymin` is the bitmap's bottom, upwards).
#[derive(Clone, Default)]
pub struct Glif {
    pub width: usize,
    pub height: usize,
    pub xmin: i32,
    pub ymin: i32,
    pub bitmap: Vec<u8>,
}

/// A glyph of a laid-out line; `x` and `y` (upwards) from the line's start.
#[derive(Clone, Copy, Debug)]
pub struct Yer {
    pub font: u16,
    pub glif: u16,
    pub x: f32,
    pub y: f32,
}

#[derive(Default)]
pub struct Satir {
    pub yerler: Vec<Yer>,
    pub genislik: f32,
}

struct Yedek {
    /// Leaked: shaper and outlines borrow it for the life of the program.
    sekil: rustybuzz::Face<'static>,
    cizim: ab_glyph::FontRef<'static>,
    yol: (String, u32),
}

pub struct Yazici {
    ana: fontdue::Font,
    kalin: bool,
    yedekler: Vec<Yedek>,
    /// Which font has the character: 0 the main one, `n` fallback `n - 1`.
    secim: HashMap<char, u16>,
    satirlar: HashMap<(u32, String), Rc<Satir>>,
    glifler: HashMap<(u16, u16, u32), Rc<Glif>>,
}

impl Yazici {
    /// `kalin`: fallback fonts are looked up in bold.
    pub fn yeni(ana: fontdue::Font, kalin: bool) -> Self {
        Self { ana, kalin, yedekler: Vec::new(), secim: HashMap::new(), satirlar: HashMap::new(), glifler: HashMap::new() }
    }

    /// Lays out one line of `metin` at `px` pixels.
    pub fn satir(&mut self, metin: &str, px: u32) -> Rc<Satir> {
        if self.satirlar.len() > 4000 {
            self.satirlar.clear();
        }
        // Looked up by a borrowed key would need a custom Borrow; the text
        // is short and this only runs once per drawn line.
        let anahtar = (px, metin.to_string());
        if let Some(s) = self.satirlar.get(&anahtar) {
            return s.clone();
        }
        let s = Rc::new(self.diz(metin, px as f32));
        self.satirlar.insert(anahtar, s.clone());
        s
    }

    /// The line to draw for `metin`: its translation, made smaller when it is
    /// much wider than the Turkish text the layout was designed for. Returns
    /// the pixel size to draw with.
    pub fn hazirla(&mut self, metin: &str, px: f32) -> (Rc<Satir>, u32) {
        let px = px.round().max(1.0) as u32;
        if crate::etkin() == "tr" {
            return (self.satir(metin, px), px);
        }
        let (ceviri, kaynak) = gosterim(metin);
        let s = self.satir(ceviri, px);
        let Some(kaynak) = kaynak else { return (s, px) };
        let oran = sigdir(s.genislik, self.satir(&kaynak, px).genislik, px as f32);
        if oran == 1.0 {
            return (s, px);
        }
        let kucuk = (px as f32 * oran).floor().max(1.0) as u32;
        (self.satir(ceviri, kucuk), kucuk)
    }

    /// Breaks `metin` into lines no wider than `en`; Chinese may break
    /// between any two characters.
    pub fn sar(&mut self, metin: &str, px: f32, en: f32) -> Vec<String> {
        let px = px.round().max(1.0) as u32;
        let mut satirlar = Vec::new();
        for paragraf in metin.split('\n') {
            let mut satir = String::new();
            for parca in parcala(paragraf) {
                let yeni = format!("{satir}{parca}");
                if !satir.trim().is_empty() && self.satir(yeni.trim_end(), px).genislik > en {
                    satirlar.push(satir.trim_end().to_string());
                    satir = parca.trim_start().to_string();
                } else {
                    satir = yeni;
                }
            }
            satirlar.push(satir.trim_end().to_string());
        }
        satirlar
    }

    fn diz(&mut self, metin: &str, px: f32) -> Satir {
        let mut s = Satir::default();
        if metin.chars().all(|c| !karmasik(c) && self.font_sec(c) == 0) {
            for c in metin.chars() {
                s.yerler.push(Yer { font: 0, glif: self.ana.lookup_glyph_index(c), x: s.genislik, y: 0.0 });
                s.genislik += self.ana.metrics(c, px).advance_width;
            }
            return s;
        }
        let bidi = unicode_bidi::BidiInfo::new(metin, None);
        for p in &bidi.paragraphs {
            let (duzey, parcalar) = bidi.visual_runs(p, p.range.clone());
            for r in parcalar {
                let ters = duzey[r.start].is_rtl();
                let mut bolumler = self.fontlara_bol(&metin[r]);
                if ters {
                    bolumler.reverse();
                }
                for (font, parca) in bolumler {
                    self.parca_diz(&mut s, font, &parca, px, ters);
                }
            }
        }
        s
    }

    /// Consecutive characters drawn with the same font.
    fn fontlara_bol(&mut self, metin: &str) -> Vec<(u16, String)> {
        let mut v: Vec<(u16, String)> = Vec::new();
        for c in metin.chars() {
            // Spaces, joiners and marks stay with the text before them.
            let baglanir = c == ' ' || matches!(c, '\u{200c}' | '\u{200d}');
            let f = self.font_sec(c);
            match v.last_mut() {
                Some((son, s)) if *son == f || baglanir => s.push(c),
                _ => v.push((f, c.to_string())),
            }
        }
        v
    }

    fn parca_diz(&mut self, s: &mut Satir, font: u16, metin: &str, px: f32, ters: bool) {
        if font == 0 {
            let mut harfler: Vec<char> = metin.chars().collect();
            if ters {
                harfler.reverse();
                harfler.iter_mut().for_each(|c| *c = ayna(*c));
            }
            for c in harfler {
                s.yerler.push(Yer { font: 0, glif: self.ana.lookup_glyph_index(c), x: s.genislik, y: 0.0 });
                s.genislik += self.ana.metrics(c, px).advance_width;
            }
            return;
        }
        let y = &self.yedekler[font as usize - 1];
        let k = px / y.sekil.units_per_em() as f32;
        let mut t = rustybuzz::UnicodeBuffer::new();
        t.push_str(metin);
        t.guess_segment_properties();
        t.set_direction(if ters { rustybuzz::Direction::RightToLeft } else { rustybuzz::Direction::LeftToRight });
        let g = rustybuzz::shape(&y.sekil, &[], t);
        for (bilgi, yer) in g.glyph_infos().iter().zip(g.glyph_positions()) {
            s.yerler.push(Yer {
                font,
                glif: bilgi.glyph_id as u16,
                x: s.genislik + yer.x_offset as f32 * k,
                y: yer.y_offset as f32 * k,
            });
            s.genislik += yer.x_advance as f32 * k;
        }
    }

    fn font_sec(&mut self, c: char) -> u16 {
        if c.is_whitespace() || c.is_control() {
            return 0;
        }
        if let Some(f) = self.secim.get(&c) {
            return *f;
        }
        let f = self.font_bul(c);
        self.secim.insert(c, f);
        f
    }

    fn font_bul(&mut self, c: char) -> u16 {
        // Arabic goes to a shaping font even when the main one has the letters.
        let arapca = matches!(c as u32, 0x600..=0x6ff | 0x750..=0x77f);
        if !arapca && self.ana.lookup_glyph_index(c) != 0 {
            return 0;
        }
        if let Some(i) = self.yedekler.iter().position(|y| y.sekil.glyph_index(c).is_some()) {
            return i as u16 + 1;
        }
        let Some((yol, sira)) = fontconfig(c, self.kalin) else { return 0 };
        if self.yedekler.iter().any(|y| y.yol == (yol.clone(), sira)) {
            return 0;
        }
        let Ok(bayt) = std::fs::read(&yol) else { return 0 };
        let bayt: &'static [u8] = Box::leak(bayt.into_boxed_slice());
        let (Some(sekil), Ok(cizim)) = (rustybuzz::Face::from_slice(bayt, sira), ab_glyph::FontRef::try_from_slice_and_index(bayt, sira)) else {
            return 0;
        };
        let var = sekil.glyph_index(c).is_some();
        self.yedekler.push(Yedek { sekil, cizim, yol: (yol, sira) });
        if var { self.yedekler.len() as u16 } else { 0 }
    }

    /// The bitmap of a laid-out glyph.
    pub fn glif(&mut self, font: u16, glif: u16, px: u32) -> Rc<Glif> {
        if self.glifler.len() > 8000 {
            self.glifler.clear();
        }
        if let Some(g) = self.glifler.get(&(font, glif, px)) {
            return g.clone();
        }
        let g = Rc::new(if font == 0 {
            let (m, bitmap) = self.ana.rasterize_indexed(glif, px as f32);
            Glif { width: m.width, height: m.height, xmin: m.xmin, ymin: m.ymin, bitmap }
        } else {
            ab_glyph_ciz(&self.yedekler[font as usize - 1].cizim, glif, px as f32)
        });
        self.glifler.insert((font, glif, px), g.clone());
        g
    }
}

/// `metin` as shown (its translation) and the Turkish text behind it, whose
/// width the layout was designed for (`None` when it is shown as it is).
pub fn gosterim(metin: &str) -> (&str, Option<String>) {
    if crate::etkin() == "tr" {
        return (metin, None);
    }
    let ceviri = crate::tr(metin);
    let kaynak = if ceviri == metin { crate::KAYNAK.with_borrow(|k| k.get(metin).cloned()) } else { Some(metin.to_string()) };
    (ceviri, kaynak)
}

/// How much smaller to draw a translation `en` wide at height `boy` when its
/// Turkish source is `kaynak` wide: 1 while it is about as wide.
pub fn sigdir(en: f32, kaynak: f32, boy: f32) -> f32 {
    // The longer the line, the less room its box has left in Turkish.
    let sinir = kaynak + (boy * 0.9 - kaynak * 0.06).max(0.0);
    if en <= sinir { 1.0 } else { (sinir / en).max(0.5) }
}

fn ab_glyph_ciz(f: &ab_glyph::FontRef<'static>, glif: u16, px: f32) -> Glif {
    // ab_glyph scales by ascent-to-descent height, not by the em.
    let em = f.units_per_em().unwrap_or(1000.0);
    let olcek = PxScale::from(px * f.height_unscaled() / em);
    let g = ab_glyph::GlyphId(glif).with_scale(f.as_scaled(olcek).scale());
    let Some(o) = f.outline_glyph(g) else { return Glif::default() };
    let b = o.px_bounds();
    let (w, h) = (b.width() as usize, b.height() as usize);
    let mut bitmap = vec![0u8; w * h];
    o.draw(|x, y, a| {
        if let Some(p) = bitmap.get_mut(y as usize * w + x as usize) {
            *p = (a.clamp(0.0, 1.0) * 255.0) as u8;
        }
    });
    Glif { width: w, height: h, xmin: b.min.x as i32, ymin: -b.max.y as i32, bitmap }
}

/// Pieces a line may be broken after: words with their space, and single
/// Chinese characters (closing punctuation stays with the one before).
pub fn parcala(metin: &str) -> Vec<String> {
    let cince = |c: char| matches!(c as u32, 0x3000..=0x30ff | 0x3400..=0x9fff | 0xff00..=0xffef);
    let kapanis = |c: char| "，。、；：！？）》」』”’％".contains(c);
    let mut v: Vec<String> = Vec::new();
    let mut kes = true;
    let mut onceki = ' ';
    for c in metin.chars() {
        let yeni = kes || (!kapanis(c) && c != ' ' && (cince(c) || cince(onceki)) && !"（《「『“".contains(onceki));
        match v.last_mut() {
            Some(s) if !yeni || c == ' ' => s.push(c),
            _ => v.push(c.to_string()),
        }
        kes = c == ' ';
        onceki = c;
    }
    v
}

/// The other half of a bracket: right-to-left text opens with the glyph that
/// closes in left-to-right text (the shaper does this for fallback fonts).
fn ayna(c: char) -> char {
    match c {
        '(' => ')',
        ')' => '(',
        '[' => ']',
        ']' => '[',
        '{' => '}',
        '}' => '{',
        '<' => '>',
        '>' => '<',
        '«' => '»',
        '»' => '«',
        '≤' => '≥',
        '≥' => '≤',
        _ => c,
    }
}

/// Scripts whose letters change shape or order next to each other.
fn karmasik(c: char) -> bool {
    matches!(c as u32, 0x590..=0x8ff | 0x900..=0xdff | 0xfb1d..=0xfdff | 0xfe70..=0xfeff)
}

/// File and face index of the best installed font that has `c`.
fn fontconfig(c: char, kalin: bool) -> Option<(String, u32)> {
    let dil = match crate::etkin() {
        "zh_CN" => ":lang=zh-cn",
        "zh_TW" => ":lang=zh-tw",
        "ko" => ":lang=ko",
        _ => "",
    };
    let desen = format!("sans-serif{}{dil}:charset={:x}", if kalin { ":bold" } else { "" }, c as u32);
    let cikti = std::process::Command::new("fc-match").args(["-f", "%{file}|%{index}", &desen]).output().ok()?;
    let metin = String::from_utf8(cikti.stdout).ok()?;
    let (yol, sira) = metin.rsplit_once('|')?;
    // The high half of the index names a variable font's instance.
    Some((yol.to_string(), sira.trim().parse::<u32>().unwrap_or(0) & 0xffff))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn yazici() -> Option<Yazici> {
        let b = std::fs::read("/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf").ok()?;
        Some(Yazici::yeni(fontdue::Font::from_bytes(b, fontdue::FontSettings::default()).ok()?, true))
    }

    #[test]
    fn duz_yazi_fontdue_ile_ayni() {
        let Some(mut y) = yazici() else { return };
        let s = y.satir("Çarpım Dövüşü", 32);
        let beklenen: f32 = "Çarpım Dövüşü".chars().map(|c| y.ana.metrics(c, 32.0).advance_width).sum();
        assert_eq!(s.genislik, beklenen);
        assert!(s.yerler.iter().all(|g| g.font == 0 && g.glif != 0));
    }

    #[test]
    fn satir_sarma() {
        assert_eq!(parcala("bir iki  üç"), ["bir ", "iki  ", "üç"]);
        assert_eq!(parcala("乘法，对战 PNG。"), ["乘", "法，", "对", "战 ", "PNG。"]);
        let Some(mut y) = yazici() else { return };
        let s = y.sar("bir iki üç dört beş altı", 20.0, 100.0);
        assert!(s.len() > 1);
        assert_eq!(s.join(" "), "bir iki üç dört beş altı");
    }

    #[test]
    fn arapcada_ayrac_aynalanir() {
        let Some(mut y) = yazici() else { return };
        let (ac, kapa) = (y.ana.lookup_glyph_index('('), y.ana.lookup_glyph_index(')'));
        let s = y.satir("سلام (سلام)", 32);
        // Left to right on screen: the closing bracket is drawn first, as "(".
        let ayraclar: Vec<u16> = s.yerler.iter().filter(|g| g.font == 0 && (g.glif == ac || g.glif == kapa)).map(|g| g.glif).collect();
        assert!(ayraclar.is_empty() || ayraclar == [ac, kapa], "{ayraclar:?}");
        // Left-to-right text keeps its brackets.
        assert_eq!(y.satir("(a)", 32).yerler[0].glif, ac);
    }

    #[test]
    fn arapca_sagdan_sola_ve_bitisik() {
        let Some(mut y) = yazici() else { return };
        let s = y.satir("سلام", 32);
        if s.yerler.iter().all(|g| g.font == 0) {
            return; // no Arabic font on this machine
        }
        // Joined, a word is narrower than its letters written apart.
        let ayri: f32 = "سلام".chars().map(|c| y.satir(&c.to_string(), 32).genislik).sum();
        assert!(s.genislik < ayri, "{} {ayri}", s.genislik);
        assert!(s.yerler.iter().any(|g| y.glif(g.font, g.glif, 32).width > 0));
    }
}
