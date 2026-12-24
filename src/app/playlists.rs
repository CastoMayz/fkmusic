use super::{
    App, Message, accounts, catalogue,
    transition::{OutgoingPage, PageTransition},
};
use crate::{
    library::FAVORITES,
    model::{
        BrowseSource, Page, Platform, PlayerScreen, PlaylistChange, PlaylistPrompt, Track,
        VkPlaylist,
    },
    youtube,
};
use iced::Task;

#[derive(Clone)]
pub enum Action {
    LocalName(String),
    CreateLocal,
    RemoteName(String),
    CreateRemote,
    ChooseRemote(Track),
    CancelRemote,
    AddRemote(VkPlaylist),
    RemoteChanged(Platform, u64, PlaylistChange, Result<(), String>),
    StartRenameLocal(i64),
    StartDeleteLocal(i64),
    StartRenameRemote(VkPlaylist),
    StartDeleteRemote(VkPlaylist),
    PromptInput(String),
    ConfirmPrompt,
    CancelPrompt,
    RemoveRemoteTrack(VkPlaylist, Track),
    AddCurrent(i64),
    AddToLocal(i64),
    RemoveFrom(i64, i64),
}

impl App {
    pub(super) fn playlist_action(&mut self, action: Action) -> Task<Message> {
        match action {
            Action::LocalName(name) => self.playlist_name = name,
            Action::CreateLocal => {
                let name = self.playlist_name.trim();
                if !name.is_empty()
                    && let Some(library) = &self.library
                {
                    match library.create_playlist(name) {
                        Ok(id) => {
                            let prev = self.page;
                            self.playlist_name.clear();
                            if matches!(prev, Page::Library(None) | Page::Playlists) {
                                self.page_transition =
                                    Some(PageTransition::fade(OutgoingPage::Page(prev)));
                            }
                            self.playlists_source = BrowseSource::Fk;
                            self.page = Page::Library(Some(id));
                            self.library_query.clear();
                            self.track_viewport = (0, 0);
                            self.refresh_library();
                        }
                        Err(error) => self.fail(error),
                    }
                }
            }
            Action::RemoteName(name) => self.remote_playlist_name = name,
            Action::CreateRemote => {
                let name = self.remote_playlist_name.trim();
                if let Some(platform) = self.playlists_source.platform()
                    && !name.is_empty()
                    && name.chars().count() <= 150
                {
                    return self
                        .change_remote_playlist(platform, PlaylistChange::Create(name.into()));
                }
            }
            Action::ChooseRemote(track) if !self.remote_playlist_busy => {
                let platform = track.platform();
                self.remote_playlist_track = Some(track);
                self.show_player_screen(PlayerScreen::Library);
                if !self.playlists_source.is_fk() {
                    self.playlists_source = platform.into();
                }
                return self.handle(Message::Page(Page::Playlists));
            }
            Action::ChooseRemote(_) => {}
            Action::CancelRemote if !self.remote_playlist_busy => {
                self.remote_playlist_track = None;
            }
            Action::CancelRemote => {}
            Action::AddRemote(playlist) => {
                if let Some(track) = self.remote_playlist_track.clone()
                    && self.can_add_to_remote_playlist(&playlist, &track)
                {
                    let platform = playlist.platform();
                    let (playlist_id, track_id) = match platform {
                        Platform::YouTube | Platform::SoundCloud => (playlist.id, track.id),
                        Platform::Vk => (
                            format!("{}_{}", playlist.owner, playlist.id),
                            track.vk_key(),
                        ),
                    };
                    return self.change_remote_playlist(
                        platform,
                        PlaylistChange::Add {
                            playlist_id,
                            track_id,
                        },
                    );
                }
            }
            Action::StartRenameLocal(id) if id != FAVORITES => {
                if let Some((_, current)) = self.playlists.iter().find(|(key, _)| *key == id) {
                    self.playlist_prompt = Some(PlaylistPrompt::RenameLocal {
                        id,
                        name: current.clone(),
                    });
                }
            }
            Action::StartRenameLocal(_) => {}
            Action::StartDeleteLocal(id) if id != FAVORITES => {
                self.playlist_prompt = Some(PlaylistPrompt::DeleteLocal { id });
            }
            Action::StartDeleteLocal(_) => {}
            Action::StartRenameRemote(playlist) if !self.remote_playlist_busy => {
                if self.can_edit_remote_playlist(&playlist) {
                    let name = playlist.title.clone();
                    self.playlist_prompt = Some(PlaylistPrompt::RenameRemote { playlist, name });
                }
            }
            Action::StartRenameRemote(_) => {}
            Action::StartDeleteRemote(playlist) if !self.remote_playlist_busy => {
                if self.can_edit_remote_playlist(&playlist) {
                    self.playlist_prompt = Some(PlaylistPrompt::DeleteRemote { playlist });
                }
            }
            Action::StartDeleteRemote(_) => {}
            Action::PromptInput(value) => match &mut self.playlist_prompt {
                Some(PlaylistPrompt::RenameLocal { name, .. })
                | Some(PlaylistPrompt::RenameRemote { name, .. }) => *name = value,
                _ => {}
            },
            Action::CancelPrompt if !self.remote_playlist_busy => {
                self.playlist_prompt = None;
            }
            Action::CancelPrompt => {}
            Action::ConfirmPrompt => match self.playlist_prompt.clone() {
                Some(PlaylistPrompt::RenameLocal { id, name }) => {
                    let name = name.trim();
                    if !name.is_empty()
                        && let Some(library) = &self.library
                    {
                        match library.rename_playlist(id, name) {
                            Ok(_) => {
                                self.playlist_prompt = None;
                                self.refresh_library();
                                self.note("Плейлист переименован");
                            }
                            Err(error) => self.fail(error),
                        }
                    }
                }
                Some(PlaylistPrompt::DeleteLocal { id }) => {
                    if let Some(library) = &self.library {
                        match library.delete_playlist(id) {
                            Ok(_) => {
                                self.playlist_prompt = None;
                                if self.page == Page::Library(Some(id)) {
                                    self.page_transition = self.exit_local_playlist(id);
                                    self.playlists_source = BrowseSource::Fk;
                                    self.page = Page::Playlists;
                                    self.library_query.clear();
                                    self.track_viewport = (0, 0);
                                }
                                self.refresh_library();
                                self.note("Плейлист удалён");
                            }
                            Err(error) => self.library_error("Не удалось удалить плейлист", error),
                        }
                    }
                }
                Some(PlaylistPrompt::RenameRemote { playlist, name }) => {
                    let title = name.trim();
                    if !title.is_empty()
                        && title.chars().count() <= 150
                        && self.can_edit_remote_playlist(&playlist)
                    {
                        let platform = playlist.platform();
                        return self.change_remote_playlist(
                            platform,
                            PlaylistChange::Rename {
                                playlist,
                                title: title.into(),
                            },
                        );
                    }
                }
                Some(PlaylistPrompt::DeleteRemote { playlist })
                    if self.can_edit_remote_playlist(&playlist) =>
                {
                    let platform = playlist.platform();
                    return self
                        .change_remote_playlist(platform, PlaylistChange::Delete { playlist });
                }
                _ => {}
            },
            Action::RemoveRemoteTrack(playlist, track) => {
                if self.can_edit_remote_playlist(&playlist)
                    && playlist.platform() == track.platform()
                {
                    let platform = playlist.platform();
                    return self.change_remote_playlist(
                        platform,
                        PlaylistChange::Remove {
                            playlist,
                            track: Box::new(track),
                        },
                    );
                }
            }
            Action::RemoteChanged(platform, generation, change, result) => {
                self.remote_playlist_busy = false;
                let active_generation = match platform {
                    Platform::YouTube => self.accounts.youtube_generation,
                    Platform::SoundCloud => self.accounts.soundcloud_generation,
                    Platform::Vk => self.login.generation(),
                };
                if generation != active_generation {
                    return Task::none();
                }
                match result {
                    Ok(()) => {
                        let mut extra = Task::none();
                        match &change {
                            PlaylistChange::Create(_) => {
                                self.remote_playlist_name.clear();
                                self.note("Плейлист создан");
                            }
                            PlaylistChange::Add { .. } => {
                                self.remote_playlist_track = None;
                                self.note("Трек добавлен в плейлист");
                            }
                            PlaylistChange::Remove { playlist, track } => {
                                self.catalogue.remove_playlist_track(playlist, track);
                                self.note("Трек убран из плейлиста");
                            }
                            PlaylistChange::Rename { playlist, title } => {
                                self.playlist_prompt = None;
                                self.catalogue.rename_playlist(playlist, title);
                                self.note("Плейлист переименован");
                            }
                            PlaylistChange::Delete { playlist } => {
                                self.playlist_prompt = None;
                                self.note("Плейлист удалён");
                                if self.catalogue.is_open_playlist(playlist) {
                                    extra = self.catalogue_action(catalogue::Action::Back);
                                }
                            }
                        }
                        let refresh = match platform {
                            Platform::YouTube => {
                                self.accounts.playlists.cancel();
                                self.accounts_action(accounts::Action::Playlists)
                            }
                            Platform::SoundCloud => {
                                self.accounts.soundcloud_playlists.cancel();
                                self.accounts_action(accounts::Action::SoundCloudPlaylists)
                            }
                            Platform::Vk => {
                                self.catalogue.clear_vk_playlists();
                                self.catalogue_action(catalogue::Action::Playlists(0))
                            }
                        };
                        return Task::batch([extra, refresh]);
                    }
                    Err(error) => {
                        match platform {
                            Platform::YouTube => {
                                self.youtube_session_rejected(&error);
                            }
                            Platform::SoundCloud => {
                                self.soundcloud_session_rejected(&error);
                            }
                            Platform::Vk => {}
                        }
                        self.fail(error);
                        return match platform {
                            Platform::YouTube => self.accounts_action(accounts::Action::Playlists),
                            Platform::SoundCloud => {
                                self.accounts_action(accounts::Action::SoundCloudPlaylists)
                            }
                            Platform::Vk => self.catalogue_action(catalogue::Action::Playlists(0)),
                        };
                    }
                }
            }
            Action::AddCurrent(playlist) => {
                if let (Some(track), Some(library)) = (&self.track, &self.library) {
                    let result = library
                        .save(track)
                        .and_then(|id| library.add_to(playlist, id));
                    self.library_change(result, "Текущий трек добавлен в плейлист");
                }
            }
            Action::AddToLocal(playlist) if !self.remote_playlist_busy => {
                self.add_to_local_playlist(playlist);
            }
            Action::AddToLocal(_) => {}
            Action::RemoveFrom(playlist, id) => {
                if playlist == FAVORITES
                    && let Some(track) = self
                        .entries
                        .iter()
                        .find(|entry| entry.id == id)
                        .map(|entry| entry.track.clone())
                    && self.is_favorite(&track)
                {
                    return self.toggle_favorite(track);
                }
                if let Some(library) = &self.library {
                    let result = library.remove_from(playlist, id);
                    self.library_change(result, "Трек убран из плейлиста");
                }
            }
        }
        Task::none()
    }

