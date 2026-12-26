//! Otomatik süzgeç (XLSX `autoFilter`) ve satır/sütun gizleme.

use bacak_sdk::dil::{tr, trf};
use std::collections::BTreeMap;

use super::*;
use crate::{HtSecenek, HtSuzDugme};
use model::Suzgec;

/// Boş hücreler süzgeç listesinde böyle görünür (değeri boş metindir).
// dil: tablo
pub const BOS: &str = "(Boşlar)";

/// Açık süzgeç penceresi: sütun ve (değer, seçili) listesi.
type Pencere = Option<(u32, Vec<(String, bool)>)>;

thread_local! {
    static PENCERE: RefCell<Pencere> = const { RefCell::new(None) };
}

/// Hücrenin ekranda görünen metni (süzgeç bununla karşılaştırır).
pub fn gorunen(k: &Kitap, si: usize, a: Adres) -> String {
    let kod = k.sayfalar[si].hucre(a).map(|h| k.stil(h.stil).sayi.clone());
    gorunus::bicimle(&k.deger(si, a), kod.as_deref().unwrap_or("")).metin.trim().to_string()
}

fn dolu(s: &Sayfa, a: Adres) -> bool {
    s.hucre(a).is_some_and(|h| !matches!(h.icerik, Icerik::Bos))
}

/// Alanın son veri satırı: hemen altına eklenen satırlar da alana katılır.
fn veri_sonu(s: &Sayfa, alan: &Aralik) -> u32 {
    let mut son = alan.son.satir;
    while son + 1 < AZAMI_SATIR && (alan.bas.sutun..=alan.son.sutun).any(|c| dolu(s, Adres::yeni(son + 1, c))) {
        son += 1;
    }
    son
}

/// Süzgeci uygular: koşula uymayan veri satırları gizlenir, uyanlar açılır.
pub fn uygula(k: &mut Kitap, si: usize) {
    let Some(mut f) = k.sayfalar[si].suzgec.clone() else { return };
    f.alan.son.satir = veri_sonu(&k.sayfalar[si], &f.alan);
    let gorunurluk: Vec<(u32, bool)> = (f.alan.bas.satir + 1..=f.alan.son.satir)
        .map(|r| {
            let uyar = f.sutunlar.iter().all(|(&c, izin)| {
                let m = gorunen(k, si, Adres::yeni(r, f.alan.bas.sutun + c));
                izin.contains(&m)
            });
            (r, uyar)
        })
        .collect();
    let s = &mut k.sayfalar[si];
    for (r, uyar) in gorunurluk {
        let boy = s.satir_boy.get(&r).copied();
        if uyar {
            if boy == Some(0.0) {
                match f.eski_boy.remove(&r) {
                    Some(b) => s.satir_boy.insert(r, b),
                    None => s.satir_boy.remove(&r),
                };
            }
        } else if boy != Some(0.0) {
            if let Some(b) = boy {
                f.eski_boy.insert(r, b);
            }
            s.satir_boy.insert(r, 0.0);
        }
    }
    s.suzgec = Some(f);
    s.degisti();
}

/// Süzgeç kalkar; gizlenen satırlar açılır.
fn kaldir(k: &mut Kitap, si: usize) {
    if let Some(f) = k.sayfalar[si].suzgec.as_mut() {
        f.sutunlar.clear();
        f.diger.clear();
    }
    uygula(k, si);
    k.sayfalar[si].suzgec = None;
}

/// "Süz" düğmesi: süzgeç varsa kaldırır, yoksa geçerli bölgeye koyar.
pub fn ac_kapat(ui: &Uygulama) {
    let hata = hal(|h| {
        let si = h.kitap.etkin;
        if h.kitap.sayfalar[si].suzgec.is_some() {
            h.geri_kaydet();
            kaldir(&mut h.kitap, si);
            return None;
        }
        let sec = h.secim();
        let alan = if sec.tek_mi() { gecerli_bolge(h) } else { sec };
        if alan.tek_mi() && !dolu(h.sayfa(), alan.bas) {
            return Some(tr("Süzmek için veri içeren bir hücre seçin."));
        }
        if alan.sutun_sayisi() > 1000 {
            return Some(tr("Süzgeç en çok 1000 sütunluk alana konabilir."));
        }
        h.geri_kaydet();
        h.sayfa_mut().suzgec = Some(Suzgec { alan, ..Default::default() });
        uygula(&mut h.kitap, si);
        None
    });
    match hata {
        Some(e) => crate::bildir(ui, e),
        None => degisti(ui),
    }
}

