use super::*;

const ICERIK: &[u8] = include_bytes!("../../test-veri/eimza/icerik.txt");
const MAKAM: &[u8] = include_bytes!("../../test-veri/eimza/makam.der");
const IKI: &[u8] = include_bytes!("../../test-veri/eimza/iki.p7s");

fn denetle(sgn: &[u8], icerik: &[u8]) -> Vec<Imza> {
    dogrula_koklerle(sgn, icerik, &[MAKAM])
}

#[test]
fn iki_imza_gecerli() {
    let v = denetle(IKI, ICERIK);
    let mut adlar: Vec<_> = v.iter().map(|i| i.ad.as_str()).collect();
    adlar.sort_unstable();
    assert_eq!(adlar, ["ALİ ÖRNEK", "AYŞE ÖRNEK"]);
    assert!(v.iter().all(|i| i.gecerli() && i.veren == "Deneme Makamı" && i.tarih.is_some() && !i.seri), "{v:?}");
    assert!(ozet(&v).starts_with("E-imza geçerli"));
}

#[test]
fn degisen_evrak_gecersiz() {
    let mut e = ICERIK.to_vec();
    e[0] ^= 1;
    let v = denetle(IKI, &e);
    assert_eq!(v.len(), 2);
    assert!(v.iter().all(|i| i.sonuc == Sonuc::Gecersiz("evrak imzadan sonra değiştirilmiş".into())));
    assert!(ozet(&v).starts_with("E-İMZA GEÇERSİZ"));
}

#[test]
fn taninmayan_makam_kesinlesmez() {
    let v = dogrula(IKI, ICERIK);
    assert!(v.iter().all(|i| matches!(i.sonuc, Sonuc::Belirsiz(_)) && !i.gecerli() && !gecersiz(i)));
    assert!(ozet(&v).starts_with("E-imza kesinleşmedi"));
}

#[test]
fn suresi_dolmus_ve_yetkisiz_sertifika() {
    let v = denetle(include_bytes!("../../test-veri/eimza/eski.p7s"), ICERIK);
    assert_eq!(v[0].sonuc, Sonuc::Gecersiz("sertifika imza tarihinde geçerli değilmiş".into()));
    let v = denetle(include_bytes!("../../test-veri/eimza/yetkisiz.p7s"), ICERIK);
    assert_eq!(v[0].sonuc, Sonuc::Gecersiz("sertifika imza atmaya yetkili değil".into()));
}

/// İçeriği taşıyan imza (BER, belirsiz uzunluk): taşınan içerik evrakla aynı olmalı.
#[test]
fn icerigi_tasiyan_imza() {
    let sgn = include_bytes!("../../test-veri/eimza/icinde.p7s");
    assert_eq!(sgn[1], 0x80, "BER olmalı");
    assert!(denetle(sgn, ICERIK)[0].gecerli());
    assert!(gecersiz(&denetle(sgn, b"baska")[0]));
}

/// Tek baytı bozulan imza hiçbir yerde geçerli yeni bir ad ya da tarih üretmez, çökmez de.
#[test]
fn bozuk_imza_gecerli_sayilmaz() {
    let asil = denetle(IKI, ICERIK);
    for k in 0..IKI.len() {
        let mut s = IKI.to_vec();
        s[k] ^= 0x41;
        for i in denetle(&s, ICERIK).iter().filter(|i| i.gecerli()) {
            assert!(asil.iter().any(|a| (&a.ad, a.tarih) == (&i.ad, i.tarih)), "bayt {k}: {i:?}");
        }
    }
    for k in 0..IKI.len() {
        assert!(!denetle(&IKI[..k], ICERIK).iter().any(|i| i.gecerli()), "kesik {k}");
    }
    assert!(gecersiz(&dogrula(b"", b"")[0]));
}

#[test]
fn iptal_listesi() {
    let simdi = Utc::now();
    let bos: &[u8] = include_bytes!("../../test-veri/eimza/bos.crl");
    let dolu: &[u8] = include_bytes!("../../test-veri/eimza/iptal.crl");
    let kos = |liste: &[u8], simdi| {
        let mut v = denetle(IKI, ICERIK);
        iptal_koklerle(&mut v, |a| { assert_eq!(a, "http://ornek.invalid/liste.crl"); Ok(liste.to_vec()) }, &[MAKAM], simdi);
        v.sort_by(|a, b| a.ad.cmp(&b.ad));
        v
    };
    assert!(kos(bos, simdi).iter().all(|i| matches!(i.iptal, Iptal::Yok(_)) && i.gecerli()));
    let v = kos(dolu, simdi);
    let ali = v.iter().find(|i| i.ad.starts_with("AL")).unwrap();
    let Iptal::Var(t) = ali.iptal else { panic!("{ali:?}") };
    // İptalden önceki imza geçerli kalır, sonraki geçersizdir.
    let onceki = Imza { tarih: Some(t - chrono::Duration::hours(1)), ..ali.clone() };
    let sonraki = Imza { tarih: Some(t + chrono::Duration::hours(1)), ..ali.clone() };
    assert!(onceki.gecerli() && !sonraki.gecerli() && gecersiz(&sonraki));
    assert!(matches!(v.iter().find(|i| i.ad.starts_with("AY")).unwrap().iptal, Iptal::Yok(_)));
    // Bayat ve kurcalanmış liste kabul edilmez.
    assert!(kos(bos, simdi + chrono::Duration::days(20000)).iter().all(|i| matches!(i.iptal, Iptal::Hata(_))));
    let mut bozuk = dolu.to_vec();
    bozuk[60] ^= 1;
    assert!(kos(&bozuk, simdi).iter().all(|i| matches!(i.iptal, Iptal::Hata(_))));
}

/// Gömülü alt kökler okunabilir ve beklenen makamlardır.
#[test]
fn gomulu_makamlar() {
    for (g, n) in GUVENILEN.iter().zip(5..) {
        let s = Sertifika::oku(g).unwrap();
        assert!(s.makam_mi());
        assert_eq!(ortak_ad(&s.konu).unwrap(), format!("Kamu Elektronik Sertifika Hizmet Sağlayıcısı - Sürüm {n}"));
    }
}

/// Elle: YAZIT_UDF=evrak.udf cargo test elle_gercek_evrak -- --ignored --nocapture
#[test]
#[ignore]
fn elle_gercek_evrak() {
    use std::io::Read;
    let mut z = zip::ZipArchive::new(std::fs::File::open(std::env::var("YAZIT_UDF").unwrap()).unwrap()).unwrap();
    let mut al = |ad: &str| { let mut v = Vec::new(); z.by_name(ad).unwrap().read_to_end(&mut v).unwrap(); v };
    let (icerik, sgn) = (al("content.xml"), al("sign.sgn"));
    let mut v = dogrula(&sgn, &icerik);
    if let Ok(l) = std::env::var("YAZIT_CRL") {
        iptal_denetle(&mut v, |_| std::fs::read(&l).map_err(|e| e.to_string()));
    }
    v.iter().for_each(|i| println!("{}", i.ayrinti()));
    assert!(v.iter().all(Imza::gecerli));
}
