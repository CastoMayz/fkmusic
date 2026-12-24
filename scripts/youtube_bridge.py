"""JSON lines bridge. Only guest stream lookups may share a process."""
import json
import re
import sys
import time
from urllib.parse import urlparse

PAGE_SIZE = 100
STREAM_RETRY_WINDOW = 3
STREAM_RETRY_INTERVAL = 0.5
OWNER = "youtube"
VIDEO_ID = re.compile(r"[A-Za-z0-9_-]{11}")
PLAYLIST_ID = re.compile(r"[A-Za-z0-9_-]{2,100}")


class BridgeError(Exception):
    pass


LOGIN_REQUIRED = "YouTube Music больше не принимает сохранённый вход. Войди через Google ещё раз."


def is_snippet_text(value):
    if not isinstance(value, str) or not value:
        return False
    normalized = value.lower().replace("ё", "е")
    return any(word in ("snippet", "сниппет", "снипет") for word in re.findall(r"[^\W\d_]+", normalized))


def artwork(items):
    return next((item["url"] for item in reversed(items or []) if item.get("url")), None)


def parse_duration(raw):
    if type(raw) is int and raw > 0:
        return raw
    if isinstance(raw, str):
        parts = raw.strip().split(":")
        if 2 <= len(parts) <= 3 and all(part.isascii() and part.isdigit() for part in parts):
            total = 0
            for part in parts:
                total = total * 60 + int(part)
            return total
    return 0


def track(item):
    video_id = item.get("videoId") or ""
    if not VIDEO_ID.fullmatch(video_id) or not item.get("title") or item.get("isAvailable") is False:
        return None
    duration = parse_duration(item.get("duration_seconds") or item.get("length"))
    album = item.get("album")
    release = None
    if isinstance(album, dict):
        album_id = album.get("id") or ""
        if album_id.startswith("MPRE") and PLAYLIST_ID.fullmatch(album_id) and album.get("name"):
            release = {
                "owner": OWNER,
                "id": album_id,
                "title": album["name"],
                "kind": "album",
                "artwork": artwork(item.get("thumbnails") or item.get("thumbnail")),
            }
    raw_artists = [artist for artist in item.get("artists") or [] if isinstance(artist, dict) and artist.get("name")]
    identified = [artist for artist in raw_artists if artist.get("id")]
    artists = identified or raw_artists
    item_id = item.get("setVideoId")
    return {
        "owner": OWNER,
        "id": video_id,
        "title": item["title"],
        "artist": ", ".join(artist["name"] for artist in artists),
        "seconds": duration,
        "artwork": artwork(item.get("thumbnails") or item.get("thumbnail")),
        "album": release,
        "playlist_item_id": item_id if isinstance(item_id, str) and item_id else None,
    }


def playlist(item, personal=False):
    playlist_id = item.get("playlistId") or item.get("browseId") or ""
    if not PLAYLIST_ID.fullmatch(playlist_id) or not item.get("title"):
        return None
    count = str(item.get("count") or "")
    return {
        "owner": OWNER,
        "id": playlist_id,
        "title": item["title"],
        "artwork": artwork(item.get("thumbnails")),
        "count": int(count) if count.isascii() and count.isdigit() else None,
        "access_key": "personal" if personal else None,
        "editable": personal and item.get("owned") is True,
    }


