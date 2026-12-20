// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Anadolu Panteri <bilgi@anadolupanteri.org.tr>

//! Per-machine signing of out-of-tree kernel modules (DKMS) and their
//! Secure Boot enrolment.
//!
//! # Why
//!
//! The squashfs ships DKMS-built modules — `eta-touchdrv`'s `OpticalDrv` and
//! `OtdDrv`, the touch board drivers. DKMS signs whatever it builds with
//! `/var/lib/dkms/mok.key`, generating that key on first use. When this
//! happened inside the ISO build, the *private* key ended up in the image:
//! every install shared it and anyone with the ISO could sign a module that
//! an enrolled machine would trust. The ISO build now deletes it
//! (Buildeba `9250-dkms-anahtar-sil`); this stage gives each installed
//! system a key of its own.
//!
//! # How
//!
//! 1. Delete any key the target inherited (an older ISO still carries one).
//! 2. Rebuild every installed DKMS module. Finding no key, DKMS generates a
//!    fresh one and signs with it — the same key it will reuse for every
//!    later kernel update, so nothing else needs to know about it.
//! 3. Only when the machine is booted with Secure Boot on: queue the new
//!    certificate for MOK enrolment (`mokutil --import`), protected by a
//!    one-time numeric code. shim's MokManager asks for it on the next boot;
//!    digits because MokManager reads a US layout and a Turkish password
//!    (`ı`, `ş`, or even `@` on a TR-Q keyboard) would not type back.
//!
//! With Secure Boot off the kernel does not check module signatures at all,
//! so steps 1–2 still run (the key must never be shared) but nothing is
//! enrolled and the user sees no extra step.

use std::sync::atomic::{AtomicBool, Ordering};

use anyhow::{Context, Result};

use super::cmd::{self, Cancel};
use super::install::{Config, Reporter, TARGET};

/// DKMS's own default key paths (dkms 3.x, `/etc/dkms/framework.conf`).
const MOK_KEY: &str = "/var/lib/dkms/mok.key";
const MOK_CERT: &str = "/var/lib/dkms/mok.pub";

/// `SecureBoot` EFI global variable: 4 attribute bytes, then 1 data byte.
const SECURE_BOOT_VAR: &str =
    "/sys/firmware/efi/efivars/SecureBoot-8be4df61-93ca-11d2-aa0d-e0bfe0b06f2c";

/// Set once `mokutil --import` succeeded in the last install, so the UI only
/// shows the MokManager instructions when there really is a request waiting.
static ENROLL_QUEUED: AtomicBool = AtomicBool::new(false);

pub fn enroll_queued() -> bool {
    ENROLL_QUEUED.load(Ordering::SeqCst)
}

/// True when the running firmware enforces Secure Boot. The live system was
/// booted by the same firmware the target will be, so this is the target's
/// state too.
pub fn secure_boot_enabled() -> bool {
    std::fs::read(SECURE_BOOT_VAR).is_ok_and(|bytes| bytes.get(4) == Some(&1))
}

/// The MokManager code for this install, or `None` when no enrolment will be
/// needed (BIOS install, or Secure Boot off).
pub fn enroll_code_for(uefi: bool) -> Option<String> {
    // Arch images boot without shim, so there is no MOK list to enroll into.
    (uefi && !super::distro::is_arch() && secure_boot_enabled()).then(random_code)
}

/// Eight random digits from the kernel CSPRNG, grouped "1234 5678" only on
/// display — the code itself has no space.
fn random_code() -> String {
    use std::io::Read;
    let mut bytes = [0u8; 32];
    let _ = std::fs::File::open("/dev/urandom").and_then(|mut f| f.read_exact(&mut bytes));
    // Rejection sampling keeps every digit uniform: 250 = 25 × 10.
    let mut code: String = bytes.iter().filter(|b| **b < 250).map(|b| char::from(b'0' + b % 10)).take(8).collect();
    // 32 bytes all ≥ 250 has probability ~1e-58; pad rather than panic.
    while code.len() < 8 {
        code.push('0');
    }
    code
}

/// "12345678" → "1234 5678", for reading off the screen.
pub fn format_code(code: &str) -> String {
    if code.len() == 8 {
        format!("{} {}", &code[..4], &code[4..])
    } else {
        code.to_string()
    }
}

/// One installed module/kernel pair from `dkms status`.
#[derive(Debug, PartialEq, Eq)]
struct DkmsEntry {
    /// "eta-touchdrv/0.5.1+bacak7"
    module: String,
    kernel: String,
}

/// Parse `dkms status` (3.x): `eta-touchdrv/0.5.1+bacak7, 6.12.118+deb13-amd64, x86_64: installed`.
/// Only `installed` entries matter: a merely added or built module has no
/// signed `.ko` in the kernel tree to replace.
fn parse_status(text: &str) -> Vec<DkmsEntry> {
    text.lines()
        .filter_map(|line| {
            let (head, state) = line.rsplit_once(':')?;
            if !state.trim().starts_with("installed") {
                return None;
            }
            let mut fields = head.split(',').map(str::trim);
            let module = fields.next()?.to_string();
            let kernel = fields.next()?.to_string();
            (module.contains('/') && !kernel.is_empty()).then_some(DkmsEntry { module, kernel })
        })
        .collect()
}

