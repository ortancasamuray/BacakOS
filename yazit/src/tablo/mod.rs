//! Hesap Tablosu bölümü: kitabın durumu ve arayüz bağlantısı.
//!
//! Slint tarafı `ui/tablo.slint` içindeki `Tablo` global'idir. Izgara içerik
//! koordinatlarında (yakınlık uygulanmış piksel) çizilir; Rust yalnız görünür
//! pencereyi (yarım ekran payıyla) modele koyar.

pub mod csv;
pub mod formul;
pub mod gorunus;
pub mod hesap;
pub mod katman;
pub mod kosul;
pub mod model;
mod adlar;
mod baski;
mod bul;
mod dogrulama;
mod hedef;
mod mini;
mod nesne;
pub mod ods;
pub mod pivot;
mod yorum;
pub use nesne::resim_ekle_yoldan;
mod suzgec;
pub mod takvim;
pub mod xlsx;

use bacak_sdk::dil::{tr, trf};
use std::cell::RefCell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use slint::platform::Key;
use slint::{Color, ComponentHandle, ModelRc, SharedString, VecModel};

use crate::{HtBaslik, HtHucre, HtIslev, HtKatman, HtKutu, HtResim, HtSekme, Tablo, Uygulama};
use model::{sutun_adi, Adres, Aralik, Deger, Dikey, Hucre, Icerik, Kenar, Kenarlar, Kitap, Sayfa, Stil, Yatay, AZAMI_SATIR, AZAMI_SUTUN, SATIR_BOYU, SUTUN_ENI};

/// Şeritteki renkler (ui/tablo.slint TabloRenk ile aynı sıra).
const RENKLER: [u32; 24] = [
    0x000000, 0xffffff, 0xc00000, 0xff0000, 0xffc000, 0xffff00, 0x92d050, 0x00b050, 0x00b0f0, 0x0070c0, 0x002060, 0x7030a0, 0x595959, 0xd9d9d9, 0xf4b183, 0xf8cbad, 0xffe699, 0xfff2cc,
    0xc5e0b4, 0xe2efda, 0xbdd7ee, 0xddebf7, 0xb4c7e7, 0xe4dfec,
];

const YAKINLIKLAR: [f32; 9] = [0.5, 0.75, 1.0, 1.25, 1.5, 1.75, 2.0, 2.5, 3.0];

#[derive(Clone)]
struct Anlik {
    kitap: Kitap,
    imlec: Adres,
    uc: Adres,
}

struct Duzen {
    /// Formüle dokunarak eklenen son başvurunun metindeki bayt aralığı.
    basv: Option<(usize, usize)>,
    basv_bas: Option<Adres>,
}

struct Pano {
    metin: String,
    sayfa: usize,
    aralik: Aralik,
    hucreler: Vec<(u32, u32, Hucre)>,
    stiller: Vec<Stil>,
    kes: bool,
}

#[derive(PartialEq)]
enum Surukleme {
    Yok,
    Secim { surdu: bool, yeniden: bool },
    Basv,
    /// Eklenen çizimi taşıma: (sıra, başlangıç noktası, başlangıç çapası, geri kaydı alındı mı).
    Cizim(usize, (f32, f32), model::Capa, bool),
}

struct Hal {
    kitap: Kitap,
    yol: Option<PathBuf>,
    degisik: bool,
    imlec: Adres,
    uc: Adres,
    yakinlik: f32,
    gorunum: (f32, f32, f32, f32),
    /// Modeldeki satır ve sütun aralığı (dahil).
    pencere: (u32, u32, u32, u32),
    satir_say: u32,
    sutun_say: u32,
    geri: Vec<Anlik>,
    ileri: Vec<Anlik>,
    duzen: Option<Duzen>,
    pano: Option<Pano>,
    surukleme: Surukleme,
    boyut_kaydedildi: bool,
    /// Çizilmiş çizimler: (sayfa, çizim, en, boy) → resim.
    cizim_resimleri: HashMap<(usize, usize, u32, u32), slint::Image>,
    /// Seçili (eklenmiş) çizim.
    secili_cizim: Option<usize>,
}

thread_local! {
    static HAL: RefCell<Option<Hal>> = const { RefCell::new(None) };
}

fn hal<R>(f: impl FnOnce(&mut Hal) -> R) -> R {
    HAL.with(|h| f(h.borrow_mut().as_mut().expect("tablo kurulmadı")))
}

fn t(ui: &Uygulama) -> Tablo<'_> {
    ui.global::<Tablo>()
}

fn renk(r: u32) -> Color {
    Color::from_rgb_u8((r >> 16) as u8, (r >> 8) as u8, r as u8)
}

fn model<T: Clone + 'static>(v: Vec<T>) -> ModelRc<T> {
    ModelRc::new(VecModel::from(v))
}

// ---------------------------------------------------------------- geometri

impl Hal {
    fn sayfa(&self) -> &Sayfa {
        &self.kitap.sayfalar[self.kitap.etkin]
    }

    fn sayfa_mut(&mut self) -> &mut Sayfa {
        let e = self.kitap.etkin;
        &mut self.kitap.sayfalar[e]
    }

    /// Seçim (birleşik hücreleri tamamen kapsayacak biçimde genişletilmiş).
    fn secim(&self) -> Aralik {
        let mut a = Aralik::iki(self.imlec, self.uc);
        let s = self.sayfa();
        loop {
            let mut b = a;
            for m in &s.birlesik {
                if m.kesisir(&b) {
                    b = Aralik::iki(Adres::yeni(b.bas.satir.min(m.bas.satir), b.bas.sutun.min(m.bas.sutun)), Adres::yeni(b.son.satir.max(m.son.satir), b.son.sutun.max(m.son.sutun)));
                }
            }
            if b == a {
                return a;
            }
            a = b;
        }
    }

    /// İşlem yapılacak aralık: bütün satır/sütun seçiminde kullanılan alana kırpılır.
    fn islem_araligi(&self) -> Aralik {
        let mut a = self.secim();
        let alan = a.satir_sayisi() as u64 * a.sutun_sayisi() as u64;
        if alan > 200_000 {
            let k = self.sayfa().kullanilan().unwrap_or_default();
            a.son.satir = a.son.satir.min(k.satir.max(a.bas.satir));
            a.son.sutun = a.son.sutun.min(k.sutun.max(a.bas.sutun));
        }
        a
    }

    /// Aralığın içerik pikseli kutusu. Dondurulmuş satır/sütundaki kenar görünüme
    /// sabitlenir (bölme kaydırılmaz).
    fn kutu(&self, a: Aralik) -> (f32, f32, f32, f32) {
        let s = self.sayfa();
        let o = self.yakinlik;
        let x = s.sutun_x(a.bas.sutun);
        let y = s.satir_y(a.bas.satir);
        let (mut x0, mut y0) = (x * o, y * o);
        let (mut x1, mut y1) = (s.sutun_x(a.son.sutun + 1) * o, s.satir_y(a.son.satir + 1) * o);
        let (dy, dx) = s.donuk;
        let (gx, gy) = (self.gorunum.0, self.gorunum.1);
        let (fw, fh) = (s.sutun_x(dx) * o, s.satir_y(dy) * o);
        if a.bas.sutun < dx {
            x0 += gx;
            x1 = if a.son.sutun < dx { x1 + gx } else { x1.max(gx + fw) };
        }
        if a.bas.satir < dy {
            y0 += gy;
            y1 = if a.son.satir < dy { y1 + gy } else { y1.max(gy + fh) };
        }
        (x0, y0, x1 - x0, y1 - y0)
    }

    /// Dondurulmuş bölmelerin boyu (içerik pikseli): (en, boy).
    fn donuk_boyu(&self) -> (f32, f32) {
        let s = self.sayfa();
        (s.sutun_x(s.donuk.1) * self.yakinlik, s.satir_y(s.donuk.0) * self.yakinlik)
    }

    /// İçerik koordinatındaki hücre (birleşikse sol üst köşesi).
    fn hucre_at(&self, x: f32, y: f32) -> Adres {
        let s = self.sayfa();
        let (fw, fh) = self.donuk_boyu();
        let (gx, gy) = (self.gorunum.0, self.gorunum.1);
        // Dondurulmuş bölmeye dokunuş: görünüme göre konum.
        let x = if fw > 0.0 && x - gx < fw { x - gx } else { x };
        let y = if fh > 0.0 && y - gy < fh { y - gy } else { y };
        let a = Adres::yeni(s.y_satir(y / self.yakinlik), s.x_sutun(x / self.yakinlik));
        s.birlesik_aralik(a).map_or(a, |m| m.bas)
    }

    fn geri_kaydet(&mut self) {
        self.geri.push(Anlik { kitap: self.kitap.clone(), imlec: self.imlec, uc: self.uc });
        if self.geri.len() > 100 {
            self.geri.remove(0);
        }
        self.ileri.clear();
    }

    fn yeni_stil(&mut self, a: Adres, f: &dyn Fn(&mut Stil)) {
        let s = self.kitap.etkin;
        let eski = self.kitap.sayfalar[s].hucre(a).cloned().unwrap_or_default();
        let mut st = self.kitap.stil(eski.stil).clone();
        f(&mut st);
        let i = self.kitap.stil_ekle(st);
        self.kitap.sayfalar[s].koy(a, Hucre { icerik: eski.icerik, stil: i });
    }

    fn stil_uygula(&mut self, f: &dyn Fn(&mut Stil)) {
        let a = self.islem_araligi();
        for h in a.hucreler() {
            self.yeni_stil(h, f);
        }
    }
}

/// Ekranda kullanılacak yazı tipi (ölçüsü uyumlu açık eşdeğerler).
fn ekran_ailesi(ad: Option<&str>) -> &str {
    match ad.map(str::to_lowercase).as_deref() {
        None | Some("calibri") | Some("calibri light") => "Carlito",
        Some("cambria") => "Caladea",
        Some("arial") | Some("helvetica") | Some("tahoma") | Some("verdana") | Some("segoe ui") => "Liberation Sans",
        Some("times new roman") | Some("times") => "Liberation Serif",
        Some("courier new") | Some("courier") | Some("consolas") => "Liberation Mono",
        Some("arial narrow") => "Liberation Sans Narrow",
        _ => ad.unwrap_or(""),
    }
}

/// Bir katmanın (ana alan ya da dondurulmuş bölme) çizim verisi; konumlar içerik pikseli.
struct KatmanVeri {
    hucreler: Vec<HtHucre>,
    dolgular: Vec<HtKutu>,
    desenler: Vec<HtResim>,
    kenarlar: Vec<HtKutu>,
    cizimler: Vec<HtResim>,
    dikey: Vec<f32>,
    yatay: Vec<f32>,
    pk: (f32, f32, f32, f32),
}

impl KatmanVeri {
    fn slint(self) -> HtKatman {
        HtKatman {
            hucreler: model(self.hucreler),
            dolgular: model(self.dolgular),
            desenler: model(self.desenler),
            kenarlar: model(self.kenarlar),
            cizimler: model(self.cizimler),
            dikey: model(self.dikey),
            yatay: model(self.yatay),
            px: self.pk.0,
            py: self.pk.1,
            pw: self.pk.2,
            ph: self.pk.3,
        }
    }
}

type CizimOnbellegi = HashMap<(usize, usize, u32, u32), slint::Image>;

