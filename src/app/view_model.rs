use std::{
    collections::BTreeMap,
    sync::Arc,
    time::{Duration, Instant},
};

use crate::{
    artwork::Palette,
    audio::AudioMeter,
    desktop::{self, EnvironmentInfo, IconVariant},
    library::{Entry, LastPlayback},
    model::{
        AccentColor, AccountProfile, AppSettings, BrowseSource, DislikedTrack, Lyrics, Page,
        Platform, PlaybackCollection, PlayerScreen, PlaylistPrompt, Repeat, SettingsTab, ThemeBase,
        Track, VkArtist, VkPlaylist, WaveCategory, WaveSource,
    },
    search::Section,
};

use super::{
    App, Message,
    catalogue::{Action as CatalogueAction, Detail, Target},
    transition::{
        LocalPlaylistSnapshot, OutgoingPage, PageFrame, PageTransition, PlayerTransition,
        SlideClock,
    },
};

pub struct ServiceStatus {
    pub vk_online: bool,
    pub vk_demo: bool,
    pub vk_has_library: bool,
    pub vk_owner: Option<String>,
    pub youtube_connected: bool,
    pub soundcloud_connected: bool,
}

pub struct PlaybackView<'a> {
    pub track: Option<&'a Track>,
    pub active_track: Option<&'a Track>,
    pub playing: bool,
    pub has_audio: bool,
    pub buffering: bool,
    pub position: Duration,
    pub seek_preview: Option<f32>,
    pub seek_hover: Option<f32>,
    pub volume: f32,
    pub stream_status: String,
    pub slow_start_label: Option<String>,
    pub repeat: Repeat,
    pub shuffle: bool,
    pub can_toggle: bool,
    pub can_stop: bool,
    pub can_previous: bool,
    pub can_next: bool,
    pub collection_link: Option<(Message, &'static str)>,
    pub meter: Option<Arc<AudioMeter>>,
    pub last_playback: Option<&'a LastPlayback>,
}

pub struct LyricsView<'a> {
    pub lyrics: Option<&'a Lyrics>,
    pub source_label: Option<&'a str>,
    pub loaded: bool,
    pub error: bool,
    pub follow: bool,
    pub generation: u64,
    pub is_demo: bool,
}

pub struct SettingsView<'a> {
    pub tab: SettingsTab,
    pub settings: &'a AppSettings,
    pub resolved_icon: IconVariant,
    pub audio_devices: &'a [crate::audio::OutputDevice],
    pub audio_devices_loading: bool,
    pub tray_available: bool,
    pub data_dir: Option<String>,
    pub artwork_cached: usize,
    pub environment: Option<&'a EnvironmentInfo>,
    pub checking_environment: bool,
    pub notice: Option<(&'a str, bool)>,
}

pub struct AccountsView<'a> {
    pub vk_profile: Option<&'a AccountProfile>,
    pub vk_auth_status: Option<&'a str>,
    pub vk_error: Option<&'a str>,
    pub youtube_profile: Option<&'a AccountProfile>,
    pub youtube_busy: bool,
    pub youtube_error: Option<&'a str>,
    pub youtube_restore_failed: bool,
    pub youtube_forget_failed: bool,
    pub soundcloud_profile: Option<&'a AccountProfile>,
    pub soundcloud_busy: bool,
    pub soundcloud_error: Option<&'a str>,
    pub soundcloud_restore_failed: bool,
    pub soundcloud_forget_failed: bool,
    pub restoring_session: bool,
    pub forgetting_session: bool,
    pub forget_failed: bool,
    pub auth_in_progress: bool,
    pub challenge: Option<&'a str>,
    pub qr_code: Option<&'a iced::widget::qr_code::Data>,
    pub qr_expires: Option<Instant>,
    pub username: &'a str,
    pub password: &'a str,
    pub answer: &'a str,
}

pub struct SearchView<'a> {
    pub source: BrowseSource,
    pub query: &'a str,
    pub searched: bool,
    pub busy: bool,
    pub tracks: &'a Section<Track>,
    pub artists: &'a Section<VkArtist>,
    pub playlists: &'a Section<VkPlaylist>,
    pub local_playlists: Vec<(i64, &'a str)>,
}

pub struct WaveView<'a> {
    pub source: WaveSource,
    pub active_source: WaveSource,
    pub active: bool,
    pub loading: bool,
    pub seed: Option<&'a Track>,
    pub error: Option<&'a str>,
    pub settings_open: bool,
    pub settings_loading: bool,
    pub settings_loaded: bool,
    pub settings_error: Option<&'a str>,
    pub categories: &'a [WaveCategory],
    pub selected: Option<&'a BTreeMap<String, Vec<String>>>,
    pub tuning_dirty: bool,
    pub selected_labels: Vec<&'a str>,
    pub fk_wave_platforms: &'a [Platform],
}

