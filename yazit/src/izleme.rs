//! Değişiklik izleme ve yorumlar (Gözden Geçir sekmesi).
//!
//! İzleme açıkken yazılan metin "eklendi", silinen metin "silindi" diye
//! işaretlenir (silinen metin üstü çizili kalır). Değişiklikler tek tek ya
//! da hep birlikte kabul/ret edilir. Yorumlar metin aralığına bağlıdır ve
//! sayfanın sağında kart olarak görünür.

use bacak_sdk::dil::tr;
use std::rc::Rc;

use slint::{ModelRc, SharedString, VecModel};

use crate::belge::{Bicim, BicimIzi, Iz, IzTuru, ParIzi, Paragraf, Tur, Yorum};
use crate::yazim::{self, Konum};
use crate::{bildir, durum, koy, satir, Uygulama, YorumKart};

pub fn varsayilan_yazar() -> String {
    let kullanici = std::env::var("USER").unwrap_or_default();
    if let Ok(p) = std::fs::read_to_string("/etc/passwd") {
        for satir in p.lines() {
            let a: Vec<&str> = satir.split(':').collect();
            if a.len() > 4 && a[0] == kullanici {
                let ad = a[4].split(',').next().unwrap_or("").trim();
                if !ad.is_empty() {
                    return ad.to_string();
                }
            }
        }
    }
    if kullanici.is_empty() {
        tr("Yazıt").into()
    } else {
        kullanici
    }
}

pub fn simdi() -> String {
    chrono::Utc::now().format("%Y-%m-%dT%H:%M:%SZ").to_string()
}

fn bas_harf(ad: &str) -> String {
    ad.split_whitespace().filter_map(|k| k.chars().next()).flat_map(char::to_uppercase).take(3).collect()
}

/// İzleme açıksa bu oturumun (ekleme, silme) izleri.
pub fn izler() -> Option<(Rc<Iz>, Rc<Iz>)> {
    durum(|d| {
        if !d.izle {
            return None;
        }
        let yazar = d.yazar.clone();
        Some(
            d.oturum_izi
                .get_or_insert_with(|| {
                    let t = simdi();
                    (Iz::yeni(IzTuru::Ekleme, &yazar, &t), Iz::yeni(IzTuru::Silme, &yazar, &t))
                })
                .clone(),
        )
    })
}

/// Yazılacak metnin biçimi: izleme açıksa "eklendi"; kapalıysa komşu
/// izden miras almaz.
pub fn yazma_bicimi(mut b: Bicim) -> Bicim {
    b.iz = izler().map(|(e, _)| e);
    b
}

/// İzli seçim silme: metin silinmez, işaretlenir. İmleç silinenin sonuna.
pub fn secimi_isaretle(a: Konum, b: Konum, silme: &Rc<Iz>) -> Konum {
    let mut imlec = b;
    for i in a.p..=b.p {
        let Some((_, mut p)) = satir(i as i32) else { continue };
        if p.tur != Tur::Duz {
            continue;
        }
        let bas = if i == a.p { a.b } else { 0 };
        let son = if i == b.p { b.b } else { p.metin.len() };
        let yeni_son = p.izli_sil(bas..son, silme);
        if i == b.p {
            imlec = Konum { p: i, b: yeni_son };
        }
        koy(i, p);
    }
    // Aradaki paragraf sonları da silindi diye işaretlenir (sondan başa).
    for i in (a.p..b.p).rev() {
        if let Some(Some(ust)) = isaret_sil(i, silme) {
            if imlec.p == i + 1 {
                imlec = Konum { p: i, b: imlec.b + ust };
            } else if imlec.p > i + 1 {
                imlec.p -= 1;
            }
        }
    }
    imlec
}

