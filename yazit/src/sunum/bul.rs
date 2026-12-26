//! Sunumda bul/değiştir: slayt nesnelerinin, tablo hücrelerinin ve konuşmacı
//! notlarının yazılarında arar; eşleşmeye gidince nesne seçilir.

use bacak_sdk::dil::{tr, trf};
use std::cell::RefCell;
use std::ops::Range;

use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Yer {
    Nesne(usize),
    /// (nesne, satır, sütun)
    Hucre(usize, usize, usize),
    Notlar,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Konum {
    pub slayt: usize,
    pub yer: Yer,
    pub paragraf: usize,
    pub aralik: Range<usize>,
}

#[derive(Clone, Default)]
pub struct Secenek {
    pub aranan: String,
    pub buyuk_kucuk: bool,
    pub tam_sozcuk: bool,
}

thread_local! {
    /// (eşleşmeler, şimdiki sıra)
    static DURUM: RefCell<(Vec<Konum>, usize)> = const { RefCell::new((Vec::new(), 0)) };
}

fn yazida(v: &mut Vec<Konum>, y: &Yazi, slayt: usize, yer: Yer, s: &Secenek) {
    for (pi, p) in y.paragraflar.iter().enumerate() {
        for r in crate::bul::ara(&p.metin(), &s.aranan, s.buyuk_kucuk, s.tam_sozcuk) {
            v.push(Konum { slayt, yer, paragraf: pi, aralik: r });
        }
    }
}

/// Bütün eşleşmeler, sunum sırasıyla (slayt, nesne, hücre, paragraf; notlar en sonda).
pub fn eslesmeler(sunum: &Sunum, s: &Secenek) -> Vec<Konum> {
    let mut v = Vec::new();
    if s.aranan.is_empty() {
        return v;
    }
    for (si, sl) in sunum.slaytlar.iter().enumerate() {
        for (ni, n) in sl.nesneler.iter().enumerate() {
            if let Tur::Tablo(t) = &n.tur {
                for (r, (_, satir)) in t.satirlar.iter().enumerate() {
                    for (c, h) in satir.iter().enumerate() {
                        if !h.ortulu {
                            yazida(&mut v, &h.yazi, si, Yer::Hucre(ni, r, c), s);
                        }
                    }
                }
            } else if let Some(y) = &n.yazi {
                yazida(&mut v, y, si, Yer::Nesne(ni), s);
            }
        }
        for (pi, satir) in sl.notlar.split('\n').enumerate() {
            for r in crate::bul::ara(satir, &s.aranan, s.buyuk_kucuk, s.tam_sozcuk) {
                v.push(Konum { slayt: si, yer: Yer::Notlar, paragraf: pi, aralik: r });
            }
        }
    }
    v
}

/// Paragrafın `r` bayt aralığını (dilimlere yayılsa da) `yeni` ile değiştirir;
/// yeni metin ilk dilimin biçimini alır.
pub fn paragrafta_degistir(p: &mut Paragraf, r: Range<usize>, yeni: &str) {
    let mut bas = 0;
    let mut eklendi = false;
    for d in &mut p.dilimler {
        let son = bas + d.metin.len();
        let (a, b) = (r.start.max(bas), r.end.min(son));
        if a < b || (a == b && r.start == r.end && a >= bas && a <= son && !eklendi) {
            let (ya, yb) = (a - bas, b - bas);
            let mut m = String::with_capacity(d.metin.len() + yeni.len());
            m.push_str(&d.metin[..ya]);
            if !eklendi {
                m.push_str(yeni);
                eklendi = true;
            }
            m.push_str(&d.metin[yb..]);
            d.metin = m;
        }
        bas = son;
    }
    if p.dilimler.len() > 1 {
        let ilk = p.dilimler[0].bicim.clone();
        p.dilimler.retain(|d| !d.metin.is_empty());
        if p.dilimler.is_empty() {
            p.bos_bicim = ilk;
        }
    } else if p.dilimler.first().is_some_and(|d| d.metin.is_empty()) {
        p.bos_bicim = p.dilimler[0].bicim.clone();
        p.dilimler.clear();
    }
}

fn notta_degistir(notlar: &mut String, satir: usize, r: Range<usize>, yeni: &str) {
    let mut satirlar: Vec<String> = notlar.split('\n').map(str::to_string).collect();
    if let Some(s) = satirlar.get_mut(satir) {
        if r.end <= s.len() {
            s.replace_range(r, yeni);
        }
    }
    *notlar = satirlar.join("\n");
}

/// Tek eşleşmeyi değiştirir (konum geçerli olmalı).
pub fn degistir(sunum: &mut Sunum, k: &Konum, yeni: &str) {
    let Some(sl) = sunum.slaytlar.get_mut(k.slayt) else { return };
    match k.yer {
        Yer::Notlar => notta_degistir(&mut sl.notlar, k.paragraf, k.aralik.clone(), yeni),
        Yer::Nesne(ni) => {
            if let Some(p) = sl.nesneler.get_mut(ni).and_then(|n| n.yazi.as_mut()).and_then(|y| y.paragraflar.get_mut(k.paragraf)) {
                paragrafta_degistir(p, k.aralik.clone(), yeni);
            }
        }
        Yer::Hucre(ni, r, c) => {
            if let Some(Tur::Tablo(t)) = sl.nesneler.get_mut(ni).map(|n| &mut n.tur) {
                if let Some(p) = Rc::make_mut(t).satirlar.get_mut(r).and_then(|(_, s)| s.get_mut(c)).and_then(|h| h.yazi.paragraflar.get_mut(k.paragraf)) {
                    paragrafta_degistir(p, k.aralik.clone(), yeni);
                }
            }
        }
    }
}

// ------------------------------------------------------------------ arayüz

fn secenek(ui: &Uygulama) -> Secenek {
    let a = g(ui);
    Secenek { aranan: a.get_sb_aranan().to_string(), buyuk_kucuk: a.get_sb_bk(), tam_sozcuk: a.get_sb_tam() }
}

fn durum_yaz(ui: &Uygulama) {
    let (n, i, k) = DURUM.with(|d| {
        let d = d.borrow();
        (d.0.len(), d.1, d.0.get(d.1).cloned())
    });
    let a = g(ui);
    let metin = if a.get_sb_aranan().is_empty() {
        String::new()
    } else if n == 0 {
        tr("Bulunamadı").into()
    } else {
        let yer = match k {
            Some(Konum { yer: Yer::Notlar, slayt, .. }) => trf(" · {}. slayt notları", &[&(slayt + 1)]),
            Some(Konum { slayt, .. }) => format!(" · {}. slayt", slayt + 1),
            None => String::new(),
        };
        format!("{} / {n}{yer}", i + 1)
    };
    a.set_sb_durum(metin.into());
}

/// Arama metni ya da seçenek değişti: etkin slayttan başlayarak ilk eşleşmeye gider.
pub fn ara(ui: &Uygulama) {
    let s = secenek(ui);
    let (v, etkin) = hal(|h| (eslesmeler(&h.sunum, &s), h.etkin));
    let i = v.iter().position(|k| k.slayt >= etkin).unwrap_or(0);
    let bos = v.is_empty();
    DURUM.with(|d| *d.borrow_mut() = (v, i));
    if !bos {
        goster(ui);
    }
    durum_yaz(ui);
}

fn goster(ui: &Uygulama) {
    let Some(k) = DURUM.with(|d| {
        let d = d.borrow();
        d.0.get(d.1).cloned()
    }) else {
        return;
    };
    if hal(|h| h.etkin != k.slayt) {
        slayt_sec(ui, k.slayt);
    }
    if hal(|h| h.duzen.is_some()) {
        duzen_bitir(ui, true);
    }
    hal(|h| match k.yer {
        Yer::Nesne(ni) => {
            h.secim = Some(ni);
            h.hucre = None;
        }
        Yer::Hucre(ni, r, c) => {
            h.secim = Some(ni);
            h.hucre = Some((r, c));
        }
        Yer::Notlar => {
            h.secim = None;
            h.hucre = None;
        }
    });
    if k.yer == Yer::Notlar {
        g(ui).set_notlar_acik(true);
    }
    kucukleri_goster(ui);
    ciz(ui);
    durumu_goster(ui);
}

pub fn ac(ui: &Uygulama, degistir: bool) {
    let a = g(ui);
    a.set_sb_degistir(degistir);
    a.set_sb_acik(true);
    a.set_sb_odak(a.get_sb_odak() + 1);
    ara(ui);
}

pub fn kapat(ui: &Uygulama) {
    g(ui).set_sb_acik(false);
    DURUM.with(|d| *d.borrow_mut() = (Vec::new(), 0));
}

pub fn git(ui: &Uygulama, yon: i32) {
    // Sunum değişmiş olabilir: listeyi yenile, sırayı koru.
    let s = secenek(ui);
    let v = hal(|h| eslesmeler(&h.sunum, &s));
    let n = v.len();
    DURUM.with(|d| {
        let mut d = d.borrow_mut();
        let i = if n == 0 { 0 } else { (d.1.min(n - 1) as i64 + yon as i64).rem_euclid(n as i64) as usize };
        *d = (v, i);
    });
    if n > 0 {
        goster(ui);
    }
    durum_yaz(ui);
}

pub fn degistir_bir(ui: &Uygulama) {
    let s = secenek(ui);
    let yeni = g(ui).get_sb_yeni().to_string();
    let v = hal(|h| eslesmeler(&h.sunum, &s));
    if v.is_empty() {
        return durum_yaz(ui);
    }
    let i = DURUM.with(|d| d.borrow().1).min(v.len() - 1);
    hal(|h| {
        h.degisecek();
        degistir(&mut h.sunum, &v[i], &yeni);
    });
    let v = hal(|h| eslesmeler(&h.sunum, &s));
    let n = v.len();
    DURUM.with(|d| *d.borrow_mut() = (v, if n == 0 { 0 } else { i % n }));
    hepsini_yenile(ui);
    notlari_goster(ui);
    if n > 0 {
        goster(ui);
    }
    durum_yaz(ui);
}

pub fn tumunu(ui: &Uygulama) {
    let s = secenek(ui);
    let yeni = g(ui).get_sb_yeni().to_string();
    let n = hal(|h| {
        let v = eslesmeler(&h.sunum, &s);
        if v.is_empty() {
            return 0;
        }
        h.degisecek();
        // Sondan başa: aynı paragraftaki önceki aralıklar kaymasın.
        for k in v.iter().rev() {
            degistir(&mut h.sunum, k, &yeni);
        }
        v.len()
    });
    DURUM.with(|d| *d.borrow_mut() = (Vec::new(), 0));
    if n > 0 {
        hepsini_yenile(ui);
        notlari_goster(ui);
    }
    g(ui).set_sb_durum(if n == 0 { tr("Bulunamadı").into() } else { trf("{} yer değiştirildi", &[&n]).into() });
}

#[cfg(test)]
mod testler {
    use super::*;

    fn p(dilimler: &[&str]) -> Paragraf {
        Paragraf { dilimler: dilimler.iter().map(|m| Dilim { metin: m.to_string(), bicim: Bicim::default() }).collect(), ..Paragraf::default() }
    }

    #[test]
    fn dilimler_arasi_degistirme() {
        let mut a = p(&["Merha", "ba dün", "ya"]);
        paragrafta_degistir(&mut a, 3..8, "XY");
        assert_eq!(a.metin(), "MerXYdünya");
        assert_eq!(a.dilimler.len(), 3);
        let mut b = p(&["abc"]);
        paragrafta_degistir(&mut b, 0..3, "");
        assert!(b.dilimler.is_empty());
    }

    #[test]
    fn sunumda_ara_ve_degistir() {
        let mut s = Sunum::default();
        let mut sl = Slayt::default();
        let mut n = Nesne::yeni(Tur::Sekil("rect".into()), 0, 0, 100, 100);
        n.yazi = Some(Yazi { paragraflar: vec![p(&["İstanbul ve ", "istanbul"])], ..Yazi::default() });
        sl.nesneler.push(n);
        sl.notlar = "Birinci satır\nİSTANBUL notu".into();
        s.slaytlar.push(sl);
        let sec = Secenek { aranan: "istanbul".into(), ..Secenek::default() };
        let v = eslesmeler(&s, &sec);
        assert_eq!(v.len(), 3);
        assert_eq!(v[2].yer, Yer::Notlar);
        for k in v.iter().rev() {
            degistir(&mut s, k, "Ankara");
        }
        assert_eq!(s.slaytlar[0].nesneler[0].metin(), "Ankara ve Ankara");
        assert_eq!(s.slaytlar[0].notlar, "Birinci satır\nAnkara notu");
    }
}
