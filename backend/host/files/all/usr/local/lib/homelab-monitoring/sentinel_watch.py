#!/usr/bin/env python3
"""One independent Sentinel check cycle. No dependencies outside Python stdlib.

Normal mode may send Pushover and Healthchecks requests. --dry-run performs only
local HTTPS checks, without config/state writes or external requests. --self-test
is completely offline. Response bodies, keys and heartbeat URLs are never logged.
"""
import argparse
import http.client
import ipaddress
import json
import os
from pathlib import Path
import queue
import re
import signal
import socket
import ssl
import stat
import threading
import time
from urllib.parse import urlencode, urlsplit
import uuid

CONFIG = Path('/run/homelab-secrets/sentinel-watch.json')
STATE_DIR = Path('/var/lib/sentinel-watch')
METRICS = Path('/var/lib/node_exporter/textfile_collector/sentinel-watch.prom')
TARGETS = {
    'pve': ('pve.home.rajohan.no', '10.77.10.10', '/'),
    'grafana': ('monitor.home.rajohan.no', '10.77.20.3', '/api/health'),
    'victoriametrics': ('monitor.home.rajohan.no', '10.77.20.3', '/health/victoriametrics'),
    'vmalert': ('monitor.home.rajohan.no', '10.77.20.3', '/health/vmalert'),
    'alertmanager': ('monitor.home.rajohan.no', '10.77.20.3', '/health/alertmanager'),
    'loki': ('monitor.home.rajohan.no', '10.77.20.3', '/health/loki'),
}
TARGETS_IPV6 = {name: ('fde7:3c56:e387:10::10' if name == 'pve' else 'fde7:3c56:e387:20::3') for name in TARGETS}
GRACE = 180
FAILURES = 3
REPEAT = 4 * 3600
RETRY = 60


class WatchError(Exception):
    """Only fixed, non-secret error categories should be reported."""


class LoopDeadline(BaseException):
    """Must bypass nonfatal network-exception handlers and stop the cycle."""


def remaining(deadline):
    value = deadline - time.monotonic()
    if value <= 0:
        raise TimeoutError('deadline')
    return value


class PinnedHTTPS(http.client.HTTPSConnection):
    """Connect to either IP family while preserving Host, SNI and certificate verification."""
    def __init__(self, hostname, address, deadline):
        super().__init__(hostname, 443, timeout=remaining(deadline),
                         context=ssl.create_default_context())
        self.address = str(ipaddress.ip_address(address))
        self.family = socket.AF_INET6 if ipaddress.ip_address(address).version == 6 else socket.AF_INET
        self.deadline = deadline

    def connect(self):
        raw = socket.socket(self.family, socket.SOCK_STREAM)
        try:
            raw.settimeout(remaining(self.deadline))
            raw.connect((self.address, 443))
            raw.settimeout(remaining(self.deadline))
            self.sock = self._context.wrap_socket(raw, server_hostname=self.host)
        except BaseException:
            raw.close()
            raise


def https(hostname, address, path, *, method='GET', payload=None, timeout=4,
          max_body=8192, read_body=True):
    deadline = time.monotonic() + timeout
    conn = PinnedHTTPS(hostname, address, deadline)
    try:
        body = None if payload is None else json.dumps(payload, separators=(',', ':')).encode()
        headers = {'User-Agent': 'homelab-sentinel-watch/1', 'Connection': 'close'}
        if body is not None:
            headers['Content-Type'] = 'application/json'
        if hostname == 'cloudflare-dns.com':
            headers['Accept'] = 'application/dns-json'
        conn.connect()
        conn.sock.settimeout(remaining(deadline))
        conn.request(method, path, body=body, headers=headers)
        conn.sock.settimeout(remaining(deadline))
        response = conn.getresponse()
        data = response.read(max_body + 1) if read_body else b''
        if len(data) > max_body:
            raise WatchError('oversized-response')
        return response.status, data
    finally:
        conn.close()


def bounded_call(function, timeout):
    """Bound resolver/HTTP waiting; worker threads never keep the process alive."""
    result = queue.Queue(maxsize=1)
    def worker():
        try:
            result.put((True, function()))
        except Exception as error:
            result.put((False, error))
    threading.Thread(target=worker, daemon=True).start()
    try:
        ok, value = result.get(timeout=timeout)
    except queue.Empty:
        raise TimeoutError('deadline') from None
    if not ok:
        raise value
    return value


