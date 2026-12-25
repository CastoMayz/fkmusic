"""Ephemeral VK website adapter. JSON lines on stdin/stdout; no disk state.

Protocol references: VK Fast v0.12.0 (QR and music) and its web API mix notes.
This is a separate implementation; no VK Fast source is vendored here.
"""

import base64
import html
from itertools import islice
import json
import re
import select
import sys
import time
from urllib.parse import urljoin, urlsplit

SITE = "https://vk.ru"
APP = "7913379"
RETURN = SITE + "/feed"
LOGIN_HOSTS = {"vk.ru", "id.vk.ru", "login.vk.ru", "api.vk.ru",
               "vk.com", "id.vk.com", "login.vk.com", "api.vk.com"}
COOKIE_DOMAINS = {
    "vk.ru", ".vk.ru", "login.vk.ru", ".login.vk.ru",
    "vk.com", ".vk.com", "login.vk.com", ".login.vk.com",
}
MEDIA_DOMAINS = ("vk.com", "vk.ru", "vkuseraudio.ru", "vkuseraudio.com",
                 "vkuseraudio.net", "userapi.com", "vk-cdn.net", "vkuser.net", "okcdn.ru")
ARTWORK_DOMAINS = MEDIA_DOMAINS + ("vkuserphoto.ru", "vkuserphoto.com")
QR_EXPIRED = "QR-код истёк. Нажми «Войти по QR», чтобы получить новый."
LIBRARY_PAGE_SIZE = 100
PLAYLIST_PAGE_SIZE = 30
THUMB_SIZES = (300, 270, 135, 600, 68, 34, 1200)
INLINE_SCRIPT = re.compile(r"<script\b[^>]*>(.*?)</script\s*>", re.I | re.S)
JS_TOKEN = re.compile(
    r'''//[^\r\n]*|/\*[\s\S]*?\*/|"(?:\\[\s\S]|[^"\\])*"|'''
    r"'(?:\\[\s\S]|[^'\\])*'|`(?:\\[\s\S]|[^`\\])*`|[A-Za-z_$][\w$]*|[0-9]+|[^\s]"
)


class WebError(Exception):
    pass


class SessionExpired(WebError):
    pass


class MusicKeyRejected(WebError):
    pass


class TrackRestricted(WebError):
    pass


class UnknownMethod(WebError):
    pass


class InvalidParams(WebError):
    def __init__(self, message, detail=""):
        super().__init__(message)
        self.detail = detail


def send(event, **fields):
    print(json.dumps({"event": event, **fields}), flush=True)


def receive():
    line = sys.stdin.readline(262145)
    if not line or len(line) > 262144:
        raise WebError("Связь с плеером прервана.")
    return json.loads(line)


def answer_ready(timeout):
    if sys.platform != "win32":
        return bool(select.select([sys.stdin], [], [], timeout)[0])

    # Winsock select() only accepts sockets. The player sends answers over a pipe.
    import _winapi
    import msvcrt
    handle = msvcrt.get_osfhandle(sys.stdin.fileno())
    end = time.monotonic() + timeout
    while not _winapi.PeekNamedPipe(handle, 0)[0]:
        remaining = end - time.monotonic()
        if remaining <= 0:
            return False
        time.sleep(min(remaining, 0.1))
    return True


def trusted_url(raw, hosts):
    try:
        url = urlsplit(raw)
        return (url.scheme == "https" and url.hostname in hosts
                and url.port in (None, 443) and not url.username and not url.password)
    except ValueError:
        return False


def media_url(raw, domains=MEDIA_DOMAINS):
    if not isinstance(raw, str) or len(raw) > 32768 or "audio_api_unavailable" in raw:
        return None
    try:
        url = urlsplit(raw)
        if (url.scheme == "https" and url.port in (None, 443) and not url.username
                and not url.password and not url.fragment and url.hostname
                and any(url.hostname == d or url.hostname.endswith("." + d) for d in domains)):
            return raw
    except ValueError:
        pass
    return None


def decode_json(text):
    return json.loads(text.removeprefix("<!--").strip())


def js_fields(tokens, start):
    """Read only direct properties of a JS object literal, without evaluation."""
    if tokens[start:start + 1] != ["{"]:
        return {}
    fields = {}
    index = start + 1
    while index + 2 < len(tokens):
        key, colon = tokens[index:index + 2]
        if colon != ":" or key.strip("\"'") in fields:
            return {}
        key = key.strip("\"'")
        value_start = index + 2
        stack = []
        for index in range(value_start, len(tokens)):
            token = tokens[index]
            if not stack and token in (",", "}"):
                break
            if token in ("{", "[", "("):
                stack.append({"{": "}", "[": "]", "(": ")"}[token])
            elif token in ("}", "]", ")") and (not stack or stack.pop() != token):
                return {}
        else:
            return {}
        fields[key] = tokens[value_start:index]
        if tokens[index] == "}" or tokens[index + 1:index + 2] == ["}"]:
            return fields
        index += 1
    return {}


def js_scalar(fields, key):
    value = fields.get(key, [])
    return value[0].strip("\"'") if len(value) == 1 else None


def page_music_session(page, owner):
    viewer_ids = set()
    keys = set()
    for match in INLINE_SCRIPT.finditer(page):
        script = match[1]
        if not re.search(r"\bvk\s*[.=]", script) or len(script) > 1024 * 1024:
            continue
        tokens = [m[0] for m in JS_TOKEN.finditer(script) if not m[0].startswith(("//", "/*"))]
        for index, token in enumerate(tokens):
            if token != "vk":
                continue
            if index and tokens[index - 1] == "." and (index < 2 or tokens[index - 2] not in ("window", "globalThis")):
                continue
            if tokens[index + 1:index + 4] == [".", "id", "="]:
                candidate = tokens[index + 4:index + 6]
                if candidate and (len(candidate) == 1 or candidate[1] in (";", ",")):
                    viewer_ids.add(candidate[0].strip("\"'"))
                continue
            if tokens[index + 1:index + 3] != ["=", "{"]:
                continue
            viewer = js_fields(tokens, index + 2)
            candidate = js_scalar(viewer, "id")
            if candidate is not None:
                viewer_ids.add(candidate)
            if candidate != str(owner):
                continue
            fields = js_fields(viewer.get("webToken", []), 0)
            if fields.get("is_anonym") != ["false"]:
                continue
            if "user_id" in fields and js_scalar(fields, "user_id") != str(owner):
                continue
            expires = js_scalar(fields, "expired_at") or js_scalar(fields, "expires")
            if expires is not None and (not expires.isascii() or not expires.isdigit()
                                        or len(expires) > 12 or int(expires) <= time.time()):
                continue
            token = js_scalar(fields, "access_token")
            if valid_music_key(token):
                keys.add(token)
    ids = {value for value in viewer_ids if re.fullmatch(r"[0-9]{1,19}", value)}
    if ids == {str(owner)}:
        return "confirmed", next(iter(keys)) if len(keys) == 1 else None
    if ids == {"0"}:
        return "guest", None
    if ids - {"0", str(owner)}:
        return "wrong_account", None
    return "unknown", None


