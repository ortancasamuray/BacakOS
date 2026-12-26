//! UYAP evrakının e-imzası (`sign.sgn`): `content.xml` üzerinde ayrık PKCS#7/CMS
//! imzalarının denetlenmesi (CAdES-BES; paralel ve seri imza).
//!
//! Bir imza ancak şunların hepsi tutarsa geçerlidir: içeriğin özeti, imzanın kendisi,
//! imzalayan sertifikanın Kamu SM alt kökünce verilmiş olması, sertifikanın imza tarihinde
//! süresi içinde ve imza yetkili olması. İmza tarihi imzalayanın beyanıdır (zaman damgası
//! değildir). İptal durumu ağ gerektirdiği için ayrıca istenir (`iptal_denetle`).

mod der;

use bacak_sdk::dil::{tr, trf};
use chrono::{DateTime, Local, Utc};
use der::{dizi, Oge};
use ring::{digest, signature};

/// Kişilere nitelikli sertifika veren Kamu SM alt kökleri (NESHS sürüm 5, 6, 7);
/// https://sertifikalar.kamusm.gov.tr/nes/ adresinden, kökleriyle doğrulanarak alındı.
const GUVENILEN: [&[u8]; 3] = [include_bytes!("neshs-v5.der"), include_bytes!("neshs-v6.der"), include_bytes!("neshs-v7.der")];

