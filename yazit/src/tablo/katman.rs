//! Izgaranın resim katmanları: desenli ve degrade dolgular, çizimler
//! (şekil, resim, grafik). Resimler önbellekte tutulur.

use std::cell::RefCell;
use std::collections::HashMap;

use super::model::{Cizim, OzelDolgu, DESENLER};
use crate::sunum::ciz;

/// Eğik yazı önbelleğinin anahtarı: metin, boy (×100), renk, biçim bitleri, açı, aile.
type YaziAnahtari = (String, u32, u32, u8, u8, String);

thread_local! {
    static DOLGULAR: RefCell<HashMap<(OzelDolgu, u32, u32), slint::Image>> = RefCell::new(HashMap::new());
    static YAZILAR: RefCell<HashMap<YaziAnahtari, (slint::Image, f32, f32)>> = RefCell::new(HashMap::new());
}

/// Excel metin açısı (1–90 saat tersine, 91–180 saat yönünde 1–90) ile döndürülmüş
/// yazı resmi ve boyu (piksel). `bit`: 1 kalın, 2 italik, 4 altı, 8 üstü çizili.
pub fn egik_yazi(metin: &str, boy: f32, renk: u32, bit: u8, aci: u8, aile: &str) -> Option<(slint::Image, f32, f32)> {
    let anahtar = (metin.to_string(), (boy * 100.0) as u32, renk, bit, aci, aile.to_string());
    if let Some(r) = YAZILAR.with(|m| m.borrow().get(&anahtar).cloned()) {
        return Some(r);
    }
    let t = ciz::yazi_resmi(metin, boy, renk, bit & 1 != 0, bit & 2 != 0, bit & 4 != 0, bit & 8 != 0, (!aile.is_empty()).then_some(aile));
    if t.en == 0 || t.boy == 0 {
        return None;
    }
    // ciz::Tuval::donmus saat yönünde döndürür.
    let derece = if aci <= 90 { -(aci as f32) } else { (aci - 90) as f32 };
    let d = t.donmus(derece);
    let (x, y, w, h) = d.dolu_kutu()?;
    let k = d.kirp(x, y, w, h);
    let r = (k.slint(), w as f32, h as f32);
    YAZILAR.with(|m| {
        let mut m = m.borrow_mut();
        if m.len() > 512 {
            m.clear();
        }
        m.insert(anahtar, r.clone());
    });
    Some(r)
}

/// Veri çubuğu resmi: renkten açık tona yatay degrade (Excel'in varsayılanı).
pub fn veri_cubugu(renk: u32, en: f32, boy: f32) -> slint::Image {
    let acik = super::xlsx::karisim(0xFFFFFF, renk, 0.85);
    dolgu(&OzelDolgu::Dogrusal { aci: 0, duraklar: std::rc::Rc::from(vec![(0u16, renk), (1000u16, acik)]) }, en, boy).0
}

/// 8×8 desen: (x, y) ön renkte mi.
fn desen_noktasi(ad: &str, x: i32, y: i32) -> bool {
    let (a, b) = ((x - y).rem_euclid(4), (x + y).rem_euclid(4));
    match ad {
        "darkDown" => a < 2,
        "darkUp" => b < 2,
        "lightDown" => a == 0,
        "lightUp" => b == 0,
        "darkHorizontal" => y % 4 < 2,
        "darkVertical" => x % 4 < 2,
        "lightHorizontal" => y % 4 == 0,
        "lightVertical" => x % 4 == 0,
        "darkGrid" => (x / 2 + y / 2) % 2 == 0,
        "lightGrid" => x % 4 == 0 || y % 4 == 0,
        "darkTrellis" => !(x % 4 == 1 && y % 2 == 1 || x % 4 == 3 && y % 2 == 0),
        "lightTrellis" => a == 0 || b == 0,
        "mediumGray" => (x + y) % 2 == 0,
        "darkGray" => !(x % 2 == 1 && y % 2 == 1),
        "lightGray" => (x % 4 == 0 && y % 2 == 0) || (x % 4 == 2 && y % 2 == 1),
        "gray125" => (x % 4 == 0 && y % 4 == 0) || (x % 4 == 2 && y % 4 == 2),
        "gray0625" => x % 4 == 0 && y % 4 == 0 && (x + y) % 8 == 0,
        _ => true,
    }
}

fn rgba(r: u32) -> [u8; 4] {
    [(r >> 16) as u8, (r >> 8) as u8, r as u8, 255]
}

/// Duraklar arasında `t` (0–1) konumunun rengi.
fn durak_rengi(d: &[(u16, u32)], t: f32) -> u32 {
    let t = (t.clamp(0.0, 1.0) * 1000.0) as u16;
    if t <= d[0].0 {
        return d[0].1;
    }
    for w in d.windows(2) {
        let ((p0, c0), (p1, c1)) = (w[0], w[1]);
        if t <= p1 {
            let k = if p1 > p0 { (t - p0) as f32 / (p1 - p0) as f32 } else { 1.0 };
            return super::xlsx::karisim(c1, c0, k);
        }
    }
    d[d.len() - 1].1
}

