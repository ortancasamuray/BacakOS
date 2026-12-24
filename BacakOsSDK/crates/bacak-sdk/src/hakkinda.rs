//! What an application's "Hakkında" page needs: its packaged version and a
//! way to open the project's links.

/// The Debian version of the calling crate (`"0.1.0-56"`): the crate's
/// version plus the `revision` in its `[package.metadata.deb]`.
///
/// ```ignore
/// ui.set_surum(bacak_sdk::surum!().into());
/// ```
#[macro_export]
macro_rules! surum {
    () => {
        $crate::hakkinda::surum_birlestir(
            env!("CARGO_PKG_VERSION"),
            include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/Cargo.toml")),
        )
    };
}

/// `surum` with the cargo-deb revision found in `cargo_toml`, if any.
pub fn surum_birlestir(surum: &str, cargo_toml: &str) -> String {
    let revizyon = cargo_toml.lines().find_map(|s| {
        let (ad, deger) = s.split_once('=')?;
        (ad.trim() == "revision").then(|| deger.trim().trim_matches('"'))
    });
    match revizyon {
        Some(r) if !r.is_empty() => format!("{surum}-{r}"),
        _ => surum.to_string(),
    }
}

/// Opens a web address in the default browser, without blocking the caller.
pub fn adres_ac(adres: &str) {
    match std::process::Command::new("xdg-open").arg(adres).spawn() {
        Ok(mut surec) => {
            // Reaped on its own thread, so no zombie stays behind.
            std::thread::spawn(move || {
                let _ = surec.wait();
            });
        }
        Err(e) => eprintln!("bacak-sdk: adres açılamadı: {e}"),
    }
}

#[cfg(test)]
mod tests {
    use super::surum_birlestir;

    #[test]
    fn revizyon_surume_eklenir() {
        assert_eq!(surum_birlestir("0.1.0", "[package]\nversion = \"0.1.0\"\n[package.metadata.deb]\nrevision = \"12\"\n"), "0.1.0-12");
        assert_eq!(surum_birlestir("0.1.0", "revision   = \"3\""), "0.1.0-3");
        assert_eq!(surum_birlestir("0.1.0", "[package]\n"), "0.1.0");
    }
}
