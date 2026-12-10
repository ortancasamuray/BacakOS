//! Ekranda sayfalama: paragraflar alt alta sayfalara dağıtılır.
//!
//! Slint her paragrafın yerini ve sayfalamasız boyunu bildirir; burada
//! hangi paragrafın sonraki sayfaya itileceği (önüne boşluk) ya da hangi
//! satırından bölüneceği (içine sayfa arası) hesaplanır. Boşluklar ayrı
//! bir modelde durur: paragraf görüntüleri yeniden çizilmez.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Duration;

use slint::{ComponentHandle, Model, ModelRc, VecModel};

use crate::belge::{BlokTuru, Tur, TWIP};
use crate::{durum, SayfaEk, Uygulama};

/// Sayfalar arasındaki boşluk (Slint'teki `sayfa-arasi` ile aynı).
pub const ARA: f32 = 24.0;

thread_local! {
    static UI: RefCell<Option<slint::Weak<Uygulama>>> = const { RefCell::new(None) };
    static MODEL: Rc<VecModel<SayfaEk>> = Rc::new(VecModel::default());
    static BEKLIYOR: Cell<bool> = const { Cell::new(false) };
}

/// Sayfa ölçüleri (mantıksal piksel, yakınlık dahil).
#[derive(Debug, Clone, Copy)]
pub struct Olcu {
    /// Sayfanın boyu.
    pub boy: f32,
    /// Yazı alanının sayfa içindeki üst ve alt sınırı.
    pub ust: f32,
    pub alt: f32,
    pub ara: f32,
}

/// Sayfalanacak bir paragraf.
#[derive(Debug, Clone, Default)]
pub struct Girdi {
    /// Sayfalamasız boy.
    pub boy: f32,
    /// Bölünebileceği yerler: (paragrafın üstünden, içeriğin üstünden).
    pub kesimler: Vec<(f32, f32)>,
    /// Sonraki paragraf yeni sayfada başlar (sayfa sonu).
    pub sonra_yeni: bool,
}

/// Paragrafların sayfa boşlukları ve sayfa sayısı. `bas` ilk paragrafın y'si.
pub fn hesapla(bas: f32, girdiler: &[Girdi], o: Olcu) -> (Vec<SayfaEk>, usize) {
    const PAY: f32 = 0.5;
    let adim = o.boy + o.ara;
    let yerel = |y: f32| y - (y / adim).floor() * adim;
    let sonraki = |y: f32| ((y / adim).floor() + 1.0) * adim + o.ust;
    let mut y = bas;
    let mut yeni = false;
    let mut ekler = Vec::with_capacity(girdiler.len());
    for g in girdiler {
        let mut e = SayfaEk::default();
        if yeni && yerel(y) > o.ust + PAY {
            e.ust = sonraki(y) - y;
        }
        // En çok iki tur: sığmıyorsa ya bölünür ya da sonraki sayfaya itilip
        // orada yine sığmıyorsa bölünür.
        for _ in 0..2 {
            let y1 = y + e.ust;
            if yerel(y1) + g.boy <= o.alt + PAY {
                break;
            }
            let kesim = g.kesimler.iter().rev().find(|(c, _)| *c > 0.0 && yerel(y1) + c <= o.alt + PAY);
            match kesim {
                Some(&(c, ic)) => {
                    e.bolme_y = ic;
                    e.bolme_ek = sonraki(y1) - (y1 + c);
                    break;
                }
                None if yerel(y1) > o.ust + PAY => e.ust += sonraki(y1) - y1,
                None => break,
            }
        }
        y += e.ust + g.boy + e.bolme_ek;
        yeni = g.sonra_yeni;
        ekler.push(e);
    }
    let sayi = ((y - 1.0).max(0.0) / adim).floor() as usize + 1;
    (ekler, sayi)
}

pub fn kur(ui: &Uygulama) {
    UI.with(|u| *u.borrow_mut() = Some(ui.as_weak()));
    MODEL.with(|m| ui.set_sayfa_ekleri(ModelRc::from(m.clone())));
}

/// Sayfalamayı bir sonraki boş anda yeniden hesaplatır.
pub fn iste() {
    if BEKLIYOR.with(|b| b.replace(true)) {
        return;
    }
    slint::Timer::single_shot(Duration::ZERO, || {
        BEKLIYOR.with(|b| b.set(false));
        yenile();
    });
}

/// Bölünen `i` paragrafında ekran y'sinden içerik y'si.
pub fn geri(i: usize, y: f32) -> f32 {
    MODEL.with(|m| match m.row_data(i) {
        Some(e) if e.bolme_ek > 0.0 && y >= e.bolme_y + e.bolme_ek => y - e.bolme_ek,
        Some(e) if e.bolme_ek > 0.0 && y >= e.bolme_y => (e.bolme_y - 1.0).max(0.0),
        _ => y,
    })
}

/// Bölünen `i` paragrafında içerik y'sinin ekrandaki yeri.
pub fn kay(i: usize, y: f32) -> f32 {
    MODEL.with(|m| match m.row_data(i) {
        Some(e) if e.bolme_ek > 0.0 && y >= e.bolme_y => y + e.bolme_ek,
        _ => y,
    })
}

