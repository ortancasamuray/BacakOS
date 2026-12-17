// SPDX-License-Identifier: GPL-3.0-or-later
//! Machine endpoints: list, screenshots, accounts (create/delete), Bacak Onay,
//! Turan login PINs (teacher PINs), revoke.
//! Every state change is written to the audit log.

use std::sync::Arc;
use std::time::Duration;

use axum::extract::{Path, Query, State};
use axum::http::header;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use base64::Engine;
use serde::Deserialize;
use serde_json::json;
use uzy_proto::{valid_username, Command, Ipv4Ayar, Payload};

use crate::web::{bad, Admin, ApiError, ApiResult};
use crate::{gateway, App};

const CALL_TIMEOUT: Duration = Duration::from_secs(30);

pub fn routes() -> Router<Arc<App>> {
    Router::new()
        .route("/api/makineler", get(list))
        .route("/api/makineler/{id}/ekran", get(screenshot))
        .route("/api/makineler/{id}/gecmis", get(history))
        .route("/api/makineler/{id}/gecmis/{ts}", get(history_image))
        .route("/api/makineler/{id}/ekran-al", post(take_screenshot))
        .route("/api/makineler/{id}/kullanicilar", get(users))
        .route("/api/makineler/{id}/hesap", post(create_account))
        .route("/api/makineler/{id}/hesap/sil", post(delete_account))
        .route("/api/makineler/{id}/bacakonay", post(totp_begin))
        .route("/api/makineler/{id}/bacakonay/onayla", post(totp_confirm))
        .route("/api/makineler/{id}/bacakonay/kaldir", post(totp_remove))
        .route("/api/makineler/{id}/iptal", post(revoke))
        .route("/api/makineler/{id}/ad", post(rename))
        .route("/api/makineler/{id}/ag", get(network).post(set_network))
        .route("/api/pinler", get(pins))
        .route("/api/pinler/kaydet", post(pin_save))
        .route("/api/pinler/sil", post(pin_remove))
        .route("/api/pinler/esitle", post(pin_sync_now))
        .route("/api/kargu/olaylar", get(kargu_events))
        .route("/api/kargu/ozet", get(kargu_summary))
        .route("/api/makineler/{id}/kargu/sorgu/{sorgu}", get(kargu_query))
        .route("/api/makineler/{id}/kargu/eylem", post(kargu_action))
}

fn check_id(id: &str) -> Result<(), ApiError> {
    if id.len() == 16 && id.bytes().all(|b| b.is_ascii_hexdigit()) {
        Ok(())
    } else {
        Err(bad("geçersiz makine kimliği"))
    }
}

fn check_user(u: &str) -> Result<(), ApiError> {
    if valid_username(u) {
        Ok(())
    } else {
        Err(bad("kullanıcı adı küçük harf/rakam/-/_ olmalı, harfle başlamalı (en fazla 32)"))
    }
}

/// Run a command on the agent and record the outcome.
async fn call(app: &App, admin: &str, id: &str, action: &str, detail: &str, cmd: Command) -> Result<Payload, ApiError> {
    check_id(id)?;
    let r = app.agents.call(id, cmd, CALL_TIMEOUT).await;
    app.db.audit(admin, id, action, detail, match &r {
        Ok(_) => "tamam",
        Err(e) => e,
    });
    r.map_err(|e| ApiError(axum::http::StatusCode::BAD_GATEWAY, e))
}

async fn list(State(app): State<Arc<App>>, _a: Admin) -> ApiResult {
    let list: Vec<_> = app
        .db
        .machines()
        .into_iter()
        // Machines taken out of the fleet stay in the database only so the
        // audit log can still name them; the panel no longer shows them.
        .filter(|m| !m.iptal)
        .map(|m| {
            let mut v = serde_json::to_value(&m).unwrap();
            v["cevrimici"] = json!(app.agents.online(&m.id));
            v
        })
        .collect();
    Ok(Json(json!(list)))
}

fn jpeg(path: std::path::PathBuf) -> Result<Response, ApiError> {
    let bytes = std::fs::read(path).map_err(|_| ApiError(axum::http::StatusCode::NOT_FOUND, "görüntü yok".into()))?;
    Ok(([(header::CONTENT_TYPE, "image/jpeg"), (header::CACHE_CONTROL, "private, no-store")], bytes).into_response())
}

async fn screenshot(State(app): State<Arc<App>>, _a: Admin, Path(id): Path<String>) -> Result<Response, ApiError> {
    check_id(&id)?;
    jpeg(app.screens_dir(&id).ok_or(bad("kimlik"))?.join("son.jpg"))
}