/// Satır r0..=r1, sütun c0..=c1 penceresinin katmanını üretir.
fn katman_uret(kitap: &Kitap, si: usize, o: f32, (r0, r1, c0, c1): (u32, u32, u32, u32), onbellek: &mut CizimOnbellegi) -> KatmanVeri {
    let s = &kitap.sayfalar[si];
    let mut xs = Vec::with_capacity((c1 - c0 + 2) as usize);
    let mut xx = s.sutun_x(c0);
    for c in c0..=c1 + 1 {
        xs.push(xx * o);
        xx += s.sutun_eni(c);
    }
    let mut ys = Vec::with_capacity((r1 - r0 + 2) as usize);
    let mut yy = s.satir_y(r0);
    for r in r0..=r1 + 1 {
        ys.push(yy * o);
        yy += s.satir_boyu(r);
    }
    let px = |c: u32| -> f32 { if c >= c0 && c <= c1 + 1 { xs[(c - c0) as usize] } else { s.sutun_x(c) * o } };
    let py = |r: u32| -> f32 { if r >= r0 && r <= r1 + 1 { ys[(r - r0) as usize] } else { s.satir_y(r) * o } };
    let mut hucreler = Vec::new();
    let mut dolgular = Vec::new();
    let mut desenler = Vec::new();
    let mut kenarlar = Vec::new();
    let mut egik_yazilar: Vec<HtResim> = Vec::new();
    let kosullar = (!s.kosullu.is_empty()).then(|| kosul::Kosullar::yeni(kitap, si));
    let pencere = Aralik::iki(Adres::yeni(r0, c0), Adres::yeni(r1, c1));
    let kenar = |k: Option<Kenar>, x: f32, y: f32, w: f32, h: f32, v: &mut Vec<HtKutu>| {
        if let Some(k) = k {
            let t = k.kalinlik as f32;
            let (x, y, w, h) = if w == 0.0 { (x - (t / 2.0).floor(), y, t, h + 1.0) } else { (x, y - (t / 2.0).floor(), w + 1.0, t) };
            v.push(HtKutu { x, y, w, h, renk: renk(k.renk) });
        }
    };
    let dolgu_koy = |st: &Stil, ek: Option<u32>, x: f32, y: f32, w: f32, hh: f32, dolgular: &mut Vec<HtKutu>, desenler: &mut Vec<HtResim>| -> bool {
        if let Some(d) = ek {
            dolgular.push(HtKutu { x, y, w, h: hh, renk: renk(d) });
            return true;
        }
        if let Some(od) = &st.ozel_dolgu {
            let (resim, doseme) = katman::dolgu(od, w, hh);
            desenler.push(HtResim { x, y, w, h: hh, resim, doseme });
            return true;
        }
        if let Some(d) = st.dolgu {
            dolgular.push(HtKutu { x, y, w, h: hh, renk: renk(d) });
            return true;
        }
        false
    };
    // Satır/sütun biçemli boş hücreler: aynı biçemli ardışıklar tek kutu.
    if !s.sutun_stil.is_empty() || !s.satir_stil.is_empty() {
        for r in r0..=r1 {
            if s.satir_boyu(r) <= 0.0 {
                continue;
            }
            let mut c = c0;
            while c <= c1 {
                let a = Adres::yeni(r, c);
                if s.hucreler.contains_key(&a) || s.birlesik_aralik(a).is_some() {
                    c += 1;
                    continue;
                }
                let st_i = s.bos_stil(a);
                let mut son = c;
                while son < c1 {
                    let b = Adres::yeni(r, son + 1);
                    if s.hucreler.contains_key(&b) || s.birlesik_aralik(b).is_some() || s.bos_stil(b) != st_i {
                        break;
                    }
                    son += 1;
                }
                if st_i != 0 {
                    let st = kitap.stil(st_i);
                    let (hx, hy, hw, hh) = (px(c), py(r), px(son + 1) - px(c), py(r + 1) - py(r));
                    if st.ozel_dolgu.is_some() {
                        // Desen her hücreye ayrı (degrade hücre boyunca).
                        for cc in c..=son {
                            if matches!(st.ozel_dolgu, Some(model::OzelDolgu::Desen { .. })) {
                                dolgu_koy(st, None, hx, hy, hw, hh, &mut dolgular, &mut desenler);
                                break;
                            }
                            dolgu_koy(st, None, px(cc), hy, px(cc + 1) - px(cc), hh, &mut dolgular, &mut desenler);
                        }
                    } else {
                        dolgu_koy(st, None, hx, hy, hw, hh, &mut dolgular, &mut desenler);
                    }
                    if st.kenar != Kenarlar::default() {
                        for cc in c..=son {
                            let (x0, w0) = (px(cc), px(cc + 1) - px(cc));
                            kenar(st.kenar.sol, x0, hy, 0.0, hh, &mut kenarlar);
                            kenar(st.kenar.sag, x0 + w0, hy, 0.0, hh, &mut kenarlar);
                            kenar(st.kenar.ust, x0, hy, w0, 0.0, &mut kenarlar);
                            kenar(st.kenar.alt, x0, hy + hh, w0, 0.0, &mut kenarlar);
                        }
                    }
                }
                c = son + 1;
            }
        }
    }
    // Çizilecek hücreler: penceredeki dolu hücreler + penceriyle kesişen birleşiklerin köşesi.
    let mut adresler: Vec<Adres> = Vec::new();
    let alan = (r1 - r0 + 1) as usize * (c1 - c0 + 1) as usize;
    if alan <= s.hucreler.len() * 2 {
        for a in pencere.hucreler() {
            if s.hucreler.contains_key(&a) {
                adresler.push(a);
            }
        }
    } else {
        adresler.extend(s.hucreler.keys().copied().filter(|a| pencere.icinde(*a)));
    }
    for m in &s.birlesik {
        if m.kesisir(&pencere) && !adresler.contains(&m.bas) {
            adresler.push(m.bas);
        }
    }
    let bos_mu = |a: Adres| s.hucre(a).is_none_or(|h| matches!(h.icerik, Icerik::Bos)) && s.birlesik_aralik(a).is_none();
    // Yorum işaretleri (sağ üst köşede kırmızı üçgen).
    for a in s.yorumlar.keys().filter(|a| pencere.icinde(**a)) {
        let ar = s.birlesik_aralik(*a).unwrap_or(Aralik::tek(*a));
        let (hx, hy) = (px(ar.son.sutun + 1), py(ar.bas.satir));
        let b = 7.0 * o;
        desenler.push(HtResim { x: hx - b, y: hy + 1.0, w: b, h: b, resim: yorum::isaret(b), doseme: false });
    }
    // Mini grafikler: dolgunun üstünde, yazının altında.
    for g in &s.mini {
        for m in g.ogeler.iter().filter(|m| pencere.icinde(m.konum)) {
            let ar = s.birlesik_aralik(m.konum).unwrap_or(Aralik::tek(m.konum));
            let (hx, hy) = (px(ar.bas.sutun), py(ar.bas.satir));
            let (hw, hh) = (px(ar.son.sutun + 1) - hx, py(ar.son.satir + 1) - hy);
            if let Some(resim) = mini::resim(g, &mini::degerler(kitap, si, m), hw, hh, o) {
                desenler.push(HtResim { x: hx, y: hy, w: hw, h: hh, resim, doseme: false });
            }
        }
    }
    for a in adresler {
        let birlesik = s.birlesik_aralik(a);
        if birlesik.is_some_and(|m| m.bas != a) {
            continue;
        }
        let ar = birlesik.unwrap_or(Aralik::tek(a));
        let (hx, hy) = (px(ar.bas.sutun), py(ar.bas.satir));
        let (hw, hh) = (px(ar.son.sutun + 1) - hx, py(ar.son.satir + 1) - hy);
        if hw <= 0.0 || hh <= 0.0 {
            continue;
        }
        let hc = s.hucre(a).cloned().unwrap_or_else(|| Hucre { icerik: Icerik::Bos, stil: s.bos_stil(a) });
        let st = kitap.stil(hc.stil);
        let fark = kosullar.as_ref().and_then(|k| k.fark(a));
        if !dolgu_koy(st, fark.as_ref().and_then(|f| f.dolgu), hx, hy, hw, hh, &mut dolgular, &mut desenler) && birlesik.is_some() {
            dolgular.push(HtKutu { x: hx + 1.0, y: hy + 1.0, w: hw - 1.0, h: hh - 1.0, renk: renk(0xffffff) });
        }
        kenar(st.kenar.sol, hx, hy, 0.0, hh, &mut kenarlar);
        kenar(st.kenar.sag, hx + hw, hy, 0.0, hh, &mut kenarlar);
        kenar(st.kenar.ust, hx, hy, hw, 0.0, &mut kenarlar);
        kenar(st.kenar.alt, hx, hy + hh, hw, 0.0, &mut kenarlar);
        // Veri çubuğu: dolgunun üstünde, yazının altında.
        if let Some((b0, b1, r)) = kosullar.as_ref().and_then(|k| k.cubuk(a)) {
            let ic = (hw - 2.0 * o).max(0.0);
            let (bx, bw, by, bh) = (hx + o + b0 * ic, (b1 - b0) * ic, hy + 2.0 * o, (hh - 4.0 * o).max(1.0));
            if bw >= 1.0 {
                desenler.push(HtResim { x: bx, y: by, w: bw, h: bh, resim: katman::veri_cubugu(r, bw, bh), doseme: false });
            }
        }
        let deger = kitap.deger(si, a);
        let sayi_kodu = fark.as_ref().and_then(|f| f.sayi.clone()).unwrap_or_else(|| st.sayi.clone());
        let g = gorunus::bicimle(&deger, &sayi_kodu);
        if g.metin.is_empty() {
            continue;
        }
        let yatay = match st.yatay {
            Yatay::Sol => 0,
            Yatay::Orta | Yatay::Iki => 1,
            Yatay::Sag => 2,
            Yatay::Genel => match deger {
                Deger::Sayi(_) => 2,
                Deger::Mantik(_) | Deger::Hata(_) => 1,
                _ => 0,
            },
        };
        let kalin = fark.as_ref().and_then(|f| f.kalin).unwrap_or(st.kalin);
        let mut boyut = st.boyut as f32 / 10.0 * 96.0 / 72.0 * o;
        let girinti = st.girinti as f32 * 3.0 * 7.0 * o;
        // Sığmayan sayı taşmaz: Genel biçimde basamak azalır, olmazsa ### (Excel gibi).
        let mut g = g;
        if let Deger::Sayi(n) = deger {
            let kaba = g.metin.chars().count() as f32 * boyut * 0.62 + 6.0 * o + girinti;
            if !st.sigdir && !st.kaydir && st.aci == 0 && kaba >= hw * 0.8 {
                let sigar = |m: &str| crate::duzen::olc(m, boyut, kalin) * 0.9 + 6.0 * o + girinti <= hw;
                if !sigar(&g.metin) {
                    let genel = sayi_kodu.trim().is_empty() || sayi_kodu.eq_ignore_ascii_case("general");
                    g.metin = genel.then(|| gorunus::genel_sigan(n, sigar)).flatten().unwrap_or_else(|| {
                        let mut m = "#".repeat(((hw - 6.0 * o) / (boyut * 0.55)).max(1.0) as usize);
                        while m.len() > 1 && !sigar(&m) {
                            m.pop();
                        }
                        m
                    });
                }
            }
        }
        let karakter = g.metin.chars().count() as f32;
        let tahmini = |boyut: f32| {
            // Kısa metinde kaba tahmin yeter; sığmayabilecekse ölçülür.
            let kaba = karakter * boyut * 0.62;
            if kaba + 6.0 * o + girinti < hw * 0.8 {
                kaba * 0.85 + 6.0 * o + girinti
            } else {
                crate::duzen::olc(&g.metin, boyut, kalin) * 0.9 + 6.0 * o + girinti
            }
        };
        // Sığdır: metin hücreye sığana dek küçülür.
        if st.sigdir && !st.kaydir && tahmini(boyut) > hw {
            let olcum = tahmini(boyut);
            boyut = (boyut * (hw / olcum)).max(4.0 * o);
        }
        // Taşan metin boş komşu hücrelere uzar.
        let (mut x0, mut x1) = (hx, hx + hw);
        if birlesik.is_none() && !st.kaydir && !st.sigdir && matches!(deger, Deger::Metin(_)) {
            let tahmini = tahmini(boyut);
            if yatay == 0 && tahmini > hw {
                let mut c = a.sutun + 1;
                while c < AZAMI_SUTUN && x1 - hx < tahmini && c <= a.sutun + 30 && bos_mu(Adres::yeni(a.satir, c)) {
                    x1 = px(c + 1);
                    c += 1;
                }
            } else if yatay == 2 && tahmini > hw {
                let mut c = a.sutun;
                while c > 0 && x1 - x0 < tahmini && c + 30 > a.sutun && bos_mu(Adres::yeni(a.satir, c - 1)) {
                    c -= 1;
                    x0 = px(c);
                }
            } else if yatay == 1 && tahmini > hw {
                let pay = (tahmini - hw) / 2.0;
                let mut c = a.sutun;
                while c > 0 && hx - x0 < pay && c + 15 > a.sutun && bos_mu(Adres::yeni(a.satir, c - 1)) {
                    c -= 1;
                    x0 = px(c);
                }
                let mut c = a.sutun + 1;
                while c < AZAMI_SUTUN && x1 - (hx + hw) < pay && c <= a.sutun + 15 && bos_mu(Adres::yeni(a.satir, c)) {
                    x1 = px(c + 1);
                    c += 1;
                }
                // Ortalı taşma iki yana eşit: kısa kalan yan kadar.
                let (sol, sag) = (hx - x0, x1 - hx - hw);
                let m = sol.min(sag);
                x0 = hx - m;
                x1 = hx + hw + m;
            }
        }
        let yazi_rengi = fark.as_ref().and_then(|f| f.renk).or(g.renk).or(st.renk).unwrap_or(0);
        let italik = fark.as_ref().and_then(|f| f.italik).unwrap_or(st.italik);
        let alti = fark.as_ref().and_then(|f| f.alti).unwrap_or(st.alti);
        let ustu = fark.as_ref().and_then(|f| f.ustu).unwrap_or(st.ustu);
        let aile = ekran_ailesi(st.aile.as_deref());
        let mut metin = g.metin;
        let mut yatay = yatay;
        if st.aci == 255 {
            // Dikey yığılı: harfler alt alta, ortalı.
            metin = metin.chars().map(String::from).collect::<Vec<_>>().join("\n");
            yatay = 1;
            x0 = hx;
            x1 = hx + hw;
        } else if st.aci != 0 {
            let bit = u8::from(kalin) | u8::from(italik) << 1 | u8::from(alti) << 2 | u8::from(ustu) << 3;
            if let Some((resim, w, h)) = katman::egik_yazi(&metin, boyut, yazi_rengi, bit, st.aci, aile) {
                let p = 3.0 * o;
                let x = match yatay {
                    0 => hx + p + girinti,
                    1 => hx + (hw - w) / 2.0,
                    _ => hx + hw - p - w,
                };
                let y = match st.dikey {
                    Dikey::Ust => hy + p,
                    Dikey::Orta => hy + (hh - h) / 2.0,
                    Dikey::Alt => hy + hh - p - h,
                };
                egik_yazilar.push(HtResim { x, y, w, h, resim, doseme: false });
            }
            continue;
        }
        hucreler.push(HtHucre {
            x: x0,
            y: hy,
            w: x1 - x0,
            h: hh,
            metin: metin.into(),
            renk: renk(yazi_rengi),
            kalin,
            italik,
            alti,
            ustu,
            boyut,
            aile: aile.into(),
            yatay,
            dikey: match st.dikey {
                Dikey::Ust => 0,
                Dikey::Orta => 1,
                Dikey::Alt => 2,
            },
            kaydir: st.kaydir,
            girinti,
        });
    }
    // Çizimler: görünüm penceresiyle kesişenler.
    let (wx0, wy0, wx1, wy1) = (xs[0], ys[0], xs[xs.len() - 1], ys[ys.len() - 1]);
    // Eğik yazılar hücre yazısı katmanında; çizimler onların üstünde.
    let mut cizim_listesi = egik_yazilar;
    const PAY: f32 = 6.0;
    for (i, c) in s.cizimler.iter().enumerate() {
        let (cx, cy, cw, ch) = s.capa_kutusu(&c.capa);
        let (cx, cy, cw, ch) = (cx * o, cy * o, cw * o, ch * o);
        if cw < 1.0 || ch < 1.0 || cx > wx1 || cy > wy1 || cx + cw < wx0 || cy + ch < wy0 {
            continue;
        }
        let (pay_x, pay_y) = katman::pay(c, cw, ch, PAY * o);
        let anahtar = (si, i, cw.round() as u32, ch.round() as u32);
        let resim = match onbellek.get(&anahtar) {
            Some(r) => Some(r.clone()),
            None => {
                let r = katman::cizim(c, cw, ch, (pay_x, pay_y));
                if let Some(r) = &r {
                    onbellek.insert(anahtar, r.clone());
                }
                r
            }
        };
        if let Some(resim) = resim {
            cizim_listesi.push(HtResim { x: cx - pay_x, y: cy - pay_y, w: cw + 2.0 * pay_x, h: ch + 2.0 * pay_y, resim, doseme: false });
        }
    }
    let pk = (xs[0], ys[0], xs[xs.len() - 1] - xs[0], ys[ys.len() - 1] - ys[0]);
    KatmanVeri { hucreler, dolgular, desenler, kenarlar, cizimler: cizim_listesi, dikey: xs, yatay: ys, pk }
}

/// Görünür pencereyi yeniden hesaplar ve modeli doldurur.
fn ciz(ui: &Uygulama) {
    let (ana, ust, sol, kose, donuk, en, boy) = hal(|h| {
        let (x, y, w, gh) = h.gorunum;
        let o = h.yakinlik;
        let s = h.sayfa();
        let k = s.kullanilan().unwrap_or_default();
        // İçerik boyu: kullanılan alan + pay, görünüm ilerledikçe büyür.
        let ys_ = s.y_satir((y + gh * 3.0) / o) + 1;
        let xs_ = s.x_sutun((x + w * 3.0) / o) + 1;
        h.satir_say = h.satir_say.max(k.satir + 60).max(ys_).min(AZAMI_SATIR);
        h.sutun_say = h.sutun_say.max(k.sutun + 20).max(xs_).min(AZAMI_SUTUN);
        let s = h.sayfa();
        let r0 = s.y_satir(((y - gh * 0.5) / o).max(0.0));
        let r1 = s.y_satir((y + gh * 1.5) / o).min(h.satir_say - 1);
        let c0 = s.x_sutun(((x - w * 0.5) / o).max(0.0));
        let c1 = s.x_sutun((x + w * 1.5) / o).min(h.sutun_say - 1);
        h.pencere = (r0, r1, c0, c1);
        let si = h.kitap.etkin;
        if h.cizim_resimleri.len() > 400 {
            h.cizim_resimleri.clear();
        }
        let ana = katman_uret(&h.kitap, si, o, (r0, r1, c0, c1), &mut h.cizim_resimleri);
        let (dy, dx) = h.sayfa().donuk;
        let ust = (dy > 0).then(|| katman_uret(&h.kitap, si, o, (0, dy - 1, c0, c1), &mut h.cizim_resimleri));
        let sol = (dx > 0).then(|| katman_uret(&h.kitap, si, o, (r0, r1, 0, dx - 1), &mut h.cizim_resimleri));
        let kose = (dy > 0 && dx > 0).then(|| katman_uret(&h.kitap, si, o, (0, dy - 1, 0, dx - 1), &mut h.cizim_resimleri));
        let s = h.sayfa();
        let donuk = (s.sutun_x(dx) * o, s.satir_y(dy) * o);
        let en = s.sutun_x(h.sutun_say) * o;
        let boy = s.satir_y(h.satir_say) * o;
        (ana, ust, sol, kose, donuk, en, boy)
    });
    let g = t(ui);
    g.set_icerik_en(en);
    g.set_icerik_boy(boy);
    g.set_ana(ana.slint());
    let bos = || HtKatman::default();
    g.set_ust(ust.map_or_else(bos, KatmanVeri::slint));
    g.set_sol(sol.map_or_else(bos, KatmanVeri::slint));
    g.set_kose(kose.map_or_else(bos, KatmanVeri::slint));
    g.set_donuk_w(donuk.0);
    g.set_donuk_h(donuk.1);
    secimi_goster(ui);
}

