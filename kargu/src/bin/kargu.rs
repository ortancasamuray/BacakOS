//! kargu — ayrıcalıksız istemci: olay akışı + masaüstü bildirimi, port
//! tablosu, eylemler, çevrimdışı dosya tarama, sertlik denetimi.

use kargu::ayar::{Ayar, VARSAYILAN_YOL};
use kargu::ipc;
use kargu::kural;
use kargu::olay::Onem;
use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Write};
use std::time::{Duration, Instant};

const YARDIM: &str = "\
kargu — Kargu koruma kalkanı istemcisi

KULLANIM
  kargu izle [--bildirim] [--esik orta]   canlı olay akışı (+ masaüstü bildirimi)
  kargu olaylar [N]                       son N olay (varsayılan 20)
  kargu portlar [--hepsi]                 dinleyen portlar (--hepsi: bağlantılar da)
  kargu durum                             servis, YZ ve sayaçlar
  kargu eylem <eylem> <hedef>             ör. sureci_sonlandir 4242
                                          cihazi_engelle 1-2 | cihaza_izin_ver 1-2
                                          karantina /tmp/x.sh
                                          izin_listesine_ekle \"cihaz 046d:c52b:*\"
  kargu tara <dosya> [--yz]               dosyayı çevrimdışı tara (--yz: Ollama'ya da sor)
  kargu sertlik                           sysctl sertlik denetimi
  sudo kargu sertlestir                   önerilen sysctl profilini uygula (kalıcı)

Olay akışı için kullanıcının 'kargu' grubunda olması gerekir:
  sudo adduser $USER kargu   (sonra oturumu kapatıp açın)";

struct Renk(bool);
impl Renk {
    fn onem(&self, o: Onem) -> &'static str {
        if !self.0 {
            return "";
        }
        match o {
            Onem::Kritik => "\x1b[1;37;41m",
            Onem::Yuksek => "\x1b[1;31m",
            Onem::Orta => "\x1b[1;33m",
            Onem::Dusuk => "\x1b[36m",
            Onem::Bilgi => "\x1b[2m",
        }
    }
    fn sifir(&self) -> &'static str {
        if self.0 {
            "\x1b[0m"
        } else {
            ""
        }
    }
    fn soluk(&self) -> &'static str {
        if self.0 {
            "\x1b[2m"
        } else {
            ""
        }
    }
}

fn ayar() -> Ayar {
    let yol = std::env::var("KARGU_AYAR").unwrap_or_else(|_| VARSAYILAN_YOL.into());
    Ayar::oku(&yol).unwrap_or_else(|e| {
        eprintln!("kargu: {e} — varsayılanlar kullanılıyor");
        Ayar::default()
    })
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let a = |i: usize| args.get(i).map(String::as_str);
    // `kargu portlar | head` boru kapanınca sessizce çıksın (panik değil).
    unsafe { libc::signal(libc::SIGPIPE, libc::SIG_DFL) };
    let renk = Renk(unsafe { libc::isatty(1) } == 1);
    let ayar = ayar();
    let kod = match a(0) {
        Some("izle") => izle(&ayar, &args[1..], &renk),
        Some("olaylar") => olaylar(&ayar, a(1).and_then(|s| s.parse().ok()).unwrap_or(20), &renk),
        Some("portlar") => portlar(&ayar, args.iter().any(|x| x == "--hepsi")),
        Some("durum") => durum(&ayar),
        Some("eylem") => match (a(1), a(2)) {
            (Some(e), Some(_)) => eylem(&ayar, e, &args[2..].join(" ")),
            _ => hata("kullanım: kargu eylem <eylem> <hedef>"),
        },
        Some("tara") => match a(1) {
            Some(d) => tara(&ayar, d, args.iter().any(|x| x == "--yz"), &renk),
            None => hata("kullanım: kargu tara <dosya> [--yz]"),
        },
        Some("sertlik") if a(1) == Some("--dosya") => {
            print!("{}", kargu::sertlik::sysctl_dosyasi());
            0
        }
        Some("sertlik") => sertlik(),
        Some("sertlestir") => sertlestir(),
        Some("-h") | Some("--help") | Some("yardim") | Some("yardım") | None => {
            println!("{YARDIM}");
            0
        }
        Some(x) => hata(&format!("bilinmeyen komut '{x}'\n\n{YARDIM}")),
    };
    std::process::exit(kod);
}

fn hata(m: &str) -> i32 {
    eprintln!("kargu: {m}");
    1
}

fn str_al<'a>(v: &'a Value, yol: &str) -> &'a str {
    v.pointer(yol).and_then(Value::as_str).unwrap_or("")
}