async fn history(State(app): State<Arc<App>>, _a: Admin, Path(id): Path<String>) -> ApiResult {
    check_id(&id)?;
    let dir = app.screens_dir(&id).ok_or(bad("kimlik"))?;
    let mut ts: Vec<u64> = std::fs::read_dir(dir)
        .map(|it| {
            it.filter_map(|e| e.ok()?.path().file_stem()?.to_str()?.parse().ok()).collect()
        })
        .unwrap_or_default();
    ts.sort_unstable_by(|a, b| b.cmp(a));
    Ok(Json(json!(ts)))
}

async fn history_image(
    State(app): State<Arc<App>>,
    _a: Admin,
    Path((id, ts)): Path<(String, u64)>,
) -> Result<Response, ApiError> {
    check_id(&id)?;
    jpeg(app.screens_dir(&id).ok_or(bad("kimlik"))?.join(format!("{ts}.jpg")))
}

async fn take_screenshot(State(app): State<Arc<App>>, admin: Admin, Path(id): Path<String>) -> ApiResult {
    match call(&app, &admin.name, &id, "ekran_al", "", Command::EkranAl).await? {
        Payload::Ekran(shot) => {
            crate::gateway::store_screenshot(&app, &id, &shot).map_err(bad)?;
            Ok(Json(json!({ "zaman": shot.zaman })))
        }
        _ => Err(bad("beklenmeyen yanıt")),
    }
}

async fn users(State(app): State<Arc<App>>, _a: Admin, Path(id): Path<String>) -> ApiResult {
    check_id(&id)?;
    // Read-only: not audited per call.
    match app.agents.call(&id, Command::KullanicilariListele, CALL_TIMEOUT).await {
        Ok(Payload::Kullanicilar { liste }) => Ok(Json(json!(liste))),
        Ok(_) => Err(bad("beklenmeyen yanıt")),
        Err(e) => Err(ApiError(axum::http::StatusCode::BAD_GATEWAY, e)),
    }
}

/// QR of the `otpauth://` URI as an SVG data URL + the base32 key for manual
/// entry. Shown once, never stored on the server.
pub fn qr_payload(uri: &str) -> Result<serde_json::Value, ApiError> {
    let code = qrcode::QrCode::new(uri.as_bytes()).map_err(|e| bad(e.to_string()))?;
    let svg = code
        .render::<qrcode::render::svg::Color>()
        .min_dimensions(240, 240)
        .quiet_zone(true)
        .build();
    let secret = uri
        .split(['?', '&'])
        .find_map(|kv| kv.strip_prefix("secret="))
        .unwrap_or("")
        .to_string();
    Ok(json!({
        "qr": format!("data:image/svg+xml;base64,{}", base64::engine::general_purpose::STANDARD.encode(svg)),
        "anahtar": secret,
    }))
}

#[derive(Deserialize)]
struct AccountReq {
    kullanici: String,
    tam_ad: String,
    parola: String,
    #[serde(default)]
    bacakonay: bool,
    #[serde(default)]
    ilk_giriste_degistir: bool,
}

async fn create_account(
    State(app): State<Arc<App>>,
    admin: Admin,
    Path(id): Path<String>,
    Json(req): Json<AccountReq>,
) -> ApiResult {
    check_user(&req.kullanici)?;
    let parola = zeroize::Zeroizing::new(req.parola);
    if parola.chars().count() < 8 {
        return Err(bad("parola en az 8 karakter olmalı"));
    }
    if parola.chars().any(char::is_control) {
        return Err(bad("parola kontrol karakteri (satır sonu vb.) içeremez"));
    }
    let cmd = Command::HesapAc {
        kullanici: req.kullanici.clone(),
        tam_ad: req.tam_ad.clone(),
        parola: parola.to_string(),
        ilk_giriste_degistir: req.ilk_giriste_degistir,
    };
    call(&app, &admin.name, &id, "hesap_ac", &req.kullanici, cmd).await?;
    if !req.bacakonay {
        return Ok(Json(json!({ "tamam": true })));
    }
    let cmd = Command::BacakonayBaslat { kullanici: req.kullanici.clone() };
    match call(&app, &admin.name, &id, "bacakonay_baslat", &req.kullanici, cmd).await? {
        Payload::OtpUri { uri } => Ok(Json(qr_payload(&uri)?)),
        _ => Err(bad("beklenmeyen yanıt")),
    }
}

