//! Konuşmayı yazıya çevirme: whisper.cpp (whisper-rs) bu bilgisayarda çalışır,
//! ses hiçbir yere gönderilmez. Modeller ilk kullanımda indirilir
//! (`$XDG_DATA_HOME/yazit/whisper/`); `/usr/share/yazit/whisper/` altındaki
//! (kurulumla gelen) modeller de kullanılır.

use bacak_sdk::dil::{tr, trf};
use sha2::{Digest, Sha256};
use std::io::{Read, Write};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::Duration;

pub struct SesModeli {
    pub ad: &'static str,
    pub aciklama: &'static str,
    pub dosya: &'static str,
    pub boyut: u64,
    pub sha256: &'static str,
}

const KAYNAK: &str = "https://huggingface.co/ggerganov/whisper.cpp/resolve/main";

// dil: tablo
pub const MODELLER: [SesModeli; 3] = [
    SesModeli {
        ad: "Hızlı",
        aciklama: "Zayıf bilgisayarlar için; Türkçede hata yapabilir",
        dosya: "ggml-base-q5_1.bin",
        boyut: 59_707_625,
        sha256: "422f1ae452ade6f30a004d7e5c6a43195e4433bc370bf23fac9cc591f01a8898",
    },
    SesModeli {
        ad: "Dengeli",
        aciklama: "Önerilen: Türkçede iyi, tahtada kabul edilir hızda",
        dosya: "ggml-small-q5_1.bin",
        boyut: 190_085_487,
        sha256: "ae85e4a935d7a567bd102fe55afc16bb595bdb618e11b2fc7591bc08120411bb",
    },
    SesModeli {
        ad: "En iyi",
        aciklama: "En doğru; güçlü işlemci ister, yavaş olabilir",
        dosya: "ggml-large-v3-turbo-q5_0.bin",
        boyut: 574_041_195,
        sha256: "394221709cd5ad1f40c46e6031ca61bce88931e6e088c188294c6d5a55ffa7e2",
    },
];

pub const VARSAYILAN: usize = 1;

fn kullanici_dizini() -> Option<PathBuf> {
    let kok = std::env::var_os("XDG_DATA_HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share")))?;
    Some(kok.join("yazit").join("whisper"))
}

const SISTEM_DIZINI: &str = "/usr/share/yazit/whisper";

/// İndirilmiş (ya da kurulumla gelmiş) modelin yolu.
pub fn yol(i: usize) -> Option<PathBuf> {
    let m = MODELLER.get(i)?;
    [kullanici_dizini(), Some(PathBuf::from(SISTEM_DIZINI))]
        .into_iter()
        .flatten()
        .map(|d| d.join(m.dosya))
        .find(|y| std::fs::metadata(y).is_ok_and(|md| md.len() == m.boyut))
}

pub fn var_mi(i: usize) -> bool {
    yol(i).is_some()
}

/// Kullanıcının indirdiği modeli siler (sistemdekine dokunmaz).
pub fn sil(i: usize) -> std::io::Result<()> {
    let (Some(d), Some(m)) = (kullanici_dizini(), MODELLER.get(i)) else { return Ok(()) };
    match std::fs::remove_file(d.join(m.dosya)) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
        _ => {
            let mut b = BAGLAM.lock().unwrap_or_else(|e| e.into_inner());
            if b.as_ref().is_some_and(|(y, _)| y.ends_with(m.dosya)) {
                *b = None;
            }
            Ok(())
        }
    }
}

/// Modeli indirir ve SHA-256 ile doğrular; `ilerleme(0..1)`.
pub fn indir(i: usize, iptal: &AtomicBool, ilerleme: &mut dyn FnMut(f32)) -> Result<(), String> {
    let m = MODELLER.get(i).ok_or(tr("Bilinmeyen model."))?;
    let dizin = kullanici_dizini().ok_or(tr("Ev dizini bulunamadı."))?;
    std::fs::create_dir_all(&dizin).map_err(|e| format!("{}: {e}", dizin.display()))?;
    let ag: ureq::Agent = ureq::Agent::config_builder()
        .timeout_connect(Some(Duration::from_secs(10)))
        .timeout_recv_body(None)
        .tls_config(ureq::tls::TlsConfig::builder().root_certs(ureq::tls::RootCerts::PlatformVerifier).build())
        .build()
        .into();
    let yanit = ag.get(&format!("{KAYNAK}/{}", m.dosya)).call().map_err(|e| trf("İndirilemedi: {}", &[&e]))?;
    let gecici = dizin.join(format!("{}.part", m.dosya));
    let mut f = std::fs::File::create(&gecici).map_err(|e| format!("{}: {e}", gecici.display()))?;
    let mut okuyucu = yanit.into_body().into_with_config().limit(m.boyut + 1).reader();
    let mut ozet = Sha256::new();
    let mut tampon = vec![0u8; 1 << 16];
    let mut toplam = 0u64;
    let sonuc = (|| {
        loop {
            if iptal.load(Ordering::Relaxed) {
                return Err(tr("İndirme durduruldu.").to_string());
            }
            let n = okuyucu.read(&mut tampon).map_err(|e| trf("İndirme kesildi: {}", &[&e]))?;
            if n == 0 {
                break;
            }
            ozet.update(&tampon[..n]);
            f.write_all(&tampon[..n]).map_err(|e| trf("Yazılamadı: {}", &[&e]))?;
            toplam += n as u64;
            ilerleme(toplam as f32 / m.boyut as f32);
        }
        f.sync_all().map_err(|e| trf("Yazılamadı: {}", &[&e]))?;
        let hex: String = ozet.finalize().iter().map(|b| format!("{b:02x}")).collect();
        if toplam != m.boyut || hex != m.sha256 {
            return Err(tr("İndirilen dosya bozuk (doğrulama tutmadı); yeniden deneyin.").to_string());
        }
        std::fs::rename(&gecici, dizin.join(m.dosya)).map_err(|e| trf("Yazılamadı: {}", &[&e]))
    })();
    if sonuc.is_err() {
        let _ = std::fs::remove_file(&gecici);
    }
    sonuc
}

