//! Sunum bölümü: slayt listesi, düzenleme alanı (seçme, taşıma, boyutlama,
//! döndürme, yazı düzenleme), şerit komutları ve sunum kipi.
//!
//! Sunu modeli `model`de; slaytlar `ciz` ile resim olarak çizilir. Etkin
//! sekmenin sunusu `HAL`dadır; öbür sekmeler `Kayit` olarak saklanır.

pub mod bul;
pub mod ciz;
pub mod model;
pub mod odp;
pub mod oynatici;
pub mod pptx;
pub mod sekil;

use bacak_sdk::dil::{tr, trf};
use std::cell::RefCell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use slint::platform::Key;
use slint::{Color, ComponentHandle, Model, ModelRc, SharedString, VecModel};

use crate::{SnIz, SnKatman, SnMedya, SnRozet, SnSekil, SnSlayt, SnTema, SnTutamac, SnVeriSatiri, SunumArayuz, Uygulama};
use ciz::Secenek;
use model::*;

/// Küçük resimlerin mantıksal eni.
const KUCUK_EN: f32 = 168.0;
const GERI_SINIRI: usize = 100;

#[derive(Clone)]
struct Anlik {
    sunum: Sunum,
    etkin: usize,
    secim: Option<usize>,
}

enum Surukleme {
    Yok,
    /// `hucre_idi`: tabloda dokunulan hücre zaten etkindi (bırakınca yazılır).
    /// `digerleri`: çoklu seçimde birlikte taşınan öbür nesneler.
    Tasi { ilk: (f64, f64), eski: Nesne, oynadi: bool, secili_idi: bool, hucre_idi: bool, digerleri: Vec<(usize, Nesne)> },
    Boyut { tur: i32, eski: Nesne, oynadi: bool },
    /// Boş yerden sürüklenen seçim çerçevesi (piksel).
    Cerceve { ilk: (f32, f32), son: (f32, f32) },
}

/// Asıl slayt düzenlenirken saklanan slaytlar ve geri alma geçmişi.
struct AsilKip {
    slaytlar: Vec<Slayt>,
    etkin: usize,
    eski: Slayt,
    geri: Vec<Anlik>,
    ileri: Vec<Anlik>,
    once: Anlik,
}

struct Duzen {
    nesne: usize,
    /// Tabloda düzenlenen hücre (satır, sütun).
    hucre: Option<(usize, usize)>,
    anlik: Anlik,
}

struct Iz {
    noktalar: Vec<(f32, f32)>,
    renk: Color,
}

#[derive(Clone, Copy, PartialEq)]
enum OynatmaTuru {
    Gecis,
    Adim,
}

/// Canlanan nesnenin katmanı: adımdaki animasyonları, kırpılmış resmi (piksel kutusu
/// `kutu`, tuval `boyut`), üst kenarı (slayt oranı) ve döndürülmüş kopyaların önbelleği.
struct Katman {
    ogeler: Vec<AdimOgesi>,
    kesit: ciz::Tuval,
    resim: slint::Image,
    kutu: (f32, f32, f32, f32),
    boyut: (f32, f32),
    ust: f32,
    donuk: HashMap<i32, (slint::Image, f32)>,
}

struct Oynatma {
    tur: OynatmaTuru,
    bas: std::time::Instant,
    /// ms
    sure: f32,
    katmanlar: Vec<Katman>,
}

struct Sunus {
    i: usize,
    /// Slaytta tamamlanan animasyon adımı sayısı.
    adim: usize,
    oynatma: Option<Oynatma>,
    /// Otomatik ilerleme zamanı.
    bekle: Option<std::time::Instant>,
    /// İlk çizimden sonra slayt hazırlığı (kendiliğinden oynayan adım, zamanlayıcı) yapılacak.
    ilk: bool,
    katman_model: Rc<VecModel<SnKatman>>,
    /// Oynayan ses/videolar (nesne sırası) ve görüntüleri; `medya_slayt`: hangi slaytın.
    oynaticilar: Vec<(usize, oynatici::Oynatici)>,
    medya_model: Rc<VecModel<SnMedya>>,
    medya_slayt: Option<usize>,
    bitti: bool,
    alan: (f32, f32, f32, f32),
    izler: HashMap<usize, Vec<Iz>>,
    bas: (f32, f32),
    ciziyor: bool,
    model: Rc<VecModel<SnIz>>,
}

struct Hal {
    sunum: Sunum,
    yol: Option<PathBuf>,
    degisik: bool,
    etkin: usize,
    secim: Option<usize>,
    geri: Vec<Anlik>,
    ileri: Vec<Anlik>,
    /// Düzenleme alanının mantıksal ölçüsü.
    tuval: (f32, f32),
    /// Slaytın alandaki yeri (x, y, en, boy).
    alan: (f32, f32, f32, f32),
    surukleme: Surukleme,
    duzen: Option<Duzen>,
    kucukler: Vec<Option<slint::Image>>,
    model: Rc<VecModel<SnSlayt>>,
    /// Tutamaçlar yerinde güncellenir (sürüklenen tutamaç yeniden kurulmasın).
    tutamaclar: Rc<VecModel<SnTutamac>>,
    pano: Vec<Nesne>,
    tema: usize,
    sun: Option<Sunus>,
    /// Seçili tablonun etkin hücresi (satır, sütun).
    hucre: Option<(usize, usize)>,
    /// Notlar düzenlenirken geri alma kaydı bir kez alınır.
    not_kayitli: bool,
    /// Grafik veri penceresinin taslağı ve grafiğin sırası.
    veri: Vec<Vec<String>>,
    veri_nesne: Option<usize>,
    /// Animasyonlar sekmesinde düzenlenen sınıf.
    anim_sinif: AnimSinif,
    /// Çoklu seçimde öbür seçili nesneler (`secim` de içinde olabilir).
    ekler: Vec<usize>,
    asil_kip: Option<AsilKip>,
    /// Denklem penceresinde düzenlenen nesne (yoksa yeni denklem).
    dk_nesne: Option<usize>,
}

thread_local! {
    static HAL: RefCell<Option<Hal>> = const { RefCell::new(None) };
    /// Sunumda geçiş ve animasyon kareleri.
    static ZAMAN: slint::Timer = slint::Timer::default();
    /// Sunumda video kareleri.
    static MEDYA_ZAMAN: slint::Timer = slint::Timer::default();
}

fn sinif_no(s: AnimSinif) -> usize {
    AnimSinif::HEPSI.iter().position(|x| *x == s).unwrap_or(0)
}

fn efekt_no(a: &Anim) -> i32 {
    a.sinif.efektler().iter().position(|e| *e == a.efekt).map_or(0, |k| k as i32)
}

/// Tablonun sütun/satır ölçülerini nesnenin enine/boyuna eşitler.
fn tablo_esitle(n: &mut Nesne) {
    let (en, boy) = (n.en.max(1), n.boy.max(1));
    if let Tur::Tablo(t) = &mut n.tur {
        let te: i64 = t.sutunlar.iter().sum();
        let tb: i64 = t.satirlar.iter().map(|(b, _)| *b).sum();
        if (te == en || te <= 0) && (tb == boy || tb <= 0) {
            return;
        }
        let t = Rc::make_mut(t);
        if te > 0 && te != en {
            for w in &mut t.sutunlar {
                *w = (*w as f64 * en as f64 / te as f64).round() as i64;
            }
            let fark = en - t.sutunlar.iter().sum::<i64>();
            if let Some(son) = t.sutunlar.last_mut() {
                *son += fark;
            }
        }
        if tb > 0 && tb != boy {
            for (b, _) in &mut t.satirlar {
                *b = (*b as f64 * boy as f64 / tb as f64).round() as i64;
            }
            let fark = boy - t.satirlar.iter().map(|(b, _)| *b).sum::<i64>();
            if let Some(son) = t.satirlar.last_mut() {
                son.0 += fark;
            }
        }
    }
}

/// Satırları yazılarına göre büyütür; nesnenin boyu satırların toplamı olur.
fn tablo_sigdir(n: &mut Nesne) {
    tablo_esitle(n);
    if let Tur::Tablo(t) = &mut n.tur {
        let t = Rc::make_mut(t);
        let sutunlar = t.sutunlar.clone();
        for (b, hucreler) in &mut t.satirlar {
            // Birden çok satıra yayılan ve örtülü hücreler satırı büyütmez.
            let gerek = hucreler
                .iter()
                .enumerate()
                .filter(|(_, h)| !h.ortulu && h.birlesik.is_none_or(|(rs, _)| rs < 2))
                .map(|(c, h)| ciz::yazi_boyu(&h.yazi, sutunlar[c.min(sutunlar.len())..(c + h.birlesik.map_or(1, |k| k.1)).min(sutunlar.len())].iter().sum::<i64>().max(1)))
                .max()
                .unwrap_or(0);
            if gerek > *b {
                *b = gerek;
            }
        }
        n.boy = t.satirlar.iter().map(|(b, _)| *b).sum::<i64>().max(1);
        n.en = t.sutunlar.iter().sum::<i64>().max(1);
    }
}

fn hal<R>(f: impl FnOnce(&mut Hal) -> R) -> R {
    HAL.with(|h| f(h.borrow_mut().as_mut().expect("sunum kurulmadı")))
}

fn g(ui: &Uygulama) -> SunumArayuz<'_> {
    ui.global::<SunumArayuz>()
}

fn renk(r: u32) -> Color {
    Color::from_rgb_u8((r >> 16) as u8, (r >> 8) as u8, r as u8)
}

fn renkten(c: Color) -> Option<u32> {
    (c.alpha() > 0).then(|| ((c.red() as u32) << 16) | ((c.green() as u32) << 8) | c.blue() as u32)
}

fn olcek(ui: &Uygulama) -> f32 {
    ui.window().scale_factor().max(0.5)
}

fn tus_mu(c: char, k: Key) -> bool {
    c == char::from(k)
}

impl Hal {
    fn slayt(&self) -> &Slayt {
        &self.sunum.slaytlar[self.etkin.min(self.sunum.slaytlar.len().saturating_sub(1))]
    }

    fn slayt_mut(&mut self) -> &mut Slayt {
        let i = self.etkin.min(self.sunum.slaytlar.len().saturating_sub(1));
        &mut self.sunum.slaytlar[i]
    }

    fn secili(&self) -> Option<&Nesne> {
        self.secim.and_then(|i| self.slayt().nesneler.get(i))
    }

    fn secili_mut(&mut self) -> Option<&mut Nesne> {
        let i = self.secim?;
        self.slayt_mut().nesneler.get_mut(i)
    }

    /// Seçili nesnelerin sıraları (küçükten büyüğe).
    fn secililer(&self) -> Vec<usize> {
        let n = self.slayt().nesneler.len();
        let mut v: Vec<usize> = self.secim.into_iter().chain(self.ekler.iter().copied()).filter(|i| *i < n).collect();
        v.sort_unstable();
        v.dedup();
        v
    }

    fn secimi_birak(&mut self) {
        self.secim = None;
        self.ekler.clear();
    }

    /// Piksel/EMU oranı.
    fn k(&self) -> f64 {
        self.alan.2 as f64 / self.sunum.en.max(1) as f64
    }

    fn emu(&self, x: f32, y: f32) -> (f64, f64) {
        let k = self.k();
        ((x - self.alan.0) as f64 / k, (y - self.alan.1) as f64 / k)
    }

    fn px(&self, x: f64, y: f64) -> (f32, f32) {
        let k = self.k();
        (self.alan.0 + (x * k) as f32, self.alan.1 + (y * k) as f32)
    }

    fn anlik(&self) -> Anlik {
        Anlik { sunum: self.sunum.clone(), etkin: self.etkin, secim: self.secim }
    }

    fn kaydet_geri(&mut self, a: Anlik) {
        self.geri.push(a);
        if self.geri.len() > GERI_SINIRI {
            self.geri.remove(0);
        }
        self.ileri.clear();
        self.degisik = true;
    }

    /// Değişiklikten önce çağrılır.
    fn degisecek(&mut self) {
        let a = self.anlik();
        self.kaydet_geri(a);
    }

    fn kucuk_bozuldu(&mut self, i: usize) {
        if let Some(k) = self.kucukler.get_mut(i) {
            *k = None;
        }
    }

    fn hepsi_bozuldu(&mut self) {
        self.kucukler = vec![None; self.sunum.slaytlar.len()];
    }

    /// Noktadaki en üstteki nesne.
    fn nesne_at(&self, x: f32, y: f32) -> Option<usize> {
        let (ex, ey) = self.emu(x, y);
        let pay = 6.0 / self.k();
        self.slayt().nesneler.iter().enumerate().rev().find(|(_, n)| icinde(n, ex, ey, pay)).map(|(i, _)| i)
    }

    /// Yeni nesnelerin yazı rengi: slayttaki içerik ya da başlık yazısının rengi.
    fn yazi_rengi(&self) -> u32 {
        let s = self.slayt();
        let bul = |y: Option<YerTutucu>| s.nesneler.iter().find(|n| n.yer == y && n.yazi.is_some()).map(|n| n.yazi.as_ref().unwrap().paragraflar[0].bicim().renk);
        bul(Some(YerTutucu::Icerik)).or(bul(Some(YerTutucu::AltBaslik))).or(bul(Some(YerTutucu::Baslik))).unwrap_or(match &s.arka {
            Arka::Renk(r) if parlaklik(*r) < 0.5 => 0xFFFFFF,
            _ => 0x1F2937,
        })
    }

    fn yazi_tipi(&self) -> Option<Rc<str>> {
        self.slayt().nesneler.iter().find_map(|n| n.yazi.as_ref().and_then(|y| y.paragraflar[0].bicim().yazi_tipi.clone()))
    }
}

/// Nokta (EMU) nesnenin üstünde mi.
fn icinde(n: &Nesne, x: f64, y: f64, pay: f64) -> bool {
    if matches!(n.tur, Tur::Cizgi) {
        let f = sekil::yerlestir(n.x as f64, n.y as f64, n.en as f64, n.boy as f64, n.don, n.yatay_cevir, n.dikey_cevir);
        let (a, b) = (f(0.0, 0.0), f(n.en as f64, n.boy as f64));
        let (dx, dy) = (b.0 - a.0, b.1 - a.1);
        let l2 = dx * dx + dy * dy;
        let t = if l2 == 0.0 { 0.0 } else { (((x - a.0) * dx + (y - a.1) * dy) / l2).clamp(0.0, 1.0) };
        let (px, py) = (a.0 + t * dx, a.1 + t * dy);
        return ((x - px).powi(2) + (y - py).powi(2)).sqrt() <= pay * 1.5;
    }
    let (cx, cy) = (n.x as f64 + n.en as f64 / 2.0, n.y as f64 + n.boy as f64 / 2.0);
    let (s, c) = (-n.don).to_radians().sin_cos();
    let (dx, dy) = (x - cx, y - cy);
    let (lx, ly) = (dx * c - dy * s, dx * s + dy * c);
    lx.abs() <= n.en as f64 / 2.0 + pay && ly.abs() <= n.boy as f64 / 2.0 + pay
}

// ---------------------------------------------------------------- çizim

fn alani_hesapla(h: &mut Hal) {
    let (w, hh) = h.tuval;
    let oran = h.sunum.boy as f32 / h.sunum.en.max(1) as f32;
    let pay = if w < 500.0 { 12.0 } else { 28.0 };
    let aw = (w - 2.0 * pay).min((hh - 2.0 * pay) / oran).max(40.0);
    let ah = aw * oran;
    h.alan = (((w - aw) / 2.0).round(), ((hh - ah) / 2.0).round(), aw.round(), ah.round());
}

/// Etkin slaytı çizer ve seçimi gösterir.
fn ciz(ui: &Uygulama) {
    let o = olcek(ui);
    let (resim, alan) = hal(|h| {
        let sec = Secenek { ipucu: true, gizle: h.duzen.as_ref().map(|d| d.nesne), hucre: h.duzen.as_ref().and_then(|d| d.hucre), ..Secenek::default() };
        let t = ciz::ciz(&h.sunum, h.etkin, (h.alan.2 * o).round() as u32, &sec);
        (t.slint(), h.alan)
    });
    let a = g(ui);
    a.set_tuval(resim);
    a.set_alan_x(alan.0);
    a.set_alan_y(alan.1);
    a.set_alan_w(alan.2);
    a.set_alan_h(alan.3);
    secimi_goster(ui);
}

/// Nesnenin (döndürülmüş) kutusu, alan pikselinde yol olarak.
fn kutu_yolu(h: &Hal, n: &Nesne) -> String {
    let (w, hh) = (n.en as f64, n.boy as f64);
    let f = sekil::yerlestir(n.x as f64, n.y as f64, w, hh, n.don, false, false);
    let mut yol = String::new();
    for (i, (lx, ly)) in [(0.0, 0.0), (w, 0.0), (w, hh), (0.0, hh)].iter().enumerate() {
        let p = f(*lx, *ly);
        let (x, y) = h.px(p.0, p.1);
        yol.push_str(&format!("{} {x} {y} ", if i == 0 { "M" } else { "L" }));
    }
    yol.push('Z');
    yol
}

fn secimi_goster(ui: &Uygulama) {
    let a = g(ui);
    let bilgi = hal(|h| {
        let n = h.secili()?.clone();
        let k = h.k();
        let mut yol = String::new();
        let mut tut = Vec::new();
        let (w, hh) = (n.en as f64, n.boy as f64);
        if matches!(n.tur, Tur::Cizgi) {
            let f = sekil::yerlestir(n.x as f64, n.y as f64, w, hh, n.don, n.yatay_cevir, n.dikey_cevir);
            let (p0, p1) = (f(0.0, 0.0), f(w, hh));
            let (a0, a1) = (h.px(p0.0, p0.1), h.px(p1.0, p1.1));
            yol = format!("M {} {} L {} {}", a0.0, a0.1, a1.0, a1.1);
            tut.push(SnTutamac { x: a0.0, y: a0.1, tur: 10 });
            tut.push(SnTutamac { x: a1.0, y: a1.1, tur: 11 });
        } else {
            let f = sekil::yerlestir(n.x as f64, n.y as f64, w, hh, n.don, false, false);
            for (i, (lx, ly)) in [(0.0, 0.0), (w, 0.0), (w, hh), (0.0, hh)].iter().enumerate() {
                let p = f(*lx, *ly);
                let (x, y) = h.px(p.0, p.1);
                yol.push_str(&format!("{} {x} {y} ", if i == 0 { "M" } else { "L" }));
            }
            yol.push('Z');
            let kucuk = w * k < 48.0 || hh * k < 48.0;
            let yerler = [(0.0, 0.0), (w / 2.0, 0.0), (w, 0.0), (w, hh / 2.0), (w, hh), (w / 2.0, hh), (0.0, hh), (0.0, hh / 2.0), (w / 2.0, -34.0 / k)];
            for (i, (lx, ly)) in yerler.iter().enumerate() {
                if (kucuk && matches!(i, 1 | 3 | 5 | 7)) || (i == 8 && matches!(n.tur, Tur::Tablo(_))) {
                    continue;
                }
                let p = f(*lx, *ly);
                let (x, y) = h.px(p.0, p.1);
                tut.push(SnTutamac { x, y, tur: i as i32 });
            }
        }
        // Tabloda etkin hücre
        let mut hucre_yol = String::new();
        if let (Tur::Tablo(t), Some((hr, hc))) = (&n.tur, h.hucre) {
            if hr < t.satir_sayisi() && hc < t.sutun_sayisi() {
                let f = sekil::yerlestir(n.x as f64, n.y as f64, w, hh, n.don, false, false);
                let (cx, cy, cw, ch) = t.hucre_kutusu(hr, hc, n.en, n.boy);
                for (i, (lx, ly)) in [(cx, cy), (cx + cw, cy), (cx + cw, cy + ch), (cx, cy + ch)].iter().enumerate() {
                    let p = f(*lx, *ly);
                    let (x, y) = h.px(p.0, p.1);
                    hucre_yol.push_str(&format!("{} {x} {y} ", if i == 0 { "M" } else { "L" }));
                }
                hucre_yol.push('Z');
            }
        }
        let sec = h.secililer();
        if sec.len() > 1 {
            // Çoklu seçim: her nesnenin çerçevesi, tutamaç yok.
            yol = sec.iter().map(|&i| kutu_yolu(h, &h.slayt().nesneler[i])).collect::<Vec<_>>().join(" ");
            tut.clear();
        }
        Some((n, yol, tut, hucre_yol, h.hucre))
    });
    rozetleri_goster(ui);
    a.set_secili(bilgi.is_some());
    let medya = bilgi.as_ref().and_then(|b| if let Tur::Medya(m) = &b.0.tur { Some(m.clone()) } else { None });
    a.set_medya_secili(medya.is_some());
    a.set_medya_oto(medya.as_ref().is_some_and(|m| m.oto));
    a.set_medya_dongu(medya.as_ref().is_some_and(|m| m.dongu));
    a.set_b_kopru(bilgi.as_ref().is_some_and(|b| b.0.ilk_kopru().is_some()));
    if a.get_sekme() == 9 && medya.is_none() {
        a.set_sekme(0);
    }
    let tablo = bilgi.as_ref().is_some_and(|b| matches!(b.0.tur, Tur::Tablo(_)));
    let grafik = bilgi.as_ref().and_then(|b| if let Tur::Grafik(gr) = &b.0.tur { Some(gr.clone()) } else { None });
    a.set_tablo_secili(tablo);
    a.set_grafik_secili(grafik.is_some());
    if let Some(gr) = &grafik {
        a.set_grafik_tur(match gr.tur {
            GrafikTur::Sutun => 0,
            GrafikTur::Cubuk => 1,
            GrafikTur::Cizgi => 2,
            GrafikTur::Pasta => 3,
        });
        a.set_grafik_gosterge(gr.gosterge);
    }
    if (a.get_sekme() == 6 && !tablo) || (a.get_sekme() == 7 && grafik.is_none()) {
        a.set_sekme(0);
    }
    anim_goster(ui, bilgi.as_ref().map(|b| &b.0));
    a.set_hucre_yol(bilgi.as_ref().map(|b| b.3.clone()).unwrap_or_default().into());
    let Some((n, yol, tut, _, hucre)) = bilgi else {
        a.set_yazi_var(false);
        a.set_denklem_secili(false);
        a.set_b_kalin(false);
        a.set_b_italik(false);
        a.set_b_alti(false);
        a.set_b_ustu(false);
        a.set_b_hiza(-1);
        a.set_b_boyut("".into());
        a.set_b_renk(Color::from_argb_u8(0, 0, 0, 0));
        a.set_b_dolgu(Color::from_argb_u8(0, 0, 0, 0));
        a.set_b_cizgi(Color::from_argb_u8(0, 0, 0, 0));
        a.set_b_madde(false);
        a.set_b_numara(false);
        hal(|h| h.tutamaclar.clone()).set_vec(Vec::new());
        return;
    };
    a.set_sec_yol(yol.into());
    let m = hal(|h| h.tutamaclar.clone());
    if m.row_count() == tut.len() {
        for (i, t) in tut.into_iter().enumerate() {
            if m.row_data(i).is_none_or(|e| e.x != t.x || e.y != t.y || e.tur != t.tur) {
                m.set_row_data(i, t);
            }
        }
    } else {
        m.set_vec(tut);
    }
    a.set_yazi_var(n.yazi_alabilir() || tablo);
    a.set_denklem_secili(matches!(n.tur, Tur::Denklem(_)));
    let bos = Color::from_argb_u8(0, 0, 0, 0);
    a.set_b_dolgu(n.dolgu.map_or(bos, renk));
    a.set_b_cizgi(n.cizgi.map_or(bos, |c| renk(c.0)));
    // Tabloda biçimler etkin (ya da ilk) hücreden.
    let yazi = match &n.tur {
        Tur::Tablo(t) => {
            let (hr, hc) = hucre.unwrap_or((0, 0));
            let hc_ = t.satirlar.get(hr).and_then(|(_, r)| r.get(hc));
            a.set_b_dolgu(hc_.and_then(|h| h.dolgu).map_or(bos, renk));
            a.set_b_cizgi(t.kenar.map_or(bos, |k| renk(k.0)));
            hc_.map(|h| h.yazi.clone())
        }
        _ => n.yazi.clone(),
    };
    if let Tur::Denklem(d) = &n.tur {
        a.set_b_boyut(((d.punto as f64 / 100.0).round() as u32).to_string().into());
        a.set_b_renk(renk(d.renk));
        return;
    }
    match &yazi {
        Some(y) => {
            let dilimler: Vec<&Bicim> = y.paragraflar.iter().flat_map(|p| if p.dilimler.is_empty() { vec![&p.bos_bicim] } else { p.dilimler.iter().map(|d| &d.bicim).collect() }).collect();
            let hepsi = |f: fn(&Bicim) -> bool| !dilimler.is_empty() && dilimler.iter().all(|b| f(b));
            a.set_b_kalin(hepsi(|b| b.kalin));
            a.set_b_italik(hepsi(|b| b.italik));
            a.set_b_alti(hepsi(|b| b.alti));
            a.set_b_ustu(hepsi(|b| b.ustu));
            let p0 = &y.paragraflar[0];
            a.set_b_hiza(match p0.hiza {
                Hiza::Sol => 0,
                Hiza::Orta => 1,
                Hiza::Sag => 2,
                Hiza::IkiYana => 3,
            });
            a.set_b_aralik(p0.aralik as f32);
            let b0 = p0.bicim();
            let punto = (b0.punto as f64 / 100.0 * y.olcek).round() as u32;
            a.set_b_boyut(punto.to_string().into());
            a.set_b_renk(renk(b0.renk));
            a.set_b_madde(y.paragraflar.iter().all(|p| p.madde.is_some_and(|c| c != '#')));
            a.set_b_numara(y.paragraflar.iter().all(|p| p.madde == Some('#')));
        }
        None => {
            a.set_b_kalin(false);
            a.set_b_italik(false);
            a.set_b_alti(false);
            a.set_b_ustu(false);
            a.set_b_hiza(-1);
            a.set_b_aralik(0.0);
            a.set_b_boyut("".into());
            a.set_b_renk(bos);
            a.set_b_madde(false);
            a.set_b_numara(false);
        }
    }
}

