use std::{
    collections::HashMap,
    fs,
    io::Write,
    os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt, PermissionsExt},
    path::Path,
};

use serde::Deserialize;
use serde_json::{Map, Value};

#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
const STORE_ID_FILE: &str = "store-id";
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
const FALLBACK_USER_AGENT: &str = "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/17.6 Safari/605.1.15";

#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
#[derive(Debug, Deserialize)]
pub struct RawPayload {
    pub page: String,
    pub cookies: Vec<RawCookie>,
}

#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
#[derive(Debug, Deserialize)]
pub struct RawCookie {
    pub name: String,
    pub value: String,
    pub domain: String,
    pub path: String,
    #[serde(default)]
    pub expired: bool,
}

#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
#[derive(Debug, Deserialize)]
struct RawPage {
    #[serde(default)]
    logged_in: Option<bool>,
    #[serde(default)]
    visitor: String,
    #[serde(default)]
    account: String,
    #[serde(default)]
    page_id: String,
    #[serde(default)]
    user_agent: String,
}

#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn current_uid() -> u32 {
    unsafe extern "C" {
        fn getuid() -> u32;
    }
    // SAFETY: POSIX getuid() has no preconditions and always returns the calling process's UID.
    unsafe { getuid() }
}

/// Returns domain specificity rank if a cookie applies to `https://music.youtube.com/`.
/// Higher rank wins when both host-specific and parent-domain cookies share a name.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub fn cookie_matches_music(domain: &str, path: &str) -> Option<u8> {
    if !path.is_empty() && path != "/" {
        return None;
    }
    match domain.to_ascii_lowercase().as_str() {
        "music.youtube.com" | ".music.youtube.com" => Some(2),
        "youtube.com" | ".youtube.com" => Some(1),
        _ => None,
    }
}

#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn valid_cookie_name(name: &str) -> bool {
    !name.is_empty()
        && name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'-')
}

#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn valid_cookie_value(value: &str) -> bool {
    !value
        .bytes()
        .any(|byte| matches!(byte, b';' | b'\r' | b'\n' | b'\0'))
}

#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn valid_header_value(value: &str) -> bool {
    !value.is_empty()
        && !value
            .bytes()
            .any(|byte| matches!(byte, b'\r' | b'\n' | b'\0'))
}

#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn valid_digits(value: &str, max_len: usize) -> bool {
    (1..=max_len).contains(&value.len()) && value.bytes().all(|byte| byte.is_ascii_digit())
}

#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn valid_visitor(value: &str) -> bool {
    (1..=512).contains(&value.len())
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-' | b'=' | b'%'))
}

/// Converts raw WKWebView page config and cookies into the same validated session JSON
/// expected by `scripts/youtube_bridge.py` (mirroring `scripts/youtube_login.py`).
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub fn build_session_config(payload: &RawPayload) -> Option<Value> {
    let page: RawPage = serde_json::from_str(&payload.page).ok()?;
    if page.logged_in == Some(false) {
        return None;
    }

    let mut ranked: Vec<(u8, usize, &str, &str)> = payload
        .cookies
        .iter()
        .enumerate()
        .filter_map(|(index, cookie)| {
            if cookie.expired {
                return None;
            }
            let rank = cookie_matches_music(&cookie.domain, &cookie.path)?;
            if !valid_cookie_name(&cookie.name) || !valid_cookie_value(&cookie.value) {
                return None;
            }
            Some((rank, index, cookie.name.as_str(), cookie.value.as_str()))
        })
        .collect();

    // Sort most-specific domain first while preserving original order within each rank.
    ranked.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));

    let mut seen = HashMap::new();
    let mut ordered = Vec::new();
    for (_, _, name, value) in ranked {
        if seen.insert(name, value).is_none() {
            ordered.push((name, value));
        }
    }

    if !seen
        .get("__Secure-3PAPISID")
        .is_some_and(|value| !value.is_empty())
    {
        return None;
    }

    let cookie_header = ordered
        .into_iter()
        .map(|(key, value)| format!("{key}={value}"))
        .collect::<Vec<_>>()
        .join("; ");

    let user_agent = if valid_header_value(&page.user_agent) {
        page.user_agent
    } else {
        FALLBACK_USER_AGENT.to_owned()
    };

    let mut data = Map::new();
    data.insert("cookie".into(), Value::String(cookie_header));
    data.insert("user-agent".into(), Value::String(user_agent));
    data.insert(
        "x-goog-authuser".into(),
        Value::String(if valid_digits(&page.account, 3) {
            page.account
        } else {
            "0".into()
        }),
    );
    if valid_visitor(&page.visitor) {
        data.insert("x-goog-visitor-id".into(), Value::String(page.visitor));
    }
    if valid_digits(&page.page_id, 40) {
        data.insert("youtube-page-id".into(), Value::String(page.page_id));
    }

    Some(Value::Object(data))
}

