//! Yazım denetimi: Türkçe Hunspell sözlüğü (`hunspell-tr` paketi,
//! LibreOffice sözlükleri) `spellbook` ile. Sözlük arka planda bir kez
//! yüklenir; hatalı kelimelerin altı kırmızı dalgalı çizilir, bağlam
//! menüsünde öneriler, "Yok say" ve "Sözlüğe ekle" çıkar.

use bacak_sdk::dil::{tr, trf};
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::OnceLock;

use slint::{ComponentHandle, ModelRc, SharedString, VecModel};

use crate::belge::{IzTuru, Paragraf, Tur};
use crate::yazim::{self, Konum};
use crate::{bildir, durum, satir, Uygulama};

const AYAR: &str = "yazim-denetimi";

static SOZLUK: OnceLock<Option<spellbook::Dictionary>> = OnceLock::new();
static YUKLENIYOR: AtomicBool = AtomicBool::new(false);

#[derive(Default)]
struct Durum {
    acik: bool,
    /// Kullanıcı sözlüğü (küçük harf).
    kullanici: HashSet<String>,
    /// Bu oturumda yok sayılanlar.
    yok_sayilan: HashSet<String>,
    onbellek: HashMap<String, bool>,
    /// Bağlam menüsündeki hatalı kelime: (paragraf, aralık).
    menudeki: Option<(usize, Range<usize>)>,
    oneriler: Vec<String>,
    /// Yazılmakta olan paragrafın metni ve imleç: imlecin bitişiğindeki
    /// kelime henüz bitmedi.
    yaziliyor: Option<(String, usize)>,
    gecici_kapali: bool,
}

thread_local! {
    static DURUM: RefCell<Durum> = RefCell::new(Durum::default());
}

fn ile<T>(f: impl FnOnce(&mut Durum) -> T) -> T {
    DURUM.with(|d| f(&mut d.borrow_mut()))
}

/// Türkçe küçük harf (I → ı, İ → i).
pub fn kucuk(k: &str) -> String {
    k.chars()
        .map(|c| match c {
            'I' => 'ı',
            'İ' => 'i',
            c => c,
        })
        .flat_map(char::to_lowercase)
        .collect()
}

/// Sözlük dosyalarının klasörü.
fn sozluk_yeri() -> Option<PathBuf> {
    let adaylar = std::env::var_os("YAZIT_SOZLUK")
        .map(PathBuf::from)
        .into_iter()
        .chain(["/usr/share/hunspell", "/usr/share/myspell/dicts", "/usr/share/myspell"].map(PathBuf::from));
    adaylar.into_iter().find(|d| d.join("tr_TR.aff").is_file() && d.join("tr_TR.dic").is_file())
}

/// Bu sözlükte ek sınıfları 0'dan numaralı; spellbook 0'ı kabul etmez:
/// bütün sayısal bayraklar bir kaydırılır.
fn bayraklari_kaydir(aff: &str, dic: &str) -> (String, String) {
    let sayisal = aff.lines().any(|l| l.trim() == "FLAG num");
    if !sayisal {
        return (aff.to_string(), dic.to_string());
    }
    let mut a = String::with_capacity(aff.len() + aff.len() / 16);
    for l in aff.lines() {
        let mut p = l.splitn(3, ' ');
        match (p.next(), p.next(), p.next()) {
            (Some(k @ ("SFX" | "PFX")), Some(f), Some(r)) if f.parse::<u32>().is_ok() => {
                a.push_str(k);
                a.push(' ');
                a.push_str(&(f.parse::<u32>().unwrap_or(0) + 1).to_string());
                a.push(' ');
                a.push_str(r);
            }
            _ => a.push_str(l),
        }
        a.push('\n');
    }
    let mut d = String::with_capacity(dic.len() + dic.len() / 8);
    for l in dic.lines() {
        match l.split_once('/') {
            Some((k, f)) => {
                d.push_str(k);
                d.push('/');
                for (i, x) in f.split(',').enumerate() {
                    if i > 0 {
                        d.push(',');
                    }
                    match x.trim().parse::<u32>() {
                        Ok(n) => d.push_str(&(n + 1).to_string()),
                        Err(_) => d.push_str(x),
                    }
                }
            }
            None => d.push_str(l),
        }
        d.push('\n');
    }
    (a, d)
}

