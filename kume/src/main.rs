//! Küme — Debian için dokunmatik dostu uygulama mağazası.
//!
//! Arayüz iş parçacığı yalnız modelleri günceller; katalog yükleme,
//! simülasyon, güncelleme arama ve kurulum işleri arka planda yürür ve
//! sonuçlarını `slint::invoke_from_event_loop` ile geri yollar.

mod diller;
mod medya;

use bacak_sdk::dil::{cozumle, tr, trf};
use std::cell::RefCell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::Duration;

use kume::apt::{self, Eylem, Plan};
use kume::katalog::{boyut_yazi, katla, EkUygulama, Katalog, Kategori, Kaynak, Sonuc, Suzgec, Uygulama, KATEGORILER};
use kume::koruma::{self, Karar};
use kume::kuyruk::{Hedef, Is, IsTuru, Kuyruk, KuyrukOlayi};
use kume::protokol::{self, Asama, Komut};
use kume::{deb822, flatpak, gecmis};
use slint::{Color, ComponentHandle, Model, ModelRc, SharedString, VecModel};

slint::include_modules!();

/// "Tümünü güncelle" işinin anahtarı.
const TUMU: &str = "*tumu*";
/// "Paket listesini yenile" işinin anahtarı.
const LISTE: &str = "*liste*";
/// Uyarı çubuğundan `appstream` kurma işinin anahtarı.
const APPSTREAM: &str = "*appstream*";

struct CalisanIs {
    is: Is,
    calisiyor: bool,
    asama: Asama,
    yuzde: f32,
    hiz: f64,
    metin: String,
}

struct Detay {
    anahtar: String,
    u: Uygulama,
    /// Hesaplanan boyut (Flatpak): bilgi şeridinde gösterilir.
    boyut: Option<String>,
    plan: Option<Plan>,
    karar: Option<Karar>,
    /// Flatpak izin özeti: kurulum yalnız bu başarıyla okunup gösterildiyse yapılır.
    flatpak_izin: Option<Result<Vec<String>, String>>,
    ekranlar: Vec<String>,
}

/// Onay penceresinin yanıtını bekleyen iş.
enum Bekleyen {
    Kur { anahtar: String, indirme: u64 },
    Kaldir { anahtar: String, onayli: bool },
    TumunuGuncelle { indirme: u64 },
    /// İzinleri artan ya da okunamayan Flatpak güncellemeleri: (anahtar, ad, kimlik).
    FlatpakGuncelle(Vec<(String, String, String)>),
}

#[derive(Default)]
struct Secimler {
    editor: Vec<String>,
    dokunmatik: Vec<String>,
    egitim: Vec<String>,
    /// AppStream yayımlamayan dağıtım deposu: raf başlığı, alt yazı, uygulamalar.
    depo_ad: String,
    depo_alt: String,
    depo: Vec<EkUygulama>,
    /// apt liste dosyası adında geçen parça (depodaki tüm paketler için).
    depo_kaynak: String,
    depo_haric: Vec<String>,
}

struct Modeller {
    raflar: Vec<Rc<VecModel<Kart>>>,
    sonuclar: Rc<VecModel<Kart>>,
    kategori: Rc<VecModel<Kart>>,
    kurulular: Rc<VecModel<Kart>>,
    guncellemeler: Rc<VecModel<Kart>>,
    isler: Rc<VecModel<IsSatiri>>,
    gecmis: Rc<VecModel<GecmisSatiri>>,
    ekranlar: Rc<VecModel<EkranResmi>>,
}

struct Durum {
    ui: slint::Weak<KumePenceresi>,
    k: Katalog,
    yuklu: bool,
    kuyruk: Kuyruk,
    isler: Vec<CalisanIs>,
    sonraki_no: u64,
    detay: Option<Detay>,
    bekleyen: Option<Bekleyen>,
    debler: HashMap<String, Uygulama>,
    secimler: Secimler,
    m: Modeller,
    gunun: Option<String>,
    /// Depo rafındaki uygulamaların sırası (secimler.json düzeninde).
    depo_sira: Vec<usize>,
    ara_zaman: slint::Timer,
    bildirim_zaman: slint::Timer,
    tazele_zaman: slint::Timer,
    /// Depo değişikliği denetimi (`DEPO_DENETIM` aralıkla).
    depo_zaman: slint::Timer,
    depo_denetim_suruyor: bool,
    acilabilir: HashMap<String, bool>,
    /// Açılışta istenen .deb dosyası (katalog yüklenince açılır).
    acilacak_deb: Option<PathBuf>,
    guncelleme_suruyor: bool,
}

thread_local! {
    static DURUM: RefCell<Option<Durum>> = const { RefCell::new(None) };
}

/// Durumla çalış; iç içe çağrıda (durum zaten ödünçteyse) iş bir sonraki
/// olay döngüsü turuna ertelenir.
fn ile(f: impl FnOnce(&mut Durum) + 'static) {
    let f = RefCell::new(Some(f));
    let calisti = DURUM.with(|d| match d.try_borrow_mut() {
        Ok(mut d) => {
            if let (Some(d), Some(f)) = (d.as_mut(), f.borrow_mut().take()) {
                f(d);
            }
            true
        }
        Err(_) => false,
    });
    if !calisti {
        if let Some(f) = f.into_inner() {
            slint::Timer::single_shot(Duration::ZERO, move || ile(f));
        }
    }
}

fn arka<T: Send + 'static>(is: impl FnOnce() -> T + Send + 'static, sonra: impl FnOnce(&mut Durum, T) + Send + 'static) {
    std::thread::spawn(move || {
        let r = is();
        let _ = slint::invoke_from_event_loop(move || ile(move |d| sonra(d, r)));
    });
}

// ------------------------------------------------------------------ kart

const PALET: [u32; 10] = [0x1f7ae0, 0x2e7d4f, 0xc62828, 0x8e24aa, 0xef6c00, 0x00838f, 0x5d4037, 0x3949ab, 0xad1457, 0x558b2f];

fn renk(s: &str) -> Color {
    let h = s.bytes().fold(7u32, |a, b| a.wrapping_mul(31).wrapping_add(b as u32));
    let r = PALET[(h % PALET.len() as u32) as usize];
    Color::from_rgb_u8((r >> 16) as u8, (r >> 8) as u8, r as u8)
}

/// Sürümü gösterim için kısaltır: Debian dönemi (epoch, "4:") atılır.
/// Kuyruktaki işin metni aşama yerine geçen bir bekleme iletisi mi?
fn bekleme_metni(metin: &str) -> bool {
    let kilit = tr("Başka bir paket işlemi bitmeyi bekliyor ({}, {})");
    metin == tr("Yetki bekleniyor") || metin.starts_with(kilit.split('{').next().unwrap_or(kilit))
}

fn surum_yazi(s: &str) -> String {
    match s.split_once(':') {
        Some((e, kalan)) if !e.is_empty() && e.bytes().all(|b| b.is_ascii_digit()) => kalan.to_string(),
        _ => s.to_string(),
    }
}

fn harf(ad: &str) -> String {
    ad.chars()
        .find(|c| c.is_alphanumeric())
        .map(|c| match c {
            'i' => "İ".to_string(),
            c => c.to_uppercase().collect(),
        })
        .unwrap_or_else(|| "?".into())
}

impl Durum {
    fn ui(&self) -> Option<KumePenceresi> {
        self.ui.upgrade()
    }

    fn uygulama(&self, anahtar: &str) -> Option<Uygulama> {
        if let Some(u) = self.debler.get(anahtar) {
            return Some(u.clone());
        }
        self.k.uygulama(anahtar)
    }

    /// Birleştirilmiş kayıtta kurulu olan kaynak öne alınır.
    fn etkin(&self, u: Uygulama) -> Uygulama {
        if !self.k.kurulu_mu(&u) {
            if let Some(j) = u.alternatif {
                let a = &self.k.uygulamalar[j];
                if self.k.kurulu_mu(a) {
                    return a.clone();
                }
            }
        }
        u
    }

    fn simge(&mut self, u: &Uygulama) -> Option<slint::Image> {
        if let Some(y) = &u.simge_yerel {
            if let Some(i) = medya::yerel(y) {
                return Some(i);
            }
        }
        if let Some(s) = &u.simge_stok {
            if let Some(i) = bacak_sdk::simge::bul(s, 128).and_then(|y| medya::yerel(&y)) {
                return Some(i);
            }
            // Temada yoksa (paket kurulu değil): Küme ile gelen simge.
            if let Some(i) = yedek_simge(s).and_then(|y| medya::yerel(&y)) {
                return Some(i);
            }
        }
        if let Some(url) = &u.simge_uzak {
            if let Some(i) = medya::uzak(url) {
                return Some(i);
            }
        }
        // Kurulu uygulama: .desktop dosyasındaki simge.
        if let Some(id) = &u.masaustu {
            if self.k.kurulu_mu(u) {
                if let Some(a) = bacak_sdk::masaustu::uygulama(id) {
                    return bacak_sdk::simge::bul(&a.simge, 128).and_then(|y| medya::yerel(&y));
                }
            }
        }
        None
    }

    fn acilabilir_mi(&mut self, u: &Uygulama) -> bool {
        if !self.k.kurulu_mu(u) {
            return false;
        }
        if u.flatpak_mi() {
            return true;
        }
        let Some(id) = &u.masaustu else { return false };
        if let Some(&v) = self.acilabilir.get(id) {
            return v;
        }
        let v = bacak_sdk::masaustu::uygulama(id).is_some();
        self.acilabilir.insert(id.clone(), v);
        v
    }

    fn is_durumu(&self, u: &Uygulama) -> Option<&CalisanIs> {
        self.isler.iter().find(|c| c.is.anahtar == u.anahtar || (c.is.anahtar == TUMU && !u.flatpak_mi() && self.k.guncelleme(u).is_some()))
    }

    fn kart(&mut self, u: Uygulama) -> Kart {
        let u = self.etkin(u);
        let simge = self.simge(&u);
        let (durum, ilerleme) = match self.is_durumu(&u) {
            Some(c) if c.calisiyor => (4, c.yuzde),
            Some(_) => (3, 0.0),
            None if self.k.guncelleme(&u).is_some() => (2, 0.0),
            None if self.k.kurulu_mu(&u) => (1, 0.0),
            None => (0, 0.0),
        };
        let kaynak = match (&u.kaynak, u.alternatif) {
            (Some(Kaynak::Apt), Some(_)) | (Some(Kaynak::Flatpak(_)), Some(_)) => "APT · Flatpak".to_string(),
            (Some(k), None) => k.etiket().to_string(),
            _ => String::new(),
        };
        let ek = match &u.kaynak {
            Some(Kaynak::Apt) => self.k.paketler.get(&u.paket).map(|p| boyut_yazi(p.boyut)).unwrap_or_default(),
            Some(Kaynak::Deb(y)) => std::fs::metadata(y).map(|m| boyut_yazi(m.len())).unwrap_or_default(),
            _ => String::new(),
        };
        Kart {
            anahtar: u.anahtar.clone().into(),
            ad: u.ad.clone().into(),
            ozet: tr(&u.ozet).into(),
            simge_dolu: simge.is_some(),
            simge: simge.unwrap_or_default(),
            harf: harf(&u.ad).into(),
            renk: renk(&u.ad),
            kaynak: kaynak.into(),
            durum,
            ilerleme: ilerleme / 100.0,
            ek: ek.into(),
            acilabilir: self.acilabilir_mi(&u),
        }
    }

