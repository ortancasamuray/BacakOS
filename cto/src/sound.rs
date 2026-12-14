//! Ses: programın içinde üretilen efektler ve Türkçe anons.
//!
//! Anonslar önce hazır WAV dosyalarından okunur (`$CTO_SES`,
//! `/usr/share/cto/ses`, `./assets/ses`; dosyalar videolardaki EMA Lightning
//! sesiyle `tools/anons_uret.py` ile üretilir). Dosya yoksa espeak-ng kullanılır.
//!
//! Oyun mantığı (`game.rs`) yalnızca `Cue` olayları bırakır; burada çalınır.
//! Ses aygıtı açılamazsa ya da espeak-ng yoksa oyun sessiz sürer.

use std::collections::HashMap;
use std::f32::consts::TAU;
use std::sync::{Arc, Mutex};

const RATE: u32 = 44_100;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Sfx {
    Tap,
    Correct,
    Wrong,
    Kick,
    Punch,
    Jab,
    Block,
    SpecialCharge,
    SpecialHit,
    Beep,
    Gong,
    Ko,
    Fanfare,
}

impl Sfx {
    const ALL: [Sfx; 13] = [
        Sfx::Tap,
        Sfx::Correct,
        Sfx::Wrong,
        Sfx::Kick,
        Sfx::Punch,
        Sfx::Jab,
        Sfx::Block,
        Sfx::SpecialCharge,
        Sfx::SpecialHit,
        Sfx::Beep,
        Sfx::Gong,
        Sfx::Ko,
        Sfx::Fanfare,
    ];
}

/// Oyunun çalınmasını istediği ses.
#[derive(Clone, Debug, PartialEq)]
pub enum Cue {
    Sfx(Sfx),
    Say(&'static str),
}

/// Anonslar ve hazır ses dosyalarının adları (`<ad>.wav`).
pub const PHRASES: &[(&str, &str)] = &[
    ("Birinci tur", "tur1"),
    ("İkinci tur", "tur2"),
    ("Üçüncü tur", "tur3"),
    ("Dördüncü tur", "tur4"),
    ("Beşinci tur", "tur5"),
    ("Son tur", "son-tur"),
    ("Dövüş!", "dovus"),
    ("Blok!", "blok"),
    ("Enerji dalgası!", "enerji-dalgasi"),
    ("Süre bitti!", "sure-bitti"),
    ("Birinci oyuncu turu aldı", "tur-1-oyuncu"),
    ("İkinci oyuncu turu aldı", "tur-2-oyuncu"),
    ("Berabere!", "berabere"),
    ("Birinci oyuncu kazandı!", "kazandi-1-oyuncu"),
    ("İkinci oyuncu kazandı!", "kazandi-2-oyuncu"),
    // doğru cevap övgüleri (bkz. `praise`)
    ("Aferin!", "ovgu-aferin"),
    ("Bravo!", "ovgu-bravo"),
    ("Harika!", "ovgu-harika"),
    ("Süpersin!", "ovgu-supersin"),
    ("Çok güzel!", "ovgu-cok-guzel"),
    ("Tebrikler!", "ovgu-tebrikler"),
    ("Şimşek gibi!", "ovgu-simsek"),
    ("Çok hızlısın!", "ovgu-cok-hizli"),
    ("Müthiş refleks!", "ovgu-refleks"),
    ("İşte böyle!", "ovgu-iste-boyle"),
    ("Gördün mü, yapabilirsin!", "ovgu-yapabilirsin"),
    ("Durdurulamıyorsun!", "ovgu-durdurulamaz"),
    ("Seri devam ediyor!", "ovgu-seri"),
    ("Süper güç hazır!", "ovgu-super-guc"),
];

/// Doğru cevaptan sonra söylenecek övgü: (anons, ekrandaki yazı).
/// `n` her övgüde artan sayaç; aynı söz art arda gelmez.
pub fn praise(fast: bool, streak: u32, super_now: bool, recovered: bool, n: u32) -> (&'static str, &'static str) {
    const SUPER: &[(&str, &str)] = &[("Süper güç hazır!", "SÜPER GÜÇ HAZIR!")];
    const RECOVER: &[(&str, &str)] = &[("İşte böyle!", "İŞTE BÖYLE!"), ("Gördün mü, yapabilirsin!", "YAPABİLİRSİN!")];
    const STREAK: &[(&str, &str)] = &[("Durdurulamıyorsun!", "DURDURULAMAZ!"), ("Seri devam ediyor!", "SERİ DEVAM!")];
    const FAST: &[(&str, &str)] = &[
        ("Şimşek gibi!", "ŞİMŞEK GİBİ!"),
        ("Çok hızlısın!", "ÇOK HIZLISIN!"),
        ("Müthiş refleks!", "MÜTHİŞ REFLEKS!"),
    ];
    const PLAIN: &[(&str, &str)] = &[
        ("Aferin!", "AFERİN!"),
        ("Bravo!", "BRAVO!"),
        ("Harika!", "HARİKA!"),
        ("Süpersin!", "SÜPERSİN!"),
        ("Çok güzel!", "ÇOK GÜZEL!"),
        ("Tebrikler!", "TEBRİKLER!"),
    ];
    let list = if super_now {
        SUPER
    } else if recovered {
        RECOVER
    } else if streak >= 5 {
        STREAK
    } else if fast {
        FAST
    } else {
        PLAIN
    };
    list[n as usize % list.len()]
}

fn voice_dirs() -> Vec<std::path::PathBuf> {
    let mut v = Vec::new();
    if let Some(d) = std::env::var_os("CTO_SES") {
        v.push(d.into());
    }
    v.push("/usr/share/cto/ses".into());
    v.push("assets/ses".into());
    v
}

/// Hazır kayıt varsa onu, yoksa espeak-ng ile üretilen sesi verir.
fn load_phrase(text: &str, file: &str, dirs: &[std::path::PathBuf]) -> Option<(Clip, bool)> {
    for d in dirs {
        if let Ok(b) = std::fs::read(d.join(format!("{file}.wav"))) {
            if let Some(c) = parse_wav(&b) {
                return Some((c, true));
            }
        }
    }
    speak(text).map(|c| (c, false))
}

pub fn round_phrase(round: u32, last: bool) -> &'static str {
    if last {
        return "Son tur";
    }
    match round {
        1 => "Birinci tur",
        2 => "İkinci tur",
        3 => "Üçüncü tur",
        4 => "Dördüncü tur",
        _ => "Beşinci tur",
    }
}

