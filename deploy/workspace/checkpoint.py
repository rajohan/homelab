"""Bootstrap and checkpoint one disposable, unprivileged coding workspace."""
import os
import pathlib
import re
import shutil
import subprocess
import sys
import tarfile

ROOT = pathlib.Path("/workspace/repo")
REPOSITORY = "https://github.com/rajohan/homelab.git"
GIT = ["/usr/bin/git", "-c", "core.hooksPath=/dev/null", "-c", "credential.helper=",
       "-c", "protocol.file.allow=never", "-c", "http.followRedirects=false"]


def bootstrap():
    # All external inputs come from the fixed public repository, before any retained
    # files or model commands enter this container.
    revision = sys.argv[2]
    if revision != "refs/heads/main" and not re.fullmatch("[a-f0-9]{40}", revision):
        raise ValueError("Invalid checkout revision")
    ROOT.mkdir()
    subprocess.run([*GIT, "init", "-q", "--template=", ROOT], check=True)
    subprocess.run([*GIT, "remote", "add", "origin", REPOSITORY], cwd=ROOT, check=True)
    subprocess.run([*GIT, "fetch", "-q", "--depth=1", "--no-tags",
                    "--no-recurse-submodules", "origin", revision], cwd=ROOT, check=True)
    subprocess.run([*GIT, "checkout", "-q", "--detach", "FETCH_HEAD"], cwd=ROOT, check=True)
    subprocess.run(["/usr/local/bin/bun", "install", "--frozen-lockfile", "--ignore-scripts"],
                   cwd=ROOT, check=True, stdin=subprocess.DEVNULL,
                   stdout=subprocess.DEVNULL)
    subprocess.run([*GIT, "rev-parse", "HEAD"], cwd=ROOT, check=True)


def save():
    os.chdir(ROOT)
    # Persist Git history, staged, tracked and nonignored untracked files. Build
    # output and dependencies are reproducible and would exhaust durable storage.
    listed = subprocess.check_output([*GIT, "-c", "core.fsmonitor=false", "ls-files",
                                      "-c", "-o", "--exclude-standard", "-z"])
    with tarfile.open(fileobj=sys.stdout.buffer, mode="w|gz", compresslevel=1) as archive:
        archive.add(".git", recursive=True)
        for raw in dict.fromkeys(listed.split(b"\0")):
            if raw and os.path.lexists(raw):
                archive.add(os.fsdecode(raw), recursive=False)


def restore():
    # The broker disconnects the network before handing untrusted data to this
    # routine. Extract only into the isolated tmpfs, never in a trusted host.
    os.chdir(ROOT)
    subprocess.run([*GIT, "rm", "-q", "-rf", "--", "."], check=True)
    shutil.rmtree(".git")
    with tarfile.open(fileobj=sys.stdin.buffer, mode="r|gz") as archive:
        archive.extractall(filter="data")
    if not pathlib.Path(".git").is_dir():
        raise ValueError("Missing workspace history")


if __name__ == "__main__":
    {"bootstrap": bootstrap, "save": save, "restore": restore}[sys.argv[1]]()
