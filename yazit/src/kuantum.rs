//! Kuantum bilgisayarlara dayanıklı koruma (yalnız Yazıt açar/doğrular):
//! - Kişiye özel şifreleme: her alıcıya ML-KEM-768 (FIPS 203) + X25519 karma
//!   anahtar kapsülleme, HKDF-SHA512 ile anahtar şifreleme anahtarı, belge
//!   AES-256-GCM ile. Biri kırılsa da öbürü korur.
//! - Sayısal imza: ML-DSA-65 (FIPS 204). İmza DOCX'in ZIP açıklamasında
//!   durur; Word belgeyi yine açar (imzayı görmez).
//!
//! Anahtarlar `~/.local/share/yazit/` altında: `anahtar` (gizli, 0600),
//! `kisiler/*.yazit-anahtar` (başkalarının açık anahtarları).

use bacak_sdk::dil::{tr, trf};
use std::io::Write;
use std::path::PathBuf;

use aes_gcm::aead::{Aead, Payload};
use aes_gcm::{Aes256Gcm, KeyInit};
use base64::engine::general_purpose::STANDARD as B64;
use base64::Engine;
use ml_dsa::{Keypair as _, MlDsa65, Signer as _, Verifier as _};
use ml_kem::kem::{Decapsulate, KeyExport, TryKeyInit};
use ml_kem::MlKem768;
use sha2::{Digest, Sha256, Sha512};

use crate::ofis_sifre::rastgele;

pub const KAP_IMZASI: &[u8; 8] = b"YAZITPQ1";
const IMZA_BASI: &str = "YAZIT-IMZA 1\n";
const BAGLAM: &[u8] = b"yazit-kisiye-ozel-v1";

type KemDk = ml_kem::DecapsulationKey<MlKem768>;
type KemEk = ml_kem::EncapsulationKey<MlKem768>;
type DsaSk = ml_dsa::SigningKey<MlDsa65>;
type DsaVk = ml_dsa::VerifyingKey<MlDsa65>;

// ---------------------------------------------------------------- anahtarlar

/// Bir kişinin açık anahtarı.
#[derive(Clone, PartialEq, Eq)]
pub struct AcikAnahtar {
    pub ad: String,
    pub kem: Vec<u8>,
    pub x25519: [u8; 32],
    pub dsa: Vec<u8>,
}

impl std::fmt::Debug for AcikAnahtar {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "AcikAnahtar({}, {})", self.ad, self.parmak_izi())
    }
}

/// Kendi anahtar çiftim (tohumlardan yeniden kurulur).
pub struct GizliAnahtar {
    pub ad: String,
    kem_tohum: [u8; 64],
    x25519: [u8; 32],
    dsa_tohum: [u8; 32],
}

fn kem_dk(tohum: &[u8; 64]) -> KemDk {
    KemDk::from_seed((*tohum).into())
}

fn dsa_sk(tohum: &[u8; 32]) -> DsaSk {
    DsaSk::from_seed(&(*tohum).into())
}

impl GizliAnahtar {
    pub fn yeni(ad: &str) -> GizliAnahtar {
        GizliAnahtar { ad: ad.trim().to_string(), kem_tohum: rastgele(), x25519: rastgele(), dsa_tohum: rastgele() }
    }

    pub fn acik(&self) -> AcikAnahtar {
        let x = x25519_dalek::StaticSecret::from(self.x25519);
        AcikAnahtar {
            ad: self.ad.clone(),
            kem: kem_dk(&self.kem_tohum).encapsulation_key().to_bytes().to_vec(),
            x25519: x25519_dalek::PublicKey::from(&x).to_bytes(),
            dsa: dsa_sk(&self.dsa_tohum).verifying_key().to_bytes().to_vec(),
        }
    }

    fn metin(&self) -> String {
        format!(
            "yazit-gizli-anahtar 1\nad={}\nkem={}\nx25519={}\ndsa={}\n",
            self.ad.replace('\n', " "),
            B64.encode(self.kem_tohum),
            B64.encode(self.x25519),
            B64.encode(self.dsa_tohum)
        )
    }

