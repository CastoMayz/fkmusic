use iced::{Task, task::Handle};

use crate::{
    model::{ArtistPage, LibraryPage, Page, Platform, PlaylistPage, Track, VkArtist, VkPlaylist},
    youtube,
};

use super::{
    App, Message,
    transition::{OutgoingPage, PageTransition, track_list_id},
};

pub const POPULAR_PREVIEW: usize = 3;

#[derive(Clone)]
pub enum Target {
    Playlist(VkPlaylist),
    Artist(VkArtist),
    ArtistTracks(VkArtist),
}

impl Target {
    fn is_playlist(&self) -> bool {
        matches!(self, Self::Playlist(_))
    }

    pub fn platform(&self) -> Platform {
        match self {
            Self::Playlist(playlist) => playlist.platform(),
            Self::Artist(artist) | Self::ArtistTracks(artist) => artist.platform,
        }
    }
}

#[derive(Clone)]
pub enum Action {
    Open(Target),
    Back,
    Playlists(u32),
    PlaylistsLoaded(u64, u32, Result<PlaylistPage, String>),
    ExpandPopular,
    ArtistScroll(f32),
    LoadDetail,
    ArtistLoaded(u64, Result<ArtistPage, String>),
    Tracks(u32),
    TracksLoaded(u64, u32, Result<LibraryPage, String>),
    CancelPlay,
}

pub struct Detail {
    pub target: Target,
    pub profile: Option<ArtistPage>,
    pub tracks: Option<LibraryPage>,
    pub popular_expanded: bool,
    pub error: Option<String>,
    pub loading: bool,
    pub pending_play: Option<Option<usize>>,
}

impl Detail {
    pub fn new(target: Target) -> Self {
        Self {
            target,
            profile: None,
            tracks: None,
            popular_expanded: false,
            error: None,
            loading: false,
            pending_play: None,
        }
    }

    pub fn tracks(&self) -> &[Track] {
        match &self.target {
            Target::Artist(_) => self
                .profile
                .as_ref()
                .map_or(&[], |profile| profile.tracks.as_slice()),
            _ => self
                .tracks
                .as_ref()
                .map_or(&[], |page| page.tracks.as_slice()),
        }
    }

    pub fn popular_tracks(&self) -> &[Track] {
        let tracks = self.tracks();
        if self.popular_expanded {
            tracks
        } else {
            &tracks[..tracks.len().min(POPULAR_PREVIEW)]
        }
    }

    pub fn has_more_popular(&self) -> bool {
        self.tracks().len() > POPULAR_PREVIEW
    }
}

struct DetailEntry {
    detail: Detail,
    request: Option<Handle>,
    artist_scroll: f32,
}

impl DetailEntry {
    fn new(detail: Detail) -> Self {
        Self {
            detail,
            request: None,
            artist_scroll: 0.,
        }
    }

    fn cancel(&mut self) {
        if let Some(request) = self.request.take() {
            request.abort();
        }
        self.detail.loading = false;
        self.detail.pending_play = None;
    }
}

#[derive(Default)]
pub struct Catalogue {
    playlists: Option<PlaylistPage>,
    playlist_request: Option<Handle>,
    playlist_error: Option<String>,
    origin: Option<Page>,
    details: Vec<DetailEntry>,
    generation: u64,
    nav_generation: u64,
    playlist_generation: u64,
}

impl Catalogue {
    pub fn origin(&self) -> Option<Page> {
        self.origin
    }

    pub fn has_playlists(&self) -> bool {
        self.playlists.is_some()
    }

    pub fn playlist_items(&self) -> &[VkPlaylist] {
        self.playlists
            .as_ref()
            .map_or(&[], |page| page.items.as_slice())
    }

    pub fn playlist_total(&self) -> Option<u32> {
        self.playlists.as_ref().and_then(|page| page.total)
    }

    pub fn playlist_next_offset(&self) -> Option<u32> {
        self.playlists.as_ref().and_then(|page| page.next_offset)
    }

    pub fn playlist_loading(&self) -> bool {
        self.playlist_request.is_some()
    }

    pub fn playlist_error(&self) -> Option<&str> {
        self.playlist_error.as_deref()
    }

    pub fn detail(&self) -> Option<&Detail> {
        self.details.last().map(|entry| &entry.detail)
    }

    pub fn previous_detail(&self) -> Option<&Detail> {
        self.details
            .len()
            .checked_sub(2)
            .and_then(|index| self.details.get(index))
            .map(|entry| &entry.detail)
    }

    pub fn has_personal_youtube_playlist(&self) -> bool {
        self.details.iter().any(|entry| {
            matches!(&entry.detail.target, Target::Playlist(playlist)
                if playlist.is_youtube() && playlist.access_key.as_deref() == Some("personal"))
        })
    }

