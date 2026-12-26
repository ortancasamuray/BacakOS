//! Hesap tablosuna grafik ve resim ekleme; eklenen çizimi seçme, taşıma, silme.

use bacak_sdk::dil::{tr, trf};
use crate::sunum::model::{Grafik, GrafikTur, Nesne, Resim, Seri, Tur, GRAFIK_RENKLERI};
use model::{Capa, Cizim, YeniCizim};

use super::*;

/// Piksel başına EMU.
pub const EMU: f32 = 9525.0;
const GRAFIK_EN: f32 = 480.0;
const GRAFIK_BOY: f32 = 288.0;

fn sayi(k: &Kitap, si: usize, a: Adres) -> Option<f64> {
    match k.deger(si, a) {
        Deger::Sayi(n) => Some(n),
        _ => None,
    }
}

/// Seri olacak sütunlar: en az bir sayı içerenler.
pub fn seri_sutunlari(k: &Kitap, si: usize, veri: Aralik, baslikli: bool, kategorili: bool) -> Vec<u32> {
    let ilk_satir = veri.bas.satir + u32::from(baslikli);
    (veri.bas.sutun + u32::from(kategorili)..=veri.son.sutun).filter(|&c| (ilk_satir..=veri.son.satir).any(|r| sayi(k, si, Adres::yeni(r, c)).is_some())).collect()
}

/// Aralıktan grafik verisi: ilk satır seri adları (`baslikli`), ilk sütun kategoriler (`kategorili`).
pub fn grafik_kur(k: &Kitap, si: usize, veri: Aralik, baslikli: bool, kategorili: bool, tur: GrafikTur) -> Grafik {
    let ilk_satir = veri.bas.satir + u32::from(baslikli);
    let gorunen = |a| super::suzgec::gorunen(k, si, a);
    let kategoriler: Vec<String> =
        (ilk_satir..=veri.son.satir).map(|r| if kategorili { gorunen(Adres::yeni(r, veri.bas.sutun)) } else { (r - ilk_satir + 1).to_string() }).collect();
    let seriler: Vec<Seri> = seri_sutunlari(k, si, veri, baslikli, kategorili)
        .into_iter()
        .enumerate()
        .map(|(i, c)| Seri {
            ad: if baslikli { gorunen(Adres::yeni(veri.bas.satir, c)) } else { trf("Seri {}", &[&(i + 1)]) },
            degerler: (ilk_satir..=veri.son.satir).map(|r| sayi(k, si, Adres::yeni(r, c)).unwrap_or(0.0)).collect(),
            renk: GRAFIK_RENKLERI[i % GRAFIK_RENKLERI.len()],
            tur: None,
        })
        .collect();
    let baslik = if seriler.len() == 1 && baslikli { seriler[0].ad.clone() } else { String::new() };
    Grafik { baglar: None, tur, baslik, gosterge: seriler.len() > 1 || tur == GrafikTur::Pasta, kategoriler, seriler, dilim_renkleri: Vec::new(), yazi_rengi: 0x404040 }
}

/// Seçimden (tek hücrede geçerli bölgeden) grafik verisinin düzeni.
fn veri_duzeni(h: &Hal) -> Result<(Aralik, bool, bool), &'static str> {
    let sec = h.secim();
    let veri = if sec.tek_mi() { gecerli_bolge(h) } else { h.islem_araligi() };
    let (k, si) = (&h.kitap, h.kitap.etkin);
    let metin = |a| matches!(k.deger(si, a), Deger::Metin(_));
    let kategorili = veri.sutun_sayisi() > 1 && (veri.bas.satir..=veri.son.satir).any(|r| metin(Adres::yeni(r, veri.bas.sutun)) || matches!(k.deger(si, Adres::yeni(r, veri.bas.sutun)), Deger::Bos));
    let ilk_sutun = veri.bas.sutun + u32::from(kategorili);
    let baslikli = veri.satir_sayisi() > 1 && (ilk_sutun..=veri.son.sutun).any(|c| metin(Adres::yeni(veri.bas.satir, c)));
    let ilk_satir = veri.bas.satir + u32::from(baslikli);
    let sayili = (ilk_satir..=veri.son.satir).any(|r| (ilk_sutun..=veri.son.sutun).any(|c| sayi(k, si, Adres::yeni(r, c)).is_some()));
    if !sayili {
        return Err(tr("Grafik için sayı içeren bir aralık seçin."));
    }
    if veri.satir_sayisi() > 2000 || veri.sutun_sayisi() > 60 {
        return Err(tr("Grafik en çok 2000 satır ve 60 sütundan çizilir."));
    }
    Ok((veri, baslikli, kategorili))
}