fn secimi_goster(ui: &Uygulama) {
    let g = t(ui);
    let duzende = hal(|h| h.duzen.is_some());
    let (sec, etkin, tek, sutunlar, satirlar, ad, girdi, st, birlesik, ozet, pano) = hal(|h| {
        let sec = h.secim();
        let etkin_ar = h.sayfa().birlesik_aralik(h.imlec).unwrap_or(Aralik::tek(h.imlec));
        let (r0, r1, c0, c1) = h.pencere;
        let s = h.sayfa();
        let o = h.yakinlik;
        let (dy, dx) = s.donuk;
        let mut sutunlar = Vec::new();
        let mut x = s.sutun_x(c0) * o;
        for c in c0..=c1 {
            let w = s.sutun_eni(c) * o;
            if c >= dx && w > 0.0 {
                sutunlar.push(HtBaslik { konum: x, boy: w, ad: sutun_adi(c).into(), secili: (sec.bas.sutun..=sec.son.sutun).contains(&c), sabit: false });
            }
            x += w;
        }
        // Dondurulmuş sütunların başlıkları görünüme sabit, en üstte.
        let mut x = 0.0;
        for c in 0..dx {
            let w = s.sutun_eni(c) * o;
            sutunlar.push(HtBaslik { konum: x, boy: w, ad: sutun_adi(c).into(), secili: (sec.bas.sutun..=sec.son.sutun).contains(&c), sabit: true });
            x += w;
        }
        let mut satirlar = Vec::new();
        let mut y = s.satir_y(r0) * o;
        for r in r0..=r1 {
            let w = s.satir_boyu(r) * o;
            if r >= dy && w > 0.0 {
                satirlar.push(HtBaslik { konum: y, boy: w, ad: (r + 1).to_string().into(), secili: (sec.bas.satir..=sec.son.satir).contains(&r), sabit: false });
            }
            y += w;
        }
        let mut y = 0.0;
        for r in 0..dy {
            let w = s.satir_boyu(r) * o;
            satirlar.push(HtBaslik { konum: y, boy: w, ad: (r + 1).to_string().into(), secili: (sec.bas.satir..=sec.son.satir).contains(&r), sabit: true });
            y += w;
        }
        let ad = if sec == etkin_ar {
            h.imlec.a1()
        } else if sec.bas.satir == 0 && sec.son.satir == AZAMI_SATIR - 1 {
            format!("{}:{}", sutun_adi(sec.bas.sutun), sutun_adi(sec.son.sutun))
        } else if sec.bas.sutun == 0 && sec.son.sutun == AZAMI_SUTUN - 1 {
            format!("{}:{}", sec.bas.satir + 1, sec.son.satir + 1)
        } else {
            sec.a1()
        };
        let hc = s.hucre(h.imlec).cloned().unwrap_or_default();
        let st = h.kitap.stil(hc.stil).clone();
        let girdi = gorunus::girdi_metni(&hc.icerik, &st.sayi);
        // Özet: çok hücreli seçimde sayıların toplamı, ortalaması.
        let mut ozet = String::new();
        if sec != etkin_ar {
            let (mut n, mut dolu, mut top) = (0usize, 0usize, 0.0f64);
            let alan = sec.satir_sayisi() as u64 * sec.sutun_sayisi() as u64;
            let mut say = |a: &Adres| {
                if let Some(x) = s.hucre(*a) {
                    if !matches!(x.icerik, Icerik::Bos) {
                        dolu += 1;
                    }
                    if let Deger::Sayi(v) = h.kitap.deger(h.kitap.etkin, *a) {
                        n += 1;
                        top += v;
                    }
                }
            };
            if alan <= s.hucreler.len() as u64 * 2 {
                for a in sec.hucreler() {
                    say(&a);
                }
            } else {
                for a in s.hucreler.keys().filter(|a| sec.icinde(**a)) {
                    say(a);
                }
            }
            if n > 0 {
                ozet = trf("Ortalama: {}    Sayı: {}    Toplam: {}", &[&(gorunus::genel(top / n as f64)), &dolu, &gorunus::genel(top)]);
            } else if dolu > 0 {
                ozet = trf("Sayı: {}", &[&dolu]);
            }
        }
        let pano = h.pano.as_ref().filter(|p| p.sayfa == h.kitap.etkin).map(|p| {
            let (x, y, w, hh) = h.kutu(p.aralik);
            HtKutu { x, y, w, h: hh, renk: if p.kes { renk(0xe07b00) } else { renk(0x1f7ae0) } }
        });
        let birlesik = s.birlesik_aralik(h.imlec).is_some();
        (h.kutu(sec), h.kutu(etkin_ar), sec == etkin_ar, sutunlar, satirlar, ad, girdi, st, birlesik, ozet, pano)
    });
    g.set_sec_x(sec.0);
    g.set_sec_y(sec.1);
    g.set_sec_w(sec.2);
    g.set_sec_h(sec.3);
    g.set_etkin_x(etkin.0);
    g.set_etkin_y(etkin.1);
    g.set_etkin_w(etkin.2);
    g.set_etkin_h(etkin.3);
    g.set_tek_hucre(tek);
    g.set_sutunlar(model(sutunlar));
    g.set_satirlar(model(satirlar));
    g.set_ad_kutusu(hal(|h| adlar::secim_adi(h)).unwrap_or(ad).into());
    if !duzende {
        g.set_duzen_metni(girdi.into());
    }
    g.set_b_kalin(st.kalin);
    g.set_b_italik(st.italik);
    g.set_b_alti(st.alti);
    g.set_b_ustu(st.ustu);
    g.set_b_kaydir(st.kaydir);
    g.set_b_birlesik(birlesik);
    g.set_b_yatay(match st.yatay {
        Yatay::Genel => 0,
        Yatay::Sol => 1,
        Yatay::Orta | Yatay::Iki => 2,
        Yatay::Sag => 3,
    });
    g.set_b_boyut(formul::sayi_yaz(st.boyut as f64 / 10.0, true).into());
    g.set_b_sayi(sayi_bicimi_adi(&st.sayi).into());
    g.set_b_renk(st.renk.map_or(Color::from_argb_u8(0, 0, 0, 0), renk));
    g.set_b_dolgu(st.dolgu.map_or(Color::from_argb_u8(0, 0, 0, 0), renk));
    g.set_ozet(ozet.into());
    g.set_pano_kutu(pano.unwrap_or(HtKutu { x: 0.0, y: 0.0, w: 0.0, h: 0.0, renk: Color::default() }));
    // Doğrulama listesi düğmesi
    let liste = hal(|h| liste_degerleri(h));
    let bos = HtKutu { x: 0.0, y: 0.0, w: 0.0, h: 0.0, renk: Color::default() };
    match liste {
        Some(v) if tek => {
            let o = hal(|h| h.yakinlik);
            let k = (etkin.3).clamp(18.0 * o, 30.0 * o);
            g.set_liste_dugme(HtKutu { x: etkin.0 + etkin.2 + 1.0, y: etkin.1 + etkin.3 - k, w: k, h: k, renk: Color::default() });
            g.set_liste(model(v.iter().map(|d| SharedString::from(gorunus::bicimle(d, "").metin)).collect()));
        }
        _ => {
            g.set_liste_dugme(bos);
            g.set_liste(model(Vec::new()));
        }
    }
    g.set_suzgec_dugmeler(model(hal(|h| suzgec::dugmeler(h))));
    g.set_cizim_secim(hal(|h| nesne::secim_kutusu(h)));
    baski::goster(ui);
    dogrulama::goster(ui);
    bul::goster(ui);
    yorum::goster(ui);
}

/// Etkin hücrenin doğrulama listesi (açılır listesi olan bir "list" kuralı varsa).
fn liste_degerleri(h: &Hal) -> Option<Vec<Deger>> {
    let s = h.sayfa();
    let a = h.imlec;
    let d = s.dogrulama.iter().find(|d| &*d.tur == "list" && d.acilir && d.araliklar.iter().any(|r| r.icinde(a)))?;
    let v = dogrulama::liste(&h.kitap, h.kitap.etkin, d, a);
    (!v.is_empty()).then_some(v)
}

fn liste_sec(ui: &Uygulama, i: usize) {
    let ok = hal(|h| {
        let Some(d) = liste_degerleri(h).and_then(|v| v.into_iter().nth(i)) else { return false };
        let icerik = match d {
            Deger::Sayi(n) => Icerik::Sayi(n),
            Deger::Metin(m) => Icerik::Metin(m),
            Deger::Mantik(b) => Icerik::Mantik(b),
            Deger::Hata(e) => Icerik::Hata(e),
            Deger::Bos => Icerik::Bos,
        };
        h.geri_kaydet();
        let a = h.imlec;
        hucreye_yaz(h, a, icerik, None);
        true
    });
    if ok {
        degisti(ui);
    }
}

/// Noktadaki bağlantılı çizimin hedefi (üstteki önce).
fn cizim_baglantisi(h: &Hal, x: f32, y: f32) -> Option<Rc<str>> {
    let s = h.sayfa();
    let (x, y) = (x / h.yakinlik, y / h.yakinlik);
    s.cizimler.iter().rev().find_map(|c| {
        let (cx, cy, cw, ch) = s.capa_kutusu(&c.capa);
        (x >= cx && y >= cy && x <= cx + cw && y <= cy + ch).then(|| c.baglanti.clone()).flatten()
    })
}

/// "#Sayfa!A1" kitap içinde gider, öbürleri tarayıcıda açılır.
fn baglantiya_git(ui: &Uygulama, hedef: &str) {
    if let Some(ic) = hedef.strip_prefix('#') {
        ad_git(ui, ic);
    } else if hedef.starts_with("http://") || hedef.starts_with("https://") || hedef.starts_with("mailto:") {
        if let Err(e) = std::process::Command::new("xdg-open").arg(hedef).spawn() {
            crate::bildir(ui, trf("Bağlantı açılamadı: {}", &[&e]));
        }
    } else {
        crate::bildir(ui, trf("Bağlantı: {}", &[&hedef]));
    }
}

fn sayi_bicimi_adi(k: &str) -> &'static str {
    match k {
        "" | "General" => tr("Genel"),
        gorunus::SAYI | "0.00" => tr("Sayı"),
        gorunus::BINLIK | "0" => tr("Tam sayı"),
        gorunus::PARA => tr("Para"),
        "@" => tr("Metin"),
        "0.00E+00" => tr("Bilimsel"),
        gorunus::TARIH => tr("Kısa tarih"),
        UZUN_TARIH => tr("Uzun tarih"),
        gorunus::SAAT | gorunus::SAAT_SN => tr("Saat"),
        k if k.contains('%') => tr("Yüzde"),
        k if k.contains(['₺', '$', '€']) => tr("Para"),
        k if k.contains(['y', 'd']) && !k.contains(['0', '#']) => tr("Tarih"),
        _ => tr("Özel"),
    }
}

const UZUN_TARIH: &str = "d mmmm yyyy dddd";

fn sayfalari_goster(ui: &Uygulama) {
    let (adlar, sekmeler, etkin, kilavuz) = hal(|h| {
        let adlar = h.kitap.sayfalar.iter().map(|s| SharedString::from(s.ad.as_str())).collect::<Vec<_>>();
        let sekmeler = h
            .kitap
            .sayfalar
            .iter()
            .enumerate()
            .filter(|(i, s)| s.gizli == 0 || *i == h.kitap.etkin)
            .map(|(i, s)| HtSekme { ad: s.ad.as_str().into(), renk: renk(s.sekme_rengi.unwrap_or(0)), renkli: s.sekme_rengi.is_some(), sira: i as i32 })
            .collect::<Vec<_>>();
        (adlar, sekmeler, h.kitap.etkin, h.sayfa().kilavuz)
    });
    t(ui).set_sayfalar(model(adlar));
    t(ui).set_sekmeler(model(sekmeler));
    t(ui).set_etkin_sayfa(etkin as i32);
    t(ui).set_kilavuz(kilavuz);
}

/// Sayfanın açılıştaki sol üst hücresine kaydırır.
fn sol_uste_git(ui: &Uygulama) {
    let (x, y) = hal(|h| {
        let s = h.sayfa();
        let (x, y) = (s.sutun_x(s.sol_ust.sutun) * h.yakinlik, s.satir_y(s.sol_ust.satir) * h.yakinlik);
        h.gorunum.0 = x;
        h.gorunum.1 = y;
        (x, y)
    });
    ciz(ui);
    t(ui).set_kx(-x);
    t(ui).set_ky(-y);
}

/// Etkin sayfanın görünüm durumunu (kaydırma, kılavuz) sayfaya yazar.
fn gorunumu_sakla(ui: &Uygulama) {
    let kilavuz = t(ui).get_kilavuz();
    hal(|h| {
        let (x, y) = (h.gorunum.0 / h.yakinlik, h.gorunum.1 / h.yakinlik);
        let s = h.sayfa_mut();
        let a = Adres::yeni(s.y_satir(y + 0.5), s.x_sutun(x + 0.5));
        s.sol_ust = a;
        s.kilavuz = kilavuz;
    });
}

fn durumu_goster(ui: &Uygulama) {
    let (ad, degisik) = hal(|h| (h.yol.as_deref().map_or_else(|| tr("Adsız kitap").to_string(), crate::dosya::ad), h.degisik));
    t(ui).set_dosya_adi(ad.into());
    t(ui).set_degisik(degisik);
    crate::sekme::goster(ui);
}

/// Kitap değişti: yeniden hesapla, çiz, değişik işaretle.
fn degisti(ui: &Uygulama) {
    hal(|h| {
        h.kitap.sayfalar.iter().for_each(Sayfa::degisti);
        h.kitap.yeniden_hesapla();
        if nesne::grafikleri_yenile(&mut h.kitap) {
            h.cizim_resimleri.clear();
        }
        h.degisik = true;
    });
    ciz(ui);
    durumu_goster(ui);
}

/// Etkin hücre görünür alana gelsin.
fn gorunur_yap(ui: &Uygulama, a: Adres) {
    let (x, y, w, hh, gx, gy, gw, gh, fw, fh, dsut, dsat) = hal(|h| {
        let (x, y, w, hh) = h.kutu(Aralik::tek(a));
        let (gx, gy, gw, gh) = h.gorunum;
        let (fw, fh) = h.donuk_boyu();
        let (dy, dx) = h.sayfa().donuk;
        (x, y, w, hh, gx, gy, gw, gh, fw, fh, a.sutun < dx, a.satir < dy)
    });
    if gw <= 0.0 {
        return;
    }
    let mut nx = gx;
    let mut ny = gy;
    // Dondurulmuş bölmedeki hücre hep görünür; öbürleri bölmenin altında kalmamalı.
    if !dsut {
        if x < gx + fw {
            nx = (x - fw).max(0.0);
        } else if x + w > gx + gw {
            nx = (x + w - gw).min(x - fw).max(0.0);
        }
    }
    if !dsat {
        if y < gy + fh {
            ny = (y - fh).max(0.0);
        } else if y + hh > gy + gh {
            ny = (y + hh - gh).min(y - fh).max(0.0);
        }
    }
    if nx != gx || ny != gy {
        hal(|h| {
            h.gorunum.0 = nx;
            h.gorunum.1 = ny;
        });
        ciz(ui);
        t(ui).set_kx(-nx);
        t(ui).set_ky(-ny);
    }
}

fn sec(ui: &Uygulama, imlec: Adres, uc: Adres) {
    hal(|h| {
        h.imlec = imlec;
        h.uc = uc;
        let e = h.imlec;
        h.sayfa_mut().imlec = e;
    });
    gorunur_yap(ui, uc);
    secimi_goster(ui);
}

// ---------------------------------------------------------------- düzenleme

fn duzen_basla(ui: &Uygulama, giris: bool, metin: Option<String>, cubuktan: bool) {
    let (boyut, kalin, mevcut) = hal(|h| {
        h.duzen = Some(Duzen { basv: None, basv_bas: None });
        let hc = h.sayfa().hucre(h.imlec).cloned().unwrap_or_default();
        let st = h.kitap.stil(hc.stil).clone();
        (st.boyut as f32 / 10.0 * 96.0 / 72.0 * h.yakinlik, st.kalin, gorunus::girdi_metni(&hc.icerik, &st.sayi))
    });
    let g = t(ui);
    let m = metin.unwrap_or(mevcut);
    g.set_duzen_imlec(m.len() as i32);
    g.set_duzen_metni(m.into());
    g.set_duzen_boyut(boyut);
    g.set_duzen_kalin(kalin);
    g.set_giris_kipi(giris);
    g.set_cubuktan(cubuktan);
    g.set_duzenleniyor(true);
    g.set_duzen_surum(g.get_duzen_surum().wrapping_add(1));
}

/// Hücreye yazılanı içeriğe çevirir; formül hatasında ileti döner.
fn girdiyi_coz(metin: &str, metin_bicimi: bool) -> Result<(Icerik, Option<&'static str>), String> {
    if metin_bicimi && !metin.is_empty() {
        return Ok((Icerik::Metin(metin.into()), None));
    }
    if let Some(f) = metin.strip_prefix('=').filter(|f| !f.trim().is_empty()) {
        let mut m = f.to_string();
        let mut e = formul::coz(&m, true);
        // Kapanmamış parantezler tamamlanır: =TOPLA(A1:A3 → =TOPLA(A1:A3)
        while e.is_err() && m.matches('(').count() > m.matches(')').count() {
            m.push(')');
            e = formul::coz(&m, true);
        }
        let e = e.map_err(|e| trf("Formülde hata: {}", &[&e]))?;
        let bicim = match formul::dis_islev(&e) {
            Some("TODAY" | "DATE" | "EDATE") => Some(gorunus::TARIH),
            Some("NOW") => Some(gorunus::TARIH_SAAT),
            Some("TIME") => Some(gorunus::SAAT),
            _ => None,
        };
        return Ok((Icerik::Formul(Rc::new(e)), bicim));
    }
    Ok(gorunus::girdi_coz(metin))
}

/// Hücreye yazar (biçim önerisi varsa ve hücre Genel ise uygular).
fn hucreye_yaz(h: &mut Hal, a: Adres, icerik: Icerik, bicim: Option<&'static str>) {
    let s = h.kitap.etkin;
    let eski = h.kitap.sayfalar[s].hucre(a).cloned().unwrap_or_default();
    let mut stil = eski.stil;
    if let Some(b) = bicim {
        if h.kitap.stil(stil).sayi.is_empty() {
            let mut st = h.kitap.stil(stil).clone();
            st.sayi = b.into();
            stil = h.kitap.stil_ekle(st);
        }
    }
    h.kitap.sayfalar[s].koy(a, Hucre { icerik, stil });
}

/// 0 vazgeç, 1 aşağı, 2 sağ, 3 yukarı, 4 sol, 5 yerinde, 6 seçimi doldur.
fn duzen_bitir(ui: &Uygulama, yon: i32) -> bool {
    if hal(|h| h.duzen.is_none()) {
        return true;
    }
    let g = t(ui);
    if yon != 0 {
        let metin = g.get_duzen_metni().to_string();
        let metin_bicimi = hal(|h| &*h.kitap.stil(h.sayfa().hucre(h.imlec).map_or(0, |c| c.stil)).sayi == "@");
        let (icerik, bicim) = match girdiyi_coz(&metin, metin_bicimi) {
            Ok(x) => x,
            Err(e) => {
                crate::bildir(ui, e);
                return false;
            }
        };
        // Veri doğrulama (seçimi doldururken ilk hücreye göre).
        let denetim = hal(|h| {
            let si = h.kitap.etkin;
            let a = h.imlec;
            let deger = match &icerik {
                Icerik::Formul(e) => h.kitap.ifade_degeri(si, a, e),
                Icerik::Bos => Deger::Bos,
                Icerik::Sayi(n) => Deger::Sayi(*n),
                Icerik::Metin(m) => Deger::Metin(m.clone()),
                Icerik::Mantik(b) => Deger::Mantik(*b),
                Icerik::Hata(e) => Deger::Hata(*e),
            };
            dogrulama::denetle(&h.kitap, si, a, &deger)
        });
        let uyari = match denetim {
            Ok(u) => u,
            Err(e) => {
                crate::bildir(ui, e);
                return false;
            }
        };
        if let Some(u) = uyari {
            crate::bildir(ui, u);
        }
        hal(|h| {
            h.geri_kaydet();
            let a = h.imlec;
            if yon == 6 {
                let sec = h.islem_araligi();
                for b in sec.hucreler() {
                    let ic = match &icerik {
                        Icerik::Formul(e) => Icerik::Formul(Rc::new(formul::kaydir(e, b.satir as i64 - a.satir as i64, b.sutun as i64 - a.sutun as i64))),
                        x => x.clone(),
                    };
                    hucreye_yaz(h, b, ic, bicim);
                }
            } else {
                hucreye_yaz(h, a, icerik, bicim);
            }
        });
    }
    hal(|h| h.duzen = None);
    g.set_cubuktan(false);
    g.set_duzenleniyor(false);
    if yon != 0 {
        degisti(ui);
        tasi(ui, yon);
    } else {
        secimi_goster(ui);
    }
    true
}

