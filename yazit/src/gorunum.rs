//! Görüntüle sekmesi: gezinti (başlıklar), arayüz teması, koyu belge,
//! cetvel, durum çubuğu, şeridi sabitleme. Seçimler ayarlara yazılır.
//! Yakınlaştırma ve sığdırma Slint tarafındadır.

use bacak_sdk::dil::{tr, trf};
use std::cell::Cell;

use slint::{ComponentHandle, Model, ModelRc, VecModel};

use crate::belge::Stil;
use crate::{ayarlar, bildir, durum, BacakTema, BaslikVeri, Kagit, Uygulama};

thread_local! {
    /// 0 sistem (masaüstüne uyar), 1 açık, 2 koyu.
    static TEMA: Cell<i32> = const { Cell::new(0) };
}

fn masaustu_koyu() -> bool {
    bacak_sdk_slint::bacak_sdk::Gorunum::load().koyu
}

fn temayi_uygula(ui: &Uygulama) {
    let koyu = match TEMA.with(Cell::get) {
        1 => false,
        2 => true,
        _ => masaustu_koyu(),
    };
    ui.global::<BacakTema>().set_koyu(koyu);
    ui.set_tema_kipi(TEMA.with(Cell::get));
}

/// Açılışta ayarları uygular; tema "sistem"deyken masaüstünü izler.
pub fn kur(ui: &Uygulama) {
    let kip = match ayarlar::oku("tema").as_deref() {
        Some("acik") => 1,
        Some("koyu") => 2,
        _ => 0,
    };
    TEMA.with(|t| t.set(kip));
    temayi_uygula(ui);
    let zayif = ui.as_weak();
    bacak_sdk_slint::bacak_sdk::gorunum::izle(move |g| {
        let _ = zayif.upgrade_in_event_loop(move |ui| {
            if TEMA.with(Cell::get) == 0 {
                ui.global::<BacakTema>().set_koyu(g.koyu);
            }
        });
    });
    ui.set_durum_cubugu(ayarlar::bayrak("durum-cubugu", true));
    ui.set_cetvel(ayarlar::bayrak("cetvel", false));
    ui.set_gezinti(ayarlar::bayrak("gezinti", false));
    ui.set_serit_sabit(ayarlar::bayrak("serit-sabit", true));
    let koyu_belge = ayarlar::bayrak("koyu-belge", false);
    crate::duzen::koyu_ayarla(koyu_belge);
    ui.global::<Kagit>().set_koyu(koyu_belge);
}

fn kaydet(ui: &Uygulama, anahtar: &str, deger: &str) {
    if let Err(e) = ayarlar::yaz(anahtar, deger) {
        bildir(ui, trf("Ayar kaydedilemedi: {}", &[&e]));
    }
}

fn bayrak_kaydet(ui: &Uygulama, anahtar: &str, acik: bool) {
    kaydet(ui, anahtar, if acik { "1" } else { "0" });
}

pub fn islem(ui: &Uygulama, ne: &str) {
    match ne {
        "gezinti" => {
            let acik = !ui.get_gezinti();
            ui.set_gezinti(acik);
            bayrak_kaydet(ui, "gezinti", acik);
            basliklari_guncelle(ui);
        }
        "cetvel" => {
            let acik = !ui.get_cetvel();
            ui.set_cetvel(acik);
            bayrak_kaydet(ui, "cetvel", acik);
        }
        "durum-cubugu" => {
            let acik = !ui.get_durum_cubugu();
            ui.set_durum_cubugu(acik);
            bayrak_kaydet(ui, "durum-cubugu", acik);
        }
        "serit-sabit" => {
            let acik = !ui.get_serit_sabit();
            ui.set_serit_sabit(acik);
            // Kapatınca şerit hemen gizlenmesin: kullanıcı ne olduğunu görsün.
            ui.set_serit_gecici(!acik);
            bayrak_kaydet(ui, "serit-sabit", acik);
            if !acik {
                bildir(ui, tr("Şerit artık sekmeye dokununca açılır, bir komuttan sonra kapanır."));
            }
        }
        "koyu-belge" => {
            let koyu = !ui.global::<Kagit>().get_koyu();
            crate::duzen::koyu_ayarla(koyu);
            ui.global::<Kagit>().set_koyu(koyu);
            crate::yeniden_diz();
            bayrak_kaydet(ui, "koyu-belge", koyu);
        }
        "tema-sistem" | "tema-acik" | "tema-koyu" => {
            let (kip, ad) = match ne {
                "tema-acik" => (1, "acik"),
                "tema-koyu" => (2, "koyu"),
                _ => (0, "sistem"),
            };
            TEMA.with(|t| t.set(kip));
            temayi_uygula(ui);
            kaydet(ui, "tema", ad);
        }
        _ => {}
    }
    ui.set_odak_surum(ui.get_odak_surum().wrapping_add(1));
}

