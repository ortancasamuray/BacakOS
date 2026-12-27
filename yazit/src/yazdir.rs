//! Yazdırma: belge sayfalara bölünür, her sayfa 200 dpi resim olarak çizilip
//! PDF'e konur; PDF CUPS'a (`lp`) gönderilir ya da dosyaya kaydedilir.
//!
//! Yazıt ekranda sayfalamadığı için sayfa bölme burada yapılır: paragraflar
//! satır aralarından bölünür; resim, şekil ve grafik bölünmez. Çıktı her
//! zaman açık renklidir (koyu belge yalnız ekrandadır), sayfa rengi basılmaz
//! (Word'ün varsayılanı gibi).

use bacak_sdk::dil::{tr, trf};
use std::cell::{Cell, RefCell};
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use slint::{ComponentHandle, ModelRc, SharedString, VecModel};

use crate::belge::{Bilgi, BlokTuru, Hiza, Paragraf, Sayfa, Stil, Tur, TWIP};
use crate::duzen::{self, DuzYazi};
use crate::nesne::Nesne;
use crate::{bildir, durum, Uygulama};

const DPI: f32 = 200.0;
/// Mantıksal pikselden (96 dpi) baskı pikseline.
const S: f32 = DPI / 96.0;
const SOLUK: u32 = 0x595959;
const VURGU: u32 = 0x1f7ae0;
/// Önizlemenin yüksekliği (piksel).
const ONIZLEME_BOY: u32 = 640;

// ---------------------------------------------------------------- çizim

/// Alfa maskesi: (veri, sol, üst, en, boy).
type Maske = (Vec<u8>, i32, i32, u32, u32);

/// Önceden çarpılmış RGBA tuval (baskı pikseli).
pub(crate) struct Tuval {
    pub en: u32,
    pub boy: u32,
    pub veri: Vec<u8>,
}

impl Tuval {
    pub(crate) fn yeni(en: u32, boy: u32, dolu: u8) -> Self {
        Tuval { en, boy, veri: vec![dolu; (en as usize) * (boy as usize) * 4] }
    }

    /// `rgb` rengini `alfa` saydamlığıyla üstüne karıştırır.
    fn nokta(&mut self, x: i32, y: i32, rgb: u32, alfa: u32) {
        if x < 0 || y < 0 || x >= self.en as i32 || y >= self.boy as i32 || alfa == 0 {
            return;
        }
        let i = ((y as usize) * (self.en as usize) + x as usize) * 4;
        let ters = 255 - alfa;
        let renk = [(rgb >> 16) & 255, (rgb >> 8) & 255, rgb & 255];
        for (k, c) in renk.iter().enumerate() {
            self.veri[i + k] = ((c * alfa + self.veri[i + k] as u32 * ters) / 255) as u8;
        }
        self.veri[i + 3] = (alfa + self.veri[i + 3] as u32 * ters / 255) as u8;
    }

    pub(crate) fn dikdortgen(&mut self, x: f32, y: f32, en: f32, boy: f32, rgb: u32, alfa: u32) {
        let (x0, y0) = (x.round() as i32, y.round() as i32);
        let x1 = (x + en).round().max(x0 as f32 + 1.0) as i32;
        let y1 = (y + boy).round().max(y0 as f32 + 1.0) as i32;
        for yy in y0..y1 {
            for xx in x0..x1 {
                self.nokta(xx, yy, rgb, alfa);
            }
        }
    }

    /// `yol_maskesi` çıktısını (dx, dy) kaydırarak `rgb` ile boyar.
    fn maske(&mut self, mk: &Maske, dx: i32, dy: i32, rgb: u32, alfa: u32) {
        let (m, sol, ust, en, boy) = mk;
        let (x, y, en) = (dx + sol, dy + ust, *en);
        for my in 0..*boy as i32 {
            for mx in 0..en as i32 {
                let a = m[(my as usize) * (en as usize) + mx as usize] as u32 * alfa / 255;
                self.nokta(x + mx, y + my, rgb, a);
            }
        }
    }

    /// Önceden çarpılmış RGBA kaynağın `y0..y1` satırlarını (x, y)'ye koyar;
    /// `alfa` bütün kaynağı saydamlaştırır (gölge için).
    /// Kutuya kırparak yapıştırır: (x0, y0, x1, y1) hedef pikseli.
    pub(crate) fn yapistir_kutu(&mut self, k: (u32, u32, &[u8]), x: i32, y: i32, kutu: (i32, i32, i32, i32)) {
        let (ken, kboy, kv) = k;
        let (x0, y0, x1, y1) = (kutu.0.max(0), kutu.1.max(0), kutu.2.min(self.en as i32), kutu.3.min(self.boy as i32));
        for ky in 0..kboy as i32 {
            let ty = y + ky;
            if ty < y0 || ty >= y1 {
                continue;
            }
            for kx in 0..ken as i32 {
                let tx = x + kx;
                if tx < x0 || tx >= x1 {
                    continue;
                }
                let i = ((ky as usize) * (ken as usize) + kx as usize) * 4;
                let a = kv[i + 3] as u32;
                if a == 0 {
                    continue;
                }
                let j = ((ty as usize) * (self.en as usize) + tx as usize) * 4;
                let ters = 255 - a;
                for c in 0..3 {
                    self.veri[j + c] = (kv[i + c] as u32 + self.veri[j + c] as u32 * ters / 255).min(255) as u8;
                }
            }
        }
    }

    fn yapistir(&mut self, k: (u32, u32, &[u8]), x: i32, y: i32, y0: u32, y1: u32, alfa: u32) {
        let (ken, kboy, kv) = k;
        for ky in y0..y1.min(kboy) {
            let ty = y + (ky - y0) as i32;
            if ty < 0 || ty >= self.boy as i32 {
                continue;
            }
            for kx in 0..ken {
                let tx = x + kx as i32;
                if tx < 0 || tx >= self.en as i32 {
                    continue;
                }
                let i = ((ky as usize) * (ken as usize) + kx as usize) * 4;
                let a = kv[i + 3] as u32 * alfa / 255;
                if a == 0 {
                    continue;
                }
                let j = ((ty as usize) * (self.en as usize) + tx as usize) * 4;
                let ters = 255 - a;
                for c in 0..3 {
                    let kaynak = kv[i + c] as u32 * alfa / 255;
                    self.veri[j + c] = (kaynak + self.veri[j + c] as u32 * ters / 255).min(255) as u8;
                }
                self.veri[j + 3] = (a + self.veri[j + 3] as u32 * ters / 255) as u8;
            }
        }
    }

    fn dizim(&mut self, z: &duzen::Dizim, x: f32, y: f32, alfa: u32) {
        let (en, boy, v) = z.piksel();
        self.yapistir((en, boy, &v), x.round() as i32, y.round() as i32, 0, boy, alfa);
    }