    fn kart_anahtar(&mut self, anahtar: &str) -> Option<Kart> {
        let u = self.uygulama(anahtar)?;
        Some(self.kart(u))
    }

    fn kart_sira(&mut self, i: usize) -> Kart {
        let u = self.k.uygulamalar[i].clone();
        self.kart(u)
    }

    fn bildir(&mut self, metin: impl Into<String>, hata: bool) {
        let Some(ui) = self.ui() else { return };
        let g = ui.global::<Kume>();
        g.set_bildirim(metin.into().into());
        g.set_bildirim_hata(hata);
        let zayif = self.ui.clone();
        self.bildirim_zaman.start(slint::TimerMode::SingleShot, Duration::from_secs(if hata { 10 } else { 5 }), move || {
            if let Some(ui) = zayif.upgrade() {
                ui.global::<Kume>().set_bildirim("".into());
            }
        });
    }
}

// ------------------------------------------------------------------ raflar

/// Günlük değişen, belirlenimci karıştırma.
fn karistir<T>(v: &mut [T], tohum: u64) {
    let mut x = tohum.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
    for i in (1..v.len()).rev() {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        v.swap(i, (x % (i as u64 + 1)) as usize);
    }
}

/// Depo değişikliği denetim aralığı (Küme açıkken).
const DEPO_DENETIM: Duration = Duration::from_secs(180);

/// Bu `InRelease` için yenileme zaten denendi mi; denenmediyse kaydeder.
/// apt yeni listeyi alamazsa (ör. önbellek, imza) yerel kopya farklı kalır:
/// aynı uzak sürüm için her denetimde yeniden `apt-get update` çalışmasın.
fn denenmis_surum(url: &str, uzak: &[u8]) -> bool {
    use std::hash::{Hash, Hasher};
    static DENENEN: std::sync::Mutex<Vec<(String, u64)>> = std::sync::Mutex::new(Vec::new());
    let mut h = std::collections::hash_map::DefaultHasher::new();
    uzak.hash(&mut h);
    let ozet = h.finish();
    let mut v = DENENEN.lock().unwrap_or_else(|e| e.into_inner());
    if v.iter().any(|(u, o)| u == url && *o == ozet) {
        return true;
    }
    v.retain(|(u, _)| u != url);
    v.push((url.to_string(), ozet));
    false
}

/// AppStream yayımlamayan depodaki uygulamaların Küme paketiyle gelen simgeleri
/// (`/usr/share/kume/simgeler/<ad>.svg|png`): uygulama kurulmadan da görünsün.
fn yedek_simge(ad: &str) -> Option<PathBuf> {
    if ad.is_empty() || ad.contains('/') {
        return None;
    }
    let dizinler = [PathBuf::from("/usr/share/kume/simgeler"), PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/paket/simgeler"))];
    dizinler.iter().flat_map(|d| ["svg", "png"].map(|u| d.join(format!("{ad}.{u}")))).find(|y| y.is_file())
}

fn secimleri_oku() -> Secimler {
    let mut yollar = Vec::new();
    if let Some(c) = std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from).or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config"))) {
        yollar.push(c.join("kume/secimler.json"));
    }
    yollar.push(PathBuf::from("/usr/share/kume/secimler.json"));
    yollar.push(PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/paket/secimler.json")));
    for y in yollar {
        let Some(j) = std::fs::read_to_string(&y).ok().and_then(|m| serde_json::from_str::<serde_json::Value>(&m).ok()) else { continue };
        let liste = |k: &str| j[k].as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(str::to_string)).collect()).unwrap_or_default();
        let metin = |v: &serde_json::Value, k: &str| v[k].as_str().unwrap_or("").to_string();
        let d = &j["depo"];
        let depo = d["uygulamalar"]
            .as_array()
            .map(|a| {
                a.iter()
                    .filter(|v| !metin(v, "paket").is_empty())
                    .map(|v| EkUygulama {
                        paket: metin(v, "paket"),
                        ad: metin(v, "ad"),
                        ozet: metin(v, "ozet"),
                        kategori: Kategori::koddan(&metin(v, "kategori")),
                        simge: metin(v, "simge"),
                        masaustu: metin(v, "masaustu"),
                        anahtarlar: v["anahtarlar"].as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(str::to_string)).collect()).unwrap_or_default(),
                    })
                    .collect()
            })
            .unwrap_or_default();
        return Secimler { editor: liste("editor"), dokunmatik: liste("dokunmatik"), egitim: liste("egitim"), depo_ad: metin(d, "ad"), depo_alt: metin(d, "aciklama"), depo,
            depo_kaynak: metin(d, "kaynak"),
            depo_haric: d["haric"].as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(str::to_string)).collect()).unwrap_or_default(),
        };
    }
    Secimler::default()
}

impl Durum {
    /// Kimlik ya da paket adından görünür uygulama sırası.
    fn kimlikten(&self, id: &str) -> Option<usize> {
        let k = &self.k;
        let i = k
            .anahtar_sira
            .get(&format!("apt:{id}"))
            .or_else(|| k.anahtar_sira.get(&format!("apt:{id}.desktop")))
            .or_else(|| k.anahtar_sira.get(&format!("flatpak:{id}")))
            .or_else(|| k.paket_uygulama.get(id))
            .copied()?;
        let u = &k.uygulamalar[i];
        Some(if u.gizli { u.alternatif.unwrap_or(i) } else { i })
    }

    fn kaliteli(&self, i: usize) -> bool {
        let u = &self.k.uygulamalar[i];
        !u.gizli && !u.ekranlar.is_empty() && (u.simge_yerel.is_some() || u.simge_uzak.is_some()) && !u.ozet.is_empty()
    }

    fn raf(&mut self, baslik: &str, alt: &str, siralar: Vec<usize>) -> Option<Raf> {
        self.raf_sinirli(baslik, alt, siralar, 18)
    }

    /// `sinir` kart en çok; dağıtım deposu rafı sınırsızdır (sonradan eklenenler sonda kalır).
    fn raf_sinirli(&mut self, baslik: &str, alt: &str, siralar: Vec<usize>, sinir: usize) -> Option<Raf> {
        let mut gorulen = std::collections::HashSet::new();
        let siralar: Vec<usize> = siralar.into_iter().filter(|i| gorulen.insert(*i)).take(sinir).collect();
        if siralar.len() < 3 {
            return None;
        }
        let kartlar: Vec<Kart> = siralar.into_iter().map(|i| self.kart_sira(i)).collect();
        let m = Rc::new(VecModel::from(kartlar));
        self.m.raflar.push(m.clone());
        Some(Raf { baslik: baslik.into(), alt: alt.into(), kartlar: ModelRc::from(m) })
    }

    fn kategori_secimi(&self, kat: &[Kategori], tohum: u64) -> Vec<usize> {
        let mut v: Vec<usize> = (0..self.k.uygulamalar.len()).filter(|&i| self.k.uygulamalar[i].kategori.is_some_and(|k| kat.contains(&k)) && self.kaliteli(i)).collect();
        karistir(&mut v, tohum);
        v
    }

    fn kesfeti_kur(&mut self) {
        let Some(ui) = self.ui() else { return };
        let g = ui.global::<Kume>();
        let gun = (gecmis::simdi() / 86400) as u64;
        self.m.raflar.clear();

        // Günün uygulaması: en az iki ekran görüntüsü olanlardan.
        let mut adaylar: Vec<usize> = (0..self.k.uygulamalar.len()).filter(|&i| self.kaliteli(i) && self.k.uygulamalar[i].ekranlar.len() >= 2 && self.k.uygulamalar[i].aciklama.len() > 80).collect();
        karistir(&mut adaylar, gun);
        if let Some(&i) = adaylar.first() {
            let kart = self.kart_sira(i);
            let u = &self.k.uygulamalar[i];
            self.gunun = Some(u.anahtar.clone());
            g.set_gunun_aciklama(u.aciklama.lines().next().unwrap_or("").into());
            let resim = u.ekranlar.first().and_then(|e| medya::uzak(&e.kucuk));
            g.set_gunun_resim_dolu(resim.is_some());
            g.set_gunun_resim(resim.unwrap_or_default());
            g.set_gunun(kart);
            g.set_gunun_var(true);
        }

        let mut raflar = Vec::new();
        if !self.secimler.depo_ad.is_empty() {
            let (ad, alt) = (self.secimler.depo_ad.clone(), tr(&self.secimler.depo_alt).to_string());
            raflar.extend(self.raf_sinirli(&ad, &alt, self.depo_sira.clone(), usize::MAX));
        }
        let editor: Vec<usize> = self.secimler.editor.clone().iter().filter_map(|id| self.kimlikten(id)).collect();
        raflar.extend(self.raf(tr("Editörün Seçimi"), tr("Ekibimizin önerdikleri"), editor));

        let mut dokunmatik: Vec<usize> = self.secimler.dokunmatik.clone().iter().filter_map(|id| self.kimlikten(id)).collect();
        let mut ek: Vec<usize> = (0..self.k.uygulamalar.len())
            .filter(|&i| {
                let u = &self.k.uygulamalar[i];
                self.kaliteli(i) && u.anahtarlar.iter().any(|a| matches!(katla(a).as_str(), "touch" | "touchscreen" | "dokunmatik" | "tablet" | "stylus" | "pen" | "kalem" | "drawing"))
            })
            .collect();
        karistir(&mut ek, gun + 1);
        dokunmatik.extend(ek);
        raflar.extend(self.raf(tr("Popüler Dokunmatik Araçlar"), tr("Parmak ve kalemle rahat kullanılanlar"), dokunmatik));

        let mut egitim: Vec<usize> = self.secimler.egitim.clone().iter().filter_map(|id| self.kimlikten(id)).collect();
        egitim.extend(self.kategori_secimi(&[Kategori::Egitim], gun + 2));
        raflar.extend(self.raf(tr("Eğitim"), tr("Fen, matematik, dil ve daha fazlası"), egitim));

        let s = self.kategori_secimi(&[Kategori::Sistem, Kategori::Internet], gun + 3);
        raflar.extend(self.raf(tr("Sistem ve Ağ"), tr("Bakım, güvenlik ve bağlantı araçları"), s));
        let s = self.kategori_secimi(&[Kategori::Grafik, Kategori::Medya], gun + 4);
        raflar.extend(self.raf(tr("Yaratıcılık"), tr("Çizim, fotoğraf, ses ve video"), s));
        let s = self.kategori_secimi(&[Kategori::Ofis], gun + 5);
        raflar.extend(self.raf(tr("Ofis ve Verimlilik"), "", s));
        let s = self.kategori_secimi(&[Kategori::Oyun], gun + 6);
        raflar.extend(self.raf(tr("Oyunlar"), "", s));
        if self.k.flatpak_var {
            let mut v: Vec<usize> = (0..self.k.uygulamalar.len()).filter(|&i| self.k.uygulamalar[i].flatpak_mi() && self.kaliteli(i)).collect();
            karistir(&mut v, gun + 7);
            raflar.extend(self.raf(tr("Flathub'dan"), tr("Korumalı alanda çalışan Flatpak uygulamaları"), v));
        }
        g.set_raflar(ModelRc::from(Rc::new(VecModel::from(raflar))));

        // Kategoriler
        let renkler = [0x1f7ae0u32, 0xd81b60, 0x8e24aa, 0xef6c00, 0x2e7d4f, 0x3949ab, 0x00838f, 0x546e7a];
        let kk: Vec<KategoriKart> = KATEGORILER
            .iter()
            .enumerate()
            .map(|(i, k)| {
                let r = renkler[i];
                KategoriKart {
                    no: i as i32,
                    ad: k.ad().into(),
                    sayi: self.k.kategori_uygulamalari(*k).len() as i32,
                    renk: Color::from_rgb_u8((r >> 16) as u8, (r >> 8) as u8, r as u8),
                    yol: kategori_yolu(*k).into(),
                }
            })
            .collect();
        g.set_kategoriler(ModelRc::from(Rc::new(VecModel::from(kk))));
        let sk: Vec<Secenek> = KATEGORILER.iter().map(|k| Secenek { ad: k.ad().into(), secili: false }).collect();
        g.set_suzgec_kategoriler(ModelRc::from(Rc::new(VecModel::from(sk))));
    }

