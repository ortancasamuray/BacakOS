//! System-control shims for the Control Center tiles.
//!
//! Every function is *best-effort*: it shells out to a standard CLI
//! (`nmcli`, `wpctl`, `systemctl`) and silently swallows
//! a missing tool or a non-zero exit. A desktop without NetworkManager
//! or PipeWire still runs — the matching tile just reflects no change
//! rather than crashing the compositor.
//!
//! Queries (`*_enabled`, `volume`, `wifi_ssid`, `datetime`) block on the
//! child process, so callers run them **once when the panel opens**, not
//! per frame. Mutations fire-and-forget.
//!
//! Pure Rust + the host's own utilities — no D-Bus crate, no web layer.

#![cfg(feature = "runtime")]

use crate::dil::{tr, trf};
use std::io::Read;
use std::process::{Command, Stdio};

// Absolute paths for tools that live in /usr/sbin — the compositor's PATH
// (/usr/local/bin:/usr/bin:/bin) does not include /usr/sbin.
const IP:             &str = "/usr/sbin/ip";
const WPA_CLI:        &str = "/usr/sbin/wpa_cli";
const WPA_SUPPLICANT: &str = "/usr/sbin/wpa_supplicant";
const NMCLI:          &str = "/usr/bin/nmcli";

// IMPORTANT: the compositor installs `SIGCHLD = SIG_IGN` (see `launcher.rs`),
// so the kernel auto-reaps children and any `wait()` on them fails with
// `ECHILD`. That means `Command::status()`/`output()` — which `wait()`
// internally — return an *error* even though the command ran fine, silently
// losing all output. So we never rely on the exit status here: mutations
// fire-and-forget, and reads drain the child's stdout to EOF (which already
// proves the child finished) instead of waiting on it.

/// A child for `cmd` in the UTF-8 C locale. The compositor runs without LANG,
/// and then nmcli prints non-ASCII (a Turkish connection name, an SSID) as
/// `?` — garbled on screen, and no longer the name of the profile to change.
/// C keeps the output English for the parsers here.
fn command(cmd: &str) -> Command {
    let mut c = Command::new(cmd);
    c.env("LC_ALL", "C.UTF-8");
    c
}

/// Run a command fire-and-forget. The child still execs and takes effect; we
/// can't read its exit status under `SIG_IGN`, so the bool only reports whether
/// the spawn itself succeeded. Stdout/stderr discarded. Never panics.
fn run_ok(cmd: &str, args: &[&str]) -> bool {
    command(cmd)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .is_ok()
}

/// Run a command fire-and-forget like [`run_ok`], but on a background thread
/// drain its stderr to EOF (same "don't `wait()`" trick as [`capture`]) and
/// log it if non-empty. Use this instead of `run_ok` where a silent failure
/// would look, from the UI, indistinguishable from the button not
/// registering the click at all — e.g. `systemctl poweroff` refused by
/// polkit ("Interactive authentication required") previously left the
/// "Kapat" tile looking unresponsive with nothing in the logs to explain why.
fn run_logged(cmd: &'static str, args: &[&str]) -> bool {
    let args_owned: Vec<String> = args.iter().map(|s| s.to_string()).collect();
    match command(cmd)
        .args(&args_owned)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
    {
        Ok(mut child) => {
            if let Some(mut stderr) = child.stderr.take() {
                std::thread::spawn(move || {
                    let mut s = String::new();
                    let _ = stderr.read_to_string(&mut s);
                    let s = s.trim();
                    if !s.is_empty() {
                        tracing::warn!(cmd, args = ?args_owned, stderr = %s, "command reported an error");
                    }
                });
            }
            true
        }
        Err(e) => {
            tracing::warn!(cmd, args = ?args_owned, error = %e, "failed to spawn command");
            false
        }
    }
}

/// Run a command and capture its trimmed stdout, or `None` if it couldn't be
/// spawned. Reads stdout to EOF (blocks until the child exits) rather than
/// `wait()`-ing, so it works despite the global `SIGCHLD = SIG_IGN`.
fn capture(cmd: &str, args: &[&str]) -> Option<String> {
    let mut child = command(cmd)
        .args(args)
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .stdout(Stdio::piped())
        .spawn()
        .ok()?;
    let mut s = String::new();
    child.stdout.take()?.read_to_string(&mut s).ok()?;
    Some(s.trim().to_string())
}

