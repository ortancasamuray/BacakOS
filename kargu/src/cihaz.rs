//! Dış cihaz algılayıcısı: çekirdek uevent'leri (NETLINK_KOBJECT_UEVENT,
//! udev'den bağımsız — udevd ölse de çalışır) + sysfs.
//!
//! * `usb/usb_device` takılınca kimlik (vid:pid:seri, üretici, ad) okunur;
//!   ardından gelen `usb_interface` olaylarından sınıflar (HID 03,
//!   depolama 08, ağ 02/0a/e0…) ~700 ms toplanır ve TEK olay üretilir.
//! * `net` (yeni ağ arayüzü), `thunderbolt` ve önyükleme sonrası `pci`.
//! * Politika `engelle`: açılışta kök hub'ların `authorized_default` değeri
//!   0 yapılır; yeni cihaz yetkisiz gelir, izin listesindeyse 1 yazılır.
//!   Kargu düzgün kapanırken eski değerler geri yüklenir (fail-safe);
//!   çökerse yeni USB cihazları yetkisiz kalır (fail-closed) — systemd
//!   hizmeti hemen yeniden başlatır.

use crate::ayar::Politika;
use crate::izin::Izinler;
use crate::olay::{Olay, Tur};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc::Sender;
use std::sync::{Arc, RwLock};
use std::time::{Duration, Instant};

#[derive(Debug, Clone, PartialEq)]
pub struct Uevent {
    pub eylem: String,
    pub devpath: String,
    pub alt_sistem: String,
    pub devtype: String,
    pub alanlar: HashMap<String, String>,
}

/// Çekirdek uevent iletisi: `add@/devices/...\0ACTION=add\0DEVPATH=...\0...`.
/// udevd'nin yeniden yayınladığı `libudev` iletileri (başı "libudev") atlanır.
pub fn uevent_ayristir(b: &[u8]) -> Option<Uevent> {
    if b.starts_with(b"libudev") {
        return None;
    }
    let mut alanlar = HashMap::new();
    for parca in b.split(|c| *c == 0).skip(1) {
        let s = String::from_utf8_lossy(parca);
        if let Some((k, v)) = s.split_once('=') {
            alanlar.insert(k.to_string(), v.to_string());
        }
    }
    Some(Uevent {
        eylem: alanlar.get("ACTION")?.clone(),
        devpath: alanlar.get("DEVPATH")?.clone(),
        alt_sistem: alanlar.get("SUBSYSTEM").cloned().unwrap_or_default(),
        devtype: alanlar.get("DEVTYPE").cloned().unwrap_or_default(),
        alanlar,
    })
}

#[derive(Debug, Clone, Default)]
pub struct UsbKimlik {
    pub vid: String,
    pub pid: String,
    pub seri: String,
    pub uretici: String,
    pub urun: String,
    /// `/sys/bus/usb/devices/<veri_yolu>` (ör. `1-2.3`).
    pub veri_yolu: String,
    pub sinif: String,
}

impl UsbKimlik {
    pub fn sysfs_oku(dizin: &Path) -> Option<UsbKimlik> {
        let oku = |a: &str| std::fs::read_to_string(dizin.join(a)).map(|s| s.trim().to_string()).unwrap_or_default();
        let vid = oku("idVendor");
        if vid.is_empty() {
            return None;
        }
        Some(UsbKimlik {
            vid,
            pid: oku("idProduct"),
            seri: oku("serial"),
            uretici: oku("manufacturer"),
            urun: oku("product"),
            veri_yolu: dizin.file_name()?.to_string_lossy().into_owned(),
            sinif: oku("bDeviceClass"),
        })
    }
    pub fn izin_anahtari(&self) -> String {
        let seri = if self.seri.is_empty() { "*" } else { &self.seri };
        format!("{}:{}:{}", self.vid, self.pid, seri).to_lowercase()
    }
    pub fn ad(&self) -> String {
        let s = format!("{} {}", self.uretici, self.urun).trim().to_string();
        if s.is_empty() {
            "adsız USB cihazı".into()
        } else {
            s
        }
    }
}

