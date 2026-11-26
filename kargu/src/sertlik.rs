//! Sertlik denetimi: sysctl profili, çekirdek modülü listesi, kalkanın
//! kendi dosyalarının bütünlüğü. Kargud yalnız DENETLER (ProtectKernelTunables);
//! uygulamak için `sudo kargu sertlestir`.

use crate::olay::{Olay, Tur};
use serde_json::json;
use std::collections::{HashMap, HashSet};

#[derive(Clone, Copy, Debug)]
pub enum Kosul {
    Esit(i64),
    EnAz(i64),
}

pub struct Ayar1 {
    pub anahtar: &'static str,
    pub kosul: Kosul,
    /// `sertlestir`in yazacağı değer.
    pub onerilen: i64,
    pub aciklama: &'static str,
}

/// Bilinçli olarak DIŞARIDA bırakılanlar: `kernel.unprivileged_userns_clone=0`
/// (Chromium/Firefox kum havuzunu bozar), `kernel.modules_disabled=1`
/// (geri alınamaz, sürücü yüklemeyi kırar), `kernel.io_uring_disabled`
/// (bazı uygulamaları bozar). README'de anlatılır.
pub const PROFIL: &[Ayar1] = &[
    Ayar1 { anahtar: "kernel.kptr_restrict", kosul: Kosul::EnAz(1), onerilen: 2, aciklama: "çekirdek adreslerini gizler (KASLR atlatmayı zorlaştırır)" },
    Ayar1 { anahtar: "kernel.dmesg_restrict", kosul: Kosul::Esit(1), onerilen: 1, aciklama: "dmesg'i yalnız root okur" },
    Ayar1 { anahtar: "kernel.unprivileged_bpf_disabled", kosul: Kosul::EnAz(1), onerilen: 2, aciklama: "ayrıcalıksız eBPF kapalı (çok sayıda çekirdek açığının giriş yolu)" },
    Ayar1 { anahtar: "net.core.bpf_jit_harden", kosul: Kosul::Esit(2), onerilen: 2, aciklama: "BPF JIT sertleştirme (JIT spraying)" },
    Ayar1 { anahtar: "kernel.yama.ptrace_scope", kosul: Kosul::EnAz(1), onerilen: 1, aciklama: "süreçler yalnız kendi çocuklarını ptrace edebilir" },
    Ayar1 { anahtar: "kernel.randomize_va_space", kosul: Kosul::Esit(2), onerilen: 2, aciklama: "tam ASLR" },
    Ayar1 { anahtar: "kernel.perf_event_paranoid", kosul: Kosul::EnAz(2), onerilen: 3, aciklama: "perf olaylarını ayrıcalıksızlara kapatır" },
    Ayar1 { anahtar: "kernel.kexec_load_disabled", kosul: Kosul::Esit(1), onerilen: 1, aciklama: "çalışırken başka çekirdek yüklenemez (yeniden başlatana dek geri alınamaz)" },
    Ayar1 { anahtar: "dev.tty.ldisc_autoload", kosul: Kosul::Esit(0), onerilen: 0, aciklama: "tty hat disiplini modüllerinin otomatik yüklenmesini kapatır" },
    Ayar1 { anahtar: "fs.protected_symlinks", kosul: Kosul::Esit(1), onerilen: 1, aciklama: "yapışkan dizinlerde sembolik bağ saldırılarına karşı" },
    Ayar1 { anahtar: "fs.protected_hardlinks", kosul: Kosul::Esit(1), onerilen: 1, aciklama: "sabit bağ saldırılarına karşı" },
    Ayar1 { anahtar: "fs.protected_fifos", kosul: Kosul::EnAz(1), onerilen: 2, aciklama: "/tmp FIFO saldırılarına karşı" },
    Ayar1 { anahtar: "fs.protected_regular", kosul: Kosul::EnAz(2), onerilen: 2, aciklama: "/tmp dosya ele geçirme saldırılarına karşı" },
    Ayar1 { anahtar: "fs.suid_dumpable", kosul: Kosul::Esit(0), onerilen: 0, aciklama: "setuid programlar bellek dökümü bırakmaz" },
    Ayar1 { anahtar: "net.ipv4.tcp_syncookies", kosul: Kosul::Esit(1), onerilen: 1, aciklama: "SYN taşkınına karşı" },
    Ayar1 { anahtar: "net.ipv4.conf.all.rp_filter", kosul: Kosul::EnAz(1), onerilen: 1, aciklama: "sahte kaynak adresli paketleri düşürür" },
    Ayar1 { anahtar: "net.ipv4.conf.all.accept_redirects", kosul: Kosul::Esit(0), onerilen: 0, aciklama: "ICMP yönlendirmeleriyle trafik saptırmaya karşı" },
    Ayar1 { anahtar: "net.ipv4.conf.default.accept_redirects", kosul: Kosul::Esit(0), onerilen: 0, aciklama: "ICMP yönlendirmeleri (yeni arayüzler)" },
    Ayar1 { anahtar: "net.ipv6.conf.all.accept_redirects", kosul: Kosul::Esit(0), onerilen: 0, aciklama: "IPv6 ICMP yönlendirmeleri" },
    Ayar1 { anahtar: "net.ipv4.conf.all.send_redirects", kosul: Kosul::Esit(0), onerilen: 0, aciklama: "yönlendirici değilse ICMP yönlendirmesi göndermez" },
    Ayar1 { anahtar: "net.ipv4.conf.all.accept_source_route", kosul: Kosul::Esit(0), onerilen: 0, aciklama: "kaynak yönlendirmeli paketleri reddeder" },
    Ayar1 { anahtar: "net.ipv4.icmp_echo_ignore_broadcasts", kosul: Kosul::Esit(1), onerilen: 1, aciklama: "smurf saldırılarına karşı" },
    Ayar1 { anahtar: "net.ipv4.conf.all.log_martians", kosul: Kosul::Esit(1), onerilen: 1, aciklama: "olanaksız adresli paketleri günlüğe yazar" },
];

