//! kargu-panel — Kargu koruma kalkanının grafik arayüzü.
//!
//! İki arka plan iş parçacığı kargud soketiyle konuşur:
//! * akış: son olayları yükler, sonra `abone` ile canlı olayları alır
//!   (koparsa yeniden bağlanır);
//! * yoklama: 3 sn'de bir durum + açık sayfanın verisi (portlar, cihazlar…).
//!
//! Arayüz durumu yalnız Slint olay döngüsünde yaşar (`thread_local`);
//! iş parçacıkları `upgrade_in_event_loop` ile oraya atlar. Eylemler
//! ayrı iş parçacığında gönderilir; tehlikeli olanlar onay ister.

mod diller;

use bacak_sdk::dil::{cozumle, tr, trf};
use kargu::ayar::{Ayar, VARSAYILAN_YOL};
use kargu::ipc;
use serde_json::{json, Value};
use slint::{ComponentHandle, ModelRc, SharedString, VecModel};
use std::cell::RefCell;
use std::io::{BufRead, BufReader, Write};
use std::sync::atomic::{AtomicI32, Ordering};
use std::sync::mpsc::{self, Sender};
use std::sync::Arc;
use std::time::Duration;

slint::include_modules!();

const EN_COK_OLAY: usize = 500;

#[derive(Default)]
struct Durum {
    /// Yayınlanmış kayıtlar (eskiden yeniye), olay kimliğiyle tekil.
    kayitlar: Vec<Value>,
    secili: Option<u64>,
    /// Kullanıcının Olaylar sayfasında gördüğü en büyük kimlik (rozet için).
    gorulen: u64,
    bekleyen: Option<Value>,
    portlar: Vec<Value>,
    bildirim_zamanlayici: Option<slint::Timer>,
}

thread_local! {
    static D: RefCell<Durum> = RefCell::new(Durum::default());
}

#[derive(Clone)]
struct Baglam {
    soket: Arc<String>,
    sayfa: Arc<AtomicI32>,
    yenile: Sender<()>,
}

fn main() -> Result<(), slint::PlatformError> {
    let _ = slint::set_xdg_app_id("kargu-panel");
    let ayar_yolu = std::env::var("KARGU_AYAR").unwrap_or_else(|_| VARSAYILAN_YOL.into());
    let ayar = Ayar::oku(&ayar_yolu).unwrap_or_default();
    bacak_sdk::dil::baslat(diller::KATALOGLAR);
    let ui = Uygulama::new()?;
    bacak_sdk_slint::tema_bagla!(ui, BacakTema);
    ui.set_yz_model(ayar.yz_model.clone().into());

    let (yenile_tx, yenile_rx) = mpsc::channel::<()>();
    let b = Baglam { soket: Arc::new(ayar.soket.clone()), sayfa: Arc::new(AtomicI32::new(0)), yenile: yenile_tx };

    akis_baslat(ui.as_weak(), b.clone());
    yoklama_baslat(ui.as_weak(), b.clone(), yenile_rx);
    {
        let yenile = b.yenile.clone();
        bacak_sdk_slint::dil_bagla!(ui, BacakDil, |ui: Uygulama| {
            olaylari_yansit(&ui);
            let _ = yenile.send(());
        });
    }
    geri_cagirmalar(&ui, b);
    ui.run()
}

// ---------------------------------------------------------------- iş parçacıkları

fn akis_baslat(zayif: slint::Weak<Uygulama>, b: Baglam) {
    std::thread::spawn(move || loop {
        // Önce geçmiş, sonra canlı akış; çakışan kayıtlar kimlikle tekilleşir.
        if let Ok(v) = ipc::istek(&b.soket, json!({"istek": "son_olaylar", "adet": EN_COK_OLAY})) {
            let liste = v["liste"].as_array().cloned().unwrap_or_default();
            let _ = zayif.upgrade_in_event_loop(move |ui| {
                for k in liste {
                    kayit_ekle(k);
                }
                olaylari_yansit(&ui);
            });
        }
        if let Ok(mut s) = ipc::baglan(&b.soket) {
            if writeln!(s, "{}", json!({"istek": "abone"})).is_ok() {
                for satir in BufReader::new(s).lines() {
                    let Ok(satir) = satir else { break };
                    let Ok(k) = serde_json::from_str::<Value>(&satir) else { continue };
                    match k["tur"].as_str() {
                        Some("olay") | Some("guncelleme") => {
                            let _ = zayif.upgrade_in_event_loop(move |ui| {
                                kayit_ekle(k);
                                olaylari_yansit(&ui);
                            });
                        }
                        Some("hata") => {
                            let m = k["mesaj"].as_str().unwrap_or("").to_string();
                            let _ = zayif.upgrade_in_event_loop(move |ui| bildir(&ui, &m, true));
                            std::thread::sleep(Duration::from_secs(30));
                            break;
                        }
                        _ => {}
                    }
                }
            }
        }
        let _ = zayif.upgrade_in_event_loop(|ui| ui.set_bagli(false));
        std::thread::sleep(Duration::from_secs(2));
    });
}

