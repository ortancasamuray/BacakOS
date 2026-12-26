//! Sunum modeli. Ölçüler EMU (1 cm = 360 000, 1 pt = 12 700), açılar derece
//! (saat yönünde). PPTX ve ODP okuyucuları kalıtımı (ana slayt, yerleşim,
//! tema, stiller) çözüp her değeri açıkça buraya yazar; yazıcılar da açık
//! değerlerle yazar.

use bacak_sdk::dil::tr;
use std::rc::Rc;

pub const EMU_PT: f64 = 12_700.0;
/// 16:9 geniş ekran (33,867 × 19,05 cm).
pub const GENIS: (i64, i64) = (12_192_000, 6_858_000);
/// 4:3 (25,4 × 19,05 cm).
pub const DORT_UC: (i64, i64) = (9_144_000, 6_858_000);

#[derive(Clone, Debug, PartialEq)]
pub struct Sunum {
    pub en: i64,
    pub boy: i64,
    pub slaytlar: Vec<Slayt>,
    /// Asıl slayt: süs nesneleri (yer tutucusu olmayanlar) her slaydın arkasında
    /// çizilir; yer tutucuları başlık/içerik biçiminin kaynağıdır.
    pub asil: Slayt,
    pub altbilgi: AltBilgi,
}

impl Default for Sunum {
    fn default() -> Self {
        Sunum { en: GENIS.0, boy: GENIS.1, slaytlar: Vec::new(), asil: Slayt::default(), altbilgi: AltBilgi::default() }
    }
}

/// Üst/alt bilgi: tarih, alt bilgi metni ve slayt numarası (her slaytta çizilir).
#[derive(Clone, Debug, PartialEq, Default)]
pub struct AltBilgi {
    pub tarih: bool,
    /// Sabit tarih metni; boşsa sunulduğu günün tarihi.
    pub tarih_metni: String,
    pub altbilgi: bool,
    pub metin: String,
    pub numara: bool,
    /// Başlık slaytında (ilk yer tutucusu başlık + alt başlık olan) gösterilmez.
    pub baslikta_gizle: bool,
}

impl AltBilgi {
    pub fn var(&self) -> bool {
        self.tarih || (self.altbilgi && !self.metin.trim().is_empty()) || self.numara
    }
}

/// Bağlantı hedefi (nesneye ya da yazıya bağlı).
#[derive(Clone, Debug, PartialEq)]
pub enum Kopru {
    Adres(Rc<str>),
    /// 0'dan başlayan slayt sırası.
    Slayt(usize),
    Ilk,
    Onceki,
    Sonraki,
    Son,
}

impl Kopru {
    /// Sunumda bulunulan slayttan gidilecek slayt (adres değilse).
    pub fn hedef(&self, simdi: usize, n: usize) -> Option<usize> {
        let son = n.checked_sub(1)?;
        Some(match self {
            Kopru::Adres(_) => return None,
            Kopru::Slayt(k) => (*k).min(son),
            Kopru::Ilk => 0,
            Kopru::Onceki => simdi.saturating_sub(1),
            Kopru::Sonraki => (simdi + 1).min(son),
            Kopru::Son => son,
        })
    }
}

#[derive(Clone, Debug, PartialEq, Default)]
pub struct Slayt {
    pub arka: Arka,
    pub nesneler: Vec<Nesne>,
    pub gizli: bool,
    /// Konuşmacı notları (satırlar paragraf).
    pub notlar: String,
    /// Bu slayda geçerken oynayan geçiş.
    pub gecis: Option<Gecis>,
    /// Bu kadar ms sonra kendiliğinden ilerler (tıklama da çalışır).
    pub otomatik: Option<u32>,
    /// Asıl slaydın süs nesneleri bu slaytta çizilmez.
    pub asil_gizle: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GecisTur {
    Solma,
    Itme,
    Ortme,
    Silme,
    Bolme,
}

impl GecisTur {
    pub const HEPSI: [GecisTur; 5] = [GecisTur::Solma, GecisTur::Itme, GecisTur::Ortme, GecisTur::Silme, GecisTur::Bolme];
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Gecis {
    pub tur: GecisTur,
    /// Süre (ms).
    pub sure: u32,
}

/// Animasyonun sınıfı: giriş (görünür olur), vurgu, çıkış (gizlenir).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AnimSinif {
    Giris,
    Vurgu,
    Cikis,
}

impl AnimSinif {
    pub const HEPSI: [AnimSinif; 3] = [AnimSinif::Giris, AnimSinif::Vurgu, AnimSinif::Cikis];

    /// Bu sınıfın efektleri (arayüz sırası).
    pub fn efektler(self) -> [Efekt; 4] {
        match self {
            AnimSinif::Vurgu => [Efekt::Nabiz, Efekt::Don, Efekt::Salla, Efekt::Yanip],
            _ => [Efekt::Belir, Efekt::Solma, Efekt::Ucarak, Efekt::Yakinlas],
        }
    }
}

/// Giriş/çıkışta: Belir (Kaybol), Solma, Uçarak (alttan), Yakınlaş (Uzaklaş);
/// vurguda: Nabız, Dön, Salla, Yanıp sön.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Efekt {
    Belir,
    Solma,
    Ucarak,
    Yakinlas,
    Nabiz,
    Don,
    Salla,
    Yanip,
}

/// Animasyonun başlama koşulu.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Tetik {
    /// Tıklayınca (yeni adım)
    #[default]
    Tik,
    /// Öncekiyle birlikte
    Birlikte,
    /// Öncekinden sonra
    Sonra,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Anim {
    pub sinif: AnimSinif,
    pub efekt: Efekt,
    /// Slayttaki bütün animasyonlar arasında sıra (küçükten büyüğe).
    pub sira: u32,
    pub tetik: Tetik,
    /// ms
    pub gecikme: u32,
    /// ms
    pub sure: u32,
}

impl Anim {
    pub fn yeni(sinif: AnimSinif, efekt: Efekt, sira: u32) -> Anim {
        Anim { sinif, efekt, sira, tetik: Tetik::Tik, gecikme: 0, sure: if efekt == Efekt::Don { 1000 } else { 500 } }
    }

    /// Zaman çizelgesindeki süre (Belir/Kaybol anlık).
    pub fn etkin_sure(&self) -> u32 {
        if self.efekt == Efekt::Belir {
            1
        } else {
            self.sure.max(1)
        }
    }
}

/// Bir adımda oynayan animasyon: başlangıcı adımın başından ms.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AdimOgesi {
    pub nesne: usize,
    pub anim: Anim,
    pub bas: u32,
}

#[derive(Clone, Debug, PartialEq, Default)]
pub struct Adim {
    /// Tıklamadan, slayt açılınca kendiliğinden oynar.
    pub oto: bool,
    pub ogeler: Vec<AdimOgesi>,
    /// ms
    pub sure: u32,
}

impl Slayt {
    /// Bütün animasyonlar sırasıyla: (nesne, nesnedeki sırası, animasyon).
    pub fn animler(&self) -> Vec<(usize, usize, Anim)> {
        let mut v: Vec<(usize, usize, Anim)> = self.nesneler.iter().enumerate().flat_map(|(i, n)| n.animler.iter().enumerate().map(move |(k, a)| (i, k, *a))).collect();
        v.sort_by_key(|(i, k, a)| (a.sira, *i, *k));
        v
    }