#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub fn is_valid_uuid(value: &str) -> bool {
    let bytes = value.as_bytes();
    if bytes.len() != 36 {
        return false;
    }
    for (index, &byte) in bytes.iter().enumerate() {
        if matches!(index, 8 | 13 | 18 | 23) {
            if byte != b'-' {
                return false;
            }
        } else if !byte.is_ascii_hexdigit() {
            return false;
        }
    }
    true
}

#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn format_uuid_v4(mut bytes: [u8; 16]) -> String {
    bytes[6] = (bytes[6] & 0x0f) | 0x40;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    let hex = |byte: u8| format!("{byte:02X}");
    format!(
        "{}{}{}{}-{}{}-{}{}-{}{}-{}{}{}{}{}{}",
        hex(bytes[0]),
        hex(bytes[1]),
        hex(bytes[2]),
        hex(bytes[3]),
        hex(bytes[4]),
        hex(bytes[5]),
        hex(bytes[6]),
        hex(bytes[7]),
        hex(bytes[8]),
        hex(bytes[9]),
        hex(bytes[10]),
        hex(bytes[11]),
        hex(bytes[12]),
        hex(bytes[13]),
        hex(bytes[14]),
        hex(bytes[15]),
    )
}

#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn generate_uuid_v4() -> String {
    let mut bytes = [0u8; 16];
    for byte in &mut bytes {
        *byte = fastrand::u8(..);
    }
    format_uuid_v4(bytes)
}

#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub fn read_store_id(profile: &Path) -> Option<String> {
    let path = profile.join(STORE_ID_FILE);
    let meta = fs::symlink_metadata(&path).ok()?;
    if meta.file_type().is_symlink() || !meta.is_file() || meta.len() > 64 {
        return None;
    }
    let content = fs::read_to_string(&path).ok()?;
    let trimmed = content.trim();
    is_valid_uuid(trimmed).then(|| trimmed.to_owned())
}

#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub fn load_or_create_store_id(profile: &Path) -> Result<String, String> {
    let denied = || "Каталог профиля входа YouTube Music недоступен.".to_owned();
    if let Ok(meta) = fs::symlink_metadata(profile) {
        if meta.file_type().is_symlink() || !meta.is_dir() || meta.uid() != current_uid() {
            return Err(denied());
        }
    } else {
        fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(profile)
            .map_err(|_| denied())?;
        let meta = fs::symlink_metadata(profile).map_err(|_| denied())?;
        if meta.file_type().is_symlink() || !meta.is_dir() || meta.uid() != current_uid() {
            return Err(denied());
        }
    }
    fs::set_permissions(profile, fs::Permissions::from_mode(0o700)).map_err(|_| denied())?;

    if let Some(existing) = read_store_id(profile) {
        return Ok(existing);
    }

    let uuid = generate_uuid_v4();
    let id_path = profile.join(STORE_ID_FILE);
    if let Ok(meta) = fs::symlink_metadata(&id_path)
        && meta.file_type().is_symlink()
    {
        return Err(denied());
    }
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o600)
        .open(&id_path)
        .map_err(|_| denied())?;
    file.write_all(uuid.as_bytes()).map_err(|_| denied())?;
    file.write_all(b"\n").map_err(|_| denied())?;
    Ok(uuid)
}

