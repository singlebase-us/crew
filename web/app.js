// crew serve 的前端。数据全部来自 /api/*。
// 数据一律用 textContent 插入，不用 innerHTML。档案和交接只有实时预览一种视图，部件全部用
// DOM API + textContent 构造（PLAN §4.9）。CM 是 /vendor/codemirror.js 挂的全局对象。
"use strict";

const state = {
  meta: null,         // /api/meta
  staff: [],          // /api/staff
  instances: null,    // /api/instances 的 terminals；null = 还没拿到
  instTree: null,     // /api/instances 的 tree（PLAN §4.8）
  instError: null,
  lint: [],           // /api/lint
  lintError: null,    // /api/lint 读取失败；非 null 时顶栏显示 lint ?
  selected: null,     // 员工名
  view: "staff",      // 主区域显示什么：staff 详情 / skills（PLAN §4.13）
  tab: "profile",
  detail: null,       // { name, info, etag, memory, docs: {profile, handoff}, log }
  skills: null,       // /api/skills 的报告；null = 还没拿到
  skillsError: null,
};

const DOC_KINDS = ["profile", "handoff"];
const $ = (id) => document.getElementById(id);
const chars = (s) => Array.from(s || "").length;

function h(tag, attrs, ...children) {
  const el = document.createElement(tag);
  for (const [k, v] of Object.entries(attrs || {})) {
    if (v === undefined || v === null || v === false) continue;
    if (k === "class") el.className = v;
    else if (k.startsWith("on")) el.addEventListener(k.slice(2), v);
    else if (k === "value") el.value = v;
    else el.setAttribute(k, v === true ? "" : String(v));
  }
  for (const c of children.flat(Infinity)) {
    if (c === null || c === undefined || c === false) continue;
    el.append(c instanceof Node ? c : document.createTextNode(String(c)));
  }
  return el;
}

// ---- 请求 ----
class HttpError extends Error {
  constructor(status, body) {
    super((body && body.error) || `HTTP ${status}`);
    this.status = status;
    this.hint = body && body.hint;
    this.conflict = Boolean(body && body.conflict);
  }
}

