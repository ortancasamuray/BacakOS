//! Hesap tablosunu kâğıda dökme: sayfalama, sayfa çizimi, üst/alt bilgi.

use bacak_sdk::dil::{tr, trf};
use crate::belge::Hiza;
use crate::duzen::{self, DuzYazi};
use crate::yazdir::{HazirSayfa, Tuval};
use model::SayfaDuzeni;

use super::*;

/// Baskı çözünürlüğü.
const DPI: f32 = 150.0;
const S: f32 = DPI / 96.0;

/// Yazdırılacak aralık: yazdırma alanı ya da dolu hücreler ve çizimler.
fn baski_alani(s: &Sayfa) -> Option<Aralik> {
    if let Some(a) = s.duzen.alan {
        return Some(a);
    }
    let mut son = s.kullanilan();
    for c in &s.cizimler {
        let (x, y, w, h) = s.capa_kutusu(&c.capa);
        let (sc, _, sr, _) = s.nokta_capasi(x + w, y + h);
        let a = Adres::yeni(sr, sc);
        son = Some(son.map_or(a, |b| Adres::yeni(b.satir.max(a.satir), b.sutun.max(a.sutun))));
    }
    son.map(|son| Aralik::iki(Adres::default(), son))
}

/// Sayfa bölümleri: art arda boyları `sinir`ı aşmayan (bas, son) parçaları.
fn bol(bas: u32, son: u32, boy: impl Fn(u32) -> f32, sinir: impl Fn(u32) -> f32) -> Vec<(u32, u32)> {
    let mut v = Vec::new();
    let mut i = bas;
    while i <= son {
        let sinir = sinir(i).max(1.0);
        let (ilk, mut top) = (i, 0.0);
        while i <= son && (i == ilk || top + boy(i) <= sinir + 0.5) {
            top += boy(i);
            i += 1;
        }
        v.push((ilk, i - 1));
    }
    v
}

/// Sayfalama sonucu: sütun ve satır parçaları, ölçek (1 = %100).
pub struct Sayfalama {
    pub sutunlar: Vec<(u32, u32)>,
    pub satirlar: Vec<(u32, u32)>,
    pub olcek: f32,
}

impl Sayfalama {
    pub fn sayi(&self) -> usize {
        self.sutunlar.len() * self.satirlar.len()
    }
}

/// Basılabilir alan (mantıksal piksel, %100).
fn ic_alan(d: &SayfaDuzeni) -> (f32, f32) {
    let (en, boy) = d.kagit_inc();
    (((en - d.kenar[0] - d.kenar[1]) * 96.0).max(48.0), ((boy - d.kenar[2] - d.kenar[3]) * 96.0).max(48.0))
}

fn tekrar_boyu(s: &Sayfa) -> f32 {
    s.duzen.tekrar.map_or(0.0, |(b, son)| (b..=son).map(|r| s.satir_boyu(r)).sum())
}

pub fn sayfala(s: &Sayfa) -> Option<Sayfalama> {
    let a = baski_alani(s)?;
    let d = &s.duzen;
    let (iw, ih) = ic_alan(d);
    let toplam_en: f32 = (a.bas.sutun..=a.son.sutun).map(|c| s.sutun_eni(c)).sum();
    let toplam_boy: f32 = (a.bas.satir..=a.son.satir).map(|r| s.satir_boyu(r)).sum();
    let mut olcek = d.olcek.clamp(10, 400) as f32 / 100.0;
    if let Some((w, h)) = d.sigdir {
        olcek = 1.0;
        if w > 0 && toplam_en > 0.0 {
            olcek = olcek.min(iw * w as f32 / toplam_en);
        }
        if h > 0 && toplam_boy > 0.0 {
            olcek = olcek.min((ih * h as f32 - tekrar_boyu(s) * (h as f32 - 1.0)).max(ih * 0.1) / toplam_boy);
        }
        olcek = olcek.max(0.1);
    }
    let tekrar = d.tekrar;
    let tb = tekrar_boyu(s);
    let sutunlar = bol(a.bas.sutun, a.son.sutun, |c| s.sutun_eni(c) * olcek, |_| iw);
    let satirlar = bol(a.bas.satir, a.son.satir, |r| s.satir_boyu(r) * olcek, |r| if tekrar.is_some_and(|(_, son)| r > son) { ih - tb * olcek } else { ih });
    Some(Sayfalama { sutunlar, satirlar, olcek })
}

