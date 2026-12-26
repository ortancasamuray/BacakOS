//! Karakter biçimi düğmeleri: yazı tipi, punto (büyüt/küçült), üstü çizili,
//! üst/alt simge, yazı rengi, vurgu rengi, büyük/küçük harf ve biçimi temizle.
//! K/İ/A gibi: seçime; seçim yoksa imlecin içindeki kelimeye; kelime dışında
//! sonra yazılacak metne.

use bacak_sdk::dil::tr;
use std::ops::Range;
use std::rc::Rc;

use slint::{ModelRc, SharedString, VecModel};

use crate::belge::{self, Bicim, Dikey, Paragraf, Stil, VURGULAR};
use crate::yazim::{bitti, imleci_goster, konum, sirala, Konum};
use crate::{bildir, durum, satir, Uygulama};

/// Menüdeki yazı tipleri: (DOCX'e yazılan ad, ekranda kullanılan aile).
pub const YAZI_TIPLERI: [(&str, &str); 10] = [
    ("Noto Sans", "Noto Sans"),
    ("Noto Serif", "Noto Serif"),
    ("Calibri", "Carlito"),
    ("Cambria", "Caladea"),
    ("Arial", "Liberation Sans"),
    ("Times New Roman", "Liberation Serif"),
    ("Courier New", "Liberation Mono"),
    ("DejaVu Sans", "DejaVu Sans"),
    ("DejaVu Serif", "DejaVu Serif"),
    ("Liberation Sans Narrow", "Liberation Sans Narrow"),
];

/// Punto menüsü ve büyüt/küçült adımları.
pub const PUNTOLAR: [u16; 16] = [8, 9, 10, 11, 12, 14, 16, 18, 20, 22, 24, 28, 32, 36, 48, 72];

/// Yazı renkleri (Word'ün standart renkleri + siyah, gri).
// dil: tablo
pub const RENKLER: [(u32, &str); 12] = [
    (0xC00000, "Koyu kırmızı"),
    (0xFF0000, "Kırmızı"),
    (0xFFC000, "Turuncu"),
    (0xFFFF00, "Sarı"),
    (0x92D050, "Açık yeşil"),
    (0x00B050, "Yeşil"),
    (0x00B0F0, "Açık mavi"),
    (0x0070C0, "Mavi"),
    (0x002060, "Lacivert"),
    (0x7030A0, "Mor"),
    (0x000000, "Siyah"),
    (0x7F7F7F, "Gri"),
];

