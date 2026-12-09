//! Kullanıcı ayarları: `$XDG_CONFIG_HOME/yazit/ayarlar` (anahtar=değer satırları).
//!
//! Araç çubuğunun yeri: BacakOS'ta (dokunmatik tahta, ekran klavyesi)
//! varsayılan alttadır; başka masaüstlerinde alışıldığı gibi üstte.
//! Görüntüle sekmesinin seçimleri de burada saklanır.

use std::path::PathBuf;

const CUBUK: &str = "arac-cubugu";

fn dosya() -> Option<PathBuf> {
    yol("ayarlar")
}

/// Ayar klasöründeki bir dosya (`$XDG_CONFIG_HOME/yazit/<ad>`).
pub fn yol(ad: &str) -> Option<PathBuf> {
    let kok = std::env::var_os("XDG_CONFIG_HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))?;
    Some(kok.join("yazit").join(ad))
}

/// BacakOS oturumunda mıyız: compositor'ın Wayland soketi ya da sürüm dosyası.
fn bacakos_mu() -> bool {
    std::env::var("WAYLAND_DISPLAY").is_ok_and(|v| v.starts_with("wayland-bacak"))
        || std::path::Path::new("/etc/bacakos-surum").exists()
}

fn deger_bul(metin: &str, anahtar: &str) -> Option<String> {
    metin.lines().find_map(|satir| {
        let (a, d) = satir.split_once('=')?;
        (a.trim() == anahtar).then(|| d.trim().to_string())
    })
}

/// Metindeki ayara göre çubuk altta mı; ayar yoksa `None`.
fn cozumle(metin: &str) -> Option<bool> {
    match deger_bul(metin, CUBUK)?.as_str() {
        "alt" => Some(true),
        "ust" | "üst" => Some(false),
        _ => None,
    }
}

pub fn oku(anahtar: &str) -> Option<String> {
    deger_bul(&std::fs::read_to_string(dosya()?).ok()?, anahtar)
}

/// Açık/kapalı ayarı (yoksa `varsayilan`).
pub fn bayrak(anahtar: &str, varsayilan: bool) -> bool {
    match oku(anahtar).as_deref() {
        Some("1" | "evet") => true,
        Some("0" | "hayir") => false,
        _ => varsayilan,
    }
}

pub fn yaz(anahtar: &str, deger: &str) -> std::io::Result<()> {
    let Some(d) = dosya() else { return Ok(()) };
    let eski = std::fs::read_to_string(&d).unwrap_or_default();
    let mut satirlar: Vec<String> = eski
        .lines()
        .filter(|s| s.split_once('=').is_none_or(|(a, _)| a.trim() != anahtar))
        .map(str::to_owned)
        .collect();
    satirlar.push(format!("{anahtar}={deger}"));
    if let Some(ust) = d.parent() {
        std::fs::create_dir_all(ust)?;
    }
    std::fs::write(&d, satirlar.join("\n") + "\n")
}

pub fn cubuk_altta() -> bool {
    dosya()
        .and_then(|d| std::fs::read_to_string(d).ok())
        .and_then(|m| cozumle(&m))
        .unwrap_or_else(bacakos_mu)
}

pub fn cubuk_kaydet(altta: bool) -> std::io::Result<()> {
    yaz(CUBUK, if altta { "alt" } else { "ust" })
}

#[cfg(test)]
mod tests {
    use super::{cozumle, deger_bul};

    #[test]
    fn ayar_okuma() {
        assert_eq!(cozumle("arac-cubugu=alt\n"), Some(true));
        assert_eq!(cozumle("x=1\n arac-cubugu = ust \n"), Some(false));
        assert_eq!(cozumle("arac-cubugu=yan"), None);
        assert_eq!(cozumle(""), None);
        assert_eq!(deger_bul("tema=koyu\ncetvel=1\n", "cetvel").as_deref(), Some("1"));
    }
}
