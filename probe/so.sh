# OpenCode 1 with no provider signed in, six times with fresh folders; its log shows what it waited for
export PYTHONIOENCODING=utf8; R=$(cygpath -m "$RUNNER_TEMP")/so; D=$(cygpath -m "$PWD")/probe; mkdir -p $R
B=$(cygpath -m "$PWD")/target/debug/examples/probe.exe
export PROBE_STUB=$D/stub.mjs PROBE_MCPLOG=$R/mcp.log PROBE_NODE="C:/Program Files/nodejs/node.exe" "PROBE_TEXT=Say hi"
[ -f "$PROBE_NODE" ] || PROBE_NODE="$(cygpath -m "$(which node)").exe"
for i in 1 2 3 4 5 6; do echo "##### $i"; XDG_DATA_HOME=$R/$i/data XDG_STATE_HOME=$R/$i/state XDG_CACHE_HOME=$R/$i/cache timeout 60 "$B" 2>&1 | cut -c1-300
echo "-- log"; cat $R/$i/data/opencode/log/*.log | cut -c1-420 | tail -12; done
