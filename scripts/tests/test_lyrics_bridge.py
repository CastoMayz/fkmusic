import importlib.util
import json
import sys
import unittest
from pathlib import Path
from types import SimpleNamespace
from unittest.mock import patch
from urllib.error import HTTPError

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import lyrics_bridge
import vk_web_bridge
import youtube_bridge


class LyricsTest(unittest.TestCase):
    def test_vk_uses_timestamps_and_keeps_plain_text_when_missing(self):
        self.assertEqual(
            vk_web_bridge.track_lyrics({"lyrics": {
                "timestamps": [{"begin": 1000, "end": 2500, "line": "First &amp; second"}],
                "text": ["First & second"],
            }})["lines"],
            [{"text": "First & second", "start_ms": 1000, "end_ms": 2500}],
        )
        self.assertEqual(
            vk_web_bridge.track_lyrics({"lyrics": {"text": ["First", "", "Second"]}})["lines"],
            [{"text": "First"}, {"text": ""}, {"text": "Second"}],
        )

    def test_genius_parses_only_lyrics_from_the_matching_song(self):
        wrong = {"title": "Signal", "artist_names": "Other", "url": "https://genius.com/Wrong-lyrics"}
        right = {"title": "Signal", "artist_names": "Artist & Guest", "primary_artist": {"name": "Artist"},
                 "url": "https://genius.com/Right-lyrics"}
        search = {"response": {"sections": [{"hits": [{"result": wrong}, {"result": right}]}]}}
        html = '<h1>Title</h1><div data-lyrics-container="true">First<br><a>Second &amp; third</a></div>'
        with patch.object(lyrics_bridge, "fetch", side_effect=["[]", json.dumps(search), html]) as fetch:
            result = lyrics_bridge.lookup("Signal", "Artist", 120)
        self.assertEqual(fetch.call_args.args[0], right["url"])
        self.assertEqual(result["lyrics"]["lines"], [{"text": "First"}, {"text": "Second & third"}])

    def test_lrclib_prefers_matching_timed_recording_before_genius(self):
        track = {
            "trackName": "Signal", "artistName": "Artist", "duration": 120,
            "syncedLyrics": "[00:02.30][00:12.300]First\n[00:04.2]Second",
        }
        data = json.dumps([{**track, "duration": 180, "syncedLyrics": "[00:03.4]Wrong"}, track])
        with patch.object(lyrics_bridge, "fetch", return_value=data) as fetch:
            lyrics = lyrics_bridge.lookup("Signal", "Artist", 120, timed_only=True)["lyrics"]
        fetch.assert_called_once()
        self.assertEqual(lyrics["source"], "LRCLIB")
        self.assertEqual([line["start_ms"] for line in lyrics["lines"]], [2300, 4200, 12300])

    def test_blocked_genius_keeps_plain_lrclib_when_native_text_is_missing(self):
        data = json.dumps([{"trackName": "Signal", "artistName": "Artist", "duration": 120,
                            "plainLyrics": "First\nSecond"}])
        blocked = HTTPError("https://genius.com", 403, "Forbidden", {}, None)
        self.addCleanup(blocked.close)
        with patch.object(lyrics_bridge, "fetch", side_effect=[data, blocked]):
            lyrics = lyrics_bridge.lookup("Signal", "Artist", 120)["lyrics"]
        self.assertEqual(lyrics["source"], "LRCLIB")
        with patch.object(lyrics_bridge, "fetch", return_value=data) as fetch:
            self.assertEqual(lyrics_bridge.lookup("Signal", "Artist", 120, timed_only=True), {})
        fetch.assert_called_once()

    def test_blocked_genius_without_lrclib_match_does_not_report_error(self):
        blocked = HTTPError("https://genius.com", 403, "Forbidden", {}, None)
        self.addCleanup(blocked.close)
        with patch.object(lyrics_bridge, "fetch", side_effect=["[]", blocked]):
            result = lyrics_bridge.lookup("Signal", "Artist", 120)
        self.assertIsNone(result["lyrics"])
        self.assertFalse(result["error"])
        with patch.object(lyrics_bridge, "fetch", side_effect=[OSError("offline"), blocked]):
            failed = lyrics_bridge.lookup("Signal", "Artist", 120)
        self.assertTrue(failed["error"])

    @unittest.skipUnless(importlib.util.find_spec("ytmusicapi"), "requires the YouTube adapter environment")
    def test_youtube_keeps_the_native_credit_and_timestamps(self):
        line = SimpleNamespace(text="First", start_time=1000, end_time=2000)
        api = SimpleNamespace(
            get_watch_playlist=lambda **_: {"lyrics": "reference"},
            get_lyrics=lambda _, timestamps: {
                "lyrics": [line], "hasTimestamps": timestamps, "source": "Source: LyricFind"
            },
        )
        self.assertEqual(youtube_bridge.lyrics(api, "5NV6Rdv1a3I"), {
            "source": "YouTube Music · LyricFind",
            "lines": [{"text": "First", "start_ms": 1000, "end_ms": 2000}],
        })


if __name__ == "__main__":
    unittest.main()
