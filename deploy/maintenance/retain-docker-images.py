#!/usr/bin/python3
"""Remove superseded digest-only Docker images from Homelab's managed Compose projects."""

import argparse
from collections import defaultdict
from contextlib import ExitStack
from datetime import datetime, timedelta, timezone
import fcntl
import hashlib
import json
import os
from pathlib import Path
import re
import stat
import subprocess
import sys

import yaml

PROJECTS = {
    "main": ["/etc/homelab-dashboard", "/srv/workspaces/homelab-services", "/srv/workspaces/homelab-tools"],
    "edge": ["/etc/homelab-auth"],
}
DIGEST = re.compile(r"sha256:[a-f0-9]{64}")
GRACE = timedelta(days=7)


def docker(*args):
    return subprocess.check_output(["/usr/bin/docker", *args], text=True, timeout=120).strip()


def repository(reference):
    name = reference.split("@")[0]
    if ":" in name.rsplit("/", 1)[-1]:
        name = name.rsplit(":", 1)[0]
    if "/" not in name or not any(c in name.split("/")[0] for c in ".:"):
        name = "docker.io/" + name
    name = name.replace("index.docker.io/", "docker.io/", 1).replace("registry-1.docker.io/", "docker.io/", 1)
    if name.startswith("docker.io/") and name.count("/") == 1:
        name = name.replace("docker.io/", "docker.io/library/", 1)
    return name


def read_pins(path, root, protected):
    if not path.resolve(strict=True).is_relative_to(root) or not stat.S_ISREG(path.stat().st_mode) or path.stat().st_size > 2_000_000:
        raise ValueError(f"Unexpected configuration file: {path}")
    text = path.read_text()
    protected.update(DIGEST.findall(text))
    return text


def compose_pins(project, protected):
    """Read the same static Compose includes as the updater, without expanding secrets or executing helpers."""
    pending, seen, repos = [project / "compose.yaml"], set(), set()
    while pending:
        path = pending.pop()
        if path in seen:
            continue
        seen.add(path)
        data = yaml.safe_load(read_pins(path, project, protected))
        for entry in data.get("include", []):
            if not isinstance(entry, str) or "$" in entry or ".." in Path(entry).parts:
                raise ValueError(f"Unknown Compose include in {path}")
            pending.append(path.parent / entry)
        for service in data.get("services", {}).values():
            image = service.get("image", "")
            if "extends" in service or "$" in image:
                raise ValueError(f"Unresolved Compose image in {path}")
            if image and DIGEST.fullmatch(image.partition("@")[2]):
                repos.add(repository(image))
        for pattern in (".env", ".env.*", "*.env"):
            for env in path.parent.glob(pattern):
                read_pins(env, project, protected)
    return repos


def deployment_pins(protected):
    root = Path("/var/lib/homelab-releases")
    directories = [p for p in root.iterdir() if re.fullmatch("[0-9a-f-]{36}", p.name)]
    successes = []
    retained = []
    for directory in directories:
        receipt = directory / "status.json"
        intent_file = directory / "intent.json"
        if receipt.exists() and intent_file.exists():
            result = json.loads(read_pins(receipt, root, set()))
            intent = json.loads(read_pins(intent_file, root, set()))
            checksum = hashlib.sha256(json.dumps(intent, sort_keys=True, separators=(",", ":"), ensure_ascii=False).encode()).hexdigest()
            if (intent.get("id") == result.get("id") == directory.name and result.get("requestHash") == checksum and
                    result.get("state") == "succeeded" and result.get("phase") == "complete" and result.get("migrationStarted") is True and
                    result.get("version") == intent["release"]["version"] and result.get("revision") == intent["release"]["revision"]):
                successes.append((result["updatedAt"], directory))
                continue
        retained.append(directory)
    if successes:
        retained.append(max(successes)[1])
    for directory in retained:
        for name in ("intent.json", "status.json", "compose.before", "browser.before", "code.before"):
            path = directory / name
            if path.exists():
                read_pins(path, root, protected)


def inspect_many(kind, ids, template):
    ids = sorted(set(ids))
    result = []
    for start in range(0, len(ids), 64):
        rows = docker(kind, "inspect", "--format", template, *ids[start:start + 64]).splitlines()
        result.extend(json.loads("[" + row + "]") for row in rows)
    return result


