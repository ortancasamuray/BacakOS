//! Arayüz ile `kume-yardimci` arasındaki satır protokolü.
//!
//! Arayüz → yardimci (stdin), her satır bir iş:
//!   KUR <paket>…            KALDIR <paket>…        KALDIR! <paket>… (onaylı)
//!   YUKSELT <paket>…        TUMUNU_YUKSELT         YENILE
//!   DEB <mutlak yol>
//! yardimci → arayüz (stdout):
//!   HAZIR                   (yetki alındı)
//!   ASAMA <aşama> <yüzde> <açıklama>
//!   KILIT <pid> <süreç>     (kilit bekleniyor)
//!   BITTI                   HATA <açıklama>
//! stdin kapanınca yardımcı çıkar.

use bacak_sdk::dil::{tr, trf};
use std::path::PathBuf;

use crate::apt::paket_adi_gecerli;

#[derive(Clone, Debug, PartialEq)]
pub enum Komut {
    Kur(Vec<String>),
    Kaldir { paketler: Vec<String>, onayli: bool },
    Yukselt(Vec<String>),
    TumunuYukselt,
    Yenile,
    Deb(PathBuf),
}

/// .deb yolu protokol satırında olduğu gibi taşınabilir mi: mutlak, UTF-8
/// ve denetim karakteri (satır sonu dahil) içermiyor.
pub fn deb_yolu_tasinabilir(y: &std::path::Path) -> bool {
    y.is_absolute() && y.to_str().is_some_and(|s| !s.chars().any(char::is_control))
}

impl Komut {
    pub fn satir(&self) -> String {
        match self {
            Komut::Kur(p) => format!("KUR {}", p.join(" ")),
            Komut::Kaldir { paketler, onayli } => format!("KALDIR{} {}", if *onayli { "!" } else { "" }, paketler.join(" ")),
            Komut::Yukselt(p) => format!("YUKSELT {}", p.join(" ")),
            Komut::TumunuYukselt => "TUMUNU_YUKSELT".into(),
            Komut::Yenile => "YENILE".into(),
            Komut::Deb(y) => format!("DEB {}", y.display()),
        }
    }

    /// Satırı doğrulayarak çözer: paket adları Debian kurallarına, .deb yolu
    /// mutlak ve var olan bir dosyaya uymalı.
    pub fn coz(s: &str) -> Result<Komut, String> {
        let s = s.trim_end_matches(['\n', '\r']);
        let (k, kalan) = s.split_once(' ').unwrap_or((s, ""));
        let paketler = || -> Result<Vec<String>, String> {
            let v: Vec<String> = kalan.split_whitespace().map(str::to_string).collect();
            if v.is_empty() {
                return Err(tr("paket adı yok").into());
            }
            if let Some(x) = v.iter().find(|p| !paket_adi_gecerli(p)) {
                return Err(trf("geçersiz paket adı: {}", &[&x]));
            }
            Ok(v)
        };
        match k {
            "KUR" => Ok(Komut::Kur(paketler()?)),
            "KALDIR" => Ok(Komut::Kaldir { paketler: paketler()?, onayli: false }),
            "KALDIR!" => Ok(Komut::Kaldir { paketler: paketler()?, onayli: true }),
            "YUKSELT" => Ok(Komut::Yukselt(paketler()?)),
            "TUMUNU_YUKSELT" => Ok(Komut::TumunuYukselt),
            "YENILE" => Ok(Komut::Yenile),
            "DEB" => {
                let y = PathBuf::from(kalan);
                let dosya = std::fs::metadata(&y).map(|m| m.is_file()).unwrap_or(false);
                if !deb_yolu_tasinabilir(&y) || !kalan.ends_with(".deb") || !dosya {
                    return Err(tr("geçersiz .deb yolu").into());
                }
                Ok(Komut::Deb(y))
            }
            _ => Err(format!("bilinmeyen komut: {k}")),
        }
    }
}

/// İşin aşaması.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Asama {
    Hazirlaniyor,
    Indiriliyor,
    Aciliyor,
    Yapilandiriliyor,
    Kaldiriliyor,
    ListeYenileniyor,
}