/// İşlemci whisper'ın derlendiği komutları (AVX2, FMA, F16C) destekliyor mu.
pub fn islemci_uygun() -> bool {
    #[cfg(target_arch = "x86_64")]
    {
        std::arch::is_x86_feature_detected!("avx2") && std::arch::is_x86_feature_detected!("fma") && std::arch::is_x86_feature_detected!("f16c")
    }
    #[cfg(not(target_arch = "x86_64"))]
    {
        true
    }
}

/// Yüklü model bağlamı (her dikte yeniden yüklemesin; ~0,5–2 sn).
static BAGLAM: Mutex<Option<(PathBuf, whisper_rs::WhisperContext)>> = Mutex::new(None);

/// Ses örneklerini (16 kHz, [-1,1]) yazıya çevirir. `ilerleme(0..100)`.
pub fn cevir(i: usize, ornekler: &[f32], iptal: &'static AtomicBool, ilerleme: Box<dyn FnMut(i32)>) -> Result<String, String> {
    use whisper_rs::{FullParams, SamplingStrategy, WhisperContext, WhisperContextParameters};
    if !islemci_uygun() {
        return Err(tr("Bu bilgisayarın işlemcisi konuşmayı yazıya çevirmeyi desteklemiyor (AVX2 gerekli).").into());
    }
    let yol = yol(i).ok_or(tr("Ses modeli indirilmemiş: Yapay Zekâ → Ayarlar."))?;
    whisper_rs::install_logging_hooks();
    let mut b = BAGLAM.lock().unwrap_or_else(|e| e.into_inner());
    if b.as_ref().is_none_or(|(y, _)| *y != yol) {
        *b = None;
        let mut p = WhisperContextParameters::default();
        p.use_gpu(false);
        let c = WhisperContext::new_with_params(&yol, p).map_err(|e| trf("Ses modeli yüklenemedi: {}", &[&e]))?;
        *b = Some((yol, c));
    }
    let (_, baglam) = b.as_ref().expect("yüklendi");
    let mut durum = baglam.create_state().map_err(|e| format!("whisper: {e}"))?;
    let mut p = FullParams::new(SamplingStrategy::Greedy { best_of: 1 });
    // Konuşma arayüz dilinde beklenir ("zh_CN" → "zh").
    let dil = bacak_sdk::dil::etkin();
    p.set_language(Some(dil.split('_').next().unwrap_or("tr")));
    let is_parcacigi = std::thread::available_parallelism().map_or(4, |n| n.get()).clamp(1, 8);
    p.set_n_threads(is_parcacigi as i32);
    p.set_print_progress(false);
    p.set_print_realtime(false);
    p.set_print_special(false);
    p.set_print_timestamps(false);
    p.set_suppress_blank(true);
    p.set_no_speech_thold(0.6);
    // Başlangıç istemi (noktalama örneği) küçük modelde konuşmanın başını
    // yutturuyordu: verilmez; whisper Türkçede noktalamayı zaten koyuyor.
    p.set_progress_callback_safe(ilerleme);
    // whisper-rs 0.16'nın set_abort_callback_safe'i kapanışı yanlış türle
    // okuyor (rastgele "durdur" dönüp kodlamayı bozuyor): kendi trampolinimiz.
    unsafe extern "C" fn durmali(veri: *mut std::ffi::c_void) -> bool {
        // SAFETY: veri aşağıda verilen &'static AtomicBool'dur.
        unsafe { (*(veri as *const AtomicBool)).load(Ordering::Relaxed) }
    }
    // SAFETY: işaretçi 'static; geri çağrı yalnız okur.
    unsafe {
        p.set_abort_callback(Some(durmali));
        p.set_abort_callback_user_data(iptal as *const AtomicBool as *mut std::ffi::c_void);
    }
    durum.full(p, ornekler).map_err(|e| if iptal.load(Ordering::Relaxed) { tr("Durduruldu.").to_string() } else { trf("Yazıya çevrilemedi: {}", &[&e]) })?;
    let mut metin = String::new();
    for k in 0..durum.full_n_segments() {
        if let Some(s) = durum.get_segment(k) {
            if let Ok(m) = s.to_str_lossy() {
                metin.push_str(&m);
            }
        }
    }
    Ok(temizle(&metin))
}

/// whisper çıktısını düzeltir: baştaki boşluk, sessizlikte uydurulan kalıplar.
pub fn temizle(m: &str) -> String {
    let mut s = m.split_whitespace().collect::<Vec<_>>().join(" ");
    for uydurma in ["[Müzik]", "(Müzik)", "[MÜZİK]", "Altyazı M.K.", "Abone olmayı unutmayın.", "İzlediğiniz için teşekkürler."] {
        s = s.replace(uydurma, "");
    }
    s.trim().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cikti_temizlenir() {
        assert_eq!(temizle("  Merhaba   dünya. [Müzik] "), "Merhaba dünya.");
        assert_eq!(temizle(" İzlediğiniz için teşekkürler."), "");
    }
}