def create_client(auth=None, language="en"):
    from ytmusicapi import YTMusic
    from ytmusicapi.exceptions import YTMusicServerError
    from ytmusicapi.helpers import get_authorization, initialize_headers, sapisid_from_cookie

    if not auth:
        return YTMusic(language=language)

    class BrowserClient(YTMusic):
        def _send_request(self, endpoint, body, additionalParams=""):
            try:
                data = super()._send_request(endpoint, body, additionalParams)
                if browser_login(data) is not False:
                    return data
                # Confirm that a single guest response also applies to the whole account.
                if endpoint == "account/account_menu":
                    raise BridgeError(LOGIN_REQUIRED)
                check = super()._send_request("account/account_menu", {})
                if browser_login(check) is False:
                    raise BridgeError(LOGIN_REQUIRED)
                raise BridgeError("YouTube Music временно не подтвердил доступ к этому разделу. Повтори запрос.")
            except YTMusicServerError as error:
                if str(error).startswith("Server returned HTTP 401:"):
                    if endpoint == "account/account_menu":
                        raise BridgeError(LOGIN_REQUIRED) from None
                    try:
                        check = super()._send_request("account/account_menu", {})
                    except YTMusicServerError as check_error:
                        if str(check_error).startswith("Server returned HTTP 401:"):
                            raise BridgeError(LOGIN_REQUIRED) from None
                        raise
                    if browser_login(check) is False:
                        raise BridgeError(LOGIN_REQUIRED) from None
                    raise BridgeError(
                        "YouTube Music временно не подтвердил доступ к этому разделу. Повтори запрос."
                    ) from None
                raise

    auth = auth.copy()
    user = auth.pop("youtube-page-id", None)
    if "authorization" not in auth:
        try:
            sid = sapisid_from_cookie(auth.get("cookie", ""))
        except KeyError:
            raise BridgeError(LOGIN_REQUIRED) from None
        auth["authorization"] = get_authorization(sid + " https://music.youtube.com")
    client = BrowserClient(dict(initialize_headers()) | auth, user=user, language=language)
    if visitor := auth.get("x-goog-visitor-id"):
        client.context["context"]["client"]["visitorData"] = visitor
    return client


def browser_login(data):
    context = data.get("responseContext", {})
    web = context.get("mainAppWebResponseContext", {})
    if type(web.get("loggedOut")) is bool:
        return not web["loggedOut"]
    for service in context.get("serviceTrackingParams", []):
        if service.get("service") == "GFEEDBACK":
            for param in service.get("params", []):
                if param.get("key") == "logged_in" and param.get("value") in ("0", "1"):
                    return param["value"] == "1"
    return None


def browser_headers(raw):
    from ytmusicapi.helpers import sapisid_from_cookie

    raw = raw.strip()
    try:
        if raw.startswith('fetch("https://music.youtube.com/youtubei/v1/'):
            start = re.search(r'"headers"\s*:\s*', raw)
            if not start:
                raise ValueError
            headers, _ = json.JSONDecoder().raw_decode(raw[start.end():])
        elif raw.startswith("{"):
            headers = json.loads(raw)
        else:
            headers = dict(line.split(":", 1) for line in raw.splitlines() if ":" in line)
        if not isinstance(headers, dict):
            raise ValueError
        allowed = {"cookie", "x-goog-authuser", "x-goog-visitor-id", "user-agent", "accept-language"}
        headers = {
            key.strip().lower(): value.strip()
            for key, value in headers.items()
            if key.strip().lower() in allowed and isinstance(value, str)
            and not any(ch in value for ch in "\r\n\x00")
        }
        sapisid_from_cookie(headers["cookie"])
        if not re.fullmatch(r"[0-9]{1,3}", headers.get("x-goog-authuser", "0")):
            raise ValueError
        return headers
    except (KeyError, ValueError):
        raise BridgeError("Скопируй заголовки запроса из YouTube Music после входа и повтори.") from None


def account(api):
    try:
        profile = api.get_account_info()
    except (KeyError, TypeError):
        profile = {}
    if name := profile.get("accountName"):
        return {"name": name, "artwork": profile.get("accountPhotoUrl")}

    # The account menu may omit the profile even when the library is accessible.
    library = api._send_request("browse", {"browseId": "FEmusic_library_landing"})
    if browser_login(library) is True:
        return {"name": "YouTube Music", "artwork": None}
    raise BridgeError("Не удалось проверить вход в YouTube Music. Повтори проверку.")


