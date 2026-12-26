//! Koruma sekmesi: parolayla şifreleme (Word uyumlu), kişiye özel kuantum
//! dayanıklı şifreleme, belge koruması ve sayısal imza.

use bacak_sdk::dil::{tr, trf};
use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use slint::{ComponentHandle, ModelRc, SharedString, VecModel};

use crate::dosya::{self, Sifre};
use crate::eimza::{self, Iptal};
use crate::kuantum::{self, AcikAnahtar, ImzaDurumu};
use crate::ofis_sifre::Koruma;
use crate::{bildir, durum, KisiVeri, Uygulama, YolModu};

#[derive(Clone)]
enum Pencere {
    ParolaSor(PathBuf),
    ParolaBelirle,
    KisiyeOzel,
    Kisiler,
    Koru,
    KorumaKaldir,
    AnahtarOlustur,
    Anahtarim,
    EImza,
}

/// Anahtar oluşturulunca yapılacak iş.
#[derive(Clone, Copy)]
enum Sonra {
    KisiyeOzel,
    Imzala,
}

#[derive(Default)]
struct Hal {
    pencere: Option<Pencere>,
    /// Kişi listesi: anahtar, seçili mi, kendim mi.
    kisiler: Vec<(AcikAnahtar, bool, bool)>,
    sonra: Option<Sonra>,
    /// Açılan belgedeki imza (kayıttan sonra yenilenir).
    imza: Option<ImzaDurumu>,
    /// Açılan UYAP evrakının e-imzaları.
    eimza: Vec<eimza::Imza>,
}

/// Belgenin imza bilgisi: Yazıt imzası ve UYAP e-imzaları.
pub type Imzalar = (Option<ImzaDurumu>, Vec<eimza::Imza>);

thread_local! {
    static HAL: RefCell<Hal> = RefCell::new(Hal::default());
}

fn hal<R>(f: impl FnOnce(&mut Hal) -> R) -> R {
    HAL.with(|h| f(&mut h.borrow_mut()))
}

// dil: tablo
const TURLER: [(&str, &str); 3] = [("Salt okunur", "readOnly"), ("Yalnız açıklama", "comments"), ("Yalnız form doldurma", "forms")];

#[derive(Default)]
struct Kurulum {
    baslik: &'static str,
    ipucu: String,
    secenekler: Vec<&'static str>,
    metin_etiket: &'static str,
    metin: String,
    parola1: &'static str,
    parola2: &'static str,
    bilgi: String,
    kisi_listesi: bool,
    tamam: &'static str,
    ek1: &'static str,
    ek2: &'static str,
}

fn ac(ui: &Uygulama, p: Pencere, k: Kurulum) {
    hal(|h| h.pencere = Some(p));
    ui.set_kr_baslik(k.baslik.into());
    ui.set_kr_ipucu(k.ipucu.into());
    let s: Vec<SharedString> = k.secenekler.iter().map(|s| (*s).into()).collect();
    ui.set_kr_secenekler(ModelRc::new(VecModel::from(s)));
    ui.set_kr_secenek(0);
    ui.set_kr_metin_etiket(k.metin_etiket.into());
    ui.set_kr_metin(k.metin.into());
    ui.set_kr_parola1_etiket(k.parola1.into());
    ui.set_kr_parola1(SharedString::new());
    ui.set_kr_parola2_etiket(k.parola2.into());
    ui.set_kr_parola2(SharedString::new());
    ui.set_kr_bilgi(k.bilgi.into());
    ui.set_kr_kisi_listesi(k.kisi_listesi);
    ui.set_kr_hata(SharedString::new());
    ui.set_kr_tamam_metin(if k.tamam.is_empty() { tr("Tamam") } else { k.tamam }.into());
    ui.set_kr_vazgec(k.tamam != tr("Kapat"));
    ui.set_kr_ek1(k.ek1.into());
    ui.set_kr_ek2(k.ek2.into());
    kisileri_goster(ui);
    ui.set_kr_acik(true);
}

