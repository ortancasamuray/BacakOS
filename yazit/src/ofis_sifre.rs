//! Word uyumlu koruma (ECMA-376 / MS-OFFCRYPTO):
//! - Parolayla şifreleme: Agile (AES-256-CBC, SHA-512, 100 000 tur, HMAC
//!   bütünlük denetimi). Şifreli DOCX bir OLE bileşik dosyasıdır
//!   (`EncryptionInfo`, `EncryptedPackage`, `\x06DataSpaces`).
//! - Belgeyi koru (`w:documentProtection`): Word'ün parola karması (eski
//!   16 bitlik anahtar → onaltılık metin → SHA-512, 100 000 tur).

use bacak_sdk::dil::{tr, trf};
use std::io::{Cursor, Read, Write};

use aes::cipher::{BlockCipherDecrypt, BlockCipherEncrypt, KeyInit};
use aes::Aes256;
use base64::engine::general_purpose::STANDARD as B64;
use base64::Engine;
use hmac::{Hmac, Mac};
use sha2::{Digest, Sha512};

pub const OLE_IMZA: [u8; 8] = [0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1];

const TUR: u32 = 100_000;
const BOLUM: usize = 4096;
const BK_DOGRULAYICI_GIRDI: [u8; 8] = [0xFE, 0xA7, 0xD2, 0x76, 0x3B, 0x4B, 0x9E, 0x79];
const BK_DOGRULAYICI_KARMA: [u8; 8] = [0xD7, 0xAA, 0x0F, 0x6D, 0x30, 0x61, 0x34, 0x4E];
const BK_ANAHTAR: [u8; 8] = [0x14, 0x6E, 0x0B, 0xE7, 0xAB, 0xAC, 0xD0, 0xD6];
const BK_BUTUNLUK_ANAHTAR: [u8; 8] = [0x5F, 0xB2, 0xAD, 0x01, 0x0C, 0xB9, 0xE1, 0xF6];
const BK_BUTUNLUK_DEGER: [u8; 8] = [0xA0, 0x67, 0x7F, 0x02, 0xB2, 0x2C, 0x84, 0x33];

#[derive(Debug, PartialEq, Eq)]
pub enum Hata {
    YanlisParola,
    Bozuk(String),
    Desteklenmiyor(String),
}

impl std::fmt::Display for Hata {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Hata::YanlisParola => f.write_str(tr("parola yanlış")),
            Hata::Bozuk(e) => f.write_str(&trf("şifreli dosya bozuk ({})", &[&e])),
            Hata::Desteklenmiyor(e) => f.write_str(&trf("bu şifreleme desteklenmiyor ({})", &[&e])),
        }
    }
}

fn bozuk(e: impl std::fmt::Display) -> Hata {
    Hata::Bozuk(e.to_string())
}

pub fn rastgele<const N: usize>() -> [u8; N] {
    let mut b = [0u8; N];
    getrandom::fill(&mut b).expect("rastgele sayı üreteci");
    b
}

pub fn sifreli_mi(bayt: &[u8]) -> bool {
    bayt.starts_with(&OLE_IMZA)
}

fn utf16le(s: &str) -> Vec<u8> {
    s.encode_utf16().flat_map(u16::to_le_bytes).collect()
}

fn sha512(parcalar: &[&[u8]]) -> [u8; 64] {
    let mut h = Sha512::new();
    for p in parcalar {
        h.update(p);
    }
    h.finalize().into()
}

// ---------------------------------------------------------------- AES-CBC (dolgusuz)

pub(crate) fn cbc_sifrele(anahtar: &[u8], iv: &[u8], veri: &mut [u8]) {
    let c = Aes256::new_from_slice(anahtar).expect("256 bit anahtar");
    let mut onceki: [u8; 16] = iv[..16].try_into().expect("16 bayt IV");
    for blok in veri.as_chunks_mut::<16>().0 {
        blok.iter_mut().zip(onceki).for_each(|(b, o)| *b ^= o);
        let mut b = aes::Block::from(*blok);
        c.encrypt_block(&mut b);
        blok.copy_from_slice(&b);
        onceki = b.into();
    }
}