/// Sol üst köşesi (x, y) piksel olan kutunun iki köşeli çapası.
fn capa(s: &Sayfa, x: f32, y: f32, en: f32, boy: f32) -> Capa {
    Capa::Iki { bas: s.nokta_capasi(x, y), son: s.nokta_capasi(x + en, y + boy) }
}

fn cizim_koy(ui: &Uygulama, c: Cizim) {
    hal(|h| {
        h.geri_kaydet();
        let s = h.sayfa_mut();
        s.cizimler.push(c);
        h.secili_cizim = Some(h.sayfa().cizimler.len() - 1);
        h.cizim_resimleri.clear();
    });
    degisti(ui);
}

/// Ekle > grafik (0 sütun, 1 çubuk, 2 çizgi, 3 pasta).
pub fn grafik_ekle(ui: &Uygulama, tur: i32) {
    let tur = [GrafikTur::Sutun, GrafikTur::Cubuk, GrafikTur::Cizgi, GrafikTur::Pasta][tur.clamp(0, 3) as usize];
    let sonuc: Result<Cizim, &str> = hal(|h| {
        let (veri, baslikli, kategorili) = veri_duzeni(h)?;
        let g = grafik_kur(&h.kitap, h.kitap.etkin, veri, baslikli, kategorili, tur);
        let s = h.sayfa();
        let (x, y) = (s.sutun_x(veri.son.sutun + 1) + 16.0, s.satir_y(veri.bas.satir));
        let (en, boy) = ((GRAFIK_EN * EMU) as i64, (GRAFIK_BOY * EMU) as i64);
        Ok(Cizim {
            capa: capa(s, x, y, GRAFIK_EN, GRAFIK_BOY),
            en,
            boy,
            nesneler: Rc::new(vec![Nesne { dolgu: Some(0xFFFFFF), cizgi: Some((0xD9D9D9, 9525)), ..Nesne::yeni(Tur::Grafik(Rc::new(g)), 0, 0, en, boy) }]),
            baglanti: None,
            yeni: Some(YeniCizim::Grafik { veri, baslikli, kategorili }),
        })
    });
    match sonuc {
        Ok(c) => cizim_koy(ui, c),
        Err(e) => crate::bildir(ui, e),
    }
}

/// Dosyadan resim: etkin hücreye, en çok 480×360 piksel.
pub fn resim_ekle_yoldan(ui: &Uygulama, yol: &Path) {
    let bayt = std::fs::read(yol).unwrap_or_default();
    let boyut = image::ImageReader::new(std::io::Cursor::new(&bayt)).with_guessed_format().ok().and_then(|r| r.into_dimensions().ok());
    let (Some(r), Some((w, hh))) = (Resim::yeni(bayt), boyut) else {
        return crate::bildir(ui, tr("Resim açılamadı (PNG, JPEG, GIF ya da BMP olmalı)."));
    };
    let olcek = (480.0 / w as f32).min(360.0 / hh as f32).min(1.0);
    let (pw, ph) = ((w as f32 * olcek).max(8.0), (hh as f32 * olcek).max(8.0));
    let c = hal(|h| {
        let s = h.sayfa();
        let (x, y) = (s.sutun_x(h.imlec.sutun), s.satir_y(h.imlec.satir));
        let (en, boy) = ((pw * EMU) as i64, (ph * EMU) as i64);
        Cizim { capa: capa(s, x, y, pw, ph), en, boy, nesneler: Rc::new(vec![Nesne::yeni(Tur::Resim(r, [0.0; 4]), 0, 0, en, boy)]), baglanti: None, yeni: Some(YeniCizim::Resim) }
    });
    cizim_koy(ui, c);
}

