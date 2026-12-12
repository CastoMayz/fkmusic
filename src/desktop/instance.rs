#[cfg(unix)]
mod unix {
    use std::{
        fs::{self, DirBuilder, File, OpenOptions, Permissions, TryLockError},
        io::{self, Read, Write},
        os::unix::{
            ffi::OsStrExt,
            fs::{DirBuilderExt, MetadataExt, OpenOptionsExt, PermissionsExt},
            net::{UnixListener, UnixStream},
        },
        path::{Path, PathBuf},
        sync::{
            Arc,
            atomic::{AtomicBool, Ordering},
        },
        thread::{self, JoinHandle},
        time::Duration,
    };

    use tokio::sync::mpsc;

    const LOCK_FILE: &str = "instance.lock";
    const SOCKET_FILE: &str = "instance.sock";
    const ACTIVATE_COMMAND: &[u8] = b"SHOW\n";
    const ACK_REPLY: &[u8] = b"OK\n";
    // Keep comfortably below sun_path limits (~104 bytes on macOS, ~108 on Linux).
    const MAX_SOCKET_PATH: usize = 96;
    const CONNECT_ATTEMPTS: usize = 20;
    const CONNECT_RETRY_DELAY: Duration = Duration::from_millis(25);

    pub enum InstanceAcquisition {
        Primary(SingleInstance),
        ActivatedExisting,
    }

    pub struct ActivationReceiver(mpsc::UnboundedReceiver<()>);

    impl ActivationReceiver {
        pub async fn recv(&mut self) -> Option<()> {
            self.0.recv().await
        }
    }

    pub struct SingleInstance {
        socket_path: PathBuf,
        shutdown: Arc<AtomicBool>,
        worker: Option<JoinHandle<()>>,
        activations: Option<ActivationReceiver>,
        _lock_file: File,
    }

    impl SingleInstance {
        pub fn acquire() -> Result<InstanceAcquisition, String> {
            acquire_in(resolve_runtime_dir())
        }

        pub fn take_activations(&mut self) -> Option<ActivationReceiver> {
            self.activations.take()
        }
    }

    impl Drop for SingleInstance {
        fn drop(&mut self) {
            self.shutdown.store(true, Ordering::Release);
            let _ = UnixStream::connect(&self.socket_path);
            if let Some(worker) = self.worker.take() {
                let _ = worker.join();
            }
            let _ = fs::remove_file(&self.socket_path);
        }
    }

    fn current_uid() -> u32 {
        unsafe extern "C" {
            fn geteuid() -> u32;
        }
        unsafe { geteuid() }
    }

    fn fits_socket_path(dir: &Path) -> bool {
        dir.join(SOCKET_FILE).as_os_str().as_bytes().len() <= MAX_SOCKET_PATH
    }

