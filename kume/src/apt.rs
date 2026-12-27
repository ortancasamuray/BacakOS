//! APT sorguları (yetkisiz): simülasyon (`apt-get -s`), aday sürüm, bekleyen
//! güncellemeler ve dpkg kilidinin sahibi. Değişiklik yapan her şey
//! `kume-yardimci` üzerinden gider.

use bacak_sdk::dil::{tr, trf};
use std::process::Command;

/// `apt-get -s` çıktısından çıkan plan.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Plan {
    /// (ad, yeni sürüm)
    pub kurulacak: Vec<(String, String)>,
    /// (ad, eski, yeni)
    pub yukseltilecek: Vec<(String, String, String)>,
    /// (ad, sürüm)
    pub kaldirilacak: Vec<(String, String)>,
}

impl Plan {
    pub fn bos_mu(&self) -> bool {
        self.kurulacak.is_empty() && self.yukseltilecek.is_empty() && self.kaldirilacak.is_empty()
    }
    /// İndirilecek ya da değişecek tüm paket adları.
    pub fn indirilecek(&self) -> impl Iterator<Item = &str> {
        self.kurulacak.iter().map(|(a, _)| a.as_str()).chain(self.yukseltilecek.iter().map(|(a, _, _)| a.as_str()))
    }
}

/// Simülasyonun eylemi.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Eylem {
    Kur,
    Kaldir,
    Yukselt,
    TumunuYukselt,
}

/// apt-get'i yerelleştirmesiz, etkileşimsiz çalıştırmak için ortam.
pub fn apt_ortami(c: &mut Command) -> &mut Command {
    c.env("LC_ALL", "C.UTF-8").env("LANGUAGE", "C").env("DEBIAN_FRONTEND", "noninteractive").env("APT_LISTCHANGES_FRONTEND", "none")
}

/// `apt-get -s` argümanları (yardımcı da gerçek işte aynılarını kullanır).
pub fn argumanlar(e: &Eylem, paketler: &[String]) -> Vec<String> {
    let mut a: Vec<String> = match e {
        Eylem::Kur => vec!["install".into()],
        Eylem::Kaldir => vec!["remove".into()],
        Eylem::Yukselt => vec!["install".into(), "--only-upgrade".into()],
        Eylem::TumunuYukselt => vec!["upgrade".into(), "--with-new-pkgs".into()],
    };
    a.extend(paketler.iter().cloned());
    a
}

/// Yetkisiz simülasyon. Hata: apt'nin "E:" satırları (Türkçeleştirilmiş).
pub fn simule(e: &Eylem, paketler: &[String]) -> Result<Plan, String> {
    let cikti = apt_ortami(Command::new("apt-get").args(["-s", "-q", "-o", "Debug::NoLocking=1"]).args(argumanlar(e, paketler)))
        .output()
        .map_err(|e| trf("apt-get çalıştırılamadı: {}", &[&e]))?;
    let out = String::from_utf8_lossy(&cikti.stdout);
    let err = String::from_utf8_lossy(&cikti.stderr);
    if !cikti.status.success() {
        return Err(hata_metni(&format!("{out}\n{err}")));
    }
    Ok(plan_oku(&out))
}

pub fn plan_oku(out: &str) -> Plan {
    let mut p = Plan::default();
    for satir in out.lines() {
        // Inst ad [eski] (yeni depo [mimari])
        // Remv ad [sürüm]
        if let Some(r) = satir.strip_prefix("Inst ") {
            let ad = r.split_whitespace().next().unwrap_or("").to_string();
            let eski = r.split_once('[').and_then(|(_, x)| x.split_once(']')).map(|(v, _)| v.to_string());
            let yeni = r.split_once('(').map(|(_, x)| x.split_whitespace().next().unwrap_or("").to_string()).unwrap_or_default();
            match eski {
                Some(e) if !r.trim_start_matches(&ad).trim_start().starts_with('(') => p.yukseltilecek.push((ad, e, yeni)),
                _ => p.kurulacak.push((ad, yeni)),
            }
        } else if let Some(r) = satir.strip_prefix("Remv ") {
            let ad = r.split_whitespace().next().unwrap_or("").to_string();
            let s = r.split_once('[').and_then(|(_, x)| x.split_once(']')).map(|(v, _)| v.to_string()).unwrap_or_default();
            p.kaldirilacak.push((ad, s));
        }
    }
    p
}

/// apt hata çıktısından kullanıcıya gösterilecek kısa Türkçe metin.
pub fn hata_metni(cikti: &str) -> String {
    let c = cikti;
    if c.contains("Could not get lock") || c.contains("Unable to acquire the dpkg frontend lock") || c.contains("is held by process") {
        return tr("Başka bir paket işlemi sürüyor (dpkg kilitli). Bitince yeniden deneyin.").into();
    }
    if c.contains("Unable to locate package") || c.contains("has no installation candidate") {
        return tr("Paket depoda bulunamadı. Paket listesini yenileyip yeniden deneyin.").into();
    }
    if c.contains("unmet dependencies") || c.contains("Unmet dependencies") {
        let ayrinti: Vec<&str> = c.lines().filter(|l| l.contains("Depends:") || l.contains("Conflicts:") || l.contains("Breaks:")).take(3).map(str::trim).collect();
        return trf("Bağımlılıklar karşılanamıyor.{}", &[&(if ayrinti.is_empty() { String::new() } else { format!("\n{}", ayrinti.join("\n")) })]);
    }
    if c.contains("You don't have enough free space") || c.contains("No space left on device") {
        return tr("Diskte yeterli boş yer yok.").into();
    }
    if c.contains("Failed to fetch") || c.contains("Temporary failure resolving") || c.contains("Could not resolve") || c.contains("Connection failed") {
        return tr("Paketler indirilemedi: ağ bağlantısını denetleyin.").into();
    }
    if c.contains("dpkg was interrupted") {
        return tr("Önceki bir kurulum yarım kalmış. Önce onarım gerekiyor (dpkg --configure -a).").into();
    }
    if c.contains("not a valid DEB package") || c.contains("is not a Debian format archive") {
        return tr("Dosya geçerli bir .deb paketi değil.").into();
    }
    if c.contains("Essential packages") || c.contains("removing essential system-critical packages") {
        return tr("Bu işlem temel sistem paketlerini kaldırırdı; engellendi.").into();
    }
    c.lines()
        .rev()
        .find(|l| l.starts_with("E: "))
        .map(|l| l.trim_start_matches("E: ").to_string())
        .unwrap_or_else(|| c.lines().rev().find(|l| !l.trim().is_empty()).unwrap_or(tr("Bilinmeyen hata")).trim().to_string())
}

