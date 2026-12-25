use serde_json::Value;

const MAX_SESSION: usize = 256 * 1024;

#[derive(Clone, Copy)]
pub enum AccountKind {
    Vk,
    YouTube,
    SoundCloud,
}

impl AccountKind {
    fn account(self) -> &'static str {
        match self {
            Self::Vk => "vk-web-session",
            Self::YouTube => "youtube-web-session",
            Self::SoundCloud => "soundcloud-web-session",
        }
    }
}

fn decode_session(kind: AccountKind, bytes: &[u8]) -> Result<Value, String> {
    let session =
        serde_json::from_slice::<Value>(bytes).map_err(|_| "Сохранённая сессия повреждена")?;
    if matches!(kind, AccountKind::YouTube) && session.is_object() {
        return Ok(session);
    }
    if matches!(kind, AccountKind::SoundCloud)
        && session["oauth_token"]
            .as_str()
            .is_some_and(|token| !token.trim().is_empty())
    {
        return Ok(session);
    }
    if session["owner"].as_i64().is_some_and(|id| id > 0)
        && session["cookies"]
            .as_array()
            .is_some_and(|cookies| (1..=256).contains(&cookies.len()))
    {
        return Ok(session);
    }
    Err("Сохранённая сессия ВК повреждена".into())
}

fn encode_session(session: &Value) -> Result<Vec<u8>, String> {
    let encoded = serde_json::to_vec(session).map_err(|_| "Не удалось подготовить сессию")?;
    if encoded.len() > MAX_SESSION {
        return Err("Сессия слишком велика для сохранения".into());
    }
    Ok(encoded)
}

pub use backend::{clear, load, save};

#[cfg(windows)]
mod backend {
    use super::*;
    use std::{
        fs,
        io::ErrorKind,
        path::PathBuf,
        ptr::{null, null_mut},
    };
    use windows_sys::Win32::{
        Foundation::LocalFree,
        Security::Cryptography::{
            CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CryptProtectData, CryptUnprotectData,
        },
    };

    fn path(kind: AccountKind) -> Result<PathBuf, String> {
        Ok(crate::desktop::data_dir()?.join(format!("{}.dpapi", kind.account())))
    }

    fn transform(mut bytes: Vec<u8>, protect: bool) -> Result<Vec<u8>, String> {
        if bytes.is_empty() || bytes.len() > MAX_SESSION + 16384 {
            return Err("Недопустимый размер сессии".into());
        }
        let input = CRYPT_INTEGER_BLOB {
            cbData: bytes.len() as u32,
            pbData: bytes.as_mut_ptr(),
        };
        let mut output = CRYPT_INTEGER_BLOB::default();
        // DPAPI owns the output allocation. The input stays alive through the call.
        unsafe {
            let ok = if protect {
                CryptProtectData(
                    &input,
                    null(),
                    null(),
                    null(),
                    null(),
                    CRYPTPROTECT_UI_FORBIDDEN,
                    &mut output,
                )
            } else {
                CryptUnprotectData(
                    &input,
                    null_mut(),
                    null(),
                    null(),
                    null(),
                    CRYPTPROTECT_UI_FORBIDDEN,
                    &mut output,
                )
            };
            if ok == 0 {
                return Err(format!(
                    "Ошибка защиты сессии Windows: {}",
                    std::io::Error::last_os_error()
                ));
            }
            let data = std::slice::from_raw_parts(output.pbData, output.cbData as usize).to_vec();
            LocalFree(output.pbData.cast());
            Ok(data)
        }
    }

    pub async fn load(kind: AccountKind) -> Result<Option<Value>, String> {
        match fs::read(path(kind)?) {
            Ok(bytes) => decode_session(kind, &transform(bytes, false)?).map(Some),
            Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e.to_string()),
        }
    }

    pub async fn save(kind: AccountKind, session: &Value) -> Result<(), String> {
        let data = transform(encode_session(session)?, true)?;
        let path = path(kind)?;
        let temp = path.with_extension(format!("{}.tmp", std::process::id()));
        fs::create_dir_all(path.parent().unwrap())
            .and_then(|_| fs::write(&temp, data))
            .and_then(|_| fs::rename(&temp, &path))
            .map_err(|e| e.to_string())
    }

    pub async fn clear(kind: AccountKind) -> Result<(), String> {
        match fs::remove_file(path(kind)?) {
            Err(e) if e.kind() != ErrorKind::NotFound => Err(e.to_string()),
            _ => Ok(()),
        }
    }

    #[test]
    fn protected_session_round_trip() {
        let plain = b"session-test".to_vec();
        let encrypted = transform(plain.clone(), true).unwrap();
        assert_ne!(encrypted, plain);
        assert_eq!(transform(encrypted, false).unwrap(), plain);
    }
}

#[cfg(not(any(windows, target_os = "macos")))]
mod backend {
    use std::{io::ErrorKind, process::Stdio, time::Duration};

