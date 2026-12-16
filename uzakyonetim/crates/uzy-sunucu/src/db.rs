// SPDX-License-Identifier: GPL-3.0-or-later
//! SQLite store (`<veri>/uzakyonetim.db`, 0600).

use std::path::Path;
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;

pub fn now() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0)
}

pub struct Db(Mutex<Connection>);

pub struct Admin {
    pub name: String,
    pub password_hash: String,
    pub totp_b32: String,
    pub totp_last_step: Option<u64>,
}

#[derive(Serialize, Clone)]
pub struct Machine {
    pub id: String,
    pub ad: String,
    pub iptal: bool,
    pub kayit_zamani: i64,
    pub son_gorulme: i64,
    pub isletim_sistemi: String,
    pub ajan_surumu: String,
    pub politika: serde_json::Value,
    pub son_ekran: i64,
    pub son_ekran_oturum: Option<String>,
    /// The machine's Kargu as last reported (`None`: not installed/running).
    pub kargu: Option<uzy_proto::KarguInfo>,
}

/// One stored Kargu event, as the panel lists it.
#[derive(Serialize)]
pub struct KarguRow {
    pub no: i64,
    pub makine: String,
    pub makine_ad: String,
    pub zaman_ms: i64,
    pub onem: String,
    pub skor: i64,
    pub tur: String,
    pub baslik: String,
    pub ozne: String,
    pub kayit: serde_json::Value,
}

/// Kargu severities, lowest first (index = stored rank).
pub const KARGU_ONEM: [&str; 5] = ["bilgi", "düşük", "orta", "yüksek", "kritik"];
/// Kept per machine; older events are dropped.
const KARGU_PER_MACHINE: i64 = 5000;
const KARGU_KEEP_MS: i64 = 30 * 24 * 3600 * 1000;

#[derive(Serialize)]
pub struct AuditRow {
    pub zaman: i64,
    pub yonetici: String,
    pub makine: String,
    pub islem: String,
    pub ayrinti: String,
    pub sonuc: String,
}

const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS yoneticiler (
    ad TEXT PRIMARY KEY, parola_hash TEXT NOT NULL, totp_b32 TEXT NOT NULL,
    totp_son_adim INTEGER, olusturma INTEGER NOT NULL);
CREATE TABLE IF NOT EXISTS makineler (
    id TEXT PRIMARY KEY, ad TEXT NOT NULL, sertifika_fp TEXT NOT NULL UNIQUE,
    iptal INTEGER NOT NULL DEFAULT 0, kayit_zamani INTEGER NOT NULL,
    son_gorulme INTEGER NOT NULL DEFAULT 0, isletim_sistemi TEXT NOT NULL DEFAULT '',
    ajan_surumu TEXT NOT NULL DEFAULT '', politika TEXT NOT NULL DEFAULT '{}',
    son_ekran INTEGER NOT NULL DEFAULT 0, son_ekran_oturum TEXT);
