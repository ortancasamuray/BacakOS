//! Düzenleyici: imleç, seçim, tuşlar, yazma, silme, biçim, pano, geri alma.
//!
//! Belge `Durum::paragraflar`dadır; her işlem paragrafları değiştirip
//! `koy`/`araya`/`kaldir` ile görünümü yeniler, sonra `degisik_yap` geri
//! alma yığınını günceller ve `imleci_goster` imleci Slint'e verir.

use bacak_sdk::dil::tr;
use slint::platform::Key;
use slint::{Model, ModelRc, VecModel};

use crate::belge::{self, Bicim, Paragraf, Stil, Tur};
use crate::{
    araya, bildir, degisik_yap, durum, ekle, hepsini_koy, kaldir, koy, korumali_aciklama, metinli, satir,
    satir_sayisi, sayaci_guncelle, secim_kutulari, Anlik, Uygulama,
};

/// Belgede bir yer: paragraf ve paragraf metnindeki bayt.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct Konum {
    pub p: usize,
    pub b: usize,
}

impl Konum {
    /// `n` paragraflı belgede geçerli bir yer.
    pub fn min_konum(self, n: usize) -> Konum {
        if self.p >= n {
            Konum { p: n.saturating_sub(1), b: 0 }
        } else {
            self
        }
    }
}

/// Seçimin baştaki ve sondaki ucu.
pub fn sirala(a: Konum, b: Konum) -> (Konum, Konum) {
    if a <= b {
        (a, b)
    } else {
        (b, a)
    }
}

// ---------------------------------------------------------------- imleç

/// İmleci koyar; `uzat` ise çapa yerinde kalır (seçim).
pub fn imlec_koy(ui: &Uygulama, k: Konum, uzat: bool) {
    durum(|d| {
        let n = d.paragraflar.len();
        let mut k = k.min_konum(n);
        k.b = belge::sinira_cek(&d.paragraflar[k.p].metin, k.b);
        if k != d.imlec {
            d.yazi_bicimi = None;
        }
        d.imlec = k;
        if !uzat {
            d.capa = k;
        }
    });
    imleci_goster(ui);
}

/// İmleci, seçim kutularını ve araç çubuğu durumunu Slint'e verir.
pub fn imleci_goster(ui: &Uygulama) {
    crate::gorunum::basliklari_guncelle(ui);
    crate::cizelge::imlec_degisti(ui);
    struct Gosterim {
        m: std::rc::Rc<VecModel<crate::ParagrafVeri>>,
        satirlar: Vec<(usize, Vec<crate::SecimKutu>)>,
        imlec: Konum,
        capa_b: usize,
        kutu: crate::duzen::Kutu,
        secim: bool,
        bicim: (bool, bool, bool),
        /// Göstergeler (punto, yazı tipi, renk…) için imleçteki ya da seçimin ilk harfindeki biçim.
        karakter: (Bicim, Stil),
    }
    let g = durum(|d| {
        let n = d.paragraflar.len();
        d.imlec = d.imlec.min_konum(n);
        d.capa = d.capa.min_konum(n);
        let (a, b) = sirala(d.imlec, d.capa);
        let yeni: Vec<usize> = if a == b { Vec::new() } else { (a.p..=b.p).collect() };
        let mut eski: Vec<usize> = std::mem::replace(&mut d.secili, yeni.clone());
        eski.extend(yeni);
        eski.sort_unstable();
        eski.dedup();
        let satirlar = eski.into_iter().filter(|&i| i < n).map(|i| (i, secim_kutulari(d, i))).collect();
        let kutu = d.dizimler[d.imlec.p].as_ref().map(|z| z.imlec(d.imlec.b)).unwrap_or_default();
        let capa_b = if d.capa.p == d.imlec.p {
            d.capa.b
        } else if d.capa.p < d.imlec.p {
            0
        } else {
            d.paragraflar[d.imlec.p].metin.len()
        };
        let karakter = {
            let p = &d.paragraflar[a.p];
            let bc = if a == b {
                d.yazi_bicimi.clone().unwrap_or_else(|| p.bicim_konumda(a.b))
            } else {
                let sonraki = p.metin[a.b.min(p.metin.len())..].chars().next().map_or(a.b, |c| a.b + c.len_utf8());
                p.bicim_konumda(sonraki)
            };
            (bc, p.stil)
        };
        // Araç çubuğundaki K/İ/A: seçimin tamamında ya da imleçte yazılacak biçim.
        let bicim = if a == b {
            let p = &d.paragraflar[a.p];
            let bc = d.yazi_bicimi.clone().unwrap_or_else(|| p.bicim_konumda(a.b));
            (bc.kalin_mi(p.stil), bc.italik_mi(p.stil), bc.alti)
        } else {
            let hepsi = |f: &dyn Fn(&Bicim, Stil) -> bool| {
                araliklar(d, a, b).iter().all(|(i, r)| {
                    let p = &d.paragraflar[*i];
                    !p.duz_mu() || p.hepsi(r.clone(), &|bc| f(bc, p.stil))
                })
            };
            (hepsi(&|bc, s| bc.kalin_mi(s)), hepsi(&|bc, s| bc.italik_mi(s)), hepsi(&|bc, _| bc.alti))
        };
        Gosterim { m: d.model.clone(), satirlar, imlec: d.imlec, capa_b, kutu, secim: a != b, bicim, karakter }
    });
    for (i, kutular) in g.satirlar {
        if let Some(mut v) = g.m.row_data(i) {
            v.secimler = ModelRc::new(VecModel::from(kutular));
            g.m.set_row_data(i, v);
        }
    }
    ui.set_aktif(g.imlec.p as i32);
    ui.set_imlec_sira(g.imlec.p as i32);
    ui.set_imlec_bayt(g.imlec.b as i32);
    ui.set_capa_bayt(g.capa_b as i32);
    ui.set_imlec_x(g.kutu.x);
    ui.set_imlec_y(g.kutu.y);
    ui.set_imlec_h(g.kutu.boy);
    ui.set_secim_var(g.secim);
    ui.set_b_kalin(g.bicim.0);
    ui.set_b_italik(g.bicim.1);
    ui.set_b_alti(g.bicim.2);
    crate::bicim::goster(ui, &g.karakter.0, g.karakter.1);
    ui.set_imlec_surum(ui.get_imlec_surum().wrapping_add(1));
    crate::tasarim::aralik_goster(ui);
    ui.set_imlecte_kopru(crate::kaynakca::imlecte_kopru());
    crate::bul::sayac(ui);
}

