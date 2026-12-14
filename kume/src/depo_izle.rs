//! Depo değişikliği denetimi: paket listelerini süreye göre değil, depo
//! gerçekten değişince yenilemek için.
//!
//! apt her deponun imzalı `InRelease` dosyasını `/var/lib/apt/lists/` içine
//! olduğu gibi saklar. Depoya paket yüklenince `InRelease` de değişir. Küme bu
//! küçük dosyayı (birkaç KB) yetkisiz indirip yereldeki kopyayla karşılaştırır;
//! yalnız fark varsa `pkexec kume-yardimci --yenile` çalıştırılır.
//!
//! Liste dosyasının adı apt'nin `URItoFileName` kuralıyla kurulur: şema
//! (`https://`) atılır, bazı karakterler `%xx` biçiminde kodlanır (`_` →
//! `%5f`), `/` → `_`. Örnek: `https://depo.anadolupanteri.org.tr/depo/` +
//! `dists/yasin/InRelease` → `depo.anadolupanteri.org.tr_depo_dists_yasin_InRelease`.
//! Şemayı bulmak için kaynak dosyalarındaki adresler okunur.

use std::path::{Path, PathBuf};

/// İzlenen bir deponun yereldeki ve sunucudaki `InRelease` dosyası.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Izlenen {
    pub yerel: PathBuf,
    pub url: String,
}

/// apt `URItoFileName`: şemasız, kodlanmış, `/` yerine `_`.
pub fn dosya_adi(uri: &str) -> String {
    let govde = uri.split_once("://").map_or(uri, |(_, g)| g);
    // kullanıcı:parola@ kısmı ad'a girmez
    let govde = match govde.split_once('/') {
        Some((konak, yol)) => format!("{}/{}", konak.rsplit('@').next().unwrap_or(konak), yol),
        None => govde.rsplit('@').next().unwrap_or(govde).to_string(),
    };
    let mut s = String::new();
    for ch in govde.chars() {
        if "\\|{}[]<>\"^~_=!@#$%&*".contains(ch) || (ch as u32) <= 0x20 || (ch as u32) >= 0x7F {
            for b in ch.to_string().bytes() {
                s.push_str(&format!("%{b:02x}"));
            }
        } else if ch == '/' {
            s.push('_');
        } else {
            s.push(ch);
        }
    }
    s
}