    fn kurululari_kur(&mut self) {
        let mut v = self.k.kurulu_uygulamalar();
        v.sort_by(|a, b| self.k.uygulamalar[*a].ara_ad.cmp(&self.k.uygulamalar[*b].ara_ad));
        let kartlar: Vec<Kart> = v.into_iter().map(|i| self.kart_sira(i)).collect();
        self.m.kurulular.set_vec(kartlar);
    }

    fn guncellemeleri_kur(&mut self) {
        let mut uyg = Vec::new();
        let mut paket = Vec::new();
        let mut indirme = 0u64;
        for g in self.k.guncellemeler.clone() {
            let anahtar = match &g.kaynak {
                Kaynak::Flatpak(_) => format!("flatpak:{}", g.paket),
                _ => {
                    indirme += self.k.paketler.get(&g.paket).map(|p| p.boyut).unwrap_or(0);
                    match self.k.paket_uygulama.get(&g.paket) {
                        Some(&i) => self.k.uygulamalar[i].anahtar.clone(),
                        None => format!("paket:{}", g.paket),
                    }
                }
            };
            let Some(mut kart) = self.kart_anahtar(&anahtar) else { continue };
            kart.ek = if g.eski.is_empty() {
                surum_yazi(&g.yeni)
            } else if g.eski == g.yeni {
                trf("{} (yeni yapı)", &[&surum_yazi(&g.yeni)])
            } else {
                format!("{} → {}", surum_yazi(&g.eski), surum_yazi(&g.yeni))
            }
            .into();
            if anahtar.starts_with("paket:") {
                paket.push(kart);
            } else {
                uyg.push(kart);
            }
        }
        let (nu, np) = (uyg.len(), paket.len());
        uyg.extend(paket);
        self.m.guncellemeler.set_vec(uyg);
        if let Some(ui) = self.ui() {
            let ozet = if nu + np == 0 {
                tr("Son denetim: az önce").to_string()
            } else {
                let mut s = Vec::new();
                if nu > 0 {
                    s.push(format!("{nu} uygulama"));
                }
                if np > 0 {
                    s.push(trf("{} sistem paketi", &[&np]));
                }
                format!("{}{}", s.join(", "), if indirme > 0 { format!("  ·  indirilecek {}", boyut_yazi(indirme)) } else { String::new() })
            };
            ui.global::<Kume>().set_guncelleme_ozeti(ozet.into());
        }
    }

    /// Kartların durum/ilerleme/simge alanlarını yeniden hesaplar.
    fn kartlari_tazele(&mut self) {
        let mut modeller: Vec<Rc<VecModel<Kart>>> = self.m.raflar.clone();
        modeller.extend([self.m.sonuclar.clone(), self.m.kategori.clone(), self.m.kurulular.clone(), self.m.guncellemeler.clone()]);
        for m in modeller {
            for r in 0..m.row_count() {
                let Some(eski) = m.row_data(r) else { continue };
                let Some(yeni) = self.kart_anahtar(&eski.anahtar) else { continue };
                let k = Kart { durum: yeni.durum, ilerleme: yeni.ilerleme, simge: yeni.simge, simge_dolu: yeni.simge_dolu, acilabilir: yeni.acilabilir, ..eski.clone() };
                if k != eski {
                    m.set_row_data(r, k);
                }
            }
        }
        let Some(ui) = self.ui() else { return };
        let g = ui.global::<Kume>();
        if let Some(a) = self.gunun.clone() {
            if let Some(k) = self.kart_anahtar(&a) {
                g.set_gunun(k);
            }
        }
        self.detay_tazele();
    }

    fn isleri_goster(&mut self) {
        let Some(ui) = self.ui() else { return };
        let g = ui.global::<Kume>();
        let satirlar: Vec<IsSatiri> = self
            .isler
            .iter()
            .map(|c| (c.is.clone(), c.calisiyor, c.asama, c.yuzde, c.hiz, c.metin.clone()))
            .collect::<Vec<_>>()
            .into_iter()
            .map(|(is, calisiyor, asama, yuzde, hiz, metin)| {
                let (simge, dolu, ad) = match self.uygulama(&is.anahtar) {
                    Some(u) => {
                        let s = self.simge(&u);
                        (s.clone().unwrap_or_default(), s.is_some(), is.ad.clone())
                    }
                    None => (Default::default(), false, is.ad.clone()),
                };
                let asama_metni = if bekleme_metni(&metin) { metin.clone() } else { asama.metin().to_string() };
                IsSatiri {
                    no: is.no as i32,
                    anahtar: is.anahtar.clone().into(),
                    ad: ad.clone().into(),
                    simge,
                    simge_dolu: dolu,
                    harf: harf(&ad).into(),
                    renk: renk(&ad),
                    eylem: is.tur.metin().into(),
                    asama: asama_metni.into(),
                    yuzde: yuzde / 100.0,
                    hiz: if hiz > 1.0 { format!("{}/sn", boyut_yazi(hiz as u64)) } else { String::new() }.into(),
                    calisiyor,
                }
            })
            .collect();
        self.m.isler.set_vec(satirlar);
        g.set_is_sayisi(self.isler.len() as i32);
        g.set_guncelleme_suruyor(self.isler.iter().any(|c| c.is.anahtar == TUMU || c.is.tur == IsTuru::Guncelle));
        g.set_appstream_suruyor(self.isler.iter().any(|c| c.is.anahtar == APPSTREAM || c.is.anahtar == LISTE));
        match self.isler.iter().find(|c| c.calisiyor) {
            Some(c) => {
                g.set_calisan_metin(format!("{} · {}%", c.is.ad, c.yuzde.round()).into());
                g.set_toplam_ilerleme(c.yuzde / 100.0);
            }
            None => {
                g.set_calisan_metin(trf("{} iş sırada", &[&self.isler.len()]).into());
                g.set_toplam_ilerleme(0.0);
            }
        }
    }

    fn gecmisi_goster(&mut self) {
        let v: Vec<GecmisSatiri> = gecmis::oku(200)
            .into_iter()
            .map(|k| GecmisSatiri { ad: k.ad.into(), eylem: tr(&k.eylem).into(), zaman: gecmis::tarih(k.zaman).into(), basarili: k.basarili, ileti: k.ileti.into(), kaynak: k.kaynak.into() })
            .collect();
        self.m.gecmis.set_vec(v);
    }
}

fn kategori_yolu(k: Kategori) -> &'static str {
    match k {
        Kategori::Internet => "M12 2C6.48 2 2 6.48 2 12s4.48 10 10 10 10-4.48 10-10S17.52 2 12 2zm-1 17.93c-3.95-.49-7-3.85-7-7.93 0-.62.08-1.21.21-1.79L9 15v1c0 1.1.9 2 2 2v1.93zm6.9-2.54c-.26-.81-1-1.39-1.9-1.39h-1v-3c0-.55-.45-1-1-1H8v-2h2c.55 0 1-.45 1-1V7h2c1.1 0 2-.9 2-2v-.41c2.93 1.19 5 4.06 5 7.41 0 2.08-.8 3.97-2.1 5.39z",
        Kategori::Medya => "M12 2C6.48 2 2 6.48 2 12s4.48 10 10 10 10-4.48 10-10S17.52 2 12 2zm-2 14.5v-9l6 4.5-6 4.5z",
        Kategori::Grafik => "M12 3c-4.97 0-9 4.03-9 9s4.03 9 9 9c.83 0 1.5-.67 1.5-1.5 0-.39-.15-.74-.39-1.01-.23-.26-.38-.61-.38-.99 0-.83.67-1.5 1.5-1.5H16c2.76 0 5-2.24 5-5 0-4.42-4.03-8-9-8zm-5.5 9c-.83 0-1.5-.67-1.5-1.5S5.67 9 6.5 9 8 9.67 8 10.5 7.33 12 6.5 12zm3-4C8.67 8 8 7.33 8 6.5S8.67 5 9.5 5s1.5.67 1.5 1.5S10.33 8 9.5 8zm5 0c-.83 0-1.5-.67-1.5-1.5S13.67 5 14.5 5s1.5.67 1.5 1.5S15.33 8 14.5 8zm3 4c-.83 0-1.5-.67-1.5-1.5S16.67 9 17.5 9s1.5.67 1.5 1.5-.67 1.5-1.5 1.5z",
        Kategori::Gelistirme => "M9.4 16.6L4.8 12l4.6-4.6L8 6l-6 6 6 6 1.4-1.4zm5.2 0l4.6-4.6-4.6-4.6L16 6l6 6-6 6-1.4-1.4z",
        Kategori::Ofis => "M14 2H6c-1.1 0-1.99.9-1.99 2L4 20c0 1.1.89 2 1.99 2H18c1.1 0 2-.9 2-2V8l-6-6zm2 16H8v-2h8v2zm0-4H8v-2h8v2zm-3-5V3.5L18.5 9H13z",
        Kategori::Egitim => "M5 13.18v4L12 21l7-3.82v-4L12 17l-7-3.82zM12 3L1 9l11 6 9-4.91V17h2V9L12 3z",
        Kategori::Oyun => "M21 6H3c-1.1 0-2 .9-2 2v8c0 1.1.9 2 2 2h18c1.1 0 2-.9 2-2V8c0-1.1-.9-2-2-2zm-10 7H8v3H6v-3H3v-2h3V8h2v3h3v2zm4.5 2c-.83 0-1.5-.67-1.5-1.5s.67-1.5 1.5-1.5 1.5.67 1.5 1.5-.67 1.5-1.5 1.5zm4-3c-.83 0-1.5-.67-1.5-1.5S18.67 9 19.5 9s1.5.67 1.5 1.5-.67 1.5-1.5 1.5z",
        Kategori::Sistem => "M22.7 19l-9.1-9.1c.9-2.3.4-5-1.5-6.9-2-2-5-2.4-7.4-1.3L9 6 6 9 1.6 4.7C.4 7.1.9 10.1 2.9 12.1c1.9 1.9 4.6 2.4 6.9 1.5l9.1 9.1c.4.4 1 .4 1.4 0l2.3-2.3c.5-.4.5-1.1.1-1.4z",
    }
}

