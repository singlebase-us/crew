// crew serve 只读 demo 的前端。数据全部来自 /api/*；所有数据都用 textContent 插入，不拼 HTML。
"use strict";

const state = {
  staff: [],          // /api/staff
  instances: null,    // /api/instances 的 terminals；null = 还没拿到
  instError: null,
  lint: [],           // /api/lint
  selected: null,     // 员工名
  tab: "profile",
  detail: null,       // { name, info, memory, profile, handoff }
};

const $ = (id) => document.getElementById(id);

function h(tag, attrs, ...children) {
  const el = document.createElement(tag);
  for (const [k, v] of Object.entries(attrs || {})) {
    if (v === undefined || v === null || v === false) continue;
    if (k === "class") el.className = v;
    else if (k.startsWith("on")) el.addEventListener(k.slice(2), v);
    else el.setAttribute(k, v === true ? "" : String(v));
  }
  for (const c of children.flat()) {
    if (c === null || c === undefined || c === false) continue;
    el.append(c instanceof Node ? c : document.createTextNode(String(c)));
  }
  return el;
}

class HttpError extends Error {
  constructor(status, body) {
    super((body && body.error) || `HTTP ${status}`);
    this.status = status;
    this.hint = body && body.hint;
  }
}

async function api(path, as = "json") {
  const res = await fetch(path, { credentials: "same-origin", cache: "no-store" });
  if (!res.ok) {
    let body = null;
    try { body = await res.json(); } catch (_) { /* 非 JSON 错误体 */ }
    if (res.status === 401) showBanner("token 无效或已过期：请用 crew serve 打印的完整地址重新打开页面。");
    throw new HttpError(res.status, body);
  }
  return as === "json" ? res.json() : res.text();
}

// 404 表示「没有这个文件」，不是错误。
async function optionalText(path) {
  try { return await api(path, "text"); }
  catch (e) { if (e.status === 404) return null; throw e; }
}

function showBanner(text) {
  const b = $("banner");
  b.textContent = text;
  b.hidden = false;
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
  for (const t of list) {
    const [glyph, cls] = STATUS[t.status] || ["·", "i"];
    const owner = staffOfInstance(t);
    box.append(h("div", {
      class: "row" + (owner && owner === state.selected ? " sel" : ""),
      title: [t.address, t.agent, t.cwd].filter(Boolean).join(" · "),
      onclick: () => owner && select(owner),
    },
      h("span", { class: `st ${cls}` }, glyph),
      h("span", { class: "mono name" }, t.name || t.address || "?"),
      h("span", { class: `r st ${cls}` }, t.status || t.state || ""),
    ));
  }
}

async function pollInstances() {
  try {
    const reply = await api("/api/instances");
    state.instances = reply.terminals || [];
    state.instError = null;
  } catch (e) {
    state.instError = e.status ? e.message : "连接 crew serve 失败（服务可能已退出）";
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
    box.append(h("div", { class: "note" }, "当前项目没有可用的员工。"));
    return;
  }
  for (const s of list) {
    box.append(h("div", {
      class: "row" + (s.name === state.selected ? " sel" : ""),
      "data-name": s.name,
      onclick: () => select(s.name),
    },
      h("span", { class: "mono name" }, s.name),
      h("span", { class: "r faint" }, s.title || ""),
    ));
  }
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

// ---- 详情 ----
async function select(name) {
  if (state.selected === name && state.detail) return;
  state.selected = name;
  state.detail = null;
  renderStaff();
  renderInstances();
  renderDetail();
  const base = `/api/staff/${encodeURIComponent(name)}`;
  try {
    const [info, memory, profile] = await Promise.all([
      api(base), api(`${base}/memory`), optionalText(`${base}/profile`),
    ]);
    // 详情里已有 handoff 标志；没有交接时不去请求，免得控制台里堆 404。
    const handoff = info.handoff ? await optionalText(`${base}/handoff`) : null;
    if (state.selected !== name) return;
    state.detail = { name, info, memory, profile, handoff };
  } catch (e) {
    if (state.selected !== name) return;
    state.detail = { name, error: e };
  }
  renderDetail();
}

function lintFor(name) {
  const prefix = `staff/${name}/`;
  return state.lint.filter((f) => f.path.startsWith(prefix));
}

function renderDetail() {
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
    main.append(h("div", { class: "body" },
      h("div", { class: "finding" }, d.error.message, d.error.hint ? h("div", { class: "hint" }, `提示：${d.error.hint}`) : null)));
    return;
  }
  const info = d.info;
  const own = lintFor(d.name);
  const meta = [
    h("span", { class: "mono muted" }, info.agent),
    info.model ? h("span", { class: "mono muted" }, info.model) : null,
    info.reviews_to ? h("span", { class: "muted" }, "评审线 ", h("span", { class: "mono" }, info.reviews_to)) : null,
    info.skills.length ? h("span", { class: "muted" }, "skill ", h("span", { class: "mono" }, info.skills.join(", "))) : null,
    h("span", { class: "muted" }, "scope ", h("span", { class: "mono" }, info.scope)),
    h("span", { class: "muted" }, `记忆 ${info.memory_entries} 条 / ${info.memory_chars} 字`),
  ];
  const tabs = [
    ["profile", "档案"],
    ["memory", `记忆 ${d.memory.length}`],
    ["handoff", info.handoff ? "交接" : "交接（无）"],
    ["lint", `lint ${own.length}`],
  ];
  main.append(h("div", { class: "head" },
    h("h1", {}, `${info.name} · ${info.title}`),
    h("div", { class: "meta" }, meta),
    h("div", { class: "tabs", role: "tablist" }, tabs.map(([key, label]) =>
      h("button", { type: "button", role: "tab", class: state.tab === key ? "on" : "", "aria-selected": state.tab === key ? "true" : "false", onclick: () => { state.tab = key; renderDetail(); } }, label))),
  ));
  main.append(h("div", { class: "body" }, renderTab(d, own)));
}