    /// Sıraları 1, 2, 3… diye yeniden numaralar.
    pub fn sirala(&mut self) {
        for (s, (i, k, _)) in self.animler().into_iter().enumerate() {
            self.nesneler[i].animler[k].sira = s as u32 + 1;
        }
    }

    /// Animasyonları tıklama adımlarına böler; her öğenin başlangıç zamanı hesaplanır.
    pub fn adimlar(&self) -> Vec<Adim> {
        let mut v: Vec<Adim> = Vec::new();
        let (mut taban, mut son_bitis) = (0u32, 0u32);
        for (ilk, (i, _, a)) in self.animler().into_iter().enumerate().map(|(n, x)| (n == 0, x)) {
            if a.tetik == Tetik::Tik || v.is_empty() {
                v.push(Adim { oto: ilk && a.tetik != Tetik::Tik, ..Adim::default() });
                taban = 0;
                son_bitis = 0;
            } else if a.tetik == Tetik::Sonra {
                taban = son_bitis;
            }
            let adim = v.last_mut().unwrap();
            let bas = taban + a.gecikme;
            let bitis = bas + a.etkin_sure();
            son_bitis = son_bitis.max(bitis);
            adim.sure = adim.sure.max(bitis);
            adim.ogeler.push(AdimOgesi { nesne: i, anim: a, bas });
        }
        v
    }

