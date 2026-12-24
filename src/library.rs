use std::{
    collections::{HashMap, HashSet},
    path::Path,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use rusqlite::{Connection, OptionalExtension, params, types::Type};
use serde::{Deserialize, Serialize};

use crate::model::{
    AppSettings, DislikedTrack, Platform, PlaybackCollection, Track, WaveTaste,
    canonical_track_key, normalize_artist,
};

pub const FAVORITES: i64 = 1;
pub const DEFAULT_VOLUME: f32 = 0.65;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SavedVolume {
    pub volume: f32,
    pub last_audible: f32,
}

impl Default for SavedVolume {
    fn default() -> Self {
        Self {
            volume: DEFAULT_VOLUME,
            last_audible: DEFAULT_VOLUME,
        }
    }
}

impl SavedVolume {
    pub fn new(volume: f32, last_audible: f32) -> Self {
        let volume = if volume.is_finite() {
            volume.clamp(0., 1.)
        } else {
            DEFAULT_VOLUME
        };
        let last_audible = if volume > 0. {
            volume
        } else if last_audible.is_finite() && last_audible > 0. {
            last_audible.min(1.)
        } else {
            DEFAULT_VOLUME
        };
        Self {
            volume,
            last_audible,
        }
    }
}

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

fn playlist_name_error(error: rusqlite::Error) -> String {
    if matches!(&error, rusqlite::Error::SqliteFailure(code, _)
        if code.extended_code == rusqlite::ffi::SQLITE_CONSTRAINT_UNIQUE)
    {
        "Плейлист с таким названием уже существует".into()
    } else {
        eprintln!("Не удалось сохранить название плейлиста: {error}");
        "Не удалось сохранить плейлист. Проверь доступ к папке данных приложения и свободное место на диске.".into()
    }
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
            CREATE INDEX IF NOT EXISTS playlist_tracks_by_track ON playlist_tracks(track);
            CREATE TEMP TRIGGER prune_unlinked_track AFTER DELETE ON main.playlist_tracks
            WHEN NOT EXISTS (SELECT 1 FROM playlist_tracks WHERE track=OLD.track)
            BEGIN
                DELETE FROM tracks WHERE id=OLD.track;
            END;
            INSERT OR IGNORE INTO playlists (id, name) VALUES (1, 'Избранное');
            CREATE TABLE IF NOT EXISTS last_playback (
                singleton INTEGER PRIMARY KEY CHECK (singleton = 1),
                track TEXT NOT NULL,
                position_ms INTEGER NOT NULL CHECK (position_ms >= 0)
            );
            CREATE TABLE IF NOT EXISTS audio_settings (
                singleton INTEGER PRIMARY KEY CHECK (singleton = 1),
                volume REAL NOT NULL CHECK (volume >= 0.0 AND volume <= 1.0),
                last_audible_volume REAL NOT NULL CHECK (last_audible_volume > 0.0 AND last_audible_volume <= 1.0)
            );
            CREATE TABLE IF NOT EXISTS app_settings (
                singleton INTEGER PRIMARY KEY CHECK (singleton = 1),
                data TEXT NOT NULL
            );
            CREATE TABLE IF NOT EXISTS wave_artist_weights (
                artist_key TEXT PRIMARY KEY,
                score REAL NOT NULL,
                updated_at INTEGER NOT NULL
            );
            CREATE TABLE IF NOT EXISTS wave_track_signals (
                canonical_key TEXT PRIMARY KEY,
                track_json TEXT,
                signal INTEGER NOT NULL,
                updated_at INTEGER NOT NULL
            );
            CREATE TABLE IF NOT EXISTS suppressed_likes (
                track_key TEXT PRIMARY KEY
            );
            CREATE TABLE IF NOT EXISTS disliked_tracks (
                track_key TEXT PRIMARY KEY,
                platform TEXT NOT NULL,
                artist_key TEXT NOT NULL,
                canonical_key TEXT NOT NULL,
                track_json TEXT NOT NULL,
                updated_at INTEGER NOT NULL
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
        if version < 3 {
            // Older versions did not distinguish offline ratings from synced ones.
            transaction.execute_batch(
                "ALTER TABLE disliked_tracks ADD COLUMN remote INTEGER NOT NULL DEFAULT 0;
                 UPDATE disliked_tracks SET remote=1 WHERE platform IN ('vk', 'youtube');
                 PRAGMA user_version = 3;",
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

    pub fn volume(&self) -> rusqlite::Result<Option<SavedVolume>> {
        self.db
            .query_row(
                "SELECT volume, last_audible_volume FROM audio_settings WHERE singleton = 1",
                [],
                |row| {
                    let volume: f64 = row.get(0)?;
                    let last_audible: f64 = row.get(1)?;
                    Ok(SavedVolume::new(volume as f32, last_audible as f32))
                },
            )
            .optional()
    }

    pub fn save_volume(&self, state: SavedVolume) -> rusqlite::Result<()> {
        let state = SavedVolume::new(state.volume, state.last_audible);
        self.db.execute(
            "INSERT INTO audio_settings (singleton, volume, last_audible_volume) VALUES (1, ?1, ?2)
             ON CONFLICT(singleton) DO UPDATE SET
               volume=excluded.volume,
               last_audible_volume=excluded.last_audible_volume",
            params![f64::from(state.volume), f64::from(state.last_audible)],
        )?;
        Ok(())
    }

    pub fn settings(&self) -> rusqlite::Result<Option<AppSettings>> {
        self.db
            .query_row(
                "SELECT data FROM app_settings WHERE singleton = 1",
                [],
                |row| {
                    let raw: String = row.get(0)?;
                    let parsed: AppSettings = serde_json::from_str(&raw).map_err(|error| {
                        rusqlite::Error::FromSqlConversionFailure(0, Type::Text, Box::new(error))
                    })?;
                    Ok(parsed.sanitized())
                },
            )
            .optional()
    }

    pub fn save_settings(&self, settings: &AppSettings) -> rusqlite::Result<()> {
        let data = serde_json::to_string(&settings.clone().sanitized())
            .map_err(|error| rusqlite::Error::ToSqlConversionFailure(Box::new(error)))?;
        self.db.execute(
            "INSERT INTO app_settings (singleton, data) VALUES (1, ?1)
             ON CONFLICT(singleton) DO UPDATE SET data=excluded.data",
            params![data],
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
                track: track_from_row(row, 1)?,
            })
        })?
        .collect()
    }

    pub fn favorite_tracks(&self) -> rusqlite::Result<Vec<Track>> {
        let mut stmt = self.db.prepare(
            "SELECT t.owner,t.vk_id,t.title,t.artist,t.seconds,t.subtitle,t.artwork
            FROM tracks t
            JOIN playlist_tracks p ON p.track=t.id AND p.playlist=?1
            ORDER BY p.position DESC",
        )?;
        stmt.query_map([FAVORITES], |row| track_from_row(row, 0))?
            .collect()
    }

    pub fn playlists(&self) -> rusqlite::Result<Vec<(i64, String)>> {
        self.db
            .prepare(
                "SELECT id,name FROM playlists
                WHERE id != ?1 OR EXISTS (SELECT 1 FROM playlist_tracks WHERE playlist=?1)
                ORDER BY id",
            )?
            .query_map([FAVORITES], |row| Ok((row.get(0)?, row.get(1)?)))?
            .collect()
    }

    pub fn create_playlist(&self, name: &str) -> Result<i64, String> {
        self.db
            .query_row(
                "INSERT INTO playlists(name) VALUES (?1) RETURNING id",
                [name.trim()],
                |row| row.get(0),
            )
            .map_err(playlist_name_error)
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

    pub fn set_favorite(&self, track: &Track, liked: bool) -> rusqlite::Result<()> {
        if liked {
            let id = self.save(track)?;
            self.add_to(FAVORITES, id)?;
            Ok(())
        } else {
            self.remove_favorite_key(&track.owner, &track.id)
        }
    }

    pub fn remove_favorite_key(&self, owner: &str, id: &str) -> rusqlite::Result<()> {
        let row_id: Option<i64> = self
            .db
            .query_row(
                "SELECT id FROM tracks WHERE owner=?1 AND vk_id=?2",
                params![owner, id],
                |row| row.get(0),
            )
            .optional()?;
        if let Some(row_id) = row_id {
            self.remove_from(FAVORITES, row_id)?;
        }
        Ok(())
    }

    pub fn import_favorites(
        &self,
        tracks: &[Track],
        suppressed: &HashSet<String>,
    ) -> rusqlite::Result<usize> {
        if tracks.is_empty() {
            return Ok(0);
        }
        self.db.execute_batch("SAVEPOINT import_favorites;")?;
        let outcome = (|| -> rusqlite::Result<usize> {
            let mut imported = 0usize;
            for track in tracks.iter().rev() {
                if suppressed.contains(&track.vk_key()) {
                    continue;
                }
                let already_favorite: bool = self.db.query_row(
                    "SELECT EXISTS(
                        SELECT 1
                        FROM playlist_tracks p
                        JOIN tracks t ON t.id = p.track
                        WHERE p.playlist=?1 AND t.owner=?2 AND t.vk_id=?3
                    )",
                    params![FAVORITES, track.owner, track.id],
                    |row| row.get(0),
                )?;
                if already_favorite {
                    self.enrich(track)?;
                } else {
                    let id = self.save(track)?;
                    self.add_to(FAVORITES, id)?;
                    imported += 1;
                }
            }
            Ok(imported)
        })();
        match outcome {
            Ok(imported) => {
                self.db.execute_batch("RELEASE import_favorites;")?;
                Ok(imported)
            }
            Err(error) => {
                let _ = self
                    .db
                    .execute_batch("ROLLBACK TO import_favorites; RELEASE import_favorites;");
                Err(error)
            }
        }
    }

    pub fn suppressed_likes(&self) -> rusqlite::Result<HashSet<String>> {
        let mut stmt = self.db.prepare("SELECT track_key FROM suppressed_likes")?;
        stmt.query_map([], |row| row.get(0))?.collect()
    }

    pub fn set_suppressed_like(&self, key: &str, suppressed: bool) -> rusqlite::Result<()> {
        if suppressed {
            self.db.execute(
                "INSERT OR IGNORE INTO suppressed_likes(track_key) VALUES (?1)",
                [key],
            )?;
        } else {
            self.db
                .execute("DELETE FROM suppressed_likes WHERE track_key=?1", [key])?;
        }
        Ok(())
    }

    pub fn disliked_tracks(&self) -> rusqlite::Result<Vec<DislikedTrack>> {
        let mut stmt = self.db.prepare(
            "SELECT track_key, track_json, remote
             FROM disliked_tracks
             ORDER BY updated_at DESC, rowid DESC",
        )?;
        let rows = stmt.query_map([], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?, row.get(2)?))
        })?;
        let mut tracks = Vec::new();
        for row in rows {
            let (track_key, raw, remote) = row?;
            if let Ok(track) = serde_json::from_str::<Track>(&raw) {
                tracks.push(DislikedTrack { track_key, track, remote });
            }
        }
        Ok(tracks)
    }

    pub fn set_disliked(&self, track: &Track, disliked: bool, remote: bool) -> rusqlite::Result<()> {
        self.set_disliked_at(track, disliked, remote, unix_now_secs())
    }

    pub fn remove_disliked_key(&self, key: &str) -> rusqlite::Result<()> {
        self.db
            .execute("DELETE FROM disliked_tracks WHERE track_key=?1", [key])?;
        Ok(())
    }

    #[cfg(test)]
    pub fn clear_disliked_tracks(&self) -> rusqlite::Result<()> {
        self.db.execute("DELETE FROM disliked_tracks", [])?;
        Ok(())
    }

    fn set_disliked_at(&self, track: &Track, disliked: bool, remote: bool, now: i64) -> rusqlite::Result<()> {
        let key = track.vk_key();
        if !disliked {
            return self.remove_disliked_key(&key);
        }
        let artist_key = normalize_artist(&track.artist);
        let canonical_key = canonical_track_key(track);
        let mut stored = track.clone();
        stored.vk_liked = None;
        let json = serde_json::to_string(&stored)
            .map_err(|error| rusqlite::Error::ToSqlConversionFailure(Box::new(error)))?;
        self.db.execute(
            "INSERT INTO disliked_tracks (
                track_key, platform, artist_key, canonical_key, track_json, updated_at, remote
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
             ON CONFLICT(track_key) DO UPDATE SET
               platform=excluded.platform,
               artist_key=excluded.artist_key,
               canonical_key=excluded.canonical_key,
               track_json=excluded.track_json,
               remote=excluded.remote,
               updated_at=excluded.updated_at",
            params![
                key,
                platform_code(track.platform()),
                artist_key,
                canonical_key,
                json,
                now,
                remote
            ],
        )?;
        if !artist_key.is_empty() {
            self.update_artist_weight(&artist_key, -2.5, now)?;
        }
        if !canonical_key.is_empty() {
            self.db.execute(
                "DELETE FROM wave_track_signals WHERE canonical_key=?1 AND signal > 0",
                [&canonical_key],
            )?;
        }
        Ok(())
    }

    pub fn rename_playlist(&self, playlist: i64, name: &str) -> Result<usize, String> {
        if playlist == FAVORITES {
            return Ok(0);
        }
        self.db
            .execute(
                "UPDATE playlists SET name=?2 WHERE id=?1 AND id!=?3",
                params![playlist, name.trim(), FAVORITES],
            )
            .map_err(playlist_name_error)
    }

    pub fn delete_playlist(&self, playlist: i64) -> rusqlite::Result<usize> {
        if playlist == FAVORITES {
            return Ok(0);
        }
        // Version 1 databases may lack the cascading foreign key.
        let tx = self.db.unchecked_transaction()?;
        tx.execute("DELETE FROM playlist_tracks WHERE playlist=?1", [playlist])?;
        let deleted = tx.execute("DELETE FROM playlists WHERE id=?1", [playlist])?;
        tx.commit()?;
        Ok(deleted)
    }

    pub fn record_wave_positive(
        &self,
        artist_key: &str,
        canonical_key: &str,
        track: &Track,
        weight_delta: f32,
    ) -> rusqlite::Result<()> {
        self.record_wave_positive_at(
            artist_key,
            canonical_key,
            track,
            weight_delta,
            unix_now_secs(),
        )
    }

    pub fn record_wave_skip(&self, artist_key: &str, canonical_key: &str) -> rusqlite::Result<()> {
        self.record_wave_skip_at(artist_key, canonical_key, unix_now_secs())
    }

    pub fn wave_taste(&self) -> rusqlite::Result<WaveTaste> {
        self.wave_taste_at(unix_now_secs())
    }

    fn record_wave_positive_at(
        &self,
        artist_key: &str,
        canonical_key: &str,
        track: &Track,
        weight_delta: f32,
        now: i64,
    ) -> rusqlite::Result<()> {
        if !artist_key.trim().is_empty() && weight_delta.is_finite() {
            self.update_artist_weight(artist_key.trim(), weight_delta, now)?;
        }
        if !canonical_key.trim().is_empty() {
            let mut stored = track.clone();
            stored.vk_liked = None;
            let json = serde_json::to_string(&stored)
                .map_err(|error| rusqlite::Error::ToSqlConversionFailure(Box::new(error)))?;
            self.db.execute(
                "INSERT INTO wave_track_signals (canonical_key, track_json, signal, updated_at)
                 VALUES (?1, ?2, 1, ?3)
                 ON CONFLICT(canonical_key) DO UPDATE SET
                   track_json=excluded.track_json,
                   signal=1,
                   updated_at=excluded.updated_at",
                params![canonical_key, json, now],
            )?;
            self.db.execute(
                "DELETE FROM wave_track_signals
                 WHERE signal > 0
                   AND canonical_key NOT IN (
                       SELECT canonical_key FROM wave_track_signals
                       WHERE signal > 0
                       ORDER BY updated_at DESC, rowid DESC
                       LIMIT 60
                   )",
                [],
            )?;
        }
        Ok(())
    }

    fn record_wave_skip_at(
        &self,
        artist_key: &str,
        canonical_key: &str,
        now: i64,
    ) -> rusqlite::Result<()> {
        if !artist_key.trim().is_empty() {
            self.update_artist_weight(artist_key.trim(), -1.0, now)?;
        }
        if !canonical_key.trim().is_empty() {
            self.db.execute(
                "INSERT INTO wave_track_signals (canonical_key, track_json, signal, updated_at)
                 VALUES (?1, NULL, -1, ?2)
                 ON CONFLICT(canonical_key) DO UPDATE SET
                   track_json=NULL,
                   signal=-1,
                   updated_at=excluded.updated_at",
                params![canonical_key, now],
            )?;
        }
        Ok(())
    }

    fn update_artist_weight(&self, artist_key: &str, delta: f32, now: i64) -> rusqlite::Result<()> {
        let existing: Option<(f64, i64)> = self
            .db
            .query_row(
                "SELECT score, updated_at FROM wave_artist_weights WHERE artist_key = ?1",
                [artist_key],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()?;
        let base = existing
            .map(|(score, updated_at)| decay_score(score as f32, updated_at, now))
            .unwrap_or(0.);
        let updated = (base + delta).clamp(-5.0, 5.0);
        self.db.execute(
            "INSERT INTO wave_artist_weights (artist_key, score, updated_at) VALUES (?1, ?2, ?3)
             ON CONFLICT(artist_key) DO UPDATE SET score=excluded.score, updated_at=excluded.updated_at",
            params![artist_key, f64::from(updated), now],
        )?;
        Ok(())
    }

    fn wave_taste_at(&self, now: i64) -> rusqlite::Result<WaveTaste> {
        let mut artist_scores = HashMap::new();
        {
            let mut stmt = self
                .db
                .prepare("SELECT artist_key, score, updated_at FROM wave_artist_weights")?;
            let rows = stmt.query_map([], |row| {
                let key: String = row.get(0)?;
                let score: f64 = row.get(1)?;
                let updated_at: i64 = row.get(2)?;
                Ok((key, decay_score(score as f32, updated_at, now)))
            })?;
            for row in rows {
                let (key, score) = row?;
                if score.abs() > 0.01 {
                    artist_scores.insert(key, score);
                }
            }
        }

        let cooldown_cutoff = now.saturating_sub(86_400);
        let mut cooldown_keys = HashSet::new();
        {
            let mut stmt = self
                .db
                .prepare("SELECT canonical_key FROM wave_track_signals WHERE signal < 0 AND updated_at >= ?1")?;
            let rows = stmt.query_map([cooldown_cutoff], |row| row.get::<_, String>(0))?;
            for key in rows {
                cooldown_keys.insert(key?);
            }
        }

        let mut disliked_keys = HashSet::new();
        let mut disliked_artist_counts: HashMap<String, usize> = HashMap::new();
        {
            let mut stmt = self
                .db
                .prepare("SELECT track_key, artist_key, canonical_key FROM disliked_tracks")?;
            let rows = stmt.query_map([], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                ))
            })?;
            for row in rows {
                let (track_key, artist_key, canonical_key) = row?;
                disliked_keys.insert(track_key);
                if !canonical_key.is_empty() {
                    disliked_keys.insert(canonical_key);
                }
                if !artist_key.is_empty() {
                    *disliked_artist_counts.entry(artist_key).or_insert(0) += 1;
                }
            }
        }

        let mut seeds = Vec::new();
        {
            let mut stmt = self.db.prepare(
                "SELECT track_json FROM wave_track_signals
                 WHERE signal > 0 AND track_json IS NOT NULL
                 ORDER BY updated_at DESC, rowid DESC
                 LIMIT 40",
            )?;
            let rows = stmt.query_map([], |row| row.get::<_, String>(0))?;
            for raw in rows {
                if let Ok(track) = serde_json::from_str::<Track>(&raw?) {
                    let canonical = canonical_track_key(&track);
                    let blocked = track.is_snippet()
                        || disliked_keys.contains(&track.vk_key())
                        || (!canonical.is_empty() && disliked_keys.contains(&canonical));
                    if !blocked {
                        seeds.push(track);
                    }
                }
            }
        }

        Ok(WaveTaste {
            artist_scores,
            cooldown_keys,
            disliked_keys,
            disliked_artist_counts,
            seeds,
        })
    }
}

