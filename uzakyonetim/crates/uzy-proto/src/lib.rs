// SPDX-License-Identifier: GPL-3.0-or-later
//! Uzak Yönetim wire protocol between the agent (`uzy-ajan`, one per BacakOS
//! machine) and the server (`uzy-sunucu`).
//!
//! Transport: TLS 1.2/1.3 on the agent port (default 8444). The **agent
//! dials out** to the server, so machines behind NAT / on other networks need
//! no open ports. Frames are `[u32 big-endian length][JSON]`, capped at
//! [`MAX_FRAME`].
//!
//! The command set is deliberately closed: there is no "run this shell
//! command". A compromised server can only ask for what [`Command`] lists, and
//! each machine's local policy file can switch any of those off.

use serde::{Deserialize, Serialize};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};

/// Default TCP port of the agent gateway (mTLS).
pub const AGENT_PORT: u16 = 8444;
/// Largest frame accepted (a scaled JPEG screenshot fits comfortably).
pub const MAX_FRAME: usize = 8 * 1024 * 1024;
/// Largest first frame on the gateway, before the peer is known: a `Kayit`
/// (token + CSR) or a `Merhaba` is a few KiB. Without this cap anyone who
/// can reach the port could make the server allocate 8 MiB per connection.
pub const MAX_FIRST_FRAME: usize = 64 * 1024;
pub const PROTOCOL_VERSION: u32 = 1;

/// Agent → server.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "tur", rename_all = "snake_case")]
pub enum AgentMsg {
    /// Only valid on a connection **without** a client certificate: trade a
    /// one-time join token for a signed client certificate.
    Kayit { jeton: String, csr_pem: String, makine_adi: String },
    /// First frame of every authenticated (client-cert) connection.
    Merhaba(Hello),
    Yanit { id: u64, sonuc: Result<Payload, String> },
    Ekran(Screenshot),
    /// Kargu's mode on this machine changed (kargud restarted with another
    /// `calisma_kipi`, was installed or removed). Sent only to a server that
    /// announced Kargu support in [`ServerMsg::Ayarlar`].
    KarguDurum { bilgi: Option<KarguInfo> },
    /// Kargu event records (`{"tur":"olay"|"guncelleme","olay":…,
    /// "degerlendirme":…}`), at most [`KARGU_BATCH`] per frame. Only while
    /// the machine's Kargu runs with `calisma_kipi = istemci`.
    KarguOlaylar { liste: Vec<serde_json::Value> },
    /// Turan PIN giriş günlüğünden yeni satırlar, en çok [`PIN_LOG_BATCH`].
    /// Yalnız [`ServerMsg::Ayarlar`]'da `giris_pin` bildiren sunucuya ve
    /// yerel politika `giris_pin` açıkken gönderilir.
    PinGirisleri { liste: Vec<PinGiris> },
}

/// Bir çerçevedeki en çok PIN giriş satırı.
pub const PIN_LOG_BATCH: usize = 200;

/// Most Kargu records in one frame.
pub const KARGU_BATCH: usize = 100;
/// Largest single Kargu record (serialized) the agent forwards and the
/// server stores.
pub const KARGU_RECORD_MAX: usize = 32 * 1024;

/// The machine's Kargu (HIDS), as its local configuration states it.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct KarguInfo {
    /// `bagimsiz` (standalone: nothing leaves the machine) or `istemci`.
    pub kip: String,
    /// Which actions the server may request: `hayir` | `koruyucu` | `hepsi`.
    pub uzak_eylem: String,
    pub surum: String,
}

impl KarguInfo {
    pub fn client(&self) -> bool {
        self.kip == "istemci"
    }
}

/// Read-only Kargu queries the server may make.
pub const KARGU_QUERIES: &[&str] = &["durum", "portlar", "cihazlar", "karantina", "son_olaylar"];
/// Kargu actions a server may request at all; the machine's `uzak_eylem`
/// narrows this further (kargud enforces it).
pub const KARGU_ACTIONS: &[&str] = &["sureci_sonlandir", "cihazi_engelle", "karantina", "cihaza_izin_ver", "izin_listesine_ekle"];

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Hello {
    pub protokol: u32,
    pub makine_adi: String,
    pub isletim_sistemi: String,
    pub ajan_surumu: String,
    pub politika: Policy,
    /// `None`: Kargu is not installed / not running (or an older agent).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kargu: Option<KarguInfo>,
}

