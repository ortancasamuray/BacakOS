//! Otomatik heceleme: Türkçe hece kuralıyla kelimelerin bölünebileceği
//! yerler. Dizimde bu yerlere yumuşak tire (U+00AD) konur; satır orada
//! bölünürse satır sonuna tire çizilir. Belgenin metni değişmez.

use std::cell::Cell;

pub const TIRE: char = '\u{ad}';

thread_local! {
    /// Etkin belgenin ayarı (dizim ve çizim arayüz iş parçacığında).
    static ACIK: Cell<bool> = const { Cell::new(false) };
}

pub fn acik() -> bool {
    ACIK.with(Cell::get)
}

pub fn ayarla(a: bool) {
    ACIK.with(|c| c.set(a));
}

fn unlu(c: char) -> bool {
    matches!(c, 'a' | 'e' | 'ı' | 'i' | 'o' | 'ö' | 'u' | 'ü' | 'â' | 'î' | 'û' | 'A' | 'E' | 'I' | 'İ' | 'O' | 'Ö' | 'U' | 'Ü' | 'Â' | 'Î' | 'Û')
}

/// En az bu kadar harfli kelimeler hecelenir; iki uçta da en az iki harf kalır.
const EN_KISA: usize = 5;
const UC: usize = 2;

/// Kelimede bölünebilecek yerler (kelime içi bayt konumları). Türkçe kural:
/// ünlüden önceki ünsüz yeni hecenin başıdır (ka-lem, ar-ka-daş, Türk-çe).
pub fn noktalar(kelime: &str) -> Vec<usize> {
    let h: Vec<(usize, char)> = kelime.char_indices().collect();
    if h.len() < EN_KISA || !h.iter().all(|(_, c)| c.is_alphabetic()) || !h.iter().any(|(_, c)| unlu(*c)) {
        return Vec::new();
    }
    // Kısaltma (TBMM) bölünmez.
    if h.iter().all(|(_, c)| c.is_uppercase()) {
        return Vec::new();
    }
    let mut v = Vec::new();
    let mut unlu_goruldu = false;
    for i in 0..h.len() {
        let c = h[i].1;
        if unlu(c) {
            // Yan yana iki ünlü (sa-at, şi-ir) arası da hece sınırıdır.
            if i > 0 && unlu(h[i - 1].1) {
                v.push(i);
            }
            unlu_goruldu = true;
            continue;
        }
        if unlu_goruldu && h.get(i + 1).is_some_and(|(_, s)| unlu(*s)) {
            v.push(i);
        }
    }
    v.retain(|&i| i >= UC && h.len() - i >= UC);
    v.dedup();
    v.into_iter().map(|i| h[i].0).collect()
}

/// Metne yumuşak tire koyar: (dizim metni, tirelerin özgün bayt konumları —
/// her tire o konumdaki karakterden önce durur).
pub fn tirele(metin: &str) -> (String, Vec<usize>) {
    let mut cikti = String::with_capacity(metin.len() + 16);
    let mut konumlar = Vec::new();
    let mut bas: Option<usize> = None;
    let bitir = |cikti: &mut String, b: usize, e: usize, konumlar: &mut Vec<usize>| {
        let kelime = &metin[b..e];
        let mut onceki = 0;
        for n in noktalar(kelime) {
            cikti.push_str(&kelime[onceki..n]);
            cikti.push(TIRE);
            konumlar.push(b + n);
            onceki = n;
        }
        cikti.push_str(&kelime[onceki..]);
    };
    for (i, c) in metin.char_indices() {
        if c.is_alphabetic() {
            bas.get_or_insert(i);
            continue;
        }
        if let Some(b) = bas.take() {
            bitir(&mut cikti, b, i, &mut konumlar);
        }
        cikti.push(c);
    }
    if let Some(b) = bas {
        bitir(&mut cikti, b, metin.len(), &mut konumlar);
    }
    (cikti, konumlar)
}

/// Özgün bayt konumunun dizim metnindeki karşılığı (tireden sonraya düşer).
pub fn ice(konumlar: &[usize], b: usize) -> usize {
    b + TIRE.len_utf8() * konumlar.partition_point(|&o| o <= b)
}

/// Dizim metnindeki konumun özgün karşılığı (tirenin üstü: tireden sonrası).
pub fn disa(konumlar: &[usize], i: usize) -> usize {
    let t = TIRE.len_utf8();
    // k. tirenin dizimdeki yeri: o_k + 2k; ondan sonrası k+1 tire kaymıştır.
    let k = konumlar.iter().enumerate().take_while(|(k, &o)| o + t * k + t <= i).count();
    match konumlar.get(k) {
        Some(&o) if o + t * k <= i => o,
        _ => i - t * k,
    }
}

#[cfg(test)]
mod testler {
    use super::*;

    fn hecele(k: &str) -> String {
        let (m, _) = tirele(k);
        m.replace(TIRE, "-")
    }

    #[test]
    fn turkce_heceler() {
        assert_eq!(hecele("öğretmenlerimizden"), "öğ-ret-men-le-ri-miz-den");
        assert_eq!(hecele("arkadaşlarım"), "ar-ka-daş-la-rım");
        assert_eq!(hecele("Türkçenin"), "Türk-çe-nin");
        assert_eq!(hecele("saatler"), "sa-at-ler");
        assert_eq!(hecele("elma"), "elma");
        assert_eq!(hecele("TBMM'nin"), "TBMM'nin");
        assert_eq!(hecele("kalem, defter"), "ka-lem, def-ter");
        assert_eq!(hecele("kitaplık 2025"), "ki-tap-lık 2025");
        // Tek harf satır başında/sonunda kalmaz.
        assert_eq!(hecele("ağaçlar"), "ağaç-lar");
    }

    #[test]
    fn konum_eslemesi() {
        let m = "ka kitaplık";
        let (d, k) = tirele(m);
        for b in 0..=m.len() {
            if !m.is_char_boundary(b) {
                continue;
            }
            let i = ice(&k, b);
            assert!(d.is_char_boundary(i));
            assert_eq!(disa(&k, i), b, "{b}");
        }
        // Tirenin üstündeki konum, tireden sonraki harfe denk gelir.
        let t = d.find(TIRE).unwrap();
        assert_eq!(disa(&k, t), k[0]);
    }

    #[test]
    fn belge_ayari_kaydedilir() {
        let mut b = crate::belge::Belge::yeni(vec![crate::belge::Paragraf::yeni("öğretmenlerimiz")]);
        b.heceleme = true;
        let mut t = std::io::Cursor::new(Vec::new());
        crate::docx::yaz(&b, &mut t).unwrap();
        let geri = crate::docx::oku(std::io::Cursor::new(t.into_inner())).unwrap();
        assert!(geri.heceleme);
        let mut t = std::io::Cursor::new(Vec::new());
        crate::docx::yaz(&geri, &mut t).unwrap();
        // Açılan belgede kapatılınca ayar kalkar.
        let mut kapali = crate::docx::oku(std::io::Cursor::new(t.into_inner())).unwrap();
        kapali.heceleme = false;
        let mut t = std::io::Cursor::new(Vec::new());
        crate::docx::yaz(&kapali, &mut t).unwrap();
        assert!(!crate::docx::oku(std::io::Cursor::new(t.into_inner())).unwrap().heceleme);
        let mut t = std::io::Cursor::new(Vec::new());
        crate::odt::yaz(&b, &mut t).unwrap();
        assert!(crate::odt::oku(std::io::Cursor::new(t.into_inner())).unwrap().heceleme);
    }
}
