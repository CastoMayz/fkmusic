import unittest
from types import SimpleNamespace
from unittest.mock import Mock, patch

from scripts.youtube_bridge import BridgeError, account, browser_headers, browser_login, create_client, dispatch, playlist, song_like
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