/// What this machine's local admin allows (`/etc/uzakyonetim/politika.toml`).
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
pub struct Policy {
    pub hesap_acma: bool,
    /// Missing in messages from agents older than account deletion.
    #[serde(default = "enabled")]
    pub hesap_silme: bool,
    pub bacakonay: bool,
    pub ekran_izleme: bool,
    /// Filonun Turan giriş PIN'leri (öğretmen PIN'leri) bu makinede geçerli
    /// olabilir. Bu alanı göndermeyen eski ajanlar PIN komutunu tanımaz → `false`.
    #[serde(default)]
    pub giris_pin: bool,
    /// Panelden bilgisayarın adı (hostname) değiştirilebilir. Eski ajanlar
    /// bu komutu tanımaz → `false`.
    #[serde(default)]
    pub bilgisayar_adi: bool,
    /// Panelden ağ bağlantılarının IPv4 ayarı (statik IP / DHCP)
    /// değiştirilebilir. Eski ajanlar bu komutu tanımaz → `false`.
    #[serde(default)]
    pub ag_ayari: bool,
}

impl Default for Policy {
    fn default() -> Self {
        Policy {
            hesap_acma: true,
            hesap_silme: true,
            bacakonay: true,
            ekran_izleme: true,
            giris_pin: true,
            bilgisayar_adi: true,
            ag_ayari: true,
        }
    }
}

fn enabled() -> bool {
    true
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Screenshot {
    /// Unix seconds.
    pub zaman: u64,
    /// Whose session was on screen (`None` = login screen).
    pub oturum: Option<String>,
    pub jpeg_b64: String,
}

/// Server → agent.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "tur", rename_all = "snake_case")]
pub enum ServerMsg {
    /// Answer to [`AgentMsg::Kayit`].
    KayitTamam { sertifika_pem: String, ca_pem: String, makine_id: String },
    KayitRed { neden: String },
    /// Answer to [`AgentMsg::Merhaba`] and on every settings change.
    /// `kargu`: this server accepts [`AgentMsg::KarguDurum`] and
    /// [`AgentMsg::KarguOlaylar`] (older servers drop a connection that sends them).
    Ayarlar {
        ekran_araligi_sn: u32,
        #[serde(default)]
        kargu: bool,
        /// Bu sunucu [`AgentMsg::PinGirisleri`] kabul eder.
        #[serde(default)]
        giris_pin: bool,
        /// Sunucudaki bu makinenin en yeni PIN girişi (Unix sn): ajan bundan
        /// eski satırları yeniden göndermez. Yalnız bağlantının ilk
        /// `Ayarlar`'ında; sonrakilerde `None`.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pin_imleci: Option<u64>,
    },
    Komut { id: u64, komut: Command },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "islem", rename_all = "snake_case")]
pub enum Command {
    KullanicilariListele,
    /// Create a normal (non-admin) local account. `ilk_giriste_degistir`:
    /// expire the password so the person sets their own at the first login
    /// (the admin who typed it then no longer knows it).
    HesapAc {
        kullanici: String,
        tam_ad: String,
        parola: String,
        #[serde(default)]
        ilk_giriste_degistir: bool,
    },
    /// Delete a normal (non-admin) local account with its home directory.
    HesapSil { kullanici: String },
    /// Start a Bacak Onay enrollment: a fresh secret is held **in the agent's
    /// memory** and its `otpauth://` URI returned for the QR. Nothing is
    /// written until [`Command::BacakonayOnayla`] proves the phone has it.
    BacakonayBaslat { kullanici: String },
    BacakonayOnayla { kullanici: String, kod: String },
    BacakonayKaldir { kullanici: String },
    EkranAl,
    /// One of [`KARGU_QUERIES`]; sent only to an agent whose `Merhaba`
    /// reported Kargu in client mode.
    KarguSorgu { sorgu: String },
    /// One of [`KARGU_ACTIONS`] on `hedef` (pid, USB bus id, file path…).
    KarguEylem { eylem: String, hedef: String },
    /// Filonun bütün giriş PIN'leri (yalnız özetleri). Ajan makinedeki PIN
    /// deposunu bu listeyle **değiştirir**: sunucu tek kaynaktır, silinen PIN
    /// makineden de kalkar. Yalnız `politika.giris_pin` bildiren ajana gider.
    PinEsitle { liste: Vec<PinKaydi> },
    /// Bilgisayarın adını (hostname) değiştir; `/etc/hosts` da güncellenir.
    BilgisayarAdi { ad: String },
    /// Ethernet / Wi-Fi bağlantılarını ve IPv4 ayarlarını listele.
    AgBilgisi,
    /// `uuid` bağlantısının IPv4 ayarını değiştir. Bağlantı etkinse ajan önce
    /// yanıt verir, sonra uygular; [`AG_GERI_ALMA_SN`] içinde sunucuya
    /// ulaşamazsa eski ayara kendiliğinden döner.
    AgAyarla { uuid: String, ipv4: Ipv4Ayar },
}

