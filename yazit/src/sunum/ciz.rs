//! Slaytı piksel olarak çizer: düzenleme alanı, küçük resimler, sunum kipi
//! ve PDF aynı çizimi kullanır.

#![allow(clippy::needless_range_loop)]

use bacak_sdk::dil::tr;
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::{Rc, Weak};

use super::model::{parlaklik, Arka, Denklem, Dikey, Grafik, GrafikTur, Hiza, Medya, Nesne, Resim, Slayt, Sunum, Tur, Yazi, YerTutucu, EMU_PT};
use crate::denklem::{self as dk, D};
use super::sekil::{self, Yol};
use crate::belge;
use crate::duzen::{self, ZenginDilim};

/// Önceden çarpılmış RGBA.
pub struct Tuval {
    pub en: u32,
    pub boy: u32,
    pub veri: Vec<u8>,
}

impl Tuval {
    pub fn yeni(en: u32, boy: u32) -> Self {
        Tuval { en, boy, veri: vec![0; en as usize * boy as usize * 4] }
    }

    fn karistir(&mut self, x: i32, y: i32, rgb: u32, alfa: u32) {
        if x < 0 || y < 0 || x >= self.en as i32 || y >= self.boy as i32 || alfa == 0 {
            return;
        }
        let i = (y as usize * self.en as usize + x as usize) * 4;
        let ters = 255 - alfa;
        let c = [(rgb >> 16) & 255, (rgb >> 8) & 255, rgb & 255];
        for k in 0..3 {
            self.veri[i + k] = ((c[k] * alfa + self.veri[i + k] as u32 * ters) / 255) as u8;
        }
        self.veri[i + 3] = (alfa + self.veri[i + 3] as u32 * ters / 255) as u8;
    }

    /// Önceden çarpılmış pikseli üstüne koyar.
    fn ust(&mut self, x: i32, y: i32, p: [f32; 4]) {
        if x < 0 || y < 0 || x >= self.en as i32 || y >= self.boy as i32 || p[3] <= 0.0 {
            return;
        }
        let i = (y as usize * self.en as usize + x as usize) * 4;
        let ters = 1.0 - p[3] / 255.0;
        for k in 0..4 {
            self.veri[i + k] = (p[k] + self.veri[i + k] as f32 * ters).round().clamp(0.0, 255.0) as u8;
        }
    }

