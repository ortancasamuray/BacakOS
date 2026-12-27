//! UI string table for the greeter and the daemon's user-facing messages.
//!
//! Dependency-light by design (no i18n crate): one [`Ui`] struct of
//! `&'static str` fields, with a `static` instance for Turkish and English,
//! checked at compile time. The other languages are the Turkish table put
//! through the shared catalogs (`lang/`, written by `BacakOsSDK/araclar/dil.py`).
//!
//! ```
//! # use bacak_common::config::Language;
//! let t = Language::Tr.ui();
//! assert_eq!(t.log_in, "Giriş yap");
//! ```

use std::sync::OnceLock;

use crate::config::Language;
use crate::diller::KATALOGLAR;

/// Every user-facing string, resolved for one language.
pub struct Ui {
    // Login form.
    pub subtitle: &'static str,
    pub user: &'static str,
    pub password: &'static str,
    pub session: &'static str,
    pub log_in: &'static str,
    pub username_hint: &'static str,
    pub password_hint: &'static str,
    // Prompt phase.
    pub submit: &'static str,
    pub cancel: &'static str,
    // Power actions.
    pub shutdown: &'static str,
    pub restart: &'static str,
    pub suspend: &'static str,
    pub hibernate: &'static str,
    // Transient status.
    pub connecting: &'static str,
    pub starting_session: &'static str,
    pub authenticating: &'static str,
    // On-screen keyboard.
    pub osk_active: &'static str,
    pub osk_space: &'static str,
    pub osk_back: &'static str,
    pub osk_shift: &'static str,
    pub osk_enter: &'static str,
    // Messages (greeter-local validation + daemon auth results).
    pub choose_user: &'static str,
    pub auth_failed: &'static str,
    pub password_expired: &'static str,
    pub password_change_failed: &'static str,
    pub account_unavailable: &'static str,
    // Öğrenci Modu ve parolasız öğretmen girişi.
    pub student_mode: &'static str,
    pub pin_login: &'static str,
    pub qr_login: &'static str,
    pub or_password: &'static str,
    pub teacher: &'static str,
    pub student: &'static str,
    pub back: &'static str,
    pub password_login: &'static str,
    pub qr_not_enrolled: &'static str,
    pub pin_title: &'static str,
    pub qr_title: &'static str,
    pub qr_renew: &'static str,
}

impl Language {
    /// Selects the catalog of this language for `bacak_dil::tr`/`trf`: call it
    /// once the configuration is read. A process shows one language.
    pub fn load(self) {
        bacak_dil::kullan(KATALOGLAR, self.code());
    }

    /// The string table for this language.
    pub fn ui(self) -> &'static Ui {
        match self {
            Language::Tr => &TR,
            Language::En => &EN,
            Language::Other(_) => {
                static OTHER: OnceLock<Ui> = OnceLock::new();
                OTHER.get_or_init(|| {
                    self.load();
                    TR.translated()
                })
            }
        }
    }
}

impl Ui {
    fn translated(&self) -> Ui {
        Ui {
            subtitle: bacak_dil::tr(self.subtitle),
            user: bacak_dil::tr(self.user),
            password: bacak_dil::tr(self.password),
            session: bacak_dil::tr(self.session),
            log_in: bacak_dil::tr(self.log_in),
            username_hint: bacak_dil::tr(self.username_hint),
            password_hint: bacak_dil::tr(self.password_hint),
            submit: bacak_dil::tr(self.submit),
            cancel: bacak_dil::tr(self.cancel),
            shutdown: bacak_dil::tr(self.shutdown),
            restart: bacak_dil::tr(self.restart),
            suspend: bacak_dil::tr(self.suspend),
            hibernate: bacak_dil::tr(self.hibernate),
            connecting: bacak_dil::tr(self.connecting),
            starting_session: bacak_dil::tr(self.starting_session),
            authenticating: bacak_dil::tr(self.authenticating),
            osk_active: bacak_dil::tr(self.osk_active),
            osk_space: bacak_dil::tr(self.osk_space),
            osk_back: bacak_dil::tr(self.osk_back),
            osk_shift: bacak_dil::tr(self.osk_shift),
            osk_enter: bacak_dil::tr(self.osk_enter),
            choose_user: bacak_dil::tr(self.choose_user),
            auth_failed: bacak_dil::tr(self.auth_failed),
            password_expired: bacak_dil::tr(self.password_expired),
            password_change_failed: bacak_dil::tr(self.password_change_failed),
            account_unavailable: bacak_dil::tr(self.account_unavailable),
            student_mode: bacak_dil::tr(self.student_mode),
            pin_login: bacak_dil::tr(self.pin_login),
            qr_login: bacak_dil::tr(self.qr_login),
            or_password: bacak_dil::tr(self.or_password),
            teacher: bacak_dil::tr(self.teacher),
            student: bacak_dil::tr(self.student),
            back: bacak_dil::tr(self.back),
            password_login: bacak_dil::tr(self.password_login),
            qr_not_enrolled: bacak_dil::tr(self.qr_not_enrolled),
            pin_title: bacak_dil::tr(self.pin_title),
            qr_title: bacak_dil::tr(self.qr_title),
            qr_renew: bacak_dil::tr(self.qr_renew),
        }
    }
}

