//! `crew serve`：起本机网页（查看与编辑员工、记忆、交接，招聘、归档）。stdout 只打印一行地址（外壳靠它拿地址），其余写 stderr。

use crew::infra::home::CrewHome;
use crew::infra::project::Project;
use crew::serve::{Server, open};
use std::io::Write;
use std::path::Path;

pub fn run(port: u16, no_open: bool, exit_on_stdin_close: bool) -> crew::Result<()> {
    let home = CrewHome::from_env()?;
    let cwd = std::env::current_dir().map_err(|e| {
        crew::Error::io(
            "读取当前目录",
            Path::new("."),
            e,
            "切换到一个存在的目录后重试",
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
        .map_err(|e| crew::Error::io("写 stdout", Path::new("-"), e, "确认 stdout 没有被关闭"))?;
    drop(stdout);

    eprintln!(
        "crew: 网页已在 127.0.0.1:{} 上运行（当前项目 {}），Ctrl-C 退出",
        server.port(),
        cwd.display()
    );
    if !no_open {
        open::spawn(url);
    }
    server.run();
    Ok(())
}
