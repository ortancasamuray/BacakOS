// SPDX-License-Identifier: GPL-3.0-or-later
//! The fixed set of local operations the server may request.

use std::collections::HashMap;
use std::process::Stdio;
use std::sync::Mutex;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use bacakonay_core::store::{Enrollment, Store};
use bacakonay_core::{otp, uri, OtpParams};
use tokio::io::AsyncWriteExt;
use tokio::process::Command;
use uzy_proto::{valid_username, Payload, UserInfo};
use zeroize::Zeroizing;

/// Human accounts live in this uid range (Debian `adduser` defaults).
const UID_MIN: u32 = 1000;
const UID_MAX: u32 = 59999;
/// Supplementary groups for a new desktop user. Never `sudo`. `netdev` lets
/// the session read the wpa_supplicant socket (Wi-Fi list); it is only added
/// where it exists, since `useradd --groups` fails on an unknown group.
const DESKTOP_GROUPS: &[&str] = &["audio", "video", "plugdev", "netdev"];
const ADMIN_GROUPS: &[&str] = &["sudo", "wheel", "admin", "root"];
/// A pending Bacak Onay secret expires if the phone never confirms it.
const PENDING_TTL_SECS: u64 = 600;

/// Secrets of started-but-unconfirmed enrollments, in memory only.
pub struct PendingTotp {
    map: Mutex<HashMap<String, (Zeroizing<Vec<u8>>, Instant)>>,
}

impl PendingTotp {
    pub fn new() -> Self {
        PendingTotp { map: Mutex::new(HashMap::new()) }
    }
}

pub(crate) struct Passwd {
    name: String,
    uid: u32,
    gecos: String,
}

fn read_passwd() -> Vec<Passwd> {
    std::fs::read_to_string("/etc/passwd")
        .unwrap_or_default()
        .lines()
        .filter_map(|l| {
            let f: Vec<&str> = l.split(':').collect();
            (f.len() >= 7).then(|| Passwd {
                name: f[0].to_string(),
                uid: f[2].parse().unwrap_or(0),
                gecos: f[4].split(',').next().unwrap_or("").to_string(),
            })
        })
        .collect()
}

/// The [`DESKTOP_GROUPS`] that exist on this machine, comma-separated.
fn desktop_groups() -> String {
    let etc = std::fs::read_to_string("/etc/group").unwrap_or_default();
    let have: Vec<&str> = etc.lines().filter_map(|l| l.split(':').next()).collect();
    DESKTOP_GROUPS.iter().filter(|g| have.contains(g)).copied().collect::<Vec<_>>().join(",")
}

fn admin_members() -> Vec<String> {
    std::fs::read_to_string("/etc/group")
        .unwrap_or_default()
        .lines()
        .filter_map(|l| {
            let f: Vec<&str> = l.split(':').collect();
            (f.len() >= 4 && ADMIN_GROUPS.contains(&f[0])).then(|| f[3].to_string())
        })
        .flat_map(|m| m.split(',').map(str::to_string).collect::<Vec<_>>())
        .filter(|m| !m.is_empty())
        .collect()
}

/// Bacak Onay of an admin (sudo & co.) is theirs to manage at their own
/// desk: otherwise whoever controls the server could remove an admin's second
/// factor, or replace it with a secret it knows (it sees the enrollment QR
/// and can confirm the code itself). Same line as account deletion.
pub(crate) fn not_admin(user: &str) -> Result<(), String> {
    if admin_members().iter().any(|m| m == user) {
        return Err(format!(
            "{user} bu makinede yönetici; Bacak Onay kaydını panelden değil, kendi masaüstünden \
             (Kontrol Merkezi → Bacak Onay) yönetir"
        ));
    }
    Ok(())
}

