"""Use fkmusic's own WebKit profile to connect a SoundCloud account automatically."""

import json
import os
import re
import sys
from pathlib import Path
from urllib.parse import parse_qsl, urlencode, urlsplit, urlunsplit

HOME = "https://soundcloud.com"
SIGN_IN = "https://soundcloud.com/signin"
OAUTH_TOKEN = re.compile(r"[A-Za-z0-9._~+/=-]{12,4096}")
IFRAME_PROBE_JS = """
    (() => {
        const frame = document.querySelector('iframe[src^="https://secure.soundcloud.com/"]');
        return frame ? frame.src : '';
    })()
"""


def soundcloud_origin(uri):
    url = urlsplit(uri or "")
    host = (url.hostname or "").lower()
    return url.scheme == "https" and (host == "soundcloud.com" or host == "m.soundcloud.com")


def is_signin_page(uri):
    url = urlsplit(uri or "")
    host = (url.hostname or "").lower()
    return url.scheme == "https" and host == "soundcloud.com" and url.path.rstrip("/") == "/signin"


def unwrap_auth_iframe_url(uri):
    url = urlsplit(uri or "")
    if url.scheme != "https" or (url.hostname or "").lower() != "secure.soundcloud.com":
        return None
    query = [(k, v) for k, v in parse_qsl(url.query, keep_blank_values=True) if k != "embedded_in_iframe"]
    return urlunsplit((url.scheme, url.netloc, url.path, urlencode(query), url.fragment))


def session_config(cookies):
    for cookie in cookies:
        if cookie.get_name() == "oauth_token":
            value = (cookie.get_value() or "").strip()
            if OAUTH_TOKEN.fullmatch(value) and not any(ch in value for ch in ";\r\n\x00"):
                return {"oauth_token": value}
    return None