    pub fn doldur(&mut self, rgb: u32) {
        let c = [(rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8, 255];
        for p in self.veri.as_chunks_mut::<4>().0 {
            *p = c;
        }
    }

    pub fn dikdortgen(&mut self, x: f64, y: f64, w: f64, h: f64, rgb: u32, alfa: u32) {
        let (x0, y0) = (x.round() as i32, y.round() as i32);
        let (x1, y1) = ((x + w).round().max(x0 as f64 + 1.0) as i32, (y + h).round().max(y0 as f64 + 1.0) as i32);
        for yy in y0.max(0)..y1.min(self.boy as i32) {
            for xx in x0.max(0)..x1.min(self.en as i32) {
                self.karistir(xx, yy, rgb, alfa);
            }
        }
    }

    /// Piksel koordinatlı yolu doldurur (`cizgi` verilirse kontur).
    pub fn yol(&mut self, yol: &Yol, cizgi: Option<f64>, rgb: u32, alfa: u32) {
        let s = yol.svg();
        if s.is_empty() {
            return;
        }
        let (m, sol, ust, en, boy) = duzen::yol_maskesi(&s, 1.0, cizgi.map(|c| c as f32));
        for my in 0..boy as i32 {
            let ty = ust + my;
            if ty < 0 || ty >= self.boy as i32 {
                continue;
            }
            for mx in 0..en as i32 {
                let a = m[my as usize * en as usize + mx as usize] as u32;
                if a != 0 {
                    self.karistir(sol + mx, ty, rgb, a * alfa / 255);
                }
            }
        }
    }

    /// Yolu degradeyle doldurur; degrade (x, y, w, h) kutusuna göre, `don` derece döner.
    #[allow(clippy::too_many_arguments)]
    pub fn yol_degrade(&mut self, yol: &Yol, d: &super::model::Degrade, x: f64, y: f64, w: f64, h: f64, don: f64) {
        let s = yol.svg();
        if s.is_empty() || w <= 0.0 || h <= 0.0 {
            return;
        }
        let (m, sol, ust, en, boy) = duzen::yol_maskesi(&s, 1.0, None);
        let (cx, cy) = (x + w / 2.0, y + h / 2.0);
        let (ds, dc) = (-don.to_radians()).sin_cos();
        let (as_, ac) = d.aci.to_radians().sin_cos();
        // Doğrusal: kutunun köşelerinin degrade yönündeki izdüşüm aralığı.
        let iz = |u: f64, v: f64| u * ac + v * as_;
        let koseler = [iz(-w / 2.0, -h / 2.0), iz(w / 2.0, -h / 2.0), iz(-w / 2.0, h / 2.0), iz(w / 2.0, h / 2.0)];
        let (mn, mx) = koseler.iter().fold((f64::MAX, f64::MIN), |(a, b), &v| (a.min(v), b.max(v)));
        for my in 0..boy as i32 {
            let ty = ust + my;
            if ty < 0 || ty >= self.boy as i32 {
                continue;
            }
            for mxx in 0..en as i32 {
                let a = m[my as usize * en as usize + mxx as usize] as u32;
                if a == 0 {
                    continue;
                }
                let tx = sol + mxx;
                // Şeklin kendi (dönmemiş) eksenine geri çevir.
                let (px, py) = (tx as f64 + 0.5 - cx, ty as f64 + 0.5 - cy);
                let (u, v) = (px * dc - py * ds, px * ds + py * dc);
                let t = if d.yol {
                    // Merkezden kenara: elips uzaklığı.
                    ((u / (w / 2.0)).powi(2) + (v / (h / 2.0)).powi(2)).sqrt().min(1.0)
                } else {
                    (iz(u, v) - mn) / (mx - mn).max(1e-6)
                };
                self.karistir(tx, ty, d.renk(t), a);
            }
        }
    }

    /// Kaynağı (önceden çarpılmış) tam sayı konumuna olduğu gibi koyar.
    pub(crate) fn yapistir(&mut self, k: &Tuval, x: i32, y: i32) {
        for ky in 0..k.boy as i32 {
            for kx in 0..k.en as i32 {
                let i = (ky as usize * k.en as usize + kx as usize) * 4;
                let p = [k.veri[i] as f32, k.veri[i + 1] as f32, k.veri[i + 2] as f32, k.veri[i + 3] as f32];
                self.ust(x + kx, y + ky, p);
            }
        }
    }

    /// Kaynağın `kirp` (piksel: x0, y0, x1, y1) bölgesini (x, y, w, h) kutusuna
    /// ölçekleyip döndürerek çizer (çift doğrusal örnekleme).
    #[allow(clippy::too_many_arguments)]
    fn resim(&mut self, k: &Tuval, kirp: [f64; 4], x: f64, y: f64, w: f64, h: f64, don: f64, yatay: bool, dikey: bool) {
        if w < 0.5 || h < 0.5 || k.en == 0 || k.boy == 0 {
            return;
        }
        // Döndürmesiz, ölçeksiz: doğrudan.
        if don == 0.0 && !yatay && !dikey && kirp == [0.0, 0.0, k.en as f64, k.boy as f64] && (w - k.en as f64).abs() < 0.01 && (h - k.boy as f64).abs() < 0.01 {
            self.yapistir(k, x.round() as i32, y.round() as i32);
            return;
        }
        let f = sekil::yerlestir(x, y, w, h, don, false, false);
        let koseler = [f(0.0, 0.0), f(w, 0.0), f(w, h), f(0.0, h)];
        let x0 = koseler.iter().map(|p| p.0).fold(f64::MAX, f64::min).floor().max(0.0) as i32;
        let x1 = koseler.iter().map(|p| p.0).fold(f64::MIN, f64::max).ceil().min(self.en as f64) as i32;
        let y0 = koseler.iter().map(|p| p.1).fold(f64::MAX, f64::min).floor().max(0.0) as i32;
        let y1 = koseler.iter().map(|p| p.1).fold(f64::MIN, f64::max).ceil().min(self.boy as f64) as i32;
        let (s, c) = (don.to_radians().sin(), don.to_radians().cos());
        let (cx, cy) = (x + w / 2.0, y + h / 2.0);
        let (kw, kh) = (kirp[2] - kirp[0], kirp[3] - kirp[1]);
        let ornek = |u: f64, v: f64| -> [f32; 4] {
            let u = u.clamp(0.0, k.en as f64 - 1.0);
            let v = v.clamp(0.0, k.boy as f64 - 1.0);
            let (ux, vy) = (u.floor() as usize, v.floor() as usize);
            let (ax, ay) = ((u - ux as f64) as f32, (v - vy as f64) as f32);
            let ux1 = (ux + 1).min(k.en as usize - 1);
            let vy1 = (vy + 1).min(k.boy as usize - 1);
            let p = |xx: usize, yy: usize, kk: usize| k.veri[(yy * k.en as usize + xx) * 4 + kk] as f32;
            let mut o = [0.0f32; 4];
            for (kk, oo) in o.iter_mut().enumerate() {
                let ust = p(ux, vy, kk) * (1.0 - ax) + p(ux1, vy, kk) * ax;
                let alt = p(ux, vy1, kk) * (1.0 - ax) + p(ux1, vy1, kk) * ax;
                *oo = ust * (1.0 - ay) + alt * ay;
            }
            o
        };
        for py in y0..y1 {
            for px in x0..x1 {
                let (dx, dy) = (px as f64 + 0.5 - cx, py as f64 + 0.5 - cy);
                // Ters döndürme.
                let lx = dx * c + dy * s + w / 2.0;
                let ly = -dx * s + dy * c + h / 2.0;
                if lx < 0.0 || ly < 0.0 || lx >= w || ly >= h {
                    continue;
                }
                let lx = if yatay { w - lx } else { lx };
                let ly = if dikey { h - ly } else { ly };
                let u = kirp[0] + lx / w * kw - 0.5;
                let v = kirp[1] + ly / h * kh - 0.5;
                self.ust(px, py, ornek(u, v));
            }
        }
    }

    /// RGBA → slint resmi.
    pub fn slint(&self) -> slint::Image {
        let buf = slint::SharedPixelBuffer::<slint::Rgba8Pixel>::clone_from_slice(&self.veri, self.en, self.boy);
        slint::Image::from_rgba8_premultiplied(buf)
    }

    /// Saydam olmayan piksellerin kutusu (x, y, en, boy); hepsi saydamsa None.
    pub fn dolu_kutu(&self) -> Option<(u32, u32, u32, u32)> {
        let (mut x0, mut y0, mut x1, mut y1) = (u32::MAX, u32::MAX, 0, 0);
        for y in 0..self.boy {
            let satir = &self.veri[(y * self.en * 4) as usize..((y + 1) * self.en * 4) as usize];
            for (x, p) in satir.as_chunks::<4>().0.iter().enumerate() {
                if p[3] != 0 {
                    let x = x as u32;
                    x0 = x0.min(x);
                    x1 = x1.max(x);
                    y0 = y0.min(y);
                    y1 = y1.max(y);
                }
            }
        }
        (x0 <= x1).then(|| (x0, y0, x1 - x0 + 1, y1 - y0 + 1))
    }

    pub fn kirp(&self, x: u32, y: u32, en: u32, boy: u32) -> Tuval {
        let mut t = Tuval::yeni(en, boy);
        for r in 0..boy {
            let k = ((y + r) * self.en + x) as usize * 4;
            let d = (r * en) as usize * 4;
            t.veri[d..d + en as usize * 4].copy_from_slice(&self.veri[k..k + en as usize * 4]);
        }
        t
    }

    /// Merkezi çevresinde saat yönünde `aci` derece döndürülmüş kopya; kare tuval
    /// (kenar = köşegen), merkez aynı.
    pub fn donmus(&self, aci: f32) -> Tuval {
        let kenar = ((self.en as f32).hypot(self.boy as f32).ceil() as u32).max(1);
        let mut t = Tuval::yeni(kenar, kenar);
        let (s, c) = (-aci.to_radians()).sin_cos();
        let (mx, my) = (kenar as f32 / 2.0, kenar as f32 / 2.0);
        let (kx, ky) = (self.en as f32 / 2.0, self.boy as f32 / 2.0);
        let al = |x: i32, y: i32| -> [f32; 4] {
            if x < 0 || y < 0 || x >= self.en as i32 || y >= self.boy as i32 {
                return [0.0; 4];
            }
            let i = (y as usize * self.en as usize + x as usize) * 4;
            [self.veri[i] as f32, self.veri[i + 1] as f32, self.veri[i + 2] as f32, self.veri[i + 3] as f32]
        };
        for y in 0..kenar {
            for x in 0..kenar {
                let (dx, dy) = (x as f32 + 0.5 - mx, y as f32 + 0.5 - my);
                let sx = dx * c - dy * s + kx - 0.5;
                let sy = dx * s + dy * c + ky - 0.5;
                if sx < -1.0 || sy < -1.0 || sx > self.en as f32 || sy > self.boy as f32 {
                    continue;
                }
                let (x0, y0) = (sx.floor() as i32, sy.floor() as i32);
                let (fx, fy) = (sx - x0 as f32, sy - y0 as f32);
                let (a, b, cc, d) = (al(x0, y0), al(x0 + 1, y0), al(x0, y0 + 1), al(x0 + 1, y0 + 1));
                let i = (y as usize * kenar as usize + x as usize) * 4;
                for k in 0..4 {
                    let v = (a[k] * (1.0 - fx) + b[k] * fx) * (1.0 - fy) + (cc[k] * (1.0 - fx) + d[k] * fx) * fy;
                    t.veri[i + k] = v.round().clamp(0.0, 255.0) as u8;
                }
            }
        }
        t
    }

    /// Opak RGB (PDF için).
    pub fn rgb(&self) -> Vec<u8> {
        let mut v = Vec::with_capacity(self.veri.len() / 4 * 3);
        for p in self.veri.as_chunks::<4>().0 {
            let a = p[3] as u32;
            // Beyaz zemine karıştır.
            for k in 0..3 {
                v.push((p[k] as u32 + 255 - a).min(255) as u8);
            }
        }
        v
    }
}

// ---------------------------------------------------------------- resim önbelleği

/// Resmin adresi → (resim, çözülmüş piksel).
type ResimOnbellegi = HashMap<usize, (Weak<Resim>, Rc<Tuval>)>;

thread_local! {
    static RESIMLER: RefCell<ResimOnbellegi> = RefCell::new(HashMap::new());
}

/// Çözülmüş resim (en çok 2400 piksel; önbellekte).
fn cozulmus(r: &Rc<Resim>) -> Option<Rc<Tuval>> {
    let anahtar = Rc::as_ptr(r) as usize;
    if let Some(t) = RESIMLER.with(|m| m.borrow().get(&anahtar).filter(|(w, _)| w.upgrade().is_some_and(|x| Rc::ptr_eq(&x, r))).map(|(_, t)| t.clone())) {
        return Some(t);
    }
    let img = image::load_from_memory(&r.bayt).ok()?;
    let img = if img.width().max(img.height()) > 2400 { img.thumbnail(2400, 2400) } else { img };
    let rgba = img.to_rgba8();
    let (en, boy) = rgba.dimensions();
    let mut veri = rgba.into_raw();
    for p in veri.as_chunks_mut::<4>().0 {
        let a = p[3] as u32;
        for k in 0..3 {
            p[k] = (p[k] as u32 * a / 255) as u8;
        }
    }
    let t = Rc::new(Tuval { en, boy, veri });
    RESIMLER.with(|m| {
        let mut m = m.borrow_mut();
        m.retain(|_, (w, _)| w.strong_count() > 0);
        m.insert(anahtar, (Rc::downgrade(r), t.clone()));
    });
    Some(t)
}

// ---------------------------------------------------------------- yazı

fn belge_hizasi(h: Hiza) -> belge::Hiza {
    match h {
        Hiza::Sol => belge::Hiza::Sol,
        Hiza::Orta => belge::Hiza::Orta,
        Hiza::Sag => belge::Hiza::Sag,
        Hiza::IkiYana => belge::Hiza::IkiYana,
    }
}

/// Yazıyı `w` genişliğinde ayrı bir tuvale dizer: (tuval, yazının boyu).
/// `ipucu`: yazı boşsa onun yerine soluk gösterilen metin.
fn yazi_tuvali(y: &Yazi, w: f64, h: f64, k: f64, ipucu: Option<&str>) -> Tuval {
    let pt = EMU_PT * k * y.olcek;
    let ic = [y.bosluk[0] as f64 * k, y.bosluk[1] as f64 * k, y.bosluk[2] as f64 * k, y.bosluk[3] as f64 * k];
    let ic_w = (w - ic[0] - ic[2]).max(1.0);
    let ipucu_kip = ipucu.is_some() && y.bos_mu();
    // (x, y, tuval) parçaları
    let mut parcalar: Vec<(f64, f64, Tuval)> = Vec::new();
    let mut yy = 0.0;
    let mut sayac = [0u32; 9];
    for (pi, p) in y.paragraflar.iter().enumerate() {
        let d = (p.duzey as usize).min(8);
        let etiket = match p.madde {
            Some('#') => {
                sayac[d] += 1;
                sayac[d + 1..].iter_mut().for_each(|s| *s = 0);
                Some(format!("{}.", sayac[d]))
            }
            Some(c) => {
                sayac[d..].iter_mut().for_each(|s| *s = 0);
                Some(c.to_string())
            }
            None => {
                sayac[d..].iter_mut().for_each(|s| *s = 0);
                None
            }
        };
        let b = p.bicim();
        let sol = p.sol as f64 * k;
        let once = if pi == 0 { 0.0 } else { p.once as f64 * k * y.olcek };
        yy += once;
        let satir = (p.aralik.max(0.5) * 1.2) as f32;
        let metinler: Vec<(String, &super::model::Bicim)> = if ipucu_kip {
            if pi == 0 {
                vec![(ipucu.unwrap_or_default().to_string(), b)]
            } else {
                vec![]
            }
        } else if p.dilimler.is_empty() {
            vec![(String::new(), b)]
        } else {
            p.dilimler.iter().map(|d| (d.metin.clone(), &d.bicim)).collect()
        };
        let dilimler: Vec<ZenginDilim> = metinler
            .iter()
            .map(|(m, bc)| ZenginDilim {
                metin: m,
                boy: (bc.punto as f64 / 100.0 * pt) as f32,
                renk: if ipucu_kip { 0x9CA3AF } else { bc.renk },
                kalin: bc.kalin,
                italik: bc.italik,
                alti: bc.alti && !ipucu_kip,
                ustu: bc.ustu && !ipucu_kip,
                aile: bc.yazi_tipi.as_deref(),
            })
            .collect();
        if dilimler.is_empty() {
            continue;
        }
        let en = (ic_w - sol).max(1.0);
        let z = duzen::zengin_diz(&dilimler, belge_hizasi(p.hiza), if y.sar { Some(en as f32) } else { None }, satir, 1.0);
        let (zw, zh, zv) = z.piksel();
        let x = ic[0] + sol;
        if let Some(m) = etiket.filter(|_| !ipucu_kip && !p.metin().is_empty()) {
            let mb = ZenginDilim { metin: &m, boy: (b.punto as f64 / 100.0 * pt) as f32, renk: b.renk, kalin: false, italik: false, alti: false, ustu: false, aile: b.yazi_tipi.as_deref() };
            let mz = duzen::zengin_diz(std::slice::from_ref(&mb), belge::Hiza::Sol, None, satir, 1.0);
            let (mw, mh, mv) = mz.piksel();
            parcalar.push((ic[0] + sol - p.asili as f64 * k, yy, Tuval { en: mw, boy: mh, veri: mv }));
        }
        parcalar.push((x, yy, Tuval { en: zw, boy: zh, veri: zv }));
        yy += z.boy as f64 + p.sonra as f64 * k * y.olcek;
    }
    let toplam = yy;
    let alan = h - ic[1] - ic[3];
    let ust = ic[1]
        + match y.dikey {
            Dikey::Ust => 0.0,
            Dikey::Orta => (alan - toplam) / 2.0,
            Dikey::Alt => alan - toplam,
        };
    let tw = w.ceil().max(1.0) as u32;
    let th = h.ceil().max(1.0) as u32;
    let mut t = Tuval::yeni(tw, th.max((ust + toplam).ceil().max(1.0) as u32));
    let kaydir = if ust < 0.0 { -ust } else { 0.0 };
    for (x, py, p) in parcalar {
        t.yapistir(&p, x.round() as i32, (py + ust + kaydir).round() as i32);
    }
    // Taşan yazı da görünsün: tuvalin üstü kutunun üstüdür (ust < 0 ise yukarı taşar).
    if kaydir > 0.0 {
        t.boy = t.boy.max(1);
    }
    t
}

fn ipucu_metni(n: &Nesne) -> Option<&'static str> {
    match n.yer? {
        YerTutucu::Baslik => Some(tr("Başlık eklemek için dokunun")),
        YerTutucu::AltBaslik => Some(tr("Alt başlık eklemek için dokunun")),
        YerTutucu::Icerik => Some(tr("Metin eklemek için dokunun")),
    }
}

