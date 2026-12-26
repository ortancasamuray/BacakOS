//! ODF parola şifrelemesi.
//!
//! Yazarken ODF 1.2'nin şifrelemesi kullanılır: her dosya sıkıştırılır,
//! AES-256-CBC ile şifrelenir; anahtar parolanın SHA-256 özetinden PBKDF2
//! (HMAC-SHA1, 100 000 tur) ile türetilir. Bütün LibreOffice sürümleri açar.
//!
//! Okurken bunun yanında LibreOffice 24.2 ve sonrasının bütün paketi tek
//! parça şifrelediği biçim de (`encrypted-package`, AES-256-GCM + Argon2id)
//! açılır.

use bacak_sdk::dil::tr;
use std::collections::HashMap;
use std::io::{Cursor, Read, Write};

use base64::engine::general_purpose::STANDARD as B64;
use base64::Engine;
use sha2::{Digest, Sha256};

const MF: &str = "urn:oasis:names:tc:opendocument:xmlns:manifest:1.0";
const TUR: u32 = 100_000;

#[derive(Debug)]
pub enum Hata {
    YanlisParola,
    Diger(String),
}

impl std::fmt::Display for Hata {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Hata::YanlisParola => f.write_str(tr("Parola yanlış.")),
            Hata::Diger(e) => write!(f, "{e}"),
        }
    }
}

fn diger(e: impl std::fmt::Display) -> Hata {
    Hata::Diger(e.to_string())
}

/// ODF paketi ve parolayla şifreli mi.
pub fn sifreli_mi(bayt: &[u8]) -> bool {
    if !bayt.starts_with(b"PK") {
        return false;
    }
    let Ok(mut z) = zip::ZipArchive::new(Cursor::new(bayt)) else { return false };
    if z.by_name("mimetype").is_err() {
        return false;
    }
    let Ok(mut m) = z.by_name("META-INF/manifest.xml") else { return false };
    let mut s = String::new();
    m.read_to_string(&mut s).is_ok() && s.contains("encryption-data")
}

fn hmac_sha1(ic: &sha1::Sha1, dis: &sha1::Sha1, veri: &[u8]) -> [u8; 20] {
    use sha1::Digest as _;
    let mut i = ic.clone();
    i.update(veri);
    let mut d = dis.clone();
    d.update(i.finalize());
    d.finalize().into()
}

/// PBKDF2-HMAC-SHA1.
fn pbkdf2_sha1(parola: &[u8], tuz: &[u8], tur: u32, uzunluk: usize) -> Vec<u8> {
    use sha1::Digest as _;
    let mut anahtar = [0u8; 64];
    if parola.len() > 64 {
        anahtar[..20].copy_from_slice(&sha1::Sha1::digest(parola));
    } else {
        anahtar[..parola.len()].copy_from_slice(parola);
    }
    let mut ic = sha1::Sha1::new();
    ic.update(anahtar.map(|b| b ^ 0x36));
    let mut dis = sha1::Sha1::new();
    dis.update(anahtar.map(|b| b ^ 0x5c));
    let mut cikti = Vec::with_capacity(uzunluk + 20);
    let mut blok = 1u32;
    while cikti.len() < uzunluk {
        let mut u = hmac_sha1(&ic, &dis, &[tuz, &blok.to_be_bytes()].concat());
        let mut t = u;
        for _ in 1..tur {
            u = hmac_sha1(&ic, &dis, &u);
            t.iter_mut().zip(u).for_each(|(a, b)| *a ^= b);
        }
        cikti.extend_from_slice(&t);
        blok += 1;
    }
    cikti.truncate(uzunluk);
    cikti
}

fn rastgele<const N: usize>() -> [u8; N] {
    let mut b = [0u8; N];
    getrandom::fill(&mut b).expect("rastgele sayı üretilemedi");
    b
}

fn sikistir(veri: &[u8]) -> Vec<u8> {
    let mut e = flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::default());
    let _ = e.write_all(veri);
    e.finish().unwrap_or_default()
}

