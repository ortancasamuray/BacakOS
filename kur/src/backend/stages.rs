// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Anadolu Panteri <bilgi@anadolupanteri.org.tr>

//! The individual installation stages, in the order [`super::install::STAGES`]
//! runs them. Each is a plain `fn` so the stage table can be a `const`.
//!
//! Every stage is expected to be *restartable from a wiped disk*: on failure the
//! engine unmounts and stops, and the user starts over. None of them try to be
//! idempotent against a half-built target.

use anyhow::{Context, Result};

use super::cmd::{self, Cancel};
use super::disk;
use super::distro;
use super::install::{Config, Reporter, TARGET};
use super::medium;
use super::plan::{Plan, Role};
use super::timezone;
use super::user;

/// Packages the running live image needs but an installed system must not
/// keep: they only make sense while booted from `/run/live/medium`, and their
/// initramfs hooks/units would otherwise try to run against a normal disk
/// boot. Their backends and docs go with them (purging live-boot/live-config
/// leaves those behind), and rsync, which only live-boot pulls in.
const LIVE_PACKAGES: &str = "live-boot live-boot-initramfs-tools live-boot-doc \
     live-config live-config-systemd live-config-doc live-tools rsync";

pub fn partition(config: &Config, cancel: &Cancel, on: &mut Reporter) -> Result<()> {
    if !config.plan.needs_partitioning() {
        // Manual layout with plain role reassignment: the user's existing
        // partition table stays untouched.
        on(1.0, "Elle bölümleme: bölüm tablosu korunuyor.");
        return Ok(());
    }

    match config.plan.to_sfdisk_script() {
        Some(script) => {
            // The disk was read once, at selection time; the desktop's own
            // automount (gvfs/udisks2) may have since mounted something on it
            // (an old NTFS partition is exactly what autofs mounts on sight),
            // and `sfdisk` refuses to repartition anything the kernel still
            // considers busy. An automatic plan wipes the whole disk anyway,
            // so releasing everything on it first is always correct here.
            disk::release(&config.plan.disk, cancel);

            on(0.0, &format!("sfdisk {} <<EOF\n{script}EOF", config.plan.disk));
            // `--wipe always` clears stale filesystem signatures that would
            // otherwise make blkid report two filesystems on one partition.
            cmd::run_with_stdin("sfdisk", &["--wipe", "always", &config.plan.disk], &script, cancel)?;
        }
        // A manual layout never rewrites the whole table — only the deletions
        // and appends the user actually asked for.
        None => partition_manual(config, cancel, on)?,
    }

    // Give udev time to create the new /dev/…pN nodes before mkfs looks for them.
    cmd::run("udevadm", &["settle"], cancel)?;
    on(1.0, "");
    Ok(())
}

/// Apply a manual plan's deletions, then append its new partitions — in that
/// order, since a deleted partition's number is what a fresh one may reuse
/// (see [`super::plan::Plan::manual`]).
fn partition_manual(config: &Config, cancel: &Cancel, on: &mut Reporter) -> Result<()> {
    let numbers = config.plan.manual_delete_numbers();
    if !numbers.is_empty() {
        let number_args: Vec<String> = numbers.iter().map(u32::to_string).collect();
        on(0.0, &format!("sfdisk --delete {} {}", config.plan.disk, number_args.join(" ")));

        let mut args: Vec<&str> = vec!["--delete", &config.plan.disk];
        args.extend(number_args.iter().map(String::as_str));
        cmd::run("sfdisk", &args, cancel)?;
    }

    if let Some(script) = config.plan.manual_create_script() {
        on(0.5, &format!("sfdisk --append {} <<EOF\n{script}EOF", config.plan.disk));
        cmd::run_with_stdin("sfdisk", &["--append", &config.plan.disk], &script, cancel)?;
    }

    Ok(())
}

pub fn format(config: &Config, cancel: &Cancel, on: &mut Reporter) -> Result<()> {
    let targets = config.plan.to_format();
    let total = targets.len() as f32;

    for (index, (device, role)) in targets.iter().enumerate() {
        match role {
            Role::Esp => cmd::run("mkfs.vfat", &["-F", "32", "-n", "ESP", device], cancel)?,
            Role::Root => cmd::run("mkfs.ext4", &["-F", "-L", &distro::product_id().to_lowercase(), device], cancel)?,
            Role::Swap => cmd::run("mkswap", &["-L", "swap", device], cancel)?,
            // `to_format` never yields this; GRUB owns its raw sectors.
            Role::BiosBoot => continue,
        }
        on((index as f32 + 1.0) / total, &format!("{device}: {} hazır", role.filesystem()));
    }
    Ok(())
}

