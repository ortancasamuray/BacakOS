//! Ajanda: ay görünümü, günün ve yaklaşan 30 günün kayıtları, yineleme,
//! hatırlatma. Kayıtlar `$XDG_DATA_HOME/yazit/ajanda.ics` dosyasındadır
//! (bkz. `defter.rs`); her işlem dosyayı yeniden okur, iki Yazıt penceresi
//! birbirinin kaydını ezmez.

mod defter;

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Duration;

use bacak_sdk::dil::{tr, trf};
use chrono::{Datelike, NaiveDate, NaiveDateTime, NaiveTime, Timelike};
use slint::{ComponentHandle, Model, ModelRc, SharedString, VecModel};

use crate::belge::{Belge, Paragraf, Stil};
use crate::takvim::{ay_basi, ay_kaydir, baslik, haftalar, tarih_yaz, uzaklik};
use crate::{cizelge, AjGun, AjKayit, Ajanda, SunumArayuz, Uygulama, Yazit};
use defter::{Defter, Kayit, Tekrar};

/// "Yaklaşan" listesinin gün sayısı.
const YAKLASAN: i64 = 30;
/// Son hatırlatma denetiminin anı (`ayarlar`).
const SON_AYAR: &str = "ajanda-son";
const AN: &str = "%Y-%m-%dT%H:%M:%S";
/// Yazıt kapalıyken geçen hatırlatmalardan en çok bu kadar eskisi gösterilir.
const GECIKME_SAAT: i64 = 24;

/// Hatırlatma seçenekleri (ilki "yok"): saatli ve tüm gün kayıtlar için.
const SAATLI: [i64; 4] = [0, -10, -60, -1440];
/// O gün 08.00 ve bir önceki gün 08.00.
const TUM_GUN: [i64; 2] = [480, -960];

#[derive(Clone, Copy, Default)]
struct Hal {
    /// Görünen ayın ilk günü ve seçili gün.
    bas: NaiveDate,
    secili: NaiveDate,
    yaklasan: bool,
}

/// Kayıt penceresindeki kayıt; `gun`: listede dokunulan gün.
#[derive(Clone, Default)]
struct Form {
    kayit: Kayit,
    gun: NaiveDate,
    saatli: bool,
}

thread_local! {
    static HAL: Cell<Hal> = Cell::new(Hal::default());
    static FORM: RefCell<Form> = RefCell::new(Form::default());
    static SON: Cell<Option<NaiveDateTime>> = const { Cell::new(None) };
    static SAAT: slint::Timer = slint::Timer::default();
}

fn simdi() -> NaiveDateTime {
    chrono::Local::now().naive_local()
}

fn bugun() -> NaiveDate {
    simdi().date()
}

fn saat_yaz(z: NaiveTime) -> String {
    z.format("%H:%M").to_string()
}

/// "9", "930", "9.30", "09:30" → saat. Boş metin `Ok(None)`.
fn saat_oku(s: &str) -> Result<Option<NaiveTime>, ()> {
    let s = s.trim();
    if s.is_empty() {
        return Ok(None);
    }
    let (a, b) = match s.split_once([':', '.', ' ']) {
        Some(x) => x,
        None if s.is_ascii() && s.len() > 2 => s.split_at(s.len() - 2),
        None => (s, "0"),
    };
    let sayi = |x: &str| x.bytes().all(|h| h.is_ascii_digit()).then(|| x.parse().ok()).flatten().ok_or(());
    NaiveTime::from_hms_opt(sayi(a)?, sayi(b)?, 0).map(Some).ok_or(())
}

fn hatirlatma_adlari(saatli: bool) -> Vec<&'static str> {
    if saatli {
        vec![tr("Yok"), tr("Vaktinde"), tr("10 dakika önce"), tr("1 saat önce"), tr("1 gün önce")]
    } else {
        vec![tr("Yok"), tr("O gün 08.00"), tr("Bir gün önce 08.00")]
    }
}

fn hatirlatmalar(saatli: bool) -> &'static [i64] {
    if saatli { &SAATLI } else { &TUM_GUN }
}