/// Eklenen grafikler hücrelerle güncellenir; bir şey değiştiyse `true`.
pub fn grafikleri_yenile(k: &mut Kitap) -> bool {
    let mut degisti = false;
    for si in 0..k.sayfalar.len() {
        for i in 0..k.sayfalar[si].cizimler.len() {
            let c = &k.sayfalar[si].cizimler[i];
            if c.yeni.is_none() {
                // Dosyadan gelen grafikler: başvurularından yenilenir.
                let mut nesneler: Option<Vec<_>> = None;
                for (j, n) in c.nesneler.iter().enumerate() {
                    let Tur::Grafik(g) = &n.tur else { continue };
                    let Some(yeni) = bagli_grafik(k, si, g) else { continue };
                    nesneler.get_or_insert_with(|| (*c.nesneler).clone())[j].tur = Tur::Grafik(Rc::new(yeni));
                }
                if let Some(v) = nesneler {
                    k.sayfalar[si].cizimler[i].nesneler = Rc::new(v);
                    degisti = true;
                }
                continue;
            }
            let Some(YeniCizim::Grafik { veri, baslikli, kategorili }) = c.yeni else { continue };
            let Some(Tur::Grafik(eski)) = c.nesneler.first().map(|n| &n.tur) else { continue };
            let mut yeni = grafik_kur(k, si, veri, baslikli, kategorili, eski.tur);
            yeni.baslik = eski.baslik.clone();
            if yeni.kategoriler == eski.kategoriler && yeni.seriler == eski.seriler {
                continue;
            }
            let c = &mut k.sayfalar[si].cizimler[i];
            if let Some(n) = Rc::make_mut(&mut c.nesneler).first_mut() {
                n.tur = Tur::Grafik(Rc::new(yeni));
            }
            degisti = true;
        }
    }
    degisti
}

/// Başvurunun hücreleri (sayfa, aralık); `Sayfa!$A$1:$A$5` biçimi.
fn basvuru_hucreleri(k: &Kitap, si: usize, f: &str) -> Option<(usize, Vec<Adres>)> {
    let e = formul::coz(f, false).ok()?;
    let (s, a) = k.ifade_araligi(si, &e)?;
    Some((s, a.hucreler().take(10_000).collect()))
}

/// Dosyadan gelen grafiğin değerleri başvurularından; değişmediyse `None`.
fn bagli_grafik(k: &Kitap, si: usize, g: &Grafik) -> Option<Grafik> {
    let b = g.baglar.as_ref()?;
    let mut yeni = g.clone();
    if let Some((s, h)) = b.kategori.as_deref().and_then(|f| basvuru_hucreleri(k, si, f)) {
        yeni.kategoriler = h.into_iter().map(|a| super::suzgec::gorunen(k, s, a)).collect();
    }
    for (seri, (ad, deger)) in yeni.seriler.iter_mut().zip(&b.seriler) {
        if let Some((s, h)) = ad.as_deref().and_then(|f| basvuru_hucreleri(k, si, f)) {
            let m: Vec<String> = h.into_iter().map(|a| super::suzgec::gorunen(k, s, a)).collect();
            seri.ad = m.join(" ");
        }
        if let Some((s, h)) = deger.as_deref().and_then(|f| basvuru_hucreleri(k, si, f)) {
            seri.degerler = h.into_iter().map(|a| sayi(k, s, a).unwrap_or(0.0)).collect();
        }
    }
    let n = yeni.seriler.iter().map(|s| s.degerler.len()).max().unwrap_or(0);
    if yeni.kategoriler.len() < n {
        let eksik = yeni.kategoriler.len() + 1..=n;
        yeni.kategoriler.extend(eksik.map(|i| i.to_string()));
    }
    (yeni != *g).then_some(yeni)
}

