//! Panel ve CLI'nin yönetim istekleri: cihaz listesi, izin listesi
//! düzenleme, karantina, ayar değiştirme. Saf ya da dosya tabanlı
//! fonksiyonlar; yetki denetimi `ipc` katmanındadır.

use crate::izin::{self, Izinler};
use crate::olay::{Olay, Tur};
use serde_json::{json, Value};
use std::path::Path;

// ------------------------------------------------------------------ cihazlar

/// Takılı USB cihazları: kimlik, arayüz sınıfları, yetki ve izin durumu.
pub fn cihazlar(izin: &Izinler) -> Vec<Value> {
    let mut v: Vec<Value> = crate::cihaz::mevcut_usb_cihazlari()
        .into_iter()
        .filter(|k| k.sinif != "09") // hub'lar
        .map(|k| {
            let dizin = Path::new("/sys/bus/usb/devices").join(&k.veri_yolu);
            let yetkili = std::fs::read_to_string(dizin.join("authorized")).map(|s| s.trim() != "0").unwrap_or(true);
            let siniflar = arayuz_siniflari(&dizin);
            let isaretler = crate::cihaz::sinif_isaretleri(&siniflar);
            json!({
                "veri_yolu": k.veri_yolu, "kimlik": format!("{}:{}", k.vid, k.pid), "seri": k.seri,
                "ad": k.ad(), "uretici": k.uretici, "urun": k.urun,
                "siniflar": siniflar.iter().map(|s| crate::cihaz::sinif_adi(s.0)).collect::<std::collections::BTreeSet<_>>().into_iter().collect::<Vec<_>>(),
                "isaretler": isaretler,
                "yetkili": yetkili,
                "izinli": izin.cihaz_izinli(&k.vid, &k.pid, &k.seri),
                "izin_anahtari": k.izin_anahtari(),
            })
        })
        .collect();
    v.sort_by(|a, b| a["veri_yolu"].as_str().cmp(&b["veri_yolu"].as_str()));
    v
}

fn arayuz_siniflari(dizin: &Path) -> Vec<(u8, u8, u8)> {
    let Ok(rd) = std::fs::read_dir(dizin) else { return Vec::new() };
    let oku = |p: &Path, a: &str| {
        std::fs::read_to_string(p.join(a)).ok().and_then(|s| u8::from_str_radix(s.trim(), 16).ok())
    };
    rd.flatten()
        .filter(|e| e.file_name().to_string_lossy().contains(':'))
        .filter_map(|e| {
            let p = e.path();
            Some((oku(&p, "bInterfaceClass")?, oku(&p, "bInterfaceSubClass").unwrap_or(0), oku(&p, "bInterfaceProtocol").unwrap_or(0)))
        })
        .collect()
}

// ------------------------------------------------------------- izin listesi

pub fn izin_satirlari(yol: &str) -> Vec<Value> {
    std::fs::read_to_string(yol)
        .unwrap_or_default()
        .lines()
        .filter_map(|s| {
            let (govde, aciklama) = s.split_once('#').map(|(a, b)| (a, b.trim())).unwrap_or((s, ""));
            let (tur, deger) = govde.trim().split_once(char::is_whitespace)?;
            izin::TURLER.contains(&tur).then(|| json!({"tur": tur, "deger": deger.trim(), "aciklama": aciklama}))
        })
        .collect()
}

/// `tür değer` satırını (yorumlar ve diğer satırlar korunarak) siler.
pub fn izin_sil(yol: &str, satir: &str) -> Result<String, String> {
    let (tur, deger) = izin::satir_dogrula(satir)?;
    let metin = std::fs::read_to_string(yol).map_err(|e| format!("{yol}: {e}"))?;
    let mut silinen = 0;
    let kalan: Vec<&str> = metin
        .lines()
        .filter(|s| {
            let govde = s.split('#').next().unwrap_or("").trim();
            let eslesir = govde
                .split_once(char::is_whitespace)
                .is_some_and(|(t, d)| t == tur && d.trim().eq_ignore_ascii_case(&deger));
            if eslesir {
                silinen += 1;
            }
            !eslesir
        })
        .collect();
    if silinen == 0 {
        return Err(format!("izin listesinde yok: {tur} {deger}"));
    }
    let mut yeni = kalan.join("\n");
    yeni.push('\n');
    let gecici = format!("{yol}.yeni");
    std::fs::write(&gecici, yeni).map_err(|e| e.to_string())?;
    std::fs::rename(&gecici, yol).map_err(|e| e.to_string())?;
    Ok(format!("izin listesinden çıkarıldı: {tur} {deger}"))
}

// ----------------------------------------------------------------- karantina

fn karantina_dizini(durum: &str) -> std::path::PathBuf {
    Path::new(durum).join("karantina")
}

fn ad_gecerli(ad: &str) -> bool {
    !ad.is_empty() && !ad.contains('/') && ad != "." && ad != ".." && !ad.ends_with(".kaynak")
}

