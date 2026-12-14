// 入口：把 <App /> 挂到 app.html 的 #root。
//
// 这里没有内联脚本，也没有动态 import：CSP 是 `default-src 'self'`，产物必须是单个 app.js
// （PLAN §2 的前端构建规则）。
//
// 启动顺序按 PLAN §4.36.5：先拿到 app.toml 的视图（主题、语言、界面字体、终端设置都从它来），
// 再搬旧 cookie（`i18n/prefs.ts`）与页面上一次存在 localStorage 里的设置（§4.36.7），最后挂 React。

import { StrictMode, useEffect } from "react";
import { createRoot } from "react-dom/client";
import { App } from "./App";
import { getBackend, loadDesktop, onBackendRestarted, pageReady, setUiLang, setUiTheme } from "./api/desktop";
import { onHcCoreRestarted } from "./api/hc";
import { inShell } from "./api/ipc";
import { openIpcLink } from "./term/session/ipcLink";
import { setOpenLink } from "./term/session/link";
import { termSessions } from "./term/session/TermSessions";
import { paintSystemTheme, watchTheme } from "./shell/theme";
import { DEFAULT_SETTINGS, TERM_ZOOM_KEY, parseSettings, termChanges } from "./term/settings";
import { isThemeId } from "./term/themes";
import { migrateTermFont } from "./term/useTermSettings";
import { canRender, loadFonts } from "./widgets/fontCatalog";
import { isFamilyName, parseZoom } from "./widgets/fonts";
import { watchUiPrefs } from "./widgets/uiPrefs";
import { I18nProvider, applyLang, systemLang, type LangSource } from "./i18n/I18nProvider";
import { isLang, type Lang } from "./i18n/core";
import { migrateLegacy, readPref, writePref } from "./i18n/prefs";
import { LEGACY_KEYS, legacyTermZoom, planMigration, type SettingsValues } from "./prefs/appToml";
import { appConfigStore, openAppConfig } from "./prefs/store";
import { getAppConfig, onAppConfigChanged, setAppConfig, type AppConfigView } from "./api/appConfig";
import { Boot } from "./shell/Boot";
import { UpdateDialog } from "./shell/UpdateUI";
import { HcInstallHost } from "./shell/HcInstallDialog";
import { ErrorBoundary } from "./shell/ErrorBoundary";
import { ToastProvider } from "./shell/ToastProvider";
import { TooltipProvider } from "./widgets/Tooltip";
import "./app.css";

/** 第一屏提交之后告诉外壳可以显示窗口了；放在错误边界外，`App` 抛错时错误页同样算第一屏。 */
function Ready() {
  useEffect(pageReady, []);
  return null;
}

/** 失败后重试连上了：旧的终端流都已结束，各会话现在就重连（同 `backend-restarted`）。 */
function recovered(): void {
  termSessions.backendRestarted();
}

/**
 * 终端热键缩放的增量从旧的 `crew-term` 里拆到 `crew-term-zoom`（§4.36.7 第 1 步）：与 app.toml 无关，
 * 先做，不受文件能不能解析的影响。
 */
function splitLegacyTermZoom(): void {
  if (readPref(TERM_ZOOM_KEY) !== null) return;
  const zoom = legacyTermZoom(readPref(LEGACY_KEYS.term));
  if (zoom !== null) writePref(TERM_ZOOM_KEY, String(zoom));
}

/** 页面上一次存在 localStorage 里的设置（与默认不同、且文件里还没有的才会被写进 app.toml）。 */
function legacyCandidates(): Partial<SettingsValues> {
  const candidates: Partial<SettingsValues> = {};
  // 旧版只有 `rememberLang` 会写 `crew-lang`：有它就是用户明确选过，照迁（不跟当前系统语言比）。
  const lang = readPref(LEGACY_KEYS.lang);
  if (isLang(lang)) candidates["ui.lang"] = lang;
  const theme = readPref(LEGACY_KEYS.theme);
  if (theme === "dark" || theme === "light") candidates["ui.theme"] = theme;
  const font = readPref(LEGACY_KEYS.font);
  if (isFamilyName(font) && font !== "") candidates["ui.font"] = font;
  const rawZoom = readPref(LEGACY_KEYS.zoom);
  const zoom = parseZoom(rawZoom);
  if (rawZoom !== null && zoom !== 1) candidates["ui.zoom"] = zoom;
  const cookie = readPref(LEGACY_KEYS.term);
  if (cookie !== null) Object.assign(candidates, termChanges(DEFAULT_SETTINGS, parseSettings(cookie)));
  return candidates;
}

/**
 * 迁移（§4.36.7）：文件解析不了（`error` 不为 null）时这一次不动、也不记标记；写过一次就记
 * `crew-app-toml-migrated`，旧键都不删。写失败不记标记，下次启动再试。
 */