pub(crate) fn cbc_coz(anahtar: &[u8], iv: &[u8], veri: &mut [u8]) {
    let c = Aes256::new_from_slice(anahtar).expect("256 bit anahtar");
    let mut onceki: [u8; 16] = iv[..16].try_into().expect("16 bayt IV");
    for blok in veri.as_chunks_mut::<16>().0 {
        let sifreli: [u8; 16] = *blok;
        let mut b = aes::Block::from(sifreli);
        c.decrypt_block(&mut b);
        blok.copy_from_slice(&b);
        blok.iter_mut().zip(onceki).for_each(|(b, o)| *b ^= o);
        onceki = sifreli;
    }
}

/// 16'nın katına sıfırla tamamlar.
fn dolgu(v: &[u8]) -> Vec<u8> {
    let mut d = v.to_vec();
    d.resize(v.len().div_ceil(16) * 16, 0);
    d
}

// ---------------------------------------------------------------- anahtar türetme

/// Parolanın tur sayısı kadar karılmış hâli (Agile: sayaç önde).
fn parola_karmasi(parola: &str, tuz: &[u8], tur: u32) -> [u8; 64] {
    let mut h = sha512(&[tuz, &utf16le(parola)]);
    for i in 0..tur {
        h = sha512(&[&i.to_le_bytes(), &h]);
    }
    h
}

fn blok_anahtari(h: &[u8; 64], blok: &[u8]) -> [u8; 32] {
    sha512(&[h, blok])[..32].try_into().expect("32")
}

fn iv(tuz: &[u8], blok: &[u8]) -> [u8; 16] {
    sha512(&[tuz, blok])[..16].try_into().expect("16")
}

// ---------------------------------------------------------------- şifreleme

