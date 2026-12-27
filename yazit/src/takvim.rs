//! Sonsuz takvim: her bölümün Ekle sekmesinden açılan takvim penceresi.
//! 1–9999 yılları arasında gezilir (Gregoryen kurallar geçmişe de uygulanır);
//! seçilen gün yazıya/hücreye konur ya da görünen ay tablo olarak eklenir.
//! Hesap Tablosu'nda yılı değişince kendini yenileyen sayfa da kurulur
//! (bkz. `tablo/takvim.rs`).

use bacak_sdk::dil::{tr, trf};
use std::cell::Cell;

use chrono::{Datelike, Duration, NaiveDate};
use slint::{ComponentHandle, ModelRc, VecModel};

use crate::belge::{Hiza, Paragraf};
use crate::cizelge;
use crate::tablo::gorunus::{AYLAR, GUNLER};
use crate::{Takvim, TkGun, Uygulama, Yazit};

const ILK_YIL: i32 = 1;
const SON_YIL: i32 = 9999;
// dil: tablo
pub(crate) const KISA_GUNLER: [&str; 7] = ["Pzt", "Sal", "Çar", "Per", "Cum", "Cmt", "Paz"];
/// Hafta sonu sütunlarının zemini.
pub(crate) const HAFTA_SONU: u32 = 0xFDECEC;

thread_local! {
    /// Görünen ayın ilk günü ve seçili gün.
    static HAL: Cell<(NaiveDate, NaiveDate)> = Cell::new((NaiveDate::default(), NaiveDate::default()));
}

pub(crate) fn ay_basi(t: NaiveDate) -> NaiveDate {
    t.with_day(1).unwrap_or(t)
}

/// `ay` ay sonrası (eksi: öncesi); sınır dışında en uçtaki ay.
pub(crate) fn ay_kaydir(bas: NaiveDate, ay: i32) -> NaiveDate {
    let n = (bas.year() * 12 + bas.month0() as i32 + ay).clamp(ILK_YIL * 12, SON_YIL * 12 + 11);
    NaiveDate::from_ymd_opt(n.div_euclid(12), n.rem_euclid(12) as u32 + 1, 1).unwrap_or(bas)
}

fn ay_gunu(bas: NaiveDate) -> u32 {
    // Sonraki ayın ilk günü 9999'u aşsa da NaiveDate'in sınırı içinde.
    let (y, a) = if bas.month() == 12 { (bas.year() + 1, 1) } else { (bas.year(), bas.month() + 1) };
    NaiveDate::from_ymd_opt(y, a, 1).map_or(30, |s| (s - ay_basi(bas)).num_days() as u32)
}

/// Ayın haftaları, pazartesiden; ayın dışındaki günler 0.
pub fn haftalar(bas: NaiveDate) -> Vec<[u32; 7]> {
    let bosluk = ay_basi(bas).weekday().num_days_from_monday();
    let son = ay_gunu(bas);
    (0..(bosluk + son).div_ceil(7))
        .map(|h| std::array::from_fn(|g| (h * 7 + g as u32 + 1).checked_sub(bosluk).filter(|n| (1..=son).contains(n)).unwrap_or(0)))
        .collect()
}

pub(crate) fn baslik(bas: NaiveDate) -> String {
    format!("{} {}", tr(AYLAR[bas.month0() as usize]), bas.year())
}

fn gun_adi(t: NaiveDate) -> &'static str {
    tr(GUNLER[t.weekday().num_days_from_monday() as usize])
}

/// 0 "23.12.2026", 1 "23 Aralık 2026", 2 gün adıyla.
pub(crate) fn tarih_yaz(t: NaiveDate, bicim: i32) -> String {
    let uzun = format!("{} {} {}", t.day(), tr(AYLAR[t.month0() as usize]), t.year());
    match bicim {
        0 => format!("{:02}.{:02}.{:04}", t.day(), t.month(), t.year()),
        1 => uzun,
        _ => format!("{uzun} {}", gun_adi(t)),
    }
}