def valid_music_key(token):
    return isinstance(token, str) and re.fullmatch(r"[A-Za-z0-9_.-]{1,16384}", token) is not None


class Website:
    def __init__(self):
        from curl_cffi import requests
        from curl_cffi.requests.exceptions import RequestException

        self.request_error = RequestException
        self.http = requests.Session(impersonate="chrome136", timeout=15)
        self._install_cookie_sync()
        self.http.headers.update({
            "User-Agent": "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/136.0.0.0 Safari/537.36",
            "Accept-Language": "ru-RU,ru;q=0.9,en;q=0.7",
            "Sec-CH-UA-Platform": '"Linux"',
        })

    def _install_cookie_sync(self):
        # curl_cffi merges CurlInfo.COOKIELIST into CookieJar without clearing
        # cookies removed by libcurl on Set-Cookie expiration, causing deleted
        # VK session cookies to be re-sent on the next redirect hop in a loop.
        cookies = self.http.cookies
        sync = getattr(cookies, "update_cookies_from_curl", None)
        if callable(sync):
            def replace_cookies(morsels):
                cookies.jar.clear()
                sync(morsels)
            cookies.update_cookies_from_curl = replace_cookies

    def request(self, method, url, *, follow=False, **kwargs):
        # Validate each hop before sending any session data. curl's cookie jar
        # applies domain, host-only, path and secure rules to every request.
        for _ in range(12):
            if not trusted_url(url, LOGIN_HOSTS | {"web.api.vk.ru"}):
                raise WebError("ВК вернул неподдерживаемый адрес перехода.")
            try:
                response = self.http.request(method, url, allow_redirects=False, **kwargs)
            except self.request_error:
                raise WebError("Не удалось связаться с сервером ВК.") from None
            if len(response.content) > 16 * 1024 * 1024:
                raise WebError("ВК прислал слишком большой ответ.")
            if response.status_code in (301, 302, 303, 307, 308):
                if not follow:
                    raise WebError("ВК запросил переход при обращении к музыке. Повтори вход.")
                if response.status_code in (307, 308) and method != "GET":
                    raise WebError("ВК запросил неподдерживаемый переход при входе.")
                url = urljoin(response.url, response.headers.get("Location", ""))
                method, kwargs = "GET", {}
                continue
            if not 200 <= response.status_code < 300:
                raise WebError(f"Сервер ВК вернул HTTP {response.status_code}.")
            return response
        raise WebError("Слишком много переходов при входе в ВК.")

    def api(self, method, params, *, auth=False, version="5.289"):
        origin = "https://id.vk.ru" if auth else SITE
        host = "api.vk.ru" if auth else "web.api.vk.ru"
        response = self.request("POST", f"https://{host}/method/{method}?v={version}",
                                data=params, headers={"Origin": origin, "Referer": origin + "/"})
        value = decode_json(response.text)
        if "error" in value:
            code = value["error"].get("error_code")
            supplied = getattr(self, "_request_music_key", None)
            if code in (5, "5") and supplied and supplied == params.get("access_token"):
                raise MusicKeyRejected("ВК отклонил ключ музыки.")
            if method == "audio.getLyrics" and code in (104, "104"):
                return None
            if code in (3, "3"):
                raise UnknownMethod(f"Метод ВК {method} недоступен (код 3).")
            if code in (100, "100"):
                detail = str(value["error"].get("error_msg") or "")
                raise InvalidParams(f"ВК отклонил запрос {method} (код 100).", detail)
            # A rejected music key is distinct from an expired website session.
            raise WebError(f"ВК отклонил запрос {method} (код {code if type(code) is int else 'неизвестен'}).")
        if "response" not in value:
            raise WebError("Формат ответа ВК изменился.")
        return value["response"]

    def cookies(self):
        return [{"name": c.name, "value": c.value, "domain": c.domain,
                 "path": c.path, "secure": c.secure, "expires": c.expires,
                 "domain_specified": c.domain_specified}
                for c in self.http.cookies.jar if c.domain in COOKIE_DOMAINS]

    def restore(self, session):
        from http.cookiejar import Cookie
        cookies = session["cookies"]
        if not isinstance(cookies, list) or not 1 <= len(cookies) <= 256:
            raise SessionExpired("Сессия ВК недоступна.")
        now = time.time()
        for c in cookies:
            if (c["domain"] not in COOKIE_DOMAINS or type(c["secure"]) is not bool
                    or not c["path"].startswith("/") or len(c["value"]) > 16384
                    or any(ch in c["value"] for ch in "\r\n;")):
                raise SessionExpired("Сессия ВК повреждена.")
            expires = c["expires"]
            if type(expires) in (int, float) and expires <= now:
                continue
            self.http.cookies.jar.set_cookie(Cookie(
                0, c["name"], c["value"], None, False, c["domain"],
                c["domain_specified"], c["domain"].startswith("."), c["path"], True,
                c["secure"], expires, expires is None, None, None, {}, False))

    def state(self, owner):
        return {"owner": owner, "cookies": self.cookies()}

    def qr_login(self):
        page = self.request("GET", "https://id.vk.ru/auth", follow=True, params={
            "app_id": APP, "redirect_uri": RETURN, "response_type": "silent_token"})
        match = re.search(r"window\.init\s*=\s*", page.text)
        if not match:
            raise WebError("ВК не предоставил данные для QR-входа.")
        init, _ = json.JSONDecoder().raw_decode(page.text[match.end():])
        if str(init.get("auth", {}).get("host_app_id")) != APP:
            raise WebError("ВК изменил параметры входа.")
        call = lambda method, values, version="5.276": self.api(
            "auth." + method, {"client_id": APP, **values}, auth=True, version=version)
        anonymous = call("getAnonymToken", {})["token"]
        data = call("getQrAuthData", {"app_id": APP, "origin": SITE, "lang": "0"})
        system = {"darwin": "macOS", "linux": "Linux", "win32": "Windows"}.get(sys.platform, sys.platform)
        qr = call("getAuthCode", {"device_name": f"fkmusic on {system}", "auth_code_flow": "0",
                  "verification_hash": data["code_auth_verification_hash"], "force_regenerate": "1",
                  "anonymous_token": anonymous}, "5.126")
        if not trusted_url(qr["auth_url"], {"qr.vk.ru", "id.vk.ru", "vk.ru", "qr.vk.com", "id.vk.com", "vk.com"}):
            raise WebError("ВК прислал неподдерживаемый QR-код.")
        ttl = int(qr["expires_in"])
        if ttl > 300:
            ttl -= int(time.time())
        ttl = min(ttl, 300)
        if ttl <= 0:
            raise WebError(QR_EXPIRED)
        deadline = time.monotonic() + ttl
        send("qr", url=qr["auth_url"], expires_in=ttl)
        previous = None
        while time.monotonic() < deadline:
            status = call("checkAuthCode", {"auth_hash": qr["auth_hash"], "web_auth": "1",
                          "anonymous_token": anonymous}, "5.126")
            state = status.get("status")
            if state == 2:
                return self.finish(init, status)
            if state == 3:
                raise WebError("Вход отклонён на телефоне.")
            if state == 4:
                raise WebError(QR_EXPIRED)
            if state not in (0, 1, 5):
                raise WebError("ВК вернул неизвестное состояние QR-входа.")
            if previous != state:
                if state == 5:
                    send("challenge", prompt="Введи шестизначный код с экрана телефона")
                else:
                    send("status", message="Подтверди вход на телефоне" if state == 1 else "Ожидаем сканирования QR")
                previous = state
            if answer_ready(min(3, max(0, deadline - time.monotonic()))):
                code = "".join(receive().get("answer", "").split())
                if not re.fullmatch(r"[0-9]{6}", code):
                    send("challenge", prompt="Нужны ровно шесть цифр с экрана телефона")
                    continue
                checked = call("validateAuthCode", {"access_token": anonymous, "auth_hash": qr["auth_hash"],
                               "validation_code": code}, "5.126")
                if checked.get("status") == 2:
                    raise WebError(QR_EXPIRED)
                if checked.get("status") == 1:
                    send("challenge", prompt="Код не подошёл. Проверь цифры на телефоне")
                elif checked.get("status") != 0:
                    raise WebError("ВК не смог проверить код.")
        raise WebError(QR_EXPIRED)

    def finish(self, init, approved):
        send("status", message="Вход подтверждён. Получаем сессию для музыки…")
        if approved.get("need_password"):
            raise WebError("ВК требует дополнительной проверки. Заверши её в приложении ВК и повтори вход.")
        token = approved.get("super_app_token")
        if not isinstance(token, str) or not token:
            raise WebError("ВК подтвердил QR, но не выдал данные для завершения входа.")
        data = init["data"]
        oauth = data["oauth"]
        params = {"token": token, "uuid": data["uuid"], "app_id": APP,
                  "version": "1", "sid": "", "oauth_version": "", "is_registration": "0",
                  "oauth_force_hash": str(int(bool(oauth.get("force_hash")))),
                  "oauth_response_type": oauth["response_type"],
                  "is_oauth_migrated_flow": str(int(bool(data.get("app", {}).get("authorize_using_oauth_process")))),
                  "to": base64.b64encode(RETURN.encode()).decode()}
        hashes = oauth.get("hashes")
        # VK returns [] when there are no optional hashes.
        if isinstance(hashes, dict):
            oauth_hash = hashes.get("vkid_oauth_hash")
            if isinstance(oauth_hash, str) and oauth_hash:
                params["vkid_oauth_hash"] = oauth_hash

        try:
            response = self.request(
                "POST", "https://login.vk.ru/?act=connect_code_auth", follow=True,
                data=params, headers={"Origin": "https://id.vk.ru", "Referer": "https://id.vk.ru/"})
        except WebError as error:
            raise WebError(f"Завершение входа после подтверждения QR. {error}") from None
        try:
            result = decode_json(response.text)
            login = result.get("data") if isinstance(result, dict) else None
            if not isinstance(login, dict) or result.get("type") != "okay" or login.get("response_type") != "auth_token":
                raise WebError("QR подтверждён, но ВК не выдал сессию сайта для музыки.")
            auth = login["auth_info"]
            user = auth.get("user") or login["user"]
            owner = int(user["id"])
        except (ValueError, KeyError, TypeError, AttributeError):
            raise WebError("QR подтверждён, но ответ сервера входа ВК имеет неожиданный формат.") from None
        try:
            self.request("GET", RETURN, follow=True, params={"payload": json.dumps(auth, separators=(",", ":"))},
                         headers={"Referer": "https://id.vk.ru/"})
        except WebError as error:
            raise WebError(f"Установка сессии сайта после подтверждения QR. {error}") from None
        if owner <= 0 or not any(c["name"] in ("remixsid", "remixsid6") and c["value"] for c in self.cookies()):
            raise WebError("ВК не установил сессию сайта. Повтори QR-вход.")
        # Success means website authentication, independently of music rights.
        send("session", web_session=self.state(owner))

    def music_key(self, owner):
        if token := getattr(self, "_request_music_key", None):
            return token
        # A same-site redirect can renew cookies for this client's QR session.
        confirmed = False
        guest = False
        for path in ("/audio", "/feed"):
            page = self.request("GET", SITE + path, follow=True)
            state, token = page_music_session(page.text, owner)
            if state == "wrong_account":
                raise WebError("Страница ВК открылась под другим аккаунтом. Войди по QR заново.")
            if token:
                return token
            confirmed |= state == "confirmed"
            final = urlsplit(page.url)
            guest |= (state == "guest" or final.path == "/"
                      or final.hostname in ("id.vk.ru", "id.vk.com"))
        response = self.request("POST", "https://login.vk.ru/?act=web_token",
                                data={"app_id": "6287487", "version": "1"},
                                headers={"Origin": SITE, "Referer": SITE + "/"})
        try:
            value = decode_json(response.text)
        except ValueError:
            raise WebError("Сервер ВК прислал неожиданный ответ при запросе ключа музыки.") from None
        if isinstance(value, dict):
            if value.get("type", "okay") != "okay" or "error" in value or "error_code" in value:
                code = value.get("error_code")
                label = f" Код ВК {code}." if type(code) is int or (
                    isinstance(code, str) and re.fullmatch(r"[0-9]{1,8}", code)) else ""
                if confirmed:
                    reason = "Сайт ВК распознал аккаунт после QR, но отказал в ключе музыки."
                elif guest:
                    reason = "Телефон подтвердил QR, но сайт ВК открылся как для гостя."
                else:
                    reason = "Не удалось определить аккаунт на сайте ВК после QR. ВК отказал в ключе музыки."
                if guest and not confirmed:
                    raise SessionExpired(reason + label)
                raise WebError(reason + label)
            value = value.get("data", value)
        profiles = value if isinstance(value, list) else [value]
        for profile in profiles:
            if not isinstance(profile, dict) or str(profile.get("user_id")) != str(owner):
                continue
            token = profile.get("access_token")
            if profile.get("is_anonym", False) is False and valid_music_key(token):
                return token
        raise WebError("ВК не выдал ключ музыки для аккаунта, подтверждённого по QR. Попробуй войти снова.")

    def music(self, request):
        session = request["web_session"]
        self.restore(session)
        owner = int(session["owner"])
        supplied_key = request.get("music_key")
        if supplied_key is not None and not valid_music_key(supplied_key):
            raise WebError("Некорректный ключ музыки ВК.")
        self._request_music_key = supplied_key
        if request["action"] == "music_key":
            send("music_access", key=self.music_key(owner), web_session=self.state(owner))
        elif request["action"] == "profile":
            response = self.api("users.get", {
                "user_ids": owner, "fields": "photo_100", "access_token": self.music_key(owner),
            })
            if not isinstance(response, list) or not response:
                raise WebError("ВК не вернул профиль.")
            profile = response[0]
            name = " ".join(filter(None, (profile.get("first_name"), profile.get("last_name"))))
            send("profile", name=name or f"id{owner}", artwork=profile.get("photo_100"),
                 web_session=self.state(owner))
        elif request["action"] == "search":
            key = self.music_key(owner)
            data = self.api("audio.search", {"q": request["query"], "count": "50", "offset": "0", "access_token": key})
            send("tracks", tracks=track_items(audio_rows(data, 50)), web_session=self.state(owner))
        elif request["action"] == "library":
            offset = page_offset(request)
            key = self.music_key(owner)
            data = self.api("audio.get", {"owner_id": str(owner), "count": str(LIBRARY_PAGE_SIZE),
                                           "offset": str(offset), "access_token": key})
            send("library_page", **track_page(data, offset, in_library=True), web_session=self.state(owner))
        elif request["action"] == "playlists":
            offset = page_offset(request)
            data = self.api("audio.getPlaylists", {"owner_id": owner, "count": PLAYLIST_PAGE_SIZE,
                                                  "offset": offset, "access_token": self.music_key(owner)})
            rows, next_offset, total = paged_rows(data, offset, PLAYLIST_PAGE_SIZE)
            send("playlists", items=playlist_items(rows), next_offset=next_offset, total=total,
                 web_session=self.state(owner))
        elif request["action"] == "create_playlist":
            title = request["title"].strip()
            if not 0 < len(title) <= 150:
                raise WebError("Название плейлиста должно содержать от 1 до 150 символов.")
            data = self.api("audio.createPlaylist", {"owner_id": owner, "title": title,
                            "description": "", "access_token": self.music_key(owner)})
            if not isinstance(data, dict) or positive_id(data.get("id")) is None:
                raise WebError("ВК не подтвердил создание плейлиста. Обнови список.")
            send("playlist_changed", web_session=self.state(owner))
        elif request["action"] == "add_to_playlist":
            playlist = audio_identity(request["playlist"])
            track = request["track"]
            if not playlist or playlist[0] != owner or not audio_identity(track):
                raise WebError("Выбери свой плейлист ВК и трек ВК.")
            data = self.api("audio.addToPlaylist", {"owner_id": owner, "playlist_id": playlist[1],
                            "audio_ids": track, "access_token": self.music_key(owner)})
            if data != 1 and not (isinstance(data, list) and data):
                raise WebError("ВК не подтвердил добавление трека. Проверь содержимое плейлиста.")
            send("playlist_changed", web_session=self.state(owner))
        elif request["action"] == "remove_from_playlist":
            self.remove_from_playlist(owner, request)
            send("playlist_changed", web_session=self.state(owner))
        elif request["action"] == "rename_playlist":
            playlist = audio_identity(request["playlist"])
            title = request["title"].strip()
            if not playlist or playlist[0] != owner:
                raise WebError("Выбери свой плейлист ВК.")
            if not 0 < len(title) <= 150:
                raise WebError("Название плейлиста должно содержать от 1 до 150 символов.")
            params = {
                "owner_id": owner, "playlist_id": playlist[1], "title": title,
                "access_token": self.music_key(owner),
            }
            if isinstance(request.get("description"), str):
                params["description"] = request["description"]
            data = self.api("audio.editPlaylist", params)
            if data != 1 and not (isinstance(data, dict) and data):
                raise WebError("ВК не подтвердил переименование плейлиста.")
            send("playlist_changed", web_session=self.state(owner))
        elif request["action"] == "delete_playlist":
            playlist = audio_identity(request["playlist"])
            if not playlist or playlist[0] != owner:
                raise WebError("Выбери свой плейлист ВК.")
            data = self.api("audio.deletePlaylist", {
                "owner_id": owner, "playlist_id": playlist[1],
                "access_token": self.music_key(owner),
            })
            if data != 1 and not (isinstance(data, dict) and data):
                raise WebError("ВК не подтвердил удаление плейлиста.")
            send("playlist_changed", web_session=self.state(owner))
        elif request["action"] == "search_playlists":
            data = self.api("audio.searchPlaylists", {"q": request["query"], "count": PLAYLIST_PAGE_SIZE,
                                                     "access_token": self.music_key(owner)})
            rows, _, total = paged_rows(data, 0, PLAYLIST_PAGE_SIZE)
            send("playlists", items=playlist_items(rows), total=total, web_session=self.state(owner))
        elif request["action"] == "search_artists":
            data = self.api("audio.searchArtists", {"q": request["query"], "count": "30",
                                                   "access_token": self.music_key(owner)})
            items = [artist for row in audio_rows(data, 30) if (artist := artist_item(row))]
            send("artists", items=items, web_session=self.state(owner))
        elif request["action"] == "playlist_tracks":
            playlist = request["playlist"]
            identity = audio_identity(f'{playlist["owner"]}_{playlist["id"]}')
            access_key = playlist.get("access_key")
            if identity is None or (access_key is not None and not valid_reference(access_key)):
                raise WebError("Некорректный плейлист ВК.")
            offset = page_offset(request)
            params = {"owner_id": identity[0], "playlist_id": identity[1], "album_id": identity[1],
                      "offset": offset, "count": LIBRARY_PAGE_SIZE, "access_token": self.music_key(owner)}
            if access_key:
                params["access_key"] = access_key
            data = self.api("audio.get", params)
            send("library_page", **track_page(data, offset), web_session=self.state(owner))
        elif request["action"] == "artist":
            result = self.artist_page(request["artist"], self.music_key(owner))
            send("artist", **result, web_session=self.state(owner))
        elif request["action"] == "artist_tracks":
            artist_id = request["id"]
            if not valid_reference(artist_id):
                raise WebError("Некорректный ID исполнителя ВК.")
            offset = page_offset(request)
            data = self.api("audio.getAudiosByArtist", {"artist_id": artist_id, "offset": offset,
                                                      "count": LIBRARY_PAGE_SIZE,
                                                      "access_token": self.music_key(owner)})
            send("library_page", **track_page(data, offset), web_session=self.state(owner))
        elif request["action"] == "mix_settings":
            mix_id, categories = self.mix_settings(self.music_key(owner))
            send("mix_settings", mix_id=mix_id, categories=categories, web_session=self.state(owner))
        elif request["action"] == "mix":
            seed = request.get("seed")
            requested_mix = request.get("mix_id")
            mix_id = requested_mix if isinstance(requested_mix, str) and valid_reference(requested_mix) else "vk_mix"
            params = {"mix_id": mix_id}
            if seed is not None:
                track_owner, track_id = int(seed["owner"]), int(seed["id"])
                if not track_owner or track_id <= 0:
                    raise WebError("Некорректный трек для микса.")
                params.update(mix_id="track_mix", entity_id=f"{track_owner}_{track_id}")
            else:
                options = parse_mix_options(request.get("options"))
                if options:
                    params["options"] = json.dumps(options, ensure_ascii=False)
                if request.get("append"):
                    params["append"] = "1"
            data = self.api("audio.getStreamMixAudios", {**params, "access_token": self.music_key(owner)})
            rows = audio_rows({"items": data}, LIBRARY_PAGE_SIZE)
            send("tracks", tracks=track_items(rows), web_session=self.state(owner))
        elif request["action"] == "resolve":
            wanted = (int(request["owner"]), int(request["id"]))
            details = {}
            urls = self.resolve_track(owner, wanted, details)
            send("stream", urls=urls, track=details or None, web_session=self.state(owner))
        elif request["action"] == "lyrics":
            key = self.music_key(owner)
            lyrics = None
            for identity in dict.fromkeys((request["id"], request.get("release_id"))):
                if audio_identity(identity) is not None:
                    data = self.api("audio.getLyrics", {"audio_id": identity, "access_token": key})
                    if lyrics := track_lyrics(data):
                        break
            send("lyrics", lyrics=lyrics, web_session=self.state(owner))
        elif request["action"] == "favorite":
            result = self.set_library_membership(owner, request)
            send("favorite", **result, web_session=self.state(owner))
        elif request["action"] == "dislike":
            result = self.set_dislike(owner, request)
            send("dislike", **result, web_session=self.state(owner))
        else:
            raise WebError("Неизвестная команда адаптера сайта ВК.")

    def mix_settings(self, key):
        for candidate in ("vk_mix", "common"):
            try:
                data = self.api("audio.getStreamMixSettings", {"mix_id": candidate, "access_token": key})
            except WebError:
                if candidate == "common":
                    raise
                continue
            settings = data.get("settings") if isinstance(data, dict) else None
            raw_categories = (
                settings.get("mix_categories")
                if isinstance(settings, dict)
                else (data.get("mix_categories") if isinstance(data, dict) else None)
            )
            categories = parse_mix_categories(raw_categories)
            if categories:
                return candidate, categories
        return "vk_mix", []

    def remove_from_playlist(self, owner, request):
        playlist = audio_identity(request["playlist"])
        track = request["track"]
        wanted = audio_identity(track)
        if not playlist or playlist[0] != owner or not wanted:
            raise WebError("Выбери свой плейлист ВК и трек ВК.")
        key = self.music_key(owner)
        try:
            data = self.api("audio.removeFromPlaylist", {
                "owner_id": owner, "playlist_id": playlist[1],
                "audio_ids": track, "access_token": key,
            })
        except UnknownMethod:
            rows = []
            offset = 0
            while offset < 5000:
                page = self.api("audio.get", {
                    "owner_id": owner, "playlist_id": playlist[1], "album_id": playlist[1],
                    "offset": offset, "count": 200, "access_token": key,
                })
                items = audio_rows(page, 200)
                if not items:
                    break
                rows.extend(items)
                if len(items) < 200:
                    break
                offset += len(items)
            ids = []
            removed = False
            for row in rows:
                pair = (audio_identity(f'{row.get("owner_id")}_{row.get("id")}')
                        if isinstance(row, dict) else None)
                if pair is None:
                    continue
                if not removed and pair == wanted:
                    removed = True
                    continue
                ids.append(f"{pair[0]}_{pair[1]}")
            if not removed:
                raise WebError("Трек не найден в этом плейлисте ВК.") from None
            params = {
                "owner_id": owner, "playlist_id": playlist[1],
                "audio_ids": ",".join(ids), "access_token": key,
            }
            if isinstance(request.get("title"), str) and request["title"].strip():
                params["title"] = request["title"].strip()
            if isinstance(request.get("description"), str):
                params["description"] = request["description"]
            data = self.api("audio.editPlaylist", params)
        if data != 1 and not (isinstance(data, (dict, list)) and data):
            raise WebError("ВК не подтвердил удаление трека из плейлиста.")

    def artist_page(self, reference, key):
        name, artist_id = reference.get("name"), reference.get("id")
        if not isinstance(name, str) or not 0 < len(name) <= 500:
            raise WebError("Некорректное имя исполнителя ВК.")
        if artist_id is None:
            matches = self.api("audio.searchArtists", {"q": name, "count": 20, "access_token": key})
            artists = [artist for row in audio_rows(matches, 20) if (artist := artist_item(row))
                       and artist["name"].casefold() == name.casefold()]
            if len(artists) == 1:
                artist_id = artists[0]["id"]
            else:
                data = self.api("audio.search", {"q": name, "count": 50, "offset": 0, "access_token": key})
                tracks = [track for track in track_items(audio_rows(data, 50))
                          if track["artist"].strip().casefold() == name.casefold()
                          or any(a["name"].casefold() == name.casefold() for a in track.get("artists", []))]
                return {"artist": {"name": name}, "tracks": tracks, "releases": []}
        if not valid_reference(artist_id):
            raise WebError("Некорректный ID исполнителя ВК.")
        data = self.api("catalog.getAudioArtist", {"artist_id": artist_id, "extended": 1, "access_token": key})
        catalog = data.get("catalog") if isinstance(data, dict) else None
        section_id = catalog.get("default_section") if isinstance(catalog, dict) else None
        if not isinstance(section_id, str) or not 0 < len(section_id) <= 1024:
            raise WebError("ВК не вернул страницу исполнителя.")
        data = self.api("catalog.getSection", {"section_id": section_id, "extended": 1, "access_token": key})
        if not isinstance(data, dict) or not isinstance(data.get("section"), dict):
            raise WebError("ВК вернул страницу исполнителя в неожиданном формате.")
        profile = next((row for row in data.get("artists", []) if isinstance(row, dict)
                        and row.get("id") == artist_id), {})
        artist = artist_item(profile) or {"id": artist_id, "name": name}
        bio = clean_text(profile.get("bio"), 12000)
        releases = playlist_items(data.get("playlists", []))
        return {"artist": artist, "bio": bio, "tracks": track_items(data.get("audios", [])),
                "releases": releases}

    def set_library_membership(self, owner, request):
        source = audio_identity(f'{request["owner"]}_{request["id"]}')
        copy = audio_identity(request.get("owned_copy"))
        liked = request["liked"]
        if (owner <= 0 or request.get("account") != str(owner) or source is None or type(liked) is not bool
                or (request.get("owned_copy") is not None and (copy is None or copy[0] != owner))):
            raise WebError("Некорректная запись для «Моей музыки ВК».")
        key = self.music_key(owner)
        target = copy if not liked and copy else source
        params = {"owner_id": str(target[0]), "audio_id": str(target[1]), "access_token": key}
        if not liked and copy:
            data = self.api("audio.delete", params)
            return {"liked": False, "removed": deleted_audio(data, owner, copy)}

        identity = f"{source[0]}_{source[1]}"
        data = self.api("audio.getById", {"audios": identity, "access_token": key})
        rows = data.get("items") if isinstance(data, dict) else data
        item = find_track_row(rows, source) if isinstance(rows, list) else None
        current = audio_liked(item)
        if current is liked:
            return {"liked": liked}
        if not liked:
            if current is not True:
                raise WebError("ВК не подтвердил, что запись есть в «Моей музыке». Обнови список.")
            if access_key := audio_parameter(item, "access_key", 24):
                params["access_key"] = access_key
            data = self.api("audio.delete", params)
            return {"liked": False, "removed": deleted_audio(data, owner, source if source[0] == owner else None)}

        if source[0] == owner:
            data = self.api("audio.restore", params)
            if not (positive_id(data) == 1 or find_track_row([data], source) is not None):
                raise WebError("ВК не подтвердил восстановление записи.")
            return {"liked": True, "owned_copy": identity}
        if item is None:
            raise WebError("ВК не нашёл запись для добавления в «Мою музыку».")
        for field, index in (("access_key", 24), ("track_code", 20)):
            if value := audio_parameter(item, field, index):
                params[field] = value
        data = self.api("audio.add", params)
        if isinstance(data, dict):
            items = data.get("items")
            data = (items[0].get("new_audio_id") if isinstance(items, list) and len(items) == 1
                    and isinstance(items[0], dict) else None)
        added = positive_id(data)
        if added is None:
            raise WebError("ВК вернул неожиданный ответ после добавления. Обнови «Мою музыку».")
        return {"liked": True, "owned_copy": f"{owner}_{added}"}

    def set_dislike(self, owner, request):
        source = audio_identity(f'{request["owner"]}_{request["id"]}')
        disliked = request.get("disliked")
        if owner <= 0 or request.get("account") != str(owner) or source is None or type(disliked) is not bool:
            raise WebError("Некорректная запись для дизлайка ВК.")
        key = self.music_key(owner)
        method = "audio.addDislike" if disliked else "audio.removeDislike"
        identity = f"{source[0]}_{source[1]}"
        candidates = [
            {"audio_ids": identity, "access_token": key},
            {"audio_owner_id": str(source[0]), "audio_id": str(source[1]), "access_token": key},
            {"owner_id": str(source[0]), "audio_id": str(source[1]), "access_token": key},
            {"audio_id": identity, "access_token": key},
        ]
        last_error = None
        for params in candidates:
            try:
                data = self.api(method, params)
            except InvalidParams as error:
                last_error = error
                continue
            if data in (1, True) or isinstance(data, (dict, list)):
                return {"disliked": disliked}
            raise WebError("ВК не подтвердил изменение дизлайка.")
        raise last_error or WebError("ВК не подтвердил изменение дизлайка.")

    def _post_reload_rows(self, owner, action, field, value):
        response = self.request("POST", SITE + "/al_audio.php",
                                data={"act": action, "al": "1", field: value},
                                headers={"Origin": SITE, "Referer": f"{SITE}/audios{owner}"})
        try:
            payload = decode_json(response.text)["payload"]
            status = payload[0]
            if status in (3, 4):
                return status, None
            if status != 0:
                raise WebError("ВК отказал в доступе к потоку этой записи.")
            rows = payload[1][0]
            if not isinstance(rows, list):
                raise TypeError
            return 0, rows
        except (ValueError, KeyError, TypeError, IndexError):
            raise WebError("ВК вернул неожиданный ответ при запросе потока.") from None

    def reload_rows(self, owner, action, field, value):
        status, rows = self._post_reload_rows(owner, action, field, value)
        if status == 0:
            return rows
        # al_audio.php returns status 3/4 on stale remixsid, IP/VPN changes, or
        # site redirects. Verify and refresh website cookies via music_key()
        # before concluding the session is expired.
        previous_key = getattr(self, "_request_music_key", None)
        self._request_music_key = None
        try:
            self._request_music_key = self.music_key(owner)
        except SessionExpired:
            raise
        except WebError:
            self._request_music_key = previous_key
            raise WebError("ВК временно отклонил запрос потока. Попробуй ещё раз.") from None
        status, rows = self._post_reload_rows(owner, action, field, value)
        if status == 0:
            return rows
        raise WebError("ВК отказал в доступе к потоку этой записи.")

    def resolve_track(self, owner, wanted, details=None):
        def candidate(row):
            urls = stream_urls(row)
            if details is not None and row is not None:
                for track in track_items([row]):
                    details.update({key: value for key, value in track.items()
                                    if key not in ("artwork", "subtitle") or key not in details})
            return urls

        identity = f"{wanted[0]}_{wanted[1]}"
        row = None
        first_error = None
        try:
            rows = self.reload_rows(owner, "reload_audios", "audio_ids", identity + "_")
            row = find_track_row(rows, wanted)
            urls = candidate(row)
            if urls:
                return urls
        except (SessionExpired, TrackRestricted):
            raise
        except WebError as error:
            first_error = error
        hashes = track_hashes(row)
        if hashes:
            try:
                rows = self.reload_rows(owner, "reload_audio", "ids", identity + "_" + "_".join(hashes))
                urls = candidate(find_track_row(rows, wanted))
                if urls:
                    return urls
            except (SessionExpired, TrackRestricted):
                raise
            except WebError as error:
                first_error = first_error or error
        try:
            key = self.music_key(owner)
            reply = self.api("audio.getById", {"audios": identity, "access_token": key})
            rows = reply.get("items", []) if isinstance(reply, dict) else reply
            if not isinstance(rows, list):
                raise WebError("ВК вернул неожиданные данные о записи.")
        except SessionExpired:
            raise
        except WebError:
            if first_error:
                raise first_error from None
            raise
        urls = candidate(find_track_row(rows, wanted))
        if urls:
            return urls
        raise WebError("ВК не предоставил совместимый аудиопоток для этой записи.")


