//! The desktop's own language: the one chosen for all BacakOS applications
//! (`~/.config/bacak/dil`), else the system language.
//!
//! Catalogs are written by `BacakOsSDK/araclar/dil.py uret masaustu`. Until
//! [`baslat`] runs every string stays Turkish, as the tests expect.

use std::collections::HashSet;
use std::sync::Mutex;

use crate::diller::KATALOGLAR;

/// The saved setting last applied; `None` before [`baslat`].
static AYAR: Mutex<Option<String>> = Mutex::new(None);

/// Translations handed out in the current language: labels that may be drawn
/// a little smaller to fit (see `TextRenderer::rasterize_line`).
static CEVIRILER: Mutex<Option<HashSet<String>>> = Mutex::new(None);

/// Load the saved (or system) language. Called once by the backends.
pub fn baslat() {
    uygula(bacak_dil::secili());
}

/// Follow a choice made in an application. Returns whether it changed.
pub fn yenile() -> bool {
    let kayitli = bacak_dil::secili();
    let degisti = AYAR.lock().is_ok_and(|a| a.as_ref().is_some_and(|a| *a != kayitli));
    if degisti {
        uygula(kayitli);
    }
    degisti
}

/// Save `kod` (`""`: the system language) for every application and switch
/// to it. Returns whether it could be saved.
pub fn sec(kod: &str) -> bool {
    bacak_dil::sec(kod);
    let kayitli = bacak_dil::secili();
    let oldu = kayitli == kod;
    uygula(kayitli);
    oldu
}

fn uygula(ayar: String) {
    bacak_dil::kullan(KATALOGLAR, if ayar.is_empty() { sistem_dili() } else { &ayar });
    // Without a font for the language it would be all empty boxes.
    #[cfg(feature = "runtime")]
    if !crate::text::can_draw(bacak_dil::tr("Ayarlar")) {
        tracing::warn!(language = bacak_dil::etkin(), "no font for the language; using English");
        bacak_dil::kullan(KATALOGLAR, "en");
    }
    if let Ok(mut a) = AYAR.lock() {
        *a = Some(ayar);
    }
    if let Ok(mut c) = CEVIRILER.lock() {
        *c = None;
    }
}

/// Language that applications use while none is saved: they get our `LANG`,
/// or `/etc/default/locale` when we have none (see `launcher.rs`).
pub fn sistem_dili() -> &'static str {
    let yerel = ["LANGUAGE", "LC_ALL", "LC_MESSAGES", "LANG"]
        .iter()
        .filter_map(|v| std::env::var(v).ok())
        .find(|v| !v.is_empty())
        .or_else(|| crate::icons::default_locale_lang(&std::fs::read_to_string("/etc/default/locale").ok()?));
    bacak_dil::yerelden(yerel.as_deref().unwrap_or_default())
}

fn kaydet(s: &str) {
    if bacak_dil::etkin() == "tr" {
        return;
    }
    if let Ok(mut c) = CEVIRILER.lock() {
        let c = c.get_or_insert_default();
        if c.len() > 1000 {
            c.clear();
        }
        if !c.contains(s) {
            c.insert(s.to_string());
        }
    }
}

/// Whether `s` came from [`tr`], [`trf`] or [`anlam`].
pub fn ceviri_mi(s: &str) -> bool {
    CEVIRILER.lock().is_ok_and(|c| c.as_ref().is_some_and(|c| c.contains(s)))
}

/// The translation of `s`.
pub fn tr(s: &'static str) -> &'static str {
    let c = bacak_dil::tr(s);
    kaydet(c);
    c
}

/// The translation of `s` with its `{}` places filled in.
pub fn trf(s: &'static str, degerler: &[&dyn std::fmt::Display]) -> String {
    let c = bacak_dil::trf(s, degerler);
    kaydet(&c);
    c
}

/// A word with several meanings, `"Kapat|güç"`: the part after `|` only tells
/// translators (and the catalog) which one is meant.
pub fn anlam(s: &'static str) -> &'static str {
    let c = bacak_dil::tr(s);
    if c == s {
        return s.split('|').next().unwrap_or(s);
    }
    kaydet(c);
    c
}

/// `.desktop` keys of an application's name, best first.
pub fn ad_anahtarlari() -> Vec<String> {
    let kod = bacak_dil::etkin();
    let mut v = match kod {
        "pt" => vec!["pt", "pt_PT", "pt_BR"],
        "zh_CN" | "zh_TW" => vec![kod, "zh"],
        _ => vec![kod],
    }
    .into_iter()
    .map(|k| format!("Name[{k}]"))
    .collect::<Vec<_>>();
    v.push("Name".into());
    v
}

/// "Pazar, 27 Aralık": weekday 1 (Monday) – 7, day and month 1 – 12.
pub fn tarih(haftanin_gunu: usize, gun: u32, ay: usize) -> Option<String> {
    let hafta = match haftanin_gunu {
        1 => tr("Pazartesi"),
        2 => tr("Salı"),
        3 => tr("Çarşamba"),
        4 => tr("Perşembe"),
        5 => tr("Cuma"),
        6 => tr("Cumartesi"),
        7 => tr("Pazar"),
        _ => return None,
    };
    // Whole patterns: many languages inflect the month after a day.
    let gun_ay = match ay {
        1 => trf("{} Ocak", &[&gun]),
        2 => trf("{} Şubat", &[&gun]),
        3 => trf("{} Mart", &[&gun]),
        4 => trf("{} Nisan", &[&gun]),
        5 => trf("{} Mayıs", &[&gun]),
        6 => trf("{} Haziran", &[&gun]),
        7 => trf("{} Temmuz", &[&gun]),
        8 => trf("{} Ağustos", &[&gun]),
        9 => trf("{} Eylül", &[&gun]),
        10 => trf("{} Ekim", &[&gun]),
        11 => trf("{} Kasım", &[&gun]),
        12 => trf("{} Aralık", &[&gun]),
        _ => return None,
    };
    Some(trf("{}, {}", &[&hafta, &gun_ay]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn turkish_until_started() {
        assert_eq!(tr("Kapat"), "Kapat");
        assert_eq!(anlam("Kapat|güç"), "Kapat");
        assert_eq!(tarih(7, 27, 12).as_deref(), Some("Pazar, 27 Aralık"));
        assert_eq!(tarih(0, 1, 1), None);
        assert_eq!(ad_anahtarlari(), ["Name[tr]", "Name"]);
        assert!(!yenile() && !ceviri_mi("Kapat"));
    }
}
