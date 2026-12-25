//! Translations shared by every BacakOS application.
//!
//! The source language is Turkish: a string is looked up by its Turkish text
//! and shown as it is when there is no translation. Each application embeds
//! its gettext catalogs (`lang/<code>/LC_MESSAGES/<app>.po`, written by
//! `araclar/dil.py`) and calls [`baslat`] once at start-up.
//!
//! The chosen language is one setting for all applications
//! (`~/.config/bacak/dil`); without it the system language is used.

#[cfg(feature = "yazi")]
pub mod yazi;

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{OnceLock, RwLock};

/// `(code, .po text)` of every bundled language; Turkish has none.
pub type Kataloglar = &'static [(&'static str, &'static str)];

/// Code and native name of every supported language, in display order.
pub const DILLER: [(&str, &str); 27] = [
    ("tr", "Türkçe"),
    ("en", "English"),
    ("ar", "العربية"),
    ("ca", "Català"),
    ("cs", "Čeština"),
    ("de", "Deutsch"),
    ("es", "Español"),
    ("eu", "Euskara"),
    ("fr", "Français"),
    ("gl", "Galego"),
    ("hi", "हिन्दी"),
    ("hu", "Magyar"),
    ("it", "Italiano"),
    ("kn", "ಕನ್ನಡ"),
    ("ko", "한국어"),
    ("ml", "മലയാളം"),
    ("nl", "Nederlands"),
    ("oc", "Occitan"),
    ("pl", "Polski"),
    ("pt", "Português"),
    ("ro", "Română"),
    ("ru", "Русский"),
    ("sv", "Svenska"),
    ("uk", "Українська"),
    ("vi", "Tiếng Việt"),
    ("zh_CN", "简体中文"),
    ("zh_TW", "繁體中文"),
];

type Katalog = HashMap<String, &'static str>;

struct Durum {
    kod: &'static str,
    katalog: Option<&'static Katalog>,
}

static KATALOGLAR: OnceLock<Kataloglar> = OnceLock::new();
static ETKIN: RwLock<Durum> = RwLock::new(Durum { kod: "tr", katalog: None });
static SURUM: AtomicU32 = AtomicU32::new(0);

/// Loads the saved (or system) language. Until this is called every string
/// stays Turkish, which is what the tests rely on.
pub fn baslat(kataloglar: Kataloglar) {
    let _ = KATALOGLAR.set(kataloglar);
    uygula(&secili());
}

/// Like [`baslat`], but in the language of `yerel` (`de_DE.UTF-8`, `zh_TW`,
/// a code of [`DILLER`]) without reading or saving the user's choice: for the
/// login screen and the installer. May be called again to switch.
pub fn kullan(kataloglar: Kataloglar, yerel: &str) {
    let _ = KATALOGLAR.set(kataloglar);
    uygula(yerelden(yerel));
}

/// The saved setting: `""` follows the system, otherwise a code of [`DILLER`].
pub fn secili() -> String {
    ayar_yolu()
        .and_then(|y| std::fs::read_to_string(y).ok())
        .map(|s| s.trim().to_string())
        .filter(|s| DILLER.iter().any(|(k, _)| k == s))
        .unwrap_or_default()
}

/// Switches this application to `kod` (`""`: the system language) and saves
/// the choice for all of them.
pub fn sec(kod: &str) {
    if let Some(yol) = ayar_yolu() {
        let sonuc = yol.parent().map_or(Ok(()), std::fs::create_dir_all).and_then(|()| std::fs::write(&yol, format!("{kod}\n")));
        if let Err(e) = sonuc {
            eprintln!("bacak-dil: dil ayarı yazılamadı: {e}");
        }
    }
    uygula(kod);
}

/// The next (or previous) language after the active one, for "‹ ›" pickers.
pub fn komsu(ileri: bool) -> &'static str {
    let n = DILLER.len();
    let i = DILLER.iter().position(|(k, _)| *k == etkin()).unwrap_or(0);
    DILLER[(i + if ileri { 1 } else { n - 1 }) % n].0
}

