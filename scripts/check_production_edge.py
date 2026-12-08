"""Isolated HTTPS proxy integration: real NGINX, fixture backends, no paid APIs."""
import json
import os
from pathlib import Path
import ssl
import subprocess
import tempfile
import time
import urllib.error
import urllib.request
import uuid

ROOT = Path(__file__).resolve().parents[1]

def run(*args):
    return subprocess.check_output(args, text=True, stderr=subprocess.PIPE).strip()

class NoRedirect(urllib.request.HTTPRedirectHandler):
    def redirect_request(self, *args):
        return None

def main():
    tag = 'edge-check-' + uuid.uuid4().hex[:10]
    containers = []
    run('docker', 'network', 'create', tag)
    try:
        with tempfile.TemporaryDirectory(prefix=tag) as directory:
            folder = Path(directory)
            run('openssl', 'req', '-x509', '-newkey', 'rsa:2048', '-nodes', '-days', '1',
                '-subj', '/CN=localhost', '-addext', 'subjectAltName=DNS:localhost,IP:127.0.0.1',
                '-keyout', str(folder/'localhost.key'), '-out', str(folder/'localhost.crt'))
            (folder/'index.html').write_text('frontend-fixture')
            (folder/'config.json').write_text((ROOT/'config/frontend.production.json').read_text())
            (folder/'backend.py').write_text('''from http.server import BaseHTTPRequestHandler, HTTPServer
import json, os, time
class Handler(BaseHTTPRequestHandler):
 def log_message(self, *args): pass
 def do_GET(self):
  self.send_response(200)
  self.send_header('Content-Type', 'application/json')
  self.end_headers()
  self.wfile.write(json.dumps({'instance':os.environ['INSTANCE_ID'],'path':self.path,'proto':self.headers.get('X-Forwarded-Proto')}).encode())
HTTPServer(('0.0.0.0',8000),Handler).serve_forever()
''')
            def start(name, image, *args):
                containers.append(name)
                return run('docker','run','-d','--name',name,'--network',tag,*args,image)
            for i in range(1,4):
                containers.append(f'{tag}-b{i}')
                run('docker','run','-d','--name',f'{tag}-b{i}','--network',tag,'--network-alias',f'backend-{i}',
                    '-e',f'INSTANCE_ID=backend-{i}','-v',f'{folder}/backend.py:/fixture.py:ro',
                    '--entrypoint','python','weatherapp-python_claude:latest','/fixture.py')
            start(tag+'-front','nginx:1.28-alpine','--network-alias','frontend',
                  '-v',f'{folder}/index.html:/usr/share/nginx/html/index.html:ro',
                  '-v',f'{folder}/config.json:/usr/share/nginx/html/config.json:ro',
                  '-v',f'{ROOT}/frontend/nginx.conf:/etc/nginx/conf.d/default.conf:ro')
            start(tag+'-edge','nginx:1.28-alpine','-p','127.0.0.1::443','-p','127.0.0.1::80',
                  '-v',f'{ROOT}/nginx/production.conf:/etc/nginx/conf.d/default.conf:ro',
                  '-v',f'{folder}:/etc/nginx/tls:ro')
            bindings=json.loads(run('docker','inspect',tag+'-edge','--format','{{json .NetworkSettings.Ports}}'))
            if not bindings.get('443/tcp'):
                raise RuntimeError(run('docker','logs',tag+'-edge'))
            https='https://localhost:'+bindings['443/tcp'][0]['HostPort']
            http='http://localhost:'+bindings['80/tcp'][0]['HostPort']
            opener=urllib.request.build_opener(urllib.request.ProxyHandler({}),
                       urllib.request.HTTPSHandler(context=ssl.create_default_context(cafile=str(folder/'localhost.crt'))))
            def get(path):
                with opener.open(https+path,timeout=5) as response:
                    return response.read().decode()
            for attempt in range(30):
                try:
                    assert get('/')=='frontend-fixture'
                    break
                except (OSError, urllib.error.URLError):
                    if attempt==29: raise
                    time.sleep(.2)
            assert json.loads(get('/config.json'))['backend_url']=='/backend'
            seen=[]
            for _ in range(9):
                data=json.loads(get('/backend/probe?q=preserved'))
                assert data['path']=='/backend/probe?q=preserved'
                assert data['proto']=='https'
                seen.append(data['instance'])
            assert all(seen.count(f'backend-{i}')==3 for i in range(1,4)), seen
            assert get('/lab')=='frontend-fixture'
            assert json.loads(get('/api-docs/openapi.json'))['path']=='/api-docs/openapi.json'
            redirect=urllib.request.build_opener(urllib.request.ProxyHandler({}),NoRedirect())
            try:
                redirect.open(http+'/lab?x=1',timeout=5)
                raise AssertionError('HTTP must redirect')
            except urllib.error.HTTPError as error:
                assert error.code==308
                assert error.headers['Location']=='https://localhost/lab?x=1'
            print('PASS: verified TLS certificate, HTTP redirect, SPA, runtime config, preserved API path, HTTPS forwarding and round robin across three backends')
    finally:
        for name in reversed(containers):
            subprocess.run(['docker','rm','-f',name],stdout=subprocess.DEVNULL,stderr=subprocess.DEVNULL)
        run('docker','network','rm',tag)

if __name__=='__main__':
    main()
