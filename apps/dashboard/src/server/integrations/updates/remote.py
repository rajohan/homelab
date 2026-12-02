"""One ephemeral, narrowly selected update invocation over an authenticated SSH channel.

No service is installed. Input is created by the worker, never accepted as a browser
command. Output contains only fixed progress phases and the verified version receipt.
"""
import copy
from contextlib import contextmanager
from datetime import date
from itertools import zip_longest
import fcntl
import json
import os
from pathlib import Path
import re
import selectors
import signal
import subprocess
import sys
import tempfile
import time


UPDATE_HEALTH = "not-checked"

def command(arguments, timeout=120, environment=None, output_limit=2_000_000):
    """Execute argv without a shell, bounding output, runtime and child lifetime."""
    selected_environment = {"PATH": "/usr/local/bin:/usr/bin:/bin", "LC_ALL": "C", "HOME": "/nonexistent", "DEBIAN_FRONTEND": "noninteractive"}
    if environment is not None:
        selected_environment.update(environment)
    process = subprocess.Popen(arguments, stdout=subprocess.PIPE, stderr=subprocess.STDOUT,
                               start_new_session=True, env=selected_environment)
    output = bytearray()
    deadline = time.monotonic() + timeout
    try:
        with selectors.DefaultSelector() as selector:
            selector.register(process.stdout, selectors.EVENT_READ)
            while selector.get_map():
                if time.monotonic() >= deadline:
                    raise RuntimeError("Command deadline exceeded")
                for key, _ in selector.select(0.2):
                    chunk = os.read(key.fd, 65536)
                    if not chunk:
                        selector.unregister(key.fd)
                    else:
                        output.extend(chunk)
                        if len(output) > output_limit:
                            raise RuntimeError("Command output exceeded its budget")
        if process.wait(timeout=max(0.1, deadline - time.monotonic())) != 0:
            raise RuntimeError("Update command failed")
        return output.decode("utf-8", errors="strict").strip()
    finally:
        if process.poll() is None:
            os.killpg(process.pid, signal.SIGTERM)
            try:
                process.wait(timeout=5)
            except subprocess.TimeoutExpired:
                os.killpg(process.pid, signal.SIGKILL)
                process.wait()
        process.stdout.close()


def progress(phase):
    """Emit only a code-owned phase, never package-manager or application output."""
    print(json.dumps({"phase": phase}), flush=True)


class UpdateRefusal(RuntimeError):
    """Expose a fixed update failure reason without forwarding command output."""

    def __init__(self, reason):
        super().__init__(reason)
        self.reason = reason


def verify_code_mounts(plan, services):
    """Reject direct source-file/code-directory overlays, not infer arbitrary program behavior.

    This is a guard for image updates of locally patched applications, not a
    compatibility checker or sandbox. Deployment recipes still require review.
    Inspect only live and pending mount destinations; never open mounted files.
    """
    for row in plan:
        destinations = [mount["Destination"] for mount in row[11]]
        destinations += [mount["target"] for mount in services[row[7]].get("volumes", [])]
        for destination in destinations:
            target = os.path.normpath("/" + destination.lstrip("/"))
            if re.search(r"\.(?:py|pyc|js|mjs|cjs|jsx|ts|tsx|so|node)$", target, re.I) or re.fullmatch(r"/app(?:/(?:src|lib|services|providers|api|utils|cw_platform)(?:/.*)?)?/?", target):
                raise UpdateRefusal("local_code_override")