fn ac(veri: &[u8], boyut: Option<usize>) -> Option<Vec<u8>> {
    let mut v = Vec::with_capacity(boyut.unwrap_or(veri.len() * 3).min(256 << 20));
    flate2::read::DeflateDecoder::new(veri).take(512 << 20).read_to_end(&mut v).ok()?;
    Some(v)
}

/// Şifresiz ODT paketini parolayla şifreler.
pub fn sifrele(paket: &[u8], parola: &str) -> Result<Vec<u8>, String> {
    let mut z = zip::ZipArchive::new(Cursor::new(paket)).map_err(|e| e.to_string())?;
    let mut manifest = String::new();
    z.by_name("META-INF/manifest.xml").map_err(|e| e.to_string())?.read_to_string(&mut manifest).map_err(|e| e.to_string())?;
    let doc = roxmltree::Document::parse(&manifest).map_err(|e| e.to_string())?;
    let turler: HashMap<String, String> = doc
        .descendants()
        .filter(|n| n.has_tag_name((MF, "file-entry")))
        .filter_map(|n| Some((n.attribute((MF, "full-path"))?.to_string(), n.attribute((MF, "media-type")).unwrap_or("").to_string())))
        .collect();
    let baslangic = Sha256::digest(parola.as_bytes());
    let kacir = |s: &str| s.replace('&', "&amp;").replace('"', "&quot;").replace('<', "&lt;");
    // Sürüm belgeninkiyle aynı olmalı (LibreOffice uyuşmazlığı bozukluk sayar).
    let surum = doc.root_element().attribute((MF, "version")).unwrap_or("1.2").to_string();
    let mut yeni = format!(
        concat!(
            r#"<?xml version="1.0" encoding="UTF-8"?><manifest:manifest xmlns:manifest="urn:oasis:names:tc:opendocument:xmlns:manifest:1.0" manifest:version="{0}">"#,
            r#"<manifest:file-entry manifest:full-path="/" manifest:version="{0}" manifest:media-type="application/vnd.oasis.opendocument.text"/>"#
        ),
        kacir(&surum)
    );
    let mut cikti = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let duz = zip::write::FileOptions::default().compression_method(zip::CompressionMethod::Stored);
    cikti.start_file("mimetype", duz).map_err(|e| e.to_string())?;
    cikti.write_all(crate::odt::MIMETYPE.as_bytes()).map_err(|e| e.to_string())?;
    for i in 0..z.len() {
        let mut f = z.by_index(i).map_err(|e| e.to_string())?;
        let ad = f.name().to_string();
        if f.is_dir() || ad == "mimetype" || ad == "META-INF/manifest.xml" {
            continue;
        }
        let mut veri = Vec::new();
        f.read_to_end(&mut veri).map_err(|e| e.to_string())?;
        let mut sik = sikistir(&veri);
        let (tuz, iv) = (rastgele::<16>(), rastgele::<16>());
        let anahtar = pbkdf2_sha1(&baslangic, &tuz, TUR, 32);
        let dolgu = 16 - sik.len() % 16;
        // Özet dolgusuz verinin ilk 1024 baytından (parolayı doğrular).
        let ozet = Sha256::digest(&sik[..sik.len().min(1024)]);
        // W3C dolgusu: son bayt dolgu uzunluğu (PKCS#7 de uyar).
        sik.extend(std::iter::repeat_n(dolgu as u8, dolgu));
        crate::ofis_sifre::cbc_sifrele(&anahtar, &iv, &mut sik);
        cikti.start_file(ad.as_str(), duz).map_err(|e| e.to_string())?;
        cikti.write_all(&sik).map_err(|e| e.to_string())?;
        let tur = turler.get(&ad).cloned().unwrap_or_default();
        yeni.push_str(&format!(
            concat!(
                r#"<manifest:file-entry manifest:full-path="{}" manifest:media-type="{}" manifest:size="{}"><manifest:encryption-data manifest:checksum-type="urn:oasis:names:tc:opendocument:xmlns:manifest:1.0#sha256-1k" manifest:checksum="{}">"#,
                r#"<manifest:algorithm manifest:algorithm-name="http://www.w3.org/2001/04/xmlenc#aes256-cbc" manifest:initialisation-vector="{}"/>"#,
                r#"<manifest:start-key-generation manifest:start-key-generation-name="http://www.w3.org/2000/09/xmldsig#sha256" manifest:key-size="32"/>"#,
                r#"<manifest:key-derivation manifest:key-derivation-name="PBKDF2" manifest:key-size="32" manifest:iteration-count="{}" manifest:salt="{}"/>"#,
                r#"</manifest:encryption-data></manifest:file-entry>"#
            ),
            kacir(&ad),
            kacir(&tur),
            veri.len(),
            B64.encode(ozet),
            B64.encode(iv),
            TUR,
            B64.encode(tuz)
        ));
    }
    // Dizin girdileri (gömülü nesneler) şifrelenmez.
    for (yol, tur) in turler.iter().filter(|(y, _)| y.ends_with('/') && *y != "/") {
        yeni.push_str(&format!(r#"<manifest:file-entry manifest:full-path="{}" manifest:media-type="{}"/>"#, kacir(yol), kacir(tur)));
    }
    yeni.push_str("</manifest:manifest>");
    let sik = zip::write::FileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    cikti.start_file("META-INF/manifest.xml", sik).map_err(|e| e.to_string())?;
    cikti.write_all(yeni.as_bytes()).map_err(|e| e.to_string())?;
    Ok(cikti.finish().map_err(|e| e.to_string())?.into_inner())
}

struct Sifreleme {
    yol: String,
    boyut: Option<usize>,
    algoritma: String,
    iv: Vec<u8>,
    baslangic: String,
    turetme: String,
    tur: u32,
    tuz: Vec<u8>,
    uzunluk: usize,
    argon: (u32, u32, u32),
    ozet_turu: Option<String>,
    ozet: Vec<u8>,
}

fn ozellik<'a>(n: roxmltree::Node<'a, '_>, ad: &str) -> Option<&'a str> {
    n.attributes().find(|a| a.name() == ad).map(|a| a.value())
}

fn sifrelemeler(manifest: &str) -> Result<Vec<Sifreleme>, Hata> {
    let doc = roxmltree::Document::parse(manifest).map_err(diger)?;
    let mut v = Vec::new();
    for g in doc.descendants().filter(|n| n.has_tag_name((MF, "file-entry"))) {
        let Some(e) = g.children().find(|c| c.has_tag_name((MF, "encryption-data"))) else { continue };
        let alt = |ad: &str| e.children().find(|c| c.is_element() && c.tag_name().name() == ad);
        let b64 = |s: Option<&str>| s.and_then(|s| B64.decode(s.trim()).ok()).unwrap_or_default();
        let a = alt("algorithm");
        let k = alt("key-derivation");
        let sk = alt("start-key-generation");
        let sayi = |n: Option<roxmltree::Node>, ad: &str| n.and_then(|n| ozellik(n, ad)).and_then(|s| s.parse::<u32>().ok());
        v.push(Sifreleme {
            yol: ozellik(g, "full-path").unwrap_or("").to_string(),
            boyut: ozellik(g, "size").and_then(|s| s.parse().ok()),
            algoritma: a.and_then(|a| ozellik(a, "algorithm-name")).unwrap_or("").to_string(),
            iv: b64(a.and_then(|a| ozellik(a, "initialisation-vector"))),
            baslangic: sk.and_then(|s| ozellik(s, "start-key-generation-name")).unwrap_or("SHA1").to_string(),
            turetme: k.and_then(|k| ozellik(k, "key-derivation-name")).unwrap_or("PBKDF2").to_string(),
            tur: sayi(k, "iteration-count").unwrap_or(1024),
            tuz: b64(k.and_then(|k| ozellik(k, "salt"))),
            uzunluk: sayi(k, "key-size").unwrap_or(16) as usize,
            argon: (sayi(k, "argon2-iterations").unwrap_or(3), sayi(k, "argon2-memory").unwrap_or(65536), sayi(k, "argon2-lanes").unwrap_or(4)),
            ozet_turu: ozellik(e, "checksum-type").map(str::to_string),
            ozet: b64(ozellik(e, "checksum")),
        });
    }
    Ok(v)
}

/// Bir dosyanın şifresini çözer ve açar.
fn dosya_coz(s: &Sifreleme, veri: &[u8], parola: &str) -> Result<Vec<u8>, Hata> {
    let baslangic: Vec<u8> = if s.baslangic.to_lowercase().contains("sha256") {
        Sha256::digest(parola.as_bytes()).to_vec()
    } else {
        use sha1::Digest as _;
        sha1::Sha1::digest(parola.as_bytes()).to_vec()
    };
    let uzunluk = s.uzunluk.clamp(16, 32);
    let anahtar = if s.turetme.to_lowercase().contains("argon2") {
        let (t, m, p) = s.argon;
        let ayar = argon2::Params::new(m.min(4 << 20), t.min(100), p.clamp(1, 64), Some(uzunluk)).map_err(diger)?;
        let mut k = vec![0u8; uzunluk];
        argon2::Argon2::new(argon2::Algorithm::Argon2id, argon2::Version::V0x13, ayar).hash_password_into(&baslangic, &s.tuz, &mut k).map_err(diger)?;
        k
    } else {
        pbkdf2_sha1(&baslangic, &s.tuz, s.tur.min(10_000_000), uzunluk)
    };
    let sik = if s.algoritma.ends_with("aes256-gcm") {
        use aes_gcm::aead::Aead;
        use aes_gcm::KeyInit;
        if anahtar.len() != 32 || s.iv.len() != 12 {
            return Err(diger(tr("ODT şifrelemesi tanınmadı.")));
        }
        // W3C xmlenc11: şifreli veri IV ile başlar (IV manifest'te de yazılı).
        let iv: [u8; 12] = s.iv[..].try_into().map_err(diger)?;
        let veri = veri.strip_prefix(&s.iv[..]).unwrap_or(veri);
        aes_gcm::Aes256Gcm::new_from_slice(&anahtar).map_err(diger)?.decrypt(&iv.into(), veri).map_err(|_| Hata::YanlisParola)?
    } else if s.algoritma.ends_with("aes256-cbc") {
        if anahtar.len() != 32 || s.iv.len() != 16 || !veri.len().is_multiple_of(16) || veri.is_empty() {
            return Err(diger(tr("ODT şifrelemesi tanınmadı.")));
        }
        let mut v = veri.to_vec();
        crate::ofis_sifre::cbc_coz(&anahtar, &s.iv, &mut v);
        let dolgu = *v.last().unwrap_or(&0) as usize;
        if dolgu == 0 || dolgu > 16 {
            return Err(Hata::YanlisParola);
        }
        v.truncate(v.len() - dolgu);
        // Özet (ilk 1024 bayt) parolayı doğrular.
        if let Some(t) = &s.ozet_turu {
            let parca = &v[..v.len().min(1024)];
            let hesap = if t.ends_with("sha256-1k") {
                Some(Sha256::digest(parca).to_vec())
            } else if t.to_lowercase().contains("sha1") {
                use sha1::Digest as _;
                Some(sha1::Sha1::digest(parca).to_vec())
            } else {
                None
            };
            if hesap.is_some_and(|h| h != s.ozet) {
                return Err(Hata::YanlisParola);
            }
        }
        v
    } else {
        return Err(diger(tr("Bu ODT eski bir şifrelemeyle (Blowfish) korunuyor; Yazıt açamıyor.")));
    };
    ac(&sik, s.boyut).ok_or(Hata::YanlisParola)
}

/// Şifreli ODT paketini çözer; şifresiz ODT paketi döner.
pub fn coz(paket: &[u8], parola: &str) -> Result<Vec<u8>, Hata> {
    let mut z = zip::ZipArchive::new(Cursor::new(paket)).map_err(diger)?;
    let mut manifest = String::new();
    z.by_name("META-INF/manifest.xml").map_err(diger)?.read_to_string(&mut manifest).map_err(diger)?;
    let liste = sifrelemeler(&manifest)?;
    let oku = |z: &mut zip::ZipArchive<Cursor<&[u8]>>, ad: &str| -> Result<Vec<u8>, Hata> {
        let mut v = Vec::new();
        z.by_name(ad).map_err(diger)?.read_to_end(&mut v).map_err(diger)?;
        Ok(v)
    };
    // Bütün paket tek parça şifreli (LibreOffice 24.2+).
    if let Some(s) = liste.iter().find(|s| s.yol == "encrypted-package") {
        let veri = oku(&mut z, "encrypted-package")?;
        return dosya_coz(s, &veri, parola);
    }
    // İçerik önce denenir: parola yanlışsa hemen anlaşılır.
    let mut sirali: Vec<&Sifreleme> = liste.iter().collect();
    sirali.sort_by_key(|s| s.yol != "content.xml");
    let mut cozulen: HashMap<String, Vec<u8>> = HashMap::new();
    for s in sirali {
        let veri = oku(&mut z, &s.yol)?;
        cozulen.insert(s.yol.clone(), dosya_coz(s, &veri, parola)?);
    }
    // Şifresiz pakete yeniden yazılır (manifest şifreleme bilgisi olmadan).
    let temiz = {
        let mut m = manifest.clone();
        while let (Some(a), Some(b)) = (m.find("<manifest:encryption-data"), m.find("</manifest:encryption-data>")) {
            if b < a {
                break;
            }
            m.replace_range(a..b + "</manifest:encryption-data>".len(), "");
        }
        m
    };
    let mut cikti = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let duz = zip::write::FileOptions::default().compression_method(zip::CompressionMethod::Stored);
    let sik = zip::write::FileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    cikti.start_file("mimetype", duz).map_err(diger)?;
    cikti.write_all(&oku(&mut z, "mimetype")?).map_err(diger)?;
    let adlar: Vec<String> = z.file_names().map(str::to_string).collect();
    for ad in adlar {
        if ad == "mimetype" || ad.ends_with('/') {
            continue;
        }
        let veri = match cozulen.remove(&ad) {
            Some(v) => v,
            None if ad == "META-INF/manifest.xml" => temiz.clone().into_bytes(),
            None => oku(&mut z, &ad)?,
        };
        cikti.start_file(ad.as_str(), sik).map_err(diger)?;
        cikti.write_all(&veri).map_err(diger)?;
    }
    Ok(cikti.finish().map_err(diger)?.into_inner())
}

#[cfg(test)]
mod testler {
    use super::*;

    #[test]
    fn pbkdf2_bilinen_deger() {
        // RFC 6070
        assert_eq!(pbkdf2_sha1(b"password", b"salt", 2, 20), hex("ea6c014dc72d6f8ccd1ed92ace1d41f0d8de8957"));
        assert_eq!(pbkdf2_sha1(b"passwordPASSWORDpassword", b"saltSALTsaltSALTsaltSALTsaltSALTsalt", 4096, 25), hex("3d2eec4fe41c849b80c8d83662c0e44a8b291a964cf2f07038"));
    }

    fn hex(s: &str) -> Vec<u8> {
        (0..s.len()).step_by(2).map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap()).collect()
    }

    #[test]
    fn sifrele_coz() {
        let belge = crate::belge::Belge::yeni(vec![crate::belge::Paragraf::yeni("gizli metin")]);
        let mut t = Cursor::new(Vec::new());
        crate::odt::yaz(&belge, &mut t).unwrap();
        let s = sifrele(&t.into_inner(), "parola ğüş").unwrap();
        assert!(sifreli_mi(&s));
        assert!(!String::from_utf8_lossy(&s).contains("gizli metin"));
        assert!(matches!(coz(&s, "yanlış"), Err(Hata::YanlisParola)));
        let d = coz(&s, "parola ğüş").unwrap();
        assert!(!sifreli_mi(&d));
        let b = crate::odt::oku(Cursor::new(d)).unwrap();
        assert_eq!(b.paragraflar[0].metin, "gizli metin");
    }
}
