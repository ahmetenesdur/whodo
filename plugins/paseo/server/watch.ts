import { type ChildProcess, spawn } from "node:child_process";
import { type Look, line } from "./line.ts";
import { identity, searched } from "./programs.ts";

/**
 * Seconds between two looks at whether whodo still speaks, how many of them it may be silent, and the most it can say at once.
 * It speaks at least once a minute, but only after a look at all agents, and the first of these looks may come at once.
 */
const PULSE = 30;
const SILENCE = 5;
const MOST = 1_000_000;

/** Seconds until whodo is looked for again where it is missing or too old: the user may be installing it right now. */
const SOON = 15;

/** Runs `whodo --watch` once for everybody, and again if it ends. It ends by itself when this process does. */
export class Watch {
  look: Look = { state: "starting", why: "", line: null };
  private child: ChildProcess | null = null;
  private again: NodeJS.Timeout | undefined;
  private pulse: NodeJS.Timeout | undefined;
  private failures = 0;
  private over = false;
  private readonly tell: (look: Look) => void;

  constructor(tell: (look: Look) => void) {
    this.tell = tell;
    this.start();
  }

  stop(): void {
    this.over = true;
    clearTimeout(this.again);
    clearInterval(this.pulse);
    this.child?.kill();
  }

  /** Look for whodo now, not only when it is time again. */
  retry(): void {
    if (this.child || this.over) return;
    this.failures = 0;
    this.start();
  }

  private start(): void {
    clearTimeout(this.again);
    const known = identity("whodo");
    const env = { ...process.env, PATH: searched() };
    const child = spawn("whodo", ["--watch"], { env, stdio: ["pipe", "pipe", "pipe"] });
    this.child = child;
    let [rest, said] = ["", ""];
    child.stdin.on("error", () => {}); // it ended first; `close` tells
    const give = (why: string) => {
      said = why;
      child.stdout.removeAllListeners("data").destroy();
      child.kill("SIGKILL");
    };
    // Counted, so that a computer that slept does not take its sleep for silence.
    let silent = 0;
    let isUpdated = false;
    this.pulse = setInterval(async () => {
      if (this.speaks && ++silent >= SILENCE) return give("It says nothing.");
      const found = await identity("whodo");
      if (!found || found === (await known) || this.child !== child) return;
      isUpdated = true; // the new one takes over
      child.kill();
    }, PULSE * 1000);
    child.stdout.setEncoding("utf8").on("data", (text: string) => {
      const lines = (rest + text).split("\n");
      if (lines.some((one) => one.length > MOST)) return give("It says too much.");
      rest = lines.pop() ?? "";
      for (const one of lines) if (this.hear(one)) silent = 0;
    });
    child.stderr.setEncoding("utf8").on("data", (text: string) => (said = (said + text).slice(-2000)));
    let ended = false;
    const end = (state: Look["state"], why: string) => {
      if (ended) return;
      ended = true;
      if (this.over) return;
      clearInterval(this.pulse);
      this.child = null;
      this.show(state, why);
      this.failures += 1;
      // Soon at first, then ever more rarely.
      const pause = isUpdated ? 0 : state === "ended" ? Math.min(600, 5 * 2 ** Math.min(this.failures, 7)) : SOON;
      this.again = setTimeout(() => this.start(), pause * 1000);
    };
    child.on("error", (error: NodeJS.ErrnoException) => end(error.code === "ENOENT" ? "missing" : "ended", error.message));
    child.on("close", () => {
      if (isUpdated) return end("starting", "");
      end(said.includes("unknown arguments") ? "old" : "ended", said.trim().split("\n").slice(0, 3).join("\n"));
    });
  }

  /** Whether another line has to come soon. whodo before 1.5 may be silent for as long as nothing changes. */
  private get speaks(): boolean {
    return this.look.line === null || this.look.line.rest !== undefined;
  }

  /** Whether it was a line of whodo, of whatever version. */
  private hear(text: string): boolean {
    let data: unknown;
    try {
      data = JSON.parse(text);
    } catch {
      return false;
    }
    const read = line.safeParse(data);
    this.failures = 0;
    if (read.success) this.show("seen", "", read.data);
    else this.show("newer", "");
    return true;
  }

  private show(state: Look["state"], why: string, seen: Look["line"] = null): void {
    this.look = { state, why, line: seen };
    this.tell(this.look);
  }
}