async function migrateAppToml(store: ReturnType<typeof openAppConfig>, view: AppConfigView): Promise<void> {
  if (readPref(LEGACY_KEYS.migrated) === "1") return;
  const plan = planMigration(view, legacyCandidates());
  if (!plan.mark) return;
  if (plan.ops.length > 0) {
    try {
      await store.write(plan.ops);
    } catch (err) {
      console.warn("crew: app.toml migration failed, it will run again at the next start", err);
      return;
    }
  }
  writePref(LEGACY_KEYS.migrated, "1");
}

/** `ui.lang` 没写、或文件里是坏值：跟随系统（§4.36.2）。 */
function langOf(): Lang {
  const stored = appConfigStore().state().values["ui.lang"];
  return stored !== null && isLang(stored) ? stored : systemLang();
}

/** 设置页选语言：写 `ui.lang`（值等于默认也写，§4.36.2 的写入规则）。 */
function chooseLang(lang: Lang): void {
  appConfigStore().change({ "ui.lang": lang });
}

async function start(): Promise<void> {
  // 颜色全由主题写进 `<html>` 的变量（`app.css` 里没有颜色定义，ADR 0009 §3.11）：在等 IPC 之前先按系统明暗
  // 画上内置 crew，读到 app.toml 后再由 `watchTheme` 按设置改。
  paintSystemTheme();
  // 在 app 里：`/api/*` 与终端流都经外壳（PLAN §4.31）；外壳的数据（运行位置、窗口边框）先读好。
  if (inShell()) {
    setOpenLink(openIpcLink);
    onBackendRestarted(() => termSessions.backendRestarted());
    // 更新 hc 后 core 由脚本重启过，旧的终端流都会结束：走同一个入口，不等退避（PLAN §4.37.4）。
    onHcCoreRestarted(() => termSessions.backendRestarted());
  }
  // app.toml 的视图要最先有：主题、语言、界面字体、终端设置都从它来（§4.36.5 的启动顺序）。
  // serve 可能还没连上（外壳先开窗口，PLAN §4.12「启动」）：首帧按这时的状态画骨架或真界面。
  const store = openAppConfig({ isLang, isThemeId }, { get: getAppConfig, set: setAppConfig, onChanged: onAppConfigChanged });
  const [shell, backend, config] = await Promise.all([loadDesktop(), getBackend(), store.load()]);

  // 旧版存在 cookie 里的偏好搬进 localStorage（只做一次，见 `i18n/prefs.ts`）：app 里由外壳转来
  // 旧来源的 cookie，页面自己的 `document.cookie` 在新来源下是空的。
  migrateLegacy(shell === null ? document.cookie : shell.legacyCookie);
  splitLegacyTermZoom();
  await migrateAppToml(store, config);

  // 主题、语言、界面字体与缩放在首帧之前套上：外壳在页面 load 完成时才显示窗口（desktop/src/reveal.rs），
  // 那一刻背景必须已经是对的颜色。语言不写 `ui.lang` 时跟随系统。
  // 主题从这里起由 `watchTheme` 独占（含告诉外壳 `set_ui_theme`），在模块级跑：骨架屏期间也跟随系统与设置。
  watchTheme({ setUiTheme });
  const lang = langOf();
  applyLang(lang);
  setUiLang(lang);
  watchUiPrefs();
  // 终端字体的旧串（整串 font-family）在读到字体表之后迁移成一个族名。
  void loadFonts().then((fonts) => migrateTermFont(fonts.map((font) => font.name), canRender));

  const root = document.getElementById("root");
  // 开发者不变量，用户看不到，不进词典；i18n 的棘轮只认汉字字面量，所以英文不需要放行条目。
  if (root === null) throw new Error("app.html is missing #root");

  // 语言跟着 app.toml（`prefs/store`）走；i18n 不认识 store，所以读写都从这里接进去。
  const langs: LangSource = {
    read: langOf,
    subscribe: (onChange) => store.subscribe(onChange),
  };
  createRoot(root).render(
    <StrictMode>
      <I18nProvider source={langs} write={chooseLang} onChange={setUiLang}>
        {/* 悬停提示的共用延迟（`widgets/Tooltip.tsx`）放在最外层：骨架屏的窗口按钮、安装 hc 对话框、
            提示条的关闭按钮都在 `App` 外面，也要用同一个提示组件。 */}
        <TooltipProvider>
          {/* toast 的持有者在 `App` 外面：`App` 自己也要弹「结束失败」（WK4 评审 I1），组件读不到自己
              返回值里才提供的 context。 */}
          <ToastProvider>
            <ErrorBoundary>
              <Boot initial={backend} onRecovered={recovered}>
                <App />
              </Boot>
              {/* 在 Boot 外面：没装 hc 时 serve 可能还没连上，页面停在骨架屏上也要能问。 */}
              <HcInstallHost />
              <UpdateDialog />
            </ErrorBoundary>
            <Ready />
          </ToastProvider>
        </TooltipProvider>
      </I18nProvider>
    </StrictMode>,
  );
}

void start();