def file_digest(path):
    """Hash a large executable incrementally rather than holding its old copy in RAM."""
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def atomic_content(path, contents, expected):
    """Replace one nonsymlink file only if its prior bytes and ownership still match."""
    def matches():
        return file_digest(path) == expected if isinstance(expected, str) else path.read_bytes() == expected
    if path.is_symlink() or path.resolve() != path or not matches():
        raise RuntimeError("Update source changed")
    metadata = path.stat()
    attributes = {name: os.getxattr(path, name, follow_symlinks=False)
                  for name in os.listxattr(path, follow_symlinks=False)}
    # Preserve workspace access ACLs when replacing the inode. Other extended
    # security metadata (for example capabilities) still needs qualification.
    if metadata.st_mode & 0o7000 or set(attributes) - {"system.posix_acl_access"}:
        raise RuntimeError("Update source metadata requires deployment review")
    descriptor, temporary = tempfile.mkstemp(prefix=".homelab-update-", dir=path.parent)
    try:
        with os.fdopen(descriptor, "wb") as output:
            if isinstance(contents, Path):
                with contents.open("rb") as source:
                    while chunk := source.read(65536):
                        output.write(chunk)
            else:
                output.write(contents)
            output.flush()
            os.fchown(output.fileno(), metadata.st_uid, metadata.st_gid)
            os.fchmod(output.fileno(), metadata.st_mode & 0o777)
            # The source's ACL (or its absence), not an inherited default ACL,
            # defines access to the replacement file.
            for name in os.listxattr(output.fileno()):
                if name not in attributes:
                    os.removexattr(output.fileno(), name)
            for name, value in attributes.items():
                os.setxattr(output.fileno(), name, value)
            staged = os.fstat(output.fileno())
            if (staged.st_mode & 0o777, staged.st_uid, staged.st_gid) != (metadata.st_mode & 0o777, metadata.st_uid, metadata.st_gid) or {name: os.getxattr(output.fileno(), name) for name in os.listxattr(output.fileno())} != attributes:
                raise RuntimeError("Update source metadata could not be preserved")
            os.fsync(output.fileno())
        if path.is_symlink() or path.stat().st_ino != metadata.st_ino or path.stat().st_ctime_ns != metadata.st_ctime_ns or not matches():
            raise RuntimeError("Update source changed")
        os.replace(temporary, path)
    finally:
        if os.path.exists(temporary):
            os.unlink(temporary)


def inspect_container(identity):
    """Read only lifecycle/image identity and Compose ownership labels."""
    template = '{{json .Name}},{{json .Config.Image}},{{json .Image}},{{json .State.Status}},{{json (index .Config.Labels "com.docker.compose.project")}},{{json (index .Config.Labels "com.docker.compose.service")}}'
    return json.loads("[" + command(["/usr/bin/docker", "inspect", "--format", template, identity]) + "]")


def compose_environment(driver):
    """Load explicitly selected interpolation values on the target, never into a file or receipt."""
    source = driver.get("environment")
    if source is None:
        return None
    raw = command(source["command"], timeout=30, output_limit=65_536)
    if len(raw.encode("utf-8")) > 65_536:
        raise RuntimeError("Compose environment exceeds its budget")
    values = json.loads(raw)
    if not isinstance(values, dict):
        raise RuntimeError("Compose environment must be a JSON object")
    selected = {"COMPOSE_DISABLE_ENV_FILE": "1"}
    for name in source["variables"]:
        if not re.fullmatch(r"[A-Z_][A-Z0-9_]{0,99}", name) or re.match(r"^(?:COMPOSE_|DOCKER_|LD_|DYLD_|PYTHON|BASH|SHELL)", name) or name in {"PATH", "HOME", "ENV", "IFS", "LC_ALL", "LANG"}:
            raise RuntimeError("Unsafe Compose environment variable")
        value = values.get(name)
        if not isinstance(value, str) or "\x00" in value or len(value.encode("utf-8")) > 16_384:
            raise RuntimeError("A required Compose environment value is invalid")
        selected[name] = value
    return selected


@contextmanager
def locked_directory(directory):
    """Serialize our Compose edits without leaving a lock or backup file behind."""
    descriptor = os.open(directory, os.O_RDONLY | os.O_DIRECTORY)
    try:
        fcntl.flock(descriptor, fcntl.LOCK_EX | fcntl.LOCK_NB)
        yield
    finally:
        os.close(descriptor)