pub fn karantina_listesi(durum: &str) -> Vec<Value> {
    let d = karantina_dizini(durum);
    let Ok(rd) = std::fs::read_dir(&d) else { return Vec::new() };
    let mut v: Vec<Value> = rd
        .flatten()
        .filter_map(|e| {
            let ad = e.file_name().to_string_lossy().into_owned();
            if ad.ends_with(".kaynak") {
                return None;
            }
            let kaynak = kaynak_kaydi(&d, &ad).map(|k| k.0).unwrap_or_default();
            let zaman_ms: u64 = ad.split('-').next().and_then(|s| s.parse().ok()).unwrap_or(0);
            let boy = e.metadata().map(|m| m.len()).unwrap_or(0);
            Some(json!({"ad": ad, "kaynak": kaynak, "zaman_ms": zaman_ms, "boy": boy}))
        })
        .collect();
    v.sort_by(|a, b| b["zaman_ms"].as_u64().cmp(&a["zaman_ms"].as_u64()));
    v
}

/// `.kaynak` kaydı: ilk satır özgün yol, ikinci satır (varsa) `uid:gid`.
fn kaynak_kaydi(d: &Path, ad: &str) -> Option<(String, Option<(u32, u32)>)> {
    let metin = std::fs::read_to_string(d.join(format!("{ad}.kaynak"))).ok()?;
    let mut satirlar = metin.lines();
    let yol = satirlar.next()?.trim().to_string();
    let sahip = satirlar.next().and_then(|s| {
        let (u, g) = s.trim().split_once(':')?;
        Some((u.parse().ok()?, g.parse().ok()?))
    });
    Some((yol, sahip))
}

/// Karantinadaki dosyayı eski yerine (0600 izinle, çalıştırma biti olmadan,
/// özgün sahibine ait) yazar. Hedef dizine bağ izlemeden inilir; var olan
/// dosyanın ya da bağın üstüne yazılmaz.
pub fn karantina_geri(durum: &str, ad: &str) -> Result<String, String> {
    use std::os::fd::AsRawFd;
    if !ad_gecerli(ad) {
        return Err("geçersiz ad".into());
    }
    let d = karantina_dizini(durum);
    let (kaynak, sahip) = kaynak_kaydi(&d, ad).ok_or("kaynak yolu kaydı yok")?;
    if !crate::eylem::karantina_alani_mi(&kaynak) {
        return Err("kaynak yolu izinli alanda değil".into());
    }
    let (ust, son) = crate::guvenli::ust_dizin(&kaynak).map_err(|e| format!("{kaynak}: {e}"))?;
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(d.join(ad), std::fs::Permissions::from_mode(0o600)).map_err(|e| e.to_string())?;
    let mut karantinadaki = std::fs::File::open(d.join(ad)).map_err(|e| e.to_string())?;
    let mut yeni = crate::guvenli::yeni_dosya_at(&ust, &son, 0o600).map_err(|e| match e.kind() {
        std::io::ErrorKind::AlreadyExists => format!("{kaynak} zaten var; önce onu taşıyın"),
        _ => format!("{kaynak}: {e}"),
    })?;
    let yaz = std::io::copy(&mut karantinadaki, &mut yeni).and_then(|_| yeni.sync_all());
    if let Err(e) = yaz {
        let _ = crate::guvenli::sil_at(&ust, &son);
        return Err(format!("{kaynak}: {e}"));
    }
    // Sahip: karantinaya alınırken kaydedilen; eski kayıtta üst dizinin sahibi.
    let (uid, gid) = sahip
        .or_else(|| {
            let mut st: libc::stat = unsafe { std::mem::zeroed() };
            (unsafe { libc::fstat(ust.as_raw_fd(), &mut st) } == 0).then_some((st.st_uid, st.st_gid))
        })
        .unwrap_or((0, 0));
    unsafe { libc::fchown(yeni.as_raw_fd(), uid, gid) };
    std::fs::remove_file(d.join(ad)).map_err(|e| e.to_string())?;
    let _ = std::fs::remove_file(d.join(format!("{ad}.kaynak")));
    Ok(format!("geri yüklendi (çalıştırma izni kaldırıldı): {kaynak}"))
}

pub fn karantina_sil(durum: &str, ad: &str) -> Result<String, String> {
    if !ad_gecerli(ad) {
        return Err("geçersiz ad".into());
    }
    let d = karantina_dizini(durum);
    std::fs::remove_file(d.join(ad)).map_err(|e| e.to_string())?;
    let _ = std::fs::remove_file(d.join(format!("{ad}.kaynak")));
    Ok(format!("kalıcı olarak silindi: {ad}"))
}

// --------------------------------------------------------------------- ayar

/// Panelden değiştirilebilen ayarlar (diğerleri yalnız dosyadan).
pub const DEGISEBILIR: &[&str] =
    &["usb_politika", "calistirma_politikasi", "yz_etkin", "yz_model", "yz_esik", "calisma_kipi", "uzak_eylem"];

