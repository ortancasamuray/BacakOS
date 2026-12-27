//! Downloads: what WebKit can't show (a zip, a .deb, anything sent as
//! `Content-Disposition: attachment`) is saved to the Downloads folder
//! instead of being silently dropped — WebKitGTK's default for a response
//! it can't display. Each download gets a row over the bottom of the page:
//! progress while it runs, then "Aç" / "Klasörü aç".

use bacak_dil::{tr, trf};
use std::path::{Path, PathBuf};
use std::rc::Rc;

use gtk::prelude::*;
use gtk::{gio, glib};

/// True when a `Content-Disposition` header asks for a download.
pub fn ek_mi(baslik: &str) -> bool {
    baslik.split(';').next().is_some_and(|t| t.trim().eq_ignore_ascii_case("attachment"))
}

/// A safe file name from what the server suggested: the last path part,
/// no control characters, never empty or a dot name.
pub fn dosya_adi(onerilen: &str) -> String {
    let ad: String = onerilen
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or("")
        .chars()
        .filter(|c| !c.is_control())
        .collect();
    let ad = ad.trim().trim_start_matches('.').to_string();
    if ad.is_empty() { "indirilen-dosya".to_string() } else { ad }
}

/// `dizin/ad`, or `ad (1).uzanti`, `ad (2).uzanti`… if taken — never
/// overwrites an earlier download.
pub fn hedef_yolu(dizin: &Path, ad: &str, var_mi: impl Fn(&Path) -> bool) -> PathBuf {
    let ilk = dizin.join(ad);
    if !var_mi(&ilk) {
        return ilk;
    }
    // "arsiv.tar.gz" → "arsiv (1).tar.gz": the suffix goes before the first dot.
    let (kok, uzanti) = match ad.find('.') {
        Some(i) if i > 0 => (&ad[..i], &ad[i..]),
        _ => (ad, ""),
    };
    (1..)
        .map(|n| dizin.join(format!("{kok} ({n}){uzanti}")))
        .find(|p| !var_mi(p))
        .expect("unbounded")
}

/// XDG Downloads folder (İndirilenler), else the home folder.
fn indirilenler() -> PathBuf {
    glib::user_special_dir(glib::UserDirectory::Downloads).unwrap_or_else(glib::home_dir)
}

fn boyut(bayt: u64) -> String {
    let mb = bayt as f64 / 1_048_576.0;
    if mb >= 1.0 { format!("{mb:.1} MB").replace('.', ",") } else { format!("{} KB", bayt.div_ceil(1024)) }
}

fn ac(yol: &Path) {
    let uri = gio::File::for_path(yol).uri();
    if let Err(e) = gio::AppInfo::launch_default_for_uri(&uri, None::<&gio::AppLaunchContext>) {
        eprintln!("ruzgar: {uri} açılamadı: {e}");
    }
}

pub struct Indirmeler {
    kutu: gtk::Box,
}

impl Indirmeler {
    pub fn new() -> Rc<Self> {
        let kutu = gtk::Box::new(gtk::Orientation::Vertical, 6);
        kutu.add_css_class("indirmeler");
        kutu.set_halign(gtk::Align::Center);
        kutu.set_valign(gtk::Align::End);
        kutu.set_margin_bottom(14);
        kutu.set_visible(false);
        Rc::new(Indirmeler { kutu })
    }

    /// The overlay holding the rows.
    pub fn kutu(&self) -> &gtk::Box {
        &self.kutu
    }

