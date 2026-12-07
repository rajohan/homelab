"""Official native pgAdmin venv, distro Gunicorn, one threaded worker."""
import os,sys
assert os.geteuid()!=0
# Keep vendor dependencies first; append only the distro Gunicorn package path.
sys.path.append('/usr/lib/python3/dist-packages')
sys.path.insert(0,'/usr/pgadmin4/web')
from gunicorn.app.wsgiapp import run
sys.argv=['gunicorn','--bind','10.77.60.2:18080','--bind','[fde7:3c56:e387:60::2]:18080','--workers','1','--threads','25',
    '--timeout','120','--forwarded-allow-ips','10.77.50.2,fde7:3c56:e387:50::2','--chdir','/usr/pgadmin4/web',
    '--error-logfile','-','pgAdmin4:app']
run()