#[cfg(target_os = "macos")]
mod native {
    use std::{
        ffi::{CStr, CString, c_char, c_int, c_void},
        ptr,
    };

    use serde_json::json;

    use super::*;

    type ValidateFn = unsafe extern "C" fn(*const c_char, *mut c_void) -> bool;

    unsafe extern "C" {
        fn fkmusic_youtube_login_open(
            store_uuid_utf8: *const c_char,
            validate_fn: ValidateFn,
            ctx: *mut c_void,
        ) -> c_int;
        fn fkmusic_youtube_login_clear(store_uuid_utf8: *const c_char) -> c_int;
    }

    struct CallbackState {
        session: Option<Value>,
    }

    unsafe extern "C" fn validate_session(raw_json: *const c_char, ctx: *mut c_void) -> bool {
        if raw_json.is_null() || ctx.is_null() {
            return false;
        }
        // SAFETY: `raw_json` is a valid NUL-terminated UTF-8 string produced by Objective-C,
        // and `ctx` points to the live `CallbackState` on `run_helper`'s stack.
        let Ok(text) = (unsafe { CStr::from_ptr(raw_json) }).to_str() else {
            return false;
        };
        let Ok(payload) = serde_json::from_str::<RawPayload>(text) else {
            return false;
        };
        let Some(session) = build_session_config(&payload) else {
            return false;
        };
        // SAFETY: `ctx` is a valid exclusive pointer to `CallbackState` created in `run_helper`,
        // and Objective-C invokes this callback synchronously on the main thread.
        let state = unsafe { &mut *ctx.cast::<CallbackState>() };
        state.session = Some(session);
        true
    }

    pub fn run_helper(profile: &Path) -> Value {
        let store_id = match load_or_create_store_id(profile) {
            Ok(id) => id,
            Err(error) => return json!({"error": error}),
        };
        let Ok(c_uuid) = CString::new(store_id) else {
            return json!({"error": "Некорректный идентификатор профиля YouTube Music."});
        };
        let mut state = CallbackState { session: None };
        // SAFETY: `c_uuid` is valid for the duration of the call; `state` stays pinned on the stack
        // while `fkmusic_youtube_login_open` drives the modal NSApplication run loop.
        let status = unsafe {
            fkmusic_youtube_login_open(
                c_uuid.as_ptr(),
                validate_session,
                ptr::from_mut(&mut state).cast::<c_void>(),
            )
        };
        if status != 0 {
            return json!({"error": "Не удалось открыть окно входа YouTube Music."});
        }
        match state.session {
            Some(session) => json!({"session": session}),
            None => json!({}),
        }
    }

    pub fn run_clear_helper(store_id: &str) -> bool {
        if !is_valid_uuid(store_id) {
            return false;
        }
        let Ok(c_uuid) = CString::new(store_id) else {
            return false;
        };
        // SAFETY: `c_uuid` is a valid NUL-terminated string.
        unsafe { fkmusic_youtube_login_clear(c_uuid.as_ptr()) == 0 }
    }
}