/// Seçili günün bugüne uzaklığı.
pub(crate) fn uzaklik(t: NaiveDate, bugun: NaiveDate) -> String {
    match (t - bugun).num_days() {
        0 => tr("Bugün").into(),
        1 => tr("Yarın").into(),
        -1 => tr("Dün").into(),
        n if n > 0 => trf("{} gün sonra", &[&n]),
        n => trf("{} gün önce", &[&-n]),
    }
}

fn goster(ui: &Uygulama) {
    let (bas, secili) = HAL.get();
    let bugun = chrono::Local::now().date_naive();
    let ilk = bas - Duration::days(bas.weekday().num_days_from_monday() as i64);
    let gunler: Vec<TkGun> = (0..42)
        .map(|k| {
            let t = ilk + Duration::days(k);
            TkGun {
                gun: t.day() as i32,
                bu_ay: t.year() == bas.year() && t.month() == bas.month(),
                bugun: t == bugun,
                hafta_sonu: k % 7 >= 5,
                secili: t == secili,
            }
        })
        .collect();
    let g = ui.global::<Takvim>();
    g.set_gunler(ModelRc::new(VecModel::from(gunler)));
    g.set_hafta_no(ModelRc::new(VecModel::from((0..6).map(|h| (ilk + Duration::days(h * 7)).iso_week().week() as i32).collect::<Vec<_>>())));
    g.set_baslik(baslik(bas).into());
    g.set_secili_metin(tarih_yaz(secili, 2).into());
    g.set_secili_bilgi(uzaklik(secili, bugun).into());
    g.set_bicimler(ModelRc::new(VecModel::from((0..3).map(|b| tarih_yaz(secili, b).into()).collect::<Vec<slint::SharedString>>())));
}

fn ac(ui: &Uygulama) {
    let bugun = chrono::Local::now().date_naive();
    HAL.set((ay_basi(bugun), bugun));
    goster(ui);
    let g = ui.global::<Takvim>();
    g.set_yil("".into());
    g.set_acik(true);
}

fn kapat(ui: &Uygulama) {
    let g = ui.global::<Takvim>();
    g.set_acik(false);
    odagi_geri_ver(ui);
}

/// Klavye belgeye dönsün.
pub(crate) fn odagi_geri_ver(ui: &Uygulama) {
    let g = ui.global::<Takvim>();
    if ui.global::<Yazit>().get_bolum() == 0 {
        ui.set_odak_surum(ui.get_odak_surum().wrapping_add(1));
    } else {
        g.set_odak_surum(g.get_odak_surum().wrapping_add(1));
    }
}

/// Izgaradaki `k`. güne dokunuldu; ayın dışındaysa o aya geçilir.
fn sec(ui: &Uygulama, k: i32) {
    let (bas, _) = HAL.get();
    let t = bas - Duration::days(bas.weekday().num_days_from_monday() as i64) + Duration::days(k as i64);
    if (ILK_YIL..=SON_YIL).contains(&t.year()) {
        HAL.set((ay_basi(t), t));
        goster(ui);
    }
}

/// Ok tuşları: seçili günü kaydırır.
fn gun_kaydir(ui: &Uygulama, gun: i32) {
    let t = HAL.get().1 + Duration::days(gun as i64);
    if (ILK_YIL..=SON_YIL).contains(&t.year()) {
        HAL.set((ay_basi(t), t));
        goster(ui);
    }
}

fn yila_git(ui: &Uygulama, metin: &str) {
    match metin.trim().parse::<i32>() {
        Ok(y) if (ILK_YIL..=SON_YIL).contains(&y) => {
            let (bas, secili) = HAL.get();
            HAL.set((ay_kaydir(bas, (y - bas.year()) * 12), secili));
            goster(ui);
            ui.global::<Takvim>().set_yil("".into());
        }
        _ => crate::bildir(ui, trf("Yıl {} ile {} arasında olmalı.", &[&ILK_YIL, &SON_YIL])),
    }
}

