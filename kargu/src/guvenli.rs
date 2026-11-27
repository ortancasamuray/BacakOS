//! Root'un kullanıcı denetimindeki yolları (geçici dizinler, ev dizinleri)
//! güvenle açması:
//!
//! * hiçbir yol bileşeninde sembolik bağ izlenmez (kökten dizin dizin,
//!   `O_NOFOLLOW` ile yürünür); `.` / `..` bileşenli yollar reddedilir,
//! * son bileşen `O_NONBLOCK` ile açılır, FIFO'da beklenmez,
//! * açılan şeyin türü tanımlayıcı üzerinden (`fstat`) doğrulanır.

use std::ffi::{CStr, CString};
use std::fs::File;
use std::io;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};

fn gecersiz(m: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, m.to_string())
}

/// Mutlak, `.`/`..` içermeyen yolun bileşenleri.
pub fn bilesenler(yol: &str) -> Option<Vec<&str>> {
    if !yol.starts_with('/') {
        return None;
    }
    let v: Vec<&str> = yol.split('/').filter(|c| !c.is_empty()).collect();
    if v.is_empty() || v.iter().any(|c| *c == "." || *c == "..") {
        return None;
    }
    Some(v)
}

fn openat(dizin: i32, ad: &CStr, bayrak: i32, kip: libc::mode_t) -> io::Result<OwnedFd> {
    let fd = unsafe { libc::openat(dizin, ad.as_ptr(), bayrak | libc::O_CLOEXEC, kip as libc::c_uint) };
    if fd < 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(unsafe { OwnedFd::from_raw_fd(fd) })
}

/// Yolun üst dizinini sembolik bağ izlemeden açar: (üst dizin fd, son bileşen).
pub fn ust_dizin(yol: &str) -> io::Result<(OwnedFd, CString)> {
    let v = bilesenler(yol).ok_or_else(|| gecersiz("mutlak ve '..' içermeyen yol gerekli"))?;
    let kok = CString::new("/").unwrap();
    let mut fd = openat(libc::AT_FDCWD, &kok, libc::O_PATH | libc::O_DIRECTORY, 0)?;
    for c in &v[..v.len() - 1] {
        let cc = CString::new(*c).map_err(|_| gecersiz("yolda NUL"))?;
        // Sembolik bağsa O_DIRECTORY|O_NOFOLLOW ENOTDIR/ELOOP verir.
        fd = openat(fd.as_raw_fd(), &cc, libc::O_PATH | libc::O_DIRECTORY | libc::O_NOFOLLOW, 0)?;
    }
    let son = CString::new(*v.last().unwrap()).map_err(|_| gecersiz("yolda NUL"))?;
    Ok((fd, son))
}

/// Dizindeki düzenli dosyayı okumak için açar (bağ izlemez, beklemez).
pub fn duzenli_ac_at(ust: &OwnedFd, ad: &CStr) -> io::Result<File> {
    let fd = openat(
        ust.as_raw_fd(),
        ad,
        libc::O_RDONLY | libc::O_NOFOLLOW | libc::O_NONBLOCK | libc::O_NOCTTY,
        0,
    )?;
    let f = File::from(fd);
    if !f.metadata()?.is_file() {
        return Err(io::Error::other("düzenli dosya değil"));
    }
    unsafe {
        let b = libc::fcntl(f.as_raw_fd(), libc::F_GETFL);
        if b >= 0 {
            libc::fcntl(f.as_raw_fd(), libc::F_SETFL, b & !libc::O_NONBLOCK);
        }
    }
    Ok(f)
}

/// Düzenli dosyayı hiçbir bileşende bağ izlemeden, beklemeden açar.
pub fn duzenli_ac(yol: &str) -> io::Result<File> {
    let (ust, ad) = ust_dizin(yol)?;
    duzenli_ac_at(&ust, &ad)
}

/// Dizinde yeni dosya oluşturur (`O_EXCL|O_NOFOLLOW`: var olanın ya da bağın üstüne yazmaz).
pub fn yeni_dosya_at(ust: &OwnedFd, ad: &CStr, kip: libc::mode_t) -> io::Result<File> {
    openat(ust.as_raw_fd(), ad, libc::O_WRONLY | libc::O_CREAT | libc::O_EXCL | libc::O_NOFOLLOW, kip).map(File::from)
}

/// Dizindeki girdinin (bağ izlemeden) (aygıt, inode) kimliği.
pub fn kimlik_at(ust: &OwnedFd, ad: &CStr) -> io::Result<(u64, u64)> {
    let mut st: libc::stat = unsafe { std::mem::zeroed() };
    if unsafe { libc::fstatat(ust.as_raw_fd(), ad.as_ptr(), &mut st, libc::AT_SYMLINK_NOFOLLOW) } != 0 {
        return Err(io::Error::last_os_error());
    }
    Ok((st.st_dev, st.st_ino))
}

pub fn sil_at(ust: &OwnedFd, ad: &CStr) -> io::Result<()> {
    if unsafe { libc::unlinkat(ust.as_raw_fd(), ad.as_ptr(), 0) } != 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Read;

    #[test]
    fn bag_ve_fifo_reddedilir() {
        let d = std::env::temp_dir().join(format!("kargu-guvenli-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("gercek")).unwrap();
        std::fs::write(d.join("gercek/a"), b"merhaba").unwrap();
        std::os::unix::fs::symlink(d.join("gercek"), d.join("bag")).unwrap();
        std::os::unix::fs::symlink(d.join("gercek/a"), d.join("dosyabag")).unwrap();
        let fifo = CString::new(d.join("fifo").to_str().unwrap()).unwrap();
        unsafe { libc::mkfifo(fifo.as_ptr(), 0o600) };
        let s = |p: &str| d.join(p).to_str().unwrap().to_string();

        let mut icerik = String::new();
        duzenli_ac(&s("gercek/a")).unwrap().read_to_string(&mut icerik).unwrap();
        assert_eq!(icerik, "merhaba");
        assert!(duzenli_ac(&s("bag/a")).is_err(), "ara bileşendeki bağ izlenmemeli");
        assert!(duzenli_ac(&s("dosyabag")).is_err(), "son bileşendeki bağ izlenmemeli");
        assert!(duzenli_ac(&s("fifo")).is_err(), "FIFO beklemeden reddedilmeli");
        assert!(duzenli_ac(&s("gercek")).is_err(), "dizin düzenli dosya değil");
        assert!(duzenli_ac(&format!("{}/../gercek/a", s("gercek"))).is_err());
        assert!(bilesenler("goreli").is_none());
        std::fs::remove_dir_all(&d).unwrap();
    }
}
