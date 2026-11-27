//! Kullanıcının (yönetici grubundan) IPC ile istediği eylemler. Her hedef
//! sıkı doğrulanır; eylem kendi kendine (kural/YZ kararıyla) ASLA
//! çalıştırılmaz — yalnız önerilir.

use crate::ayar::Ayar;
use crate::kural::EylemTuru;
use std::path::Path;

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

/// `pid` ya da `pid:başlangıç`. Başlangıç verilirse süreç pidfd ile tutulur ve
/// başlangıç zamanı karşılaştırılır; PID bu arada başka sürece geçtiyse
/// reddedilir. Sinyaller pidfd'ye gönderilir (bekleme sırasında PID yeniden
/// kullanılsa da yanlış süreç öldürülmez).
fn sureci_sonlandir(hedef: &str) -> Result<String, String> {
    let (pid_s, bas) = match hedef.split_once(':') {
        Some((p, b)) => (p, Some(b.parse::<u64>().map_err(|_| "başlangıç sayı olmalı")?)),
        None => (hedef, None),
    };
    let pid: i32 = pid_s.parse().map_err(|_| "pid sayı olmalı")?;
    if pid <= 1 || pid == std::process::id() as i32 {
        return Err("bu süreç sonlandırılamaz".into());
    }
    let pfd = unsafe { libc::syscall(libc::SYS_pidfd_open, pid, 0) } as i32;
    if pfd < 0 {
        return Err("süreç yok".into());
    }
    let pfd = unsafe { <std::os::fd::OwnedFd as std::os::fd::FromRawFd>::from_raw_fd(pfd) };
    use std::os::fd::AsRawFd;
    // pidfd açıldıktan SONRA denetle: o andan itibaren pfd bu süreci gösterir.
    if let Some(b) = bas {
        if crate::proc::baslangic(pid) != Some(b) {
            return Err("süreç değişmiş: PID artık başka bir sürece ait; sonlandırılmadı".into());
        }
    }
    let ad = crate::proc::Surec::oku(pid).map(|s| s.yol).ok_or("süreç yok")?;
    if matches!(ad.as_str(), "/usr/lib/systemd/systemd" | "/lib/systemd/systemd") {
        return Err("systemd sonlandırılamaz".into());
    }
    let sinyal = |s: i32| unsafe {
        libc::syscall(libc::SYS_pidfd_send_signal, pfd.as_raw_fd(), s, std::ptr::null::<libc::siginfo_t>(), 0) == 0
    };
    if !sinyal(libc::SIGTERM) {
        return Err(std::io::Error::last_os_error().to_string());
    }
    let mut pf = libc::pollfd { fd: pfd.as_raw_fd(), events: libc::POLLIN, revents: 0 };
    // pidfd süreç çıkınca okunabilir olur.
    if unsafe { libc::poll(&mut pf, 1, 2000) } > 0 {
        return Ok(format!("{ad} (PID {pid}) sonlandırıldı"));
    }
    sinyal(libc::SIGKILL);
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

/// Hedef `1-2` ya da `1-2@vid:pid:seri`. Kimlik verilirse o porttaki cihazın
/// kimliği karşılaştırılır; porta başka bir cihaz takılmışsa reddedilir.
fn usb_yetki(hedef: &str, izin: bool) -> Result<String, String> {
    let (veri_yolu, kimlik) = match hedef.split_once('@') {
        Some((v, k)) => (v, Some(k)),
        None => (hedef, None),
    };
    if !veri_yolu_gecerli(veri_yolu) {
        return Err("geçersiz USB veri yolu kimliği".into());
    }
    let dizin = format!("/sys/bus/usb/devices/{veri_yolu}");
    let simdiki = crate::cihaz::UsbKimlik::sysfs_oku(Path::new(&dizin)).ok_or("bu portta USB cihazı yok")?;
    if let Some(k) = kimlik {
        if !simdiki.izin_anahtari().eq_ignore_ascii_case(k) {
            return Err(format!(
                "{veri_yolu} portundaki cihaz değişmiş ({}, {}); olaydaki cihaz değil, işlem yapılmadı",
                simdiki.ad(),
                simdiki.izin_anahtari()
            ));
        }
    }
    let p = format!("{dizin}/authorized");
    std::fs::write(&p, if izin { "1" } else { "0" }).map_err(|e| format!("{p}: {e}"))?;
    Ok(format!(
        "USB {veri_yolu} ({}) {}",
        simdiki.ad(),
        if izin { "etkinleştirildi" } else { "devre dışı bırakıldı" }
    ))
}

/// Root'un dosya taşıyabileceği kullanıcı alanları.
pub fn karantina_alani_mi(yol: &str) -> bool {
    crate::guvenli::bilesenler(yol).is_some() && (crate::proc::gecici_mi(yol) || yol.starts_with("/home/"))
}

fn karantina(durum_dizini: &str, hedef: &str) -> Result<String, String> {
    use std::io::{Seek, SeekFrom};
    use std::os::unix::fs::MetadataExt;
    if !karantina_alani_mi(hedef) {
        return Err("yalnız /tmp, /var/tmp, /dev/shm, /run/user, /run/lock ve /home altındaki dosyalar \
                    karantinaya alınır (mutlak, '..' içermeyen yol)"
            .into());
    }
    // Ara dizinlerde bağ izlenmez: kullanıcı yolun bir parçasını bağla
    // değiştirip root'u başka bir dizine yönlendiremez.
    let (ust, ad) = crate::guvenli::ust_dizin(hedef).map_err(|e| format!("{hedef}: {e}"))?;
    let mut kaynak = crate::guvenli::duzenli_ac_at(&ust, &ad).map_err(|e| format!("{hedef}: {e}"))?;
    let md = kaynak.metadata().map_err(|e| e.to_string())?;
    if md.nlink() != 1 {
        return Err("dosyanın birden çok sabit bağı var; elle inceleyin".into());
    }
    let dizin = Path::new(durum_dizini).join("karantina");
    std::fs::create_dir_all(&dizin).map_err(|e| e.to_string())?;
    let dosya_adi = Path::new(hedef).file_name().map(|f| f.to_string_lossy().into_owned()).unwrap_or_default();
    let kayit_adi = format!("{}-{dosya_adi}", crate::simdi_ms());
    let hedef_yol = dizin.join(&kayit_adi);
    let (kdizin, kad) = crate::guvenli::ust_dizin(&hedef_yol.to_string_lossy()).map_err(|e| e.to_string())?;
    let mut kopya = crate::guvenli::yeni_dosya_at(&kdizin, &kad, 0o000).map_err(|e| e.to_string())?;
    let mut kopyala = || -> std::io::Result<()> {
        kaynak.seek(SeekFrom::Start(0))?;
        std::io::copy(&mut kaynak, &mut kopya)?;
        kopya.sync_all()
    };
    let geri_al = |m: String| {
        let _ = crate::guvenli::sil_at(&kdizin, &kad);
        m
    };
    kopyala().map_err(|e| geri_al(e.to_string()))?;
    // Silmeden önce: ad hâlâ açtığımız dosyayı mı gösteriyor?
    if crate::guvenli::kimlik_at(&ust, &ad).ok() != Some((md.dev(), md.ino())) {
        return Err(geri_al("dosya işlem sırasında değişti; karantina iptal edildi".into()));
    }
    crate::guvenli::sil_at(&ust, &ad).map_err(|e| geri_al(format!("{hedef} silinemedi: {e}")))?;
    let _ = std::fs::write(dizin.join(format!("{kayit_adi}.kaynak")), format!("{hedef}\n{}:{}\n", md.uid(), md.gid()));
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
        assert!(usb_yetki("1-2/../x@a:b:c", true).is_err());
        assert!(sureci_sonlandir("1").is_err());
        assert!(sureci_sonlandir("abc").is_err());
        assert!(sureci_sonlandir("1:5").is_err());
        assert!(sureci_sonlandir("123:abc").is_err());
        assert!(karantina("/tmp", "/etc/passwd").is_err());
        assert!(karantina("/tmp", "goreli").is_err());
        assert!(karantina("/tmp", "/tmp/../etc/passwd").is_err());
        assert!(!karantina_alani_mi("/tmp/a/./b"));
    }

    #[test]
    fn sonlandirma_baslangica_bagli() {
        let mut c = std::process::Command::new("sleep").arg("30").spawn().unwrap();
        let pid = c.id() as i32;
        let b = crate::proc::baslangic(pid).unwrap();
        assert!(sureci_sonlandir(&format!("{pid}:{}", b + 1)).is_err(), "başka başlangıç: reddedilmeli");
        assert!(crate::proc::baslangic(pid).is_some(), "süreç yaşıyor olmalı");
        sureci_sonlandir(&format!("{pid}:{b}")).unwrap();
        let _ = c.wait();
    }

    #[test]
    fn karantina_ara_bag_izlemez() {
        let kok = std::env::temp_dir().join(format!("kargu-krn-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&kok);
        let durum = kok.join("durum");
        std::fs::create_dir_all(kok.join("gercek")).unwrap();
        std::fs::create_dir_all(&durum).unwrap();
        std::fs::write(kok.join("gercek/onemli"), "dokunma").unwrap();
        std::os::unix::fs::symlink(kok.join("gercek"), kok.join("bag")).unwrap();
        let k = |p: &str| kok.join(p).to_str().unwrap().to_string();
        assert!(karantina(durum.to_str().unwrap(), &k("bag/onemli")).is_err());
        assert!(kok.join("gercek/onemli").exists(), "bağ arkasındaki dosya taşınmamalı");
        // Düz yol: taşınır, kayıt sahibi tutar, geri yükleme çalışır.
        let s = karantina(durum.to_str().unwrap(), &k("gercek/onemli")).unwrap();
        assert!(!kok.join("gercek/onemli").exists(), "{s}");
        let liste = crate::yonetim::karantina_listesi(durum.to_str().unwrap());
        assert_eq!(liste.len(), 1);
        assert_eq!(liste[0]["kaynak"], k("gercek/onemli"));
        let ad = liste[0]["ad"].as_str().unwrap().to_string();
        // Geri yüklemeden önce üst dizini bağla değiştir: reddedilmeli.
        std::fs::rename(kok.join("gercek"), kok.join("gercek2")).unwrap();
        std::os::unix::fs::symlink(kok.join("gercek2"), kok.join("gercek")).unwrap();
        assert!(crate::yonetim::karantina_geri(durum.to_str().unwrap(), &ad).is_err());
        std::fs::remove_file(kok.join("gercek")).unwrap();
        std::fs::rename(kok.join("gercek2"), kok.join("gercek")).unwrap();
        crate::yonetim::karantina_geri(durum.to_str().unwrap(), &ad).unwrap();
        assert_eq!(std::fs::read_to_string(kok.join("gercek/onemli")).unwrap(), "dokunma");
        std::fs::remove_dir_all(&kok).unwrap();
    }
}