// ---------------------------------------------------------------- slayt

#[derive(Default, Clone, Copy)]
pub struct Secenek<'a> {
    /// Boş yer tutucularda ipucu ve kesik çerçeve (düzenleme görünümü).
    pub ipucu: bool,
    /// Yazısı düzenlenen nesne (yazısı çizilmez).
    pub gizle: Option<usize>,
    /// `gizle` tabloysa yalnız bu hücrenin (satır, sütun) yazısı gizlenir.
    pub hucre: Option<(usize, usize)>,
    /// Çizilmeyen nesneler (sunumda henüz girmemiş olanlar).
    pub saklanan: &'a [usize],
    /// Yalnız bu nesne, saydam zemine (animasyon katmanı).
    pub yalniz: Option<usize>,
}

/// Yazının kutu eninde kapladığı boy (EMU, iç boşluklar dahil).
pub fn yazi_boyu(y: &Yazi, en: i64) -> i64 {
    let k = 96.0 / 914_400.0;
    let mut y = y.clone();
    y.dikey = Dikey::Ust;
    let t = yazi_tuvali(&y, en as f64 * k, 1.0, k, None);
    ((t.boy as f64 + y.bosluk[3] as f64 * k) / k).round() as i64
}

/// Tek satır yazının resmi (piksel boyu, biçim, yazı ailesi).
#[allow(clippy::too_many_arguments)]
pub fn yazi_resmi(metin: &str, boy: f32, renk: u32, kalin: bool, italik: bool, alti: bool, ustu: bool, aile: Option<&str>) -> Tuval {
    let d = ZenginDilim { metin, boy: boy.max(4.0), renk, kalin, italik, alti, ustu, aile };
    let z = duzen::zengin_diz(std::slice::from_ref(&d), belge::Hiza::Sol, None, 1.15, 1.0);
    let (w, h, v) = z.piksel();
    Tuval { en: w, boy: h, veri: v }
}