fn kapat(ui: &Uygulama) {
    hal(|h| h.pencere = None);
    ui.set_kr_acik(false);
    ui.set_kr_parola1(SharedString::new());
    ui.set_kr_parola2(SharedString::new());
    ui.set_odak_surum(ui.get_odak_surum().wrapping_add(1));
}

fn hata(ui: &Uygulama, m: &str) {
    ui.set_kr_hata(m.into());
}

/// Koruma değişti: belge kaydedilmeli (içerik aynı, geri alma adımı yok).
fn degisik_isaretle(ui: &Uygulama) {
    durum(|d| d.degisik = true);
    ui.set_degisik(true);
}

// ---------------------------------------------------------------- durum göstergesi

/// Sekmedeki şifre/imza satırları ve düğme durumları.
pub fn goster(ui: &Uygulama) {
    let (sifre, imzala, korumali) = durum(|d| (d.sifre.clone(), d.imzala, d.koruma.clone()));
    ui.set_k_sifreli(sifre != Sifre::Yok);
    ui.set_k_sifre_durumu(
        match &sifre {
            Sifre::Yok => tr("Şifresiz").to_string(),
            Sifre::Parola(_) => tr("Parolayla şifreli · AES-256, Word uyumlu").to_string(),
            Sifre::Kisiler(k) => trf("Kişiye özel · {} kişi · kuantum dayanıklı", &[&k.len()]),
        }
        .into(),
    );
    ui.set_k_korumali(korumali.is_some());
    ui.set_k_imzala(imzala);
    let (imza, eimzalar) = hal(|h| (h.imza.clone(), h.eimza.clone()));
    let mut metin = match &imza {
        Some(i) if i.gecerli => trf("İmzalı: {} · {}", &[&i.imzalayan.ad, &i.tarih]),
        Some(_) => tr("İMZA GEÇERSİZ: belge imzadan sonra değiştirilmiş").to_string(),
        None => tr("İmzasız").to_string(),
    };
    if imzala && !imza.as_ref().is_some_and(|i| i.gecerli) {
        metin = tr("Kaydedince imzalanacak (ML-DSA-65)").to_string();
    }
    ui.set_k_eimza_var(!eimzalar.is_empty());
    if !eimzalar.is_empty() && !imzala {
        // Uzun ad listesi şeridi taşırmasın; adlar ayrıntı penceresinde.
        metin = match eimzalar.len() {
            1 => eimza::ozet(&eimzalar),
            n if eimzalar.iter().all(eimza::Imza::gecerli) => trf("{} e-imza, hepsi geçerli", &[&n]),
            n if eimzalar.iter().any(eimza::gecersiz) => trf("{} e-imza, GEÇERSİZ olan var", &[&n]),
            n => trf("{} e-imza, kesinleşmeyen var", &[&n]),
        };
    }
    ui.set_k_imza_gecerli(imza.as_ref().is_some_and(|i| i.gecerli) || (!eimzalar.is_empty() && eimzalar.iter().all(eimza::Imza::gecerli)));
    ui.set_k_imza_gecersiz(imza.as_ref().is_some_and(|i| !i.gecerli) || eimzalar.iter().any(eimza::gecersiz));
    ui.set_k_imza_durumu(metin.into());
}

/// Sekme değişirken belgenin imza bilgisi saklanır / geri konur.
pub fn imza_al() -> Imzalar {
    hal(|h| (h.imza.take(), std::mem::take(&mut h.eimza)))
}

pub fn imza_koy(ui: &Uygulama, imza: Imzalar) {
    hal(|h| (h.imza, h.eimza) = imza);
    goster(ui);
}

pub fn eimza_koy(ui: &Uygulama, v: Vec<eimza::Imza>) {
    let gecersiz = v.iter().any(eimza::gecersiz);
    hal(|h| h.eimza = v);
    goster(ui);
    if gecersiz {
        // Geçip giden ileti gözden kaçabilir.
        eimza_ac(ui);
    }
}