fn renk(rgb: u32) -> slint::Color {
    slint::Color::from_rgb_u8((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8)
}

/// Menü modellerini bir kez kurar.
pub fn kur(ui: &Uygulama) {
    let adlar: Vec<SharedString> = YAZI_TIPLERI.iter().map(|(a, _)| (*a).into()).collect();
    let aileler: Vec<SharedString> = YAZI_TIPLERI.iter().map(|(_, a)| (*a).into()).collect();
    ui.set_yazi_tipi_adlari(ModelRc::new(VecModel::from(adlar)));
    ui.set_yazi_tipi_aileleri(ModelRc::new(VecModel::from(aileler)));
    let p: Vec<i32> = PUNTOLAR.iter().map(|p| *p as i32).collect();
    ui.set_puntolar(ModelRc::new(VecModel::from(p)));
    let r: Vec<slint::Color> = RENKLER.iter().map(|(r, _)| renk(*r)).collect();
    let ra: Vec<SharedString> = RENKLER.iter().map(|(_, a)| tr(a).into()).collect();
    ui.set_yazi_renkleri(ModelRc::new(VecModel::from(r)));
    ui.set_yazi_renk_adlari(ModelRc::new(VecModel::from(ra)));
    let v: Vec<slint::Color> = VURGULAR.iter().map(|(_, r, _)| renk(*r)).collect();
    let va: Vec<SharedString> = VURGULAR.iter().map(|(_, _, a)| tr(a).into()).collect();
    ui.set_vurgu_renkleri(ModelRc::new(VecModel::from(v)));
    ui.set_vurgu_adlari(ModelRc::new(VecModel::from(va)));
}

/// Stilin varsayılan puntosu (yarım punto; Yazıt'ın DOCX stilleriyle aynı).
pub fn stil_puntosu(stil: Stil) -> u16 {
    match stil {
        Stil::Baslik1 => 36,
        Stil::Baslik2 => 30,
        Stil::Baslik3 => 26,
        _ => 22,
    }
}

/// İmleçteki biçimi şerit göstergelerine yazar.
pub fn goster(ui: &Uygulama, bc: &Bicim, stil: Stil) {
    ui.set_b_ustu(bc.ustu);
    ui.set_b_dikey(match bc.dikey {
        Dikey::Normal => 0,
        Dikey::Ust => 1,
        Dikey::Alt => 2,
    });
    let yarim = bc.punto.unwrap_or_else(|| stil_puntosu(stil));
    let pt = yarim as f32 / 2.0;
    ui.set_b_punto(if pt.fract() == 0.0 { format!("{pt:.0}") } else { format!("{pt:.1}").replace('.', ",") }.into());
    ui.set_b_punto_yarim(yarim as i32);
    // Stilden gelen yazı tipi belgenin varsayılanıdır (adı bilinmeyebilir).
    let ad = bc.yazi_tipi.as_deref().unwrap_or("");
    ui.set_b_yazi_tipi(if ad.is_empty() { tr("Varsayılan") } else { ad }.into());
    ui.set_b_yazi_tipi_sira(YAZI_TIPLERI.iter().position(|(a, _)| a.eq_ignore_ascii_case(ad)).map_or(-1, |i| i as i32));
    ui.set_b_renk(bc.renk.map_or(slint::Color::from_argb_u8(0, 0, 0, 0), renk));
    ui.set_b_vurgu(bc.vurgu.and_then(|v| VURGULAR.get(v as usize)).map_or(slint::Color::from_argb_u8(0, 0, 0, 0), |(_, r, _)| renk(*r)));
}

/// Biçimin uygulanacağı aralıklar; `None`: seçim yok ve imleç kelime dışında
/// (sonra yazılacak metin).
fn hedefler(a: Konum, b: Konum, ilk: &Paragraf) -> Option<Vec<(usize, Range<usize>)>> {
    if a == b {
        let (ws, we) = belge::kelime_araligi(&ilk.metin, a.b);
        return (ws < a.b && a.b < we).then(|| vec![(a.p, ws..we)]);
    }
    Some(durum(|d| crate::yazim::araliklar(d, a, b)))
}

/// `ayarla(biçim, stil)` hedeflere uygulanır. `durumu` verilirse aç/kapa:
/// hepsinde açıksa kapatır.
fn uygula(ui: &Uygulama, durumu: Option<&dyn Fn(&Bicim) -> bool>, ayarla: &dyn Fn(&mut Bicim, Stil, bool)) {
    let (i, c) = konum();
    let (a, b) = sirala(i, c);
    let Some((_, ilk)) = satir(a.p as i32) else { return };
    if a.p == b.p && !ilk.duz_mu() {
        return bildir(ui, tr("Bu paragraf Yazıt'ta düzenlenemez."));
    }
    match hedefler(a, b, &ilk) {
        None => {
            durum(|d| {
                let mut bc = d.yazi_bicimi.clone().unwrap_or_else(|| ilk.yazma_bicimi(a.b));
                let ac = durumu.is_none_or(|f| !f(&bc));
                ayarla(&mut bc, ilk.stil, ac);
                d.yazi_bicimi = Some(bc);
            });
            imleci_goster(ui);
        }
        Some(araliklar) => {
            let ac = durumu.is_none_or(|f| {
                !araliklar.iter().all(|(k, r)| satir(*k as i32).is_none_or(|(_, p)| !p.duz_mu() || p.hepsi(r.clone(), f)))
            });
            for (k, r) in araliklar {
                let Some((_, mut p)) = satir(k as i32) else { continue };
                if !p.duz_mu() || r.is_empty() {
                    continue;
                }
                let stil = p.stil;
                crate::izleme::bicim_degistir(&mut p, r, &|bc| ayarla(bc, stil, ac));
                crate::koy(k, p);
            }
            bitti(ui, false);
        }
    }
}

/// Puntonun bir adım büyüğü/küçüğü (yarım punto).
fn adim(yarim: u16, yon: i32) -> u16 {
    let pt = yarim as f32 / 2.0;
    let yeni = if yon > 0 {
        PUNTOLAR.iter().find(|p| **p as f32 > pt + 0.01).copied().unwrap_or(PUNTOLAR[PUNTOLAR.len() - 1])
    } else {
        PUNTOLAR.iter().rev().find(|p| (**p as f32) < pt - 0.01).copied().unwrap_or(PUNTOLAR[0])
    };
    yeni * 2
}

pub fn islem(ui: &Uygulama, tur: &str, deger: i32) {
    match tur {
        "ustu" => uygula(ui, Some(&|bc| bc.ustu), &|bc, _, ac| bc.ustu = ac),
        "ust-simge" | "alt-simge" => {
            let hedef = if tur == "ust-simge" { Dikey::Ust } else { Dikey::Alt };
            uygula(ui, Some(&move |bc: &Bicim| bc.dikey == hedef), &move |bc, _, ac| bc.dikey = if ac { hedef } else { Dikey::Normal })
        }
        "yazi-tipi" => {
            let Some((ad, _)) = YAZI_TIPLERI.get(deger as usize) else { return };
            let ad: Rc<str> = (*ad).into();
            uygula(ui, None, &move |bc, _, _| bc.yazi_tipi = Some(ad.clone()))
        }
        "punto" => {
            let v = (deger.clamp(2, 3276)) as u16;
            uygula(ui, None, &move |bc, stil, _| bc.punto = (v != stil_puntosu(stil)).then_some(v))
        }
        "buyut" | "kucult" => {
            let yon = if tur == "buyut" { 1 } else { -1 };
            uygula(ui, None, &move |bc, stil, _| {
                let v = adim(bc.punto.unwrap_or_else(|| stil_puntosu(stil)), yon);
                bc.punto = Some(v);
            })
        }
        "renk" => {
            let r = RENKLER.get(deger as usize).map(|(r, _)| *r);
            uygula(ui, None, &move |bc, _, _| bc.renk = r)
        }
        "vurgu" => {
            let v = (deger >= 0 && (deger as usize) < VURGULAR.len()).then_some(deger as u8);
            uygula(ui, None, &move |bc, _, _| bc.vurgu = v)
        }
        "temizle" => uygula(ui, None, &|bc, _, _| {
            *bc = Bicim { kopru: bc.kopru.take(), alan: bc.alan.take(), dikey: if bc.alan.is_some() { bc.dikey } else { Dikey::Normal }, ..Default::default() };
        }),
        "harf" => harf_degistir(ui, deger),
        _ => {}
    }
}

// ---------------------------------------------------------------- büyük/küçük harf

fn kucuk(c: char) -> String {
    match c {
        'I' => "ı".into(),
        'İ' => "i".into(),
        _ => c.to_lowercase().collect(),
    }
}

fn buyuk(c: char) -> String {
    match c {
        'i' => "İ".into(),
        'ı' => "I".into(),
        _ => c.to_uppercase().collect(),
    }
}

/// `tur`: 0 cümle düzeni, 1 küçük harf, 2 BÜYÜK HARF, 3 Her Sözcük Büyük.
/// `onceki`: metnin önündeki karakter (cümle/sözcük başı için). Her girdi
/// karakterinin karşılığı ayrı (biçimli parçalara bölmek için).
fn karakterler(metin: &str, tur: i32, onceki: Option<char>) -> Vec<String> {
    let mut v = Vec::with_capacity(metin.len());
    let mut cumle_basi = onceki.is_none_or(|c| ".!?".contains(c));
    let mut sozcuk_basi = onceki.is_none_or(|c| !c.is_alphanumeric() && c != '\'' && c != '’');
    let mut nokta = onceki.is_some_and(|c| ".!?".contains(c));
    for c in metin.chars() {
        let harf = c.is_alphabetic();
        v.push(match tur {
            0 if harf && cumle_basi => buyuk(c),
            2 => buyuk(c),
            3 if harf && sozcuk_basi => buyuk(c),
            _ => kucuk(c),
        });
        if c.is_alphanumeric() {
            cumle_basi = false;
            sozcuk_basi = false;
            nokta = false;
        } else if ".!?".contains(c) {
            nokta = true;
            sozcuk_basi = true;
        } else if c != '\'' && c != '’' {
            // Kesme işaretinden sonra (Ankara'da) sözcük sürer.
            sozcuk_basi = true;
            if nokta && c.is_whitespace() {
                cumle_basi = true;
            }
        }
    }
    v
}

#[cfg(test)]
fn donustur(metin: &str, tur: i32, onceki: Option<char>) -> String {
    karakterler(metin, tur, onceki).concat()
}

/// Paragrafın aralığını dönüştürür (biçimli parçalar korunur); yeni aralık sonunu döndürür.
fn paragrafta(p: &mut Paragraf, r: Range<usize>, tur: i32) -> usize {
    let onceki = p.metin[..r.start].chars().next_back();
    let karsilik: Vec<(usize, String)> =
        p.metin[r.clone()].char_indices().map(|(k, _)| r.start + k).zip(karakterler(&p.metin[r.clone()], tur, onceki)).collect();
    let parcalar: Vec<(Range<usize>, Bicim)> = p
        .araliklar()
        .filter(|(pr, b)| b.alan.is_none() && pr.start < r.end && pr.end > r.start)
        .map(|(pr, b)| (pr.start.max(r.start)..pr.end.min(r.end), b.clone()))
        .collect();
    let mut fark: isize = 0;
    for (pr, bc) in parcalar.iter().rev() {
        let yeni: String = karsilik.iter().filter(|(b, _)| pr.contains(b)).map(|(_, y)| y.as_str()).collect();
        if yeni != p.metin[pr.clone()] {
            fark += yeni.len() as isize - pr.len() as isize;
            p.aralik_sil(pr.clone());
            p.araya(pr.start, &yeni, bc);
        }
    }
    (r.end as isize + fark) as usize
}

fn harf_degistir(ui: &Uygulama, tur: i32) {
    let (i, c) = konum();
    let (a, b) = sirala(i, c);
    let Some((_, ilk)) = satir(a.p as i32) else { return };
    let Some(araliklar) = hedefler(a, b, &ilk) else { return bildir(ui, tr("Önce metni seçin.")) };
    let mut yeni_son = b;
    for (k, r) in araliklar {
        let Some((_, mut p)) = satir(k as i32) else { continue };
        if !p.duz_mu() || r.is_empty() {
            continue;
        }
        let son = paragrafta(&mut p, r.clone(), tur);
        if k == b.p {
            yeni_son.b = if a == b { b.b } else { son };
        }
        crate::koy(k, p);
    }
    durum(|d| {
        // Seçim (varsa) dönüşen metni kapsamaya devam eder.
        if i <= c {
            d.capa = a;
            d.imlec = yeni_son;
        } else {
            d.imlec = a;
            d.capa = yeni_son;
        }
        let n = d.paragraflar[d.imlec.p].metin.len();
        d.imlec.b = d.imlec.b.min(n);
        let n = d.paragraflar[d.capa.p].metin.len();
        d.capa.b = d.capa.b.min(n);
    });
    bitti(ui, false);
}

#[cfg(test)]
mod testler {
    use super::*;

    #[test]
    fn turkce_harf_donusumu() {
        assert_eq!(donustur("istanbul ılık", 2, None), "İSTANBUL ILIK");
        assert_eq!(donustur("IŞIK İzmir", 1, None), "ışık izmir");
        assert_eq!(donustur("bugün hava güzel. yarın ise yağmurlu", 0, None), "Bugün hava güzel. Yarın ise yağmurlu");
        assert_eq!(donustur("ankara'da iki gün", 3, None), "Ankara'da İki Gün");
        // Sözcük ortasından başlayan seçim büyük harfle başlamaz.
        assert_eq!(donustur("BAR", 3, Some('a')), "bar");
    }

    #[test]
    fn bicimli_parcalar_korunur() {
        let mut p = Paragraf::yeni("ilk ikinci");
        p.bicim_uygula(4..10, &|b| b.kalin = Some(true));
        let n = p.metin.len();
        let son = paragrafta(&mut p, 0..n, 2);
        assert_eq!(p.metin, "İLK İKİNCİ");
        assert_eq!(son, p.metin.len());
        assert_eq!(p.bicim_konumda(p.metin.len()).kalin, Some(true));
        assert_eq!(p.bicim_konumda(2).kalin, None);
    }

    #[test]
    fn punto_adimi() {
        assert_eq!(adim(22, 1), 24);
        assert_eq!(adim(22, -1), 20);
        assert_eq!(adim(23, 1), 24);
        assert_eq!(adim(144, 1), 144);
        assert_eq!(adim(16, -1), 16);
    }
}
