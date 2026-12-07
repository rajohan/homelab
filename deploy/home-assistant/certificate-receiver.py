#!/usr/bin/env python3
"""Restricted TLS receiver: fixed local destinations, validated material, no shell API."""
import fcntl
import grp
import hashlib
import json
import os
from pathlib import Path
import re
import socket
import ssl
import struct
import subprocess
import sys
import tempfile
import time

ROOT = Path('/etc/homelab-certificates')
if Path('/share/homelab-certificates/receiver.json').exists():
    ROOT = Path('/share/homelab-certificates')


def run(args, timeout=35):
    p = subprocess.run(args, stdout=subprocess.PIPE, stderr=subprocess.PIPE, timeout=timeout)
    if p.returncode:
        raise RuntimeError('Local certificate operation failed: ' + Path(args[0]).name)
    return p.stdout


def atomic(path, data, mode=0o600, gid=0):
    fd, temp = tempfile.mkstemp(prefix='.tls-', dir=path.parent)
    try:
        with os.fdopen(fd, 'wb') as stream:
            os.fchmod(stream.fileno(), mode)
            os.fchown(stream.fileno(), 0, gid)
            stream.write(data)
            stream.flush()
            os.fsync(stream.fileno())
        os.replace(temp, path)
    finally:
        if os.path.exists(temp):
            os.unlink(temp)


def material(payload, directory):
    if set(payload) != {'certificate', 'private_key'}:
        raise ValueError('Invalid protocol fields')
    for field in payload.values():
        if not isinstance(field, str) or len(field) > 20000:
            raise ValueError('Invalid material size')
    cert = directory / 'fullchain.pem'
    key = directory / 'privkey.pem'
    atomic(cert, payload['certificate'].encode('ascii'))
    atomic(key, payload['private_key'].encode('ascii'))
    ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER).load_cert_chain(str(cert), str(key))
    decoded = ssl._ssl._test_decode_cert(str(cert))
    if set(decoded.get('subjectAltName', [])) != {('DNS', 'home.rajohan.no'), ('DNS', '*.home.rajohan.no')}:
        raise ValueError('Only the internal wildcard is accepted')
    if ssl.cert_time_to_seconds(decoded['notAfter']) < time.time() + 14 * 86400:
        raise ValueError('Certificate validity is too short')
    blocks = re.findall(rb'-----BEGIN CERTIFICATE-----.*?-----END CERTIFICATE-----', cert.read_bytes(), re.S)
    if len(blocks) < 2:
        raise ValueError('An intermediate certificate is required')
    atomic(directory / 'leaf.pem', blocks[0] + b'\n')
    atomic(directory / 'chain.pem', b'\n'.join(blocks[1:]) + b'\n')
    run(['openssl', 'verify', '-purpose', 'sslserver', '-verify_hostname', 'dns.home.rajohan.no',
         '-CApath', '/etc/ssl/certs', '-untrusted', str(directory / 'chain.pem'), str(directory / 'leaf.pem')])
    der = ssl.PEM_cert_to_DER_cert(blocks[0].decode('ascii'))
    return der, ssl.cert_time_to_seconds(decoded['notAfter'])


def verify(config, expected):
    context = ssl.create_default_context()
    for endpoint in config['endpoints']:
        with socket.create_connection((endpoint['address'], endpoint['port']), timeout=5) as conn:
            if endpoint.get('postgres'):
                conn.sendall(struct.pack('!II', 8, 80877103))
                if conn.recv(1) != b'S':
                    raise RuntimeError('PostgreSQL TLS was not accepted')
            with context.wrap_socket(conn, server_hostname=endpoint['name']) as secured:
                if secured.getpeercert(binary_form=True) != expected:
                    raise RuntimeError('Service has not loaded the expected certificate')


def reload_service(config):
    role = config['role']
    if role == 'adguard':
        run(['systemctl', 'kill', '--kill-whom=main', '--signal=HUP', 'AdGuardHome.service'])
    elif role == 'ha':
        run(['ha', 'apps', 'restart', 'core_nginx_proxy'], timeout=75)
    else:
        if role == 'nginx':
            run(['nginx', '-t'])
        run(['systemctl', 'reload', config['service']])


def wait_verified(config, expected):
    for attempt in range(15):
        try:
            verify(config, expected)
            return
        except (OSError, RuntimeError):
            if attempt == 14:
                raise
            time.sleep(1)


