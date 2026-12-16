// SPDX-License-Identifier: GPL-3.0-or-later
//! Turan giriş PIN'leri: filonun öğretmen PIN'leri bu makinede.
//!
//! Sunucu tek kaynaktır: panelde tanımlanan PIN'ler (yalnız özetleri) her
//! değişiklikte ve her bağlantıda [`uzy_proto::Command::PinEsitle`] ile bütün
//! makinelere gönderilir; ajan `/var/lib/bacak-giris/pinler.json` deposunu
//! (root, 0600) listeyle **değiştirir**. bacak-display-manager okur: Turan'da
//! "PIN ile Giriş"te girilen PIN o hesabın PIN'lerine karşı denenir.
//!
//! Bir PIN bu makinede uygulanmaz, sunucuya nedeniyle bildirilir, eğer
//! açacağı hesap burada yoksa ya da **yönetici** (sudo) ise: sunucuyu ele
//! geçiren, bildiği bir PIN'le yönetici oturumu açamasın (Bacak Onay'daki
//! çizginin aynısı).
//!
//! Turan her denemeyi `/var/log/bacak-giris.log`'a bir JSON satırı olarak
//! yazar; [`forward`] yeni satırları sunucuya iletir (filo genelinde son
//! kullanım ve son girişler).
//!
//! Yerel politika `giris_pin = false` ise depo silinir, eşitleme reddedilir,
//! günlük iletilmez.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use tokio::sync::mpsc;
use uzy_proto::{AgentMsg, Payload, PinAtlanan, PinGiris, PinKaydi, PIN_LOG_BATCH, PIN_MAX_ENTRIES};

pub const STORE: &str = "/var/lib/bacak-giris/pinler.json";
pub const LOG: &str = "/var/log/bacak-giris.log";
const POLL: Duration = Duration::from_secs(5);

/// Depoda yaz yarışını önler (komutlar eşzamanlı gelebilir).
static LOCK: Mutex<()> = Mutex::new(());

/// bacak-display-manager'ın okuduğu biçim.
#[derive(Debug, Default, Serialize, Deserialize)]
pub struct Store {
    pub surum: u32,
    pub pinler: Vec<PinKaydi>,
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

fn random(n: usize) -> Result<Vec<u8>, String> {
    bacakonay_core::otp::generate_secret(n).map_err(|e| e.to_string())
}

/// `v1:<tur>:<tuz>:<özet>` biçiminde mi (özetin kendisi doğrulanamaz).
fn looks_like_hash(s: &str) -> bool {
    let f: Vec<&str> = s.split(':').collect();
    f.len() == 4
        && f[0] == "v1"
        && f[1].parse::<u32>().is_ok_and(|r| (1..=10_000_000).contains(&r))
        && f[2].len() <= 128
        && f[3].len() == 64
        && f[2..].iter().all(|x| !x.is_empty() && x.bytes().all(|b| b.is_ascii_hexdigit()))
}

#[cfg(test)]
pub fn load_from(path: &Path) -> Result<Store, String> {
    match std::fs::read(path) {
        Ok(b) => serde_json::from_slice(&b).map_err(|e| format!("{}: {e}", path.display())),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Store { surum: 1, pinler: Vec::new() }),
        Err(e) => Err(format!("{}: {e}", path.display())),
    }
}

/// Geçici dosyaya yazıp yerine taşır; dizin 0700, dosya 0600 (root).
pub fn save_to(path: &Path, store: &Store) -> Result<(), String> {
    use std::io::Write;
    use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt};
    let dir = path.parent().ok_or("depo yolu")?;
    std::fs::DirBuilder::new().recursive(true).mode(0o700).create(dir).map_err(|e| e.to_string())?;
    let _ = std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700));
    let tmp = dir.join(format!(".pinler.{}.tmp", hex(&random(6)?)));
    let body = serde_json::to_vec_pretty(store).map_err(|e| e.to_string())?;
    let r = (|| {
        let mut f = std::fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(&tmp)?;
        f.write_all(&body)?;
        f.sync_all()?;
        std::fs::rename(&tmp, path)
    })();
    if r.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    r.map_err(|e| format!("PIN deposu yazılamadı: {e}"))
}

