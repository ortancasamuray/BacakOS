//! Şablonlar: yerleşik okul belgeleri ve kullanıcının Şablonlar klasöründeki
//! .dotx/.docx/.ott/.odt dosyaları. Şablondan açılan belge adsızdır.

use bacak_sdk::dil::tr;
use std::path::{Path, PathBuf};

use slint::{ModelRc, SharedString, VecModel};

use crate::belge::{Aralik, Belge, Hiza, Kenarlik, Liste, Paragraf, Stil};
use crate::{bildir, Uygulama};

/// Yerleşik şablonların adı ve açıklaması.
// dil: tablo
pub const YERLESIK: [(&str, &str); 6] = [
    ("Dilekçe", "Müdürlüğe dilekçe"),
    ("Resmî yazı", "Sayı, konu, dağıtım"),
    ("Sınav kâğıdı", "Bilgiler ve sorular"),
    ("Ders planı", "Kazanımlar ve süreç"),
    ("Rapor", "Bölümlü rapor"),
    ("Mektup", "Kişisel mektup"),
];

pub const SABLON_UZANTILARI: [&str; 4] = ["dotx", "ott", "docx", "odt"];

/// Uzantısı şablon olan dosya (açılınca adsız yeni belge olur).
pub fn sablon_dosyasi_mi(yol: &Path) -> bool {
    matches!(yol.extension().and_then(|e| e.to_str()).map(str::to_lowercase).as_deref(), Some("dotx" | "ott"))
}

/// Kullanıcının şablon klasörü (XDG_TEMPLATES_DIR, yoksa ~/Şablonlar).
pub fn klasor() -> PathBuf {
    crate::dosya_penceresi::kullanici_dizini("TEMPLATES", "Şablonlar")
}

/// Klasördeki şablon dosyaları (ada göre).
pub fn kullanici_sablonlari() -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = std::fs::read_dir(klasor())
        .into_iter()
        .flatten()
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().and_then(|e| e.to_str()).is_some_and(|e| SABLON_UZANTILARI.contains(&e.to_lowercase().as_str())))
        .take(60)
        .collect();
    v.sort();
    v
}

/// Başlangıç ekranındaki liste: yerleşikler, sonra kullanıcınınkiler.
pub fn listele(ui: &Uygulama) {
    let mut adlar: Vec<SharedString> = YERLESIK.iter().map(|(a, _)| SharedString::from(tr(a))).collect();
    let mut aciklamalar: Vec<SharedString> = YERLESIK.iter().map(|(_, a)| SharedString::from(tr(a))).collect();
    for p in kullanici_sablonlari() {
        adlar.push(p.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default().into());
        aciklamalar.push(tr("Şablonlarım").into());
    }
    ui.set_sablon_adlari(ModelRc::new(VecModel::from(adlar)));
    ui.set_sablon_aciklamalari(ModelRc::new(VecModel::from(aciklamalar)));
}

/// `n`. şablondan yeni belge.
pub fn ac(ui: &Uygulama, n: i32) {
    let Ok(n) = usize::try_from(n) else { return };
    let belge = if n < YERLESIK.len() {
        yerlesik(n)
    } else {
        let Some(yol) = kullanici_sablonlari().get(n - YERLESIK.len()).cloned() else { return };
        match crate::dosya::ac(&yol, None) {
            Ok(a) => a.belge,
            Err(e) => return bildir(ui, e.to_string()),
        }
    };
    crate::sekme::yeni_belgeyle(ui, belge);
}

/// "Şablon olarak kaydet": Şablonlar klasöründe .dotx önerilir.
pub fn kaydet_oner() -> (PathBuf, String) {
    let ad = crate::durum(|d| d.yol.as_deref().and_then(Path::file_stem).map(|s| s.to_string_lossy().into_owned())).unwrap_or_else(|| tr("Şablonum").into());
    let k = klasor();
    let _ = std::fs::create_dir_all(&k);
    (k.join(format!("{ad}.dotx")), format!("{ad}.dotx"))
}

// ---------------------------------------------------------------- yerleşikler

fn p(metin: &str) -> Paragraf {
    Paragraf::yeni(metin)
}

fn hizali(metin: &str, hiza: Hiza) -> Paragraf {
    Paragraf { hiza, ..p(metin) }
}

fn baslik(metin: &str, stil: Stil) -> Paragraf {
    Paragraf { stil, ..p(metin) }
}

/// Baştan `kalin_son` bayta kadar kalın.
fn kalin(mut x: Paragraf, kalin_son: usize) -> Paragraf {
    let son = kalin_son.min(x.metin.len());
    x.bicim_uygula(0..son, &|b| b.kalin = Some(true));
    x
}

fn tum_kalin(x: Paragraf) -> Paragraf {
    let n = x.metin.len();
    kalin(x, n)
}

