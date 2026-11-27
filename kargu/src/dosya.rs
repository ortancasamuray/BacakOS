//! Dosya algılayıcısı (inotify):
//!
//! * `/tmp`, `/var/tmp`, `/dev/shm` ve her kullanıcının İndirilenler /
//!   Downloads dizini: yazılıp kapanan, taşınan ya da `chmod +x` alan
//!   dosyalar türüne bakılarak taranır (betik, ELF, paket, AppImage…).
//! * Tarayıcı eklenti dizinleri (Firefox/LibreWolf `extensions`,
//!   Chromium/Chrome/Brave `Extensions`): ekleme/silme.
//! * `/etc/ld.so.preload` oluşturulması/değişmesi.
//!
//! inotify yazan süreci söylemez; riskli dosya yürütülürse süreç
//! algılayıcısı (exec) ve `engelle` politikasında fanotify devreye girer.

use crate::olay::{Olay, Tur};
use crate::tara;
use serde_json::json;
use std::collections::HashMap;
use std::ffi::CString;
use std::path::{Path, PathBuf};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Izleme {
    Indirme,
    Gecici,
    Eklenti,
    Etc,
}

/// Taranmış dosyalar: yol → (sha256, skor). fanotify çalıştırma kararında
/// kullanılır (aynı dosya ikinci kez okunmaz).
pub type RiskOnbellegi = Arc<Mutex<HashMap<String, (Option<String>, u8)>>>;

pub struct DosyaIzleyici {
    gonder: Sender<Olay>,
    ek_dizinler: Vec<String>,
    onbellek: RiskOnbellegi,
}

// IN_DONT_FOLLOW: kullanıcının ~/Downloads'ı başka bir dizine (ör. /etc) sembolik
// bağ yapması o dizinin izini ele geçirmesin.
const DOSYA_MASKESI: u32 = libc::IN_CLOSE_WRITE | libc::IN_MOVED_TO | libc::IN_ATTRIB | libc::IN_DONT_FOLLOW;
const DIZIN_MASKESI: u32 = libc::IN_CREATE | libc::IN_MOVED_TO | libc::IN_DELETE | libc::IN_ONLYDIR | libc::IN_DONT_FOLLOW;
/// Taşmadan sonra dizin başına yeniden taranacak en çok girdi.
const YENIDEN_TARAMA_SINIRI: usize = 5000;

impl DosyaIzleyici {
    pub fn yeni(gonder: Sender<Olay>, ek_dizinler: Vec<String>, onbellek: RiskOnbellegi) -> Self {
        DosyaIzleyici { gonder, ek_dizinler, onbellek }
    }

    pub fn izlenecekler(&self) -> Vec<(PathBuf, Izleme, u32)> {
        let mut v: Vec<(PathBuf, Izleme, u32)> =
            self.ek_dizinler.iter().map(|d| (PathBuf::from(d), Izleme::Gecici, DOSYA_MASKESI)).collect();
        v.push((
            PathBuf::from("/etc"),
            Izleme::Etc,
            libc::IN_CLOSE_WRITE | libc::IN_MOVED_TO | libc::IN_CREATE | libc::IN_DONT_FOLLOW,
        ));
        for (_, ev) in crate::proc::ev_dizinleri() {
            for d in ["İndirilenler", "Downloads", "Indirilenler"] {
                v.push((ev.join(d), Izleme::Indirme, DOSYA_MASKESI));
            }
            for desen in [
                ".mozilla/firefox",
                ".librewolf",
                ".config/chromium",
                ".config/google-chrome",
                ".config/BraveSoftware/Brave-Browser",
            ] {
                let kok = ev.join(desen);
                let Ok(rd) = std::fs::read_dir(&kok) else { continue };
                for profil in rd.flatten() {
                    for alt in ["extensions", "Extensions"] {
                        let p = profil.path().join(alt);
                        if p.is_dir() {
                            v.push((p, Izleme::Eklenti, DIZIN_MASKESI | libc::IN_CREATE | libc::IN_DELETE));
                        }
                    }
                }
            }
        }
        v
    }