/// Yeni ya da açılmış belge: imza bilgisi silinir.
pub fn sifirla(ui: &Uygulama) {
    imza_koy(ui, Imzalar::default());
}

/// Belge açıldıktan sonra: şifre kaydedilirken korunur, imza gösterilir.
pub fn acildi(ui: &Uygulama, sifre: Sifre, imza: Option<ImzaDurumu>, eksik: Vec<String>) {
    let mut iletiler = Vec::new();
    match &sifre {
        Sifre::Parola(_) => iletiler.push(tr("Parolalı belge açıldı; kaydedince yine aynı parolayla şifrelenir.").to_string()),
        Sifre::Kisiler(_) => iletiler.push(tr("Kişiye özel şifreli belge açıldı.").to_string()),
        Sifre::Yok => {}
    }
    if !eksik.is_empty() {
        iletiler.push(trf("Şu alıcıların anahtarı sizde yok, kaydedince listeden çıkarlar: {}.", &[&eksik.join(", ")]));
    }
    match &imza {
        Some(i) if i.gecerli => iletiler.push(trf("İmza geçerli: {} ({}).", &[&i.imzalayan.ad, &i.imzalayan.parmak_izi()])),
        Some(_) => iletiler.push(tr("Dikkat: imza geçersiz, belge imzalandıktan sonra değiştirilmiş.").to_string()),
        None => {}
    }
    if durum(|d| d.koruma.is_some()) {
        iletiler.push(tr("Belge korumalı (salt okunur).").to_string());
    }
    durum(|d| d.sifre = sifre);
    hal(|h| h.imza = imza);
    goster(ui);
    if !iletiler.is_empty() {
        bildir(ui, iletiler.join(" "));
    }
}

/// Başarılı kayıttan sonra: imzalandıysa imza bilgisi yenilenir; e-imza özgün evrakta kalır.
pub fn kaydedildi(ui: &Uygulama) {
    hal(|h| h.eimza.clear());
    if durum(|d| d.imzala) {
        if let Some(ben) = kuantum::kendi_anahtarim() {
            let tarih = chrono::Local::now().format("%Y-%m-%d %H:%M").to_string();
            hal(|h| h.imza = Some(ImzaDurumu { imzalayan: ben.acik(), tarih, gecerli: true }));
        }
    } else {
        hal(|h| h.imza = None);
    }
    goster(ui);
}

// ---------------------------------------------------------------- sekme düğmeleri

pub fn islem(ui: &Uygulama, ne: &str) {
    match ne {
        "parola" => ac(
            ui,
            Pencere::ParolaBelirle,
            Kurulum {
                baslik: tr("Parolayla şifrele"),
                ipucu: tr("Belge AES-256 ile şifrelenir; Yazıt, Word ve LibreOffice bu parolayla açar. Parolayı unutursanız belge açılamaz.").into(),
                parola1: tr("Parola"),
                parola2: tr("Parolayı yeniden yazın"),
                tamam: tr("Şifrele"),
                ..Default::default()
            },
        ),
        "kisiye-ozel" => kisiye_ozel_ac(ui),
        "sifre-kaldir" => {
            durum(|d| d.sifre = Sifre::Yok);
            degisik_isaretle(ui);
            goster(ui);
            bildir(ui, tr("Şifre kaldırıldı: kaydedince belge şifresiz yazılır."));
        }
        "koru" => ac(
            ui,
            Pencere::Koru,
            Kurulum {
                baslik: tr("Belgeyi koru"),
                ipucu: tr("Koruma Word'de de geçerlidir. Yazıt korumalı belgeyi salt okunur açar. Parola isteğe bağlıdır; verirseniz korumayı yalnız parolayı bilen kaldırır.").into(),
                secenekler: TURLER.iter().map(|(a, _)| tr(a)).collect(),
                parola1: tr("Parola (isteğe bağlı)"),
                parola2: tr("Parolayı yeniden yazın"),
                tamam: tr("Koru"),
                ..Default::default()
            },
        ),
        "koruma-kaldir" => koruma_kaldir_ac(ui),
        "imzala" => imzala_degistir(ui),
        "anahtarim" => anahtarim_ac(ui),
        "e-imzalar" => eimza_ac(ui),
        "kisiler" => {
            kisileri_yukle(false);
            ac(
            ui,
            Pencere::Kisiler,
            Kurulum {
                baslik: tr("Kişiler"),
                ipucu: tr("Kişiye özel şifrelerken alıcı olarak seçebileceğiniz kişilerin açık anahtarları. Anahtar dosyasını (.yazit-anahtar) kişinin kendisinden alın ve parmak izini onunla karşılaştırın.").into(),
                kisi_listesi: true,
                tamam: tr("Kapat"),
                ek1: tr("Kişi ekle"),
                ..Default::default()
            },
        )
        }
        _ => {}
    }
}

