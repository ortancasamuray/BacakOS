//! Dosya biçimine göre açma/kaydetme.

use bacak_sdk::dil::{tr, trf};
use std::fs::File;
use std::io::{Cursor, Write};
use std::path::{Path, PathBuf};

use crate::belge::Belge;
use crate::{docx, eimza, kuantum, odt, odt_sifre, ofis_sifre, udf};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Bicim {
    Docx,
    Odt,
    Metin,
    /// UYAP evrakı: yalnız açılır.
    Udf,
}

impl Bicim {
    pub fn yoldan(yol: &Path) -> Bicim {
        match yol.extension().and_then(|e| e.to_str()).map(str::to_lowercase).as_deref() {
            Some("txt" | "text" | "md") => Bicim::Metin,
            Some("odt") => Bicim::Odt,
            Some("udf") => Bicim::Udf,
            _ => Bicim::Docx,
        }
    }
}

/// Kaydederken uygulanacak şifreleme.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum Sifre {
    #[default]
    Yok,
    /// Word uyumlu parola şifrelemesi (Agile, AES-256).
    Parola(String),
    /// Kişiye özel, kuantum dayanıklı (ML-KEM-768 + X25519).
    Kisiler(Vec<kuantum::AcikAnahtar>),
}

pub struct Acilis {
    pub belge: Belge,
    pub sifre: Sifre,
    /// Kişiye özel belgede anahtarı bende olmayan alıcılar.
    pub eksik_alicilar: Vec<String>,
    pub imza: Option<kuantum::ImzaDurumu>,
    /// UYAP evrakının e-imzaları (`sign.sgn`).
    pub eimza: Vec<eimza::Imza>,
    /// Açılınca gösterilecek ileti (UYAP evrakı).
    pub bilgi: Option<String>,
}

#[derive(Debug)]
pub enum AcHata {
    /// Belge parolayla şifreli; parola sorulmalı.
    ParolaGerekli,
    YanlisParola,
    Diger(String),
}

impl std::fmt::Display for AcHata {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            AcHata::ParolaGerekli => f.write_str(tr("Belge parolayla şifreli.")),
            AcHata::YanlisParola => f.write_str(tr("Parola yanlış.")),
            AcHata::Diger(e) => write!(f, "{e}"),
        }
    }
}

