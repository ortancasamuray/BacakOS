//! kume-yardimci: Küme'nin `pkexec` ile kök olarak çalıştırdığı yardımcı.
//!
//! stdin'den satır satır doğrulanmış komut alır (bkz. `kume::protokol`),
//! yalnız `apt-get`'i sabit seçeneklerle çağırır ve ilerlemeyi stdout'a
//! yazar. Temel sistem paketlerini kaldıracak planları çalıştırmaz.
//!
//! `--yenile`: yalnız paket listelerini yeniler (`apt-get update`) ve çıkar.
//! Ayrı Polkit eylemiyle (`org.bacakos.kume.yenile`) etkin oturumda parolasız
//! başlatılır; Küme açılışta depolardaki yeni paketleri bununla alır.
//!
//! `--deneme`: yetkisiz deneme kipi; `apt-get -s` planından sahte ilerleme üretir.
//!
//! `--yerel`: yerel `.deb` kipi. Ayrı Polkit eylemiyle (`org.bacakos.kume.yerel`,
//! yetki tutulmaz) başlatılır, yalnız tek bir `DEB` komutu işler ve çıkar.
//! Olağan kip (`org.bacakos.kume.yonet`, yetki birkaç dakika tutulur) `DEB`
//! komutunu reddeder: tutulan yetkiyle imzasız paket kök olarak kurulamaz.

use bacak_sdk::dil::{tr, trf};
use std::io::{BufRead, BufReader, Read, Write};
use std::os::fd::{FromRawFd, RawFd};
use std::os::unix::process::CommandExt;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use kume::apt::{self, Eylem};
use kume::deb822;
use kume::koruma::{self, Karar};
use kume::protokol::{durum_satiri, Asama, Komut, Olay};

fn yaz(o: Olay) {
    let mut out = std::io::stdout().lock();
    let _ = writeln!(out, "{}", o.satir());
    let _ = out.flush();
}

fn main() {
    let deneme = std::env::args().any(|a| a == "--deneme");
    let yerel = std::env::args().nth(1).as_deref() == Some("--yerel");
    let yenile = std::env::args().nth(1).as_deref() == Some("--yenile");
    if !deneme && unsafe { libc::geteuid() } != 0 {
        eprintln!("kume-yardimci: kök yetkisi gerekiyor (pkexec ile çalıştırın)");
        std::process::exit(1);
    }
    // pkexec ortamı temizler; yine de PATH'i sabitle.
    std::env::set_var("PATH", "/usr/sbin:/usr/bin:/sbin:/bin");
    yaz(Olay::Hazir);
    if yenile {
        // stdin okunmaz: bu kip başka hiçbir komutu çalıştıramaz.
        let r = calistir(&Komut::Yenile, deneme);
        yaz(match &r {
            Ok(()) => Olay::Bitti,
            Err(e) => Olay::Hata(e.clone()),
        });
        std::process::exit(if r.is_ok() { 0 } else { 1 });
    }
    let stdin = std::io::stdin();
    for satir in stdin.lock().lines() {
        let Ok(satir) = satir else { break };
        if satir.trim().is_empty() {
            continue;
        }
        let sonuc = match Komut::coz(&satir) {
            Ok(k @ Komut::Deb(_)) if yerel => calistir(&k, deneme),
            Ok(Komut::Deb(_)) => Err(tr("Yerel paketler ayrı yetkilendirme ister.").into()),
            Ok(_) if yerel => Err(tr("Bu kipte yalnız yerel paket kurulabilir.").into()),
            Ok(k) => calistir(&k, deneme),
            Err(e) => Err(trf("Geçersiz istek: {}", &[&e])),
        };
        yaz(match sonuc {
            Ok(()) => Olay::Bitti,
            Err(e) => Olay::Hata(e),
        });
        if yerel {
            // Tek komut: yetki bir sonraki satıra taşınmaz.
            break;
        }
    }
}