// ------------------------------------------------------------------ arama

fn ara_calistir(d: &mut Durum) {
    let Some(ui) = d.ui() else { return };
    let g = ui.global::<Kume>();
    let sorgu = g.get_sorgu().to_string();
    let s = Suzgec {
        kategori: usize::try_from(g.get_suzgec_kategori()).ok().and_then(|i| KATEGORILER.get(i).copied()),
        flatpak: match g.get_suzgec_kaynak() {
            1 => Some(false),
            2 => Some(true),
            _ => None,
        },
        tum_paketler: g.get_tum_paketler(),
        yalniz_kurulu: g.get_yalniz_kurulu(),
    };
    let suzgecli = s.kategori.is_some() || s.flatpak.is_some() || s.yalniz_kurulu;
    if sorgu.trim().is_empty() && !suzgecli {
        d.m.sonuclar.set_vec(Vec::new());
        g.set_sonuc_metni(tr("Ad, açıklama ya da paket adıyla arayın; çiplerle daraltın.").into());
        return;
    }
    let sonuc = kume::katalog::ara(&d.k, &sorgu, &s, 300);
    let n = sonuc.len();
    let kartlar: Vec<Kart> = sonuc
        .into_iter()
        .filter_map(|r| match r {
            Sonuc::Uygulama(i) => Some(d.kart_sira(i)),
            Sonuc::Paket(ad) => d.kart_anahtar(&format!("paket:{ad}")),
        })
        .collect();
    d.m.sonuclar.set_vec(kartlar);
    g.set_sonuc_metni(match n {
        0 => tr("Sonuç bulunamadı. \"Tüm paketler\" çipiyle uygulama olmayan paketleri de arayabilirsiniz.").into(),
        300 => tr("İlk 300 sonuç").into(),
        n => trf("{} sonuç", &[&n]).into(),
    });
}

// ------------------------------------------------------------------ detay

impl Durum {
    fn detay_ac(&mut self, anahtar: &str) {
        self.detay_goster(anahtar, true);
    }

    /// `yonlendir`: birleştirilmiş kayıtta kurulu kaynağa geç (kaynak çipiyle
    /// seçimde geçilmez).
    fn detay_goster(&mut self, anahtar: &str, yonlendir: bool) {
        let Some(u) = self.uygulama(anahtar) else { return };
        let u = if yonlendir { self.etkin(u) } else { u };
        let Some(ui) = self.ui() else { return };
        let g = ui.global::<Kume>();
        let ekranlar: Vec<String> = u.ekranlar.iter().take(10).map(|e| e.kucuk.clone()).collect();
        let resimler: Vec<EkranResmi> = u
            .ekranlar
            .iter()
            .take(10)
            .map(|e| {
                // Galeri tam ekranda da aynı resmi kullanır (indirme payı düşük kalsın).
                let r = medya::uzak(&e.kucuk);
                EkranResmi { dolu: r.is_some(), resim: r.unwrap_or_default(), baslik: e.baslik.clone().into() }
            })
            .collect();
        self.m.ekranlar.set_vec(resimler);
        g.set_d_gelistirici(u.gelistirici.clone().into());
        g.set_d_aciklama(u.aciklama.clone().into());
        g.set_d_lisans(u.lisans.clone().into());
        g.set_d_site(u.site.clone().into());
        g.set_d_paket(match &u.kaynak {
            Some(Kaynak::Flatpak(r)) => format!("{} ({r})", u.flatpak_ref),
            Some(Kaynak::Deb(y)) => y.display().to_string(),
            _ => u.paket.clone(),
        }
        .into());
        g.set_d_surum(surum_yazi(&u.surum).into());
        let kaynaklar: Vec<Secenek> = if u.alternatif.is_some() {
            vec![Secenek { ad: "APT".into(), secili: !u.flatpak_mi() }, Secenek { ad: "Flatpak".into(), secili: u.flatpak_mi() }]
        } else {
            Vec::new()
        };
        g.set_d_kaynaklar(ModelRc::from(Rc::new(VecModel::from(kaynaklar))));
        g.set_d_ozet(ModelRc::default());
        g.set_d_izinler(ModelRc::default());
        g.set_d_ek_paketler(ModelRc::default());
        g.set_ek_paketler_acik(false);
        g.set_d_uyari("".into());
        g.set_d_korunan(false);
        g.set_d_engel(false);
        g.set_d_hesaplaniyor(true);
        self.detay = Some(Detay { anahtar: u.anahtar.clone(), u: u.clone(), boyut: None, plan: None, karar: None, flatpak_izin: None, ekranlar });
        self.detay_tazele();
        g.set_detay_acik(true);
        self.detay_hesapla();
    }

    /// Detay sayfasının kartını ve ilerlemesini günceller.
    fn detay_tazele(&mut self) {
        let Some(d) = &self.detay else { return };
        let u = d.u.clone();
        let boyut = d.boyut.clone();
        let mut kart = self.kart(u.clone());
        if let Some(b) = boyut {
            kart.ek = b.into();
        }
        let Some(ui) = self.ui() else { return };
        let g = ui.global::<Kume>();
        match self.is_durumu(&u) {
            Some(c) => {
                let asama = if bekleme_metni(&c.metin) { c.metin.clone() } else { c.asama.metin().to_string() };
                g.set_d_asama(asama.into());
                g.set_d_yuzde(c.yuzde / 100.0);
                g.set_d_hiz(if c.hiz > 1.0 { format!("{}/sn", boyut_yazi(c.hiz as u64)) } else { String::new() }.into());
            }
            None => {
                g.set_d_asama("".into());
                g.set_d_yuzde(0.0);
                g.set_d_hiz("".into());
            }
        }
        let mut kart = kart;
        kart.kaynak = u.kaynak.as_ref().map(|k| k.etiket()).unwrap_or("").into();
        g.set_d(kart);
    }