def docker_update(driver, item, automatic=False):
    """Update one image, coordinating approved namespace consumers without changing theirs."""
    candidate = item["availableImage"]
    if not re.fullmatch(r"(?:docker.io|ghcr.io)/[a-z0-9][a-z0-9_./-]*:[A-Za-z0-9_][A-Za-z0-9_.-]*@sha256:[a-f0-9]{64}", candidate):
        raise RuntimeError("An immutable public image candidate is required")
    def repository(reference):
        value = reference.split("@")[0]
        if ":" in value.rsplit("/", 1)[-1]:
            value = value.rsplit(":", 1)[0]
        for prefix in ["registry-1.docker.io/", "index.docker.io/", "docker.io/"]:
            if value.startswith(prefix):
                value = value[len(prefix):]
                break
        if value.startswith("ghcr.io/"):
            return value
        return "docker.io/" + ("library/" if "/" not in value else "") + value
    if repository(item["image"]) != repository(candidate):
        raise RuntimeError("An update cannot change the image repository")
    identity = item["id"].removeprefix("docker:")
    if not re.fullmatch(r"[a-f0-9]{64}", identity):
        raise RuntimeError("Invalid container identity")
    directory, path, main_file = Path(driver["directory"]), Path(driver["imageFile"]), Path(driver["file"])
    if directory.resolve() != directory or path.resolve() != path or main_file.resolve() != main_file or directory not in main_file.parents or directory not in path.parents or path.stat().st_size > 2_000_000:
        raise RuntimeError("Untrusted Compose source path")
    base = ["/usr/bin/docker", "compose", "--project-directory", str(directory), "--project-name", driver["project"], "--file", driver["file"]]
    with locked_directory(directory):
        # A daily report's ephemeral ID may predate a same-image recreation.
        # Resolve only the deployment-owned name, then fence every later read to
        # that exact live ID. Never accept a different image or Compose owner.
        try:
            current = namespace_snapshot(driver["name"])
        except RuntimeError:
            raise UpdateRefusal("container_changed") from None
        identity = current[0]
        before = current[1:5] + current[6:8]
        if not re.fullmatch(r"[a-f0-9]{64}", identity):
            raise UpdateRefusal("container_changed")
        if before[:3] != ["/" + driver["name"], item["image"], item["installed"]] or before[4:] != [driver["project"], driver["service"]] or before[3] not in {"running", "exited", "created"}:
            raise UpdateRefusal("container_changed")
        original = path.read_bytes()
        environment = compose_environment(driver)
        def compose(arguments, timeout=120):
            return command(base + arguments, timeout=timeout, environment=environment)
        config = json.loads(compose(["config", "--format", "json"]))
        if config.get("services", {}).get(driver["service"], {}).get("image") != item["image"]:
            raise RuntimeError("Compose and the observed image differ")
        namespace_plan = prepare_namespace_plan(config, driver, compose)
        if next(row for row in namespace_plan if row[7] == driver["service"]) != current:
            raise UpdateRefusal("container_changed")
        verify_code_mounts(namespace_plan, config["services"])
        if before[3] == "running":
            docker_health_checks(driver)
        pattern = re.compile(rb"(?m)^([ \t]+image:[ \t]*)([\"']?)" + re.escape(item["image"].encode()) + rb"\2([ \t]*(?:#[^\r\n]*)?\r?)$")
        matches = list(pattern.finditer(original))
        if len(matches) != 1:
            raise RuntimeError("The source must contain one unambiguous literal image")
        match = matches[0]
        replacement = match[1] + match[2] + candidate.encode() + match[2] + match[3]
        updated = original[:match.start()] + replacement + original[match.end():]
        progress("pulling")
        command(["/usr/bin/docker", "pull", candidate], timeout=600)
        pulled = command(["/usr/bin/docker", "image", "inspect", "--format", "{{.Id}}", candidate])
        if pulled != item["available"]:
            raise RuntimeError("Pulled image does not match the approved platform image")
        if automatic:
            old, old_unversioned = image_version(item["image"], item["installed"])
            new, new_unversioned = image_version(candidate, pulled)
            if automatic == "digest":
                if not (old_unversioned and new_unversioned and (driver.get("trackingTag") or "latest") == "latest"):
                    raise RuntimeError("Image metadata does not match the approved digest-only update")
            elif not old or not new or old[0] != new[0] or new < old:
                raise RuntimeError("This image change requires manual approval")
        if inspect_container(identity) != before or json.loads(compose(["config", "--format", "json"])) != config:
            raise RuntimeError("Application or Compose configuration changed during preparation")
        verify_namespace_plan(namespace_plan)
        progress("configuring")
        publication = prepare_stack_pin(driver, item["image"], candidate)
        atomic_content(path, updated, original)
        try:
            expected = copy.deepcopy(config)
            expected["services"][driver["service"]]["image"] = candidate
            if json.loads(compose(["config", "--format", "json"])) != expected:
                raise RuntimeError("The Compose edit changed more than the selected image")
        except Exception:
            atomic_content(path, original, updated)
            finish_stack_pin(publication, False)
            raise
        progress("installing")
        stop_namespace_consumers(namespace_plan, driver["service"], compose)
        state = ["--wait", "--wait-timeout", "120"] if before[3] == "running" else ["--no-start"]
        compose(["up", "--detach", "--no-deps", "--no-build", "--pull", "never"] + state + [driver["service"]], timeout=180)
        progress("verifying")
        after = inspect_container(driver["name"])
        if after[1:3] != [candidate, item["available"]] or after[4:] != before[4:] or (before[3] == "running" and after[3] != "running") or (before[3] != "running" and after[3] == "running"):
            raise RuntimeError("Application update could not be verified")
        replacements = restore_namespace_consumers(namespace_plan, driver["service"], compose)
        if before[3] == "running":
            docker_health_checks(driver)
        global UPDATE_HEALTH
        UPDATE_HEALTH = "preserved-stopped" if before[3] != "running" else "not-checked"
        if before[3] == "running":
            health = command(["/usr/bin/docker", "inspect", "--format", "{{if .State.Health}}{{.State.Health.Status}}{{else}}none{{end}}", driver["name"]])
            if health == "healthy" or driver.get("healthChecks"):
                UPDATE_HEALTH = "passed"
        if replacements:
            print(json.dumps({"recreatedContainers": replacements}), flush=True)
        finish_stack_pin(publication, True)
        return item["available"]


