//! Sonsuz takvim sayfası: günler yıl ve ay hücresinden formülle hesaplanır,
//! hücre değişince takvim yenilenir. Formüller Excel ve LibreOffice'te de
//! çalışır (dil bağımlı METNEÇEVİR kodu ve dizi sabiti kullanılmaz).

use bacak_sdk::dil::{tr, trf};
use super::*;
use chrono::NaiveDate;
use gorunus::{AYLAR, GUNLER};
use model::{Dogrulama, SayfaDuzeni};

/// Excel 1900'ü artık yıl saydığından gün adları 1901'den başlayarak doğrudur;
/// son ayın hesabı sonraki aya baktığından üst sınır 9998.
const ILK_YIL: i32 = 1901;
const SON_YIL: i32 = 9998;

const BASLIK: u32 = 0x1F4E79;
const GUN_ZEMIN: u32 = 0xE7EEF8;
const SONU_ZEMIN: u32 = 0xFDECEC;
const SONU_YAZI: u32 = 0xC62828;
const GIRIS_ZEMIN: u32 = 0xFFF6CC;
const CIZGI: u32 = 0xC5CCD8;

fn formul_koy(m: &str) -> Icerik {
    match formul::coz(m, false) {
        Ok(e) => Icerik::Formul(Rc::new(e)),
        Err(_) => unreachable!("takvim formülü: {m}"),
    }
}

struct Kurucu<'a> {
    kitap: &'a mut Kitap,
    s: Sayfa,
}

impl Kurucu<'_> {
    fn koy(&mut self, r: u32, c: u32, icerik: Icerik, st: &Stil) {
        let stil = self.kitap.stil_ekle(st.clone());
        self.s.koy(Adres::yeni(r, c), Hucre { icerik, stil });
    }

    fn metin(&mut self, r: u32, c: u32, m: &str, st: &Stil) {
        self.koy(r, c, Icerik::Metin(m.into()), st);
    }

    fn birlestir(&mut self, r: u32, c0: u32, c1: u32) {
        self.s.birlesik.push(Aralik::iki(Adres::yeni(r, c0), Adres::yeni(r, c1)));
    }

    /// Gün adları satırı ve altındaki altı hafta.
    fn gunler(&mut self, r: u32, c: u32, yil: &str, ay: &str, adlar: &[&str; 7], gun: &Stil) {
        let ad = Stil { kalin: true, yatay: Yatay::Orta, dikey: Dikey::Orta, dolgu: Some(GUN_ZEMIN), kenar: gun.kenar, boyut: gun.boyut.min(110), ..Stil::default() };
        for g in 0..7u32 {
            let sonu = g >= 5;
            let renkli = |s: &Stil| Stil { renk: if sonu { Some(SONU_YAZI) } else { s.renk }, dolgu: if sonu { Some(SONU_ZEMIN) } else { s.dolgu }, ..s.clone() };
            self.metin(r, c + g, tr(adlar[g as usize]), &renkli(&ad));
            for h in 0..6u32 {
                // Ayın kaçıncı günü: hücre sırası + 2 - ilk günün hafta sırası (Pzt 1).
                let n = format!("{}-WEEKDAY(DATE({yil},{ay},1),2)", h * 7 + g + 2);
                let f = format!("IF(AND({n}>=1,{n}<=DAY(DATE({yil},{ay}+1,0))),DATE({yil},{ay},{n}),\"\")");
                self.koy(r + 1 + h, c + g, formul_koy(&f), &renkli(gun));
            }
        }
    }
}

fn dogrulama(a: Adres, tur: &str, f1: &str, f2: &str, ileti: &str) -> Dogrulama {
    let mut d = Dogrulama {
        araliklar: vec![Aralik::tek(a)],
        tur: tur.into(),
        islec: "between".into(),
        f1: f1.into(),
        f2: f2.into(),
        acilir: true,
        giris_goster: false,
        giris_baslik: tr("Sonsuz takvim").into(),
        giris_ileti: ileti.into(),
        hata_goster: true,
        hata_turu: "stop".into(),
        hata_baslik: tr("Sonsuz takvim").into(),
        hata_ileti: ileti.into(),
        ..Dogrulama::default()
    };
    d.liste_kur();
    d
}