    /// SVG yolunu (x, y)'ye `olcek` ile çizer; `renk` (rgb, alfa).
    fn yol(&mut self, yol: &str, x: f32, y: f32, olcek: f32, cizgi: Option<f32>, renk: (u32, u32)) {
        if yol.is_empty() {
            return;
        }
        let mk = duzen::yol_maskesi(yol, olcek, cizgi);
        self.maske(&mk, x.round() as i32, y.round() as i32, renk.0, renk.1);
    }
}

fn yazi(metin: &str, boy: f32, renk: u32, hiza: Hiza) -> DuzYazi<'_> {
    DuzYazi { metin, boy, renk, kalin: false, italik: false, aile: None, hiza }
}

// ---------------------------------------------------------------- sayfalama

/// Bir paragrafın baskı görüntüsü: sayfa eninde, bölünebileceği yerlerle.
struct Blok {
    tuval: Tuval,
    /// Bölünebilecek satırlar (y, ilk bölümün yüksekliği); artan.
    kesimler: Vec<u32>,
    sayfa_sonu: bool,
}

/// Düzen ölçüleri (mantıksal piksel).
struct Olcu {
    sayfa_en: f32,
    sol: f32,
    alan: f32,
    satir_no: bool,
}

fn blok(p: &Paragraf, etiket: Option<&str>, kenar: i32, o: &Olcu, satir_sayaci: &mut i32) -> Blok {
    let en_px = (o.sayfa_en * S).round() as u32;
    if p.tur == Tur::Blok && p.blok == BlokTuru::SayfaSonu {
        return Blok { tuval: Tuval::yeni(en_px, 0, 0), kesimler: Vec::new(), sayfa_sonu: true };
    }
    if let (BlokTuru::Tablo, Some(t)) = (p.blok, &p.tablo) {
        // Tablo satır aralarından bölünebilir.
        let y = crate::cizelge::diz(t, o.alan, 1.0, S);
        let (en, boy, v) = y.piksel(t, false);
        let toplam = boy + (8.0 * S) as u32;
        let mut tuval = Tuval::yeni(en_px, toplam, 0);
        tuval.yapistir((en, boy, &v), (o.sol * S).round() as i32, 0, 0, boy, 255);
        let mut kesimler: Vec<u32> = y.satir_kesimleri(t).iter().map(|k| k.round() as u32 + 1).filter(|k| *k > 0 && *k < toplam).collect();
        kesimler.push(toplam);
        kesimler.dedup();
        return Blok { tuval, kesimler, sayfa_sonu: false };
    }
    let kutulu = p.tur == Tur::Kilitli || (p.tur == Tur::Blok && p.blok == BlokTuru::Genel);
    let cizili = p.tur == Tur::Blok && p.blok != BlokTuru::Genel;
    let pay = if kutulu || cizili { 8.0 } else { 0.0 };
    let pay_ust = if kutulu || cizili { 4.0 } else { 0.0 };
    let (_, sag_girinti, once, sonra) = crate::tasarim::etkin(p);
    let (girinti, once, sonra) = (p.kutu_sol() as f32 / TWIP, once as f32 / TWIP, sonra as f32 / TWIP);
    let sag_girinti = sag_girinti.max(0) as f32 / TWIP;
    let ic_x = o.sol + pay;
    let ic_en = o.alan - 2.0 * pay;

    // Önce ölçülür (yükseklik), sonra çizilir: çizim işleri sırayla kaydedilir.
    type Is = Box<dyn FnOnce(&mut Tuval)>;
    let mut isler: Vec<(f32, Is)> = Vec::new();
    let mut y = pay_ust;
    let mut kesimler_mant: Vec<f32> = Vec::new();

    if cizili {
        let icerik_boy = match p.blok {
            BlokTuru::Cizgi => {
                let yy = y;
                isler.push((yy, Box::new(move |t| t.dikdortgen(ic_x * S, (yy + (18.0 - 1.5) / 2.0) * S, ic_en * S, 1.5 * S, 0x808080, 255))));
                18.0
            }
            BlokTuru::Resim => resim_isi(p, ic_x, ic_en, y, &mut isler),
            BlokTuru::Nesne => nesne_isi(p, ic_x, ic_en, y, &mut isler),
            _ => 0.0,
        };
        y += icerik_boy;
    }

    y += once;
    if !cizili {
        if let Some(z) = crate::dizim_kur(p, 1.0, S) {
            let mut x = ic_x + if p.stil == Stil::Alinti { 32.0 } else { 0.0 } + girinti;
            let satir_y = y;
            let mut satir_boy = z.boy;
            if p.stil == Stil::Alinti {
                let (bx, by, bb) = (x, satir_y, z.boy);
                isler.push((by, Box::new(move |t| t.dikdortgen(bx * S, by * S, 3.0 * S, bb * S, VURGU, 255))));
                x += 3.0 + 8.0;
            }
            if p.buyuk != 0 && !p.harf.is_empty() {
                let harf_en = crate::harf_eni(p);
                let kalin = matches!(p.stil, Stil::Baslik1 | Stil::Baslik2 | Stil::Baslik3) || p.bicim_konumda(0).kalin_mi(p.stil);
                let d = duzen::duz_diz(&DuzYazi { kalin, ..yazi(&p.harf, duzen::stil_boyu(p.stil) * 3.2, 0x1a1c22, Hiza::Sol) }, None, S);
                satir_boy = satir_boy.max(d.boy);
                let hx = if p.buyuk == 2 { x + harf_en - d.en } else { x };
                isler.push((satir_y, Box::new(move |t| t.dizim(&d, hx * S, satir_y * S, 255))));
                x += harf_en + 8.0;
            }
            if let (Some(l), Some(e)) = (p.liste_bilgisi(), etiket) {
                x += l.duzey.min(crate::liste::EN_COK_DUZEY) as f32 * crate::liste::DUZEY_GIRINTISI;
                let en = crate::liste::etiket_eni(l);
                let d = duzen::duz_diz(&yazi(e, duzen::stil_boyu(Stil::Normal), 0x1a1c22, Hiza::Sol), None, S);
                let mx = x + en - d.en;
                // İlk satırın ortasında (satır aralığı büyükse de).
                let my = satir_y + (z.satirlar().first().map_or(d.boy, |s| s.1) - d.boy).max(0.0) / 2.0;
                isler.push((satir_y, Box::new(move |t| t.dizim(&d, mx * S, my * S, 255))));
                x += en + 8.0;
            }
            let satirlar = z.satirlar();
            // Büyük harfin yanındaki satırlar bölünmesin.
            if p.buyuk == 0 || p.harf.is_empty() {
                kesimler_mant.extend(satirlar.iter().map(|(ly, lb)| satir_y + ly + lb));
            }
            if o.satir_no && crate::tasarim::numarali_satir(p, Some(&z)) > 0 {
                let ilk = *satir_sayaci;
                *satir_sayaci += crate::tasarim::numarali_satir(p, Some(&z));
                let nx = o.sol - 34.0;
                for (k, (ly, lb)) in satirlar.iter().enumerate() {
                    let d = duzen::duz_diz(&yazi(&(ilk + k as i32).to_string(), 11.0, SOLUK, Hiza::Sag), Some(28.0), S);
                    let ny = satir_y + ly + (lb - d.boy) / 2.0;
                    isler.push((ny, Box::new(move |t| t.dizim(&d, nx * S, ny * S, 255))));
                }
            }
            let tx = x;
            isler.push((satir_y, Box::new(move |t| t.dizim(&z, tx * S, satir_y * S, 255))));
            y += satir_boy;
        }
    }
    let metin_alti = y;
    y += sonra;

    // Kenarlık ve gölge (metnin altında): birleşik kenarda boşluk da kutuda.
    if let (Some(k), true) = (p.kenarlik, kenar & crate::kenarlik::VAR != 0) {
        let x0 = o.sol + girinti - 4.0;
        let x1 = o.sol + o.alan - sag_girinti + 4.0;
        let y0 = if kenar & crate::kenarlik::UST_BIRLESIK != 0 { 0.0 } else { (pay_ust + once - 4.0).max(0.0) };
        let y1 = if kenar & crate::kenarlik::ALT_BIRLESIK != 0 { y } else { metin_alti + 4.0 };
        y = y.max(y1);
        let c = crate::kenarlik::kalinlik_px(&k);
        let mut kutu: Isler = Vec::new();
        if let Some(g) = k.golge {
            kutu.push((y0, Box::new(move |t| t.dikdortgen(x0 * S, y0 * S, (x1 - x0) * S, (y1 - y0) * S, g, 255))));
        }
        let r = k.renk;
        for (bit, (cx, cy, cw, ch)) in [
            (1, (x0, y0, x1 - x0, c)),
            (2, (x0, y1 - c, x1 - x0, c)),
            (4, (x0, y0, c, y1 - y0)),
            (8, (x1 - c, y0, c, y1 - y0)),
        ] {
            if kenar & bit != 0 {
                kutu.push((cy, Box::new(move |t| t.dikdortgen(cx * S, cy * S, cw * S, ch * S, r, 255))));
            }
        }
        kutu.append(&mut isler);
        isler = kutu;
    }

    let boy = (y * S).ceil().max(1.0) as u32;
    let mut tuval = Tuval::yeni(en_px, boy, 0);
    for (_, is) in isler {
        is(&mut tuval);
    }
    let mut kesimler: Vec<u32> = kesimler_mant.into_iter().map(|k| (k * S).round() as u32).filter(|k| *k > 0 && *k < boy).collect();
    kesimler.push(boy);
    kesimler.dedup();
    Blok { tuval, kesimler, sayfa_sonu: false }
}

