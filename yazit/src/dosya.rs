//! Dosya biçimine göre açma/kaydetme.

use std::fs::File;
use std::io::{BufReader, BufWriter, Write};
use std::path::{Path, PathBuf};

use crate::belge::Belge;
use crate::docx;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Bicim {
    Docx,
    Metin,
}

impl Bicim {
    pub fn yoldan(yol: &Path) -> Bicim {
        match yol.extension().and_then(|e| e.to_str()).map(str::to_lowercase).as_deref() {
            Some("txt" | "text" | "md") => Bicim::Metin,
            _ => Bicim::Docx,
        }
    }
}

pub fn ac(yol: &Path) -> Result<Belge, String> {
    let hata = |e: &dyn std::fmt::Display| format!("{} açılamadı: {e}", ad(yol));
    match Bicim::yoldan(yol) {
        Bicim::Metin => {
            let bayt = std::fs::read(yol).map_err(|e| hata(&e))?;
            Ok(Belge::duz_metinden(&String::from_utf8_lossy(&bayt)))
        }
        Bicim::Docx => {
            let f = File::open(yol).map_err(|e| hata(&e))?;
            docx::oku(BufReader::new(f)).map_err(|e| hata(&e))
        }
    }
}

/// Önce yanına geçici dosya yazar, sonra yerine taşır: yarıda kalan kayıt
/// eski belgeyi bozmaz.
pub fn kaydet(belge: &Belge, yol: &Path) -> Result<(), String> {
    let hata = |e: &dyn std::fmt::Display| format!("{} kaydedilemedi: {e}", ad(yol));
    let gecici = gecici_yol(yol);
    let sonuc = (|| -> Result<(), String> {
        let f = File::create(&gecici).map_err(|e| hata(&e))?;
        match Bicim::yoldan(yol) {
            Bicim::Metin => {
                let mut w = BufWriter::new(f);
                w.write_all(belge.duz_metin().as_bytes()).map_err(|e| hata(&e))?;
                w.into_inner().map_err(|e| hata(&e.into_error()))?.sync_all().map_err(|e| hata(&e))
            }
            Bicim::Docx => {
                let mut w = BufWriter::new(f);
                docx::yaz(belge, &mut w).map_err(|e| hata(&e))?;
                w.into_inner().map_err(|e| hata(&e.into_error()))?.sync_all().map_err(|e| hata(&e))
            }
        }
    })();
    match sonuc {
        Ok(()) => std::fs::rename(&gecici, yol).map_err(|e| {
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
        kaydet(&belge, &d).unwrap();
        assert_eq!(ac(&d).unwrap().gorunen(), belge.gorunen());
        let t = dizin.join("a.txt");
        kaydet(&belge, &t).unwrap();
        assert_eq!(std::fs::read_to_string(&t).unwrap(), "Başlık\ngövde\n");
        assert_eq!(ac(&t).unwrap().paragraflar.len(), 2);
        // Geçici dosya kalmamalı.
        assert_eq!(std::fs::read_dir(&dizin).unwrap().count(), 2);
        std::fs::remove_dir_all(&dizin).unwrap();
    }
}