/// Yeni ağ ayarıyla sunucuya bu kadar saniyede ulaşılamazsa geri alınır.
pub const AG_GERI_ALMA_SN: u64 = 60;

/// Bir bağlantının IPv4 ayarı.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "yontem", rename_all = "snake_case")]
pub enum Ipv4Ayar {
    /// Adres DHCP'den.
    Dhcp,
    /// Elle: `adres` "192.168.1.50/24" biçiminde; `gecit` boş olabilir.
    Statik {
        adres: String,
        #[serde(default)]
        gecit: String,
        #[serde(default)]
        dns: Vec<String>,
    },
}

impl Ipv4Ayar {
    /// Alanları denetler (ajan da sunucu da).
    pub fn check(&self) -> Result<(), String> {
        let Ipv4Ayar::Statik { adres, gecit, dns } = self else { return Ok(()) };
        let (ip, prefix) = parse_ipv4_cidr(adres)
            .ok_or("IP adresi 192.168.1.50/24 biçiminde olmalı (ağ öneki 8–32)")?;
        if !usable_host(ip) {
            return Err("bu IP adresi bir bilgisayara verilemez".into());
        }
        if prefix < 31 {
            let mask = u32::MAX << (32 - prefix);
            let (a, net) = (u32::from(ip), u32::from(ip) & mask);
            if a == net || a == net | !mask {
                return Err("IP adresi ağın kendi adresi ya da yayın adresi olamaz".into());
            }
        }
        if !gecit.is_empty() {
            let g: std::net::Ipv4Addr = gecit.parse().map_err(|_| "ağ geçidi geçersiz")?;
            if !usable_host(g) {
                return Err("ağ geçidi geçersiz".into());
            }
            let mask = if prefix == 0 { 0 } else { u32::MAX << (32 - prefix) };
            if u32::from(g) & mask != u32::from(ip) & mask {
                return Err("ağ geçidi IP adresiyle aynı ağda olmalı".into());
            }
            if g == ip {
                return Err("ağ geçidi bilgisayarın kendi adresi olamaz".into());
            }
        }
        if dns.len() > 3 {
            return Err("en çok 3 DNS sunucusu".into());
        }
        for d in dns {
            let d: std::net::Ipv4Addr = d.parse().map_err(|_| format!("DNS sunucusu geçersiz: {d}"))?;
            if d.is_unspecified() || d.is_broadcast() || d.is_multicast() {
                return Err(format!("DNS sunucusu geçersiz: {d}"));
            }
        }
        Ok(())
    }
}

/// "a.b.c.d/n" → (adres, önek); önek 8–32.
pub fn parse_ipv4_cidr(s: &str) -> Option<(std::net::Ipv4Addr, u8)> {
    let (ip, prefix) = s.trim().split_once('/')?;
    let prefix: u8 = prefix.parse().ok()?;
    ((8..=32).contains(&prefix)).then_some(())?;
    Some((ip.parse().ok()?, prefix))
}

fn usable_host(ip: std::net::Ipv4Addr) -> bool {
    !(ip.is_unspecified() || ip.is_loopback() || ip.is_broadcast() || ip.is_multicast() || ip.is_link_local())
}

