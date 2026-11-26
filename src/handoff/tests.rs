use super::*;
use crate::infra::home::{CrewHome, StaffName};

#[test]
fn extracts_section() {
    let text = "# 报告\n\n## 结论\n好\n\n## 交接\n做完 A。\n\n### 细节\n- x\n\n## 记忆候选\n- 无\n";
    assert_eq!(extract_section(text).unwrap(), "做完 A。\n\n### 细节\n- x");

    let text = "```md\n## 交接\n假的\n```\n## 交接\n真的\n```md\n## 结论\n# 代码里的标题\n```\n尾部。\n## 记忆候选\n- 无\n";
    assert_eq!(
        extract_section(text).unwrap(),
        "真的\n```md\n## 结论\n# 代码里的标题\n```\n尾部。"
    );

    assert_eq!(extract_section("没有该节\n").unwrap(), "没有该节");
}

#[test]
fn headings_without_handoff_section_refused() {
    for text in [
        "# 报告\n\n## 结论\n好\n",
        "## 记忆候选\n- 无\n",
        "## 交接以外的节\n内容\n",
    ] {
        let err = extract_section(text).unwrap_err();
        assert_eq!(err.kind(), crate::ErrorKind::Invalid);
        assert!(
            err.message().contains("no handoff section"),
            "{}",
            err.message()
        );
        assert!(err.hint().contains("member protocol"), "{}", err.hint());
    }
}

#[test]
fn plain_text_without_level_two_headings_is_whole_handoff() {
    assert_eq!(
        extract_section("第一行\n### 只是三级标题\n第二行\n").unwrap(),
        "第一行\n### 只是三级标题\n第二行"
    );
    assert_eq!(
        extract_section("```md\n## 交接\n假的\n```\n纯文本\n").unwrap(),
        "```md\n## 交接\n假的\n```\n纯文本"
    );
}

#[test]
fn clear_forms() {
    for marker in [
        "- 无",
        "- 无。",
        "- （无）",
        "- none",
        "- None",
        "无",
        "无。",
        "（无）",
        "none",
        " \n\t",
    ] {
        assert!(is_clear(marker), "{marker:?} 应表示清除");
    }
    for line in [
        "无法复现 bug #12，需要日志。",
        "无交接，但 b.py 尚未测试。",
        "无需额外操作；但 b.py 尚未测试。",
        "无待办事项。",
        "- 暂无",
        "- (无)",
        "- 无\n- 还有一条",
    ] {
        assert!(!is_clear(line), "{line:?} 不应表示清除");
    }
}

/// 临时数据目录 + 已存在的员工目录 + 该员工的锁 + 一个真实存在的项目目录。
struct Fixture {
    _tmp: tempfile::TempDir,
    home: CrewHome,
    paths: StaffPaths,
    lock: StaffLock,
    project: Project,
}

fn fixture() -> Fixture {
    let tmp = tempfile::tempdir().unwrap();
    let home = CrewHome::at(tmp.path().canonicalize().unwrap()).unwrap();
    let staff = StaffName::parse("fe-dev").unwrap();
    let paths = home.staff(&staff);
    fsutil::create_dir_all(paths.dir()).unwrap();
    let lock = StaffLock::acquire(&home, &staff).unwrap();
    let root = home.root().join("proj");
    std::fs::create_dir_all(&root).unwrap();
    let project = Project::new(&root, &root);
    Fixture {
        _tmp: tmp,
        home,
        paths,
        lock,
        project,
    }
}