fn eimza_bilgisi() -> String {
    hal(|h| h.eimza.iter().map(eimza::Imza::ayrinti).collect::<Vec<_>>().join("\n\n"))
}

fn eimza_ac(ui: &Uygulama) {
    let denetlenir = hal(|h| h.eimza.iter().any(|i| i.sonuc == eimza::Sonuc::Gecerli && i.iptal == Iptal::Denetlenmedi));
    ac(
        ui,
        Pencere::EImza,
        Kurulum {
            baslik: tr("E-imzalar"),
            ipucu: tr("Açılan özgün evrakın imzaları; Yazıt'ta yaptığınız değişiklikleri kapsamaz. Bilgi amaçlıdır, resmî doğrulama yerine geçmez.").into(),
            bilgi: eimza_bilgisi(),
            tamam: tr("Kapat"),
            ek1: if denetlenir { tr(IPTAL_DUGMESI) } else { "" },
            ..Default::default()
        },
    );
}

// dil: tablo
const IPTAL_DUGMESI: &str = "İptal durumunu denetle";

/// Sertifika makamının iptal listesini indirir ve sonucu pencereye yazar.
fn iptal_denetle(ui: &Uygulama) {
    let asil = hal(|h| h.eimza.clone());
    ui.set_kr_ek1(SharedString::new());
    ui.set_kr_bilgi(trf("{}\n\nİptal listesi indiriliyor…", &[&eimza_bilgisi()]).into());
    let zayif = ui.as_weak();
    std::thread::spawn(move || {
        let mut yeni = asil.clone();
        eimza::iptal_denetle(&mut yeni, liste_indir);
        let _ = zayif.upgrade_in_event_loop(move |ui| {
            // Bu arada başka belgeye geçildiyse sonuç ona yazılmaz.
            if !hal(|h| if h.eimza == asil { h.eimza = yeni; true } else { false }) {
                return;
            }
            goster(&ui);
            if matches!(hal(|h| h.pencere.clone()), Some(Pencere::EImza)) {
                ui.set_kr_bilgi(eimza_bilgisi().into());
                if hal(|h| h.eimza.iter().any(|i| matches!(i.iptal, Iptal::Hata(_)))) {
                    ui.set_kr_ek1(tr("Yeniden dene").into());
                }
            }
        });
    });
}

fn liste_indir(adres: &str) -> Result<Vec<u8>, String> {
    let ag: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(std::time::Duration::from_secs(40)))
        .tls_config(ureq::tls::TlsConfig::builder().root_certs(ureq::tls::RootCerts::PlatformVerifier).build())
        .build()
        .into();
    let hata = |_| tr("iptal listesi indirilemedi, internet bağlantısını denetleyin").to_string();
    ag.get(adres).call().map_err(hata)?.into_body().into_with_config().limit(64 << 20).read_to_vec().map_err(hata)
}

