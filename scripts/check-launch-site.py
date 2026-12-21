"""Fail fast before uploading the standalone Pages artifact."""
import json
from html.parser import HTMLParser
from pathlib import Path
import re
import subprocess
import sys
from urllib.parse import unquote, urlsplit


class Page(HTMLParser):
    def __init__(self, path):
        super().__init__()
        self.refs = []
        self.anchor_ids = set()
        self.videos = 0
        self.feed(path.read_text(encoding="utf-8"))

    def handle_starttag(self, tag, attrs):
        data = dict(attrs)
        if data.get("id"):
            self.anchor_ids.add(data["id"])
        if tag == "video":
            self.videos += 1
        for attr in ("src", "href", "poster"):
            if data.get(attr):
                self.refs.append((tag, attr, data[attr]))


def check_film(root, name, low, high):
    video = root / f"assets/{name}.mp4"
    assert 100_000 < video.stat().st_size < 40_000_000, f"unexpected {name} film size"
    result = json.loads(subprocess.check_output([
        "ffprobe", "-v", "error", "-show_streams", "-show_format", "-of", "json", video
    ], text=True))
    assert low <= float(result["format"]["duration"]) <= high, f"unexpected {name} cut length"
    assert any(
        x.get("codec_name") == "h264" and (x.get("width"), x.get("height")) == (1920, 1080)
        for x in result["streams"]
    ), f"expected native 1080p H.264 for {name}"
    assert any(x.get("codec_name") == "aac" for x in result["streams"]), f"missing AAC score in {name}"
    webm = root / f"assets/{name}.webm"
    assert webm.stat().st_size > 100_000, f"missing {name} WebM fallback"
    fallback = json.loads(subprocess.check_output([
        "ffprobe", "-v", "error", "-show_streams", "-show_format", "-of", "json", webm
    ], text=True))
    assert abs(float(fallback["format"]["duration"]) - float(result["format"]["duration"])) < .15
    assert {s["codec_name"] for s in fallback["streams"]} == {"vp9", "opus"}
    assert (root / f"assets/{name}.vtt").read_text(encoding="utf-8").startswith("WEBVTT")
    assert (root / f"assets/{name}.jpg").stat().st_size > 1000, f"missing {name} poster"


def validate(root):
    assert (root / "index.html").is_file(), "missing home"
    assert (root / "guide/index.html").is_file(), "missing guide"
    assert not any(p.is_symlink() for p in root.rglob("*")), "site contains symlinks"
    assert not any(
        p.name.startswith(".") and p.name != ".nojekyll" for p in root.rglob("*")
    ), "unexpected hidden input in public site"
    pages = {p: Page(p) for p in root.rglob("*.html")}
    assert pages[root / "index.html"].videos >= 2, "missing embedded feature tour or launch film"
    for path, page in pages.items():
        for tag, attr, value in page.refs:
            url = urlsplit(value)
            if url.scheme or url.netloc:
                assert tag not in {"video", "source", "track", "script", "iframe"}, (
                    f"{path}: remote {tag} source"
                )
                assert url.scheme in {"https", "mailto", "data"}, f"{path}: unsupported link scheme"
                continue
            src = unquote(url.path)
            assert not src.startswith("/"), f"{path}: root-relative link {value} breaks /pigeon/"
            to = (path.parent / src).resolve() if src else path
            assert to.is_relative_to(root), f"{path}: link leaves site"
            if to.is_dir():
                to /= "index.html"
            assert to.is_file(), f"{path}: unreachable {value}"
            if url.fragment and to in pages:
                assert unquote(url.fragment) in pages[to].anchor_ids, f"{path}: missing anchor {value}"
    for name, low, high in (("launch", 45, 140), ("tour", 60, 140)):
        check_film(root, name, low, high)
    print(f"Checked {len(pages)} HTML pages and playable launch and tour films at /pigeon/.")


if __name__ == "__main__":
    validate(Path(sys.argv[1]).resolve(strict=True))
