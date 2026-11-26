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

use crate::ayar::Ayar;
use crate::izin::Izinler;
use crate::kural::EylemTuru;
use serde_json::{json, Value};
use std::collections::VecDeque;
use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::mpsc::{sync_channel, SyncSender, TrySendError};
use std::sync::{Arc, Mutex, RwLock};
use std::time::Instant;

const EN_COK_ISTEMCI: usize = 32;
const EN_UZUN_SATIR: usize = 64 * 1024;
const SON_OLAY_SAYISI: usize = 500;

pub struct Paylasim {
    pub ayar: Ayar,
    pub izinler: Arc<RwLock<Izinler>>,
    aboneler: Mutex<Vec<SyncSender<String>>>,
    son: Mutex<VecDeque<(u64, Value)>>,
    yz: Mutex<Value>,
    baslangic: Instant,
    bastirilan: AtomicU64,
    yz_kuyruk_dolu: AtomicU64,
    yayinlanan: AtomicU64,
    istemci: AtomicUsize,
}

impl Paylasim {
    pub fn yeni(ayar: Ayar, izinler: Arc<RwLock<Izinler>>) -> Arc<Self> {
        let yz = json!({"etkin": ayar.yz_etkin, "model": ayar.yz_model});
        Arc::new(Paylasim {
            ayar,
            izinler,
            aboneler: Mutex::new(Vec::new()),
            son: Mutex::new(VecDeque::new()),
            yz: Mutex::new(yz),
            baslangic: Instant::now(),
            bastirilan: AtomicU64::new(0),
            yz_kuyruk_dolu: AtomicU64::new(0),
            yayinlanan: AtomicU64::new(0),
            istemci: AtomicUsize::new(0),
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

    fn durum(&self) -> Value {
        json!({
            "tur": "durum",
            "surum": env!("CARGO_PKG_VERSION"),
            "calisma_suresi_sn": self.baslangic.elapsed().as_secs(),
            "yz": *self.yz.lock().unwrap(),
            "politika": {"usb": self.ayar.usb_politika.ad(), "calistirma": self.ayar.calistirma_politikasi.ad()},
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
            if p.istemci.load(Ordering::Relaxed) >= EN_COK_ISTEMCI {
                continue;
            }
            let p = p.clone();
            p.istemci.fetch_add(1, Ordering::Relaxed);
            let _ = std::thread::Builder::new().name("ipc-istemci".into()).spawn(move || {
                istemci(&p, akis);
                p.istemci.fetch_sub(1, Ordering::Relaxed);
            });
        }
    })?;
    Ok(())
}

fn istemci(p: &Arc<Paylasim>, akis: UnixStream) {
    let Some((pid, uid)) = karsi_taraf(&akis) else { return };
    let gruplar = crate::proc::surec_gruplari(pid);
    let yetki = yetki_hesapla(
        uid,
        &gruplar,
        crate::proc::grup_kimligi(&p.ayar.okuyucu_grubu),
        crate::proc::grup_kimligi(&p.ayar.yonetici_grubu),
    );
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
            "durum" => p.durum(),
            "portlar" => json!({"tur": "portlar", "liste": crate::portlar::tablo().iter().map(|k| k.json()).collect::<Vec<_>>()}),
            "son_olaylar" => {
                let n = istek.get("adet").and_then(Value::as_u64).unwrap_or(50).min(SON_OLAY_SAYISI as u64) as usize;
                let s = p.son.lock().unwrap();
                let v: Vec<Value> = s.iter().rev().take(n).rev().map(|(_, v)| v.clone()).collect();
                json!({"tur": "son_olaylar", "liste": v})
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
                    match e {
                        None => json!({"tur": "hata", "mesaj": "bilinmeyen eylem"}),
                        Some(e) => {
                            let r = crate::eylem::calistir(&p.ayar, e, h);
                            eprintln!("kargud: eylem {} {h} (uid {uid}, pid {pid}): {r:?}", e.kod());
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

// ---------------------------------------------------------------- istemci

pub fn baglan(soket: &str) -> std::io::Result<UnixStream> {
    UnixStream::connect(soket)
}

/// Tek istek-yanıt.
pub fn istek(soket: &str, v: Value) -> Result<Value, String> {
    let mut s = baglan(soket).map_err(|e| format!("{soket}: {e} (kargud çalışıyor mu? '{}' grubunda mısınız?)", "kargu"))?;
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
    fn yetkiler() {
        assert_eq!(yetki_hesapla(0, &[], None, None), Yetki { okuma: true, yonetim: true });
        assert_eq!(yetki_hesapla(1000, &[1000, 900], Some(900), Some(27)), Yetki { okuma: true, yonetim: false });
        assert_eq!(yetki_hesapla(1000, &[27], Some(900), Some(27)), Yetki { okuma: true, yonetim: true });
        assert_eq!(yetki_hesapla(1000, &[1000], Some(900), Some(27)), Yetki { okuma: false, yonetim: false });
        assert_eq!(yetki_hesapla(1000, &[1000], None, None), Yetki { okuma: false, yonetim: false });
    }
}
