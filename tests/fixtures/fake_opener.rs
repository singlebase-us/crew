//! 假浏览器打开器：把收到的完整 argv 逐行写进 `FAKE_OPEN_LOG`（覆盖写），然后 exit 0。
//!
//! `crew serve --open` 真正启动的打开器（`xdg-open`、`open`、`rundll32.exe`、WSL 的 `wslview`）
//! 在测试里换成这个可执行文件，按平台复制成对应名字放进 PATH 最前面，就能断言完整 argv。

use std::io::Write;

fn main() {
    let Some(log) = std::env::var_os("FAKE_OPEN_LOG") else {
        eprintln!("fake-opener: FAKE_OPEN_LOG is not set");
        std::process::exit(2);
    };
    let mut text = String::new();
    for arg in std::env::args_os() {
        text.push_str(&arg.to_string_lossy());
        text.push('\n');
    }
    let mut file = std::fs::File::create(log).expect("create FAKE_OPEN_LOG");
    file.write_all(text.as_bytes())
        .expect("write FAKE_OPEN_LOG");
}
