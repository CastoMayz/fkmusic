//! Account state and per-session requests. Navigation belongs to account_actions.
use super::Message;
use crate::source::Source;
use crate::{
    model::{AccountProfile, LibraryPage, PlaylistPage, Track, VkPlaylist},
    source::soundcloud,
    youtube::{self, Connection},
};
use iced::{Task, task::Handle};
use std::collections::{HashMap, HashSet};
use std::time::Instant;
use tokio::sync::mpsc;

struct AuthJob {
    handle: Handle,
    answers: mpsc::Sender<String>,
}

#[derive(Default)]
struct Credentials {
    username: String,
    password: String,
    answer: String,
}

#[derive(Default)]
pub(super) struct VkLogin {
    job: Option<AuthJob>,
    generation: u64,
    challenge: Option<String>,
    qr: Option<(iced::widget::qr_code::Data, Instant)>,
    input: Credentials,
    restoring_session: bool,
    forgetting_session: bool,
    forget_failed: bool,
}

pub(super) enum LoginInput {
    Username(String),
    Password(String),
    Answer(String),
    Challenge(String),
}

pub(super) struct Prompt<'a> {
    pub(super) username: &'a str,
    pub(super) password: &'a str,
    pub(super) answer: &'a str,
    pub(super) restoring_session: bool,
    pub(super) forgetting_session: bool,
    pub(super) forget_failed: bool,
    pub(super) challenge: Option<&'a str>,
    pub(super) qr_code: Option<&'a iced::widget::qr_code::Data>,
    pub(super) qr_expires: Option<Instant>,
}

impl VkLogin {
    pub(super) fn prompt(&self) -> Prompt<'_> {
        Prompt {
            username: &self.input.username,
            password: &self.input.password,
            answer: &self.input.answer,
            restoring_session: self.restoring_session,
            forgetting_session: self.forgetting_session,
            forget_failed: self.forget_failed,
            challenge: self.challenge.as_deref(),
            qr_code: self.qr.as_ref().map(|(code, _)| code),
            qr_expires: self.qr.as_ref().map(|(_, expires)| *expires),
        }
    }

    pub(super) fn has_credentials(&self) -> bool {
        !self.input.username.trim().is_empty() && !self.input.password.is_empty()
    }

    pub(super) fn busy(&self) -> bool {
        self.restoring_session || self.forgetting_session
    }

    pub(super) fn active(&self) -> bool {
        self.job.is_some()
    }
    pub(super) fn generation(&self) -> u64 {
        self.generation
    }

    pub(super) fn start(&mut self, source: Source, qr: bool) -> Task<Message> {
        self.cancel();
        let login = self.input.username.trim().to_owned();
        let password = std::mem::take(&mut self.input.password);
        let generation = self.generation;
        let (answers, input) = mpsc::channel(1);
        let (task, handle) = Task::run(
            iced::stream::channel(8, move |events| async move {
                source
                    .authenticate(qr, login, password, input, events)
                    .await;
            }),
            move |event| Message::Auth(generation, event),
        )
        .abortable();
        self.job = Some(AuthJob { handle, answers });
        task
    }

    pub(super) fn show_qr(&mut self, code: iced::widget::qr_code::Data, expires: Instant) {
        self.qr = Some((code, expires));
    }

    pub(super) fn expired(&self, now: Instant) -> bool {
        self.qr.as_ref().is_some_and(|(_, expires)| now >= *expires)
    }

    pub(super) fn edit(&mut self, input: LoginInput) {
        match input {
            LoginInput::Username(value) => self.input.username = value,
            LoginInput::Password(value) => self.input.password = value,
            LoginInput::Answer(value) => self.input.answer = value,
            LoginInput::Challenge(value) => self.challenge = Some(value),
        }
    }

    pub(super) fn restore(&mut self, source: Source) -> Task<Message> {
        self.restoring_session = true;
        Task::perform(
            async move { source.restore_saved_session().await },
            Message::SavedSessionLoaded,
        )
    }

    pub(super) fn forget(&mut self, source: Source) -> Task<Message> {
        self.forgetting_session = true;
        Task::perform(
            async move { source.forget_saved_session().await },
            Message::SessionForgotten,
        )
    }

    pub(super) fn finish_forgetting(&mut self, result: &Result<(), String>) {
        self.forgetting_session = false;
        self.forget_failed = result.is_err();
    }

    pub(super) fn finish_restore(&mut self) {
        self.restoring_session = false;
    }

    pub(super) fn submit_answer(&mut self) -> bool {
        if self.challenge.is_some()
            && !self.input.answer.trim().is_empty()
            && let Some(job) = &self.job
            && job
                .answers
                .try_send(std::mem::take(&mut self.input.answer))
                .is_ok()
        {
            self.challenge = None;
            return true;
        }
        false
    }

    pub(super) fn cancel(&mut self) {
        if let Some(job) = self.job.take() {
            job.handle.abort();
        }
        self.generation = self.generation.wrapping_add(1);
        self.finish(false);
    }

    pub(super) fn finish(&mut self, signed_in: bool) {
        if signed_in {
            self.forget_failed = false;
        }
        self.job = None;
        self.qr = None;
        self.challenge = None;
        self.input.answer.clear();
    }
}