// dil: tablo-blok
static TR: Ui = Ui {
    subtitle: "Oturum Yöneticisi",
    user: "Kullanıcı",
    password: "Parola",
    session: "Oturum",
    log_in: "Giriş yap",
    username_hint: "kullanıcı adı",
    password_hint: "Parola",
    submit: "Gönder",
    cancel: "İptal",
    shutdown: "Kapat",
    restart: "Yeniden başlat",
    suspend: "Uyku",
    hibernate: "Hazırda beklet",
    connecting: "Görüntü yöneticisine bağlanılıyor…",
    starting_session: "Oturum başlatılıyor…",
    authenticating: "Kimlik doğrulanıyor…",
    osk_active: "Ekran klavyesi açık",
    osk_space: "Boşluk",
    osk_back: "Sil",
    osk_shift: "Shift",
    osk_enter: "Enter",
    choose_user: "Bir kullanıcı seçin.",
    auth_failed: "Kimlik doğrulama başarısız.",
    password_expired: "Parolanızın süresi dolmuş.",
    password_change_failed: "Parola değiştirilemedi; yeniden giriş yapıp tekrar deneyin.",
    account_unavailable: "Bu hesap şu anda kullanılamıyor.",
    student_mode: "Öğrenci Modu",
    pin_login: "PIN ile Giriş",
    qr_login: "QR ile Giriş",
    or_password: "ya da parolayla:",
    teacher: "Öğretmen",
    student: "Öğrenci",
    back: "‹ Geri",
    password_login: "Parolayla giriş (PIN belirlemek için)",
    qr_not_enrolled: "Bu hesap Bacak Onay'a kayıtlı değil. PIN ile girin ya da oturumda Denetim Merkezi → Bacak Onay ile telefonu kaydedin.",
    pin_title: "Giriş PIN'inizi girin",
    qr_title: "Telefondaki Bacak Onay'da \"QR ile giriş\" ile okutun ya da kodu girin",
    qr_renew: "QR'ın süresi doldu — yenilemek için dokunun",
};
// dil: son

static EN: Ui = Ui {
    subtitle: "Display Manager",
    user: "User",
    password: "Password",
    session: "Session",
    log_in: "Log in",
    username_hint: "username",
    password_hint: "Password",
    submit: "Submit",
    cancel: "Cancel",
    shutdown: "Shut down",
    restart: "Restart",
    suspend: "Suspend",
    hibernate: "Hibernate",
    connecting: "Connecting to display manager…",
    starting_session: "Starting session…",
    authenticating: "Authenticating…",
    osk_active: "On-screen keyboard active",
    osk_space: "Space",
    osk_back: "Back",
    osk_shift: "Shift",
    osk_enter: "Enter",
    choose_user: "Choose a user.",
    auth_failed: "Authentication failed.",
    password_expired: "Your password has expired.",
    password_change_failed: "The password could not be changed; log in again and retry.",
    account_unavailable: "This account is currently unavailable.",
    student_mode: "Student mode",
    pin_login: "Log in with PIN",
    qr_login: "Log in with QR",
    or_password: "or with a password:",
    teacher: "Teacher",
    student: "Student",
    back: "‹ Back",
    password_login: "Log in with a password (to set a PIN)",
    qr_not_enrolled: "This account is not enrolled in Bacak Onay. Use the PIN, or enroll the phone in Control Center → Bacak Onay.",
    pin_title: "Enter your login PIN",
    qr_title: "Scan with \"QR login\" in the Bacak Onay app, or type the code",
    qr_renew: "The QR has expired — tap to renew it",
};
