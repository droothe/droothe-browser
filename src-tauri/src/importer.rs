use crate::SerializableCookie;
use aes_gcm::{
    aead::{Aead, KeyInit},
    Aes256Gcm, Nonce,
};
use base64::{engine::general_purpose::STANDARD as BASE64, Engine as _};
use rusqlite::{Connection, OpenFlags};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

static TEMP_COUNTER: AtomicU64 = AtomicU64::new(1);
const CHROMIUM_EPOCH_OFFSET_SECS: i64 = 11_644_473_600;
const MAX_HISTORY_ITEMS: usize = 500;

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AvailableData {
    pub bookmarks: bool,
    pub cookies: bool,
    pub passwords: bool,
    pub history: bool,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DetectedBrowser {
    pub id: String,
    pub browser_name: String,
    pub browser_kind: String,
    pub profile_name: String,
    pub profile_path: String,
    pub user_data_path: String,
    pub available: AvailableData,
}

#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportRequest {
    pub profile_path: String,
    pub user_data_path: String,
    pub browser_name: String,
    pub browser_kind: String,
    pub profile_name: String,
    pub import_bookmarks: bool,
    pub import_cookies: bool,
    pub import_passwords: bool,
    pub import_history: bool,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportedBookmark {
    pub id: String,
    pub title: String,
    pub url: String,
    pub folder: String,
    pub added_at: Option<i64>,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportedPassword {
    pub id: String,
    pub origin_url: String,
    pub username: String,
    pub password: String,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportedHistoryItem {
    pub url: String,
    pub title: String,
    pub visit_count: i64,
    pub last_visit_at: Option<i64>,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportOutcome {
    pub browser_name: String,
    pub profile_name: String,
    pub bookmarks: Vec<ImportedBookmark>,
    pub passwords: Vec<ImportedPassword>,
    pub history: Vec<ImportedHistoryItem>,
    pub cookies: Vec<SerializableCookie>,
    pub cookies_app_bound: usize,
    pub passwords_app_bound: usize,
    pub warnings: Vec<String>,
}

enum DecryptError {
    AppBound,
    Failed,
}

struct TempDbFile {
    main_path: PathBuf,
    wal_path: PathBuf,
    shm_path: PathBuf,
}

impl TempDbFile {
    fn copy_from(source: &Path) -> Result<Self, String> {
        let id = TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
        let prefix = format!("droothe_import_{}_{}", std::process::id(), id);
        let temp_dir = std::env::temp_dir();
        let main_path = temp_dir.join(format!("{prefix}.db"));
        let wal_path = temp_dir.join(format!("{prefix}.db-wal"));
        let shm_path = temp_dir.join(format!("{prefix}.db-shm"));

        fs::copy(source, &main_path).map_err(|error| {
            format!(
                "Veritabanı kopyalanamadı (tarayıcı açık ve dosyayı kilitliyor olabilir): {error}"
            )
        })?;

        for (suffix, dest) in [("-wal", &wal_path), ("-shm", &shm_path)] {
            let mut sidecar = source.as_os_str().to_os_string();
            sidecar.push(suffix);
            let sidecar_path = PathBuf::from(sidecar);
            if sidecar_path.exists() {
                let _ = fs::copy(sidecar_path, dest);
            }
        }

        Ok(Self {
            main_path,
            wal_path,
            shm_path,
        })
    }

    fn open_readonly(&self) -> Result<Connection, String> {
        Connection::open_with_flags(
            &self.main_path,
            OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
        )
        .map_err(|error| format!("SQLite veritabanı açılamadı: {error}"))
    }
}

impl Drop for TempDbFile {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.main_path);
        let _ = fs::remove_file(&self.wal_path);
        let _ = fs::remove_file(&self.shm_path);
    }
}

#[cfg(target_os = "windows")]
fn dpapi_decrypt(encrypted: &[u8]) -> Result<Vec<u8>, String> {
    use windows::Win32::Foundation::{LocalFree, HLOCAL};
    use windows::Win32::Security::Cryptography::{CryptUnprotectData, CRYPT_INTEGER_BLOB};

    if encrypted.is_empty() {
        return Ok(Vec::new());
    }

    let mut input = CRYPT_INTEGER_BLOB {
        cbData: encrypted.len() as u32,
        pbData: encrypted.as_ptr() as *mut u8,
    };
    let mut output = CRYPT_INTEGER_BLOB::default();

    unsafe {
        CryptUnprotectData(&mut input, None, None, None, None, 0, &mut output)
            .map_err(|error| format!("DPAPI şifre çözme hatası: {error}"))?;
        let slice = std::slice::from_raw_parts(output.pbData, output.cbData as usize);
        let decrypted = slice.to_vec();
        let _ = LocalFree(Some(HLOCAL(output.pbData as *mut core::ffi::c_void)));
        Ok(decrypted)
    }
}

#[cfg(not(target_os = "windows"))]
fn dpapi_decrypt(_encrypted: &[u8]) -> Result<Vec<u8>, String> {
    Err("DPAPI yalnızca Windows üzerinde desteklenir.".into())
}

fn read_chromium_master_key(user_data_dir: &Path) -> Result<Vec<u8>, String> {
    let local_state_path = user_data_dir.join("Local State");
    let raw = fs::read_to_string(&local_state_path)
        .map_err(|error| format!("Local State okunamadı: {error}"))?;
    let json: Value = serde_json::from_str(&raw)
        .map_err(|error| format!("Local State ayrıştırılamadı: {error}"))?;

    let encrypted_key_b64 = json
        .get("os_crypt")
        .and_then(|v| v.get("encrypted_key"))
        .and_then(|v| v.as_str())
        .ok_or_else(|| "Local State içinde os_crypt.encrypted_key bulunamadı.".to_string())?;

    let decoded = BASE64
        .decode(encrypted_key_b64)
        .map_err(|error| format!("Master key base64 çözülemedi: {error}"))?;

    let stripped = decoded
        .strip_prefix(b"DPAPI")
        .ok_or_else(|| "Beklenmeyen master key formatı (DPAPI öneki yok).".to_string())?;

    dpapi_decrypt(stripped)
}

fn decrypt_chromium_value(
    encrypted: &[u8],
    master_key: Option<&[u8]>,
) -> Result<Vec<u8>, DecryptError> {
    if encrypted.is_empty() {
        return Ok(Vec::new());
    }

    if encrypted.starts_with(b"v20") {
        return Err(DecryptError::AppBound);
    }

    if encrypted.starts_with(b"v10") || encrypted.starts_with(b"v11") {
        let key = master_key.ok_or(DecryptError::Failed)?;
        if encrypted.len() < 3 + 12 + 16 {
            return Err(DecryptError::Failed);
        }
        let cipher = Aes256Gcm::new_from_slice(key).map_err(|_| DecryptError::Failed)?;
        let nonce = Nonce::from_slice(&encrypted[3..15]);
        return cipher
            .decrypt(nonce, &encrypted[15..])
            .map_err(|_| DecryptError::Failed);
    }

    dpapi_decrypt(encrypted).map_err(|_| DecryptError::Failed)
}

fn chromium_time_to_unix(micros: i64) -> Option<i64> {
    if micros <= 0 {
        return None;
    }
    let unix = (micros / 1_000_000) - CHROMIUM_EPOCH_OFFSET_SECS;
    if unix > 0 {
        Some(unix)
    } else {
        None
    }
}

fn chromium_cookie_path(profile_dir: &Path) -> Option<PathBuf> {
    let network_cookies = profile_dir.join("Network").join("Cookies");
    if network_cookies.is_file() {
        return Some(network_cookies);
    }
    let legacy_cookies = profile_dir.join("Cookies");
    if legacy_cookies.is_file() {
        return Some(legacy_cookies);
    }
    None
}

fn read_chromium_profile_names(user_data_dir: &Path) -> HashMap<String, String> {
    let mut names = HashMap::new();
    let Ok(raw) = fs::read_to_string(user_data_dir.join("Local State")) else {
        return names;
    };
    let Ok(json) = serde_json::from_str::<Value>(&raw) else {
        return names;
    };
    let Some(info_cache) = json
        .get("profile")
        .and_then(|v| v.get("info_cache"))
        .and_then(|v| v.as_object())
    else {
        return names;
    };
    for (dir_name, meta) in info_cache {
        if let Some(display_name) = meta.get("name").and_then(|v| v.as_str()) {
            names.insert(dir_name.clone(), display_name.to_string());
        }
    }
    names
}

fn chromium_available(profile_dir: &Path) -> AvailableData {
    AvailableData {
        bookmarks: profile_dir.join("Bookmarks").is_file(),
        cookies: chromium_cookie_path(profile_dir).is_some(),
        passwords: profile_dir.join("Login Data").is_file(),
        history: profile_dir.join("History").is_file(),
    }
}

fn has_any_data(avail: &AvailableData) -> bool {
    avail.bookmarks || avail.cookies || avail.passwords || avail.history
}

fn detect_chromium_browsers(
    local_app_data: &Path,
    roaming_app_data: &Path,
) -> Vec<DetectedBrowser> {
    let specs: &[(&str, &str, PathBuf, bool)] = &[
        (
            "chrome",
            "Google Chrome",
            local_app_data
                .join("Google")
                .join("Chrome")
                .join("User Data"),
            false,
        ),
        (
            "edge",
            "Microsoft Edge",
            local_app_data
                .join("Microsoft")
                .join("Edge")
                .join("User Data"),
            false,
        ),
        (
            "brave",
            "Brave",
            local_app_data
                .join("BraveSoftware")
                .join("Brave-Browser")
                .join("User Data"),
            false,
        ),
        (
            "vivaldi",
            "Vivaldi",
            local_app_data.join("Vivaldi").join("User Data"),
            false,
        ),
        (
            "opera",
            "Opera",
            roaming_app_data.join("Opera Software").join("Opera Stable"),
            true,
        ),
        (
            "opera_gx",
            "Opera GX",
            roaming_app_data
                .join("Opera Software")
                .join("Opera GX Stable"),
            true,
        ),
    ];

    let mut detected = Vec::new();

    for (slug, browser_name, user_data_dir, single_profile_root) in specs {
        if !user_data_dir.is_dir() {
            continue;
        }

        if *single_profile_root {
            let available = chromium_available(user_data_dir);
            if has_any_data(&available) {
                detected.push(DetectedBrowser {
                    id: format!("{slug}:Default"),
                    browser_name: (*browser_name).to_string(),
                    browser_kind: "chromium".to_string(),
                    profile_name: "Varsayılan".to_string(),
                    profile_path: user_data_dir.to_string_lossy().to_string(),
                    user_data_path: user_data_dir.to_string_lossy().to_string(),
                    available,
                });
            }
            continue;
        }

        let display_names = read_chromium_profile_names(user_data_dir);
        let Ok(entries) = fs::read_dir(user_data_dir) else {
            continue;
        };

        let mut profile_dirs: Vec<PathBuf> = entries
            .filter_map(|entry| entry.ok().map(|e| e.path()))
            .filter(|path| {
                if !path.is_dir() {
                    return false;
                }
                let name = path
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or_default();
                name == "Default" || name.starts_with("Profile ")
            })
            .collect();
        profile_dirs.sort();

        for profile_dir in profile_dirs {
            let available = chromium_available(&profile_dir);
            if !has_any_data(&available) {
                continue;
            }
            let dir_name = profile_dir
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("Default")
                .to_string();
            let profile_name = display_names
                .get(&dir_name)
                .cloned()
                .unwrap_or_else(|| dir_name.clone());

            detected.push(DetectedBrowser {
                id: format!("{slug}:{dir_name}"),
                browser_name: (*browser_name).to_string(),
                browser_kind: "chromium".to_string(),
                profile_name,
                profile_path: profile_dir.to_string_lossy().to_string(),
                user_data_path: user_data_dir.to_string_lossy().to_string(),
                available,
            });
        }
    }

    detected
}

fn detect_firefox_browsers(roaming_app_data: &Path) -> Vec<DetectedBrowser> {
    let profiles_root = roaming_app_data
        .join("Mozilla")
        .join("Firefox")
        .join("Profiles");
    if !profiles_root.is_dir() {
        return Vec::new();
    }

    let Ok(entries) = fs::read_dir(&profiles_root) else {
        return Vec::new();
    };

    let mut detected = Vec::new();
    let mut dirs: Vec<PathBuf> = entries
        .filter_map(|entry| entry.ok().map(|e| e.path()))
        .filter(|path| path.is_dir())
        .collect();
    dirs.sort();

    for profile_dir in dirs {
        let places_exists = profile_dir.join("places.sqlite").is_file();
        let cookies_exists = profile_dir.join("cookies.sqlite").is_file();
        let available = AvailableData {
            bookmarks: places_exists,
            cookies: cookies_exists,
            passwords: false,
            history: places_exists,
        };
        if !has_any_data(&available) {
            continue;
        }
        let dir_name = profile_dir
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("default")
            .to_string();
        let display_name = dir_name
            .split_once('.')
            .map(|(_, suffix)| suffix.to_string())
            .unwrap_or_else(|| dir_name.clone());

        detected.push(DetectedBrowser {
            id: format!("firefox:{dir_name}"),
            browser_name: "Mozilla Firefox".to_string(),
            browser_kind: "firefox".to_string(),
            profile_name: display_name,
            profile_path: profile_dir.to_string_lossy().to_string(),
            user_data_path: profiles_root.to_string_lossy().to_string(),
            available,
        });
    }

    detected
}

pub fn detect_browsers() -> Vec<DetectedBrowser> {
    let local_app_data = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_default();
    let roaming_app_data = std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .unwrap_or_default();

    let mut all = Vec::new();
    if !local_app_data.as_os_str().is_empty() || !roaming_app_data.as_os_str().is_empty() {
        all.extend(detect_chromium_browsers(&local_app_data, &roaming_app_data));
    }
    if !roaming_app_data.as_os_str().is_empty() {
        all.extend(detect_firefox_browsers(&roaming_app_data));
    }
    all
}

fn collect_chromium_bookmark_node(node: &Value, folder: &str, out: &mut Vec<ImportedBookmark>) {
    let node_type = node.get("type").and_then(|v| v.as_str()).unwrap_or("");
    let title = node
        .get("name")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();

    if node_type == "url" {
        if let Some(url) = node.get("url").and_then(|v| v.as_str()) {
            if url.starts_with("http://") || url.starts_with("https://") {
                let added_at = node
                    .get("date_added")
                    .and_then(|v| v.as_str())
                    .and_then(|s| s.parse::<i64>().ok())
                    .and_then(chromium_time_to_unix);
                let id = format!("bm-{}", out.len() + 1);
                out.push(ImportedBookmark {
                    id,
                    title: if title.is_empty() {
                        url.to_string()
                    } else {
                        title
                    },
                    url: url.to_string(),
                    folder: folder.to_string(),
                    added_at,
                });
            }
        }
        return;
    }

    if let Some(children) = node.get("children").and_then(|v| v.as_array()) {
        let next_folder = if folder.is_empty() {
            title
        } else if title.is_empty() {
            folder.to_string()
        } else {
            format!("{folder} / {title}")
        };
        for child in children {
            collect_chromium_bookmark_node(child, &next_folder, out);
        }
    }
}

fn import_chromium_bookmarks(profile_dir: &Path) -> Result<Vec<ImportedBookmark>, String> {
    let path = profile_dir.join("Bookmarks");
    let raw = fs::read_to_string(&path)
        .map_err(|error| format!("Yer imleri dosyası okunamadı: {error}"))?;
    let json: Value = serde_json::from_str(&raw)
        .map_err(|error| format!("Yer imleri JSON ayrıştırılamadı: {error}"))?;

    let mut bookmarks = Vec::new();
    if let Some(roots) = json.get("roots").and_then(|v| v.as_object()) {
        for (root_key, root_label) in [
            ("bookmark_bar", "Yer İşaretleri Çubuğu"),
            ("other", "Diğer Yer İşaretleri"),
            ("synced", "Mobil / Eşitlenen"),
        ] {
            if let Some(root_node) = roots.get(root_key) {
                if let Some(children) = root_node.get("children").and_then(|v| v.as_array()) {
                    for child in children {
                        collect_chromium_bookmark_node(child, root_label, &mut bookmarks);
                    }
                }
            }
        }
    }
    Ok(bookmarks)
}

fn import_chromium_cookies(
    profile_dir: &Path,
    master_key: Option<&[u8]>,
) -> Result<(Vec<SerializableCookie>, usize), String> {
    let Some(cookie_db) = chromium_cookie_path(profile_dir) else {
        return Err("Çerez veritabanı bulunamadı.".into());
    };
    let temp = TempDbFile::copy_from(&cookie_db)?;
    let conn = temp.open_readonly()?;

    let db_version: i64 = conn
        .query_row(
            "SELECT CAST(value AS INTEGER) FROM meta WHERE key = 'version'",
            [],
            |row| row.get(0),
        )
        .unwrap_or(0);

    let mut stmt = conn
        .prepare(
            "SELECT host_key, name, value, encrypted_value, path, expires_utc, is_secure, is_httponly, samesite FROM cookies",
        )
        .map_err(|error| format!("Çerez sorgusu hazırlanamadı: {error}"))?;

    let rows = stmt
        .query_map([], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, Vec<u8>>(3)?,
                row.get::<_, String>(4)?,
                row.get::<_, i64>(5)?,
                row.get::<_, i64>(6)?,
                row.get::<_, i64>(7)?,
                row.get::<_, i64>(8)?,
            ))
        })
        .map_err(|error| format!("Çerezler okunamadı: {error}"))?;

    let mut cookies = Vec::new();
    let mut app_bound_count = 0usize;

    for row_result in rows {
        let Ok((
            domain,
            name,
            plain_val,
            enc_val,
            path,
            expires_utc,
            is_secure,
            is_httponly,
            samesite,
        )) = row_result
        else {
            continue;
        };

        let value = if !plain_val.is_empty() {
            plain_val
        } else if !enc_val.is_empty() {
            match decrypt_chromium_value(&enc_val, master_key) {
                Ok(mut bytes) => {
                    // Chrome 130+ (db_version >= 24) prepends a 32-byte SHA-256 domain hash.
                    if db_version >= 24 && bytes.len() >= 32 {
                        bytes.drain(..32);
                    }
                    match String::from_utf8(bytes) {
                        Ok(s) => s,
                        Err(_) => continue,
                    }
                }
                Err(DecryptError::AppBound) => {
                    app_bound_count += 1;
                    continue;
                }
                Err(DecryptError::Failed) => continue,
            }
        } else {
            String::new()
        };

        if name.is_empty() || domain.is_empty() {
            continue;
        }

        let same_site = match samesite {
            2 => "Strict",
            1 => "Lax",
            _ => "None",
        }
        .to_string();

        cookies.push(SerializableCookie {
            name,
            value,
            domain,
            path: if path.is_empty() {
                "/".to_string()
            } else {
                path
            },
            secure: is_secure != 0,
            http_only: is_httponly != 0,
            same_site,
            expires: chromium_time_to_unix(expires_utc),
        });
    }

    Ok((cookies, app_bound_count))
}