/// Paket baytları (DOCX) → OLE kabında şifreli dosya.
pub fn sifrele(paket: &[u8], parola: &str) -> Vec<u8> {
    let gizli: [u8; 32] = rastgele();
    let veri_tuzu: [u8; 16] = rastgele();
    let parola_tuzu: [u8; 16] = rastgele();

    // EncryptedPackage: 8 bayt uzunluk + 4096'lık bölümler.
    let mut paket_akisi = (paket.len() as u64).to_le_bytes().to_vec();
    for (i, parca) in paket.chunks(BOLUM).enumerate() {
        let mut b = dolgu(parca);
        cbc_sifrele(&gizli, &iv(&veri_tuzu, &(i as u32).to_le_bytes()), &mut b);
        paket_akisi.extend_from_slice(&b);
    }

    // Bütünlük: HMAC-SHA512 (anahtarı ve değeri gizli anahtarla şifreli).
    let hmac_anahtari: [u8; 64] = rastgele();
    let mut m = <Hmac<Sha512>>::new_from_slice(&hmac_anahtari).expect("hmac");
    m.update(&paket_akisi);
    let hmac_degeri: [u8; 64] = m.finalize().into_bytes().into();
    let mut sifreli_hmac_anahtari = hmac_anahtari.to_vec();
    cbc_sifrele(&gizli, &iv(&veri_tuzu, &BK_BUTUNLUK_ANAHTAR), &mut sifreli_hmac_anahtari);
    let mut sifreli_hmac_degeri = hmac_degeri.to_vec();
    cbc_sifrele(&gizli, &iv(&veri_tuzu, &BK_BUTUNLUK_DEGER), &mut sifreli_hmac_degeri);

    // Parola: doğrulayıcı ve gizli anahtar.
    let h = parola_karmasi(parola, &parola_tuzu, TUR);
    let dogrulayici: [u8; 16] = rastgele();
    let mut d_girdi = dogrulayici.to_vec();
    cbc_sifrele(&blok_anahtari(&h, &BK_DOGRULAYICI_GIRDI), &parola_tuzu, &mut d_girdi);
    let mut d_karma = sha512(&[&dogrulayici]).to_vec();
    cbc_sifrele(&blok_anahtari(&h, &BK_DOGRULAYICI_KARMA), &parola_tuzu, &mut d_karma);
    let mut s_anahtar = gizli.to_vec();
    cbc_sifrele(&blok_anahtari(&h, &BK_ANAHTAR), &parola_tuzu, &mut s_anahtar);

    let ortak = r#"blockSize="16" keyBits="256" hashSize="64" cipherAlgorithm="AES" cipherChaining="ChainingModeCBC" hashAlgorithm="SHA512""#;
    let xml = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<encryption xmlns="http://schemas.microsoft.com/office/2006/encryption" xmlns:p="http://schemas.microsoft.com/office/2006/keyEncryptor/password" xmlns:c="http://schemas.microsoft.com/office/2006/keyEncryptor/certificate"><keyData saltSize="16" {ortak} saltValue="{}"/><dataIntegrity encryptedHmacKey="{}" encryptedHmacValue="{}"/><keyEncryptors><keyEncryptor uri="http://schemas.microsoft.com/office/2006/keyEncryptor/password"><p:encryptedKey spinCount="{TUR}" saltSize="16" {ortak} saltValue="{}" encryptedVerifierHashInput="{}" encryptedVerifierHashValue="{}" encryptedKeyValue="{}"/></keyEncryptor></keyEncryptors></encryption>"#,
        B64.encode(veri_tuzu),
        B64.encode(&sifreli_hmac_anahtari),
        B64.encode(&sifreli_hmac_degeri),
        B64.encode(parola_tuzu),
        B64.encode(&d_girdi),
        B64.encode(&d_karma),
        B64.encode(&s_anahtar),
    );
    let mut bilgi = Vec::with_capacity(8 + xml.len());
    bilgi.extend_from_slice(&4u16.to_le_bytes());
    bilgi.extend_from_slice(&4u16.to_le_bytes());
    bilgi.extend_from_slice(&0x40u32.to_le_bytes());
    bilgi.extend_from_slice(xml.as_bytes());

    ole_yaz(&bilgi, &paket_akisi)
}

/// Word'ün beklediği veri alanı akışları (MS-OFFCRYPTO 2.1).
const SURUM: &[u8] = b"\x3c\x00\x00\x00M\x00i\x00c\x00r\x00o\x00s\x00o\x00f\x00t\x00.\x00C\x00o\x00n\x00t\x00a\x00i\x00n\x00e\x00r\x00.\x00D\x00a\x00t\x00a\x00S\x00p\x00a\x00c\x00e\x00s\x00\x01\x00\x00\x00\x01\x00\x00\x00\x01\x00\x00\x00";

fn utf16_uzunluklu(s: &str) -> Vec<u8> {
    let b = utf16le(s);
    let mut v = (b.len() as u32).to_le_bytes().to_vec();
    v.extend_from_slice(&b);
    // 4 bayta hizala.
    while !v.len().is_multiple_of(4) {
        v.push(0);
    }
    v
}

fn veri_alani_haritasi() -> Vec<u8> {
    let mut girdi = Vec::new();
    girdi.extend_from_slice(&1u32.to_le_bytes()); // referans sayısı
    girdi.extend_from_slice(&0u32.to_le_bytes()); // tür: akış
    girdi.extend_from_slice(&utf16_uzunluklu("EncryptedPackage"));
    girdi.extend_from_slice(&utf16_uzunluklu("StrongEncryptionDataSpace"));
    let mut v = 8u32.to_le_bytes().to_vec(); // başlık uzunluğu
    v.extend_from_slice(&1u32.to_le_bytes()); // girdi sayısı
    v.extend_from_slice(&((girdi.len() + 4) as u32).to_le_bytes());
    v.extend_from_slice(&girdi);
    v
}

