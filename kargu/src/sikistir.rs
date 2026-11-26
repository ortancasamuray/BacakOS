//! Uyarı sıkıştırma: kullanıcıyı yormadan hiçbir kritik sinyali kaçırmamak.
//!
//! 1. **Tekrar birleştirme** — aynı (tür, özne) `pencere` içinde yeniden
//!    gelirse yayınlanmaz, sayılır. İstisna: önem öncekinden YÜKSEKSE hemen
//!    yayınlanır.
//! 2. **Tür başına kova** — Yüksek altı olaylar için jeton kovası; kova
//!    boşken gelenler sayılır. Yüksek ve Kritik kovaya takılmaz.
//! 3. **Özet** — bastırılan her şey `ozet_al` ile periyodik olarak "N kez
//!    tekrarlandı / N olay bastırıldı" kaydına dönüşür; hiçbir sayaç
//!    sessizce silinmez.

use crate::olay::{Onem, Tur};
use std::collections::HashMap;
use std::time::{Duration, Instant};

#[derive(Debug, PartialEq, Eq)]
pub enum Karar {
    Yayinla,
    /// Tekrar: daha önce yayınlanan olayın kimliği.
    Tekrar(u64),
    /// Kova boş.
    Kisildi,
}

struct Kayit {
    ilk_id: u64,
    son_gorulme: Instant,
    yayin: Instant,
    onem: Onem,
    bastirilan: u32,
    ozne: String,
}

struct Kova {
    jeton: f64,
    son: Instant,
    kisilan: u32,
}

pub struct Sikistirici {
    pencere: Duration,
    kapasite: f64,
    dolum: Duration,
    kayitlar: HashMap<(Tur, String), Kayit>,
    kovalar: HashMap<Tur, Kova>,
    bekleyen: Vec<OzetSatiri>,
}

#[derive(Debug, PartialEq)]
pub struct OzetSatiri {
    pub tur: Tur,
    pub ozne: Option<String>,
    pub ilk_id: Option<u64>,
    pub adet: u32,
    pub onem: Onem,
}

const EN_COK_KAYIT: usize = 20_000;

impl Sikistirici {
    pub fn yeni(pencere: Duration, kapasite: u32, dolum: Duration) -> Self {
        Sikistirici {
            pencere,
            kapasite: kapasite.max(1) as f64,
            dolum,
            kayitlar: HashMap::new(),
            kovalar: HashMap::new(),
            bekleyen: Vec::new(),
        }
    }

    pub fn karar(&mut self, tur: Tur, ozne: &str, id: u64, onem: Onem, simdi: Instant) -> Karar {
        let anahtar = (tur, ozne.to_string());
        if let Some(k) = self.kayitlar.get_mut(&anahtar) {
            if simdi.duration_since(k.yayin) < self.pencere && onem <= k.onem {
                k.bastirilan += 1;
                k.son_gorulme = simdi;
                return Karar::Tekrar(k.ilk_id);
            }
        }
        if onem < Onem::Yuksek {
            let kapasite = self.kapasite;
            let dolum = self.dolum.as_secs_f64().max(0.001);
            let kova = self.kovalar.entry(tur).or_insert(Kova { jeton: kapasite, son: simdi, kisilan: 0 });
            kova.jeton = (kova.jeton + simdi.duration_since(kova.son).as_secs_f64() / dolum).min(kapasite);
            kova.son = simdi;
            if kova.jeton < 1.0 {
                kova.kisilan += 1;
                return Karar::Kisildi;
            }
            kova.jeton -= 1.0;
        }
        if self.kayitlar.len() >= EN_COK_KAYIT {
            self.temizle(simdi, true);
        }
        let eski = self.kayitlar.insert(
            anahtar,
            Kayit { ilk_id: id, son_gorulme: simdi, yayin: simdi, onem, bastirilan: 0, ozne: ozne.to_string() },
        );
        // Önem yükseldiği için erken yayınlanan kaydın sayacı kaybolmasın.
        if let Some(e) = eski.filter(|e| e.bastirilan > 0) {
            self.bekleyen.push(OzetSatiri { tur, ozne: Some(e.ozne), ilk_id: Some(e.ilk_id), adet: e.bastirilan, onem: e.onem });
        }
        Karar::Yayinla
    }