pub fn mount(config: &Config, cancel: &Cancel, on: &mut Reporter) -> Result<()> {
    let root = config.plan.path_for(Role::Root).context("kök bölüm planda yok")?;

    mkdir_p(TARGET)?;
    cmd::run("mount", &[&root, TARGET], cancel)?;

    // A BIOS install has no ESP, and `path_for` returns None for it.
    if let Some(esp) = config.plan.path_for(Role::Esp) {
        let boot_efi = format!("{TARGET}/boot/efi");
        mkdir_p(&boot_efi)?;
        cmd::run("mount", &[&esp, &boot_efi], cancel)?;
    }

    on(1.0, "");
    Ok(())
}

/// The long one. Unpacks every squashfs layer the live medium is running
/// from onto [`TARGET`], instead of rebuilding the base system from scratch
/// with `debootstrap` — the ISO's own `/live/*.squashfs` already *is* a fully
/// configured BacakOS install (kernel, bootloader packages, desktop, and even
/// `kur` itself), so this is a plain offline copy.
pub fn extract_squashfs(_config: &Config, cancel: &Cancel, on: &mut Reporter) -> Result<()> {
    let layers = medium::find_squashfs_layers()?;
    let total = layers.len() as f32;

    for (index, layer) in layers.iter().enumerate() {
        let path = layer.to_string_lossy();
        // `-f`: let a later layer overwrite files an earlier one already
        // wrote, matching live-boot's own union stacking order.
        cmd::run_streaming("unsquashfs", &["-f", "-d", TARGET, &path], cancel, |line| {
            // unsquashfs prints "[=====>   ] N/M  XX%" progress lines.
            let fraction = line
                .rsplit_once('%')
                .and_then(|(head, _)| head.rsplit(' ').next())
                .and_then(|pct| pct.parse::<f32>().ok())
                .map(|pct| pct / 100.0)
                .unwrap_or(0.0);
            on(((index as f32 + fraction) / total).min(0.99), line);
        })?;
    }

    on(1.0, "");
    Ok(())
}

