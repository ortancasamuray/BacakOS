//! `/proc` okuma yardımcıları: süreç kimliği, ata zinciri, fd bağları.
//! Süreç her an ölebilir; her okuma `Option` döner, yarış hata değildir.

use serde_json::{json, Value};
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Surec {
    pub pid: i32,
    pub ppid: i32,
    /// `comm` (en çok 15 karakter).
    pub ad: String,
    /// `cmdline`, argümanlar boşlukla, en çok 1024 karakter.
    pub komut: String,
    pub argv: Vec<String>,
    /// `/proc/<pid>/exe` hedefi; silinmişse sonunda ` (deleted)` olur.
    pub yol: String,
    pub uid: u32,
    pub tracer: i32,
}

impl Surec {
    pub fn oku(pid: i32) -> Option<Surec> {
        Self::kokten(Path::new("/proc"), pid)
    }

    pub fn kokten(kok: &Path, pid: i32) -> Option<Surec> {
        let d = kok.join(pid.to_string());
        let durum = std::fs::read_to_string(d.join("status")).ok()?;
        let alan = |ad: &str| {
            durum
                .lines()
                .find_map(|s| s.strip_prefix(ad))
                .map(|s| s.trim().to_string())
                .unwrap_or_default()
        };
        let ad = alan("Name:");
        let ppid = alan("PPid:").parse().unwrap_or(0);
        let uid = alan("Uid:").split_whitespace().nth(1).and_then(|s| s.parse().ok()).unwrap_or(u32::MAX);
        let tracer = alan("TracerPid:").parse().unwrap_or(0);
        let ham = std::fs::read(d.join("cmdline")).unwrap_or_default();
        let argv: Vec<String> = ham
            .split(|b| *b == 0)
            .filter(|s| !s.is_empty())
            .take(64)
            .map(|s| String::from_utf8_lossy(s).into_owned())
            .collect();
        let mut komut = argv.join(" ");
        kirp(&mut komut, 1024);
        let yol = std::fs::read_link(d.join("exe")).map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
        Some(Surec { pid, ppid, ad, komut, argv, yol, uid, tracer })
    }

    /// Yolun dosya adı (exe yoksa comm).
    pub fn ikili_adi(&self) -> &str {
        let y = self.yol.trim_end_matches(" (deleted)");
        if y.is_empty() {
            &self.ad
        } else {
            y.rsplit('/').next().unwrap_or(y)
        }
    }

    pub fn silinmis_mi(&self) -> bool {
        self.yol.ends_with(" (deleted)")
    }

    pub fn json(&self) -> Value {
        json!({
            "pid": self.pid, "ppid": self.ppid, "ad": self.ad, "komut": self.komut,
            "yol": self.yol, "uid": self.uid, "kullanici": kullanici_adi(self.uid),
        })
    }
}

/// Ata zinciri (kendisi dahil değil), en yakından uzağa, en çok `derinlik`.
pub fn atalar(pid: i32, derinlik: usize) -> Vec<Surec> {
    let mut sonuc = Vec::new();
    let mut p = Surec::oku(pid).map(|s| s.ppid).unwrap_or(0);
    while p > 1 && sonuc.len() < derinlik {
        let Some(s) = Surec::oku(p) else { break };
        p = s.ppid;
        sonuc.push(s);
    }
    sonuc
}

pub fn agac_json(atalar: &[Surec]) -> Value {
    Value::Array(atalar.iter().map(|s| json!({"pid": s.pid, "ad": s.ad, "yol": s.yol})).collect())
}

/// `/proc/<pid>/fd/<n>` hedefi (`socket:[123]`, `pipe:[45]`, `/dev/pts/1`).
pub fn fd_hedefi(pid: i32, fd: i32) -> Option<String> {
    std::fs::read_link(format!("/proc/{pid}/fd/{fd}")).ok().map(|p| p.to_string_lossy().into_owned())
}

pub fn fd_hedefleri(pid: i32) -> Vec<(i32, String)> {
    let Ok(rd) = std::fs::read_dir(format!("/proc/{pid}/fd")) else { return Vec::new() };
    rd.flatten()
        .filter_map(|e| {
            let n: i32 = e.file_name().to_str()?.parse().ok()?;
            Some((n, std::fs::read_link(e.path()).ok()?.to_string_lossy().into_owned()))
        })
        .collect()
}

pub fn soket_inode(hedef: &str) -> Option<u64> {
    hedef.strip_prefix("socket:[")?.strip_suffix(']')?.parse().ok()
}

/// Ortam değişkeni (yalnız root başkasınınkini okuyabilir).
pub fn ortam(pid: i32, ad: &str) -> Option<String> {
    let ham = std::fs::read(format!("/proc/{pid}/environ")).ok()?;
    let onek = format!("{ad}=");
    ham.split(|b| *b == 0)
        .find_map(|s| s.strip_prefix(onek.as_bytes()))
        .map(|v| String::from_utf8_lossy(v).into_owned())
}

pub fn cocuklar(pid: i32) -> Vec<i32> {
    std::fs::read_to_string(format!("/proc/{pid}/task/{pid}/children"))
        .unwrap_or_default()
        .split_whitespace()
        .filter_map(|s| s.parse().ok())
        .collect()
}

pub fn tum_pidler() -> Vec<i32> {
    let Ok(rd) = std::fs::read_dir("/proc") else { return Vec::new() };
    rd.flatten().filter_map(|e| e.file_name().to_str()?.parse().ok()).collect()
}