/// Like [`capture`], but also returns the trimmed stderr (read on a helper
/// thread so neither pipe can fill up and stall the child).
fn capture_both(cmd: &str, args: &[&str]) -> Option<(String, String)> {
    let mut child = command(cmd)
        .args(args)
        .stdin(Stdio::null())
        .stderr(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .ok()?;
    let mut stderr = child.stderr.take()?;
    let err = std::thread::spawn(move || {
        let mut e = String::new();
        let _ = stderr.read_to_string(&mut e);
        e
    });
    let mut out = String::new();
    child.stdout.take()?.read_to_string(&mut out).ok()?;
    let e = err.join().unwrap_or_default();
    Some((out.trim().to_string(), e.trim().to_string()))
}

// ----- Wi-Fi (wpa_supplicant / sysfs) ----------------------------------
//
// nmcli is not required. Status is read from sysfs; scanning and connecting
// go through wpa_cli when the control socket exists at /run/wpa_supplicant/<dev>.

const WPA_CTRL: &str = "/run/wpa_supplicant";

/// NetworkManager manages `dev` (the BacakOS default). Then connect / radio go
/// through nmcli: NM owns that wpa_supplicant, so a network added behind its
/// back got no DHCP (and WPA3-only networks never associated).
fn nm_manages(dev: &str) -> bool {
    capture(NMCLI, &["-t", "-g", "GENERAL.NM-MANAGED", "device", "show", dev])
        .is_some_and(|s| s == "yes")
}

/// NetworkManager reports `dev` fully connected (`GENERAL.STATE` 100).
fn nm_connected(dev: &str) -> bool {
    capture(NMCLI, &["-t", "-g", "GENERAL.STATE", "device", "show", dev])
        .is_some_and(|s| s.starts_with("100"))
}

/// Connect through NetworkManager. nmcli's exit status is unreadable under
/// `SIGCHLD = SIG_IGN`, so success is the device state once nmcli returns.
fn nm_wifi_connect(dev: &str, ssid: &str, password: Option<&str>) -> (bool, String) {
    let mut args = vec!["--wait", "30", "device", "wifi", "connect", ssid];
    if let Some(pw) = password.filter(|p| !p.is_empty()) {
        args.extend_from_slice(&["password", pw]);
    }
    args.extend_from_slice(&["ifname", dev]);
    let Some((_, err)) = capture_both(NMCLI, &args) else {
        return (false, trf("{} çalıştırılamadı", &[&"nmcli"]).to_string());
    };
    if nm_connected(dev) && wifi_ssid().as_deref() == Some(ssid) {
        return (true, trf("Bağlandı: {}", &[&ssid]));
    }
    tracing::warn!(ssid, stderr = %err, "nmcli wifi connect failed");
    // "Secrets were required" / psk errors: the password was wrong.
    if err.contains("ecrets") || err.contains("psk") {
        return (false, tr("Parola yanlış").to_string());
    }
    let line = err.lines().next().unwrap_or("").trim();
    let line = line
        .strip_prefix("Error:")
        .or_else(|| line.strip_prefix("Hata:"))
        .unwrap_or(line)
        .trim();
    if line.is_empty() {
        (false, tr("Bağlanılamadı").to_string())
    } else {
        (false, trf("Bağlanılamadı: {}", &[&line]))
    }
}

/// Find the first wireless device from sysfs (has a `wireless/` subdirectory).
fn wifi_device_sysfs() -> Option<String> {
    let entries = std::fs::read_dir("/sys/class/net").ok()?;
    for entry in entries.flatten() {
        let dev = entry.file_name().to_string_lossy().to_string();
        if std::path::Path::new(&format!("/sys/class/net/{dev}/wireless")).exists() {
            return Some(dev);
        }
    }
    None
}

/// True when the Wi-Fi interface has IFF_UP set.
pub fn wifi_enabled() -> bool {
    if let Some(dev) = wifi_device_sysfs() {
        let path = format!("/sys/class/net/{dev}/flags");
        if let Ok(s) = std::fs::read_to_string(&path) {
            if let Ok(f) = u64::from_str_radix(s.trim().trim_start_matches("0x"), 16) {
                return f & 0x1 != 0; // IFF_UP
            }
        }
    }
    false
}

/// Bring the Wi-Fi radio up (ip link + wpa_supplicant) or down.
pub fn set_wifi(on: bool) {
    let Some(dev) = wifi_device_sysfs() else { return };
    if nm_manages(&dev) {
        run_logged(NMCLI, &["radio", "wifi", if on { "on" } else { "off" }]);
        return;
    }
    if on {
        run_ok(IP, &["link", "set", &dev, "up"]);
        // Start wpa_supplicant daemon for this interface if not already running.
        let socket = format!("{WPA_CTRL}/{dev}");
        if !std::path::Path::new(&socket).exists() {
            let conf = "/tmp/bacak-wpa.conf";
            if !std::path::Path::new(conf).exists() {
                let _ = std::fs::write(
                    conf,
                    "ctrl_interface=/run/wpa_supplicant\nctrl_interface_group=0\nupdate_config=1\n",
                );
            }
            run_ok(
                WPA_SUPPLICANT,
                &["-B", "-i", &dev, "-c", conf, "-P", &format!("/tmp/wpa_{dev}.pid")],
            );
        }
    } else {
        // Kill the wpa_supplicant instance we started for this interface.
        let pid_file = format!("/tmp/wpa_{dev}.pid");
        if let Ok(s) = std::fs::read_to_string(&pid_file) {
            if let Ok(pid) = s.trim().parse::<u32>() {
                run_ok("kill", &[&pid.to_string()]);
            }
        }
        run_ok(IP, &["link", "set", &dev, "down"]);
    }
}

/// True when the wpa_supplicant control socket for the Wi-Fi device exists.
fn wpa_socket_exists(dev: &str) -> bool {
    std::path::Path::new(&format!("{WPA_CTRL}/{dev}")).exists()
}

/// Run a wpa_cli command and capture its output. Returns None when the socket
/// is unavailable (wpa_supplicant not managing the interface yet).
fn wpa_cli(dev: &str, args: &[&str]) -> Option<String> {
    if !wpa_socket_exists(dev) {
        return None;
    }
    let mut full: Vec<&str> = vec!["-i", dev, "-p", WPA_CTRL];
    full.extend_from_slice(args);
    capture(WPA_CLI, &full)
}

/// SSID of the currently-associated Wi-Fi network, if any.
pub fn wifi_ssid() -> Option<String> {
    let dev = wifi_device_sysfs()?;
    if nm_manages(&dev) {
        return nm_wifi_list(&dev, false).into_iter().find(|n| n.active).map(|n| n.ssid);
    }
    let out = wpa_cli(&dev, &["status"])?;
    for line in out.lines() {
        if let Some(v) = line.strip_prefix("ssid=") {
            let s = v.trim();
            if !s.is_empty() {
                return Some(s.to_string());
            }
        }
    }
    None
}

/// One scanned Wi-Fi network.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WifiNet {
    pub ssid: String,
    /// Signal strength 0–100.
    pub signal: u8,
    /// `true` if the network is encrypted (needs a password the first time).
    pub secured: bool,
    /// `true` if this is the currently-connected network.
    pub active: bool,
}

/// Parse `wpa_cli scan_results` output (tab-separated, first line is header).
/// Format: BSSID\tFREQ\tSIGNAL(dBm)\tFLAGS\tSSID
fn parse_wpa_scan(out: &str, active_ssid: Option<&str>) -> Vec<WifiNet> {
    let mut seen = std::collections::HashSet::new();
    let mut nets = Vec::new();
    for line in out.lines() {
        if line.starts_with("bssid") { continue; } // header
        let parts: Vec<&str> = line.splitn(5, '\t').collect();
        if parts.len() < 5 { continue; }
        let signal_dbm: i32 = parts[2].trim().parse().unwrap_or(-100);
        // Convert dBm to 0–100 quality: 2*(dBm+100) clamped.
        let signal = ((2 * (signal_dbm + 100)).clamp(0, 100)) as u8;
        let flags = parts[3].trim();
        let secured = flags.contains("WPA") || flags.contains("WEP");
        let ssid = parts[4].trim().to_string();
        if ssid.is_empty() || !seen.insert(ssid.clone()) { continue; }
        let active = active_ssid.map(|a| a == ssid).unwrap_or(false);
        nets.push(WifiNet { ssid, signal, secured, active });
    }
    nets.sort_by(|a, b| b.active.cmp(&a.active).then(b.signal.cmp(&a.signal)));
    nets
}

