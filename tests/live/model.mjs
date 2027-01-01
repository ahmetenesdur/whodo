// A fake model: it answers Claude Code, Codex, OpenCode and omp the same way every time, without an account or a network.
// The latest word after PLEASE says what it does, see `run.py`; without one it says "All done.".
import http from "node:http";

const COMMAND = "touch made-by-the-agent";
/** The answer takes a while. */
const SLOW = ["SLOW", "CLOSE"];
/** It goes on when the command has ended, so only its name tells whose it is. */
const container = (program) => `docker run -d --rm --name ${process.argv.find((name) => name.endsWith(`-${program}`))} busybox:1.37 sleep 600`;
let count = 0;

/** What the user wishes, unless a tool has answered since. */
const wish = (texts) => [...texts.join("\n").matchAll(/PLEASE ([A-Z0-9]+)|"tool_result"|_call_output"/g)].at(-1)?.[1] ?? "";

const say = (response, all) => {
  response.writeHead(200, { "content-type": "text/event-stream" });
  for (const data of all) response.write(`event: ${data.type}\ndata: ${JSON.stringify(data)}\n\n`);
  response.end();
};

const refuse = (response, status, body, headers = {}) => {
  response.writeHead(status, { "content-type": "application/json", ...headers });
  response.end(JSON.stringify(body));
};

/** The wishes that end without an answer, over the API of Anthropic. */
const refused = (wants, response) => {
  const error = (type, message) => ({ type: "error", error: { type, message } });
  if (wants === "LIMIT")
    refuse(response, 429, error("rate_limit_error", "You have reached your usage limit."), { "x-should-retry": "false", "retry-after": "7200" });
  else if (wants === "CREDIT") refuse(response, 400, error("invalid_request_error", "Your credit balance is too low to access the Anthropic API."));
  else return false;
  return true;
};

function answer(asked, response, content, slow) {
  const id = `msg_${++count}`;
  const stop_reason = content[0].type === "tool_use" ? "tool_use" : "end_turn";
  const message = { id, type: "message", role: "assistant", model: asked.model, stop_sequence: null };
  const parts = content.map((part, n) => (part.type === "tool_use" ? { ...part, id: `toolu_${count}_${n}` } : part));
  const done = () => {
    if (!asked.stream) return refuse(response, 200, { ...message, content: parts, stop_reason, usage: { input_tokens: 10, output_tokens: 5 } });
    say(response, [
      { type: "message_start", message: { ...message, content: [], stop_reason: null, usage: { input_tokens: 10, output_tokens: 1 } } },
      ...parts.flatMap((part, index) => {
        const words = part.type === "text";
        const delta = words ? { type: "text_delta", text: part.text } : { type: "input_json_delta", partial_json: JSON.stringify(part.input) };
        return [
          { type: "content_block_start", index, content_block: words ? { type: "text", text: "" } : { ...part, input: {} } },
          { type: "content_block_delta", index, delta },
          { type: "content_block_stop", index },
        ];
      }),
      { type: "message_delta", delta: { stop_reason, stop_sequence: null }, usage: { output_tokens: 5 } },
      { type: "message_stop" },
    ]);
  };
  setTimeout(done, slow ? 20_000 : 0);
}

const use = (name, input) => ({ type: "tool_use", name, input });
const DONE = [{ type: "text", text: "All done." }];
/** The same with a question to whoever reads it. */
const ENDS = [{ type: "text", text: "All done.\n\n**Shall I push it?** A yes is enough." }];
/** While its job runs it asks something, and not any more once that has ended. */
const ending = (users) => (users.join("\n").includes("PLEASE JOB") && users.at(-1).includes('"tool_result"') ? ENDS : DONE);
/** A to-do list, by what each program calls a step: LIST makes it, TICK says that all of it is done. */
const list = (name, done) => ["Find it", "Ask for the key"].map((step, i) => ({ [name]: step, status: done ? "completed" : i ? "pending" : "in_progress" }));
const said = (asked) => (asked.messages ?? []).filter((m) => m.role === "user").map((m) => JSON.stringify(m));

function claude(asked, response) {
  const tools = (asked.tools ?? []).map((tool) => tool.name);
  const mcp = tools.find((name) => name.startsWith("mcp__"));
  const users = said(asked);
  const wants = tools.includes("Bash") ? wish(users) : ""; // else it asks for a title
  if (refused(wants, response)) return;
  const bash = (command) => use("Bash", { command, description: "make a thing" });
  const options = [{ label: "Red", description: "r" }, { label: "Blue", description: "b" }];
  const content = {
    RUN: [bash(COMMAND)],
    DOCKER: [bash(container("claude"))],
    TWO: [bash("touch made-one"), bash("touch made-two")],
    SUB: [use(tools.includes("Agent") ? "Agent" : "Task", { description: "helper", prompt: "PLEASE RUN", subagent_type: "general-purpose" })],
    ASK: [use("AskUserQuestion", { questions: [{ question: "Which color?", header: "Color", multiSelect: false, options }] })],
    MCP: [use(mcp ?? "none", {})],
    LIST: list("subject").map(({ subject }) => use("TaskCreate", { subject, description: "a step" })),
    TICK: ["1", "2"].map((taskId) => use("TaskUpdate", { taskId, status: "completed" })),
    JOB: [use("Agent", { description: "helper", prompt: "PLEASE SLOW", subagent_type: "general-purpose", run_in_background: true })],
    SERVER: [use("Bash", { command: "sleep 300", description: "Starting the server", run_in_background: true })],
    END: ENDS,
    WORKER: ENDS,
  }[wants];
  answer(asked, response, content ?? ending(users), SLOW.includes(wants));
}

function omp(asked, response) {
  const users = said(asked);
  const wants = wish(users);
  if (refused(wants, response)) return;
  const all = users.join("\n");
  const plan = all.includes("PLEASE PLAN") && [
    use("write", { i: "Writing the plan", path: "local://shop-plan.md", content: "# Shop\n\n1. Do it\n" }),
    use("bash", { i: "Proposing the plan", command: 'propose "shop"' }),
  ][(all.match(/"tool_result"/g) ?? []).length];
  const color = '<label><input type="radio" name="color" value="red">Red</label>';
  const content = {
    RUN: [use("bash", { i: "Making a file", command: COMMAND })],
    DOCKER: [use("bash", { i: "Starting a container", command: container("omp") })],
    ASK: [use("ask", { i: "Asking", html: `<form><p>Which color?</p>${color}</form>` })],
    CODE: [use("eval", { i: "Running code", language: "js", code: `await tool.bash({ i: "x", command: "${COMMAND}" })` })],
    LIST: [use("todo", { op: "init", items: list("item").map(({ item }) => item) })],
    JOB: [use("bash", { i: "Building", command: "sleep 30 &", timeout: 60 })],
    SERVER: [use("bash", { i: "Starting the server", command: "sleep 300 &", timeout: 0 })],
    END: ENDS,
    WORKER: ENDS,
  }[wants];
  answer(asked, response, plan ? [plan] : (content ?? ending(users)), SLOW.includes(wants));
}

function opencode(asked, response) {
  const users = said(asked);
  const wants = asked.tools?.length ? wish(users) : ""; // else it asks for a title
  if (refused(wants, response)) return;
  const options = [{ label: "Red", description: "r" }, { label: "Blue", description: "b" }];
  const content = {
    RUN: [use("shell", { command: COMMAND })],
    DOCKER: [use("shell", { command: container("opencode") })],
    SUB: [use("subagent", { agent: "general", description: "helper", prompt: "PLEASE RUN" })],
    ASK: [use("question", { questions: [{ question: "Which color?", header: "Color", options }] })],
    LIST: [use("todowrite", { todos: list("content") })],
    TICK: [use("todowrite", { todos: list("content", true) })],
    END: ENDS,
  }[wants];
  answer(asked, response, content ?? DONE, SLOW.includes(wants));
}

function codex(asked, response) {
  const id = `x${++count}`;
  const input = Array.isArray(asked.input) ? asked.input : [];
  const wants = wish(input.filter((item) => item.role === "user" || `${item.type}`.endsWith("_output")).map((item) => JSON.stringify(item)));
  if (wants === "LIMIT") {
    const error = { type: "usage_limit_reached", message: "The usage limit has been reached", plan_type: "plus", resets_at: 1798600000 };
    return refuse(response, 429, { error });
  }
  const tools = (asked.tools ?? []).flatMap((tool) => (tool.tools ? tool.tools.map((one) => [one.name, tool.name]) : [[tool.name]]));
  const call = (name, args) => {
    const namespace = tools.find(([known]) => known === name)?.[1];
    const key = `${id}_${Math.random().toString(36).slice(2)}`;
    return { type: "function_call", id: `fc_${key}`, call_id: `call_${key}`, name, ...(namespace && { namespace }), arguments: JSON.stringify(args) };
  };
  const asks = { cmd: wants === "DOCKER" ? container("codex") : COMMAND, sandbox_permissions: "require_escalated", justification: "make a thing" };
  const words = (text) => ({ type: "message", id: `m_${id}`, role: "assistant", content: [{ type: "output_text", text }] });
  const items = {
    RUN: () => [call("exec_command", asks)],
    DOCKER: () => [call("exec_command", asks)],
    TWO: () => [call("exec_command", asks), call("exec_command", { cmd: "sleep 120", yield_time_ms: 100000 })],
    SUB: () => [call("spawn_agent", { task_name: "helper", message: "PLEASE RUN", agent_type: "default" })],
    MCP: () => [call("make_thing", {})],
    ALLOW: () => [call("request_permissions", { reason: "write elsewhere", permissions: { network: { enabled: true } } })],
    LIST: () => [call("update_plan", { plan: list("step") })],
    TICK: () => [call("update_plan", { plan: list("step", true) })],
    END: () => [words(ENDS[0].text)],
  }[wants]?.() ?? [words(DONE[0].text)];
  const usage = { input_tokens: 10, output_tokens: 5, total_tokens: 15, input_tokens_details: { cached_tokens: 0 }, output_tokens_details: { reasoning_tokens: 0 } };
  const done = () =>
    say(response, [
      { type: "response.created", response: { id: `resp_${id}` } },
      ...items.map((item, output_index) => ({ type: "response.output_item.done", output_index, item })),
      { type: "response.completed", response: { id: `resp_${id}`, usage } },
    ]);
  setTimeout(done, SLOW.includes(wants) ? 20_000 : 0);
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
      if (request.url.startsWith("/omp/")) return omp(asked, response);
      if (request.url.startsWith("/opencode/")) return opencode(asked, response);
      if (request.url.startsWith("/v1/messages") && !request.url.includes("count")) return claude(asked, response);
      if (request.url.includes("/responses")) return codex(asked, response);
      refuse(response, 200, {});
    });
  })
  .listen(Number(process.argv[2]), "127.0.0.1");