// Nesne kimliklerinin DER içerikleri.
const IMZALI_VERI: &[u8] = &[0x2a, 0x86, 0x48, 0x86, 0xf7, 0x0d, 1, 7, 2];
const O_ICERIK_TURU: &[u8] = &[0x2a, 0x86, 0x48, 0x86, 0xf7, 0x0d, 1, 9, 3];
const O_OZET: &[u8] = &[0x2a, 0x86, 0x48, 0x86, 0xf7, 0x0d, 1, 9, 4];
const O_TARIH: &[u8] = &[0x2a, 0x86, 0x48, 0x86, 0xf7, 0x0d, 1, 9, 5];
const O_SERI_IMZA: &[u8] = &[0x2a, 0x86, 0x48, 0x86, 0xf7, 0x0d, 1, 9, 6];
const O_SERTIFIKA_V2: &[u8] = &[0x2a, 0x86, 0x48, 0x86, 0xf7, 0x0d, 1, 9, 16, 2, 47];
const SHA2: &[u8] = &[0x60, 0x86, 0x48, 1, 0x65, 3, 4, 2]; // + 1: 256, 2: 384, 3: 512
const RSA: &[u8] = &[0x2a, 0x86, 0x48, 0x86, 0xf7, 0x0d, 1, 1]; // + 1: yalın, 11/12/13: SHA-256/384/512
const ECDSA_SHA2: &[u8] = &[0x2a, 0x86, 0x48, 0xce, 0x3d, 4, 3]; // + 2/3/4
const EC_ANAHTAR: &[u8] = &[0x2a, 0x86, 0x48, 0xce, 0x3d, 2, 1];
const P256: &[u8] = &[0x2a, 0x86, 0x48, 0xce, 0x3d, 3, 1, 7];
const P384: &[u8] = &[0x2b, 0x81, 4, 0, 0x22];
const AD: &[u8] = &[0x55, 4, 3];

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Sonuc {
    Gecerli,
    /// İmza içerikle tutuyor ama sertifikaya güvenilemiyor ya da denetim tamamlanamıyor.
    Belirsiz(String),
    Gecersiz(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Iptal {
    Denetlenmedi,
    /// İptal listesinde yok (listenin tarihi).
    Yok(DateTime<Utc>),
    Var(DateTime<Utc>),
    Hata(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Imza {
    pub ad: String,
    pub veren: String,
    pub tarih: Option<DateTime<Utc>>,
    pub sonuc: Sonuc,
    pub iptal: Iptal,
    /// Başka bir imzayı onaylayan (seri) imza.
    pub seri: bool,
    sertifika: Vec<u8>,
}

impl Imza {
    fn hatali(neden: impl Into<String>) -> Self {
        Imza { ad: tr("Bilinmeyen").into(), veren: String::new(), tarih: None, sonuc: Sonuc::Gecersiz(neden.into()), iptal: Iptal::Denetlenmedi, seri: false, sertifika: Vec::new() }
    }

    pub fn gecerli(&self) -> bool {
        self.sonuc == Sonuc::Gecerli && !matches!(self.iptal, Iptal::Var(t) if self.tarih.is_none_or(|i| i >= t))
    }

    /// Ayrıntı penceresindeki satırlar.
    pub fn ayrinti(&self) -> String {
        let mut s = format!("{}{}", self.ad, if self.seri { tr(" (seri imza)") } else { "" });
        s += &match &self.sonuc {
            Sonuc::Gecerli if self.gecerli() => tr("\n  Geçerli: evrak imzadan sonra değişmemiş.").to_string(),
            Sonuc::Gecerli => tr("\n  GEÇERSİZ: sertifika imzadan önce iptal edilmiş.").to_string(),
            Sonuc::Belirsiz(n) => trf("\n  Kesinleşmedi: {}.", &[&n]),
            Sonuc::Gecersiz(n) => trf("\n  GEÇERSİZ: {}.", &[&n]),
        };
        if let Some(t) = self.tarih {
            s += &trf("\n  İmza tarihi (imzalayanın beyanı): {}", &[&yaz(t)]);
        }
        if !self.veren.is_empty() {
            s += &trf("\n  Sertifikayı veren: {}", &[&self.veren]);
        }
        if self.sonuc == Sonuc::Gecerli {
            s += &match &self.iptal {
                Iptal::Denetlenmedi => tr("\n  İptal durumu: denetlenmedi").to_string(),
                Iptal::Yok(t) => trf("\n  İptal durumu: iptal edilmemiş (liste: {})", &[&yaz(*t)]),
                Iptal::Var(t) if self.gecerli() => trf("\n  İptal durumu: {} tarihinde, imzadan sonra iptal edilmiş", &[&yaz(*t)]),
                Iptal::Var(t) => trf("\n  İptal durumu: {} tarihinde iptal edilmiş", &[&yaz(*t)]),
                Iptal::Hata(n) => trf("\n  İptal durumu: denetlenemedi ({})", &[&n]),
            };
        }
        s
    }
}

fn yaz(t: DateTime<Utc>) -> String {
    t.with_timezone(&Local).format("%d.%m.%Y %H:%M").to_string()
}

/// Bütün imzaların tek satırlık özeti.
pub fn ozet(v: &[Imza]) -> String {
    let adlar = |f: &dyn Fn(&Imza) -> bool| v.iter().filter(|i| f(i)).map(|i| i.ad.as_str()).collect::<Vec<_>>().join(", ");
    if v.iter().any(gecersiz) {
        trf("E-İMZA GEÇERSİZ: {}", &[&adlar(&gecersiz)])
    } else if v.iter().all(Imza::gecerli) {
        trf("E-imza geçerli: {}", &[&(adlar(&|_| true))])
    } else {
        trf("E-imza kesinleşmedi: {}", &[&(adlar(&|i| !i.gecerli()))])
    }
}

pub fn gecersiz(i: &Imza) -> bool {
    !i.gecerli() && !matches!(i.sonuc, Sonuc::Belirsiz(_))
}

// ---------------------------------------------------------------- sertifika

/// Kimlik, kritik mi, içerik.
type Uzanti<'a> = (&'a [u8], bool, &'a [u8]);

struct Sertifika<'a> {
    tam: &'a [u8],
    tbs: &'a [u8],
    seri: &'a [u8],
    veren: Oge<'a>,
    konu: Oge<'a>,
    bas: DateTime<Utc>,
    son: DateTime<Utc>,
    anahtar: Oge<'a>,
    imza_turu: &'a [u8],
    imza: &'a [u8],
    uzantilar: Vec<Uzanti<'a>>,
}

impl<'a> Sertifika<'a> {
    fn oku(tam: &'a [u8]) -> Option<Self> {
        let c = dizi(der::tek(tam)?.icerik(0x30)?)?;
        let [tbs, tur, imza] = c.as_slice() else { return None };
        let mut t = dizi(tbs.icerik(0x30)?)?.into_iter().peekable();
        t.next_if(|o| o.etiket == 0xa0);
        let seri = t.next()?.icerik(2)?;
        if t.next()?.tam != tur.tam {
            return None;
        }
        let veren = t.next()?;
        let sure = dizi(t.next()?.icerik(0x30)?)?;
        let [bas, son] = sure.as_slice() else { return None };
        let (konu, anahtar) = (t.next()?, t.next()?);
        let uzantilar = match t.find(|o| o.etiket == 0xa3) {
            Some(u) => uzantilar(u.ic)?,
            None => Vec::new(),
        };
        Some(Sertifika {
            tam,
            tbs: tbs.tam,
            seri,
            veren,
            konu,
            bas: bas.zaman()?,
            son: son.zaman()?,
            anahtar,
            imza_turu: dizi(tur.icerik(0x30)?)?.first()?.icerik(6)?,
            imza: imza.bitler()?,
            uzantilar,
        })
    }

    fn uzanti(&self, son: u8) -> Option<&'a [u8]> {
        self.uzantilar.iter().find(|(k, _, _)| *k == [0x55, 0x1d, son]).map(|u| u.2)
    }

    /// Anahtar kullanımı bitleri (ilk sekizi; 0x80 sayısal imza, 0x40 inkâr edilemezlik).
    fn kullanim(&self) -> u8 {
        self.uzanti(15).and_then(|u| der::tek(u)?.bit_alani()).unwrap_or(0)
    }

    fn makam_mi(&self) -> bool {
        (|| Some(dizi(der::tek(self.uzanti(19)?)?.icerik(0x30)?)?.first()?.icerik(1)?.first()? != &0))().unwrap_or(false)
    }

    fn suresi_icinde(&self, t: DateTime<Utc>) -> bool {
        self.bas <= t && t <= self.son
    }

    /// Anlamadığımız kritik uzantı varsa sertifikaya güvenilmez (RFC 5280).
    fn yabanci_kritik(&self) -> bool {
        self.uzantilar.iter().any(|(k, kritik, _)| *kritik && !matches!(k, [0x55, 0x1d, 14 | 15 | 17 | 19 | 31 | 32 | 35 | 37]))
    }

    /// İptal listesinin adresi.
    fn liste_adresi(&self) -> Option<String> {
        let mut v = vec![der::tek(self.uzanti(31)?)?];
        while let Some(o) = v.pop() {
            if o.etiket == 0x86 {
                let a = std::str::from_utf8(o.ic).ok()?;
                if a.starts_with("http://") || a.starts_with("https://") {
                    return Some(a.to_string());
                }
            } else if o.etiket & 0x20 != 0 {
                v.extend(dizi(o.ic)?.into_iter().rev());
            }
        }
        None
    }
}

fn uzantilar(ic: &[u8]) -> Option<Vec<Uzanti<'_>>> {
    dizi(der::tek(ic)?.icerik(0x30)?)?
        .into_iter()
        .map(|u| {
            let p = dizi(u.icerik(0x30)?)?;
            let kritik = p.len() == 3 && p[1].icerik(1)?.first()? != &0;
            Some((p.first()?.icerik(6)?, kritik, p.last()?.icerik(4)?))
        })
        .collect()
}

/// Adın içindeki "CN" (ortak ad).
fn ortak_ad(ad: &Oge) -> Option<String> {
    dizi(ad.ic)?.into_iter().rev().find_map(|kume| {
        dizi(kume.ic)?.into_iter().find_map(|c| {
            let p = dizi(c.ic)?;
            (p.first()?.icerik(6)? == AD).then(|| p.get(1)?.metin())?
        })
    })
}

// ---------------------------------------------------------------- özet ve imza

fn ozet_turu(kimlik: &[u8]) -> Option<&'static digest::Algorithm> {
    match kimlik.strip_prefix(SHA2)? {
        [1] => Some(&digest::SHA256),
        [2] => Some(&digest::SHA384),
        [3] => Some(&digest::SHA512),
        _ => None,
    }
}

