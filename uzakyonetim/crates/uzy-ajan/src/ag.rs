// SPDX-License-Identifier: GPL-3.0-or-later
//! Ağ ayarı (statik IP / DHCP) — NetworkManager (`nmcli`) üzerinden.
//!
//! Panelden bir bağlantının IPv4 ayarı değiştirilir. Etkin bir bağlantıda
//! adres değişince ajanın sunucu bağlantısı da kopar; bu yüzden:
//!
//! 1. eski ayar saklanır, ajan **önce yanıt verir** (panel beklemede kalmaz),
//! 2. ~1.5 sn sonra yeni ayar yazılır ve bağlantı yeniden etkinleştirilir,
//! 3. bağlantı etkinleşmez ya da [`AG_GERI_ALMA_SN`] içinde sunucuya TCP ile
//!    ulaşılamazsa eski ayar geri yazılır ve bağlantı yeniden kurulur.
//!
//! Sonuç ajan belleğinde tutulur ([`AgSonuc`]); panel ağ penceresini bir
//! sonraki açışında görür. Bir anda tek değişiklik yapılır.

use std::process::Stdio;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use tokio::process::Command;
use uzy_proto::{AgBaglanti, AgSonuc, Ipv4Ayar, Payload, AG_GERI_ALMA_SN};

use crate::config;

const NMCLI: &str = "nmcli";

static SON: Mutex<Option<AgSonuc>> = Mutex::new(None);
static MESGUL: AtomicBool = AtomicBool::new(false);
static YENIDEN_BAGLAN: std::sync::OnceLock<tokio::sync::Notify> = std::sync::OnceLock::new();

/// Adres değişti: sunucu oturumu bunu bekler ve yeniden bağlanır. Eski TCP
/// bağlantısı artık olmayan adrese bağlıdır; kendiliğinden kopması dakikalar
/// sürer, o arada sunucu makineyi çevrimiçi sanıp komutları boşa gönderir.
pub fn reconnect_signal() -> &'static tokio::sync::Notify {
    YENIDEN_BAGLAN.get_or_init(tokio::sync::Notify::new)
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

fn record(baglanti: &str, durum: &str, ayrinti: impl Into<String>) {
    let s = AgSonuc { zaman: now(), baglanti: baglanti.to_string(), durum: durum.into(), ayrinti: ayrinti.into() };
    log::info!("ağ ayarı: {} — {} {}", s.baglanti, s.durum, s.ayrinti);
    *SON.lock().unwrap_or_else(|e| e.into_inner()) = Some(s);
}

/// nmcli'yi C yerelinde çalıştırır (çıktı ayrıştırılır); stdout ya da hata.
async fn nmcli(args: &[&str]) -> Result<String, String> {
    let out = Command::new(NMCLI)
        .args(args)
        .env("LC_ALL", "C.UTF-8")
        .stdin(Stdio::null())
        .output()
        .await
        .map_err(|e| format!("nmcli çalıştırılamadı: {e}"))?;
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).into_owned())
    } else {
        let err = String::from_utf8_lossy(&out.stderr);
        let line = err.lines().next().unwrap_or("").trim();
        Err(format!("nmcli: {}", line.strip_prefix("Error: ").unwrap_or(line)))
    }
}

/// nmcli `-t` satırını kaçışsız `:`lerden böler (`\:` ve `\\` değerin içidir).
fn terse_fields(line: &str) -> Vec<String> {
    let mut fields = vec![String::new()];
    let mut chars = line.chars();
    while let Some(c) = chars.next() {
        match c {
            '\\' => {
                if let Some(n) = chars.next() {
                    fields.last_mut().unwrap().push(n);
                }
            }
            ':' => fields.push(String::new()),
            _ => fields.last_mut().unwrap().push(c),
        }
    }
    fields
}

/// nmcli'nin çok değerli alanı ("a, b" ya da "a | b") → liste.
fn values(s: &str) -> Vec<String> {
    s.split([',', '|']).map(str::trim).filter(|v| !v.is_empty() && *v != "--").map(String::from).collect()
}

fn kind(nm_type: &str) -> Option<&'static str> {
    match nm_type {
        "802-3-ethernet" => Some("ethernet"),
        "802-11-wireless" => Some("wifi"),
        _ => None,
    }
}

/// Sunucunun adresi (`sunucu.json`, "host:port").
fn server_addr() -> Option<String> {
    let b = std::fs::read(config::path("sunucu.json")).ok()?;
    serde_json::from_slice::<config::Saved>(&b).ok().map(|s| s.sunucu)
}

/// Sunucuya giden yolun aygıtı (`ip route get`).
async fn server_device() -> Option<String> {
    let addr = server_addr()?;
    let ip = tokio::net::lookup_host(addr.as_str()).await.ok()?.find(|a| a.is_ipv4())?.ip().to_string();
    let out = Command::new("ip").args(["-o", "route", "get", &ip]).output().await.ok()?;
    let s = String::from_utf8_lossy(&out.stdout);
    let mut it = s.split_whitespace();
    while let Some(w) = it.next() {
        if w == "dev" {
            return it.next().map(String::from);
        }
    }
    None
}