    #[cfg(test)]
    pub fn push_test_detail(&mut self, detail: Detail) {
        self.details.push(DetailEntry::new(detail));
    }

    #[cfg(test)]
    pub fn view_key(&self) -> u64 {
        self.nav_generation
    }

    #[cfg(test)]
    pub fn request_generation(&self) -> u64 {
        self.generation
    }

    #[cfg(test)]
    pub fn top_artist_scroll(&self) -> f32 {
        self.details.last().map_or(0., |entry| entry.artist_scroll)
    }

    pub fn close_details(&mut self) {
        for entry in &mut self.details {
            entry.cancel();
        }
        self.details.clear();
        self.origin = None;
        self.generation = self.generation.wrapping_add(1);
        self.nav_generation = self.nav_generation.wrapping_add(1);
    }

    pub fn clear_vk(&mut self) {
        if self
            .detail()
            .is_some_and(|detail| detail.target.platform().is_vk())
        {
            self.close_details();
        }
        self.clear_vk_playlists();
    }

    pub fn clear_vk_playlists(&mut self) {
        if let Some(request) = self.playlist_request.take() {
            request.abort();
        }
        self.playlist_generation = self.playlist_generation.wrapping_add(1);
        self.playlists = None;
        self.playlist_error = None;
    }

    pub fn update_track(&mut self, metadata: &Track) {
        for entry in &mut self.details {
            let profile = entry
                .detail
                .profile
                .iter_mut()
                .flat_map(|profile| &mut profile.tracks);
            let tracks = entry
                .detail
                .tracks
                .iter_mut()
                .flat_map(|page| &mut page.tracks);
            for track in profile.chain(tracks).filter(|track| track.same(metadata)) {
                track.enrich(metadata);
            }
        }
    }

    pub fn cancel_play(&mut self) {
        if let Some(entry) = self.details.last_mut() {
            entry.detail.pending_play = None;
        }
    }

    pub fn is_open_playlist(&self, playlist: &VkPlaylist) -> bool {
        matches!(
            self.detail().map(|detail| &detail.target),
            Some(Target::Playlist(current)) if current.same(playlist)
        )
    }

    pub fn rename_playlist(&mut self, target: &VkPlaylist, title: &str) {
        if let Some(page) = &mut self.playlists {
            for item in &mut page.items {
                if item.same(target) {
                    item.title = title.into();
                }
            }
        }
        for entry in &mut self.details {
            if let Target::Playlist(current) = &mut entry.detail.target
                && current.same(target)
            {
                current.title = title.into();
            }
        }
    }

    pub fn remove_playlist_track(&mut self, target: &VkPlaylist, track: &Track) {
        for entry in &mut self.details {
            if let Target::Playlist(current) = &mut entry.detail.target
                && current.same(target)
                && let Some(page) = &mut entry.detail.tracks
            {
                let index = track
                    .playlist_item_id
                    .as_deref()
                    .and_then(|item_id| {
                        page.tracks
                            .iter()
                            .position(|row| row.playlist_item_id.as_deref() == Some(item_id))
                    })
                    .or_else(|| page.tracks.iter().position(|row| row.same(track)));
                if let Some(index) = index {
                    page.tracks.remove(index);
                    if let Some(total) = &mut page.total {
                        *total = total.saturating_sub(1);
                    }
                    if let Some(count) = &mut current.count {
                        *count = count.saturating_sub(1);
                    }
                }
            }
        }
    }
}

impl App {
    pub(super) fn load_visible_vk_page(&mut self) -> Task<Message> {
        match self.page {
            Page::Home | Page::Music if self.vk_library.listing.is_none() => {
                self.load_vk_library(0)
            }
            Page::Playlists
                if self.source.has_vk_library() && !self.catalogue.has_playlists() =>
            {
                self.catalogue_action(Action::Playlists(0))
            }
            _ => Task::none(),
        }
    }

