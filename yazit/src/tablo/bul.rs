//! Hesap tablosunda bul ve değiştir: ızgaranın üstünde açılan çubuk.
//! Değerlerde ya da formüllerde, bu sayfada ya da bütün kitapta arar;
//! "Tümünü değiştir" tek geri alma adımıdır.

use bacak_sdk::dil::{tr, trf};
use super::*;

/// Aramanın seçenekleri (çubuktan okunur).
struct Secenek {
    aranan: String,
    buyuk_kucuk: bool,
    tum_hucre: bool,
    kitap: bool,
    formul: bool,
}

fn secenek(ui: &Uygulama) -> Secenek {
    let g = t(ui);
    Secenek { aranan: g.get_tb_aranan().to_string(), buyuk_kucuk: g.get_tb_bk(), tum_hucre: g.get_tb_tum(), kitap: g.get_tb_kitap(), formul: g.get_tb_formul() }
}

/// Hücrenin aranacak metni: formüllerde girdi metni, değerlerde görünen metin.
fn metin(k: &Kitap, si: usize, a: Adres, formul: bool) -> String {
    let s = &k.sayfalar[si];
    let Some(h) = s.hucre(a) else { return String::new() };
    if formul {
        gorunus::girdi_metni(&h.icerik, &k.stil(h.stil).sayi)
    } else {
        suzgec::gorunen(k, si, a)
    }
}

fn eslesir(m: &str, o: &Secenek) -> bool {
    let r = crate::bul::ara(m, &o.aranan, o.buyuk_kucuk, false);
    if o.tum_hucre {
        r.len() == 1 && r[0] == (0..m.len())
    } else {
        !r.is_empty()
    }
}

/// Eşleşen hücreler (sayfa sırasıyla, sayfa içinde satır satır).
fn eslesmeler(k: &Kitap, etkin: usize, o: &Secenek) -> Vec<(usize, Adres)> {
    if o.aranan.is_empty() {
        return Vec::new();
    }
    let sayfalar: Vec<usize> = if o.kitap { (0..k.sayfalar.len()).collect() } else { vec![etkin] };
    let mut v = Vec::new();
    for si in sayfalar {
        let s = &k.sayfalar[si];
        let mut adresler: Vec<Adres> = s.hucreler.iter().filter(|(_, h)| !matches!(h.icerik, Icerik::Bos)).map(|(a, _)| *a).collect();
        adresler.sort();
        for a in adresler {
            if s.satir_boyu(a.satir) <= 0.0 || s.sutun_eni(a.sutun) <= 0.0 {
                continue;
            }
            if eslesir(&metin(k, si, a, o.formul), o) {
                v.push((si, a));
            }
        }
    }
    v
}

/// Eşleşmeleri işaretler ve sayacı yazar.
pub fn goster(ui: &Uygulama) {
    let g = t(ui);
    if !g.get_tb_acik() {
        if slint::Model::row_count(&g.get_tb_kutular()) > 0 {
            g.set_tb_kutular(model(Vec::new()));
        }
        return;
    }
    let o = secenek(ui);
    let (kutular, durum) = hal(|h| {
        let si = h.kitap.etkin;
        let v = eslesmeler(&h.kitap, si, &o);
        let (r0, r1, c0, c1) = h.pencere;
        let kutular: Vec<HtKutu> = v
            .iter()
            .filter(|(s, a)| *s == si && (r0..=r1).contains(&a.satir) && (c0..=c1).contains(&a.sutun))
            .take(2000)
            .map(|(_, a)| {
                let ar = h.sayfa().birlesik_aralik(*a).unwrap_or(Aralik::tek(*a));
                let (x, y, w, hh) = h.kutu(ar);
                let gecerli = *a == h.imlec;
                HtKutu { x, y, w, h: hh, renk: if gecerli { renk(0xff9800) } else { renk(0xffd54f) } }
            })
            .collect();
        let durum = if o.aranan.is_empty() {
            String::new()
        } else if v.is_empty() {
            tr("Bulunamadı").to_string()
        } else {
            match v.iter().position(|&(s, a)| s == si && a == h.imlec) {
                Some(i) => format!("{} / {}", i + 1, v.len()),
                None => trf("{} eşleşme", &[&v.len()]),
            }
        };
        (kutular, durum)
    });
    g.set_tb_kutular(model(kutular));
    g.set_tb_durum(durum.into());
}