def track_lyrics(data):
    if not isinstance(data, dict):
        return None
    lyrics = data.get("lyrics") or data
    if not isinstance(lyrics, dict):
        return None
    lines = []
    for cue in lyrics.get("timestamps") or []:
        if not isinstance(cue, dict) or not isinstance(cue.get("line"), str):
            continue
        begin, end = cue.get("begin"), cue.get("end")
        if type(begin) is int and begin >= 0:
            lines.append({"text": html.unescape(cue["line"]), "start_ms": begin,
                          "end_ms": end if type(end) is int and end > begin else None})
    if not any(line["text"].strip() for line in lines):
        raw = lyrics.get("text")
        raw = raw if isinstance(raw, list) else raw.splitlines() if isinstance(raw, str) else []
        lines = [{"text": html.unescape(line)} for line in raw if isinstance(line, str)]
    return {"source": "ВК", "lines": lines} if any(line["text"].strip() for line in lines) else None


def audio_rows(data, limit):
    rows = data.get("items") if isinstance(data, dict) else None
    if not isinstance(rows, list) or len(rows) > limit:
        raise WebError("ВК вернул список треков в неожиданном формате.")
    return rows


def page_offset(request):
    offset = request.get("offset")
    if type(offset) is not int or not 0 <= offset < 2**31:
        raise WebError("Некорректная позиция в списке ВК.")
    return offset