fn tasi(ui: &Uygulama, yon: i32) {
    let (a, birlesik) = hal(|h| (h.imlec, h.sayfa().birlesik_aralik(h.imlec)));
    let son = birlesik.map_or(a, |m| m.son);
    let yeni = match yon {
        1 => Adres::yeni((son.satir + 1).min(AZAMI_SATIR - 1), a.sutun),
        2 => Adres::yeni(a.satir, (son.sutun + 1).min(AZAMI_SUTUN - 1)),
        3 => Adres::yeni(a.satir.saturating_sub(1), a.sutun),
        4 => Adres::yeni(a.satir, a.sutun.saturating_sub(1)),
        _ => a,
    };
    let yeni = hal(|h| h.sayfa().birlesik_aralik(yeni).map_or(yeni, |m| m.bas));
    sec(ui, yeni, yeni);
}

/// Formül yazılırken dokunulan hücre başvuru olarak eklenebilir mi.
fn basv_eklenebilir(metin: &str, d: &Duzen) -> bool {
    if !metin.starts_with('=') {
        return false;
    }
    if d.basv.is_some_and(|(_, son)| son == metin.len()) {
        return true;
    }
    metin.trim_end().chars().last().is_some_and(|c| "=+-*/^&(;,<>:".contains(c))
}

fn basv_koy(ui: &Uygulama, a: Adres) {
    let g = t(ui);
    let mut metin = g.get_duzen_metni().to_string();
    let yeni = hal(|h| {
        let d = h.duzen.as_mut()?;
        let bas_adres = d.basv_bas.unwrap_or(a);
        let ref_ = if bas_adres == a { a.a1() } else { Aralik::iki(bas_adres, a).a1() };
        let bas = match d.basv {
            Some((b, son)) if son == metin.len() => b,
            _ => metin.len(),
        };
        metin.truncate(bas);
        metin.push_str(&ref_);
        d.basv = Some((bas, metin.len()));
        d.basv_bas = Some(bas_adres);
        Some(metin)
    });
    if let Some(m) = yeni {
        g.set_duzen_imlec(m.len() as i32);
        g.set_duzen_metni(m.into());
        g.set_duzen_surum(g.get_duzen_surum().wrapping_add(1));
    }
}

// ---------------------------------------------------------------- dokunma

fn bas(ui: &Uygulama, x: f32, y: f32, shift: bool, sag: bool) {
    let a = hal(|h| h.hucre_at(x, y));
    let g = t(ui);
    if let Some(eklenir) = hal(|h| h.duzen.as_ref().map(|d| basv_eklenebilir(&g.get_duzen_metni(), d))) {
        if eklenir && !sag {
            hal(|h| {
                if let Some(d) = h.duzen.as_mut() {
                    // Yeni dokunuş yeni başvurudur (sürükleme aralık yapar).
                    if d.basv.is_some_and(|(_, son)| son == g.get_duzen_metni().len()) {
                        d.basv_bas = None;
                    }
                    d.basv_bas = None;
                }
                h.surukleme = Surukleme::Basv;
            });
            basv_koy(ui, a);
            return;
        }
        if !duzen_bitir(ui, 5) {
            return;
        }
    }
    if sag {
        if !hal(|h| h.secim().icinde(a)) {
            sec(ui, a, a);
        }
        return;
    }
    if shift {
        let i = hal(|h| h.imlec);
        sec(ui, i, a);
        return;
    }
    if let Some(i) = hal(|h| nesne::cizim_at(h, x, y)) {
        hal(|h| {
            h.secili_cizim = Some(i);
            let c = h.sayfa().cizimler[i].capa.clone();
            h.surukleme = Surukleme::Cizim(i, (x, y), c, false);
        });
        secimi_goster(ui);
        return;
    }
    if hal(|h| h.secili_cizim.take()).is_some() {
        secimi_goster(ui);
    }
    if let Some(hedef) = hal(|h| cizim_baglantisi(h, x, y)) {
        baglantiya_git(ui, &hedef);
        return;
    }
    if let Some(hedef) = hal(|h| h.sayfa().kopruler.get(&a).cloned()) {
        sec(ui, a, a);
        baglantiya_git(ui, &hedef);
        return;
    }
    let yeniden = hal(|h| h.imlec == a && h.secim() == h.sayfa().birlesik_aralik(a).unwrap_or(Aralik::tek(a)));
    hal(|h| h.surukleme = Surukleme::Secim { surdu: false, yeniden });
    sec(ui, a, a);
}

fn surukle(ui: &Uygulama, x: f32, y: f32) {
    let a = hal(|h| h.hucre_at(x.max(0.0), y.max(0.0)));
    match hal(|h| std::mem::replace(&mut h.surukleme, Surukleme::Yok)) {
        Surukleme::Secim { yeniden, .. } => {
            let i = hal(|h| {
                h.surukleme = Surukleme::Secim { surdu: true, yeniden };
                h.imlec
            });
            if hal(|h| h.uc) != a {
                hal(|h| h.uc = a);
                gorunur_yap(ui, a);
                let _ = i;
                secimi_goster(ui);
            }
        }
        Surukleme::Basv => {
            hal(|h| h.surukleme = Surukleme::Basv);
            if hal(|h| h.duzen.as_ref().and_then(|d| d.basv_bas)).is_none() {
                return;
            }
            basv_koy(ui, a);
        }
        Surukleme::Cizim(i, (x0, y0), bas, kayitli) => {
            hal(|h| {
                if !kayitli {
                    h.geri_kaydet();
                }
                let o = h.yakinlik;
                nesne::tasi(h, i, &bas, (x - x0) / o, (y - y0) / o);
                h.degisik = true;
                h.surukleme = Surukleme::Cizim(i, (x0, y0), bas, true);
            });
            ciz(ui);
            durumu_goster(ui);
        }
        Surukleme::Yok => {}
    }
}

fn birak(ui: &Uygulama) {
    if let Surukleme::Secim { surdu: false, yeniden: true } = hal(|h| std::mem::replace(&mut h.surukleme, Surukleme::Yok)) {
        // Seçili hücreye yeniden dokunmak düzenlemeyi açar (dokunmatik).
        duzen_basla(ui, false, None, false);
    }
}

// ---------------------------------------------------------------- tuşlar

fn tus_mu(c: char, k: Key) -> bool {
    c == char::from(k)
}

/// Veri bloğunun kenarına atla (Ctrl+ok).
fn uca_atla(h: &Hal, a: Adres, dr: i32, dc: i32) -> Adres {
    let s = h.sayfa();
    let dolu = |a: Adres| s.hucre(a).is_some_and(|h| !matches!(h.icerik, Icerik::Bos));
    let adim = |a: Adres| -> Option<Adres> {
        let r = a.satir as i64 + dr as i64;
        let c = a.sutun as i64 + dc as i64;
        (r >= 0 && c >= 0 && r < AZAMI_SATIR as i64 && c < AZAMI_SUTUN as i64).then(|| Adres::yeni(r as u32, c as u32))
    };
    let k = s.kullanilan().unwrap_or_default();
    let Some(mut b) = adim(a) else { return a };
    if dolu(a) && dolu(b) {
        while let Some(n) = adim(b) {
            if !dolu(n) {
                break;
            }
            b = n;
        }
        return b;
    }
    loop {
        if dolu(b) {
            return b;
        }
        if b.satir > k.satir + 1 && dr > 0 || b.sutun > k.sutun + 1 && dc > 0 {
            return if dr > 0 { Adres::yeni(AZAMI_SATIR - 1, b.sutun) } else { Adres::yeni(b.satir, AZAMI_SUTUN - 1) };
        }
        match adim(b) {
            Some(n) => b = n,
            None => return b,
        }
    }
}

fn tus(ui: &Uygulama, metin: &str, shift: bool, ctrl: bool, alt: bool) -> bool {
    let mut cs = metin.chars();
    let (Some(c), None) = (cs.next(), cs.next()) else { return false };
    if ctrl {
        match c.to_lowercase().next().unwrap_or(c) {
            'c' => komut(ui, "kopyala"),
            'x' => komut(ui, "kes"),
            'z' if shift => komut(ui, "yinele"),
            'z' => komut(ui, "geri"),
            'y' => komut(ui, "yinele"),
            'a' => komut(ui, "tumu"),
            'b' | 'k' => komut(ui, "kalin"),
            'i' => komut(ui, "italik"),
            'u' => komut(ui, "alti"),
            'd' => komut(ui, "doldur-asagi"),
            'r' => komut(ui, "doldur-saga"),
            's' => kaydet(ui),
            'o' => ac(ui),
            'p' => baski::yazdir(ui),
            'f' => bul::ac(ui, false),
            'h' => bul::ac(ui, true),
            _ if tus_mu(c, Key::Home) => sec(ui, Adres::default(), Adres::default()),
            _ if tus_mu(c, Key::End) => {
                let k = hal(|h| h.sayfa().kullanilan().unwrap_or_default());
                sec(ui, k, k);
            }
            _ if tus_mu(c, Key::UpArrow) || tus_mu(c, Key::DownArrow) || tus_mu(c, Key::LeftArrow) || tus_mu(c, Key::RightArrow) => {
                let (dr, dc) = if tus_mu(c, Key::UpArrow) {
                    (-1, 0)
                } else if tus_mu(c, Key::DownArrow) {
                    (1, 0)
                } else if tus_mu(c, Key::LeftArrow) {
                    (0, -1)
                } else {
                    (0, 1)
                };
                let (i, u) = hal(|h| (h.imlec, h.uc));
                let b = hal(|h| uca_atla(h, if shift { u } else { i }, dr, dc));
                if shift {
                    sec(ui, i, b);
                } else {
                    sec(ui, b, b);
                }
            }
            _ => return false,
        }
        return true;
    }
    let ok = |dr: i32, dc: i32| {
        let (i, u) = hal(|h| (h.imlec, h.uc));
        let kay = |a: Adres| {
            let r = (a.satir as i64 + dr as i64).clamp(0, AZAMI_SATIR as i64 - 1) as u32;
            let c = (a.sutun as i64 + dc as i64).clamp(0, AZAMI_SUTUN as i64 - 1) as u32;
            Adres::yeni(r, c)
        };
        if shift {
            sec(ui, i, kay(u));
        } else {
            // Birleşik hücreden çıkarken uzak kenardan atla.
            let m = hal(|h| h.sayfa().birlesik_aralik(i));
            let kaynak = match (m, dr, dc) {
                (Some(m), 1, _) => Adres::yeni(m.son.satir, i.sutun),
                (Some(m), _, 1) => Adres::yeni(i.satir, m.son.sutun),
                _ => i,
            };
            let b = kay(kaynak);
            let b = hal(|h| h.sayfa().birlesik_aralik(b).map_or(b, |m| m.bas));
            sec(ui, b, b);
        }
    };
    if tus_mu(c, Key::UpArrow) {
        ok(-1, 0);
    } else if tus_mu(c, Key::DownArrow) {
        ok(1, 0);
    } else if tus_mu(c, Key::LeftArrow) {
        ok(0, -1);
    } else if tus_mu(c, Key::RightArrow) {
        ok(0, 1);
    } else if tus_mu(c, Key::PageDown) || tus_mu(c, Key::PageUp) {
        let n = hal(|h| ((h.gorunum.3 / (SATIR_BOYU * h.yakinlik)) as i32 - 1).max(1));
        ok(if tus_mu(c, Key::PageDown) { n } else { -n }, 0);
    } else if tus_mu(c, Key::Home) {
        let (i, u) = hal(|h| (h.imlec, h.uc));
        if shift {
            sec(ui, i, Adres::yeni(u.satir, 0));
        } else {
            sec(ui, Adres::yeni(i.satir, 0), Adres::yeni(i.satir, 0));
        }
    } else if tus_mu(c, Key::Return) {
        tasi(ui, if shift { 3 } else { 1 });
    } else if tus_mu(c, Key::Tab) {
        tasi(ui, if shift { 4 } else { 2 });
    } else if tus_mu(c, Key::Delete) {
        if !nesne::sil(ui) {
            komut(ui, "temizle");
        }
    } else if tus_mu(c, Key::Backspace) {
        komut(ui, "temizle");
        duzen_basla(ui, true, Some(String::new()), false);
    } else if tus_mu(c, Key::F2) && shift {
        yorum::ac(ui);
    } else if tus_mu(c, Key::F2) {
        duzen_basla(ui, false, None, false);
    } else if tus_mu(c, Key::Escape) {
        hal(|h| h.pano = None);
        secimi_goster(ui);
    } else if !alt && !c.is_control() && (c as u32) < 0xF700 {
        duzen_basla(ui, true, Some(c.to_string()), false);
    } else {
        return false;
    }
    true
}

// ---------------------------------------------------------------- komutlar