/// Paketin kurduğu kullanım kılavuzu (deb ve Arch paketinde aynı yer).
const KILAVUZ: &str = "/usr/share/doc/kargu/kargu-kullanim-kilavuzu.html";

fn yoklama_baslat(zayif: slint::Weak<Uygulama>, b: Baglam, yenile: mpsc::Receiver<()>) {
    std::thread::spawn(move || loop {
        let durum = ipc::istek(&b.soket, json!({"istek": "durum"}));
        let sayfa = b.sayfa.load(Ordering::Relaxed);
        let istek = match sayfa {
            2 => Some("portlar"),
            3 => Some("cihazlar"),
            4 => Some("izinler"),
            5 => Some("karantina"),
            6 => Some("sertlik"),
            _ => None,
        };
        let veri = istek.and_then(|i| ipc::istek(&b.soket, json!({"istek": i})).ok());
        let _ = zayif.upgrade_in_event_loop(move |ui| {
            match durum {
                Ok(v) if v["tur"] == "durum" => durumu_yansit(&ui, &v),
                Ok(v) => {
                    ui.set_bagli(false);
                    ui.set_durum_seviye(3);
                    ui.set_durum_baslik(tr("Kargu'ya erişim izni yok").into());
                    ui.set_durum_alt(cozumle(v["mesaj"].as_str().unwrap_or("")).into());
                }
                Err(e) if e.starts_with("erişim reddedildi") => {
                    ui.set_bagli(false);
                    ui.set_durum_seviye(3);
                    ui.set_durum_baslik(tr("Kargu'ya erişim izni yok").into());
                    ui.set_durum_alt(e.trim_start_matches("erişim reddedildi — ").into());
                }
                Err(e) => {
                    ui.set_bagli(false);
                    ui.set_durum_seviye(3);
                    ui.set_durum_baslik(tr("Kargu servisine ulaşılamıyor").into());
                    ui.set_durum_alt(cozumle(&e).into());
                }
            }
            if let Some(v) = veri {
                sayfa_verisi(&ui, &v);
            }
        });
        let _ = yenile.recv_timeout(Duration::from_secs(3));
        while yenile.try_recv().is_ok() {}
    });
}

// ------------------------------------------------------------ veri → arayüz

fn s(v: &Value, yol: &str) -> String {
    v.pointer(yol).and_then(Value::as_str).unwrap_or("").to_string()
}
fn u(v: &Value, yol: &str) -> u64 {
    v.pointer(yol).and_then(Value::as_u64).unwrap_or(0)
}

fn onem_no(ad: &str) -> i32 {
    kargu::olay::Onem::addan(ad).map(|o| o as i32).unwrap_or(0)
}

fn kayit_ekle(k: Value) {
    let id = u(&k, "/olay/id");
    D.with(|d| {
        let mut d = d.borrow_mut();
        if let Some(x) = d.kayitlar.iter_mut().find(|x| u(x, "/olay/id") == id) {
            *x = k;
        } else {
            d.kayitlar.push(k);
            if d.kayitlar.len() > EN_COK_OLAY {
                let fazla = d.kayitlar.len() - EN_COK_OLAY;
                d.kayitlar.drain(..fazla);
            }
        }
    });
}

// dil: tablo-blok (Türkçe karşılaştırılır, gösterilirken çevrilir)
fn kategori(tur: &str) -> &'static str {
    match tur.split('.').next().unwrap_or("") {
        "ag" => "Ağ",
        "cihaz" => "Cihaz",
        "surec" | "cekirdek" => "Süreç",
        "dosya" | "tarayici" => "Dosya",
        _ => "Sistem",
    }
}
// dil: son

fn saat_metni(ms: u64) -> String {
    let tm = |sn: u64| {
        let mut t = sn as libc::time_t;
        let mut tm: libc::tm = unsafe { std::mem::zeroed() };
        unsafe { libc::localtime_r(&mut t, &mut tm) };
        tm
    };
    let o = tm(ms / 1000);
    let bugun = tm(kargu::simdi_ms() / 1000);
    if (o.tm_year, o.tm_yday) == (bugun.tm_year, bugun.tm_yday) {
        format!("{:02}:{:02}:{:02}", o.tm_hour, o.tm_min, o.tm_sec)
    } else {
        format!("{:02}.{:02} {:02}:{:02}", o.tm_mday, o.tm_mon + 1, o.tm_hour, o.tm_min)
    }
}

// dil: tablo-blok (Türkçe karşılaştırılır, gösterilirken çevrilir)
fn adim_etiketi(eylem: &str) -> &'static str {
    match eylem {
        "sureci_sonlandir" => "Süreci sonlandır",
        "cihazi_engelle" => "Cihazı engelle",
        "cihaza_izin_ver" => "Cihazı etkinleştir",
        "karantina" => "Karantinaya al",
        "izin_listesine_ekle" => "İzin listesine ekle",
        "sertlik_uygula" => "Önerilen sertliği uygula",
        _ => "",
    }
}
// dil: son