#[derive(Default)]
pub(super) struct Accounts {
    pub(super) vk_profile: Option<AccountProfile>,
    pub(super) vk_error: Option<String>,
    pub(super) vk_auth_status: Option<String>,
    pub(super) youtube: Option<Connection>,
    pub(super) youtube_busy: bool,
    pub(super) youtube_error: Option<String>,
    pub(super) youtube_restore_failed: bool,
    pub(super) youtube_forget_failed: bool,
    pub(super) youtube_generation: u64,
    pub(super) youtube_ratings: YoutubeRatings,
    pub(super) library: Feed<LibraryPage>,
    pub(super) playlists: Feed<PlaylistPage>,
    pub(super) soundcloud: Option<soundcloud::Connection>,
    pub(super) soundcloud_busy: bool,
    pub(super) soundcloud_error: Option<String>,
    pub(super) soundcloud_restore_failed: bool,
    pub(super) soundcloud_forget_failed: bool,
    pub(super) soundcloud_generation: u64,
    pub(super) soundcloud_likes: HashSet<String>,
    pub(super) soundcloud_library: Feed<LibraryPage>,
    pub(super) soundcloud_playlists: Feed<PlaylistPage>,
}

#[derive(Default)]
pub(super) struct YoutubeRatings {
    likes: HashMap<String, Option<bool>>,
    pending_likes: HashSet<String>,
    pending_dislikes: HashSet<String>,
}

impl YoutubeRatings {
    pub(super) fn youtube_dislike_pending(&self, id: &str) -> bool {
        self.pending_dislikes.contains(id)
    }

    pub(super) fn finish_youtube_dislike(&mut self, id: &str, confirmed: bool) {
        self.pending_dislikes.remove(id);
        if confirmed {
            self.likes.insert(id.to_owned(), Some(false));
        }
    }

    pub(super) fn known_like(&self, id: &str) -> Option<bool> {
        self.likes.get(id).copied().flatten()
    }
    pub(super) fn import_like(&mut self, id: String) {
        self.likes.entry(id).or_default().get_or_insert(true);
    }
    pub(super) fn finish_like(&mut self, id: &str, confirmed: Option<bool>) {
        self.pending_likes.remove(id);
        if let Some(liked) = confirmed {
            self.likes.insert(id.to_owned(), Some(liked));
        }
    }
    fn mark(&mut self, id: &str, liked: bool) {
        self.likes.insert(id.to_owned(), Some(liked));
    }
    fn begin(&mut self, id: &str, dislike: bool) -> bool {
        let pending = if dislike {
            &mut self.pending_dislikes
        } else {
            &mut self.pending_likes
        };
        pending.insert(id.to_owned())
    }
}

pub(super) struct Feed<T> {
    listing: Option<T>,
    request: Option<Handle>,
    error: Option<String>,
    generation: u64,
}

impl<T> Default for Feed<T> {
    fn default() -> Self {
        Self {
            listing: None,
            request: None,
            error: None,
            generation: 0,
        }
    }
}

impl<T> Feed<T> {
    pub(super) fn request(&mut self, start: impl FnOnce(u64) -> Task<Message>) -> Task<Message> {
        if self.is_loading() {
            return Task::none();
        }
        self.generation = self.generation.wrapping_add(1);
        self.error = None;
        let (task, handle) = start(self.generation).abortable();
        self.request = Some(handle);
        task
    }