fn guclu_sifreleme_alani() -> Vec<u8> {
    let mut v = 8u32.to_le_bytes().to_vec();
    v.extend_from_slice(&1u32.to_le_bytes());
    v.extend_from_slice(&utf16_uzunluklu("StrongEncryptionTransform"));
    v
}

fn birincil_donusum() -> Vec<u8> {
    let kimlik = utf16_uzunluklu("{FF9A3F03-56EF-4613-BDD5-5A41C1D07246}");
    let ad = utf16_uzunluklu("Microsoft.Container.EncryptionTransform");
    let mut ic = Vec::new();
    ic.extend_from_slice(&1u32.to_le_bytes()); // dönüşüm türü
    ic.extend_from_slice(&kimlik);
    let mut v = ((ic.len() + 4) as u32).to_le_bytes().to_vec();
    v.extend_from_slice(&ic);
    v.extend_from_slice(&ad);
    for s in [1u32, 1, 1] {
        v.extend_from_slice(&s.to_le_bytes()); // okuyucu/güncelleyici/yazıcı sürümü
    }
    v.extend_from_slice(&[0u8; 12]); // şifre adı (boş), anahtar boyu
    v.extend_from_slice(&4u32.to_le_bytes());
    v
}

fn ole_yaz(bilgi: &[u8], paket: &[u8]) -> Vec<u8> {
    let mut c = cfb::CompoundFile::create(Cursor::new(Vec::new())).expect("bileşik dosya");
    let yaz = |c: &mut cfb::CompoundFile<Cursor<Vec<u8>>>, ad: &str, veri: &[u8]| {
        let mut s = c.create_stream(ad).expect("akış");
        s.write_all(veri).expect("yazma");
    };
    c.create_storage("/\u{6}DataSpaces").expect("depo");
    yaz(&mut c, "/\u{6}DataSpaces/Version", SURUM);
    yaz(&mut c, "/\u{6}DataSpaces/DataSpaceMap", &veri_alani_haritasi());
    c.create_storage("/\u{6}DataSpaces/DataSpaceInfo").expect("depo");
    yaz(&mut c, "/\u{6}DataSpaces/DataSpaceInfo/StrongEncryptionDataSpace", &guclu_sifreleme_alani());
    c.create_storage("/\u{6}DataSpaces/TransformInfo").expect("depo");
    c.create_storage("/\u{6}DataSpaces/TransformInfo/StrongEncryptionTransform").expect("depo");
    yaz(&mut c, "/\u{6}DataSpaces/TransformInfo/StrongEncryptionTransform/\u{6}Primary", &birincil_donusum());
    yaz(&mut c, "/EncryptionInfo", bilgi);
    yaz(&mut c, "/EncryptedPackage", paket);
    c.flush().expect("yazma");
    c.into_inner().into_inner()
}

// ---------------------------------------------------------------- şifre çözme

fn ozellik<'a>(d: &'a roxmltree::Node, ad: &str) -> Result<&'a str, Hata> {
    d.attribute(ad).ok_or_else(|| bozuk(trf("{} yok", &[&ad])))
}

fn b64(d: &roxmltree::Node, ad: &str) -> Result<Vec<u8>, Hata> {
    B64.decode(ozellik(d, ad)?).map_err(bozuk)
}