/// `i`. paragrafın sonunu izli siler. Kendi eklediği paragraf sonu gerçekten
/// kalkar (paragraflar birleşir: `Some(Some(üstün uzunluğu))`); başkasınınki
/// silindi diye işaretlenir (`Some(None)`). Silinemiyorsa `None`.
fn isaret_sil(i: usize, silme: &Rc<Iz>) -> Option<Option<usize>> {
    let (_, mut p) = satir(i as i32)?;
    let (_, sonraki) = satir(i as i32 + 1)?;
    if p.tur != Tur::Duz || sonraki.tur != Tur::Duz {
        return None;
    }
    match &p.isaret {
        Some(iz) if iz.tur == IzTuru::Silme => Some(None),
        Some(iz) if iz.yazar == silme.yazar => {
            let n = p.metin.len();
            isaret_coz(i, false);
            Some(Some(n))
        }
        _ => {
            p.isaret = Some(silme.clone());
            koy(i, p);
            Some(None)
        }
    }
}

/// İzli Backspace/Delete: bir karakter (ya da kelime) silindi diye
/// işaretlenir; zaten silinmiş metnin üstünden geçilir.
pub fn karakter_isaretle(ui: &Uygulama, geri: bool, kelime: bool) -> bool {
    let Some((_, silme)) = izler() else { return false };
    let (k, _) = yazim::konum();
    let Some((i, mut p)) = satir(k.p as i32) else { return true };
    if p.tur != Tur::Duz {
        return false;
    }
    let silinmis = |p: &Paragraf, b: usize| p.iz_konumda(b).is_some_and(|z| z.tur == IzTuru::Silme);
    let onceki = |m: &str, b: usize| m[..b].char_indices().next_back().map_or(0, |(i, _)| i);
    let sonraki = |m: &str, b: usize| m[b..].chars().next().map_or(b, |c| b + c.len_utf8());
    let mut b = k.b;
    if geri {
        // Silinmiş metnin solundan devam.
        while b > 0 && silinmis(&p, onceki(&p.metin, b)) {
            b = onceki(&p.metin, b);
        }
        if b == 0 {
            if i > 0 {
                let uzunluk = satir(i as i32 - 1).map_or(0, |(_, q)| q.metin.len());
                let birlesti = isaret_sil(i - 1, &silme);
                durum(|d| {
                    d.imlec = Konum { p: i - 1, b: uzunluk };
                    d.capa = d.imlec;
                });
                if birlesti.is_some() {
                    yazim::bitti(ui, false);
                } else {
                    yazim::imlec_koy(ui, Konum { p: i - 1, b: uzunluk }, false);
                }
            }
            return true;
        }
        let mut bas = onceki(&p.metin, b);
        if kelime {
            while bas > 0 && !p.metin[..bas].ends_with(char::is_whitespace) {
                bas = onceki(&p.metin, bas);
            }
        }
        p.izli_sil(bas..b, &silme);
        koy(i, p);
        durum(|d| {
            d.imlec = Konum { p: i, b: bas };
            d.capa = d.imlec;
        });
    } else {
        while b < p.metin.len() && silinmis(&p, b) {
            b = sonraki(&p.metin, b);
        }
        if b >= p.metin.len() {
            match isaret_sil(i, &silme) {
                Some(Some(_)) => {
                    durum(|d| {
                        d.imlec = Konum { p: i, b };
                        d.capa = d.imlec;
                    });
                    yazim::bitti(ui, false);
                }
                Some(None) if p.isaret.as_ref().is_none_or(|z| z.tur != IzTuru::Silme) => {
                    durum(|d| {
                        d.imlec = Konum { p: i + 1, b: 0 };
                        d.capa = d.imlec;
                    });
                    yazim::bitti(ui, false);
                }
                _ => {
                    if satir(i as i32 + 1).is_some() {
                        yazim::imlec_koy(ui, Konum { p: i + 1, b: 0 }, false);
                    }
                }
            }
            return true;
        }
        let mut son = sonraki(&p.metin, b);
        if kelime {
            while son < p.metin.len() && !p.metin[son..].starts_with(char::is_whitespace) {
                son = sonraki(&p.metin, son);
            }
        }
        let yeni_son = p.izli_sil(b..son, &silme);
        koy(i, p);
        durum(|d| {
            d.imlec = Konum { p: i, b: yeni_son };
            d.capa = d.imlec;
        });
    }
    yazim::bitti(ui, false);
    true
}

