"""One JSON request on stdin, one response on stdout for SoundCloud API v2."""
import json
import re
import sys
from urllib.error import HTTPError as UrlHTTPError
from urllib.error import URLError
from urllib.parse import parse_qs, urlencode, urlparse
from urllib.request import Request as UrlRequest
from urllib.request import urlopen

API_BASE = "https://api-v2.soundcloud.com"
WEB_BASE = "https://soundcloud.com"
OWNER = "soundcloud"
PAGE_SIZE = 50
NUMERIC_ID = re.compile(r"[0-9]{1,20}")
CLIENT_ID_PATTERN = re.compile(r'client_id\s*[:=]\s*["\']([A-Za-z0-9]{20,40})["\']')
ASSET_SCRIPT_PATTERN = re.compile(r'https://a-v2\.sndcdn\.com/assets/[^"\']+\.js')
SECRET_TOKEN_PATTERN = re.compile(r"s-[A-Za-z0-9_-]{4,64}")
OAUTH_TOKEN_PATTERN = re.compile(r"[A-Za-z0-9._~+/=-]{12,4096}")
STREAM_HOST_SUFFIXES = (".sndcdn.com", ".soundcloud.cloud")
ALLOWED_PROTOCOLS = {"hls", "progressive"}

USER_AGENT = (
    "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 "
    "(KHTML, like Gecko) Chrome/136.0.0.0 Safari/537.36"
)

LOGIN_REQUIRED = "SoundCloud больше не принимает сохранённый вход. Войди ещё раз."
CAPTCHA_BLOCKED = (
    "SoundCloud заблокировал это действие проверкой от ботов (CAPTCHA). "
    "Вход в аккаунт сохранён."
)


def is_snippet_text(value):
    if not isinstance(value, str) or not value:
        return False
    normalized = value.lower().replace("ё", "е")
    return any(word in ("snippet", "сниппет", "снипет") for word in re.findall(r"[^\W\d_]+", normalized))


def is_snippet_item(item):
    if not isinstance(item, dict):
        return False
    return is_snippet_text(item.get("title")) or is_snippet_text(item.get("tag_list"))


class BridgeError(Exception):
    pass


def network_error(error):
    reason = getattr(error, "reason", error)
    if isinstance(reason, TimeoutError) or getattr(error, "code", None) == 28:
        return BridgeError("SoundCloud не ответил вовремя. Повтори попытку позже.")
    return BridgeError("Не удалось подключиться к SoundCloud. Проверь соединение и повтори попытку.")


class HttpResponse:
    def __init__(self, status_code, body):
        self.status_code = status_code
        self._body = body

    @property
    def text(self):
        return self._body.decode("utf-8", "replace")

    def json(self):
        return json.loads(self._body.decode("utf-8"))


class HttpClient:
    def __init__(self):
        self._session = None
        try:
            from curl_cffi import requests as cffi_requests

            self._session = cffi_requests.Session(impersonate="chrome136")
        except ImportError:
            self._session = None

    def request(self, method, url, params=None, headers=None, json_body=None, timeout=15):
        req_headers = {
            "Accept": "application/json, text/plain, */*",
            "Accept-Language": "en-US,en;q=0.9",
        }
        if headers:
            req_headers.update(headers)
        if self._session is not None:
            try:
                response = self._session.request(
                    method,
                    url,
                    params=params,
                    headers=req_headers,
                    json=json_body,
                    timeout=timeout,
                )
                return HttpResponse(response.status_code, response.content)
            except Exception as error:
                raise network_error(error) from None

        full_url = url
        if params:
            sep = "&" if "?" in url else "?"
            full_url = f"{url}{sep}{urlencode(params)}"
        data = None
        if json_body is not None:
            data = json.dumps(json_body).encode("utf-8")
            req_headers.setdefault("Content-Type", "application/json")
        req_headers.setdefault("User-Agent", USER_AGENT)
        req = UrlRequest(full_url, data=data, headers=req_headers, method=method)
        try:
            with urlopen(req, timeout=timeout) as resp:
                return HttpResponse(resp.status, resp.read())
        except UrlHTTPError as error:
            body = error.read() if error.fp else b""
            return HttpResponse(error.code, body)
        except (URLError, TimeoutError, OSError) as error:
            raise network_error(error) from None


def hi_res_artwork(raw):
    if not isinstance(raw, str) or not raw.startswith("https://"):
        return None, []
    parsed = urlparse(raw)
    host = (parsed.hostname or "").lower()
    if host != "sndcdn.com" and not host.endswith(".sndcdn.com"):
        return None, []
    if "-large." in raw:
        large = raw.replace("-large.", "-t500x500.", 1)
        return large, [raw]
    return raw, []