/// Ayın Metin bölümü tablosu; `genis`: günlerin altında not yazacak yer.
fn ay_tablosu(bas: NaiveDate, genis: bool, en: u32) -> cizelge::Tablo {
    let orta = |m: &str, kalin: bool| {
        let mut p = Paragraf { hiza: Hiza::Orta, ..Paragraf::yeni(m) };
        let n = p.metin.len();
        if kalin {
            p.bicim_uygula(0..n, &|b| b.kalin = Some(true));
        }
        p
    };
    let hafta = haftalar(bas);
    let mut t = cizelge::Tablo::yeni(hafta.len() + 2, 7, en);
    // Başlık bütün genişlikte tek hücre.
    t.satirlar[0].hucreler.truncate(1);
    let b = &mut t.satirlar[0].hucreler[0];
    b.yayilim = 7;
    b.paragraflar = vec![orta(&baslik(bas), true)];
    b.dolgu = Some(cizelge::BASLIK_ZEMINI);
    for (g, ad) in KISA_GUNLER.iter().enumerate() {
        let h = &mut t.satirlar[1].hucreler[g];
        h.paragraflar = vec![orta(tr(ad), true)];
        h.dolgu = Some(if g >= 5 { HAFTA_SONU } else { 0xF3F5F9 });
    }
    for (r, gunler) in hafta.iter().enumerate() {
        for (g, &n) in gunler.iter().enumerate() {
            let h = &mut t.satirlar[r + 2].hucreler[g];
            let m = if n == 0 { String::new() } else { n.to_string() };
            h.paragraflar = if genis {
                vec![Paragraf::yeni(&m), Paragraf::default(), Paragraf::default()]
            } else {
                vec![orta(&m, false)]
            };
            if g >= 5 {
                h.dolgu = Some(HAFTA_SONU);
            }
        }
    }
    t
}

fn ay_ekle(ui: &Uygulama) {
    let (bas, _) = HAL.get();
    if ui.global::<Yazit>().get_bolum() == 2 {
        let mut satirlar = vec![KISA_GUNLER.map(|g| tr(g).to_string())];
        satirlar.extend(haftalar(bas).iter().map(|h| h.map(|n| if n == 0 { String::new() } else { n.to_string() })));
        crate::sunum::takvim_ekle(ui, &baslik(bas), &satirlar);
    } else {
        let t = ay_tablosu(bas, ui.global::<Takvim>().get_genis(), cizelge::varsayilan_en());
        crate::blok_koy(ui, cizelge::paragraf(t));
    }
}

/// "tarih", "ay", "sonsuz-ay", "sonsuz-yil".
fn koy(ui: &Uygulama, ne: &str) {
    let (bas, secili) = HAL.get();
    let bicim = ui.global::<Takvim>().get_bicim();
    kapat(ui);
    match (ne, ui.global::<Yazit>().get_bolum()) {
        ("tarih", 1) => crate::tablo::takvim::tarih_koy(ui, secili, bicim),
        ("tarih", 2) => crate::sunum::takvim_tarih(ui, &tarih_yaz(secili, bicim)),
        ("tarih", _) => ui.invoke_metin_ekle(tarih_yaz(secili, bicim).into()),
        ("sonsuz-ay", 1) => crate::tablo::takvim::sayfa_ekle(ui, bas.year(), bas.month(), false),
        ("sonsuz-yil", 1) => crate::tablo::takvim::sayfa_ekle(ui, bas.year(), bas.month(), true),
        ("ay", 0 | 2) => ay_ekle(ui),
        _ => {}
    }
}

