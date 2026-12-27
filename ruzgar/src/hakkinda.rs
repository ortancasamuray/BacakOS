//! The "Hakkında" card shown over the page: version, licence and links.
//! The links open as tabs of this browser.

use bacak_dil::{tr, trf};
use gtk::prelude::*;

use crate::dil::{self, ceviri};

const BAGLANTILAR: [&str; 2] = ["github.com/ortancasamuray/BacakOS", "www.anadolupanteri.org.tr"];

/// `"0.1.0-7"`: the crate version and the Debian revision.
fn surum() -> String {
    let revizyon = include_str!("../Cargo.toml").lines().find_map(|s| {
        let (ad, deger) = s.split_once('=')?;
        (ad.trim() == "revision").then(|| deger.trim().trim_matches('"'))
    });
    format!("{}-{}", env!("CARGO_PKG_VERSION"), revizyon.unwrap_or("0"))
}

fn yazi(metin: &str, sinif: &str) -> gtk::Label {
    let l = gtk::Label::builder().label(metin).xalign(0.0).wrap(true).max_width_chars(38).build();
    l.add_css_class(sinif);
    l
}

/// The card, hidden; `ac` opens a link in a new tab.
pub fn kart(ac: impl Fn(&str) + 'static) -> gtk::Box {
    let kart = gtk::Box::new(gtk::Orientation::Vertical, 18);
    kart.add_css_class("hakkinda");
    kart.set_halign(gtk::Align::Center);
    kart.set_valign(gtk::Align::Center);
    kart.set_visible(false);

    let ust = gtk::Box::new(gtk::Orientation::Horizontal, 20);
    let simge = gtk::Image::from_icon_name(crate::UYGULAMA_KIMLIGI);
    simge.set_pixel_size(80);
    simge.set_valign(gtk::Align::Start);
    ust.append(&simge);
    let metinler = gtk::Box::new(gtk::Orientation::Vertical, 6);
    metinler.append(&yazi("Rüzgar", "hakkinda-ad"));
    let cevrilen = |sinif: &str, f: fn() -> String| {
        let l = yazi("", sinif);
        dil::etiket(&l, f);
        metinler.append(&l);
    };
    cevrilen("hakkinda-surum", || trf("Sürüm {}", &[&surum()]));
    cevrilen("hakkinda-metin", || tr("Dokunmatik tahtalar için, sayfanın üzerine yazılıp çizilebilen web tarayıcısı.").into());
    cevrilen("hakkinda-soluk", || tr("Özgür yazılımdır: GNU GPL 3.0 ya da sonraki sürümleri.").into());
    let ac = std::rc::Rc::new(ac);
    for b in BAGLANTILAR {
        let d = gtk::Button::builder().child(&yazi(b, "hakkinda-metin")).build();
        d.add_css_class("hakkinda-baglanti");
        let (ac, k) = (ac.clone(), kart.downgrade());
        d.connect_clicked(move |_| {
            if let Some(k) = k.upgrade() {
                k.set_visible(false);
            }
            ac(&format!("https://{b}"));
        });
        metinler.append(&d);
    }
    ust.append(&metinler);
    kart.append(&ust);

    let alt = gtk::Box::new(gtk::Orientation::Horizontal, 12);
    alt.set_halign(gtk::Align::Center);
    let dil_yazisi = gtk::Label::new(None);
    dil::etiket(&dil_yazisi, || format!("Dil / Language: {}", bacak_dil::etkin_ad()));
    let dil_d = gtk::Button::builder().child(&dil_yazisi).build();
    dil_d.add_css_class("dil");
    // The language grid takes the texts' place while it is open.
    let goster = {
        let (u, d) = (ust.downgrade(), dil_d.downgrade());
        move |g: &gtk::Grid, acik: bool| {
            g.set_visible(acik);
            if let (Some(u), Some(d)) = (u.upgrade(), d.upgrade()) {
                u.set_visible(!acik);
                d.set_visible(!acik);
            }
        }
    };
    let izgara = dil::izgara();
    izgara.set_visible(false);
    dil::secilince({
        let (g, goster) = (izgara.downgrade(), goster.clone());
        move || {
            if let Some(g) = g.upgrade() {
                goster(&g, false);
            }
        }
    });
    kart.append(&izgara);
    dil_d.connect_clicked({
        let (g, goster) = (izgara.downgrade(), goster.clone());
        move |_| {
            if let Some(g) = g.upgrade() {
                goster(&g, true);
            }
        }
    });

    let kapat = dil::dugme(ceviri("Kapat"));
    kapat.set_width_request(180);
    let (k, g) = (kart.downgrade(), izgara.downgrade());
    kapat.connect_clicked(move |_| {
        match g.upgrade() {
            Some(g) if g.is_visible() => goster(&g, false),
            _ => {
                if let Some(k) = k.upgrade() {
                    k.set_visible(false);
                }
            }
        }
    });
    alt.append(&dil_d);
    alt.append(&kapat);
    kart.append(&alt);
    kart
}

#[cfg(test)]
mod tests {
    #[test]
    fn surum_revizyonu_icerir() {
        let s = super::surum();
        assert!(s.starts_with(env!("CARGO_PKG_VERSION")) && !s.ends_with("-0"), "{s}");
    }
}
