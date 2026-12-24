use std::{
    collections::{BTreeMap, HashMap, HashSet},
    time::Duration,
};

use serde_json::Value;

use crate::model::{
    Platform, SearchKind, SearchResults, Track, WaveSettings, WaveTaste, canonical_track_key,
    demo_tracks, normalize_artist, normalize_title_and_version, tracks_equivalent,
};

use super::Source;

const MAX_COMBINED_TRACKS: usize = 24;
const MAX_SAME_PLATFORM_TAIL: usize = 2;
const SEED_SEARCH_TIMEOUT: Duration = Duration::from_secs(5);
const PROVIDER_TIMEOUT: Duration = Duration::from_secs(12);

/// Parameters passed to the local cross-platform wave orchestrator.
pub struct UnifiedWaveRequest {
    pub seed: Option<Track>,
    pub options: BTreeMap<String, Vec<String>>,
    pub append: bool,
    pub platforms: Vec<Platform>,
    pub youtube_headers: Option<Value>,
    pub soundcloud_user_id: Option<String>,
    pub exclude_keys: HashSet<String>,
    pub exclude_ids: Vec<String>,
    pub known_library_keys: HashSet<String>,
    pub taste: WaveTaste,
    pub previous_track: Option<Track>,
}

fn enabled_platforms(platforms: &[Platform]) -> Vec<Platform> {
    let enabled: Vec<Platform> = Platform::ALL
        .into_iter()
        .filter(|platform| platforms.contains(platform))
        .collect();
    if enabled.is_empty() {
        Platform::ALL.to_vec()
    } else {
        enabled
    }
}

pub(crate) fn track_blocked_from_wave(track: &Track, taste: &WaveTaste) -> bool {
    if track.is_snippet() || taste.disliked_keys.contains(&track.vk_key()) {
        return true;
    }
    let key = canonical_track_key(track);
    !key.is_empty() && taste.disliked_keys.contains(&key)
}

fn selected_option<'a>(
    options: &'a BTreeMap<String, Vec<String>>,
    category: &str,
) -> Option<&'a str> {
    options
        .get(category)
        .and_then(|values| values.first())
        .map(String::as_str)
}

fn option_keywords(option_id: &str) -> (&[&str], &[&str]) {
    match option_id {
        "energetic" => (
            &["energetic", "energy", "sport", "workout"],
            &[
                "бодр",
                "энерг",
                "драйв",
                "тренир",
                "спорт",
                "workout",
                "energy",
                "pump",
                "gym",
                "drive",
            ],
        ),
        "happy" => (
            &["happy", "fun", "party", "joy"],
            &[
                "весел",
                "радост",
                "позитив",
                "хорош",
                "вечерин",
                "feel good",
                "happy",
                "party",
                "upbeat",
            ],
        ),
        "calm" => (
            &["calm", "chill", "relax"],
            &[
                "спокой",
                "расслаб",
                "чил",
                "отдых",
                "сон",
                "мягк",
                "chill",
                "relax",
                "calm",
                "sleep",
                "unwind",
            ],
        ),
        "sad" => (
            &["sad", "melancholy"],
            &[
                "груст",
                "печал",
                "лирик",
                "меланх",
                "sad",
                "heartbreak",
                "blue",
            ],
        ),
        "focus" => (
            &["focus", "concentration", "calm"],
            &[
                "фокус",
                "концентр",
                "работ",
                "учеб",
                "спокой",
                "focus",
                "study",
                "concentration",
            ],
        ),
        "favorite" => (&["favorite", "favorites", "loved"], &["любим"]),
        "familiar" => (&["familiar", "known"], &["знаком"]),
        "discovery" => (
            &["discovery", "new", "unfamiliar"],
            &["нов", "открыт", "незнаком"],
        ),
        "ru" => (&["ru", "russian"], &["русск"]),
        "foreign" => (&["foreign", "intl", "english"], &["иностран", "зарубеж"]),
        "instrumental" => (
            &["instrumental", "without_words"],
            &[
                "без слов",
                "инструмент",
                "эмбиент",
                "классик",
                "instrumental",
                "ambient",
                "lo-fi",
                "lofi",
                "classical",
            ],
        ),
        _ => (&[], &[]),
    }
}