def paged_rows(data, offset, limit):
    rows = audio_rows(data, limit)
    total = data.get("count")
    if type(total) is not int or not 0 <= total < 2**32:
        total = None
    end = offset + len(rows)
    has_more = bool(rows) and (end < total if total is not None else len(rows) == limit)
    return rows, end if has_more else None, total


def track_page(data, offset, *, in_library=False):
    rows, next_offset, total = paged_rows(data, offset, LIBRARY_PAGE_SIZE)
    return {"tracks": track_items(rows, in_library=in_library), "next_offset": next_offset, "total": total}


def clean_text(value, limit):
    if isinstance(value, str):
        return html.unescape(value).strip()[:limit] or None
    return None


def valid_reference(value):
    return isinstance(value, str) and re.fullmatch(r"[a-zA-Z0-9_-]{1,256}", value) is not None


def artwork_urls(fields):
    seen = set()
    for field in fields:
        url = media_url(html.unescape(field), ARTWORK_DOMAINS) if isinstance(field, str) and len(field) <= 8192 else None
        if url and url not in seen:
            seen.add(url)
            yield url


def first_artwork(fields):
    return next(artwork_urls(fields), None)


def playlist_items(rows):
    playlists = []
    for row in rows:
        if not isinstance(row, dict):
            continue
        identity = audio_identity(f'{row.get("owner_id")}_{row.get("id")}')
        title = clean_text(row.get("title"), 500)
        if not identity or not title:
            continue
        playlist = {"owner": str(identity[0]), "id": str(identity[1]), "title": title}
        for field in ("description", "subtitle"):
            if value := clean_text(row.get(field), 3000):
                playlist[field] = value
        for field in ("count", "year"):
            value = row.get(field)
            if type(value) is int and 0 <= value < 2**32:
                playlist[field] = value
        if valid_reference(row.get("access_key")):
            playlist["access_key"] = row["access_key"]
        if row.get("type") == "album":
            playlist["kind"] = "album"
        photo = row.get("photo") or row.get("thumb")
        if isinstance(photo, dict) and (url := first_artwork(photo.get(f"photo_{size}") for size in THUMB_SIZES)):
            playlist["artwork"] = url
        playlists.append(playlist)
    return playlists