/// Seçimin paragraf başına bayt aralıkları.
pub(crate) fn araliklar(d: &crate::Durum, a: Konum, b: Konum) -> Vec<(usize, std::ops::Range<usize>)> {
    (a.p..=b.p)
        .map(|i| {
            let n = d.paragraflar[i].metin.len();
            (i, if i == a.p { a.b } else { 0 }..if i == b.p { b.b } else { n })
        })
        .collect()
}

/// Kullanıcı imleci kendisi taşıdı: art arda yazma bitti.
fn yazma_bitti() {
    durum(|d| d.yazi_suruyor = false);
}

pub(crate) fn konum() -> (Konum, Konum) {
    durum(|d| (d.imlec, d.capa))
}

// ---------------------------------------------------------------- geri alma

fn anlik(d: &crate::Durum) -> Anlik {
    Anlik {
        paragraflar: d.paragraflar.clone(),
        sayfa: d.sayfa.clone(),
        ust: d.ust.clone(),
        alt: d.alt.clone(),
        yorumlar: d.yorumlar.clone(),
        imlec: d.imlec,
        capa: d.capa,
    }
}

const GERI_SINIRI: usize = 200;

/// Değişiklikten sonra çağrılır: önceki hal geri yığınına girer. Art arda
/// yazılan harfler tek adımdır.
pub fn geri_kaydet() {
    durum(|d| {
        let yazi = std::mem::take(&mut d.yazi_bayragi);
        let simdi = anlik(d);
        if let Some(son) = d.son.take() {
            if !(yazi && d.yazi_suruyor) {
                d.geri.push(son);
                if d.geri.len() > GERI_SINIRI {
                    d.geri.remove(0);
                }
            }
        }
        d.yazi_suruyor = yazi;
        d.son = Some(simdi);
        d.ileri.clear();
    });
}

/// Belge yüklenince yığınlar boşalır.
pub fn geri_baslat() {
    durum(|d| {
        d.geri.clear();
        d.ileri.clear();
        d.yazi_suruyor = false;
        d.son = Some(anlik(d));
    });
}

fn anliga_don(ui: &Uygulama, a: Anlik) {
    durum(|d| {
        d.ust = a.ust.clone();
        d.alt = a.alt.clone();
        d.sayfa = a.sayfa.clone();
        d.yorumlar = a.yorumlar.clone();
    });
    crate::tasarim::goster(ui);
    crate::izleme::kartlari_guncelle(ui);
    fark_koy(a.paragraflar);
    durum(|d| {
        d.imlec = a.imlec;
        d.capa = a.capa;
        d.yazi_suruyor = false;
        d.degisik = true;
    });
    ui.set_degisik(true);
    ekle::bilgileri_goster(ui);
    sayaci_guncelle(ui);
    crate::bul::yenile(ui);
    imleci_goster(ui);
}

/// Son kaydedilen hâle döner (korumalı belgede değişikliği geri çevirir).
pub fn son_hale_don(ui: &Uygulama) {
    let Some(mut a) = durum(|d| d.son.clone()) else { return };
    let (degisik, imlec) = durum(|d| (d.degisik, d.imlec));
    // İmleç olduğu yerde kalır (değişiklik öncesi anlıktaki yerine atlamaz).
    let p = imlec.p.min(a.paragraflar.len().saturating_sub(1));
    let k = Konum { p, b: crate::belge::sinira_cek(&a.paragraflar[p].metin, imlec.b.min(a.paragraflar[p].metin.len())) };
    (a.imlec, a.capa) = (k, k);
    anliga_don(ui, a);
    durum(|d| d.degisik = degisik);
    ui.set_degisik(degisik);
}

pub fn geri_al(ui: &Uygulama) {
    let a = durum(|d| {
        let a = d.geri.pop()?;
        if let Some(s) = d.son.replace(a.clone()) {
            d.ileri.push(s);
        }
        Some(a)
    });
    match a {
        Some(a) => anliga_don(ui, a),
        None => bildir(ui, tr("Geri alınacak bir şey yok.")),
    }
}

pub fn yinele(ui: &Uygulama) {
    let a = durum(|d| {
        let a = d.ileri.pop()?;
        if let Some(s) = d.son.replace(a.clone()) {
            d.geri.push(s);
        }
        Some(a)
    });
    if let Some(a) = a {
        anliga_don(ui, a);
    }
}

/// Belgeyi yeni listeye çevirir; yalnız değişen paragraflar yeniden dizilir.
fn fark_koy(yeni: Vec<Paragraf>) {
    let eski = durum(|d| d.paragraflar.clone());
    if eski.len().abs_diff(yeni.len()) > 50 || eski.is_empty() || yeni.is_empty() {
        return hepsini_koy(yeni);
    }
    let bas = eski.iter().zip(&yeni).take_while(|(a, b)| a == b).count();
    let son = eski[bas..].iter().rev().zip(yeni[bas..].iter().rev()).take_while(|(a, b)| a == b).count();
    let (e_son, y_son) = (eski.len() - son, yeni.len() - son);
    let ortak = (e_son - bas).min(y_son - bas);
    for k in 0..ortak {
        koy(bas + k, yeni[bas + k].clone());
    }
    for _ in (bas + ortak)..e_son {
        kaldir(bas + ortak);
    }
    for (k, p) in yeni.into_iter().enumerate().take(y_son).skip(bas + ortak) {
        araya(k, p);
    }
}

// ---------------------------------------------------------------- tuşlar

fn tus_mu(c: char, k: Key) -> bool {
    c == char::from(k)
}

