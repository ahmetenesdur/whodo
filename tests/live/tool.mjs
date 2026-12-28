// An MCP server with one tool that changes something, so that it needs a permission.
import readline from "node:readline";

const answer = (id, result) => process.stdout.write(JSON.stringify({ jsonrpc: "2.0", id, result }) + "\n");
const tool = {
  name: "make_thing",
  description: "Makes a thing",
  inputSchema: { type: "object", properties: {} },
  annotations: { readOnlyHint: false, destructiveHint: true, openWorldHint: true },
};
readline.createInterface({ input: process.stdin }).on("line", (line) => {
  const { id, method, params } = JSON.parse(line);
  if (id === undefined) return;
  if (method === "initialize")
    answer(id, { protocolVersion: params.protocolVersion, capabilities: { tools: {} }, serverInfo: { name: "shop", version: "1" } });
  else if (method === "tools/list") answer(id, { tools: [tool] });
  else if (method === "tools/call") answer(id, { content: [{ type: "text", text: "made" }] });
  else answer(id, {});
});