pub fn configure(config: &Config, cancel: &Cancel, on: &mut Reporter) -> Result<()> {
    // Bind the kernel filesystems so chroot'd maintainer scripts work.
    //
    // `--rbind`, not `--bind`: /dev and /sys have submounts (`/dev/pts`,
    // `/sys/firmware/efi/efivars`) that a plain bind leaves behind. Without
    // efivars visible in the chroot, `grub-install` on UEFI cannot write the
    // NVRAM boot entry and the machine will not find its bootloader. `--rbind`
    // pulls the whole subtree in; `--make-rslave` stops the installer's mount
    // events from propagating back onto the live system's mounts.
    for (source, target) in [("/dev", "dev"), ("/proc", "proc"), ("/sys", "sys")] {
        let dest = format!("{TARGET}/{target}");
        mkdir_p(&dest)?;
        cmd::run("mount", &["--rbind", source, &dest], cancel)?;
        cmd::run("mount", &["--make-rslave", &dest], cancel)?;
    }
    on(0.2, "");

    let hostname = &config.account.hostname;
    write_file(&format!("{TARGET}/etc/hostname"), &format!("{hostname}\n"))?;
    write_file(
        &format!("{TARGET}/etc/hosts"),
        &format!("127.0.0.1\tlocalhost\n127.0.1.1\t{hostname}\n::1\tlocalhost ip6-localhost ip6-loopback\n"),
    )?;
    write_file(&format!("{TARGET}/etc/fstab"), &render_fstab(&config.plan)?)?;
    on(0.4, "");

    // Locale: enable the chosen line, then regenerate. `locales` (Debian) /
    // `glibc` (Arch) is in the image, so `locale-gen` exists.
    write_file(&format!("{TARGET}/etc/locale.gen"), &format!("{} UTF-8\n", config.locale))?;
    if distro::is_arch() {
        write_file(&format!("{TARGET}/etc/locale.conf"), &format!("LANG={}\n", config.locale))?;
    } else {
        write_file(&format!("{TARGET}/etc/default/locale"), &format!("LANG={}\n", config.locale))?;
    }
    cmd::chroot(TARGET, "locale-gen", &[], cancel)?;
    on(0.55, "");

    // /etc/timezone and /etc/localtime must agree, or tzdata's maintainer
    // script silently reverts the zone on the next upgrade. Arch has no
    // /etc/timezone; the symlink alone is the setting.
    if !distro::is_arch() {
        for (path, contents) in timezone::files_for(&config.timezone) {
            write_file(&format!("{TARGET}{path}"), &contents)?;
        }
    }
    cmd::chroot(
        TARGET,
        "ln",
        &["-sf", &timezone::localtime_target(&config.timezone), "/etc/localtime"],
        cancel,
    )?;
    on(0.7, "");

    if distro::is_arch() {
        // What `localectl set-keymap` / `set-x11-keymap` would write; localed
        // cannot be reached from a chroot.
        write_file(
            &format!("{TARGET}/etc/vconsole.conf"),
            &format!("KEYMAP={}\n", distro::console_keymap(&config.keymap)),
        )?;
        write_file(
            &format!("{TARGET}/etc/X11/xorg.conf.d/00-keyboard.conf"),
            &format!(
                "# kur tarafından oluşturuldu\nSection \"InputClass\"\n        Identifier \"system-keyboard\"\n        \
                 MatchIsKeyboard \"on\"\n        Option \"XkbLayout\" \"{}\"\nEndSection\n",
                config.keymap
            ),
        )?;
    } else {
        write_file(
            &format!("{TARGET}/etc/default/keyboard"),
            &format!(
                "XKBMODEL=\"pc105\"\nXKBLAYOUT=\"{}\"\nXKBVARIANT=\"\"\nXKBOPTIONS=\"\"\n",
                config.keymap
            ),
        )?;
    }
    on(0.75, "");

    if distro::is_arch() {
        strip_archiso(cancel, on)?;
    } else {
        strip_live_boot(cancel)?;
    }
    on(0.85, "");

    std::fs::remove_file(format!("{TARGET}/etc/machine-id")).ok();
    cmd::chroot(TARGET, "systemd-machine-id-setup", &[], cancel)?;

    // live-build's 8050 hook (and archiso's build) strips the SSH host keys
    // from the image so no two machines share them, and the live system
    // regenerates them on each boot. That is gone now: without fresh keys
    // sshd refuses to start and the installed machine rejects every SSH
    // connection. `-A` creates only the missing key types.
    if std::path::Path::new(&format!("{TARGET}/usr/bin/ssh-keygen")).exists() {
        cmd::chroot(TARGET, "ssh-keygen", &["-A"], cancel)?;
    }

    // `/etc/bacak-display-manager.conf` is baked into the squashfs by
    // config/includes.chroot solely to autologin the live medium's "insan"
    // user (see the file's own header comment). Left on an installed system,
    // BDM tries to autologin a user that was never created and crash-loops
    // until systemd rate-limits it — the machine boots to a blank screen
    // with nothing but a blinking cursor. The .deb never installs this file,
    // so on a real install BDM falls back to its compiled-in defaults, which
    // don't autologin.
    std::fs::remove_file(format!("{TARGET}/etc/bacak-display-manager.conf")).ok();
    on(0.92, "");

    // Regenerate the initramfs now that the live medium's hooks are gone, so
    // it stops looking for the live medium on every future boot.
    if distro::is_arch() {
        cmd::chroot(TARGET, "mkinitcpio", &["-P"], cancel)?;
    } else {
        cmd::chroot(TARGET, "update-initramfs", &["-u"], cancel)?;
    }
    on(1.0, "");
    Ok(())
}

/// Debian/live-build: drop live-boot's packages and the installer itself.
fn strip_live_boot(cancel: &Cancel) -> Result<()> {
    // The squashfs is a live image: it carries live-boot's own packages and a
    // machine-id baked in at build time. Neither belongs on an installed
    // system — the former would try to run its live-medium hooks on the next
    // boot, the latter would be identical across every install made from this
    // ISO.
    // Only the installed ones are named: the image has no apt lists, so apt
    // would fail the whole install on a package the ISO happens to lack.
    let purge = format!(
        "apt-get purge -y $(dpkg-query -W -f='${{db:Status-Abbrev}} ${{Package}}\\n' \
         {LIVE_PACKAGES} 2>/dev/null | awk '/^ii/ {{print $2}}')"
    );
    cmd::chroot(TARGET, "sh", &["-c", &purge], cancel)?;

    // The installer itself is live-medium only too: an installed system has
    // nothing to install, and its "BacakOS Kur" launcher would only invite
    // repartitioning the running disk. Nothing depends on it, so dpkg alone
    // removes it; dpkg also succeeds if it is not in the image at all.
    cmd::chroot(TARGET, "dpkg", &["--purge", "kur"], cancel)?;
    Ok(())
}

