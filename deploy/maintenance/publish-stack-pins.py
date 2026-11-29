"""Publish verified public Compose image pins as Mira. Local Compose files never leave the host."""
import base64
import fcntl
import json
import os
from pathlib import Path
import re
import stat
import subprocess
import sys
import time

import yaml

from stack_publication import PIN_QUEUE, public_pin


def github(*args, payload=None):
    command = ["/usr/local/bin/gh", "api", "--hostname", "github.com", *args]
    if payload is not None:
        command.extend(["--input", "-"])
    result = subprocess.run(command, input=json.dumps(payload) if payload else None,
                            text=True, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL,
                            timeout=45, check=True)
    return json.loads(result.stdout)


def read_receipt(receipt):
    fd = os.open(receipt, os.O_RDONLY | os.O_NOFOLLOW | os.O_NONBLOCK)
    with os.fdopen(fd, "r") as stream:
        mode = os.fstat(fd)
        if not stat.S_ISREG(mode.st_mode) or mode.st_size > 1024:
            raise ValueError("Invalid receipt")
        row = json.load(stream)
    if set(row) != {"repository", "service", "previous", "image"}:
        raise ValueError("Unexpected receipt fields")
    repo, service = row["repository"], row["service"]
    return repo, service, public_pin(repo, service, row["previous"]), public_pin(repo, service, row["image"])


def field(node, name):
    if not isinstance(node, yaml.MappingNode) or node.tag != "tag:yaml.org,2002:map":
        raise ValueError("Expected a public Compose mapping")
    values = [value for key, value in node.value if key.tag == "tag:yaml.org,2002:str" and key.value == name]
    if len(values) != 1:
        raise ValueError(f"Missing or ambiguous public Compose field: {name}")
    return values[0]


def updated_compose(contents, repo, service, previous, candidate):
    """Replace the literal services.<service>.image pin, preserving the rest of the public file."""
    try:
        # Aliases can make one scalar supply multiple fields. The publisher must change just one.
        if any(isinstance(token, (yaml.AliasToken, yaml.AnchorToken)) for token in yaml.scan(contents)):
            raise ValueError("Shared public Compose nodes are not supported")
        services = field(yaml.compose(contents, Loader=yaml.SafeLoader), "services")
        definition = field(services, service)
        if len(services.value) != 1:
            raise ValueError("Expected a single service in the public Compose base")
        image = field(definition, "image")
    except (yaml.YAMLError, RecursionError) as error:
        raise ValueError("Invalid public Compose YAML") from error
    if not isinstance(image, yaml.ScalarNode) or image.tag != "tag:yaml.org,2002:str":
        raise ValueError("Expected a literal public image")
    start, end = image.start_mark.index, image.end_mark.index
    quote = image.style or ""
    if quote not in ("", "'", '"') or contents[start:end] != quote + image.value + quote:
        raise ValueError("Unsupported public image scalar")
    current = public_pin(repo, service, image.value)
    if current == candidate:
        return contents
    if current != previous:
        raise ValueError("Public pin was independently changed")
    return contents[:start] + quote + candidate + quote + contents[end:]


def publish(repo, service, previous, candidate):
    path = f"repos/rajohan/{repo}/contents/apps/{service}/compose.yaml"
    source = github(path + "?ref=main")
    if source.get("type") != "file" or source.get("encoding") != "base64" or source["size"] > 4096:
        raise ValueError("Unsupported public base")
    contents = base64.b64decode(source["content"]).decode("utf-8")
    updated = updated_compose(contents, repo, service, previous, candidate)
    if updated != contents:
        # All bytes except this validated image come from the existing public file.
        # The blob SHA makes parallel host/human changes a conflict instead of overwriting them.
        github("-X", "PUT", path, payload={
            "message": f"Update {service} image pin", "branch": "main", "sha": source["sha"],
            "content": base64.b64encode(updated.encode()).decode("ascii"),
        })


def main():
    queue_fd = os.open(PIN_QUEUE, os.O_RDONLY | os.O_DIRECTORY | os.O_NOFOLLOW)
    try:
        fcntl.flock(queue_fd, fcntl.LOCK_EX | fcntl.LOCK_NB)
        files = sorted(PIN_QUEUE.iterdir())
        ready = [p for p in files if re.fullmatch(r"\d{20}-[0-9a-f]{16}\.json", p.name)]
        uncertain = any(p.suffix == ".prepared" and time.time()-p.lstat().st_mtime > 1800 for p in files)
        if uncertain:
            print("An installation did not record final verification. Review its prepared pin receipt.", file=sys.stderr)
        if ready and github("user").get("login") != "mira-2026":
            raise RuntimeError("The host GitHub account must be Mira")
        failed = False
        blocked = set()
        for receipt in ready:
            key = None
            try:
                repo, service, previous, candidate = read_receipt(receipt)
                key = (repo, service)
                if key in blocked:
                    continue
                publish(repo, service, previous, candidate)
                receipt.unlink()
                os.fsync(queue_fd)
                print(f"Published {repo}/{service}", flush=True)
            except (KeyError, TypeError, ValueError, OSError, subprocess.SubprocessError):
                print(f"Retained {receipt.name} for retry. Check Mira access, the receipt and the public pin.", file=sys.stderr)
                failed = True
                # Never advance beyond an unpublished predecessor, including after a timed-out PUT.
                if key is None:
                    break
                blocked.add(key)
        return int(failed or uncertain)
    finally:
        os.close(queue_fd)


if __name__ == "__main__":
    sys.exit(main())