/// İmza tutuyor mu; `Err`: algoritma desteklenmiyor.
fn imza_tutuyor(anahtar: &Oge, tur: &[u8], ozet: Option<&'static digest::Algorithm>, veri: &[u8], imza: &[u8]) -> Result<bool, ()> {
    use signature::*;
    let p = anahtar.icerik(0x30).and_then(dizi).ok_or(())?;
    let [alg, bitler] = p.as_slice() else { return Err(()) };
    let alg = alg.icerik(0x30).and_then(dizi).ok_or(())?;
    let kimlik = alg.first().and_then(|o| o.icerik(6)).ok_or(())?;
    let egri = alg.get(1).and_then(|o| o.icerik(6)).unwrap_or(&[]);
    let dogrulayici: &dyn VerificationAlgorithm = if let Some([son]) = tur.strip_prefix(ECDSA_SHA2) {
        if kimlik != EC_ANAHTAR {
            return Err(());
        }
        match (son, egri) {
            (2, P256) => &ECDSA_P256_SHA256_ASN1,
            (3, P256) => &ECDSA_P256_SHA384_ASN1,
            (2, P384) => &ECDSA_P384_SHA256_ASN1,
            (3, P384) => &ECDSA_P384_SHA384_ASN1,
            _ => return Err(()),
        }
    } else if let Some([son]) = tur.strip_prefix(RSA) {
        if kimlik.strip_prefix(RSA) != Some(&[1]) {
            return Err(());
        }
        let boy = match son {
            1 => ozet.map(|o| o.output_len()),
            11 => Some(32),
            12 => Some(48),
            13 => Some(64),
            _ => None,
        };
        match boy {
            Some(32) => &RSA_PKCS1_2048_8192_SHA256,
            Some(48) => &RSA_PKCS1_2048_8192_SHA384,
            Some(64) => &RSA_PKCS1_2048_8192_SHA512,
            _ => return Err(()),
        }
    } else {
        return Err(());
    };
    Ok(UnparsedPublicKey::new(dogrulayici, bitler.bitler().ok_or(())?).verify(veri, imza).is_ok())
}

