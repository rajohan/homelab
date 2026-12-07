#!/usr/bin/env python3
"""Read-only DB backup checks; publish only fixed numeric textfile metrics.

Reads service-manager state and bounded owned manifest/file metadata, never SQL,
dump contents, role credentials or subprocess logs. --stdout makes no writes.
"""
import argparse
from datetime import datetime, timezone
import json
import os
from pathlib import Path
import re
import socket
import stat
import subprocess
import tempfile
import time

BASE = Path('/var/lib/homelab-pg-dumps')
OUTPUT = Path('/var/lib/node_exporter/textfile_collector/host-health.prom')
TASK = 'db-selected-logical'
UNIT = 'homelab-database-backup'
OWNER = 'homelab-selected-pg-dumps-v1'
CONFIG = Path('/etc/homelab-database/backup.json')
# Historical names are accepted only inside owned, validated scheduled backup sets.
KNOWN_DATABASES = frozenset({'homelab_dashboard', 'homelab_auth', 'nextcloud', 'shlink', 'aiomanager',
    'aiometadata', 'aiostreams', 'pgadmin_config', 'authelia', 'crowdsec', 'prowlarr', 'prowlarr_log'})
SET = re.compile(r'selected-(\d{8}T\d{6}Z)-[0-9a-f]{16}')


def private(path, directory=False):
    info = path.lstat()
    expected = stat.S_ISDIR if directory else stat.S_ISREG
    if (not expected(info.st_mode) or info.st_uid != 0 or path.resolve() != path
            or stat.S_IMODE(info.st_mode) != (0o700 if directory else 0o600)):
        raise ValueError('Untrusted private metadata')
    return info


def manifests(now):
    private(CONFIG)
    expected = json.loads(CONFIG.read_text()).get('databases', [])
    if not expected or len(set(expected)) != len(expected) or not set(expected) <= KNOWN_DATABASES:
        raise ValueError('Invalid current database inventory')
    current = frozenset(expected)
    private(BASE, directory=True)
    if (BASE / '.owner').stat().st_size > 100:
        raise ValueError('Oversized ownership marker')
    private(BASE / '.owner')
    if (BASE / '.owner').read_text().strip() != OWNER:
        raise ValueError('Wrong ownership marker')
    entries = list(BASE.iterdir())
    if len(entries) > 64:
        raise ValueError('Unexpected directory growth')
    sets = [p for p in entries if SET.fullmatch(p.name)]
    newest = 0.0
    for directory in sets:
        private(directory, directory=True)
        manifest = directory / 'manifest.json'
        if private(manifest).st_size > 16384:
            raise ValueError('Oversized manifest')
        data = json.loads(manifest.read_text())
        stamp = SET.fullmatch(directory.name).group(1)
        selected = frozenset(data.get('databases', []))
        if (data.get('owner') != OWNER or data.get('set') != directory.name
                or data.get('created_utc') != stamp or (not selected or not selected <= KNOWN_DATABASES)):
            raise ValueError('Manifest identity mismatch')
        files = data.get('files', {})
        if set(files) != {'globals.sql', *(d + '.dump' for d in selected)}:
            raise ValueError('Incomplete selected backup')
        if {p.name for p in directory.iterdir()} != {*files, 'manifest.json'}:
            raise ValueError('Unexpected archive entries')
        for name, metadata in files.items():
            if (type(metadata.get('bytes')) is not int or metadata['bytes'] <= 0
                    or not re.fullmatch(r'[0-9a-f]{64}', metadata.get('sha256', ''))
                    or private(directory / name).st_size != metadata['bytes']):
                raise ValueError('Archive metadata mismatch')
        created = datetime.strptime(stamp, '%Y%m%dT%H%M%SZ').replace(tzinfo=timezone.utc).timestamp()
        if created > now + 300:
            raise ValueError('Future manifest')
        # A known historical superset still covers every current database.
        # Older sets without Shlink cannot satisfy current coverage.
        if current <= selected:
            newest = max(newest, created)
    return newest


def command(argv):
    result = subprocess.run(argv, capture_output=True, text=True, timeout=6,
                            env={'PATH': '/usr/sbin:/usr/bin:/sbin:/bin', 'LC_ALL': 'C'})
    if result.returncode or len(result.stdout) > 65536:
        raise ValueError('Bounded state command failed')
    return result.stdout


def kv(text):
    return dict(line.split('=', 1) for line in text.splitlines() if '=' in line)


def metric(name, value, labels=None):
    suffix = '' if labels is None else '{' + ','.join(k + '=' + json.dumps(v) for k, v in labels.items()) + '}'
    return name + suffix + ' ' + str(float(value))


def collect(now):
    lines = []
    latest = 0
    try:
        latest = manifests(now)
        manifest_ok = 1
    except Exception:
        manifest_ok = 0
    lines.append(metric('homelab_host_health_collector_success', manifest_ok, {'collector': 'backup-manifest'}))
    try:
        service = kv(command(['systemctl', 'show', UNIT + '.service', '-p', 'LoadState', '-p', 'Result', '-p', 'ActiveState']))
        timer = kv(command(['systemctl', 'show', UNIT + '.timer', '-p', 'LoadState', '-p', 'UnitFileState', '-p', 'ActiveState']))
        if service.get('LoadState') != 'loaded' or timer.get('LoadState') != 'loaded':
            raise ValueError('Missing backup unit')
        failed = service.get('Result') != 'success'
        values = {
            'current_failed': failed,
            'current_running': service.get('ActiveState') in {'active', 'activating'},
            'timer_enabled': timer.get('UnitFileState') == 'enabled',
            'timer_active': timer.get('ActiveState') == 'active',
            'last_success_timestamp_seconds': latest,
            'history_known': latest > 0 or failed,
            'last_completed_success': latest > 0 and not failed,
            'max_age_seconds': 32 * 3600,
        }
        for name, value in values.items():
            lines.append(metric('homelab_backup_' + name, value, {'task': TASK}))
        unit_ok = 1
    except Exception:
        unit_ok = 0
    lines.append(metric('homelab_host_health_collector_success', unit_ok, {'collector': 'backup-unit'}))
    lines.append(metric('homelab_host_health_last_run_timestamp_seconds', now))
    return '\n'.join(lines) + '\n'


def publish(text):
    parent = OUTPUT.parent
    info = parent.lstat()
    if (not stat.S_ISDIR(info.st_mode) or info.st_uid != 0 or stat.S_IMODE(info.st_mode) & 0o022
            or parent.resolve() != parent or OUTPUT.is_symlink()):
        raise ValueError('Untrusted metric directory')
    if OUTPUT.exists() and (not stat.S_ISREG(OUTPUT.lstat().st_mode) or OUTPUT.stat().st_uid != 0):
        raise ValueError('Untrusted metric file')
    fd, name = tempfile.mkstemp(prefix='.db-backup-health.', dir=parent)
    try:
        with os.fdopen(fd, 'w', encoding='ascii') as output:
            os.fchmod(output.fileno(), 0o644)
            output.write(text)
            output.flush()
            os.fsync(output.fileno())
        os.replace(name, OUTPUT)
    finally:
        if os.path.exists(name):
            os.unlink(name)


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--stdout', action='store_true')
    args = parser.parse_args()
    if os.geteuid() != 0 or socket.gethostname().split('.')[0] != 'db':
        raise SystemExit('Run as root on DB only')
    output = collect(time.time())
    if args.stdout:
        print(output, end='')
    else:
        publish(output)
