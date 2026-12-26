//! Yapay zekâ: dikte (konuşmayı yazıya çevirme, cihazda), metin yardımcısı,
//! konudan/belgeden sunu, formül yardımcısı, konuşmacı notu ve "Belge
//! hakkında sor". Sağlayıcı yerel (Ollama, okulun yzsunucu'su) ya da genel
//! (OpenAI uyumlu, Claude) olabilir; bulut sağlayıcıya ilk gönderimde onay
//! istenir (KVKK).
//!
//! İstekler ayrı iş parçacığında çalışır; yanıt parça parça gelir ve
//! `upgrade_in_event_loop` ile arayüze yazılır. Aynı anda tek iş çalışır;
//! her işin kimliği vardır, eski işin geç gelen parçaları yok sayılır.

mod dikte;
mod istem;
pub mod saglayici;
mod ses;

use bacak_sdk::dil::{tr, trf};
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use slint::{ComponentHandle, Model, ModelRc, SharedString, VecModel};

use crate::yazim::Konum;
use crate::{Uygulama, Yazit, Zeka, ZkMesaj, ZkSesModeli};
use istem::MetinIsi;
use saglayici::{Ayar, Istek, Tur};

// dil: tablo
const DILLER: [&str; 6] = ["İngilizce", "Almanca", "Fransızca", "Arapça", "Rusça", "Türkçe"];
const SLAYT_SAYILARI: [usize; 4] = [5, 8, 10, 12];
/// Yapay zekânın kurduğu sunuların teması (Deniz).
const SUNU_TEMASI: usize = 2;

/// Sonuç penceresindeki yanıtın gideceği yer.
#[derive(Clone)]
enum Hedef {
    /// Metin bölümünde `a..b` aralığı (`tum`: seçim yoktu, bütün belge).
    Metin { is: MetinIsi, a: Konum, b: Konum, tum: bool },
    Devam,
    Formul,
    Sunu,
    Not,
}

impl Hedef {
    fn eylemler(&self) -> Vec<&'static str> {
        match self {
            Hedef::Metin { tum: true, .. } => vec![tr("İmlece ekle"), tr("Kopyala")],
            Hedef::Metin { is: MetinIsi::Ozetle, .. } => vec![tr("Altına ekle"), tr("Değiştir"), tr("Kopyala")],
            Hedef::Metin { .. } => vec![tr("Değiştir"), tr("Altına ekle"), tr("Kopyala")],
            Hedef::Devam => vec![tr("İmlece ekle"), tr("Kopyala")],
            Hedef::Formul => vec![tr("Hücreye koy"), tr("Kopyala")],
            Hedef::Sunu => vec![tr("Sunuyu oluştur")],
            Hedef::Not => vec![tr("Notlara yaz"), tr("Kopyala")],
        }
    }
}

#[derive(Clone)]
enum Giris {
    Cevir { a: Konum, b: Konum, metin: String, tum: bool },
    Istek { a: Konum, b: Konum, metin: String, tum: bool },
    Formul,
    Sunu { kaynak: Option<String> },
}

#[derive(Clone, Copy, PartialEq)]
enum DikteHedefi {
    Giris,
    Sor,
    Bolum(i32),
}

/// Bulut onayından sonra çalışacak iş.
type Bekleyen = Box<dyn FnOnce(&Uygulama)>;

struct Hal {
    ayar: Ayar,
    /// Çalışan işin kimliği ve durdurma bayrağı.
    is_kimligi: u64,
    iptal: Arc<AtomicBool>,
    calisiyor: bool,
    son: Option<(Hedef, Istek)>,
    taslak: Option<istem::SunuTaslagi>,
    giris: Option<Giris>,
    bekleyen: Option<Bekleyen>,
    sohbet: Rc<VecModel<ZkMesaj>>,
    kayit: Option<ses::Kayit>,
    kayit_baslangic: Instant,
    dikte_zamani: slint::Timer,
    dikte_hedefi: DikteHedefi,
    /// Ayar penceresinde sağlayıcılar arasında geçerken düzenlenenler.
    taslaklar: HashMap<i32, Ayar>,
    indirme_iptal: Arc<AtomicBool>,
}

thread_local! {
    static HAL: RefCell<Option<Hal>> = const { RefCell::new(None) };
}

/// Whisper'ın durdurma bayrağı ('static: C geri çağrısı tutar).
static DIKTE_IPTAL: AtomicBool = AtomicBool::new(false);

fn hal<R>(f: impl FnOnce(&mut Hal) -> R) -> R {
    HAL.with(|h| f(h.borrow_mut().as_mut().expect("zeka kurulmadı")))
}

fn z(ui: &Uygulama) -> Zeka<'_> {
    ui.global::<Zeka>()
}

fn bolum(ui: &Uygulama) -> i32 {
    ui.global::<Yazit>().get_bolum()
}

fn ses_modeli() -> usize {
    crate::ayarlar::oku("yz-ses-modeli")
        .and_then(|s| s.parse::<usize>().ok())
        .filter(|&i| i < dikte::MODELLER.len())
        .or_else(|| std::iter::once(dikte::VARSAYILAN).chain(0..dikte::MODELLER.len()).find(|&i| dikte::var_mi(i)))
        .unwrap_or(dikte::VARSAYILAN)
}

fn saglayiciyi_goster(ui: &Uygulama) {
    let (ad, bulut) = hal(|h| (h.ayar.kisa_ad(), h.ayar.bulut_mu()));
    z(ui).set_saglayici(ad.into());
    z(ui).set_bulut(bulut);
}