// ---------------------------------------------------------------- gezinme, kabul/ret

/// Belgedeki izli parçalar: (paragraf, aralık).
fn izli_parcalar() -> Vec<(usize, std::ops::Range<usize>)> {
    durum(|d| {
        let mut v = Vec::new();
        for (i, p) in d.paragraflar.iter().enumerate() {
            let mut onceki: Option<std::ops::Range<usize>> = None;
            if p.par_izi.is_some() || p.tablo.as_ref().is_some_and(|t| t.izli_mi()) {
                v.push((i, 0..0));
            }
            for (r, b) in p.araliklar() {
                if b.iz.is_some() || b.bicim_izi.is_some() {
                    match &mut onceki {
                        Some(o) if o.end == r.start => o.end = r.end,
                        _ => {
                            if let Some(o) = onceki.take() {
                                v.push((i, o));
                            }
                            onceki = Some(r);
                        }
                    }
                } else if let Some(o) = onceki.take() {
                    v.push((i, o));
                }
            }
            if let Some(o) = onceki {
                v.push((i, o));
            }
            if p.isaret.is_some() {
                v.push((i, p.metin.len()..p.metin.len()));
            }
        }
        v
    })
}

fn git(ui: &Uygulama, ileri: bool) {
    let (k, c) = yazim::konum();
    let (a, b) = yazim::sirala(k, c);
    let parcalar = izli_parcalar();
    let hedef = if ileri {
        parcalar.iter().find(|(i, r)| Konum { p: *i, b: r.start } > a || (Konum { p: *i, b: r.start } == a && b == a))
            .filter(|(i, r)| !(Konum { p: *i, b: r.start } == a && Konum { p: *i, b: r.end } == b))
            .or_else(|| parcalar.iter().find(|(i, r)| Konum { p: *i, b: r.start } > a))
    } else {
        parcalar.iter().rev().find(|(i, r)| Konum { p: *i, b: r.start } < a)
    };
    match hedef {
        Some((i, r)) => {
            yazim::imlec_koy(ui, Konum { p: *i, b: r.start }, false);
            yazim::imlec_koy(ui, Konum { p: *i, b: r.end }, true);
        }
        None => bildir(ui, if ileri { tr("Sonrasında değişiklik yok.") } else { tr("Öncesinde değişiklik yok.") }),
    }
}

/// Paragraf işaretinin izini çözer: silinen işaret kabul edilince (ya da
/// eklenen reddedilince) paragraf sonrakiyle birleşir.
fn isaret_coz(i: usize, kabul: bool) -> bool {
    let Some((_, mut p)) = satir(i as i32) else { return false };
    let Some(iz) = p.isaret.take() else { return false };
    let birlestir = (iz.tur == IzTuru::Silme) == kabul;
    match satir(i as i32 + 1) {
        Some((_, sonraki)) if birlestir && sonraki.tur == Tur::Duz && p.tur == Tur::Duz => {
            p.sona_ekle(&sonraki);
            p.isaret = sonraki.isaret.clone();
            yazim::aralik_degistir(i, i + 1, vec![p]);
        }
        _ => koy(i, p),
    }
    true
}

