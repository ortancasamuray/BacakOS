//! Clipboard on a touch board, where there's no keyboard for Ctrl+C and no
//! right button for WebKit's own menu. A long press on the page asks the page
//! what is under the finger — a link, selected text, a text field — selects
//! the word there if nothing else, and offers big buttons for it: copy the
//! link, copy the text, paste. What's copied goes to the system clipboard, so
//! it pastes into Tahta, Belge or a terminal.

use bacak_dil::tr;
use gtk::prelude::*;
use gtk::{gdk, glib};
use webkit::prelude::*;

/// What the finger is on (filled from the page by [`dokunus_betigi`]).
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Hedef {
    /// `href` of the link under the finger, absolute.
    pub baglanti: String,
    /// Selected text (an existing selection, or the word the press selected).
    pub metin: String,
    /// A text field or editable area: paste goes there.
    pub duzenlenebilir: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Eylem {
    BaglantiyiKopyala,
    YeniSekmedeAc,
    Kopyala,
    Yapistir,
    TumunuSec,
}

impl Eylem {
    pub fn etiket(self) -> &'static str {
        match self {
            Eylem::BaglantiyiKopyala => tr("Bağlantıyı kopyala"),
            Eylem::YeniSekmedeAc => tr("Yeni sekmede aç"),
            Eylem::Kopyala => tr("Kopyala"),
            Eylem::Yapistir => tr("Yapıştır"),
            Eylem::TumunuSec => tr("Tümünü seç"),
        }
    }
}

/// The buttons for `h`, in order. Empty when there's nothing to offer.
pub fn eylemler(h: &Hedef) -> Vec<Eylem> {
    let mut v = Vec::new();
    if !h.baglanti.is_empty() {
        v.extend([Eylem::BaglantiyiKopyala, Eylem::YeniSekmedeAc]);
    }
    if !h.metin.is_empty() {
        v.push(Eylem::Kopyala);
    }
    if h.duzenlenebilir {
        v.extend([Eylem::Yapistir, Eylem::TumunuSec]);
    }
    v
}

/// Script run at the press point (CSS px): returns `{link, text, editable}`.
/// With no link, field or selection there it selects the word under the
/// finger, the way a phone does, so "Kopyala" has something to copy.
pub fn dokunus_betigi(x: f64, y: f64) -> String {
    format!(
        r#"(function (x, y) {{
  var el = document.elementFromPoint(x, y);
  var a = el && el.closest ? el.closest('a[href]') : null;
  var ed = !!(el && (el.isContentEditable || /^(INPUT|TEXTAREA)$/.test(el.tagName)));
  var sel = window.getSelection();
  var t = '';
  if (ed) {{
    // The press was taken from the page, so the field never got focus:
    // focus it so "Yapıştır" lands there; copy the field's own selection.
    el.focus();
    t = el.selectionStart != null ? el.value.substring(el.selectionStart, el.selectionEnd)
                                  : (sel ? sel.toString() : '');
  }} else {{
    t = sel ? sel.toString() : '';
  }}
  if (!t && !a && !ed && document.caretRangeFromPoint) {{
    var r = document.caretRangeFromPoint(x, y);
    if (r && sel) {{
      sel.removeAllRanges(); sel.addRange(r);
      sel.modify('move', 'backward', 'word');
      sel.modify('extend', 'forward', 'word');
      t = sel.toString();
    }}
  }}
  return {{ link: a ? a.href : '', text: t.trim(), editable: ed }};
}})({x:.1}, {y:.1})"#
    )
}

fn hedef_oku(v: &jsc::Value) -> Hedef {
    let al = |ad: &str| v.object_get_property(ad);
    let yazi = |ad: &str| al(ad).filter(|d| d.is_string()).map(|d| d.to_str().to_string()).unwrap_or_default();
    Hedef {
        baglanti: yazi("link"),
        metin: yazi("text"),
        duzenlenebilir: al("editable").is_some_and(|d| d.to_boolean()),
    }
}

/// Puts `metin` on the system clipboard.
pub fn kopyala(w: &impl IsA<gtk::Widget>, metin: &str) {
    w.as_ref().clipboard().set_text(metin);
}