pub fn kur(ui: &Uygulama) {
    let sohbet = Rc::new(VecModel::<ZkMesaj>::default());
    z(ui).set_sohbet(ModelRc::from(sohbet.clone()));
    HAL.with(|h| {
        *h.borrow_mut() = Some(Hal {
            ayar: Ayar::oku(),
            is_kimligi: 0,
            iptal: Arc::new(AtomicBool::new(false)),
            calisiyor: false,
            son: None,
            taslak: None,
            giris: None,
            bekleyen: None,
            sohbet,
            kayit: None,
            kayit_baslangic: Instant::now(),
            dikte_zamani: slint::Timer::default(),
            dikte_hedefi: DikteHedefi::Bolum(0),
            taslaklar: HashMap::new(),
            indirme_iptal: Arc::new(AtomicBool::new(false)),
        })
    });
    saglayiciyi_goster(ui);
    z(ui).set_hazir_adlar(ModelRc::new(VecModel::from(saglayici::HAZIR_ADRESLER.iter().map(|(a, _)| SharedString::from(*a)).collect::<Vec<_>>())));
    z(ui).set_islemci_uygun(dikte::islemci_uygun());

    macro_rules! bagla {
        ($kayit:ident, |$ui:ident $(, $a:ident : $t:ty)*| $govde:expr) => {{
            let zayif = ui.as_weak();
            z(ui).$kayit(move |$($a: $t),*| {
                let $ui = zayif.unwrap();
                $govde
            });
        }};
    }
    bagla!(on_islem, |ui, k: SharedString| islem(&ui, &k));
    bagla!(on_sonuc_eylem, |ui, k: i32| sonuc_eylem(&ui, k));
    bagla!(on_sonuc_kapat, |ui| sonuc_kapat(&ui));
    bagla!(on_giris_tamam, |ui| giris_tamam(&ui));
    bagla!(on_giris_kapat, |ui| {
        hal(|h| h.giris = None);
        z(&ui).set_giris_acik(false);
    });
    bagla!(on_sor_gonder, |ui| sor_gonder(&ui));
    bagla!(on_sor_temizle, |_ui| {
        hal(|h| h.sohbet.set_vec(Vec::new()));
    });
    bagla!(on_sor_ekle, |ui, i: i32| sor_ekle(&ui, i));
    bagla!(on_onay, |ui, evet: bool| onay(&ui, evet));
    bagla!(on_ayar_tur_sec, |ui, i: i32| ayar_tur_sec(&ui, i));
    bagla!(on_ayar_hazir, |ui, k: i32| {
        if let Some((_, adres)) = saglayici::HAZIR_ADRESLER.get(k as usize) {
            z(&ui).set_ayar_adres((*adres).into());
            z(&ui).set_ayar_model("".into());
            z(&ui).set_ayar_modeller(ModelRc::default());
        }
    });
    bagla!(on_modelleri_getir, |ui| modelleri_getir(&ui));
    bagla!(on_baglanti_dene, |ui| baglanti_dene(&ui));
    bagla!(on_ayar_kaydet, |ui| ayar_kaydet(&ui));
    bagla!(on_ayar_kapat, |ui| z(&ui).set_ayar_acik(false));
    bagla!(on_ses_indir, |ui, k: i32| ses_indir(&ui, k as usize));
    bagla!(on_ses_sil, |ui, k: i32| {
        if let Err(e) = dikte::sil(k as usize) {
            ayar_durumu(&ui, &trf("Silinemedi: {}", &[&e]), true);
        }
        ses_modellerini_goster(&ui);
    });
    bagla!(on_ses_durdur, |_ui| hal(|h| h.indirme_iptal.store(true, Ordering::Relaxed)));
}

// ------------------------------------------------------------------ komutlar

fn islem(ui: &Uygulama, k: &str) {
    match k {
        "dikte" => dikte_degistir(ui),
        "dikte-iptal" => dikte_iptal(ui),
        "durdur" => hal(|h| h.iptal.store(true, Ordering::Relaxed)),
        "yeniden" => {
            if let Some((hedef, istek)) = hal(|h| h.son.clone()) {
                calistir(ui, hedef, istek);
            }
        }
        "ozetle" => metin_isi(ui, MetinIsi::Ozetle, true),
        "duzelt" => metin_isi(ui, MetinIsi::Duzelt, false),
        "sadelestir" => metin_isi(ui, MetinIsi::Sadelestir, false),
        "uzat" => metin_isi(ui, MetinIsi::Uzat, false),
        "resmi" => metin_isi(ui, MetinIsi::Resmi, false),
        "cevir" => {
            let Some((a, b, metin, tum)) = kaynak(ui, false) else { return };
            giris_ac(ui, Giris::Cevir { a, b, metin, tum }, tr("Çevir"), tr("Hangi dile çevrilsin?"), false, "", &DILLER, tr("Çevir"));
        }
        "istek" => {
            let Some((a, b, metin, tum)) = kaynak(ui, true) else { return };
            giris_ac(
                ui,
                Giris::Istek { a, b, metin, tum },
                tr("İstek yaz"),
                if tum { tr("Seçim yok: istek bütün belgeye uygulanır. Ne yapılsın?") } else { tr("Seçili metne ne yapılsın? Ör. “maddeler hâlinde yaz”, “5 soru çıkar”, “şiir gibi yaz”.") },
                true,
                "",
                &[],
                tr("Gönder"),
            );
        }
        "devam" => {
            let once = crate::yazim::zeka_imlecten_once(6000);
            if once.trim().is_empty() {
                crate::bildir(ui, tr("İmleçten önce metin yok: önce birkaç cümle yazın."));
                return;
            }
            calistir(ui, Hedef::Devam, istem::metin_istegi(&MetinIsi::Devam, &once));
        }
        "sunu-belgeden" => {
            let m = crate::belge_duz_metni();
            if m.trim().is_empty() {
                crate::bildir(ui, tr("Belge boş."));
                return;
            }
            let kaynak = istem::kisalt(&m, 14_000);
            giris_ac(ui, Giris::Sunu { kaynak: Some(kaynak) }, tr("Belgeden sunu"), tr("Belgenin içeriğinden yeni bir sunu hazırlanır ve yeni sekmede açılır. Kaç slayt olsun?"), false, tr("Slayt sayısı"), &["5", "8", "10", "12"], tr("Hazırla"));
        }
        "sunu" => giris_ac(ui, Giris::Sunu { kaynak: None }, tr("Konudan sunu"), tr("Konuyu ve sınıfı yazın. Ör. “6. sınıf: Hücre ve bölünmeler”."), true, tr("Slayt sayısı"), &["5", "8", "10", "12"], tr("Hazırla")),
        "formul" => {
            let hucre = crate::tablo::zeka_etkin_hucre();
            giris_ac(ui, Giris::Formul, &trf("Formül yaz ({})", &[&hucre]), tr("Ne hesaplansın? Ör. “B, C ve D sütunlarının ortalaması”, “ortalama 50 ve üstüyse Geçti, değilse Kaldı yaz”."), true, "", &[], tr("Yaz"));
        }
        "not" => {
            let (_, metin) = crate::sunum::zeka_etkin_slayt();
            if metin.trim().is_empty() {
                crate::bildir(ui, tr("Bu slaytta yazı yok."));
                return;
            }
            calistir(ui, Hedef::Not, istem::not_istegi(&metin));
        }
        "sor" => {
            let acik = !z(ui).get_sor_acik();
            if acik {
                z(ui).set_sor_konu(sor_konusu(ui).into());
            }
            z(ui).set_sor_acik(acik);
        }
        "ayar" => ayar_ac(ui),
        _ => {}
    }
}