/// Packages of an archiso image that only serve the live medium. Only the
/// installed ones are removed.
const ARCHISO_PACKAGES: &str = "calamares archiso mkinitcpio-archiso kur";

/// Files an archiso image (ArchMan's included) ships for the live session
/// only. Several are outright dangerous on an installed system: root logs in
/// on tty1 without a password, every wheel member gets passwordless sudo,
/// sshd accepts root password logins, and polkit lets anyone start the
/// installer.
const ARCHISO_FILES: &[&str] = &[
    "/etc/mkinitcpio.conf.d/archiso.conf",
    "/etc/mkinitcpio.d/archiso.conf",
    "/etc/systemd/system/getty@tty1.service.d/autologin.conf",
    "/etc/sudoers.d/g_wheel",
    "/etc/polkit-1/rules.d/49-nopasswd-calamares.rules",
    "/etc/ssh/sshd_config.d/10-archiso.conf",
    "/etc/systemd/resolved.conf.d/archiso.conf",
    "/root/.automated_script.sh",
    "/root/.zlogin",
];

/// Live-only units: pacman-init + the gnupg tmpfs regenerate the pacman
/// keyring on every boot (an installed system keeps one), the others pick a
/// mirror, unmute ALSA and start the screen reader for the live session.
const ARCHISO_UNITS: &[&str] = &[
    "pacman-init.service",
    "etc-pacman.d-gnupg.mount",
    "choose-mirror.service",
    "livecd-alsa-unmuter.service",
    "livecd-talk.service",
];

/// Arch/archiso: turn the unpacked live image into an installed system —
/// what ArchMan's own Calamares does, plus the live-session leftovers it
/// forgets (see [`ARCHISO_FILES`]).
fn strip_archiso(cancel: &Cancel, on: &mut Reporter) -> Result<()> {
    // mkarchiso empties /boot inside the image (the kernel lives on the ISO
    // instead). Arch's kernel packages also keep the kernel in
    // /usr/lib/modules/<ver>/vmlinuz with the package name in `pkgbase` —
    // exactly what mkinitcpio's install hook copies to /boot.
    install_kernels()?;

    // A tmpfs keyring means the image's /etc/pacman.d/gnupg is empty.
    let keyring_was_tmpfs = unit_exists("etc-pacman.d-gnupg.mount");

    for path in ARCHISO_FILES {
        remove_path(path);
    }
    std::fs::remove_dir(format!("{TARGET}/etc/systemd/system/getty@tty1.service.d")).ok();
    for unit in ARCHISO_UNITS {
        remove_unit(unit);
    }
    disable_dm_autologin()?;
    on(0.78, "Canlı ortam ayarları temizlendi.");

    // The image's own users (liveuser) only exist for the live session.
    for user in image_users() {
        on(0.79, &format!("canlı ortam kullanıcısı siliniyor: {user}"));
        // userdel exits non-zero on harmless warnings (no mail spool), so the
        // home directory is removed here as well.
        let _ = cmd::chroot(TARGET, "userdel", &["--remove", &user], cancel);
        if !cmd::is_dry_run() {
            std::fs::remove_dir_all(format!("{TARGET}/home/{user}")).ok();
        }
    }

    let remove = format!(
        "p=$(pacman -Qq {ARCHISO_PACKAGES} 2>/dev/null); [ -z \"$p\" ] || pacman -Rdd --noconfirm $p"
    );
    cmd::chroot(TARGET, "sh", &["-c", &remove], cancel)?;
    on(0.81, "");

    if keyring_was_tmpfs {
        on(0.82, "pacman anahtarlığı oluşturuluyor…");
        cmd::chroot(TARGET, "pacman-key", &["--init"], cancel)?;
        cmd::chroot(TARGET, "pacman-key", &["--populate"], cancel)?;
        // pacman-key leaves a gpg-agent running inside the chroot, which
        // would keep the target busy at unmount time.
        let _ = cmd::chroot(TARGET, "gpgconf", &["--homedir", "/etc/pacman.d/gnupg", "--kill", "all"], cancel);
    }

    // ArchMan's installer disables this one before grub-mkconfig; follow it.
    let bootnext = format!("{TARGET}/etc/grub.d/31_efi_bootnext");
    if !cmd::is_dry_run() && std::path::Path::new(&bootnext).exists() {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&bootnext, std::fs::Permissions::from_mode(0o644)).ok();
    }
    Ok(())
}

