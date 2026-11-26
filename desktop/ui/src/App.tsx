// 桌面外壳的选择页：选 `crew serve` 跑在哪（本机 / WSL 发行版），点「启动」交给外壳。
//
// 与第 0 阶段的 `desktop/ui/app.js` 行为一一对应（PLAN §4.12、§4.14）：页面自己不启动进程、
// 不读配置文件，只调外壳的 `get_state` / `start`；员工数据留在被选中的那个系统里。
// 页面上的文字都在 `i18n/zh-CN/chooser.json`，改措辞前先比对旧实现。
//
// 稳定句柄（自动化用，换掉会让 verify-crew 的步骤失效）：`#form`、`#locations`、`#advanced`、
// `#crew`、`#workdir`、`#go`、`#error` / `#error-message` / `#error-hint` / `#error-stderr`、
// `#busy`、`#busy-where`、`#config-path`；「启动」按钮的文字是 UI Automation 找它的名字。

import { useCallback, useEffect, useRef, useState, type FormEvent } from "react";
import {
  asProblem,
  getState,
  startServe,
  startingShown,
  type Location,
  type Problem,
  type Spot,
  type StateView,
} from "./tauri";
import type { I18n, TFn } from "./i18n";

/** 本机：外壳自己所在的系统。 */
const NATIVE: Location = { kind: "native" };

function locKey(loc: Location): string {
  return loc.kind === "wsl" ? `wsl:${loc.distro}` : "native";
}

function locName(t: TFn, loc: Location): string {
  return loc.kind === "wsl" ? t("WSL: {distro}", { distro: loc.distro }) : t("This PC");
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

function crewNote(t: TFn, state: StateView, loc: Location, spot: Spot): string {
  const notes: string[] = [];
  if (loc.kind === "wsl") {
    notes.push(
      spot.found !== ""
        ? t("When empty, crew is searched for automatically; the last match was {found}.", { found: spot.found })
        : t("When empty, crew-rs is searched for in the distro (the login shell's PATH, ~/.cargo/bin, ~/.local/bin and so on)."),
    );
  } else if (state.bundled !== null) {
    notes.push(t("When empty, the bundled {bundled} is used.", { bundled: state.bundled }));
  } else {
    notes.push(t("The bundled crew was not found (rerunning the installer fixes it); when empty, only the saved path described below is used."));
  }
  if (spot.exe !== "" && !spot.pinned) {
    notes.push(t("The saved path {exe} is used only when no automatic crew is found; to pin it, paste it into the box above.", { exe: spot.exe }));
  }
  return notes.join(" ");
}

function crewPlaceholder(t: TFn, state: StateView, loc: Location): string {
  if (loc.kind === "wsl") return t("/home/you/.cargo/bin/crew");
  return state.windows ? t("C:\\Users\\you\\…\\crew.exe") : t("/home/you/…/crew");
}

function workdirPlaceholder(state: StateView, loc: Location): string {
  return loc.kind === "wsl" ? "~" : state.home;
}

/** `boot` 是 main.tsx 为定语言已经发出的那次 `get_state`，这里直接用它，不再读第二遍。 */
export function App({ i18n, boot }: { i18n: I18n; boot: Promise<StateView> }) {
  const { t, rich } = i18n;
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
  // 打开页面时只读一次外壳状态（开发模式的双调用不能重复处理同一份状态）。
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
      const failure = asProblem(err, t);
      if (failure.open_advanced) setAdvanced(true);
      setProblem(failure);
      setBusy(false);
      setFormShown(true);
    }
  }, [t]);

  useEffect(() => {
    if (booted.current) return;
    booted.current = true;
    boot.then(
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
        // 外壳按保存的选择启动、超过约 1 秒才打开这页：只显示进度，成功后外壳关掉这页，
        // 失败时外壳重新加载这页，读到 error 再给表单。
        const progress = startingShown(next, window.location.search);
        if (progress !== null) {
          setTarget(progress);
          setBusy(true);
          setFormShown(false);
        }
      },
      (err: unknown) => setProblem(asProblem(err, t)),
    );
  }, [boot, t]);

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
      {/* 只显示进度时不是在「选择」，引导语和配置路径都不出现。 */}
      {formShown && <p className="lead">{rich("Choose where {cmd} runs. Staff data stays in that system; the shell only opens its web page.", { cmd: <code>crew serve</code> })}</p>}

      {problem !== null && (
        <section id="error" className="error" role="alert">
          <h2 id="error-message">{problem.message}</h2>
          <p className="hint">
            {t("Hint: ")}
            <span id="error-hint">{problem.hint}</span>
          </p>
          {problem.stderr.length > 0 && <pre id="error-stderr">{problem.stderr.join("\n")}</pre>}
        </section>
      )}

      {busy && (
        <section id="busy" className="busy">
          {rich("Starting {cmd}{where}…", {
            cmd: <code>crew serve</code>,
            where: (
              <span id="busy-where">
                {target === null
                  ? ""
                  : t(target.kind === "wsl" ? " ({where}; the first start searches for crew in the distro, which can take a few seconds)" : " ({where})", {
                      where: locName(t, target),
                    })}
              </span>
            ),
          })}
        </section>
      )}

      {state !== null && formShown && (
        <form id="form" onSubmit={submit}>
          <fieldset disabled={busy}>
            <legend>{t("Run location")}</legend>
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
                  <span>{locName(t, item)}</span>
                </label>
              ))}
            </div>
          </fieldset>
          <details
            id="advanced"
            open={advanced}
            onToggle={(event) => setAdvanced(event.currentTarget.open)}
          >
            <summary>{t("Advanced")}</summary>
            <label>
              {t("crew executable (empty: automatic)")}
              <input
                id="crew"
                type="text"
                spellCheck={false}
                autoComplete="off"
                value={crew}
                disabled={busy}
                placeholder={spot === null ? "" : crewPlaceholder(t, state, loc ?? NATIVE)}
                onChange={(event) => setCrew(event.currentTarget.value)}
              />
            </label>
            <p className="note" id="crew-note">
              {spot === null || loc === null ? "" : crewNote(t, state, loc, spot)}
            </p>
            <label>
              {t("Working directory (the current project for crew serve; empty: default)")}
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
              {rich("A path you fill in is always used, instead of the bundled crew. Enter the full path to {exe} from the Windows build of crew-rs; you can paste what Explorer's \"Copy as path\" gives (quotes are fine). The working directory defaults to the user home directory.", { exe: <code>crew.exe</code> })}
            </p>
            <p className="note" id="wsl-note" hidden={loc === null || loc.kind !== "wsl"}>
              {rich("Once you fill in a path it is used as is, with no automatic search; enter an absolute path inside the distro ({exec} does not load the shell config). The working directory may be {home} or an absolute path, {home} by default.", { exec: <code>wsl.exe --exec</code>, home: <code>~</code> })}
            </p>
          </details>
          <button id="go" type="submit" disabled={busy}>
            {t("Start")}
          </button>
        </form>
      )}

      {formShown && (
        <p className="note">
          {t("Shell config: ")}
          <code id="config-path">{state === null ? "" : state.config_path}</code>
        </p>
      )}
    </main>
  );
}
