//! PROFILE.md 模板：按模板种类（普通员工 / Commander）和语言选一份（DESIGN 第 30 条、PLAN §4.32）。
//!
//! 招聘时没有语言参数（用户 2026-12-03）：crew 只按系统语言选默认模板，判断不出时用英文；
//! 和用户语言不符时，由负责招聘的 agent（Commander）招聘后自行改写 PROFILE.md。
//! 模板只许 `{name}` 一个占位符，结构化字段由上岗提示从 profile.toml 现算。

use crate::error::{Error, Result};
use crate::staff::profile::Role;
use serde::Deserialize;

/// 模板语言，也是 `prompts/template/<lang>/` 的目录名。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TemplateLang {
    Cn,
    En,
}

impl TemplateLang {
    pub fn dir(self) -> &'static str {
        match self {
            TemplateLang::Cn => "cn",
            TemplateLang::En => "en",
        }
    }
}

/// 模板种类：`commander` 同时决定 `role = "commander"`。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ProfileTemplate {
    #[default]
    Default,
    Commander,
}

impl ProfileTemplate {
    pub fn name(self) -> &'static str {
        match self {
            ProfileTemplate::Default => "default",
            ProfileTemplate::Commander => "commander",
        }
    }

    pub fn role(self) -> Role {
        match self {
            ProfileTemplate::Default => Role::Staff,
            ProfileTemplate::Commander => Role::Commander,
        }
    }

    /// 模板原文（还没替换 `{name}`）。
    pub fn text(self, lang: TemplateLang) -> &'static str {
        match (self, lang) {
            (ProfileTemplate::Default, TemplateLang::Cn) => {
                include_str!("../../prompts/template/cn/profile/default.md")
            }
            (ProfileTemplate::Default, TemplateLang::En) => {
                include_str!("../../prompts/template/en/profile/default.md")
            }
            (ProfileTemplate::Commander, TemplateLang::Cn) => {
                include_str!("../../prompts/template/cn/profile/commander.md")
            }
            (ProfileTemplate::Commander, TemplateLang::En) => {
                include_str!("../../prompts/template/en/profile/commander.md")
            }
        }
    }

    /// 渲染：只替换 `{name}`。
    pub fn render(self, lang: TemplateLang, name: &str) -> String {
        self.text(lang).replace("{name}", name)
    }
}

/// 网页招聘时带来的界面语言（`zh-CN`、`en`，变更 3：模板语言跟 app 的界面语言走）。`zh` 开头是 `Cn`，
/// `en` 开头是 `En`，别的拒绝：页面只会带这两种，带了别的是页面的 bug，不该悄悄换成别的语言。
pub fn lang_from_ui(tag: &str) -> Result<TemplateLang> {
    let lower = tag.trim().to_ascii_lowercase();
    let primary = lower.split(['-', '_']).next().unwrap_or("");
    match primary {
        "zh" => Ok(TemplateLang::Cn),
        "en" => Ok(TemplateLang::En),
        _ => Err(Error::invalid(
            format!("ui_lang {tag:?} is not a language crew has profile templates for"),
            "send the page's language tag (zh-CN or en), or leave ui_lang out to use the system language",
        )),
    }
}

/// 一个 POSIX locale 值（`zh_CN.UTF-8`、`en_US`、`C.UTF-8`…）对应的模板语言。
/// `C` / `POSIX`（含 `C.UTF-8` 这类带编码的写法）不表示任何语言，返回 `None`；
/// 中文（`zh` 开头）是 `Cn`，其他语言都用 `En`（只有这两套模板）。
pub fn lang_from_locale(value: &str) -> Option<TemplateLang> {
    let language = value
        .split(['.', '@'])
        .next()
        .unwrap_or("")
        .split(['_', '-'])
        .next()
        .unwrap_or("");
    if language.is_empty()
        || language.eq_ignore_ascii_case("c")
        || language.eq_ignore_ascii_case("posix")
        || !language.bytes().all(|b| b.is_ascii_alphabetic())
    {
        return None;
    }
    Some(if language.eq_ignore_ascii_case("zh") {
        TemplateLang::Cn
    } else {
        TemplateLang::En
    })
}

/// Windows 的 UI 语言（`GetUserDefaultUILanguage` 的 LANGID）对应的模板语言：主语言 `LANG_CHINESE`
/// （0x04，简繁都算）是 `Cn`，其余 `En`。
pub fn lang_from_windows_ui(langid: u16) -> TemplateLang {
    const LANG_CHINESE: u16 = 0x04;
    if langid & 0x3ff == LANG_CHINESE {
        TemplateLang::Cn
    } else {
        TemplateLang::En
    }
}

/// 按系统语言选模板语言（纯函数，`var` 读环境变量，`windows_ui` 是 Windows 的 UI 语言）。
///
/// - 原生 Windows（`windows_ui` 有值）：看系统 UI 语言。
/// - 其余（Linux / WSL / macOS）：按 POSIX 的优先级取 `LC_ALL` > `LC_MESSAGES` > `LANG` 里**第一个非空**的值，
///   由它决定；它是 `C` / `POSIX`（WSL 常见的 `C.UTF-8`）时判断不出。
/// - 判断不出就用英文。WSL 里不去问 Windows 的语言：那要起 Windows 进程，为一次招聘不值；模板语言不对时
///   由负责招聘的 agent 改写（PLAN §4.32）。
pub fn detect_lang(var: impl Fn(&str) -> Option<String>, windows_ui: Option<u16>) -> TemplateLang {
    if let Some(langid) = windows_ui {
        return lang_from_windows_ui(langid);
    }
    ["LC_ALL", "LC_MESSAGES", "LANG"]
        .iter()
        .find_map(|key| var(key).filter(|v| !v.is_empty()))
        .and_then(|value| lang_from_locale(&value))
        .unwrap_or(TemplateLang::En)
}