def track_artwork(item):
    raw = item.get("artwork_url")
    if not raw and isinstance(item.get("user"), dict):
        raw = item["user"].get("avatar_url")
    return hi_res_artwork(raw)


def valid_transcodings(item):
    media = item.get("media")
    if not isinstance(media, dict):
        return []
    transcodings = media.get("transcodings")
    if not isinstance(transcodings, list):
        return []
    result = []
    for tc in transcodings:
        if not isinstance(tc, dict):
            continue
        if tc.get("snipped") is True:
            continue
        fmt = tc.get("format") or {}
        protocol = fmt.get("protocol") or ""
        mime = (fmt.get("mime_type") or "").lower()
        if protocol not in ALLOWED_PROTOCOLS or "mpegurl" in mime:
            continue
        url = tc.get("url") or ""
        if not isinstance(url, str) or not url.startswith("https://api-v2.soundcloud.com/"):
            continue
        result.append(tc)
    return result


def is_playable_track(item):
    if not isinstance(item, dict):
        return False
    policy = (item.get("policy") or "").upper()
    if policy in ("BLOCK", "SNIP"):
        return False
    if item.get("streamable") is False:
        return False
    return bool(valid_transcodings(item))


def track_row(item):
    if not isinstance(item, dict):
        return None
    track_id = str(item.get("id") or "")
    title = (item.get("title") or "").strip()
    if not NUMERIC_ID.fullmatch(track_id) or not title:
        return None
    if not is_playable_track(item):
        return None
    duration_ms = item.get("full_duration") or item.get("duration") or 0
    if not isinstance(duration_ms, (int, float)) or duration_ms <= 0:
        return None
    user = item.get("user") if isinstance(item.get("user"), dict) else {}
    artist_name = (user.get("username") or user.get("full_name") or "").strip()
    if not artist_name:
        artist_name = "SoundCloud"
    user_id = str(user.get("id") or "")
    user_art, _ = hi_res_artwork(user.get("avatar_url"))
    artists = []
    if NUMERIC_ID.fullmatch(user_id):
        artists.append({
            "id": user_id,
            "name": artist_name,
            "artwork": user_art,
            "platform": "SoundCloud",
        })
    art, alternates = track_artwork(item)
    return {
        "owner": OWNER,
        "id": track_id,
        "title": title,
        "artist": artist_name,
        "seconds": max(1, int(round(duration_ms / 1000))),
        "subtitle": None,
        "artwork": art,
        "artwork_alternates": alternates,
        "album": None,
        "vk_liked": None,
        "release_id": None,
        "artists": artists,
        "playlist_item_id": None,
    }


def artist_row(item):
    if not isinstance(item, dict):
        return None
    user_id = str(item.get("id") or "")
    name = (item.get("username") or item.get("full_name") or "").strip()
    if not NUMERIC_ID.fullmatch(user_id) or not name:
        return None
    art, _ = hi_res_artwork(item.get("avatar_url"))
    return {
        "id": user_id,
        "name": name,
        "artwork": art,
        "platform": "SoundCloud",
    }


def extract_year(item):
    for key in ("release_date", "display_date", "created_at"):
        value = item.get(key)
        if isinstance(value, str) and len(value) >= 4 and value[:4].isdigit():
            year = int(value[:4])
            if 1900 <= year <= 2100:
                return year
    return None


def playlist_row(item, owned_user_id=None):
    if not isinstance(item, dict):
        return None
    playlist_id = str(item.get("id") or "")
    title = (item.get("title") or "").strip()
    if not NUMERIC_ID.fullmatch(playlist_id) or not title:
        return None
    user = item.get("user") if isinstance(item.get("user"), dict) else {}
    author = (user.get("username") or user.get("full_name") or "").strip() or None
    owner_id = str(item.get("user_id") or user.get("id") or "")
    art_raw = item.get("artwork_url")
    if not art_raw:
        for tr in item.get("tracks") or []:
            if isinstance(tr, dict) and tr.get("artwork_url"):
                art_raw = tr["artwork_url"]
                break
    if not art_raw:
        art_raw = user.get("avatar_url")
    art, _ = hi_res_artwork(art_raw)
    set_type = (item.get("set_type") or "").lower()
    is_album = bool(item.get("is_album")) or set_type in ("album", "ep", "single")
    count = item.get("track_count")
    if not isinstance(count, int) or count < 0:
        tracks = item.get("tracks")
        count = len(tracks) if isinstance(tracks, list) else None
    secret = item.get("secret_token")
    if not isinstance(secret, str) or not SECRET_TOKEN_PATTERN.fullmatch(secret):
        secret = None
    description = item.get("description")
    if isinstance(description, str):
        description = description.strip() or None
    else:
        description = None
    editable = None
    if owned_user_id is not None and owner_id:
        editable = (owner_id == str(owned_user_id)) and not is_album
    return {
        "owner": OWNER,
        "id": playlist_id,
        "title": title,
        "access_key": secret,
        "description": description,
        "artwork": art,
        "subtitle": author,
        "count": count,
        "year": extract_year(item) if is_album else None,
        "kind": "album" if is_album else None,
        "editable": editable,
    }