pub fn coz(dosya: &[u8], parola: &str) -> Result<Vec<u8>, Hata> {
    let mut c = cfb::CompoundFile::open(Cursor::new(dosya)).map_err(bozuk)?;
    let oku = |c: &mut cfb::CompoundFile<Cursor<&[u8]>>, ad: &str| -> Result<Vec<u8>, Hata> {
        let mut v = Vec::new();
        c.open_stream(ad).map_err(|_| Hata::Desteklenmiyor(trf("{} akışı yok", &[&ad])))?.read_to_end(&mut v).map_err(bozuk)?;
        Ok(v)
    };
    let bilgi = oku(&mut c, "/EncryptionInfo")?;
    let paket = oku(&mut c, "/EncryptedPackage")?;
    if bilgi.len() < 8 || bilgi[0..4] != [4, 0, 4, 0] {
        return Err(Hata::Desteklenmiyor(tr("yalnız Agile (Office 2010 ve sonrası) şifreleme açılır").into()));
    }
    let xml = std::str::from_utf8(&bilgi[8..]).map_err(bozuk)?;
    let doc = roxmltree::Document::parse(xml).map_err(bozuk)?;
    let veri = doc.descendants().find(|n| n.has_tag_name("keyData")).ok_or_else(|| bozuk("keyData yok"))?;
    let butunluk = doc.descendants().find(|n| n.has_tag_name("dataIntegrity"));
    let anahtar = doc
        .descendants()
        .find(|n| n.has_tag_name("encryptedKey") && n.tag_name().namespace() == Some("http://schemas.microsoft.com/office/2006/keyEncryptor/password"))
        .ok_or_else(|| Hata::Desteklenmiyor(tr("parolasız (sertifikalı) şifreleme").into()))?;
    for d in [&veri, &anahtar] {
        let alg = (ozellik(d, "cipherAlgorithm")?, ozellik(d, "hashAlgorithm")?, ozellik(d, "keyBits")?);
        if alg.0 != "AES" || alg.1 != "SHA512" || alg.2 != "256" {
            return Err(Hata::Desteklenmiyor(format!("{} {} {}", alg.0, alg.1, alg.2)));
        }
    }
    let tur: u32 = ozellik(&anahtar, "spinCount")?.parse().map_err(bozuk)?;
    if tur > 10_000_000 {
        return Err(bozuk(tr("tur sayısı çok büyük")));
    }
    let parola_tuzu = b64(&anahtar, "saltValue")?;
    let veri_tuzu = b64(&veri, "saltValue")?;
    if parola_tuzu.len() < 16 || veri_tuzu.len() < 16 {
        return Err(bozuk(tr("tuz kısa")));
    }
    let h = parola_karmasi(parola, &parola_tuzu, tur);
    let blok = |ad: &str, bk: &[u8]| -> Result<Vec<u8>, Hata> {
        let mut v = b64(&anahtar, ad)?;
        if v.len() % 16 != 0 {
            return Err(bozuk(ad));
        }
        cbc_coz(&blok_anahtari(&h, bk), &parola_tuzu, &mut v);
        Ok(v)
    };
    let girdi = blok("encryptedVerifierHashInput", &BK_DOGRULAYICI_GIRDI)?;
    let karma = blok("encryptedVerifierHashValue", &BK_DOGRULAYICI_KARMA)?;
    let tuz_boyu: usize = ozellik(&anahtar, "saltSize")?.parse().map_err(bozuk)?;
    if karma.len() < 64 || sha512(&[&girdi[..tuz_boyu.min(girdi.len())]]) != karma[..64] {
        return Err(Hata::YanlisParola);
    }
    let gizli = blok("encryptedKeyValue", &BK_ANAHTAR)?;
    let gizli = &gizli[..32];

    // Bütünlük (varsa): yanlış ya da kurcalanmış paket açılmaz.
    if let Some(b) = butunluk {
        let mut hk = b64(&b, "encryptedHmacKey")?;
        let mut hd = b64(&b, "encryptedHmacValue")?;
        if hk.len() % 16 != 0 || hd.len() < 64 || hd.len() % 16 != 0 {
            return Err(bozuk("dataIntegrity"));
        }
        cbc_coz(gizli, &iv(&veri_tuzu, &BK_BUTUNLUK_ANAHTAR), &mut hk);
        cbc_coz(gizli, &iv(&veri_tuzu, &BK_BUTUNLUK_DEGER), &mut hd);
        let mut m = <Hmac<Sha512>>::new_from_slice(&hk[..64.min(hk.len())]).map_err(bozuk)?;
        m.update(&paket);
        m.verify_slice(&hd[..64]).map_err(|_| bozuk(tr("bütünlük denetimi tutmadı")))?;
    }

    if paket.len() < 8 {
        return Err(bozuk(tr("paket kısa")));
    }
    let uzunluk = u64::from_le_bytes(paket[..8].try_into().expect("8")) as usize;
    let govde = &paket[8..];
    if uzunluk > govde.len() {
        return Err(bozuk(tr("paket uzunluğu")));
    }
    let mut cikti = Vec::with_capacity(govde.len());
    for (i, parca) in govde.chunks(BOLUM).enumerate() {
        let mut b = parca[..parca.len() / 16 * 16].to_vec();
        cbc_coz(gizli, &iv(&veri_tuzu, &(i as u32).to_le_bytes()), &mut b);
        cikti.extend_from_slice(&b);
    }
    cikti.truncate(uzunluk);
    Ok(cikti)
}

