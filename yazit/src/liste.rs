//! Madde ve numaralı listeler: şemalar, çok düzeyli numaralama, Tab ile
//! düzey değiştirme. Numaralar Word'deki gibi grup (w:numId) ve düzey başına
//! sayılır; araya liste dışı paragraf girmesi sayacı sıfırlamaz.

use bacak_sdk::dil::tr;
use std::collections::HashMap;

use slint::Model;

use crate::belge::{Liste, Paragraf, Stil};
use crate::yazim::{self, Konum};
use crate::{durum, koy, satir, Uygulama};

/// Şemaların adları (Ana Sayfa'daki numara menüsü).
pub const SEMALAR: [&str; 7] = ["• ◦ ▪", "1. a. i.", "1) a) i)", "a. i. 1.", "A. 1. a.", "I. A. 1.", "1. 1.1. 1.1.1."];
pub const EN_COK_DUZEY: u8 = 8;
/// Düzey başına girinti (mantıksal piksel, yakınlık 1).
pub const DUZEY_GIRINTISI: f32 = 24.0;

/// Numara biçimi.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tur {
    Madde,
    Arap,
    KucukHarf,
    BuyukHarf,
    KucukRoma,
    BuyukRoma,
}

impl Tur {
    /// Word `w:numFmt` adı.
    pub fn word(self) -> &'static str {
        match self {
            Tur::Madde => "bullet",
            Tur::Arap => "decimal",
            Tur::KucukHarf => "lowerLetter",
            Tur::BuyukHarf => "upperLetter",
            Tur::KucukRoma => "lowerRoman",
            Tur::BuyukRoma => "upperRoman",
        }
    }

    /// ODF `style:num-format`.
    pub fn odf(self) -> &'static str {
        match self {
            Tur::Madde => "",
            Tur::Arap => "1",
            Tur::KucukHarf => "a",
            Tur::BuyukHarf => "A",
            Tur::KucukRoma => "i",
            Tur::BuyukRoma => "I",
        }
    }
}

pub const MADDELER: [&str; 3] = ["•", "◦", "▪"];

/// Şemanın düzeydeki biçimi ve ayracı ("." ya da ")").
pub fn duzey_bicimi(sema: u8, duzey: u8) -> (Tur, &'static str) {
    use Tur::*;
    let d = duzey as usize % 3;
    match sema {
        0 => (Madde, ""),
        2 => ([Arap, KucukHarf, KucukRoma][d], ")"),
        3 => ([KucukHarf, KucukRoma, Arap][d], "."),
        4 => ([BuyukHarf, Arap, KucukHarf][d], "."),
        5 => ([BuyukRoma, BuyukHarf, Arap][d], "."),
        _ => ([Arap, KucukHarf, KucukRoma][d], "."),
    }
}

/// Şema her düzeyde üst düzeyleri de gösterir mi (1.1.1.).
pub fn hukuki(sema: u8) -> bool {
    sema == 6
}

fn harf(mut n: u32, buyuk: bool) -> String {
    let mut s = Vec::new();
    while n > 0 {
        n -= 1;
        s.push((b'a' + (n % 26) as u8) as char);
        n /= 26;
    }
    let s: String = s.into_iter().rev().collect();
    if buyuk { s.to_uppercase() } else { s }
}

fn roma(mut n: u32, buyuk: bool) -> String {
    const T: [(u32, &str); 13] =
        [(1000, "m"), (900, "cm"), (500, "d"), (400, "cd"), (100, "c"), (90, "xc"), (50, "l"), (40, "xl"), (10, "x"), (9, "ix"), (5, "v"), (4, "iv"), (1, "i")];
    let mut s = String::new();
    for (d, h) in T {
        while n >= d {
            s.push_str(h);
            n -= d;
        }
    }
    if buyuk { s.to_uppercase() } else { s }
}

pub fn sayi_yaz(n: u32, tur: Tur) -> String {
    match tur {
        Tur::Madde => String::new(),
        Tur::Arap => n.to_string(),
        Tur::KucukHarf => harf(n, false),
        Tur::BuyukHarf => harf(n, true),
        Tur::KucukRoma => roma(n, false),
        Tur::BuyukRoma => roma(n, true),
    }
}

/// Menüdeki küçük örnekler: üç düzey, girintili.
pub fn ornekler() -> Vec<slint::SharedString> {
    (0..SEMALAR.len() as u8)
        .map(|s| {
            let ps: Vec<Paragraf> = (0..3).map(|d| Paragraf { stil: Stil::Madde, liste: Some(Liste { sema: s, duzey: d, grup: 1 }), ..Paragraf::default() }).collect();
            etiketler(&ps).into_iter().enumerate().map(|(d, e)| format!("{}{}", "  ".repeat(d), e.unwrap_or_default())).collect::<Vec<_>>().join("\n").into()
        })
        .collect()
}