/// Split one line of nmcli terse (`-t`) output on unescaped `:`; nmcli writes
/// a `:` or `\` inside a value as `\:` / `\\`.
fn nm_terse_fields(line: &str) -> Vec<String> {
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

/// Parse `nmcli -t -f ACTIVE,SIGNAL,SECURITY,SSID device wifi list`. NM lists
/// every BSSID; one row per SSID is kept, with the strongest signal.
fn parse_nm_scan(out: &str) -> Vec<WifiNet> {
    let mut nets: Vec<WifiNet> = Vec::new();
    for line in out.lines() {
        let f = nm_terse_fields(line);
        if f.len() < 4 { continue; }
        let ssid = f[3..].join(":");
        if ssid.is_empty() { continue; }
        let active = f[0] == "yes";
        let signal = f[1].trim().parse::<u8>().unwrap_or(0).min(100);
        let sec = f[2].trim();
        let secured = !sec.is_empty() && sec != "--";
        match nets.iter_mut().find(|n| n.ssid == ssid) {
            Some(n) => {
                n.signal = n.signal.max(signal);
                n.active |= active;
                n.secured |= secured;
            }
            None => nets.push(WifiNet { ssid, signal, secured, active }),
        }
    }
    nets.sort_by(|a, b| b.active.cmp(&a.active).then(b.signal.cmp(&a.signal)));
    nets
}

/// NetworkManager's scan list for `dev`. Unlike the wpa_supplicant socket
/// (readable only by the `netdev` group) this works for every session user.
fn nm_wifi_list(dev: &str, rescan: bool) -> Vec<WifiNet> {
    let rescan = if rescan { "auto" } else { "no" };
    capture(
        NMCLI,
        &["-t", "-f", "ACTIVE,SIGNAL,SECURITY,SSID", "device", "wifi", "list",
          "ifname", dev, "--rescan", rescan],
    )
    .map(|out| parse_nm_scan(&out))
    .unwrap_or_default()
}

/// The cached scan list, instantly (NetworkManager when it manages the
/// device, else wpa_supplicant).
pub fn wifi_scan_cached() -> Vec<WifiNet> {
    let Some(dev) = wifi_device_sysfs() else { return Vec::new() };
    if nm_manages(&dev) {
        return nm_wifi_list(&dev, false);
    }
    let active = wifi_ssid();
    wpa_cli(&dev, &["scan_results"])
        .map(|out| parse_wpa_scan(&out, active.as_deref()))
        .unwrap_or_default()
}

/// Ask wpa_supplicant to start a background scan. Best-effort.
pub fn wifi_rescan_trigger() {
    if let Some(dev) = wifi_device_sysfs() {
        if nm_manages(&dev) {
            run_ok(NMCLI, &["device", "wifi", "rescan", "ifname", &dev]);
        } else {
            let _ = wpa_cli(&dev, &["scan"]);
        }
    }
}

/// Connect to a Wi-Fi network (NetworkManager when it manages the device,
/// else wpa_cli). Blocking — run on a background thread.
pub fn wifi_connect(ssid: &str, password: Option<&str>) -> (bool, String) {
    let Some(dev) = wifi_device_sysfs() else {
        return (false, tr("Wi-Fi arayüzü bulunamadı").to_string());
    };
    if nm_manages(&dev) {
        return nm_wifi_connect(&dev, ssid, password);
    }
    if !wpa_socket_exists(&dev) {
        return (false, tr("wpa_supplicant bağlantı soketi yok — Wi-Fi etkinleştirin").to_string());
    }

    // Add a new network slot and get its ID.
    let id_out = match wpa_cli(&dev, &["add_network"]) {
        Some(s) => s,
        None => return (false, trf("{} çalıştırılamadı", &[&"wpa_cli"]).to_string()),
    };
    let net_id = id_out.trim();
    if net_id.parse::<u32>().is_err() {
        return (false, trf("Ağ eklenemedi: {}", &[&net_id]));
    }

    // SSID must be double-quoted in wpa_cli set_network.
    let ssid_arg = format!("\"{}\"", ssid.replace('"', "\\\""));
    let _ = wpa_cli(&dev, &["set_network", net_id, "ssid", &ssid_arg]);

    if let Some(pw) = password.filter(|p| !p.is_empty()) {
        let psk_arg = format!("\"{}\"", pw.replace('"', "\\\""));
        let _ = wpa_cli(&dev, &["set_network", net_id, "psk", &psk_arg]);
    } else {
        let _ = wpa_cli(&dev, &["set_network", net_id, "key_mgmt", "NONE"]);
    }

    let _ = wpa_cli(&dev, &["select_network", net_id]);
    let _ = wpa_cli(&dev, &["save_config"]);

    // Poll for COMPLETED state (up to ~10 s).
    for _ in 0..20 {
        std::thread::sleep(std::time::Duration::from_millis(500));
        if let Some(out) = wpa_cli(&dev, &["status"]) {
            if out.contains("wpa_state=COMPLETED") {
                // Request DHCP for the new connection.
                run_ok("dhcpcd", &["-n", &dev]);
                return (true, trf("Bağlandı: {}", &[&ssid]));
            }
        }
    }

    // Clean up the failed network slot.
    let _ = wpa_cli(&dev, &["remove_network", net_id]);
    (false, tr("Bağlanılamadı").to_string())
}

// ----- Wi-Fi connection details (the active network) -------------------

/// Details of a network connection, for the per-network settings screen.
#[derive(Debug, Clone, Default)]
pub struct WifiDetails {
    /// NetworkManager connection name (used for `connection modify`). Empty when
    /// the device is unmanaged (e.g. an ifupdown/static Ethernet).
    pub conn: String,
    pub autoconnect: bool,
    /// `true` = DHCP (ipv4.method auto), `false` = manual/static.
    pub dhcp: bool,
    pub mac: String,
    pub ipv4: String,
    pub ipv6: String,
    pub gateway: String,
    pub dns: String,
    /// Link is up / carrying (GENERAL.STATE ≥ 100). Drives the Ethernet on/off.
    pub connected: bool,
    /// NetworkManager is managing the device (`GENERAL.NM-MANAGED`).
    pub managed: bool,
    /// The device name (e.g. "enp3s0") — needed for link up/down.
    pub device: String,
}

/// Find the first physical ethernet device from sysfs (no nmcli needed).
/// Criteria: ARPHRD_ETHER (type=1), no `wireless/` subdir, has `device` symlink.
fn eth_device_sysfs() -> Option<String> {
    let entries = std::fs::read_dir("/sys/class/net").ok()?;
    for entry in entries.flatten() {
        let dev = entry.file_name().to_string_lossy().to_string();
        if dev == "lo" {
            continue;
        }
        let base = format!("/sys/class/net/{dev}");
        let Ok(t) = std::fs::read_to_string(format!("{base}/type")) else { continue };
        if t.trim() != "1" {
            continue;
        }
        if std::path::Path::new(&format!("{base}/wireless")).exists() {
            continue;
        }
        if !std::path::Path::new(&format!("{base}/device")).exists() {
            continue;
        }
        return Some(dev);
    }
    None
}

/// True when the first physical ethernet device has an active link.
/// Reads /sys/class/net/<dev>/operstate — works without nmcli.
pub fn ethernet_link_up() -> bool {
    if let Some(dev) = eth_device_sysfs() {
        let path = format!("/sys/class/net/{dev}/operstate");
        if let Ok(state) = std::fs::read_to_string(&path) {
            return matches!(state.trim(), "up" | "unknown");
        }
    }
    false
}

/// Bring the Ethernet link up or down (nmcli, else `ip link set`).
pub fn ethernet_set_link(on: bool) {
    if let Some(dev) = eth_device_sysfs() {
        // Through NetworkManager when it manages the card: `ip link` needs root
        // (refused from the session), nmcli is allowed for the local session.
        if nm_manages(&dev) {
            let _ = capture_both(NMCLI, &["--wait", "30", "device", if on { "connect" } else { "disconnect" }, &dev]);
            return;
        }
        run_ok(IP, &["link", "set", &dev, if on { "up" } else { "down" }]);
    }
}

/// Details of the active Wi-Fi connection via wpa_cli + sysfs.
pub fn wifi_details() -> Option<WifiDetails> {
    let dev = wifi_device_sysfs()?;
    let mac = std::fs::read_to_string(format!("/sys/class/net/{dev}/address"))
        .map(|s| s.trim().to_uppercase())
        .unwrap_or_default();

    let out = wpa_cli(&dev, &["status"])?;
    let mut ssid = String::new();
    let mut connected = false;
    for line in out.lines() {
        if let Some(v) = line.strip_prefix("ssid=") { ssid = v.trim().to_string(); }
        if line.trim() == "wpa_state=COMPLETED" { connected = true; }
    }

    let mut ipv4 = String::new();
    let mut ipv6 = String::new();
    if let Some(a) = capture(IP, &["addr", "show", &dev]) {
        for line in a.lines() {
            let t = line.trim();
            if t.starts_with("inet ") && ipv4.is_empty() {
                if let Some(addr) = t.split_whitespace().nth(1) { ipv4 = addr.to_string(); }
            } else if t.starts_with("inet6 ") && ipv6.is_empty() {
                if let Some(addr) = t.split_whitespace().nth(1) { ipv6 = addr.to_string(); }
            }
        }
    }

    let mut gateway = String::new();
    if let Some(r) = capture(IP, &["route", "show", "default", "dev", &dev]) {
        for line in r.lines() {
            let mut p = line.split_whitespace();
            if p.next() == Some("default") && p.next() == Some("via") {
                if let Some(gw) = p.next() { gateway = gw.to_string(); }
            }
        }
    }

    let p = nm_device_profile(&dev);
    let conn = if p.conn.is_empty() { ssid } else { p.conn };
    let NmProfile { autoconnect, dhcp, dns, .. } = p;

    Some(WifiDetails {
        device: dev,
        mac,
        conn,
        autoconnect,
        dhcp,
        ipv4,
        ipv6,
        gateway,
        dns,
        connected,
        managed: true,
    })
}

/// What NetworkManager will do with `dev`: its active profile's name and
/// settings, so the details screen's switches show (and change) the real
/// thing. Defaults (no profile, DHCP, autoconnect) when NM doesn't manage it.
struct NmProfile {
    managed: bool,
    conn: String,
    autoconnect: bool,
    dhcp: bool,
    dns: String,
}

fn nm_device_profile(dev: &str) -> NmProfile {
    let mut p = NmProfile { managed: false, conn: String::new(), autoconnect: true, dhcp: true, dns: String::new() };
    if !nm_manages(dev) {
        return p;
    }
    p.managed = true;
    if let Some(name) = capture(NMCLI, &["-t", "-g", "GENERAL.CONNECTION", "device", "show", dev])
        .filter(|n| !n.is_empty())
    {
        if let Some(out) = capture(
            NMCLI,
            &["-t", "-g", "connection.autoconnect,ipv4.method", "connection", "show", &name],
        ) {
            let mut l = out.lines();
            p.autoconnect = l.next() != Some("no");
            p.dhcp = l.next() != Some("manual");
        }
        p.conn = name;
    }
    p.dns = capture(NMCLI, &["-t", "-g", "IP4.DNS", "device", "show", dev])
        .and_then(|s| s.split('|').next().map(|d| d.trim().to_string()))
        .unwrap_or_default();
    p
}

/// Details of the ethernet interface using sysfs + `ip addr show`.
/// Works without NetworkManager.
pub fn ethernet_details() -> Option<WifiDetails> {
    let dev = eth_device_sysfs()?;
    let base = format!("/sys/class/net/{dev}");

    let mac = std::fs::read_to_string(format!("{base}/address"))
        .map(|s| s.trim().to_uppercase())
        .unwrap_or_default();
    if mac.is_empty() {
        return None;
    }

    let connected = std::fs::read_to_string(format!("{base}/operstate"))
        .map(|s| matches!(s.trim(), "up" | "unknown"))
        .unwrap_or(false);

    let mut ipv4 = String::new();
    let mut ipv6 = String::new();
    if let Some(out) = capture(IP, &["addr", "show", &dev]) {
        for line in out.lines() {
            let line = line.trim();
            if line.starts_with("inet ") && ipv4.is_empty() {
                if let Some(addr) = line.split_whitespace().nth(1) {
                    ipv4 = addr.to_string();
                }
            } else if line.starts_with("inet6 ") && ipv6.is_empty() {
                if let Some(addr) = line.split_whitespace().nth(1) {
                    ipv6 = addr.to_string();
                }
            }
        }
    }

    let mut gateway = String::new();
    if let Some(out) = capture(IP, &["route", "show", "default", "dev", &dev]) {
        for line in out.lines() {
            let mut parts = line.split_whitespace();
            if parts.next() == Some("default") && parts.next() == Some("via") {
                if let Some(gw) = parts.next() {
                    gateway = gw.to_string();
                }
            }
        }
    }

    // NetworkManager's profile when it manages the card (DHCP/static can be
    // switched then); otherwise the system resolver for the DNS line.
    let p = nm_device_profile(&dev);
    let mut dns = p.dns;
    if dns.is_empty() {
        if let Ok(resolv) = std::fs::read_to_string("/etc/resolv.conf") {
            for line in resolv.lines() {
                if let Some(rest) = line.trim().strip_prefix("nameserver") {
                    let ns = rest.trim();
                    if !ns.is_empty() && !ns.starts_with('#') {
                        dns = ns.to_string();
                        break;
                    }
                }
            }
        }
    }

    Some(WifiDetails {
        device: dev,
        mac,
        conn: p.conn,
        autoconnect: p.autoconnect,
        dhcp: p.dhcp,
        ipv4,
        ipv6,
        gateway,
        dns,
        connected,
        managed: p.managed,
    })
}

/// Convenience: details for the wifi/ethernet device by kind.
pub fn net_details(eth: bool) -> Option<WifiDetails> {
    if eth {
        ethernet_details()
    } else {
        wifi_details()
    }
}

/// The NetworkManager profile `conn` can be changed: the details screen
/// named one (Wi-Fi or Ethernet) and NM knows it. Without NM the Wi-Fi
/// screen passes the bare SSID, which is no profile.
fn nm_profile(conn: &str) -> bool {
    !conn.is_empty()
        && capture(NMCLI, &["-t", "-g", "connection.id", "connection", "show", conn]).is_some_and(|id| !id.is_empty())
}

/// Change NetworkManager profile `conn`, then re-activate it so the new IP
/// settings apply now. Blocking (each step waits for nmcli to finish). A
/// refused modify (e.g. polkit's "Insufficient privileges") is returned as a
/// user-facing reason and the profile is not re-activated.
fn nm_modify_and_up(conn: &str, settings: &[&str]) -> Result<(), String> {
    let mut args = vec!["connection", "modify", conn];
    args.extend_from_slice(settings);
    let Some((_, err)) = capture_both(NMCLI, &args) else {
        return Err(trf("{} çalıştırılamadı", &[&"nmcli"]).to_string());
    };
    // Exit status is unreadable (SIGCHLD ignored); stderr may be a mere warning.
    if !err.is_empty() {
        tracing::warn!(conn, stderr = %err, "nmcli connection modify reported");
        if let Some(reason) = nmcli_error(&err) {
            return Err(reason);
        }
    }
    if let Some((_, err)) = capture_both(NMCLI, &["--wait", "30", "connection", "up", conn]) {
        if !err.is_empty() {
            tracing::warn!(conn, stderr = %err, "nmcli connection up reported");
            if let Some(reason) = nmcli_error(&err) {
                return Err(reason);
            }
        }
    }
    Ok(())
}

/// The reason in an nmcli `Error: …` message, in Turkish for the common
/// cases; `None` for a mere warning.
fn nmcli_error(stderr: &str) -> Option<String> {
    let line = stderr.lines().find(|l| l.starts_with("Error:"))?;
    let reason = line.rsplit(": ").next().unwrap_or(line).trim();
    Some(match reason {
        "Insufficient privileges" => "yetki yok".to_string(),
        r if r.contains("Timeout") => tr("zaman aşımı").to_string(),
        r => r.to_string(),
    })
}

/// Toggle auto-reconnect for a saved NetworkManager network (no-op without it).
pub fn wifi_set_autoconnect(conn: &str, on: bool) {
    if nm_profile(conn) {
        let v = if on { "yes" } else { "no" };
        run_logged(NMCLI, &["connection", "modify", conn, "connection.autoconnect", v]);
    }
}

/// Switch to DHCP (NetworkManager, else dhcpcd). `Err` carries why it failed.
pub fn wifi_set_dhcp(conn: &str) -> Result<(), String> {
    if nm_profile(conn) {
        return nm_modify_and_up(
            conn,
            &["ipv4.method", "auto", "ipv4.addresses", "", "ipv4.gateway", "", "ipv4.dns", ""],
        );
    }
    let Some(dev) = wifi_device_sysfs() else { return Err(tr("ağ aygıtı yok").to_string()) };
    if run_ok("dhcpcd", &["-n", &dev]) { Ok(()) } else { Err(trf("{} çalıştırılamadı", &[&"dhcpcd"]).to_string()) }
}

/// A static address with its prefix; a bare address defaults to /24 (NM would
/// otherwise take it as /32 — no route to anything).
fn with_prefix(ip: &str) -> String {
    if ip.contains('/') {
        ip.to_string()
    } else {
        format!("{ip}/24")
    }
}

/// Switch to a static IP (NetworkManager, else `ip addr` + `ip route`).
/// `Err` carries why it failed.
pub fn wifi_set_static(conn: &str, ip_prefix: &str, gateway: &str, dns: &str) -> Result<(), String> {
    if nm_profile(conn) {
        let addr = with_prefix(ip_prefix.trim());
        return nm_modify_and_up(
            conn,
            &[
                "ipv4.method", "manual",
                "ipv4.addresses", &addr,
                "ipv4.gateway", gateway.trim(),
                "ipv4.dns", dns.trim(),
            ],
        );
    }
    let Some(dev) = wifi_device_sysfs() else { return Err(tr("ağ aygıtı yok").to_string()) };
    run_ok(IP, &["addr", "add", ip_prefix, "dev", &dev]);
    if !gateway.is_empty() {
        run_ok(IP, &["route", "replace", "default", "via", gateway, "dev", &dev]);
    }
    Ok(())
}

// ----- Volume (PipeWire / WirePlumber) ---------------------------------

const SINK: &str = "@DEFAULT_AUDIO_SINK@";
const SOURCE: &str = "@DEFAULT_AUDIO_SOURCE@";

/// `(level 0.0..=1.0, muted)`. Falls back to `(0.5, false)` if `wpctl`
/// is unavailable so the slider still has a sane starting position.
pub fn volume() -> (f32, bool) {
    let Some(out) = capture("wpctl", &["get-volume", SINK]) else {
        return (0.5, false);
    };
    // e.g. "Volume: 0.55" or "Volume: 0.55 [MUTED]"
    let muted = out.contains("[MUTED]");
    let level = out
        .split_whitespace()
        .find_map(|tok| tok.parse::<f32>().ok())
        .unwrap_or(0.5)
        .clamp(0.0, 1.0);
    (level, muted)
}

pub fn set_volume(level: f32) {
    let v = level.clamp(0.0, 1.0);
    run_ok("wpctl", &["set-volume", SINK, &format!("{v:.2}")]);
}

pub fn set_mute(mute: bool) {
    run_ok("wpctl", &["set-mute", SINK, if mute { "1" } else { "0" }]);
}

/// `(level 0.0..=1.0, muted)` for the default microphone input.
pub fn mic_volume() -> (f32, bool) {
    let Some(out) = capture("wpctl", &["get-volume", SOURCE]) else {
        return (0.75, false);
    };
    let muted = out.contains("[MUTED]");
    let level = out
        .split_whitespace()
        .find_map(|tok| tok.parse::<f32>().ok())
        .unwrap_or(0.75)
        .clamp(0.0, 1.0);
    (level, muted)
}

pub fn set_mic_volume(level: f32) {
    let v = level.clamp(0.0, 1.0);
    run_ok("wpctl", &["set-volume", SOURCE, &format!("{v:.2}")]);
}

// ----- Audio device enumeration (PipeWire / WirePlumber) ---------------

#[derive(Clone)]
pub struct AudioSink {
    pub id: String,
    pub name: String,
    pub is_default: bool,
}

/// List available audio output sinks by parsing `wpctl status`.
/// Returns an empty vec if wpctl is unavailable or has no sinks.
pub fn list_sinks() -> Vec<AudioSink> {
    let Some(out) = capture("wpctl", &["status"]) else {
        return Vec::new();
    };
    let mut in_sinks = false;
    let mut sinks = Vec::new();
    for line in out.lines() {
        if line.contains("Sinks:") {
            in_sinks = true;
            continue;
        }
        if in_sinks {
            // Exit on the next section header.
            if line.contains("Sources:") || line.contains("Filters:") || line.contains("Chains:") {
                break;
            }
            // Strip box-drawing chars; typical line:
            //   "│  ├─ 51. * Built-in Audio Analog Stereo [vol: 0.55]"
            let clean: String = line
                .chars()
                .filter(|c| !matches!(*c, '│' | '├' | '─' | '└'))
                .collect();
            let trimmed = clean.trim();
            // Expect "ID. [*] Name [vol: ...]"
            let mut parts = trimmed.splitn(2, ". ");
            let id_str = parts.next().unwrap_or("").trim();
            let rest = parts.next().unwrap_or("").trim();
            if id_str.parse::<u32>().is_err() || rest.is_empty() {
                continue;
            }
            let is_default = rest.starts_with('*');
            let name_part = rest.trim_start_matches('*').trim();
            let name = if let Some(pos) = name_part.rfind('[') {
                name_part[..pos].trim().to_string()
            } else {
                name_part.to_string()
            };
            sinks.push(AudioSink {
                id: id_str.to_string(),
                name: if name.is_empty() { format!("Cihaz {id_str}") } else { name },
                is_default,
            });
        }
    }
    sinks
}

/// List available audio input sources by parsing `wpctl status`.
pub fn list_sources() -> Vec<AudioSink> {
    let Some(out) = capture("wpctl", &["status"]) else {
        return Vec::new();
    };
    let mut in_sources = false;
    let mut sources = Vec::new();
    for line in out.lines() {
        if line.contains("Sources:") {
            in_sources = true;
            continue;
        }
        if in_sources {
            if line.contains("Filters:") || line.contains("Chains:") || line.contains("Sinks:") {
                break;
            }
            let clean: String = line
                .chars()
                .filter(|c| !matches!(*c, '│' | '├' | '─' | '└'))
                .collect();
            let trimmed = clean.trim();
            let mut parts = trimmed.splitn(2, ". ");
            let id_str = parts.next().unwrap_or("").trim();
            let rest = parts.next().unwrap_or("").trim();
            if id_str.parse::<u32>().is_err() || rest.is_empty() {
                continue;
            }
            let is_default = rest.starts_with('*');
            let name_part = rest.trim_start_matches('*').trim();
            let name = if let Some(pos) = name_part.rfind('[') {
                name_part[..pos].trim().to_string()
            } else {
                name_part.to_string()
            };
            sources.push(AudioSink {
                id: id_str.to_string(),
                name: if name.is_empty() { format!("Cihaz {id_str}") } else { name },
                is_default,
            });
        }
    }
    sources
}

/// Set the WirePlumber default audio input source by node ID.
pub fn set_default_source(id: &str) {
    run_ok("wpctl", &["set-default", id]);
    // Move existing source-outputs (recording streams) to the new device.
    let Some(src_name) = capture("pactl", &["get-default-source"]) else { return };
    let src_name = src_name.trim();
    if src_name.is_empty() { return; }
    let Some(outputs) = capture("pactl", &["list", "short", "source-outputs"]) else { return };
    for line in outputs.lines() {
        if let Some(stream_id) = line.split_whitespace().next() {
            run_ok("pactl", &["move-source-output", stream_id, src_name]);
        }
    }
}

/// Set the WirePlumber default audio output sink by node ID, then move all
/// existing sink-inputs (running app streams) to the new device so they
/// switch immediately without needing to restart the apps.
pub fn set_default_sink(id: &str) {
    run_ok("wpctl", &["set-default", id]);
    // After wpctl updates the default, ask pactl (pipewire-pulse) for the
    // canonical sink name and migrate every running stream to it.
    let Some(sink_name) = capture("pactl", &["get-default-sink"]) else { return };
    let sink_name = sink_name.trim();
    if sink_name.is_empty() {
        return;
    }
    let Some(inputs) = capture("pactl", &["list", "short", "sink-inputs"]) else { return };
    for line in inputs.lines() {
        if let Some(stream_id) = line.split_whitespace().next() {
            run_ok("pactl", &["move-sink-input", stream_id, sink_name]);
        }
    }
}

// ----- Backlight -------------------------------------------------------

/// A display backlight under `/sys/class/backlight`. Whiteboards and
/// desktop monitors have none: brightness then dims the picture instead.
#[derive(Debug, Clone, PartialEq)]
pub struct Backlight {
    pub dir: std::path::PathBuf,
    pub max: u32,
}

/// The lowest backlight fraction the slider reaches: never fully off.
pub const MIN_BACKLIGHT: f32 = 0.05;

/// The backlight that drives the panel, like systemd-backlight picks it:
/// `firmware` before `platform` before `raw`, and a `raw` one only if it
/// hangs off a connected panel (a hybrid laptop's idle GPU has one too).
pub fn backlight() -> Option<Backlight> {
    backlight_in(std::path::Path::new("/sys/class/backlight"))
}

fn backlight_in(root: &std::path::Path) -> Option<Backlight> {
    let read = |p: std::path::PathBuf| std::fs::read_to_string(p).ok().map(|s| s.trim().to_string());
    let mut found: Vec<(u8, Backlight)> = std::fs::read_dir(root)
        .ok()?
        .flatten()
        .filter_map(|e| {
            let dir = e.path();
            let rank = match read(dir.join("type"))?.as_str() {
                "firmware" => 0,
                "platform" => 1,
                "raw" if read(dir.join("device/status")).as_deref() == Some("connected") => 2,
                _ => return None,
            };
            let max = read(dir.join("max_brightness"))?.parse().ok().filter(|&m| m > 0)?;
            Some((rank, Backlight { dir, max }))
        })
        .collect();
    found.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.dir.cmp(&b.1.dir)));
    found.into_iter().next().map(|(_, b)| b)
}