/// Metin bölümünde üzerinde çalışılacak metin.
fn kaynak(ui: &Uygulama, belge_bossa: bool) -> Option<(Konum, Konum, String, bool)> {
    let (i, c) = crate::yazim::konum();
    let secim_var = i != c;
    match crate::yazim::zeka_kaynak(belge_bossa) {
        Some((a, b, m)) => Some((a, b, istem::kisalt(&m, 14_000), !secim_var && belge_bossa)),
        None => {
            crate::bildir(ui, tr("Önce metni seçin ya da imleci bir paragrafa koyun."));
            None
        }
    }
}

fn metin_isi(ui: &Uygulama, is: MetinIsi, belge_bossa: bool) {
    let Some((a, b, metin, tum)) = kaynak(ui, belge_bossa) else { return };
    let istek = istem::metin_istegi(&is, &metin);
    calistir(ui, Hedef::Metin { is, a, b, tum }, istek);
}

#[allow(clippy::too_many_arguments)]
fn giris_ac(ui: &Uygulama, g: Giris, baslik: &str, ipucu: &str, metinli: bool, secenek_etiket: &str, secenekler: &[&str], dugme: &str) {
    hal(|h| h.giris = Some(g));
    let a = z(ui);
    a.set_giris_baslik(baslik.into());
    a.set_giris_ipucu(ipucu.into());
    a.set_giris_metinli(metinli);
    a.set_giris_metin("".into());
    a.set_giris_secenek_etiket(secenek_etiket.into());
    a.set_giris_secenekler(ModelRc::new(VecModel::from(secenekler.iter().map(|s| SharedString::from(tr(s))).collect::<Vec<_>>())));
    a.set_giris_secenek(if secenekler.len() == 4 && secenek_etiket == tr("Slayt sayısı") { 1 } else { 0 });
    a.set_giris_dugme(dugme.into());
    a.set_giris_acik(true);
}

fn giris_tamam(ui: &Uygulama) {
    let Some(g) = hal(|h| h.giris.take()) else { return };
    let metin = z(ui).get_giris_metin().trim().to_string();
    let secenek = z(ui).get_giris_secenek().max(0) as usize;
    z(ui).set_giris_acik(false);
    match g {
        Giris::Cevir { a, b, metin: kaynak, tum } => {
            let is = MetinIsi::Cevir(DILLER.get(secenek).copied().unwrap_or(tr("İngilizce")).into());
            let istek = istem::metin_istegi(&is, &kaynak);
            calistir(ui, Hedef::Metin { is, a, b, tum }, istek);
        }
        Giris::Istek { a, b, metin: kaynak, tum } => {
            if metin.is_empty() {
                return;
            }
            let is = MetinIsi::Istek(metin);
            let istek = istem::metin_istegi(&is, &kaynak);
            calistir(ui, Hedef::Metin { is, a, b, tum }, istek);
        }
        Giris::Formul => {
            if metin.is_empty() {
                return;
            }
            let baglam = crate::tablo::zeka_baglam(80, 26);
            calistir(ui, Hedef::Formul, istem::formul_istegi(&metin, &baglam));
        }
        Giris::Sunu { kaynak } => {
            if kaynak.is_none() && metin.is_empty() {
                return;
            }
            let sayi = SLAYT_SAYILARI.get(secenek).copied().unwrap_or(8);
            calistir(ui, Hedef::Sunu, istem::sunu_istegi(&metin, kaynak.as_deref(), sayi));
        }
    }
}

// ------------------------------------------------------------------ çalıştırma

/// Bulut sağlayıcıya ilk gönderimde onay ister; onaylanınca `devam` çalışır.
fn onayla_ve(ui: &Uygulama, devam: Box<dyn FnOnce(&Uygulama)>) {
    let ayar = hal(|h| h.ayar.clone());
    let anahtar = format!("yz-bulut-onay-{}", ayar.tur.sira());
    if !ayar.bulut_mu() || crate::ayarlar::bayrak(&anahtar, false) {
        devam(ui);
        return;
    }
    hal(|h| h.bekleyen = Some(devam));
    z(ui).set_onay_metin(
        trf("Seçtiğiniz içerik {} sağlayıcısına ({}) gönderilecek ve okul ağının dışına çıkacak. \
             Öğrencilere ait kişisel verileri (ad, not, T.C. kimlik numarası…) göndermeyin (KVKK). \
             Yerel çalışmak için Ayarlar'dan Ollama ya da Okul sunucusu seçebilirsiniz. Bu soru bu sağlayıcı için bir kez sorulur.", &[&ayar.tur.ad(), &ayar.adres])
        .into(),
    );
    z(ui).set_onay_acik(true);
}

fn onay(ui: &Uygulama, evet: bool) {
    z(ui).set_onay_acik(false);
    let Some(devam) = hal(|h| h.bekleyen.take()) else { return };
    if evet {
        let tur = hal(|h| h.ayar.tur.sira());
        let _ = crate::ayarlar::yaz(&format!("yz-bulut-onay-{tur}"), "1");
        devam(ui);
    }
}