fn kisiye_ozel_ac(ui: &Uygulama) {
    let Some(ben) = kuantum::kendi_anahtarim() else {
        return anahtar_olustur_ac(ui, Some(Sonra::KisiyeOzel));
    };
    let secili: Vec<AcikAnahtar> = match durum(|d| d.sifre.clone()) {
        Sifre::Kisiler(k) => k,
        _ => Vec::new(),
    };
    let ben = ben.acik();
    let kayitli = kuantum::kisiler();
    hal(|h| {
        h.kisiler = std::iter::once((ben.clone(), true, true))
            .chain(kayitli.iter().filter(|k| **k != ben).map(|k| (k.clone(), secili.contains(k), false)))
            // Belgenin kişilerimde olmayan alıcıları (şifreli dosyadan gelen).
            .chain(secili.iter().filter(|k| **k != ben && !kayitli.contains(k)).map(|k| (k.clone(), true, false)))
            .collect();
    });
    ac(
        ui,
        Pencere::KisiyeOzel,
        Kurulum {
            baslik: tr("Kişiye özel şifrele"),
            ipucu: tr("Belgeyi yalnız seçtiğiniz kişiler Yazıt ile açabilir. Kuantum bilgisayarlara dayanıklı ML-KEM-768 (FIPS 203) ile X25519 birlikte kullanılır; belge AES-256-GCM ile şifrelenir. Word bu belgeyi açamaz.").into(),
            kisi_listesi: true,
            tamam: tr("Şifrele"),
            ek1: tr("Kişi ekle"),
            ..Default::default()
        },
    );
}

fn koruma_kaldir_ac(ui: &Uygulama) {
    let Some(k) = durum(|d| d.koruma.clone()) else { return };
    if k.karma.is_none() {
        return korumayi_kaldir(ui);
    }
    ac(
        ui,
        Pencere::KorumaKaldir,
        Kurulum { baslik: tr("Korumayı kaldır"), ipucu: tr("Korumayı koyan kişinin verdiği parolayı yazın.").into(), parola1: tr("Parola"), tamam: tr("Kaldır"), ..Default::default() },
    );
}

fn korumayi_kaldir(ui: &Uygulama) {
    durum(|d| {
        d.koruma = None;
        d.koruma_degisti = true;
    });
    degisik_isaretle(ui);
    goster(ui);
    bildir(ui, tr("Koruma kaldırıldı: belge düzenlenebilir."));
}

fn imzala_degistir(ui: &Uygulama) {
    if durum(|d| d.imzala) {
        durum(|d| d.imzala = false);
        degisik_isaretle(ui);
        goster(ui);
        return bildir(ui, tr("Kaydederken imzalanmayacak."));
    }
    if kuantum::kendi_anahtarim().is_none() {
        return anahtar_olustur_ac(ui, Some(Sonra::Imzala));
    }
    imzalamayi_ac(ui);
}

fn imzalamayi_ac(ui: &Uygulama) {
    durum(|d| d.imzala = true);
    degisik_isaretle(ui);
    goster(ui);
    bildir(ui, tr("Kaydedince ML-DSA-65 ile imzalanacak. Word imzalı belgeyi yine açar."));
}

fn kullanici_adi() -> String {
    // passwd'deki gerçek ad, yoksa kullanıcı adı.
    let kullanici = std::env::var("USER").unwrap_or_default();
    std::fs::read_to_string("/etc/passwd")
        .ok()
        .and_then(|p| {
            p.lines().find_map(|s| {
                let a: Vec<&str> = s.split(':').collect();
                (a.first() == Some(&kullanici.as_str())).then(|| a.get(4).map(|g| g.split(',').next().unwrap_or("").to_string())).flatten()
            })
        })
        .filter(|a| !a.trim().is_empty())
        .unwrap_or(kullanici)
}