pub(crate) fn human_user(name: &str) -> Result<Passwd, String> {
    if !valid_username(name) {
        return Err(format!("geçersiz kullanıcı adı: {name}"));
    }
    read_passwd()
        .into_iter()
        .find(|p| p.name == name && (UID_MIN..=UID_MAX).contains(&p.uid))
        .ok_or_else(|| format!("{name} bu makinede normal bir kullanıcı değil"))
}

pub fn list_users() -> Result<Payload, String> {
    let store = Store::system();
    let admins = admin_members();
    let liste = read_passwd()
        .into_iter()
        .filter(|p| (UID_MIN..=UID_MAX).contains(&p.uid))
        .map(|p| UserInfo {
            bacakonay: store.is_enrolled(&p.name).unwrap_or(false),
            yonetici: admins.contains(&p.name),
            tam_ad: p.gecos,
            uid: p.uid,
            kullanici: p.name,
        })
        .collect();
    Ok(Payload::Kullanicilar { liste })
}

async fn run(cmd: &str, args: &[&str], stdin: Option<&str>) -> Result<(), String> {
    let mut c = Command::new(cmd);
    c.args(args).stdout(Stdio::null()).stderr(Stdio::piped());
    if stdin.is_some() {
        c.stdin(Stdio::piped());
    }
    let mut child = c.spawn().map_err(|e| format!("{cmd} çalıştırılamadı: {e}"))?;
    if let (Some(input), Some(mut pipe)) = (stdin, child.stdin.take()) {
        pipe.write_all(input.as_bytes()).await.map_err(|e| e.to_string())?;
    }
    let out = child.wait_with_output().await.map_err(|e| e.to_string())?;
    if out.status.success() {
        Ok(())
    } else {
        Err(format!("{cmd}: {}", String::from_utf8_lossy(&out.stderr).trim()))
    }
}

/// First Turan release whose greeter changes an expired password at login
/// (`pam_chauthtok`). Older ones refuse the login, which would lock out an
/// account created with "change at first login".
const DM_PASSWORD_CHANGE: &str = "0.1.0-8";

/// Whether this machine's login screen can make a user change an expired
/// password (`bacak-display-manager` >= [`DM_PASSWORD_CHANGE`]).
async fn greeter_changes_expired_passwords() -> bool {
    let Ok(out) = Command::new("dpkg-query").args(["-W", "-f=${Version}", "bacak-display-manager"]).output().await else {
        return false;
    };
    let version = String::from_utf8_lossy(&out.stdout).trim().to_string();
    if !out.status.success() || version.is_empty() {
        return false;
    }
    run("dpkg", &["--compare-versions", &version, "ge", DM_PASSWORD_CHANGE], None).await.is_ok()
}

pub async fn create_account(user: &str, full_name: &str, password: &str, change_at_login: bool) -> Result<Payload, String> {
    if !valid_username(user) {
        return Err(format!("geçersiz kullanıcı adı: {user}"));
    }
    if read_passwd().iter().any(|p| p.name == user) {
        return Err(format!("{user} zaten var"));
    }
    if password.chars().count() < 8 {
        return Err("parola en az 8 karakter olmalı".into());
    }
    // chpasswd reads one `user:password` record per line: a line break in
    // the password would let the server set any other account's password
    // (root, admins). No control character is a legitimate password byte.
    if password.chars().any(char::is_control) {
        return Err("parola kontrol karakteri (satır sonu vb.) içeremez".into());
    }
    if change_at_login && !greeter_changes_expired_passwords().await {
        return Err(format!(
            "bu makinenin giriş ekranı ilk girişte parola değiştirmeyi desteklemiyor \
             (bacak-display-manager {DM_PASSWORD_CHANGE} gerekli); makineyi güncelleyin \
             ya da \"ilk girişte parolasını değiştirsin\" seçeneğini kaldırın"
        ));
    }
    // GECOS: no ':' or ',' (field separators) and no control characters.
    let gecos: String = full_name.chars().filter(|c| !matches!(c, ':' | ',') && !c.is_control()).take(64).collect();
    let groups = desktop_groups();
    run(
        "useradd",
        &["--create-home", "--shell", "/bin/bash", "--groups", &groups, "--comment", &gecos, "--", user],
        None,
    )
    .await?;
    // Password via stdin, never argv (argv is world-readable in /proc).
    let line = Zeroizing::new(format!("{user}:{password}\n"));
    if let Err(e) = run("chpasswd", &[], Some(&line)).await {
        // Don't leave a passwordless account behind.
        let _ = run("userdel", &["--remove", "--", user], None).await;
        return Err(e);
    }
    // Last change "day 0": PAM asks for a new password at the first login.
    if change_at_login {
        if let Err(e) = run("chage", &["--lastday", "0", "--", user], None).await {
            // The admin asked for it; an account whose password they keep
            // knowing is not what they get silently.
            let _ = run("userdel", &["--remove", "--", user], None).await;
            return Err(e);
        }
    }
    log::info!("hesap açıldı: {user}");
    Ok(Payload::Tamam)
}

