// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Anadolu Panteri <bilgi@anadolupanteri.org.tr>

//! Locating the squashfs image(s) `kur` itself is running from.
//!
//! `live-boot` mounts the boot device at `/run/live/medium` and stacks every
//! `*.squashfs` found under its `live/` directory into the union that becomes
//! the running `/`. [`super::stages::extract_squashfs`] unpacks that same
//! stack onto the target disk instead of rebuilding it from scratch with
//! `debootstrap`.
//!
//! archiso images (ArchMan) instead mount the medium at `/run/archiso/bootmnt`
//! and keep a single `airootfs.sfs` under `<archisobasedir>/x86_64/` — or, when
//! booted with `copytoram`, a copy of it under `/run/archiso/copytoram/`.

use std::path::PathBuf;

use anyhow::{bail, Result};

use super::cmd;
use super::distro;

/// Where `live-boot` mounts the medium the system booted from.
const LIVE_DIR: &str = "/run/live/medium/live";

/// Every squashfs layer to unpack, in union order (alphabetical, matching
/// `live-boot`'s own stacking order).
///
/// A dry run never boots from a real medium, so it reports a single
/// placeholder path instead of globbing a directory that does not exist —
/// same trick as `stages::uuid_of`.
pub fn find_squashfs_layers() -> Result<Vec<PathBuf>> {
    if cmd::is_dry_run() {
        return Ok(vec![PathBuf::from("/dry-run/filesystem.squashfs")]);
    }

    let (dirs, ext) = if distro::is_arch() {
        let base = archiso_basedir(&std::fs::read_to_string("/proc/cmdline").unwrap_or_default());
        (
            vec![
                format!("{ARCHISO_BOOTMNT}/{base}/x86_64"),
                ARCHISO_COPYTORAM.to_string(),
            ],
            "sfs",
        )
    } else {
        (vec![LIVE_DIR.to_string()], "squashfs")
    };

    // The first directory that holds any image wins: with copytoram the
    // medium may already be unmounted, otherwise both hold the same file.
    for dir in &dirs {
        let Ok(entries) = std::fs::read_dir(dir) else { continue };
        let mut layers: Vec<PathBuf> = entries
            .filter_map(Result::ok)
            .map(|entry| entry.path())
            .filter(|path| path.extension().is_some_and(|e| e == ext))
            .collect();
        if !layers.is_empty() {
            layers.sort();
            return Ok(layers);
        }
    }

    let tried = dirs.join(", ");
    bail!("{tried} altında squashfs bulunamadı — canlı ortamdan mı çalıştırılıyor?")
}

/// Where archiso mounts the boot medium.
const ARCHISO_BOOTMNT: &str = "/run/archiso/bootmnt";
/// Where archiso keeps the image when booted with `copytoram`.
const ARCHISO_COPYTORAM: &str = "/run/archiso/copytoram";

/// `archisobasedir=` from the kernel command line (default `arch`).
fn archiso_basedir(cmdline: &str) -> String {
    cmdline
        .split_whitespace()
        .find_map(|arg| arg.strip_prefix("archisobasedir="))
        .filter(|v| !v.is_empty() && !v.contains(".."))
        .unwrap_or("arch")
        .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dry_run_yields_a_placeholder_layer() {
        std::env::set_var("KUR_DRY_RUN", "1");
        let layers = find_squashfs_layers().expect("dry run never touches the filesystem");
        assert_eq!(layers, vec![PathBuf::from("/dry-run/filesystem.squashfs")]);
    }

    #[test]
    fn archiso_basedir_from_cmdline() {
        assert_eq!(archiso_basedir("initrd=x archisobasedir=arch archisosearchuuid=1"), "arch");
        assert_eq!(archiso_basedir("archisobasedir=archman quiet"), "archman");
        assert_eq!(archiso_basedir("quiet splash"), "arch");
        assert_eq!(archiso_basedir("archisobasedir=../x"), "arch");
    }
}