/// Listeyi bu makineye uygular: geçersiz kayıtlar ve `check_user`'ın
/// reddettiği hesaplar atlanır, kalanı depoya yazılır (eskisinin yerine).
pub fn apply_to(
    store: &Path,
    list: Vec<PinKaydi>,
    check_user: &dyn Fn(&str) -> Result<(), String>,
) -> Result<Payload, String> {
    if list.len() > PIN_MAX_ENTRIES {
        return Err(format!("en çok {PIN_MAX_ENTRIES} giriş PIN'i"));
    }
    let mut keep = Vec::new();
    let mut atlanan = Vec::new();
    for k in list {
        let neden = if !(k.id.len() == 16 && k.id.bytes().all(|b| b.is_ascii_hexdigit())) {
            Some("geçersiz kimlik".to_string())
        } else if !uzy_proto::valid_teacher_name(&k.ad) {
            Some("geçersiz öğretmen adı".into())
        } else if !looks_like_hash(&k.ozet) {
            Some("geçersiz PIN özeti".into())
        } else {
            check_user(&k.kullanici).err()
        };
        match neden {
            Some(neden) => atlanan.push(PinAtlanan { id: k.id, neden }),
            None => keep.push(k),
        }
    }
    let uygulanan = keep.len() as u32;
    let _g = LOCK.lock().unwrap();
    save_to(store, &Store { surum: 1, pinler: keep })?;
    Ok(Payload::PinDurum { uygulanan, atlanan })
}

pub fn apply(list: Vec<PinKaydi>) -> Result<Payload, String> {
    let n = list.len();
    let r = apply_to(Path::new(STORE), list, &|u| {
        crate::ops::human_user(u).map_err(|_| format!("bu makinede {u} hesabı yok"))?;
        crate::ops::not_admin(u).map_err(|_| format!("{u} bu makinede yönetici; yönetici hesaplarında PIN ile giriş yok"))
    });
    if let Ok(Payload::PinDurum { uygulanan, atlanan }) = &r {
        log::info!("giriş PIN'leri eşitlendi: {n} PIN, {uygulanan} uygulandı, {} atlandı", atlanan.len());
    }
    r
}

/// Yerel politika kapalıysa filonun PIN'leri bu makinede geçerli olmamalı.
pub fn remove_store() {
    let _g = LOCK.lock().unwrap();
    match std::fs::remove_file(STORE) {
        Ok(()) => log::info!("giriş PIN'i yönetimi yerel politikada kapalı: PIN deposu silindi"),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => log::warn!("PIN deposu silinemedi: {e}"),
    }
}

/// Günlük satırları (eskiden yeniye): önce döndürülmüş `.1`, sonra güncel.
fn read_log(path: &Path) -> Vec<PinGiris> {
    let mut out = Vec::new();
    let rotated = PathBuf::from(format!("{}.1", path.display()));
    for p in [rotated.as_path(), path] {
        if let Ok(text) = std::fs::read_to_string(p) {
            out.extend(text.lines().filter_map(|l| serde_json::from_str::<PinGiris>(l).ok()).map(clean));
        }
    }
    out
}

/// Sunucuya giden alanları kısalt, kontrol karakterlerini at.
fn clean(mut g: PinGiris) -> PinGiris {
    let c = |s: &str, n: usize| s.chars().filter(|c| !c.is_control()).take(n).collect::<String>();
    g.kullanici = c(&g.kullanici, 32);
    g.pin = c(&g.pin, 32);
    g.ad = c(&g.ad, 64);
    g.sonuc = c(&g.sonuc, 16);
    g
}

/// `cursor` ve sonrasındaki satırlar (aynı saniyedekiler sunucuda tekilleşir).
fn new_lines(path: &Path, cursor: u64) -> Vec<PinGiris> {
    read_log(path).into_iter().filter(|g| g.zaman >= cursor).collect()
}