/// Code of the language in use.
pub fn etkin() -> &'static str {
    ETKIN.read().map_or("tr", |d| d.kod)
}

/// Native name of the language in use.
pub fn etkin_ad() -> &'static str {
    let kod = etkin();
    DILLER.iter().find(|(k, _)| *k == kod).map_or("Türkçe", |(_, ad)| ad)
}

/// Changes whenever the language does; caches of drawn text compare it.
pub fn surum() -> u32 {
    SURUM.load(Ordering::Relaxed)
}

/// Whether the language is written right to left.
pub fn sagdan_sola() -> bool {
    etkin() == "ar"
}

fn ayar_yolu() -> Option<PathBuf> {
    let kok = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| Some(PathBuf::from(std::env::var_os("HOME")?).join(".config")))?;
    Some(kok.join("bacak/dil"))
}

fn uygula(ayar: &str) {
    let kod = if ayar.is_empty() { sistem_dili() } else { bilinen(ayar) };
    let katalog = KATALOGLAR.get().and_then(|hepsi| {
        static OKUNAN: RwLock<Vec<(&'static str, &'static Katalog)>> = RwLock::new(Vec::new());
        if let Some((_, k)) = OKUNAN.read().ok()?.iter().find(|(k, _)| *k == kod) {
            return Some(*k);
        }
        let (ad, po) = hepsi.iter().find(|(k, _)| *k == kod)?;
        // Kept for the life of the program: `tr` hands out `&'static str`s.
        let k: &'static Katalog = Box::leak(Box::new(po_oku(po)));
        OKUNAN.write().ok()?.push((ad, k));
        Some(k)
    });
    if let Ok(mut d) = ETKIN.write() {
        *d = Durum { kod, katalog };
    }
    SURUM.fetch_add(1, Ordering::Relaxed);
}

/// A supported code, or English for an unknown language.
fn bilinen(kod: &str) -> &'static str {
    DILLER.iter().find(|(k, _)| *k == kod).map_or("en", |(k, _)| k)
}

/// Language of the session; Turkish when none is set (`C`, `POSIX`).
fn sistem_dili() -> &'static str {
    ["LANGUAGE", "LC_ALL", "LC_MESSAGES", "LANG"]
        .iter()
        .filter_map(|v| std::env::var(v).ok())
        .find(|v| !v.is_empty())
        .map_or("tr", |v| yerelden(&v))
}

/// `"pt_BR.UTF-8:pt"` → `"pt"`; Chinese keeps its script.
pub fn yerelden(yerel: &str) -> &'static str {
    let taban = yerel.split([':', '.', '@']).next().unwrap_or_default();
    let mut parca = taban.split(['_', '-']);
    let dil = parca.next().unwrap_or_default().to_lowercase();
    let bolge = parca.next().unwrap_or_default().to_uppercase();
    match dil.as_str() {
        "" | "c" | "posix" => "tr",
        "zh" if matches!(bolge.as_str(), "TW" | "HK" | "MO" | "HANT") => "zh_TW",
        "zh" => "zh_CN",
        d => bilinen(d),
    }
}

/// The translation of `s`, or `s` itself.
pub fn tr(s: &str) -> &str {
    let Ok(d) = ETKIN.read() else { return s };
    match d.katalog {
        Some(k) => k.get(s).copied().unwrap_or(s),
        None => s,
    }
}

/// Translates `s`, then fills its `{}` places in order; a translation may
/// use `{0}`, `{1}`… to put them in another order.
pub fn trf(s: &str, degerler: &[&dyn std::fmt::Display]) -> String {
    let cikti = doldur(tr(s), degerler);
    #[cfg(feature = "yazi")]
    kaynak_yaz(&cikti, || doldur(s, degerler));
    cikti
}

/// Like [`trf`], but values that are themselves catalog entries (names from
/// a table, for example) are translated too. Not for text the user typed.
pub fn trt(s: &str, degerler: &[&dyn std::fmt::Display]) -> String {
    let yazilar: Vec<String> = degerler.iter().map(|d| d.to_string()).collect();
    let ceviriler: Vec<&str> = yazilar.iter().map(|y| tr(y)).collect();
    let v: Vec<&dyn std::fmt::Display> = ceviriler.iter().map(|c| c as &dyn std::fmt::Display).collect();
    let cikti = doldur(tr(s), &v);
    #[cfg(feature = "yazi")]
    kaynak_yaz(&cikti, || doldur(s, degerler));
    cikti
}