// ───────────────────────── efekt üretimi ─────────────────────────

fn buf(secs: f32) -> Vec<f32> {
    vec![0.0; (secs * RATE as f32) as usize]
}

fn t_of(i: usize) -> f32 {
    i as f32 / RATE as f32
}

/// Frekansı zamanla değişen sinüs (faz birikimli, tıkırtısız).
fn sweep(out: &mut [f32], start: usize, f0: f32, f1: f32, curve: f32, amp: f32, decay: f32) {
    let n = out.len().saturating_sub(start);
    let mut phase = 0.0f32;
    for k in 0..n {
        let x = k as f32 / n as f32;
        let f = f0 + (f1 - f0) * x.powf(curve);
        phase += TAU * f / RATE as f32;
        let env = (-(t_of(k)) * decay).exp() * (k as f32 / 60.0).min(1.0);
        out[start + k] += phase.sin() * amp * env;
    }
}

fn noise(out: &mut [f32], start: usize, len: f32, amp: f32, decay: f32, smooth: f32, rng: &mut fastrand::Rng) {
    let n = ((len * RATE as f32) as usize).min(out.len().saturating_sub(start));
    let mut y = 0.0f32;
    for k in 0..n {
        let w = rng.f32() * 2.0 - 1.0;
        y += (w - y) * smooth; // basit alçak geçiren
        out[start + k] += y * amp * (-(t_of(k)) * decay).exp();
    }
}

fn tone(out: &mut [f32], start: usize, len: f32, f: f32, amp: f32, decay: f32, square: f32) {
    let n = ((len * RATE as f32) as usize).min(out.len().saturating_sub(start));
    for k in 0..n {
        let t = t_of(k);
        let s = (TAU * f * t).sin();
        let v = s * (1.0 - square) + s.signum() * square * 0.6;
        let release = ((n - k) as f32 / 400.0).min(1.0);
        out[start + k] += v * amp * (-t * decay).exp() * (k as f32 / 80.0).min(1.0) * release;
    }
}

