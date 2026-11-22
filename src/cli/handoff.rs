use crew::fsutil::StaffLock;
use crew::handoff::Written;
use crew::home::{CrewHome, StaffName};
use crew::project::Project;
use std::io::Read;
use std::path::Path;

pub fn run(staff: &str, from: &str, cwd: Option<&Path>, json: bool) -> crew::Result<()> {
    let home = CrewHome::from_env()?;
    let name = StaffName::parse(staff)?;
    let cwd = match cwd {
        Some(dir) => dir.to_path_buf(),
        None => std::env::current_dir().map_err(|e| {
            crew::Error::io(
                "读取当前目录",
                Path::new("."),
                e,
                "切换到一个存在的目录后重试，或用 --cwd 指定",
            )
        })?,
    };
    let project = Project::detect(&cwd)?;
    if let Some(warning) = project.warning() {
        eprintln!("{warning}");
    }
    let source = read_source(from)?;
    let paths = home.staff(&name);
    let lock = StaffLock::acquire(&home, &name)?;
    let written = crew::handoff::save(&paths, &lock, &project, &source)?;
    emit(&written, project.key(), json)
}

fn read_source(from: &str) -> crew::Result<String> {
    if from == "-" {
        let mut text = String::new();
        std::io::stdin().read_to_string(&mut text).map_err(|e| {
            crew::Error::io(
                "读取 stdin",
                Path::new("-"),
                e,
                "确认 stdin 是 UTF-8 文本，或改用 --from <文件>",
            )
        })?;
        return Ok(text);
    }
    std::fs::read_to_string(from).map_err(|e| {
        crew::Error::io(
            "读取",
            Path::new(from),
            e,
            "检查 --from 路径是否存在且可读，或用 --from - 从 stdin 读",
        )
    })
}

fn emit(written: &Written, project_key: &str, json: bool) -> crew::Result<()> {
    if json {
        let value = serde_json::json!({
            "project": project_key,
            "path": written.path.as_ref().map(|p| p.display().to_string()),
            "prev": written.prev.as_ref().map(|p| p.display().to_string()),
            "chars": written.chars,
            "written": written.written,
            "cleared": written.cleared,
            "rotated": written.rotated,
        });
        let text = serde_json::to_string_pretty(&value).map_err(|e| {
            crew::Error::invalid(
                format!("序列化 JSON 失败：{e}"),
                "这是 crew 的内部错误，请带上触发它的命令报告问题",
            )
        })?;
        println!("{text}");
        return Ok(());
    }

    if let Some(path) = &written.path {
        let rotated = written
            .prev
            .as_ref()
            .map(|prev| format!("，旧文件轮转为 {}", prev.display()))
            .unwrap_or_default();
        println!(
            "已写入 {}（project={}，{} 字{}）",
            path.display(),
            project_key,
            written.chars,
            rotated
        );
    } else if let Some(prev) = &written.prev {
        println!(
            "已清除项目 {project_key} 的交接（旧文件轮转为 {}）",
            prev.display()
        );
    } else {
        println!("无交接可清除：未写文件");
    }
    Ok(())
}