fn anahtar_olustur_ac(ui: &Uygulama, sonra: Option<Sonra>) {
    hal(|h| h.sonra = sonra);
    let neden = match sonra {
        Some(Sonra::KisiyeOzel) => tr("Kişiye özel şifreleme için önce kendi anahtarınız gerekir. "),
        Some(Sonra::Imzala) => tr("İmzalamak için önce kendi anahtarınız gerekir. "),
        None => "",
    };
    ac(
        ui,
        Pencere::AnahtarOlustur,
        Kurulum {
            baslik: tr("Anahtar oluştur"),
            ipucu: trf("{}Yazıt size kuantum dayanıklı bir anahtar çifti üretir (ML-KEM-768, X25519, ML-DSA-65). Gizli anahtar yalnız sizin okuyabileceğiniz bir dosyada kalır; açık anahtarı başkalarıyla paylaşırsınız.", &[&neden]),
            metin_etiket: tr("Adınız (imzada ve alıcı listelerinde görünür)"),
            metin: kullanici_adi(),
            tamam: tr("Oluştur"),
            ..Default::default()
        },
    );
}

fn anahtarim_ac(ui: &Uygulama) {
    let Some(ben) = kuantum::kendi_anahtarim() else {
        return anahtar_olustur_ac(ui, None);
    };
    let a = ben.acik();
    ac(
        ui,
        Pencere::Anahtarim,
        Kurulum {
            baslik: tr("Anahtarım"),
            ipucu: tr("Size kişiye özel belge göndermek isteyenlere açık anahtarınızı verin. Parmak izini telefonda ya da yüz yüze karşılaştırın.").into(),
            bilgi: format!("Ad: {}\nParmak izi: {}\nGizli anahtar: {}", a.ad, a.parmak_izi(), kuantum::dizin().join("anahtar").display()),
            tamam: tr("Kapat"),
            ek1: tr("Açık anahtarı dışa aktar"),
            ..Default::default()
        },
    );
}

// ---------------------------------------------------------------- pencere

fn kisileri_goster(ui: &Uygulama) {
    let v: Vec<KisiVeri> = hal(|h| {
        let liste_kisiler = matches!(h.pencere, Some(Pencere::Kisiler));
        h.kisiler
            .iter()
            .filter(|(_, _, ben)| !(liste_kisiler && *ben))
            .map(|(k, s, ben)| KisiVeri { ad: k.ad.clone().into(), iz: k.parmak_izi().into(), secili: *s && !liste_kisiler, ben: *ben })
            .collect()
    });
    ui.set_kr_kisiler(ModelRc::new(Rc::new(VecModel::from(v))));
}

/// "Kişiler" penceresinde kendi anahtarım listede yoktur.
fn liste_sirasi(i: i32) -> Option<usize> {
    hal(|h| {
        let atla = usize::from(matches!(h.pencere, Some(Pencere::Kisiler)) && h.kisiler.first().is_some_and(|k| k.2));
        let i = usize::try_from(i).ok()? + atla;
        (i < h.kisiler.len()).then_some(i)
    })
}

fn kisileri_yukle(secili_kalsin: bool) {
    let ben = kuantum::kendi_anahtarim().map(|b| b.acik());
    hal(|h| {
        let eski: Vec<AcikAnahtar> = h.kisiler.iter().filter(|k| k.1).map(|k| k.0.clone()).collect();
        let mut v: Vec<(AcikAnahtar, bool, bool)> = ben.iter().map(|b| (b.clone(), true, true)).collect();
        let kayitli = kuantum::kisiler();
        for k in &kayitli {
            if Some(k) != ben.as_ref() {
                let s = !secili_kalsin || eski.contains(k);
                v.push((k.clone(), s, false));
            }
        }
        if secili_kalsin {
            for k in eski.into_iter().filter(|k| Some(k) != ben.as_ref() && !kayitli.contains(k)) {
                v.push((k, true, false));
            }
        }
        h.kisiler = v;
    });
}

pub fn kisi_sec(ui: &Uygulama, i: i32) {
    if !matches!(hal(|h| h.pencere.clone()), Some(Pencere::KisiyeOzel)) {
        return;
    }
    let Some(i) = liste_sirasi(i) else { return };
    hal(|h| {
        if !h.kisiler[i].2 {
            h.kisiler[i].1 = !h.kisiler[i].1;
        }
    });
    kisileri_goster(ui);
}

