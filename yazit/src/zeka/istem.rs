//! Yapay zekâ işlerinin istemleri ve yanıtlarının ayrıştırılması.

use bacak_sdk::dil::{tr, trf};
use super::saglayici::{Istek, Rol};
use serde_json::Value;

const ORTAK: &str = "Sen Yazıt adlı ofis uygulamasında çalışan bir yazı yardımcısısın. Türkiye'deki öğretmenlere ve \
öğrencilere yardım ediyorsun. Türkçe yaz; Türkçe yazım ve noktalama kurallarına (TDK) uy. \
Markdown kullanma: yıldız, diyez, ters tırnak ya da tablo işareti yazma. Yalnız istenen metni ver; \
\"İşte metin:\" gibi giriş ya da sonda açıklama ekleme.";

/// `ORTAK`; arayüz Türkçe değilse yanıt da o dilde istenir. Kullanıcının kendi
/// metni üzerinde çalışan işler metnin dilini korur.
fn ortak(metnin_dili: bool) -> String {
    let dil = bacak_sdk::dil::etkin_ad();
    match (bacak_sdk::dil::etkin(), metnin_dili) {
        ("tr", _) => ORTAK.into(),
        (_, true) => "You are a writing assistant inside the Yazıt office application, helping teachers and students. \
            Answer in the language of the given text, following its spelling and punctuation rules. Do not use Markdown. \
            Give only the requested text, without an introduction or a closing remark. The instructions are in Turkish."
            .into(),
        _ => format!(
            "You are a writing assistant inside the Yazıt office application, helping teachers and students. \
             Always answer in {dil}, following its spelling and punctuation rules. Do not use Markdown. \
             Give only the requested text, without an introduction or a closing remark. The instructions are in Turkish."
        ),
    }
}

/// Metin bölümündeki seçim üzerinde yapılan işler.
#[derive(Clone, Debug, PartialEq)]
pub enum MetinIsi {
    Ozetle,
    Duzelt,
    Sadelestir,
    Uzat,
    Resmi,
    Cevir(String),
    Devam,
    Istek(String),
}

impl MetinIsi {
    pub fn baslik(&self) -> String {
        match self {
            MetinIsi::Ozetle => tr("Özet").into(),
            MetinIsi::Duzelt => tr("Yazım ve dil düzeltmesi").into(),
            MetinIsi::Sadelestir => tr("Sadeleştirilmiş metin").into(),
            MetinIsi::Uzat => tr("Genişletilmiş metin").into(),
            MetinIsi::Resmi => tr("Resmî dil").into(),
            MetinIsi::Cevir(d) => trf("Çeviri ({})", &[&d]),
            MetinIsi::Devam => tr("Devamı").into(),
            MetinIsi::Istek(_) => tr("Yanıt").into(),
        }
    }

    fn talimat(&self) -> String {
        match self {
            MetinIsi::Ozetle => "Aşağıdaki metni özetle. Ana fikirleri koru, metnin üçte birinden kısa olsun. \
                                 Uzun metinlerde her ana fikir ayrı satırda olsun."
                .into(),
            MetinIsi::Duzelt => "Aşağıdaki metindeki yazım, noktalama ve dil bilgisi hatalarını düzelt. Anlamı, üslubu ve \
                                 paragraf düzenini değiştirme; yalnız düzeltilmiş metni ver. Hata yoksa metni aynen ver."
                .into(),
            MetinIsi::Sadelestir => "Aşağıdaki metni ortaokul öğrencisinin anlayacağı biçimde sadeleştir: kısa cümleler, \
                                     günlük sözcükler. Bilgiyi eksiltme."
                .into(),
            MetinIsi::Uzat => "Aşağıdaki metni aynı üslupla, konuyu açarak ve örnek vererek yaklaşık iki katına genişlet. \
                               Uydurma tarih, sayı ya da kaynak ekleme."
                .into(),
            MetinIsi::Resmi => "Aşağıdaki metni resmî yazışma diline (dilekçe, resmî yazı üslubu) çevir. Anlamı koru.".into(),
            MetinIsi::Cevir(d) => format!("Aşağıdaki metni {d} diline çevir. Paragraf düzenini koru; yalnız çeviriyi ver."),
            MetinIsi::Devam => "Aşağıdaki metnin devamını aynı üslupla yaz: bir ya da iki paragraf. Metni tekrarlama, \
                                yalnız devamını ver."
                .into(),
            MetinIsi::Istek(i) => format!("Kullanıcının isteği: {i}\nİsteği aşağıdaki metne uygula; yalnız sonucu ver."),
        }
    }
}

pub fn metin_istegi(is: &MetinIsi, metin: &str) -> Istek {
    Istek {
        sistem: ortak(true),
        mesajlar: vec![(Rol::Kullanici, format!("{}\n\n---\n{}\n---", is.talimat(), metin))],
        json: false,
        en_cok: 4096,
    }
}