pub fn sinif_adi(sinif: u8) -> &'static str {
    match sinif {
        0x01 => "ses",
        0x02 => "iletişim (CDC)",
        0x03 => "HID (klavye/fare)",
        0x06 => "görüntü",
        0x07 => "yazıcı",
        0x08 => "yığın depolama",
        0x09 => "hub",
        0x0a => "CDC veri",
        0x0b => "akıllı kart",
        0x0e => "video",
        0xe0 => "kablosuz denetleyici",
        0xef => "çok amaçlı",
        0xfe => "uygulamaya özel",
        0xff => "üreticiye özel",
        _ => "diğer",
    }
}

/// Arayüz sınıflarından işaretler.
pub fn sinif_isaretleri(siniflar: &[(u8, u8, u8)]) -> Vec<&'static str> {
    let mut v = Vec::new();
    let hid = siniflar.iter().any(|s| s.0 == 0x03);
    let klavye = siniflar.iter().any(|s| *s == (0x03, 0x01, 0x01));
    let depolama = siniflar.iter().any(|s| s.0 == 0x08);
    let ag = siniflar.iter().any(|s| matches!(s.0, 0x02 | 0x0a | 0xe0) || (s.0 == 0xef && s.1 == 0x04));
    if hid {
        v.push("hid");
    }
    if (hid || klavye) && depolama {
        v.push("hid_ve_depolama");
    }
    if depolama {
        v.push("depolama");
    }
    if ag {
        v.push("ag_adaptoru");
    }
    v
}

fn interface_coz(s: &str) -> Option<(u8, u8, u8)> {
    let mut p = s.split('/').map(|x| x.parse::<u8>().ok());
    Some((p.next()??, p.next()??, p.next()??))
}

struct Bekleyen {
    kimlik: UsbKimlik,
    devpath: String,
    siniflar: Vec<(u8, u8, u8)>,
    son: Instant,
    engellendi: bool,
}

pub struct CihazIzleyici {
    gonder: Sender<Olay>,
    izinler: Arc<RwLock<Izinler>>,
    politika: Politika,
    baslangic: Instant,
    bekleyenler: HashMap<String, Bekleyen>,
    takili: HashMap<String, UsbKimlik>,
}

const TOPLAMA: Duration = Duration::from_millis(700);

impl CihazIzleyici {
    pub fn yeni(gonder: Sender<Olay>, izinler: Arc<RwLock<Izinler>>, politika: Politika) -> Self {
        CihazIzleyici {
            gonder,
            izinler,
            politika,
            baslangic: Instant::now(),
            bekleyenler: HashMap::new(),
            takili: HashMap::new(),
        }
    }

    pub fn calis(mut self) {
        let fd = match uevent_soketi() {
            Ok(fd) => fd,
            Err(e) => {
                let _ = self.gonder.send(Olay::yeni(
                    Tur::KalkanDurumu,
                    "cihaz",
                    format!("Cihaz izleme başlatılamadı: {e}"),
                    json!({"hata": e.to_string()}),
                ));
                return;
            }
        };
        // Takılı cihazlar: kimlik önbelleği (çıkarılınca ad göstermek için).
        for k in mevcut_usb_cihazlari() {
            self.takili.insert(k.veri_yolu.clone(), k);
        }
        if self.politika == Politika::Engelle {
            self.acilista_uzlastir();
        }
        let mut tampon = vec![0u8; 16 * 1024];
        loop {
            let n = unsafe { libc::recv(fd, tampon.as_mut_ptr().cast(), tampon.len(), 0) };
            if n > 0 {
                if let Some(u) = uevent_ayristir(&tampon[..n as usize]) {
                    self.isle(u);
                }
            }
            self.bekleyenleri_bosalt(false);
        }
    }