type Isler = Vec<(f32, Box<dyn FnOnce(&mut Tuval)>)>;

fn resim_isi(p: &Paragraf, ic_x: f32, ic_en: f32, y: f32, isler: &mut Isler) -> f32 {
    let Some(r) = p.resim.as_deref() else { return 0.0 };
    let en = r.en.min(ic_en).max(1.0);
    let boy = en * r.boy / r.en.max(1.0);
    let x = match p.hiza {
        Hiza::Orta => ic_x + (ic_en - en) / 2.0,
        Hiza::Sag => ic_x + ic_en - en,
        _ => ic_x,
    };
    match image::load_from_memory(&r.veri) {
        Ok(img) => {
            let (w, h) = ((en * S).round().max(1.0) as u32, (boy * S).round().max(1.0) as u32);
            let mut rgba = image::imageops::resize(&img.into_rgba8(), w, h, image::imageops::FilterType::Triangle).into_raw();
            for px in rgba.as_chunks_mut::<4>().0 {
                let a = px[3] as u32;
                for c in &mut px[..3] {
                    *c = (*c as u32 * a / 255) as u8;
                }
            }
            isler.push((y, Box::new(move |t| t.yapistir((w, h, &rgba), (x * S).round() as i32, (y * S).round() as i32, 0, h, 255))));
        }
        Err(_) => {
            let d = duzen::duz_diz(&yazi(tr("Resim gösterilemiyor"), 12.0, SOLUK, Hiza::Orta), Some(en), S);
            let yy = y + (boy - d.boy) / 2.0;
            isler.push((yy, Box::new(move |t| t.dizim(&d, x * S, yy * S, 255))));
        }
    }
    boy
}

fn nesne_isi(p: &Paragraf, ic_x: f32, ic_en: f32, y: f32, isler: &mut Isler) -> f32 {
    let normal = duzen::stil_boyu(Stil::Normal);
    match p.nesne.as_deref() {
        Some(n @ (Nesne::Cizim(_) | Nesne::Grafik(_))) => {
            let ((parcalar, yazilar), (en, boy)) = match n {
                Nesne::Cizim(c) => (c.cizim(), (c.en, c.boy)),
                Nesne::Grafik(g) => (g.cizim(), (crate::nesne::GRAFIK_EN, crate::nesne::GRAFIK_BOY)),
                _ => unreachable!(),
            };
            let sc = (ic_en / en.max(1.0)).min(1.0);
            let (w, h) = (en * sc, boy * sc);
            let x = match p.hiza {
                Hiza::Sol => ic_x,
                Hiza::Sag => ic_x + ic_en - w,
                _ => ic_x + (ic_en - w) / 2.0,
            };
            let k = sc * S;
            for c in parcalar {
                isler.push((
                    y,
                    Box::new(move |t| {
                        if let Some(d) = c.dolgu {
                            t.yol(&c.yol, x * S, y * S, k, None, (d, 255));
                        }
                        if let Some(r) = c.cizgi {
                            t.yol(&c.yol, x * S, y * S, k, Some(c.kalinlik), (r, 255));
                        }
                    }),
                ));
            }
            for t in yazilar {
                if t.bos || t.metin.is_empty() {
                    continue;
                }
                let hiza = match t.hiza {
                    0 => Hiza::Sol,
                    2 => Hiza::Sag,
                    _ => Hiza::Orta,
                };
                let dy = DuzYazi { kalin: t.kalin, italik: t.italik, ..yazi(&t.metin, t.punto * sc, t.renk, hiza) };
                let d = duzen::duz_diz(&dy, Some(t.en * sc), S);
                let (tx, ty) = (x + t.x * sc, y + t.y * sc + (t.boy * sc - d.boy) / 2.0);
                if t.golge {
                    let g = duzen::duz_diz(&DuzYazi { renk: 0, ..dy }, Some(t.en * sc), S);
                    let o = 3.0 * sc;
                    isler.push((ty, Box::new(move |tv| tv.dizim(&g, (tx + o) * S, (ty + o) * S, 0x45))));
                }
                isler.push((ty, Box::new(move |tv| tv.dizim(&d, tx * S, ty * S, 255))));
            }
            h
        }
        Some(Nesne::Denklem(d)) => {
            if d.trim().is_empty() {
                return 0.0;
            }
            let metin = crate::denklem::gorunum(d);
            let z = duzen::duz_diz(&DuzYazi { italik: true, aile: Some("Noto Serif"), ..yazi(&metin, normal * 1.4, 0x1a1c22, Hiza::Orta) }, Some(ic_en), S);
            let boy = z.boy;
            isler.push((y, Box::new(move |t| t.dizim(&z, ic_x * S, y * S, 255))));
            boy
        }
        Some(Nesne::Onay { isaretli, etiket }) => {
            let kutu = 24.0;
            let z = duzen::duz_diz(&yazi(etiket, normal, 0x1a1c22, Hiza::Sol), Some((ic_en - kutu - 10.0).max(20.0)), S);
            let boy = z.boy.max(kutu);
            let (ky, isaretli) = (y + (boy - kutu) / 2.0, *isaretli);
            isler.push((
                y,
                Box::new(move |t| {
                    let (x, yy, k) = (ic_x * S, ky * S, kutu * S);
                    if isaretli {
                        t.dikdortgen(x, yy, k, k, VURGU, 255);
                        t.yol("M5 12.5 L10 17.5 L19 7", x, yy, S, Some(2.5), (0xffffff, 255));
                    } else {
                        let c = 1.5 * S;
                        t.dikdortgen(x, yy, k, c, 0x1a1c22, 255);
                        t.dikdortgen(x, yy + k - c, k, c, 0x1a1c22, 255);
                        t.dikdortgen(x, yy, c, k, 0x1a1c22, 255);
                        t.dikdortgen(x + k - c, yy, c, k, 0x1a1c22, 255);
                    }
                }),
            ));
            let ty = y + (boy - z.boy) / 2.0;
            isler.push((ty, Box::new(move |t| t.dizim(&z, (ic_x + kutu + 10.0) * S, ty * S, 255))));
            boy
        }
        Some(n @ (Nesne::Liste { .. } | Nesne::Alan { .. })) => {
            let (etiket, secili) = match n {
                Nesne::Liste { etiket, secili, .. } => (etiket, secili.clone()),
                Nesne::Alan { etiket, deger, .. } => (etiket, if deger.is_empty() { "……………………".to_string() } else { deger.clone() }),
                _ => unreachable!(),
            };
            let metin = if etiket.is_empty() { secili.clone() } else { format!("{etiket}: {secili}") };
            let z = duzen::duz_diz(&yazi(&metin, normal, 0x1a1c22, Hiza::Sol), Some(ic_en), S);
            let boy = z.boy;
            isler.push((y, Box::new(move |t| t.dizim(&z, ic_x * S, y * S, 255))));
            boy
        }
        None => 0.0,
    }
}

