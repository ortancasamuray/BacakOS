//! Açık belgelerin sekmeleri (şeridin üstündeki satır).
//!
//! Etkin sekmenin belgesi bölümünün canlı durumundadır (Metin: `Durum`,
//! Hesap Tablosu: `tablo::Hal`); öbür sekmeler saklanmış kayıt tutar. Sekme
//! değişince etkin belge saklanır, seçilenin kaydı canlı duruma geri konur.

use bacak_sdk::dil::tr;
use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::rc::Rc;

use slint::{ComponentHandle, ModelRc, SharedString, VecModel};

use crate::belge::{self, Bilgi, Kaynak, Paragraf};
use crate::yazim::Konum;
use crate::{dosya, durum, ofis_sifre, sunum, tablo, Anlik, BelgeSekmesi, Uygulama, Yazit};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tur {
    Metin,
    Tablo,
    Sunum,
}

/// `Yazit.bolum` değeri.
fn bolum(t: Tur) -> i32 {
    match t {
        Tur::Metin => 0,
        Tur::Tablo => 1,
        Tur::Sunum => 2,
    }
}

/// Arkadaki Metin belgesi.
pub struct MetinKayit {
    paragraflar: Vec<Paragraf>,
    geri: Vec<Anlik>,
    ileri: Vec<Anlik>,
    son: Option<Anlik>,
    imlec: Konum,
    capa: Konum,
    yol: Option<PathBuf>,
    degisik: bool,
    kaynak: Option<Rc<Kaynak>>,
    ust: Bilgi,
    alt: Bilgi,
    sayfa: belge::Sayfa,
    sifre: dosya::Sifre,
    imzala: bool,
    koruma: Option<ofis_sifre::Koruma>,
    koruma_degisti: bool,
    imza: crate::koruma::Imzalar,
}

enum Kayit {
    Metin(Box<MetinKayit>),
    Tablo(Box<tablo::Kayit>),
    Sunum(Box<sunum::Kayit>),
}

struct Sekme {
    tur: Tur,
    /// Etkin sekmede `None` (belge canlı durumdadır).
    kayit: Option<Kayit>,
}

thread_local! {
    static LISTE: RefCell<Vec<Sekme>> = const { RefCell::new(Vec::new()) };
    static ETKIN: Cell<usize> = const { Cell::new(0) };
}

fn liste<R>(f: impl FnOnce(&mut Vec<Sekme>) -> R) -> R {
    LISTE.with(|l| f(&mut l.borrow_mut()))
}

fn etkin() -> usize {
    ETKIN.with(Cell::get)
}

fn etkin_yap(i: usize) {
    ETKIN.with(|e| e.set(i));
}

pub fn etkin_tur() -> Option<Tur> {
    liste(|l| l.get(etkin()).map(|s| s.tur))
}

pub fn bos_mu() -> bool {
    liste(|l| l.is_empty())
}

// ---------------------------------------------------------------- canlı durum

fn canli_ad(tur: Tur) -> String {
    match tur {
        Tur::Metin => durum(|d| d.yol.as_deref().map_or_else(|| tr("Adsız belge").to_string(), dosya::ad)),
        Tur::Tablo => tablo::dosya_adi(),
        Tur::Sunum => sunum::dosya_adi(),
    }
}

fn canli_degisik(tur: Tur) -> bool {
    match tur {
        Tur::Metin => durum(|d| d.degisik),
        Tur::Tablo => tablo::degisik_mi(),
        Tur::Sunum => sunum::degisik_mi(),
    }
}

fn canli_yol(tur: Tur) -> Option<PathBuf> {
    match tur {
        Tur::Metin => durum(|d| d.yol.clone()),
        Tur::Tablo => tablo::yol(),
        Tur::Sunum => sunum::yol(),
    }
}

fn metin_sakla() -> MetinKayit {
    let imza = crate::koruma::imza_al();
    durum(|d| MetinKayit {
        paragraflar: d.paragraflar.clone(),
        geri: std::mem::take(&mut d.geri),
        ileri: std::mem::take(&mut d.ileri),
        son: d.son.take(),
        imlec: d.imlec,
        capa: d.capa,
        yol: d.yol.take(),
        degisik: std::mem::take(&mut d.degisik),
        kaynak: d.kaynak.take(),
        ust: d.ust.clone(),
        alt: d.alt.clone(),
        sayfa: d.sayfa.clone(),
        sifre: std::mem::replace(&mut d.sifre, dosya::Sifre::Yok),
        imzala: std::mem::take(&mut d.imzala),
        koruma: d.koruma.take(),
        koruma_degisti: std::mem::take(&mut d.koruma_degisti),
        imza,
    })
}

