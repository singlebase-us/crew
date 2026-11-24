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
  const s = (loc.kind === "wsl" ? c.wsl[loc.distro] : c.native) || {};
  return { exe: s.exe || "", pinned: !!s.pinned, found: s.found || "", workdir: s.workdir || "" };
}

function locName(loc) {
  return loc.kind === "wsl" ? "WSL：" + loc.distro : "本机";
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

// The crew field only shows a pinned path; empty means 「自动」 (PLAN §4.12).
function fill(loc) {
  const spot = spotFor(loc);
  $("crew").value = spot.pinned ? spot.exe : "";
  $("workdir").value = spot.workdir;
  const nativeWin = loc.kind === "native" && state.windows;
  $("crew").placeholder = loc.kind === "wsl"
    ? "/home/你/.cargo/bin/crew"
    : nativeWin ? "C:\\Users\\你\\…\\crew.exe" : "/home/你/…/crew";
  $("workdir").placeholder = loc.kind === "wsl" ? "~" : state.home;
  const notes = [];
  if (loc.kind === "wsl") {
    notes.push(spot.found
      ? "留空时自动查找；上次找到的是 " + spot.found + "。"
      : "留空时在发行版里自动查找 crew-rs（登录 shell 的 PATH、~/.cargo/bin、~/.local/bin 等）。");
  } else {
    notes.push(state.bundled
      ? "留空时使用自带的 " + state.bundled + "。"
      : "没有找到自带的 crew（重新运行安装包可以修复），留空时只能用下面说的已保存路径。");
  }
  if (spot.exe && !spot.pinned) {
    notes.push("已保存的路径 " + spot.exe + " 只在找不到自动的 crew 时使用；要固定用它，把它填进上面的框。");
  }
  $("crew-note").textContent = notes.join(" ");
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
  if (p.open_advanced) $("advanced").open = true;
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
    text.textContent = locName(loc);
    row.append(input, text);
    box.append(row);
  }
  if (!selected()) box.querySelector("input").checked = true;
  fill(selected());
}

// On success the shell opens the crew window and closes this one.
async function start() {
  const loc = selected();
  if (!loc) return;
  showError(null);
  $("busy-where").textContent = "（" + locName(loc) + (loc.kind === "wsl" ? "，首次要在发行版里查找 crew，可能要几秒" : "") + "）";
  $("busy").hidden = false;
  $("go").disabled = true;
  try {
    await invoke("start", { location: loc, crew: $("crew").value, workdir: $("workdir").value });
  } catch (p) {
    // The shell saved this attempt (a stale `found` is cleared), so the notes
    // must come from the fresh config, not the one read at page load.
    try {
      state.config = (await invoke("get_state")).config;
      fill(loc);
    } catch (_) {
      // Keep the old notes; the error below is what matters.
    }
    showError(typeof p === "string" ? { message: p, hint: "关闭窗口后重新打开", stderr: [] } : p);
    $("busy").hidden = true;
    $("go").disabled = false;
    $("form").hidden = false;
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
  // A saved choice starts straight away; the form only shows if that fails.
  if (!choose && !state.error && ready) {
    $("form").hidden = true;
    start();
  }
}

main();
