//! Belge modeli: paragraf listesi ve paragraf düzeyinde biçim.
//!
//! Biçim paragraf başınadır (kalın, italik, altı çizili, stil, hiza). DOCX'teki
//! karışık biçimli satırlar içe aktarılırken paragrafın tamamına indirgenir.

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Stil {
    #[default]
    Normal,
    Baslik1,
    Baslik2,
    Baslik3,
    Alinti,
    Madde,
}

impl Stil {
    pub const HEPSI: [Stil; 6] = [
        Stil::Normal,
        Stil::Baslik1,
        Stil::Baslik2,
        Stil::Baslik3,
        Stil::Alinti,
        Stil::Madde,
    ];

    pub fn sira(self) -> i32 {
        Self::HEPSI.iter().position(|s| *s == self).unwrap_or(0) as i32
    }

    pub fn sira_ile(i: i32) -> Stil {
        usize::try_from(i).ok().and_then(|i| Self::HEPSI.get(i).copied()).unwrap_or_default()
    }

    pub fn baslik_mi(self) -> bool {
        matches!(self, Stil::Baslik1 | Stil::Baslik2 | Stil::Baslik3)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Hiza {
    #[default]
    Sol,
    Orta,
    Sag,
    IkiYana,
}

impl Hiza {
    pub const HEPSI: [Hiza; 4] = [Hiza::Sol, Hiza::Orta, Hiza::Sag, Hiza::IkiYana];

    pub fn sira(self) -> i32 {
        Self::HEPSI.iter().position(|h| *h == self).unwrap_or(0) as i32
    }

    pub fn sira_ile(i: i32) -> Hiza {
        usize::try_from(i).ok().and_then(|i| Self::HEPSI.get(i).copied()).unwrap_or_default()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Paragraf {
    pub metin: String,
    pub stil: Stil,
    pub hiza: Hiza,
    pub kalin: bool,
    pub italik: bool,
    pub alti_cizili: bool,
}

impl Paragraf {
    pub fn yeni(metin: impl Into<String>) -> Self {
        Paragraf { metin: metin.into(), ..Default::default() }
    }

    /// Bu paragrafın ardından Enter ile açılan paragrafın biçimi: başlıktan
    /// sonra normal metin gelir, madde listesi sürer.
    pub fn ardil(&self) -> Paragraf {
        Paragraf {
            metin: String::new(),
            stil: if self.stil.baslik_mi() { Stil::Normal } else { self.stil },
            hiza: if self.stil.baslik_mi() { Hiza::Sol } else { self.hiza },
            kalin: !self.stil.baslik_mi() && self.kalin,
            italik: self.italik,
            alti_cizili: self.alti_cizili,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Belge {
    pub paragraflar: Vec<Paragraf>,
}

impl Default for Belge {
    /// Boş belge bile bir paragraf içerir: imlecin duracağı yer.
    fn default() -> Self {
        Belge { paragraflar: vec![Paragraf::default()] }
    }
}

impl Belge {
    pub fn yeni(mut paragraflar: Vec<Paragraf>) -> Self {
        if paragraflar.is_empty() {
            paragraflar.push(Paragraf::default());
        }
        Belge { paragraflar }
    }

    /// Düz metin: her satır bir paragraf.
    pub fn duz_metinden(metin: &str) -> Self {
        let metin = metin.strip_prefix('\u{feff}').unwrap_or(metin);
        Belge::yeni(metin.lines().map(Paragraf::yeni).collect())
    }

    pub fn duz_metin(&self) -> String {
        let mut s = String::new();
        for p in &self.paragraflar {
            if p.stil == Stil::Madde {
                s.push_str("• ");
            }
            s.push_str(&p.metin);
            s.push('\n');
        }
        s
    }

    pub fn sayac(&self) -> Sayac {
        let mut sayac = Sayac::default();
        for p in &self.paragraflar {
            sayac.karakter += p.metin.chars().count();
            sayac.kelime += p.metin.split_whitespace().count();
        }
        sayac
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Sayac {
    pub kelime: usize,
    pub karakter: usize,
}

/// `bayt` konumunu `metin` içinde geçerli bir karakter sınırına çeker.
pub fn sinira_cek(metin: &str, bayt: usize) -> usize {
    let mut b = bayt.min(metin.len());
    while !metin.is_char_boundary(b) {
        b -= 1;
    }
    b
}

/// Paragrafı `bayt` konumundan ikiye böler; ikinci yarı ardıl biçimini alır.
/// Paragrafın başında bölünürse biçim yeni (üstteki boş) paragrafa geçmez:
/// başlığın önüne boş satır açmak başlığı korur.
pub fn bol(p: &Paragraf, bayt: usize) -> (Paragraf, Paragraf) {
    let b = sinira_cek(&p.metin, bayt);
    if b == 0 && !p.metin.is_empty() {
        let ust = Paragraf { metin: String::new(), ..p.ardil() };
        return (ust, p.clone());
    }
    let ilk = Paragraf { metin: p.metin[..b].to_string(), ..p.clone() };
    let ikinci = Paragraf { metin: p.metin[b..].to_string(), ..p.ardil() };
    (ilk, ikinci)
}

/// `alt` paragrafını `ust` paragrafın sonuna ekler. Dönen değer birleşen
/// metindeki ek yerinin bayt konumu (imleç oraya konur).
pub fn birlestir(ust: &Paragraf, alt: &Paragraf) -> (Paragraf, usize) {
    let ek_yeri = ust.metin.len();
    let mut p = if ust.metin.is_empty() { alt.clone() } else { ust.clone() };
    p.metin = format!("{}{}", ust.metin, alt.metin);
    (p, ek_yeri)
}

/// Bayt konumundaki (ya da hemen solundaki) kelimenin bayt aralığı; kelime
/// yoksa boş aralık. Uzun basışta parmağın altındaki kelimeyi seçmek için.
pub fn kelime_araligi(metin: &str, bayt: usize) -> (usize, usize) {
    let bayt = sinira_cek(metin, bayt);
    let harf = |c: char| c.is_alphanumeric() || c == '_' || c == '\'' || c == '’';
    let bas = metin[..bayt]
        .char_indices()
        .rev()
        .take_while(|&(_, c)| harf(c))
        .last()
        .map_or(bayt, |(i, _)| i);
    let son = metin[bayt..]
        .char_indices()
        .find(|&(_, c)| !harf(c))
        .map_or(metin.len(), |(i, _)| bayt + i);
    (bas, son)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bolme_ve_birlestirme() {
        let p = Paragraf { metin: "Merhaba dünya".into(), kalin: true, ..Default::default() };
        let (a, b) = bol(&p, 8);
        assert_eq!(a.metin, "Merhaba ");
        assert_eq!(b.metin, "dünya");
        assert!(b.kalin);
        let (c, yer) = birlestir(&a, &b);
        assert_eq!(c, p);
        assert_eq!(yer, 8);
    }

    #[test]
    fn karakter_ortasindan_bolme() {
        let p = Paragraf::yeni("ğü");
        let (a, b) = bol(&p, 1); // 'ğ' iki bayt
        assert_eq!(a.metin, "");
        assert_eq!(b.metin, "ğü");
    }

    #[test]
    fn basliktan_sonra_normal() {
        let p = Paragraf { metin: "Giriş".into(), stil: Stil::Baslik1, hiza: Hiza::Orta, ..Default::default() };
        let (a, b) = bol(&p, p.metin.len());
        assert_eq!(a.stil, Stil::Baslik1);
        assert_eq!(b.stil, Stil::Normal);
        assert_eq!(b.hiza, Hiza::Sol);
        // Başında Enter: başlık aşağı kayar, üstte normal boş satır.
        let (ust, alt) = bol(&p, 0);
        assert_eq!(ust.stil, Stil::Normal);
        assert_eq!(alt, p);
    }

    #[test]
    fn bos_paragrafa_birlestirme_alttakinin_bicimini_alir() {
        let ust = Paragraf::default();
        let alt = Paragraf { metin: "x".into(), stil: Stil::Alinti, ..Default::default() };
        let (p, yer) = birlestir(&ust, &alt);
        assert_eq!(p, alt);
        assert_eq!(yer, 0);
    }

    #[test]
    fn duz_metin_ve_sayac() {
        let b = Belge::duz_metinden("\u{feff}bir iki\r\nüç\n");
        assert_eq!(b.paragraflar.len(), 2);
        assert_eq!(b.paragraflar[0].metin, "bir iki");
        assert_eq!(b.sayac(), Sayac { kelime: 3, karakter: 9 });
        assert_eq!(Belge::duz_metinden("").paragraflar.len(), 1);
    }

    #[test]
    fn kelime_araligi_turkce() {
        let m = "Merhaba güzel dünya.";
        assert_eq!(kelime_araligi(m, 0), (0, 7));
        assert_eq!(kelime_araligi(m, 10), (8, 14)); // "güzel" içinde (ü iki bayt)
        assert_eq!(kelime_araligi(m, 7), (0, 7)); // kelime sonundaki boşluk
        assert_eq!(&m[kelime_araligi(m, 18).0..kelime_araligi(m, 18).1], "dünya");
        assert_eq!(kelime_araligi("  ", 1), (1, 1));
        assert_eq!(kelime_araligi("", 0), (0, 0));
    }
}