    pub fn calis(self) {
        let fd = unsafe { libc::inotify_init1(libc::IN_CLOEXEC) };
        if fd < 0 {
            let _ = self.gonder.send(Olay::yeni(Tur::KalkanDurumu, "dosya", "Dosya izleme başlatılamadı", json!({})));
            return;
        }
        let mut izler: HashMap<i32, (PathBuf, Izleme)> = HashMap::new();
        for (yol, tur, maske) in self.izlenecekler() {
            // Sembolik bağ olan dizin izlenmez (IN_DONT_FOLLOW bağın kendisini izlerdi).
            if std::fs::symlink_metadata(&yol).map(|m| !m.is_dir()).unwrap_or(true) {
                continue;
            }
            let Ok(c) = CString::new(yol.as_os_str().as_encoded_bytes()) else { continue };
            let wd = unsafe { libc::inotify_add_watch(fd, c.as_ptr(), maske) };
            // Aynı dizine ikinci kez eklenirse çekirdek aynı wd'yi döner; ilk tür kalsın.
            if wd >= 0 {
                izler.entry(wd).or_insert((yol, tur));
            }
        }
        let mut son_olay = std::time::SystemTime::now();
        let mut tampon = vec![0u8; 64 * 1024];
        loop {
            let n = unsafe { libc::read(fd, tampon.as_mut_ptr().cast(), tampon.len()) };
            if n <= 0 {
                continue;
            }
            let mut o = 0usize;
            let n = n as usize;
            while o + 16 <= n {
                let wd = i32::from_ne_bytes(tampon[o..o + 4].try_into().unwrap());
                let maske = u32::from_ne_bytes(tampon[o + 4..o + 8].try_into().unwrap());
                let uz = u32::from_ne_bytes(tampon[o + 12..o + 16].try_into().unwrap()) as usize;
                let ad_b = &tampon[o + 16..(o + 16 + uz).min(n)];
                let ad = String::from_utf8_lossy(ad_b.split(|b| *b == 0).next().unwrap_or(&[])).into_owned();
                o += 16 + uz;
                if maske & libc::IN_Q_OVERFLOW != 0 {
                    // Kapsama kaybı: sessiz kalmasın (Yüksek önem) ve kaçırılanları yakala.
                    let _ = self.gonder.send(
                        Olay::yeni(
                            Tur::KalkanDurumu,
                            "inotify-tasma",
                            "Dosya olayları taştı; izlenen dizinler yeniden taranıyor",
                            json!({}),
                        )
                        .isaret("izleme_kaybi"),
                    );
                    self.yeniden_tara(&izler, son_olay);
                    continue;
                }
                let Some((dizin, tur)) = izler.get(&wd).cloned() else { continue };
                if ad.is_empty() {
                    continue;
                }
                son_olay = std::time::SystemTime::now();
                self.olay(&dizin.join(&ad), tur, maske);
            }
        }
    }