fn komut(ui: &Uygulama, k: &str) {
    if hal(|h| h.duzen.is_some()) && !matches!(k, "geri" | "yinele") && !duzen_bitir(ui, 5) {
        return;
    }
    let (ad, deger) = k.split_once(':').unwrap_or((k, ""));
    match ad {
        "geri" | "yinele" => {
            if hal(|h| h.duzen.is_some()) {
                duzen_bitir(ui, 0);
                return;
            }
            let oldu = hal(|h| {
                let (kaynak, hedef) = if ad == "geri" { (&mut h.geri, &mut h.ileri) } else { (&mut h.ileri, &mut h.geri) };
                let Some(a) = kaynak.pop() else { return false };
                hedef.push(Anlik { kitap: std::mem::replace(&mut h.kitap, a.kitap), imlec: h.imlec, uc: h.uc });
                h.imlec = a.imlec;
                h.uc = a.uc;
                true
            });
            if oldu {
                sayfalari_goster(ui);
                degisti(ui);
            }
            return;
        }
        "tumu" => {
            sec(ui, Adres::default(), Adres::yeni(AZAMI_SATIR - 1, AZAMI_SUTUN - 1));
            return;
        }
        "kopyala" | "kes" => {
            kopyala(ui, ad == "kes");
            return;
        }
        "yakinlas" | "uzaklas" | "yuzde100" => {
            let o = hal(|h| h.yakinlik);
            let yeni = match ad {
                "yakinlas" => YAKINLIKLAR.iter().copied().find(|&y| y > o + 0.01).unwrap_or(3.0),
                "uzaklas" => YAKINLIKLAR.iter().rev().copied().find(|&y| y < o - 0.01).unwrap_or(0.5),
                _ => 1.0,
            };
            yakinlik(ui, yeni);
            return;
        }
        "oto" => {
            oto_toplam(ui, deger);
            return;
        }
        "suz" => return suzgec::ac_kapat(ui),
        "yazdir" => return baski::yazdir(ui),
        "pivot" => return pivot::ac(ui),
        "ad-tanimla" => return adlar::ac(ui, true),
        "adlar" => return adlar::ac(ui, false),
        "dogrulama" => return dogrulama::ac(ui),
        "hedef-ara" => return hedef::ac(ui),
        "yorum" => return yorum::ac(ui),
        "yorum-sil" => return yorum::sil(ui),
        "bul" => return bul::ac(ui, false),
        "bul-kapat" => return bul::kapat(ui),
        "bul-degistir" => return bul::ac(ui, true),
        "mini-cizgi" => return mini::ac(ui, 0),
        "mini-sutun" => return mini::ac(ui, 1),
        "mini-kk" => return mini::ac(ui, 2),
        "mini-kaldir" => return mini::kaldir(ui),
        "dv-daire" => return dogrulama::daire(ui, true),
        "dv-daire-temizle" => return dogrulama::daire(ui, false),
        "pivot-yenile" => return pivot::yenile(ui),
        _ if ad.starts_with("sd-") => return baski::ayarla(ui, ad, deger),
        "resim" => return crate::secici_ac(ui, crate::YolModu::TabloResim),
        "cizim-sil" => {
            if !nesne::sil(ui) {
                crate::bildir(ui, tr("Silmek için eklediğiniz bir grafiğe ya da resme dokunun."));
            }
            return;
        }
        "suzgec-temizle" => return suzgec::temizle(ui),
        "satir-gizle" | "satir-goster" | "sutun-gizle" | "sutun-goster" => {
            return suzgec::gizle(ui, ad.starts_with("satir"), ad.ends_with("goster"));
        }
        _ => {}
    }
    // Buradan sonrası kitabı değiştirir.
    hal(|h| h.geri_kaydet());
    match ad {
        "kalin" => {
            let v = !hal(|h| h.kitap.stil(h.sayfa().hucre(h.imlec).map_or(0, |c| c.stil)).kalin);
            hal(|h| h.stil_uygula(&|s| s.kalin = v));
        }
        "italik" => {
            let v = !hal(|h| h.kitap.stil(h.sayfa().hucre(h.imlec).map_or(0, |c| c.stil)).italik);
            hal(|h| h.stil_uygula(&|s| s.italik = v));
        }
        "alti" => {
            let v = !hal(|h| h.kitap.stil(h.sayfa().hucre(h.imlec).map_or(0, |c| c.stil)).alti);
            hal(|h| h.stil_uygula(&|s| s.alti = v));
        }
        "ustu" => {
            let v = !hal(|h| h.kitap.stil(h.sayfa().hucre(h.imlec).map_or(0, |c| c.stil)).ustu);
            hal(|h| h.stil_uygula(&|s| s.ustu = v));
        }
        "kaydir" => {
            let v = !hal(|h| h.kitap.stil(h.sayfa().hucre(h.imlec).map_or(0, |c| c.stil)).kaydir);
            hal(|h| h.stil_uygula(&|s| s.kaydir = v));
        }
        "sol" | "orta" | "sag" => {
            let hedef = match ad {
                "sol" => Yatay::Sol,
                "orta" => Yatay::Orta,
                _ => Yatay::Sag,
            };
            let su_an = hal(|h| h.kitap.stil(h.sayfa().hucre(h.imlec).map_or(0, |c| c.stil)).yatay);
            let v = if su_an == hedef { Yatay::Genel } else { hedef };
            hal(|h| h.stil_uygula(&|s| s.yatay = v));
        }
        "boyut" => {
            if let Ok(pt) = deger.parse::<f64>() {
                let b = (pt * 10.0).round() as u16;
                hal(|h| h.stil_uygula(&|s| s.boyut = b));
                // Satır yazıya göre büyür (elle boy verilmemişse).
                hal(|h| {
                    let a = h.islem_araligi();
                    let gerek = (pt as f32 * 96.0 / 72.0 * 1.36).ceil();
                    for r in a.bas.satir..=a.son.satir {
                        if gerek > SATIR_BOYU && h.sayfa().satir_boyu(r) < gerek {
                            h.sayfa_mut().satir_boy.insert(r, gerek);
                        }
                    }
                });
            }
        }
        "sayi" => {
            let kod: &str = match deger {
                "genel" => "",
                "sayi" => gorunus::SAYI,
                "tam" => gorunus::BINLIK,
                "para" => gorunus::PARA,
                "yuzde" => gorunus::YUZDE2,
                "tarih" => gorunus::TARIH,
                "uzun-tarih" => UZUN_TARIH,
                "saat" => gorunus::SAAT_SN,
                "bilimsel" => "0.00E+00",
                "metin" => "@",
                _ => "",
            };
            hal(|h| h.stil_uygula(&|s| s.sayi = kod.into()));
        }
        "yuzde" => hal(|h| h.stil_uygula(&|s| s.sayi = gorunus::YUZDE.into())),
        "para" => hal(|h| h.stil_uygula(&|s| s.sayi = gorunus::PARA.into())),
        "ondalik+" | "ondalik-" => {
            let artir = ad == "ondalik+";
            let ornek = hal(|h| h.kitap.deger(h.kitap.etkin, h.imlec));
            hal(|h| h.stil_uygula(&|s| s.sayi = ondalik_degistir(&s.sayi, artir, &ornek).into()));
        }
        "kenar" => kenarlik(deger),
        "birlestir" => birlestir(ui),
        "satir-ekle" | "satir-sil" | "sutun-ekle" | "sutun-sil" => {
            let sec = hal(|h| h.secim());
            let satir = ad.starts_with("satir");
            let (konum, adet) = if satir { (sec.bas.satir, sec.satir_sayisi() as i64) } else { (sec.bas.sutun, sec.sutun_sayisi() as i64) };
            yapi(satir, konum, if ad.ends_with("sil") { -adet } else { adet });
            if ad.ends_with("sil") {
                let a = hal(|h| h.imlec);
                hal(|h| h.uc = a);
            }
        }
        "temizle" | "bicim-temizle" | "hepsini-temizle" => {
            hal(|h| {
                let a = h.islem_araligi();
                let s = h.kitap.etkin;
                let adresler: Vec<Adres> = h.kitap.sayfalar[s].hucreler.keys().copied().filter(|x| a.icinde(*x)).collect();
                for x in adresler {
                    let mut c = h.kitap.sayfalar[s].hucreler[&x].clone();
                    if ad != "bicim-temizle" {
                        c.icerik = Icerik::Bos;
                    }
                    if ad != "temizle" {
                        c.stil = 0;
                    }
                    h.kitap.sayfalar[s].koy(x, c);
                }
                if ad == "hepsini-temizle" {
                    h.kitap.sayfalar[s].birlesik.retain(|m| !a.kesisir(m));
                }
            });
        }
        "sirala-az" | "sirala-za" => {
            if let Err(e) = sirala(ad == "sirala-az") {
                hal(|h| {
                    h.geri.pop();
                });
                crate::bildir(ui, e);
                return;
            }
        }
        "doldur-asagi" | "doldur-saga" => doldur(ad == "doldur-asagi", false),
        "doldur-seri" => {
            let sec = hal(|h| h.islem_araligi());
            doldur(sec.satir_sayisi() >= sec.sutun_sayisi(), true);
        }
        "sigdir" => {
            hal(|h| {
                let sec = h.islem_araligi();
                let si = h.kitap.etkin;
                for c in sec.bas.sutun..=sec.son.sutun {
                    let mut en: f32 = 0.0;
                    let s = &h.kitap.sayfalar[si];
                    for (a, hc) in s.hucreler.iter().filter(|(a, _)| a.sutun == c) {
                        let st = h.kitap.stil(hc.stil);
                        let m = gorunus::bicimle(&h.kitap.deger(si, *a), &st.sayi).metin;
                        let w = m.chars().count() as f32 * st.boyut as f32 / 10.0 * 1.333 * if st.kalin { 0.62 } else { 0.56 } + 10.0;
                        en = en.max(w);
                    }
                    if en > 0.0 {
                        h.sayfa_mut().sutun_en.insert(c, en.max(24.0).ceil());
                    }
                }
            });
        }
        _ => {
            hal(|h| {
                h.geri.pop();
            });
            return;
        }
    }
    degisti(ui);
}

fn yakinlik(ui: &Uygulama, yeni: f32) {
    let (ox, oy) = hal(|h| {
        let o = h.yakinlik;
        let (x, y, ..) = h.gorunum;
        h.yakinlik = yeni;
        h.gorunum.0 = x / o * yeni;
        h.gorunum.1 = y / o * yeni;
        (h.gorunum.0, h.gorunum.1)
    });
    let g = t(ui);
    g.set_yakinlik(yeni);
    g.set_baslik_en((46.0 * yeni.clamp(1.0, 1.6)).round());
    g.set_baslik_boy((26.0 * yeni.clamp(1.0, 1.6)).round());
    ciz(ui);
    g.set_kx(-ox);
    g.set_ky(-oy);
}

/// Ondalık basamak sayısını bir artırır/azaltır.
fn ondalik_degistir(kod: &str, artir: bool, ornek: &Deger) -> String {
    let kod = if kod.is_empty() || kod == "General" {
        // Genel: örnek değerin şimdiki basamak sayısından başla.
        let n = match ornek {
            Deger::Sayi(n) => gorunus::genel(*n).split_once(',').map_or(0, |(_, o)| o.len()),
            _ => 0,
        };
        if n == 0 {
            "0".to_string()
        } else {
            format!("0.{}", "0".repeat(n))
        }
    } else {
        kod.to_string()
    };
    // İlk bölümdeki son 0/# grubunu bul.
    let bolum_son = kod.find(';').unwrap_or(kod.len());
    let (ilk, geri) = kod.split_at(bolum_son);
    let yeni_ilk = match ilk.rfind(['0', '#']) {
        None => return kod,
        Some(son) => {
            let (on, arka) = ilk.split_at(son + 1);
            if artir {
                if on.contains('.') {
                    format!("{on}0{arka}")
                } else {
                    format!("{on}.0{arka}")
                }
            } else if let Some(nokta) = on.rfind('.') {
                let ondalik = &on[nokta + 1..];
                if ondalik.len() <= 1 {
                    format!("{}{arka}", &on[..nokta])
                } else {
                    format!("{}{arka}", &on[..on.len() - 1])
                }
            } else {
                return kod;
            }
        }
    };
    let geri = if geri.is_empty() { String::new() } else { geri.split(';').map(|b| if b.is_empty() { String::new() } else { b.to_string() }).collect::<Vec<_>>().join(";") };
    format!("{yeni_ilk}{geri}")
}

fn kenarlik(tur: &str) {
    hal(|h| {
        let a = h.islem_araligi();
        let ince = Some(Kenar { kalinlik: 1, renk: 0 });
        let kalin = Some(Kenar { kalinlik: 2, renk: 0 });
        for x in a.hucreler() {
            let (ust, alt, sol, sag) = (x.satir == a.bas.satir, x.satir == a.son.satir, x.sutun == a.bas.sutun, x.sutun == a.son.sutun);
            h.yeni_stil(x, &|s| match tur {
                "hepsi" => s.kenar = Kenarlar { sol: ince, sag: ince, ust: ince, alt: ince },
                "dis" | "kalin-dis" => {
                    let k = if tur == "dis" { ince } else { kalin };
                    if ust {
                        s.kenar.ust = k;
                    }
                    if alt {
                        s.kenar.alt = k;
                    }
                    if sol {
                        s.kenar.sol = k;
                    }
                    if sag {
                        s.kenar.sag = k;
                    }
                }
                "alt" if alt => s.kenar.alt = ince,
                "kalin-alt" if alt => s.kenar.alt = kalin,
                "ust-alt" => {
                    if ust {
                        s.kenar.ust = ince;
                    }
                    if alt {
                        s.kenar.alt = Some(Kenar { kalinlik: 3, renk: 0 });
                    }
                }
                "yok" => s.kenar = Kenarlar::default(),
                _ => {}
            });
        }
    });
}

fn birlestir(ui: &Uygulama) {
    let mesaj = hal(|h| {
        let a = h.secim();
        let s = h.kitap.etkin;
        // Seçim birleşik hücre(ler)i içeriyorsa çöz.
        let onceki = h.kitap.sayfalar[s].birlesik.len();
        h.kitap.sayfalar[s].birlesik.retain(|m| !a.kesisir(m));
        if h.kitap.sayfalar[s].birlesik.len() != onceki {
            return None;
        }
        if a.tek_mi() {
            return None;
        }
        // Sol üst dışındaki değerler silinir (Excel gibi).
        let mut silinen = 0;
        for x in a.hucreler().skip(1) {
            if let Some(c) = h.kitap.sayfalar[s].hucre(x).cloned() {
                if !matches!(c.icerik, Icerik::Bos) {
                    silinen += 1;
                }
                h.kitap.sayfalar[s].koy(x, Hucre { icerik: Icerik::Bos, stil: c.stil });
            }
        }
        h.kitap.sayfalar[s].birlesik.push(a);
        h.yeni_stil(a.bas, &|st| st.yatay = Yatay::Orta);
        h.imlec = a.bas;
        h.uc = a.bas;
        (silinen > 0).then(|| trf("Birleştirildi; yalnız sol üst hücrenin değeri kaldı ({} değer silindi).", &[&silinen]))
    });
    if let Some(m) = mesaj {
        crate::bildir(ui, m);
    }
}

/// Satır/sütun ekleme (adet > 0) ve silme (adet < 0).
fn yapi(satir: bool, konum: u32, adet: i64) {
    hal(|h| {
        let etkin = h.kitap.etkin;
        let ad = h.kitap.sayfalar[etkin].ad.clone();
        let tasi = |v: u32| -> Option<u32> {
            if v < konum {
                Some(v)
            } else if adet < 0 && (v as i64) < konum as i64 - adet {
                None
            } else {
                let y = v as i64 + adet;
                (y >= 0 && y < if satir { AZAMI_SATIR } else { AZAMI_SUTUN } as i64).then_some(y as u32)
            }
        };
        for (si, s) in h.kitap.sayfalar.iter_mut().enumerate() {
            let bu = si == etkin;
            let eski = std::mem::take(&mut s.hucreler);
            for (a, mut c) in eski {
                if let Icerik::Formul(e) = &c.icerik {
                    c.icerik = Icerik::Formul(Rc::new(formul::yapi_kaydir(e, bu, &ad, satir, konum, adet)));
                }
                let yeni = if !bu {
                    Some(a)
                } else if satir {
                    tasi(a.satir).map(|r| Adres::yeni(r, a.sutun))
                } else {
                    tasi(a.sutun).map(|k| Adres::yeni(a.satir, k))
                };
                if let Some(y) = yeni {
                    s.hucreler.insert(y, c);
                }
            }
            if bu {
                let eski = std::mem::take(&mut s.yorumlar);
                for (a, y) in eski {
                    let yeni = if satir { tasi(a.satir).map(|r| Adres::yeni(r, a.sutun)) } else { tasi(a.sutun).map(|k| Adres::yeni(a.satir, k)) };
                    if let Some(b) = yeni {
                        s.yorumlar.insert(b, y);
                    }
                }
                s.yorum_degisti = true;
                let boylar = if satir { &mut s.satir_boy } else { &mut s.sutun_en };
                let eski = std::mem::take(boylar);
                for (k, v) in eski {
                    if let Some(y) = tasi(k) {
                        boylar.insert(y, v);
                    }
                }
                s.birlesik = s
                    .birlesik
                    .iter()
                    .filter_map(|m| {
                        let (b, e) = if satir { (m.bas.satir, m.son.satir) } else { (m.bas.sutun, m.son.sutun) };
                        let yb = tasi(b).or_else(|| (adet < 0).then_some(konum))?;
                        let ye = tasi(e).or_else(|| (adet < 0 && konum > 0).then_some(konum - 1))?;
                        if ye < yb {
                            return None;
                        }
                        let mut m = *m;
                        if satir {
                            m.bas.satir = yb;
                            m.son.satir = ye;
                        } else {
                            m.bas.sutun = yb;
                            m.son.sutun = ye;
                        }
                        (!m.tek_mi()).then_some(m)
                    })
                    .collect();
            }
            s.degisti();
        }
    });
}

/// Etkin hücrenin çevresindeki dolu blok (Excel'in "geçerli bölge"si).
fn gecerli_bolge(h: &Hal) -> Aralik {
    let s = h.sayfa();
    let dolu = |r: i64, c: i64| r >= 0 && c >= 0 && s.hucre(Adres::yeni(r as u32, c as u32)).is_some_and(|x| !matches!(x.icerik, Icerik::Bos));
    let (mut r0, mut r1, mut c0, mut c1) = (h.imlec.satir as i64, h.imlec.satir as i64, h.imlec.sutun as i64, h.imlec.sutun as i64);
    loop {
        let mut buyudu = false;
        if (c0..=c1).any(|c| dolu(r0 - 1, c) || dolu(r0 - 1, c - 1) || dolu(r0 - 1, c + 1)) && r0 > 0 {
            r0 -= 1;
            buyudu = true;
        }
        if (c0..=c1).any(|c| dolu(r1 + 1, c) || dolu(r1 + 1, c - 1) || dolu(r1 + 1, c + 1)) {
            r1 += 1;
            buyudu = true;
        }
        if (r0..=r1).any(|r| dolu(r, c0 - 1)) && c0 > 0 {
            c0 -= 1;
            buyudu = true;
        }
        if (r0..=r1).any(|r| dolu(r, c1 + 1)) {
            c1 += 1;
            buyudu = true;
        }
        if !buyudu || r1 - r0 > 100_000 {
            break;
        }
    }
    Aralik::iki(Adres::yeni(r0 as u32, c0 as u32), Adres::yeni(r1 as u32, c1 as u32))
}

fn sirala(artan: bool) -> Result<(), String> {
    hal(|h| {
        let sec = h.secim();
        let (alan, baslikli) = if sec.tek_mi() {
            let b = gecerli_bolge(h);
            // İlk satır metin, ikinci satır sayıysa başlık sayılır.
            let s = h.sayfa();
            let ilk = Adres::yeni(b.bas.satir, h.imlec.sutun);
            let ikinci = Adres::yeni(b.bas.satir + 1, h.imlec.sutun);
            let baslik = b.satir_sayisi() > 1
                && matches!(s.hucre(ilk).map(|x| &x.icerik), Some(Icerik::Metin(_)))
                && matches!(h.kitap.deger(h.kitap.etkin, ikinci), Deger::Sayi(_));
            (b, baslik)
        } else {
            (sec, false)
        };
        let anahtar = h.imlec.sutun;
        sirala_alan(h, alan, baslikli, anahtar, artan)
    })
}

