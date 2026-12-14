//! Debian denetim dosyası (deb822) ayrıştırıcı: `Packages` listeleri ve
//! `/var/lib/dpkg/status`. Yalnız gereken alanlar tutulur, satır satır okunur.

use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read};

/// Bir paket kaydı (aynı ad farklı sürümlerle birden çok listede olabilir).
#[derive(Clone, Debug, Default)]
pub struct Paket {
    pub ad: String,
    pub surum: String,
    pub mimari: String,
    /// İndirme boyu (bayt).
    pub boyut: u64,
    /// Kurulunca diskte (KiB).
    pub kurulu_boyut: u64,
    pub bolum: String,
    pub oncelik: String,
    pub essential: bool,
    pub ozet: String,
    pub aciklama: String,
    pub site: String,
    pub bagimliliklar: String,
    /// dpkg status: "install ok installed" gibi.
    pub durum: String,
    /// Debtags (`Tag:`); dokunmatik vb. etiketler için.
    pub etiketler: String,
}

impl Paket {
    pub fn kurulu_mu(&self) -> bool {
        self.durum.ends_with(" installed")
    }
}

/// Kayıtları sırayla `f`'ye verir.
pub fn oku<R: Read>(r: R, mut f: impl FnMut(Paket)) {
    let mut p = Paket::default();
    let mut son: Option<&'static str> = None;
    let mut dolu = false;
    for satir in BufReader::with_capacity(1 << 16, r).split(b'\n') {
        let Ok(satir) = satir else { break };
        let satir = String::from_utf8_lossy(&satir);
        if satir.trim().is_empty() {
            if dolu {
                p.aciklama = p.aciklama.trim_end().to_string();
                f(std::mem::take(&mut p));
            }
            dolu = false;
            son = None;
            continue;
        }
        if satir.starts_with(' ') || satir.starts_with('\t') {
            // Çok satırlı alanın devamı: yalnız Description tutulur.
            if son == Some("Description") {
                // Debian kuralı: " ." paragraf arası, iki boşlukla başlayan satır
                // olduğu gibi, ötekiler önceki satıra katlanır.
                let s = satir.trim();
                if s == "." {
                    p.aciklama.push_str("\n\n");
                } else if satir.starts_with("  ") {
                    if !p.aciklama.is_empty() && !p.aciklama.ends_with('\n') {
                        p.aciklama.push('\n');
                    }
                    p.aciklama.push_str(s);
                    p.aciklama.push('\n');
                } else {
                    if !p.aciklama.is_empty() && !p.aciklama.ends_with('\n') {
                        p.aciklama.push(' ');
                    }
                    p.aciklama.push_str(s);
                }
            } else if son == Some("Tag") {
                p.etiketler.push(' ');
                p.etiketler.push_str(satir.trim());
            }
            continue;
        }
        let Some((k, v)) = satir.split_once(':') else { continue };
        let v = v.trim();
        dolu = true;
        son = None;
        match k {
            "Package" => p.ad = v.to_string(),
            "Version" => p.surum = v.to_string(),
            "Architecture" => p.mimari = v.to_string(),
            "Size" => p.boyut = v.parse().unwrap_or(0),
            "Installed-Size" => p.kurulu_boyut = v.parse().unwrap_or(0),
            "Section" => p.bolum = v.to_string(),
            "Priority" => p.oncelik = v.to_string(),
            "Essential" => p.essential = v == "yes",
            "Description" => {
                p.ozet = v.to_string();
                son = Some("Description");
            }
            "Homepage" => p.site = v.to_string(),
            "Depends" => p.bagimliliklar = v.to_string(),
            "Status" => p.durum = v.to_string(),
            "Tag" => {
                p.etiketler = v.to_string();
                son = Some("Tag");
            }
            _ => {}
        }
    }
    if dolu {
        p.aciklama = p.aciklama.trim_end().to_string();
        f(p);
    }
}