fn yenile() {
    let Some(ui) = UI.with(|u| u.borrow().as_ref().and_then(|z| z.upgrade())) else { return };
    let olcek = ui.get_olcek();
    let o = Olcu {
        boy: ui.get_sayfa_boy() * olcek,
        ust: ui.get_kenar_ust_px() * olcek,
        alt: (ui.get_sayfa_boy() - ui.get_kenar_alt_px()) * olcek,
        ara: ARA,
    };
    if o.alt - o.ust < 20.0 {
        return;
    }
    let girdiler = durum(|d| {
        let n = d.paragraflar.len();
        if d.yerler.len() < n || d.dogal.len() < n {
            return None;
        }
        let ilk_ust = MODEL.with(|m| m.row_data(0).map_or(0.0, |e| e.ust));
        let bas = d.yerler[0].0 - ilk_ust;
        let gecisler = crate::bolum::gecisler(&d.paragraflar, d.sayfa.tur);
        let g = (0..n)
            .map(|i| {
                let p = &d.paragraflar[i];
                let kesimler = match (p.tur, p.blok, d.dizimler[i].as_ref(), p.tablo.as_ref()) {
                    (Tur::Blok, BlokTuru::Tablo, _, Some(t)) => {
                        let y = crate::cizelge::diz(t, crate::metin_eni(p), d.yakinlik, d.ekran);
                        y.satir_kesimleri(t).into_iter().map(|k| k / d.ekran).map(|k| (k, k)).collect()
                    }
                    (Tur::Duz, _, Some(z), _) => {
                        let ust = crate::tasarim::etkin(p).2 as f32 / TWIP * d.yakinlik;
                        z.satirlar().into_iter().skip(1).map(|(y, _)| (ust + y, y)).collect()
                    }
                    _ => Vec::new(),
                };
                Girdi { boy: d.dogal[i], kesimler, sonra_yeni: (p.tur == Tur::Blok && p.blok == BlokTuru::SayfaSonu) || gecisler[i].is_some_and(|g| g.yeni_sayfa()) }
            })
            .collect::<Vec<_>>();
        Some((bas, g))
    });
    let Some((bas, girdiler)) = girdiler else { return };
    let (ekler, sayi) = hesapla(bas, &girdiler, o);
    MODEL.with(|m| {
        if m.row_count() != ekler.len() {
            m.set_vec(ekler);
        } else {
            for (i, e) in ekler.into_iter().enumerate() {
                let eski = m.row_data(i).unwrap_or_default();
                let fark = |a: f32, b: f32| (a - b).abs() > 0.25;
                if fark(eski.ust, e.ust) || fark(eski.bolme_y, e.bolme_y) || fark(eski.bolme_ek, e.bolme_ek) {
                    m.set_row_data(i, e);
                }
            }
        }
    });
    ui.set_sayfa_sayisi(sayi as i32);
    crate::izleme::kartlari_guncelle(&ui);
}

#[cfg(test)]
mod tests {
    use super::*;

    const O: Olcu = Olcu { boy: 1000.0, ust: 100.0, alt: 900.0, ara: 24.0 };

    fn g(boy: f32) -> Girdi {
        Girdi { boy, ..Default::default() }
    }

    #[test]
    fn sigan_paragraflar_itilmez() {
        let (e, n) = hesapla(100.0, &[g(300.0), g(300.0), g(200.0)], O);
        assert!(e.iter().all(|e| e.ust == 0.0 && e.bolme_ek == 0.0));
        assert_eq!(n, 1);
    }

    #[test]
    fn sigmayan_sonraki_sayfaya_gecer() {
        let (e, n) = hesapla(100.0, &[g(700.0), g(200.0)], O);
        // 800'de biter; 200'lük paragraf 900'ü aşar: 1024 + 100'e iner.
        assert_eq!(e[1].ust, 1124.0 - 800.0);
        assert_eq!(n, 2);
    }

    #[test]
    fn uzun_paragraf_satirindan_bolunur() {
        let mut p = g(400.0);
        p.kesimler = (1..20).map(|k| (k as f32 * 20.0, k as f32 * 20.0)).collect();
        let (e, _) = hesapla(100.0, &[g(650.0), p], O);
        // 750'de başlar; 150 piksel sığar (kesim 140 değil, 140+750=890 ≤ 900; 160 → 910).
        assert_eq!(e[1].ust, 0.0);
        assert_eq!(e[1].bolme_y, 140.0);
        assert_eq!(e[1].bolme_ek, 1124.0 - 890.0);
    }

    #[test]
    fn sayfa_sonundan_sonra_yeni_sayfa() {
        let mut s = g(10.0);
        s.sonra_yeni = true;
        let (e, n) = hesapla(100.0, &[g(50.0), s, g(50.0)], O);
        assert_eq!(e[2].ust, 1124.0 - 160.0);
        assert_eq!(n, 2);
    }

    #[test]
    fn sayfadan_uzun_bolunemeyen_tasar() {
        let (e, n) = hesapla(100.0, &[g(1500.0)], O);
        assert_eq!((e[0].ust, e[0].bolme_ek), (0.0, 0.0));
        assert_eq!(n, 2);
    }
}