/// `anahtar = değer` satırını değiştirir ya da sona ekler; sonucu doğrular.
pub fn ayar_yaz(metin: &str, anahtar: &str, deger: &str) -> Result<String, String> {
    if !DEGISEBILIR.contains(&anahtar) {
        return Err(format!("'{anahtar}' panelden değiştirilemez"));
    }
    if deger.is_empty() || deger.len() > 100 || deger.chars().any(|c| c.is_control() || c == '#' || c == '"') {
        return Err("geçersiz değer".into());
    }
    let mut bulundu = false;
    let mut satirlar: Vec<String> = metin
        .lines()
        .map(|s| {
            let govde = s.split('#').next().unwrap_or("");
            if govde.split_once('=').is_some_and(|(k, _)| k.trim() == anahtar) {
                bulundu = true;
                format!("{anahtar} = {deger}")
            } else {
                s.to_string()
            }
        })
        .collect();
    if !bulundu {
        satirlar.push(format!("{anahtar} = {deger}"));
    }
    let mut yeni = satirlar.join("\n");
    yeni.push('\n');
    crate::ayar::Ayar::ayristir(&yeni)?;
    Ok(yeni)
}

// ------------------------------------------------------------ olay geri oku

/// Yayınlanmış olay JSON'undan [`Olay`] (YZ'ye yeniden sormak için).
/// Bilinmeyen işaretler düşer (yalnız kural tablosundakiler geçerli).
pub fn olay_jsondan(v: &Value) -> Option<Olay> {
    let tur = Tur::koddan(v.get("tur")?.as_str()?)?;
    let mut o = Olay::yeni(
        tur,
        v.get("ozne").and_then(Value::as_str).unwrap_or(""),
        v.get("baslik").and_then(Value::as_str).unwrap_or(""),
        v.get("veri").cloned().unwrap_or(Value::Null),
    );
    o.id = v.get("id")?.as_u64()?;
    o.zaman_ms = v.get("zaman_ms").and_then(Value::as_u64).unwrap_or(o.zaman_ms);
    for i in v.get("isaretler").and_then(Value::as_array).into_iter().flatten() {
        if let Some((ad, _, _)) = crate::kural::ISARETLER.iter().find(|(a, _, _)| Some(*a) == i.as_str()) {
            o = o.isaret(ad);
        }
    }
    Some(o)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn gecici(ad: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("kargu-test-{}-{ad}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn izin_ekle_listele_sil() {
        let d = gecici("izin");
        let yol = d.join("izinler.conf").to_string_lossy().into_owned();
        std::fs::write(&yol, "# başlık\ncihaz 046d:c52b:*   # alıcı\nport tcp:22:/usr/sbin/sshd\n").unwrap();
        let l = izin_satirlari(&yol);
        assert_eq!(l.len(), 2);
        assert_eq!(l[0]["aciklama"], "alıcı");
        assert!(izin_sil(&yol, "cihaz 046D:C52B:*").is_ok());
        assert!(izin_sil(&yol, "cihaz 046d:c52b:*").is_err());
        let m = std::fs::read_to_string(&yol).unwrap();
        assert!(m.starts_with("# başlık\n") && m.contains("sshd") && !m.contains("046d"));
    }

    #[test]
    fn karantina_dongusu() {
        let d = gecici("kar");
        let durum = d.join("durum").to_string_lossy().into_owned();
        let kaynak = d.join("x.sh");
        std::fs::write(&kaynak, "#!/bin/sh\n").unwrap();
        let ad = format!("{}-x.sh", crate::simdi_ms());
        std::fs::create_dir_all(karantina_dizini(&durum)).unwrap();
        std::fs::rename(&kaynak, karantina_dizini(&durum).join(&ad)).unwrap();
        std::fs::write(karantina_dizini(&durum).join(format!("{ad}.kaynak")), kaynak.to_string_lossy().as_bytes()).unwrap();
        assert_eq!(karantina_listesi(&durum).len(), 1);
        assert!(karantina_geri(&durum, "../x").is_err());
        assert!(karantina_geri(&durum, &ad).is_ok());
        assert!(kaynak.exists());
        assert!(karantina_listesi(&durum).is_empty());
    }

    #[test]
    fn ayar_degistirme() {
        let m = "# yorum\nusb_politika = uyar # açıklama\nyz_model = a\n";
        let y = ayar_yaz(m, "usb_politika", "engelle").unwrap();
        assert!(y.contains("usb_politika = engelle") && y.contains("# yorum") && y.contains("yz_model = a"));
        assert!(ayar_yaz(m, "usb_politika", "belki").is_err());
        assert!(ayar_yaz(m, "soket", "/tmp/x").is_err());
        assert!(ayar_yaz(m, "yz_model", "a\nsoket = /x").is_err());
        assert!(ayar_yaz(m, "yz_esik", "70").unwrap().ends_with("yz_esik = 70\n"));
    }

    #[test]
    fn olay_geri_okuma() {
        let o = Olay::yeni(Tur::TersKabuk, "x", "y", json!({"a": 1})).isaret("kabuk_soket");
        let mut j = o.json();
        j["isaretler"].as_array_mut().unwrap().push(json!("uydurma"));
        let g = olay_jsondan(&j).unwrap();
        assert_eq!(g.id, o.id);
        assert_eq!(g.isaretler, vec!["kabuk_soket"]);
        assert_eq!(crate::kural::degerlendir(&g).skor, crate::kural::degerlendir(&o).skor);
    }
}