def transcoding_rank(tc):
    fmt = tc.get("format") or {}
    protocol = fmt.get("protocol") or ""
    mime = (fmt.get("mime_type") or "").lower()
    quality = (tc.get("quality") or "").lower()
    if protocol == "hls" and "mp4" in mime and quality == "sq":
        return 0
    if protocol == "progressive" and "mpeg" in mime:
        return 1
    if protocol == "hls" and "opus" in mime:
        return 2
    if protocol == "hls" and "audio/mpeg" in mime and "mpegurl" not in mime:
        return 3
    if protocol == "hls" and "mp4" in mime:
        return 4
    if protocol == "progressive":
        return 5
    return 6


def is_allowed_stream_url(raw):
    if not isinstance(raw, str):
        return False
    parsed = urlparse(raw)
    host = (parsed.hostname or "").lower()
    return (
        parsed.scheme == "https"
        and parsed.port is None
        and parsed.username is None
        and parsed.password is None
        and not parsed.fragment
        and any(host.endswith(suffix) for suffix in STREAM_HOST_SUFFIXES)
    )


def parse_oauth_token(raw):
    if not isinstance(raw, str):
        raise BridgeError("Скопируй значение oauth_token по инструкции в настройках SoundCloud.")
    text = raw.strip()
    if not text or len(text) > 256 * 1024:
        raise BridgeError("Скопируй значение oauth_token по инструкции в настройках SoundCloud.")
    if text.startswith("{"):
        try:
            obj = json.loads(text)
            if isinstance(obj, dict):
                for key in ("oauth_token", "token", "authorization", "Authorization", "cookie", "Cookie"):
                    if isinstance(obj.get(key), str) and obj[key].strip():
                        return parse_oauth_token(obj[key])
        except ValueError:
            pass
    for pattern in (
        r"(?:^|[;\s\"'])oauth_token=([^;\s\"'\r\n]+)",
        r"(?:^|\n)\s*authorization\s*:\s*(?:OAuth|Bearer)\s+([^\s\r\n]+)",
        r"\b(?:OAuth|Bearer)\s+([A-Za-z0-9._~+/=-]{12,4096})",
    ):
        match = re.search(pattern, text, re.IGNORECASE)
        if match:
            candidate = match.group(1).strip().strip('"').strip("'")
            if OAUTH_TOKEN_PATTERN.fullmatch(candidate):
                return candidate
    if OAUTH_TOKEN_PATTERN.fullmatch(text):
        return text
    raise BridgeError(
        "Не удалось распознать токен SoundCloud. Скопируй значение oauth_token целиком."
    )


def is_captcha_response(resp):
    if resp.status_code != 403:
        return False
    text = resp.text.lower()
    return "captcha-delivery.com" in text or "datadome" in text