/// Seçili nesnenin animasyonları (Animasyonlar sekmesi).
fn anim_goster(ui: &Uygulama, n: Option<&Nesne>) {
    let a = g(ui);
    let sinif = hal(|h| h.anim_sinif);
    let efektler: Vec<i32> = AnimSinif::HEPSI.iter().map(|s| n.and_then(|n| n.animler.iter().find(|x| x.sinif == *s)).map_or(-1, efekt_no)).collect();
    a.set_anim_efekt(ModelRc::new(VecModel::from(efektler)));
    a.set_anim_sinif(if n.is_some() { sinif_no(sinif) as i32 } else { -1 });
    let etkin = n.and_then(|n| n.animler.iter().find(|x| x.sinif == sinif).copied());
    a.set_anim_var(etkin.is_some());
    if let Some(e) = etkin {
        a.set_anim_tetik(match e.tetik {
            Tetik::Tik => 0,
            Tetik::Birlikte => 1,
            Tetik::Sonra => 2,
        });
        a.set_anim_gecikme(e.gecikme as i32);
        a.set_anim_sure(e.sure as i32);
        a.set_anim_belir(e.efekt == Efekt::Belir);
        let no = hal(|h| h.slayt().adimlar().iter().position(|ad| ad.ogeler.iter().any(|o| o.anim == e)).map_or(0, |k| k as i32 + 1));
        a.set_anim_sira(no);
    } else {
        a.set_anim_sira(0);
    }
}

/// Animasyon adımı rozetleri, slaytın geçişi ve otomatik ilerlemesi.
fn rozetleri_goster(ui: &Uygulama) {
    let (rozetler, gecis, otomatik) = hal(|h| {
        let sl = h.slayt();
        let mut v = Vec::new();
        let mut sayac = vec![0usize; sl.nesneler.len()];
        for (k, adim) in sl.adimlar().iter().enumerate() {
            for o in &adim.ogeler {
                let n = &sl.nesneler[o.nesne];
                let (x, y) = h.px(n.x as f64, n.y as f64);
                let kay = sayac[o.nesne] as f32 * 26.0;
                sayac[o.nesne] += 1;
                v.push(SnRozet { x: x - kay, y, no: if adim.oto { "▸".into() } else { (k + usize::from(!sl.adimlar()[0].oto)).to_string().into() }, sinif: sinif_no(o.anim.sinif) as i32 });
            }
        }
        (v, sl.gecis, sl.otomatik)
    });
    let a = g(ui);
    a.set_rozetler(ModelRc::new(VecModel::from(rozetler)));
    a.set_gecis_tur(gecis.map_or(-1, |g| GecisTur::HEPSI.iter().position(|t| *t == g.tur).unwrap_or(0) as i32));
    a.set_gecis_sure(gecis.map_or(750, |g| g.sure as i32));
    a.set_otomatik(otomatik.map_or(-1, |ms| ms as i32));
}

/// Etkin slaytın notları (yazılan metin aynıysa dokunulmaz: imleç kaçmasın).
fn notlari_goster(ui: &Uygulama) {
    let n = hal(|h| h.slayt().notlar.clone());
    let a = g(ui);
    if a.get_notlar().as_str() != n {
        a.set_notlar(n.into());
        a.set_notlar_surum(a.get_notlar_surum() + 1);
    }
}

/// Küçük resimleri (bozulanları yeniden çizerek) listeye koyar.
fn kucukleri_goster(ui: &Uygulama) {
    let o = olcek(ui);
    let (model, ogeler) = hal(|h| {
        let n = h.sunum.slaytlar.len();
        h.kucukler.resize(n, None);
        for i in 0..n {
            if h.kucukler[i].is_none() {
                let t = ciz::ciz(&h.sunum, i, (KUCUK_EN * o).round() as u32, &Secenek::default());
                h.kucukler[i] = Some(t.slint());
            }
        }
        let ogeler: Vec<SnSlayt> = (0..n).map(|i| SnSlayt { resim: h.kucukler[i].clone().unwrap_or_default(), gizli: h.sunum.slaytlar[i].gizli, hareket: h.sunum.slaytlar[i].gecis.is_some() || h.sunum.slaytlar[i].otomatik.is_some() || h.sunum.slaytlar[i].nesneler.iter().any(|n| !n.animler.is_empty()) }).collect();
        (h.model.clone(), ogeler)
    });
    if model.row_count() == ogeler.len() {
        for (i, o) in ogeler.into_iter().enumerate() {
            model.set_row_data(i, o);
        }
    } else {
        model.set_vec(ogeler);
    }
    let a = g(ui);
    a.set_etkin(hal(|h| h.etkin) as i32);
}

fn durumu_goster(ui: &Uygulama) {
    let (ad, degisik, etkin, n, genis) = hal(|h| {
        (
            h.yol.as_deref().map_or_else(|| tr("Adsız sunu").to_string(), crate::dosya::ad),
            h.degisik,
            h.etkin,
            h.sunum.slaytlar.len(),
            h.sunum.en as f64 / h.sunum.boy.max(1) as f64 > 1.5,
        )
    });
    let a = g(ui);
    a.set_dosya_adi(ad.into());
    a.set_degisik(degisik);
    a.set_ozet(trf("Slayt {} / {}", &[&(etkin + 1), &n]).into());
    a.set_genis(genis);
    a.set_etkin(etkin as i32);
    notlari_goster(ui);
    crate::sekme::goster(ui);
}

/// Değişiklikten sonra: çiz, küçük resim, durum.
fn yenile(ui: &Uygulama) {
    hal(|h| {
        let e = h.etkin;
        h.kucuk_bozuldu(e);
        if h.secim.is_some_and(|i| i >= h.slayt().nesneler.len()) {
            h.secim = None;
        }
    });
    ciz(ui);
    kucukleri_goster(ui);
    durumu_goster(ui);
}

fn hepsini_yenile(ui: &Uygulama) {
    hal(|h| {
        h.etkin = h.etkin.min(h.sunum.slaytlar.len().saturating_sub(1));
        h.hepsi_bozuldu();
        if h.secim.is_some_and(|i| i >= h.slayt().nesneler.len()) {
            h.secim = None;
        }
        alani_hesapla(h);
    });
    ciz(ui);
    kucukleri_goster(ui);
    durumu_goster(ui);
}

// ---------------------------------------------------------------- dokunma

fn bas(ui: &Uygulama, x: f32, y: f32, ek: bool) {
    if hal(|h| h.duzen.is_some()) {
        duzen_bitir(ui, true);
    }
    hal(|h| {
        let bulunan = h.nesne_at(x, y);
        if ek {
            // Shift/Ctrl ile dokunma: nesneyi seçime ekler ya da çıkarır.
            if let Some(i) = bulunan {
                let mut v = h.secililer();
                match v.iter().position(|k| *k == i) {
                    Some(p) => {
                        v.remove(p);
                    }
                    None => v.push(i),
                }
                h.secim = v.last().copied();
                h.ekler = v;
                h.hucre = None;
            }
            h.surukleme = Surukleme::Yok;
            return;
        }
        match bulunan {
            Some(i) => {
                let sec = h.secililer();
                let coklu = sec.len() > 1 && sec.contains(&i);
                if !coklu {
                    h.ekler.clear();
                }
                let digerleri: Vec<(usize, Nesne)> = if coklu { sec.iter().filter(|k| **k != i).map(|&k| (k, h.slayt().nesneler[k].clone())).collect() } else { Vec::new() };
                let secili_idi = h.secim == Some(i) && !coklu;
                if !secili_idi {
                    h.hucre = None;
                }
                h.secim = Some(i);
                let eski = h.slayt().nesneler[i].clone();
                // Tabloda dokunulan hücre etkin olur.
                let mut hucre_idi = false;
                if let Tur::Tablo(t) = &eski.tur {
                    let (ex, ey) = h.emu(x, y);
                    let yeni = t.hucre_at(ex - eski.x as f64, ey - eski.y as f64, eski.en, eski.boy);
                    hucre_idi = secili_idi && yeni.is_some() && yeni == h.hucre;
                    if yeni.is_some() {
                        h.hucre = yeni;
                    }
                }
                h.surukleme = Surukleme::Tasi { ilk: h.emu(x, y), eski, oynadi: false, secili_idi, hucre_idi, digerleri };
            }
            None => {
                h.secimi_birak();
                h.hucre = None;
                h.surukleme = Surukleme::Cerceve { ilk: (x, y), son: (x, y) };
            }
        }
    });
    secimi_goster(ui);
}

fn tutamac(ui: &Uygulama, tur: i32) {
    let _ = ui;
    hal(|h| {
        if let Some(n) = h.secili().cloned() {
            h.surukleme = Surukleme::Boyut { tur, eski: n, oynadi: false };
        }
    });
}

/// Boyutlama: tutamaç `tur` noktaya (EMU) çekilince nesnenin yeni hali.
fn boyutla(eski: &Nesne, tur: i32, p: (f64, f64), en_kucuk: f64, oran_koru: bool) -> Nesne {
    let mut n = eski.clone();
    let (w, hh) = (eski.en as f64, eski.boy as f64);
    if tur == 10 || tur == 11 {
        let f = sekil::yerlestir(eski.x as f64, eski.y as f64, w, hh, eski.don, eski.yatay_cevir, eski.dikey_cevir);
        let (mut a, mut b) = (f(0.0, 0.0), f(w, hh));
        if tur == 10 {
            a = p;
        } else {
            b = p;
        }
        n.x = a.0.min(b.0).round() as i64;
        n.y = a.1.min(b.1).round() as i64;
        n.en = (b.0 - a.0).abs().round() as i64;
        n.boy = (b.1 - a.1).abs().round() as i64;
        n.yatay_cevir = b.0 < a.0;
        n.dikey_cevir = b.1 < a.1;
        n.don = 0.0;
        return n;
    }
    let (cx, cy) = (eski.x as f64 + w / 2.0, eski.y as f64 + hh / 2.0);
    if tur == 8 {
        let mut aci = ((p.1 - cy).atan2(p.0 - cx).to_degrees() + 90.0).rem_euclid(360.0);
        let yakin = (aci / 15.0).round() * 15.0;
        if (aci - yakin).abs() < 4.0 {
            aci = yakin.rem_euclid(360.0);
        }
        n.don = aci;
        return n;
    }
    let (s, c) = (-eski.don).to_radians().sin_cos();
    let (dx, dy) = (p.0 - cx, p.1 - cy);
    let (lx, ly) = (dx * c - dy * s, dx * s + dy * c);
    let (mut l, mut r, mut t, mut b) = (-w / 2.0, w / 2.0, -hh / 2.0, hh / 2.0);
    let sol = matches!(tur, 0 | 6 | 7);
    let sag = matches!(tur, 2..=4);
    let ust = matches!(tur, 0..=2);
    let alt = matches!(tur, 4..=6);
    if sol {
        l = lx.min(r - en_kucuk);
    }
    if sag {
        r = lx.max(l + en_kucuk);
    }
    if ust {
        t = ly.min(b - en_kucuk);
    }
    if alt {
        b = ly.max(t + en_kucuk);
    }
    if oran_koru && (sol || sag) && (ust || alt) && w > 0.0 && hh > 0.0 {
        let k = ((r - l) / w).max((b - t) / hh);
        let (nw, nh) = (w * k, hh * k);
        if sol {
            l = r - nw;
        } else {
            r = l + nw;
        }
        if ust {
            t = b - nh;
        } else {
            b = t + nh;
        }
    }
    let (mx, my) = ((l + r) / 2.0, (t + b) / 2.0);
    let (s2, c2) = eski.don.to_radians().sin_cos();
    let (gx, gy) = (cx + mx * c2 - my * s2, cy + mx * s2 + my * c2);
    n.en = (r - l).round() as i64;
    n.boy = (b - t).round() as i64;
    n.x = (gx - n.en as f64 / 2.0).round() as i64;
    n.y = (gy - n.boy as f64 / 2.0).round() as i64;
    n
}

fn surukle(ui: &Uygulama, x: f32, y: f32) {
    let ciz_gerek = hal(|h| {
        let p = h.emu(x, y);
        let k = h.k();
        let en_kucuk = h.sunum.en as f64 / 200.0;
        if let Surukleme::Cerceve { son, .. } = &mut h.surukleme {
            *son = (x, y);
            return true;
        }
        let Some(i) = h.secim else { return false };
        let ilk_hareket;
        let mut tasinan: Vec<(usize, Nesne)> = Vec::new();
        let yeni = match &mut h.surukleme {
            Surukleme::Yok | Surukleme::Cerceve { .. } => return false,
            Surukleme::Tasi { ilk, eski, oynadi, digerleri, .. } => {
                let (dx, dy) = (p.0 - ilk.0, p.1 - ilk.1);
                if !*oynadi && (dx * k).hypot(dy * k) < 5.0 {
                    return false;
                }
                ilk_hareket = !*oynadi;
                *oynadi = true;
                let kaydir = |e: &Nesne| {
                    let mut n = e.clone();
                    n.x = (e.x as f64 + dx).round() as i64;
                    n.y = (e.y as f64 + dy).round() as i64;
                    n
                };
                tasinan = digerleri.iter().map(|(k, e)| (*k, kaydir(e))).collect();
                kaydir(eski)
            }
            Surukleme::Boyut { tur, eski, oynadi } => {
                ilk_hareket = !*oynadi;
                *oynadi = true;
                let oran = matches!(eski.tur, Tur::Resim(..));
                let mut n = boyutla(eski, *tur, p, en_kucuk, oran);
                if matches!(n.tur, Tur::Tablo(_)) {
                    n.don = 0.0;
                    tablo_esitle(&mut n);
                }
                n
            }
        };
        if ilk_hareket {
            // Geri alma kaydı sürüklemeden önceki hal.
            let mut a = h.anlik();
            let (eski, digerleri) = match &h.surukleme {
                Surukleme::Tasi { eski, digerleri, .. } => (eski.clone(), digerleri.clone()),
                Surukleme::Boyut { eski, .. } => (eski.clone(), Vec::new()),
                _ => unreachable!(),
            };
            let e = a.etkin;
            for (k, n) in std::iter::once((i, eski)).chain(digerleri) {
                if let Some(m) = a.sunum.slaytlar[e].nesneler.get_mut(k) {
                    *m = n;
                }
            }
            h.kaydet_geri(a);
        }
        if let Some(n) = h.slayt_mut().nesneler.get_mut(i) {
            *n = yeni;
        }
        for (k, n) in tasinan {
            if let Some(m) = h.slayt_mut().nesneler.get_mut(k) {
                *m = n;
            }
        }
        true
    });
    if ciz_gerek {
        if let Some((x0, y0, x1, y1)) = hal(|h| if let Surukleme::Cerceve { ilk, son } = h.surukleme { Some((ilk.0, ilk.1, son.0, son.1)) } else { None }) {
            let a = g(ui);
            a.set_cerceve_x(x0.min(x1));
            a.set_cerceve_y(y0.min(y1));
            a.set_cerceve_w((x1 - x0).abs());
            a.set_cerceve_h((y1 - y0).abs());
            a.set_cerceve_var((x1 - x0).abs() > 4.0 || (y1 - y0).abs() > 4.0);
            return;
        }
        ciz(ui);
    }
}

fn birak(ui: &Uygulama) {
    g(ui).set_cerceve_var(false);
    let (duzenle, oynadi, secim_degisti) = hal(|h| {
        let s = std::mem::replace(&mut h.surukleme, Surukleme::Yok);
        match s {
            Surukleme::Tasi { oynadi: false, secili_idi: true, hucre_idi, .. } => (h.secili().is_some_and(|n| n.yazi_alabilir() || matches!(n.tur, Tur::Denklem(_)) || (matches!(n.tur, Tur::Tablo(_)) && hucre_idi)), false, false),
            Surukleme::Tasi { oynadi: false, digerleri, .. } if !digerleri.is_empty() => {
                // Çoklu seçimde kımıldamadan dokunulan nesne tek başına seçili kalır.
                h.ekler.clear();
                (false, false, true)
            }
            Surukleme::Tasi { oynadi, .. } | Surukleme::Boyut { oynadi, .. } => (false, oynadi, false),
            Surukleme::Cerceve { ilk, son } => {
                // Çerçevenin tümüyle içine giren nesneler seçilir.
                let (a, b) = (h.emu(ilk.0.min(son.0), ilk.1.min(son.1)), h.emu(ilk.0.max(son.0), ilk.1.max(son.1)));
                if (son.0 - ilk.0).abs() < 4.0 && (son.1 - ilk.1).abs() < 4.0 {
                    return (false, false, false);
                }
                let v: Vec<usize> = h.slayt().nesneler.iter().enumerate().filter(|(_, n)| {
                    let c = n.cevre();
                    c.0 >= a.0 && c.1 >= a.1 && c.2 <= b.0 && c.3 <= b.1
                }).map(|(i, _)| i).collect();
                h.secim = v.last().copied();
                h.ekler = v;
                (false, false, true)
            }
            Surukleme::Yok => (false, false, false),
        }
    });
    if oynadi {
        yenile(ui);
    } else if secim_degisti {
        secimi_goster(ui);
    }
    if duzenle {
        let i = hal(|h| h.secim);
        if let Some(i) = i {
            duzen_basla(ui, i, None);
        }
    }
}

// ---------------------------------------------------------------- yazı düzenleme

