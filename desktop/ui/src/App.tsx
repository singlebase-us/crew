// 桌面外壳的选择页：选 `crew serve` 跑在哪（本机 / WSL 发行版），点「启动」交给外壳。
//
// 与第 0 阶段的 `desktop/ui/app.js` 行为一一对应（PLAN §4.12、§4.14）：页面自己不启动进程、
// 不读配置文件，只调外壳的 `get_state` / `start`；员工数据留在被选中的那个系统里。
// 页面上的文字都是给用户看的，改措辞前先比对旧实现。
//
// 稳定句柄（自动化用，换掉会让 verify-crew 的步骤失效）：`#form`、`#locations`、`#advanced`、
// `#crew`、`#workdir`、`#go`、`#error` / `#error-message` / `#error-hint` / `#error-stderr`、
// `#busy`、`#busy-where`、`#config-path`；「启动」按钮的文字是 UI Automation 找它的名字。

import { useCallback, useEffect, useRef, useState, type FormEvent } from "react";
import {
  asProblem,
  getState,
  startServe,
  type Location,
  type Problem,
  type Spot,
  type StateView,
} from "./tauri";

/** 本机：外壳自己所在的系统。 */
const NATIVE: Location = { kind: "native" };

function locKey(loc: Location): string {
  return loc.kind === "wsl" ? `wsl:${loc.distro}` : "native";
}

function locName(loc: Location): string {
  return loc.kind === "wsl" ? `WSL：${loc.distro}` : "本机";
}

function locationsOf(state: StateView): Location[] {
  return [NATIVE, ...state.distros.map((distro): Location => ({ kind: "wsl", distro }))];
}

/** 外壳为一个运行位置记住的东西；没记录过时按空值处理（`launch::Config::spot`）。 */
function spotOf(state: StateView, loc: Location): Spot {
  const spot = loc.kind === "wsl" ? state.config.wsl[loc.distro] : state.config.native;
  return {
    exe: spot?.exe ?? "",
    pinned: spot?.pinned ?? false,
    found: spot?.found ?? "",
    workdir: spot?.workdir ?? "",
  };
}

/** crew 输入框只显示固定的路径；空着就是「自动」（PLAN §4.12）。 */
function crewInput(spot: Spot): string {
  return spot.pinned ? spot.exe : "";
}

function crewNote(state: StateView, loc: Location, spot: Spot): string {
  const notes: string[] = [];
  if (loc.kind === "wsl") {
    notes.push(
      spot.found !== ""
        ? `留空时自动查找；上次找到的是 ${spot.found}。`
        : "留空时在发行版里自动查找 crew-rs（登录 shell 的 PATH、~/.cargo/bin、~/.local/bin 等）。",
    );
  } else if (state.bundled !== null) {
    notes.push(`留空时使用自带的 ${state.bundled}。`);
  } else {
    notes.push("没有找到自带的 crew（重新运行安装包可以修复），留空时只能用下面说的已保存路径。");
  }
  if (spot.exe !== "" && !spot.pinned) {
    notes.push(`已保存的路径 ${spot.exe} 只在找不到自动的 crew 时使用；要固定用它，把它填进上面的框。`);
  }
  return notes.join(" ");
}

function crewPlaceholder(state: StateView, loc: Location): string {
  if (loc.kind === "wsl") return "/home/你/.cargo/bin/crew";
  return state.windows ? "C:\\Users\\你\\…\\crew.exe" : "/home/你/…/crew";
}

function workdirPlaceholder(state: StateView, loc: Location): string {
  return loc.kind === "wsl" ? "~" : state.home;
}