    fn metinden(m: &str) -> Option<GizliAnahtar> {
        let a = alanlar(m, "yazit-gizli-anahtar 1")?;
        Some(GizliAnahtar {
            ad: a("ad")?,
            kem_tohum: B64.decode(a("kem")?).ok()?.try_into().ok()?,
            x25519: B64.decode(a("x25519")?).ok()?.try_into().ok()?,
            dsa_tohum: B64.decode(a("dsa")?).ok()?.try_into().ok()?,
        })
    }
}

/// `anahtar=değer` satırları; ilk satır `baslik` olmalı.
fn alanlar<'a>(m: &'a str, baslik: &str) -> Option<impl Fn(&str) -> Option<String> + 'a> {
    let mut satirlar = m.lines();
    if satirlar.next()?.trim() != baslik {
        return None;
    }
    let ciftler: Vec<(&str, &str)> = satirlar.filter_map(|s| s.split_once('=')).collect();
    Some(move |ad: &str| ciftler.iter().find(|(a, _)| a.trim() == ad).map(|(_, d)| d.trim().to_string()))
}

impl AcikAnahtar {
    /// Kısa parmak izi: SHA-256'nın ilk 10 baytı, dörtlü öbekler.
    pub fn parmak_izi(&self) -> String {
        let mut h = Sha256::new();
        h.update(&self.kem);
        h.update(self.x25519);
        h.update(&self.dsa);
        let o = h.finalize();
        o[..10].chunks(2).map(|c| format!("{:02X}{:02X}", c[0], c[1])).collect::<Vec<_>>().join(" ")
    }

    pub fn metin(&self) -> String {
        format!(
            "yazit-acik-anahtar 1\nad={}\nkem={}\nx25519={}\ndsa={}\n",
            self.ad.replace('\n', " "),
            B64.encode(&self.kem),
            B64.encode(self.x25519),
            B64.encode(&self.dsa)
        )
    }

    pub fn metinden(m: &str) -> Option<AcikAnahtar> {
        let a = alanlar(m, "yazit-acik-anahtar 1")?;
        let k = AcikAnahtar {
            ad: a("ad")?,
            kem: B64.decode(a("kem")?).ok()?,
            x25519: B64.decode(a("x25519")?).ok()?.try_into().ok()?,
            dsa: B64.decode(a("dsa")?).ok()?,
        };
        // Bozuk anahtar kabul edilmez.
        KemEk::new_from_slice(&k.kem).ok()?;
        DsaVk::new_from_slice(&k.dsa).ok()?;
        Some(k)
    }
}

pub fn dizin() -> PathBuf {
    let veri = std::env::var_os("XDG_DATA_HOME").map(PathBuf::from).filter(|p| p.is_absolute()).unwrap_or_else(|| {
        PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".local/share")
    });
    veri.join("yazit")
}

fn anahtar_yolu() -> PathBuf {
    dizin().join("anahtar")
}

pub fn kendi_anahtarim() -> Option<GizliAnahtar> {
    GizliAnahtar::metinden(&std::fs::read_to_string(anahtar_yolu()).ok()?)
}

/// Anahtar çifti üretir ve yalnız sahibinin okuyabileceği dosyaya yazar.
pub fn anahtar_olustur(ad: &str) -> Result<GizliAnahtar, String> {
    use std::os::unix::fs::OpenOptionsExt;
    let k = GizliAnahtar::yeni(ad);
    std::fs::create_dir_all(dizin()).map_err(|e| e.to_string())?;
    let yol = anahtar_yolu();
    let gecici = yol.with_extension("yeni");
    let mut f = std::fs::OpenOptions::new().write(true).create(true).truncate(true).mode(0o600).open(&gecici).map_err(|e| e.to_string())?;
    f.write_all(k.metin().as_bytes()).and_then(|_| f.sync_all()).map_err(|e| e.to_string())?;
    std::fs::rename(&gecici, &yol).map_err(|e| e.to_string())?;
    Ok(k)
}

pub fn kisiler_dizini() -> PathBuf {
    dizin().join("kisiler")
}

/// Kayıtlı kişiler (açık anahtarları), ada göre.
pub fn kisiler() -> Vec<AcikAnahtar> {
    let mut v: Vec<AcikAnahtar> = std::fs::read_dir(kisiler_dizini())
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.path().extension().is_some_and(|x| x == "yazit-anahtar"))
        .filter_map(|e| AcikAnahtar::metinden(&std::fs::read_to_string(e.path()).ok()?))
        .collect();
    v.sort_by_key(|k| k.ad.to_lowercase());
    v
}