fn satir(t: NaiveDate, k: &Kayit, ust: String) -> AjKayit {
    let mut bilgi = Vec::new();
    if k.tekrar != Tekrar::Yok {
        bilgi.push(k.tekrar.ad().to_string());
    }
    if let Some(m) = k.hatirlat {
        let ad = hatirlatmalar(k.saat.is_some()).iter().position(|x| *x == m).map_or(tr("Özel"), |n| hatirlatma_adlari(k.saat.is_some())[n + 1]);
        bilgi.push(trf("Hatırlatma: {}", &[&ad]));
    }
    AjKayit {
        kimlik: k.kimlik.as_str().into(),
        gun: t.to_string().into(),
        ust: ust.into(),
        saat: k.saat.map_or_else(|| tr("Tüm gün").to_string(), saat_yaz).into(),
        bitis: k.bitis.map(saat_yaz).unwrap_or_default().into(),
        baslik: k.baslik.as_str().into(),
        aciklama: k.aciklama.as_str().into(),
        bilgi: bilgi.join(" · ").into(),
        tamam: k.tamam.contains(&t),
    }
}

fn goster(ui: &Uygulama) {
    let g = ui.global::<Ajanda>();
    let d = match defter::yukle(&defter::yol()) {
        Ok(d) => {
            g.set_hata("".into());
            d
        }
        Err(e) => {
            g.set_hata(e.into());
            Defter::default()
        }
    };
    let h = HAL.get();
    let bugun = bugun();
    let ilk = h.bas - chrono::Duration::days(h.bas.weekday().num_days_from_monday() as i64);
    let gunler: Vec<AjGun> = (0..42)
        .map(|n| {
            let t = ilk + chrono::Duration::days(n);
            let l = d.gunun(t);
            AjGun {
                gun: t.day() as i32,
                bu_ay: t.year() == h.bas.year() && t.month() == h.bas.month(),
                bugun: t == bugun,
                hafta_sonu: n % 7 >= 5,
                secili: t == h.secili,
                sayi: l.len() as i32,
                bekleyen: l.iter().any(|k| !k.tamam.contains(&t)),
            }
        })
        .collect();
    let kayitlar: Vec<AjKayit> = if h.yaklasan {
        let mut onceki = None;
        d.aralik(bugun, YAKLASAN)
            .into_iter()
            .map(|(t, k)| {
                let ust = if onceki.replace(t) == Some(t) { String::new() } else { format!("{} · {}", tarih_yaz(t, 2), uzaklik(t, bugun)) };
                satir(t, k, ust)
            })
            .collect()
    } else {
        d.gunun(h.secili).into_iter().map(|k| satir(h.secili, k, String::new())).collect()
    };
    g.set_gunler(ModelRc::new(VecModel::from(gunler)));
    g.set_baslik(baslik(h.bas).into());
    g.set_yaklasan(h.yaklasan);
    if h.yaklasan {
        g.set_gun_metin(tr("Yaklaşan kayıtlar").into());
        g.set_gun_bilgi(trf("Önümüzdeki {} gün", &[&YAKLASAN]).into());
    } else {
        g.set_gun_metin(tarih_yaz(h.secili, 2).into());
        g.set_gun_bilgi(uzaklik(h.secili, bugun).into());
    }
    g.set_kayitlar(ModelRc::new(VecModel::from(kayitlar)));
}

/// Dosyayı okur, değiştirir, yazar. Okunamayan dosyaya dokunulmaz.
fn degistir(ui: &Uygulama, f: impl FnOnce(&mut Defter)) -> Result<(), String> {
    // Bekleyen hatırlatma, denetim anı ilerleyince yitmesin.
    hatirlatma_denetle(ui);
    let yol = defter::yol();
    let mut d = defter::yukle(&yol)?;
    f(&mut d);
    defter::kaydet(&yol, &d)?;
    if !ui.global::<SunumArayuz>().get_sunuyor() {
        son_yaz(simdi());
    }
    Ok(())
}

/// Başarısızsa bildirir; her durumda ekranı yeniler.
fn uygula(ui: &Uygulama, f: impl FnOnce(&mut Defter)) {
    if let Err(e) = degistir(ui, f) {
        crate::bildir(ui, e);
    }
    goster(ui);
}

pub fn ac(ui: &Uygulama) {
    let t = bugun();
    HAL.set(Hal { bas: ay_basi(t), secili: t, yaklasan: false });
    goster(ui);
    let g = ui.global::<Ajanda>();
    g.set_form_acik(false);
    g.set_sil_acik(false);
    g.set_acik(true);
}