    /// `engelle`: Kargu çalışmıyorken (makine kapalıyken, yeniden başlatma
    /// arasında) takılan ve çekirdeğin yetkilendirdiği cihazları yakalar.
    /// İzin listesinde olmayan her takılı cihaz yetkisiz bırakılır ve bildirilir.
    fn acilista_uzlastir(&mut self) {
        let izin = self.izin();
        let mut cihazlar: Vec<UsbKimlik> = self.takili.values().cloned().collect();
        cihazlar.sort_by(|a, b| a.veri_yolu.cmp(&b.veri_yolu));
        for k in cihazlar {
            if k.sinif == "09" || k.veri_yolu.starts_with("usb") || izin.cihaz_izinli(&k.vid, &k.pid, &k.seri) {
                continue;
            }
            let dizin = PathBuf::from(format!("/sys/bus/usb/devices/{}", k.veri_yolu));
            let yetkili = std::fs::read_to_string(dizin.join("authorized")).map(|s| s.trim() == "1").unwrap_or(false);
            let engellendi = !yetkili || std::fs::write(dizin.join("authorized"), "0").is_ok();
            let devpath = std::fs::canonicalize(&dizin)
                .map(|p| p.to_string_lossy().trim_start_matches("/sys").to_string())
                .unwrap_or_default();
            let mut o = usb_olayi(&k, &devpath, &arayuz_siniflari(&dizin), engellendi);
            o.baslik = format!("{} (Kargu başlamadan önce takılmış)", o.baslik);
            let _ = self.gonder.send(o);
        }
    }

    fn izin(&self) -> Izinler {
        self.izinler.read().map(|i| i.clone()).unwrap_or_default()
    }

    pub fn isle(&mut self, u: Uevent) {
        match (u.alt_sistem.as_str(), u.devtype.as_str(), u.eylem.as_str()) {
            ("usb", "usb_device", "add") => {
                let dizin = PathBuf::from(format!("/sys{}", u.devpath));
                let Some(mut k) = UsbKimlik::sysfs_oku(&dizin) else { return };
                if k.vid.is_empty() {
                    k.vid = u.alanlar.get("PRODUCT").and_then(|p| p.split('/').next()).unwrap_or("").into();
                }
                let izinli = self.izin().cihaz_izinli(&k.vid, &k.pid, &k.seri);
                let mut engellendi = false;
                if self.politika == Politika::Engelle {
                    if izinli {
                        let _ = std::fs::write(dizin.join("authorized"), "1");
                    } else {
                        // authorized_default=0 sayesinde zaten yetkisiz; yine de yaz.
                        engellendi = std::fs::write(dizin.join("authorized"), "0").is_ok();
                    }
                }
                self.takili.insert(k.veri_yolu.clone(), k.clone());
                // Hub'lar ve izinli cihazlar için yalnız önbellek; olay yok.
                if izinli || k.sinif == "09" {
                    return;
                }
                self.bekleyenler.insert(
                    u.devpath.clone(),
                    Bekleyen { kimlik: k, devpath: u.devpath, siniflar: Vec::new(), son: Instant::now(), engellendi },
                );
            }
            ("usb", "usb_interface", "add") => {
                let ust = u.devpath.rsplit_once('/').map(|(a, _)| a.to_string()).unwrap_or_default();
                if let (Some(b), Some(s)) = (self.bekleyenler.get_mut(&ust), u.alanlar.get("INTERFACE").and_then(|s| interface_coz(s))) {
                    if !b.siniflar.contains(&s) {
                        b.siniflar.push(s);
                    }
                    b.son = Instant::now();
                }
            }
            ("usb", "usb_device", "remove") => {
                let veri_yolu = u.devpath.rsplit('/').next().unwrap_or("").to_string();
                self.bekleyenler.remove(&u.devpath);
                let k = self.takili.remove(&veri_yolu);
                let kimlik = k.as_ref().map(|k| k.izin_anahtari()).unwrap_or_else(|| veri_yolu.clone());
                let _ = self.gonder.send(Olay::yeni(
                    Tur::CihazCikarildi,
                    format!("usb {kimlik}"),
                    format!("{} çıkarıldı", k.as_ref().map(|k| k.ad()).unwrap_or_else(|| "USB cihazı".into())),
                    json!({"kimlik": kimlik, "veri_yolu": veri_yolu}),
                ));
            }
            ("net", _, "add") => {
                let ad = u.alanlar.get("INTERFACE").cloned().unwrap_or_default();
                if ad.is_empty() || u.devpath.contains("/virtual/") || self.baslangic.elapsed() < Duration::from_secs(5) {
                    return;
                }
                let surucu = std::fs::read_link(format!("/sys/class/net/{ad}/device/driver"))
                    .ok()
                    .and_then(|p| p.file_name().map(|f| f.to_string_lossy().into_owned()))
                    .unwrap_or_default();
                let _ = self.gonder.send(
                    Olay::yeni(
                        Tur::CihazTakildi,
                        format!("net {ad}"),
                        format!("Yeni ağ arayüzü: {ad}"),
                        json!({"ad": format!("ağ arayüzü {ad}"), "kimlik": ad, "surucu": surucu, "devpath": u.devpath, "alt_sistem": "net"}),
                    )
                    .isaret("ag_adaptoru"),
                );
            }
            ("thunderbolt", _, "add") | ("pci", _, "add") => {
                if u.alt_sistem == "pci" && self.baslangic.elapsed() < Duration::from_secs(10) {
                    return;
                }
                let dizin = PathBuf::from(format!("/sys{}", u.devpath));
                let oku = |a: &str| std::fs::read_to_string(dizin.join(a)).map(|s| s.trim().to_string()).unwrap_or_default();
                let ad = format!("{} {}", oku("vendor_name"), oku("device_name")).trim().to_string();
                let kimlik = u.alanlar.get("PCI_ID").cloned().unwrap_or_else(|| u.devpath.rsplit('/').next().unwrap_or("").into());
                let _ = self.gonder.send(
                    Olay::yeni(
                        Tur::CihazTakildi,
                        format!("{} {kimlik}", u.alt_sistem),
                        format!("Yeni {} cihazı", u.alt_sistem),
                        json!({"ad": if ad.is_empty() { u.alt_sistem.clone() } else { ad }, "kimlik": kimlik,
                               "alt_sistem": u.alt_sistem, "devpath": u.devpath,
                               "yetkili": oku("authorized")}),
                    )
                    .isaret("thunderbolt"),
                );
            }
            _ => {}
        }
    }

