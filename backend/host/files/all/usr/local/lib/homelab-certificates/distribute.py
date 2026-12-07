#!/usr/bin/env python3
"""Distribute the existing internal wildcard from Traefik; never log key material."""
from concurrent.futures import ThreadPoolExecutor
import base64
import fcntl
import hashlib
import json
import os
from pathlib import Path
import re
import socket
import ssl
import subprocess
import tempfile
import time

ROOT = Path('/etc/homelab-certificates')
STATE = Path('/var/lib/homelab-certificates')
METRICS = Path('/var/lib/node_exporter/textfile_collector/certificates.prom')


def atomic(path, content, mode):
    fd, name = tempfile.mkstemp(prefix='.certificates-', dir=path.parent)
    try:
        with os.fdopen(fd, 'w') as stream:
            os.fchmod(stream.fileno(), mode)
            stream.write(content)
            stream.flush()
            os.fsync(stream.fileno())
        os.replace(name, path)
    finally:
        if os.path.exists(name):
            os.unlink(name)


def send(target, payload, fingerprint):
    command = ['ssh', '-T', '-i', str(ROOT / 'id_ed25519'), '-o', 'IdentitiesOnly=yes',
               '-o', 'BatchMode=yes', '-o', 'StrictHostKeyChecking=yes', '-o', 'ForwardAgent=no',
               '-o', 'ConnectTimeout=8', '-o', 'ServerAliveInterval=10', '-o', 'ServerAliveCountMax=2',
               '-o', 'UserKnownHostsFile=' + str(ROOT / 'known_hosts'), target.get('ssh_user', 'rajohan') + '@' + target['address']]
    try:
        response = subprocess.run(command, input=payload, capture_output=True, timeout=110)
        result = json.loads(response.stdout)
        return response.returncode == 0 and result.get('ok') is True and result.get('fingerprint') == fingerprint
    except (ValueError, OSError, subprocess.TimeoutExpired):
        return False


def main():
    if os.geteuid() != 0 or socket.gethostname().split('.')[0] != 'edge':
        raise RuntimeError('Expected root on Edge')
    os.umask(0o077)
    lock = (STATE / 'distribute.lock').open('a')
    fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
    config = json.loads((ROOT / 'targets.json').read_text())
    previous_path = STATE / 'status.json'
    previous = json.loads(previous_path.read_text()) if previous_path.exists() else {}
    now = int(time.time())
    outcome = {'last_run': now, 'source_ok': False, 'targets': previous.get('targets', {})}
    try:
        acme = json.loads(Path('/var/lib/homelab-edge/acme.json').read_text())
        candidates = [c for c in acme['homelab']['Certificates']
                      if c['domain']['main'] == 'home.rajohan.no' and c['domain'].get('sans') == ['*.home.rajohan.no']]
        if len(candidates) != 1:
            raise ValueError('Expected exactly one internal wildcard')
        cert = base64.b64decode(candidates[0]['certificate'], validate=True).decode('ascii')
        key = base64.b64decode(candidates[0]['key'], validate=True).decode('ascii')
        leaf = re.search(r'-----BEGIN CERTIFICATE-----.*?-----END CERTIFICATE-----', cert, re.S).group()
        fingerprint = hashlib.sha256(ssl.PEM_cert_to_DER_cert(leaf)).hexdigest()
        payload = json.dumps({'certificate': cert, 'private_key': key}).encode()
        outcome['source_ok'] = True
        # Two workers: unrelated failures do not prevent the remaining recipients.
        with ThreadPoolExecutor(max_workers=2) as pool:
            futures = [(t, pool.submit(send, t, payload, fingerprint)) for t in config['targets']]
            for target, future in futures:
                ok = future.result()
                name = target['name']
                old = outcome['targets'].get(name, {})
                outcome['targets'][name] = {'ok': ok, 'last_success': now if ok else old.get('last_success', 0)}
                print(json.dumps({'target': name, 'ok': ok}), flush=True)
        outcome['fingerprint'] = fingerprint
    except Exception as error:
        print(json.dumps({'source_ok': False, 'error': type(error).__name__}), flush=True)
        for target in config['targets']:
            old = outcome['targets'].get(target['name'], {})
            outcome['targets'][target['name']] = {'ok': False, 'last_success': old.get('last_success', 0)}
    lines = [f'homelab_certificate_distributor_last_run_seconds {now}',
             f'homelab_certificate_source_ok {int(outcome["source_ok"])}']
    for name, status in sorted(outcome['targets'].items()):
        lines += [f'homelab_certificate_distribution_ok{{target="{name}"}} {int(status["ok"])}',
                  f'homelab_certificate_distribution_last_success_seconds{{target="{name}"}} {status["last_success"]}']
    atomic(previous_path, json.dumps(outcome, indent=2) + '\n', 0o600)
    atomic(METRICS, '\n'.join(lines) + '\n', 0o644)
    return 0 if outcome['source_ok'] and all(t['ok'] for t in outcome['targets'].values()) else 1


if __name__ == '__main__':
    raise SystemExit(main())
