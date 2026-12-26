//! Ses ve video: GStreamer ile sunumda oynatma ve videonun posteri (ilk kare).
//!
//! Gömülü medya geçici bir dosyaya yazılıp `playbin` ile açılır; görüntü
//! `appsink`ten RGBA kareler olarak alınır ve arayüzün zamanlayıcısı en son
//! kareyi sunum ekranına koyar.

use bacak_sdk::dil::tr;
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};

use gstreamer as gst;
use gstreamer::prelude::*;
use gstreamer_app as gst_app;
use gstreamer_video as gst_video;
use gstreamer_video::prelude::*;

use super::model::Medya;

/// Sıkıştırılmamış RGBA kare.
pub struct Kare {
    pub en: u32,
    pub boy: u32,
    pub veri: Vec<u8>,
}

fn hazir() -> bool {
    static HAZIR: OnceLock<bool> = OnceLock::new();
    *HAZIR.get_or_init(|| gst::init().is_ok())
}

/// Medyayı geçici dosyaya yazar (aynı içerik bir kez yazılır).
pub fn gecici_dosya(bayt: &[u8], uzanti: &str) -> Option<PathBuf> {
    let dizin = std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from).unwrap_or_else(std::env::temp_dir).join("yazit-medya");
    std::fs::create_dir_all(&dizin).ok()?;
    let mut h = DefaultHasher::new();
    bayt.hash(&mut h);
    let yol = dizin.join(format!("{:016x}.{}", h.finish(), uzanti.trim_matches(|c: char| !c.is_ascii_alphanumeric())));
    if std::fs::metadata(&yol).map(|m| m.len()).ok() != Some(bayt.len() as u64) {
        std::fs::write(&yol, bayt).ok()?;
    }
    Some(yol)
}

fn rgba_sink() -> gst_app::AppSink {
    gst_app::AppSink::builder().caps(&gst_video::VideoCapsBuilder::new().format(gst_video::VideoFormat::Rgba).build()).max_buffers(2).drop(true).build()
}

/// Örnekteki kareyi sıkı RGBA'ya kopyalar.
fn kare_cikar(ornek: &gst::Sample) -> Option<Kare> {
    let caps = ornek.caps()?;
    let bilgi = gst_video::VideoInfo::from_caps(caps).ok()?;
    let tampon = ornek.buffer()?;
    let kare = gst_video::VideoFrameRef::from_buffer_ref_readable(tampon, &bilgi).ok()?;
    let (en, boy) = (bilgi.width(), bilgi.height());
    let adim = *kare.plane_stride().first()? as usize;
    let veri = kare.plane_data(0).ok()?;
    let satir = en as usize * 4;
    let mut v = Vec::with_capacity(satir * boy as usize);
    for y in 0..boy as usize {
        v.extend_from_slice(veri.get(y * adim..y * adim + satir)?);
    }
    Some(Kare { en, boy, veri: v })
}

fn uri(yol: &Path) -> Option<String> {
    gst::glib::filename_to_uri(yol, None).ok().map(|u| u.to_string())
}

/// Videonun posteri: yaklaşık birinci saniyedeki kare.
pub fn ilk_kare(yol: &Path) -> Option<Kare> {
    if !hazir() {
        return None;
    }
    let oynat = gst::ElementFactory::make("playbin").property("uri", uri(yol)?).build().ok()?;
    let sink = rgba_sink();
    oynat.set_property("video-sink", &sink);
    oynat.set_property("audio-sink", gst::ElementFactory::make("fakesink").build().ok()?);
    let sonuc = (|| {
        oynat.set_state(gst::State::Paused).ok()?;
        let (r, _, _) = oynat.state(gst::ClockTime::from_seconds(8));
        r.ok()?;
        let sure = oynat.query_duration::<gst::ClockTime>();
        if sure.is_some_and(|s| s > gst::ClockTime::from_seconds(3)) {
            let _ = oynat.seek_simple(gst::SeekFlags::FLUSH | gst::SeekFlags::KEY_UNIT, gst::ClockTime::from_seconds(1));
            let _ = oynat.state(gst::ClockTime::from_seconds(5));
        }
        let ornek = sink.try_pull_preroll(gst::ClockTime::from_seconds(3))?;
        kare_cikar(&ornek)
    })();
    let _ = oynat.set_state(gst::State::Null);
    sonuc
}

