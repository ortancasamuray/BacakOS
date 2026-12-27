//! İşlem geçmişi: ~/.local/share/kume/gecmis.jsonl (satır başına bir kayıt).

use bacak_sdk::dil::tr;
use std::io::Write;
use std::path::PathBuf;

#[derive(Clone, Debug, PartialEq)]
pub struct Kayit {
    /// UNIX zamanı (sn).
    pub zaman: i64,
    pub eylem: String,
    pub ad: String,
    pub kaynak: String,
    pub basarili: bool,
    pub ileti: String,
}

fn yol() -> Option<PathBuf> {
    let veri = std::env::var_os("XDG_DATA_HOME").map(PathBuf::from).or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share")))?;
    Some(veri.join("kume").join("gecmis.jsonl"))
}

pub fn ekle(k: &Kayit) {
    let Some(y) = yol() else { return };
    if let Some(d) = y.parent() {
        let _ = std::fs::create_dir_all(d);
    }
    let j = serde_json::json!({ "zaman": k.zaman, "eylem": k.eylem, "ad": k.ad, "kaynak": k.kaynak, "basarili": k.basarili, "ileti": k.ileti });
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(&y) {
        let _ = writeln!(f, "{j}");
    }
}

/// En yeniden eskiye, en çok `sinir` kayıt.
pub fn oku(sinir: usize) -> Vec<Kayit> {
    let Some(y) = yol() else { return Vec::new() };
    let metin = std::fs::read_to_string(y).unwrap_or_default();
    metin
        .lines()
        .rev()
        .filter_map(|l| serde_json::from_str::<serde_json::Value>(l).ok())
        .map(|j| Kayit {
            zaman: j["zaman"].as_i64().unwrap_or(0),
            eylem: j["eylem"].as_str().unwrap_or("").into(),
            ad: j["ad"].as_str().unwrap_or("").into(),
            kaynak: j["kaynak"].as_str().unwrap_or("").into(),
            basarili: j["basarili"].as_bool().unwrap_or(false),
            ileti: j["ileti"].as_str().unwrap_or("").into(),
        })
        .take(sinir)
        .collect()
}

pub fn simdi() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0)
}

/// "6 Ara 14:05" biçiminde yerel tarih (localtime_r).
pub fn tarih(t: i64) -> String {
    // dil: tablo
    const AYLAR: [&str; 12] = ["Oca", "Şub", "Mar", "Nis", "May", "Haz", "Tem", "Ağu", "Eyl", "Eki", "Kas", "Ara"];
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    let tt = t as libc::time_t;
    unsafe { libc::localtime_r(&tt, &mut tm) };
    format!("{} {} {:02}:{:02}", tm.tm_mday, tr(AYLAR[tm.tm_mon.clamp(0, 11) as usize]), tm.tm_hour, tm.tm_min)
}