impl Asama {
    pub fn kod(self) -> &'static str {
        match self {
            Asama::Hazirlaniyor => "hazirla",
            Asama::Indiriliyor => "indir",
            Asama::Aciliyor => "ac",
            Asama::Yapilandiriliyor => "yapilandir",
            Asama::Kaldiriliyor => "kaldir",
            Asama::ListeYenileniyor => "liste",
        }
    }
    pub fn koddan(s: &str) -> Asama {
        match s {
            "indir" => Asama::Indiriliyor,
            "ac" => Asama::Aciliyor,
            "yapilandir" => Asama::Yapilandiriliyor,
            "kaldir" => Asama::Kaldiriliyor,
            "liste" => Asama::ListeYenileniyor,
            _ => Asama::Hazirlaniyor,
        }
    }
    pub fn metin(self) -> &'static str {
        match self {
            Asama::Hazirlaniyor => tr("Hazırlanıyor"),
            Asama::Indiriliyor => tr("İndiriliyor"),
            Asama::Aciliyor => tr("Paketler açılıyor"),
            Asama::Yapilandiriliyor => tr("Yapılandırılıyor"),
            Asama::Kaldiriliyor => tr("Kaldırılıyor"),
            Asama::ListeYenileniyor => tr("Paket listesi yenileniyor"),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Olay {
    Hazir,
    Asama(Asama, f32, String),
    Kilit(u32, String),
    Bitti,
    Hata(String),
}

impl Olay {
    pub fn satir(&self) -> String {
        let tek = |s: &str| s.replace(['\n', '\r'], " ");
        match self {
            Olay::Hazir => "HAZIR".into(),
            Olay::Asama(a, y, m) => format!("ASAMA {} {:.1} {}", a.kod(), y, tek(m)),
            Olay::Kilit(p, ad) => format!("KILIT {p} {}", tek(ad)),
            Olay::Bitti => "BITTI".into(),
            // Çok satırlı hata metni \n kaçışıyla taşınır.
            Olay::Hata(m) => format!("HATA {}", m.replace('\\', "\\\\").replace('\n', "\\n")),
        }
    }

    pub fn coz(s: &str) -> Option<Olay> {
        let s = s.trim_end_matches(['\n', '\r']);
        let (k, kalan) = s.split_once(' ').unwrap_or((s, ""));
        Some(match k {
            "HAZIR" => Olay::Hazir,
            "BITTI" => Olay::Bitti,
            "HATA" => Olay::Hata(kalan.replace("\\n", "\n").replace("\\\\", "\\")),
            "KILIT" => {
                let (p, ad) = kalan.split_once(' ').unwrap_or((kalan, ""));
                Olay::Kilit(p.parse().ok()?, ad.to_string())
            }
            "ASAMA" => {
                let mut p = kalan.splitn(3, ' ');
                let a = Asama::koddan(p.next()?);
                let y = p.next()?.parse().ok()?;
                Olay::Asama(a, y, p.next().unwrap_or("").to_string())
            }
            _ => return None,
        })
    }
}

/// apt'nin `APT::Status-Fd` satırını aşama olayına çevirir.
///   dlstatus:<n>:<yüzde>:<açıklama>
///   pmstatus:<paket>:<yüzde>:<açıklama>
///   pmerror:<paket>:<yüzde>:<ileti>
pub fn durum_satiri(s: &str, liste: bool) -> Option<Olay> {
    let mut p = s.splitn(4, ':');
    let tur = p.next()?;
    let paket = p.next()?;
    let yuzde: f32 = p.next()?.parse().ok()?;
    let aciklama = p.next().unwrap_or("").trim();
    match tur {
        "dlstatus" => Some(Olay::Asama(if liste { Asama::ListeYenileniyor } else { Asama::Indiriliyor }, yuzde, aciklama.to_string())),
        "pmstatus" => {
            let a = if aciklama.starts_with("Removing") || aciklama.starts_with("Removed") || aciklama.starts_with("Purging") {
                Asama::Kaldiriliyor
            } else if aciklama.starts_with("Configuring") || aciklama.starts_with("Installed") || aciklama.starts_with("Running") || aciklama.starts_with("Triggering") {
                Asama::Yapilandiriliyor
            } else {
                Asama::Aciliyor
            };
            Some(Olay::Asama(a, yuzde, paket.to_string()))
        }
        "pmerror" => Some(Olay::Hata(format!("{paket}: {aciklama}"))),
        _ => None,
    }
}

#[cfg(test)]
mod testler {
    use super::*;

    #[test]
    fn komutlar() {
        assert_eq!(Komut::coz("KUR gimp krita").unwrap(), Komut::Kur(vec!["gimp".into(), "krita".into()]));
        assert_eq!(Komut::coz("KALDIR! x11-apps").unwrap(), Komut::Kaldir { paketler: vec!["x11-apps".into()], onayli: true });
        assert!(Komut::coz("KUR -o APT::X=1").is_err());
        assert!(Komut::coz("KUR").is_err());
        assert!(Komut::coz("DEB relative.deb").is_err());
        assert!(Komut::coz("DEB /etc/passwd").is_err());
        assert!(Komut::coz("RM -rf").is_err());
        for k in [Komut::TumunuYukselt, Komut::Yenile, Komut::Yukselt(vec!["a1".into()])] {
            assert_eq!(Komut::coz(&k.satir()).unwrap(), k);
        }
    }

    #[test]
    fn olaylar() {
        for o in [Olay::Hazir, Olay::Bitti, Olay::Hata("a\nb\\c".into()), Olay::Kilit(42, "apt-get".into()), Olay::Asama(Asama::Aciliyor, 12.5, "gimp".into())] {
            assert_eq!(Olay::coz(&o.satir()).unwrap(), o);
        }
    }

    #[test]
    fn apt_durumu() {
        assert_eq!(durum_satiri("dlstatus:1:23.5:Retrieving file 1 of 3", false), Some(Olay::Asama(Asama::Indiriliyor, 23.5, "Retrieving file 1 of 3".into())));
        assert_eq!(durum_satiri("pmstatus:hello:40:Configuring hello", false), Some(Olay::Asama(Asama::Yapilandiriliyor, 40.0, "hello".into())));
        assert_eq!(durum_satiri("pmstatus:hello:10:Preparing to unpack hello", false), Some(Olay::Asama(Asama::Aciliyor, 10.0, "hello".into())));
        assert_eq!(durum_satiri("pmstatus:hello:60:Removing hello", false), Some(Olay::Asama(Asama::Kaldiriliyor, 60.0, "hello".into())));
    }
}