    /// `adim` adım oynadıktan sonra hangi nesneler görünür.
    pub fn gorunurluk(&self, adim: usize) -> Vec<bool> {
        let mut g: Vec<bool> = self.nesneler.iter().map(|n| n.animler.iter().min_by_key(|a| a.sira).is_none_or(|a| a.sinif != AnimSinif::Giris)).collect();
        for a in self.adimlar().iter().take(adim) {
            for o in &a.ogeler {
                match o.anim.sinif {
                    AnimSinif::Giris => g[o.nesne] = true,
                    AnimSinif::Cikis => g[o.nesne] = false,
                    AnimSinif::Vurgu => {}
                }
            }
        }
        g
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Arka {
    Renk(u32),
    Resim(Rc<Resim>),
}

impl Default for Arka {
    fn default() -> Self {
        Arka::Renk(0xFFFFFF)
    }
}

#[derive(Debug, PartialEq)]
pub struct Resim {
    pub bayt: Vec<u8>,
    /// "png", "jpeg", "gif", "bmp".
    pub uzanti: String,
}

impl Resim {
    pub fn yeni(bayt: Vec<u8>) -> Option<Rc<Resim>> {
        let uzanti = match image::guess_format(&bayt).ok()? {
            image::ImageFormat::Png => "png",
            image::ImageFormat::Jpeg => "jpeg",
            image::ImageFormat::Gif => "gif",
            image::ImageFormat::Bmp => "bmp",
            _ => return None,
        };
        Some(Rc::new(Resim { bayt, uzanti: uzanti.into() }))
    }

    pub fn mime(&self) -> String {
        format!("image/{}", self.uzanti)
    }

    /// Piksel ölçüsü (bozuksa None).
    pub fn olcu(&self) -> Option<(u32, u32)> {
        image::ImageReader::new(std::io::Cursor::new(&self.bayt)).with_guessed_format().ok()?.into_dimensions().ok()
    }
}

/// Yer tutucunun görevi (başlık slaytı, içerik vb.).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum YerTutucu {
    Baslik,
    AltBaslik,
    Icerik,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Nesne {
    pub x: i64,
    pub y: i64,
    pub en: i64,
    pub boy: i64,
    pub don: f64,
    pub yatay_cevir: bool,
    pub dikey_cevir: bool,
    pub tur: Tur,
    pub dolgu: Option<u32>,
    /// Degrade dolgu (varsa `dolgu` ortalama rengi tutar; kaydederken o yazılır).
    pub degrade: Option<Rc<Degrade>>,
    /// (renk, kalınlık EMU).
    pub cizgi: Option<(u32, i64)>,
    pub yazi: Option<Yazi>,
    pub yer: Option<YerTutucu>,
    /// Animasyonlar (sınıf başına en çok bir).
    pub animler: Vec<Anim>,
    /// Sunumda dokununca gidilen bağlantı.
    pub kopru: Option<Kopru>,
}

/// Degrade dolgu: doğrusal (açı saat yönünde, 0 = soldan sağa) ya da merkezden yayılan.
#[derive(Clone, Debug, PartialEq)]
pub struct Degrade {
    pub aci: f64,
    pub yol: bool,
    /// (konum 0–1, renk), konuma göre sıralı.
    pub duraklar: Vec<(f64, u32)>,
}

impl Degrade {
    /// `t` (0–1) konumundaki renk.
    pub fn renk(&self, t: f64) -> u32 {
        let d = &self.duraklar;
        if d.is_empty() {
            return 0;
        }
        let t = t.clamp(0.0, 1.0);
        if t <= d[0].0 {
            return d[0].1;
        }
        for w in d.windows(2) {
            let ((p0, a), (p1, b)) = (w[0], w[1]);
            if t <= p1 {
                let k = if p1 > p0 { (t - p0) / (p1 - p0) } else { 1.0 };
                let c = |s: u32| ((((a >> s) & 255) as f64 * (1.0 - k) + ((b >> s) & 255) as f64 * k).round() as u32) << s;
                return c(16) | c(8) | c(0);
            }
        }
        d[d.len() - 1].1
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Tur {
    /// Hazır şekil: PPTX `prst` adıyla (tanınmayan ad korunur, dikdörtgen çizilir).
    Sekil(Rc<str>),
    /// Kendi yolu: 0..1 birim kareye göre SVG komutları (M, L, C, Z).
    Ozel(Rc<str>),
    /// Düz çizgi: kutunun bir köşesinden öbürüne (çevirme yönü belirler).
    Cizgi,
    /// Resim; kırpma (sol, üst, sağ, alt) 0..1.
    Resim(Rc<Resim>, [f64; 4]),
    /// Tablo: hücre metinleri, sütun enleri ve satır boyları (EMU).
    Tablo(Rc<Tablo>),
    /// Sütun, çubuk, çizgi ya da pasta grafiği.
    Grafik(Rc<Grafik>),
    /// Gruplanmış nesneler: çocuklar `ic` kutusuna göre konumlu (PPTX chOff/chExt);
    /// grubun kutusu (x, y, en, boy) onları bu kutuya ölçekler.
    Grup(Rc<Grup>),
    /// Ses ya da video.
    Medya(Rc<Medya>),
    /// Denklem (doğrusal yazım, `crate::denklem`).
    Denklem(Rc<Denklem>),
    /// Yazıt'ın gösteremediği nesne (grafik, SmartArt…): yalnız etiket.
    Bilinmeyen(Rc<str>),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Grup {
    /// Çocukların koordinat kutusu (x, y, en, boy).
    pub ic: (i64, i64, i64, i64),
    pub cocuklar: Vec<Nesne>,
}

impl Grup {
    /// Nesnelerden grup: iç kutu çocukların çevresi.
    pub fn kur(cocuklar: Vec<Nesne>) -> (Grup, (i64, i64, i64, i64)) {
        let kutular: Vec<(f64, f64, f64, f64)> = cocuklar.iter().map(Nesne::cevre).collect();
        let x0 = kutular.iter().map(|k| k.0).fold(f64::MAX, f64::min);
        let y0 = kutular.iter().map(|k| k.1).fold(f64::MAX, f64::min);
        let x1 = kutular.iter().map(|k| k.2).fold(f64::MIN, f64::max);
        let y1 = kutular.iter().map(|k| k.3).fold(f64::MIN, f64::max);
        let k = (x0.round() as i64, y0.round() as i64, ((x1 - x0).round() as i64).max(1), ((y1 - y0).round() as i64).max(1));
        (Grup { ic: k, cocuklar }, k)
    }
}

/// Medya dosyası; `poster` düzenlemede ve oynamadan önce gösterilen kare.
#[derive(Clone, Debug, PartialEq)]
pub struct Medya {
    /// Dosyanın baytları (paylaşılır: ayar değişince kopyalanmaz).
    pub bayt: Rc<[u8]>,
    /// "mp4", "webm", "mp3", "ogg", "wav", "m4a"…
    pub uzanti: String,
    pub video: bool,
    pub poster: Option<Rc<Resim>>,
    /// Slayt açılınca kendiliğinden başlar.
    pub oto: bool,
    /// Bitince baştan.
    pub dongu: bool,
}

impl Medya {
    pub fn mime(&self) -> String {
        let u = self.uzanti.as_str();
        match (self.video, u) {
            (true, "mp4" | "m4v") => "video/mp4".into(),
            (true, "webm") => "video/webm".into(),
            (true, "ogv" | "ogg") => "video/ogg".into(),
            (true, "mov") => "video/quicktime".into(),
            (true, "avi") => "video/x-msvideo".into(),
            (true, "mkv") => "video/x-matroska".into(),
            (true, "wmv") => "video/x-ms-wmv".into(),
            (true, _) => format!("video/{u}"),
            (false, "mp3") => "audio/mpeg".into(),
            (false, "m4a" | "aac") => "audio/mp4".into(),
            (false, "ogg" | "oga" | "opus") => "audio/ogg".into(),
            (false, "wav") => "audio/wav".into(),
            (false, "flac") => "audio/flac".into(),
            (false, "wma") => "audio/x-ms-wma".into(),
            (false, _) => format!("audio/{u}"),
        }
    }

    /// Uzantıdan tür: (video mu) ya da tanınmıyorsa None.
    pub fn tur_bul(uzanti: &str) -> Option<bool> {
        match uzanti.to_lowercase().as_str() {
            "mp4" | "m4v" | "webm" | "ogv" | "mov" | "avi" | "mkv" | "wmv" | "mpg" | "mpeg" => Some(true),
            "mp3" | "m4a" | "aac" | "ogg" | "oga" | "opus" | "wav" | "flac" | "wma" => Some(false),
            _ => None,
        }
    }
}

/// Denklem: doğrusal yazım, punto (yüzde) ve renk.
#[derive(Clone, Debug, PartialEq)]
pub struct Denklem {
    pub metin: String,
    pub punto: u32,
    pub renk: u32,
}

#[derive(Clone, Debug, PartialEq, Default)]
pub struct Tablo {
    pub sutunlar: Vec<i64>,
    pub satirlar: Vec<(i64, Vec<Hucre>)>,
    /// Bütün hücre kenarları: (renk, kalınlık EMU).
    pub kenar: Option<(u32, i64)>,
}

impl Tablo {
    /// Temaya göre biçimlenmiş boş tablo: başlık satırı vurgu renginde,
    /// öbür satırlar dönüşümlü açık tonda.
    pub fn yeni(satir: usize, sutun: usize, en: i64, boy: i64, tema: &Tema, yazi_tipi: Option<Rc<str>>) -> Tablo {
        let (satir, sutun) = (satir.max(1), sutun.max(1));
        let karisim = |a: u32, b: u32, t: f64| {
            let k = |s: u32| -> u32 {
                let (x, y) = (((a >> s) & 255) as f64, ((b >> s) & 255) as f64);
                ((x + (y - x) * t).round() as u32) << s
            };
            k(16) | k(8) | k(0)
        };
        let baslik_yazi = if parlaklik(tema.vurgu) < 0.6 { 0xFFFFFF } else { 0x111827 };
        let mut t = Tablo { sutunlar: vec![en / sutun as i64; sutun], satirlar: Vec::new(), kenar: Some((tema.arka, 12_700)) };
        for r in 0..satir {
            let (dolgu, renk, kalin) = if r == 0 {
                (tema.vurgu, baslik_yazi, true)
            } else {
                (karisim(tema.arka, tema.vurgu, if r % 2 == 1 { 0.22 } else { 0.12 }), tema.yazi, false)
            };
            let b = Bicim { punto: 1800, renk, kalin, yazi_tipi: yazi_tipi.clone(), ..Bicim::default() };
            let hucreler = (0..sutun)
                .map(|_| Hucre { yazi: Yazi { paragraflar: vec![Paragraf { bos_bicim: b.clone(), ..Paragraf::default() }], dikey: Dikey::Orta, ..Yazi::default() }, dolgu: Some(dolgu), ..Hucre::default() })
                .collect();
            t.satirlar.push((boy / satir as i64, hucreler));
        }
        t
    }

    pub fn satir_sayisi(&self) -> usize {
        self.satirlar.len()
    }

    pub fn sutun_sayisi(&self) -> usize {
        self.sutunlar.len()
    }

    /// Hücrenin tablo içindeki kutusu (EMU, tablo ölçüsü `en`×`boy`).
    pub fn hucre_kutusu(&self, r: usize, c: usize, en: i64, boy: i64) -> (f64, f64, f64, f64) {
        let top_en = self.sutunlar.iter().sum::<i64>().max(1) as f64;
        let top_boy = self.satirlar.iter().map(|(b, _)| *b).sum::<i64>().max(1) as f64;
        let (kx, ky) = (en as f64 / top_en, boy as f64 / top_boy);
        let x = self.sutunlar[..c.min(self.sutunlar.len())].iter().sum::<i64>() as f64 * kx;
        let y = self.satirlar[..r.min(self.satirlar.len())].iter().map(|(b, _)| *b).sum::<i64>() as f64 * ky;
        let (rs, cs) = self.kapsam(r, c);
        let w = self.sutunlar[c.min(self.sutunlar.len())..(c + cs).min(self.sutunlar.len())].iter().sum::<i64>() as f64 * kx;
        let h = self.satirlar[r.min(self.satirlar.len())..(r + rs).min(self.satirlar.len())].iter().map(|(b, _)| *b).sum::<i64>() as f64 * ky;
        (x, y, w, h)
    }

    pub fn hucre(&self, r: usize, c: usize) -> Option<&Hucre> {
        self.satirlar.get(r).and_then(|(_, h)| h.get(c))
    }

    /// Hücrenin (birleşimin kökü değilse 1×1) kapsamı.
    pub fn kapsam(&self, r: usize, c: usize) -> (usize, usize) {
        self.hucre(r, c).and_then(|h| h.birlesik).map_or((1, 1), |(a, b)| (a.max(1), b.max(1)))
    }

    /// Hücreyi örten birleşimin kökü (örtülü değilse kendisi).
    pub fn koken(&self, r: usize, c: usize) -> (usize, usize) {
        if !self.hucre(r, c).is_some_and(|h| h.ortulu) {
            return (r, c);
        }
        for r0 in (0..=r).rev() {
            for c0 in (0..=c).rev() {
                if let Some((rs, cs)) = self.hucre(r0, c0).and_then(|h| h.birlesik) {
                    if r < r0 + rs && c < c0 + cs {
                        return (r0, c0);
                    }
                }
            }
        }
        (r, c)
    }

    /// Yöne göre komşu hücre (birleşimler atlanır): dr/dc ∈ {-1, 0, 1}.
    pub fn komsu(&self, r: usize, c: usize, dr: i32, dc: i32) -> (usize, usize) {
        let (r, c) = self.koken(r, c);
        let (rs, cs) = self.kapsam(r, c);
        let nr = if dr > 0 { r + rs } else if dr < 0 { r.wrapping_sub(1) } else { r };
        let nc = if dc > 0 { c + cs } else if dc < 0 { c.wrapping_sub(1) } else { c };
        if nr >= self.satir_sayisi() || nc >= self.sutun_sayisi() {
            return (r, c);
        }
        self.koken(nr, nc)
    }

    /// İki hücreyi (ve aradaki/kesişen birleşimleri) tek hücrede birleştirir.
    /// Yazılar kökte paragraf paragraf toplanır.
    pub fn birlestir(&mut self, a: (usize, usize), b: (usize, usize)) -> bool {
        let (ns, nc) = (self.satir_sayisi(), self.sutun_sayisi());
        let (a, b) = (self.koken(a.0, a.1), self.koken(b.0, b.1));
        let mut r0 = a.0.min(b.0);
        let mut c0 = a.1.min(b.1);
        let (ka, kb) = (self.kapsam(a.0, a.1), self.kapsam(b.0, b.1));
        let mut r1 = (a.0 + ka.0).max(b.0 + kb.0).min(ns);
        let mut c1 = (a.1 + ka.1).max(b.1 + kb.1).min(nc);
        // Kesişen birleşimleri içine alana dek büyüt.
        loop {
            let onceki = (r0, c0, r1, c1);
            for r in onceki.0..onceki.2 {
                for c in onceki.1..onceki.3 {
                    let (kr, kc) = self.koken(r, c);
                    let (rs, cs) = self.kapsam(kr, kc);
                    r0 = r0.min(kr);
                    c0 = c0.min(kc);
                    r1 = r1.max(kr + rs);
                    c1 = c1.max(kc + cs);
                }
            }
            if (r0, c0, r1, c1) == onceki {
                break;
            }
        }
        if r1 - r0 < 2 && c1 - c0 < 2 {
            return false;
        }
        let mut paragraflar = Vec::new();
        for r in r0..r1 {
            for c in c0..c1 {
                let h = &mut self.satirlar[r].1[c];
                if !h.ortulu && !h.yazi.duz_metin().trim().is_empty() {
                    paragraflar.extend(h.yazi.paragraflar.iter().cloned());
                }
                if (r, c) != (r0, c0) {
                    let bos = h.clone().bosalt();
                    *h = Hucre { ortulu: true, ..bos };
                }
            }
        }
        let kok = &mut self.satirlar[r0].1[c0];
        if !paragraflar.is_empty() {
            kok.yazi.paragraflar = paragraflar;
        }
        kok.birlesik = Some((r1 - r0, c1 - c0));
        kok.ortulu = false;
        true
    }

    /// Birleşimi çözer; altta kalan hücreler kökün biçimiyle boş açılır.
    pub fn coz(&mut self, r: usize, c: usize) -> bool {
        let (r, c) = self.koken(r, c);
        let Some((rs, cs)) = self.hucre(r, c).and_then(|h| h.birlesik) else { return false };
        let sablon = self.satirlar[r].1[c].clone().bosalt();
        for rr in r..(r + rs).min(self.satir_sayisi()) {
            for cc in c..(c + cs).min(self.sutun_sayisi()) {
                if (rr, cc) != (r, c) {
                    self.satirlar[rr].1[cc] = sablon.clone();
                }
            }
        }
        self.satirlar[r].1[c].birlesik = None;
        true
    }

    /// Bütün birleşim kökleri: (satır, sütun, kapsam).
    fn birlesimler(&self) -> Vec<(usize, usize, usize, usize)> {
        let mut v = Vec::new();
        for (r, (_, h)) in self.satirlar.iter().enumerate() {
            for (c, hc) in h.iter().enumerate() {
                if let Some((rs, cs)) = hc.birlesik {
                    v.push((r, c, rs, cs));
                }
            }
        }
        v
    }

    /// Birleşim listesinden örtülü işaretlerini yeniden kurar.
    fn birlesimleri_kur(&mut self, liste: &[(usize, usize, usize, usize)]) {
        let (ns, nc) = (self.satir_sayisi(), self.sutun_sayisi());
        for (_, h) in &mut self.satirlar {
            for hc in h.iter_mut() {
                hc.birlesik = None;
                hc.ortulu = false;
            }
        }
        for &(r, c, rs, cs) in liste {
            let (rs, cs) = (rs.min(ns.saturating_sub(r)), cs.min(nc.saturating_sub(c)));
            if r >= ns || c >= nc || (rs < 2 && cs < 2) {
                continue;
            }
            for rr in r..r + rs {
                for cc in c..c + cs {
                    if let Some(h) = self.satirlar[rr].1.get_mut(cc) {
                        if (rr, cc) == (r, c) {
                            h.birlesik = Some((rs, cs));
                        } else {
                            if !h.ortulu {
                                *h = h.clone().bosalt();
                            }
                            h.ortulu = true;
                        }
                    }
                }
            }
        }
    }

    /// Tablo içindeki noktanın (EMU, tablonun sol üstüne göre) hücresi.
    pub fn hucre_at(&self, x: f64, y: f64, en: i64, boy: i64) -> Option<(usize, usize)> {
        for r in 0..self.satirlar.len() {
            for c in 0..self.sutunlar.len() {
                if self.hucre(r, c).is_some_and(|h| h.ortulu) {
                    continue;
                }
                let (hx, hy, hw, hh) = self.hucre_kutusu(r, c, en, boy);
                if x >= hx && x < hx + hw && y >= hy && y < hy + hh {
                    return Some((r, c));
                }
            }
        }
        None
    }

    /// Satır ekler (`sablon` satırının biçimiyle, boş).
    pub fn satir_ekle(&mut self, konum: usize, sablon: usize) {
        let Some((boy, hucreler)) = self.satirlar.get(sablon.min(self.satirlar.len().saturating_sub(1))).cloned() else { return };
        let konum = konum.min(self.satirlar.len());
        let liste: Vec<_> = self.birlesimler().into_iter().map(|(r, c, rs, cs)| if r >= konum { (r + 1, c, rs, cs) } else if konum < r + rs { (r, c, rs + 1, cs) } else { (r, c, rs, cs) }).collect();
        let bos: Vec<Hucre> = hucreler.into_iter().map(Hucre::bosalt).collect();
        self.satirlar.insert(konum, (boy, bos));
        self.birlesimleri_kur(&liste);
    }

    pub fn sutun_ekle(&mut self, konum: usize, sablon: usize) {
        let s = sablon.min(self.sutunlar.len().saturating_sub(1));
        let en = self.sutunlar.get(s).copied().unwrap_or(914_400);
        let konum = konum.min(self.sutunlar.len());
        let liste: Vec<_> = self.birlesimler().into_iter().map(|(r, c, rs, cs)| if c >= konum { (r, c + 1, rs, cs) } else if konum < c + cs { (r, c, rs, cs + 1) } else { (r, c, rs, cs) }).collect();
        self.sutunlar.insert(konum, en);
        for (_, h) in &mut self.satirlar {
            let yeni = h.get(s).cloned().map(Hucre::bosalt).unwrap_or_default();
            h.insert(konum.min(h.len()), yeni);
        }
        self.birlesimleri_kur(&liste);
    }

    pub fn satir_sil(&mut self, r: usize) {
        if self.satirlar.len() > 1 && r < self.satirlar.len() {
            let mut liste = Vec::new();
            for (r0, c0, rs, cs) in self.birlesimler() {
                if r0 == r && rs > 1 {
                    // Kök siliniyor: yazısı alttaki satıra geçer.
                    let kok = self.satirlar[r0].1[c0].clone();
                    self.satirlar[r0 + 1].1[c0] = Hucre { ortulu: false, ..kok };
                    liste.push((r0, c0, rs - 1, cs));
                } else if r0 > r {
                    liste.push((r0 - 1, c0, rs, cs));
                } else if r0 < r && r < r0 + rs {
                    liste.push((r0, c0, rs - 1, cs));
                } else if r0 != r {
                    liste.push((r0, c0, rs, cs));
                }
            }
            self.satirlar.remove(r);
            self.birlesimleri_kur(&liste);
        }
    }

    pub fn sutun_sil(&mut self, c: usize) {
        if self.sutunlar.len() > 1 && c < self.sutunlar.len() {
            let mut liste = Vec::new();
            for (r0, c0, rs, cs) in self.birlesimler() {
                if c0 == c && cs > 1 {
                    let kok = self.satirlar[r0].1[c0].clone();
                    self.satirlar[r0].1[c0 + 1] = Hucre { ortulu: false, ..kok };
                    liste.push((r0, c0, rs, cs - 1));
                } else if c0 > c {
                    liste.push((r0, c0 - 1, rs, cs));
                } else if c0 < c && c < c0 + cs {
                    liste.push((r0, c0, rs, cs - 1));
                } else if c0 != c {
                    liste.push((r0, c0, rs, cs));
                }
            }
            self.sutunlar.remove(c);
            for (_, h) in &mut self.satirlar {
                if c < h.len() {
                    h.remove(c);
                }
            }
            self.birlesimleri_kur(&liste);
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GrafikTur {
    Sutun,
    Cubuk,
    Cizgi,
    Pasta,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Seri {
    pub ad: String,
    pub degerler: Vec<f64>,
    pub renk: u32,
    /// Birleşik grafikte serinin kendi türü (yoksa grafiğinki).
    pub tur: Option<GrafikTur>,
}

/// Dosyadaki grafiğin hücre başvuruları (`c:f`); hesap tablosunda değerler bunlardan yenilenir.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct GrafikBaglari {
    pub kategori: Option<String>,
    /// Seri sırasıyla (ad başvurusu, değer başvurusu).
    pub seriler: Vec<(Option<String>, Option<String>)>,
}

#[derive(Clone, Debug)]
pub struct Grafik {
    /// Karşılaştırmada yok sayılır (yalnız yenileme bilgisi).
    pub baglar: Option<Rc<GrafikBaglari>>,
    pub tur: GrafikTur,
    pub baslik: String,
    pub kategoriler: Vec<String>,
    pub seriler: Vec<Seri>,
    /// Pasta dilimlerinin renkleri (kategori sırasıyla).
    pub dilim_renkleri: Vec<u32>,
    pub gosterge: bool,
    pub yazi_rengi: u32,
}

/// Office'in varsayılan grafik renkleri.
pub const GRAFIK_RENKLERI: [u32; 6] = [0x4472C4, 0xED7D31, 0xA5A5A5, 0xFFC000, 0x5B9BD5, 0x70AD47];

impl PartialEq for Grafik {
    fn eq(&self, o: &Grafik) -> bool {
        self.tur == o.tur && self.baslik == o.baslik && self.kategoriler == o.kategoriler && self.seriler == o.seriler && self.dilim_renkleri == o.dilim_renkleri && self.gosterge == o.gosterge && self.yazi_rengi == o.yazi_rengi
    }
}

impl Grafik {
    pub fn ornek(tur: GrafikTur, yazi_rengi: u32) -> Grafik {
        let kategoriler: Vec<String> = [tr("1. dönem"), tr("2. dönem"), tr("3. dönem"), tr("4. dönem")].iter().map(|s| s.to_string()).collect();
        let seriler = if tur == GrafikTur::Pasta {
            vec![Seri { ad: tr("Satış").into(), degerler: vec![8.2, 3.2, 1.4, 1.2], renk: GRAFIK_RENKLERI[0], tur: None }]
        } else {
            vec![
                Seri { ad: tr("Seri 1").into(), degerler: vec![4.3, 2.5, 3.5, 4.5], renk: GRAFIK_RENKLERI[0], tur: None },
                Seri { ad: tr("Seri 2").into(), degerler: vec![2.4, 4.4, 1.8, 2.8], renk: GRAFIK_RENKLERI[1], tur: None },
                Seri { ad: tr("Seri 3").into(), degerler: vec![2.0, 2.0, 3.0, 5.0], renk: GRAFIK_RENKLERI[2], tur: None },
            ]
        };
        Grafik { baglar: None, tur, baslik: String::new(), kategoriler, seriler, dilim_renkleri: Vec::new(), gosterge: true, yazi_rengi }
    }

    /// Pasta dilimi rengi.
    pub fn dilim_rengi(&self, i: usize) -> u32 {
        self.dilim_renkleri.get(i).copied().unwrap_or(GRAFIK_RENKLERI[i % GRAFIK_RENKLERI.len()])
    }

    /// Sütun/kategori sayılarını eşitler (eksik değer 0).
    pub fn duzelt(&mut self) {
        let n = self.kategoriler.len();
        for s in &mut self.seriler {
            s.degerler.resize(n, 0.0);
        }
    }
}

#[derive(Clone, Debug, PartialEq, Default)]
pub struct Hucre {
    pub yazi: Yazi,
    pub dolgu: Option<u32>,
    /// Birleştirilmiş hücrenin kökü: (satır, sütun) kapsamı.
    pub birlesik: Option<(usize, usize)>,
    /// Başka bir hücrenin birleşimi altında kalıyor (çizilmez).
    pub ortulu: bool,
}

impl Hucre {
    /// Biçimi kalan boş hücre.
    pub fn bosalt(mut self) -> Hucre {
        let b = self.yazi.paragraflar.first().map(|p| p.bicim().clone()).unwrap_or_default();
        let p0 = self.yazi.paragraflar.first().cloned().unwrap_or_default();
        self.yazi.paragraflar = vec![Paragraf { dilimler: Vec::new(), bos_bicim: b, ..p0 }];
        self.birlesik = None;
        self.ortulu = false;
        self
    }
}

impl Nesne {
    pub fn yeni(tur: Tur, x: i64, y: i64, en: i64, boy: i64) -> Self {
        Nesne { x, y, en, boy, don: 0.0, yatay_cevir: false, dikey_cevir: false, tur, dolgu: None, degrade: None, cizgi: None, yazi: None, yer: None, animler: Vec::new(), kopru: None }
    }

    /// Döndürülmüş kutunun eksenlere hizalı çevresi (x0, y0, x1, y1).
    pub fn cevre(&self) -> (f64, f64, f64, f64) {
        let (w, h) = (self.en as f64, self.boy as f64);
        let (cx, cy) = (self.x as f64 + w / 2.0, self.y as f64 + h / 2.0);
        let (s, c) = self.don.to_radians().sin_cos();
        let (ew, eh) = ((w * c).abs() + (h * s).abs(), (w * s).abs() + (h * c).abs());
        (cx - ew / 2.0, cy - eh / 2.0, cx + ew / 2.0, cy + eh / 2.0)
    }

    /// Grubun çocukları slayt koordinatlarında (grubun ölçeği ve dönüşü uygulanmış).
    pub fn grup_cocuklari(&self) -> Vec<Nesne> {
        let Tur::Grup(g) = &self.tur else { return Vec::new() };
        let (ix, iy, iw, ih) = g.ic;
        let sx = self.en as f64 / iw.max(1) as f64;
        let sy = self.boy as f64 / ih.max(1) as f64;
        let (gcx, gcy) = (self.x as f64 + self.en as f64 / 2.0, self.y as f64 + self.boy as f64 / 2.0);
        let (s, c) = self.don.to_radians().sin_cos();
        g.cocuklar
            .iter()
            .map(|n| {
                let mut m = n.clone();
                let nx = self.x as f64 + (n.x - ix) as f64 * sx;
                let ny = self.y as f64 + (n.y - iy) as f64 * sy;
                let (nw, nh) = (n.en as f64 * sx, n.boy as f64 * sy);
                // Merkez grubun merkezi çevresinde döner.
                let (mx, my) = (nx + nw / 2.0 - gcx, ny + nh / 2.0 - gcy);
                let (rx, ry) = (gcx + mx * c - my * s, gcy + mx * s + my * c);
                m.x = (rx - nw / 2.0).round() as i64;
                m.y = (ry - nh / 2.0).round() as i64;
                m.en = nw.round() as i64;
                m.boy = nh.round() as i64;
                m.don = (n.don + self.don).rem_euclid(360.0);
                // Yazı da grupla birlikte ölçeklenir.
                let k = sx.min(sy);
                if (k - 1.0).abs() > 1e-3 {
                    if let Some(y) = m.yazi.as_mut() {
                        y.olcek *= k;
                    }
                }
                m
            })
            .collect()
    }

    /// Nesnedeki ilk bağlantı (nesnenin kendisi, yoksa yazısındaki).
    pub fn ilk_kopru(&self) -> Option<&Kopru> {
        self.kopru.as_ref().or_else(|| self.yazi.as_ref().and_then(|y| y.paragraflar.iter().flat_map(|p| p.dilimler.iter()).find_map(|d| d.bicim.kopru.as_ref())))
    }

    pub fn yazi_alabilir(&self) -> bool {
        matches!(self.tur, Tur::Sekil(_) | Tur::Ozel(_))
    }

    #[cfg(test)]
    pub fn metin(&self) -> String {
        self.yazi.as_ref().map(Yazi::duz_metin).unwrap_or_default()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Hiza {
    #[default]
    Sol,
    Orta,
    Sag,
    IkiYana,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Dikey {
    #[default]
    Ust,
    Orta,
    Alt,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Yazi {
    pub paragraflar: Vec<Paragraf>,
    pub dikey: Dikey,
    /// İç boşluk (sol, üst, sağ, alt) EMU.
    pub bosluk: [i64; 4],
    /// Satıra sığmayan sözcük alt satıra geçer.
    pub sar: bool,
    /// Kutuya sığdırma: yazı bu oranla küçültülür (1 = olduğu gibi).
    pub olcek: f64,
    /// Dikey yazı: 0 yatay, 90 saat yönünde, 270 saatin tersine döndürülmüş.
    pub yon: u16,
}

impl Default for Yazi {
    fn default() -> Self {
        Yazi { paragraflar: vec![Paragraf::default()], dikey: Dikey::Ust, bosluk: [91_440, 45_720, 91_440, 45_720], sar: true, olcek: 1.0, yon: 0 }
    }
}

impl Yazi {
    pub fn duz_metin(&self) -> String {
        self.paragraflar.iter().map(|p| p.metin()).collect::<Vec<_>>().join("\n")
    }

    pub fn bos_mu(&self) -> bool {
        self.paragraflar.iter().all(|p| p.metin().trim().is_empty())
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Paragraf {
    pub dilimler: Vec<Dilim>,
    pub hiza: Hiza,
    /// Madde imi (None: yok).
    pub madde: Option<char>,
    pub duzey: u8,
    /// Sol girinti EMU (madde imi bunun `asili` solunda).
    pub sol: i64,
    pub asili: i64,
    /// Satır aralığı oranı (1 = tek).
    pub aralik: f64,
    /// Paragraf öncesi/sonrası boşluk (EMU).
    pub once: i64,
    pub sonra: i64,
    /// Boş paragrafın yazı biçimi (yazınca kullanılır).
    pub bos_bicim: Bicim,
}

impl Default for Paragraf {
    fn default() -> Self {
        Paragraf { dilimler: Vec::new(), hiza: Hiza::Sol, madde: None, duzey: 0, sol: 0, asili: 0, aralik: 1.0, once: 0, sonra: 0, bos_bicim: Bicim::default() }
    }
}

impl Paragraf {
    pub fn metin(&self) -> String {
        self.dilimler.iter().map(|d| d.metin.as_str()).collect()
    }

    /// Paragrafın baskın biçimi (ilk dilim ya da boş paragraf biçimi).
    pub fn bicim(&self) -> &Bicim {
        self.dilimler.first().map_or(&self.bos_bicim, |d| &d.bicim)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Dilim {
    pub metin: String,
    pub bicim: Bicim,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Bicim {
    /// Yüzde punto (PPTX `sz`): 1800 = 18 pt.
    pub punto: u32,
    pub kalin: bool,
    pub italik: bool,
    pub alti: bool,
    pub ustu: bool,
    pub renk: u32,
    pub yazi_tipi: Option<Rc<str>>,
    /// Yazıya bağlı bağlantı.
    pub kopru: Option<Kopru>,
}

impl Default for Bicim {
    fn default() -> Self {
        Bicim { punto: 1800, kalin: false, italik: false, alti: false, ustu: false, renk: 0x000000, yazi_tipi: None, kopru: None }
    }
}

// ---------------------------------------------------------------- hazır slaytlar

/// Yeni slaydın yerleşimi.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Yerlesim {
    BaslikSlayti,
    BaslikVeIcerik,
    YalnizBaslik,
    IkiIcerik,
    Bos,
}

/// Temanın yeni slaytlara verdiği renkler.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Tema {
    pub ad: &'static str,
    pub arka: u32,
    pub baslik: u32,
    pub yazi: u32,
    pub vurgu: u32,
    pub yazi_tipi: Option<&'static str>,
}

// dil: tablo
pub const TEMALAR: [Tema; 6] = [
    Tema { ad: "Beyaz", arka: 0xFFFFFF, baslik: 0x1F2937, yazi: 0x374151, vurgu: 0x2563EB, yazi_tipi: None },
    Tema { ad: "Gece", arka: 0x111827, baslik: 0xF9FAFB, yazi: 0xD1D5DB, vurgu: 0x60A5FA, yazi_tipi: None },
    Tema { ad: "Deniz", arka: 0x0E4D64, baslik: 0xFFFFFF, yazi: 0xD8F3F7, vurgu: 0x5EEAD4, yazi_tipi: None },
    Tema { ad: "Kâğıt", arka: 0xFBF7EF, baslik: 0x7C2D12, yazi: 0x44403C, vurgu: 0xC2410C, yazi_tipi: Some("DejaVu Serif") },
    Tema { ad: "Orman", arka: 0x14532D, baslik: 0xFEFCE8, yazi: 0xDCFCE7, vurgu: 0xFACC15, yazi_tipi: None },
    Tema { ad: "Gül", arka: 0xFFF1F2, baslik: 0x9F1239, yazi: 0x4C0519, vurgu: 0xE11D48, yazi_tipi: None },
];

#[allow(clippy::too_many_arguments)]
fn yazi_kutusu(yer: YerTutucu, x: i64, y: i64, en: i64, boy: i64, punto: u32, renk: u32, hiza: Hiza, dikey: Dikey, madde: bool, tema: &Tema) -> Nesne {
    let mut n = Nesne::yeni(Tur::Sekil("rect".into()), x, y, en, boy);
    let bicim = Bicim { punto, renk, yazi_tipi: tema.yazi_tipi.map(Into::into), ..Bicim::default() };
    let p = Paragraf {
        hiza,
        madde: madde.then_some('•'),
        sol: if madde { 342_900 } else { 0 },
        asili: if madde { 342_900 } else { 0 },
        aralik: if madde { 1.0 } else { 0.9 },
        once: if madde { 127_000 } else { 0 },
        bos_bicim: bicim,
        ..Paragraf::default()
    };
    n.yazi = Some(Yazi { paragraflar: vec![p], dikey, ..Yazi::default() });
    n.yer = Some(yer);
    n
}

impl Sunum {
    /// Seçilen yerleşimle yeni slayt (yer tutucular boş).
    pub fn yeni_slayt(&self, y: Yerlesim, tema: &Tema) -> Slayt {
        let (w, h) = (self.en, self.boy);
        let kenar = w / 16;
        let ic_en = w - 2 * kenar;
        let mut s = Slayt { arka: Arka::Renk(tema.arka), ..Slayt::default() };
        let baslik_boy = h * 18 / 100;
        match y {
            Yerlesim::BaslikSlayti => {
                s.nesneler.push(yazi_kutusu(YerTutucu::Baslik, kenar, h * 30 / 100, ic_en, h * 24 / 100, 4400, tema.baslik, Hiza::Orta, Dikey::Alt, false, tema));
                s.nesneler.push(yazi_kutusu(YerTutucu::AltBaslik, kenar, h * 57 / 100, ic_en, h * 16 / 100, 2400, tema.yazi, Hiza::Orta, Dikey::Ust, false, tema));
            }
            Yerlesim::BaslikVeIcerik | Yerlesim::YalnizBaslik | Yerlesim::IkiIcerik => {
                s.nesneler.push(yazi_kutusu(YerTutucu::Baslik, kenar, h * 6 / 100, ic_en, baslik_boy, 3600, tema.baslik, Hiza::Sol, Dikey::Orta, false, tema));
                let ust = h * 6 / 100 + baslik_boy + h * 3 / 100;
                let boy = h - ust - h * 7 / 100;
                if y == Yerlesim::BaslikVeIcerik {
                    s.nesneler.push(yazi_kutusu(YerTutucu::Icerik, kenar, ust, ic_en, boy, 2400, tema.yazi, Hiza::Sol, Dikey::Ust, true, tema));
                } else if y == Yerlesim::IkiIcerik {
                    let ara = w / 40;
                    let yarim = (ic_en - ara) / 2;
                    s.nesneler.push(yazi_kutusu(YerTutucu::Icerik, kenar, ust, yarim, boy, 2000, tema.yazi, Hiza::Sol, Dikey::Ust, true, tema));
                    s.nesneler.push(yazi_kutusu(YerTutucu::Icerik, kenar + yarim + ara, ust, yarim, boy, 2000, tema.yazi, Hiza::Sol, Dikey::Ust, true, tema));
                }
            }
            Yerlesim::Bos => {}
        }
        s
    }

    /// Tek başlık slaytlı yeni sunum.
    pub fn yeni() -> Self {
        let mut s = Sunum::default();
        let ilk = s.yeni_slayt(Yerlesim::BaslikSlayti, &TEMALAR[0]);
        s.slaytlar.push(ilk);
        s.asil_kur();
        s
    }

    /// Asıl slaytta başlık ve içerik yer tutucusu yoksa ekler: biçimleri ilk
    /// slaytlardaki yer tutuculardan (yoksa beyaz temadan), arka planı ilk slayttan.
    pub fn asil_kur(&mut self) {
        let mut ornek = self.yeni_slayt(Yerlesim::BaslikVeIcerik, &TEMALAR[0]);
        let bicim_bul = |yer: &[YerTutucu]| -> Option<(Bicim, Hiza)> {
            self.slaytlar.iter().flat_map(|s| s.nesneler.iter()).find(|n| n.yer.is_some_and(|y| yer.contains(&y)) && n.yazi.is_some()).map(|n| {
                let p = &n.yazi.as_ref().unwrap().paragraflar[0];
                (Bicim { kopru: None, ..p.bicim().clone() }, p.hiza)
            })
        };
        let baslik = bicim_bul(&[YerTutucu::Baslik]);
        let govde = bicim_bul(&[YerTutucu::Icerik]);
        for n in &mut ornek.nesneler {
            let kaynak = if n.yer == Some(YerTutucu::Baslik) { baslik.as_ref() } else { govde.as_ref() };
            if let (Some((b, hz)), Some(y)) = (kaynak, n.yazi.as_mut()) {
                let p = &mut y.paragraflar[0];
                p.bos_bicim = b.clone();
                if n.yer == Some(YerTutucu::Baslik) {
                    p.hiza = *hz;
                }
            }
        }
        if self.asil == Slayt::default() {
            if let Some(ilk) = self.slaytlar.first() {
                self.asil.arka = ilk.arka.clone();
            }
        }
        for yer in [YerTutucu::Baslik, YerTutucu::Icerik] {
            if !self.asil.nesneler.iter().any(|n| n.yer == Some(yer)) {
                if let Some(n) = ornek.nesneler.iter().find(|n| n.yer == Some(yer)) {
                    self.asil.nesneler.push(n.clone());
                }
            }
        }
    }

    /// Asıl slaydın yer tutucusu.
    pub fn asil_yeri(&self, yer: YerTutucu) -> Option<&Nesne> {
        self.asil.nesneler.iter().find(|n| n.yer == Some(yer))
    }

    /// Slaytın başlığı.
    #[cfg(test)]
    pub fn baslik(&self, i: usize) -> String {
        self.slaytlar
            .get(i)
            .and_then(|s| s.nesneler.iter().find(|n| n.yer == Some(YerTutucu::Baslik)).map(Nesne::metin))
            .unwrap_or_default()
            .lines()
            .next()
            .unwrap_or("")
            .to_string()
    }
}

// ---------------------------------------------------------------- renk

/// HSL dönüşümüyle parlaklık değiştirme (PPTX lumMod/lumOff, tint/shade).
pub fn hsl(rgb: u32) -> (f64, f64, f64) {
    let r = ((rgb >> 16) & 255) as f64 / 255.0;
    let g = ((rgb >> 8) & 255) as f64 / 255.0;
    let b = (rgb & 255) as f64 / 255.0;
    let mx = r.max(g).max(b);
    let mn = r.min(g).min(b);
    let l = (mx + mn) / 2.0;
    if (mx - mn).abs() < 1e-9 {
        return (0.0, 0.0, l);
    }
    let d = mx - mn;
    let s = if l > 0.5 { d / (2.0 - mx - mn) } else { d / (mx + mn) };
    let h = if mx == r {
        (g - b) / d + if g < b { 6.0 } else { 0.0 }
    } else if mx == g {
        (b - r) / d + 2.0
    } else {
        (r - g) / d + 4.0
    } / 6.0;
    (h, s, l)
}

pub fn rgb_hsl(h: f64, s: f64, l: f64) -> u32 {
    let k = |p: f64, q: f64, mut t: f64| {
        if t < 0.0 {
            t += 1.0;
        }
        if t > 1.0 {
            t -= 1.0;
        }
        if t < 1.0 / 6.0 {
            p + (q - p) * 6.0 * t
        } else if t < 0.5 {
            q
        } else if t < 2.0 / 3.0 {
            p + (q - p) * (2.0 / 3.0 - t) * 6.0
        } else {
            p
        }
    };
    let (r, g, b) = if s == 0.0 {
        (l, l, l)
    } else {
        let q = if l < 0.5 { l * (1.0 + s) } else { l + s - l * s };
        let p = 2.0 * l - q;
        (k(p, q, h + 1.0 / 3.0), k(p, q, h), k(p, q, h - 1.0 / 3.0))
    };
    let c = |v: f64| (v.clamp(0.0, 1.0) * 255.0).round() as u32;
    (c(r) << 16) | (c(g) << 8) | c(b)
}

/// Rengin parlaklığı (0..1): koyu zemine açık yazı seçmek için.
pub fn parlaklik(rgb: u32) -> f64 {
    let r = ((rgb >> 16) & 255) as f64;
    let g = ((rgb >> 8) & 255) as f64;
    let b = (rgb & 255) as f64;
    (0.299 * r + 0.587 * g + 0.114 * b) / 255.0
}

#[cfg(test)]
mod testler {
    use super::*;

    #[test]
    fn hsl_gidis_donus() {
        for c in [0x4472C4, 0xED7D31, 0x000000, 0xFFFFFF, 0x7F7F7F, 0x70AD47] {
            let (h, s, l) = hsl(c);
            let d = rgb_hsl(h, s, l);
            let fark = |a: u32, b: u32, k: u32| ((a >> k) & 255).abs_diff((b >> k) & 255);
            assert!(fark(c, d, 16) <= 1 && fark(c, d, 8) <= 1 && fark(c, d, 0) <= 1, "{c:06x} {d:06x}");
        }
    }

    #[test]
    fn yeni_sunum() {
        let s = Sunum::yeni();
        assert_eq!(s.slaytlar.len(), 1);
        assert_eq!(s.slaytlar[0].nesneler.len(), 2);
        let t = s.yeni_slayt(Yerlesim::IkiIcerik, &TEMALAR[1]);
        assert_eq!(t.nesneler.len(), 3);
        assert_eq!(t.arka, Arka::Renk(0x111827));
    }
}

/// Testlerde animasyonları karşılaştırmak için özet.
#[cfg(test)]
pub fn tests_anim_ozeti(sl: &Slayt) -> Vec<(usize, AnimSinif, Efekt, Tetik, u32, u32)> {
    sl.animler().into_iter().map(|(i, _, a)| (i, a.sinif, a.efekt, a.tetik, a.gecikme, if a.efekt == Efekt::Belir { 0 } else { a.sure })).collect()
}

/// Testlerde: her sınıftan ve tetikten animasyon.
#[cfg(test)]
pub fn animler_ekle(sl: &mut Slayt) {
    let mut a = Anim::yeni(AnimSinif::Giris, Efekt::Ucarak, 1);
    a.tetik = Tetik::Sonra;
    a.gecikme = 250;
    sl.nesneler[2].animler.push(a);
    let mut b = Anim::yeni(AnimSinif::Giris, Efekt::Solma, 2);
    b.tetik = Tetik::Birlikte;
    b.sure = 1000;
    sl.nesneler[4].animler.push(b);
    sl.nesneler[2].animler.push(Anim::yeni(AnimSinif::Vurgu, Efekt::Don, 3));
    let mut c = Anim::yeni(AnimSinif::Vurgu, Efekt::Nabiz, 4);
    c.tetik = Tetik::Sonra;
    sl.nesneler[4].animler.push(c);
    sl.nesneler[2].animler.push(Anim::yeni(AnimSinif::Cikis, Efekt::Yakinlas, 5));
    let mut d = Anim::yeni(AnimSinif::Cikis, Efekt::Belir, 6);
    d.tetik = Tetik::Birlikte;
    d.gecikme = 500;
    sl.nesneler[4].animler.push(d);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kutu() -> Nesne {
        Nesne::yeni(Tur::Sekil("rect".into()), 0, 0, 10, 10)
    }

    #[test]
    fn adim_zamanlari() {
        let mut sl = Slayt { nesneler: (0..5).map(|_| kutu()).collect(), ..Slayt::default() };
        animler_ekle(&mut sl);
        let ad = sl.adimlar();
        assert_eq!(ad.len(), 3);
        assert!(ad[0].oto);
        // Uçarak 250 gecikmeyle, Solma onunla birlikte (taban 0).
        assert_eq!(ad[0].ogeler.iter().map(|o| (o.nesne, o.bas)).collect::<Vec<_>>(), vec![(2, 250), (4, 0)]);
        assert_eq!(ad[0].sure, 1000);
        // Dön 1000 ms, Nabız ondan sonra.
        assert_eq!(ad[1].ogeler.iter().map(|o| o.bas).collect::<Vec<_>>(), vec![0, 1000]);
        assert_eq!(ad[2].ogeler.iter().map(|o| o.bas).collect::<Vec<_>>(), vec![0, 500]);
        assert_eq!(sl.gorunurluk(0), vec![true, true, false, true, false]);
        assert_eq!(sl.gorunurluk(1), vec![true; 5]);
        assert_eq!(sl.gorunurluk(3), vec![true, true, false, true, false]);
    }

    #[test]
    fn birlestirme() {
        let tema = TEMALAR[0];
        let mut t = Tablo::yeni(3, 3, 300, 300, &tema, None);
        assert!(t.birlestir((0, 0), (1, 1)));
        assert_eq!(t.hucre(0, 0).unwrap().birlesik, Some((2, 2)));
        assert!(t.hucre(1, 1).unwrap().ortulu);
        assert_eq!(t.koken(1, 0), (0, 0));
        assert_eq!(t.komsu(0, 0, 0, 1), (0, 2));
        assert_eq!(t.komsu(2, 1, -1, 0), (0, 0));
        assert_eq!(t.hucre_at(150.0, 150.0, 300, 300), Some((0, 0)));
        assert_eq!(t.hucre_kutusu(0, 0, 300, 300), (0.0, 0.0, 200.0, 200.0));
        // Birleşimin içine satır eklenince birleşim büyür.
        t.satir_ekle(1, 0);
        assert_eq!(t.hucre(0, 0).unwrap().birlesik, Some((3, 2)));
        assert!(t.hucre(1, 0).unwrap().ortulu);
        // Kök satırı silinince birleşim alta geçer.
        t.satir_sil(0);
        assert_eq!(t.hucre(0, 0).unwrap().birlesik, Some((2, 2)));
        t.sutun_sil(1);
        assert_eq!(t.hucre(0, 0).unwrap().birlesik, Some((2, 1)));
        assert!(t.coz(1, 0));
        assert!(t.satirlar.iter().all(|(_, r)| r.iter().all(|h| !h.ortulu && h.birlesik.is_none())));
    }
}