def image_version(reference, identity):
    """Classify Docker changes using the actual tag or installed image label, not a publisher assertion."""
    name = reference.split("@")[0].rsplit("/", 1)[-1]
    tag = name.split(":", 1)[1] if ":" in name else "latest"
    release_pattern = r"v?(\d+)\.(\d+)\.(\d+)(?:-(?:alpine|bookworm|bullseye|trixie|slim)[\d.-]*)?"
    def parts(value):
        match = re.fullmatch(release_pattern, value)
        if match:
            return tuple(map(int, match.groups())) + (0,)
        if re.match(r"^(?:(?:docker\.io|ghcr\.io|registry-1\.docker\.io|index\.docker\.io)/)?linuxserver/", reference):
            build = re.fullmatch(r"v?(\d+)\.(\d+)\.(\d+)-ls(\d+)", value)
            if build:
                return tuple(map(int, build.groups()))
        return None
    label = json.loads(command(["/usr/bin/docker", "image", "inspect", "--format", '{{if .Config.Labels}}{{json (index .Config.Labels "org.opencontainers.image.version")}}{{else}}null{{end}}', identity]))
    if not isinstance(label, (str, type(None))):
        raise RuntimeError("Unexpected image version metadata")
    # A numeric digest pin may omit the LinuxServer packaging revision.
    tagged = parts(tag)
    labelled = parts(label or "")
    if tagged and labelled and tagged[:3] != labelled[:3]:
        raise RuntimeError("Image tag disagrees with its version label")
    return labelled or tagged, tag == "latest" and not label


def stable_parts(version):
    """Conservatively extract Debian upstream numeric versions for automatic admission."""
    value = re.sub(r"^\d+:", "", version)
    value = re.sub(r"-\d[^-]*$", "", value)
    match = re.fullmatch(r"v?(\d+)\.(\d+)(?:\.(\d+))?(?:\+[a-zA-Z0-9.]+)?", value)
    return tuple(int(part or 0) for part in match.groups()) if match else None