#[cfg(feature = "yazi")]
thread_local! {
    /// Turkish text behind each formatted translation: self-drawn layouts
    /// were made for its width (see `yazi::Yazici::hazirla`).
    static KAYNAK: std::cell::RefCell<HashMap<String, String>> = std::cell::RefCell::default();
}

#[cfg(feature = "yazi")]
fn kaynak_yaz(cikti: &str, kaynak: impl FnOnce() -> String) {
    if etkin() == "tr" {
        return;
    }
    KAYNAK.with_borrow_mut(|k| {
        if k.len() > 2000 {
            k.clear();
        }
        if !k.contains_key(cikti) {
            k.insert(cikti.to_string(), kaynak());
        }
    });
}

/// Translates a finished Turkish message that came from another process (a
/// system service, a privileged helper): found as a whole, or by matching it
/// against the catalog's `{}` patterns.
pub fn cozumle(s: &str) -> String {
    let ceviri = tr(s);
    if ceviri != s {
        return ceviri.to_string();
    }
    let Some(k) = ETKIN.read().ok().and_then(|d| d.katalog) else { return s.to_string() };
    k.iter()
        .filter(|(kalip, _)| kalip.contains("{}"))
        .filter_map(|(kalip, c)| Some((kalip.len(), eslestir(kalip, s)?, c)))
        .max_by_key(|(uzunluk, ..)| *uzunluk)
        .map_or_else(
            || s.to_string(),
            |(_, d, c)| {
                let d: Vec<String> = d.into_iter().map(|d| tr(d).to_string()).collect();
                doldur(c, &d.iter().map(|d| d as &dyn std::fmt::Display).collect::<Vec<_>>())
            },
        )
}

/// What stands for each `{}` of `kalip` in `s`; `None` if it doesn't fit.
fn eslestir<'a>(kalip: &str, s: &'a str) -> Option<Vec<&'a str>> {
    let parcalar: Vec<&str> = kalip.split("{}").collect();
    if parcalar.iter().filter(|p| p.chars().any(char::is_alphabetic)).count() == 0 {
        return None;
    }
    let (ilk, kalan) = parcalar.split_first()?;
    let mut s = s.strip_prefix(ilk)?;
    let mut v = Vec::new();
    for (i, p) in kalan.iter().enumerate() {
        let yer = if i + 1 == kalan.len() { s.ends_with(p).then(|| s.len() - p.len())? } else { s.find(p)? };
        v.push(&s[..yer]);
        s = &s[yer + p.len()..];
    }
    Some(v)
}

fn doldur(kalip: &str, degerler: &[&dyn std::fmt::Display]) -> String {
    use std::fmt::Write;
    let mut cikti = String::with_capacity(kalip.len() + 16);
    let mut kalan = kalip;
    let mut sira = 0;
    while let Some(i) = kalan.find(['{', '}']) {
        cikti.push_str(&kalan[..i]);
        let imlec = &kalan[i..];
        if imlec.starts_with("{{") || imlec.starts_with("}}") {
            cikti.push_str(&imlec[..1]);
            kalan = &imlec[2..];
            continue;
        }
        let son = imlec.find('}').filter(|_| imlec.starts_with('{'));
        let yer = son.map(|j| &imlec[1..j]);
        let n = match yer {
            Some("") => {
                sira += 1;
                Some(sira - 1)
            }
            Some(y) => y.parse::<usize>().ok(),
            None => None,
        };
        match (n, son) {
            (Some(n), Some(j)) => {
                if let Some(d) = degerler.get(n) {
                    let _ = write!(cikti, "{d}");
                }
                kalan = &imlec[j + 1..];
            }
            _ => {
                cikti.push_str(&imlec[..1]);
                kalan = &imlec[1..];
            }
        }
    }
    cikti.push_str(kalan);
    cikti
}