function renderTab(d, own) {
  switch (state.tab) {
    case "memory": return renderMemory(d.memory);
    case "handoff":
      return d.handoff === null
        ? h("p", { class: "muted" }, "当前项目没有交接。")
        : [h("h2", {}, `交接（${d.info.handoff_file}）`), h("pre", { class: "doc" }, d.handoff)];
    case "lint": return renderLint(own);
    default:
      return d.profile === null
        ? h("p", { class: "muted" }, "没有 PROFILE.md。")
        : h("pre", { class: "doc" }, d.profile);
  }
}

function renderMemory(rows) {
  if (rows.length === 0) return h("p", { class: "muted" }, "没有记忆条目。");
  return h("table", {},
    h("tr", {}, h("th", {}, "id"), h("th", {}, "内容"), h("th", {}, "")),
    rows.map((e) => {
      const tags = [];
      if (e.pinned) tags.push("pinned");
      if (e.until) tags.push(`到 ${e.until}`);
      if (!e.injected) tags.push("本目录不注入");
      return h("tr", {},
        h("td", { class: "mono faint" }, e.id),
        h("td", {}, e.text,
          e.source ? h("div", { class: "faint" }, e.source) : null,
          e.project ? h("div", { class: "mono faint" }, `项目 ${e.project}`) : null),
        h("td", { class: "faint tags" }, tags.join(" · ")));
    }));
}

function renderLint(own) {
  const others = state.lint.length - own.length;
  const items = own.map((f) => h("div", { class: "finding" },
    h("div", { class: "mono" }, f.path), h("div", {}, f.message), h("div", { class: "hint" }, `提示：${f.hint}`)));
  return [
    own.length ? items : h("p", { class: "muted" }, h("span", { class: "st d" }, "✓"), " 这个员工没有 lint 问题。"),
    others > 0 ? h("p", { class: "muted" }, `其他文件还有 ${others} 个问题：用 crew lint 查看全部。`) : null,
  ];
}

function renderLintBadge() {
  const b = $("lint-badge");
  const n = state.lint.length;
  b.className = `st ${n ? "b" : "d"}`;
  b.textContent = n ? `▲ lint ${n}` : "✓ lint";
}

// ---- 启动 ----
async function boot() {
  let saved = null;
  try { saved = localStorage.getItem(THEME_KEY); } catch (_) { /* 隐私模式 */ }
  applyTheme(saved === "light" || saved === "dark" ? saved : null);
  $("theme").addEventListener("click", toggleTheme);
  $("search").addEventListener("input", renderStaff);
  $("lint-badge").addEventListener("click", () => { state.tab = "lint"; renderDetail(); });
  document.addEventListener("keydown", (e) => {
    if (e.ctrlKey || e.metaKey || e.altKey) return;
    const typing = e.target instanceof HTMLInputElement;
    if (typing) {
      if (e.key === "Escape") e.target.blur();
      if (e.key === "Enter") { const first = visibleStaff()[0]; if (first) select(first.name); e.target.blur(); }
      return;
    }
    if (e.key === "/") { e.preventDefault(); $("search").focus(); }
    else if (e.key === "j") moveSelection(1);
    else if (e.key === "k") moveSelection(-1);
  });

  try {
    state.staff = await api("/api/staff");
  } catch (e) {
    showBanner(`读取员工失败：${e.message}${e.hint ? "。提示：" + e.hint : ""}`);
  }
  renderStaff();
  pollInstances();
  setInterval(pollInstances, 3000);
  try {
    state.lint = await api("/api/lint");
    renderLintBadge();
  } catch (e) {
    $("lint-badge").textContent = "lint ?";
  }
  if (state.staff.length) select(state.staff[0].name);
}

boot();