fn import_chromium_passwords(
    profile_dir: &Path,
    master_key: Option<&[u8]>,
) -> Result<(Vec<ImportedPassword>, usize), String> {
    let login_db = profile_dir.join("Login Data");
    if !login_db.is_file() {
        return Err("Şifre veritabanı (Login Data) bulunamadı.".into());
    }
    let temp = TempDbFile::copy_from(&login_db)?;
    let conn = temp.open_readonly()?;

    let mut stmt = conn
        .prepare("SELECT origin_url, username_value, password_value FROM logins")
        .map_err(|error| format!("Şifre sorgusu hazırlanamadı: {error}"))?;

    let rows = stmt
        .query_map([], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, Vec<u8>>(2)?,
            ))
        })
        .map_err(|error| format!("Şifreler okunamadı: {error}"))?;

    let mut passwords = Vec::new();
    let mut app_bound_count = 0usize;

    for row_result in rows {
        let Ok((origin_url, username, enc_password)) = row_result else {
            continue;
        };
        if origin_url.is_empty() || enc_password.is_empty() {
            continue;
        }
        let password = match decrypt_chromium_value(&enc_password, master_key) {
            Ok(bytes) => match String::from_utf8(bytes) {
                Ok(s) if !s.is_empty() => s,
                _ => continue,
            },
            Err(DecryptError::AppBound) => {
                app_bound_count += 1;
                continue;
            }
            Err(DecryptError::Failed) => continue,
        };

        passwords.push(ImportedPassword {
            id: format!("pw-{}", passwords.len() + 1),
            origin_url,
            username,
            password,
        });
    }

    Ok((passwords, app_bound_count))
}