/// Bir olay/güncelleme kaydını yazdırır; döndürdüğü önem bildirim içindir.
fn kayit_yazdir(k: &Value, r: &Renk) -> Option<(Onem, String, String)> {
    match str_al(k, "/tur") {
        "olay" | "guncelleme" => {
            let d = &k["degerlendirme"];
            let onem = Onem::addan(str_al(d, "/onem")).unwrap_or(Onem::Bilgi);
            let skor = d["skor"].as_u64().unwrap_or(0);
            let kaynak = if str_al(d, "/kaynak") == "yz" {
                format!("YZ {} · {} ms", str_al(d, "/model"), d["sure_ms"].as_u64().unwrap_or(0))
            } else {
                "kural".into()
            };
            let id = k.pointer("/olay/id").and_then(Value::as_u64).unwrap_or(0);
            let zaman = k.pointer("/olay/zaman_ms").and_then(Value::as_u64).unwrap_or(0);
            let saat = saat_metni(zaman);
            let guncel = if str_al(k, "/tur") == "guncelleme" { " ↻ YZ açıklaması" } else { "" };
            println!(
                "{}{saat} [{} {skor}]{} #{id} {}{guncel}  {}({kaynak}){}",
                r.onem(onem),
                onem.ad().replace('i', "İ").to_uppercase(),
                r.sifir(),
                str_al(d, "/ozet"),
                r.soluk(),
                r.sifir()
            );
            println!("    Neden: {}", str_al(d, "/neden"));
            for ad in d["adimlar"].as_array().into_iter().flatten() {
                let hedef = str_al(ad, "/hedef");
                let komut = if hedef.is_empty() || str_al(ad, "/eylem") == "incele" {
                    String::new()
                } else {
                    format!("  {}→ kargu eylem {} {}{}", r.soluk(), str_al(ad, "/eylem"), kabuk_tirnak(hedef), r.sifir())
                };
                println!("    • {}{komut}", str_al(ad, "/aciklama"));
            }
            Some((onem, format!("Kargu: {} ({skor})", onem.ad()), str_al(d, "/ozet").to_string()))
        }
        "ozet" => {
            println!("{}{}{}", r.soluk(), str_al(k, "/metin"), r.sifir());
            None
        }
        "tamam" => {
            println!("{}{}{}", r.soluk(), str_al(k, "/mesaj"), r.sifir());
            None
        }
        "hata" => {
            eprintln!("kargu: {}", str_al(k, "/mesaj"));
            None
        }
        _ => None,
    }
}

fn kabuk_tirnak(s: &str) -> String {
    if s.chars().all(|c| c.is_ascii_alphanumeric() || "-_./:".contains(c)) {
        s.to_string()
    } else {
        format!("'{}'", s.replace('\'', "'\\''"))
    }
}

fn saat_metni(ms: u64) -> String {
    let mut t = (ms / 1000) as libc::time_t;
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    unsafe { libc::localtime_r(&mut t, &mut tm) };
    format!("{:02}:{:02}:{:02}", tm.tm_hour, tm.tm_min, tm.tm_sec)
}

fn izle(ayar: &Ayar, args: &[String], r: &Renk) -> i32 {
    let bildirim = args.iter().any(|x| x == "--bildirim");
    let esik = args
        .iter()
        .position(|x| x == "--esik")
        .and_then(|i| args.get(i + 1))
        .and_then(|s| Onem::addan(s))
        .unwrap_or(Onem::Orta);
    let mut bekleme = 1u64;
    loop {
        match ipc::baglan(&ayar.soket) {
            Ok(mut s) => {
                bekleme = 1;
                if writeln!(s, "{}", json!({"istek": "abone"})).is_err() {
                    continue;
                }
                // Her olay kimliği için bildirilen en yüksek önem (YZ güncellemesi
                // aynı önemle ikinci bildirim üretmesin).
                let mut bildirilen: std::collections::HashMap<u64, Onem> = Default::default();
                for satir in BufReader::new(s).lines() {
                    let Ok(satir) = satir else { break };
                    let Ok(k) = serde_json::from_str::<Value>(&satir) else { continue };
                    if str_al(&k, "/tur") == "hata" {
                        kayit_yazdir(&k, r);
                        return 77;
                    }
                    if let Some((onem, baslik, govde)) = kayit_yazdir(&k, r) {
                        let id = k.pointer("/olay/id").and_then(Value::as_u64).unwrap_or(0);
                        let onceki = bildirilen.get(&id).copied();
                        if bildirim && onem >= esik && onceki.is_none_or(|o| onem > o) {
                            bildir(onem, &baslik, &govde);
                            bildirilen.insert(id, onem);
                            if bildirilen.len() > 2000 {
                                bildirilen.clear();
                            }
                        }
                    }
                }
                eprintln!("kargu: bağlantı koptu, yeniden bağlanılıyor…");
            }
            Err(e) if e.kind() == std::io::ErrorKind::PermissionDenied => {
                eprintln!("kargu: {}: {e} — 'kargu' grubuna katılın: sudo adduser $USER kargu", ayar.soket);
                return 77;
            }
            Err(e) => {
                if bekleme == 1 {
                    eprintln!("kargu: {}: {e} — kargud bekleniyor", ayar.soket);
                }
                if bildirim && bekleme == 4 {
                    bildir(Onem::Yuksek, "Kargu: koruma kapalı", "kargud servisine ulaşılamıyor");
                }
                bekleme = (bekleme * 2).min(30);
                std::thread::sleep(Duration::from_secs(bekleme));
            }
        }
    }
}