/// Tek satırlık etiket; `en` verilirse o genişlikte sarar.
fn etiket(metin: &str, boy: f64, renk: u32, kalin: bool, en: Option<f64>, hiza: belge::Hiza) -> Tuval {
    let d = ZenginDilim { metin, boy: boy.max(4.0) as f32, renk, kalin, italik: false, alti: false, ustu: false, aile: None };
    let z = duzen::zengin_diz(std::slice::from_ref(&d), hiza, en.map(|e| e.max(1.0) as f32), 1.15, 1.0);
    let (w, h, v) = z.piksel();
    Tuval { en: w, boy: h, veri: v }
}

/// Eksen için yuvarlak adım.
fn guzel_adim(aralik: f64) -> f64 {
    let ham = (aralik / 5.0).max(1e-9);
    let us = 10f64.powf(ham.log10().floor());
    let m = ham / us;
    us * if m <= 1.0 {
        1.0
    } else if m <= 2.0 {
        2.0
    } else if m <= 2.5 {
        2.5
    } else if m <= 5.0 {
        5.0
    } else {
        10.0
    }
}

pub fn sayi_yazisi(v: f64) -> String {
    let s = if (v - v.round()).abs() < 1e-9 { format!("{}", v.round() as i64) } else { format!("{:.2}", v).trim_end_matches('0').trim_end_matches('.').to_string() };
    s.replace('.', ",")
}

fn daire(cx: f64, cy: f64, r: f64) -> Yol {
    sekil::yol("ellipse", 2.0 * r, 2.0 * r).donustur(|a, b| (a + cx - r, b + cy - r))
}

fn grafik_ciz(t: &mut Tuval, g: &Grafik, x: f64, y: f64, w: f64, h: f64, k: f64) {
    use std::f64::consts::PI;
    let pt = EMU_PT * k;
    let yazi = (12.0 * pt).max(5.0);
    let pay = 8.0 * pt;
    let (ux, mut uy, uw, mut uh) = (x + pay, y + pay, (w - 2.0 * pay).max(4.0), (h - 2.0 * pay).max(4.0));
    let renk = g.yazi_rengi;
    if !g.baslik.is_empty() {
        let e = etiket(&g.baslik, 18.0 * pt, renk, true, Some(uw), belge::Hiza::Orta);
        t.yapistir(&e, ux.round() as i32, uy.round() as i32);
        uy += e.boy as f64 + pay / 2.0;
        uh -= e.boy as f64 + pay / 2.0;
    }
    let pasta = g.tur == GrafikTur::Pasta;
    let ogeler: Vec<(String, u32)> = if pasta { g.kategoriler.iter().enumerate().map(|(i, c)| (c.clone(), g.dilim_rengi(i))).collect() } else { g.seriler.iter().map(|s| (s.ad.clone(), s.renk)).collect() };
    if g.gosterge && !ogeler.is_empty() {
        let etiketler: Vec<Tuval> = ogeler.iter().map(|(a, _)| etiket(a, yazi, renk, false, None, belge::Hiza::Sol)).collect();
        let kare = yazi * 0.7;
        let ara = yazi;
        let toplam: f64 = etiketler.iter().map(|e| kare + 4.0 * pt + e.en as f64 + ara).sum::<f64>() - ara;
        let satir = etiketler.iter().map(|e| e.boy).max().unwrap_or(0) as f64;
        let mut gx = (ux + (uw - toplam) / 2.0).max(ux);
        let gy = uy + uh - satir;
        for (e, (_, r)) in etiketler.iter().zip(&ogeler) {
            t.dikdortgen(gx, gy + (satir - kare) / 2.0, kare, kare, *r, 255);
            gx += kare + 4.0 * pt;
            t.yapistir(e, gx.round() as i32, gy.round() as i32);
            gx += e.en as f64 + ara;
        }
        uh -= satir + pay / 2.0;
    }
    if uh < 8.0 {
        return;
    }
    if pasta {
        let degerler: Vec<f64> = g.seriler.first().map(|s| s.degerler.iter().map(|v| v.max(0.0)).collect()).unwrap_or_default();
        let toplam: f64 = degerler.iter().sum();
        if toplam <= 0.0 {
            return;
        }
        let r = uw.min(uh) / 2.0 * 0.95;
        let (cx, cy) = (ux + uw / 2.0, uy + uh / 2.0);
        let mut a = -PI / 2.0;
        for (i, v) in degerler.iter().enumerate() {
            let aci = v / toplam * 2.0 * PI;
            if aci <= 0.0 {
                continue;
            }
            let mut yol = Yol::default();
            yol.0.push(sekil::Komut::M(cx, cy));
            let adim = (aci / (PI / 90.0)).ceil().max(1.0) as usize;
            for j in 0..=adim {
                let b = a + aci * j as f64 / adim as f64;
                yol.0.push(sekil::Komut::L(cx + r * b.cos(), cy + r * b.sin()));
            }
            yol.0.push(sekil::Komut::Z);
            let dr = g.dilim_rengi(i);
            t.yol(&yol, None, dr, 255);
            t.yol(&yol, Some((1.5 * pt).max(1.0)), 0xFFFFFF, 255);
            if aci > 0.3 {
                let orta = a + aci / 2.0;
                let yuzde = format!("%{}", sayi_yazisi((v / toplam * 1000.0).round() / 10.0));
                let yr = if super::model::parlaklik(dr) < 0.55 { 0xFFFFFF } else { 0x1F2937 };
                let e = etiket(&yuzde, yazi, yr, true, None, belge::Hiza::Sol);
                let (lx, ly) = (cx + r * 0.62 * orta.cos(), cy + r * 0.62 * orta.sin());
                t.yapistir(&e, (lx - e.en as f64 / 2.0).round() as i32, (ly - e.boy as f64 / 2.0).round() as i32);
            }
            a += aci;
        }
        return;
    }
    // Eksenli grafikler
    let hepsi: Vec<f64> = g.seriler.iter().flat_map(|s| s.degerler.iter().copied()).filter(|v| v.is_finite()).collect();
    let mut alt = hepsi.iter().copied().fold(0.0f64, f64::min);
    let mut ust = hepsi.iter().copied().fold(0.0f64, f64::max);
    if ust - alt < 1e-9 {
        ust = alt + 1.0;
    }
    let adim = guzel_adim(ust - alt);
    alt = (alt / adim).floor() * adim;
    ust = (ust / adim).ceil() * adim;
    let mut isaretler = Vec::new();
    let mut v = alt;
    while v <= ust + adim * 0.01 {
        isaretler.push(v);
        v += adim;
    }
    let deger_etiketleri: Vec<Tuval> = isaretler.iter().map(|v| etiket(&sayi_yazisi(*v), yazi, renk, false, None, belge::Hiza::Sol)).collect();
    let n = g.kategoriler.len().max(g.seriler.iter().map(|s| s.degerler.len()).max().unwrap_or(0)).max(1);
    let ns = g.seriler.len().max(1);
    let izgara = |t: &mut Tuval, x: f64, y: f64, w: f64, h: f64| t.dikdortgen(x, y, w.max(1.0), h.max(1.0), renk, 45);
    if g.tur == GrafikTur::Cubuk {
        // Kategoriler solda (ilki altta), değerler altta.
        let kat_en = (uw * 0.3).min(g.kategoriler.iter().map(|c| etiket(c, yazi, renk, false, None, belge::Hiza::Sol).en as f64).fold(0.0, f64::max));
        let deger_boy = deger_etiketleri.iter().map(|e| e.boy).max().unwrap_or(0) as f64;
        let (px, py, pw, ph) = (ux + kat_en + 6.0 * pt, uy, uw - kat_en - 6.0 * pt, uh - deger_boy - 4.0 * pt);
        if pw < 4.0 || ph < 4.0 {
            return;
        }
        let xd = |v: f64| px + (v - alt) / (ust - alt) * pw;
        for (v, e) in isaretler.iter().zip(&deger_etiketleri) {
            let gx = xd(*v);
            izgara(t, gx, py, 1.0, ph);
            t.yapistir(e, (gx - e.en as f64 / 2.0).round() as i32, (py + ph + 4.0 * pt).round() as i32);
        }
        let grup = ph / n as f64;
        let cubuk = grup * 0.7 / ns as f64;
        for c in 0..n {
            let gy = py + ph - (c + 1) as f64 * grup;
            if let Some(ad) = g.kategoriler.get(c) {
                let e = etiket(ad, yazi, renk, false, Some(kat_en), belge::Hiza::Sag);
                t.yapistir(&e, (ux + kat_en - e.en as f64).round() as i32, (gy + (grup - e.boy as f64) / 2.0).round() as i32);
            }
            for (si, s) in g.seriler.iter().enumerate() {
                let v = s.degerler.get(c).copied().unwrap_or(0.0);
                let (a, b) = (xd(0.0f64.max(alt)), xd(v));
                let cy = gy + grup * 0.15 + (ns - 1 - si) as f64 * cubuk;
                t.dikdortgen(a.min(b), cy, (b - a).abs(), cubuk, s.renk, 255);
            }
        }
        izgara(t, xd(0.0f64.max(alt)), py, 1.0, ph);
        return;
    }
    let deger_en = deger_etiketleri.iter().map(|e| e.en).max().unwrap_or(0) as f64;
    let kat_boy = (yazi * 2.6).min(uh * 0.3);
    let (px, py, pw, ph) = (ux + deger_en + 6.0 * pt, uy, uw - deger_en - 6.0 * pt, uh - kat_boy);
    if pw < 4.0 || ph < 4.0 {
        return;
    }
    let yd = |v: f64| py + ph - (v - alt) / (ust - alt) * ph;
    for (v, e) in isaretler.iter().zip(&deger_etiketleri) {
        let gy = yd(*v);
        izgara(t, px, gy, pw, 1.0);
        t.yapistir(e, (px - 6.0 * pt - e.en as f64).round() as i32, (gy - e.boy as f64 / 2.0).round() as i32);
    }
    let grup = pw / n as f64;
    for c in 0..n {
        if let Some(ad) = g.kategoriler.get(c) {
            let e = etiket(ad, yazi, renk, false, Some(grup), belge::Hiza::Orta);
            t.yapistir(&e, (px + c as f64 * grup).round() as i32, (py + ph + 4.0 * pt).round() as i32);
        }
    }
    // Birleşik grafikte sütun seriler önce, çizgi seriler üstte.
    let seri_turu = |s: &super::model::Seri| s.tur.unwrap_or(g.tur);
    let sutunlar: Vec<&super::model::Seri> = g.seriler.iter().filter(|s| matches!(seri_turu(s), GrafikTur::Sutun | GrafikTur::Cubuk)).collect();
    if !sutunlar.is_empty() {
        let cubuk = grup * 0.7 / sutunlar.len() as f64;
        for c in 0..n {
            for (si, s) in sutunlar.iter().enumerate() {
                let v = s.degerler.get(c).copied().unwrap_or(0.0);
                let (a, b) = (yd(0.0f64.max(alt)), yd(v));
                let cx = px + c as f64 * grup + grup * 0.15 + si as f64 * cubuk;
                t.dikdortgen(cx, a.min(b), cubuk, (b - a).abs(), s.renk, 255);
            }
        }
    }
    {
        for s in g.seriler.iter().filter(|s| !matches!(seri_turu(s), GrafikTur::Sutun | GrafikTur::Cubuk)) {
            let mut yol = Yol::default();
            let noktalar: Vec<(f64, f64)> = (0..n).map(|c| (px + (c as f64 + 0.5) * grup, yd(s.degerler.get(c).copied().unwrap_or(0.0)))).collect();
            for (i, (a, b)) in noktalar.iter().enumerate() {
                yol.0.push(if i == 0 { sekil::Komut::M(*a, *b) } else { sekil::Komut::L(*a, *b) });
            }
            t.yol(&yol, Some((2.25 * pt).max(1.5)), s.renk, 255);
            for (a, b) in noktalar {
                t.yol(&daire(a, b, (3.0 * pt).max(2.0)), None, s.renk, 255);
            }
        }
    }
    izgara(t, px, yd(0.0f64.max(alt)), pw, 1.0);
}