/// Seçimdeki (seçim yoksa imleçteki) değişiklikleri kabul/ret eder.
fn coz(ui: &Uygulama, kabul: bool, hepsi: bool) {
    let (k, c) = yazim::konum();
    let (mut a, mut b) = yazim::sirala(k, c);
    let n = durum(|d| d.paragraflar.len());
    if hepsi {
        a = Konum::default();
        b = Konum { p: n.saturating_sub(1), b: usize::MAX };
    }
    let mut degisti = false;
    // Sondan başa: birleşmeler önceki sıraları bozmasın.
    for i in (a.p..=b.p.min(n.saturating_sub(1))).rev() {
        let Some((_, mut p)) = satir(i as i32) else { continue };
        if let Some(t) = p.tablo.as_deref().filter(|t| t.izli_mi()) {
            // Tablodaki izler tablo bütünüyle çözülür.
            let mut t = t.clone();
            t.izleri_coz(kabul);
            crate::cizelge::guncelle(&mut p, t);
            koy(i, p);
            degisti = true;
            continue;
        }
        let bas = if i == a.p { a.b } else { 0 };
        let son = if i == b.p { b.b.min(p.metin.len()) } else { p.metin.len() };
        let aralik = if a == b && !hepsi {
            // İmleçteki parça: imlecin sağındaki ya da solundaki karakter.
            let izli = |b: usize| p.araliklar().any(|(r, bc)| r.contains(&b) && (bc.iz.is_some() || bc.bicim_izi.is_some()));
            match (izli(bas), bas > 0 && izli(bas - 1)) {
                (true, _) => izli_parcalar().into_iter().find(|(j, r)| *j == i && r.contains(&bas)).map(|x| x.1),
                (_, true) => izli_parcalar().into_iter().find(|(j, r)| *j == i && r.contains(&(bas - 1))).map(|x| x.1),
                _ => None,
            }
        } else {
            Some(bas..son)
        };
        if let Some(r) = aralik {
            if p.izleri_coz(r, kabul) {
                koy(i, p);
                degisti = true;
            }
        }
        if (hepsi || i != a.p || a.b == 0 || a != b) && satir(i as i32).is_some_and(|x| x.1.par_izi.is_some()) {
            if let Some((_, mut p)) = satir(i as i32) {
                p.par_izi_coz(kabul);
                koy(i, p);
                degisti = true;
            }
        }
        let isaret_dahil = hepsi || (i < b.p) || (a != b && b.b >= satir(i as i32).map_or(0, |x| x.1.metin.len()));
        if isaret_dahil && isaret_coz(i, kabul) {
            degisti = true;
        }
    }
    if !degisti {
        return bildir(ui, tr("Burada izlenen değişiklik yok."));
    }
    durum(|d| {
        let n = d.paragraflar.len();
        d.imlec = d.imlec.min_konum(n);
        d.imlec.b = crate::belge::sinira_cek(&d.paragraflar[d.imlec.p].metin, d.imlec.b);
        d.capa = d.imlec;
    });
    yazim::bitti(ui, false);
    if !hepsi {
        git(ui, true);
    }
}

// ---------------------------------------------------------------- yorumlar

fn yeni_kimlik() -> u32 {
    durum(|d| d.yorumlar.iter().map(|y| y.kimlik + 1).max().unwrap_or(0))
}

/// İmleçteki (ya da seçimin başındaki) yorum.
fn imlecteki_yorum() -> Option<u32> {
    let (k, _) = yazim::konum();
    let p = satir(k.p as i32)?.1;
    let bulunan = p.araliklar().find(|(r, b)| b.yorum.is_some() && r.start <= k.b && k.b <= r.end).and_then(|(_, b)| b.yorum);
    bulunan.or(durum(|d| d.yorum_secili))
}

/// Seçime (seçim yoksa imleçteki kelimeye) yorum ekleme penceresi.
fn yorum_sor(ui: &Uygulama) {
    let (k, c) = yazim::konum();
    if k == c {
        let Some((_, p)) = satir(k.p as i32) else { return };
        if p.tur != Tur::Duz || p.metin.is_empty() {
            return bildir(ui, tr("Yorum için önce metin seçin."));
        }
    }
    crate::ekle::metin_sor(ui, crate::ekle::Duzen::Yorum(None), tr("Yorum ekle"), tr("Seçili metne bağlı bir not; sayfanın sağında görünür."), tr("Yorum"), String::new());
}