fn metin_geri_yukle(ui: &Uygulama, k: MetinKayit) {
    durum(|d| {
        d.kaynak = k.kaynak;
        d.ust = k.ust;
        d.alt = k.alt;
        d.sayfa = k.sayfa;
        d.koruma = k.koruma;
        d.koruma_degisti = k.koruma_degisti;
        d.sifre = k.sifre;
        d.imzala = k.imzala;
        d.yazi_bicimi = None;
        d.hedef_x = None;
        d.yazi_suruyor = false;
        d.imlec = Konum::default();
        d.capa = Konum::default();
    });
    crate::ekle::bilgileri_goster(ui);
    crate::tasarim::goster(ui);
    crate::hepsini_koy(k.paragraflar);
    durum(|d| {
        let n = d.paragraflar.len();
        d.imlec = k.imlec.min_konum(n);
        d.capa = k.capa.min_konum(n);
        d.geri = k.geri;
        d.ileri = k.ileri;
        d.son = k.son;
        d.yol = k.yol.clone();
        d.degisik = k.degisik;
    });
    crate::bul::yenile(ui);
    crate::kaynakca::guncelle(ui);
    crate::gorunum::basliklari_guncelle(ui);
    ui.set_dosya_adi(k.yol.as_deref().map_or_else(|| tr("Adsız belge").to_string(), dosya::ad).into());
    ui.set_degisik(k.degisik);
    crate::sayaci_guncelle(ui);
    crate::koruma::imza_koy(ui, k.imza);
    let (p, b) = durum(|d| (d.imlec.p, d.imlec.b as i32));
    crate::odakla(ui, p, b);
}

/// Etkin belgeyi kaydına alır (sekme listesinde yerinde kalır).
fn etkini_sakla(ui: &Uygulama) {
    let Some(tur) = etkin_tur() else { return };
    let kayit = match tur {
        Tur::Metin => Kayit::Metin(Box::new(metin_sakla())),
        Tur::Tablo => Kayit::Tablo(Box::new(tablo::sakla(ui))),
        Tur::Sunum => Kayit::Sunum(Box::new(sunum::sakla(ui))),
    };
    let e = etkin();
    liste(|l| l[e].kayit = Some(kayit));
}

/// `i` sekmesinin kaydını canlı duruma koyar ve onu etkin yapar.
fn yukle(ui: &Uygulama, i: usize) {
    etkin_yap(i);
    let (tur, kayit) = liste(|l| (l[i].tur, l[i].kayit.take()));
    ui.global::<Yazit>().set_bolum(bolum(tur));
    match kayit {
        Some(Kayit::Metin(k)) => metin_geri_yukle(ui, *k),
        Some(Kayit::Tablo(k)) => tablo::geri_yukle(ui, *k),
        Some(Kayit::Sunum(k)) => sunum::geri_yukle(ui, *k),
        None => {}
    }
    goster(ui);
}

// ---------------------------------------------------------------- işlemler

/// Sekme satırını yeniler.
pub fn goster(ui: &Uygulama) {
    let e = etkin();
    let Ok(ogeler) = LISTE.with(|l| {
        let l = l.try_borrow()?;
        Ok::<_, std::cell::BorrowError>(
            l.iter()
                .enumerate()
                .map(|(i, s)| {
                    let (ad, degisik) = match &s.kayit {
                        _ if i == e => (canli_ad(s.tur), canli_degisik(s.tur)),
                        Some(Kayit::Metin(k)) => (k.yol.as_deref().map_or_else(|| tr("Adsız belge").to_string(), dosya::ad), k.degisik),
                        Some(Kayit::Tablo(k)) => (k.ad(), k.degisik()),
                        Some(Kayit::Sunum(k)) => (k.ad(), k.degisik()),
                        None => (String::new(), false),
                    };
                    BelgeSekmesi { ad: SharedString::from(ad), tur: bolum(s.tur), degisik }
                })
                .collect::<Vec<_>>(),
        )
    }) else {
        return;
    };
    let y = ui.global::<Yazit>();
    y.set_sekmeler(ModelRc::new(VecModel::from(ogeler)));
    y.set_etkin_sekme(e as i32);
}

pub fn sec(ui: &Uygulama, i: usize) {
    if i == etkin() || i >= liste(|l| l.len()) {
        return;
    }
    etkini_sakla(ui);
    yukle(ui, i);
}

/// Açılacak belge için sekme hazırlar: etkin sekme boş ve el değmemişse o
/// kullanılır, değilse etkin olanın yanına yeni sekme açılır. Sonra çağıran
/// belgeyi canlı duruma yükler.
pub fn yer_ac(ui: &Uygulama, tur: Tur) {
    ui.global::<Yazit>().set_baslangic(false);
    ui.global::<Yazit>().set_bolum(bolum(tur));
    if bos_mu() {
        liste(|l| l.push(Sekme { tur, kayit: None }));
        etkin_yap(0);
        return;
    }
    let e = etkin();
    let et = liste(|l| l[e].tur);
    if canli_yol(et).is_none() && !canli_degisik(et) {
        liste(|l| l[e].tur = tur);
        return;
    }
    etkini_sakla(ui);
    liste(|l| l.insert(e + 1, Sekme { tur, kayit: None }));
    etkin_yap(e + 1);
}