/// Takvim sayfasını kurar (kitaba eklemez).
fn kur(kitap: &mut Kitap, yil: i32, ay: u32, yillik: bool) -> Sayfa {
    let ad = (1..).map(|n| if n == 1 { tr("Takvim").to_string() } else { trf("Takvim {}", &[&n]) }).find(|a| kitap.sayfa_bul(a).is_none()).unwrap_or_default();
    let mut k = Kurucu { kitap, s: Sayfa::yeni(ad) };
    let ince = Some(Kenar { kalinlik: 1, renk: CIZGI });
    let kutu = Kenarlar { sol: ince, sag: ince, ust: ince, alt: ince };
    let buyuk = Stil { kalin: true, boyut: 200, renk: Some(0xFFFFFF), dolgu: Some(BASLIK), yatay: Yatay::Orta, dikey: Dikey::Orta, ..Stil::default() };
    let etiket = Stil { kalin: true, yatay: Yatay::Sag, dikey: Dikey::Orta, ..Stil::default() };
    let giris = Stil { kalin: true, boyut: 140, yatay: Yatay::Orta, dikey: Dikey::Orta, dolgu: Some(GIRIS_ZEMIN), kenar: kutu, ..Stil::default() };
    let kisa = if super::formul::turkce_adlar() { ["Pt", "Sa", "Ça", "Pe", "Cu", "Ct", "Pz"] } else { crate::takvim::KISA_GUNLER.map(tr) };
    let ay_adlari = AYLAR.map(|a| format!("\"{}\"", tr(a))).join(",");
    let yil = yil.clamp(ILK_YIL, SON_YIL);
    let yil_ileti = trf("Yılı yazın ({}–{}); takvim kendiliğinden yenilenir.", &[&ILK_YIL, &SON_YIL]);

    k.s.kilavuz = false;
    k.s.satir_boy.insert(0, 44.0);
    k.s.satir_boy.insert(1, 34.0);
    k.s.satir_boy.insert(2, 10.0);
    let son_sutun = if yillik { 22 } else { 6 };
    for c in 0..=son_sutun {
        k.koy(0, c, Icerik::Bos, &buyuk);
    }
    k.birlestir(0, 0, son_sutun);

    if yillik {
        // Yıl hücresi D2 (D2:F2 birleşik); üç sütunda on iki ay.
        k.koy(0, 0, formul_koy("$D$2&\" Takvimi\""), &buyuk);
        k.metin(1, 0, tr("Yıl:"), &etiket);
        k.birlestir(1, 0, 2);
        for c in 3..=5 {
            k.koy(1, c, Icerik::Bos, &giris);
        }
        k.koy(1, 3, Icerik::Sayi(yil as f64), &giris);
        k.birlestir(1, 3, 5);
        let ay_basligi = Stil { kalin: true, boyut: 120, renk: Some(0xFFFFFF), dolgu: Some(BASLIK), yatay: Yatay::Orta, dikey: Dikey::Orta, ..Stil::default() };
        let gun = Stil { boyut: 100, yatay: Yatay::Orta, dikey: Dikey::Orta, sayi: "d".into(), kenar: kutu, ..Stil::default() };
        for c in 0..=son_sutun {
            k.s.sutun_en.insert(c, if c % 8 == 7 { 16.0 } else { 34.0 });
        }
        for m in 0..12u32 {
            let (r, c) = (3 + m / 3 * 9, m % 3 * 8);
            for g in 0..7 {
                k.koy(r, c + g, Icerik::Bos, &ay_basligi);
            }
            k.metin(r, c, tr(AYLAR[m as usize]), &ay_basligi);
            k.birlestir(r, c, c + 6);
            k.gunler(r + 1, c, "$D$2", &(m + 1).to_string(), &kisa, &gun);
        }
        k.s.dogrulama.push(dogrulama(Adres::yeni(1, 3), "whole", &ILK_YIL.to_string(), &SON_YIL.to_string(), &yil_ileti));
    } else {
        // Yıl B2, ay D2.
        k.koy(0, 0, formul_koy(&format!("CHOOSE($D$2,{ay_adlari})&\" \"&$B$2")), &buyuk);
        k.metin(1, 0, tr("Yıl:"), &etiket);
        k.koy(1, 1, Icerik::Sayi(yil as f64), &giris);
        k.metin(1, 2, "Ay (1–12):", &etiket);
        k.koy(1, 3, Icerik::Sayi(ay as f64), &giris);
        k.metin(1, 4, tr("Bugün:"), &etiket);
        let bugun = Stil { yatay: Yatay::Orta, dikey: Dikey::Orta, sayi: "d mmmm yyyy".into(), ..Stil::default() };
        k.koy(1, 5, formul_koy("TODAY()"), &bugun);
        k.koy(1, 6, Icerik::Bos, &bugun);
        k.birlestir(1, 5, 6);
        for c in 0..7 {
            k.s.sutun_en.insert(c, 104.0);
        }
        k.s.satir_boy.insert(3, 26.0);
        for r in 4..10 {
            k.s.satir_boy.insert(r, 56.0);
        }
        let gun = Stil { kalin: true, boyut: 140, yatay: Yatay::Sol, dikey: Dikey::Ust, sayi: "d".into(), kenar: kutu, ..Stil::default() };
        k.gunler(3, 0, "$B$2", "$D$2", &GUNLER, &gun);
        k.s.dogrulama.push(dogrulama(Adres::yeni(1, 1), "whole", &ILK_YIL.to_string(), &SON_YIL.to_string(), &yil_ileti));
        k.s.dogrulama.push(dogrulama(Adres::yeni(1, 3), "list", "\"1,2,3,4,5,6,7,8,9,10,11,12\"", "", tr("Ayı seçin (1–12); takvim kendiliğinden yenilenir.")));
    }
    k.s.dogrulama_degisti = true;
    k.s.duzen = SayfaDuzeni { yatay: !yillik, sigdir: Some((1, 1)), ortala_yatay: true, degisti: true, ..SayfaDuzeni::default() };
    k.s
}

