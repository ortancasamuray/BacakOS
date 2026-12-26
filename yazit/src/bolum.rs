//! Bölüm sonları. Word'deki gibi bir bölümün sayfa özellikleri bölümün
//! sonundaki `w:sectPr`'de durur: bölüm sonu bloğunun özgün XML'i önceki
//! bölümünkü, son bölümünkü belgenin sayfasıdır (`Belge::sayfa`). Bölümün
//! nasıl başladığı (sonraki sayfa, sürekli…) o bölümün kendi `w:type`'ıdır;
//! bu yüzden bir bölüm sonunun türü sonraki bölümden okunur.
//!
//! Ekran ve baskı tek sayfa düzeniyle (son bölüm) çizilir; bölümlerin kendi
//! yön, kenar ve sütunları kaydedilen dosyada geçerlidir.

use bacak_sdk::dil::{tr, trf};
use std::cell::RefCell;
use std::collections::HashMap;

use crate::belge::{BlokTuru, BolumTuru, Paragraf, Sayfa, Tur};
use crate::{bildir, docx, durum, Uygulama};

thread_local! {
    static ONBELLEK: RefCell<HashMap<String, Sayfa>> = RefCell::new(HashMap::new());
}

pub fn blok(sectpr: String) -> Paragraf {
    let mut p = Paragraf::yeni_blok(BlokTuru::BolumSonu, sectpr, None);
    p.etiket = tr("Bölüm sonu").into();
    p
}

pub fn bolum_mu(p: &Paragraf) -> bool {
    p.tur == Tur::Blok && p.blok == BlokTuru::BolumSonu
}

pub fn sectpr(p: &Paragraf) -> &str {
    p.ozgun.first().map_or("", |o| o.ham.as_str())
}

/// Bloğun bitirdiği bölümün sayfa özellikleri.
pub fn sayfasi(p: &Paragraf) -> Sayfa {
    let x = sectpr(p);
    ONBELLEK.with(|o| {
        let mut o = o.borrow_mut();
        if o.len() > 256 {
            o.clear();
        }
        o.entry(x.to_string()).or_insert_with(|| docx::bolum_oku(x)).clone()
    })
}

/// Her paragraf için: bölüm sonuysa ondan sonraki bölümün başlama türü.
pub fn gecisler(ps: &[Paragraf], son: BolumTuru) -> Vec<Option<BolumTuru>> {
    let mut v = vec![None; ps.len()];
    let mut sonraki = son;
    for (i, p) in ps.iter().enumerate().rev() {
        if bolum_mu(p) {
            v[i] = Some(sonraki);
            sonraki = sayfasi(p).tur;
        }
    }
    v
}

fn ozet(s: &Sayfa) -> String {
    let mut parca = vec![if s.yatay() { "yatay" } else { "dikey" }.to_string()];
    if s.sutun.sayi > 1 {
        parca.push(trf("{} sütun", &[&s.sutun.sayi]));
    }
    parca.join(", ")
}

pub fn etiket(p: &Paragraf, gecis: BolumTuru) -> String {
    trf("Bölüm sonu ({}) · yukarıdaki bölüm: {}", &[&gecis.ad(), &ozet(&sayfasi(p))])
}

/// Bölüm sonu etiketlerini (tür sonraki bölümden) yeniler.
pub fn etiketleri_yenile(ps: &mut [Paragraf], son: BolumTuru) {
    let g = gecisler(ps, son);
    for (p, g) in ps.iter_mut().zip(g) {
        if let Some(g) = g {
            p.etiket = etiket(p, g);
        }
    }
}

/// Ekrandaki satırlarda etiketleri yeniler (değişenler yeniden konur).
pub fn yenile() {
    let (ps, son) = durum(|d| (d.paragraflar.clone(), d.sayfa.tur));
    if !ps.iter().any(bolum_mu) {
        return;
    }
    let g = gecisler(&ps, son);
    for (i, (p, g)) in ps.iter().zip(g).enumerate() {
        if let Some(g) = g {
            let e = etiket(p, g);
            if e != p.etiket {
                let mut y = p.clone();
                y.etiket = e;
                crate::koy(i, y);
            }
        }
    }
}

/// İmlecin bulunduğu bölümü bitiren bölüm sonu (son bölümdeyse yok).
pub fn etkin() -> Option<usize> {
    durum(|d| {
        let k = d.imlec.p.min(d.paragraflar.len().saturating_sub(1));
        d.paragraflar.iter().enumerate().skip(k).find(|(_, p)| bolum_mu(p)).map(|(i, _)| i)
    })
}

/// İmlecin bölümünün sayfasını değiştirir; son bölümdeyse `false` döner
/// (çağıran belgenin sayfasını değiştirir).
pub fn etkin_sayfayi_degistir(ui: &Uygulama, f: &dyn Fn(&mut Sayfa)) -> bool {
    let Some(j) = etkin() else { return false };
    let Some((_, mut p)) = crate::satir(j as i32) else { return false };
    let mut s = sayfasi(&p);
    let once = s.clone();
    f(&mut s);
    if s != once {
        let yeni = docx::bolum_yaz(sectpr(&p), &s);
        p.ozgun = vec![std::rc::Rc::new(crate::belge::Ozgun { ham: yeni, ..Default::default() })];
        crate::koy(j, p);
        yenile();
        crate::yazim::bitti(ui, false);
        bildir(ui, trf("Bu bölüm: {}. Ekranda son bölümün sayfa düzeni gösterilir; bölüm ayarı kaydedilen dosyada geçerlidir.", &[&ozet(&s)]));
    }
    true
}