fn rgb(c: Color) -> (u32, u32) {
    (((c.red() as u32) << 16) | ((c.green() as u32) << 8) | c.blue() as u32, c.alpha() as u32)
}

/// Slint resmini önçarpımlı RGBA olarak yapıştırır.
fn resim_koy(t: &mut Tuval, r: &slint::Image, x: f32, y: f32, kutu: (i32, i32, i32, i32)) {
    let Some(b) = r.to_rgba8() else { return };
    let mut v: Vec<u8> = b.as_bytes().to_vec();
    for p in v.as_chunks_mut::<4>().0 {
        let a = p[3] as u32;
        for c in &mut p[..3] {
            *c = (*c as u32 * a / 255) as u8;
        }
    }
    t.yapistir_kutu((b.width(), b.height(), &v), x.round() as i32, y.round() as i32, kutu);
}

/// Katmanı tuvale (dx, dy) kaydırarak, kutuya kırparak çizer.
fn katman_ciz(t: &mut Tuval, k: &KatmanVeri, dx: f32, dy: f32, kutu: (i32, i32, i32, i32), kilavuz: bool, o: f32) {
    let kirp = |x: f32, y: f32, w: f32, h: f32| -> Option<(f32, f32, f32, f32)> {
        let (x0, y0) = ((x + dx).max(kutu.0 as f32), (y + dy).max(kutu.1 as f32));
        let (x1, y1) = ((x + dx + w).min(kutu.2 as f32), (y + dy + h).min(kutu.3 as f32));
        (x1 > x0 && y1 > y0).then_some((x0, y0, x1 - x0, y1 - y0))
    };
    for d in &k.dolgular {
        if let Some((x, y, w, h)) = kirp(d.x, d.y, d.w, d.h) {
            let (r, a) = rgb(d.renk);
            t.dikdortgen(x, y, w, h, r, a);
        }
    }
    for d in &k.desenler {
        resim_koy(t, &d.resim, d.x + dx, d.y + dy, kutu);
    }
    if kilavuz {
        let (x0, y0) = (k.dikey.first().copied().unwrap_or(0.0), k.yatay.first().copied().unwrap_or(0.0));
        let (x1, y1) = (k.dikey.last().copied().unwrap_or(0.0), k.yatay.last().copied().unwrap_or(0.0));
        for &x in &k.dikey {
            if let Some((x, y, w, h)) = kirp(x, y0, 1.0, y1 - y0) {
                t.dikdortgen(x, y, w, h, 0xB0B0B0, 255);
            }
        }
        for &y in &k.yatay {
            if let Some((x, y, w, h)) = kirp(x0, y, x1 - x0, 1.0) {
                t.dikdortgen(x, y, w, h, 0xB0B0B0, 255);
            }
        }
    }
    for d in &k.kenarlar {
        if let Some((x, y, w, h)) = kirp(d.x, d.y, d.w, d.h) {
            let (r, a) = rgb(d.renk);
            t.dikdortgen(x, y, w, h, r, a);
        }
    }
    for h in &k.hucreler {
        let (renk, _) = rgb(h.renk);
        let pay = 3.0 * o;
        let hiza = match h.yatay {
            1 => Hiza::Orta,
            2 => Hiza::Sag,
            _ => Hiza::Sol,
        };
        let ic_en = (h.w - 2.0 * pay - h.girinti).max(1.0);
        let y = DuzYazi { metin: &h.metin, boy: h.boyut, renk, kalin: h.kalin, italik: h.italik, aile: Some(h.aile.as_str()).filter(|a| !a.is_empty()), hiza };
        let z = duzen::duz_diz(&y, h.kaydir.then_some(ic_en), 1.0);
        let (zw, zh, zv) = z.piksel();
        let (zwu, zhu) = (zw, zh);
        let (zw, zh) = (zw as f32, zh as f32);
        let x = if h.kaydir {
            h.x + pay + if h.yatay == 2 { 0.0 } else { h.girinti }
        } else {
            match h.yatay {
                1 => h.x + (h.w - zw) / 2.0,
                2 => h.x + h.w - pay - h.girinti - zw,
                _ => h.x + pay + h.girinti,
            }
        };
        let yy = match h.dikey {
            0 => h.y + 1.0,
            1 => h.y + (h.h - zh) / 2.0,
            _ => h.y + h.h - 1.0 - zh,
        };
        let Some((cx, cy, cw, ch)) = kirp(h.x, h.y, h.w, h.h) else { continue };
        let hucre_kutu = (cx as i32, cy as i32, (cx + cw) as i32, (cy + ch) as i32);
        t.yapistir_kutu((zwu, zhu, &zv), (x + dx).round() as i32, (yy + dy).round() as i32, hucre_kutu);
        let cizgi = (h.boyut / 14.0).max(1.0);
        let metin_en = zw.min(h.w - 2.0 * pay);
        if h.alti {
            if let Some((x, y, w, hh)) = kirp(x, yy + zh * 0.85, metin_en, cizgi) {
                t.dikdortgen(x, y, w, hh, renk, 255);
            }
        }
        if h.ustu {
            if let Some((x, y, w, hh)) = kirp(x, yy + zh * 0.55, metin_en, cizgi) {
                t.dikdortgen(x, y, w, hh, renk, 255);
            }
        }
    }
    for c in &k.cizimler {
        resim_koy(t, &c.resim, c.x + dx, c.y + dy, kutu);
    }
}