fn kapat(ui: &Uygulama) {
    ui.global::<Ajanda>().set_acik(false);
    if !ui.global::<Yazit>().get_baslangic() {
        crate::takvim::odagi_geri_ver(ui);
    }
}

fn gune_git(ui: &Uygulama, t: Option<NaiveDate>) {
    if let Some(t) = t.filter(|t| (1..=9999).contains(&t.year())) {
        HAL.set(Hal { bas: ay_basi(t), secili: t, yaklasan: false });
        goster(ui);
    }
}

// -------------------------------------------------------------- kayıt penceresi

fn form_ac(ui: &Uygulama, kayit: Kayit, gun: NaiveDate) {
    let g = ui.global::<Ajanda>();
    let saatli = kayit.saat.is_some();
    g.set_f_yeni(kayit.kimlik.is_empty());
    g.set_f_baslik(kayit.baslik.as_str().into());
    g.set_f_aciklama(kayit.aciklama.as_str().into());
    g.set_f_gun(tarih_yaz(kayit.gun, 2).into());
    g.set_f_bas(kayit.saat.map(saat_yaz).unwrap_or_default().into());
    g.set_f_bit(kayit.bitis.map(saat_yaz).unwrap_or_default().into());
    g.set_f_tekrarlar(adlar(Tekrar::HEPSI.iter().map(|t| t.ad())));
    g.set_f_tekrar(kayit.tekrar.sira());
    g.set_f_hata("".into());
    let secenek = hatirlatmalar(saatli);
    let mut ad = hatirlatma_adlari(saatli);
    let sira = match kayit.hatirlat {
        None => 0,
        Some(m) => secenek.iter().position(|x| *x == m).unwrap_or_else(|| {
            // Başka bir programın yazdığı süre: seçim değişmedikçe korunur.
            ad.push(tr("Özel"));
            secenek.len()
        }) + 1,
    };
    g.set_f_hatirlatmalar(adlar(ad.into_iter()));
    g.set_f_hatirlat(sira as i32);
    FORM.set(Form { kayit, gun, saatli });
    g.set_form_acik(true);
}

fn adlar(l: impl Iterator<Item = &'static str>) -> ModelRc<SharedString> {
    ModelRc::new(VecModel::from(l.map(SharedString::from).collect::<Vec<_>>()))
}

fn duzenle(ui: &Uygulama, kimlik: &str, gun: &str) {
    let Ok(gun) = gun.parse::<NaiveDate>() else { return };
    match defter::yukle(&defter::yol()) {
        Ok(d) => match d.bul(kimlik) {
            Some(k) => form_ac(ui, k.clone(), gun),
            None => goster(ui),
        },
        Err(e) => crate::bildir(ui, e),
    }
}

/// Saat yazılınca/silinince hatırlatma seçenekleri değişir.
fn saat_degisti(ui: &Uygulama) {
    let g = ui.global::<Ajanda>();
    let saatli = !g.get_f_bas().trim().is_empty();
    if FORM.with_borrow_mut(|f| std::mem::replace(&mut f.saatli, saatli)) != saatli {
        g.set_f_hatirlatmalar(adlar(hatirlatma_adlari(saatli).into_iter()));
        g.set_f_hatirlat(g.get_f_hatirlat().min(1));
    }
}

fn saat_kaydir(ui: &Uygulama, bitis: bool, dakika: i32) {
    let g = ui.global::<Ajanda>();
    let bas = saat_oku(&g.get_f_bas()).ok().flatten();
    let eski = saat_oku(&if bitis { g.get_f_bit() } else { g.get_f_bas() }).ok().flatten();
    let dk = |z: NaiveTime| (z.hour() * 60 + z.minute()) as i32;
    let yeni = match eski {
        Some(z) => dk(z) + dakika,
        // Boş kutu: bitiş başlangıçtan bir saat sonra; başlangıç bugünse sıradaki saat başı.
        None if bitis => bas.map_or(600, dk) + 60,
        None if FORM.with_borrow(|f| f.kayit.gun) == bugun() => (simdi().hour() as i32 + 1) * 60,
        None => 540,
    }
    .clamp(0, 1439);
    let m: SharedString = format!("{:02}:{:02}", yeni / 60, yeni % 60).into();
    if bitis {
        g.set_f_bit(m);
    } else {
        // Süre korunsun: bitiş de aynı kadar kayar.
        if let (Some(e), Some(b)) = (eski, saat_oku(&g.get_f_bit()).ok().flatten()) {
            let b = (dk(b) + yeni - dk(e)).clamp(0, 1439);
            g.set_f_bit(format!("{:02}:{:02}", b / 60, b % 60).into());
        }
        g.set_f_bas(m);
        saat_degisti(ui);
    }
}