/// Belgenin sonundaki not listesi; notların arasından bölünebilir.
/// Çizim ya da grafik nesnesini saydam PNG'ye çizer (ODT'ye kaydederken):
/// (PNG, en, boy) — en ve boy 96 dpi piksel.
pub fn nesne_png(p: &Paragraf) -> Option<(Vec<u8>, f32, f32)> {
    let (en, boy) = match p.nesne.as_deref()? {
        Nesne::Cizim(c) => (c.en, c.boy),
        Nesne::Grafik(_) => (crate::nesne::GRAFIK_EN, crate::nesne::GRAFIK_BOY),
        _ => return None,
    };
    let mut isler: Isler = Vec::new();
    let tek = Paragraf { hiza: Hiza::Sol, ..p.clone() };
    nesne_isi(&tek, 0.0, en, 0.0, &mut isler);
    let (w, h) = ((en * S).ceil().max(1.0) as u32, (boy * S).ceil().max(1.0) as u32);
    let mut t = Tuval::yeni(w, h, 0);
    for (_, is) in isler {
        is(&mut t);
    }
    // Ön-çarpılmış → düz RGBA.
    for px in t.veri.as_chunks_mut::<4>().0 {
        let a = px[3] as u32;
        if a > 0 && a < 255 {
            for c in &mut px[..3] {
                *c = ((*c as u32 * 255 + a / 2) / a).min(255) as u8;
            }
        }
    }
    let mut png = Vec::new();
    image::RgbaImage::from_raw(w, h, t.veri)?.write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png).ok()?;
    Some((png, en, boy))
}

fn notlar_blok(notlar: &[(String, String, bool)], o: &Olcu) -> Blok {
    let en_px = (o.sayfa_en * S).round() as u32;
    let mut isler: Isler = Vec::new();
    let mut kesimler = Vec::new();
    let (cizgi_y, sol, cizgi_en) = (18.0, o.sol, o.alan.min(180.0));
    isler.push((cizgi_y, Box::new(move |t: &mut Tuval| t.dikdortgen(sol * S, cizgi_y * S, cizgi_en * S, S, 0x9ca3af, 255))));
    let mut y = cizgi_y + 1.0 + 2.0;
    for (no, metin, son) in notlar {
        let n = duzen::duz_diz(&yazi(no, 11.0, VURGU, Hiza::Sol), Some(22.0), S);
        let m = duzen::duz_diz(&yazi(&format!("{}{metin}", if *son { tr("Son not: ") } else { "" }), 13.0, 0x374151, Hiza::Sol), Some((o.alan - 28.0).max(40.0)), S);
        let ny = y + 3.0;
        let boy = (m.boy + 6.0).max(30.0);
        isler.push((ny, Box::new(move |t| t.dizim(&n, sol * S, ny * S, 255))));
        isler.push((ny, Box::new(move |t| t.dizim(&m, (sol + 28.0) * S, ny * S, 255))));
        y += boy + 2.0;
        kesimler.push((y * S).round() as u32);
    }
    let boy = (y * S).ceil() as u32;
    let mut tuval = Tuval::yeni(en_px, boy, 0);
    for (_, is) in isler {
        is(&mut tuval);
    }
    kesimler.retain(|k| *k < boy);
    kesimler.push(boy);
    Blok { tuval, kesimler, sayfa_sonu: false }
}

/// Bir sayfa: PDF'e girecek sıkıştırılmış RGB (önizleme gerektiğinde bundan açılır).
pub(crate) struct HazirSayfa {
    pub(crate) akis: Vec<u8>,
}

/// Üst/alt bilgideki sayfa numarası: "Sayfa 1 / N" → "Sayfa 3 / 7".
fn numara(b: &Bilgi, no: usize, toplam: usize) -> String {
    if b.numara.is_none() {
        return String::new();
    }
    crate::belge::numara_kalibi(b.bicim).replacen('1', "\u{1}", 1).replace('N', &toplam.to_string()).replace('\u{1}', &no.to_string())
}

fn toplam_gerekli(b: &Bilgi) -> bool {
    b.numara.is_some() && crate::belge::numara_kalibi(b.bicim).contains('N')
}

struct Girdi {
    paragraflar: Vec<Paragraf>,
    /// Dipnotlar ve son notlar: (numara, metin, son not mu). Ekrandaki gibi belgenin sonunda.
    notlar: Vec<(String, String, bool)>,
    sayfa: Sayfa,
    ust: Bilgi,
    alt: Bilgi,
}

