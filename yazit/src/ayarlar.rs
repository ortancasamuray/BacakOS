//! Kullanıcı ayarları: `$XDG_CONFIG_HOME/yazit/ayarlar` (anahtar=değer satırları).
//!
//! Şimdilik tek ayar var: araç çubuğunun yeri. BacakOS'ta (dokunmatik tahta,
//! ekran klavyesi) varsayılan alttadır; başka masaüstlerinde alışıldığı gibi üstte.

use std::path::PathBuf;

const ANAHTAR: &str = "arac-cubugu";

fn dosya() -> Option<PathBuf> {
    let kok = std::env::var_os("XDG_CONFIG_HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))?;
    Some(kok.join("yazit").join("ayarlar"))
}

/// BacakOS oturumunda mıyız: compositor'ın Wayland soketi ya da sürüm dosyası.
fn bacakos_mu() -> bool {
    std::env::var("WAYLAND_DISPLAY").is_ok_and(|v| v.starts_with("wayland-bacak"))
        || std::path::Path::new("/etc/bacakos-surum").exists()
}

/// Metindeki ayara göre çubuk altta mı; ayar yoksa `None`.
fn cozumle(metin: &str) -> Option<bool> {
    metin.lines().find_map(|satir| {
        let (a, d) = satir.split_once('=')?;
        if a.trim() != ANAHTAR {
            return None;
        }
        match d.trim() {
            "alt" => Some(true),
            "ust" | "üst" => Some(false),
            _ => None,
        }
    })
}

pub fn cubuk_altta() -> bool {
    dosya()
        .and_then(|d| std::fs::read_to_string(d).ok())
        .and_then(|m| cozumle(&m))
        .unwrap_or_else(bacakos_mu)
}

pub fn cubuk_kaydet(altta: bool) -> std::io::Result<()> {
    let Some(d) = dosya() else { return Ok(()) };
    let eski = std::fs::read_to_string(&d).unwrap_or_default();
    let mut satirlar: Vec<String> = eski
        .lines()
        .filter(|s| s.split_once('=').is_none_or(|(a, _)| a.trim() != ANAHTAR))
        .map(str::to_owned)
        .collect();
    satirlar.push(format!("{ANAHTAR}={}", if altta { "alt" } else { "ust" }));
    if let Some(ust) = d.parent() {
        std::fs::create_dir_all(ust)?;
    }
    std::fs::write(&d, satirlar.join("\n") + "\n")
}

#[cfg(test)]
mod tests {
    use super::cozumle;

    #[test]
    fn ayar_okuma() {
        assert_eq!(cozumle("arac-cubugu=alt\n"), Some(true));
        assert_eq!(cozumle("x=1\n arac-cubugu = ust \n"), Some(false));
        assert_eq!(cozumle("arac-cubugu=yan"), None);
        assert_eq!(cozumle(""), None);
    }
}