/// "Etiket:\tdeğer" — etiket kalın.
fn alan(etiket: &str, deger: &str) -> Paragraf {
    kalin(p(&format!("{etiket}\t{deger}")), etiket.len())
}

fn bosluk() -> Paragraf {
    p("")
}

fn aralikli(mut x: Paragraf, once: u32, sonra: u32) -> Paragraf {
    x.aralik = Aralik { once: Some(once), sonra: Some(sonra), ..x.aralik };
    x
}

fn numarali(metin: &str, grup: u32) -> Paragraf {
    Paragraf { stil: Stil::Madde, liste: Some(Liste { sema: 1, duzey: 0, grup }), ..p(metin) }
}

fn madde(metin: &str) -> Paragraf {
    Paragraf { stil: Stil::Madde, liste: Some(Liste::default()), ..p(metin) }
}

fn kutulu(mut v: Vec<Paragraf>, golge: Option<u32>) -> Vec<Paragraf> {
    let k = Kenarlik { kenarlar: 15, renk: 0x808080, kalinlik: 4, golge };
    v.iter_mut().for_each(|x| x.kenarlik = Some(k));
    v
}

pub fn yerlesik(n: usize) -> Belge {
    let ps = match n {
        0 => dilekce(),
        1 => resmi_yazi(),
        2 => sinav(),
        3 => ders_plani(),
        4 => rapor(),
        _ => mektup(),
    };
    Belge::yeni(ps)
}

fn dilekce() -> Vec<Paragraf> {
    let mut v = vec![
        bosluk(),
        hizali("…/…/20…", Hiza::Sag),
        bosluk(),
        tum_kalin(hizali("……………………………… OKULU MÜDÜRLÜĞÜNE", Hiza::Orta)),
        hizali("……………………", Hiza::Sag),
        bosluk(),
    ];
    let mut govde = p("Okulunuz …… sınıfı …… numaralı öğrencisi ……………………’nın velisiyim. ……………………………………………………………………………………… nedeniyle ……………………………………………… hususunda gereğinin yapılmasını saygılarımla arz ederim.");
    govde.hiza = Hiza::IkiYana;
    govde.aralik.sol = None;
    v.push(govde);
    v.extend([
        bosluk(),
        bosluk(),
        hizali("Adı Soyadı", Hiza::Sag),
        hizali("İmza", Hiza::Sag),
        bosluk(),
        alan("Adres:", "……………………………………………………"),
        alan("Telefon:", "……………………"),
        alan("E-posta:", "……………………"),
        bosluk(),
        kalin(p("Ek:"), 3),
        numarali("……………………", 1),
    ]);
    v
}

fn resmi_yazi() -> Vec<Paragraf> {
    let ust = |m: &str| tum_kalin(hizali(m, Hiza::Orta));
    let mut v = vec![
        ust("T.C."),
        ust("……………… VALİLİĞİ"),
        ust("İl Millî Eğitim Müdürlüğü"),
        bosluk(),
        p("Sayı\t: E-………-……-………\t\t\t\t\t…/…/20…"),
        p("Konu\t: ……………………"),
        bosluk(),
        tum_kalin(hizali("……………………………… MÜDÜRLÜĞÜNE", Hiza::Orta)),
        bosluk(),
        alan("İlgi:", "a) …/…/20… tarihli ve ……… sayılı yazı."),
        bosluk(),
    ];
    let mut govde = p("İlgi (a) yazı ile ……………………………………………………………………………………………………………… hususu bildirilmiştir.");
    govde.hiza = Hiza::IkiYana;
    let mut gereg = p("Bilgilerinizi ve gereğini rica ederim.");
    gereg.hiza = Hiza::IkiYana;
    v.extend([govde, gereg, bosluk(), bosluk()]);
    v.extend([hizali("Adı SOYADI", Hiza::Sag), hizali("Unvanı", Hiza::Sag), bosluk(), kalin(p("Ek:"), 3), p("1- …………… (… sayfa)"), bosluk(), kalin(p("Dağıtım:"), 9), p("Gereği:\t\t\t\tBilgi:"), p("……………\t\t\t\t……………")]);
    v
}

fn sinav() -> Vec<Paragraf> {
    let mut v = vec![
        tum_kalin(hizali("20…-20… EĞİTİM-ÖĞRETİM YILI ……………………… OKULU", Hiza::Orta)),
        tum_kalin(hizali("……………… DERSİ …. SINIF …. DÖNEM …. YAZILI SINAVI", Hiza::Orta)),
        bosluk(),
    ];
    v.extend(kutulu(vec![alan("Adı Soyadı:", "……………………………\tNumara: ………\tSınıf: ……"), alan("Tarih:", "…/…/20…\t\t\tPuan: ………")], Some(0xF2F2F2)));
    v.push(bosluk());
    for _ in 0..5 {
        v.push(aralikli(numarali("Soru metni …………………………………………………………… (20 puan)", 1), 120, 1200));
    }
    v.extend([bosluk(), hizali("Başarılar dilerim.", Hiza::Sag), hizali("……………………", Hiza::Sag), hizali("Ders Öğretmeni", Hiza::Sag)]);
    v
}

