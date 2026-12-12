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

#[cfg(not(target_os = "macos"))]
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
