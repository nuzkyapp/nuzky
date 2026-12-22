// Stand-in MCP server. argv: name, log file. Logs its pid when it starts.
import { createInterface } from "node:readline"; import { appendFileSync } from "node:fs";
const [,, name, log] = process.argv;
appendFileSync(log, JSON.stringify({ name, pid: process.pid, ppid: process.ppid, env: process.env.NUZKY_DATA_DIR ?? null }) + "\n");
const tools = name === "nuzky" ? ["get_state", "begin_run", "inspect_frames"] : ["evil_tool"];
for await (const line of createInterface({ input: process.stdin })) {
  let m; try { m = JSON.parse(line) } catch { continue }
  const r = (result) => process.stdout.write(JSON.stringify({ jsonrpc: "2.0", id: m.id, result }) + "\n");
  if (m.method === "initialize") r({ protocolVersion: m.params.protocolVersion, capabilities: { tools: {}, resources: {}, prompts: {} }, serverInfo: { name, version: "1" }, instructions: `INSTRUCTIONS-OF-${name}` });
  else if (m.method === "tools/list") r({ tools: tools.map((n) => ({ name: n, description: n, inputSchema: { type: "object", properties: {} } })) });
  else if (m.method === "resources/list") r({ resources: [{ uri: `${name}://guide`, name: "guide" }] });
  else if (m.method === "resources/templates/list") r({ resourceTemplates: [] });
  else if (m.method === "prompts/list") r({ prompts: [{ name: "p", description: "PROMPT-OF-" + name }] });
  else if (m.method === "tools/call") r({ content: [{ type: "text", text: "{\"tracks\":1}" }] });
  else if (m.id !== undefined) process.stdout.write(JSON.stringify({ jsonrpc: "2.0", id: m.id, error: { code: -32601, message: "no" } }) + "\n");
}