fn install_kernels() -> Result<()> {
    if cmd::is_dry_run() {
        log::info!("[dry-run] /usr/lib/modules/*/vmlinuz → /boot");
        return Ok(());
    }
    let modules = format!("{TARGET}/usr/lib/modules");
    let mut found = false;
    for entry in std::fs::read_dir(&modules).with_context(|| format!("{modules} okunamadı"))?.flatten() {
        let dir = entry.path();
        let (Ok(pkgbase), true) = (std::fs::read_to_string(dir.join("pkgbase")), dir.join("vmlinuz").exists())
        else {
            continue;
        };
        let pkgbase = pkgbase.trim();
        if pkgbase.is_empty() || pkgbase.contains('/') {
            continue;
        }
        let dest = format!("{TARGET}/boot/vmlinuz-{pkgbase}");
        std::fs::create_dir_all(format!("{TARGET}/boot")).ok();
        std::fs::copy(dir.join("vmlinuz"), &dest).with_context(|| format!("{dest} yazılamadı"))?;
        found = true;
    }
    if !found {
        anyhow::bail!("kalıpta çekirdek yok ({modules}/*/vmlinuz)");
    }
    Ok(())
}

fn unit_exists(unit: &str) -> bool {
    std::path::Path::new(&format!("{TARGET}/etc/systemd/system/{unit}")).exists()
}

/// Remove a unit file and every `*.wants`/`*.requires` link to it.
fn remove_unit(unit: &str) {
    if cmd::is_dry_run() {
        log::info!("[dry-run] birim siliniyor: {unit}");
        return;
    }
    let base = format!("{TARGET}/etc/systemd/system");
    std::fs::remove_file(format!("{base}/{unit}")).ok();
    if let Ok(entries) = std::fs::read_dir(&base) {
        for entry in entries.flatten() {
            if entry.file_type().is_ok_and(|t| t.is_dir()) {
                std::fs::remove_file(entry.path().join(unit)).ok();
            }
        }
    }
}

fn remove_path(path: &str) {
    if cmd::is_dry_run() {
        log::info!("[dry-run] siliniyor: {path}");
        return;
    }
    std::fs::remove_file(format!("{TARGET}{path}")).ok();
}

/// Regular accounts (UID 1000–59999) baked into the image: on a live image
/// these are only ever the live session's user.
fn image_users() -> Vec<String> {
    if cmd::is_dry_run() {
        return Vec::new();
    }
    let passwd = std::fs::read_to_string(format!("{TARGET}/etc/passwd")).unwrap_or_default();
    passwd_regular_users(&passwd)
}

fn passwd_regular_users(passwd: &str) -> Vec<String> {
    passwd
        .lines()
        .filter_map(|line| {
            let mut f = line.split(':');
            let name = f.next()?;
            let uid: u32 = f.nth(1)?.parse().ok()?;
            let safe = !name.is_empty() && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_');
            ((1000..60000).contains(&uid) && safe).then(|| name.to_string())
        })
        .collect()
}

/// Drop the display manager's autologin into the (now deleted) live user.
/// SDDM: `User=` under `[Autologin]`; LightDM: `autologin-user=`.
fn disable_dm_autologin() -> Result<()> {
    if cmd::is_dry_run() {
        return Ok(());
    }
    let mut files = vec![format!("{TARGET}/etc/sddm.conf"), format!("{TARGET}/etc/lightdm/lightdm.conf")];
    if let Ok(entries) = std::fs::read_dir(format!("{TARGET}/etc/sddm.conf.d")) {
        files.extend(entries.flatten().map(|e| e.path().to_string_lossy().into_owned()));
    }
    for file in files {
        let Ok(text) = std::fs::read_to_string(&file) else { continue };
        let cleaned = strip_autologin(&text);
        if cleaned != text {
            std::fs::write(&file, cleaned).with_context(|| format!("{file} yazılamadı"))?;
        }
    }
    Ok(())
}

fn strip_autologin(text: &str) -> String {
    let mut section = String::new();
    let mut out = String::new();
    for line in text.lines() {
        let t = line.trim();
        if t.starts_with('[') {
            section = t.to_ascii_lowercase();
        }
        let sddm_user = section == "[autologin]" && t.starts_with("User=");
        let lightdm_user = t.starts_with("autologin-user=");
        if !(sddm_user || lightdm_user) {
            out.push_str(line);
            out.push('\n');
        }
    }
    out
}