/// Aralığın satırlarını `anahtar` sütununa göre sıralar (`baslikli`: ilk satır kalır).
fn sirala_alan(h: &mut Hal, alan: Aralik, baslikli: bool, anahtar: u32, artan: bool) -> Result<(), String> {
    {
        if h.sayfa().birlesik.iter().any(|m| m.kesisir(&alan)) {
            return Err(tr("Birleştirilmiş hücre içeren aralık sıralanamaz.").to_string());
        }
        let bas = alan.bas.satir + u32::from(baslikli);
        if bas > alan.son.satir {
            return Ok(());
        }
        let anahtar = anahtar.clamp(alan.bas.sutun, alan.son.sutun);
        let si = h.kitap.etkin;
        let mut satirlar: Vec<(u32, Deger)> = (bas..=alan.son.satir).map(|r| (r, h.kitap.deger(si, Adres::yeni(r, anahtar)))).collect();
        satirlar.sort_by(|a, b| match (&a.1, &b.1) {
            (Deger::Bos, Deger::Bos) => std::cmp::Ordering::Equal,
            (Deger::Bos, _) => std::cmp::Ordering::Greater,
            (_, Deger::Bos) => std::cmp::Ordering::Less,
            (x, y) => {
                let k = hesap::karsilastir(x, y);
                if artan {
                    k
                } else {
                    k.reverse()
                }
            }
        });
        let s = &mut h.kitap.sayfalar[si];
        let mut yeni: HashMap<Adres, Hucre> = HashMap::new();
        for (i, (eski_r, _)) in satirlar.iter().enumerate() {
            let hedef = bas + i as u32;
            for c in alan.bas.sutun..=alan.son.sutun {
                if let Some(mut x) = s.hucreler.remove(&Adres::yeni(*eski_r, c)) {
                    if let Icerik::Formul(e) = &x.icerik {
                        x.icerik = Icerik::Formul(Rc::new(formul::kaydir(e, hedef as i64 - *eski_r as i64, 0)));
                    }
                    yeni.insert(Adres::yeni(hedef, c), x);
                }
            }
        }
        s.hucreler.extend(yeni);
        s.degisti();
        Ok(())
    }
}

/// Türkçe ay ve gün adları (seri doldurma).
const SIRALI_ADLAR: [&[&str]; 4] = [
    &gorunus::AYLAR,
    &gorunus::GUNLER,
    &["Oca", "Şub", "Mar", "Nis", "May", "Haz", "Tem", "Ağu", "Eyl", "Eki", "Kas", "Ara"],
    &["Pzt", "Sal", "Çar", "Per", "Cum", "Cmt", "Paz"],
];

/// Aşağı/sağa doldurma. `seri`: sayılar, tarihler, adlar ilerletilir.
fn doldur(asagi: bool, seri: bool) {
    hal(|h| {
        let mut a = h.islem_araligi();
        let si = h.kitap.etkin;
        // Tek satır/sütunluk seçimde Ctrl+D üstteki (soldaki) hücreden kopyalar.
        if !seri && ((asagi && a.satir_sayisi() == 1 && a.bas.satir > 0) || (!asagi && a.sutun_sayisi() == 1 && a.bas.sutun > 0)) {
            if asagi {
                a.bas.satir -= 1;
            } else {
                a.bas.sutun -= 1;
            }
        }
        let (dis, ic) = if asagi { (a.bas.sutun..=a.son.sutun, (a.bas.satir, a.son.satir)) } else { (a.bas.satir..=a.son.satir, (a.bas.sutun, a.son.sutun)) };
        let adr = |d: u32, i: u32| if asagi { Adres::yeni(i, d) } else { Adres::yeni(d, i) };
        for d in dis {
            // Kaynak: baştaki dolu hücreler (seride ilk iki, değilse ilk).
            let s = &h.kitap.sayfalar[si];
            let mut kaynak: Vec<Hucre> = Vec::new();
            for i in ic.0..=ic.1 {
                match s.hucre(adr(d, i)) {
                    Some(c) if !matches!(c.icerik, Icerik::Bos) && (seri || kaynak.is_empty()) => kaynak.push(c.clone()),
                    _ => break,
                }
                if !seri || kaynak.len() == 2 {
                    break;
                }
            }
            let Some(ilk) = kaynak.first().cloned() else { continue };
            let n = kaynak.len() as u32;
            // Seri adımı
            let sayi = |c: &Hucre| if let Icerik::Sayi(x) = c.icerik { Some(x) } else { None };
            let adim = match (kaynak.first().and_then(sayi), kaynak.get(1).and_then(sayi)) {
                (Some(x), Some(y)) => Some(y - x),
                (Some(_), None) if seri => Some(1.0),
                _ => None,
            };
            for i in (ic.0 + n)..=ic.1 {
                let k = i - ic.0;
                let hucre = match (&ilk.icerik, seri) {
                    (Icerik::Formul(e), _) => {
                        let (dr, dc) = if asagi { (k as i64, 0) } else { (0, k as i64) };
                        Hucre { icerik: Icerik::Formul(Rc::new(formul::kaydir(e, dr, dc))), stil: ilk.stil }
                    }
                    (Icerik::Sayi(x), true) => Hucre { icerik: Icerik::Sayi(x + adim.unwrap_or(1.0) * k as f64), stil: ilk.stil },
                    (Icerik::Metin(m), true) => Hucre { icerik: Icerik::Metin(metin_ilerlet(m, k as i64).into()), stil: ilk.stil },
                    _ => ilk.clone(),
                };
                h.kitap.sayfalar[si].koy(adr(d, i), hucre);
            }
        }
    });
}

/// "Öğrenci 1" → "Öğrenci 3", "Ocak" → "Mart".
fn metin_ilerlet(m: &str, k: i64) -> String {
    for liste in SIRALI_ADLAR {
        if let Some(i) = liste.iter().position(|a| model::buyuk(a) == model::buyuk(m)) {
            return liste[(i as i64 + k).rem_euclid(liste.len() as i64) as usize].to_string();
        }
    }
    let rakam_bas = m.trim_end_matches(|c: char| c.is_ascii_digit()).len();
    if rakam_bas < m.len() {
        let n: i64 = m[rakam_bas..].parse().unwrap_or(0);
        let w = m.len() - rakam_bas;
        return format!("{}{:0w$}", &m[..rakam_bas], n + k, w = w);
    }
    m.to_string()
}

fn oto_toplam(ui: &Uygulama, islev: &str) {
    let tr = formul::ISLEVLER.iter().find(|f| f.en == islev).map_or("SUM", |f| f.yerel());
    let sec = hal(|h| h.secim());
    if sec.tek_mi() {
        // Yukarıdaki (yoksa soldaki) sayıları kapsayan formül, onay için düzenlemede.
        let aralik = hal(|h| {
            let si = h.kitap.etkin;
            let a = h.imlec;
            let sayi = |x: Adres| matches!(h.kitap.deger(si, x), Deger::Sayi(_));
            if a.satir > 0 && sayi(Adres::yeni(a.satir - 1, a.sutun)) {
                let mut r = a.satir - 1;
                while r > 0 && sayi(Adres::yeni(r - 1, a.sutun)) {
                    r -= 1;
                }
                Some(Aralik::iki(Adres::yeni(r, a.sutun), Adres::yeni(a.satir - 1, a.sutun)))
            } else if a.sutun > 0 && sayi(Adres::yeni(a.satir, a.sutun - 1)) {
                let mut c = a.sutun - 1;
                while c > 0 && sayi(Adres::yeni(a.satir, c - 1)) {
                    c -= 1;
                }
                Some(Aralik::iki(Adres::yeni(a.satir, c), Adres::yeni(a.satir, a.sutun - 1)))
            } else {
                None
            }
        });
        let metin = match aralik {
            Some(r) => format!("={tr}({})", r.a1()),
            None => format!("={tr}("),
        };
        duzen_basla(ui, false, Some(metin), false);
        return;
    }
    // Çok hücreli seçim: her sütunun altına formül.
    hal(|h| {
        h.geri_kaydet();
        let a = h.islem_araligi();
        let hedef_satir = (a.son.satir + 1).min(AZAMI_SATIR - 1);
        for c in a.bas.sutun..=a.son.sutun {
            let e = formul::coz(&format!("{islev}({})", Aralik::iki(Adres::yeni(a.bas.satir, c), Adres::yeni(a.son.satir, c)).a1()), false);
            if let Ok(e) = e {
                hucreye_yaz(h, Adres::yeni(hedef_satir, c), Icerik::Formul(Rc::new(e)), None);
            }
        }
    });
    degisti(ui);
}

// ---------------------------------------------------------------- pano

fn kopyala(ui: &Uygulama, kes: bool) {
    let metin = hal(|h| {
        let a = h.islem_araligi();
        let si = h.kitap.etkin;
        let s = &h.kitap.sayfalar[si];
        let mut satirlar = Vec::new();
        let mut hucreler = Vec::new();
        for r in a.bas.satir..=a.son.satir {
            let mut alanlar = Vec::new();
            for c in a.bas.sutun..=a.son.sutun {
                let x = Adres::yeni(r, c);
                match s.hucre(x) {
                    Some(hc) => {
                        alanlar.push(gorunus::bicimle(&h.kitap.deger(si, x), &h.kitap.stil(hc.stil).sayi).metin);
                        hucreler.push((r - a.bas.satir, c - a.bas.sutun, hc.clone()));
                    }
                    None => alanlar.push(String::new()),
                }
            }
            satirlar.push(alanlar.join("\t"));
        }
        let metin = satirlar.join("\n");
        h.pano = Some(Pano { metin: metin.clone(), sayfa: si, aralik: a, hucreler, stiller: h.kitap.stiller.clone(), kes });
        metin
    });
    let g = t(ui);
    g.set_pano_metni(metin.into());
    g.set_pano_surum(g.get_pano_surum().wrapping_add(1));
    secimi_goster(ui);
}

fn yapistir(ui: &Uygulama, metin: &str) {
    if hal(|h| h.duzen.is_some()) && !duzen_bitir(ui, 5) {
        return;
    }
    let normal = |s: &str| s.replace("\r\n", "\n").trim_end_matches('\n').to_string();
    let ic = hal(|h| h.pano.as_ref().is_some_and(|p| metin.is_empty() || normal(&p.metin) == normal(metin)));
    hal(|h| h.geri_kaydet());
    if ic {
        hal(|h| {
            let Some(p) = h.pano.take() else { return };
            let hedef = h.secim();
            let (sr, sc) = (p.aralik.satir_sayisi(), p.aralik.sutun_sayisi());
            // Hedef kaynağın katıysa kaynak döşenir.
            let (tr, tc) = if hedef.satir_sayisi() % sr == 0 && hedef.sutun_sayisi() % sc == 0 { (hedef.satir_sayisi() / sr, hedef.sutun_sayisi() / sc) } else { (1, 1) };
            let si = h.kitap.etkin;
            if p.kes {
                let kaynak = p.sayfa;
                let adresler: Vec<Adres> = h.kitap.sayfalar[kaynak].hucreler.keys().copied().filter(|x| p.aralik.icinde(*x)).collect();
                for x in adresler {
                    h.kitap.sayfalar[kaynak].hucreler.remove(&x);
                }
                h.kitap.sayfalar[kaynak].degisti();
            }
            for i in 0..tr {
                for j in 0..tc {
                    let bas = Adres::yeni(hedef.bas.satir + i * sr, hedef.bas.sutun + j * sc);
                    // Önce hedef temizlenir.
                    for x in Aralik::iki(bas, Adres::yeni(bas.satir + sr - 1, bas.sutun + sc - 1)).hucreler() {
                        h.kitap.sayfalar[si].hucreler.remove(&x);
                    }
                    for (r, c, hc) in &p.hucreler {
                        let a = Adres::yeni(bas.satir + r, bas.sutun + c);
                        if a.satir >= AZAMI_SATIR || a.sutun >= AZAMI_SUTUN {
                            continue;
                        }
                        let mut x = hc.clone();
                        x.stil = h.kitap.stil_ekle(p.stiller.get(hc.stil as usize).cloned().unwrap_or_default());
                        if let Icerik::Formul(e) = &x.icerik {
                            if !p.kes {
                                x.icerik = Icerik::Formul(Rc::new(formul::kaydir(e, a.satir as i64 - (p.aralik.bas.satir + r) as i64, a.sutun as i64 - (p.aralik.bas.sutun + c) as i64)));
                            }
                        }
                        h.kitap.sayfalar[si].koy(a, x);
                    }
                }
            }
            h.uc = Adres::yeni(hedef.bas.satir + sr * tr - 1, hedef.bas.sutun + sc * tc - 1);
            if !p.kes {
                h.pano = Some(p);
            }
        });
    } else {
        if metin.is_empty() {
            hal(|h| {
                h.geri.pop();
            });
            return;
        }
        hal(|h| {
            let bas = h.secim().bas;
            let satirlar: Vec<&str> = metin.trim_end_matches(['\n', '\r']).split('\n').collect();
            let mut son = bas;
            for (r, satir) in satirlar.iter().enumerate() {
                for (c, alan) in satir.trim_end_matches('\r').split('\t').enumerate() {
                    let a = Adres::yeni(bas.satir + r as u32, bas.sutun + c as u32);
                    let (icerik, bicim) = girdiyi_coz(alan, false).unwrap_or((Icerik::Metin(alan.into()), None));
                    hucreye_yaz(h, a, icerik, bicim);
                    son = Adres::yeni(son.satir.max(a.satir), son.sutun.max(a.sutun));
                }
            }
            h.imlec = bas;
            h.uc = son;
            h.pano = None;
        });
    }
    degisti(ui);
}

// ---------------------------------------------------------------- işlev listesi

// dil: tablo
const KATEGORILER: [(&str, &[(&str, &str)]); 6] = [
    (
        "Matematik",
        &[
            ("TOPLA", "Sayıları toplar: TOPLA(A1:A10)"),
            ("ETOPLA", "Ölçüte uyanları toplar: ETOPLA(A:A;\">50\")"),
            ("ÇOKETOPLA", "Birden çok ölçüte uyanları toplar"),
            ("ÇARPIM", "Sayıları çarpar"),
            ("TOPLA.ÇARPIM", "Aralıkları çarpıp toplar"),
            ("YUVARLA", "Belirtilen basamağa yuvarlar: YUVARLA(A1;2)"),
            ("YUKARIYUVARLA", "Yukarı yuvarlar"),
            ("AŞAĞIYUVARLA", "Aşağı yuvarlar"),
            ("TAMSAYI", "Aşağıdaki tam sayıya indirir"),
            ("MUTLAK", "Mutlak değer"),
            ("KAREKÖK", "Karekök"),
            ("KUVVET", "Üs alır: KUVVET(2;10)"),
            ("MOD", "Bölümden kalan"),
            ("Pİ", "π sayısı"),
            ("OBEB", "En büyük ortak bölen"),
            ("OKEK", "En küçük ortak kat"),
            ("ÇARPINIM", "Faktöriyel"),
            ("RASTGELEARADA", "İki sayı arasında rastgele tam sayı"),
        ],
    ),
    (
        "İstatistik",
        &[
            ("ORTALAMA", "Aritmetik ortalama"),
            ("EĞERORTALAMA", "Ölçüte uyanların ortalaması"),
            ("MİN", "En küçük değer"),
            ("MAK", "En büyük değer"),
            ("BAĞ_DEĞ_SAY", "Sayı içeren hücreleri sayar"),
            ("BAĞ_DEĞ_DOLU_SAY", "Dolu hücreleri sayar"),
            ("BOŞLUKSAY", "Boş hücreleri sayar"),
            ("EĞERSAY", "Ölçüte uyan hücreleri sayar: EĞERSAY(B:B;\">=50\")"),
            ("ÇOKEĞERSAY", "Birden çok ölçüte uyanları sayar"),
            ("ORTANCA", "Ortanca (medyan)"),
            ("ENÇOK_OLAN", "En sık geçen değer (mod)"),
            ("STDSAPMA", "Örnek standart sapma"),
            ("VAR", "Örnek varyans"),
            ("RANK", "Değerin sıralamadaki yeri"),
            ("BÜYÜK", "k. en büyük değer"),
            ("KÜÇÜK", "k. en küçük değer"),
        ],
    ),
    (
        "Mantık",
        &[
            ("EĞER", "Koşula göre iki değerden birini verir: EĞER(A1>=50;\"Geçti\";\"Kaldı\")"),
            ("ÇOKEĞER", "Sırayla koşulları dener"),
            ("VE", "Hepsi doğruysa DOĞRU"),
            ("YADA", "Biri doğruysa DOĞRU"),
            ("DEĞİL", "Tersini verir"),
            ("EĞERHATA", "Hata varsa başka değer verir"),
            ("EBOŞSA", "Hücre boşsa DOĞRU"),
            ("ESAYIYSA", "Değer sayıysa DOĞRU"),
            ("EMETİNSE", "Değer metinse DOĞRU"),
            ("EHATALIYSA", "Değer hataysa DOĞRU"),
        ],
    ),
    (
        "Metin",
        &[
            ("BİRLEŞTİR", "Metinleri birleştirir"),
            ("METİNBİRLEŞTİR", "Ayırıcıyla birleştirir"),
            ("SOLDAN", "Soldan karakter alır"),
            ("SAĞDAN", "Sağdan karakter alır"),
            ("PARÇAAL", "Ortadan karakter alır"),
            ("UZUNLUK", "Karakter sayısı"),
            ("BÜYÜKHARF", "Büyük harfe çevirir"),
            ("KÜÇÜKHARF", "Küçük harfe çevirir"),
            ("YAZIM.DÜZENİ", "Sözcüklerin ilk harfini büyütür"),
            ("KIRP", "Fazla boşlukları siler"),
            ("YERİNEKOY", "Metnin bir parçasını değiştirir"),
            ("BUL", "Metin içinde arar (harf duyarlı)"),
            ("MBUL", "Metin içinde arar"),
            ("METNEÇEVİR", "Sayıyı biçimli metne çevirir: METNEÇEVİR(A1;\"gg.aa.yyyy\")"),
            ("SAYIYAÇEVİR", "Metni sayıya çevirir"),
            ("YİNELE", "Metni tekrarlar"),
        ],
    ),
    (
        "Tarih ve saat",
        &[
            ("BUGÜN", "Bugünün tarihi"),
            ("ŞİMDİ", "Şimdiki tarih ve saat"),
            ("TARİH", "Yıl, ay, günden tarih: TARİH(2026;12;4)"),
            ("YIL", "Tarihin yılı"),
            ("AY", "Tarihin ayı"),
            ("GÜN", "Tarihin günü"),
            ("HAFTANINGÜNÜ", "Haftanın kaçıncı günü"),
            ("ETARİHLİ", "İki tarih arası: ETARİHLİ(A1;B1;\"Y\")"),
            ("GÜNSAY", "İki tarih arasındaki gün"),
            ("SERİTARİH", "Ay ekler"),
            ("TAMİŞGÜNÜ", "İş günü sayısı"),
            ("ZAMAN", "Saat, dakika, saniyeden saat"),
            ("SAAT", "Saati verir"),
            ("DAKİKA", "Dakikayı verir"),
        ],
    ),
    (
        "Arama",
        &[
            ("DÜŞEYARA", "İlk sütunda arayıp yandaki değeri verir: DÜŞEYARA(A2;D:E;2;YANLIŞ)"),
            ("YATAYARA", "İlk satırda arar"),
            ("ÇAPRAZARA", "Bir aralıkta arayıp diğerinden verir"),
            ("İNDİS", "Aralıktaki konumun değeri"),
            ("KAÇINCI", "Değerin aralıktaki sırası"),
            ("ELEMAN", "Listeden seçer"),
            ("ARA", "Yaklaşık arama"),
            ("SATIR", "Satır numarası"),
            ("SÜTUN", "Sütun numarası"),
            ("SATIRSAY", "Aralıktaki satır sayısı"),
        ],
    ),
];