/// Raw backlight value for a slider level (0..1).
pub fn backlight_raw(b: &Backlight, level: f32) -> u32 {
    let frac = MIN_BACKLIGHT + (1.0 - MIN_BACKLIGHT) * level.clamp(0.0, 1.0);
    ((b.max as f32 * frac).round() as u32).clamp(1, b.max)
}

/// The slider level a raw backlight value shows.
pub fn backlight_level_of(b: &Backlight, raw: u32) -> f32 {
    let frac = raw as f32 / b.max as f32;
    ((frac - MIN_BACKLIGHT) / (1.0 - MIN_BACKLIGHT)).clamp(0.0, 1.0)
}

/// The backlight's current slider level (it may have changed through the
/// brightness keys).
pub fn backlight_level(b: &Backlight) -> Option<f32> {
    let raw = std::fs::read_to_string(b.dir.join("brightness")).ok()?.trim().parse().ok()?;
    Some(backlight_level_of(b, raw))
}

/// Set the backlight: straight into sysfs where a udev rule lets the
/// `video` group write it, else through logind (allowed for the session
/// on the seat, no polkit prompt).
pub fn set_backlight(b: &Backlight, level: f32) {
    let raw = backlight_raw(b, level);
    if std::fs::write(b.dir.join("brightness"), raw.to_string()).is_ok() {
        return;
    }
    let name = b.dir.file_name().and_then(|n| n.to_str()).unwrap_or_default();
    run_logged(
        "busctl",
        &[
            "call",
            "org.freedesktop.login1",
            "/org/freedesktop/login1/session/auto",
            "org.freedesktop.login1.Session",
            "SetBrightness",
            "ssu",
            "backlight",
            name,
            &raw.to_string(),
        ],
    );
}

