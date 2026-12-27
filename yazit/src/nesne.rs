//! Ekle sekmesinin nesneleri: şekil, metin kutusu, yazı sanatı, grafik,
//! denklem ve form denetimleri (onay kutusu, açılır liste, açılan kutu).
//!
//! Her nesne bir blok paragraftır. DOCX'e Word'ün kendi öğeleriyle yazılır
//! (DrawingML şekli `wps:wsp`, grafik parçası `c:chartSpace`, OMML, içerik
//! denetimi `w:sdt`) ve geri okunur. Ekranda Yazıt çizer: şekil ve grafikler
//! SVG yol komutları ([`Parca`]) ve konumlu yazılar ([`Yazi`]) olarak.

use bacak_sdk::dil::tr;
use roxmltree::Node;

use crate::denklem;

pub const WPS_NS: &str = "http://schemas.microsoft.com/office/word/2010/wordprocessingShape";
pub const C_NS: &str = "http://schemas.openxmlformats.org/drawingml/2006/chart";
pub const W14_NS: &str = "http://schemas.microsoft.com/office/word/2010/wordml";
const A_NS: &str = "http://schemas.openxmlformats.org/drawingml/2006/main";
const WP_NS: &str = "http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing";
const R_NS: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const W_NS: &str = "http://schemas.openxmlformats.org/wordprocessingml/2006/main";
const EMU: f32 = 9525.0;