pub fn kullanici_adi(uid: u32) -> String {
    passwd_ara(|alan| alan.get(2).and_then(|s| s.parse::<u32>().ok()) == Some(uid))
        .and_then(|a| a.first().cloned())
        .unwrap_or_else(|| uid.to_string())
}

/// `/etc/passwd`'dan uid → ev dizini listesi (insan kullanıcılar: uid ≥ 1000).
pub fn ev_dizinleri() -> Vec<(u32, PathBuf)> {
    let metin = std::fs::read_to_string("/etc/passwd").unwrap_or_default();
    metin
        .lines()
        .filter_map(|s| {
            let a: Vec<&str> = s.split(':').collect();
            let uid: u32 = a.get(2)?.parse().ok()?;
            let ev = a.get(5)?;
            ((1000..60000).contains(&uid) && ev.starts_with("/home/")).then(|| (uid, PathBuf::from(ev)))
        })
        .collect()
}

fn passwd_ara(f: impl Fn(&[String]) -> bool) -> Option<Vec<String>> {
    let metin = std::fs::read_to_string("/etc/passwd").ok()?;
    metin.lines().map(|s| s.split(':').map(str::to_string).collect::<Vec<_>>()).find(|a| f(a))
}

/// `/etc/group`'tan grup kimliği.
pub fn grup_kimligi(ad: &str) -> Option<u32> {
    let metin = std::fs::read_to_string("/etc/group").ok()?;
    metin.lines().find_map(|s| {
        let mut a = s.split(':');
        (a.next()? == ad).then(|| a.nth(1)?.parse().ok())?
    })
}

/// Sürecin birincil + ek grupları (`/proc/<pid>/status` → `Groups:`).
pub fn surec_gruplari(pid: i32) -> Vec<u32> {
    let durum = std::fs::read_to_string(format!("/proc/{pid}/status")).unwrap_or_default();
    let mut g: Vec<u32> = durum
        .lines()
        .find_map(|s| s.strip_prefix("Groups:"))
        .unwrap_or("")
        .split_whitespace()
        .filter_map(|s| s.parse().ok())
        .collect();
    if let Some(gid) = durum
        .lines()
        .find_map(|s| s.strip_prefix("Gid:"))
        .and_then(|s| s.split_whitespace().next())
        .and_then(|s| s.parse().ok())
    {
        g.push(gid);
    }
    g
}

pub fn kirp(s: &mut String, en_cok: usize) {
    if s.len() > en_cok {
        let mut i = en_cok;
        while !s.is_char_boundary(i) {
            i -= 1;
        }
        s.truncate(i);
        s.push('…');
    }
}

pub const KABUKLAR: &[&str] = &["sh", "bash", "dash", "zsh", "ksh", "fish", "ash", "busybox"];
pub const YORUMLAYICILAR: &[&str] =
    &["python", "python3", "perl", "ruby", "php", "node", "lua", "pwsh", "tclsh", "awk", "gawk"];
pub const INDIRICILER: &[&str] = &["curl", "wget", "fetch", "aria2c"];
pub const TARAYICILAR: &[&str] = &[
    "firefox", "firefox-esr", "librewolf", "chromium", "chromium-browser", "chrome",
    "google-chrome", "brave", "brave-browser", "opera", "vivaldi", "ruzgar", "epiphany",
];
pub const GECICI_DIZINLER: &[&str] = &["/tmp/", "/dev/shm/", "/var/tmp/", "/run/user/"];

/// `python3.13` → `python3` gibi sürüm eklerini atar.
pub fn yalin_ad(ad: &str) -> &str {
    let ad = ad.rsplit('/').next().unwrap_or(ad);
    let t = ad.trim_end_matches(|c: char| c.is_ascii_digit() || c == '.');
    if t.is_empty() {
        ad
    } else if ad.starts_with("python3") {
        "python3"
    } else {
        t
    }
}

pub fn kabuk_mu(ad: &str) -> bool {
    KABUKLAR.contains(&yalin_ad(ad))
}
pub fn yorumlayici_mi(ad: &str) -> bool {
    let y = yalin_ad(ad);
    YORUMLAYICILAR.contains(&y) || y == "python"
}
pub fn tarayici_mi(ad: &str) -> bool {
    let y = yalin_ad(ad);
    TARAYICILAR.contains(&y) || ad.contains("chrome") || ad.contains("firefox")
}
pub fn gecici_mi(yol: &str) -> bool {
    GECICI_DIZINLER.iter().any(|d| yol.starts_with(d))
}
pub fn indirme_dizininde_mi(yol: &str) -> bool {
    yol.starts_with("/home/")
        && ["/İndirilenler/", "/Downloads/", "/Indirilenler/"].iter().any(|d| yol.contains(d))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn adlar() {
        assert_eq!(yalin_ad("/usr/bin/python3.13"), "python3");
        assert_eq!(yalin_ad("bash"), "bash");
        assert!(kabuk_mu("/bin/dash"));
        assert!(yorumlayici_mi("perl5.36"));
        assert!(tarayici_mi("firefox-esr"));
        assert!(gecici_mi("/dev/shm/x"));
        assert!(indirme_dizininde_mi("/home/a/İndirilenler/x.sh"));
        assert_eq!(soket_inode("socket:[1234]"), Some(1234));
        let mut s = "çççç".to_string();
        kirp(&mut s, 3);
        assert_eq!(s, "ç…");
    }

    #[test]
    fn kendi_surecimizi_okur() {
        let s = Surec::oku(std::process::id() as i32).unwrap();
        assert!(s.ppid > 0);
        assert!(!s.ad.is_empty());
    }
}