/// "Süzgeci temizle": tüm sütunların koşulu kalkar, süzgeç düğmeleri kalır.
pub fn temizle(ui: &Uygulama) {
    let var = hal(|h| {
        let si = h.kitap.etkin;
        if h.sayfa().suzgec.as_ref().is_none_or(|f| f.sutunlar.is_empty()) {
            return false;
        }
        h.geri_kaydet();
        if let Some(f) = h.sayfa_mut().suzgec.as_mut() {
            f.sutunlar.clear();
        }
        uygula(&mut h.kitap, si);
        true
    });
    if var {
        degisti(ui);
    }
}

/// Başlık hücrelerindeki süzgeç düğmeleri (içerik pikseli).
pub fn dugmeler(h: &Hal) -> Vec<HtSuzDugme> {
    let Some(f) = &h.sayfa().suzgec else { return Vec::new() };
    let o = h.yakinlik;
    (f.alan.bas.sutun..=f.alan.son.sutun)
        .filter(|&c| h.sayfa().sutun_eni(c) > 0.0)
        .map(|c| {
            let (x, y, w, hh) = h.kutu(Aralik::tek(Adres::yeni(f.alan.bas.satir, c)));
            let k = (hh - 2.0).clamp(14.0 * o, 22.0 * o).min(w - 2.0).max(4.0);
            HtSuzDugme { x: x + w - k - 1.0, y: y + hh - k - 1.0, w: k, h: k, sutun: c as i32, etkin: f.sutunlar.contains_key(&(c - f.alan.bas.sutun)) }
        })
        .collect()
}

fn pencereyi_goster(ui: &Uygulama) {
    let ogeler = PENCERE.with_borrow(|p| p.as_ref().map(|(_, v)| v.clone()).unwrap_or_default());
    let tumu = ogeler.iter().all(|(_, s)| *s);
    t(ui).set_suzgec_tumu(tumu);
    t(ui).set_suzgec_ogeler(model(
        ogeler.into_iter().map(|(m, secili)| HtSecenek { metin: if m.is_empty() { tr(BOS).into() } else { m.into() }, secili }).collect(),
    ));
}

/// Sütunun süzgeç penceresini hazırlar (benzersiz değerler, sıralı).
pub fn pencere_ac(ui: &Uygulama, sutun: u32) {
    let (baslik, ogeler) = hal(|h| {
        let si = h.kitap.etkin;
        let Some(f) = h.sayfa().suzgec.clone() else { return (String::new(), Vec::new()) };
        let son = veri_sonu(h.sayfa(), &f.alan);
        let ofset = sutun.saturating_sub(f.alan.bas.sutun);
        let mut gorulen: HashMap<String, Deger> = HashMap::new();
        for r in f.alan.bas.satir + 1..=son.min(f.alan.bas.satir + 100_000) {
            let a = Adres::yeni(r, sutun);
            gorulen.entry(gorunen(&h.kitap, si, a)).or_insert_with(|| h.kitap.deger(si, a));
        }
        let mut v: Vec<(String, Deger)> = gorulen.into_iter().collect();
        v.sort_by(|(am, a), (bm, b)| match (am.is_empty(), bm.is_empty()) {
            (true, true) => std::cmp::Ordering::Equal,
            (true, false) => std::cmp::Ordering::Greater,
            (false, true) => std::cmp::Ordering::Less,
            _ => hesap::karsilastir(a, b).then_with(|| am.cmp(bm)),
        });
        let izin = f.sutunlar.get(&ofset);
        let ogeler: Vec<(String, bool)> = v.into_iter().map(|(m, _)| { let s = izin.is_none_or(|i| i.contains(&m)); (m, s) }).collect();
        let baslik = gorunen(&h.kitap, si, Adres::yeni(f.alan.bas.satir, sutun));
        (if baslik.is_empty() { trf("{} sütunu", &[&sutun_adi(sutun)]) } else { baslik }, ogeler)
    });
    t(ui).set_suzgec_baslik(baslik.into());
    PENCERE.set(Some((sutun, ogeler)));
    pencereyi_goster(ui);
}

pub fn isaretle(ui: &Uygulama, i: usize) {
    PENCERE.with_borrow_mut(|p| {
        if let Some(o) = p.as_mut().and_then(|(_, v)| v.get_mut(i)) {
            o.1 = !o.1;
        }
    });
    pencereyi_goster(ui);
}

