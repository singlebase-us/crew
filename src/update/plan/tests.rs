use super::*;

const UNIX_ONE_LINER: &str =
    "curl -fsSL https://github.com/singlebase-us/crew/releases/latest/download/install.sh | sh";
const WINDOWS_ONE_LINER: &str = "powershell -ExecutionPolicy Bypass -c \"irm https://github.com/singlebase-us/crew/releases/latest/download/install.ps1 | iex\"";

fn refused(plan: Plan) -> Problem {
    match plan {
        Plan::Refuse(problem) => problem,
        Plan::Replace(r) => panic!("expected a refusal, got {r:?}"),
    }
}

#[test]
fn plan_refuses_a_source_build_with_a_hint() {
    let build = Build::Source {
        commit: "956b8bb".to_owned(),
    };
    for (os, one_liner) in [
        (Platform::Unix, UNIX_ONE_LINER),
        (Platform::Windows, WINDOWS_ONE_LINER),
    ] {
        let problem = refused(plan(
            os,
            Path::new("/home/u/.cargo/bin/crew"),
            &build,
            |_| true,
            |_, _| true,
        ));
        assert_eq!(
            problem.error,
            "this crew was built from source (commit 956b8bb)"
        );
        assert_eq!(
            problem.hint,
            format!(
                "update it the way you built it (for example make install-linux), or switch to release builds with {one_liner}"
            )
        );
    }
}

#[test]
fn plan_refuses_an_unwritable_dir() {
    let problem = refused(plan(
        Platform::Unix,
        Path::new("/usr/local/bin/crew"),
        &Build::Release,
        |dir| {
            assert_eq!(dir, Path::new("/usr/local/bin"));
            false
        },
        |_, _| false,
    ));
    assert_eq!(
        problem.error,
        "cannot write to /usr/local/bin, so crew cannot replace itself there"
    );
    assert_eq!(
        problem.hint,
        format!(
            "install into a directory you can write to with {UNIX_ONE_LINER} -s -- --dir ~/.local/bin"
        )
    );
}

#[test]
fn plan_refuses_windows_outside_the_app_dir() {
    let exe = Path::new(r"C:\Users\u\.cargo\bin\crew.exe");
    // 只有 crew-desktop.exe、没有 uninstall.exe 也不算 app 目录。
    for has in [&[][..], &["crew-desktop.exe"][..], &["uninstall.exe"][..]] {
        let problem = refused(plan(
            Platform::Windows,
            exe,
            &Build::Release,
            |_| panic!("Windows does not probe writability"),
            |dir, name| {
                assert_eq!(dir, Path::new(r"C:\Users\u\.cargo\bin"));
                has.contains(&name)
            },
        ));
        assert!(
            problem
                .error
                .starts_with(r"C:\Users\u\.cargo\bin\crew.exe is not the crew.exe of crew app"),
            "{}",
            problem.error
        );
        assert!(
            problem.hint.ends_with(WINDOWS_ONE_LINER),
            "{}",
            problem.hint
        );
    }
}

#[test]
fn plan_replaces_in_the_exe_dir() {
    let app = Path::new(r"C:\Users\u\AppData\Local\Programs\crew\crew.exe");
    assert_eq!(
        plan(
            Platform::Windows,
            app,
            &Build::Release,
            |_| false,
            |_, _| true
        ),
        Plan::Replace(Replace {
            dir: PathBuf::from(r"C:\Users\u\AppData\Local\Programs\crew"),
            in_app: true,
        })
    );
    let bin = Path::new("/home/u/.local/bin/crew");
    assert_eq!(
        plan(Platform::Unix, bin, &Build::Release, |_| true, |_, _| false),
        Plan::Replace(Replace {
            dir: PathBuf::from("/home/u/.local/bin"),
            in_app: false,
        })
    );
    // unix 上目录里有 app 的两个文件，serve 就要拒绝自己更新（in_app）。
    let in_app = plan(Platform::Unix, bin, &Build::Release, |_| true, |_, _| true);
    assert!(matches!(
        in_app,
        Plan::Replace(Replace { in_app: true, .. })
    ));
}

#[test]
fn build_channel_comes_from_the_compiled_value_or_the_runtime_override() {
    let source = |c: &str| Build::Source {
        commit: c.to_owned(),
    };
    assert_eq!(Build::from_channel(None, None, "abc"), source("abc"));
    assert_eq!(
        Build::from_channel(Some("release"), None, "abc"),
        Build::Release
    );
    assert_eq!(Build::from_channel(Some("dev"), None, "abc"), source("abc"));
    // 运行时的值盖过编译期的（调试构建才会传进来）。
    assert_eq!(
        Build::from_channel(None, Some("release"), "abc"),
        Build::Release
    );
    assert_eq!(
        Build::from_channel(Some("release"), Some("source"), "abc"),
        source("abc")
    );
}
