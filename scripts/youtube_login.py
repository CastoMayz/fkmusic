"""Use fkmusic's own WebKit profile to connect a YouTube Music account automatically."""

import json
import os
import re
import sys
from pathlib import Path
from urllib.parse import urlsplit

MUSIC = "https://music.youtube.com"
SIGN_IN = "https://accounts.google.com/ServiceLogin?continue=https%3A%2F%2Fmusic.youtube.com"
PAGE_CONFIG = """
    (() => {
        if (location.origin !== 'https://music.youtube.com') return null;
        const get = key => window.ytcfg?.get?.(key) ?? window.yt?.config_?.[key];
        const loggedIn = get('LOGGED_IN');
        return JSON.stringify({
            logged_in: loggedIn === true,
            visitor: get('VISITOR_DATA') ?? '',
            account: String(get('SESSION_INDEX') ?? 0),
            page_id: String(get('DELEGATED_SESSION_ID') ?? '')
        });
    })()
"""


def music_origin(uri):
    url = urlsplit(uri or "")
    return url.scheme == "https" and url.netloc == "music.youtube.com"


def session_config(cookies, page, user_agent):
    if page.get("logged_in") is False:
        return None
    scoped = {}
    for cookie in cookies:
        name, value = cookie.get_name(), cookie.get_value()
        if re.fullmatch(r"[A-Za-z0-9_\-]+", name) and not any(ch in value for ch in ";\r\n\x00"):
            scoped.setdefault(name, value)
    if not scoped.get("__Secure-3PAPISID"):
        return None
    data = {
        "cookie": "; ".join(f"{key}={value}" for key, value in scoped.items()),
        "user-agent": user_agent,
        "x-goog-authuser": "0",
    }
    for key, pattern, target in (
        ("account", r"[0-9]{1,3}", "x-goog-authuser"),
        ("visitor", r"[A-Za-z0-9_\-=%]{1,512}", "x-goog-visitor-id"),
        ("page_id", r"[0-9]{1,40}", "youtube-page-id"),
    ):
        value = page.get(key)
        if isinstance(value, str) and re.fullmatch(pattern, value):
            data[target] = value
    return data


def open_login(profile):
    os.environ.setdefault("WEBKIT_DISABLE_DMABUF_RENDERER", "1")
    os.environ.setdefault("WEBKIT_DISABLE_COMPOSITING_MODE", "1")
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
        return {"error": "Каталог профиля входа YouTube Music недоступен."}
    profile.chmod(0o700)
    cookie_file = profile / "cookies.sqlite"
    use_saved_profile = cookie_file.is_file()
    manager = WebKit2.WebsiteDataManager(
        base_data_directory=str(profile / "data"),
        base_cache_directory=str(profile / "cache"),
    )
    context = WebKit2.WebContext.new_with_website_data_manager(manager)
    cookies = manager.get_cookie_manager()
    cookies.set_persistent_storage(str(cookie_file), WebKit2.CookiePersistentStorage.SQLITE)
    web = WebKit2.WebView.new_with_context(context)
    window = Gtk.Window(title="Вход в YouTube Music — fkmusic")
    window.set_default_size(1050, 740)
    layout = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=8)
    navigation_bar = Gtk.Box(spacing=8, margin=10)
    address = Gtk.Label(label="", selectable=True, xalign=0)
    reload = Gtk.Button(label="Обновить")
    cancel = Gtk.Button(label="Отмена")
    navigation_bar.pack_start(address, True, True, 0)
    navigation_bar.pack_end(cancel, False, False, 0)
    navigation_bar.pack_end(reload, False, False, 0)
    status_bar = Gtk.Box(spacing=8, margin_left=10, margin_right=10, margin_bottom=4)
    label = Gtk.Label(label="Войди через Google — окно закроется автоматически после входа.")
    label.set_xalign(0)
    label.set_line_wrap(True)
    status_bar.pack_start(label, True, True, 0)
    layout.pack_start(navigation_bar, False, False, 0)
    layout.pack_start(status_bar, False, False, 0)
    layout.pack_start(web, True, True, 0)
    window.add(layout)
    result = {}
    state = {"checking": False, "closed": False, "poll": None}

    def stop_poll():
        if state["poll"] is not None:
            GLib.source_remove(state["poll"])
            state["poll"] = None

    def close_window():
        if state["closed"]:
            return False
        state["closed"] = True
        stop_poll()
        web.stop_loading()
        window.destroy()
        return False

    def cookies_loaded(manager, reply, page):
        state["checking"] = False
        if state["closed"] or not music_origin(web.get_uri()) or web.is_loading():
            return
        try:
            data = session_config(
                manager.get_cookies_finish(reply),
                page,
                web.get_settings().get_user_agent(),
            )
        except GLib.Error:
            data = None
        if data is not None:
            result["session"] = data
            label.set_text("Вход выполнен, подключаем YouTube Music…")
            GLib.idle_add(close_window)

    def page_loaded(view, reply):
        if state["closed"]:
            state["checking"] = False
            return
        try:
            page = json.loads(view.evaluate_javascript_finish(reply).to_string())
        except (GLib.Error, TypeError, ValueError):
            page = None
        if not isinstance(page, dict) or not music_origin(view.get_uri()) or view.is_loading():
            state["checking"] = False
            return
        if page.get("logged_in") is not True:
            state["checking"] = False
            return
        cookies.get_cookies(MUSIC, None, cookies_loaded, page)

    def check_session():
        if state["closed"]:
            return False
        if state["checking"] or not music_origin(web.get_uri()) or web.is_loading():
            return True
        state["checking"] = True
        web.evaluate_javascript(PAGE_CONFIG, -1, None, MUSIC, None, page_loaded)
        return True

    def navigation(view, event):
        if event == WebKit2.LoadEvent.FINISHED and music_origin(view.get_uri()):
            label.set_text("Проверяем сессию YouTube Music…")
            check_session()

    def decide_policy(_, decision, kind):
        if kind in (
            WebKit2.PolicyDecisionType.NAVIGATION_ACTION,
            WebKit2.PolicyDecisionType.NEW_WINDOW_ACTION,
        ):
            uri = decision.get_navigation_action().get_request().get_uri()
            if uri != "about:blank" and urlsplit(uri).scheme != "https":
                decision.ignore()
                return True
        return False

    def show_address(view, _):
        uri = urlsplit(view.get_uri() or "")
        address.set_text(f"{uri.scheme}://{uri.netloc}" if uri.netloc else "")

    def on_destroy(_):
        state["closed"] = True
        stop_poll()
        Gtk.main_quit()

    reload.connect("clicked", lambda _: web.reload())
    cancel.connect("clicked", lambda _: window.destroy())
    window.connect("destroy", on_destroy)
    web.connect("load-changed", navigation)
    web.connect("notify::uri", show_address)
    web.connect("decide-policy", decide_policy)
    window.show_all()
    state["poll"] = GLib.timeout_add(600, check_session)
    web.load_uri(MUSIC if use_saved_profile else SIGN_IN)
    Gtk.main()
    while Gtk.events_pending():
        Gtk.main_iteration()
    return result


if __name__ == "__main__":
    os.umask(0o077)
    try:
        reply = open_login(Path(sys.argv[1]))
    except (OSError, RuntimeError, TypeError):
        reply = {"error": "Не удалось запустить окно входа YouTube Music."}
    print(json.dumps(reply, ensure_ascii=False), flush=True)
    # WebKitGTK 2.54 + PyGObject can SIGSEGV inside g_object_unref during Python GC teardown.
    os._exit(0)