def public_ipv4(values):
    result = []
    for value in values:
        try:
            address = ipaddress.IPv4Address(value)
            if address.is_global and str(address) not in result:
                result.append(str(address))
        except ipaddress.AddressValueError:
            pass
    return result[:2]


def external_addresses(hostname, deadline):
    if hostname not in ('api.pushover.net', 'hc-ping.com'):
        raise WatchError('external-host-not-allowed')
    try:
        answers = bounded_call(lambda: socket.getaddrinfo(hostname, 443,
                               family=socket.AF_INET, type=socket.SOCK_STREAM),
                               min(0.7, remaining(deadline)))
        addresses = public_ipv4(item[4][0] for item in answers)
        if addresses:
            return addresses
    except (OSError, TimeoutError):
        pass
    # Only public notification/heartbeat names are disclosed to this fallback.
    # Bootstrap is numeric; both DoH and destination TLS verify their hostnames.
    path = '/dns-query?' + urlencode({'name': hostname, 'type': 'A'})
    for bootstrap in ('1.1.1.1', '1.0.0.1'):
        try:
            status, data = https('cloudflare-dns.com', bootstrap, path,
                                 timeout=min(1.4, remaining(deadline)))
            answer = json.loads(data)
            if status == 200 and isinstance(answer, dict) and answer.get('Status') == 0:
                addresses = public_ipv4(item.get('data', '') for item in answer.get('Answer', [])
                                        if item.get('type') == 1)
                if addresses:
                    return addresses
        except (OSError, ValueError, WatchError, http.client.HTTPException):
            pass
    raise WatchError('external-dns-unavailable')


def external_request(hostname, path, *, payload=None, timeout=6):
    def operation():
        deadline = time.monotonic() + timeout
        address = external_addresses(hostname, deadline)[0]
        # Exactly one POST attempt in this invocation: no ambiguous same-cycle
        # resend to another IP after a response was lost.
        return https(hostname, address, path, method='POST' if payload is not None else 'GET',
                     payload=payload, timeout=remaining(deadline))
    return bounded_call(operation, timeout)


def probe(name):
    host, address, path = TARGETS[name]
    try:
        deadline = time.monotonic() + 8
        for target in (address, TARGETS_IPV6[name]):
            status, data = https(host, target, path, timeout=min(4, remaining(deadline)),
                                 read_body=name == 'grafana')
            if status != 200:
                return {'ok': False, 'reason': 'http', 'status': status}
            if name == 'grafana' and json.loads(data).get('database') != 'ok':
                return {'ok': False, 'reason': 'content', 'status': status}
        return {'ok': True, 'reason': 'ok', 'status': status}
    except ssl.SSLError:
        reason = 'tls'
    except (TimeoutError, socket.timeout):
        reason = 'timeout'
    except (ValueError, WatchError):
        reason = 'content'
    except (OSError, http.client.HTTPException):
        reason = 'transport'
    return {'ok': False, 'reason': reason, 'status': 0}


def check_batch():
    completed = queue.Queue()
    def worker(name):
        try:
            result = bounded_call(lambda: probe(name), 8)
        except TimeoutError:
            result = {'ok': False, 'reason': 'timeout', 'status': 0}
        except Exception:
            result = {'ok': False, 'reason': 'transport', 'status': 0}
        completed.put((name, result))
    for name in TARGETS:
        threading.Thread(target=worker, args=(name,), daemon=True).start()
    results = {}
    deadline = time.monotonic() + 12
    while len(results) != len(TARGETS):
        try:
            name, result = completed.get(timeout=remaining(deadline))
            results[name] = result
        except (queue.Empty, TimeoutError):
            break
    for name in TARGETS:
        results.setdefault(name, {'ok': False, 'reason': 'timeout', 'status': 0})
    return results


def initial_state(now, boot_id):
    return {'version': 1, 'boot_id': boot_id, 'grace_until': now + GRACE,
            'checks': {}, 'incident': None, 'delivered_incident': False,
            'last_notice_at': 0, 'notice_retry_at': 0, 'notify_failures': 0,
            'heartbeat_failures': 0, 'last_heartbeat': 0, 'last_loop': 0,
            'warnings': []}