    /// Toplama süresi dolan USB cihazlarını olaya çevirir.
    pub fn bekleyenleri_bosalt(&mut self, hepsi: bool) {
        let simdi = Instant::now();
        let hazir: Vec<String> = self
            .bekleyenler
            .iter()
            .filter(|(_, b)| hepsi || simdi.duration_since(b.son) >= TOPLAMA)
            .map(|(k, _)| k.clone())
            .collect();
        for k in hazir {
            let Some(b) = self.bekleyenler.remove(&k) else { continue };
            let _ = self.gonder.send(usb_olayi(&b.kimlik, &b.devpath, &b.siniflar, b.engellendi));
        }
    }
}

pub fn usb_olayi(k: &UsbKimlik, devpath: &str, siniflar: &[(u8, u8, u8)], engellendi: bool) -> Olay {
    let sinif_listesi: Vec<Value> = siniflar
        .iter()
        .map(|s| json!({"sinif": format!("{:02x}/{:02x}/{:02x}", s.0, s.1, s.2), "ad": sinif_adi(s.0)}))
        .collect();
    let mut o = Olay::yeni(
        Tur::CihazTakildi,
        format!("usb {}", k.izin_anahtari()),
        format!("{} takıldı", k.ad()),
        json!({
            "ad": k.ad(), "kimlik": format!("{}:{}", k.vid, k.pid), "seri": k.seri,
            "uretici": k.uretici, "urun": k.urun, "veri_yolu": k.veri_yolu, "devpath": devpath,
            "arayuzler": sinif_listesi, "izin_anahtari": k.izin_anahtari(), "alt_sistem": "usb",
        }),
    )
    .isaret("izin_listesinde_yok")
    .isaretler(sinif_isaretleri(siniflar));
    if engellendi {
        o = o.isaret("engellendi");
    }
    o
}

