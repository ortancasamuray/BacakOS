//! Flatpak: kurulu uygulamalar, güncellemeler, izinler. İşlemler kullanıcı
//! olarak `flatpak` ile yapılır (sistem kurulumunda flatpak kendi Polkit
//! iznini ister).

use bacak_sdk::dil::{tr, trf};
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

/// Korumalı alanı aşabilecek izin satırlarının öneki.
pub fn dikkat() -> &'static str {
    tr("Dikkat: ")
}

/// İzin özeti (Türkçe satırlar): kurulu uygulama için `flatpak info`,
/// değilse önbellekteki uzak meta veri. Okunamazsa hata döner; çağıran
/// bunu "izin yok" diye göstermemelidir.
pub fn izinler(kimlik: &str, uzak: &str, kurulu: bool) -> Result<Vec<String>, String> {
    let o = if kurulu {
        Command::new("flatpak").args(["info", "--show-permissions", "--", kimlik]).output()
    } else {
        Command::new("flatpak").args(["remote-info", "--show-metadata", "--", uzak, kimlik]).output()
    }
    .map_err(|e| trf("flatpak çalıştırılamadı: {}", &[&e]))?;
    if !o.status.success() {
        let e = String::from_utf8_lossy(&o.stderr);
        return Err(e.lines().rev().find(|l| !l.trim().is_empty()).unwrap_or(tr("flatpak hata verdi")).trim().to_string());
    }
    let meta = String::from_utf8_lossy(&o.stdout);
    if !kurulu && !meta.contains("[Application]") {
        return Err(tr("uygulama meta verisi bulunamadı").into());
    }
    Ok(izin_ozeti(&meta))
}

/// Güncellemeyle gelecek, kurulu sürümde olmayan izinler.
pub fn yeni_izinler(kimlik: &str, uzak: &str) -> Result<Vec<String>, String> {
    let simdi = izinler(kimlik, uzak, true)?;
    Ok(izinler(kimlik, uzak, false)?.into_iter().filter(|i| !simdi.contains(i)).collect())
}

/// Meta verideki izinleri Türkçe satırlara çevirir. Varsayılan olarak
/// reddeder: tanınmayan her girdi olduğu gibi gösterilir; korumalı alanı
/// aşabilecekler `dikkat` önekini alır.
pub fn izin_ozeti(meta: &str) -> Vec<String> {
    let mut v: Vec<String> = Vec::new();
    let mut bolum = String::new();
    for satir in meta.lines() {
        let s = satir.trim();
        if s.is_empty() || s.starts_with('#') {
            continue;
        }
        if s.starts_with('[') {
            bolum = s.to_string();
            continue;
        }
        let Some((k, deger)) = s.split_once('=') else { continue };
        let (k, deger) = (k.trim(), deger.trim());
        let yeni: Vec<String> = match bolum.as_str() {
            "[Context]" => deger.split(';').filter(|d| !d.is_empty() && !d.starts_with('!')).filter_map(|d| baglam(k, d)).collect(),
            "[Session Bus Policy]" => oturum_veriyolu(k, deger).into_iter().collect(),
            "[System Bus Policy]" if deger != "none" => vec![trf("{}sistem hizmetiyle konuşur: {}", &[&dikkat(), &k])],
            _ => Vec::new(),
        };
        for m in yeni {
            if !v.contains(&m) {
                v.push(m);
            }
        }
    }
    v
}

fn baglam(k: &str, d: &str) -> Option<String> {
    let (yol, kip) = d.split_once(':').unwrap_or((d, ""));
    let ro = kip == "ro";
    let ek = if ro { tr(" (salt okunur)") } else { "" };
    let sabit = |m: &str| Some(m.to_string());
    match k {
        "shared" => match d {
            "network" => sabit(tr("Ağ erişimi")),
            "ipc" => None,
            _ => Some(trf("Paylaşım: {}", &[&d])),
        },
        "sockets" => match d {
            "x11" | "fallback-x11" => sabit(tr("X11 ekranı (diğer pencereleri görebilir)")),
            "wayland" | "inherit-wayland-socket" => None,
            "pulseaudio" => sabit(tr("Ses (hoparlör ve mikrofon)")),
            "cups" => sabit(tr("Yazıcılar")),
            "ssh-auth" => sabit(tr("SSH anahtarları")),
            "gpg-agent" => sabit(tr("GPG anahtarları")),
            "pcsc" => sabit(tr("Akıllı kart okuyucular")),
            "session-bus" => Some(trf("{}oturum veri yoluna (D-Bus) tam erişim; korumalı alanın dışına çıkabilir", &[&dikkat()])),
            "system-bus" => Some(trf("{}sistem veri yoluna (D-Bus) tam erişim", &[&dikkat()])),
            _ => Some(format!("Soket: {d}")),
        },
        "devices" => match d {
            "all" => sabit(tr("Tüm aygıtlar (kamera, USB…)")),
            "dri" => sabit(tr("Ekran kartı hızlandırması")),
            "kvm" => sabit(tr("Sanallaştırma")),
            "input" => sabit(tr("Giriş aygıtları (klavye, fare…)")),
            "usb" => sabit(tr("USB aygıtları")),
            "shm" => None,
            _ => Some(trf("Aygıt: {}", &[&d])),
        },
        "features" => match d {
            "devel" => Some(trf("{}geliştirici kipi: diğer süreçleri izleyebilir", &[&dikkat()])),
            "multiarch" | "per-app-dev-shm" => None,
            "bluetooth" => sabit("Bluetooth"),
            _ => Some(trf("Özellik: {}", &[&d])),
        },
        "filesystems" => Some(dosya_sistemi(yol, ro, ek)),
        "persistent" => None,
        _ => Some(trf("Diğer izin: {}={}", &[&k, &d])),
    }
}

