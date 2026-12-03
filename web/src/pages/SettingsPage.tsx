// 设置页（路由 `#settings`，`#settings/terminal` 直接跳到终端一节）：界面语言、主题、终端、运行位置（只在桌面 app 里）、config.toml（只读）。
//
// 一个写请求都不发：语言和终端设置写的是浏览器 cookie，不是 crew 的数据。config.toml 由 `GET /api/config` 给，`env` / `headers`
// 只有键名（服务端已打码，见 `src/config/view.rs`）；这里也绝不拼出它们的值。
//
// 界面语言和主题只在这里改：顶栏原来的 `#lang` / `#theme` 按钮已经删掉（用户 2026-11-29）。

import type { ConfigServer, ConfigView } from "../api/types";
import { api } from "../api/endpoints";
import { useAsync } from "../hooks";
import { useI18n } from "../i18n/I18nProvider";
import type { Theme } from "../shell/theme";
import { TermSettingsSection } from "../term/TermSettingsSection";
import { FailureText } from "../widgets/Failure";
import { useFonts } from "../widgets/fontCatalog";
import { FontPicker } from "../widgets/FontPicker";
import { ZOOM_STEPS } from "../widgets/fonts";
import { setUiFont, setUiZoom, useUiPrefs } from "../widgets/uiPrefs";
import { RunLocationSection } from "./RunLocationSection";

export interface SettingsPageProps {
  theme: Theme;
  onTheme: (theme: Theme) => void;
  /** 进来时要滚到的那一节；`null` = 从头看。 */
  section: "terminal" | null;
  /** 回到来之前看的那一页（员工或终端）。 */
  onBack: () => void;
}

export function SettingsPage({ theme, onTheme, section, onBack }: SettingsPageProps) {
  const { lang, setLang, t } = useI18n();
  const config = useAsync<ConfigView>((signal) => api.config(signal), "config");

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
          <span className="muted">{t("This page only reads; nothing here changes the crew data.")}</span>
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
          </div>
        </section>
        <InterfaceSection />
        <TermSettingsSection uiTheme={theme} focus={section === "terminal"} />
        <RunLocationSection />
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

/** 「界面」一节（用户 2026-12-03）：界面字体（本机装了的字体里选一个）与整页缩放。 */
function InterfaceSection() {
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
      <p className="faint">{t("Ctrl+= / Ctrl+- / Ctrl+0 zoom the whole window outside a terminal; in a terminal they change its font size.")}</p>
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