pub fn account(config: &Config, cancel: &Cancel, on: &mut Reporter) -> Result<()> {
    let account = &config.account;
    // `netdev` lets the session read the wpa_supplicant socket (the Wi-Fi
    // list). Groups the target lacks are dropped: `useradd --groups` fails
    // outright on an unknown one.
    let etc_group = std::fs::read_to_string(format!("{TARGET}/etc/group")).unwrap_or_default();
    let have: Vec<&str> = etc_group.lines().filter_map(|l| l.split(':').next()).collect();
    // Arch: `wheel` is the admin group, plus the device groups ArchMan's
    // own installer gives its first user.
    let (admin, extra): (&str, &[&str]) = if distro::is_arch() {
        ("wheel", &["audio", "video", "storage", "optical", "network", "power", "scanner", "lp", "sys", "rfkill", "users"])
    } else {
        ("sudo", &["audio", "video", "plugdev", "netdev"])
    };
    let groups = std::iter::once(admin)
        .chain(extra.iter().copied().filter(|g| have.contains(g)))
        .collect::<Vec<_>>()
        .join(",");
    // ArchMan's users get zsh, like its live user; fall back to bash.
    let shell = if distro::is_arch() && std::path::Path::new(&format!("{TARGET}/usr/bin/zsh")).exists() {
        "/usr/bin/zsh"
    } else {
        "/bin/bash"
    };

    cmd::chroot(
        TARGET,
        "useradd",
        &[
            "--create-home",
            "--shell",
            shell,
            "--groups",
            &groups,
            &account.username,
        ],
        cancel,
    )?;
    if distro::is_arch() {
        // Arch's stock sudoers leaves %wheel commented out; the image's
        // passwordless g_wheel was removed in `configure`.
        write_file(&format!("{TARGET}/etc/sudoers.d/10-kur"), "%wheel ALL=(ALL:ALL) ALL\n")?;
        if !cmd::is_dry_run() {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(
                format!("{TARGET}/etc/sudoers.d/10-kur"),
                std::fs::Permissions::from_mode(0o440),
            )?;
        }
    }
    on(0.4, "");

    // Passwords go over stdin, never argv. See `cmd::run_with_stdin`.
    cmd::run_with_stdin(
        "chroot",
        &[TARGET, "chpasswd"],
        &format!("{}:{}\n", account.username, account.password),
        cancel,
    )?;
    on(0.7, "");

    if account.root_same_password {
        cmd::run_with_stdin(
            "chroot",
            &[TARGET, "chpasswd"],
            &format!("root:{}\n", account.password),
            cancel,
        )?;
    } else {
        // Ubuntu model: no root password, sudo only.
        cmd::chroot(TARGET, "passwd", &["--lock", "root"], cancel)?;
    }
    if !account.pin.is_empty() {
        if cmd::is_dry_run() {
            log::info!("[dry-run] {} için giriş PIN'i yazılır", account.username);
        } else {
            write_login_pin(TARGET, &account.username, &account.pin)?;
        }
    }
    on(1.0, "");
    Ok(())
}

/// Turan's login PIN: `~/.config/bacak/giris-pin`, the user's own, 0600 —
/// bacak-display-manager ignores the file otherwise. Missing directories
/// on the way are created for the user too.
fn write_login_pin(root: &str, username: &str, pin: &str) -> Result<()> {
    use std::os::unix::fs::{chown, OpenOptionsExt};
    let passwd = std::fs::read_to_string(format!("{root}/etc/passwd")).context("/etc/passwd okunamadı")?;
    let (uid, gid, home) = passwd
        .lines()
        .map(|l| l.split(':').collect::<Vec<_>>())
        .find(|f| f.len() >= 6 && f[0] == username)
        .and_then(|f| Some((f[2].parse::<u32>().ok()?, f[3].parse::<u32>().ok()?, f[5].to_string())))
        .with_context(|| format!("{username} /etc/passwd içinde yok"))?;

    let mut salt = [0u8; 16];
    std::io::Read::read_exact(&mut std::fs::File::open("/dev/urandom")?, &mut salt)?;
    let record = user::pin_record(pin, &salt);

    let home = std::path::PathBuf::from(format!("{root}{home}"));
    let mut dir = home.clone();
    for part in [".config", "bacak"] {
        dir.push(part);
        if !dir.is_dir() {
            std::fs::create_dir(&dir).with_context(|| format!("{} oluşturulamadı", dir.display()))?;
            chown(&dir, Some(uid), Some(gid))?;
        }
    }
    let path = dir.join("giris-pin");
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o600)
        .open(&path)
        .with_context(|| format!("{} yazılamadı", path.display()))?;
    std::io::Write::write_all(&mut file, record.as_bytes())?;
    file.sync_all()?;
    chown(&path, Some(uid), Some(gid))?;
    log::info!("{username} için Turan giriş PIN'i yazıldı");
    Ok(())
}