fn baslik(h: &Hedef) -> String {
    match h {
        Hedef::Metin { is, .. } => is.baslik(),
        Hedef::Devam => tr("Devamı").into(),
        Hedef::Formul => trf("Formül ({})", &[&crate::tablo::zeka_etkin_hucre()]),
        Hedef::Sunu => tr("Sunu taslağı").into(),
        Hedef::Not => tr("Konuşmacı notu").into(),
    }
}

/// İsteği sonuç penceresinde çalıştırır.
fn calistir(ui: &Uygulama, hedef: Hedef, istek: Istek) {
    if hal(|h| h.calisiyor) {
        crate::bildir(ui, tr("Önceki istek sürüyor."));
        return;
    }
    onayla_ve(
        ui,
        Box::new(move |ui: &Uygulama| {
            let a = z(ui);
            a.set_sonuc_baslik(baslik(&hedef).into());
            a.set_sonuc_metin("".into());
            a.set_sonuc_bilgi(if matches!(hedef, Hedef::Sunu) { tr("Slaytlar hazırlanıyor…").into() } else { "".into() });
            a.set_sonuc_hata(false);
            a.set_sonuc_calisiyor(true);
            a.set_sonuc_eylemler(ModelRc::default());
            a.set_sonuc_acik(true);
            let sunu = matches!(hedef, Hedef::Sunu);
            let (kimlik, iptal, ayar) = hal(|h| {
                h.is_kimligi += 1;
                h.iptal = Arc::new(AtomicBool::new(false));
                h.calisiyor = true;
                h.son = Some((hedef.clone(), istek.clone()));
                h.taslak = None;
                (h.is_kimligi, h.iptal.clone(), h.ayar.clone())
            });
            let zayif = ui.as_weak();
            std::thread::spawn(move || {
                let mut biriken = String::new();
                let mut son_gonderim = Instant::now() - Duration::from_secs(1);
                let sonuc = saglayici::sohbet(&ayar, &istek, &iptal, &mut |p| {
                    biriken.push_str(p);
                    if son_gonderim.elapsed() < Duration::from_millis(60) {
                        return;
                    }
                    son_gonderim = Instant::now();
                    let m = biriken.clone();
                    let _ = zayif.upgrade_in_event_loop(move |ui| {
                        if hal(|h| h.is_kimligi) != kimlik {
                            return;
                        }
                        if sunu {
                            z(&ui).set_sonuc_bilgi(trf("Slaytlar hazırlanıyor… ({} slayt)", &[&istem::akistaki_slayt(&m)]).into());
                        } else {
                            z(&ui).set_sonuc_metin(m.into());
                        }
                    });
                });
                let _ = zayif.upgrade_in_event_loop(move |ui| bitti(&ui, kimlik, sonuc));
            });
        }),
    );
}

fn bitti(ui: &Uygulama, kimlik: u64, sonuc: Result<String, String>) {
    let Some(hedef) = hal(|h| {
        if h.is_kimligi != kimlik {
            return None;
        }
        h.calisiyor = false;
        h.son.as_ref().map(|(hd, _)| hd.clone())
    }) else {
        return;
    };
    let a = z(ui);
    a.set_sonuc_calisiyor(false);
    let hata = |m: String| {
        a.set_sonuc_hata(true);
        a.set_sonuc_bilgi("".into());
        a.set_sonuc_metin(m.into());
    };
    let yanit = match sonuc {
        Ok(m) if m.trim().is_empty() => return hata(tr("Yanıt boş geldi; yeniden deneyin.").into()),
        Ok(m) => m,
        Err(e) => return hata(e),
    };
    let eylemler = |v: Vec<&str>| ModelRc::new(VecModel::from(v.into_iter().map(SharedString::from).collect::<Vec<_>>()));
    match &hedef {
        Hedef::Formul => match istem::formul_ayikla(&yanit) {
            Some((f, aciklama)) => match crate::tablo::zeka_formul_dene(&f) {
                Ok(f) => {
                    a.set_sonuc_metin(if aciklama.is_empty() { f.into() } else { format!("{f}\n\n{aciklama}").into() });
                    a.set_sonuc_bilgi(trf("Formül {} hücresine konur; ilk satırı değiştirebilirsiniz.", &[&crate::tablo::zeka_etkin_hucre()]).into());
                }
                Err(e) => return hata(trf("{}\n\nYanıt:\n{}", &[&e, &yanit])),
            },
            None => return hata(trf("Yanıtta formül bulunamadı.\n\nYanıt:\n{}", &[&yanit])),
        },
        Hedef::Sunu => match istem::sunu_ayikla(&yanit) {
            Ok(t) => {
                let mut ozet = format!("{}\n{}\n", t.baslik, t.alt_baslik);
                for (i, s) in t.slaytlar.iter().enumerate() {
                    ozet.push_str(&format!("\n{}. {}\n", i + 2, s.baslik));
                    for m in &s.maddeler {
                        ozet.push_str(&format!("   • {m}\n"));
                    }
                }
                a.set_sonuc_metin(ozet.trim_end().into());
                a.set_sonuc_bilgi(trf("{} slayt (başlık slaytıyla). “Sunuyu oluştur” yeni sekmede açar; konuşmacı notları da yazılır.", &[&(t.slaytlar.len() + 1)]).into());
                hal(|h| h.taslak = Some(t));
            }
            Err(e) => return hata(e),
        },
        _ => {
            a.set_sonuc_metin(yanit.into());
            a.set_sonuc_bilgi(tr("Metni pencerede düzeltebilirsiniz; eylem düzeltilmiş hâli kullanır.").into());
        }
    }
    a.set_sonuc_eylemler(eylemler(hedef.eylemler()));
}

fn sonuc_kapat(ui: &Uygulama) {
    hal(|h| {
        h.iptal.store(true, Ordering::Relaxed);
        h.is_kimligi += 1;
        h.calisiyor = false;
    });
    z(ui).set_sonuc_calisiyor(false);
    z(ui).set_sonuc_acik(false);
}

