use std::{
    io::{Read, Write},
    net::TcpListener,
    process::Command as SystemCommand,
    thread,
};

use super::*;

#[test]
fn input_description_keeps_available_quality_fields() {
    let flac = input_format("  Stream #0:0: Audio: flac, 96000 Hz, stereo, s32 (24 bit)").unwrap();
    assert_eq!(flac.label(), "FLAC · 96 кГц · 24 бит");
    let mp3 = input_format("  Stream #0:0: Audio: mp3, 44100 Hz, stereo, fltp, 320 kb/s").unwrap();
    assert_eq!(mp3.label(), "MP3 · 44,1 кГц · 320 кбит/с");
    let aac = input_format("  Stream #0:0: Audio: aac (LC), 48000 Hz, stereo, fltp").unwrap();
    assert_eq!(aac.label(), "AAC · 48 кГц");
}

#[test]
#[ignore = "requires FFmpeg with lavfi and MP3, AAC and FLAC encoders"]
fn decodes_http_and_hls_without_audio_files() {
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    rt.block_on(async {
        tokio::time::timeout(Duration::from_secs(30), async {
            check("flac", "flac", "FLAC", false).await;
            check("libmp3lame", "mp3", "MP3", false).await;
            check("aac", "mpegts", "AAC", true).await;
        })
        .await
        .expect("stream test timed out");
    });
}

#[test]
#[ignore = "requires FFmpeg and intentionally waits out a stalled HTTP response"]
fn resumes_stalled_stream_without_replaying_buffered_audio() {
    check_stalled_recovery(true);
}

#[test]
#[ignore = "requires FFmpeg and intentionally waits out a stalled HTTP response"]
fn resolves_a_fallback_after_the_initial_stream_stalls() {
    check_stalled_recovery(false);
}

fn check_stalled_recovery(known_backup: bool) {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    runtime.block_on(async {
        let duration = Duration::from_secs(8);
        let frames = RATE as usize * duration.as_secs() as usize;
        let mut wav = Vec::new();
        let bytes = frames as u32 * 4;
        wav.extend(b"RIFF");
        wav.extend((36 + bytes).to_le_bytes());
        wav.extend(b"WAVEfmt ");
        wav.extend(16_u32.to_le_bytes());
        wav.extend(1_u16.to_le_bytes());
        wav.extend(CHANNELS.to_le_bytes());
        wav.extend(RATE.to_le_bytes());
        wav.extend((RATE * 4).to_le_bytes());
        wav.extend(4_u16.to_le_bytes());
        wav.extend(16_u16.to_le_bytes());
        wav.extend(b"data");
        wav.extend(bytes.to_le_bytes());
        for frame in 0..frames {
            let sample = if frame < frames / 2 { 16_000_i16 } else { -16_000_i16 };
            wav.extend(sample.to_le_bytes());
            wav.extend(sample.to_le_bytes());
        }

        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let host = listener.local_addr().unwrap();
        listener.set_nonblocking(true).unwrap();
        let done = Arc::new(AtomicBool::new(false));
        let server_done = done.clone();
        let server = thread::spawn(move || {
            let mut stalled = Vec::new();
            while !server_done.load(Ordering::Relaxed) {
                let Ok((mut client, _)) = listener.accept() else {
                    thread::sleep(Duration::from_millis(10));
                    continue;
                };
                client.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
                client.set_write_timeout(Some(Duration::from_secs(2))).unwrap();
                let mut headers = Vec::new();
                let mut byte = [0];
                while !headers.ends_with(b"\r\n\r\n") {
                    client.read_exact(&mut byte).unwrap();
                    headers.push(byte[0]);
                }
                let request = String::from_utf8(headers).unwrap();
                if request.starts_with("GET /stalled ") {
                    write!(client, "HTTP/1.1 200 OK\r\nContent-Type: audio/wav\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", wav.len()).unwrap();
                    client.write_all(&wav[..44 + RATE as usize * 4 * 3]).unwrap();
                    stalled.push(client);
                    continue;
                }
                let offset = request.lines().find_map(|line| {
                    line.to_ascii_lowercase().strip_prefix("range: bytes=")?
                        .split_once('-')?.0.parse::<usize>().ok()
                });
                let start = offset.unwrap_or_default().min(wav.len() - 1);
                let _ = if offset.is_some() {
                    write!(client, "HTTP/1.1 206 Partial Content\r\nContent-Type: audio/wav\r\nContent-Range: bytes {start}-{}/{}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", wav.len() - 1, wav.len(), wav.len() - start)
                } else {
                    write!(client, "HTTP/1.1 200 OK\r\nContent-Type: audio/wav\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", wav.len())
                };
                let _ = client.write_all(&wav[start..]);
            }
        });

        let first = Url::parse(&format!("http://{host}/stalled")).unwrap();
        let backup = first.join("backup").unwrap();
        let (sender, mut receiver) = mpsc::channel(QUEUE_CHUNKS);
        let state = Arc::new(StreamState::default());
        let producer = StreamInput { sender, state };
        let consuming = async {
            let mut samples = Vec::new();
            while let Some(chunk) = receiver.recv().await {
                samples.extend(chunk);
            }
            samples
        };
        let opened = RwLock::new(Vec::new());
        let initial = if known_backup { vec![first.clone(), backup.clone()] } else { vec![first.clone()] };
        let result = timeout(Duration::from_secs(16), async {
            tokio::join!(
                producer.run(
                    std::future::ready(initial),
                    || async {
                        assert!(!known_backup, "the known backup should work without resolving again");
                        Ok(vec![backup.clone()])
                    },
                    Duration::ZERO, duration,
                    |url| opened.write().unwrap().push(url.clone()),
                ),
                consuming,
            )
        }).await;
        done.store(true, Ordering::Relaxed);
        server.join().unwrap();
        let (result, samples) = result.expect("decoder recovery timed out");
        assert!(result.is_ok(), "{result:?}");
        assert_eq!(*opened.read().unwrap(), vec![first, backup]);
        assert!(samples.len().abs_diff(frames * 2) <= RATE as usize / 100, "wrong sample count: {}", samples.len());
        let crossing = samples.iter().position(|sample| *sample < 0.).unwrap();
        assert!(crossing.abs_diff(frames) <= RATE as usize / 100, "wrong resume position: {crossing}");
    });
}

