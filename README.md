<div align="center">
  <h1>fkmusic</h1>
  <p>Плеер для ВК Музыки, YouTube Music и SoundCloud на Linux и macOS.</p>
  <img src="assets/demo.png" width="880" alt="Главный экран fkmusic в деморежиме">
</div>

- Поиск, личная музыка, плейлисты, локальное избранное и «fk волна» с объединением площадок.
- Общая очередь для ВК Музыки, YouTube Music и SoundCloud, предзагрузка соседних треков и восстановление позиции.
- Развёрнутый плеер, синхронные тексты с перемоткой по строкам и динамические темы оформления.
- FLAC, когда ВК отдаёт поток в этом формате.
- Одиночный запуск, системный трей, медиа-клавиши, MPRIS на Linux и Now Playing на macOS.

## Установка на Linux

Установщик скачивает исходники, собирает плеер и ставит его в `~/.local/bin`.
Нужны Git, curl, uv, FFmpeg, Rust 1.95 или новее, pkg-config и библиотеки
разработки ALSA и SQLite.

```sh
curl -fsSL https://raw.githubusercontent.com/CastoMayz/fkmusic/main/install.sh | sh
~/.local/bin/fkmusic
```

Эта же команда обновляет плеер. Для демо без аккаунта запусти
`~/.local/bin/fkmusic --demo`.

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
(`WKWebView`), а SoundCloud — через импорт сессии в настройках; сохранённые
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

В демо играет синтетический звук. При проблемах с графикой запусти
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
- **YouTube Music.** Поиск работает без аккаунта. Для личной коллекции войди
  через Google в настройках (на Linux нужны системный Python с PyGObject, GTK 3
  и WebKitGTK 4.1; на macOS используется встроенный `WKWebView`, также доступен
  ручной импорт сессии).
- **SoundCloud.** Поиск и воспроизведение работают без аккаунта. Для лайков и
  плейлистов войди в настройках (через окно входа на Linux или импорт токена).
- Для сохранения сессий на Linux нужен Secret Service и команда `secret-tool`,
  на macOS — Связка ключей.

fkmusic — неофициальный клиент. Изменения в сервисах могут повлиять на вход
и воспроизведение.
