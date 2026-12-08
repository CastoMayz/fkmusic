use std::{
    path::{Path, PathBuf},
    time::Duration,
};

use rusqlite::{Connection, OptionalExtension, params, types::Type};
use serde::{Deserialize, Serialize};

use crate::{queue::PlaybackCollection, source::Track};

pub const FAVORITES: i64 = 1;

#[derive(Clone, Debug)]
pub struct Entry {
    pub id: i64,
    pub track: Track,
}

#[derive(Clone)]
pub struct LastPlayback {
    pub track: Track,
    pub position: Duration,
    pub collection: Option<PlaybackCollection>,
}

#[derive(Deserialize, Serialize)]
struct PlaybackMetadata {
    #[serde(flatten)]
    track: Track,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    collection: Option<PlaybackCollection>,
}

impl LastPlayback {
    pub fn new(
        mut track: Track,
        position: Duration,
        collection: Option<PlaybackCollection>,
    ) -> Self {
        let duration = Duration::from_secs(track.seconds.into());
        let position = if position >= duration {
            Duration::ZERO
        } else {
            position
        };
        track.vk_liked = None;
        Self {
            track,
            position,
            collection,
        }
    }
}

pub struct Library {
    db: Connection,
}

impl Library {
    pub fn open(root: &Path) -> Result<Self, Box<dyn std::error::Error>> {
        std::fs::create_dir_all(root)?;
        Ok(Self::new(Connection::open(
            root.join("vk-library.sqlite3"),
        )?)?)
    }

    pub fn demo() -> rusqlite::Result<Self> {
        Self::new(Connection::open_in_memory()?)
    }