pub fn ac(yol: &Path, parola: Option<&str>) -> Result<Acilis, AcHata> {
    let hata = |e: &dyn std::fmt::Display| AcHata::Diger(trf("{} açılamadı: {}", &[&ad(yol), &e]));
    let bayt = std::fs::read(yol).map_err(|e| hata(&e))?;
    let duz = |belge| Acilis { belge, sifre: Sifre::Yok, eksik_alicilar: Vec::new(), imza: None, eimza: Vec::new(), bilgi: None };
    if Bicim::yoldan(yol) == Bicim::Metin && !ofis_sifre::sifreli_mi(&bayt) && !kuantum::kisiye_ozel_mi(&bayt) {
        return Ok(duz(Belge::duz_metinden(&String::from_utf8_lossy(&bayt))));
    }
    let (paket, sifre, eksik) = if ofis_sifre::sifreli_mi(&bayt) {
        let Some(p) = parola else { return Err(AcHata::ParolaGerekli) };
        match ofis_sifre::coz(&bayt, p) {
            Ok(paket) => (paket, Sifre::Parola(p.to_string()), Vec::new()),
            Err(ofis_sifre::Hata::YanlisParola) => return Err(AcHata::YanlisParola),
            Err(e) => return Err(hata(&e)),
        }
    } else if kuantum::kisiye_ozel_mi(&bayt) {
        let ben = kuantum::kendi_anahtarim().ok_or_else(|| hata(&kuantum::Hata::AnahtarYok))?;
        let paket = kuantum::coz(&bayt, &ben).map_err(|e| hata(&e))?;
        // Yeniden kaydederken aynı alıcılara şifrelenir (anahtarı bende olanlar).
        let bilinen: Vec<kuantum::AcikAnahtar> = std::iter::once(ben.acik()).chain(kuantum::kisiler()).collect();
        let (mut alicilar, mut eksik) = (Vec::new(), Vec::new());
        for (iz, ad, yazili) in kuantum::alicilar(&bayt).map_err(|e| hata(&e))? {
            match bilinen.iter().find(|k| k.parmak_izi().replace(' ', "") == iz).cloned().or(yazili) {
                Some(k) if !alicilar.contains(&k) => alicilar.push(k),
                Some(_) => {}
                None => eksik.push(ad),
            }
        }
        (paket, Sifre::Kisiler(alicilar), eksik)
    } else if odt_sifre::sifreli_mi(&bayt) {
        let Some(p) = parola else { return Err(AcHata::ParolaGerekli) };
        match odt_sifre::coz(&bayt, p) {
            Ok(paket) => (paket, Sifre::Parola(p.to_string()), Vec::new()),
            Err(odt_sifre::Hata::YanlisParola) => return Err(AcHata::YanlisParola),
            Err(e) => return Err(hata(&e)),
        }
    } else {
        (bayt, Sifre::Yok, Vec::new())
    };
    // Biçim içerikten anlaşılır (uzantı yanıltıcı olabilir).
    if odt::odt_mi(&paket) {
        let belge = odt::oku(Cursor::new(paket)).map_err(|e| hata(&e))?;
        return Ok(Acilis { belge, sifre, eksik_alicilar: eksik, imza: None, eimza: Vec::new(), bilgi: None });
    }
    if udf::udf_mi(&paket) || (Bicim::yoldan(yol) == Bicim::Udf && !docx::docx_mi(&paket)) {
        let (belge, eimza, bilgi) = udf::oku(&paket).map_err(|e| hata(&e))?;
        return Ok(Acilis { belge, sifre, eksik_alicilar: eksik, imza: None, eimza, bilgi: Some(bilgi) });
    }
    let imza = kuantum::imza_dogrula(&paket);
    let belge = docx::oku(Cursor::new(paket)).map_err(|e| hata(&e))?;
    Ok(Acilis { belge, sifre, eksik_alicilar: eksik, imza, eimza: Vec::new(), bilgi: None })
}

const BELGE_TURU: &str = "wordprocessingml.document.main+xml";
const SABLON_TURU: &str = "wordprocessingml.template.main+xml";

/// [Content_Types].xml'de ana belgenin türünü şablon/belge yapar (öbür parçalar aynen).
fn icerik_turu_ayarla(paket: Vec<u8>, sablon: bool) -> Result<Vec<u8>, String> {
    let (eski, yeni) = if sablon { (BELGE_TURU, SABLON_TURU) } else { (SABLON_TURU, BELGE_TURU) };
    let mut z = zip::ZipArchive::new(Cursor::new(&paket)).map_err(|e| e.to_string())?;
    let turler = {
        let mut f = z.by_name("[Content_Types].xml").map_err(|e| e.to_string())?;
        let mut s = String::new();
        std::io::Read::read_to_string(&mut f, &mut s).map_err(|e| e.to_string())?;
        s
    };
    if !turler.contains(eski) {
        return Ok(paket);
    }
    let mut cikti = zip::ZipWriter::new(Cursor::new(Vec::new()));
    for i in 0..z.len() {
        let f = z.by_index(i).map_err(|e| e.to_string())?;
        if f.name() == "[Content_Types].xml" {
            let ad = f.name().to_string();
            drop(f);
            cikti.start_file(ad, zip::write::FileOptions::default().compression_method(zip::CompressionMethod::Deflated)).map_err(|e| e.to_string())?;
            cikti.write_all(turler.replace(eski, yeni).as_bytes()).map_err(|e| e.to_string())?;
        } else {
            cikti.raw_copy_file(f).map_err(|e| e.to_string())?;
        }
    }
    Ok(cikti.finish().map_err(|e| e.to_string())?.into_inner())
}