pub fn kur(ui: &Uygulama) {
    macro_rules! bag {
        ($kayit:ident, |$ui:ident $(, $a:ident : $t:ty)*| $govde:expr) => {{
            let zayif = ui.as_weak();
            ui.global::<Takvim>().$kayit(move |$($a: $t),*| {
                let $ui = zayif.unwrap();
                $govde
            });
        }};
    }
    bag!(on_ac, |ui| ac(&ui));
    bag!(on_kapat, |ui| kapat(&ui));
    bag!(on_ay_kaydir, |ui, ay: i32| {
        let (bas, secili) = HAL.get();
        HAL.set((ay_kaydir(bas, ay), secili));
        goster(&ui);
    });
    bag!(on_gun_kaydir, |ui, gun: i32| gun_kaydir(&ui, gun));
    bag!(on_sec, |ui, k: i32| sec(&ui, k));
    bag!(on_bugune_git, |ui| {
        let bugun = chrono::Local::now().date_naive();
        HAL.set((ay_basi(bugun), bugun));
        goster(&ui);
    });
    bag!(on_yila_git, |ui, metin: slint::SharedString| yila_git(&ui, &metin));
    bag!(on_koy, |ui, ne: slint::SharedString| koy(&ui, &ne));
}

#[cfg(test)]
mod testler {
    use super::*;

    fn t(y: i32, a: u32, g: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, a, g).unwrap()
    }

    #[test]
    fn aylar() {
        // 1 Aralık 2026 salı; 1 Şubat 2027 pazartesi (tam dört hafta); artık yıl kuralı.
        let h = haftalar(t(2026, 12, 1));
        assert_eq!(h.len(), 5);
        assert_eq!(h[0], [0, 1, 2, 3, 4, 5, 6]);
        assert_eq!(h[4], [28, 29, 30, 31, 0, 0, 0]);
        assert_eq!(haftalar(t(2027, 2, 1)).len(), 4);
        for (y, n) in [(1900, 28), (2000, 29), (2024, 29), (2100, 28)] {
            assert_eq!(ay_gunu(t(y, 2, 1)), n, "{y}");
        }
        // Her ayda her gün bir kez, doğru sütunda.
        for ay in 0..2400 {
            let bas = ay_kaydir(t(1900, 1, 1), ay);
            let mut sira = 1;
            for h in haftalar(bas) {
                for (g, n) in h.into_iter().enumerate().filter(|x| x.1 != 0) {
                    assert_eq!(n, sira);
                    assert_eq!(t(bas.year(), bas.month(), n).weekday().num_days_from_monday() as usize, g);
                    sira += 1;
                }
            }
            assert_eq!(sira - 1, ay_gunu(bas));
        }
    }

    #[test]
    fn gezinme_ve_yazim() {
        assert_eq!(ay_kaydir(t(2026, 12, 1), 1), t(2027, 1, 1));
        assert_eq!(ay_kaydir(t(2026, 1, 1), -1), t(2025, 12, 1));
        assert_eq!(ay_kaydir(t(1, 1, 1), -1), t(1, 1, 1));
        assert_eq!(ay_kaydir(t(9999, 12, 1), 12), t(9999, 12, 1));
        assert_eq!(ay_gunu(t(9999, 12, 1)), 31);
        let g = t(2026, 12, 3);
        assert_eq!([0, 1, 2].map(|b| tarih_yaz(g, b)), ["03.12.2026", "3 Aralık 2026", "3 Aralık 2026 Perşembe"]);
        assert_eq!(uzaklik(t(2027, 1, 1), t(2026, 12, 23)), "9 gün sonra");
    }

    #[test]
    fn metin_tablosu() {
        for genis in [false, true] {
            let b = crate::belge::Belge::yeni(vec![cizelge::paragraf(ay_tablosu(t(2026, 12, 1), genis, 9000)), Paragraf::yeni("son")]);
            let mut dosya = std::io::Cursor::new(Vec::new());
            crate::docx::yaz(&b, &mut dosya).unwrap();
            dosya.set_position(0);
            let geri = crate::docx::oku(dosya).unwrap();
            let t = geri.paragraflar[0].tablo.as_deref().expect("tablo");
            assert_eq!(t.satirlar.len(), 7);
            assert_eq!(t.satirlar[0].hucreler.len(), 1);
            assert_eq!(t.satirlar[0].hucreler[0].metin(), "Aralık 2026");
            assert_eq!(t.satirlar[6].hucreler[3].metin().trim(), "31");
        }
    }
}