/// Paragrafların liste etiketleri ("•", "2.", "b)", "1.2.").
pub fn etiketler(ps: &[Paragraf]) -> Vec<Option<String>> {
    let mut sayaclar: HashMap<u32, [u32; 9]> = HashMap::new();
    ps.iter()
        .map(|p| {
            let l = p.liste_bilgisi()?;
            let d = l.duzey.min(EN_COK_DUZEY) as usize;
            if l.sema == 0 {
                return Some(MADDELER[d % 3].to_string());
            }
            let c = sayaclar.entry(l.grup).or_insert([0; 9]);
            c[d] += 1;
            c[d + 1..].iter_mut().for_each(|x| *x = 0);
            if hukuki(l.sema) {
                let parcalar: Vec<String> = c[..=d].iter().map(|n| n.max(&1).to_string()).collect();
                return Some(format!("{}.", parcalar.join(".")));
            }
            let (tur, ayrac) = duzey_bicimi(l.sema, l.duzey);
            Some(format!("{}{ayrac}", sayi_yaz(c[d], tur)))
        })
        .collect()
}

/// Etiket sütununun genişliği (mantıksal piksel, yakınlık 1): şemaya ve
/// düzeye bağlı, numaraya değil (paragraflar yeniden dizilmesin).
pub fn etiket_eni(l: Liste) -> f32 {
    match l.sema {
        0 => 16.0,
        6 => 24.0 + 12.0 * l.duzey.min(EN_COK_DUZEY) as f32,
        _ => 28.0,
    }
}

/// Liste paragrafının metin alanından düşülen genişlik (girinti + etiket + ara).
pub fn sol_pay(p: &Paragraf) -> f32 {
    p.liste_bilgisi().map_or(0.0, |l| l.duzey.min(EN_COK_DUZEY) as f32 * DUZEY_GIRINTISI + etiket_eni(l) + 8.0)
}

/// Değişiklikten sonra: etiketi değişen satırların görünüşü yenilenir.
pub fn etiketleri_yenile() {
    let (model, degisen) = durum(|d| {
        let yeni = etiketler(&d.paragraflar);
        let degisen: Vec<(usize, String)> = yeni
            .iter()
            .enumerate()
            .filter(|(i, e)| d.etiketler.get(*i) != Some(e))
            .map(|(i, e)| (i, e.clone().unwrap_or_default()))
            .collect();
        d.etiketler = yeni;
        (d.model.clone(), degisen)
    });
    for (i, e) in degisen {
        if let Some(mut v) = model.row_data(i) {
            if v.isaret.as_str() != e {
                v.isaret = e.into();
                model.set_row_data(i, v);
            }
        }
    }
}

/// Yeni numaralı liste grubu: üstteki paragraf aynı şemadaysa onun grubu
/// sürer, yoksa yeni grup.
fn grup_sec(ilk: usize, sema: u8) -> u32 {
    durum(|d| {
        let ust = ilk.checked_sub(1).and_then(|i| d.paragraflar.get(i)).and_then(Paragraf::liste_bilgisi);
        match ust {
            Some(l) if l.sema == sema => l.grup,
            _ => d.paragraflar.iter().filter_map(|p| p.liste.map(|l| l.grup)).max().unwrap_or(0) + 1,
        }
    })
}

/// Seçimdeki paragraflara şema uygular; hepsi zaten bu şemadaysa liste kalkar.
fn sema_uygula(ui: &Uygulama, sema: u8) {
    let (i, c) = yazim::konum();
    let (a, b) = yazim::sirala(i, c);
    let hepsi = (a.p..=b.p).all(|k| satir(k as i32).is_none_or(|(_, p)| !p.duz_mu() || p.liste_bilgisi().is_some_and(|l| l.sema == sema)));
    let grup = grup_sec(a.p, sema);
    for k in a.p..=b.p {
        let Some((_, mut p)) = satir(k as i32) else { continue };
        if !p.duz_mu() {
            continue;
        }
        crate::izleme::paragraf_degisecek(&mut p);
        if hepsi {
            p.stil = Stil::Normal;
            p.liste = None;
        } else {
            let duzey = p.liste_bilgisi().map_or(0, |l| l.duzey);
            p.stil = Stil::Madde;
            p.liste = Some(Liste { sema, duzey, grup: if sema == 0 { 0 } else { grup } });
        }
        crate::izleme::paragraf_degisti(&mut p);
        koy(k, p);
    }
    yazim::bitti(ui, false);
}