// ---------------------------------------------------------------- CMS

/// `sign.sgn` içindeki bütün imzaları `icerik` (content.xml) için denetler.
pub fn dogrula(sgn: &[u8], icerik: &[u8]) -> Vec<Imza> {
    dogrula_koklerle(sgn, icerik, &GUVENILEN)
}

fn dogrula_koklerle(sgn: &[u8], icerik: &[u8], guvenilen: &[&[u8]]) -> Vec<Imza> {
    let v = cms(sgn, icerik, guvenilen).unwrap_or_else(|| vec![Imza::hatali(tr("imza dosyası okunamadı"))]);
    if v.is_empty() {
        return vec![Imza::hatali(tr("imza dosyasında imza yok"))];
    }
    v
}

fn cms(sgn: &[u8], icerik: &[u8], guvenilen: &[&[u8]]) -> Option<Vec<Imza>> {
    let bilgi = dizi(der::ilk(sgn)?.icerik(0x30)?)?;
    if bilgi.first()?.icerik(6)? != IMZALI_VERI {
        return None;
    }
    let alanlar = dizi(der::ilk(bilgi.get(1)?.icerik(0xa0)?)?.icerik(0x30)?)?;
    // sürüm, özet türleri, içerik, [sertifikalar], [iptal listeleri], imzalar
    let zarf = dizi(alanlar.get(2)?.icerik(0x30)?)?;
    let tur = zarf.first()?.icerik(6)?;
    if let Some(ic) = zarf.get(1) {
        if der::ilk(ic.icerik(0xa0)?)?.baytlar()? != icerik {
            return Some(vec![Imza::hatali(tr("imzalanan içerik gösterilen evraktan farklı"))]);
        }
    }
    let sertifikalar: Vec<Sertifika> = match alanlar.iter().skip(3).find(|o| o.etiket == 0xa0) {
        Some(s) => dizi(s.ic)?.iter().filter_map(|o| Sertifika::oku(o.tam)).collect(),
        None => Vec::new(),
    };
    let mut cikti = Vec::new();
    for i in dizi(alanlar.get(3..)?.last()?.icerik(0x31)?)? {
        imzalayan(&i, icerik, Some(tur), &sertifikalar, guvenilen, 0, &mut cikti);
    }
    Some(cikti)
}

