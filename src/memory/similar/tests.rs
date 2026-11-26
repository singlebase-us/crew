use super::*;
use crate::memory::Entry;
use chrono::NaiveDate;

fn date(day: &str) -> NaiveDate {
    NaiveDate::parse_from_str(day, "%Y-%m-%d").unwrap()
}

fn entry(id: &str, text: &str) -> Entry {
    Entry {
        id: id.to_owned(),
        title: None,
        text: text.to_owned(),
        project: None,
        source: None,
        created: date("2026-11-20"),
        until: None,
        pinned: false,
    }
}

// 真实记忆里的两对同义改写（ADR 0001 的回放样来源）。
const TRAY_A: &str = "Windows 上打开 tray-icon 托盘菜单：向 class tray_icon_app 窗口 PostMessage 6002, lParam=0x205；轮询 #32768（不要求可见）后 PrintWindow 截图，MN_GETHMENU+GetMenuStringW 读项";
const TRAY_B: &str = "Windows 托盘菜单（muda TrackPopupMenu TPM_RETURNCMD）用 PostMessage/keybd_event 发按键选不中项；要用 PostMessage 6002 打开后按 #32768 窗口矩形 SetCursorPos+mouse_event 真点（脚本 verify-crew traychoose.ps1）";
const PS_A: &str = "Windows 实机跑 verify-crew 的 ps1：PowerShell 5.1 按 ANSI 读无 BOM 的 UTF-8 脚本，中文注释会吞掉下一行；拷到 Windows 侧后先给每个 .ps1 加 UTF-8 BOM 再执行。";
const PS_B: &str = "Windows PowerShell 5.1 没有 UTF-8 BOM 时按 ANSI 读 .ps1，中文注释会把下一行吞进注释——给 Windows 脚本写中文注释必须带 BOM，并用脚本检查（verify-crew 的 check-ps1-bom.sh 是现成例子）。";

#[test]
fn cjk_bigrams_and_ascii_tokens() {
    let set = tokens("Use the FS_util-2 路径，单个字：龙");
    let got: Vec<&str> = set.iter().map(String::as_str).collect();
    assert_eq!(
        got,
        ["2", "fs_util", "the", "use", "个字", "单个", "路径", "龙"]
    );
}

#[test]
fn paraphrase_pair_scores_at_least_candidate_threshold() {
    for (a, b) in [(TRAY_A, TRAY_B), (PS_A, PS_B)] {
        let score = score(a, b, &[a, b]);
        assert!(
            score >= CANDIDATE_THRESHOLD,
            "paraphrase scored {score:.3}, want >= {CANDIDATE_THRESHOLD}"
        );
    }
}

#[test]
fn unrelated_pair_below_candidate_threshold() {
    for (a, b) in [
        (
            "Windows 托盘菜单要真点",
            "rust 的 cargo clippy 用 -D warnings",
        ),
        ("命令 ls 用 command", "PowerShell 5.1 读 BOM"),
    ] {
        let score = score(a, b, &[a, b]);
        assert!(
            score < CANDIDATE_THRESHOLD,
            "unrelated pair scored {score:.3}, want < {CANDIDATE_THRESHOLD}"
        );
    }
}

#[test]
fn exact_readd_scores_one() {
    let text = "用 command ls 绕过失效的 lsd 别名";
    let score = score(text, text, &[text, "rust 的 cargo clippy 用 -D warnings"]);
    assert!((score - 1.0).abs() < 1e-12, "score {score}");
}

#[test]
fn compare_text_puts_title_before_text() {
    let mut e = entry("0001", "正文");
    assert_eq!(compare_text(&e), "正文");
    e.title = Some(" 写脚本 ".to_owned());
    assert_eq!(compare_text(&e), "写脚本\n正文");
}

#[test]
fn candidates_are_sorted_and_include_every_match() {
    let entries = vec![
        entry(
            "0001",
            "Windows 托盘菜单要 PostMessage 6002 真点 #32768（第一版，先试试）",
        ),
        entry(
            "0002",
            "Windows 托盘菜单要 PostMessage 6002 真点（第二版，另加一句无关的说明：脚本在 tools 目录）",
        ),
        entry("0003", "Windows 托盘菜单要 PostMessage 6002"),
        entry("0004", "Windows 托盘菜单"),
        entry("0005", "rust 的 cargo clippy 用 -D warnings"),
    ];
    let new = entry("0006", "Windows 托盘菜单要 PostMessage 6002 真点 #32768");
    let found = candidates(&new, &entries, CANDIDATE_THRESHOLD);
    // 四条都在阈值以上：都返回，不在这里截断（截断是展示时的事）。
    assert_eq!(found.len(), 4);
    assert_eq!(found[0].id, "0003");
    assert_eq!(found[0].title, None);
    assert!(found.windows(2).all(|pair| pair[0].score >= pair[1].score));
    assert!(found.iter().all(|c| c.score >= CANDIDATE_THRESHOLD));
    assert!(found.iter().all(|c| c.id != "0005"));
}