pub fn kisi_sil(ui: &Uygulama, i: i32) {
    let Some(i) = liste_sirasi(i) else { return };
    let Some(k) = hal(|h| (!h.kisiler[i].2).then(|| h.kisiler[i].0.clone())) else { return };
    kuantum::kisi_sil(&k);
    hal(|h| {
        h.kisiler.remove(i);
    });
    kisileri_goster(ui);
    bildir(ui, trf("{} kişilerden silindi.", &[&k.ad]));
}

pub fn iptal(ui: &Uygulama) {
    hal(|h| h.sonra = None);
    kapat(ui);
}

pub fn ek(ui: &Uygulama, n: i32) {
    let p = hal(|h| h.pencere.clone());
    match (p, n) {
        (Some(Pencere::KisiyeOzel | Pencere::Kisiler), 1) => crate::secici_ac(ui, YolModu::AnahtarAl),
        (Some(Pencere::Anahtarim), 1) => crate::secici_ac(ui, YolModu::AnahtarVer),
        (Some(Pencere::EImza), 1) => iptal_denetle(ui),
        _ => {}
    }
}

pub fn tamam(ui: &Uygulama) {
    let Some(p) = hal(|h| h.pencere.clone()) else { return };
    let p1 = ui.get_kr_parola1().to_string();
    let p2 = ui.get_kr_parola2().to_string();
    match p {
        Pencere::ParolaSor(yol) => {
            if p1.is_empty() {
                return hata(ui, tr("Parolayı yazın."));
            }
            match dosya::ac(&yol, Some(&p1)) {
                Ok(a) => {
                    kapat(ui);
                    crate::acilisi_yukle(ui, a, yol);
                }
                Err(dosya::AcHata::YanlisParola) => {
                    ui.set_kr_parola1(SharedString::new());
                    hata(ui, tr("Parola yanlış. Büyük/küçük harfe dikkat edin."));
                }
                Err(e) => {
                    kapat(ui);
                    bildir(ui, e.to_string());
                }
            }
        }
        Pencere::ParolaBelirle => {
            if p1.is_empty() {
                return hata(ui, tr("Parola boş olamaz."));
            }
            if p1 != p2 {
                return hata(ui, tr("Parolalar aynı değil."));
            }
            if p1.chars().count() < 6 {
                return hata(ui, tr("Parola en az 6 karakter olmalı."));
            }
            kapat(ui);
            durum(|d| d.sifre = Sifre::Parola(p1));
            degisik_isaretle(ui);
            goster(ui);
            bildir(ui, tr("Kaydedince belge parolayla şifrelenecek."));
        }
        Pencere::KisiyeOzel => {
            let alicilar: Vec<AcikAnahtar> = hal(|h| h.kisiler.iter().filter(|k| k.1).map(|k| k.0.clone()).collect());
            if alicilar.len() < 2 {
                return hata(ui, tr("En az bir kişi seçin (siz her zaman alıcısınız)."));
            }
            kapat(ui);
            let n = alicilar.len() - 1;
            durum(|d| d.sifre = Sifre::Kisiler(alicilar));
            degisik_isaretle(ui);
            goster(ui);
            bildir(ui, trf("Kaydedince belge size ve seçtiğiniz {} kişiye özel şifrelenecek.", &[&n]));
        }
        Pencere::Kisiler | Pencere::Anahtarim | Pencere::EImza => kapat(ui),
        Pencere::Koru => {
            if p1 != p2 {
                return hata(ui, tr("Parolalar aynı değil."));
            }
            let tur = TURLER[ui.get_kr_secenek().clamp(0, 2) as usize].1;
            kapat(ui);
            durum(|d| {
                d.koruma = Some(Koruma::yeni(tur, &p1));
                d.koruma_degisti = true;
            });
            degisik_isaretle(ui);
            goster(ui);
            bildir(ui, tr("Belge korundu: artık salt okunur. Koruma Word'de de geçerlidir."));
        }
        Pencere::KorumaKaldir => {
            let dogru = durum(|d| d.koruma.as_ref().is_none_or(|k| k.dogrula(&p1)));
            if !dogru {
                ui.set_kr_parola1(SharedString::new());
                return hata(ui, tr("Parola yanlış."));
            }
            kapat(ui);
            korumayi_kaldir(ui);
        }
        Pencere::AnahtarOlustur => {
            let ad = ui.get_kr_metin().trim().to_string();
            if ad.is_empty() {
                return hata(ui, tr("Adınızı yazın."));
            }
            match kuantum::anahtar_olustur(&ad) {
                Ok(k) => {
                    let sonra = hal(|h| h.sonra.take());
                    kapat(ui);
                    bildir(ui, trf("Anahtarınız oluşturuldu. Parmak izi: {}", &[&k.acik().parmak_izi()]));
                    match sonra {
                        Some(Sonra::KisiyeOzel) => kisiye_ozel_ac(ui),
                        Some(Sonra::Imzala) => imzalamayi_ac(ui),
                        None => anahtarim_ac(ui),
                    }
                }
                Err(e) => hata(ui, &trf("Anahtar yazılamadı: {}", &[&e])),
            }
        }
    }
}

