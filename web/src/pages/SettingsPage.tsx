// 设置页（路由 `#settings`，`#settings/terminal`、`#settings/keys` 直接跳到终端、快捷键一节）：界面语言、主题、界面、
// 快捷键、终端、运行位置（只在桌面 app 里）、config.toml（只读）。
//
// 界面设置（语言、主题、字体、缩放、终端）存在外壳的 app.toml 里（PLAN §4.36），经 `prefs/store` 排队写 ISC，
// 不碰 crew 的数据；文件坏了就在顶部横幅里说（§4.36.8）。config.toml 由 `GET /api/config` 给，`env` / `headers`
// 只有键名（服务端已打码，见 `src/config/view.rs`）；这里也绝不拼出它们的值。
//
// 界面语言和主题只在这里改：顶栏原来的 `#lang` / `#theme` 按钮已经删掉（用户 2026-11-29）。

import { Fragment } from "react";
import type { ConfigServer, ConfigView } from "../api/types";
import { api } from "../api/endpoints";
import { useAsync } from "../hooks";
import { useI18n } from "../i18n/I18nProvider";
import { type ThemeChoice, useTheme } from "../shell/theme";
import { useAppConfigState } from "../prefs/useAppConfig";
import { useResolvedKeymap } from "../keymap/KeymapProvider";
import { labelsOf, type KeyProblem, type Keymap } from "../keymap/resolve";
import { reasonLine } from "./keySettings";
import { KeysSection } from "./KeysSection";
import type { Problem } from "../prefs/appToml";
import type { AppConfigView } from "../api/appConfig";
import { TermSettingsSection, type ZoomKeys } from "../term/TermSettingsSection";
import { FailureText } from "../widgets/Failure";
import { useFonts } from "../widgets/fontCatalog";
import { FontPicker } from "../widgets/FontPicker";
import { ZOOM_STEPS } from "../widgets/fonts";
import { setUiFont, setUiZoom, useUiPrefs } from "../widgets/uiPrefs";
import { RunLocationSection } from "./RunLocationSection";
import { HcSection } from "./HcSection";

export interface SettingsPageProps {
  /** 设置里选的那个值：`system`（跟随系统）/ `dark` / `light`。 */
  theme: ThemeChoice;
  onTheme: (theme: ThemeChoice) => void;
  /** 进来时要滚到的那一节；`null` = 从头看。 */
  section: "terminal" | "keys" | null;
  /** 回到来之前看的那一页（员工或终端）。 */
  onBack: () => void;
}

export function SettingsPage({ theme, onTheme, section, onBack }: SettingsPageProps) {
  const { lang, setLang, t } = useI18n();
  const config = useAsync<ConfigView>((signal) => api.config(signal), "config");
  const app = useAppConfigState();
  const resolved = useResolvedKeymap();
  const zoomKeys = zoomKeysOf(resolved.keymap);
  // 终端预览按所选主题的 appearance 挑配色（同 TermPane），系统明暗变了也跟着重画。
  const appearance = useTheme();

  return (
    <>
      <div className="head">
        <div className="title-row">
          <h1>{t("Settings")}</h1>
          <div className="actions">
            <button type="button" className="btn" onClick={onBack}>
              {t("Back")}
            </button>
          </div>
        </div>
        <div className="meta">
          <span className="muted">{t("These settings live in app.toml; nothing here changes the crew data.")}</span>
        </div>
      </div>
      <div className="body" id="settings-body">
        <section className="setting">
          <h2>{t("Interface language")}</h2>
          <div className="line opts">
            <label>
              <input
                type="radio"
                name="crew-language"
                value="en"
                checked={lang === "en"}
                onChange={() => setLang("en")}
              />{" "}
              English
            </label>
            <label>
              <input
                type="radio"
                name="crew-language"
                value="zh-CN"
                checked={lang === "zh-CN"}
                onChange={() => setLang("zh-CN")}
              />{" "}
              <span lang="zh-CN">中文</span> {/* i18n-allow */}
            </label>
          </div>
        </section>
        <section className="setting">
          <h2>{t("Theme")}</h2>
          <div className="line opts">
            <label>
              <input
                type="radio"
                name="crew-theme"
                value="light"
                checked={theme === "light"}
                onChange={() => onTheme("light")}
              />{" "}
              {t("Light")}
            </label>
            <label>
              <input
                type="radio"
                name="crew-theme"
                value="dark"
                checked={theme === "dark"}
                onChange={() => onTheme("dark")}
              />{" "}
              {t("Dark")}
            </label>
            <label>
              <input
                type="radio"
                name="crew-theme"
                value="system"
                checked={theme === "system"}
                onChange={() => onTheme("system")}
              />{" "}
              {t("System")}
            </label>
          </div>
          <p className="faint">{t("System follows this computer's light or dark setting.")}</p>
        </section>
        <AppFileSection view={app.view} problems={app.problems} keyProblems={resolved.problems} />
        <InterfaceSection zoomKeys={zoomKeys} />
        <KeysSection focus={section === "keys"} />
        <TermSettingsSection uiTheme={appearance} focus={section === "terminal"} zoomKeys={zoomKeys} />
        <RunLocationSection />
        <HcSection />
        <section className="setting">
          <h2>{t("config.toml")}</h2>
          {config.error !== null ? <FailureText failure={config.error} /> : null}
          {config.data === null ? (
            config.error === null && config.loading ? <p className="muted">{t("Loading…")}</p> : null
          ) : (
            <ConfigBody config={config.data} />
          )}
        </section>
      </div>
    </>
  );
}

