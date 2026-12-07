#!/usr/bin/env python3
"""Doppler -> protected tmpfs files, with the official encrypted offline cache.

No secret values, command error details, or environment contents are logged.
Each host token can read only the keys explicitly referenced by its host config.
"""
import fcntl
import grp
import json
import os
from pathlib import Path
import re
import socket
import stat
import subprocess
import sys
import tempfile

CONFIG=Path('/etc/homelab-secrets')
RUN=Path('/run/homelab-secrets')
STATE=Path('/var/lib/homelab-secrets')

def owned_file(path, private=False):
    info=path.lstat()
    if (not stat.S_ISREG(info.st_mode) or info.st_uid!=0 or
            info.st_mode & (0o077 if private else 0o022) or info.st_size>524288):
        raise RuntimeError('Unsafe source metadata')
    return path.read_text()

def directory(path, mode):
    path.mkdir(mode=mode, parents=False, exist_ok=True)
    info=path.lstat()
    if not stat.S_ISDIR(info.st_mode) or info.st_uid!=0 or stat.S_IMODE(info.st_mode)!=mode:
        raise RuntimeError('Unsafe directory metadata')

def manifest(profile=None):
    if profile not in (None,'auth'):raise RuntimeError('Unknown runtime profile')
    value=json.loads(owned_file(CONFIG/('auth-manifest.json' if profile else 'manifest.json')))
    host=socket.gethostname().split('.')[0]
    allowed={'hosts_'+host}
    if host in ('main','pbs','adguard','mesh','nas'):allowed.add('hosts_logging')
    if profile:
        if host!='edge':raise RuntimeError('Auth profile is only available on Edge')
        allowed={'apps_auth'}
    if value['host']!=host or value['config'] not in allowed:
        raise RuntimeError('Wrong host manifest')
    if not value['keys'] or any(not re.fullmatch('[A-Z][A-Z0-9_]*',k) for k in value['keys']):
        raise RuntimeError('Invalid key names')
    return value

def fetch(offline=False,profile=None):
    """Return selected values in memory; cache encryption is implemented by Doppler."""
    if os.geteuid()!=0:raise RuntimeError('Root required')
    cfg=manifest(profile);directory(RUN,0o755);directory(STATE,0o700)
    prefix='auth-' if profile else ''
    token=owned_file(CONFIG/(prefix+'doppler.token'),True).strip()
    if not re.fullmatch(r'dp\.st\.(?:[a-z0-9_-]+\.)?[A-Za-z0-9]{40,44}',token):
        raise RuntimeError('Invalid reader token')
    keys=cfg['keys']+['DOPPLER_PROJECT','DOPPLER_CONFIG']
    helper='import json,os;print(json.dumps({k:os.environ[k] for k in '+repr(keys)+'}))'
    cache=STATE/(prefix+'doppler.encrypted.json')
    if cache.exists():owned_file(cache,True)
    with tempfile.TemporaryDirectory(prefix='cli-',dir=RUN) as temporary:
        command=['/usr/bin/doppler','run','--project','rajohan','--config',cfg['config'],
            '--only-secrets',','.join(keys),'--fallback',str(cache),'--config-dir',temporary,
            '--no-check-version','--no-liveness-ping','--attempts','1','--timeout','8s',
            '--fallback-only' if offline else '--no-cache',
            '--','/usr/bin/python3','-B','-c',helper]
        child=subprocess.run(command,env={'PATH':'/usr/bin:/bin','HOME':temporary,'DOPPLER_TOKEN':token},
                             capture_output=True,timeout=25,umask=0o077)
    if child.returncode:raise RuntimeError('Doppler retrieval failed; details withheld')
    values=json.loads(child.stdout)
    if values.get('DOPPLER_PROJECT')!='rajohan' or values.get('DOPPLER_CONFIG')!=cfg['config']:
        raise RuntimeError('Wrong Doppler source')
    if any(not isinstance(values.get(k),str) or not values[k] or '\x00' in values[k] for k in cfg['keys']):
        raise RuntimeError('Required secret missing or invalid')
    owned_file(cache,True)
    return values

def resolve(value, values):
    if isinstance(value,dict):
        if set(value)=={'$secret'}:return values[value['$secret']]
        return {k:resolve(v,values) for k,v in value.items()}
    if isinstance(value,list):return [resolve(x,values) for x in value]
    return value

def render(cfg,values):
    result={}
    for name,item in cfg['files'].items():
        if not re.fullmatch('[a-zA-Z0-9_.-]+',name) or name.startswith('.'):
            raise RuntimeError('Unsafe runtime filename')
        if set(item)-{'secret','object','group','mode','newline'} or ('secret' in item)==('object' in item):
            raise RuntimeError('Invalid output specification')
        if item['mode'] not in ('0600','0640'):raise RuntimeError('Unsafe output mode')
        if type(item.get('newline',True)) is not bool or ('newline' in item and 'secret' not in item):
            raise RuntimeError('Invalid newline specification')
        content=values[item['secret']]+('\n' if item.get('newline',True) else '') if 'secret' in item else json.dumps(resolve(item['object'],values),indent=2)+'\n'
        result[name]=(content.encode(),int(item['mode'],8),grp.getgrnam(item['group']).gr_gid)
    return result

def prepare(offline=False):
    directory(RUN,0o755)
    lock=os.open(RUN/'.lock',os.O_RDWR|os.O_CREAT|os.O_NOFOLLOW,0o600)
    try:
        fcntl.flock(lock,fcntl.LOCK_EX)
        cfg=manifest();values=fetch(offline);outputs=render(cfg,values)
        for name,(content,mode,gid) in outputs.items():
            target=RUN/name
            if target.exists() or target.is_symlink():
                owned_file(target)
                if target.read_bytes()==content and stat.S_IMODE(target.stat().st_mode)==mode and target.stat().st_gid==gid:continue
            descriptor,temporary=tempfile.mkstemp(prefix='.new-',dir=RUN)
            try:
                with os.fdopen(descriptor,'wb') as stream:
                    os.fchmod(stream.fileno(),mode);os.fchown(stream.fileno(),0,gid)
                    stream.write(content);stream.flush();os.fsync(stream.fileno())
                os.replace(temporary,target)
            finally:
                if os.path.exists(temporary):os.unlink(temporary)
        # A file dropped from the manifest would otherwise stay readable until the next reboot.
        # Dot files and directories belong to this runtime itself (lock, Doppler's working directory).
        removed=0
        for entry in os.scandir(RUN):
            if entry.name.startswith('.') or entry.name in outputs or entry.is_dir(follow_symlinks=False):continue
            os.unlink(entry.path);removed+=1
        print(json.dumps({'host':cfg['host'],'prepared_files':len(outputs),'removed_files':removed,'offline':offline,'values_disclosed':False}))
    finally:os.close(lock)

if __name__=='__main__':
    try:
        if sys.argv[1:]==['prepare']:prepare()
        elif sys.argv[1:]==['offline-check']:
            cfg=manifest();values=fetch(True);expected=render(cfg,values)
            if any((RUN/n).read_bytes()!=v[0] for n,v in expected.items()):raise RuntimeError('Offline content differs')
            print('Offline cache matches every active runtime file; no network request sent.')
        else:raise RuntimeError('Use prepare or offline-check')
    except Exception as exc:
        raise SystemExit('Secret preparation failed: '+(str(exc) if isinstance(exc,RuntimeError) else type(exc).__name__)) from None
