// SPDX-License-Identifier: GPL-3.0-or-later
//! `uzakyonetim-ajan` — connects this BacakOS machine to an Uzak Yönetim server.
//!
//! ```text
//! sudo uzakyonetim-ajan kaydol <katılım-kodu> [--ad MAKINE_ADI] [--zorla]
//! sudo systemctl enable --now uzakyonetim-ajan     # runs `calistir`
//! sudo uzakyonetim-ajan durum
//! ```

mod ag;
mod config;
mod kargu;
mod pin;
mod ops;
mod screen;
mod tls;

use std::os::unix::fs::OpenOptionsExt;
use std::io::Write;
use std::sync::Arc;
use std::time::Duration;

use tokio::sync::{mpsc, watch};
use uzy_proto::{read_frame, write_frame, AgentMsg, Command, Hello, Payload, ServerMsg, PROTOCOL_VERSION};

use config::{JoinCode, Saved};

const USAGE: &str = "\
Kullanım:
  uzakyonetim-ajan kaydol <katılım-kodu> [--ad MAKINE_ADI] [--zorla]
      Bu makineyi yönetim sunucusuna kaydeder (panel → Makine ekle).
  uzakyonetim-ajan calistir     Sunucuya bağlanır (systemd servisi bunu çalıştırır).
  uzakyonetim-ajan durum        Kayıt ve yerel politika durumunu gösterir.";

fn main() -> std::process::ExitCode {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info")).init();
    let args: Vec<String> = std::env::args().skip(1).collect();
    if unsafe { libc::geteuid() } != 0 {
        eprintln!("uzakyonetim-ajan: root yetkisi gerekli (sudo).");
        return std::process::ExitCode::from(1);
    }
    let rt = tokio::runtime::Runtime::new().expect("tokio");
    let res = match args.first().map(String::as_str) {
        Some("kaydol") => rt.block_on(enroll(&args[1..])),
        Some("calistir") => rt.block_on(run_forever()),
        Some("durum") => status(),
        _ => {
            eprintln!("{USAGE}");
            return std::process::ExitCode::from(2);
        }
    };
    match res {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("uzakyonetim-ajan: {e}");
            std::process::ExitCode::from(1)
        }
    }
}

fn write_private(name: &str, data: &[u8], mode: u32) -> Result<(), String> {
    let p = config::path(name);
    let tmp = p.with_extension("tmp");
    let _ = std::fs::remove_file(&tmp);
    let mut f = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(mode)
        .open(&tmp)
        .map_err(|e| format!("{}: {e}", tmp.display()))?;
    f.write_all(data).and_then(|_| f.sync_all()).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, &p).map_err(|e| e.to_string())
}