fn dir_entries(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

#[test]
fn key_collision_refuses() {
    let f = fixture();
    fsutil::create_dir_all(&f.paths.handoffs_dir()).unwrap();
    let current = f.paths.handoff(f.project.key()).unwrap();
    let other = crate::testutil::native("/home/u/other-project");
    let text = render(&other, "旧的交接。");
    fsutil::write_atomic(&current, text.as_bytes()).unwrap();

    let err = load(&f.paths, &f.project).unwrap_err();
    assert_eq!(err.kind(), crate::ErrorKind::Refused);
    assert!(err.hint().contains("keys collide"), "{}", err.hint());
    assert!(err.message().contains(&other.display().to_string()));
    assert!(
        err.message()
            .contains(&f.project.root().display().to_string())
    );

    // 写入也要拒绝，不能把另一个项目的交接轮转后覆盖掉。
    let err = save_locked(&f.paths, &f.lock, &f.project, "新的交接。").unwrap_err();
    assert_eq!(err.kind(), crate::ErrorKind::Refused);
    assert_eq!(std::fs::read_to_string(&current).unwrap(), text);
    assert!(!f.paths.handoff_prev(f.project.key()).unwrap().exists());
}

#[test]
fn save_writes_header_and_rotates_prev() {
    let f = fixture();
    let key = f.project.key();

    let first = save_locked(&f.paths, &f.lock, &f.project, "## 交接\n第一版。\n").unwrap();
    assert!(first.written && !first.rotated);
    assert_eq!(first.prev, None);
    let text = std::fs::read_to_string(first.path.as_ref().unwrap()).unwrap();
    assert_eq!(
        text,
        format!(
            "<!-- crew:project {} -->\n\n第一版。\n",
            f.project.root().display()
        )
    );

    let second = save_locked(&f.paths, &f.lock, &f.project, "## 交接\n第二版。\n").unwrap();
    assert!(second.written && second.rotated);
    assert_eq!(
        std::fs::read_to_string(second.prev.as_ref().unwrap()).unwrap(),
        text
    );
    let loaded = load(&f.paths, &f.project).unwrap().unwrap();
    assert_eq!(loaded.body, "第二版。");
    let second_text = std::fs::read_to_string(f.paths.handoff(key).unwrap()).unwrap();

    let cleared = save_locked(&f.paths, &f.lock, &f.project, "## 交接\n- 无\n").unwrap();
    assert!(cleared.cleared && cleared.rotated && !cleared.written);
    assert!(!f.paths.handoff(key).unwrap().exists());
    assert_eq!(
        std::fs::read_to_string(cleared.prev.as_ref().unwrap()).unwrap(),
        second_text
    );
    assert!(load(&f.paths, &f.project).unwrap().is_none());
    assert_eq!(
        dir_entries(&f.paths.handoffs_dir()),
        [format!("{key}.prev.md")]
    );
}

#[test]
fn failed_write_keeps_current_handoff() {
    let f = fixture();
    let current = f.paths.handoff(f.project.key()).unwrap();
    let prev = f.paths.handoff_prev(f.project.key()).unwrap();
    save_locked(&f.paths, &f.lock, &f.project, "第一版。").unwrap();
    let original = std::fs::read_to_string(&current).unwrap();

    // 第二步（替换当前文件）失败：旧实现先 rename 当前文件，这时当前文件会消失。
    let err = save_with(
        &f.paths,
        &f.lock,
        &f.project,
        "第二版。",
        |path, bytes| {
            if path == current {
                Err(Error::io(
                    "替换",
                    path,
                    std::io::Error::from(std::io::ErrorKind::StorageFull),
                    "测试注入",
                ))
            } else {
                fsutil::write_atomic(path, bytes)
            }
        },
    )
    .unwrap_err();
    assert_eq!(err.kind(), crate::ErrorKind::Io);
    assert_eq!(std::fs::read_to_string(&current).unwrap(), original);
    assert_eq!(std::fs::read_to_string(&prev).unwrap(), original);
    assert_eq!(
        load(&f.paths, &f.project).unwrap().unwrap().body,
        "第一版。"
    );

    // 第一步（复制 .prev.md）失败：两个文件都不变。
    std::fs::remove_file(&prev).unwrap();
    let err = save_with(&f.paths, &f.lock, &f.project, "第三版。", |path, _| {
        Err(Error::io(
            "写入",
            path,
            std::io::Error::from(std::io::ErrorKind::StorageFull),
            "测试注入",
        ))
    })
    .unwrap_err();
    assert_eq!(err.kind(), crate::ErrorKind::Io);
    assert_eq!(std::fs::read_to_string(&current).unwrap(), original);
    assert!(!prev.exists());
}

#[cfg(unix)]
#[test]
fn readonly_handoffs_dir_keeps_current_handoff() {
    use std::os::unix::fs::PermissionsExt;
    let f = fixture();
    let current = f.paths.handoff(f.project.key()).unwrap();
    save_locked(&f.paths, &f.lock, &f.project, "第一版。").unwrap();
    let original = std::fs::read_to_string(&current).unwrap();
    let dir = f.paths.handoffs_dir();
    std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o555)).unwrap();

    // root 不受目录权限约束，构造不出失败场景。
    let probe = dir.join("probe");
    let enforced = std::fs::File::create(&probe).is_err();
    let _ = std::fs::remove_file(&probe);
    let result = save_locked(&f.paths, &f.lock, &f.project, "第二版。");
    std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o755)).unwrap();

    assert!(enforced, "当前用户能写只读目录（root？），无法验证失败路径");
    assert_eq!(result.unwrap_err().kind(), crate::ErrorKind::Io);
    assert_eq!(std::fs::read_to_string(&current).unwrap(), original);
    assert_eq!(dir_entries(&dir), [format!("{}.md", f.project.key())]);
}

