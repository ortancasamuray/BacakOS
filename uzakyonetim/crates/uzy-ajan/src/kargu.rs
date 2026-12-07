// SPDX-License-Identifier: GPL-3.0-or-later
//! Kargu (HIDS) integration: when the machine's Kargu runs with
//! `calisma_kipi = istemci`, its event stream is forwarded to the server and
//! the server may query it or request the actions `uzak_eylem` allows.
//!
//! The decision is Kargu's: kargud refuses `uzak_abone` in standalone mode
//! (`bagimsiz`) and filters every `"uzak": true` action by its own config,
//! so this module cannot widen what the local admin chose. It talks to
//! kargud over its root-only-capable Unix socket with blocking I/O on
//! dedicated threads.

use std::io::{BufRead, BufReader, Read, Write};
use std::os::unix::net::UnixStream;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use tokio::sync::mpsc;
use uzy_proto::{AgentMsg, KarguInfo, Payload, KARGU_ACTIONS, KARGU_BATCH, KARGU_QUERIES, KARGU_RECORD_MAX};

const CONF: &str = "/etc/kargu/kargu.conf";
const DEFAULT_SOCKET: &str = "/run/kargu/kargu.sock";
/// How often the mode is re-read while Kargu is absent or standalone.
const POLL: Duration = Duration::from_secs(5);
/// Records are sent at most this long after the first one of a batch.
const FLUSH: Duration = Duration::from_secs(2);
/// Records replayed from kargud's recent buffer after (re)connecting; the
/// server drops the ones it already has.
const BACKFILL: u64 = 200;
const MAX_LINE: u64 = 256 * 1024;

/// kargud's socket path (`soket = …` in its config).
fn socket() -> String {
    std::fs::read_to_string(CONF)
        .ok()
        .and_then(|t| {
            t.lines().find_map(|l| {
                let l = l.split('#').next()?.trim();
                let (k, v) = l.split_once('=')?;
                (k.trim() == "soket").then(|| v.trim().trim_matches('"').to_string())
            })
        })
        .filter(|s| s.starts_with('/'))
        .unwrap_or_else(|| DEFAULT_SOCKET.into())
}

fn connect() -> Result<UnixStream, String> {
    let s = UnixStream::connect(socket()).map_err(|e| format!("kargud'a bağlanılamadı: {e}"))?;
    s.set_write_timeout(Some(Duration::from_secs(10))).ok();
    Ok(s)
}

fn read_line<R: BufRead>(r: &mut R) -> Result<Option<Value>, String> {
    let mut line = String::new();
    match r.by_ref().take(MAX_LINE).read_line(&mut line) {
        Ok(0) => Ok(None),
        Ok(_) => serde_json::from_str(line.trim()).map(Some).map_err(|e| format!("kargud yanıtı: {e}")),
        Err(e) => Err(e.to_string()),
    }
}

/// One request/response on a fresh connection.
fn request(v: Value) -> Result<Value, String> {
    let mut s = connect()?;
    s.set_read_timeout(Some(Duration::from_secs(30))).ok();
    writeln!(s, "{v}").map_err(|e| e.to_string())?;
    read_line(&mut BufReader::new(s))?.ok_or_else(|| "kargud yanıt vermedi".into())
}

/// Kargu's mode, or `None` if it is not installed / not running.
pub fn info() -> Option<KarguInfo> {
    let v = request(json!({"istek": "durum"})).ok()?;
    let s = |p: &str| v.pointer(p).and_then(Value::as_str).unwrap_or("").to_string();
    // A kargud from before central management has no "merkez": standalone.
    let kip = match s("/merkez/kip").as_str() {
        "istemci" => "istemci",
        _ => "bagimsiz",
    };
    let uzak = match s("/merkez/uzak_eylem").as_str() {
        "koruyucu" => "koruyucu",
        "hepsi" => "hepsi",
        _ => "hayir",
    };
    Some(KarguInfo { kip: kip.into(), uzak_eylem: uzak.into(), surum: s("/surum").chars().take(32).collect() })
}