async fn enroll(args: &[String]) -> Result<(), String> {
    let code = args.iter().find(|a| !a.starts_with("--")).ok_or("katılım kodu gerekli")?;
    let join = JoinCode::parse(code)?;
    if config::path("ajan.crt").exists() && !args.iter().any(|a| a == "--zorla") {
        return Err("bu makine zaten kayıtlı; yeniden kaydetmek için --zorla ekleyin".into());
    }
    let name = args
        .iter()
        .position(|a| a == "--ad")
        .and_then(|i| args.get(i + 1).cloned())
        .unwrap_or_else(|| std::fs::read_to_string("/etc/hostname").unwrap_or_default().trim().to_string());

    // Fresh key pair generated here; only the CSR (public key) leaves the machine.
    let key = rcgen::KeyPair::generate().map_err(|e| e.to_string())?;
    let mut params = rcgen::CertificateParams::new(Vec::<String>::new()).map_err(|e| e.to_string())?;
    params.distinguished_name.push(rcgen::DnType::CommonName, name.clone());
    let csr = params.serialize_request(&key).map_err(|e| e.to_string())?.pem().map_err(|e| e.to_string())?;

    let pinned = Arc::new(tls::PinnedCa::new(&join.f));
    let mut conn = match renewal(&join).await {
        Some(c) => c,
        None => tls::connect_enroll(&join.s, pinned.clone()).await?,
    };
    write_frame(&mut conn, &AgentMsg::Kayit { jeton: join.j.clone(), csr_pem: csr, makine_adi: name.clone() })
        .await
        .map_err(|e| e.to_string())?;
    let reply: ServerMsg = read_frame(&mut conn).await.map_err(|e| e.to_string())?.ok_or("sunucu yanıt vermedi")?;
    let (cert, ca, id) = match reply {
        ServerMsg::KayitTamam { sertifika_pem, ca_pem, makine_id } => (sertifika_pem, ca_pem, makine_id),
        ServerMsg::KayitRed { neden } => return Err(format!("sunucu kaydı reddetti: {neden}")),
        _ => return Err("beklenmeyen yanıt".into()),
    };
    // The CA we're told to trust must be the one we pinned.
    let ca_der = rustls_pemfile::certs(&mut ca.as_bytes()).next().ok_or("CA yok")?.map_err(|e| e.to_string())?;
    if tls::fingerprint(&ca_der) != join.f.to_ascii_lowercase() {
        return Err("sunucunun gönderdiği CA sabitlenen parmak iziyle eşleşmiyor".into());
    }

    std::fs::create_dir_all(config::DIR).map_err(|e| e.to_string())?;
    write_private("ajan.key", key.serialize_pem().as_bytes(), 0o600)?;
    write_private("ajan.crt", cert.as_bytes(), 0o644)?;
    write_private("ca.crt", ca.as_bytes(), 0o644)?;
    let saved = Saved { sunucu: join.s.clone(), makine_id: id.clone() };
    write_private("sunucu.json", &serde_json::to_vec_pretty(&saved).unwrap(), 0o644)?;
    println!("✓ '{name}' sunucuya kaydedildi (makine kimliği {id}).");
    println!("  Başlatmak için: sudo systemctl enable --now uzakyonetim-ajan");
    Ok(())
}

/// `--zorla` on a machine already enrolled with this same server: dial with
/// the current certificate, so the server renews this machine's record rather
/// than listing the computer twice. `None` (enroll as a new machine) if there
/// is no certificate, it is from another server, or the server refuses it.
async fn renewal(join: &JoinCode) -> Option<tokio_rustls::client::TlsStream<tokio::net::TcpStream>> {
    let read = |n| std::fs::read(config::path(n)).ok();
    let (ca, cert, key) = (read("ca.crt")?, read("ajan.crt")?, read("ajan.key")?);
    let ca_der = rustls_pemfile::certs(&mut &ca[..]).next()?.ok()?;
    if tls::fingerprint(&ca_der) != join.f.to_ascii_lowercase() {
        return None;
    }
    tls::connect_mtls(&join.s, &ca, &cert, &key).await.ok()
}

fn status() -> Result<(), String> {
    match std::fs::read(config::path("sunucu.json")) {
        Ok(b) => {
            let s: Saved = serde_json::from_slice(&b).map_err(|e| e.to_string())?;
            println!("Kayıtlı sunucu : {}\nMakine kimliği : {}", s.sunucu, s.makine_id);
        }
        Err(_) => println!("Bu makine bir yönetim sunucusuna kayıtlı değil."),
    }
    let p = config::policy();
    let yn = |b: bool| if b { "izinli" } else { "KAPALI" };
    println!(
        "Yerel politika : hesap açma {}, hesap silme {}, Bacak Onay {}, ekran izleme {}, giriş PIN'i {}, bilgisayar adı {}, ağ ayarı {}",
        yn(p.hesap_acma),
        yn(p.hesap_silme),
        yn(p.bacakonay),
        yn(p.ekran_izleme),
        yn(p.giris_pin),
        yn(p.bilgisayar_adi),
        yn(p.ag_ayari)
    );
    Ok(())
}