CREATE TABLE IF NOT EXISTS jetonlar (
    hash TEXT PRIMARY KEY, son_gecerlilik INTEGER NOT NULL,
    kullanildi INTEGER NOT NULL DEFAULT 0, olusturan TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS denetim (
    id INTEGER PRIMARY KEY AUTOINCREMENT, zaman INTEGER NOT NULL, yonetici TEXT NOT NULL,
    makine TEXT NOT NULL, islem TEXT NOT NULL, ayrinti TEXT NOT NULL, sonuc TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS ayarlar (anahtar TEXT PRIMARY KEY, deger TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS kargu_olaylar (
    no INTEGER PRIMARY KEY AUTOINCREMENT, makine TEXT NOT NULL, olay_id INTEGER NOT NULL,
    zaman_ms INTEGER NOT NULL, onem INTEGER NOT NULL, skor INTEGER NOT NULL, tur TEXT NOT NULL,
    baslik TEXT NOT NULL, ozne TEXT NOT NULL, kayit TEXT NOT NULL,
    UNIQUE (makine, olay_id, zaman_ms));
CREATE INDEX IF NOT EXISTS kargu_zaman ON kargu_olaylar (zaman_ms);
CREATE TABLE IF NOT EXISTS giris_pinleri (
    id TEXT PRIMARY KEY, ad TEXT NOT NULL, kullanici TEXT NOT NULL, ozet TEXT NOT NULL,
    olusturma INTEGER NOT NULL, degisiklik INTEGER NOT NULL);
CREATE TABLE IF NOT EXISTS pin_girisleri (
    no INTEGER PRIMARY KEY AUTOINCREMENT, makine TEXT NOT NULL, zaman INTEGER NOT NULL,
    kullanici TEXT NOT NULL, pin TEXT NOT NULL, ad TEXT NOT NULL, sonuc TEXT NOT NULL,
    UNIQUE (makine, zaman, kullanici, pin, sonuc));
CREATE INDEX IF NOT EXISTS pin_girisleri_zaman ON pin_girisleri (zaman);
CREATE TABLE IF NOT EXISTS pin_esitleme (
    makine TEXT PRIMARY KEY, zaman INTEGER NOT NULL, uygulanan INTEGER NOT NULL,
    atlanan TEXT NOT NULL, hata TEXT);
";

/// PIN giriş kayıtları bu kadar gün / bu kadar satır tutulur.
const PIN_LOG_KEEP_SECS: i64 = 90 * 24 * 3600;
const PIN_LOG_MAX_ROWS: i64 = 50_000;

/// Filo genelinde bir PIN girişi (panel için).
#[derive(Serialize)]
pub struct PinGirisRow {
    pub zaman: i64,
    pub makine: String,
    pub makine_ad: String,
    pub kullanici: String,
    pub pin: String,
    pub ad: String,
    pub sonuc: String,
}

/// Bir makinedeki son eşitlemenin sonucu.
#[derive(Serialize, Clone)]
pub struct PinSync {
    pub zaman: i64,
    pub uygulanan: i64,
    pub atlanan: serde_json::Value,
    pub hata: Option<String>,
}

impl Db {
    pub fn open(path: &Path) -> Result<Db, String> {
        let existed = path.exists();
        let c = Connection::open(path).map_err(|e| e.to_string())?;
        if !existed {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600));
        }
        c.execute_batch("PRAGMA journal_mode=WAL; PRAGMA foreign_keys=ON;").map_err(|e| e.to_string())?;
        c.execute_batch(SCHEMA).map_err(|e| e.to_string())?;
        // Databases from before Kargu support.
        let has_kargu: bool = c
            .prepare("SELECT 1 FROM pragma_table_info('makineler') WHERE name='kargu'")
            .and_then(|mut st| st.exists([]))
            .map_err(|e| e.to_string())?;
        if !has_kargu {
            c.execute_batch("ALTER TABLE makineler ADD COLUMN kargu TEXT").map_err(|e| e.to_string())?;
        }
        Ok(Db(Mutex::new(c)))
    }

    fn c(&self) -> std::sync::MutexGuard<'_, Connection> {
        self.0.lock().unwrap()
    }

    // --- admins ---

    pub fn add_admin(&self, name: &str, hash: &str, totp_b32: &str) -> Result<(), String> {
        self.c()
            .execute(
                "INSERT INTO yoneticiler (ad, parola_hash, totp_b32, olusturma) VALUES (?1, ?2, ?3, ?4)
                 ON CONFLICT(ad) DO UPDATE SET parola_hash=?2, totp_b32=?3, totp_son_adim=NULL",
                params![name, hash, totp_b32, now()],
            )
            .map(|_| ())
            .map_err(|e| e.to_string())
    }

    pub fn admin(&self, name: &str) -> Option<Admin> {
        self.c()
            .query_row(
                "SELECT ad, parola_hash, totp_b32, totp_son_adim FROM yoneticiler WHERE ad=?1",
                params![name],
                |r| {
                    Ok(Admin {
                        name: r.get(0)?,
                        password_hash: r.get(1)?,
                        totp_b32: r.get(2)?,
                        totp_last_step: r.get::<_, Option<i64>>(3)?.map(|v| v as u64),
                    })
                },
            )
            .optional()
            .ok()
            .flatten()
    }

    /// Replaces a forgotten password; `false` if no such admin.
    pub fn set_admin_password(&self, name: &str, hash: &str) -> bool {
        self.c()
            .execute("UPDATE yoneticiler SET parola_hash=?2 WHERE ad=?1", params![name, hash])
            .is_ok_and(|n| n == 1)
    }

    pub fn set_admin_totp_step(&self, name: &str, step: u64) {
        let _ = self.c().execute("UPDATE yoneticiler SET totp_son_adim=?2 WHERE ad=?1", params![name, step as i64]);
    }

    pub fn admin_count(&self) -> i64 {
        self.c().query_row("SELECT COUNT(*) FROM yoneticiler", [], |r| r.get(0)).unwrap_or(0)
    }

    /// Unlike `add_admin`, never overwrites: one panel admin must not be able
    /// to replace another's password and TOTP secret.
    pub fn insert_admin(&self, name: &str, hash: &str, totp_b32: &str) -> Result<(), String> {
        let n = self
            .c()
            .execute(
                "INSERT OR IGNORE INTO yoneticiler (ad, parola_hash, totp_b32, olusturma) VALUES (?1, ?2, ?3, ?4)",
                params![name, hash, totp_b32, now()],
            )
            .map_err(|e| e.to_string())?;
        if n == 0 {
            return Err(format!("{name} zaten yönetici"));
        }
        Ok(())
    }

    /// `(name, created)` pairs, oldest first.
    pub fn admins(&self) -> Vec<(String, i64)> {
        let c = self.c();
        let Ok(mut st) = c.prepare("SELECT ad, olusturma FROM yoneticiler ORDER BY olusturma, ad") else {
            return Vec::new();
        };
        st.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
            .map(|rows| rows.filter_map(Result::ok).collect())
            .unwrap_or_default()
    }

    pub fn remove_admin(&self, name: &str) -> bool {
        self.c().execute("DELETE FROM yoneticiler WHERE ad=?1", params![name]).is_ok_and(|n| n > 0)
    }

    // --- join tokens (only the SHA-256 is stored) ---

    pub fn add_token(&self, hash: &str, ttl_secs: i64, by: &str) -> Result<(), String> {
        self.c()
            .execute(
                "INSERT INTO jetonlar (hash, son_gecerlilik, olusturan) VALUES (?1, ?2, ?3)",
                params![hash, now() + ttl_secs, by],
            )
            .map(|_| ())
            .map_err(|e| e.to_string())
    }

    /// Atomically consume a valid, unused, unexpired token.
    pub fn consume_token(&self, hash: &str) -> bool {
        self.c()
            .execute(
                "UPDATE jetonlar SET kullanildi=1 WHERE hash=?1 AND kullanildi=0 AND son_gecerlilik>?2",
                params![hash, now()],
            )
            .map(|n| n == 1)
            .unwrap_or(false)
    }

    // --- machines ---

    pub fn add_machine(&self, id: &str, name: &str, cert_fp: &str) -> Result<(), String> {
        self.c()
            .execute(
                "INSERT INTO makineler (id, ad, sertifika_fp, kayit_zamani) VALUES (?1, ?2, ?3, ?4)",
                params![id, name, cert_fp, now()],
            )
            .map(|_| ())
            .map_err(|e| e.to_string())
    }

    /// Re-enrollment of a known machine: its new certificate replaces the old
    /// one on the same record (history, name and id kept), so the panel shows
    /// one card per computer. False if the machine is gone or revoked.
    pub fn rekey_machine(&self, id: &str, name: &str, cert_fp: &str) -> Result<bool, String> {
        self.c()
            .execute("UPDATE makineler SET ad=?2, sertifika_fp=?3 WHERE id=?1 AND iptal=0", params![id, name, cert_fp])
            .map(|n| n == 1)
            .map_err(|e| e.to_string())
    }

    /// Machine id for an active (not revoked) client certificate.
    pub fn machine_by_cert(&self, fp: &str) -> Option<String> {
        self.c()
            .query_row("SELECT id FROM makineler WHERE sertifika_fp=?1 AND iptal=0", params![fp], |r| r.get(0))
            .optional()
            .ok()
            .flatten()
    }

    pub fn touch_machine(&self, id: &str, name: &str, os: &str, ver: &str, policy: &str) {
        let _ = self.c().execute(
            "UPDATE makineler SET son_gorulme=?2, ad=?3, isletim_sistemi=?4, ajan_surumu=?5, politika=?6 WHERE id=?1",
            params![id, now(), name, os, ver, policy],
        );
    }

    pub fn seen(&self, id: &str) {
        let _ = self.c().execute("UPDATE makineler SET son_gorulme=?2 WHERE id=?1", params![id, now()]);
    }

    pub fn set_screenshot(&self, id: &str, at: i64, session: Option<&str>) {
        let _ = self.c().execute(
            "UPDATE makineler SET son_ekran=?2, son_ekran_oturum=?3 WHERE id=?1",
            params![id, at, session],
        );
    }

    /// Whether `id` is a machine still in the fleet (known, not revoked).
    pub fn active(&self, id: &str) -> bool {
        self.c()
            .query_row("SELECT 1 FROM makineler WHERE id=?1 AND iptal=0", params![id], |_| Ok(()))
            .optional()
            .ok()
            .flatten()
            .is_some()
    }

    /// Ids of machines taken out of the fleet.
    pub fn revoked_ids(&self) -> Vec<String> {
        let c = self.c();
        let mut st = c.prepare("SELECT id FROM makineler WHERE iptal=1").unwrap();
        st.query_map([], |r| r.get(0)).unwrap().filter_map(Result::ok).collect()
    }

    pub fn rename(&self, id: &str, name: &str) {
        let _ = self.c().execute("UPDATE makineler SET ad=?2 WHERE id=?1", params![id, name]);
    }

    pub fn revoke(&self, id: &str) -> bool {
        self.c().execute("UPDATE makineler SET iptal=1 WHERE id=?1", params![id]).map(|n| n == 1).unwrap_or(false)
    }

    pub fn machines(&self) -> Vec<Machine> {
        let c = self.c();
        let mut st = c
            .prepare(
                "SELECT id, ad, iptal, kayit_zamani, son_gorulme, isletim_sistemi, ajan_surumu, politika,
                        son_ekran, son_ekran_oturum, kargu FROM makineler ORDER BY iptal, ad",
            )
            .unwrap();
        st.query_map([], |r| {
            Ok(Machine {
                id: r.get(0)?,
                ad: r.get(1)?,
                iptal: r.get::<_, i64>(2)? != 0,
                kayit_zamani: r.get(3)?,
                son_gorulme: r.get(4)?,
                isletim_sistemi: r.get(5)?,
                ajan_surumu: r.get(6)?,
                politika: serde_json::from_str(&r.get::<_, String>(7)?).unwrap_or_default(),
                son_ekran: r.get(8)?,
                son_ekran_oturum: r.get(9)?,
                kargu: r.get::<_, Option<String>>(10)?.and_then(|k| serde_json::from_str(&k).ok()),
            })
        })
        .map(|rows| rows.filter_map(Result::ok).collect())
        .unwrap_or_default()
    }

    // --- Kargu ---

    pub fn set_kargu(&self, id: &str, info: Option<&uzy_proto::KarguInfo>) {
        let v = info.map(|i| serde_json::to_string(i).unwrap_or_default());
        let _ = self.c().execute("UPDATE makineler SET kargu=?2 WHERE id=?1", params![id, v]);
    }

    pub fn kargu(&self, id: &str) -> Option<uzy_proto::KarguInfo> {
        self.c()
            .query_row("SELECT kargu FROM makineler WHERE id=?1 AND iptal=0", params![id], |r| r.get::<_, Option<String>>(0))
            .optional()
            .ok()
            .flatten()
            .flatten()
            .and_then(|k| serde_json::from_str(&k).ok())
    }

    /// Stores valid records from `id` (re-sent ones update the stored copy:
    /// an AI re-assessment arrives as `guncelleme` with the same event).
    /// Returns how many were accepted.
    pub fn kargu_ekle(&self, id: &str, list: &[serde_json::Value]) -> usize {
        let now_ms = now() * 1000;
        let mut c = self.c();
        let Ok(tx) = c.transaction() else { return 0 };
        let mut n = 0;
        for rec in list {
            let Some(r) = kargu_check(rec, now_ms) else { continue };
            let ok = tx.execute(
                "INSERT INTO kargu_olaylar (makine, olay_id, zaman_ms, onem, skor, tur, baslik, ozne, kayit)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)
                 ON CONFLICT (makine, olay_id, zaman_ms) DO UPDATE SET onem=?4, skor=?5, baslik=?7, kayit=?9",
                params![id, r.0, r.1, r.2, r.3, r.4, r.5, r.6, rec.to_string()],
            );
            n += ok.is_ok() as usize;
        }
        let _ = tx.execute(
            "DELETE FROM kargu_olaylar WHERE makine=?1 AND (zaman_ms < ?2 OR no NOT IN
               (SELECT no FROM kargu_olaylar WHERE makine=?1 ORDER BY zaman_ms DESC LIMIT ?3))",
            params![id, now_ms - KARGU_KEEP_MS, KARGU_PER_MACHINE],
        );
        if tx.commit().is_err() {
            return 0;
        }
        n
    }

    /// Newest first. `machine`: only that one; `min_rank`: index in [`KARGU_ONEM`].
    pub fn kargu_olaylar(&self, machine: Option<&str>, min_rank: i64, limit: i64) -> Vec<KarguRow> {
        let c = self.c();
        let Ok(mut st) = c.prepare(
            "SELECT k.no, k.makine, m.ad, k.zaman_ms, k.onem, k.skor, k.tur, k.baslik, k.ozne, k.kayit
             FROM kargu_olaylar k JOIN makineler m ON m.id = k.makine
             WHERE m.iptal = 0 AND k.onem >= ?1 AND (?2 IS NULL OR k.makine = ?2)
             ORDER BY k.zaman_ms DESC, k.no DESC LIMIT ?3",
        ) else {
            return Vec::new();
        };
        st.query_map(params![min_rank, machine, limit], |r| {
            Ok(KarguRow {
                no: r.get(0)?,
                makine: r.get(1)?,
                makine_ad: r.get(2)?,
                zaman_ms: r.get(3)?,
                onem: KARGU_ONEM.get(r.get::<_, i64>(4)? as usize).unwrap_or(&"bilgi").to_string(),
                skor: r.get(5)?,
                tur: r.get(6)?,
                baslik: r.get(7)?,
                ozne: r.get(8)?,
                kayit: serde_json::from_str(&r.get::<_, String>(9)?).unwrap_or_default(),
            })
        })
        .map(|rows| rows.filter_map(Result::ok).collect())
        .unwrap_or_default()
    }

    /// Per machine: (id, critical+high in the last 24 h).
    pub fn kargu_ozet(&self) -> Vec<(String, i64)> {
        let c = self.c();
        let Ok(mut st) = c.prepare("SELECT makine, COUNT(*) FROM kargu_olaylar WHERE onem >= 3 AND zaman_ms >= ?1 GROUP BY makine")
        else {
            return Vec::new();
        };
        st.query_map(params![(now() - 86400) * 1000], |r| Ok((r.get(0)?, r.get(1)?)))
            .map(|rows| rows.filter_map(Result::ok).collect())
            .unwrap_or_default()
    }

    /// A machine leaving the fleet takes its Kargu history with it.
    // --- giriş PIN'leri ---

    pub fn pins(&self) -> Vec<uzy_proto::PinKaydi> {
        let c = self.c();
        let Ok(mut st) = c.prepare("SELECT id, ad, kullanici, ozet, olusturma, degisiklik FROM giris_pinleri ORDER BY ad")
        else {
            return Vec::new();
        };
        st.query_map([], |r| {
            Ok(uzy_proto::PinKaydi {
                id: r.get(0)?,
                ad: r.get(1)?,
                kullanici: r.get(2)?,
                ozet: r.get(3)?,
                olusturma: r.get::<_, i64>(4)? as u64,
                degisiklik: r.get::<_, i64>(5)? as u64,
            })
        })
        .map(|it| it.filter_map(Result::ok).collect())
        .unwrap_or_default()
    }

    pub fn pin_put(&self, k: &uzy_proto::PinKaydi) -> Result<(), String> {
        self.c()
            .execute(
                "INSERT INTO giris_pinleri (id, ad, kullanici, ozet, olusturma, degisiklik) VALUES (?1, ?2, ?3, ?4, ?5, ?6)
                 ON CONFLICT(id) DO UPDATE SET ad=?2, kullanici=?3, ozet=?4, degisiklik=?6",
                params![k.id, k.ad, k.kullanici, k.ozet, k.olusturma as i64, k.degisiklik as i64],
            )
            .map(|_| ())
            .map_err(|e| e.to_string())
    }

    pub fn pin_delete(&self, id: &str) -> bool {
        self.c().execute("DELETE FROM giris_pinleri WHERE id=?1", params![id]).map(|n| n == 1).unwrap_or(false)
    }

    pub fn pin_girisleri_ekle(&self, machine: &str, list: &[uzy_proto::PinGiris]) {
        let now = now();
        let mut c = self.c();
        let Ok(tx) = c.transaction() else { return };
        for g in list {
            // Geleceğe ya da çok eskiye tarihlenmiş satırlar (bozuk saat) alınmaz.
            let z = g.zaman as i64;
            if z > now + 3600 || z < now - PIN_LOG_KEEP_SECS {
                continue;
            }
            let _ = tx.execute(
                "INSERT OR IGNORE INTO pin_girisleri (makine, zaman, kullanici, pin, ad, sonuc) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                params![machine, z, g.kullanici, g.pin, g.ad, g.sonuc],
            );
        }
        let _ = tx.execute(
            "DELETE FROM pin_girisleri WHERE zaman < ?1 OR no NOT IN
               (SELECT no FROM pin_girisleri ORDER BY zaman DESC, no DESC LIMIT ?2)",
            params![now - PIN_LOG_KEEP_SECS, PIN_LOG_MAX_ROWS],
        );
        let _ = tx.commit();
    }

    /// Bu makineden gelmiş en yeni PIN girişi (ajanın iletime başlayacağı yer).
    pub fn pin_imleci(&self, machine: &str) -> Option<u64> {
        self.c()
            .query_row("SELECT MAX(zaman) FROM pin_girisleri WHERE makine=?1", params![machine], |r| r.get::<_, Option<i64>>(0))
            .ok()
            .flatten()
            .map(|z| z as u64)
    }

    /// Yeniden eskiye; `pin`: yalnız o PIN'in başarılı girişleri.
    pub fn pin_girisleri(&self, pin: Option<&str>, limit: i64) -> Vec<PinGirisRow> {
        let c = self.c();
        let Ok(mut st) = c.prepare(
            "SELECT g.zaman, g.makine, COALESCE(m.ad, g.makine), g.kullanici, g.pin, g.ad, g.sonuc
             FROM pin_girisleri g LEFT JOIN makineler m ON m.id = g.makine
             WHERE (?1 IS NULL OR (g.pin = ?1 AND g.sonuc = 'basarili'))
             ORDER BY g.zaman DESC, g.no DESC LIMIT ?2",
        ) else {
            return Vec::new();
        };
        st.query_map(params![pin, limit], |r| {
            Ok(PinGirisRow {
                zaman: r.get(0)?,
                makine: r.get(1)?,
                makine_ad: r.get(2)?,
                kullanici: r.get(3)?,
                pin: r.get(4)?,
                ad: r.get(5)?,
                sonuc: r.get(6)?,
            })
        })
        .map(|it| it.filter_map(Result::ok).collect())
        .unwrap_or_default()
    }

    pub fn pin_sync_set(&self, machine: &str, uygulanan: i64, atlanan: &serde_json::Value, hata: Option<&str>) {
        let _ = self.c().execute(
            "INSERT INTO pin_esitleme (makine, zaman, uygulanan, atlanan, hata) VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT(makine) DO UPDATE SET zaman=?2, uygulanan=?3, atlanan=?4, hata=?5",
            params![machine, now(), uygulanan, atlanan.to_string(), hata],
        );
    }

    pub fn pin_sync(&self, machine: &str) -> Option<PinSync> {
        self.c()
            .query_row(
                "SELECT zaman, uygulanan, atlanan, hata FROM pin_esitleme WHERE makine=?1",
                params![machine],
                |r| {
                    Ok(PinSync {
                        zaman: r.get(0)?,
                        uygulanan: r.get(1)?,
                        atlanan: serde_json::from_str(&r.get::<_, String>(2)?).unwrap_or_default(),
                        hata: r.get(3)?,
                    })
                },
            )
            .optional()
            .ok()
            .flatten()
    }

    pub fn kargu_unut(&self, id: &str) {
        let _ = self.c().execute("DELETE FROM kargu_olaylar WHERE makine=?1", params![id]);
        let _ = self.c().execute("DELETE FROM pin_esitleme WHERE makine=?1", params![id]);
        let _ = self.c().execute("UPDATE makineler SET kargu=NULL WHERE id=?1", params![id]);
    }

    // --- audit ---

    pub fn audit(&self, admin: &str, machine: &str, action: &str, detail: &str, result: &str) {
        let _ = self.c().execute(
            "INSERT INTO denetim (zaman, yonetici, makine, islem, ayrinti, sonuc) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![now(), admin, machine, action, detail, result],
        );
    }

    pub fn audit_log(&self, limit: i64) -> Vec<AuditRow> {
        let c = self.c();
        let mut st = c
            .prepare(
                "SELECT d.zaman, d.yonetici, COALESCE(m.ad, d.makine), d.islem, d.ayrinti, d.sonuc
                 FROM denetim d LEFT JOIN makineler m ON m.id = d.makine ORDER BY d.id DESC LIMIT ?1",
            )
            .unwrap();
        st.query_map(params![limit], |r| {
            Ok(AuditRow {
                zaman: r.get(0)?,
                yonetici: r.get(1)?,
                makine: r.get(2)?,
                islem: r.get(3)?,
                ayrinti: r.get(4)?,
                sonuc: r.get(5)?,
            })
        })
        .map(|rows| rows.filter_map(Result::ok).collect())
        .unwrap_or_default()
    }

    // --- settings ---

    pub fn setting(&self, key: &str) -> Option<String> {
        self.c()
            .query_row("SELECT deger FROM ayarlar WHERE anahtar=?1", params![key], |r| r.get(0))
            .optional()
            .ok()
            .flatten()
    }

    pub fn set_setting(&self, key: &str, value: &str) {
        let _ = self.c().execute(
            "INSERT INTO ayarlar (anahtar, deger) VALUES (?1, ?2) ON CONFLICT(anahtar) DO UPDATE SET deger=?2",
            params![key, value],
        );
    }

    pub fn screenshot_interval(&self) -> u32 {
        self.setting("ekran_araligi_sn").and_then(|v| v.parse().ok()).unwrap_or(60)
    }
}