pub fn sign_modules(config: &Config, cancel: &Cancel, on: &mut Reporter) -> Result<()> {
    ENROLL_QUEUED.store(false, Ordering::SeqCst);

    // Arch kernels are not signed for Secure Boot and the image has no shim:
    // signing DKMS modules would not make the machine boot with SB on.
    if super::distro::is_arch() {
        on(1.0, "Arch tabanlı sistem: modül imzalama yok (Secure Boot kapalı olmalı).");
        return Ok(());
    }

    // No DKMS in the target, nothing to sign. (A dry run never extracted a
    // target, so it always lands here.)
    if !std::path::Path::new(&format!("{TARGET}/usr/sbin/dkms")).exists() {
        on(1.0, "dkms yok: imzalanacak modül yok.");
        return Ok(());
    }

    for path in [MOK_KEY, MOK_CERT] {
        match std::fs::remove_file(format!("{TARGET}{path}")) {
            Ok(()) => on(0.05, &format!("kalıptan gelen {path} silindi")),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(error).with_context(|| format!("{TARGET}{path} silinemedi")),
        }
    }

    let status = cmd::capture("chroot", &[TARGET, "dkms", "status"]).context("dkms status okunamadı")?;
    let entries = parse_status(&status);
    if entries.is_empty() {
        on(1.0, "Kurulu DKMS modülü yok.");
        return Ok(());
    }

    // Rebuild, not re-sign: dkms signs at build time, and an already-built
    // module would just be reinstalled with the old signature. `unbuild`
    // keeps the module registered (and its source in /usr/src) so `install`
    // builds it again straight away. A failure here is fatal: after
    // `unbuild` the old module is gone, and a board without its touch driver
    // is not a finished install.
    let total = entries.len() as f32;
    for (index, entry) in entries.iter().enumerate() {
        on(0.1 + 0.7 * index as f32 / total, &format!("dkms: {} ({}) yeniden derleniyor", entry.module, entry.kernel));
        cmd::chroot(TARGET, "dkms", &["unbuild", &entry.module, "-k", &entry.kernel], cancel)?;
        cmd::chroot(TARGET, "dkms", &["install", &entry.module, "-k", &entry.kernel], cancel)?;
    }
    if !std::path::Path::new(&format!("{TARGET}{MOK_CERT}")).exists() {
        anyhow::bail!("dkms yeni imzalama anahtarı üretmedi ({MOK_CERT} yok)");
    }
    on(0.85, "Modüller bu makineye özel anahtarla imzalandı.");

    // Enrolment is a convenience on top of a correctly signed system: if it
    // fails the machine still boots, only the modules do not load until the
    // user enrols the key by hand. So it logs and carries on.
    if let Some(code) = &config.mok_code {
        // mokutil reads the code twice from stdin (it falls back to plain
        // `getline` when stdin is not a terminal). Never on argv: see
        // `cmd::run_with_stdin`.
        match cmd::run_with_stdin(
            "chroot",
            &[TARGET, "mokutil", "--import", MOK_CERT],
            &format!("{code}\n{code}\n"),
            cancel,
        ) {
            Ok(()) => {
                ENROLL_QUEUED.store(true, Ordering::SeqCst);
                on(1.0, "Secure Boot: anahtar MOK kaydı için sıraya alındı.");
            }
            Err(error) => {
                log::warn!("mokutil --import başarısız: {error:#}");
                on(1.0, &format!("UYARI: MOK kaydı istenemedi ({error}). Kurulumdan sonra: sudo mokutil --import {MOK_CERT}"));
            }
        }
    } else {
        on(1.0, "");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_installed_entries_only() {
        let text = "eta-touchdrv/0.5.1+bacak7, 6.12.118+deb13-amd64, x86_64: installed\n\
                    foo/1.0, 6.12.118+deb13-amd64, x86_64: built\n\
                    bar/2.0: added\n\
                    baz/3.1, 6.12.118+deb13-amd64, x86_64: installed (WARNING! Diff between built and installed module!)\n";
        assert_eq!(
            parse_status(text),
            vec![
                DkmsEntry { module: "eta-touchdrv/0.5.1+bacak7".into(), kernel: "6.12.118+deb13-amd64".into() },
                DkmsEntry { module: "baz/3.1".into(), kernel: "6.12.118+deb13-amd64".into() },
            ]
        );
    }

    #[test]
    fn code_is_eight_digits() {
        for _ in 0..50 {
            let code = random_code();
            assert_eq!(code.len(), 8);
            assert!(code.bytes().all(|b| b.is_ascii_digit()));
        }
        assert_eq!(format_code("12345678"), "1234 5678");
    }
}