// ---------------------------------------------------------------- dosyalar

/// Açılan belge parolalı: parola penceresi.
/// Açılışta belge odağı aldıktan sonra açılır: yazılan parola belgeye gitmesin.
pub fn parola_sor(ui: &Uygulama, yol: PathBuf) {
    let zayif = ui.as_weak();
    slint::Timer::single_shot(std::time::Duration::from_millis(250), move || {
        let Some(ui) = zayif.upgrade() else { return };
        let ad = dosya::ad(&yol);
        ac(
            &ui,
            Pencere::ParolaSor(yol),
            Kurulum { baslik: tr("Parolalı belge"), ipucu: trf("“{}” parolayla şifrelenmiş.", &[&ad]), parola1: tr("Parola"), tamam: tr("Aç"), ..Default::default() },
        );
    });
}

pub fn onerilen_anahtar_adi() -> String {
    let ad = kuantum::kendi_anahtarim().map(|k| k.ad).unwrap_or_else(|| "anahtarim".into());
    let temiz: String = ad.chars().map(|c| if c.is_alphanumeric() || c == '-' || c == '_' { c } else { '-' }).collect();
    format!("{}.yazit-anahtar", temiz.trim_matches('-'))
}

pub fn anahtar_ver_yola(ui: &Uygulama, yol: &Path) {
    let Some(ben) = kuantum::kendi_anahtarim() else { return };
    let mut yol = yol.to_path_buf();
    if yol.extension().is_none_or(|x| x != "yazit-anahtar") {
        let mut ad = yol.file_name().unwrap_or_default().to_os_string();
        ad.push(".yazit-anahtar");
        yol.set_file_name(ad);
    }
    match std::fs::write(&yol, ben.acik().metin()) {
        Ok(()) => bildir(ui, trf("Açık anahtarınız kaydedildi: {}", &[&dosya::ad(&yol)])),
        Err(e) => bildir(ui, trf("Kaydedilemedi: {}", &[&e])),
    }
}

pub fn kisi_ekle_yoldan(ui: &Uygulama, yol: &Path) {
    let ben = kuantum::kendi_anahtarim().map(|b| b.acik());
    let m = std::fs::read_to_string(yol).unwrap_or_default();
    if let (Some(b), Some(k)) = (&ben, AcikAnahtar::metinden(&m)) {
        if *b == k {
            return bildir(ui, tr("Bu sizin kendi açık anahtarınız."));
        }
    }
    match kuantum::kisi_ekle(yol) {
        Ok(k) => {
            kisileri_yukle(true);
            // Kişiye özel penceresindeyse yeni kişi seçili gelir.
            hal(|h| {
                if let Some(s) = h.kisiler.iter_mut().find(|s| s.0 == k) {
                    s.1 = true;
                }
            });
            kisileri_goster(ui);
            bildir(ui, trf("{} eklendi. Parmak izi: {}", &[&k.ad, &k.parmak_izi()]));
        }
        Err(e) => bildir(ui, e),
    }
}