#[derive(Deserialize)]
struct UserReq {
    kullanici: String,
}

async fn totp_begin(State(app): State<Arc<App>>, admin: Admin, Path(id): Path<String>, Json(req): Json<UserReq>) -> ApiResult {
    check_user(&req.kullanici)?;
    let cmd = Command::BacakonayBaslat { kullanici: req.kullanici.clone() };
    match call(&app, &admin.name, &id, "bacakonay_baslat", &req.kullanici, cmd).await? {
        Payload::OtpUri { uri } => Ok(Json(qr_payload(&uri)?)),
        _ => Err(bad("beklenmeyen yanıt")),
    }
}

#[derive(Deserialize)]
struct ConfirmReq {
    kullanici: String,
    kod: String,
}

async fn totp_confirm(State(app): State<Arc<App>>, admin: Admin, Path(id): Path<String>, Json(req): Json<ConfirmReq>) -> ApiResult {
    check_user(&req.kullanici)?;
    if !(6..=8).contains(&req.kod.len()) || !req.kod.bytes().all(|b| b.is_ascii_digit()) {
        return Err(bad("kod 6 haneli olmalı"));
    }
    let cmd = Command::BacakonayOnayla { kullanici: req.kullanici.clone(), kod: req.kod };
    call(&app, &admin.name, &id, "bacakonay_onayla", &req.kullanici, cmd).await?;
    Ok(Json(json!({ "tamam": true })))
}

async fn delete_account(State(app): State<Arc<App>>, admin: Admin, Path(id): Path<String>, Json(req): Json<UserReq>) -> ApiResult {
    check_user(&req.kullanici)?;
    let cmd = Command::HesapSil { kullanici: req.kullanici.clone() };
    call(&app, &admin.name, &id, "hesap_sil", &req.kullanici, cmd).await?;
    Ok(Json(json!({ "tamam": true })))
}

async fn totp_remove(State(app): State<Arc<App>>, admin: Admin, Path(id): Path<String>, Json(req): Json<UserReq>) -> ApiResult {
    check_user(&req.kullanici)?;
    let cmd = Command::BacakonayKaldir { kullanici: req.kullanici.clone() };
    call(&app, &admin.name, &id, "bacakonay_kaldir", &req.kullanici, cmd).await?;
    Ok(Json(json!({ "tamam": true })))
}

#[derive(Deserialize)]
struct RenameReq {
    ad: String,
}

/// Bilgisayarın adını (hostname) makinede değiştirir; panelde de hemen görünür.
async fn rename(State(app): State<Arc<App>>, admin: Admin, Path(id): Path<String>, Json(req): Json<RenameReq>) -> ApiResult {
    check_id(&id)?;
    let new = req.ad.trim().to_string();
    if !uzy_proto::valid_hostname(&new) {
        return Err(bad("bilgisayar adı 1–63 karakter olmalı: İngilizce harf, rakam ve '-'; '-' ile başlayıp bitemez, Türkçe harf, boşluk ve nokta olmaz"));
    }
    let m = app.db.machines().into_iter().find(|m| m.id == id && !m.iptal).ok_or(bad("makine bulunamadı"))?;
    if m.politika.get("bilgisayar_adi").and_then(|v| v.as_bool()) != Some(true) {
        return Err(bad("bu makine ad değiştirmeyi desteklemiyor (eski ajan ya da yerel politika kapalı)"));
    }
    let detail = format!("{} → {new}", m.ad.chars().take(64).collect::<String>());
    call(&app, &admin.name, &id, "ad_degistir", &detail, Command::BilgisayarAdi { ad: new.clone() }).await?;
    app.db.rename(&id, &new);
    Ok(Json(json!({ "tamam": true, "ad": new })))
}

fn supports_network(app: &App, id: &str) -> Result<crate::db::Machine, ApiError> {
    let m = app.db.machines().into_iter().find(|m| m.id == id && !m.iptal).ok_or(bad("makine bulunamadı"))?;
    if m.politika.get("ag_ayari").and_then(|v| v.as_bool()) != Some(true) {
        return Err(bad("bu makine ağ ayarını desteklemiyor (eski ajan ya da yerel politika kapalı)"));
    }
    Ok(m)
}