/// Bir imzayı ve onu onaylayan seri imzaları denetler.
fn imzalayan(o: &Oge, veri: &[u8], tur: Option<&[u8]>, sertifikalar: &[Sertifika], guvenilen: &[&[u8]], derinlik: u8, cikti: &mut Vec<Imza>) {
    let Some((mut i, deger, ek)) = tek_imza(o, veri, tur, sertifikalar, guvenilen) else {
        cikti.push(Imza::hatali(tr("imza kaydı okunamadı")));
        return;
    };
    i.seri = derinlik > 0;
    cikti.push(i);
    let Some(ek) = ek.and_then(|e| dizi(e.ic)) else { return };
    for e in ek {
        let Some(p) = dizi(e.ic) else { continue };
        if p.first().and_then(|k| k.icerik(6)) != Some(O_SERI_IMZA) {
            continue;
        }
        for s in p.get(1).and_then(|k| dizi(k.ic)).unwrap_or_default() {
            if derinlik >= 8 {
                cikti.push(Imza::hatali(tr("çok fazla iç içe imza")));
                return;
            }
            imzalayan(&s, deger, None, sertifikalar, guvenilen, derinlik + 1, cikti);
        }
    }
}

type TekImza<'a> = (Imza, &'a [u8], Option<Oge<'a>>);

/// `tur`: imzalanan içeriğin türü (seri imzada yok).
fn tek_imza<'a>(o: &Oge<'a>, veri: &[u8], tur: Option<&[u8]>, sertifikalar: &[Sertifika], guvenilen: &[&[u8]]) -> Option<TekImza<'a>> {
    let mut a = dizi(o.icerik(0x30)?)?.into_iter().peekable();
    a.next()?;
    let kim = a.next()?;
    let ozet_kimligi = dizi(a.next()?.icerik(0x30)?)?.first()?.icerik(6)?;
    let ozet = ozet_turu(ozet_kimligi);
    let nitelik = a.next_if(|o| o.etiket == 0xa0);
    let imza_turu = dizi(a.next()?.icerik(0x30)?)?.first()?.icerik(6)?;
    let deger = a.next()?.icerik(4)?;
    let ek = a.next_if(|o| o.etiket == 0xa1);

    let nitelikler: Vec<(&[u8], Oge)> = match &nitelik {
        Some(n) => dizi(n.ic)?
            .into_iter()
            .map(|n| {
                let p = dizi(n.icerik(0x30)?)?;
                Some((p.first()?.icerik(6)?, p.get(1)?.clone()))
            })
            .collect::<Option<_>>()?,
        None => Vec::new(),
    };
    // Aynı nitelik iki kez ya da birden çok değerle verilirse hangisinin geçerli olduğu belirsizdir.
    let bul = |k: &[u8]| {
        let mut v = nitelikler.iter().filter(|(n, _)| *n == k);
        let o = v.next()?;
        v.next().is_none().then(|| der::tek(o.1.icerik(0x31)?))?
    };
    let tarih = bul(O_TARIH).and_then(|o| o.zaman());

    let sertifika = match kim.etiket {
        0x30 => {
            let p = dizi(kim.ic)?;
            let (veren, seri) = (p.first()?.tam, p.get(1)?.icerik(2)?);
            sertifikalar.iter().find(|s| s.veren.tam == veren && s.seri == seri)
        }
        0x80 => sertifikalar.iter().find(|s| s.uzanti(14).and_then(|u| der::tek(u)?.icerik(4)) == Some(kim.ic)),
        _ => None,
    };
    let mut i = Imza { sonuc: Sonuc::Gecerli, tarih, ..Imza::hatali("") };
    let Some(s) = sertifika else {
        i.sonuc = Sonuc::Belirsiz(tr("imzalayanın sertifikası evrakta yok").into());
        return Some((i, deger, ek));
    };
    i.ad = ortak_ad(&s.konu).unwrap_or(i.ad);
    i.veren = ortak_ad(&s.veren).unwrap_or_default();
    i.sertifika = s.tam.to_vec();
    i.sonuc = (|| {
        let gecersiz = |n: &str| Sonuc::Gecersiz(n.into());
        let belirsiz = |n: &str| Sonuc::Belirsiz(n.into());
        let Some(ozet) = ozet else { return belirsiz(tr("imzanın özet algoritması desteklenmiyor")) };
        let imzalanan = match &nitelik {
            Some(n) => {
                if bul(O_OZET).and_then(|o| o.icerik(4)) != Some(digest::digest(ozet, veri).as_ref()) {
                    return gecersiz(tr("evrak imzadan sonra değiştirilmiş"));
                }
                if tur.is_some() && bul(O_ICERIK_TURU).and_then(|o| o.icerik(6)) != tur {
                    return gecersiz(tr("içerik türü imzadakinden farklı"));
                }
                // İmza, niteliklerin SET etiketli hâli üzerindedir.
                let mut v = n.tam.to_vec();
                v[0] = 0x31;
                v
            }
            None => veri.to_vec(),
        };
        match imza_tutuyor(&s.anahtar, imza_turu, Some(ozet), &imzalanan, deger) {
            Err(()) => return belirsiz(tr("imza algoritması desteklenmiyor")),
            Ok(false) => return gecersiz(tr("imza, evrak ve sertifikayla tutmuyor")),
            Ok(true) => {}
        }
        // İmzalı sertifika özeti varsa bu sertifikanınki olmalı (sertifika değiştirme).
        if nitelikler.iter().any(|(k, _)| *k == O_SERTIFIKA_V2) && !bul(O_SERTIFIKA_V2).is_some_and(|o| sertifika_ozeti_tutuyor(&o, s.tam)) {
            return gecersiz(tr("imzada başka bir sertifika belirtilmiş"));
        }
        guven(s, tarih, guvenilen)
    })();
    Some((i, deger, ek))
}