/// Bir NetworkManager bağlantısı (Ethernet ya da Wi-Fi profili).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct AgBaglanti {
    pub uuid: String,
    pub ad: String,
    /// `ethernet` | `wifi`
    pub tur: String,
    /// Etkinse aygıt (enp2s0…), değilse boş.
    pub aygit: String,
    pub etkin: bool,
    /// `auto` (DHCP) | `manual` (statik) | NetworkManager'ın başka bir yöntemi.
    pub yontem: String,
    /// Ayarlanan (statik) adresler, "a.b.c.d/n".
    pub adresler: Vec<String>,
    pub gecit: String,
    pub dns: Vec<String>,
    /// Şu an aygıtta olan adresler (DHCP'den gelen de).
    pub gecerli_adresler: Vec<String>,
    pub gecerli_gecit: String,
    /// Sunucuya bu bağlantı üzerinden ulaşılıyor.
    pub sunucu_yolu: bool,
}

/// Son ağ değişikliğinin sonucu (ajan belleğinde, panelde gösterilir).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct AgSonuc {
    pub zaman: u64,
    pub baglanti: String,
    /// `uygulaniyor` | `uygulandi` | `geri_alindi` | `hata`
    pub durum: String,
    #[serde(default)]
    pub ayrinti: String,
}

/// Filoda en çok giriş PIN'i.
pub const PIN_MAX_ENTRIES: usize = 500;
/// PIN uzunluğu (rakam). Turan ve masaüstündeki kişisel PIN ile aynı.
pub const PIN_LEN: std::ops::RangeInclusive<usize> = 6..=8;

/// PIN: 6–8 rakam.
pub fn valid_pin(pin: &str) -> bool {
    PIN_LEN.contains(&pin.len()) && pin.bytes().all(|b| b.is_ascii_digit())
}

/// Bilgisayar adı (RFC 1123 tek etiket): 1–63 karakter, İngilizce harf, rakam
/// ve `-`; `-` ile başlamaz/bitmez, yalnız rakamdan oluşmaz.
pub fn valid_hostname(s: &str) -> bool {
    (1..=63).contains(&s.len())
        && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
        && !s.starts_with('-')
        && !s.ends_with('-')
        && !s.bytes().all(|b| b.is_ascii_digit())
}

/// Öğretmen adı: boş değil, en çok 64 karakter, kontrol karakteri yok.
pub fn valid_teacher_name(name: &str) -> bool {
    let n = name.trim();
    !n.is_empty() && n.chars().count() <= 64 && !n.chars().any(char::is_control)
}

/// Filonun bir giriş PIN'i. `ozet`: `v1:<tur>:<tuz hex>:<özet hex>` (tuzlu,
/// yinelenmiş SHA-256); PIN'in kendisi sunucuda da makinede de saklanmaz.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct PinKaydi {
    pub id: String,
    /// Öğretmenin adı.
    pub ad: String,
    /// PIN'in açtığı yerel hesap (her makinede bu adla).
    pub kullanici: String,
    pub ozet: String,
    pub olusturma: u64,
    pub degisiklik: u64,
}

/// Bir makinede uygulanamayan PIN ve nedeni (hesap yok, yönetici…).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct PinAtlanan {
    pub id: String,
    pub neden: String,
}

/// Turan'ın PIN giriş günlüğünden bir satır.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct PinGiris {
    pub zaman: u64,
    pub kullanici: String,
    /// Öğretmen PIN'inin kimliği, `kisisel` (hesabın kendi PIN'i) ya da boş
    /// (tutmayan deneme).
    #[serde(default)]
    pub pin: String,
    /// Öğretmenin adı (tutmayan denemede boş).
    #[serde(default)]
    pub ad: String,
    /// `basarili` | `yanlis` | `kilitli`
    pub sonuc: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "tur", rename_all = "snake_case")]