// ----- Power -----------------------------------------------------------

pub fn power_off() {
    run_logged("systemctl", &["poweroff"]);
}

pub fn reboot() {
    run_logged("systemctl", &["reboot"]);
}

/// End the session: raise `SIGTERM` on ourselves. The signal handler in
/// [`crate::signals`] flips the shutdown flag, the backend loop flushes
/// and exits cleanly, and the session manager (GDM) returns to the login
/// screen — i.e. a logout.
pub fn logout() {
    // SAFETY: `raise` with a standard signal number is async-signal-safe
    // and only nudges our own already-installed handler.
    unsafe {
        libc::raise(libc::SIGTERM);
    }
}

// ----- Öğrenci Modu: yalnız izinli kablosuz ağ ----------------------------

/// Kablosuz bekçinin bir turda yaptığı.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WifiGuard {
    /// Kablosuz aygıt yok ya da NetworkManager yönetmiyor.
    Unmanaged,
    /// İzinli bir ağa bağlı.
    Allowed,
    /// İzinsiz ağdan koparıldı (SSID).
    Disconnected(String),
    /// Kayıtlı izinli ağa bağlanma denendi (SSID, başarılı mı).
    Connected(String, bool),
    /// Bağlı değil; izinli ağ görünmüyor ya da kayıtlı değil.
    Idle,
}

