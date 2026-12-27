//! İndirme/kurulum kuyruğu: işler sırayla tek bir arka plan iş parçacığında
//! yürür, arayüz olaylarla bilgilendirilir ve hiç bloklanmaz.
//!
//! APT işleri için `pkexec kume-yardimci` bir kez başlatılır, kuyruk
//! boşalana dek açık kalır (tek parola sorusu); boşalınca kapatılır, kök
//! yetkili süreç ortada kalmaz.

use bacak_sdk::dil::{tr, trf};
use std::collections::VecDeque;
use std::io::{BufRead, BufReader, Read, Write};
use std::path::PathBuf;
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use crate::protokol::{Asama, Komut, Olay};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IsTuru {
    Kur,
    Kaldir,
    Guncelle,
    Yenile,
}

impl IsTuru {
    pub fn metin(self) -> &'static str {
        match self {
            IsTuru::Kur => tr("Kurulum"),
            IsTuru::Kaldir => tr("Kaldırma"),
            IsTuru::Guncelle => tr("Güncelleme"),
            IsTuru::Yenile => tr("Liste yenileme"),
        }
    }
}

#[derive(Clone, Debug)]
pub enum Hedef {
    Apt(Komut),
    /// `flatpak` argümanları.
    Flatpak(Vec<String>),
}

#[derive(Clone, Debug)]
pub struct Is {
    pub no: u64,
    /// Arayüzdeki uygulama anahtarı.
    pub anahtar: String,
    pub ad: String,
    pub tur: IsTuru,
    pub hedef: Hedef,
    /// Tahmini indirme boyu (bayt): hız hesabı için.
    pub indirme: u64,
}

#[derive(Clone, Debug)]
pub enum KuyrukOlayi {
    Basladi(u64),
    Ilerleme { no: u64, asama: Asama, yuzde: f32, hiz: f64, metin: String },
    Kilit { no: u64, pid: u32, surec: String },
    Bitti { no: u64, basarili: bool, ileti: String },
}

struct Ortak {
    bekleyen: Mutex<VecDeque<Is>>,
    sinyal: Condvar,
}

pub struct Kuyruk {
    ortak: Arc<Ortak>,
}

impl Kuyruk {
    /// İş parçacığını başlatır; `olay` o iş parçacığından çağrılır.
    pub fn yeni(olay: impl Fn(KuyrukOlayi) + Send + 'static) -> Kuyruk {
        let ortak = Arc::new(Ortak { bekleyen: Mutex::new(VecDeque::new()), sinyal: Condvar::new() });
        let o = ortak.clone();
        std::thread::Builder::new()
            .name("kume-kuyruk".into())
            .spawn(move || isci(o, olay))
            .expect("kuyruk iş parçacığı");
        Kuyruk { ortak }
    }

    pub fn ekle(&self, is: Is) {
        self.ortak.bekleyen.lock().unwrap().push_back(is);
        self.ortak.sinyal.notify_one();
    }

    /// Başlamamış işi kuyruktan çıkarır.
    pub fn iptal(&self, no: u64) -> bool {
        let mut b = self.ortak.bekleyen.lock().unwrap();
        let n = b.len();
        b.retain(|i| i.no != no);
        b.len() != n
    }

    pub fn bekleyenler(&self) -> Vec<Is> {
        self.ortak.bekleyen.lock().unwrap().iter().cloned().collect()
    }
}

/// Yardımcının yolu: geliştirmede KUME_YARDIMCI ile değiştirilebilir.
pub fn yardimci_yolu() -> PathBuf {
    std::env::var_os("KUME_YARDIMCI").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("/usr/libexec/kume/kume-yardimci"))
}

struct Yardimci {
    surec: Child,
    girdi: ChildStdin,
    cikti: BufReader<ChildStdout>,
}

