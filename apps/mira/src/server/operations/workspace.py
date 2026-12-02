"""Fixed file operations for the development checkout assigned by the parent chat."""
import fcntl
import hashlib
import json
import os
import re
import secrets
import stat
import subprocess
import sys
import tempfile

FILE_LIMIT = 16 * 1024 * 1024
REPLACEMENT_LIMIT = 256 * 1024
PATCH_LIMIT = 24000
ASTRAL = re.compile(r"[\U00010000-\U0010ffff]")
DIRECTORY = os.O_RDONLY | os.O_DIRECTORY | os.O_NOFOLLOW


def git(*args, check=True):
    return subprocess.run(
        ["/usr/bin/git", *args], capture_output=True, text=True, check=check,
        env={"PATH": "/usr/bin:/bin", "GIT_OPTIONAL_LOCKS": "0", "LC_ALL": "C"},
    )


def open_parent(root_fd, parts, create):
    directory = os.dup(root_fd)
    try:
        for part in parts:
            if create:
                try:
                    os.mkdir(part, mode=0o755, dir_fd=directory)
                except FileExistsError:
                    pass
            child = os.open(part, DIRECTORY, dir_fd=directory)
            os.close(directory)
            directory = child
        return directory
    except BaseException:
        os.close(directory)
        raise


def snapshot(directory, name):
    try:
        fd = os.open(name, os.O_RDONLY | os.O_NOFOLLOW | os.O_NONBLOCK, dir_fd=directory)
    except FileNotFoundError:
        return None, None, None
    with os.fdopen(fd, "rb") as source:
        info = os.fstat(fd)
        if not stat.S_ISREG(info.st_mode) or info.st_nlink != 1 or info.st_size > FILE_LIMIT:
            raise ValueError("Choose a regular UTF-8 file up to 16 MiB without hard links.")
        data = source.read(info.st_size + 1)
        if len(data) != info.st_size or os.fstat(fd).st_ctime_ns != info.st_ctime_ns:
            raise ValueError("The file changed while being read. Read it again.")
        if b"\0" in data:
            raise ValueError("Binary files cannot be edited.")
        return data.decode("utf-8"), hashlib.sha256(data).hexdigest(), info


def splice_text(text, splices):
    if text is None:
        raise ValueError("Splices require an existing file.")
    # Python indexes Unicode code points. Walk only the astral characters to translate
    # ordered JavaScript UTF-16 positions in one pass without a second 16-MiB encoding.
    astral = ASTRAL.finditer(text)
    next_pair = next(astral, None)
    extra = 0

    def codepoint(offset):
        nonlocal next_pair, extra
        while next_pair is not None and next_pair.start() + extra < offset:
            if next_pair.start() + extra + 1 == offset:
                raise ValueError("A splice would split a UTF-16 surrogate pair.")
            extra += 1
            next_pair = next(astral, None)
        index = offset - extra
        if index > len(text):
            raise ValueError("A splice extends beyond the original file.")
        return index

    parts = []
    cursor = 0
    previous_start = -1
    previous_end = 0
    for edit in splices:
        start, count, insert = edit["start"], edit["deleteCount"], edit["insert"]
        if start <= previous_start or start < previous_end or count < 0 or not (count or insert):
            raise ValueError("Splices must be ordered, non-overlapping changes to the original.")
        parts.extend((text[cursor:codepoint(start)], insert))
        previous_start, previous_end = start, start + count
        cursor = codepoint(previous_end)
    parts.append(text[cursor:])
    return "".join(parts)


def describe_change(path, before, after, executable=False):
    change = {"additions": None, "deletions": None, "patch": None}
    try:
        # Use immutable copies of the verified text, never reopen a path in the shared
        # worktree for Git. Bound its output before decoding or storing a chat attachment.
        with tempfile.TemporaryDirectory(prefix="mira-workspace-diff-") as tmp:
            for side, text in (("a", before), ("b", after)):
                base = os.path.join(tmp, side)
                os.mkdir(base)
                if text is not None:
                    target = os.path.join(base, path)
                    os.makedirs(os.path.dirname(target), exist_ok=True)
                    with open(target, "x", encoding="utf-8", newline="") as out:
                        out.write(text)
                        os.fchmod(out.fileno(), 0o700 if executable else 0o600)
            for context in ("--unified=3", "--unified=0"):
                args = ["/usr/bin/git", "-c", "core.autocrlf=false", "diff", "--no-index", "--no-prefix",
                        "--no-renames", "--no-ext-diff", "--no-textconv", "--text", "--numstat", "--patch",
                        context, "--", "a", "b"]
                with subprocess.Popen(args, cwd=tmp, stdin=subprocess.DEVNULL, stdout=subprocess.PIPE,
                                      stderr=subprocess.DEVNULL, env={"LC_ALL": "C", "GIT_CONFIG_NOSYSTEM": "1",
                                                                     "GIT_CONFIG_GLOBAL": "/dev/null"}) as child:
                    output = child.stdout.read(PATCH_LIMIT + 1)
                    if len(output) > PATCH_LIMIT:
                        child.kill()
                    status = child.wait()
                counts, _, patch = output.partition(b"\n\n")
                fields = counts.split(b"\t", 2)
                if len(fields) == 3 and fields[0].isdigit() and fields[1].isdigit():
                    change.update(additions=int(fields[0]), deletions=int(fields[1]))
                if status == 1 and len(output) <= PATCH_LIMIT and patch:
                    text = patch.decode("utf-8")
                    if len(json.dumps(text, ensure_ascii=False).encode("utf-8")) <= PATCH_LIMIT:
                        change["patch"] = text
                        break
    except (OSError, ValueError, subprocess.SubprocessError):
        # A preview failure cannot reverse a completed atomic edit.
        pass
    return change


