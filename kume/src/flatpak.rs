//! Flatpak: kurulu uygulamalar, güncellemeler, izinler. İşlemler kullanıcı
//! olarak `flatpak` ile yapılır (sistem kurulumunda flatpak kendi Polkit
//! iznini ister).

use std::collections::HashMap;
use std::path::PathBuf;
use std::process::Command;

pub fn mimari() -> &'static str {
    match std::env::consts::ARCH {
        "x86_64" => "x86_64",
        "aarch64" => "aarch64",
        a => a,
    }
}

/// (uzak depo, appstream dizini): sistem ve kullanıcı kurulumları.
pub fn appstream_dizinleri() -> Vec<(String, PathBuf)> {
    let mut v = Vec::new();
    let mut kokler = vec![PathBuf::from("/var/lib/flatpak/appstream")];
    if let Some(h) = std::env::var_os("HOME") {
        kokler.push(PathBuf::from(h).join(".local/share/flatpak/appstream"));
    }
    for k in kokler {
        let Ok(rd) = std::fs::read_dir(&k) else { continue };
        for e in rd.flatten() {
            let uzak = e.file_name().to_string_lossy().into_owned();
            let d = e.path().join(mimari()).join("active");
            if d.join("appstream.xml.gz").exists() || d.join("appstream.xml").exists() {
                if !v.iter().any(|(u, _): &(String, PathBuf)| u == &uzak) {
                    v.push((uzak, d));
                }
            }
        }
    }
    v
}

/// Kurulu uygulamalar: kimlik → (sürüm, uzak depo).
pub fn kurulu() -> HashMap<String, (String, String)> {
    let mut m = HashMap::new();
    if !crate::komut_var("flatpak") {
        return m;
    }
    let Ok(o) = Command::new("flatpak").args(["list", "--app", "--columns=application,version,origin"]).output() else { return m };
    for satir in String::from_utf8_lossy(&o.stdout).lines() {
        let a: Vec<&str> = satir.split('\t').collect();
        if let Some(k) = a.first().filter(|k| !k.is_empty()) {
            m.insert(k.to_string(), (a.get(1).unwrap_or(&"").to_string(), a.get(2).unwrap_or(&"").to_string()));
        }
    }
    m
}

/// Güncellemesi olanlar: (kimlik, yeni sürüm). Ağ gerektirir.
pub fn guncellemeler() -> Vec<(String, String)> {
    let Ok(o) = Command::new("flatpak").args(["remote-ls", "--updates", "--app", "--columns=application,version"]).output() else {
        return Vec::new();
    };
    String::from_utf8_lossy(&o.stdout)
        .lines()
        .filter_map(|l| {
            let mut a = l.split('\t');
            let k = a.next()?.trim();
            (!k.is_empty()).then(|| (k.to_string(), a.next().unwrap_or("").trim().to_string()))
        })
        .collect()
}

/// İzin özeti (Türkçe satırlar): kurulu uygulama için `flatpak info`,
/// değilse önbellekteki uzak meta veri.
pub fn izinler(kimlik: &str, uzak: &str, kurulu: bool) -> Vec<String> {
    let o = if kurulu {
        Command::new("flatpak").args(["info", "--show-permissions", kimlik]).output()
    } else {
        Command::new("flatpak").args(["remote-info", "--show-metadata", uzak, kimlik]).output()
    };
    let Ok(o) = o else { return Vec::new() };
    izin_ozeti(&String::from_utf8_lossy(&o.stdout))
}

pub fn izin_ozeti(meta: &str) -> Vec<String> {
    let mut v = Vec::new();
    let mut bolum = "";
    for satir in meta.lines() {
        let s = satir.trim();
        if s.starts_with('[') {
            bolum = s;
            continue;
        }
        if bolum != "[Context]" {
            if bolum == "[Session Bus Policy]" && s.starts_with("org.freedesktop.Flatpak=talk") {
                v.push("Sandbox dışında komut çalıştırabilir".into());
            }
            continue;
        }
        let Some((k, deger)) = s.split_once('=') else { continue };
        for d in deger.split(';').filter(|d| !d.is_empty()) {
            // "home:ro" gibi kipler bir yana.
            let d = d.split(':').next().unwrap_or(d);
            let m = match (k, d) {
                ("shared", "network") => "Ağ erişimi",
                ("sockets", "x11") | ("sockets", "fallback-x11") => "X11 ekranı (diğer pencereleri görebilir)",
                ("sockets", "pulseaudio") => "Ses (hoparlör ve mikrofon)",
                ("sockets", "cups") => "Yazıcılar",
                ("sockets", "ssh-auth") => "SSH anahtarları",
                ("devices", "all") => "Tüm aygıtlar (kamera, USB…)",
                ("devices", "dri") => "Ekran kartı hızlandırması",
                ("devices", "kvm") => "Sanallaştırma",
                ("filesystems", "host") | ("filesystems", "host-os") => "Tüm dosyalar",
                ("filesystems", "home") => "Ev dizinindeki tüm dosyalar",
                ("filesystems", f) if f.starts_with("xdg-download") => "İndirilenler klasörü",
                ("filesystems", f) if f.starts_with("xdg-documents") => "Belgeler klasörü",
                ("filesystems", f) if f.starts_with("xdg-pictures") => "Resimler klasörü",
                ("filesystems", f) if f.starts_with("xdg-music") => "Müzik klasörü",
                ("filesystems", f) if f.starts_with("xdg-videos") => "Videolar klasörü",
                ("filesystems", f) if f.starts_with("/media") || f.starts_with("/run/media") => "Takılı diskler",
                _ => continue,
            };
            if !v.iter().any(|x| x == m) {
                v.push(m.to_string());
            }
        }
    }
    v
}

/// Uzak depodaki bilgi: (indirme, kurulu boy, çalışma ortamı).
pub fn boyutlar(kimlik: &str, uzak: &str) -> Option<(u64, u64, String)> {
    let o = Command::new("flatpak").args(["remote-info", uzak, kimlik]).env("LC_ALL", "C.UTF-8").output().ok()?;
    let s = String::from_utf8_lossy(&o.stdout);
    let al = |k: &str| s.lines().find_map(|l| l.trim().strip_prefix(k)).map(|v| v.trim().to_string());
    Some((
        al("Download:").and_then(|v| boy_coz(&v)).unwrap_or(0),
        al("Installed:").and_then(|v| boy_coz(&v)).unwrap_or(0),
        al("Runtime:").unwrap_or_default(),
    ))
}

/// "12.3 MB" → bayt.
fn boy_coz(s: &str) -> Option<u64> {
    let mut a = s.split_whitespace();
    let v: f64 = a.next()?.replace(',', ".").parse().ok()?;
    let k = match a.next().unwrap_or("B") {
        "kB" | "KB" => 1e3,
        "MB" => 1e6,
        "GB" => 1e9,
        _ => 1.0,
    };
    Some((v * k) as u64)
}

#[cfg(test)]
mod testler {
    use super::*;

    #[test]
    fn izin() {
        let m = "[Application]\nname=x\n\n[Context]\nshared=network;ipc;\nsockets=x11;wayland;pulseaudio;\ndevices=dri;\nfilesystems=xdg-download;home:ro;\n";
        let v = izin_ozeti(m);
        assert_eq!(v, ["Ağ erişimi", "X11 ekranı (diğer pencereleri görebilir)", "Ses (hoparlör ve mikrofon)", "Ekran kartı hızlandırması", "İndirilenler klasörü", "Ev dizinindeki tüm dosyalar"]);
        assert_eq!(boy_coz("12.5 MB"), Some(12_500_000));
    }
}
