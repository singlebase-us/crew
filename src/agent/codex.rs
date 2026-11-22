//! codex 的启动参数（`codex --help`，codex-cli 0.169）：
//! `-c key=value`（value 先按 TOML 解析，失败才当原文）、`-m <model>`、`--no-daemon`，
//! 末尾 `[PROMPT]`。codex 不支持固定 skill（DESIGN 第 11 条，lint 已拦）。

use super::{Ctx, Launch, Prompt, base};
use crate::error::Result;
use crate::profile::Profile;

pub fn launch(profile: &Profile, prompt: &Prompt, ctx: &Ctx) -> Result<Launch> {
    let mut l = base(ctx)?;
    l.args.push("-c".to_owned());
    l.args.push(format!(
        "developer_instructions={}",
        toml_basic_string(&prompt.system)
    ));
    if let Some(model) = &profile.model {
        l.args.push("-m".to_owned());
        l.args.push(model.clone());
    }
    // 不连共享后台服务：每个员工是独立进程，hc 才能按终端跟踪它。
    l.args.push("--no-daemon".to_owned());
    l.args.extend(profile.args.iter().cloned());
    // `--` 之后才是 PROMPT：codex 有 `-i/--image <FILE>...` 这类可变参数选项，
    // profile.args 以它结尾时会把消息吞成文件名。
    l.args.push("--".to_owned());
    l.args.push(prompt.first_message.clone());
    Ok(l)
}

/// 把任意文本写成单行 TOML 基本字符串。不交给 codex 去“猜”：原文若恰好是合法 TOML
/// （例如以 `[` 开头），不加引号就会被解析成数组之类的别的类型。
pub fn toml_basic_string(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 2);
    out.push('"');
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\u{8}' => out.push_str("\\b"),
            '\u{c}' => out.push_str("\\f"),
            // TOML 基本字符串里不允许出现其余控制字符（含 DEL），一律写成 \uXXXX。
            c if c.is_control() => out.push_str(&format!("\\u{:04X}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent::tests::{ctx, profile, prompt, staff};
    use std::path::Path;

    #[test]
    fn argv_exact_has_no_daemon() {
        let staff = staff();
        let p = profile(
            "codex",
            "model = \"gpt-5.5\"\nargs = [\"-s\", \"workspace-write\", \"-a\", \"never\"]\n",
        );
        let l = launch(&p, &prompt(), &ctx(&staff, Path::new("/n/bin/codex"))).unwrap();
        assert_eq!(l.program, "/n/bin/codex");
        assert_eq!(
            l.args,
            [
                "-c",
                "developer_instructions=\"## 成员规程\\n\\n你是 fe-dev。\"",
                "-m",
                "gpt-5.5",
                "--no-daemon",
                "-s",
                "workspace-write",
                "-a",
                "never",
                "--",
                "任务文件：/w/task.md\n\n做 A。",
            ]
        );
        assert_eq!(l.args.iter().filter(|a| *a == "--no-daemon").count(), 1);
        assert_eq!(l.env.len(), 3, "codex 不加额外环境变量：{:?}", l.env);
    }

    #[test]
    fn developer_instructions_toml_roundtrip() {
        let samples = [
            "普通中文",
            "含 \"双引号\" 和 '单引号'",
            "反斜杠 C:\\path\\to 与 \\n 字面量",
            "多行\n第二行\r\n第三行\t制表",
            "三引号 \"\"\" 与 ''' 都在里面",
            "[以方括号开头] = 像 TOML",
            "[1, 2, 3]",
            "true",
            "控制字符 \u{1} \u{7f} \u{8} \u{c}",
            "",
            "emoji 😀 与组合字符 é",
        ];
        for text in samples {
            let staff = staff();
            let mut pr = prompt();
            pr.system = text.to_owned();
            let l = launch(&profile("codex", ""), &pr, &ctx(&staff, Path::new("/x"))).unwrap();
            let arg = &l.args[1];
            let value = arg.strip_prefix("developer_instructions=").unwrap();
            assert!(!value.contains('\n'), "应是单行：{value:?}");
            // 按 codex 的做法把 `key=value` 当 TOML 解析，必须得到字符串且等于原文。
            let table: toml::Table = toml::from_str(arg).unwrap_or_else(|e| panic!("{arg:?}: {e}"));
            assert_eq!(
                table["developer_instructions"],
                toml::Value::String(text.to_owned()),
                "{arg:?}"
            );
        }
    }
}