pub fn mevcut_usb_cihazlari() -> Vec<UsbKimlik> {
    let Ok(rd) = std::fs::read_dir("/sys/bus/usb/devices") else { return Vec::new() };
    rd.flatten()
        .filter(|e| !e.file_name().to_string_lossy().contains(':'))
        .filter_map(|e| UsbKimlik::sysfs_oku(&e.path()))
        .collect()
}

/// `engelle` politikasında kök hub'ların varsayılan yetkisini kapatır;
/// eski değerleri döner (kapanışta geri yüklemek için).
pub fn varsayilan_yetkiyi_kapat() -> Vec<(PathBuf, String)> {
    let mut eski = Vec::new();
    let Ok(rd) = std::fs::read_dir("/sys/bus/usb/devices") else { return eski };
    for e in rd.flatten() {
        let p = e.path().join("authorized_default");
        if e.file_name().to_string_lossy().starts_with("usb") {
            if let Ok(d) = std::fs::read_to_string(&p) {
                if std::fs::write(&p, "0").is_ok() {
                    eski.push((p, d.trim().to_string()));
                }
            }
        }
    }
    eski
}

pub fn varsayilan_yetkiyi_geri_yukle(eski: &[(PathBuf, String)]) {
    for (p, d) in eski {
        let _ = std::fs::write(p, d);
    }
}

/// İzin listesi yoksa takılı cihazlarla başlatır (ilk kurulumda kendi
/// klavyeniz engellenmesin).
pub fn izin_listesini_tohumla(yol: &str) -> usize {
    let metin = std::fs::read_to_string(yol).unwrap_or_default();
    if metin.lines().any(|s| s.trim_start().starts_with("cihaz ")) {
        return 0;
    }
    let mut n = 0;
    for k in mevcut_usb_cihazlari() {
        if k.sinif == "09" {
            continue; // kök/ara hub'lar
        }
        if crate::izin::ekle(yol, &format!("cihaz {}", k.izin_anahtari()), &format!("ilk açılışta takılı: {}", k.ad())).is_ok() {
            n += 1;
        }
    }
    n
}

/// `engelle` politikasına geçilirken: takılı olup izin listesinde olmayan
/// cihazları listeye ekler (o an kullanılan klavye/fare geçişte engellenmesin).
pub fn takili_cihazlari_izinle(yol: &str, izin: &Izinler) -> usize {
    let mut n = 0;
    for k in mevcut_usb_cihazlari() {
        if k.sinif == "09" || izin.cihaz_izinli(&k.vid, &k.pid, &k.seri) {
            continue;
        }
        let aciklama = format!("engelle politikasına geçerken takılı: {}", k.ad());
        if crate::izin::ekle(yol, &format!("cihaz {}", k.izin_anahtari()), &aciklama).is_ok() {
            n += 1;
        }
    }
    n
}

/// Arayüz sınıfları (`<veri_yolu>:*/bInterfaceClass…`).
fn arayuz_siniflari(dizin: &Path) -> Vec<(u8, u8, u8)> {
    let Ok(rd) = std::fs::read_dir(dizin) else { return Vec::new() };
    let mut v = Vec::new();
    for e in rd.flatten() {
        if !e.file_name().to_string_lossy().contains(':') {
            continue;
        }
        let oku = |a: &str| {
            std::fs::read_to_string(e.path().join(a)).ok().and_then(|s| u8::from_str_radix(s.trim(), 16).ok())
        };
        if let (Some(c), Some(sc), Some(pr)) = (oku("bInterfaceClass"), oku("bInterfaceSubClass"), oku("bInterfaceProtocol")) {
            if !v.contains(&(c, sc, pr)) {
                v.push((c, sc, pr));
            }
        }
    }
    v
}