pub enum Payload {
    Tamam,
    /// kargud's answer to a [`Command::KarguSorgu`] / [`Command::KarguEylem`].
    Kargu { veri: serde_json::Value },
    Kullanicilar { liste: Vec<UserInfo> },
    OtpUri { uri: String },
    Ekran(Screenshot),
    /// [`Command::PinEsitle`]'nin sonucu.
    PinDurum { uygulanan: u32, atlanan: Vec<PinAtlanan> },
    /// [`Command::AgBilgisi`]'nin yanıtı.
    Ag { baglantilar: Vec<AgBaglanti>, son: Option<AgSonuc> },
    /// [`Command::AgAyarla`]: kaydedildi; `etkin` ise birazdan uygulanacak
    /// (bağlantı kısa süre kopabilir), [`AG_GERI_ALMA_SN`] sn'de geri alma.
    AgUygulaniyor { etkin: bool },
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct UserInfo {
    pub kullanici: String,
    pub tam_ad: String,
    pub uid: u32,
    pub bacakonay: bool,
    pub yonetici: bool,
}

/// Account names the agent will create/touch: lowercase POSIX-ish, no path
/// or option tricks. Mirrors Debian's default `NAME_REGEX`.
pub fn valid_username(name: &str) -> bool {
    let b = name.as_bytes();
    !b.is_empty()
        && b.len() <= 32
        && (b[0].is_ascii_lowercase() || b[0] == b'_')
        && b.iter().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, b'_' | b'-'))
}

pub async fn write_frame<W: AsyncWrite + Unpin, T: Serialize>(w: &mut W, msg: &T) -> std::io::Result<()> {
    let body = serde_json::to_vec(msg).map_err(std::io::Error::other)?;
    if body.len() > MAX_FRAME {
        return Err(std::io::Error::other("çerçeve çok büyük"));
    }
    w.write_all(&(body.len() as u32).to_be_bytes()).await?;
    w.write_all(&body).await?;
    w.flush().await
}

/// `Ok(None)` on clean EOF.
pub async fn read_frame<R: AsyncRead + Unpin, T: for<'de> Deserialize<'de>>(r: &mut R) -> std::io::Result<Option<T>> {
    read_frame_max(r, MAX_FRAME).await
}