    /// Bağımlılık planı, sürümler, boyutlar ve izinler (arka planda).
    fn detay_hesapla(&mut self) {
        let Some(d) = &self.detay else { return };
        let u = d.u.clone();
        let anahtar = d.anahtar.clone();
        let kurulu = self.k.kurulu_mu(&u);
        enum Sonuc {
            Apt { plan: Result<Plan, String>, surum: (String, String) },
            Flatpak { boy: Option<(u64, u64, String)>, izin: Result<Vec<String>, String> },
        }
        let u2 = u.clone();
        arka(
            move || match &u2.kaynak {
                Some(Kaynak::Flatpak(r)) => Sonuc::Flatpak { boy: flatpak::boyutlar(&u2.paket, r), izin: flatpak::izinler(&u2.paket, r, kurulu) },
                Some(Kaynak::Deb(y)) => Sonuc::Apt { plan: apt::simule(&Eylem::Kur, &[y.display().to_string()]), surum: (String::new(), u2.surum.clone()) },
                _ => {
                    let e = if kurulu { Eylem::Kaldir } else { Eylem::Kur };
                    Sonuc::Apt { plan: apt::simule(&e, std::slice::from_ref(&u2.paket)), surum: apt::surumler(&u2.paket) }
                }
            },
            move |d, s| {
                if d.detay.as_ref().map(|x| x.anahtar.as_str()) != Some(anahtar.as_str()) {
                    return;
                }
                let Some(ui) = d.ui() else { return };
                let g = ui.global::<Kume>();
                g.set_d_hesaplaniyor(false);
                let mut ozet = Vec::new();
                let mut izin = Vec::new();
                let mut ek = Vec::new();
                let mut uyari = String::new();
                let mut korunan = false;
                let mut engel = false;
                match s {
                    Sonuc::Flatpak { boy, izin: iz } => {
                        let mut ortam = String::new();
                        if let Some((indir, disk, rt)) = boy {
                            ortam = rt;
                            let b = if kurulu || indir == 0 { disk } else { indir };
                            if b > 0 {
                                if let Some(x) = d.detay.as_mut() {
                                    x.boyut = Some(boyut_yazi(b));
                                }
                            }
                            if !kurulu && indir > 0 {
                                ozet.push(trf("İndirilecek: en çok {}", &[&boyut_yazi(indir)]));
                            }
                            if disk > 0 {
                                ozet.push(format!("{}: {}", if kurulu { tr("Diskte kapladığı") } else { tr("Diskte kaplayacak") }, boyut_yazi(disk)));
                            }
                        }
                        if !ortam.is_empty() {
                            let ad = ortam.split('/').next().unwrap_or(&ortam).to_string();
                            let surum = ortam.rsplit('/').next().unwrap_or("");
                            ozet.push(trf("Çalışma ortamı: {} {} (kurulu değilse o da indirilir)", &[&ad, &surum]));
                        }
                        match &iz {
                            Err(e) => {
                                izin.push(tr("İzinler okunamadı.").into());
                                uyari = trf("Uygulamanın izinleri okunamadı ({}); izinleri görülmeden kurulum yapılmaz.", &[&e]);
                            }
                            Ok(iz) => {
                                let dikkat = iz.iter().any(|x| x.starts_with(flatpak::dikkat()));
                                izin.push(if dikkat { tr("Korumalı alanda (sandbox) çalışır, ancak bazı izinleri bu sınırı aşar:") } else { tr("Korumalı alanda (sandbox) çalışır; erişimi aşağıdakilerle sınırlıdır:") }.into());
                                if iz.is_empty() {
                                    izin.push(tr("Özel bir izin istemiyor").into());
                                }
                                izin.extend(iz.iter().cloned());
                                if dikkat {
                                    uyari = tr("Bu uygulama korumalı alanın dışına çıkabilecek izinler istiyor (\"Dikkat\" ile işaretli). Yalnız güvendiğiniz uygulamaları kurun.").into();
                                }
                            }
                        }
                        if let Some(x) = d.detay.as_mut() {
                            x.flatpak_izin = Some(iz);
                        }
                    }
                    Sonuc::Apt { plan, surum: (kurulu_s, aday) } => {
                        if !aday.is_empty() || !kurulu_s.is_empty() {
                            let (ks, a) = (surum_yazi(&kurulu_s), surum_yazi(&aday));
                            let metin = if !ks.is_empty() && !a.is_empty() && ks != a { format!("{ks} → {a}") } else if !ks.is_empty() { ks } else { a };
                            g.set_d_surum(metin.into());
                        }
                        match plan {
                            Err(e) => {
                                uyari = e;
                            }
                            Ok(plan) => {
                                let karar = koruma::degerlendir(&plan, &d.k.kurulu);
                                if kurulu {
                                    let disk = d.k.kurulu.get(&u.paket).map(|p| p.kurulu_boyut * 1024).unwrap_or(0);
                                    if disk > 0 {
                                        ozet.push(trf("Diskte kapladığı: {}", &[&boyut_yazi(disk)]));
                                    }
                                    let n = plan.kaldirilacak.len();
                                    if n > 1 {
                                        ozet.push(trf("Kaldırılırsa {} paket daha kaldırılır", &[&(n - 1)]));
                                    }
                                    ek = plan.kaldirilacak.iter().filter(|(a, _)| *a != u.paket).map(|(a, s)| format!("{a} ({s})")).collect();
                                } else {
                                    // Yerel .deb'in kendisi indirilmez.
                                    let yerel = matches!(u.kaynak, Some(Kaynak::Deb(_)));
                                    let indir: u64 = plan.indirilecek().filter(|a| !(yerel && *a == u.paket)).filter_map(|a| d.k.paketler.get(a)).map(|p| p.boyut).sum();
                                    let disk: u64 = plan.indirilecek().filter_map(|a| d.k.paketler.get(a)).map(|p| p.kurulu_boyut * 1024).sum();
                                    if plan.bos_mu() {
                                        ozet.push(tr("Paket zaten kurulu ya da yapılacak bir şey yok.").into());
                                    }
                                    if indir > 0 {
                                        ozet.push(trf("İndirilecek: {}", &[&boyut_yazi(indir)]));
                                    }
                                    if disk > 0 {
                                        ozet.push(trf("Diskte kaplayacak: {}", &[&boyut_yazi(disk)]));
                                    }
                                    let n = plan.kurulacak.len();
                                    if n > 1 {
                                        ozet.push(trf("{} ek paket (bağımlılık) kurulacak", &[&(n - 1)]));
                                    }
                                    if !plan.yukseltilecek.is_empty() {
                                        ozet.push(trf("{} kurulu paket yükseltilecek", &[&plan.yukseltilecek.len()]));
                                    }
                                    if !plan.kaldirilacak.is_empty() {
                                        ozet.push(trf("Kaldırılacak: {}", &[&(plan.kaldirilacak.iter().map(|(a, _)| a.as_str()).collect::<Vec<_>>().join(", "))]));
                                    }
                                    ek = plan.kurulacak.iter().filter(|(a, _)| *a != u.paket).map(|(a, s)| format!("{a} ({s})")).collect();
                                }
                                match &karar {
                                    Karar::Engel(t) => {
                                        korunan = true;
                                        engel = kurulu;
                                        uyari = if kurulu {
                                            tr("Bu paket sistemin temel bir parçası; kaldırılamaz.").into()
                                        } else {
                                            trf("Bu kurulum temel sistem paketlerini kaldırırdı ({}); engellendi.", &[&t.join(", ")])
                                        };
                                    }
                                    Karar::Onay(k, n) => {
                                        korunan = !k.is_empty();
                                        uyari = if k.is_empty() {
                                            trf("Bu işlem {} paketi kaldırır. Devam etmeden önce listeye göz atın.", &[&n])
                                        } else {
                                            trf("Dikkat: masaüstü ya da paket sistemi için önemli paketler etkilenir ({}). Kaldırmak sistemi kullanılamaz bırakabilir.", &[&k.join(", ")])
                                        };
                                    }
                                    Karar::Temiz => {}
                                }
                                if let Some(x) = d.detay.as_mut() {
                                    x.plan = Some(plan);
                                    x.karar = Some(karar);
                                }
                            }
                        }
                        if matches!(u.kaynak, Some(Kaynak::Deb(_))) {
                            izin.push(tr("Yerel dosya: imza denetimi yapılmaz; yalnız güvendiğiniz kaynaklardan kurun.").into());
                        } else {
                            izin.push(tr("Depodan gelir; paketin imzası apt tarafından doğrulanır.").into());
                        }
                        izin.push(tr("Sistem paketi: korumalı alan olmadan, kullanıcının tüm yetkileriyle çalışır.").into());
                    }
                }
                let liste = |v: Vec<String>| ModelRc::from(Rc::new(VecModel::from(v.into_iter().map(SharedString::from).collect::<Vec<_>>())));
                g.set_d_ozet(liste(ozet));
                g.set_d_izinler(liste(izin));
                g.set_d_ek_paketler(liste(ek));
                g.set_d_uyari(uyari.into());
                g.set_d_korunan(korunan);
                g.set_d_engel(engel);
                d.detay_tazele();
            },
        );
    }
}

// ------------------------------------------------------------------ eylemler

impl Durum {
    fn ekle(&mut self, anahtar: &str, ad: &str, tur: IsTuru, hedef: Hedef, indirme: u64) {
        self.sonraki_no += 1;
        let is = Is { no: self.sonraki_no, anahtar: anahtar.into(), ad: ad.into(), tur, hedef, indirme };
        self.isler.push(CalisanIs { is: is.clone(), calisiyor: false, asama: Asama::Hazirlaniyor, yuzde: 0.0, hiz: 0.0, metin: String::new() });
        self.kuyruk.ekle(is);
        self.isleri_goster();
        self.kartlari_tazele();
    }

    /// Paket listesini yeniler (sırada zaten varsa bir şey yapmaz).
    fn liste_yenile(&mut self) {
        if !self.isler.iter().any(|c| c.is.anahtar == LISTE) {
            self.ekle(LISTE, tr("Paket listesi"), IsTuru::Yenile, Hedef::Apt(Komut::Yenile), 0);
        }
    }

    /// Uyarı çubuğundaki düğme: `appstream` paketini kurar; bitince liste
    /// yenilenir (DEP-11 verisi ancak paket kuruluyken iner). Paket zaten
    /// kuruluysa yalnız liste yenilenir.
    fn appstream_kur(&mut self) {
        if self.isler.iter().any(|c| c.is.anahtar == APPSTREAM) {
            return;
        }
        if self.k.kurulu.contains_key("appstream") {
            self.liste_yenile();
            return;
        }
        // Paket listesi hiç inmemişse kurulum paketi bulamaz.
        let indirme = self.k.paketler.get("appstream").map(|p| p.boyut);
        if indirme.is_none() {
            self.liste_yenile();
        }
        self.ekle(APPSTREAM, tr("Uygulama bilgileri"), IsTuru::Kur, Hedef::Apt(Komut::Kur(vec!["appstream".into()])), indirme.unwrap_or(0));
    }

    fn onay_sor(&mut self, b: Bekleyen, baslik: &str, metin: &str, dugme: &str, tehlike: bool) {
        self.bekleyen = Some(b);
        let Some(ui) = self.ui() else { return };
        let g = ui.global::<Kume>();
        g.set_onay_baslik(baslik.into());
        g.set_onay_metin(metin.into());
        g.set_onay_dugme(dugme.into());
        g.set_onay_tehlike(tehlike);
        g.set_onay_acik(true);
    }

    fn eylem(&mut self, anahtar: &str, ne: &str) {
        let Some(u) = self.uygulama(anahtar) else { return };
        // Kur dışındaki eylemler kurulu kaynağa uygulanır.
        let u = if ne == "kur" { u } else { self.etkin(u) };
        match ne {
            "ac" => ac(&u),
            "iptal" => {
                let nolar: Vec<u64> = self.isler.iter().filter(|c| !c.calisiyor && c.is.anahtar == u.anahtar).map(|c| c.is.no).collect();
                for no in nolar {
                    if self.kuyruk.iptal(no) {
                        self.isler.retain(|c| c.is.no != no);
                    }
                }
                self.isleri_goster();
                self.kartlari_tazele();
            }
            "guncelle" => match &u.kaynak {
                Some(Kaynak::Flatpak(r)) => self.flatpak_guncelle(vec![(u.anahtar.clone(), u.ad.clone(), u.paket.clone(), r.clone())]),
                _ => {
                    let indirme = self.k.paketler.get(&u.paket).map(|p| p.boyut).unwrap_or(0);
                    self.ekle(&u.anahtar, &u.ad, IsTuru::Guncelle, Hedef::Apt(Komut::Yukselt(vec![u.paket.clone()])), indirme);
                }
            },
            "kur" => match &u.kaynak {
                Some(Kaynak::Flatpak(r)) => {
                    // flatpak -y --noninteractive kendi izin listesini göstermez:
                    // kurulum yalnız detay sayfasında izinler okunup gösterildiyse yapılır.
                    let izin = self.detay.as_ref().filter(|x| x.anahtar == u.anahtar).map(|x| x.flatpak_izin.as_ref().map(|i| i.is_ok()));
                    match izin {
                        Some(Some(true)) => {
                            let hedef = Hedef::Flatpak(vec!["install".into(), "-y".into(), "--noninteractive".into(), "--".into(), r.clone(), u.paket.clone()]);
                            self.ekle(&u.anahtar, &u.ad, IsTuru::Kur, hedef, 0);
                        }
                        Some(Some(false)) => self.bildir(tr("İzinler okunamadığı için kurulum yapılmadı."), true),
                        Some(None) => self.bildir(tr("İzinler hesaplanıyor; biraz sonra yeniden deneyin."), false),
                        None => self.detay_ac(&u.anahtar),
                    }
                }
                _ => {
                    // Detay sayfasında hesaplanmış plan varsa onu kullan.
                    let hazir = self.detay.as_ref().filter(|x| x.anahtar == u.anahtar).and_then(|x| Some((x.plan.clone()?, x.karar.clone()?)));
                    match hazir {
                        Some((plan, karar)) => self.kur_karar(&u, &plan, karar),
                        None => {
                            let arg = match &u.kaynak {
                                Some(Kaynak::Deb(y)) => y.display().to_string(),
                                _ => u.paket.clone(),
                            };
                            let anahtar = u.anahtar.clone();
                            arka(
                                move || apt::simule(&Eylem::Kur, &[arg]),
                                move |d, r| match r {
                                    Ok(plan) => {
                                        let karar = koruma::degerlendir(&plan, &d.k.kurulu);
                                        if let Some(u) = d.uygulama(&anahtar) {
                                            d.kur_karar(&u, &plan, karar);
                                        }
                                    }
                                    Err(e) => d.bildir(e, true),
                                },
                            );
                        }
                    }
                }
            },
            "kaldir" => match &u.kaynak {
                Some(Kaynak::Flatpak(_)) => {
                    self.onay_sor(Bekleyen::Kaldir { anahtar: u.anahtar.clone(), onayli: false }, &trf("{} kaldırılsın mı?", &[&u.ad]), tr("Uygulama kaldırılacak. Belgeleriniz silinmez."), tr("Kaldır"), true);
                }
                _ => {
                    let paket = u.paket.clone();
                    let anahtar = u.anahtar.clone();
                    let ad = u.ad.clone();
                    arka(
                        move || apt::simule(&Eylem::Kaldir, &[paket]),
                        move |d, r| match r {
                            Err(e) => d.bildir(e, true),
                            Ok(plan) => match koruma::degerlendir(&plan, &d.k.kurulu) {
                                Karar::Engel(t) => d.bildir(trf("{} kaldırılamaz: temel sistem paketleri etkilenir ({}).", &[&ad, &t.join(", ")]), true),
                                karar => {
                                    let n = plan.kaldirilacak.len();
                                    let mut metin = if n > 1 { trf("{} ile birlikte ona bağlı {} paket daha kaldırılacak:\n{}", &[&ad, &(n - 1), &(plan.kaldirilacak.iter().map(|(a, _)| a.as_str()).take(12).collect::<Vec<_>>().join(", "))]) } else { trf("{} kaldırılacak.", &[&ad]) };
                                    metin.push_str(tr("\nBelgeleriniz ve ayarlarınız silinmez."));
                                    let (onayli, tehlike_metni) = match &karar {
                                        Karar::Onay(k, _) if !k.is_empty() => (true, trf("\n\nDİKKAT: {} sistem için önemli. Kaldırmak masaüstünü ya da paket yönetimini bozabilir.", &[&k.join(", ")])),
                                        Karar::Onay(..) => (true, String::new()),
                                        _ => (false, String::new()),
                                    };
                                    metin.push_str(&tehlike_metni);
                                    d.onay_sor(Bekleyen::Kaldir { anahtar, onayli }, &trf("{} kaldırılsın mı?", &[&ad]), &metin, if tehlike_metni.is_empty() { tr("Kaldır") } else { tr("Yine de kaldır") }, true);
                                }
                            },
                        },
                    );
                }
            },
            _ => {}
        }
    }

