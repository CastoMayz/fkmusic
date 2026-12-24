import json
import sys
import unittest
from unittest.mock import Mock, patch
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import soundcloud_bridge as sc
import soundcloud_login as sc_login


class NetworkErrorTest(unittest.TestCase):
    def test_timeout_and_connection_errors_hide_transport_details(self):
        client = sc.HttpClient()
        for code, expected in [(28, "не ответил вовремя"), (7, "Проверь соединение")]:
            error = Exception("curl: private details")
            error.code = code
            client._session = Mock()
            client._session.request.side_effect = error
            with self.assertRaisesRegex(sc.BridgeError, expected) as caught:
                client.request("GET", sc.WEB_BASE)
            self.assertNotIn("private", str(caught.exception))

    def test_urlopen_timeout_matches_curl_timeout(self):
        client = sc.HttpClient()
        client._session = None
        with patch.object(sc, "urlopen", side_effect=sc.URLError(TimeoutError())):
            with self.assertRaisesRegex(sc.BridgeError, "не ответил вовремя"):
                client.request("GET", sc.WEB_BASE)


class FakeHttp:
    def __init__(self, routes):
        self.routes = routes
        self.calls = []

    def request(self, method, url, params=None, headers=None, json_body=None, timeout=15):
        self.calls.append((method, url, params or {}, headers or {}, json_body))
        handler = self.routes[(method, url)]
        if callable(handler):
            status, payload = handler(params or {}, headers or {}, json_body)
        else:
            status, payload = handler
        if isinstance(payload, (dict, list)):
            body = json.dumps(payload).encode("utf-8")
        elif isinstance(payload, str):
            body = payload.encode("utf-8")
        else:
            body = payload
        return sc.HttpResponse(status, body)


def sample_track(track_id=101, title="Night Drive", policy="ALLOW", transcodings=None):
    if transcodings is None:
        transcodings = [
            {
                "url": f"https://api-v2.soundcloud.com/media/soundcloud:tracks:{track_id}/aac/stream/hls",
                "snipped": False,
                "quality": "sq",
                "format": {"protocol": "hls", "mime_type": 'audio/mp4; codecs="mp4a.40.2"'},
            }
        ]
    return {
        "id": track_id,
        "title": title,
        "duration": 185400,
        "policy": policy,
        "artwork_url": "https://i1.sndcdn.com/artworks-abc-large.jpg",
        "track_authorization": "auth-xyz",
        "user": {
            "id": 777,
            "username": "Synth Artist",
            "avatar_url": "https://i1.sndcdn.com/avatars-777-large.jpg",
        },
        "media": {"transcodings": transcodings},
    }


