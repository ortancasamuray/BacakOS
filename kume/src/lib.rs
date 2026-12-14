//! Küme'nin arayüzden bağımsız paket katmanı.
//!
//! - [`katalog`]: depo + AppStream + kurulu paketler, arama
//! - [`apt`]: yetkisiz sorgular (simülasyon, sürüm, kilit)
//! - [`koruma`]: kritik paket koruması
//! - [`kuyruk`]: arka planda sıralı işler, `pkexec kume-yardimci`
//! - [`protokol`]: arayüz ↔ yardımcı satır protokolü
//! - [`depo_izle`]: depo değişince paket listelerini yenileme denetimi
//! - [`flatpak`], [`appstream`], [`deb822`], [`gecmis`]

pub mod appstream;
pub mod apt;
pub mod deb822;
pub mod depo_izle;
pub mod flatpak;
pub mod gecmis;
pub mod katalog;
pub mod koruma;
pub mod kuyruk;
pub mod protokol;

/// Program PATH'te var mı.
pub fn komut_var(ad: &str) -> bool {
    std::env::var_os("PATH")
        .map(|p| std::env::split_paths(&p).any(|d| d.join(ad).is_file()))
        .unwrap_or(false)
}