    fn kur_karar(&mut self, u: &Uygulama, plan: &Plan, karar: Karar) {
        let indirme: u64 = plan.indirilecek().filter_map(|a| self.k.paketler.get(a)).map(|p| p.boyut).sum();
        match karar {
            Karar::Engel(t) => self.bildir(trf("{} kurulamaz: temel sistem paketlerini kaldırırdı ({}).", &[&u.ad, &t.join(", ")]), true),
            Karar::Onay(..) => {
                let liste = plan.kaldirilacak.iter().map(|(a, _)| a.as_str()).take(12).collect::<Vec<_>>().join(", ");
                self.onay_sor(Bekleyen::Kur { anahtar: u.anahtar.clone(), indirme }, &trf("{} kurulsun mu?", &[&u.ad]), &trf("Bu kurulum şu paketleri kaldıracak: {}", &[&liste]), tr("Kur"), false);
            }
            Karar::Temiz => {
                if !plan.kaldirilacak.is_empty() {
                    let liste = plan.kaldirilacak.iter().map(|(a, _)| a.as_str()).collect::<Vec<_>>().join(", ");
                    self.onay_sor(Bekleyen::Kur { anahtar: u.anahtar.clone(), indirme }, &trf("{} kurulsun mu?", &[&u.ad]), &trf("Çakışma nedeniyle kaldırılacak: {}", &[&liste]), tr("Kur"), false);
                } else {
                    self.kur_ekle(u, indirme);
                }
            }
        }
    }

    fn kur_ekle(&mut self, u: &Uygulama, indirme: u64) {
        let komut = match &u.kaynak {
            Some(Kaynak::Deb(y)) => Komut::Deb(y.clone()),
            _ => Komut::Kur(vec![u.paket.clone()]),
        };
        self.ekle(&u.anahtar, &u.ad, IsTuru::Kur, Hedef::Apt(komut), indirme);
    }

    fn onay_yanit(&mut self, evet: bool) {
        if let Some(ui) = self.ui() {
            ui.global::<Kume>().set_onay_acik(false);
        }
        let Some(b) = self.bekleyen.take() else { return };
        if !evet {
            return;
        }
        match b {
            Bekleyen::Kur { anahtar, indirme } => {
                if let Some(u) = self.uygulama(&anahtar) {
                    self.kur_ekle(&u, indirme);
                }
            }
            Bekleyen::Kaldir { anahtar, onayli } => {
                let Some(u) = self.uygulama(&anahtar).map(|u| self.etkin(u)) else { return };
                let hedef = match &u.kaynak {
                    Some(Kaynak::Flatpak(_)) => Hedef::Flatpak(vec!["uninstall".into(), "-y".into(), "--noninteractive".into(), "--".into(), u.paket.clone()]),
                    _ => Hedef::Apt(Komut::Kaldir { paketler: vec![u.paket.clone()], onayli }),
                };
                self.ekle(&u.anahtar, &u.ad, IsTuru::Kaldir, hedef, 0);
            }
            Bekleyen::TumunuGuncelle { indirme } => self.tumunu_ekle(indirme),
            Bekleyen::FlatpakGuncelle(isler) => {
                for (anahtar, ad, id) in isler {
                    self.flatpak_guncelleme_ekle(&anahtar, &ad, id);
                }
            }
        }
    }

    fn flatpak_guncelleme_ekle(&mut self, anahtar: &str, ad: &str, id: String) {
        self.ekle(anahtar, ad, IsTuru::Guncelle, Hedef::Flatpak(vec!["update".into(), "-y".into(), "--noninteractive".into(), "--".into(), id]), 0);
    }

    /// Flatpak güncellemeleri: `update -y` yeni izinleri sessizce kabul eder;
    /// izni artan ya da okunamayanlar için önce onay alınır.
    fn flatpak_guncelle(&mut self, isler: Vec<(String, String, String, String)>) {
        if isler.is_empty() {
            return;
        }
        arka(
            move || {
                isler
                    .into_iter()
                    .map(|(anahtar, ad, id, uzak)| {
                        let yeni = if uzak.is_empty() { Err(tr("depo bilinmiyor").to_string()) } else { flatpak::yeni_izinler(&id, &uzak) };
                        (anahtar, ad, id, yeni)
                    })
                    .collect::<Vec<_>>()
            },
            |d, sonuc| {
                let mut sor = Vec::new();
                let mut metin = Vec::new();
                for (anahtar, ad, id, yeni) in sonuc {
                    match yeni {
                        Ok(y) if y.is_empty() => d.flatpak_guncelleme_ekle(&anahtar, &ad, id),
                        Ok(y) => {
                            metin.push(format!("{ad}: {}", y.join("; ")));
                            sor.push((anahtar, ad, id));
                        }
                        Err(e) => {
                            metin.push(format!("{ad}: {} ({e})", tr("izinler okunamadı")));
                            sor.push((anahtar, ad, id));
                        }
                    }
                }
                if !sor.is_empty() {
                    let tehlike = metin.iter().any(|m| m.contains(flatpak::dikkat()) || m.contains(tr("izinler okunamadı")));
                    d.onay_sor(Bekleyen::FlatpakGuncelle(sor), tr("Yeni izinler"), &trf("Güncelleme yeni izinler istiyor:\n{}", &[&(metin.join("\n"))]), tr("Yine de güncelle"), tehlike);
                }
            },
        );
    }

    fn tumunu_guncelle(&mut self) {
        if self.isler.iter().any(|c| c.is.anahtar == TUMU) {
            return;
        }
        let apt_var = self.k.guncellemeler.iter().any(|g| g.kaynak == Kaynak::Apt);
        let indirme: u64 = self.k.guncellemeler.iter().filter(|g| g.kaynak == Kaynak::Apt).filter_map(|g| self.k.paketler.get(&g.paket)).map(|p| p.boyut).sum();
        if !apt_var {
            self.tumunu_ekle(0);
            return;
        }
        arka(
            || apt::simule(&Eylem::TumunuYukselt, &[]),
            move |d, r| match r {
                Err(e) => d.bildir(e, true),
                Ok(plan) => match koruma::degerlendir(&plan, &d.k.kurulu) {
                    Karar::Engel(t) => d.bildir(trf("Güncelleme temel paketleri kaldırırdı ({}); yapılmadı.", &[&t.join(", ")]), true),
                    Karar::Onay(..) => {
                        let liste = plan.kaldirilacak.iter().map(|(a, _)| a.as_str()).take(12).collect::<Vec<_>>().join(", ");
                        d.onay_sor(Bekleyen::TumunuGuncelle { indirme }, tr("Tümü güncellensin mi?"), &trf("Güncelleme şu paketleri kaldıracak: {}", &[&liste]), tr("Güncelle"), false);
                    }
                    Karar::Temiz => d.tumunu_ekle(indirme),
                },
            },
        );
    }

    fn tumunu_ekle(&mut self, indirme: u64) {
        if self.k.guncellemeler.iter().any(|g| g.kaynak == Kaynak::Apt) {
            self.ekle(TUMU, tr("Sistem güncellemeleri"), IsTuru::Guncelle, Hedef::Apt(Komut::TumunuYukselt), indirme);
        }
        let fp: Vec<(String, String, String, String)> = self
            .k
            .guncellemeler
            .iter()
            .filter_map(|g| {
                let Kaynak::Flatpak(uzak) = &g.kaynak else { return None };
                let anahtar = format!("flatpak:{}", g.paket);
                let ad = self.k.uygulama(&anahtar).map(|u| u.ad).unwrap_or_else(|| g.paket.clone());
                Some((anahtar, ad, g.paket.clone(), uzak.clone()))
            })
            .collect();
        self.flatpak_guncelle(fp);
    }