pub fn tumunu_isaretle(ui: &Uygulama) {
    PENCERE.with_borrow_mut(|p| {
        if let Some((_, v)) = p.as_mut() {
            let hepsi = v.iter().all(|(_, s)| *s);
            v.iter_mut().for_each(|o| o.1 = !hepsi);
        }
    });
    pencereyi_goster(ui);
}

/// Penceredeki seçim süzgece yazılır.
pub fn tamam(ui: &Uygulama) {
    let Some((sutun, v)) = PENCERE.take() else { return };
    hal(|h| {
        let si = h.kitap.etkin;
        let Some(bas) = h.sayfa().suzgec.as_ref().map(|f| f.alan.bas.sutun) else { return };
        h.geri_kaydet();
        let f = h.sayfa_mut().suzgec.as_mut().expect("süzgeç");
        let ofset = sutun - bas;
        if v.iter().all(|(_, s)| *s) {
            f.sutunlar.remove(&ofset);
        } else {
            f.sutunlar.insert(ofset, v.into_iter().filter(|(_, s)| *s).map(|(m, _)| m).collect());
        }
        f.diger.remove(&ofset);
        uygula(&mut h.kitap, si);
    });
    degisti(ui);
}

/// Penceredeki sütuna göre süzgeç alanını sıralar.
pub fn sirala(ui: &Uygulama, artan: bool) {
    let Some((sutun, _)) = PENCERE.take() else { return };
    let hata = hal(|h| {
        let si = h.kitap.etkin;
        let mut f = h.sayfa().suzgec.clone()?;
        f.alan.son.satir = veri_sonu(h.sayfa(), &f.alan);
        h.geri_kaydet();
        let sonuc = super::sirala_alan(h, f.alan, true, sutun, artan);
        if sonuc.is_err() {
            h.geri.pop();
        } else {
            uygula(&mut h.kitap, si);
        }
        sonuc.err()
    });
    match hata {
        Some(e) => crate::bildir(ui, e),
        None => degisti(ui),
    }
}

/// Seçili satırları (`satir`) ya da sütunları gizler / açar.
pub fn gizle(ui: &Uygulama, satir: bool, goster: bool) {
    let bilgi = hal(|h| {
        let a = h.islem_araligi();
        h.geri_kaydet();
        let s = h.sayfa_mut();
        let harita = if satir { &mut s.satir_boy } else { &mut s.sutun_en };
        let (bas, son) = if satir { (a.bas.satir, a.son.satir) } else { (a.bas.sutun, a.son.sutun) };
        if !goster {
            for i in bas..=son {
                harita.insert(i, 0.0);
            }
            s.degisti();
            return None;
        }
        let gizliler: Vec<u32> = harita.range(bas..=son).filter(|(_, &b)| b <= 0.0).map(|(&i, _)| i).collect();
        // Seçimde gizli yoksa sayfadaki tüm gizliler açılır.
        let (gizliler, hepsi) = if gizliler.is_empty() { (harita.iter().filter(|(_, &b)| b <= 0.0).map(|(&i, _)| i).collect(), true) } else { (gizliler, false) };
        for i in &gizliler {
            harita.remove(i);
        }
        s.degisti();
        match (gizliler.is_empty(), hepsi) {
            (true, _) => {
                h.geri.pop();
                Some(if satir { tr("Gizli satır yok.") } else { tr("Gizli sütun yok.") })
            }
            (false, true) => Some(if satir { tr("Sayfadaki tüm gizli satırlar açıldı.") } else { tr("Sayfadaki tüm gizli sütunlar açıldı.") }),
            _ => None,
        }
    });
    if let Some(b) = bilgi {
        crate::bildir(ui, b);
    }
    degisti(ui);
}

/// `autoFilter` öğesi (süzgeç yoksa boş).
pub fn xml(s: &Sayfa) -> String {
    let Some(f) = &s.suzgec else { return String::new() };
    let mut sutunlar: BTreeMap<u32, String> = f.diger.clone();
    for (&c, izin) in &f.sutunlar {
        let bos = if izin.iter().any(String::is_empty) { " blank=\"1\"" } else { "" };
        let mut o = format!("<filterColumn colId=\"{c}\"><filters{bos}>");
        for m in izin.iter().filter(|m| !m.is_empty()) {
            o.push_str(&format!("<filter val=\"{}\"/>", xlsx::xml_kac(m)));
        }
        o.push_str("</filters></filterColumn>");
        sutunlar.insert(c, o);
    }
    let alan = f.alan.a1();
    if sutunlar.is_empty() {
        format!("<autoFilter ref=\"{alan}\"/>")
    } else {
        format!("<autoFilter ref=\"{alan}\">{}</autoFilter>", sutunlar.into_values().collect::<String>())
    }
}

