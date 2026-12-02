// 终端自己报出来的目录（PLAN §4.26 交互模型 v2 V3）：提示符出现前，shell integration 会写一条
// `OSC 633 ; P ; Cwd=<转义后的 $PWD>`（crew 的 bash / zsh / fish 钩子，或 VS Code 的脚本），
// 别的终端程序则写 `OSC 7 ; file://<host>/<path>`。读到就当场换标题栏，不用等下一次 `/cwd`。
//
// 这里只有解析，没有副作用：`Engine` 在 xterm 上注册两个 OSC 处理器，拿到目录交给会话服务；
// 处理器一律返回 `false`（不吞序列），认不出的 payload 返回 `null`，终端行为与没装处理器时一样。
//
// 转义规则照 VS Code 的 `__vsc_escape_value`（`shellIntegration-bash.sh`）：`\` → `\\`、`;` → `\x3b`、
// 0x20 以下 → `\xHH`。目录只用于显示，所以只还原，不做校验（起点目录仍以 `/cwd` 的回复为准）。

/** OSC 633 的 `P;Cwd=` 前缀（crew 与 VS Code 的 shell integration 都这么写）。 */
const CWD_633 = "P;Cwd=";

/**
 * `OSC 633 ; P ; Cwd=<值>` 的目录；不是这一项（命令边界 `A` / `B` / `C` / `D`、其它 `P;` 属性）时为 `null`。
 * 值按 VS Code 的转义还原：`\\` 是反斜杠，`\xHH` 是一个字节，其余 `\` 后面跟着什么就照抄什么。
 */
export function cwdFromOsc633(data: string): string | null {
  if (!data.startsWith(CWD_633)) return null;
  const value = data.slice(CWD_633.length);
  let out = "";
  for (let i = 0; i < value.length; i += 1) {
    const ch = value[i];
    if (ch !== "\\" || i + 1 >= value.length) {
      out += ch;
      continue;
    }
    const next = value[i + 1];
    if (next === "\\") {
      out += "\\";
      i += 1;
      continue;
    }
    const hex = value.slice(i + 2, i + 4);
    if (next === "x" && /^[0-9a-fA-F]{2}$/.test(hex)) {
      out += String.fromCharCode(Number.parseInt(hex, 16));
      i += 3;
      continue;
    }
    // 不认识的转义：原样保留（`\` 与后面那个字符都留着），不丢用户的路径。
    out += ch;
  }
  return out;
}

/**
 * `OSC 7 ; file://<host>/<path>` 的目录：只认 `file://`，host 忽略，path 按百分号编码还原。
 * 不是 `file://` 或还原失败（比如 `%zz`）时为 `null`。
 */
export function cwdFromOsc7(data: string): string | null {
  const prefix = "file://";
  if (!data.startsWith(prefix)) return null;
  const rest = data.slice(prefix.length);
  // `file:///w/repo` 的 host 是空的；`file://host/w/repo` 取第一个 `/` 之后。
  const slash = rest.indexOf("/");
  if (slash < 0) return null;
  try {
    return decodeURIComponent(rest.slice(slash));
  } catch {
    return null;
  }
}

/**
 * 任一 OSC 序列里的目录：`ident` 是 OSC 编号（633 或 7），其余编号、以及这两条里不是报目录的 payload
 * 都给 `null`。`Engine` 注册处理器时按这个分流。
 */
export function cwdFromOsc(ident: number, data: string): string | null {
  if (ident === 633) return cwdFromOsc633(data);
  if (ident === 7) return cwdFromOsc7(data);
  return null;
}