    fn kuyruk_olayi(&mut self, o: KuyrukOlayi) {
        match o {
            KuyrukOlayi::Basladi(no) => {
                if let Some(c) = self.isler.iter_mut().find(|c| c.is.no == no) {
                    c.calisiyor = true;
                }
                self.isleri_goster();
                self.kartlari_tazele();
            }
            KuyrukOlayi::Ilerleme { no, asama, yuzde, hiz, metin } => {
                if let Some(c) = self.isler.iter_mut().find(|c| c.is.no == no) {
                    c.asama = asama;
                    c.yuzde = yuzde;
                    if asama == Asama::Indiriliyor {
                        c.hiz = hiz;
                    } else {
                        c.hiz = 0.0;
                    }
                    c.metin = metin;
                }
                self.isleri_goster();
                self.detay_tazele();
                // Kartlar seyrek tazelenir.
                if !self.tazele_zaman.running() {
                    self.tazele_zaman.start(slint::TimerMode::SingleShot, Duration::from_millis(400), || ile(|d| d.kartlari_tazele()));
                }
            }
            KuyrukOlayi::Kilit { no, pid, surec } => {
                if let Some(c) = self.isler.iter_mut().find(|c| c.is.no == no) {
                    c.asama = Asama::Hazirlaniyor;
                    c.metin = trf("Başka bir paket işlemi bitmeyi bekliyor ({}, {})", &[&surec, &pid]);
                }
                self.isleri_goster();
                self.detay_tazele();
            }
            KuyrukOlayi::Bitti { no, basarili, ileti } => {
                // Yetkili yardımcının iletileri Türkçe gelir.
                let ileti = cozumle(&ileti);
                let Some(i) = self.isler.iter().position(|c| c.is.no == no) else { return };
                let c = self.isler.remove(i);
                let kaynak = match &c.is.hedef {
                    Hedef::Flatpak(_) => "Flatpak",
                    Hedef::Apt(Komut::Deb(_)) => ".deb",
                    Hedef::Apt(_) => "APT",
                };
                gecmis::ekle(&gecmis::Kayit { zaman: gecmis::simdi(), eylem: c.is.tur.metin().into(), ad: c.is.ad.clone(), kaynak: kaynak.into(), basarili, ileti: ileti.clone() });
                self.gecmisi_goster();
                if basarili {
                    let fiil = match c.is.tur {
                        IsTuru::Kur => "kuruldu",
                        IsTuru::Kaldir => tr("kaldırıldı"),
                        IsTuru::Guncelle => tr("güncellendi"),
                        IsTuru::Yenile => "yenilendi",
                    };
                    let metin = if c.is.anahtar == TUMU {
                        let n = self.k.guncellemeler.iter().filter(|g| g.kaynak == Kaynak::Apt).count();
                        if n > 0 { trf("Sistem güncellendi ({} paket).", &[&n]) } else { tr("Sistem güncellendi.").into() }
                    } else {
                        trf("{} {}.", &[&c.is.ad, &fiil])
                    };
                    self.bildir(metin, false);
                } else {
                    self.bildir(format!("{}: {ileti}", c.is.ad), true);
                }
                self.isleri_goster();
                self.acilabilir.clear();
                if c.is.anahtar == APPSTREAM && basarili {
                    self.liste_yenile();
                }
                let yenile = c.is.anahtar == LISTE;
                self.durumu_yenile(yenile);
            }
        }
    }

    /// Dağıtım deposu değiştiyse paket listelerini yeniler (parolasız Polkit
    /// eylemi `org.bacakos.kume.yenile`) ve katalogu yeniden yükler.
    ///
    /// Süreye bakılmaz: depodaki `InRelease` (birkaç KB, yetkisiz indirilir)
    /// yereldeki kopyadan farklıysa yenilenir, aynıysa hiçbir şey yapılmaz.
    /// Açılışta ve Küme açıkken `DEPO_DENETIM` aralıklarla çalışır; böylece
    /// depoya yüklenen uygulama, Küme açık olsa bile birkaç dakikada rafa gelir.
    /// Yerel `InRelease` hiç yoksa (liste hiç inmemiş) açılışta bir kez yenilenir.
    fn depoyu_denetle(&mut self, acilis: bool) {
        if self.depo_denetim_suruyor || !self.isler.is_empty() || self.guncelleme_suruyor {
            return;
        }
        let kaynak = self.secimler.depo_kaynak.clone();
        if kaynak.is_empty() {
            return;
        }
        self.depo_denetim_suruyor = true;
        arka(
            move || -> Result<bool, String> {
                let izlenen = kume::depo_izle::izlenenler(Path::new("/var/lib/apt/lists"), Path::new("/etc/apt"), &kaynak);
                let gerek = if izlenen.is_empty() {
                    acilis
                } else {
                    let ajan = ureq::Agent::config_builder()
                        .timeout_global(Some(Duration::from_secs(15)))
                        .user_agent("Kume/0.1")
                        .build()
                        .new_agent();
                    let mut gerek = false;
                    for iz in &izlenen {
                        let uzak = match ajan.get(&iz.url).call() {
                            Ok(mut y) => y.body_mut().with_config().limit(1024 * 1024).read_to_vec().map_err(|e| e.to_string()),
                            Err(e) => Err(e.to_string()),
                        };
                        // Ağ yoksa sessizce geçilir; sonraki denetimde yeniden denenir.
                        let Ok(uzak) = uzak else { continue };
                        if kume::depo_izle::farkli(&iz.yerel, &uzak) && !denenmis_surum(&iz.url, &uzak) {
                            gerek = true;
                        }
                    }
                    gerek
                };
                if !gerek {
                    return Ok(false);
                }
                let yol = kume::kuyruk::yardimci_yolu();
                let mut c = if std::env::var_os("KUME_DENEME").is_some() {
                    let mut c = std::process::Command::new(&yol);
                    c.args(["--yenile", "--deneme"]);
                    c
                } else {
                    let mut c = std::process::Command::new("pkexec");
                    c.arg(&yol).arg("--yenile");
                    c
                };
                let o = c.stdin(std::process::Stdio::null()).stderr(std::process::Stdio::null()).output();
                match o {
                    Ok(o) if o.status.success() => Ok(true),
                    Ok(o) => Err(String::from_utf8_lossy(&o.stdout).lines().filter_map(protokol::Olay::coz).find_map(|x| match x {
                        protokol::Olay::Hata(m) => Some(m),
                        _ => None,
                    }).unwrap_or_else(|| trf("çıkış kodu {}", &[&format!("{:?}", o.status.code())]))),
                    Err(e) => Err(e.to_string()),
                }
            },
            |d, r| {
                d.depo_denetim_suruyor = false;
                match r {
                    // Kullanıcının başlattığı bir iş sürüyorsa katalog o iş bitince yenilenir.
                    Ok(true) if d.isler.is_empty() => d.katalogu_yukle(),
                    Ok(_) => {}
                    Err(e) => eprintln!("kume: paket listeleri yenilenemedi: {e}"),
                }
            },
        );
    }

    /// Kurulu paketleri (ve kuyruk boşsa güncellemeleri) yeniden okur.
    fn durumu_yenile(&mut self, katalog_da: bool) {
        let bos = self.isler.is_empty();
        if katalog_da {
            self.katalogu_yukle();
            return;
        }
        arka(
            || (deb822::kurulu_paketler("/var/lib/dpkg/status"), flatpak::kurulu()),
            move |d, (kurulu, fp)| {
                d.k.kurulu = kurulu;
                d.k.flatpak_kurulu = fp;
                if let Some(ui) = d.ui() {
                    ui.global::<Kume>().set_appstream_kurulu(d.k.kurulu.contains_key("appstream"));
                }
                // Kurulan/kaldırılan paketlerin güncellemesi düşer.
                let k = &d.k;
                let kalan: Vec<_> = k.guncellemeler.iter().filter(|g| match &g.kaynak {
                    Kaynak::Flatpak(_) => k.flatpak_kurulu.contains_key(&g.paket),
                    _ => k.kurulu.get(&g.paket).is_some_and(|p| p.surum == g.eski),
                }).cloned().collect();
                d.k.guncellemeler = kalan;
                d.kurululari_kur();
                d.guncellemeleri_kur();
                d.kartlari_tazele();
                if d.detay.is_some() {
                    d.detay_hesapla();
                }
                if bos {
                    d.guncellemeleri_ara();
                }
            },
        );
    }

    fn guncellemeleri_ara(&mut self) {
        if self.guncelleme_suruyor {
            return;
        }
        self.guncelleme_suruyor = true;
        if let Some(ui) = self.ui() {
            ui.global::<Kume>().set_guncelleme_araniyor(true);
        }
        let fp = self.k.flatpak_var;
        let fp_kurulu = self.k.flatpak_kurulu.clone();
        arka(
            move || {
                let apt_g = apt::guncellenebilir();
                let fp_g = if fp && !fp_kurulu.is_empty() { flatpak::guncellemeler() } else { Vec::new() };
                (apt_g, fp_g)
            },
            |d, (apt_g, fp_g)| {
                d.guncelleme_suruyor = false;
                let mut v: Vec<kume::katalog::Guncelleme> = apt_g.into_iter().map(|(paket, eski, yeni)| kume::katalog::Guncelleme { kaynak: Kaynak::Apt, paket, eski, yeni }).collect();
                for (id, yeni) in fp_g {
                    let (eski, uzak) = d.k.flatpak_kurulu.get(&id).cloned().unwrap_or_default();
                    v.push(kume::katalog::Guncelleme { kaynak: Kaynak::Flatpak(uzak), paket: id, eski, yeni });
                }
                d.k.guncellemeler = v;
                if let Some(ui) = d.ui() {
                    ui.global::<Kume>().set_guncelleme_araniyor(false);
                }
                d.guncellemeleri_kur();
                d.kartlari_tazele();
            },
        );
    }

    fn katalogu_yukle(&mut self) {
        if let Some(ui) = self.ui() {
            let g = ui.global::<Kume>();
            if !self.yuklu {
                g.set_yukleniyor(true);
            }
        }
        let ek = self.secimler.depo.clone();
        let (kaynak, haric) = (self.secimler.depo_kaynak.clone(), self.secimler.depo_haric.clone());
        arka(
            move || {
                let mut k = Katalog::yukle();
                let sira = k.ek_uygulamalar(&ek, &kaynak, &haric);
                (k, sira)
            },
            |d, (k, sira)| {
            let eski_g = std::mem::take(&mut d.k.guncellemeler);
            d.k = k;
            d.depo_sira = sira;
            d.k.guncellemeler = eski_g;
            d.yuklu = true;
            let Some(ui) = d.ui() else { return };
            let g = ui.global::<Kume>();
            g.set_flatpak_var(d.k.flatpak_var);
            g.set_appstream_yok(!d.k.appstream_var);
            g.set_appstream_kurulu(d.k.kurulu.contains_key("appstream"));
            d.kesfeti_kur();
            d.kurululari_kur();
            ara_calistir(d);
            g.set_yukleniyor(false);
            if let Some(y) = d.acilacak_deb.take() {
                d.deb_ac(&y);
            }
            d.guncellemeleri_ara();
            },
        );
    }

    fn deb_ac(&mut self, y: &Path) {
        let y = y.canonicalize().unwrap_or_else(|_| y.to_path_buf());
        // Yardımcı protokolü satır tabanlı: denetim karakteri ya da UTF-8 dışı
        // bayt içeren yol tek bir komut olarak taşınamaz.
        if !protokol::deb_yolu_tasinabilir(&y) {
            self.bildir(tr("Bu dosyanın adı desteklenmeyen karakterler içeriyor; yeniden adlandırıp tekrar deneyin."), true);
            return;
        }
        let yol = y.clone();
        arka(
            move || deb_bilgisi(&yol),
            move |d, r| match r {
                Some(u) => {
                    let a = u.anahtar.clone();
                    d.debler.insert(a.clone(), u);
                    d.detay_ac(&a);
                }
                None => d.bildir(trf("{} okunamadı: geçerli bir .deb paketi değil.", &[&y.display()]), true),
            },
        );
    }
}

/// `dpkg-deb -f` ile .deb dosyasının bilgileri.
fn deb_bilgisi(y: &Path) -> Option<Uygulama> {
    let o = std::process::Command::new("dpkg-deb").arg("-f").arg(y).output().ok()?;
    if !o.status.success() {
        return None;
    }
    let mut p = None;
    deb822::oku(&o.stdout[..], |x| p = Some(x));
    let p = p?;
    if p.ad.is_empty() {
        return None;
    }
    let mut u = Uygulama::paketten(&p);
    u.anahtar = format!("deb:{}", y.display());
    u.kaynak = Some(Kaynak::Deb(y.to_path_buf()));
    u.surum = p.surum.clone();
    // Paket depoda da varsa AppStream bilgileri ödünç alınır.
    Some(u)
}