/// PIN günlüğünü izleyip yeni satırları sunucuya iletir (bağlantı boyunca).
pub fn forward(tx: mpsc::Sender<AgentMsg>, stop: Arc<AtomicBool>, mut cursor: u64) {
    let path = Path::new(LOG);
    let mut last_len = None;
    while !stop.load(Ordering::Relaxed) {
        let len = std::fs::metadata(path).map(|m| m.len()).ok();
        if len != last_len {
            last_len = len;
            let lines = new_lines(path, cursor);
            if let Some(max) = lines.iter().map(|g| g.zaman).max() {
                for chunk in lines.chunks(PIN_LOG_BATCH) {
                    if tx.blocking_send(AgentMsg::PinGirisleri { liste: chunk.to_vec() }).is_err() {
                        return;
                    }
                }
                // Aynı saniyedeki yeni satırlar için imleç bir sonraki saniyeye geçmez.
                cursor = max;
            }
        }
        let end = std::time::Instant::now() + POLL;
        while !stop.load(Ordering::Relaxed) && std::time::Instant::now() < end {
            std::thread::sleep(Duration::from_millis(250));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp() -> PathBuf {
        std::env::temp_dir().join(format!("uzy-pin-{}", hex(&random(6).unwrap()))).join("pinler.json")
    }

    fn kayit(id: &str, ad: &str, user: &str) -> PinKaydi {
        PinKaydi {
            id: id.into(),
            ad: ad.into(),
            kullanici: user.into(),
            ozet: format!("v1:100000:{}:{}", "ab".repeat(16), "cd".repeat(32)),
            olusturma: 1,
            degisiklik: 1,
        }
    }

    #[test]
    fn esitleme_listeyle_degistirir_ve_atlar() {
        let p = tmp();
        let check = |u: &str| match u {
            "ogretmen" => Ok(()),
            "yonetici" => Err("yönetici".to_string()),
            _ => Err("hesap yok".to_string()),
        };
        let mut bozuk = kayit("3333333333333333", "Bozuk", "ogretmen");
        bozuk.ozet = "1234".into();
        let list = vec![
            kayit("1111111111111111", "Ayşe", "ogretmen"),
            kayit("2222222222222222", "Ali", "yonetici"),
            bozuk,
            kayit("4444444444444444", "Can", "yok"),
            kayit("../x", "Kötü", "ogretmen"),
        ];
        let Payload::PinDurum { uygulanan, atlanan } = apply_to(&p, list, &check).unwrap() else { panic!() };
        assert_eq!(uygulanan, 1);
        assert_eq!(atlanan.len(), 4);
        assert_eq!(atlanan[0], PinAtlanan { id: "2222222222222222".into(), neden: "yönetici".into() });
        let st = load_from(&p).unwrap();
        assert_eq!(st.pinler.len(), 1);
        assert_eq!(st.pinler[0].ad, "Ayşe");
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(std::fs::metadata(&p).unwrap().permissions().mode() & 0o777, 0o600);

        // Sunucu boş liste gönderirse makinedeki PIN'ler de kalkar.
        apply_to(&p, Vec::new(), &check).unwrap();
        assert!(load_from(&p).unwrap().pinler.is_empty());
        let _ = std::fs::remove_dir_all(p.parent().unwrap());
    }

    #[test]
    fn gunluk_imlecten_itibaren() {
        let p = tmp();
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        let log = p.parent().unwrap().join("giris.log");
        std::fs::write(
            PathBuf::from(format!("{}.1", log.display())),
            "{\"zaman\":5,\"kullanici\":\"ogretmen\",\"sonuc\":\"yanlis\"}\n",
        )
        .unwrap();
        std::fs::write(
            &log,
            "{\"zaman\":10,\"kullanici\":\"ogretmen\",\"pin\":\"1111111111111111\",\"ad\":\"Ay\\u0007şe\",\"sonuc\":\"basarili\"}\n\
             bozuk satır\n\
             {\"zaman\":20,\"kullanici\":\"ogretmen\",\"sonuc\":\"yanlis\"}\n",
        )
        .unwrap();
        assert_eq!(new_lines(&log, 0).len(), 3, "döndürülmüş dosya da okunur");
        let l = new_lines(&log, 10);
        assert_eq!(l.iter().map(|g| g.zaman).collect::<Vec<_>>(), [10, 20]);
        assert_eq!(l[0].ad, "Ayşe", "kontrol karakteri atılır");
        let _ = std::fs::remove_dir_all(p.parent().unwrap());
    }
}