def main():
    os.umask(0o077)
    if os.geteuid() != 0 or os.environ.get('SSH_ORIGINAL_COMMAND', ''):
        raise ValueError('Only the fixed certificate protocol is permitted')
    config_path = ROOT / 'receiver.json'
    if config_path.is_symlink() or config_path.stat().st_uid != 0 or config_path.stat().st_mode & 0o022:
        raise ValueError('Unsafe receiver configuration')
    config = json.loads(config_path.read_text())
    lock = (ROOT / 'receiver.lock').open('a')
    fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
    journal = ROOT / 'pending.json'
    if journal.exists():
        saved = json.loads(journal.read_text())['old']
        restore(config, [Path(config['certificate']), Path(config['private_key'])],
                [(s.encode('ascii'), m, g, link) for s, m, g, link in saved])
        journal.unlink()
    payload = sys.stdin.buffer.read(45001)
    if len(payload) > 45000:
        raise ValueError('Input exceeds protocol limit')
    # Private staging is removed even when validation fails; no secrets enter logs.
    with tempfile.TemporaryDirectory(prefix='.candidate-', dir=ROOT) as name:
        candidate = Path(name)
        expected, expires = material(json.loads(payload), candidate)
        fingerprint = hashlib.sha256(expected).hexdigest()
        targets = [Path(config['certificate']), Path(config['private_key'])]
        old = [(p.read_bytes(), p.stat().st_mode & 0o777, p.stat().st_gid,
                os.readlink(p) if p.is_symlink() else None) for p in targets]
        old_expiry = ssl.cert_time_to_seconds(ssl._ssl._test_decode_cert(str(targets[0]))['notAfter'])
        if expires < old_expiry:
            raise ValueError('Refusing to replace a newer certificate')
        pair = [candidate / 'fullchain.pem', candidate / 'privkey.pem']
        changed = any(p.read_bytes() != q.read_bytes() for p, q in zip(targets, pair))
        if not changed:
            try:
                verify(config, expected)
            except (OSError, RuntimeError):
                reload_service(config)
                wait_verified(config, expected)
        else:
            # Persist recovery material before replacing the two service files.
            # A killed process is recovered before accepting the next request.
            atomic(journal, json.dumps({'old': [(b.decode('ascii'), m, g, link) for b, m, g, link in old]}).encode())
            try:
                if config['role'] == 'pve':
                    run(['pvenode', 'cert', 'set', str(pair[0]), str(pair[1]), '--force', '1'])
                else:
                    gid = grp.getgrnam(config['group']).gr_gid
                    for target, source in zip(targets, pair):
                        atomic(target, source.read_bytes(), 0o640, gid)
                reload_service(config)
                wait_verified(config, expected)
            except Exception:
                restore(config, targets, old)
                journal.unlink()
                raise
            journal.unlink()
        atomic(ROOT / 'status.json', json.dumps({'fingerprint': fingerprint, 'expires': expires,
               'last_verified': int(time.time()), 'changed': changed}).encode())
        print(json.dumps({'ok': True, 'changed': changed, 'fingerprint': fingerprint, 'expires': expires}))


def restore(config, targets, old):
    if config['role'] == 'pve':
        with tempfile.TemporaryDirectory(prefix='.restore-', dir=ROOT) as name:
            pair = [Path(name) / 'cert.pem', Path(name) / 'key.pem']
            for target, value in zip(pair, old):
                atomic(target, value[0])
            run(['pvenode', 'cert', 'set', str(pair[0]), str(pair[1]), '--force', '1'])
    else:
        for target, (data, mode, gid, link) in zip(targets, old):
            if link is not None:
                temporary = target.with_name('.' + target.name + '.restore')
                os.symlink(link, temporary)
                os.replace(temporary, target)
            else:
                atomic(target, data, mode, gid)
    reload_service(config)
    leaf = re.search(rb'-----BEGIN CERTIFICATE-----.*?-----END CERTIFICATE-----', old[0][0], re.S)
    wait_verified(config, ssl.PEM_cert_to_DER_cert(leaf.group().decode('ascii')))


if __name__ == '__main__':
    try:
        main()
    except Exception as error:
        print(json.dumps({'ok': False, 'error': type(error).__name__,
                          'message': 'TLS deployment rejected or rolled back; inspect local service status.'}))
        sys.exit(1)