/// [`read_frame`] with a tighter size limit (see [`MAX_FIRST_FRAME`]).
pub async fn read_frame_max<R: AsyncRead + Unpin, T: for<'de> Deserialize<'de>>(
    r: &mut R,
    max: usize,
) -> std::io::Result<Option<T>> {
    let mut len = [0u8; 4];
    match r.read_exact(&mut len).await {
        Ok(_) => {}
        Err(e) if e.kind() == std::io::ErrorKind::UnexpectedEof => return Ok(None),
        Err(e) => return Err(e),
    }
    let len = u32::from_be_bytes(len) as usize;
    if len > max {
        return Err(std::io::Error::other("çerçeve sınırı aşıldı"));
    }
    let mut body = vec![0u8; len];
    r.read_exact(&mut body).await?;
    serde_json::from_slice(&body).map(Some).map_err(std::io::Error::other)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn usernames() {
        for ok in ["ayse", "ali_veli", "ogr-12", "_svc"] {
            assert!(valid_username(ok), "{ok}");
        }
        for bad in ["", "Ayse", "1ali", "a b", "../x", "-x", "ş", "averyveryveryveryveryverylongname1"] {
            assert!(!valid_username(bad), "{bad}");
        }
    }

    #[test]
    fn policy_from_older_agent() {
        // Agents before account deletion don't send `hesap_silme`.
        let p: Policy = serde_json::from_str(r#"{"hesap_acma":false,"bacakonay":true,"ekran_izleme":true}"#).unwrap();
        assert!(!p.hesap_acma && p.hesap_silme);
        // ...nor `giris_pin`: such an agent can't take PIN commands.
        assert!(!p.giris_pin);
    }

    #[test]
    fn older_peers_without_kargu() {
        // Server before Kargu: no `kargu` in Ayarlar → agent must not send Kargu frames.
        let m: ServerMsg = serde_json::from_str(r#"{"tur":"ayarlar","ekran_araligi_sn":60}"#).unwrap();
        assert!(matches!(m, ServerMsg::Ayarlar { kargu: false, giris_pin: false, pin_imleci: None, .. }));
        // Agent before Kargu: Hello without the field.
        let h: Hello = serde_json::from_str(
            r#"{"protokol":1,"makine_adi":"a","isletim_sistemi":"b","ajan_surumu":"c",
                "politika":{"hesap_acma":true,"bacakonay":true,"ekran_izleme":true}}"#,
        )
        .unwrap();
        assert!(h.kargu.is_none());
    }

    #[test]
    fn hostnames() {
        for ok in ["bacakos", "BacakOS", "tahta-12", "a", "lab01-sinif3"] {
            assert!(valid_hostname(ok), "{ok}");
        }
        for bad in ["", "-a", "a-", "tahta 1", "tahta.okul", "ş", "123", &"a".repeat(64)] {
            assert!(!valid_hostname(bad), "{bad}");
        }
    }

    #[test]
    fn ipv4_settings() {
        let st = |a: &str, g: &str, d: &[&str]| Ipv4Ayar::Statik {
            adres: a.into(),
            gecit: g.into(),
            dns: d.iter().map(|s| s.to_string()).collect(),
        };
        assert!(Ipv4Ayar::Dhcp.check().is_ok());
        assert!(st("192.168.1.50/24", "192.168.1.1", &["192.168.1.1", "8.8.8.8"]).check().is_ok());
        assert!(st("10.0.5.7/16", "", &[]).check().is_ok());
        assert!(st("192.168.1.50/32", "", &[]).check().is_ok());
        for (a, g, d) in [
            ("192.168.1.50", "", vec![]),            // önek yok
            ("192.168.1.50/33", "", vec![]),         // önek büyük
            ("192.168.1.50/4", "", vec![]),          // önek küçük
            ("192.168.1.0/24", "", vec![]),          // ağ adresi
            ("192.168.1.255/24", "", vec![]),        // yayın
            ("127.0.0.5/8", "", vec![]),             // geri döngü
            ("169.254.3.4/16", "", vec![]),          // link-local
            ("300.1.1.1/24", "", vec![]),
            ("192.168.1.50/24", "192.168.2.1", vec![]), // geçit başka ağda
            ("192.168.1.50/24", "192.168.1.50", vec![]),
            ("192.168.1.50/24", "x", vec![]),
            ("192.168.1.50/24", "", vec!["1.1.1"]),
            ("192.168.1.50/24", "", vec!["1.1.1.1", "8.8.8.8", "9.9.9.9", "1.0.0.1"]),
        ] {
            assert!(st(a, g, &d).check().is_err(), "{a} {g} {d:?}");
        }
        // JSON biçimi (panel ↔ sunucu ↔ ajan).
        let j = serde_json::to_string(&Command::AgAyarla { uuid: "u".into(), ipv4: Ipv4Ayar::Dhcp }).unwrap();
        assert_eq!(j, r#"{"islem":"ag_ayarla","uuid":"u","ipv4":{"yontem":"dhcp"}}"#);
        let p: Policy = serde_json::from_str(r#"{"hesap_acma":true,"bacakonay":true,"ekran_izleme":true}"#).unwrap();
        assert!(!p.ag_ayari, "eski ajan ağ komutunu tanımaz");
    }

    #[test]
    fn pins_and_names() {
        assert!(valid_pin("123456") && valid_pin("12345678"));
        assert!(!valid_pin("12345") && !valid_pin("123456789") && !valid_pin("12345a") && !valid_pin(""));
        assert!(valid_teacher_name("Ayşe Yılmaz"));
        assert!(!valid_teacher_name("  ") && !valid_teacher_name("a\nb") && !valid_teacher_name(&"x".repeat(65)));
    }

    #[tokio::test]
    async fn frame_roundtrip() {
        let (mut a, mut b) = tokio::io::duplex(1024);
        let msg = ServerMsg::Komut { id: 7, komut: Command::BacakonayBaslat { kullanici: "ayse".into() } };
        write_frame(&mut a, &msg).await.unwrap();
        let got: ServerMsg = read_frame(&mut b).await.unwrap().unwrap();
        assert!(matches!(got, ServerMsg::Komut { id: 7, komut: Command::BacakonayBaslat { .. } }));
        drop(a);
        assert!(read_frame::<_, ServerMsg>(&mut b).await.unwrap().is_none());
    }

    #[tokio::test]
    async fn oversized_first_frame_is_refused_before_allocating() {
        let (mut a, mut b) = tokio::io::duplex(64);
        // Only the length prefix is sent: an 8 MiB claim must fail at once.
        a.write_all(&(MAX_FRAME as u32).to_be_bytes()).await.unwrap();
        assert!(read_frame_max::<_, ServerMsg>(&mut b, MAX_FIRST_FRAME).await.is_err());
    }
}