fn short(v: Option<&serde_json::Value>, max: usize) -> String {
    v.and_then(|v| v.as_str()).unwrap_or("").chars().filter(|c| !c.is_control()).take(max).collect()
}

/// `(olay_id, zaman_ms, onem rank, skor, tur, baslik, ozne)` of a well-formed
/// record, `None` otherwise.
#[allow(clippy::type_complexity)]
fn kargu_check(rec: &serde_json::Value, now_ms: i64) -> Option<(i64, i64, i64, i64, String, String, String)> {
    if !matches!(rec.get("tur").and_then(|t| t.as_str()), Some("olay" | "guncelleme")) {
        return None;
    }
    if rec.to_string().len() > uzy_proto::KARGU_RECORD_MAX {
        return None;
    }
    let o = rec.get("olay")?;
    let d = rec.get("degerlendirme")?;
    let id = i64::try_from(o.get("id")?.as_u64()?).ok()?;
    // A machine's clock may run ahead; never let it pin an event to the top.
    let at = i64::try_from(o.get("zaman_ms")?.as_u64()?).ok()?.min(now_ms + 60_000);
    let onem = d.get("onem")?.as_str()?;
    let rank = KARGU_ONEM.iter().position(|k| *k == onem)? as i64;
    let skor = d.get("skor")?.as_u64()?.min(100) as i64;
    let tur = short(o.get("tur"), 48);
    if tur.is_empty() {
        return None;
    }
    // The assessment's summary reads better than the raw title when present.
    let mut baslik = short(d.get("ozet"), 300);
    if baslik.is_empty() {
        baslik = short(o.get("baslik"), 300);
    }
    Some((id, at, rank, skor, tur, baslik, short(o.get("ozne"), 300)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tokens_are_single_use_and_expire() {
        let dir = tempfile::tempdir().unwrap();
        let db = Db::open(&dir.path().join("t.db")).unwrap();
        db.add_token("h1", 60, "admin").unwrap();
        assert!(db.consume_token("h1"));
        assert!(!db.consume_token("h1"), "ikinci kullanım reddedilmeli");
        db.add_token("h2", -1, "admin").unwrap();
        assert!(!db.consume_token("h2"), "süresi dolmuş jeton reddedilmeli");
        assert!(!db.consume_token("yok"));
    }

    fn kayit(id: u64, onem: &str, ozet: &str) -> serde_json::Value {
        serde_json::json!({"tur": "olay", "olay": {"id": id, "zaman_ms": now() * 1000, "tur": "ters_kabuk",
            "ozne": "pid 5", "baslik": "b"}, "degerlendirme": {"onem": onem, "skor": 90, "ozet": ozet}})
    }

    #[test]
    fn kargu_events_are_validated_deduplicated_and_forgotten() {
        let dir = tempfile::tempdir().unwrap();
        let db = Db::open(&dir.path().join("t.db")).unwrap();
        db.add_machine("m1", "lab-01", "fp1").unwrap();
        let bad = [
            serde_json::json!({"tur": "durum"}),
            kayit(2, "felaket", "x"),
            serde_json::json!({"tur": "olay", "olay": {"id": 3}}),
        ];
        assert_eq!(db.kargu_ekle("m1", &bad), 0);
        assert_eq!(db.kargu_ekle("m1", &[kayit(1, "yüksek", "ilk")]), 1);
        // Same event re-sent (backfill, or the AI's re-assessment): one row, updated.
        let mut again = kayit(1, "kritik", "YZ: ters kabuk");
        again["tur"] = "guncelleme".into();
        assert_eq!(db.kargu_ekle("m1", &[again]), 1);
        let rows = db.kargu_olaylar(None, 0, 10);
        assert_eq!(rows.len(), 1);
        assert_eq!((rows[0].onem.as_str(), rows[0].baslik.as_str()), ("kritik", "YZ: ters kabuk"));
        assert!(db.kargu_olaylar(Some("m1"), 4, 10).len() == 1 && db.kargu_olaylar(None, 4, 10).len() == 1);
        assert_eq!(db.kargu_ozet(), vec![("m1".to_string(), 1)]);
        // Older than the retention window: dropped on the next batch.
        let mut old = kayit(9, "orta", "eski");
        old["olay"]["zaman_ms"] = 1_000.into();
        db.kargu_ekle("m1", &[old]);
        assert_eq!(db.kargu_olaylar(None, 0, 10).len(), 1);
        db.kargu_unut("m1");
        assert!(db.kargu_olaylar(None, 0, 10).is_empty());
    }

    #[test]
    fn revoked_machine_has_no_identity() {
        let dir = tempfile::tempdir().unwrap();
        let db = Db::open(&dir.path().join("t.db")).unwrap();
        db.add_machine("m1", "lab-01", "fp1").unwrap();
        assert_eq!(db.machine_by_cert("fp1").as_deref(), Some("m1"));
        assert!(db.revoke("m1"));
        assert!(db.machine_by_cert("fp1").is_none());
        assert!(!db.rekey_machine("m1", "lab-01", "fp2").unwrap(), "iptal edilen makine yeniden anahtarlanmamalı");
        assert!(!db.active("m1"));
        assert_eq!(db.revoked_ids(), vec!["m1".to_string()]);
    }

    #[test]
    fn rekey_keeps_the_record_and_drops_the_old_certificate() {
        let dir = tempfile::tempdir().unwrap();
        let db = Db::open(&dir.path().join("t.db")).unwrap();
        db.add_machine("m1", "lab-01", "fp1").unwrap();
        assert!(db.rekey_machine("m1", "lab-01b", "fp2").unwrap());
        assert!(db.machine_by_cert("fp1").is_none());
        assert_eq!(db.machine_by_cert("fp2").as_deref(), Some("m1"));
        assert_eq!(db.machines().len(), 1);
    }
}