impl Yardimci {
    /// Kip: `None` ortak yardımcı (org.bacakos.kume.yonet); `Some("--yerel")`
    /// tek bir yerel .deb için yetkisi tutulmayan yardımcı
    /// (org.bacakos.kume.yerel); `Some("--yenile")` yalnız paket listelerini
    /// yenileyen, etkin oturumda parolasız yardımcı (org.bacakos.kume.yenile).
    fn baslat(kip: Option<&str>) -> Result<Yardimci, String> {
        let yol = yardimci_yolu();
        // KUME_DENEME=1: yetkisiz deneme kipi (apt-get -s ile sahte ilerleme).
        let deneme = std::env::var_os("KUME_DENEME").is_some();
        let mut c = if deneme {
            let mut c = Command::new(&yol);
            c.args(kip);
            c.arg("--deneme");
            c
        } else {
            let mut c = Command::new("pkexec");
            c.arg(&yol);
            c.args(kip);
            c
        };
        let mut surec = c
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| trf("Yetkili yardımcı başlatılamadı: {}", &[&e]))?;
        // pkexec'in hata satırı nedeni söyler (araç yok / iptal / yetkisiz);
        // çıkış kodu üçünde de 127'dir. Çıktı yine Küme'nin stderr'ine aktarılır.
        let hata_metni = Arc::new(Mutex::new(String::new()));
        {
            let mut err = surec.stderr.take().unwrap();
            let hata_metni = hata_metni.clone();
            std::thread::spawn(move || {
                let mut tampon = [0u8; 1024];
                while let Ok(n) = err.read(&mut tampon) {
                    if n == 0 {
                        break;
                    }
                    let parca = String::from_utf8_lossy(&tampon[..n]);
                    eprint!("{parca}");
                    let mut h = hata_metni.lock().unwrap_or_else(|e| e.into_inner());
                    if h.len() < 4096 {
                        h.push_str(&parca);
                    }
                }
            });
        }
        let girdi = surec.stdin.take().unwrap();
        let mut cikti = BufReader::new(surec.stdout.take().unwrap());
        let mut satir = String::new();
        // pkexec parola penceresini gösterir; yanıt gelene dek bekle.
        loop {
            satir.clear();
            if cikti.read_line(&mut satir).unwrap_or(0) == 0 {
                let kod = surec.wait().ok().and_then(|s| s.code());
                // stderr okuyucusunun son satırı alması için kısa bekleme.
                std::thread::sleep(Duration::from_millis(50));
                let metin = hata_metni.lock().map(|h| h.clone()).unwrap_or_default();
                return Err(yetki_hatasi(kod, &metin));
            }
            if Olay::coz(&satir) == Some(Olay::Hazir) {
                break;
            }
        }
        Ok(Yardimci { surec, girdi, cikti })
    }

    fn kapat(mut self) {
        drop(self.girdi);
        let _ = self.surec.wait();
    }
}

/// pkexec başarısızlığının kullanıcıya iletisi. pkexec araç yokken, pencere
/// iptal edilince ve parola yanlışken hep 127 döndürür; neden hata satırındadır
/// (lxpolkit iptali "Request dismissed" değil "Not authorized" olarak bildirir).
fn yetki_hatasi(kod: Option<i32>, stderr: &str) -> String {
    if stderr.contains("No authentication agent") {
        tr("Yetkilendirme yapılamadı: Polkit kimlik doğrulama aracı çalışmıyor.").into()
    } else if kod == Some(126) || stderr.contains("dismissed") {
        tr("Yetki verilmedi: parola sorusu iptal edildi.").into()
    } else if stderr.contains("Not authorized") {
        tr("Yetki verilmedi: parola sorusu iptal edildi ya da parola doğrulanamadı.").into()
    } else if kod == Some(127) {
        tr("Yetki verilmedi.").into()
    } else {
        tr("Yetkili yardımcı başlatılamadı.").into()
    }
}

/// İndirme hızı (bayt/sn), üstel ortalamayla yumuşatılmış.
struct HizOlcer {
    son: Option<(Instant, f32)>,
    hiz: f64,
}

impl HizOlcer {
    fn olc(&mut self, yuzde: f32, toplam: u64) -> f64 {
        let simdi = Instant::now();
        if let Some((t, y)) = self.son {
            let dt = simdi.duration_since(t).as_secs_f64();
            if dt >= 0.25 {
                let anlik = ((yuzde - y).max(0.0) as f64 / 100.0 * toplam as f64) / dt;
                self.hiz = if self.hiz == 0.0 { anlik } else { self.hiz * 0.7 + anlik * 0.3 };
                self.son = Some((simdi, yuzde));
            }
        } else {
            self.son = Some((simdi, yuzde));
        }
        self.hiz
    }
}

