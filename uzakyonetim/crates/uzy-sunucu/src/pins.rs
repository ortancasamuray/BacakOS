// SPDX-License-Identifier: GPL-3.0-or-later
//! Filonun Turan giriş PIN'leri: tanım sunucuda, geçerlilik bütün makinelerde.
//!
//! Panelde tanımlanan PIN yalnız özet olarak saklanır (`v1:<tur>:<tuz>:<özet>`,
//! tuzlu ve 100 000 kez yinelenmiş SHA-256 — makinelerdeki kişisel PIN ile aynı
//! biçim). Her değişiklikte çevrimiçi bütün makinelere, bir makine
//! bağlandığında da ona tam liste gönderilir ([`Command::PinEsitle`]); makine
//! depoyu listeyle değiştirir. Çevrimdışı makine ilk bağlantısında eşitlenir.

use std::sync::Arc;
use std::time::Duration;

use sha2::{Digest, Sha256};
use uzy_proto::{Command, Payload};

use crate::App;

const ROUNDS: u32 = 100_000;
const SYNC_TIMEOUT: Duration = Duration::from_secs(30);

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

fn unhex(s: &str) -> Option<Vec<u8>> {
    if s.len() % 2 != 0 {
        return None;
    }
    (0..s.len()).step_by(2).map(|i| u8::from_str_radix(s.get(i..i + 2)?, 16).ok()).collect()
}

fn digest(salt: &[u8], pin: &str, rounds: u32) -> [u8; 32] {
    let mut h: [u8; 32] = Sha256::new().chain_update(salt).chain_update(pin.as_bytes()).finalize().into();
    for _ in 1..rounds {
        h = Sha256::new().chain_update(h).chain_update(salt).finalize().into();
    }
    h
}

pub fn hash_pin(pin: &str) -> String {
    let salt = crate::files::random_bytes::<16>();
    format!("v1:{ROUNDS}:{}:{}", hex(&salt), hex(&digest(&salt, pin, ROUNDS)))
}

/// Sabit zamanlı karşılaştırma.
pub fn verify(record: &str, pin: &str) -> bool {
    let mut it = record.split(':');
    let (Some("v1"), Some(r), Some(salt), Some(h), None) = (it.next(), it.next(), it.next(), it.next(), it.next()) else {
        return false;
    };
    let (Ok(rounds), Some(salt), Some(want)) = (r.parse::<u32>(), unhex(salt), unhex(h)) else { return false };
    if !(1..=10_000_000).contains(&rounds) || want.len() != 32 {
        return false;
    }
    digest(&salt, pin, rounds).iter().zip(&want).fold(0u8, |a, (x, y)| a | (x ^ y)) == 0
}

pub fn new_id() -> String {
    hex(&crate::files::random_bytes::<8>())
}

/// Bu makine PIN komutlarını anlıyor ve yerel politikası izin veriyor mu.
pub fn supported(app: &App, id: &str) -> bool {
    app.db
        .machines()
        .into_iter()
        .find(|m| m.id == id)
        .is_some_and(|m| !m.iptal && m.politika.get("giris_pin").and_then(|v| v.as_bool()) == Some(true))
}

/// Bir makineye tam listeyi gönderir ve sonucu kaydeder.
pub async fn push_one(app: &App, id: &str) {
    let list = app.db.pins();
    let n = list.len();
    match app.agents.call(id, Command::PinEsitle { liste: list }, SYNC_TIMEOUT).await {
        Ok(Payload::PinDurum { uygulanan, atlanan }) => {
            app.db.pin_sync_set(id, uygulanan as i64, &serde_json::json!(atlanan), None);
            log::info!("{id}: giriş PIN'leri eşitlendi ({uygulanan}/{n})");
        }
        Ok(_) => app.db.pin_sync_set(id, 0, &serde_json::json!([]), Some("beklenmeyen yanıt")),
        Err(e) => {
            log::warn!("{id}: giriş PIN'leri eşitlenemedi: {e}");
            app.db.pin_sync_set(id, 0, &serde_json::json!([]), Some(&e));
        }
    }
}

/// Çevrimiçi ve destekleyen bütün makinelere (paralel).
pub async fn push_all(app: &Arc<App>) {
    let ids: Vec<String> = app
        .db
        .machines()
        .into_iter()
        .filter(|m| app.agents.online(&m.id) && supported(app, &m.id))
        .map(|m| m.id)
        .collect();
    let tasks: Vec<_> = ids
        .into_iter()
        .map(|id| {
            let app = app.clone();
            tokio::spawn(async move { push_one(&app, &id).await })
        })
        .collect();
    for t in tasks {
        let _ = t.await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ozet_dogrulama() {
        let h = hash_pin("135790");
        assert!(h.starts_with("v1:100000:"));
        assert!(verify(&h, "135790") && !verify(&h, "135791"));
        assert!(!h.contains("135790"));
        assert!(!verify("v2:1:aa:bb", "135790") && !verify("", "1"));
    }
}