/// Dosyadaki açık anahtarı kişilere ekler.
pub fn kisi_ekle(yol: &std::path::Path) -> Result<AcikAnahtar, String> {
    let m = std::fs::read_to_string(yol).map_err(|e| trf("Okunamadı: {}", &[&e]))?;
    let k = AcikAnahtar::metinden(&m).ok_or(tr("Bu dosya bir Yazıt açık anahtarı değil."))?;
    std::fs::create_dir_all(kisiler_dizini()).map_err(|e| e.to_string())?;
    let ad: String = k.parmak_izi().replace(' ', "");
    std::fs::write(kisiler_dizini().join(format!("{ad}.yazit-anahtar")), k.metin()).map_err(|e| e.to_string())?;
    Ok(k)
}

pub fn kisi_sil(k: &AcikAnahtar) {
    let _ = std::fs::remove_file(kisiler_dizini().join(format!("{}.yazit-anahtar", k.parmak_izi().replace(' ', ""))));
}

// ---------------------------------------------------------------- kişiye özel şifreleme

#[derive(Debug, PartialEq, Eq)]
pub enum Hata {
    Bozuk(String),
    AnahtarYok,
    AliciDegil,
}

impl std::fmt::Display for Hata {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Hata::Bozuk(e) => f.write_str(&trf("şifreli dosya bozuk ({})", &[&e])),
            Hata::AnahtarYok => f.write_str(tr("bu belge kişiye özel şifreli; açmak için Yazıt anahtarınız gerekir")),
            Hata::AliciDegil => f.write_str(tr("bu belge size şifrelenmemiş")),
        }
    }
}

fn bozuk(e: impl std::fmt::Display) -> Hata {
    Hata::Bozuk(e.to_string())
}

pub fn kisiye_ozel_mi(bayt: &[u8]) -> bool {
    bayt.starts_with(KAP_IMZASI)
}

fn kek(ss_kem: &[u8], ss_x: &[u8], kem_ct: &[u8], x_epk: &[u8], alici_x: &[u8]) -> [u8; 32] {
    let mut ikm = ss_kem.to_vec();
    ikm.extend_from_slice(ss_x);
    let mut tuz = kem_ct.to_vec();
    tuz.extend_from_slice(x_epk);
    tuz.extend_from_slice(alici_x);
    let hk = hkdf::Hkdf::<Sha512>::new(Some(&tuz), &ikm);
    let mut k = [0u8; 32];
    hk.expand(BAGLAM, &mut k).expect("hkdf");
    k
}

/// Paket → alıcıların açabileceği şifreli dosya.
pub fn sifrele(paket: &[u8], alicilar: &[AcikAnahtar]) -> Result<Vec<u8>, String> {
    if alicilar.is_empty() {
        return Err(tr("En az bir alıcı gerekli.").into());
    }
    let dosya_anahtari: [u8; 32] = rastgele();
    let mut baslik = String::from("yazit-kisiye-ozel 1\nalg=ML-KEM-768+X25519/HKDF-SHA512/AES-256-GCM\n");
    for a in alicilar {
        let ek = KemEk::new_from_slice(&a.kem).map_err(|_| trf("{} adlı kişinin anahtarı bozuk.", &[&a.ad]))?;
        let m: [u8; 32] = rastgele();
        let (ct, ss_kem) = ek.encapsulate_deterministic(&m.into());
        let e = x25519_dalek::StaticSecret::from(rastgele::<32>());
        let epk = x25519_dalek::PublicKey::from(&e).to_bytes();
        let ss_x = e.diffie_hellman(&x25519_dalek::PublicKey::from(a.x25519));
        let k = kek(&ss_kem, ss_x.as_bytes(), &ct, &epk, &a.x25519);
        let sarili = Aes256Gcm::new_from_slice(&k).expect("anahtar").encrypt(&[0u8; 12].into(), dosya_anahtari.as_slice()).map_err(|_| tr("şifreleme"))?;
        // Alıcının açık anahtarı da yazılır: açan kişi yeniden kaydederken
        // aynı alıcılara şifreleyebilsin.
        baslik.push_str(&format!(
            "alici={};{};{};{};{};{};{};{}\n",
            a.parmak_izi().replace(' ', ""),
            B64.encode(a.ad.replace(['\n', ';'], " ")),
            B64.encode(ct),
            B64.encode(epk),
            B64.encode(&sarili),
            B64.encode(&a.kem),
            B64.encode(a.x25519),
            B64.encode(&a.dsa)
        ));
    }
    let nonce: [u8; 12] = rastgele();
    baslik.push_str(&format!("nonce={}\n", B64.encode(nonce)));
    // Başlık (alıcı listesi) ek doğrulanmış veri: değiştirilemez.
    let govde = Aes256Gcm::new_from_slice(&dosya_anahtari)
        .expect("anahtar")
        .encrypt(&nonce.into(), Payload { msg: paket, aad: baslik.as_bytes() })
        .map_err(|_| tr("şifreleme"))?;
    let mut v = KAP_IMZASI.to_vec();
    v.extend_from_slice(&(baslik.len() as u32).to_le_bytes());
    v.extend_from_slice(baslik.as_bytes());
    v.extend_from_slice(&govde);
    Ok(v)
}