    pub(super) fn accepts(&self, generation: u64) -> bool {
        self.generation == generation
    }

    pub(super) fn complete(
        &mut self,
        result: Result<T, String>,
        merge: impl FnOnce(&mut Option<T>, T),
    ) {
        self.request = None;
        match result {
            Ok(page) => merge(&mut self.listing, page),
            Err(error) => self.error = Some(error),
        }
    }

    pub(super) fn is_loaded(&self) -> bool {
        self.listing.is_some()
    }

    pub(super) fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    pub(super) fn is_loading(&self) -> bool {
        self.request.is_some()
    }

    pub(super) fn cancel(&mut self) {
        if let Some(request) = self.request.take() {
            request.abort();
        }
        let generation = self.generation.wrapping_add(1);
        *self = Self {
            generation,
            ..Self::default()
        };
    }
}

impl Feed<LibraryPage> {
    pub(super) fn tracks(&self) -> &[Track] {
        self.listing
            .as_ref()
            .map_or(&[], |page| page.tracks.as_slice())
    }

    pub(super) fn total(&self) -> Option<u32> {
        self.listing.as_ref().and_then(|page| page.total)
    }

    pub(super) fn next_offset(&self) -> Option<u32> {
        self.listing.as_ref().and_then(|page| page.next_offset)
    }

    pub(super) fn retain_tracks(&mut self, mut keep: impl FnMut(&Track) -> bool) {
        if let Some(listing) = &mut self.listing {
            listing.tracks.retain(|track| keep(track));
        }
    }
}

impl Feed<PlaylistPage> {
    pub(super) fn items(&self) -> &[VkPlaylist] {
        self.listing
            .as_ref()
            .map_or(&[], |page| page.items.as_slice())
    }

    pub(super) fn total(&self) -> Option<u32> {
        self.listing.as_ref().and_then(|page| page.total)
    }
}

#[derive(Clone)]
pub enum Action {
    Open,
    VkProfile(u64, Result<AccountProfile, String>),
    ReloadVk,
    YouTubeBrowser,
    #[cfg(any(windows, target_os = "macos"))]
    YouTubeGuide,
    #[cfg(any(windows, target_os = "macos"))]
    YouTubeClipboard,
    #[cfg(any(windows, target_os = "macos"))]
    YouTubeHeaders(Option<String>),
    YouTubeConnected(Result<Option<Connection>, String>),
    RetryYouTubeRestore,
    YouTubeRestored(Result<Option<Connection>, String>),
    YouTubeSaved(Result<(), String>),
    YouTubeDisconnect,
    YouTubeForgotten(Result<(), String>),
    Library(u32),
    LibraryLoaded(u64, u32, Result<LibraryPage, String>),
    Playlists,
    PlaylistsLoaded(u64, Result<PlaylistPage, String>),
    SongLikeLoaded(u64, String, bool, Result<bool, String>),
    SongDislikeLoaded(u64, String, bool, Result<bool, String>),
    LikedIdsLoaded(u64, Result<Vec<String>, String>),
    SoundCloudBrowser,
    SoundCloudClipboard,
    SoundCloudTokenInput(Option<String>),
    SoundCloudConnected(Result<Option<soundcloud::Connection>, String>),
    RetrySoundCloudRestore,
    SoundCloudRestored(Result<Option<soundcloud::Connection>, String>),
    SoundCloudSaved(Result<(), String>),
    SoundCloudDisconnect,
    SoundCloudForgotten(Result<(), String>),
    SoundCloudLibrary(u32),
    SoundCloudLibraryLoaded(u64, u32, Result<LibraryPage, String>),
    SoundCloudPlaylists,
    SoundCloudPlaylistsLoaded(u64, Result<PlaylistPage, String>),
    SoundCloudLikedIdsLoaded(u64, Result<Vec<String>, String>),
}

impl Accounts {
    pub(super) fn can_rate_youtube(&self) -> bool {
        self.youtube.is_some() && !self.youtube_busy
    }

    pub(super) fn remove_soundcloud_like(&mut self, id: &str) {
        self.soundcloud_likes.remove(id);
        self.soundcloud_library.retain_tracks(|item| item.id != id);
    }

