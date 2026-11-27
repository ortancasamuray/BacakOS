//! Kargu — host tabanlı koruma kalkanı.
//!
//! Ayrıcalıklı `kargud` algılayıcıları çalıştırır, her olayı önce kural
//! motoruyla anında puanlar, sonra (varsa) yerel Ollama modeline açıklatır.
//! Ayrıcalıksız `kargu` istemcisi Unix soketinden olay akışını alır ve
//! masaüstünde bildirim gösterir. Bkz. README.md.

pub mod analiz;
pub mod ayar;
pub mod cihaz;
pub mod eylem;
pub mod guvenli;
pub mod ipc;
pub mod izin;
pub mod kural;
pub mod olay;
pub mod portlar;
pub mod proc;
pub mod sertlik;
pub mod sha256;
pub mod sikistir;
pub mod tara;
pub mod yonetim;
pub mod yz;

#[cfg(target_os = "linux")]
pub mod ag;
#[cfg(target_os = "linux")]
pub mod dosya;
#[cfg(target_os = "linux")]
pub mod fanotify;
#[cfg(target_os = "linux")]
pub mod surec;

/// Ayar değişince ana döngüye "temiz çık, systemd yeniden başlatsın" der.
pub static YENIDEN_BASLAT: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Milisaniye cinsinden Unix zamanı.
pub fn simdi_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}