    pub(crate) fn catalogue_action(&mut self, action: Action) -> Task<Message> {
        let requires_vk = match &action {
            Action::Open(target) => target.platform().is_vk(),
            Action::Playlists(..) | Action::PlaylistsLoaded(..) => true,
            _ => self
                .catalogue
                .detail()
                .is_none_or(|detail| detail.target.platform().is_vk()),
        };
        if requires_vk && !self.source.has_vk_library() && !matches!(action, Action::Back) {
            if let Action::PlaylistsLoaded(_, _, Err(error))
            | Action::ArtistLoaded(_, Err(error))
            | Action::TracksLoaded(_, _, Err(error)) = action
            {
                self.fail(error);
            }
            self.catalogue.clear_vk();
            return Task::none();
        }
        match action {
            Action::Open(target) => {
                let fade = target.is_playlist()
                    || self.page == Page::Detail
                        && self
                            .catalogue
                            .detail()
                            .is_some_and(|detail| detail.target.is_playlist());
                let outgoing = if self.page == Page::Detail {
                    if let Some(entry) = self.catalogue.details.last_mut() {
                        if let (Target::Playlist(next), Target::Playlist(current)) =
                            (&target, &entry.detail.target)
                            && next.same(current)
                        {
                            return Task::none();
                        }
                        if let Target::Artist(next) = &target
                            && let Target::Artist(current) = &entry.detail.target
                        {
                            let current = entry
                                .detail
                                .profile
                                .as_ref()
                                .map_or(current, |profile| &profile.artist);
                            if next.id.is_some() && next.id == current.id
                                || next.id.is_none() && next.name == current.name
                            {
                                return Task::none();
                            }
                        }
                        entry.cancel();
                        // Keep the previous page when opening another artist or release from it.
                        self.catalogue.generation = self.catalogue.generation.wrapping_add(1);
                    }
                    OutgoingPage::PreviousDetail
                } else {
                    let from = self.page;
                    self.catalogue.close_details();
                    self.catalogue.origin = Some(from);
                    self.page = Page::Detail;
                    OutgoingPage::Page(from)
                };
                self.catalogue
                    .details
                    .push(DetailEntry::new(Detail::new(target)));
                self.catalogue.nav_generation = self.catalogue.nav_generation.wrapping_add(1);
                if self.player_transition.is_none() {
                    self.page_transition = Some(if fade {
                        PageTransition::fade(outgoing)
                    } else {
                        PageTransition::push(outgoing)
                    });
                }
                return Task::batch([self.catalogue_scroll(0.), self.load_catalogue_detail()]);
            }
            Action::Back => {
                if let Some(mut entry) = self.catalogue.details.pop() {
                    entry.cancel();
                    self.catalogue.generation = self.catalogue.generation.wrapping_add(1);
                    self.catalogue.nav_generation = self.catalogue.nav_generation.wrapping_add(1);
                    let fade = entry.detail.target.is_playlist()
                        || self
                            .catalogue
                            .detail()
                            .is_some_and(|detail| detail.target.is_playlist());
                    let outgoing = OutgoingPage::Detail(Box::new(entry.detail));
                    self.page_transition = Some(if fade {
                        PageTransition::fade(outgoing)
                    } else {
                        PageTransition::pop(outgoing)
                    });
                }
                if self.catalogue.details.is_empty() {
                    let origin = self.catalogue.origin.take().unwrap_or(Page::Home);
                    // Opening a detail does not change the originating page's filter.
                    self.page = origin;
                    self.refresh_library();
                    return self.catalogue_scroll(0.);
                }
                let offset = self
                    .catalogue
                    .details
                    .last()
                    .map_or(0., |entry| entry.artist_scroll);
                return Task::batch([self.catalogue_scroll(offset), self.load_catalogue_detail()]);
            }
            Action::Playlists(offset) if self.catalogue.playlist_request.is_none() => {
                self.catalogue.playlist_error = None;
                self.catalogue.playlist_generation =
                    self.catalogue.playlist_generation.wrapping_add(1);
                let generation = self.catalogue.playlist_generation;
                let source = self.source.clone();
                let (task, handle) = Task::perform(
                    async move { source.vk_playlists(offset).await },
                    move |result| {
                        Message::Catalogue(Action::PlaylistsLoaded(generation, offset, result))
                    },
                )
                .abortable();
                self.catalogue.playlist_request = Some(handle);
                return task;
            }
            Action::PlaylistsLoaded(generation, offset, result)
                if generation == self.catalogue.playlist_generation =>
            {
                self.catalogue.playlist_request = None;
                match result {
                    Ok(page) if offset != 0 && self.catalogue.playlists.is_some() => {
                        let current = self.catalogue.playlists.as_mut().expect("loaded playlists");
                        for item in page.items {
                            if !current.items.iter().any(|existing| existing.same(&item)) {
                                current.items.push(item);
                            }
                        }
                        current.next_offset = page.next_offset;
                        current.total = page.total.or(current.total);
                    }
                    Ok(page) => self.catalogue.playlists = Some(page),
                    Err(error) => self.catalogue.playlist_error = Some(error),
                }
            }
            Action::ExpandPopular => {
                if let Some(entry) = self.catalogue.details.last_mut()
                    && matches!(entry.detail.target, Target::Artist(_))
                {
                    entry.detail.popular_expanded = !entry.detail.popular_expanded;
                }
            }
            Action::ArtistScroll(offset) => {
                if let Some(entry) = self.catalogue.details.last_mut()
                    && matches!(entry.detail.target, Target::Artist(_))
                {
                    entry.artist_scroll = offset;
                }
            }
            Action::LoadDetail => return self.load_catalogue_detail(),
            Action::ArtistLoaded(generation, result) if generation == self.catalogue.generation => {
                if let Some(entry) = self.catalogue.details.last_mut() {
                    entry.request = None;
                    entry.detail.loading = false;
                    match result {
                        Ok(profile) => entry.detail.profile = Some(profile),
                        Err(error) => entry.detail.error = Some(error),
                    }
                }
            }
            Action::Tracks(offset) => return self.load_catalogue_tracks(offset),
            Action::TracksLoaded(generation, offset, result)
                if generation == self.catalogue.generation =>
            {
                if let Some(entry) = self.catalogue.details.last_mut() {
                    entry.request = None;
                    entry.detail.loading = false;
                    match result {
                        Ok(page) => {
                            if let Some(current) = &mut entry.detail.tracks
                                && offset != 0
                            {
                                current.tracks.extend(page.tracks);
                                current.next_offset = page.next_offset;
                                current.total = page.total.or(current.total);
                            } else {
                                entry.detail.tracks = Some(page);
                            }
                            if entry.detail.pending_play.is_some() {
                                return self.continue_playlist_playback();
                            }
                        }
                        Err(error) => {
                            entry.detail.error = Some(error);
                            entry.detail.pending_play = None;
                        }
                    }
                }
            }
            Action::CancelPlay => self.catalogue.cancel_play(),
            _ => {}
        }
        Task::none()
    }