/// Kural motorunun gerekçesi: `; ` ile birleşmiş, ilk harfi büyütülmüş parçalar.
fn neden_cevir(neden: &str) -> String {
    let tam = cozumle(neden);
    if tam != neden || bacak_sdk::dil::etkin() == "tr" {
        return tam;
    }
    let govde = neden.trim_end_matches('.');
    let mut harfler = govde.chars();
    let kucuk = match harfler.next() {
        Some('İ') => format!("i{}", harfler.as_str()),
        Some('I') => format!("ı{}", harfler.as_str()),
        Some(h) => h.to_lowercase().collect::<String>() + harfler.as_str(),
        None => return String::new(),
    };
    // Kendisi büyük harfle başlayan parçalar (LD_PRELOAD…) küçültülmeden aranır.
    let parcalar = |g: &str| g.split("; ").map(tr).collect::<Vec<_>>().join("; ");
    let (a, b) = (parcalar(govde), parcalar(&kucuk));
    let c = if a == govde { b } else { a };
    let mut h = c.chars();
    h.next().map(|i| i.to_uppercase().collect::<String>() + h.as_str() + ".").unwrap_or_default()
}

fn olay_satiri(k: &Value) -> OlaySatir {
    let o = &k["olay"];
    let d = &k["degerlendirme"];
    let yz = s(d, "/kaynak") == "yz";
    let mut adimlar: Vec<Adim> = d["adimlar"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|a| {
            let eylem = s(a, "/eylem");
            let hedef = s(a, "/hedef");
            let calisir = eylem != "incele" && (!hedef.is_empty() || eylem == "sertlik_uygula");
            // "Süreci sonlandır (port kapanır)" → düğme "Süreci sonlandır", altında "(port kapanır)".
            let etiket = adim_etiketi(&eylem);
            let mut aciklama = s(a, "/aciklama");
            if calisir && !etiket.is_empty() && aciklama.starts_with(etiket) {
                aciklama = aciklama[etiket.len()..].trim().trim_start_matches(['(', '—', '-']).trim_end_matches(')').trim().to_string();
            }
            Adim {
                etiket: tr(etiket).into(),
                tehlike: matches!(eylem.as_str(), "sureci_sonlandir" | "karantina" | "cihazi_engelle" | "cihaza_izin_ver"),
                calisir,
                aciklama: cozumle(&aciklama).into(),
                eylem: eylem.into(),
                hedef: hedef.into(),
            }
        })
        .collect();
    // Çalıştırılabilir eylemler önce, düz öneriler sonra.
    adimlar.sort_by_key(|a| !a.calisir);
    let isaretler: Vec<&str> = o["isaretler"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
    let ayrinti = trf("tür: {}\nözne: {}\nişaretler: {}\n\n{}", &[&(s(o, "/tur")), &(s(o, "/ozne")), &if isaretler.is_empty() { "-".into() } else { isaretler.join(", ") }, &serde_json::to_string_pretty(&o["veri"]).unwrap_or_default()]);
    OlaySatir {
        id: u(o, "/id") as i32,
        saat: saat_metni(u(o, "/zaman_ms")).into(),
        onem: onem_no(&s(d, "/onem")),
        onem_ad: tr(&s(d, "/onem").to_uppercase().replace('I', "İ")).into(),
        skor: u(d, "/skor") as i32,
        kategori: tr(kategori(&s(o, "/tur"))).into(),
        ozet: cozumle(&s(d, "/ozet")).into(),
        neden: neden_cevir(&s(d, "/neden")).into(),
        kaynak: if yz {
            trf("YZ açıklaması ({}, {} ms)", &[&(s(d, "/model")), &(u(d, "/sure_ms"))])
        } else {
            tr("Kural motoru").into()
        }
        .into(),
        yz,
        ayrinti: ayrinti.into(),
        adimlar: ModelRc::new(VecModel::from(adimlar)),
    }
}

fn olaylari_yansit(ui: &Uygulama) {
    let suzgec = ui.get_suzgec();
    let ara = ui.get_arama().to_lowercase();
    let sayfa_olaylar = ui.get_sayfa() == 1;
    D.with(|d| {
        let mut d = d.borrow_mut();
        let en_buyuk = d.kayitlar.iter().map(|k| u(k, "/olay/id")).max().unwrap_or(0);
        if sayfa_olaylar {
            d.gorulen = en_buyuk;
        }
        let gorulen = d.gorulen;
        let gecer = |k: &Value| {
            let onem = onem_no(&s(k, "/degerlendirme/onem"));
            let kat = kategori(&s(k, "/olay/tur"));
            let suz = match suzgec {
                1 => onem >= 3,
                2 => kat == "Ağ",
                3 => kat == "Cihaz",
                4 => kat == "Süreç",
                5 => kat == "Dosya",
                6 => kat == "Sistem",
                _ => true,
            };
            suz && (ara.is_empty() || k.to_string().to_lowercase().contains(&ara))
        };
        let liste: Vec<OlaySatir> = d.kayitlar.iter().rev().filter(|k| gecer(k)).map(olay_satiri).collect();
        let onemli: Vec<OlaySatir> = d
            .kayitlar
            .iter()
            .rev()
            .filter(|k| onem_no(&s(k, "/degerlendirme/onem")) >= 3)
            .take(5)
            .map(olay_satiri)
            .collect();
        let yeni = d
            .kayitlar
            .iter()
            .filter(|k| u(k, "/olay/id") > gorulen && onem_no(&s(k, "/degerlendirme/onem")) >= 3)
            .count();
        ui.set_olaylar(ModelRc::new(VecModel::from(liste)));
        ui.set_onemli_olaylar(ModelRc::new(VecModel::from(onemli)));
        ui.set_yeni_onemli(yeni as i32);
        if let Some(id) = d.secili {
            match d.kayitlar.iter().find(|k| u(k, "/olay/id") == id) {
                Some(k) => {
                    ui.set_secili_olay(olay_satiri(k));
                    ui.set_secili_var(true);
                }
                None => ui.set_secili_var(false),
            }
        }
    });
}

fn durumu_yansit(ui: &Uygulama, v: &Value) {
    ui.set_bagli(true);
    let n = |o: &str| u(v, &format!("/son_24_saat/onem/{o}")) as i32;
    let (kritik, yuksek, orta) = (n("kritik"), n("yüksek"), n("orta"));
    ui.set_sayi_kritik(kritik);
    ui.set_sayi_yuksek(yuksek);
    ui.set_sayi_orta(orta);
    ui.set_sayi_bastirilan(u(v, "/sayaclar/bastirilan") as i32);
    let (seviye, baslik) = if kritik > 0 {
        (2, trf("Son 24 saatte {} kritik olay", &[&kritik]))
    } else if yuksek > 0 {
        (1, trf("Son 24 saatte {} önemli olay", &[&yuksek]))
    } else {
        (0, tr("Bilgisayarınız korunuyor").to_string())
    };
    ui.set_durum_seviye(seviye);
    ui.set_durum_baslik(baslik.into());
    let sn = u(v, "/calisma_suresi_sn");
    let sure = if sn >= 86400 {
        trf("{} gün {} saat", &[&(sn / 86400), &(sn % 86400 / 3600)])
    } else {
        trf("{} saat {} dk", &[&(sn / 3600), &(sn % 3600 / 60)])
    };
    let pol = |a: &str| if s(v, a) == "engelle" { tr("engelle") } else { tr("uyar") };
    ui.set_durum_alt(
        trf("Kargu {} · {} çalışıyor · USB: {} · çalıştırma: {}", &[&(s(v, "/surum")), &sure, &(pol("/politika/usb")), &(pol("/politika/calistirma"))])
        .into(),
    );
    ui.set_servis_surum(s(v, "/surum").into());
    ui.set_kip_metni(
        if s(v, "/merkez/kip") == "istemci" { tr("Uzak Yönetim'e bağlı") } else { tr("bağımsız (yalnız bu makine)") }.into(),
    );
    ui.set_usb_engelle(s(v, "/politika/usb") == "engelle");
    ui.set_calistirma_engelle(s(v, "/politika/calistirma") == "engelle");
    let istemci = s(v, "/merkez/kip") == "istemci";
    ui.set_merkez_istemci(istemci);
    ui.set_merkez_eylem(s(v, "/merkez/uzak_eylem") != "hayir");
    ui.set_merkez_durum(
        if !istemci {
            tr("Kapalı: Kargu yalnız bu makinede çalışır, hiçbir olay makineden çıkmaz.").to_string()
        } else if v.pointer("/merkez/iletiliyor").and_then(Value::as_bool) == Some(true) {
            tr("Olaylar bu makinenin kayıtlı olduğu Uzak Yönetim sunucusuna iletiliyor.").to_string()
        } else {
            tr("Açık ama iletilmiyor: makine Uzak Yönetim'e kayıtlı ve uzakyonetim-ajan servisi çalışıyor olmalı.").to_string()
        }
        .into(),
    );
    ui.set_yonetim(v.pointer("/yetki/yonetim").and_then(Value::as_bool) == Some(true));
    ui.set_yonetici_grubu(s(v, "/yetki/yonetici_grubu").into());
    let yz = &v["yz"];
    let etkin = yz["etkin"].as_bool() == Some(true);
    ui.set_yz_etkin(etkin);
    let son_hata = yz["son_hata"].as_str();
    let devre_acik = s(yz, "/devre").starts_with("açık");
    ui.set_yz_sorunlu(son_hata.is_some() || devre_acik);
    if etkin {
        ui.set_yz_baslik(s(yz, "/model").into());
        let alt = match son_hata {
            Some(e) => trf("Şu an yanıt vermiyor ({}); kural motoru çalışıyor.", &[&e]),
            None if u(yz, "/basarili") > 0 => trf("{} olay açıklandı.", &[&(u(yz, "/basarili"))]),
            None => tr("Hazır; önemli olaylar Türkçe açıklanacak.").into(),
        };
        ui.set_yz_alt(alt.into());
    } else {
        ui.set_yz_baslik(tr("Kapalı").into());
        ui.set_yz_alt(tr("Olaylar yalnız kural motoruyla değerlendiriliyor.").into());
    }
    ui.set_sertlik_uygun(u(v, "/sertlik/uygun") as i32);
    ui.set_sertlik_toplam(u(v, "/sertlik/toplam") as i32);
}

fn sayfa_verisi(ui: &Uygulama, v: &Value) {
    let liste = v["liste"].as_array().cloned().unwrap_or_default();
    match v["tur"].as_str() {
        Some("portlar") => {
            D.with(|d| d.borrow_mut().portlar = liste);
            portlari_yansit(ui);
        }
        Some("cihazlar") => {
            let c: Vec<CihazSatir> = liste
                .iter()
                .map(|x| {
                    let isaret = |i: &str| x["isaretler"].as_array().is_some_and(|a| a.iter().any(|y| y == i));
                    let uyari = if isaret("hid_ve_depolama") {
                        tr("Hem klavye hem depolama gibi davranıyor: BadUSB olabilir.")
                    } else if isaret("ag_adaptoru") {
                        tr("Ağ adaptörü: trafik bu cihaz üzerinden çıkabilir.")
                    } else if isaret("hid") && x["izinli"].as_bool() != Some(true) {
                        tr("Klavye/fare sınıfı: tanımıyorsanız tuş enjekte edebilir.")
                    } else {
                        ""
                    };
                    CihazSatir {
                        veri_yolu: s(x, "/veri_yolu").into(),
                        kimlik: s(x, "/kimlik").into(),
                        ad: s(x, "/ad").into(),
                        siniflar: x["siniflar"].as_array().into_iter().flatten().filter_map(Value::as_str).map(tr).collect::<Vec<_>>().join(", ").into(),
                        yetkili: x["yetkili"].as_bool() != Some(false),
                        izinli: x["izinli"].as_bool() == Some(true),
                        izin_anahtari: s(x, "/izin_anahtari").into(),
                        uyari: uyari.into(),
                    }
                })
                .collect();
            ui.set_cihazlar(ModelRc::new(VecModel::from(c)));
        }
        Some("izinler") => {
            let z: Vec<IzinSatir> = liste
                .iter()
                .map(|x| IzinSatir { tur: s(x, "/tur").into(), deger: s(x, "/deger").into(), aciklama: s(x, "/aciklama").into() })
                .collect();
            ui.set_izinler(ModelRc::new(VecModel::from(z)));
        }
        Some("karantina") => {
            let k: Vec<KarantinaSatir> = liste
                .iter()
                .map(|x| KarantinaSatir {
                    ad: s(x, "/ad").into(),
                    kaynak: s(x, "/kaynak").into(),
                    zaman: saat_metni(u(x, "/zaman_ms")).into(),
                    boy: boy_metni(u(x, "/boy")).into(),
                })
                .collect();
            ui.set_karantina(ModelRc::new(VecModel::from(k)));
        }
        Some("sertlik") => {
            let k: Vec<SertlikSatir> = liste
                .iter()
                .map(|x| SertlikSatir {
                    anahtar: s(x, "/anahtar").into(),
                    deger: x["deger"].as_i64().map(|d| d.to_string()).unwrap_or_else(|| "yok".into()).into(),
                    onerilen: x["onerilen"].as_i64().map(|d| d.to_string()).unwrap_or_default().into(),
                    uygun: x["uygun"].as_bool() == Some(true),
                    aciklama: tr(&s(x, "/aciklama")).into(),
                })
                .collect();
            ui.set_sertlik(ModelRc::new(VecModel::from(k)));
        }
        _ => {}
    }
}

fn portlari_yansit(ui: &Uygulama) {
    let hepsi = ui.get_baglantilar_goster();
    let ara = ui.get_port_arama().to_lowercase();
    D.with(|d| {
        let d = d.borrow();
        let mut v: Vec<&Value> = d
            .portlar
            .iter()
            .filter(|p| hepsi || p["dinliyor"].as_bool() == Some(true))
            .filter(|p| ara.is_empty() || p.to_string().to_lowercase().contains(&ara))
            .collect();
        v.sort_by_key(|p| (p["dinliyor"].as_bool() != Some(true), s(p, "/proto"), s(p, "/yerel")));
        let satirlar: Vec<PortSatir> = v
            .iter()
            .map(|p| {
                let sr = &p["surec"];
                let yol = s(sr, "/yol");
                PortSatir {
                    proto: s(p, "/proto").into(),
                    yerel: s(p, "/yerel").into(),
                    uzak: s(p, "/uzak").into(),
                    durum: tr(&s(p, "/durum")).into(),
                    pid: sr["pid"].as_i64().unwrap_or(0) as i32,
                    hedef: match (sr["pid"].as_i64(), sr["baslangic"].as_u64()) {
                        (Some(p), Some(b)) => format!("{p}:{b}"),
                        (Some(p), None) => p.to_string(),
                        _ => String::new(),
                    }
                    .into(),
                    kullanici: s(p, "/kullanici").into(),
                    surec: if sr.is_null() { "bilinmiyor".to_string() } else { yol.rsplit('/').next().unwrap_or(&yol).to_string() }.into(),
                    komut: s(sr, "/komut").into(),
                    dinliyor: p["dinliyor"].as_bool() == Some(true),
                }
            })
            .collect();
        ui.set_portlar(ModelRc::new(VecModel::from(satirlar)));
    });
}

fn boy_metni(b: u64) -> String {
    match b {
        0..=1023 => format!("{b} B"),
        1024..=1048575 => format!("{:.1} KB", b as f64 / 1024.0),
        _ => format!("{:.1} MB", b as f64 / 1048576.0),
    }
}

fn bildir(ui: &Uygulama, metin: &str, hata: bool) {
    ui.set_bildirim(metin.into());
    ui.set_bildirim_hata(hata);
    let zayif = ui.as_weak();
    let t = slint::Timer::default();
    t.start(slint::TimerMode::SingleShot, Duration::from_secs(if hata { 7 } else { 4 }), move || {
        if let Some(ui) = zayif.upgrade() {
            ui.set_bildirim(SharedString::new());
        }
    });
    D.with(|d| d.borrow_mut().bildirim_zamanlayici = Some(t));
}

// ---------------------------------------------------------------- eylemler

/// İsteği arka planda gönderir; sonucu bildirim şeridinde gösterir.
fn gonder(ui: &Uygulama, b: &Baglam, istek: Value) {
    let zayif = ui.as_weak();
    let b = b.clone();
    std::thread::spawn(move || {
        let sonuc = ipc::istek(&b.soket, istek);
        let _ = b.yenile.send(());
        let _ = zayif.upgrade_in_event_loop(move |ui| match sonuc {
            Ok(v) if v["tur"] == "tamam" => bildir(&ui, &cozumle(&s(&v, "/mesaj")), false),
            Ok(v) => bildir(&ui, &cozumle(&s(&v, "/mesaj")), true),
            Err(e) => bildir(&ui, &cozumle(&e), true),
        });
    });
}

fn onay_iste(ui: &Uygulama, baslik: &str, metin: &str, dugme: &str, istek: Value) {
    D.with(|d| d.borrow_mut().bekleyen = Some(istek));
    ui.set_onay_baslik(baslik.into());
    ui.set_onay_metin(metin.into());
    ui.set_onay_dugme(dugme.into());
    ui.set_onay_acik(true);
}

/// USB onay metni: o portta ŞU AN takılı cihazı gösterir; olaydaki kimlikle
/// uyuşmuyorsa uyarır (kargud da reddeder).
fn usb_metni(hedef: &str, ne: &str) -> String {
    let (veri_yolu, kimlik) = hedef.split_once('@').map(|(v, k)| (v, Some(k))).unwrap_or((hedef, None));
    let dizin = std::path::PathBuf::from(format!("/sys/bus/usb/devices/{veri_yolu}"));
    if !kargu::eylem::veri_yolu_gecerli(veri_yolu) {
        return trf("Geçersiz hedef: {}", &[&hedef]);
    }
    match kargu::cihaz::UsbKimlik::sysfs_oku(&dizin) {
        None => trf("USB {} portunda artık cihaz yok.", &[&veri_yolu]),
        Some(k) if kimlik.is_some_and(|x| !k.izin_anahtari().eq_ignore_ascii_case(x)) => trf("USB {} portunda artık başka bir cihaz var: {} ({}). Olaydaki cihaz değil; işlem reddedilecek.", &[&veri_yolu, &k.ad(), &k.izin_anahtari()]),
        Some(k) => format!("{} ({}, port {veri_yolu}) {ne}", k.ad(), k.izin_anahtari()),
    }
}

/// Onay metni: o PID'de ŞU AN hangi sürecin olduğunu (ad, kullanıcı) gösterir;
/// başlangıç zamanı olaydakiyle uyuşmuyorsa uyarır (kargud da reddeder).
fn sonlandirma_metni(hedef: &str, ad: Option<&str>) -> String {
    let (pid_s, bas) = hedef.split_once(':').map(|(p, b)| (p, b.parse::<u64>().ok())).unwrap_or((hedef, None));
    let Ok(pid) = pid_s.parse::<i32>() else { return trf("Geçersiz hedef: {}", &[&hedef]) };
    let simdiki = std::fs::read_to_string(format!("/proc/{pid}/comm")).map(|s| s.trim().to_string()).ok();
    let kullanici = std::fs::read_to_string(format!("/proc/{pid}/status"))
        .ok()
        .and_then(|d| d.lines().find_map(|s| s.strip_prefix("Uid:")).and_then(|s| s.split_whitespace().next()?.parse().ok()))
        .map(kargu::proc::kullanici_adi);
    let Some(simdiki) = simdiki else { return trf("PID {} artık çalışmıyor.", &[&pid]) };
    if bas.is_some() && kargu::proc::baslangic(pid) != bas {
        return trf("PID {} artık başka bir sürece ait ({}); olaydaki süreç sona ermiş. İşlem reddedilecek.", &[&pid, &simdiki]);
    }
    let ne = ad.filter(|a| !a.is_empty()).unwrap_or(&simdiki);
    trf("{} (PID {}, kullanıcı {}) sonlandırılacak. Kaydedilmemiş işi varsa kaybolur; açtığı portlar ve bağlantılar kapanır.", &[&ne, &pid, &(kullanici.unwrap_or_else(|| "?".into()))])
}

fn eylem_istegi(eylem: &str, hedef: &str) -> Value {
    if eylem == "sertlik_uygula" {
        json!({"istek": "sertlestir"})
    } else {
        json!({"istek": "eylem", "eylem": eylem, "hedef": hedef})
    }
}

fn geri_cagirmalar(ui: &Uygulama, b: Baglam) {
    let zayif = ui.as_weak();
    let bb = b.clone();
    ui.on_sayfa_degisti(move |i| {
        bb.sayfa.store(i, Ordering::Relaxed);
        let _ = bb.yenile.send(());
        if let Some(ui) = zayif.upgrade() {
            olaylari_yansit(&ui);
        }
    });

    let zayif = ui.as_weak();
    ui.on_olay_sec(move |id| {
        D.with(|d| d.borrow_mut().secili = Some(id as u64));
        if let Some(ui) = zayif.upgrade() {
            olaylari_yansit(&ui);
        }
    });

    let zayif = ui.as_weak();
    ui.on_secimi_kaldir(move || {
        D.with(|d| d.borrow_mut().secili = None);
        if let Some(ui) = zayif.upgrade() {
            ui.set_secili_var(false);
        }
    });

    let zayif = ui.as_weak();
    ui.on_suzgec_degisti(move || {
        if let Some(ui) = zayif.upgrade() {
            olaylari_yansit(&ui);
        }
    });

    let zayif = ui.as_weak();
    ui.on_port_suzgec(move || {
        if let Some(ui) = zayif.upgrade() {
            portlari_yansit(&ui);
        }
    });

    let zayif = ui.as_weak();
    let bb = b.clone();
    ui.on_adim_calistir(move |eylem, hedef, tehlike| {
        let Some(ui) = zayif.upgrade() else { return };
        let istek = eylem_istegi(&eylem, &hedef);
        if tehlike {
            let (baslik, metin, dugme) = match eylem.as_str() {
                "sureci_sonlandir" => (tr("Süreç sonlandırılsın mı?"), sonlandirma_metni(&hedef, None), tr("Sonlandır")),
                "karantina" => (tr("Dosya karantinaya alınsın mı?"), trf("{}\n\nDosya taşınır ve çalıştırılamaz hale gelir. Karantina sayfasından geri yükleyebilirsiniz.", &[&hedef]), tr("Karantinaya al")),
                "cihazi_engelle" => (tr("Cihaz devre dışı bırakılsın mı?"), usb_metni(&hedef, tr("hemen çalışmayı bırakır.")), tr("Engelle")),
                "cihaza_izin_ver" => (
                    tr("Cihaz etkinleştirilsin mi?"),
                    usb_metni(&hedef, tr("etkinleştirilecek. Klavye/fare gibi davranan tanımadığınız bir cihaz tuş vuruşu gönderebilir.")),
                    tr("Etkinleştir"),
                ),
                _ => (tr("Emin misiniz?"), hedef.to_string(), tr("Onayla")),
            };
            onay_iste(&ui, baslik, &metin, dugme, istek);
        } else {
            gonder(&ui, &bb, istek);
        }
    });

    let zayif = ui.as_weak();
    let bb = b.clone();
    ui.on_yz_sor(move |id| {
        if let Some(ui) = zayif.upgrade() {
            gonder(&ui, &bb, json!({"istek": "yz_sor", "id": id}));
        }
    });

    let zayif = ui.as_weak();
    ui.on_port_sonlandir(move |hedef, surec| {
        if let Some(ui) = zayif.upgrade() {
            onay_iste(
                &ui,
                tr("Süreç sonlandırılsın mı?"),
                &sonlandirma_metni(&hedef, Some(&surec)),
                tr("Sonlandır"),
                eylem_istegi("sureci_sonlandir", &hedef),
            );
        }
    });

    let zayif = ui.as_weak();
    let bb = b.clone();
    ui.on_cihaz_izin(move |veri_yolu| {
        if let Some(ui) = zayif.upgrade() {
            gonder(&ui, &bb, eylem_istegi("cihaza_izin_ver", &veri_yolu));
        }
    });

    let zayif = ui.as_weak();
    ui.on_cihaz_engelle(move |veri_yolu| {
        if let Some(ui) = zayif.upgrade() {
            onay_iste(&ui, tr("Cihaz devre dışı bırakılsın mı?"), &trf("USB {} hemen çalışmayı bırakır. Klavyeniz ya da farenizse bu cihazla geri alamazsınız.", &[&veri_yolu]), tr("Engelle"), eylem_istegi("cihazi_engelle", &veri_yolu));
        }
    });

    let zayif = ui.as_weak();
    let bb = b.clone();
    ui.on_cihaz_guven(move |anahtar, ad| {
        if let Some(ui) = zayif.upgrade() {
            let _ = ad;
            gonder(&ui, &bb, eylem_istegi("izin_listesine_ekle", &format!("cihaz {anahtar}")));
        }
    });

    let zayif = ui.as_weak();
    let bb = b.clone();
    ui.on_izin_ekle(move |tur, deger| {
        if let Some(ui) = zayif.upgrade() {
            gonder(&ui, &bb, eylem_istegi("izin_listesine_ekle", &format!("{tur} {}", deger.trim())));
        }
    });

    let zayif = ui.as_weak();
    ui.on_izin_sil(move |tur, deger| {
        if let Some(ui) = zayif.upgrade() {
            onay_iste(&ui, tr("İzin kaldırılsın mı?"), &trf("{} {}\n\nBundan sonra bu öğe için yeniden uyarı verilir.", &[&tur, &deger]), tr("Kaldır"), json!({"istek": "izin_sil", "satir": format!("{tur} {deger}")}));
        }
    });

    let zayif = ui.as_weak();
    ui.on_karantina_geri(move |ad, kaynak| {
        if let Some(ui) = zayif.upgrade() {
            onay_iste(&ui, tr("Dosya geri yüklensin mi?"), &trf("{}\n\nYalnız güvendiğiniz dosyaları geri yükleyin; çalıştırma izni kaldırılmış olarak döner.", &[&kaynak]), tr("Geri yükle"), json!({"istek": "karantina_geri", "ad": ad.as_str()}));
        }
    });

    let zayif = ui.as_weak();
    ui.on_karantina_sil(move |ad| {
        if let Some(ui) = zayif.upgrade() {
            onay_iste(&ui, tr("Kalıcı olarak silinsin mi?"), &trf("{}\n\nBu işlem geri alınamaz.", &[&ad]), tr("Sil"), json!({"istek": "karantina_sil", "ad": ad.as_str()}));
        }
    });

    let zayif = ui.as_weak();
    let bp = b.clone();
    ui.on_politika(move |anahtar, deger| {
        let Some(ui) = zayif.upgrade() else { return };
        let ne = match anahtar.as_str() {
            "usb_politika" if deger == "engelle" => tr("Tanınmayan USB cihazları engellenecek."),
            "usb_politika" => tr("Yeni USB cihazları için yalnız uyarılacak."),
            "calistirma_politikasi" if deger == "engelle" => tr("Geçici dizinlerden ve tehlikeli betiklerin çalıştırılması engellenecek."),
            "calistirma_politikasi" => tr("Çalıştırmalar için yalnız uyarılacak."),
            "yz_etkin" if deger == "evet" => tr("Önemli olaylar yerel YZ ile açıklanacak."),
            "yz_etkin" => tr("YZ kapatılacak; yalnız kural motoru çalışacak."),
            "calisma_kipi" if deger == "istemci" => {
                tr("Olaylar (süreç, dosya ve cihaz adları dahil) bu makinenin kayıtlı olduğu Uzak Yönetim sunucusuna gönderilecek ve orada saklanacak.")
            }
            "calisma_kipi" => tr("Kargu bağımsız çalışacak; olaylar artık sunucuya gönderilmeyecek."),
            "uzak_eylem" if deger == "koruyucu" => tr("Sunucu yöneticisi bu makinede süreci sonlandırabilecek, cihaz engelleyebilecek ve karantinaya alabilecek."),
            "uzak_eylem" => tr("Sunucu yalnız izleyebilecek; eylem isteyemeyecek."),
            _ => tr("Ayar değişecek."),
        };
        onay_iste(
            &ui,
            tr("Ayar değiştirilsin mi?"),
            &trf("{}\n\nKargu birkaç saniyeliğine yeniden başlar.", &[&ne]),
            tr("Değiştir"),
            json!({"istek": "ayar", "anahtar": anahtar.as_str(), "deger": deger.as_str()}),
        );
        // Anahtar onaylanana dek eski konumunda kalsın: bir sonraki durum yoklaması düzeltir.
        let _ = bp.yenile.send(());
    });

    let zayif = ui.as_weak();
    ui.on_sertlestir(move || {
        if let Some(ui) = zayif.upgrade() {
            onay_iste(&ui, tr("Önerilen sertlik uygulansın mı?"), tr("Çekirdek güvenlik ayarları (sysctl) şimdi değişir ve /etc/sysctl.d/99-kargu.conf ile kalıcı olur. Chromium/Firefox kum havuzunu bozan ayarlar profilde yoktur."), tr("Uygula"), json!({"istek": "sertlestir"}));
        }
    });

    ui.on_koyu_degisti(bacak_sdk_slint::koyu_mod_ayarla);
    ui.set_panel_surum(env!("CARGO_PKG_VERSION").into());
    let zk = ui.as_weak();
    ui.on_kilavuz_ac(move || {
        let yol = std::path::Path::new(KILAVUZ);
        let sonuc = if yol.exists() { bacak_sdk::mime::ac(yol) } else { Err(std::io::ErrorKind::NotFound.into()) };
        if let (Err(e), Some(ui)) = (sonuc, zk.upgrade()) {
            bildir(&ui, &trf("Kılavuz açılamadı ({}): {}", &[&KILAVUZ, &e]), true);
        }
    });

    let zayif = ui.as_weak();
    let bb = b.clone();
    ui.on_onay_ver(move || {
        let Some(ui) = zayif.upgrade() else { return };
        ui.set_onay_acik(false);
        if let Some(istek) = D.with(|d| d.borrow_mut().bekleyen.take()) {
            gonder(&ui, &bb, istek);
        }
    });

    let zayif = ui.as_weak();
    let bb = b;
    ui.on_onay_iptal(move || {
        let Some(ui) = zayif.upgrade() else { return };
        ui.set_onay_acik(false);
        D.with(|d| d.borrow_mut().bekleyen = None);
        let _ = bb.yenile.send(());
    });
}