/// Pencereden gelen yorum metni.
pub fn yorum_yazildi(ui: &Uygulama, kimlik: Option<u32>, metin: &str) {
    let metin = metin.trim();
    match kimlik {
        Some(k) => {
            if metin.is_empty() {
                return yorum_sil(ui, Some(k));
            }
            durum(|d| {
                if let Some(y) = d.yorumlar.iter_mut().find(|y| y.kimlik == k) {
                    y.metin = metin.to_string();
                }
            });
        }
        None => {
            if metin.is_empty() {
                return;
            }
            let (k, c) = yazim::konum();
            let (mut a, mut b) = yazim::sirala(k, c);
            if a == b {
                // İmleçteki kelime.
                let Some((_, p)) = satir(a.p as i32) else { return };
                let harf = |ch: char| ch.is_alphanumeric() || ch == '\'' || ch == '’';
                let bas = p.metin[..a.b].char_indices().rev().take_while(|(_, ch)| harf(*ch)).last().map_or(a.b, |(i, _)| i);
                let son = a.b + p.metin[a.b..].chars().take_while(|ch| harf(*ch)).map(char::len_utf8).sum::<usize>();
                if bas == son {
                    return bildir(ui, tr("Yorum için önce metin seçin."));
                }
                (a, b) = (Konum { p: a.p, b: bas }, Konum { p: a.p, b: son });
            }
            let kimlik = yeni_kimlik();
            let yazar = durum(|d| d.yazar.clone());
            for i in a.p..=b.p {
                let Some((_, mut p)) = satir(i as i32) else { continue };
                if p.tur != Tur::Duz {
                    continue;
                }
                let bas = if i == a.p { a.b } else { 0 };
                let son = if i == b.p { b.b } else { p.metin.len() };
                p.bicim_uygula(bas..son, &|bc| bc.yorum = Some(kimlik));
                koy(i, p);
            }
            durum(|d| {
                d.yorumlar.push(Yorum { kimlik, bas_harf: bas_harf(&yazar), yazar, tarih: simdi(), metin: metin.to_string(), ..Default::default() });
                d.yorum_secili = Some(kimlik);
                d.yorum_goster = true;
            });
            ui.set_yorum_goster(true);
        }
    }
    yazim::bitti(ui, false);
    kartlari_guncelle(ui);
}

/// Yanıt penceresinden.
pub fn yanit_yazildi(ui: &Uygulama, ust: u32, metin: &str) {
    let metin = metin.trim();
    if metin.is_empty() {
        return;
    }
    let kimlik = yeni_kimlik();
    let yazar = durum(|d| d.yazar.clone());
    durum(|d| {
        d.yorumlar.push(Yorum { kimlik, bas_harf: bas_harf(&yazar), yazar, tarih: simdi(), metin: metin.to_string(), ust: Some(ust), ..Default::default() });
        d.yorum_secili = Some(kimlik);
    });
    yazim::bitti(ui, false);
    kartlari_guncelle(ui);
}

/// Yorumun çözüldü işaretini değiştirir.
fn coz_degistir(ui: &Uygulama, kimlik: u32) {
    let acik = durum(|d| {
        d.yorumlar.iter_mut().find(|y| y.kimlik == kimlik).map(|y| {
            y.cozuldu = !y.cozuldu;
            y.cozuldu
        })
    });
    let Some(acik) = acik else { return };
    yazim::bitti(ui, false);
    kartlari_guncelle(ui);
    bildir(ui, if acik { tr("Yorum çözüldü olarak işaretlendi.") } else { tr("Yorum yeniden açıldı.") });
}