fn uevent_soketi() -> std::io::Result<i32> {
    unsafe {
        let fd = libc::socket(libc::AF_NETLINK, libc::SOCK_DGRAM | libc::SOCK_CLOEXEC, libc::NETLINK_KOBJECT_UEVENT);
        if fd < 0 {
            return Err(std::io::Error::last_os_error());
        }
        let mut adr: libc::sockaddr_nl = std::mem::zeroed();
        adr.nl_family = libc::AF_NETLINK as u16;
        adr.nl_groups = 1;
        if libc::bind(fd, (&adr as *const libc::sockaddr_nl).cast(), std::mem::size_of::<libc::sockaddr_nl>() as u32) < 0 {
            let e = std::io::Error::last_os_error();
            libc::close(fd);
            return Err(e);
        }
        let boy: libc::c_int = 4 * 1024 * 1024;
        libc::setsockopt(fd, libc::SOL_SOCKET, libc::SO_RCVBUFFORCE, (&boy as *const i32).cast(), 4);
        // Toplama süresi dolan cihazlar için recv düzenli uyansın.
        let tv = libc::timeval { tv_sec: 0, tv_usec: 200_000 };
        libc::setsockopt(fd, libc::SOL_SOCKET, libc::SO_RCVTIMEO, (&tv as *const libc::timeval).cast(), std::mem::size_of::<libc::timeval>() as u32);
        Ok(fd)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uevent_ayristirma() {
        let ham = b"add@/devices/pci0000:00/0000:00:14.0/usb1/1-2\0ACTION=add\0DEVPATH=/devices/pci0000:00/0000:00:14.0/usb1/1-2\0SUBSYSTEM=usb\0DEVTYPE=usb_device\0PRODUCT=46d/c31c/6400\0SEQNUM=4242\0";
        let u = uevent_ayristir(ham).unwrap();
        assert_eq!(u.eylem, "add");
        assert_eq!(u.alt_sistem, "usb");
        assert_eq!(u.devtype, "usb_device");
        assert!(u.devpath.ends_with("/1-2"));
        assert_eq!(uevent_ayristir(b"libudev\0\xfe\xed"), None);
    }

    #[test]
    fn badusb_isaretleri() {
        let s = sinif_isaretleri(&[(3, 1, 1), (8, 6, 80)]);
        assert_eq!(s, vec!["hid", "hid_ve_depolama", "depolama"]);
        assert_eq!(sinif_isaretleri(&[(0xe0, 1, 3)]), vec!["ag_adaptoru"]);
        assert_eq!(interface_coz("3/1/1"), Some((3, 1, 1)));
    }

    #[test]
    fn toplama_tek_olay_uretir() {
        let (tx, rx) = std::sync::mpsc::channel();
        let mut c = CihazIzleyici::yeni(tx, Arc::new(RwLock::new(Izinler::default())), Politika::Uyar);
        let k = UsbKimlik { vid: "dead".into(), pid: "beef".into(), seri: "S1".into(), veri_yolu: "1-9".into(), ..Default::default() };
        c.bekleyenler.insert(
            "/d/usb1/1-9".into(),
            Bekleyen { kimlik: k, devpath: "/d/usb1/1-9".into(), siniflar: vec![], son: Instant::now(), engellendi: false },
        );
        let arayuz = |i: &str| Uevent {
            eylem: "add".into(),
            devpath: format!("/d/usb1/1-9/1-9:1.{i}"),
            alt_sistem: "usb".into(),
            devtype: "usb_interface".into(),
            alanlar: [("INTERFACE".to_string(), if i == "0" { "3/1/1" } else { "8/6/80" }.to_string())].into(),
        };
        c.isle(arayuz("0"));
        c.isle(arayuz("1"));
        c.bekleyenleri_bosalt(true);
        let o = rx.try_recv().unwrap();
        assert!(rx.try_recv().is_err());
        assert_eq!(o.ozne, "usb dead:beef:s1");
        assert!(o.var_mi("hid_ve_depolama"));
        let d = crate::kural::degerlendir(&o);
        assert_eq!(d.onem, crate::olay::Onem::Kritik);
    }
}
