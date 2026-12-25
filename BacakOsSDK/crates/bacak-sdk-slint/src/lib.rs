//! BacakOS theme and widgets for Slint applications.
//!
//! `build.rs` (with this crate in `[build-dependencies]`, feature `derleme`):
//!
//! ```ignore
//! fn main() {
//!     bacak_sdk_slint::derle("ui/app.slint").unwrap();
//! }
//! ```
//!
//! `ui/app.slint`:
//!
//! ```slint,ignore
//! import { BacakTema, BacakPencere, BacakDugme } from "@bacak";
//! export { BacakTema }   // so Rust can reach it
//! export component Uygulama inherits BacakPencere { … }
//! ```
//!
//! `main.rs`:
//!
//! ```ignore
//! slint::include_modules!();
//! let ui = Uygulama::new()?;
//! bacak_sdk_slint::tema_bagla!(ui, BacakTema);   // follows the desktop dark mode
//! ui.run()
//! ```

use std::path::PathBuf;

pub use bacak_sdk;
pub use slint;

/// The directory holding `bacak.slint`.
pub fn ui_dizini() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("ui")
}

/// Compiles `giris` with `import … from "@bacak"` available. For `build.rs`.
#[cfg(feature = "derleme")]
pub fn derle(giris: impl AsRef<std::path::Path>) -> Result<(), slint_build::CompileError> {
    derle_ayarla(giris, slint_build::CompilerConfiguration::new())
}

/// Like [`derle`] with the application's own compiler settings (style,
/// further library paths…).
#[cfg(feature = "derleme")]
pub fn derle_ayarla(
    giris: impl AsRef<std::path::Path>,
    ayar: slint_build::CompilerConfiguration,
) -> Result<(), slint_build::CompileError> {
    let lib = ui_dizini().join("bacak.slint");
    println!("cargo:rerun-if-changed={}", lib.display());
    let ayar = ayar
        .with_library_paths(std::collections::HashMap::from([("bacak".to_string(), lib)]))
        .with_default_translation_context(slint_build::DefaultTranslationContext::None);
    // `lang/<code>/LC_MESSAGES/<package>.po`, written by `araclar/dil.py`.
    let ayar = if std::path::Path::new("lang").is_dir() {
        println!("cargo:rerun-if-changed=lang");
        ayar.with_bundled_translations("lang")
    } else {
        ayar
    };
    slint_build::compile_with_config(giris, ayar)
}

/// Binds the app's exported `BacakTema` global to the desktop-wide dark mode:
/// sets it now and keeps following changes (on a background thread that hops
/// back to the Slint event loop).
///
/// ```ignore
/// bacak_sdk_slint::tema_bagla!(ui, BacakTema);
/// ```
#[macro_export]
macro_rules! tema_bagla {
    ($ui:expr, $tema:ident) => {{
        use $crate::slint::ComponentHandle as _;
        let ui = &$ui;
        ui.global::<$tema>().set_koyu($crate::bacak_sdk::Gorunum::load().koyu);
        let zayif = ui.as_weak();
        $crate::bacak_sdk::gorunum::izle(move |g| {
            let _ = zayif.upgrade_in_event_loop(move |ui| ui.global::<$tema>().set_koyu(g.koyu));
        });
    }};
}

/// Binds the app's exported `BacakDil` global to the shared language setting:
/// fills the picker of `BacakHakkinda` and shows the `.slint` texts in the
/// chosen language. Call it after `bacak_sdk::dil::baslat` and after creating
/// the component. The closure runs after each change, for texts set from Rust.
///
/// ```ignore
/// bacak_sdk_slint::dil_bagla!(ui, BacakDil, |ui| yenile(&ui));
/// ```
#[macro_export]
macro_rules! dil_bagla {
    ($ui:expr, $dil:ident, $degisince:expr) => {{
        use $crate::slint::ComponentHandle as _;
        use $crate::bacak_sdk::dil;
        let ui = &$ui;
        let adlar: Vec<$crate::slint::SharedString> =
            std::iter::once("").chain(dil::DILLER.iter().map(|(_, ad)| *ad)).map(Into::into).collect();
        ui.global::<$dil>().set_adlar($crate::slint::ModelRc::new($crate::slint::VecModel::from(adlar)));
        let goster = |ui: &_| {
            let g = $crate::slint::ComponentHandle::global::<$dil>(ui);
            let secili = dil::secili();
            g.set_secili(dil::DILLER.iter().position(|(k, _)| *k == secili).map_or(0, |i| i as i32 + 1));
            g.set_etkin(dil::etkin_ad().into());
            $crate::dil_sec();
        };
        goster(ui);
        let zayif = ui.as_weak();
        ui.global::<$dil>().on_sec(move |i| {
            dil::sec(if i <= 0 { "" } else { dil::DILLER.get(i as usize - 1).map_or("", |(k, _)| *k) });
            if let Some(ui) = zayif.upgrade() {
                goster(&ui);
                #[allow(clippy::redundant_closure_call)]
                ($degisince)(ui);
            }
        });
    }};
}

/// Shows the `@tr` texts in the active language ([`bacak_sdk::dil`]).
pub fn dil_sec() {
    // Turkish is the source language: Slint's index 0, selected by "".
    let kod = match bacak_sdk::dil::etkin() {
        "tr" => "",
        k => k,
    };
    if let Err(e) = slint::select_bundled_translation(kod) {
        eprintln!("bacak-sdk-slint: {kod} çevirisi seçilemedi: {e}");
    }
}

/// For a dark-mode switch inside the app: changes it for the whole desktop
/// (the app itself follows through [`tema_bagla!`]).
pub fn koyu_mod_ayarla(koyu: bool) {
    // Runs off the UI thread: the IPC call may wait up to its timeout.
    std::thread::spawn(move || {
        if let Err(e) = bacak_sdk::gorunum::ayarla(koyu) {
            eprintln!("bacak-sdk: koyu mod ayarlanamadı: {e}");
        }
    });
}