/// Şifreli dosyanın alıcıları: parmak izi, ad ve (yazılmışsa) açık anahtarı.
pub fn alicilar(dosya: &[u8]) -> Result<Vec<(String, String, Option<AcikAnahtar>)>, Hata> {
    let (baslik, _) = ayir(dosya)?;
    Ok(baslik
        .lines()
        .filter_map(|s| s.strip_prefix("alici="))
        .filter_map(|s| {
            let p: Vec<&str> = s.split(';').collect();
            let iz = p.first()?.to_string();
            let ad = String::from_utf8(B64.decode(p.get(1)?).ok()?).ok()?;
            let anahtar = (|| {
                let k = AcikAnahtar {
                    ad: ad.clone(),
                    kem: B64.decode(p.get(5)?).ok()?,
                    x25519: B64.decode(p.get(6)?).ok()?.try_into().ok()?,
                    dsa: B64.decode(p.get(7)?).ok()?,
                };
                // Anahtar parmak iziyle tutmalı ve geçerli olmalı.
                (k.parmak_izi().replace(' ', "") == iz).then_some(())?;
                AcikAnahtar::metinden(&k.metin())
            })();
            Some((iz, ad, anahtar))
        })
        .collect())
}

fn ayir(dosya: &[u8]) -> Result<(&str, &[u8]), Hata> {
    if !kisiye_ozel_mi(dosya) || dosya.len() < 12 {
        return Err(bozuk("imza"));
    }
    let n = u32::from_le_bytes(dosya[8..12].try_into().expect("4")) as usize;
    let baslik = dosya.get(12..12 + n).ok_or_else(|| bozuk(tr("başlık")))?;
    let baslik = std::str::from_utf8(baslik).map_err(bozuk)?;
    if !baslik.starts_with("yazit-kisiye-ozel 1\n") {
        return Err(bozuk(tr("sürüm")));
    }
    Ok((baslik, &dosya[12 + n..]))
}