export function App() {
  const [state, setState] = useState<StateView | null>(null);
  const [problem, setProblem] = useState<Problem | null>(null);
  const [loc, setLoc] = useState<Location | null>(null);
  // 启动中实际交给外壳的 target。`loc` 可能被改动或重填，不能拿来显示进度。
  const [target, setTarget] = useState<Location | null>(null);
  const [crew, setCrew] = useState("");
  const [workdir, setWorkdir] = useState("");
  const [busy, setBusy] = useState(false);
  const [advanced, setAdvanced] = useState(false);
  const [formShown, setFormShown] = useState(true);
  // 打开页面时读一次外壳状态、最多自动启动一次：这页没有可复用的子树，
  // 重复的 IPC（开发模式的双调用）只会多拉一个 crew serve。
  const booted = useRef(false);

  /**
   * 交给外壳启动。失败时外壳已经把这次尝试存进了配置（过期的 `found` 也被清掉），
   * 所以要重新读配置、按新配置重填提示，再显示失败。
   */
  const startAt = useCallback(async (where: Location, crewPath: string, workdirPath: string) => {
    setProblem(null);
    setTarget(where);
    setBusy(true);
    try {
      await startServe(where, crewPath, workdirPath);
      // 成功时外壳打开员工页、关掉这个窗口，这里没有后续动作。
    } catch (err: unknown) {
      try {
        const fresh = await getState();
        setState(fresh);
        const spot = spotOf(fresh, where);
        setCrew(crewInput(spot));
        setWorkdir(spot.workdir);
      } catch {
        // 读不到新配置就保留旧的提示；下面的失败更重要。
      }
      const failure = asProblem(err);
      if (failure.open_advanced) setAdvanced(true);
      setProblem(failure);
      setBusy(false);
      setFormShown(true);
    }
  }, []);

  useEffect(() => {
    if (booted.current) return;
    booted.current = true;
    getState().then(
      (next) => {
        const list = locationsOf(next);
        const last = next.config.last;
        const want = last === null ? "native" : locKey(last);
        const chosen = list.find((item) => locKey(item) === want) ?? NATIVE;
        const spot = spotOf(next, chosen);
        setState(next);
        setLoc(chosen);
        setCrew(crewInput(spot));
        setWorkdir(spot.workdir);
        setProblem(next.error);
        if (next.error?.open_advanced === true) setAdvanced(true);
        // 有保存的选择就直接进员工页（托盘「切换运行位置」带来的 ?choose 除外）；
        // 失败时表单再露出来，让用户改。
        const choose = new URLSearchParams(window.location.search).has("choose");
        const ready = last !== null && list.some((item) => locKey(item) === want);
        if (!choose && next.error === null && ready) {
          setFormShown(false);
          void startAt(chosen, crewInput(spot), spot.workdir);
        }
      },
      (err: unknown) => setProblem(asProblem(err)),
    );
  }, [startAt]);

  const choose = (next: Location) => {
    if (state === null) return;
    const spot = spotOf(state, next);
    setLoc(next);
    setCrew(crewInput(spot));
    setWorkdir(spot.workdir);
  };

  const submit = (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    if (loc === null || busy) return;
    void startAt(loc, crew, workdir);
  };

  const spot = state !== null && loc !== null ? spotOf(state, loc) : null;
  const nativeWin = loc !== null && loc.kind === "native" && state !== null && state.windows;

  return (
    <main>
      <h1>crew</h1>
      <p className="lead">
        选择 <code>crew serve</code> 在哪里运行。员工数据留在那个系统里，外壳只打开它的网页。
      </p>

      {problem !== null && (
        <section id="error" className="error" role="alert">
          <h2 id="error-message">{problem.message}</h2>
          <p className="hint">
            提示：<span id="error-hint">{problem.hint}</span>
          </p>
          {problem.stderr.length > 0 && <pre id="error-stderr">{problem.stderr.join("\n")}</pre>}
        </section>
      )}

      {busy && (
        <section id="busy" className="busy">
          正在启动 <code>crew serve</code>
          <span id="busy-where">
            {target === null
              ? ""
              : `（${locName(target)}${target.kind === "wsl" ? "，首次要在发行版里查找 crew，可能要几秒" : ""}）`}
          </span>
          …
        </section>
      )}

      {state !== null && formShown && (
        <form id="form" onSubmit={submit}>
          <fieldset disabled={busy}>
            <legend>运行位置</legend>
            <div id="locations">
              {locationsOf(state).map((item) => (
                <label className="loc" key={locKey(item)}>
                  <input
                    type="radio"
                    name="loc"
                    value={locKey(item)}
                    checked={loc !== null && locKey(loc) === locKey(item)}
                    onChange={() => choose(item)}
                  />
                  <span>{locName(item)}</span>
                </label>
              ))}
            </div>
          </fieldset>
          <details
            id="advanced"
            open={advanced}
            onToggle={(event) => setAdvanced(event.currentTarget.open)}
          >
            <summary>高级</summary>
            <label>
              crew 可执行文件（留空：自动）
              <input
                id="crew"
                type="text"
                spellCheck={false}
                autoComplete="off"
                value={crew}
                disabled={busy}
                placeholder={spot === null ? "" : crewPlaceholder(state, loc ?? NATIVE)}
                onChange={(event) => setCrew(event.currentTarget.value)}
              />
            </label>
            <p className="note" id="crew-note">
              {spot === null || loc === null ? "" : crewNote(state, loc, spot)}
            </p>
            <label>
              工作目录（crew serve 的「当前项目」，留空：默认）
              <input
                id="workdir"
                type="text"
                spellCheck={false}
                autoComplete="off"
                value={workdir}
                disabled={busy}
                placeholder={spot === null ? "" : workdirPlaceholder(state, loc ?? NATIVE)}
                onChange={(event) => setWorkdir(event.currentTarget.value)}
              />
            </label>
            <p className="note" id="win-note" hidden={!nativeWin}>
              填了路径就固定用它，不再用自带的 crew；要填 Windows 版 crew-rs 的 <code>crew.exe</code>
              完整路径，可以直接粘贴资源管理器「复制为路径」的结果（带引号也行）。工作目录默认是用户主目录。
            </p>
            <p className="note" id="wsl-note" hidden={loc === null || loc.kind !== "wsl"}>
              填了路径就固定用它，不再自动查找；要填发行版里的绝对路径（<code>wsl.exe --exec</code>
              不加载 shell 配置）。工作目录填 <code>~</code> 或绝对路径，默认 <code>~</code>。
            </p>
          </details>
          <button id="go" type="submit" disabled={busy}>
            启动
          </button>
        </form>
      )}

      <p className="note">
        外壳配置：<code id="config-path">{state === null ? "" : state.config_path}</code>
      </p>
    </main>
  );
}