fn yol(anahtar: &str) -> String {
    format!("/proc/sys/{}", anahtar.replace('.', "/"))
}

pub fn oku(anahtar: &str) -> Option<i64> {
    std::fs::read_to_string(yol(anahtar)).ok()?.split_whitespace().next()?.parse().ok()
}

pub fn uygun_mu(k: Kosul, d: i64) -> bool {
    match k {
        Kosul::Esit(x) => d == x,
        Kosul::EnAz(x) => d >= x,
    }
}

#[derive(Debug, Clone)]
pub struct Bulgu {
    pub anahtar: &'static str,
    pub deger: Option<i64>,
    pub uygun: bool,
    pub onerilen: i64,
    pub aciklama: &'static str,
}

pub fn denetle() -> Vec<Bulgu> {
    PROFIL
        .iter()
        .map(|a| {
            let d = oku(a.anahtar);
            Bulgu {
                anahtar: a.anahtar,
                deger: d,
                // Çekirdekte olmayan ayar (ör. Yama yok) uygun sayılmaz ama raporlanır.
                uygun: d.is_some_and(|d| uygun_mu(a.kosul, d)),
                onerilen: a.onerilen,
                aciklama: a.aciklama,
            }
        })
        .collect()
}

/// sysctl.d dosyası metni.
pub fn sysctl_dosyasi() -> String {
    let mut s = String::from("# Kargu sertlik profili — kargu sertlestir tarafından yazıldı.\n# Ayrıntı: /usr/share/doc/kargu/README.md\n\n");
    for a in PROFIL {
        s.push_str(&format!("# {}\n{} = {}\n", a.aciklama, a.anahtar, a.onerilen));
    }
    s
}

/// Uygunsuz ayarları şimdi yazar ve kalıcı dosyayı kurar (root).
pub fn uygula(sysctl_d: &str) -> Vec<(String, Result<(), String>)> {
    let mut sonuc = Vec::new();
    for a in PROFIL {
        let Some(d) = oku(a.anahtar) else { continue };
        if uygun_mu(a.kosul, d) {
            continue;
        }
        let r = std::fs::write(yol(a.anahtar), a.onerilen.to_string()).map_err(|e| e.to_string());
        sonuc.push((a.anahtar.to_string(), r));
    }
    let r = std::fs::write(sysctl_d, sysctl_dosyasi()).map_err(|e| e.to_string());
    sonuc.push((sysctl_d.to_string(), r));
    sonuc
}

/// Periyodik denetçi: sysctl sapması, yeni çekirdek modülleri, ld.so.preload,
/// kalkan dosyalarının bütünlüğü.
pub struct SertlikIzleyici {
    gonder: std::sync::mpsc::Sender<Olay>,
    onceki: HashMap<&'static str, Option<i64>>,
    moduller: HashSet<String>,
    butunluk: HashMap<String, String>,
}

pub const KORUNAN_DOSYALAR: &[&str] = &[
    "/usr/sbin/kargud",
    "/usr/bin/kargu",
    "/lib/systemd/system/kargud.service",
    "/etc/kargu/kargu.conf",
];

