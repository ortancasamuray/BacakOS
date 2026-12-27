// SPDX-License-Identifier: GPL-3.0-or-later
//! Panel language: `/dil.js` carries the catalog of the browser's language,
//! or of the one picked in the panel (`uzy_dil` cookie).

use axum::http::{header, HeaderMap};
use axum::response::{IntoResponse, Response};
use serde_json::json;

use crate::diller::KATALOGLAR;

/// The language picked in the panel; `""` follows the browser.
fn picked(headers: &HeaderMap) -> &'static str {
    headers
        .get_all(header::COOKIE)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|v| v.split(';'))
        .find_map(|kv| kv.trim().strip_prefix("uzy_dil="))
        .and_then(|k| bacak_dil::DILLER.iter().find(|(d, _)| *d == k))
        .map_or("", |(d, _)| d)
}

/// First supported language of `Accept-Language` (browsers list them in
/// order of preference); Turkish without the header, English for the rest.
fn browser(headers: &HeaderMap) -> &'static str {
    let Some(list) = headers.get(header::ACCEPT_LANGUAGE).and_then(|v| v.to_str().ok()) else { return "tr" };
    list.split(',')
        .filter_map(|l| {
            let l = l.split(';').next()?.trim().to_ascii_lowercase();
            let code = match l.split('-').next()? {
                "zh" if ["tw", "hk", "mo", "hant"].iter().any(|r| l.contains(r)) => "zh_TW",
                "zh" => "zh_CN",
                other => other,
            };
            bacak_dil::DILLER.iter().find(|(d, _)| *d == code).map(|(d, _)| *d)
        })
        .next()
        .unwrap_or("en")
}

fn script(headers: &HeaderMap) -> String {
    let picked = picked(headers);
    let code = if picked.is_empty() { browser(headers) } else { picked };
    let catalog = KATALOGLAR.iter().find(|(k, _)| *k == code).map(|(_, po)| bacak_dil::po_oku(po)).unwrap_or_default();
    let v = json!({ "kod": code, "secili": picked, "diller": bacak_dil::DILLER, "katalog": catalog });
    format!("\"use strict\";\nconst DIL = {v};\n")
}

pub async fn dil_js(headers: HeaderMap) -> Response {
    ([(header::CONTENT_TYPE, "text/javascript; charset=utf-8")], script(&headers)).into_response()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn headers(accept: &str, cookie: &str) -> HeaderMap {
        let mut h = HeaderMap::new();
        if !accept.is_empty() {
            h.insert(header::ACCEPT_LANGUAGE, accept.parse().unwrap());
        }
        h.insert(header::COOKIE, cookie.parse().unwrap());
        h
    }

    #[test]
    fn language_of_the_request() {
        assert_eq!(browser(&headers("", "")), "tr");
        assert_eq!(browser(&headers("de-AT,de;q=0.9,en;q=0.8", "")), "de");
        assert_eq!(browser(&headers("ja,fr;q=0.5", "")), "fr");
        assert_eq!(browser(&headers("ja", "")), "en");
        assert_eq!(browser(&headers("zh-Hant-HK,zh;q=0.9", "")), "zh_TW");
        assert_eq!(picked(&headers("de", "a=b; uzy_dil=ru")), "ru");
        assert_eq!(picked(&headers("de", "uzy_dil=</script>")), "");
        assert!(script(&headers("de", "uzy_dil=ru")).contains(r#""kod":"ru""#));
    }
}