    fn new(mut db: Connection) -> rusqlite::Result<Self> {
        db.execute_batch("PRAGMA foreign_keys = ON;
            BEGIN;
            CREATE TABLE IF NOT EXISTS tracks (
                id INTEGER PRIMARY KEY, owner TEXT NOT NULL, vk_id TEXT NOT NULL,
                title TEXT NOT NULL, artist TEXT NOT NULL, seconds INTEGER NOT NULL,
                UNIQUE(owner, vk_id)
            );
            CREATE TABLE IF NOT EXISTS playlists (id INTEGER PRIMARY KEY, name TEXT UNIQUE NOT NULL);
            CREATE TABLE IF NOT EXISTS playlist_tracks (
                playlist INTEGER NOT NULL REFERENCES playlists(id) ON DELETE CASCADE,
                track INTEGER NOT NULL REFERENCES tracks(id) ON DELETE CASCADE,
                position INTEGER NOT NULL, PRIMARY KEY (playlist, track)
            );
            INSERT OR IGNORE INTO playlists (id, name) VALUES (1, 'Избранное');
            CREATE TABLE IF NOT EXISTS last_playback (
                singleton INTEGER PRIMARY KEY CHECK (singleton = 1),
                track TEXT NOT NULL,
                position_ms INTEGER NOT NULL CHECK (position_ms >= 0)
            );
            COMMIT;")?;
        let transaction = db.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        let version: u32 =
            transaction.pragma_query_value(None, "user_version", |row| row.get(0))?;
        if version < 2 {
            transaction.execute_batch(
                "ALTER TABLE tracks ADD COLUMN subtitle TEXT;
                ALTER TABLE tracks ADD COLUMN artwork TEXT;
                PRAGMA user_version = 2;",
            )?;
        }
        transaction.commit()?;
        Ok(Self { db })
    }

    pub fn last_playback(&self) -> rusqlite::Result<Option<LastPlayback>> {
        self.db
            .query_row(
                "SELECT track, position_ms FROM last_playback WHERE singleton = 1",
                [],
                |row| {
                    let metadata: String = row.get(0)?;
                    let metadata: PlaybackMetadata =
                        serde_json::from_str(&metadata).map_err(|error| {
                            rusqlite::Error::FromSqlConversionFailure(
                                0,
                                Type::Text,
                                Box::new(error),
                            )
                        })?;
                    let position_ms: i64 = row.get(1)?;
                    Ok(LastPlayback::new(
                        metadata.track,
                        Duration::from_millis(position_ms.max(0) as u64),
                        metadata.collection,
                    ))
                },
            )
            .optional()
    }

    pub fn save_playback(&self, playback: &LastPlayback) -> rusqlite::Result<()> {
        let metadata = serde_json::to_string(&PlaybackMetadata {
            track: playback.track.clone(),
            collection: playback.collection.clone(),
        })
        .map_err(|error| rusqlite::Error::ToSqlConversionFailure(Box::new(error)))?;
        self.db.execute(
            "INSERT INTO last_playback (singleton, track, position_ms) VALUES (1, ?1, ?2)
             ON CONFLICT(singleton) DO UPDATE SET track=excluded.track, position_ms=excluded.position_ms",
            params![metadata, playback.position.as_millis() as i64],
        )?;
        Ok(())
    }

    pub fn save(&self, track: &Track) -> rusqlite::Result<i64> {
        self.db.query_row(
            "INSERT INTO tracks (owner,vk_id,title,artist,seconds,subtitle,artwork)
             VALUES (?1,?2,?3,?4,?5,?6,?7)
             ON CONFLICT(owner,vk_id) DO UPDATE SET
               title=excluded.title,artist=excluded.artist,seconds=excluded.seconds,
               subtitle=COALESCE(excluded.subtitle,tracks.subtitle),
               artwork=COALESCE(excluded.artwork,tracks.artwork)
             RETURNING id",
            params![
                track.owner,
                track.id,
                track.title,
                track.artist,
                track.seconds,
                track.subtitle,
                track.artwork
            ],
            |row| row.get(0),
        )
    }

    pub fn enrich(&self, track: &Track) -> rusqlite::Result<usize> {
        self.db.execute(
            "UPDATE tracks SET subtitle=COALESCE(?3,subtitle), artwork=COALESCE(?4,artwork)
             WHERE owner=?1 AND vk_id=?2
               AND ((?3 IS NOT NULL AND ?3 IS NOT subtitle) OR (?4 IS NOT NULL AND ?4 IS NOT artwork))",
            params![track.owner, track.id, track.subtitle, track.artwork],
        )
    }

    pub fn tracks(&self, playlist: Option<i64>) -> rusqlite::Result<Vec<Entry>> {
        let mut stmt = self.db.prepare(
            "SELECT t.id,t.owner,t.vk_id,t.title,t.artist,t.seconds,t.subtitle,t.artwork
            FROM tracks t LEFT JOIN playlist_tracks p ON p.track=t.id AND p.playlist=?1
            WHERE ?1 IS NULL OR p.track IS NOT NULL
            ORDER BY CASE WHEN ?1 IS NULL THEN -t.id ELSE p.position END",
        )?;
        stmt.query_map([playlist], |row| {
            Ok(Entry {
                id: row.get(0)?,
                track: Track {
                    owner: row.get(1)?,
                    id: row.get(2)?,
                    title: row.get(3)?,
                    artist: row.get(4)?,
                    seconds: row.get(5)?,
                    subtitle: row.get(6)?,
                    artwork: row.get(7)?,
                    artwork_alternates: Vec::new(),
                    album: None,
                    vk_liked: None,
                    release_id: None,
                    artists: Vec::new(),
                },
            })
        })?
        .collect()
    }

    pub fn playlists(&self) -> rusqlite::Result<Vec<(i64, String)>> {
        self.db
            .prepare("SELECT id,name FROM playlists ORDER BY id")?
            .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?
            .collect()
    }

    pub fn create_playlist(&self, name: &str) -> rusqlite::Result<i64> {
        self.db.query_row(
            "INSERT INTO playlists(name) VALUES (?1) RETURNING id",
            [name],
            |row| row.get(0),
        )
    }

    pub fn add_to(&self, playlist: i64, id: i64) -> rusqlite::Result<()> {
        self.db.execute("INSERT OR IGNORE INTO playlist_tracks(playlist,track,position)
            VALUES (?1,?2,(SELECT COALESCE(MAX(position),0)+1 FROM playlist_tracks WHERE playlist=?1))",
            params![playlist,id])?;
        Ok(())
    }

    pub fn remove_from(&self, playlist: i64, id: i64) -> rusqlite::Result<()> {
        self.db.execute(
            "DELETE FROM playlist_tracks WHERE playlist=?1 AND track=?2",
            params![playlist, id],
        )?;
        Ok(())
    }
}

#[cfg(target_os = "macos")]
pub fn default_dir() -> Result<PathBuf, String> {
    std::env::var_os("HOME")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .map(|home| {
            home.join("Library/Application Support")
                .join(crate::desktop::APP_ID)
        })
        .ok_or_else(|| "Не задан каталог данных пользователя".into())
}

#[cfg(not(target_os = "macos"))]
pub fn default_dir() -> Result<PathBuf, String> {
    std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".local/share")))
        .map(|root| root.join("fkmusic"))
        .ok_or_else(|| "Не задан каталог данных пользователя".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn playback_is_saved_separately_from_the_library() {
        let library = Library::demo().unwrap();
        let mut track = crate::source::demo_tracks().remove(0);
        track.vk_liked = Some(true);
        track.album = Some(Box::new(crate::source::demo_playlist(
            "album",
            "Альбом",
            true,
        )));
        let bookmark = LastPlayback::new(
            track.clone(),
            Duration::from_millis(12_300),
            Some(PlaybackCollection::Local(FAVORITES)),
        );
        library.save_playback(&bookmark).unwrap();
        let restored = library.last_playback().unwrap().unwrap();
        assert!(restored.track.same(&track));
        assert_eq!(restored.position, Duration::from_millis(12_300));
        assert_eq!(restored.track.vk_liked, None);
        assert_eq!(restored.track.album.as_ref().unwrap().id, "album");
        assert!(matches!(
            restored.collection,
            Some(PlaybackCollection::Local(FAVORITES))
        ));
        assert!(library.tracks(None).unwrap().is_empty());

        let finished = LastPlayback::new(track, Duration::from_secs(24), None);
        library.save_playback(&finished).unwrap();
        assert_eq!(
            library.last_playback().unwrap().unwrap().position,
            Duration::ZERO
        );
    }

    #[test]
    fn old_library_keeps_favorites_and_accepts_new_metadata() {
        let db = Connection::open_in_memory().unwrap();
        db.execute_batch(
            "CREATE TABLE tracks (
            id INTEGER PRIMARY KEY, owner TEXT NOT NULL, vk_id TEXT NOT NULL,
            title TEXT NOT NULL, artist TEXT NOT NULL, seconds INTEGER NOT NULL,
            UNIQUE(owner, vk_id));
            CREATE TABLE playlists (id INTEGER PRIMARY KEY, name TEXT UNIQUE NOT NULL);
            CREATE TABLE playlist_tracks (playlist INTEGER NOT NULL, track INTEGER NOT NULL,
                position INTEGER NOT NULL, PRIMARY KEY (playlist, track));
            INSERT INTO playlists VALUES (1, 'Избранное');
            INSERT INTO tracks VALUES (11, '-23', '32', 'Fixture', 'Artist', 100);
            INSERT INTO playlist_tracks VALUES (1, 11, 0);
            PRAGMA user_version=1;",
        )
        .unwrap();
        let library = Library::new(db).unwrap();
        let original = library.tracks(Some(FAVORITES)).unwrap().remove(0);
        assert_eq!(original.id, 11);
        assert_eq!(original.track.artwork, None);
        let mut updated = original.track.clone();
        updated.artwork = Some("https://sun9-4.vkuserphoto.ru/fixture.jpg".into());
        updated.subtitle = Some("Live".into());
        assert_eq!(library.enrich(&updated).unwrap(), 1);
        assert_eq!(library.enrich(&updated).unwrap(), 0);
        assert_eq!(library.save(&original.track).unwrap(), 11);
        let current = library.tracks(Some(FAVORITES)).unwrap().remove(0).track;
        assert_eq!(current.artwork, updated.artwork);
        assert_eq!(current.subtitle, updated.subtitle);
    }
}