// 写请求带 X-Crew-Request 与 JSON 体（服务端要求，PLAN §4.7）；浏览器自动带同源 Origin。
async function request(method, path, { body, ifMatch, as = "json" } = {}) {
  const opts = { method, credentials: "same-origin", cache: "no-store", headers: {} };
  if (method !== "GET") {
    opts.headers["X-Crew-Request"] = "1";
    opts.headers["Content-Type"] = "application/json";
    opts.body = JSON.stringify(body || {});
  }
  if (ifMatch) opts.headers["If-Match"] = `"${ifMatch}"`;
  let res;
  try {
    res = await fetch(path, opts);
  } catch (_) {
    throw new HttpError(0, { error: "连接 crew serve 失败", hint: "服务可能已退出：重新运行 crew serve 并用新地址打开" });
  }
  if (!res.ok) {
    let err = null;
    try { err = await res.json(); } catch (_) { /* 非 JSON 错误体 */ }
    if (res.status === 401) showBanner("token 无效或已过期：请用 crew serve 打印的完整地址重新打开页面。");
    throw new HttpError(res.status, err);
  }
  const etag = (res.headers.get("ETag") || "").replace(/^W\//, "").replace(/"/g, "");
  const data = as === "json" ? await res.json() : await res.text();
  return { data, etag };
}

async function api(path) { return (await request("GET", path)).data; }
const staffBase = (name) => `/api/staff/${encodeURIComponent(name)}`;

function errorBox(e) {
  return h("div", { class: "finding err" }, e.message, e.hint ? h("div", { class: "hint" }, `提示：${e.hint}`) : null);
}

function showBanner(text) {
  const b = $("banner");
  b.textContent = text;
  b.hidden = false;
}

// level: "ok"（默认）或 "err"。成功提示自动消失；错误要人读完长 hint，不自动消失，
// 由关闭按钮或下一次提示替换。role/aria-live 跟着级别换，屏幕阅读器才会打断播报错误。
let toastTimer = null;
function notify(text, level = "ok") {
  const t = $("toast");
  const err = level === "err";
  clearTimeout(toastTimer);
  t.classList.toggle("err", err);
  t.setAttribute("role", err ? "alert" : "status");
  t.setAttribute("aria-live", err ? "assertive" : "polite");
  $("toast-close").hidden = !err;
  // 先让提示框可见再写文字：live region 隐藏时改内容不会被播报，可见之后的那次变化才算新消息。
  t.hidden = false;
  $("toast-msg").textContent = text;
  if (!err) toastTimer = setTimeout(() => { t.hidden = true; }, 2600);
}

function hideToast() {
  clearTimeout(toastTimer);
  $("toast").hidden = true;
}

// ---- 弹层 ----
// actions: [{ label, cls, run(close, dlg) }]；run 返回 false 时不关闭。Esc 关闭。
function openDialog(title, content, actions, { wide = false } = {}) {
  const dlg = h("dialog", { class: "dlg" + (wide ? " wide" : "") });
  const err = h("div", { class: "dlg-err" });
  const close = () => { if (dlg.open) dlg.close(); };
  dlg.addEventListener("close", () => dlg.remove());
  const buttons = actions.map((a) => h("button", {
    type: "button",
    class: "btn " + (a.cls || ""),
    onclick: async (ev) => {
      const btn = ev.currentTarget;
      err.replaceChildren();
      btn.disabled = true;
      try {
        const keep = await a.run(close, dlg);
        if (keep !== false) close();
      } catch (e) {
        err.replaceChildren(errorBox(e));
      } finally {
        btn.disabled = false;
      }
    },
  }, a.label));
  dlg.append(h("h2", {}, title), h("div", { class: "dlg-body" }, content), err, h("div", { class: "dlg-actions" }, buttons));
  dlg.showError = (e) => err.replaceChildren(errorBox(e));
  document.body.append(dlg);
  dlg.showModal();
  return dlg;
}

function askConfirm(title, message, okLabel, danger = false) {
  return new Promise((resolve) => {
    let answer = false;
    const dlg = openDialog(title, h("p", {}, message), [
      { label: "取消", run: () => {} },
      { label: okLabel, cls: danger ? "danger" : "primary", run: () => { answer = true; } },
    ]);
    dlg.addEventListener("close", () => resolve(answer));
  });
}

// ---- 主题：默认跟随系统，按钮在亮 / 暗之间切换并记住 ----
const THEME_KEY = "crew-theme";
function currentTheme() {
  const set = document.documentElement.dataset.theme;
  if (set) return set;
  return matchMedia("(prefers-color-scheme: light)").matches ? "light" : "dark";
}
function applyTheme(theme) {
  if (theme) document.documentElement.dataset.theme = theme;
  else delete document.documentElement.dataset.theme;
  $("theme").textContent = currentTheme() === "light" ? "☾ 暗色" : "☀ 亮色";
}
function toggleTheme() {
  const next = currentTheme() === "light" ? "dark" : "light";
  try { localStorage.setItem(THEME_KEY, next); } catch (_) { /* 隐私模式 */ }
  applyTheme(next);
}

// ---- 在岗实例 ----
const STATUS = {
  working: ["●", "w"],
  idle: ["◐", "i"],
  blocked: ["▲", "b"],
  done: ["✓", "d"],
};

// 实例名默认是 <员工>-<项目>；取能匹配上的最长员工名。
function staffOfInstance(t) {
  const name = t.name || "";
  let best = null;
  for (const s of state.staff) {
    if ((name === s.name || name.startsWith(s.name + "-")) && (!best || s.name.length > best.length)) best = s.name;
  }
  return best;
}

// 折叠状态：组用 g:<父地址>，节点用 n:<地址>；存进 localStorage，轮询重绘后保持。
const COLLAPSE_KEY = "crew-inst-collapsed";
const collapsed = new Set((() => {
  try { return JSON.parse(localStorage.getItem(COLLAPSE_KEY) || "[]"); } catch (_) { return []; }
})());
function toggleCollapse(key) {
  if (collapsed.has(key)) collapsed.delete(key); else collapsed.add(key);
  try { localStorage.setItem(COLLAPSE_KEY, JSON.stringify([...collapsed])); } catch (_) { /* 隐私模式 */ }
  renderInstances();
}

function countNodes(nodes) {
  return nodes.reduce((n, x) => n + 1 + countNodes(x.children || []), 0);
}

function twisty(key, open) {
  return h("button", {
    type: "button", class: "twisty", "aria-expanded": open ? "true" : "false", title: open ? "折叠" : "展开",
    onclick: (e) => { e.stopPropagation(); toggleCollapse(key); },
  }, open ? "▾" : "▸");
}

function instanceRow(t, depth, extra) {
  const [glyph, cls] = STATUS[t.status] || ["·", "i"];
  const owner = staffOfInstance(t);
  const row = h("div", {
    class: "row inst" + (owner && owner === state.selected ? " sel" : ""),
    title: [t.address, t.agent, t.cwd].filter(Boolean).join(" · "),
    onclick: () => owner && select(owner),
  },
    extra,
    h("span", { class: `st ${cls}` }, glyph),
    h("span", { class: "mono name" }, t.name || t.address || "?"),
    h("span", { class: `r st ${cls}` }, t.status || t.state || ""),
  );
  // 缩进走 CSS 变量（CSSOM 赋值不受 CSP 的 style-src 限制）。
  row.style.setProperty("--depth", depth);
  return row;
}

function renderNode(box, node, byAddr, depth) {
  const t = byAddr.get(node.address) || { address: node.address };
  const kids = node.children || [];
  const key = `n:${node.address}`;
  const open = !collapsed.has(key);
  const lead = kids.length ? twisty(key, open) : h("span", { class: "twisty" });
  const row = instanceRow(t, depth, lead);
  if (node.cycle) row.append(h("span", { class: "faint", title: "父子关系成环，已在这里断开" }, "↺"));
  if (!open) row.append(h("span", { class: "faint kids" }, `+${countNodes(kids)}`));
  box.append(row);
  if (open) for (const k of kids) renderNode(box, k, byAddr, depth + 1);
}

function groupHeader(g) {
  const p = g.parent;
  const key = `g:${p ? p.address : "-"}`;
  const open = !collapsed.has(key);
  const label = p
    ? [h("span", { class: "mono" }, p.address), p.name ? h("span", { class: "mono" }, ` · ${p.name}`) : null,
       p.agent ? h("span", { class: "faint" }, ` ${p.agent}`) : null,
       p.where ? h("span", { class: "faint" }, ` · ${p.where}`) : null]
    : [h("span", {}, "没有父终端")];
  const gone = p && p.present === false;
  const [glyph, cls] = p && STATUS[p.status] ? STATUS[p.status] : [null, null];
  const row = h("div", {
    class: "row grp" + (gone ? " gone" : ""),
    title: p ? (gone ? `父终端 ${p.address} 已不在` : `父终端 ${p.address}（不是 crew 实例）`) : "这些实例没有父终端",
    onclick: () => toggleCollapse(key),
  },
    twisty(key, open),
    glyph ? h("span", { class: `st ${cls}` }, glyph) : null,
    h("span", { class: "name" }, label),
    gone ? h("span", { class: "faint" }, "已不在") : null,
    h("span", { class: "r faint" }, String(countNodes(g.children))),
  );
  row.style.setProperty("--depth", 0);
  return { row, open };
}

function renderInstances() {
  const box = $("instances");
  box.replaceChildren();
  const list = state.instances || [];
  $("inst-head").textContent = state.instances ? `在岗 (${list.length})` : "在岗";
  if (state.instError) {
    box.append(h("div", { class: "note" }, `▲ ${state.instError}`));
    return;
  }
  if (state.instances && list.length === 0) {
    box.append(h("div", { class: "note" }, "没有在岗实例。"));
    return;
  }
  const byAddr = new Map(list.map((t) => [t.address, t]));
  const tree = state.instTree;
  if (!Array.isArray(tree)) {
    for (const t of list) box.append(instanceRow(t, 0, null));
    return;
  }
  // 只有一组且没有父终端时不显示组头，免得多一层无意义的缩进。
  const flat = tree.length === 1 && tree[0].parent === null;
  for (const g of tree) {
    if (flat) {
      for (const n of g.children) renderNode(box, n, byAddr, 0);
      continue;
    }
    const { row, open } = groupHeader(g);
    box.append(row);
    if (open) for (const n of g.children) renderNode(box, n, byAddr, 1);
  }
}

async function pollInstances() {
  try {
    const reply = await api("/api/instances");
    state.instances = reply.terminals || [];
    state.instTree = reply.tree || null;
    state.instError = null;
  } catch (e) {
    state.instError = e.message;
  }
  renderInstances();
}

// ---- 员工列表 ----
function visibleStaff() {
  const q = $("search").value.trim().toLowerCase();
  if (!q) return state.staff;
  return state.staff.filter((s) => s.name.toLowerCase().includes(q) || (s.title || "").toLowerCase().includes(q));
}

function renderStaff() {
  const box = $("staff");
  box.replaceChildren();
  const list = visibleStaff();
  $("staff-head").textContent = `员工 (${list.length})`;
  if (state.staff.length === 0) {
    box.append(h("div", { class: "note" }, "当前项目没有可用的员工。点右上角「＋ 招聘」新建。"));
    return;
  }
  for (const s of list) {
    const own = lintFor(s.name);
    box.append(h("div", {
      class: "row" + (s.name === state.selected ? " sel" : ""),
      "data-name": s.name,
      onclick: () => select(s.name),
    },
      h("span", { class: "mono name" }, s.name),
      h("span", { class: "r faint" }, s.title || ""),
      own.length ? h("span", { class: "st b", title: `${own.length} 个 lint 问题` }, "▲") : null,
    ));
  }
}

async function refreshStaff() {
  state.staff = await api("/api/staff");
  renderStaff();
}

// /api/lint 失败时不能静默隐藏：顶栏保留一个 lint ? 徽章，点开显示具体错误。
async function refreshLint({ rerender = true } = {}) {
  try {
    state.lint = await api("/api/lint");
    state.lintError = null;
  } catch (e) {
    state.lint = [];
    state.lintError = e;
  }
  renderLintBadge();
  renderStaff();
  // 问题列表变了，已打开的详情页顶部警告条也要跟着变；编辑器正在编辑时由调用方自己重绘。
  if (rerender && state.view === "staff" && state.selected && state.detail) renderDetail();
}

function moveSelection(delta) {
  const list = visibleStaff();
  if (list.length === 0) return;
  let i = list.findIndex((s) => s.name === state.selected);
  i = i < 0 ? (delta > 0 ? 0 : list.length - 1) : Math.min(list.length - 1, Math.max(0, i + delta));
  select(list[i].name);
  const row = document.querySelector(`#staff .row[data-name="${CSS.escape(list[i].name)}"]`);
  if (row) row.scrollIntoView({ block: "nearest" });
}

// ---- 未保存的改动 ----
const isDirty = (doc) => Boolean(doc && !doc.error && doc.buf !== doc.text);
function dirtyKinds() {
  const d = state.detail;
  if (!d || !d.docs) return [];
  return DOC_KINDS.filter((k) => isDirty(d.docs[k]));
}
function confirmDiscard() {
  const dirty = dirtyKinds();
  if (dirty.length === 0) return true;
  const names = dirty.map((k) => (k === "profile" ? "PROFILE.md" : "交接")).join("、");
  return window.confirm(`${names} 有未保存的修改，确定放弃吗？`);
}

// ---- 详情 ----
async function loadDoc(name, kind) {
  const { data, etag } = await request("GET", `${staffBase(name)}/docs/${kind}`);
  return { text: data.text, exists: data.exists, version: etag || data.version, buf: data.text, cm: null };
}

async function select(name, { force = false } = {}) {
  if (state.view === "staff" && state.selected === name && state.detail && !force) return;
  if (state.selected !== name && !confirmDiscard()) {
    if (state.selected) history.replaceState(null, "", `#staff/${state.selected}`);
    return;
  }
  state.view = "staff";
  state.selected = name;
  state.detail = null;
  history.replaceState(null, "", `#staff/${name}`);
  renderStaff();
  renderInstances();
  renderDetail();
  const base = staffBase(name);
  try {
    const [info, memory] = await Promise.all([request("GET", base), api(`${base}/memory`)]);
    const docs = {};
    await Promise.all(DOC_KINDS.map(async (kind) => {
      try { docs[kind] = await loadDoc(name, kind); } catch (e) { docs[kind] = { error: e }; }
    }));
    if (state.selected !== name) return;
    state.detail = { name, info: info.data, etag: info.etag, memory, docs, log: null };
  } catch (e) {
    if (state.selected !== name) return;
    state.detail = { name, error: e };
  }
  renderDetail();
}

async function refreshInfo() {
  const d = state.detail;
  const { data, etag } = await request("GET", staffBase(d.name));
  d.info = data;
  d.etag = etag;
}

async function refreshMemory() {
  const d = state.detail;
  d.memory = await api(`${staffBase(d.name)}/memory`);
  d.log = null;
  await refreshInfo();
  await refreshLint({ rerender: false });
  renderDetail();
}

function lintFor(name) {
  const prefix = `staff/${name}/`;
  return state.lint.filter((f) => f.path.startsWith(prefix));
}

function renderDetail() {
  // Skill 页开着时，迟到的详情请求不能把主区域换回员工详情。
  if (state.view === "skills") return;
  // 重绘前编辑器有焦点（例如刚按 Ctrl+S 保存）就在重建后还给它；否则不抢焦点，j / k 仍可用。
  const refocus = Boolean(activeView && activeView.hasFocus);
  destroyEditor();
  const main = $("main");
  main.replaceChildren();
  const d = state.detail;
  if (!state.selected) {
    main.append(h("div", { class: "empty muted" }, "从左侧选一个员工。"));
    return;
  }
  if (!d) {
    main.append(h("div", { class: "empty muted" }, "加载中…"));
    return;
  }
  if (d.error) {
    main.append(h("div", { class: "body" }, errorBox(d.error)));
    return;
  }
  const info = d.info;
  // 旧的 lint 标签页已经去掉；从旧链接或旧状态带进来的 tab 回落到档案。
  if (state.tab === "lint") state.tab = "profile";
  const own = lintFor(d.name);
  const meta = [
    h("span", { class: "mono muted" }, info.agent),
    info.model ? h("span", { class: "mono muted" }, info.model) : null,
    info.reviews_to ? h("span", { class: "muted" }, "评审线 ", h("a", { class: "mono wikilink", href: `#staff/${info.reviews_to}` }, info.reviews_to)) : null,
    info.skills.length ? h("span", { class: "muted" }, "skill ", h("span", { class: "mono" }, info.skills.join(", "))) : null,
    info.mcp && info.mcp.length ? h("span", { class: "muted" }, "mcp ", h("span", { class: "mono" }, info.mcp.join(", "))) : null,
    h("span", { class: "muted" }, "scope ", h("span", { class: "mono" }, info.scope)),
    h("span", { class: "muted" }, `记忆 ${info.memory_entries} 条 / ${info.memory_chars} 字`),
  ];
  const tabs = [
    ["profile", "档案"],
    ["memory", `记忆 ${d.memory.length}`],
    ["log", "日志"],
    ["handoff", info.handoff ? "交接" : "交接（无）"],
  ];
  main.append(h("div", { class: "head" },
    h("div", { class: "title-row" },
      h("h1", {}, `${info.name} · ${info.title}`),
      h("div", { class: "actions" },
        h("button", { type: "button", class: "btn", onclick: openProfileEdit }, "编辑 profile"),
        h("button", { type: "button", class: "btn danger", onclick: openArchive }, "归档…"))),
    h("div", { class: "meta" }, meta),
    renderLintWarn(own),
    h("div", { class: "tabs", role: "tablist" }, tabs.map(([key, label]) =>
      h("button", {
        type: "button", role: "tab", class: state.tab === key ? "on" : "",
        "aria-selected": state.tab === key ? "true" : "false",
        onclick: () => { state.tab = key; renderDetail(); },
      }, label, DOC_KINDS.includes(key) ? h("span", { class: "dot", "data-dirty": key, hidden: !isDirty(d.docs[key]), title: "未保存" }, " ●") : null))),
  ));
  main.append(h("div", { class: DOC_KINDS.includes(state.tab) ? "body doc-body" : "body" }, renderTab(d)));
  if (DOC_KINDS.includes(state.tab) && !d.docs[state.tab].error) mountEditor(d.docs[state.tab], { focus: refocus });
}

function renderTab(d) {
  switch (state.tab) {
    case "memory": return renderMemory(d);
    case "log": return renderLog(d);
    case "handoff": return renderDoc(d, "handoff");
    default: return renderDoc(d, "profile");
  }
}

// ---- Markdown 文档：实时预览（PLAN §4.9）----
// 编辑区是 CodeMirror 6（web/vendor/codemirror.js，全局 CM）。文档就是 Markdown 源码本身，
// 实时预览只是叠在源码上的装饰：隐藏标记、换成部件。保存的永远是源码，所以能逐字节保真。
// 只有这一种视图：打开就能改，没有阅读 / 源码切换。
const STAFF_NAME_RE = /^[a-z][a-z0-9_-]{0,15}$/;

function docTitle(d, kind) {
  return kind === "profile" ? "PROFILE.md" : `交接 · ${state.meta ? state.meta.project.root : "当前项目"}`;
}

function renderDoc(d, kind) {
  const doc = d.docs[kind];
  if (doc.error) return errorBox(doc.error);
  const limit = state.meta && (kind === "profile" ? state.meta.limits.profile_md_chars : state.meta.limits.handoff_chars);
  const bar = h("div", { class: "doc-bar" },
    h("h2", {}, docTitle(d, kind), h("span", { class: "dot", "data-dirty": kind, hidden: !isDirty(doc), title: "未保存" }, " ●")),
    h("span", { class: "count faint", id: "doc-count" }, limit ? `${chars(doc.buf)} / ${limit} 字` : ""),
    kind === "handoff" && doc.exists
      ? h("button", { type: "button", class: "btn danger", onclick: () => clearHandoff() }, "清空…") : null,
    h("button", { type: "button", class: "btn primary", id: "save-btn", disabled: !isDirty(doc), onclick: () => saveDoc(kind) }, "保存"),
  );
  const msg = h("div", { id: "doc-msg" });
  return h("div", { class: "doc-pane" }, bar, msg, h("div", { class: "cm-host", id: "editor", "data-kind": kind }));
}

function setDocMsg(e) {
  const el = $("doc-msg");
  if (el) el.replaceChildren(e ? errorBox(e) : "");
}

function updateDirtyMarks() {
  const d = state.detail;
  for (const el of document.querySelectorAll("[data-dirty]")) el.hidden = !isDirty(d.docs[el.dataset.dirty]);
  const btn = $("save-btn");
  if (btn && DOC_KINDS.includes(state.tab)) btn.disabled = !isDirty(d.docs[state.tab]);
  const count = $("doc-count");
  if (count && state.meta && DOC_KINDS.includes(state.tab)) {
    const limit = state.tab === "profile" ? state.meta.limits.profile_md_chars : state.meta.limits.handoff_chars;
    const n = chars(d.docs[state.tab].buf);
    count.textContent = `${n} / ${limit} 字`;
    count.classList.toggle("over", n > limit);
  }
}

// ---- CodeMirror：语言、装饰、部件 ----

// `[[员工名]]` / `[[员工名|显示文字]]`：@lezer/markdown 的行内扩展，代码里的 [[…]] 不会被当成链接。
const WikiLinkSyntax = {
  defineNodes: [
    { name: "WikiLink", style: CM.tags.link },
    { name: "WikiLinkMark", style: CM.tags.processingInstruction },
  ],
  parseInline: [{
    name: "WikiLink",
    before: "Link",
    parse(cx, next, pos) {
      if (next !== 91 || cx.char(pos + 1) !== 91) return -1;
      for (let i = pos + 2; i < cx.end; i++) {
        const c = cx.char(i);
        if (c === 10 || c === 13 || c === 91) return -1;
        if (c === 93) {
          if (cx.char(i + 1) !== 93 || i === pos + 2) return -1;
          return cx.addElement(cx.elt("WikiLink", pos, i + 2,
            [cx.elt("WikiLinkMark", pos, pos + 2), cx.elt("WikiLinkMark", i, i + 2)]));
        }
      }
      return -1;
    },
  }],
};

// 不用 lang-markdown 的 markdown()：它会拉进 HTML / CSS / JS 解析器（见 PLAN §2）。
const MARKDOWN = new CM.LanguageSupport(new CM.Language(
  CM.markdownLanguage.data, CM.markdownLanguage.parser.configure([WikiLinkSyntax]), [], "markdown"));

// 语法高亮只给类名，颜色在 app.css 里随主题变量走。
const HIGHLIGHT = CM.syntaxHighlighting(CM.tagHighlighter([
  { tag: CM.tags.heading, class: "md-heading" },
  { tag: CM.tags.strong, class: "md-strong" },
  { tag: CM.tags.emphasis, class: "md-em" },
  { tag: CM.tags.strikethrough, class: "md-strike" },
  { tag: CM.tags.link, class: "md-link" },
  { tag: CM.tags.url, class: "md-url" },
  { tag: CM.tags.monospace, class: "md-code" },
  { tag: CM.tags.processingInstruction, class: "md-mark" },
  { tag: CM.tags.quote, class: "md-quote" },
  { tag: CM.tags.labelName, class: "md-label" },
  { tag: CM.tags.contentSeparator, class: "md-mark" },
  { tag: CM.tags.comment, class: "md-comment" },
]));

const isHttp = (url) => /^https?:\/\//i.test(url.replace(/[\u0000-\u0020]/g, ""));

class WikiWidget extends CM.WidgetType {
  constructor(name, label) { super(); this.name = name; this.label = label; }
  eq(o) { return o.name === this.name && o.label === this.label; }
  toDOM() {
    const a = h("a", { class: "wikilink cm-wikilink", href: `#staff/${this.name}`, title: `打开员工 ${this.name}` }, this.label);
    a.addEventListener("mousedown", (e) => e.preventDefault());
    a.addEventListener("click", (e) => { e.preventDefault(); location.hash = `#staff/${this.name}`; });
    return a;
  }
}

class CheckboxWidget extends CM.WidgetType {
  constructor(checked) { super(); this.checked = checked; }
  eq(o) { return o.checked === this.checked; }
  toDOM(view) {
    const box = h("input", { type: "checkbox", class: "cm-task", "aria-label": this.checked ? "已完成" : "未完成" });
    box.checked = this.checked;
    // 直接改源码里的 [ ] / [x]；进撤销栈。位置每次现取，部件复用后不会错位。
    box.addEventListener("mousedown", (e) => {
      e.preventDefault();
      const pos = view.posAtDOM(box);
      const ch = view.state.sliceDoc(pos + 1, pos + 2);
      if (view.state.sliceDoc(pos, pos + 1) !== "[") return;
      view.dispatch({ changes: { from: pos + 1, to: pos + 2, insert: ch === " " ? "x" : " " }, userEvent: "input.toggle" });
    });
    box.addEventListener("click", (e) => e.preventDefault());
    return box;
  }
  ignoreEvent() { return true; }
}

class TextWidget extends CM.WidgetType {
  constructor(text, cls) { super(); this.text = text; this.cls = cls; }
  eq(o) { return o.text === this.text && o.cls === this.cls; }
  toDOM() { return h("span", { class: this.cls }, this.text); }
}

// GFM 表格行拆成单元格：去掉首尾的 |，按未转义的 | 切开。单元格内容按原文显示，不再解析行内 Markdown。
function tableCells(line) {
  let s = line.trim();
  if (s.startsWith("|")) s = s.slice(1);
  if (s.endsWith("|") && !s.endsWith("\\|")) s = s.slice(0, -1);
  const cells = [];
  let cur = "";
  for (let i = 0; i < s.length; i++) {
    if (s[i] === "\\" && s[i + 1] === "|") { cur += "|"; i++; continue; }
    if (s[i] === "|") { cells.push(cur.trim()); cur = ""; continue; }
    cur += s[i];
  }
  cells.push(cur.trim());
  return cells;
}

class TableWidget extends CM.WidgetType {
  constructor(source) { super(); this.source = source; }
  eq(o) { return o.source === this.source; }
  toDOM(view) {
    const lines = this.source.split(/\r\n|\r|\n/);
    const align = tableCells(lines[1] || "").map((c) => (/^:-+:$/.test(c) ? "center" : /-:$/.test(c) ? "right" : null));
    const cell = (tag, text, i) => h(tag, { class: align[i] ? `al-${align[i]}` : null }, text);
    const head = tableCells(lines[0]);
    const table = h("table", { class: "cm-table" },
      h("thead", {}, h("tr", {}, head.map((c, i) => cell("th", c, i)))),
      h("tbody", {}, lines.slice(2).filter((l) => l.trim()).map((l) => h("tr", {}, tableCells(l).map((c, i) => cell("td", c, i))))));
    // 点表格就把光标放进表格开头，表格切回源码。
    table.addEventListener("mousedown", (e) => {
      e.preventDefault();
      view.dispatch({ selection: { anchor: view.posAtDOM(table) } });
      view.focus();
    });
    return h("div", { class: "cm-table-wrap" }, table);
  }
  ignoreEvent() { return true; }
}

// 编辑器是否有焦点。没焦点时光标停在哪都不算「碰到」：刚打开时光标在文档开头，不能让第一行露出标记。
const setFocused = CM.StateEffect.define();
const FOCUSED = CM.StateField.define({
  create: () => false,
  update(v, tr) {
    for (const e of tr.effects) if (e.is(setFocused)) return e.value;
    return v;
  },
});

function buildDecorations(st) {
  const tree = CM.ensureSyntaxTree(st, st.doc.length, 200) || CM.syntaxTree(st);
  const ranges = st.field(FOCUSED, false) ? st.selection.ranges : [];
  const touches = (from, to) => ranges.some((r) => r.from <= to && r.to >= from);
  const lineTouched = (pos) => { const l = st.doc.lineAt(pos); return touches(l.from, l.to); };
  const out = [];
  const hide = (from, to) => { if (to > from) out.push(CM.Decoration.replace({}).range(from, to)); };
  const widget = (from, to, w, block = false) => out.push(CM.Decoration.replace({ widget: w, block }).range(from, to));
  const mark = (from, to, attrs) => { if (to > from) out.push(CM.Decoration.mark({ attributes: attrs }).range(from, to)); };
  const lines = (from, to, cls) => {
    for (let n = st.doc.lineAt(from).number, last = st.doc.lineAt(to).number; n <= last; n++) {
      out.push(CM.Decoration.line({ class: cls }).range(st.doc.line(n).from));
    }
  };
  const charAt = (pos) => st.sliceDoc(pos, pos + 1);

  tree.iterate({
    enter(ref) {
      const name = ref.name;
      const node = ref.node;
      const parent = node.parent;
      const parentActive = parent ? touches(parent.from, parent.to) : true;
      let m;
      if ((m = /^ATXHeading(\d)$/.exec(name)) || (m = /^SetextHeading(\d)$/.exec(name))) {
        lines(ref.from, ref.to, `cm-h cm-h${m[1]}`);
        return;
      }
      switch (name) {
        case "HeaderMark":
          if (!parent || !/^ATXHeading/.test(parent.name) || lineTouched(ref.from)) return;
          if (ref.from === parent.from) hide(ref.from, charAt(ref.to) === " " ? ref.to + 1 : ref.to);
          else hide(charAt(ref.from - 1) === " " ? ref.from - 1 : ref.from, ref.to);
          return;
        case "EmphasisMark":
        case "StrikethroughMark":
          if (!parentActive) hide(ref.from, ref.to);
          return;
        case "CodeMark":
          if (parent && parent.name === "InlineCode" && !parentActive) hide(ref.from, ref.to);
          return;
        case "Strikethrough":
          mark(ref.from, ref.to, { class: "md-strike" });
          return;
        case "Link": {
          const marks = node.getChildren("LinkMark");
          const url = node.getChild("URL");
          if (marks.length < 2 || marks[0].from !== ref.from) return;
          const href = url ? st.sliceDoc(url.from, url.to) : "";
          mark(marks[0].to, marks[1].from, href ? { class: "cm-link", "data-href": href, title: `${href}（Ctrl/⌘+点击打开）` } : { class: "cm-link" });
          if (!touches(ref.from, ref.to)) { hide(ref.from, marks[0].to); hide(marks[1].from, ref.to); }
          return false;
        }
        case "URL":
          if (!parent || parent.name !== "Link") mark(ref.from, ref.to, { class: "cm-link", "data-href": st.sliceDoc(ref.from, ref.to) });
          return;
        case "Image":
          return false;
        case "WikiLink": {
          const inner = st.sliceDoc(ref.from + 2, ref.to - 2);
          const bar = inner.indexOf("|");
          const target = (bar < 0 ? inner : inner.slice(0, bar)).trim();
          const label = bar < 0 ? target : inner.slice(bar + 1).trim() || target;
          if (!STAFF_NAME_RE.test(target)) return false;
          if (!touches(ref.from, ref.to)) widget(ref.from, ref.to, new WikiWidget(target, label));
          else mark(ref.from + 2, ref.to - 2, { class: "cm-wikilink-src" });
          return false;
        }
        case "TaskMarker":
          if (!touches(ref.from, ref.to)) widget(ref.from, ref.to, new CheckboxWidget(/x/i.test(st.sliceDoc(ref.from + 1, ref.to - 1))));
          return;
        case "ListMark": {
          if (!parent || parent.name !== "ListItem") return;
          const list = parent.parent;
          if (!list || list.name !== "BulletList" || touches(ref.from, ref.to)) return;
          const task = parent.getChild("Task");
          const marker = task && task.getChild("TaskMarker");
          if (marker && !touches(marker.from, marker.to)) hide(ref.from, marker.from);
          else widget(ref.from, ref.to, new TextWidget("•", "cm-bullet"));
          return;
        }
        case "HorizontalRule":
          lines(ref.from, ref.to, "cm-hr-line");
          if (!lineTouched(ref.from)) widget(ref.from, ref.to, new TextWidget("", "cm-hr"));
          return false;
        case "Blockquote":
          lines(ref.from, ref.to, "cm-quote");
          return;
        case "QuoteMark":
          if (!lineTouched(ref.from)) hide(ref.from, charAt(ref.to) === " " ? ref.to + 1 : ref.to);
          return;
        case "FencedCode": {
          lines(ref.from, ref.to, "cm-codeblock");
          const first = st.doc.lineAt(ref.from);
          const last = st.doc.lineAt(ref.to);
          out.push(CM.Decoration.line({ class: "cm-fence" }).range(first.from));
          const marks = node.getChildren("CodeMark");
          if (last.number !== first.number && marks.length > 1) out.push(CM.Decoration.line({ class: "cm-fence" }).range(last.from));
          return false;
        }
        case "CodeBlock":
          lines(ref.from, ref.to, "cm-codeblock");
          return false;
        case "Table": {
          const from = st.doc.lineAt(ref.from).from;
          const to = st.doc.lineAt(ref.to).to;
          if (!touches(from, to)) widget(from, to, new TableWidget(st.sliceDoc(from, to)), true);
          else lines(from, to, "cm-table-src");
          return false;
        }
        case "HTMLBlock":
        case "HTMLTag":
        case "CommentBlock":
        case "Comment":
          // 原始 HTML 只按源码文本显示，从不渲染（PLAN §4.9）。
          mark(ref.from, ref.to, { class: "md-html" });
          return false;
        default:
          return;
      }
    },
  });
  return CM.Decoration.set(out, true);
}

const LIVE_DECORATIONS = CM.StateField.define({
  create: (st) => buildDecorations(st),
  update(deco, tr) {
    if (tr.docChanged || tr.selection || tr.effects.some((e) => e.is(setFocused)) ||
      CM.syntaxTree(tr.state) !== CM.syntaxTree(tr.startState)) {
      return buildDecorations(tr.state);
    }
    return deco;
  },
  provide: (f) => CM.EditorView.decorations.from(f),
});

// Ctrl/⌘+点击链接：只开 http / https，新标签页 + noopener。
const linkClicks = CM.EditorView.domEventHandlers({
  mousedown(e) {
    if (!(e.ctrlKey || e.metaKey)) return false;
    const el = e.target instanceof Element ? e.target.closest("[data-href]") : null;
    if (!el) return false;
    e.preventDefault();
    const href = el.getAttribute("data-href");
    if (isHttp(href)) window.open(href, "_blank", "noopener,noreferrer");
    else notify("只能打开 http / https 链接", "err");
    return true;
  },
});

function wrapSelection(markStr) {
  return (view) => {
    view.dispatch(view.state.changeByRange((r) => ({
      changes: [{ from: r.from, insert: markStr }, { from: r.to, insert: markStr }],
      range: CM.EditorSelection.range(r.from + markStr.length, r.to + markStr.length),
    })), { userEvent: "input.format", scrollIntoView: true });
    view.focus();
    return true;
  };
}

const EDITOR_KEYS = [
  { key: "Mod-b", run: wrapSelection("**") },
  { key: "Mod-i", run: wrapSelection("*") },
  { key: "Enter", run: CM.insertNewlineContinueMarkup },
  { key: "Backspace", run: CM.deleteMarkupBackward },
  { key: "Tab", run: CM.indentMore, shift: CM.indentLess },
  // Esc 让出焦点，回到 j / k 选员工。
  { key: "Escape", run: (view) => { view.contentDOM.blur(); return true; } },
];

// 原文的换行符：全文都是 CRLF 时按 CRLF 读写，否则按 LF（混用时 \r 作为普通字符留在行尾）。
// CM6 默认把 \r\n 统一成 \n，不设这个就做不到逐字节保真（PLAN §4.9）。
function lineSeparatorOf(text) {
  return text.includes("\r\n") && !/(^|[^\r])\n/.test(text) ? "\r\n" : "\n";
}

// 首页 CSP 的 style nonce（服务端每次响应生成，PLAN §4.9）。CodeMirror 的样式表是一个 <style>
// 元素，带上 nonce 才不被 CSP 拦下；CSP 本身不放宽。
const STYLE_NONCE = document.querySelector('meta[name="crew-style-nonce"]')?.content ?? "";

function newEditorState(doc, kind) {
  return CM.EditorState.create({
    doc: doc.buf,
    extensions: [
      CM.EditorView.cspNonce.of(STYLE_NONCE),
      CM.EditorState.lineSeparator.of(lineSeparatorOf(doc.text)),
      // 粘贴进来的换行统一成本文的换行符，不在 LF 文件里混进 CRLF（反之亦然）。
      CM.EditorView.clipboardInputFilter.of((text, st) => text.replace(/\r\n|\r|\n/g, st.lineBreak)),
      CM.history(),
      CM.drawSelection(),
      CM.highlightSpecialChars(),
      CM.EditorView.lineWrapping,
      CM.indentUnit.of("  "),
      MARKDOWN,
      HIGHLIGHT,
      CM.Prec.high(CM.keymap.of(EDITOR_KEYS)),
      CM.keymap.of([...CM.defaultKeymap, ...CM.historyKeymap]),
      FOCUSED,
      CM.EditorView.focusChangeEffect.of((_, focusing) => setFocused.of(focusing)),
      LIVE_DECORATIONS,
      CM.placeholder(kind === "profile" ? "还没有 PROFILE.md，直接输入，保存后创建。" : "当前项目还没有交接，直接输入，保存后新建。"),
      linkClicks,
      CM.EditorView.contentAttributes.of({ "aria-label": `${kind === "profile" ? "PROFILE.md" : "交接"} 编辑区`, spellcheck: "false" }),
    ],
  });
}

// 每次重绘详情都会重建 DOM：编辑器状态（内容、选区、撤销栈）存在 doc.cm 里，视图随用随建。
let activeView = null;
function destroyEditor() {
  if (activeView) { activeView.destroy(); activeView = null; }
}

function mountEditor(doc, { focus = false } = {}) {
  const host = $("editor");
  if (!host) return;
  const kind = host.dataset.kind;
  if (!doc.cm) doc.cm = newEditorState(doc, kind);
  destroyEditor();
  const view = new CM.EditorView({
    state: doc.cm,
    parent: host,
    dispatchTransactions(trs, v) {
      v.update(trs);
      doc.cm = v.state;
      if (trs.some((tr) => tr.docChanged)) {
        // sliceDoc 用的是 lineSeparator（原文的换行符），toString() 一律用 \n。
        doc.buf = v.state.sliceDoc();
        updateDirtyMarks();
      }
    },
  });
  activeView = view;
  if (focus) view.focus();
  // 状态是上次留下的：失焦前就被销毁（例如点 wikilink 切走）时，「有焦点」要清掉。
  else if (view.state.field(FOCUSED)) view.dispatch({ effects: setFocused.of(false) });
}

async function saveDoc(kind) {
  const d = state.detail;
  const doc = d.docs[kind];
  if (!isDirty(doc)) { notify("没有需要保存的修改"); return; }
  setDocMsg(null);
  try {
    await request("PUT", `${staffBase(d.name)}/docs/${kind}`, { body: { text: doc.buf }, ifMatch: doc.version });
    await reloadDoc(kind);
    notify(kind === "profile" ? "PROFILE.md 已保存" : "交接已保存");
  } catch (e) {
    if (e.conflict) conflictDialog(kind, e);
    else setDocMsg(e);
  }
}

// 重新读盘；keepBuf 为真时保留编辑中的内容（只换版本号和基准）。
async function reloadDoc(kind, { keepBuf = false } = {}) {
  const d = state.detail;
  const old = d.docs[kind];
  const fresh = await loadDoc(d.name, kind);
  if (keepBuf) fresh.buf = old.buf;
  // 编辑器里的内容和新的 buf 一样（刚保存成功，或保留修改）时沿用编辑器状态，撤销栈和光标都不丢；
  // 否则按新内容重建。
  if (old.cm && old.cm.sliceDoc() === fresh.buf && lineSeparatorOf(old.text) === lineSeparatorOf(fresh.text)) {
    fresh.cm = old.cm;
  }
  d.docs[kind] = fresh;
  await refreshInfo();
  await refreshLint({ rerender: false });
  renderDetail();
}

async function clearHandoff() {
  const d = state.detail;
  const doc = d.docs.handoff;
  const ok = await askConfirm("清空交接", "当前交接会改名为 .prev.md（可以从那里找回），之后当前项目没有交接。继续吗？", "清空", true);
  if (!ok) return;
  try {
    await request("DELETE", `${staffBase(d.name)}/docs/handoff`, { ifMatch: doc.version });
    await reloadDoc("handoff");
    notify("交接已清空（旧内容在 .prev.md）");
  } catch (e) {
    if (e.conflict) conflictDialog("handoff", e);
    else setDocMsg(e);
  }
}

// 409 冲突：文件在读取之后被 CLI 或 agent 改过。不静默覆盖，由人选择。
function conflictDialog(kind, e) {
  const name = kind === "profile" ? "PROFILE.md" : "交接";
  openDialog("文件已被别处修改", [
    h("p", {}, `${name} 在你打开之后被别处（CLI 或 agent）改过，这次保存没有写入。`),
    errorBox(e),
    h("p", { class: "muted" }, "「重新载入」会丢掉你的修改；「查看差异」可以比较后决定是否覆盖。"),
  ], [
    { label: "取消（继续编辑）", run: () => {} },
    { label: "重新载入", cls: "danger", run: async () => { await reloadDoc(kind); notify("已载入磁盘上的最新版本"); } },
    { label: "查看差异…", cls: "primary", run: async () => { await diffDialog(kind); } },
  ]);
}

async function diffDialog(kind) {
  const d = state.detail;
  const mine = d.docs[kind];
  const latest = await loadDoc(d.name, kind);
  const rows = diffLines(latest.text, mine.buf);
  const changed = rows.filter(([op]) => op !== " ").length;
  const table = h("div", { class: "diff mono" }, foldContext(rows, 3).map(([op, line]) =>
    op === "…"
      ? h("div", { class: "fold faint" }, h("span", { class: "op" }, "⋯"), line)
      : h("div", { class: op === "+" ? "add" : op === "-" ? "del" : "" }, h("span", { class: "op" }, op), line)));
  openDialog("查看差异", [
    h("p", { class: "muted" }, h("span", { class: "del-key" }, "− 磁盘上的最新版本"), "　", h("span", { class: "add-key" }, "+ 你的修改"), `　共 ${changed} 行不同`),
    table,
  ], [
    { label: "取消（继续编辑）", run: () => {} },
    { label: "放弃我的修改", cls: "danger", run: async () => { await reloadDoc(kind); } },
    {
      label: "用我的版本覆盖", cls: "primary", run: async () => {
        // 以刚读到的最新版本为基准覆盖；如果这期间又被改了，会再次 409。
        mine.version = latest.version;
        mine.text = latest.text;
        await saveDoc(kind);
      },
    },
  ], { wide: true });
}

// 只保留改动前后各 ctx 行，其余相同的行折成一行「省略 N 行」，否则改动埋在整篇文档里找不到。
function foldContext(rows, ctx) {
  const keep = rows.map(() => false);
  rows.forEach(([op], i) => {
    if (op === " ") return;
    for (let k = Math.max(0, i - ctx); k <= Math.min(rows.length - 1, i + ctx); k++) keep[k] = true;
  });
  const out = [];
  let skipped = 0;
  rows.forEach((row, i) => {
    if (keep[i]) {
      if (skipped) out.push(["…", `省略 ${skipped} 行相同内容`]);
      skipped = 0;
      out.push(row);
    } else skipped++;
  });
  if (skipped) out.push(["…", `省略 ${skipped} 行相同内容`]);
  return out;
}

function diffLines(a, b) {
  const x = a.split("\n");
  const y = b.split("\n");
  const n = x.length;
  const m = y.length;
  const dp = Array.from({ length: n + 1 }, () => new Uint32Array(m + 1));
  for (let i = n - 1; i >= 0; i--) {
    for (let j = m - 1; j >= 0; j--) {
      dp[i][j] = x[i] === y[j] ? dp[i + 1][j + 1] + 1 : Math.max(dp[i + 1][j], dp[i][j + 1]);
    }
  }
  const out = [];
  let i = 0;
  let j = 0;
  while (i < n && j < m) {
    if (x[i] === y[j]) { out.push([" ", x[i]]); i++; j++; }
    else if (dp[i + 1][j] >= dp[i][j + 1]) out.push(["-", x[i++]]);
    else out.push(["+", y[j++]]);
  }
  while (i < n) out.push(["-", x[i++]]);
  while (j < m) out.push(["+", y[j++]]);
  return out;
}

// ---- 记忆 ----
function memoryLimits() {
  const l = state.meta ? state.meta.limits : { memory_entry_chars: 300, memory_total_chars: 6000, memory_entries: 40 };
  return { entry: l.memory_entry_chars, total: l.memory_total_chars, entries: l.memory_entries };
}

// 输入框 + 字数计数；超过单条上限时计数变色并提示，是否接受仍以服务端为准。
function memoryInput(initial, onEnter) {
  const lim = memoryLimits();
  const input = h("input", { type: "text", class: "text", value: initial, placeholder: "一句话：跨任务仍成立、能改变以后做法的经验", spellcheck: "false" });
  const count = h("span", { class: "count faint" });
  const update = () => {
    const n = chars(input.value.trim());
    count.textContent = `${n} / ${lim.entry}`;
    count.classList.toggle("over", n > lim.entry);
    count.title = n > lim.entry ? `超过单条上限 ${lim.entry} 字，保存会被拒绝` : "";
  };
  input.addEventListener("input", update);
  if (onEnter) input.addEventListener("keydown", (e) => { if (e.key === "Enter" && !e.isComposing) { e.preventDefault(); onEnter(); } });
  update();
  return { input, count };
}

function renderMemory(d) {
  const lim = memoryLimits();
  const info = d.info;
  const msg = h("div", {});
  const add = async () => {
    msg.replaceChildren();
    const body = { text: text.input.value };
    if (onlyHere.checked && state.meta) body.project = state.meta.project.root;
    if (until.value) body.until = until.value;
    if (source.value.trim()) body.source = source.value.trim();
    if (pinned.checked) body.pinned = true;
    try {
      const { data } = await request("POST", `${staffBase(d.name)}/memory`, { body });
      notify(`已新增记忆 ${data.id}`);
      await refreshMemory();
    } catch (e) {
      msg.replaceChildren(errorBox(e));
    }
  };
  const text = memoryInput("", add);
  const onlyHere = h("input", { type: "checkbox" });
  const until = h("input", { type: "date", class: "text short" });
  const source = h("input", { type: "text", class: "text short", placeholder: "来源（可选）" });
  const pinned = h("input", { type: "checkbox" });
  const nearFull = info.memory_entries >= lim.entries || info.memory_chars >= lim.total;
  const form = h("div", { class: "mem-add" },
    h("div", { class: "line" }, text.input, text.count, h("button", { type: "button", class: "btn primary", onclick: add }, "添加")),
    h("div", { class: "line opts" },
      h("label", {}, onlyHere, " 只在当前项目注入"),
      h("label", {}, "到期 ", until),
      source,
      h("label", {}, pinned, " pinned")),
    h("div", { class: "faint" + (nearFull ? " over" : "") },
      `共 ${info.memory_entries} / ${lim.entries} 条，${info.memory_chars} / ${lim.total} 字`,
      nearFull ? "：已到上限，先退役旧条目再加" : ""),
    msg);
  if (d.memory.length === 0) return [form, h("p", { class: "muted" }, "没有记忆条目。")];
  return [form, h("table", {},
    h("tr", {}, h("th", {}, "id"), h("th", {}, "内容"), h("th", {}, ""), h("th", {}, "")),
    d.memory.map((e) => {
      const tags = [];
      if (e.pinned) tags.push("pinned");
      if (e.until) tags.push(`到 ${e.until}`);
      if (!e.injected) tags.push("本目录不注入");
      return h("tr", {},
        h("td", { class: "mono faint" }, e.id),
        h("td", {}, e.text,
          e.source ? h("div", { class: "faint" }, e.source) : null,
          e.project ? h("div", { class: "mono faint" }, `项目 ${e.project}`) : null),
        h("td", { class: "faint tags" }, tags.join(" · ")),
        h("td", { class: "tags" },
          h("button", { type: "button", class: "link", onclick: () => editMemory(d, e) }, "编辑"),
          " ",
          h("button", { type: "button", class: "link danger", onclick: () => retireMemory(d, e) }, "退役")));
    }))];
}

function memoryConflict(e) {
  openDialog("记忆已被别处修改", [errorBox(e), h("p", { class: "muted" }, "重新载入后再改。")], [
    { label: "重新载入", cls: "primary", run: () => refreshMemory() },
  ]);
}

function editMemory(d, entry) {
  const text = memoryInput(entry.text, null);
  openDialog(`编辑记忆 ${entry.id}`, h("div", { class: "line" }, text.input, text.count), [
    { label: "取消", run: () => {} },
    {
      label: "保存", cls: "primary", run: async (close) => {
        try {
          await request("PUT", `${staffBase(d.name)}/memory/${encodeURIComponent(entry.id)}`, { body: { text: text.input.value, base: entry.text } });
        } catch (e) {
          if (!e.conflict) throw e;
          close();
          memoryConflict(e);
          return;
        }
        notify(`已修改记忆 ${entry.id}`);
        await refreshMemory();
      },
    },
  ]);
  text.input.focus();
}

async function retireMemory(d, entry) {
  const ok = await askConfirm(`退役记忆 ${entry.id}`, `「${entry.text}」会从记忆里删掉；日志保留原文，可以在「日志」里撤销。`, "退役", true);
  if (!ok) return;
  try {
    await request("DELETE", `${staffBase(d.name)}/memory/${encodeURIComponent(entry.id)}`, { body: { base: entry.text } });
    notify(`已退役记忆 ${entry.id}`);
    await refreshMemory();
  } catch (e) {
    if (e.conflict) memoryConflict(e);
    else openDialog("退役失败", errorBox(e), [{ label: "知道了", run: () => {} }]);
  }
}

// ---- 记忆日志 ----
function renderLog(d) {
  if (d.log === null) {
    d.log = "loading";
    api(`${staffBase(d.name)}/memory/log?n=50`)
      .then((rows) => { d.log = rows; })
      .catch((e) => { d.log = { error: e }; })
      .finally(() => { if (state.detail === d && state.tab === "log") renderDetail(); });
  }
  if (d.log === "loading") return h("p", { class: "muted" }, "加载中…");
  if (d.log.error) return errorBox(d.log.error);
  if (d.log.length === 0) return h("p", { class: "muted" }, "还没有记忆变更。");
  const rows = [...d.log].reverse();
  return [
    h("p", { class: "muted" }, "最近 50 条，新的在上。撤销会生成一条新的日志记录。"),
    h("table", {},
      h("tr", {}, h("th", {}, "时间"), h("th", {}, "谁"), h("th", {}, "操作"), h("th", {}, "内容"), h("th", {}, "")),
      rows.map((r) => {
        const entry = r.after || r.before;
        return h("tr", {},
          h("td", { class: "mono faint tags" }, (r.ts || "").replace("T", " ").slice(0, 19)),
          h("td", { class: "mono" }, r.by),
          h("td", { class: "mono tags" }, r.action, " ", h("span", { class: "faint" }, r.id)),
          h("td", {}, entry ? entry.text : "", r.undo_of ? h("div", { class: "faint mono" }, `撤销 ${r.undo_of}`) : null),
          h("td", { class: "tags" }, r.undone
            ? h("span", { class: "faint" }, "已撤销")
            : h("button", { type: "button", class: "link", onclick: () => undoOp(d, r) }, "撤销")));
      })),
  ];
}

async function undoOp(d, r) {
  const ok = await askConfirm("撤销这次修改", `撤销 ${r.action} ${r.id}（${r.op}）？`, "撤销", true);
  if (!ok) return;
  try {
    await request("POST", `${staffBase(d.name)}/memory/undo`, { body: { op: r.op } });
    notify(`已撤销 ${r.op}`);
    await refreshMemory();
  } catch (e) {
    openDialog("撤销失败", errorBox(e), [{ label: "知道了", run: () => {} }]);
  }
}

// ---- lint ----
// lint 只是验证，不占常驻位置：员工有问题时在详情页顶部出一条警告，顶栏徽章也只在有问题时出现。
function renderLintWarn(own) {
  if (!own.length) return null;
  return h("div", { class: "lint-warn", "aria-label": "lint 问题" },
    h("div", { class: "lint-warn-head" }, `▲ 这个员工有 ${own.length} 个 lint 问题`),
    own.map((f) => h("div", { class: "finding" },
      h("div", { class: "mono" }, f.path), h("div", {}, f.message), h("div", { class: "hint" }, `提示：${f.hint}`))));
}

function renderLintBadge() {
  const b = $("lint-badge");
  if (state.lintError) {
    b.hidden = false;
    b.className = "st b";
    b.textContent = "lint ?";
    b.title = `lint 读取失败：${state.lintError.message}${state.lintError.hint ? `；提示：${state.lintError.hint}` : ""}`;
    return;
  }
  const n = state.lint.length;
  b.hidden = n === 0;
  b.className = "st b";
  b.textContent = `▲ lint ${n}`;
  b.title = n ? "lint 问题：点开查看全部" : "";
}

// 问题路径相对 CREW_HOME，例如 staff/fe-dev/profile.toml；只有当前项目可见的员工才可点过去。
function lintStaffName(path) {
  const m = /^staff\/([^/]+)\//.exec(path);
  if (!m) return null;
  const name = m[1];
  return state.staff.some((s) => s.name === name) ? name : null;
}

function openLintDialog() {
  if (state.lintError) {
    openDialog("lint 读取失败", errorBox(state.lintError), [{ label: "知道了", run: () => {} }]);
    return;
  }
  const findings = state.lint;
  if (!findings.length) return;
  let dlg;
  const content = h("div", { class: "lint-list" },
    h("p", { class: "muted" }, `共 ${findings.length} 个问题，包括不属于任何员工的文件（如 config.toml）。`),
    findings.map((f) => {
      const name = lintStaffName(f.path);
      return h("div", { class: "finding" },
        h("div", { class: "lint-head" },
          h("div", { class: "mono" }, f.path),
          name ? h("button", { type: "button", class: "link", onclick: () => { dlg.close(); select(name); } }, `打开 ${name}`) : null),
        h("div", {}, f.message),
        h("div", { class: "hint" }, `提示：${f.hint}`));
    }));
  dlg = openDialog(`lint 问题 ${findings.length}`, content, [{ label: "关闭", run: () => {} }], { wide: true });
}

// ---- 招聘 / 编辑 profile / 归档 ----
const lines = (s) => s.split("\n").map((x) => x.trim()).filter(Boolean);
const orNull = (s) => (s.trim() ? s.trim() : null);

function field(label, control, help) {
  return h("label", { class: "field" }, h("span", { class: "lbl" }, label), control, help ? h("span", { class: "help faint" }, help) : null);
}

// 招聘与编辑共用的字段；name / agent 只在招聘时出现。
function profileFields(init, { hire }) {
  const names = state.staff.map((s) => s.name);
  const list = h("datalist", { id: "staff-names" }, names.map((n) => h("option", { value: n })));
  const f = {
    name: h("input", { type: "text", class: "text mono", placeholder: "fe-dev", spellcheck: "false", value: init.name || "" }),
    agent: h("select", { class: "text" }, (state.meta ? state.meta.agents : ["pi", "claude", "codex"]).map((a) => h("option", { value: a }, a))),
    title: h("input", { type: "text", class: "text", value: init.title || "" }),
    scope: h("select", { class: "text" }, h("option", { value: "global" }, "global（所有项目）"), h("option", { value: "project" }, "project（只在列出的项目）")),
    projects: h("textarea", { class: "text mono", rows: 2, spellcheck: "false", placeholder: state.meta ? state.meta.project.root : "/home/u/app" }),
    model: h("input", { type: "text", class: "text mono", spellcheck: "false", value: init.model || "" }),
    reviews_to: h("input", { type: "text", class: "text mono", list: "staff-names", spellcheck: "false", value: init.reviews_to || "" }),
    skills: h("textarea", { class: "text mono", rows: 2, spellcheck: "false" }),
    mcp: h("textarea", { class: "text mono", rows: 2, spellcheck: "false" }),
    args: h("textarea", { class: "text mono", rows: 2, spellcheck: "false" }),
  };
  f.scope.value = init.scope || "global";
  f.projects.value = (init.projects || []).join("\n");
  f.skills.value = (init.skills || []).join("\n");
  f.mcp.value = (init.mcp || []).join("\n");
  f.args.value = (init.args || []).join("\n");
  const content = h("div", { class: "form" },
    list,
    hire ? field("员工名", f.name, "小写字母、数字、- 和 _") : null,
    hire ? field("agent", f.agent) : null,
    field("头衔", f.title),
    field("scope", f.scope),
    field("projects", f.projects, "每行一个绝对路径；scope = project 时必填"),
    field("model", f.model, "留空用 agent 默认模型"),
    field("reviews_to", f.reviews_to, "评审线：现有员工名，可留空"),
    field("skills", f.skills, "每行一个 skill 名或绝对路径"),
    field("mcp", f.mcp, "每行一个名字，在员工 mcp.toml 或 config.toml 的 [mcp.*] 里定义；员工 mcp.toml 里的会自动加载，不必列出"),
    field("args", f.args, "每行一个额外参数；不能含 --model 等适配层参数"));
  const values = () => ({
    title: f.title.value.trim(),
    model: orNull(f.model.value),
    scope: f.scope.value,
    projects: lines(f.projects.value),
    reviews_to: orNull(f.reviews_to.value),
    skills: lines(f.skills.value),
    mcp: lines(f.mcp.value),
    args: lines(f.args.value),
  });
  return { f, content, values };
}

function openHire() {
  const { f, content, values } = profileFields({}, { hire: true });
  openDialog("招聘新员工", content, [
    { label: "取消", run: () => {} },
    {
      label: "招聘", cls: "primary", run: async () => {
        const body = { name: f.name.value.trim(), agent: f.agent.value, ...values() };
        const { data } = await request("POST", "/api/staff", { body });
        await Promise.all([refreshStaff(), refreshLint()]);
        if (state.staff.some((s) => s.name === data.name)) {
          notify(`已招聘 ${data.name}`);
          select(data.name);
        } else {
          notify(`已招聘 ${data.name}，但它在当前项目不可用（scope = project）`);
        }
      },
    },
  ]);
  f.name.focus();
}

function openProfileEdit() {
  const d = state.detail;
  const etag = d.etag;
  const { f, content, values } = profileFields(d.info, { hire: false });
  openDialog(`编辑 ${d.name} 的 profile.toml`, [
    h("p", { class: "muted" }, `agent = ${d.info.agent}（不可改）。保存会重写整个 profile.toml，手写的注释不保留。`),
    content,
  ], [
    { label: "取消", run: () => {} },
    {
      label: "保存", cls: "primary", run: async (close) => {
        try {
          await request("PUT", staffBase(d.name), { body: values(), ifMatch: etag });
        } catch (e) {
          if (!e.conflict) throw e;
          close();
          openDialog("文件已被别处修改", [errorBox(e), h("p", { class: "muted" }, "profile.toml 在你打开表单之后被改过。重新载入后再编辑。")], [
            { label: "重新载入", cls: "primary", run: () => select(d.name, { force: true }) },
          ]);
          return;
        }
        notify("profile.toml 已保存");
        await Promise.all([refreshStaff(), refreshLint()]);
        await select(d.name, { force: true });
      },
    },
  ]);
  f.title.focus();
}

function openArchive() {
  const d = state.detail;
  const input = h("input", { type: "text", class: "text mono", spellcheck: "false", autocomplete: "off", placeholder: d.name });
  const dlg = openDialog(`归档员工 ${d.name}`, [
    h("p", {}, "整个员工目录（档案、记忆、日志、交接）会移到 ", h("span", { class: "mono" }, "$CREW_HOME/archive/staff/"), "，不删除任何文件；之后 crew staff 和 crew lint 不再列出它。有在岗实例时会被拒绝。"),
    field(`输入员工名 ${d.name} 确认`, input),
  ], [
    { label: "取消", run: () => {} },
    {
      label: "归档", cls: "danger", run: async () => {
        if (!confirmDiscard()) return false;
        const { data } = await request("DELETE", staffBase(d.name), { body: { confirm: input.value.trim() } });
        notify(`已归档到 ${data.archived_to}`);
        state.detail = null;
        state.selected = null;
        await Promise.all([refreshStaff(), refreshLint()]);
        if (state.staff.length) select(state.staff[0].name);
        else { history.replaceState(null, "", "#"); renderDetail(); }
      },
    },
  ]);
  const archiveBtn = dlg.querySelector(".dlg-actions .danger");
  const sync = () => { archiveBtn.disabled = input.value.trim() !== d.name; };
  input.addEventListener("input", sync);
  sync();
  input.focus();
}

// ---- 快捷键帮助 ----
const SHORTCUTS = [
  ["j / k", "下一个 / 上一个员工"],
  ["/", "搜索员工（Enter 选第一个，Esc 退出）"],
  ["?", "打开本帮助"],
  ["Ctrl/⌘ + S", "保存档案 / 交接"],
  ["Ctrl/⌘ + B / I", "编辑区：加粗 / 斜体"],
  ["Ctrl/⌘ + Z / Shift + Z", "编辑区：撤销 / 重做"],
  ["Ctrl/⌘ + 点击", "实时预览：打开链接（只开 http / https）"],
  ["Tab / Shift + Tab", "编辑区：缩进 / 取消缩进（可多行）"],
  ["Esc", "编辑区：退出编辑区（之后可用 j / k）"],
  ["Enter", "编辑区：列表项自动续行；空项回车结束列表"],
  ["Esc", "关闭弹层"],
];
function openHelp() {
  openDialog("快捷键", [
    h("table", {}, SHORTCUTS.map(([k, v]) =>
      h("tr", {}, h("td", { class: "mono tags" }, k.split(" ").map((part) => (/^[+/]$/.test(part) ? ` ${part} ` : h("kbd", {}, part)))), h("td", {}, v)))),
    h("p", { class: "muted" }, "顶栏的 ▲ lint N 只在有 lint 问题时出现，点开列出全部问题；员工的问题同时显示在他的详情页顶部。"),
  ], [
    { label: "关闭", run: () => {} },
  ]);
}

// ---- Skill 页（PLAN §4.13）----
// 每个安装目录能做什么全由服务端给的 status 决定（数据来自 /api/skills，字段与
// `crew skills status --json` 相同）；这里只翻译标签、发请求、显示 hint，不自己判断目录状态。
const SKILL_STATUS = {
  missing: ["未装", "i"],
  duplicate: ["别处已有同名", "i"],
  current: ["已装最新", "d"],
  outdated: ["可升级", "b"],
  newer: ["已安装更新的版本", "i"],
  modified: ["被改过", "b"],
  foreign: ["被其他来源占用", "b"],
};
const SKILL_VIA = { path: "PATH", dir: "目录" };
const SKILL_ACTION = {
  installed: "已安装", upgraded: "已升级", unchanged: "已是最新",
  skipped: "跳过", refused: "被拒绝", removed: "已卸载", absent: "没有安装",
};
// missing / outdated 才能装；current / outdated / newer 说明目录带 crew 标记且没被改过，可以卸。
const INSTALLABLE = new Set(["missing", "outdated"]);
const UNINSTALLABLE = new Set(["current", "outdated", "newer"]);

function skillTargets() {
  const skills = (state.skills && state.skills.skills) || [];
  return skills.flatMap((skill) => skill.targets.map((target) => ({ skill, target })));
}

function updateSkillsDot() {
  const outdated = skillTargets().some(({ target }) => target.status === "outdated");
  $("skills-dot").hidden = !outdated;
}

async function loadSkills() {
  try {
    state.skills = await api("/api/skills");
    state.skillsError = null;
  } catch (e) {
    state.skillsError = e;
  }
  updateSkillsDot();
  if (state.view === "skills") renderSkills();
}

function skillHostNote(host) {
  const home = h("span", { class: "mono" }, host.home);
  const hint = host.os === "windows"
    ? "WSL 里的 agent 要用 WSL 里装的 crew 安装：在桌面外壳的托盘菜单里切换到「WSL」后再装一次。"
    : host.label.startsWith("WSL")
      ? "Windows 上的 agent 要用原生 Windows 版 crew 安装：在桌面外壳的托盘菜单里切换到「本机」后再装一次。"
      : null;
  return ["这里的安装只作用于 ", h("b", {}, host.label), "（", home, "）里的 claude、codex、pi。", hint];
}

function skillRow(skill, target) {
  const [label, cls] = SKILL_STATUS[target.status] || [target.status, "i"];
  const acts = [];
  if (INSTALLABLE.has(target.status)) {
    acts.push(h("button", {
      type: "button", class: "btn primary",
      onclick: () => installSkill(skill, target),
    }, target.status === "outdated" ? "升级" : "安装"));
  }
  if (UNINSTALLABLE.has(target.status)) {
    acts.push(h("button", {
      type: "button", class: "btn danger",
      onclick: () => uninstallSkill(skill, target),
    }, "卸载"));
  }
  return h("div", { class: "skill-row" },
    h("span", { class: "spath" }, target.path),
    h("span", { class: "sagents" }, target.agents.join("、")),
    h("span", { class: "st " + cls }, label),
    acts.length ? h("span", { class: "acts" }, acts) : null,
    target.hint ? h("span", { class: "hint" }, target.hint) : null,
  );
}

function skillCard(skill) {
  return h("div", { class: "skill-card" },
    h("div", { class: "card-head" },
      h("h2", {}, skill.name),
      h("span", { class: "count faint" }, `自带版本 ${skill.version}`)),
    skill.targets.map((target) => skillRow(skill, target)),
  );
}

// 主按钮置灰的原因。只看服务端给的 status / detected（PLAN §4.13），不自己判断目录状态。
function skillDisabledReason(rows, report) {
  if (rows.length === 0) return "crew 没有自带 skill。";
  const pending = rows.filter(({ target }) => INSTALLABLE.has(target.status));
  // 一键安装只装「读这个目录的 agent 至少有一个被检测到」的目标。
  if (pending.some(({ target }) => target.detected)) return "";
  if (!report.agents.some((a) => a.detected)) {
    return "没有检测到 pi、claude、codex，所以没有可安装的目标。";
  }
  if (pending.length) {
    // 有未装 / 可升级的目录，但读它们的 agent 都没检测到：一键安装没目标，行内按钮仍能装。
    const agents = [...new Set(pending.flatMap(({ target }) => target.agents))];
    return `有未装或可升级的目录（读它的是 ${agents.join("、")}），但这些 agent 都没检测到，所以「一键安装」没有目标；可以用那一行的「安装」按钮单独装。`;
  }
  const seen = [...new Set(rows.map(({ target }) => target.status))];
  return `没有可安装的目标：${seen.map((s) => (SKILL_STATUS[s] || [s])[0]).join("、")}。`;
}

function renderSkills() {
  destroyEditor();
  const main = $("main");
  main.replaceChildren();
  if (state.skillsError) {
    main.append(h("div", { class: "body" }, errorBox(state.skillsError)));
    return;
  }
  if (!state.skills) {
    main.append(h("div", { class: "empty muted" }, "加载中…"));
    return;
  }
  const report = state.skills;
  const rows = skillTargets();
  const reason = skillDisabledReason(rows, report);
  const canInstall = reason === "";
  const agents = report.agents.map((a) => h("span", { class: "st " + (a.detected ? "d" : "i") },
    `${a.name} ${a.detected ? "✓" : "—"}${a.via ? `（${SKILL_VIA[a.via] || a.via}）` : ""}`));
  main.append(h("div", { class: "head" },
    h("div", { class: "title-row" },
      h("h1", {}, "Skill"),
      h("div", { class: "actions" },
        h("button", {
          type: "button", class: "btn primary", disabled: !canInstall, title: canInstall ? "" : reason,
          onclick: (ev) => installAllSkills(ev),
        }, "一键安装到检测到的 agent"))),
    h("div", { class: "meta" }, h("span", { class: "muted" }, "检测到的 agent"), agents)));
  const body = h("div", { class: "body" },
    h("p", { class: "skill-note" }, skillHostNote(report.host)),
    report.skills.map((skill) => skillCard(skill)));
  if (!canInstall) body.append(h("p", { class: "muted" }, reason));
  main.append(body);
}

function notifySkillResults(results) {
  // 一次操作可能落多个目录；只有多个时前面才加路径，否则和 error 里的路径重复。
  const label = (r) => (results.length > 1 ? `${r.path}：` : "");
  const refused = results.filter((r) => r.error);
  if (refused.length) {
    notify(refused.map((r) => `${label(r)}${r.error}${r.hint ? `（提示：${r.hint}）` : ""}`).join("；"), "err");
    return;
  }
  notify(results.map((r) => `${label(r)}${SKILL_ACTION[r.action] || r.action}`).join("；"));
}

// 用返回的 results 就地更新表格（PLAN §4.13），不再请求一次状态。
function applySkillResults(results) {
  for (const r of results) {
    const match = skillTargets().find(({ skill, target }) => skill.name === r.skill && target.path === r.path);
    if (!match) continue;
    match.target.status = r.status;
    match.target.hint = r.hint || null;
  }
  notifySkillResults(results);
  updateSkillsDot();
  if (state.view === "skills") renderSkills();
}

function skillErrorToast(e) {
  notify(`${e.message}${e.hint ? `。提示：${e.hint}` : ""}`, "err");
}

// agents = null 表示「检测到的 / 所有带 crew 标记的」，由服务端决定（PLAN §4.13）。
async function skillsPost(path, agents) {
  const body = agents ? { agents } : {};
  const { data } = await request("POST", path, { body });
  applySkillResults(data.results);
}

async function installSkill(skill, target) {
  try {
    await skillsPost("/api/skills/install", target.agents);
  } catch (e) {
    skillErrorToast(e);
  }
}

async function installAllSkills(ev) {
  ev.currentTarget.disabled = true;
  try {
    await skillsPost("/api/skills/install", null);
  } catch (e) {
    skillErrorToast(e);
  } finally {
    if (ev.currentTarget.isConnected) ev.currentTarget.disabled = false;
  }
}

// 安装不二次确认；卸载要确认，并写清要删除的绝对路径（PLAN §4.13）。
async function uninstallSkill(skill, target) {
  const ok = await askConfirm(`卸载 ${skill.name}`, `会删掉这个目录（连同里面的文件）：${target.path}`, "卸载", true);
  if (!ok) return;
  try {
    await skillsPost("/api/skills/uninstall", target.agents);
  } catch (e) {
    skillErrorToast(e);
  }
}

function openSkills() {
  if (!confirmDiscard()) {
    if (state.selected) history.replaceState(null, "", `#staff/${state.selected}`);
    return;
  }
  state.view = "skills";
  state.selected = null;
  if (location.hash !== "#skills") history.replaceState(null, "", "#skills");
  renderStaff();
  renderInstances();
  renderSkills();
  loadSkills();
}

// ---- 启动 ----
function routeHash() {
  if (location.hash === "#skills") { openSkills(); return; }
  const m = /^#staff\/([a-z0-9_-]+)$/.exec(location.hash);
  if (m) select(m[1]);
}

async function boot() {
  let saved = null;
  try { saved = localStorage.getItem(THEME_KEY); } catch (_) { /* 隐私模式 */ }
  applyTheme(saved === "light" || saved === "dark" ? saved : null);
  $("theme").addEventListener("click", toggleTheme);
  $("help").addEventListener("click", openHelp);
  $("hire").addEventListener("click", openHire);
  $("skills").addEventListener("click", () => {
    // 已经在 Skill 页时 hash 不会变，直接重读一次状态。
    if (location.hash === "#skills") openSkills();
    else location.hash = "#skills";
  });
  $("search").addEventListener("input", renderStaff);
  $("toast-close").addEventListener("click", hideToast);
  $("lint-badge").addEventListener("click", openLintDialog);
  window.addEventListener("hashchange", routeHash);
  window.addEventListener("beforeunload", (e) => {
    if (dirtyKinds().length) { e.preventDefault(); e.returnValue = ""; }
  });
  document.addEventListener("keydown", (e) => {
    if (document.querySelector("dialog[open]")) return;
    // Skill 页没有员工详情，j / k / / 这些员工快捷键不适用。
    if (state.view === "skills") return;
    const mod = e.ctrlKey || e.metaKey;
    const onDoc = DOC_KINDS.includes(state.tab) && state.detail && state.detail.docs && state.detail.docs[state.tab];
    if (mod && !e.altKey && onDoc && (e.key === "s" || e.key === "S")) { e.preventDefault(); saveDoc(state.tab); return; }
    if (mod || e.altKey) return;
    const t = e.target;
    // 编辑区（CodeMirror 是 contenteditable）里的按键不触发 j / k / / / ?。
    if (t instanceof HTMLElement && t.isContentEditable) return;
    if (t instanceof HTMLInputElement || t instanceof HTMLTextAreaElement || t instanceof HTMLSelectElement) {
      if (t.id === "search") {
        if (e.key === "Escape") t.blur();
        if (e.key === "Enter") { const first = visibleStaff()[0]; if (first) select(first.name); t.blur(); }
      }
      return;
    }
    if (e.key === "/") { e.preventDefault(); $("search").focus(); }
    else if (e.key === "j") moveSelection(1);
    else if (e.key === "k") moveSelection(-1);
    else if (e.key === "?") openHelp();
  });

  try { state.meta = await api("/api/meta"); } catch (_) { /* 用内置默认限额 */ }
  try {
    await refreshStaff();
  } catch (e) {
    showBanner(`读取员工失败：${e.message}${e.hint ? "。提示：" + e.hint : ""}`);
    renderStaff();
  }
  pollInstances();
  setInterval(pollInstances, 3000);
  refreshLint();
  loadSkills();
  const m = /^#staff\/([a-z0-9_-]+)$/.exec(location.hash);
  if (m) select(m[1]);
  else if (location.hash === "#skills") openSkills();
  else if (state.staff.length) select(state.staff[0].name);
}

boot();
