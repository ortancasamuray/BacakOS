//! Küçük ASN.1 (DER, zarfta BER) okuyucu: yalnız e-imza denetiminin gerektirdiği kadarı.

use chrono::{DateTime, NaiveDateTime, Utc};

const EN_DERIN: u8 = 32;

#[derive(Debug, Clone)]
pub struct Oge<'a> {
    pub etiket: u8,
    pub ic: &'a [u8],
    /// Etiket ve uzunluk dahil.
    pub tam: &'a [u8],
}

fn oku(b: &[u8], derinlik: u8) -> Option<(Oge<'_>, &[u8])> {
    let (&etiket, &u) = (b.first()?, b.get(1)?);
    if etiket & 0x1f == 0x1f || derinlik > EN_DERIN {
        return None;
    }
    let (bas, boy) = match u {
        0..=0x7f => (2, u as usize),
        // Belirsiz uzunluk (BER): iki sıfır baytla biter.
        0x80 if etiket & 0x20 != 0 => {
            let mut k = &b[2..];
            while !k.starts_with(&[0, 0]) {
                k = oku(k, derinlik + 1)?.1;
            }
            let son = b.len() - k.len();
            return Some((Oge { etiket, ic: &b[2..son], tam: &b[..son + 2] }, &k[2..]));
        }
        0x81..=0x84 => {
            let n = (u & 0x7f) as usize;
            (2 + n, b.get(2..2 + n)?.iter().fold(0usize, |t, x| t << 8 | *x as usize))
        }
        _ => return None,
    };
    let son = bas.checked_add(boy)?;
    Some((Oge { etiket, ic: b.get(bas..son)?, tam: &b[..son] }, &b[son..]))
}

/// İlk öge (sonrası önemsiz).
pub fn ilk(b: &[u8]) -> Option<Oge<'_>> {
    Some(oku(b, 0)?.0)
}

/// Tek öge; artan bayt olmamalı.
pub fn tek(b: &[u8]) -> Option<Oge<'_>> {
    let (o, kalan) = oku(b, 0)?;
    kalan.is_empty().then_some(o)
}

/// Art arda gelen ögeler.
pub fn dizi(mut b: &[u8]) -> Option<Vec<Oge<'_>>> {
    let mut v = Vec::new();
    while !b.is_empty() {
        let (o, kalan) = oku(b, 0)?;
        v.push(o);
        b = kalan;
    }
    Some(v)
}

impl<'a> Oge<'a> {
    pub fn icerik(&self, etiket: u8) -> Option<&'a [u8]> {
        (self.etiket == etiket).then_some(self.ic)
    }

    /// BIT STRING'in tam baytlı içeriği.
    pub fn bitler(&self) -> Option<&'a [u8]> {
        self.icerik(3)?.strip_prefix(&[0])
    }

    /// BIT STRING bayrak alanının ilk baytı.
    pub fn bit_alani(&self) -> Option<u8> {
        self.icerik(3)?.get(1).copied()
    }

    /// OCTET STRING (BER'de parçalı olabilir).
    pub fn baytlar(&self) -> Option<Vec<u8>> {
        match self.etiket {
            4 => Some(self.ic.to_vec()),
            0x24 => Some(dizi(self.ic)?.iter().map(|o| o.icerik(4)).collect::<Option<Vec<_>>>()?.concat()),
            _ => None,
        }
    }

    pub fn metin(&self) -> Option<String> {
        let s = match self.etiket {
            0x0c | 0x13 | 0x16 => String::from_utf8(self.ic.to_vec()).ok()?,
            0x14 => self.ic.iter().map(|b| *b as char).collect(),
            0x1e => String::from_utf16(&self.ic.as_chunks().0.iter().map(|c| u16::from_be_bytes(*c)).collect::<Vec<_>>()).ok()?,
            _ => return None,
        };
        // Ad, pencereye sahte satır ekleyemesin.
        Some(s.chars().filter(|c| !c.is_control() && !matches!(c, '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2066}'..='\u{2069}')).collect())
    }

    /// UTCTime / GeneralizedTime (yalnız `Z`).
    pub fn zaman(&self) -> Option<DateTime<Utc>> {
        let s = std::str::from_utf8(self.ic).ok()?.strip_suffix('Z')?;
        if !s.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        let s = match (self.etiket, s.len()) {
            (0x17, 12) => format!("{}{s}", if &s[..2] < "50" { "20" } else { "19" }),
            (0x18, 14) => s.to_string(),
            _ => return None,
        };
        Some(NaiveDateTime::parse_from_str(&s, "%Y%m%d%H%M%S").ok()?.and_utc())
    }
}