/// Never touches admins (sudo & co.) or system accounts. `userdel` itself
/// refuses while the user still has running processes (logged in).
pub async fn delete_account(pending: &PendingTotp, user: &str) -> Result<Payload, String> {
    human_user(user)?;
    if admin_members().iter().any(|m| m == user) {
        return Err(format!("{user} bu makinede yönetici; panelden silinemez"));
    }
    run("userdel", &["--remove", "--", user], None).await?;
    pending.map.lock().unwrap().remove(user);
    if let Err(e) = Store::system().remove(user) {
        log::warn!("{user} silindi ama Bacak Onay kaydı kaldırılamadı: {e}");
    }
    log::info!("hesap silindi: {user}");
    Ok(Payload::Tamam)
}

/// Bilgisayarın adını değiştirir (systemd-hostnamed) ve `/etc/hosts`'taki
/// `127.0.1.1` satırını yeni ada çevirir (yoksa ekler), ki `sudo` gibi
/// araçlar adı çözebilsin.
pub async fn set_hostname(new: &str) -> Result<Payload, String> {
    if !uzy_proto::valid_hostname(new) {
        return Err("geçersiz bilgisayar adı".into());
    }
    let old = hostname();
    run("hostnamectl", &["set-hostname", "--", new], None).await?;
    let hosts = std::fs::read_to_string("/etc/hosts").unwrap_or_default();
    let updated = hosts_with(&hosts, &old, new);
    if updated != hosts {
        if let Err(e) = write_hosts(&updated) {
            log::warn!("/etc/hosts güncellenemedi: {e}");
        }
    }
    log::info!("bilgisayar adı değişti: {old} → {new}");
    Ok(Payload::Tamam)
}

fn hosts_with(hosts: &str, old: &str, new: &str) -> String {
    let mut found = false;
    let mut out: Vec<String> = hosts
        .lines()
        .map(|l| {
            let mut f = l.split_whitespace();
            if f.next() != Some("127.0.1.1") {
                return l.to_string();
            }
            found = true;
            let names: Vec<&str> = f.take_while(|w| !w.starts_with('#')).collect();
            let mut keep: Vec<String> = vec![new.to_string()];
            for n in names {
                // Eski ad ve onun alan adlı biçimi (eski.yerel) çıkar.
                let base = n.split('.').next().unwrap_or(n);
                if !base.eq_ignore_ascii_case(old) && !n.eq_ignore_ascii_case(new) {
                    keep.push(n.to_string());
                }
            }
            format!("127.0.1.1\t{}", keep.join(" "))
        })
        .collect();
    if !found {
        out.push(format!("127.0.1.1\t{new}"));
    }
    let mut s = out.join("\n");
    s.push('\n');
    s
}

