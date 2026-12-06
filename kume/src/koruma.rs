//! Kritik paket koruması: temel (Essential/required) paketlerin kaldırılması
//! engellenir, masaüstünün ve paket sisteminin parçaları için açık onay istenir.
//! Arayüz kuyruğa almadan önce, yardımcı da çalıştırmadan önce denetler.

use std::collections::HashMap;

use crate::apt::Plan;
use crate::deb822::Paket;

/// Kaldırılması açık onay isteyen paketler (tam ad ya da `önek*`).
pub const KORUNAN: &[&str] = &[
    "apt", "dpkg", "kume", "sudo", "pkexec", "polkitd", "policykit-1", "systemd", "systemd-sysv", "init", "udev", "dbus",
    "dbus-broker", "network-manager", "linux-image-*", "linux-headers-amd64", "grub-*", "shim-signed", "initramfs-tools",
    "dracut", "login", "passwd", "base-passwd", "mount", "util-linux", "e2fsprogs", "bacak-*", "turan-*", "kur",
    "firmware-linux*", "xwayland", "mesa-*", "libgl1-mesa-dri", "pipewire", "wireplumber", "greetd", "locales",
];

pub fn korunan_mu(ad: &str) -> bool {
    let ad = ad.split(':').next().unwrap_or(ad);
    KORUNAN.iter().any(|k| match k.strip_suffix('*') {
        Some(onek) => ad.starts_with(onek),
        None => ad == *k,
    })
}

/// Temel paket: Essential: yes ya da Priority: required.
pub fn temel_mi(p: &Paket) -> bool {
    p.essential || p.oncelik == "required"
}

/// Bir planın değerlendirmesi.
#[derive(Clone, Debug, PartialEq)]
pub enum Karar {
    /// Sorunsuz.
    Temiz,
    /// Onaylanırsa yapılabilir: (korunan paketler, toplam kaldırılacak sayısı).
    Onay(Vec<String>, usize),
    /// Hiçbir şekilde yapılmaz: temel paketler.
    Engel(Vec<String>),
}

/// Çok sayıda paket kaldıran planlar da onay ister.
pub const COK_KALDIRMA: usize = 8;

pub fn degerlendir(plan: &Plan, kurulu: &HashMap<String, Paket>) -> Karar {
    let mut temel = Vec::new();
    let mut korunan = Vec::new();
    for (ad, _) in &plan.kaldirilacak {
        let kok = ad.split(':').next().unwrap_or(ad);
        if kurulu.get(kok).is_some_and(temel_mi) {
            temel.push(ad.clone());
        } else if korunan_mu(ad) {
            korunan.push(ad.clone());
        }
    }
    if !temel.is_empty() {
        Karar::Engel(temel)
    } else if !korunan.is_empty() || plan.kaldirilacak.len() >= COK_KALDIRMA {
        Karar::Onay(korunan, plan.kaldirilacak.len())
    } else {
        Karar::Temiz
    }
}

#[cfg(test)]
mod testler {
    use super::*;

    #[test]
    fn kararlar() {
        let mut kurulu = HashMap::new();
        kurulu.insert("bash".to_string(), Paket { ad: "bash".into(), essential: true, ..Default::default() });
        kurulu.insert("gimp".to_string(), Paket { ad: "gimp".into(), oncelik: "optional".into(), ..Default::default() });
        let plan = |a: &[&str]| Plan { kaldirilacak: a.iter().map(|x| (x.to_string(), "1".into())).collect(), ..Default::default() };
        assert_eq!(degerlendir(&plan(&["gimp"]), &kurulu), Karar::Temiz);
        assert_eq!(degerlendir(&plan(&["gimp", "bash"]), &kurulu), Karar::Engel(vec!["bash".into()]));
        assert_eq!(degerlendir(&plan(&["bacak-compositor"]), &kurulu), Karar::Onay(vec!["bacak-compositor".into()], 1));
        assert!(korunan_mu("linux-image-6.12.0-1-amd64"));
        assert!(!korunan_mu("aptitude"));
    }
}