/// Penceredeki değerlerle kayıt.
fn formu_oku(ui: &Uygulama) -> Result<Kayit, &'static str> {
    let g = ui.global::<Ajanda>();
    let mut k = FORM.with_borrow(|f| f.kayit.clone());
    k.baslik = g.get_f_baslik().trim().to_string();
    if k.baslik.is_empty() {
        return Err(tr("Ne yapılacağını yazın."));
    }
    k.aciklama = g.get_f_aciklama().trim().to_string();
    let hata = |()| tr("Saat anlaşılmadı; 09:30 gibi yazın.");
    k.saat = saat_oku(&g.get_f_bas()).map_err(hata)?;
    k.bitis = if k.saat.is_some() { saat_oku(&g.get_f_bit()).map_err(hata)? } else { None };
    if k.bitis.is_some() && k.bitis <= k.saat {
        return Err(tr("Bitiş saati başlangıçtan sonra olmalı."));
    }
    k.tekrar = Tekrar::HEPSI[g.get_f_tekrar().clamp(0, 5) as usize];
    k.hatirlat = match g.get_f_hatirlat() {
        n if n <= 0 => None,
        n => hatirlatmalar(k.saat.is_some()).get(n as usize - 1).copied().or(k.hatirlat),
    };
    Ok(k)
}

fn form_kaydet(ui: &Uygulama) {
    let g = ui.global::<Ajanda>();
    let mut k = match formu_oku(ui) {
        Ok(k) => k,
        Err(e) => return g.set_f_hata(e.into()),
    };
    let (ilk, dokunulan) = FORM.with_borrow(|f| (f.kayit.gun, f.gun));
    let id = k.kimlik.clone();
    let gun = k.gun;
    let sonuc = degistir(ui, move |d| {
        // Pencere açıkken değişmiş olabilecek işaretler dosyadan alınır.
        if let Some(e) = d.bul(&k.kimlik) {
            k.haric = e.haric.clone();
            k.tamam = e.tamam.clone();
            if e.tekrar == Tekrar::Yok && e.gun != k.gun && k.tamam.remove(&e.gun) {
                k.tamam.insert(k.gun);
            }
        }
        if k.tekrar == Tekrar::Yok {
            k.son = None;
            k.haric.clear();
        } else if k.son.is_some_and(|s| s < k.gun) {
            k.son = None;
        }
        d.koy(k);
    });
    match sonuc {
        Err(e) => g.set_f_hata(e.into()),
        Ok(()) => {
            g.set_form_acik(false);
            // Kaydedilen gün görünsün (yinelenende dokunulan güne dönülür).
            if !HAL.get().yaklasan {
                let t = if id.is_empty() || gun != ilk { gun } else { dokunulan };
                HAL.set(Hal { bas: ay_basi(t), secili: t, yaklasan: false });
            }
            goster(ui);
        }
    }
}

fn sil_sor(ui: &Uygulama) {
    let g = ui.global::<Ajanda>();
    FORM.with_borrow(|f| {
        g.set_sil_baslik(format!("{} — {}", f.kayit.baslik, tarih_yaz(f.gun, 2)).into());
        g.set_sil_yinelenen(f.kayit.tekrar != Tekrar::Yok);
    });
    g.set_sil_acik(true);
    g.set_form_acik(false);
}

/// `kapsam`: 0 yalnız `gun`, 1 `gun` ve sonrası, 2 hepsi.
fn sil(d: &mut Defter, kimlik: &str, gun: NaiveDate, kapsam: i32) {
    let Some(k) = d.bul(kimlik) else { return };
    let mut k = k.clone();
    match kapsam {
        0 => {
            k.haric.insert(gun);
        }
        1 if gun > k.gun => k.son = gun.pred_opt(),
        _ => return d.sil(kimlik),
    }
    d.koy(k);
}