/// Başlıklar: (paragraf sırası, düzey 1–3, metin).
fn basliklar(paragraflar: &[crate::belge::Paragraf]) -> Vec<(usize, i32, String)> {
    paragraflar
        .iter()
        .enumerate()
        .filter_map(|(i, p)| {
            let duzey = match p.stil {
                Stil::Baslik1 => 1,
                Stil::Baslik2 => 2,
                Stil::Baslik3 => 3,
                _ => return None,
            };
            let metin = p.metin.trim();
            (!metin.is_empty()).then(|| (i, duzey, metin.replace('\n', " ")))
        })
        .collect()
}

/// Gezinti paneli açıksa başlık listesini ve imlecin içinde bulunduğu başlığı yeniler.
pub fn basliklari_guncelle(ui: &Uygulama) {
    if !ui.get_gezinti() {
        return;
    }
    let (liste, imlec) = durum(|d| (basliklar(&d.paragraflar), d.imlec.p));
    let etkin = liste.iter().rposition(|(i, _, _)| *i <= imlec).map_or(-1, |k| k as i32);
    let v: Vec<BaslikVeri> = liste.into_iter().map(|(i, duzey, metin)| BaslikVeri { metin: metin.into(), duzey, sira: i as i32 }).collect();
    // Değişmediyse model yenilenmez (her tuşta liste baştan çizilmesin).
    let eski = ui.get_basliklar();
    let ayni = eski.row_count() == v.len() && v.iter().enumerate().all(|(k, b)| eski.row_data(k).as_ref() == Some(b));
    if !ayni {
        ui.set_basliklar(ModelRc::new(VecModel::from(v)));
    }
    ui.set_etkin_baslik(etkin);
}

pub fn baslik_sec(ui: &Uygulama, sira: i32) {
    crate::odakla(ui, sira.max(0) as usize, 0);
    basliklari_guncelle(ui);
}

/// Cetvelden sürüklenen kenar (piksel, yakınlık 1).
pub fn cetvel_kenar(ui: &Uygulama, tur: &str, px: f32) {
    let twip = (px * crate::belge::TWIP).round() as i32;
    crate::tasarim::uygula(ui, if tur == "sag" { "kenar-sag" } else { "kenar-sol" }, twip);
}

#[cfg(test)]
mod testler {
    use super::*;
    use crate::belge::Paragraf;

    #[test]
    fn baslik_listesi() {
        let p = vec![
            Paragraf { metin: "Giriş".into(), stil: Stil::Baslik1, ..Default::default() },
            Paragraf::yeni("gövde"),
            Paragraf { metin: "  ".into(), stil: Stil::Baslik2, ..Default::default() },
            Paragraf { metin: "Alt".into(), stil: Stil::Baslik3, ..Default::default() },
        ];
        assert_eq!(basliklar(&p), vec![(0, 1, "Giriş".to_string()), (3, 3, "Alt".to_string())]);
    }
}