/// Yeni takvim sayfasını etkin sayfanın ardına ekler ve ona geçer.
pub fn sayfa_ekle(ui: &Uygulama, yil: i32, ay: u32, yillik: bool) {
    if hal(|h| h.duzen.is_some()) && !duzen_bitir(ui, 5) {
        return;
    }
    let i = hal(|h| {
        h.geri_kaydet();
        let s = kur(&mut h.kitap, yil, ay, yillik);
        let i = h.kitap.etkin + 1;
        h.kitap.sayfalar.insert(i, s);
        i
    });
    sayfa_sec(ui, i);
    degisti(ui);
    secimi_goster(ui);
    if !(ILK_YIL..=SON_YIL).contains(&yil) {
        crate::bildir(ui, trf("Hesap tablosu takvimi {}–{} yılları arasında çalışır.", &[&ILK_YIL, &SON_YIL]));
    } else {
        crate::bildir(ui, if yillik { tr("Sarı hücredeki yılı değiştirin; takvim yenilenir.") } else { tr("Sarı hücrelerdeki yılı ya da ayı değiştirin; takvim yenilenir.") });
    }
}

/// Seçilen günü etkin hücreye gerçek tarih değeri olarak yazar.
pub fn tarih_koy(ui: &Uygulama, t: NaiveDate, bicim: i32) {
    if hal(|h| h.duzen.is_some()) && !duzen_bitir(ui, 5) {
        return;
    }
    let n = gorunus::tarih_sira(t);
    if n < 1.0 {
        return crate::bildir(ui, tr("Hücrelerdeki tarihler 1900 yılından başlar."));
    }
    let kod = [gorunus::TARIH, "d mmmm yyyy", "d mmmm yyyy dddd"][bicim.clamp(0, 2) as usize];
    hal(|h| {
        h.geri_kaydet();
        let a = h.imlec;
        h.kitap.sayfalar[h.kitap.etkin].icerik_koy(a, Icerik::Sayi(n));
        h.yeni_stil(a, &|s| s.sayi = kod.into());
        // "#####" yerine tarih görünsün.
        let en = [92.0, 150.0, 220.0][bicim.clamp(0, 2) as usize];
        let s = h.sayfa_mut();
        if s.birlesik_aralik(a).is_none() && s.sutun_eni(a.sutun) < en {
            s.sutun_en.insert(a.sutun, en);
        }
    });
    degisti(ui);
    secimi_goster(ui);
}