fn eylem_ve_paketler(k: &Komut) -> Option<(Eylem, Vec<String>)> {
    Some(match k {
        Komut::Kur(p) => (Eylem::Kur, p.clone()),
        Komut::Kaldir { paketler, .. } => (Eylem::Kaldir, paketler.clone()),
        Komut::Yukselt(p) => (Eylem::Yukselt, p.clone()),
        Komut::TumunuYukselt => (Eylem::TumunuYukselt, Vec::new()),
        Komut::Deb(y) => (Eylem::Kur, vec![y.display().to_string()]),
        Komut::Yenile => return None,
    })
}

fn calistir(k: &Komut, deneme: bool) -> Result<(), String> {
    kilidi_bekle(deneme)?;
    let ep = eylem_ve_paketler(k);
    // Koruma: önce plan.
    if let Some((e, p)) = &ep {
        let plan = apt::simule(e, p)?;
        let kurulu = deb822::kurulu_paketler("/var/lib/dpkg/status");
        match koruma::degerlendir(&plan, &kurulu) {
            Karar::Temiz => {}
            Karar::Engel(t) => return Err(trf("Temel sistem paketleri kaldırılacağı için işlem engellendi: {}", &[&t.join(", ")])),
            Karar::Onay(korunan, n) => {
                let onayli = matches!(k, Komut::Kaldir { onayli: true, .. });
                if !onayli {
                    let ne = if korunan.is_empty() { trf("{} paket kaldırılacak", &[&n]) } else { trf("korunan paketler kaldırılacak: {}", &[&korunan.join(", ")]) };
                    return Err(trf("Onay gerekiyor: {}.", &[&ne]));
                }
            }
        }
        if deneme {
            return sahte_ilerleme(&plan);
        }
    } else if deneme {
        for i in 0..=10 {
            yaz(Olay::Asama(Asama::ListeYenileniyor, i as f32 * 10.0, String::new()));
            std::thread::sleep(Duration::from_millis(150));
        }
        return Ok(());
    }
    let mut argumanlar: Vec<String> = ["-y", "-q", "-o", "APT::Status-Fd=3", "-o", "Dpkg::Use-Pty=0", "-o", "DPkg::Lock::Timeout=60", "-o", "Dpkg::Options::=--force-confdef", "-o", "Dpkg::Options::=--force-confold"]
        .iter()
        .map(|s| s.to_string())
        .collect();
    match &ep {
        Some((e, p)) => argumanlar.extend(apt::argumanlar(e, p)),
        None => argumanlar.push("update".into()),
    }
    apt_get(&argumanlar, ep.is_none())
}

/// dpkg ön yüz kilidi boşalana dek (en çok 3 dk) bekler.
fn kilidi_bekle(deneme: bool) -> Result<(), String> {
    let bas = Instant::now();
    let mut son_bildirim: Option<Instant> = None;
    loop {
        let sahip = if deneme { apt::kilit_sahibi() } else { kilit_tutan() };
        let Some((pid, ad)) = sahip else { return Ok(()) };
        if bas.elapsed() > Duration::from_secs(180) {
            return Err(trf("Paket sistemi 3 dakikadır kilitli ({}, süreç {}). Sonra yeniden deneyin.", &[&ad, &pid]));
        }
        if son_bildirim.is_none_or(|t| t.elapsed() > Duration::from_secs(2)) {
            yaz(Olay::Kilit(pid, ad));
            son_bildirim = Some(Instant::now());
        }
        std::thread::sleep(Duration::from_millis(500));
    }
}

