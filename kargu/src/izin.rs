//! İzin listesi: `/etc/kargu/izinler.conf`.
//!
//! ```text
//! cihaz  046d:c52b:*              # Logitech alıcı, her seri no
//! cihaz  0781:5583:4C530001       # belirli USB bellek
//! surec  /usr/bin/syncthing        # dış bağlantı ve dinleme serbest
//! port   tcp:22:/usr/sbin/sshd     # bu süreç bu portu dinleyebilir
//! dosya  <sha256>                  # engelle politikasında çalıştırılabilir
//! onyukleme /usr/lib/x86_64-linux-gnu/libgtk3-nocsd.so.0   # izinli LD_PRELOAD
//! ```

use std::collections::HashSet;
use std::io::Write;

#[derive(Default, Debug, Clone)]
pub struct Izinler {
    pub cihaz: HashSet<String>,
    pub surec: HashSet<String>,
    pub port: HashSet<String>,
    pub dosya: HashSet<String>,
    pub onyukleme: HashSet<String>,
}

pub const TURLER: &[&str] = &["cihaz", "surec", "port", "dosya", "onyukleme"];

impl Izinler {
    pub fn oku(yol: &str) -> Izinler {
        Self::ayristir(&std::fs::read_to_string(yol).unwrap_or_default())
    }

    pub fn ayristir(metin: &str) -> Izinler {
        let mut i = Izinler::default();
        for satir in metin.lines() {
            let satir = satir.split('#').next().unwrap_or("").trim();
            let Some((tur, deger)) = satir.split_once(char::is_whitespace) else { continue };
            let d = deger.trim().to_string();
            match tur {
                "cihaz" => i.cihaz.insert(d.to_lowercase()),
                "surec" => i.surec.insert(d),
                "port" => i.port.insert(d),
                "dosya" => i.dosya.insert(d.to_lowercase()),
                "onyukleme" => i.onyukleme.insert(d),
                _ => false,
            };
        }
        i
    }

    /// `vid:pid:seri` — seri `*` ile her seri eşleşir.
    pub fn cihaz_izinli(&self, vid: &str, pid: &str, seri: &str) -> bool {
        let (v, p, s) = (vid.to_lowercase(), pid.to_lowercase(), seri.to_lowercase());
        self.cihaz.contains(&format!("{v}:{p}:{s}"))
            || self.cihaz.contains(&format!("{v}:{p}:*"))
            || self.cihaz.contains(&format!("{v}:{p}"))
    }

    pub fn surec_izinli(&self, yol: &str) -> bool {
        self.surec.contains(yol)
    }

    pub fn port_izinli(&self, aile: &str, port: u16, yol: &str) -> bool {
        self.surec_izinli(yol) || self.port.contains(&format!("{aile}:{port}:{yol}"))
    }
}

/// Satırın biçimini doğrular: `tür değer`; değer boşluk/denetim karakteri
/// içermez (dosyaya satır enjekte edilemesin).
pub fn satir_dogrula(satir: &str) -> Result<(String, String), String> {
    let (tur, deger) = satir.trim().split_once(' ').ok_or("biçim: '<tür> <değer>'")?;
    let deger = deger.trim();
    if !TURLER.contains(&tur) {
        return Err(format!("bilinmeyen tür '{tur}' (geçerli: {})", TURLER.join(", ")));
    }
    if deger.is_empty() || deger.len() > 512 || deger.chars().any(|c| c.is_whitespace() || c.is_control() || c == '#') {
        return Err("değer boş, çok uzun ya da boşluk/denetim karakteri içeriyor".into());
    }
    let gecerli = match tur {
        "dosya" => deger.len() == 64 && deger.chars().all(|c| c.is_ascii_hexdigit()),
        "cihaz" => {
            let p: Vec<&str> = deger.split(':').collect();
            (2..=3).contains(&p.len()) && p[..2].iter().all(|x| x.len() == 4 && x.chars().all(|c| c.is_ascii_hexdigit()))
        }
        "surec" | "onyukleme" => deger.starts_with('/'),
        "port" => {
            let p: Vec<&str> = deger.splitn(3, ':').collect();
            p.len() == 3 && matches!(p[0], "tcp" | "udp") && p[1].parse::<u16>().is_ok() && p[2].starts_with('/')
        }
        _ => false,
    };
    if !gecerli {
        return Err(format!("'{tur}' için geçersiz değer: {deger}"));
    }
    Ok((tur.to_string(), deger.to_string()))
}

pub fn ekle(yol: &str, satir: &str, aciklama: &str) -> Result<(), String> {
    let (tur, deger) = satir_dogrula(satir)?;
    let zaten = std::fs::read_to_string(yol).unwrap_or_default().lines().any(|s| {
        let s = s.split('#').next().unwrap_or("").trim();
        s.split_once(char::is_whitespace).is_some_and(|(t, d)| t == tur && d.trim().eq_ignore_ascii_case(&deger))
    });
    if zaten {
        return Ok(());
    }
    let mut aciklama: String = aciklama.chars().filter(|c| !c.is_control()).take(120).collect();
    if !aciklama.is_empty() {
        aciklama.insert_str(0, "   # ");
    }
    let mut f = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(yol)
        .map_err(|e| format!("{yol}: {e}"))?;
    writeln!(f, "{tur} {deger}{aciklama}").map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ayristirma_ve_eslesme() {
        let i = Izinler::ayristir("# yorum\ncihaz 046D:C52B:*\ncihaz 0781:5583:ABC\nport tcp:22:/usr/sbin/sshd\nsurec /usr/bin/x\nçöp\n");
        assert!(i.cihaz_izinli("046d", "c52b", "herhangi"));
        assert!(i.cihaz_izinli("0781", "5583", "abc"));
        assert!(!i.cihaz_izinli("0781", "5583", "xyz"));
        assert!(i.port_izinli("tcp", 22, "/usr/sbin/sshd"));
        assert!(!i.port_izinli("tcp", 23, "/usr/sbin/sshd"));
        assert!(i.port_izinli("udp", 9, "/usr/bin/x"));
    }

    #[test]
    fn dogrulama() {
        assert!(satir_dogrula("cihaz 046d:c52b:*").is_ok());
        assert!(satir_dogrula("cihaz 046d:c52b:x\nsurec /bin/sh").is_err());
        assert!(satir_dogrula("port tcp:99999:/x").is_err());
        assert!(satir_dogrula("dosya abc").is_err());
        assert!(satir_dogrula("surec bin/sh").is_err());
        assert!(satir_dogrula("kok /").is_err());
        assert!(satir_dogrula(&format!("dosya {}", "a".repeat(64))).is_ok());
    }
}