pub struct Oynatici {
    oynat: gst::Element,
    son: Arc<Mutex<Option<Kare>>>,
    dongu: bool,
    oynuyor: bool,
    bitti: bool,
}

impl Oynatici {
    pub fn yeni(m: &Medya) -> Result<Oynatici, String> {
        if !hazir() {
            return Err(tr("GStreamer başlatılamadı").into());
        }
        let yol = gecici_dosya(&m.bayt, &m.uzanti).ok_or(tr("geçici dosya yazılamadı"))?;
        let oynat = gst::ElementFactory::make("playbin").property("uri", uri(&yol).ok_or(tr("dosya yolu"))?).build().map_err(|_| tr("playbin yok (gstreamer1.0-plugins-base)").to_string())?;
        let son: Arc<Mutex<Option<Kare>>> = Arc::new(Mutex::new(None));
        if m.video {
            let sink = rgba_sink();
            let s2 = son.clone();
            sink.set_callbacks(
                gst_app::AppSinkCallbacks::builder()
                    .new_sample(move |s| {
                        let ornek = s.pull_sample().map_err(|_| gst::FlowError::Eos)?;
                        if let Some(k) = kare_cikar(&ornek) {
                            if let Ok(mut y) = s2.lock() {
                                *y = Some(k);
                            }
                        }
                        Ok(gst::FlowSuccess::Ok)
                    })
                    .build(),
            );
            oynat.set_property("video-sink", &sink);
        } else if let Ok(f) = gst::ElementFactory::make("fakesink").build() {
            oynat.set_property("video-sink", f);
        }
        Ok(Oynatici { oynat, son, dongu: m.dongu, oynuyor: false, bitti: false })
    }

    pub fn oynat(&mut self) {
        if self.bitti {
            let _ = self.oynat.seek_simple(gst::SeekFlags::FLUSH | gst::SeekFlags::KEY_UNIT, gst::ClockTime::ZERO);
            self.bitti = false;
        }
        self.oynuyor = self.oynat.set_state(gst::State::Playing).is_ok();
    }

    pub fn duraklat(&mut self) {
        let _ = self.oynat.set_state(gst::State::Paused);
        self.oynuyor = false;
    }

    pub fn oynuyor(&self) -> bool {
        self.oynuyor
    }

    /// Gelen son kare (alınınca boşalır).
    pub fn kare_al(&self) -> Option<Kare> {
        self.son.lock().ok()?.take()
    }

    /// Veri yolu iletileri: bitince döngüdeyse baştan; hata olursa iletisi.
    pub fn yokla(&mut self) -> Option<String> {
        let veri_yolu = self.oynat.bus()?;
        while let Some(ileti) = veri_yolu.pop_filtered(&[gst::MessageType::Eos, gst::MessageType::Error]) {
            match ileti.view() {
                gst::MessageView::Eos(..) => {
                    if self.dongu {
                        let _ = self.oynat.seek_simple(gst::SeekFlags::FLUSH | gst::SeekFlags::KEY_UNIT, gst::ClockTime::ZERO);
                    } else {
                        let _ = self.oynat.set_state(gst::State::Paused);
                        self.oynuyor = false;
                        self.bitti = true;
                    }
                }
                gst::MessageView::Error(e) => {
                    let _ = self.oynat.set_state(gst::State::Null);
                    self.oynuyor = false;
                    self.bitti = true;
                    return Some(e.error().to_string());
                }
                _ => {}
            }
        }
        None
    }
}

impl Drop for Oynatici {
    fn drop(&mut self) {
        let _ = self.oynat.set_state(gst::State::Null);
        // Durum değişikliği bitsin (iş parçacıkları kapansın).
        let _ = self.oynat.state(gst::ClockTime::from_mseconds(500));
    }
}

#[cfg(test)]
mod testler {
    /// YAZIT_VIDEO=/yol/video.mp4 cargo test ilk_kare -- --ignored
    #[test]
    #[ignore]
    fn ilk_kare() {
        let yol = std::env::var("YAZIT_VIDEO").unwrap();
        let k = super::ilk_kare(std::path::Path::new(&yol)).expect("kare");
        assert!(k.en > 0 && k.boy > 0);
        assert_eq!(k.veri.len(), (k.en * k.boy * 4) as usize);
    }
}