fn tamamla(ui: &Uygulama, kimlik: &str, gun: &str) {
    let Ok(gun) = gun.parse::<NaiveDate>() else { return };
    uygula(ui, |d| {
        if let Some(mut k) = d.bul(kimlik).cloned() {
            if !k.tamam.remove(&gun) {
                k.tamam.insert(gun);
            }
            d.koy(k);
        }
    });
}

// ----------------------------------------------------------------- belge yap

fn belge(ad: &str, l: &[(NaiveDate, &Kayit)]) -> Belge {
    let mut satirlar = vec![[tr("Gün"), tr("Saat"), tr("Kayıt"), tr("Not")].map(String::from).to_vec()];
    let mut onceki = None;
    for (t, k) in l {
        let gun = if onceki.replace(*t) == Some(*t) { String::new() } else { tarih_yaz(*t, 2) };
        let saat = match (k.saat, k.bitis) {
            (Some(a), Some(b)) => format!("{}–{}", saat_yaz(a), saat_yaz(b)),
            (Some(a), None) => saat_yaz(a),
            _ => tr("Tüm gün").into(),
        };
        satirlar.push(vec![gun, saat, k.baslik.clone(), k.aciklama.clone()]);
    }
    let mut b = Belge::default();
    let en = (b.sayfa.en as i32 - b.sayfa.sol as i32 - b.sayfa.sag as i32).max(4000) as u32 - 30; // sağ kenar çizgisi alanın içinde kalsın
    let mut t = cizelge::Tablo::metinden(&satirlar, en);
    t.sutunlar = [25, 18, 31, 26].map(|y| en * y / 100).to_vec();
    t.baslik = true;
    for h in &mut t.satirlar[0].hucreler {
        h.dolgu = Some(cizelge::BASLIK_ZEMINI);
        for p in &mut h.paragraflar {
            let n = p.metin.len();
            p.bicim_uygula(0..n, &|b| b.kalin = Some(true));
        }
    }
    let bas = Paragraf { stil: Stil::Baslik1, ..Paragraf::yeni(ad) };
    b.paragraflar = vec![bas, cizelge::paragraf(t), Paragraf::default()];
    b
}

/// Görünen ay (ya da yaklaşanlar) yazdırılabilir yeni bir metin belgesi olur.
fn belge_yap(ui: &Uygulama) {
    let h = HAL.get();
    let d = match defter::yukle(&defter::yol()) {
        Ok(d) => d,
        Err(e) => return crate::bildir(ui, e),
    };
    let (ad, l) = if h.yaklasan {
        (tr("Ajanda — yaklaşan kayıtlar").to_string(), d.aralik(bugun(), YAKLASAN))
    } else {
        let gun = haftalar(h.bas).iter().flatten().max().copied().unwrap_or(31);
        (trf("Ajanda — {}", &[&baslik(h.bas)]), d.aralik(h.bas, gun as i64))
    };
    if l.is_empty() {
        return crate::bildir(ui, if h.yaklasan { tr("Önümüzdeki 30 günde kayıt yok.") } else { tr("Bu ayda kayıt yok.") });
    }
    let b = belge(&ad, &l);
    ui.global::<Ajanda>().set_acik(false);
    crate::sekme::yeni_belgeyle(ui, b);
}

// --------------------------------------------------------------- hatırlatma

fn son_yaz(t: NaiveDateTime) {
    SON.set(Some(t));
    let _ = crate::ayarlar::yaz(SON_AYAR, &t.format(AN).to_string());
}

