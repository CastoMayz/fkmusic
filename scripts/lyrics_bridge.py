"""Look up a track by artist and title, without sending account credentials."""
import json
import re
import sys
import unicodedata
from html.parser import HTMLParser
from urllib.error import URLError
from urllib.parse import urlencode, urlsplit
from urllib.request import HTTPRedirectHandler, Request, build_opener

MAX_RESPONSE = 2 * 1024 * 1024
LRC_TIME = re.compile(r"\[(\d{1,3}):(\d{2})(?:\.(\d{1,3}))?\]")


class NoRedirect(HTTPRedirectHandler):
    def redirect_request(self, req, fp, code, msg, headers, newurl):
        return None


def fetch(url, params=None, *, browser=False):
    if params:
        url += "?" + urlencode(params)
    try:
        from curl_cffi import requests
        from curl_cffi.requests.exceptions import RequestException
    except ImportError:
        pass
    else:
        kwargs = {"allow_redirects": False, "timeout": 5}
        if browser:
            kwargs["impersonate"] = "chrome136"
        else:
            kwargs["headers"] = {"User-Agent": "fkmusic/0.2 (desktop music player)"}
        try:
            response = requests.get(url, **kwargs)
        except RequestException as error:
            raise OSError("Network request failed") from error
        if not 200 <= response.status_code < 300:
            raise OSError(f"HTTP {response.status_code}")
        data = response.content
        if len(data) > MAX_RESPONSE:
            raise ValueError("Response too large")
        return data.decode("utf-8")
    request = Request(url, headers={"User-Agent": "fkmusic/0.2 (desktop music player)"})
    with build_opener(NoRedirect).open(request, timeout=4) as response:
        data = response.read(MAX_RESPONSE + 1)
    if len(data) > MAX_RESPONSE:
        raise ValueError("Response too large")
    return data.decode("utf-8")


def normalized(value):
    value = unicodedata.normalize("NFKC", value).casefold().replace("ё", "е")
    return "".join(char for char in value if char.isalnum())


def matches(title, artist, other_title, other_artist):
    return bool(title and artist and title == normalized(other_title) and artist == normalized(other_artist))


class GeniusLyrics(HTMLParser):
    def __init__(self):
        super().__init__()
        self.div_depth = 0
        self.lyrics_depth = None
        self.parts = []

    def handle_starttag(self, tag, attrs):
        if tag == "div":
            self.div_depth += 1
            if dict(attrs).get("data-lyrics-container") == "true" and self.lyrics_depth is None:
                self.lyrics_depth = self.div_depth
        elif tag == "br" and self.lyrics_depth is not None:
            self.parts.append("\n")

    def handle_endtag(self, tag):
        if tag == "div":
            if self.lyrics_depth == self.div_depth:
                self.parts.append("\n")
                self.lyrics_depth = None
            self.div_depth -= 1

    def handle_data(self, data):
        if self.lyrics_depth is not None:
            self.parts.append(data)


def plain_lines(raw):
    return [{"text": line.strip()} for line in raw.strip().splitlines()]


def genius(title, artist):
    data = json.loads(fetch("https://genius.com/api/search/song", {"q": f"{artist} {title}"}, browser=True))
    for section in data.get("response", {}).get("sections", []):
        for hit in section.get("hits", []):
            song = hit.get("result", {})
            credits = (song.get("artist_names"), (song.get("primary_artist") or {}).get("name"))
            if not any(matches(normalized(title), normalized(artist), song.get("title") or "", credit or "")
                       for credit in credits):
                continue
            url = urlsplit(song.get("url") or "")
            if url.scheme != "https" or url.netloc != "genius.com" or not url.path.endswith("-lyrics"):
                continue
            try:
                parser = GeniusLyrics()
                parser.feed(fetch(url.geturl(), browser=True))
                lines = plain_lines("".join(parser.parts))
            except (OSError, ValueError):
                lines = []
            return {"source": "Genius", "lines": lines, "url": url.geturl()}
    return {}


def lrc_lines(raw):
    lines = []
    for line in raw.splitlines():
        stamps = list(LRC_TIME.finditer(line))
        if not stamps or stamps[0].start() != 0:
            continue
        lyric = line[stamps[-1].end():].strip()
        for stamp in stamps:
            minutes, seconds, fraction = stamp.groups()
            if int(seconds) < 60:
                start = (int(minutes) * 60 + int(seconds)) * 1000 + int((fraction or "").ljust(3, "0"))
                lines.append({"text": lyric, "start_ms": start})
    return sorted(lines, key=lambda line: line["start_ms"])


def lrclib(title, artist, duration):
    data = json.loads(fetch("https://lrclib.net/api/search", {"track_name": title, "artist_name": artist}))
    name, performer = normalized(title), normalized(artist)
    best = None
    for track in data:
        if track.get("instrumental") or not matches(
            name, performer, track.get("trackName") or "", track.get("artistName") or ""
        ):
            continue
        length = track.get("duration")
        delta = abs(length - duration) if duration and isinstance(length, (int, float)) else 0
        if duration and (not length or delta > 2):
            continue
        lines = lrc_lines(track.get("syncedLyrics") or "") if duration else []
        synced = any(line["text"] for line in lines)
        if not synced:
            lines = plain_lines(track.get("plainLyrics") or "")
        score = (not synced, delta)
        if lines and (best is None or score < best[0]):
            best = (score, lines)
    return {"source": "LRCLIB", "lines": best[1]} if best else {}


def lookup(title, artist, duration, timed_only=False):
    if not normalized(title) or not normalized(artist):
        return {}
    try:
        fallback = lrclib(title, artist, duration)
    except (OSError, ValueError):
        fallback, lrclib_error = {}, True
    else:
        lrclib_error = False
    if any("start_ms" in line for line in fallback.get("lines", [])):
        return {"lyrics": fallback}
    if timed_only:
        return {}
    try:
        result = genius(title, artist)
    except (OSError, ValueError):
        return {"lyrics": fallback or None, "error": not fallback and lrclib_error}
    return {"lyrics": result if result.get("lines") else fallback or None,
            "url": result.get("url"), "error": not fallback and not result.get("lines") and lrclib_error}


if __name__ == "__main__":
    try:
        request = json.loads(sys.stdin.readline())
        result = lookup(request["title"], request["artist"], request["seconds"], request.get("timed_only", False))
    except (URLError, ValueError, TypeError, KeyError, AttributeError):
        result = {"error": True}
    print(json.dumps(result, ensure_ascii=False))