    /// Taşmadan sonra: geçici ve İndirilenler dizinlerinde son işlenen olaydan
    /// (biraz öncesinden) beri değişen dosyaları yeniden değerlendirir.
    fn yeniden_tara(&self, izler: &HashMap<i32, (PathBuf, Izleme)>, son_olay: std::time::SystemTime) {
        use std::os::unix::fs::MetadataExt;
        let esik = son_olay
            .checked_sub(std::time::Duration::from_secs(5))
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|d| d.as_secs() as i64)
            .unwrap_or(0);
        for (dizin, tur) in izler.values() {
            if !matches!(tur, Izleme::Gecici | Izleme::Indirme) {
                continue;
            }
            let Ok(rd) = std::fs::read_dir(dizin) else { continue };
            for g in rd.flatten().take(YENIDEN_TARAMA_SINIRI) {
                let Ok(md) = g.metadata() else { continue };
                if md.is_file() && md.mtime().max(md.ctime()) >= esik {
                    self.olay(&g.path(), *tur, libc::IN_CLOSE_WRITE);
                }
            }
        }
    }

    fn olay(&self, yol: &Path, tur: Izleme, maske: u32) {
        let yol_s = yol.to_string_lossy().into_owned();
        match tur {
            Izleme::Etc => {
                if yol.file_name().is_some_and(|f| f == "ld.so.preload") {
                    let icerik = std::fs::read_to_string(yol).unwrap_or_default();
                    let o = Olay::yeni(
                        Tur::LdPreload,
                        "/etc/ld.so.preload",
                        "/etc/ld.so.preload değişti",
                        json!({"yol": yol_s, "icerik": icerik.chars().take(500).collect::<String>()}),
                    )
                    .isaret("ld_so_preload");
                    let _ = self.gonder.send(o);
                }
            }
            Izleme::Eklenti => {
                let ne = if maske & libc::IN_DELETE != 0 { "silindi" } else { "eklendi" };
                let tarayici = yol_s
                    .split('/')
                    .find(|p| [".mozilla", ".librewolf", "chromium", "google-chrome", "BraveSoftware"].contains(p))
                    .unwrap_or("tarayıcı")
                    .trim_start_matches('.')
                    .to_string();
                let o = Olay::yeni(
                    Tur::TarayiciRiski,
                    format!("eklenti {yol_s}"),
                    format!("{tarayici} eklentisi {ne}: {}", yol.file_name().map(|f| f.to_string_lossy()).unwrap_or_default()),
                    json!({"yol": yol_s, "degisiklik": ne, "tarayici": tarayici}),
                )
                .isaret("eklenti_degisikligi");
                let _ = self.gonder.send(o);
            }
            Izleme::Indirme | Izleme::Gecici => {
                if let Some(o) = dosya_olayi(&yol_s, tur == Izleme::Indirme, &self.onbellek) {
                    let _ = self.gonder.send(o);
                }
            }
        }
    }
}

/// Dosyayı tarar; riskli tür değilse `None`.
pub fn dosya_olayi(yol: &str, indirme: bool, onbellek: &RiskOnbellegi) -> Option<Olay> {
    // Kullanıcı dizini ve dosya adını değiştirebilir: hiçbir bileşende bağ
    // izlemeden, FIFO'da beklemeden aç; sahip/boy açılan tanımlayıcıdan gelir.
    let mut f = crate::guvenli::duzenli_ac(yol).ok()?;
    let md = f.metadata().ok()?;
    let r = tara::rapor(yol, &mut f).ok()?;
    if !r.ilgili_mi() {
        return None;
    }
    let ozet = crate::sha256::dosya_ozeti(&mut f, 64 * 1024 * 1024);
    let mut isaretler = r.isaretler.clone();
    if indirme {
        isaretler.push("indirme_dizini");
    } else if crate::proc::gecici_mi(yol) {
        isaretler.push("gecici_dizin");
    }
    use std::os::unix::fs::MetadataExt;
    let mut o = Olay::yeni(
        Tur::TehlikeliDosya,
        yol.to_string(),
        format!("{} oluştu", yol.rsplit('/').next().unwrap_or(yol)),
        json!({
            "yol": yol, "boy": r.boy, "sha256": ozet, "sahip_uid": md.uid(),
            "sahip": crate::proc::kullanici_adi(md.uid()),
            "tur": {"elf": r.tur.elf, "shebang": r.tur.shebang, "uzanti": r.tur.uzanti},
            "onizleme": r.onizleme,
        }),
    )
    .isaretler(isaretler);
    let skor = crate::kural::degerlendir(&o).skor;
    if let Ok(mut m) = onbellek.lock() {
        if m.len() > 10_000 {
            m.clear();
        }
        m.insert(yol.to_string(), (ozet, skor));
    }
    if r.onizleme.is_empty() {
        o.veri.as_object_mut().map(|x| x.remove("onizleme"));
    }
    Some(o)
}
