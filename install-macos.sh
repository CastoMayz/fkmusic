#!/bin/sh
set -eu

fail() {
    printf 'fkmusic: %s\n' "$*" >&2
    exit 1
}

[ "$(uname -s)" = Darwin ] || fail 'Этот установщик предназначен для macOS.'
[ "$(id -u)" -ne 0 ] || fail 'Запусти установщик от своего пользователя.'
[ "$#" -le 1 ] || fail 'Укажи путь к локальному архиву или запусти без аргументов.'
os_version=$(/usr/bin/sw_vers -productVersion)
[ "${os_version%%.*}" -ge 14 ] || fail 'Нужна macOS 14 или новее.'
arch=$(uname -m)
if [ "$(sysctl -in sysctl.proc_translated)" = 1 ]; then
    arch=arm64
fi
case "$arch" in
    arm64|x86_64) ;;
    *) fail "Неподдерживаемая архитектура: $arch." ;;
esac

archive="fkmusic-macos-$arch.zip"
applications="$HOME/Applications"
app="$applications/fkmusic.app"
lock="$applications/.fkmusic-install.lock"
mkdir -p "$applications"
mkdir "$lock" || fail 'Другая установка уже заняла каталог.'
work=''
cleanup() {
    if [ -n "$work" ]; then
        if [ -d "$work/previous.app" ] && [ ! -e "$app" ]; then
            if ! mv "$work/previous.app" "$app"; then
                printf 'Резервная копия осталась в %s\n' "$work/previous.app" >&2
                rmdir "$lock"
                return
            fi
        fi
        rm -rf "$work"
    fi
    rmdir "$lock"
}
trap cleanup EXIT
trap 'exit 130' INT
trap 'exit 143' TERM
trap 'exit 129' HUP
work=$(mktemp -d "$applications/.fkmusic.XXXXXXXX")

if [ "$#" -eq 1 ]; then
    case "$1" in
        /*) local_archive=$1 ;;
        *) local_archive="$PWD/$1" ;;
    esac
    cp "$local_archive" "$work/$archive"
    cp "$local_archive.sha256" "$work/$archive.sha256"
else
    url="https://github.com/CastoMayz/fkmusic/releases/latest/download"
    printf 'Скачиваю сборку fkmusic для %s…\n' "$arch"
    for file in "$archive" "$archive.sha256"; do
        curl -fsSL "$url/$file" -o "$work/$file" ||
            fail 'Архив для macOS ещё не опубликован. Можно указать локальный архив с файлом .sha256.'
    done
fi
expected=$(awk 'NR == 1 {print $1; exit}' "$work/$archive.sha256")
actual=$(shasum -a 256 "$work/$archive" | awk '{print $1}')
[ "$expected" = "$actual" ] || fail 'Контрольная сумма архива не совпала.'
/usr/bin/ditto -x -k "$work/$archive" "$work"
candidate="$work/fkmusic.app"
/usr/bin/codesign --verify --deep --strict "$candidate"
identifier=$(/usr/libexec/PlistBuddy -c 'Print :CFBundleIdentifier' "$candidate/Contents/Info.plist")
[ "$identifier" = io.github.castomayz.fkmusic ] || fail 'В архиве отсутствует приложение fkmusic.'
/usr/bin/file -b "$candidate/Contents/MacOS/fkmusic" | grep -qw "$arch" ||
    fail 'Архитектура приложения не совпадает с архитектурой Mac.'

if [ -e "$app" ] || [ -L "$app" ]; then
    [ ! -L "$app" ] || fail "Путь $app уже занят ссылкой."
    previous_id=$(/usr/libexec/PlistBuddy -c 'Print :CFBundleIdentifier' "$app/Contents/Info.plist" 2>/dev/null) ||
        fail "Путь $app уже занят."
    [ "$previous_id" = "$identifier" ] || fail "Путь $app занят другим приложением."
    mv "$app" "$work/previous.app"
fi
mv "$candidate" "$app"
printf '\nУстановлено. Приложение доступно в %s\n' "$app"