/// Süresi gelen hatırlatmaları gösterir. Sunum oynarken bekletir: kişisel
/// kayıt tahtaya yansımasın.
fn hatirlatma_denetle(ui: &Uygulama) {
    if ui.global::<SunumArayuz>().get_sunuyor() {
        return;
    }
    let simdi = simdi();
    // Saat geri alınmışsa son denetim gelecekte kalmasın.
    let son = SON.get().unwrap_or(simdi).clamp(simdi - chrono::Duration::hours(GECIKME_SAAT), simdi);
    SON.set(Some(simdi));
    // Okunamayan dosya ajanda açılınca söylenir.
    let Ok(d) = defter::yukle(&defter::yol()) else { return };
    let yeni: Vec<AjKayit> = d.hatirlatmalar(son, simdi).into_iter().map(|(t, k)| satir(t, k, uzaklik(t, simdi.date()))).collect();
    if yeni.is_empty() {
        return;
    }
    son_yaz(simdi);
    if !odakta(ui) {
        let govde = yeni.iter().map(|k| format!("{} {} · {}", k.ust, k.saat, k.baslik)).collect::<Vec<_>>().join("\n");
        std::thread::spawn(move || {
            if bacak_sdk::ipc::Istemci::baglan().and_then(|mut c| c.bildirim(tr("Ajanda"), &govde)).is_err() {
                let _ = std::process::Command::new("notify-send").args(["-a", "Yazıt", "-i", "yazit", "--", tr("Ajanda"), &govde]).status();
            }
        });
    }
    let g = ui.global::<Ajanda>();
    let mut hepsi: Vec<AjKayit> = g.get_hatirlatmalar().iter().filter(|e| !yeni.iter().any(|y| y.kimlik == e.kimlik && y.gun == e.gun)).collect();
    hepsi.extend(yeni);
    g.set_hatirlatmalar(ModelRc::new(VecModel::from(hepsi)));
}

/// Yazıt'ın penceresi öndeyse kart yeter, masaüstü bildirimi gerekmez.
fn odakta(ui: &Uygulama) -> bool {
    use slint::winit_030::WinitWindowAccessor;
    ui.window().with_winit_window(|w| w.has_focus()).unwrap_or(false)
}

// ------------------------------------------------------------------- kurulum

pub fn kur(ui: &Uygulama) {
    macro_rules! bag {
        ($kayit:ident, |$ui:ident $(, $a:ident : $t:ty)*| $govde:expr) => {{
            let zayif = ui.as_weak();
            ui.global::<Ajanda>().$kayit(move |$($a: $t),*| {
                let $ui = zayif.unwrap();
                $govde
            });
        }};
    }
    bag!(on_ac, |ui| ac(&ui));
    let zayif = ui.as_weak();
    ui.global::<Yazit>().on_ajanda_ac(move || ac(&zayif.unwrap()));
    bag!(on_kapat, |ui| kapat(&ui));
    bag!(on_ay_kaydir, |ui, ay: i32| {
        let h = HAL.get();
        let bas = ay_kaydir(h.bas, ay);
        // Seçili gün yeni aya taşınır (31 → ayın son günü).
        let t = (1..=h.secili.day()).rev().find_map(|g| bas.with_day(g)).unwrap_or(bas);
        gune_git(&ui, Some(t));
    });
    bag!(on_gun_kaydir, |ui, gun: i32| gune_git(&ui, HAL.get().secili.checked_add_signed(chrono::Duration::days(gun as i64))));
    bag!(on_sec, |ui, n: i32| {
        let bas = HAL.get().bas;
        gune_git(&ui, bas.checked_add_signed(chrono::Duration::days(n as i64 - bas.weekday().num_days_from_monday() as i64)));
    });
    bag!(on_bugune_git, |ui| gune_git(&ui, Some(bugun())));
    bag!(on_yaklasan_sec, |ui, yaklasan: bool| {
        HAL.set(Hal { yaklasan, ..HAL.get() });
        goster(&ui);
    });
    bag!(on_yeni, |ui| {
        let h = HAL.get();
        let gun = if h.yaklasan { bugun() } else { h.secili };
        form_ac(&ui, Kayit::yeni(gun), gun);
    });
    bag!(on_duzenle, |ui, kimlik: SharedString, gun: SharedString| duzenle(&ui, &kimlik, &gun));
    bag!(on_tamamla, |ui, kimlik: SharedString, gun: SharedString| tamamla(&ui, &kimlik, &gun));
    bag!(on_belge_yap, |ui| belge_yap(&ui));
    bag!(on_f_gun_kaydir, |ui, gun: i32| {
        let t = FORM.with_borrow_mut(|f| {
            f.kayit.gun = f.kayit.gun.checked_add_signed(chrono::Duration::days(gun as i64)).unwrap_or(f.kayit.gun);
            f.kayit.gun
        });
        ui.global::<Ajanda>().set_f_gun(tarih_yaz(t, 2).into());
    });
    bag!(on_f_saat_kaydir, |ui, bitis: bool, dakika: i32| saat_kaydir(&ui, bitis, dakika));
    bag!(on_f_saat_degisti, |ui| saat_degisti(&ui));
    bag!(on_f_kaydet, |ui| form_kaydet(&ui));
    bag!(on_f_sil, |ui| sil_sor(&ui));
    bag!(on_sil, |ui, kapsam: i32| {
        ui.global::<Ajanda>().set_sil_acik(false);
        let (kimlik, gun) = FORM.with_borrow(|f| (f.kayit.kimlik.clone(), f.gun));
        uygula(&ui, |d| sil(d, &kimlik, gun, kapsam));
    });
    bag!(on_hatirlatma_kapat, |ui| ui.global::<Ajanda>().set_hatirlatmalar(ModelRc::default()));

    SON.set(crate::ayarlar::oku(SON_AYAR).and_then(|s| NaiveDateTime::parse_from_str(&s, AN).ok()));
    let zayif = ui.as_weak();
    let denetle = Rc::new(move || {
        if let Some(ui) = zayif.upgrade() {
            hatirlatma_denetle(&ui);
        }
    });
    let ilk = denetle.clone();
    slint::Timer::single_shot(Duration::from_secs(2), move || ilk());
    SAAT.with(|s| s.start(slint::TimerMode::Repeated, Duration::from_secs(20), move || denetle()));
}