/// Makinenin Ethernet / Wi-Fi bağlantıları ve IPv4 ayarları (salt okunur).
async fn network(State(app): State<Arc<App>>, _a: Admin, Path(id): Path<String>) -> ApiResult {
    check_id(&id)?;
    supports_network(&app, &id)?;
    match app.agents.call(&id, Command::AgBilgisi, CALL_TIMEOUT).await {
        Ok(Payload::Ag { baglantilar, son }) => Ok(Json(json!({ "baglantilar": baglantilar, "son": son }))),
        Ok(_) => Err(bad("beklenmeyen yanıt")),
        Err(e) => Err(ApiError(axum::http::StatusCode::BAD_GATEWAY, e)),
    }
}

#[derive(Deserialize)]
struct NetworkReq {
    uuid: String,
    /// Bağlantının adı (yalnız denetim kaydı için).
    #[serde(default)]
    ad: String,
    ipv4: Ipv4Ayar,
}

/// Bir bağlantıya statik IP ya da DHCP. Ajan önce yanıt verir, sonra uygular;
/// sunucuya ulaşamazsa kendisi geri alır (bkz. `uzy-ajan/src/ag.rs`).
async fn set_network(State(app): State<Arc<App>>, admin: Admin, Path(id): Path<String>, Json(req): Json<NetworkReq>) -> ApiResult {
    check_id(&id)?;
    req.ipv4.check().map_err(bad)?;
    if req.uuid.len() != 36 || !req.uuid.bytes().all(|b| b.is_ascii_hexdigit() || b == b'-') {
        return Err(bad("bağlantı kimliği geçersiz"));
    }
    supports_network(&app, &id)?;
    let name: String = req.ad.chars().filter(|c| !c.is_control()).take(64).collect();
    let detail = match &req.ipv4 {
        Ipv4Ayar::Dhcp => format!("{name}: DHCP"),
        Ipv4Ayar::Statik { adres, gecit, dns } => {
            format!("{name}: statik {adres}, ağ geçidi {}, DNS {}", if gecit.is_empty() { "—" } else { gecit }, if dns.is_empty() { "—".into() } else { dns.join(" ") })
        }
    };
    let cmd = Command::AgAyarla { uuid: req.uuid, ipv4: req.ipv4 };
    match call(&app, &admin.name, &id, "ag_ayari", &detail, cmd).await? {
        Payload::AgUygulaniyor { etkin } => Ok(Json(json!({ "tamam": true, "etkin": etkin, "geri_alma_sn": uzy_proto::AG_GERI_ALMA_SN }))),
        _ => Err(bad("beklenmeyen yanıt")),
    }
}

async fn revoke(State(app): State<Arc<App>>, admin: Admin, Path(id): Path<String>) -> ApiResult {
    check_id(&id)?;
    if !app.db.revoke(&id) {
        return Err(bad("makine bulunamadı"));
    }
    app.agents.disconnect(&id);
    gateway::forget_screens(&app, &id);
    app.db.kargu_unut(&id);
    app.db.audit(&admin.name, &id, "makine_iptal", "", "tamam");
    Ok(Json(json!({ "tamam": true })))
}

// ---- Kargu ------------------------------------------------------------------

#[derive(Deserialize)]
struct KarguFilter {
    makine: Option<String>,
    onem: Option<String>,
    adet: Option<i64>,
}

async fn kargu_events(State(app): State<Arc<App>>, _a: Admin, Query(f): Query<KarguFilter>) -> ApiResult {
    let machine = f.makine.filter(|m| !m.is_empty());
    if let Some(m) = &machine {
        check_id(m)?;
    }
    let rank = f
        .onem
        .as_deref()
        .and_then(|o| crate::db::KARGU_ONEM.iter().position(|k| *k == o))
        .unwrap_or(0) as i64;
    let rows = app.db.kargu_olaylar(machine.as_deref(), rank, f.adet.unwrap_or(200).clamp(1, 1000));
    Ok(Json(json!(rows)))
}

/// Critical/high events per machine in the last 24 h (for the cards).
async fn kargu_summary(State(app): State<Arc<App>>, _a: Admin) -> ApiResult {
    let m: serde_json::Map<String, serde_json::Value> =
        app.db.kargu_ozet().into_iter().map(|(id, n)| (id, json!(n))).collect();
    Ok(Json(serde_json::Value::Object(m)))
}

/// Kargu commands go only to a machine whose Kargu reported client mode: an
/// older agent would drop the connection on an unknown command.
fn kargu_ready(app: &App, id: &str) -> Result<(), ApiError> {
    check_id(id)?;
    match app.db.kargu(id) {
        None => Err(bad("bu makinede Kargu yok ya da ajan Kargu desteği olmayan eski bir sürüm")),
        Some(k) if !k.client() => Err(bad("bu makinede Kargu bağımsız çalışıyor; yerel yönetici 'Olayları sunucuya gönder'i açmalı")),
        Some(_) => Ok(()),
    }
}

