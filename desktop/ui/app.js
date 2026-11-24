// Local chooser page. Only this page may call the shell's commands
// (capabilities/main.json); the crew serve page has no IPC access.
"use strict";

const invoke = window.__TAURI__.core.invoke;
const $ = (id) => document.getElementById(id);
let state = null;

function locKey(loc) {
  return loc.kind === "wsl" ? "wsl:" + loc.distro : "native";
}

function spotFor(loc) {
  const c = state.config;
  if (loc.kind === "wsl") {
    return c.wsl[loc.distro] || { exe: "", workdir: "~" };
  }
  const n = c.native || { exe: "", workdir: "" };
  return { exe: n.exe, workdir: n.workdir || state.home };
}

function locations() {
  const list = [{ kind: "native" }];
  for (const d of state.distros) list.push({ kind: "wsl", distro: d });
  return list;
}

function selected() {
  const el = document.querySelector("input[name=loc]:checked");
  return el ? JSON.parse(el.value) : null;
}

function fill(loc) {
  const spot = spotFor(loc);
  $("crew").value = spot.exe || "";
  $("workdir").value = spot.workdir || "";
  const nativeWin = loc.kind === "native" && state.windows;
  $("crew").placeholder = nativeWin
    ? "C:\\Users\\你\\crew-rs\\target\\release\\crew.exe"
    : "/home/你/crew-rs/target/debug/crew";
  $("workdir").placeholder = nativeWin ? "C:\\Users\\你" : loc.kind === "wsl" ? "~" : "/home/你";
  $("wsl-note").hidden = loc.kind !== "wsl";
  $("win-note").hidden = !nativeWin;
}

function showError(p) {
  if (!p) {
    $("error").hidden = true;
    return;
  }
  $("error-message").textContent = p.message;
  $("error-hint").textContent = p.hint;
  const pre = $("error-stderr");
  pre.textContent = (p.stderr || []).join("\n");
  pre.hidden = !(p.stderr && p.stderr.length);
  $("error").hidden = false;
}

function render() {
  const box = $("locations");
  box.textContent = "";
  const list = locations();
  const last = state.config.last;
  const want = last ? locKey(last) : locKey(list[0]);
  for (const loc of list) {
    const row = document.createElement("label");
    row.className = "loc";
    const input = document.createElement("input");
    input.type = "radio";
    input.name = "loc";
    input.value = JSON.stringify(loc);
    input.checked = locKey(loc) === want;
    input.addEventListener("change", () => fill(loc));
    const text = document.createElement("span");
    text.textContent = loc.kind === "wsl" ? "WSL：" + loc.distro : "本机";
    row.append(input, text);
    box.append(row);
  }
  if (!selected()) box.querySelector("input").checked = true;
  fill(selected());
}

async function start() {
  const loc = selected();
  if (!loc) return;
  showError(null);
  $("busy").hidden = false;
  $("go").disabled = true;
  try {
    // On success the shell navigates this window to crew serve.
    await invoke("start", { location: loc, crew: $("crew").value, workdir: $("workdir").value });
  } catch (p) {
    showError(typeof p === "string" ? { message: p, hint: "关闭窗口后重新打开", stderr: [] } : p);
    $("busy").hidden = true;
    $("go").disabled = false;
  }
}

async function main() {
  try {
    state = await invoke("get_state");
  } catch (p) {
    showError(typeof p === "string" ? { message: p, hint: "关闭窗口后重新打开", stderr: [] } : p);
    return;
  }
  $("config-path").textContent = state.config_path;
  render();
  showError(state.error);
  $("form").addEventListener("submit", (e) => {
    e.preventDefault();
    start();
  });
  const choose = new URLSearchParams(location.search).has("choose");
  const last = state.config.last;
  const ready = last && locations().some((l) => locKey(l) === locKey(last));
  if (!choose && !state.error && ready) start();
}

main();
