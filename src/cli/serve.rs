//! `crew serve`：起本机网页（查看与编辑员工、记忆，招聘、删除员工）。stdout 只打印一行地址（外壳靠它拿地址），其余写 stderr。
//! 网页只给桌面外壳用（DESIGN 第 25 条），默认不打开浏览器；`--open` 只为开发和验证时手动看页面。

use crew::infra::home::CrewHome;
use crew::infra::project::Project;
use crew::serve::{Server, open};
use std::io::Write;
use std::path::Path;

pub fn run(port: u16, open_browser: bool, exit_on_stdin_close: bool) -> crew::Result<()> {
    let home = CrewHome::from_env()?;
    let cwd = std::env::current_dir().map_err(|e| {
        crew::Error::io(
            "read the current directory",
            Path::new("."),
            e,
            "change to a directory that exists and retry",
        )
    })?;
    let project = Project::detect(&cwd)?;
    if let Some(warning) = project.warning() {
        eprintln!("{warning}");
    }

    let server = Server::bind(port, home, project)?;
    if exit_on_stdin_close {
        server.stop_on_eof(std::io::stdin());
    }
    let url = server.url();
    let mut stdout = std::io::stdout().lock();
    writeln!(stdout, "{url}")
        .and_then(|()| stdout.flush())
        .map_err(|e| crew::Error::io("write", Path::new("stdout"), e, "check stdout is open"))?;
    drop(stdout);

    eprintln!(
        "crew: web UI is running at 127.0.0.1:{} (current project {}); press Ctrl-C to quit",
        server.port(),
        cwd.display()
    );
    if open_browser {
        open::spawn(url);
    }
    server.run();
    Ok(())
}