def compatible_apt_change(installed, candidate):
    """Verify a newer packaging build or dotted upstream release within the same major."""
    dated = r"(?:\d+:)?((?:19|20)\d{2})(\d{2})(\d{2})(-|ubuntu\d+\.\d{2}\.\d{2}\.)(\d+)"
    old, new = re.fullmatch(dated, installed, re.ASCII), re.fullmatch(dated, candidate, re.ASCII)
    if old or new:
        if not old or not new or old[1] != new[1] or old[4] != new[4]:
            return False
        try:
            before = date(*(int(old[i]) for i in (1, 2, 3)))
            after = date(*(int(new[i]) for i in (1, 2, 3)))
        except ValueError:
            return False
        return (after, int(new[5])) > (before, int(old[5]))
    pattern = r"((?:[0-9]+:)?[0-9]+(?:\.[0-9]+)*(?:-stable)?-(?=[0-9])(?:[A-Za-z0-9.+]|~bpo)*?)([0-9]+)"
    old = re.fullmatch(pattern, installed)
    new = re.fullmatch(pattern, candidate)
    if old and new and old[1] == new[1] and int(new[2]) > int(old[2]):
        return True

    upstream = r"(?:\d+:)?(\d+(?:\.\d+)+)(?:-(?=\d)(?:[A-Za-z0-9.+]|~bpo)+)?"
    old = re.fullmatch(upstream, installed, re.ASCII)
    new = re.fullmatch(upstream, candidate, re.ASCII)
    if not old or not new:
        return False
    before = tuple(map(int, old[1].split(".")))
    after = tuple(map(int, new[1].split(".")))
    if before[0] != after[0]:
        return False
    return next((b > a for a, b in zip_longest(before, after, fillvalue=0) if a != b), False)


def service_snapshot():
    """Bind a measured service list to the boot that produced it."""
    report = read_service_report(command)
    if report["evidence"] != "measured":
        return None
    try:
        boot = Path("/proc/sys/kernel/random/boot_id").read_text().strip()
    except OSError:
        return None
    return boot, {entry["unit"]: entry["invocationId"] for entry in report["services"]}


def service_changes(before, after):
    """Only attribute new needs or newly affected service invocations to this installation."""
    if after is None:
        return None
    boot, pending = after
    if pending and (before is None or before[0] != boot):
        return None
    previous = before[1] if before else {}
    changes = []
    for unit, invocation in pending.items():
        if unit not in previous or (invocation and previous[unit] and invocation != previous[unit]):
            changes.append({"unit": unit, "invocationId": invocation})
    return {"bootId": boot, "services": changes}


def signed_kernel_dependency(cache, package, change):
    """Recognize the next signed image of an already installed Proxmox kernel series."""
    series = re.fullmatch(r"proxmox-kernel-([0-9]+\.[0-9]+)", package.shortname)
    if not series:
        return False
    version = package.candidate
    image = change.candidate
    pattern = re.escape(series[1]) + r"\.[0-9]+-[0-9]+"
    if not all(re.fullmatch(pattern, v.version) for v in (package.installed, version)):
        return False
    old_image = f"proxmox-kernel-{package.installed.version}-pve-signed:{version.architecture}"
    name = f"proxmox-kernel-{version.version}-pve-signed"
    if (old_image not in cache or not cache[old_image].installed or
            cache[old_image].installed.version != package.installed.version or
            change.shortname != name or image.version != version.version or
            image.architecture != version.architecture or
            image.source_name != f"proxmox-kernel-signed-{series[1]}"):
        return False
    def repositories(candidate):
        origins = [origin for origin in candidate.origins if origin.site]
        if not all(origin.trusted and origin.origin == "Proxmox" for origin in origins):
            return set()
        return {(origin.site, origin.archive, origin.component) for origin in origins}
    image_sources = repositories(image)
    return bool(image_sources) and image_sources <= repositories(version) and any(
        dependency.name == name for group in version.get_dependencies("Depends")
        for dependency in group.or_dependencies
    )


