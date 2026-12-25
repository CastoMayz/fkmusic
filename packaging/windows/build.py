"""Build an x64 portable distribution from a compiled Windows executable."""
import argparse
import hashlib
import shutil
import subprocess
import tarfile
import tempfile
import urllib.request
import zipfile
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
BRIDGES = ("vk", "vk_web", "soundcloud", "youtube", "lyrics")
NAME = "fkmusic-windows-x64"


def digest(path):
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def download(path, url, expected):
    urllib.request.urlretrieve(url, path)
    if digest(path) != expected:
        raise ValueError(f"Checksum mismatch: {path.name}")
    return path


def bundle(executable, work):
    app = work / NAME
    python = app / "python"
    tools = app / "bin"
    tools.mkdir(parents=True)
    (app / "scripts").mkdir()
    shutil.copyfile(executable, app / "fkmusic.exe")
    shutil.copyfile(ROOT / "LICENSE", app / "LICENSE")
    for name in BRIDGES:
        shutil.copy(ROOT / "scripts" / f"{name}_bridge.py", app / "scripts")

    embedded = download(work / "python.zip",
        "https://www.python.org/ftp/python/3.13.12/python-3.13.12-embed-amd64.zip",
        "76f238f606250c87c6beac75dccd35ee99070a13490555936abb6cb64ecce3d0")
    with zipfile.ZipFile(embedded) as archive:
        archive.extractall(python)
    (python / "python313._pth").write_text("python313.zip\n.\nLib/site-packages\nimport site\n", encoding="ascii")
    packages = python / "Lib" / "site-packages"
    subprocess.run([
        "uv", "pip", "install", "--target", str(packages), "--python-version", "3.13",
        "--python-platform", "windows", "--only-binary", ":all:", "--link-mode", "copy",
        "-r", str(ROOT / "requirements-vk.txt"), "-r", str(ROOT / "requirements-youtube.txt"),
        "imageio-ffmpeg==0.6.0",
    ], check=True)
    # Generated console entry points contain the build host's interpreter path.
    for folder in ("bin", "Scripts", "__pycache__"):
        if (packages / folder).exists():
            shutil.rmtree(packages / folder)
    (packages / ".lock").unlink(missing_ok=True)
    ffmpeg, = (packages / "imageio_ffmpeg/binaries").glob("ffmpeg*.exe")
    if digest(ffmpeg) != "2ce797a0f88d7f067180338fb227f7b1928ea727bd9a4d7a1d022f7c52af71a3":
        raise ValueError("Unexpected FFmpeg binary")
    ffmpeg.rename(tools / "ffmpeg.exe")
    deno = download(work / "deno.tgz",
        "https://registry.npmjs.org/@deno/win32-x64/-/win32-x64-2.9.10.tgz",
        "16075444f8f2e0a6a2d8b4774d26d19c16bc2117555ec7360820c3737458e582")
    with tarfile.open(deno) as archive:
        with archive.extractfile("package/deno.exe") as src, (tools / "deno.exe").open("wb") as dest:
            shutil.copyfileobj(src, dest)
    download(app / "DENO-LICENSE.txt",
        "https://raw.githubusercontent.com/denoland/deno/v2.9.10/LICENSE.md",
        "f62497fffecc0852960c8d3e6934b9db86d16396e9b604072e923892cae3a588")
    (app / "fkmusic-software.cmd").write_text(
        '@echo off\nsetlocal\nset "ICED_BACKEND=tiny-skia"\nstart "" "%~dp0fkmusic.exe"\n',
        encoding="ascii", newline="\r\n")
    (app / "THIRD-PARTY.txt").write_text(
        "Python 3.13.12: python/LICENSE.txt\n"
        "Python packages: python/Lib/site-packages/*.dist-info\n"
        "FFmpeg 7.1: https://ffmpeg.org/releases/ffmpeg-7.1.tar.xz\n"
        "Binary: https://pypi.org/project/imageio-ffmpeg/0.6.0/ (see ffmpeg -L and -buildconf)\n"
        "Deno 2.9.10: https://github.com/denoland/deno/blob/v2.9.10/LICENSE.md\n",
        encoding="utf-8")
    return app


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("executable", type=Path, nargs="?", default=ROOT / "target/release/fkmusic.exe")
    args = parser.parse_args()
    output = ROOT / "target/windows"
    output.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=output) as tmp:
        app = bundle(args.executable, Path(tmp))
        archive = Path(shutil.make_archive(str(output / NAME), "zip", app.parent, app.name))
        archive.with_suffix(".zip.sha256").write_text(f"{digest(archive)}  {archive.name}\n", encoding="ascii")
        print(archive)


if __name__ == "__main__":
    main()