    use tokio::{io::AsyncWriteExt, process::Command};

    use super::*;

    const TIMEOUT: Duration = Duration::from_secs(8);

    fn command(kind: AccountKind, operation: &str) -> Result<Command, String> {
        let profile = crate::desktop::data_dir()?;
        let mut command = Command::new("secret-tool");
        command.arg(operation);
        if operation == "store" {
            command.arg(match kind {
                AccountKind::Vk => "--label=fkmusic — вход в ВК",
                AccountKind::YouTube => "--label=fkmusic — вход в YouTube Music",
                AccountKind::SoundCloud => "--label=fkmusic — вход в SoundCloud",
            });
        }
        command
            .args(["application", "fkmusic", "kind", kind.account(), "profile"])
            .arg(profile)
            .kill_on_drop(true);
        Ok(command)
    }

    pub async fn load(kind: AccountKind) -> Result<Option<Value>, String> {
        let result = tokio::time::timeout(TIMEOUT, command(kind, "lookup")?.output())
            .await
            .map_err(|_| "Хранилище паролей не ответило")?;
        let output = match result {
            Ok(output) => output,
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(None),
            Err(_) => return Err("Хранилище паролей недоступно".into()),
        };
        if output.status.success() && output.stdout.len() <= MAX_SESSION {
            return decode_session(kind, &output.stdout).map(Some);
        }
        if output.status.code() == Some(1) && output.stderr.is_empty() {
            return Ok(None);
        }
        Err("Не удалось прочитать сохранённый вход из хранилища паролей".into())
    }

    pub async fn save(kind: AccountKind, session: &Value) -> Result<(), String> {
        let encoded = encode_session(session)?;
        tokio::time::timeout(TIMEOUT, async {
            let mut child = command(kind, "store")?
                .stdin(Stdio::piped())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
                .map_err(|_| "Хранилище паролей недоступно (secret-tool)")?;
            let mut stdin = child
                .stdin
                .take()
                .ok_or("Не удалось открыть хранилище паролей")?;
            stdin
                .write_all(&encoded)
                .await
                .map_err(|_| "Хранилище паролей не приняло сессию")?;
            drop(stdin);
            if child.wait().await.is_ok_and(|status| status.success()) {
                Ok(())
            } else {
                Err("Не удалось сохранить вход в хранилище паролей".into())
            }
        })
        .await
        .map_err(|_| "Хранилище паролей не ответило".to_owned())?
    }

    pub async fn clear(kind: AccountKind) -> Result<(), String> {
        let output = tokio::time::timeout(TIMEOUT, command(kind, "clear")?.output())
            .await
            .map_err(|_| "Хранилище паролей не ответило")?
            .map_err(|_| "Хранилище паролей недоступно (secret-tool)")?;
        if output.status.success() || (output.status.code() == Some(1) && output.stderr.is_empty())
        {
            return Ok(());
        }
        Err("Не удалось удалить сохранённый вход из хранилища паролей".into())
    }
}

#[cfg(target_os = "macos")]
mod backend {
    use security_framework::passwords::{
        PasswordOptions, delete_generic_password, generic_password, set_generic_password,
    };
    use security_framework_sys::base::errSecItemNotFound;

    use super::*;

    const SERVICE: &str = crate::desktop::APP_ID;

    pub async fn load(kind: AccountKind) -> Result<Option<Value>, String> {
        tokio::task::spawn_blocking(move || {
            let options = PasswordOptions::new_generic_password(SERVICE, kind.account());
            match generic_password(options) {
                Ok(bytes) if bytes.len() <= MAX_SESSION => decode_session(kind, &bytes).map(Some),
                Err(error) if error.code() == errSecItemNotFound => Ok(None),
                _ => Err("Не удалось прочитать сохранённый вход из Связки ключей".into()),
            }
        })
        .await
        .map_err(|_| "Не удалось прочитать сохранённый вход из Связки ключей")?
    }

    pub async fn save(kind: AccountKind, session: &Value) -> Result<(), String> {
        let encoded = encode_session(session)?;
        tokio::task::spawn_blocking(move || {
            set_generic_password(SERVICE, kind.account(), &encoded)
                .map_err(|_| "Не удалось сохранить вход в Связке ключей".into())
        })
        .await
        .map_err(|_| "Не удалось сохранить вход в Связке ключей")?
    }

    pub async fn clear(kind: AccountKind) -> Result<(), String> {
        tokio::task::spawn_blocking(move || {
            match delete_generic_password(SERVICE, kind.account()) {
                Ok(()) => Ok(()),
                Err(error) if error.code() == errSecItemNotFound => Ok(()),
                Err(_) => Err("Не удалось удалить сохранённый вход из Связки ключей".into()),
            }
        })
        .await
        .map_err(|_| "Не удалось удалить сохранённый вход из Связки ключей")?
    }
}