/// Maps universal `fk` wave chips to VK mix settings categories and option IDs.
pub fn map_vk_options(
    settings: &WaveSettings,
    options: &BTreeMap<String, Vec<String>>,
) -> BTreeMap<String, Vec<String>> {
    let mut mapped = BTreeMap::new();
    for chosen_id in options.values().flatten() {
        let (id_aliases, keywords) = option_keywords(chosen_id);
        let mut best: Option<(i32, String, String)> = None;
        for category in &settings.categories {
            for option in &category.options {
                let opt_id_lower = option.id.to_lowercase();
                let opt_title_lower = option.title.to_lowercase();
                let mut score = 0;
                if opt_id_lower == chosen_id.to_lowercase() {
                    score = 100;
                } else if id_aliases.iter().any(|alias| opt_id_lower == *alias) {
                    score = 80;
                } else if keywords
                    .iter()
                    .any(|kw| opt_title_lower.contains(kw) || opt_id_lower.contains(kw))
                {
                    score = 50;
                }
                if score > best.as_ref().map_or(0, |(best_score, _, _)| *best_score) {
                    best = Some((score, category.id.clone(), option.id.clone()));
                }
            }
        }
        if let Some((_, cat_id, opt_id)) = best {
            let entry: &mut Vec<String> = mapped.entry(cat_id).or_default();
            if !entry.contains(&opt_id) {
                entry.push(opt_id);
            }
        }
    }
    mapped
}

fn match_best_single_option(
    settings: &WaveSettings,
    options: &BTreeMap<String, Vec<String>>,
) -> Option<String> {
    let candidates = [
        selected_option(options, "mood"),
        selected_option(options, "language").filter(|lang| *lang == "instrumental"),
    ];
    for chosen in candidates.into_iter().flatten() {
        let (_, keywords) = option_keywords(chosen);
        let mut best: Option<(usize, String)> = None;
        for category in &settings.categories {
            let cat_lower = category.title.to_lowercase();
            for option in &category.options {
                let title_lower = option.title.to_lowercase();
                for (priority_idx, kw) in keywords.iter().enumerate() {
                    if title_lower.contains(kw) || cat_lower.contains(kw) {
                        let score = (keywords.len() - priority_idx) * 10
                            + usize::from(title_lower == *kw) * 5;
                        if score > best.as_ref().map_or(0, |(s, _)| *s) {
                            best = Some((score, option.id.clone()));
                        }
                    }
                }
            }
        }
        if let Some((_, id)) = best {
            return Some(id);
        }
    }
    None
}

/// Maps universal `fk` wave chips to a YouTube Music mood/genre `params` token.
pub fn map_youtube_mood(
    settings: &WaveSettings,
    options: &BTreeMap<String, Vec<String>>,
) -> Option<String> {
    match_best_single_option(settings, options)
}

/// Maps universal `fk` wave chips to a SoundCloud mixed-selection `option_id`.
pub fn map_soundcloud_option(
    settings: &WaveSettings,
    options: &BTreeMap<String, Vec<String>>,
) -> Option<String> {
    match_best_single_option(settings, options)
}

async fn resolve_seed_for_platform(
    source: &Source,
    seed: &Track,
    target: Platform,
) -> Option<Track> {
    if seed.platform() == target {
        return Some(seed.clone());
    }
    let query = format!("{} {}", seed.artist.trim(), seed.title.trim())
        .trim()
        .to_owned();
    if query.is_empty() {
        return None;
    }
    let Ok(Ok(SearchResults::Tracks(candidates))) = tokio::time::timeout(
        SEED_SEARCH_TIMEOUT,
        source.search(target, query, SearchKind::Tracks),
    )
    .await
    else {
        return None;
    };
    if let Some(exact) = candidates
        .iter()
        .find(|candidate| tracks_equivalent(seed, candidate))
    {
        return Some(exact.clone());
    }
    let (wanted_title, _) = normalize_title_and_version(&seed.title);
    let wanted_artist = normalize_artist(&seed.artist);
    candidates
        .into_iter()
        .find(|candidate| {
            let (title, _) = normalize_title_and_version(&candidate.title);
            let artist = normalize_artist(&candidate.artist);
            !wanted_title.is_empty()
                && title == wanted_title
                && !wanted_artist.is_empty()
                && (artist == wanted_artist
                    || artist.contains(&wanted_artist)
                    || wanted_artist.contains(&artist))
        })
}

