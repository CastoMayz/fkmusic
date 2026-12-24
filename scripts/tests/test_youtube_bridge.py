import unittest
from types import SimpleNamespace
from unittest.mock import Mock, patch

from scripts.youtube_bridge import (
    BridgeError,
    account,
    add_youtube_session,
    browser_headers,
    browser_login,
    create_client,
    dispatch,
    playlist,
    song_dislike,
    song_like,
)
from scripts.youtube_login import music_origin, session_config


def browse_response(logged_in):
    return {
        "responseContext": {
            "serviceTrackingParams": [
                {"service": "GFEEDBACK", "params": [{"key": "logged_in", "value": logged_in}]}
            ]
        }
    }


class AccountTests(unittest.TestCase):
    def test_playback_session_is_secure_and_scoped_to_youtube(self):
        from http.cookiejar import CookieJar
        from urllib.request import Request

        jar = CookieJar()
        add_youtube_session(jar, "SID=abc=xyz; bad name=value; unsafe=one\r\ntwo")
        for url, expected in [
            ("https://www.youtube.com/watch", "SID=abc=xyz"),
            ("http://www.youtube.com/watch", None),
            ("https://media.googlevideo.com/", None),
            ("https://youtube.com.example.com/", None),
        ]:
            request = Request(url)
            jar.add_cookie_header(request)
            self.assertEqual(request.get_header("Cookie"), expected)


    def test_import_only_keeps_supported_headers_and_uses_fresh_authorization(self):
        raw = ('Cookie: __Secure-3PAPISID=test-value\nX-Goog-Visitor-Id: fixture\n'
               'X-Goog-AuthUser: 2\nAuthorization: stale\nOrigin: https://example.com')
        headers = browser_headers(raw)
        self.assertEqual(headers, {"cookie": "__Secure-3PAPISID=test-value",
                                  "x-goog-authuser": "2", "x-goog-visitor-id": "fixture"})
        client = create_client(headers)
        self.assertTrue(client.headers["authorization"].startswith("SAPISIDHASH "))
        self.assertEqual(client.headers["origin"], "https://music.youtube.com")
        for invalid in ("Cookie: test=only", raw + "\nX-Goog-AuthUser: invalid"):
            with self.assertRaises(BridgeError):
                browser_headers(invalid)

    def test_profile_is_used_when_available(self):
        api = Mock()
        api.get_account_info.return_value = {"accountName": "Test", "accountPhotoUrl": None}

        self.assertEqual(account(api), {"name": "Test", "artwork": None})
        api._send_request.assert_not_called()

    def test_missing_menu_profile_accepts_access_to_an_empty_library(self):
        api = Mock()
        api.get_account_info.side_effect = KeyError("activeAccountHeaderRenderer")
        api._send_request.return_value = browse_response("1")

        self.assertEqual(account(api), {"name": "YouTube Music", "artwork": None})
        api._send_request.assert_called_once_with("browse", {"browseId": "FEmusic_library_landing"})

    def test_guest_response_and_missing_login_signal_do_not_confirm_login(self):
        api = Mock()
        api.get_account_info.return_value = {}

        for response in (browse_response("0"), {}):
            with self.subTest(response=response), self.assertRaises(BridgeError):
                api._send_request.return_value = response
                account(api)

    def test_signed_out_signal_is_recognized_in_both_response_formats(self):
        self.assertIs(browser_login(browse_response("0")), False)
        self.assertIs(browser_login({"responseContext": {"mainAppWebResponseContext": {
            "loggedOut": True,
        }}}), False)

    def test_webview_credentials_use_the_current_music_origin_and_validate_fields(self):
        self.assertTrue(music_origin("https://music.youtube.com/library"))
        self.assertFalse(music_origin("https://music.youtube.com.example.org/"))
        self.assertFalse(music_origin("https://music.youtube.com@elsewhere.example/"))
        cookie = lambda key, value: SimpleNamespace(get_name=lambda: key, get_value=lambda: value)
        sid = cookie("__Secure-3PAPISID", "test-value")
        session = session_config([sid, cookie("ignored", "value\r\nInjected: value")],
                                 {"account": "2", "visitor": "visitor_ab%3D", "page_id": "1234"},
                                 "WebKit fixture")
        self.assertEqual(session["cookie"], "__Secure-3PAPISID=test-value")
        self.assertEqual(session["x-goog-authuser"], "2")
        self.assertEqual(session["youtube-page-id"], "1234")
        self.assertIsNone(session_config([], {}, "WebKit fixture"))
        client = create_client(session)
        self.assertTrue(client.headers["authorization"].startswith("SAPISIDHASH "))
        self.assertEqual(client.context["context"]["client"]["visitorData"], "visitor_ab%3D")
        self.assertEqual(client.context["context"]["user"]["onBehalfOfUser"], "1234")

    def test_guest_feed_rechecks_account_before_expiring_the_session(self):
        headers = {"cookie": "__Secure-3PAPISID=test-value", "x-goog-visitor-id": "fixture"}
        with patch("ytmusicapi.YTMusic._send_request",
                   side_effect=[browse_response("0"), browse_response("1")]) as send:
            with self.assertRaisesRegex(BridgeError, "временно"):
                create_client(headers)._send_request("browse", {})
            self.assertEqual(send.call_args.args, ("account/account_menu", {}))
        with patch("ytmusicapi.YTMusic._send_request",
                   side_effect=[browse_response("0"), browse_response("0")]):
            with self.assertRaisesRegex(BridgeError, "ещё раз"):
                create_client(headers)._send_request("browse", {})

    def test_http_401_rechecks_account_before_expiring_the_session(self):
        from ytmusicapi.exceptions import YTMusicServerError

        headers = {"cookie": "__Secure-3PAPISID=test-value", "x-goog-visitor-id": "fixture"}
        unauthorized = YTMusicServerError("Server returned HTTP 401: Unauthorized.\nInvalid")
        with patch("ytmusicapi.YTMusic._send_request",
                   side_effect=[unauthorized, browse_response("1")]) as send:
            with self.assertRaisesRegex(BridgeError, "временно"):
                create_client(headers)._send_request("browse", {})
            self.assertEqual(send.call_args.args, ("account/account_menu", {}))
        with patch("ytmusicapi.YTMusic._send_request",
                   side_effect=[unauthorized, unauthorized]):
            with self.assertRaisesRegex(BridgeError, "ещё раз"):
                create_client(headers)._send_request("browse", {})


