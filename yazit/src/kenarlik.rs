//! Paragraf kenarlığı ve gölgelendirmesi: komutlar ve ardışık paragrafların
//! tek kutuda birleşmesi.

use slint::Model;

use crate::belge::{Kenarlik, Paragraf, ALT, SAG, SOL, UST};
use crate::{durum, koy, satir, yazim, Uygulama};

/// Birleşmiş kutuda üstteki/alttaki komşuyla birleşme bayrakları.
pub const UST_BIRLESIK: i32 = 16;
pub const ALT_BIRLESIK: i32 = 32;
pub const VAR: i32 = 64;

fn kutu(p: &Paragraf) -> Option<Kenarlik> {
    p.kenarlik.filter(|_| p.duz_mu() || p.tur == crate::belge::Tur::Kilitli)
}

/// Her paragrafın çizilecek kenarları ve birleşme bayrakları.
pub fn bayraklar(ps: &[Paragraf]) -> Vec<i32> {
    (0..ps.len())
        .map(|i| {
            let Some(k) = kutu(&ps[i]) else { return 0 };
            let ust = i.checked_sub(1).and_then(|j| kutu(&ps[j])) == Some(k);
            let alt = ps.get(i + 1).and_then(kutu) == Some(k);
            let mut b = k.kenarlar as i32 | VAR;
            if ust {
                b = (b & !(UST as i32)) | UST_BIRLESIK;
            }
            if alt {
                b = (b & !(ALT as i32)) | ALT_BIRLESIK;
            }
            b
        })
        .collect()
}

/// Çizgi kalınlığı (mantıksal piksel, yakınlık 1).
pub fn kalinlik_px(k: &Kenarlik) -> f32 {
    (k.kalinlik as f32 / 6.0).max(1.0)
}

/// Komşusu değişen satırların kutusu yenilenir (`cizim::yenile`'den).
pub fn yenile() {
    let (model, degisen) = durum(|d| {
        let yeni = bayraklar(&d.paragraflar);
        let degisen: Vec<(usize, i32)> = yeni.iter().enumerate().filter(|(i, b)| d.kenar_bayraklari.get(*i) != Some(b)).map(|(i, b)| (i, *b)).collect();
        d.kenar_bayraklari = yeni;
        (d.model.clone(), degisen)
    });
    for (i, b) in degisen {
        if let Some(mut v) = model.row_data(i) {
            if v.kenar != b {
                v.kenar = b;
                model.set_row_data(i, v);
            }
        }
    }
}

/// "ust", "alt", "sol", "sag" kenarı açar/kapatır; "dis" dört kenar; "yok"
/// kenarlık ve gölgeyi kaldırır; "golge:RRGGBB" (boşsa gölge kalkar).
pub fn komut(ui: &Uygulama, k: &str) {
    let (i, c) = yazim::konum();
    let (a, b) = yazim::sirala(i, c);
    let bit = match k {
        "ust" => UST,
        "alt" => ALT,
        "sol" => SOL,
        "sag" => SAG,
        _ => 0,
    };
    // Seçimin tamamında kenar açıksa kapatılır.
    let hepsinde = bit != 0
        && (a.p..=b.p).all(|j| satir(j as i32).is_none_or(|(_, p)| !p.duz_mu() || p.kenarlik.is_some_and(|x| x.kenarlar & bit != 0)));
    let dis_hepsinde = k == "dis" && (a.p..=b.p).all(|j| satir(j as i32).is_none_or(|(_, p)| !p.duz_mu() || p.kenarlik.is_some_and(|x| x.kenarlar == 15)));
    let mut degisti = false;
    for j in a.p..=b.p {
        let Some((_, mut p)) = satir(j as i32) else { continue };
        if !p.duz_mu() {
            continue;
        }
        let mut x = p.kenarlik.unwrap_or(Kenarlik { kalinlik: 4, ..Kenarlik::default() });
        match k {
            "yok" => x = Kenarlik { kalinlik: 4, ..Kenarlik::default() },
            "dis" => x.kenarlar = if dis_hepsinde { 0 } else { 15 },
            _ if bit != 0 => {
                if hepsinde {
                    x.kenarlar &= !bit;
                } else {
                    x.kenarlar |= bit;
                }
            }
            _ => match k.strip_prefix("golge:") {
                Some(r) => x.golge = u32::from_str_radix(r, 16).ok(),
                None => continue,
            },
        }
        let yeni = (x.kenarlar != 0 || x.golge.is_some()).then_some(x);
        if yeni != p.kenarlik {
            p.kenarlik = yeni;
            koy(j, p);
            degisti = true;
        }
    }
    if degisti {
        yazim::bitti(ui, false);
    }
}

#[cfg(test)]
mod testler {
    use super::*;

    #[test]
    fn ardisik_kutular_birlesir() {
        let k = Kenarlik { kenarlar: 15, renk: 0, kalinlik: 4, golge: None };
        let kp = |m: &str, k| Paragraf { kenarlik: Some(k), ..Paragraf::yeni(m) };
        let ps = vec![kp("a", k), kp("b", k), kp("c", k), Paragraf::yeni("d"), kp("e", Kenarlik { kenarlar: ALT, ..k })];
        let b = bayraklar(&ps);
        assert_eq!(b[0], VAR | 15 & !(ALT as i32) | ALT_BIRLESIK);
        assert_eq!(b[1], VAR | (SOL | SAG) as i32 | UST_BIRLESIK | ALT_BIRLESIK);
        assert_eq!(b[2], VAR | 15 & !(UST as i32) | UST_BIRLESIK);
        assert_eq!(b[3], 0);
        assert_eq!(b[4], VAR | ALT as i32);
    }
}
