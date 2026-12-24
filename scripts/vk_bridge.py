"""Local JSON-lines adapter for vkpymusic. stdout is reserved for reply messages."""

import contextlib
import json
import logging
import sys
from types import ModuleType

wire = sys.stdout


def receive():
    return json.loads(sys.stdin.readline())


def send(event, **fields):
    print(json.dumps({"event": event, **fields}), file=wire, flush=True)


def challenge(prompt):
    send("challenge", prompt=prompt)
    answer = receive()["answer"]
    if not isinstance(answer, str) or not answer.strip():
        raise ValueError("empty challenge answer")
    return answer.strip()


def authenticate(request, api, client):
    # vkpymusic 4.0.2 calls validatePhone before prompting for every type of 2FA.
    # SMS and authenticator codes are entered directly; only call verification needs that request.
    prompts = {
        "sms": "Введи код из SMS", "2fa_sms": "Введи код из SMS",
        "2fa_app": "Введи код из приложения подтверждения",
        "2fa_callreset": "Введи последние четыре цифры номера звонка от ВК",
    }
    code = None
    prompt = None
    for attempt in range(4):
        login = api.VkApiRequestBuilder.build_req_auth(
            login=request["login"], password=request["password"], client=client, code=code,
        )
        try:
            reply = api.make_request(login)
        except api.VkApiException as error:
            details = error.details if isinstance(error.details, dict) else {}
            reason = details.get("error")
            if reason == "need_validation":
                validation = details.get("validation_type")
                prompt = prompts.get(validation)
                if prompt is None:
                    send("error", message="ВК запросил способ подтверждения, который пока не поддерживается.")
                    return
                if validation == "2fa_callreset" and code is None:
                    sid = details.get("validation_sid")
                    if not sid:
                        send("error", message="ВК не предоставил данные для подтверждения звонком.")
                        return
                    try:
                        api.make_request(api.VkApiRequestBuilder.build_req_2fa_code(client=client, sid=sid))
                    except api.VkApiException:
                        send("error", message="ВК не смог начать подтверждение звонком.")
                        return
            elif reason == "invalid_request" and prompt is not None and code is not None:
                pass
            elif reason == "need_captcha":
                send("error", message="ВК запросил CAPTCHA. Этот вариант входа пока не поддерживается.")
                return
            elif reason == "invalid_client":
                send("error", message="ВК отклонил логин или пароль.")
                return
            elif reason == "9;Flood control" or details.get("error_type") == "password_bruteforce_attempt":
                send("error", message="ВК ограничил попытки входа. Попробуй позже.")
                return
            else:
                send("error", message="ВК отклонил вход до получения кода подтверждения.")
                return
        else:
            token = reply.data.get("access_token") if isinstance(reply.data, dict) else None
            if isinstance(token, str) and token:
                send("session", token=token, agent=client.user_agent)
            else:
                send("error", message="ВК не выдал токен сессии.")
            return
        if attempt == 3:
            break
        code = challenge(prompt if code is None else f"ВК отклонил код. {prompt}")
    send("error", message="ВК не принял код подтверждения после трёх попыток.")


def handle(request, Service, api, client):
    action = request["action"]
    if action == "authenticate":
        authenticate(request, api, client)
        return

    service = Service(request["agent"], request["token"])
    if action == "profile":
        profile_request = api.VkApiRequestBuilder.build_req_get_profile_info()
        service.fill_user_agent_and_token(profile_request)
        data = api.make_request(profile_request).data
        if not isinstance(data, dict):
            send("error", message="ВК не вернул профиль.")
            return
        profile = data.get("response", data)
        name = " ".join(filter(None, (profile.get("first_name"), profile.get("last_name"))))
        send("profile", name=name or "Аккаунт ВК", artwork=profile.get("photo_100") or profile.get("photo"))
    elif action == "search":
        songs = service.search_songs_by_text(request["query"], 50)
        send("tracks", tracks=[{
            "owner": song.owner_id, "id": song.track_id, "title": song.title,
            "artist": song.artist, "seconds": song.duration,
        } for song in songs[:50]])
    elif action == "resolve":
        tracks = service.get_songs_by_id([f'{request["owner"]}_{request["id"]}'])
        for song in tracks:
            if str(song.owner_id) == request["owner"] and str(song.track_id) == request["id"] and song.url:
                send("stream", url=song.url)
                return
        send("error", message="ВК не предоставил поток для этой записи.")
    else:
        send("error", message="Неизвестная команда адаптера ВК.")


def main():
    check = sys.argv[1:] == ["--check"]
    logging.disable(logging.CRITICAL)
    # The upstream defaults create a disk log during import. Route this child’s
    # library loggers to the disabled standard logger instead.
    logger = ModuleType("vkpymusic.utils.logger")
    logger.create_logger = lambda name, *args, **kwargs: logging.getLogger(name)
    sys.modules[logger.__name__] = logger
    with contextlib.redirect_stdout(sys.stderr):
        try:
            from vkpymusic import Service, vk_api
            from vkpymusic.client import VkMobileClient
        except ImportError:
            if check:
                raise SystemExit(1) from None
            send("error", message="Адаптер ВК не установлен. См. инструкции в README.")
            return
        if check:
            print(sys.version.split()[0], file=wire)
            return
        try:
            handle(receive(), Service, vk_api, VkMobileClient)
        except vk_api.VkApiException as error:
            code = error.error_code
            if str(code) == "5":
                send("expired")
            else:
                safe_code = f" Код VK API {code}." if type(code) is int else ""
                send("error", message=f"ВК отклонил запрос.{safe_code}")
        except Exception:
            send("error", message="Не удалось выполнить запрос к ВК. Проверь соединение и повтори.")


if __name__ == "__main__":
    main()