fn duzen_basla(ui: &Uygulama, i: usize, ek: Option<&str>) {
    if hal(|h| h.slayt().nesneler.get(i).is_some_and(|n| matches!(n.tur, Tur::Denklem(_)))) {
        return dk_ac(ui, Some(i));
    }
    let bilgi = hal(|h| {
        let k = h.k();
        let anlik = h.anlik();
        let mut hucre = h.hucre;
        let n = h.slayt_mut().nesneler.get_mut(i)?;
        if matches!(n.tur, Tur::Tablo(_)) {
            hucre = Some(hucre.unwrap_or((0, 0)));
            tablo_esitle(n);
        } else if !n.yazi_alabilir() {
            return None;
        } else {
            hucre = None;
        }
        // Düzenlenen yazı ve kutusu (EMU; tabloda hücre).
        let (y, x0, y0, en, boy): (&mut Yazi, f64, f64, f64, f64) = match (&mut n.tur, hucre) {
            (Tur::Tablo(t), Some((hr, hc))) => {
                let (cx, cy, cw, ch) = t.hucre_kutusu(hr, hc, n.en, n.boy);
                let t = Rc::make_mut(t);
                let satir = &mut t.satirlar.get_mut(hr)?.1;
                let hcl = satir.get_mut(hc)?;
                (&mut hcl.yazi, n.x as f64 + cx, n.y as f64 + cy, cw, ch)
            }
            _ => (n.yazi.get_or_insert_with(Yazi::default), n.x as f64, n.y as f64, n.en as f64, n.boy as f64),
        };
        let mut metin = y.paragraflar.iter().map(Paragraf::metin).collect::<Vec<_>>().join("\n");
        if let Some(e) = ek {
            metin.push_str(e);
        }
        let p0 = &y.paragraflar[0];
        let b = p0.bicim().clone();
        let boyut = (b.punto as f64 / 100.0 * EMU_PT * k * y.olcek) as f32;
        let hiza = match p0.hiza {
            Hiza::Orta => 1,
            Hiza::Sag => 2,
            _ => 0,
        };
        let dikey = match y.dikey {
            Dikey::Ust => 0,
            Dikey::Orta => 1,
            Dikey::Alt => 2,
        };
        // Maddeli metin madde iminden sonra başlar.
        let girinti = if p0.madde.is_some() { p0.sol as f64 * k } else { 0.0 };
        let ic = (y.bosluk[0] as f64 * k + girinti, y.bosluk[1] as f64 * k, y.bosluk[2] as f64 * k, y.bosluk[3] as f64 * k);
        let (w, hh) = (en * k, boy * k);
        let kutu = (x0, y0, w, hh, ic);
        h.duzen = Some(Duzen { nesne: i, hucre, anlik });
        h.hucre = hucre;
        h.secim = Some(i);
        Some((metin, b, boyut, hiza, dikey, kutu))
    });
    let Some((metin, b, boyut, hiza, dikey, (x0, y0, w, hh, ic))) = bilgi else { return };
    let (px, py) = hal(|h| h.px(x0, y0));
    let a = g(ui);
    a.set_duzen_x(px + ic.0 as f32 - 4.0);
    a.set_duzen_y(py + ic.1 as f32 - 2.0);
    a.set_duzen_w((w - ic.0 - ic.2) as f32 + 8.0);
    a.set_duzen_h(((hh - ic.1 - ic.3) as f32 + 4.0).max(boyut * 1.4));
    a.set_duzen_boyut(boyut.max(6.0));
    a.set_duzen_renk(renk(b.renk));
    a.set_duzen_kalin(b.kalin);
    a.set_duzen_italik(b.italik);
    a.set_duzen_aile(b.yazi_tipi.as_deref().unwrap_or("").into());
    a.set_duzen_hiza(hiza);
    a.set_duzen_dikey(dikey);
    a.set_duzen_metni(metin.into());
    a.set_duzen_surum(a.get_duzen_surum() + 1);
    a.set_duzenleniyor(true);
    ciz(ui);
}

/// Düz metni paragraflara çevirir: değişmeyen paragraf biçimini korur,
/// değişen paragraf kendi (ya da üstündekinin) baskın biçimini alır.
fn metni_yaz(y: &mut Yazi, metin: &str) {
    let eski = std::mem::take(&mut y.paragraflar);
    let mut yeni = Vec::new();
    for (i, satir) in metin.split('\n').enumerate() {
        let sablon = eski.get(i.min(eski.len().saturating_sub(1))).cloned().unwrap_or_default();
        if i < eski.len() && sablon.metin() == satir {
            yeni.push(sablon);
            continue;
        }
        let b = sablon.bicim().clone();
        let mut p = Paragraf { dilimler: Vec::new(), bos_bicim: b.clone(), ..sablon };
        if !satir.is_empty() {
            p.dilimler.push(Dilim { metin: satir.to_string(), bicim: b });
        }
        yeni.push(p);
    }
    y.paragraflar = yeni;
}

fn duzen_bitir(ui: &Uygulama, kabul: bool) {
    let metin = g(ui).get_duzen_metni().to_string();
    let degisti = hal(|h| {
        let Some(d) = h.duzen.take() else { return false };
        if !kabul {
            return false;
        }
        let Some(n) = h.slayt_mut().nesneler.get_mut(d.nesne) else { return false };
        if let (Tur::Tablo(t), Some((hr, hc))) = (&mut n.tur, d.hucre) {
            let Some(hcl) = Rc::make_mut(t).satirlar.get_mut(hr).and_then(|(_, r)| r.get_mut(hc)) else { return false };
            if hcl.yazi.duz_metin() == metin {
                return false;
            }
            metni_yaz(&mut hcl.yazi, &metin);
            tablo_sigdir(n);
            h.kaydet_geri(d.anlik);
            return true;
        }
        let y = n.yazi.get_or_insert_with(Yazi::default);
        if y.duz_metin() == metin {
            return false;
        }
        metni_yaz(y, &metin);
        h.kaydet_geri(d.anlik);
        true
    });
    g(ui).set_duzenleniyor(false);
    if degisti {
        yenile(ui);
    } else {
        ciz(ui);
    }
}

// ---------------------------------------------------------------- biçim

/// Seçili nesnenin bütün yazısına uygular (düzenleme sürüyorsa önce biter, sonra sürer).
fn yaziya_uygula(ui: &Uygulama, f: impl Fn(&mut Yazi)) {
    let duzende = hal(|h| h.duzen.as_ref().map(|d| d.nesne));
    if duzende.is_some() {
        duzen_bitir(ui, true);
    }
    let oldu = hal(|h| {
        let sec = h.secililer();
        if sec.len() > 1 {
            let yazili: Vec<usize> = sec.into_iter().filter(|&i| h.slayt().nesneler[i].yazi_alabilir()).collect();
            if yazili.is_empty() {
                return false;
            }
            h.degisecek();
            for i in yazili {
                f(h.slayt_mut().nesneler[i].yazi.get_or_insert_with(Yazi::default));
            }
            return true;
        }
        let tablo = h.secili().is_some_and(|n| matches!(n.tur, Tur::Tablo(_)));
        if !tablo && !h.secili().is_some_and(|n| n.yazi_alabilir()) {
            return false;
        }
        h.degisecek();
        let hucre = h.hucre;
        let n = h.secili_mut().unwrap();
        if let Tur::Tablo(t) = &mut n.tur {
            // Etkin hücreye, yoksa bütün hücrelere.
            for (r, (_, satir)) in Rc::make_mut(t).satirlar.iter_mut().enumerate() {
                for (c, hc) in satir.iter_mut().enumerate() {
                    if hucre.is_none_or(|x| x == (r, c)) {
                        f(&mut hc.yazi);
                    }
                }
            }
            tablo_sigdir(n);
        } else {
            f(n.yazi.get_or_insert_with(Yazi::default));
        }
        true
    });
    if oldu {
        yenile(ui);
    } else if duzende.is_none() {
        crate::bildir(ui, tr("Önce yazısı olan bir nesne seçin."));
    }
    if let Some(i) = duzende {
        duzen_basla(ui, i, None);
    }
}

fn bicimlere(y: &mut Yazi, f: impl Fn(&mut Bicim)) {
    for p in &mut y.paragraflar {
        f(&mut p.bos_bicim);
        for d in &mut p.dilimler {
            f(&mut d.bicim);
        }
    }
    // Aynı biçimli komşu dilimler birleşir.
    for p in &mut y.paragraflar {
        let mut v: Vec<Dilim> = Vec::new();
        for d in p.dilimler.drain(..) {
            match v.last_mut() {
                Some(son) if son.bicim == d.bicim => son.metin.push_str(&d.metin),
                _ => v.push(d),
            }
        }
        p.dilimler = v;
    }
}

fn hepsi(y: &Yazi, f: impl Fn(&Bicim) -> bool) -> bool {
    y.paragraflar.iter().all(|p| if p.dilimler.is_empty() { f(&p.bos_bicim) } else { p.dilimler.iter().all(|d| f(&d.bicim)) })
}

fn ac_kapa(ui: &Uygulama, oku: fn(&Bicim) -> bool, yaz: fn(&mut Bicim, bool)) {
    yaziya_uygula(ui, |y| {
        let deger = !hepsi(y, oku);
        bicimlere(y, |b| yaz(b, deger));
    });
}

fn boyut_degistir(ui: &Uygulama, f: impl Fn(u32) -> u32) {
    if hal(|h| h.secili().is_some_and(|n| matches!(n.tur, Tur::Denklem(_)))) {
        return nesneye_uygula(ui, |n| {
            if let Tur::Denklem(d) = &mut n.tur {
                let d = Rc::make_mut(d);
                d.punto = f(d.punto).clamp(600, 40_000);
                denklem_boyutla(n);
            }
        });
    }
    yaziya_uygula(ui, |y| {
        let o = y.olcek;
        y.olcek = 1.0;
        bicimlere(y, |b| b.punto = f(((b.punto as f64) * o).round() as u32).clamp(600, 40_000));
    });
}

const BOYUTLAR: [u32; 18] = [8, 9, 10, 11, 12, 14, 16, 18, 20, 24, 28, 32, 36, 40, 44, 54, 60, 72];

fn madde_yap(ui: &Uygulama, im: char) {
    yaziya_uygula(ui, |y| {
        let ac = !y.paragraflar.iter().all(|p| p.madde.is_some_and(|c| (c == '#') == (im == '#')));
        for p in &mut y.paragraflar {
            if ac {
                p.madde = Some(im);
                if p.sol == 0 {
                    p.sol = 342_900 * (p.duzey as i64 + 1);
                    p.asili = 342_900;
                }
            } else {
                p.madde = None;
                p.sol = 0;
                p.asili = 0;
            }
        }
    });
}

fn nesneye_uygula(ui: &Uygulama, mut f: impl FnMut(&mut Nesne)) {
    if hal(|h| h.duzen.is_some()) {
        duzen_bitir(ui, true);
    }
    let oldu = hal(|h| {
        let sec = h.secililer();
        if sec.is_empty() {
            return false;
        }
        h.degisecek();
        for i in sec {
            f(&mut h.slayt_mut().nesneler[i]);
        }
        true
    });
    if oldu {
        yenile(ui);
    } else {
        crate::bildir(ui, tr("Önce bir nesne seçin."));
    }
}

fn renk_sec(ui: &Uygulama, hedef: i32, c: Color) {
    let r = renkten(c);
    match hedef {
        0 if hal(|h| h.secili().is_some_and(|n| matches!(n.tur, Tur::Denklem(_)))) => nesneye_uygula(ui, |n| {
            if let Tur::Denklem(d) = &mut n.tur {
                Rc::make_mut(d).renk = r.unwrap_or(0);
            }
        }),
        0 => yaziya_uygula(ui, |y| bicimlere(y, |b| b.renk = r.unwrap_or(0))),
        1 | 4 if hal(|h| h.secili().is_some_and(|n| matches!(n.tur, Tur::Tablo(_)))) => {
            let hucre = hal(|h| h.hucre);
            nesneye_uygula(ui, |n| {
                if let Tur::Tablo(t) = &mut n.tur {
                    for (ri, (_, satir)) in Rc::make_mut(t).satirlar.iter_mut().enumerate() {
                        for (c, hc) in satir.iter_mut().enumerate() {
                            if hucre.is_none_or(|x| x == (ri, c)) {
                                hc.dolgu = r;
                            }
                        }
                    }
                }
            })
        }
        2 | 5 if hal(|h| h.secili().is_some_and(|n| matches!(n.tur, Tur::Tablo(_)))) => nesneye_uygula(ui, |n| {
            if let Tur::Tablo(t) = &mut n.tur {
                let t = Rc::make_mut(t);
                t.kenar = r.map(|r| (r, t.kenar.map_or(12_700, |k| k.1)));
            }
        }),
        1 => nesneye_uygula(ui, |n| {
            if !matches!(n.tur, Tur::Cizgi | Tur::Tablo(_) | Tur::Grafik(_) | Tur::Grup(_) | Tur::Medya(_)) {
                n.dolgu = r;
            }
        }),
        2 => nesneye_uygula(ui, |n| {
            if !matches!(n.tur, Tur::Grup(_)) {
                n.cizgi = r.map(|r| (r, n.cizgi.map_or(19_050, |c| c.1)));
            }
        }),
        3 => {
            hal(|h| {
                h.degisecek();
                h.slayt_mut().arka = Arka::Renk(r.unwrap_or(0xFFFFFF));
            });
            yenile(ui);
        }
        _ => {}
    }
}

// ---------------------------------------------------------------- ekleme

fn ekle(ui: &Uygulama, n: Nesne, duzenle: bool) {
    if hal(|h| h.duzen.is_some()) {
        duzen_bitir(ui, true);
    }
    let i = hal(|h| {
        h.degisecek();
        h.slayt_mut().nesneler.push(n);
        let i = h.slayt().nesneler.len() - 1;
        h.secim = Some(i);
        h.ekler.clear();
        i
    });
    yenile(ui);
    if duzenle {
        duzen_basla(ui, i, None);
    }
}

fn metin_kutusu(ui: &Uygulama) {
    let n = hal(|h| {
        let (w, hh) = (h.sunum.en, h.sunum.boy);
        let mut n = Nesne::yeni(Tur::Sekil("rect".into()), w / 4, hh * 2 / 5, w / 2, hh / 8);
        let b = Bicim { punto: 2400, renk: h.yazi_rengi(), yazi_tipi: h.yazi_tipi(), ..Bicim::default() };
        n.yazi = Some(Yazi { paragraflar: vec![Paragraf { bos_bicim: b, ..Paragraf::default() }], ..Yazi::default() });
        n
    });
    ekle(ui, n, true);
}

fn sekil_ekle(ui: &Uygulama, prst: &str) {
    let n = hal(|h| {
        let (w, hh) = (h.sunum.en, h.sunum.boy);
        let a = w.min(hh) / 3;
        let mut n = Nesne::yeni(Tur::Sekil(prst.into()), (w - a) / 2, (hh - a) / 2, a, a);
        let vurgu = TEMALAR[h.tema].vurgu;
        n.dolgu = Some(vurgu);
        n.cizgi = Some((rgb_hsl(hsl(vurgu).0, hsl(vurgu).1, (hsl(vurgu).2 * 0.7).clamp(0.0, 1.0)), 12_700));
        let yazi_renk = if parlaklik(vurgu) < 0.6 { 0xFFFFFF } else { 0x111827 };
        let b = Bicim { punto: 1800, renk: yazi_renk, yazi_tipi: h.yazi_tipi(), ..Bicim::default() };
        n.yazi = Some(Yazi { paragraflar: vec![Paragraf { hiza: Hiza::Orta, bos_bicim: b, ..Paragraf::default() }], dikey: Dikey::Orta, ..Yazi::default() });
        n
    });
    ekle(ui, n, false);
}

fn cizgi_ekle(ui: &Uygulama) {
    let n = hal(|h| {
        let (w, hh) = (h.sunum.en, h.sunum.boy);
        let mut n = Nesne::yeni(Tur::Cizgi, w * 3 / 10, hh / 2, w * 2 / 5, 0);
        n.cizgi = Some((h.yazi_rengi(), 28_575));
        n
    });
    ekle(ui, n, false);
}

fn tablo_ekle(ui: &Uygulama, satir: usize, sutun: usize) {
    let n = hal(|h| {
        let (w, hh) = (h.sunum.en, h.sunum.boy);
        let en = (w * 4 / 5).min(sutun as i64 * 1_828_800);
        let boy = (satir as i64 * 457_200).min(hh * 7 / 10);
        let t = Tablo::yeni(satir, sutun, en, boy, &TEMALAR[h.tema], h.yazi_tipi());
        h.hucre = Some((0, 0));
        Nesne::yeni(Tur::Tablo(Rc::new(t)), (w - en) / 2, (hh - boy) / 2, en, boy)
    });
    ekle(ui, n, false);
    g(ui).set_sekme(6);
    secimi_goster(ui);
}

/// Takvim penceresinden ay tablosu: birleşik başlık, gün adları, haftalar.
pub(crate) fn takvim_ekle(ui: &Uygulama, baslik: &str, satirlar: &[[String; 7]]) {
    let n = hal(|h| {
        let (w, hh) = (h.sunum.en, h.sunum.boy);
        let (en, boy) = (w * 7 / 10, hh * 7 / 10);
        let mut t = Tablo::yeni(satirlar.len() + 1, 7, en, boy, &TEMALAR[h.tema], h.yazi_tipi());
        for (r, (_, hucreler)) in t.satirlar.iter_mut().enumerate() {
            for (c, hucre) in hucreler.iter_mut().enumerate() {
                let metin = match r {
                    0 if c == 0 => baslik,
                    0 => "",
                    _ => &satirlar[r - 1][c],
                };
                for p in &mut hucre.yazi.paragraflar {
                    p.hiza = Hiza::Orta;
                    p.bos_bicim.kalin = r <= 1;
                }
                metni_yaz(&mut hucre.yazi, metin);
                if r == 0 {
                    hucre.birlesik = (c == 0).then_some((1, 7));
                    hucre.ortulu = c > 0;
                }
            }
        }
        h.hucre = Some((0, 0));
        Nesne::yeni(Tur::Tablo(Rc::new(t)), (w - en) / 2, (hh - boy) / 2, en, boy)
    });
    ekle(ui, n, false);
    g(ui).set_sekme(6);
    secimi_goster(ui);
}

/// Takvimden tarih: düzenlenen ya da seçili yazıya, yoksa yeni metin kutusuna.
pub(crate) fn takvim_tarih(ui: &Uygulama, metin: &str) {
    let yazi_var = hal(|h| h.duzen.is_some() || h.secim.is_some_and(|i| h.slayt().nesneler.get(i).is_some_and(|n| n.yazi_alabilir() || matches!(n.tur, Tur::Tablo(_)))));
    if !yazi_var {
        metin_kutusu(ui);
    }
    zeka_dikte(ui, metin);
}

fn grafik_ekle(ui: &Uygulama, tur: usize) {
    let tur = [GrafikTur::Sutun, GrafikTur::Cubuk, GrafikTur::Cizgi, GrafikTur::Pasta][tur.min(3)];
    let n = hal(|h| {
        let (w, hh) = (h.sunum.en, h.sunum.boy);
        let (en, boy) = (w * 3 / 5, hh * 3 / 5);
        let renk = match &h.slayt().arka {
            Arka::Renk(r) if parlaklik(*r) < 0.5 => h.yazi_rengi(),
            _ => 0x404040,
        };
        Nesne::yeni(Tur::Grafik(Rc::new(Grafik::ornek(tur, renk))), (w - en) / 2, (hh - boy) / 2 + hh / 20, en, boy)
    });
    ekle(ui, n, false);
    g(ui).set_sekme(7);
    secimi_goster(ui);
    veri_ac(ui);
}

/// Tablo komutları etkin hücreye göre.
fn tablo_islem(ui: &Uygulama, ne: &str) {
    let hucre = hal(|h| h.hucre.unwrap_or((0, 0)));
    if !hal(|h| h.secili().is_some_and(|n| matches!(n.tur, Tur::Tablo(_)))) {
        crate::bildir(ui, tr("Önce bir tablo seçin."));
        return;
    }
    let tema = hal(|h| (TEMALAR[h.tema], h.yazi_tipi()));
    let mut yeni_hucre = Some(hucre);
    let mut uyari: Option<&str> = None;
    nesneye_uygula(ui, |n| {
        let (r, c) = hucre;
        if let Tur::Tablo(t) = &mut n.tur {
            let t = Rc::make_mut(t);
            let (sw, sh) = (t.sutunlar.get(c).copied().unwrap_or(0), t.satirlar.get(r).map_or(0, |s| s.0));
            match ne {
                "tablo-satir-ust" => {
                    t.satir_ekle(r, r);
                    n.boy += sh;
                }
                "tablo-satir-alt" => {
                    t.satir_ekle(r + 1, r);
                    n.boy += sh;
                }
                "tablo-sutun-sol" => {
                    t.sutun_ekle(c, c);
                    n.en += sw;
                }
                "tablo-sutun-sag" => {
                    t.sutun_ekle(c + 1, c);
                    n.en += sw;
                }
                "tablo-satir-sil" if t.satir_sayisi() > 1 => {
                    t.satir_sil(r);
                    n.boy -= sh;
                }
                "tablo-sutun-sil" if t.sutun_sayisi() > 1 => {
                    t.sutun_sil(c);
                    n.en -= sw;
                }
                "tablo-birlestir-sag" | "tablo-birlestir-alt" => {
                    let (r0, c0) = t.koken(r, c);
                    let (rs, cs) = t.kapsam(r0, c0);
                    let komsu = if ne == "tablo-birlestir-sag" { (r0, c0 + cs) } else { (r0 + rs, c0) };
                    if komsu.0 < t.satir_sayisi() && komsu.1 < t.sutun_sayisi() && t.birlestir((r0, c0), komsu) {
                        yeni_hucre = Some((r0, c0));
                    } else {
                        uyari = Some(tr("Birleştirilecek komşu hücre yok."));
                    }
                    return;
                }
                "tablo-coz" => {
                    if !t.coz(r, c) {
                        uyari = Some(tr("Bu hücre birleştirilmiş değil."));
                    }
                    yeni_hucre = Some(t.koken(r, c));
                    return;
                }
                "tablo-stil" => {
                    let mut yeni = Tablo::yeni(t.satir_sayisi(), t.sutun_sayisi(), n.en, n.boy, &tema.0, tema.1.clone());
                    for (ri, (b, satir)) in yeni.satirlar.iter_mut().enumerate() {
                        *b = t.satirlar[ri].0;
                        for (ci, hc) in satir.iter_mut().enumerate() {
                            let eski = &t.satirlar[ri].1.get(ci).map(|h| h.yazi.clone()).unwrap_or_default();
                            let b0 = hc.yazi.paragraflar[0].bos_bicim.clone();
                            let mut y = eski.clone();
                            bicimlere(&mut y, |b| {
                                b.renk = b0.renk;
                                b.kalin = b0.kalin;
                                b.yazi_tipi = b0.yazi_tipi.clone();
                            });
                            hc.yazi = Yazi { dikey: Dikey::Orta, ..y };
                            if let Some(e) = t.satirlar[ri].1.get(ci) {
                                hc.birlesik = e.birlesik;
                                hc.ortulu = e.ortulu;
                            }
                        }
                    }
                    yeni.sutunlar = t.sutunlar.clone();
                    *t = yeni;
                }
                _ => {}
            }
            let (nr, nc) = (t.satir_sayisi(), t.sutun_sayisi());
            yeni_hucre = Some((r.min(nr - 1), c.min(nc - 1)));
            if ne == "tablo-satir-alt" {
                yeni_hucre = Some((r + 1, c));
            }
            if ne == "tablo-sutun-sag" {
                yeni_hucre = Some((r, c + 1));
            }
        }
        tablo_esitle(n);
    });
    hal(|h| h.hucre = yeni_hucre);
    secimi_goster(ui);
    if let Some(u) = uyari {
        crate::bildir(ui, u);
    }
}

// ---------------------------------------------------------------- grafik verileri

fn veri_goster(ui: &Uygulama) {
    let satirlar = hal(|h| h.veri.clone());
    let m: Vec<SnVeriSatiri> = satirlar.into_iter().map(|r| SnVeriSatiri { hucreler: ModelRc::new(VecModel::from(r.into_iter().map(SharedString::from).collect::<Vec<_>>())) }).collect();
    g(ui).set_veri(ModelRc::new(VecModel::from(m)));
}

