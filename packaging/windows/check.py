"""Exercise the packaged Windows runtime and Rust tests without an account."""
import os
import shutil
import subprocess
import sys
import tempfile
import zipfile
from pathlib import Path

from build import NAME, ROOT, digest


def main():
    archive = ROOT / "target/windows" / f"{NAME}.zip"
    if digest(archive) != archive.with_suffix(".zip.sha256").read_text().split()[0]:
        raise ValueError("Invalid ZIP checksum")
    with tempfile.TemporaryDirectory(prefix="Проверка плеера ") as tmp:
        with zipfile.ZipFile(archive) as package:
            package.extractall(tmp)
        app = Path(tmp) / NAME
        env = os.environ.copy()
        env["PATH"] = str(app / "bin") + os.pathsep + env["PATH"]

        def run(*args, data=None):
            subprocess.run(args, cwd=app, env=env, input=data, check=True, timeout=240)

        python = [app / "python/python.exe", "-I", "-B", "-X", "utf8"]
        run(*python, "-c", "import curl_cffi, yt_dlp, ytmusicapi")
        run(*python, "scripts/vk_bridge.py", "--check")
        run(*python, "-c", (
            "import sys; sys.path.insert(0, 'scripts'); import vk_web_bridge as vk; "
            "assert vk.answer_ready(1) and vk.receive()['answer'] == '012345'"
        ), data=b'{"answer":"012345"}\n')
        run(app / "bin/ffmpeg.exe", "-version")
        run(app / "bin/deno.exe", "--version")
        shutil.copyfile(sys.argv[1], app / "tests.exe")
        env["RUST_BACKTRACE"] = "1"
        # Serial output identifies the active test even if native code crashes.
        for flags in ((), ("--ignored",)):
            print("Running", "FFmpeg integration tests" if flags else "unit tests", flush=True)
            run(app / "tests.exe", "--test-threads=1", "--nocapture", *flags)


if __name__ == "__main__":
    main()
