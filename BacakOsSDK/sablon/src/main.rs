//! __BASLIK__ — BacakOsSDK ile oluşturuldu.

slint::include_modules!();

fn main() -> Result<(), slint::PlatformError> {
    let ui = Uygulama::new()?;
    // Dock ve uygulama menüsü pencereyi bu kimlikle .desktop dosyasına eşler.
    // İlk bileşen oluşturulduktan sonra çağrılmalı: platform bağlamı yokken
    // sessizce hata döner ve pencere app_id'siz açılır.
    let _ = slint::set_xdg_app_id("__AD__");
    bacak_sdk_slint::tema_bagla!(ui, BacakTema);

    ui.on_selam(|| {
        let _ = bacak_sdk::bildir("__BASLIK__", "Merhaba!");
    });

    ui.run()
}