def ensure_original(directory, name, original):
    latest = os.stat(name, dir_fd=directory, follow_symlinks=False)
    if (latest.st_dev, latest.st_ino, latest.st_ctime_ns) != (original.st_dev, original.st_ino, original.st_ctime_ns):
        raise ValueError("File changed while preparing the edit.")


def operate(req):
    root = req["checkout"]
    if not os.path.isabs(root) or os.path.realpath(root) != root:
        raise ValueError("Select the canonical directory of a development checkout.")
    root_fd = os.open(root, DIRECTORY)
    try:
        os.fchdir(root_fd)
        fcntl.flock(root_fd, fcntl.LOCK_EX if req["operation"] == "edit" else fcntl.LOCK_SH)
        if git("rev-parse", "--show-toplevel").stdout.rstrip("\n") != root:
            raise ValueError("Select the top-level directory of a Git worktree.")
        branch = git("symbolic-ref", "--short", "HEAD", check=False).stdout.strip()
        if branch in ("main", "master"):
            raise ValueError("Select a development branch or a detached worktree.")
        info = os.fstat(root_fd)
        identity = [str(info.st_dev), str(info.st_ino), branch, git("rev-parse", "--verify", "HEAD").stdout.strip()]
        if req["operation"] == "assign":
            return {"identity": identity}
        if identity != req["identity"]:
            raise ValueError("The checkout or its revision changed. Ask Mira to renew the assignment.")
        if req["operation"] == "list":
            paths = [p for p in git("ls-tree", "-rz", "--name-only", "HEAD").stdout.split("\0")
                     if p and len(p) <= 240 and req["search"].casefold() in p.casefold()]
            offset = req["offset"]
            end = min(offset + 16, len(paths))
            return {"paths": paths[offset:end], "nextOffset": end if end < len(paths) else None}
        path = req["path"]
        parts = path.split("/")
        if any(p in ("", ".", "..") or p.casefold() == ".git" for p in parts):
            raise ValueError("Expected a repository-relative source path.")
        ignored = git("check-ignore", "--quiet", "--", path, check=False)
        if ignored.returncode != 1:
            raise ValueError("Ignored or inaccessible project files cannot be delegated.")
        if req.get("trackedOnly") and git("--literal-pathspecs", "ls-files", "--error-unmatch", "--", path, check=False).returncode:
            raise ValueError("Only tracked source and explicitly assigned files are available.")
        edit = req["operation"] == "edit"
        try:
            directory = open_parent(root_fd, parts[:-1], create=edit and req["beforeSha256"] is None and req.get("content") is not None)
        except FileNotFoundError:
            if edit:
                raise ValueError("The original file is missing. Read it again.")
            return {"content": None, "sha256": None, "nextOffset": None, "spliceOffset": None}
        try:
            name = parts[-1]
            text, digest, original = snapshot(directory, name)
            if not edit:
                start = req["offset"]
                if text is None:
                    return {"content": None, "sha256": None, "nextOffset": None, "spliceOffset": None}
                if start > len(text):
                    raise ValueError("The read offset exceeds the file length.")
                end = min(len(text), start + 4000)
                utf16_start = start + sum(1 for _ in ASTRAL.finditer(text, 0, start))
                return {"content": text[start:end], "sha256": digest, "nextOffset": end if end < len(text) else None,
                        "spliceOffset": utf16_start}
            if digest != req["beforeSha256"]:
                raise ValueError("File changed since it was read. Read it again before editing.")
            splicing = "splices" in req
            replacement = splice_text(text, req["splices"]) if splicing else req["content"]
            if replacement is None:
                if original is None:
                    raise ValueError("File does not exist.")
                ensure_original(directory, name, original)
                os.unlink(name, dir_fd=directory)
                return {"sha256": None, "deleted": True, "change": describe_change(path, text, None, original.st_mode & stat.S_IXUSR)}
            data = replacement.encode("utf-8")
            if b"\0" in data:
                raise ValueError("New content contains binary data.")
            if len(data) > FILE_LIMIT or (not splicing and len(data) > REPLACEMENT_LIMIT):
                raise ValueError("Use splices above 256 KiB. The resulting file must fit within 16 MiB.")
            updated = hashlib.sha256(data).hexdigest()
            if updated == digest:
                return {"sha256": digest, "changed": False}
            temporary = ".mira-edit-" + secrets.token_hex(16)
            fd = os.open(temporary, os.O_WRONLY | os.O_CREAT | os.O_EXCL, 0o600, dir_fd=directory)
            try:
                with os.fdopen(fd, "wb") as output:
                    output.write(data)
                    os.fchmod(fd, original.st_mode & 0o777 if original else 0o644)
                if original is None:
                    # Atomically refuse replacement if another editor created this file.
                    os.link(temporary, name, src_dir_fd=directory, dst_dir_fd=directory)
                else:
                    ensure_original(directory, name, original)
                    os.replace(temporary, name, src_dir_fd=directory, dst_dir_fd=directory)
            finally:
                try:
                    os.unlink(temporary, dir_fd=directory)
                except FileNotFoundError:
                    pass
            return {"sha256": updated, "changed": True, "change": describe_change(path, text, replacement, original and original.st_mode & stat.S_IXUSR)}
        finally:
            os.close(directory)
    finally:
        os.close(root_fd)


try:
    result = operate(json.load(sys.stdin))
except (ValueError, subprocess.CalledProcessError) as error:
    result = {"error": str(error)}
except OSError:
    result = {"error": "The workspace path could not be accessed safely."}
print(json.dumps(result, ensure_ascii=False))
