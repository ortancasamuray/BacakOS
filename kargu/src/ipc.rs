//! Yerel IPC: `/run/kargu/kargu.sock` (0660 root:kargu), satır başına bir
//! JSON. Kimlik doğrulama çekirdekten: SO_PEERCRED (uid/pid) + sürecin
//! grupları. Ağ yok, parola yok, imza anahtarı çalınamaz.
//!
//! * okuma (abone, son_olaylar, portlar, durum): root, `okuyucu_grubu` ya da
//!   `yonetici_grubu` üyesi;
//! * eylem: root ya da `yonetici_grubu` (varsayılan sudo) üyesi.
//!
//! İstekler: `{"istek":"abone"}`, `{"istek":"son_olaylar","adet":50}`,
//! `{"istek":"portlar"}`, `{"istek":"durum"}`,
//! `{"istek":"eylem","eylem":"sureci_sonlandir","hedef":"1234"}`.
//!
//! Merkezî yönetim (`calisma_kipi = istemci`): Uzak Yönetim ajanı (root)
//! `{"istek":"uzak_abone"}` ile olay akışını alıp kayıtlı sunucuya iletir;
//! sunucunun istediği eylemler `"uzak": true` ile gelir ve `uzak_eylem`
//! ayarına göre süzülür. `bagimsiz` kipte ikisi de reddedilir.

use crate::ayar::{Ayar, CalismaKipi};
use crate::izin::Izinler;
use crate::kural::EylemTuru;
use serde_json::{json, Value};
use std::collections::VecDeque;
use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{sync_channel, SyncSender, TrySendError};
use std::sync::{Arc, Mutex, RwLock};
use std::time::Instant;

/// Okuyucuların toplam yuvası; yöneticiler (root/yönetici grubu) için ayrıca
/// `YONETICI_EK` yuva hep ayrılır, böylece okuyucular onları dışarıda bırakamaz.
const EN_COK_ISTEMCI: usize = 32;
const YONETICI_EK: usize = 16;
/// Yönetici olmayan bir kullanıcının aynı anda tutabileceği bağlantı.
const KULLANICI_BASINA: usize = 4;
/// İstek bağlantısında yanıt bekleyen boşta istemci bu süre sonra düşer.
const BOSTA_SURE: std::time::Duration = std::time::Duration::from_secs(60);
/// Aboneye yazma bu süreyi aşarsa (okumayan abone) bağlantı düşer.
const YAZMA_SURE: std::time::Duration = std::time::Duration::from_secs(10);
const EN_UZUN_SATIR: usize = 64 * 1024;
const SON_OLAY_SAYISI: usize = 500;

pub struct Paylasim {
    pub ayar: Ayar,
    /// Ayar dosyası (panelden politika değişikliği buraya yazılır).
    pub ayar_yolu: String,
    giris: Mutex<Option<std::sync::mpsc::Sender<crate::analiz::Giris>>>,
    pub izinler: Arc<RwLock<Izinler>>,
    aboneler: Mutex<Vec<SyncSender<String>>>,
    son: Mutex<VecDeque<(u64, Value)>>,
    yz: Mutex<Value>,
    baslangic: Instant,
    bastirilan: AtomicU64,
    yz_kuyruk_dolu: AtomicU64,
    yayinlanan: AtomicU64,
    /// Olayları merkeze ileten açık `uzak_abone` bağlantıları.
    uzak_abone: AtomicU64,
    istemci: Mutex<Yuvalar>,
}

/// IPC bağlantı yuvaları: toplam ve kullanıcı başına sayaç.
#[derive(Default)]
pub struct Yuvalar {
    toplam: usize,
    uid: std::collections::HashMap<u32, usize>,
}