fn kesik_cerceve(t: &mut Tuval, x: f64, y: f64, w: f64, h: f64) {
    let (p, b): (f64, f64) = (6.0, 4.0);
    let mut a = 0.0;
    while a < w {
        t.dikdortgen(x + a, y, b.min(w - a), 1.0, 0x9CA3AF, 255);
        t.dikdortgen(x + a, y + h - 1.0, b.min(w - a), 1.0, 0x9CA3AF, 255);
        a += p + b;
    }
    let mut a = 0.0;
    while a < h {
        t.dikdortgen(x, y + a, 1.0, b.min(h - a), 0x9CA3AF, 255);
        t.dikdortgen(x + w - 1.0, y + a, 1.0, b.min(h - a), 0x9CA3AF, 255);
        a += p + b;
    }
}

fn nesne_ciz(t: &mut Tuval, n: &Nesne, k: f64, sec: &Secenek, yazi_gizli: bool) {
    let (x, y, w, h) = (n.x as f64 * k, n.y as f64 * k, n.en as f64 * k, n.boy as f64 * k);
    let yerles = sekil::yerlestir(x, y, w, h, n.don, n.yatay_cevir, n.dikey_cevir);
    let cizgi_px = n.cizgi.map(|(_, kal)| (kal as f64 * k).max(1.0));
    match &n.tur {
        Tur::Sekil(_) | Tur::Ozel(_) => {
            let yerel = match &n.tur {
                Tur::Sekil(p) => sekil::yol(p, w, h),
                Tur::Ozel(s) => Yol::coz(s).donustur(|a, b| (a * w, b * h)),
                _ => unreachable!(),
            };
            let yol = yerel.donustur(&yerles);
            if let Some(dg) = &n.degrade {
                t.yol_degrade(&yol, dg, x, y, w, h, n.don);
            } else if let Some(d) = n.dolgu {
                t.yol(&yol, None, d, 255);
            }
            if let (Some((r, _)), Some(c)) = (n.cizgi, cizgi_px) {
                t.yol(&yol, Some(c), r, 255);
            }
        }
        Tur::Cizgi => {
            let mut yol = Yol::default();
            yol.0.push(sekil::Komut::M(0.0, 0.0));
            yol.0.push(sekil::Komut::L(w, h));
            let yol = yol.donustur(&yerles);
            let (r, _) = n.cizgi.unwrap_or((0, 12_700));
            t.yol(&yol, Some(cizgi_px.unwrap_or(1.0)), r, 255);
        }
        Tur::Resim(r, kirp) => {
            if let Some(img) = cozulmus(r) {
                let (iw, ih) = (img.en as f64, img.boy as f64);
                let kp = [kirp[0] * iw, kirp[1] * ih, iw - kirp[2] * iw, ih - kirp[3] * ih];
                t.resim(&img, kp, x, y, w, h, n.don, n.yatay_cevir, n.dikey_cevir);
            } else {
                t.dikdortgen(x, y, w, h, 0xE5E7EB, 255);
            }
            if let (Some((r, _)), Some(c)) = (n.cizgi, cizgi_px) {
                t.yol(&sekil::yol("rect", w, h).donustur(&yerles), Some(c), r, 255);
            }
        }
        Tur::Tablo(tb) => {
            const B: i64 = 1_000_000;
            let kutu = |r: usize, c: usize| {
                let (hx, hy, hw, hh) = tb.hucre_kutusu(r, c, B, B);
                (x + hx * w / B as f64, y + hy * h / B as f64, hw * w / B as f64, hh * h / B as f64)
            };
            for (ri, (_, hucreler)) in tb.satirlar.iter().enumerate() {
                for (i, hc) in hucreler.iter().enumerate() {
                    if hc.ortulu || i >= tb.sutunlar.len() {
                        continue;
                    }
                    let (xx, yy, ww, hh) = kutu(ri, i);
                    if let Some(d) = hc.dolgu {
                        t.dikdortgen(xx, yy, ww, hh, d, 255);
                    }
                    if !(yazi_gizli && sec.hucre.is_none_or(|h| h == (ri, i))) {
                        let yt = yazi_tuvali(&hc.yazi, ww, hh, k, None);
                        t.yapistir(&yt, xx.round() as i32, yy.round() as i32);
                    }
                }
            }
            // Kenarlar: her hücrenin çevresi (birleşimin içinden çizgi geçmez).
            if let Some((kr, kal)) = tb.kenar {
                let c = (kal as f64 * k).max(1.0);
                for (ri, (_, hucreler)) in tb.satirlar.iter().enumerate() {
                    for (i, hc) in hucreler.iter().enumerate() {
                        if hc.ortulu || i >= tb.sutunlar.len() {
                            continue;
                        }
                        let (xx, yy, ww, hh) = kutu(ri, i);
                        t.dikdortgen(xx - c / 2.0, yy - c / 2.0, ww + c, c, kr, 255);
                        t.dikdortgen(xx - c / 2.0, yy + hh - c / 2.0, ww + c, c, kr, 255);
                        t.dikdortgen(xx - c / 2.0, yy - c / 2.0, c, hh + c, kr, 255);
                        t.dikdortgen(xx + ww - c / 2.0, yy - c / 2.0, c, hh + c, kr, 255);
                    }
                }
            }
            return;
        }
        Tur::Grafik(gr) => {
            // Grafik alanının zemini ve çerçevesi (hesap tablosundaki grafikte beyaz).
            if let Some(d) = n.dolgu {
                t.dikdortgen(x, y, w, h, d, 255);
            }
            if let Some((r, _)) = n.cizgi {
                t.dikdortgen(x, y, w, 1.0, r, 255);
                t.dikdortgen(x, y + h - 1.0, w, 1.0, r, 255);
                t.dikdortgen(x, y, 1.0, h, r, 255);
                t.dikdortgen(x + w - 1.0, y, 1.0, h, r, 255);
            }
            grafik_ciz(t, gr, x, y, w, h, k);
            return;
        }
        Tur::Grup(_) => {
            for c in n.grup_cocuklari() {
                nesne_ciz(t, &c, k, &Secenek { ipucu: false, ..*sec }, false);
            }
            return;
        }
        Tur::Medya(m) => {
            medya_ciz(t, m, x, y, w, h, n.don, &yerles);
            if let (Some((r, _)), Some(c)) = (n.cizgi, cizgi_px) {
                t.yol(&sekil::yol("rect", w, h).donustur(&yerles), Some(c), r, 255);
            }
            return;
        }
        Tur::Denklem(d) => {
            if let Some(dl) = &n.dolgu {
                t.yol(&sekil::yol("rect", w, h).donustur(&yerles), None, *dl, 255);
            }
            let boy = d.punto as f64 / 100.0 * EMU_PT * k;
            let mut kt = denklem_tuvali(&d.metin, boy, d.renk);
            // Kutuya sığmıyorsa küçült.
            let oran = (w / kt.t.en.max(1) as f64).min(h / kt.t.boy.max(1) as f64);
            if oran < 0.98 {
                kt = denklem_tuvali(&d.metin, boy * oran.max(0.05), d.renk);
            }
            let (tw, th) = (kt.t.en as f64, kt.t.boy as f64);
            let (cx, cy) = (x + w / 2.0, y + h / 2.0);
            t.resim(&kt.t, [0.0, 0.0, tw, th], cx - tw / 2.0, cy - th / 2.0, tw, th, n.don, false, false);
            return;
        }
        Tur::Bilinmeyen(ad) => {
            t.dikdortgen(x, y, w, h, 0xF3F4F6, 255);
            kesik_cerceve(t, x, y, w, h);
            let d = ZenginDilim { metin: ad, boy: (14.0 * EMU_PT * k).max(4.0) as f32, renk: 0x6B7280, kalin: false, italik: true, alti: false, ustu: false, aile: None };
            let z = duzen::zengin_diz(std::slice::from_ref(&d), belge::Hiza::Orta, Some(w.max(1.0) as f32), 1.2, 1.0);
            let (zw, zh, zv) = z.piksel();
            t.yapistir(&Tuval { en: zw, boy: zh, veri: zv }, x.round() as i32, (y + (h - zh as f64) / 2.0).round() as i32);
            return;
        }
    }
    // Yazı
    if let Some(yz) = &n.yazi {
        let ipucu = if sec.ipucu { ipucu_metni(n) } else { None };
        if yazi_gizli {
            return;
        }
        if yz.bos_mu() && ipucu.is_none() {
            return;
        }
        if sec.ipucu && yz.bos_mu() && n.dolgu.is_none() && n.cizgi.is_none() && n.yer.is_some() {
            kesik_cerceve(t, x, y, w, h);
        }
        if yz.yon == 90 || yz.yon == 270 {
            // Dikey yazı: kutunun yan yatmışı üstüne dizilip döndürülür.
            let yt = yazi_tuvali(yz, h, w, k, ipucu);
            let (cx, cy) = (x + w / 2.0, y + h / 2.0);
            let (tw, th) = (yt.en as f64, yt.boy as f64);
            let don = n.don + if yz.yon == 90 { 90.0 } else { 270.0 };
            t.resim(&yt, [0.0, 0.0, tw, th], cx - h / 2.0, cy - w / 2.0, h, th.max(w), don, false, false);
            return;
        }
        let yt = yazi_tuvali(yz, w, h, k, ipucu);
        if n.don == 0.0 {
            // Yukarı taşma: yazı kutunun üstünden başlıyorsa tuval de oradan.
            let tasma = (yt.boy as f64 - h).max(0.0);
            let ust = match yz.dikey {
                Dikey::Alt => y - tasma,
                Dikey::Orta => y - tasma / 2.0,
                Dikey::Ust => y,
            };
            t.yapistir(&yt, x.round() as i32, ust.round() as i32);
        } else {
            let tw = yt.en as f64;
            let th = yt.boy as f64;
            t.resim(&yt, [0.0, 0.0, tw, th], x, y, tw, th, n.don, false, false);
        }
    }
}

