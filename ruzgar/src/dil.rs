//! The interface language: texts that follow it while the browser is open,
//! and the language grid of the "Hakkında" card.

use std::cell::RefCell;

use bacak_dil::{tr, DILLER};
use gtk::prelude::*;

type Yazi = Box<dyn Fn()>;

thread_local! {
    static YAZILAR: RefCell<Vec<Yazi>> = const { RefCell::new(Vec::new()) };
}

/// Marks a source text for `araclar/dil.py`; translated where it is shown.
pub const fn ceviri(s: &'static str) -> &'static str {
    s
}

/// Runs `f` now and again after every language change.
fn yaz(f: impl Fn() + 'static) {
    f();
    YAZILAR.with_borrow_mut(|y| y.push(Box::new(f)));
}

pub fn ipucu(w: &impl IsA<gtk::Widget>, metin: &'static str) {
    let w = w.upcast_ref::<gtk::Widget>().downgrade();
    yaz(move || {
        if let Some(w) = w.upgrade() {
            w.set_tooltip_text(Some(tr(metin)));
        }
    });
}

pub fn dugme(metin: &'static str) -> gtk::Button {
    let d = gtk::Button::new();
    let w = d.downgrade();
    yaz(move || {
        if let Some(d) = w.upgrade() {
            d.set_label(tr(metin));
        }
    });
    d
}

/// Sets a label's text from `f` now and after every language change.
pub fn etiket(l: &gtk::Label, f: impl Fn() -> String + 'static) {
    let l = l.downgrade();
    yaz(move || {
        if let Some(l) = l.upgrade() {
            l.set_label(&f());
        }
    });
}

pub fn yer_tutucu(e: &gtk::Entry, metin: &'static str) {
    let e = e.downgrade();
    yaz(move || {
        if let Some(e) = e.upgrade() {
            e.set_placeholder_text(Some(tr(metin)));
        }
    });
}

/// Right-to-left layout for Arabic.
pub fn yon() {
    let y = if bacak_dil::sagdan_sola() { gtk::TextDirection::Rtl } else { gtk::TextDirection::Ltr };
    gtk::Widget::set_default_direction(y);
}

/// Runs `f` after every language change (not now).
pub fn secilince(f: impl Fn() + 'static) {
    YAZILAR.with_borrow_mut(|y| y.push(Box::new(f)));
}

/// The buttons of every language.
pub fn izgara() -> gtk::Grid {
    let g = gtk::Grid::builder().row_spacing(8).column_spacing(8).column_homogeneous(true).build();
    for (i, (kod, ad)) in std::iter::once(("", "")).chain(DILLER.iter().copied()).enumerate() {
        let d = if kod.is_empty() { dugme(ceviri("Sistem dili")) } else { gtk::Button::with_label(ad) };
        let w = d.downgrade();
        yaz(move || {
            if let Some(d) = w.upgrade() {
                if bacak_dil::secili() == kod {
                    d.add_css_class("secili");
                } else {
                    d.remove_css_class("secili");
                }
            }
        });
        d.connect_clicked(move |_| {
            bacak_dil::sec(kod);
            yon();
            YAZILAR.with_borrow(|y| y.iter().for_each(|f| f()));
        });
        g.attach(&d, (i % 4) as i32, (i / 4) as i32, 1, 1);
    }
    g
}