async fn check(encoder: &str, muxer: &str, expected: &str, hls: bool) {
    let output = SystemCommand::new("ffmpeg")
        .args([
            "-nostdin",
            "-v",
            "error",
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=330:sample_rate=44100:duration=1",
            "-c:a",
            encoder,
            "-f",
            muxer,
            "pipe:1",
        ])
        .output()
        .unwrap();
    assert!(output.status.success());
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    let first = match expected {
        "FLAC" => Some("slow"),
        "MP3" => Some("empty"),
        _ => None,
    };
    let server = thread::spawn(move || {
        let mut stalled = None;
        for connection in listener
            .incoming()
            .take(if hls || first.is_some() { 2 } else { 1 })
        {
            let mut connection = connection.unwrap();
            connection
                .set_read_timeout(Some(Duration::from_secs(3)))
                .unwrap();
            let mut request = Vec::new();
            let mut byte = [0];
            while !request.ends_with(b"\r\n\r\n") {
                connection.read_exact(&mut byte).unwrap();
                request.push(byte[0]);
            }
            if request.starts_with(b"GET /slow ") {
                stalled = Some(connection);
                continue;
            }
            if request.starts_with(b"GET /empty ") {
                connection.write_all(b"HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").unwrap();
                continue;
            }
            let (mime, body): (&str, &[u8]) = if request.starts_with(b"GET /index.m3u8 ") {
                ("application/vnd.apple.mpegurl", b"#EXTM3U\n#EXT-X-VERSION:3\n#EXT-X-TARGETDURATION:2\n#EXT-X-MEDIA-SEQUENCE:0\n#EXTINF:1.04,\naudio.ts\n#EXT-X-ENDLIST\n")
            } else {
                ("application/octet-stream", &output.stdout)
            };
            write!(connection,"HTTP/1.1 200 OK\r\nContent-Type: {mime}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",body.len()).unwrap();
            connection.write_all(body).unwrap();
        }
        drop(stalled);
    });
    let path = if hls { "index.m3u8" } else { "signal" };
    let url = Url::parse(&format!("http://{address}/{path}")).unwrap();
    let mut urls: Vec<_> = first
        .into_iter()
        .map(|path| url.join(path).unwrap())
        .chain([url.clone()])
        .collect();
    let cached = if matches!(expected, "FLAC" | "AAC") {
        vec![urls.remove(0)]
    } else {
        Vec::new()
    };
    let (sender, mut receiver) = mpsc::channel(QUEUE_CHUNKS);
    let state = Arc::new(StreamState::default());
    let producer = StreamInput {
        sender,
        state: state.clone(),
    };
    let consuming = async {
        let mut count = 0;
        let mut signal = false;
        while let Some(samples) = receiver.recv().await {
            count += samples.len();
            signal |= samples.iter().any(|sample| sample.abs() > 0.001);
        }
        assert!(
            count >= 95_000 && signal,
            "{expected} did not produce the reference signal: {count}"
        );
    };
    let resolve = || async {
        assert_ne!(
            expected, "AAC",
            "a working cached address must skip the lookup"
        );
        Ok(urls.clone())
    };
    let winner = RwLock::new(None);
    let (result, ()) = tokio::join!(
        producer.run(
            std::future::ready(cached),
            resolve,
            Duration::ZERO,
            Duration::from_secs(1),
            |played| {
                *winner.write().unwrap() = Some(played.clone());
            }
        ),
        consuming
    );
    assert!(result.is_ok(), "{expected}: {result:?}");
    assert_eq!(winner.into_inner().unwrap(), Some(url));
    let format = state.format().expect("input stream format");
    assert_eq!(format.codec, expected);
    assert_eq!(format.sample_rate, Some(44_100));
    if expected == "FLAC" {
        assert!(state.slow_start_label().unwrap().contains("ожидание аудио"));
    }
    server.join().unwrap();
}