fn veri_ac(ui: &Uygulama) {
    let bilgi = hal(|h| {
        let i = h.secim?;
        let Tur::Grafik(gr) = &h.slayt().nesneler.get(i)?.tur else { return None };
        let gr = gr.clone();
        let mut v = vec![std::iter::once(String::new()).chain(gr.seriler.iter().map(|s| s.ad.clone())).collect::<Vec<_>>()];
        for (c, k) in gr.kategoriler.iter().enumerate() {
            v.push(std::iter::once(k.clone()).chain(gr.seriler.iter().map(|s| ciz::sayi_yazisi(s.degerler.get(c).copied().unwrap_or(0.0)))).collect());
        }
        h.veri = v;
        h.veri_nesne = Some(i);
        Some(gr.baslik.clone())
    });
    let Some(baslik) = bilgi else {
        crate::bildir(ui, tr("Önce bir grafik seçin."));
        return;
    };
    veri_goster(ui);
    let a = g(ui);
    a.set_veri_baslik(baslik.into());
    a.set_veri_acik(true);
}

fn veri_degistir(ui: &Uygulama, ne: &str) {
    hal(|h| {
        let v = &mut h.veri;
        let sutun = v.first().map_or(1, Vec::len);
        match ne {
            "veri-satir+" => {
                let mut r = vec![trf("Kategori {}", &[&v.len()])];
                r.resize(sutun, "0".into());
                v.push(r);
            }
            "veri-satir-" if v.len() > 2 => {
                v.pop();
            }
            "veri-sutun+" => {
                for (i, r) in v.iter_mut().enumerate() {
                    r.push(if i == 0 { trf("Seri {}", &[&sutun]) } else { "0".into() });
                }
            }
            "veri-sutun-" if sutun > 2 => {
                for r in v.iter_mut() {
                    r.pop();
                }
            }
            _ => {}
        }
    });
    veri_goster(ui);
}

fn veri_bitir(ui: &Uygulama, kabul: bool) {
    let baslik = g(ui).get_veri_baslik().to_string();
    g(ui).set_veri_acik(false);
    if !kabul {
        return;
    }
    let oldu = hal(|h| {
        let i = h.veri_nesne.take()?;
        let v = std::mem::take(&mut h.veri);
        let Tur::Grafik(eski) = &h.slayt().nesneler.get(i)?.tur else { return None };
        let eski = eski.clone();
        let mut gr = (*eski).clone();
        let sayi = |s: &str| s.trim().replace(' ', "").replace(',', ".").parse::<f64>().unwrap_or(0.0);
        let adlar: Vec<String> = v.first().map(|r| r.iter().skip(1).cloned().collect()).unwrap_or_default();
        gr.kategoriler = v.iter().skip(1).map(|r| r.first().cloned().unwrap_or_default()).collect();
        gr.seriler = adlar
            .iter()
            .enumerate()
            .map(|(si, ad)| Seri {
                ad: ad.clone(),
                degerler: v.iter().skip(1).map(|r| r.get(si + 1).map_or(0.0, |s| sayi(s))).collect(),
                renk: eski.seriler.get(si).map_or(GRAFIK_RENKLERI[si % GRAFIK_RENKLERI.len()], |s| s.renk),
                tur: eski.seriler.get(si).and_then(|s| s.tur),
            })
            .collect();
        gr.baslik = baslik.trim().to_string();
        gr.duzelt();
        h.degisecek();
        h.slayt_mut().nesneler[i].tur = Tur::Grafik(Rc::new(gr));
        Some(())
    });
    if oldu.is_some() {
        yenile(ui);
    }
}

fn grafik_degistir(ui: &Uygulama, f: impl Fn(&mut Grafik)) {
    nesneye_uygula(ui, |n| {
        if let Tur::Grafik(gr) = &mut n.tur {
            f(Rc::make_mut(gr));
        }
    });
}

// ---------------------------------------------------------------- geçiş ve animasyon

fn gecis_ayarla_slayt(ui: &Uygulama, f: impl FnOnce(&mut Option<u32>)) {
    hal(|h| {
        h.degisecek();
        f(&mut h.slayt_mut().otomatik);
    });
    yenile(ui);
    rozetleri_goster(ui);
}

fn gecis_ayarla(ui: &Uygulama, f: impl Fn(&mut Option<Gecis>)) {
    if hal(|h| h.duzen.is_some()) {
        duzen_bitir(ui, true);
    }
    hal(|h| {
        h.degisecek();
        f(&mut h.slayt_mut().gecis);
    });
    yenile(ui);
    rozetleri_goster(ui);
}

/// Seçili nesnenin etkin sınıftaki animasyonunu değiştirir.
fn anim_degistir(ui: &Uygulama, f: impl FnOnce(&mut Vec<Anim>, AnimSinif, u32)) {
    if !hal(|h| h.secim.is_some()) {
        crate::bildir(ui, tr("Önce bir nesne seçin."));
        return;
    }
    hal(|h| {
        h.degisecek();
        let en_buyuk = h.slayt().nesneler.iter().flat_map(|n| n.animler.iter().map(|a| a.sira)).max().unwrap_or(0);
        let sinif = h.anim_sinif;
        let i = h.secim.unwrap();
        let sl = h.slayt_mut();
        f(&mut sl.nesneler[i].animler, sinif, en_buyuk + 1);
        sl.sirala();
    });
    yenile(ui);
}

fn anim_sec(ui: &Uygulama, sinif: AnimSinif, efekt: Option<Efekt>) {
    hal(|h| h.anim_sinif = sinif);
    match efekt {
        None => secimi_goster(ui),
        Some(e) => anim_degistir(ui, |v, s, yeni_sira| match v.iter_mut().find(|a| a.sinif == s) {
            Some(a) => {
                a.efekt = e;
                if e == Efekt::Don && a.sure < 1000 {
                    a.sure = 1000;
                }
            }
            None => v.push(Anim::yeni(s, e, yeni_sira)),
        }),
    }
}

fn anim_ayarla(ui: &Uygulama, f: impl FnOnce(&mut Anim)) {
    let sinif = hal(|h| h.anim_sinif);
    if !hal(|h| h.secili().is_some_and(|n| n.animler.iter().any(|a| a.sinif == sinif))) {
        crate::bildir(ui, tr("Önce bir animasyon seçin."));
        return;
    }
    anim_degistir(ui, |v, s, _| {
        if let Some(a) = v.iter_mut().find(|a| a.sinif == s) {
            f(a);
        }
    });
}

/// Etkin animasyonu bir öncekiyle/sonrakiyle yer değiştirir.
fn anim_tasi(ui: &Uygulama, once: bool) {
    let oldu = hal(|h| {
        let i = h.secim?;
        let sinif = h.anim_sinif;
        let liste = h.slayt().animler();
        let k = liste.iter().position(|(n, _, a)| *n == i && a.sinif == sinif)?;
        let j = if once { k.checked_sub(1)? } else { (k + 1 < liste.len()).then_some(k + 1)? };
        h.degisecek();
        let (a, b) = (liste[k], liste[j]);
        let sl = h.slayt_mut();
        let (sa, sb) = (a.2.sira, b.2.sira);
        sl.nesneler[a.0].animler[a.1].sira = sb;
        sl.nesneler[b.0].animler[b.1].sira = sa;
        sl.sirala();
        Some(())
    });
    if oldu.is_some() {
        yenile(ui);
    }
}

pub fn resim_ekle_yoldan(ui: &Uygulama, yol: &Path) {
    let r = std::fs::read(yol).ok().and_then(Resim::yeni);
    let Some(r) = r else {
        crate::bildir(ui, trf("{} resim olarak açılamadı (PNG, JPEG, GIF, BMP).", &[&crate::dosya::ad(yol)]));
        return;
    };
    let (pw, ph) = r.olcu().unwrap_or((400, 300));
    let n = hal(|h| {
        let (w, hh) = (h.sunum.en as f64, h.sunum.boy as f64);
        let k = (w * 0.6 / pw as f64).min(hh * 0.6 / ph as f64).min(9_525.0 * 2.0);
        let (rw, rh) = (pw as f64 * k, ph as f64 * k);
        Nesne::yeni(Tur::Resim(r, [0.0; 4]), ((w - rw) / 2.0) as i64, ((hh - rh) / 2.0) as i64, rw as i64, rh as i64)
    });
    ekle(ui, n, false);
}

pub fn arka_resmi_yoldan(ui: &Uygulama, yol: &Path) {
    let Some(r) = std::fs::read(yol).ok().and_then(Resim::yeni) else {
        crate::bildir(ui, trf("{} resim olarak açılamadı (PNG, JPEG, GIF, BMP).", &[&crate::dosya::ad(yol)]));
        return;
    };
    hal(|h| {
        h.degisecek();
        h.slayt_mut().arka = Arka::Resim(r);
    });
    yenile(ui);
}

// ---------------------------------------------------------------- slaytlar

fn slayt_sec(ui: &Uygulama, i: usize) {
    if hal(|h| h.duzen.is_some()) {
        duzen_bitir(ui, true);
    }
    hal(|h| {
        h.etkin = i.min(h.sunum.slaytlar.len().saturating_sub(1));
        h.secimi_birak();
        h.hucre = None;
        h.not_kayitli = false;
    });
    ciz(ui);
    durumu_goster(ui);
}

fn yeni_slayt(ui: &Uygulama, tur: usize) {
    if asil_kipte(ui) {
        return;
    }
    if hal(|h| h.duzen.is_some()) {
        duzen_bitir(ui, true);
    }
    hal(|h| {
        let y = [Yerlesim::BaslikSlayti, Yerlesim::BaslikVeIcerik, Yerlesim::YalnizBaslik, Yerlesim::IkiIcerik, Yerlesim::Bos][tur.min(4)];
        let mut s = h.sunum.yeni_slayt(y, &TEMALAR[h.tema]);
        // Arka plan etkin slayttan; yer tutucuların biçimi asıl slayttan (yoksa etkin slayttan).
        if !h.sunum.slaytlar.is_empty() {
            let simdiki = h.slayt().clone();
            s.arka = simdiki.arka.clone();
            let asil = &h.sunum.asil;
            let bicim_bul = |sl: &Slayt, yer: &[YerTutucu]| sl.nesneler.iter().find(|n| n.yer.is_some_and(|y| yer.contains(&y))).and_then(|n| n.yazi.as_ref()).map(|y| y.paragraflar[0].bicim().clone());
            let baslik = bicim_bul(asil, &[YerTutucu::Baslik]).or_else(|| bicim_bul(&simdiki, &[YerTutucu::Baslik]));
            let govde = bicim_bul(asil, &[YerTutucu::Icerik]).or_else(|| bicim_bul(&simdiki, &[YerTutucu::Icerik, YerTutucu::AltBaslik]));
            let asil_mi = asil.nesneler.iter().any(|n| n.yer.is_some());
            for n in &mut s.nesneler {
                let kaynak = if n.yer == Some(YerTutucu::Baslik) { baslik.as_ref() } else { govde.as_ref() };
                // Asıl slayttaki yer ve boy, yerleşimi aynı olan kutulara.
                let ayni_yer = match n.yer {
                    Some(YerTutucu::Baslik) => y != Yerlesim::BaslikSlayti,
                    Some(YerTutucu::Icerik) => y == Yerlesim::BaslikVeIcerik,
                    _ => false,
                };
                if ayni_yer {
                    if let Some(a) = asil.nesneler.iter().find(|m| m.yer == n.yer) {
                        (n.x, n.y, n.en, n.boy) = (a.x, a.y, a.en, a.boy);
                    }
                }
                if let (Some(k), Some(yz)) = (kaynak, n.yazi.as_mut()) {
                    bicimlere(yz, |b| {
                        b.renk = k.renk;
                        b.yazi_tipi = k.yazi_tipi.clone();
                        if asil_mi {
                            b.kalin = k.kalin;
                            b.italik = k.italik;
                            if ayni_yer {
                                b.punto = k.punto;
                            }
                        }
                    });
                }
            }
        }
        h.degisecek();
        let i = (h.etkin + 1).min(h.sunum.slaytlar.len());
        h.sunum.slaytlar.insert(i, s);
        h.kucukler.insert(i, None);
        h.etkin = i;
        h.secim = None;
    });
    ciz(ui);
    kucukleri_goster(ui);
    durumu_goster(ui);
}

fn slayt_islem(ui: &Uygulama, ne: &str) {
    if asil_kipte(ui) {
        return;
    }
    if hal(|h| h.duzen.is_some()) {
        duzen_bitir(ui, true);
    }
    let oldu = hal(|h| {
        let e = h.etkin;
        match ne {
            "cogalt" => {
                h.degisecek();
                let s = h.slayt().clone();
                h.sunum.slaytlar.insert(e + 1, s);
                h.kucukler.insert(e + 1, None);
                h.etkin = e + 1;
            }
            "sil" => {
                if h.sunum.slaytlar.len() <= 1 {
                    return false;
                }
                h.degisecek();
                h.sunum.slaytlar.remove(e);
                if e < h.kucukler.len() {
                    h.kucukler.remove(e);
                }
                h.etkin = e.min(h.sunum.slaytlar.len() - 1);
            }
            "gizle" => {
                h.degisecek();
                let s = h.slayt_mut();
                s.gizli = !s.gizli;
            }
            _ => return false,
        }
        h.secim = None;
        true
    });
    if oldu {
        ciz(ui);
        kucukleri_goster(ui);
        durumu_goster(ui);
    }
}

fn slayt_tasi(ui: &Uygulama, i: usize, j: usize) {
    if asil_kipte(ui) {
        return;
    }
    let oldu = hal(|h| {
        let n = h.sunum.slaytlar.len();
        if i >= n || j >= n || i == j {
            return false;
        }
        h.degisecek();
        let s = h.sunum.slaytlar.remove(i);
        h.sunum.slaytlar.insert(j, s);
        h.kucukler.resize(n, None);
        let k = h.kucukler.remove(i);
        h.kucukler.insert(j, k);
        h.etkin = j;
        true
    });
    if oldu {
        ciz(ui);
        kucukleri_goster(ui);
        durumu_goster(ui);
    }
}

fn tema_uygula(ui: &Uygulama, t: usize) {
    if hal(|h| h.duzen.is_some()) {
        duzen_bitir(ui, true);
    }
    let Some(tema) = TEMALAR.get(t).copied() else { return };
    hal(|h| {
        h.degisecek();
        h.tema = t;
        for s in h.sunum.slaytlar.iter_mut().chain(std::iter::once(&mut h.sunum.asil)) {
            s.arka = Arka::Renk(tema.arka);
            for n in &mut s.nesneler {
                let dolgusuz = n.dolgu.is_none() && !matches!(n.tur, Tur::Resim(..) | Tur::Tablo(_));
                let r = match n.yer {
                    Some(YerTutucu::Baslik) => tema.baslik,
                    Some(_) => tema.yazi,
                    None if dolgusuz => tema.yazi,
                    None => continue,
                };
                if let Some(y) = n.yazi.as_mut() {
                    bicimlere(y, |b| {
                        b.renk = r;
                        b.yazi_tipi = tema.yazi_tipi.map(Into::into);
                    });
                }
                if matches!(n.tur, Tur::Cizgi) {
                    n.cizgi = n.cizgi.map(|(_, w)| (tema.yazi, w));
                }
                if let Tur::Grafik(gr) = &mut n.tur {
                    Rc::make_mut(gr).yazi_rengi = if parlaklik(tema.arka) < 0.5 { tema.yazi } else { 0x404040 };
                }
                if let Tur::Denklem(d) = &mut n.tur {
                    Rc::make_mut(d).renk = tema.yazi;
                }
            }
        }
    });
    hepsini_yenile(ui);
}

fn arka_tumune(ui: &Uygulama) {
    hal(|h| {
        h.degisecek();
        let a = h.slayt().arka.clone();
        for s in &mut h.sunum.slaytlar {
            s.arka = a.clone();
        }
    });
    hepsini_yenile(ui);
}

/// Slayt boyutunu değiştirir; içerik orantılı küçülüp ortalanır.
fn oran(ui: &Uygulama, (nw, nh): (i64, i64)) {
    if hal(|h| h.sunum.en == nw && h.sunum.boy == nh) || asil_kipte(ui) {
        return;
    }
    hal(|h| {
        h.degisecek();
        let (ow, oh) = (h.sunum.en as f64, h.sunum.boy as f64);
        let k = (nw as f64 / ow).min(nh as f64 / oh);
        let (ox, oy) = ((nw as f64 - ow * k) / 2.0, (nh as f64 - oh * k) / 2.0);
        for s in h.sunum.slaytlar.iter_mut().chain(std::iter::once(&mut h.sunum.asil)) {
            for n in &mut s.nesneler {
                n.x = (n.x as f64 * k + ox).round() as i64;
                n.y = (n.y as f64 * k + oy).round() as i64;
                n.en = (n.en as f64 * k).round() as i64;
                n.boy = (n.boy as f64 * k).round() as i64;
                if let Some(y) = n.yazi.as_mut() {
                    bicimlere(y, |b| b.punto = ((b.punto as f64 * k).round() as u32).max(600));
                }
                if let Tur::Tablo(t) = &mut n.tur {
                    for (_, satir) in &mut Rc::make_mut(t).satirlar {
                        for hc in satir {
                            bicimlere(&mut hc.yazi, |b| b.punto = ((b.punto as f64 * k).round() as u32).max(600));
                        }
                    }
                }
                tablo_esitle(n);
            }
        }
        h.sunum.en = nw;
        h.sunum.boy = nh;
    });
    hepsini_yenile(ui);
}

// ---------------------------------------------------------------- pano ve düzen

fn kopyala(ui: &Uygulama, kes: bool) {
    let oldu = hal(|h| {
        let sec = h.secililer();
        if sec.is_empty() {
            return false;
        }
        h.pano = sec.iter().map(|&i| h.slayt().nesneler[i].clone()).collect();
        if kes {
            h.degisecek();
            for &i in sec.iter().rev() {
                h.slayt_mut().nesneler.remove(i);
            }
            h.secimi_birak();
        }
        true
    });
    if oldu && kes {
        yenile(ui);
    }
}

fn yapistir(ui: &Uygulama) {
    if hal(|h| h.duzen.is_some()) {
        return;
    }
    let oldu = hal(|h| {
        if h.pano.is_empty() {
            return false;
        }
        h.degisecek();
        let kaydir = h.sunum.en / 50;
        let mut yeni = h.pano.clone();
        for n in &mut yeni {
            // Aynı yerde varsa biraz kaydır.
            while h.slayt().nesneler.iter().any(|m| m.x == n.x && m.y == n.y && m.en == n.en) {
                n.x += kaydir;
                n.y += kaydir;
            }
        }
        let bas = h.slayt().nesneler.len();
        h.slayt_mut().nesneler.extend(yeni);
        let son = h.slayt().nesneler.len();
        h.ekler = (bas..son).collect();
        h.secim = Some(son - 1);
        true
    });
    if oldu {
        yenile(ui);
    }
}

fn sil(ui: &Uygulama) {
    let oldu = hal(|h| {
        let sec = h.secililer();
        if sec.is_empty() {
            return false;
        }
        h.degisecek();
        for &i in sec.iter().rev() {
            h.slayt_mut().nesneler.remove(i);
        }
        h.secimi_birak();
        true
    });
    if oldu {
        yenile(ui);
    }
}

fn cogalt(ui: &Uygulama) {
    let oldu = hal(|h| {
        let Some(mut n) = h.secili().cloned() else { return false };
        h.degisecek();
        let k = h.sunum.en / 50;
        n.x += k;
        n.y += k;
        n.yer = None;
        h.slayt_mut().nesneler.push(n);
        h.secim = Some(h.slayt().nesneler.len() - 1);
        h.ekler.clear();
        true
    });
    if oldu {
        yenile(ui);
    }
}

fn katman(ui: &Uygulama, one: bool) {
    let oldu = hal(|h| {
        let Some(i) = h.secim else { return false };
        h.degisecek();
        h.ekler.clear();
        let s = h.slayt_mut();
        let n = s.nesneler.remove(i);
        if one {
            s.nesneler.push(n);
        } else {
            s.nesneler.insert(0, n);
        }
        h.secim = Some(if one { h.slayt().nesneler.len() - 1 } else { 0 });
        true
    });
    if oldu {
        yenile(ui);
    }
}

fn geri_al(ui: &Uygulama, ileri: bool) {
    if hal(|h| h.duzen.is_some()) {
        duzen_bitir(ui, true);
    }
    let oldu = hal(|h| {
        let a = if ileri { h.ileri.pop() } else { h.geri.pop() };
        let Some(a) = a else { return false };
        let simdi = h.anlik();
        if ileri {
            h.geri.push(simdi);
        } else {
            h.ileri.push(simdi);
        }
        h.sunum = a.sunum;
        h.etkin = a.etkin;
        h.secim = a.secim;
        h.ekler.clear();
        h.degisik = true;
        true
    });
    if oldu {
        hepsini_yenile(ui);
    }
}

fn kaydir(ui: &Uygulama, dx: i64, dy: i64) {
    let oldu = hal(|h| {
        let sec = h.secililer();
        if sec.is_empty() {
            return false;
        }
        h.degisecek();
        for i in sec {
            let n = &mut h.slayt_mut().nesneler[i];
            n.x += dx;
            n.y += dy;
        }
        true
    });
    if oldu {
        yenile(ui);
    }
}

// ---------------------------------------------------------------- gruplama

fn gruplandir(ui: &Uygulama) {
    if hal(|h| h.duzen.is_some()) {
        duzen_bitir(ui, true);
    }
    let oldu = hal(|h| {
        let v = h.secililer();
        if v.len() < 2 {
            return false;
        }
        h.degisecek();
        let s = h.slayt_mut();
        let mut cocuklar: Vec<Nesne> = v.iter().rev().map(|&i| s.nesneler.remove(i)).collect();
        cocuklar.reverse();
        // Animasyon ve bağlantı grubun olur.
        let animler = cocuklar.iter().find(|n| !n.animler.is_empty()).map(|n| n.animler.clone()).unwrap_or_default();
        let kopru = cocuklar.iter().find_map(|n| n.kopru.clone());
        for c in &mut cocuklar {
            c.animler.clear();
            c.kopru = None;
            c.yer = None;
        }
        let (gr, (x, y, w, hh)) = Grup::kur(cocuklar);
        let mut n = Nesne::yeni(Tur::Grup(Rc::new(gr)), x, y, w, hh);
        n.animler = animler;
        n.kopru = kopru;
        let yer = v[v.len() - 1] + 1 - v.len();
        s.nesneler.insert(yer, n);
        h.secim = Some(yer);
        h.ekler.clear();
        true
    });
    if oldu {
        yenile(ui);
    } else {
        crate::bildir(ui, tr("Gruplamak için en az iki nesne seçin: Shift ile dokunun ya da boş yerden çerçeve çizin."));
    }
}