/// Ethernet ve Wi-Fi bağlantıları, IPv4 ayarları ve şu anki adresleriyle.
async fn connections() -> Result<Vec<AgBaglanti>, String> {
    let out = nmcli(&["-t", "-f", "UUID,TYPE,NAME,DEVICE,ACTIVE", "connection", "show"]).await?;
    let path_dev = server_device().await;
    let mut list = Vec::new();
    for line in out.lines() {
        let f = terse_fields(line);
        if f.len() < 5 {
            continue;
        }
        let Some(tur) = kind(&f[1]) else { continue };
        let (uuid, ad, aygit, etkin) = (f[0].clone(), f[2].clone(), f[3].clone(), f[4] == "yes");
        let conf = nmcli(&["-t", "-g", "ipv4.method,ipv4.addresses,ipv4.gateway,ipv4.dns", "connection", "show", "uuid", &uuid])
            .await
            .unwrap_or_default();
        let mut c = conf.lines();
        let mut next = || c.next().unwrap_or("").trim().to_string();
        let (yontem, adresler, gecit, dns) = (next(), values(&next()), next(), values(&next()));
        let (mut gecerli_adresler, mut gecerli_gecit) = (Vec::new(), String::new());
        if etkin && !aygit.is_empty() {
            let cur = nmcli(&["-t", "-g", "IP4.ADDRESS,IP4.GATEWAY", "device", "show", &aygit]).await.unwrap_or_default();
            let mut d = cur.lines();
            gecerli_adresler = values(d.next().unwrap_or(""));
            gecerli_gecit = d.next().unwrap_or("").trim().to_string();
        }
        let sunucu_yolu = etkin && !aygit.is_empty() && path_dev.as_deref() == Some(aygit.as_str());
        list.push(AgBaglanti {
            uuid,
            ad,
            tur: tur.into(),
            aygit: if etkin { aygit } else { String::new() },
            etkin,
            yontem,
            adresler,
            gecit,
            dns,
            gecerli_adresler,
            gecerli_gecit,
            sunucu_yolu,
        });
    }
    // Etkinler ve sunucu yolu önce.
    list.sort_by_key(|c| (!c.sunucu_yolu, !c.etkin, c.tur.clone(), c.ad.clone()));
    Ok(list)
}

pub async fn info() -> Result<Payload, String> {
    let son = SON.lock().unwrap_or_else(|e| e.into_inner()).clone();
    Ok(Payload::Ag { baglantilar: connections().await?, son })
}

/// `nmcli connection modify` argümanları (IPv4 ayarının tamamı).
fn modify_args(method: &str, addresses: &str, gateway: &str, dns: &str) -> Vec<String> {
    // Adresler yöntemden önce: "manual" adres olmadan reddedilir.
    ["ipv4.addresses", addresses, "ipv4.gateway", gateway, "ipv4.dns", dns, "ipv4.method", method]
        .iter()
        .map(|s| s.to_string())
        .collect()
}

fn new_args(ipv4: &Ipv4Ayar) -> Vec<String> {
    match ipv4 {
        Ipv4Ayar::Dhcp => modify_args("auto", "", "", ""),
        Ipv4Ayar::Statik { adres, gecit, dns } => modify_args("manual", adres.trim(), gecit.trim(), &dns.join(",")),
    }
}

async fn modify(uuid: &str, args: &[String]) -> Result<(), String> {
    let mut a: Vec<&str> = vec!["connection", "modify", "uuid", uuid];
    a.extend(args.iter().map(String::as_str));
    nmcli(&a).await.map(|_| ())
}

async fn up(uuid: &str) -> Result<(), String> {
    let r = nmcli(&["--wait", "30", "connection", "up", "uuid", uuid]).await;
    // Başarısız da olsa bağlantı yeniden kuruldu, adres değişmiş olabilir.
    reconnect_signal().notify_one();
    r?;
    let state = nmcli(&["-t", "-g", "GENERAL.STATE", "connection", "show", "uuid", uuid]).await.unwrap_or_default();
    if state.trim() == "activated" {
        Ok(())
    } else {
        Err("bağlantı etkinleşmedi".into())
    }
}

/// `deadline`'a kadar sunucuya TCP ile ulaşılabildi mi?
async fn server_reachable(deadline: Instant) -> bool {
    let Some(addr) = server_addr() else { return true }; // kayıtsız: denetlenecek bir şey yok
    while Instant::now() < deadline {
        let attempt = tokio::time::timeout(Duration::from_secs(3), tokio::net::TcpStream::connect(addr.as_str())).await;
        if matches!(attempt, Ok(Ok(_))) {
            return true;
        }
        tokio::time::sleep(Duration::from_secs(2)).await;
    }
    false
}