fn islev_kategori(ui: &Uygulama, k: i32) {
    let (baslik, liste): (&str, Vec<HtIslev>) = match KATEGORILER.get(k as usize) {
        Some((b, l)) => (tr(b), l.iter().map(|(a, c)| HtIslev { ad: islev_yerel(a).into(), aciklama: tr(c).into() }).collect()),
        None => {
            let mut v: Vec<HtIslev> = KATEGORILER.iter().flat_map(|(_, l)| l.iter()).map(|(a, c)| HtIslev { ad: islev_yerel(a).into(), aciklama: tr(c).into() }).collect();
            v.sort_by(|a, b| hesap::turkce_sira(&a.ad, &b.ad));
            (tr("Tüm işlevler"), v)
        }
    };
    t(ui).set_islev_basligi(baslik.into());
    t(ui).set_islevler(model(liste));
}

/// Listedeki Türkçe adın arayüz dilindeki karşılığı.
fn islev_yerel(ad: &'static str) -> &'static str {
    formul::islev_bul(ad).map_or(ad, |i| formul::ISLEVLER[i].yerel())
}

fn islev_ekle(ui: &Uygulama, ad: &str) {
    let g = t(ui);
    if hal(|h| h.duzen.is_some()) {
        let mut m = g.get_duzen_metni().to_string();
        if m.is_empty() {
            m.push('=');
        }
        m.push_str(ad);
        m.push('(');
        g.set_duzen_imlec(m.len() as i32);
        g.set_duzen_metni(m.into());
        g.set_cubuktan(false);
        g.set_duzen_surum(g.get_duzen_surum().wrapping_add(1));
    } else {
        duzen_basla(ui, false, Some(format!("={ad}(")), false);
    }
}

// ---------------------------------------------------------------- sayfalar

fn sayfa_sec(ui: &Uygulama, i: usize) {
    if hal(|h| h.duzen.is_some()) && !duzen_bitir(ui, 5) {
        return;
    }
    gorunumu_sakla(ui);
    let ok = hal(|h| {
        if i >= h.kitap.sayfalar.len() {
            return false;
        }
        h.kitap.etkin = i;
        h.imlec = h.sayfa().imlec;
        h.uc = h.imlec;
        h.satir_say = 0;
        h.sutun_say = 0;
        true
    });
    if ok {
        sayfalari_goster(ui);
        sol_uste_git(ui);
    }
}

fn sayfa_adi_gecerli(ad: &str) -> Result<(), &'static str> {
    if ad.trim().is_empty() {
        return Err(tr("Sayfa adı boş olamaz."));
    }
    if ad.chars().count() > 31 {
        return Err(tr("Sayfa adı en çok 31 karakter olabilir."));
    }
    if ad.contains(['[', ']', ':', '*', '?', '/', '\\']) || ad.starts_with('\'') || ad.ends_with('\'') {
        return Err(tr("Sayfa adında [ ] : * ? / \\ olamaz."));
    }
    Ok(())
}

fn sayfa_adlandir(ui: &Uygulama, i: usize, ad: &str) {
    let ad = ad.trim();
    if let Err(e) = sayfa_adi_gecerli(ad) {
        crate::bildir(ui, e);
        return;
    }
    let sonuc = hal(|h| {
        if h.kitap.sayfa_bul(ad).is_some_and(|j| j != i) {
            return Err(tr("Bu adda bir sayfa zaten var."));
        }
        h.geri_kaydet();
        let eski = std::mem::replace(&mut h.kitap.sayfalar[i].ad, ad.to_string());
        for s in &mut h.kitap.sayfalar {
            for c in s.hucreler.values_mut() {
                if let Icerik::Formul(e) = &c.icerik {
                    c.icerik = Icerik::Formul(Rc::new(formul::sayfa_adi_degistir(e, &eski, ad)));
                }
            }
            for p in s.pivotlar.iter_mut().filter(|p| p.kaynak_sayfa == eski) {
                p.kaynak_sayfa = ad.to_string();
                p.yeni = true;
            }
        }
        adlar::sayfa_adi_degisti(&mut h.kitap, &eski, ad);
        mini::sayfa_adi_degisti(&mut h.kitap, &eski, ad);
        Ok(())
    });
    match sonuc {
        Ok(()) => {
            sayfalari_goster(ui);
            degisti(ui);
        }
        Err(e) => crate::bildir(ui, e),
    }
}

fn sayfa_ekle(ui: &Uygulama) {
    let i = hal(|h| {
        h.geri_kaydet();
        let ad = h.kitap.yeni_sayfa_adi();
        let i = h.kitap.etkin + 1;
        h.kitap.sayfalar.insert(i, Sayfa::yeni(ad));
        i
    });
    sayfa_sec(ui, i);
    degisti(ui);
}

fn sayfa_sil(ui: &Uygulama, i: usize) {
    let ok = hal(|h| {
        if h.kitap.sayfalar.len() <= 1 || i >= h.kitap.sayfalar.len() {
            return false;
        }
        h.geri_kaydet();
        let ad = h.kitap.sayfalar.remove(i).ad;
        adlar::sayfa_silindi(&mut h.kitap, &ad);
        for s in &mut h.kitap.sayfalar {
            for c in s.hucreler.values_mut() {
                if let Icerik::Formul(e) = &c.icerik {
                    c.icerik = Icerik::Formul(Rc::new(formul::sayfa_silindi(e, &ad)));
                }
            }
        }
        h.kitap.etkin = h.kitap.etkin.min(h.kitap.sayfalar.len() - 1);
        true
    });
    if ok {
        let e = hal(|h| h.kitap.etkin);
        sayfa_sec(ui, e);
        degisti(ui);
    }
}

fn sayfa_tasi(ui: &Uygulama, i: i32, j: i32) {
    let ok = hal(|h| {
        let n = h.kitap.sayfalar.len() as i32;
        if i < 0 || j < 0 || i >= n || j >= n || i == j {
            return false;
        }
        h.geri_kaydet();
        let s = h.kitap.sayfalar.remove(i as usize);
        h.kitap.sayfalar.insert(j as usize, s);
        h.kitap.etkin = j as usize;
        true
    });
    if ok {
        sayfalari_goster(ui);
        degisti(ui);
    }
}

fn ad_git(ui: &Uygulama, metin: &str) {
    let m = metin.trim();
    if adlar::ad_kutusu(ui, m) {
        return;
    }
    let (sayfa, ref_) = match m.rsplit_once('!') {
        Some((s, r)) => (Some(s.trim_matches('\'')), r),
        None => (None, m),
    };
    if let Some(s) = sayfa {
        match hal(|h| h.kitap.sayfa_bul(s)) {
            Some(i) => sayfa_sec(ui, i),
            None => {
                crate::bildir(ui, trf("“{}” adında sayfa yok.", &[&s]));
                return;
            }
        }
    }
    match Aralik::coz(&ref_.to_uppercase()) {
        Some(a) => sec(ui, a.bas, a.son),
        None => {
            crate::bildir(ui, trf("“{}” geçerli bir hücre adresi değil (ör. B7 ya da A1:C5).", &[&m]));
            secimi_goster(ui);
        }
    }
}

// ---------------------------------------------------------------- dosya


// ------------------------------------------------------------------ yapay zekâ

/// Yapay zekâya bağlam: etkin sayfanın dolu alanı (sütun harfleri ve satır
/// numaralarıyla, sekmeyle ayrılmış; formüllü hücrelerde formül de) ve etkin hücre.
pub(crate) fn zeka_baglam(en_cok_satir: u32, en_cok_sutun: u32) -> String {
    hal(|h| {
        let si = h.kitap.etkin;
        let sayfa = h.sayfa();
        let mut m = trf("Sayfa: {}. Etkin hücre: {}. Seçim: {}.\n", &[&sayfa.ad, &h.imlec.a1(), &h.secim().a1()]);
        let Some(son) = sayfa.kullanilan() else {
            m.push_str(tr("(Sayfa boş.)"));
            return m;
        };
        let satir_say = (son.satir + 1).min(en_cok_satir);
        let sutun_say = (son.sutun + 1).min(en_cok_sutun);
        m.push('\t');
        m.push_str(&(0..sutun_say).map(sutun_adi).collect::<Vec<_>>().join("\t"));
        m.push('\n');
        for r in 0..satir_say {
            let mut alanlar = vec![(r + 1).to_string()];
            for c in 0..sutun_say {
                let a = Adres::yeni(r, c);
                let alan = match sayfa.hucre(a) {
                    None => String::new(),
                    Some(hc) => {
                        let st = h.kitap.stil(hc.stil);
                        let deger = gorunus::bicimle(&h.kitap.deger(si, a), &st.sayi).metin;
                        match &hc.icerik {
                            Icerik::Formul(_) => format!("{deger} {{{}}}", gorunus::girdi_metni(&hc.icerik, &st.sayi)),
                            _ => deger,
                        }
                    }
                };
                alanlar.push(alan.replace(['\t', '\n'], " "));
            }
            m.push_str(&alanlar.join("\t"));
            m.push('\n');
        }
        if son.satir + 1 > satir_say || son.sutun + 1 > sutun_say {
            m.push_str(&trf("(Tablo daha büyük: dolu alan A1:{}; yalnız başı gösterildi.)\n", &[&son.a1()]));
        }
        m
    })
}

pub(crate) fn zeka_etkin_hucre() -> String {
    hal(|h| h.imlec.a1())
}

/// Formül geçerli mi; geçerliyse Yazıt'ın yazdığı (Türkçe) biçimi döner.
pub(crate) fn zeka_formul_dene(f: &str) -> Result<String, String> {
    let (icerik, _) = girdiyi_coz(f.trim(), false)?;
    match &icerik {
        Icerik::Formul(_) => Ok(gorunus::girdi_metni(&icerik, "")),
        _ => Err(tr("Yanıt bir formül değil.").into()),
    }
}

/// Etkin hücreye yazar (formül ya da metin), geri alınabilir.
pub(crate) fn zeka_hucreye_koy(ui: &Uygulama, metin: &str) -> bool {
    if hal(|h| h.duzen.is_some()) {
        duzen_bitir(ui, 0);
    }
    let (icerik, bicim) = match girdiyi_coz(metin.trim(), false) {
        Ok(x) => x,
        Err(e) => {
            crate::bildir(ui, e);
            return false;
        }
    };
    hal(|h| {
        h.geri_kaydet();
        let a = h.imlec;
        hucreye_yaz(h, a, icerik, bicim);
    });
    degisti(ui);
    secimi_goster(ui);
    true
}

/// Dikte: düzenlenen hücreye ekler; düzenleme yoksa etkin hücreyi bu metinle düzenlemeye açar.
pub(crate) fn zeka_dikte(ui: &Uygulama, metin: &str) {
    if hal(|h| h.duzen.is_some()) {
        let g = t(ui);
        let mut m = g.get_duzen_metni().to_string();
        if !m.is_empty() && !m.ends_with(' ') {
            m.push(' ');
        }
        m.push_str(metin);
        g.set_duzen_imlec(m.len() as i32);
        g.set_duzen_metni(m.into());
        g.set_duzen_surum(g.get_duzen_surum().wrapping_add(1));
    } else {
        duzen_basla(ui, false, Some(metin.to_string()), false);
    }
}

pub fn tablo_dosyasi_mi(yol: &Path) -> bool {
    matches!(yol.extension().and_then(|e| e.to_str()).map(str::to_lowercase).as_deref(), Some("xlsx" | "xlsm" | "csv" | "tsv" | "ods"))
}

pub fn degisik_mi() -> bool {
    hal(|h| h.degisik)
}

pub fn yol() -> Option<PathBuf> {
    hal(|h| h.yol.clone())
}

pub fn dosya_adi() -> String {
    hal(|h| h.yol.as_deref().map_or_else(|| tr("Adsız kitap").to_string(), crate::dosya::ad))
}

pub fn onerilen_ad() -> String {
    hal(|h| match &h.yol {
        Some(y) => crate::dosya::ad(y),
        None => tr("Adsız kitap.xlsx").into(),
    })
}

pub fn degisikligi_unut() {
    hal(|h| h.degisik = false);
}

fn kitap_yukle(ui: &Uygulama, kitap: Kitap, yol: Option<PathBuf>) {
    hal(|h| {
        h.kitap = kitap;
        h.yol = yol;
        h.degisik = false;
        h.geri.clear();
        h.ileri.clear();
        h.duzen = None;
        h.pano = None;
        h.imlec = h.sayfa().imlec;
        h.uc = h.imlec;
        h.satir_say = 0;
        h.sutun_say = 0;
        h.cizim_resimleri.clear();
    });
    let g = t(ui);
    g.set_duzenleniyor(false);
    sayfalari_goster(ui);
    sol_uste_git(ui);
    durumu_goster(ui);
}

pub fn yeni_kitap(ui: &Uygulama) {
    kitap_yukle(ui, Kitap::yeni(), None);
}

/// Sekmesi arkada kalan kitabın saklanan hali.
pub struct Kayit {
    kitap: Kitap,
    yol: Option<PathBuf>,
    degisik: bool,
    imlec: Adres,
    uc: Adres,
    geri: Vec<Anlik>,
    ileri: Vec<Anlik>,
    kaydirma: (f32, f32),
}

impl Kayit {
    pub fn ad(&self) -> String {
        self.yol.as_deref().map_or_else(|| tr("Adsız kitap").to_string(), crate::dosya::ad)
    }
    pub fn degisik(&self) -> bool {
        self.degisik
    }
    pub fn yol(&self) -> Option<&Path> {
        self.yol.as_deref()
    }
}

/// Etkin kitabı saklar (süren düzenleme bitirilir; geçersizse bırakılır).
pub fn sakla(ui: &Uygulama) -> Kayit {
    if hal(|h| h.duzen.is_some()) && !duzen_bitir(ui, 5) {
        duzen_bitir(ui, 0);
    }
    gorunumu_sakla(ui);
    hal(|h| Kayit {
        kitap: std::mem::replace(&mut h.kitap, Kitap::yeni()),
        yol: h.yol.take(),
        degisik: std::mem::take(&mut h.degisik),
        imlec: h.imlec,
        uc: h.uc,
        geri: std::mem::take(&mut h.geri),
        ileri: std::mem::take(&mut h.ileri),
        kaydirma: (h.gorunum.0, h.gorunum.1),
    })
}