fn sozluk_yukle() -> Option<spellbook::Dictionary> {
    let yer = sozluk_yeri()?;
    let aff = std::fs::read_to_string(yer.join("tr_TR.aff")).ok()?;
    let dic = std::fs::read_to_string(yer.join("tr_TR.dic")).ok()?;
    let (aff, dic) = bayraklari_kaydir(&aff, &dic);
    spellbook::Dictionary::new(&aff, &dic).ok()
}

fn sozluk() -> Option<&'static spellbook::Dictionary> {
    SOZLUK.get().and_then(Option::as_ref)
}

/// Açılışta: ayar açıksa sözlüğü arka planda yükler.
pub fn baslat(ui: &Uygulama) {
    let acik = crate::ayarlar::bayrak(AYAR, true);
    let kullanici = crate::ayarlar::yol("sozluk")
        .and_then(|y| std::fs::read_to_string(y).ok())
        .map(|m| m.lines().map(str::trim).filter(|s| !s.is_empty()).map(kucuk).collect())
        .unwrap_or_default();
    ile(|d| {
        d.acik = acik;
        d.kullanici = kullanici;
    });
    ui.set_imla_acik(acik);
    if acik {
        yukle(ui, false);
    }
}

/// Sözlüğü arka planda yükler; bitince paragraflar yeniden çizilir.
fn yukle(ui: &Uygulama, soyle: bool) {
    if SOZLUK.get().is_some() {
        if sozluk().is_none() && soyle {
            bildir(ui, tr("Türkçe sözlük bulunamadı: hunspell-tr paketini kurun."));
        }
        return;
    }
    if YUKLENIYOR.swap(true, Ordering::SeqCst) {
        return;
    }
    let zayif = ui.as_weak();
    std::thread::spawn(move || {
        let s = sozluk_yukle();
        let bulundu = s.is_some();
        let _ = SOZLUK.set(s);
        let _ = slint::invoke_from_event_loop(move || {
            if bulundu {
                crate::yeniden_diz();
            } else if let Some(ui) = zayif.upgrade() {
                if soyle {
                    bildir(&ui, tr("Türkçe sözlük bulunamadı: hunspell-tr paketini kurun."));
                }
            }
        });
    });
}

/// Kelime doğru mu (sözlük, kullanıcı sözlüğü, yok sayılanlar).
fn dogru_mu(s: &spellbook::Dictionary, d: &mut Durum, kelime: &str) -> bool {
    if let Some(&v) = d.onbellek.get(kelime) {
        return v;
    }
    let k = kucuk(kelime);
    let mut v = d.kullanici.contains(&k) || d.yok_sayilan.contains(&k) || s.check(kelime);
    if !v {
        // Özel ad + ek: "Ankara'ya" → "Ankara".
        if let Some((kok, ek)) = kelime.split_once(['\'', '’']) {
            v = !ek.is_empty() && ek.chars().all(char::is_alphabetic) && (s.check(kok) || d.kullanici.contains(&kucuk(kok)));
        }
    }
    if d.onbellek.len() > 50_000 {
        d.onbellek.clear();
    }
    d.onbellek.insert(kelime.to_string(), v);
    v
}

/// Metindeki kelimeler (bayt aralığı): harf dizileri, içteki kesme işaretiyle.
fn kelimeler(metin: &str) -> Vec<Range<usize>> {
    let mut v = Vec::new();
    let mut bas: Option<usize> = None;
    let ch: Vec<(usize, char)> = metin.char_indices().collect();
    for (n, &(i, c)) in ch.iter().enumerate() {
        let kesme = (c == '\'' || c == '’') && bas.is_some() && ch.get(n + 1).is_some_and(|(_, s)| s.is_alphabetic());
        if c.is_alphanumeric() || kesme {
            bas.get_or_insert(i);
        } else if let Some(b) = bas.take() {
            v.push(b..i);
        }
    }
    if let Some(b) = bas {
        v.push(b..metin.len());
    }
    v
}

/// Denetlenmeyecek kelime: rakamlı, tek harf, hepsi büyük harf (kısaltma).
fn atlanir(k: &str) -> bool {
    k.chars().count() < 2 || k.chars().any(|c| c.is_numeric()) || (k.chars().all(|c| !c.is_lowercase()) && k.chars().count() <= 6)
}

/// Denetimi geçici kapatır (`true`) ya da önceki duruma döndürür; önceki
/// "kapalı" durumu döner. Yazdırırken.
pub fn gecici_kapat(kapali: bool) -> bool {
    ile(|d| std::mem::replace(&mut d.gecici_kapali, kapali))
}