fn valid_uuid(s: &str) -> bool {
    s.len() == 36 && s.bytes().all(|b| b.is_ascii_hexdigit() || b == b'-')
}

fn describe(ipv4: &Ipv4Ayar) -> String {
    match ipv4 {
        Ipv4Ayar::Dhcp => "DHCP".into(),
        Ipv4Ayar::Statik { adres, gecit, .. } if gecit.is_empty() => format!("statik {adres}"),
        Ipv4Ayar::Statik { adres, gecit, .. } => format!("statik {adres}, ağ geçidi {gecit}"),
    }
}

pub async fn set(uuid: String, ipv4: Ipv4Ayar) -> Result<Payload, String> {
    ipv4.check()?;
    if !valid_uuid(&uuid) {
        return Err("bağlantı kimliği geçersiz".into());
    }
    let list = connections().await?;
    let c = list.into_iter().find(|c| c.uuid == uuid).ok_or("bağlantı bulunamadı (yalnız Ethernet ve Wi-Fi)")?;
    if MESGUL.swap(true, Ordering::SeqCst) {
        return Err("başka bir ağ değişikliği sürüyor; biraz sonra yeniden deneyin".into());
    }
    let old = modify_args(&c.yontem, &c.adresler.join(","), &c.gecit, &c.dns.join(","));
    let new = new_args(&ipv4);
    let what = describe(&ipv4);

    if !c.etkin {
        // Kayıtlı ama kullanılmayan profil: yalnız yazılır, bir sonraki
        // bağlanmada geçerli olur; kopma riski yok.
        let r = modify(&uuid, &new).await;
        MESGUL.store(false, Ordering::SeqCst);
        r?;
        record(&c.ad, "uygulandi", format!("{what} (bağlantı etkin değil; bir sonraki bağlanmada geçerli)"));
        return Ok(Payload::AgUygulaniyor { etkin: false });
    }

    record(&c.ad, "uygulaniyor", what.clone());
    tokio::spawn(async move {
        // Yanıt sunucuya gitsin, sonra bağlantı kopabilir.
        tokio::time::sleep(Duration::from_millis(1500)).await;
        let applied = match modify(&uuid, &new).await {
            Ok(()) => up(&uuid).await,
            Err(e) => Err(e),
        };
        let failure = match applied {
            Err(e) => Some(e),
            Ok(()) if server_reachable(Instant::now() + Duration::from_secs(AG_GERI_ALMA_SN)).await => None,
            Ok(()) => Some(format!("yeni ayarla {AG_GERI_ALMA_SN} sn içinde sunucuya ulaşılamadı")),
        };
        match failure {
            None => record(&c.ad, "uygulandi", what),
            Some(why) => {
                log::warn!("ağ ayarı geri alınıyor ({}): {why}", c.ad);
                let restored = match modify(&uuid, &old).await {
                    Ok(()) => up(&uuid).await,
                    Err(e) => Err(e),
                };
                match restored {
                    Ok(()) => record(&c.ad, "geri_alindi", format!("{what}: {why}; eski ayara dönüldü")),
                    Err(e) => record(&c.ad, "hata", format!("{what}: {why}; eski ayar da kurulamadı: {e}")),
                }
            }
        }
        MESGUL.store(false, Ordering::SeqCst);
    });
    Ok(Payload::AgUygulaniyor { etkin: true })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nmcli_parsing() {
        assert_eq!(terse_fields(r"a:b\:c:"), ["a", "b:c", ""]);
        assert_eq!(values("192.168.1.5/24, 10.0.0.2/8"), ["192.168.1.5/24", "10.0.0.2/8"]);
        assert_eq!(values("1.1.1.1 | 8.8.8.8"), ["1.1.1.1", "8.8.8.8"]);
        assert_eq!(values("1.1.1.1,8.8.8.8"), ["1.1.1.1", "8.8.8.8"]);
        assert!(values("").is_empty() && values("--").is_empty());
        assert!(valid_uuid("ac4e3063-e9bb-3891-aa1c-e1f046eb5987"));
        assert!(!valid_uuid("ac4e3063-e9bb-3891-aa1c-e1f046eb598;") && !valid_uuid("x"));
    }

    #[test]
    fn modify_arguments() {
        let st = Ipv4Ayar::Statik { adres: "192.168.1.50/24".into(), gecit: "192.168.1.1".into(), dns: vec!["1.1.1.1".into(), "8.8.8.8".into()] };
        assert_eq!(
            new_args(&st),
            ["ipv4.addresses", "192.168.1.50/24", "ipv4.gateway", "192.168.1.1", "ipv4.dns", "1.1.1.1,8.8.8.8", "ipv4.method", "manual"]
        );
        assert_eq!(new_args(&Ipv4Ayar::Dhcp), ["ipv4.addresses", "", "ipv4.gateway", "", "ipv4.dns", "", "ipv4.method", "auto"]);
    }
}