/// Boş yeni belge sekmesi (başlangıç ekranı ve Yeni düğmeleri).
/// Verilen belgeyle (şablondan) yeni, adsız metin sekmesi.
pub fn yeni_belgeyle(ui: &Uygulama, b: belge::Belge) {
    if !bos_mu() {
        etkini_sakla(ui);
        let e = etkin();
        liste(|l| l.insert(e + 1, Sekme { tur: Tur::Metin, kayit: None }));
        etkin_yap(e + 1);
        ui.global::<Yazit>().set_baslangic(false);
        ui.global::<Yazit>().set_bolum(bolum(Tur::Metin));
    } else {
        yer_ac(ui, Tur::Metin);
    }
    crate::belge_yukle(ui, b, None);
    goster(ui);
}

pub fn yeni(ui: &Uygulama, tur: Tur) {
    // Boş sekme yeniden kullanılmasın: Yeni her zaman yeni sekmedir.
    if !bos_mu() {
        etkini_sakla(ui);
        let e = etkin();
        liste(|l| l.insert(e + 1, Sekme { tur, kayit: None }));
        etkin_yap(e + 1);
        ui.global::<Yazit>().set_baslangic(false);
        ui.global::<Yazit>().set_bolum(bolum(tur));
    } else {
        yer_ac(ui, tur);
    }
    match tur {
        Tur::Metin => crate::belge_yukle(ui, belge::Belge::default(), None),
        Tur::Tablo => tablo::yeni_kitap(ui),
        Tur::Sunum => sunum::yeni_sunum(ui),
    }
    goster(ui);
}

/// Dosya bir sekmede zaten açıksa o sekmeye geçer.
pub fn acik_sekmeye_gec(ui: &Uygulama, yol: &Path) -> bool {
    let ayni = |a: &Path| a == yol || (a.canonicalize().ok().is_some_and(|x| Some(x) == yol.canonicalize().ok()));
    let e = etkin();
    let bulunan = liste(|l| {
        l.iter().enumerate().position(|(i, s)| {
            let y: Option<PathBuf> = match &s.kayit {
                _ if i == e => None,
                Some(Kayit::Metin(k)) => k.yol.clone(),
                Some(Kayit::Tablo(k)) => k.yol().map(Path::to_path_buf),
                Some(Kayit::Sunum(k)) => k.yol().map(Path::to_path_buf),
                None => None,
            };
            y.is_some_and(|y| ayni(&y))
        })
    });
    let bulunan = bulunan.or_else(|| etkin_tur().and_then(canli_yol).filter(|y| ayni(y)).map(|_| e));
    match bulunan {
        Some(i) => {
            sec(ui, i);
            true
        }
        None => false,
    }
}

/// Etkin sekmeyi kapatır (soru sorulmuşsa yanıtlanmıştır).
pub fn etkini_kapat(ui: &Uygulama) {
    if bos_mu() {
        return;
    }
    let e = etkin();
    let tur = liste(|l| l.remove(e).tur);
    // Canlı durumda kalan belge temizlenir.
    match tur {
        Tur::Metin => {
            crate::belge_yukle(ui, belge::Belge::default(), None);
        }
        Tur::Tablo => tablo::yeni_kitap(ui),
        Tur::Sunum => sunum::yeni_sunum(ui),
    }
    let n = liste(|l| l.len());
    if n == 0 {
        etkin_yap(0);
        ui.global::<Yazit>().set_baslangic(true);
        goster(ui);
    } else {
        yukle(ui, e.min(n - 1));
    }
}

/// Kaydedilmemiş değişikliği olan ilk sekme.
pub fn degisik_sekme() -> Option<usize> {
    let e = etkin();
    let et = etkin_tur();
    liste(|l| {
        l.iter().enumerate().position(|(i, s)| match &s.kayit {
            _ if i == e => et.is_some_and(canli_degisik),
            Some(Kayit::Metin(k)) => k.degisik,
            Some(Kayit::Tablo(k)) => k.degisik(),
            Some(Kayit::Sunum(k)) => k.degisik(),
            None => false,
        })
    })
}

pub fn kur(ui: &Uygulama) {
    let y = ui.global::<Yazit>();
    let z = ui.as_weak();
    y.on_sekme_sec(move |i| {
        if let Some(ui) = z.upgrade() {
            sec(&ui, i.max(0) as usize);
        }
    });
    let z = ui.as_weak();
    y.on_sekme_kapat(move |i| {
        if let Some(ui) = z.upgrade() {
            crate::sekme_kapat(&ui, i.max(0) as usize);
        }
    });
    let z = ui.as_weak();
    y.on_yeni_sekme(move |b| {
        if let Some(ui) = z.upgrade() {
            yeni(&ui, match b {
                1 => Tur::Tablo,
                2 => Tur::Sunum,
                _ => Tur::Metin,
            });
        }
    });
}