/// Yerel modellerin bağlamı sınırlı: uzun belgeden baş ve son kısım.
pub fn kisalt(metin: &str, en_cok: usize) -> String {
    if metin.chars().count() <= en_cok {
        return metin.to_string();
    }
    let bas: String = metin.chars().take(en_cok * 3 / 4).collect();
    let son: String = metin.chars().rev().take(en_cok / 4).collect::<Vec<_>>().into_iter().rev().collect();
    format!("{bas}\n[… belgenin ortası kısaltıldı …]\n{son}")
}

/// "Belge hakkında sor" sohbetinin sistem istemi.
pub fn sor_sistemi(bolum: &str, baglam: &str) -> String {
    let ortak = ortak(false);
    format!(
        "{ortak}\nKullanıcı şu an açık olan {bolum} hakkında soru soruyor ya da onunla ilgili bir şey istiyor \
         (soru hazırlama, özet, açıklama, sınav sorusu…). Yanıtını yalnız bu içeriğe dayandır; içerikte olmayan \
         bir bilgiyi uydurma, gerekirse içerikte bulunmadığını söyle. Kısa ve düz metin yaz; liste gerekiyorsa \
         satır başına \"- \" ya da \"1. \" koy.\n\n=== AÇIK İÇERİK ===\n{baglam}\n=== İÇERİK SONU ==="
    )
}

pub fn sor_istegi(sistem: &str, gecmis: &[(bool, String)]) -> Istek {
    Istek {
        sistem: sistem.into(),
        mesajlar: gecmis.iter().map(|(ben, m)| (if *ben { Rol::Kullanici } else { Rol::Asistan }, m.clone())).collect(),
        json: false,
        en_cok: 3000,
    }
}

/// Sunumda etkin slayt için konuşmacı notu.
pub fn not_istegi(slayt: &str) -> Istek {
    Istek {
        sistem: ortak(true),
        mesajlar: vec![(
            Rol::Kullanici,
            format!("Aşağıdaki slaytı sunan öğretmenin söyleyeceği konuşmacı notunu yaz: 3-5 kısa cümle, konuşma dilinde, \
                     slayttaki maddeleri açıklayan ve bir örnek veren bir metin. Yalnız notu ver.\n\n---\n{slayt}\n---"),
        )],
        json: false,
        en_cok: 800,
    }
}

// ------------------------------------------------------------------ formül

const TURKCE_ISLEVLER: &str = "Excel'in Türkçe işlev adlarını kullan (TOPLA, ORTALAMA, EĞER, EĞERSAY, ETOPLA, \
        DÜŞEYARA, ÇAPRAZARA, YUVARLA, MAK, MİN, BİRLEŞTİR, BUGÜN, VE, YADA, ÇOKEĞERSAY…)";
const INGILIZCE_ISLEVLER: &str = "Excel'in İngilizce işlev adlarını kullan (SUM, AVERAGE, IF, COUNTIF, SUMIF, \
        VLOOKUP, XLOOKUP, ROUND, MAX, MIN, CONCATENATE, TODAY, AND, OR, COUNTIFS…)";

pub fn formul_istegi(aciklama: &str, baglam: &str) -> Istek {
    let sistem = "Sen bir hesap tablosu uzmanısın. Kullanıcının Türkçe anlattığı hesap için TEK bir formül yaz. \
        Kurallar: formül = ile başlar; Excel'in Türkçe işlev adlarını kullan (TOPLA, ORTALAMA, EĞER, EĞERSAY, ETOPLA, \
        DÜŞEYARA, ÇAPRAZARA, YUVARLA, MAK, MİN, BİRLEŞTİR, BUGÜN, VE, YADA, ÇOKEĞERSAY…); bağımsız değişkenleri \
        noktalı virgülle (;) ayır; ondalık ayırıcı virgüldür; metinleri çift tırnak içine al. Tablodaki gerçek \
        hücre adreslerini kullan; başlık satırını hesaba katma. Yanıtın ilk satırı yalnız formül olsun; ikinci \
        satırda formülün ne yaptığını tek kısa cümleyle Türkçe açıkla. Başka bir şey yazma.";
    debug_assert!(sistem.contains(TURKCE_ISLEVLER));
    let sistem = match bacak_sdk::dil::etkin() {
        "tr" => sistem.to_string(),
        _ => {
            // Arayüz Türkçe değilken işlev adları İngilizce gösterilir (formul::turkce_adlar).
            let sistem = sistem.replace("Kullanıcının Türkçe anlattığı", "Kullanıcının anlattığı").replace(TURKCE_ISLEVLER, INGILIZCE_ISLEVLER);
            format!("{sistem} Açıklamayı Türkçe değil, şu dilde yaz: {}.", bacak_sdk::dil::etkin_ad())
        }
    };
    Istek {
        sistem,
        mesajlar: vec![(Rol::Kullanici, format!("Tablo:\n{baglam}\n\nİstenen: {aciklama}"))],
        json: false,
        en_cok: 600,
    }
}