pub fn coz(dosya: &[u8], ben: &GizliAnahtar) -> Result<Vec<u8>, Hata> {
    let (baslik, govde) = ayir(dosya)?;
    let acik = ben.acik();
    let iz = acik.parmak_izi().replace(' ', "");
    let satir = baslik.lines().filter_map(|s| s.strip_prefix("alici=")).find(|s| s.split(';').next() == Some(iz.as_str())).ok_or(Hata::AliciDegil)?;
    let p: Vec<&str> = satir.split(';').collect();
    if p.len() < 5 {
        return Err(bozuk(tr("alıcı satırı")));
    }
    let d = |s: &str| B64.decode(s).map_err(bozuk);
    let (ct, epk, sarili) = (d(p[2])?, d(p[3])?, d(p[4])?);
    let ct_dizi = ml_kem::Ciphertext::<MlKem768>::try_from(ct.as_slice()).map_err(|_| bozuk(tr("kapsül")))?;
    let ss_kem = kem_dk(&ben.kem_tohum).decapsulate(&ct_dizi);
    let epk: [u8; 32] = epk.try_into().map_err(|_| bozuk("x25519"))?;
    let ss_x = x25519_dalek::StaticSecret::from(ben.x25519).diffie_hellman(&x25519_dalek::PublicKey::from(epk));
    let k = kek(&ss_kem, ss_x.as_bytes(), &ct, &epk, &acik.x25519);
    let dosya_anahtari = Aes256Gcm::new_from_slice(&k).expect("anahtar").decrypt(&[0u8; 12].into(), sarili.as_slice()).map_err(|_| bozuk(tr("anahtar açılmadı")))?;
    let nonce: [u8; 12] = baslik
        .lines()
        .find_map(|s| s.strip_prefix("nonce="))
        .and_then(|n| B64.decode(n).ok())
        .and_then(|n| n.try_into().ok())
        .ok_or_else(|| bozuk("nonce"))?;
    Aes256Gcm::new_from_slice(&dosya_anahtari)
        .map_err(bozuk)?
        .decrypt(&nonce.into(), Payload { msg: govde, aad: baslik.as_bytes() })
        .map_err(|_| bozuk(tr("içerik doğrulanamadı (kurcalanmış olabilir)")))
}

// ---------------------------------------------------------------- imza

/// İmzanın durduğu paket parçası. Word ve LibreOffice bilinmeyen parçayı yok
/// sayar (ZIP açıklaması büyüyünce LibreOffice belgeyi açmıyor).
pub const IMZA_PARCASI: &str = "yazit/imza.txt";
const IMZA_TURU: &str = r#"<Override PartName="/yazit/imza.txt" ContentType="text/plain"/>"#;

fn zip_oku(zip_bayt: &[u8]) -> Result<Vec<(String, Vec<u8>)>, String> {
    use std::io::Read;
    let mut z = zip::ZipArchive::new(std::io::Cursor::new(zip_bayt)).map_err(|e| e.to_string())?;
    let mut v = Vec::with_capacity(z.len());
    let mut toplam = 0usize;
    for i in 0..z.len() {
        let mut g = z.by_index(i).map_err(|e| e.to_string())?;
        let mut b = Vec::new();
        g.read_to_end(&mut b).map_err(|e| e.to_string())?;
        toplam += b.len();
        if toplam > 512 << 20 {
            return Err(tr("paket çok büyük").into());
        }
        v.push((g.name().to_string(), b));
    }
    Ok(v)
}

/// Paket parçalarının (ad ve içerik, ada göre sıralı) özeti; imza parçası dışında hepsini kapsar.
fn paket_ozeti(parcalar: &[(String, Vec<u8>)]) -> [u8; 64] {
    let mut sirali: Vec<&(String, Vec<u8>)> = parcalar.iter().filter(|(a, _)| a != IMZA_PARCASI).collect();
    sirali.sort_by(|x, y| x.0.cmp(&y.0));
    let mut h = Sha512::new();
    h.update(BAGLAM);
    h.update(b"/imza");
    for (ad, v) in sirali {
        h.update((ad.len() as u64).to_le_bytes());
        h.update(ad.as_bytes());
        h.update((v.len() as u64).to_le_bytes());
        h.update(Sha512::digest(v));
    }
    h.finalize().into()
}

/// Açılan paketten eski imzayı ayıklar: imzalanmadan yeniden kaydedilen
/// belgede geçersiz imza kalmasın.
pub fn imzayi_ayikla(parcalar: &mut Vec<(String, Vec<u8>)>) {
    parcalar.retain(|(a, _)| a != IMZA_PARCASI);
    if let Some((_, t)) = parcalar.iter_mut().find(|(a, _)| a == "[Content_Types].xml") {
        if let Ok(m) = std::str::from_utf8(t) {
            if m.contains(IMZA_TURU) {
                *t = m.replace(IMZA_TURU, "").into_bytes();
            }
        }
    }
}

fn imza_iletisi(ozet: &[u8; 64], ad: &str, tarih: &str) -> Vec<u8> {
    let mut m = ozet.to_vec();
    m.extend_from_slice(format!("\n{ad}\n{tarih}").as_bytes());
    m
}