async fn run_forever() -> Result<(), String> {
    let saved: Saved = serde_json::from_slice(
        &std::fs::read(config::path("sunucu.json")).map_err(|_| "kayıtlı değil — önce `kaydol`")?,
    )
    .map_err(|e| e.to_string())?;
    let pending = Arc::new(ops::PendingTotp::new());
    if !config::policy().giris_pin {
        pin::remove_store();
    }
    let mut backoff = 5u64;
    let shutdown = async {
        let mut term = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()).unwrap();
        tokio::select! { _ = term.recv() => {}, _ = tokio::signal::ctrl_c() => {} }
    };
    tokio::pin!(shutdown);
    loop {
        let session = session(&saved.sunucu, pending.clone());
        tokio::select! {
            r = session => {
                screen::clear();
                match r {
                    Ok(()) => { log::info!("sunucu bağlantıyı kapattı"); backoff = 5; }
                    Err(e) => log::warn!("bağlantı: {e} — {backoff} sn sonra yeniden denenecek"),
                }
            }
            _ = &mut shutdown => {
                screen::clear();
                return Ok(());
            }
        }
        // Wait out the backoff, but a SIGTERM during it (shutdown, reboot)
        // must not hold the machine up for up to a minute.
        tokio::select! {
            _ = tokio::time::sleep(Duration::from_secs(backoff)) => {}
            _ = &mut shutdown => return Ok(()),
        }
        backoff = (backoff * 2).min(60);
    }
}

async fn session(addr: &str, pending: Arc<ops::PendingTotp>) -> Result<(), String> {
    let read = |n| std::fs::read(config::path(n)).map_err(|e| format!("{n}: {e}"));
    let conn = tls::connect_mtls(addr, &read("ca.crt")?, &read("ajan.crt")?, &read("ajan.key")?).await?;
    let (mut rd, mut wr) = tokio::io::split(conn);
    let policy = config::policy();

    // All outgoing frames go through one writer task.
    let (tx, mut rx) = mpsc::channel::<AgentMsg>(32);
    let writer = tokio::spawn(async move {
        while let Some(m) = rx.recv().await {
            if write_frame(&mut wr, &m).await.is_err() {
                break;
            }
        }
    });
    let kargu_info = tokio::task::spawn_blocking(kargu::info).await.ok().flatten();
    let hello = Hello {
        protokol: PROTOCOL_VERSION,
        makine_adi: std::fs::read_to_string("/etc/hostname").unwrap_or_default().trim().to_string(),
        isletim_sistemi: os_release(),
        ajan_surumu: env!("CARGO_PKG_VERSION").into(),
        politika: policy,
        kargu: kargu_info.clone(),
    };
    tx.send(AgentMsg::Merhaba(hello)).await.map_err(|e| e.to_string())?;
    log::info!("{addr} sunucusuna bağlanıldı");

    // Periodic screenshots, re-armed whenever the server changes the interval.
    let (interval_tx, mut interval_rx) = watch::channel(0u32);
    let shots_tx = tx.clone();
    let shooter = tokio::spawn(async move {
        loop {
            let secs = *interval_rx.borrow_and_update();
            let on = secs > 0 && policy.ekran_izleme;
            let was_shown = screen::badge_shown();
            screen::set_periodic(on);
            if on && !was_shown {
                // The first shot must already carry the badge.
                tokio::time::sleep(screen::BADGE_DELAY).await;
            }
            if !on {
                if interval_rx.changed().await.is_err() {
                    break;
                }
                continue;
            }
            match screen::capture().await {
                Ok(s) => {
                    if shots_tx.send(AgentMsg::Ekran(s)).await.is_err() {
                        break;
                    }
                }
                Err(e) => log::debug!("ekran alınamadı: {e}"),
            }
            tokio::select! {
                _ = tokio::time::sleep(Duration::from_secs(secs as u64)) => {}
                r = interval_rx.changed() => if r.is_err() { break },
            }
        }
    });

    // Kargu forwarding starts once the server says it understands it.
    let kargu_stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let mut kargu_started = false;
    // PIN günlüğü iletimi de; yerel politika kapalıysa hiç.
    let pin_stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let mut pin_started = false;

    let result = loop {
        let msg: Option<ServerMsg> = tokio::select! {
            r = read_frame(&mut rd) => match r {
                Ok(m) => m,
                Err(e) => break Err(e.to_string()),
            },
            _ = ag::reconnect_signal().notified() => {
                log::info!("ağ ayarı değişti; sunucuya yeniden bağlanılıyor");
                break Ok(());
            }
        };
        let Some(msg) = msg else { break Ok(()) };
        match msg {
            ServerMsg::Ayarlar { ekran_araligi_sn, kargu: kargu_ok, giris_pin, pin_imleci } => {
                if giris_pin && policy.giris_pin && !pin_started {
                    pin_started = true;
                    let (tx, stop) = (tx.clone(), pin_stop.clone());
                    let cursor = pin_imleci.unwrap_or(0);
                    std::thread::spawn(move || pin::forward(tx, stop, cursor));
                }
                if kargu_ok && !kargu_started {
                    kargu_started = true;
                    let (tx, stop, last) = (tx.clone(), kargu_stop.clone(), kargu_info.clone());
                    std::thread::spawn(move || kargu::forward(tx, stop, last));
                }
                // The server re-sends settings as a keepalive; only a real
                // change may re-arm the screenshot timer.
                let new = if ekran_araligi_sn == 0 { 0 } else { ekran_araligi_sn.clamp(10, 3600) };
                interval_tx.send_if_modified(|v| std::mem::replace(v, new) != new);
            }
            ServerMsg::Komut { id, komut } => {
                let pending = pending.clone();
                let tx = tx.clone();
                tokio::spawn(async move {
                    let sonuc = execute(komut, policy, &pending).await;
                    let _ = tx.send(AgentMsg::Yanit { id, sonuc }).await;
                });
            }
            _ => {}
        }
    };
    kargu_stop.store(true, std::sync::atomic::Ordering::Relaxed);
    pin_stop.store(true, std::sync::atomic::Ordering::Relaxed);
    shooter.abort();
    writer.abort();
    result
}