/// `autoFilter` öğesini okur; anlaşılmayan sütun koşulları olduğu gibi saklanır.
pub fn oku(af: roxmltree::Node, ham: &str) -> Option<Suzgec> {
    let alan = af.attribute("ref").and_then(Aralik::coz)?;
    let mut f = Suzgec { alan, ..Default::default() };
    for fc in af.children().filter(|n| n.has_tag_name((xlsx::ANA, "filterColumn"))) {
        let Some(c) = fc.attribute("colId").and_then(|v| v.parse::<u32>().ok()) else { continue };
        match fc.children().find(|n| n.has_tag_name((xlsx::ANA, "filters"))) {
            Some(fl) if !fl.children().any(|n| n.has_tag_name((xlsx::ANA, "dateGroupItem"))) => {
                let mut v: Vec<String> = fl.children().filter(|n| n.has_tag_name((xlsx::ANA, "filter"))).filter_map(|n| n.attribute("val")).map(|m| m.trim().to_string()).collect();
                if matches!(fl.attribute("blank"), Some("1" | "true")) {
                    v.push(String::new());
                }
                f.sutunlar.insert(c, v);
            }
            _ => {
                f.diger.insert(c, ham[fc.range()].to_string());
            }
        }
    }
    Some(f)
}

#[cfg(test)]
mod testler {
    use super::*;

    fn kitap() -> Kitap {
        let mut k = Kitap::default();
        let s = &mut k.sayfalar[0];
        for (r, (ad, sinif)) in [("Ad", "Sınıf"), ("Ali", "9-A"), ("Ayşe", "9-B"), ("Can", "9-A"), ("Deniz", "")].iter().enumerate() {
            s.hucreler.insert(Adres::yeni(r as u32, 0), Hucre { icerik: Icerik::Metin(Rc::from(*ad)), ..Default::default() });
            if !sinif.is_empty() {
                s.hucreler.insert(Adres::yeni(r as u32, 1), Hucre { icerik: Icerik::Metin(Rc::from(*sinif)), ..Default::default() });
            }
        }
        s.satir_boy.insert(2, 30.0);
        s.degisti();
        k
    }

    #[test]
    fn suzgec_gizler_acar_ve_boyu_korur() {
        let mut k = kitap();
        let alan = Aralik::iki(Adres::yeni(0, 0), Adres::yeni(3, 1));
        k.sayfalar[0].suzgec = Some(Suzgec { alan, sutunlar: BTreeMap::from([(1, vec!["9-A".to_string()])]), ..Default::default() });
        uygula(&mut k, 0);
        let s = &k.sayfalar[0];
        // Alan altındaki "Deniz" satırı da alana katılır; boş sınıf süzülür.
        assert_eq!(s.suzgec.as_ref().unwrap().alan.son.satir, 4);
        assert_eq!([1, 2, 3, 4].map(|r| s.satir_boyu(r) == 0.0), [false, true, false, true]);
        kaldir(&mut k, 0);
        let s = &k.sayfalar[0];
        assert_eq!(s.satir_boyu(2), 30.0);
        assert!(!s.satir_boy.contains_key(&4) && s.suzgec.is_none());
    }

    #[test]
    fn xml_gidis_donus() {
        let mut s = Sayfa::yeni("S");
        let mut f = Suzgec { alan: Aralik::iki(Adres::yeni(0, 0), Adres::yeni(9, 2)), ..Default::default() };
        f.sutunlar.insert(1, vec!["9-A".into(), "A&B".into(), String::new()]);
        f.diger.insert(2, r#"<filterColumn colId="2"><top10 val="5"/></filterColumn>"#.into());
        s.suzgec = Some(f.clone());
        let x = format!(r#"<worksheet xmlns="{}">{}</worksheet>"#, xlsx::ANA, xml(&s));
        let d = roxmltree::Document::parse(&x).unwrap();
        let af = d.root_element().first_element_child().unwrap();
        assert_eq!(oku(af, &x), Some(f));
    }
}