fn grubu_coz(ui: &Uygulama) {
    let oldu = hal(|h| {
        let i = h.secim?;
        let n = h.slayt().nesneler.get(i)?.clone();
        if !matches!(n.tur, Tur::Grup(_)) {
            return None;
        }
        h.degisecek();
        let mut cocuklar = n.grup_cocuklari();
        if let Some(ilk) = cocuklar.first_mut() {
            ilk.animler = n.animler.clone();
        }
        for c in &mut cocuklar {
            if c.kopru.is_none() {
                c.kopru = n.kopru.clone();
            }
        }
        let k = cocuklar.len();
        let s = h.slayt_mut();
        s.nesneler.splice(i..=i, cocuklar);
        h.ekler = (i..i + k).collect();
        h.secim = Some(i + k - 1);
        Some(())
    });
    if oldu.is_some() {
        yenile(ui);
    } else {
        crate::bildir(ui, tr("Önce bir grup seçin."));
    }
}

// ---------------------------------------------------------------- köprü

fn kp_ac(ui: &Uygulama) {
    if hal(|h| h.duzen.is_some()) {
        duzen_bitir(ui, true);
    }
    let Some(k) = hal(|h| h.secili().map(|n| n.ilk_kopru().cloned())) else {
        crate::bildir(ui, tr("Önce bağlantı verilecek nesneyi seçin."));
        return;
    };
    let a = g(ui);
    let (tur, adres, slayt) = match &k {
        None => (0, String::new(), 1),
        Some(Kopru::Adres(s)) => (0, s.to_string(), 1),
        Some(Kopru::Slayt(i)) => (1, String::new(), *i as i32 + 1),
        Some(Kopru::Ilk) => (2, String::new(), 1),
        Some(Kopru::Onceki) => (3, String::new(), 1),
        Some(Kopru::Sonraki) => (4, String::new(), 1),
        Some(Kopru::Son) => (5, String::new(), 1),
    };
    a.set_kp_tur(tur);
    a.set_kp_adres(adres.into());
    a.set_kp_slayt(slayt);
    a.set_kp_var(k.is_some());
    a.set_kp_acik(true);
}

/// 0 iptal, 1 tamam, 2 bağlantıyı kaldır.
fn kp_bitir(ui: &Uygulama, ne: i32) {
    let a = g(ui);
    a.set_kp_acik(false);
    if ne == 0 {
        return;
    }
    let k = if ne == 2 {
        None
    } else {
        let n = hal(|h| h.sunum.slaytlar.len());
        match a.get_kp_tur() {
            0 => {
                let mut adres = a.get_kp_adres().trim().to_string();
                if adres.is_empty() {
                    crate::bildir(ui, tr("Bağlantı adresi boş."));
                    return;
                }
                if !adres.contains(':') {
                    adres = if adres.contains('@') { format!("mailto:{adres}") } else { format!("https://{adres}") };
                }
                Some(Kopru::Adres(adres.into()))
            }
            1 => Some(Kopru::Slayt((a.get_kp_slayt().max(1) as usize - 1).min(n.saturating_sub(1)))),
            2 => Some(Kopru::Ilk),
            3 => Some(Kopru::Onceki),
            4 => Some(Kopru::Sonraki),
            _ => Some(Kopru::Son),
        }
    };
    nesneye_uygula(ui, |n| {
        n.kopru = k.clone();
        if k.is_none() {
            if let Some(y) = n.yazi.as_mut() {
                bicimlere(y, |b| b.kopru = None);
            }
        }
    });
}

/// Sunumda bağlantıyı izler: adres tarayıcıda açılır, slayt bağlantısı o slayta gider.
fn kopru_git(ui: &Uygulama, k: Kopru) {
    if let Kopru::Adres(a) = &k {
        let izinli = ["http://", "https://", "mailto:", "ftp://"].iter().any(|o| a.to_lowercase().starts_with(o));
        if !izinli {
            crate::bildir(ui, trf("Bu bağlantı güvenlik için açılmadı: {}", &[&a]));
            return;
        }
        if let Err(e) = std::process::Command::new("xdg-open").arg(&**a).spawn() {
            crate::bildir(ui, trf("Bağlantı açılamadı: {}", &[&e]));
        }
        return;
    }
    sun_durdur(ui);
    let gitti = hal(|h| {
        let n = h.sunum.slaytlar.len();
        let s = h.sun.as_mut()?;
        let t = k.hedef(s.i, n)?;
        s.i = t;
        s.adim = 0;
        s.bitti = false;
        Some(())
    });
    if gitti.is_some() {
        sun_ciz(ui);
        slayt_hazir(ui);
    }
}

// ---------------------------------------------------------------- üst/alt bilgi

fn ab_ac(ui: &Uygulama) {
    let ab = hal(|h| h.sunum.altbilgi.clone());
    let a = g(ui);
    a.set_ab_tarih(ab.tarih);
    a.set_ab_sabit(!ab.tarih_metni.is_empty());
    a.set_ab_tarih_metni(if ab.tarih_metni.is_empty() { ciz::bugun() } else { ab.tarih_metni.clone() }.into());
    a.set_ab_altbilgi(ab.altbilgi);
    a.set_ab_metin(ab.metin.into());
    a.set_ab_numara(ab.numara);
    a.set_ab_baslik(ab.baslikta_gizle);
    a.set_ab_acik(true);
}

fn ab_bitir(ui: &Uygulama, kabul: bool) {
    let a = g(ui);
    a.set_ab_acik(false);
    if !kabul {
        return;
    }
    let yeni = AltBilgi {
        tarih: a.get_ab_tarih(),
        tarih_metni: if a.get_ab_sabit() { a.get_ab_tarih_metni().trim().to_string() } else { String::new() },
        altbilgi: a.get_ab_altbilgi(),
        metin: a.get_ab_metin().to_string(),
        numara: a.get_ab_numara(),
        baslikta_gizle: a.get_ab_baslik(),
    };
    let degisti = hal(|h| {
        if h.sunum.altbilgi == yeni {
            return false;
        }
        h.degisecek();
        h.sunum.altbilgi = yeni;
        true
    });
    if degisti {
        hepsini_yenile(ui);
    }
}

// ---------------------------------------------------------------- denklem

/// Denklemin kutusunu doğal ölçüsüne getirir (merkezi yerinde kalır).
fn denklem_boyutla(n: &mut Nesne) {
    let Tur::Denklem(d) = &n.tur else { return };
    let (w, hh) = ciz::denklem_olcusu(d);
    n.x += (n.en - w) / 2;
    n.y += (n.boy - hh) / 2;
    n.en = w;
    n.boy = hh;
}

fn dk_ac(ui: &Uygulama, i: Option<usize>) {
    if hal(|h| h.duzen.is_some()) {
        duzen_bitir(ui, true);
    }
    let metin = hal(|h| {
        h.dk_nesne = i;
        i.and_then(|i| h.slayt().nesneler.get(i)).and_then(|n| if let Tur::Denklem(d) = &n.tur { Some(d.metin.clone()) } else { None })
    });
    let a = g(ui);
    a.set_dk_hazir(ModelRc::new(VecModel::from(crate::denklem::HAZIR.iter().map(|(ad, m)| SharedString::from(format!("{}:  {m}", tr(ad)))).collect::<Vec<_>>())));
    a.set_dk_metin(metin.unwrap_or_default().into());
    dk_onizle(ui);
    a.set_dk_acik(true);
}

fn dk_onizle(ui: &Uygulama) {
    let a = g(ui);
    let o = olcek(ui);
    let t = ciz::denklem_tuvali(&a.get_dk_metin(), 34.0 * o as f64, 0x111827);
    a.set_dk_onizleme(t.t.slint());
}

fn dk_bitir(ui: &Uygulama, kabul: bool) {
    let a = g(ui);
    a.set_dk_acik(false);
    let metin = a.get_dk_metin().trim().to_string();
    let i = hal(|h| h.dk_nesne.take());
    if !kabul || metin.is_empty() {
        return;
    }
    match i {
        Some(i) => {
            let eski = hal(|h| h.slayt().nesneler.get(i).and_then(|n| if let Tur::Denklem(d) = &n.tur { Some(d.metin.clone()) } else { None }));
            if eski.is_none_or(|e| e == metin) {
                return;
            }
            hal(|h| {
                h.secim = Some(i);
                h.ekler.clear();
            });
            nesneye_uygula(ui, |n| {
                if let Tur::Denklem(d) = &mut n.tur {
                    Rc::make_mut(d).metin = metin.clone();
                    denklem_boyutla(n);
                }
            });
        }
        None => {
            let n = hal(|h| {
                let renk = h.yazi_rengi();
                let d = Denklem { metin, punto: 2800, renk };
                let (w, hh) = ciz::denklem_olcusu(&d);
                Nesne::yeni(Tur::Denklem(Rc::new(d)), (h.sunum.en - w) / 2, (h.sunum.boy - hh) / 2, w, hh)
            });
            ekle(ui, n, false);
        }
    }
}

// ---------------------------------------------------------------- ses ve video

pub fn medya_ekle_yoldan(ui: &Uygulama, yol: &Path) {
    let uzanti = yol.extension().and_then(|e| e.to_str()).map(str::to_lowercase).unwrap_or_default();
    let Some(video) = Medya::tur_bul(&uzanti) else {
        crate::bildir(ui, trf("{} ses ya da video olarak tanınmadı (MP4, WebM, MOV, MP3, OGG, WAV…).", &[&crate::dosya::ad(yol)]));
        return;
    };
    let bayt = match std::fs::read(yol) {
        Ok(b) => b,
        Err(e) => {
            crate::bildir(ui, trf("{} açılamadı: {}", &[&crate::dosya::ad(yol), &e]));
            return;
        }
    };
    // Poster: videonun bir karesi (sunuda oynamadan önce görünür).
    let kare = if video { oynatici::ilk_kare(yol) } else { None };
    let olcu = kare.as_ref().map(|k| (k.en, k.boy));
    let poster = kare.and_then(|k| {
        let r = image::RgbaImage::from_raw(k.en, k.boy, k.veri)?;
        let mut png = Vec::new();
        image::DynamicImage::ImageRgba8(r).write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png).ok()?;
        Resim::yeni(png)
    });
    let m = Medya { bayt: bayt.into(), uzanti, video, poster, oto: false, dongu: false };
    let n = hal(|h| {
        let (w, hh) = (h.sunum.en as f64, h.sunum.boy as f64);
        let (rw, rh) = if video {
            let (pw, ph) = olcu.unwrap_or((16, 9));
            let k = (w * 0.6 / pw as f64).min(hh * 0.6 / ph as f64);
            (pw as f64 * k, ph as f64 * k)
        } else {
            (w / 10.0, w / 10.0)
        };
        Nesne::yeni(Tur::Medya(Rc::new(m)), ((w - rw) / 2.0) as i64, ((hh - rh) / 2.0) as i64, rw as i64, rh as i64)
    });
    ekle(ui, n, false);
    g(ui).set_sekme(9);
    secimi_goster(ui);
    if video && olcu.is_none() {
        crate::bildir(ui, tr("Videonun karesi alınamadı; sunarken oynatmak için GStreamer eklentileri (gstreamer1.0-libav) gerekebilir."));
    }
}

fn medya_ayarla(ui: &Uygulama, f: impl Fn(&mut Medya)) {
    nesneye_uygula(ui, |n| {
        if let Tur::Medya(m) = &mut n.tur {
            f(Rc::make_mut(m));
        }
    });
}

/// Sunumda dokunulan, bağlantısı olan ya da ses/video olan görünür nesne.
fn sun_dokunulan(h: &Hal, x: f32, y: f32) -> Option<(usize, Nesne)> {
    let s = h.sun.as_ref()?;
    let sl = h.sunum.slaytlar.get(s.i)?;
    let k = s.alan.2 as f64 / h.sunum.en.max(1) as f64;
    let (ex, ey) = ((x - s.alan.0) as f64 / k, (y - s.alan.1) as f64 / k);
    let gor = sl.gorunurluk(s.adim);
    sl.nesneler.iter().enumerate().rev().find(|(i, n)| gor.get(*i).copied().unwrap_or(true) && icinde(n, ex, ey, 0.0) && (n.ilk_kopru().is_some() || matches!(n.tur, Tur::Medya(_)))).map(|(i, n)| (i, n.clone()))
}

/// Ses/videoyu başlatır ya da duraklatır.
fn sun_medya(ui: &Uygulama, i: usize) {
    let r = hal(|h| {
        let (en, boy) = (h.sunum.en.max(1) as f32, h.sunum.boy.max(1) as f32);
        let s = h.sun.as_mut()?;
        if let Some((_, o)) = s.oynaticilar.iter_mut().find(|(k, _)| *k == i) {
            if o.oynuyor() {
                o.duraklat();
            } else {
                o.oynat();
            }
            return Some(Ok(()));
        }
        let n = h.sunum.slaytlar.get(s.i)?.nesneler.get(i)?;
        let Tur::Medya(m) = &n.tur else { return None };
        match oynatici::Oynatici::yeni(m) {
            Ok(mut o) => {
                o.oynat();
                s.oynaticilar.push((i, o));
                s.medya_model.push(SnMedya { resim: slint::Image::default(), gorunur: false, x: n.x as f32 / en, y: n.y as f32 / boy, w: n.en as f32 / en, h: n.boy as f32 / boy });
                Some(Ok(()))
            }
            Err(e) => Some(Err(e)),
        }
    });
    match r {
        Some(Ok(())) => {
            let zayif = ui.as_weak();
            MEDYA_ZAMAN.with(|z| {
                if !z.running() {
                    z.start(slint::TimerMode::Repeated, std::time::Duration::from_millis(30), move || {
                        if let Some(ui) = zayif.upgrade() {
                            medya_kare(&ui);
                        }
                    });
                }
            });
        }
        Some(Err(e)) => crate::bildir(ui, trf("Oynatılamadı: {}", &[&e])),
        None => {}
    }
}

/// Oynayanların son karelerini ekrana koyar.
fn medya_kare(ui: &Uygulama) {
    let (devam, hatalar) = hal(|h| {
        let Some(s) = h.sun.as_mut() else { return (false, Vec::new()) };
        let mut hatalar = Vec::new();
        for (k, (_, o)) in s.oynaticilar.iter_mut().enumerate() {
            if let Some(e) = o.yokla() {
                hatalar.push(e);
            }
            if let Some(kare) = o.kare_al() {
                let buf = slint::SharedPixelBuffer::<slint::Rgba8Pixel>::clone_from_slice(&kare.veri, kare.en, kare.boy);
                if let Some(mut satir) = s.medya_model.row_data(k) {
                    satir.resim = slint::Image::from_rgba8(buf);
                    satir.gorunur = true;
                    s.medya_model.set_row_data(k, satir);
                }
            }
        }
        (!s.oynaticilar.is_empty(), hatalar)
    });
    if !devam {
        MEDYA_ZAMAN.with(|z| z.stop());
    }
    if let Some(e) = hatalar.first() {
        crate::bildir(ui, trf("Oynatma hatası: {}", &[&e]));
    }
}

/// Slayt değiştiyse oynayanlar durur.
fn medya_slayt_degisti(h: &mut Hal) {
    let Some(s) = h.sun.as_mut() else { return };
    if s.medya_slayt != Some(s.i) {
        s.oynaticilar.clear();
        s.medya_model.set_vec(Vec::new());
        s.medya_slayt = Some(s.i);
    }
}

/// Slayt açılınca kendiliğinden başlayan ses/videolar.
fn medya_oto(ui: &Uygulama) {
    let baslat: Vec<usize> = hal(|h| {
        let Some(s) = h.sun.as_ref() else { return Vec::new() };
        let Some(sl) = h.sunum.slaytlar.get(s.i) else { return Vec::new() };
        let gor = sl.gorunurluk(s.adim);
        sl.nesneler.iter().enumerate().filter(|(i, n)| matches!(&n.tur, Tur::Medya(m) if m.oto) && gor.get(*i).copied().unwrap_or(true) && !s.oynaticilar.iter().any(|(k, _)| k == i)).map(|(i, _)| i).collect()
    });
    for i in baslat {
        sun_medya(ui, i);
    }
}

// ---------------------------------------------------------------- asıl slayt

fn asil_ac_kapa(ui: &Uygulama) {
    if hal(|h| h.asil_kip.is_some()) {
        asil_kapat(ui);
        return;
    }
    if hal(|h| h.duzen.is_some()) {
        duzen_bitir(ui, true);
    }
    hal(|h| {
        let once = h.anlik();
        let mut asil = h.sunum.asil.clone();
        for n in &mut asil.nesneler {
            if let (Some(yer), Some(y)) = (n.yer, n.yazi.as_mut()) {
                let ornek = if yer == YerTutucu::Baslik { tr("Asıl başlık stilini düzenlemek için dokunun") } else { tr("Asıl metin stilini düzenleyin") };
                y.paragraflar.truncate(1);
                let p = &mut y.paragraflar[0];
                let b = p.bicim().clone();
                p.dilimler = vec![Dilim { metin: ornek.into(), bicim: b }];
            }
        }
        let kip = AsilKip { slaytlar: std::mem::take(&mut h.sunum.slaytlar), etkin: h.etkin, eski: std::mem::take(&mut h.sunum.asil), geri: std::mem::take(&mut h.geri), ileri: std::mem::take(&mut h.ileri), once };
        h.sunum.slaytlar = vec![asil];
        h.etkin = 0;
        h.secimi_birak();
        h.hucre = None;
        h.asil_kip = Some(kip);
    });
    g(ui).set_asil_kip(true);
    hepsini_yenile(ui);
    crate::bildir(ui, tr("Asıl slayt: arka plan, süsler ve başlık/metin biçimi bütün slaytlara uygulanır."));
}

/// Asıl slayt düzenlemesini bitirir; değişiklikler slaytlara yayılır. Açık değilse false.
fn asil_kapat(ui: &Uygulama) -> bool {
    if hal(|h| h.asil_kip.is_none()) {
        return false;
    }
    if hal(|h| h.duzen.is_some()) {
        duzen_bitir(ui, true);
    }
    hal(|h| {
        let Some(kip) = h.asil_kip.take() else { return };
        let mut yeni = h.sunum.slaytlar.pop().unwrap_or_default();
        for n in &mut yeni.nesneler {
            if n.yer.is_some() {
                if let Some(y) = n.yazi.as_mut() {
                    y.paragraflar.truncate(1);
                    let p = &mut y.paragraflar[0];
                    if let Some(d) = p.dilimler.first() {
                        p.bos_bicim = d.bicim.clone();
                    }
                    p.dilimler.clear();
                }
            }
        }
        let eski = kip.eski;
        let mut slaytlar = kip.slaytlar;
        h.geri = kip.geri;
        h.ileri = kip.ileri;
        if yeni != eski {
            asil_yay(&eski, &yeni, &mut slaytlar);
            h.sunum.slaytlar = slaytlar;
            h.sunum.asil = yeni;
            h.kaydet_geri(kip.once);
        } else {
            h.sunum.slaytlar = slaytlar;
            h.sunum.asil = eski;
        }
        h.etkin = kip.etkin.min(h.sunum.slaytlar.len().saturating_sub(1));
        h.secimi_birak();
    });
    g(ui).set_asil_kip(false);
    hepsini_yenile(ui);
    true
}

/// Asıl slayttaki değişiklikleri slaytlara uygular: eski asıl arka planını taşıyan
/// slaytlar yenisini alır; yer tutucularda değişen biçim alanları (eski değerde
/// kalmışsa) ve eski yerinde duran kutunun yeri güncellenir.
fn asil_yay(eski: &Slayt, yeni: &Slayt, slaytlar: &mut [Slayt]) {
    for sl in slaytlar.iter_mut() {
        if sl.arka == eski.arka {
            sl.arka = yeni.arka.clone();
        }
        for yer in [YerTutucu::Baslik, YerTutucu::Icerik] {
            let bul = |s: &Slayt| s.nesneler.iter().find(|n| n.yer == Some(yer)).cloned();
            let (Some(o), Some(y)) = (bul(eski), bul(yeni)) else { continue };
            let ilk = |n: &Nesne| n.yazi.as_ref().map(|y| (y.paragraflar[0].bicim().clone(), y.paragraflar[0].hiza));
            let (Some((ob, oh)), Some((yb, yh))) = (ilk(&o), ilk(&y)) else { continue };
            let hedefler: Vec<YerTutucu> = if yer == YerTutucu::Icerik { vec![YerTutucu::Icerik, YerTutucu::AltBaslik] } else { vec![yer] };
            for n in sl.nesneler.iter_mut().filter(|n| n.yer.is_some_and(|k| hedefler.contains(&k))) {
                if n.yer == Some(yer) && (n.x, n.y, n.en, n.boy) == (o.x, o.y, o.en, o.boy) {
                    (n.x, n.y, n.en, n.boy) = (y.x, y.y, y.en, y.boy);
                }
                let Some(yz) = n.yazi.as_mut() else { continue };
                bicimlere(yz, |b| {
                    if ob.renk != yb.renk && b.renk == ob.renk {
                        b.renk = yb.renk;
                    }
                    if ob.yazi_tipi != yb.yazi_tipi && b.yazi_tipi == ob.yazi_tipi {
                        b.yazi_tipi = yb.yazi_tipi.clone();
                    }
                    if ob.punto != yb.punto && b.punto == ob.punto && n.yer == Some(yer) {
                        b.punto = yb.punto;
                    }
                    if ob.kalin != yb.kalin && b.kalin == ob.kalin {
                        b.kalin = yb.kalin;
                    }
                    if ob.italik != yb.italik && b.italik == ob.italik {
                        b.italik = yb.italik;
                    }
                });
                if oh != yh && n.yer == Some(yer) {
                    for p in &mut yz.paragraflar {
                        if p.hiza == oh {
                            p.hiza = yh;
                        }
                    }
                }
            }
        }
    }
}

fn asil_kipte(ui: &Uygulama) -> bool {
    let kipte = hal(|h| h.asil_kip.is_some());
    if kipte {
        crate::bildir(ui, tr("Asıl slayt düzenleniyor; önce “Asıl slaytı kapat”a dokunun."));
    }
    kipte
}

// ---------------------------------------------------------------- komutlar