/// Excel üst/alt bilgi kodunu (&L &C &R; &P &N &D &T &A &F) üç bölüme açar.
pub fn bilgi_bolumleri(kod: &str, sayfa: usize, toplam: usize, sayfa_adi: &str, dosya: &str) -> [String; 3] {
    let mut b: [String; 3] = Default::default();
    let mut i = 1;
    let mut k = kod.chars().peekable();
    while let Some(c) = k.next() {
        if c != '&' {
            b[i].push(c);
            continue;
        }
        match k.next() {
            Some('L') => i = 0,
            Some('C') => i = 1,
            Some('R') => i = 2,
            Some('P') => b[i].push_str(&sayfa.to_string()),
            Some('N') => b[i].push_str(&toplam.to_string()),
            Some('D') => b[i].push_str(&chrono::Local::now().format("%d.%m.%Y").to_string()),
            Some('T') => b[i].push_str(&chrono::Local::now().format("%H:%M").to_string()),
            Some('A') => b[i].push_str(sayfa_adi),
            Some('F') => b[i].push_str(dosya),
            Some('&') => b[i].push('&'),
            Some('"') => {
                for c in k.by_ref() {
                    if c == '"' {
                        break;
                    }
                }
            }
            Some('K') => {
                for _ in 0..6 {
                    k.next();
                }
            }
            Some(c) if c.is_ascii_digit() => {
                while k.peek().is_some_and(char::is_ascii_digit) {
                    k.next();
                }
            }
            _ => {}
        }
    }
    b
}

/// Üst/alt bilgi alanları: sayfa no, toplam, sayfa adı, dosya adı.
struct Bilgi<'a>(usize, usize, &'a str, &'a str);

