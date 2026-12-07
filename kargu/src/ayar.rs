//! `/etc/kargu/kargu.conf` — `anahtar = değer` satırları, `#` yorum.
//!
//! Güvenli varsayılanlar: politikalar yalnız uyarır (engellemez), YZ yalnız
//! yerel makineye (loopback) bağlanır, sysctl yalnız denetlenir.

pub const VARSAYILAN_YOL: &str = "/etc/kargu/kargu.conf";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Politika {
    /// Olayı bildir, işleme dokunma.
    Uyar,
    /// İzin listesinde olmayanı engelle (USB yetkisiz bırakılır, çalıştırma reddedilir).
    Engelle,
}

impl Politika {
    fn ayristir(d: &str) -> Option<Self> {
        match d {
            "uyar" => Some(Politika::Uyar),
            "engelle" => Some(Politika::Engelle),
            _ => None,
        }
    }
    pub fn ad(self) -> &'static str {
        match self {
            Politika::Uyar => "uyar",
            Politika::Engelle => "engelle",
        }
    }
}

/// Kargu tek başına mı çalışır, yoksa olaylarını bir merkeze mi gönderir?
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CalismaKipi {
    /// Yalnız bu makine: hiçbir olay makineden çıkmaz.
    Bagimsiz,
    /// Uzak Yönetim ajanı (`uzakyonetim-ajan`) olayları kayıtlı olduğu
    /// sunucuya iletir; sunucu `uzak_eylem` izin verdiği eylemleri isteyebilir.
    Istemci,
}

impl CalismaKipi {
    pub fn ayristir(d: &str) -> Option<Self> {
        match d {
            "bagimsiz" | "bağımsız" => Some(CalismaKipi::Bagimsiz),
            "istemci" => Some(CalismaKipi::Istemci),
            _ => None,
        }
    }
    pub fn ad(self) -> &'static str {
        match self {
            CalismaKipi::Bagimsiz => "bagimsiz",
            CalismaKipi::Istemci => "istemci",
        }
    }
}

/// İstemci kipinde sunucunun isteyebileceği eylemler.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UzakEylem {
    /// Sunucu yalnız izler.
    Hayir,
    /// Korumayı yalnız artıran eylemler: süreci sonlandır, cihazı engelle, karantina.
    Koruyucu,
    /// Ek olarak izin veren eylemler: cihaza izin ver, izin listesine ekle.
    Hepsi,
}

impl UzakEylem {
    pub fn ayristir(d: &str) -> Option<Self> {
        match d {
            "hayir" | "hayır" => Some(UzakEylem::Hayir),
            "koruyucu" => Some(UzakEylem::Koruyucu),
            "hepsi" => Some(UzakEylem::Hepsi),
            _ => None,
        }
    }
    pub fn ad(self) -> &'static str {
        match self {
            UzakEylem::Hayir => "hayir",
            UzakEylem::Koruyucu => "koruyucu",
            UzakEylem::Hepsi => "hepsi",
        }
    }
    /// Sunucudan gelen bu eyleme izin var mı?
    pub fn izin_verir(self, e: crate::kural::EylemTuru) -> bool {
        use crate::kural::EylemTuru::*;
        match self {
            UzakEylem::Hayir => false,
            UzakEylem::Koruyucu => matches!(e, SureciSonlandir | CihaziEngelle | Karantina),
            UzakEylem::Hepsi => matches!(e, SureciSonlandir | CihaziEngelle | Karantina | CihazaIzinVer | IzinListesineEkle),
        }
    }
}

#[derive(Clone, Debug)]
pub struct Ayar {
    // --- Merkezî yönetim ---
    pub calisma_kipi: CalismaKipi,
    pub uzak_eylem: UzakEylem,

    // --- YZ ---
    /// `hayir` → YZ hiç denenmez, yalnız kural motoru.
    pub yz_etkin: bool,
    /// Ollama adresi (`ana_makine:port`).
    pub yz_adres: String,
    pub yz_model: String,
    /// Tek isteğin toplam süresi (bağlanma + yanıt).
    pub yz_zaman_asimi_ms: u64,
    pub yz_baglanma_ms: u64,
    /// Bu skorun altındaki olaylar YZ'ye sorulmaz (gürültü ve GPU yükü).
    pub yz_esik: u8,
    /// Art arda bu kadar hatadan sonra YZ `yz_bekleme_sn` boyunca atlanır.
    pub yz_hata_siniri: u32,
    pub yz_bekleme_sn: u64,
    /// Loopback dışı adres yalnız `evet` ise kabul edilir (telemetri makineden çıkar).
    pub yz_uzak_izin: bool,

    // --- Politikalar ---
    pub usb_politika: Politika,
    pub calistirma_politikasi: Politika,