fn import_chromium_history(profile_dir: &Path) -> Result<Vec<ImportedHistoryItem>, String> {
    let history_db = profile_dir.join("History");
    if !history_db.is_file() {
        return Err("Geçmiş veritabanı (History) bulunamadı.".into());
    }
    let temp = TempDbFile::copy_from(&history_db)?;
    let conn = temp.open_readonly()?;

    let mut stmt = conn
        .prepare(
            "SELECT url, title, visit_count, last_visit_time FROM urls ORDER BY last_visit_time DESC LIMIT ?1",
        )
        .map_err(|error| format!("Geçmiş sorgusu hazırlanamadı: {error}"))?;

    let rows = stmt
        .query_map([MAX_HISTORY_ITEMS as i64], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, i64>(2)?,
                row.get::<_, i64>(3)?,
            ))
        })
        .map_err(|error| format!("Geçmiş okunamadı: {error}"))?;

    let mut items = Vec::new();
    for row_result in rows {
        let Ok((url, title, visit_count, last_visit_time)) = row_result else {
            continue;
        };
        if !(url.starts_with("http://") || url.starts_with("https://")) {
            continue;
        }
        items.push(ImportedHistoryItem {
            url: url.clone(),
            title: if title.is_empty() { url } else { title },
            visit_count,
            last_visit_at: chromium_time_to_unix(last_visit_time),
        });
    }

    Ok(items)
}