    fn resolve_runtime_dir() -> PathBuf {
        choose_runtime_dir(
            std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from),
            super::super::data_dir().ok(),
            std::env::temp_dir(),
            current_uid(),
        )
    }

    fn choose_runtime_dir(
        xdg_runtime: Option<PathBuf>,
        data_dir: Option<PathBuf>,
        temp_dir: PathBuf,
        uid: u32,
    ) -> PathBuf {
        #[cfg(not(target_os = "macos"))]
        {
            if let Some(runtime) = xdg_runtime.filter(|path| path.is_absolute()) {
                let candidate = runtime.join("fkmusic");
                if fits_socket_path(&candidate) {
                    return candidate;
                }
            }
            if let Some(data) = data_dir.filter(|path| path.is_absolute() && fits_socket_path(path))
            {
                return data;
            }
        }
        #[cfg(target_os = "macos")]
        let _ = (xdg_runtime, data_dir);

        if temp_dir.is_absolute() {
            let candidate = temp_dir.join(format!("fkmusic-{uid}"));
            if fits_socket_path(&candidate) {
                return candidate;
            }
        }

        PathBuf::from(format!("/tmp/fkmusic-{uid}"))
    }

    fn ensure_private_dir(dir: &Path) -> Result<(), String> {
        let uid = current_uid();
        match fs::symlink_metadata(dir) {
            Ok(meta) => {
                if !meta.file_type().is_dir() {
                    return Err(format!(
                        "Путь блокировки {} не является каталогом",
                        dir.display()
                    ));
                }
                if meta.uid() != uid {
                    return Err(format!(
                        "Каталог блокировки {} принадлежит другому пользователю",
                        dir.display()
                    ));
                }
                if meta.mode() & 0o077 != 0 {
                    fs::set_permissions(dir, Permissions::from_mode(0o700)).map_err(|error| {
                        format!(
                            "Не удалось ограничить права каталога {}: {error}",
                            dir.display()
                        )
                    })?;
                }
                Ok(())
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                DirBuilder::new()
                    .recursive(true)
                    .mode(0o700)
                    .create(dir)
                    .map_err(|create_err| {
                        format!("Не удалось создать каталог {}: {create_err}", dir.display())
                    })?;
                fs::set_permissions(dir, Permissions::from_mode(0o700)).map_err(|perm_err| {
                    format!(
                        "Не удалось задать права каталога {}: {perm_err}",
                        dir.display()
                    )
                })?;
                let meta = fs::symlink_metadata(dir).map_err(|meta_err| {
                    format!(
                        "Не удалось проверить каталог {}: {meta_err}",
                        dir.display()
                    )
                })?;
                if !meta.file_type().is_dir() || meta.uid() != uid {
                    return Err(format!(
                        "Некорректный владелец или тип каталога {}",
                        dir.display()
                    ));
                }
                Ok(())
            }
            Err(error) => Err(format!(
                "Не удалось проверить каталог {}: {error}",
                dir.display()
            )),
        }
    }

    fn acquire_in(dir: PathBuf) -> Result<InstanceAcquisition, String> {
        ensure_private_dir(&dir)?;
        if !fits_socket_path(&dir) {
            return Err(format!(
                "Путь сокета слишком длинный: {}",
                dir.join(SOCKET_FILE).display()
            ));
        }
        let lock_path = dir.join(LOCK_FILE);
        let socket_path = dir.join(SOCKET_FILE);

        for attempt in 0..CONNECT_ATTEMPTS {
            let lock_file = OpenOptions::new()
                .read(true)
                .write(true)
                .create(true)
                .truncate(false)
                .mode(0o600)
                .open(&lock_path)
                .map_err(|error| {
                    format!("Не удалось открыть файл блокировки {}: {error}", lock_path.display())
                })?;

            match lock_file.try_lock() {
                Ok(()) => return bind_primary(lock_file, socket_path),
                Err(TryLockError::WouldBlock) => {
                    drop(lock_file);
                    if notify_existing(&socket_path) {
                        return Ok(InstanceAcquisition::ActivatedExisting);
                    }
                    if attempt + 1 < CONNECT_ATTEMPTS {
                        thread::sleep(CONNECT_RETRY_DELAY);
                    }
                }
                Err(TryLockError::Error(error)) => {
                    return Err(format!(
                        "Не удалось заблокировать {}: {error}",
                        lock_path.display()
                    ));
                }
            }
        }

        Ok(InstanceAcquisition::ActivatedExisting)
    }

    fn bind_primary(lock_file: File, socket_path: PathBuf) -> Result<InstanceAcquisition, String> {
        match fs::remove_file(&socket_path) {
            Ok(()) => {}
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => {
                return Err(format!(
                    "Не удалось очистить старый сокет {}: {error}",
                    socket_path.display()
                ));
            }
        }

        let listener = UnixListener::bind(&socket_path).map_err(|error| {
            format!("Не удалось создать сокет {}: {error}", socket_path.display())
        })?;
        let _ = fs::set_permissions(&socket_path, Permissions::from_mode(0o600));

        let (sender, receiver) = mpsc::unbounded_channel();
        let shutdown = Arc::new(AtomicBool::new(false));
        let shutdown_flag = Arc::clone(&shutdown);

        let worker = thread::Builder::new()
            .name("fkmusic-instance".into())
            .spawn(move || {
                for incoming in listener.incoming() {
                    if shutdown_flag.load(Ordering::Acquire) {
                        break;
                    }
                    let Ok(mut stream) = incoming else {
                        continue;
                    };
                    let _ = stream.set_read_timeout(Some(Duration::from_millis(200)));
                    let mut buf = [0u8; ACTIVATE_COMMAND.len()];
                    if stream.read_exact(&mut buf).is_ok() && buf == *ACTIVATE_COMMAND {
                        let _ = sender.send(());
                        let _ = stream.set_write_timeout(Some(Duration::from_millis(200)));
                        let _ = stream.write_all(ACK_REPLY);
                    }
                }
            })
            .map_err(|error| {
                let _ = fs::remove_file(&socket_path);
                format!("Не удалось запустить поток активации: {error}")
            })?;

        Ok(InstanceAcquisition::Primary(SingleInstance {
            socket_path,
            shutdown,
            worker: Some(worker),
            activations: Some(ActivationReceiver(receiver)),
            _lock_file: lock_file,
        }))
    }

    fn notify_existing(socket_path: &Path) -> bool {
        let Ok(mut stream) = UnixStream::connect(socket_path) else {
            return false;
        };
        let timeout = Some(Duration::from_secs(1));
        let _ = stream.set_read_timeout(timeout);
        let _ = stream.set_write_timeout(timeout);
        if stream.write_all(ACTIVATE_COMMAND).is_err() {
            return false;
        }
        let mut ack = [0u8; ACK_REPLY.len()];
        stream.read_exact(&mut ack).is_ok() && ack == *ACK_REPLY
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        struct TempDir(PathBuf);

        impl TempDir {
            fn new(prefix: &str) -> Self {
                let dir = std::env::temp_dir().join(format!(
                    "fk-{prefix}-{}-{}",
                    std::process::id(),
                    fastrand::u32(..)
                ));
                fs::create_dir_all(&dir).unwrap();
                Self(dir)
            }
        }

        impl Drop for TempDir {
            fn drop(&mut self) {
                let _ = fs::remove_dir_all(&self.0);
            }
        }

        #[test]
        fn second_instance_activates_primary_and_returns_activated_existing() {
            let dir = TempDir::new("inst-1");
            let mut primary = match acquire_in(dir.0.clone()).unwrap() {
                InstanceAcquisition::Primary(instance) => instance,
                InstanceAcquisition::ActivatedExisting => panic!("expected primary instance"),
            };
            let mut rx = primary.take_activations().expect("activation receiver");

            let second = acquire_in(dir.0.clone()).unwrap();
            assert!(matches!(second, InstanceAcquisition::ActivatedExisting));

            let rt = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .unwrap();
            assert_eq!(rt.block_on(rx.recv()), Some(()));
        }

        #[test]
        fn stale_socket_without_lock_is_replaced_cleanly() {
            let dir = TempDir::new("inst-2");
            let socket_path = dir.0.join(SOCKET_FILE);
            let stale_listener = UnixListener::bind(&socket_path).unwrap();
            drop(stale_listener);
            assert!(socket_path.exists());

            let mut primary = match acquire_in(dir.0.clone()).unwrap() {
                InstanceAcquisition::Primary(instance) => instance,
                InstanceAcquisition::ActivatedExisting => panic!("expected stale socket recovery"),
            };
            let mut rx = primary.take_activations().expect("activation receiver");

            let second = acquire_in(dir.0.clone()).unwrap();
            assert!(matches!(second, InstanceAcquisition::ActivatedExisting));

            let rt = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .unwrap();
            assert_eq!(rt.block_on(rx.recv()), Some(()));
        }

        #[test]
        fn dropping_primary_cleans_socket_and_allows_new_primary() {
            let dir = TempDir::new("inst-3");
            let socket_path = dir.0.join(SOCKET_FILE);

            let primary = match acquire_in(dir.0.clone()).unwrap() {
                InstanceAcquisition::Primary(instance) => instance,
                InstanceAcquisition::ActivatedExisting => panic!("expected primary instance"),
            };
            assert!(socket_path.exists());
            drop(primary);
            assert!(!socket_path.exists());

            let reopened = acquire_in(dir.0.clone()).unwrap();
            assert!(matches!(reopened, InstanceAcquisition::Primary(_)));
        }

        #[test]
        fn choose_runtime_dir_respects_socket_path_limit() {
            let uid = 1000;
            let short = choose_runtime_dir(
                Some(PathBuf::from("/run/user/1000")),
                None,
                PathBuf::from("/tmp"),
                uid,
            );
            assert!(fits_socket_path(&short));
            #[cfg(not(target_os = "macos"))]
            assert_eq!(short, PathBuf::from("/run/user/1000/fkmusic"));

            let too_long = PathBuf::from(format!("/{}", "a".repeat(120)));
            let fallback = choose_runtime_dir(
                Some(too_long.clone()),
                Some(too_long.clone()),
                too_long,
                uid,
            );
            assert!(fits_socket_path(&fallback));
            assert_eq!(fallback, PathBuf::from("/tmp/fkmusic-1000"));
        }
    }
}

#[cfg(not(unix))]
mod unix {
    pub enum InstanceAcquisition {
        Primary(SingleInstance),
        ActivatedExisting,
    }

    pub struct ActivationReceiver;

    impl ActivationReceiver {
        pub async fn recv(&mut self) -> Option<()> {
            None
        }
    }

    pub struct SingleInstance;

    impl SingleInstance {
        pub fn acquire() -> Result<InstanceAcquisition, String> {
            Ok(InstanceAcquisition::Primary(Self))
        }

        pub fn take_activations(&mut self) -> Option<ActivationReceiver> {
            None
        }
    }
}

pub use unix::{ActivationReceiver, InstanceAcquisition, SingleInstance};