fn ac(u: &Uygulama) {
    let r = if u.flatpak_mi() {
        std::process::Command::new("flatpak").args(["run", "--", &u.paket]).stdin(std::process::Stdio::null()).spawn().map(|_| ())
    } else if let Some(a) = u.masaustu.as_deref().and_then(bacak_sdk::masaustu::uygulama) {
        a.baslat(&[]).map(|_| ())
    } else {
        Err(std::io::Error::other(tr("başlatıcı yok")))
    };
    if let Err(e) = r {
        eprintln!("kume: {} açılamadı: {e}", u.ad);
    }
}

/// İndirilenler ve ev dizinindeki .deb dosyaları (yeniden eskiye).
fn deb_dosyalari() -> Vec<DebDosyasi> {
    let mut dizinler = Vec::new();
    if let Some(d) = std::process::Command::new("xdg-user-dir").arg("DOWNLOAD").output().ok().and_then(|o| String::from_utf8(o.stdout).ok()) {
        let d = d.trim();
        if !d.is_empty() {
            dizinler.push(PathBuf::from(d));
        }
    }
    if let Some(h) = std::env::var_os("HOME").map(PathBuf::from) {
        dizinler.extend([h.join(tr("İndirilenler")), h.join("Downloads"), h.clone()]);
    }
    let mut v: Vec<(std::time::SystemTime, PathBuf, u64)> = Vec::new();
    for d in dizinler {
        let Ok(rd) = std::fs::read_dir(&d) else { continue };
        for e in rd.flatten() {
            let p = e.path();
            if p.extension().is_some_and(|x| x == "deb") && !v.iter().any(|(_, q, _)| *q == p) {
                if let Ok(m) = e.metadata() {
                    v.push((m.modified().unwrap_or(std::time::UNIX_EPOCH), p, m.len()));
                }
            }
        }
    }
    v.sort_by(|a, b| b.0.cmp(&a.0));
    v.into_iter()
        .map(|(_, p, n)| DebDosyasi { ad: p.file_name().map(|f| f.to_string_lossy().into_owned()).unwrap_or_default().into(), yol: p.display().to_string().into(), boyut: boyut_yazi(n).into() })
        .collect()
}

// ------------------------------------------------------------------ main

fn main() -> Result<(), slint::PlatformError> {
    // Aynı kullanıcının başka süreçleri /proc/<pid>/fd üzerinden yetkili
    // yardımcının stdin borusunu açıp komut yazamasın.
    unsafe {
        libc::prctl(libc::PR_SET_DUMPABLE, 0, 0, 0, 0);
    }
    bacak_sdk::dil::baslat(diller::KATALOGLAR);
    let argumanlar: Vec<String> = std::env::args().skip(1).collect();
    let ui = KumePenceresi::new()?;
    // Platform bağlamı ancak ilk bileşenle kurulur: daha önce çağrılırsa
    // set_xdg_app_id sessizce hata döner ve pencere app_id'siz açılır.
    // Süreç dökülemez (PR_SET_DUMPABLE=0) olduğundan kompozitör adı
    // /proc/<pid>/exe'den de okuyamaz; rıhtımda genel simge çıkıyordu.
    let _ = slint::set_xdg_app_id("kume");
    bacak_sdk_slint::tema_bagla!(ui, BacakTema);
    bacak_sdk_slint::dil_bagla!(ui, BacakDil, |_| ile(|d| {
        d.kesfeti_kur();
        d.guncellemeleri_kur();
        d.isleri_goster();
        d.gecmisi_goster();
        d.kartlari_tazele();
        ara_calistir(d);
    }));
    ui.global::<Kume>().set_surum(bacak_sdk_slint::bacak_sdk::surum!().into());
    ui.global::<Kume>().on_baglanti_ac(|a| bacak_sdk_slint::bacak_sdk::hakkinda::adres_ac(&a));

    let m = Modeller {
        raflar: Vec::new(),
        sonuclar: Rc::new(VecModel::default()),
        kategori: Rc::new(VecModel::default()),
        kurulular: Rc::new(VecModel::default()),
        guncellemeler: Rc::new(VecModel::default()),
        isler: Rc::new(VecModel::default()),
        gecmis: Rc::new(VecModel::default()),
        ekranlar: Rc::new(VecModel::default()),
    };
    let g = ui.global::<Kume>();
    g.set_sonuclar(ModelRc::from(m.sonuclar.clone()));
    g.set_kategori_kartlari(ModelRc::from(m.kategori.clone()));
    g.set_kurulular(ModelRc::from(m.kurulular.clone()));
    g.set_guncellemeler(ModelRc::from(m.guncellemeler.clone()));
    g.set_isler(ModelRc::from(m.isler.clone()));
    g.set_gecmis(ModelRc::from(m.gecmis.clone()));
    g.set_d_ekranlar(ModelRc::from(m.ekranlar.clone()));

    let kuyruk = Kuyruk::yeni(|o| {
        let _ = slint::invoke_from_event_loop(move || ile(move |d| d.kuyruk_olayi(o)));
    });

    let acilacak_deb = argumanlar.iter().find(|a| a.ends_with(".deb")).map(PathBuf::from);
    if argumanlar.iter().any(|a| a == "--guncellemeler") {
        g.set_sayfa(3);
        g.set_kitaplik_sekme(0);
    }

    DURUM.with(|d| {
        *d.borrow_mut() = Some(Durum {
            ui: ui.as_weak(),
            k: Katalog::default(),
            yuklu: false,
            kuyruk,
            isler: Vec::new(),
            sonraki_no: 0,
            detay: None,
            bekleyen: None,
            debler: HashMap::new(),
            secimler: secimleri_oku(),
            m,
            gunun: None,
            depo_sira: Vec::new(),
            ara_zaman: slint::Timer::default(),
            bildirim_zaman: slint::Timer::default(),
            tazele_zaman: slint::Timer::default(),
            depo_zaman: slint::Timer::default(),
            depo_denetim_suruyor: false,
            acilabilir: HashMap::new(),
            acilacak_deb,
            guncelleme_suruyor: false,
        })
    });

    // Medya indirilince kartlar ve açık detay tazelenir (seyrek).
    medya::kur(|url| {
        ile(move |d| {
            if let Some(det) = &d.detay {
                if let Some(i) = det.ekranlar.iter().position(|u| *u == url) {
                    if let Some(r) = medya::uzak(&url) {
                        if let Some(mut e) = d.m.ekranlar.row_data(i) {
                            e.resim = r;
                            e.dolu = true;
                            d.m.ekranlar.set_row_data(i, e);
                        }
                    }
                }
            }
            if let Some(a) = d.gunun.clone() {
                if let Some(u) = d.k.bul(&a) {
                    if u.ekranlar.first().is_some_and(|e| e.kucuk == url) {
                        if let (Some(ui), Some(r)) = (d.ui(), medya::uzak(&url)) {
                            ui.global::<Kume>().set_gunun_resim(r);
                            ui.global::<Kume>().set_gunun_resim_dolu(true);
                        }
                    }
                }
            }
            if !d.tazele_zaman.running() {
                d.tazele_zaman.start(slint::TimerMode::SingleShot, Duration::from_millis(300), || ile(|d| d.kartlari_tazele()));
            }
        });
    });

    g.on_kart_ac(|a| ile(move |d| d.detay_ac(&a)));
    g.on_geri(|| {
        ile(|d| {
            if let Some(ui) = d.ui() {
                let g = ui.global::<Kume>();
                if g.get_galeri() >= 0 {
                    g.set_galeri(-1);
                } else {
                    g.set_detay_acik(false);
                    d.detay = None;
                }
            }
        })
    });
    g.on_eylem(|a, ne| ile(move |d| d.eylem(&a, &ne)));
    g.on_ara(|_| {
        ile(|d| {
            d.ara_zaman.start(slint::TimerMode::SingleShot, Duration::from_millis(140), || ile(ara_calistir));
        })
    });
    g.on_suzgec(|| ile(ara_calistir));
    g.on_sayfa_sec(|s| {
        ile(move |d| {
            if s == 3 {
                d.gecmisi_goster();
            }
        })
    });
    g.on_kategori_ac(|i| {
        ile(move |d| {
            let Some(k) = KATEGORILER.get(i as usize).copied() else { return };
            let mut v = d.k.kategori_uygulamalari(k);
            // Ekran görüntüsü ve simgesi olanlar önde.
            v.sort_by_key(|&j| (!d.kaliteli(j), d.k.uygulamalar[j].ara_ad.clone()));
            let kartlar: Vec<Kart> = v.into_iter().map(|j| d.kart_sira(j)).collect();
            d.m.kategori.set_vec(kartlar);
            if let Some(ui) = d.ui() {
                let g = ui.global::<Kume>();
                g.set_kategori_adi(k.ad().into());
                g.set_kategori_acik(true);
            }
        })
    });
    g.on_tumunu_guncelle(|| ile(|d| d.tumunu_guncelle()));
    g.on_guncellemeleri_ara(|| ile(|d| d.guncellemeleri_ara()));
    g.on_liste_yenile(|| ile(|d| d.liste_yenile()));
    g.on_appstream_kur(|| ile(|d| d.appstream_kur()));
    g.on_is_iptal(|no| {
        ile(move |d| {
            if d.kuyruk.iptal(no as u64) {
                d.isler.retain(|c| c.is.no != no as u64);
                d.isleri_goster();
                d.kartlari_tazele();
            }
        })
    });
    g.on_onay_yanit(|e| ile(move |d| d.onay_yanit(e)));
    g.on_kaynak_sec(|i| {
        ile(move |d| {
            let Some(det) = &d.detay else { return };
            let Some(j) = det.u.alternatif else { return };
            if det.u.flatpak_mi() != (i == 1) {
                let a = d.k.uygulamalar[j].anahtar.clone();
                d.detay_goster(&a, false);
            }
        })
    });
    g.on_ekran_gorunur(|_| {});
    g.on_deb_listele(|| {
        ile(|d| {
            if let Some(ui) = d.ui() {
                ui.global::<Kume>().set_deb_dosyalari(ModelRc::from(Rc::new(VecModel::from(deb_dosyalari()))));
            }
        })
    });
    g.on_deb_sec(|y| ile(move |d| d.deb_ac(Path::new(y.as_str()))));
    g.on_bildirim_kapat(|| {
        ile(|d| {
            if let Some(ui) = d.ui() {
                ui.global::<Kume>().set_bildirim("".into());
            }
            d.bildirim_zaman.stop();
        })
    });

    ile(|d| {
        d.gecmisi_goster();
        d.katalogu_yukle();
        d.depoyu_denetle(true);
        d.depo_zaman.start(slint::TimerMode::Repeated, DEPO_DENETIM, || ile(|d| d.depoyu_denetle(false)));
    });
    ui.run()
}