def artist_item(row):
    if not isinstance(row, dict):
        return None
    artist_id, name = row.get("id"), clean_text(row.get("name"), 500)
    if not name or not valid_reference(artist_id):
        return None
    artist = {"id": artist_id, "name": name}
    photo = row.get("photo")
    if isinstance(photo, list) and (url := first_artwork(p.get("url") for p in reversed(photo) if isinstance(p, dict))):
        artist["artwork"] = url
    return artist


def audio_identity(raw):
    if not isinstance(raw, str) or not re.fullmatch(r"-?[0-9]{1,19}_[0-9]{1,19}", raw):
        return None
    owner, track = map(int, raw.split("_"))
    if owner != 0 and -(2**63) <= owner < 2**63 and 0 < track < 2**63:
        return owner, track
    return None


def positive_id(raw):
    if isinstance(raw, str) and re.fullmatch(r"[0-9]{1,19}", raw):
        raw = int(raw)
    return raw if type(raw) is int and 0 < raw < 2**63 else None


def deleted_audio(data, owner, owned):
    if owned and positive_id(data) == 1:
        return [f"{owned[0]}_{owned[1]}"]
    values = data.get("audio_ids") if isinstance(data, dict) else None
    if isinstance(values, list) and 1 <= len(values) <= 100:
        keys = [audio_identity(value) for value in values]
        if all(key and key[0] == owner for key in keys) and (owned is None or owned in keys):
            return list(dict.fromkeys(f"{uid}_{aid}" for uid, aid in keys))
    raise WebError("ВК не подтвердил удаление записи. Обнови «Мою музыку».")


