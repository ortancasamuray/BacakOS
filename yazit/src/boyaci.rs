//! Biçim boyacısı: imleçteki karakter (ve paragraf) biçimi alınır, sonra
//! seçilen metne uygulanır. Bir kez uygulanınca kapanır.

use bacak_sdk::dil::tr;
use std::cell::RefCell;

use crate::belge::{self, Aralik, Bicim, Hiza, Kenarlik, Liste, Stil};
use crate::yazim::{self, Konum};
use crate::{bildir, koy, satir, Uygulama};

#[derive(Clone)]
struct Alinan {
    bicim: Bicim,
    stil: Stil,
    hiza: Hiza,
    aralik: Aralik,
    kenarlik: Option<Kenarlik>,
    liste: Option<Liste>,
}

thread_local! {
    static ALINAN: RefCell<Option<Alinan>> = const { RefCell::new(None) };
}

fn ayarla(ui: &Uygulama, a: Option<Alinan>) {
    ui.set_boyaci_acik(a.is_some());
    ALINAN.with(|x| *x.borrow_mut() = a);
}

/// Düğme: biçimi alır; açıksa kapatır.
pub fn al(ui: &Uygulama) {
    if ALINAN.with(|x| x.borrow().is_some()) {
        return ayarla(ui, None);
    }
    let (i, c) = yazim::konum();
    let (a, _) = yazim::sirala(i, c);
    let Some((_, p)) = satir(a.p as i32) else { return };
    if !p.duz_mu() {
        return bildir(ui, tr("Biçim yalnız düzenlenebilir metinden alınır."));
    }
    // Seçimin başındaki harf; seçimsizse imleçten önceki.
    let b = if i != c { a.b } else { a.b.saturating_sub(1) };
    let mut bicim = p.bicim_konumda(b.min(p.metin.len())).clone();
    // Değişiklik izi, yorum, köprü ve alan biçim değildir.
    bicim.iz = None;
    bicim.bicim_izi = None;
    bicim.yorum = None;
    bicim.kopru = None;
    bicim.alan = None;
    ayarla(ui, Some(Alinan { bicim, stil: p.stil, hiza: p.hiza, aralik: p.aralik, kenarlik: p.kenarlik, liste: p.liste }));
    bildir(ui, tr("Biçim alındı: uygulanacak metni seçin (Esc vazgeçer)."));
}

pub fn vazgec(ui: &Uygulama) -> bool {
    let acik = ALINAN.with(|x| x.borrow().is_some());
    if acik {
        ayarla(ui, None);
    }
    acik
}

/// Dokunma/sürükleme bitti: boyacı açıksa seçime (seçim yoksa imleçteki
/// kelimeye) uygulanır. Paragrafın tamamı ya da birden çok paragraf
/// seçildiyse paragraf biçimi de geçer.
pub fn birak(ui: &Uygulama) {
    let Some(al) = ALINAN.with(|x| x.borrow().clone()) else { return };
    let (i, c) = yazim::konum();
    let (mut a, mut b) = yazim::sirala(i, c);
    if a == b {
        let Some((_, p)) = satir(a.p as i32) else { return };
        let (bas, son) = belge::kelime_araligi(&p.metin, a.b);
        if bas == son {
            return;
        }
        (a, b) = (Konum { p: a.p, b: bas }, Konum { p: a.p, b: son });
    }
    for k in a.p..=b.p {
        let Some((_, mut p)) = satir(k as i32) else { continue };
        if !p.duz_mu() {
            continue;
        }
        let bas = if k == a.p { a.b } else { 0 };
        let son = if k == b.p { b.b } else { p.metin.len() };
        let tamami = a.p != b.p || (bas == 0 && son == p.metin.len());
        let kaynak = al.bicim.clone();
        crate::izleme::bicim_degistir(&mut p, bas..son, &|bc| {
            let (iz, yorum, kopru, alan, bicim_izi) = (bc.iz.take(), bc.yorum.take(), bc.kopru.take(), bc.alan.take(), bc.bicim_izi.take());
            *bc = Bicim { iz, yorum, kopru, alan, bicim_izi, ..kaynak.clone() };
        });
        if tamami {
            crate::izleme::paragraf_degisecek(&mut p);
            p.stil = al.stil;
            p.hiza = al.hiza;
            p.aralik = al.aralik;
            p.kenarlik = al.kenarlik;
            p.liste = al.liste;
            crate::izleme::paragraf_degisti(&mut p);
        }
        koy(k, p);
    }
    ayarla(ui, None);
    yazim::bitti(ui, false);
}
