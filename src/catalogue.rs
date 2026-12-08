use iced::{Task, task::Handle};

use crate::{
    App, Message, Page, Track,
    source::{ArtistPage, LibraryPage, PlaylistPage, VkArtist, VkPlaylist},
    view,
};

const POPULAR_PREVIEW: usize = 3;

#[derive(Clone)]
pub enum Target {
    Playlist(VkPlaylist),
    Artist(VkArtist),
    ArtistTracks(VkArtist),
}

impl Target {
    pub fn is_youtube(&self) -> bool {
        matches!(self, Self::Playlist(playlist) if playlist.is_youtube())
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

#[derive(Default)]
pub struct Catalogue {
    pub playlists: Option<PlaylistPage>,
    pub playlist_request: Option<Handle>,
    pub playlist_error: Option<String>,
    origin: Option<Page>,
    details: Vec<Detail>,
    generation: u64,
    nav_generation: u64,
    playlist_generation: u64,
}

pub struct Detail {
    pub target: Target,
    pub profile: Option<ArtistPage>,
    pub tracks: Option<LibraryPage>,
    pub popular_expanded: bool,
    artist_scroll: f32,
    pub error: Option<String>,
    pub request: Option<Handle>,
    pub pending_play: Option<Option<usize>>,
}

impl Detail {
    fn new(target: Target) -> Self {
        Self {
            target,
            profile: None,
            tracks: None,
            popular_expanded: false,
            artist_scroll: 0.,
            error: None,
            request: None,
            pending_play: None,
        }
    }

    fn cancel(&mut self) {
        if let Some(request) = self.request.take() {
            request.abort();
        }
        self.pending_play = None;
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

impl Catalogue {
    pub fn detail(&self) -> Option<&Detail> {
        self.details.last()
    }

    pub fn has_personal_youtube_playlist(&self) -> bool {
        self.details.iter().any(|detail| {
            matches!(&detail.target, Target::Playlist(playlist)
                if playlist.is_youtube() && playlist.access_key.as_deref() == Some("personal"))
        })
    }

    pub fn view_key(&self) -> u64 {
        self.nav_generation
    }

    #[cfg(test)]
    pub(crate) fn request_generation(&self) -> u64 {
        self.generation
    }

    pub fn close_details(&mut self) {
        for detail in &mut self.details {
            detail.cancel();
        }
        self.details.clear();
        self.origin = None;
        self.generation = self.generation.wrapping_add(1);
        self.nav_generation = self.nav_generation.wrapping_add(1);
    }

    pub fn clear_vk(&mut self) {
        if self
            .detail()
            .is_some_and(|detail| !detail.target.is_youtube())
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
        for detail in &mut self.details {
            let profile = detail
                .profile
                .iter_mut()
                .flat_map(|profile| &mut profile.tracks);
            let tracks = detail.tracks.iter_mut().flat_map(|page| &mut page.tracks);
            for track in profile.chain(tracks).filter(|track| track.same(metadata)) {
                track.enrich(metadata);
            }
        }
    }

    pub fn cancel_play(&mut self) {
        if let Some(detail) = self.details.last_mut() {
            detail.pending_play = None;
        }
    }
}

impl App {
    pub(crate) fn catalogue_action(&mut self, action: Action) -> Task<Message> {
        let youtube = match &action {
            Action::Open(target) => target.is_youtube(),
            Action::Playlists(..) | Action::PlaylistsLoaded(..) => false,
            _ => self
                .catalogue
                .detail()
                .is_some_and(|detail| detail.target.is_youtube()),
        };
        if !youtube && !self.source.has_vk_library() && !matches!(action, Action::Back) {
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
                if self.page == Page::Detail {
                    if let Some(detail) = self.catalogue.details.last_mut() {
                        if let (Target::Playlist(next), Target::Playlist(current)) =
                            (&target, &detail.target)
                            && next.same(current)
                        {
                            return Task::none();
                        }
                        if let Target::Artist(next) = &target
                            && let Target::Artist(current) = &detail.target
                        {
                            let current = detail
                                .profile
                                .as_ref()
                                .map_or(current, |profile| &profile.artist);
                            if next.id.is_some() && next.id == current.id
                                || next.id.is_none() && next.name == current.name
                            {
                                return Task::none();
                            }
                        }
                        detail.cancel();
                        // Keep the previous page when opening another artist or release from it.
                        self.catalogue.generation = self.catalogue.generation.wrapping_add(1);
                    }
                } else {
                    self.catalogue.close_details();
                    self.catalogue.origin = Some(self.page);
                    self.page = Page::Detail;
                }
                self.catalogue.details.push(Detail::new(target));
                self.catalogue.nav_generation = self.catalogue.nav_generation.wrapping_add(1);
                return Task::batch([self.catalogue_scroll(0.), self.load_catalogue_detail()]);
            }
            Action::Back => {
                if let Some(mut detail) = self.catalogue.details.pop() {
                    detail.cancel();
                    self.catalogue.generation = self.catalogue.generation.wrapping_add(1);
                    self.catalogue.nav_generation = self.catalogue.nav_generation.wrapping_add(1);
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
                    .detail()
                    .map_or(0., |detail| detail.artist_scroll);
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
                if let Some(detail) = self.catalogue.details.last_mut()
                    && matches!(detail.target, Target::Artist(_))
                {
                    detail.popular_expanded = !detail.popular_expanded;
                }
            }
            Action::ArtistScroll(offset) => {
                if let Some(detail) = self.catalogue.details.last_mut()
                    && matches!(detail.target, Target::Artist(_))
                {
                    detail.artist_scroll = offset;
                }
            }
            Action::LoadDetail => return self.load_catalogue_detail(),
            Action::ArtistLoaded(generation, result) if generation == self.catalogue.generation => {
                if let Some(detail) = self.catalogue.details.last_mut() {
                    detail.request = None;
                    match result {
                        Ok(profile) => detail.profile = Some(profile),
                        Err(error) => detail.error = Some(error),
                    }
                }
            }
            Action::Tracks(offset) => return self.load_catalogue_tracks(offset),
            Action::TracksLoaded(generation, offset, result)
                if generation == self.catalogue.generation =>
            {
                if let Some(detail) = self.catalogue.details.last_mut() {
                    detail.request = None;
                    match result {
                        Ok(page) => {
                            if let Some(current) = &mut detail.tracks
                                && offset != 0
                            {
                                current.tracks.extend(page.tracks);
                                current.next_offset = page.next_offset;
                                current.total = page.total.or(current.total);
                            } else {
                                detail.tracks = Some(page);
                            }
                            if detail.pending_play.is_some() {
                                return self.continue_playlist_playback();
                            }
                        }
                        Err(error) => {
                            detail.error = Some(error);
                            detail.pending_play = None;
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
            view::track_list_id(self.page),
            iced::widget::scrollable::AbsoluteOffset { x: 0., y: offset },
        )
    }

    fn load_catalogue_detail(&mut self) -> Task<Message> {
        let Some(detail) = self.catalogue.details.last_mut() else {
            return Task::none();
        };
        if detail.request.is_some() {
            return Task::none();
        }
        let artist = match &detail.target {
            Target::Playlist(_) | Target::ArtistTracks(_) if detail.tracks.is_none() => {
                return self.load_catalogue_tracks(0);
            }
            Target::Artist(artist) if detail.profile.is_none() => artist.clone(),
            _ => return Task::none(),
        };
        detail.error = None;
        self.catalogue.generation = self.catalogue.generation.wrapping_add(1);
        let generation = self.catalogue.generation;
        let source = self.source.clone();
        let (task, handle) = Task::perform(
            async move { source.artist_page(artist).await },
            move |result| Message::Catalogue(Action::ArtistLoaded(generation, result)),
        )
        .abortable();
        detail.request = Some(handle);
        task
    }

    fn load_catalogue_tracks(&mut self, offset: u32) -> Task<Message> {
        let Some(detail) = self.catalogue.details.last_mut() else {
            return Task::none();
        };
        if detail.request.is_some() {
            return Task::none();
        }
        let source = self.source.clone();
        let headers = self.accounts.headers();
        let target = detail.target.clone();
        detail.error = None;
        self.catalogue.generation = self.catalogue.generation.wrapping_add(1);
        let generation = self.catalogue.generation;
        let (task, handle) = Task::perform(
            async move {
                match target {
                    Target::Playlist(playlist) if playlist.is_youtube() => {
                        crate::youtube::playlist(playlist, headers, offset).await
                    }
                    Target::Playlist(playlist) => source.playlist_tracks(playlist, offset).await,
                    Target::ArtistTracks(artist) => {
                        let id = artist.id.ok_or("ВК не вернул ID исполнителя")?;
                        source.artist_tracks(id, offset).await
                    }
                    Target::Artist(_) => Err("Сначала открой все треки исполнителя".into()),
                }
            },
            move |result| Message::Catalogue(Action::TracksLoaded(generation, offset, result)),
        )
        .abortable();
        detail.request = Some(handle);
        task
    }

    pub(crate) fn play_catalogue_list(&mut self, index: Option<usize>) -> Task<Message> {
        let Some(detail) = self.catalogue.details.last_mut() else {
            return Task::none();
        };
        if matches!(detail.target, Target::Playlist(_)) {
            detail.pending_play = Some(index);
            return self.continue_playlist_playback();
        }
        self.play_page(index)
    }

    fn continue_playlist_playback(&mut self) -> Task<Message> {
        let Some(detail) = self.catalogue.details.last_mut() else {
            return Task::none();
        };
        let next_offset = detail.tracks.as_ref().and_then(|tracks| tracks.next_offset);
        if let Some(offset) = next_offset {
            return self.load_catalogue_tracks(offset);
        }
        if let Some(index) = detail.pending_play.take() {
            return self.play_page(index);
        }
        Task::none()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::source::{demo_playlist, demo_tracks};

    #[test]
    fn starting_a_playlist_waits_for_all_pages_and_preserves_selection() {
        let mut app = App::new(true);
        let mut tracks = demo_tracks();
        let last = tracks.pop().unwrap();
        let selected = tracks[1].clone();
        let mut detail = Detail::new(Target::Playlist(demo_playlist("1", "Fixture", false)));
        detail.tracks = Some(LibraryPage {
            tracks,
            next_offset: Some(2),
            total: Some(3),
        });
        app.page = Page::Detail;
        app.catalogue.details.push(detail);
        drop(view::app(&app));

        let _fetch = app.play_catalogue_list(Some(1));
        assert!(app.track.is_none());
        assert_eq!(app.catalogue.detail().unwrap().pending_play, Some(Some(1)));
        let generation = app.catalogue.generation;
        let _play = app.catalogue_action(Action::TracksLoaded(
            generation,
            2,
            Ok(LibraryPage {
                tracks: vec![last.clone()],
                next_offset: None,
                total: Some(3),
            }),
        ));

        assert!(app.track.as_ref().unwrap().same(&selected));
        assert!(app.queue.next_track().unwrap().same(&last));
        assert_eq!(app.catalogue.detail().unwrap().pending_play, None);
    }

    #[test]
    fn back_restores_artist_and_rejects_late_tracks_from_release() {
        let mut app = App::new(true);
        app.page = Page::Search;
        let artist = demo_tracks()[0].artist_links().remove(0);
        let _first = app.catalogue_action(Action::Open(Target::Artist(artist.clone())));
        let generation = app.catalogue.generation;
        let _loaded = app.catalogue_action(Action::ArtistLoaded(
            generation,
            Ok(ArtistPage {
                artist,
                bio: None,
                tracks: demo_tracks().into_iter().cycle().take(6).collect(),
                releases: vec![demo_playlist("2", "Fixture", true)],
            }),
        ));
        assert_eq!(
            app.catalogue.detail().unwrap().popular_tracks().len(),
            POPULAR_PREVIEW
        );
        let _expanded = app.catalogue_action(Action::ExpandPopular);
        assert_eq!(app.catalogue.detail().unwrap().popular_tracks().len(), 6);
        let _scroll = app.catalogue_action(Action::ArtistScroll(130.));
        let _second = app.catalogue_action(Action::Open(Target::Playlist(demo_playlist(
            "2", "Fixture", true,
        ))));
        let stale = app.catalogue.generation;
        let _back = app.catalogue_action(Action::Back);
        let _ignored = app.catalogue_action(Action::TracksLoaded(
            stale,
            0,
            Ok(LibraryPage {
                tracks: demo_tracks(),
                next_offset: None,
                total: Some(3),
            }),
        ));

        let detail = app.catalogue.detail().unwrap();
        assert!(matches!(detail.target, Target::Artist(_)));
        assert!(detail.tracks.is_none());
        assert_eq!(detail.popular_tracks().len(), 6);
        assert_eq!(detail.artist_scroll, 130.);
        let _origin = app.catalogue_action(Action::Back);
        assert_eq!(app.page, Page::Search);
        assert!(app.catalogue.detail().is_none());
    }
}
