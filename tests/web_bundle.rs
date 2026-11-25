//! 前端产物（`web/dist/`）必须符合 PLAN §2「前端构建规则」与 §4.9：
//!
//! - 文件名固定：`index.html`、`app.js`、`app.css`，只有一个 js 文件（`src/serve/` 用
//!   `include_str!` 嵌入，路由也只有这三个）；
//! - CSP 是 `default-src 'self'`，所以产物里不能有内联脚本（modulepreload polyfill 会插一段）、
//!   不能有内联事件处理属性；
//! - 首页 meta 里留着 nonce 占位符，由 `serve` 每次响应替换。
//!
//! 产物不入库，跑测试前要有 `make web`（`make test` / `make check` 会自动先跑）。

const INDEX_HTML: &str = include_str!("../web/dist/index.html");
const APP_JS: &str = include_str!("../web/dist/app.js");
const APP_CSS: &str = include_str!("../web/dist/app.css");
const LICENSES: &str = include_str!("../web/LICENSES.txt");

#[test]
fn index_html_loads_external_js_and_css() {
    assert!(
        INDEX_HTML.contains("src=\"/app.js\""),
        "首页必须引用 /app.js：{INDEX_HTML}"
    );
    assert!(
        INDEX_HTML.contains("href=\"/app.css\""),
        "首页必须引用 /app.css：{INDEX_HTML}"
    );
    assert!(
        INDEX_HTML.contains("<div id=\"root\">"),
        "首页要有 React 的挂载点：{INDEX_HTML}"
    );
}

/// `default-src 'self'` 下任何内联 `<script>` 都会被拦，页面直接白屏。
#[test]
fn index_html_has_no_inline_script() {
    let mut rest = INDEX_HTML;
    while let Some(start) = rest.find("<script") {
        let after = &rest[start..];
        let end = after.find("</script>").expect("脚本标签没有闭合");
        let tag = &after[..end];
        assert!(
            tag.contains("src="),
            "首页里有内联脚本，CSP default-src 'self' 会拦掉它：{tag}"
        );
        rest = &after[end + "</script>".len()..];
    }
}

/// 内联事件属性（onclick=…）与行内 style 属性同样被 CSP 拦；React 用 addEventListener
/// 和 CSSOM，不会产生它们。
#[test]
fn index_html_has_no_inline_attributes() {
    for attr in ["onclick=", "onload=", "onerror=", " style="] {
        assert!(
            !INDEX_HTML.contains(attr),
            "首页里不能有内联事件属性 {attr}：{INDEX_HTML}"
        );
    }
}

/// 首页的 style nonce 由 serve 每次响应替换（PLAN §4.9），产物里必须是占位符。
#[test]
fn index_html_keeps_nonce_slot() {
    assert!(
        INDEX_HTML.contains("<meta name=\"crew-style-nonce\" content=\"__CREW_STYLE_NONCE__\">"),
        "首页缺少 nonce 占位符：{INDEX_HTML}"
    );
}

/// CodeMirror 现在是 npm 依赖、打进 app.js，所以只需要一个 js 文件，且不该再有 vendor 路由。
#[test]
fn app_js_bundles_codemirror() {
    assert!(
        APP_JS.contains("cm-editor"),
        "app.js 里应该有 CodeMirror（PLAN §4.9 的实时预览编辑器）"
    );
    assert!(
        APP_JS.contains("crew-style-nonce"),
        "app.js 里应该读 style nonce 交给 EditorView.cspNonce"
    );
    assert!(
        APP_JS.contains("md-heading"),
        "app.js 里应该有 Markdown 的语法高亮（HighlightStyle 的类名在 app.css 里）"
    );
    assert!(!APP_CSS.is_empty(), "app.css 不能是空的");
}

/// 打包器把版权注释删掉了，MIT 要求随分发带上声明：`make web` 会从模块图收集
/// 打进产物的包，把许可证原文写进 `web/LICENSES.txt`（入库）。这里只确认几个
/// 关键包在里面，防止有人把生成插件去掉后悄无声息地丢了许可声明。
#[test]
fn licenses_cover_bundled_packages() {
    for pkg in [
        "react@",
        "react-dom@",
        "@codemirror/view@",
        "@lezer/markdown@",
    ] {
        assert!(
            LICENSES.contains(&format!("==== {pkg}")),
            "web/LICENSES.txt 缺少 {pkg} 的许可证原文（改完依赖要重新 make web）"
        );
    }
}

/// 从 agent-flow（MIT）移植到 `web/src/flow/ported/` 的代码也要随产物带上声明（PLAN §4.16）：
/// `licenses()` 按同目录的 `ORIGIN` + `LICENSE` 写进 `web/LICENSES.txt`。
#[test]
fn licenses_cover_ported_agent_flow() {
    assert!(
        LICENSES.contains("==== herdr-agent-flow@1201a7c"),
        "web/LICENSES.txt 缺少 herdr-agent-flow 的段落（web/src/flow/ported/ 要有 ORIGIN 与 LICENSE，改完重新 make web）"
    );
    assert!(
        LICENSES.contains("MarcozVD"),
        "web/LICENSES.txt 里 herdr-agent-flow 的段落应含 LICENSE 原文（Copyright (c) 2026 MarcozVD）"
    );
}
