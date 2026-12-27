//! Formül dili: çözümleme, yazma, başvuru kaydırma.
//!
//! İki yazım vardır:
//! - yerel (formül çubuğu): Türkçe işlev adları, `;` ayırıcı, ondalık virgül
//!   (`=EĞER(A1>0,5;"evet";"hayır")`); İngilizce adlar ve `,` ayırıcı da kabul edilir;
//! - dosya (XLSX): İngilizce adlar, `,` ayırıcı, ondalık nokta.

use bacak_sdk::dil::{tr, trf};
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::OnceLock;

use super::model::{buyuk, sade, sutun_adi, sutun_no, Adres, Hata, AZAMI_SATIR, AZAMI_SUTUN};

/// Hücre başvurusu: hedefin konumu ve `$` işaretleri.
#[derive(Clone, Debug, PartialEq)]
pub struct Basv {
    pub sayfa: Option<Rc<str>>,
    pub satir: u32,
    pub sutun: u32,
    pub satir_mutlak: bool,
    pub sutun_mutlak: bool,
}

impl Basv {
    pub fn adres(&self) -> Adres {
        Adres::yeni(self.satir, self.sutun)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AralikTuru {
    /// A1:B5
    Hucre,
    /// A:C (bütün sütunlar)
    Sutun,
    /// 2:7 (bütün satırlar)
    Satir,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Islec {
    Topla,
    Cikar,
    Carp,
    Bol,
    Us,
    Birlestir,
    Esit,
    Farkli,
    Kucuk,
    Buyuk,
    KucukEsit,
    BuyukEsit,
}

impl Islec {
    fn metin(self) -> &'static str {
        match self {
            Islec::Topla => "+",
            Islec::Cikar => "-",
            Islec::Carp => "*",
            Islec::Bol => "/",
            Islec::Us => "^",
            Islec::Birlestir => "&",
            Islec::Esit => "=",
            Islec::Farkli => "<>",
            Islec::Kucuk => "<",
            Islec::Buyuk => ">",
            Islec::KucukEsit => "<=",
            Islec::BuyukEsit => ">=",
        }
    }

    /// Öncelik (büyük önce bağlanır).
    fn oncelik(self) -> u8 {
        match self {
            Islec::Esit | Islec::Farkli | Islec::Kucuk | Islec::Buyuk | Islec::KucukEsit | Islec::BuyukEsit => 1,
            Islec::Birlestir => 2,
            Islec::Topla | Islec::Cikar => 3,
            Islec::Carp | Islec::Bol => 4,
            Islec::Us => 5,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Ifade {
    Sayi(f64),
    Metin(Rc<str>),
    Mantik(bool),
    Hata(Hata),
    Basv(Basv),
    Aralik(Basv, Basv, AralikTuru),
    /// Tekli eksi.
    Eksi(Box<Ifade>),
    /// Tekli artı (değeri değiştirmez, yazımda korunur).
    Arti(Box<Ifade>),
    Yuzde(Box<Ifade>),
    Ikili(Islec, Box<Ifade>, Box<Ifade>),
    /// İşlev: tablodaki sıra; bilinmeyen işlevde `None` ve özgün ad.
    Islev(Option<usize>, Rc<str>, Vec<Ifade>),
    /// Bilinmeyen ad (tanımlı ad): #AD? verir, yazımda korunur.
    Ad(Rc<str>),
    Parantez(Box<Ifade>),
}

/// İşlev tablosu satırı.
pub struct IslevAdi {
    pub en: &'static str,
    pub tr: &'static str,
    /// XLSX'te `_xlfn.` önekiyle saklanır (Excel 2010 sonrası işlevler).
    pub xlfn: bool,
}

/// Türkçe arayüzde işlevler Türkçe Excel adlarıyla, diğer dillerde İngilizce
/// gösterilir. Okurken ikisi de geçerlidir; dosyada hep İngilizce saklanır.
pub fn turkce_adlar() -> bool {
    bacak_sdk::dil::etkin() == "tr"
}

impl IslevAdi {
    /// Ekranda gösterilen ad.
    pub fn yerel(&self) -> &'static str {
        if turkce_adlar() { self.tr } else { self.en }
    }
}

/// Mantık değerinin ekranda gösterilen adı.
pub fn mantik_yerel(b: bool) -> &'static str {
    match (b, turkce_adlar()) {
        (true, true) => "DOĞRU",
        (false, true) => "YANLIŞ",
        (true, false) => "TRUE",
        (false, false) => "FALSE",
    }
}

macro_rules! islevler {
    ($( $en:literal $tr:literal $($x:ident)? ),* $(,)?) => {
        &[ $( IslevAdi { en: $en, tr: $tr, xlfn: islevler!(@x $($x)?) } ),* ]
    };
    (@x x) => { true };
    (@x) => { false };
}

pub static ISLEVLER: &[IslevAdi] = islevler![
    "SUM" "TOPLA", "AVERAGE" "ORTALAMA", "MIN" "MİN", "MAX" "MAK", "COUNT" "BAĞ_DEĞ_SAY",
    "COUNTA" "BAĞ_DEĞ_DOLU_SAY", "COUNTBLANK" "BOŞLUKSAY", "IF" "EĞER", "IFERROR" "EĞERHATA",
    "IFNA" "EĞERYOKSA" x, "IFS" "ÇOKEĞER" x, "AND" "VE", "OR" "YADA", "NOT" "DEĞİL", "XOR" "ÖZELVEYA" x,
    "TRUE" "DOĞRU", "FALSE" "YANLIŞ", "ROUND" "YUVARLA", "ROUNDUP" "YUKARIYUVARLA",
    "ROUNDDOWN" "AŞAĞIYUVARLA", "INT" "TAMSAYI", "TRUNC" "NSAT", "ABS" "MUTLAK", "SQRT" "KAREKÖK",
    "POWER" "KUVVET", "MOD" "MOD", "PI" "Pİ", "SIGN" "İŞARET", "EXP" "ÜS", "LN" "LN", "LOG" "LOG",
    "LOG10" "LOG10", "FACT" "ÇARPINIM", "GCD" "OBEB", "LCM" "OKEK", "PRODUCT" "ÇARPIM",
    "SUMPRODUCT" "TOPLA.ÇARPIM", "SUMSQ" "TOPKARE", "SUMIF" "ETOPLA", "SUMIFS" "ÇOKETOPLA",
    "COUNTIF" "EĞERSAY", "COUNTIFS" "ÇOKEĞERSAY", "AVERAGEIF" "EĞERORTALAMA",
    "AVERAGEIFS" "ÇOKEĞERORTALAMA", "MAXIFS" "ÇOKEĞERMAK" x, "MINIFS" "ÇOKEĞERMİN" x,
    "MEDIAN" "ORTANCA", "MODE" "ENÇOK_OLAN", "STDEV" "STDSAPMA", "STDEV.S" "STDSAPMA.S" x,
    "STDEV.P" "STDSAPMA.P" x, "STDEVP" "STDSAPMAS", "VAR" "VAR", "VAR.S" "VAR.S" x, "VARP" "VARS",
    "RANK" "RANK", "RANK.EQ" "RANK.EŞİT" x, "LARGE" "BÜYÜK", "SMALL" "KÜÇÜK",
    "FLOOR" "TABANAYUVARLA", "CEILING" "TAVANAYUVARLA", "EVEN" "ÇİFT", "ODD" "TEK",
    "RAND" "S_SAYI_ÜRET", "RANDBETWEEN" "RASTGELEARADA", "CONCATENATE" "BİRLEŞTİR",
    "CONCAT" "ARALIKBİRLEŞTİR" x, "TEXTJOIN" "METİNBİRLEŞTİR" x, "LEFT" "SOLDAN", "RIGHT" "SAĞDAN",
    "MID" "PARÇAAL", "LEN" "UZUNLUK", "UPPER" "BÜYÜKHARF", "LOWER" "KÜÇÜKHARF",
    "PROPER" "YAZIM.DÜZENİ", "TRIM" "KIRP", "TEXT" "METNEÇEVİR", "VALUE" "SAYIYAÇEVİR",
    "REPT" "YİNELE", "SUBSTITUTE" "YERİNEKOY", "REPLACE" "DEĞİŞTİR", "FIND" "BUL", "SEARCH" "MBUL",
    "EXACT" "ÖZDEŞ", "CHAR" "DAMGA", "CODE" "KOD", "TODAY" "BUGÜN", "NOW" "ŞİMDİ", "DATE" "TARİH",
    "TIME" "ZAMAN", "YEAR" "YIL", "MONTH" "AY", "DAY" "GÜN", "HOUR" "SAAT", "MINUTE" "DAKİKA",
    "SECOND" "SANİYE", "WEEKDAY" "HAFTANINGÜNÜ", "DATEDIF" "ETARİHLİ", "DAYS" "GÜNSAY" x,
    "EDATE" "SERİTARİH", "NETWORKDAYS" "TAMİŞGÜNÜ", "VLOOKUP" "DÜŞEYARA", "HLOOKUP" "YATAYARA",
    "XLOOKUP" "ÇAPRAZARA" x, "LOOKUP" "ARA", "INDEX" "İNDİS", "MATCH" "KAÇINCI", "CHOOSE" "ELEMAN",
    "ROW" "SATIR", "COLUMN" "SÜTUN", "ROWS" "SATIRSAY", "COLUMNS" "SÜTUNSAY", "ISBLANK" "EBOŞSA",
    "ISNUMBER" "ESAYIYSA", "ISTEXT" "EMETİNSE", "ISERROR" "EHATALIYSA", "ISNA" "EYOKSA",
    "ISEVEN" "ÇİFTMİ", "ISODD" "TEKMİ", "NA" "YOKSAY",
];

/// Ad → tablo sırası (İngilizce, Türkçe ve Türkçe harfsiz yazım).
fn ad_sozlugu() -> &'static HashMap<String, usize> {
    static S: OnceLock<HashMap<String, usize>> = OnceLock::new();
    S.get_or_init(|| {
        let mut m = HashMap::new();
        for (i, f) in ISLEVLER.iter().enumerate() {
            m.entry(f.en.to_string()).or_insert(i);
            m.entry(buyuk(f.tr)).or_insert(i);
            m.entry(sade(f.tr)).or_insert(i);
        }
        m
    })
}

pub fn islev_bul(ad: &str) -> Option<usize> {
    let ad = ad.strip_prefix("_xlfn.").unwrap_or(ad);
    let s = ad_sozlugu();
    s.get(&ad.to_ascii_uppercase())
        .or_else(|| s.get(&buyuk(ad)))
        .or_else(|| s.get(&sade(ad)))
        .copied()
}

// ------------------------------------------------------------------ sözcükler

#[derive(Clone, Debug, PartialEq)]
enum Soz {
    Sayi(f64),
    Metin(String),
    /// Ad ya da başvuru (sayfa önekiyle: `Sayfa1!A1` → sayfa Some).
    Ad(Option<String>, String),
    Hata(Hata),
    Islec(Islec),
    Yuzde,
    AcP,
    KapaP,
    Ayirici,
    IkiNokta,
}

#[derive(Debug, Clone, PartialEq)]
pub struct CozHata(pub String);

impl std::fmt::Display for CozHata {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

fn ad_harfi(c: char) -> bool {
    c.is_alphanumeric() || c == '_' || c == '.' || c == '$' || c == '\\'
}

fn sozlere_bol(s: &str, yerel: bool) -> Result<Vec<Soz>, CozHata> {
    let k: Vec<char> = s.chars().collect();
    let mut i = 0;
    let mut v = Vec::new();
    while i < k.len() {
        let c = k[i];
        match c {
            ' ' | '\t' | '\n' | '\r' => i += 1,
            '"' => {
                let mut m = String::new();
                i += 1;
                loop {
                    match k.get(i) {
                        None => return Err(CozHata(tr("Kapanmamış tırnak").into())),
                        Some('"') if k.get(i + 1) == Some(&'"') => {
                            m.push('"');
                            i += 2;
                        }
                        Some('"') => {
                            i += 1;
                            break;
                        }
                        Some(&c) => {
                            m.push(c);
                            i += 1;
                        }
                    }
                }
                v.push(Soz::Metin(m));
            }
            '\'' => {
                // 'Sayfa adı'!A1
                let mut m = String::new();
                i += 1;
                loop {
                    match k.get(i) {
                        None => return Err(CozHata(tr("Kapanmamış sayfa adı").into())),
                        Some('\'') if k.get(i + 1) == Some(&'\'') => {
                            m.push('\'');
                            i += 2;
                        }
                        Some('\'') => {
                            i += 1;
                            break;
                        }
                        Some(&c) => {
                            m.push(c);
                            i += 1;
                        }
                    }
                }
                if k.get(i) != Some(&'!') {
                    return Err(CozHata(tr("Sayfa adından sonra ! bekleniyordu").into()));
                }
                i += 1;
                let bas = i;
                while i < k.len() && ad_harfi(k[i]) {
                    i += 1;
                }
                v.push(Soz::Ad(Some(m), k[bas..i].iter().collect()));
            }
            '#' => {
                let bas = i;
                i += 1;
                while i < k.len() && (k[i].is_alphanumeric() || matches!(k[i], '/' | '0' | '!' | '?')) {
                    let son = matches!(k[i], '!' | '?');
                    i += 1;
                    if son {
                        break;
                    }
                }
                let m: String = k[bas..i].iter().collect();
                v.push(Soz::Hata(Hata::coz(&m).ok_or_else(|| CozHata(trf("Bilinmeyen hata değeri {}", &[&m])))?));
            }
            '0'..='9' => {
                let bas = i;
                while i < k.len() && k[i].is_ascii_digit() {
                    i += 1;
                }
                // Ondalık: dosyada nokta; yerelde virgül (alışkanlıkla yazılan nokta da).
                let ondalik = |c: char| if yerel { c == ',' || c == '.' } else { c == '.' };
                if i < k.len() && ondalik(k[i]) && k.get(i + 1).is_some_and(|c| c.is_ascii_digit()) {
                    i += 1;
                    while i < k.len() && k[i].is_ascii_digit() {
                        i += 1;
                    }
                }
                if i < k.len() && (k[i] == 'E' || k[i] == 'e') {
                    let j = i + 1 + usize::from(matches!(k.get(i + 1), Some('+' | '-')));
                    if k.get(j).is_some_and(|c| c.is_ascii_digit()) {
                        i = j;
                        while i < k.len() && k[i].is_ascii_digit() {
                            i += 1;
                        }
                    }
                }
                // Sayıyla başlayan ad (ör. 1:1 satır aralığı ya da sayfa adı) değilse sayı.
                if i < k.len() && (k[i].is_alphabetic() || k[i] == '!') {
                    // Sayfa adı rakamla başlayabilir: 2024!A1
                    while i < k.len() && ad_harfi(k[i]) {
                        i += 1;
                    }
                    let ad: String = k[bas..i].iter().collect();
                    if k.get(i) == Some(&'!') {
                        i += 1;
                        let b2 = i;
                        while i < k.len() && ad_harfi(k[i]) {
                            i += 1;
                        }
                        v.push(Soz::Ad(Some(ad), k[b2..i].iter().collect()));
                    } else {
                        v.push(Soz::Ad(None, ad));
                    }
                    continue;
                }
                let m: String = k[bas..i].iter().map(|&c| if c == ',' { '.' } else { c }).collect();
                v.push(Soz::Sayi(m.parse().map_err(|_| CozHata(trf("Sayı okunamadı: {}", &[&m])))?));
            }
            '+' => {
                v.push(Soz::Islec(Islec::Topla));
                i += 1;
            }
            '-' => {
                v.push(Soz::Islec(Islec::Cikar));
                i += 1;
            }
            '*' => {
                v.push(Soz::Islec(Islec::Carp));
                i += 1;
            }
            '/' => {
                v.push(Soz::Islec(Islec::Bol));
                i += 1;
            }
            '^' => {
                v.push(Soz::Islec(Islec::Us));
                i += 1;
            }
            '&' => {
                v.push(Soz::Islec(Islec::Birlestir));
                i += 1;
            }
            '%' => {
                v.push(Soz::Yuzde);
                i += 1;
            }
            '=' => {
                v.push(Soz::Islec(Islec::Esit));
                i += 1;
            }
            '<' => {
                match k.get(i + 1) {
                    Some('>') => {
                        v.push(Soz::Islec(Islec::Farkli));
                        i += 2;
                    }
                    Some('=') => {
                        v.push(Soz::Islec(Islec::KucukEsit));
                        i += 2;
                    }
                    _ => {
                        v.push(Soz::Islec(Islec::Kucuk));
                        i += 1;
                    }
                }
            }
            '>' => {
                if k.get(i + 1) == Some(&'=') {
                    v.push(Soz::Islec(Islec::BuyukEsit));
                    i += 2;
                } else {
                    v.push(Soz::Islec(Islec::Buyuk));
                    i += 1;
                }
            }
            '(' => {
                v.push(Soz::AcP);
                i += 1;
            }
            ')' => {
                v.push(Soz::KapaP);
                i += 1;
            }
            ';' => {
                v.push(Soz::Ayirici);
                i += 1;
            }
            ',' => {
                // Yerelde de İngilizce alışkanlıkla yazılan virgül ayırıcıdır.
                v.push(Soz::Ayirici);
                i += 1;
            }
            ':' => {
                v.push(Soz::IkiNokta);
                i += 1;
            }
            c if ad_harfi(c) => {
                let bas = i;
                while i < k.len() && ad_harfi(k[i]) {
                    i += 1;
                }
                let ad: String = k[bas..i].iter().collect();
                if k.get(i) == Some(&'!') {
                    i += 1;
                    let b2 = i;
                    while i < k.len() && ad_harfi(k[i]) {
                        i += 1;
                    }
                    v.push(Soz::Ad(Some(ad), k[b2..i].iter().collect()));
                } else {
                    v.push(Soz::Ad(None, ad));
                }
            }
            c => return Err(CozHata(trf("Beklenmeyen karakter: {}", &[&c]))),
        }
    }
    Ok(v)
}

/// "$B$7" → başvuru.
fn basv_coz(sayfa: &Option<String>, s: &str) -> Option<Basv> {
    let b = s.as_bytes();
    let mut i = 0;
    let sutun_mutlak = b.first() == Some(&b'$');
    if sutun_mutlak {
        i += 1;
    }
    let hb = i;
    while i < b.len() && b[i].is_ascii_alphabetic() {
        i += 1;
    }
    let sutun = sutun_no(&s[hb..i])?;
    let satir_mutlak = b.get(i) == Some(&b'$');
    if satir_mutlak {
        i += 1;
    }
    let sb = i;
    if sb == b.len() || !b[sb..].iter().all(u8::is_ascii_digit) {
        return None;
    }
    let satir: u32 = s[sb..].parse().ok()?;
    if satir == 0 || satir > AZAMI_SATIR {
        return None;
    }
    Some(Basv { sayfa: sayfa.as_deref().map(Rc::from), satir: satir - 1, sutun, satir_mutlak, sutun_mutlak })
}

/// Bütün sütun ("$C") ya da bütün satır ("$7") ucu.
fn uc_coz(sayfa: &Option<String>, s: &str, tur: AralikTuru, son: bool) -> Option<Basv> {
    let mutlak = s.starts_with('$');
    let g = s.trim_start_matches('$');
    let sayfa = sayfa.as_deref().map(Rc::from);
    match tur {
        AralikTuru::Sutun => {
            let c = sutun_no(g)?;
            Some(Basv { sayfa, satir: if son { AZAMI_SATIR - 1 } else { 0 }, sutun: c, satir_mutlak: true, sutun_mutlak: mutlak })
        }
        AralikTuru::Satir => {
            let r: u32 = g.parse().ok()?;
            (1..=AZAMI_SATIR).contains(&r).then(|| Basv { sayfa, satir: r - 1, sutun: if son { AZAMI_SUTUN - 1 } else { 0 }, satir_mutlak: mutlak, sutun_mutlak: true })
        }
        AralikTuru::Hucre => None,
    }
}

struct Cozucu {
    s: Vec<Soz>,
    i: usize,
}

impl Cozucu {
    fn bak(&self) -> Option<&Soz> {
        self.s.get(self.i)
    }

    fn al(&mut self) -> Option<Soz> {
        let s = self.s.get(self.i).cloned();
        self.i += 1;
        s
    }

    fn ifade(&mut self, en_az: u8) -> Result<Ifade, CozHata> {
        let mut sol = self.tekli()?;
        while let Some(Soz::Islec(op)) = self.bak() {
            let op = *op;
            let o = op.oncelik();
            if o < en_az {
                break;
            }
            self.i += 1;
            // ^ soldan bağlanır (Excel), hepsi soldan.
            let sag = self.ifade(o + 1)?;
            sol = Ifade::Ikili(op, Box::new(sol), Box::new(sag));
        }
        Ok(sol)
    }

    fn tekli(&mut self) -> Result<Ifade, CozHata> {
        match self.bak() {
            Some(Soz::Islec(Islec::Cikar)) => {
                self.i += 1;
                Ok(Ifade::Eksi(Box::new(self.tekli()?)))
            }
            Some(Soz::Islec(Islec::Topla)) => {
                self.i += 1;
                Ok(Ifade::Arti(Box::new(self.tekli()?)))
            }
            _ => {
                let mut e = self.birincil()?;
                while self.bak() == Some(&Soz::Yuzde) {
                    self.i += 1;
                    e = Ifade::Yuzde(Box::new(e));
                }
                Ok(e)
            }
        }
    }

    fn birincil(&mut self) -> Result<Ifade, CozHata> {
        match self.al() {
            Some(Soz::Sayi(n)) => {
                // 2:5 satır aralığı
                if self.bak() == Some(&Soz::IkiNokta) && n.fract() == 0.0 {
                    if let Some(Soz::Sayi(m)) = self.s.get(self.i + 1).cloned() {
                        let a = uc_coz(&None, &format!("{n}"), AralikTuru::Satir, false);
                        let b = uc_coz(&None, &format!("{m}"), AralikTuru::Satir, true);
                        if let (Some(a), Some(b)) = (a, b) {
                            self.i += 2;
                            return Ok(Ifade::Aralik(a, b, AralikTuru::Satir));
                        }
                    }
                }
                Ok(Ifade::Sayi(n))
            }
            Some(Soz::Metin(m)) => Ok(Ifade::Metin(m.into())),
            Some(Soz::Hata(h)) => Ok(Ifade::Hata(h)),
            Some(Soz::AcP) => {
                let e = self.ifade(0)?;
                if self.al() != Some(Soz::KapaP) {
                    return Err(CozHata(tr("Kapanmamış parantez").into()));
                }
                Ok(Ifade::Parantez(Box::new(e)))
            }
            Some(Soz::Ad(sayfa, ad)) => {
                if self.bak() == Some(&Soz::AcP) && sayfa.is_none() {
                    self.i += 1;
                    let mut arglar = Vec::new();
                    if self.bak() == Some(&Soz::KapaP) {
                        self.i += 1;
                    } else {
                        loop {
                            // Boş bağımsız değişken: EĞER(A1;;1)
                            if matches!(self.bak(), Some(Soz::Ayirici | Soz::KapaP)) {
                                arglar.push(Ifade::Bos());
                            } else {
                                arglar.push(self.ifade(0)?);
                            }
                            match self.al() {
                                Some(Soz::Ayirici) => {}
                                Some(Soz::KapaP) => break,
                                _ => return Err(CozHata(trf("{} işlevinde kapanmamış parantez", &[&ad]))),
                            }
                        }
                    }
                    let sira = islev_bul(&ad);
                    // Bilinen işlev kanonik (İngilizce) adla tutulur.
                    let ad = match sira {
                        Some(i) => ISLEVLER[i].en.to_string(),
                        None => ad.strip_prefix("_xlfn.").unwrap_or(&ad).to_string(),
                    };
                    return Ok(Ifade::Islev(sira, ad.into(), arglar));
                }
                // Bütün sütun: A:C
                if self.bak() == Some(&Soz::IkiNokta) {
                    let ikinci = match self.s.get(self.i + 1) {
                        Some(Soz::Ad(None, b)) => Some(b.clone()),
                        Some(Soz::Sayi(n)) if n.fract() == 0.0 => Some(format!("{n}")),
                        _ => None,
                    };
                    if let Some(b) = ikinci {
                        if let Some(x) = basv_coz(&sayfa, &ad) {
                            if let Some(y) = basv_coz(&sayfa, &b) {
                                self.i += 2;
                                return Ok(Ifade::Aralik(x, y, AralikTuru::Hucre));
                            }
                        }
                        for tur in [AralikTuru::Sutun, AralikTuru::Satir] {
                            if let (Some(x), Some(y)) = (uc_coz(&sayfa, &ad, tur, false), uc_coz(&sayfa, &b, tur, true)) {
                                self.i += 2;
                                return Ok(Ifade::Aralik(x, y, tur));
                            }
                        }
                    }
                }
                if let Some(b) = basv_coz(&sayfa, &ad) {
                    return Ok(Ifade::Basv(b));
                }
                match buyuk(&ad).as_str() {
                    "DOĞRU" | "TRUE" | "DOGRU" => return Ok(Ifade::Mantik(true)),
                    "YANLIŞ" | "FALSE" | "YANLIS" => return Ok(Ifade::Mantik(false)),
                    _ => {}
                }
                Ok(Ifade::Ad(ad.into()))
            }
            Some(s) => Err(CozHata(trf("Beklenmeyen öğe: {}", &[&soz_metni(&s)]))),
            None => Err(CozHata(tr("Formül eksik").into())),
        }
    }
}

impl Ifade {
    /// Boş bağımsız değişken (EĞER(A1;;1)).
    #[allow(non_snake_case)]
    pub fn Bos() -> Ifade {
        Ifade::Metin(Rc::from("\u{0}"))
    }

    pub fn bos_mu(&self) -> bool {
        matches!(self, Ifade::Metin(m) if &**m == "\u{0}")
    }
}

fn soz_metni(s: &Soz) -> String {
    match s {
        Soz::KapaP => ")".into(),
        Soz::AcP => "(".into(),
        Soz::Ayirici => ";".into(),
        Soz::IkiNokta => ":".into(),
        Soz::Yuzde => "%".into(),
        Soz::Islec(o) => o.metin().into(),
        _ => format!("{s:?}"),
    }
}

/// Formülü çözümler (baştaki `=` olmadan).
pub fn coz(s: &str, yerel: bool) -> Result<Ifade, CozHata> {
    let s = s.strip_prefix('=').unwrap_or(s);
    let mut c = Cozucu { s: sozlere_bol(s, yerel)?, i: 0 };
    let e = c.ifade(0)?;
    if c.i < c.s.len() {
        return Err(CozHata(trf("Fazladan öğe: {}", &[&soz_metni(&c.s[c.i])])));
    }
    Ok(e)
}

// ------------------------------------------------------------------ yazma

fn sayfa_on(s: &Option<Rc<str>>) -> String {
    match s {
        None => String::new(),
        Some(a) if a.chars().all(|c| c.is_alphanumeric() || c == '_') && !a.chars().next().is_some_and(|c| c.is_ascii_digit()) => format!("{a}!"),
        Some(a) => format!("'{}'!", a.replace('\'', "''")),
    }
}

fn basv_yaz(b: &Basv) -> String {
    format!("{}{}{}{}", if b.sutun_mutlak { "$" } else { "" }, sutun_adi(b.sutun), if b.satir_mutlak { "$" } else { "" }, b.satir + 1)
}

pub fn sayi_yaz(n: f64, yerel: bool) -> String {
    let s = if n.fract() == 0.0 && n.abs() < 1e15 { format!("{}", n as i64) } else { format!("{n}") };
    if yerel {
        s.replace('.', ",")
    } else {
        s
    }
}

/// İfadeyi yazar: yerelde arayüz dilinin adları ve `;`, dosyada İngilizce, `,`.
pub fn yaz(e: &Ifade, yerel: bool) -> String {
    let mut s = String::new();
    yaz_ic(e, yerel, &mut s);
    s
}

fn yaz_ic(e: &Ifade, yerel: bool, s: &mut String) {
    match e {
        Ifade::Sayi(n) => s.push_str(&sayi_yaz(*n, yerel)),
        Ifade::Metin(m) if e.bos_mu() => {
            let _ = m;
        }
        Ifade::Metin(m) => {
            s.push('"');
            s.push_str(&m.replace('"', "\"\""));
            s.push('"');
        }
        Ifade::Mantik(b) => s.push_str(match (b, yerel) {
            (b, true) => mantik_yerel(*b),
            (true, false) => "TRUE",
            (false, false) => "FALSE",
        }),
        Ifade::Hata(h) => s.push_str(if yerel { h.yerel() } else { h.en() }),
        Ifade::Basv(b) => {
            s.push_str(&sayfa_on(&b.sayfa));
            s.push_str(&basv_yaz(b));
        }
        Ifade::Aralik(a, b, tur) => {
            s.push_str(&sayfa_on(&a.sayfa));
            match tur {
                AralikTuru::Hucre => {
                    s.push_str(&basv_yaz(a));
                    s.push(':');
                    s.push_str(&basv_yaz(b));
                }
                AralikTuru::Sutun => {
                    s.push_str(&format!("{}{}:{}{}", if a.sutun_mutlak { "$" } else { "" }, sutun_adi(a.sutun), if b.sutun_mutlak { "$" } else { "" }, sutun_adi(b.sutun)));
                }
                AralikTuru::Satir => {
                    s.push_str(&format!("{}{}:{}{}", if a.satir_mutlak { "$" } else { "" }, a.satir + 1, if b.satir_mutlak { "$" } else { "" }, b.satir + 1));
                }
            }
        }
        Ifade::Eksi(x) => {
            s.push('-');
            yaz_ic(x, yerel, s);
        }
        Ifade::Arti(x) => {
            s.push('+');
            yaz_ic(x, yerel, s);
        }
        Ifade::Yuzde(x) => {
            yaz_ic(x, yerel, s);
            s.push('%');
        }
        Ifade::Ikili(op, a, b) => {
            yaz_ic(a, yerel, s);
            s.push_str(op.metin());
            yaz_ic(b, yerel, s);
        }
        Ifade::Islev(sira, ad, arglar) => {
            match (sira, yerel) {
                (Some(i), true) => s.push_str(ISLEVLER[*i].yerel()),
                (Some(i), false) => {
                    if ISLEVLER[*i].xlfn {
                        s.push_str("_xlfn.");
                    }
                    s.push_str(ISLEVLER[*i].en);
                }
                (None, _) => s.push_str(ad),
            }
            s.push('(');
            for (k, a) in arglar.iter().enumerate() {
                if k > 0 {
                    s.push_str(if yerel { ";" } else { "," });
                }
                yaz_ic(a, yerel, s);
            }
            s.push(')');
        }
        Ifade::Ad(a) => s.push_str(a),
        Ifade::Parantez(x) => {
            s.push('(');
            yaz_ic(x, yerel, s);
            s.push(')');
        }
    }
}

// ------------------------------------------------------------------ ODF (ODS)

fn odf_sayfa(s: &Option<Rc<str>>) -> String {
    match s {
        None => String::new(),
        Some(a) if a.chars().all(|c| c.is_alphanumeric() || c == '_') => format!("${a}"),
        Some(a) => format!("$'{}'", a.replace('\'', "''")),
    }
}

fn odf_hucre(b: &Basv) -> String {
    format!(".{}", basv_yaz(b))
}

/// ODF başvurusu, köşeli parantez olmadan (`$Sayfa1.A1:.B2`).
pub fn odf_aralik(e: &Ifade) -> Option<String> {
    match e {
        Ifade::Basv(b) => Some(format!("{}{}", odf_sayfa(&b.sayfa), odf_hucre(b))),
        Ifade::Aralik(a, b, tur) => {
            let (mut a, mut b) = (a.clone(), b.clone());
            match tur {
                AralikTuru::Hucre => {}
                AralikTuru::Sutun => {
                    a.satir = 0;
                    b.satir = AZAMI_SATIR - 1;
                }
                AralikTuru::Satir => {
                    a.sutun = 0;
                    b.sutun = AZAMI_SUTUN - 1;
                }
            }
            Some(format!("{}{}:{}", odf_sayfa(&a.sayfa), odf_hucre(&a), odf_hucre(&b)))
        }
        Ifade::Parantez(x) => odf_aralik(x),
        _ => None,
    }
}

/// İfadeyi ODF (OpenFormula) söz dizimiyle yazar: `SUM([.A1:.B2];1)`.
pub fn yaz_odf(e: &Ifade) -> String {
    let mut s = String::new();
    odf_ic(e, &mut s);
    s
}

fn odf_ic(e: &Ifade, s: &mut String) {
    match e {
        Ifade::Basv(_) | Ifade::Aralik(..) => {
            s.push('[');
            s.push_str(&odf_aralik(e).unwrap_or_default());
            s.push(']');
        }
        Ifade::Mantik(b) => s.push_str(if *b { "TRUE()" } else { "FALSE()" }),
        Ifade::Eksi(x) => {
            s.push('-');
            odf_ic(x, s);
        }
        Ifade::Arti(x) => {
            s.push('+');
            odf_ic(x, s);
        }
        Ifade::Yuzde(x) => {
            odf_ic(x, s);
            s.push('%');
        }
        Ifade::Ikili(op, a, b) => {
            odf_ic(a, s);
            s.push_str(op.metin());
            odf_ic(b, s);
        }
        Ifade::Islev(sira, ad, arglar) => {
            match sira {
                Some(i) => s.push_str(ISLEVLER[*i].en),
                None => s.push_str(ad),
            }
            s.push('(');
            for (k, a) in arglar.iter().enumerate() {
                if k > 0 {
                    s.push(';');
                }
                odf_ic(a, s);
            }
            s.push(')');
        }
        Ifade::Parantez(x) => {
            s.push('(');
            odf_ic(x, s);
            s.push(')');
        }
        _ => yaz_ic(e, false, s),
    }
}

/// ODF formül metnini (`of:=SUM([.A1:.B2];1)`) dosya söz dizimine çevirir (`SUM(A1:B2,1)`).
pub fn odf_den(f: &str) -> String {
    let f = f.trim();
    // Ad alanı öneki (of:, oooc:, msoxl:) ve baştaki =.
    let f = match f.split_once(':') {
        Some((on, geri)) if !on.contains(['=', '[', '(', '"']) => geri,
        _ => f,
    };
    let f = f.strip_prefix('=').unwrap_or(f);
    let mut o = String::with_capacity(f.len());
    let mut k = f.chars().peekable();
    while let Some(c) = k.next() {
        match c {
            '"' => {
                o.push('"');
                while let Some(d) = k.next() {
                    o.push(d);
                    if d == '"' {
                        if k.peek() == Some(&'"') {
                            o.push(k.next().unwrap_or('"'));
                        } else {
                            break;
                        }
                    }
                }
            }
            '[' => {
                let mut ic = String::new();
                let mut tirnak = false;
                for d in k.by_ref() {
                    if d == '\'' {
                        tirnak = !tirnak;
                    }
                    if d == ']' && !tirnak {
                        break;
                    }
                    ic.push(d);
                }
                o.push_str(&odf_basvuru(&ic));
            }
            ';' => o.push(','),
            _ => o.push(c),
        }
    }
    // Yeni Excel işlevlerinin ODF adları; TRUE()/FALSE() mantık değeri.
    tirnak_disi(&o, |p| p.replace("COM.MICROSOFT.", "").replace("ORG.OPENOFFICE.", "").replace("TRUE()", "TRUE").replace("FALSE()", "FALSE"))
}

/// Metnin çift tırnak dışındaki parçalarına `f` uygular.
fn tirnak_disi(m: &str, f: impl Fn(&str) -> String) -> String {
    let mut o = String::with_capacity(m.len());
    for (i, p) in m.split('"').enumerate() {
        if i > 0 {
            o.push('"');
        }
        if i % 2 == 0 {
            o.push_str(&f(p));
        } else {
            o.push_str(p);
        }
    }
    o
}

/// `$Sayfa1.$A$1:.B2` → `Sayfa1!$A$1:B2`.
pub fn odf_basvuru(ic: &str) -> String {
    // ':' tırnak dışında böler.
    let mut parcalar = vec![String::new()];
    let mut tirnak = false;
    for c in ic.chars() {
        if c == '\'' {
            tirnak = !tirnak;
        }
        if c == ':' && !tirnak {
            parcalar.push(String::new());
        } else if let Some(p) = parcalar.last_mut() {
            p.push(c);
        }
    }
    let mut sayfa: Option<String> = None;
    let mut hucreler = Vec::new();
    for p in &parcalar {
        // Sayfa ile hücre arasındaki son '.' (tırnak dışında).
        let mut nokta = None;
        let mut tirnak = false;
        for (i, c) in p.char_indices() {
            if c == '\'' {
                tirnak = !tirnak;
            }
            if c == '.' && !tirnak {
                nokta = Some(i);
            }
        }
        let (s, h) = match nokta {
            Some(i) => (&p[..i], &p[i + 1..]),
            None => ("", p.as_str()),
        };
        let s = s.trim_start_matches('$');
        if !s.is_empty() && sayfa.is_none() {
            sayfa = Some(s.to_string());
        }
        if h.contains("#REF") || s.contains("#REF") {
            return "#REF!".into();
        }
        hucreler.push(h.to_string());
    }
    let on = match sayfa {
        None => String::new(),
        Some(s) if s.starts_with('\'') => format!("{s}!"),
        Some(s) if s.chars().all(|c| c.is_alphanumeric() || c == '_') && !s.chars().next().is_some_and(|c| c.is_ascii_digit()) => format!("{s}!"),
        Some(s) => format!("'{}'!", s.replace('\'', "''")),
    };
    format!("{on}{}", hucreler.join(":"))
}

// ------------------------------------------------------------------ kaydırma

/// Kopyalarken/doldururken: `$` olmayan başvurular (dr, dc) kadar kayar.
/// Sayfanın dışına taşan başvuru #BAŞV! olur.
pub fn kaydir(e: &Ifade, dr: i64, dc: i64) -> Ifade {
    donustur(e, &mut |b: &Basv, tur: AralikTuru| {
        let mut b = b.clone();
        if !b.satir_mutlak && tur != AralikTuru::Sutun {
            let r = b.satir as i64 + dr;
            if !(0..AZAMI_SATIR as i64).contains(&r) {
                return None;
            }
            b.satir = r as u32;
        }
        if !b.sutun_mutlak && tur != AralikTuru::Satir {
            let c = b.sutun as i64 + dc;
            if !(0..AZAMI_SUTUN as i64).contains(&c) {
                return None;
            }
            b.sutun = c as u32;
        }
        Some(b)
    })
}

/// Satır/sütun ekleyip silerken başvuruları (mutlak olsun olmasın) günceller.
/// `sayfa`: değişen sayfanın adı; `bu_sayfa`: formül o sayfada mı.
/// `satir`: true satır, false sütun; `konum`dan itibaren `adet` (eksi: silme).
pub fn yapi_kaydir(e: &Ifade, bu_sayfa: bool, sayfa: &str, satir: bool, konum: u32, adet: i64) -> Ifade {
    let sayfa_b = buyuk(sayfa);
    donustur_aralik(e, &mut |a: &Basv, b: Option<&Basv>, tur: AralikTuru| {
        let ilgili = match &a.sayfa {
            Some(s) => buyuk(s) == sayfa_b,
            None => bu_sayfa,
        };
        if !ilgili {
            return Some((a.clone(), b.cloned()));
        }
        let eksen = |x: &Basv| if satir { x.satir } else { x.sutun };
        let koy = |x: &mut Basv, v: u32| if satir { x.satir = v } else { x.sutun = v };
        // Bütün satır/sütun aralığının diğer ekseni etkilenmez.
        if (satir && tur == AralikTuru::Sutun) || (!satir && tur == AralikTuru::Satir) {
            return Some((a.clone(), b.cloned()));
        }
        let azami = if satir { AZAMI_SATIR } else { AZAMI_SUTUN } as i64;
        let tasi = |v: u32| -> i64 { if v >= konum { v as i64 + adet } else { v as i64 } };
        match b {
            None => {
                let v = eksen(a);
                if adet < 0 && v >= konum && (v as i64) < konum as i64 - adet {
                    return None; // silinen hücreye başvuru
                }
                let y = tasi(v);
                if !(0..azami).contains(&y) {
                    return None;
                }
                let mut a = a.clone();
                koy(&mut a, y as u32);
                Some((a, None))
            }
            Some(b) => {
                let (u1, u2) = (eksen(a), eksen(b));
                let (mut y1, mut y2);
                if adet < 0 {
                    let sb = konum as i64;
                    let ss = konum as i64 - adet; // silinen [sb, ss)
                    let kis = |v: i64| if v >= ss { v + adet } else if v >= sb { sb } else { v };
                    y1 = kis(u1 as i64);
                    y2 = if (u2 as i64) >= ss { u2 as i64 + adet } else if (u2 as i64) >= sb { sb - 1 } else { u2 as i64 };
                    if y2 < y1 {
                        return None; // aralığın tamamı silindi
                    }
                } else {
                    y1 = tasi(u1);
                    // Aralığın içine eklenen satır aralığı büyütür.
                    y2 = if u2 >= konum { u2 as i64 + adet } else { u2 as i64 };
                }
                y1 = y1.clamp(0, azami - 1);
                y2 = y2.clamp(0, azami - 1);
                let (mut a, mut b) = (a.clone(), b.clone());
                koy(&mut a, y1 as u32);
                koy(&mut b, y2 as u32);
                Some((a, Some(b)))
            }
        }
    })
}

fn donustur(e: &Ifade, f: &mut dyn FnMut(&Basv, AralikTuru) -> Option<Basv>) -> Ifade {
    donustur_aralik(e, &mut |a, b, tur| {
        let x = f(a, tur)?;
        match b {
            Some(b) => Some((x, Some(f(b, tur)?))),
            None => Some((x, None)),
        }
    })
}

fn donustur_aralik(e: &Ifade, f: &mut dyn FnMut(&Basv, Option<&Basv>, AralikTuru) -> Option<(Basv, Option<Basv>)>) -> Ifade {
    match e {
        Ifade::Basv(b) => match f(b, None, AralikTuru::Hucre) {
            Some((b, _)) => Ifade::Basv(b),
            None => Ifade::Hata(Hata::Basv),
        },
        Ifade::Aralik(a, b, tur) => match f(a, Some(b), *tur) {
            Some((a, Some(b))) => Ifade::Aralik(a, b, *tur),
            _ => Ifade::Hata(Hata::Basv),
        },
        Ifade::Eksi(x) => Ifade::Eksi(Box::new(donustur_aralik(x, f))),
        Ifade::Arti(x) => Ifade::Arti(Box::new(donustur_aralik(x, f))),
        Ifade::Yuzde(x) => Ifade::Yuzde(Box::new(donustur_aralik(x, f))),
        Ifade::Parantez(x) => Ifade::Parantez(Box::new(donustur_aralik(x, f))),
        Ifade::Ikili(op, a, b) => Ifade::Ikili(*op, Box::new(donustur_aralik(a, f)), Box::new(donustur_aralik(b, f))),
        Ifade::Islev(s, ad, arglar) => Ifade::Islev(*s, ad.clone(), arglar.iter().map(|a| donustur_aralik(a, f)).collect()),
        x => x.clone(),
    }
}

/// Sayfa silinince ona giden başvurular #BAŞV! olur.
pub fn sayfa_silindi(e: &Ifade, ad: &str) -> Ifade {
    let ad = buyuk(ad);
    donustur(e, &mut |b, _| if b.sayfa.as_deref().is_some_and(|s| buyuk(s) == ad) { None } else { Some(b.clone()) })
}

/// İfadedeki en dıştaki işlev (biçim tahmini için: =BUGÜN() → tarih).
pub fn dis_islev(e: &Ifade) -> Option<&'static str> {
    match e {
        Ifade::Islev(Some(i), _, _) => Some(ISLEVLER[*i].en),
        Ifade::Parantez(x) => dis_islev(x),
        _ => None,
    }
}

/// Sayfa yeniden adlandırılınca başvurulardaki adı değiştirir.
pub fn sayfa_adi_degistir(e: &Ifade, eski: &str, yeni: &str) -> Ifade {
    let eski_b = buyuk(eski);
    let yeni: Rc<str> = Rc::from(yeni);
    donustur(e, &mut |b, _| {
        let mut b = b.clone();
        if b.sayfa.as_deref().is_some_and(|s| buyuk(s) == eski_b) {
            b.sayfa = Some(yeni.clone());
        }
        Some(b)
    })
}

#[cfg(test)]
mod testler {
    use super::*;

    fn gidis(s: &str, yerel: bool) -> String {
        yaz(&coz(s, yerel).unwrap_or_else(|e| panic!("{s}: {e}")), yerel)
    }

    #[test]
    fn yerel_ve_dosya() {
        let e = coz("=EĞER(A1>0,5;\"evet\";TOPLA($B$2:C7))", true).unwrap();
        assert_eq!(yaz(&e, false), "IF(A1>0.5,\"evet\",SUM($B$2:C7))");
        assert_eq!(yaz(&e, true), "EĞER(A1>0,5;\"evet\";TOPLA($B$2:C7))");
        let d = coz("IF(A1>0.5,\"evet\",SUM($B$2:C7))", false).unwrap();
        assert_eq!(d, e);
        // Küçük harf, Türkçe harfsiz ve İngilizce adlar.
        assert_eq!(gidis("=eger(a1;1;2)", true), "EĞER(A1;1;2)");
        assert_eq!(gidis("=sum(A1:A3)", true), "TOPLA(A1:A3)");
        assert_eq!(gidis("=min(1;2)", true), "MİN(1;2)");
    }

    #[test]
    fn ozel_yazimlar() {
        assert_eq!(gidis("=TOPLA(A:A)+'Not Defteri'!B2+Sayfa2!C3:D4", true), "TOPLA(A:A)+'Not Defteri'!B2+Sayfa2!C3:D4");
        assert_eq!(gidis("=TOPLA(2:3)", true), "TOPLA(2:3)");
        assert_eq!(gidis("=-2^2+10%", true), "-2^2+10%");
        assert_eq!(gidis("=EĞER(A1;;1)", true), "EĞER(A1;;1)");
        assert_eq!(gidis("_xlfn.IFS(A1>1,1,TRUE,2)", false), "_xlfn.IFS(A1>1,1,TRUE,2)");
        assert_eq!(gidis("=1,5E+3", true), "1500");
        assert!(coz("=TOPLA(A1", true).is_err());
        assert!(matches!(coz("=FOO(1)", true), Ok(Ifade::Islev(None, _, _))));
    }

    #[test]
    fn oncelik() {
        // 1+2*3 = 1+(2*3)
        let e = coz("1+2*3", false).unwrap();
        assert!(matches!(e, Ifade::Ikili(Islec::Topla, _, _)));
        let e = coz("1&2=\"12\"", false).unwrap();
        assert!(matches!(e, Ifade::Ikili(Islec::Esit, _, _)));
    }

    #[test]
    fn kaydirma() {
        let e = coz("=A1+$B$1+C$2+TOPLA($A2:B3)", true).unwrap();
        assert_eq!(yaz(&kaydir(&e, 2, 1), true), "B3+$B$1+D$2+TOPLA($A4:C5)");
        assert_eq!(yaz(&kaydir(&e, -1, 0), true), "#BAŞV!+$B$1+C$2+TOPLA($A1:B2)");
        // Satır ekleme: 2. satırdan (sıra 1) önce 3 satır.
        let e = coz("=A1+A2+TOPLA(A1:A5)", true).unwrap();
        assert_eq!(yaz(&yapi_kaydir(&e, true, "S", true, 1, 3), true), "A1+A5+TOPLA(A1:A8)");
        // 2–3. satırları sil.
        assert_eq!(yaz(&yapi_kaydir(&e, true, "S", true, 1, -2), true), "A1+#BAŞV!+TOPLA(A1:A3)");
    }
}
