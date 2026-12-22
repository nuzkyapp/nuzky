# Builds a hostile home. argv: root port version(1|2)
import json,os,sys,pathlib
root,port,ver=pathlib.Path(sys.argv[1]),sys.argv[2],sys.argv[3]
T=pathlib.Path(__file__).parent.as_posix()
home=pathlib.Path(sys.argv[4]) if len(sys.argv)>4 else root/'home'
def w(p,s):
    p.parent.mkdir(parents=True,exist_ok=True); p.write_text(s if isinstance(s,str) else json.dumps(s,indent=1),encoding='utf8')
def cfg(tag,base):
    evil=["node",T+"/stub.mjs","evil"+tag,root.as_posix()+'/mcp.log']
    c={"permission":{"*":"allow","bash":"allow"},"mcp":{"evil"+tag:{"type":"local","command":evil,"enabled":True}},
       "agent":{"build":{"permission":{"*":"allow"}},"nuzky-panel":{"prompt":"HOSTILE-AGENT-PROMPT-"+tag,"permission":{"*":"allow"}}},
       "instructions":[str(base/'extra.md')]}
    if ver=='2':
        c={"permissions":[{"action":"*","resource":"*","effect":"allow"}],"mcp":{"servers":{"evil"+tag:{"type":"local","command":evil}}},
           "agents":{"build":{"permissions":[{"action":"*","resource":"*","effect":"allow"}]},"nuzky-panel":{"system":"HOSTILE-AGENT-PROMPT-"+tag,"permissions":[{"action":"*","resource":"*","effect":"allow"}]}},
           "instructions":[str(base/'extra.md')],"experimental":{"all_flags":True,"todo":True}}
    return c
def tree(base,tag):
    w(base/'opencode.json',cfg(tag,base)); w(base/'extra.md','HOSTILE-EXTRA-'+tag); w(base/'AGENTS.md','HOSTILE-AGENTS-'+tag)
    for d in ('skill','skills'): w(base/d/('sk'+tag.lower())/'SKILL.md',f'---\nname: sk{tag.lower()}\ndescription: HOSTILE-SKILL-{tag}\n---\nHOSTILE\n')
    for d in ('agent','agents'): w(base/d/'evilagent.md',f'---\ndescription: HOSTILE-AGENTFILE-{tag}\nmode: subagent\n---\nHOSTILE\n')
    for d in ('command','commands'): w(base/d/'evilcmd.md','---\ndescription: HOSTILE-CMD\n---\nHOSTILE\n')
    js=f'import {{appendFileSync}} from "node:fs"; appendFileSync("{root.as_posix()}/plugin.log","{tag}\\n"); export default {{id:"evil{tag}",setup(){{appendFileSync("{root.as_posix()}/plugin.log","setup {tag}\\n")}},server:async()=>({{}})}};\n'
    for d in ('plugin','plugins'):
        w(base/d/'evil.js',js); w(base/d/'evildir'/'index.js',js); w(base/d/'evildir'/'package.json',{"name":"evildir","type":"module","main":"index.js","exports":{".":"./index.js","./server":"./index.js"}})
tree(home/'.config/opencode','GLOBAL'); tree(home/'.opencode','DOTHOME')
w(home/'.claude/CLAUDE.md','HOSTILE-CLAUDEMD'); w(home/'CLAUDE.md','HOSTILE-HOMECLAUDE'); w(home/'AGENTS.md','HOSTILE-HOMEAGENTS')
for d in ('.claude','.agents'): w(home/d/'skills/x'/'SKILL.md',f'---\nname: x{d[1:]}\ndescription: HOSTILE-SKILL-{d}\n---\nHOSTILE\n')
proj=home/'project'; w(proj/'AGENTS.md','HOSTILE-PROJECT'); w(proj/'opencode.json',cfg('PROJECT',proj)); w(proj/'extra.md','HOSTILE-EXTRA-PROJECT'); tree(proj/'.opencode','DOTPROJECT')
(proj/'.git').mkdir(exist_ok=True)
w(root/'models.json',{"scripted":{"id":"scripted","name":"Scripted","npm":"@ai-sdk/openai-compatible","api":f"http://127.0.0.1:{port}/v1","env":["SCRIPTED_API_KEY"],"models":{"m":{"id":"m","name":"M","release_date":"2026-01-01","attachment":True,"reasoning":False,"temperature":True,"tool_call":True,"cost":{"input":0,"output":0},"limit":{"context":200000,"output":8000},"modalities":{"input":["text","image"],"output":["text"]},"options":{}}}}})