/// fcntl(F_GETLK) ile kilitleri tutan süreç (kök olarak açılabilir).
fn kilit_tutan() -> Option<(u32, String)> {
    for yol in apt::KILITLER {
        let Ok(f) = std::fs::OpenOptions::new().read(true).write(true).open(yol) else { continue };
        let mut fl: libc::flock = unsafe { std::mem::zeroed() };
        fl.l_type = libc::F_WRLCK as libc::c_short;
        fl.l_whence = libc::SEEK_SET as libc::c_short;
        let r = unsafe { libc::fcntl(std::os::fd::AsRawFd::as_raw_fd(&f), libc::F_GETLK, &mut fl) };
        if r == 0 && fl.l_type != libc::F_UNLCK as libc::c_short {
            let pid = fl.l_pid as u32;
            let ad = std::fs::read_to_string(format!("/proc/{pid}/comm")).unwrap_or_default().trim().to_string();
            return Some((pid, ad));
        }
    }
    None
}

fn apt_get(argumanlar: &[String], liste: bool) -> Result<(), String> {
    let mut fd = [0 as RawFd; 2];
    if unsafe { libc::pipe2(fd.as_mut_ptr(), libc::O_CLOEXEC) } != 0 {
        return Err(tr("Boru açılamadı").into());
    }
    let (oku_fd, yaz_fd) = (fd[0], fd[1]);
    let mut c = Command::new("apt-get");
    apt::apt_ortami(&mut c).args(argumanlar).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    unsafe {
        c.pre_exec(move || {
            if yaz_fd == 3 {
                // dup2 aynı fd'de CLOEXEC'i kaldırmaz.
                libc::fcntl(3, libc::F_SETFD, 0);
            } else if libc::dup2(yaz_fd, 3) < 0 {
                return Err(std::io::Error::last_os_error());
            }
            Ok(())
        });
    }
    let mut surec = c.spawn().map_err(|e| trf("apt-get çalıştırılamadı: {}", &[&e]))?;
    unsafe { libc::close(yaz_fd) };
    let mut out = surec.stdout.take().unwrap();
    let mut err = surec.stderr.take().unwrap();
    let o1 = std::thread::spawn(move || {
        let mut s = String::new();
        let _ = out.read_to_string(&mut s);
        s
    });
    let o2 = std::thread::spawn(move || {
        let mut s = String::new();
        let _ = err.read_to_string(&mut s);
        s
    });
    let durum_borusu = unsafe { std::fs::File::from_raw_fd(oku_fd) };
    let mut dpkg_hatalari = Vec::new();
    for satir in BufReader::new(durum_borusu).lines() {
        let Ok(satir) = satir else { break };
        match durum_satiri(&satir, liste) {
            Some(Olay::Hata(m)) => dpkg_hatalari.push(m),
            Some(o) => yaz(o),
            None => {}
        }
    }
    let st = surec.wait().map_err(|e| e.to_string())?;
    let cikti = format!("{}\n{}\n{}", o1.join().unwrap_or_default(), o2.join().unwrap_or_default(), dpkg_hatalari.join("\n"));
    if st.success() {
        Ok(())
    } else {
        Err(apt::hata_metni(&cikti))
    }
}

fn sahte_ilerleme(plan: &apt::Plan) -> Result<(), String> {
    let indir: Vec<&str> = plan.indirilecek().collect();
    if !indir.is_empty() {
        for i in 0..=20 {
            yaz(Olay::Asama(Asama::Indiriliyor, i as f32 * 5.0, format!("{} dosya", indir.len())));
            std::thread::sleep(Duration::from_millis(120));
        }
    }
    let n = (indir.len() + plan.kaldirilacak.len()).max(1) as f32;
    let mut i = 0.0;
    for (ad, _) in &plan.kaldirilacak {
        yaz(Olay::Asama(Asama::Kaldiriliyor, i / n * 100.0, ad.clone()));
        i += 1.0;
        std::thread::sleep(Duration::from_millis(200));
    }
    for ad in &indir {
        yaz(Olay::Asama(Asama::Aciliyor, i / n * 100.0, ad.to_string()));
        std::thread::sleep(Duration::from_millis(150));
        yaz(Olay::Asama(Asama::Yapilandiriliyor, (i + 0.5) / n * 100.0, ad.to_string()));
        std::thread::sleep(Duration::from_millis(150));
        i += 1.0;
    }
    Ok(())
}