impl SertlikIzleyici {
    pub fn yeni(gonder: std::sync::mpsc::Sender<Olay>) -> Self {
        SertlikIzleyici { gonder, onceki: HashMap::new(), moduller: moduller(), butunluk: HashMap::new() }
    }

    pub fn calis(mut self) {
        // Açılış raporu: tek olay, uygunsuz ayarların listesi.
        let bulgular = denetle();
        let kotu: Vec<_> = bulgular.iter().filter(|b| !b.uygun).collect();
        if !kotu.is_empty() {
            let _ = self.gonder.send(Olay::yeni(
                Tur::SertlikSapmasi,
                "acilis",
                format!("{} sertlik ayarı önerilenin altında", kotu.len()),
                json!({"ayarlar": kotu.iter().map(|b| json!({"anahtar": b.anahtar, "deger": b.deger, "onerilen": b.onerilen, "aciklama": b.aciklama})).collect::<Vec<_>>()}),
            ));
        }
        for b in &bulgular {
            self.onceki.insert(b.anahtar, b.deger);
        }
        for d in KORUNAN_DOSYALAR {
            if let Ok(v) = std::fs::read(d) {
                self.butunluk.insert(d.to_string(), crate::sha256::ozet(&v));
            }
        }
        let mut sayac = 0u64;
        loop {
            std::thread::sleep(std::time::Duration::from_secs(5));
            sayac += 1;
            self.modul_kontrol();
            if sayac % 12 == 0 {
                self.sysctl_kontrol();
                self.butunluk_kontrol();
            }
        }
    }

    fn modul_kontrol(&mut self) {
        let simdi = moduller();
        for m in simdi.difference(&self.moduller) {
            let bilgi = std::fs::read_to_string(format!("/sys/module/{m}/taint")).unwrap_or_default();
            let mut o = Olay::yeni(
                Tur::CekirdekModulu,
                format!("modul {m}"),
                format!("Çekirdek modülü yüklendi: {m}"),
                json!({"modul": m, "taint": bilgi.trim(), "cekirdek_kirli": std::fs::read_to_string("/proc/sys/kernel/tainted").unwrap_or_default().trim()}),
            );
            // İmzasız/ağaç dışı modül: taint "O" (out-of-tree) ya da "E" (imzasız).
            if bilgi.contains('E') || bilgi.contains('O') {
                o = o.isaret("gizlenmis");
            }
            let _ = self.gonder.send(o);
        }
        self.moduller = simdi;
    }

    fn sysctl_kontrol(&mut self) {
        for a in PROFIL {
            let d = oku(a.anahtar);
            let eski = self.onceki.insert(a.anahtar, d).flatten();
            if let (Some(e), Some(y)) = (eski, d) {
                if e != y && uygun_mu(a.kosul, e) && !uygun_mu(a.kosul, y) {
                    let _ = self.gonder.send(
                        Olay::yeni(
                            Tur::SertlikSapmasi,
                            a.anahtar,
                            format!("{} {e} → {y}", a.anahtar),
                            json!({"anahtar": a.anahtar, "eski": e, "yeni": y, "onerilen": a.onerilen, "aciklama": a.aciklama}),
                        )
                        .isaret("sertlik_gerilemesi"),
                    );
                }
            }
        }
    }

    fn butunluk_kontrol(&mut self) {
        for (d, eski) in self.butunluk.iter_mut() {
            let yeni = std::fs::read(&*d).map(|v| crate::sha256::ozet(&v)).unwrap_or_else(|_| "silindi".into());
            if &yeni != eski {
                let _ = self.gonder.send(
                    Olay::yeni(Tur::KalkanDurumu, format!("butunluk {d}"), format!("Kargu dosyası değişti: {d}"), json!({"yol": d, "eski": eski, "yeni": yeni}))
                        .isaret("butunluk"),
                );
                *eski = yeni;
            }
        }
    }
}

pub fn moduller() -> HashSet<String> {
    std::fs::read_to_string("/proc/modules")
        .unwrap_or_default()
        .lines()
        .filter_map(|s| s.split_whitespace().next().map(str::to_string))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kosullar_ve_dosya() {
        assert!(uygun_mu(Kosul::EnAz(1), 2));
        assert!(!uygun_mu(Kosul::Esit(2), 1));
        let s = sysctl_dosyasi();
        assert!(s.contains("kernel.kptr_restrict = 2"));
        assert!(!s.contains("unprivileged_userns_clone"));
        let anahtarlar: HashSet<_> = PROFIL.iter().map(|a| a.anahtar).collect();
        assert_eq!(anahtarlar.len(), PROFIL.len());
    }
}
