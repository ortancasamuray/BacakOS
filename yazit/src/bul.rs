//! Bul ve değiştir: belgenin üstünde açılan çubuk. Eşleşmeler sarıyla
//! işaretlenir, geçerli eşleşme seçilir; "Tümünü değiştir" tek geri alma
//! adımıdır. Yalnız Yazıt'ın düzenleyebildiği paragraflarda arar.

use bacak_sdk::dil::{tr, trf};
use std::ops::Range;

use slint::{Model, ModelRc, VecModel};

use crate::belge::Paragraf;
use crate::yazim::{sirala, Konum};
use crate::{bildir, durum, Uygulama};

/// Çubuğun durumu.
#[derive(Default)]
pub struct Bul {
    pub acik: bool,
    pub aranan: String,
    pub buyuk_kucuk: bool,
    pub tam_sozcuk: bool,
    /// (paragraf, bayt aralığı), belge sırasıyla.
    pub eslesmeler: Vec<(usize, Range<usize>)>,
    /// İşaret kutusu gösterilen paragraflar.
    isaretli: Vec<usize>,
}

/// Büyük/küçük harf ayırmadan karşılaştırma için harf (Türkçe I/ı, İ/i).
fn katla(c: char) -> char {
    match c {
        'I' => 'ı',
        'İ' => 'i',
        _ => c.to_lowercase().next().unwrap_or(c),
    }
}

/// `metin` içinde `aranan`ın bayt aralıkları (üst üste binmeyen).
pub fn ara(metin: &str, aranan: &str, buyuk_kucuk: bool, tam_sozcuk: bool) -> Vec<Range<usize>> {
    if aranan.is_empty() {
        return Vec::new();
    }
    let donustur = |c: char| if buyuk_kucuk { c } else { katla(c) };
    let m: Vec<(usize, char)> = metin.char_indices().map(|(i, c)| (i, donustur(c))).collect();
    let a: Vec<char> = aranan.chars().map(donustur).collect();
    let sinir = |c: Option<char>| c.is_none_or(|c| !c.is_alphanumeric() && c != '_');
    let mut v = Vec::new();
    let mut i = 0;
    while i + a.len() <= m.len() {
        if m[i..i + a.len()].iter().zip(&a).all(|(x, y)| x.1 == *y) {
            let bas = m[i].0;
            let son = m.get(i + a.len()).map_or(metin.len(), |x| x.0);
            if !tam_sozcuk || (sinir(metin[..bas].chars().next_back()) && sinir(metin[son..].chars().next())) {
                v.push(bas..son);
                i += a.len();
                continue;
            }
        }
        i += 1;
    }
    v
}

/// Belgedeki bütün eşleşmeler.
pub fn eslesmeler(paragraflar: &[Paragraf], aranan: &str, buyuk_kucuk: bool, tam_sozcuk: bool) -> Vec<(usize, Range<usize>)> {
    paragraflar
        .iter()
        .enumerate()
        .filter(|(_, p)| p.duz_mu())
        .flat_map(|(i, p)| ara(&p.metin, aranan, buyuk_kucuk, tam_sozcuk).into_iter().map(move |r| (i, r)))
        .collect()
}

/// Paragraftaki aralığın yerine metin koyar; yeni metin eşleşmenin ilk
/// harfinin biçimini alır.
pub fn yerine(p: &mut Paragraf, r: Range<usize>, yeni: &str) {
    let ilk = p.metin[r.start..].chars().next().map_or(0, char::len_utf8);
    let bicim = p.bicim_konumda(r.start + ilk);
    p.aralik_sil(r.clone());
    p.araya(r.start, yeni, &bicim);
}

/// Paragrafın işaret kutuları (Slint satırı kurulurken de kullanılır).
pub fn kutular(d: &crate::Durum, i: usize) -> Vec<crate::SecimKutu> {
    if !d.bul.acik {
        return Vec::new();
    }
    let Some(Some(z)) = d.dizimler.get(i) else { return Vec::new() };
    d.bul
        .eslesmeler
        .iter()
        .filter(|(p, _)| *p == i)
        .flat_map(|(_, r)| z.secim(r.start, r.end))
        .map(|k| crate::SecimKutu { x: k.x, y: k.y, en: k.en, boy: k.boy })
        .collect()
}