/// 本进程所在系统的模板语言（[`detect_lang`] 接上真实环境）。
pub fn os_lang() -> TemplateLang {
    detect_lang(|key| std::env::var(key).ok(), windows_ui_language())
}

#[cfg(windows)]
fn windows_ui_language() -> Option<u16> {
    Some(crate::infra::sys::ui_language())
}

#[cfg(not(windows))]
fn windows_ui_language() -> Option<u16> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn env<'a>(pairs: &'a [(&'a str, &'a str)]) -> impl Fn(&str) -> Option<String> + 'a {
        move |key| {
            pairs
                .iter()
                .find(|(k, _)| *k == key)
                .map(|(_, v)| (*v).to_owned())
        }
    }

    #[test]
    fn locale_values_map_to_template_languages() {
        for (value, lang) in [
            ("zh_CN.UTF-8", Some(TemplateLang::Cn)),
            ("zh_TW", Some(TemplateLang::Cn)),
            ("zh", Some(TemplateLang::Cn)),
            ("en_US.UTF-8", Some(TemplateLang::En)),
            ("fr_FR@euro", Some(TemplateLang::En)),
            ("C", None),
            ("C.UTF-8", None),
            ("POSIX", None),
            ("", None),
            ("/usr/lib/locale", None),
        ] {
            assert_eq!(lang_from_locale(value), lang, "{value:?}");
        }
    }

    /// LC_ALL > LC_MESSAGES > LANG，第一个非空的说了算；它是 C 时不再往后看，回落到英文。
    #[test]
    fn os_language_follows_posix_precedence_and_falls_back_to_english() {
        let cases: &[(&[(&str, &str)], TemplateLang)] = &[
            (&[("LANG", "zh_CN.UTF-8")], TemplateLang::Cn),
            (
                &[("LC_MESSAGES", "zh_CN.UTF-8"), ("LANG", "en_US.UTF-8")],
                TemplateLang::Cn,
            ),
            (
                &[("LC_ALL", "en_US.UTF-8"), ("LC_MESSAGES", "zh_CN.UTF-8")],
                TemplateLang::En,
            ),
            (&[("LC_ALL", ""), ("LANG", "zh_CN.UTF-8")], TemplateLang::Cn),
            (
                &[("LC_ALL", "C.UTF-8"), ("LANG", "zh_CN.UTF-8")],
                TemplateLang::En,
            ),
            (&[("LANG", "C.UTF-8")], TemplateLang::En),
            (&[], TemplateLang::En),
        ];
        for (vars, lang) in cases {
            assert_eq!(detect_lang(env(vars), None), *lang, "{vars:?}");
        }
    }

    /// 原生 Windows 看系统 UI 语言，不看环境变量（Git Bash 之类会自己设 LANG）。
    #[test]
    fn windows_uses_the_ui_language() {
        let lang = [("LANG", "en_US.UTF-8")];
        assert_eq!(detect_lang(env(&lang), Some(0x0804)), TemplateLang::Cn);
        assert_eq!(detect_lang(env(&lang), Some(0x0404)), TemplateLang::Cn);
        assert_eq!(detect_lang(env(&[]), Some(0x0409)), TemplateLang::En);
        assert_eq!(detect_lang(env(&[]), Some(0x0411)), TemplateLang::En);
    }

    /// 四份模板都只用 `{name}`，开头是 `# {name}`，不抄 profile.toml 的字段（DESIGN 第 30 条）。
    #[test]
    fn templates_use_only_the_name_placeholder() {
        for template in [ProfileTemplate::Default, ProfileTemplate::Commander] {
            for lang in [TemplateLang::Cn, TemplateLang::En] {
                let text = template.text(lang);
                let where_ = format!("{}/{}", lang.dir(), template.name());
                assert!(text.starts_with("# {name}\n"), "{where_}");
                let rest = text.replace("{name}", "");
                assert!(!rest.contains('{'), "{where_}: only {{name}} is allowed");
                assert_eq!(template.render(lang, "boss").lines().next(), Some("# boss"));
            }
        }
        assert!(
            ProfileTemplate::Default
                .text(TemplateLang::Cn)
                .contains("一句话职责")
        );
        assert!(
            ProfileTemplate::Default
                .text(TemplateLang::En)
                .contains("One-line role")
        );
    }

    #[test]
    fn ui_language_tags_pick_the_template_and_others_are_refused() {
        assert_eq!(lang_from_ui("zh-CN").unwrap(), TemplateLang::Cn);
        assert_eq!(lang_from_ui("zh-TW").unwrap(), TemplateLang::Cn);
        assert_eq!(lang_from_ui("en").unwrap(), TemplateLang::En);
        assert_eq!(lang_from_ui("en-US").unwrap(), TemplateLang::En);
        for bad in ["fr", "", "cn", "x-zh"] {
            let err = lang_from_ui(bad).unwrap_err();
            assert_eq!(err.kind(), crate::ErrorKind::Invalid, "{bad:?}");
            assert!(err.hint().contains("zh-CN or en"), "{bad:?}");
        }
    }

    #[test]
    fn commander_template_makes_a_commander() {
        assert_eq!(ProfileTemplate::Commander.role(), Role::Commander);
        assert_eq!(ProfileTemplate::Default.role(), Role::Staff);
        assert_eq!(ProfileTemplate::default(), ProfileTemplate::Default);
    }
}
