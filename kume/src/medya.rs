//! Simge ve ekran görüntüsü indirme: ~/.cache/kume/medya/ altında önbellek,
//! birkaç arka plan iş parçacığı, arayüz iş parçacığında resim önbelleği.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::Duration;

fn dizin() -> PathBuf {
    let c = std::env::var_os("XDG_CACHE_HOME").map(PathBuf::from).or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".cache"))).unwrap_or_else(|| PathBuf::from("/tmp"));
    c.join("kume").join("medya")
}

/// Adresin önbellekteki dosyası (FNV-1a özeti + uzantı).
pub fn onbellek_yolu(url: &str) -> PathBuf {
    let mut h: u64 = 0xcbf29ce484222325;
    for b in url.bytes() {
        h ^= b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    let uzanti = Path::new(url.split('?').next().unwrap_or(url)).extension().and_then(|e| e.to_str()).filter(|e| e.len() <= 4).unwrap_or("png");
    dizin().join(format!("{h:016x}.{uzanti}"))
}

struct Indirici {
    gonder: Sender<String>,
    istenen: Arc<Mutex<HashSet<String>>>,
}

thread_local! {
    static INDIRICI: RefCell<Option<Indirici>> = const { RefCell::new(None) };
    static RESIMLER: RefCell<HashMap<PathBuf, Option<slint::Image>>> = RefCell::new(HashMap::new());
}

/// İndiriciyi başlatır; her indirme bitince `bitti(url)` arayüz iş parçacığında çağrılır.
pub fn kur(bitti: impl Fn(String) + Send + Sync + Clone + 'static) {
    let _ = std::fs::create_dir_all(dizin());
    let (gonder, al) = channel::<String>();
    let al = Arc::new(Mutex::new(al));
    let istenen = Arc::new(Mutex::new(HashSet::new()));
    let ajan = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(30)))
        .user_agent("Kume/0.1")
        .build()
        .new_agent();
    for _ in 0..4 {
        let al: Arc<Mutex<Receiver<String>>> = al.clone();
        let ajan = ajan.clone();
        let bitti = bitti.clone();
        std::thread::spawn(move || loop {
            let url = {
                let r = al.lock().unwrap();
                match r.recv() {
                    Ok(u) => u,
                    Err(_) => return,
                }
            };
            match indir(&ajan, &url) {
                Ok(()) => {
                    let b = bitti.clone();
                    let _ = slint::invoke_from_event_loop(move || b(url));
                }
                Err(e) => eprintln!("kume: {url} indirilemedi: {e}"),
            }
        });
    }
    INDIRICI.with(|i| *i.borrow_mut() = Some(Indirici { gonder, istenen }));
}

fn getir(ajan: &ureq::Agent, url: &str) -> Result<Vec<u8>, String> {
    let mut yanit = ajan.get(url).call().map_err(|e| e.to_string())?;
    yanit.body_mut().with_config().limit(20 * 1024 * 1024).read_to_vec().map_err(|e| e.to_string())
}

/// Debian medya sunucusu yeniden üretilince adreslerdeki 32 haneli karma
/// dizini değişir; yerel AppStream verisi eskiyse üst dizinin listesinden
/// güncel karmaları bulup aynı dosyayı onlarda dener.
fn karma_yedegi(ajan: &ureq::Agent, url: &str) -> Option<Vec<u8>> {
    let parcalar: Vec<&str> = url.split('/').collect();
    let i = parcalar.iter().rposition(|p| p.len() == 32 && p.bytes().all(|b| b.is_ascii_hexdigit()))?;
    let ust = parcalar[..i].join("/") + "/";
    let liste = String::from_utf8(getir(ajan, &ust).ok()?).ok()?;
    let mut karmalar: Vec<&str> = liste
        .split("href=\"")
        .skip(1)
        .filter_map(|h| h.split('"').next())
        .map(|h| h.trim_end_matches('/'))
        .filter(|h| h.len() == 32 && h.bytes().all(|b| b.is_ascii_hexdigit()) && *h != parcalar[i])
        .collect();
    karmalar.dedup();
    for k in karmalar.into_iter().rev().take(3) {
        let mut p = parcalar.clone();
        p[i] = k;
        if let Ok(v) = getir(ajan, &p.join("/")) {
            return Some(v);
        }
        // Ekran görüntüsünün boyları da değişmiş olabilir: aynı görüntünün
        // sunucudaki en yakın boyunu seç.
        let dosya = *p.last()?;
        let dizin = p[..p.len() - 1].join("/") + "/";
        let liste = String::from_utf8(getir(ajan, &dizin).ok()?).ok()?;
        if let Some(ad) = en_yakin_boy(dosya, &liste) {
            if let Ok(v) = getir(ajan, &format!("{dizin}{ad}")) {
                return Some(v);
            }
        }
    }
    None
}