class CollectionTests(unittest.TestCase):
    def test_only_owned_library_playlists_are_editable(self):
        item = {"playlistId": "PLfixture", "title": "Fixture", "owned": True}
        self.assertFalse(playlist(item)["editable"])
        self.assertFalse(playlist({**item, "owned": False}, personal=True)["editable"])
        self.assertTrue(playlist(item, personal=True)["editable"])

    @patch("scripts.youtube_bridge.create_client")
    def test_creates_private_playlist_and_adds_track_to_selected_playlist(self, client):
        api = client.return_value
        api.create_playlist.return_value = "PLfixture"
        api.add_playlist_items.return_value = {"status": "STATUS_SUCCEEDED"}
        self.assertIs(dispatch({"action": "create_playlist", "title": "  Fixture "}), True)
        api.create_playlist.assert_called_once_with("Fixture", "", privacy_status="PRIVATE")
        request = {"action": "add_to_playlist", "playlist": "PLfixture", "id": "iJqfyf0tQ0E"}
        self.assertIs(dispatch(request), True)
        api.add_playlist_items.assert_called_once_with("PLfixture", ["iJqfyf0tQ0E"], duplicates=True)
        with self.assertRaises(BridgeError):
            dispatch({**request, "playlist": "LM"})

    @patch("scripts.youtube_bridge.create_client")
    def test_removes_tracks_renames_and_deletes_youtube_playlists(self, client):
        api = client.return_value
        api.remove_playlist_items.return_value = "STATUS_SUCCEEDED"
        api.edit_playlist.return_value = "STATUS_SUCCEEDED"
        api.delete_playlist.return_value = "STATUS_SUCCEEDED"

        self.assertIs(dispatch({
            "action": "remove_from_playlist",
            "playlist": "PLfixture",
            "id": "iJqfyf0tQ0E",
            "item_id": "set-video-1",
        }), True)
        api.remove_playlist_items.assert_called_once_with(
            "PLfixture", [{"videoId": "iJqfyf0tQ0E", "setVideoId": "set-video-1"}]
        )

        api.remove_playlist_items.reset_mock()
        api.get_playlist.return_value = {
            "tracks": [{"videoId": "iJqfyf0tQ0E", "setVideoId": "set-video-2"}]
        }
        self.assertIs(dispatch({
            "action": "remove_from_playlist",
            "playlist": "PLfixture",
            "id": "iJqfyf0tQ0E",
        }), True)
        api.remove_playlist_items.assert_called_once_with(
            "PLfixture", [{"videoId": "iJqfyf0tQ0E", "setVideoId": "set-video-2"}]
        )

        self.assertIs(dispatch({
            "action": "rename_playlist", "playlist": "PLfixture", "title": "  Renamed  "
        }), True)
        api.edit_playlist.assert_called_once_with("PLfixture", title="Renamed")

        self.assertIs(dispatch({"action": "delete_playlist", "playlist": "PLfixture"}), True)
        api.delete_playlist.assert_called_once_with("PLfixture")

        for action in ("remove_from_playlist", "rename_playlist", "delete_playlist"):
            with self.assertRaises(BridgeError):
                dispatch({"action": action, "playlist": "LM", "id": "iJqfyf0tQ0E", "title": "X"})

    def test_toggle_uses_the_requested_tracks_current_rating(self):
        api = Mock()
        video = "iJqfyf0tQ0E"
        api.get_watch_playlist.return_value = {"tracks": [
            {"videoId": "5NV6Rdv1a3I", "likeStatus": "INDIFFERENT"},
            {"videoId": video, "likeStatus": "LIKE"},
        ]}
        api.rate_song.return_value = {}
        self.assertIs(song_like(api, video, False), True)
        api.rate_song.assert_not_called()
        self.assertIs(song_like(api, video, True), False)
        api.rate_song.assert_called_once_with(video, "INDIFFERENT")
        api.get_liked_songs.return_value = {"tracks": None}
        with self.assertRaises(BridgeError):
            song_like(api, "abcdefghijk", True)

    def test_toggle_can_find_a_like_missing_from_watch_metadata(self):
        api = Mock()
        video = "iJqfyf0tQ0E"
        api.get_watch_playlist.return_value = {"tracks": [{"videoId": video, "likeStatus": None}]}
        api.get_liked_songs.return_value = {"tracks": [{"videoId": video}]}
        api.rate_song.return_value = {}
        self.assertIs(song_like(api, video, True), False)
        api.rate_song.assert_called_once_with(video, "INDIFFERENT")

    def test_explicit_like_sets_rating_without_fetching_watch_playlist(self):
        api = Mock()
        video = "iJqfyf0tQ0E"
        api.rate_song.return_value = {}
        self.assertIs(song_like(api, video, False, liked=True), True)
        self.assertIs(song_like(api, video, False, liked=False), False)
        api.get_watch_playlist.assert_not_called()
        api.get_liked_songs.assert_not_called()
        self.assertEqual(
            [call.args for call in api.rate_song.call_args_list],
            [(video, "LIKE"), (video, "INDIFFERENT")],
        )

    def test_wave_settings_and_mood_wave_parse_watch_playlist_tracks(self):
        from youtube_bridge import wave, wave_settings

        api = Mock()
        api.get_mood_categories.return_value = {
            "Настроения и события": [
                {"title": "Грустная", "params": "mood_sad_params"},
                {"title": "Вечеринка", "params": "mood_party_params"},
            ],
        }
        settings = wave_settings(api)
        self.assertEqual(len(settings["categories"]), 1)
        self.assertEqual(settings["categories"][0]["options"][0]["title"], "Грустная")

        api.get_mood_playlists.return_value = [{"playlistId": "RDCLAK5uy_test123"}]
        api.get_watch_playlist.return_value = {
            "tracks": [
                {
                    "videoId": "I6OeAufKDBg",
                    "title": "logical",
                    "length": "3:52",
                    "thumbnail": [{"url": "https://i.ytimg.com/vi/I6OeAufKDBg/hq720.jpg"}],
                    "artists": [
                        {"name": "Olivia Rodrigo", "id": "UCE5XNpliPM-SmyFEp61tL_g"},
                        {"name": "Отметок \"Нравится\": 145 тыс.", "id": None},
                    ],
                }
            ]
        }
        tracks = wave(api, mood_params="mood_sad_params")
        self.assertEqual(len(tracks), 1)
        self.assertEqual(tracks[0]["seconds"], 232)
        self.assertEqual(tracks[0]["artist"], "Olivia Rodrigo")
        self.assertEqual(tracks[0]["artwork"], "https://i.ytimg.com/vi/I6OeAufKDBg/hq720.jpg")

    def test_song_dislike_sets_dislike_and_indifferent_ratings(self):
        api = Mock()
        video = "iJqfyf0tQ0E"
        api.rate_song.return_value = {}
        self.assertIs(song_dislike(api, video, True), True)
        self.assertIs(song_dislike(api, video, False), False)
        self.assertEqual(
            [call.args for call in api.rate_song.call_args_list],
            [(video, "DISLIKE"), (video, "INDIFFERENT")],
        )

    def test_wave_filters_snippet_markers_only_on_word_boundaries(self):
        from youtube_bridge import wave

        api = Mock()
        api.get_watch_playlist.return_value = {
            "tracks": [
                {"videoId": "aaaaaaaaaaa", "title": "Intro (Snippet)", "length": "0:35"},
                {"videoId": "bbbbbbbbbbb", "title": "Сниппет альбома", "length": "0:40"},
                {"videoId": "ccccccccccc", "title": "Новый снипет", "length": "0:42"},
                {"videoId": "ddddddddddd", "title": "Sniper", "length": "3:12"},
            ]
        }
        tracks = wave(api, seed="eeeeeee1234")
        self.assertEqual([tr["id"] for tr in tracks], ["ddddddddddd"])