    /// Shows a row for `indirme` and saves it to the Downloads folder.
    pub fn izle(self: &Rc<Self>, indirme: &webkit::Download) {
        let ad = gtk::Label::builder().label(tr("Hazırlanıyor…")).ellipsize(gtk::pango::EllipsizeMode::Middle).max_width_chars(36).xalign(0.0).build();
        ad.add_css_class("indirme-adi");
        let durum = gtk::Label::builder().label("").xalign(0.0).build();
        durum.add_css_class("indirme-durumu");
        let cubuk = gtk::ProgressBar::new();
        cubuk.set_hexpand(true);
        let metin = gtk::Box::new(gtk::Orientation::Vertical, 4);
        metin.set_hexpand(true);
        metin.append(&ad);
        metin.append(&durum);
        metin.append(&cubuk);
        let ac_d = gtk::Button::with_label(tr("Aç"));
        let klasor_d = gtk::Button::with_label(tr("Klasörü aç"));
        ac_d.set_visible(false);
        klasor_d.set_visible(false);
        let kapat = gtk::Button::from_icon_name("window-close-symbolic");
        kapat.set_tooltip_text(Some(tr("Vazgeç")));
        let satir = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        satir.add_css_class("indirme");
        satir.set_size_request(560, -1);
        for w in [metin.upcast_ref::<gtk::Widget>(), ac_d.upcast_ref(), klasor_d.upcast_ref(), kapat.upcast_ref()] {
            satir.append(w);
        }
        self.kutu.append(&satir);
        self.kutu.set_visible(true);

        indirme.set_allow_overwrite(false);
        let a = ad.clone();
        indirme.connect_decide_destination(move |d, onerilen| {
            let dizin = indirilenler();
            let _ = std::fs::create_dir_all(&dizin);
            let yol = hedef_yolu(&dizin, &dosya_adi(onerilen), |p| p.exists());
            a.set_label(&yol.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default());
            d.set_destination(&yol.to_string_lossy());
            true
        });
        let (c, du) = (cubuk.clone(), durum.clone());
        indirme.connect_received_data(move |d, _| {
            let p = d.estimated_progress();
            c.set_fraction(p);
            let alinan = boyut(d.received_data_length());
            du.set_label(&if p > 0.0 { format!("{} · {alinan}", trf("%{}", &[&((p * 100.0).round() as i32)])) } else { alinan });
        });
        let hata = Rc::new(std::cell::Cell::new(false));
        let (du, h) = (durum.clone(), hata.clone());
        indirme.connect_failed(move |_, e| {
            h.set(true);
            let iptal = e.matches(webkit::DownloadError::CancelledByUser);
            du.set_label(&if iptal { tr("İptal edildi").to_string() } else { trf("İndirilemedi: {}", &[&e.message()]) });
        });
        let (du, c, ac2, kl2, ka, h) = (durum.clone(), cubuk.clone(), ac_d.clone(), klasor_d.clone(), kapat.clone(), hata.clone());
        indirme.connect_finished(move |d| {
            c.set_visible(false);
            ka.set_tooltip_text(Some(tr("Kapat")));
            if h.get() {
                return;
            }
            let boy = boyut(d.received_data_length());
            du.set_label(&trf("İndirildi · {}", &[&boy]));
            ac2.set_visible(true);
            kl2.set_visible(true);
        });

        let d = indirme.clone();
        ac_d.connect_clicked(move |_| {
            if let Some(y) = d.destination() {
                ac(Path::new(y.as_str()));
            }
        });
        let d = indirme.clone();
        klasor_d.connect_clicked(move |_| {
            if let Some(y) = d.destination() {
                if let Some(dizin) = Path::new(y.as_str()).parent() {
                    ac(dizin);
                }
            }
        });
        // Running: cancel (the row stays to say so). Done: close the row.
        let (d, w, s, c) = (indirme.clone(), Rc::downgrade(self), satir.clone(), cubuk.clone());
        kapat.connect_clicked(move |_| {
            if c.is_visible() {
                d.cancel();
                return;
            }
            if let Some(t) = w.upgrade() {
                t.kutu.remove(&s);
                t.kutu.set_visible(t.kutu.first_child().is_some());
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn content_disposition_attachment() {
        assert!(ek_mi("attachment; filename=\"a.zip\""));
        assert!(ek_mi("Attachment"));
        assert!(!ek_mi("inline; filename=\"a.pdf\""));
        assert!(!ek_mi(""));
    }

    #[test]
    fn suggested_names_are_made_safe() {
        assert_eq!(dosya_adi("rapor.pdf"), "rapor.pdf");
        assert_eq!(dosya_adi("../../etc/passwd"), "passwd");
        assert_eq!(dosya_adi("C:\\dosyalar\\ödev.docx"), "ödev.docx");
        assert_eq!(dosya_adi(".bashrc"), "bashrc");
        assert_eq!(dosya_adi(""), "indirilen-dosya");
        assert_eq!(dosya_adi("a\nb.txt"), "ab.txt");
    }

    #[test]
    fn taken_names_get_a_number() {
        let d = Path::new("/ev/İndirilenler");
        let var: Vec<PathBuf> = ["arsiv.tar.gz", "arsiv (1).tar.gz", "README"].iter().map(|a| d.join(a)).collect();
        let var_mi = |p: &Path| var.iter().any(|v| v == p);
        assert_eq!(hedef_yolu(d, "yeni.zip", var_mi), d.join("yeni.zip"));
        assert_eq!(hedef_yolu(d, "arsiv.tar.gz", var_mi), d.join("arsiv (2).tar.gz"));
        assert_eq!(hedef_yolu(d, "README", var_mi), d.join("README (1)"));
    }
}