#[test]
fn save_requires_lock_of_same_staff() {
    let f = fixture();
    let other = StaffName::parse("other").unwrap();
    fsutil::create_dir_all(f.home.staff(&other).dir()).unwrap();
    let other_lock = StaffLock::acquire(&f.home, &other).unwrap();
    let err = save_locked(&f.paths, &other_lock, &f.project, "内容。").unwrap_err();
    assert_eq!(err.kind(), crate::ErrorKind::Usage);
    assert!(!f.paths.handoffs_dir().exists());
}

#[test]
fn over_8000_refused_without_writing() {
    let f = fixture();
    let body = "字".repeat(MAX_CHARS + 1);
    let err = save_locked(&f.paths, &f.lock, &f.project, &body).unwrap_err();
    assert_eq!(err.kind(), crate::ErrorKind::Invalid);
    assert!(err.message().contains("8001"), "{}", err.message());
    assert!(!f.paths.handoff(f.project.key()).unwrap().exists());
}

#[test]
fn save_if_checks_version_under_lock() {
    let f = fixture();
    let current = f.paths.handoff(f.project.key()).unwrap();
    save_if_locked(
        &f.paths,
        &f.lock,
        &f.project,
        "第一版。",
        crate::infra::version::ABSENT,
    )
    .unwrap();
    let first = std::fs::read(&current).unwrap();

    let err = save_if_locked(
        &f.paths,
        &f.lock,
        &f.project,
        "第二版。",
        crate::infra::version::ABSENT,
    )
    .unwrap_err();
    assert_eq!(err.kind(), crate::ErrorKind::Conflict);
    assert!(
        err.message()
            .contains("handoff was modified elsewhere after it was read"),
        "{}",
        err.message()
    );
    assert_eq!(std::fs::read(&current).unwrap(), first);
    assert!(!f.paths.handoff_prev(f.project.key()).unwrap().exists());

    let v1 = crate::infra::version::of_bytes(&first);
    let written = save_if_locked(&f.paths, &f.lock, &f.project, "第二版。", &v1).unwrap();
    assert!(written.rotated);
}

/// 公开的 `save` 自己拿锁：别处持锁时它等着，什么都不写；锁一放就写入。
#[test]
fn save_waits_while_staff_lock_held() {
    let f = fixture();
    let staff = f.paths.name().clone();
    let current = f.paths.handoff(f.project.key()).unwrap();
    std::thread::scope(|scope| {
        let writer = scope.spawn(|| save(&f.home, &staff, &f.project, "第一版。"));
        std::thread::sleep(std::time::Duration::from_millis(300));
        assert!(!writer.is_finished(), "持锁期间 save 不应返回");
        assert!(!current.exists());
        drop(f.lock);
        let written = writer.join().unwrap().unwrap();
        assert!(written.written && !written.rotated);
    });
    assert_eq!(
        load(&f.paths, &f.project).unwrap().unwrap().body,
        "第一版。"
    );
}