fn pick_effective_seed(request: &UnifiedWaveRequest) -> Option<Track> {
    if let Some(seed) = &request.seed {
        return Some(seed.clone());
    }
    // Provider radio/seed endpoints override mood/language options, so only use a
    // taste seed when no mood or language filter is active.
    let has_mood_or_lang = selected_option(&request.options, "mood").is_some()
        || selected_option(&request.options, "language").is_some();
    let diversity = selected_option(&request.options, "diversity");
    if has_mood_or_lang || diversity == Some("discovery") {
        return None;
    }
    let valid_seeds: Vec<&Track> = request
        .taste
        .seeds
        .iter()
        .filter(|track| !track_blocked_from_wave(track, &request.taste))
        .collect();
    if valid_seeds.is_empty() {
        return None;
    }
    if diversity == Some("favorite") || fastrand::u8(0..10) < 6 {
        let idx = fastrand::usize(..valid_seeds.len().min(12));
        return Some(valid_seeds[idx].clone());
    }
    None
}

/// Queries all available platforms concurrently, deduplicates, scores, and interleaves results.
pub async fn generate(source: &Source, request: UnifiedWaveRequest) -> Result<Vec<Track>, String> {
    if source.is_demo() {
        return Ok(demo_tracks()
            .into_iter()
            .filter(|track| !track_blocked_from_wave(track, &request.taste))
            .collect());
    }

    let enabled = enabled_platforms(&request.platforms);
    let use_vk = enabled.contains(&Platform::Vk);
    let use_yt = enabled.contains(&Platform::YouTube);
    let use_sc = enabled.contains(&Platform::SoundCloud);

    let seed = pick_effective_seed(&request);
    let has_vk = source.has_vk_library();
    let yt_headers = request.youtube_headers.clone();
    let sc_user_id = request.soundcloud_user_id.clone();
    let options = &request.options;
    let append = request.append;
    let exclude_ids = &request.exclude_ids;

    let vk_future = async {
        if !use_vk {
            return Ok(Vec::new());
        }
        if !has_vk {
            return Err("ВК не подключён".to_owned());
        }
        let vk_seed = match &seed {
            Some(seed) => resolve_seed_for_platform(source, seed, Platform::Vk).await,
            None => None,
        };
        if seed.is_some() && vk_seed.is_none() {
            // If an explicit track-mix seed couldn't be matched on VK, skip VK instead of
            // falling back to an unrelated general feed.
            if request.seed.is_some() {
                return Ok(Vec::new());
            }
        }
        let (mix_id, vk_options) = if vk_seed.is_none() && !options.is_empty() {
            match source.cached_wave_settings(Platform::Vk, None).await {
                Ok(settings) => (settings.mix_id.clone(), map_vk_options(&settings, options)),
                Err(_) => (None, BTreeMap::new()),
            }
        } else {
            (None, BTreeMap::new())
        };
        tokio::time::timeout(
            PROVIDER_TIMEOUT,
            source.wave(
                Platform::Vk,
                vk_seed,
                mix_id,
                vk_options,
                append,
                None,
                None,
                Vec::new(),
            ),
        )
        .await
        .map_err(|_| "ВК не ответил вовремя".to_owned())?
    };

    let yt_future = async {
        if !use_yt {
            return Ok(Vec::new());
        }
        let yt_seed = match &seed {
            Some(seed) => resolve_seed_for_platform(source, seed, Platform::YouTube).await,
            None => None,
        };
        if request.seed.is_some() && yt_seed.is_none() {
            return Ok(Vec::new());
        }
        let mut yt_options = BTreeMap::new();
        if yt_seed.is_none()
            && (selected_option(options, "mood").is_some()
                || selected_option(options, "language") == Some("instrumental"))
            && let Ok(settings) = source
                .cached_wave_settings(Platform::YouTube, yt_headers.clone())
                .await
            && let Some(params) = map_youtube_mood(&settings, options)
        {
            yt_options.insert("mood".into(), vec![params]);
        }
        tokio::time::timeout(
            PROVIDER_TIMEOUT,
            source.wave(
                Platform::YouTube,
                yt_seed,
                None,
                yt_options,
                append,
                yt_headers,
                None,
                exclude_ids.clone(),
            ),
        )
        .await
        .map_err(|_| "YouTube Music не ответил вовремя".to_owned())?
    };

    let sc_future = async {
        if !use_sc {
            return Ok(Vec::new());
        }
        let sc_seed = match &seed {
            Some(seed) => resolve_seed_for_platform(source, seed, Platform::SoundCloud).await,
            None => None,
        };
        if request.seed.is_some() && sc_seed.is_none() {
            return Ok(Vec::new());
        }
        let mut sc_options = BTreeMap::new();
        if sc_seed.is_none()
            && (selected_option(options, "mood").is_some()
                || selected_option(options, "language") == Some("instrumental"))
            && let Ok(settings) = source.cached_wave_settings(Platform::SoundCloud, None).await
            && let Some(opt_id) = map_soundcloud_option(&settings, options)
        {
            sc_options.insert("selection".into(), vec![opt_id]);
        }
        tokio::time::timeout(
            PROVIDER_TIMEOUT,
            source.wave(
                Platform::SoundCloud,
                sc_seed,
                None,
                sc_options,
                append,
                None,
                sc_user_id,
                exclude_ids.clone(),
            ),
        )
        .await
        .map_err(|_| "SoundCloud не ответил вовремя".to_owned())?
    };

    let (vk_res, yt_res, sc_res) = tokio::join!(vk_future, yt_future, sc_future);
    let mut buckets = Vec::new();
    let mut errors = Vec::new();
    for (platform, result) in [
        (Platform::Vk, vk_res),
        (Platform::YouTube, yt_res),
        (Platform::SoundCloud, sc_res),
    ] {
        match result {
            Ok(tracks) if !tracks.is_empty() && enabled.contains(&platform) => {
                buckets.push((platform, tracks));
            }
            Ok(_) => {}
            Err(error) if (platform != Platform::Vk || has_vk) && enabled.contains(&platform) => {
                errors.push(error);
            }
            Err(_) => {}
        }
    }

    let combined = combine_candidates(buckets, &request);
    if combined.is_empty() {
        return Err(errors
            .into_iter()
            .next()
            .unwrap_or_else(|| "Общая волна не смогла подобрать новые треки.".into()));
    }
    Ok(combined)
}

