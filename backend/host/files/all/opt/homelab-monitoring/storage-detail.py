#!/usr/bin/env python3
"""Bounded, read-only self-test, ZFS and kernel storage-error collection.

The official smartctl exporter owns normal SMART metrics. This supplements only
missing test freshness and ZFS scan/error details. No repair or test is started.
"""
import argparse
import json
import math
import os
from pathlib import Path
import re
import socket
import subprocess
import tempfile
import time

ERROR = re.compile(r'(?:I/O error|Buffer I/O|blk_update_request.*error|critical medium error|EXT4-fs (?:error|warning)|XFS.*(?:Corruption|corruption|metadata I/O error)|mmc[0-9].*(?:timeout|timed out|error)|nvme.*(?:I/O.*timeout|reset controller|Device not ready))', re.I)

def number(value):
    value = float(value)
    if not math.isfinite(value) or value < 0:
        raise ValueError('Invalid native numeric data')
    return value

def run(args, smart=False):
    p = subprocess.run(args, capture_output=True, text=True, timeout=8,
                       env={'PATH':'/usr/sbin:/usr/bin:/sbin:/bin','LC_ALL':'C'})
    if (p.returncode & 7 if smart else p.returncode) or len(p.stdout) > 2_000_000:
        raise ValueError('Native read failed')
    return p.stdout

def test_metrics(data):
    hours = number(data['power_on_time']['hours'])
    protocol = data['device']['protocol']
    if protocol == 'ATA':
        rows = data['ata_smart_self_test_log']['standard'].get('table', [])
        tests = [(r['type']['value'], r['status']['value'] >> 4, r['lifetime_hours']) for r in rows]
    elif protocol == 'NVMe':
        rows = data['nvme_self_test_log'].get('table', [])
        tests = [(r['self_test_code']['value'], r['self_test_result']['value'], r['power_on_hours']) for r in rows]
    else:
        raise ValueError('Unsupported test-log protocol')
    result = {}
    for code, name in [(1,'short'), (2,'long')]:
        relevant = [r for r in tests if r[0] == code]
        successful = [number(r[2]) for r in relevant if r[1] == 0]
        # Native self-test tables are newest first. ATA log hours are 16-bit;
        # NVMe hours must not wrap at this ATA-specific boundary.
        age = hours-successful[0] if successful else None
        if age is not None:
            age = age % 65536 if protocol == 'ATA' else number(age)
        result[name] = {'seen': int(bool(successful)), 'age': age,
                        'latest_result': relevant[0][1] if relevant else -1}
    return result

def collect(config):
    lines = []
    def metric(name, value, **labels):
        label = ','.join(k+'='+json.dumps(str(v)) for k,v in labels.items())
        lines.append(f'{name}{{{label}}} {value}' if label else f'{name} {value}')
    for device in config.get('devices', []):
        label = device['label']
        try:
            d = json.loads(run(['smartctl','-a','-j',device['path']], smart=True))
            tests = test_metrics(d)
            deadline = number(device['initial_long_deadline'])
            metric('homelab_disk_native_read_success',1,device=label)
            metric('homelab_disk_native_read_timestamp_seconds',int(time.time()),device=label)
            for kind, v in tests.items():
                metric('homelab_disk_test_success_seen',v['seen'],device=label,test_type=kind)
                if v['age'] is not None:
                    metric('homelab_disk_test_success_age_hours',v['age'],device=label,test_type=kind)
                metric('homelab_disk_test_latest_result',v['latest_result'],device=label,test_type=kind)
            metric('homelab_disk_initial_long_test_deadline_seconds',deadline,device=label)
        except Exception:
            metric('homelab_disk_native_read_success',0,device=label)
    if config.get('zfs'):
        try:
            pools = json.loads(run(['zpool','status','-j','--json-int']))['pools']
            if set(pools) != set(config['zfs']):
                raise ValueError('Unexpected pool inventory')
            for name, pool in pools.items():
                scan = pool.get('scan_stats',{})
                finished = scan.get('function') == 'SCRUB' and scan.get('state') == 'FINISHED'
                metric('homelab_zfs_scrub_completed',int(finished),pool=name)
                metric('homelab_zfs_scan_running',int(scan.get('state') == 'SCANNING'),pool=name)
                metric('homelab_zfs_scrub_end_timestamp_seconds',number(scan.get('end_time',0)) if finished else 0,pool=name)
                metric('homelab_zfs_scan_errors',number(scan.get('errors',0)),pool=name)
                metric('homelab_zfs_data_errors',number(pool['error_count']),pool=name)
                def visit(vdevs):
                    for v in vdevs.values():
                        if v.get('vdev_type') == 'disk':
                            for kind in ['read','write','checksum']:
                                metric('homelab_zfs_device_errors',number(v[kind+'_errors']),pool=name,device=Path(v['path']).name,error_type=kind)
                        visit(v.get('vdevs',{}))
                visit(pool['vdevs'])
            metric('homelab_storage_detail_read_success',1,collector='zfs')
        except Exception:
            metric('homelab_storage_detail_read_success',0,collector='zfs')
    try:
        raw = run(['journalctl','-k','--since','-30 minutes','-n','2001','-o','json','--no-pager','--output-fields=MESSAGE'])
        rows = [json.loads(s) for s in raw.splitlines()]
        metric('homelab_storage_kernel_errors_recent',sum(bool(ERROR.search(str(r.get('MESSAGE','')))) for r in rows))
        metric('homelab_storage_detail_read_success',int(len(rows)<2001),collector='kernel')
    except Exception:
        metric('homelab_storage_detail_read_success',0,collector='kernel')
    metric('homelab_storage_detail_last_run_timestamp_seconds',int(time.time()))
    return '\n'.join(lines)+'\n'

if __name__ == '__main__':
    parser = argparse.ArgumentParser()
    parser.add_argument('--stdout',action='store_true')
    args = parser.parse_args()
    config = json.loads(Path('/etc/homelab-monitoring/disk-health.json').read_text())
    assert config['host'] == socket.gethostname().split('.')[0]
    output = collect(config)
    if args.stdout:
        print(output,end='')
    else:
        target = Path('/var/lib/node_exporter/textfile_collector/storage-detail.prom')
        fd, temporary = tempfile.mkstemp(prefix='.storage-detail-',dir=target.parent)
        try:
            with os.fdopen(fd,'w') as f:
                f.write(output)
                f.flush()
                os.fchmod(f.fileno(),0o644)
            os.replace(temporary,target)
        finally:
            if os.path.exists(temporary):
                os.unlink(temporary)