def song_like(api, video_id, toggle, liked=None):
    from ytmusicapi.mixins._utils import validate_write_response
    from ytmusicapi.models.content.enums import LikeStatus

    if not VIDEO_ID.fullmatch(video_id):
        raise BridgeError("Некорректный ID трека YouTube Music.")
    if liked is not None:
        new_rating = LikeStatus.LIKE if liked else LikeStatus.INDIFFERENT
        response = api.rate_song(video_id, new_rating)
        if not isinstance(response, dict) or "error" in response:
            raise BridgeError("YouTube Music не подтвердил изменение лайка.")
        validate_write_response(response)
        return bool(liked)
    tracks = api.get_watch_playlist(videoId=video_id, limit=1).get("tracks") or []
    rating = next((item.get("likeStatus") for item in tracks if item.get("videoId") == video_id), None)
    if rating in ("LIKE", "DISLIKE", "INDIFFERENT"):
        liked = rating == "LIKE"
    elif not toggle:
        raise BridgeError("YouTube Music не показал состояние лайка этого трека.")
    else:
        liked = video_id in liked_ids(api)
    if not toggle:
        return liked
    new_rating = LikeStatus.INDIFFERENT if liked else LikeStatus.LIKE
    response = api.rate_song(video_id, new_rating)
    if not isinstance(response, dict) or "error" in response:
        raise BridgeError("YouTube Music не подтвердил изменение лайка.")
    validate_write_response(response)
    return new_rating == LikeStatus.LIKE


def song_dislike(api, video_id, disliked):
    from ytmusicapi.mixins._utils import validate_write_response
    from ytmusicapi.models.content.enums import LikeStatus

    if not VIDEO_ID.fullmatch(video_id):
        raise BridgeError("Некорректный ID трека YouTube Music.")
    new_rating = LikeStatus.DISLIKE if disliked else LikeStatus.INDIFFERENT
    response = api.rate_song(video_id, new_rating)
    if not isinstance(response, dict) or "error" in response:
        raise BridgeError("YouTube Music не подтвердил изменение дизлайка.")
    validate_write_response(response)
    return bool(disliked)


def liked_ids(api):
    tracks = api.get_liked_songs(limit=None).get("tracks")
    if not isinstance(tracks, list):
        raise BridgeError("YouTube Music не подтвердил список понравившихся треков.")
    return [video for track in tracks if VIDEO_ID.fullmatch(video := track.get("videoId") or "")]


def track_page(items, offset, total=None):
    batch = items[offset:offset + PAGE_SIZE]
    return {
        "tracks": [row for item in batch if (row := track(item))],
        "next_offset": offset + PAGE_SIZE if len(items) > offset + PAGE_SIZE else None,
        "total": total,
    }


def lyrics(api, video_id):
    if not VIDEO_ID.fullmatch(video_id):
        raise BridgeError("Некорректный ID трека YouTube Music.")
    reference = api.get_watch_playlist(videoId=video_id, limit=1).get("lyrics")
    if not reference:
        return {}
    from ytmusicapi.exceptions import YTMusicError
    from requests import RequestException

    try:
        data = api.get_lyrics(reference, timestamps=True)
    except (YTMusicError, RequestException, KeyError, TypeError, ValueError):
        data = None
    if not data or not data.get("lyrics"):
        data = api.get_lyrics(reference)
    if not data or not data.get("lyrics"):
        return {}
    raw = data["lyrics"]
    lines = (
        [{"text": line.text, "start_ms": line.start_time,
          "end_ms": line.end_time if line.end_time > line.start_time else None}
         for line in raw if line.start_time >= 0]
        if data.get("hasTimestamps") else [{"text": line} for line in raw.splitlines()]
    )
    credit = data.get("source") or ""
    credit = credit.removeprefix("Source: ").strip()
    return {"source": "YouTube Music" + (f" · {credit}" if credit else ""), "lines": lines}