/// "image-1_624x466@1.png" için dizin listesinden aynı görüntünün en yakın
/// genişlikteki dosyası; yalnız özgünü varsa o.
fn en_yakin_boy(dosya: &str, liste: &str) -> Option<String> {
    let (onek, kalan) = dosya.split_once('_')?;
    let hedef: i64 = kalan.split('x').next()?.parse().ok()?;
    let adlar: Vec<&str> = liste.split("href=\"").skip(1).filter_map(|h| h.split('"').next()).filter(|h| h.starts_with(&format!("{onek}_"))).collect();
    let genislik = |a: &str| a.split_once('_').and_then(|(_, k)| k.split('x').next()?.parse::<i64>().ok());
    adlar
        .iter()
        .filter_map(|a| genislik(a).map(|w| (w, *a)))
        // Küçükler bulanık görünür: hedefin yarısından küçükleri ancak başka yoksa.
        .min_by_key(|(w, _)| if *w * 2 < hedef { 100_000 + (hedef - w) } else { (w - hedef).abs() })
        .filter(|(w, _)| *w * 2 >= hedef)
        .map(|(_, a)| a.to_string())
        .or_else(|| adlar.iter().find(|a| a.contains("_orig")).map(|a| a.to_string()))
}

fn indir(ajan: &ureq::Agent, url: &str) -> Result<(), String> {
    let hedef = onbellek_yolu(url);
    if hedef.exists() {
        return Ok(());
    }
    let veri = match getir(ajan, url) {
        Ok(v) => v,
        Err(e) if e.contains("404") => karma_yedegi(ajan, url).ok_or(e)?,
        Err(e) => return Err(e),
    };
    let gecici = hedef.with_extension("indiriliyor");
    std::fs::write(&gecici, &veri).map_err(|e| e.to_string())?;
    std::fs::rename(&gecici, &hedef).map_err(|e| e.to_string())
}

/// Önbellekte varsa resmi döndürür, yoksa indirmeyi sıraya koyar.
pub fn uzak(url: &str) -> Option<slint::Image> {
    let y = onbellek_yolu(url);
    if y.exists() {
        return yerel(&y);
    }
    INDIRICI.with(|i| {
        if let Some(i) = i.borrow().as_ref() {
            if i.istenen.lock().unwrap().insert(url.to_string()) {
                let _ = i.gonder.send(url.to_string());
            }
        }
    });
    None
}

/// Diskteki resmi (önbellekli) yükler.
pub fn yerel(y: &Path) -> Option<slint::Image> {
    if let Some(r) = RESIMLER.with(|m| m.borrow().get(y).cloned()) {
        return r;
    }
    let r = slint::Image::load_from_path(y).ok().filter(|i| i.size().width > 0);
    RESIMLER.with(|m| {
        let mut m = m.borrow_mut();
        if m.len() > 4000 {
            m.clear();
        }
        m.insert(y.to_path_buf(), r.clone());
    });
    r
}

#[cfg(test)]
mod testler {
    #[test]
    fn boy_secimi() {
        let l = r#"<a href="image-1_224x167@1.png"> <a href="image-1_orig.png"> <a href="image-2_752x500@1.png"> <a href="image-2_624x400@1.png">"#;
        assert_eq!(super::en_yakin_boy("image-1_624x466@1.png", l).as_deref(), Some("image-1_orig.png"));
        assert_eq!(super::en_yakin_boy("image-2_624x466@1.png", l).as_deref(), Some("image-2_624x400@1.png"));
    }
}
