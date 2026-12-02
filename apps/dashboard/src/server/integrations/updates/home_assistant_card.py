"""Observe and install allowlisted Lovelace modules in the verified HA Core container."""
import fcntl
import hashlib
import json
import os
from pathlib import Path
import re
import sys
import tempfile
from urllib.request import Request, urlopen


CONFIG = Path("/config")
VENDOR = CONFIG / "www/hjem/vendor"
CARDS = {"bubble-card": ("Bubble Card", "Clooos/Bubble-Card", "bubble-card.js")}
VERSION = r"(?:0|[1-9][0-9]{0,7})\.(?:0|[1-9][0-9]{0,7})\.(?:0|[1-9][0-9]{0,7})"
LIMIT = 8 * 1024 * 1024


def bounded_file(path, limit):
    if path.is_symlink() or not path.is_file() or path.stat().st_size > limit:
        raise ValueError("Invalid dashboard resource")
    with path.open("rb") as f:
        data = f.read(limit + 1)
    if len(data) > limit:
        raise ValueError("Dashboard resource too large")
    return data


def resource_registered(card):
    url = "/local/hjem/vendor/card-loader.js?card=" + card
    rows = json.loads(bounded_file(CONFIG / ".storage/lovelace_resources", 1_000_000))["data"]["items"]
    return sum(r.get("url") == url and r.get("type") == "module" for r in rows) == 1


def installed_card(card):
    raw = bounded_file(VENDOR / "manifest.json", 65536)
    rows = json.loads(raw)
    matching = [r for r in rows if re.fullmatch(re.escape(card) + "-(" + VERSION + r")\.js", r["name"])]
    if len(matching) != 1:
        raise ValueError("Ambiguous dashboard resource")
    entry = matching[0]
    data = bounded_file(VENDOR / entry["name"], LIMIT)
    if not data or len(data) != entry["bytes"] or hashlib.sha256(data).hexdigest() != entry["sha256"]:
        raise ValueError("Dashboard resource changed")
    return entry["name"][len(card) + 1:-3], entry, rows, raw


def fetch(url, limit):
    req = Request(url, headers={"User-Agent": "Homelab-HA-updates"})
    with urlopen(req, timeout=8) as remote:
        data = remote.read(limit + 1)
    if len(data) > limit:
        raise ValueError("Release exceeded size limit")
    return data


def release(card):
    _, repo, asset = CARDS[card]
    data = json.loads(fetch("https://api.github.com/repos/" + repo + "/releases/latest", 1_000_000))
    tag = data["tag_name"]
    if data["draft"] or data["prerelease"] or not re.fullmatch("v" + VERSION, tag):
        raise ValueError("Not a stable release")
    url = f"https://github.com/{repo}/releases/download/{tag}/{asset}"
    files = [r for r in data["assets"] if r["name"] == asset and r["browser_download_url"] == url]
    if len(files) != 1 or not (0 < files[0]["size"] <= LIMIT):
        raise ValueError("Release asset unavailable")
    digest = files[0].get("digest")
    if not isinstance(digest, str) or not re.fullmatch(r"sha256:[0-9a-f]{64}", digest):
        raise ValueError("Release checksum unavailable")
    return tag[1:], url, files[0]["size"], digest[7:]


def observe():
    items = []
    for card, (name, _, _) in CARDS.items():
        item = {"id": "ha:card:" + card, "name": name, "kind": "application", "installed": "Unknown",
                "available": None, "status": "unknown", "candidateVerified": False}
        try:
            if not resource_registered(card):
                continue
            current, entry, _, _ = installed_card(card)
            item["installed"] = current
            latest, _, _, digest = release(card)
            if parts(latest) < parts(current) or (latest == current and digest != entry["sha256"]):
                raise ValueError("Release is older or republished")
            item.update(available=latest, candidateVerified=True, availableChecksum=digest,
                        status="current" if latest == current else "available")
        except (RuntimeError, OSError, ValueError, KeyError, TypeError):
            pass
        items.append(item)
    return items


def parts(version):
    return tuple(map(int, version.split(".")))


def atomic_write(path, data):
    with tempfile.NamedTemporaryFile(dir=VENDOR, delete=False) as f:
        tmp = Path(f.name)
        try:
            f.write(data)
            f.flush()
            os.fsync(f.fileno())
            os.fchmod(f.fileno(), 0o644)
            os.replace(tmp, path)
        finally:
            tmp.unlink(missing_ok=True)


def install(card, expected, wanted, approved_digest, mode):
    if (card not in CARDS or mode not in ("manual", "automatic") or not re.fullmatch(VERSION, expected)
            or not re.fullmatch(VERSION, wanted) or parts(wanted) <= parts(expected)
            or (mode == "automatic" and parts(wanted)[0] != parts(expected)[0])):
        raise ValueError("Dashboard release not eligible")
    if VENDOR.resolve() != VENDOR:
        raise ValueError("Unexpected resource directory")
    fd = os.open(VENDOR, os.O_RDONLY | os.O_DIRECTORY)
    try:
        fcntl.flock(fd, fcntl.LOCK_EX | fcntl.LOCK_NB)
        current, entry, rows, original = installed_card(card)
        version, url, size, digest = release(card)
        if current != expected or version != wanted or digest != approved_digest or not resource_registered(card):
            raise ValueError("Dashboard release changed")
        data = fetch(url, LIMIT)
        if len(data) != size or hashlib.sha256(data).hexdigest() != digest:
            raise ValueError("Release integrity check failed")
        dest = VENDOR / (card + "-" + wanted + ".js")
        if dest.exists():
            if bounded_file(dest, LIMIT) != data:
                raise ValueError("Versioned resource already differs")
        else:
            atomic_write(dest, data)
        manifest = VENDOR / "manifest.json"
        if bounded_file(manifest, 65536) != original or installed_card(card)[0] != expected or not resource_registered(card):
            raise ValueError("Dashboard manifest changed")
        previous = entry.get("previous", {})
        prior = {"name": entry["name"], "sha256": entry["sha256"]}
        entry.update(name=dest.name, bytes=size, sha256=digest, source=url, previous=prior)
        atomic_write(manifest, (json.dumps(rows, indent=2) + "\n").encode())
        if installed_card(card)[0] != wanted:
            raise ValueError("Dashboard update was not verified")
        # Keep the last version available to pages which fetched the manifest just before activation.
        old = previous.get("name", "")
        if re.fullmatch(re.escape(card) + "-" + VERSION + r"\.js", old) and old not in (prior["name"], dest.name):
            old_path = VENDOR / old
            try:
                if hashlib.sha256(bounded_file(old_path, LIMIT)).hexdigest() == previous.get("sha256"):
                    old_path.unlink()
            except (OSError, ValueError):
                pass
        return wanted
    finally:
        os.close(fd)


if __name__ == "__main__":
    print(json.dumps(observe() if sys.argv[1:] == ["observe"] else install(*sys.argv[1:])))