/// Filters, deduplicates across platforms, scores by taste/options, and interleaves tracks.
pub fn combine_candidates(
    buckets: Vec<(Platform, Vec<Track>)>,
    request: &UnifiedWaveRequest,
) -> Vec<Track> {
    combine_candidates_with_jitter(buckets, request, true)
}

fn combine_candidates_with_jitter(
    buckets: Vec<(Platform, Vec<Track>)>,
    request: &UnifiedWaveRequest,
    with_jitter: bool,
) -> Vec<Track> {
    let mut filtered = filter_buckets(&buckets, request, true);
    if filtered.iter().all(|(_, list)| list.is_empty()) {
        filtered = filter_buckets(&buckets, request, false);
    }

    let language = selected_option(&request.options, "language");
    let diversity = selected_option(&request.options, "diversity");
    let mut by_platform: HashMap<Platform, Vec<(Track, f32)>> = HashMap::new();
    for (rank, track) in filtered.into_iter().flat_map(|(_, items)| items) {
        let mut score = -(rank as f32) * 0.28;
        let artist_key = normalize_artist(&track.artist);
        let artist_taste = request
            .taste
            .artist_scores
            .get(&artist_key)
            .copied()
            .unwrap_or(0.0);
        score += artist_taste * 0.6;
        match request
            .taste
            .disliked_artist_counts
            .get(&artist_key)
            .copied()
            .unwrap_or(0)
        {
            0 => {}
            1 => score -= 2.5,
            _ => score -= 8.0,
        }

        let canonical = canonical_track_key(&track);
        let in_library = (!canonical.is_empty() && request.known_library_keys.contains(&canonical))
            || request.known_library_keys.contains(&track.vk_key());

        if let Some(lang) = language {
            score += language_score(&track, lang);
        }
        if let Some(div) = diversity {
            score += diversity_score(&track, div, in_library, artist_taste);
        }
        if with_jitter {
            score += fastrand::f32() * 0.45;
        }
        by_platform
            .entry(track.platform())
            .or_default()
            .push((track, score));
    }

    for list in by_platform.values_mut() {
        list.sort_by(|a, b| b.1.total_cmp(&a.1));
    }

    interleave_platforms(
        by_platform,
        &enabled_platforms(&request.platforms),
        request.previous_track.as_ref(),
    )
}

