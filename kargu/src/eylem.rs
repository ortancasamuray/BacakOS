//! Kullanıcının (yönetici grubundan) IPC ile istediği eylemler. Her hedef
//! sıkı doğrulanır; eylem kendi kendine (kural/YZ kararıyla) ASLA
//! çalıştırılmaz — yalnız önerilir.

use crate::ayar::Ayar;
use crate::kural::EylemTuru;
use std::path::Path;
use std::time::Duration;

pub fn calistir(a: &Ayar, eylem: EylemTuru, hedef: &str) -> Result<String, String> {
    match eylem {
        EylemTuru::SureciSonlandir => sureci_sonlandir(hedef),
        EylemTuru::CihaziEngelle => usb_yetki(hedef, false),
        EylemTuru::CihazaIzinVer => usb_yetki(hedef, true),
        EylemTuru::Karantina => karantina(&a.durum_dizini, hedef),
        EylemTuru::IzinListesineEkle => {
            crate::izin::ekle(&a.izin_dosyasi, hedef, "kargu eylem").map(|_| format!("izin listesine eklendi: {hedef}"))
        }
        EylemTuru::SertlikUygula => Err("sysctl uygulamak için: sudo kargu sertlestir".into()),
        EylemTuru::Incele => Err("'incele' elle yapılır".into()),
    }
}

fn sureci_sonlandir(hedef: &str) -> Result<String, String> {
    let pid: i32 = hedef.parse().map_err(|_| "pid sayı olmalı")?;
    if pid <= 1 || pid == std::process::id() as i32 {
        return Err("bu süreç sonlandırılamaz".into());
    }
    let ad = crate::proc::Surec::oku(pid).map(|s| s.yol).ok_or("süreç yok")?;
    if matches!(ad.as_str(), "/usr/lib/systemd/systemd" | "/lib/systemd/systemd") {
        return Err("systemd sonlandırılamaz".into());
    }
    unsafe {
        if libc::kill(pid, libc::SIGTERM) != 0 {
            return Err(std::io::Error::last_os_error().to_string());
        }
    }
    for _ in 0..20 {
        std::thread::sleep(Duration::from_millis(100));
        if !Path::new(&format!("/proc/{pid}")).exists() {
            return Ok(format!("{ad} (PID {pid}) sonlandırıldı"));
        }
    }
    unsafe { libc::kill(pid, libc::SIGKILL) };
    Ok(format!("{ad} (PID {pid}) zorla sonlandırıldı (SIGKILL)"))
}

/// `1-2`, `3-1.4.2` biçiminde USB veri yolu kimliği.
pub fn veri_yolu_gecerli(h: &str) -> bool {
    let Some((bus, port)) = h.split_once('-') else { return false };
    !bus.is_empty()
        && bus.chars().all(|c| c.is_ascii_digit())
        && !port.is_empty()
        && port.split('.').all(|p| !p.is_empty() && p.chars().all(|c| c.is_ascii_digit()))
}

fn usb_yetki(hedef: &str, izin: bool) -> Result<String, String> {
    if !veri_yolu_gecerli(hedef) {
        return Err("geçersiz USB veri yolu kimliği".into());
    }
    let p = format!("/sys/bus/usb/devices/{hedef}/authorized");
    std::fs::write(&p, if izin { "1" } else { "0" }).map_err(|e| format!("{p}: {e}"))?;
    Ok(format!("USB {hedef} {}", if izin { "etkinleştirildi" } else { "devre dışı bırakıldı" }))
}

fn karantina(durum_dizini: &str, hedef: &str) -> Result<String, String> {
    let kaynak = Path::new(hedef);
    if !kaynak.is_absolute() || hedef.contains("/../") {
        return Err("mutlak yol gerekli".into());
    }
    let izinli_yer = crate::proc::gecici_mi(hedef) || hedef.starts_with("/home/");
    if !izinli_yer {
        return Err("yalnız /tmp, /var/tmp, /dev/shm, /run/user ve /home altındaki dosyalar karantinaya alınır".into());
    }
    let md = std::fs::symlink_metadata(kaynak).map_err(|e| e.to_string())?;
    if !md.is_file() {
        return Err("düzenli dosya değil".into());
    }
    let dizin = Path::new(durum_dizini).join("karantina");
    std::fs::create_dir_all(&dizin).map_err(|e| e.to_string())?;
    let ad = format!("{}-{}", crate::simdi_ms(), kaynak.file_name().map(|f| f.to_string_lossy()).unwrap_or_default());
    let hedef_yol = dizin.join(&ad);
    if std::fs::rename(kaynak, &hedef_yol).is_err() {
        std::fs::copy(kaynak, &hedef_yol).map_err(|e| e.to_string())?;
        std::fs::remove_file(kaynak).map_err(|e| e.to_string())?;
    }
    use std::os::unix::fs::PermissionsExt;
    let _ = std::fs::set_permissions(&hedef_yol, std::fs::Permissions::from_mode(0o000));
    let _ = std::fs::write(dizin.join(format!("{ad}.kaynak")), hedef);
    Ok(format!("{hedef} → {}", hedef_yol.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dogrulamalar() {
        assert!(veri_yolu_gecerli("1-2"));
        assert!(veri_yolu_gecerli("3-1.4.2"));
        assert!(!veri_yolu_gecerli("usb1"));
        assert!(!veri_yolu_gecerli("1-2/../../x"));
        assert!(sureci_sonlandir("1").is_err());
        assert!(sureci_sonlandir("abc").is_err());
        assert!(karantina("/tmp", "/etc/passwd").is_err());
        assert!(karantina("/tmp", "goreli").is_err());
    }
}