    // --- Ağ ---
    pub ag_aralik_ms: u64,
    /// Giden trafik bu hızı (bayt/sn) ve ortalamanın `trafik_kat` katını aşınca uyarı.
    pub trafik_esik_bps: u64,
    pub trafik_kat: f64,

    // --- Uyarı sıkıştırma ---
    /// Aynı (tür, özne) bu süre içinde tekrar ederse birleştirilir.
    pub tekrar_penceresi_sn: u64,
    /// Yüksek altı olaylar için tür başına kova (patlama, dolum aralığı).
    pub kova_kapasite: u32,
    pub kova_dolum_sn: u64,

    // --- IPC ---
    pub soket: String,
    /// Olay akışını okuyabilen grup.
    pub okuyucu_grubu: String,
    /// Eylem (süreç sonlandır, cihaz engelle…) yapabilen grup.
    pub yonetici_grubu: String,

    // --- Yollar ---
    pub izin_dosyasi: String,
    pub durum_dizini: String,
    /// İzlenen ek dizinler (virgülle); kullanıcıların İndirilenler'i kendiliğinden eklenir.
    pub izlenen_dizinler: Vec<String>,
}

impl Default for Ayar {
    fn default() -> Self {
        Ayar {
            calisma_kipi: CalismaKipi::Bagimsiz,
            uzak_eylem: UzakEylem::Koruyucu,
            yz_etkin: true,
            yz_adres: "127.0.0.1:11434".into(),
            yz_model: "qwen2.5:3b".into(),
            yz_zaman_asimi_ms: 8000,
            yz_baglanma_ms: 500,
            yz_esik: 40,
            yz_hata_siniri: 3,
            yz_bekleme_sn: 60,
            yz_uzak_izin: false,
            usb_politika: Politika::Uyar,
            calistirma_politikasi: Politika::Uyar,
            ag_aralik_ms: 2000,
            trafik_esik_bps: 5 * 1024 * 1024,
            trafik_kat: 6.0,
            tekrar_penceresi_sn: 60,
            kova_kapasite: 10,
            kova_dolum_sn: 6,
            soket: "/run/kargu/kargu.sock".into(),
            okuyucu_grubu: "kargu".into(),
            yonetici_grubu: "sudo".into(),
            izin_dosyasi: "/etc/kargu/izinler.conf".into(),
            durum_dizini: "/var/lib/kargu".into(),
            izlenen_dizinler: vec!["/tmp".into(), "/var/tmp".into(), "/dev/shm".into()],
        }
    }
}

impl Ayar {
    /// Dosya yoksa varsayılanlar kullanılır; bozuksa hata döner (yanlış
    /// yazılmış bir `engelle` sessizce `uyar`a dönmesin).
    pub fn oku(yol: &str) -> Result<Self, String> {
        match std::fs::read_to_string(yol) {
            Ok(m) => Self::ayristir(&m),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Ayar::default()),
            Err(e) => Err(format!("{yol}: {e}")),
        }
    }

    pub fn ayristir(metin: &str) -> Result<Self, String> {
        let mut a = Ayar::default();
        for (no, satir) in metin.lines().enumerate() {
            let satir = satir.split('#').next().unwrap_or("").trim();
            if satir.is_empty() {
                continue;
            }
            let hata = |m: &str| format!("{}. satır: {m}", no + 1);
            let Some((k, d)) = satir.split_once('=') else {
                return Err(hata("'anahtar = değer' bekleniyor"));
            };
            let d = d.trim().trim_matches('"').to_string();
            let sayi = |d: &str| d.parse::<u64>().map_err(|_| hata("sayı bekleniyor"));
            let evet = |d: &str| match d {
                "evet" | "true" | "1" => Ok(true),
                "hayir" | "hayır" | "false" | "0" => Ok(false),
                _ => Err(hata("evet/hayir bekleniyor")),
            };
            let pol = |d: &str| Politika::ayristir(d).ok_or_else(|| hata("uyar/engelle bekleniyor"));
            match k.trim() {
                "calisma_kipi" => {
                    a.calisma_kipi = CalismaKipi::ayristir(&d).ok_or_else(|| hata("bagimsiz/istemci bekleniyor"))?
                }
                "uzak_eylem" => {
                    a.uzak_eylem = UzakEylem::ayristir(&d).ok_or_else(|| hata("hayir/koruyucu/hepsi bekleniyor"))?
                }
                "yz_etkin" => a.yz_etkin = evet(&d)?,
                "yz_adres" => a.yz_adres = d,
                "yz_model" => a.yz_model = d,
                "yz_zaman_asimi_ms" => a.yz_zaman_asimi_ms = sayi(&d)?.clamp(500, 120_000),
                "yz_baglanma_ms" => a.yz_baglanma_ms = sayi(&d)?.clamp(50, 10_000),
                "yz_esik" => a.yz_esik = sayi(&d)?.min(100) as u8,
                "yz_hata_siniri" => a.yz_hata_siniri = sayi(&d)?.max(1) as u32,
                "yz_bekleme_sn" => a.yz_bekleme_sn = sayi(&d)?,
                "yz_uzak_izin" => a.yz_uzak_izin = evet(&d)?,
                "usb_politika" => a.usb_politika = pol(&d)?,
                "calistirma_politikasi" => a.calistirma_politikasi = pol(&d)?,
                "ag_aralik_ms" => a.ag_aralik_ms = sayi(&d)?.clamp(250, 60_000),
                "trafik_esik_bps" => a.trafik_esik_bps = sayi(&d)?,
                "trafik_kat" => {
                    a.trafik_kat = d.parse::<f64>().map_err(|_| hata("sayı bekleniyor"))?.max(1.5)
                }
                "tekrar_penceresi_sn" => a.tekrar_penceresi_sn = sayi(&d)?.max(1),
                "kova_kapasite" => a.kova_kapasite = sayi(&d)?.max(1) as u32,
                "kova_dolum_sn" => a.kova_dolum_sn = sayi(&d)?.max(1),
                "soket" => a.soket = d,
                "okuyucu_grubu" => a.okuyucu_grubu = d,
                "yonetici_grubu" => a.yonetici_grubu = d,
                "izin_dosyasi" => a.izin_dosyasi = d,
                "durum_dizini" => a.durum_dizini = d,
                "izlenen_dizinler" => {
                    a.izlenen_dizinler =
                        d.split(',').map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect()
                }
                k => return Err(hata(&format!("bilinmeyen anahtar '{k}'"))),
            }
        }
        if !a.yz_uzak_izin && a.yz_etkin && !loopback_mu(&a.yz_adres) {
            return Err(format!(
                "yz_adres = {} yerel değil; telemetri makineden çıkar. Bilerek istiyorsanız yz_uzak_izin = evet",
                a.yz_adres
            ));
        }
        Ok(a)
    }
}