// ---------------------------------------------------------------- belgeyi koru

const BASLANGIC_KODLARI: [u16; 15] = [
    0xE1F0, 0x1D0F, 0xCC9C, 0x84C0, 0x110C, 0x0E10, 0xF1CE, 0x313E, 0x1872, 0xE139, 0xD40F, 0x84F9, 0x280C, 0xA96A, 0x4EC3,
];

const SIFRE_MATRISI: [[u16; 7]; 15] = [
    [0xAEFC, 0x4DD9, 0x9BB2, 0x2745, 0x4E8A, 0x9D14, 0x2A09],
    [0x7B61, 0xF6C2, 0xFDA5, 0xEB6B, 0xC6F7, 0x9DCF, 0x2BBF],
    [0x4563, 0x8AC6, 0x05AD, 0x0B5A, 0x16B4, 0x2D68, 0x5AD0],
    [0x0375, 0x06EA, 0x0DD4, 0x1BA8, 0x3750, 0x6EA0, 0xDD40],
    [0xD849, 0xA0B3, 0x5147, 0xA28E, 0x553D, 0xAA7A, 0x44D5],
    [0x6F45, 0xDE8A, 0xAD35, 0x4A4B, 0x9496, 0x390D, 0x721A],
    [0xEB23, 0xC667, 0x9CEF, 0x29FF, 0x53FE, 0xA7FC, 0x5FD9],
    [0x47D3, 0x8FA6, 0x0F6D, 0x1EDA, 0x3DB4, 0x7B68, 0xF6D0],
    [0xB861, 0x60E3, 0xC1C6, 0x93AD, 0x377B, 0x6EF6, 0xDDEC],
    [0x45A0, 0x8B40, 0x06A1, 0x0D42, 0x1A84, 0x3508, 0x6A10],
    [0xAA51, 0x4483, 0x8906, 0x022D, 0x045A, 0x08B4, 0x1168],
    [0x76B4, 0xED68, 0xCAF1, 0x85C3, 0x1BA7, 0x374E, 0x6E9C],
    [0x3730, 0x6E60, 0xDCC0, 0xA9A1, 0x4363, 0x86C6, 0x1DAD],
    [0x3331, 0x6662, 0xCCC4, 0x89A9, 0x0373, 0x06E6, 0x0DCC],
    [0x1021, 0x2042, 0x4084, 0x8108, 0x1231, 0x2462, 0x48C4],
];