pub fn ac(ui: &Uygulama, degistir: bool) {
    let g = t(ui);
    // Seçili tek hücrenin metni aranan olarak önerilir (çubuk boşsa).
    if g.get_tb_aranan().is_empty() {
        let m = hal(|h| if h.secim().tek_mi() { suzgec::gorunen(&h.kitap, h.kitap.etkin, h.imlec) } else { String::new() });
        if !m.is_empty() && m.chars().count() < 60 {
            g.set_tb_aranan(m.into());
        }
    }
    g.set_tb_degistir(degistir || g.get_tb_degistir());
    g.set_tb_acik(true);
    g.set_tb_odak(g.get_tb_odak() + 1);
    goster(ui);
}

pub fn kapat(ui: &Uygulama) {
    t(ui).set_tb_acik(false);
    goster(ui);
}

/// `yon` 1 sonraki, -1 önceki eşleşme.
pub fn git(ui: &Uygulama, yon: i32) {
    let o = secenek(ui);
    let hedef = hal(|h| {
        let si = h.kitap.etkin;
        let v = eslesmeler(&h.kitap, si, &o);
        if v.is_empty() {
            return None;
        }
        let simdi = (si, h.imlec);
        let i = if yon >= 0 { v.iter().position(|&x| x > simdi).unwrap_or(0) } else { v.iter().rposition(|&x| x < simdi).unwrap_or(v.len() - 1) };
        Some(v[i])
    });
    match hedef {
        Some((s, a)) => {
            if s != hal(|h| h.kitap.etkin) {
                sayfa_sec(ui, s);
            }
            sec(ui, a, a);
            goster(ui);
        }
        None => {
            goster(ui);
            if !o.aranan.is_empty() {
                crate::bildir(ui, trf("“{}” bulunamadı.", &[&o.aranan]));
            }
        }
    }
}

/// Girdi metninde değiştirme; sonuç hücre içeriği.
fn yeni_icerik(eski: &str, o: &Secenek, yeni: &str, metin_bicimi: bool) -> Option<Result<Icerik, String>> {
    let r = crate::bul::ara(eski, &o.aranan, o.buyuk_kucuk, false);
    if r.is_empty() || (o.tum_hucre && !(r.len() == 1 && r[0] == (0..eski.len()))) {
        return None;
    }
    let mut m = String::with_capacity(eski.len());
    let mut son = 0;
    for x in r {
        m.push_str(&eski[son..x.start]);
        m.push_str(yeni);
        son = x.end;
    }
    m.push_str(&eski[son..]);
    Some(girdiyi_coz(&m, metin_bicimi).map(|x| x.0))
}

/// Bir hücrede değiştirir; değiştiyse `Ok(true)`.
fn hucrede(h: &mut Hal, si: usize, a: Adres, o: &Secenek, yeni: &str) -> Result<bool, String> {
    let Some(hc) = h.kitap.sayfalar[si].hucre(a).cloned() else { return Ok(false) };
    let kod = h.kitap.stil(hc.stil).sayi.clone();
    let eski = gorunus::girdi_metni(&hc.icerik, &kod);
    match yeni_icerik(&eski, o, yeni, &*kod == "@") {
        None => Ok(false),
        Some(Err(e)) => Err(format!("{}: {e}", a.a1())),
        Some(Ok(ic)) => {
            h.kitap.sayfalar[si].koy(a, Hucre { icerik: ic, stil: hc.stil });
            Ok(true)
        }
    }
}