/// Sayfaları üretir. `toplam` "Sayfa 1 / N" için (bilinmiyorsa 0).
fn sayfala(g: &Girdi, toplam: usize, mut bitti: impl FnMut(Tuval)) -> usize {
    let px = |t: u32| t as f32 / TWIP;
    let s = &g.sayfa;
    let o = Olcu { sayfa_en: px(s.en), sol: px(s.sol), alan: s.metin_eni(), satir_no: s.satir_no };
    let (en_px, boy_px) = ((px(s.en) * S).round() as u32, (px(s.boy) * S).round() as u32);
    let ust_px = (px(s.ust) * S).round() as u32;
    let kullanilir = boy_px.saturating_sub(ust_px + (px(s.alt) * S).round() as u32).max(1);
    let filigran = g.ust.filigran.as_ref().map(|f| duzen::yol_maskesi(&crate::tasarim::filigran_yolu(s, f), S, None));

    let yeni_sayfa = || {
        let mut t = Tuval::yeni(en_px, boy_px, 255);
        if let Some(mk) = &filigran {
            t.maske(mk, 0, 0, 0xc0c0c0, 0xa0);
        }
        t
    };
    let no = Cell::new(0usize);
    let mut bitir = |mut t: Tuval| {
        no.set(no.get() + 1);
        let no = no.get();
        for (b, alt) in [(&g.ust, false), (&g.alt, true)] {
            if no < b.ilk_sayfa as usize {
                continue;
            }
            let n = numara(b, no, toplam);
            if b.metin.is_empty() && n.is_empty() {
                continue;
            }
            let en = px(s.en) - px(s.sol) - px(s.sag);
            let y = if alt { px(s.boy) - px(s.alt) * 0.35 - 24.0 } else { px(s.ust) * 0.35 };
            for (metin, hiza) in [(b.metin.as_str(), b.hiza), (n.as_str(), b.numara.unwrap_or(Hiza::Sol))] {
                if metin.is_empty() {
                    continue;
                }
                let d = duzen::duz_diz(&yazi(metin, 12.0, SOLUK, hiza), Some(en), S);
                t.dizim(&d, px(s.sol) * S, (y + (24.0 - d.boy) / 2.0) * S, 255);
            }
        }
        bitti(t);
    };

    let mut tuval = yeni_sayfa();
    let mut y = 0u32;
    let mut sayac = 1;
    let not_blok = (!g.notlar.is_empty()).then(|| notlar_blok(&g.notlar, &o));
    let etiketler = crate::liste::etiketler(&g.paragraflar);
    let kenarlar = crate::kenarlik::bayraklar(&g.paragraflar);
    let gecisler = crate::bolum::gecisler(&g.paragraflar, s.tur);
    let bloklar = g
        .paragraflar
        .iter()
        .zip(etiketler)
        .zip(kenarlar)
        .zip(gecisler)
        .map(|(((p, e), k), gecis)| match gecis {
            // Bölüm sonu: sonraki bölüm yeni sayfada başlıyorsa sayfa sonu gibi.
            Some(t) => (Some(p), Blok { tuval: Tuval::yeni((o.sayfa_en * S).round() as u32, 0, 0), kesimler: Vec::new(), sayfa_sonu: t.yeni_sayfa() }),
            None => (Some(p), blok(p, e.as_deref(), k, &o, &mut sayac)),
        })
        .chain(not_blok.map(|b| (None, b)));
    for (p, b) in bloklar {
        if p.is_some_and(crate::bolum::bolum_mu) && !b.sayfa_sonu {
            continue;
        }
        if b.sayfa_sonu {
            bitir(std::mem::replace(&mut tuval, yeni_sayfa()));
            y = 0;
            continue;
        }
        let kaynak = (b.tuval.en, b.tuval.boy, b.tuval.veri.as_slice());
        let mut bas = 0u32;
        let mut ilk = true;
        loop {
            let kalan = b.tuval.boy - bas;
            let son = if y + kalan <= kullanilir {
                Some(b.tuval.boy)
            } else {
                b.kesimler.iter().copied().filter(|k| *k > bas && k - bas + y <= kullanilir).max().or((y == 0).then_some(bas + kullanilir))
            };
            if let Some(son) = son {
                let ust = (ust_px + y) as i32;
                tuval.yapistir(kaynak, 0, ust, bas, son, 255);
                if let (true, Some(p)) = (ilk, p) {
                    murekkep(&mut tuval, p, o.sol, ust as f32);
                }
                ilk = false;
                y += son - bas;
                bas = son;
                if bas >= b.tuval.boy {
                    break;
                }
            }
            bitir(std::mem::replace(&mut tuval, yeni_sayfa()));
            y = 0;
        }
    }
    if y > 0 || no.get() == 0 {
        bitir(tuval);
    }
    no.get()
}

/// Çizim sekmesinde paragrafa çizilen el yazısı (EMU, metin sütununun soluna ve paragrafın üstüne göre).
fn murekkep(t: &mut Tuval, p: &Paragraf, sol: f32, ust_px: f32) {
    for c in &p.murekkep {
        let noktalar: Vec<(f32, f32)> = c.noktalar.iter().map(|&(x, y)| (x as f32 / crate::cizim::EMU, y as f32 / crate::cizim::EMU)).collect();
        let kalinlik = c.kalinlik as f32 / crate::cizim::EMU;
        let alfa = if c.fosforlu { 115 } else { 255 };
        t.yol(&crate::cizim::svg_yolu(&noktalar), sol * S, ust_px, S, Some(kalinlik), (c.renk, alfa));
    }
}

pub(crate) fn sikistir(t: &Tuval) -> Vec<u8> {
    let mut rgb = Vec::with_capacity(t.veri.len() / 4 * 3);
    for px in t.veri.as_chunks::<4>().0 {
        rgb.extend_from_slice(&px[..3]);
    }
    let mut e = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::fast());
    let _ = e.write_all(&rgb);
    e.finish().unwrap_or_default()
}

/// Sayfanın küçük resmi (sıkıştırılmış RGB'den).
fn onizleme(s: &HazirSayfa, (en, boy): (u32, u32)) -> Option<slint::SharedPixelBuffer<slint::Rgb8Pixel>> {
    use std::io::Read as _;
    let mut rgb = Vec::with_capacity((en as usize) * (boy as usize) * 3);
    flate2::read::ZlibDecoder::new(s.akis.as_slice()).read_to_end(&mut rgb).ok()?;
    let img = image::RgbImage::from_raw(en, boy, rgb)?;
    let kboy = ONIZLEME_BOY.min(boy);
    let ken = (en as u64 * kboy as u64 / boy.max(1) as u64).max(1) as u32;
    let k = image::imageops::thumbnail(&img, ken, kboy);
    Some(slint::SharedPixelBuffer::clone_from_slice(k.as_raw(), k.width(), k.height()))
}