fn bilgi_ciz(t: &mut Tuval, kod: &str, y: f32, alt: bool, (sol, sag): (f32, f32), b: &Bilgi) {
    let Bilgi(sayfa, toplam, ad, dosya) = *b;
    if kod.is_empty() {
        return;
    }
    let boy = 10.0 * DPI / 72.0;
    for (i, m) in bilgi_bolumleri(kod, sayfa, toplam, ad, dosya).iter().enumerate() {
        if m.trim().is_empty() {
            continue;
        }
        let z = duzen::duz_diz(&DuzYazi { metin: m, boy, renk: 0x202020, kalin: false, italik: false, aile: None, hiza: Hiza::Sol }, None, 1.0);
        let (w, h, v) = z.piksel();
        let x = match i {
            0 => sol,
            1 => (sol + sag - w as f32) / 2.0,
            _ => sag - w as f32,
        };
        let yy = if alt { y - h as f32 } else { y };
        let kutu = (0, 0, t.en as i32, t.boy as i32);
        t.yapistir_kutu((w, h, &v), x.round() as i32, yy.round() as i32, kutu);
    }
}

/// Sayfanın baskı görüntüleri ve (punto, piksel) ölçüleri.
pub fn sayfalar(k: &Kitap, si: usize, dosya: &str) -> (Vec<HazirSayfa>, (f32, f32), (u32, u32)) {
    let s = &k.sayfalar[si];
    let d = &s.duzen;
    let (en_in, boy_in) = d.kagit_inc();
    let px = ((en_in * DPI).round() as u32, (boy_in * DPI).round() as u32);
    let pt = (en_in * 72.0, boy_in * 72.0);
    let Some(sf) = sayfala(s) else { return (Vec::new(), pt, px) };
    let koyu = duzen::koyu_mu();
    duzen::koyu_ayarla(false);
    let o = sf.olcek * S;
    let (ml, mt) = (d.kenar[0] * DPI, d.kenar[2] * DPI);
    let (iw, ih) = (px.0 as f32 - ml - d.kenar[1] * DPI, px.1 as f32 - mt - d.kenar[3] * DPI);
    let toplam = sf.sayi();
    let mut onbellek: CizimOnbellegi = HashMap::new();
    let mut v = Vec::with_capacity(toplam);
    let mut no = 0;
    // Excel sırası: önce aşağı, sonra yana.
    for &(c0, c1) in &sf.sutunlar {
        for &(r0, r1) in &sf.satirlar {
            no += 1;
            let mut t = Tuval::yeni(px.0, px.1, 255);
            let tekrar = d.tekrar.filter(|&(_, son)| r0 > son);
            let ust = tekrar.map(|(b, son)| katman_uret(k, si, o, (b, son, c0, c1), &mut onbellek));
            let govde = katman_uret(k, si, o, (r0, r1, c0, c1), &mut onbellek);
            let w = govde.dikey.last().unwrap_or(&0.0) - govde.dikey[0];
            let th = ust.as_ref().map_or(0.0, |u| u.yatay.last().unwrap_or(&0.0) - u.yatay[0]);
            let h = th + govde.yatay.last().unwrap_or(&0.0) - govde.yatay[0];
            let ox = ml + if d.ortala_yatay { ((iw - w) / 2.0).max(0.0) } else { 0.0 };
            let oy = mt + if d.ortala_dikey { ((ih - h) / 2.0).max(0.0) } else { 0.0 };
            if let Some(u) = &ust {
                let kutu = (ox as i32, oy as i32, (ox + w).ceil() as i32 + 1, (oy + th).ceil() as i32 + 1);
                katman_ciz(&mut t, u, ox - u.dikey[0], oy - u.yatay[0], kutu, d.kilavuz, o);
            }
            let gy = oy + th;
            let kutu = (ox as i32, gy as i32, (ox + iw.max(w)).ceil() as i32 + 1, (oy + ih.max(h)).ceil() as i32 + 1);
            katman_ciz(&mut t, &govde, ox - govde.dikey[0], gy - govde.yatay[0], kutu, d.kilavuz, o);
            let yan = (ml, px.0 as f32 - d.kenar[1] * DPI);
            let b = Bilgi(no, toplam, &s.ad, dosya);
            bilgi_ciz(&mut t, &d.ust_bilgi, d.kenar[4] * DPI, false, yan, &b);
            bilgi_ciz(&mut t, &d.alt_bilgi, px.1 as f32 - d.kenar[5] * DPI, true, yan, &b);
            v.push(HazirSayfa { akis: crate::yazdir::sikistir(&t) });
        }
    }
    duzen::koyu_ayarla(koyu);
    (v, pt, px)
}