fn platform_code(platform: Platform) -> &'static str {
    match platform {
        Platform::Vk => "vk",
        Platform::YouTube => "youtube",
        Platform::SoundCloud => "soundcloud",
    }
}

fn unix_now_secs() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |duration| i64::try_from(duration.as_secs()).unwrap_or(i64::MAX))
}

fn decay_score(score: f32, updated_at: i64, now: i64) -> f32 {
    const HALF_LIFE_SECS: f32 = 14.0 * 86_400.0;
    let elapsed = now.saturating_sub(updated_at).max(0) as f32;
    score * 0.5_f32.powf(elapsed / HALF_LIFE_SECS)
}

fn track_from_row(row: &rusqlite::Row<'_>, start: usize) -> rusqlite::Result<Track> {
    Ok(Track {
        owner: row.get(start)?,
        id: row.get(start + 1)?,
        title: row.get(start + 2)?,
        artist: row.get(start + 3)?,
        seconds: row.get(start + 4)?,
        subtitle: row.get(start + 5)?,
        artwork: row.get(start + 6)?,
        artwork_alternates: Vec::new(),
        album: None,
        vk_liked: None,
        release_id: None,
        artists: Vec::new(),
        playlist_item_id: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn playback_is_saved_separately_from_the_library() {
        let library = Library::demo().unwrap();
        let mut track = crate::model::demo_tracks().remove(0);
        track.vk_liked = Some(true);
        track.album = Some(Box::new(crate::model::demo_playlist(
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

        let id = library.create_playlist("Старый список").unwrap();
        library.add_to(id, original.id).unwrap();
        library.remove_from(FAVORITES, original.id).unwrap();
        library.delete_playlist(id).unwrap();
        assert!(library.tracks(None).unwrap().is_empty());
        assert_eq!(library.volume().unwrap(), None);
        library.save_volume(SavedVolume::new(0.4, 0.4)).unwrap();
        assert_eq!(library.volume().unwrap(), Some(SavedVolume::new(0.4, 0.4)));
    }

    #[test]
    fn volume_is_persisted_and_sanitized() {
        let library = Library::demo().unwrap();
        assert_eq!(library.volume().unwrap(), None);

        library.save_volume(SavedVolume::new(0.35, 0.35)).unwrap();
        assert_eq!(
            library.volume().unwrap(),
            Some(SavedVolume {
                volume: 0.35,
                last_audible: 0.35,
            })
        );

        library.save_volume(SavedVolume::new(0., 0.35)).unwrap();
        assert_eq!(
            library.volume().unwrap(),
            Some(SavedVolume {
                volume: 0.,
                last_audible: 0.35,
            })
        );

        assert_eq!(SavedVolume::new(f32::NAN, 0.), SavedVolume::default());
        assert_eq!(
            SavedVolume::new(1.5, 0.2),
            SavedVolume {
                volume: 1.,
                last_audible: 1.,
            }
        );
        assert_eq!(
            SavedVolume::new(-0.2, 0.42),
            SavedVolume {
                volume: 0.,
                last_audible: 0.42,
            }
        );
        assert_eq!(
            SavedVolume::new(0., 0.),
            SavedVolume {
                volume: 0.,
                last_audible: DEFAULT_VOLUME,
            }
        );
    }

    #[test]
    fn custom_playlists_can_be_renamed_and_deleted_without_touching_favorites() {
        let library = Library::demo().unwrap();
        let track = crate::model::demo_tracks().remove(0);
        let track_id = library.save(&track).unwrap();
        let playlist_id = library.create_playlist("Черновик").unwrap();
        library.add_to(playlist_id, track_id).unwrap();

        assert_eq!(library.rename_playlist(FAVORITES, "Другое").unwrap(), 0);
        assert_eq!(library.delete_playlist(FAVORITES).unwrap(), 0);

        assert_eq!(library.rename_playlist(playlist_id, "Вечерний").unwrap(), 1);
        assert!(
            library
                .playlists()
                .unwrap()
                .iter()
                .any(|(id, name)| *id == playlist_id && name == "Вечерний")
        );

        assert_eq!(library.delete_playlist(playlist_id).unwrap(), 1);
        assert!(
            !library
                .playlists()
                .unwrap()
                .iter()
                .any(|(id, _)| *id == playlist_id)
        );
        assert!(library.tracks(None).unwrap().is_empty());
    }

    #[test]
    fn playlist_removal_keeps_shared_tracks_favorites_and_wave_signals() {
        let library = Library::demo().unwrap();
        let tracks = crate::model::demo_tracks();
        let first = library.create_playlist("Первый").unwrap();
        let second = library.create_playlist("Второй").unwrap();
        let shared = library.save(&tracks[0]).unwrap();
        let liked = library.save(&tracks[1]).unwrap();
        library.add_to(first, shared).unwrap();
        library.add_to(second, shared).unwrap();
        library.add_to(first, liked).unwrap();
        library.add_to(FAVORITES, liked).unwrap();
        library
            .record_wave_positive("artist", "song", &tracks[0], 1.5)
            .unwrap();
        library.delete_playlist(first).unwrap();
        assert_eq!(library.tracks(None).unwrap().len(), 2);
        library.remove_from(second, shared).unwrap();
        assert_eq!(library.tracks(None).unwrap().len(), 1);
        assert_eq!(library.favorite_tracks().unwrap()[0].id, tracks[1].id);
        assert_eq!(library.wave_taste().unwrap().seeds.len(), 1);
    }

    #[test]
    fn duplicate_playlist_names_are_rejected_after_trimming() {
        let library = Library::demo().unwrap();
        library.create_playlist(" Один ").unwrap();
        let id = library.create_playlist("Два").unwrap();
        let message = "Плейлист с таким названием уже существует";
        assert_eq!(library.create_playlist("Один").unwrap_err(), message);
        assert_eq!(library.rename_playlist(id, " Один ").unwrap_err(), message);
        assert_eq!(library.rename_playlist(id, "Два").unwrap(), 1);
    }

    #[test]
    fn app_settings_persist_and_sanitize_invalid_values() {
        use crate::model::{
            AccentColor, AppIconChoice, BrowseSource, CloseBehavior, ThemeBase, WaveSource,
        };

        let library = Library::demo().unwrap();
        assert_eq!(library.settings().unwrap(), None);

        let custom = AppSettings {
            audio_device: Some("   ".into()),
            restore_last_track: false,
            seek_step_secs: 99,
            default_source: BrowseSource::YouTube,
            preload_adjacent_tracks: false,
            fk_wave_platforms: vec![Platform::Vk],
            last_wave_source: Some(WaveSource::SoundCloud),
            last_library_source: Some(BrowseSource::Vk),
            last_playlists_source: Some(BrowseSource::Fk),
            last_search_source: Some(BrowseSource::YouTube),
            theme_base: ThemeBase::Oled,
            accent: AccentColor::Emerald,
            icon: AppIconChoice::Monochrome,
            ambient_backdrop: false,
            animations: false,
            sidebar_collapsed: true,
            close_behavior: CloseBehavior::Quit,
        };
        library.save_settings(&custom).unwrap();

        let restored = library.settings().unwrap().unwrap();
        assert_eq!(restored.audio_device, None);
        assert!(!restored.restore_last_track);
        assert_eq!(restored.seek_step_secs, 5);
        assert_eq!(restored.default_source, BrowseSource::YouTube);
        assert!(!restored.preload_adjacent_tracks);
        assert_eq!(restored.fk_wave_platforms, Platform::ALL);
        assert_eq!(restored.last_wave_source, Some(WaveSource::SoundCloud));

        let custom_two = AppSettings {
            fk_wave_platforms: vec![Platform::YouTube, Platform::SoundCloud],
            ..restored
        };
        library.save_settings(&custom_two).unwrap();
        assert_eq!(
            library.settings().unwrap().unwrap().fk_wave_platforms,
            vec![Platform::YouTube, Platform::SoundCloud]
        );
        assert_eq!(restored.last_library_source, Some(BrowseSource::Vk));
        assert_eq!(restored.last_playlists_source, Some(BrowseSource::Fk));
        assert_eq!(restored.last_search_source, Some(BrowseSource::YouTube));
        assert_eq!(restored.theme_base, ThemeBase::Oled);
        assert_eq!(restored.accent, AccentColor::Emerald);
        assert_eq!(restored.icon, AppIconChoice::Monochrome);
        assert!(!restored.ambient_backdrop);
        assert!(!restored.animations);
        assert!(restored.sidebar_collapsed);
        assert_eq!(restored.close_behavior, CloseBehavior::Quit);
    }

    #[test]
    fn wave_signals_clamp_weights_decay_and_enforce_limits() {
        use crate::model::{canonical_track_key, normalize_artist};

        let library = Library::demo().unwrap();
        let base_time = 1_700_000_000i64;
        let mut tracks = crate::model::demo_tracks();
        let first = tracks.remove(0);
        let artist_key = normalize_artist(&first.artist);
        let key = canonical_track_key(&first);

        for idx in 0..8 {
            library
                .record_wave_positive_at(&artist_key, &key, &first, 1.5, base_time + idx)
                .unwrap();
        }
        let taste = library.wave_taste_at(base_time + 8).unwrap();
        assert!((taste.artist_scores[&artist_key] - 5.0).abs() < 0.01);
        assert_eq!(taste.seeds.len(), 1);
        assert!(taste.cooldown_keys.is_empty());

        // 14 days later weight decays to roughly half.
        let decayed = library
            .wave_taste_at(base_time + 8 + 14 * 86_400)
            .unwrap();
        assert!((decayed.artist_scores[&artist_key] - 2.5).abs() < 0.05);

        // Quick skip adds cooldown for 24h and reduces weight.
        let skipped = tracks.remove(0);
        let skip_key = canonical_track_key(&skipped);
        library
            .record_wave_skip_at("other artist", &skip_key, base_time + 100)
            .unwrap();
        let active_cooldown = library.wave_taste_at(base_time + 3600).unwrap();
        assert!(active_cooldown.cooldown_keys.contains(&skip_key));
        assert!(active_cooldown.artist_scores["other artist"] < 0.);

        let expired_cooldown = library.wave_taste_at(base_time + 100 + 90_000).unwrap();
        assert!(!expired_cooldown.cooldown_keys.contains(&skip_key));

        // Seed pool is capped at 60 in DB and 40 returned by wave_taste.
        for idx in 0..70 {
            let mut tr = first.clone();
            tr.id = format!("seed-{idx}");
            tr.title = format!("Track {idx}");
            library
                .record_wave_positive_at(
                    &format!("artist-{idx}"),
                    &canonical_track_key(&tr),
                    &tr,
                    1.0,
                    base_time + 200 + idx as i64,
                )
                .unwrap();
        }
        let capped = library.wave_taste_at(base_time + 500).unwrap();
        assert_eq!(capped.seeds.len(), 40);
        assert_eq!(capped.seeds[0].id, "seed-69");
    }

    #[test]
    fn local_favorites_import_order_suppressions_and_orphan_cleanup() {
        let library = Library::demo().unwrap();
        let mut tracks = crate::model::demo_tracks();
        let mut t_first = tracks.remove(0);
        t_first.owner = crate::model::SOUNDCLOUD_OWNER.into();
        t_first.id = "sc-1".into();
        let mut t_second = tracks.remove(0);
        t_second.owner = crate::model::SOUNDCLOUD_OWNER.into();
        t_second.id = "sc-2".into();
        let mut t_custom = tracks.remove(0);
        t_custom.owner = crate::model::YOUTUBE_OWNER.into();
        t_custom.id = "yt-1".into();

        // Removing from FAVORITES prunes orphans, but retains tracks in other playlists.
        library.set_favorite(&t_first, true).unwrap();
        library.set_favorite(&t_custom, true).unwrap();
        let playlist_id = library.create_playlist("Мой список").unwrap();
        let custom_row = library.save(&t_custom).unwrap();
        library.add_to(playlist_id, custom_row).unwrap();

        library.set_favorite(&t_first, false).unwrap();
        library.set_favorite(&t_custom, false).unwrap();
        assert_eq!(library.favorite_tracks().unwrap().len(), 0);
        assert_eq!(library.tracks(Some(playlist_id)).unwrap().len(), 1);
        assert_eq!(library.tracks(None).unwrap().len(), 1);

        // Suppressed tracks are skipped during import, while remaining tracks import newest-first.
        library
            .set_suppressed_like(&t_first.vk_key(), true)
            .unwrap();
        let suppressed = library.suppressed_likes().unwrap();
        assert!(suppressed.contains(&t_first.vk_key()));

        let imported = library
            .import_favorites(&[t_second.clone(), t_first.clone(), t_custom.clone()], &suppressed)
            .unwrap();
        assert_eq!(imported, 2);
        let favs = library.favorite_tracks().unwrap();
        assert_eq!(favs.len(), 2);
        // Tracks array is [newest, older], so favs keeps that newest-first order.
        assert_eq!(favs[0].id, "sc-2");
        assert_eq!(favs[1].id, "yt-1");

        // Clearing suppression allows re-import.
        library
            .set_suppressed_like(&t_first.vk_key(), false)
            .unwrap();
        let suppressed = library.suppressed_likes().unwrap();
        let reimported = library
            .import_favorites(&[t_first.clone()], &suppressed)
            .unwrap();
        assert_eq!(reimported, 1);
        assert_eq!(library.favorite_tracks().unwrap()[0].id, "sc-1");
    }

    #[test]
    fn disliked_tracks_persist_affect_wave_taste_and_can_be_cleared() {
        let library = Library::demo().unwrap();
        let now = 1_700_000_000i64;
        let mut tracks = crate::model::demo_tracks();
        let mut sc_first = tracks.remove(0);
        sc_first.owner = crate::model::SOUNDCLOUD_OWNER.into();
        sc_first.id = "sc-bad-1".into();
        sc_first.artist = "Noise Maker".into();
        sc_first.title = "Track One".into();

        let mut sc_second = tracks.remove(0);
        sc_second.owner = crate::model::SOUNDCLOUD_OWNER.into();
        sc_second.id = "sc-bad-2".into();
        sc_second.artist = "Noise Maker".into();
        sc_second.title = "Track Two".into();

        let artist_key = normalize_artist(&sc_first.artist);
        library
            .record_wave_positive_at(
                &artist_key,
                &canonical_track_key(&sc_first),
                &sc_first,
                1.0,
                now - 10,
            )
            .unwrap();

        library.set_disliked_at(&sc_first, true, false, now).unwrap();
        library.set_disliked_at(&sc_second, true, false, now + 1).unwrap();

        let list = library.disliked_tracks().unwrap();
        assert_eq!(list.len(), 2);
        assert_eq!(list[0].track.id, "sc-bad-2");
        assert_eq!(list[1].track.id, "sc-bad-1");

        let taste = library.wave_taste_at(now + 2).unwrap();
        assert!(taste.disliked_keys.contains(&sc_first.vk_key()));
        assert!(taste.disliked_keys.contains(&canonical_track_key(&sc_first)));
        assert_eq!(taste.disliked_artist_counts.get(&artist_key), Some(&2));
        assert!(taste.artist_scores[&artist_key] < 0.0);
        assert!(taste.seeds.is_empty());

        library.remove_disliked_key(&sc_first.vk_key()).unwrap();
        let taste_after_one = library.wave_taste_at(now + 3).unwrap();
        assert!(!taste_after_one.disliked_keys.contains(&sc_first.vk_key()));
        assert_eq!(
            taste_after_one.disliked_artist_counts.get(&artist_key),
            Some(&1)
        );

        library.clear_disliked_tracks().unwrap();
        assert!(library.disliked_tracks().unwrap().is_empty());
        let cleared_taste = library.wave_taste_at(now + 4).unwrap();
        assert!(cleared_taste.disliked_keys.is_empty());
        assert!(cleared_taste.disliked_artist_counts.is_empty());
    }
}