/// Belgeyi sayfalara böler (koyu belge açık olsa da açık renkli çizer).
fn uret(g: &Girdi) -> Vec<HazirSayfa> {
    let koyu = duzen::koyu_mu();
    duzen::koyu_ayarla(false);
    // Yazım hatası çizgileri kâğıda çıkmaz.
    let imla = crate::imla::gecici_kapat(true);
    let isaretler = duzen::isaretler_acik();
    duzen::isaretler_ayarla(false);
    let topla = |toplam| {
        let mut v = Vec::new();
        sayfala(g, toplam, |t| v.push(HazirSayfa { akis: sikistir(&t) }));
        v
    };
    let mut v = topla(0);
    if toplam_gerekli(&g.ust) || toplam_gerekli(&g.alt) {
        v = topla(v.len());
    }
    duzen::koyu_ayarla(koyu);
    crate::imla::gecici_kapat(imla);
    duzen::isaretler_ayarla(isaretler);
    v
}

// ---------------------------------------------------------------- PDF

fn pdf_metni(s: &str) -> String {
    let mut h = String::from("<FEFF");
    for b in s.encode_utf16() {
        h.push_str(&format!("{b:04X}"));
    }
    h.push('>');
    h
}

/// Sayfa resimlerinden PDF; `pt` sayfa ölçüsü (punto), `px` resim ölçüsü.
pub(crate) fn pdf(sayfalar: &[&HazirSayfa], pt: (f32, f32), px: (u32, u32), baslik: &str) -> Vec<u8> {
    let mut v: Vec<u8> = b"%PDF-1.4\n%\xe2\xe3\xcf\xd3\n".to_vec();
    let toplam = 3 + 3 * sayfalar.len();
    let mut yerler = vec![0usize; toplam + 1];
    let mut nesne = |v: &mut Vec<u8>, no: usize, govde: &[u8]| {
        yerler[no] = v.len();
        v.extend_from_slice(format!("{no} 0 obj\n").as_bytes());
        v.extend_from_slice(govde);
        v.extend_from_slice(b"\nendobj\n");
    };
    nesne(&mut v, 1, b"<< /Type /Catalog /Pages 2 0 R >>");
    let cocuklar: Vec<String> = (0..sayfalar.len()).map(|k| format!("{} 0 R", 4 + 3 * k)).collect();
    nesne(&mut v, 2, format!("<< /Type /Pages /Kids [{}] /Count {} >>", cocuklar.join(" "), sayfalar.len()).as_bytes());
    nesne(&mut v, 3, format!("<< /Title {} /Producer {} >>", pdf_metni(baslik), pdf_metni(tr("Yazıt"))).as_bytes());
    for (k, s) in sayfalar.iter().enumerate() {
        let (no, icerik, resim) = (4 + 3 * k, 5 + 3 * k, 6 + 3 * k);
        nesne(
            &mut v,
            no,
            format!(
                "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {:.2} {:.2}] /Resources << /XObject << /R {resim} 0 R >> >> /Contents {icerik} 0 R >>",
                pt.0, pt.1
            )
            .as_bytes(),
        );
        let akis = format!("q {:.2} 0 0 {:.2} 0 0 cm /R Do Q", pt.0, pt.1);
        nesne(&mut v, icerik, format!("<< /Length {} >>\nstream\n{akis}\nendstream", akis.len()).as_bytes());
        let mut govde = format!(
            "<< /Type /XObject /Subtype /Image /Width {} /Height {} /ColorSpace /DeviceRGB /BitsPerComponent 8 /Filter /FlateDecode /Length {} >>\nstream\n",
            px.0,
            px.1,
            s.akis.len()
        )
        .into_bytes();
        govde.extend_from_slice(&s.akis);
        govde.extend_from_slice(b"\nendstream");
        nesne(&mut v, resim, &govde);
    }
    let xref = v.len();
    v.extend_from_slice(format!("xref\n0 {}\n0000000000 65535 f \n", toplam + 1).as_bytes());
    for yer in &yerler[1..] {
        v.extend_from_slice(format!("{yer:010} 00000 n \n").as_bytes());
    }
    v.extend_from_slice(format!("trailer\n<< /Size {} /Root 1 0 R /Info 3 0 R >>\nstartxref\n{xref}\n%%EOF\n", toplam + 1).as_bytes());
    v
}

/// "1-3, 5" → sıfırdan başlayan sayfa sıraları (artan, tekrarsız).
fn aralik_coz(metin: &str, toplam: usize) -> Result<Vec<usize>, String> {
    let mut v = Vec::new();
    for parca in metin.split([',', ';', ' ']).map(str::trim).filter(|p| !p.is_empty()) {
        let sayi = |s: &str| s.trim().parse::<usize>().ok().filter(|n| (1..=toplam).contains(n));
        let (a, b) = match parca.split_once(['-', '–']) {
            Some((a, b)) => (sayi(a), if b.trim().is_empty() { Some(toplam) } else { sayi(b) }),
            None => (sayi(parca), sayi(parca)),
        };
        match (a, b) {
            (Some(a), Some(b)) if a <= b => v.extend(a - 1..b),
            _ => return Err(trf("“{}” geçerli bir sayfa aralığı değil (belge {} sayfa).", &[&parca, &toplam])),
        }
    }
    if v.is_empty() {
        return Err(tr("Yazdırılacak sayfaları yazın, örneğin 1-3, 5.").into());
    }
    v.sort_unstable();
    v.dedup();
    Ok(v)
}

// ---------------------------------------------------------------- CUPS

/// (yazıcılar, varsayılan); CUPS istemcisi yoksa hata.
fn yazicilar() -> Result<(Vec<String>, Option<String>), String> {
    let calistir = |arg: &str| Command::new("lpstat").arg(arg).env("LC_ALL", "C").output();
    let e = calistir("-e").map_err(|_| tr("Yazdırma sistemi (CUPS) kurulu değil.").to_string())?;
    let liste: Vec<String> = String::from_utf8_lossy(&e.stdout).lines().map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect();
    let varsayilan = calistir("-d")
        .ok()
        .and_then(|o| String::from_utf8_lossy(&o.stdout).lines().find_map(|s| s.split_once(": ").map(|(_, a)| a.trim().to_string())))
        .filter(|a| liste.contains(a));
    Ok((liste, varsayilan))
}

struct Hal {
    sayfalar: Vec<HazirSayfa>,
    pt: (f32, f32),
    px: (u32, u32),
    baslik: String,
    yazicilar: Vec<String>,
}

thread_local! {
    static HAL: RefCell<Option<Hal>> = const { RefCell::new(None) };
}

fn baslik() -> String {
    durum(|d| d.yol.as_deref().map(crate::dosya::ad)).unwrap_or_else(|| tr("Adsız belge").into())
}

fn onizleme_goster(ui: &Uygulama, sira: i32) {
    HAL.with(|h| {
        let h = h.borrow();
        let Some(h) = h.as_ref() else { return };
        let sira = sira.clamp(0, h.sayfalar.len().saturating_sub(1) as i32);
        if let Some(k) = h.sayfalar.get(sira as usize).and_then(|s| onizleme(s, h.px)) {
            ui.set_yz_onizleme(slint::Image::from_rgb8(k));
            ui.set_yz_sayfa(sira);
        }
    });
}