class SoundCloudApi:
    def __init__(self, http=None, client_id=None, token=None):
        self.http = http or HttpClient()
        self.client_id = client_id if isinstance(client_id, str) and client_id else None
        self.token = token if isinstance(token, str) and token else None

    def discover_client_id(self):
        resp = self.http.request("GET", f"{WEB_BASE}/", timeout=15)
        if resp.status_code != 200:
            raise BridgeError("Не удалось открыть SoundCloud для получения ключа доступа.")
        scripts = ASSET_SCRIPT_PATTERN.findall(resp.text)
        for script_url in reversed(scripts):
            js_resp = self.http.request("GET", script_url, timeout=18)
            if js_resp.status_code != 200:
                continue
            match = CLIENT_ID_PATTERN.search(js_resp.text)
            if match:
                self.client_id = match.group(1)
                return self.client_id
        raise BridgeError("Не удалось подключиться к каталогу SoundCloud. Повтори попытку позже.")

    def ensure_client_id(self):
        if not self.client_id:
            self.discover_client_id()
        return self.client_id

    def _api_headers(self, send_auth):
        headers = {
            "Origin": WEB_BASE,
            "Referer": f"{WEB_BASE}/",
        }
        if send_auth:
            if not self.token:
                raise BridgeError(LOGIN_REQUIRED)
            headers["Authorization"] = f"OAuth {self.token}"
        return headers

    def _session_alive(self, cid):
        if not self.token:
            return False
        resp = self.http.request(
            "GET",
            f"{API_BASE}/me",
            params={"client_id": cid},
            headers=self._api_headers(True),
            timeout=15,
        )
        return resp.status_code != 401

    def api(self, method, path, params=None, json_body=None, authenticated=False, allow_empty=False):
        cid = self.ensure_client_id()
        clean_path = path.lstrip("/")
        url = path if path.startswith("https://") else f"{API_BASE}/{clean_path}"
        cid_refreshed = False
        send_auth = authenticated or bool(self.token)
        for _ in range(3):
            query = dict(params or {})
            query["client_id"] = cid
            headers = self._api_headers(send_auth)
            resp = self.http.request(
                method,
                url,
                params=query,
                headers=headers,
                json_body=json_body,
                timeout=15,
            )
            if is_captcha_response(resp):
                raise BridgeError(CAPTCHA_BLOCKED)
            if resp.status_code == 401:
                if not cid_refreshed:
                    cid_refreshed = True
                    old_cid = cid
                    cid = self.discover_client_id()
                    if cid != old_cid:
                        continue
                if not authenticated and send_auth:
                    send_auth = False
                    continue
                if authenticated:
                    if clean_path == "me" or not self._session_alive(cid):
                        raise BridgeError(LOGIN_REQUIRED)
                    raise BridgeError("SoundCloud отклонил этот запрос (HTTP 401).")
                raise BridgeError("SoundCloud отклонил запрос.")
            if resp.status_code == 403:
                if not authenticated and not cid_refreshed:
                    cid_refreshed = True
                    old_cid = cid
                    cid = self.discover_client_id()
                    if cid != old_cid:
                        continue
                if authenticated:
                    if clean_path != "me" and not self._session_alive(cid):
                        raise BridgeError(LOGIN_REQUIRED)
                    raise BridgeError("SoundCloud запретил это действие (HTTP 403).")
                raise BridgeError("SoundCloud отклонил запрос.")
            if resp.status_code == 404:
                raise BridgeError("Запись или страница не найдена в SoundCloud.")
            if resp.status_code >= 400:
                raise BridgeError(f"SoundCloud вернул ошибку HTTP {resp.status_code}.")
            if allow_empty and not resp.text.strip():
                return None
            try:
                return resp.json()
            except ValueError:
                if allow_empty:
                    return None
                raise BridgeError("SoundCloud вернул неожиданный ответ.") from None
        raise BridgeError("SoundCloud не принял запрос.")

    def search(self, query, kind):
        if kind == "tracks":
            data = self.api("GET", "/search/tracks", {"q": query, "limit": 40})
            rows = {}
            for item in data.get("collection") or []:
                row = track_row(item)
                if row and row["id"] not in rows:
                    rows[row["id"]] = row
            return list(rows.values())[:35]
        if kind == "artists":
            data = self.api("GET", "/search/users", {"q": query, "limit": 20})
            rows = {}
            for item in data.get("collection") or []:
                row = artist_row(item)
                if row and row["id"] not in rows:
                    rows[row["id"]] = row
            return list(rows.values())[:20]
        if kind == "playlists":
            data = self.api("GET", "/search/playlists", {"q": query, "limit": 20})
            rows = {}
            for item in data.get("collection") or []:
                row = playlist_row(item)
                if row and row["id"] not in rows:
                    rows[row["id"]] = row
            return list(rows.values())[:20]
        raise BridgeError("Неизвестный тип поиска SoundCloud.")

    def artist_page(self, user_id):
        if not NUMERIC_ID.fullmatch(str(user_id)):
            raise BridgeError("Некорректный ID исполнителя SoundCloud.")
        user = self.api("GET", f"/users/{user_id}")
        artist = artist_row(user)
        if not artist:
            raise BridgeError("SoundCloud не вернул профиль исполнителя.")
        bio = user.get("description")
        bio = bio.strip() if isinstance(bio, str) and bio.strip() else None

        top = self.api("GET", f"/users/{user_id}/toptracks", {"limit": 30})
        tracks = []
        seen_tracks = set()
        for item in top.get("collection") or []:
            row = track_row(item)
            if row and row["id"] not in seen_tracks:
                seen_tracks.add(row["id"])
                tracks.append(row)
        if not tracks:
            recent = self.api("GET", f"/users/{user_id}/tracks", {"limit": 30})
            for item in recent.get("collection") or []:
                row = track_row(item)
                if row and row["id"] not in seen_tracks:
                    seen_tracks.add(row["id"])
                    tracks.append(row)

        releases = []
        seen_releases = set()
        for endpoint in (f"/users/{user_id}/albums", f"/users/{user_id}/playlists_without_albums"):
            try:
                page = self.api("GET", endpoint, {"limit": 15})
            except BridgeError:
                continue
            for item in page.get("collection") or []:
                row = playlist_row(item)
                if row and row["id"] not in seen_releases:
                    seen_releases.add(row["id"])
                    releases.append(row)
        return {
            "artist": artist,
            "bio": bio,
            "tracks": tracks,
            "releases": releases,
        }

    def artist_tracks(self, user_id, offset):
        if not NUMERIC_ID.fullmatch(str(user_id)):
            raise BridgeError("Некорректный ID исполнителя SoundCloud.")
        offset = max(0, int(offset))
        data = self.api(
            "GET",
            f"/users/{user_id}/tracks",
            {"limit": PAGE_SIZE, "offset": offset},
        )
        raw_items = data.get("collection") or []
        tracks = [row for item in raw_items if (row := track_row(item))]
        has_more = bool(data.get("next_href")) and len(raw_items) > 0
        next_offset = offset + len(raw_items) if has_more else None
        return {
            "tracks": tracks,
            "next_offset": next_offset,
            "total": None,
        }

    def _hydrate_tracks(self, raw_tracks, skip_snippets=False):
        full_by_id = {}
        missing_ids = []
        ordered_ids = []
        for entry in raw_tracks:
            if not isinstance(entry, dict):
                continue
            tid = str(entry.get("id") or "")
            if not NUMERIC_ID.fullmatch(tid):
                continue
            ordered_ids.append(tid)
            if entry.get("title") and isinstance(entry.get("media"), dict):
                full_by_id[tid] = entry
            else:
                missing_ids.append(tid)
        for i in range(0, len(missing_ids), 50):
            batch = missing_ids[i:i + 50]
            fetched = self.api("GET", "/tracks", {"ids": ",".join(batch)})
            if isinstance(fetched, list):
                for item in fetched:
                    if isinstance(item, dict) and item.get("id") is not None:
                        full_by_id[str(item["id"])] = item
        tracks = []
        seen = set()
        for tid in ordered_ids:
            if tid in seen:
                continue
            seen.add(tid)
            item = full_by_id.get(tid)
            if item and not (skip_snippets and is_snippet_item(item)) and (row := track_row(item)):
                tracks.append(row)
        return tracks

    def playlist(self, playlist_id, secret_token, offset, skip_snippets=False):
        if not NUMERIC_ID.fullmatch(str(playlist_id)):
            raise BridgeError("Некорректный ID плейлиста SoundCloud.")
        params = {}
        if isinstance(secret_token, str) and SECRET_TOKEN_PATTERN.fullmatch(secret_token):
            params["secret_token"] = secret_token
        data = self.api("GET", f"/playlists/{playlist_id}", params)
        raw_tracks = data.get("tracks") or []
        total = len(raw_tracks)
        offset = max(0, int(offset))
        batch = raw_tracks[offset:offset + PAGE_SIZE]
        tracks = self._hydrate_tracks(batch, skip_snippets=skip_snippets)
        next_offset = offset + PAGE_SIZE if total > offset + PAGE_SIZE else None
        return {
            "tracks": tracks,
            "next_offset": next_offset,
            "total": total,
        }

    def resolve(self, track_id):
        if not NUMERIC_ID.fullmatch(str(track_id)):
            raise BridgeError("Некорректный ID трека SoundCloud.")
        item = self.api("GET", f"/tracks/{track_id}")
        policy = (item.get("policy") or "").upper()
        if policy == "BLOCK":
            raise BridgeError("Трек недоступен в SoundCloud.")
        all_tcs = (item.get("media") or {}).get("transcodings") or []
        tcs = valid_transcodings(item)
        if not tcs:
            if policy == "SNIP" or any(tc.get("snipped") for tc in all_tcs):
                raise BridgeError("Трек доступен только как 30-секундное превью SoundCloud Go+.")
            if any("encrypted" in ((tc.get("format") or {}).get("protocol") or "") for tc in all_tcs):
                raise BridgeError("Трек защищён DRM и недоступен для воспроизведения.")
            raise BridgeError("SoundCloud не вернул доступный аудиопоток.")
        tcs.sort(key=transcoding_rank)
        auth = item.get("track_authorization")
        urls = []
        for tc in tcs:
            params = {}
            if isinstance(auth, str) and auth:
                params["track_authorization"] = auth
            try:
                resolved = self.api("GET", tc["url"], params)
            except BridgeError:
                continue
            stream_url = resolved.get("url") if isinstance(resolved, dict) else None
            if is_allowed_stream_url(stream_url) and stream_url not in urls:
                urls.append(stream_url)
                if len(urls) == 2:
                    break
        if not urls:
            raise BridgeError("SoundCloud не вернул рабочий адрес аудиопотока.")
        return urls

    def profile(self):
        me = self.api("GET", "/me", authenticated=True)
        user_id = str(me.get("id") or "")
        name = (me.get("username") or me.get("full_name") or "").strip()
        if not NUMERIC_ID.fullmatch(user_id) or not name:
            raise BridgeError(LOGIN_REQUIRED)
        art, _ = hi_res_artwork(me.get("avatar_url"))
        return {
            "user_id": user_id,
            "profile": {
                "name": name,
                "artwork": art,
            },
        }

    def library(self, user_id, offset):
        if not NUMERIC_ID.fullmatch(str(user_id)):
            raise BridgeError(LOGIN_REQUIRED)
        offset = max(0, int(offset))
        # Walk paginated likes cleanly; SoundCloud track_likes supports limit & offset.
        # When next_href uses a cursor offset, walk from the start only if needed.
        data = self.api(
            "GET",
            f"/users/{user_id}/track_likes",
            {"limit": PAGE_SIZE, "offset": offset, "linked_partitioning": 1},
            authenticated=True,
        )
        collection = data.get("collection") or []
        tracks = []
        for entry in collection:
            item = entry.get("track") if isinstance(entry, dict) else None
            if row := track_row(item):
                tracks.append(row)
        has_more = bool(data.get("next_href")) and len(collection) >= PAGE_SIZE
        # If SoundCloud returned a cursor token in next_href instead of numeric offset,
        # advance sequentially only when numeric offset is accepted.
        next_offset = None
        if has_more:
            next_qs = parse_qs(urlparse(data["next_href"]).query)
            raw_next = (next_qs.get("offset") or [None])[0]
            if raw_next and raw_next.isdigit():
                parsed_next = int(raw_next)
                next_offset = parsed_next if parsed_next > offset else offset + len(collection)
            else:
                next_offset = offset + len(collection)
        return {
            "tracks": tracks,
            "next_offset": next_offset,
            "total": None,
        }

    def playlists(self, user_id):
        if not NUMERIC_ID.fullmatch(str(user_id)):
            raise BridgeError(LOGIN_REQUIRED)
        items = []
        seen = set()
        for endpoint in (
            f"/users/{user_id}/playlists/liked_and_owned",
            f"/users/{user_id}/playlists_without_albums",
        ):
            try:
                data = self.api("GET", endpoint, {"limit": 100}, authenticated=True)
            except BridgeError as error:
                if str(error) == LOGIN_REQUIRED:
                    raise
                if items:
                    break
                continue
            for entry in data.get("collection") or []:
                pl = entry.get("playlist") if isinstance(entry, dict) and "playlist" in entry else entry
                row = playlist_row(pl, owned_user_id=user_id)
                if row and row["id"] not in seen:
                    seen.add(row["id"])
                    items.append(row)
            if items:
                break
        return {
            "items": items,
            "next_offset": None,
            "total": len(items),
        }

    def liked_ids(self):
        data = self.api("GET", "/me/track_likes/ids", {"limit": 5000}, authenticated=True)
        collection = data.get("collection") if isinstance(data, dict) else data
        if not isinstance(collection, list):
            return []
        return [str(item) for item in collection if NUMERIC_ID.fullmatch(str(item))]

    def track_like(self, user_id, track_id, liked):
        if not NUMERIC_ID.fullmatch(str(user_id)):
            raise BridgeError(LOGIN_REQUIRED)
        if not NUMERIC_ID.fullmatch(str(track_id)):
            raise BridgeError("Некорректный ID трека SoundCloud.")
        method = "PUT" if liked else "DELETE"
        self.api(method, f"/users/{user_id}/track_likes/{track_id}", authenticated=True, allow_empty=True)
        return bool(liked)

    def create_playlist(self, title):
        title = title.strip()
        if not 0 < len(title) <= 150:
            raise BridgeError("Название плейлиста должно содержать от 1 до 150 символов.")
        created = self.api(
            "POST",
            "/playlists",
            json_body={"playlist": {"title": title, "sharing": "private", "tracks": []}},
            authenticated=True,
        )
        if not isinstance(created, dict) or not NUMERIC_ID.fullmatch(str(created.get("id") or "")):
            raise BridgeError("SoundCloud не подтвердил создание плейлиста.")
        return True

    def _playlist_track_ids(self, playlist_id):
        if not NUMERIC_ID.fullmatch(str(playlist_id)):
            raise BridgeError("Некорректный ID плейлиста SoundCloud.")
        data = self.api("GET", f"/playlists/{playlist_id}", authenticated=True)
        ids = []
        for entry in data.get("tracks") or []:
            if isinstance(entry, dict) and NUMERIC_ID.fullmatch(str(entry.get("id") or "")):
                ids.append(int(entry["id"]))
        return ids

    def add_to_playlist(self, playlist_id, track_id):
        if not NUMERIC_ID.fullmatch(str(track_id)):
            raise BridgeError("Некорректный ID трека SoundCloud.")
        ids = self._playlist_track_ids(playlist_id)
        ids.append(int(track_id))
        self.api(
            "PUT",
            f"/playlists/{playlist_id}",
            json_body={"playlist": {"tracks": ids}},
            authenticated=True,
        )
        return True

    def remove_from_playlist(self, playlist_id, track_id):
        if not NUMERIC_ID.fullmatch(str(track_id)):
            raise BridgeError("Некорректный ID трека SoundCloud.")
        ids = self._playlist_track_ids(playlist_id)
        target = int(track_id)
        if target not in ids:
            raise BridgeError("Трек не найден в плейлисте SoundCloud.")
        ids.remove(target)
        self.api(
            "PUT",
            f"/playlists/{playlist_id}",
            json_body={"playlist": {"tracks": ids}},
            authenticated=True,
        )
        return True

    def rename_playlist(self, playlist_id, title):
        if not NUMERIC_ID.fullmatch(str(playlist_id)):
            raise BridgeError("Некорректный ID плейлиста SoundCloud.")
        title = title.strip()
        if not 0 < len(title) <= 150:
            raise BridgeError("Название плейлиста должно содержать от 1 до 150 символов.")
        self.api(
            "PUT",
            f"/playlists/{playlist_id}",
            json_body={"playlist": {"title": title}},
            authenticated=True,
        )
        return True

    def delete_playlist(self, playlist_id):
        if not NUMERIC_ID.fullmatch(str(playlist_id)):
            raise BridgeError("Некорректный ID плейлиста SoundCloud.")
        self.api("DELETE", f"/playlists/{playlist_id}", authenticated=True, allow_empty=True)
        return True

    def wave_settings(self):
        data = self.api("GET", "/mixed-selections", {"limit": 12})
        categories = []
        seen_cats = set()
        for selection in data.get("collection") or []:
            if not isinstance(selection, dict):
                continue
            cat_id = str(selection.get("urn") or selection.get("id") or "").strip()
            cat_title = (selection.get("title") or "").strip()
            if not cat_id or not cat_title or cat_id in seen_cats:
                continue
            raw_items = (selection.get("items") or {}).get("collection") or []
            options = []
            seen_opts = set()
            for item in raw_items:
                if not isinstance(item, dict):
                    continue
                title = (item.get("title") or "").strip()
                if not title:
                    continue
                kind = (item.get("kind") or "").lower()
                urn = str(item.get("urn") or "").strip()
                pid = str(item.get("id") or "").strip()
                if kind == "system-playlist" and urn.startswith("soundcloud:"):
                    opt_id = f"sp:{urn}"
                elif NUMERIC_ID.fullmatch(pid):
                    opt_id = f"pl:{pid}"
                elif urn.startswith("soundcloud:"):
                    opt_id = f"sp:{urn}"
                else:
                    continue
                if opt_id not in seen_opts:
                    seen_opts.add(opt_id)
                    options.append({"id": opt_id, "title": title, "selected": False})
            if options:
                seen_cats.add(cat_id)
                categories.append({
                    "id": cat_id,
                    "title": cat_title,
                    "multi": False,
                    "options": options,
                })
        return {"mix_id": None, "categories": categories}

    def _related_tracks(self, track_id, limit=30, skip_snippets=False, excluded=None):
        if not NUMERIC_ID.fullmatch(str(track_id)):
            return []
        data = self.api("GET", f"/tracks/{track_id}/related", {"limit": limit})
        tracks = []
        seen = set()
        for item in data.get("collection") or []:
            if skip_snippets and is_snippet_item(item):
                continue
            row = track_row(item)
            if row and row["id"] not in seen:
                seen.add(row["id"])
                tracks.append(row)
        if excluded:
            unseen = [tr for tr in tracks if tr["id"] not in excluded]
            if unseen:
                return unseen
        return tracks

    def _selection_tracks(self, option_id, skip_snippets=False):
        if option_id.startswith("pl:"):
            pid = option_id[3:]
            if NUMERIC_ID.fullmatch(pid):
                page = self.playlist(pid, None, 0, skip_snippets=skip_snippets)
                return page.get("tracks") or []
        if option_id.startswith("sp:"):
            urn = option_id[3:]
            if urn.startswith("soundcloud:") and all(ch not in urn for ch in "/?# \r\n"):
                try:
                    data = self.api("GET", f"/system-playlists/{urn}")
                    raw = data.get("tracks") or []
                    if raw:
                        return self._hydrate_tracks(raw[:PAGE_SIZE], skip_snippets=skip_snippets)
                except BridgeError:
                    pass
                # Fallback: find matching item inside /mixed-selections
                selections = self.api("GET", "/mixed-selections", {"limit": 12})
                for selection in selections.get("collection") or []:
                    for item in (selection.get("items") or {}).get("collection") or []:
                        if isinstance(item, dict) and str(item.get("urn") or "") == urn:
                            raw = item.get("tracks") or []
                            if raw:
                                return self._hydrate_tracks(raw[:PAGE_SIZE], skip_snippets=skip_snippets)
        return []

    def wave(self, user_id=None, option_id=None, seed=None, exclude=None):
        excluded = {str(x) for x in (exclude or []) if NUMERIC_ID.fullmatch(str(x))}
        if seed and NUMERIC_ID.fullmatch(str(seed)):
            tracks = self._related_tracks(seed, limit=30, skip_snippets=True, excluded=excluded)
            if tracks:
                return tracks
        if isinstance(option_id, str) and option_id:
            tracks = self._selection_tracks(option_id, skip_snippets=True)
            unseen = [tr for tr in tracks if tr["id"] not in excluded]
            if unseen:
                return unseen
            if tracks:
                related = self._related_tracks(tracks[-1]["id"], limit=30, skip_snippets=True, excluded=excluded)
                if related:
                    return related
                return tracks
        if self.token and user_id and NUMERIC_ID.fullmatch(str(user_id)):
            try:
                page = self.library(user_id, 0)
                liked = [
                    tr for tr in (page.get("tracks") or [])
                    if not is_snippet_text(tr.get("title"))
                ]
                candidates = [tr for tr in liked if tr["id"] not in excluded] or liked
                if candidates:
                    import random
                    chosen = random.choice(candidates[:20])
                    related = self._related_tracks(chosen["id"], limit=30, skip_snippets=True, excluded=excluded)
                    if related:
                        return related
                    return candidates
            except BridgeError as error:
                if str(error) == LOGIN_REQUIRED:
                    raise
        selections = self.api("GET", "/mixed-selections", {"limit": 12})
        all_tracks = []
        for selection in selections.get("collection") or []:
            for item in (selection.get("items") or {}).get("collection") or []:
                if not isinstance(item, dict):
                    continue
                raw = item.get("tracks") or []
                if raw:
                    all_tracks = self._hydrate_tracks(raw[:PAGE_SIZE], skip_snippets=True)
                    if all_tracks:
                        break
            if all_tracks:
                break
        unseen = [tr for tr in all_tracks if tr["id"] not in excluded]
        if unseen:
            return unseen
        if all_tracks:
            return (
                self._related_tracks(all_tracks[-1]["id"], limit=30, skip_snippets=True, excluded=excluded)
                or all_tracks
            )
        raise BridgeError("SoundCloud не вернул треки для волны.")