    fn change_remote_playlist(
        &mut self,
        platform: Platform,
        change: PlaylistChange,
    ) -> Task<Message> {
        if self.remote_playlist_busy {
            return Task::none();
        }
        let change_copy = change.clone();
        let task = match platform {
            Platform::YouTube => {
                let Some(headers) = self.accounts.headers() else {
                    return Task::none();
                };
                if self.accounts.youtube_busy {
                    return Task::none();
                }
                let generation = self.accounts.youtube_generation;
                Task::perform(youtube::change_playlist(headers, change), move |result| {
                    Message::Playlist(Action::RemoteChanged(
                        platform,
                        generation,
                        change_copy,
                        result,
                    ))
                })
            }
            Platform::SoundCloud => {
                if !self.source.has_soundcloud() || self.accounts.soundcloud_busy {
                    return Task::none();
                }
                let source = self.source.clone();
                let generation = self.accounts.soundcloud_generation;
                Task::perform(
                    async move { source.change_playlist(platform, change).await },
                    move |result| {
                        Message::Playlist(Action::RemoteChanged(
                            platform,
                            generation,
                            change_copy,
                            result,
                        ))
                    },
                )
            }
            Platform::Vk => {
                if self.source.is_demo() || !self.source.has_vk_library() {
                    return Task::none();
                }
                let source = self.source.clone();
                let generation = self.login.generation();
                Task::perform(
                    async move { source.change_playlist(platform, change).await },
                    move |result| {
                        Message::Playlist(Action::RemoteChanged(
                            platform,
                            generation,
                            change_copy,
                            result,
                        ))
                    },
                )
            }
        };
        self.remote_playlist_busy = true;
        task
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{LibraryPage, demo_playlist, demo_tracks};
    #[test]
    fn local_playlist_prompt_renames_and_deletes_playlist() {
        let mut app = App::new(true);
        let library = app.library.as_ref().unwrap();
        let id = library.create_playlist("Старое").unwrap();
        app.refresh_library();
        app.page = Page::Library(Some(id));

        drop(app.handle(Message::Playlist(Action::StartRenameLocal(id))));
        drop(app.handle(Message::Playlist(Action::PromptInput("Новое".into()))));
        drop(app.handle(Message::Playlist(Action::ConfirmPrompt)));
        assert!(app.playlist_prompt.is_none());
        assert!(
            app.playlists
                .iter()
                .any(|(key, name)| *key == id && name == "Новое")
        );

        drop(app.handle(Message::Playlist(Action::StartDeleteLocal(id))));
        drop(app.handle(Message::Playlist(Action::ConfirmPrompt)));
        assert!(app.playlist_prompt.is_none());
        assert_eq!(app.page, Page::Playlists);
        assert_eq!(app.playlists_source, BrowseSource::Fk);
        assert!(!app.playlists.iter().any(|(key, _)| *key == id));
    }

    #[test]
    fn remote_playlist_changes_update_open_detail_and_close_on_delete() {
        let mut app = App::new(true);
        let playlist = demo_playlist("1", "Вечерние записи", false);
        let tracks = demo_tracks();
        let removed = tracks[0].clone();
        drop(app.handle(Message::Catalogue(catalogue::Action::Open(
            catalogue::Target::Playlist(playlist.clone()),
        ))));
        let generation = app.catalogue.request_generation();
        drop(
            app.handle(Message::Catalogue(catalogue::Action::TracksLoaded(
                generation,
                0,
                Ok(LibraryPage {
                    tracks,
                    next_offset: None,
                    total: Some(3),
                }),
            ))),
        );

        let auth_gen = app.login.generation();
        drop(app.handle(Message::Playlist(Action::RemoteChanged(
            Platform::Vk,
            auth_gen,
            PlaylistChange::Rename {
                playlist: playlist.clone(),
                title: "Ночное".into(),
            },
            Ok(()),
        ))));
        assert!(matches!(
            &app.catalogue.detail().unwrap().target,
            catalogue::Target::Playlist(current) if current.title == "Ночное"
        ));

        drop(app.handle(Message::Playlist(Action::RemoteChanged(
            Platform::Vk,
            auth_gen,
            PlaylistChange::Remove {
                playlist: playlist.clone(),
                track: Box::new(removed.clone()),
            },
            Ok(()),
        ))));
        assert_eq!(app.catalogue.detail().unwrap().tracks().len(), 2);
        assert!(
            !app.catalogue
                .detail()
                .unwrap()
                .tracks()
                .iter()
                .any(|track| track.same(&removed))
        );

        drop(app.handle(Message::Playlist(Action::RemoteChanged(
            Platform::Vk,
            auth_gen,
            PlaylistChange::Delete { playlist },
            Ok(()),
        ))));
        assert!(app.catalogue.detail().is_none());
        assert_ne!(app.page, Page::Detail);
    }
}