fn ac(ui: &Uygulama) {
    let baslik = baslik();
    ac_ile(ui, baslik, |ui| {
        use slint::Model;
        let notlar = ui.get_notlar().iter().map(|n| (n.no.to_string(), n.metin.to_string(), n.son)).collect();
        let g = durum(|d| Girdi { paragraflar: d.paragraflar.clone(), notlar, sayfa: d.sayfa.clone(), ust: d.ust.clone(), alt: d.alt.clone() });
        let px_t = |t: u32| t as f32 / TWIP;
        let px = ((px_t(g.sayfa.en) * S).round() as u32, (px_t(g.sayfa.boy) * S).round() as u32);
        let pt = (g.sayfa.en as f32 / 20.0, g.sayfa.boy as f32 / 20.0);
        (uret(&g), pt, px)
    });
}

/// Yazdırma penceresini açar; sayfalar pencere çizildikten sonra `uret` ile üretilir
/// (sayfalar, sayfa ölçüsü punto, resim ölçüsü piksel).
pub(crate) fn ac_ile(ui: &Uygulama, baslik: String, uret: impl FnOnce(&Uygulama) -> (Vec<HazirSayfa>, (f32, f32), (u32, u32)) + 'static) {
    ui.set_yz_hazir(false);
    ui.set_yz_hata("".into());
    ui.set_yz_kopya(1);
    ui.set_yz_tumu(true);
    ui.set_yz_aralik("".into());
    ui.set_yz_sayfa(0);
    ui.set_yz_toplam(0);
    ui.set_yz_yazicilar(ModelRc::new(VecModel::from(Vec::<SharedString>::new())));
    ui.set_yz_durum(tr("Yazıcılar aranıyor…").into());
    ui.set_yz_acik(true);
    HAL.with(|h| *h.borrow_mut() = None);
    YAZICILAR.with(|y| y.borrow_mut().clear());

    // Yazıcı listesi arka planda (CUPS sunucusu geç yanıt verebilir).
    let zayif = ui.as_weak();
    std::thread::spawn(move || {
        let sonuc = yazicilar();
        let _ = zayif.upgrade_in_event_loop(move |ui| {
            let (liste, varsayilan, durum) = match sonuc {
                Ok((l, _)) if l.is_empty() => (l, None, tr("Yazıcı bulunamadı. Yazıcı ayarlarından ekleyebilir ya da PDF olarak kaydedebilirsiniz.").to_string()),
                Ok((l, v)) => (l, v, String::new()),
                Err(e) => (Vec::new(), None, trf("{} PDF olarak kaydedebilirsiniz.", &[&e])),
            };
            let secili = varsayilan.and_then(|v| liste.iter().position(|a| *a == v)).unwrap_or(0);
            ui.set_yz_yazici(secili as i32);
            ui.set_yz_yazicilar(ModelRc::new(VecModel::from(liste.iter().map(|a| SharedString::from(a.replace('_', " "))).collect::<Vec<_>>())));
            ui.set_yz_durum(durum.into());
            HAL.with(|h| {
                if let Some(h) = h.borrow_mut().as_mut() {
                    h.yazicilar = liste.clone();
                }
            });
            YAZICILAR.with(|y| *y.borrow_mut() = liste);
        });
    });

    // Pencere önce çizilsin ("hazırlanıyor"), sayfalar sonra üretilsin.
    let zayif = ui.as_weak();
    slint::Timer::single_shot(Duration::from_millis(60), move || {
        let Some(ui) = zayif.upgrade() else { return };
        let (sayfalar, pt, px) = uret(&ui);
        if sayfalar.is_empty() {
            ui.set_yz_acik(false);
            return bildir(&ui, tr("Yazdırılacak bir şey yok."));
        }
        let toplam = sayfalar.len();
        let yazicilar = YAZICILAR.with(|y| y.borrow().clone());
        HAL.with(|h| *h.borrow_mut() = Some(Hal { sayfalar, pt, px, baslik, yazicilar }));
        ui.set_yz_toplam(toplam as i32);
        onizleme_goster(&ui, 0);
        ui.set_yz_hazir(true);
    });
}

thread_local! {
    /// Arka planda bulunan yazıcılar (sayfalar hazır olmadan gelebilir).
    static YAZICILAR: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
}

/// Seçilen sayfaların PDF'i.
fn secilen_pdf(ui: &Uygulama) -> Result<Vec<u8>, String> {
    HAL.with(|h| {
        let h = h.borrow();
        let h = h.as_ref().ok_or(tr("Sayfalar henüz hazır değil."))?;
        let siralar = if ui.get_yz_tumu() { (0..h.sayfalar.len()).collect() } else { aralik_coz(&ui.get_yz_aralik(), h.sayfalar.len())? };
        let secilen: Vec<&HazirSayfa> = siralar.iter().filter_map(|i| h.sayfalar.get(*i)).collect();
        Ok(pdf(&secilen, h.pt, h.px, &h.baslik))
    })
}

fn gonder(ui: &Uygulama) {
    let veri = match secilen_pdf(ui) {
        Ok(v) => v,
        Err(e) => return ui.set_yz_hata(e.into()),
    };
    let (yazici, baslik) = HAL.with(|h| {
        let h = h.borrow();
        let h = h.as_ref();
        (h.and_then(|h| h.yazicilar.get(ui.get_yz_yazici().max(0) as usize).cloned()), h.map(|h| h.baslik.clone()).unwrap_or_default())
    });
    let Some(yazici) = yazici else {
        return ui.set_yz_hata(tr("Yazıcı seçilmedi.").into());
    };
    let dosya = std::env::temp_dir().join(format!("yazit-yazdir-{}.pdf", std::process::id()));
    if let Err(e) = std::fs::write(&dosya, &veri) {
        return ui.set_yz_hata(trf("Geçici dosya yazılamadı: {}", &[&e]).into());
    }
    let mut komut = Command::new("lp");
    komut.env("LC_ALL", "C").arg("-d").arg(&yazici).arg("-n").arg(ui.get_yz_kopya().clamp(1, 99).to_string()).arg("-t").arg(&baslik);
    if ui.get_yz_cift() {
        komut.arg("-o").arg("sides=two-sided-long-edge");
    }
    if ui.get_yz_sb() {
        komut.arg("-o").arg("print-color-mode=monochrome");
    }
    komut.arg(&dosya);
    kapat(ui);
    bildir(ui, trf("{} yazıcısına gönderiliyor…", &[&(yazici.replace('_', " "))]));
    let zayif = ui.as_weak();
    std::thread::spawn(move || {
        let sonuc = komut.output();
        let _ = std::fs::remove_file(&dosya);
        let ileti = match sonuc {
            Ok(o) if o.status.success() => trf("Yazıcıya gönderildi: {}", &[&(yazici.replace('_', " "))]),
            Ok(o) => trf("Yazdırılamadı: {}", &[&String::from_utf8_lossy(&o.stderr).trim()]),
            Err(e) => trf("Yazdırılamadı (lp çalışmadı): {}", &[&e]),
        };
        let _ = zayif.upgrade_in_event_loop(move |ui| bildir(&ui, ileti));
    });
}