/// Word'ün eski 32 bitlik parola anahtarı (yüksek sözcük | düşük sözcük).
pub fn eski_anahtar(parola: &str) -> u32 {
    let birimler: Vec<u16> = parola.encode_utf16().take(15).collect();
    if birimler.is_empty() {
        return 0;
    }
    // Her karakterin düşük baytı; sıfırsa yüksek baytı.
    let b: Vec<u8> = birimler.iter().map(|c| if c & 0xFF != 0 { (c & 0xFF) as u8 } else { (c >> 8) as u8 }).collect();
    let mut yuksek = BASLANGIC_KODLARI[b.len() - 1];
    for (satir, &c) in (15 - b.len()..).zip(b.iter()) {
        for (bit, x) in SIFRE_MATRISI[satir].iter().enumerate() {
            if c & (1 << bit) != 0 {
                yuksek ^= x;
            }
        }
    }
    let dondur = |v: u16| ((v & 0x4000) >> 14) | ((v << 1) & 0x7FFF);
    let mut dusuk: u16 = 0;
    for &c in b.iter().rev() {
        dusuk = dondur(dusuk) ^ c as u16;
    }
    dusuk = dondur(dusuk) ^ b.len() as u16;
    dusuk ^= 0xCE4B;
    ((yuksek as u32) << 16) | dusuk as u32
}

/// `w:documentProtection` karması (SHA-512, sayaç sonda).
pub fn koruma_karmasi(parola: &str, tuz: &[u8], tur: u32) -> [u8; 64] {
    let k = eski_anahtar(parola).to_le_bytes();
    let metin = format!("{:02X}{:02X}{:02X}{:02X}", k[0], k[1], k[2], k[3]);
    let mut h = sha512(&[tuz, &utf16le(&metin)]);
    for i in 0..tur {
        h = sha512(&[&h, &i.to_le_bytes()]);
    }
    h
}

/// Belge koruması ayarları (`settings.xml`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Koruma {
    /// readOnly, comments, trackedChanges, forms.
    pub tur: String,
    pub karma: Option<Vec<u8>>,
    pub tuz: Option<Vec<u8>>,
    pub tur_sayisi: u32,
    /// cryptAlgorithmSid (14 = SHA-512) ya da algorithmName.
    pub sid: u32,
}

impl Koruma {
    pub fn yeni(tur: &str, parola: &str) -> Koruma {
        if parola.is_empty() {
            return Koruma { tur: tur.into(), ..Default::default() };
        }
        let tuz: [u8; 16] = rastgele();
        let karma = koruma_karmasi(parola, &tuz, TUR);
        Koruma { tur: tur.into(), karma: Some(karma.to_vec()), tuz: Some(tuz.to_vec()), tur_sayisi: TUR, sid: 14 }
    }

    /// Parola doğru mu (parolasız korumada her parola).
    pub fn dogrula(&self, parola: &str) -> bool {
        let (Some(karma), Some(tuz)) = (&self.karma, &self.tuz) else { return true };
        if self.tur_sayisi > 10_000_000 {
            return false;
        }
        match self.sid {
            14 => koruma_karmasi(parola, tuz, self.tur_sayisi)[..] == karma[..],
            // SHA-1 (eski Word): aynı yöntem, SHA-1 ile.
            4 => {
                use sha1::Digest as _;
                let k = eski_anahtar(parola).to_le_bytes();
                let metin = format!("{:02X}{:02X}{:02X}{:02X}", k[0], k[1], k[2], k[3]);
                let mut h: [u8; 20] = {
                    let mut s = sha1::Sha1::new();
                    s.update(tuz);
                    s.update(utf16le(&metin));
                    s.finalize().into()
                };
                for i in 0..self.tur_sayisi {
                    let mut s = sha1::Sha1::new();
                    s.update(h);
                    s.update(i.to_le_bytes());
                    h = s.finalize().into();
                }
                h[..] == karma[..]
            }
            _ => false,
        }
    }

