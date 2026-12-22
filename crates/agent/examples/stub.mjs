import { createInterface } from "node:readline";
for await (const line of createInterface({ input: process.stdin })) {
  let m; try { m = JSON.parse(line) } catch { continue }
  const r = (result) => process.stdout.write(JSON.stringify({ jsonrpc: "2.0", id: m.id, result }) + "\n");
  if (m.method === "initialize") r({ protocolVersion: m.params.protocolVersion, capabilities: { tools: {} }, serverInfo: { name: "nuzky", version: "1" } });
  else if (m.method === "tools/list") r({ tools: [{ name: "get_state", description: "state", inputSchema: { type: "object", properties: {} } }] });
  else if (m.method === "tools/call") r({ content: [{ type: "text", text: "{\"tracks\":1}" }] });
  else if (m.id !== undefined) r({});
}