/// dpkg'nin bildirdiği yerel mimari (amd64, arm64…).
pub fn yerel_mimari() -> String {
    std::process::Command::new("dpkg")
        .arg("--print-architecture")
        .output()
        .ok()
        .and_then(|o| String::from_utf8(o.stdout).ok())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| match std::env::consts::ARCH {
            "x86_64" => "amd64".into(),
            "aarch64" => "arm64".into(),
            "riscv64" => "riscv64".into(),
            a => a.into(),
        })
}

/// apt listelerindeki (yerel mimari) paketler: ad → kayıt. Aynı paket birden
/// çok depoda varsa ilk görülen kalır (sürüm adayı apt-cache policy'den gelir).
pub fn depo_paketleri(dizin: &str, mimari: &str) -> HashMap<String, Paket> {
    let mut m = HashMap::new();
    let ek = format!("_binary-{mimari}_Packages");
    let Ok(rd) = std::fs::read_dir(dizin) else { return m };
    let mut yollar: Vec<_> = rd
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.ends_with(&ek) || n.ends_with(&(ek.clone() + ".gz"))))
        .collect();
    // Ana depo önce, backports sonra: aday sürüm çoğunlukla ana depodadır.
    yollar.sort_by_key(|p| (p.to_string_lossy().contains("backports"), p.clone()));
    for y in yollar {
        let Ok(dosya) = std::fs::File::open(&y) else { continue };
        let ekle = |p: Paket| {
            if !p.ad.is_empty() {
                m.entry(p.ad.clone()).or_insert(p);
            }
        };
        if y.extension().is_some_and(|e| e == "gz") {
            oku(flate2::read::GzDecoder::new(dosya), ekle);
        } else {
            oku(dosya, ekle);
        }
    }
    m
}

/// Adında `icerir` geçen apt listelerindeki (yerel mimari) paket adları,
/// sıralı ve tekil. Dağıtım deposunun tüm paketlerini bulmak için.
pub fn listedeki_adlar(dizin: &str, mimari: &str, icerir: &str) -> Vec<String> {
    let ek = format!("_binary-{mimari}_Packages");
    let mut adlar = std::collections::BTreeSet::new();
    let Ok(rd) = std::fs::read_dir(dizin) else { return Vec::new() };
    for y in rd.flatten().map(|e| e.path()) {
        let Some(n) = y.file_name().and_then(|n| n.to_str()) else { continue };
        if !n.contains(icerir) || !(n.ends_with(&ek) || n.ends_with(&(ek.clone() + ".gz"))) {
            continue;
        }
        let Ok(dosya) = std::fs::File::open(&y) else { continue };
        let ekle = |p: Paket| {
            if !p.ad.is_empty() {
                adlar.insert(p.ad);
            }
        };
        if n.ends_with(".gz") {
            oku(flate2::read::GzDecoder::new(dosya), ekle);
        } else {
            oku(dosya, ekle);
        }
    }
    adlar.into_iter().collect()
}

/// dpkg veritabanında kurulu paketler: ad → kayıt.
pub fn kurulu_paketler(yol: &str) -> HashMap<String, Paket> {
    let mut m = HashMap::new();
    if let Ok(d) = std::fs::File::open(yol) {
        oku(d, |p| {
            if p.kurulu_mu() {
                m.insert(p.ad.clone(), p);
            }
        });
    }
    m
}

#[cfg(test)]
mod testler {
    use super::*;

    #[test]
    fn kayitlar() {
        let veri = "Package: a\nVersion: 1.0\nInstalled-Size: 12\nDescription: kısa\n uzun\n satır\n .\n ikinci\nEssential: yes\n\nPackage: b\nStatus: install ok installed\nTag: role::program,\n uitoolkit::gtk\n";
        let mut v = Vec::new();
        oku(veri.as_bytes(), |p| v.push(p));
        assert_eq!(v.len(), 2);
        assert_eq!(v[0].ozet, "kısa");
        assert_eq!(v[0].aciklama, "uzun satır\n\nikinci");
        assert!(v[0].essential);
        assert!(v[1].kurulu_mu());
        assert!(v[1].etiketler.contains("uitoolkit::gtk"));
    }
}
