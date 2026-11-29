"""Publish the current Core instance's restart flag for the Homelab guest observer."""
import json
from pathlib import Path
import sys
from tempfile import NamedTemporaryFile
import time


def publish(required, directory=Path("/run")):
    boot_id = Path("/proc/sys/kernel/random/boot_id").read_text().strip()
    # Field 22 follows the parenthesized process name, which may itself contain spaces.
    start_ticks = Path("/proc/1/stat").read_text().rsplit(")", 1)[1].split()[19]
    sample = {
        "required": required,
        "observedAt": time.time(),
        "instance": f"{boot_id}:{start_ticks}",
    }
    with NamedTemporaryFile(mode="w", dir=directory, delete=False) as handle:
        temporary = Path(handle.name)
        try:
            handle.write(json.dumps(sample) + "\n")
            handle.flush()
            temporary.replace(directory / "homelab-core-restart.json")
        finally:
            temporary.unlink(missing_ok=True)


if __name__ == "__main__":
    if len(sys.argv) != 2 or sys.argv[1] not in ("required", "clear"):
        raise SystemExit("Expected the observed Core restart state")
    publish(sys.argv[1] == "required")