fn isci(o: Arc<Ortak>, olay: impl Fn(KuyrukOlayi)) {
    let mut yardimci: Option<Yardimci> = None;
    loop {
        let is = {
            let mut b = o.bekleyen.lock().unwrap();
            loop {
                if let Some(i) = b.pop_front() {
                    break i;
                }
                // Kuyruk boş: kök yardımcıyı kapat, yeni iş bekle.
                if let Some(y) = yardimci.take() {
                    drop(b);
                    y.kapat();
                    b = o.bekleyen.lock().unwrap();
                    continue;
                }
                b = o.sinyal.wait(b).unwrap();
            }
        };
        olay(KuyrukOlayi::Basladi(is.no));
        let sonuc = match &is.hedef {
            Hedef::Apt(k) => apt_isi(&mut yardimci, &is, k, &olay),
            Hedef::Flatpak(a) => flatpak_isi(&is, a, &olay),
        };
        let (basarili, ileti) = match sonuc {
            Ok(()) => (true, String::new()),
            Err(e) => (false, e),
        };
        olay(KuyrukOlayi::Bitti { no: is.no, basarili, ileti });
    }
}

fn apt_isi(ortak: &mut Option<Yardimci>, is: &Is, k: &Komut, olay: &impl Fn(KuyrukOlayi)) -> Result<(), String> {
    // Yerel .deb her seferinde ayrı yetki ister; ortak yardımcı kullanılmaz.
    if matches!(k, Komut::Deb(_)) {
        olay(KuyrukOlayi::Ilerleme { no: is.no, asama: Asama::Hazirlaniyor, yuzde: 0.0, hiz: 0.0, metin: tr("Yetki bekleniyor").into() });
        let mut tek = Some(Yardimci::baslat(Some("--yerel"))?);
        let sonuc = komut_calistir(&mut tek, is, k, olay);
        tek.take().map(Yardimci::kapat);
        return sonuc;
    }
    // Liste yenileme parola istemez: ortak yardımcı yoksa ayrı, parolasız
    // `--yenile` yardımcısı (komutu kendisi çalıştırır, stdin okumaz).
    if matches!(k, Komut::Yenile) && ortak.is_none() {
        let mut tek = Some(Yardimci::baslat(Some("--yenile"))?);
        let sonuc = olaylari_oku(&mut tek, is, olay);
        tek.take().map(Yardimci::kapat);
        return sonuc;
    }
    if ortak.is_none() {
        olay(KuyrukOlayi::Ilerleme { no: is.no, asama: Asama::Hazirlaniyor, yuzde: 0.0, hiz: 0.0, metin: tr("Yetki bekleniyor").into() });
        *ortak = Some(Yardimci::baslat(None)?);
    }
    komut_calistir(ortak, is, k, olay)
}

fn komut_calistir(yardimci: &mut Option<Yardimci>, is: &Is, k: &Komut, olay: &impl Fn(KuyrukOlayi)) -> Result<(), String> {
    let y = yardimci.as_mut().unwrap();
    if writeln!(y.girdi, "{}", k.satir()).and_then(|_| y.girdi.flush()).is_err() {
        yardimci.take().map(Yardimci::kapat);
        return Err(tr("Yetkili yardımcıya ulaşılamadı.").into());
    }
    olaylari_oku(yardimci, is, olay)
}

