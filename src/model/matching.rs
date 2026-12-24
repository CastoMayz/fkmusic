use super::{Platform, Track};

pub fn normalize_artist(raw: &str) -> String {
    let lower = raw.trim().to_lowercase().replace('ё', "е");
    let stripped = strip_bracketed_all(&lower);
    let mut head = stripped.as_str();
    for marker in [
        " feat.",
        " feat ",
        " ft.",
        " ft ",
        " featuring ",
        " prod. by",
        " prod by",
        " prod.",
        " x ",
        " × ",
        ",",
        "&",
        ";",
    ] {
        if let Some(pos) = head.find(marker) {
            head = &head[..pos];
        }
    }
    clean_words(head)
}

pub fn normalize_title_and_version(raw: &str) -> (String, u8) {
    let lower = raw.trim().to_lowercase().replace('ё', "е");
    let version_bits = detect_version_bits(&lower);
    let without_brackets = strip_noise_or_version_brackets(&lower);
    let mut head = without_brackets.as_str();
    for marker in [
        " feat.",
        " feat ",
        " ft.",
        " ft ",
        " featuring ",
        " prod. by",
        " prod.",
    ] {
        if let Some(pos) = head.find(marker) {
            head = &head[..pos];
        }
    }
    let mut words: Vec<&str> = Vec::new();
    let cleaned = clean_words(head);
    for token in cleaned.split_whitespace() {
        words.push(token);
    }
    // Strip trailing noise/version tokens so "Song - Live" and "Song (Live)" match.
    while let Some(&last) = words.last() {
        if is_trailing_noise_token(last) || is_version_token(last) {
            words.pop();
        } else {
            break;
        }
    }
    // Also strip known multi-word trailing tails like "official music video", "sped up", "speed up".
    let result = if words.is_empty() {
        cleaned
    } else {
        words.join(" ")
    };
    (result, version_bits)
}

pub fn canonical_track_key(track: &Track) -> String {
    let artist = normalize_artist(&track.artist);
    let (title, version_bits) = normalize_title_and_version(&track.title);
    if artist.is_empty() || title.is_empty() {
        return String::new();
    }
    format!("{artist}|{title}|{version_bits}")
}

pub fn tracks_equivalent(a: &Track, b: &Track) -> bool {
    if a.same(b) {
        return true;
    }
    let artist_a = normalize_artist(&a.artist);
    let artist_b = normalize_artist(&b.artist);
    if artist_a.is_empty() || artist_a != artist_b {
        return false;
    }
    let (title_a, bits_a) = normalize_title_and_version(&a.title);
    let (title_b, bits_b) = normalize_title_and_version(&b.title);
    if title_a.is_empty() || title_a != title_b || bits_a != bits_b {
        return false;
    }
    if a.seconds > 0 && b.seconds > 0 {
        a.seconds.abs_diff(b.seconds) <= 8
    } else {
        true
    }
}

pub fn deduplicate_tracks(tracks: Vec<Track>, priority: &[Platform]) -> Vec<Track> {
    let rank = |platform: Platform| {
        priority
            .iter()
            .position(|item| *item == platform)
            .unwrap_or(usize::MAX)
    };
    let mut out: Vec<Track> = Vec::with_capacity(tracks.len());
    for candidate in tracks {
        if let Some(existing) = out
            .iter_mut()
            .find(|existing| tracks_equivalent(existing, &candidate))
        {
            if rank(candidate.platform()) < rank(existing.platform()) {
                *existing = candidate;
            }
        } else {
            out.push(candidate);
        }
    }
    out
}

fn strip_bracketed_all(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut depth_round = 0usize;
    let mut depth_square = 0usize;
    for ch in input.chars() {
        match ch {
            '(' => depth_round += 1,
            ')' if depth_round > 0 => depth_round -= 1,
            '[' => depth_square += 1,
            ']' if depth_square > 0 => depth_square -= 1,
            _ if depth_round == 0 && depth_square == 0 => out.push(ch),
            _ => {}
        }
    }
    out
}

fn strip_noise_or_version_brackets(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut chars = input.char_indices().peekable();
    while let Some((_, ch)) = chars.next() {
        if ch == '(' || ch == '[' {
            let close = if ch == '(' { ')' } else { ']' };
            let mut inner = String::new();
            let mut closed = false;
            for (_, next_ch) in chars.by_ref() {
                if next_ch == close {
                    closed = true;
                    break;
                }
                inner.push(next_ch);
            }
            if !closed || !bracket_has_noise_or_version(&inner) {
                out.push(' ');
                out.push_str(&inner);
                out.push(' ');
            }
        } else {
            out.push(ch);
        }
    }
    out
}

fn bracket_has_noise_or_version(inner: &str) -> bool {
    let cleaned = clean_words(inner);
    if cleaned.is_empty() {
        return true;
    }
    if detect_version_bits(inner) != 0 {
        return true;
    }
    let tokens: Vec<&str> = cleaned.split_whitespace().collect();
    if tokens
        .first()
        .is_some_and(|first| matches!(*first, "feat" | "ft" | "featuring" | "prod" | "with"))
    {
        return true;
    }
    tokens.iter().any(|token| is_trailing_noise_token(token))
}

fn detect_version_bits(input: &str) -> u8 {
    let cleaned = clean_words(input);
    let mut bits = 0u8;
    let mut prev = "";
    for token in cleaned.split_whitespace() {
        if matches!(token, "remix" | "ремикс" | "rmx" | "vip") {
            bits |= 1 << 0;
        }
        if matches!(token, "live" | "лайв" | "концерт") {
            bits |= 1 << 1;
        }
        if token == "acoustic" || token.starts_with("акустик") {
            bits |= 1 << 2;
        }
        if matches!(token, "slowed" | "reverb" | "nightcore")
            || (token == "up" && matches!(prev, "sped" | "speed"))
        {
            bits |= 1 << 3;
        }
        if matches!(token, "cover" | "кавер") {
            bits |= 1 << 4;
        }
        if matches!(
            token,
            "instrumental" | "инструментал" | "минус" | "minus" | "karaoke" | "караоке"
        ) {
            bits |= 1 << 5;
        }
        if matches!(token, "demo" | "демо") {
            bits |= 1 << 6;
        }
        prev = token;
    }
    bits
}

fn is_version_token(token: &str) -> bool {
    matches!(
        token,
        "remix"
            | "ремикс"
            | "rmx"
            | "vip"
            | "live"
            | "лайв"
            | "концерт"
            | "acoustic"
            | "slowed"
            | "sped"
            | "speed"
            | "up"
            | "reverb"
            | "nightcore"
            | "cover"
            | "кавер"
            | "instrumental"
            | "инструментал"
            | "минус"
            | "minus"
            | "karaoke"
            | "караоке"
            | "demo"
            | "демо"
            | "version"
            | "версия"
            | "edit"
    ) || token.starts_with("акустик")
}

fn is_trailing_noise_token(token: &str) -> bool {
    matches!(
        token,
        "official"
            | "video"
            | "audio"
            | "music"
            | "lyric"
            | "lyrics"
            | "remaster"
            | "remastered"
            | "explicit"
            | "clean"
            | "hd"
            | "4k"
            | "visualizer"
            | "clip"
            | "клип"
            | "премьера"
            | "radio"
    )
}

fn clean_words(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut last_space = true;
    for ch in input.chars() {
        if ch.is_alphanumeric() {
            out.push(ch);
            last_space = false;
        } else if !last_space {
            out.push(' ');
            last_space = true;
        }
    }
    if out.ends_with(' ') {
        out.pop();
    }
    out
}