impl Yuvalar {
    /// Yeni bağlantıya yuva verilir mi? Verilirse sayaçlar artar.
    pub fn al(&mut self, uid: u32, yonetim: bool) -> bool {
        let n = self.uid.get(&uid).copied().unwrap_or(0);
        let izin = if yonetim {
            self.toplam < EN_COK_ISTEMCI + YONETICI_EK
        } else {
            self.toplam < EN_COK_ISTEMCI && n < KULLANICI_BASINA
        };
        if izin {
            self.toplam += 1;
            *self.uid.entry(uid).or_insert(0) += 1;
        }
        izin
    }

    pub fn birak(&mut self, uid: u32) {
        self.toplam = self.toplam.saturating_sub(1);
        if let Some(n) = self.uid.get_mut(&uid) {
            *n -= 1;
            if *n == 0 {
                self.uid.remove(&uid);
            }
        }
    }
}

impl Paylasim {
    pub fn yeni(ayar: Ayar, ayar_yolu: &str, izinler: Arc<RwLock<Izinler>>) -> Arc<Self> {
        let yz = json!({"etkin": ayar.yz_etkin, "model": ayar.yz_model});
        Arc::new(Paylasim {
            ayar,
            ayar_yolu: ayar_yolu.to_string(),
            giris: Mutex::new(None),
            izinler,
            aboneler: Mutex::new(Vec::new()),
            son: Mutex::new(VecDeque::new()),
            yz: Mutex::new(yz),
            baslangic: Instant::now(),
            bastirilan: AtomicU64::new(0),
            yz_kuyruk_dolu: AtomicU64::new(0),
            yayinlanan: AtomicU64::new(0),
            uzak_abone: AtomicU64::new(0),
            istemci: Mutex::new(Yuvalar::default()),
        })
    }

    /// Tüm abonelere gönderir; kuyruğu dolan (okumayan) abone düşürülür.
    pub fn yayinla(&self, v: &Value) {
        self.yayinlanan.fetch_add(1, Ordering::Relaxed);
        let satir = v.to_string();
        if let Ok(mut a) = self.aboneler.lock() {
            a.retain(|tx| !matches!(tx.try_send(satir.clone()), Err(TrySendError::Full(_)) | Err(TrySendError::Disconnected(_))));
        }
    }

    pub fn son_ekle(&self, id: u64, v: Value) {
        if let Ok(mut s) = self.son.lock() {
            if s.len() >= SON_OLAY_SAYISI {
                s.pop_front();
            }
            s.push_back((id, v));
        }
    }

    pub fn son_guncelle(&self, id: u64, v: Value) {
        if let Ok(mut s) = self.son.lock() {
            if let Some(x) = s.iter_mut().find(|(i, _)| *i == id) {
                x.1 = v;
            }
        }
    }

    pub fn bastirilan_artir(&self) {
        self.bastirilan.fetch_add(1, Ordering::Relaxed);
    }
    pub fn yz_kuyruk_dolu_artir(&self) {
        self.yz_kuyruk_dolu.fetch_add(1, Ordering::Relaxed);
    }
    pub fn yz_durumu_yaz(&self, i: &crate::yz::YzIstemci, etkin: bool) {
        if let Ok(mut y) = self.yz.lock() {
            *y = crate::analiz::yz_durum_json(i, etkin);
        }
    }

    /// Analiz hattının girişi (YZ'ye yeniden sorma istekleri için).
    pub fn giris_bagla(&self, tx: std::sync::mpsc::Sender<crate::analiz::Giris>) {
        *self.giris.lock().unwrap() = Some(tx);
    }

    /// Son 24 saatte yayınlanan olayların önem dağılımı.
    fn olay_sayilari(&self) -> Value {
        let sinir = crate::simdi_ms().saturating_sub(24 * 3600 * 1000);
        let mut sayac = std::collections::BTreeMap::<String, u64>::new();
        let mut son_onemli: Option<u64> = None;
        for (_, v) in self.son.lock().unwrap().iter() {
            if v.pointer("/olay/zaman_ms").and_then(Value::as_u64).unwrap_or(0) < sinir {
                continue;
            }
            let onem = v.pointer("/degerlendirme/onem").and_then(Value::as_str).unwrap_or("bilgi").to_string();
            if onem == "kritik" || onem == "yüksek" {
                son_onemli = v.pointer("/olay/zaman_ms").and_then(Value::as_u64).or(son_onemli);
            }
            *sayac.entry(onem).or_default() += 1;
        }
        json!({"onem": sayac, "son_onemli_ms": son_onemli})
    }

