#!/usr/bin/env python3
"""Owned apex/media A and approved AAAA updater. Read-only by default; no deletions."""
import argparse
import ipaddress
import json
import os
from pathlib import Path
import re
import socket
import stat
import subprocess
import sys
import tempfile
import urllib.parse
import urllib.request

NAMES = ('rajohan.no', 'proxy.rajohan.no')
PROXY_BY_NAME = {'rajohan.no': True, 'proxy.rajohan.no': False}
CONFIG = Path('/etc/homelab-edge-ddns.json')
STATE = Path('/var/lib/homelab-edge-ddns/owned-records.json')


def approved_names(value):
    if not isinstance(value, list) or tuple(value) != NAMES:
        raise ValueError('Names outside the explicit apex/media approval')
    return tuple(value)


class NoRedirect(urllib.request.HTTPRedirectHandler):
    def redirect_request(self, *args, **kwargs):
        return None


def public_ip(value, version):
    ip = ipaddress.ip_address(value)
    if ip.version != version or not ip.is_global or ip.is_multicast:
        raise ValueError('Public unicast address required')
    return str(ip)


def interface_addresses():
    data = json.loads(subprocess.check_output(['/usr/sbin/ip', '-j', 'address', 'show', 'dev', 'ens19'], timeout=5))
    if len(data) != 1:
        raise ValueError('Unexpected Edge interface inventory')
    values = data[0]['addr_info']
    if not any(a.get('family') == 'inet' and a.get('local') == '10.77.50.2' for a in values):
        raise ValueError('Exact Edge IPv4 address is required independently of IPv6')
    return values


def local_ipv6(info):
    values = []
    for a in info:
        if a.get('family') != 'inet6' or a.get('scope') != 'global':
            continue
        flags = set(a.get('flags', []))
        if any(a.get(k, False) for k in ('temporary', 'deprecated', 'tentative', 'dadfailed')) or flags & {'temporary', 'deprecated', 'tentative', 'dadfailed'}:
            continue
        if a.get('preferred_life_time') == 0 or a.get('valid_life_time') == 0:
            continue
        if not ipaddress.ip_address(a['local']).is_global:
            continue
        values.append(public_ip(a['local'], 6))
    if len(set(values)) != 1:
        raise ValueError('Require one preferred non-temporary global IPv6')
    return values[0]


def observed_ipv6(info, required):
    try:
        return local_ipv6(info)
    except ValueError:
        if required:
            raise
        # An A-only updater must keep working during IPv6 prefix rotation or
        # temporary loss. This does not disable or delete any IPv6 configuration.
        return None


def read_config():
    s = CONFIG.lstat()
    if not stat.S_ISREG(s.st_mode) or s.st_uid != 0 or s.st_mode & 0o022:
        raise ValueError('Unsafe public DDNS config')
    d = json.loads(CONFIG.read_text())
    if set(d) != {'names', 'zone', 'owner', 'publish_approved', 'wan_ipv6_approved'}:
        raise ValueError('Unexpected config keys')
    approved_names(d['names'])
    if d['zone'] != 'rajohan.no' or not re.fullmatch(r'homelab-edge-[a-f0-9]{32}', d['owner']):
        raise ValueError('Names/owner outside approved scope')
    if not isinstance(d['publish_approved'], bool) or not isinstance(d['wan_ipv6_approved'], bool):
        raise ValueError('Explicit boolean activation guards required')
    return d


def save_state(state):
    fd, name = tempfile.mkstemp(prefix='.ddns-', dir=STATE.parent)
    try:
        with os.fdopen(fd, 'w') as f:
            json.dump(state, f, sort_keys=True)
            f.write('\n')
            f.flush()
            os.fsync(f.fileno())
        os.chmod(name, 0o600)
        os.replace(name, STATE)
        fd = os.open(STATE.parent, os.O_RDONLY | os.O_DIRECTORY)
        try:
            os.fsync(fd)
        finally:
            os.close(fd)
    finally:
        if os.path.exists(name):
            os.unlink(name)


def check_record(record, name, kind, owner, saved):
    if record['name'] != name or record['type'] != kind or record.get('comment') != owner:
        raise ValueError('Existing record is not owned by this exact updater')
    if record.get('proxied') is not PROXY_BY_NAME[name]:
        raise ValueError('Owned record proxy mode changed; manual review required')
    if saved and record['id'] != saved['id']:
        raise ValueError('Owned record ID changed')


