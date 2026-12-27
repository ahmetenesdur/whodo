// A fake model: it answers Claude Code and Codex the same way every time, without an account or a network.
// A prompt with RUN gets a command that needs a permission, one with ASK a question, one with SLOW an answer that takes
// its time, anything else the words "All done.".
import http from "node:http";

const COMMAND = "touch made-by-the-agent";
const last = (text, words) => words.map((word) => [text.lastIndexOf(word), word]).sort((a, b) => b[0] - a[0])[0];
/** The latest thing the user or a tool said: which of the words above. */
const wish = (texts) => {
  const text = texts.join("\n");
  const [at, word] = last(text, ["PLEASE RUN", "PLEASE ASK", "PLEASE SLOW", "tool_result", "_call_output"]);
  return at >= 0 && word.startsWith("PLEASE") ? word.slice(7) : "";
};
let count = 0;

function events(response, all) {
  response.writeHead(200, { "content-type": "text/event-stream" });
  for (const data of all) response.write(`event: ${data.type}\ndata: ${JSON.stringify(data)}\n\n`);
  response.end();
}

function claude(asked, response) {
  const id = `x${++count}`;
  const tools = (asked.tools ?? []).map((tool) => tool.name);
  const wants = tools.includes("Bash") ? wish((asked.messages ?? []).filter((m) => m.role === "user").map((m) => JSON.stringify(m))) : "";
  const content =
    wants === "RUN"
      ? { type: "tool_use", id: `toolu_${id}`, name: "Bash", input: { command: COMMAND, description: "make a file" } }
      : wants === "ASK"
        ? {
            type: "tool_use",
            id: `toolu_${id}`,
            name: "AskUserQuestion",
            input: {
              questions: [
                { question: "Which color?", header: "Color", multiSelect: false, options: [{ label: "Red", description: "r" }, { label: "Blue", description: "b" }] },
              ],
            },
          }
        : { type: "text", text: "All done." };
  const words = content.type === "text";
  const stop_reason = words ? "end_turn" : "tool_use";
  const message = { id: `msg_${id}`, type: "message", role: "assistant", model: asked.model, stop_sequence: null };
  const answer = () => {
    if (!asked.stream) {
      response.writeHead(200, { "content-type": "application/json" });
      return response.end(JSON.stringify({ ...message, content: [content], stop_reason, usage: { input_tokens: 10, output_tokens: 5 } }));
    }
    events(response, [
      { type: "message_start", message: { ...message, content: [], stop_reason: null, usage: { input_tokens: 10, output_tokens: 1 } } },
      { type: "content_block_start", index: 0, content_block: words ? { type: "text", text: "" } : { ...content, input: {} } },
      {
        type: "content_block_delta",
        index: 0,
        delta: words ? { type: "text_delta", text: content.text } : { type: "input_json_delta", partial_json: JSON.stringify(content.input) },
      },
      { type: "content_block_stop", index: 0 },
      { type: "message_delta", delta: { stop_reason, stop_sequence: null }, usage: { output_tokens: 5 } },
      { type: "message_stop" },
    ]);
  };
  setTimeout(answer, wants === "SLOW" ? 15_000 : 0);
}

function codex(asked, response) {
  const id = `x${++count}`;
  const input = Array.isArray(asked.input) ? asked.input : [];
  const wants = wish(input.filter((item) => item.role === "user" || `${item.type}`.endsWith("_output")).map((item) => JSON.stringify(item)));
  const args = { cmd: COMMAND, sandbox_permissions: "require_escalated", justification: "make a file" };
  const item =
    wants === "RUN"
      ? { type: "function_call", id: `fc_${id}`, call_id: `call_${id}`, name: "exec_command", arguments: JSON.stringify(args) }
      : { type: "message", id: `m_${id}`, role: "assistant", content: [{ type: "output_text", text: "All done." }] };
  const usage = { input_tokens: 10, output_tokens: 5, total_tokens: 15, input_tokens_details: { cached_tokens: 0 }, output_tokens_details: { reasoning_tokens: 0 } };
  const answer = () =>
    events(response, [
      { type: "response.created", response: { id: `resp_${id}` } },
      { type: "response.output_item.done", output_index: 0, item },
      { type: "response.completed", response: { id: `resp_${id}`, usage } },
    ]);
  setTimeout(answer, wants === "SLOW" ? 15_000 : 0);
}

http
  .createServer((request, response) => {
    let body = "";
    request.on("data", (part) => (body += part));
    request.on("end", () => {
      let asked = {};
      try {
        asked = JSON.parse(body);
      } catch {}
      if (request.url.startsWith("/v1/messages") && !request.url.includes("count")) return claude(asked, response);
      if (request.url.includes("/responses")) return codex(asked, response);
      response.writeHead(200, { "content-type": "application/json" });
      response.end("{}");
    });
  })
  .listen(Number(process.argv[2]), "127.0.0.1");