/// 两次并发写入互斥：都成功，恰好一次轮转，`.prev.md` 是先写的那一版。
#[test]
fn concurrent_saves_are_serialized() {
    let Fixture {
        _tmp,
        home,
        paths,
        lock,
        project,
    } = fixture();
    drop(lock);
    let staff = paths.name().clone();
    let barrier = std::sync::Barrier::new(2);
    let results: Vec<Written> = std::thread::scope(|scope| {
        let writers: Vec<_> = ["甲。", "乙。"]
            .into_iter()
            .map(|text| {
                let (home, staff, project, barrier) = (&home, &staff, &project, &barrier);
                scope.spawn(move || {
                    barrier.wait();
                    save(home, staff, project, text).unwrap()
                })
            })
            .collect();
        writers.into_iter().map(|w| w.join().unwrap()).collect()
    });
    assert_eq!(results.iter().filter(|w| w.rotated).count(), 1);
    let last = load(&paths, &project).unwrap().unwrap().body;
    let prev = std::fs::read_to_string(paths.handoff_prev(project.key()).unwrap()).unwrap();
    let first = if last == "甲。" { "乙。" } else { "甲。" };
    assert!(["甲。", "乙。"].contains(&last.as_str()), "{last}");
    assert!(prev.ends_with(&format!("\n\n{first}\n")), "{prev}");
}

/// 公开的 `save_if` 自己拿锁并在锁内核对版本：旧版本号冲突，什么都不写。
#[test]
fn save_if_takes_lock_and_checks_version() {
    let Fixture {
        _tmp,
        home,
        paths,
        lock,
        project,
    } = fixture();
    drop(lock);
    let staff = paths.name().clone();
    let absent = crate::infra::version::ABSENT;
    save_if(&home, &staff, &project, "第一版。", absent).unwrap();
    let current = paths.handoff(project.key()).unwrap();
    let first = std::fs::read(&current).unwrap();
    let err = save_if(&home, &staff, &project, "第二版。", absent).unwrap_err();
    assert_eq!(err.kind(), crate::ErrorKind::Conflict);
    assert_eq!(std::fs::read(&current).unwrap(), first);
    let v1 = crate::infra::version::of_bytes(&first);
    assert!(
        save_if(&home, &staff, &project, "- 无", &v1)
            .unwrap()
            .cleared
    );
    assert!(!current.exists());
}

#[test]
fn mentioned_branches_takes_quoted_or_after_colon() {
    let text = "工作目录 /w，分支 `v2-accept`（基于 main）。\n\
        分支：feat/desktop-bundle。\n\
        merged branch `fix/a`; branch: chore-b.\n\
        分支 v2-accept 已合并。\n\
        分支已合并，branch -d 删掉；branches `no`；subbranch `no2`；分支 `..x`；分支：123。\n\
        branch name 不算；未闭合 branch `oops\n";
    assert_eq!(
        mentioned_branches(text),
        ["v2-accept", "feat/desktop-bundle", "fix/a", "chore-b"]
    );
    assert!(mentioned_branches("没有提到。").is_empty());
}

#[test]
fn header_root_reads_absolute_path() {
    let root = if cfg!(windows) {
        r"C:\w\repo"
    } else {
        "/w/repo"
    };
    let text = format!("<!-- crew:project {root} -->\n\n正文\n");
    assert_eq!(header_root(&text), Some(PathBuf::from(root)));
    assert_eq!(header_root("<!-- crew:project rel -->\n"), None);
    assert_eq!(header_root("正文\n"), None);
}
