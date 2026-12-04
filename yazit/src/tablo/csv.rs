//! Virgülle ayrılmış değerler (.csv): okuma ve yazma.
//!
//! Okurken ayırıcı (; , sekme) ve kodlama (UTF-8 ya da Windows-1254)
//! kendiliğinden bulunur. Yazarken Türkçe Excel'in açtığı biçim: `;` ayırıcı,
//! UTF-8 BOM, hücrelerin görünen değerleri.

use std::rc::Rc;

use super::formul;
use super::gorunus;
use super::model::{Adres, Icerik, Kitap, Sayfa};

/// Windows-1254'ün 0x80–0xFF aralığı.
const CP1254: [char; 128] = [
    '€', '\u{81}', '‚', 'ƒ', '„', '…', '†', '‡', 'ˆ', '‰', 'Š', '‹', 'Œ', '\u{8D}', '\u{8E}', '\u{8F}', '\u{90}', '‘', '’', '“', '”', '•', '–', '—', '˜', '™', 'š', '›', 'œ', '\u{9D}', '\u{9E}', 'Ÿ',
    '\u{A0}', '¡', '¢', '£', '¤', '¥', '¦', '§', '¨', '©', 'ª', '«', '¬', '\u{AD}', '®', '¯', '°', '±', '²', '³', '´', 'µ', '¶', '·', '¸', '¹', 'º', '»', '¼', '½', '¾', '¿',
    'À', 'Á', 'Â', 'Ã', 'Ä', 'Å', 'Æ', 'Ç', 'È', 'É', 'Ê', 'Ë', 'Ì', 'Í', 'Î', 'Ï', 'Ğ', 'Ñ', 'Ò', 'Ó', 'Ô', 'Õ', 'Ö', '×', 'Ø', 'Ù', 'Ú', 'Û', 'Ü', 'İ', 'Ş', 'ß',
    'à', 'á', 'â', 'ã', 'ä', 'å', 'æ', 'ç', 'è', 'é', 'ê', 'ë', 'ì', 'í', 'î', 'ï', 'ğ', 'ñ', 'ò', 'ó', 'ô', 'õ', 'ö', '÷', 'ø', 'ù', 'ú', 'û', 'ü', 'ı', 'ş', 'ÿ',
];

pub fn metne_coz(bayt: &[u8]) -> String {
    let b = bayt.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(bayt);
    match std::str::from_utf8(b) {
        Ok(s) => s.to_string(),
        Err(_) => b.iter().map(|&c| if c < 0x80 { c as char } else { CP1254[(c - 0x80) as usize] }).collect(),
    }
}

/// İlk satırda tırnak dışında en çok geçen ayırıcı.
fn ayirici_bul(s: &str) -> char {
    let ilk = s.lines().next().unwrap_or("");
    let mut sayac = [0usize; 3];
    let mut tirnak = false;
    for c in ilk.chars() {
        match c {
            '"' => tirnak = !tirnak,
            ';' if !tirnak => sayac[0] += 1,
            ',' if !tirnak => sayac[1] += 1,
            '\t' if !tirnak => sayac[2] += 1,
            _ => {}
        }
    }
    let i = (0..3).max_by_key(|&i| (sayac[i], 3 - i)).unwrap_or(0);
    if sayac[i] == 0 {
        ';'
    } else {
        [';', ',', '\t'][i]
    }
}

/// Satırlar ve alanlar (RFC 4180: tırnaklı alan, "" kaçışı, alan içinde satır sonu).
pub fn ayristir(s: &str, ayr: char) -> Vec<Vec<String>> {
    let mut satirlar = Vec::new();
    let mut satir = Vec::new();
    let mut alan = String::new();
    let mut tirnak = false;
    let mut k = s.chars().peekable();
    let mut bos_satir = true;
    while let Some(c) = k.next() {
        if tirnak {
            if c == '"' {
                if k.peek() == Some(&'"') {
                    alan.push('"');
                    k.next();
                } else {
                    tirnak = false;
                }
            } else {
                alan.push(c);
            }
            continue;
        }
        match c {
            '"' if alan.is_empty() => {
                tirnak = true;
                bos_satir = false;
            }
            c if c == ayr => {
                satir.push(std::mem::take(&mut alan));
                bos_satir = false;
            }
            '\r' => {}
            '\n' => {
                satir.push(std::mem::take(&mut alan));
                satirlar.push(std::mem::take(&mut satir));
                bos_satir = true;
            }
            c => {
                alan.push(c);
                bos_satir = false;
            }
        }
    }
    if !bos_satir || !alan.is_empty() || !satir.is_empty() {
        satir.push(alan);
        satirlar.push(satir);
    }
    satirlar
}