IMAGE_FIELDS = "{{json .Id}},{{json .RepoTags}},{{json .RepoDigests}},{{json .Created}},{{json .Metadata.LastTagTime}}"


def timestamp(value):
    return datetime.fromisoformat(value.replace("Z", "+00:00"))


def still_digest_only(image, reference, cutoff):
    _, tags, digests, _, tagged = image
    last_pull = timestamp(tagged) if tagged else None
    return (digests == [reference] and all(tag == reference for tag in tags or []) and
            last_pull is not None and last_pull.year > 1 and last_pull < cutoff)


def runtime_pins(host):
    protected = set()
    if host == "main":
        root = Path("/etc/homelab-mira")
        for name in ("browser.json", "code.json", "runtime.json"):
            data = json.loads(read_pins(root / name, root, protected))
            if not isinstance(data, dict) or (name != "runtime.json" and not DIGEST.fullmatch(data.get("imageId", ""))):
                raise ValueError(f"Missing Mira configuration in {name}")
    return protected


def candidates(host, projects):
    protected, managed = runtime_pins(host), set()
    for project in projects:
        managed.update(compose_pins(project, protected))
    deployment_pins(protected)
    containers = inspect_many("container", docker("ps", "-aq", "--no-trunc").splitlines(),
                              "{{json .Image}},{{json .Config.Image}},{{json .State.Running}}")
    images = inspect_many("image", docker("image", "ls", "-aq", "--no-trunc").splitlines(),
                          IMAGE_FIELDS)
    running = defaultdict(set)
    for image, reference, active in containers:
        protected.add(image)
        protected.update(DIGEST.findall(reference))
        if active:
            running[repository(reference)].add(image)
    built = {image: timestamp(created) for image, _, _, created, _ in images if created}
    groups = defaultdict(list)
    for entry in images:
        image, _, digests, created, _ = entry
        if not created or not digests or len(digests) != 1:
            continue
        reference = digests[0]
        repo = repository(reference)
        if repo not in managed or not DIGEST.fullmatch(reference.partition("@")[2]):
            continue
        groups[repo].append((built[image], entry, reference))
    cutoff = datetime.now(timezone.utc) - GRACE
    result = []
    for repo, group in groups.items():
        if not running[repo] or not running[repo].issubset(built):
            continue
        oldest_running = min(built[image] for image in running[repo])
        older = [entry for entry in group if entry[0] < oldest_running]
        if not older:
            continue
        previous = max(entry[0] for entry in older)
        for created, entry, reference in older:
            image = entry[0]
            if created >= previous or created >= cutoff or not still_digest_only(entry, reference, cutoff):
                continue
            if image in protected or reference.partition("@")[2] in protected:
                continue
            result.append((image, reference))
    return sorted(result)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("host", choices=PROJECTS)
    parser.add_argument("--apply", action="store_true", help="remove eligible images (default: list only)")
    args = parser.parse_args()
    projects = [Path(p) for p in PROJECTS[args.host]]
    with ExitStack() as locks:
        for project in sorted(projects):
            fd = os.open(project, os.O_RDONLY | os.O_DIRECTORY | os.O_NOFOLLOW)
            locks.callback(os.close, fd)
            try:
                fcntl.flock(fd, fcntl.LOCK_EX | fcntl.LOCK_NB)
            except BlockingIOError:
                print("A deployment or update holds a project lock. Skipping image cleanup.")
                return
        selected = candidates(args.host, projects)
        print(f"{len(selected)} superseded images eligible", flush=True)
        for image, reference in selected:
            print(reference, flush=True)
            if args.apply:
                if {image, reference.partition("@")[2]} & runtime_pins(args.host):
                    continue
                current, = inspect_many("image", [image], IMAGE_FIELDS)
                if still_digest_only(current, reference, datetime.now(timezone.utc) - GRACE):
                    docker("image", "rm", "--no-prune", image)


if __name__ == "__main__":
    try:
        main()
    except (OSError, ValueError, KeyError, TypeError, yaml.YAMLError, subprocess.SubprocessError) as error:
        # Source files include secrets; do not print parser context, Docker requests, or their contents.
        sys.exit(f"Image cleanup stopped ({type(error).__name__}). Check Docker and the configured project files.")
