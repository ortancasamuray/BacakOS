//! Analiz hattı: algılayıcı → kural motoru (anında) → sıkıştırma → yayın
//! → (eşik üstüyse) YZ kuyruğu → zenginleştirilmiş güncelleme.
//!
//! Gecikme: kullanıcı uyarısı YZ'yi BEKLEMEZ. Kural sonucu milisaniyeler
//! içinde yayınlanır; YZ yanıtı gelirse aynı olay kimliğiyle `guncelleme`
//! olarak gönderilir. YZ kuyruğu doluysa olay YZ'siz kalır (kural sonucu
//! geçerlidir) ve sayaç artar.

use crate::ayar::Ayar;
use crate::ipc::Paylasim;
use crate::kural::{self, Degerlendirme};
use crate::olay::{Olay, Onem, Tur};
use crate::sikistir::{Karar, Sikistirici};
use crate::yz::{DevreDurumu, YzIstemci};
use serde_json::{json, Value};
use std::io::Write;
use std::sync::mpsc::{Sender, SyncSender, TrySendError};
use std::sync::Arc;
use std::time::{Duration, Instant};

pub enum Giris {
    Olay(Olay),
    Yz(Olay, Degerlendirme),
    /// Kullanıcı isteği: eşik ne olursa olsun YZ'ye (yeniden) sor.
    YzSor(Olay),
}

pub fn kayit_json(tur: &str, o: &Olay, d: &Degerlendirme) -> Value {
    json!({"tur": tur, "olay": o.json(), "degerlendirme": d.json()})
}

pub struct Hat {
    ayar: Ayar,
    sikistirici: Sikistirici,
    yz_kuyrugu: Option<SyncSender<(Olay, Degerlendirme)>>,
    paylasim: Arc<Paylasim>,
    gunluk: Option<std::fs::File>,
    gunluk_yolu: String,
}

const GUNLUK_SINIRI: u64 = 20 * 1024 * 1024;

impl Hat {
    pub fn yeni(ayar: Ayar, paylasim: Arc<Paylasim>, geri: Sender<Giris>) -> Hat {
        let yz_kuyrugu = if ayar.yz_etkin {
            let (tx, rx) = std::sync::mpsc::sync_channel::<(Olay, Degerlendirme)>(16);
            let mut istemci = YzIstemci::yeni(&ayar);
            let p = paylasim.clone();
            std::thread::Builder::new()
                .name("yz".into())
                .spawn(move || {
                    p.yz_durumu_yaz(&istemci, true);
                    for (o, k) in rx {
                        match istemci.degerlendir(&o, &k) {
                            Ok(d) => {
                                let _ = geri.send(Giris::Yz(o, d));
                            }
                            Err(e) => eprintln!("kargud: YZ kullanılamadı ({e}); kural sonucu geçerli [olay {}]", o.id),
                        }
                        p.yz_durumu_yaz(&istemci, true);
                    }
                })
                .expect("yz iş parçacığı");
            Some(tx)
        } else {
            None
        };
        let gunluk_yolu = format!("{}/olaylar.jsonl", ayar.durum_dizini);
        let gunluk = gunluk_ac(&gunluk_yolu);
        Hat {
            sikistirici: Sikistirici::yeni(
                Duration::from_secs(ayar.tekrar_penceresi_sn),
                ayar.kova_kapasite,
                Duration::from_secs(ayar.kova_dolum_sn),
            ),
            ayar,
            yz_kuyrugu,
            paylasim,
            gunluk,
            gunluk_yolu,
        }
    }

    pub fn isle(&mut self, g: Giris) {
        match g {
            Giris::Olay(o) => self.olay(o),
            Giris::YzSor(o) => {
                let d = kural::degerlendir(&o);
                if let Some(tx) = &self.yz_kuyrugu {
                    if let Err(TrySendError::Full(_)) = tx.try_send((o, d)) {
                        self.paylasim.yz_kuyruk_dolu_artir();
                    }
                }
            }
            Giris::Yz(o, d) => {
                let k = kayit_json("guncelleme", &o, &d);
                self.yaz(&k);
                self.paylasim.son_guncelle(o.id, k.clone());
                self.paylasim.yayinla(&k);
            }
        }
    }

    fn olay(&mut self, o: Olay) {
        let d = kural::degerlendir(&o);
        // İzin listesindekiler yalnız günlüğe.
        if o.var_mi("izinli") {
            self.yaz(&kayit_json("olay", &o, &d));
            return;
        }
        match self.sikistirici.karar(o.tur, &o.ozne, o.id, d.onem, Instant::now()) {
            Karar::Yayinla => {}
            Karar::Tekrar(_) | Karar::Kisildi => {
                self.paylasim.bastirilan_artir();
                return;
            }
        }
        let k = kayit_json("olay", &o, &d);
        self.yaz(&k);
        eprintln!("kargud: [{} {}] {}: {}", d.onem.ad(), d.skor, o.tur.kod(), d.ozet);
        self.paylasim.son_ekle(o.id, k.clone());
        self.paylasim.yayinla(&k);
        if d.skor >= self.ayar.yz_esik && o.tur != Tur::KalkanDurumu {
            if let Some(tx) = &self.yz_kuyrugu {
                if let Err(TrySendError::Full(_)) = tx.try_send((o, d)) {
                    self.paylasim.yz_kuyruk_dolu_artir();
                }
            }
        }
    }

    /// Bastırılan tekrarların özetini yayınlar (periyodik).
    pub fn ozet(&mut self) {
        for s in self.sikistirici.ozet_al(Instant::now()) {
            let metin = match (&s.ozne, s.ilk_id) {
                (Some(oz), Some(id)) => format!("{} ({oz}) {} kez daha tekrarlandı [ilk olay #{id}]", s.tur.kod(), s.adet),
                _ => format!("{} türünden {} düşük önemli olay bastırıldı", s.tur.kod(), s.adet),
            };
            let k = json!({"tur": "ozet", "olay_turu": s.tur.kod(), "ozne": s.ozne, "ilk_id": s.ilk_id,
                           "adet": s.adet, "onem": s.onem.ad(), "metin": metin});
            self.yaz(&k);
            if s.onem >= Onem::Orta || s.ilk_id.is_none() {
                self.paylasim.yayinla(&k);
            }
        }
    }

    fn yaz(&mut self, v: &Value) {
        if let Some(f) = &mut self.gunluk {
            let _ = writeln!(f, "{v}");
            if f.metadata().map(|m| m.len() > GUNLUK_SINIRI).unwrap_or(false) {
                let _ = std::fs::rename(&self.gunluk_yolu, format!("{}.1", self.gunluk_yolu));
                self.gunluk = gunluk_ac(&self.gunluk_yolu);
            }
        }
    }
}

fn gunluk_ac(yol: &str) -> Option<std::fs::File> {
    use std::os::unix::fs::OpenOptionsExt;
    std::fs::OpenOptions::new().create(true).append(true).mode(0o600).open(yol).ok()
}

pub fn yz_durum_json(i: &YzIstemci, etkin: bool) -> Value {
    let devre = match i.devre.durum(Instant::now()) {
        DevreDurumu::Kapali => "kapalı (her olayda YZ deneniyor)",
        DevreDurumu::Acik => "açık (YZ geçici olarak atlanıyor, kural motoru çalışıyor)",
        DevreDurumu::YariAcik => "yarı açık (sonraki olayda yeniden denenecek)",
    };
    json!({"etkin": etkin, "model": i.model(), "devre": devre, "son_hata": i.son_hata,
           "basarili": i.basarili, "basarisiz": i.basarisiz})
}
