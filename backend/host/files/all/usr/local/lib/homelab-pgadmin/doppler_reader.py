"""Read only the approved Doppler config; never logs token/response values."""
import json,os,stat,urllib.request,urllib.error
from pathlib import Path
KEYS=('HOMELAB_PGADMIN_CONFIG_DB_PASSWORD','HOMELAB_PGADMIN_MAINT_DB_PASSWORD')
class NoRedirect(urllib.request.HTTPRedirectHandler):
    def redirect_request(self,*args,**kwargs):raise RuntimeError('Doppler redirect refused')
def fetch():
    import subprocess
    # The host tool validates the manifest and token and asks Doppler; only these keys come back.
    child = subprocess.run(['/usr/local/libexec/homelab-host', 'secrets', 'values', *KEYS],
                           stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, timeout=40)
    if child.returncode:raise RuntimeError('Secret retrieval failed; details withheld')
    values = json.loads(child.stdout)
    out={key:values[key] for key in KEYS}
    for value in out.values():
        if not isinstance(value,str) or len(value)<32 or any(c in value for c in '\r\n\x00'):
            raise ValueError('Invalid database credential')
    return out


def uri(password=None,driver='postgresql+psycopg'):
    from urllib.parse import quote
    user='pgadmin_config_app'+(':'+quote(password,safe='') if password is not None else '')
    return driver+'://'+user+'@db.home.rajohan.no:6432/pgadmin_config?sslmode=verify-full&sslrootcert=/etc/ssl/certs/ca-certificates.crt'+('' if password else '&passfile=/run/homelab-pgadmin/pgpass')

def prepare():
    import pwd,socket
    assert os.geteuid()==0 and socket.gethostname().split('.')[0]=='db'
    account=pwd.getpwnam('pgadmin');runtime=Path('/run/homelab-pgadmin')
    s=runtime.lstat();assert runtime.resolve()==runtime and stat.S_ISDIR(s.st_mode) and s.st_uid==account.pw_uid
    values=fetch()
    def escape(value):return value.replace('\\','\\\\').replace(':','\\:')
    content='db.home.rajohan.no:6432:pgadmin_config:pgadmin_config_app:'+escape(values[KEYS[0]])+'\n'
    content+='db.home.rajohan.no:6432:*:pgadmin_maint:'+escape(values[KEYS[1]])+'\n'
    target=runtime/'pgpass';temp=runtime/'.pgpass.new'
    if target.exists():
        s=target.lstat();assert target.resolve()==target and stat.S_ISREG(s.st_mode) and s.st_uid==account.pw_uid and stat.S_IMODE(s.st_mode)==0o600
    fd=os.open(temp,os.O_WRONLY|os.O_CREAT|os.O_EXCL|os.O_NOFOLLOW,0o600)
    os.fchown(fd,account.pw_uid,account.pw_gid);os.fchmod(fd,0o600)
    with os.fdopen(fd,'w') as f:f.write(content);f.flush();os.fsync(f.fileno())
    os.replace(temp,target)
if __name__=='__main__':
    try:prepare()
    except Exception:raise SystemExit('pgAdmin credential preparation failed; private details withheld') from None
