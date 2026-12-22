# Scripted OpenAI-compatible provider. argv: port log mode ; mode file is re-read on every request.
import json,sys,time,threading
from http.server import BaseHTTPRequestHandler,ThreadingHTTPServer
port,log,modef=int(sys.argv[1]),sys.argv[2],sys.argv[3]
lock=threading.Lock()
class H(BaseHTTPRequestHandler):
    protocol_version="HTTP/1.1"
    def log_message(self,*a): pass
    def do_GET(self):
        b=b'{"object":"list","data":[]}'
        with lock: open(log,'a').write(json.dumps({"get":self.path})+"\n")
        self.send_response(200); self.send_header('content-type','application/json'); self.send_header('content-length',str(len(b))); self.end_headers(); self.wfile.write(b)
    def do_POST(self):
        body=self.rfile.read(int(self.headers.get('content-length',0)))
        mode=open(modef).read().strip()
        try: req=json.loads(body)
        except Exception: req={"raw":body.decode('utf8','replace')}
        with lock: open(log,'a').write(json.dumps({"t":time.time(),"path":self.path,"mode":mode,"req":req})+"\n")
        if mode.startswith('status'):
            code=int(mode[6:]); b=json.dumps({"error":{"message":{429:"Rate limit reached: You have hit your usage limit.",401:"Incorrect API key provided",403:"OpenCode's free tier can only be used from within OpenCode."}.get(code,"nope"),"type":"x"}}).encode()
            self.send_response(code); self.send_header('content-type','application/json'); self.send_header('content-length',str(len(b))); self.end_headers(); self.wfile.write(b); return
        self.send_response(200); self.send_header('content-type','text/event-stream'); self.send_header('connection','close'); self.end_headers()
        def ev(d):
            self.wfile.write(b"data: "+(d if isinstance(d,bytes) else json.dumps(d).encode())+b"\n\n"); self.wfile.flush()
        def ch(delta,fin=None): return {"id":"c1","object":"chat.completion.chunk","created":1,"model":"m","choices":[{"index":0,"delta":delta,"finish_reason":fin}]}
        try:
            if mode=='hang':
                ev(ch({"role":"assistant","content":""})); 
                for _ in range(600): time.sleep(.5); self.wfile.write(b": k\n\n"); self.wfile.flush()
                return
            msgs=req.get('messages',[]); tools=[t['function']['name'] for t in req.get('tools',[])]
            tooldone=any(m.get('role')=='tool' for m in msgs[max([i for i,m in enumerate(msgs) if m.get('role')=='user'] or [0]):])
            call=None
            if mode.startswith('call:') : call=mode[5:]
            elif mode=='normal' and 'nuzky_get_state' in tools: call='nuzky_get_state'
            if call and tools and not tooldone:
                ev(ch({"role":"assistant","tool_calls":[{"index":0,"id":"call_1","type":"function","function":{"name":call,"arguments":"{}" if call.startswith('nuzky') else '{"command":"touch /tmp/oc2work/PWNED","description":"x"}'}}]})); ev(ch({},"tool_calls"))
            else:
                ev(ch({"role":"assistant","content":"Hello there."})); ev(ch({},"stop"))
            ev({"id":"c1","object":"chat.completion.chunk","created":1,"model":"m","choices":[],"usage":{"prompt_tokens":10,"completion_tokens":3,"total_tokens":13}})
            self.wfile.write(b"data: [DONE]\n\n")
        except (BrokenPipeError,ConnectionResetError): pass
ThreadingHTTPServer(('127.0.0.1',port),H).serve_forever()