pub fn yaziliyor(yer: Option<(String, usize)>) {
    ile(|d| d.yaziliyor = yer);
}

/// Paragrafın yazım hataları (bayt aralıkları).
pub fn hatalar(p: &Paragraf) -> Vec<Range<usize>> {
    let Some(s) = sozluk() else { return Vec::new() };
    if p.tur != Tur::Duz || p.metin.is_empty() {
        return Vec::new();
    }
    ile(|d| {
        if !d.acik || d.gecici_kapali {
            return Vec::new();
        }
        let yazilan = d.yaziliyor.as_ref().filter(|(m, _)| *m == p.metin).map(|(_, b)| *b);
        kelimeler(&p.metin)
            .into_iter()
            .filter(|r| {
                let k = &p.metin[r.clone()];
                if atlanir(k) || yazilan.is_some_and(|b| r.start <= b && b <= r.end) {
                    return false;
                }
                let bc = p.araliklar().find(|(a, _)| a.start <= r.start && r.start < a.end).map(|(_, b)| b.clone()).unwrap_or_default();
                let silinmis = bc.iz.as_ref().is_some_and(|i| i.tur == IzTuru::Silme);
                !(silinmis || bc.kopru.is_some() || bc.alan.is_some() || dogru_mu(s, d, k))
            })
            .collect()
    })
}

/// İmleçteki (ya da seçimdeki) hatalı kelime.
fn imlecteki_hata() -> Option<(usize, Range<usize>)> {
    let (k, c) = yazim::konum();
    let (a, _) = yazim::sirala(k, c);
    let p = satir(a.p as i32)?.1;
    hatalar(&p).into_iter().find(|r| r.start <= a.b && a.b <= r.end).map(|r| (a.p, r))
}

/// Bağlam menüsü açılırken: imleç hatalı bir kelimedeyse öneriler.
pub fn menu_hazirla(ui: &Uygulama) {
    let bulunan = imlecteki_hata();
    let (kelime, oneriler) = match (&bulunan, sozluk()) {
        (Some((i, r)), Some(s)) => {
            let k = satir(*i as i32).map(|(_, p)| p.metin[r.clone()].to_string()).unwrap_or_default();
            let mut o = Vec::new();
            s.suggest(&k, &mut o);
            // Kelimeyi bölen öneriler ("gidi yorm") gürültü.
            o.retain(|x| x.contains([' ', '-']) == k.contains([' ', '-']));
            o.truncate(5);
            (k, o)
        }
        _ => (String::new(), Vec::new()),
    };
    ui.set_imla_kelime(SharedString::from(kelime));
    ui.set_imla_oneriler(ModelRc::new(VecModel::from(oneriler.iter().map(SharedString::from).collect::<Vec<_>>())));
    ile(|d| {
        d.menudeki = bulunan;
        d.oneriler = oneriler;
    });
}

/// Hatalı kelimeyi öneriyle değiştirir (izleme açıksa izli).
fn duzelt(ui: &Uygulama, n: usize) {
    let Some(((i, r), oneri)) = ile(|d| d.menudeki.clone().zip(d.oneriler.get(n).cloned())) else { return };
    durum(|d| d.capa = Konum { p: i, b: r.start });
    yazim::imlec_koy(ui, Konum { p: i, b: r.end }, true);
    yazim::metin_koy(ui, &oneri, false, false);
}

/// Bütün paragraflar yeniden denetlenir (sözlük ya da ayar değişti).
fn yenile() {
    ile(|d| d.onbellek.clear());
    crate::yeniden_diz();
}

fn kullaniciya_ekle(ui: &Uygulama, kelime: &str) {
    let k = kucuk(kelime);
    let yeni = ile(|d| d.kullanici.insert(k.clone()));
    if yeni {
        if let Some(y) = crate::ayarlar::yol("sozluk") {
            let mut m = std::fs::read_to_string(&y).unwrap_or_default();
            if !m.is_empty() && !m.ends_with('\n') {
                m.push('\n');
            }
            m.push_str(&k);
            m.push('\n');
            let _ = y.parent().map(std::fs::create_dir_all);
            if std::fs::write(&y, m).is_err() {
                bildir(ui, tr("Kullanıcı sözlüğü kaydedilemedi."));
            }
        }
    }
    yenile();
}