async fn kargu_query(State(app): State<Arc<App>>, _a: Admin, Path((id, sorgu)): Path<(String, String)>) -> ApiResult {
    if !uzy_proto::KARGU_QUERIES.contains(&sorgu.as_str()) {
        return Err(bad("bilinmeyen sorgu"));
    }
    kargu_ready(&app, &id)?;
    // Read-only: not audited per call.
    match app.agents.call(&id, Command::KarguSorgu { sorgu }, CALL_TIMEOUT).await {
        Ok(Payload::Kargu { veri }) => Ok(Json(veri)),
        Ok(_) => Err(bad("beklenmeyen yanıt")),
        Err(e) => Err(ApiError(axum::http::StatusCode::BAD_GATEWAY, e)),
    }
}

#[derive(Deserialize)]
struct KarguActionReq {
    eylem: String,
    hedef: String,
}

async fn kargu_action(State(app): State<Arc<App>>, admin: Admin, Path(id): Path<String>, Json(req): Json<KarguActionReq>) -> ApiResult {
    if !uzy_proto::KARGU_ACTIONS.contains(&req.eylem.as_str()) {
        return Err(bad("bu eylem sunucudan istenemez"));
    }
    if req.hedef.is_empty() || req.hedef.len() > 4096 || req.hedef.chars().any(char::is_control) {
        return Err(bad("geçersiz hedef"));
    }
    kargu_ready(&app, &id)?;
    let detail: String = format!("{} {}", req.eylem, req.hedef).chars().take(300).collect();
    let cmd = Command::KarguEylem { eylem: req.eylem, hedef: req.hedef };
    match call(&app, &admin.name, &id, "kargu_eylem", &detail, cmd).await? {
        Payload::Kargu { veri } => Ok(Json(json!({ "mesaj": veri.get("mesaj").cloned().unwrap_or_default() }))),
        _ => Err(bad("beklenmeyen yanıt")),
    }
}

// ---- Turan giriş PIN'leri (filo) ----------------------------------------------

/// PIN'ler, makinelerdeki durum ve filo genelinde son PIN girişleri.
async fn pins(State(app): State<Arc<App>>, _a: Admin) -> ApiResult {
    let liste: Vec<_> = app
        .db
        .pins()
        .into_iter()
        .map(|k| {
            let son = app.db.pin_girisleri(Some(&k.id), 1).into_iter().next();
            json!({
                "id": k.id, "ad": k.ad, "kullanici": k.kullanici,
                "olusturma": k.olusturma, "degisiklik": k.degisiklik,
                "son_kullanim": son.map(|g| json!({ "zaman": g.zaman, "makine": g.makine_ad })),
            })
        })
        .collect();
    let makineler: Vec<_> = app
        .db
        .machines()
        .into_iter()
        .filter(|m| !m.iptal)
        .map(|m| {
            json!({
                "id": m.id, "ad": m.ad, "cevrimici": app.agents.online(&m.id),
                "destek": crate::pins::supported(&app, &m.id),
                "esitleme": app.db.pin_sync(&m.id),
            })
        })
        .collect();
    Ok(Json(json!({ "liste": liste, "makineler": makineler, "gecmis": app.db.pin_girisleri(None, 200) })))
}

fn check_pin_id(id: &str) -> Result<(), ApiError> {
    if id.len() == 16 && id.bytes().all(|b| b.is_ascii_hexdigit()) {
        Ok(())
    } else {
        Err(bad("geçersiz PIN kimliği"))
    }
}

#[derive(Deserialize)]
struct PinReq {
    #[serde(default)]
    id: Option<String>,
    ad: String,
    kullanici: String,
    #[serde(default)]
    pin: Option<String>,
}