fn import_firefox_bookmarks(profile_dir: &Path) -> Result<Vec<ImportedBookmark>, String> {
    let places_db = profile_dir.join("places.sqlite");
    if !places_db.is_file() {
        return Err("Firefox places.sqlite bulunamadı.".into());
    }
    let temp = TempDbFile::copy_from(&places_db)?;
    let conn = temp.open_readonly()?;

    let mut stmt = conn
        .prepare(
            "SELECT COALESCE(b.title, p.title, p.url), p.url, COALESCE(parent.title, 'Firefox'), b.dateAdded
             FROM moz_bookmarks b
             JOIN moz_places p ON b.fk = p.id
             LEFT JOIN moz_bookmarks parent ON b.parent = parent.id
             WHERE b.type = 1 AND p.url LIKE 'http%'",
        )
        .map_err(|error| format!("Firefox yer imi sorgusu hazırlanamadı: {error}"))?;

    let rows = stmt
        .query_map([], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, Option<i64>>(3)?,
            ))
        })
        .map_err(|error| format!("Firefox yer imleri okunamadı: {error}"))?;

    let mut bookmarks = Vec::new();
    for row_result in rows {
        let Ok((title, url, folder, date_added)) = row_result else {
            continue;
        };
        bookmarks.push(ImportedBookmark {
            id: format!("bm-{}", bookmarks.len() + 1),
            title,
            url,
            folder: if folder.is_empty() {
                "Firefox".to_string()
            } else {
                folder
            },
            added_at: date_added.map(|us| us / 1_000_000),
        });
    }
    Ok(bookmarks)
}

