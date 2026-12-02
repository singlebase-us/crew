// 界面偏好（语言、终端设置、左栏宽度、员工 / 实例排序、工作区布局）的存取：localStorage（PLAN §4.31）。
//
// 页面打进 app 以后来源固定（`tauri://localhost` / `http://tauri.localhost`），localStorage 不再随
// `crew serve` 换端口而丢，原来为此改存 cookie 的几处都回到这里。放在 `i18n/`：界面语言是其中一项，
// 而且 §4.26 的依赖方向里每个模块都能 import `i18n`；本文件不 import 任何东西，不会成环。
//
// 旧版存在 `127.0.0.1` 的 cookie 里，新来源读不到；外壳经 `get_desktop` 的 `legacyCookie` 转来一份，
// 第一次启动时由 `migrateLegacy` 搬一次（用户 2026-12-03 拍板：旧偏好迁移一次）。

/** 和 `Storage` 同形的最小接口，测试里用 Map 代替。 */
export interface PrefStore {
  getItem(key: string): string | null;
  setItem(key: string, value: string): void;
  removeItem(key: string): void;
}

/** 搬过一次就记下，之后不再看旧 cookie（用户之后改的值不会被旧值盖回去）。 */
export const MIGRATED_KEY = "crew-prefs-migrated";

/** 要从旧 cookie 搬过来的名字：固定的几个，加上工作区布局（`crew-ws-<项目根哈希>`，每个项目一个）。 */
const LEGACY_NAMES = ["crew-lang", "crew-term", "crew-aside-w", "crew-staff-order", "crew-inst-order"];
const LEGACY_PREFIX = "crew-ws-";

function storage(): PrefStore | null {
  try {
    return window.localStorage;
  } catch {
    // 存储被禁用（隐私设置）：偏好只在本次有效，不报错。
    return null;
  }
}

export function readPref(key: string): string | null {
  try {
    return storage()?.getItem(key) ?? null;
  } catch {
    return null;
  }
}

/** `value` 为 `null` 时删掉。写不进（配额满、被禁用）就算了：偏好丢了不影响功能。 */
export function writePref(key: string, value: string | null): void {
  try {
    const store = storage();
    if (value === null) store?.removeItem(key);
    else store?.setItem(key, value);
  } catch {
    // 同上。
  }
}

/** 旧 cookie 串（`a=1; crew-lang=en`）里要搬的条目，按出现顺序；值原样（各模块的解析函数本来就读这个原文）。 */
export function legacyEntries(cookie: string): [string, string][] {
  const out: [string, string][] = [];
  for (const part of cookie.split(";")) {
    const eq = part.indexOf("=");
    if (eq < 0) continue;
    const name = part.slice(0, eq).trim();
    const value = part.slice(eq + 1).trim();
    if (value === "") continue;
    if (LEGACY_NAMES.includes(name) || name.startsWith(LEGACY_PREFIX)) out.push([name, value]);
  }
  return out;
}

/**
 * 把旧 cookie 搬进 `store`，只做一次：已经搬过就什么都不做；新存储里已有的值不覆盖。
 * `cookie` 为 `null`（外壳读不到旧 cookie）时也记为搬过：没有可搬的，以后也不会有。
 */
export function migrateLegacy(cookie: string | null, store: PrefStore | null = storage()): void {
  if (store === null) return;
  try {
    if (store.getItem(MIGRATED_KEY) !== null) return;
    for (const [name, value] of legacyEntries(cookie ?? "")) {
      if (store.getItem(name) === null) store.setItem(name, value);
    }
    store.setItem(MIGRATED_KEY, "1");
  } catch {
    // 写不进：下次启动再试。
  }
}
