//! Olay modeli. Algılayıcılar yalnız *gözlem* üretir: tür, özne, telemetri ve
//! tetiklenen işaretler. Puanlama ve açıklama [`crate::kural`] ile
//! [`crate::yz`]'nin işidir; böylece aynı olay iki motorda da aynı veriyle
//! değerlendirilir.

use serde_json::{json, Value};
use std::sync::atomic::{AtomicU64, Ordering};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Onem {
    Bilgi = 0,
    Dusuk = 1,
    Orta = 2,
    Yuksek = 3,
    Kritik = 4,
}

impl Onem {
    pub fn skordan(skor: u8) -> Onem {
        match skor {
            0..=19 => Onem::Bilgi,
            20..=39 => Onem::Dusuk,
            40..=59 => Onem::Orta,
            60..=79 => Onem::Yuksek,
            _ => Onem::Kritik,
        }
    }
    pub fn ad(self) -> &'static str {
        match self {
            Onem::Bilgi => "bilgi",
            Onem::Dusuk => "düşük",
            Onem::Orta => "orta",
            Onem::Yuksek => "yüksek",
            Onem::Kritik => "kritik",
        }
    }
    pub fn addan(s: &str) -> Option<Onem> {
        Some(match s {
            "bilgi" => Onem::Bilgi,
            "düşük" | "dusuk" => Onem::Dusuk,
            "orta" => Onem::Orta,
            "yüksek" | "yuksek" => Onem::Yuksek,
            "kritik" => Onem::Kritik,
            _ => return None,
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Tur {
    YeniDinleyenPort,
    YeniDisBaglanti,
    TersKabuk,
    TrafikSicramasi,
    DnsAtlatma,
    CihazTakildi,
    CihazCikarildi,
    SupheliCalistirma,
    CekirdekModulu,
    PtraceEnjeksiyon,
    LdPreload,
    TehlikeliDosya,
    TarayiciRiski,
    CalistirmaEngellendi,
    SertlikSapmasi,
    KalkanDurumu,
}

impl Tur {
    pub const HEPSI: [Tur; 16] = [
        Tur::YeniDinleyenPort,
        Tur::YeniDisBaglanti,
        Tur::TersKabuk,
        Tur::TrafikSicramasi,
        Tur::DnsAtlatma,
        Tur::CihazTakildi,
        Tur::CihazCikarildi,
        Tur::SupheliCalistirma,
        Tur::CekirdekModulu,
        Tur::PtraceEnjeksiyon,
        Tur::LdPreload,
        Tur::TehlikeliDosya,
        Tur::TarayiciRiski,
        Tur::CalistirmaEngellendi,
        Tur::SertlikSapmasi,
        Tur::KalkanDurumu,
    ];

    pub fn kod(self) -> &'static str {
        match self {
            Tur::YeniDinleyenPort => "ag.yeni_dinleyen_port",
            Tur::YeniDisBaglanti => "ag.yeni_dis_baglanti",
            Tur::TersKabuk => "ag.ters_kabuk",
            Tur::TrafikSicramasi => "ag.trafik_sicramasi",
            Tur::DnsAtlatma => "ag.dns_atlatma",
            Tur::CihazTakildi => "cihaz.takildi",
            Tur::CihazCikarildi => "cihaz.cikarildi",
            Tur::SupheliCalistirma => "surec.supheli_calistirma",
            Tur::CekirdekModulu => "cekirdek.modul",
            Tur::PtraceEnjeksiyon => "surec.ptrace",
            Tur::LdPreload => "surec.ld_preload",
            Tur::TehlikeliDosya => "dosya.tehlikeli",
            Tur::TarayiciRiski => "tarayici.risk",
            Tur::CalistirmaEngellendi => "dosya.calistirma_engellendi",
            Tur::SertlikSapmasi => "sertlik.sapma",
            Tur::KalkanDurumu => "kalkan.durum",
        }
    }

    pub fn koddan(s: &str) -> Option<Tur> {
        Tur::HEPSI.into_iter().find(|t| t.kod() == s)
    }
}

static SIRADAKI: AtomicU64 = AtomicU64::new(1);

#[derive(Clone, Debug)]
pub struct Olay {
    pub id: u64,
    pub zaman_ms: u64,
    pub tur: Tur,
    /// Tekrar birleştirme anahtarı: aynı tür + özne = aynı olay
    /// (ör. `/usr/bin/nc tcp:4444`, `usb 1d6b:0002:SERI`, dosya yolu).
    pub ozne: String,
    /// Kısa, insan okunur başlık (algılayıcının sözü; açıklama değil).
    pub baslik: String,
    /// Yapılandırılmış telemetri: pid, exe, cmdline, ağaç, cihaz kimliği…
    pub veri: Value,
    /// Tetiklenen sezgisel işaretler (bkz. `kural::ISARETLER`).
    pub isaretler: Vec<&'static str>,
}

impl Olay {
    pub fn yeni(tur: Tur, ozne: impl Into<String>, baslik: impl Into<String>, veri: Value) -> Olay {
        Olay {
            id: SIRADAKI.fetch_add(1, Ordering::Relaxed),
            zaman_ms: crate::simdi_ms(),
            tur,
            ozne: ozne.into(),
            baslik: baslik.into(),
            veri,
            isaretler: Vec::new(),
        }
    }

    pub fn isaret(mut self, i: &'static str) -> Olay {
        if !self.isaretler.contains(&i) {
            self.isaretler.push(i);
        }
        self
    }

    pub fn isaretler(mut self, liste: impl IntoIterator<Item = &'static str>) -> Olay {
        for i in liste {
            self = self.isaret(i);
        }
        self
    }

    pub fn var_mi(&self, i: &str) -> bool {
        self.isaretler.iter().any(|x| *x == i)
    }

    pub fn json(&self) -> Value {
        json!({
            "id": self.id,
            "zaman_ms": self.zaman_ms,
            "tur": self.tur.kod(),
            "ozne": self.ozne,
            "baslik": self.baslik,
            "veri": self.veri,
            "isaretler": self.isaretler,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn onem_esikleri_ve_kodlar() {
        assert_eq!(Onem::skordan(0), Onem::Bilgi);
        assert_eq!(Onem::skordan(40), Onem::Orta);
        assert_eq!(Onem::skordan(79), Onem::Yuksek);
        assert_eq!(Onem::skordan(100), Onem::Kritik);
        for t in Tur::HEPSI {
            assert_eq!(Tur::koddan(t.kod()), Some(t));
        }
        let o = Olay::yeni(Tur::TersKabuk, "x", "y", json!({})).isaret("a").isaret("a");
        assert_eq!(o.isaretler, vec!["a"]);
    }
}