/// Long press at widget point (`x`, `y`) of `web`: asks the page what's
/// there and pops the menu. `yeni_sekme` opens a link in a new tab, `bildir`
/// shows a short note ("Panoya kopyalandı").
pub fn uzun_bas(
    web: &webkit::WebView,
    x: f64,
    y: f64,
    yeni_sekme: impl Fn(&str) + 'static,
    bildir: impl Fn(&str) + 'static,
) {
    let z = web.zoom_level().max(0.1);
    let w = web.clone();
    web.evaluate_javascript(&dokunus_betigi(x / z, y / z), None, None, None::<&gtk::gio::Cancellable>, move |s| {
        let hedef = match s {
            Ok(v) => hedef_oku(&v),
            Err(e) => {
                eprintln!("ruzgar: dokunulan yer okunamadı: {e}");
                return;
            }
        };
        menu_goster(&w, x, y, &hedef, yeni_sekme, bildir);
    });
}

fn menu_goster(
    web: &webkit::WebView,
    x: f64,
    y: f64,
    h: &Hedef,
    yeni_sekme: impl Fn(&str) + 'static,
    bildir: impl Fn(&str) + 'static,
) {
    let liste = eylemler(h);
    if liste.is_empty() {
        return;
    }
    let kutu = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    kutu.add_css_class("pano-menu");
    let menu = gtk::Popover::new();
    menu.set_child(Some(&kutu));
    menu.set_parent(web);
    menu.set_pointing_to(Some(&gdk::Rectangle::new(x as i32, y as i32, 1, 1)));
    menu.set_position(gtk::PositionType::Top);
    menu.connect_closed(|m| {
        // Unparent after the close animation's signal returns.
        let m = m.clone();
        glib::idle_add_local_once(move || m.unparent());
    });

    let yeni_sekme = std::rc::Rc::new(yeni_sekme);
    let bildir = std::rc::Rc::new(bildir);
    for e in liste {
        let d = gtk::Button::with_label(e.etiket());
        let (w, m, h, ys, b) = (web.clone(), menu.clone(), h.clone(), yeni_sekme.clone(), bildir.clone());
        d.connect_clicked(move |_| {
            match e {
                Eylem::BaglantiyiKopyala => {
                    kopyala(&w, &h.baglanti);
                    b(tr("Bağlantı panoya kopyalandı"));
                }
                Eylem::YeniSekmedeAc => ys(&h.baglanti),
                Eylem::Kopyala => {
                    kopyala(&w, &h.metin);
                    b(tr("Panoya kopyalandı"));
                }
                // The popover held the keyboard; the page must have it back
                // for an editing command to reach the focused field.
                Eylem::Yapistir => {
                    w.grab_focus();
                    w.execute_editing_command(webkit::EDITING_COMMAND_PASTE);
                }
                Eylem::TumunuSec => {
                    w.grab_focus();
                    w.execute_editing_command(webkit::EDITING_COMMAND_SELECT_ALL);
                }
            }
            m.popdown();
        });
        kutu.append(&d);
    }
    menu.popup();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn buttons_follow_what_is_under_the_finger() {
        let bag = Hedef { baglanti: "https://eba.gov.tr".into(), ..Default::default() };
        assert_eq!(eylemler(&bag), [Eylem::BaglantiyiKopyala, Eylem::YeniSekmedeAc]);
        let yazi = Hedef { metin: "Ankara".into(), ..Default::default() };
        assert_eq!(eylemler(&yazi), [Eylem::Kopyala]);
        let kutu = Hedef { duzenlenebilir: true, ..Default::default() };
        assert_eq!(eylemler(&kutu), [Eylem::Yapistir, Eylem::TumunuSec]);
        let secili_kutu = Hedef { metin: "ab".into(), duzenlenebilir: true, ..Default::default() };
        assert_eq!(eylemler(&secili_kutu), [Eylem::Kopyala, Eylem::Yapistir, Eylem::TumunuSec]);
        assert!(eylemler(&Hedef::default()).is_empty());
    }

    #[test]
    fn script_gets_dot_decimal_coordinates() {
        let s = dokunus_betigi(500.0, 357.75);
        assert!(s.ends_with("})(500.0, 357.8)"), "{}", &s[s.len() - 30..]);
    }
}