/**
 * app.toml 读不出、或字段值不合法时的横幅（PLAN §4.36.8）：文件路径、出错的行列、逐条列出用了什么值。
 * 「改好之前用默认值」——运行中改坏了保留上一份好的值，所以这里说「回落到默认值或上一份能读的值」。
 */
function AppFileSection({
  view,
  problems,
  keyProblems,
}: {
  view: AppConfigView;
  problems: readonly Problem[];
  keyProblems: readonly KeyProblem[];
}) {
  const t = useI18n().t;
  if (view.error === null && problems.length === 0 && keyProblems.length === 0) return null;
  return (
    <section className="setting" id="app-toml-problems" role="alert">
      <h2>{t("app.toml")}</h2>
      <p className="faint">{view.path === "" ? t("this file is not available here") : view.path}</p>
      {view.error === null ? null : (
        <>
          <p>
            {view.error.line === null
              ? t("cannot be read: {message}", { message: view.error.message })
              : t("line {line}, column {column}: {message}", {
                  line: view.error.line,
                  column: view.error.column ?? 0,
                  message: view.error.message,
                })}
          </p>
          <p className="faint">
            {t(
              "Until it is fixed, settings fall back to their defaults or the last values that could be read, and changes made here are not saved.",
            )}
          </p>
        </>
      )}
      {problems.length === 0 && keyProblems.length === 0 ? null : (
        <ul>
          {/* 先列所有坏值、再列所有忽略的（字段与 `[keys]` 合在一起排，PLAN §4.39.7；KB2 评审 P2-6）。 */}
          {(["bad", "ignored"] as const).map((kind) => (
            <Fragment key={kind}>
              {keyProblems
                .filter((problem) => problem.kind === kind)
                .map((problem) => (
                  <KeyProblemItem key={problem.kind === "bad" ? `keys-bad:${problem.id ?? ""}` : `keys-ignored:${problem.id}`} problem={problem} />
                ))}
              {problems
                .filter((problem) => problem.kind === kind)
                .map((problem) => (
                  <li key={problem.kind === "bad" ? `bad:${problem.key}` : `ignored:${problem.key}`}>
                    {problem.kind === "bad"
                      ? t("{key} = {value}: not a valid value, using {used}", {
                          key: problem.key,
                          value: JSON.stringify(problem.raw),
                          used: JSON.stringify(problem.used),
                        })
                      : t("{key} is not in this version, ignored", { key: problem.key })}
                  </li>
                ))}
            </Fragment>
          ))}
        </ul>
      )}
    </section>
  );
}

/**
 * `[keys]` 的一条问题（PLAN §4.39.5）：键、文件里的值、用了什么，再逐条列原因（写的键 + 查过词典的原因，与录制框
 * 同一组句子，KB2 评审 P2-2）。
 */
function KeyProblemItem({ problem }: { problem: KeyProblem }) {
  const t = useI18n().t;
  if (problem.kind === "ignored") {
    const key = `keys.${problem.id}`;
    return <li>{problem.fixed ? t("{key} cannot be changed, ignored", { key }) : t("{key} is not in this version, ignored", { key })}</li>;
  }
  const value = JSON.stringify(problem.raw);
  return (
    <li>
      {problem.id === null
        ? t("keys = {value}: not a table of command = key, using the default keys", { value })
        : t("{key} = {value}: not a valid key, using the default {used}", {
            key: `keys.${problem.id}`,
            value,
            used: problem.used.join(", "),
          })}
      {problem.id === null
        ? null
        : problem.reasons.map((entry, i) => (
            <div key={i} className="faint">
              {entry.written === null ? reasonLine(entry.reason, t) : t("{key}: {reason}", { key: entry.written, reason: reasonLine(entry.reason, t) })}
            </div>
          ))}
    </li>
  );
}