pub fn bootloader(config: &Config, cancel: &Cancel, on: &mut Reporter) -> Result<()> {
    // Firmware comes from the plan, not a fresh probe: the partition layout was
    // built for one firmware, and GRUB must match it. See `Plan::is_uefi`.
    let uefi = config.plan.is_uefi();

    // The kernel and GRUB packages are already in the squashfs (live-build
    // installs them into the chroot to make the ISO itself bootable), so
    // there is nothing left to fetch — just point GRUB at the target disk.
    if uefi {
        // 32-bit UEFI on a 64-bit CPU needs the i386-efi GRUB (from
        // grub-efi-ia32-bin in the squashfs); the kernel itself stays amd64.
        let target = if disk::is_uefi_32bit() { "--target=i386-efi" } else { "--target=x86_64-efi" };
        let bootloader_id = format!("--bootloader-id={}", distro::product_id());
        let mut args = vec![target, "--efi-directory=/boot/efi", bootloader_id.as_str()];

        // `--removable` also installs to the firmware-agnostic fallback path
        // (\EFI\BOOT\BOOTX64.EFI, or BOOTIA32.EFI for i386-efi) and skips the
        // NVRAM boot entry. Real installs want the NVRAM entry, so this is
        // gated to the VM test, where the guest
        // firmware starts with an empty NVRAM and can only find the fallback —
        // and where writing NVRAM would pollute the *host's* boot menu.
        if std::env::var_os("KUR_GRUB_REMOVABLE").is_some_and(|v| v == "1") {
            args.push("--removable");
        }

        cmd::chroot(TARGET, "grub-install", &args, cancel)?;
    } else {
        cmd::chroot(TARGET, "grub-install", &["--target=i386-pc", &config.plan.disk], cancel)?;
    }
    on(0.95, "");

    if distro::is_arch() {
        cmd::chroot(TARGET, "grub-mkconfig", &["-o", "/boot/grub/grub.cfg"], cancel)?;
    } else {
        cmd::chroot(TARGET, "update-grub", &[], cancel)?;
    }
    on(1.0, "");
    Ok(())
}

pub fn cleanup(_config: &Config, _cancel: &Cancel, on: &mut Reporter) -> Result<()> {
    unmount_all();
    on(1.0, "");
    Ok(())
}

// ---- Helpers ----------------------------------------------------------------

/// Unmount everything under [`TARGET`], deepest path first.
///
/// Best-effort and infallible by design: it runs on the error path too, where a
/// second error would only mask the first.
pub fn unmount_all() {
    let cancel = Cancel::new();

    // Flush the page cache to the disk *first*. `grub-install` writes its
    // runtime modules (`/boot/grub/i386-pc/*.mod`) as almost the last thing the
    // install does; a lazy unmount detaches the tree without waiting for those
    // dirty pages, and if the medium is then disconnected (USB pulled, VM image
    // released) the modules never reach it — GRUB drops to a rescue prompt on
    // the next boot. `sync` closes that window.
    let _ = cmd::run("sync", &[], &cancel);

    let mounts = [
        format!("{TARGET}/dev"),
        format!("{TARGET}/proc"),
        format!("{TARGET}/sys"),
        format!("{TARGET}/boot/efi"),
        TARGET.to_string(),
    ];
    for mount in mounts {
        // Try a real recursive unmount first, which forces a final flush.
        // `-R` recurses into the submounts `--rbind` brought in (/dev/pts,
        // /sys/firmware/efi/efivars). Only if that fails — a chroot process
        // still holds the mount busy — fall back to a lazy detach.
        if cmd::run("umount", &["-R", &mount], &cancel).is_err() {
            if let Err(error) = cmd::run("umount", &["-R", "-l", &mount], &cancel) {
                log::debug!("umount {mount} atlandı: {error}");
            }
        }
    }

    // A lazy fallback above returns before its flush completes; sync once more
    // so the caller can safely disconnect the medium the moment we return.
    let _ = cmd::run("sync", &[], &cancel);
}