/// Nesneleri saydam `en`×`boy` tuvale çizer (`k` piksel/EMU; konumlar tuvale göre).
/// Hesap tablosunun çizim katmanı bunu kullanır.
pub fn nesneler_tuvali(nesneler: &[Nesne], en: u32, boy: u32, k: f64) -> Tuval {
    let mut t = Tuval::yeni(en.max(1), boy.max(1));
    for n in nesneler {
        nesne_ciz(&mut t, n, k, &Secenek::default(), false);
    }
    t
}

/// `i`. slaytı `en_px` genişliğinde çizer.
pub fn ciz(s: &Sunum, i: usize, en_px: u32, sec: &Secenek) -> Tuval {
    let en_px = en_px.max(8);
    let k = en_px as f64 / s.en.max(1) as f64;
    let boy_px = ((s.boy as f64 * k).round() as u32).max(1);
    let mut t = Tuval::yeni(en_px, boy_px);
    let Some(sl) = s.slaytlar.get(i) else {
        t.doldur(0xFFFFFF);
        return t;
    };
    if let Some(y) = sec.yalniz {
        if let Some(n) = sl.nesneler.get(y) {
            nesne_ciz(&mut t, n, k, sec, false);
        }
        return t;
    }
    match &sl.arka {
        Arka::Renk(c) => t.doldur(*c),
        Arka::Resim(r) => {
            t.doldur(0xFFFFFF);
            if let Some(img) = cozulmus(r) {
                let (iw, ih) = (img.en as f64, img.boy as f64);
                t.resim(&img, [0.0, 0.0, iw, ih], 0.0, 0.0, en_px as f64, boy_px as f64, 0.0, false, false);
            }
        }
    }
    if !sl.asil_gizle {
        for n in s.asil.nesneler.iter().filter(|n| n.yer.is_none()) {
            nesne_ciz(&mut t, n, k, &Secenek::default(), false);
        }
    }
    for (ni, n) in sl.nesneler.iter().enumerate() {
        if sec.saklanan.contains(&ni) {
            continue;
        }
        nesne_ciz(&mut t, n, k, sec, sec.gizle == Some(ni));
    }
    altbilgi_ciz(&mut t, s, i, k);
    t
}