    fn durum(&self, yetki: Yetki) -> Value {
        json!({
            "yetki": {"okuma": yetki.okuma, "yonetim": yetki.yonetim, "yonetici_grubu": self.ayar.yonetici_grubu},
            "son_24_saat": self.olay_sayilari(),
            "sertlik": {
                "uygun": crate::sertlik::denetle().iter().filter(|b| b.uygun).count(),
                "toplam": crate::sertlik::PROFIL.len(),
            },
            "yz_ayar": {"etkin": self.ayar.yz_etkin, "model": self.ayar.yz_model, "adres": self.ayar.yz_adres, "esik": self.ayar.yz_esik},
            "tur": "durum",
            "surum": env!("CARGO_PKG_VERSION"),
            "calisma_suresi_sn": self.baslangic.elapsed().as_secs(),
            "yz": *self.yz.lock().unwrap(),
            "politika": {"usb": self.ayar.usb_politika.ad(), "calistirma": self.ayar.calistirma_politikasi.ad()},
            "merkez": {
                "kip": self.ayar.calisma_kipi.ad(),
                "uzak_eylem": self.ayar.uzak_eylem.ad(),
                "iletiliyor": self.uzak_abone.load(Ordering::Relaxed) > 0,
            },
            "sayaclar": {
                "yayinlanan": self.yayinlanan.load(Ordering::Relaxed),
                "bastirilan": self.bastirilan.load(Ordering::Relaxed),
                "yz_kuyrugu_dolu": self.yz_kuyruk_dolu.load(Ordering::Relaxed),
                "abone": self.aboneler.lock().map(|a| a.len()).unwrap_or(0),
            }
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Yetki {
    pub okuma: bool,
    pub yonetim: bool,
}

pub fn yetki_hesapla(uid: u32, gruplar: &[u32], okuyucu: Option<u32>, yonetici: Option<u32>) -> Yetki {
    let yonetim = uid == 0 || yonetici.is_some_and(|g| gruplar.contains(&g));
    let okuma = yonetim || okuyucu.is_some_and(|g| gruplar.contains(&g));
    Yetki { okuma, yonetim }
}

fn karsi_taraf(s: &UnixStream) -> Option<(i32, u32)> {
    use std::os::fd::AsRawFd;
    let mut c: libc::ucred = unsafe { std::mem::zeroed() };
    let mut boy = std::mem::size_of::<libc::ucred>() as libc::socklen_t;
    let r = unsafe { libc::getsockopt(s.as_raw_fd(), libc::SOL_SOCKET, libc::SO_PEERCRED, (&mut c as *mut libc::ucred).cast(), &mut boy) };
    (r == 0).then_some((c.pid, c.uid))
}

pub fn sunucu_baslat(p: Arc<Paylasim>) -> std::io::Result<()> {
    let yol = std::path::Path::new(&p.ayar.soket);
    if let Some(d) = yol.parent() {
        std::fs::create_dir_all(d)?;
    }
    let _ = std::fs::remove_file(yol);
    let l = UnixListener::bind(yol)?;
    let gid = crate::proc::grup_kimligi(&p.ayar.okuyucu_grubu);
    {
        use std::os::unix::fs::PermissionsExt;
        let c = std::ffi::CString::new(p.ayar.soket.as_bytes()).unwrap();
        if let Some(g) = gid {
            unsafe { libc::chown(c.as_ptr(), 0, g) };
            if let Some(d) = yol.parent().and_then(|d| std::ffi::CString::new(d.as_os_str().as_encoded_bytes()).ok()) {
                unsafe { libc::chown(d.as_ptr(), 0, g) };
            }
        }
        std::fs::set_permissions(yol, std::fs::Permissions::from_mode(if gid.is_some() { 0o660 } else { 0o600 }))?;
    }
    std::thread::Builder::new().name("ipc".into()).spawn(move || {
        for akis in l.incoming().flatten() {
            // Kimlik yuva verilmeden önce: okuyucular yöneticileri dışarıda bırakamaz.
            let Some((pid, uid)) = karsi_taraf(&akis) else { continue };
            let gruplar = crate::proc::surec_gruplari(pid);
            let yetki = yetki_hesapla(
                uid,
                &gruplar,
                crate::proc::grup_kimligi(&p.ayar.okuyucu_grubu),
                crate::proc::grup_kimligi(&p.ayar.yonetici_grubu),
            );
            if !p.istemci.lock().unwrap().al(uid, yetki.yonetim) {
                continue;
            }
            let p2 = p.clone();
            let r = std::thread::Builder::new().name("ipc-istemci".into()).spawn(move || {
                istemci(&p2, akis, (pid, uid), yetki);
                p2.istemci.lock().unwrap().birak(uid);
            });
            if r.is_err() {
                p.istemci.lock().unwrap().birak(uid);
            }
        }
    })?;
    Ok(())
}

fn istemci(p: &Arc<Paylasim>, akis: UnixStream, (pid, uid): (i32, u32), yetki: Yetki) {
    akis.set_read_timeout(Some(BOSTA_SURE)).ok();
    akis.set_write_timeout(Some(YAZMA_SURE)).ok();
    let mut yazici = match akis.try_clone() {
        Ok(y) => y,
        Err(_) => return,
    };
    let yanit = |y: &mut UnixStream, v: Value| writeln!(y, "{v}").is_ok();
    if !yetki.okuma {
        yanit(&mut yazici, json!({"tur": "hata", "mesaj": format!("yetki yok: '{}' grubuna katılın", p.ayar.okuyucu_grubu)}));
        return;
    }
    let mut okuyucu = BufReader::new(akis);
    let mut satir = String::new();
    loop {
        satir.clear();
        match std::io::Read::take(&mut okuyucu, EN_UZUN_SATIR as u64).read_line(&mut satir) {
            Ok(0) | Err(_) => return,
            Ok(_) => {}
        }
        let Ok(istek) = serde_json::from_str::<Value>(satir.trim()) else {
            yanit(&mut yazici, json!({"tur": "hata", "mesaj": "geçersiz JSON"}));
            continue;
        };
        let ad = istek.get("istek").and_then(Value::as_str).unwrap_or("");
        let cevap = match ad {
            "durum" => p.durum(yetki),
            "olay" => {
                let id = istek.get("id").and_then(Value::as_u64).unwrap_or(0);
                let s = p.son.lock().unwrap();
                match s.iter().find(|(i, _)| *i == id) {
                    Some((_, v)) => json!({"tur": "olay_ayrinti", "kayit": v}),
                    None => json!({"tur": "hata", "mesaj": format!("#{id} son {SON_OLAY_SAYISI} olay arasında yok")}),
                }
            }
            "cihazlar" => {
                let izin = p.izinler.read().map(|i| i.clone()).unwrap_or_default();
                json!({"tur": "cihazlar", "liste": crate::yonetim::cihazlar(&izin)})
            }
            "izinler" => json!({"tur": "izinler", "liste": crate::yonetim::izin_satirlari(&p.ayar.izin_dosyasi)}),
            "karantina" => json!({"tur": "karantina", "liste": crate::yonetim::karantina_listesi(&p.ayar.durum_dizini)}),
            "sertlik" => json!({"tur": "sertlik", "liste": crate::sertlik::denetle().iter().map(|b| json!({
                "anahtar": b.anahtar, "deger": b.deger, "uygun": b.uygun, "onerilen": b.onerilen, "aciklama": b.aciklama
            })).collect::<Vec<_>>()}),
            "izin_sil" | "karantina_geri" | "karantina_sil" | "ayar" | "sertlestir" | "yz_sor" if !yetki.yonetim => {
                json!({"tur": "hata", "mesaj": format!("bu işlem için root ya da '{}' grubu gerekli", p.ayar.yonetici_grubu)})
            }
            "izin_sil" => {
                let r = crate::yonetim::izin_sil(&p.ayar.izin_dosyasi, istek.get("satir").and_then(Value::as_str).unwrap_or(""));
                if r.is_ok() {
                    if let Ok(mut i) = p.izinler.write() {
                        *i = Izinler::oku(&p.ayar.izin_dosyasi);
                    }
                }
                eprintln!("kargud: izin_sil (uid {uid}): {r:?}");
                sonuc_json(r)
            }
            "karantina_geri" | "karantina_sil" => {
                let a = istek.get("ad").and_then(Value::as_str).unwrap_or("");
                let r = if ad == "karantina_geri" {
                    crate::yonetim::karantina_geri(&p.ayar.durum_dizini, a)
                } else {
                    crate::yonetim::karantina_sil(&p.ayar.durum_dizini, a)
                };
                eprintln!("kargud: {ad} {a} (uid {uid}): {r:?}");
                sonuc_json(r)
            }
            "sertlestir" => {
                let sonuc = crate::sertlik::uygula("/etc/sysctl.d/99-kargu.conf");
                let hatalar: Vec<String> = sonuc.iter().filter_map(|(k, r)| r.as_ref().err().map(|e| format!("{k}: {e}"))).collect();
                eprintln!("kargud: sertlestir (uid {uid}): {} ayar, {} hata", sonuc.len(), hatalar.len());
                if hatalar.is_empty() {
                    json!({"tur": "tamam", "mesaj": format!("{} ayar uygulandı, /etc/sysctl.d/99-kargu.conf yazıldı", sonuc.len().saturating_sub(1))})
                } else {
                    json!({"tur": "hata", "mesaj": hatalar.join("; ")})
                }
            }
            "yz_sor" => {
                let id = istek.get("id").and_then(Value::as_u64).unwrap_or(0);
                let olay = p.son.lock().unwrap().iter().find(|(i, _)| *i == id).and_then(|(_, v)| v.get("olay").and_then(crate::yonetim::olay_jsondan));
                match (olay, p.ayar.yz_etkin, p.giris.lock().unwrap().as_ref()) {
                    (_, false, _) => json!({"tur": "hata", "mesaj": "YZ kapalı (yz_etkin = hayir)"}),
                    (None, _, _) => json!({"tur": "hata", "mesaj": format!("#{id} bulunamadı")}),
                    (Some(o), true, Some(tx)) => {
                        let _ = tx.send(crate::analiz::Giris::YzSor(o));
                        json!({"tur": "tamam", "mesaj": format!("#{id} YZ'ye soruldu; yanıt olay akışında güncelleme olarak gelir")})
                    }
                    (Some(_), true, None) => json!({"tur": "hata", "mesaj": "analiz hattı hazır değil"}),
                }
            }
            "ayar" => {
                let k = istek.get("anahtar").and_then(Value::as_str).unwrap_or("");
                let d = istek.get("deger").and_then(Value::as_str).unwrap_or("");
                // engelle'ye geçerken o an takılı cihazlar izin listesine girer; yeni
                // kargud açılışta izin listesi dışındaki takılı cihazları engeller.
                if k == "usb_politika" && d == "engelle" && p.ayar.usb_politika != crate::ayar::Politika::Engelle {
                    let izin = p.izinler.read().map(|i| i.clone()).unwrap_or_default();
                    let n = crate::cihaz::takili_cihazlari_izinle(&p.ayar.izin_dosyasi, &izin);
                    eprintln!("kargud: engelle'ye geçiş: {n} takılı cihaz izin listesine eklendi");
                }
                let r = std::fs::read_to_string(&p.ayar_yolu)
                    .or_else(|e| if e.kind() == std::io::ErrorKind::NotFound { Ok(String::new()) } else { Err(e) })
                    .map_err(|e| e.to_string())
                    .and_then(|m| crate::yonetim::ayar_yaz(&m, k, d))
                    .and_then(|yeni| std::fs::write(&p.ayar_yolu, yeni).map_err(|e| e.to_string()));
                eprintln!("kargud: ayar {k} = {d} (uid {uid}): {r:?}");
                match r {
                    Ok(()) => {
                        // Yanıt gittikten sonra çık; systemd (Restart=always) yeni ayarla başlatır.
                        std::thread::spawn(|| {
                            std::thread::sleep(std::time::Duration::from_millis(400));
                            eprintln!("kargud: ayar değişti, yeniden başlatılıyor");
                            crate::YENIDEN_BASLAT.store(true, Ordering::SeqCst);
                        });
                        json!({"tur": "tamam", "mesaj": format!("{k} = {d} kaydedildi; Kargu yeniden başlıyor")})
                    }
                    Err(e) => json!({"tur": "hata", "mesaj": e}),
                }
            }
            "portlar" => json!({"tur": "portlar", "liste": crate::portlar::tablo().iter().map(|k| k.json()).collect::<Vec<_>>()}),
            "son_olaylar" => {
                let n = istek.get("adet").and_then(Value::as_u64).unwrap_or(50).min(SON_OLAY_SAYISI as u64) as usize;
                let s = p.son.lock().unwrap();
                let v: Vec<Value> = s.iter().rev().take(n).rev().map(|(_, v)| v.clone()).collect();
                json!({"tur": "son_olaylar", "liste": v})
            }
            "uzak_abone" if uid != 0 => json!({"tur": "hata", "mesaj": "uzak_abone yalnız root (Uzak Yönetim ajanı) içindir"}),
            "uzak_abone" if p.ayar.calisma_kipi != CalismaKipi::Istemci => {
                json!({"tur": "hata", "mesaj": "Kargu bağımsız çalışıyor (calisma_kipi = bagimsiz); olaylar makineden çıkmaz"})
            }
            "uzak_abone" => {
                let (tx, rx) = sync_channel::<String>(1024);
                p.aboneler.lock().unwrap().push(tx);
                if !yanit(&mut yazici, json!({"tur": "tamam", "mesaj": "merkeze olay akışı başladı"})) {
                    return;
                }
                p.uzak_abone.fetch_add(1, Ordering::Relaxed);
                eprintln!("kargud: olaylar merkeze iletiliyor (pid {pid})");
                for s in rx {
                    if writeln!(yazici, "{s}").is_err() {
                        break;
                    }
                }
                p.uzak_abone.fetch_sub(1, Ordering::Relaxed);
                return;
            }
            "abone" => {
                let (tx, rx) = sync_channel::<String>(1024);
                p.aboneler.lock().unwrap().push(tx);
                if !yanit(&mut yazici, json!({"tur": "tamam", "mesaj": "olay akışı başladı"})) {
                    return;
                }
                for s in rx {
                    if writeln!(yazici, "{s}").is_err() {
                        return;
                    }
                }
                return;
            }
            "eylem" => {
                if !yetki.yonetim {
                    json!({"tur": "hata", "mesaj": format!("eylem için root ya da '{}' grubu gerekli", p.ayar.yonetici_grubu)})
                } else {
                    let e = istek.get("eylem").and_then(Value::as_str).and_then(EylemTuru::koddan);
                    let h = istek.get("hedef").and_then(Value::as_str).unwrap_or("");
                    let uzak = istek.get("uzak").and_then(Value::as_bool) == Some(true);
                    match e {
                        None => json!({"tur": "hata", "mesaj": "bilinmeyen eylem"}),
                        Some(e) if uzak && uzak_eylem_reddi(&p.ayar, e).is_some() => {
                            let m = uzak_eylem_reddi(&p.ayar, e).unwrap_or_default();
                            eprintln!("kargud: uzak eylem reddedildi {} {h}: {m}", e.kod());
                            json!({"tur": "hata", "mesaj": m})
                        }
                        Some(e) => {
                            let r = crate::eylem::calistir(&p.ayar, e, h);
                            let kim = if uzak { "merkez" } else { "yerel" };
                            eprintln!("kargud: eylem {} {h} ({kim}, uid {uid}, pid {pid}): {r:?}", e.kod());
                            if r.is_ok() && e == EylemTuru::IzinListesineEkle {
                                if let Ok(mut i) = p.izinler.write() {
                                    *i = Izinler::oku(&p.ayar.izin_dosyasi);
                                }
                            }
                            match r {
                                Ok(m) => json!({"tur": "tamam", "mesaj": m}),
                                Err(m) => json!({"tur": "hata", "mesaj": m}),
                            }
                        }
                    }
                }
            }
            _ => json!({"tur": "hata", "mesaj": format!("bilinmeyen istek '{ad}'")}),
        };
        if !yanit(&mut yazici, cevap) {
            return;
        }
    }
}

/// Sunucudan gelen eylem neden yapılmaz? `None`: yapılabilir.
pub fn uzak_eylem_reddi(a: &Ayar, e: EylemTuru) -> Option<String> {
    if a.calisma_kipi != CalismaKipi::Istemci {
        return Some("Kargu bağımsız çalışıyor; sunucu eylem isteyemez".into());
    }
    if !a.uzak_eylem.izin_verir(e) {
        return Some(format!(
            "bu makinenin yerel ayarı (uzak_eylem = {}) sunucunun '{}' istemesine izin vermiyor",
            a.uzak_eylem.ad(),
            e.kod()
        ));
    }
    None
}

fn sonuc_json(r: Result<String, String>) -> Value {
    match r {
        Ok(m) => json!({"tur": "tamam", "mesaj": m}),
        Err(m) => json!({"tur": "hata", "mesaj": m}),
    }
}

// ---------------------------------------------------------------- istemci

pub fn baglan(soket: &str) -> std::io::Result<UnixStream> {
    UnixStream::connect(soket)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ErisimDurumu {
    /// Grup sistemde yok (paket eksik kurulmuş).
    GrupYok,
    /// Kullanıcı gruba eklenmiş ama oturum eklemeden önce açılmış.
    OturumEski,
    /// Kullanıcı grupta değil.
    UyeDegil,
    /// Süreç grupta; reddin başka nedeni var (soket izinleri).
    Diger,
}

/// Sokete erişim neden reddedildi? En sık durum: kullanıcı `kargu` grubuna
/// (kurulumda) eklendi ama oturum ondan önce açıldığı için süreçlerin grup
/// listesinde yok.
pub fn erisim_durumu(grup: &str) -> ErisimDurumu {
    let Some(gid) = crate::proc::grup_kimligi(grup) else { return ErisimDurumu::GrupYok };
    if crate::proc::surec_gruplari(std::process::id() as i32).contains(&gid) {
        return ErisimDurumu::Diger;
    }
    let ad = crate::proc::kullanici_adi(unsafe { libc::getuid() });
    let kayitli = std::fs::read_to_string("/etc/group").unwrap_or_default().lines().any(|s| {
        let a: Vec<&str> = s.split(':').collect();
        a.first() == Some(&grup) && a.get(3).is_some_and(|u| u.split(',').any(|x| x == ad))
    });
    if kayitli {
        ErisimDurumu::OturumEski
    } else {
        ErisimDurumu::UyeDegil
    }
}

/// Erişim reddinin nedeni ve yapılacak şey (kullanıcıya gösterilecek metin).
pub fn erisim_ipucu(grup: &str) -> String {
    match erisim_durumu(grup) {
        ErisimDurumu::GrupYok => format!("'{grup}' grubu yok; kargu paketini yeniden kurun."),
        ErisimDurumu::Diger => format!("'{grup}' grubundasınız ama soket erişimi reddedildi; soket izinlerini denetleyin."),
        ErisimDurumu::OturumEski => {
            format!("'{grup}' grubuna eklendiniz ama bu oturum eklemeden önce açıldı. Oturumu kapatıp yeniden açın.")
        }
        ErisimDurumu::UyeDegil => {
            let ad = crate::proc::kullanici_adi(unsafe { libc::getuid() });
            format!("'{grup}' grubunda değilsiniz: sudo gpasswd -a {ad} {grup}, ardından oturumu kapatıp açın.")
        }
    }
}

/// Bağlantı hatasının kullanıcıya gösterilecek metni.
pub fn baglanti_hatasi(soket: &str, e: &std::io::Error) -> String {
    match e.kind() {
        std::io::ErrorKind::PermissionDenied => format!("erişim reddedildi — {}", erisim_ipucu("kargu")),
        std::io::ErrorKind::NotFound | std::io::ErrorKind::ConnectionRefused => {
            format!("{soket}: {e} — kargud çalışmıyor olabilir (sudo systemctl status kargud)")
        }
        _ => format!("{soket}: {e}"),
    }
}

/// Tek istek-yanıt.
pub fn istek(soket: &str, v: Value) -> Result<Value, String> {
    let mut s = baglan(soket).map_err(|e| baglanti_hatasi(soket, &e))?;
    s.set_read_timeout(Some(std::time::Duration::from_secs(30))).ok();
    writeln!(s, "{v}").map_err(|e| e.to_string())?;
    let mut satir = String::new();
    BufReader::new(s).read_line(&mut satir).map_err(|e| e.to_string())?;
    serde_json::from_str(&satir).map_err(|e| format!("yanıt: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uzak_eylem_yerel_ayara_uyar() {
        let mut a = Ayar::default();
        assert!(uzak_eylem_reddi(&a, EylemTuru::SureciSonlandir).is_some(), "bağımsız kipte hiçbir uzak eylem yok");
        a.calisma_kipi = CalismaKipi::Istemci;
        assert!(uzak_eylem_reddi(&a, EylemTuru::SureciSonlandir).is_none());
        assert!(uzak_eylem_reddi(&a, EylemTuru::IzinListesineEkle).is_some(), "koruyucu izin vermez");
        a.uzak_eylem = crate::ayar::UzakEylem::Hayir;
        assert!(uzak_eylem_reddi(&a, EylemTuru::Karantina).is_some());
    }

    #[test]
    fn yetkiler() {
        assert_eq!(yetki_hesapla(0, &[], None, None), Yetki { okuma: true, yonetim: true });
        assert_eq!(yetki_hesapla(1000, &[1000, 900], Some(900), Some(27)), Yetki { okuma: true, yonetim: false });
        assert_eq!(yetki_hesapla(1000, &[27], Some(900), Some(27)), Yetki { okuma: true, yonetim: true });
        assert_eq!(yetki_hesapla(1000, &[1000], Some(900), Some(27)), Yetki { okuma: false, yonetim: false });
        assert_eq!(yetki_hesapla(1000, &[1000], None, None), Yetki { okuma: false, yonetim: false });
    }

    #[test]
    fn yuvalar_okuyucu_yoneticiyi_disarida_birakamaz() {
        let mut y = Yuvalar::default();
        for i in 0..KULLANICI_BASINA {
            assert!(y.al(1000, false), "{i}");
        }
        assert!(!y.al(1000, false), "kullanıcı başına sınır");
        for u in 0..100u32 {
            y.al(2000 + u, false);
        }
        assert_eq!(y.toplam, EN_COK_ISTEMCI);
        assert!(!y.al(5000, false), "okuyucu toplamı dolu");
        assert!(y.al(0, true), "root yine bağlanır");
        assert!(y.al(1001, true), "yönetici yine bağlanır");
        y.birak(1000);
        assert!(!y.al(1000, false), "toplam hâlâ dolu");
        y.birak(0);
        y.birak(1001);
        y.birak(2000);
        assert!(y.al(1000, false));
    }
}