/// Yanıtın üstü (yanıt değilse kendisi).
fn kok_yorum(kimlik: u32) -> u32 {
    durum(|d| d.yorumlar.iter().find(|y| y.kimlik == kimlik).and_then(|y| y.ust)).unwrap_or(kimlik)
}

fn yorum_sil(ui: &Uygulama, kimlik: Option<u32>) {
    let Some(k) = kimlik.or_else(imlecteki_yorum) else { return bildir(ui, tr("İmleç bir yorumun üstünde değil.")) };
    // Yorum silinince yanıtları da gider.
    let yanitlar: Vec<u32> = durum(|d| d.yorumlar.iter().filter(|y| y.ust == Some(k)).map(|y| y.kimlik).collect());
    yorumlari_kaldir(ui, move |y| y == k || yanitlar.contains(&y));
}

fn yorumlari_kaldir(ui: &Uygulama, sec: impl Fn(u32) -> bool) {
    let n = durum(|d| d.paragraflar.len());
    for i in 0..n {
        let Some((_, mut p)) = satir(i as i32) else { continue };
        if p.dilimler.iter().any(|d| d.bicim.yorum.is_some_and(&sec)) {
            let uzunluk = p.metin.len();
            p.bicim_uygula(0..uzunluk, &|bc| {
                if bc.yorum.is_some_and(&sec) {
                    bc.yorum = None;
                }
            });
            koy(i, p);
        }
    }
    durum(|d| {
        d.yorumlar.retain(|y| !sec(y.kimlik));
        if d.yorum_secili.is_some_and(&sec) {
            d.yorum_secili = None;
        }
    });
    yazim::bitti(ui, false);
    kartlari_guncelle(ui);
}

/// Yorum kartına dokunuldu: imleç yorumun başına, kart seçilir.
fn yorum_sec(ui: &Uygulama, kimlik: u32) {
    let kok = kok_yorum(kimlik);
    let yer = durum(|d| {
        d.paragraflar.iter().enumerate().find_map(|(i, p)| {
            p.araliklar().find(|(_, b)| b.yorum == Some(kok)).map(|(r, _)| (i, r))
        })
    });
    durum(|d| d.yorum_secili = Some(kimlik));
    if let Some((i, r)) = yer {
        yazim::imlec_koy(ui, Konum { p: i, b: r.start }, false);
        yazim::imlec_koy(ui, Konum { p: i, b: r.end }, true);
    }
    kartlari_guncelle(ui);
}