/// İmlece `tur` türünde bölüm sonu koyar. Yeni blok imlecin bölümünün
/// özelliklerini alır; sonraki bölüm `tur` ile başlar.
pub fn ekle(ui: &Uygulama, tur: BolumTuru) {
    let sect = match etkin() {
        Some(j) => {
            let Some((_, mut p)) = crate::satir(j as i32) else { return };
            let eski = sectpr(&p).to_string();
            let mut s = sayfasi(&p);
            s.tur = tur;
            p.ozgun = vec![std::rc::Rc::new(crate::belge::Ozgun { ham: docx::bolum_yaz(&eski, &s), ..Default::default() })];
            crate::koy(j, p);
            eski
        }
        None => durum(|d| {
            let ozgun = d.kaynak.as_ref().and_then(|k| docx::son_bolum(&k.govde_son)).unwrap_or_default();
            let x = docx::bolum_yaz(&ozgun, &d.sayfa);
            d.sayfa.tur = tur;
            d.sayfa.degisti = true;
            x
        }),
    };
    crate::blok_koy(ui, blok(sect));
    yenile();
    crate::yazim::bitti(ui, false);
}

#[cfg(test)]
mod testler {
    use super::*;
    use crate::belge::Belge;

    fn yaz_oku(b: &Belge) -> (String, Belge) {
        let mut t = std::io::Cursor::new(Vec::new());
        docx::yaz(b, &mut t).unwrap();
        let bayt = t.into_inner();
        let mut z = zip::ZipArchive::new(std::io::Cursor::new(&bayt)).unwrap();
        let mut x = String::new();
        std::io::Read::read_to_string(&mut z.by_name("word/document.xml").unwrap(), &mut x).unwrap();
        (x, docx::oku(std::io::Cursor::new(bayt)).unwrap())
    }

    #[test]
    fn bolum_sonu_paragrafa_girer_ve_geri_okunur() {
        let mut yatay = Sayfa::default();
        std::mem::swap(&mut yatay.en, &mut yatay.boy);
        yatay.sutun = crate::belge::Sutun::hazir(1, yatay.alan());
        let mut b = Belge::yeni(vec![Paragraf::yeni("bir"), blok(docx::bolum_yaz("", &yatay)), Paragraf::yeni("iki")]);
        b.sayfa.tur = BolumTuru::Surekli;
        let (x, geri) = yaz_oku(&b);
        assert_eq!(x.matches("<w:sectPr").count(), 2, "{x}");
        assert!(x.contains(r#"<w:p><w:pPr><w:sectPr><w:pgSz w:w="16838" w:h="11906" w:orient="landscape"/>"#), "{x}");
        assert!(x.contains(r#"<w:type w:val="continuous"/>"#), "{x}");
        assert_eq!(geri.paragraflar.len(), 3);
        assert!(bolum_mu(&geri.paragraflar[1]));
        assert!(sayfasi(&geri.paragraflar[1]).yatay());
        assert_eq!(geri.paragraflar[0].metin, "bir");
        assert_eq!(geri.sayfa.tur, BolumTuru::Surekli);
        assert_eq!(gecisler(&geri.paragraflar, geri.sayfa.tur)[1], Some(BolumTuru::Surekli));
        // Açılan belge değişmeden kaydedilince bölüm sonu aynı yerde kalır.
        let (x2, _) = yaz_oku(&geri);
        let govde = |s: &str| s[s.find("<w:body>").unwrap()..].to_string();
        assert_eq!(govde(&x2).matches("<w:sectPr").count(), 2);
        assert!(govde(&x2).contains(r#"<w:t xml:space="preserve">bir</w:t></w:r></w:p>"#) || govde(&x2).contains("bir</w:t>"));
    }

    #[test]
    fn odt_de_sayfa_sonu_olur_ve_kayip_bildirilir() {
        let mut yatay = Sayfa::default();
        std::mem::swap(&mut yatay.en, &mut yatay.boy);
        let b = Belge::yeni(vec![Paragraf::yeni("bir"), blok(docx::bolum_yaz("", &yatay)), Paragraf::yeni("iki")]);
        let mut t = std::io::Cursor::new(Vec::new());
        let kayip = crate::odt::yaz(&b, &mut t).unwrap();
        assert!(kayip.contains(&"bölümlerin ayrı sayfa düzeni"), "{kayip:?}");
        let geri = crate::odt::oku(std::io::Cursor::new(t.into_inner())).unwrap();
        let metinler: Vec<&str> = geri.paragraflar.iter().map(|p| p.metin.as_str()).collect();
        assert!(metinler.contains(&"bir") && metinler.contains(&"iki"));
        assert!(geri.paragraflar.iter().any(|p| p.blok == BlokTuru::SayfaSonu), "{metinler:?}");
    }
}