fn filter_buckets(
    buckets: &[(Platform, Vec<Track>)],
    request: &UnifiedWaveRequest,
    apply_cooldown: bool,
) -> Vec<(Platform, Vec<(usize, Track)>)> {
    let enabled = enabled_platforms(&request.platforms);
    buckets
        .iter()
        .map(|(platform, tracks)| {
            if !enabled.contains(platform) {
                return (*platform, Vec::new());
            }
            let kept = tracks
                .iter()
                .enumerate()
                .filter(|(_, track)| {
                    if track_blocked_from_wave(track, &request.taste) {
                        return false;
                    }
                    if request.exclude_keys.contains(&track.vk_key()) {
                        return false;
                    }
                    let key = canonical_track_key(track);
                    if !key.is_empty() && request.exclude_keys.contains(&key) {
                        return false;
                    }
                    if apply_cooldown
                        && !key.is_empty()
                        && request.taste.cooldown_keys.contains(&key)
                    {
                        return false;
                    }
                    true
                })
                .map(|(idx, track)| (idx, track.clone()))
                .collect();
            (*platform, kept)
        })
        .collect()
}

fn language_score(track: &Track, language: &str) -> f32 {
    let has_cyrillic = contains_cyrillic(&track.title) || contains_cyrillic(&track.artist);
    let has_latin = contains_latin(&track.title) || contains_latin(&track.artist);
    match language {
        "ru" => {
            if has_cyrillic {
                2.0
            } else if !track.platform().is_vk() {
                -1.2
            } else {
                -0.4
            }
        }
        "foreign" => {
            if has_cyrillic {
                -1.5
            } else if has_latin {
                1.5
            } else {
                0.0
            }
        }
        "instrumental" => {
            let haystack = format!(
                "{} {} {}",
                track.title,
                track.subtitle.as_deref().unwrap_or(""),
                track.artist
            )
            .to_lowercase();
            let instrumental = [
                "instrumental",
                "инструментал",
                "минус",
                "ambient",
                "lo-fi",
                "lofi",
                "beats",
                "ost",
                "soundtrack",
                "classical",
                "piano",
                "orchestra",
            ]
            .iter()
            .any(|marker| haystack.contains(marker));
            if instrumental { 1.5 } else { 0.0 }
        }
        _ => 0.0,
    }
}

fn diversity_score(
    track: &Track,
    diversity: &str,
    in_library: bool,
    artist_taste: f32,
) -> f32 {
    match diversity {
        "favorite" => {
            if in_library || track.vk_liked == Some(true) || artist_taste > 0.5 {
                1.8
            } else {
                0.0
            }
        }
        "discovery" => {
            if in_library || track.vk_liked == Some(true) {
                -3.0
            } else {
                0.5
            }
        }
        "familiar" if in_library => 0.6,
        _ => 0.0,
    }
}