def audio_parameter(row, field, index):
    value = row.get(field) if isinstance(row, dict) else (
        row[index] if isinstance(row, list) and len(row) > index else None)
    return value if isinstance(value, str) and re.fullmatch(r"[!-~]{1,4096}", value) else None


def audio_liked(row):
    if isinstance(row, dict) and type(row.get("like")) is bool:
        return row["like"]
    extra = row.get("extra") if isinstance(row, dict) else (
        row[12] if isinstance(row, list) and len(row) > 12 else None)
    if isinstance(extra, str) and len(extra) <= 65536:
        try:
            extra = json.loads(extra)
        except ValueError:
            return None
    return extra["like"] if isinstance(extra, dict) and type(extra.get("like")) is bool else None


def track_items(rows, *, in_library=False):
    tracks = []
    for row in rows:
        try:
            if isinstance(row, dict):
                track_id, owner = int(row["id"]), int(row["owner_id"])
                title, artist, duration = row["title"], row["artist"], int(row["duration"])
            elif isinstance(row, list) and len(row) >= 6:
                track_id, owner = int(row[0]), int(row[1])
                title, artist, duration = row[3], row[4], int(row[5])
            else:
                continue
        except (KeyError, ValueError, TypeError):
            continue
        if (0 < track_id < 2**63 and -(2**63) <= owner < 2**63 and owner != 0
                and 0 <= duration < 2**32 and isinstance(title, str) and isinstance(artist, str)):
            if isinstance(row, dict):
                subtitle = row.get("subtitle") or row.get("subTitle")
            else:
                subtitle = row[16] if len(row) > 16 else None
            track = {"owner": str(owner), "id": str(track_id), "title": html.unescape(title),
                     "artist": html.unescape(artist), "seconds": duration}
            liked = True if in_library else audio_liked(row)
            if liked is not None:
                track["vk_liked"] = liked
            release = audio_parameter(row, "release_audio_id", 26)
            if key := audio_identity(release):
                track["release_id"] = f"{key[0]}_{key[1]}"
            if isinstance(subtitle, str) and 0 < len(subtitle) <= 500 and subtitle.strip():
                track["subtitle"] = html.unescape(subtitle).strip()
            covers = track_covers(row)
            if covers:
                track["artwork"] = covers[0]
                if len(covers) > 1:
                    track["artwork_alternates"] = covers[1:]
            if isinstance(row, dict):
                album = row.get("album")
                if isinstance(album, dict):
                    releases = playlist_items([{**album, "type": "album"}])
                    if releases:
                        track["album"] = releases[0]
                artists = {}
                for field in ("main_artists", "featured_artists"):
                    if isinstance(row.get(field), list):
                        for item in row[field]:
                            if artist := artist_item(item):
                                artists.setdefault(artist["id"], artist)
                if artists:
                    track["artists"] = list(artists.values())
            tracks.append(track)
    return tracks