/// Sayfanın sağındaki yorum kartları: yorumun başladığı satır hizasında,
/// üst üste binmeden.
pub fn kartlari_guncelle(ui: &Uygulama) {
    let olcek = ui.get_olcek();
    let kartlar = durum(|d| {
        let mut v: Vec<(f32, YorumKart)> = Vec::new();
        for y in d.yorumlar.iter().filter(|y| y.ust.is_none()) {
            let yer = d.paragraflar.iter().enumerate().find_map(|(i, p)| {
                p.araliklar().find(|(_, b)| b.yorum == Some(y.kimlik)).map(|(r, _)| (i, r.start))
            });
            let Some((i, b)) = yer else { continue };
            let ust = d.yerler.get(i).map_or(0.0, |x| x.0);
            let satir_y = d.dizimler.get(i).and_then(Option::as_ref).map_or(0.0, |z| z.imlec(b).y);
            let bosluk = crate::tasarim::etkin(&d.paragraflar[i]).2 as f32 / crate::belge::TWIP * olcek;
            let yy = ust + bosluk + crate::sayfala::kay(i, satir_y);
            v.push((
                yy,
                YorumKart {
                    kimlik: y.kimlik as i32,
                    yazar: y.yazar.as_str().into(),
                    tarih: tarih_goster(&y.tarih).into(),
                    metin: y.metin.as_str().into(),
                    y: yy,
                    secili: d.yorum_secili == Some(y.kimlik),
                    yanit: false,
                    cozuldu: y.cozuldu,
                },
            ));
        }
        v.sort_by(|a, b| a.0.total_cmp(&b.0));
        // Yanıtlar üstlerinin hemen altında.
        let mut sirali: Vec<(f32, YorumKart)> = Vec::new();
        for (yy, k) in v {
            let ust = k.kimlik as u32;
            sirali.push((yy, k));
            for z in d.yorumlar.iter().filter(|z| z.ust == Some(ust)) {
                sirali.push((
                    yy,
                    YorumKart {
                        kimlik: z.kimlik as i32,
                        yazar: z.yazar.as_str().into(),
                        tarih: tarih_goster(&z.tarih).into(),
                        metin: z.metin.as_str().into(),
                        y: yy,
                        secili: d.yorum_secili == Some(z.kimlik),
                        yanit: true,
                        cozuldu: false,
                    },
                ));
            }
        }
        let mut v = sirali;
        // Üst üste binmesin (kart boyu tahmini: başlık + satırlar).
        let mut alt = f32::MIN;
        for (_, k) in &mut v {
            k.y = k.y.max(alt);
            let satirlar = (k.metin.chars().count() as f32 / 30.0).ceil().max(1.0);
            let dugmeler = if k.secili { 60.0 } else { 0.0 };
            let cozuldu = if k.cozuldu { 16.0 } else { 0.0 };
            alt = k.y + 40.0 + satirlar * 18.0 + dugmeler + cozuldu + 8.0;
        }
        v.into_iter().map(|(_, k)| k).collect::<Vec<_>>()
    });
    ui.set_yorumlar(ModelRc::new(VecModel::from(kartlar)));
}

fn tarih_goster(t: &str) -> String {
    t.get(..10)
        .map(|t| {
            let p: Vec<&str> = t.split('-').collect();
            if p.len() == 3 { format!("{}.{}.{}", p[2], p[1], p[0]) } else { t.to_string() }
        })
        .unwrap_or_default()
}

// ---------------------------------------------------------------- komutlar

pub fn goster(ui: &Uygulama) {
    let (izle, yazar, goster) = durum(|d| (d.izle, d.yazar.clone(), d.yorum_goster));
    ui.set_izle(izle);
    ui.set_yazar(SharedString::from(yazar));
    ui.set_yorum_goster(goster);
    kartlari_guncelle(ui);
}

pub fn komut(ui: &Uygulama, k: &str) {
    match k {
        "izle" => {
            let acik = durum(|d| {
                d.izle = !d.izle;
                d.oturum_izi = None;
                d.izle
            });
            ui.set_izle(acik);
            crate::degisik_yap(ui, true);
            bildir(ui, if acik { tr("Değişiklikler izleniyor: yazılan ve silinen metin işaretlenir.") } else { tr("Değişiklik izleme kapandı.") });
        }
        "sonraki" => git(ui, true),
        "onceki" => git(ui, false),
        "kabul" => coz(ui, true, false),
        "reddet" => coz(ui, false, false),
        "hepsini-kabul" => coz(ui, true, true),
        "hepsini-reddet" => coz(ui, false, true),
        "yorum" => yorum_sor(ui),
        "yorum-sil" => yorum_sil(ui, None),
        "yorumlari-sil" => {
            if durum(|d| d.yorumlar.is_empty()) {
                return bildir(ui, tr("Belgede yorum yok."));
            }
            yorumlari_kaldir(ui, |_| true);
        }
        "yorumlar" => {
            let g = durum(|d| {
                d.yorum_goster = !d.yorum_goster;
                d.yorum_goster
            });
            ui.set_yorum_goster(g);
        }
        "yazar" => {
            let ad = durum(|d| d.yazar.clone());
            crate::ekle::metin_sor(ui, crate::ekle::Duzen::Yazar, tr("Yazar adı"), tr("Değişiklikler ve yorumlar bu adla işaretlenir."), tr("Ad"), ad);
        }
        _ => {
            if let Some(n) = k.strip_prefix("sec:").and_then(|n| n.parse::<u32>().ok()) {
                yorum_sec(ui, n);
            } else if let Some(n) = k.strip_prefix("duzenle:").and_then(|n| n.parse::<u32>().ok()) {
                let metin = durum(|d| d.yorumlar.iter().find(|y| y.kimlik == n).map(|y| y.metin.clone())).unwrap_or_default();
                crate::ekle::metin_sor(ui, crate::ekle::Duzen::Yorum(Some(n)), tr("Yorumu düzenle"), tr("Boş bırakırsanız yorum silinir."), tr("Yorum"), metin);
            } else if let Some(n) = k.strip_prefix("sil:").and_then(|n| n.parse::<u32>().ok()) {
                yorum_sil(ui, Some(n));
            } else if let Some(n) = k.strip_prefix("yanitla:").and_then(|n| n.parse::<u32>().ok()) {
                crate::ekle::metin_sor(ui, crate::ekle::Duzen::Yanit(n), tr("Yanıtla"), tr("Yanıt yorumun altında görünür."), tr("Yanıt"), String::new());
            } else if let Some(n) = k.strip_prefix("coz:").and_then(|n| n.parse::<u32>().ok()) {
                coz_degistir(ui, n);
            }
        }
    }
}

