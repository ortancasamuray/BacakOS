//! Tasarım sekmesi: kenar boşlukları, yönlendirme, kâğıt boyutu, satır
//! numaraları, filigran ve sayfa rengi (Euro-Office'teki Tasarım sekmesi).

use bacak_sdk::dil::tr;
use crate::belge::{Filigran, Paragraf, Sayfa, Stil, Sutun, BOYUTLAR, FILIGRANLAR, KENARLAR, TWIP};
use crate::{degisik_yap, durum, yeniden_diz, Uygulama};
use slint::Model;
use std::cell::Cell;

/// Sayfa renkleri (app.slint `sayfa-renkleri` ile aynı sıra).
pub const SAYFA_RENKLERI: [u32; 8] = [0xFFF8DC, 0xE8F5E9, 0xE3F2FD, 0xFCE4EC, 0xEDE7F6, 0xF2F2F2, 0xFFE9D6, 0xE0F2F1];

thread_local! {
    /// (sol kenar, yazı alanı eni) piksel, yakınlık 1: dizim ve çizim okur.
    static ALAN: Cell<(f32, f32)> = Cell::new({
        let s = Sayfa::default();
        (s.sol as f32 / TWIP, s.metin_eni())
    });
}

/// Sol kenar boşluğu (piksel, yakınlık 1).
pub fn sol_kenar() -> f32 {
    ALAN.with(|a| a.get().0)
}

/// Yazı alanının eni (piksel, yakınlık 1).
pub fn metin_alani() -> f32 {
    ALAN.with(|a| a.get().1)
}