/// SigningCertificateV2'deki ilk sertifika özeti.
fn sertifika_ozeti_tutuyor(o: &Oge, sertifika: &[u8]) -> bool {
    (|| {
        let kimlikler = dizi(dizi(o.icerik(0x30)?)?.first()?.icerik(0x30)?)?;
        let k = dizi(kimlikler.first()?.icerik(0x30)?)?;
        let (tur, ozet) = match k.first()?.etiket {
            0x30 => (ozet_turu(dizi(k[0].ic)?.first()?.icerik(6)?)?, k.get(1)?.icerik(4)?),
            _ => (&digest::SHA256, k[0].icerik(4)?),
        };
        Some(digest::digest(tur, sertifika).as_ref() == ozet)
    })()
    .unwrap_or(false)
}

fn veren_bul<'a>(s: &Sertifika, guvenilen: &[&'a [u8]]) -> Option<Sertifika<'a>> {
    guvenilen
        .iter()
        .filter_map(|g| Sertifika::oku(g))
        .find(|g| g.konu.tam == s.veren.tam && imza_tutuyor(&g.anahtar, s.imza_turu, None, s.tbs, s.imza) == Ok(true))
}

fn guven(s: &Sertifika, tarih: Option<DateTime<Utc>>, guvenilen: &[&[u8]]) -> Sonuc {
    let belirsiz = |n: &str| Sonuc::Belirsiz(n.into());
    let Some(makam) = veren_bul(s, guvenilen) else {
        return belirsiz(tr("evrak imzayla tutuyor ama sertifikayı veren makam Yazıt'ta tanımlı değil, imzalayanın kimliği doğrulanamadı"));
    };
    if s.makam_mi() || s.yabanci_kritik() || s.kullanim() & 0xc0 == 0 {
        return Sonuc::Gecersiz(tr("sertifika imza atmaya yetkili değil").into());
    }
    let Some(t) = tarih else { return belirsiz(tr("imza tarihi yok, sertifikanın o gün geçerli olduğu bilinemiyor")) };
    if t > Utc::now() + chrono::Duration::days(1) {
        return Sonuc::Gecersiz(tr("imza tarihi gelecekte").into());
    }
    if !s.suresi_icinde(t) || !makam.suresi_icinde(t) {
        return Sonuc::Gecersiz(tr("sertifika imza tarihinde geçerli değilmiş").into());
    }
    Sonuc::Gecerli
}