/** 三条缩放命令此刻的第一个键（说明文字用，键位从键表取）；有一条解绑了就是 null，那句说明不显示。 */
function zoomKeysOf(keymap: Keymap): ZoomKeys | null {
  const [zoomIn] = labelsOf(keymap, "zoom_in");
  const [zoomOut] = labelsOf(keymap, "zoom_out");
  const [reset] = labelsOf(keymap, "zoom_reset");
  return zoomIn === undefined || zoomOut === undefined || reset === undefined ? null : { in: zoomIn, out: zoomOut, reset };
}

/** 「界面」一节（用户 2026-12-03）：界面字体（本机装了的字体里选一个）与整页缩放。 */
function InterfaceSection({ zoomKeys }: { zoomKeys: ZoomKeys | null }) {
  const t = useI18n().t;
  const prefs = useUiPrefs();
  const fonts = useFonts();
  const names = fonts === null ? null : fonts.map((font) => font.name);
  return (
    <section className="setting" id="settings-interface">
      <h2>{t("Interface")}</h2>
      <div className="term-settings">
        <div className="field wide">
          <FontPicker
            id="ui-font"
            label={t("Interface font")}
            fonts={names}
            value={prefs.font}
            defaultHint={t("(system UI font)")}
            onChange={setUiFont}
          />
        </div>
        <label className="field" htmlFor="ui-zoom">
          <span className="lbl">{t("Zoom")}</span>
          <select id="ui-zoom" className="text" value={String(prefs.zoom)} onChange={(event) => setUiZoom(Number(event.target.value))}>
            {ZOOM_STEPS.map((step) => (
              <option key={step} value={String(step)}>
                {`${Math.round(step * 100)}%`}
              </option>
            ))}
          </select>
        </label>
      </div>
      {zoomKeys === null ? null : (
        <p className="faint">
          {t("{in} / {out} / {reset} zoom the whole window outside a terminal; in a terminal they change its font size.", { ...zoomKeys })}
        </p>
      )}
    </section>
  );
}

function ConfigBody({ config }: { config: ConfigView }) {
  const t = useI18n().t;
  return (
    <>
      <p className="mono">{config.path}</p>
      {config.exists ? null : <p className="muted">{t("There is no config.toml here yet.")}</p>}
      {config.valid || config.error === null ? null : (
        <div className="finding err" role="alert">
          <div>{config.error.message}</div>
          <div className="hint">
            {t("Hint: ")}
            <span>{config.error.hint}</span>
          </div>
        </div>
      )}
      {config.servers.length === 0 ? (
        <p className="muted">{t("No MCP servers are configured.")}</p>
      ) : (
        <>
          <table className="cfg">
            <thead>
              <tr>
                <th>{t("Server")}</th>
                <th>{t("Transport and exposure")}</th>
              </tr>
            </thead>
            <tbody>
              {config.servers.map((server) => (
                <ServerRow key={server.name} server={server} />
              ))}
            </tbody>
          </table>
          <p className="faint">{t("Values of env and headers are not shown: they may hold tokens.")}</p>
        </>
      )}
    </>
  );
}

function ServerRow({ server }: { server: ConfigServer }) {
  const t = useI18n().t;
  const transport =
    server.command !== null ? [server.command, ...server.args].join(" ") : (server.url ?? "");
  return (
    <tr>
      <td className="mono">{server.name}</td>
      <td>
        <div className="mono">{transport}</div>
        <div className="muted">
          {t("exposure: {value}", { value: server.exposure ?? t("default") })}
        </div>
        {server.tool_exposure.map((entry) => (
          <div key={entry.tool} className="muted">
            {t("tool {tool}: {exposure}", { tool: entry.tool, exposure: entry.exposure })}
          </div>
        ))}
        {server.env_keys.length === 0 ? null : (
          <div className="muted">{t("env: {keys}", { keys: server.env_keys.join(", ") })}</div>
        )}
        {server.header_keys.length === 0 ? null : (
          <div className="muted">{t("headers: {keys}", { keys: server.header_keys.join(", ") })}</div>
        )}
      </td>
    </tr>
  );
}