fn write_hosts(body: &str) -> std::io::Result<()> {
    use std::io::Write;
    use std::os::unix::fs::OpenOptionsExt;
    let tmp = "/etc/.hosts.uzakyonetim.tmp";
    let r = (|| {
        let mut f = std::fs::OpenOptions::new().write(true).create(true).truncate(true).mode(0o644).open(tmp)?;
        f.write_all(body.as_bytes())?;
        f.sync_all()?;
        std::fs::rename(tmp, "/etc/hosts")
    })();
    if r.is_err() {
        let _ = std::fs::remove_file(tmp);
    }
    r
}

fn hostname() -> String {
    std::fs::read_to_string("/etc/hostname").map(|s| s.trim().to_string()).unwrap_or_else(|_| "bacakos".into())
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

pub fn totp_begin(pending: &PendingTotp, user: &str) -> Result<Payload, String> {
    human_user(user)?;
    not_admin(user)?;
    let params = OtpParams::default();
    let secret = Zeroizing::new(otp::generate_secret(params.algorithm.recommended_secret_len()).map_err(|e| e.to_string())?);
    let link = uri::totp_uri(user, &hostname(), &secret, &params);
    let mut map = pending.map.lock().unwrap();
    map.retain(|_, (_, t)| t.elapsed().as_secs() < PENDING_TTL_SECS);
    map.insert(user.to_string(), (secret, Instant::now()));
    Ok(Payload::OtpUri { uri: link })
}

/// Only a code from the phone activates 2FA, so a bad scan can't lock the user out.
pub fn totp_confirm(pending: &PendingTotp, user: &str, code: &str) -> Result<Payload, String> {
    human_user(user)?;
    not_admin(user)?;
    let mut map = pending.map.lock().unwrap();
    let Some((secret, started)) = map.get(user) else {
        return Err("bekleyen kayıt yok — QR'ı yeniden oluşturun".into());
    };
    if started.elapsed().as_secs() >= PENDING_TTL_SECS {
        map.remove(user);
        return Err("kayıt süresi doldu — QR'ı yeniden oluşturun".into());
    }
    let params = OtpParams::default();
    if otp::verify_totp(secret, &params, code, now(), 1, None).is_none() {
        return Err("kod tutmadı — telefonun saatini kontrol edip yeni kodu deneyin".into());
    }
    let e = Enrollment { secret: secret.clone(), params, last_step: None };
    Store::system().save(user, &e).map_err(|e| e.to_string())?;
    map.remove(user);
    log::info!("Bacak Onay etkinleştirildi: {user}");
    Ok(Payload::Tamam)
}

pub fn totp_remove(user: &str) -> Result<Payload, String> {
    human_user(user)?;
    not_admin(user)?;
    Store::system().remove(user).map_err(|e| e.to_string())?;
    log::info!("Bacak Onay kaldırıldı: {user}");
    Ok(Payload::Tamam)
}

#[cfg(test)]
mod tests {

    #[test]
    fn hosts_dosyasi_yeni_ada_gecer() {
        let h = "127.0.0.1\tlocalhost\n127.0.1.1\teski eski.okul diger\n::1 localhost ip6-localhost\n";
        assert_eq!(
            hosts_with(h, "eski", "yeni"),
            "127.0.0.1\tlocalhost\n127.0.1.1\tyeni diger\n::1 localhost ip6-localhost\n"
        );
        assert_eq!(hosts_with("127.0.0.1 localhost\n", "eski", "yeni"), "127.0.0.1 localhost\n127.0.1.1\tyeni\n");
    }

    use super::*;

    /// A line break in the password must be refused before any command
    /// runs: chpasswd would apply the extra `user:password` line too.
    #[test]
    fn password_with_control_characters_is_refused() {
        let rt = tokio::runtime::Builder::new_current_thread().build().unwrap();
        for bad in ["Passw0rd!\nroot:pwned", "Passw0rd!\rroot:x", "Passw0rd\0xyz"] {
            let r = rt.block_on(create_account("zzdenetimyok", "Deneme", bad, false));
            let e = r.expect_err("control character accepted");
            assert!(e.contains("kontrol karakteri"), "{e}");
        }
    }
}