fn reply(v: Value) -> Result<Payload, String> {
    match v.get("tur").and_then(Value::as_str) {
        Some("hata") => Err(v.get("mesaj").and_then(Value::as_str).unwrap_or("kargud hata döndürdü").to_string()),
        _ => Ok(Payload::Kargu { veri: v }),
    }
}

fn require_client() -> Result<(), String> {
    match info() {
        None => Err("bu makinede Kargu çalışmıyor".into()),
        Some(i) if !i.client() => Err("bu makinede Kargu bağımsız çalışıyor (calisma_kipi = bagimsiz)".into()),
        Some(_) => Ok(()),
    }
}

pub async fn query(what: String) -> Result<Payload, String> {
    if !KARGU_QUERIES.contains(&what.as_str()) {
        return Err(format!("bilinmeyen Kargu sorgusu: {what}"));
    }
    tokio::task::spawn_blocking(move || {
        require_client()?;
        let req = match what.as_str() {
            "son_olaylar" => json!({"istek": "son_olaylar", "adet": BACKFILL}),
            q => json!({"istek": q}),
        };
        reply(request(req)?)
    })
    .await
    .map_err(|e| e.to_string())?
}

pub async fn action(eylem: String, hedef: String) -> Result<Payload, String> {
    if !KARGU_ACTIONS.contains(&eylem.as_str()) {
        return Err(format!("sunucu bu Kargu eylemini isteyemez: {eylem}"));
    }
    if hedef.is_empty() || hedef.len() > 4096 || hedef.chars().any(char::is_control) {
        return Err("geçersiz hedef".into());
    }
    tokio::task::spawn_blocking(move || {
        require_client()?;
        // kargud checks calisma_kipi and uzak_eylem itself for "uzak": true.
        let r = request(json!({"istek": "eylem", "eylem": eylem, "hedef": hedef, "uzak": true})).and_then(reply);
        log::info!("Kargu eylemi (sunucu isteği) {eylem} {hedef}: {}", if r.is_ok() { "tamam" } else { "reddedildi/başarısız" });
        r
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Only event records go to the server, and only reasonably sized ones.
fn forwardable(v: &Value) -> bool {
    matches!(v.get("tur").and_then(Value::as_str), Some("olay" | "guncelleme"))
        && v.pointer("/olay/id").and_then(Value::as_u64).is_some()
        && v.to_string().len() <= KARGU_RECORD_MAX
}

/// Forwards Kargu events to `tx` until `stop` is set or the channel closes.
/// Runs on its own thread; reports mode changes as `KarguDurum`.
pub fn forward(tx: mpsc::Sender<AgentMsg>, stop: Arc<AtomicBool>, mut last: Option<KarguInfo>) {
    let send = |m: AgentMsg| tx.blocking_send(m).is_ok();
    while !stop.load(Ordering::Relaxed) {
        let now = info();
        if now != last {
            if !send(AgentMsg::KarguDurum { bilgi: now.clone() }) {
                return;
            }
            last = now.clone();
        }
        if !now.as_ref().is_some_and(KarguInfo::client) {
            sleep_unless(&stop, POLL);
            continue;
        }
        match stream(&tx, &stop) {
            Ok(()) => {}
            Err(e) => log::debug!("Kargu akışı: {e}"),
        }
        // kargud restarts after every settings change: give it a moment.
        sleep_unless(&stop, Duration::from_secs(2));
    }
}

fn sleep_unless(stop: &AtomicBool, d: Duration) {
    let end = Instant::now() + d;
    while !stop.load(Ordering::Relaxed) && Instant::now() < end {
        std::thread::sleep(Duration::from_millis(250));
    }
}

/// One `uzak_abone` connection: replay the recent buffer, then live events.
fn stream(tx: &mpsc::Sender<AgentMsg>, stop: &AtomicBool) -> Result<(), String> {
    let mut s = connect()?;
    writeln!(s, "{}", json!({"istek": "uzak_abone"})).map_err(|e| e.to_string())?;
    let mut rd = BufReader::new(s.try_clone().map_err(|e| e.to_string())?);
    match read_line(&mut rd)? {
        Some(v) if v.get("tur").and_then(Value::as_str) == Some("tamam") => {}
        Some(v) => return Err(v.get("mesaj").and_then(Value::as_str).unwrap_or("reddedildi").to_string()),
        None => return Err("kargud bağlantıyı kapattı".into()),
    }
    log::info!("Kargu olayları sunucuya iletiliyor");

    // Reader thread → channel, so batching can time out and `stop` is seen.
    let (ltx, lrx) = std::sync::mpsc::sync_channel::<Value>(1024);
    let reader = std::thread::spawn(move || {
        while let Ok(Some(v)) = read_line(&mut rd) {
            if ltx.send(v).is_err() {
                break;
            }
        }
    });

    let mut batch: Vec<Value> = Vec::new();
    if let Ok(v) = request(json!({"istek": "son_olaylar", "adet": BACKFILL})) {
        batch.extend(v["liste"].as_array().cloned().unwrap_or_default().into_iter().filter(forwardable));
    }
    let mut first: Option<Instant> = None;
    let result = loop {
        while batch.len() >= KARGU_BATCH || (!batch.is_empty() && first.map_or(true, |t| t.elapsed() >= FLUSH)) {
            let n = batch.len().min(KARGU_BATCH);
            let liste: Vec<Value> = batch.drain(..n).collect();
            if tx.blocking_send(AgentMsg::KarguOlaylar { liste }).is_err() {
                break;
            }
            first = None;
        }
        if stop.load(Ordering::Relaxed) || tx.is_closed() {
            break Ok(());
        }
        match lrx.recv_timeout(Duration::from_millis(500)) {
            Ok(v) if forwardable(&v) => {
                first.get_or_insert_with(Instant::now);
                batch.push(v);
            }
            Ok(_) => {}
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break Err("kargud akışı kapandı".to_string()),
        }
    };
    // Unblock the reader (it may sit in read_line) and let it end.
    let _ = s.shutdown(std::net::Shutdown::Both);
    let _ = reader.join();
    // kargud emits events up to the moment it stops (a settings change
    // restarts it): what was read must still go out.
    batch.extend(lrx.try_iter().filter(forwardable));
    while !batch.is_empty() {
        let n = batch.len().min(KARGU_BATCH);
        if tx.blocking_send(AgentMsg::KarguOlaylar { liste: batch.drain(..n).collect() }).is_err() {
            break;
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_event_records_are_forwarded() {
        assert!(forwardable(&json!({"tur": "olay", "olay": {"id": 3}, "degerlendirme": {}})));
        assert!(forwardable(&json!({"tur": "guncelleme", "olay": {"id": 3}})));
        assert!(!forwardable(&json!({"tur": "durum"})));
        assert!(!forwardable(&json!({"tur": "olay", "olay": {}})));
        let big = "x".repeat(KARGU_RECORD_MAX);
        assert!(!forwardable(&json!({"tur": "olay", "olay": {"id": 1, "veri": big}})));
    }

    #[test]
    fn unknown_queries_and_actions_never_reach_kargud() {
        let rt = tokio::runtime::Builder::new_current_thread().build().unwrap();
        assert!(rt.block_on(query("ayar".into())).unwrap_err().contains("bilinmeyen"));
        assert!(rt.block_on(action("sertlik_uygula".into(), "x".into())).unwrap_err().contains("isteyemez"));
        assert!(rt.block_on(action("karantina".into(), "a\nb".into())).unwrap_err().contains("geçersiz"));
    }
}