def track_covers(row):
    fields = []
    if isinstance(row, list):
        if len(row) > 14 and isinstance(row[14], str):
            fields = reversed(row[14].split(",", 2)[:2])
    else:
        fields = [row.get("cover_url"), row.get("coverUrl")]
        album = row.get("album")
        thumbs = (album.get("thumb") if isinstance(album, dict) else None, row.get("thumb"))
        thumb_fields = [thumb for thumb in thumbs if isinstance(thumb, dict)]
        fields.extend(
            thumb.get(f"photo_{size}")
            for size in sorted(THUMB_SIZES, reverse=True)
            for thumb in thumb_fields
        )
    return list(islice(artwork_urls(fields), 3))


def find_track_row(rows, wanted):
    for row in rows:
        try:
            if isinstance(row, list) and len(row) >= 6:
                key = int(row[1]), int(row[0])
            elif isinstance(row, dict):
                key = int(row["owner_id"]), int(row["id"])
            else:
                continue
        except (TypeError, ValueError, KeyError):
            continue
        if key == wanted:
            return row
    return None


def track_hashes(row):
    if isinstance(row, list) and len(row) > 13 and isinstance(row[13], str):
        hashes = row[13].split("/")
        pair = (hashes[2], hashes[5]) if len(hashes) > 5 else ()
    elif isinstance(row, dict):
        pair = row.get("actionHash"), row.get("urlHash")
    else:
        return ()
    return pair if all(isinstance(h, str) and re.fullmatch(r"[A-Za-z0-9_-]{1,512}", h) for h in pair) else ()