#[cfg(test)]
mod testler {
    use super::*;
    use chrono::Datelike;

    /// Sayfadaki ayın hücreleri gerçek takvimle aynı mı.
    fn denetle(k: &Kitap, si: usize, r: u32, c: u32, y: i32, m: u32) {
        let bas = NaiveDate::from_ymd_opt(y, m, 1).unwrap();
        let hafta = crate::takvim::haftalar(bas);
        for h in 0..6u32 {
            for g in 0..7u32 {
                let n = hafta.get(h as usize).map_or(0, |x| x[g as usize]);
                let beklenen = if n == 0 { Deger::metin("") } else { Deger::Sayi(gorunus::tarih_sira(bas.with_day(n).unwrap())) };
                assert_eq!(k.deger(si, Adres::yeni(r + h, c + g)), beklenen, "{y}-{m} hafta {h} gün {g}");
            }
        }
    }

    fn kitap(yillik: bool) -> Kitap {
        let mut k = Kitap::default();
        let s = kur(&mut k, 2026, 12, yillik);
        k.sayfalar = vec![s];
        k.etkin = 0;
        k.yeniden_hesapla();
        k
    }

    #[test]
    fn aylik_yenilenir() {
        let mut k = kitap(false);
        assert_eq!(k.deger(0, Adres::yeni(0, 0)), Deger::metin("Aralık 2026"));
        denetle(&k, 0, 4, 0, 2026, 12);
        for (y, m) in [(1901, 1), (2000, 2), (2024, 2), (2027, 2), (2100, 2), (2026, 8), (9998, 12)] {
            k.sayfalar[0].icerik_koy(Adres::yeni(1, 1), Icerik::Sayi(y as f64));
            k.sayfalar[0].icerik_koy(Adres::yeni(1, 3), Icerik::Sayi(m as f64));
            k.yeniden_hesapla();
            denetle(&k, 0, 4, 0, y, m);
        }
    }

    #[test]
    fn yillik_yenilenir() {
        let mut k = kitap(true);
        for y in [2026, 2028] {
            k.sayfalar[0].icerik_koy(Adres::yeni(1, 3), Icerik::Sayi(y as f64));
            k.yeniden_hesapla();
            assert_eq!(k.deger(0, Adres::yeni(0, 0)), Deger::metin(format!("{y} Takvimi")));
            for m in 0..12 {
                denetle(&k, 0, 5 + m / 3 * 9, m % 3 * 8, y, m + 1);
            }
        }
    }

    #[test]
    fn dosyada_kalir() {
        for yillik in [false, true] {
            let k = kitap(yillik);
            let (mut xb, mut ob) = (std::io::Cursor::new(Vec::new()), std::io::Cursor::new(Vec::new()));
            xlsx::yaz(&k, &mut xb).unwrap();
            ods::yaz(&k, &mut ob).unwrap();
            let (xb, ob) = (xb.into_inner(), ob.into_inner());
            let x = xlsx::oku(&xb).unwrap().kitap;
            let o = ods::oku(&ob).unwrap().0;
            for (mut g, xl) in [(x, true), (o, false)] {
                if xl {
                    assert_eq!(g.sayfalar[0].dogrulama.len(), if yillik { 1 } else { 2 });
                }
                let yil = if yillik { Adres::yeni(1, 3) } else { Adres::yeni(1, 1) };
                g.sayfalar[0].icerik_koy(yil, Icerik::Sayi(2031.0));
                g.yeniden_hesapla();
                if yillik {
                    denetle(&g, 0, 5, 0, 2031, 1);
                } else {
                    denetle(&g, 0, 4, 0, 2031, 12);
                }
            }
            if let Ok(d) = std::env::var("YAZIT_TAKVIM_CIKTI") {
                let ad = if yillik { "yillik" } else { "aylik" };
                std::fs::write(format!("{d}/{ad}.xlsx"), &xb).unwrap();
                std::fs::write(format!("{d}/{ad}.ods"), &ob).unwrap();
            }
        }
        assert_eq!(NaiveDate::from_ymd_opt(2031, 1, 1).unwrap().weekday().num_days_from_monday(), 2);
    }
}