pub fn oku(bayt: &[u8], ad: &str) -> Kitap {
    let s = metne_coz(bayt);
    let ayr = ayirici_bul(&s);
    let mut k = Kitap::yeni();
    let mut sayfa = Sayfa::yeni(ad);
    let mut bicimler: Vec<(Adres, &'static str)> = Vec::new();
    for (r, satir) in ayristir(&s, ayr).into_iter().enumerate() {
        for (c, alan) in satir.into_iter().enumerate() {
            if alan.is_empty() {
                continue;
            }
            let a = Adres::yeni(r as u32, c as u32);
            let icerik = match alan.strip_prefix('=').filter(|f| !f.is_empty()) {
                Some(f) => formul::coz(f, true).map(|e| Icerik::Formul(Rc::new(e))).unwrap_or(Icerik::Metin(alan.as_str().into())),
                None => {
                    let (i, b) = gorunus::girdi_coz(&alan);
                    if let Some(b) = b {
                        bicimler.push((a, b));
                    }
                    i
                }
            };
            sayfa.icerik_koy(a, icerik);
        }
    }
    k.sayfalar[0] = sayfa;
    for (a, b) in bicimler {
        let mut st = k.stil(0).clone();
        st.sayi = b.into();
        let i = k.stil_ekle(st);
        if let Some(h) = k.sayfalar[0].hucreler.get_mut(&a) {
            h.stil = i;
        }
    }
    k.yeniden_hesapla();
    k
}

/// Etkin sayfayı görünen değerleriyle yazar.
pub fn yaz(k: &Kitap) -> Vec<u8> {
    let si = k.etkin;
    let s = &k.sayfalar[si];
    let mut o = String::from("\u{FEFF}");
    if let Some(son) = s.kullanilan() {
        for r in 0..=son.satir {
            let mut alanlar = Vec::new();
            for c in 0..=son.sutun {
                let a = Adres::yeni(r, c);
                let metin = match s.hucre(a) {
                    Some(h) => gorunus::bicimle(&k.deger(si, a), &k.stil(h.stil).sayi).metin,
                    None => String::new(),
                };
                if metin.contains([';', '"', '\n', '\r']) || metin.starts_with(' ') || metin.ends_with(' ') {
                    alanlar.push(format!("\"{}\"", metin.replace('"', "\"\"")));
                } else {
                    alanlar.push(metin);
                }
            }
            o.push_str(&alanlar.join(";"));
            o.push_str("\r\n");
        }
    }
    o.into_bytes()
}

#[cfg(test)]
mod testler {
    use super::*;
    use crate::tablo::model::Deger;

    #[test]
    fn okuma_yazma() {
        let k = oku("Ad;Not;Tarih\r\n\"Ayşe; Fatma\";85,5;12.03.2026\nAli;\"7\"\"0\";\n;;\n=TOPLA(B2:B2);x\n".as_bytes(), "S");
        let s = &k.sayfalar[0];
        assert!(matches!(&s.hucre(Adres::yeni(1, 0)).unwrap().icerik, Icerik::Metin(m) if &**m == "Ayşe; Fatma"));
        assert_eq!(k.deger(0, Adres::yeni(1, 1)), Deger::Sayi(85.5));
        assert!(matches!(&s.hucre(Adres::yeni(2, 1)).unwrap().icerik, Icerik::Metin(m) if &**m == "7\"0"));
        assert_eq!(k.deger(0, Adres::yeni(4, 0)), Deger::Sayi(85.5));
        let y = String::from_utf8(yaz(&k)).unwrap();
        assert!(y.starts_with("\u{FEFF}Ad;Not;Tarih\r\n\"Ayşe; Fatma\";85,5;12.03.2026\r\n"), "{y}");
        // Virgül ayırıcı ve Windows-1254.
        let k = oku(b"a,b\n\xDE\xFEk,1.5\n", "S");
        assert!(matches!(&k.sayfalar[0].hucre(Adres::yeni(1, 0)).unwrap().icerik, Icerik::Metin(m) if &**m == "Şşk"));
    }
}