def evaluate(state, results, now, boot_id, uptime):
    """Pure state transition; notification success is recorded separately."""
    if set(results) != set(TARGETS):
        raise WatchError('incomplete-check-batch')
    if state['boot_id'] != boot_id:
        state['boot_id'] = boot_id
        state['grace_until'] = now + max(0, GRACE - uptime)
        state['checks'] = {}
    # Fail-safe clamp after a large backward wall-clock correction.
    state['grace_until'] = min(state['grace_until'], now + GRACE)
    state['notice_retry_at'] = min(state['notice_retry_at'], now + RETRY)
    for name, result in results.items():
        previous = state['checks'].get(name, {}).get('failures', 0)
        state['checks'][name] = {**result, 'checked_at': now,
                                'failures': 0 if result['ok'] else min(previous + 1, 1000000)}
    confirmed = [name for name in TARGETS if state['checks'][name]['failures'] >= FAILURES]
    if 'pve' in confirmed:
        confirmed = ['pve']  # Suppress monitor's dependent failure cascade.
    if state['incident'] is not None and all(result['ok'] for result in results.values()):
        state['incident'] = None
    elif confirmed and now >= state['grace_until']:
        if state['incident'] is None:
            state['incident'] = {'started_at': now, 'affected': confirmed}
        else:
            state['incident']['affected'] = confirmed
    state['last_loop'] = now
    state['warnings'] = ['check-' + name for name in TARGETS if not results[name]['ok']]
    if now < state['grace_until']:
        state['warnings'].append('boot-grace')
    return state


def notification_due(state, now, repeat_reminders=True):
    if now < state['grace_until'] or now < state['notice_retry_at']:
        return None
    if state['incident'] is not None and not state['delivered_incident']:
        return 'incident'
    if state['incident'] is None and state['delivered_incident']:
        return 'recovery'
    if (state['incident'] is not None and repeat_reminders and
            now - state['last_notice_at'] >= REPEAT):
        return 'reminder'
    return None


def message_for(state, kind):
    if kind == 'recovery':
        return 'Homelab recovered', 'Sentinel confirms PVE and all monitor health checks are healthy again.'
    affected = state['incident']['affected']
    if affected == ['pve']:
        detail = 'PVE HTTPS is unhealthy from Sentinel. Dependent monitor failures are grouped into this incident.'
    else:
        detail = 'Sentinel confirms unhealthy monitor checks: ' + ', '.join(affected) + '.'
    title = 'Homelab incident' if kind == 'incident' else 'Homelab still unhealthy'
    return title, detail + ' This is a service/TLS/reachability check, not proof of a power failure.'


def send_notification(config, state, kind):
    title, message = message_for(state, kind)
    payload = {'token': config['pushover_token'], 'user': config['pushover_user'],
               'priority': -1 if config['silent_test'] else 0,
               'title': ('TEST: ' if config['silent_test'] else '') + title,
               'message': message}
    try:
        status, data = external_request('api.pushover.net', '/1/messages.json', payload=payload)
        answer = json.loads(data)
        return status == 200 and isinstance(answer, dict) and answer.get('status') == 1
    except Exception:
        return False


def record_notification(state, kind, succeeded, now):
    state['notice_retry_at'] = now + RETRY
    if succeeded:
        state['delivered_incident'] = kind != 'recovery'
        state['last_notice_at'] = now
    else:
        state['notify_failures'] += 1
        state['warnings'].append('notification-failed')


def send_heartbeat(config):
    try:
        parsed = urlsplit(config['heartbeat_url'])
        status, data = external_request(parsed.hostname, parsed.path)
        # Healthchecks can return HTTP 200 for unknown or rate-limited checks.
        return status == 200 and data.strip() == b'OK'
    except Exception:
        return False


def read_root_file(path, *, secret, limit):
    descriptor = os.open(path, os.O_RDONLY | getattr(os, 'O_NOFOLLOW', 0))
    with os.fdopen(descriptor, 'rb') as source:
        info = os.fstat(source.fileno())
        forbidden = 0o077 if secret else 0o022
        if (not stat.S_ISREG(info.st_mode) or info.st_uid != 0 or
                info.st_mode & forbidden or info.st_size > limit):
            raise WatchError('unsafe-file-permissions-or-size')
        return source.read(limit + 1)