fn sonuc_eylem(ui: &Uygulama, k: i32) {
    let Some(hedef) = hal(|h| h.son.as_ref().map(|(hd, _)| hd.clone())) else { return };
    let Some(eylem) = hedef.eylemler().get(k as usize).copied() else { return };
    let metin = z(ui).get_sonuc_metin().to_string();
    if eylem == tr("Kopyala") {
        ui.invoke_panoya(metin.as_str().into());
        crate::bildir(ui, tr("Panoya kopyalandı."));
        return;
    }
    z(ui).set_sonuc_acik(false);
    match (&hedef, eylem) {
        (Hedef::Metin { a, b, .. }, e) if e == tr("Değiştir") => crate::yazim::zeka_degistir(ui, *a, *b, &metin),
        (Hedef::Metin { b, .. }, e) if e == tr("Altına ekle") => crate::yazim::zeka_alta_ekle(ui, *b, &metin),
        (_, e) if e == tr("İmlece ekle") => crate::yazim::zeka_imlece_yaz(ui, metin.trim()),
        (Hedef::Formul, _) => {
            let f = metin.lines().next().unwrap_or("").trim().to_string();
            crate::tablo::zeka_hucreye_koy(ui, &f);
        }
        (Hedef::Sunu, _) => {
            let Some(t) = hal(|h| h.taslak.take()) else { return };
            let slaytlar: Vec<(String, Vec<String>, String)> = t.slaytlar.into_iter().map(|s| (s.baslik, s.maddeler, s.notlar)).collect();
            let s = crate::sunum::zeka_sunu_kur(&t.baslik, &t.alt_baslik, &slaytlar, SUNU_TEMASI);
            crate::sunum::zeka_sunu_ac(ui, s, SUNU_TEMASI);
        }
        (Hedef::Not, _) => crate::sunum::zeka_not_yaz(ui, metin.trim(), false),
        _ => {}
    }
}

// ------------------------------------------------------------------ sohbet

fn sor_konusu(ui: &Uygulama) -> String {
    match bolum(ui) {
        1 => trf("Açık tablo: {}", &[&crate::tablo::dosya_adi()]),
        2 => trf("Açık sunu: {}", &[&crate::sunum::dosya_adi()]),
        _ => trf("Açık belge: {}", &[&ui.get_dosya_adi()]),
    }
}

fn baglam(ui: &Uygulama) -> (String, &'static str) {
    match bolum(ui) {
        1 => (crate::tablo::zeka_baglam(120, 26), tr("hesap tablosu")),
        2 => (istem::kisalt(&crate::sunum::zeka_baglam(), 14_000), "sunu"),
        _ => (istem::kisalt(&crate::belge_duz_metni(), 14_000), tr("metin belgesi")),
    }
}

fn sor_gonder(ui: &Uygulama) {
    let soru = z(ui).get_sor_girdi().trim().to_string();
    if soru.is_empty() || hal(|h| h.calisiyor) {
        return;
    }
    onayla_ve(
        ui,
        Box::new(move |ui: &Uygulama| {
            z(ui).set_sor_girdi("".into());
            z(ui).set_sor_konu(sor_konusu(ui).into());
            let (icerik, tur) = baglam(ui);
            let sistem = istem::sor_sistemi(tur, &icerik);
            let gecmis = hal(|h| {
                h.sohbet.push(ZkMesaj { ben: true, metin: soru.as_str().into() });
                let gecmis: Vec<(bool, String)> = h.sohbet.iter().map(|m| (m.ben, m.metin.to_string())).collect();
                h.sohbet.push(ZkMesaj { ben: false, metin: "".into() });
                gecmis
            });
            let istek = istem::sor_istegi(&sistem, &gecmis);
            z(ui).set_sor_calisiyor(true);
            z(ui).set_sohbet_surum(z(ui).get_sohbet_surum() + 1);
            let (kimlik, iptal, ayar) = hal(|h| {
                h.is_kimligi += 1;
                h.iptal = Arc::new(AtomicBool::new(false));
                h.calisiyor = true;
                (h.is_kimligi, h.iptal.clone(), h.ayar.clone())
            });
            let zayif = ui.as_weak();
            std::thread::spawn(move || {
                let mut biriken = String::new();
                let mut son_gonderim = Instant::now() - Duration::from_secs(1);
                let guncelle = |m: String, zayif: &slint::Weak<Uygulama>| {
                    let _ = zayif.upgrade_in_event_loop(move |ui| {
                        if hal(|h| h.is_kimligi) != kimlik {
                            return;
                        }
                        hal(|h| {
                            let n = h.sohbet.row_count();
                            if n > 0 {
                                h.sohbet.set_row_data(n - 1, ZkMesaj { ben: false, metin: m.into() });
                            }
                        });
                        z(&ui).set_sohbet_surum(z(&ui).get_sohbet_surum() + 1);
                    });
                };
                let sonuc = saglayici::sohbet(&ayar, &istek, &iptal, &mut |p| {
                    biriken.push_str(p);
                    if son_gonderim.elapsed() >= Duration::from_millis(80) {
                        son_gonderim = Instant::now();
                        guncelle(biriken.clone(), &zayif);
                    }
                });
                let son = match sonuc {
                    Ok(m) => m,
                    Err(e) => format!("⚠ {e}"),
                };
                guncelle(son, &zayif);
                let _ = zayif.upgrade_in_event_loop(move |ui| {
                    if hal(|h| h.is_kimligi) != kimlik {
                        return;
                    }
                    hal(|h| h.calisiyor = false);
                    z(&ui).set_sor_calisiyor(false);
                });
            });
        }),
    );
}

/// Sohbetteki yanıtı açık belgeye ekler.
fn sor_ekle(ui: &Uygulama, i: i32) {
    let Some(m) = hal(|h| h.sohbet.row_data(i as usize)).map(|m| m.metin.to_string()) else { return };
    match bolum(ui) {
        1 => {
            crate::tablo::zeka_dikte(ui, &m);
        }
        2 => crate::sunum::zeka_dikte(ui, &m),
        _ => {
            let (k, _) = crate::yazim::konum();
            crate::yazim::zeka_alta_ekle(ui, k, &m);
        }
    }
    crate::bildir(ui, tr("Belgeye eklendi."));
}