/// Kayıtlı Wi-Fi profilleri: (UUID, SSID).
fn nm_wifi_profiles() -> Vec<(String, String)> {
    let Some(out) = capture(NMCLI, &["-t", "-f", "UUID,TYPE", "connection", "show"]) else {
        return Vec::new();
    };
    out.lines()
        .map(nm_terse_fields)
        .filter(|f| f.len() >= 2 && f[1] == "802-11-wireless")
        .filter_map(|f| {
            let ssid = capture(NMCLI, &["-t", "-g", "802-11-wireless.ssid", "connection", "show", "uuid", &f[0]])?;
            let ssid = nm_terse_fields(&ssid).join(":");
            (!ssid.is_empty()).then(|| (f[0].clone(), ssid))
        })
        .collect()
}

/// Öğrenci Modu bekçisinin bir turu: bağlı ağ `allowed` değilse aygıtı
/// koparır (NetworkManager o aygıtta kendiliğinden yeniden bağlanmaz); bağlı
/// değilse ve `try_connect` ise görünen, kayıtlı bir izinli ağa bağlanır.
/// Bloklar (nmcli) — arka plan iş parçacığında çağrılır.
pub fn student_wifi_tick(allowed: &dyn Fn(&str) -> bool, try_connect: bool) -> WifiGuard {
    let Some(dev) = wifi_device_sysfs() else { return WifiGuard::Unmanaged };
    if !nm_manages(&dev) {
        return WifiGuard::Unmanaged;
    }
    let nets = nm_wifi_list(&dev, false);
    if let Some(a) = nets.iter().find(|n| n.active) {
        if allowed(&a.ssid) {
            return WifiGuard::Allowed;
        }
        run_logged(NMCLI, &["device", "disconnect", &dev]);
        return WifiGuard::Disconnected(a.ssid.clone());
    }
    if !try_connect || !nets.iter().any(|n| allowed(&n.ssid)) {
        return WifiGuard::Idle;
    }
    let visible = |ssid: &str| nets.iter().any(|n| n.ssid == ssid);
    let Some((uuid, ssid)) = nm_wifi_profiles().into_iter().find(|(_, s)| allowed(s) && visible(s)) else {
        return WifiGuard::Idle;
    };
    let _ = capture_both(NMCLI, &["--wait", "30", "connection", "up", "uuid", &uuid, "ifname", &dev]);
    let ok = nm_connected(&dev) && wifi_ssid().is_some_and(|s| allowed(&s));
    WifiGuard::Connected(ssid, ok)
}