/// Yazdır penceresini etkin sayfa için açar.
pub fn yazdir(ui: &Uygulama) {
    let (ad, bos) = hal(|h| (h.yol.as_deref().map_or_else(|| tr("Adsız kitap").to_string(), crate::dosya::ad), baski_alani(h.sayfa()).is_none()));
    if bos {
        return crate::bildir(ui, tr("Sayfa boş; yazdırılacak bir şey yok."));
    }
    let dosya = ad.clone();
    crate::yazdir::ac_ile(ui, ad, move |_| hal(|h| sayfalar(&h.kitap, h.kitap.etkin, &dosya)));
}

#[cfg(test)]
mod testler {
    use super::*;

    #[test]
    fn bilgi_kodlari_acilir() {
        let b = bilgi_bolumleri("&L&\"Arial,Kalın\"&12&A&CSayfa &P / &N&R&F", 2, 5, "Notlar", "a.xlsx");
        assert_eq!(b, ["Notlar".to_string(), "Sayfa 2 / 5".into(), "a.xlsx".into()]);
    }

    #[test]
    fn sayfalama_ve_sigdirma() {
        let mut s = Sayfa::yeni("S");
        // 30 sütun × 100 satır: A4 dikeyde birkaç sayfa.
        s.icerik_koy(Adres::yeni(99, 29), Icerik::Sayi(1.0));
        let sf = sayfala(&s).unwrap();
        assert!(sf.sutunlar.len() > 1 && sf.satirlar.len() > 1);
        assert_eq!(sf.sutunlar.first().unwrap().0, 0);
        assert_eq!(sf.satirlar.last().unwrap().1, 99);
        s.duzen.sigdir = Some((1, 1));
        let sf = sayfala(&s).unwrap();
        assert_eq!(sf.sayi(), 1);
        assert!(sf.olcek < 0.5);
        // Yinelenen başlık satırları sonraki sayfalarda yer kaplar.
        s.duzen.sigdir = None;
        s.duzen.tekrar = Some((0, 1));
        s.duzen.alan = Some(Aralik::iki(Adres::default(), Adres::yeni(99, 2)));
        let sf = sayfala(&s).unwrap();
        assert_eq!(sf.sutunlar.len(), 1);
        let ilk = sf.satirlar[0].1 - sf.satirlar[0].0;
        let ikinci = sf.satirlar[1].1 - sf.satirlar[1].0;
        assert_eq!(ilk, ikinci + 2);
    }
}