/// Özel tuş ya da kısayol; işlendiyse true (yazılabilir karakterler girdiye gider).
pub fn tus(ui: &Uygulama, metin: &str, shift: bool, ctrl: bool) -> bool {
    let mut cs = metin.chars();
    let (Some(c), None) = (cs.next(), cs.next()) else { return false };
    if ctrl {
        match c.to_lowercase().next().unwrap_or(c) {
            'c' => {
                kopyala(ui);
                return true;
            }
            'x' => {
                kes(ui);
                return true;
            }
            'a' => {
                tumunu_sec(ui);
                return true;
            }
            '*' => {
                ui.invoke_isaretler();
                return true;
            }
            'z' => {
                if shift {
                    yinele(ui)
                } else {
                    geri_al(ui)
                }
                return true;
            }
            'y' => {
                yinele(ui);
                return true;
            }
            _ => {}
        }
    }
    if tus_mu(c, Key::LeftArrow) || tus_mu(c, Key::RightArrow) {
        yatay(ui, tus_mu(c, Key::LeftArrow), shift, ctrl);
    } else if tus_mu(c, Key::UpArrow) || tus_mu(c, Key::DownArrow) {
        dikey(ui, tus_mu(c, Key::DownArrow), shift, 1);
    } else if tus_mu(c, Key::PageUp) || tus_mu(c, Key::PageDown) {
        dikey(ui, tus_mu(c, Key::PageDown), shift, 20);
    } else if tus_mu(c, Key::Home) || tus_mu(c, Key::End) {
        uca(ui, tus_mu(c, Key::End), shift, ctrl);
    } else if tus_mu(c, Key::Backspace) {
        geri_sil(ui, ctrl);
    } else if tus_mu(c, Key::Delete) {
        ileri_sil(ui, ctrl);
    } else if tus_mu(c, Key::Return) {
        if shift {
            metin_koy(ui, "\n", false, false);
        } else {
            enter(ui);
        }
    } else if (tus_mu(c, Key::Tab) || tus_mu(c, Key::Backtab)) && !ctrl {
        // Liste paragrafında (başında ya da seçimle) Tab düzeyi değiştirir.
        let geri = shift || tus_mu(c, Key::Backtab);
        let (k, cp) = konum();
        let liste_basi = k.b == 0 || k.p != cp.p;
        if !(liste_basi && crate::liste::duzey_degistir(ui, !geri)) && !geri {
            metin_koy(ui, "\t", false, false);
        }
    } else if tus_mu(c, Key::Escape) {
        if crate::boyaci::vazgec(ui) {
            return true;
        }
        let (i, c) = konum();
        if i == c {
            return false;
        }
        imlec_koy(ui, i, false);
    } else {
        return false;
    }
    true
}

fn onceki_karakter(m: &str, b: usize) -> usize {
    m[..b].char_indices().next_back().map_or(0, |(i, _)| i)
}

fn sonraki_karakter(m: &str, b: usize) -> usize {
    m[b..].chars().next().map_or(b, |c| b + c.len_utf8())
}