/// Bekçinin kopardığı kablosuz aygıtı NetworkManager'ın kendi seçimine geri
/// bırakır (kendiliğinden bağlanma yeniden açılır). Beklemez.
pub fn wifi_release_to_autoconnect() {
    let Some(dev) = wifi_device_sysfs() else { return };
    if nm_manages(&dev) {
        let _ = capture_both(NMCLI, &["--wait", "0", "device", "connect", &dev]);
    }
}

// ----- Clock -----------------------------------------------------------

/// Localised "HH:MM · Weekday DD Month" header line, via `date(1)` so we
/// pull in no calendar/timezone crate. Empty string on failure.
///
/// Weekday and month names are ours: the system may not have the locale.
pub fn datetime() -> String {
    let mut child = match Command::new("date")
        .args(["+%H:%M %u %-d %-m"])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .stdout(Stdio::piped())
        .spawn()
    {
        Ok(c) => c,
        Err(_) => return String::new(),
    };
    let mut s = String::new();
    match child.stdout.take() {
        Some(mut out) => {
            let _ = out.read_to_string(&mut s);
            clock_text(s.trim()).unwrap_or_default()
        }
        None => String::new(),
    }
}

/// "19:32 7 27 12" (time, weekday, day, month) → "19:32  ·  Pazar, 27 Aralık".
fn clock_text(s: &str) -> Option<String> {
    let mut p = s.split(' ');
    let time = p.next()?;
    let date = crate::dil::tarih(p.next()?.parse().ok()?, p.next()?.parse().ok()?, p.next()?.parse().ok()?)?;
    Some(format!("{time}  ·  {date}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clock_names_day_and_month() {
        assert_eq!(clock_text("19:32 7 27 12").as_deref(), Some("19:32  ·  Pazar, 27 Aralık"));
        assert_eq!(clock_text(""), None);
    }

    #[test]
    fn nm_scan_is_parsed_deduped_and_unescaped() {
        let out = "no:82:WPA2:NET_WIFI\n\
                   yes:60:WPA2:NET_WIFI_5G\n\
                   no:40:WPA2:NET_WIFI\n\
                   no:25::fatih\n\
                   no:30:--:a\\:b\\\\c\n\
                   no:50:WPA2:\n";
        let nets = parse_nm_scan(out);
        let names: Vec<&str> = nets.iter().map(|n| n.ssid.as_str()).collect();
        assert_eq!(names, ["NET_WIFI_5G", "NET_WIFI", "a:b\\c", "fatih"]);
        assert!(nets[0].active && nets[0].secured);
        assert_eq!(nets[1].signal, 82);
        assert!(!nets[2].secured && !nets[3].secured);
    }

    #[test]
    fn static_address_defaults_to_a_slash_24() {
        assert_eq!(with_prefix("192.168.1.50"), "192.168.1.50/24");
        assert_eq!(with_prefix("10.0.0.5/8"), "10.0.0.5/8");
    }

    #[test]
    fn nmcli_errors_become_reasons_and_warnings_pass() {
        assert_eq!(
            nmcli_error("Error: Failed to modify connection 'Kablolu bağlantı 1': Insufficient privileges").as_deref(),
            Some("yetki yok"),
        );
        assert_eq!(nmcli_error("Warning: There is another connection with the name 'x'."), None);
        assert_eq!(nmcli_error(""), None);
    }

    /// The panel's backlight wins over a hybrid laptop's idle GPU one, and
    /// the slider's ends map to a dim-but-on and a full backlight.
    #[test]
    fn backlight_picks_the_panel_and_never_goes_off() {
        let root = std::env::temp_dir().join(format!("bacak-backlight-{}", std::process::id()));
        let dev = |name: &str, kind: &str, max: u32, status: Option<&str>| {
            let d = root.join(name);
            std::fs::create_dir_all(d.join("device")).unwrap();
            std::fs::write(d.join("type"), format!("{kind}\n")).unwrap();
            std::fs::write(d.join("max_brightness"), format!("{max}\n")).unwrap();
            if let Some(s) = status {
                std::fs::write(d.join("device/status"), format!("{s}\n")).unwrap();
            }
        };
        dev("nvidia_0", "raw", 100, None);
        dev("intel_backlight", "raw", 600, Some("connected"));
        let b = backlight_in(&root).unwrap();
        assert!(b.dir.ends_with("intel_backlight"));
        dev("acpi_video0", "firmware", 15, None);
        let fw = backlight_in(&root).unwrap();
        assert!(fw.dir.ends_with("acpi_video0"));
        std::fs::remove_dir_all(&root).unwrap();

        assert_eq!(backlight_raw(&b, 1.0), 600);
        assert_eq!(backlight_raw(&b, 0.0), 30);
        assert_eq!(backlight_raw(&fw, 0.0), 1, "a step above off");
        let level = backlight_level_of(&b, backlight_raw(&b, 0.4));
        assert!((level - 0.4).abs() < 0.01, "{level}");
    }
}