class SoundCloudBridgeTests(unittest.TestCase):
    def test_filters_drm_and_go_plus_snipped_tracks(self):
        playable = sample_track(1, "Playable")
        go_plus_policy = sample_track(2, "Go+ Snip", policy="SNIP")
        go_plus_snipped = sample_track(
            3,
            "Snipped Stream",
            transcodings=[
                {
                    "url": "https://api-v2.soundcloud.com/media/soundcloud:tracks:3/a/stream/hls",
                    "snipped": True,
                    "quality": "sq",
                    "format": {"protocol": "hls", "mime_type": "audio/mp4"},
                }
            ],
        )
        drm_only = sample_track(
            4,
            "DRM Track",
            transcodings=[
                {
                    "url": "https://api-v2.soundcloud.com/media/soundcloud:tracks:4/a/stream/cbc-encrypted-hls",
                    "snipped": False,
                    "quality": "sq",
                    "format": {"protocol": "cbc-encrypted-hls", "mime_type": "audio/mp4"},
                }
            ],
        )
        blocked = sample_track(5, "Blocked", policy="BLOCK")

        http = FakeHttp({
            ("GET", "https://api-v2.soundcloud.com/search/tracks"): (
                200,
                {"collection": [playable, go_plus_policy, go_plus_snipped, drm_only, blocked]},
            )
        })
        reply = sc.dispatch(
            {"action": "search", "kind": "tracks", "query": "synth", "client_id": "a" * 32},
            http=http,
        )
        tracks = reply["data"]
        self.assertEqual([t["id"] for t in tracks], ["1"])
        self.assertEqual(tracks[0]["owner"], "soundcloud")
        self.assertEqual(tracks[0]["artwork"], "https://i1.sndcdn.com/artworks-abc-t500x500.jpg")
        self.assertEqual(tracks[0]["artwork_alternates"], ["https://i1.sndcdn.com/artworks-abc-large.jpg"])
        self.assertEqual(tracks[0]["artists"][0]["platform"], "SoundCloud")
        self.assertEqual(tracks[0]["seconds"], 185)

    def test_discovers_client_id_when_missing_or_rejected(self):
        calls = {"search": 0}

        def search_handler(params, headers, body):
            calls["search"] += 1
            if params.get("client_id") == "expired_client_id_0000000000":
                return 401, {}
            return 200, {"collection": [sample_track(10, "Fresh")]}

        http = FakeHttp({
            ("GET", "https://api-v2.soundcloud.com/search/tracks"): search_handler,
            ("GET", "https://soundcloud.com/"): (
                200,
                '<script src="https://a-v2.sndcdn.com/assets/55-abc.js"></script>',
            ),
            ("GET", "https://a-v2.sndcdn.com/assets/55-abc.js"): (
                200,
                'var x={client_id:"FreshClientId123456789012345"};',
            ),
        })
        reply = sc.dispatch(
            {
                "action": "search",
                "kind": "tracks",
                "query": "fresh",
                "client_id": "expired_client_id_0000000000",
            },
            http=http,
        )
        self.assertEqual(reply["client_id"], "FreshClientId123456789012345")
        self.assertEqual(len(reply["data"]), 1)
        self.assertEqual(calls["search"], 2)

    def test_resolve_prioritizes_sq_aac_then_progressive_and_skips_drm(self):
        track = sample_track(
            200,
            "Multi",
            transcodings=[
                {
                    "url": "https://api-v2.soundcloud.com/media/soundcloud:tracks:200/drm/stream/cbc-encrypted-hls",
                    "snipped": False,
                    "quality": "sq",
                    "format": {"protocol": "cbc-encrypted-hls", "mime_type": "audio/mp4"},
                },
                {
                    "url": "https://api-v2.soundcloud.com/media/soundcloud:tracks:200/lq/stream/hls",
                    "snipped": False,
                    "quality": "lq",
                    "format": {"protocol": "hls", "mime_type": 'audio/mp4; codecs="mp4a.40.2"'},
                },
                {
                    "url": "https://api-v2.soundcloud.com/media/soundcloud:tracks:200/mp3/stream/progressive",
                    "snipped": False,
                    "quality": "sq",
                    "format": {"protocol": "progressive", "mime_type": "audio/mpeg"},
                },
                {
                    "url": "https://api-v2.soundcloud.com/media/soundcloud:tracks:200/sq/stream/hls",
                    "snipped": False,
                    "quality": "sq",
                    "format": {"protocol": "hls", "mime_type": 'audio/mp4; codecs="mp4a.40.2"'},
                },
            ],
        )
        http = FakeHttp({
            ("GET", "https://api-v2.soundcloud.com/tracks/200"): (200, track),
            ("GET", "https://api-v2.soundcloud.com/media/soundcloud:tracks:200/sq/stream/hls"): (
                200,
                {"url": "https://playback.media-streaming.soundcloud.cloud/sq.m3u8"},
            ),
            ("GET", "https://api-v2.soundcloud.com/media/soundcloud:tracks:200/mp3/stream/progressive"): (
                200,
                {"url": "https://cf-media.sndcdn.com/track.mp3"},
            ),
            ("GET", "https://api-v2.soundcloud.com/media/soundcloud:tracks:200/lq/stream/hls"): (
                200,
                {"url": "https://playback.media-streaming.soundcloud.cloud/lq.m3u8"},
            ),
        })
        reply = sc.dispatch({"action": "resolve", "id": "200", "client_id": "a" * 32}, http=http)
        self.assertEqual(
            reply["data"],
            [
                "https://playback.media-streaming.soundcloud.cloud/sq.m3u8",
                "https://cf-media.sndcdn.com/track.mp3",
            ],
        )

    def test_playlist_hydrates_stub_tracks_in_order(self):
        http = FakeHttp({
            ("GET", "https://api-v2.soundcloud.com/playlists/50"): (
                200,
                {
                    "id": 50,
                    "title": "Mix",
                    "tracks": [sample_track(1, "First"), {"id": 2}, {"id": 3}],
                },
            ),
            ("GET", "https://api-v2.soundcloud.com/tracks"): (
                200,
                [sample_track(3, "Third"), sample_track(2, "Second")],
            ),
        })
        reply = sc.dispatch(
            {"action": "playlist", "id": "50", "offset": 0, "client_id": "a" * 32},
            http=http,
        )
        self.assertEqual([t["id"] for t in reply["data"]["tracks"]], ["1", "2", "3"])
        self.assertEqual(reply["data"]["total"], 3)
        self.assertIsNone(reply["data"]["next_offset"])

    def test_parse_oauth_token_variants(self):
        token = "2-299999-123456789-abcdefGHIJKL"
        jwt_token = "eyJhbGciOiJSUzI1NiJ9." + ("a" * 800) + ".sig_123-XYZ"
        self.assertEqual(sc.parse_oauth_token(token), token)
        self.assertEqual(sc.parse_oauth_token(jwt_token), jwt_token)
        self.assertEqual(sc.parse_oauth_token(f"foo=1; oauth_token={token}; bar=2"), token)
        self.assertEqual(sc.parse_oauth_token(f"Authorization: OAuth {jwt_token}"), jwt_token)
        self.assertEqual(sc.parse_oauth_token(json.dumps({"oauth_token": token})), token)
        with self.assertRaises(sc.BridgeError):
            sc.parse_oauth_token("   ")

    def test_playlist_mutations_and_likes(self):
        saved = {}

        def put_playlist(params, headers, body):
            saved["body"] = body
            saved["auth"] = headers.get("Authorization")
            return 200, {"id": 99}

        http = FakeHttp({
            ("GET", "https://api-v2.soundcloud.com/playlists/99"): (
                200,
                {"id": 99, "tracks": [{"id": 10}, {"id": 20}]},
            ),
            ("PUT", "https://api-v2.soundcloud.com/playlists/99"): put_playlist,
            ("PUT", "https://api-v2.soundcloud.com/users/77/track_likes/30"): (200, ""),
        })
        sc.dispatch(
            {
                "action": "add_to_playlist",
                "playlist": "99",
                "id": "30",
                "token": "2-tok-1234567890",
                "client_id": "a" * 32,
            },
            http=http,
        )
        self.assertEqual(saved["body"], {"playlist": {"tracks": [10, 20, 30]}})
        self.assertEqual(saved["auth"], "OAuth 2-tok-1234567890")

        like_reply = sc.dispatch(
            {
                "action": "track_like",
                "user_id": "77",
                "id": "30",
                "liked": True,
                "token": "2-tok-1234567890",
                "client_id": "a" * 32,
            },
            http=http,
        )
        self.assertTrue(like_reply["data"])

    def test_captcha_403_on_like_does_not_force_logout(self):
        http = FakeHttp({
            ("PUT", "https://api-v2.soundcloud.com/users/77/track_likes/30"): (
                403,
                {"url": "https://geo.captcha-delivery.com/captcha/?initialCid=test"},
            ),
        })
        with self.assertRaises(sc.BridgeError) as ctx:
            sc.dispatch(
                {
                    "action": "track_like",
                    "user_id": "77",
                    "id": "30",
                    "liked": True,
                    "token": "2-tok-1234567890",
                    "client_id": "a" * 32,
                },
                http=http,
            )
        self.assertEqual(str(ctx.exception), sc.CAPTCHA_BLOCKED)
        self.assertNotEqual(str(ctx.exception), sc.LOGIN_REQUIRED)

    def test_auth_errors_verify_me_before_logout(self):
        client_id = "FreshClientId123456789012345"
        base_routes = {
            ("GET", "https://soundcloud.com/"): (
                200,
                '<script src="https://a-v2.sndcdn.com/assets/55-abc.js"></script>',
            ),
            ("GET", "https://a-v2.sndcdn.com/assets/55-abc.js"): (
                200,
                f'var x={{client_id:"{client_id}"}};',
            ),
        }

        # 403 while /me is 200 must keep session alive.
        http_alive_403 = FakeHttp(base_routes | {
            ("PUT", "https://api-v2.soundcloud.com/users/77/track_likes/30"): (403, {}),
            ("GET", "https://api-v2.soundcloud.com/me"): (200, {"id": 77, "username": "Max"}),
        })
        with self.assertRaises(sc.BridgeError) as ctx:
            sc.dispatch(
                {
                    "action": "track_like",
                    "user_id": "77",
                    "id": "30",
                    "liked": True,
                    "token": "2-tok-1234567890",
                    "client_id": client_id,
                },
                http=http_alive_403,
            )
        self.assertNotEqual(str(ctx.exception), sc.LOGIN_REQUIRED)

        # 401 while /me is 200 must also keep session alive.
        http_alive_401 = FakeHttp(base_routes | {
            ("PUT", "https://api-v2.soundcloud.com/users/77/track_likes/30"): (401, {}),
            ("GET", "https://api-v2.soundcloud.com/me"): (200, {"id": 77, "username": "Max"}),
        })
        with self.assertRaises(sc.BridgeError) as ctx:
            sc.dispatch(
                {
                    "action": "track_like",
                    "user_id": "77",
                    "id": "30",
                    "liked": True,
                    "token": "2-tok-1234567890",
                    "client_id": client_id,
                },
                http=http_alive_401,
            )
        self.assertNotEqual(str(ctx.exception), sc.LOGIN_REQUIRED)

        # 401 when /me is also 401 signals LOGIN_REQUIRED.
        http_dead = FakeHttp(base_routes | {
            ("PUT", "https://api-v2.soundcloud.com/users/77/track_likes/30"): (401, {}),
            ("GET", "https://api-v2.soundcloud.com/me"): (401, {}),
        })
        with self.assertRaises(sc.BridgeError) as ctx:
            sc.dispatch(
                {
                    "action": "track_like",
                    "user_id": "77",
                    "id": "30",
                    "liked": True,
                    "token": "2-tok-1234567890",
                    "client_id": client_id,
                },
                http=http_dead,
            )
        self.assertEqual(str(ctx.exception), sc.LOGIN_REQUIRED)

    def test_public_search_falls_back_when_saved_token_is_expired(self):
        client_id = "FreshClientId123456789012345"

        def search_handler(params, headers, body):
            if headers.get("Authorization"):
                return 401, {}
            return 200, {"collection": [sample_track(10, "Public Track")]}

        http = FakeHttp({
            ("GET", "https://api-v2.soundcloud.com/search/tracks"): search_handler,
            ("GET", "https://soundcloud.com/"): (
                200,
                '<script src="https://a-v2.sndcdn.com/assets/55-abc.js"></script>',
            ),
            ("GET", "https://a-v2.sndcdn.com/assets/55-abc.js"): (
                200,
                f'var x={{client_id:"{client_id}"}};',
            ),
        })
        reply = sc.dispatch(
            {
                "action": "search",
                "kind": "tracks",
                "query": "public",
                "token": "expired-token-123456",
                "client_id": client_id,
            },
            http=http,
        )
        self.assertEqual([t["id"] for t in reply["data"]], ["10"])

    def test_login_cookie_extraction(self):
        class Cookie:
            def __init__(self, name, value):
                self._n, self._v = name, value

            def get_name(self):
                return self._n

            def get_value(self):
                return self._v

        self.assertIsNone(sc_login.session_config([Cookie("other", "abc")]))
        long_jwt = "eyJhbGciOiJSUzI1NiJ9." + ("x" * 860) + ".sig"
        self.assertEqual(
            sc_login.session_config([Cookie("oauth_token", long_jwt)]),
            {"oauth_token": long_jwt},
        )
        self.assertTrue(sc_login.is_signin_page("https://soundcloud.com/signin"))
        self.assertFalse(sc_login.is_signin_page("https://soundcloud.com/signin/callback?code=1"))
        self.assertTrue(sc_login.soundcloud_origin("https://soundcloud.com/discover"))
        self.assertFalse(sc_login.soundcloud_origin("https://evil-soundcloud.com/"))
        unwrapped = sc_login.unwrap_auth_iframe_url(
            "https://secure.soundcloud.com/web-auth?client_id=abc&embedded_in_iframe=true&theme=dark#start_view=sign_in"
        )
        self.assertEqual(
            unwrapped,
            "https://secure.soundcloud.com/web-auth?client_id=abc&theme=dark#start_view=sign_in",
        )
        self.assertIsNone(sc_login.unwrap_auth_iframe_url("https://evil.example/web-auth"))

    def test_wave_settings_and_wave_use_mixed_selections_and_related(self):
        track_a = sample_track(301, "Midnight Drift")
        track_b = sample_track(302, "Sunset Echo")
        http = FakeHttp({
            ("GET", "https://api-v2.soundcloud.com/mixed-selections"): (200, {
                "collection": [
                    {
                        "urn": "soundcloud:selections:trending",
                        "title": "Trending by genre",
                        "items": {
                            "collection": [
                                {
                                    "kind": "system-playlist",
                                    "urn": "soundcloud:system-playlists:charts-top:electronic",
                                    "title": "Electronic",
                                    "tracks": [track_a],
                                }
                            ]
                        },
                    }
                ]
            }),
            ("GET", "https://api-v2.soundcloud.com/system-playlists/soundcloud:system-playlists:charts-top:electronic"): (
                200,
                {"tracks": [track_a]},
            ),
            ("GET", "https://api-v2.soundcloud.com/tracks/301/related"): (
                200,
                {"collection": [track_b]},
            ),
        })
        settings = sc.dispatch({"action": "wave_settings", "client_id": "a" * 32}, http=http)["data"]
        self.assertEqual(len(settings["categories"]), 1)
        self.assertEqual(settings["categories"][0]["title"], "Trending by genre")
        opt_id = settings["categories"][0]["options"][0]["id"]
        self.assertEqual(opt_id, "sp:soundcloud:system-playlists:charts-top:electronic")

        first = sc.dispatch(
            {"action": "wave", "client_id": "a" * 32, "option_id": opt_id},
            http=http,
        )["data"]
        self.assertEqual([t["id"] for t in first], ["301"])

        refill = sc.dispatch(
            {"action": "wave", "client_id": "a" * 32, "option_id": opt_id, "exclude": ["301"]},
            http=http,
        )["data"]
        self.assertEqual([t["id"] for t in refill], ["302"])

    def test_wave_skips_snippet_title_and_tags_while_playlist_preserves_them(self):
        snip_title = sample_track(401, "Demo (Snippet)")
        snip_tag = sample_track(402, "Unreleased Preview")
        snip_tag["tag_list"] = "trap сниппет demo"
        normal = sample_track(403, "Sniper Pulse")
        http = FakeHttp({
            ("GET", "https://api-v2.soundcloud.com/playlists/900"): (
                200,
                {"tracks": [snip_title, snip_tag, normal]},
            ),
        })
        playlist_page = sc.dispatch(
            {"action": "playlist", "client_id": "a" * 32, "id": "900", "offset": 0},
            http=http,
        )["data"]
        self.assertEqual([t["id"] for t in playlist_page["tracks"]], ["401", "402", "403"])

        wave_tracks = sc.dispatch(
            {"action": "wave", "client_id": "a" * 32, "option_id": "pl:900"},
            http=http,
        )["data"]
        self.assertEqual([t["id"] for t in wave_tracks], ["403"])


if __name__ == "__main__":
    unittest.main()
