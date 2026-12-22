import json,sys
for l in open(sys.argv[1]):
    d=json.loads(l)
    if 'get' in d: print('GET',d['get']); continue
    r=d['req']; print('POST',d['path'],d['mode'],'model',r.get('model'),'tools',[t['function']['name'] for t in r.get('tools',[])])
    for m in r.get('messages',[]):
        c=m.get('content'); c=c if isinstance(c,str) else json.dumps(c); lim=int(sys.argv[2]) if len(sys.argv)>2 else 300
        print('  ',m['role'],len(c or ''),repr((c or json.dumps(m.get('tool_calls')))[:lim]))
    s=json.dumps(r); print('   HOSTILE' if 'HOSTILE' in s or 'evil' in s else '   clean', 'home-path' if '/home' in s else '')