fn at(secs: f32) -> usize {
    (secs * RATE as f32) as usize
}

fn normalize(v: &mut [f32], peak: f32) {
    let m = v.iter().fold(0.0f32, |a, &x| a.max(x.abs()));
    if m > 0.0 {
        for x in v.iter_mut() {
            *x *= peak / m;
        }
    }
}

pub fn synth(s: Sfx) -> Vec<f32> {
    let mut rng = fastrand::Rng::with_seed(s as u64 + 7);
    let mut v;
    match s {
        Sfx::Tap => {
            v = buf(0.05);
            tone(&mut v, 0, 0.05, 1500.0, 1.0, 90.0, 0.0);
            normalize(&mut v, 0.25);
        }
        Sfx::Correct => {
            v = buf(0.42);
            tone(&mut v, 0, 0.18, 988.0, 1.0, 14.0, 0.15);
            tone(&mut v, at(0.09), 0.33, 1319.0, 1.0, 9.0, 0.15);
            normalize(&mut v, 0.45);
        }
        Sfx::Wrong => {
            v = buf(0.55);
            // "boing": düşen perde + titreme
            let n = v.len();
            let mut phase = 0.0f32;
            for k in 0..n {
                let x = k as f32 / n as f32;
                let f = 420.0 * (1.0 - x).powf(1.5) + 110.0 + (t_of(k) * 38.0).sin() * 25.0;
                phase += TAU * f / RATE as f32;
                v[k] = phase.sin() * (1.0 - x).powf(0.7) * (k as f32 / 60.0).min(1.0);
            }
            normalize(&mut v, 0.45);
        }
        Sfx::Kick => {
            v = buf(0.38);
            sweep(&mut v, 0, 170.0, 42.0, 0.4, 1.0, 9.0);
            noise(&mut v, 0, 0.12, 0.9, 30.0, 0.25, &mut rng);
            normalize(&mut v, 0.8);
        }
        Sfx::Punch => {
            v = buf(0.24);
            sweep(&mut v, 0, 240.0, 70.0, 0.5, 1.0, 16.0);
            noise(&mut v, 0, 0.08, 0.8, 45.0, 0.35, &mut rng);
            normalize(&mut v, 0.65);
        }
        Sfx::Jab => {
            v = buf(0.14);
            sweep(&mut v, 0, 320.0, 120.0, 0.5, 1.0, 26.0);
            noise(&mut v, 0, 0.05, 0.7, 60.0, 0.5, &mut rng);
            normalize(&mut v, 0.5);
        }
        Sfx::Block => {
            v = buf(0.35);
            for (f, a) in [(1180.0, 1.0), (1730.0, 0.7), (2610.0, 0.45), (3390.0, 0.25)] {
                tone(&mut v, 0, 0.35, f, a, 13.0, 0.0);
            }
            noise(&mut v, 0, 0.03, 0.6, 80.0, 0.8, &mut rng);
            normalize(&mut v, 0.5);
        }
        Sfx::SpecialCharge => {
            v = buf(0.6);
            let n = v.len();
            let mut phase = 0.0f32;
            for k in 0..n {
                let x = k as f32 / n as f32;
                let f = 180.0 + 900.0 * x * x;
                phase += TAU * f / RATE as f32;
                let trem = 0.7 + 0.3 * (t_of(k) * 40.0).sin();
                let saw = (phase / TAU).fract() * 2.0 - 1.0;
                v[k] = (phase.sin() * 0.6 + saw * 0.25) * trem * x.powf(0.5) * (1.0 - x).max(0.0).powf(0.15);
            }
            normalize(&mut v, 0.5);
        }
        Sfx::SpecialHit => {
            v = buf(0.9);
            sweep(&mut v, 0, 120.0, 30.0, 0.3, 1.0, 4.5);
            noise(&mut v, 0, 0.6, 1.0, 6.0, 0.15, &mut rng);
            tone(&mut v, 0, 0.4, 660.0, 0.3, 10.0, 0.0);
            normalize(&mut v, 0.85);
        }
        Sfx::Beep => {
            v = buf(0.14);
            tone(&mut v, 0, 0.14, 880.0, 1.0, 8.0, 0.3);
            normalize(&mut v, 0.35);
        }
        Sfx::Gong => {
            v = buf(2.0);
            for (f, a, d) in [(98.0, 1.0, 1.6), (196.5, 0.6, 2.2), (263.0, 0.45, 2.8), (392.7, 0.3, 3.5), (531.0, 0.2, 4.5)] {
                tone(&mut v, 0, 2.0, f, a, d, 0.0);
            }
            noise(&mut v, 0, 0.05, 0.4, 60.0, 0.6, &mut rng);
            normalize(&mut v, 0.6);
        }
        Sfx::Ko => {
            v = buf(1.0);
            sweep(&mut v, 0, 300.0, 60.0, 0.8, 1.0, 3.0);
            tone(&mut v, 0, 1.0, 73.0, 0.6, 2.5, 0.0);
            normalize(&mut v, 0.6);
        }
        Sfx::Fanfare => {
            v = buf(1.4);
            let notes = [(523.3, 0.0), (659.3, 0.14), (784.0, 0.28), (1046.5, 0.42)];
            for (f, st) in notes {
                tone(&mut v, at(st), 0.9, f, 1.0, 3.0, 0.35);
                tone(&mut v, at(st), 0.9, f * 2.0, 0.25, 4.0, 0.0);
            }
            tone(&mut v, at(0.56), 0.84, 1046.5, 0.8, 2.0, 0.35);
            tone(&mut v, at(0.56), 0.84, 784.0, 0.6, 2.0, 0.35);
            normalize(&mut v, 0.5);
        }
    }
    v
}

