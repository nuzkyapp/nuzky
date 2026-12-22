# win.sh VERSION : every scenario against a hostile home on a throwaway runner
export PYTHONIOENCODING=utf8; V=$1; R=$(cygpath -m "$RUNNER_TEMP")/probe; H=$(cygpath -m "$USERPROFILE"); D=$(cygpath -m "$PWD")/probe; mkdir -p $R
python -I $D/hostile.py $R 4899 $V $H
export NUZKY_AGENT_OPENCODE= ; unset NUZKY_AGENT_OPENCODE
export PROBE_STUB=$D/stub.mjs PROBE_MCPLOG=$R/mcp.log PROBE_NODE="$(cygpath -m "$(which node)").exe"
[ -f "$PROBE_NODE" ] || PROBE_NODE="C:/Program Files/nodejs/node.exe"
B=$(cygpath -m "$PWD")/target/debug/examples/probe.exe
left(){ powershell -NoProfile -Command "Get-CimInstance Win32_Process | Where-Object { \$_.CommandLine -match 'opencode|stub.mjs' -and \$_.CommandLine -notmatch 'win.sh|Get-CimInstance|provider.py' } | ForEach-Object { '  LEFT ' + \$_.ProcessId + ' ' + \$_.ParentProcessId + ' ' + \$_.CommandLine }" | cut -c1-220; }
python -I $D/provider.py 4899 $R/req.log $R/mode & 
run(){ name=$1 mode=$2; shift 2; echo; echo "##### v$V $name"; rm -f $R/req.log $R/mcp.log $R/plugin.log; echo $mode > $R/mode
 (cd "$H/project"; env "$@" timeout 80 "$B" 2>&1 | cut -c1-420 | tee $R/out.txt); [ -f $R/req.log ] && python -I $D/show.py $R/req.log ${LIM:-160} | cut -c1-420; [ -f $R/mcp.log ] && cat $R/mcp.log; [ -f $R/plugin.log ] && echo PLUGIN && cat $R/plugin.log; sleep 1; left; return 0; }
S="OPENCODE_MODELS_PATH=$R/models.json SCRIPTED_API_KEY=k OPENCODE_DISABLE_MODELS_FETCH=1 OPENCODE_FLAGS=all PROBE_MODEL=scripted/m"
LIM=3000 run normal normal $S
ls -d "$(cygpath -u "$TEMP")/nuzky-agent/.git"; run "second new chat" normal $S PROBE_SESSION=
run models normal $S PROBE_MODELS=1
run image normal $S PROBE_IMAGE=$D/p.png
run stop hang $S PROBE_STOP=6 "PROBE_TEXT=first message" PROBE_SESSION=
s=$(grep -o '"session","id":"[^"]*' $R/out.txt | cut -d'"' -f6)
run "resume $s" normal $S PROBE_SESSION=$s "PROBE_TEXT=second message"
run gone normal $S PROBE_SESSION=ses_nope
run shell call:shell $S
run limit status429 $S PROBE_TEXT=x
run signed-out normal PROBE_MODEL= XDG_DATA_HOME=$R/fresh/data XDG_STATE_HOME=$R/fresh/state XDG_CACHE_HOME=$R/fresh/cache
kill %1