fn komut(ui: &Uygulama, k: &str) {
    if let Some(n) = k.strip_prefix("boyut:").and_then(|v| v.parse::<u32>().ok()) {
        return boyut_degistir(ui, |_| n * 100);
    }
    if let Some(n) = k.strip_prefix("hiza:").and_then(|v| v.parse::<u8>().ok()) {
        let hz = [Hiza::Sol, Hiza::Orta, Hiza::Sag, Hiza::IkiYana][n.min(3) as usize];
        return yaziya_uygula(ui, |y| y.paragraflar.iter_mut().for_each(|p| p.hiza = hz));
    }
    if let Some(a) = k.strip_prefix("aralik:").and_then(|v| v.parse::<f64>().ok()) {
        return yaziya_uygula(ui, |y| y.paragraflar.iter_mut().for_each(|p| p.aralik = a.clamp(0.5, 5.0)));
    }
    if let Some(pt) = k.strip_prefix("once:").and_then(|v| v.parse::<f64>().ok()) {
        return yaziya_uygula(ui, |y| y.paragraflar.iter_mut().for_each(|p| p.once += (pt * EMU_PT) as i64));
    }
    if let Some(pt) = k.strip_prefix("sonra:").and_then(|v| v.parse::<f64>().ok()) {
        return yaziya_uygula(ui, |y| y.paragraflar.iter_mut().for_each(|p| p.sonra += (pt * EMU_PT) as i64));
    }
    if let Some(yon) = k.strip_prefix("hizala:") {
        // Tek nesne slayta, çoklu seçim birbirine (ortak çevreye) göre hizalanır.
        let kutu = hal(|h| {
            let sec = h.secililer();
            if sec.len() > 1 {
                let c: Vec<_> = sec.iter().map(|&i| h.slayt().nesneler[i].cevre()).collect();
                (c.iter().map(|k| k.0).fold(f64::MAX, f64::min), c.iter().map(|k| k.1).fold(f64::MAX, f64::min), c.iter().map(|k| k.2).fold(f64::MIN, f64::max), c.iter().map(|k| k.3).fold(f64::MIN, f64::max))
            } else {
                (0.0, 0.0, h.sunum.en as f64, h.sunum.boy as f64)
            }
        });
        let yon = yon.to_string();
        return nesneye_uygula(ui, move |n| {
            let c = n.cevre();
            let (dx, dy) = match yon.as_str() {
                "sol" => (kutu.0 - c.0, 0.0),
                "orta" => ((kutu.0 + kutu.2) / 2.0 - (c.0 + c.2) / 2.0, 0.0),
                "sag" => (kutu.2 - c.2, 0.0),
                "ust" => (0.0, kutu.1 - c.1),
                "dorta" => (0.0, (kutu.1 + kutu.3) / 2.0 - (c.1 + c.3) / 2.0),
                _ => (0.0, kutu.3 - c.3),
            };
            n.x += dx.round() as i64;
            n.y += dy.round() as i64;
        });
    }
    if let Some(p) = k.strip_prefix("sekil:") {
        return sekil_ekle(ui, p);
    }
    if let Some(n) = k.strip_prefix("yeni-slayt:").and_then(|v| v.parse::<usize>().ok()) {
        return yeni_slayt(ui, n);
    }
    if let Some(n) = k.strip_prefix("tema:").and_then(|v| v.parse::<usize>().ok()) {
        return tema_uygula(ui, n);
    }
    if let Some((a, b)) = k.strip_prefix("tablo:").and_then(|v| v.split_once(':')) {
        if let (Ok(a), Ok(b)) = (a.parse::<usize>(), b.parse::<usize>()) {
            return tablo_ekle(ui, a.clamp(1, 30), b.clamp(1, 20));
        }
    }
    if let Some(n) = k.strip_prefix("grafik:").and_then(|v| v.parse::<usize>().ok()) {
        return grafik_ekle(ui, n);
    }
    if let Some(n) = k.strip_prefix("grafik-tur:").and_then(|v| v.parse::<usize>().ok()) {
        let t = [GrafikTur::Sutun, GrafikTur::Cubuk, GrafikTur::Cizgi, GrafikTur::Pasta][n.min(3)];
        return grafik_degistir(ui, |gr| gr.tur = t);
    }
    if let Some(n) = k.strip_prefix("gecis:").and_then(|v| v.parse::<i32>().ok()) {
        let t = usize::try_from(n).ok().and_then(|i| GecisTur::HEPSI.get(i).copied());
        return gecis_ayarla(ui, |gc| *gc = t.map(|t| Gecis { tur: t, sure: gc.map_or(750, |x| x.sure) }));
    }
    if let Some(ms) = k.strip_prefix("gecis-sure:").and_then(|v| v.parse::<u32>().ok()) {
        return gecis_ayarla(ui, |gc| *gc = Some(Gecis { tur: gc.map_or(GecisTur::Solma, |x| x.tur), sure: ms }));
    }
    if let Some((a, b)) = k.strip_prefix("anim:").and_then(|v| v.split_once(':')) {
        if let (Ok(a), Ok(b)) = (a.parse::<usize>(), b.parse::<usize>()) {
            let s = AnimSinif::HEPSI[a.min(2)];
            return anim_sec(ui, s, Some(s.efektler()[b.min(3)]));
        }
    }
    if let Some(a) = k.strip_prefix("anim-sec:").and_then(|v| v.parse::<usize>().ok()) {
        return anim_sec(ui, AnimSinif::HEPSI[a.min(2)], None);
    }
    if let Some(t) = k.strip_prefix("tetik:").and_then(|v| v.parse::<usize>().ok()) {
        let t = [Tetik::Tik, Tetik::Birlikte, Tetik::Sonra][t.min(2)];
        return anim_ayarla(ui, |a| a.tetik = t);
    }
    if let Some(d) = k.strip_prefix("gecikme:").and_then(|v| v.parse::<i64>().ok()) {
        return anim_ayarla(ui, |a| a.gecikme = (a.gecikme as i64 + d).clamp(0, 60_000) as u32);
    }
    if let Some(d) = k.strip_prefix("anim-sure:").and_then(|v| v.parse::<i64>().ok()) {
        return anim_ayarla(ui, |a| a.sure = (a.sure as i64 + d).clamp(250, 20_000) as u32);
    }
    if let Some(d) = k.strip_prefix("otomatik:").and_then(|v| v.parse::<i64>().ok()) {
        // -1: yalnız tıklayınca; 0: aç (5 sn); ±1000 adım.
        return gecis_ayarla_slayt(ui, move |o| {
            *o = match (d, *o) {
                (-1, _) => None,
                (0, None) => Some(5000),
                (0, x) => x,
                (d, x) => Some((x.unwrap_or(5000) as i64 + d).clamp(1000, 600_000) as u32),
            }
        });
    }
    if let Some(v) = k.strip_prefix("kalinlik:").and_then(|v| v.parse::<f64>().ok()) {
        let w = (v * EMU_PT).round() as i64;
        return nesneye_uygula(ui, |n| n.cizgi = Some((n.cizgi.map_or(0x1F2937, |c| c.0), w)));
    }
    match k {
        "geri" => geri_al(ui, false),
        "yinele" => geri_al(ui, true),
        "kes" => kopyala(ui, true),
        "kopyala" => kopyala(ui, false),
        "yapistir" => yapistir(ui),
        "sil" => sil(ui),
        "cogalt" => cogalt(ui),
        "one" => katman(ui, true),
        "arkaya" => katman(ui, false),
        "don90" => nesneye_uygula(ui, |n| n.don = ((n.don + 90.0) / 90.0).floor() * 90.0 % 360.0),
        "cevir-yatay" => nesneye_uygula(ui, |n| n.yatay_cevir = !n.yatay_cevir),
        "cevir-dikey" => nesneye_uygula(ui, |n| n.dikey_cevir = !n.dikey_cevir),
        "kalin" => ac_kapa(ui, |b| b.kalin, |b, v| b.kalin = v),
        "italik" => ac_kapa(ui, |b| b.italik, |b, v| b.italik = v),
        "alti" => ac_kapa(ui, |b| b.alti, |b, v| b.alti = v),
        "ustu" => ac_kapa(ui, |b| b.ustu, |b, v| b.ustu = v),
        "buyut" => boyut_degistir(ui, |p| BOYUTLAR.iter().map(|b| b * 100).find(|b| *b > p).unwrap_or(p + 1200)),
        "kucult" => boyut_degistir(ui, |p| BOYUTLAR.iter().rev().map(|b| b * 100).find(|b| *b < p).unwrap_or(p.saturating_sub(100))),
        "madde" => madde_yap(ui, '•'),
        "bul" => bul::ac(ui, false),
        "bul-kapat" => bul::kapat(ui),
        "bosluk-yok" => yaziya_uygula(ui, |y| {
            y.paragraflar.iter_mut().for_each(|p| {
                p.once = 0;
                p.sonra = 0;
            })
        }),
        "numara" => madde_yap(ui, '#'),
        "metin-kutusu" => metin_kutusu(ui),
        "grupla" => gruplandir(ui),
        "grup-coz" => grubu_coz(ui),
        "kopru" => kp_ac(ui),
        "altbilgi" => ab_ac(ui),
        "denklem" => dk_ac(ui, None),
        "video" | "ses" => crate::secici_ac(ui, crate::YolModu::SunumMedya),
        "medya-oto" => medya_ayarla(ui, |m| m.oto = !m.oto),
        "medya-dongu" => medya_ayarla(ui, |m| m.dongu = !m.dongu),
        "asil" => asil_ac_kapa(ui),
        "cizgi" => cizgi_ekle(ui),
        "resim" => crate::secici_ac(ui, crate::YolModu::SunumResim),
        "arka-resim" => crate::secici_ac(ui, crate::YolModu::SunumArka),
        "arka-tumune" => arka_tumune(ui),
        "oran:169" => oran(ui, GENIS),
        "oran:43" => oran(ui, DORT_UC),
        "slayt-cogalt" => slayt_islem(ui, "cogalt"),
        "slayt-sil" => slayt_islem(ui, "sil"),
        "slayt-gizle" => slayt_islem(ui, "gizle"),
        "gecis-tumune" => {
            hal(|h| {
                h.degisecek();
                let (gc, o) = (h.slayt().gecis, h.slayt().otomatik);
                for s in &mut h.sunum.slaytlar {
                    s.gecis = gc;
                    s.otomatik = o;
                }
            });
            hepsini_yenile(ui);
            crate::bildir(ui, tr("Geçiş bütün slaytlara uygulandı."));
        }
        "anim-once" => anim_tasi(ui, true),
        "anim-sonra" => anim_tasi(ui, false),
        "anim-kaldir" => anim_degistir(ui, |v, s, _| v.retain(|a| a.sinif != s)),
        "anim-yok" => anim_degistir(ui, |v, _, _| v.clear()),
        "otomatik-tumune" => {
            hal(|h| {
                h.degisecek();
                let o = h.slayt().otomatik;
                for s in &mut h.sunum.slaytlar {
                    s.otomatik = o;
                }
            });
            hepsini_yenile(ui);
            crate::bildir(ui, tr("Zamanlama bütün slaytlara uygulandı."));
        }
        "tablo-satir-ust" | "tablo-satir-alt" | "tablo-sutun-sol" | "tablo-sutun-sag" | "tablo-satir-sil" | "tablo-sutun-sil" | "tablo-stil" | "tablo-birlestir-sag" | "tablo-birlestir-alt" | "tablo-coz" => tablo_islem(ui, k),
        "hucre-duzenle" => {
            if let Some(i) = hal(|h| h.secim) {
                duzen_basla(ui, i, None);
            }
        }
        "veri-ac" => veri_ac(ui),
        "veri-satir+" | "veri-satir-" | "veri-sutun+" | "veri-sutun-" => veri_degistir(ui, k),
        "grafik-gosterge" => grafik_degistir(ui, |gr| gr.gosterge = !gr.gosterge),
        "pdf" => {
            if hal(|h| h.duzen.is_some()) {
                duzen_bitir(ui, true);
            }
            asil_kapat(ui);
            crate::secici_ac(ui, crate::YolModu::SunumPdf)
        }
        "basla" => basla(ui, 0),
        "buradan" => {
            let e = hal(|h| h.etkin);
            basla(ui, e)
        }
        "sun-ileri" => sun_ileri(ui),
        "sun-geri" => sun_geri(ui),
        "sun-cik" => sun_cik(ui),
        "murekkep-sil" => {
            hal(|h| {
                if let Some(s) = h.sun.as_mut() {
                    s.izler.remove(&s.i);
                }
            });
            sun_ciz(ui);
        }
        _ => {}
    }
}

fn tus(ui: &Uygulama, metin: &str, shift: bool, ctrl: bool) -> bool {
    let Some(c) = metin.chars().next() else { return false };
    let alt = c.to_ascii_lowercase();
    if ctrl {
        match alt {
            'z' => geri_al(ui, shift),
            'y' => geri_al(ui, true),
            'c' => kopyala(ui, false),
            'x' => kopyala(ui, true),
            'v' => yapistir(ui),
            'd' => cogalt(ui),
            'b' => komut(ui, "kalin"),
            'i' => komut(ui, "italik"),
            'u' => komut(ui, "alti"),
            's' => crate::sunum_kaydet(ui),
            'o' => crate::secici_ac(ui, crate::YolModu::Ac),
            'm' => yeni_slayt(ui, 1),
            'a' => {
                hal(|h| {
                    let n = h.slayt().nesneler.len();
                    h.ekler = (0..n).collect();
                    h.secim = n.checked_sub(1);
                });
                secimi_goster(ui);
            }
            'g' if shift => grubu_coz(ui),
            'g' => gruplandir(ui),
            'k' => kp_ac(ui),
            'f' => bul::ac(ui, false),
            'h' => bul::ac(ui, true),
            _ => return false,
        }
        return true;
    }
    let (adim, secili) = hal(|h| (if shift { h.sunum.en / 20 } else { h.sunum.en / 200 }, !h.secililer().is_empty()));
    // Tabloda oklar ve Tab hücreler arasında gezer (birleşimler atlanır).
    let tablo = hal(|h| h.secili().and_then(|n| if let Tur::Tablo(t) = &n.tur { Some(t.clone()) } else { None }));
    if let (Some(t), Some((hr, hc))) = (tablo, hal(|h| h.hucre)) {
        let yon = if tus_mu(c, Key::LeftArrow) {
            Some((0, -1))
        } else if tus_mu(c, Key::RightArrow) {
            Some((0, 1))
        } else if tus_mu(c, Key::UpArrow) {
            Some((-1, 0))
        } else if tus_mu(c, Key::DownArrow) {
            Some((1, 0))
        } else {
            None
        };
        let yeni = if let Some((dr, dc)) = yon {
            Some(t.komsu(hr, hc, dr, dc))
        } else if tus_mu(c, Key::Tab) {
            // Okuma sırasında sonraki/önceki kök hücre.
            let nc = t.sutun_sayisi();
            let toplam = t.satir_sayisi() * nc;
            let (kr, kc) = t.koken(hr, hc);
            let mut k = kr * nc + kc;
            let mut bulunan = (kr, kc);
            for _ in 0..toplam {
                k = if shift { (k + toplam - 1) % toplam } else { (k + 1) % toplam };
                let (r0, c0) = (k / nc, k % nc);
                if !t.hucre(r0, c0).is_some_and(|h| h.ortulu) {
                    bulunan = (r0, c0);
                    break;
                }
            }
            Some(bulunan)
        } else {
            None
        };
        if let Some(y) = yeni {
            hal(|h| h.hucre = Some(y));
            secimi_goster(ui);
            return true;
        }
    }
    if tus_mu(c, Key::Delete) || tus_mu(c, Key::Backspace) {
        if secili {
            sil(ui);
        } else {
            slayt_islem(ui, "sil");
        }
    } else if tus_mu(c, Key::F5) {
        let e = if shift { hal(|h| h.etkin) } else { 0 };
        basla(ui, e);
    } else if tus_mu(c, Key::Escape) {
        hal(Hal::secimi_birak);
        secimi_goster(ui);
    } else if tus_mu(c, Key::LeftArrow) && secili {
        kaydir(ui, -adim, 0);
    } else if tus_mu(c, Key::RightArrow) && secili {
        kaydir(ui, adim, 0);
    } else if tus_mu(c, Key::UpArrow) && secili {
        kaydir(ui, 0, -adim);
    } else if tus_mu(c, Key::DownArrow) && secili {
        kaydir(ui, 0, adim);
    } else if tus_mu(c, Key::PageDown) || tus_mu(c, Key::DownArrow) || tus_mu(c, Key::RightArrow) {
        let e = hal(|h| (h.etkin + 1).min(h.sunum.slaytlar.len() - 1));
        slayt_sec(ui, e);
        kucukleri_goster(ui);
    } else if tus_mu(c, Key::PageUp) || tus_mu(c, Key::UpArrow) || tus_mu(c, Key::LeftArrow) {
        let e = hal(|h| h.etkin.saturating_sub(1));
        slayt_sec(ui, e);
        kucukleri_goster(ui);
    } else if tus_mu(c, Key::Tab) {
        hal(|h| {
            let n = h.slayt().nesneler.len();
            h.ekler.clear();
            if n > 0 {
                h.secim = Some(match h.secim {
                    Some(i) if shift => (i + n - 1) % n,
                    Some(i) => (i + 1) % n,
                    None => 0,
                });
            }
        });
        secimi_goster(ui);
    } else if tus_mu(c, Key::Return) || tus_mu(c, Key::F2) {
        let i = hal(|h| h.secim);
        match i {
            Some(i) => duzen_basla(ui, i, None),
            None => return false,
        }
    } else if !c.is_control() && (c as u32) < 0xF700 && secili && hal(|h| h.secili().is_some_and(|n| n.yazi_alabilir() || matches!(n.tur, Tur::Tablo(_)))) {
        // Seçili nesneye doğrudan yazmaya başlama.
        let i = hal(|h| h.secim).unwrap();
        duzen_basla(ui, i, Some(metin));
    } else {
        return false;
    }
    true
}

// ---------------------------------------------------------------- sunum kipi

fn gosterilen(s: &Sunum, i: usize, ileri: bool) -> Option<usize> {
    let n = s.slaytlar.len();
    if ileri {
        (i..n).find(|&k| !s.slaytlar[k].gizli)
    } else {
        (0..=i.min(n.saturating_sub(1))).rev().find(|&k| !s.slaytlar[k].gizli)
    }
}

fn basla(ui: &Uygulama, from: usize) {
    if hal(|h| h.duzen.is_some()) {
        duzen_bitir(ui, true);
    }
    asil_kapat(ui);
    let Some(i) = hal(|h| gosterilen(&h.sunum, from, true).or_else(|| gosterilen(&h.sunum, 0, true))) else {
        crate::bildir(ui, tr("Gösterilecek slayt yok (hepsi gizli)."));
        return;
    };
    let oran = hal(|h| {
        h.sun = Some(Sunus {
            i,
            adim: 0,
            oynatma: None,
            bekle: None,
            ilk: true,
            katman_model: Rc::new(VecModel::default()),
            oynaticilar: Vec::new(),
            medya_model: Rc::new(VecModel::default()),
            medya_slayt: None,
            bitti: false,
            alan: (0.0, 0.0, 1.0, 1.0),
            izler: HashMap::new(),
            bas: (0.0, 0.0),
            ciziyor: false,
            model: Rc::new(VecModel::default()),
        });
        h.sunum.boy as f32 / h.sunum.en.max(1) as f32
    });
    let a = g(ui);
    a.set_murekkep_oran(oran);
    a.set_kalem(false);
    a.set_bitti(false);
    a.set_sun_gecis(-1);
    let (m, km, mm) = hal(|h| {
        let s = h.sun.as_ref().unwrap();
        (s.model.clone(), s.katman_model.clone(), s.medya_model.clone())
    });
    a.set_murekkep(ModelRc::from(m));
    a.set_katmanlar(ModelRc::from(km));
    a.set_medyalar(ModelRc::from(mm));
    a.set_sunuyor(true);
    ui.window().set_fullscreen(true);
}

fn sun_gorunum(ui: &Uygulama, w: f32, hh: f32) {
    let ilk = hal(|h| {
        let oran = h.sunum.boy as f32 / h.sunum.en.max(1) as f32;
        let aw = w.min(hh / oran);
        let ah = aw * oran;
        let s = h.sun.as_mut()?;
        s.alan = ((w - aw) / 2.0, (hh - ah) / 2.0, aw, ah);
        Some(std::mem::take(&mut s.ilk))
    });
    sun_ciz(ui);
    if ilk == Some(true) {
        slayt_hazir(ui);
    }
}

fn iz_yolu(iz: &Iz) -> String {
    let mut s = String::new();
    for (i, (x, y)) in iz.noktalar.iter().enumerate() {
        s.push_str(&format!("{}{x:.1} {y:.1} ", if i == 0 { 'M' } else { 'L' }));
    }
    if iz.noktalar.len() == 1 {
        let (x, y) = iz.noktalar[0];
        s.push_str(&format!("L{:.1} {y:.1}", x + 0.1));
    }
    s
}

/// Slaytı o anki adımıyla çizer (görünmeyen ve canlanmakta olan nesneler gizli).
fn sun_ciz(ui: &Uygulama) {
    let o = olcek(ui);
    let Some((resim, alan, bitti, sayac, izler, model, notlar)) = hal(|h| {
        medya_slayt_degisti(h);
        let s = h.sun.as_ref()?;
        let sl = h.sunum.slaytlar.get(s.i)?;
        let gorunur = sl.gorunurluk(s.adim);
        let mut saklanan: Vec<usize> = (0..sl.nesneler.len()).filter(|&i| !gorunur[i]).collect();
        if let Some(op) = s.oynatma.as_ref().filter(|o| o.tur == OynatmaTuru::Adim) {
            saklanan.extend(op.katmanlar.iter().map(|k| k.ogeler[0].nesne));
        }
        let sec = Secenek { saklanan: &saklanan, ..Secenek::default() };
        let resim = (!s.bitti).then(|| ciz::ciz(&h.sunum, s.i, (s.alan.2 * o).round().max(8.0) as u32, &sec).slint());
        let gorunen = h.sunum.slaytlar.iter().filter(|s| !s.gizli).count();
        let sira = h.sunum.slaytlar[..s.i.min(h.sunum.slaytlar.len())].iter().filter(|s| !s.gizli).count() + 1;
        let izler: Vec<SnIz> = s.izler.get(&s.i).map(|v| v.iter().map(|iz| SnIz { yol: iz_yolu(iz).into(), renk: iz.renk, kalinlik: 4.0 }).collect()).unwrap_or_default();
        Some((resim, s.alan, s.bitti, format!("{sira} / {gorunen}"), izler, s.model.clone(), sl.notlar.clone()))
    }) else {
        return;
    };
    let a = g(ui);
    if let Some(r) = resim {
        a.set_sunum_resmi(r);
    }
    a.set_sunum_x(alan.0);
    a.set_sunum_y(alan.1);
    a.set_sunum_w(alan.2);
    a.set_sunum_h(alan.3);
    a.set_bitti(bitti);
    a.set_sunum_sayac(sayac.into());
    a.set_sunum_notlari(notlar.into());
    model.set_vec(izler);
}