fn harf(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// Ctrl+sol: önceki kelimenin başı.
fn onceki_kelime(m: &str, b: usize) -> usize {
    let mut i = b;
    while i > 0 && !harf(m[..i].chars().next_back().unwrap_or(' ')) {
        i = onceki_karakter(m, i);
    }
    while i > 0 && harf(m[..i].chars().next_back().unwrap_or(' ')) {
        i = onceki_karakter(m, i);
    }
    i
}

/// Ctrl+sağ: sonraki kelimenin başı.
fn sonraki_kelime(m: &str, b: usize) -> usize {
    let mut i = b;
    while i < m.len() && harf(m[i..].chars().next().unwrap_or(' ')) {
        i = sonraki_karakter(m, i);
    }
    while i < m.len() && !harf(m[i..].chars().next().unwrap_or(' ')) {
        i = sonraki_karakter(m, i);
    }
    i
}

fn yatay(ui: &Uygulama, sola: bool, shift: bool, ctrl: bool) {
    yazma_bitti();
    let (imlec, capa) = konum();
    if !shift && imlec != capa {
        let (a, b) = sirala(imlec, capa);
        return imlec_koy(ui, if sola { a } else { b }, false);
    }
    let yeni = durum(|d| {
        d.hedef_x = None;
        let m = &d.paragraflar[imlec.p].metin;
        let n = d.paragraflar.len();
        if sola {
            if imlec.b > 0 {
                Konum { p: imlec.p, b: if ctrl { onceki_kelime(m, imlec.b) } else { onceki_karakter(m, imlec.b) } }
            } else if imlec.p > 0 {
                Konum { p: imlec.p - 1, b: d.paragraflar[imlec.p - 1].metin.len() }
            } else {
                imlec
            }
        } else if imlec.b < m.len() {
            Konum { p: imlec.p, b: if ctrl { sonraki_kelime(m, imlec.b) } else { sonraki_karakter(m, imlec.b) } }
        } else if imlec.p + 1 < n {
            Konum { p: imlec.p + 1, b: 0 }
        } else {
            imlec
        }
    });
    imlec_koy(ui, yeni, shift);
}

fn dikey(ui: &Uygulama, asagi: bool, shift: bool, adim: usize) {
    yazma_bitti();
    let (imlec, capa) = konum();
    let mut k = if !shift && imlec != capa {
        let (a, b) = sirala(imlec, capa);
        if asagi {
            b
        } else {
            a
        }
    } else {
        imlec
    };
    durum(|d| {
        let x = *d.hedef_x.get_or_insert_with(|| d.dizimler[k.p].as_ref().map_or(0.0, |z| z.imlec(k.b).x));
        for _ in 0..adim {
            let ic = d.dizimler[k.p].as_ref().and_then(|z| z.satir_kaydir(k.b, x, asagi));
            k = match ic {
                Some(b) => Konum { p: k.p, b },
                None => {
                    let hedef = if asagi { k.p + 1 } else { k.p.wrapping_sub(1) };
                    match d.dizimler.get(hedef) {
                        Some(z) => Konum { p: hedef, b: z.as_ref().map_or(0, |z| z.ucta(x, !asagi)) },
                        // Belgenin başı/sonu: satırın başına/sonuna.
                        None if asagi => Konum { p: k.p, b: d.paragraflar[k.p].metin.len() },
                        None => Konum { p: k.p, b: 0 },
                    }
                }
            };
        }
    });
    let x = durum(|d| d.hedef_x);
    imlec_koy(ui, k, shift);
    durum(|d| d.hedef_x = x);
}

fn uca(ui: &Uygulama, sona: bool, shift: bool, ctrl: bool) {
    yazma_bitti();
    let (imlec, _) = konum();
    let k = durum(|d| {
        d.hedef_x = None;
        if ctrl {
            if sona {
                let p = d.paragraflar.len() - 1;
                Konum { p, b: d.paragraflar[p].metin.len() }
            } else {
                Konum::default()
            }
        } else {
            let b = d.dizimler[imlec.p].as_ref().map_or(0, |z| z.satir_ucu(imlec.b, sona));
            Konum { p: imlec.p, b }
        }
    });
    imlec_koy(ui, k, shift);
}

pub fn tumunu_sec(ui: &Uygulama) {
    yazma_bitti();
    let son = durum(|d| {
        let p = d.paragraflar.len() - 1;
        d.capa = Konum::default();
        Konum { p, b: d.paragraflar[p].metin.len() }
    });
    imlec_koy(ui, son, true);
}

// ---------------------------------------------------------------- dokunma

/// Satırdaki (mantıksal piksel) noktanın bayt konumu.
fn noktadaki(i: usize, x: f32, y: f32) -> usize {
    durum(|d| d.dizimler.get(i).and_then(Option::as_ref).map_or(0, |z| z.noktadan(x, y)))
}

pub fn bas(ui: &Uygulama, i: i32, x: f32, y: f32, shift: bool) {
    let Ok(i) = usize::try_from(i) else { return };
    if i >= satir_sayisi() {
        return;
    }
    yazma_bitti();
    durum(|d| d.hedef_x = None);
    imlec_koy(ui, Konum { p: i, b: noktadaki(i, x, y) }, shift);
    korumaliysa_soyle(ui, i);
}

/// Basılı sürüklemede seçimi uzatır. `y` basılan satıra göredir; satırın
/// dışına çıktıysa satırların bilinen yerinden hedef paragraf bulunur.
pub fn surukle(ui: &Uygulama, i: i32, x: f32, y: f32) {
    let Ok(i) = usize::try_from(i) else { return };
    let k = durum(|d| {
        let n = d.paragraflar.len();
        if i >= n {
            return None;
        }
        let (mut j, mut yy) = (i, y);
        if let Some(&(sy, sh)) = d.yerler.get(i) {
            if y < 0.0 || y > sh {
                let mutlak = sy + y;
                if let Some(k) = d.yerler.iter().position(|&(a, h)| mutlak >= a && mutlak < a + h) {
                    j = k;
                    yy = crate::sayfala::geri(k, mutlak - d.yerler[k].0);
                } else if mutlak < 0.0 {
                    (j, yy) = (0, 0.0);
                } else {
                    (j, yy) = (n - 1, f32::MAX / 4.0);
                }
            }
        }
        let j = j.min(n - 1);
        let b = d.dizimler[j].as_ref().map_or(0, |z| z.noktadan(x, yy.min(z.boy - 1.0).max(0.0)));
        Some(Konum { p: j, b })
    });
    if let Some(k) = k {
        imlec_koy(ui, k, true);
    }
}

pub fn cift_tik(ui: &Uygulama, i: i32, x: f32, y: f32) {
    let Some((i, p)) = satir(i) else { return };
    let b = noktadaki(i, x, y);
    let (bas, son) = belge::kelime_araligi(&p.metin, b);
    durum(|d| d.capa = Konum { p: i, b: bas });
    imlec_koy(ui, Konum { p: i, b: son }, true);
}

pub fn sag_tik(ui: &Uygulama, i: i32, x: f32, y: f32) {
    let Ok(i) = usize::try_from(i) else { return };
    let k = Konum { p: i, b: noktadaki(i, x, y) };
    let (a, b) = sirala(konum().0, konum().1);
    if a == b || k < a || k > b {
        imlec_koy(ui, k, false);
    }
}

/// Satırın metin dışındaki yerine dokunuldu (blok, boşluk): paragrafın sonuna.
pub fn tikla_satir(ui: &Uygulama, i: i32) {
    let Some((i, p)) = satir(i) else { return };
    yazma_bitti();
    imlec_koy(ui, Konum { p: i, b: p.metin.len() }, false);
    korumaliysa_soyle(ui, i);
}

pub fn sona_git(ui: &Uygulama) {
    let n = satir_sayisi();
    if let Some((i, p)) = satir(n as i32 - 1) {
        imlec_koy(ui, Konum { p: i, b: p.metin.len() }, false);
    }
}

fn korumaliysa_soyle(ui: &Uygulama, i: usize) {
    if let Some((_, p)) = satir(i as i32) {
        if !p.duz_mu() {
            bildir(ui, korumali_aciklama(&p));
        }
    }
}

/// Araç çubuğu / bağlam menüsü komutları.
pub fn komut(ui: &Uygulama, k: &str) {
    match k {
        "kes" => kes(ui),
        "kopyala" => kopyala(ui),
        "tumu" => tumunu_sec(ui),
        "geri" => geri_al(ui),
        "yinele" => yinele(ui),
        // Uzun basış: seçim yoksa parmağın altındaki kelime seçilir.
        "kelime" | "menu-kelime" => {
            let (i, c) = konum();
            if i == c {
                if let Some((_, p)) = satir(i.p as i32) {
                    let (bas, son) = belge::kelime_araligi(&p.metin, i.b);
                    if son > bas {
                        durum(|d| d.capa = Konum { p: i.p, b: bas });
                        imlec_koy(ui, Konum { p: i.p, b: son }, true);
                    }
                }
            }
            if k == "menu-kelime" {
                crate::imla::menu_hazirla(ui);
            }
        }
        "menu" => crate::imla::menu_hazirla(ui),
        _ => {}
    }
}

// ---------------------------------------------------------------- değiştirme

/// Değişiklik bitti: geri alma, sayaç, imleç.
pub(crate) fn bitti(ui: &Uygulama, yazi: bool) {
    durum(|d| d.yazi_bayragi = yazi);
    // Alan metinleri (not numaraları, çapraz referanslar) geri alma anlığından önce.
    crate::kaynakca::guncelle(ui);
    degisik_yap(ui, true);
    sayaci_guncelle(ui);
    crate::bul::yenile(ui);
    imleci_goster(ui);
}

/// `bas..=son` paragraflarını `yeniler` ile değiştirir.
pub(crate) fn aralik_degistir(bas: usize, son: usize, yeniler: Vec<Paragraf>) {
    let ortak = (son + 1 - bas).min(yeniler.len());
    let mut it = yeniler.into_iter();
    for k in 0..ortak {
        koy(bas + k, it.next().expect("ortak"));
    }
    for _ in (bas + ortak)..=son {
        kaldir(bas + ortak);
    }
    for (k, p) in it.enumerate() {
        araya(bas + ortak + k, p);
    }
    if satir_sayisi() == 0 {
        araya(0, Paragraf::default());
    }
}

/// Seçimi siler (imleç seçimin başına); bir şey silindiyse true.
fn secimi_sil_ic(ui: &Uygulama) -> bool {
    let (i, c) = konum();
    let (a, b) = sirala(i, c);
    if a == b {
        return false;
    }
    if let Some((_, silme)) = crate::izleme::izler() {
        let imlec = crate::izleme::secimi_isaretle(a, b, &silme);
        durum(|d| {
            d.imlec = imlec;
            d.capa = imlec;
        });
        return true;
    }
    let (ilk, son) = (satir(a.p as i32).map(|x| x.1).unwrap_or_default(), satir(b.p as i32).map(|x| x.1).unwrap_or_default());
    if a.p == b.p {
        if !ilk.duz_mu() {
            if metinli(&ilk) {
                bildir(ui, korumali_aciklama(&ilk));
                return false;
            }
        } else {
            let mut p = ilk;
            p.aralik_sil(a.b..b.b);
            koy(a.p, p);
        }
        durum(|d| {
            d.imlec = a;
            d.capa = a;
        });
        return true;
    }
    // Uçlardaki korumalı paragraf yarım seçildiyse olduğu gibi kalır;
    // tamamı seçildiyse (blok) silinir.
    let bas: Option<Paragraf> = if ilk.duz_mu() {
        let mut h = ilk.kes(0..a.b);
        h.murekkep = ilk.murekkep.clone();
        h.yer_imleri = ilk.yer_imleri.clone();
        Some(h)
    } else if a.b == 0 {
        None
    } else {
        Some(ilk.clone())
    };
    let kuyruk: Option<Paragraf> = if son.duz_mu() {
        let mut t = son.kes(b.b..son.metin.len());
        t.murekkep = son.murekkep.clone();
        Some(t)
    } else if b.b >= son.metin.len() {
        None
    } else {
        Some(son.clone())
    };
    let mut yeniler = Vec::new();
    let mut imlec = Konum { p: a.p, b: 0 };
    match (bas, kuyruk) {
        (Some(mut h), Some(t)) if h.duz_mu() && t.duz_mu() => {
            imlec.b = h.metin.len();
            h.sona_ekle(&t);
            let tasinan = murekkep_tasi(&t.murekkep, b.p, a.p);
            h.murekkep.extend(tasinan);
            yeniler.push(h);
        }
        (h, t) => {
            if let Some(h) = h {
                imlec.b = if h.duz_mu() { h.metin.len() } else { 0 };
                yeniler.push(h);
            }
            if let Some(t) = t {
                if yeniler.is_empty() {
                    imlec.b = 0;
                }
                yeniler.push(t);
            }
        }
    }
    aralik_degistir(a.p, b.p, yeniler);
    durum(|d| {
        d.imlec = imlec.min_konum(d.paragraflar.len());
        d.capa = d.imlec;
    });
    true
}

/// Metni imlece (seçimin yerine) koyar. `satirlar`: `\n` paragraf böler
/// (yapıştırma); değilse satır sonu paragraf içinde kalır (Shift+Enter).
/// `korumalida_yeni`: korumalı paragraftaysa ardına yeni paragraf açılır
/// (araç çubuğundan simge/tarih), değilse açıklama gösterilir (klavye).
pub fn metin_koy(ui: &Uygulama, metin: &str, satirlar: bool, korumalida_yeni: bool) {
    let metin = metin.replace('\r', "");
    if metin.is_empty() {
        return;
    }
    let sildi = secimi_sil_ic(ui);
    let (k, _) = konum();
    let Some((mut i, mut p)) = satir(k.p as i32) else { return };
    let mut b = k.b;
    if !p.duz_mu() {
        if metinli(&p) && !korumalida_yeni {
            bildir(ui, korumali_aciklama(&p));
            if sildi {
                bitti(ui, false);
            }
            return;
        }
        // Blok (resim, nesne) ya da korumalı paragraf: ardına yeni paragraf.
        i += 1;
        p = Paragraf::default();
        b = 0;
        araya(i, p.clone());
    }
    let bicim = crate::izleme::yazma_bicimi(durum(|d| d.yazi_bicimi.take()).unwrap_or_else(|| p.yazma_bicimi(b)));
    let mut onceki: Vec<Paragraf> = Vec::new();
    let parcalar: Vec<&str> = if satirlar { metin.split('\n').collect() } else { vec![metin.as_str()] };
    for (n, parca) in parcalar.iter().enumerate() {
        if n > 0 {
            let (mut ilk, ikinci) = belge::bol(&p, b);
            ilk.isaret = crate::izleme::izler().map(|(e, _)| e).or(ilk.isaret);
            onceki.push(ilk);
            p = ikinci;
            b = 0;
        }
        p.araya(b, parca, &bicim);
        b += parca.len();
    }
    let ek = onceki.len();
    let tek_harf = metin.chars().count() == 1 && !metin.starts_with(char::is_whitespace);
    // Yazılmakta olan kelime bitene kadar yazım hatası sayılmaz.
    crate::imla::yaziliyor(tek_harf.then(|| (p.metin.clone(), b)));
    onceki.push(p);
    aralik_degistir(i, i, onceki);
    crate::imla::yaziliyor(None);
    durum(|d| {
        d.imlec = Konum { p: i + ek, b };
        d.capa = d.imlec;
    });
    bitti(ui, tek_harf);
}

/// Klavyeden (girdi kutusundan) gelen metin: tek satırsa yazma, çok
/// satırlıysa yapıştırmadır. Yazıt'ın kendi kopyaladığı metin biçimiyle gelir.
pub fn yaz(ui: &Uygulama, metin: &str) {
    let metin = metin.replace("\r\n", "\n");
    let pano = durum(|d| d.pano.clone());
    if let Some((duz, parcalar)) = pano {
        if duz == metin && !parcalar.is_empty() {
            return parcalari_koy(ui, parcalar);
        }
    }
    metin_koy(ui, &metin, true, false);
}

/// Biçimli paragraf parçalarını imlece koyar (Yazıt içi yapıştırma).
fn parcalari_koy(ui: &Uygulama, parcalar: Vec<Paragraf>) {
    if crate::izleme::izler().is_some() {
        // İzlemede yapıştırılan metin "eklendi" olarak girer.
        let duz = parcalar.iter().map(|p| p.metin.as_str()).collect::<Vec<_>>().join("\n");
        return metin_koy(ui, &duz, true, false);
    }
    let sildi = secimi_sil_ic(ui);
    let (k, _) = konum();
    let Some((mut i, mut p)) = satir(k.p as i32) else { return };
    let mut b = k.b;
    if !p.duz_mu() {
        if metinli(&p) {
            bildir(ui, korumali_aciklama(&p));
            if sildi {
                bitti(ui, false);
            }
            return;
        }
        i += 1;
        p = Paragraf::default();
        b = 0;
        araya(i, p.clone());
    }
    let mut bas = p.kes(0..b);
    bas.murekkep = p.murekkep.clone();
    let kuyruk = p.kes(b..p.metin.len());
    let n = parcalar.len();
    let mut yeniler: Vec<Paragraf> = Vec::new();
    let mut imlec_b = 0;
    for (k, parca) in parcalar.into_iter().enumerate() {
        let mut q = if k == 0 {
            let mut h = bas.clone();
            h.sona_ekle(&parca);
            h
        } else {
            parca
        };
        if k == n - 1 {
            imlec_b = q.metin.len();
            q.sona_ekle(&kuyruk);
        }
        yeniler.push(q);
    }
    aralik_degistir(i, i, yeniler);
    durum(|d| {
        d.imlec = Konum { p: i + n - 1, b: imlec_b };
        d.capa = d.imlec;
    });
    bitti(ui, false);
}

fn enter(ui: &Uygulama) {
    secimi_sil_ic(ui);
    let (k, _) = konum();
    if crate::liste::listeden_cik(ui, k, true) {
        return;
    }
    let Some((i, p)) = satir(k.p as i32) else { return };
    if !p.duz_mu() {
        // Korumalı içerik bölünmez: ardına boş paragraf açılır (tablodan sonra yazmak için).
        araya(i + 1, Paragraf::default());
        durum(|d| {
            d.imlec = Konum { p: i + 1, b: 0 };
            d.capa = d.imlec;
        });
        return bitti(ui, false);
    }
    let (mut ilk, mut ikinci) = belge::bol(&p, k.b);
    if let Some((ekleme, _)) = crate::izleme::izler() {
        // İzlenen yeni paragraf sonu.
        ilk.isaret = Some(ekleme);
    }
    if let Some(bc) = durum(|d| d.yazi_bicimi.clone()).filter(|_| ikinci.metin.is_empty()) {
        ikinci.dilimler = vec![belge::Dilim { uzunluk: 0, bicim: bc }];
    }
    koy(i, ilk);
    araya(i + 1, ikinci);
    durum(|d| {
        d.imlec = Konum { p: i + 1, b: 0 };
        d.capa = d.imlec;
    });
    bitti(ui, false);
}

/// Backspace.
fn geri_sil(ui: &Uygulama, ctrl: bool) {
    if secimi_sil_ic(ui) {
        return bitti(ui, false);
    }
    if crate::izleme::karakter_isaretle(ui, true, ctrl) {
        return;
    }
    let (k, _) = konum();
    let Some((i, mut p)) = satir(k.p as i32) else { return };
    if !metinli(&p) {
        return blok_sil(ui, i);
    }
    if !p.duz_mu() {
        if k.b == 0 && i > 0 {
            return yukari_birlestir(ui, i);
        }
        return bildir(ui, korumali_aciklama(&p));
    }
    if k.b > 0 {
        let bas = if ctrl { onceki_kelime(&p.metin, k.b) } else { onceki_karakter(&p.metin, k.b) };
        p.aralik_sil(bas..k.b);
        koy(i, p);
        durum(|d| {
            d.imlec = Konum { p: i, b: bas };
            d.capa = d.imlec;
        });
        return bitti(ui, !ctrl);
    }
    // Liste başında: önce düzey, sonra liste kalkar.
    if crate::liste::listeden_cik(ui, k, false) {
        return;
    }
    if i > 0 {
        yukari_birlestir(ui, i);
    }
}

/// Delete.
fn ileri_sil(ui: &Uygulama, ctrl: bool) {
    if secimi_sil_ic(ui) {
        return bitti(ui, false);
    }
    if crate::izleme::karakter_isaretle(ui, false, ctrl) {
        return;
    }
    let (k, _) = konum();
    let Some((i, mut p)) = satir(k.p as i32) else { return };
    if !metinli(&p) {
        return blok_sil(ui, i);
    }
    if !p.duz_mu() {
        return bildir(ui, korumali_aciklama(&p));
    }
    if k.b < p.metin.len() {
        let son = if ctrl { sonraki_kelime(&p.metin, k.b) } else { sonraki_karakter(&p.metin, k.b) };
        p.aralik_sil(k.b..son);
        koy(i, p);
        return bitti(ui, false);
    }
    let Some((_, alt)) = satir(i as i32 + 1) else { return };
    if !alt.duz_mu() && p.metin.is_empty() {
        // Korumalı bölümün önündeki boş paragraf silinir.
        kaldir(i);
        durum(|d| {
            d.imlec = Konum { p: i, b: 0 };
            d.capa = d.imlec;
        });
        return bitti(ui, false);
    }
    yukari_birlestir(ui, i + 1);
}

/// `i` paragrafını üsttekine ekler.
fn yukari_birlestir(ui: &Uygulama, i: usize) {
    let (Some((i, alt)), Some((_, ust))) = (satir(i as i32), satir(i as i32 - 1)) else { return };
    let git = |p: usize, b: usize| {
        durum(|d| {
            d.imlec = Konum { p, b };
            d.capa = d.imlec;
        })
    };
    if !alt.duz_mu() || !ust.duz_mu() {
        // Korumalı içerikle birleştirilmez. Boş paragraf yine silinebilir.
        if alt.duz_mu() && alt.metin.is_empty() {
            kaldir(i);
            let b = satir(i as i32 - 1).map_or(0, |(_, p)| p.metin.len());
            git(i - 1, b);
            bitti(ui, false);
        } else if alt.duz_mu() && !metinli(&ust) {
            // Resim/sayfa sonu/çizgi seçilir; bir daha Backspace onu siler.
            git(i - 1, 0);
            imleci_goster(ui);
        } else if alt.duz_mu() {
            bildir(ui, tr("Üstteki bölüm korumalı; bu paragrafla birleştirilemez."));
        }
        return;
    }
    let mut alt = alt;
    alt.murekkep = murekkep_tasi(&alt.murekkep, i, i - 1);
    let (p, yer) = belge::birlestir(&ust, &alt);
    koy(i - 1, p);
    kaldir(i);
    git(i - 1, yer);
    bitti(ui, false);
}

/// `kaynak` paragrafının izleri `hedef` paragrafına bağlanacak: aradaki
/// dikey uzaklık kadar kaydırılır (ekranda yerinde kalsınlar).
fn murekkep_tasi(liste: &[std::rc::Rc<crate::cizim::Cizgi>], kaynak: usize, hedef: usize) -> Vec<std::rc::Rc<crate::cizim::Cizgi>> {
    if liste.is_empty() {
        return Vec::new();
    }
    let (dy, olcek) = durum(|d| {
        let y = |i: usize| d.yerler.get(i).map_or(0.0, |y| y.0);
        (y(kaynak) - y(hedef), d.yakinlik)
    });
    crate::cizim::kaydir_liste(liste, dy, olcek)
}

pub fn blok_sil(ui: &Uygulama, i: usize) {
    let Some((i, p)) = satir(i as i32) else { return };
    if p.tur != Tur::Blok {
        return;
    }
    kaldir(i);
    if satir_sayisi() == 0 {
        araya(0, Paragraf::default());
    }
    durum(|d| {
        d.imlec = Konum { p: i.min(d.paragraflar.len() - 1), b: 0 };
        d.capa = d.imlec;
    });
    bitti(ui, false);
}

// ---------------------------------------------------------------- biçim

/// Araç çubuğu/kısayol biçimi: K/İ/A seçime (seçim yoksa imlecin içindeki
/// kelimeye, kelime dışındaysa yazılacak metne); stil ve hiza seçimdeki
/// paragraflara.
pub fn bicimle(ui: &Uygulama, tur: &str, deger: i32) {
    let (i, c) = konum();
    let (a, b) = sirala(i, c);
    let Some((_, ilk)) = satir(a.p as i32) else { return };
    if a.p == b.p && !ilk.duz_mu() {
        return bildir(ui, korumali_aciklama(&ilk));
    }
    match tur {
        "stil" | "hiza" => {
            // Aynı stile yeniden basmak normale döndürür (başlık aç/kapa).
            let yeni_stil = if ilk.stil.sira() == deger { Stil::Normal } else { Stil::sira_ile(deger) };
            for k in a.p..=b.p {
                let Some((_, mut p)) = satir(k as i32) else { continue };
                if !p.duz_mu() {
                    continue;
                }
                crate::izleme::paragraf_degisecek(&mut p);
                if tur == "stil" {
                    p.stil = yeni_stil;
                } else {
                    p.hiza = belge::Hiza::sira_ile(deger);
                }
                crate::izleme::paragraf_degisti(&mut p);
                koy(k, p);
            }
            bitti(ui, false);
        }
        "kalin" | "italik" | "alti" => {
            let durumu = |bc: &Bicim, s: Stil| match tur {
                "kalin" => bc.kalin_mi(s),
                "italik" => bc.italik_mi(s),
                _ => bc.alti,
            };
            let ayarla = |bc: &mut Bicim, ac: bool, s: Stil| match tur {
                "kalin" => bc.kalin_yap(ac, s),
                "italik" => bc.italik_yap(ac, s),
                _ => bc.alti = ac,
            };
            let mut araliklar: Vec<(usize, std::ops::Range<usize>)> = durum(|d| araliklar(d, a, b));
            if a == b {
                let (ws, we) = belge::kelime_araligi(&ilk.metin, a.b);
                if ws < a.b && a.b < we {
                    araliklar = vec![(a.p, ws..we)];
                } else {
                    // Kelime dışında: sonra yazılacak metnin biçimi.
                    durum(|d| {
                        let mut bc = d.yazi_bicimi.clone().unwrap_or_else(|| ilk.yazma_bicimi(a.b));
                        let ac = !durumu(&bc, ilk.stil);
                        ayarla(&mut bc, ac, ilk.stil);
                        d.yazi_bicimi = Some(bc);
                    });
                    return imleci_goster(ui);
                }
            }
            let hepsi = araliklar.iter().all(|(k, r)| {
                satir(*k as i32).is_none_or(|(_, p)| !p.duz_mu() || p.hepsi(r.clone(), &|bc| durumu(bc, p.stil)))
            });
            for (k, r) in araliklar {
                let Some((_, mut p)) = satir(k as i32) else { continue };
                if !p.duz_mu() || r.is_empty() {
                    continue;
                }
                let stil = p.stil;
                crate::izleme::bicim_degistir(&mut p, r, &|bc| ayarla(bc, !hepsi, stil));
                koy(k, p);
            }
            bitti(ui, false);
        }
        _ => {}
    }
}

// ---------------------------------------------------------------- pano

/// Seçimin biçimli parçaları ve düz metni.
fn secimi_al() -> Option<(String, Vec<Paragraf>)> {
    let (i, c) = konum();
    let (a, b) = sirala(i, c);
    if a == b {
        return None;
    }
    let mut parcalar = Vec::new();
    let mut duz: Vec<String> = Vec::new();
    for k in a.p..=b.p {
        let (_, p) = satir(k as i32)?;
        let r = if k == a.p { a.b } else { 0 }..if k == b.p { b.b } else { p.metin.len() };
        if metinli(&p) {
            let mut q = p.kes(r);
            duz.push(q.metin.clone());
            // Başka belgeye de yapıştırılabilir: özgün paket bağları taşınmaz.
            q.tur = Tur::Duz;
            q.etiket.clear();
            q.ozgun.clear();
            q.harf.clear();
            q.buyuk = 0;
            if p.tur == Tur::Blok {
                q.stil = Stil::Normal;
            }
            parcalar.push(q);
        } else {
            let metin = p.nesne.as_ref().map(|n| n.duz_metin()).unwrap_or_default();
            duz.push(metin.clone());
            parcalar.push(Paragraf::yeni(metin));
        }
    }
    Some((duz.join("\n"), parcalar))
}

pub fn kopyala(ui: &Uygulama) {
    let Some((duz, parcalar)) = secimi_al() else { return };
    ui.invoke_panoya(duz.as_str().into());
    durum(|d| d.pano = Some((duz, parcalar)));
}

pub fn kes(ui: &Uygulama) {
    kopyala(ui);
    if secimi_sil_ic(ui) {
        bitti(ui, false);
    }
}


// ---------------------------------------------------------------- yapay zekâ

/// Yapay zekânın üzerinde çalışacağı metin: seçim; seçim yoksa imlecin
/// paragrafı (`belge_bossa`: bütün belge). Aralık (başı, sonu) ile döner.
pub(crate) fn zeka_kaynak(belge_bossa: bool) -> Option<(Konum, Konum, String)> {
    let (i, c) = konum();
    let (a, b) = sirala(i, c);
    if a != b {
        return secimi_al().map(|(m, _)| (a, b, m)).filter(|(_, _, m)| !m.trim().is_empty());
    }
    if belge_bossa {
        let n = satir_sayisi();
        let son = satir(n as i32 - 1).map_or(0, |(_, p)| p.metin.len());
        let m = crate::belge_duz_metni();
        return (!m.trim().is_empty()).then_some((Konum { p: 0, b: 0 }, Konum { p: n.saturating_sub(1), b: son }, m));
    }
    let (_, p) = satir(a.p as i32)?;
    (metinli(&p) && !p.metin.trim().is_empty()).then(|| (Konum { p: a.p, b: 0 }, Konum { p: a.p, b: p.metin.len() }, p.metin.clone()))
}

/// İmleçten önceki en çok `en_cok` karakter (Devam et için).
pub(crate) fn zeka_imlecten_once(en_cok: usize) -> String {
    let (k, _) = konum();
    let mut parcalar: Vec<String> = Vec::new();
    let mut toplam = 0;
    for i in (0..=k.p).rev() {
        let Some((_, p)) = satir(i as i32) else { continue };
        if !metinli(&p) {
            continue;
        }
        let m = if i == k.p { p.metin[..k.b.min(p.metin.len())].to_string() } else { p.metin.clone() };
        toplam += m.chars().count();
        parcalar.push(m);
        if toplam >= en_cok {
            break;
        }
    }
    parcalar.reverse();
    let m = parcalar.join("\n");
    let fazla = m.chars().count().saturating_sub(en_cok);
    m.chars().skip(fazla).collect()
}

/// `a..b` aralığını yapay zekânın metniyle değiştirir (satırlar paragraf olur).
pub(crate) fn zeka_degistir(ui: &Uygulama, a: Konum, b: Konum, metin: &str) {
    durum(|d| d.capa = a);
    imlec_koy(ui, b, true);
    if !secimi_sil_ic(ui) && a != b {
        return;
    }
    metin_koy(ui, metin.trim_end(), true, true);
}

/// Metni `sonra` konumunun paragrafından sonra yeni Normal paragraflar olarak ekler.
pub(crate) fn zeka_alta_ekle(ui: &Uygulama, sonra: Konum, metin: &str) {
    let mut i = sonra.p + 1;
    let ilk = i;
    for satir_metni in metin.trim_end().split('\n') {
        araya(i, Paragraf::yeni(satir_metni.trim_end()));
        i += 1;
    }
    let son = i - 1;
    let uzunluk = satir(son as i32).map_or(0, |(_, p)| p.metin.len());
    durum(|d| d.capa = Konum { p: ilk, b: 0 });
    imlec_koy(ui, Konum { p: son, b: uzunluk }, true);
    bitti(ui, false);
}

/// Dikte ve "Belgeye ekle": metni imlecin olduğu yere yazar (seçim varsa yerine).
pub(crate) fn zeka_imlece_yaz(ui: &Uygulama, metin: &str) {
    let (k, _) = konum();
    // Kelimeye yapışmasın: imleçten önce harf varsa araya boşluk.
    let onceki = satir(k.p as i32).and_then(|(_, p)| p.metin[..k.b.min(p.metin.len())].chars().last());
    let m = if onceki.is_some_and(|c| !c.is_whitespace()) && !metin.starts_with(['\n', ' ', '.', ',']) { format!(" {metin}") } else { metin.to_string() };
    metin_koy(ui, &m, true, true);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kelime_atlama() {
        let m = "bir  iki, üç";
        assert_eq!(sonraki_kelime(m, 0), 5);
        assert_eq!(sonraki_kelime(m, 5), 10);
        assert_eq!(onceki_kelime(m, m.len()), 10);
        assert_eq!(onceki_kelime(m, 10), 5);
        assert_eq!(onceki_kelime(m, 5), 0);
        assert_eq!(onceki_karakter("aü", 3), 1);
        assert_eq!(sonraki_karakter("üa", 0), 2);
    }

    #[test]
    fn konum_sirasi() {
        let a = Konum { p: 1, b: 5 };
        let b = Konum { p: 2, b: 0 };
        assert_eq!(sirala(b, a), (a, b));
        assert!(Konum { p: 1, b: 9 } < b);
    }
}
