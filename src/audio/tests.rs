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

#[tokio::test]
async fn seeks_through_prefetched_and_already_played_frames() {
    let buffer = Arc::new(PcmBuffer::new(16, 4));
    let mut pcm = BufferedPcm::new(buffer.clone());
    assert_eq!(pcm.next(), Some(0.));
    assert_eq!(pcm.next(), Some(0.));
    assert_eq!(buffer.position(), 0);
    assert!(!buffer.seek(0));

    buffer.write(&[1., -1., 2., -2., 3., -3.]).await;
    assert!(buffer.seek(4));
    assert_eq!(buffer.position(), 4);
    assert!(!buffer.started());
    assert_eq!([pcm.next(), pcm.next()], [Some(3.), Some(-3.)]);
    assert!(buffer.started());
    assert!(!buffer.seek(6));

    buffer.close();
    assert!(buffer.seek(0));
    assert_eq!(
        pcm.by_ref().collect::<Vec<_>>(),
        [1., -1., 2., -2., 3., -3.]
    );
    assert!(!buffer.seek(0));
}

#[tokio::test]
async fn a_full_buffer_waits_for_playback_and_retains_recent_history() {
    let buffer = Arc::new(PcmBuffer::new(8, 4));
    let mut pcm = BufferedPcm::new(buffer.clone());
    buffer.write(&[1., -1., 2., -2., 3., -3., 4., -4.]).await;
    let mut write = std::pin::pin!(buffer.write(&[5., -5.]));
    std::future::poll_fn(|cx| {
        assert!(write.as_mut().poll(cx).is_pending());
        std::task::Poll::Ready(())
    })
    .await;

    assert_eq!(
        pcm.by_ref().take(6).collect::<Vec<_>>(),
        [1., -1., 2., -2., 3., -3.]
    );
    write.await;
    assert!(!buffer.seek(0));
    assert!(buffer.seek(2));
    buffer.close();
    assert_eq!(
        pcm.collect::<Vec<_>>(),
        [2., -2., 3., -3., 4., -4., 5., -5.]
    );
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

        let wav = Arc::new(wav);
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let host = listener.local_addr().unwrap();
        listener.set_nonblocking(true).unwrap();
        let done = Arc::new(AtomicBool::new(false));
        let server_done = done.clone();
        let server = thread::spawn(move || {
            let mut workers = Vec::new();
            while !server_done.load(Ordering::Relaxed) {
                let Ok((mut client, _)) = listener.accept() else {
                    thread::sleep(Duration::from_millis(10));
                    continue;
                };
                let wav = wav.clone();
                let worker_done = server_done.clone();
                workers.push(thread::spawn(move || {
                    // Accepted sockets inherit O_NONBLOCK from the listener on macOS/BSD.
                    client.set_nonblocking(false).unwrap();
                    client.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
                    client.set_write_timeout(Some(Duration::from_secs(2))).unwrap();
                    let mut headers = Vec::new();
                    let mut byte = [0];
                    while !headers.ends_with(b"\r\n\r\n") {
                        if client.read_exact(&mut byte).is_err() {
                            return;
                        }
                        headers.push(byte[0]);
                    }
                    let Ok(request) = String::from_utf8(headers) else {
                        return;
                    };
                    let requested_range = request.lines().find_map(|line| {
                        let (name, value) = line.split_once(':')?;
                        if !name.eq_ignore_ascii_case("range") {
                            return None;
                        }
                        let (start, end) = value.trim().strip_prefix("bytes=")?.split_once('-')?;
                        let start = start.parse::<usize>().ok()?;
                        let end = if end.is_empty() {
                            wav.len() - 1
                        } else {
                            end.parse::<usize>().ok()?.min(wav.len() - 1)
                        };
                        Some((start, end))
                    });
                    let (start, end) = requested_range.unwrap_or((0, wav.len() - 1));
                    if start > end {
                        let _ = write!(
                            client,
                            "HTTP/1.1 416 Range Not Satisfiable\r\nContent-Range: bytes */{}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                            wav.len()
                        );
                        return;
                    }
                    let response = if requested_range.is_some() {
                        format!(
                            "HTTP/1.1 206 Partial Content\r\nContent-Range: bytes {start}-{end}/{}\r\n",
                            wav.len()
                        )
                    } else {
                        "HTTP/1.1 200 OK\r\n".into()
                    };
                    let body = &wav[start..=end];
                    if write!(
                        client,
                        "{response}Content-Type: audio/wav\r\nAccept-Ranges: bytes\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                        body.len()
                    )
                    .is_err()
                    {
                        return;
                    }
                    if request.starts_with("GET /stalled ") {
                        let available = (44 + RATE as usize * 4 * 3).saturating_sub(start);
                        if available < body.len() {
                            let _ = client.write_all(&body[..available]);
                            while !worker_done.load(Ordering::Relaxed) {
                                thread::sleep(Duration::from_millis(10));
                            }
                            return;
                        }
                    }
                    let _ = client.write_all(body);
                }));
            }
            for worker in workers {
                let _ = worker.join();
            }
        });

        let first = Url::parse(&format!("http://{host}/stalled")).unwrap();
        let backup = first.join("backup").unwrap();
        let state = Arc::new(StreamState::default());
        let producer = StreamInput { state: state.clone() };
        let opened = RwLock::new(Vec::new());
        let initial = if known_backup { vec![first.clone(), backup.clone()] } else { vec![first.clone()] };
        let result = timeout(
            Duration::from_secs(16),
            producer.run(
                    std::future::ready(initial),
                    || async {
                        assert!(!known_backup, "the known backup should work without resolving again");
                        Ok(vec![backup.clone()])
                    },
                    Duration::ZERO, duration,
                    |url| opened.write().unwrap().push(url.clone()),
            ),
        ).await;
        done.store(true, Ordering::Relaxed);
        server.join().unwrap();
        let result = result.expect("decoder recovery timed out");
        assert!(result.is_ok(), "{result:?}");
        assert_eq!(*opened.read().unwrap(), vec![first, backup]);
        let mut pcm = BufferedPcm::new(state.pcm.clone());
        assert!(state.pcm.seek(5 * u64::from(RATE * u32::from(CHANNELS))));
        assert!(pcm.next().unwrap() < 0.);
        assert!(pcm.next().unwrap() < 0.);
        assert!(state.pcm.seek(0));
        let samples: Vec<_> = pcm.collect();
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
    let state = Arc::new(StreamState::default());
    let producer = StreamInput {
        state: state.clone(),
    };
    let resolve = || async {
        assert_ne!(
            expected, "AAC",
            "a working cached address must skip the lookup"
        );
        Ok(urls.clone())
    };
    let winner = RwLock::new(None);
    let result = producer
        .run(
            std::future::ready(cached),
            resolve,
            Duration::ZERO,
            Duration::from_secs(1),
            |played| {
                *winner.write().unwrap() = Some(played.clone());
            },
        )
        .await;
    assert!(result.is_ok(), "{expected}: {result:?}");
    let mut count = 0;
    let mut signal = false;
    for sample in BufferedPcm::new(state.pcm.clone()) {
        count += 1;
        signal |= sample.abs() > 0.001;
    }
    assert!(
        count >= 95_000 && signal,
        "{expected} did not produce the reference signal: {count}"
    );
    assert_eq!(winner.into_inner().unwrap(), Some(url));
    let format = state.format().expect("input stream format");
    assert_eq!(format.codec, expected);
    assert_eq!(format.sample_rate, Some(44_100));
    if expected == "FLAC" {
        assert!(state.slow_start_label().unwrap().contains("ожидание аудио"));
    }
    server.join().unwrap();
}