/// Renk paleti (Office teması): şekil rengi seçimi ve grafik dilimleri.
pub const PALET: [u32; 8] = [0x4472C4, 0xED7D31, 0x70AD47, 0xFFC000, 0x5B9BD5, 0xC00000, 0x7030A0, 0xA5A5A5];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CizimTuru {
    #[default]
    Sekil,
    Kutu,
    Sanat,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Cizim {
    pub tur: CizimTuru,
    /// [`SEKILLER`] sırası (metin kutusu ve yazı sanatında dikdörtgen).
    pub geo: usize,
    /// Metin kutusu / yazı sanatı biçimi ([`KUTULAR`], [`SANATLAR`]).
    pub stil: usize,
    pub dolgu: Option<u32>,
    pub cizgi: Option<u32>,
    pub metin: String,
    /// 96 dpi piksel.
    pub en: f32,
    pub boy: f32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum GrafikTuru {
    #[default]
    Sutun,
    Cubuk,
    Cizgi,
    Alan,
    Pasta,
    Halka,
}

impl GrafikTuru {
    pub const HEPSI: [GrafikTuru; 6] =
        [GrafikTuru::Sutun, GrafikTuru::Cubuk, GrafikTuru::Cizgi, GrafikTuru::Alan, GrafikTuru::Pasta, GrafikTuru::Halka];

    pub fn ad(self) -> &'static str {
        match self {
            GrafikTuru::Sutun => tr("Sütun grafiği"),
            GrafikTuru::Cubuk => tr("Çubuk grafiği"),
            GrafikTuru::Cizgi => tr("Çizgi grafiği"),
            GrafikTuru::Alan => tr("Alan grafiği"),
            GrafikTuru::Pasta => tr("Pasta grafiği"),
            GrafikTuru::Halka => tr("Halka grafiği"),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Grafik {
    pub tur: GrafikTuru,
    pub baslik: String,
    pub etiketler: Vec<String>,
    pub degerler: Vec<f64>,
    /// İlişki kimliği (`c:chart r:id`).
    pub kimlik: String,
    /// Yazıt'ta oluşturulduysa/değiştirildiyse grafik parçasının adı
    /// (`word/charts/` altında); kayıtta parça ve ilişki eklenir.
    pub yeni: Option<String>,
}

pub const GRAFIK_EN: f32 = 480.0;
pub const GRAFIK_BOY: f32 = 300.0;

#[derive(Debug, Clone, PartialEq)]
pub enum Nesne {
    Cizim(Cizim),
    Grafik(Grafik),
    /// Doğrusal yazım.
    Denklem(String),
    Onay { isaretli: bool, etiket: String },
    /// `kutu`: açılan kutu (listede olmayan değer de yazılabilir).
    Liste { kutu: bool, etiket: String, secenekler: Vec<String>, secili: String },
    /// Doldurulacak metin alanı (`w:text`) ya da tarih (`w:date`, gg.aa.yyyy).
    Alan { tarih: bool, etiket: String, deger: String },
}

/// Boş alanda görünen yönerge.
pub fn alan_yonergesi(tarih: bool) -> &'static str {
    if tarih {
        tr("Tarih seçmek için dokunun")
    } else {
        tr("Metin yazmak için dokunun")
    }
}

/// "gg.aa.yyyy" → ISO tarih (Word `w:fullDate`).
pub fn iso_tarih(t: &str) -> Option<String> {
    let mut p = t.trim().split(['.', '/', '-']);
    let (g, a, y): (u32, u32, i32) = (p.next()?.parse().ok()?, p.next()?.parse().ok()?, p.next()?.parse().ok()?);
    if p.next().is_some() || !(1..=31).contains(&g) || !(1..=12).contains(&a) || !(1000..=9999).contains(&y) {
        return None;
    }
    Some(format!("{y:04}-{a:02}-{g:02}T00:00:00Z"))
}

impl Nesne {
    pub fn ad(&self) -> &'static str {
        match self {
            Nesne::Cizim(c) => match c.tur {
                CizimTuru::Sekil => tr("Şekil"),
                CizimTuru::Kutu => tr("Metin kutusu"),
                CizimTuru::Sanat => tr("Yazı sanatı"),
            },
            Nesne::Grafik(g) => g.tur.ad(),
            Nesne::Denklem(_) => tr("Denklem"),
            Nesne::Onay { .. } => tr("Onay kutusu"),
            Nesne::Liste { kutu: false, .. } => tr("Açılır liste"),
            Nesne::Liste { kutu: true, .. } => tr("Açılan kutu"),
            Nesne::Alan { tarih: false, .. } => tr("Metin alanı"),
            Nesne::Alan { tarih: true, .. } => tr("Tarih alanı"),
        }
    }
}

impl Nesne {
    /// Düz metin dışa aktarımı ve sayaç için.
    pub fn duz_metin(&self) -> String {
        match self {
            Nesne::Cizim(c) => c.metin.clone(),
            Nesne::Grafik(g) => g.baslik.clone(),
            Nesne::Denklem(d) => denklem::gorunum(d),
            Nesne::Onay { isaretli, etiket } => format!("{} {etiket}", if *isaretli { '☒' } else { '☐' }),
            Nesne::Liste { etiket, secili, .. } => format!("{etiket}: {secili}"),
            Nesne::Alan { etiket, deger, .. } if etiket.is_empty() => deger.clone(),
            Nesne::Alan { etiket, deger, .. } => format!("{etiket}: {deger}"),
        }
    }
}

// ---------------------------------------------------------------- şekiller

/// (ad, DrawingML önayarı, en/boy oranı)
// dil: tablo
pub const SEKILLER: &[(&str, &str, f32)] = &[
    ("Dikdörtgen", "rect", 4.0 / 3.0),
    ("Yuvarlak köşeli dikdörtgen", "roundRect", 4.0 / 3.0),
    ("Elips", "ellipse", 1.0),
    ("Üçgen", "triangle", 1.0),
    ("Dik üçgen", "rtTriangle", 1.0),
    ("Eşkenar dörtgen", "diamond", 1.0),
    ("Beşgen", "pentagon", 1.0),
    ("Altıgen", "hexagon", 1.15),
    ("Yıldız", "star5", 1.0),
    ("Sağ ok", "rightArrow", 2.0),
    ("Sol ok", "leftArrow", 2.0),
    ("Kalp", "heart", 1.0),
    ("Konuşma balonu", "wedgeRoundRectCallout", 1.5),
    ("Artı", "mathPlus", 1.0),
    ("Çizgi", "line", 6.0),
    ("Ok", "straightConnector1", 6.0),
];

pub fn cizgi_mi(geo: usize) -> bool {
    matches!(SEKILLER.get(geo).map(|s| s.1), Some("line" | "straightConnector1"))
}

/// (ad, dolgu, çizgi, yazı rengi, italik)
pub type KutuStili = (&'static str, Option<u32>, Option<u32>, u32, bool);
pub const KUTULAR: &[KutuStili] = &[
    ("Basit metin kutusu", Some(0xFFFFFF), Some(0x404040), 0x1A1C22, false),
    ("Renkli zemin", Some(0xDEEAF6), None, 0x1F3864, false),
    ("Vurgulu çerçeve", Some(0xF2F2F2), Some(0x4472C4), 0x1A1C22, false),
    ("Alıntı", None, None, 0x595959, true),
    ("Not kâğıdı", Some(0xFFF2CC), Some(0xFFC000), 0x1A1C22, false),
];

/// (ad, renk, kontur, gölge, içi boş)
// dil: tablo
pub const SANATLAR: &[(&str, u32, Option<u32>, bool, bool)] = &[
    ("Mavi dolgu", 0x4472C4, None, false, false),
    ("Kırmızı, gölgeli", 0xC00000, None, true, false),
    ("İçi boş", 0x404040, Some(0x404040), false, true),
    ("Altın, gölgeli", 0xBF9000, None, true, false),
    ("Yeşil, konturlu", 0x70AD47, Some(0x385723), false, false),
    ("Gri, gölgeli", 0x7F7F7F, None, true, false),
];

/// Boyut seçimi: şeklin genişliği (piksel).
pub const BOYUTLAR: [f32; 3] = [120.0, 200.0, 320.0];

impl Cizim {
    pub fn sekil(geo: usize, renk: u32, boyut: usize) -> Cizim {
        let mut c = Cizim { tur: CizimTuru::Sekil, geo, dolgu: Some(renk), cizgi: Some(koyulastir(renk)), ..Default::default() };
        if cizgi_mi(geo) {
            c.dolgu = None;
            c.cizgi = Some(renk);
        }
        c.boyutla(boyut);
        c
    }

    pub fn kutu(stil: usize, metin: String) -> Cizim {
        let (_, dolgu, cizgi, _, _) = KUTULAR[stil.min(KUTULAR.len() - 1)];
        let mut c = Cizim { tur: CizimTuru::Kutu, stil, dolgu, cizgi, metin, en: 420.0, ..Default::default() };
        c.boy = c.kutu_boyu();
        c
    }

    pub fn sanat(stil: usize, metin: String) -> Cizim {
        let mut c = Cizim { tur: CizimTuru::Sanat, stil, metin, ..Default::default() };
        c.sanat_boyu();
        c
    }

    pub fn boyutla(&mut self, boyut: usize) {
        let oran = SEKILLER.get(self.geo).map_or(1.0, |s| s.2);
        self.en = BOYUTLAR[boyut.min(2)] * if oran > 3.0 { 2.0 } else { 1.0 };
        self.boy = if cizgi_mi(self.geo) { 24.0 } else { self.en / oran };
    }

    pub fn boyut_sirasi(&self) -> usize {
        let en = if cizgi_mi(self.geo) { self.en / 2.0 } else { self.en };
        BOYUTLAR.iter().enumerate().min_by(|a, b| (a.1 - en).abs().total_cmp(&(b.1 - en).abs())).map_or(1, |(i, _)| i)
    }

    /// Metin kutusunun yazıya göre yüksekliği (yaklaşık satır sayısından).
    pub fn kutu_boyu(&self) -> f32 {
        let satir_basina = ((self.en - 24.0) / 8.0).max(10.0) as usize;
        let satir: usize = self.metin.split('\n').map(|s| s.chars().count().div_ceil(satir_basina).max(1)).sum();
        let yukseklik = if KUTULAR.get(self.stil).is_some_and(|k| k.4) { 26.0 } else { 21.0 };
        (satir as f32 * yukseklik + 28.0).max(60.0)
    }

    fn sanat_boyu(&mut self) {
        let uzun = self.metin.lines().map(|s| s.chars().count()).max().unwrap_or(1).max(1);
        let satir = self.metin.lines().count().max(1);
        self.en = (uzun as f32 * 32.0 + 40.0).clamp(160.0, 614.0);
        self.boy = satir as f32 * 64.0 + 16.0;
    }

    pub fn metin_degistir(&mut self, metin: String) {
        self.metin = metin;
        match self.tur {
            CizimTuru::Kutu => self.boy = self.kutu_boyu(),
            CizimTuru::Sanat => self.sanat_boyu(),
            CizimTuru::Sekil => {}
        }
    }

    fn yazi_rengi(&self) -> u32 {
        match self.tur {
            CizimTuru::Kutu => KUTULAR.get(self.stil).map_or(0x1A1C22, |k| k.3),
            CizimTuru::Sanat => SANATLAR.get(self.stil).map_or(0x4472C4, |s| s.1),
            // Koyu dolgunun üstünde beyaz yazı.
            CizimTuru::Sekil => match self.dolgu {
                Some(d) if parlaklik(d) < 0.6 => 0xFFFFFF,
                _ => 0x1A1C22,
            },
        }
    }
}

fn parlaklik(r: u32) -> f32 {
    let (k, y, m) = ((r >> 16) & 255, (r >> 8) & 255, r & 255);
    (0.299 * k as f32 + 0.587 * y as f32 + 0.114 * m as f32) / 255.0
}

fn koyulastir(r: u32) -> u32 {
    let k = |v: u32| ((v as f32) * 0.7) as u32;
    (k((r >> 16) & 255) << 16) | (k((r >> 8) & 255) << 8) | k(r & 255)
}

// ---------------------------------------------------------------- çizim

/// Doldurulan/çizilen yol (SVG komutları, nesnenin kendi piksel ölçüsünde).
#[derive(Debug, Clone, PartialEq)]
pub struct Parca {
    pub yol: String,
    pub dolgu: Option<u32>,
    pub cizgi: Option<u32>,
    pub kalinlik: f32,
}

/// Konumlu yazı (nesnenin piksel ölçüsünde).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Yazi {
    pub x: f32,
    pub y: f32,
    pub en: f32,
    pub boy: f32,
    pub metin: String,
    pub punto: f32,
    pub renk: u32,
    pub kalin: bool,
    pub italik: bool,
    /// 0 sol, 1 orta, 2 sağ
    pub hiza: i32,
    pub golge: bool,
    pub kontur: Option<u32>,
    pub bos: bool,
}

fn n(v: f32) -> String {
    let v = (v * 10.0).round() / 10.0;
    if v.fract() == 0.0 { format!("{}", v as i64) } else { format!("{v}") }
}

fn cokgen(noktalar: &[(f32, f32)]) -> String {
    let mut s = String::new();
    for (i, (x, y)) in noktalar.iter().enumerate() {
        s.push_str(if i == 0 { "M " } else { " L " });
        s.push_str(&format!("{} {}", n(*x), n(*y)));
    }
    s.push_str(" Z");
    s
}

/// Şeklin yolu, (x, y, w, h) kutusunda.
pub fn sekil_yolu(prst: &str, x: f32, y: f32, w: f32, h: f32) -> String {
    let p = |fx: f32, fy: f32| (x + fx * w, y + fy * h);
    match prst {
        "roundRect" => {
            let r = w.min(h) * 0.16;
            format!(
                "M {a} {y} L {b} {y} A {r} {r} 0 0 1 {x2} {c} L {x2} {d} A {r} {r} 0 0 1 {b} {y2} L {a} {y2} A {r} {r} 0 0 1 {x} {d} L {x} {c} A {r} {r} 0 0 1 {a} {y} Z",
                a = n(x + r), b = n(x + w - r), c = n(y + r), d = n(y + h - r), r = n(r), x = n(x), y = n(y), x2 = n(x + w), y2 = n(y + h)
            )
        }
        "ellipse" => format!(
            "M {x} {cy} A {rx} {ry} 0 1 0 {x2} {cy} A {rx} {ry} 0 1 0 {x} {cy} Z",
            x = n(x), x2 = n(x + w), cy = n(y + h / 2.0), rx = n(w / 2.0), ry = n(h / 2.0)
        ),
        "triangle" => cokgen(&[p(0.5, 0.0), p(1.0, 1.0), p(0.0, 1.0)]),
        "rtTriangle" => cokgen(&[p(0.0, 0.0), p(1.0, 1.0), p(0.0, 1.0)]),
        "diamond" => cokgen(&[p(0.5, 0.0), p(1.0, 0.5), p(0.5, 1.0), p(0.0, 0.5)]),
        "pentagon" => cokgen(&[p(0.5, 0.0), p(1.0, 0.38), p(0.81, 1.0), p(0.19, 1.0), p(0.0, 0.38)]),
        "hexagon" => cokgen(&[p(0.25, 0.0), p(0.75, 0.0), p(1.0, 0.5), p(0.75, 1.0), p(0.25, 1.0), p(0.0, 0.5)]),
        "star5" => {
            let mut v = Vec::new();
            for i in 0..10 {
                let a = -std::f32::consts::FRAC_PI_2 + i as f32 * std::f32::consts::PI / 5.0;
                let r = if i % 2 == 0 { 0.5 } else { 0.2 };
                v.push(p(0.5 + r * a.cos(), 0.52 + r * a.sin() * 1.02));
            }
            cokgen(&v)
        }
        "rightArrow" => cokgen(&[p(0.0, 0.25), p(0.6, 0.25), p(0.6, 0.0), p(1.0, 0.5), p(0.6, 1.0), p(0.6, 0.75), p(0.0, 0.75)]),
        "leftArrow" => cokgen(&[p(1.0, 0.25), p(0.4, 0.25), p(0.4, 0.0), p(0.0, 0.5), p(0.4, 1.0), p(0.4, 0.75), p(1.0, 0.75)]),
        "heart" => {
            let q = |fx: f32, fy: f32| format!("{} {}", n(x + fx * w), n(y + fy * h));
            format!(
                "M {} C {} {} {} C {} {} {} C {} {} {} C {} {} {} Z",
                q(0.5, 0.3), q(0.5, 0.0), q(0.0, 0.0), q(0.0, 0.3), q(0.0, 0.6), q(0.5, 0.8), q(0.5, 1.0),
                q(0.5, 0.8), q(1.0, 0.6), q(1.0, 0.3), q(1.0, 0.0), q(0.5, 0.0), q(0.5, 0.3)
            )
        }
        "wedgeRoundRectCallout" => {
            let hb = h * 0.75;
            let r = w.min(hb) * 0.16;
            format!(
                "M {a} {y} L {b} {y} A {r} {r} 0 0 1 {x2} {c} L {x2} {d} A {r} {r} 0 0 1 {b} {yb} L {t1} {yb} L {tx} {y2} L {t2} {yb} L {a} {yb} A {r} {r} 0 0 1 {x} {d} L {x} {c} A {r} {r} 0 0 1 {a} {y} Z",
                a = n(x + r), b = n(x + w - r), c = n(y + r), d = n(y + hb - r), r = n(r), x = n(x), y = n(y),
                x2 = n(x + w), yb = n(y + hb), y2 = n(y + h), t1 = n(x + w * 0.42), tx = n(x + w * 0.2), t2 = n(x + w * 0.28)
            )
        }
        "mathPlus" => cokgen(&[
            p(0.35, 0.0), p(0.65, 0.0), p(0.65, 0.35), p(1.0, 0.35), p(1.0, 0.65), p(0.65, 0.65), p(0.65, 1.0),
            p(0.35, 1.0), p(0.35, 0.65), p(0.0, 0.65), p(0.0, 0.35), p(0.35, 0.35),
        ]),
        "line" | "straightConnector1" => format!("M {} {} L {} {}", n(x), n(y + h / 2.0), n(x + w), n(y + h / 2.0)),
        _ => cokgen(&[p(0.0, 0.0), p(1.0, 0.0), p(1.0, 1.0), p(0.0, 1.0)]),
    }
}

/// Şekil galerisi önizlemesi (48×48 kutuda).
pub fn onizleme(geo: usize) -> String {
    let (_, prst, oran) = SEKILLER[geo];
    let (w, h) = if oran >= 1.0 { (40.0, (40.0 / oran).max(14.0)) } else { (40.0 * oran, 40.0) };
    let mut yol = sekil_yolu(prst, (48.0 - w) / 2.0, (48.0 - h) / 2.0, w, h);
    if prst == "straightConnector1" {
        yol.push_str(" M 36 18 L 44 24 L 36 30");
    }
    yol
}

impl Cizim {
    pub fn cizim(&self) -> (Vec<Parca>, Vec<Yazi>) {
        let mut parcalar = Vec::new();
        let mut yazilar = Vec::new();
        let kalinlik = match self.tur {
            CizimTuru::Sekil if cizgi_mi(self.geo) => 3.0,
            CizimTuru::Kutu if self.stil == 2 => 2.5,
            _ => 1.5,
        };
        let pay = kalinlik / 2.0 + 0.5;
        if self.tur != CizimTuru::Sanat && (self.dolgu.is_some() || self.cizgi.is_some()) {
            let prst = if self.tur == CizimTuru::Sekil { SEKILLER.get(self.geo).map_or("rect", |s| s.1) } else { "rect" };
            parcalar.push(Parca {
                yol: sekil_yolu(prst, pay, pay, self.en - 2.0 * pay, self.boy - 2.0 * pay),
                dolgu: if cizgi_mi(self.geo) && self.tur == CizimTuru::Sekil { None } else { self.dolgu },
                cizgi: self.cizgi,
                kalinlik,
            });
            if prst == "straightConnector1" {
                let (w, h) = (self.en - pay, self.boy / 2.0);
                parcalar.push(Parca {
                    yol: cokgen(&[(w - 14.0, h - 7.0), (w, h), (w - 14.0, h + 7.0)]),
                    dolgu: self.cizgi,
                    cizgi: None,
                    kalinlik: 0.0,
                });
            }
        }
        if !self.metin.is_empty() && !(self.tur == CizimTuru::Sekil && cizgi_mi(self.geo)) {
            let mut y = Yazi {
                x: 12.0,
                y: 8.0,
                en: self.en - 24.0,
                boy: self.boy - 16.0,
                metin: self.metin.clone(),
                punto: 15.0,
                renk: self.yazi_rengi(),
                hiza: 1,
                ..Default::default()
            };
            match self.tur {
                CizimTuru::Kutu => {
                    y.hiza = if KUTULAR.get(self.stil).is_some_and(|k| k.4) { 1 } else { 0 };
                    y.italik = KUTULAR.get(self.stil).is_some_and(|k| k.4);
                    if y.italik {
                        y.punto = 18.0;
                    }
                }
                CizimTuru::Sanat => {
                    let (_, renk, kontur, golge, bos) = SANATLAR[self.stil.min(SANATLAR.len() - 1)];
                    y.punto = 48.0;
                    y.kalin = true;
                    y.renk = renk;
                    y.kontur = kontur;
                    y.golge = golge;
                    y.bos = bos;
                    y.x = 0.0;
                    y.en = self.en;
                    y.y = 0.0;
                    y.boy = self.boy;
                }
                CizimTuru::Sekil => {}
            }
            yazilar.push(y);
        }
        (parcalar, yazilar)
    }
}

// ---------------------------------------------------------------- grafik çizimi

fn guzel_adim(aralik: f64) -> f64 {
    if aralik <= 0.0 {
        return 1.0;
    }
    let ham = aralik / 4.0;
    let us = 10f64.powf(ham.log10().floor());
    let k = ham / us;
    us * if k <= 1.0 { 1.0 } else if k <= 2.0 { 2.0 } else if k <= 2.5 { 2.5 } else if k <= 5.0 { 5.0 } else { 10.0 }
}

fn sayi(v: f64) -> String {
    let s = if (v - v.round()).abs() < 1e-9 { format!("{}", v.round() as i64) } else { format!("{:.2}", v) };
    let s = if s.contains('.') { s.trim_end_matches('0').trim_end_matches('.').to_string() } else { s };
    s.replace('.', ",")
}

fn dikdortgen(x: f32, y: f32, w: f32, h: f32) -> String {
    cokgen(&[(x, y), (x + w, y), (x + w, y + h), (x, y + h)])
}

fn yazi(x: f32, y: f32, en: f32, metin: String, punto: f32, hiza: i32) -> Yazi {
    Yazi { x, y, en, boy: punto * 1.6, metin, punto, renk: 0x404040, hiza, ..Default::default() }
}

impl Grafik {
    pub fn ornek(tur: GrafikTuru) -> Grafik {
        Grafik {
            tur,
            baslik: tr("Grafik başlığı").into(),
            etiketler: [tr("Ocak"), tr("Şubat"), tr("Mart"), tr("Nisan")].map(String::from).to_vec(),
            degerler: vec![12.0, 19.0, 8.0, 15.0],
            ..Default::default()
        }
    }

    /// "Ocak: 12" satırlarından veri; okunamayan satır atlanır.
    pub fn veriyi_oku(metin: &str) -> (Vec<String>, Vec<f64>) {
        let mut e = Vec::new();
        let mut d = Vec::new();
        for satir in metin.lines() {
            let satir = satir.trim();
            let Some((a, b)) = satir.rsplit_once([':', '\t', ';', '=']).or_else(|| satir.rsplit_once(' ')) else { continue };
            let Ok(v) = b.trim().replace(',', ".").parse::<f64>() else { continue };
            if v.is_finite() {
                e.push(a.trim().to_string());
                d.push(v);
            }
        }
        (e, d)
    }

    pub fn veri_metni(&self) -> String {
        self.etiketler.iter().zip(&self.degerler).map(|(e, d)| format!("{e}: {}", sayi(*d))).collect::<Vec<_>>().join("\n")
    }

    pub fn cizim(&self) -> (Vec<Parca>, Vec<Yazi>) {
        let (w, h) = (GRAFIK_EN, GRAFIK_BOY);
        let mut p = vec![Parca { yol: dikdortgen(0.5, 0.5, w - 1.0, h - 1.0), dolgu: Some(0xFFFFFF), cizgi: Some(0xD9D9D9), kalinlik: 1.0 }];
        let mut y = Vec::new();
        let ust = if self.baslik.is_empty() { 16.0 } else { 44.0 };
        if !self.baslik.is_empty() {
            let mut b = yazi(0.0, 10.0, w, self.baslik.clone(), 16.0, 1);
            b.kalin = true;
            b.renk = 0x262626;
            y.push(b);
        }
        let say = self.degerler.len().min(self.etiketler.len());
        if say == 0 {
            y.push(yazi(0.0, h / 2.0 - 10.0, w, tr("Veri yok").into(), 13.0, 1));
            return (p, y);
        }
        let veri = &self.degerler[..say];
        match self.tur {
            GrafikTuru::Pasta | GrafikTuru::Halka => {
                let toplam: f64 = veri.iter().map(|v| v.max(0.0)).sum();
                let (cx, cy) = (150.0, ust + (h - ust) / 2.0);
                let r = ((h - ust) / 2.0 - 12.0).min(130.0);
                let ri = if self.tur == GrafikTuru::Halka { r * 0.55 } else { 0.0 };
                let mut aci = -std::f64::consts::FRAC_PI_2;
                for (i, v) in veri.iter().enumerate() {
                    let renk = PALET[i % PALET.len()];
                    let pay = if toplam > 0.0 { v.max(0.0) / toplam } else { 0.0 };
                    let son = aci + pay * std::f64::consts::TAU;
                    let nk = |a: f64, r: f32| (cx + r * a.cos() as f32, cy + r * a.sin() as f32);
                    let yol = if pay >= 0.9999 {
                        let mut s = format!("M {} {} A {r} {r} 0 1 0 {} {} A {r} {r} 0 1 0 {} {} Z", n(cx - r), n(cy), n(cx + r), n(cy), n(cx - r), n(cy), r = n(r));
                        if ri > 0.0 {
                            s.push_str(&format!(" M {} {} A {r} {r} 0 1 1 {} {} A {r} {r} 0 1 1 {} {} Z", n(cx - ri), n(cy), n(cx + ri), n(cy), n(cx - ri), n(cy), r = n(ri)));
                        }
                        s
                    } else if pay > 0.0 {
                        let buyuk = if pay > 0.5 { 1 } else { 0 };
                        let (a1, a2) = (nk(aci, r), nk(son, r));
                        if ri > 0.0 {
                            let (b1, b2) = (nk(aci, ri), nk(son, ri));
                            format!(
                                "M {} {} A {r} {r} 0 {buyuk} 1 {} {} L {} {} A {ri} {ri} 0 {buyuk} 0 {} {} Z",
                                n(a1.0), n(a1.1), n(a2.0), n(a2.1), n(b2.0), n(b2.1), n(b1.0), n(b1.1), r = n(r), ri = n(ri)
                            )
                        } else {
                            format!("M {} {} L {} {} A {r} {r} 0 {buyuk} 1 {} {} Z", n(cx), n(cy), n(a1.0), n(a1.1), n(a2.0), n(a2.1), r = n(r))
                        }
                    } else {
                        String::new()
                    };
                    if !yol.is_empty() {
                        p.push(Parca { yol, dolgu: Some(renk), cizgi: Some(0xFFFFFF), kalinlik: 1.5 });
                    }
                    // Lejant
                    let ly = ust + 8.0 + i as f32 * 24.0;
                    if ly < h - 20.0 {
                        p.push(Parca { yol: dikdortgen(310.0, ly + 3.0, 12.0, 12.0), dolgu: Some(renk), cizgi: None, kalinlik: 0.0 });
                        let yuzde = (pay * 100.0).round();
                        y.push(yazi(328.0, ly, w - 336.0, format!("{} (%{})", self.etiketler[i], sayi(yuzde)), 12.0, 0));
                    }
                    aci = son;
                }
            }
            _ => {
                let yatay = self.tur == GrafikTuru::Cubuk;
                let enk = veri.iter().copied().fold(0.0f64, f64::min);
                let enb = veri.iter().copied().fold(0.0f64, f64::max);
                let adim = guzel_adim(enb - enk);
                let alt_s = (enk / adim).floor() * adim;
                let ust_s = ((enb / adim).ceil() * adim).max(alt_s + adim);
                let (ox, oy) = (if yatay { 92.0 } else { 52.0 }, ust);
                let (pw, ph) = (w - ox - 18.0, h - ust - 36.0);
                let olc = |v: f64| ((v - alt_s) / (ust_s - alt_s)) as f32;
                // Izgara ve eksen sayıları
                let mut izgara = String::new();
                let mut t = alt_s;
                while t <= ust_s + adim * 0.01 {
                    let k = olc(t);
                    if yatay {
                        let x = ox + k * pw;
                        izgara.push_str(&format!("M {} {} L {} {} ", n(x), n(oy), n(x), n(oy + ph)));
                        y.push(yazi(x - 30.0, oy + ph + 6.0, 60.0, sayi(t), 11.0, 1));
                    } else {
                        let yy = oy + ph - k * ph;
                        izgara.push_str(&format!("M {} {} L {} {} ", n(ox), n(yy), n(ox + pw), n(yy)));
                        y.push(yazi(0.0, yy - 9.0, ox - 6.0, sayi(t), 11.0, 2));
                    }
                    t += adim;
                }
                p.push(Parca { yol: izgara, dolgu: None, cizgi: Some(0xE0E0E0), kalinlik: 1.0 });
                let dilim = if yatay { ph } else { pw } / say as f32;
                let sifir = olc(0.0);
                let renk = PALET[0];
                let mut noktalar = Vec::new();
                for (i, v) in veri.iter().enumerate() {
                    let k = olc(*v);
                    match self.tur {
                        GrafikTuru::Cubuk => {
                            let yy = oy + i as f32 * dilim + dilim * 0.2;
                            let (x1, x2) = (ox + sifir.min(k) * pw, ox + sifir.max(k) * pw);
                            p.push(Parca { yol: dikdortgen(x1, yy, (x2 - x1).max(0.5), dilim * 0.6), dolgu: Some(renk), cizgi: None, kalinlik: 0.0 });
                            y.push(yazi(0.0, yy + dilim * 0.3 - 9.0, ox - 8.0, self.etiketler[i].clone(), 11.0, 2));
                            y.push(yazi(x2 + 4.0, yy + dilim * 0.3 - 9.0, 60.0, sayi(*v), 11.0, 0));
                        }
                        GrafikTuru::Sutun => {
                            let xx = ox + i as f32 * dilim + dilim * 0.2;
                            let (y1, y2) = (oy + ph - sifir.max(k) * ph, oy + ph - sifir.min(k) * ph);
                            p.push(Parca { yol: dikdortgen(xx, y1, dilim * 0.6, (y2 - y1).max(0.5)), dolgu: Some(renk), cizgi: None, kalinlik: 0.0 });
                            y.push(yazi(xx - dilim * 0.2, oy + ph + 6.0, dilim, self.etiketler[i].clone(), 11.0, 1));
                            y.push(yazi(xx - dilim * 0.2, y1 - 18.0, dilim, sayi(*v), 11.0, 1));
                        }
                        _ => {
                            let xx = ox + i as f32 * dilim + dilim / 2.0;
                            let yy = oy + ph - k * ph;
                            noktalar.push((xx, yy));
                            y.push(yazi(xx - dilim / 2.0, oy + ph + 6.0, dilim, self.etiketler[i].clone(), 11.0, 1));
                            y.push(yazi(xx - dilim / 2.0, yy - 22.0, dilim, sayi(*v), 11.0, 1));
                        }
                    }
                }
                if !noktalar.is_empty() {
                    let cizgi: String = noktalar
                        .iter()
                        .enumerate()
                        .map(|(i, (x, yy))| format!("{}{} {} ", if i == 0 { "M " } else { "L " }, n(*x), n(*yy)))
                        .collect();
                    if self.tur == GrafikTuru::Alan {
                        let taban = oy + ph - sifir * ph;
                        let (ilk, son) = (noktalar[0].0, noktalar[noktalar.len() - 1].0);
                        p.push(Parca {
                            yol: format!("{cizgi}L {} {} L {} {} Z", n(son), n(taban), n(ilk), n(taban)),
                            dolgu: Some(0xB4C7E7),
                            cizgi: None,
                            kalinlik: 0.0,
                        });
                    }
                    p.push(Parca { yol: cizgi, dolgu: None, cizgi: Some(renk), kalinlik: 2.5 });
                    if self.tur == GrafikTuru::Cizgi {
                        for (x, yy) in &noktalar {
                            p.push(Parca { yol: sekil_yolu("ellipse", x - 4.0, yy - 4.0, 8.0, 8.0), dolgu: Some(renk), cizgi: Some(0xFFFFFF), kalinlik: 1.0 });
                        }
                    }
                }
                // Eksen çizgisi (sıfır)
                let eksen = if yatay {
                    let x = ox + sifir * pw;
                    format!("M {} {} L {} {}", n(x), n(oy), n(x), n(oy + ph))
                } else {
                    let yy = oy + ph - sifir * ph;
                    format!("M {} {} L {} {}", n(ox), n(yy), n(ox + pw), n(yy))
                };
                p.push(Parca { yol: eksen, dolgu: None, cizgi: Some(0x808080), kalinlik: 1.0 });
            }
        }
        (p, y)
    }

    /// `word/charts/…xml` parçası (değerler önbellekte, çalışma kitabı yok).
    pub fn parca_xml(&self) -> String {
        let say = self.degerler.len().min(self.etiketler.len());
        let mut kat = format!(r#"<c:cat><c:strLit><c:ptCount val="{say}"/>"#);
        let mut deg = format!(r#"<c:val><c:numLit><c:formatCode>General</c:formatCode><c:ptCount val="{say}"/>"#);
        for i in 0..say {
            kat.push_str(&format!(r#"<c:pt idx="{i}"><c:v>{}</c:v></c:pt>"#, kac(&self.etiketler[i])));
            deg.push_str(&format!(r#"<c:pt idx="{i}"><c:v>{}</c:v></c:pt>"#, self.degerler[i]));
        }
        kat.push_str("</c:strLit></c:cat>");
        deg.push_str("</c:numLit></c:val>");
        let dolgu = |r: u32| format!(r#"<c:spPr><a:solidFill><a:srgbClr val="{r:06X}"/></a:solidFill></c:spPr>"#);
        let pasta = matches!(self.tur, GrafikTuru::Pasta | GrafikTuru::Halka);
        let mut seri = String::from(r#"<c:ser><c:idx val="0"/><c:order val="0"/><c:tx><c:v>Seri 1</c:v></c:tx>"#);
        if self.tur == GrafikTuru::Cizgi {
            seri.push_str(&format!(r#"<c:spPr><a:ln w="31750"><a:solidFill><a:srgbClr val="{:06X}"/></a:solidFill></a:ln></c:spPr><c:marker><c:symbol val="circle"/><c:size val="6"/></c:marker>"#, PALET[0]));
        } else if !pasta {
            seri.push_str(&dolgu(PALET[0]));
        }
        if matches!(self.tur, GrafikTuru::Sutun | GrafikTuru::Cubuk) {
            seri.push_str(r#"<c:invertIfNegative val="0"/>"#);
        }
        if pasta {
            for i in 0..say {
                seri.push_str(&format!(r#"<c:dPt><c:idx val="{i}"/><c:bubble3D val="0"/>{}</c:dPt>"#, dolgu(PALET[i % PALET.len()])));
            }
        }
        seri.push_str(r#"<c:dLbls><c:showLegendKey val="0"/><c:showVal val="1"/><c:showCatName val="0"/><c:showSerName val="0"/><c:showPercent val="0"/><c:showBubbleSize val="0"/></c:dLbls>"#);
        seri.push_str(&kat);
        seri.push_str(&deg);
        if self.tur == GrafikTuru::Cizgi {
            seri.push_str(r#"<c:smooth val="0"/>"#);
        }
        seri.push_str("</c:ser>");
        let eksenler = r#"<c:axId val="50010"/><c:axId val="50020"/>"#;
        let tablo = match self.tur {
            GrafikTuru::Sutun | GrafikTuru::Cubuk => format!(
                r#"<c:barChart><c:barDir val="{}"/><c:grouping val="clustered"/><c:varyColors val="0"/>{seri}<c:gapWidth val="80"/>{eksenler}</c:barChart>"#,
                if self.tur == GrafikTuru::Sutun { "col" } else { "bar" }
            ),
            GrafikTuru::Cizgi => format!(r#"<c:lineChart><c:grouping val="standard"/><c:varyColors val="0"/>{seri}<c:marker val="1"/>{eksenler}</c:lineChart>"#),
            GrafikTuru::Alan => format!(r#"<c:areaChart><c:grouping val="standard"/><c:varyColors val="0"/>{seri}{eksenler}</c:areaChart>"#),
            GrafikTuru::Pasta => format!(r#"<c:pieChart><c:varyColors val="1"/>{seri}<c:firstSliceAng val="0"/></c:pieChart>"#),
            GrafikTuru::Halka => format!(r#"<c:doughnutChart><c:varyColors val="1"/>{seri}<c:firstSliceAng val="0"/><c:holeSize val="55"/></c:doughnutChart>"#),
        };
        let yatay = self.tur == GrafikTuru::Cubuk;
        let eksen_xml = if pasta {
            String::new()
        } else {
            format!(
                r#"<c:catAx><c:axId val="50010"/><c:scaling><c:orientation val="{}"/></c:scaling><c:delete val="0"/><c:axPos val="{}"/><c:numFmt formatCode="General" sourceLinked="0"/><c:tickLblPos val="low"/><c:crossAx val="50020"/><c:crosses val="autoZero"/><c:auto val="1"/><c:lblAlgn val="ctr"/><c:lblOffset val="100"/></c:catAx><c:valAx><c:axId val="50020"/><c:scaling><c:orientation val="minMax"/></c:scaling><c:delete val="0"/><c:axPos val="{}"/><c:majorGridlines><c:spPr><a:ln><a:solidFill><a:srgbClr val="E0E0E0"/></a:solidFill></a:ln></c:spPr></c:majorGridlines><c:numFmt formatCode="General" sourceLinked="0"/><c:tickLblPos val="nextTo"/><c:crossAx val="50010"/><c:crosses val="autoZero"/><c:crossBetween val="between"/></c:valAx>"#,
                if yatay { "maxMin" } else { "minMax" },
                if yatay { "l" } else { "b" },
                if yatay { "b" } else { "l" }
            )
        };
        let baslik = if self.baslik.is_empty() {
            r#"<c:autoTitleDeleted val="1"/>"#.to_string()
        } else {
            format!(
                r#"<c:title><c:tx><c:rich><a:bodyPr/><a:lstStyle/><a:p><a:pPr><a:defRPr sz="1400" b="1"/></a:pPr><a:r><a:rPr lang="tr-TR" sz="1400" b="1"/><a:t>{}</a:t></a:r></a:p></c:rich></c:tx><c:overlay val="0"/></c:title><c:autoTitleDeleted val="0"/>"#,
                kac(&self.baslik)
            )
        };
        let lejant = if pasta { r#"<c:legend><c:legendPos val="r"/><c:overlay val="0"/></c:legend>"# } else { "" };
        format!(
            r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<c:chartSpace xmlns:c="{C_NS}" xmlns:a="{A_NS}" xmlns:r="{R_NS}"><c:lang val="tr-TR"/><c:roundedCorners val="0"/><c:chart>{baslik}<c:plotArea><c:layout/>{tablo}{eksen_xml}</c:plotArea>{lejant}<c:plotVisOnly val="1"/><c:dispBlanksAs val="gap"/></c:chart></c:chartSpace>"#
        )
    }

    /// Grafik parçasından veri (ilk seri). Tanınmayan grafikte `None`.
    pub fn parcadan(&mut self, xml: &str) -> Option<()> {
        let doc = roxmltree::Document::parse(xml).ok()?;
        let c = |n: &Node, ad: &str| n.is_element() && n.tag_name().namespace() == Some(C_NS) && n.tag_name().name() == ad;
        let alan = doc.descendants().find(|d| c(d, "plotArea"))?;
        let tablo = alan.children().find(|d| {
            d.is_element() && matches!(d.tag_name().name(), "barChart" | "lineChart" | "pieChart" | "doughnutChart" | "areaChart")
        })?;
        self.tur = match tablo.tag_name().name() {
            "barChart" => {
                let yon = tablo.children().find(|d| c(d, "barDir")).and_then(|d| d.attribute("val"));
                if yon == Some("bar") { GrafikTuru::Cubuk } else { GrafikTuru::Sutun }
            }
            "lineChart" => GrafikTuru::Cizgi,
            "areaChart" => GrafikTuru::Alan,
            "doughnutChart" => GrafikTuru::Halka,
            _ => GrafikTuru::Pasta,
        };
        let seri = tablo.children().find(|d| c(d, "ser"))?;
        let noktalar = |ad: &str| -> Vec<(usize, String)> {
            let Some(k) = seri.children().find(|d| c(d, ad)) else { return Vec::new() };
            let mut v: Vec<(usize, String)> = k
                .descendants()
                .filter(|d| c(d, "pt"))
                .filter_map(|pt| {
                    let i = pt.attribute("idx")?.parse().ok()?;
                    let t = pt.children().find(|d| c(d, "v"))?.text()?.to_string();
                    Some((i, t))
                })
                .collect();
            v.sort_by_key(|(i, _)| *i);
            v.dedup_by_key(|(i, _)| *i);
            v
        };
        let kat = noktalar("cat");
        let deg = noktalar("val");
        if deg.is_empty() {
            return None;
        }
        self.etiketler.clear();
        self.degerler.clear();
        for (i, v) in &deg {
            self.degerler.push(v.parse().unwrap_or(0.0));
            self.etiketler.push(kat.iter().find(|(k, _)| k == i).map_or_else(|| (i + 1).to_string(), |(_, t)| t.clone()));
        }
        self.baslik = doc
            .descendants()
            .find(|d| c(d, "title") && d.parent().is_some_and(|p| c(&p, "chart")))
            .map(|t| t.descendants().filter(|d| d.tag_name().name() == "t").filter_map(|d| d.text()).collect())
            .unwrap_or_default();
        Some(())
    }
}

fn kac(s: &str) -> String {
    let mut x = String::new();
    for c in s.chars() {
        match c {
            '&' => x.push_str("&amp;"),
            '<' => x.push_str("&lt;"),
            '>' => x.push_str("&gt;"),
            '"' => x.push_str("&quot;"),
            c if (c as u32) < 0x20 && c != '\t' => {}
            c => x.push(c),
        }
    }
    x
}

// ---------------------------------------------------------------- DOCX yazma

fn satir_ici(sira: u32, ad: &str, en: f32, boy: f32, veri_uri: &str, govde: &str) -> String {
    let (cx, cy) = ((en * EMU).round() as u64, (boy * EMU).round() as u64);
    format!(
        r#"<w:r><w:drawing><wp:inline xmlns:wp="{WP_NS}" distT="0" distB="0" distL="0" distR="0"><wp:extent cx="{cx}" cy="{cy}"/><wp:effectExtent l="0" t="0" r="0" b="0"/><wp:docPr id="{sira}" name="{}"/><wp:cNvGraphicFramePr/><a:graphic xmlns:a="{A_NS}"><a:graphicData uri="{veri_uri}">{govde}</a:graphicData></a:graphic></wp:inline></w:drawing></w:r>"#,
        kac(ad)
    )
}

fn renk_xml(r: Option<u32>) -> String {
    match r {
        Some(r) => format!(r#"<a:solidFill><a:srgbClr val="{r:06X}"/></a:solidFill>"#),
        None => "<a:noFill/>".into(),
    }
}

/// Metin kutusu içeriği: her satır bir paragraf.
fn kutu_icerigi(metin: &str, rpr: &str, jc: &str) -> String {
    let mut x = String::from("<wps:txbx><w:txbxContent>");
    for satir in metin.split('\n') {
        x.push_str(&format!("<w:p><w:pPr>{jc}</w:pPr>"));
        if !satir.is_empty() {
            x.push_str(&format!(r#"<w:r>{rpr}<w:t xml:space="preserve">{}</w:t></w:r>"#, kac(satir)));
        }
        x.push_str("</w:p>");
    }
    x.push_str("</w:txbxContent></wps:txbx>");
    x
}

impl Cizim {
    fn ad_isareti(&self) -> String {
        match self.tur {
            CizimTuru::Sekil => format!("Yazit:sekil:{}", SEKILLER.get(self.geo).map_or("Şekil", |s| s.0)),
            CizimTuru::Kutu => format!("Yazit:kutu:{}", self.stil),
            CizimTuru::Sanat => format!("Yazit:sanat:{}", self.stil),
        }
    }

    pub fn xml(&self, sira: u32) -> String {
        let cizgi_sekli = self.tur == CizimTuru::Sekil && cizgi_mi(self.geo);
        let prst = if self.tur == CizimTuru::Sekil { SEKILLER.get(self.geo).map_or("rect", |s| s.1) } else { "rect" };
        let (en, boy) = (self.en, if cizgi_sekli { 0.0 } else { self.boy });
        let (cx, cy) = ((en * EMU).round() as u64, (boy * EMU).round() as u64);
        let kalinlik = match self.tur {
            CizimTuru::Kutu if self.stil == 2 => 31750,
            CizimTuru::Sekil if cizgi_sekli => 38100,
            _ => 19050,
        };
        let ok = if prst == "straightConnector1" { r#"<a:tailEnd type="triangle"/>"# } else { "" };
        let cizgi = match (self.tur, self.cizgi) {
            (CizimTuru::Sanat, _) | (_, None) => "<a:ln><a:noFill/></a:ln>".to_string(),
            (_, Some(r)) => format!(r#"<a:ln w="{kalinlik}">{}{ok}</a:ln>"#, renk_xml(Some(r))),
        };
        let dolgu = if self.tur == CizimTuru::Sanat || cizgi_sekli { "<a:noFill/>".to_string() } else { renk_xml(self.dolgu) };
        let metinli = !self.metin.is_empty() && !cizgi_sekli;
        let icerik = if metinli {
            let renk = self.yazi_rengi();
            let (rpr, jc) = match self.tur {
                CizimTuru::Sanat => {
                    let (_, _, kontur, golge, bos) = SANATLAR[self.stil.min(SANATLAR.len() - 1)];
                    let mut r = String::from("<w:rPr><w:b/><w:bCs/>");
                    if bos || kontur.is_some() {
                        r.push_str("<w:outline/>");
                    }
                    if golge {
                        r.push_str("<w:shadow/>");
                    }
                    r.push_str(&format!(r#"<w:color w:val="{renk:06X}"/><w:sz w:val="72"/><w:szCs w:val="72"/></w:rPr>"#));
                    (r, r#"<w:jc w:val="center"/>"#)
                }
                CizimTuru::Kutu => {
                    let italik = KUTULAR.get(self.stil).is_some_and(|k| k.4);
                    let r = format!(
                        r#"<w:rPr>{}<w:color w:val="{renk:06X}"/>{}</w:rPr>"#,
                        if italik { "<w:i/><w:iCs/>" } else { "" },
                        if italik { r#"<w:sz w:val="28"/><w:szCs w:val="28"/>"# } else { "" }
                    );
                    (r, if italik { r#"<w:jc w:val="center"/>"# } else { "" })
                }
                CizimTuru::Sekil => (format!(r#"<w:rPr><w:color w:val="{renk:06X}"/></w:rPr>"#), r#"<w:jc w:val="center"/>"#),
            };
            kutu_icerigi(&self.metin, &rpr, jc)
        } else {
            String::new()
        };
        let govde = format!(
            r#"<wps:wsp xmlns:wps="{WPS_NS}"><wps:cNvSpPr{}/><wps:spPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="{cx}" cy="{cy}"/></a:xfrm><a:prstGeom prst="{prst}"><a:avLst/></a:prstGeom>{dolgu}{cizgi}</wps:spPr>{icerik}<wps:bodyPr rot="0" vert="horz" wrap="square" lIns="91440" tIns="45720" rIns="91440" bIns="45720" anchor="{}" anchorCtr="0"><a:noAutofit/></wps:bodyPr></wps:wsp>"#,
            if self.tur == CizimTuru::Sekil { "" } else { r#" txBox="1""# },
            if self.tur == CizimTuru::Kutu && !KUTULAR.get(self.stil).is_some_and(|k| k.4) { "t" } else { "ctr" }
        );
        format!(
            r#"<w:p><w:pPr><w:jc w:val="center"/></w:pPr>{}</w:p>"#,
            satir_ici(sira, &self.ad_isareti(), en, boy, "http://schemas.microsoft.com/office/word/2010/wordprocessingShape", &govde)
        )
    }
}

impl Nesne {
    /// Nesnenin paragraf XML'i. `sira`: belgede tekil çizim numarası.
    pub fn xml(&self, sira: u32) -> String {
        match self {
            Nesne::Cizim(c) => c.xml(sira),
            Nesne::Grafik(g) => {
                let govde = format!(r#"<c:chart xmlns:c="{C_NS}" xmlns:r="{R_NS}" r:id="{}"/>"#, kac(&g.kimlik));
                format!(
                    r#"<w:p><w:pPr><w:jc w:val="center"/></w:pPr>{}</w:p>"#,
                    satir_ici(sira, tr("Grafik"), GRAFIK_EN, GRAFIK_BOY, C_NS, &govde)
                )
            }
            Nesne::Denklem(d) => denklem::paragraf_xml(d),
            Nesne::Onay { isaretli, etiket } => format!(
                r#"<w:p><w:sdt><w:sdtPr><w14:checkbox xmlns:w14="{W14_NS}"><w14:checked w14:val="{}"/><w14:checkedState w14:val="2612" w14:font="MS Gothic"/><w14:uncheckedState w14:val="2610" w14:font="MS Gothic"/></w14:checkbox></w:sdtPr><w:sdtContent><w:r><w:rPr><w:rFonts w:ascii="MS Gothic" w:eastAsia="MS Gothic" w:hAnsi="MS Gothic" w:hint="eastAsia"/></w:rPr><w:t>{}</w:t></w:r></w:sdtContent></w:sdt><w:r><w:t xml:space="preserve"> {}</w:t></w:r></w:p>"#,
                u8::from(*isaretli),
                if *isaretli { '☒' } else { '☐' },
                kac(etiket)
            ),
            Nesne::Liste { kutu, etiket, secenekler, secili } => {
                let ad = if *kutu { "comboBox" } else { "dropDownList" };
                let mut ogeler = String::new();
                for s in secenekler {
                    ogeler.push_str(&format!(r#"<w:listItem w:displayText="{0}" w:value="{0}"/>"#, kac(s)));
                }
                let son = if secili.is_empty() { String::new() } else { format!(r#" w:lastValue="{}""#, kac(secili)) };
                let gosterilen = if secili.is_empty() { tr("Bir öğe seçin.") } else { secili.as_str() };
                let etiket_xml =
                    if etiket.is_empty() { String::new() } else { format!(r#"<w:r><w:t xml:space="preserve">{}: </w:t></w:r>"#, kac(etiket)) };
                format!(
                    r#"<w:p>{etiket_xml}<w:sdt><w:sdtPr><w:alias w:val="{}"/>{}<w:{ad}{son}>{ogeler}</w:{ad}></w:sdtPr><w:sdtContent><w:r><w:t xml:space="preserve">{}</w:t></w:r></w:sdtContent></w:sdt></w:p>"#,
                    kac(etiket),
                    if secili.is_empty() { "<w:showingPlcHdr/>" } else { "" },
                    kac(gosterilen)
                )
            }
            Nesne::Alan { tarih, etiket, deger } => {
                let etiket_xml =
                    if etiket.is_empty() { String::new() } else { format!(r#"<w:r><w:t xml:space="preserve">{}: </w:t></w:r>"#, kac(etiket)) };
                let tur = if *tarih {
                    let tam = iso_tarih(deger).map(|t| format!(r#" w:fullDate="{t}""#)).unwrap_or_default();
                    format!(r#"<w:date{tam}><w:dateFormat w:val="dd.MM.yyyy"/><w:lid w:val="tr-TR"/><w:storeMappedDataAs w:val="dateTime"/><w:calendar w:val="gregorian"/></w:date>"#)
                } else {
                    "<w:text/>".to_string()
                };
                let bos = deger.trim().is_empty();
                let gosterilen = if bos { alan_yonergesi(*tarih) } else { deger.as_str() };
                format!(
                    r#"<w:p>{etiket_xml}<w:sdt><w:sdtPr><w:alias w:val="{}"/>{}{tur}</w:sdtPr><w:sdtContent><w:r><w:t xml:space="preserve">{}</w:t></w:r></w:sdtContent></w:sdt></w:p>"#,
                    kac(etiket),
                    if bos { "<w:showingPlcHdr/>" } else { "" },
                    kac(gosterilen)
                )
            }
        }
    }
}

// ---------------------------------------------------------------- DOCX okuma

fn ns(n: &Node, ns: &str, ad: &str) -> bool {
    n.is_element() && n.tag_name().namespace() == Some(ns) && n.tag_name().name() == ad
}

fn renk_oku(n: Option<Node>) -> Option<Option<u32>> {
    let n = n?;
    if n.children().any(|c| ns(&c, A_NS, "noFill")) {
        return Some(None);
    }
    let dolgu = n.children().find(|c| ns(c, A_NS, "solidFill"))?;
    let r = dolgu
        .children()
        .find(|c| ns(c, A_NS, "srgbClr"))
        .and_then(|c| c.attribute("val"))
        .and_then(|v| u32::from_str_radix(v, 16).ok())
        // Tema rengi: varsayılan mavi.
        .unwrap_or(PALET[0]);
    Some(Some(r))
}

/// Paragraftaki tek DrawingML şekli (`wps:wsp`).
pub fn cizim_oku(p: Node) -> Option<Cizim> {
    let mut sekiller = p.descendants().filter(|d| ns(d, WPS_NS, "wsp") && !d.ancestors().any(|a| a.tag_name().name() == "Fallback"));
    let wsp = sekiller.next()?;
    if sekiller.next().is_some() || p.descendants().any(|d| ns(&d, A_NS, "blip")) {
        return None;
    }
    let cerceve = wsp.ancestors().find(|a| a.tag_name().namespace() == Some(WP_NS) && a.tag_name().name() == "inline")?;
    let kapsam = cerceve.children().find(|c| ns(c, WP_NS, "extent"))?;
    let olcu = |ad| kapsam.attribute(ad).and_then(|v: &str| v.parse::<f32>().ok()).map(|v| v / EMU);
    let ad = cerceve.children().find(|c| ns(c, WP_NS, "docPr")).and_then(|d| d.attribute("name")).unwrap_or("");
    let sppr = wsp.children().find(|c| ns(c, WPS_NS, "spPr"))?;
    let prst = sppr.children().find(|c| ns(c, A_NS, "prstGeom")).and_then(|g| g.attribute("prst"))?;
    let mut c = Cizim { en: olcu("cx")?, boy: olcu("cy")?, ..Default::default() };
    let mut parca = ad.splitn(3, ':');
    match (parca.next(), parca.next(), parca.next()) {
        (Some("Yazit"), Some("kutu"), Some(s)) => {
            c.tur = CizimTuru::Kutu;
            c.stil = s.parse().unwrap_or(0).min(KUTULAR.len() - 1);
        }
        (Some("Yazit"), Some("sanat"), Some(s)) => {
            c.tur = CizimTuru::Sanat;
            c.stil = s.parse().unwrap_or(0).min(SANATLAR.len() - 1);
        }
        _ => {
            c.geo = SEKILLER.iter().position(|s| s.1 == prst)?;
            // Word'ün metin kutusu (txBox) dikdörtgen: basit metin kutusu.
            let metin_kutusu = wsp.children().find(|c| ns(c, WPS_NS, "cNvSpPr")).and_then(|n| n.attribute("txBox")) == Some("1");
            if metin_kutusu && prst == "rect" {
                c.tur = CizimTuru::Kutu;
            }
        }
    }
    c.dolgu = renk_oku(Some(sppr)).unwrap_or(None);
    c.cizgi = renk_oku(sppr.children().find(|c| ns(c, A_NS, "ln"))).unwrap_or(if prst == "line" { Some(0) } else { None });
    if cizgi_mi(c.geo) && c.tur == CizimTuru::Sekil {
        c.boy = 24.0;
    }
    if let Some(icerik) = wsp.descendants().find(|d| ns(d, W_NS, "txbxContent")) {
        let satirlar: Vec<String> = icerik
            .children()
            .filter(|d| ns(d, W_NS, "p"))
            .map(|p| p.descendants().filter(|d| ns(d, W_NS, "t")).filter_map(|d| d.text()).collect())
            .collect();
        c.metin = satirlar.join("\n");
    }
    Some(c)
}

/// Paragraftaki tek grafiğin ilişki kimliği (veri sonra parçadan okunur).
pub fn grafik_kimligi(p: Node) -> Option<String> {
    let mut grafikler = p.descendants().filter(|d| ns(d, C_NS, "chart"));
    let g = grafikler.next()?;
    if grafikler.next().is_some() {
        return None;
    }
    g.attribute((R_NS, "id")).map(str::to_string)
}

fn duz_metin(n: Node) -> String {
    n.descendants().filter(|d| ns(d, W_NS, "t")).filter_map(|d| d.text()).collect()
}

/// Etiketli tek içerik denetimi (onay kutusu, açılır liste, açılan kutu) olan paragraf.
pub fn form_oku(p: Node) -> Option<Nesne> {
    let cocuklar: Vec<Node> = p
        .children()
        .filter(|c| c.is_element() && !matches!(c.tag_name().name(), "pPr" | "bookmarkStart" | "bookmarkEnd" | "proofErr"))
        .collect();
    let sdtler: Vec<&Node> = cocuklar.iter().filter(|c| ns(c, W_NS, "sdt")).collect();
    if sdtler.len() != 1 || cocuklar.iter().any(|c| !ns(c, W_NS, "sdt") && !ns(c, W_NS, "r")) {
        return None;
    }
    let sdt = *sdtler[0];
    let pr = sdt.children().find(|c| ns(c, W_NS, "sdtPr"))?;
    let icerik = sdt.children().find(|c| ns(c, W_NS, "sdtContent"))?;
    let etiket: String = cocuklar.iter().filter(|c| ns(c, W_NS, "r")).map(|r| duz_metin(*r)).collect();
    let etiket = etiket.trim().trim_end_matches(':').trim().to_string();
    if let Some(k) = pr.children().find(|c| ns(c, W14_NS, "checkbox")) {
        let isaretli = k
            .children()
            .find(|c| ns(c, W14_NS, "checked"))
            .and_then(|c| c.attribute((W14_NS, "val")))
            .is_some_and(|v| v == "1" || v == "true");
        return Some(Nesne::Onay { isaretli, etiket });
    }
    let yer_tutucu = pr.children().any(|c| ns(&c, W_NS, "showingPlcHdr"));
    for (ad, tarih) in [("text", false), ("date", true)] {
        if pr.children().any(|c| ns(&c, W_NS, ad)) {
            let deger = if yer_tutucu { String::new() } else { duz_metin(icerik).trim().to_string() };
            return Some(Nesne::Alan { tarih, etiket, deger });
        }
    }
    let liste = pr.children().find(|c| ns(c, W_NS, "dropDownList") || ns(c, W_NS, "comboBox"))?;
    let secenekler: Vec<String> = liste
        .children()
        .filter(|c| ns(c, W_NS, "listItem"))
        .filter_map(|c| c.attribute((W_NS, "displayText")).or_else(|| c.attribute((W_NS, "value"))).map(str::to_string))
        .collect();
    let secili = if yer_tutucu { String::new() } else { duz_metin(icerik) };
    Some(Nesne::Liste { kutu: liste.tag_name().name() == "comboBox", etiket, secenekler, secili })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn paragraf(govde: &str) -> String {
        format!(r#"<w:body xmlns:w="{W_NS}">{govde}</w:body>"#)
    }

    #[test]
    fn cizim_gidis_donus() {
        let ornekler = [
            Cizim::sekil(8, PALET[1], 1),
            Cizim::sekil(15, PALET[0], 0),
            Cizim::kutu(4, "Not:\nYarın sınav var".into()),
            Cizim::sanat(2, "BacakOS".into()),
        ];
        for c in ornekler {
            let xml = paragraf(&c.xml(5));
            let doc = roxmltree::Document::parse(&xml).unwrap();
            let p = doc.root_element().first_element_child().unwrap();
            let geri = cizim_oku(p).unwrap();
            assert_eq!((geri.tur, geri.geo, geri.stil, &geri.metin), (c.tur, c.geo, c.stil, &c.metin));
            assert_eq!(geri.dolgu, if c.tur == CizimTuru::Sanat || cizgi_mi(c.geo) { None } else { c.dolgu });
            assert!((geri.en - c.en).abs() < 0.1);
        }
    }

    #[test]
    fn form_gidis_donus() {
        let ornekler = [
            Nesne::Onay { isaretli: true, etiket: "Kabul ediyorum".into() },
            Nesne::Liste { kutu: false, etiket: "Sınıf".into(), secenekler: vec!["9-A".into(), "9-B".into()], secili: "9-B".into() },
            Nesne::Liste { kutu: true, etiket: "Ders".into(), secenekler: vec!["Fizik".into()], secili: String::new() },
            Nesne::Alan { tarih: false, etiket: "Adı Soyadı".into(), deger: "Ayşe Yılmaz".into() },
            Nesne::Alan { tarih: false, etiket: "Okul".into(), deger: String::new() },
            Nesne::Alan { tarih: true, etiket: "Tarih".into(), deger: "10.12.2026".into() },
        ];
        for n in ornekler {
            let xml = paragraf(&n.xml(1));
            let doc = roxmltree::Document::parse(&xml).unwrap();
            let p = doc.root_element().first_element_child().unwrap();
            assert_eq!(form_oku(p).as_ref(), Some(&n));
        }
    }

    #[test]
    fn grafik_parcasi_gidis_donus() {
        for tur in GrafikTuru::HEPSI {
            let g = Grafik::ornek(tur);
            let mut geri = Grafik::default();
            geri.parcadan(&g.parca_xml()).unwrap();
            assert_eq!((geri.tur, &geri.baslik, &geri.etiketler, &geri.degerler), (tur, &g.baslik, &g.etiketler, &g.degerler));
            let (p, y) = g.cizim();
            assert!(p.len() > 2 && !y.is_empty());
        }
        let (e, d) = Grafik::veriyi_oku("Ocak: 12\nŞubat 3,5\nbozuk\nMart;7");
        assert_eq!((e, d), (vec!["Ocak".to_string(), "Şubat".into(), "Mart".into()], vec![12.0, 3.5, 7.0]));
    }
}