/// Eşleşmeleri yeniden bulur ve işaretler (belge ya da aranan değişince).
pub fn yenile(ui: &Uygulama) {
    let (m, satirlar) = durum(|d| {
        let yeni = if d.bul.acik {
            eslesmeler(&d.paragraflar, &d.bul.aranan, d.bul.buyuk_kucuk, d.bul.tam_sozcuk)
        } else {
            Vec::new()
        };
        d.bul.eslesmeler = yeni;
        let mut hepsi: Vec<usize> = d.bul.eslesmeler.iter().map(|(p, _)| *p).collect();
        hepsi.dedup();
        let eski = std::mem::replace(&mut d.bul.isaretli, hepsi.clone());
        hepsi.extend(eski);
        hepsi.sort_unstable();
        hepsi.dedup();
        (d.model.clone(), hepsi.into_iter().map(|i| (i, kutular(d, i))).collect::<Vec<_>>())
    });
    for (i, k) in satirlar {
        if let Some(mut r) = m.row_data(i) {
            r.bulunanlar = ModelRc::new(VecModel::from(k));
            m.set_row_data(i, r);
        }
    }
    sayac(ui);
}

/// Geçerli eşleşmenin sırası (seçim bir eşleşmeyse).
fn gecerli(d: &crate::Durum) -> Option<usize> {
    let (a, b) = sirala(d.imlec, d.capa);
    if a.p != b.p {
        return None;
    }
    d.bul.eslesmeler.iter().position(|(p, r)| *p == a.p && r.start == a.b && r.end == b.b)
}

/// "3 / 12", "12 sonuç" ya da "Bulunamadı".
pub fn sayac(ui: &Uygulama) {
    let metin = durum(|d| {
        if !d.bul.acik || d.bul.aranan.is_empty() {
            return String::new();
        }
        let n = d.bul.eslesmeler.len();
        match (n, gecerli(d)) {
            (0, _) => tr("Bulunamadı").to_string(),
            (_, Some(k)) => format!("{} / {n}", k + 1),
            _ => trf("{} sonuç", &[&n]),
        }
    });
    ui.set_bul_durum(metin.into());
}

pub fn ac(ui: &Uygulama) {
    // Tek paragraf içindeki kısa seçim aranacak metin olur.
    let secim = durum(|d| {
        let (a, b) = sirala(d.imlec, d.capa);
        let p = d.paragraflar.get(a.p)?;
        (a.p == b.p && a.b < b.b && b.b - a.b <= 200).then(|| p.metin.get(a.b..b.b).map(str::to_string)).flatten()
    });
    let aranan = durum(|d| {
        d.bul.acik = true;
        if let Some(s) = secim.filter(|s| !s.contains('\n')) {
            d.bul.aranan = s;
        }
        d.bul.aranan.clone()
    });
    ui.set_bul_aranan(aranan.into());
    ui.set_bul_acik(true);
    ui.set_bul_odak(ui.get_bul_odak() + 1);
    yenile(ui);
}

pub fn kapat(ui: &Uygulama) {
    durum(|d| d.bul.acik = false);
    yenile(ui);
    ui.set_bul_acik(false);
    ui.set_odak_surum(ui.get_odak_surum() + 1);
}

/// Aranan metin değişti: imlecin olduğu yerden ilk eşleşmeye gidilir.
pub fn metin(ui: &Uygulama, aranan: &str) {
    durum(|d| d.bul.aranan = aranan.to_string());
    yenile(ui);
    git_ic(ui, 1, true);
}

pub fn secenek(ui: &Uygulama, tur: &str) {
    durum(|d| match tur {
        "buyuk-kucuk" => d.bul.buyuk_kucuk = !d.bul.buyuk_kucuk,
        _ => d.bul.tam_sozcuk = !d.bul.tam_sozcuk,
    });
    let (bk, ts) = durum(|d| (d.bul.buyuk_kucuk, d.bul.tam_sozcuk));
    ui.set_bul_bk(bk);
    ui.set_bul_tam(ts);
    yenile(ui);
    git_ic(ui, 1, true);
}

pub fn git(ui: &Uygulama, yon: i32) {
    git_ic(ui, yon, false);
}