// ───────────────────────── anons ─────────────────────────

#[derive(Clone)]
struct Clip {
    channels: u16,
    rate: u32,
    data: Arc<Vec<f32>>,
}

/// 16 bit PCM WAV'ı okur. espeak-ng `--stdout` akış olarak yazdığından
/// başlıktaki uzunluklar geçersizdir (0x7FFFFFFF); `data` bölümünün geri
/// kalanı gerçek uzunluk sayılır.
fn parse_wav(b: &[u8]) -> Option<Clip> {
    if b.len() < 44 || &b[0..4] != b"RIFF" || &b[8..12] != b"WAVE" {
        return None;
    }
    let (mut channels, mut rate, mut bits) = (0u16, 0u32, 0u16);
    let mut i = 12;
    while i + 8 <= b.len() {
        let id = &b[i..i + 4];
        let size = u32::from_le_bytes([b[i + 4], b[i + 5], b[i + 6], b[i + 7]]) as usize;
        let body = i + 8;
        if id == b"fmt " && body + 16 <= b.len() {
            channels = u16::from_le_bytes([b[body + 2], b[body + 3]]);
            rate = u32::from_le_bytes([b[body + 4], b[body + 5], b[body + 6], b[body + 7]]);
            bits = u16::from_le_bytes([b[body + 14], b[body + 15]]);
        } else if id == b"data" {
            if bits != 16 || channels == 0 || rate == 0 {
                return None;
            }
            let end = body.saturating_add(size).min(b.len());
            let data: Vec<f32> = b[body..end].chunks_exact(2).map(|c| i16::from_le_bytes([c[0], c[1]]) as f32 / 32768.0).collect();
            return Some(Clip { channels, rate, data: Arc::new(data) });
        }
        i = body.saturating_add(size + (size & 1));
    }
    None
}

fn speak(text: &str) -> Option<Clip> {
    let out = std::process::Command::new("espeak-ng")
        .args(["-v", "tr", "-s", "145", "-p", "45", "-a", "180", "--stdout", text])
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    parse_wav(&out.stdout)
}

// ───────────────────────── çalıcı ─────────────────────────

pub struct Audio {
    _stream: rodio::OutputStream,
    handle: rodio::OutputStreamHandle,
    voice: rodio::Sink,
    sfx: HashMap<Sfx, Arc<Vec<f32>>>,
    phrases: Arc<Mutex<HashMap<&'static str, Clip>>>,
}