fn import_firefox_history(profile_dir: &Path) -> Result<Vec<ImportedHistoryItem>, String> {
    let places_db = profile_dir.join("places.sqlite");
    if !places_db.is_file() {
        return Err("Firefox places.sqlite bulunamadı.".into());
    }
    let temp = TempDbFile::copy_from(&places_db)?;
    let conn = temp.open_readonly()?;

    let mut stmt = conn
        .prepare(
            "SELECT url, COALESCE(title, url), visit_count, last_visit_date
             FROM moz_places
             WHERE url LIKE 'http%' AND visit_count > 0
             ORDER BY last_visit_date DESC
             LIMIT ?1",
        )
        .map_err(|error| format!("Firefox geçmiş sorgusu hazırlanamadı: {error}"))?;

    let rows = stmt
        .query_map([MAX_HISTORY_ITEMS as i64], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, i64>(2)?,
                row.get::<_, Option<i64>>(3)?,
            ))
        })
        .map_err(|error| format!("Firefox geçmişi okunamadı: {error}"))?;

    let mut items = Vec::new();
    for row_result in rows {
        let Ok((url, title, visit_count, last_visit_date)) = row_result else {
            continue;
        };
        items.push(ImportedHistoryItem {
            url,
            title,
            visit_count,
            last_visit_at: last_visit_date.map(|us| us / 1_000_000),
        });
    }
    Ok(items)
}