fn dosya_sistemi(yol: &str, ro: bool, ek: &str) -> String {
    let klasor = |ad: &str| trf("{} klasörü{}", &[&ad, &ek]);
    let ilk = yol.split('/').next().unwrap_or(yol);
    match ilk {
        "host" if yol == "host" => {
            if ro { tr("Tüm dosyalar (salt okunur)").into() } else { trf("{}tüm dosyalara yazabilir; korumalı alanın dışına çıkabilir", &[&dikkat()]) }
        }
        "home" | "~" if yol == "home" || yol == "~" => {
            if ro { tr("Ev dizinindeki tüm dosyalar (salt okunur)").into() } else { trf("{}ev dizinindeki tüm dosyalara yazabilir (başlangıç betikleri dahil)", &[&dikkat()]) }
        }
        "host-os" => trf("Sistem programları (/usr){}", &[&ek]),
        "host-etc" => trf("Sistem ayarları (/etc){}", &[&ek]),
        "xdg-download" => klasor(tr("İndirilenler")),
        "xdg-documents" => klasor(tr("Belgeler")),
        "xdg-pictures" => klasor(tr("Resimler")),
        "xdg-music" => klasor(tr("Müzik")),
        "xdg-videos" => klasor(tr("Videolar")),
        "xdg-desktop" => klasor(tr("Masaüstü")),
        "xdg-public-share" => klasor(tr("Ortak")),
        "xdg-templates" => klasor(tr("Şablonlar")),
        _ if yol.starts_with("/media") || yol.starts_with("/run/media") => trf("Takılı diskler{}", &[&ek]),
        _ if yol == "xdg-run/pipewire-0" => tr("Ekran ve ses yakalama (PipeWire)").into(),
        _ if ro => trf("Dosyaları okuyabilir: {}", &[&yol]),
        _ => trf("{}dosyalara yazabilir: {}", &[&dikkat(), &yol]),
    }
}

fn oturum_veriyolu(ad: &str, kip: &str) -> Option<String> {
    const TEHLIKELI: [&str; 7] = [
        "org.freedesktop.systemd1",
        "org.freedesktop.secrets",
        "org.freedesktop.impl.portal.PermissionStore",
        "org.gnome.keyring",
        "org.kde.kwalletd",
        "ca.desrt.dconf",
        "org.freedesktop.DBus",
    ];
    const OLAGAN: [&str; 6] = ["org.freedesktop.portal.", "org.freedesktop.Notifications", "org.kde.StatusNotifierWatcher", "com.canonical.AppMenu.Registrar", "org.freedesktop.ScreenSaver", "org.mpris.MediaPlayer2"];
    match kip {
        "none" | "see" => None,
        _ if ad.starts_with("org.freedesktop.Flatpak") => Some(trf("{}korumalı alanın dışında komut çalıştırabilir", &[&dikkat()])),
        _ if TEHLIKELI.iter().any(|t| ad.starts_with(t)) => Some(trf("{}oturum hizmetiyle konuşur: {}", &[&dikkat(), &ad])),
        _ if OLAGAN.iter().any(|t| ad.starts_with(t)) => None,
        "own" => Some(trf("D-Bus hizmeti sunar: {}", &[&ad])),
        _ => Some(trf("Başka bir uygulamayla konuşur: {}", &[&ad])),
    }
}

/// Uzak depodaki bilgi: (indirme, kurulu boy, çalışma ortamı).
pub fn boyutlar(kimlik: &str, uzak: &str) -> Option<(u64, u64, String)> {
    let o = Command::new("flatpak").args(["remote-info", "--", uzak, kimlik]).env("LC_ALL", "C.UTF-8").output().ok()?;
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
        assert_eq!(v, ["Ağ erişimi", "X11 ekranı (diğer pencereleri görebilir)", "Ses (hoparlör ve mikrofon)", "Ekran kartı hızlandırması", "İndirilenler klasörü", "Ev dizinindeki tüm dosyalar (salt okunur)"]);
        assert_eq!(boy_coz("12.5 MB"), Some(12_500_000));
    }

    #[test]
    fn tehlikeli_izinler_gizlenmez() {
        let m = "[Application]\nname=x\n\n[Context]\nsockets=wayland;session-bus;\nfilesystems=xdg-config/autostart;~/.bashrc;home;xdg-config/kdeglobals:ro;host-etc;\nfeatures=devel;\nfoo=bar;\n\n[Session Bus Policy]\norg.freedesktop.systemd1=talk\norg.freedesktop.portal.Desktop=talk\norg.example.Other=talk\n\n[System Bus Policy]\norg.freedesktop.login1=talk\n";
        let v = izin_ozeti(m);
        let dikkat = v.iter().filter(|x| x.starts_with(dikkat())).count();
        assert_eq!(dikkat, 7, "{v:?}");
        assert!(v.contains(&"Dosyaları okuyabilir: xdg-config/kdeglobals".to_string()));
        assert!(v.contains(&"Sistem ayarları (/etc)".to_string()));
        assert!(v.contains(&"Diğer izin: foo=bar".to_string()));
        assert!(v.contains(&"Başka bir uygulamayla konuşur: org.example.Other".to_string()));
        assert!(!v.iter().any(|x| x.contains("portal")));
        // "!" ile kaldırılan izin listelenmez.
        assert!(izin_ozeti("[Context]\nsockets=!x11;\n").is_empty());
    }
}