fn ders_plani() -> Vec<Paragraf> {
    let mut v = vec![baslik("DERS PLANI", Stil::Baslik1)];
    v[0].hiza = Hiza::Orta;
    v.extend(kutulu(
        vec![alan("Ders:", "……………………"), alan("Sınıf:", "……"), alan("Süre:", "40 + 40 dakika"), alan("Ünite / Tema:", "……………………"), alan("Konu:", "……………………")],
        Some(0xE7EEF8),
    ));
    v.extend([
        baslik("Öğrenme Çıktıları ve Kazanımlar", Stil::Baslik2),
        numarali("……………………………………………", 1),
        numarali("……………………………………………", 1),
        baslik("Araç-Gereç ve Kaynaklar", Stil::Baslik2),
        madde("Ders kitabı, etkileşimli tahta"),
        madde("……………………"),
        baslik("Öğrenme-Öğretme Süreci", Stil::Baslik2),
        kalin(p("Giriş (… dk):\t……………………………………"), 13),
        kalin(p("Gelişme (… dk):\t……………………………………"), 15),
        kalin(p("Sonuç (… dk):\t……………………………………"), 13),
        baslik("Ölçme ve Değerlendirme", Stil::Baslik2),
        p("……………………………………………………………………"),
        baslik("Açıklamalar", Stil::Baslik2),
        p("……………………………………………………………………"),
        bosluk(),
        p("Ders Öğretmeni\t\t\t\t\t\tOkul Müdürü"),
        p("……………………\t\t\t\t\t\t……………………"),
    ]);
    v
}

fn rapor() -> Vec<Paragraf> {
    let mut b = baslik("Rapor Başlığı", Stil::Baslik1);
    b.hiza = Hiza::Orta;
    let mut v = vec![b, hizali("Hazırlayan: ……………………  ·  Tarih: …/…/20…", Hiza::Orta), bosluk()];
    for (bas, govde) in [
        ("1. Giriş", "Raporun amacı ve kapsamı ……………………………………"),
        ("2. Yöntem", "Verilerin nasıl toplandığı ve incelendiği ……………………"),
        ("3. Bulgular", "Elde edilen sonuçlar ……………………………………"),
        ("4. Sonuç ve Öneriler", "Varılan sonuç ve öneriler ……………………………………"),
    ] {
        v.push(baslik(bas, Stil::Baslik2));
        let mut g = p(govde);
        g.hiza = Hiza::IkiYana;
        v.push(g);
    }
    v.extend([baslik("Kaynakça", Stil::Baslik2), p("Soyadı, A. (Yıl). Eserin adı. Yayınevi.")]);
    v
}

fn mektup() -> Vec<Paragraf> {
    vec![
        hizali("……………, …/…/20…", Hiza::Sag),
        bosluk(),
        p("Sevgili ……………,"),
        bosluk(),
        Paragraf { hiza: Hiza::IkiYana, ..p("Nasılsın? Uzun zamandır haber alamadım, umarım her şey yolundadır. ……………………………………………………………………………") },
        Paragraf { hiza: Hiza::IkiYana, ..p("……………………………………………………………………………………………………") },
        bosluk(),
        p("Sevgiyle,"),
        p("……………"),
    ]
}

/// Liste grup numarası kaydedince yeniden verilir: karşılaştırmada sıfırlanır.
#[cfg(test)]
pub fn grupsuz(b: &Belge) -> Belge {
    let mut b = b.clone();
    for p in &mut b.paragraflar {
        if let Some(l) = &mut p.liste {
            l.grup = 0;
        }
    }
    b
}

#[cfg(test)]
mod testler {
    #[test]
    fn yerlesikler_kurulur_ve_kaydedilir() {
        for n in 0..super::YERLESIK.len() {
            let b = super::yerlesik(n);
            assert!(b.paragraflar.len() > 5, "{n}");
            let mut t = std::io::Cursor::new(Vec::new());
            crate::docx::yaz(&b, &mut t).unwrap();
            let geri = crate::docx::oku(std::io::Cursor::new(t.into_inner())).unwrap();
            assert_eq!(super::grupsuz(&geri).gorunen(), super::grupsuz(&b).gorunen(), "{n}");
            assert_eq!(crate::liste::etiketler(&geri.paragraflar), crate::liste::etiketler(&b.paragraflar), "{n}");
        }
    }
}