fn interleave_platforms(
    mut by_platform: HashMap<Platform, Vec<(Track, f32)>>,
    order: &[Platform],
    previous_track: Option<&Track>,
) -> Vec<Track> {
    let mut result = Vec::with_capacity(MAX_COMBINED_TRACKS);
    let mut used_platforms = HashSet::new();
    let mut streak = 0;
    let mut last_platform = previous_track.map(Track::platform);
    let mut last_artist = previous_track.map(|track| normalize_artist(&track.artist));
    let mut cursor = last_platform
        .and_then(|platform| order.iter().position(|&item| item == platform))
        .map_or(0, |index| (index + 1) % order.len());

    while result.len() < MAX_COMBINED_TRACKS {
        let picked = (0..order.len()).find_map(|offset| {
            let index = (cursor + offset) % order.len();
            let platform = order[index];
            let bucket = by_platform.get(&platform)?;
            (!bucket.is_empty()).then_some((index, platform))
        });
        let Some((index, platform)) = picked else {
            break;
        };

        if Some(platform) == last_platform {
            if used_platforms.len() > 1 && streak >= MAX_SAME_PLATFORM_TAIL {
                // Refill soon once a mixed batch runs out of alternatives.
                break;
            }
            streak += 1;
        } else {
            streak = 1;
        }

        let bucket = by_platform
            .get_mut(&platform)
            .expect("selected platform has candidates");
        let different_artist = bucket.iter().take(3).position(|(track, _)| {
            let artist = normalize_artist(&track.artist);
            artist.is_empty() || last_artist.as_deref() != Some(artist.as_str())
        });
        let (track, _) = bucket.remove(different_artist.unwrap_or(0));
        // Keep alternate copies available until the track is placed in the queue.
        let key = canonical_track_key(&track);
        for bucket in by_platform.values_mut() {
            bucket.retain(|(candidate, _)| {
                !candidate.same(&track) && (key.is_empty() || canonical_track_key(candidate) != key)
            });
        }
        used_platforms.insert(platform);
        last_platform = Some(platform);
        last_artist = Some(normalize_artist(&track.artist));
        result.push(track);
        cursor = (index + 1) % order.len();
    }

    result
}

fn contains_cyrillic(input: &str) -> bool {
    input
        .chars()
        .any(|ch| ('\u{0400}'..='\u{04FF}').contains(&ch))
}

