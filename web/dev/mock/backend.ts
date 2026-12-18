// mock 后端（开发专用）：按 `web/src/api/endpoints.ts` 的路径回 `/api/*`，数据在 `data.ts`，写操作只改内存。
// 没覆盖到的路径回 404 + hint，页面照常显示错误。终端：打开时先给一屏问候，键入原样回显。
//
// 只被 `install.ts` 用；正式构建里没有它（`web/bundle.test.ts` 检查）。

import type { WireReply, WireRequest } from "../../src/api/wire.ts";
import type { FlowGraphReply, Instances, MemoryRow, StaffDetail } from "../../src/api/types.ts";
import * as changes from "./changes.ts";
import { demoHandle } from "./demo.ts";
import * as data from "./data.ts";
import { mockFlowReply } from "./flow.ts";
import { flowAt, instancesAt, resolve } from "./scenario.ts";

const staff: StaffDetail[] = structuredClone(data.staff);
const profiles: Record<string, string> = { ...data.profiles };
const memory: Record<string, MemoryRow[]> = structuredClone(data.memory);
const instances = structuredClone(data.instances);
const flow = structuredClone(data.flow);
let version = 1;
let nextShell = 2;

function json(status: number, value: unknown, etag: string | null = null): WireReply {
  return { status, etag, contentType: "application/json", body: JSON.stringify(value) };
}

function problem(status: number, error: string, hint: string): WireReply {
  return json(status, { error, hint });
}

function parse(body: string | undefined): Record<string, unknown> {
  try {
    return body === undefined ? {} : (JSON.parse(body) as Record<string, unknown>);
  } catch {
    return {};
  }
}

const escapeHtml = (s: string) => s.replace(/&/gu, "&amp;").replace(/</gu, "&lt;").replace(/>/gu, "&gt;");