#[cfg(target_os = "macos")]
pub use native::{run_clear_helper, run_helper};

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn cookie(name: &str, value: &str, domain: &str, path: &str, expired: bool) -> RawCookie {
        RawCookie {
            name: name.into(),
            value: value.into(),
            domain: domain.into(),
            path: path.into(),
            expired,
        }
    }

    #[test]
    fn cookie_domain_and_path_filtering_only_accepts_youtube_music() {
        assert_eq!(cookie_matches_music("music.youtube.com", "/"), Some(2));
        assert_eq!(cookie_matches_music(".MUSIC.YOUTUBE.COM", ""), Some(2));
        assert_eq!(cookie_matches_music(".youtube.com", "/"), Some(1));
        assert_eq!(cookie_matches_music("youtube.com", "/"), Some(1));

        assert_eq!(cookie_matches_music("accounts.google.com", "/"), None);
        assert_eq!(cookie_matches_music(".google.com", "/"), None);
        assert_eq!(
            cookie_matches_music("music.youtube.com.evil.org", "/"),
            None
        );
        assert_eq!(cookie_matches_music("notyoutube.com", "/"), None);
        assert_eq!(cookie_matches_music(".youtube.com", "/other"), None);
    }

    #[test]
    fn session_config_filters_domains_prefers_host_specific_and_validates_fields() {
        let payload = RawPayload {
            page: json!({
                "visitor": "visitor_ab%3D",
                "account": "2",
                "page_id": "1234",
                "user_agent": "Mozilla/5.0 Safari/605.1.15"
            })
            .to_string(),
            cookies: vec![
                cookie("SID", "parent-sid", ".youtube.com", "/", false),
                cookie(
                    "__Secure-3PAPISID",
                    "test-value",
                    ".youtube.com",
                    "/",
                    false,
                ),
                cookie("SID", "host-sid", "music.youtube.com", "/", false),
                cookie("GOOGLE_ONLY", "secret", "accounts.google.com", "/", false),
                cookie("EXPIRED", "old", ".youtube.com", "/", true),
                cookie("INJECTED", "val\r\nX-Evil: 1", ".youtube.com", "/", false),
                cookie("BAD;NAME", "val", ".youtube.com", "/", false),
            ],
        };

        let session = build_session_config(&payload).expect("valid session");
        assert_eq!(
            session["cookie"],
            "SID=host-sid; __Secure-3PAPISID=test-value"
        );
        assert_eq!(session["user-agent"], "Mozilla/5.0 Safari/605.1.15");
        assert_eq!(session["x-goog-authuser"], "2");
        assert_eq!(session["x-goog-visitor-id"], "visitor_ab%3D");
        assert_eq!(session["youtube-page-id"], "1234");
    }

    #[test]
    fn session_config_requires_sapisid_and_sanitizes_invalid_optional_fields() {
        let missing_sid = RawPayload {
            page: json!({"account": "0"}).to_string(),
            cookies: vec![cookie("PREF", "f6=400", ".youtube.com", "/", false)],
        };
        assert!(build_session_config(&missing_sid).is_none());

        let invalid_optionals = RawPayload {
            page: json!({
                "visitor": "bad visitor\nheader",
                "account": "not-a-number",
                "page_id": "abc",
                "user_agent": "bad\r\nua"
            })
            .to_string(),
            cookies: vec![cookie(
                "__Secure-3PAPISID",
                "ok-value",
                ".youtube.com",
                "/",
                false,
            )],
        };
        let session = build_session_config(&invalid_optionals).expect("valid fallback session");
        assert_eq!(session["x-goog-authuser"], "0");
        assert_eq!(session["user-agent"], FALLBACK_USER_AGENT);
        assert!(session.get("x-goog-visitor-id").is_none());
        assert!(session.get("youtube-page-id").is_none());
    }

    #[test]
    fn store_id_is_created_validated_and_persisted_with_private_permissions() {
        let uuid = format_uuid_v4([0x12; 16]);
        assert!(is_valid_uuid(&uuid));
        assert_eq!(&uuid[14..15], "4");
        assert!(!is_valid_uuid("not-a-uuid"));
        assert!(!is_valid_uuid("12345678-1234-1234-1234-12345678901"));

        let temp = std::env::temp_dir().join(format!(
            "fkmusic-ytm-login-test-{}-{}",
            std::process::id(),
            fastrand::u64(..)
        ));
        let first = load_or_create_store_id(&temp).expect("create store id");
        assert!(is_valid_uuid(&first));
        assert_eq!(read_store_id(&temp).as_deref(), Some(first.as_str()));
        let second = load_or_create_store_id(&temp).expect("reload store id");
        assert_eq!(first, second);
        assert_eq!(
            fs::metadata(&temp).unwrap().permissions().mode() & 0o777,
            0o700
        );
        let _ = fs::remove_dir_all(&temp);
    }
}
