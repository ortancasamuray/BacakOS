// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Anadolu Panteri <bilgi@anadolupanteri.org.tr>

fn main() {
    let config = slint_build::CompilerConfiguration::new()
        .with_style("fluent-dark".into())
        .with_default_translation_context(slint_build::DefaultTranslationContext::None);
    // `lang/<code>/LC_MESSAGES/kur.po`, written by `BacakOsSDK/araclar/dil.py`.
    let config = if std::path::Path::new("lang").is_dir() {
        println!("cargo:rerun-if-changed=lang");
        config.with_bundled_translations("lang")
    } else {
        config
    };
    slint_build::compile_with_config("ui/main.slint", config).expect("Slint UI compilation failed");
}