def direct_stream(video_id, visitor):
    if not VIDEO_ID.fullmatch(video_id):
        raise BridgeError("Некорректный ID трека YouTube Music.")

    from requests import Session, RequestException
    from yt_dlp.extractor.youtube._base import INNERTUBE_CLIENTS

    # Use the guest client profile maintained by the pinned yt-dlp release.
    # This request goes straight to the player API, without running the extractor.
    config = INNERTUBE_CLIENTS["visionos"]
    profile = config["INNERTUBE_CONTEXT"]["client"]
    new_visitor = None
    with Session() as session:
        try:
            if not visitor:
                from functools import partial
                from ytmusicapi import YTMusic

                session.request = partial(session.request, timeout=(1.5, 2))
                visitor = YTMusic(requests_session=session).base_headers.get("X-Goog-Visitor-Id")
                new_visitor = visitor
            if not visitor:
                return {"urls": []}
            headers = {
                "Origin": "https://www.youtube.com",
                "User-Agent": profile["userAgent"],
                "X-YouTube-Client-Name": str(config["INNERTUBE_CONTEXT_CLIENT_NAME"]),
                "X-YouTube-Client-Version": profile["clientVersion"],
                "X-Goog-Visitor-Id": visitor,
            }
            response = session.post(
                "https://www.youtube.com/youtubei/v1/player?prettyPrint=false",
                json={
                    "videoId": video_id,
                    "context": {"client": {**profile, "hl": "en", "gl": "US", "visitorData": visitor}},
                },
                headers=headers,
                timeout=(1.5, 2),
            )
            response.raise_for_status()
            player = response.json()
        except (RequestException, ValueError):
            return {"visitor": new_visitor, "urls": []}

    status = player.get("playabilityStatus", {})
    if status.get("status") != "OK":
        needs_login = status.get("status") == "LOGIN_REQUIRED" and "not a bot" in status.get("reason", "").lower()
        return {"visitor": new_visitor, "urls": [], "needs_login": needs_login}
    formats = player.get("streamingData", {}).get("adaptiveFormats", [])
    for itag in (251, 140):
        matches = [
            item for item in formats
            if item.get("itag") == itag
            and item.get("mimeType", "").startswith("audio/")
            and item.get("url")
        ]
        if matches:
            item = next((item for item in matches if item.get("audioTrack", {}).get("audioIsDefault")), matches[0])
            return {"visitor": new_visitor, "urls": [item["url"]]}
    return {"visitor": new_visitor, "urls": []}


def stream_forbidden(downloader, stream_format):
    from yt_dlp.networking import Request
    from yt_dlp.networking.exceptions import HTTPError, RequestError

    headers = dict(stream_format.get("http_headers") or {})
    headers["Range"] = "bytes=0-2047"
    request = Request(stream_format["url"], headers=headers, extensions={"timeout": 2})
    try:
        downloader.urlopen(request).close()
    except HTTPError as error:
        error.response.close()
        return error.status == 403
    except RequestError:
        pass
    return False


def add_youtube_session(jar, cookie_header):
    from http.cookiejar import Cookie

    # Scope the in-memory session to HTTPS on YouTube, never to media CDNs.
    for entry in cookie_header.split(";"):
        name, sep, value = entry.strip().partition("=")
        if not sep or not re.fullmatch(r"[A-Za-z0-9_-]+", name) or any(c in value for c in "\r\n\x00"):
            continue
        jar.set_cookie(Cookie(
            version=0, name=name, value=value, port=None, port_specified=False,
            domain=".youtube.com", domain_specified=True, domain_initial_dot=True,
            path="/", path_specified=True, secure=True, expires=None, discard=True,
            comment=None, comment_url=None, rest={},
        ))


def stream(video_id, cookie_header=None):
    if not VIDEO_ID.fullmatch(video_id):
        raise BridgeError("Некорректный ID трека YouTube Music.")

    from yt_dlp import YoutubeDL
    from yt_dlp.utils import DownloadError
    from yt_dlp.globals import plugin_dirs

    plugin_dirs.value = []
    with YoutubeDL({
        "quiet": True,
        "cachedir": False if cookie_header else None,
        "no_warnings": True,
        "noplaylist": True,
        "skip_download": True,
        "socket_timeout": 5,
        "extractor_retries": 1,
        "js_runtimes": {"deno": {}, "node": {}},
        "format": "bestaudio[protocol=https]",
        # Only direct audio streams can enter the playback queue.
        "extractor_args": {"youtube": {"skip": ["hls", "dash", "translated_subs"]}},
    }) as downloader:
        if cookie_header:
            add_youtube_session(downloader.cookiejar, cookie_header)
        try:
            info = downloader.extract_info(f"https://www.youtube.com/watch?v={video_id}", download=False)
        except DownloadError as error:
            if "not a bot" in str(error).lower():
                if cookie_header:
                    raise BridgeError("YouTube не подтвердил доступ к воспроизведению.") from None
                raise BridgeError("YOUTUBE_GUEST_LOGIN_REQUIRED") from None
            raise
        resolved_at = time.monotonic()
        formats = [
            item for item in reversed(info["formats"])
            if item.get("protocol") == "https"
            and item.get("vcodec") == "none"
            and item.get("acodec") not in (None, "none")
            and (urlparse(item.get("url", "")).hostname or "").endswith(".googlevideo.com")
        ]
        if not formats:
            return []
        best = formats[0]
        # YouTube can initially reject a fresh URL and accept the same URL
        # several seconds later. Let FFmpeg retry it before falling back.
        retry_until = resolved_at + STREAM_RETRY_WINDOW
        while stream_forbidden(downloader, best):
            remaining = retry_until - time.monotonic()
            if remaining <= 0:
                break
            time.sleep(min(STREAM_RETRY_INTERVAL, remaining))
        aac = [item for item in formats if item.get("acodec", "").startswith("mp4a.")]
        alternate = next((item for item in formats if item["acodec"] != best["acodec"]), best)
        # Keep a low-rate AAC fallback even when the first few URLs are all Opus.
        backup = aac[-1] if aac else formats[-1]
        return list(dict.fromkeys(item["url"] for item in [best, alternate, backup, *formats]))[:3]


