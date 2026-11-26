//! 多进程同时写同一员工的记忆：StaffLock 必须让所有写入串行化，
//! 一条都不丢、日志与 memory.toml 一致、不留临时文件。

mod common;

use common::Sandbox;
use crew::memory::{MAX_ENTRIES, Memory};
use std::collections::HashSet;

const WORKERS: usize = 8;
const ADDS_PER_WORKER: usize = 10;

#[test]
fn parallel_adds_all_kept() {
    assert_eq!(
        WORKERS * ADDS_PER_WORKER,
        MAX_ENTRIES,
        "测试设计为正好写满额度"
    );
    let sb = Sandbox::new();
    let staff_dir = sb.add_staff(
        "fe-dev",
        "name = \"fe-dev\"\nagent = \"pi\"\nscope = \"global\"\n",
    );

    // 8 个线程各自串行启动 5 个 crew 进程，任意时刻最多 8 个进程在争同一把锁。
    let ops: Vec<String> = std::thread::scope(|scope| {
        let handles: Vec<_> = (0..WORKERS)
            .map(|w| {
                let sb = &sb;
                scope.spawn(move || {
                    (0..ADDS_PER_WORKER)
                        .map(|i| {
                            // 每条内容互不相似，免得被写入查重拒绝：这个测试验的是锁，不是查重。
                            let text = format!("worker{w}item{i}");
                            let out = sb.run(&["mem", "fe-dev", "add", "--title", &text, &text]);
                            out.assert_code(0);
                            out.stdout.trim().to_owned()
                        })
                        .collect::<Vec<_>>()
                })
            })
            .collect();
        handles
            .into_iter()
            .flat_map(|h| h.join().expect("worker 线程 panic"))
            .collect()
    });

    let toml = std::fs::read_to_string(staff_dir.join("memory.toml")).unwrap();
    let memory = Memory::parse(&toml).expect("memory.toml 能被解析");
    assert_eq!(memory.entries.len(), MAX_ENTRIES);
    let ids: HashSet<&str> = memory.entries.iter().map(|e| e.id.as_str()).collect();
    assert_eq!(ids.len(), MAX_ENTRIES, "id 不重复");
    let texts: HashSet<&str> = memory.entries.iter().map(|e| e.text.as_str()).collect();
    assert_eq!(texts.len(), MAX_ENTRIES, "每次 add 的内容都在");

    let log_path = staff_dir.join("memory.log");
    let log = std::fs::read_to_string(&log_path).unwrap();
    assert_eq!(log.lines().count(), MAX_ENTRIES);
    let mut logged_ops = HashSet::new();
    let mut logged_ids = HashSet::new();
    for line in log.lines() {
        let record: serde_json::Value = serde_json::from_str(line).expect("日志每行都是完整 JSON");
        assert_eq!(record["action"], "add");
        logged_ops.insert(record["op"].as_str().unwrap().to_owned());
        logged_ids.insert(record["id"].as_str().unwrap().to_owned());
    }
    let printed_ops: HashSet<String> = ops.into_iter().collect();
    assert_eq!(logged_ops, printed_ops, "stdout 的 op 与日志一一对应");
    assert_eq!(logged_ids.len(), MAX_ENTRIES);
    assert!(ids.iter().all(|id| logged_ids.contains(*id)));

    // 第 81 次被额度拒绝，两个文件的字节都不变。
    let log_bytes = std::fs::read(&log_path).unwrap();
    let toml_bytes = std::fs::read(staff_dir.join("memory.toml")).unwrap();
    let out = sb.run(&["mem", "fe-dev", "add", "--title", "第 81 条", "第 81 条"]);
    out.assert_refused_with_hint();
    assert!(out.stderr.contains("retire"), "{}", out.stderr);
    assert_eq!(std::fs::read(&log_path).unwrap(), log_bytes);
    assert_eq!(
        std::fs::read(staff_dir.join("memory.toml")).unwrap(),
        toml_bytes
    );

    let leftovers: Vec<String> = std::fs::read_dir(&staff_dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|name| name.contains(".tmp-"))
        .collect();
    assert!(leftovers.is_empty(), "残留临时文件：{leftovers:?}");
}
