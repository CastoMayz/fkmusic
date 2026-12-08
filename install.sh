#!/bin/sh
set -eu

fail() {
    printf 'fkmusic: %s\n' "$*" >&2
    exit 1
}

cleanup() {
    if [ -n "$work_dir" ]; then
        rm -rf -- "$work_dir"
    fi
    if [ -n "$link_dir" ]; then
        rm -rf -- "$link_dir"
    fi
    if [ -n "$release_dir" ] && [ "$keep_release" = no ]; then
        rm -rf -- "$release_dir"
    fi
}

main() {
    [ "$(uname -s)" = Linux ] || fail 'Установщик предназначен для Linux.'
    [ "$(id -u)" -ne 0 ] || fail 'Запусти установщик от своего пользователя.'
    : "${HOME:?Не задан HOME}"

    for command_name in git cargo rustc pkg-config uv curl ffmpeg; do
        command -v "$command_name" >/dev/null 2>&1 || fail "Установи $command_name и повтори запуск."
    done
    pkg-config --exists alsa sqlite3 || fail 'Нужны библиотеки разработки ALSA и SQLite для pkg-config.'

    bin_dir="$HOME/.local/bin"
    install_dir="$HOME/.local/opt/fkmusic"
    launcher="$bin_dir/fkmusic"

    if [ -e "$launcher" ] || [ -L "$launcher" ]; then
        case "$(readlink "$launcher" 2>/dev/null || true)" in
            "$install_dir"/release.*/fkmusic) ;;
            *) fail "$launcher уже существует. Освободи этот путь и повтори запуск." ;;
        esac
    fi

    work_dir=''
    link_dir=''
    release_dir=''
    keep_release=no
    trap cleanup EXIT
    trap 'exit 130' INT
    trap 'exit 143' TERM
    trap 'exit 129' HUP

    mkdir -p -- "$bin_dir" "$install_dir"
    work_dir=$(mktemp -d)
    printf 'Скачиваю исходники fkmusic…\n'
    git clone --quiet --depth 1 --branch main https://github.com/CastoMayz/fkmusic.git "$work_dir/source"

    (
        cd "$work_dir/source"
        cargo build --release --locked --target-dir "${CARGO_TARGET_DIR:-target}"
    )
    case "${CARGO_TARGET_DIR:-target}" in
        /*) target_dir="$CARGO_TARGET_DIR" ;;
        *) target_dir="$work_dir/source/${CARGO_TARGET_DIR:-target}" ;;
    esac

    release_dir=$(mktemp -d "$install_dir/release.XXXXXXXX")
    install -m 755 -- "$target_dir/release/fkmusic" "$release_dir/fkmusic"
    printf 'Устанавливаю Python-зависимости…\n'
    for service in vk youtube; do
        venv="$release_dir/.local/$service"
        uv venv "$venv"
        uv pip install --python "$venv/bin/python" -r "$work_dir/source/requirements-$service.txt"
    done

    link_dir=$(mktemp -d "$bin_dir/.fkmusic.XXXXXXXX")
    ln -s -- "$release_dir/fkmusic" "$link_dir/fkmusic"
    keep_release=yes
    if ! mv -Tf -- "$link_dir/fkmusic" "$launcher"; then
        keep_release=no
        fail 'Не удалось обновить ссылку запуска.'
    fi
    printf '\nУстановлено. Запуск: %s\n' "$launcher"
    printf 'Демо без аккаунта: %s --demo\n' "$launcher"
}

main "$@"