/// Başlık slaytı: alt başlık yer tutucusu olan slayt.
pub fn baslik_slayti(sl: &Slayt) -> bool {
    sl.nesneler.iter().any(|n| n.yer == Some(YerTutucu::AltBaslik))
}

/// Alt bilgi kutuları (sol tarih, orta metin, sağ numara): (x, y, en, boy) EMU.
pub fn altbilgi_kutulari(en: i64, boy: i64) -> [(i64, i64, i64, i64); 3] {
    let (y, h) = (boy * 92 / 100, boy * 6 / 100);
    let k = en / 16;
    [(k, y, en * 7 / 32, h), (en * 11 / 32, y, en * 10 / 32, h), (en - k - en * 7 / 32, y, en * 7 / 32, h)]
}

/// Alt bilginin bugünkü tarih yazısı.
pub fn bugun() -> String {
    chrono::Local::now().format("%d.%m.%Y").to_string()
}

/// Slaytın alt bilgi yazıları: (tarih, metin, numara).
pub fn altbilgi_metinleri(s: &Sunum, i: usize) -> [Option<String>; 3] {
    let a = &s.altbilgi;
    let Some(sl) = s.slaytlar.get(i) else { return [None, None, None] };
    if !a.var() || (a.baslikta_gizle && baslik_slayti(sl)) {
        return [None, None, None];
    }
    [
        a.tarih.then(|| if a.tarih_metni.trim().is_empty() { bugun() } else { a.tarih_metni.clone() }),
        (a.altbilgi && !a.metin.trim().is_empty()).then(|| a.metin.clone()),
        a.numara.then(|| (i + 1).to_string()),
    ]
}

/// Alt bilgi yazısının rengi: koyu zeminde açık gri.
pub fn altbilgi_rengi(sl: &Slayt) -> u32 {
    match &sl.arka {
        Arka::Renk(r) if parlaklik(*r) < 0.5 => 0xD1D5DB,
        _ => 0x6B7280,
    }
}

fn altbilgi_ciz(t: &mut Tuval, s: &Sunum, i: usize, k: f64) {
    let metinler = altbilgi_metinleri(s, i);
    if metinler.iter().all(Option::is_none) {
        return;
    }
    let renk = altbilgi_rengi(&s.slaytlar[i]);
    let kutular = altbilgi_kutulari(s.en, s.boy);
    let boy = 12.0 * EMU_PT * k;
    for (j, m) in metinler.iter().enumerate() {
        let Some(m) = m else { continue };
        let (x, y, w, h) = kutular[j];
        let (x, y, w, h) = (x as f64 * k, y as f64 * k, w as f64 * k, h as f64 * k);
        let hiza = [belge::Hiza::Sol, belge::Hiza::Orta, belge::Hiza::Sag][j];
        let e = etiket(m, boy, renk, false, Some(w), hiza);
        t.yapistir(&e, x.round() as i32, (y + (h - e.boy as f64) / 2.0).round() as i32);
    }
}

// ---------------------------------------------------------------- medya

#[allow(clippy::too_many_arguments)]
fn medya_ciz(t: &mut Tuval, m: &Medya, x: f64, y: f64, w: f64, h: f64, don: f64, yerles: &impl Fn(f64, f64) -> (f64, f64)) {
    let poster = m.poster.as_ref().and_then(cozulmus);
    match &poster {
        Some(img) => {
            let (iw, ih) = (img.en as f64, img.boy as f64);
            t.resim(img, [0.0, 0.0, iw, ih], x, y, w, h, don, false, false);
        }
        None => {
            let zemin = if m.video { 0x111827 } else { 0xE5E7EB };
            t.yol(&sekil::yol("roundRect", w, h).donustur(yerles), None, zemin, 255);
        }
    }
    // Ortada oynat düğmesi; seste nota.
    let r = (w.min(h) * 0.22).clamp(4.0, 60.0);
    let (cx, cy) = yerles(w / 2.0, h / 2.0);
    let daire = daire(cx, cy, r);
    t.yol(&daire, None, 0x000000, 110);
    let mut uc = Yol::default();
    uc.0.push(sekil::Komut::M(cx - r * 0.32, cy - r * 0.5));
    uc.0.push(sekil::Komut::L(cx + r * 0.55, cy));
    uc.0.push(sekil::Komut::L(cx - r * 0.32, cy + r * 0.5));
    uc.0.push(sekil::Komut::Z);
    t.yol(&uc, None, 0xFFFFFF, 255);
    if !m.video && poster.is_none() {
        let e = etiket("♪", r * 1.1, 0x374151, true, None, belge::Hiza::Sol);
        t.yapistir(&e, (x + 6.0).round() as i32, (y + 2.0).round() as i32);
    }
}

// ---------------------------------------------------------------- denklem

/// Dizilmiş denklem parçası: tuval ve taban çizgisinin üstten uzaklığı.
pub struct DKutu {
    pub t: Tuval,
    pub taban: f64,
}

fn dk_metin(m: &str, boy: f64, renk: u32, italik: bool) -> DKutu {
    let t = yazi_resmi(m, boy as f32, renk, false, italik, false, false, Some("DejaVu Serif"));
    let taban = t.boy as f64 * 0.78;
    DKutu { t, taban }
}

fn dk_bos(en: f64, boy: f64) -> DKutu {
    DKutu { t: Tuval::yeni(en.ceil().max(1.0) as u32, 1), taban: 0.0 }.yukseklik(boy)
}

impl DKutu {
    fn yukseklik(self, boy: f64) -> DKutu {
        let mut t = Tuval::yeni(self.t.en, (boy * 1.1).ceil().max(1.0) as u32);
        t.yapistir(&self.t, 0, 0);
        DKutu { t, taban: boy * 0.86 }
    }
}

/// Parçaları taban çizgisinde yan yana dizer.
fn dk_yatay(v: Vec<DKutu>) -> DKutu {
    if v.is_empty() {
        return DKutu { t: Tuval::yeni(1, 1), taban: 1.0 };
    }
    let ust = v.iter().map(|k| k.taban).fold(0.0, f64::max);
    let alt = v.iter().map(|k| k.t.boy as f64 - k.taban).fold(0.0, f64::max);
    let en: u32 = v.iter().map(|k| k.t.en).sum();
    let mut t = Tuval::yeni(en.max(1), (ust + alt).ceil().max(1.0) as u32);
    let mut x = 0;
    for k in &v {
        t.yapistir(&k.t, x, (ust - k.taban).round() as i32);
        x += k.t.en as i32;
    }
    DKutu { t, taban: ust }
}

fn dk_dizi(v: &[D], boy: f64, renk: u32) -> DKutu {
    let mut parcalar = Vec::new();
    for d in v {
        match d {
            D::Metin(m) => {
                let m = m.replace('-', "−").replace('*', "·");
                if matches!(m.as_str(), "=" | "+" | "−" | "±" | "×" | "÷" | "<" | ">" | "≤" | "≥" | "≠" | "≈" | "·" | "→") {
                    // İkili işleç: iki yanında boşluk (baştaki eksi bitişik).
                    let bas = parcalar.is_empty();
                    if !bas {
                        parcalar.push(dk_bos(boy * 0.22, boy));
                    }
                    parcalar.push(dk_metin(&m, boy, renk, false));
                    if !bas {
                        parcalar.push(dk_bos(boy * 0.22, boy));
                    }
                } else {
                    // Tek harfli değişkenler italik.
                    let italik = m.chars().count() == 1 && m.chars().all(|c| c.is_ascii_alphabetic());
                    parcalar.push(dk_metin(&m, boy, renk, italik));
                }
            }
            d => parcalar.push(dk_dugum(d, boy, renk)),
        }
    }
    dk_yatay(parcalar)
}