fn yumusak(t: f32) -> f32 {
    1.0 - (1.0 - t).powi(3)
}

/// Animasyonun `t` (0..1) anındaki görünüşü: saydamlık, aşağı kayma (slayt boyu oranı),
/// ölçek, açı (derece).
fn anim_hali(a: &Anim, t: f32, ust: f32) -> (f32, f32, f32, f32) {
    let t = t.clamp(0.0, 1.0);
    let e = yumusak(t);
    let gorunur = |b: bool| if b { 1.0 } else { 0.0 };
    match (a.sinif, a.efekt) {
        (AnimSinif::Giris, Efekt::Solma) => (t, 0.0, 1.0, 0.0),
        (AnimSinif::Giris, Efekt::Ucarak) => (gorunur(t > 0.0), (1.0 - ust) * (1.0 - e), 1.0, 0.0),
        (AnimSinif::Giris, Efekt::Yakinlas) => (t, 0.0, e.max(0.01), 0.0),
        (AnimSinif::Giris, _) => (gorunur(t > 0.0), 0.0, 1.0, 0.0),
        (AnimSinif::Cikis, Efekt::Solma) => (1.0 - t, 0.0, 1.0, 0.0),
        (AnimSinif::Cikis, Efekt::Ucarak) => (gorunur(t < 1.0), (1.0 - ust) * t * t * t, 1.0, 0.0),
        (AnimSinif::Cikis, Efekt::Yakinlas) => (1.0 - t, 0.0, (1.0 - e).max(0.01), 0.0),
        (AnimSinif::Cikis, _) => (gorunur(t < 1.0), 0.0, 1.0, 0.0),
        (_, Efekt::Don) => (1.0, 0.0, 1.0, 360.0 * (t * t * (3.0 - 2.0 * t))),
        (_, Efekt::Salla) => (1.0, 0.0, 1.0, 6.0 * (t * std::f32::consts::TAU * 2.0).sin() * (1.0 - t * 0.5)),
        (_, Efekt::Yanip) => (gorunur(((t * 6.0).floor() as i32) % 2 == 0 || t >= 1.0), 0.0, 1.0, 0.0),
        (_, _) => (1.0, 0.0, 1.0 + 0.12 * (t * std::f32::consts::PI).sin(), 0.0),
    }
}

/// Katmanın `tau` ms anındaki satırı: o ana dek başlamış son animasyonun hali.
fn katman_satiri(k: &mut Katman, tau: f32) -> SnKatman {
    let o = *k.ogeler.iter().rev().find(|o| o.bas as f32 <= tau).unwrap_or(&k.ogeler[0]);
    let t = (tau - o.bas as f32) / o.anim.etkin_sure() as f32;
    let (op, dy, olcek, aci) = anim_hali(&o.anim, t, k.ust);
    let (bx, by, bw, bh) = k.kutu;
    let (cx, cy) = (bx + bw / 2.0, by + bh / 2.0);
    // Açı 2°'lik adımlarla; döndürülmüş kopya kare ve daha büyük.
    let kova = (aci / 2.0).round() as i32;
    let (resim, iw, ih) = if kova.rem_euclid(180) == 0 {
        (k.resim.clone(), bw, bh)
    } else {
        let kesit = &k.kesit;
        let (r, kenar) = k
            .donuk
            .entry(kova)
            .or_insert_with(|| {
                let d = kesit.donmus(kova as f32 * 2.0);
                let kenar = d.en as f32;
                (d.slint(), kenar)
            })
            .clone();
        (r, kenar, kenar)
    };
    let (w, h) = (iw * olcek, ih * olcek);
    let (tw, th) = (k.boyut.0.max(1.0), k.boyut.1.max(1.0));
    SnKatman { resim, opaklik: op, x: (cx - w / 2.0) / tw, y: (cy - h / 2.0) / th + dy, w: w / tw, h: h / th }
}

fn zamanlayici(ui: &Uygulama) {
    if ZAMAN.with(|z| z.running()) {
        return;
    }
    let zayif = ui.as_weak();
    ZAMAN.with(|z| {
        z.start(slint::TimerMode::Repeated, std::time::Duration::from_millis(15), move || {
            if let Some(ui) = zayif.upgrade() {
                sun_kare(&ui);
            }
        })
    });
}

/// Geçiş/animasyon karesi ve otomatik ilerleme.
fn sun_kare(ui: &Uygulama) {
    enum Ne {
        Dur,
        Gecis(f32),
        Adim(Vec<SnKatman>, Rc<VecModel<SnKatman>>, bool),
        Ilerle,
        Bekle,
    }
    let ne = hal(|h| {
        let Some(s) = h.sun.as_mut() else { return Ne::Dur };
        if let Some(o) = &s.oynatma {
            let tau = o.bas.elapsed().as_secs_f32() * 1000.0;
            return match o.tur {
                OynatmaTuru::Gecis => Ne::Gecis((tau / o.sure.max(1.0)).min(1.0)),
                OynatmaTuru::Adim => {
                    let (sure, m) = (o.sure, s.katman_model.clone());
                    let satirlar = s.oynatma.as_mut().unwrap().katmanlar.iter_mut().map(|k| katman_satiri(k, tau)).collect();
                    Ne::Adim(satirlar, m, tau >= sure)
                }
            };
        }
        match s.bekle {
            Some(t) if std::time::Instant::now() >= t => {
                s.bekle = None;
                Ne::Ilerle
            }
            Some(_) => Ne::Bekle,
            None => Ne::Dur,
        }
    });
    match ne {
        Ne::Dur => ZAMAN.with(|z| z.stop()),
        Ne::Bekle => {}
        Ne::Ilerle => sun_ileri(ui),
        Ne::Gecis(t) => {
            g(ui).set_gecis_t(t);
            if t >= 1.0 {
                oynatma_bitir(ui);
            }
        }
        Ne::Adim(satirlar, m, bitti) => {
            for (i, r) in satirlar.into_iter().enumerate() {
                m.set_row_data(i, r);
            }
            if bitti {
                oynatma_bitir(ui);
            }
        }
    }
}

/// Slayt göründükten (geçiş bittikten) sonra: kendiliğinden oynayan adım ya da bekleme.
fn slayt_hazir(ui: &Uygulama) {
    let oto = hal(|h| {
        let s = h.sun.as_ref()?;
        let sl = h.sunum.slaytlar.get(s.i)?;
        Some(s.adim == 0 && sl.adimlar().first().is_some_and(|a| a.oto))
    });
    if oto == Some(true) {
        adim_baslat(ui);
    } else {
        bekle_kur(ui);
    }
    medya_oto(ui);
}

/// Slaytın otomatik ilerleme süresi varsa sayaç kurulur.
fn bekle_kur(ui: &Uygulama) {
    let kur = hal(|h| {
        let s = h.sun.as_mut()?;
        if s.bitti {
            return None;
        }
        let ms = h.sunum.slaytlar.get(s.i)?.otomatik?;
        s.bekle = Some(std::time::Instant::now() + std::time::Duration::from_millis(ms as u64));
        Some(())
    });
    if kur.is_some() {
        zamanlayici(ui);
    }
}

/// Sıradaki animasyon adımını oynatmaya başlar.
fn adim_baslat(ui: &Uygulama) {
    let o = olcek(ui);
    let tamam = hal(|h| {
        let s = h.sun.as_ref()?;
        let sl = h.sunum.slaytlar.get(s.i)?;
        let adim = sl.adimlar().into_iter().nth(s.adim)?;
        let en = (s.alan.2 * o).round().max(8.0) as u32;
        let (w, hh) = (h.sunum.en.max(1) as f32, h.sunum.boy.max(1) as f32);
        let mut katmanlar: Vec<Katman> = Vec::new();
        for og in &adim.ogeler {
            if let Some(k) = katmanlar.iter_mut().find(|k| k.ogeler[0].nesne == og.nesne) {
                k.ogeler.push(*og);
                continue;
            }
            let n = &sl.nesneler[og.nesne];
            let tam = ciz::ciz(&h.sunum, s.i, en, &Secenek { yalniz: Some(og.nesne), ..Secenek::default() });
            let (bx, by, bw, bh) = tam.dolu_kutu().unwrap_or((0, 0, 1, 1));
            let kesit = tam.kirp(bx, by, bw, bh);
            katmanlar.push(Katman {
                ogeler: vec![*og],
                resim: kesit.slint(),
                kesit,
                kutu: (bx as f32, by as f32, bw as f32, bh as f32),
                boyut: (tam.en as f32, tam.boy as f32),
                ust: n.y as f32 / hh,
                donuk: HashMap::new(),
            });
        }
        let _ = w;
        let ilk: Vec<SnKatman> = katmanlar.iter_mut().map(|k| katman_satiri(k, 0.0)).collect();
        let s = h.sun.as_mut()?;
        s.bekle = None;
        s.katman_model.set_vec(ilk);
        s.oynatma = Some(Oynatma { tur: OynatmaTuru::Adim, bas: std::time::Instant::now(), sure: adim.sure as f32, katmanlar });
        Some(())
    });
    if tamam.is_some() {
        sun_ciz(ui);
        zamanlayici(ui);
    }
}

/// Süren geçişi/animasyonu sonuna getirir; `devam` ise sıradaki iş (oto adım, bekleme) kurulur.
fn oynatma_son(ui: &Uygulama, devam: bool) {
    let tur = hal(|h| {
        let s = h.sun.as_mut()?;
        let o = s.oynatma.take()?;
        if o.tur == OynatmaTuru::Adim {
            s.adim += 1;
            s.katman_model.set_vec(Vec::new());
        }
        Some(o.tur)
    });
    let a = g(ui);
    match tur {
        Some(OynatmaTuru::Adim) => {
            sun_ciz(ui);
            if devam {
                bekle_kur(ui);
            }
        }
        Some(OynatmaTuru::Gecis) => {
            a.set_sun_gecis(-1);
            a.set_gecis_t(1.0);
            if devam {
                slayt_hazir(ui);
            }
        }
        None => {}
    }
}

fn oynatma_bitir(ui: &Uygulama) {
    oynatma_son(ui, true);
}

fn sun_ileri(ui: &Uygulama) {
    hal(|h| {
        if let Some(s) = h.sun.as_mut() {
            s.bekle = None;
        }
    });
    if hal(|h| h.sun.as_ref().is_some_and(|s| s.oynatma.is_some())) {
        oynatma_bitir(ui);
        return;
    }
    enum Ne {
        Cik,
        Adim,
        Slayt(Option<Gecis>),
        Bitti,
    }
    let ne = hal(|h| {
        let Some(s) = h.sun.as_mut() else { return Ne::Cik };
        if s.bitti {
            return Ne::Cik;
        }
        if s.adim < h.sunum.slaytlar[s.i].adimlar().len() {
            return Ne::Adim;
        }
        match gosterilen(&h.sunum, s.i + 1, true) {
            Some(k) => {
                s.i = k;
                s.adim = 0;
                Ne::Slayt(h.sunum.slaytlar[k].gecis)
            }
            None => {
                s.bitti = true;
                Ne::Bitti
            }
        }
    });
    let a = g(ui);
    match ne {
        Ne::Cik => sun_cik(ui),
        Ne::Bitti => sun_ciz(ui),
        Ne::Adim => adim_baslat(ui),
        Ne::Slayt(gecis) => {
            let onceki = a.get_sunum_resmi();
            sun_ciz(ui);
            match gecis {
                Some(gc) => {
                    a.set_onceki_resmi(onceki);
                    a.set_gecis_t(0.0);
                    a.set_sun_gecis(GecisTur::HEPSI.iter().position(|t| *t == gc.tur).unwrap_or(0) as i32);
                    hal(|h| {
                        if let Some(s) = h.sun.as_mut() {
                            s.oynatma = Some(Oynatma { tur: OynatmaTuru::Gecis, bas: std::time::Instant::now(), sure: gc.sure as f32, katmanlar: Vec::new() });
                        }
                    });
                    zamanlayici(ui);
                }
                None => slayt_hazir(ui),
            }
        }
    }
}

/// Oynayanı ve bekleyeni bırakır (geri, Home/End).
fn sun_durdur(ui: &Uygulama) {
    oynatma_son(ui, false);
    hal(|h| {
        if let Some(s) = h.sun.as_mut() {
            s.bekle = None;
        }
    });
}

fn sun_geri(ui: &Uygulama) {
    sun_durdur(ui);
    hal(|h| {
        let Some(s) = h.sun.as_mut() else { return };
        if s.bitti {
            s.bitti = false;
            return;
        }
        if s.adim > 0 {
            s.adim -= 1;
            return;
        }
        if s.i > 0 {
            if let Some(k) = gosterilen(&h.sunum, s.i - 1, false) {
                s.i = k;
                // Önceki slayt bütün adımları oynamış olarak görünür.
                s.adim = h.sunum.slaytlar[k].adimlar().len();
            }
        }
    });
    sun_ciz(ui);
}

fn sun_cik(ui: &Uygulama) {
    ZAMAN.with(|z| z.stop());
    MEDYA_ZAMAN.with(|z| z.stop());
    let son = hal(|h| h.sun.take().map(|s| s.i));
    let a = g(ui);
    a.set_sunuyor(false);
    a.set_kalem(false);
    a.set_sun_gecis(-1);
    ui.window().set_fullscreen(false);
    // Sunumda gelinen slayt düzenlemede açık kalsın.
    if let Some(i) = son {
        slayt_sec(ui, i);
        kucukleri_goster(ui);
    }
}

fn sun_bas(ui: &Uygulama, x: f32, y: f32) {
    let kalem = g(ui).get_kalem();
    let renk = g(ui).get_kalem_renk();
    let yeni = hal(|h| {
        let s = h.sun.as_mut()?;
        s.bas = (x, y);
        s.ciziyor = kalem && !s.bitti;
        if !s.ciziyor {
            return None;
        }
        let k = 1000.0 / s.alan.2.max(1.0);
        let p = ((x - s.alan.0) * k, (y - s.alan.1) * k);
        let iz = Iz { noktalar: vec![p], renk };
        let oge = SnIz { yol: iz_yolu(&iz).into(), renk, kalinlik: 4.0 };
        s.izler.entry(s.i).or_default().push(iz);
        Some((s.model.clone(), oge))
    });
    if let Some((m, oge)) = yeni {
        m.push(oge);
    }
    let _ = ui;
}

fn sun_surukle(_ui: &Uygulama, x: f32, y: f32) {
    let guncel = hal(|h| {
        let s = h.sun.as_mut()?;
        if !s.ciziyor {
            return None;
        }
        let k = 1000.0 / s.alan.2.max(1.0);
        let p = ((x - s.alan.0) * k, (y - s.alan.1) * k);
        let iz = s.izler.get_mut(&s.i)?.last_mut()?;
        if iz.noktalar.last().is_some_and(|q| (q.0 - p.0).hypot(q.1 - p.1) < 1.5) {
            return None;
        }
        iz.noktalar.push(p);
        Some((s.model.clone(), SnIz { yol: iz_yolu(iz).into(), renk: iz.renk, kalinlik: 4.0 }))
    });
    if let Some((m, oge)) = guncel {
        let n = m.row_count();
        if n > 0 {
            m.set_row_data(n - 1, oge);
        }
    }
}

fn sun_birak(ui: &Uygulama, x: f32, y: f32) {
    enum Ne {
        Cik,
        Ileri,
        Geri,
        Medya(usize),
        Kopru(Kopru),
    }
    let ne = hal(|h| {
        let dokunulan = sun_dokunulan(h, x, y);
        let s = h.sun.as_mut()?;
        if s.ciziyor {
            s.ciziyor = false;
            return None;
        }
        if s.bitti {
            return Some(Ne::Cik);
        }
        let (dx, dy) = (x - s.bas.0, y - s.bas.1);
        if dx < -60.0 && dx.abs() > dy.abs() {
            Some(Ne::Ileri)
        } else if dx > 60.0 && dx.abs() > dy.abs() {
            Some(Ne::Geri)
        } else if dx.abs() < 24.0 && dy.abs() < 24.0 {
            // Ses/video ya da bağlantılı nesneye dokunma ilerletmez.
            match dokunulan {
                Some((i, n)) if matches!(n.tur, Tur::Medya(_)) => return Some(Ne::Medya(i)),
                Some((_, n)) => return n.ilk_kopru().cloned().map(Ne::Kopru),
                None => {}
            }
            let w = s.alan.0 * 2.0 + s.alan.2;
            Some(if x < w * 0.25 { Ne::Geri } else { Ne::Ileri })
        } else {
            None
        }
    });
    match ne {
        Some(Ne::Cik) => sun_cik(ui),
        Some(Ne::Ileri) => sun_ileri(ui),
        Some(Ne::Geri) => sun_geri(ui),
        Some(Ne::Medya(i)) => sun_medya(ui, i),
        Some(Ne::Kopru(k)) => kopru_git(ui, k),
        None => {}
    }
}

fn sun_tus(ui: &Uygulama, metin: &str) -> bool {
    let Some(c) = metin.chars().next() else { return false };
    if tus_mu(c, Key::Escape) {
        sun_cik(ui);
    } else if tus_mu(c, Key::RightArrow) || tus_mu(c, Key::DownArrow) || tus_mu(c, Key::PageDown) || tus_mu(c, Key::Return) || c == ' ' || c == 'n' || c == 'N' {
        sun_ileri(ui);
    } else if tus_mu(c, Key::LeftArrow) || tus_mu(c, Key::UpArrow) || tus_mu(c, Key::PageUp) || tus_mu(c, Key::Backspace) || c == 'p' || c == 'P' {
        sun_geri(ui);
    } else if tus_mu(c, Key::Home) {
        sun_durdur(ui);
        hal(|h| {
            let i = gosterilen(&h.sunum, 0, true);
            if let (Some(s), Some(i)) = (h.sun.as_mut(), i) {
                s.i = i;
                s.adim = 0;
                s.bitti = false;
            }
        });
        sun_ciz(ui);
    } else if tus_mu(c, Key::End) {
        sun_durdur(ui);
        hal(|h| {
            let i = gosterilen(&h.sunum, h.sunum.slaytlar.len().saturating_sub(1), false);
            if let (Some(s), Some(i)) = (h.sun.as_mut(), i) {
                s.i = i;
                s.adim = h.sunum.slaytlar[i].adimlar().len();
                s.bitti = false;
            }
        });
        sun_ciz(ui);
    } else {
        return false;
    }
    true
}

// ---------------------------------------------------------------- PDF

fn pdf_bayt(s: &Sunum, ad: &str) -> Vec<u8> {
    use std::io::Write as _;
    let en_px = 1920u32;
    let mut sayfalar = Vec::new();
    let mut px = (en_px, 1080);
    for i in 0..s.slaytlar.len() {
        if s.slaytlar[i].gizli {
            continue;
        }
        let t = ciz::ciz(s, i, en_px, &Secenek::default());
        px = (t.en, t.boy);
        let mut e = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::fast());
        let _ = e.write_all(&t.rgb());
        sayfalar.push(crate::yazdir::HazirSayfa { akis: e.finish().unwrap_or_default() });
    }
    let refs: Vec<&crate::yazdir::HazirSayfa> = sayfalar.iter().collect();
    crate::yazdir::pdf(&refs, ((s.en as f64 / EMU_PT) as f32, (s.boy as f64 / EMU_PT) as f32), px, ad)
}

pub fn pdf_yola(ui: &Uygulama, yol: &Path) {
    let mut yol = yol.to_path_buf();
    if yol.extension().and_then(|e| e.to_str()).is_none_or(|e| !e.eq_ignore_ascii_case("pdf")) {
        yol.set_extension("pdf");
    }
    let (s, ad) = hal(|h| (h.sunum.clone(), h.yol.as_deref().and_then(|y| y.file_stem()).map_or_else(|| tr("Sunu").to_string(), |s| s.to_string_lossy().into_owned())));
    if s.slaytlar.iter().all(|s| s.gizli) {
        crate::bildir(ui, tr("Gösterilecek slayt yok (hepsi gizli)."));
        return;
    }
    match std::fs::write(&yol, pdf_bayt(&s, &ad)) {
        Ok(()) => crate::bildir(ui, trf("{} kaydedildi.", &[&crate::dosya::ad(&yol)])),
        Err(e) => crate::bildir(ui, trf("{} kaydedilemedi: {}", &[&crate::dosya::ad(&yol), &e])),
    }
}

pub fn onerilen_pdf_adi() -> String {
    hal(|h| h.yol.as_deref().and_then(|y| y.file_stem()).map_or_else(|| tr("Adsız sunu.pdf").to_string(), |s| format!("{}.pdf", s.to_string_lossy())))
}

// ---------------------------------------------------------------- dosya ve sekmeler

// ------------------------------------------------------------------ yapay zekâ

fn slayt_metni(sl: &Slayt) -> String {
    let mut satirlar = Vec::new();
    for n in &sl.nesneler {
        match &n.tur {
            Tur::Tablo(t) => {
                for (_, satir) in &t.satirlar {
                    satirlar.push(satir.iter().map(|h| h.yazi.duz_metin().replace('\n', " ")).collect::<Vec<_>>().join(" | "));
                }
            }
            _ => {
                if let Some(y) = &n.yazi {
                    let m = y.duz_metin();
                    if !m.trim().is_empty() {
                        satirlar.push(m);
                    }
                }
            }
        }
    }
    if !sl.notlar.trim().is_empty() {
        satirlar.push(trf("Konuşmacı notu: {}", &[&sl.notlar.trim()]));
    }
    satirlar.join("\n")
}

/// Bütün sunumun metni (yapay zekâya bağlam).
pub(crate) fn zeka_baglam() -> String {
    hal(|h| {
        h.sunum
            .slaytlar
            .iter()
            .enumerate()
            .map(|(i, sl)| format!("[Slayt {}]\n{}", i + 1, slayt_metni(sl)))
            .collect::<Vec<_>>()
            .join("\n\n")
    })
}

/// Etkin slaytın sırası ve metni.
pub(crate) fn zeka_etkin_slayt() -> (usize, String) {
    hal(|h| (h.etkin, slayt_metni(h.slayt())))
}