/// Seçimdeki liste paragraflarının düzeyini değiştirir. Liste dışındaysa
/// `false` (Tab sekme yazar).
pub fn duzey_degistir(ui: &Uygulama, artir: bool) -> bool {
    let (i, c) = yazim::konum();
    let (a, b) = yazim::sirala(i, c);
    if satir(a.p as i32).is_none_or(|(_, p)| p.liste_bilgisi().is_none()) {
        return false;
    }
    for k in a.p..=b.p {
        let Some((_, mut p)) = satir(k as i32) else { continue };
        let Some(mut l) = p.liste_bilgisi() else { continue };
        if artir {
            l.duzey = (l.duzey + 1).min(EN_COK_DUZEY);
            p.liste = Some(l);
        } else if l.duzey > 0 {
            l.duzey -= 1;
            p.liste = Some(l);
        } else {
            p.stil = Stil::Normal;
            p.liste = None;
        }
        koy(k, p);
    }
    yazim::bitti(ui, false);
    true
}

/// Boş liste paragrafında Enter / başında Backspace: önce düzey azalır,
/// en üstte liste kalkar. Uygulandıysa `true`.
pub fn listeden_cik(ui: &Uygulama, k: Konum, bos_sart: bool) -> bool {
    let Some((i, mut p)) = satir(k.p as i32) else { return false };
    let Some(mut l) = p.liste_bilgisi() else { return false };
    if k.b != 0 || (bos_sart && !p.metin.is_empty()) || !p.duz_mu() {
        return false;
    }
    if l.duzey > 0 {
        l.duzey -= 1;
        p.liste = Some(l);
    } else {
        p.stil = Stil::Normal;
        p.liste = None;
    }
    koy(i, p);
    yazim::bitti(ui, false);
    true
}

pub fn komut(ui: &Uygulama, k: &str) {
    match k {
        "madde" => sema_uygula(ui, 0),
        "artir" => {
            if !duzey_degistir(ui, true) {
                crate::bildir(ui, tr("Düzey yalnız liste paragrafında değişir."));
            }
        }
        "azalt" => {
            duzey_degistir(ui, false);
        }
        _ => {
            if let Some(n) = k.strip_prefix("sema:").and_then(|n| n.parse::<u8>().ok()) {
                sema_uygula(ui, n.min(SEMALAR.len() as u8 - 1));
            }
        }
    }
}

#[cfg(test)]
mod testler {
    use super::*;

    fn lp(metin: &str, sema: u8, duzey: u8, grup: u32) -> Paragraf {
        Paragraf { stil: Stil::Madde, liste: Some(Liste { sema, duzey, grup }), ..Paragraf::yeni(metin) }
    }

    #[test]
    fn numaralama() {
        let ps = vec![
            lp("a", 1, 0, 1),
            lp("b", 1, 1, 1),
            lp("c", 1, 1, 1),
            lp("d", 1, 2, 1),
            Paragraf::yeni("ara"),
            lp("e", 1, 0, 1),
            lp("f", 1, 1, 1),
            lp("x", 1, 0, 2),
            lp("y", 0, 1, 0),
            lp("h1", 6, 0, 3),
            lp("h2", 6, 1, 3),
            lp("h3", 6, 1, 3),
            lp("r", 5, 0, 4),
            lp("r", 5, 0, 4),
            lp("r", 5, 0, 4),
            lp("r", 5, 0, 4),
        ];
        let e: Vec<String> = etiketler(&ps).into_iter().map(Option::unwrap_or_default).collect();
        assert_eq!(e, ["1.", "a.", "b.", "i.", "", "2.", "a.", "1.", "◦", "1.", "1.1.", "1.2.", "I.", "II.", "III.", "IV."]);
        assert_eq!(sayi_yaz(28, Tur::KucukHarf), "ab");
        assert_eq!(sayi_yaz(1994, Tur::BuyukRoma), "MCMXCIV");
    }

    /// `YAZIT_DOSYA=… cargo test dosya_listeleri -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn dosya_listeleri() {
        let yol = std::env::var("YAZIT_DOSYA").unwrap();
        let veri = std::fs::read(&yol).unwrap();
        let b = if yol.ends_with(".odt") { crate::odt::oku(std::io::Cursor::new(veri)).unwrap() } else { crate::docx::oku(std::io::Cursor::new(veri)).unwrap() };
        print!("{}", b.duz_metin());
    }
}