    fn catalogue_scroll(&mut self, offset: f32) -> Task<Message> {
        self.track_viewport = (0, 0);
        iced::widget::operation::scroll_to(
            track_list_id(self.page),
            iced::widget::scrollable::AbsoluteOffset { x: 0., y: offset },
        )
    }

    fn load_catalogue_detail(&mut self) -> Task<Message> {
        let Some(entry) = self.catalogue.details.last_mut() else {
            return Task::none();
        };
        if entry.request.is_some() {
            return Task::none();
        }
        let artist = match &entry.detail.target {
            Target::Playlist(_) | Target::ArtistTracks(_) if entry.detail.tracks.is_none() => {
                return self.load_catalogue_tracks(0);
            }
            Target::Artist(artist) if entry.detail.profile.is_none() => artist.clone(),
            _ => return Task::none(),
        };
        entry.detail.error = None;
        entry.detail.loading = true;
        self.catalogue.generation = self.catalogue.generation.wrapping_add(1);
        let generation = self.catalogue.generation;
        let source = self.source.clone();
        let (task, handle) = Task::perform(
            async move { source.artist_page(artist).await },
            move |result| Message::Catalogue(Action::ArtistLoaded(generation, result)),
        )
        .abortable();
        entry.request = Some(handle);
        task
    }

    fn load_catalogue_tracks(&mut self, offset: u32) -> Task<Message> {
        let headers = self.youtube_headers();
        let source = self.source.clone();
        let Some(entry) = self.catalogue.details.last_mut() else {
            return Task::none();
        };
        if entry.request.is_some() {
            return Task::none();
        }
        let target = entry.detail.target.clone();
        entry.detail.error = None;
        entry.detail.loading = true;
        self.catalogue.generation = self.catalogue.generation.wrapping_add(1);
        let generation = self.catalogue.generation;
        let (task, handle) = Task::perform(
            async move {
                match target {
                    Target::Playlist(playlist) if playlist.is_youtube() => {
                        youtube::playlist(playlist, headers, offset).await
                    }
                    Target::Playlist(playlist) => source.playlist_tracks(playlist, offset).await,
                    Target::ArtistTracks(artist) => source.artist_tracks(artist, offset).await,
                    Target::Artist(_) => Err("Сначала открой все треки исполнителя".into()),
                }
            },
            move |result| Message::Catalogue(Action::TracksLoaded(generation, offset, result)),
        )
        .abortable();
        entry.request = Some(handle);
        task
    }

    pub(super) fn play_catalogue_list(&mut self, index: Option<usize>) -> Task<Message> {
        let Some(entry) = self.catalogue.details.last_mut() else {
            return Task::none();
        };
        if matches!(entry.detail.target, Target::Playlist(_)) {
            entry.detail.pending_play = Some(index);
            return self.continue_playlist_playback();
        }
        self.play_page(index)
    }

    fn continue_playlist_playback(&mut self) -> Task<Message> {
        let Some(entry) = self.catalogue.details.last_mut() else {
            return Task::none();
        };
        let next_offset = entry
            .detail
            .tracks
            .as_ref()
            .and_then(|tracks| tracks.next_offset);
        if let Some(offset) = next_offset {
            return self.load_catalogue_tracks(offset);
        }
        if let Some(index) = entry.detail.pending_play.take() {
            return self.play_page(index);
        }
        Task::none()
    }
}