/// Desen (döşenir, 8×8) ya da degrade (`en`×`boy`) resmi; ikincisinde doseme false.
pub fn dolgu(o: &OzelDolgu, en: f32, boy: f32) -> (slint::Image, bool) {
    let doseme = matches!(o, OzelDolgu::Desen { .. });
    // Degrade küçük çizilip gerilir.
    let (w, h) = if doseme { (8, 8) } else { ((en.round() as u32).clamp(1, 256), (boy.round() as u32).clamp(1, 256)) };
    let anahtar = (o.clone(), w, h);
    if let Some(r) = DOLGULAR.with(|m| m.borrow().get(&anahtar).cloned()) {
        return (r, doseme);
    }
    let mut buf = slint::SharedPixelBuffer::<slint::Rgba8Pixel>::new(w, h);
    let veri = buf.make_mut_bytes();
    for y in 0..h {
        for x in 0..w {
            let (xf, yf) = ((x as f32 + 0.5) / w as f32, (y as f32 + 0.5) / h as f32);
            let r = match o {
                OzelDolgu::Desen { tur, on, arka } => {
                    if desen_noktasi(DESENLER.get(*tur as usize).copied().unwrap_or("solid"), x as i32, y as i32) {
                        *on
                    } else {
                        *arka
                    }
                }
                OzelDolgu::Dogrusal { aci, duraklar } => {
                    let (s, c) = (*aci as f32).to_radians().sin_cos();
                    // Köşelerin izdüşümüne göre 0–1.
                    let iz = |a: f32, b: f32| a * c + b * s;
                    let koseler = [iz(0.0, 0.0), iz(1.0, 0.0), iz(0.0, 1.0), iz(1.0, 1.0)];
                    let mn = koseler.iter().copied().fold(f32::MAX, f32::min);
                    let mx = koseler.iter().copied().fold(f32::MIN, f32::max);
                    durak_rengi(duraklar, (iz(xf, yf) - mn) / (mx - mn).max(1e-6))
                }
                OzelDolgu::Yol { kutu, duraklar } => {
                    let [l, t, r, b] = kutu.map(|v| v as f32 / 1000.0);
                    let uzak = |v: f32, a: f32, z: f32| {
                        if v < a {
                            (a - v) / a.max(1e-6)
                        } else if v > z {
                            (v - z) / (1.0 - z).max(1e-6)
                        } else {
                            0.0
                        }
                    };
                    durak_rengi(duraklar, uzak(xf, l, r.max(l)).max(uzak(yf, t, b.max(t))))
                }
            };
            let i = ((y * w + x) * 4) as usize;
            veri[i..i + 4].copy_from_slice(&rgba(r));
        }
    }
    let r = slint::Image::from_rgba8(buf);
    DOLGULAR.with(|m| {
        let mut m = m.borrow_mut();
        if m.len() > 512 {
            m.clear();
        }
        m.insert(anahtar, r.clone());
    });
    (r, doseme)
}

/// Çizimin çevresinde bırakılacak boşluk (yatay, dikey): çizgi kalınlığı,
/// döndürme ve kutudan taşan yazı için.
pub fn pay(c: &Cizim, en: f32, boy: f32, taban: f32) -> (f32, f32) {
    let donmus = c.nesneler.iter().any(|n| n.don != 0.0);
    if donmus {
        let m = en.max(boy) * 0.5 + taban;
        return (m, m);
    }
    let yazili = c.nesneler.iter().any(|n| n.yazi.as_ref().is_some_and(|y| !y.bos_mu()));
    (taban, if yazili { (boy * 1.5).max(40.0) + taban } else { taban })
}

/// Çizimi `en`×`boy` piksele (yakınlık dahil) çizer; konumu (pay_x, pay_y)'den başlar.
pub fn cizim(c: &Cizim, en: f32, boy: f32, (pay_x, pay_y): (f32, f32)) -> Option<slint::Image> {
    if en < 1.0 || boy < 1.0 {
        return None;
    }
    // Nesneleri EMU'da çapa kutusuna ölçekle: k piksel/EMU, yazı boyları yakınlıkla.
    let k = (en as f64 / c.en.max(1) as f64).min(boy as f64 / c.boy.max(1) as f64);
    let sx = en as f64 / (c.en.max(1) as f64 * k);
    let sy = boy as f64 / (c.boy.max(1) as f64 * k);
    let (px, py) = (pay_x as f64 / k, pay_y as f64 / k);
    let nesneler: Vec<_> = c
        .nesneler
        .iter()
        .map(|n| {
            let mut n = n.clone();
            n.x = (n.x as f64 * sx + px).round() as i64;
            n.y = (n.y as f64 * sy + py).round() as i64;
            n.en = (n.en as f64 * sx).round() as i64;
            n.boy = (n.boy as f64 * sy).round() as i64;
            n
        })
        .collect();
    let w = (en + 2.0 * pay_x).ceil() as u32;
    let h = (boy + 2.0 * pay_y).ceil() as u32;
    if w as u64 * h as u64 > 40_000_000 {
        return None;
    }
    let t = ciz::nesneler_tuvali(&nesneler, w, h, k);
    // Boş kenarlar kırpılmaz: konum hesabı çağıranda (pay) yapılıyor.
    Some(t.slint())
}