impl Audio {
    pub fn open() -> Option<Self> {
        let (stream, handle) = match rodio::OutputStream::try_default() {
            Ok(x) => x,
            Err(e) => {
                eprintln!("cto: ses aygıtı açılamadı, sessiz devam: {e}");
                return None;
            }
        };
        let voice = rodio::Sink::try_new(&handle).ok()?;
        let sfx = Sfx::ALL.iter().map(|&s| (s, Arc::new(synth(s)))).collect();
        let phrases: Arc<Mutex<HashMap<&'static str, Clip>>> = Arc::default();
        let p = phrases.clone();
        std::thread::spawn(move || {
            let dirs = voice_dirs();
            let (mut rec, mut tts) = (0, 0);
            for (text, file) in PHRASES {
                if let Some((c, recorded)) = load_phrase(text, file, &dirs) {
                    p.lock().unwrap_or_else(|e| e.into_inner()).insert(text, c);
                    if recorded {
                        rec += 1
                    } else {
                        tts += 1
                    }
                }
            }
            match (rec, tts) {
                (0, 0) => eprintln!("cto: anons kaydı da espeak-ng de yok; anons kapalı"),
                (r, t) => eprintln!("cto: anonslar: {r} hazır kayıt, {t} espeak-ng"),
            }
        });
        Some(Self { _stream: stream, handle, voice, sfx, phrases })
    }

    pub fn play(&self, cue: &Cue) {
        match cue {
            Cue::Sfx(s) => {
                if let Some(d) = self.sfx.get(s) {
                    let src = rodio::buffer::SamplesBuffer::new(1, RATE, d.as_ref().clone());
                    let _ = self.handle.play_raw(src);
                }
            }
            Cue::Say(text) => {
                // Anonslar sırayla okunur; kuyruk uzarsa eskiler beklemez.
                if self.voice.len() > 1 {
                    return;
                }
                let clip = self.phrases.lock().unwrap_or_else(|e| e.into_inner()).get(text).cloned();
                if let Some(c) = clip {
                    self.voice.append(rodio::buffer::SamplesBuffer::new(c.channels, c.rate, c.data.as_ref().clone()));
                }
            }
        }
    }

    /// Menüye dönüşte bekleyen anonsları sustur.
    pub fn hush(&self) {
        self.voice.clear();
        self.voice.play();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn efektler_bos_degil_ve_tasmiyor() {
        for s in Sfx::ALL {
            let v = synth(s);
            assert!(!v.is_empty(), "{s:?}");
            let peak = v.iter().fold(0.0f32, |a, &x| a.max(x.abs()));
            assert!(peak > 0.1 && peak <= 0.86, "{s:?}: {peak}");
            assert!(v.iter().all(|x| x.is_finite()), "{s:?}");
        }
    }

    #[test]
    fn espeak_turkce_anons_uretir() {
        if std::process::Command::new("espeak-ng").arg("--version").output().is_err() {
            eprintln!("espeak-ng yok, atlandı");
            return;
        }
        for (text, _) in PHRASES {
            let c = speak(text).unwrap_or_else(|| panic!("{text} üretilemedi"));
            let secs = c.data.len() as f32 / c.channels as f32 / c.rate as f32;
            assert!(secs > 0.3 && secs < 3.0, "{text}: {secs} sn");
        }
    }

    #[test]
    fn ovguler_listede_ve_tekrarsiz() {
        for f in [false, true] {
            for st in [1, 5] {
                for sup in [false, true] {
                    for rec in [false, true] {
                        let mut last = "";
                        for n in 0..6 {
                            let (say, shown) = praise(f, st, sup, rec, n);
                            assert!(PHRASES.iter().any(|(p, _)| *p == say), "{say}");
                            assert!(!shown.is_empty());
                            if !sup {
                                assert_ne!(say, last);
                            }
                            last = say;
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn tur_anonslari_listede() {
        let has = |t: &str| PHRASES.iter().any(|(p, _)| *p == t);
        for r in 1..=6 {
            assert!(has(round_phrase(r, false)));
        }
        assert!(has(round_phrase(3, true)));
    }
}