/// Minimal .po reader: msgid/msgstr with continuation lines; no plurals or
/// contexts. Untranslated entries are left out.
pub fn po_oku(po: &str) -> HashMap<String, &'static str> {
    fn coz(s: &str, cikti: &mut String) {
        let s = s.trim();
        let s = s.strip_prefix('"').and_then(|s| s.strip_suffix('"')).unwrap_or(s);
        let mut c = s.chars();
        while let Some(h) = c.next() {
            match h {
                '\\' => match c.next() {
                    Some('n') => cikti.push('\n'),
                    Some('t') => cikti.push('\t'),
                    Some(o) => cikti.push(o),
                    None => {}
                },
                h => cikti.push(h),
            }
        }
    }
    let mut k = HashMap::new();
    let (mut id, mut ceviri) = (String::new(), String::new());
    let mut ceviride = false;
    let mut bitir = |id: &mut String, ceviri: &mut String| {
        let (i, c) = (std::mem::take(id), std::mem::take(ceviri));
        if !i.is_empty() && !c.is_empty() {
            k.insert(i, &*Box::leak(c.into_boxed_str()));
        }
    };
    for satir in po.lines().map(str::trim) {
        if let Some(s) = satir.strip_prefix("msgid ") {
            bitir(&mut id, &mut ceviri);
            coz(s, &mut id);
            ceviride = false;
        } else if let Some(s) = satir.strip_prefix("msgstr ") {
            coz(s, &mut ceviri);
            ceviride = true;
        } else if satir.starts_with('"') {
            coz(satir, if ceviride { &mut ceviri } else { &mut id });
        }
    }
    bitir(&mut id, &mut ceviri);
    k
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn po_okunur() {
        let k = po_oku("msgid \"\"\nmsgstr \"Content-Type: x\\n\"\n\nmsgid \"Merhaba {}\"\nmsgstr \"\"\n\"Hello {}\"\n\nmsgid \"a \\\"q\\\"\"\nmsgstr \"b\\nc\"\n\nmsgid \"yok\"\nmsgstr \"\"\n");
        assert_eq!(k["Merhaba {}"], "Hello {}");
        assert_eq!(k["a \"q\""], "b\nc");
        assert_eq!(k.len(), 2);
    }

    #[test]
    fn yerler_doldurulur() {
        assert_eq!(doldur("{} / {}", &[&1, &"x"]), "1 / x");
        assert_eq!(doldur("{1}: {0}", &[&1, &"x"]), "x: 1");
        assert_eq!(doldur("{{{}}} %{a}", &[&2.5]), "{2.5} %{a}");
        assert_eq!(doldur("eksik {} {}", &[&1]), "eksik 1 ");
    }

    #[test]
    fn hazir_ileti_eslesir() {
        assert_eq!(eslestir("{} okunamadı: {}", "a.deb okunamadı: izin yok"), Some(vec!["a.deb", "izin yok"]));
        assert_eq!(eslestir("Geçersiz istek: {}", "başka"), None);
        assert_eq!(eslestir("{} ({})", "x (y)"), None);
        assert_eq!(cozumle("a.deb okunamadı"), "a.deb okunamadı");
    }

    #[test]
    fn tablo_degerleri() {
        assert_eq!(trt("{} KAZANDI! {}", &[&"1. OYUNCU", &4]), "1. OYUNCU KAZANDI! 4");
    }

    #[test]
    fn yerel_kodlari() {
        for (y, k) in [("tr_TR.UTF-8", "tr"), ("pt_BR.UTF-8:pt", "pt"), ("zh_HK", "zh_TW"), ("zh_CN.UTF-8", "zh_CN"), ("de_DE@euro", "de"), ("C.UTF-8", "tr"), ("fi_FI", "en")] {
            assert_eq!(yerelden(y), k, "{y}");
        }
    }

    #[test]
    fn baslatilmadan_turkce() {
        assert_eq!(tr("Kapat"), "Kapat");
        assert_eq!(trf("Sürüm {}", &[&3]), "Sürüm 3");
    }
}