fn dk_dugum(d: &D, boy: f64, renk: u32) -> DKutu {
    match d {
        D::Metin(_) => dk_dizi(std::slice::from_ref(d), boy, renk),
        D::Grup(v) => dk_dizi(v, boy, renk),
        D::Parantez(v) => {
            let ic = dk_dizi(v, boy, renk);
            let h = ic.t.boy as f64;
            // Parantezler içeriğin boyuna uzar.
            let pb = (h / 1.15).max(boy);
            let sol = dk_metin("(", pb, renk, false);
            let sag = dk_metin(")", pb, renk, false);
            let hiza = |p: DKutu| -> DKutu {
                let orta = p.t.boy as f64 / 2.0;
                DKutu { taban: ic.taban - h / 2.0 + orta, t: p.t }
            };
            let (sol, sag) = (hiza(sol), hiza(sag));
            dk_yatay(vec![sol, ic, sag])
        }
        D::Kesir(a, b) => {
            let k = boy * 0.92;
            let (pay, payda) = (dk_dizi(&dk::ic(a), k, renk), dk_dizi(&dk::ic(b), k, renk));
            let pad = boy * 0.15;
            let en = pay.t.en.max(payda.t.en) as f64 + 2.0 * pad;
            let kal = (boy * 0.06).max(1.0);
            let ara = boy * 0.12;
            let cy = pay.t.boy as f64 + ara;
            let h = cy + kal + ara + payda.t.boy as f64;
            let mut t = Tuval::yeni(en.ceil() as u32, h.ceil().max(1.0) as u32);
            t.yapistir(&pay.t, ((en - pay.t.en as f64) / 2.0).round() as i32, 0);
            t.dikdortgen(pad * 0.5, cy, en - pad, kal, renk, 255);
            t.yapistir(&payda.t, ((en - payda.t.en as f64) / 2.0).round() as i32, (cy + kal + ara).round() as i32);
            DKutu { t, taban: cy + kal / 2.0 + boy * 0.28 }
        }
        D::Ust(g, u) => {
            if let D::Alt(g2, a) = g.as_ref() {
                let govde = dk_dugum(g2, boy, renk);
                let (us, al) = (dk_dizi(&dk::ic(u), boy * 0.65, renk), dk_dizi(&dk::ic(a), boy * 0.65, renk));
                return dk_ust_alt(govde, Some(us), Some(al), boy);
            }
            let govde = dk_dugum(g, boy, renk);
            let us = dk_dizi(&dk::ic(u), boy * 0.65, renk);
            dk_ust_alt(govde, Some(us), None, boy)
        }
        D::Alt(g, a) => {
            let govde = dk_dugum(g, boy, renk);
            let al = dk_dizi(&dk::ic(a), boy * 0.65, renk);
            dk_ust_alt(govde, None, Some(al), boy)
        }
        D::Kok(k) => {
            let ic = dk_dizi(&dk::ic(k), boy, renk);
            let (iw, ih) = (ic.t.en as f64, ic.t.boy as f64);
            let pay = boy * 0.12;
            let isaret = boy * 0.55;
            let kal = (boy * 0.06).max(1.0);
            let h = ih + pay + kal;
            let en = isaret + iw + pay;
            let mut t = Tuval::yeni(en.ceil() as u32, (h + kal).ceil() as u32);
            let mut y = Yol::default();
            y.0.push(sekil::Komut::M(0.0, h * 0.62));
            y.0.push(sekil::Komut::L(isaret * 0.25, h * 0.55));
            y.0.push(sekil::Komut::L(isaret * 0.55, h - kal));
            y.0.push(sekil::Komut::L(isaret * 0.92, kal / 2.0));
            y.0.push(sekil::Komut::L(en, kal / 2.0));
            t.yol(&y, Some(kal), renk, 255);
            t.yapistir(&ic.t, isaret.round() as i32, (pay + kal).round() as i32);
            DKutu { t, taban: ic.taban + pay + kal }
        }
    }
}

fn dk_ust_alt(govde: DKutu, us: Option<DKutu>, al: Option<DKutu>, boy: f64) -> DKutu {
    let gw = govde.t.en as f64;
    let sag = us.as_ref().map_or(0, |k| k.t.en).max(al.as_ref().map_or(0, |k| k.t.en)) as f64;
    // Üst simgenin tabanı gövde tabanından 0,45 boy yukarıda; alt simgeninki 0,25 aşağıda.
    let us_taban = govde.taban - boy * 0.45;
    let al_taban = govde.taban + boy * 0.25;
    let ust = us.as_ref().map_or(0.0, |k| (k.taban - us_taban).max(0.0));
    let alt_son = al.as_ref().map_or(govde.t.boy as f64, |k| (al_taban + k.t.boy as f64 - k.taban).max(govde.t.boy as f64));
    let h = ust + alt_son;
    let mut t = Tuval::yeni((gw + sag + boy * 0.05).ceil() as u32, h.ceil().max(1.0) as u32);
    t.yapistir(&govde.t, 0, ust.round() as i32);
    if let Some(k) = &us {
        t.yapistir(&k.t, gw.round() as i32, (ust + us_taban - k.taban).round() as i32);
    }
    if let Some(k) = &al {
        t.yapistir(&k.t, gw.round() as i32, (ust + al_taban - k.taban).round() as i32);
    }
    DKutu { t, taban: ust + govde.taban }
}

/// Denklemin resmi (`boy` piksel yazı boyu).
pub fn denklem_tuvali(metin: &str, boy: f64, renk: u32) -> DKutu {
    let boy = boy.max(3.0);
    if metin.trim().is_empty() {
        return dk_metin(tr("Denklem"), boy, 0x9CA3AF, true);
    }
    dk_dizi(&dk::agac(metin), boy, renk)
}

/// Denklemin doğal ölçüsü (EMU).
pub fn denklem_olcusu(d: &Denklem) -> (i64, i64) {
    let k = 96.0 / 914_400.0;
    let t = denklem_tuvali(&d.metin, d.punto as f64 / 100.0 * EMU_PT * k, d.renk);
    (((t.t.en as f64 + 8.0) / k).round() as i64, ((t.t.boy as f64 + 8.0) / k).round() as i64)
}

#[cfg(test)]
mod testler {
    use super::*;
    use crate::sunum::model::*;

    #[test]
    fn slayt_cizimi() {
        let mut s = Sunum::yeni();
        let sl = &mut s.slaytlar[0];
        sl.nesneler[0].yazi.as_mut().unwrap().paragraflar[0].dilimler.push(Dilim { metin: "Merhaba".into(), bicim: Bicim { punto: 4400, renk: 0xFF0000, ..Bicim::default() } });
        let mut kare = Nesne::yeni(Tur::Sekil("rect".into()), 0, 0, s.en / 4, s.boy / 4);
        kare.dolgu = Some(0x0000FF);
        sl.nesneler.push(kare);
        let t = ciz(&s, 0, 400, &Secenek::default());
        assert_eq!((t.en, t.boy), (400, 225));
        // Sol üst köşe mavi, sağ alt köşe beyaz.
        assert_eq!(&t.veri[(10 * 400 + 10) * 4..(10 * 400 + 10) * 4 + 3], &[0, 0, 255]);
        let i = (220 * 400 + 395) * 4;
        assert_eq!(&t.veri[i..i + 3], &[255, 255, 255]);
        // Başlıkta kırmızı yazı pikseli var.
        let kirmizi = t.veri.as_chunks::<4>().0.iter().any(|p| p[0] > 200 && p[1] < 80 && p[2] < 80);
        assert!(kirmizi);
    }
}
