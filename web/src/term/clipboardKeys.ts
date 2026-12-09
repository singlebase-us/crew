// 复制粘贴的键位跟着键盘所在的系统走，照 VS Code 集成终端的默认键位（用户 2026-12-04：Windows 上
// Ctrl+C / Ctrl+V 以前发的是 ^C / ^V，复制粘贴得按 Ctrl+Shift，跟 app 所在的操作系统不对齐）：
//
//   Windows  Ctrl+C 有选区时复制、没选区时照旧发给程序（^C 中断程序）；Ctrl+V 粘贴
//   Linux    Ctrl+Shift+C / V（Ctrl+C / V 照旧发给程序：^C 中断、^V 引用下一个字符）
//   macOS    Cmd+C / Cmd+V
//
// 平台按页面所在的操作系统判断（Windows 桌面 app 连 WSL 里的 crew 时也按 Windows），不是按 serve 跑在哪。
//
// 谁来做这件事取决于浏览器有没有这个加速键：Chromium 把 Ctrl+C、Ctrl+V、Ctrl+Shift+V 当成 copy / paste
// 命令（证据里实测），所以这几条只要不拦，浏览器自己的 copy / paste 事件就落到 xterm 的处理器上——xterm
// 把选区写进 clipboardData、把剪贴板内容按括号粘贴编码交给程序，不需要剪贴板权限（桌面外壳里也一样）。
// Ctrl+Shift+C 浏览器不认，得自己发一次 copy 事件（`TermSessions.ts` 的 `copySelection`）。
//
// 纯函数模块：不碰 DOM，`web-test` 用 node 跑。
export type Platform = "mac" | "windows" | "linux";

/**
 * 页面所在的操作系统：`navigator.platform` 在 Windows 上是 `Win32`、macOS 上是 `MacIntel`、
 * Linux 上是 `Linux x86_64`；iPad 报 `MacIntel`，键位与 macOS 相同。
 */
export function platformOf(navigatorPlatform: string): Platform {
  if (/Mac|iPhone|iPad/.test(navigatorPlatform)) return "mac";
  return /^Win/u.test(navigatorPlatform) ? "windows" : "linux";
}

export type ClipboardAction =
  /** 交给 xterm：按原来的键位发给终端里的程序。 */
  | "send"
  /** 浏览器自己有这个加速键：不拦，原生的 copy 事件让 xterm 把选区写进剪贴板。 */
  | "native-copy"
  /** 同上，原生的 paste 事件让 xterm 把剪贴板内容交给程序（保留括号粘贴）。 */
  | "native-paste"
  /** 浏览器不认这个组合（Ctrl+Shift+C）：自己发一次 copy 事件。 */
  | "copy";

export interface Chord {
  key: string;
  code: string;
  ctrlKey: boolean;
  metaKey: boolean;
  altKey: boolean;
  shiftKey: boolean;
}

/** 这个按键做什么。`hasSelection` 只影响 Windows 上不带 Shift 的 Ctrl+C（VS Code 同款）。 */
export function clipboardAction(chord: Chord, platform: Platform, hasSelection: boolean): ClipboardAction {
  const letter = letterOf(chord);
  if (letter === null || chord.altKey) return "send";
  if (platform === "mac") {
    // macOS 上浏览器本来就拿 Cmd+C / Cmd+V 做复制粘贴，这里只是别让 xterm 拦。
    if (!chord.metaKey || chord.ctrlKey) return "send";
    return letter === "c" ? "native-copy" : "native-paste";
  }
  if (!chord.ctrlKey || chord.metaKey) return "send";
  // Linux（和 Windows 带 Shift）复制粘贴，Ctrl+C / V 照旧发给程序：^C 中断、^V 引用下一个字符。
  if (platform === "linux" && !chord.shiftKey) return "send";
  if (letter === "v") return "native-paste";
  if (chord.shiftKey) return "copy";
  // Windows 不带 Shift 的 C：有选区复制，没选区还是 ^C。
  return hasSelection ? "native-copy" : "send";
}

export interface HelpKeys {
  /** 帮助弹层里显示的复制键位。 */
  copy: string;
  /** 同上，粘贴。 */
  paste: string;
}

/**
 * 帮助弹层里写的键位：与 `clipboardAction` 认可的组合一致（Linux 的复制是 Ctrl+Shift+C，不是 Ctrl+C）。
 * 放在这里而不是 `HelpDialog`：判断与显示是同一份键位表，改一处不会两边对不上。
 */
export function helpKeys(platform: Platform): HelpKeys {
  if (platform === "mac") return { copy: "Cmd+C", paste: "Cmd+V" };
  if (platform === "windows") return { copy: "Ctrl+C", paste: "Ctrl+V" };
  return { copy: "Ctrl+Shift+C", paste: "Ctrl+Shift+V" };
}

/** 只认 C / V 两个键。按 `code` 认：输入法或非英文键盘会把 `key` 报成别的（用户 2026-12-03 的教训）。 */
function letterOf(chord: Chord): "c" | "v" | null {
  if (chord.code === "KeyC") return "c";
  if (chord.code === "KeyV") return "v";
  const key = chord.key.toLowerCase();
  if (key === "c") return "c";
  if (key === "v") return "v";
  return null;
}

/**
 * 本平台终端复制粘贴占用的键（PLAN §4.39.2 固定行），写法同 `keymap/` 的键（`ctrl+shift+c`）：把 C / V 与
 * 各种修饰键组合逐个交给 `clipboardAction`（`hasSelection` 取真：有选区时才复制的 Windows Ctrl+C 也算占用），
 * 不是 `send` 的就是占用。`resolveKeymap` 拿它拒绝把这些键绑给命令（命令会先把它们吞掉）。
 */
export function clipboardChords(platform: Platform): string[] {
  const out: string[] = [];
  for (const letter of ["c", "v"] as const) {
    for (let bits = 0; bits < 16; bits++) {
      const chord: Chord = {
        key: letter,
        code: letter === "c" ? "KeyC" : "KeyV",
        ctrlKey: (bits & 1) !== 0,
        altKey: (bits & 2) !== 0,
        shiftKey: (bits & 4) !== 0,
        metaKey: (bits & 8) !== 0,
      };
      if (clipboardAction(chord, platform, true) === "send") continue;
      const modifiers = [chord.ctrlKey && "ctrl", chord.altKey && "alt", chord.shiftKey && "shift", chord.metaKey && "meta"].filter(Boolean);
      out.push([...modifiers, letter].join("+"));
    }
  }
  return out;
}