/// Seçilen sayfaları PDF olarak kaydeder (dosya seçiciden dönünce).
pub fn pdf_yola(ui: &Uygulama, yol: &Path) {
    let mut yol: PathBuf = yol.to_path_buf();
    if yol.extension().is_none_or(|e| !e.eq_ignore_ascii_case("pdf")) {
        yol.set_extension("pdf");
    }
    match secilen_pdf(ui).and_then(|v| std::fs::write(&yol, v).map_err(|e| e.to_string())) {
        Ok(()) => bildir(ui, trf("PDF kaydedildi: {}", &[&crate::dosya::ad(&yol)])),
        Err(e) => bildir(ui, trf("PDF kaydedilemedi: {}", &[&e])),
    }
}

/// Dosya seçicide önerilen ad: belge adı .pdf ile.
pub fn onerilen_pdf_adi() -> String {
    let ad = HAL.with(|h| h.borrow().as_ref().map(|h| h.baslik.clone())).unwrap_or_else(baslik);
    match ad.rsplit_once('.') {
        Some((govde, _)) if !govde.is_empty() => format!("{govde}.pdf"),
        _ => format!("{ad}.pdf"),
    }
}

fn kapat(ui: &Uygulama) {
    ui.set_yz_acik(false);
    ui.set_odak_surum(ui.get_odak_surum().wrapping_add(1));
}

fn yazici_ayarlari(ui: &Uygulama) {
    for (komut, arg) in [("system-config-printer", None), ("xdg-open", Some("http://localhost:631/printers/"))] {
        let mut k = Command::new(komut);
        if let Some(a) = arg {
            k.arg(a);
        }
        if k.spawn().is_ok() {
            return;
        }
    }
    bildir(ui, tr("Yazıcı ayarları açılamadı."));
}

pub fn islem(ui: &Uygulama, ne: &str) {
    match ne {
        "ac" => ac(ui),
        "ileri" => onizleme_goster(ui, ui.get_yz_sayfa() + 1),
        "geri" => onizleme_goster(ui, ui.get_yz_sayfa() - 1),
        "gonder" => gonder(ui),
        "pdf" => {
            // Aralık yanlışsa seçici açılmadan söylensin.
            if let Err(e) = secilen_pdf(ui).map(|_| ()) {
                return ui.set_yz_hata(e.into());
            }
            ui.set_yz_acik(false);
            crate::secici_ac(ui, crate::YolModu::Pdf);
        }
        "ayarlar" => yazici_ayarlari(ui),
        "kapat" => {
            kapat(ui);
            HAL.with(|h| *h.borrow_mut() = None);
        }
        _ => {}
    }
}

#[cfg(test)]
mod testler {
    use super::*;

    #[test]
    fn sayfa_araligi() {
        assert_eq!(aralik_coz("1-3, 5", 7), Ok(vec![0, 1, 2, 4]));
        assert_eq!(aralik_coz("6-", 7), Ok(vec![5, 6]));
        assert_eq!(aralik_coz("2,2;1", 3), Ok(vec![0, 1]));
        assert!(aralik_coz("0", 3).is_err());
        assert!(aralik_coz("4", 3).is_err());
        assert!(aralik_coz("3-1", 3).is_err());
        assert!(aralik_coz(" ", 3).is_err());
    }

    /// Dil bütün süreçte ortaktır: öbür testleri bozmasın diye tek başına çalıştırılır
    /// (`cargo test numara_butun_dillerde -- --ignored`).
    #[test]
    #[ignore]
    fn numara_butun_dillerde() {
        for (kod, _) in crate::diller::KATALOGLAR {
            bacak_sdk::dil::kullan(crate::diller::KATALOGLAR, kod);
            for bicim in 0..4 {
                let mut b = crate::belge::Belge::yeni(vec![Paragraf::yeni("a")]);
                b.alt = Bilgi { numara: Some(Hiza::Orta), bicim, degisti: true, ..Default::default() };
                let y = numara(&b.alt, 3, 7);
                assert!(y.contains('3') && (y.contains('7') == (bicim == 2)) && !y.contains('N'), "{kod} {y}");
                for odt in [false, true] {
                    let mut t = std::io::Cursor::new(Vec::new());
                    let geri = if odt {
                        crate::odt::yaz(&b, &mut t).unwrap();
                        crate::odt::oku(t).unwrap()
                    } else {
                        crate::docx::yaz(&b, &mut t).unwrap();
                        crate::docx::oku(t).unwrap()
                    };
                    assert_eq!((geri.alt.numara, geri.alt.bicim, geri.alt.metin.as_str()), (Some(Hiza::Orta), bicim, ""), "{kod} odt={odt}");
                }
            }
            // Yeni sayfanın adı geçerli ve formülde çözülebilir olmalı.
            let ad = crate::tablo::model::varsayilan_sayfa_adi(1);
            assert!(ad.ends_with('1') && ad.chars().count() <= 31, "{kod} {ad}");
        }
    }

    #[test]
    fn numara_bicimi() {
        let b = Bilgi { numara: Some(Hiza::Orta), bicim: 2, ..Default::default() };
        assert_eq!(numara(&b, 3, 7), "Sayfa 3 / 7");
        let b = Bilgi { numara: Some(Hiza::Orta), bicim: 3, ..Default::default() };
        assert_eq!(numara(&b, 12, 20), "- 12 -");
        assert!(toplam_gerekli(&Bilgi { numara: Some(Hiza::Sag), bicim: 2, ..Default::default() }));
    }

    #[test]
    fn uzun_belge_bolunur() {
        // 120 satırlık belge A4'e sığmaz: birden çok sayfa, her biri PDF'te.
        let g = Girdi {
            paragraflar: (0..120).map(|i| Paragraf::yeni(format!("Satır {i}"))).collect(),
            notlar: Vec::new(),
            sayfa: Sayfa::default(),
            ust: Bilgi::default(),
            alt: Bilgi { numara: Some(Hiza::Orta), bicim: 2, ..Default::default() },
        };
        let sayfalar = uret(&g);
        assert!(sayfalar.len() >= 2, "{}", sayfalar.len());
        let secilen: Vec<&HazirSayfa> = sayfalar.iter().collect();
        let v = pdf(&secilen, (595.3, 841.9), (1654, 2339), "deneme");
        let m = String::from_utf8_lossy(&v);
        assert!(m.starts_with("%PDF-1.4"));
        assert!(m.contains(&format!("/Count {}", sayfalar.len())));
        assert!(m.trim_end().ends_with("%%EOF"));
        // Sayfa sonu yeni sayfa açar.
        let g = Girdi {
            paragraflar: vec![Paragraf::yeni("a"), Paragraf { tur: Tur::Blok, blok: BlokTuru::SayfaSonu, ..Default::default() }, Paragraf::yeni("b")],
            notlar: Vec::new(),
            sayfa: Sayfa::default(),
            ust: Bilgi::default(),
            alt: Bilgi::default(),
        };
        assert_eq!(uret(&g).len(), 2);
    }
}