async fn execute(cmd: Command, policy: uzy_proto::Policy, pending: &ops::PendingTotp) -> Result<Payload, String> {
    let denied = |what: &str| Err(format!("bu makinenin yerel politikası {what} işlemine izin vermiyor"));
    match cmd {
        Command::KullanicilariListele => ops::list_users(),
        Command::HesapAc { kullanici, tam_ad, parola, ilk_giriste_degistir } => {
            let parola = zeroize::Zeroizing::new(parola);
            if !policy.hesap_acma {
                return denied("hesap açma");
            }
            ops::create_account(&kullanici, &tam_ad, &parola, ilk_giriste_degistir).await
        }
        Command::HesapSil { kullanici } if policy.hesap_silme => ops::delete_account(pending, &kullanici).await,
        Command::HesapSil { .. } => denied("hesap silme"),
        Command::BacakonayBaslat { kullanici } if policy.bacakonay => ops::totp_begin(pending, &kullanici),
        Command::BacakonayOnayla { kullanici, kod } if policy.bacakonay => ops::totp_confirm(pending, &kullanici, &kod),
        Command::BacakonayKaldir { kullanici } if policy.bacakonay => ops::totp_remove(&kullanici),
        Command::BacakonayBaslat { .. } | Command::BacakonayOnayla { .. } | Command::BacakonayKaldir { .. } => {
            denied("Bacak Onay")
        }
        Command::EkranAl if policy.ekran_izleme => {
            let shot = screen::capture_on_demand().await?;
            Ok(Payload::Ekran(shot))
        }
        Command::EkranAl => denied("ekran izleme"),
        // Kargu's own config (calisma_kipi, uzak_eylem) decides; see kargu.rs.
        Command::KarguSorgu { sorgu } => kargu::query(sorgu).await,
        Command::KarguEylem { eylem, hedef } => kargu::action(eylem, hedef).await,
        Command::PinEsitle { liste } if policy.giris_pin => {
            tokio::task::spawn_blocking(move || pin::apply(liste)).await.map_err(|e| e.to_string())?
        }
        Command::PinEsitle { .. } => denied("giriş PIN'i"),
        Command::BilgisayarAdi { ad } if policy.bilgisayar_adi => ops::set_hostname(&ad).await,
        Command::BilgisayarAdi { .. } => denied("bilgisayar adı değiştirme"),
        Command::AgBilgisi if policy.ag_ayari => ag::info().await,
        Command::AgAyarla { uuid, ipv4 } if policy.ag_ayari => ag::set(uuid, ipv4).await,
        Command::AgBilgisi | Command::AgAyarla { .. } => denied("ağ ayarı"),
    }
}

fn os_release() -> String {
    std::fs::read_to_string("/etc/os-release")
        .ok()
        .and_then(|s| s.lines().find_map(|l| l.strip_prefix("PRETTY_NAME=").map(|v| v.trim_matches('"').to_string())))
        .unwrap_or_else(|| "BacakOS".into())
}