/// `%xx` kodlarını çözer.
fn coz(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() {
            if let Ok(v) = u8::from_str_radix(&s[i + 1..i + 3], 16) {
                out.push(v);
                i += 3;
                continue;
            }
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// apt kaynak dosyalarındaki depo adresleri (`deb` satırları ve deb822
/// `URIs:` alanları). `etc` genelde `/etc/apt`.
pub fn kaynak_adresleri(etc: &Path) -> Vec<String> {
    let mut dosyalar = vec![etc.join("sources.list")];
    if let Ok(rd) = std::fs::read_dir(etc.join("sources.list.d")) {
        let mut v: Vec<PathBuf> = rd.flatten().map(|e| e.path()).collect();
        v.sort();
        dosyalar.extend(v);
    }
    let mut adresler = Vec::new();
    for d in dosyalar {
        let ad = d.file_name().and_then(|n| n.to_str()).unwrap_or("");
        let Ok(metin) = std::fs::read_to_string(&d) else { continue };
        if ad.ends_with(".sources") {
            for satir in metin.lines() {
                if let Some(deger) = satir.strip_prefix("URIs:") {
                    adresler.extend(deger.split_whitespace().map(str::to_string));
                }
            }
        } else if ad == "sources.list" || ad.ends_with(".list") {
            for satir in metin.lines() {
                let satir = satir.split('#').next().unwrap_or("").trim();
                let mut parca = satir.split_whitespace();
                if !matches!(parca.next(), Some("deb") | Some("deb-src")) {
                    continue;
                }
                // [seçenekler] atlanır
                let mut p = parca.next();
                if p.is_some_and(|x| x.starts_with('[')) {
                    while let Some(x) = p {
                        p = parca.next();
                        if x.ends_with(']') {
                            break;
                        }
                    }
                }
                if let Some(u) = p {
                    adresler.push(u.to_string());
                }
            }
        }
    }
    adresler.sort();
    adresler.dedup();
    adresler
}

/// Adında `icerir` geçen depoların `InRelease` dosyaları ve sunucu adresleri.
pub fn izlenenler(liste_dizini: &Path, etc: &Path, icerir: &str) -> Vec<Izlenen> {
    if icerir.is_empty() {
        return Vec::new();
    }
    let adresler = kaynak_adresleri(etc);
    let Ok(rd) = std::fs::read_dir(liste_dizini) else { return Vec::new() };
    let mut v = Vec::new();
    for yol in rd.flatten().map(|e| e.path()) {
        let Some(ad) = yol.file_name().and_then(|n| n.to_str()) else { continue };
        if !ad.contains(icerir) || !ad.ends_with("_InRelease") {
            continue;
        }
        let url = adresler
            .iter()
            .find_map(|u| {
                let taban = format!("{}/", u.trim_end_matches('/'));
                let onek = dosya_adi(&taban);
                ad.strip_prefix(&onek).map(|kalan| format!("{taban}{}", coz(&kalan.replace('_', "/"))))
            })
            .unwrap_or_else(|| format!("https://{}", coz(&ad.replace('_', "/"))));
        v.push(Izlenen { yerel: yol, url });
    }
    v.sort_by(|a, b| a.url.cmp(&b.url));
    v
}

/// Sunucudaki `InRelease` yereldekinden farklı mı (yerel yoksa farklı sayılır).
pub fn farkli(yerel: &Path, uzak: &[u8]) -> bool {
    std::fs::read(yerel).map_or(true, |y| y != uzak)
}

#[cfg(test)]
mod testler {
    use super::*;

    #[test]
    fn apt_dosya_adi_kurali() {
        assert_eq!(dosya_adi("https://depo.anadolupanteri.org.tr/depo/"), "depo.anadolupanteri.org.tr_depo_");
        assert_eq!(dosya_adi("http://deb.debian.org/debian/"), "deb.debian.org_debian_");
        assert_eq!(dosya_adi("https://a.org/x_y/~z/"), "a.org_x%5fy_%7ez_");
        assert_eq!(dosya_adi("https://kul:parola@a.org/d/"), "a.org_d_");
        assert_eq!(coz("x%5fy_%7ez"), "x_y_~z");
    }

    #[test]
    fn kaynaklardan_adres_ve_liste_eslesmesi() {
        let kok = std::env::temp_dir().join(format!("kume-depo-izle-{}", std::process::id()));
        let etc = kok.join("etc");
        let lists = kok.join("lists");
        std::fs::create_dir_all(etc.join("sources.list.d")).unwrap();
        std::fs::create_dir_all(&lists).unwrap();
        std::fs::write(etc.join("sources.list"), "# yorum\ndeb http://deb.debian.org/debian/ trixie main\n").unwrap();
        std::fs::write(
            etc.join("sources.list.d/anadolupanteri.list"),
            "deb [arch=amd64 signed-by=/usr/share/keyrings/anadolupanteri.gpg] https://depo.anadolupanteri.org.tr/depo/ yasin main\n",
        )
        .unwrap();
        std::fs::write(etc.join("sources.list.d/x.sources"), "Types: deb\nURIs: https://ornek.org/a_b\nSuites: s\n").unwrap();
        for ad in [
            "depo.anadolupanteri.org.tr_depo_dists_yasin_InRelease",
            "depo.anadolupanteri.org.tr_depo_dists_yasin_main_binary-amd64_Packages",
            "deb.debian.org_debian_dists_trixie_InRelease",
        ] {
            std::fs::write(lists.join(ad), "imzalı").unwrap();
        }
        let a = kaynak_adresleri(&etc);
        assert!(a.contains(&"https://depo.anadolupanteri.org.tr/depo/".to_string()), "{a:?}");
        assert!(a.contains(&"https://ornek.org/a_b".to_string()));
        let iz = izlenenler(&lists, &etc, "anadolupanteri");
        assert_eq!(iz.len(), 1);
        assert_eq!(iz[0].url, "https://depo.anadolupanteri.org.tr/depo/dists/yasin/InRelease");
        assert!(!farkli(&iz[0].yerel, "imzalı".as_bytes()));
        assert!(farkli(&iz[0].yerel, b"yeni"));
        assert!(farkli(&lists.join("yok"), b"x"));
        assert!(izlenenler(&lists, &etc, "").is_empty());
        let _ = std::fs::remove_dir_all(&kok);
    }
}
