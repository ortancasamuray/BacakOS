//! Text chat for Yazıt (and other OpenAI-compatible clients):
//! `POST /v1/chat/completions` and `GET /v1/models`.
//!
//! Only text messages are passed on to llama-server; `stream` is forced off
//! and `max_tokens` is capped. Like `/sor`, nothing is written to disk or to
//! the log except sizes and timings.

use serde_json::{json, Value};

/// Builds the request for llama-server from the client's body, or an error
/// message for the client.
pub fn istek_hazirla(govde: &[u8], en_cok: u32) -> Result<Value, String> {
    let v: Value = serde_json::from_slice(govde).map_err(|_| "Gövde JSON değil.".to_string())?;
    let mesajlar = v["messages"].as_array().filter(|m| !m.is_empty()).ok_or("messages boş ya da yok.")?;
    let mut temiz = Vec::with_capacity(mesajlar.len());
    for m in mesajlar {
        let rol = m["role"].as_str().unwrap_or("");
        if !matches!(rol, "system" | "user" | "assistant") {
            return Err(format!("Bilinmeyen rol: {rol}"));
        }
        let icerik = m["content"].as_str().ok_or("Yalnız metin mesajları kabul edilir.")?;
        temiz.push(json!({"role": rol, "content": icerik}));
    }
    let istenen = v["max_tokens"].as_u64().unwrap_or(en_cok as u64);
    let mut cikti = json!({
        "messages": temiz,
        "max_tokens": istenen.clamp(1, en_cok as u64),
        "temperature": v["temperature"].as_f64().unwrap_or(0.4).clamp(0.0, 1.5),
        "stream": false,
    });
    if v["response_format"]["type"].as_str() == Some("json_object") {
        cikti["response_format"] = json!({"type": "json_object"});
    }
    Ok(cikti)
}

/// OpenAI-style error body.
pub fn hata(mesaj: &str) -> String {
    json!({"error": {"message": mesaj}}).to_string()
}

/// `/v1/models`: the loaded model's file name without extension.
pub fn modeller(model_yolu: &str) -> String {
    let ad = std::path::Path::new(model_yolu).file_stem().and_then(|s| s.to_str()).unwrap_or("yzsunucu");
    json!({"object": "list", "data": [{"id": ad, "object": "model", "owned_by": "okul"}]}).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn istek_suzulur() {
        let g = br#"{"model":"x","stream":true,"max_tokens":99999,"temperature":9,
            "response_format":{"type":"json_object"},
            "messages":[{"role":"system","content":"s"},{"role":"user","content":"merhaba","extra":1}]}"#;
        let v = istek_hazirla(g, 3000).unwrap();
        assert_eq!(v["max_tokens"], 3000);
        assert_eq!(v["stream"], false);
        assert_eq!(v["temperature"], 1.5);
        assert_eq!(v["messages"][1], json!({"role": "user", "content": "merhaba"}));
        assert!(v.get("model").is_none());
        assert_eq!(v["response_format"]["type"], "json_object");
    }

    #[test]
    fn gecersiz_istek_reddedilir() {
        assert!(istek_hazirla(b"{}", 10).is_err());
        assert!(istek_hazirla(br#"{"messages":[{"role":"tool","content":"x"}]}"#, 10).is_err());
        assert!(istek_hazirla(br#"{"messages":[{"role":"user","content":[{"type":"image_url"}]}]}"#, 10).is_err());
        assert!(istek_hazirla(b"yok", 10).is_err());
    }

    #[test]
    fn model_adi() {
        assert!(modeller("/var/lib/m/Qwen3VL-8B-Q4.gguf").contains("\"Qwen3VL-8B-Q4\""));
    }
}