/// Sonraki/önceki eşleşmeyi seçer (sonda başa döner). `yerinde`: seçimin
/// başındaki eşleşme de sayılır (yazarken aynı yerde kalınsın).
fn git_ic(ui: &Uygulama, yon: i32, yerinde: bool) {
    let hedef = durum(|d| {
        let es = &d.bul.eslesmeler;
        if es.is_empty() {
            return None;
        }
        let (a, b) = sirala(d.imlec, d.capa);
        let bas = (a.p, a.b);
        let k = if yon > 0 {
            // Seçimin başından (yerindeyse ya da seçim yoksa o da dahil) sonraki.
            let dahil = yerinde || a == b;
            es.iter().position(|(p, r)| if dahil { (*p, r.start) >= bas } else { (*p, r.start) > bas }).unwrap_or(0)
        } else {
            es.iter().rposition(|(p, r)| (*p, r.start) < bas).unwrap_or(es.len() - 1)
        };
        let (p, r) = es[k].clone();
        d.capa = Konum { p, b: r.start };
        d.imlec = Konum { p, b: r.end };
        d.hedef_x = None;
        Some(())
    });
    if hedef.is_some() {
        crate::yazim::imleci_goster(ui);
    } else {
        sayac(ui);
    }
}

/// Seçim bir eşleşmeyse onu değiştirir, sonra sonrakine gider.
pub fn degistir(ui: &Uygulama, yeni: &str) {
    let yeni = yeni.replace(['\r', '\n'], " ");
    let k = durum(|d| gecerli(d).map(|k| d.bul.eslesmeler[k].clone()));
    let Some((i, r)) = k else {
        return git(ui, 1);
    };
    let Some((_, mut p)) = crate::satir(i as i32) else { return };
    yerine(&mut p, r.clone(), &yeni);
    crate::koy(i, p);
    durum(|d| {
        d.imlec = Konum { p: i, b: r.start + yeni.len() };
        d.capa = d.imlec;
    });
    crate::yazim::bitti(ui, false);
    git_ic(ui, 1, true);
}

/// Bütün eşleşmeleri değiştirir (tek geri alma adımı).
pub fn tumunu_degistir(ui: &Uygulama, yeni: &str) {
    let yeni = yeni.replace(['\r', '\n'], " ");
    let es = durum(|d| d.bul.eslesmeler.clone());
    if es.is_empty() {
        return bildir(ui, tr("Bulunamadı."));
    }
    let mut i = 0;
    while i < es.len() {
        let p_no = es[i].0;
        let j = es[i..].iter().position(|(p, _)| *p != p_no).map_or(es.len(), |n| i + n);
        if let Some((_, mut p)) = crate::satir(p_no as i32) {
            for (_, r) in es[i..j].iter().rev() {
                yerine(&mut p, r.clone(), &yeni);
            }
            crate::koy(p_no, p);
        }
        i = j;
    }
    let (ilk_p, ilk_r) = es[0].clone();
    durum(|d| {
        d.imlec = Konum { p: ilk_p, b: ilk_r.start + yeni.len() };
        d.capa = d.imlec;
    });
    crate::yazim::bitti(ui, false);
    bildir(ui, trf("{} yerde değiştirildi.", &[&es.len()]));
}

#[cfg(test)]
mod testler {
    use super::*;

    #[test]
    fn turkce_harf_katlama() {
        assert_eq!(ara("Istanbul ışık İzmir ilçe", "ı", false, false), vec![0..1, 9..11, 13..15]);
        assert_eq!(ara("İzmir izmir IZMIR", "izmir", false, false), vec![0..6, 7..12]);
        assert_eq!(ara("İzmir izmir", "izmir", true, false), vec![7..12]);
    }

    #[test]
    fn tam_sozcuk_ve_ust_uste() {
        assert_eq!(ara("kalem kalemlik kalem.", "kalem", false, true), vec![0..5, 15..20]);
        assert_eq!(ara("aaaa", "aa", false, false), vec![0..2, 2..4]);
        assert!(ara("bir", "", false, false).is_empty());
    }

    #[test]
    fn yerine_bicim_korunur() {
        let mut p = Paragraf::yeni("bir kalın söz");
        p.bicim_uygula(4..10, &|b| b.kalin = Some(true));
        yerine(&mut p, 4..10, "koyu");
        assert_eq!(p.metin, "bir koyu söz");
        assert_eq!(p.bicim_konumda(5).kalin, Some(true));
        assert_eq!(p.bicim_konumda(10).kalin, None);
    }
}