def stream_urls(row):
    if isinstance(row, list):
        restriction = row[21] if len(row) > 21 else 0
        flags = row[10] if len(row) > 10 else 0
        if (type(restriction) is int and restriction != 0) or (type(flags) is int and flags & 4):
            raise TrackRestricted("ВК ограничил воспроизведение этой записи.")
        extra, original = row[12] if len(row) > 12 else {}, row[2]
    elif isinstance(row, dict):
        if any(isinstance(row.get(field), int) and row[field] != 0 for field in
               ("content_restricted", "restrictionStatus", "dmca_blocked", "isClaimed", "unavailable")):
            raise TrackRestricted("ВК ограничил воспроизведение этой записи.")
        extra = row if "audio_streams" in row else row.get("extra", {})
        original = row.get("url")
    else:
        return []
    if isinstance(extra, str) and len(extra) <= 65536:
        try:
            extra = json.loads(extra)
        except ValueError:
            extra = None
    entries = extra.get("audio_streams") if isinstance(extra, dict) else None
    urls = []
    if isinstance(entries, list):
        entries = [item for item in entries if isinstance(item, dict)]
        entries.sort(key=lambda item: 0 if item.get("type") == "flac" else 1 if item.get("type") == "mp3" else 2)
        for item in entries:
            for field in ("url", "fallback_url"):
                url = media_url(item.get(field))
                if url and url not in urls:
                    urls.append(url)
    url = media_url(original)
    if url and url not in urls:
        urls.append(url)
    return urls[:3]


def parse_mix_categories(raw_categories):
    if not isinstance(raw_categories, list):
        return []
    categories = []
    for category in raw_categories:
        if not isinstance(category, dict):
            continue
        cat_id = str(category.get("id") or "").strip()
        title = (category.get("title") or "").strip()
        if not cat_id or not title:
            continue
        options = []
        for option in category.get("options") or []:
            if not isinstance(option, dict):
                continue
            opt_id = str(option.get("id") or "").strip()
            opt_title = (option.get("title") or "").strip()
            if opt_id and opt_title:
                options.append({
                    "id": opt_id,
                    "title": opt_title,
                    "selected": bool(option.get("selected")),
                })
        if options:
            cat_type = str(category.get("type") or "").lower()
            categories.append({
                "id": cat_id,
                "title": title,
                "multi": "multi" in cat_type,
                "options": options,
            })
    return categories


def parse_mix_options(raw_options):
    if not isinstance(raw_options, dict):
        return {}
    cleaned = {}
    for cat_id, values in raw_options.items():
        if not isinstance(cat_id, str) or not valid_reference(cat_id) or not isinstance(values, list):
            continue
        opts = [
            value for value in values
            if isinstance(value, str) and valid_reference(value)
        ]
        if opts:
            cleaned[cat_id] = opts
    return cleaned


def main():
    try:
        request = receive()
        website = Website()
        if request["action"] == "authenticate_qr":
            website.qr_login()
        else:
            website.music(request)
    except SessionExpired:
        send("expired")
    except MusicKeyRejected:
        send("music_key_rejected")
    except ImportError:
        send("error", message="Адаптер QR не установлен. Обнови окружение по README.")
    except WebError as error:
        send("error", message=str(error))
    except Exception:
        # Never echo third-party exceptions: they may contain cookies or URLs.
        send("error", message="Не удалось выполнить запрос к сайту ВК. Проверь сеть и повтори.")


if __name__ == "__main__":
    main()