def rpi_kernel_dependency(cache, package, change):
    """Allow a versioned successor of an installed Raspberry Pi kernel component."""
    if not re.fullmatch(r"linux-(?:(?:base|headers|image)-rpi-(?:2712|v8)|libc-dev)", package.shortname):
        return False
    old, new, part = package.installed, package.candidate, change.candidate
    pattern = r"(\d+:)?(\d+\.\d+\.\d+)-\d+\+rpt\d+"
    before, after = re.fullmatch(pattern, old.version), re.fullmatch(pattern, new.version)
    if not before or not after or before[1] != after[1] or before[2] == after[2]:
        return False
    abi = re.escape(after[2]) + r"\+rpt"
    if not re.fullmatch(rf"linux-(?:(?:base|headers|image)-{abi}-rpi-(?:2712|v8)|headers-{abi}-common-rpi|kbuild-{abi})", change.shortname):
        return False
    prior_name = change.fullname.replace(after[2] + "+rpt", before[2] + "+rpt", 1)
    prior = cache[prior_name].installed if prior_name in cache else None
    if (not prior or old.source_name != "linux" or prior.source_name != "linux"
            or prior.version != old.version or part.version != new.version
            or part.architecture != prior.architecture):
        return False
    for candidate in (new, part):
        origins = [origin for origin in candidate.origins if origin.site]
        if (candidate.source_name != "linux" or candidate.source_version != new.version
                or not origins or not all(origin.trusted and origin.origin == "Raspberry Pi Foundation"
                    and origin.site == "archive.raspberrypi.com" for origin in origins)):
            return False
    return True


def apt_update(item, automatic):
    """Use APT for an exact package candidate, preserving holds and refusing removals."""
    import apt
    import apt_pkg
    name = item["id"].removeprefix("apt:")
    if not re.fullmatch(r"[a-z0-9][a-z0-9+.-]*(?::[a-z0-9]+)?", name):
        raise RuntimeError("Invalid package identity")
    # Match the exact apt-get invocation below; a recommendation is not an approved new dependency.
    apt_pkg.config.set("APT::Install-Recommends", "false")
    cache = apt.Cache()
    package = cache[name]
    # An earlier package in the same confirmed host batch may have installed this dependency.
    # A fresh local inspection is sufficient for a no-op; never reinstall or accept another version.
    if package.installed and package.installed.version == item["available"]:
        progress("verifying")
        return package.installed.version, {}
    if not package.installed or not package.candidate or package.installed.version != item["installed"] or package.candidate.version != item["available"] or package._pkg.selected_state == apt_pkg.SELSTATE_HOLD:
        raise UpdateRefusal("apt_candidate_changed")
    package.mark_install(auto_fix=True, auto_inst=True, from_user=False)
    changes = cache.get_changes()
    if any(change.marked_delete for change in changes):
        raise UpdateRefusal("apt_removal_required")
    if cache.broken_count or any(change._pkg.selected_state == apt_pkg.SELSTATE_HOLD for change in changes):
        raise RuntimeError("The update would change held software or leave broken dependencies")
    new_kernel_parts = []
    for change in changes:
        if not change.candidate or (change.installed and apt_pkg.version_compare(change.candidate.version, change.installed.version) < 0):
            raise RuntimeError("Package downgrades are not permitted")
        if not change.installed:
            if signed_kernel_dependency(cache, package, change) or rpi_kernel_dependency(cache, package, change):
                new_kernel_parts.append(change.fullname)
            elif automatic:
                raise UpdateRefusal("apt_dependency_review")
        elif automatic:
            if int(change.installed.version.rpartition(":")[0] or 0) != int(change.candidate.version.rpartition(":")[0] or 0):
                raise UpdateRefusal("apt_dependency_review")
            if change.name == "tzdata":
                pattern = r"(?:(\d+):)?(\d{4}z*[a-z])(?:-[0-9][A-Za-z0-9.+]*)?"
                before = re.fullmatch(pattern, change.installed.version)
                after = re.fullmatch(pattern, change.candidate.version)
                if before and after and before[1] == after[1] and before[2] < after[2]:
                    continue
            old = stable_parts(change.installed.version)
            new = stable_parts(change.candidate.version)
            if (not old or not new) and compatible_apt_change(change.installed.version, change.candidate.version):
                continue
            if not old or not new or old[0] != new[0] or new < old:
                raise UpdateRefusal("apt_dependency_review")
    versions = [change.fullname + "=" + change.candidate.version for change in changes]
    if not versions or len(versions) > 500:
        raise RuntimeError("Unsupported package update plan")
    before = service_snapshot()
    progress("installing")
    # Report services needing restart without needrestart killing this worker's
    # own Doppler-backed service midway through an approved host batch.
    command(["/usr/bin/apt-get", "--assume-yes", "--no-remove", "--no-install-recommends", "-o", "Dpkg::Options::=--force-confold", "install"] + versions, timeout=1200, environment={"NEEDRESTART_MODE": "l"})
    progress("verifying")
    cache.open()
    installed = cache[name].installed
    if not installed or installed.version != item["available"]:
        raise RuntimeError("Installed package version does not match the approved update")
    if new_kernel_parts:
        for name in new_kernel_parts:
            part = cache[name].installed
            if not part or part.version != installed.version:
                raise RuntimeError("Installed kernel component does not match the approved update")
        # Explicit pins otherwise leave obsolete dependencies permanently marked manual.
        command(["/usr/bin/apt-mark", "auto", *new_kernel_parts])
    return installed.version, {"restartChanges": service_changes(before, service_snapshot())}