pub fn loopback_mu(adres: &str) -> bool {
    let ana = adres.rsplit_once(':').map(|(h, _)| h).unwrap_or(adres);
    let ana = ana.trim_start_matches('[').trim_end_matches(']');
    ana == "localhost" || ana.parse::<std::net::IpAddr>().map(|ip| ip.is_loopback()).unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn varsayilanlar_yorumlar_ve_hatalar() {
        let a = Ayar::ayristir("# yorum\nyz_model = \"llama3.1:8b\" # son\nusb_politika=engelle\n").unwrap();
        assert_eq!(a.yz_model, "llama3.1:8b");
        assert_eq!(a.usb_politika, Politika::Engelle);
        assert_eq!(a.calistirma_politikasi, Politika::Uyar);
        assert!(Ayar::ayristir("usb_politika = engel").is_err());
        assert!(Ayar::ayristir("bilinmez = 1").is_err());
        assert!(Ayar::ayristir("yz_esik = çok").is_err());
    }

    #[test]
    fn calisma_kipi_ve_uzak_eylem() {
        use crate::kural::EylemTuru;
        let a = Ayar::ayristir("").unwrap();
        assert_eq!(a.calisma_kipi, CalismaKipi::Bagimsiz, "varsayılan tek başına");
        let a = Ayar::ayristir("calisma_kipi = istemci\nuzak_eylem = hayir").unwrap();
        assert_eq!(a.calisma_kipi, CalismaKipi::Istemci);
        assert!(!a.uzak_eylem.izin_verir(EylemTuru::SureciSonlandir));
        assert!(UzakEylem::Koruyucu.izin_verir(EylemTuru::Karantina));
        assert!(!UzakEylem::Koruyucu.izin_verir(EylemTuru::IzinListesineEkle));
        assert!(!UzakEylem::Koruyucu.izin_verir(EylemTuru::CihazaIzinVer));
        assert!(UzakEylem::Hepsi.izin_verir(EylemTuru::CihazaIzinVer));
        assert!(!UzakEylem::Hepsi.izin_verir(EylemTuru::SertlikUygula));
        assert!(Ayar::ayristir("calisma_kipi = sunucu").is_err());
        assert!(Ayar::ayristir("uzak_eylem = belki").is_err());
    }

    #[test]
    fn uzak_yz_acik_izin_ister() {
        assert!(Ayar::ayristir("yz_adres = 10.0.0.5:11434").is_err());
        assert!(Ayar::ayristir("yz_adres = 10.0.0.5:11434\nyz_uzak_izin = evet").is_ok());
        assert!(Ayar::ayristir("yz_adres = 10.0.0.5:11434\nyz_etkin = hayir").is_ok());
        assert!(Ayar::ayristir("yz_adres = [::1]:11434").is_ok());
        assert!(Ayar::ayristir("yz_adres = localhost:11434").is_ok());
    }
}