/// Geçerli hücre eşleşiyorsa değiştirir, sonra sonrakine gider.
pub fn degistir(ui: &Uygulama) {
    let o = secenek(ui);
    let yeni = t(ui).get_tb_yeni().to_string();
    let sonuc = hal(|h| {
        let (si, a) = (h.kitap.etkin, h.imlec);
        if !eslesir(&metin(&h.kitap, si, a, o.formul), &o) {
            return Ok(false);
        }
        h.geri_kaydet();
        let r = hucrede(h, si, a, &o, &yeni);
        if !matches!(r, Ok(true)) {
            if let Some(g) = h.geri.pop() {
                h.kitap = g.kitap;
            }
        }
        r
    });
    match sonuc {
        Ok(true) => {
            degisti(ui);
            git(ui, 1);
        }
        Ok(false) => git(ui, 1),
        Err(e) => crate::bildir(ui, e),
    }
}

pub fn tumunu(ui: &Uygulama) {
    let o = secenek(ui);
    if o.aranan.is_empty() {
        return;
    }
    let yeni = t(ui).get_tb_yeni().to_string();
    let sonuc = hal(|h| {
        let v = eslesmeler(&h.kitap, h.kitap.etkin, &o);
        if v.is_empty() {
            return (0, Vec::new());
        }
        h.geri_kaydet();
        let mut n = 0;
        let mut hatalar = Vec::new();
        for (si, a) in v {
            match hucrede(h, si, a, &o, &yeni) {
                Ok(true) => n += 1,
                Ok(false) => {}
                Err(e) => hatalar.push(e),
            }
        }
        if n == 0 {
            if let Some(g) = h.geri.pop() {
                h.kitap = g.kitap;
            }
        }
        (n, hatalar)
    });
    match sonuc {
        (0, h) if h.is_empty() => crate::bildir(ui, trf("“{}” bulunamadı.", &[&o.aranan])),
        (n, h) => {
            if n > 0 {
                degisti(ui);
            }
            let ek = if h.is_empty() { String::new() } else { trf(" {} hücre değiştirilemedi ({}).", &[&h.len(), &h[0]]) };
            crate::bildir(ui, trf("{} hücrede değiştirildi.{} Geri al ile dönülür.", &[&n, &ek]));
            goster(ui);
        }
    }
}

#[cfg(test)]
mod testler {
    use super::*;

    fn o(aranan: &str, formul: bool, tum: bool) -> Secenek {
        Secenek { aranan: aranan.into(), buyuk_kucuk: false, tum_hucre: tum, kitap: true, formul }
    }

    #[test]
    fn arama_ve_degistirme() {
        let mut k = Kitap::yeni();
        k.sayfalar.push(Sayfa::yeni("İkinci"));
        let s = &mut k.sayfalar[0];
        s.icerik_koy(Adres::yeni(0, 0), Icerik::Metin("Ankara şubesi".into()));
        s.icerik_koy(Adres::yeni(1, 0), Icerik::Sayi(12.5));
        s.icerik_koy(Adres::yeni(2, 0), Icerik::Formul(Rc::new(formul::coz("A2*2", true).unwrap())));
        k.sayfalar[1].icerik_koy(Adres::yeni(4, 1), Icerik::Metin("ANKARA".into()));
        // Türkçe büyük/küçük katlama, iki sayfa
        assert_eq!(eslesmeler(&k, 0, &o("ankara", false, false)), vec![(0, Adres::yeni(0, 0)), (1, Adres::yeni(4, 1))]);
        assert_eq!(eslesmeler(&k, 0, &o("ankara", false, true)), vec![(1, Adres::yeni(4, 1))]);
        // Değerlerde 25 (formül sonucu) bulunur, formüllerde A2 bulunur
        assert_eq!(eslesmeler(&k, 0, &o("25", false, false)), vec![(0, Adres::yeni(2, 0))]);
        assert_eq!(eslesmeler(&k, 0, &o("A2", true, false)), vec![(0, Adres::yeni(2, 0))]);
        // Formülde değiştirme: A2 → A1
        let x = yeni_icerik("=A2*2", &o("A2", true, false), "A1", false).unwrap().unwrap();
        assert!(matches!(x, Icerik::Formul(_)));
        // Sayı metni sayıya döner
        assert!(matches!(yeni_icerik("12,5", &o("12", true, false), "40", false), Some(Ok(Icerik::Sayi(n))) if (n - 40.5).abs() < 1e-9));
        assert!(yeni_icerik("Ankara şubesi", &o("ankara", true, true), "X", false).is_none());
    }
}