/// Saklanan kitabı yeniden etkin yapar.
pub fn geri_yukle(ui: &Uygulama, k: Kayit) {
    let (geri, ileri, imlec, uc, kaydirma, degisik) = (k.geri, k.ileri, k.imlec, k.uc, k.kaydirma, k.degisik);
    kitap_yukle(ui, k.kitap, k.yol);
    hal(|h| {
        h.geri = geri;
        h.ileri = ileri;
        h.imlec = imlec;
        h.uc = uc;
        h.degisik = degisik;
        h.gorunum.0 = kaydirma.0;
        h.gorunum.1 = kaydirma.1;
    });
    ciz(ui);
    t(ui).set_kx(-kaydirma.0);
    t(ui).set_ky(-kaydirma.1);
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
    let sonuc = if uzanti == "csv" || uzanti == "tsv" {
        let ad = yol.file_stem().map(|s| s.to_string_lossy().chars().take(31).collect::<String>()).unwrap_or_else(|| model::varsayilan_sayfa_adi(1));
        let ad = if sayfa_adi_gecerli(&ad).is_ok() { ad } else { model::varsayilan_sayfa_adi(1) };
        Ok((csv::oku(&bayt, &ad), Vec::new()))
    } else if uzanti == "ods" || ods::ods_mu(&bayt) {
        ods::oku(&bayt)
    } else if crate::ofis_sifre::sifreli_mi(&bayt) {
        Err(tr("Bu çalışma kitabı parolayla şifreli; parolalı Excel dosyaları henüz açılamıyor.").to_string())
    } else {
        xlsx::oku(&bayt).map(|o| (o.kitap, o.uyarilar))
    };
    match sonuc {
        Ok((kitap, uyarilar)) => {
            crate::sekme::yer_ac(ui, crate::sekme::Tur::Tablo);
            kitap_yukle(ui, kitap, Some(yol));
            if !uyarilar.is_empty() {
                crate::bildir(ui, uyarilar.join("; "));
            }
        }
        Err(e) => crate::bildir(ui, trf("{} açılamadı: {}", &[&crate::dosya::ad(&yol), &e])),
    }
}

/// Kaydeder; başarılıysa true.
pub fn yola_kaydet(ui: &Uygulama, mut yol: PathBuf) -> bool {
    if hal(|h| h.duzen.is_some()) && !duzen_bitir(ui, 5) {
        return false;
    }
    if !tablo_dosyasi_mi(&yol) {
        yol.set_extension("xlsx");
    }
    let uzanti = yol.extension().and_then(|e| e.to_str()).map(str::to_lowercase).unwrap_or_default();
    gorunumu_sakla(ui);
    let sonuc: Result<Option<String>, String> = hal(|h| {
        if uzanti == "csv" || uzanti == "tsv" {
            std::fs::write(&yol, csv::yaz(&h.kitap)).map_err(|e| e.to_string())?;
            Ok((h.kitap.sayfalar.len() > 1 || h.kitap.stiller.len() > 1 || h.sayfa().hucreler.values().any(|c| matches!(c.icerik, Icerik::Formul(_)))).then(|| tr("CSV yalnız etkin sayfanın görünen değerlerini saklar (formül, biçim ve diğer sayfalar yok)").to_string()))
        } else if uzanti == "ods" {
            let gecici = yol.with_extension("ods.yazit-gecici");
            let f = std::fs::File::create(&gecici).map_err(|e| e.to_string())?;
            let kayip = ods::yaz(&h.kitap, std::io::BufWriter::new(f))?;
            std::fs::rename(&gecici, &yol).map_err(|e| e.to_string())?;
            Ok((!kayip.is_empty()).then(|| trf("ODS'ye aktarılmayanlar: {}", &[&kayip.join(", ")])))
        } else {
            let gecici = yol.with_extension("xlsx.yazit-gecici");
            let f = std::fs::File::create(&gecici).map_err(|e| e.to_string())?;
            xlsx::yaz(&h.kitap, std::io::BufWriter::new(f))?;
            std::fs::rename(&gecici, &yol).map_err(|e| e.to_string())?;
            Ok(None)
        }
    });
    match sonuc {
        Ok(uyari) => {
            hal(|h| {
                h.yol = Some(yol);
                h.degisik = false;
            });
            durumu_goster(ui);
            if let Some(u) = uyari {
                crate::bildir(ui, trf("Kaydedildi. {}.", &[&u]));
            }
            true
        }
        Err(e) => {
            crate::bildir(ui, trf("{} kaydedilemedi: {}", &[&crate::dosya::ad(&yol), &e]));
            false
        }
    }
}

fn kaydet(ui: &Uygulama) {
    crate::tablo_kaydet(ui);
}

fn ac(ui: &Uygulama) {
    crate::tablo_ac(ui);
}

// ---------------------------------------------------------------- kurulum

pub fn kur(ui: &Uygulama) {
    HAL.with(|h| {
        *h.borrow_mut() = Some(Hal {
            kitap: Kitap::yeni(),
            yol: None,
            degisik: false,
            imlec: Adres::default(),
            uc: Adres::default(),
            yakinlik: 1.25,
            gorunum: (0.0, 0.0, 1000.0, 700.0),
            pencere: (0, 0, 0, 0),
            satir_say: 0,
            sutun_say: 0,
            geri: Vec::new(),
            ileri: Vec::new(),
            duzen: None,
            pano: None,
            surukleme: Surukleme::Yok,
            boyut_kaydedildi: false,
            cizim_resimleri: HashMap::new(),
            secili_cizim: None,
        })
    });
    let g = t(ui);
    macro_rules! bagla {
        ($kayit:ident, |$ui:ident $(, $a:ident : $t:ty)*| $govde:expr) => {{
            let zayif = ui.as_weak();
            g.$kayit(move |$($a: $t),*| {
                let $ui = zayif.unwrap();
                $govde
            });
        }};
    }
    bagla!(on_gorunum, |ui, x: f32, y: f32, w: f32, hh: f32| {
        let yeniden = hal(|h| {
            h.gorunum = (x, y, w, hh);
            let o = h.yakinlik;
            let s = h.sayfa();
            let (r0, r1, c0, c1) = h.pencere;
            let vr0 = s.y_satir(y / o);
            let vr1 = s.y_satir((y + hh) / o);
            let vc0 = s.x_sutun(x / o);
            let vc1 = s.x_sutun((x + w) / o);
            vr0 < r0 || vr1 > r1 || vc0 < c0 || vc1 > c1 || s.satir_y(h.satir_say) * o < y + hh * 2.0 || s.sutun_x(h.sutun_say) * o < x + w * 2.0
        });
        if yeniden {
            ciz(&ui);
        } else if hal(|h| h.sayfa().donuk != (0, 0)) {
            // Dondurulmuş bölmedeki seçim görünüme sabit: kutusu yenilenir.
            secimi_goster(&ui);
        }
    });
    bagla!(on_bas, |ui, x: f32, y: f32, shift: bool, sag: bool| bas(&ui, x, y, shift, sag));
    bagla!(on_surukle, |ui, x: f32, y: f32| surukle(&ui, x, y));
    bagla!(on_birak, |ui| birak(&ui));
    bagla!(on_cift, |ui, x: f32, y: f32| {
        hal(|h| h.surukleme = Surukleme::Yok);
        if hal(|h| h.duzen.is_none()) {
            let a = hal(|h| h.hucre_at(x, y));
            sec(&ui, a, a);
            duzen_basla(&ui, false, None, false);
        }
    });
    bagla!(on_tus, |ui, m: SharedString, s: bool, c: bool, a: bool| tus(&ui, &m, s, c, a));
    bagla!(on_duzen_basla, |ui, cubuktan: bool| duzen_basla(&ui, false, None, cubuktan));
    bagla!(on_duzen_bitir, |ui, yon: i32| {
        duzen_bitir(&ui, yon);
    });
    bagla!(on_duzen_degisti, |ui| {
        // Elle yazınca başvuru eklemesi biter (bir sonraki dokunuş yeni başvuru).
        let m = t(&ui).get_duzen_metni();
        hal(|h| {
            if let Some(d) = h.duzen.as_mut() {
                if d.basv.is_some_and(|(_, son)| son != m.len()) {
                    d.basv = None;
                    d.basv_bas = None;
                }
            }
        });
    });
    bagla!(on_sutun_bas, |ui, i: i32, shift: bool| {
        if hal(|h| h.duzen.is_some()) && !duzen_bitir(&ui, 5) {
            return;
        }
        let c = hal(|h| h.pencere.2) + i as u32;
        let i0 = hal(|h| h.imlec);
        if shift {
            hal(|h| {
                h.imlec = Adres::yeni(0, i0.sutun);
                h.uc = Adres::yeni(AZAMI_SATIR - 1, c);
            });
        } else {
            hal(|h| {
                h.imlec = Adres::yeni(0, c);
                h.uc = Adres::yeni(AZAMI_SATIR - 1, c);
            });
        }
        secimi_goster(&ui);
    });
    bagla!(on_satir_bas, |ui, i: i32, shift: bool| {
        if hal(|h| h.duzen.is_some()) && !duzen_bitir(&ui, 5) {
            return;
        }
        let r = hal(|h| h.pencere.0) + i as u32;
        let i0 = hal(|h| h.imlec);
        hal(|h| {
            h.imlec = Adres::yeni(if shift { i0.satir } else { r }, 0);
            h.uc = Adres::yeni(r, AZAMI_SUTUN - 1);
        });
        secimi_goster(&ui);
    });
    bagla!(on_sutun_boyut, |ui, i: i32, en: f32| {
        hal(|h| {
            if !h.boyut_kaydedildi {
                h.geri_kaydet();
                h.boyut_kaydedildi = true;
            }
            let c = h.pencere.2 + i as u32;
            let px = (en / h.yakinlik).round();
            // Seçili bütün sütunlar birlikte boyutlanır.
            let sec = h.secim();
            let hepsi = sec.bas.satir == 0 && sec.son.satir == AZAMI_SATIR - 1 && (sec.bas.sutun..=sec.son.sutun).contains(&c);
            let sutunlar = if hepsi { sec.bas.sutun..=sec.son.sutun } else { c..=c };
            for k in sutunlar {
                if (px - SUTUN_ENI).abs() < 0.5 {
                    h.sayfa_mut().sutun_en.remove(&k);
                } else {
                    h.sayfa_mut().sutun_en.insert(k, px);
                }
            }
            h.degisik = true;
        });
        ciz(&ui);
    });
    bagla!(on_satir_boyut, |ui, i: i32, boy: f32| {
        hal(|h| {
            if !h.boyut_kaydedildi {
                h.geri_kaydet();
                h.boyut_kaydedildi = true;
            }
            let r = h.pencere.0 + i as u32;
            let px = (boy / h.yakinlik).round();
            if (px - SATIR_BOYU).abs() < 0.5 {
                h.sayfa_mut().satir_boy.remove(&r);
            } else {
                h.sayfa_mut().satir_boy.insert(r, px);
            }
            h.degisik = true;
        });
        ciz(&ui);
    });
    bagla!(on_boyut_bitti, |ui| {
        hal(|h| h.boyut_kaydedildi = false);
        durumu_goster(&ui);
    });
    bagla!(on_tutamac, |ui, x: f32, y: f32| {
        let a = hal(|h| h.hucre_at(x.max(0.0), y.max(0.0)));
        if hal(|h| h.uc) != a {
            hal(|h| h.uc = a);
            gorunur_yap(&ui, a);
            secimi_goster(&ui);
        }
    });
    bagla!(on_komut, |ui, k: SharedString| komut(&ui, &k));
    bagla!(on_renk_sec, |ui, hangi: i32, i: i32| {
        let r = usize::try_from(i).ok().and_then(|i| RENKLER.get(i)).copied();
        if hal(|h| h.duzen.is_some()) && !duzen_bitir(&ui, 5) {
            return;
        }
        hal(|h| {
            h.geri_kaydet();
            if hangi == 0 {
                h.stil_uygula(&|s| s.renk = r.filter(|&r| r != 0));
            } else {
                h.stil_uygula(&|s| s.dolgu = r);
            }
        });
        degisti(&ui);
    });
    bagla!(on_islev_kategori, |ui, k: i32| islev_kategori(&ui, k));
    bagla!(on_islev_ekle, |ui, ad: SharedString| islev_ekle(&ui, &ad));
    bagla!(on_yapistir, |ui, m: SharedString| yapistir(&ui, &m));
    bagla!(on_sayfa_sec, |ui, i: i32| sayfa_sec(&ui, i.max(0) as usize));
    bagla!(on_liste_sec, |ui, i: i32| liste_sec(&ui, i.max(0) as usize));
    bagla!(on_grafik_ekle, |ui, tur: i32| nesne::grafik_ekle(&ui, tur));
    bagla!(on_suzgec_ac, |ui, c: i32| suzgec::pencere_ac(&ui, c.max(0) as u32));
    bagla!(on_suzgec_isaret, |ui, i: i32| suzgec::isaretle(&ui, i.max(0) as usize));
    bagla!(on_suzgec_hepsi, |ui| suzgec::tumunu_isaretle(&ui));
    bagla!(on_suzgec_tamam, |ui| suzgec::tamam(&ui));
    bagla!(on_suzgec_sirala, |ui, artan: bool| suzgec::sirala(&ui, artan));
    bagla!(on_pivot_rol, |ui, i: i32, r: i32| pivot::rol(&ui, i.max(0) as usize, r.clamp(0, 3) as u8));
    bagla!(on_pivot_toplama, |ui, i: i32| pivot::toplama(&ui, i.max(0) as usize));
    bagla!(on_pivot_tamam, |ui| pivot::tamam(&ui));
    bagla!(on_pivot_vazgec, |ui| pivot::vazgec(&ui));
    bagla!(on_dv_tamam, |ui| dogrulama::tamam(&ui));
    bagla!(on_ha_bul, |ui| hedef::bul(&ui));
    bagla!(on_yr_kaydet, |ui| yorum::kaydet(&ui));
    bagla!(on_tb_ara, |ui| bul::goster(&ui));
    bagla!(on_tb_git, |ui, y: i32| bul::git(&ui, y));
    bagla!(on_tb_degistir_bir, |ui| bul::degistir(&ui));
    bagla!(on_tb_tumunu, |ui| bul::tumunu(&ui));
    bagla!(on_tb_kapat, |ui| bul::kapat(&ui));
    bagla!(on_mg_tamam, |ui| mini::tamam(&ui));
    bagla!(on_mg_kaldir, |ui| mini::kaldir(&ui));
    bagla!(on_tad_sec, |ui, i: i32| adlar::sec_(&ui, i.max(0) as usize));
    bagla!(on_tad_kaydet, |ui| adlar::kaydet(&ui));
    bagla!(on_tad_sil, |ui, i: i32| adlar::sil(&ui, i.max(0) as usize));
    bagla!(on_tad_git, |ui, i: i32| adlar::git(&ui, i.max(0) as usize));
    bagla!(on_dv_temizle, |ui| dogrulama::temizle(&ui));
    bagla!(on_sayfa_ekle, |ui| sayfa_ekle(&ui));
    bagla!(on_sayfa_adlandir, |ui, i: i32, ad: SharedString| sayfa_adlandir(&ui, i.max(0) as usize, &ad));
    bagla!(on_sayfa_sil, |ui, i: i32| sayfa_sil(&ui, i.max(0) as usize));
    bagla!(on_sayfa_tasi, |ui, i: i32, j: i32| sayfa_tasi(&ui, i, j));
    bagla!(on_ad_git, |ui, m: SharedString| ad_git(&ui, &m));
    bagla!(on_yeni, |ui| crate::tablo_yeni(&ui));
    bagla!(on_ac, |ui| ac(&ui));
    bagla!(on_kaydet, |ui| kaydet(&ui));
    bagla!(on_farkli_kaydet, |ui| crate::tablo_farkli_kaydet(&ui));

    g.set_yakinlik(1.25);
    g.set_baslik_en((46.0f32 * 1.25).round());
    g.set_baslik_boy((26.0f32 * 1.25).round());
    sayfalari_goster(ui);
    ciz(ui);
    durumu_goster(ui);
}

#[cfg(test)]
mod testler {
    use super::*;

    /// Listedeki her ad işlev tablosunda aynı Türkçe adla bulunur (diğer dillerde
    /// gösterilen İngilizce ad doğru satırdan gelsin).
    #[test]
    fn islev_listesi_adlari() {
        for (a, _) in KATEGORILER.iter().flat_map(|(_, l)| l.iter()) {
            let i = formul::islev_bul(a).unwrap_or_else(|| panic!("{a}"));
            assert_eq!(formul::ISLEVLER[i].tr, *a);
        }
    }

    #[test]
    fn ondalik() {
        assert_eq!(ondalik_degistir("", true, &Deger::Sayi(1.5)), "0.00");
        assert_eq!(ondalik_degistir("0.00", false, &Deger::Bos), "0.0");
        assert_eq!(ondalik_degistir("0.0", false, &Deger::Bos), "0");
        assert_eq!(ondalik_degistir("#,##0", true, &Deger::Bos), "#,##0.0");
        assert_eq!(ondalik_degistir(gorunus::PARA, true, &Deger::Bos), "#,##0.000\\ \"₺\"");
    }

    #[test]
    fn seri() {
        assert_eq!(metin_ilerlet("Öğrenci 9", 2), "Öğrenci 11");
        assert_eq!(metin_ilerlet("Kasım", 3), "Şubat");
        assert_eq!(metin_ilerlet("pzt", 1), "Sal");
        assert_eq!(metin_ilerlet("Hafta 01", 1), "Hafta 02");
    }
}