fn contains_latin(input: &str) -> bool {
    input.chars().any(|ch| ch.is_ascii_alphabetic())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{SOUNDCLOUD_OWNER, YOUTUBE_OWNER, WaveCategory, WaveOption, demo_wave_settings};

    fn make_track(owner: &str, id: &str, artist: &str, title: &str, seconds: u32) -> Track {
        Track {
            owner: owner.into(),
            id: id.into(),
            title: title.into(),
            artist: artist.into(),
            seconds,
            subtitle: None,
            artwork: None,
            artwork_alternates: Vec::new(),
            album: None,
            vk_liked: None,
            release_id: None,
            artists: Vec::new(),
            playlist_item_id: None,
        }
    }

    fn base_request() -> UnifiedWaveRequest {
        UnifiedWaveRequest {
            seed: None,
            options: BTreeMap::new(),
            append: false,
            youtube_headers: None,
            soundcloud_user_id: None,
            platforms: Platform::ALL.to_vec(),
            exclude_keys: HashSet::new(),
            exclude_ids: Vec::new(),
            known_library_keys: HashSet::new(),
            taste: WaveTaste::default(),
            previous_track: None,
        }
    }

    #[test]
    fn maps_universal_options_to_vk_youtube_and_soundcloud() {
        let vk_settings = demo_wave_settings();
        let mut chosen = BTreeMap::new();
        chosen.insert("mood".into(), vec!["calm".into()]);
        chosen.insert("diversity".into(), vec!["discovery".into()]);
        chosen.insert("language".into(), vec!["ru".into()]);

        let vk_mapped = map_vk_options(&vk_settings, &chosen);
        assert_eq!(vk_mapped["mood"], vec!["calm"]);
        assert_eq!(vk_mapped["diversity"], vec!["discovery"]);
        assert_eq!(vk_mapped["language"], vec!["ru"]);

        let yt_settings = WaveSettings {
            mix_id: None,
            categories: vec![WaveCategory {
                id: "Настроения".into(),
                title: "Настроения".into(),
                multi: false,
                options: vec![
                    WaveOption {
                        id: "p_chill".into(),
                        title: "Расслабление".into(),
                        selected: false,
                    },
                    WaveOption {
                        id: "p_energy".into(),
                        title: "Энергия".into(),
                        selected: false,
                    },
                ],
            }],
        };
        assert_eq!(map_youtube_mood(&yt_settings, &chosen).as_deref(), Some("p_chill"));

        let sc_settings = WaveSettings {
            mix_id: None,
            categories: vec![WaveCategory {
                id: "sc:moods".into(),
                title: "Moods".into(),
                multi: false,
                options: vec![
                    WaveOption {
                        id: "sp:soundcloud:chill".into(),
                        title: "Chill & Ambient".into(),
                        selected: false,
                    },
                    WaveOption {
                        id: "sp:soundcloud:workout".into(),
                        title: "Workout".into(),
                        selected: false,
                    },
                ],
            }],
        };
        assert_eq!(
            map_soundcloud_option(&sc_settings, &chosen).as_deref(),
            Some("sp:soundcloud:chill")
        );
    }

    #[test]
    fn combine_candidates_deduplicates_filters_scores_and_interleaves() {
        let vk_shared = make_track("1", "100", "Артист Один", "Общий хит", 200);
        let yt_shared = make_track(YOUTUBE_OWNER, "yt100", "Артист Один", "Общий хит (Audio)", 202);
        let vk_second = make_track("1", "101", "Артист Один", "Второй трек", 180);
        let vk_cool = make_track("1", "102", "Скрытый", "Пропущенный", 190);
        let yt_ru = make_track(YOUTUBE_OWNER, "yt101", "Кириллица", "Русская песня", 210);
        let sc_latin = make_track(SOUNDCLOUD_OWNER, "sc100", "Synth Wave", "Neon Drive", 205);
        let sc_excl = make_track(SOUNDCLOUD_OWNER, "sc101", "Banned", "Already Seen", 195);

        let mut req = base_request();
        req.exclude_keys.insert(sc_excl.vk_key());
        req.taste
            .cooldown_keys
            .insert(canonical_track_key(&vk_cool));
        req.taste
            .artist_scores
            .insert(normalize_artist("Synth Wave"), 3.0);
        req.options.insert("language".into(), vec!["ru".into()]);

        let result = combine_candidates_with_jitter(
            vec![
                (Platform::Vk, vec![vk_shared.clone(), vk_second, vk_cool.clone()]),
                (Platform::YouTube, vec![yt_shared, yt_ru.clone()]),
                (Platform::SoundCloud, vec![sc_latin.clone(), sc_excl.clone()]),
            ],
            &req,
            false,
        );

        assert!(!result.iter().any(|track| track.same(&sc_excl)));
        assert!(!result.iter().any(|track| track.same(&vk_cool)));
        // The VK copy was selected first, so the YouTube copy is dropped.
        let shared_hits: Vec<_> = result
            .iter()
            .filter(|track| tracks_equivalent(track, &vk_shared))
            .collect();
        assert_eq!(shared_hits.len(), 1);
        assert!(shared_hits[0].same(&vk_shared));

        // Platforms interleave instead of dumping all VK tracks first.
        assert_ne!(result[0].platform(), result[1].platform());
        // No two consecutive tracks by the same artist when avoidable.
        for pair in result.windows(2) {
            assert_ne!(
                normalize_artist(&pair[0].artist),
                normalize_artist(&pair[1].artist)
            );
        }

        // Cooldown fallback returns cooled track if nothing else survives.
        let mut fallback_req = base_request();
        fallback_req
            .taste
            .cooldown_keys
            .insert(canonical_track_key(&vk_cool));
        let fallback = combine_candidates_with_jitter(
            vec![(Platform::Vk, vec![vk_cool.clone()])],
            &fallback_req,
            false,
        );
        assert_eq!(fallback.len(), 1);
        assert!(fallback[0].same(&vk_cool));
    }

    #[test]
    fn refill_uses_an_alternate_copy_and_limits_the_single_platform_tail() {
        let previous = make_track("1", "last", "Last Artist", "Previous", 200);
        let vk_shared = make_track("1", "shared", "Shared Artist", "Shared", 200);
        let yt_shared = make_track(YOUTUBE_OWNER, "yt1", "Shared Artist", "Shared (Audio)", 202);
        let mut vk_tracks = vec![vk_shared.clone()];
        vk_tracks.extend((0..6).map(|id| {
            make_track(
                "1",
                &id.to_string(),
                "Other Artist",
                &format!("Song {id}"),
                200,
            )
        }));
        let mut request = base_request();
        request.previous_track = Some(previous);

        let result = combine_candidates_with_jitter(
            vec![
                (Platform::Vk, vk_tracks.clone()),
                (Platform::YouTube, vec![yt_shared.clone()]),
            ],
            &request,
            false,
        );

        assert!(result[0].same(&yt_shared));
        assert!(!result.iter().any(|track| track.same(&vk_shared)));
        assert_eq!(result.len(), 3);
        assert!(result[1..].iter().all(|track| track.platform().is_vk()));

        let single_platform =
            combine_candidates_with_jitter(vec![(Platform::Vk, vk_tracks)], &request, false);
        assert_eq!(single_platform.len(), 7);
    }

    #[test]
    fn alternate_platform_is_used_even_if_its_next_track_has_the_same_artist() {
        let previous = make_track("1", "last", "Shared Artist", "Previous", 200);
        let vk = make_track("1", "next", "Other Artist", "Next", 200);
        let youtube = make_track(YOUTUBE_OWNER, "yt1", "Shared Artist", "Another", 200);
        let soundcloud = make_track(SOUNDCLOUD_OWNER, "sc1", "Third Artist", "New Song", 200);
        let mut request = base_request();
        request.previous_track = Some(previous);

        let result = combine_candidates_with_jitter(
            vec![
                (Platform::Vk, vec![vk]),
                (Platform::YouTube, vec![youtube.clone()]),
                (Platform::SoundCloud, vec![soundcloud]),
            ],
            &request,
            false,
        );

        assert!(result[0].same(&youtube));
    }

    #[test]
    fn combine_candidates_enforces_platforms_snippets_and_dislikes_even_on_fallback() {
        let vk_snippet = make_track("1", "10", "Demo Artist", "Preview (Snippet)", 40);
        let yt_disliked = make_track(YOUTUBE_OWNER, "yt1", "Bad Artist", "Bad Track", 180);
        let sc_cross_disliked = make_track(SOUNDCLOUD_OWNER, "sc1", "Bad Artist", "Bad Track", 182);
        let yt_ok = make_track(YOUTUBE_OWNER, "yt2", "Good Artist", "Clean Track", 200);
        let sc_penalized = make_track(SOUNDCLOUD_OWNER, "sc2", "Noisy Band", "Track A", 190);
        let sc_clean = make_track(SOUNDCLOUD_OWNER, "sc3", "Synth Artist", "Track B", 195);
        let vk_disabled = make_track("1", "11", "VK Only", "Should Be Filtered", 210);

        let mut req = base_request();
        req.platforms = vec![Platform::YouTube, Platform::SoundCloud];
        req.taste.disliked_keys.insert(yt_disliked.vk_key());
        req.taste
            .disliked_keys
            .insert(canonical_track_key(&yt_disliked));
        req.taste
            .disliked_artist_counts
            .insert(normalize_artist("Noisy Band"), 2);

        let result = combine_candidates_with_jitter(
            vec![
                (Platform::Vk, vec![vk_snippet.clone(), vk_disabled]),
                (Platform::YouTube, vec![yt_disliked.clone(), yt_ok.clone()]),
                (
                    Platform::SoundCloud,
                    vec![sc_cross_disliked, sc_penalized.clone(), sc_clean.clone()],
                ),
            ],
            &req,
            false,
        );

        assert!(!result.iter().any(|track| track.platform().is_vk()));
        assert!(!result.iter().any(|track| track.same(&yt_disliked)));
        assert!(!result.iter().any(|track| track.id == "sc1"));
        assert!(result.iter().any(|track| track.same(&yt_ok)));
        let clean_pos = result.iter().position(|track| track.same(&sc_clean)).unwrap();
        let pen_pos = result
            .iter()
            .position(|track| track.same(&sc_penalized))
            .unwrap();
        assert!(clean_pos < pen_pos);

        // Cooldown fallback still drops snippets and disliked tracks.
        let mut strict_req = base_request();
        strict_req.taste.disliked_keys.insert(yt_disliked.vk_key());
        strict_req
            .taste
            .cooldown_keys
            .insert(canonical_track_key(&yt_ok));
        let only_blocked = combine_candidates_with_jitter(
            vec![
                (Platform::Vk, vec![vk_snippet]),
                (Platform::YouTube, vec![yt_disliked]),
            ],
            &strict_req,
            false,
        );
        assert!(only_blocked.is_empty());
    }
}