/// Bekleyen güncellemeler: (ad, eski, yeni).
pub fn guncellenebilir() -> Vec<(String, String, String)> {
    match simule(&Eylem::TumunuYukselt, &[]) {
        Ok(p) => p.yukseltilecek,
        Err(_) => Vec::new(),
    }
}

/// `apt-cache policy` → (kurulu, aday). "(none)" boş döner.
pub fn surumler(paket: &str) -> (String, String) {
    let Ok(o) = apt_ortami(Command::new("apt-cache").args(["policy", "--", paket])).output() else {
        return Default::default();
    };
    let s = String::from_utf8_lossy(&o.stdout);
    let al = |k: &str| {
        s.lines()
            .find_map(|l| l.trim().strip_prefix(k))
            .map(|v| v.trim().to_string())
            .filter(|v| v != "(none)")
            .unwrap_or_default()
    };
    (al("Installed:"), al("Candidate:"))
}

/// dpkg/apt kilit dosyaları.
pub const KILITLER: [&str; 4] = ["/var/lib/dpkg/lock-frontend", "/var/lib/dpkg/lock", "/var/cache/apt/archives/lock", "/var/lib/apt/lists/lock"];

/// Kilitlerden birini tutan süreç (pid, ad). Yetkisiz çalışır: /proc/locks'ta
/// kilit dosyalarının aygıt:düğüm numarası aranır.
pub fn kilit_sahibi() -> Option<(u32, String)> {
    use std::os::unix::fs::MetadataExt;
    let hedefler: Vec<String> = KILITLER
        .iter()
        .filter_map(|y| std::fs::metadata(y).ok())
        .map(|m| {
            let d = m.dev();
            format!("{:02x}:{:02x}:{}", libc::major(d), libc::minor(d), m.ino())
        })
        .collect();
    let locks = std::fs::read_to_string("/proc/locks").ok()?;
    for satir in locks.lines() {
        let a: Vec<&str> = satir.split_whitespace().collect();
        // "1: POSIX  ADVISORY  WRITE 1234 08:02:131075 0 EOF"; "->" ile başlayanlar bekleyenler.
        if a.get(1) == Some(&"->") || a.len() < 6 {
            continue;
        }
        if hedefler.iter().any(|h| h == a[5]) {
            let pid: u32 = a[4].parse().ok()?;
            let ad = std::fs::read_to_string(format!("/proc/{pid}/comm")).unwrap_or_default().trim().to_string();
            return Some((pid, ad));
        }
    }
    None
}

/// Paket adı (isteğe bağlı :mimari) Debian kurallarına uyuyor mu.
pub fn paket_adi_gecerli(s: &str) -> bool {
    let (ad, mimari) = s.split_once(':').unwrap_or((s, ""));
    let b = ad.as_bytes();
    b.len() >= 2
        && b.len() <= 128
        && (b[0].is_ascii_lowercase() || b[0].is_ascii_digit())
        && b.iter().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, b'+' | b'-' | b'.'))
        && mimari.bytes().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-')
}

#[cfg(test)]
mod testler {
    use super::*;

    #[test]
    fn plan() {
        let o = "NOTE: This is only a simulation!\nInst libfoo1 (1.2-1 Debian:13/stable [amd64])\nInst bar [2.0-1] (2.1-1 Debian:13/stable [amd64]) []\nConf libfoo1 (1.2-1 Debian:13/stable [amd64])\nRemv baz [0.9-3]\n";
        let p = plan_oku(o);
        assert_eq!(p.kurulacak, vec![("libfoo1".into(), "1.2-1".into())]);
        assert_eq!(p.yukseltilecek, vec![("bar".into(), "2.0-1".into(), "2.1-1".into())]);
        assert_eq!(p.kaldirilacak, vec![("baz".into(), "0.9-3".into())]);
    }

    #[test]
    fn adlar() {
        assert!(paket_adi_gecerli("libc6"));
        assert!(paket_adi_gecerli("g++-14"));
        assert!(paket_adi_gecerli("wine32:i386"));
        assert!(!paket_adi_gecerli("-o"));
        assert!(!paket_adi_gecerli("a;rm"));
        assert!(!paket_adi_gecerli("Büyük"));
        assert!(!paket_adi_gecerli("x"));
    }

    #[test]
    fn hatalar() {
        assert!(hata_metni("E: Could not get lock /var/lib/dpkg/lock-frontend").contains("kilitli"));
        assert_eq!(hata_metni("W: x\nE: Something odd"), "Something odd");
    }
}