def load_config(path=CONFIG):
    config = json.loads(read_root_file(path, secret=True, limit=16384))
    required = {'pushover_user', 'pushover_token', 'heartbeat_url'}
    allowed = required | {'silent_test', 'repeat_reminders'}
    if not isinstance(config, dict) or not required <= config.keys() or config.keys() - allowed:
        raise WatchError('invalid-config-fields')
    for key in ('pushover_user', 'pushover_token'):
        if not isinstance(config[key], str) or not re.fullmatch(r'[A-Za-z0-9]{30}', config[key]):
            raise WatchError('invalid-notification-key-format')
    parsed = urlsplit(config['heartbeat_url'])
    if (parsed.scheme != 'https' or parsed.hostname != 'hc-ping.com' or
            parsed.port not in (None, 443) or parsed.username or parsed.password or
            parsed.query or parsed.fragment or
            not re.fullmatch(r'/[0-9a-fA-F]{8}(?:-[0-9a-fA-F]{4}){3}-[0-9a-fA-F]{12}', parsed.path)):
        raise WatchError('invalid-heartbeat-url')
    for key, default in (('silent_test', False), ('repeat_reminders', True)):
        config.setdefault(key, default)
        if not isinstance(config[key], bool):
            raise WatchError('invalid-config-boolean')
    return config


def atomic_write(path, data, mode):
    """Use an opened directory descriptor; never follow an output symlink."""
    directory = os.open(path.parent, os.O_RDONLY | os.O_DIRECTORY | os.O_NOFOLLOW)
    temporary = '.sentinel-watch-' + uuid.uuid4().hex
    try:
        try:
            current = os.stat(path.name, dir_fd=directory, follow_symlinks=False)
            if not stat.S_ISREG(current.st_mode):
                raise WatchError('unsafe-output-target')
        except FileNotFoundError:
            pass
        descriptor = os.open(temporary, os.O_WRONLY | os.O_CREAT | os.O_EXCL | os.O_NOFOLLOW,
                             mode, dir_fd=directory)
        with os.fdopen(descriptor, 'wb') as target:
            # The unit's restrictive umask must not make numeric metrics
            # unreadable to the unprivileged Node Exporter.
            os.fchmod(target.fileno(), mode)
            target.write(data)
            target.flush()
            os.fsync(target.fileno())
        os.replace(temporary, path.name, src_dir_fd=directory, dst_dir_fd=directory)
        os.fsync(directory)
    finally:
        try:
            os.unlink(temporary, dir_fd=directory)
        except FileNotFoundError:
            pass
        os.close(directory)


def load_state(now, boot_id):
    path = STATE_DIR / 'state.json'
    if not path.exists() and not path.is_symlink():
        return initial_state(now, boot_id)
    state = json.loads(read_root_file(path, secret=True, limit=65536))
    if not isinstance(state, dict) or state.get('version') != 1:
        raise WatchError('invalid-state')
    for key in ('grace_until', 'last_notice_at', 'notice_retry_at', 'notify_failures',
                'heartbeat_failures', 'last_heartbeat', 'last_loop'):
        if type(state.get(key)) not in (int, float) or not 0 <= state[key] < 1e12:
            raise WatchError('invalid-state-counter')
    if (not isinstance(state.get('boot_id'), str) or
            not isinstance(state.get('checks'), dict) or
            not isinstance(state.get('delivered_incident'), bool)):
        raise WatchError('invalid-state-fields')
    for name, item in state['checks'].items():
        if name not in TARGETS or type(item.get('failures')) is not int or not 0 <= item['failures'] <= 1000000:
            raise WatchError('invalid-state-check')
    incident = state.get('incident')
    if incident is not None and (not isinstance(incident, dict) or
            not isinstance(incident.get('affected'), list) or not incident['affected'] or
            any(name not in TARGETS for name in incident['affected'])):
        raise WatchError('invalid-state-incident')
    return state


def metrics_text(state):
    values = [('sentinel_watch_last_loop_timestamp_seconds', state['last_loop']),
              ('sentinel_watch_last_heartbeat_timestamp_seconds', state['last_heartbeat']),
              ('sentinel_watch_notification_failures_total', state['notify_failures']),
              ('sentinel_watch_heartbeat_failures_total', state['heartbeat_failures']),
              ('sentinel_watch_incident_active', int(state['incident'] is not None)),
              ('sentinel_watch_warning_count', len(state['warnings']))]
    lines = [f'{key} {value}' for key, value in values]
    for name in TARGETS:
        check = state['checks'][name]
        lines.append(f'sentinel_watch_check_success{{check="{name}"}} {int(check["ok"])}')
        lines.append(f'sentinel_watch_check_consecutive_failures{{check="{name}"}} {check["failures"]}')
    return '\n'.join(lines) + '\n'