#[cfg(test)]
mod testler {
    use super::*;

    fn t(a: u32, g: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, a, g).unwrap()
    }

    #[test]
    fn saat_yazimi() {
        for (s, z) in [("9", "09:00"), ("930", "09:30"), ("0930", "09:30"), ("9.30", "09:30"), (" 09:30 ", "09:30"), ("23:59", "23:59"), ("0", "00:00")] {
            assert_eq!(saat_oku(s).unwrap().map(saat_yaz).as_deref(), Some(z), "{s}");
        }
        assert_eq!(saat_oku("  "), Ok(None));
        for s in ["24", "9:75", "dokuz", "9:", "-1", "+9", "99999", "ğü9"] {
            assert_eq!(saat_oku(s), Err(()), "{s}");
        }
    }

    #[test]
    fn silme_kapsami() {
        let kur = || {
            let mut d = Defter::default();
            d.koy(Kayit { tekrar: Tekrar::HerGun, ..Kayit::yeni(t(12, 1)) });
            let kimlik = d.kayitlar[0].kimlik.clone();
            (d, kimlik)
        };
        let gunler = |d: &Defter| d.aralik(t(12, 1), 5).into_iter().map(|x| x.0.day()).collect::<Vec<_>>();
        for (gun, kapsam, kalan) in [(3, 0, vec![1, 2, 4, 5]), (3, 1, vec![1, 2]), (3, 2, vec![]), (1, 1, vec![])] {
            let (mut d, kimlik) = kur();
            sil(&mut d, &kimlik, t(12, gun), kapsam);
            assert_eq!(gunler(&d), kalan, "{gun} {kapsam}");
        }
    }

    #[test]
    fn belge_tablosu() {
        let mut d = Defter::default();
        d.koy(Kayit { baslik: "Sınav".into(), saat: saat_oku("9").unwrap(), bitis: saat_oku("940").unwrap(), ..Kayit::yeni(t(12, 28)) });
        d.koy(Kayit { baslik: "Rapor".into(), aciklama: "iki\nsatır".into(), ..Kayit::yeni(t(12, 28)) });
        let b = belge("Ajanda — Aralık 2026", &d.aralik(t(12, 1), 31));
        let mut dosya = std::io::Cursor::new(Vec::new());
        crate::docx::yaz(&b, &mut dosya).unwrap();
        dosya.set_position(0);
        let geri = crate::docx::oku(dosya).unwrap();
        assert_eq!(geri.paragraflar[0].metin, "Ajanda — Aralık 2026");
        let h = |r: usize| geri.paragraflar[1].tablo.as_ref().unwrap().satirlar[r].hucreler.iter().map(|h| h.metin()).collect::<Vec<_>>();
        assert_eq!(h(1), ["28 Aralık 2026 Pazartesi", "Tüm gün", "Rapor", "iki\nsatır"]);
        assert_eq!(h(2), ["", "09:00–09:40", "Sınav", ""]);
    }
}