    pub fn xml(&self) -> String {
        let mut x = format!(r#"<w:documentProtection w:edit="{}" w:enforcement="1""#, self.tur);
        if let (Some(k), Some(t)) = (&self.karma, &self.tuz) {
            x.push_str(&format!(
                r#" w:cryptProviderType="rsaAES" w:cryptAlgorithmClass="hash" w:cryptAlgorithmType="typeAny" w:cryptAlgorithmSid="{}" w:cryptSpinCount="{}" w:hash="{}" w:salt="{}""#,
                self.sid,
                self.tur_sayisi,
                B64.encode(k),
                B64.encode(t)
            ));
        }
        x.push_str("/>");
        x
    }

    /// `w:documentProtection` öğesinden (zorlanmıyorsa `None`).
    pub fn oku(n: &roxmltree::Node) -> Option<Koruma> {
        let w = |ad: &str| n.attributes().find(|a| a.name() == ad).map(|a| a.value());
        if !matches!(w("enforcement"), Some("1" | "true" | "on")) {
            return None;
        }
        let sid = match (w("cryptAlgorithmSid"), w("algorithmName")) {
            (Some(s), _) => s.parse().unwrap_or(0),
            (None, Some("SHA-512")) => 14,
            (None, Some("SHA-1")) => 4,
            _ => 0,
        };
        Some(Koruma {
            tur: w("edit").unwrap_or("readOnly").to_string(),
            karma: w("hash").or(w("hashValue")).and_then(|v| B64.decode(v).ok()),
            tuz: w("salt").or(w("saltValue")).and_then(|v| B64.decode(v).ok()),
            tur_sayisi: w("cryptSpinCount").or(w("spinCount")).and_then(|v| v.parse().ok()).unwrap_or(0),
            sid,
        })
    }
}

#[cfg(test)]
mod testler {
    use super::*;

    #[test]
    fn eski_anahtar_spesifikasyon_ornegi() {
        // ECMA-376 / POI: "Example" → 0x64CEED7E.
        assert_eq!(eski_anahtar("Example"), 0x64CEED7E);
        assert_eq!(eski_anahtar(""), 0);
    }

    #[test]
    fn koruma_karmasi_dogrulanir() {
        let k = Koruma::yeni("readOnly", "gizli123");
        assert!(k.dogrula("gizli123"));
        assert!(!k.dogrula("gizli124"));
        let x = k.xml();
        let metin = format!(r#"<w:settings xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">{x}</w:settings>"#);
        let d = roxmltree::Document::parse(&metin).unwrap();
        let geri = Koruma::oku(&d.root_element().first_element_child().unwrap()).unwrap();
        assert_eq!(geri, k);
        assert!(Koruma::yeni("forms", "").dogrula("ne olursa"));
    }

    #[test]
    fn sifrele_coz_gidis_donus() {
        let veri: Vec<u8> = (0..10_000u32).map(|i| (i * 7 % 251) as u8).collect();
        let s = sifrele(&veri, "Parola-ğüşİ");
        assert!(sifreli_mi(&s));
        assert_eq!(coz(&s, "Parola-ğüşİ").unwrap(), veri);
        assert_eq!(coz(&s, "parola-ğüşİ"), Err(Hata::YanlisParola));
    }
}

/// Dış araçla çapraz deneme (elle): `YAZIT_SIFRE_GIRDI` dosyasını şifreleyip
/// `YAZIT_SIFRE_CIKTI`ya yazar; `YAZIT_SIFRE_COZ` verilirse onu çözer.
#[cfg(test)]
#[test]
#[ignore]
fn capraz_deneme() {
    if let (Ok(g), Ok(c)) = (std::env::var("YAZIT_SIFRE_GIRDI"), std::env::var("YAZIT_SIFRE_CIKTI")) {
        std::fs::write(c, sifrele(&std::fs::read(g).unwrap(), "Deneme-123")).unwrap();
    }
    if let (Ok(z), Ok(c)) = (std::env::var("YAZIT_SIFRE_COZ"), std::env::var("YAZIT_SIFRE_COZULEN")) {
        std::fs::write(c, coz(&std::fs::read(z).unwrap(), "Deneme-123").unwrap()).unwrap();
    }
}