def write_succeeded(changed):
    return changed == "STATUS_SUCCEEDED" or (
        isinstance(changed, dict) and changed.get("status") == "STATUS_SUCCEEDED"
    )


def wave_settings(api):
    raw = api.get_mood_categories() or {}
    categories = []
    for section_title, items in raw.items():
        if not isinstance(section_title, str) or not isinstance(items, list):
            continue
        title = section_title.strip()
        if not title:
            continue
        options = []
        seen = set()
        for item in items:
            if not isinstance(item, dict):
                continue
            params = (item.get("params") or "").strip()
            opt_title = (item.get("title") or "").strip()
            if params and opt_title and params not in seen:
                seen.add(params)
                options.append({"id": params, "title": opt_title, "selected": False})
        if options:
            categories.append({
                "id": title,
                "title": title,
                "multi": False,
                "options": options,
            })
    return {"mix_id": None, "categories": categories}


def wave(api, mood_params=None, seed=None, exclude=None, authenticated=False):
    import random

    excluded = {vid for vid in (exclude or []) if isinstance(vid, str) and VIDEO_ID.fullmatch(vid)}

    def collect(raw_items):
        rows = []
        seen = set()
        for item in raw_items or []:
            if not isinstance(item, dict):
                continue
            row = track(item)
            if (
                row
                and row["id"] not in seen
                and not is_snippet_text(row.get("title"))
                and not is_snippet_text(row.get("subtitle"))
            ):
                seen.add(row["id"])
                rows.append(row)
        return rows

    if isinstance(seed, str) and VIDEO_ID.fullmatch(seed):
        data = api.get_watch_playlist(videoId=seed, radio=True, limit=30)
        tracks = collect(data.get("tracks"))
        if tracks:
            return tracks

    if isinstance(mood_params, str) and mood_params.strip():
        playlists = api.get_mood_playlists(mood_params.strip()) or []
        playlist_ids = [
            item.get("playlistId")
            for item in playlists
            if isinstance(item, dict)
            and isinstance(item.get("playlistId"), str)
            and PLAYLIST_ID.fullmatch(item["playlistId"])
        ]
        random.shuffle(playlist_ids)
        for pl_id in playlist_ids[:4]:
            try:
                data = api.get_watch_playlist(playlistId=pl_id, radio=True, limit=30)
                tracks = collect(data.get("tracks"))
            except Exception:
                tracks = []
            if not tracks:
                try:
                    data = api.get_playlist(pl_id, limit=30)
                    tracks = collect(data.get("tracks"))
                except Exception:
                    tracks = []
            unseen = [row for row in tracks if row["id"] not in excluded]
            if unseen:
                return unseen
            if tracks:
                return tracks
        raise BridgeError("YouTube Music не вернул треки для выбранного настроения.")

    if authenticated:
        try:
            liked = (api.get_liked_songs(limit=40) or {}).get("tracks") or []
            video_ids = [
                item.get("videoId")
                for item in liked
                if isinstance(item, dict)
                and isinstance(item.get("videoId"), str)
                and VIDEO_ID.fullmatch(item["videoId"])
            ]
            candidates = [vid for vid in video_ids if vid not in excluded] or video_ids
            if candidates:
                chosen = random.choice(candidates[:20])
                data = api.get_watch_playlist(videoId=chosen, radio=True, limit=30)
                tracks = collect(data.get("tracks"))
                if tracks:
                    return tracks
        except BridgeError:
            raise
        except Exception:
            pass

    home = api.get_home(limit=2) or []
    seed_videos = []
    seed_playlists = []
    for section in home:
        if not isinstance(section, dict):
            continue
        for item in section.get("contents") or []:
            if not isinstance(item, dict):
                continue
            vid = item.get("videoId")
            if isinstance(vid, str) and VIDEO_ID.fullmatch(vid):
                seed_videos.append(vid)
            pid = item.get("playlistId")
            if isinstance(pid, str) and PLAYLIST_ID.fullmatch(pid):
                seed_playlists.append(pid)
    random.shuffle(seed_videos)
    random.shuffle(seed_playlists)
    for vid in seed_videos[:3]:
        try:
            data = api.get_watch_playlist(videoId=vid, radio=True, limit=30)
            tracks = collect(data.get("tracks"))
            if tracks:
                return tracks
        except Exception:
            continue
    for pid in seed_playlists[:3]:
        try:
            data = api.get_watch_playlist(playlistId=pid, radio=True, limit=30)
            tracks = collect(data.get("tracks"))
            if tracks:
                return tracks
        except Exception:
            continue
    raise BridgeError("YouTube Music не вернул треки для волны.")