def run(apply=False):
    if socket.gethostname().split('.')[0] != 'edge':
        raise ValueError('Expected Edge')
    conf = read_config()
    names = approved_names(conf['names'])
    if apply and not conf['publish_approved']:
        raise ValueError('Explicit WAN/public-DNS activation approval is required')
    # AAAA is published only after the matching WAN rule has been verified.
    kinds = ('A', 'AAAA') if conf['wan_ipv6_approved'] else ('A',)
    ipv6 = observed_ipv6(interface_addresses(), conf['wan_ipv6_approved'])
    credential_dir = os.environ.get('CREDENTIALS_DIRECTORY')
    token_path = Path(credential_dir) / 'cloudflare-dns-token' if credential_dir else Path('/etc/homelab-edge/secrets/cloudflare-dns-token')
    token = token_path.read_text().strip()
    if not token or '\n' in token:
        raise ValueError('Invalid protected credential')
    opener = urllib.request.build_opener(NoRedirect)

    def api(method, path, payload=None):
        raw = json.dumps(payload).encode() if payload is not None else None
        request = urllib.request.Request('https://api.cloudflare.com/client/v4/' + path, data=raw,
            headers={'Authorization': 'Bearer ' + token, 'Content-Type': 'application/json'}, method=method)
        with opener.open(request, timeout=15) as response:
            value = json.load(response)
        if value.get('success') is not True:
            raise ValueError('Cloudflare API operation failed')
        return value['result']

    # Numeric IPv4 destination prevents accidentally publishing the outbound
    # IPv6 address or resolver address. This request carries no API credentials.
    with opener.open('https://1.1.1.1/cdn-cgi/trace', timeout=10) as response:
        trace = response.read(4096).decode('ascii')
    addresses = {'A': public_ip(dict(line.split('=', 1) for line in trace.splitlines() if '=' in line)['ip'], 4), 'AAAA': ipv6}
    zones = api('GET', 'zones?' + urllib.parse.urlencode({'name': 'rajohan.no'}))
    if len(zones) != 1 or zones[0]['name'] != 'rajohan.no':
        raise ValueError('Require exact Cloudflare zone')
    base = 'zones/' + zones[0]['id'] + '/dns_records'
    state = {'owner': conf['owner'], 'records': {}}
    if STATE.exists():
        s = STATE.lstat()
        if not stat.S_ISREG(s.st_mode) or s.st_mode & 0o077:
            raise ValueError('Unsafe owned-record state')
        state = json.loads(STATE.read_text())
        if state.get('owner') != conf['owner']:
            raise ValueError('State belongs to another updater')
    changes = []
    for name in names:
        records = api('GET', base + '?' + urllib.parse.urlencode({'name': name, 'per_page': 100}))
        allowed_types = {'A', 'AAAA', 'MX', 'TXT', 'CAA'} if name == 'rajohan.no' else {'A', 'AAAA'}
        if len(records) >= 100 or any(r['name'] != name or r['type'] not in allowed_types for r in records):
            raise ValueError('Existing exact hostname record needs manual review')
        # Apex mail, SPF and validation records are only observed, never altered.
        if not conf['wan_ipv6_approved'] and any(r['type'] == 'AAAA' for r in records):
            raise ValueError('Existing AAAA requires explicit IPv6 WAN verification; never silently remove it')
        for kind in kinds:
            key = name + '/' + kind
            matching = [r for r in records if r['type'] == kind]
            if len(matching) > 1:
                raise ValueError('Multiple address records require review')
            current = matching[0] if matching else None
            if current:
                check_record(current, name, kind, conf['owner'], state['records'].get(key))
                state['records'][key] = {'id': current['id']}
            elif key in state['records']:
                raise ValueError('Previously owned record disappeared; do not silently recreate')
            if not current or current['content'] != addresses[kind]:
                changes.append((key, current, {'name': name, 'type': kind, 'content': addresses[kind], 'proxied': PROXY_BY_NAME[name], 'ttl': 1 if PROXY_BY_NAME[name] else 120, 'comment': conf['owner']}))
    expected_keys = {name + '/' + kind for name in names for kind in kinds}
    if set(state['records']) - expected_keys:
        raise ValueError('Migrate owned-record state explicitly; old seven-host state must not persist')
    # Every selected record is read and ownership-checked before the first write.
    if apply:
        for key, current, payload in changes:
            value = api('PATCH' if current else 'POST', base + ('/' + current['id'] if current else ''), payload)
            check_record(value, payload['name'], payload['type'], conf['owner'], state['records'].get(key))
            state['records'][key] = {'id': value['id']}
            save_state(state)
        save_state(state)
    print(json.dumps({'mode': 'applied' if apply else 'read-only-plan', 'names': list(names),
        'ipv4': addresses['A'], 'ipv6': addresses['AAAA'], 'changed_or_planned_records': len(changes),
        'public_dns_writes': len(changes) if apply else 0, 'proxy_by_name': PROXY_BY_NAME,
        'published_types': list(kinds), 'ipv6_configuration_changed': False,
        'public_ipv6_pending_wan_verification': not conf['wan_ipv6_approved']}))


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--apply', action='store_true')
    args = parser.parse_args()
    try:
        # systemd already serializes the unit; an explicit lock also protects
        # operator-triggered runs. Read-only plan never creates local state.
        if args.apply:
            import fcntl
            fd = os.open(STATE.parent / '.lock', os.O_WRONLY | os.O_CREAT | os.O_NOFOLLOW, 0o600)
            with os.fdopen(fd, 'w') as lock:
                fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
                run(True)
        else:
            run(False)
    except Exception as exc:
        print('DDNS stopped: ' + type(exc).__name__ + '; private API details suppressed', file=sys.stderr)
        raise SystemExit(1)