/** 够用的 Markdown 预览：标题、列表、段落（真后端是 Rust 渲染的）。 */
function render(text: string): string {
  return text
    .split("\n")
    .map((line) => {
      const heading = /^(#{1,6})\s+(.*)$/u.exec(line);
      if (heading) return `<h${heading[1]?.length}>${escapeHtml(heading[2] ?? "")}</h${heading[1]?.length}>`;
      if (/^\s*-\s+/u.test(line)) return `<li>${escapeHtml(line.replace(/^\s*-\s+/u, ""))}</li>`;
      return line.trim() === "" ? "" : `<p>${escapeHtml(line)}</p>`;
    })
    .join("\n");
}

function summary(s: StaffDetail) {
  return { name: s.name, title: s.title, agent: s.agent, scope: s.scope, memory_entries: s.memory_entries };
}

/**
 * `mockSkew=<毫秒>`：两个轮询人为错相（`install.ts` 让 `/api/instances` 晚回这么久）。开着时 `carol`（m6）
 * 每 6 秒在「工作中」和「完成（未看）」之间翻一次，两个接口按同一个钟算——修好之前左栏会比协作图晚 1.5 秒
 * （用户 2026-12-10「蓝和绿没同步切换」），修好之后两边每帧都是同一份快照。
 */
const SKEW_ADDRESS = "m6";
const SKEW_CYCLE_MS = 6000;

function skewNow(): { working: boolean; turn: number } | null {
  if (!new URLSearchParams(globalThis.location?.search ?? "").has("mockSkew")) return null;
  const phase = Math.floor(Date.now() / SKEW_CYCLE_MS);
  return { working: phase % 2 === 0, turn: phase + 1 };
}

function skewedInstances(base: Instances): Instances {
  const now = skewNow();
  if (now === null) return base;
  return {
    ...base,
    terminals: base.terminals.map((t) =>
      t.address === SKEW_ADDRESS ? { ...t, status: now.working ? "working" : "idle", turn: now.turn, seen_turn: now.turn - 1 } : t,
    ),
  };
}

function skewedFlow(reply: FlowGraphReply): FlowGraphReply {
  const now = skewNow();
  if (now === null) return reply;
  return {
    ...reply,
    nodes: reply.nodes.map((n) =>
      n.address === SKEW_ADDRESS
        ? {
            ...n,
            status: now.working ? "working" : "idle",
            turn: now.turn,
            seen_turn: now.turn - 1,
            work: now.working ? { worked_ms: 0, since_ms: Date.now() - 41_000 } : { worked_ms: 41_000, since_ms: null },
          }
        : n,
    ),
  };
}

export function handle(request: WireRequest): WireReply {
  // 演示模式（`?demo=…`）接管实例 / 协作图 / 员工与记忆接口，其余照旧走下面的 mock 后端。
  const demo = demoHandle(request);
  if (demo !== null) return demo;

  const [path = "", query = ""] = request.path.split("?");
  const { method } = request;
  const body = parse(request.body);

  if (method === "GET" && path === "/api/meta") return json(200, { ...data.meta, api: 3, build: { version: "mock", commit: "mock" } });
  if (method === "GET" && path === "/api/lint") return json(200, data.lint);
  if (method === "GET" && path === "/api/instances") {
    // `?mockFlow=live|implement|review|accept|done`：左栏和协作图走同一份阶段表（`scenario.ts`）。
    const now = Date.now();
    const scene = resolve(new URLSearchParams(globalThis.location?.search ?? "").get("mockFlow"), now);
    return json(200, skewedInstances(scene === null ? instances : instancesAt(scene.phase, scene.start)));
  }
  if (method === "GET" && path === "/api/flow/graph") {
    const now = Date.now();
    const knob = new URLSearchParams(globalThis.location?.search ?? "").get("mockFlow");
    // `?mockFlow=live|implement|review|accept|done`：acme-api 演示场景（`scenario.ts`）；10/30/idle30 是压力测试（`flow.ts`）。
    const scene = resolve(knob, now);
    if (scene !== null) return json(200, skewedFlow(flowAt(scene.phase, scene.start)));
    const stress = mockFlowReply(knob, now);
    return json(200, skewedFlow(stress ?? { ...flow, generated_ms: now }));
  }
  if (method === "GET" && path === "/api/config") return json(200, data.config);
  if (method === "POST" && path === "/api/render") return json(200, { html: render(String(body.text ?? "")) });

  if (path === "/api/staff") {
    if (method === "GET") return json(200, staff.map(summary));
    if (method === "POST") {
      const name = String(body.name ?? "").trim();
      if (name === "") return problem(400, "name is required", "fill in a name");
      if (staff.some((s) => s.name === name)) return problem(409, `staff ${name} already exists`, "pick another name");
      const hired: StaffDetail = {
        name,
        title: String(body.title ?? ""),
        agent: (body.agent as StaffDetail["agent"] | undefined) ?? "pi",
        model: null,
        effort: null,
        scope: (body.scope as StaffDetail["scope"] | undefined) ?? "project",
        projects: [],
        skills: [],
        mcp: [],
        args: [],
        memory_entries: 0,
        memory_chars: 0,
      };
      staff.push(hired);
      profiles[name] = `# ${name}\n`;
      memory[name] = [];
      return json(200, { ...summary(hired), files: [], template: body.template ?? "default" });
    }
  }

  const staffMatch = /^\/api\/staff\/([^/]+)(\/.*)?$/u.exec(path);
  if (staffMatch) {
    const name = decodeURIComponent(staffMatch[1] ?? "");
    const rest = staffMatch[2] ?? "";
    const who = staff.find((s) => s.name === name);
    if (who === undefined) return problem(404, `no staff named ${name}`, "pick a name from the staff list");
    if (rest === "") {
      if (method === "GET") return json(200, who, `"v${version}"`);
      if (method === "PUT") {
        Object.assign(who, body);
        version += 1;
        return json(200, who, `"v${version}"`);
      }
      if (method === "DELETE") {
        staff.splice(staff.indexOf(who), 1);
        return json(200, { name, dir: `/home/dev/.crew/staff/${name}` });
      }
    }
    if (rest === "/memory" && method === "GET") return json(200, memory[name] ?? []);
    if (rest === "/memory" && method === "POST") {
      const id = Math.random().toString(16).slice(2, 6);
      const entry: MemoryRow = {
        id,
        title: String(body.title ?? ""),
        text: String(body.text ?? ""),
        project: null,
        source: null,
        created: new Date().toISOString().slice(0, 10),
        until: null,
        pinned: false,
        injected: true,
      };
      (memory[name] ??= []).push(entry);
      return json(200, { op: `op-${id}`, action: "add", id, entry });
    }
    if (rest === "/memory/log" && method === "GET") return json(200, []);
    if (rest === "/docs/profile") {
      if (method === "GET") {
        const text = profiles[name] ?? "";
        return json(200, { text, html: render(text), exists: true, version: `"v${version}"` }, `"v${version}"`);
      }
      if (method === "PUT") {
        profiles[name] = String(body.text ?? "");
        version += 1;
        return json(200, { version: `"v${version}"`, chars: profiles[name].length, warnings: [] }, `"v${version}"`);
      }
    }
  }

  if (method === "POST" && path === "/api/terminals") {
    const address = `s${nextShell}`;
    const name = `shell-${nextShell}`;
    nextShell += 1;
    const cwd = typeof body.cwd === "string" ? body.cwd : data.meta.project.root;
    instances.shells = [...(instances.shells ?? []), { address, name, agent: null, status: null, state: "live", where: "crew-rs", cwd, parent: null }];
    return json(200, { address, name, cwd });
  }
  // 左栏的重命名（PLAN §4.23 第 17 项）：真的改内存里的 `alias`，下一次 `/api/instances` 就能看到。
  const aliasMatch = /^\/api\/terminals\/([^/]+)\/alias$/u.exec(path);
  if (method === "POST" && aliasMatch) {
    const address = aliasMatch[1] ?? "";
    const trimmed = typeof body.alias === "string" ? body.alias.trim() : "";
    const alias = trimmed === "" ? null : trimmed;
    const target =
      instances.terminals.find((t) => t.address === address) ?? (instances.shells ?? []).find((s) => s.address === address);
    if (target === undefined) return problem(404, `the mock has no terminal ${address}`, "add it to web/dev/mock/data.ts");
    target.alias = alias;
    // 组头的名字读的是 `tree[].parent`（和 `terminals` 不是同一个对象），两边都改，改名后组头才跟着变。
    for (const group of instances.tree) if (group.parent?.address === address) group.parent.alias = alias;
    return json(200, { address, alias });
  }
  // 已读（PLAN §4.23 第 18 项）：同 serve 的规则——超过 turn 拒绝、只往上写；实例、组头、协作图节点一起改。
  const seenMatch = /^\/api\/terminals\/([^/]+)\/seen$/u.exec(path);
  if (method === "POST" && seenMatch) {
    const address = seenMatch[1] ?? "";
    const turn = typeof body.turn === "number" ? body.turn : -1;
    const scene = resolve(new URLSearchParams(globalThis.location?.search ?? "").get("mockFlow"), Date.now());
    if (scene !== null) {
      // 场景阶段是算出来的（`scenario.ts`），已读不落盘：只按当前阶段校验轮次，免得界面弹错。
      const live = [...instancesAt(scene.phase, scene.start).terminals, ...flowAt(scene.phase, scene.start).nodes];
      const target = live.find((t) => t.address === address);
      if (target === undefined) return problem(404, `the mock has no terminal ${address}`, "add it to web/dev/mock/data.ts");
      const at = target.turn ?? 0;
      if (turn < 0 || turn > at) return problem(400, `terminal ${address} is at turn ${at}`, "reload the instance list");
      return json(200, { address, seen_turn: target.seen_turn ?? null, written: false });
    }
    const targets = [
      ...instances.terminals.filter((t) => t.address === address),
      ...instances.tree.flatMap((group) => (group.parent?.address === address ? [group.parent] : [])),
      ...flow.nodes.filter((n) => n.address === address),
    ];
    if (targets.length === 0) return problem(404, `the mock has no terminal ${address}`, "add it to web/dev/mock/data.ts");
    const now = targets[0]?.turn ?? 0;
    if (turn < 0 || turn > now) return problem(400, `terminal ${address} is at turn ${now}`, "reload the instance list");
    const seen = targets[0]?.seen_turn ?? null;
    if (seen !== null && seen >= turn) return json(200, { address, seen_turn: seen, written: false });
    for (const target of targets) target.seen_turn = turn;
    return json(200, { address, seen_turn: turn, written: true });
  }
  const termMatch = /^\/api\/terminals\/([^/]+)\/(screen|cwd|kill)$/u.exec(path);
  if (termMatch) {
    const address = termMatch[1] ?? "";
    if (termMatch[2] === "screen") return json(200, { complete: true, how: "mock", text: data.greeting(address) });
    if (termMatch[2] === "cwd") return json(200, { address, cwd: data.meta.project.root, source: "launch" });
    instances.shells = (instances.shells ?? []).filter((s) => s.address !== address);
    instances.terminals = instances.terminals.filter((t) => t.address !== address);
    return json(200, { address });
  }

  // worktree 改动（crew-rs#327）：只在 `?mockChanges=1` 时回，否则落到下面的 404（真 `crew serve` 今天也没有）。
  if (changes.CHANGES_ON && method === "GET" && path.startsWith("/api/changes")) return changesReply(path, query);

  return problem(404, `the mock backend has no ${method} ${path}${query === "" ? "" : `?${query}`}`, "add it to web/dev/mock/backend.ts");
}

/** `/api/changes`、`/api/changes/<地址>`、`…/log?skip=&limit=`、`…/files?commit=`、`…/diff?path=&orig=&commit=&staged=1`。 */
function changesReply(path: string, query: string): WireReply {
  if (path === "/api/changes") return json(200, changes.changesList());
  const params = new URLSearchParams(query);
  const rest = path.slice("/api/changes/".length);
  // 只按结尾的 `/diff`、`/files`、`/log` 切：远端地址里本身可能带 `/`。
  const [address, sub] = rest.endsWith("/diff")
    ? [rest.slice(0, -5), "diff"]
    : rest.endsWith("/files")
      ? [rest.slice(0, -6), "files"]
      : rest.endsWith("/log")
        ? [rest.slice(0, -4), "log"]
        : rest.endsWith("/image")
          ? [rest.slice(0, -6), "image"]
          : [rest, ""];
  // `staged` 的规矩照真后端（`src/serve/mod.rs`、`changes::FileQuery::validate`）：只认 `1`，和 `commit` 不能同时给。
  // mock 以前不管，crew-rs#435 的 400 只在真后端上才露出来。
  if (sub === "image" || sub === "diff") {
    const staged = params.get("staged");
    if (staged !== null && staged !== "1") return problem(400, "invalid staged parameter", "use staged=1 or omit it");
    if (staged !== null && params.has("commit")) return problem(400, "staged and commit cannot be used together", "choose either a staged change or a commit");
  }
  if (sub === "image") {
    const side = params.get("side") === "old" ? "old" : "new";
    const image = changes.imageSide(address, params.get("path") ?? "", side, params.get("commit"), params.get("staged") === "1");
    return image === null ? problem(404, `no ${side} image for ${params.get("path") ?? ""} in ${address}`, "refresh the list") : json(200, image);
  }
  if (sub === "log") {
    const log = changes.commitLog(address, Number(params.get("skip") ?? 0), Number(params.get("limit") ?? 30));
    return log === null ? problem(404, `no git history for ${address}`, "the worktree may have been removed; run crew brief") : json(200, log);
  }
  if (sub === "") {
    const detail = changes.changesDetail(address);
    return detail === null ? problem(404, `no crew instance with a worktree at ${address}`, "run crew brief to list the instances of this project") : json(200, detail);
  }
  if (sub === "files") {
    const files = changes.commitFiles(address, params.get("commit") ?? "");
    return files === null ? problem(404, `commit ${params.get("commit") ?? ""} is not in the history of ${address}`, "pick a commit from the history") : json(200, files);
  }
  const diff = changes.fileDiff(address, params.get("path") ?? "", params.get("commit"), params.get("staged") === "1");
  return diff === null ? problem(404, `no change to ${params.get("path") ?? ""} in ${address}`, "refresh the list; the file may have been committed or reverted") : json(200, diff);
}
