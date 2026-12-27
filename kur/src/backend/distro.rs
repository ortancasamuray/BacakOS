// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Anadolu Panteri <bilgi@anadolupanteri.org.tr>

//! Which family of live image `kur` is running from.
//!
//! The installer copies the live image onto the disk and then strips what only
//! makes sense on a live medium. *What* that is depends on how the image was
//! built:
//!
//! * **Debian** (BacakOS, live-build): `live-boot` mounts the medium at
//!   `/run/live/medium`, packages are dpkg/apt, `update-initramfs`/`update-grub`.
//! * **Arch** (ArchMan and other archiso images): the medium is at
//!   `/run/archiso/bootmnt`, packages are pacman, `mkinitcpio`/`grub-mkconfig`,
//!   and the image ships a pile of live-only configuration (root autologin on
//!   tty1, passwordless sudo, an SSH config allowing root password logins, a
//!   tmpfs pacman keyring) that must not survive onto an installed system.
//!
//! The target is unpacked from the very image that is running, so the live
//! host's family is the target's family.

use std::path::Path;
use std::sync::OnceLock;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Family {
    Debian,
    Arch,
}

/// The running system's family. `KUR_DISTRO=arch|debian` overrides detection
/// (tests and dry runs on a developer machine).
pub fn family() -> Family {
    static FAMILY: OnceLock<Family> = OnceLock::new();
    *FAMILY.get_or_init(|| match std::env::var("KUR_DISTRO").ok().as_deref() {
        Some("arch") => Family::Arch,
        Some("debian") => Family::Debian,
        _ => detect(Path::new("/")),
    })
}

pub fn is_arch() -> bool {
    family() == Family::Arch
}

fn detect(root: &Path) -> Family {
    let has = |p: &str| root.join(p).exists();
    if has("run/archiso") || (has("usr/bin/pacman") && !has("usr/bin/dpkg")) {
        Family::Arch
    } else {
        Family::Debian
    }
}

/// The distribution's own name, shown in the window. BacakOS images keep
/// Debian's os-release, so the Debian family is always "Bacak"; an archiso
/// image names itself.
pub fn product_name() -> String {
    static NAME: OnceLock<String> = OnceLock::new();
    NAME.get_or_init(|| match family() {
        Family::Debian => "Bacak".into(),
        Family::Arch => std::fs::read_to_string("/etc/os-release")
            .ok()
            .and_then(|text| os_release_name(&text))
            .unwrap_or_else(|| "Arch Linux".into()),
    })
    .clone()
}

fn os_release_name(text: &str) -> Option<String> {
    let value = text.lines().find_map(|l| l.strip_prefix("NAME="))?;
    let name = value.trim().trim_matches('"').trim();
    (!name.is_empty()).then(|| name.to_string())
}

/// A filesystem label / EFI directory safe version of [`product_name`]:
/// ASCII letters and digits only, at most 16 characters (ext4's limit).
///
/// The Debian family keeps "BacakOS": installed systems already boot from
/// `EFI/BacakOS` with a root labelled `bacakos`, whatever the window says.
pub fn product_id() -> String {
    if family() == Family::Debian {
        return "BacakOS".into();
    }
    let id: String = product_name().chars().filter(char::is_ascii_alphanumeric).take(16).collect();
    if id.is_empty() {
        "linux".into()
    } else {
        id
    }
}

/// Mount points that mean "this device is the running live system".
pub fn live_mount_prefixes() -> &'static [&'static str] {
    &["/run/live", "/run/archiso"]
}

/// X11 layout → Linux console keymap (`/etc/vconsole.conf`). Only layouts
/// whose console map is known to exist in `kbd`; anything else falls back to
/// `us`, since a missing KEYMAP makes mkinitcpio's `keymap` hook fail.
pub fn console_keymap(xkb_layout: &str) -> &'static str {
    match xkb_layout {
        "tr" => "trq",
        "gb" => "uk",
        "de" => "de-latin1",
        "fr" => "fr-latin1",
        "es" => "es",
        "it" => "it",
        "ru" => "ru",
        "br" => "br-abnt2",
        "pt" => "pt-latin1",
        "jp" => "jp106",
        _ => "us",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_quoted_and_bare_names() {
        assert_eq!(os_release_name("ID=archman\nNAME=\"Archman\"\n").as_deref(), Some("Archman"));
        assert_eq!(os_release_name("NAME=Arch Linux\n").as_deref(), Some("Arch Linux"));
        assert_eq!(os_release_name("ID=x\n"), None);
    }

    #[test]
    fn detects_family_from_marker_files() {
        let dir = std::env::temp_dir().join(format!("kur-distro-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("usr/bin")).unwrap();
        assert_eq!(detect(&dir), Family::Debian);
        std::fs::write(dir.join("usr/bin/pacman"), "").unwrap();
        assert_eq!(detect(&dir), Family::Arch);
        std::fs::write(dir.join("usr/bin/dpkg"), "").unwrap();
        assert_eq!(detect(&dir), Family::Debian);
        std::fs::create_dir_all(dir.join("run/archiso")).unwrap();
        assert_eq!(detect(&dir), Family::Arch);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn unknown_layouts_get_a_safe_console_map() {
        assert_eq!(console_keymap("tr"), "trq");
        assert_eq!(console_keymap("xx"), "us");
    }
}