/// Noktadaki eklenmiş çizim (üstteki önce). Dosyadan gelenler seçilmez.
pub fn cizim_at(h: &Hal, x: f32, y: f32) -> Option<usize> {
    let s = h.sayfa();
    let (x, y) = (x / h.yakinlik, y / h.yakinlik);
    s.cizimler.iter().enumerate().rev().find_map(|(i, c)| {
        let (cx, cy, cw, ch) = s.capa_kutusu(&c.capa);
        (c.yeni.is_some() && x >= cx && x <= cx + cw && y >= cy && y <= cy + ch).then_some(i)
    })
}

/// Seçili çizimin kutusu (içerik pikseli).
pub fn secim_kutusu(h: &Hal) -> HtKutu {
    let bos = HtKutu { x: 0.0, y: 0.0, w: 0.0, h: 0.0, renk: Color::default() };
    let Some(c) = h.secili_cizim.and_then(|i| h.sayfa().cizimler.get(i)) else { return bos };
    let (x, y, w, hh) = h.sayfa().capa_kutusu(&c.capa);
    let o = h.yakinlik;
    HtKutu { x: x * o, y: y * o, w: w * o, h: hh * o, renk: Color::from_rgb_u8(0x1f, 0x7a, 0xe0) }
}

/// Seçili çizimi (dx, dy) piksel kaydırır; `bas`: sürüklemenin başındaki çapa.
pub fn tasi(h: &mut Hal, i: usize, bas: &Capa, dx: f32, dy: f32) {
    let s = h.sayfa();
    let (x, y, w, hh) = s.capa_kutusu(bas);
    let yeni = capa(s, (x + dx).max(0.0), (y + dy).max(0.0), w, hh);
    if let Some(c) = h.sayfa_mut().cizimler.get_mut(i) {
        c.capa = yeni;
    }
}

/// Seçili çizimi siler; silindiyse `true`.
pub fn sil(ui: &Uygulama) -> bool {
    let silindi = hal(|h| {
        let Some(i) = h.secili_cizim.take() else { return false };
        if i >= h.sayfa().cizimler.len() {
            return false;
        }
        h.geri_kaydet();
        h.sayfa_mut().cizimler.remove(i);
        h.cizim_resimleri.clear();
        true
    });
    if silindi {
        degisti(ui);
    }
    silindi
}

#[cfg(test)]
mod testler {
    use super::*;
    use super::super::xlsx;

    #[test]
    fn grafik_araliktan_kurulur() {
        let mut k = Kitap::default();
        let s = &mut k.sayfalar[0];
        for (r, satir) in [["Ay", "Satış", "Gider"], ["Ocak", "10", "4"], ["Şubat", "12", "5"]].iter().enumerate() {
            for (c, m) in satir.iter().enumerate() {
                let icerik = m.parse::<f64>().map(Icerik::Sayi).unwrap_or_else(|_| Icerik::Metin(Rc::from(*m)));
                s.icerik_koy(Adres::yeni(r as u32, c as u32), icerik);
            }
        }
        k.yeniden_hesapla();
        let g = grafik_kur(&k, 0, Aralik::iki(Adres::yeni(0, 0), Adres::yeni(2, 2)), true, true, GrafikTur::Sutun);
        assert_eq!(g.kategoriler, ["Ocak", "Şubat"]);
        assert_eq!(g.seriler.iter().map(|s| (s.ad.as_str(), s.degerler.clone())).collect::<Vec<_>>(), [("Satış", vec![10.0, 12.0]), ("Gider", vec![4.0, 5.0])]);
    }