/// Önce BacakOS compositor bildirimi (bacak-ipc), olmazsa notify-send.
fn bildir(onem: Onem, baslik: &str, govde: &str) {
    if bacak_bildir(baslik, govde) {
        return;
    }
    let aciliyet = match onem {
        Onem::Kritik | Onem::Yuksek => "critical",
        Onem::Orta => "normal",
        _ => "low",
    };
    let _ = std::process::Command::new("notify-send")
        .args(["-a", "Kargu", "-u", aciliyet, "-i", "security-high", baslik, govde])
        .status();
}

fn bacak_bildir(baslik: &str, govde: &str) -> bool {
    use std::os::unix::net::UnixStream;
    let yol = std::env::var_os("BACAK_IPC").filter(|p| !p.is_empty()).map(std::path::PathBuf::from).or_else(|| {
        let rt = std::env::var_os("XDG_RUNTIME_DIR")?;
        std::fs::read_dir(rt).ok()?.flatten().map(|e| e.path()).find(|p| {
            p.file_name().and_then(|f| f.to_str()).is_some_and(|f| f.starts_with("bacak-ipc-") && f.ends_with(".sock"))
        })
    });
    let Some(yol) = yol else { return false };
    let Ok(mut s) = UnixStream::connect(&yol) else { return false };
    s.set_read_timeout(Some(Duration::from_secs(1))).ok();
    if writeln!(s, "{}", json!({"id": 1, "istek": "bildirim", "baslik": baslik, "ayrinti": govde})).is_err() {
        return false;
    }
    let mut satir = String::new();
    BufReader::new(s).read_line(&mut satir).is_ok() && !satir.contains("\"hata\"")
}

fn olaylar(ayar: &Ayar, n: u64, r: &Renk) -> i32 {
    match ipc::istek(&ayar.soket, json!({"istek": "son_olaylar", "adet": n})) {
        Ok(v) => {
            for k in v["liste"].as_array().into_iter().flatten() {
                kayit_yazdir(k, r);
            }
            if v["tur"] == "hata" {
                kayit_yazdir(&v, r);
                return 1;
            }
            0
        }
        Err(e) => hata(&e),
    }
}

fn portlar(ayar: &Ayar, hepsi: bool) -> i32 {
    let liste: Vec<Value> = match ipc::istek(&ayar.soket, json!({"istek": "portlar"})) {
        Ok(v) if v["tur"] == "portlar" => v["liste"].as_array().cloned().unwrap_or_default(),
        sonuc => {
            if let Ok(v) = &sonuc {
                eprintln!("kargu: {}", str_al(v, "/mesaj"));
            }
            eprintln!("kargu: kargud'a ulaşılamadı; yerel tarama (root değilseniz başka kullanıcıların süreçleri görünmez)");
            kargu::portlar::tablo().iter().map(|k| k.json()).collect()
        }
    };
    println!("{:<5} {:<15} {:<28} {:<24} {:>7}  {:<10} {}", "PROTO", "DURUM", "YEREL", "UZAK", "PID", "KULLANICI", "SÜREÇ (yol · komut)");
    let mut satirlar: Vec<&Value> = liste.iter().filter(|k| hepsi || k["dinliyor"].as_bool() == Some(true)).collect();
    satirlar.sort_by_key(|k| (k["dinliyor"].as_bool() != Some(true), str_al(k, "/proto").to_string(), port_no(str_al(k, "/yerel"))));
    for k in satirlar {
        let s = &k["surec"];
        let pid = s["pid"].as_i64().map(|p| p.to_string()).unwrap_or_else(|| "-".into());
        let mut komut = str_al(s, "/komut").to_string();
        kargu::proc::kirp(&mut komut, 60);
        let surec = if s.is_null() { "?".to_string() } else { format!("{} · {}", str_al(s, "/yol"), komut) };
        println!(
            "{:<5} {:<15} {:<28} {:<24} {:>7}  {:<10} {}",
            str_al(k, "/proto"),
            str_al(k, "/durum"),
            str_al(k, "/yerel"),
            if k["dinliyor"].as_bool() == Some(true) { "-" } else { str_al(k, "/uzak") },
            pid,
            str_al(k, "/kullanici"),
            surec
        );
    }
    0
}