fn import_firefox_cookies(profile_dir: &Path) -> Result<Vec<SerializableCookie>, String> {
    let cookies_db = profile_dir.join("cookies.sqlite");
    if !cookies_db.is_file() {
        return Err("Firefox cookies.sqlite bulunamadı.".into());
    }
    let temp = TempDbFile::copy_from(&cookies_db)?;
    let conn = temp.open_readonly()?;

    let mut stmt = conn
        .prepare(
            "SELECT host, name, value, path, expiry, isSecure, isHttpOnly, sameSite FROM moz_cookies",
        )
        .map_err(|error| format!("Firefox çerez sorgusu hazırlanamadı: {error}"))?;

    let rows = stmt
        .query_map([], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, String>(3)?,
                row.get::<_, i64>(4)?,
                row.get::<_, i64>(5)?,
                row.get::<_, i64>(6)?,
                row.get::<_, i64>(7)?,
            ))
        })
        .map_err(|error| format!("Firefox çerezleri okunamadı: {error}"))?;

    let mut cookies = Vec::new();
    for row_result in rows {
        let Ok((domain, name, value, path, expiry, is_secure, is_httponly, samesite)) = row_result
        else {
            continue;
        };
        if name.is_empty() || domain.is_empty() {
            continue;
        }
        let same_site = match samesite {
            2 => "Strict",
            1 => "Lax",
            _ => "None",
        }
        .to_string();
        cookies.push(SerializableCookie {
            name,
            value,
            domain,
            path: if path.is_empty() {
                "/".to_string()
            } else {
                path
            },
            secure: is_secure != 0,
            http_only: is_httponly != 0,
            same_site,
            expires: if expiry > 0 { Some(expiry) } else { None },
        });
    }
    Ok(cookies)
}