    fn kitap_yaz(k: &Kitap) -> Vec<u8> {
        let mut c = std::io::Cursor::new(Vec::new());
        xlsx::yaz(k, &mut c).unwrap();
        c.into_inner()
    }

    fn grafikli(k: &mut Kitap, si: usize) {
        let veri = Aralik::iki(Adres::yeni(0, 0), Adres::yeni(2, 1));
        let g = grafik_kur(k, si, veri, true, true, GrafikTur::Cizgi);
        let ca = capa(&k.sayfalar[si], 300.0, 10.0, 200.0, 120.0);
        k.sayfalar[si].cizimler.push(Cizim {
            capa: ca,
            en: 200 * 9525,
            boy: 120 * 9525,
            nesneler: Rc::new(vec![Nesne::yeni(Tur::Grafik(Rc::new(g)), 0, 0, 200 * 9525, 120 * 9525)]),
            baglanti: None,
            yeni: Some(YeniCizim::Grafik { veri, baslikli: true, kategorili: true }),
        });
    }

    #[test]
    fn eklenen_grafik_ve_resim_kaydedilir() {
        let mut k = Kitap::default();
        k.sayfalar[0].ad = "Not Çizelgesi".into();
        for (r, (a, n)) in [("Ad", "Not"), ("Ali", "80"), ("Can", "65")].iter().enumerate() {
            k.sayfalar[0].icerik_koy(Adres::yeni(r as u32, 0), Icerik::Metin(Rc::from(*a)));
            k.sayfalar[0].icerik_koy(Adres::yeni(r as u32, 1), n.parse::<f64>().map(Icerik::Sayi).unwrap_or_else(|_| Icerik::Metin(Rc::from(*n))));
        }
        k.yeniden_hesapla();
        grafikli(&mut k, 0);
        let mut png = Vec::new();
        image::RgbaImage::from_pixel(4, 3, image::Rgba([200, 30, 30, 255])).write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png).unwrap();
        let r = Resim::yeni(png).unwrap();
        let s = &k.sayfalar[0];
        let c = Cizim { capa: capa(s, 10.0, 200.0, 40.0, 30.0), en: 40 * 9525, boy: 30 * 9525, nesneler: Rc::new(vec![Nesne::yeni(Tur::Resim(r, [0.0; 4]), 0, 0, 40 * 9525, 30 * 9525)]), baglanti: None, yeni: Some(YeniCizim::Resim) };
        k.sayfalar[0].cizimler.push(c);
        // Sıfırdan yazılan dosya
        let bayt = kitap_yaz(&k);
        let mut o = xlsx::oku(&bayt).unwrap().kitap;
        let turler = |k: &Kitap| k.sayfalar[0].cizimler.iter().map(|c| matches!(c.nesneler[0].tur, Tur::Grafik(_))).collect::<Vec<_>>();
        assert_eq!(turler(&o), [true, false]);
        let Tur::Grafik(g) = &o.sayfalar[0].cizimler[0].nesneler[0].tur else { unreachable!() };
        assert_eq!((g.kategoriler.clone(), g.seriler[0].degerler.clone()), (vec!["Ali".to_string(), "Can".to_string()], vec![80.0, 65.0]));
        let (x, y, ..) = o.sayfalar[0].capa_kutusu(&o.sayfalar[0].cizimler[0].capa);
        assert!((x - 300.0).abs() < 1.0 && (y - 10.0).abs() < 1.0);
        // Özgün paket korunarak: var olan çizim parçasına eklenir.
        grafikli(&mut o, 0);
        let bayt = kitap_yaz(&o);
        let o2 = xlsx::oku(&bayt).unwrap().kitap;
        assert_eq!(turler(&o2), [true, false, true]);
        let z = zip::ZipArchive::new(std::io::Cursor::new(&bayt)).unwrap();
        assert_eq!(z.file_names().filter(|n| n.starts_with("xl/drawings/drawing")).count(), 1);
    }
}