    pub(super) fn mark_youtube_like(&mut self, id: &str, liked: bool) {
        self.youtube_ratings.mark(id, liked);
        if !liked {
            self.library.retain_tracks(|item| item.id != id);
        }
    }

    pub(super) fn youtube_set_like(&mut self, id: String, liked: bool) -> Task<Message> {
        if self.youtube_busy {
            return Task::none();
        }
        let Some(headers) = self.headers() else {
            return Task::none();
        };
        if !self.youtube_ratings.begin(&id, false) {
            return Task::none();
        }
        let generation = self.youtube_generation;
        Task::perform(
            youtube::set_song_like(headers, id.clone(), liked),
            move |result| {
                action(Action::SongLikeLoaded(
                    generation,
                    id.clone(),
                    liked,
                    result,
                ))
            },
        )
    }

    pub(super) fn youtube_set_dislike(&mut self, id: String, disliked: bool) -> Task<Message> {
        if self.youtube_busy {
            return Task::none();
        }
        let Some(headers) = self.headers() else {
            return Task::none();
        };
        if !self.youtube_ratings.begin(&id, true) {
            return Task::none();
        }
        let generation = self.youtube_generation;
        Task::perform(
            youtube::set_song_dislike(headers, id.clone(), disliked),
            move |result| {
                action(Action::SongDislikeLoaded(
                    generation,
                    id.clone(),
                    disliked,
                    result,
                ))
            },
        )
    }

    pub(super) fn headers(&self) -> Option<serde_json::Value> {
        self.youtube.as_ref().map(|account| account.headers.clone())
    }

    pub(super) fn soundcloud_user_id(&self) -> Option<String> {
        self.soundcloud
            .as_ref()
            .map(|account| account.user_id.clone())
    }

    pub(super) fn clear_youtube_data(&mut self) {
        self.youtube_generation = self.youtube_generation.wrapping_add(1);
        self.youtube_ratings = YoutubeRatings::default();
        self.library.cancel();
        self.playlists.cancel();
    }

    pub(super) fn clear_soundcloud_data(&mut self) {
        self.soundcloud_generation = self.soundcloud_generation.wrapping_add(1);
        self.soundcloud_likes.clear();
        self.soundcloud_library.cancel();
        self.soundcloud_playlists.cancel();
    }
}

pub(super) fn action(action: Action) -> Message {
    Message::Accounts(action)
}

pub(super) fn merge_library_page(
    listing: &mut Option<LibraryPage>,
    page: LibraryPage,
    offset: u32,
) {
    if offset == 0 {
        *listing = None;
    }
    let current = listing.get_or_insert_with(|| LibraryPage {
        tracks: Vec::new(),
        next_offset: None,
        total: None,
    });
    let mut seen: HashSet<_> = current.tracks.iter().map(Track::vk_key).collect();
    current.tracks.extend(
        page.tracks
            .into_iter()
            .filter(|track| seen.insert(track.vk_key())),
    );
    current.next_offset = page.next_offset;
    current.total = page.total.or(current.total);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn qr_expiration_is_inclusive_and_cancel_clears_the_deadline() {
        let mut login = VkLogin::default();
        let now = Instant::now();
        let deadline = now + std::time::Duration::from_secs(60);
        login.show_qr(iced::widget::qr_code::Data::new("test").unwrap(), deadline);
        assert!(!login.expired(now));
        assert!(login.expired(deadline));
        login.cancel();
        assert!(!login.expired(deadline));
        assert!(login.prompt().qr_code.is_none());
    }

    #[test]
    fn disconnect_invalidates_feed_and_pending_ratings() {
        let mut accounts = Accounts::default();
        drop(accounts.library.request(|_| Task::none()));
        assert!(accounts.library.accepts(1));
        assert!(accounts.youtube_ratings.begin("song", true));
        assert!(!accounts.youtube_ratings.begin("song", true));
        accounts.clear_youtube_data();
        assert!(!accounts.library.accepts(1));
        assert!(!accounts.library.is_loading());
        assert!(accounts.youtube_ratings.begin("song", true));
    }

    #[test]
    fn imported_likes_do_not_overwrite_an_explicit_unlike() {
        let mut ratings = YoutubeRatings::default();
        ratings.mark("song", false);
        ratings.import_like("song".into());
        assert_eq!(ratings.known_like("song"), Some(false));
    }
}