/// Önce yanına geçici dosya yazar, sonra yerine taşır: yarıda kalan kayıt
/// eski belgeyi bozmaz. İmza şifrelemeden önce atılır (açan doğrular).
/// Kayıt biçimine aktarılamayan içerik türleri döner (ODT'de kalem izleri…).
pub fn kaydet(belge: &Belge, yol: &Path, sifre: &Sifre, imzala: bool) -> Result<Vec<&'static str>, String> {
    let hata = |e: &dyn std::fmt::Display| trf("{} kaydedilemedi: {}", &[&ad(yol), &e]);
    let mut kayip = Vec::new();
    let bayt = match Bicim::yoldan(yol) {
        Bicim::Udf => return Err(hata(&tr("UYAP evrakı (.udf) yazılamaz; .docx, .odt ya da .txt seçin"))),
        Bicim::Metin => {
            if *sifre != Sifre::Yok || imzala {
                return Err(hata(&tr("şifreleme ve imza düz metinde olmaz; .docx ya da .odt seçin")));
            }
            belge.duz_metin().into_bytes()
        }
        Bicim::Odt => {
            if imzala {
                return Err(hata(&tr("imza yalnız Word belgesinde (.docx) olur")));
            }
            let mut t = Cursor::new(Vec::new());
            kayip = odt::yaz(belge, &mut t).map_err(|e| hata(&e))?;
            if belge.koruma.is_some() {
                kayip.push(tr("belge koruması"));
            }
            let paket = t.into_inner();
            match sifre {
                Sifre::Yok => paket,
                Sifre::Parola(p) => odt_sifre::sifrele(&paket, p).map_err(|e| hata(&e))?,
                Sifre::Kisiler(k) => kuantum::sifrele(&paket, k).map_err(|e| hata(&e))?,
            }
        }
        Bicim::Docx => {
            // ODT'den gelen, Word karşılığı olmayan öğeler (çizim, metin kutusu).
            if belge.paragraflar.iter().any(|p| p.odf.is_some() && p.ozgun.is_empty()) {
                kayip.push(tr("ODT çizimleri"));
            }
            let mut t = Cursor::new(Vec::new());
            docx::yaz(belge, &mut t).map_err(|e| hata(&e))?;
            // Şablon ile belge yalnız ana parçanın içerik türünde ayrılır.
            let sablon = yol.extension().is_some_and(|e| e.eq_ignore_ascii_case("dotx"));
            let mut paket = icerik_turu_ayarla(t.into_inner(), sablon).map_err(|e| hata(&e))?;
            if imzala {
                let ben = kuantum::kendi_anahtarim().ok_or_else(|| hata(&tr("imzalamak için önce Koruma sekmesinden anahtar oluşturun")))?;
                paket = kuantum::imzala(&paket, &ben).map_err(|e| hata(&e))?;
            }
            match sifre {
                Sifre::Yok => paket,
                Sifre::Parola(p) => ofis_sifre::sifrele(&paket, p),
                Sifre::Kisiler(k) => kuantum::sifrele(&paket, k).map_err(|e| hata(&e))?,
            }
        }
    };
    let gecici = gecici_yol(yol);
    let sonuc = (|| -> Result<(), String> {
        let mut f = File::create(&gecici).map_err(|e| hata(&e))?;
        f.write_all(&bayt).map_err(|e| hata(&e))?;
        f.sync_all().map_err(|e| hata(&e))
    })();
    match sonuc {
        Ok(()) => std::fs::rename(&gecici, yol).map(|()| kayip).map_err(|e| {
            let _ = std::fs::remove_file(&gecici);
            hata(&e)
        }),
        Err(e) => {
            let _ = std::fs::remove_file(&gecici);
            Err(e)
        }
    }
}

fn gecici_yol(yol: &Path) -> PathBuf {
    let mut ad = std::ffi::OsString::from(".");
    ad.push(yol.file_name().unwrap_or_default());
    ad.push(".yazit-kayit");
    yol.with_file_name(ad)
}