def persist(state):
    atomic_write(STATE_DIR / 'state.json', json.dumps(state, sort_keys=True, allow_nan=False).encode() + b'\n', 0o600)
    atomic_write(METRICS, metrics_text(state).encode(), 0o644)


def run_cycle(config, state, results, now, boot_id, uptime, *, save=persist,
              notify=send_notification, heartbeat=send_heartbeat):
    evaluate(state, results, now, boot_id, uptime)
    kind = notification_due(state, now, config['repeat_reminders'])
    if kind:
        state['notice_retry_at'] = now + RETRY
    save(state)  # Complete check batch and retry intent must be durable first.
    if kind:
        try:
            notified = notify(config, state, kind)
        except Exception:
            notified = False
        record_notification(state, kind, notified, now)
        save(state)
    # A PVE outage or failed push is not a broken watcher loop. Its dedicated
    # dead-man heartbeat is sent only after the actual batch and persisted state.
    try:
        heartbeat_ok = heartbeat(config)
    except Exception:
        heartbeat_ok = False
    if heartbeat_ok:
        state['last_heartbeat'] = now
    else:
        state['heartbeat_failures'] += 1
        state['warnings'].append('heartbeat-failed')
    save(state)
    return state


def self_test():
    state = initial_state(1000, 'offline-boot')
    state['grace_until'] = 1000
    healthy = {name: {'ok': True, 'reason': 'ok', 'status': 200} for name in TARGETS}
    failed = {name: {'ok': False, 'reason': 'timeout', 'status': 0} for name in TARGETS}
    notices = []
    config = {'repeat_reminders': True}
    for now, results in ((1000, failed), (1060, failed), (1120, failed),
                         (1180, failed), (1240, healthy), (1300, healthy)):
        run_cycle(config, state, results, now, 'offline-boot', 1000,
                  save=lambda item: None,
                  notify=lambda cfg, item, kind: notices.append(kind) or True,
                  heartbeat=lambda cfg: True)
    if notices != ['incident', 'recovery']:
        raise WatchError('offline-self-test-failed')
    print('Offline self-test passed: one grouped incident, deduplication, one recovery; no network or files changed.')


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    modes = parser.add_mutually_exclusive_group()
    modes.add_argument('--dry-run', action='store_true')
    modes.add_argument('--self-test', action='store_true')
    args = parser.parse_args()
    if args.self_test:
        self_test()
        return
    if args.dry_run:
        print(json.dumps(check_batch(), sort_keys=True))
        return
    if os.name != 'posix' or os.geteuid() != 0:
        raise WatchError('normal-mode-requires-linux-root')
    import fcntl
    def deadline_handler(signum, frame):
        raise LoopDeadline()
    signal.signal(signal.SIGALRM, deadline_handler)
    signal.setitimer(signal.ITIMER_REAL, 27)
    read_root_file(Path(__file__), secret=False, limit=262144)
    source_parent = Path(__file__).parent.lstat()
    if (not stat.S_ISDIR(source_parent.st_mode) or source_parent.st_uid != 0 or
            source_parent.st_mode & 0o022):
        raise WatchError('unsafe-source-directory')
    info = STATE_DIR.lstat()
    if not stat.S_ISDIR(info.st_mode) or info.st_uid != 0 or info.st_mode & 0o077:
        raise WatchError('unsafe-state-directory')
    lock = os.open(STATE_DIR / '.lock', os.O_RDWR | os.O_CREAT | os.O_NOFOLLOW, 0o600)
    try:
        try:
            fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
        except BlockingIOError:
            raise WatchError('cycle-already-running') from None
        config = load_config()
        now = time.time()
        boot_id = Path('/proc/sys/kernel/random/boot_id').read_text().strip()
        uptime = float(Path('/proc/uptime').read_text().split()[0])
        state = load_state(now, boot_id)
        results = check_batch()
        run_cycle(config, state, results, time.time(), boot_id, uptime)
        print('Sentinel watcher cycle completed; incident=' + str(int(state['incident'] is not None)) +
              '; warnings=' + str(len(state['warnings'])))
    finally:
        os.close(lock)
        signal.setitimer(signal.ITIMER_REAL, 0)


if __name__ == '__main__':
    try:
        main()
    except (Exception, LoopDeadline) as error:
        # Never print exception messages: third-party errors can include URLs,
        # response content, credentials, or TLS peer data.
        print('Sentinel watcher failed safely (' + type(error).__name__ + '); no secret details logged.')
        raise SystemExit(1)
