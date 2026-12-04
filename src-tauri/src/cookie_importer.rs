use serde::Deserialize;
use std::io::{Read, Write};
use std::net::TcpListener;
use tauri::{Emitter, Manager};

#[derive(Deserialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct ImportedCookie {
    pub name: String,
    pub value: String,
    pub domain: String,
    pub path: String,
    pub secure: bool,
    pub http_only: bool,
}

#[tauri::command]
pub fn start_cookie_receiver(app: tauri::AppHandle) -> Result<(), String> {
    std::thread::spawn(move || {
        let listener = match TcpListener::bind("127.0.0.1:48921") {
            Ok(l) => l,
            Err(e) => {
                let _ = app.emit("cookie-import-error", e.to_string());
                return;
            }
        };

        for stream in listener.incoming().flatten() {
            let mut stream = stream;
            let mut buffer = Vec::new();
            let mut temp = [0u8; 8192];

            loop {
                match stream.read(&mut temp) {
                    Ok(0) => break,
                    Ok(n) => {
                        buffer.extend_from_slice(&temp[..n]);
                        if n < temp.len() {
                            break;
                        }
                    }
                    Err(_) => break,
                }
            }

            let raw = String::from_utf8_lossy(&buffer);

            if raw.starts_with("OPTIONS") {
                let res = "HTTP/1.1 204 No Content\r\n\
                           Access-Control-Allow-Origin: *\r\n\
                           Access-Control-Allow-Methods: POST, OPTIONS\r\n\
                           Access-Control-Allow-Headers: Content-Type\r\n\r\n";
                let _ = stream.write_all(res.as_bytes());
                continue;
            }

            if let Some(body) = raw.split("\r\n\r\n").nth(1) {
                if let Ok(cookies) = serde_json::from_str::<Vec<ImportedCookie>>(body) {
                    let count = apply_cookies_to_webview(&app, &cookies);
                    let res = "HTTP/1.1 200 OK\r\n\
                               Access-Control-Allow-Origin: *\r\n\
                               Content-Length: 2\r\n\r\nOK";
                    let _ = stream.write_all(res.as_bytes());
                    let _ = app.emit("cookies-imported", count);
                    break;
                }
            }
        }
    });

    Ok(())
}

fn apply_cookies_to_webview(app: &tauri::AppHandle, cookies: &[ImportedCookie]) -> usize {
    let mut imported = 0;

    // Droothe Browser'daki mevcut tüm webview'lara çerezleri uygula (aynı WebView2 UserDataFolder'ı paylaştıkları için biri bile yeterli)
    if let Some(webview) = app.webviews().values().next() {
        for c in cookies {
            let clean_domain = c.domain.trim_start_matches('.');
            if clean_domain.is_empty() {
                continue;
            }

            let mut cookie = tauri::webview::Cookie::new(c.name.clone(), c.value.clone());
            cookie.set_domain(clean_domain.to_string());
            cookie.set_path(if c.path.is_empty() { "/".to_string() } else { c.path.clone() });
            cookie.set_secure(c.secure);
            cookie.set_http_only(c.http_only);

            if webview.set_cookie(cookie).is_ok() {
                imported += 1;
            }
        }
    }

    imported
}