/// Yazar adı penceresinden.
pub fn yazar_koy(ui: &Uygulama, ad: &str) {
    let ad = ad.trim();
    if ad.is_empty() {
        return;
    }
    durum(|d| {
        d.yazar = ad.to_string();
        d.oturum_izi = None;
    });
    ui.set_yazar(ad.into());
}

// ---------------------------------------------------------------- biçim izleme

/// Biçim değişikliği uygular; izleme açıksa önceki biçim saklanır (kendi
/// eklediği metinde saklanmaz, eski biçime dönünce iz kalkar).
pub fn bicim_degistir(p: &mut Paragraf, r: std::ops::Range<usize>, f: &dyn Fn(&mut Bicim)) {
    let Some((ekleme, _)) = izler() else {
        return p.bicim_uygula(r, f);
    };
    let (yazar, tarih) = (ekleme.yazar.clone(), ekleme.tarih.clone());
    p.bicim_uygula(r, &|bc| {
        let once = bc.temiz();
        f(bc);
        let kendi_eki = bc.iz.as_ref().is_some_and(|i| i.tur == IzTuru::Ekleme && i.yazar == yazar);
        if kendi_eki || bc.temiz() == once {
            return;
        }
        match &bc.bicim_izi {
            Some(iz) if iz.onceki == bc.temiz() => bc.bicim_izi = None,
            Some(_) => {}
            None => {
                bc.bicim_izi = Some(Rc::new(BicimIzi { yazar: yazar.clone(), tarih: tarih.clone(), onceki: once }));
            }
        }
    });
}

/// Paragraf stili/hizası değişmeden önce çağrılır: izleme açıksa önceki
/// hali saklanır.
pub fn paragraf_degisecek(p: &mut Paragraf) {
    let Some((ekleme, _)) = izler() else { return };
    if p.par_izi.is_none() && p.isaret.as_ref().is_none_or(|i| i.tur != IzTuru::Ekleme) {
        p.par_izi = Some(Rc::new(ParIzi { yazar: ekleme.yazar.clone(), tarih: ekleme.tarih.clone(), stil: p.stil, hiza: p.hiza, ham: None }));
    }
}

/// Paragraf değiştikten sonra: eski haline döndüyse iz kalkar.
pub fn paragraf_degisti(p: &mut Paragraf) {
    if p.par_izi.as_ref().is_some_and(|i| i.stil == p.stil && i.hiza == p.hiza) {
        p.par_izi = None;
    }
}