fn renk(rgb: u32) -> slint::Color {
    slint::Color::from_rgb_u8((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8)
}

/// Belgedeki sayfa düzenini ekrana yansıtır; yazı alanı değiştiyse
/// paragraflar yeniden dizilir.
pub fn goster(ui: &Uygulama) {
    let (s, filigran) = durum(|d| (d.sayfa.clone(), d.ust.filigran.clone()));
    let px = |t: u32| t as f32 / TWIP;
    ui.set_sayfa_en(px(s.en));
    ui.set_sayfa_boy(px(s.boy));
    ui.set_kenar_sol_px(px(s.sol));
    ui.set_kenar_sag_px(px(s.sag));
    ui.set_kenar_ust_px(px(s.ust));
    ui.set_kenar_alt_px(px(s.alt));
    crate::sayfala::iste();
    ui.set_sayfa_rengi(renk(s.renk.unwrap_or(0xFFFFFF)));
    ui.set_sayfa_renk_sira(s.renk.and_then(|r| SAYFA_RENKLERI.iter().position(|x| *x == r)).map_or(-1, |i| i as i32));
    ui.set_satir_no(s.satir_no);
    ui.set_heceleme_acik(crate::heceleme::acik());
    ui.set_yatay(s.yatay());
    ui.set_boyut_sira(s.boyut().map_or(-1, |i| i as i32));
    ui.set_kenar_sira(s.kenar().map_or(-1, |i| i as i32));
    ui.set_sutun_sira(s.sutun_sira().map_or(-1, |i| i as i32));
    ui.set_metin_en_px(s.metin_eni());
    // İlk sütundan sonrakiler: yazı ilk sütunda akar, öbürleri kılavuzla gösterilir.
    let alanlar: Vec<crate::SutunAlani> =
        s.sutun.yerler(s.alan()).into_iter().skip(1).map(|(x, en)| crate::SutunAlani { x: px(s.sol + x), en: px(en) }).collect();
    ui.set_sutun_alanlari(slint::ModelRc::new(slint::VecModel::from(alanlar)));
    match &filigran {
        Some(f) => {
            ui.set_filigran(f.metin.as_str().into());
            ui.set_filigran_capraz(f.capraz);
            ui.set_filigran_yol(filigran_yolu(&s, f).into());
        }
        None => ui.set_filigran("".into()),
    }
    ui.set_filigran_sira(filigran.as_ref().and_then(|f| FILIGRANLAR.iter().position(|x| *x == f.metin || tr(x) == f.metin)).map_or(-1, |i| i as i32));

    let yeni = (px(s.sol), s.metin_eni());
    let eski = ALAN.with(|a| a.replace(yeni));
    if (eski.0 - yeni.0).abs() > 0.01 || (eski.1 - yeni.1).abs() > 0.01 {
        yeniden_diz();
        // Belge yüklenirken paragraflar henüz konmamış olabilir.
        if durum(|d| !d.paragraflar.is_empty()) {
            crate::yazim::imleci_goster(ui);
        }
    }
    crate::cizim::yenile_iste();
}

/// Filigranın sayfadaki yolu (mantıksal piksel, sayfanın sol üstünden).
pub fn filigran_yolu(s: &crate::belge::Sayfa, f: &crate::belge::Filigran) -> String {
    let px = |t: u32| t as f32 / TWIP;
    // Yazı sayfanın eninin (çaprazda köşegenin) büyük kısmını kaplasın.
    let (en, boy) = (px(s.en), px(s.boy));
    let alan = if f.capraz { en.hypot(boy) * 0.6 } else { en * 0.8 };
    let olcu = crate::duzen::olc(&f.metin, 100.0, true).max(1.0);
    let punto = (alan / olcu * 100.0).clamp(20.0, 200.0);
    let aci = if f.capraz { 45.0 } else { 0.0 };
    crate::duzen::yazi_yolu(&f.metin, punto, (en / 2.0, boy / 2.0), aci)
}

/// Şeritteki seçim. `deger` menüdeki sıra (-1: kaldır).
pub fn uygula(ui: &Uygulama, tur: &str, deger: i32) {
    // Sayfa düzeni imlecin bölümüne uygulanır (son bölümde belgenin sayfası).
    if matches!(tur, "kenar" | "yon" | "boyut" | "satir-no" | "sutun") && crate::bolum::etkin_sayfayi_degistir(ui, &|s| sayfaya(s, tur, deger)) {
        ui.set_odak_surum(ui.get_odak_surum() + 1);
        return;
    }
    let degisti = durum(|d| {
        let once = (d.sayfa.clone(), d.ust.filigran.clone());
        let s = &mut d.sayfa;
        sayfaya(s, tur, deger);
        match tur {
            "renk" => s.renk = SAYFA_RENKLERI.get(deger as usize).copied(),
            "filigran" => {
                let capraz = d.ust.filigran.as_ref().is_none_or(|f| f.capraz);
                d.ust.filigran = FILIGRANLAR.get(deger as usize).map(|m| Filigran { metin: tr(m).to_string(), capraz });
            }
            "filigran-yon" => {
                if let Some(f) = d.ust.filigran.as_mut() {
                    f.capraz = deger == 1;
                }
            }
            _ => {}
        }
        let sonra = (d.sayfa.clone(), d.ust.filigran.clone());
        let sayfa_degisti = once.0 != sonra.0;
        let filigran_degisti = once.1 != sonra.1;
        d.sayfa.degisti |= sayfa_degisti;
        d.ust.degisti |= filigran_degisti;
        sayfa_degisti || filigran_degisti
    });
    if degisti {
        goster(ui);
        degisik_yap(ui, true);
    }
    // Menü kapanınca odak yazıya dönsün (Ctrl+Z, yazma).
    ui.set_odak_surum(ui.get_odak_surum() + 1);
}

/// Sayfa düzeni seçimini sayfaya uygular.
fn sayfaya(s: &mut Sayfa, tur: &str, deger: i32) {
    match tur {
        "kenar" => {
            if let Some((_, _, k)) = KENARLAR.get(deger as usize) {
                [s.ust, s.alt, s.sol, s.sag] = *k;
            }
        }
        "yon" => {
            let yatay = deger == 1;
            if yatay != s.yatay() {
                std::mem::swap(&mut s.en, &mut s.boy);
            }
        }
        "boyut" => {
            if let Some((_, _, en, boy)) = BOYUTLAR.get(deger as usize) {
                let yatay = s.yatay();
                (s.en, s.boy) = if yatay { (*boy, *en) } else { (*en, *boy) };
            }
        }
        // Cetvelden sürüklenen kenar (twip); yazı alanı en az 2 cm kalır.
        "kenar-sol" => s.sol = (deger.max(0) as u32).min(s.en.saturating_sub(s.sag + 1134)),
        "kenar-sag" => s.sag = (deger.max(0) as u32).min(s.en.saturating_sub(s.sol + 1134)),
        "satir-no" => s.satir_no = !s.satir_no,
        "sutun" => s.sutun = Sutun::hazir(deger.max(0) as usize, s.alan()),
        _ => {}
    }
}

/// Özel filigran metni (boşsa kaldırılır).
pub fn filigran_koy(ui: &Uygulama, metin: &str) {
    let metin = metin.trim();
    durum(|d| {
        let capraz = d.ust.filigran.as_ref().is_none_or(|f| f.capraz);
        let yeni = (!metin.is_empty()).then(|| Filigran { metin: metin.to_string(), capraz });
        if d.ust.filigran != yeni {
            d.ust.filigran = yeni;
            d.ust.degisti = true;
        }
    });
    goster(ui);
    degisik_yap(ui, true);
}

/// Paragrafın numaralanan satır sayısı: bloklar (tablo, içindekiler…)
/// Word'deki gibi sayılmaz.
pub fn numarali_satir(p: &crate::belge::Paragraf, z: Option<&crate::duzen::Dizim>) -> i32 {
    if p.tur == crate::belge::Tur::Blok {
        return 0;
    }
    z.map_or(0, |z| z.satir_sayisi() as i32)
}

/// Her paragrafın ilk satır numarası (sürekli numaralama).
pub fn ilk_satirlar(paragraflar: &[crate::belge::Paragraf], dizimler: &[Option<crate::duzen::Dizim>]) -> Vec<i32> {
    let mut n = 1;
    paragraflar
        .iter()
        .zip(dizimler)
        .map(|(p, z)| {
            let ilk = n;
            n += numarali_satir(p, z.as_ref());
            ilk
        })
        .collect()
}

/// Satır numaraları açıksa paragrafların ilk numaraları güncellenir.
pub fn numaralari_yenile(ui: &Uygulama) {
    if !ui.get_satir_no() {
        return;
    }
    let (m, ilkler) = durum(|d| (d.model.clone(), ilk_satirlar(&d.paragraflar, &d.dizimler)));
    for (i, ilk) in ilkler.into_iter().enumerate() {
        if let Some(mut r) = m.row_data(i) {
            if r.satir_ilk != ilk {
                r.satir_ilk = ilk;
                m.set_row_data(i, r);
            }
        }
    }
}

// ---------------------------------------------------------------- girinti ve aralık


/// Paragrafın girinti ve aralıkları (twip): belgede yoksa ekrandaki öntanım.
pub fn etkin(p: &Paragraf) -> (i32, i32, u32, u32) {
    let a = p.aralik;
    let once = match p.stil {
        Stil::Baslik1 => 270,
        Stil::Baslik2 | Stil::Baslik3 => 180,
        _ => 0,
    };
    let sonra = if p.stil == Stil::Madde { 30 } else { 120 };
    (a.sol.unwrap_or(0), a.sag.unwrap_or(0), a.once.unwrap_or(once), a.sonra.unwrap_or(sonra))
}

const CM: f32 = 566.929;

fn cm_metni(tw: i32) -> String {
    format!("{:.2} cm", tw as f32 / CM).replace('.', ",")
}

fn pt_metni(tw: u32) -> String {
    let pt = tw as f32 / 20.0;
    if pt.fract().abs() < 0.05 { format!("{pt:.0} pt") } else { format!("{pt:.1} pt").replace('.', ",") }
}

/// İmlecin paragrafındaki değerler şeritte.
pub fn aralik_goster(ui: &Uygulama) {
    let Some((sol, sag, once, sonra, duz)) = durum(|d| {
        let p = d.paragraflar.get(d.imlec.p)?;
        let (a, b, c, e) = etkin(p);
        Some((a, b, c, e, p.duz_mu()))
    }) else {
        return;
    };
    ui.set_ar_sol(cm_metni(sol).into());
    ui.set_ar_sag(cm_metni(sag).into());
    ui.set_ar_once(pt_metni(once).into());
    ui.set_ar_sonra(pt_metni(sonra).into());
    ui.set_ar_etkin(duz);
}

/// Bir adım ileri/geri: değer adımın katına oturur.
fn adimla(deger: f32, adim: f32, yon: i32) -> f32 {
    // Twip'e yuvarlanmış değer (0,5 cm = 283 tw = 0,4992 cm) katına oturur.
    let k = deger / adim;
    let k = if (k - k.round()).abs() < 0.02 { k.round() } else { k };
    if yon > 0 { k.floor() * adim + adim } else { k.ceil() * adim - adim }
}

/// Seçimdeki paragrafların girinti/aralığı: sol/sağ 0,25 cm, önce/sonra 6 pt.
pub fn aralik_degistir(ui: &Uygulama, tur: &str, yon: i32) {
    let (i, c) = crate::yazim::konum();
    let (a, b) = crate::yazim::sirala(i, c);
    if tur == "satir" {
        // Satır aralığı: `yon` tek satırın yüzde katı (115 = 1,15).
        let yeni = Some(crate::belge::Satir::Kat((yon.clamp(25, 1000) as u32 * 240 + 50) / 100));
        for k in a.p..=b.p {
            let Some((_, mut p)) = crate::satir(k as i32) else { continue };
            if p.duz_mu() && p.aralik.satir != yeni {
                p.aralik.satir = yeni;
                crate::koy(k, p);
            }
        }
        return crate::yazim::bitti(ui, false);
    }
    let alan = durum(|d| d.sayfa.metin_eni() * TWIP) as i32;
    let mut degisti = false;
    for k in a.p..=b.p {
        let Some((_, mut p)) = crate::satir(k as i32) else { continue };
        if !p.duz_mu() {
            continue;
        }
        let (sol, sag, once, sonra) = etkin(&p);
        let cm = |tw: i32| (adimla(tw.max(0) as f32 / CM, 0.25, yon).max(0.0) * CM).round() as i32;
        let pt = |tw: u32| (adimla(tw as f32 / 20.0, 6.0, yon).clamp(0.0, 120.0) * 20.0).round() as u32;
        // Yazıya en az 2 cm kalsın.
        let sinir = |tw: i32, oburu: i32| tw.min((alan - oburu.max(0) - 1134).max(0));
        match tur {
            "sol" => p.aralik.sol = Some(sinir(cm(sol), sag)),
            "sag" => p.aralik.sag = Some(sinir(cm(sag), sol)),
            "once" => p.aralik.once = Some(pt(once)),
            "sonra" => p.aralik.sonra = Some(pt(sonra)),
            _ => continue,
        }
        if etkin(&p) != (sol, sag, once, sonra) {
            crate::koy(k, p);
            degisti = true;
        }
    }
    if degisti {
        crate::yazim::bitti(ui, false);
    }
    ui.set_odak_surum(ui.get_odak_surum() + 1);
}

#[cfg(test)]
mod testler {
    #[test]
    fn adimla_katina_oturur() {
        let cm = |tw: i32, yon| (super::adimla(tw as f32 / super::CM, 0.25, yon) * super::CM).round() as i32;
        let mut tw = 0;
        let mut gorulen = vec![];
        for _ in 0..8 {
            tw = cm(tw, 1);
            gorulen.push(tw);
        }
        assert_eq!(gorulen, vec![142, 283, 425, 567, 709, 850, 992, 1134]);
        assert_eq!(cm(1134, -1), 992);
        assert_eq!(cm(300, -1), 283);
        assert_eq!(super::adimla(7.0, 6.0, 1), 12.0);
        assert_eq!(super::adimla(7.0, 6.0, -1), 6.0);
    }
}