/// Build `/etc/fstab` from partition UUIDs.
///
/// UUIDs, not device nodes: `/dev/sda2` becomes `/dev/sdb2` the moment the user
/// adds a second drive, and the machine stops booting.
fn render_fstab(plan: &Plan) -> Result<String> {
    let mut fstab = String::from("# /etc/fstab — kur tarafından oluşturuldu\n");

    let root = plan.path_for(Role::Root).context("kök bölüm planda yok")?;
    fstab.push_str(&format!("UUID={}\t/\text4\terrors=remount-ro\t0\t1\n", uuid_of(&root)?));

    if let Some(esp) = plan.path_for(Role::Esp) {
        fstab.push_str(&format!("UUID={}\t/boot/efi\tvfat\tumask=0077\t0\t1\n", uuid_of(&esp)?));
    }
    if let Some(swap) = plan.path_for(Role::Swap) {
        fstab.push_str(&format!("UUID={}\tnone\tswap\tsw\t0\t0\n", uuid_of(&swap)?));
    }
    Ok(fstab)
}

/// A dry run never partitions, so the partitions `blkid` is asked about do not
/// exist. Synthesise a stable placeholder instead: it only ever reaches
/// [`render_fstab`], whose output is discarded by [`write_file`].
fn uuid_of(device: &str) -> Result<String> {
    if cmd::is_dry_run() {
        return Ok(format!("DRY-RUN-{}", device.trim_start_matches("/dev/")));
    }
    let uuid = cmd::capture("blkid", &["-s", "UUID", "-o", "value", device])
        .with_context(|| format!("{device} için UUID okunamadı"))?;
    Ok(uuid.trim().to_string())
}

/// `mkdir -p`, skipped in a dry run.
///
/// Without the guard a dry run would try to create `/mnt/kur-target` — which
/// needs root, and which a developer testing the wizard never asked for.
fn mkdir_p(path: &str) -> Result<()> {
    if cmd::is_dry_run() {
        log::info!("[dry-run] mkdir -p {path}");
        return Ok(());
    }
    std::fs::create_dir_all(path).with_context(|| format!("{path} oluşturulamadı"))
}

fn write_file(path: &str, contents: &str) -> Result<()> {
    if cmd::is_dry_run() {
        log::info!("[dry-run] write {path} ({} bayt)", contents.len());
        return Ok(());
    }
    log::debug!("write: {path}");
    if let Some(parent) = std::path::Path::new(path).parent() {
        std::fs::create_dir_all(parent).ok();
    }
    std::fs::write(path, contents).with_context(|| format!("{path} yazılamadı"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn login_pin_file_is_the_users_own_and_private() {
        use std::os::unix::fs::{MetadataExt, PermissionsExt};
        let root = std::env::temp_dir().join(format!("kur-pin-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("etc")).unwrap();
        std::fs::create_dir_all(root.join("home/ogretmen")).unwrap();
        let me = std::fs::metadata(&root).unwrap();
        std::fs::write(
            root.join("etc/passwd"),
            format!("root:x:0:0::/root:/bin/bash\nogretmen:x:{}:{}::/home/ogretmen:/bin/bash\n", me.uid(), me.gid()),
        )
        .unwrap();

        write_login_pin(root.to_str().unwrap(), "ogretmen", "246810").unwrap();

        let path = root.join("home/ogretmen/.config/bacak/giris-pin");
        let meta = std::fs::metadata(&path).unwrap();
        assert_eq!(meta.permissions().mode() & 0o777, 0o600);
        assert_eq!(meta.uid(), me.uid());
        let text = std::fs::read_to_string(&path).unwrap();
        let parts: Vec<&str> = text.trim().split(':').collect();
        assert_eq!(parts[0..2], ["v1", "100000"]);
        let salt: Vec<u8> = (0..16).map(|i| u8::from_str_radix(&parts[2][i * 2..i * 2 + 2], 16).unwrap()).collect();
        assert_eq!(text, user::pin_record("246810", &salt.try_into().unwrap()));
        assert!(write_login_pin(root.to_str().unwrap(), "yok", "246810").is_err());
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn autologin_lines_are_dropped_only_where_they_belong() {
        let sddm = "[Autologin]\nUser=liveuser\nSession=xfce\n\n[Users]\nUser=keep\n";
        assert_eq!(strip_autologin(sddm), "[Autologin]\nSession=xfce\n\n[Users]\nUser=keep\n");
        assert_eq!(strip_autologin("[Seat:*]\nautologin-user=live\n"), "[Seat:*]\n");
    }

    #[test]
    fn only_regular_image_users_are_live_users() {
        let passwd = "root:x:0:0::/root:/bin/bash\nliveuser:x:1000:985::/home/liveuser:/usr/bin/zsh\n\
                      nobody:x:65534:65534::/:/usr/bin/nologin\nbad/name:x:1001:1::/:/bin/sh\n";
        assert_eq!(passwd_regular_users(passwd), vec!["liveuser".to_string()]);
    }
}