pub fn run_import(request: &ImportRequest) -> ImportOutcome {
    let profile_dir = PathBuf::from(&request.profile_path);
    let user_data_dir = PathBuf::from(&request.user_data_path);
    let mut warnings = Vec::new();
    let mut bookmarks = Vec::new();
    let mut passwords = Vec::new();
    let mut history = Vec::new();
    let mut cookies = Vec::new();
    let mut cookies_app_bound = 0usize;
    let mut passwords_app_bound = 0usize;

    if request.browser_kind == "firefox" {
        if request.import_bookmarks {
            match import_firefox_bookmarks(&profile_dir) {
                Ok(items) => bookmarks = items,
                Err(err) => warnings.push(err),
            }
        }
        if request.import_history {
            match import_firefox_history(&profile_dir) {
                Ok(items) => history = items,
                Err(err) => warnings.push(err),
            }
        }
        if request.import_cookies {
            match import_firefox_cookies(&profile_dir) {
                Ok(items) => cookies = items,
                Err(err) => warnings.push(err),
            }
        }
        if request.import_passwords {
            warnings.push(
                "Firefox şifreleri NSS/key4.db korumalı olduğu için şu an yalnızca yer imleri, çerezler ve geçmiş aktarılır.".to_string(),
            );
        }
    } else {
        let master_key = if request.import_cookies || request.import_passwords {
            match read_chromium_master_key(&user_data_dir) {
                Ok(key) => Some(key),
                Err(err) => {
                    warnings.push(format!("Ana şifreleme anahtarı okunamadı: {err}"));
                    None
                }
            }
        } else {
            None
        };

        if request.import_bookmarks {
            match import_chromium_bookmarks(&profile_dir) {
                Ok(items) => bookmarks = items,
                Err(err) => warnings.push(err),
            }
        }
        if request.import_cookies {
            match import_chromium_cookies(&profile_dir, master_key.as_deref()) {
                Ok((items, app_bound)) => {
                    cookies = items;
                    cookies_app_bound = app_bound;
                }
                Err(err) => warnings.push(err),
            }
        }
        if request.import_passwords {
            match import_chromium_passwords(&profile_dir, master_key.as_deref()) {
                Ok((items, app_bound)) => {
                    passwords = items;
                    passwords_app_bound = app_bound;
                }
                Err(err) => warnings.push(err),
            }
        }
        if request.import_history {
            match import_chromium_history(&profile_dir) {
                Ok(items) => history = items,
                Err(err) => warnings.push(err),
            }
        }
    }

    if cookies_app_bound > 0 {
        warnings.push(format!(
            "{cookies_app_bound} çerez Chrome App-Bound (v20) korumalı olduğu için atlandı."
        ));
    }
    if passwords_app_bound > 0 {
        warnings.push(format!(
            "{passwords_app_bound} şifre App-Bound (v20) korumalı olduğu için atlandı."
        ));
    }

    ImportOutcome {
        browser_name: request.browser_name.clone(),
        profile_name: request.profile_name.clone(),
        bookmarks,
        passwords,
        history,
        cookies,
        cookies_app_bound,
        passwords_app_bound,
        warnings,
    }
}