/// Dikte: düzenlenen yazıya ekler; seçili yazı kutusu varsa onu düzenlemeye açıp
/// sonuna ekler; yoksa etkin slaytın konuşmacı notlarına ekler.
pub(crate) fn zeka_dikte(ui: &Uygulama, metin: &str) {
    if hal(|h| h.duzen.is_some()) {
        let a = g(ui);
        let mut m = a.get_duzen_metni().to_string();
        if !m.is_empty() && !m.ends_with([' ', '\n']) {
            m.push(' ');
        }
        m.push_str(metin);
        a.set_duzen_metni(m.into());
        a.set_duzen_surum(a.get_duzen_surum() + 1);
        return;
    }
    let secili = hal(|h| h.secim.filter(|&i| h.slayt().nesneler.get(i).is_some_and(|n| n.yazi_alabilir() || matches!(n.tur, Tur::Tablo(_)))));
    if let Some(i) = secili {
        let bos = hal(|h| h.slayt().nesneler[i].yazi.as_ref().is_none_or(|y| y.duz_metin().is_empty()));
        let ek = if bos { metin.to_string() } else { format!(" {metin}") };
        duzen_basla(ui, i, Some(&ek));
        return;
    }
    zeka_not_yaz(ui, metin, true);
    crate::bildir(ui, tr("Seçili yazı kutusu yok: konuşmacı notlarına eklendi."));
}

/// Etkin slaytın konuşmacı notunu yazar (`ekle`: var olanın sonuna).
pub(crate) fn zeka_not_yaz(ui: &Uygulama, metin: &str, ekle: bool) {
    hal(|h| {
        let a = h.anlik();
        let sl = h.slayt_mut();
        if ekle && !sl.notlar.trim().is_empty() {
            sl.notlar = format!("{} {}", sl.notlar.trim_end(), metin.trim());
        } else {
            sl.notlar = metin.trim().to_string();
        }
        h.kaydet_geri(a);
    });
    yenile(ui);
    notlari_goster(ui);
    g(ui).set_notlar_acik(true);
}

/// Yapay zekânın taslağından sunu kurar (yeni sekmede açılır).
pub(crate) fn zeka_sunu_kur(baslik: &str, alt_baslik: &str, slaytlar: &[(String, Vec<String>, String)], tema: usize) -> Sunum {
    let tema_i = tema.min(TEMALAR.len() - 1);
    let tm = TEMALAR[tema_i];
    let mut s = Sunum::default();
    let mut ilk = s.yeni_slayt(Yerlesim::BaslikSlayti, &tm);
    if let Some(y) = ilk.nesneler.get_mut(0).and_then(|n| n.yazi.as_mut()) {
        metni_yaz(y, baslik);
    }
    if let Some(y) = ilk.nesneler.get_mut(1).and_then(|n| n.yazi.as_mut()) {
        metni_yaz(y, alt_baslik);
    }
    s.slaytlar.push(ilk);
    for (b, maddeler, notlar) in slaytlar {
        let mut sl = s.yeni_slayt(if maddeler.is_empty() { Yerlesim::YalnizBaslik } else { Yerlesim::BaslikVeIcerik }, &tm);
        if let Some(y) = sl.nesneler.get_mut(0).and_then(|n| n.yazi.as_mut()) {
            metni_yaz(y, b);
        }
        if let Some(y) = sl.nesneler.get_mut(1).and_then(|n| n.yazi.as_mut()) {
            metni_yaz(y, &maddeler.join("\n"));
        }
        sl.notlar = notlar.clone();
        sl.gecis = Some(Gecis { tur: GecisTur::Solma, sure: 500 });
        s.slaytlar.push(sl);
    }
    s
}

/// Kurulan sunuyu açar (kaydedilmemiş olarak): etkin sekme boş ve el
/// değmemişse onda, değilse yeni sekmede.
pub(crate) fn zeka_sunu_ac(ui: &Uygulama, s: Sunum, tema: usize) {
    crate::sekme::yer_ac(ui, crate::sekme::Tur::Sunum);
    sunum_yukle(ui, s, None);
    hal(|h| {
        h.tema = tema.min(TEMALAR.len() - 1);
        h.degisik = true;
    });
    hepsini_yenile(ui);
    crate::sekme::goster(ui);
}

pub fn sunum_dosyasi_mi(yol: &Path) -> bool {
    matches!(yol.extension().and_then(|e| e.to_str()).map(str::to_lowercase).as_deref(), Some("pptx" | "odp"))
}

pub fn degisik_mi() -> bool {
    hal(|h| h.degisik)
}

pub fn yol() -> Option<PathBuf> {
    hal(|h| h.yol.clone())
}

pub fn dosya_adi() -> String {
    hal(|h| h.yol.as_deref().map_or_else(|| tr("Adsız sunu").to_string(), crate::dosya::ad))
}

pub fn onerilen_ad() -> String {
    hal(|h| match &h.yol {
        Some(y) => crate::dosya::ad(y),
        None => tr("Adsız sunu.pptx").into(),
    })
}

pub fn degisikligi_unut() {
    hal(|h| h.degisik = false);
}

fn sunum_yukle(ui: &Uygulama, s: Sunum, yol: Option<PathBuf>) {
    hal(|h| {
        h.sunum = s;
        h.yol = yol;
        h.degisik = false;
        h.etkin = 0;
        h.secimi_birak();
        h.asil_kip = None;
        h.geri.clear();
        h.ileri.clear();
        h.duzen = None;
        h.surukleme = Surukleme::Yok;
        h.sun = None;
        h.tema = 0;
    });
    g(ui).set_duzenleniyor(false);
    hepsini_yenile(ui);
}

pub fn yeni_sunum(ui: &Uygulama) {
    sunum_yukle(ui, Sunum::yeni(), None);
}

pub struct Kayit {
    sunum: Sunum,
    yol: Option<PathBuf>,
    degisik: bool,
    etkin: usize,
    geri: Vec<Anlik>,
    ileri: Vec<Anlik>,
    tema: usize,
}

impl Kayit {
    pub fn ad(&self) -> String {
        self.yol.as_deref().map_or_else(|| tr("Adsız sunu").to_string(), crate::dosya::ad)
    }
    pub fn degisik(&self) -> bool {
        self.degisik
    }
    pub fn yol(&self) -> Option<&Path> {
        self.yol.as_deref()
    }
}

pub fn sakla(ui: &Uygulama) -> Kayit {
    if hal(|h| h.duzen.is_some()) {
        duzen_bitir(ui, true);
    }
    asil_kapat(ui);
    hal(|h| Kayit {
        sunum: std::mem::take(&mut h.sunum),
        yol: h.yol.take(),
        degisik: std::mem::take(&mut h.degisik),
        etkin: h.etkin,
        geri: std::mem::take(&mut h.geri),
        ileri: std::mem::take(&mut h.ileri),
        tema: h.tema,
    })
}

pub fn geri_yukle(ui: &Uygulama, k: Kayit) {
    let (geri, ileri, etkin, degisik, tema) = (k.geri, k.ileri, k.etkin, k.degisik, k.tema);
    sunum_yukle(ui, k.sunum, k.yol);
    hal(|h| {
        h.geri = geri;
        h.ileri = ileri;
        h.etkin = etkin.min(h.sunum.slaytlar.len().saturating_sub(1));
        h.degisik = degisik;
        h.tema = tema;
    });
    ciz(ui);
    kucukleri_goster(ui);
    durumu_goster(ui);
}

pub fn yoldan_ac(ui: &Uygulama, yol: PathBuf) {
    let bayt = match std::fs::read(&yol) {
        Ok(b) => b,
        Err(e) => {
            crate::bildir(ui, trf("{} açılamadı: {}", &[&crate::dosya::ad(&yol), &e]));
            return;
        }
    };
    let uzanti = yol.extension().and_then(|e| e.to_str()).map(str::to_lowercase).unwrap_or_default();
    let sonuc = if uzanti == "odp" || odp::odp_mi(&bayt) {
        odp::oku(&bayt)
    } else if crate::ofis_sifre::sifreli_mi(&bayt) {
        Err(tr("Bu sunu parolayla şifreli; parolalı PowerPoint dosyaları henüz açılamıyor.").to_string())
    } else {
        pptx::oku(&bayt)
    };
    match sonuc {
        Ok(o) => {
            crate::sekme::yer_ac(ui, crate::sekme::Tur::Sunum);
            sunum_yukle(ui, o.sunum, Some(yol));
            if !o.uyarilar.is_empty() {
                crate::bildir(ui, trf("Açıldı. Yazıt'ın gösteremediği: {}.", &[&o.uyarilar.join(", ")]));
            }
        }
        Err(e) => crate::bildir(ui, trf("{} açılamadı: {}", &[&crate::dosya::ad(&yol), &e])),
    }
}

pub fn yola_kaydet(ui: &Uygulama, mut yol: PathBuf) -> bool {
    if hal(|h| h.duzen.is_some()) {
        duzen_bitir(ui, true);
    }
    asil_kapat(ui);
    if !sunum_dosyasi_mi(&yol) {
        yol.set_extension("pptx");
    }
    let odp_mi = yol.extension().and_then(|e| e.to_str()).is_some_and(|e| e.eq_ignore_ascii_case("odp"));
    let sonuc: Result<Vec<String>, String> = hal(|h| {
        let gecici = yol.with_extension("yazit-gecici");
        let f = std::fs::File::create(&gecici).map_err(|e| e.to_string())?;
        let w = std::io::BufWriter::new(f);
        let kayip = if odp_mi { odp::yaz(&h.sunum, w)? } else { pptx::yaz(&h.sunum, w)? };
        std::fs::rename(&gecici, &yol).map_err(|e| e.to_string())?;
        Ok(kayip)
    });
    match sonuc {
        Ok(kayip) => {
            hal(|h| {
                h.yol = Some(yol);
                h.degisik = false;
            });
            durumu_goster(ui);
            if !kayip.is_empty() {
                crate::bildir(ui, trf("Kaydedildi. Kaydedilemeyen: {}.", &[&kayip.join(", ")]));
            }
            true
        }
        Err(e) => {
            crate::bildir(ui, trf("{} kaydedilemedi: {}", &[&crate::dosya::ad(&yol), &e]));
            false
        }
    }
}

// ---------------------------------------------------------------- kurulum

fn sekil_simgeleri() -> Vec<SnSekil> {
    sekil::GALERI
        .iter()
        .map(|(p, ad)| {
            let y = sekil::yol(p, 20.0, if *p == "rightArrow" || *p == "leftArrow" || *p == "chevron" { 14.0 } else { 20.0 });
            let k = y.kutu().unwrap_or((0.0, 0.0, 20.0, 20.0));
            let (ox, oy) = (12.0 - (k.0 + k.2) / 2.0, 12.0 - (k.1 + k.3) / 2.0);
            SnSekil { prst: (*p).into(), ad: tr(ad).into(), yol: y.donustur(|x, yy| (x + ox, yy + oy)).svg().into() }
        })
        .collect()
}

pub fn kur(ui: &Uygulama) {
    let model = Rc::new(VecModel::<SnSlayt>::default());
    let tutamaclar = Rc::new(VecModel::<SnTutamac>::default());
    HAL.with(|h| {
        *h.borrow_mut() = Some(Hal {
            sunum: Sunum::yeni(),
            yol: None,
            degisik: false,
            etkin: 0,
            secim: None,
            geri: Vec::new(),
            ileri: Vec::new(),
            tuval: (800.0, 500.0),
            alan: (20.0, 20.0, 760.0, 427.5),
            surukleme: Surukleme::Yok,
            duzen: None,
            kucukler: Vec::new(),
            model: model.clone(),
            tutamaclar: tutamaclar.clone(),
            pano: Vec::new(),
            tema: 0,
            sun: None,
            hucre: None,
            not_kayitli: false,
            veri: Vec::new(),
            veri_nesne: None,
            anim_sinif: AnimSinif::Giris,
            ekler: Vec::new(),
            asil_kip: None,
            dk_nesne: None,
        })
    });
    let a = g(ui);
    a.set_slaytlar(ModelRc::from(model));
    a.set_tutamaclar(ModelRc::from(tutamaclar));
    a.set_sekiller(ModelRc::new(VecModel::from(sekil_simgeleri())));
    a.set_temalar(ModelRc::new(VecModel::from(
        TEMALAR.iter().map(|t| SnTema { ad: tr(t.ad).into(), arka: renk(t.arka), baslik: renk(t.baslik), yazi: renk(t.yazi), vurgu: renk(t.vurgu) }).collect::<Vec<_>>(),
    )));
    macro_rules! bagla {
        ($kayit:ident, |$ui:ident $(, $a:ident : $t:ty)*| $govde:expr) => {{
            let zayif = ui.as_weak();
            a.$kayit(move |$($a: $t),*| {
                let $ui = zayif.unwrap();
                $govde
            });
        }};
    }
    bagla!(on_gorunum, |ui, w: f32, hh: f32| {
        let degisti = hal(|h| {
            let d = h.tuval != (w, hh);
            h.tuval = (w, hh);
            alani_hesapla(h);
            d
        });
        if degisti {
            if hal(|h| h.duzen.is_some()) {
                duzen_bitir(&ui, true);
            }
            ciz(&ui);
        }
    });
    bagla!(on_bas, |ui, x: f32, y: f32, _sag: bool, ek: bool| bas(&ui, x, y, ek));
    bagla!(on_kp_bitir, |ui, ne: i32| kp_bitir(&ui, ne));
    bagla!(on_ab_bitir, |ui, k: bool| ab_bitir(&ui, k));
    bagla!(on_dk_yaz, |ui| dk_onizle(&ui));
    bagla!(on_dk_hazir_sec, |ui, i: i32| {
        if let Some((_, m)) = crate::denklem::HAZIR.get(i.max(0) as usize) {
            g(&ui).set_dk_metin((*m).into());
            dk_onizle(&ui);
        }
    });
    bagla!(on_dk_bitir, |ui, k: bool| dk_bitir(&ui, k));
    bagla!(on_surukle, |ui, x: f32, y: f32| surukle(&ui, x, y));
    bagla!(on_birak, |ui| birak(&ui));
    bagla!(on_cift, |ui, x: f32, y: f32| {
        let i = hal(|h| {
            h.surukleme = Surukleme::Yok;
            let i = h.nesne_at(x, y)?;
            if let Tur::Tablo(t) = &h.slayt().nesneler[i].tur {
                let n = &h.slayt().nesneler[i];
                let (ex, ey) = h.emu(x, y);
                h.hucre = t.hucre_at(ex - n.x as f64, ey - n.y as f64, n.en, n.boy).or(h.hucre);
            }
            Some(i)
        });
        if let Some(i) = i {
            if hal(|h| h.duzen.is_none()) {
                duzen_basla(&ui, i, None);
            }
        }
    });
    bagla!(on_tutamac, |ui, t: i32| tutamac(&ui, t));
    bagla!(on_tus, |ui, m: SharedString, s: bool, c: bool| tus(&ui, &m, s, c));
    bagla!(on_slayt_sec, |ui, i: i32| {
        slayt_sec(&ui, i.max(0) as usize);
        kucukleri_goster(&ui);
    });
    bagla!(on_slayt_tasi, |ui, i: i32, j: i32| slayt_tasi(&ui, i.max(0) as usize, j.max(0) as usize));
    bagla!(on_duzen_bitir, |ui, k: bool| duzen_bitir(&ui, k));
    bagla!(on_komut, |ui, k: SharedString| komut(&ui, &k));
    bagla!(on_sb_ara, |ui| bul::ara(&ui));
    bagla!(on_sb_git, |ui, y: i32| bul::git(&ui, y));
    bagla!(on_sb_degistir_bir, |ui| bul::degistir_bir(&ui));
    bagla!(on_sb_tumunu, |ui| bul::tumunu(&ui));
    bagla!(on_sb_kapat, |ui| bul::kapat(&ui));
    bagla!(on_renk_sec, |ui, hedef: i32, c: Color| renk_sec(&ui, hedef, c));
    bagla!(on_sunum_gorunum, |ui, w: f32, hh: f32| sun_gorunum(&ui, w, hh));
    bagla!(on_sunum_bas, |ui, x: f32, y: f32| sun_bas(&ui, x, y));
    bagla!(on_sunum_surukle, |ui, x: f32, y: f32| sun_surukle(&ui, x, y));
    bagla!(on_sunum_birak, |ui, x: f32, y: f32| sun_birak(&ui, x, y));
    bagla!(on_sunum_tus, |ui, m: SharedString| sun_tus(&ui, &m));
    bagla!(on_notlar_yaz, |ui, m: SharedString| {
        let ilk = hal(|h| {
            let ilk = !h.not_kayitli;
            if ilk {
                h.degisecek();
                h.not_kayitli = true;
            }
            h.degisik = true;
            h.slayt_mut().notlar = m.to_string();
            ilk
        });
        if ilk {
            durumu_goster(&ui);
        }
    });
    bagla!(on_notlar_bitti, |ui| {
        hal(|h| h.not_kayitli = false);
        let _ = ui;
    });
    bagla!(on_veri_yaz, |ui, r: i32, c: i32, m: SharedString| {
        hal(|h| {
            if let Some(h) = h.veri.get_mut(r.max(0) as usize).and_then(|s| s.get_mut(c.max(0) as usize)) {
                *h = m.to_string();
            }
        });
        let _ = ui;
    });
    bagla!(on_veri_bitir, |ui, k: bool| veri_bitir(&ui, k));
    bagla!(on_yeni, |ui| crate::sekme::yeni(&ui, crate::sekme::Tur::Sunum));
    bagla!(on_ac, |ui| crate::secici_ac(&ui, crate::YolModu::Ac));
    bagla!(on_kaydet, |ui| crate::sunum_kaydet(&ui));
    bagla!(on_farkli_kaydet, |ui| crate::secici_ac(&ui, crate::YolModu::SunumKaydet));
}

#[cfg(test)]
mod testler {
    use super::*;

    #[test]
    fn asil_degisikligi_yayilir() {
        let mut s = Sunum::yeni();
        let ikinci = s.yeni_slayt(Yerlesim::BaslikVeIcerik, &TEMALAR[0]);
        s.slaytlar.push(ikinci);
        s.asil_kur();
        let eski = s.asil.clone();
        let mut yeni = eski.clone();
        yeni.arka = Arka::Renk(0x102030);
        let baslik = yeni.nesneler.iter_mut().find(|n| n.yer == Some(YerTutucu::Baslik)).unwrap();
        let eski_renk = baslik.yazi.as_ref().unwrap().paragraflar[0].bicim().renk;
        baslik.yazi.as_mut().unwrap().paragraflar[0].bos_bicim.renk = 0xFF0000;
        baslik.y += 100_000;
        // İkinci slaytın başlığına kullanıcı kendi rengini vermiş.
        let b2 = s.slaytlar[1].nesneler.iter_mut().find(|n| n.yer == Some(YerTutucu::Baslik)).unwrap();
        b2.yazi.as_mut().unwrap().paragraflar[0].bos_bicim.renk = 0x00FF00;
        let o = eski.nesneler.iter().find(|n| n.yer == Some(YerTutucu::Baslik)).unwrap().clone();
        let mut slaytlar = s.slaytlar.clone();
        asil_yay(&eski, &yeni, &mut slaytlar);
        assert!(slaytlar.iter().all(|sl| sl.arka == Arka::Renk(0x102030)));
        let renk = |sl: &Slayt| sl.nesneler.iter().find(|n| n.yer == Some(YerTutucu::Baslik)).unwrap().yazi.as_ref().unwrap().paragraflar[0].bicim().renk;
        assert_eq!(renk(&slaytlar[0]), if renk(&s.slaytlar[0]) == eski_renk { 0xFF0000 } else { renk(&s.slaytlar[0]) });
        assert_eq!(renk(&slaytlar[1]), 0x00FF00);
        // Eski yerinde duran başlık kutusu yeni yere taşınır.
        let b = slaytlar[1].nesneler.iter().find(|n| n.yer == Some(YerTutucu::Baslik)).unwrap();
        if (b.x, b.en) == (o.x, o.en) && s.slaytlar[1].nesneler.iter().any(|n| n.yer == Some(YerTutucu::Baslik) && n.y == o.y) {
            assert_eq!(b.y, o.y + 100_000);
        }
    }

    #[test]
    fn metin_paragraflari() {
        let mut y = Yazi::default();
        y.paragraflar[0].dilimler.push(Dilim { metin: "Bir".into(), bicim: Bicim { kalin: true, ..Bicim::default() } });
        y.paragraflar[0].madde = Some('•');
        metni_yaz(&mut y, "Bir\nİki\n");
        assert_eq!(y.paragraflar.len(), 3);
        assert!(y.paragraflar.iter().all(|p| p.madde == Some('•')));
        assert!(y.paragraflar[1].bicim().kalin);
        assert!(y.paragraflar[2].dilimler.is_empty());
    }

    #[test]
    fn pdf_cikti() {
        let mut s = Sunum::yeni();
        let ikinci = s.yeni_slayt(Yerlesim::BaslikVeIcerik, &TEMALAR[1]);
        s.slaytlar.push(ikinci);
        let mut gizli = s.yeni_slayt(Yerlesim::Bos, &TEMALAR[0]);
        gizli.gizli = true;
        s.slaytlar.push(gizli);
        let v = pdf_bayt(&s, "Deneme");
        assert!(v.starts_with(b"%PDF-1.4"));
        // Gizli slayt PDF'e girmez.
        assert_eq!(String::from_utf8_lossy(&v).matches("/Type /Page ").count(), 2);
        if let Ok(yol) = std::env::var("YAZIT_PDF") {
            std::fs::write(yol, &v).unwrap();
        }
    }

    #[test]
    fn boyutlama() {
        let n = Nesne::yeni(Tur::Sekil("rect".into()), 100, 100, 200, 100);
        // Sağ alt tutamaç (400, 300)'e: 300×200.
        let m = boyutla(&n, 4, (400.0, 300.0), 10.0, false);
        assert_eq!((m.x, m.y, m.en, m.boy), (100, 100, 300, 200));
        // Sol kenar 50'ye: x 50, en 250.
        let m = boyutla(&n, 7, (50.0, 0.0), 10.0, false);
        assert_eq!((m.x, m.en, m.boy), (50, 250, 100));
        // Döndürme tutamacı tam sağda: 90°.
        let m = boyutla(&n, 8, (1000.0, 150.0), 10.0, false);
        assert!((m.don - 90.0).abs() < 1e-6);
        // Çizgi ucu.
        let c = Nesne::yeni(Tur::Cizgi, 0, 0, 100, 0);
        let m = boyutla(&c, 11, (-50.0, 80.0), 10.0, false);
        assert_eq!((m.x, m.y, m.en, m.boy, m.yatay_cevir, m.dikey_cevir), (-50, 0, 50, 80, true, false));
        // Döndürülmüş nesnede isabet.
        let mut d = Nesne::yeni(Tur::Sekil("rect".into()), 0, 0, 200, 20);
        d.don = 90.0;
        assert!(icinde(&d, 100.0, 90.0, 0.0));
        assert!(!icinde(&d, 10.0, 10.0, 0.0));
    }
}