fn port_no(adres: &str) -> u32 {
    adres.rsplit(':').next().and_then(|p| p.parse().ok()).unwrap_or(0)
}

fn durum(ayar: &Ayar) -> i32 {
    match ipc::istek(&ayar.soket, json!({"istek": "durum"})) {
        Ok(v) => {
            println!("{}", serde_json::to_string_pretty(&v).unwrap_or_default());
            0
        }
        Err(e) => hata(&e),
    }
}

fn eylem(ayar: &Ayar, e: &str, hedef: &str) -> i32 {
    if kural::EylemTuru::koddan(e).is_none() {
        let gecerli: Vec<_> = kural::EylemTuru::HEPSI.iter().map(|x| x.kod()).collect();
        return hata(&format!("bilinmeyen eylem '{e}' (geçerli: {})", gecerli.join(", ")));
    }
    match ipc::istek(&ayar.soket, json!({"istek": "eylem", "eylem": e, "hedef": hedef})) {
        Ok(v) => {
            let ok = v["tur"] == "tamam";
            if ok {
                println!("{}", str_al(&v, "/mesaj"));
            } else {
                eprintln!("kargu: {}", str_al(&v, "/mesaj"));
            }
            i32::from(!ok)
        }
        Err(e) => hata(&e),
    }
}

fn tara(ayar: &Ayar, dosya: &str, yz: bool, r: &Renk) -> i32 {
    let yol = std::fs::canonicalize(dosya).map(|p| p.to_string_lossy().into_owned()).unwrap_or_else(|_| dosya.to_string());
    let onbellek = Default::default();
    let indirme = kargu::proc::indirme_dizininde_mi(&yol);
    let Some(o) = kargu::dosya::dosya_olayi(&yol, indirme, &onbellek).or_else(|| {
        // İlgisiz tür bile olsa içeriği tara (elle istendi).
        let mut f = std::fs::File::open(&yol).ok()?;
        let rap = kargu::tara::rapor(&yol, &mut f).ok()?;
        Some(
            kargu::olay::Olay::yeni(kargu::olay::Tur::TehlikeliDosya, yol.clone(), "elle tarama", json!({"yol": yol, "boy": rap.boy}))
                .isaretler(rap.isaretler),
        )
    }) else {
        return hata(&format!("{dosya} okunamadı"));
    };
    let k = kural::degerlendir(&o);
    println!("İşaretler: {}", if o.isaretler.is_empty() { "-".into() } else { o.isaretler.join(", ") });
    kayit_yazdir(&kargu::analiz::kayit_json("olay", &o, &k), r);
    if yz {
        let mut i = kargu::yz::YzIstemci::yeni(ayar);
        let t = Instant::now();
        println!("{}YZ'ye soruluyor ({} @ {}, en çok {} ms)…{}", r.soluk(), ayar.yz_model, ayar.yz_adres, ayar.yz_zaman_asimi_ms, r.sifir());
        match i.degerlendir(&o, &k) {
            Ok(d) => {
                kayit_yazdir(&kargu::analiz::kayit_json("guncelleme", &o, &d), r);
            }
            Err(e) => println!(
                "YZ kullanılamadı ({e}, {} ms) → kural motorunun yukarıdaki sonucu geçerli.",
                t.elapsed().as_millis()
            ),
        }
    }
    i32::from(k.onem >= Onem::Yuksek) * 3
}

fn sertlik() -> i32 {
    let b = kargu::sertlik::denetle();
    let mut kotu = 0;
    for x in &b {
        let d = x.deger.map(|d| d.to_string()).unwrap_or_else(|| "yok".into());
        let isaret = if x.uygun { "✔" } else { "✘" };
        if !x.uygun {
            kotu += 1;
        }
        println!("{isaret} {:<42} {:>4} (önerilen {:>3})  {}", x.anahtar, d, x.onerilen, x.aciklama);
    }
    println!("\n{} / {} ayar uygun.{}", b.len() - kotu, b.len(), if kotu > 0 { " Uygulamak için: sudo kargu sertlestir" } else { "" });
    i32::from(kotu > 0)
}

fn sertlestir() -> i32 {
    if unsafe { libc::geteuid() } != 0 {
        return hata("root gerekli: sudo kargu sertlestir");
    }
    let mut hata_var = false;
    for (k, r) in kargu::sertlik::uygula("/etc/sysctl.d/99-kargu.conf") {
        match r {
            Ok(()) => println!("✔ {k}"),
            Err(e) => {
                hata_var = true;
                println!("✘ {k}: {e}")
            }
        }
    }
    i32::from(hata_var)
}