// ------------------------------------------------------------------ dikte

fn dikte_degistir(ui: &Uygulama) {
    match z(ui).get_dikte_durum() {
        0 => dikte_baslat(ui),
        1 => dikte_bitir(ui),
        _ => {}
    }
}

fn dikte_baslat(ui: &Uygulama) {
    if !dikte::islemci_uygun() {
        crate::bildir(ui, tr("Bu bilgisayarın işlemcisi konuşmayı yazıya çevirmeyi desteklemiyor (AVX2 gerekli)."));
        return;
    }
    let model = ses_modeli();
    if !dikte::var_mi(model) {
        ayar_ac(ui);
        ayar_durumu(ui, tr("Dikte için önce aşağıdan bir ses modeli indirin (bir kez; sonra internetsiz çalışır)."), true);
        return;
    }
    let kayit = match ses::Kayit::baslat() {
        Ok(k) => k,
        Err(e) => {
            crate::bildir(ui, e);
            return;
        }
    };
    let hedef = if z(ui).get_giris_acik() {
        DikteHedefi::Giris
    } else if z(ui).get_sor_acik() {
        DikteHedefi::Sor
    } else {
        DikteHedefi::Bolum(bolum(ui))
    };
    DIKTE_IPTAL.store(false, Ordering::Relaxed);
    z(ui).set_dikte_durum(1);
    z(ui).set_dikte_bilgi(tr("Dinliyorum… konuşun").into());
    let zayif = ui.as_weak();
    hal(|h| {
        h.kayit = Some(kayit);
        h.kayit_baslangic = Instant::now();
        h.dikte_hedefi = hedef;
        h.dikte_zamani.start(slint::TimerMode::Repeated, Duration::from_millis(100), move || {
            let Some(ui) = zayif.upgrade() else { return };
            let bilgi = hal(|h| h.kayit.as_ref().map(|k| (k.seviye(), k.sure_sn(), k.kesildi() || k.dolu())));
            let Some((seviye, sure, bitmeli)) = bilgi else { return };
            z(&ui).set_dikte_seviye(seviye.sqrt().min(1.0));
            let sn = sure as u32;
            z(&ui).set_dikte_bilgi(trf("Dinliyorum… {}:{}", &[&(sn / 60), &(format!("{:02}", sn % 60))]).into());
            if bitmeli {
                dikte_bitir(&ui);
            }
        });
    });
}

fn dikte_bitir(ui: &Uygulama) {
    let Some(kayit) = hal(|h| {
        h.dikte_zamani.stop();
        h.kayit.take()
    }) else {
        return;
    };
    let ornekler = kayit.durdur();
    let kirpik = ses::sessizligi_kirp(&ornekler).to_vec();
    if kirpik.len() < ses::ORNEK_HIZI / 2 {
        z(ui).set_dikte_durum(0);
        crate::bildir(ui, tr("Ses duyulmadı. Mikrofon açık mı? Ses düzeyini Kontrol Merkezi'nden denetleyin."));
        return;
    }
    z(ui).set_dikte_durum(2);
    z(ui).set_dikte_seviye(0.0);
    z(ui).set_dikte_bilgi(tr("Yazıya çevriliyor…").into());
    let model = ses_modeli();
    let zayif = ui.as_weak();
    std::thread::spawn(move || {
        let z2 = zayif.clone();
        let ilerleme = Box::new(move |p: i32| {
            let _ = z2.upgrade_in_event_loop(move |ui| {
                if z(&ui).get_dikte_durum() == 2 {
                    z(&ui).set_dikte_bilgi(trf("Yazıya çevriliyor… %{}", &[&p]).into());
                }
            });
        });
        let sonuc = dikte::cevir(model, &kirpik, &DIKTE_IPTAL, ilerleme);
        let _ = zayif.upgrade_in_event_loop(move |ui| dikte_bitti(&ui, sonuc));
    });
}

fn dikte_bitti(ui: &Uygulama, sonuc: Result<String, String>) {
    z(ui).set_dikte_durum(0);
    let metin = match sonuc {
        Ok(m) if m.is_empty() => {
            crate::bildir(ui, tr("Konuşma anlaşılamadı; yeniden deneyin."));
            return;
        }
        Ok(m) => m,
        Err(e) => {
            if !DIKTE_IPTAL.load(Ordering::Relaxed) {
                crate::bildir(ui, e);
            }
            return;
        }
    };
    let ekle = |eski: &str| if eski.trim().is_empty() { metin.clone() } else { format!("{} {metin}", eski.trim_end()) };
    match hal(|h| h.dikte_hedefi) {
        DikteHedefi::Giris if z(ui).get_giris_acik() => z(ui).set_giris_metin(ekle(&z(ui).get_giris_metin()).into()),
        DikteHedefi::Sor if z(ui).get_sor_acik() => z(ui).set_sor_girdi(ekle(&z(ui).get_sor_girdi()).into()),
        DikteHedefi::Bolum(1) => crate::tablo::zeka_dikte(ui, &metin),
        DikteHedefi::Bolum(2) => crate::sunum::zeka_dikte(ui, &metin),
        _ => crate::yazim::zeka_imlece_yaz(ui, &metin),
    }
}

fn dikte_iptal(ui: &Uygulama) {
    if let Some(k) = hal(|h| {
        h.dikte_zamani.stop();
        h.kayit.take()
    }) {
        drop(k);
    }
    DIKTE_IPTAL.store(true, Ordering::Relaxed);
    z(ui).set_dikte_durum(0);
}

// ------------------------------------------------------------------ ayarlar

fn ayar_durumu(ui: &Uygulama, m: &str, hata: bool) {
    z(ui).set_ayar_durum(m.into());
    z(ui).set_ayar_durum_hata(hata);
}

