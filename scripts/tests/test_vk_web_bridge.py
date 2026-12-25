import io
import json
import sys
import unittest
from http.cookiejar import CookieJar
from pathlib import Path
from types import SimpleNamespace
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import vk_web_bridge as web


class WebTest(unittest.TestCase):
    def website(self):
        website = web.Website.__new__(web.Website)
        website.http = SimpleNamespace(cookies=SimpleNamespace(jar=CookieJar()))
        return website

    def test_qr_device_name(self):
        for platform, label in [("darwin", "macOS"), ("linux", "Linux"), ("win32", "Windows")]:
            website = self.website()
            website.request = lambda *a, **k: SimpleNamespace(text='window.init={"auth":{"host_app_id":7913379}};')
            website.api = unittest.mock.Mock(side_effect=[
                {"token": "fixture"}, {"code_auth_verification_hash": "fixture"},
                web.WebError("stop")])
            with patch.object(sys, "platform", platform), self.assertRaisesRegex(web.WebError, "stop"):
                website.qr_login()
            method, params = website.api.call_args.args
            self.assertEqual(method, "auth.getAuthCode")
            self.assertEqual(params["device_name"], f"fkmusic on {label}")

    def test_qr_approval_keeps_challenge_and_session_separate(self):
        website = self.website()
        init = {"auth": {"host_app_id": 7913379}}
        website.request = lambda *a, **k: SimpleNamespace(text="window.init=" + json.dumps(init) + ";")
        website.api = unittest.mock.Mock(side_effect=[
            {"token": "anonymous-fixture"}, {"code_auth_verification_hash": "fixture"},
            {"auth_url": "https://qr.vk.ru/ca?q=fixture", "auth_hash": "fixture", "expires_in": 180},
            {"status": 5}, {"status": 1}, {"status": 5}, {"status": 0},
            {"status": 2, "super_app_token": "fixture-approved"},
        ])
        with (patch.object(web, "send") as send, patch.object(web, "receive", side_effect=[
                {"answer": "001 234"}, {"answer": "002345"}]),
                patch.object(web, "answer_ready", return_value=True),
                patch.object(website, "finish") as finish):
            website.qr_login()
        events = [(c.args[0], c.kwargs) for c in send.call_args_list]
        self.assertEqual(events[0][0], "qr")
        self.assertEqual([e for e, _ in events], ["qr", "challenge", "challenge"])
        validations = [c.args[1] for c in website.api.call_args_list if c.args[0].endswith("validateAuthCode")]
        self.assertEqual([v["validation_code"] for v in validations], ["001234", "002345"])
        finish.assert_called_once_with(init, {"status": 2, "super_app_token": "fixture-approved"})

    def test_declined_and_expired_qr_never_finish(self):
        for state in (3, 4):
            website = self.website()
            website.request = lambda *a, **k: SimpleNamespace(text='window.init={"auth":{"host_app_id":7913379}};')
            website.api = unittest.mock.Mock(side_effect=[
                {"token": "fixture"}, {"code_auth_verification_hash": "fixture"},
                {"auth_url": "https://qr.vk.ru/ca?q=fixture", "auth_hash": "fixture", "expires_in": 180},
                {"status": state}])
            with patch.object(web, "send"), patch.object(website, "finish") as finish:
                with self.assertRaises(web.WebError):
                    website.qr_login()
                finish.assert_not_called()

    def test_cookie_roundtrip_preserves_host_only_scope(self):
        website = self.website()
        cookie = {"name": "fixture", "value": "synthetic", "domain": "vk.ru", "path": "/",
                  "secure": True, "expires": None, "domain_specified": False}
        website.restore({"cookies": [cookie]})
        self.assertEqual(website.cookies(), [cookie])
        for domain in ("evil.example", ".id.vk.ru", "vk.ru.evil.example"):
            with self.assertRaises(web.SessionExpired):
                website.restore({"cookies": [{**cookie, "domain": domain}]})

    def test_redirect_is_checked_before_credentials_can_leave_vk(self):
        website = self.website()
        website.http.request = unittest.mock.Mock(return_value=SimpleNamespace(
            content=b"", status_code=302, url="https://vk.ru/feed",
            headers={"Location": "https://evil.example/"}))
        with self.assertRaises(web.WebError):
            website.request("GET", "https://vk.ru/feed", follow=True)
        self.assertEqual(website.http.request.call_count, 1)

    def test_music_key_cannot_change_account(self):
        website = self.website()
        profiles = [{"user_id": 99, "access_token": "wrong-account"},
                    {"user_id": 42, "access_token": "anonymous", "is_anonym": True}]
        no_viewer = SimpleNamespace(text="<html></html>", url="https://vk.ru/audio")
        website.request = unittest.mock.Mock(side_effect=[no_viewer, no_viewer,
                                                          SimpleNamespace(text=json.dumps(profiles))])
        with self.assertRaisesRegex(web.WebError, "подтверждённого по QR"):
            website.music_key(42)
        self.assertEqual(website.request.call_count, 3)

    def test_music_page_key_is_used_when_bound_to_qr_account(self):
        website = self.website()
        page = '''<script>
            // vk = {id: 42, webToken: {is_anonym: false, access_token: 'decoy'}};
            window.vk = {nested: {id: 99}, 'id': 42, "webToken": {
                is_anonym: false, user_id: '42', access_token: 'page-key', expired_at: 3000000000
            }};
        </script>'''
        website.request = unittest.mock.Mock(return_value=SimpleNamespace(text=page))
        self.assertEqual(website.music_key(42), "page-key")
        website.request.assert_called_once_with("GET", "https://vk.ru/audio", follow=True)
        self.assertEqual(web.page_music_session(page, 99), ("wrong_account", None))
        self.assertEqual(web.page_music_session(page.replace("user_id: '42'", "user_id: '99'"), 42),
                         ("confirmed", None))
        self.assertEqual(web.page_music_session(page.replace("3000000000", "1"), 42), ("confirmed", None))

    def test_feed_can_supply_music_key_if_audio_page_has_none(self):
        website = self.website()
        website.request = unittest.mock.Mock(side_effect=[
            SimpleNamespace(text="<script>vk.id = 42;</script>", url="https://vk.ru/audio"),
            SimpleNamespace(text='<script>vk = {id: 42, webToken: {is_anonym: false, access_token: "feed-key"}};</script>'),
        ])
        self.assertEqual(website.music_key(42), "feed-key")
        self.assertEqual(website.request.call_count, 2)

    def test_key_rejection_distinguishes_guest_from_confirmed_account(self):
        for viewer, expected in ((0, "открылся как для гостя"), (42, "распознал аккаунт")):
            with self.subTest(viewer=viewer):
                website = self.website()
                page = SimpleNamespace(text=f"<script>vk.id = {viewer};</script>", url="https://vk.ru/audio")
                rejection = SimpleNamespace(text='{"type":"error","error_code":"15","error_info":"fixture-secret"}')
                website.request = unittest.mock.Mock(side_effect=[page, page, rejection])
                with self.assertRaisesRegex(web.WebError, expected) as error:
                    website.music_key(42)
                self.assertIn("Код ВК 15", str(error.exception))
                self.assertNotIn("fixture-secret", str(error.exception))

    def test_library_uses_qr_account_and_advances_past_invalid_rows(self):
        website = self.website()
        website.restore = unittest.mock.Mock()
        profiles = [{"user_id": "99", "access_token": "wrong-account"},
                    {"user_id": "42", "access_token": "confirmed-account"}]
        no_viewer = SimpleNamespace(text="<html></html>", url="https://vk.ru/audio")
        website.request = unittest.mock.Mock(side_effect=[no_viewer, no_viewer,
                                                          SimpleNamespace(text=json.dumps(profiles))])
        row = {"owner_id": 42, "id": 9, "title": "A &amp; B", "artist": "Fixture", "duration": 45,
               "url": "https://psv4.vkuseraudio.net/fixture.mp3?opaque=fixture"}
        website.api = unittest.mock.Mock(return_value={"count": 100, "items": [None, row]})
        with patch.object(web, "send") as send:
            website.music({"action": "library", "offset": 10, "web_session": {"owner": 42}})
        website.api.assert_called_once_with("audio.get", {"owner_id": "42", "count": "100", "offset": "10",
                                                          "access_token": "confirmed-account"})
        self.assertEqual(website.request.call_args.args, ("POST", "https://login.vk.ru/?act=web_token"))
        event = send.call_args
        self.assertEqual(event.args, ("library_page",))
        self.assertEqual(event.kwargs["next_offset"], 12)
        self.assertEqual(event.kwargs["total"], 100)
        self.assertEqual(event.kwargs["tracks"], [{"owner": "42", "id": "9", "title": "A & B",
                                                  "artist": "Fixture", "seconds": 45, "vk_liked": True}])

    def test_favorite_adds_to_the_qr_account_and_returns_the_owned_copy(self):
        website = self.website()
        website.restore = unittest.mock.Mock()
        website.music_key = unittest.mock.Mock(return_value="fixture-key")
        requested = {"owner_id": -12, "id": 9, "like": False, "access_key": "test-key",
                     "track_code": "test/code=1"}
        website.api = unittest.mock.Mock(side_effect=[[requested], {"items": [{"new_audio_id": 321}]}])
        request = {"action": "favorite", "account": "42", "owner": "-12", "id": "9",
                   "liked": True, "web_session": {"owner": 42}}
        with patch.object(web, "send") as send:
            website.music(request)
        self.assertEqual(send.call_args.args, ("favorite",))
        self.assertTrue(send.call_args.kwargs["liked"])
        self.assertEqual(send.call_args.kwargs["owned_copy"], "42_321")
        self.assertEqual(website.api.call_args_list, [
            unittest.mock.call("audio.getById", {"audios": "-12_9", "access_token": "fixture-key"}),
            unittest.mock.call("audio.add", {"owner_id": "-12", "audio_id": "9", "access_token": "fixture-key",
                                             "access_key": "test-key", "track_code": "test/code=1"}),
        ])
        self.assertNotIn("fixture-key", json.dumps(send.call_args.kwargs))

    def test_favorite_add_is_a_no_op_if_the_record_is_already_saved(self):
        website = self.website()
        website.music_key = unittest.mock.Mock(return_value="fixture-key")
        website.api = unittest.mock.Mock(return_value=[{"owner_id": -12, "id": 9, "like": True}])
        result = website.set_library_membership(42, {"account": "42", "owner": "-12", "id": "9", "liked": True})
        self.assertEqual(result, {"liked": True})
        website.api.assert_called_once_with("audio.getById", {"audios": "-12_9", "access_token": "fixture-key"})

    def test_favorite_removes_the_owned_copy_and_validates_the_account(self):
        website = self.website()
        website.music_key = unittest.mock.Mock(return_value="fixture-key")
        website.api = unittest.mock.Mock(return_value={"audio_ids": ["42_321"]})
        request = {"account": "42", "owner": "-12", "id": "9", "liked": False, "owned_copy": "42_321"}
        self.assertEqual(website.set_library_membership(42, request), {"liked": False, "removed": ["42_321"]})
        website.api.assert_called_once_with("audio.delete", {"owner_id": "42", "audio_id": "321",
                                                             "access_token": "fixture-key"})
        website.api.reset_mock()
        for invalid in ({"account": "99"}, {"owned_copy": "99_321"}):
            with self.assertRaises(web.WebError):
                website.set_library_membership(42, {**request, **invalid})
        website.api.assert_not_called()

    def test_favorite_remove_requires_membership_for_an_original_track(self):
        website = self.website()
        website.music_key = unittest.mock.Mock(return_value="fixture-key")
        request = {"account": "42", "owner": "-12", "id": "9", "liked": False}
        row = {"owner_id": -12, "id": 9}
        website.api = unittest.mock.Mock(return_value=[row])
        with self.assertRaisesRegex(web.WebError, "не подтвердил"):
            website.set_library_membership(42, request)
        self.assertEqual(website.api.call_count, 1)
        website.api.reset_mock(side_effect=True, return_value=True)
        website.api.side_effect = [[{**row, "like": True}], {"audio_ids": ["99_321"]}]
        with self.assertRaisesRegex(web.WebError, "не подтвердил удаление"):
            website.set_library_membership(42, request)
        self.assertEqual(website.api.call_count, 2)

    def test_approved_login_exports_only_website_cookies(self):
        website = self.website()
        website.restore({"cookies": [{"name": "remixsid", "value": "fixture-session",
            "domain": ".vk.ru", "domain_specified": True, "path": "/", "secure": True, "expires": None}]})
        auth = {"user": {"id": 42}, "fixture_only": "fixture-auth-info"}
        for hashes, expected in (([], None), ({"vkid_oauth_hash": "fixture-hash"}, "fixture-hash")):
            with self.subTest(hashes=hashes):
                website.request = unittest.mock.Mock(return_value=SimpleNamespace(text=json.dumps({
                    "type": "okay", "data": {"response_type": "auth_token", "auth_info": auth}})))
                init = {"data": {"uuid": "fixture-uuid", "oauth": {
                    "response_type": "silent_token", "hashes": hashes}}}
                with patch.object(web, "send") as send:
                    website.finish(init, {"super_app_token": "fixture-super-token"})
                event = send.call_args
                self.assertEqual(event.args, ("session",))
                self.assertEqual(event.kwargs["web_session"]["owner"], 42)
                self.assertNotIn("fixture-super-token", json.dumps(event.kwargs))
                self.assertNotIn("fixture-auth-info", json.dumps(event.kwargs))
                exchange, landing = website.request.call_args_list
                self.assertEqual(exchange.kwargs["data"].get("vkid_oauth_hash"), expected)
                self.assertEqual(json.loads(landing.kwargs["params"]["payload"]), auth)

    def test_reload_selects_requested_record_and_real_stream(self):
        url = "https://psv4.vkuseraudio.net/fixture.mp3?opaque=fixture"
        fallback = "https://vd2.okcdn.ru/fixture.mp3"
        legacy = "https://psv5.vkuseraudio.net/fixture.m3u8"
        rows = [
            {"owner_id": 42, "id": 8, "url": "https://evil.example/ignored"},
            {"owner_id": 42, "id": 9, "url": legacy, "audio_streams": [
                {"type": "mp3", "url": url, "fallback_url": fallback},
                {"type": "aac", "url": "https://evil.example/ignored"}]},
        ]
        self.assertEqual(web.stream_urls(web.find_track_row(rows, (42, 9))), [url, fallback, legacy])
        flac = "https://vd1.okcdn.ru/fixture.flac"
        rows[1]["audio_streams"].append({"type": "flac", "url": flac})
        self.assertEqual(web.stream_urls(web.find_track_row(rows, (42, 9))), [flac, url, fallback])
        self.assertEqual(web.stream_urls(web.find_track_row(rows, (42, 8))), [])
        self.assertIsNone(web.find_track_row(rows, (42, 10)))
        self.assertIsNone(web.media_url("https://vkuseraudio.net.evil.example/x"))

    def test_native_mix_and_track_mix_keep_cover_and_subtitle_in_metadata(self):
        website = self.website()
        website.restore = unittest.mock.Mock()
        website.music_key = unittest.mock.Mock(return_value="fixture-key")
        cover = "https://sun9-4.vkuserphoto.ru/fixture.jpg?a=b&c=d"
        row = {"owner_id": -42, "id": 9, "title": "A", "artist": "Fixture", "duration": 45,
               "subtitle": "Live &amp; loud", "album": {"thumb": {"photo_300": cover.replace("&", "&amp;")}},
               "url": "https://psv4.vkuseraudio.net/fixture.mp3"}
        website.api = unittest.mock.Mock(return_value=[row])
        for seed, params in ((None, {"mix_id": "vk_mix"}),
                             ({"owner": "-42", "id": "9"},
                              {"mix_id": "track_mix", "entity_id": "-42_9"})):
            with self.subTest(seed=seed), patch.object(web, "send") as send:
                website.music({"action": "mix", "seed": seed, "web_session": {"owner": 42}})
                website.api.assert_called_with("audio.getStreamMixAudios", {**params, "access_token": "fixture-key"})
                item, = send.call_args.kwargs["tracks"]
                self.assertEqual(item["artwork"], cover)
                self.assertEqual(item["subtitle"], "Live & loud")
                self.assertNotIn("url", item)
        row["album"]["thumb"]["photo_300"] = "https://vkuserphoto.ru.example.org/fixture.jpg"
        self.assertNotIn("artwork", web.track_items([row])[0])

    def test_catalogue_search_reuses_supplied_key_without_loading_website(self):
        website = self.website()
        website.restore = unittest.mock.Mock()
        website.request = unittest.mock.Mock()
        website.api = unittest.mock.Mock(return_value={"items": []})
        with patch.object(web, "send") as send:
            website.music({"action": "search", "query": "Fixture", "music_key": "fixture-key",
                           "web_session": {"owner": 42}})
        website.request.assert_not_called()
        self.assertEqual(website.api.call_args.args[1]["access_token"], "fixture-key")
        self.assertEqual(send.call_args.args, ("tracks",))
        self.assertNotIn("fixture-key", json.dumps(send.call_args.kwargs))

    def test_track_metadata_exposes_cover_fallback_and_album_link(self):
        primary = "https://okcdn.ru/cover300.jpg"
        alternate = "https://okcdn.ru/cover135.jpg"
        row = {
            "id": 14, "owner_id": -10, "artist": "Fixture", "title": "Title", "duration": 184,
            "album": {"id": 28, "owner_id": -73, "title": "Album &amp; EP", "access_key": "album-key",
                      "thumb": {"photo_300": primary, "photo_135": alternate}},
            "thumb": {"photo_300": primary, "photo_135": "https://example.com/ignored.jpg"},
        }
        track, = web.track_items([row])
        self.assertEqual(track["artwork"], primary)
        self.assertEqual(track["artwork_alternates"], [alternate])
        self.assertEqual(track["album"], {
            "id": "28", "owner": "-73", "title": "Album & EP", "kind": "album",
            "access_key": "album-key", "artwork": primary,
        })

        large = "https://okcdn.ru/cover1200.jpg"
        row["cover_url"] = primary
        row["thumb"]["photo_1200"] = large
        track, = web.track_items([row])
        self.assertEqual(track["artwork"], primary)
        self.assertEqual(track["artwork_alternates"], [large, alternate])

    def test_only_explicit_rejection_of_supplied_key_requests_refresh(self):
        website = self.website()
        website._request_music_key = "fixture-key"
        website.request = unittest.mock.Mock(return_value=SimpleNamespace(
            text='{"error":{"error_code":5,"error_msg":"private detail"}}'))
        with self.assertRaises(web.MusicKeyRejected):
            website.api("audio.search", {"access_token": "fixture-key"})
        with self.assertRaises(web.WebError) as different:
            website.api("audio.search", {"access_token": "another-key"})
        self.assertNotIsInstance(different.exception, web.MusicKeyRejected)
        website.request.return_value.text = '{"error":{"error_code":6}}'
        with self.assertRaises(web.WebError) as limited:
            website.api("audio.search", {"access_token": "fixture-key"})
        self.assertNotIsInstance(limited.exception, web.MusicKeyRejected)

    def test_saved_playlist_preserves_owner_and_key_and_pages_by_raw_rows(self):
        website = self.website()
        website.restore = unittest.mock.Mock()
        website.music_key = unittest.mock.Mock(return_value="fixture-key")
        cover = "https://sun9-4.vkuserphoto.ru/fixture.jpg"
        website.api = unittest.mock.Mock(side_effect=[
            {"count": 35, "items": [
                {"id": 7, "owner_id": -42, "title": "A &amp; B", "access_key": "playlist-key",
                 "photo": {"photo_300": cover}, "count": 3},
                {"id": 8, "owner_id": 0, "title": "Invalid owner"},
            ]},
            {"count": 3, "items": [
                {"id": 9, "owner_id": -22, "title": "Track", "artist": "Fixture", "duration": 30},
                {"invalid": True},
            ]},
        ])
        with patch.object(web, "send") as send:
            website.music({"action": "playlists", "offset": 30, "web_session": {"owner": 42}})
            reply = send.call_args.kwargs
            playlist, = reply["items"]
            self.assertEqual(reply["next_offset"], 32)
            self.assertEqual((playlist["title"], playlist["artwork"]), ("A & B", cover))
            website.music({"action": "playlist_tracks", "offset": 0,
                           "playlist": playlist, "web_session": {"owner": 42}})
            method, params = website.api.call_args.args
            self.assertEqual(method, "audio.get")
            self.assertEqual((params["owner_id"], params["playlist_id"], params["access_key"]),
                             (-42, 7, "playlist-key"))
            self.assertEqual(send.call_args.kwargs["next_offset"], 2)
            self.assertEqual(len(send.call_args.kwargs["tracks"]), 1)

    def test_changes_only_a_playlist_owned_by_the_signed_in_account(self):
        website = self.website()
        website.restore = unittest.mock.Mock()
        website.music_key = unittest.mock.Mock(return_value="fixture-key")
        website.api = unittest.mock.Mock(side_effect=[{"id": 7}, [{"audio_id": 9}]])
        session = {"web_session": {"owner": 42}}
        with patch.object(web, "send") as send:
            website.music({**session, "action": "create_playlist", "title": "Fixture"})
            website.api.assert_called_once_with("audio.createPlaylist", {
                "owner_id": 42, "title": "Fixture", "description": "", "access_token": "fixture-key",
            })
            self.assertEqual(send.call_args.args, ("playlist_changed",))
            request = {**session, "action": "add_to_playlist", "playlist": "42_7", "track": "-22_9"}
            website.music(request)
            self.assertEqual(website.api.call_args.args, ("audio.addToPlaylist", {
                "owner_id": 42, "playlist_id": 7, "audio_ids": "-22_9", "access_token": "fixture-key",
            }))
            self.assertEqual(send.call_args.args, ("playlist_changed",))
            with self.assertRaises(web.WebError):
                website.music({**request, "playlist": "99_7"})
            self.assertEqual(website.api.call_count, 2)

    def test_artist_page_resolves_old_track_by_exact_name_and_keeps_releases(self):
        website = self.website()
        artist = {"id": "artist_id", "name": "A &amp; B", "bio": "About"}
        track = {"id": 12, "owner_id": -1, "title": "Track", "artist": "A &amp; B", "duration": 30,
                 "main_artists": [artist], "featured_artists": [artist]}
        website.api = unittest.mock.Mock(side_effect=[
            {"items": [{"id": "different", "name": "A"}, artist]},
            {"catalog": {"default_section": "artist-section"}},
            {"section": {}, "artists": [artist], "audios": [track], "playlists": [
                {"id": 32, "owner_id": -1, "title": "Album", "type": "album"},
                {"id": 4, "owner_id": -1, "title": "Other playlist", "type": "ugc"},
            ]},
        ])
        page = website.artist_page({"name": "A & B"}, "fixture-key")
        self.assertEqual(page["artist"], {"id": "artist_id", "name": "A & B"})
        self.assertEqual(page["bio"], "About")
        self.assertEqual(page["tracks"][0]["artists"], [page["artist"]])
        self.assertEqual([item["title"] for item in page["releases"]], ["Album", "Other playlist"])
        self.assertEqual(website.api.call_args_list[1].args[1]["artist_id"], "artist_id")

    def test_failed_reload_can_fall_back_to_same_track_details(self):
        website = self.website()
        website.reload_rows = unittest.mock.Mock(side_effect=web.WebError("reload rejected"))
        url = "https://psv4.vkuseraudio.net/fixture.mp3"
        website.music_key = unittest.mock.Mock(return_value="fixture-key")
        website.api = unittest.mock.Mock(return_value=[
            {"owner_id": 42, "id": 9, "url": url, "artist": "A", "title": "B",
             "duration": 12, "subtitle": "Live"}
        ])
        details = {}
        self.assertEqual(website.resolve_track(42, (42, 9), details), [url])
        self.assertEqual(details["subtitle"], "Live")

    def test_signed_reload_and_detail_fallback_use_only_requested_track(self):
        website = self.website()
        url = "https://psv4.vkuseraudio.net/fixture.mp3"
        row = {"owner_id": 42, "id": 9, "actionHash": "action", "urlHash": "url"}
        website.reload_rows = unittest.mock.Mock(side_effect=[[row], []])
        website.music_key = unittest.mock.Mock(return_value="fixture-key")
        website.api = unittest.mock.Mock(return_value={"items": [{**row, "url": url}]})
        self.assertEqual(website.resolve_track(42, (42, 9)), [url])
        self.assertEqual(website.reload_rows.call_args.args, (42, "reload_audio", "ids", "42_9_action_url"))
        website.api.assert_called_once_with("audio.getById", {"audios": "42_9", "access_token": "fixture-key"})

    def test_explicit_restriction_stops_playback_lookup(self):
        website = self.website()
        website.reload_rows = unittest.mock.Mock(return_value=[{
            "owner_id": 42, "id": 9, "content_restricted": 2, "url": "https://okcdn.ru/fixture.mp3",
        }])
        website.music_key = unittest.mock.Mock()
        with self.assertRaisesRegex(web.WebError, "ограничил воспроизведение"):
            website.resolve_track(42, (42, 9))
        website.music_key.assert_not_called()

    def test_cookie_roundtrip_preserves_login_subdomain_cookies(self):
        website = self.website()
        cookies = [
            {"name": "p", "value": "login-cookie", "domain": ".login.vk.ru", "path": "/",
             "secure": True, "expires": None, "domain_specified": True},
            {"name": "l", "value": "login-com", "domain": ".login.vk.com", "path": "/",
             "secure": True, "expires": None, "domain_specified": True},
        ]
        website.restore({"cookies": cookies})
        self.assertEqual(website.cookies(), cookies)

    def test_reload_status_3_refreshes_cookies_before_expiring_session(self):
        website = self.website()
        row = {"owner_id": 42, "id": 9, "url": "https://psv4.vkuseraudio.net/fixture.mp3"}
        website.request = unittest.mock.Mock(side_effect=[
            SimpleNamespace(text=json.dumps({"payload": [3, []]})),
            SimpleNamespace(text=json.dumps({"payload": [0, [[row]]]})),
        ])
        website.music_key = unittest.mock.Mock(return_value="refreshed-key")
        self.assertEqual(website.reload_rows(42, "reload_audios", "audio_ids", "42_9_"), [row])
        website.music_key.assert_called_once_with(42)

    def test_reload_status_4_falls_back_to_api_when_session_is_still_valid(self):
        website = self.website()
        url = "https://psv4.vkuseraudio.net/fixture.mp3"
        audio_page = SimpleNamespace(
            text='<script>vk = {id: 42, webToken: {is_anonym: false, access_token: "valid-key"}};</script>',
            url="https://vk.ru/audio",
        )
        website.request = unittest.mock.Mock(side_effect=[
            SimpleNamespace(text=json.dumps({"payload": [4, []]})),
            audio_page,
            SimpleNamespace(text=json.dumps({"payload": [4, []]})),
        ])
        website.api = unittest.mock.Mock(return_value=[{"owner_id": 42, "id": 9, "url": url}])
        self.assertEqual(website.resolve_track(42, (42, 9)), [url])
        self.assertEqual(website.request.call_count, 3)
        website.api.assert_called_once_with("audio.getById", {"audios": "42_9", "access_token": "valid-key"})

    def test_reload_status_3_expires_when_music_key_confirms_guest(self):
        website = self.website()
        website.request = unittest.mock.Mock(return_value=SimpleNamespace(text=json.dumps({"payload": [3, []]})))
        website.music_key = unittest.mock.Mock(side_effect=web.SessionExpired("guest"))
        with self.assertRaises(web.SessionExpired):
            website.reload_rows(42, "reload_audios", "audio_ids", "42_9_")

    def test_playlist_remove_rename_and_delete_validate_ownership(self):
        website = self.website()
        website.restore = unittest.mock.Mock()
        website.music_key = unittest.mock.Mock(return_value="fixture-key")
        session = {"web_session": {"owner": 42}}

        website.api = unittest.mock.Mock(return_value=1)
        with patch.object(web, "send") as send:
            website.music({**session, "action": "remove_from_playlist", "playlist": "42_7", "track": "-22_9"})
        website.api.assert_called_once_with(
            "audio.removeFromPlaylist",
            {"owner_id": 42, "playlist_id": 7, "audio_ids": "-22_9", "access_token": "fixture-key"},
        )
        self.assertEqual(send.call_args.args, ("playlist_changed",))

        website.api = unittest.mock.Mock(side_effect=[
            web.UnknownMethod("code 3"),
            {"items": [{"owner_id": -22, "id": 9}, {"owner_id": -22, "id": 10}]},
            1,
        ])
        with patch.object(web, "send") as send:
            website.music({
                **session, "action": "remove_from_playlist", "playlist": "42_7",
                "track": "-22_9", "title": "Мой список",
            })
        self.assertEqual(website.api.call_args_list[-1].args, (
            "audio.editPlaylist",
            {"owner_id": 42, "playlist_id": 7, "audio_ids": "-22_10",
             "access_token": "fixture-key", "title": "Мой список"},
        ))
        self.assertEqual(send.call_args.args, ("playlist_changed",))

        website.api = unittest.mock.Mock(return_value=1)
        with patch.object(web, "send") as send:
            website.music({**session, "action": "rename_playlist", "playlist": "42_7", "title": "  Новое  "})
        website.api.assert_called_once_with(
            "audio.editPlaylist",
            {"owner_id": 42, "playlist_id": 7, "title": "Новое", "access_token": "fixture-key"},
        )
        self.assertEqual(send.call_args.args, ("playlist_changed",))

        website.api = unittest.mock.Mock(return_value=1)
        with patch.object(web, "send") as send:
            website.music({**session, "action": "delete_playlist", "playlist": "42_7"})
        website.api.assert_called_once_with(
            "audio.deletePlaylist",
            {"owner_id": 42, "playlist_id": 7, "access_token": "fixture-key"},
        )
        self.assertEqual(send.call_args.args, ("playlist_changed",))

        website.api = unittest.mock.Mock()
        for action in ("remove_from_playlist", "rename_playlist", "delete_playlist"):
            with self.assertRaises(web.WebError):
                website.music({**session, "action": action, "playlist": "99_7", "track": "-22_9", "title": "X"})
        website.api.assert_not_called()

    def test_cookie_sync_drops_cookies_deleted_by_libcurl(self):
        jar = CookieJar()

        class FakeCookies:
            def __init__(self, cookie_jar):
                self.jar = cookie_jar

            def update_cookies_from_curl(self, morsels):
                for morsel in morsels:
                    self.jar.set_cookie(morsel)

        website = web.Website.__new__(web.Website)
        website.http = SimpleNamespace(cookies=FakeCookies(jar))
        website._install_cookie_sync()
        website.restore({"cookies": [
            {"name": "remixsid", "value": "old", "domain": ".vk.ru", "path": "/",
             "secure": True, "expires": None, "domain_specified": True},
            {"name": "p", "value": "login", "domain": ".login.vk.ru", "path": "/",
             "secure": True, "expires": None, "domain_specified": True},
        ]})
        surviving = [c for c in jar if c.name == "p"]
        website.http.cookies.update_cookies_from_curl(surviving)
        self.assertEqual([(c["domain"], c["name"]) for c in website.cookies()],
                         [(".login.vk.ru", "p")])

    def test_restore_skips_expired_cookies(self):
        website = self.website()
        website.restore({"cookies": [
            {"name": "httoken", "value": "stale", "domain": ".vk.ru", "path": "/",
             "secure": True, "expires": 1, "domain_specified": True},
            {"name": "remixsid", "value": "fresh", "domain": ".vk.ru", "path": "/",
             "secure": True, "expires": None, "domain_specified": True},
        ]})
        self.assertEqual([c["name"] for c in website.cookies()], ["remixsid"])

    def test_redirect_limit_allows_slogin_chain_and_stops_loops(self):
        website = self.website()
        hops = [
            SimpleNamespace(content=b"", status_code=302, url=f"https://vk.ru/step{i}",
                            headers={"Location": f"https://login.vk.ru/step{i + 1}"})
            for i in range(7)
        ]
        hops.append(SimpleNamespace(content=b"ok", status_code=200, url="https://vk.ru/audio", headers={}))
        website.http.request = unittest.mock.Mock(side_effect=hops)
        response = website.request("GET", "https://vk.ru/audio", follow=True)
        self.assertEqual(response.status_code, 200)
        self.assertEqual(website.http.request.call_count, 8)

        website.http.request = unittest.mock.Mock(return_value=SimpleNamespace(
            content=b"", status_code=302, url="https://vk.ru/",
            headers={"Location": "https://login.vk.ru/?role=fast"}))
        with self.assertRaisesRegex(web.WebError, "Слишком много переходов"):
            website.request("GET", "https://vk.ru/audio", follow=True)

    def test_id_vk_redirect_is_treated_as_expired_session(self):
        website = self.website()
        page = SimpleNamespace(text="<html></html>", url="https://id.vk.ru/auth?app_id=7913379")
        rejection = SimpleNamespace(text='{"type":"error","error_code":""}')
        website.request = unittest.mock.Mock(side_effect=[page, page, rejection])
        with self.assertRaises(web.SessionExpired):
            website.music_key(42)

    def test_unexpected_error_does_not_echo_credentials(self):
        output = io.StringIO()
        with (patch.object(web, "receive", return_value={"action": "search"}),
              patch.object(web.Website, "__init__", return_value=None),
              patch.object(web.Website, "music", side_effect=RuntimeError("fixture-secret-token")),
              patch.object(sys, "stdout", output)):
            web.main()
        reply = json.loads(output.getvalue())
        self.assertEqual(reply["event"], "error")
        self.assertNotIn("fixture-secret-token", output.getvalue())

    def test_mix_settings_parses_categories_and_mix_passes_options_and_append(self):
        website = self.website()
        website.api = unittest.mock.Mock(return_value={
            "settings": {
                "mix_categories": [
                    {
                        "id": "mood",
                        "title": "Настроение",
                        "type": "single",
                        "options": [
                            {"id": "sad", "title": "Грустно", "selected": True},
                            {"id": "happy", "title": "Радостно", "selected": False},
                        ],
                    }
                ]
            }
        })
        mix_id, categories = website.mix_settings("music-key")
        self.assertEqual(mix_id, "vk_mix")
        self.assertEqual(len(categories), 1)
        self.assertEqual(categories[0]["id"], "mood")
        self.assertFalse(categories[0]["multi"])
        self.assertTrue(categories[0]["options"][0]["selected"])

        self.assertEqual(
            web.parse_mix_options({"mood": ["sad"], "bad key!": ["x"], "lang": ["ru"]}),
            {"mood": ["sad"], "lang": ["ru"]},
        )

    def test_set_dislike_retries_invalid_param_variants_and_sends_event(self):
        website = self.website()
        website.music_key = unittest.mock.Mock(return_value="music-key")
        calls = []

        def fake_api(method, params):
            calls.append((method, params))
            if "audio_ids" in params:
                raise web.InvalidParams("invalid audio_ids")
            return 1

        website.api = fake_api
        result_add = website.set_dislike(
            42,
            {"owner": "100", "id": "200", "disliked": True, "account": "42"},
        )
        self.assertEqual(result_add, {"disliked": True})
        self.assertEqual(
            calls,
            [
                ("audio.addDislike", {"audio_ids": "100_200", "access_token": "music-key"}),
                (
                    "audio.addDislike",
                    {"audio_owner_id": "100", "audio_id": "200", "access_token": "music-key"},
                ),
            ],
        )

        calls.clear()
        website.restore = unittest.mock.Mock()
        website.state = unittest.mock.Mock(return_value={"owner": 42, "cookies": []})
        output = io.StringIO()
        with patch.object(sys, "stdout", output):
            website.music(
                {
                    "web_session": {"owner": 42, "cookies": []},
                    "music_key": "music-key",
                    "action": "dislike",
                    "owner": "100",
                    "id": "200",
                    "disliked": False,
                    "account": "42",
                },
            )
        reply = json.loads(output.getvalue())
        self.assertEqual(reply["event"], "dislike")
        self.assertIs(reply["disliked"], False)
        self.assertEqual(calls[0][0], "audio.removeDislike")


if __name__ == "__main__":
    unittest.main()
