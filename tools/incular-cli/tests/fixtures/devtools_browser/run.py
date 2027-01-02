import argparse, contextlib, json, os, pathlib, subprocess, tempfile, time, urllib.request, urllib.error
from websockets.sync.client import connect
parser=argparse.ArgumentParser(description='Run a real Chromium relay regression (requires Python websockets)')
parser.add_argument('server',type=pathlib.Path)
parser.add_argument('site',type=pathlib.Path)
parser.add_argument('--chrome',default='chromium')
args=parser.parse_args()
work=tempfile.TemporaryDirectory(prefix='incular-relay-browser-')
d=pathlib.Path(work.name)
xdg=d/'xdg-browser'; xdg.mkdir()
profile=d/'profile'; profile.mkdir()
with open(d/'chrome.log','w') as log:
    server=subprocess.Popen([args.server.resolve(),args.site.resolve()],stdin=subprocess.PIPE,stdout=subprocess.PIPE,env=dict(os.environ,XDG_DATA_HOME=str(xdg)),text=True)
    try:
        url=server.stdout.readline().strip()
        assert url.startswith('http://localhost:'),url
        # The page never contains bootstrap credentials and cannot be framed.
        with urllib.request.urlopen(url,timeout=4) as reply:
            assert reply.headers['X-Frame-Options']=='DENY'
            html=reply.read().decode(); assert 'incular-devtools' in html and 'auth_token' not in html
        origin=url.rstrip('/')
        def request(method, origin_value=None):
            req=urllib.request.Request(origin+'/.incular/devtools',method=method,headers={'Origin':origin_value} if origin_value else {})
            try:
                with urllib.request.urlopen(req,timeout=4) as reply:
                    return reply.status,reply.read()
            except urllib.error.HTTPError as e: return e.code,e.read()
        assert request('GET',origin)[0]==403
        assert request('POST','http://evil.invalid')[0]==403
        assert request('POST')[0]==403
        code,body=request('POST',origin); assert code==200
        bootstrap=json.loads(body)
        relay=f"ws://127.0.0.1:{bootstrap['port']}"
        try:
            with connect(relay+'/.incular/devtools/page',origin='http://wrong.invalid',subprotocols=['incular-devtools-relay-v1',bootstrap['relay_token']],open_timeout=3): pass
            raise AssertionError('wrong origin allowed')
        except Exception as e:
            assert type(e).__name__!='AssertionError'
        chrome=subprocess.Popen([args.chrome,'--headless','--no-sandbox','--disable-dev-shm-usage','--remote-debugging-port=0','--user-data-dir='+str(profile),url],stdout=log,stderr=log)
        try:
            deadline=time.monotonic()+40
            while not (profile/'DevToolsActivePort').exists() and time.monotonic()<deadline: time.sleep(.1)
            port=int((profile/'DevToolsActivePort').read_text().splitlines()[0])
            def findpage():
                while time.monotonic()<deadline:
                    pages=json.load(urllib.request.urlopen(f'http://127.0.0.1:{port}/json/list',timeout=2))
                    ws=next((p['webSocketDebuggerUrl'] for p in pages if p['type']=='page' and p['url']==url),None)
                    if ws: return ws
                    time.sleep(.1)
                raise RuntimeError('page missing')
            cdp=connect(findpage(),open_timeout=5)
            seq=0
            def eval_js(expression):
                global seq
                seq+=1; cdp.send(json.dumps({'id':seq,'method':'Runtime.evaluate','params':{'expression':expression,'returnByValue':True}}))
                while True:
                    msg=json.loads(cdp.recv(timeout=5))
                    if msg.get('id')==seq:
                        if 'exceptionDetails' in msg.get('result',{}): raise RuntimeError(str(msg['result']['exceptionDetails']))
                        return msg.get('result',{}).get('result',{}).get('value')
            def record():
                end=time.monotonic()+20
                while time.monotonic()<end:
                    files=list(xdg.rglob('session-*.json'))
                    if len(files)==1: return files[0],json.loads(files[0].read_text())
                    time.sleep(.1)
                raise RuntimeError('no browser discovery record; ready='+str(eval_js('document.body.dataset.ready')))
            path,info=record()
            assert info['pid']==server.pid and info['port']==bootstrap['port']
            def hello(token,takeover=False):
                c=connect(relay,open_timeout=3)
                c.send(json.dumps(dict(protocol_version=6,devtools_version='fixture',kind='devtools',auth_token=token,take_over=takeover)))
                return c
            def msg(c):return json.loads(c.recv(timeout=8))
            def ack(c):
                m=msg(c); assert m['request_id']==0 and m['payload']['Ok']['result']=='target_info',m
                assert m['payload']['Ok']['pid']==server.pid and m['payload']['Ok']['platform']=='web wasm32',m
            def exercise(c,n,local):
                c.send(json.dumps({'type':'request','request_id':n,'body':{'method':'get_target_info'}}))
                seen=[]
                for _ in range(5):
                    m=msg(c); seen.append(m)
                    if any(x.get('request_id')==n for x in seen) and any(x.get('message')=='safe sentinel' for x in seen) and (not local or 'SYNTHETIC_LOCAL_ONLY' in str(seen)): break
                assert any(x.get('request_id')==n for x in seen),seen
                assert ('SYNTHETIC_LOCAL_ONLY' in str(seen))==local,seen
            with hello('incorrect') as bad:
                assert msg(bad)['code']=='unauthorized'
            first=hello(info['auth_token']); ack(first)
            second=hello(info['auth_token'])
            assert msg(second)['code']=='session_busy'; second.close()
            exercise(first,1,False)
            first.send(json.dumps({'type':'request','request_id':2,'body':{'method':'call_service_extension','name':'incular.appDiagnostics.local','parameters':{}}}))
            m=msg(first); assert m['request_id']==2 and 'local' in str(m),m
            exercise(first,3,True)
            third=hello(info['auth_token'],True); ack(third)
            assert msg(first)['code']=='session_busy'; first.close()
            exercise(third,4,False)
            third.send('x'*(65536+1))
            try: third.recv(timeout=3); raise AssertionError('oversized accepted')
            except Exception as e: assert type(e).__name__!='AssertionError'
            third.close()
            fourth=hello(info['auth_token']); ack(fourth); fourth.close()
            eval_js("location.reload(); true")
            time.sleep(2)
            _,new=record()
            with hello(new['auth_token']) as reloaded: ack(reloaded)
            eval_js('window.stopAgent(); true')
            for _ in range(100):
                if not path.exists(): break
                time.sleep(.05)
            assert not path.exists()
            print('PASS actual Chromium WASM agent + CLI relay: bootstrap/origin, discovery PID, unauthorized,busy,strict/local, takeover reset, oversize cleanup, reload, stop',flush=True)
            cdp.close()
        finally:
            chrome.terminate()
            with contextlib.suppress(subprocess.TimeoutExpired): chrome.wait(timeout=5)
            if chrome.poll() is None: chrome.kill()
    finally:
        server.stdin.write('\n'); server.stdin.flush()
        server.wait(timeout=5)