/// Yardımcının ilerleme satırlarını iş bitene dek okur.
fn olaylari_oku(yardimci: &mut Option<Yardimci>, is: &Is, olay: &impl Fn(KuyrukOlayi)) -> Result<(), String> {
    let y = yardimci.as_mut().unwrap();
    let mut hiz = HizOlcer { son: None, hiz: 0.0 };
    let mut satir = String::new();
    loop {
        satir.clear();
        if y.cikti.read_line(&mut satir).unwrap_or(0) == 0 {
            yardimci.take().map(Yardimci::kapat);
            return Err(tr("Yetkili yardımcı beklenmedik biçimde kapandı.").into());
        }
        match Olay::coz(&satir) {
            Some(Olay::Asama(a, yuzde, metin)) => {
                let h = if a == Asama::Indiriliyor && is.indirme > 0 { hiz.olc(yuzde, is.indirme) } else { 0.0 };
                olay(KuyrukOlayi::Ilerleme { no: is.no, asama: a, yuzde, hiz: h, metin });
            }
            Some(Olay::Kilit(pid, surec)) => olay(KuyrukOlayi::Kilit { no: is.no, pid, surec }),
            Some(Olay::Bitti) => return Ok(()),
            Some(Olay::Hata(m)) => return Err(m),
            _ => {}
        }
    }
}

fn flatpak_isi(is: &Is, argumanlar: &[String], olay: &impl Fn(KuyrukOlayi)) -> Result<(), String> {
    let asama = if is.tur == IsTuru::Kaldir { Asama::Kaldiriliyor } else { Asama::Indiriliyor };
    olay(KuyrukOlayi::Ilerleme { no: is.no, asama, yuzde: 0.0, hiz: 0.0, metin: String::new() });
    let mut c = Command::new("flatpak")
        .args(argumanlar)
        .env("LC_ALL", "C.UTF-8")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| trf("flatpak çalıştırılamadı: {}", &[&e]))?;
    let mut hata_cikti = String::new();
    let mut err = c.stderr.take().unwrap();
    let hata_okuyucu = std::thread::spawn(move || {
        let _ = err.read_to_string(&mut hata_cikti);
        hata_cikti
    });
    let mut out = c.stdout.take().unwrap();
    let mut tampon = [0u8; 4096];
    let mut parca = String::new();
    let mut hiz = HizOlcer { son: None, hiz: 0.0 };
    while let Ok(n) = out.read(&mut tampon) {
        if n == 0 {
            break;
        }
        parca.push_str(&String::from_utf8_lossy(&tampon[..n]));
        // \r ile güncellenen ilerleme satırları: son yüzdeyi al.
        while let Some(i) = parca.find(['\r', '\n']) {
            let s: String = parca.drain(..=i).collect();
            if let Some(y) = yuzde_bul(&s) {
                let h = if is.indirme > 0 { hiz.olc(y, is.indirme) } else { 0.0 };
                olay(KuyrukOlayi::Ilerleme { no: is.no, asama, yuzde: y, hiz: h, metin: String::new() });
            }
        }
    }
    let durum = c.wait().map_err(|e| e.to_string())?;
    let hata = hata_okuyucu.join().unwrap_or_default();
    if durum.success() {
        Ok(())
    } else {
        let son = hata.lines().rev().find(|l| !l.trim().is_empty()).unwrap_or(tr("flatpak başarısız oldu")).trim();
        Err(son.trim_start_matches("error: ").trim_start_matches("Error: ").to_string())
    }
}

/// Satırdaki son "NN%" değeri.
fn yuzde_bul(s: &str) -> Option<f32> {
    let i = s.rfind('%')?;
    let bas = s[..i].rfind(|c: char| !(c.is_ascii_digit() || c == '.')).map(|j| j + 1).unwrap_or(0);
    s[bas..i].parse().ok()
}

#[cfg(test)]
mod testler {
    use super::*;

    #[test]
    fn yetki_iletileri() {
        let e = "Error executing command as another user: ";
        assert!(yetki_hatasi(Some(127), &format!("{e}No authentication agent found.\n")).contains("aracı çalışmıyor"));
        assert!(yetki_hatasi(Some(127), &format!("{e}Request dismissed\n")).contains("iptal"));
        assert!(yetki_hatasi(Some(126), "").contains("iptal"));
        assert!(yetki_hatasi(Some(127), &format!("{e}Not authorized\n")).contains("doğrulanamadı"));
        assert_eq!(yetki_hatasi(Some(1), ""), "Yetkili yardımcı başlatılamadı.");
    }

    #[test]
    fn yuzde() {
        assert_eq!(yuzde_bul("Installing 1/2… ████  45%  1.2 MB/s"), Some(45.0));
        assert_eq!(yuzde_bul("yok"), None);
    }
}
