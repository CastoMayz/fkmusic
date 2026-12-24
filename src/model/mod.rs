//! Domain types shared by services and the application.
mod catalogue;
mod matching;
mod platform;
mod playback;
mod settings;
mod urls;
mod wave;

pub(crate) use catalogue::{
    AccountProfile, ArtistPage, DislikedTrack, FavoriteChange, LibraryPage, PlaylistChange,
    PlaylistPage, PlaylistPrompt, SearchKind, SearchResults, Track, VkArtist, VkPlaylist,
    demo_playlist, demo_tracks,
};
pub(crate) use matching::{
    canonical_track_key, deduplicate_tracks, normalize_artist, normalize_title_and_version,
    tracks_equivalent,
};
pub(crate) use platform::{BrowseSource, Platform, SOUNDCLOUD_OWNER, WaveSource, YOUTUBE_OWNER};
pub(crate) use playback::{
    Line, Lyrics, Page, PlaybackCollection, PlayerScreen, Repeat, SkipDirection,
};
pub(crate) use settings::{
    AccentColor, AppIconChoice, AppSettings, CloseBehavior, SEEK_STEP_OPTIONS, SettingsTab,
    ThemeBase,
};
pub(crate) use urls::{checked_artwork, checked_url};
#[cfg(test)]
pub(crate) use wave::WaveOption;
pub(crate) use wave::{
    WaveCategory, WaveSettings, WaveTaste, demo_wave_settings, unified_wave_settings,
};

#[cfg(test)]
mod tests {
    use super::*;

    fn test_track(owner: &str, id: &str, artist: &str, title: &str, seconds: u32) -> Track {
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

    #[test]
    fn track_normalization_strips_noise_and_preserves_versions() {
        assert_eq!(normalize_artist("Ёжик feat. Гость (2025)"), "ежик");
        assert_eq!(normalize_artist("Artist A & Artist B"), "artist a");

        assert_eq!(
            normalize_title_and_version("Синий час (Official Music Video)"),
            ("синий час".into(), 0)
        );
        assert_eq!(
            normalize_title_and_version("Синий час [Explicit]"),
            ("синий час".into(), 0)
        );
        assert_eq!(
            normalize_title_and_version("Track (Club Remix)"),
            ("track".into(), 1)
        );
        assert_eq!(
            normalize_title_and_version("Track - Live"),
            ("track".into(), 2)
        );
        assert_ne!(
            normalize_title_and_version("Track").1,
            normalize_title_and_version("Track (Slowed & Reverb)").1
        );
        assert_eq!(
            normalize_title_and_version("Deliver Me").1,
            0,
            "live inside deliver must not trigger version flag"
        );
        assert_eq!(
            canonical_track_key(&test_track("1", "1", "", "Only Title", 10)),
            ""
        );
        assert_eq!(
            canonical_track_key(&test_track("1", "2", "Only Artist", "", 10)),
            ""
        );
    }

    #[test]
    fn deduplicate_tracks_respects_platform_priority_and_duration() {
        let yt = test_track(
            YOUTUBE_OWNER,
            "yt1",
            "Артист",
            "Тёплый свет (Official Audio)",
            184,
        );
        let vk = test_track("1", "10", "Артист feat. Другой", "Теплый свет", 181);
        let remix = test_track("soundcloud", "sc1", "Артист", "Тёплый свет (Remix)", 182);
        let long_diff = test_track(YOUTUBE_OWNER, "yt2", "Артист", "Тёплый свет", 250);

        assert!(tracks_equivalent(&yt, &vk));
        assert!(!tracks_equivalent(&yt, &remix));
        assert!(!tracks_equivalent(&yt, &long_diff));

        let deduped = deduplicate_tracks(
            vec![yt, vk.clone(), remix.clone(), long_diff.clone()],
            &[Platform::Vk, Platform::YouTube, Platform::SoundCloud],
        );
        assert_eq!(deduped.len(), 3);
        assert!(deduped[0].same(&vk));
        assert!(deduped[1].same(&remix));
        assert!(deduped[2].same(&long_diff));
    }

    #[test]
    fn old_app_settings_json_deserializes_with_aliases_and_defaults() {
        let legacy = r#"{
            "audio_device": null,
            "restore_last_track": false,
            "seek_step_secs": 10,
            "default_platform": "YouTube",
            "theme_base": "Oled",
            "accent": "Blue",
            "icon": "MatchTheme",
            "ambient_backdrop": true,
            "animations": false,
            "close_behavior": "Quit"
        }"#;
        let parsed: AppSettings = serde_json::from_str(legacy).unwrap();
        assert!(!parsed.sidebar_collapsed);
        assert_eq!(parsed.default_source, BrowseSource::YouTube);
        assert!(parsed.preload_adjacent_tracks);
        assert_eq!(parsed.last_wave_source, None);
        assert_eq!(parsed.last_library_source, None);
        assert_eq!(parsed.last_playlists_source, None);
        assert_eq!(parsed.last_search_source, None);
        assert!(!parsed.restore_last_track);
        assert_eq!(parsed.seek_step_secs, 10);
        assert_eq!(parsed.fk_wave_platforms, Platform::ALL);

        let local_legacy = r#"{"default_platform": "Local"}"#;
        let parsed_local: AppSettings = serde_json::from_str(local_legacy).unwrap();
        assert_eq!(parsed_local.default_source, BrowseSource::Fk);
        assert_eq!(parsed_local.fk_wave_platforms, Platform::ALL);
    }

    #[test]
    fn track_is_snippet_matches_word_boundaries_only() {
        let mut track = test_track("1", "1", "Artist", "Intro (Snippet)", 40);
        assert!(track.is_snippet());

        track.title = "Сниппет альбома".into();
        assert!(track.is_snippet());

        track.title = "Новый снипет — 2025".into();
        assert!(track.is_snippet());

        track.title = "Обычный трек".into();
        track.subtitle = Some("Snippet".into());
        assert!(track.is_snippet());

        track.title = "Sniper".into();
        track.subtitle = Some("Snip Version".into());
        assert!(!track.is_snippet());
    }

    #[test]
    fn fk_wave_platforms_sanitize_order_duplicates_and_min_two() {
        let reordered = AppSettings {
            fk_wave_platforms: vec![Platform::SoundCloud, Platform::Vk, Platform::SoundCloud],
            ..AppSettings::default()
        }
        .sanitized();
        assert_eq!(
            reordered.fk_wave_platforms,
            vec![Platform::Vk, Platform::SoundCloud]
        );
        assert!(reordered.fk_wave_has(Platform::Vk));
        assert!(!reordered.fk_wave_has(Platform::YouTube));
        assert!(!reordered.can_toggle_fk_wave_platform(Platform::Vk));
        assert!(reordered.can_toggle_fk_wave_platform(Platform::YouTube));

        let too_few = AppSettings {
            fk_wave_platforms: vec![Platform::YouTube],
            ..AppSettings::default()
        }
        .sanitized();
        assert_eq!(too_few.fk_wave_platforms, Platform::ALL);
    }
}