/// Yanıttan formülü ve açıklamasını ayıklar.
pub fn formul_ayikla(yanit: &str) -> Option<(String, String)> {
    let temiz = yanit.replace("```excel", "").replace("```", "");
    let satirlar: Vec<&str> = temiz.lines().map(|s| s.trim().trim_matches('`').trim()).filter(|s| !s.is_empty()).collect();
    // "=…", "Formül: =…", "formül = MIN(…)", ya da yalnız "MIN(…)".
    let formulden = |s: &str| -> Option<String> {
        let s = s.trim_start_matches(['*', '-', ' ']).trim();
        if let Some(f) = s.strip_prefix('=') {
            return Some(format!("={}", f.trim()));
        }
        // Önek karakterle karşılaştırılır: to_lowercase "İ"de bayt uzunluğunu değiştirir.
        for on in ["formül", "formul", "formula"] {
            let n = on.chars().count();
            let bas: String = s.chars().take(n).collect();
            if bas.to_lowercase() == on {
                let f = s[bas.len()..].trim_start_matches([':', ' ']).trim_start_matches('=').trim();
                return (!f.is_empty()).then(|| format!("={f}"));
            }
        }
        // Sözcüksüz işlev çağrısı: AD(…) ile başlayıp ) ile biten satır.
        let ad: String = s.chars().take_while(|c| c.is_alphabetic() || *c == '.').collect();
        (!ad.is_empty() && ad.chars().all(|c| !c.is_lowercase()) && s[ad.len()..].starts_with('(') && s.ends_with(')')).then(|| format!("={s}"))
    };
    let (i, f) = satirlar.iter().enumerate().find_map(|(i, s)| formulden(s).map(|f| (i, f)))?;
    let aciklama = satirlar
        .iter()
        .enumerate()
        .filter(|(k, _)| *k != i)
        .map(|(_, s)| s.trim_start_matches("Açıklama:").trim())
        .find(|s| !s.is_empty() && !s.starts_with('='))
        .unwrap_or("")
        .to_string();
    (f.len() > 1).then_some((f, aciklama))
}

// ------------------------------------------------------------------ sunu

#[derive(Clone, Debug, PartialEq, Default)]
pub struct SunuSlayti {
    pub baslik: String,
    pub maddeler: Vec<String>,
    pub notlar: String,
}

#[derive(Clone, Debug, PartialEq, Default)]
pub struct SunuTaslagi {
    pub baslik: String,
    pub alt_baslik: String,
    pub slaytlar: Vec<SunuSlayti>,
}

pub fn sunu_istegi(konu: &str, kaynak: Option<&str>, slayt: usize) -> Istek {
    let ortak = ortak(kaynak.is_some());
    let sistem = format!(
        "{ortak}\nSen ders sunusu hazırlayan bir öğretmen yardımcısısın. Yanıtını YALNIZ şu biçimde geçerli bir JSON \
         nesnesi olarak ver, başka hiçbir şey yazma:\n\
         {{\"baslik\": \"Sunu başlığı\", \"alt_baslik\": \"Kısa alt başlık\", \"slaytlar\": [{{\"baslik\": \"Slayt başlığı\", \
         \"maddeler\": [\"kısa madde\", \"kısa madde\"], \"notlar\": \"Öğretmenin söyleyeceği 1-3 cümle\"}}]}}\n\
         Kurallar: başlık slaytı dışında yaklaşık {slayt} slayt; her slaytta 3-5 madde; maddeler kısa olsun (en çok 12 sözcük), \
         nokta ile bitmesin; konuyu mantıklı bir sırayla anlat; son slayt özet ya da değerlendirme soruları olsun. \
         Bilgiler doğru olsun, emin olmadığın sayı ve tarihleri yazma."
    );
    let istek = match kaynak {
        Some(k) => format!("Aşağıdaki metinden bir sunu hazırla.{}\n\n---\n{k}\n---", if konu.is_empty() { String::new() } else { format!(" Odak: {konu}") }),
        None => format!("Konu: {konu}"),
    };
    Istek { sistem, mesajlar: vec![(Rol::Kullanici, istek)], json: true, en_cok: 6000 }
}

fn json_bul(m: &str) -> Option<&str> {
    let bas = m.find('{')?;
    let son = m.rfind('}')?;
    (son > bas).then(|| &m[bas..=son])
}