def dispatch(request):
    action = request["action"]
    if action == "connect":
        headers = browser_headers(request["raw"])
        return {"headers": headers, "profile": account(create_client(headers))}
    if action == "resolve":
        return stream(request["id"])
    if action == "resolve_account":
        return stream(request["id"], request["cookie"])
    if action == "resolve_direct":
        return direct_stream(request["id"], request.get("visitor"))
    headers = request.get("headers")
    if action == "wave_settings":
        return wave_settings(create_client(headers, language="ru"))
    if action == "wave":
        return wave(
            create_client(headers, language="ru"),
            mood_params=request.get("mood_params"),
            seed=request.get("seed"),
            exclude=request.get("exclude"),
            authenticated=bool(headers),
        )
    api = create_client(headers)
    if action == "lyrics":
        return lyrics(api, request["id"])
    if action == "profile":
        return account(api)
    if action == "search":
        query = request["query"]
        kind = request["kind"]
        if kind == "tracks":
            items = api.search(query, filter="songs", limit=35)
            rows = {row["id"]: row for item in items if (row := track(item))}
            return list(rows.values())[:35]
        items = api.search(query, filter="playlists", limit=20)
        rows = {row["id"]: row for item in items if (row := playlist(item))}
        return list(rows.values())[:20]
    if action == "library":
        offset = request["offset"]
        items = api.get_library_songs(limit=offset + PAGE_SIZE + 1)
        return track_page(items, offset)
    if action == "song_like":
        return song_like(api, request["id"], request.get("toggle", False), request.get("liked"))
    if action == "song_dislike":
        return song_dislike(api, request["id"], bool(request.get("disliked", True)))
    if action == "liked_ids":
        return liked_ids(api)
    if action == "create_playlist":
        title = request["title"].strip()
        if not 0 < len(title) <= 150:
            raise BridgeError("Название плейлиста должно содержать от 1 до 150 символов.")
        created = api.create_playlist(title, "", privacy_status="PRIVATE")
        if not isinstance(created, str) or not PLAYLIST_ID.fullmatch(created):
            raise BridgeError("YouTube Music не подтвердил создание плейлиста. Обнови список.")
        return True
    if action == "add_to_playlist":
        playlist_id, video_id = request["playlist"], request["id"]
        if (not PLAYLIST_ID.fullmatch(playlist_id) or playlist_id in ("LM", "VLLM")
                or not VIDEO_ID.fullmatch(video_id)):
            raise BridgeError("Выбери обычный плейлист YouTube Music и трек YouTube Music.")
        changed = api.add_playlist_items(playlist_id, [video_id], duplicates=True)
        if not write_succeeded(changed):
            raise BridgeError("YouTube Music не подтвердил добавление. Проверь права на плейлист.")
        return True
    if action == "remove_from_playlist":
        playlist_id, video_id = request["playlist"], request["id"]
        if (not PLAYLIST_ID.fullmatch(playlist_id) or playlist_id in ("LM", "VLLM")
                or not VIDEO_ID.fullmatch(video_id)):
            raise BridgeError("Выбери обычный плейлист YouTube Music и трек YouTube Music.")
        set_video_id = request.get("item_id")
        if not isinstance(set_video_id, str) or not set_video_id:
            data = api.get_playlist(playlist_id, limit=None)
            set_video_id = next(
                (item.get("setVideoId") for item in data.get("tracks") or []
                 if item.get("videoId") == video_id and isinstance(item.get("setVideoId"), str)
                 and item.get("setVideoId")),
                None,
            )
        if not set_video_id:
            raise BridgeError("Не удалось найти трек в плейлисте YouTube Music.")
        changed = api.remove_playlist_items(
            playlist_id, [{"videoId": video_id, "setVideoId": set_video_id}]
        )
        if not write_succeeded(changed):
            raise BridgeError("YouTube Music не подтвердил удаление трека из плейлиста.")
        return True
    if action == "rename_playlist":
        playlist_id = request["playlist"]
        title = request["title"].strip()
        if not PLAYLIST_ID.fullmatch(playlist_id) or playlist_id in ("LM", "VLLM"):
            raise BridgeError("Выбери обычный плейлист YouTube Music.")
        if not 0 < len(title) <= 150:
            raise BridgeError("Название плейлиста должно содержать от 1 до 150 символов.")
        changed = api.edit_playlist(playlist_id, title=title)
        if not write_succeeded(changed):
            raise BridgeError("YouTube Music не подтвердил переименование плейлиста.")
        return True
    if action == "delete_playlist":
        playlist_id = request["playlist"]
        if not PLAYLIST_ID.fullmatch(playlist_id) or playlist_id in ("LM", "VLLM"):
            raise BridgeError("Выбери обычный плейлист YouTube Music.")
        changed = api.delete_playlist(playlist_id)
        if not write_succeeded(changed):
            raise BridgeError("YouTube Music не подтвердил удаление плейлиста.")
        return True
    if action == "playlists":
        items = api.get_library_playlists(limit=None)
        if not any(item.get("playlistId") in ("LM", "VLLM") for item in items):
            items.insert(0, {"playlistId": "LM", "title": "Понравившиеся треки"})
        rows = [row for item in items if (row := playlist(item, personal=True))]
        return {"items": rows, "total": len(rows)}
    if action == "playlist":
        playlist_id = request["id"]
        if not PLAYLIST_ID.fullmatch(playlist_id):
            raise BridgeError("Некорректный ID плейлиста YouTube Music.")
        offset = request["offset"]
        limit = offset + PAGE_SIZE + 1
        if request.get("album"):
            data = api.get_album(playlist_id)
        elif playlist_id in ("LM", "VLLM"):
            data = api.get_liked_songs(limit=limit)
        else:
            data = api.get_playlist(playlist_id, limit=limit)
        count = data.get("trackCount")
        return track_page(data.get("tracks") or [], offset, count if type(count) is int else None)
    raise BridgeError("Неизвестный запрос к YouTube Music.")


def respond(line, streams_only=False):
    action = None
    try:
        request = json.loads(line)
        action = request["action"]
        if streams_only and action not in ("resolve", "resolve_direct"):
            raise BridgeError("Этот запрос недоступен при получении аудиопотока.")
        result = {"data": dispatch(request)}
    except ImportError:
        result = {"error": "Установи зависимости YouTube Music по README."}
    except BridgeError as error:
        result = {"error": str(error)}
    except Exception:
        # Third-party errors sometimes include headers and signed stream URLs.
        if action in ("resolve", "resolve_account"):
            message = "YouTube не отдал аудиопоток. Проверь доступ к YouTube и версию yt-dlp."
        elif action == "profile":
            message = "Не удалось проверить вход в YouTube Music. Повтори проверку или войди через Google."
        else:
            message = "YouTube Music не ответил на запрос. Проверь сеть или переподключи аккаунт."
        result = {"error": message}
    print(json.dumps(result, ensure_ascii=False), flush=True)


def main():
    if sys.argv[1:] == ["--streams"]:
        for line in sys.stdin:
            respond(line, streams_only=True)
    else:
        respond(sys.stdin.readline())


if __name__ == "__main__":
    main()