def dispatch(request, http=None):
    action = request["action"]
    token = request.get("token")
    if action == "connect":
        token = parse_oauth_token(request.get("raw", ""))
    api = SoundCloudApi(http=http, client_id=request.get("client_id"), token=token)

    if action == "connect":
        info = api.profile()
        data = {
            "session": {"oauth_token": token},
            "user_id": info["user_id"],
            "profile": info["profile"],
        }
    elif action == "profile":
        data = api.profile()
    elif action == "search":
        data = api.search(request["query"], request["kind"])
    elif action == "artist":
        data = api.artist_page(request["id"])
    elif action == "artist_tracks":
        data = api.artist_tracks(request["id"], request.get("offset", 0))
    elif action == "playlist":
        data = api.playlist(request["id"], request.get("secret_token"), request.get("offset", 0))
    elif action == "resolve":
        data = api.resolve(request["id"])
    elif action == "library":
        data = api.library(request["user_id"], request.get("offset", 0))
    elif action == "playlists":
        data = api.playlists(request["user_id"])
    elif action == "liked_ids":
        data = api.liked_ids()
    elif action == "track_like":
        data = api.track_like(request["user_id"], request["id"], request["liked"])
    elif action == "create_playlist":
        data = api.create_playlist(request["title"])
    elif action == "add_to_playlist":
        data = api.add_to_playlist(request["playlist"], request["id"])
    elif action == "remove_from_playlist":
        data = api.remove_from_playlist(request["playlist"], request["id"])
    elif action == "rename_playlist":
        data = api.rename_playlist(request["playlist"], request["title"])
    elif action == "delete_playlist":
        data = api.delete_playlist(request["playlist"])
    elif action == "wave_settings":
        data = api.wave_settings()
    elif action == "wave":
        data = api.wave(
            user_id=request.get("user_id"),
            option_id=request.get("option_id"),
            seed=request.get("seed"),
            exclude=request.get("exclude"),
        )
    else:
        raise BridgeError("Неизвестное действие адаптера SoundCloud.")
    return {"data": data, "client_id": api.client_id}


def main():
    try:
        request = json.loads(sys.stdin.readline())
        reply = dispatch(request)
    except BridgeError as error:
        reply = {"error": str(error)}
    except Exception:
        reply = {"error": "Ошибка адаптера SoundCloud. Повтори запрос."}
    print(json.dumps(reply, ensure_ascii=False))


if __name__ == "__main__":
    main()