pub struct MusicView<'a> {
    pub disliked_tracks: &'a [DislikedTrack],
    pub show_dislikes: bool,
    pub removing: bool,
    pub dislike_notice: Option<&'static str>,
    pub source: BrowseSource,
    pub fk_tracks: Vec<Track>,
    pub vk_loaded: bool,
    pub vk_tracks: Vec<Track>,
    pub vk_total: Option<u32>,
    pub vk_next_offset: Option<u32>,
    pub vk_loading: bool,
    pub vk_error: Option<&'a str>,
    pub yt_loaded: bool,
    pub yt_tracks: Vec<Track>,
    pub yt_total: Option<u32>,
    pub yt_next_offset: Option<u32>,
    pub yt_loading: bool,
    pub yt_error: Option<&'a str>,
    pub sc_loaded: bool,
    pub sc_tracks: Vec<Track>,
    pub sc_total: Option<u32>,
    pub sc_next_offset: Option<u32>,
    pub sc_loading: bool,
    pub sc_error: Option<&'a str>,
}

pub struct PlaylistsView<'a> {
    pub source: BrowseSource,
    pub vk_loaded: bool,
    pub vk_items: &'a [VkPlaylist],
    pub vk_total: Option<u32>,
    pub vk_next_offset: Option<u32>,
    pub vk_loading: bool,
    pub vk_error: Option<&'a str>,
    pub yt_loaded: bool,
    pub yt_items: &'a [VkPlaylist],
    pub yt_total: Option<u32>,
    pub yt_loading: bool,
    pub yt_error: Option<&'a str>,
    pub sc_loaded: bool,
    pub sc_items: &'a [VkPlaylist],
    pub sc_total: Option<u32>,
    pub sc_loading: bool,
    pub sc_error: Option<&'a str>,
    pub remote_name: &'a str,
    pub remote_track: Option<&'a Track>,
    pub remote_busy: bool,
    pub prompt: Option<&'a PlaylistPrompt>,
}

pub struct LibraryView<'a> {
    pub available: bool,
    pub query: &'a str,
    pub entries: Vec<&'a Entry>,
    pub playlists: &'a [(i64, String)],
    pub new_playlist_name: &'a str,
    pub prompt: Option<&'a PlaylistPrompt>,
}

impl LocalPlaylistSnapshot {
    pub fn view(&self) -> (i64, LibraryView<'_>) {
        (
            self.id,
            LibraryView {
                available: true,
                query: &self.query,
                entries: self.entries.iter().collect(),
                playlists: self.playlist.as_slice(),
                new_playlist_name: "",
                prompt: self.prompt.as_ref(),
            },
        )
    }
}

impl App {
    pub fn sleep_timer_remaining(&self) -> Option<(u8, Duration)> {
        self.sleep_timer
            .map(|(minutes, deadline)| (minutes, deadline.saturating_duration_since(Instant::now())))
    }

    pub fn is_settings_window(&self, id: iced::window::Id) -> bool {
        self.settings_ui.window == Some(id)
    }

    pub fn sidebar_collapsed(&self) -> bool {
        self.settings.sidebar_collapsed
    }

    pub fn page_size(&self) -> iced::Size {
        iced::Size::new(
            super::transition::page_content_width(self.window_size.width, self.sidebar_width()),
            self.window_size.height,
        )
    }

    pub fn page(&self) -> Page {
        self.page
    }

    pub fn active_nav_page(&self) -> Page {
        match self.page {
            Page::Library(_) => Page::Playlists,
            Page::Detail => match self.catalogue.origin() {
                Some(Page::Library(_)) => Page::Playlists,
                Some(origin) => origin,
                None => Page::Detail,
            },
            page => page,
        }
    }

    pub fn player_screen(&self) -> PlayerScreen {
        self.player_screen
    }

    pub fn appearance(&self) -> (ThemeBase, AccentColor) {
        (self.settings.theme_base, self.settings.accent)
    }

    pub fn resolved_icon(&self) -> IconVariant {
        self.resolved_icon_variant()
    }

    pub fn ambient_enabled(&self) -> bool {
        self.settings.ambient_backdrop
    }

    pub fn animations_enabled(&self) -> bool {
        self.settings.animations
    }