fn ses_modellerini_goster(ui: &Uygulama) {
    let v: Vec<ZkSesModeli> = dikte::MODELLER
        .iter()
        .enumerate()
        .map(|(i, m)| ZkSesModeli {
            ad: tr(m.ad).into(),
            aciklama: tr(m.aciklama).into(),
            boyut: format!("{} MB", m.boyut / 1_000_000).into(),
            var: dikte::var_mi(i),
        })
        .collect();
    z(ui).set_ses_modelleri(ModelRc::new(VecModel::from(v)));
}

fn alanlari_doldur(ui: &Uygulama, a: &Ayar) {
    let g = z(ui);
    g.set_ayar_tur(a.tur.sira());
    g.set_ayar_adres(a.adres.as_str().into());
    g.set_ayar_model(a.model.as_str().into());
    g.set_ayar_anahtar("".into());
    g.set_ayar_anahtar_kayitli(!a.anahtar.is_empty());
    g.set_ayar_modeller(ModelRc::default());
}

/// Penceredeki alanlardan ayar (anahtar boşsa kayıtlı olan).
fn alanlardan(ui: &Uygulama) -> Ayar {
    let g = z(ui);
    let tur = Tur::siradan(g.get_ayar_tur());
    let yazilan = g.get_ayar_anahtar().trim().to_string();
    let onceki = hal(|h| h.taslaklar.get(&tur.sira()).map(|a| a.anahtar.clone())).unwrap_or_default();
    Ayar {
        tur,
        adres: g.get_ayar_adres().trim().to_string(),
        model: g.get_ayar_model().trim().to_string(),
        anahtar: if yazilan.is_empty() { onceki } else { yazilan },
    }
}

fn ayar_ac(ui: &Uygulama) {
    let simdiki = hal(|h| {
        h.taslaklar = Tur::HEPSI.iter().map(|t| (t.sira(), Ayar::tur_icin(*t))).collect();
        let a = h.ayar.clone();
        h.taslaklar.insert(a.tur.sira(), a.clone());
        a
    });
    alanlari_doldur(ui, &simdiki);
    ayar_durumu(ui, "", false);
    z(ui).set_ses_model(ses_modeli() as i32);
    ses_modellerini_goster(ui);
    z(ui).set_ayar_acik(true);
}

fn ayar_tur_sec(ui: &Uygulama, i: i32) {
    let simdiki = alanlardan(ui);
    let yeni = hal(|h| {
        h.taslaklar.insert(simdiki.tur.sira(), simdiki);
        h.taslaklar.get(&i).cloned().unwrap_or_else(|| Ayar::tur_icin(Tur::siradan(i)))
    });
    alanlari_doldur(ui, &yeni);
    ayar_durumu(ui, "", false);
}

fn modelleri_getir(ui: &Uygulama) {
    let a = alanlardan(ui);
    z(ui).set_ayar_calisiyor(true);
    let zayif = ui.as_weak();
    std::thread::spawn(move || {
        let sonuc = saglayici::modeller(&a);
        let _ = zayif.upgrade_in_event_loop(move |ui| {
            z(&ui).set_ayar_calisiyor(false);
            match sonuc {
                Ok(v) if v.is_empty() => ayar_durumu(
                    &ui,
                    if a.tur == Tur::Ollama { tr("Ollama'da model yok. Terminalde: ollama pull qwen3:8b") } else { tr("Sağlayıcı model listesi vermedi; adı elle yazın.") },
                    true,
                ),
                Ok(v) => {
                    if z(&ui).get_ayar_model().is_empty() {
                        let tercih = v.iter().find(|m| m.to_lowercase().contains("qwen")).or_else(|| v.first()).cloned().unwrap_or_default();
                        z(&ui).set_ayar_model(tercih.into());
                    }
                    ayar_durumu(&ui, &trf("{} model bulundu; birine dokunun.", &[&v.len()]), false);
                    z(&ui).set_ayar_modeller(ModelRc::new(VecModel::from(v.into_iter().map(SharedString::from).collect::<Vec<_>>())));
                }
                Err(e) => ayar_durumu(&ui, &e, true),
            }
        });
    });
}

fn baglanti_dene(ui: &Uygulama) {
    let a = alanlardan(ui);
    z(ui).set_ayar_calisiyor(true);
    let zayif = ui.as_weak();
    std::thread::spawn(move || {
        let istek = Istek { sistem: String::new(), mesajlar: vec![(saglayici::Rol::Kullanici, "Yalnız “Tamam” yaz.".into())], json: false, en_cok: 64 };
        let bas = Instant::now();
        let sonuc = saglayici::sohbet(&a, &istek, &AtomicBool::new(false), &mut |_| {});
        let sure = bas.elapsed().as_secs_f32();
        let _ = zayif.upgrade_in_event_loop(move |ui| {
            z(&ui).set_ayar_calisiyor(false);
            match sonuc {
                Ok(m) => ayar_durumu(&ui, &trf("Bağlantı tamam ({} sn): “{}”", &[&format!("{:.1}", sure), &m.chars().take(40).collect::<String>()]), false),
                Err(e) => ayar_durumu(&ui, &e, true),
            }
        });
    });
}

fn ayar_kaydet(ui: &Uygulama) {
    let a = alanlardan(ui);
    if a.adres.is_empty() {
        ayar_durumu(ui, tr("Adres boş olamaz."), true);
        return;
    }
    // Yerel OpenAI uyumlu sunucular (LM Studio…) anahtarsız çalışır.
    if a.tur.anahtar_gerekli() && a.bulut_mu() && a.anahtar.is_empty() {
        ayar_durumu(ui, tr("Bu sağlayıcı için API anahtarı gerekli."), true);
        return;
    }
    if let Err(e) = a.kaydet() {
        ayar_durumu(ui, &trf("Kaydedilemedi: {}", &[&e]), true);
        return;
    }
    let _ = crate::ayarlar::yaz("yz-ses-modeli", &z(ui).get_ses_model().to_string());
    hal(|h| h.ayar = a);
    saglayiciyi_goster(ui);
    z(ui).set_ayar_acik(false);
    crate::bildir(ui, tr("Yapay zekâ ayarları kaydedildi."));
}

