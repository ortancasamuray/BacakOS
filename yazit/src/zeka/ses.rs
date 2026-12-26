//! Mikrofondan 16 kHz tek kanal ses kaydı. Ses aygıtı kitaplığına bağlanmamak
//! için sistemin kayıt aracı (PipeWire `pw-record`, PulseAudio `parecord`,
//! ALSA `arecord`) ham PCM'i standart çıktıya yazar; biz okuruz.

use bacak_sdk::dil::{tr, trf};
use std::io::Read;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;

pub const ORNEK_HIZI: usize = 16_000;
/// Bir dikte en çok bu kadar sürer (bellek: 10 dk ≈ 19 MB).
pub const EN_COK_SN: usize = 600;

pub struct Kayit {
    cocuk: Child,
    ornekler: Arc<Mutex<Vec<i16>>>,
    /// Son parçanın düzeyi (0..1, f32 bitleri).
    seviye: Arc<AtomicU32>,
    bitti: Arc<AtomicBool>,
    okuyucu: Option<JoinHandle<()>>,
}

fn arac_var(ad: &str) -> bool {
    std::env::var_os("PATH").is_some_and(|p| std::env::split_paths(&p).any(|d| d.join(ad).is_file()))
}

fn komutlar() -> Vec<Command> {
    let mut v = Vec::new();
    if arac_var("pw-record") {
        let mut c = Command::new("pw-record");
        c.args(["--rate", "16000", "--channels", "1", "--format", "s16", "-"]);
        v.push(c);
    }
    if arac_var("parecord") {
        let mut c = Command::new("parecord");
        c.args(["--raw", "--rate=16000", "--channels=1", "--format=s16le"]);
        v.push(c);
    }
    if arac_var("arecord") {
        let mut c = Command::new("arecord");
        c.args(["-q", "-t", "raw", "-f", "S16_LE", "-r", "16000", "-c", "1"]);
        v.push(c);
    }
    v
}

impl Kayit {
    pub fn baslat() -> Result<Kayit, String> {
        let mut son_hata = tr("Kayıt aracı bulunamadı (pw-record, parecord ya da arecord).").to_string();
        for mut k in komutlar() {
            let ad = k.get_program().to_string_lossy().into_owned();
            match k.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn() {
                Ok(mut cocuk) => {
                    let Some(mut cikti) = cocuk.stdout.take() else { continue };
                    // Araç hemen çıkıyorsa (aygıt yok) sıradakini dene.
                    std::thread::sleep(std::time::Duration::from_millis(120));
                    if let Ok(Some(_)) = cocuk.try_wait() {
                        son_hata = trf("{} kayda başlayamadı (mikrofon bağlı mı?).", &[&ad]);
                        continue;
                    }
                    let ornekler = Arc::new(Mutex::new(Vec::with_capacity(ORNEK_HIZI * 30)));
                    let seviye = Arc::new(AtomicU32::new(0));
                    let bitti = Arc::new(AtomicBool::new(false));
                    let (o, s, b) = (ornekler.clone(), seviye.clone(), bitti.clone());
                    let okuyucu = std::thread::spawn(move || {
                        let mut tampon = [0u8; 3200];
                        let mut artik: Option<u8> = None;
                        loop {
                            let n = match cikti.read(&mut tampon) {
                                Ok(0) | Err(_) => break,
                                Ok(n) => n,
                            };
                            let mut baytlar: Vec<u8> = artik.take().into_iter().collect();
                            baytlar.extend_from_slice(&tampon[..n]);
                            if baytlar.len() % 2 == 1 {
                                artik = baytlar.pop();
                            }
                            let parca: Vec<i16> = baytlar.as_chunks::<2>().0.iter().map(|c| i16::from_le_bytes(*c)).collect();
                            let tepe = parca.iter().map(|x| x.unsigned_abs()).max().unwrap_or(0) as f32 / 32768.0;
                            s.store(tepe.to_bits(), Ordering::Relaxed);
                            let mut v = o.lock().unwrap_or_else(|e| e.into_inner());
                            if v.len() < ORNEK_HIZI * EN_COK_SN {
                                v.extend_from_slice(&parca);
                            }
                        }
                        b.store(true, Ordering::Relaxed);
                    });
                    return Ok(Kayit { cocuk, ornekler, seviye, bitti, okuyucu: Some(okuyucu) });
                }
                Err(e) => son_hata = trf("{} çalıştırılamadı: {}", &[&ad, &e]),
            }
        }
        Err(son_hata)
    }

    /// Mikrofon düzeyi (0..1), görsel gösterge için.
    pub fn seviye(&self) -> f32 {
        f32::from_bits(self.seviye.load(Ordering::Relaxed))
    }

    pub fn sure_sn(&self) -> f32 {
        self.ornekler.lock().map_or(0, |v| v.len()) as f32 / ORNEK_HIZI as f32
    }

    /// Kayıt aracı kendiliğinden kapandı mı (aygıt çıkarıldı…).
    pub fn kesildi(&self) -> bool {
        self.bitti.load(Ordering::Relaxed)
    }

    pub fn dolu(&self) -> bool {
        self.ornekler.lock().map_or(0, |v| v.len()) >= ORNEK_HIZI * EN_COK_SN
    }

    /// Kaydı bitirir; whisper'ın beklediği [-1, 1] örnekleri döner.
    pub fn durdur(mut self) -> Vec<f32> {
        self.kapat();
        let v = std::mem::take(&mut *self.ornekler.lock().unwrap_or_else(|e| e.into_inner()));
        v.into_iter().map(|x| x as f32 / 32768.0).collect()
    }

    fn kapat(&mut self) {
        let _ = self.cocuk.kill();
        let _ = self.cocuk.wait();
        if let Some(o) = self.okuyucu.take() {
            let _ = o.join();
        }
    }
}

impl Drop for Kayit {
    fn drop(&mut self) {
        self.kapat();
    }
}

/// Konuşma olmayan baştaki ve sondaki sessizliği atar (whisper sessizlikte uydurabilir).
pub fn sessizligi_kirp(ornekler: &[f32]) -> &[f32] {
    let pencere = ORNEK_HIZI / 50; // 20 ms
    let esik = 0.012;
    let enerjili = |p: &[f32]| (p.iter().map(|x| x * x).sum::<f32>() / p.len().max(1) as f32).sqrt() > esik;
    let parcalar: Vec<&[f32]> = ornekler.chunks(pencere).collect();
    let Some(ilk) = parcalar.iter().position(|p| enerjili(p)) else { return &[] };
    let son = parcalar.iter().rposition(|p| enerjili(p)).unwrap_or(ilk);
    // Kelime başı ve sonu kesilmesin diye 300 ms pay.
    let pay = ORNEK_HIZI * 3 / 10;
    let bas = (ilk * pencere).saturating_sub(pay);
    let bit = ((son + 1) * pencere + pay).min(ornekler.len());
    &ornekler[bas..bit]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sessizlik_kirpilir() {
        let mut v = vec![0.0f32; ORNEK_HIZI * 2];
        v.extend((0..ORNEK_HIZI).map(|i| (i as f32 * 0.05).sin() * 0.3));
        v.extend(vec![0.0f32; ORNEK_HIZI * 2]);
        let k = sessizligi_kirp(&v);
        assert!(k.len() > ORNEK_HIZI && k.len() < ORNEK_HIZI * 2);
        assert!(sessizligi_kirp(&[0.0; 32000]).is_empty());
    }
}