fn metin_al(v: &Value, anahtarlar: &[&str]) -> String {
    anahtarlar.iter().find_map(|a| v.get(*a).and_then(Value::as_str)).unwrap_or("").trim().to_string()
}

pub fn sunu_ayikla(yanit: &str) -> Result<SunuTaslagi, String> {
    let j = json_bul(yanit).ok_or(tr("Yanıtta sunu bulunamadı; yeniden deneyin."))?;
    let v: Value = serde_json::from_str(j).map_err(|_| tr("Yanıt geçerli bir sunu değil; yeniden deneyin.").to_string())?;
    let slaytlar: Vec<SunuSlayti> = v
        .get("slaytlar")
        .or_else(|| v.get("slides"))
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .take(20)
                .map(|s| SunuSlayti {
                    baslik: metin_al(s, &["baslik", "başlık", "title"]),
                    maddeler: s
                        .get("maddeler")
                        .or_else(|| s.get("bullets"))
                        .and_then(Value::as_array)
                        .map(|m| m.iter().filter_map(Value::as_str).map(|x| x.trim().trim_start_matches(['-', '•', '*']).trim().to_string()).filter(|x| !x.is_empty()).take(8).collect())
                        .unwrap_or_default(),
                    notlar: metin_al(s, &["notlar", "notes"]),
                })
                .filter(|s| !s.baslik.is_empty() || !s.maddeler.is_empty())
                .collect()
        })
        .unwrap_or_default();
    if slaytlar.is_empty() {
        return Err(tr("Yanıtta slayt yok; yeniden deneyin.").into());
    }
    Ok(SunuTaslagi { baslik: metin_al(&v, &["baslik", "başlık", "title"]), alt_baslik: metin_al(&v, &["alt_baslik", "altbaslik", "subtitle"]), slaytlar })
}

/// Akış sırasında kaç slayt geldiği (ilerleme göstergesi için).
pub fn akistaki_slayt(m: &str) -> usize {
    m.matches("\"maddeler\"").count()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formul_ayiklanir_bicimler() {
        assert_eq!(formul_ayikla("formül = MIN(B2:B9;C2:C9)\n\nEn düşük.").unwrap().0, "=MIN(B2:B9;C2:C9)");
        assert_eq!(formul_ayikla("Formül: =TOPLA(A1:A3)").unwrap().0, "=TOPLA(A1:A3)");
        assert_eq!(formul_ayikla("EĞER(A1>5;1;0)").unwrap().0, "=EĞER(A1>5;1;0)");
        assert_eq!(formul_ayikla("FORMÜL: =MİN(B2:D9)").unwrap().0, "=MİN(B2:D9)");
        assert_eq!(formul_ayikla("formül = MİN(B2:B9)").unwrap().0, "=MİN(B2:B9)");
        assert!(formul_ayikla("Bunu yapamam.").is_none());
    }

    #[test]
    fn formul_ayiklanir() {
        let (f, a) = formul_ayikla("=EĞER(E2>=50;\"Geçti\";\"Kaldı\")\nOrtalama 50 ve üstüyse Geçti yazar.").unwrap();
        assert_eq!(f, "=EĞER(E2>=50;\"Geçti\";\"Kaldı\")");
        assert!(a.starts_with("Ortalama"));
        let (f, _) = formul_ayikla("```excel\n=ORTALAMA(B2:B9)\n```").unwrap();
        assert_eq!(f, "=ORTALAMA(B2:B9)");
        let (f, _) = formul_ayikla("Formül: =TOPLA(A1:A3)").unwrap();
        assert_eq!(f, "=TOPLA(A1:A3)");
        assert!(formul_ayikla("Bilmiyorum").is_none());
    }

    #[test]
    fn sunu_ayiklanir() {
        let y = "İşte: {\"baslik\":\"Su Döngüsü\",\"alt_baslik\":\"5. sınıf\",\"slaytlar\":[{\"baslik\":\"Buharlaşma\",\"maddeler\":[\"- Güneş suyu ısıtır\",\"Su buhara döner\"],\"notlar\":\"Örnek ver.\"},{\"baslik\":\"\",\"maddeler\":[]}]} bitti";
        let t = sunu_ayikla(y).unwrap();
        assert_eq!(t.baslik, "Su Döngüsü");
        assert_eq!(t.slaytlar.len(), 1);
        assert_eq!(t.slaytlar[0].maddeler, vec!["Güneş suyu ısıtır", "Su buhara döner"]);
        assert!(sunu_ayikla("yok").is_err());
        assert_eq!(akistaki_slayt(y), 2);
    }

    #[test]
    fn uzun_metin_kisaltilir() {
        let m = "a".repeat(1000);
        let k = kisalt(&m, 100);
        assert!(k.contains("kısaltıldı") && k.chars().count() < 160);
        assert_eq!(kisalt("kısa", 100), "kısa");
    }
}