    /// Penceresi dolan tekrar sayaçlarını ve kısılan kova sayaçlarını döner.
    pub fn ozet_al(&mut self, simdi: Instant) -> Vec<OzetSatiri> {
        let mut v = std::mem::take(&mut self.bekleyen);
        for ((tur, _), k) in self.kayitlar.iter_mut() {
            if k.bastirilan > 0 && simdi.duration_since(k.yayin) >= self.pencere {
                v.push(OzetSatiri { tur: *tur, ozne: Some(k.ozne.clone()), ilk_id: Some(k.ilk_id), adet: k.bastirilan, onem: k.onem });
                k.bastirilan = 0;
                // Yeni pencere: sonraki tekrar tekrar sayılır ama özetten sonra.
                k.yayin = simdi;
            }
        }
        for (tur, kova) in self.kovalar.iter_mut() {
            if kova.kisilan > 0 {
                v.push(OzetSatiri { tur: *tur, ozne: None, ilk_id: None, adet: kova.kisilan, onem: Onem::Dusuk });
                kova.kisilan = 0;
            }
        }
        self.temizle(simdi, false);
        v
    }

    fn temizle(&mut self, simdi: Instant, zorla: bool) {
        let sinir = if zorla { self.pencere } else { self.pencere * 4 };
        self.kayitlar.retain(|_, k| k.bastirilan > 0 || simdi.duration_since(k.son_gorulme) < sinir);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s() -> Sikistirici {
        Sikistirici::yeni(Duration::from_secs(60), 3, Duration::from_secs(10))
    }

    #[test]
    fn tekrarlar_birlesir_ozette_sayilir() {
        let mut k = s();
        let t = Instant::now();
        assert_eq!(k.karar(Tur::TersKabuk, "a", 1, Onem::Kritik, t), Karar::Yayinla);
        for i in 0..5 {
            assert_eq!(k.karar(Tur::TersKabuk, "a", 2 + i, Onem::Kritik, t), Karar::Tekrar(1));
        }
        assert!(k.ozet_al(t + Duration::from_secs(10)).is_empty(), "pencere dolmadan özet yok");
        let o = k.ozet_al(t + Duration::from_secs(61));
        assert_eq!(o, vec![OzetSatiri { tur: Tur::TersKabuk, ozne: Some("a".into()), ilk_id: Some(1), adet: 5, onem: Onem::Kritik }]);
    }

    #[test]
    fn onem_yukselirse_hemen_yayinlanir() {
        let mut k = s();
        let t = Instant::now();
        assert_eq!(k.karar(Tur::CihazTakildi, "usb", 1, Onem::Dusuk, t), Karar::Yayinla);
        assert_eq!(k.karar(Tur::CihazTakildi, "usb", 2, Onem::Dusuk, t), Karar::Tekrar(1));
        assert_eq!(k.karar(Tur::CihazTakildi, "usb", 3, Onem::Kritik, t), Karar::Yayinla);
        let o = k.ozet_al(t);
        assert_eq!(o.len(), 1, "erken yayında eski sayaç kaybolmaz");
        assert_eq!(o[0].adet, 1);
    }

    #[test]
    fn kova_dusukleri_kisar_kritikleri_kismaz() {
        let mut k = s();
        let t = Instant::now();
        for i in 0..3 {
            assert_eq!(k.karar(Tur::TehlikeliDosya, &format!("f{i}"), i, Onem::Orta, t), Karar::Yayinla);
        }
        assert_eq!(k.karar(Tur::TehlikeliDosya, "f9", 9, Onem::Orta, t), Karar::Kisildi);
        assert_eq!(k.karar(Tur::TehlikeliDosya, "f10", 10, Onem::Kritik, t), Karar::Yayinla);
        // 10 sn sonra bir jeton dolar
        assert_eq!(k.karar(Tur::TehlikeliDosya, "f11", 11, Onem::Orta, t + Duration::from_secs(10)), Karar::Yayinla);
        let o = k.ozet_al(t + Duration::from_secs(10));
        assert!(o.iter().any(|x| x.ozne.is_none() && x.adet == 1));
    }
}