/// DOCX baytlarını imzalar: imza pakete ayrı bir parça olarak eklenir.
pub fn imzala(docx: &[u8], ben: &GizliAnahtar) -> Result<Vec<u8>, String> {
    let mut parcalar = zip_oku(docx)?;
    imzayi_ayikla(&mut parcalar);
    let turler = parcalar.iter_mut().find(|(a, _)| a == "[Content_Types].xml").ok_or("[Content_Types].xml yok")?;
    let m = String::from_utf8_lossy(&turler.1).into_owned();
    let son = m.rfind("</Types>").ok_or("[Content_Types].xml bozuk")?;
    turler.1 = format!("{}{IMZA_TURU}{}", &m[..son], &m[son..]).into_bytes();
    let ozet = paket_ozeti(&parcalar);
    let tarih = chrono::Local::now().format("%Y-%m-%d %H:%M").to_string();
    let imza = dsa_sk(&ben.dsa_tohum).try_sign(&imza_iletisi(&ozet, &ben.ad, &tarih)).map_err(|e| e.to_string())?;
    let acik = ben.acik();
    let metin = format!(
        "{IMZA_BASI}ad={}\ntarih={tarih}\nkem={}\nx25519={}\ndsa={}\nimza={}\n",
        B64.encode(ben.ad.as_bytes()),
        B64.encode(&acik.kem),
        B64.encode(acik.x25519),
        B64.encode(&acik.dsa),
        B64.encode(imza.encode())
    );
    parcalar.push((IMZA_PARCASI.to_string(), metin.into_bytes()));
    let mut t = std::io::Cursor::new(Vec::new());
    {
        let mut z = zip::ZipWriter::new(&mut t);
        let secenek = zip::write::FileOptions::default().compression_method(zip::CompressionMethod::Deflated);
        for (ad, v) in &parcalar {
            z.start_file(ad.as_str(), secenek).map_err(|e| e.to_string())?;
            z.write_all(v).map_err(|e| e.to_string())?;
        }
        z.finish().map_err(|e| e.to_string())?;
    }
    Ok(t.into_inner())
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImzaDurumu {
    pub imzalayan: AcikAnahtar,
    pub tarih: String,
    pub gecerli: bool,
}

/// İmza varsa doğrular.
pub fn imza_dogrula(docx: &[u8]) -> Option<ImzaDurumu> {
    let parcalar = zip_oku(docx).ok()?;
    let m = std::str::from_utf8(&parcalar.iter().find(|(a, _)| a == IMZA_PARCASI)?.1).ok()?;
    let a = alanlar(m, IMZA_BASI.trim())?;
    let ad = String::from_utf8(B64.decode(a("ad")?).ok()?).ok()?;
    let tarih = a("tarih")?;
    let imzalayan = AcikAnahtar {
        ad: ad.clone(),
        kem: B64.decode(a("kem")?).ok()?,
        x25519: B64.decode(a("x25519")?).ok()?.try_into().ok()?,
        dsa: B64.decode(a("dsa")?).ok()?,
    };
    let imza = B64.decode(a("imza")?).ok()?;
    let gecerli = (|| -> Option<bool> {
        let vk = DsaVk::new_from_slice(&imzalayan.dsa).ok()?;
        let sig = ml_dsa::Signature::<MlDsa65>::try_from(imza.as_slice()).ok()?;
        Some(vk.verify(&imza_iletisi(&paket_ozeti(&parcalar), &ad, &tarih), &sig).is_ok())
    })()
    .unwrap_or(false);
    Some(ImzaDurumu { imzalayan, tarih, gecerli })
}

#[cfg(test)]
mod testler {
    use super::*;

    fn ornek_zip() -> Vec<u8> {
        let mut t = std::io::Cursor::new(Vec::new());
        {
            let mut z = zip::ZipWriter::new(&mut t);
            z.start_file("word/document.xml", zip::write::FileOptions::default().compression_method(zip::CompressionMethod::Stored)).unwrap();
            z.write_all(b"<w:document>merhaba</w:document>").unwrap();
            z.start_file("[Content_Types].xml", zip::write::FileOptions::default().compression_method(zip::CompressionMethod::Stored)).unwrap();
            z.write_all(b"<Types></Types>").unwrap();
            z.finish().unwrap();
        }
        t.into_inner()
    }

    #[test]
    fn anahtar_metni_gidis_donus() {
        let k = GizliAnahtar::yeni("Ayşe Öğretmen");
        let g = GizliAnahtar::metinden(&k.metin()).unwrap();
        assert_eq!(g.acik(), k.acik());
        let a = k.acik();
        assert_eq!(AcikAnahtar::metinden(&a.metin()).unwrap(), a);
        assert_eq!(a.parmak_izi().len(), 24);
        assert!(AcikAnahtar::metinden("yazit-acik-anahtar 1\nad=x\nkem=AAAA\nx25519=AAAA\ndsa=AAAA\n").is_none());
    }

    #[test]
    fn kisiye_ozel_gidis_donus() {
        let ayse = GizliAnahtar::yeni("Ayşe");
        let mehmet = GizliAnahtar::yeni("Mehmet");
        let yabanci = GizliAnahtar::yeni("Yabancı");
        let veri = ornek_zip();
        let s = sifrele(&veri, &[ayse.acik(), mehmet.acik()]).unwrap();
        assert!(kisiye_ozel_mi(&s));
        assert_eq!(coz(&s, &ayse).unwrap(), veri);
        assert_eq!(coz(&s, &mehmet).unwrap(), veri);
        assert_eq!(coz(&s, &yabanci), Err(Hata::AliciDegil));
        let liste = alicilar(&s).unwrap();
        assert_eq!(liste.iter().map(|(_, a, _)| a.as_str()).collect::<Vec<_>>(), ["Ayşe", "Mehmet"]);
        assert_eq!(liste[1].2.as_ref(), Some(&mehmet.acik()));
        // Alıcı listesi ya da içerik değişirse açılmaz.
        let mut k = s.clone();
        let son = k.len() - 1;
        k[son] ^= 1;
        assert!(matches!(coz(&k, &ayse), Err(Hata::Bozuk(_))));
        let mut k = s.clone();
        let i = s.windows(5).position(|w| w == b"nonce").unwrap() - 2;
        k[i] ^= 1;
        assert!(coz(&k, &ayse).is_err());
    }

    #[test]
    fn imza_gidis_donus() {
        let ben = GizliAnahtar::yeni("Müdür Yardımcısı");
        let veri = ornek_zip();
        assert!(imza_dogrula(&veri).is_none());
        let imzali = imzala(&veri, &ben).unwrap();
        // ZIP olarak açılmaya devam eder; imza ayrı parçada.
        let parcalar = zip_oku(&imzali).unwrap();
        assert_eq!(parcalar.len(), 3);
        assert!(String::from_utf8_lossy(&parcalar.iter().find(|p| p.0 == "[Content_Types].xml").unwrap().1).contains(IMZA_TURU));
        let d = imza_dogrula(&imzali).unwrap();
        assert!(d.gecerli);
        assert_eq!(d.imzalayan, ben.acik());
        // Yeniden imzalamak tek imza bırakır.
        let iki = imzala(&imzali, &ben).unwrap();
        assert_eq!(zip_oku(&iki).unwrap().len(), 3);
        assert!(imza_dogrula(&iki).unwrap().gecerli);
        // İçerik değişince imza geçersiz.
        let degisik: Vec<(String, Vec<u8>)> = parcalar
            .iter()
            .map(|(a, v)| (a.clone(), if a == "word/document.xml" { b"<w:document>Merhaba</w:document>".to_vec() } else { v.clone() }))
            .collect();
        let mut t = std::io::Cursor::new(Vec::new());
        {
            let mut z = zip::ZipWriter::new(&mut t);
            for (a, v) in &degisik {
                z.start_file(a.as_str(), zip::write::FileOptions::default()).unwrap();
                z.write_all(v).unwrap();
            }
            z.finish().unwrap();
        }
        assert!(!imza_dogrula(&t.into_inner()).unwrap().gecerli);
        // Ayıklama imzayı ve içerik türünü kaldırır.
        let mut p = parcalar.clone();
        imzayi_ayikla(&mut p);
        assert_eq!(p.len(), 2);
        assert!(!String::from_utf8_lossy(&p.iter().find(|p| p.0 == "[Content_Types].xml").unwrap().1).contains("imza"));
    }
}
