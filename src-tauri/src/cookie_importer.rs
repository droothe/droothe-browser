use serde::Deserialize;
use std::io::{Read, Write};
use std::net::TcpListener;
use tauri::{Emitter, Manager};

#[derive(Deserialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct ChromeExtensionCookie {
    pub name: String,
    pub value: String,
    pub domain: String,
    pub path: String,
    pub secure: bool,
    pub http_only: bool,
    pub same_site: Option<String>,
    pub expiration_date: Option<f64>,
}

#[tauri::command]
pub fn start_cookie_receiver(app: tauri::AppHandle) -> Result<(), String> {
    std::thread::spawn(move || {
        let listener = match TcpListener::bind("127.0.0.1:48921") {
            Ok(l) => l,
            Err(e) => {
                // Port zaten bu oturumda açıldıysa sessizce devam et
                eprintln!("Cookie receiver port uyarısı: {e}");
                return;
            }
        };

        for stream in listener.incoming().flatten() {
            let mut stream = stream;
            let mut buffer = Vec::new();
            let mut temp = [0u8; 16384];
            let mut expected_total_len: Option<usize> = None;

            loop {
                match stream.read(&mut temp) {
                    Ok(0) => break,
                    Ok(n) => {
                        buffer.extend_from_slice(&temp[..n]);

                        if expected_total_len.is_none() {
                            let header_str = String::from_utf8_lossy(&buffer);
                            if let Some(header_end) = header_str.find("\r\n\r\n") {
                                let headers = &header_str[..header_end];
                                let content_length = headers
                                    .lines()
                                    .find_map(|line| {
                                        let (k, v) = line.split_once(':')?;
                                        if k.trim().eq_ignore_ascii_case("content-length") {
                                            v.trim().parse::<usize>().ok()
                                        } else {
                                            None
                                        }
                                    })
                                    .unwrap_or(0);
                                expected_total_len = Some(header_end + 4 + content_length);
                            }
                        }

                        if let Some(total) = expected_total_len {
                            if buffer.len() >= total {
                                break;
                            }
                        }
                    }
                    Err(_) => break,
                }
            }

            if buffer.is_empty() {
                continue;
            }

            let raw = String::from_utf8_lossy(&buffer);

            if raw.starts_with("OPTIONS") {
                let res = "HTTP/1.1 204 No Content\r\n\
                           Access-Control-Allow-Origin: *\r\n\
                           Access-Control-Allow-Methods: POST, OPTIONS\r\n\
                           Access-Control-Allow-Headers: Content-Type\r\n\
                           Access-Control-Allow-Private-Network: true\r\n\
                           Content-Length: 0\r\n\r\n";
                let _ = stream.write_all(res.as_bytes());
                continue;
            }

            if let Some(body) = raw.split("\r\n\r\n").nth(1) {
                if body.trim().is_empty() {
                    continue;
                }
                match serde_json::from_str::<Vec<ChromeExtensionCookie>>(body) {
                    Ok(cookies) => {
                        let count = apply_extension_cookies(&app, &cookies);
                        let res = "HTTP/1.1 200 OK\r\n\
                                   Access-Control-Allow-Origin: *\r\n\
                                   Access-Control-Allow-Private-Network: true\r\n\
                                   Content-Type: text/plain\r\n\
                                   Content-Length: 2\r\n\r\nOK";
                        let _ = stream.write_all(res.as_bytes());
                        let _ = app.emit("cookies-imported", count);
                        break;
                    }
                    Err(e) => {
                        let _ = app.emit(
                            "cookie-import-error",
                            format!("JSON ayrıştırma hatası: {e}"),
                        );
                    }
                }
            }
        }
    });

    Ok(())
}

fn apply_extension_cookies(app: &tauri::AppHandle, cookies: &[ChromeExtensionCookie]) -> usize {
    let Some(webview) = app.webviews().into_values().next() else {
        return 0;
    };

    let mut imported = 0usize;

    for item in cookies {
        if item.name.is_empty() || item.domain.is_empty() {
            continue;
        }

        let same_site = match item.same_site.as_deref() {
            Some("strict") | Some("Strict") => cookie::SameSite::Strict,
            Some("lax") | Some("Lax") => cookie::SameSite::Lax,
            _ => cookie::SameSite::None,
        };

        let mut builder = cookie::CookieBuilder::new(item.name.clone(), item.value.clone())
            .domain(item.domain.clone())
            .path(if item.path.is_empty() {
                "/".to_string()
            } else {
                item.path.clone()
            })
            .secure(item.secure)
            .http_only(item.http_only)
            .same_site(same_site);

        if let Some(exp) = item.expiration_date {
            if let Ok(datetime) = cookie::time::OffsetDateTime::from_unix_timestamp(exp as i64) {
                builder = builder.expires(cookie::Expiration::DateTime(datetime));
            }
        }

        if webview.set_cookie(builder.build()).is_ok() {
            imported += 1;
        }
    }

    imported
}