fn ses_indir(ui: &Uygulama, k: usize) {
    if z(ui).get_ses_indirilen() >= 0 {
        return;
    }
    let iptal = hal(|h| {
        h.indirme_iptal = Arc::new(AtomicBool::new(false));
        h.indirme_iptal.clone()
    });
    z(ui).set_ses_indirilen(k as i32);
    z(ui).set_ses_ilerleme(0.0);
    ayar_durumu(ui, &trf("{} ses modeli indiriliyor…", &[&dikte::MODELLER[k].ad]), false);
    let zayif = ui.as_weak();
    std::thread::spawn(move || {
        let mut son = Instant::now();
        let z2 = zayif.clone();
        let sonuc = dikte::indir(k, &iptal, &mut |o| {
            if son.elapsed() >= Duration::from_millis(150) {
                son = Instant::now();
                let _ = z2.upgrade_in_event_loop(move |ui| z(&ui).set_ses_ilerleme(o));
            }
        });
        let _ = zayif.upgrade_in_event_loop(move |ui| {
            z(&ui).set_ses_indirilen(-1);
            match sonuc {
                Ok(()) => {
                    z(&ui).set_ses_model(k as i32);
                    let _ = crate::ayarlar::yaz("yz-ses-modeli", &k.to_string());
                    ayar_durumu(&ui, tr("Ses modeli indirildi: Dikte hazır."), false);
                }
                Err(e) => ayar_durumu(&ui, &e, true),
            }
            ses_modellerini_goster(&ui);
        });
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Elle: YAZIT_SES=ornek.raw (s16le 16 kHz tek kanal) cargo test --release -- --ignored dikte_dener --nocapture
    #[test]
    #[ignore]
    fn dikte_dener() {
        static IPTAL: AtomicBool = AtomicBool::new(false);
        let yol = std::env::var("YAZIT_SES").expect("YAZIT_SES");
        let b = std::fs::read(yol).unwrap();
        let o: Vec<f32> = b.as_chunks::<2>().0.iter().map(|c| i16::from_le_bytes(*c) as f32 / 32768.0).collect();
        let k = ses::sessizligi_kirp(&o);
        let bas = Instant::now();
        let m = dikte::cevir(ses_modeli_test(), k, &IPTAL, Box::new(|_| {})).unwrap();
        println!("{:.1} sn ses → {:.1} sn: {m}", k.len() as f32 / 16000.0, bas.elapsed().as_secs_f32());
        assert!(!m.is_empty());
    }

    #[test]
    fn yapay_zeka_formulu_dogrulanir() {
        let f = crate::tablo::zeka_formul_dene("=Eğer(ORTALAMA(B2;C2)>=50;\"Geçti\";\"Kaldı\")").unwrap();
        assert!(f.starts_with('=') && f.to_uppercase().contains("ORTALAMA"), "{f}");
        assert!(crate::tablo::zeka_formul_dene("=TOPLA(B2:B9").is_err() || crate::tablo::zeka_formul_dene("merhaba").is_err());
        assert!(crate::tablo::zeka_formul_dene("merhaba").is_err());
    }

    fn ses_modeli_test() -> usize {
        std::env::var("YAZIT_SES_MODELI").ok().and_then(|s| s.parse().ok()).unwrap_or(dikte::VARSAYILAN)
    }

    /// Elle: YAZIT_YZSUNUCU=http://127.0.0.1:8799 cargo test -- --ignored yzsunucu_dener --nocapture
    #[test]
    #[ignore]
    fn yzsunucu_dener() {
        let a = Ayar { tur: Tur::Yzsunucu, adres: std::env::var("YAZIT_YZSUNUCU").expect("YAZIT_YZSUNUCU"), model: String::new(), anahtar: String::new() };
        println!("modeller: {:?}", saglayici::modeller(&a));
        let mut parca = 0;
        let s = saglayici::sohbet(&a, &istem::sunu_istegi("4. sınıf: Mevsimler", None, 3), &AtomicBool::new(false), &mut |_| parca += 1).unwrap();
        let t = istem::sunu_ayikla(&s).unwrap();
        println!("sunu ({parca} parça): {} / {} slayt", t.baslik, t.slaytlar.len());
        assert!(!t.slaytlar.is_empty());
    }

    /// Elle: cargo test -- --ignored ollama_dener --nocapture (yerelde Ollama gerekli)
    #[test]
    #[ignore]
    fn ollama_dener() {
        let a = Ayar { tur: Tur::Ollama, adres: "http://localhost:11434".into(), model: std::env::var("YAZIT_MODEL").unwrap_or("qwen2.5-coder:14b".into()), anahtar: String::new() };
        println!("modeller: {:?}", saglayici::modeller(&a));
        let mut parca = 0;
        let m = saglayici::sohbet(&a, &istem::metin_istegi(&MetinIsi::Duzelt, "bugun okula gitdim ve arkadaşlarımla oyun oynadık ama hava cok soguktu"), &AtomicBool::new(false), &mut |_| parca += 1).unwrap();
        println!("düzelt ({parca} parça): {m}");
        let f = saglayici::sohbet(&a, &istem::formul_istegi("B ve C sütunlarının ortalaması 50 ve üstüyse Geçti değilse Kaldı", "\tA\tB\tC\n1\tAd\tSınav1\tSınav2\n2\tAli\t40\t70\n"), &AtomicBool::new(false), &mut |_| {}).unwrap();
        println!("formül yanıtı: {f}\nayıklanan: {:?}", istem::formul_ayikla(&f));
        let s = saglayici::sohbet(&a, &istem::sunu_istegi("5. sınıf: Su döngüsü", None, 4), &AtomicBool::new(false), &mut |_| {}).unwrap();
        let t = istem::sunu_ayikla(&s).unwrap();
        println!("sunu: {} / {} slayt", t.baslik, t.slaytlar.len());
        assert!(!t.slaytlar.is_empty());
    }
}