    pub fn settings_view(&self) -> SettingsView<'_> {
        SettingsView {
            tab: self.settings_ui.tab,
            settings: &self.settings,
            resolved_icon: self.resolved_icon_variant(),
            audio_devices: &self.settings_ui.audio_devices,
            audio_devices_loading: self.settings_ui.audio_devices_loading,
            tray_available: self.tray_available,
            data_dir: desktop::data_dir()
                .ok()
                .map(|path| path.display().to_string()),
            artwork_cached: self.artwork.cached_count(),
            environment: self.settings_ui.environment.as_ref(),
            checking_environment: self.settings_ui.checking_environment,
            notice: self
                .settings_ui
                .notice
                .as_ref()
                .map(|(text, error)| (text.as_str(), *error)),
        }
    }

    pub fn active_player_transition(&self, now: Instant) -> Option<PlayerTransition> {
        self.settings
            .animations
            .then_some(())
            .and_then(|()| {
                self.player_transition
                    .filter(|transition| transition.active(now))
            })
    }

    pub fn map_page_transition<'a, T>(
        &'a self,
        now: Instant,
        render_outgoing: impl FnOnce(&'a OutgoingPage<Detail>) -> Option<T>,
    ) -> Option<(PageFrame, Option<T>)> {
        if !self.settings.animations {
            return None;
        }
        self.page_transition
            .as_ref()
            .and_then(|transition| transition.map_active(now, render_outgoing))
    }

    pub fn active_track_slide(&self, now: Instant) -> Option<(&str, Option<&str>, SlideClock)> {
        if !self.settings.animations {
            return None;
        }
        self.track_slide
            .as_ref()
            .and_then(|slide| slide.active(now))
    }

    pub fn artwork_thumb(&self, url: &str) -> Option<iced::widget::image::Handle> {
        self.artwork.get(url)
    }

    pub fn artwork_cover(&self, url: &str) -> Option<iced::widget::image::Handle> {
        self.artwork.cover(url)
    }

    pub fn artwork_palette(&self, url: &str) -> Option<Palette> {
        self.artwork.palette(url)
    }

    pub fn service_status(&self) -> ServiceStatus {
        ServiceStatus {
            vk_online: self.source.online(),
            vk_demo: self.source.is_demo(),
            vk_has_library: self.source.has_vk_library(),
            vk_owner: self.source.vk_owner(),
            youtube_connected: self.accounts.youtube.is_some(),
            soundcloud_connected: self.accounts.soundcloud.is_some(),
        }
    }

    pub(super) fn player_collection_link(&self) -> Option<(Message, &'static str)> {
        let track = self.player_track()?;
        let collection = if self.track.is_some() {
            self.playback_collection.as_ref()
        } else {
            self.last_playback.as_ref()?.collection.as_ref()
        };
        let playlist = match collection {
            Some(PlaybackCollection::Local(id))
                if self.playlists.iter().any(|(playlist, _)| playlist == id) =>
            {
                return Some((Message::Page(Page::Library(Some(*id))), "Открыть плейлист"));
            }
            Some(PlaybackCollection::Online(playlist)) => Some(playlist.as_ref()),
            _ => None,
        };
        let available = |playlist: &&VkPlaylist| match playlist.platform() {
            Platform::YouTube => {
                playlist.access_key.as_deref() != Some("personal")
                    || self.accounts.youtube.is_some()
            }
            Platform::SoundCloud => true,
            Platform::Vk => self.source.has_vk_library(),
        };
        let playlist = playlist
            .filter(available)
            .or_else(|| track.album.as_deref().filter(available))?;
        Some((
            Message::Catalogue(CatalogueAction::Open(Target::Playlist(playlist.clone()))),
            if playlist.is_album() {
                "Открыть альбом"
            } else {
                "Открыть плейлист"
            },
        ))
    }

    pub fn notice(&self) -> Option<&super::Notice> {
        self.notice.as_ref()
    }

    pub fn playback_view(&self) -> PlaybackView<'_> {
        PlaybackView {
            track: self.player_track(),
            active_track: self.track.as_ref(),
            playing: self.audio.as_ref().is_some_and(|audio| !audio.paused()),
            has_audio: self.audio.is_some(),
            buffering: self.audio.as_ref().is_some_and(|audio| audio.buffering()),
            position: self.player_position(),
            seek_preview: self.seek_preview,
            seek_hover: self.seek_hover,
            volume: self.levels.volume,
            stream_status: self.stream_status(),
            slow_start_label: self
                .audio
                .as_ref()
                .and_then(|audio| audio.slow_start_label()),
            repeat: self.queue.repeat(),
            shuffle: self.queue.shuffle(),
            can_toggle: self.player_track().is_some()
                && !self.login.busy(),
            can_stop: self.track.is_some() || self.mix.request.is_some(),
            can_previous: self.queue.can_go_back() || self.track.is_some(),
            can_next: self.can_next(),
            collection_link: self.player_collection_link(),
            meter: self.audio_meter(),
            last_playback: self.last_playback.as_ref(),
        }
    }

    pub fn queue_tracks(&self) -> Vec<&Track> {
        self.queue.tracks().collect()
    }

    pub fn lyrics_view(&self) -> LyricsView<'_> {
        LyricsView {
            lyrics: self.lyrics.lyrics(),
            source_label: self.lyrics.source_label(),
            loaded: self.lyrics.is_loaded(),
            error: self.lyrics.has_error(),
            follow: self.lyrics.following(),
            generation: self.lyrics.generation(),
            is_demo: self.source.is_demo(),
        }
    }

    pub fn accounts_view(&self) -> AccountsView<'_> {
        let prompt = self.login.prompt();
        AccountsView {
            vk_profile: self.accounts.vk_profile.as_ref(),
            vk_auth_status: self.accounts.vk_auth_status.as_deref(),
            vk_error: self.accounts.vk_error.as_deref(),
            youtube_profile: self.accounts.youtube.as_ref().map(|yt| &yt.profile),
            youtube_busy: self.accounts.youtube_busy,
            youtube_error: self.accounts.youtube_error.as_deref(),
            youtube_restore_failed: self.accounts.youtube_restore_failed,
            youtube_forget_failed: self.accounts.youtube_forget_failed,
            soundcloud_profile: self.accounts.soundcloud.as_ref().map(|sc| &sc.profile),
            soundcloud_busy: self.accounts.soundcloud_busy,
            soundcloud_error: self.accounts.soundcloud_error.as_deref(),
            soundcloud_restore_failed: self.accounts.soundcloud_restore_failed,
            soundcloud_forget_failed: self.accounts.soundcloud_forget_failed,
            restoring_session: prompt.restoring_session,
            forgetting_session: prompt.forgetting_session,
            forget_failed: prompt.forget_failed,
            auth_in_progress: self.login.active(),
            challenge: prompt.challenge,
            qr_code: prompt.qr_code,
            qr_expires: prompt.qr_expires,
            username: prompt.username,
            password: prompt.password,
            answer: prompt.answer,
        }
    }

    pub fn is_mixed_track_list(&self) -> bool {
        matches!(self.player_screen, PlayerScreen::Queue { .. })
            || matches!(self.page, Page::Library(_))
            || (self.page == Page::Music && (self.dislikes.visible || self.library_source.is_fk()))
            || (self.page == Page::Search && self.search_source.is_fk())
    }

    pub fn search_view(&self) -> SearchView<'_> {
        let local_playlists = if self.search_source.is_fk() && self.searched {
            self.matching_local_playlists(&self.query)
        } else {
            Vec::new()
        };
        SearchView {
            source: self.search_source,
            query: &self.query,
            searched: self.searched,
            busy: self.search.is_some(),
            tracks: &self.results.tracks,
            artists: &self.results.artists,
            playlists: &self.results.playlists,
            local_playlists,
        }
    }

    pub fn wave_view(&self) -> WaveView<'_> {
        let source = self.wave_source;
        let tuning = self.wave_tuning.get(source);
        let categories = self.wave_tuning.categories(source);
        let selected = self.wave_tuning.selected(source);
        let mut selected_labels = Vec::new();
        if let Some(selected_map) = selected {
            for category in categories {
                if let Some(ids) = selected_map.get(&category.id) {
                    for option in &category.options {
                        if ids.iter().any(|id| id == &option.id) {
                            selected_labels.push(option.title.as_str());
                        }
                    }
                }
            }
        }
        let platforms_dirty = source.is_fk()
            && !self.mix.active_fk_platforms.is_empty()
            && self.mix.active_fk_platforms != self.settings.fk_wave_platforms;
        let tuning_dirty = self.mix.active
            && self.mix.source == source
            && (platforms_dirty
                || (self.mix.seed.is_none()
                    && selected.map_or(
                        !self.mix.active_options.is_empty(),
                        |current| current != &self.mix.active_options,
                    )));
        WaveView {
            source,
            active_source: self.mix.source,
            active: self.mix.active,
            loading: self.mix.request.is_some(),
            seed: self.mix.seed.as_ref(),
            error: self.mix.error.as_deref(),
            settings_open: self.wave_tuning.open,
            settings_loading: tuning.is_some_and(|entry| entry.request.is_some()),
            settings_loaded: tuning.is_some_and(|entry| entry.settings.is_some()),
            settings_error: tuning.and_then(|entry| entry.error.as_deref()),
            categories,
            selected,
            tuning_dirty,
            selected_labels,
            fk_wave_platforms: &self.settings.fk_wave_platforms,
        }
    }

    pub fn music_view(&self) -> MusicView<'_> {
        let fk_tracks = if self.library_source.is_fk() {
            self.unified_music_tracks()
        } else {
            Vec::new()
        };
        MusicView {
            disliked_tracks: self.ratings.rows().dislikes,
            show_dislikes: self.dislikes.visible,
            removing: self.dislikes.removing(),
            dislike_notice: self.dislikes.notice,
            source: self.library_source,
            fk_tracks,
            vk_loaded: self.vk_library.listing.is_some(),
            vk_tracks: self.platform_music_tracks(Platform::Vk),
            vk_total: self.vk_library.listing.as_ref().and_then(|page| page.total),
            vk_next_offset: self
                .vk_library
                .listing
                .as_ref()
                .and_then(|page| page.next_offset),
            vk_loading: self.vk_library.request.is_some(),
            vk_error: self.vk_library.error.as_deref(),
            yt_loaded: self.accounts.library.is_loaded(),
            yt_tracks: self.platform_music_tracks(Platform::YouTube),
            yt_total: self.accounts.library.total(),
            yt_next_offset: self.accounts.library.next_offset(),
            yt_loading: self.accounts.library.is_loading(),
            yt_error: self.accounts.library.error(),
            sc_loaded: self.accounts.soundcloud_library.is_loaded(),
            sc_tracks: self.platform_music_tracks(Platform::SoundCloud),
            sc_total: self.accounts.soundcloud_library.total(),
            sc_next_offset: self.accounts.soundcloud_library.next_offset(),
            sc_loading: self.accounts.soundcloud_library.is_loading(),
            sc_error: self.accounts.soundcloud_library.error(),
        }
    }

    pub fn playlists_view(&self) -> PlaylistsView<'_> {
        PlaylistsView {
            source: self.playlists_source,
            vk_loaded: self.catalogue.has_playlists(),
            vk_items: self.catalogue.playlist_items(),
            vk_total: self.catalogue.playlist_total(),
            vk_next_offset: self.catalogue.playlist_next_offset(),
            vk_loading: self.catalogue.playlist_loading(),
            vk_error: self.catalogue.playlist_error(),
            yt_loaded: self.accounts.playlists.is_loaded(),
            yt_items: self.accounts.playlists.items(),
            yt_total: self.accounts.playlists.total(),
            yt_loading: self.accounts.playlists.is_loading(),
            yt_error: self.accounts.playlists.error(),
            sc_loaded: self.accounts.soundcloud_playlists.is_loaded(),
            sc_items: self.accounts.soundcloud_playlists.items(),
            sc_total: self.accounts.soundcloud_playlists.total(),
            sc_loading: self.accounts.soundcloud_playlists.is_loading(),
            sc_error: self.accounts.soundcloud_playlists.error(),
            remote_name: &self.remote_playlist_name,
            remote_track: self.remote_playlist_track.as_ref(),
            remote_busy: self.remote_playlist_busy,
            prompt: self.playlist_prompt.as_ref(),
        }
    }

    pub fn detail_view(&self) -> Option<&Detail> {
        self.catalogue.detail()
    }

    pub fn previous_detail_view(&self) -> Option<&Detail> {
        self.catalogue.previous_detail()
    }

    pub fn library_view(&self) -> LibraryView<'_> {
        LibraryView {
            available: self.library.is_some(),
            query: &self.library_query,
            entries: self.filtered_entries().collect(),
            playlists: &self.playlists,
            new_playlist_name: &self.playlist_name,
            prompt: self.playlist_prompt.as_ref(),
        }
    }

    pub(super) fn exit_local_playlist(&self, id: i64) -> Option<PageTransition<Detail>> {
        self.settings.animations.then(|| {
            let snapshot = LocalPlaylistSnapshot {
                id,
                query: self.library_query.clone(),
                playlist: self.playlists.iter().find(|(key, _)| *key == id).cloned(),
                entries: self.filtered_entries().cloned().collect(),
                prompt: self.playlist_prompt.clone(),
            };
            PageTransition::fade(OutgoingPage::LocalPlaylist(Box::new(snapshot)))
        })
    }
}