def open_login(profile):
    os.environ.setdefault("WEBKIT_DISABLE_DMABUF_RENDERER", "1")
    try:
        import gi

        gi.require_version("Gtk", "3.0")
        gi.require_version("WebKit2", "4.1")
        from gi.repository import GLib, Gtk, WebKit2
    except (ImportError, ValueError):
        return {"error": "Для окна входа нужны WebKitGTK 4.1, GTK 3 и PyGObject. См. README."}

    if not Gtk.init_check()[0]:
        return {"error": "Не удалось открыть окно входа. Проверь графическую сессию Linux."}
    profile.mkdir(mode=0o700, parents=True, exist_ok=True)
    if profile.is_symlink() or profile.stat().st_uid != os.getuid():
        return {"error": "Каталог профиля входа SoundCloud недоступен."}
    profile.chmod(0o700)
    cookie_file = profile / "cookies.sqlite"
    use_saved_profile = cookie_file.is_file()
    manager = WebKit2.WebsiteDataManager(
        base_data_directory=str(profile / "data"),
        base_cache_directory=str(profile / "cache"),
    )
    if hasattr(manager, "set_itp_enabled"):
        manager.set_itp_enabled(False)
    context = WebKit2.WebContext.new_with_website_data_manager(manager)
    cookies = manager.get_cookie_manager()
    cookies.set_persistent_storage(str(cookie_file), WebKit2.CookiePersistentStorage.SQLITE)
    cookies.set_accept_policy(WebKit2.CookieAcceptPolicy.ALWAYS)
    web = WebKit2.WebView.new_with_context(context)
    settings = web.get_settings()
    settings.set_javascript_can_open_windows_automatically(True)

    window = Gtk.Window(title="Вход в SoundCloud — fkmusic")
    window.set_default_size(1050, 760)
    layout = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=8)
    navigation_bar = Gtk.Box(spacing=8, margin=10)
    address = Gtk.Label(label="", selectable=True, xalign=0)
    reload = Gtk.Button(label="Обновить")
    cancel = Gtk.Button(label="Отмена")
    navigation_bar.pack_start(address, True, True, 0)
    navigation_bar.pack_end(cancel, False, False, 0)
    navigation_bar.pack_end(reload, False, False, 0)
    status_bar = Gtk.Box(spacing=8, margin_left=10, margin_right=10, margin_bottom=4)
    label = Gtk.Label(label="Войди в SoundCloud — окно закроется автоматически после входа.")
    label.set_xalign(0)
    label.set_line_wrap(True)
    status_bar.pack_start(label, True, True, 0)
    layout.pack_start(navigation_bar, False, False, 0)
    layout.pack_start(status_bar, False, False, 0)
    layout.pack_start(web, True, True, 0)
    window.add(layout)
    result = {}
    popups = []
    state = {
        "unwrapped": False,
        "probe_source": None,
        "cookie_poll": None,
        "checking": False,
        "closed": False,
    }

    def stop_timers():
        for key in ("probe_source", "cookie_poll"):
            if state[key] is not None:
                GLib.source_remove(state[key])
                state[key] = None

    def close_window():
        if state["closed"]:
            return False
        state["closed"] = True
        stop_timers()
        web.stop_loading()
        window.destroy()
        return False

    def cookies_loaded(manager, reply):
        state["checking"] = False
        if state["closed"]:
            return
        try:
            data = session_config(manager.get_cookies_finish(reply))
        except GLib.Error:
            data = None
        if data is not None:
            result["session"] = data
            label.set_text("Вход выполнен, подключаем SoundCloud…")
            GLib.idle_add(close_window)

    def check_session():
        if state["closed"] or state["checking"]:
            return not state["closed"]
        state["checking"] = True
        cookies.get_cookies(HOME, None, cookies_loaded)
        return True

    def probe_auth_iframe():
        uri = web.get_uri() or ""
        if state["closed"] or state["unwrapped"] or not is_signin_page(uri):
            state["probe_source"] = None
            return False

        def on_eval(view, reply):
            if state["closed"]:
                return
            try:
                raw = view.evaluate_javascript_finish(reply).to_string()
            except (GLib.Error, TypeError, ValueError):
                return
            direct = unwrap_auth_iframe_url(raw)
            if direct and not state["unwrapped"]:
                state["unwrapped"] = True
                if state["probe_source"] is not None:
                    GLib.source_remove(state["probe_source"])
                    state["probe_source"] = None
                label.set_text("Открываем форму входа SoundCloud…")
                view.load_uri(direct)

        web.evaluate_javascript(IFRAME_PROBE_JS, -1, None, None, None, on_eval)
        return True

    def navigation(view, event):
        uri = view.get_uri() or ""
        if event == WebKit2.LoadEvent.FINISHED:
            if is_signin_page(uri) and not state["unwrapped"]:
                label.set_text("Загружаем форму входа SoundCloud…")
                if state["probe_source"] is None:
                    state["probe_source"] = GLib.timeout_add(400, probe_auth_iframe)
                return
            if (urlsplit(uri).hostname or "").lower() == "secure.soundcloud.com":
                label.set_text("Войди в свой аккаунт — окно закроется автоматически после входа.")
            elif soundcloud_origin(uri):
                label.set_text("Проверяем сессию SoundCloud…")
                check_session()

    def decide_policy(_, decision, kind):
        if kind in (
            WebKit2.PolicyDecisionType.NAVIGATION_ACTION,
            WebKit2.PolicyDecisionType.NEW_WINDOW_ACTION,
        ):
            uri = decision.get_navigation_action().get_request().get_uri()
            scheme = urlsplit(uri or "").scheme
            if uri != "about:blank" and scheme not in ("https", "blob"):
                decision.ignore()
                return True
        return False

    def create_popup(parent_view, _navigation_action):
        popup_view = WebKit2.WebView.new_with_related_view(parent_view)
        popup_view.get_settings().set_javascript_can_open_windows_automatically(True)
        popup_window = Gtk.Window(title="Авторизация — SoundCloud")
        popup_window.set_transient_for(window)
        popup_window.set_default_size(540, 680)
        popup_window.add(popup_view)

        def close_popup(*_):
            if popup_window in popups:
                popups.remove(popup_window)
            popup_window.destroy()

        popup_view.connect("ready-to-show", lambda _: popup_window.show_all())
        popup_view.connect("close", close_popup)
        popup_view.connect("decide-policy", decide_policy)
        popups.append(popup_window)
        return popup_view

    def show_address(view, _):
        uri = urlsplit(view.get_uri() or "")
        address.set_text(f"{uri.scheme}://{uri.netloc}" if uri.netloc else "")

    def on_destroy(_):
        state["closed"] = True
        stop_timers()
        for popup in list(popups):
            popup.destroy()
        Gtk.main_quit()

    def on_reload(_):
        state["unwrapped"] = False
        web.reload()

    reload.connect("clicked", on_reload)
    cancel.connect("clicked", lambda _: window.destroy())
    window.connect("destroy", on_destroy)
    web.connect("load-changed", navigation)
    web.connect("notify::uri", show_address)
    web.connect("decide-policy", decide_policy)
    web.connect("create", create_popup)
    cookies.connect("changed", lambda _: check_session())
    window.show_all()
    state["cookie_poll"] = GLib.timeout_add(600, check_session)
    if use_saved_profile:
        GLib.idle_add(lambda: (check_session(), False)[1])
    web.load_uri(HOME if use_saved_profile else SIGN_IN)
    Gtk.main()
    while Gtk.events_pending():
        Gtk.main_iteration()
    return result


if __name__ == "__main__":
    os.umask(0o077)
    try:
        reply = open_login(Path(sys.argv[1]))
    except (OSError, RuntimeError, TypeError):
        reply = {"error": "Не удалось запустить окно входа SoundCloud."}
    print(json.dumps(reply, ensure_ascii=False), flush=True)
    # WebKitGTK 2.54 + PyGObject can SIGSEGV inside g_object_unref during Python GC teardown.
    os._exit(0)