/// Değişiklik kaydedilir, sonra çevrimiçi makinelere dağıtılır (yanıt
/// dağıtımı beklemez; durum PIN listesinde görünür).
async fn pin_save(State(app): State<Arc<App>>, admin: Admin, Json(req): Json<PinReq>) -> ApiResult {
    check_user(&req.kullanici)?;
    let pin_id = req.id.filter(|i| !i.is_empty());
    if let Some(i) = &pin_id {
        check_pin_id(i)?;
    }
    let ad = req.ad.trim().to_string();
    if !uzy_proto::valid_teacher_name(&ad) {
        return Err(bad("öğretmen adı 1–64 karakter olmalı"));
    }
    let pin = req.pin.filter(|p| !p.is_empty()).map(zeroize::Zeroizing::new);
    if let Some(p) = &pin {
        if !uzy_proto::valid_pin(p) {
            return Err(bad("PIN 6–8 rakam olmalı"));
        }
    }
    let all = app.db.pins();
    let old = match &pin_id {
        Some(i) => Some(all.iter().find(|k| &k.id == i).cloned().ok_or(bad("PIN bulunamadı (silinmiş olabilir)"))?),
        None => None,
    };
    if old.is_none() && pin.is_none() {
        return Err(bad("yeni öğretmen için PIN gerekli"));
    }
    if old.is_none() && all.len() >= uzy_proto::PIN_MAX_ENTRIES {
        return Err(bad(format!("filoda en çok {} giriş PIN'i olabilir", uzy_proto::PIN_MAX_ENTRIES)));
    }
    let others: Vec<_> = all.iter().filter(|k| Some(&k.id) != pin_id.as_ref() && k.kullanici == req.kullanici).cloned().collect();
    if others.iter().any(|k| k.ad == ad) {
        return Err(bad(format!("{} hesabında \"{ad}\" adlı bir PIN zaten var", req.kullanici)));
    }
    // PIN değişmeden hesap değişirse de yeni hesaptakilerle çakışmamalı.
    let ozet = match (&pin, &old) {
        (Some(p), _) => {
            let p = p.clone();
            let others = others.clone();
            // Özetleme ve karşılaştırma CPU işi (100 000 tur): çalışanı tıkamasın.
            tokio::task::spawn_blocking(move || {
                if others.iter().any(|k| crate::pins::verify(&k.ozet, &p)) {
                    Err("bu PIN bu hesapta başka bir öğretmende kullanılıyor; başka bir PIN seçin")
                } else {
                    Ok(crate::pins::hash_pin(&p))
                }
            })
            .await
            .map_err(|e| bad(e.to_string()))?
            .map_err(bad)?
        }
        (None, Some(o)) => {
            if o.kullanici != req.kullanici && others.iter().any(|k| k.ozet == o.ozet) {
                return Err(bad("bu PIN yeni hesapta başka bir öğretmende kullanılıyor"));
            }
            o.ozet.clone()
        }
        (None, None) => unreachable!(),
    };
    let t = crate::db::now() as u64;
    let k = uzy_proto::PinKaydi {
        id: pin_id.clone().unwrap_or_else(crate::pins::new_id),
        ad: ad.clone(),
        kullanici: req.kullanici.clone(),
        ozet,
        olusturma: old.as_ref().map(|o| o.olusturma).unwrap_or(t),
        degisiklik: t,
    };
    app.db.pin_put(&k).map_err(bad)?;
    // Denetim kaydına PIN değil, yalnız kim/hangi hesap ve PIN'in değişip değişmediği.
    let (action, detail) = match &old {
        None => ("pin_ekle", format!("{ad} → {}", req.kullanici)),
        Some(_) => ("pin_degistir", format!("{ad} → {}{}", req.kullanici, if pin.is_some() { " (yeni PIN)" } else { "" })),
    };
    app.db.audit(&admin.name, "filo", action, &detail.chars().take(200).collect::<String>(), "tamam");
    let a = app.clone();
    tokio::spawn(async move { crate::pins::push_all(&a).await });
    Ok(Json(json!({ "tamam": true, "id": k.id })))
}

#[derive(Deserialize)]
struct PinRemoveReq {
    id: String,
}

async fn pin_remove(State(app): State<Arc<App>>, admin: Admin, Json(req): Json<PinRemoveReq>) -> ApiResult {
    check_pin_id(&req.id)?;
    let ad = app.db.pins().into_iter().find(|k| k.id == req.id).map(|k| format!("{} → {}", k.ad, k.kullanici));
    let Some(ad) = ad else { return Err(bad("PIN bulunamadı (silinmiş olabilir)")) };
    app.db.pin_delete(&req.id);
    app.db.audit(&admin.name, "filo", "pin_sil", &ad, "tamam");
    let a = app.clone();
    tokio::spawn(async move { crate::pins::push_all(&a).await });
    Ok(Json(json!({ "tamam": true })))
}

/// Elle "şimdi eşitle": dağıtımın bitmesini bekler.
async fn pin_sync_now(State(app): State<Arc<App>>, _a: Admin) -> ApiResult {
    crate::pins::push_all(&app).await;
    Ok(Json(json!({ "tamam": true })))
}