/// Sonraki yazım hatasını seçer (belge sonundan başa döner).
fn sonraki(ui: &Uygulama) {
    if sozluk().is_none() {
        return bildir(ui, if YUKLENIYOR.load(Ordering::SeqCst) && SOZLUK.get().is_none() { tr("Sözlük yükleniyor…") } else { tr("Türkçe sözlük bulunamadı: hunspell-tr paketini kurun.") });
    }
    let (k, c) = yazim::konum();
    let (_, b) = yazim::sirala(k, c);
    let n = durum(|d| d.paragraflar.len());
    let sira = (b.p..n).chain(0..=b.p.min(n.saturating_sub(1)));
    for (adim, i) in sira.enumerate() {
        let Some((_, p)) = satir(i as i32) else { continue };
        let hata = hatalar(&p).into_iter().find(|r| adim > 0 || r.start >= b.b);
        if let Some(r) = hata {
            durum(|d| d.capa = Konum { p: i, b: r.start });
            yazim::imlec_koy(ui, Konum { p: i, b: r.end }, true);
            return bildir(ui, tr("Öneriler için kelimeye uzun basın ya da sağ tıklayın."));
        }
    }
    bildir(ui, tr("Yazım hatası bulunamadı."));
}

pub fn komut(ui: &Uygulama, k: &str) {
    match k {
        "ac" => {
            let acik = ile(|d| {
                d.acik = !d.acik;
                d.acik
            });
            ui.set_imla_acik(acik);
            let _ = crate::ayarlar::yaz(AYAR, if acik { "1" } else { "0" });
            if acik {
                yukle(ui, true);
            }
            yenile();
        }
        "sonraki" => sonraki(ui),
        "yoksay" => {
            if let Some(k) = ile(|d| d.menudeki.clone()).and_then(|(i, r)| satir(i as i32).map(|(_, p)| p.metin[r].to_string())) {
                ile(|d| d.yok_sayilan.insert(kucuk(&k)));
                yenile();
            }
        }
        "ekle" => {
            if let Some(k) = ile(|d| d.menudeki.clone()).and_then(|(i, r)| satir(i as i32).map(|(_, p)| p.metin[r].to_string())) {
                kullaniciya_ekle(ui, &k);
                bildir(ui, trf("“{}” sözlüğe eklendi.", &[&k]));
            }
        }
        _ => {
            if let Some(n) = k.strip_prefix("oneri:").and_then(|n| n.parse::<usize>().ok()) {
                duzelt(ui, n);
            }
        }
    }
}

#[cfg(test)]
mod testler {
    use super::*;

    #[test]
    fn kelime_ayirma() {
        let m = "Ankara'ya 3'te gittik, İstanbul’da kaldık.";
        let k: Vec<&str> = kelimeler(m).into_iter().map(|r| &m[r]).collect();
        assert_eq!(k, ["Ankara'ya", "3'te", "gittik", "İstanbul’da", "kaldık"]);
        assert!(atlanir("3'te") && atlanir("TBMM") && atlanir("a") && !atlanir("Okul"));
        assert_eq!(kucuk("IŞIK İzmir"), "ışık izmir");
    }

    #[test]
    fn bayrak_kaydirma() {
        let (a, d) = bayraklari_kaydir("SET UTF-8\nFLAG num\nSFX 0 N 1\nSFX 0 0 ler .\n", "2\nkitap/0,12\nev\n");
        assert!(a.contains("SFX 1 N 1\nSFX 1 0 ler ."));
        assert_eq!(d, "2\nkitap/1,13\nev\n");
        let s = spellbook::Dictionary::new(&a, &d).unwrap();
        assert_eq!((s.check("kitap"), s.check("kitapler"), s.check("ev"), s.check("evler")), (true, true, true, false));
    }

    /// Gerçek sözlükle (varsa): `YAZIT_SOZLUK` ya da sistemdeki hunspell-tr.
    #[test]
    #[ignore]
    fn gercek_sozluk() {
        let s = sozluk_yukle().expect("tr_TR sözlüğü");
        for k in ["kitaplarımızdan", "öğretmenler", "yapılacak", "İstanbul"] {
            assert!(s.check(k), "{k}");
        }
        assert!(!s.check("gidiyorm"));
        let mut o = Vec::new();
        s.suggest("ögretmen", &mut o);
        assert!(o.iter().any(|x| x == "öğretmen"));
    }
}