// ---------------------------------------------------------------- iptal listesi

/// Geçerli imzaların sertifikalarını makamın iptal listesinden denetler (ağ kullanır).
pub fn iptal_denetle(v: &mut [Imza], indir: impl Fn(&str) -> Result<Vec<u8>, String>) {
    iptal_koklerle(v, indir, &GUVENILEN, Utc::now());
}

fn iptal_koklerle(v: &mut [Imza], indir: impl Fn(&str) -> Result<Vec<u8>, String>, guvenilen: &[&[u8]], simdi: DateTime<Utc>) {
    let mut listeler: Vec<(String, Result<Vec<u8>, String>)> = Vec::new();
    for i in v.iter_mut().filter(|i| i.sonuc == Sonuc::Gecerli) {
        let Some(s) = Sertifika::oku(&i.sertifika) else { continue };
        let Some(adres) = s.liste_adresi() else {
            i.iptal = Iptal::Hata(tr("sertifikada iptal listesinin adresi yok").into());
            continue;
        };
        if !listeler.iter().any(|l| l.0 == adres) {
            listeler.push((adres.clone(), indir(&adres)));
        }
        let liste = &listeler.iter().find(|l| l.0 == adres).expect("az önce eklendi").1;
        i.iptal = match liste {
            Err(e) => Iptal::Hata(e.clone()),
            Ok(l) => listede(&s, l, guvenilen, simdi).unwrap_or_else(|n| Iptal::Hata(n.into())),
        };
    }
}

fn listede(s: &Sertifika, liste: &[u8], guvenilen: &[&[u8]], simdi: DateTime<Utc>) -> Result<Iptal, &'static str> {
    let makam = veren_bul(s, guvenilen).ok_or(tr("sertifikayı veren tanınmıyor"))?;
    let (bas, son, iptaller) = (|| {
        let c = dizi(der::tek(liste)?.icerik(0x30)?)?;
        let [tbs, tur, imza] = c.as_slice() else { return None };
        let kimlik = dizi(tur.icerik(0x30)?)?.first()?.icerik(6)?;
        if imza_tutuyor(&makam.anahtar, kimlik, None, tbs.tam, imza.bitler()?) != Ok(true) {
            return None;
        }
        let mut t = dizi(tbs.icerik(0x30)?)?.into_iter().peekable();
        t.next_if(|o| o.etiket == 2);
        t.next()?;
        if t.next()?.tam != makam.konu.tam {
            return None;
        }
        let (bas, son) = (t.next()?.zaman()?, t.next()?.zaman()?);
        let iptaller = t.next_if(|o| o.etiket == 0x30);
        // Kritik uzantı: liste kısmi ya da dolaylı olabilir.
        if let Some(u) = t.next() {
            if uzantilar(u.icerik(0xa0)?)?.iter().any(|u| u.1) {
                return None;
            }
        }
        Some((bas, son, iptaller))
    })()
    .ok_or(tr("iptal listesi doğrulanamadı"))?;
    if son < simdi {
        return Err(tr("iptal listesinin süresi dolmuş"));
    }
    for k in iptaller.and_then(|i| dizi(i.ic)).unwrap_or_default() {
        let p = dizi(k.ic).ok_or(tr("iptal listesi okunamadı"))?;
        if p.first().and_then(|o| o.icerik(2)) == Some(s.seri) {
            return p.get(1).and_then(|o| o.zaman()).map(Iptal::Var).ok_or(tr("iptal listesi okunamadı"));
        }
    }
    if s.son < bas {
        // Süresi dolan sertifikalar listeden çıkarılır: listede olmaması bir şey göstermez.
        return Err(tr("sertifikanın süresi dolmuş, artık listede tutulmuyor"));
    }
    Ok(Iptal::Yok(bas))
}

#[cfg(test)]
mod testler;