def native_update(driver, item):
    """Execute a deployment-reviewed native recipe with one exact version parameter."""
    if "recipe" in driver:
        return install_native_recipe(driver, item, command, progress, atomic_content, locked_directory)
    def version():
        output = command(driver["inspect"])
        values = re.findall(r"(?<![0-9])v?(\d+\.\d+\.\d+(?:-[a-zA-Z0-9.-]+)?)", output)
        if len(set(values)) != 1:
            raise RuntimeError("Native version inspection is ambiguous")
        return values[0]
    if version() != item["installed"].removeprefix("v"):
        raise RuntimeError("Native application version changed")
    candidate = item["available"].removeprefix("v")
    if not re.fullmatch(r"\d+\.\d+\.\d+", candidate):
        raise RuntimeError("An exact stable native version is required")
    progress("installing")
    command([argument.replace("{version}", candidate) for argument in driver["install"]], timeout=1200)
    progress("verifying")
    if version() != candidate:
        raise RuntimeError("Native version verification failed")
    command(driver["health"])
    global UPDATE_HEALTH
    UPDATE_HEALTH = "passed"
    return item["available"]


def reboot_required():
    """Read the distribution flag without turning a failed observation into false."""
    try:
        os.stat("/var/run/reboot-required")
        return True
    except FileNotFoundError:
        return False
    except OSError:
        return None


def main():
    """Dispatch one fixed update operation and return only its redacted receipt."""
    data = sys.stdin.buffer.read(65537)
    if len(data) > 65536:
        raise RuntimeError("Update input exceeds its budget")
    request = json.loads(data)
    global NATIVE_GITHUB_TOKEN
    token = request.get("githubToken", "")
    if token and (not isinstance(token, str) or not re.fullmatch(r"[A-Za-z0-9_]{20,255}", token)):
        raise RuntimeError("Invalid release credential")
    NATIVE_GITHUB_TOKEN = token
    progress("checking")
    driver, item = request["driver"], request["item"]
    restart_receipt = {}
    if driver["kind"] == "docker":
        installed = docker_update(driver, item, request["automatic"])
    elif driver["kind"] == "home-assistant":
        installed, restart_receipt = ha_install_update(driver, item, request["automatic"], request.get("installLatest", False))
    elif driver["kind"] == "apt":
        installed, restart_receipt = apt_update(item, request["automatic"])
    elif driver["kind"] == "native":
        before = service_snapshot()
        installed = native_update(driver, item)
        restart_receipt = {"restartChanges": service_changes(before, service_snapshot())}
    else:
        raise RuntimeError("Unsupported updater")
    receipt = {"complete": True, "installed": installed, "rebootRequired": None if driver["kind"] == "home-assistant" else reboot_required(), "health": UPDATE_HEALTH, **restart_receipt}
    if driver.get("release") == "openclaw":
        receipt["warnings"] = ["OpenClaw-specific advisories are retained in its native update report; version and health verification do not clear those advisories."]
    if driver["kind"] == "docker":
        receipt["containerId"] = command(["/usr/bin/docker", "inspect", "--format", "{{.Id}}", driver["name"]])
    print(json.dumps(receipt), flush=True)


if __name__ == "__main__":
    def interrupted(_number, _frame):
        raise SystemExit(1)
    signal.signal(signal.SIGHUP, interrupted)
    signal.signal(signal.SIGTERM, interrupted)
    try:
        main()
    except Exception as error:
        print(json.dumps({"complete": False, **({"reason": error.reason} if isinstance(error, UpdateRefusal) else {})}), flush=True)
        sys.exit(1)