pub fn ad(yol: &Path) -> String {
    yol.file_name().map(|a| a.to_string_lossy().into_owned()).unwrap_or_else(|| yol.display().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::belge::{Paragraf, Stil};

    #[test]
    fn kaydet_ac_docx_ve_txt() {
        let dizin = std::env::temp_dir().join(format!("yazit-test-{}", std::process::id()));
        std::fs::create_dir_all(&dizin).unwrap();
        let belge = Belge::yeni(vec![
            Paragraf { metin: "Başlık".into(), stil: Stil::Baslik1, ..Default::default() },
            Paragraf::yeni("gövde"),
        ]);
        let d = dizin.join("a.docx");
        kaydet(&belge, &d, &Sifre::Yok, false).unwrap();
        assert_eq!(ac(&d, None).unwrap().belge.gorunen(), belge.gorunen());
        // Parolayla.
        let s = dizin.join("s.docx");
        kaydet(&belge, &s, &Sifre::Parola("çok gizli".into()), false).unwrap();
        assert!(matches!(ac(&s, None), Err(AcHata::ParolaGerekli)));
        assert!(matches!(ac(&s, Some("yanlış")), Err(AcHata::YanlisParola)));
        let a = ac(&s, Some("çok gizli")).unwrap();
        assert_eq!(a.belge.gorunen(), belge.gorunen());
        assert_eq!(a.sifre, Sifre::Parola("çok gizli".into()));
        std::fs::remove_file(&s).unwrap();
        let t = dizin.join("a.txt");
        kaydet(&belge, &t, &Sifre::Yok, false).unwrap();
        assert!(kaydet(&belge, &t, &Sifre::Parola("x".into()), false).is_err());
        assert_eq!(std::fs::read_to_string(&t).unwrap(), "Başlık\ngövde\n");
        assert_eq!(ac(&t, None).unwrap().belge.paragraflar.len(), 2);
        // Geçici dosya kalmamalı.
        assert_eq!(std::fs::read_dir(&dizin).unwrap().count(), 2);
        std::fs::remove_dir_all(&dizin).unwrap();
    }

    /// Elle deneme: YAZIT_GIRIS belgesini açar, özetini yazar, YAZIT_CIKIS'a
    /// kaydeder (YAZIT_PAROLA varsa açarken ve kaydederken kullanılır).
    #[test]
    #[ignore]
    fn elle_ac_kaydet() {
        let giris = std::env::var("YAZIT_GIRIS").unwrap();
        let parola = std::env::var("YAZIT_PAROLA").ok();
        let a = ac(Path::new(&giris), parola.as_deref()).unwrap_or_else(|e| panic!("{e}"));
        let b = &a.belge;
        for p in &b.paragraflar {
            let m: String = p.metin.chars().take(70).collect();
            println!("{:?} {:?} {:?} {:?} [{}] {:?} dilim={} {m:?}", p.tur, p.blok, p.stil, p.hiza, p.etiket, p.aralik, p.dilimler.len());
        }
        println!("sayfa {:?}\nüst {:?}\nalt {:?}", b.sayfa, b.ust, b.alt);
        if let Ok(c) = std::env::var("YAZIT_CIKIS") {
            let s = parola.map_or(Sifre::Yok, Sifre::Parola);
            println!("kayıp: {:?}", kaydet(b, Path::new(&c), &s, false).unwrap());
        }
    }
}

#[cfg(test)]
mod sablon_testleri {
    #[test]
    fn dotx_sablon_turuyle_kaydedilir_belge_olarak_doner() {
        let k = std::env::temp_dir().join(format!("yazit-sablon-{}", std::process::id()));
        std::fs::create_dir_all(&k).unwrap();
        let b = crate::sablon::yerlesik(0);
        let s = k.join("dilekce.dotx");
        super::kaydet(&b, &s, &super::Sifre::Yok, false).unwrap();
        let tur = |yol: &std::path::Path| {
            let mut z = zip::ZipArchive::new(std::fs::File::open(yol).unwrap()).unwrap();
            let mut x = String::new();
            std::io::Read::read_to_string(&mut z.by_name("[Content_Types].xml").unwrap(), &mut x).unwrap();
            x
        };
        assert!(tur(&s).contains(super::SABLON_TURU));
        // Şablondan açılan belge .docx kaydedilince yine belge türünde.
        let a = super::ac(&s, None).unwrap();
        assert_eq!(crate::sablon::grupsuz(&a.belge).gorunen(), crate::sablon::grupsuz(&b).gorunen());
        let d = k.join("dilekce.docx");
        super::kaydet(&a.belge, &d, &super::Sifre::Yok, false).unwrap();
        assert!(tur(&d).contains(super::BELGE_TURU) && !tur(&d).contains(super::SABLON_TURU));
        let _ = std::fs::remove_dir_all(&k);
    }
}
