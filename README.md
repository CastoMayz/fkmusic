<div align="center">
  <h1>fkmusic</h1>
  <p>Плеер для ВК Музыки, YouTube Music и SoundCloud на Windows, Linux и macOS.</p>
  <img src="assets/demo.png" width="880" alt="Главный экран fkmusic в деморежиме">
</div>

В fkmusic можно начать с трека из ВК, добавить в очередь альбом с YouTube Music
и закончить сетом с SoundCloud. Всё это можно сохранить в один локальный плейлист.

На главной есть **«fk волна»**. Выбери площадки, с которых хочешь слушать музыку,
или включи волну одного сервиса. Если передумаешь насчёт скрытого трека,
его можно вернуть в разделе **Моя музыка → Дизлайки**.

<img src="assets/player.png" width="880" alt="Развёрнутый плеер fkmusic">

Нажми на обложку внизу, чтобы развернуть плеер. Если у трека есть текст
с синхронизацией, нажми на строку, чтобы перемотать к ней.
В настройках воспроизведения можно выбрать устройство вывода и поставить
таймер сна на 15, 30, 45 или 60 минут.

Плеер запоминает очередь и позицию после закрытия. Для треков из ВК
он выбирает FLAC, если сервис отдаёт запись в этом формате. Управлять
музыкой можно с клавиатуры, через MPRIS на Linux и Now Playing на macOS.

## Горячие клавиши

| Клавиши | Действие |
| --- | --- |
| Пробел | Воспроизведение или пауза |
| ← / → | Перемотка |
| Shift + ← / → | Предыдущий или следующий трек |
| F | Развернуть или свернуть плеер |
| L | Текст песни |
| Q | Очередь |
| Ctrl + K или ⌘ K | Поиск |

## Windows 10 и 11 (x64)

Распакуй `fkmusic-windows-x64.zip` целиком и запусти `fkmusic.exe`.
Рядом с ним должны остаться папки `bin`, `python` и `scripts`.
Если окно не появляется или экран остаётся чёрным, запусти
`fkmusic-software.cmd` для программной отрисовки.

ВК подключается по QR-коду. Для YouTube Music и SoundCloud открой настройки
и импортируй сессию или токен из браузера. Не передавай эти данные другим людям.
Библиотека и настройки хранятся в `%LOCALAPPDATA%\fkmusic`.
Сессии зашифрованы с помощью Windows DPAPI для текущего пользователя.

Архив и контрольная сумма доступны в артефакте `fkmusic-windows-x64`
после успешной сборки [Desktop](https://github.com/CastoMayz/fkmusic/actions/workflows/desktop.yml).
Для самостоятельной сборки нужны Rust 1.95 или новее с MSVC, Visual Studio
Build Tools с компонентами C++, Python 3.11+ и uv.

```powershell
cargo build --release --locked
python packaging/windows/build.py
```

Готовый ZIP появится в `target/windows`.

## Установка на Linux

Установщик скачивает исходники, собирает плеер и ставит его в `~/.local/bin`.
Нужны Git, curl, uv, FFmpeg, Rust 1.95 или новее, pkg-config и библиотеки
разработки ALSA и SQLite.

```sh
curl -fsSL https://raw.githubusercontent.com/CastoMayz/fkmusic/main/install.sh | sh
~/.local/bin/fkmusic
```

Для обновления повтори команду с `curl`. Чтобы добавить fkmusic в меню
приложений, выполни `~/.local/bin/fkmusic --install-desktop`.

Попробовать плеер без аккаунта можно командой `~/.local/bin/fkmusic --demo`.
В демо используются [обложки реальных релизов](assets/demo/README.md).
Вместо записей звучит короткий синтетический сигнал.

Для выбора устройства вывода через PulseAudio или PipeWire
нужны `pactl` и плагин ALSA для PulseAudio.

## Сборка на Mac

Сборки предназначены для macOS 14 и новее, Apple Silicon и Intel.
В архив входят приложение, Python с зависимостями, FFmpeg и Deno.
Готовый архив устанавливается в `~/Applications` без Homebrew и Xcode.

Чтобы собрать архив на Mac, запусти `./packaging/macos/build.sh`.
Понадобятся Rust 1.95, uv и инструменты командной строки Xcode. Для установки
возьми архив из `target/macos` и файл `.zip.sha256` рядом с ним.

```sh
sh install-macos.sh target/macos/fkmusic-macos-arm64.zip
open "$HOME/Applications/fkmusic.app"
```

Для Intel выбери `fkmusic-macos-x86_64.zip`. После публикации архивов и их
контрольных сумм в GitHub Releases установка и обновление будут доступны
командой

```sh
curl -fsSL https://raw.githubusercontent.com/CastoMayz/fkmusic/main/install-macos.sh | sh
```

ВК подключается по QR, YouTube Music — через встроенное окно входа Google
(`WKWebView`), а SoundCloud — через импорт сессии в настройках. Сохранённые
сессии хранятся в Связке ключей. Плеером можно управлять из строки меню и
системных контролов macOS (Now Playing).

Локально собранный архив имеет ad-hoc подпись, поэтому macOS может показать
предупреждение Gatekeeper.

## Сборка вручную на Linux

Для сборки нужны Rust 1.95 или новее, pkg-config и библиотеки разработки ALSA и SQLite.

```sh
cargo build --release --locked
./target/release/fkmusic --demo
```

При проблемах с графикой запусти
`ICED_BACKEND=tiny-skia ./target/release/fkmusic --demo`.

## Подключить музыку

Для работы с сервисами нужны FFmpeg и curl, для YouTube Music также
[Deno или Node.js](https://github.com/yt-dlp/yt-dlp/wiki/EJS). При ручной
сборке создай Python-окружения с помощью [uv](https://docs.astral.sh/uv/).

```sh
uv venv .local/vk
uv pip install --python .local/vk/bin/python -r requirements-vk.txt
uv venv .local/youtube
uv pip install --python .local/youtube/bin/python -r requirements-youtube.txt
./target/release/fkmusic
```

- **ВК Музыка.** В настройках выбери вход по QR и подтверди его в приложении ВК.
- **YouTube Music.** Поиск работает без аккаунта. Для личной коллекции на Windows импортируй сессию из браузера.
  На Linux и macOS войди через Google в настройках (на Linux нужны системный Python с PyGObject, GTK 3
  и WebKitGTK 4.1, на macOS используется встроенный `WKWebView`, также доступен
  ручной импорт сессии).
- **SoundCloud.** Поиск и воспроизведение работают без аккаунта. Для лайков и
  плейлистов войди в настройках (через окно входа на Linux или импорт токена).
- Для сохранения сессий на Linux нужен Secret Service и команда `secret-tool`,
  на macOS — Связка ключей.

fkmusic — неофициальный клиент. Изменения в сервисах могут повлиять на вход
и воспроизведение.