/// Sayfa Düzeni komutları ("sd-…"); değiştiyse `true`.
pub fn ayarla(ui: &Uygulama, ad: &str, deger: &str) {
    let n: i64 = deger.parse().unwrap_or(0);
    let ileti = hal(|h| -> Option<&'static str> {
        let sec = h.islem_araligi();
        let tek = h.secim().tek_mi();
        h.geri_kaydet();
        let d = &mut h.sayfa_mut().duzen;
        let mut ileti = None;
        match ad {
            "sd-kenar" => {
                d.kenar = match n {
                    1 => [0.25, 0.25, 0.75, 0.75, 0.3, 0.3],
                    2 => [1.0, 1.0, 1.0, 1.0, 0.5, 0.5],
                    _ => [0.7, 0.7, 0.75, 0.75, 0.3, 0.3],
                }
            }
            "sd-yon" => d.yatay = n == 1,
            "sd-kagit" => d.kagit = n.clamp(1, 120) as u32,
            "sd-olcek" => match n {
                -1 => d.sigdir = Some((1, 1)),
                -2 => d.sigdir = Some((1, 0)),
                -3 => d.sigdir = Some((0, 1)),
                _ => {
                    d.sigdir = None;
                    d.olcek = n.clamp(10, 400) as u32;
                }
            },
            "sd-alan" if tek => {
                d.alan = None;
                ileti = Some(tr("Yazdırma alanı kaldırıldı; dolu hücrelerin hepsi yazdırılır."));
            }
            "sd-alan" => d.alan = Some(sec),
            "sd-alan-temizle" => d.alan = None,
            "sd-tekrar" => {
                d.tekrar = Some((sec.bas.satir, sec.son.satir.min(sec.bas.satir + 20)));
                ileti = Some(tr("Seçili satırlar her sayfanın başında yinelenecek."));
            }
            "sd-tekrar-temizle" => d.tekrar = None,
            "sd-kilavuz" => d.kilavuz = !d.kilavuz,
            "sd-ortala" => d.ortala_yatay = !d.ortala_yatay,
            "sd-ust" | "sd-alt" => {
                let kalip = |b| crate::belge::numara_kalibi(b).replacen('1', "&P", 1).replace('N', "&N");
                let kod = match n {
                    1 => format!("&C{}", kalip(2)),
                    2 => "&C&A".to_string(),
                    3 => "&C&F".to_string(),
                    4 => "&L&A&R&D".to_string(),
                    5 => format!("&L&F&R{}", kalip(1)),
                    _ => String::new(),
                };
                if ad == "sd-ust" {
                    d.ust_bilgi = kod;
                } else {
                    d.alt_bilgi = kod;
                }
            }
            _ => {}
        }
        d.degisti = true;
        ileti
    });
    if let Some(i) = ileti {
        crate::bildir(ui, i);
    }
    degisti(ui);
}

/// Araç çubuğu durumu ve ızgaradaki sayfa sınırları (içerik pikseli).
pub fn goster(ui: &Uygulama) {
    let g = t(ui);
    let (d, cizgiler) = hal(|h| {
        let s = h.sayfa();
        let o = h.yakinlik;
        let mut v = Vec::new();
        if s.duzen.degisti || s.duzen.alan.is_some() {
            if let (Some(sf), Some(a)) = (sayfala(s), baski_alani(s)) {
                let (x0, y0) = (s.sutun_x(a.bas.sutun) * o, s.satir_y(a.bas.satir) * o);
                let (x1, y1) = (s.sutun_x(a.son.sutun + 1) * o, s.satir_y(a.son.satir + 1) * o);
                let r = Color::from_rgb_u8(0x55, 0x6b, 0x8d);
                for &(_, c) in &sf.sutunlar {
                    v.push(HtKutu { x: s.sutun_x(c + 1) * o, y: y0, w: 0.0, h: y1 - y0, renk: r });
                }
                for &(_, rr) in &sf.satirlar {
                    v.push(HtKutu { x: x0, y: s.satir_y(rr + 1) * o, w: x1 - x0, h: 0.0, renk: r });
                }
                v.push(HtKutu { x: x0, y: y0, w: 0.0, h: y1 - y0, renk: r });
                v.push(HtKutu { x: x0, y: y0, w: x1 - x0, h: 0.0, renk: r });
            }
        }
        (s.duzen.clone(), v)
    });
    g.set_sayfa_cizgileri(model(cizgiler));
    g.set_sd_yatay(d.yatay);
    g.set_sd_kilavuz(d.kilavuz);
    g.set_sd_ortala(d.ortala_yatay);
    g.set_sd_alan(d.alan.is_some());
    g.set_sd_tekrar(d.tekrar.is_some());
    g.set_sd_kagit(match d.kagit {
        8 => "A3",
        11 => "A5",
        1 => "Letter",
        5 => "Legal",
        _ => "A4",
    }
    .into());
    g.set_sd_olcek(match d.sigdir {
        Some((1, 1)) => tr("Bir sayfaya sığsın").to_string(),
        Some((1, 0)) => tr("Sütunlar sığsın").to_string(),
        Some((0, 1)) => tr("Satırlar sığsın").to_string(),
        Some((w, hh)) => trf("{}×{} sayfa", &[&w, &hh]),
        None => format!("%{}", d.olcek),
    }
    .into());
}
