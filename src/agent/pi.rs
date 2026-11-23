//! pi 的启动参数（`pi --help`，pi 1.6）：
//! `--append-system-prompt <text>`、`--model <pattern>`、`--no-skills`、`--skill <path>`，
//! `--` 之后是消息（否则以 `@` 开头的消息会被当成文件）。

use super::{Ctx, Launch, Prompt, base, utf8};
use crate::error::Result;
use crate::profile::Profile;

pub fn launch(profile: &Profile, prompt: &Prompt, ctx: &Ctx) -> Result<Launch> {
    let mut l = base(ctx)?;
    // pi 据此向 hc 上报工作状态（working / idle），hc wait 才能感知员工是否在干活。
    l.env.push(("PI_PROGRAM_STATUS".to_owned(), "1".to_owned()));

    l.args.push("--append-system-prompt".to_owned());
    l.args.push(prompt.system.clone());
    if let Some(model) = &profile.model {
        l.args.push("--model".to_owned());
        l.args.push(model.clone());
    }
    // 固定 skill（Q10）：先关掉自动发现，再逐个加载；没有 skill 时员工就不带 skill。
    l.args.push("--no-skills".to_owned());
    for skill in ctx.skills {
        l.args.push("--skill".to_owned());
        l.args.push(utf8(&skill.dir)?.to_owned());
    }
    l.args.extend(profile.args.iter().cloned());
    if let Some(message) = &prompt.first_message {
        l.args.push("--".to_owned());
        l.args.push(message.clone());
    }
    Ok(l)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent::tests::{ctx, profile, prompt, staff};
    use crate::skills::ResolvedSkill;
    use std::path::{Path, PathBuf};

    #[test]
    fn argv_exact() {
        let staff = staff();
        let p = profile(
            "pi",
            "model = \"magpie/group/ds-group:high\"\nargs = [\"--thinking\", \"high\"]\n",
        );
        let l = launch(&p, &prompt(), &ctx(&staff, Path::new("/n/bin/pi"))).unwrap();
        assert_eq!(l.program, "/n/bin/pi");
        assert_eq!(
            l.args,
            [
                "--append-system-prompt",
                "## 成员规程\n\n你是 fe-dev。",
                "--model",
                "magpie/group/ds-group:high",
                "--no-skills",
                "--thinking",
                "high",
                "--",
                "任务文件：/w/task.md\n\n做 A。",
            ]
        );
        assert_eq!(
            l.env,
            [
                (
                    "PATH".to_owned(),
                    "/home/u/.nvm/bin:/usr/bin:/bin".to_owned()
                ),
                ("CREW_HOME".to_owned(), "/home/u/.crew".to_owned()),
                ("CREW_STAFF".to_owned(), "fe-dev".to_owned()),
                ("PI_PROGRAM_STATUS".to_owned(), "1".to_owned()),
            ]
        );
    }

    #[test]
    fn message_after_double_dash() {
        let staff = staff();
        for message in ["@notes.md 先读这个", "-p 不是参数", "--help"] {
            let mut pr = prompt();
            pr.first_message = Some(message.to_owned());
            let p = profile("pi", "args = [\"--offline\"]\n");
            let l = launch(&p, &pr, &ctx(&staff, Path::new("/n/bin/pi"))).unwrap();
            let n = l.args.len();
            assert_eq!(l.args[n - 2..], ["--", message], "{message}");
            assert_eq!(l.args.iter().filter(|a| *a == "--").count(), 1);
            // profile.args 在 `--` 之前，仍按选项解析。
            assert_eq!(l.args[n - 3], "--offline");
        }
    }

    #[test]
    fn skills_use_no_skills_then_skill_dirs() {
        let staff = staff();
        let skills = [
            ResolvedSkill {
                name: "alpha".to_owned(),
                dir: PathBuf::from("/c/staff/fe-dev/skills/alpha"),
            },
            ResolvedSkill {
                name: "commit".to_owned(),
                dir: PathBuf::from("/home/u/.agents/skills/commit"),
            },
        ];
        let mut c = ctx(&staff, Path::new("/n/bin/pi"));
        c.skills = &skills;
        let l = launch(&profile("pi", ""), &prompt(), &c).unwrap();
        assert_eq!(
            l.args[2..],
            [
                "--no-skills",
                "--skill",
                "/c/staff/fe-dev/skills/alpha",
                "--skill",
                "/home/u/.agents/skills/commit",
                "--",
                "任务文件：/w/task.md\n\n做 A。",
            ]
        );
    }

    #[test]
    fn interactive_argv_exact() {
        let staff = staff();
        let p = profile("pi", "args = [\"--thinking\", \"high\"]\n");
        let mut pr = prompt();
        pr.first_message = None;
        let l = launch(&p, &pr, &ctx(&staff, Path::new("/n/bin/pi"))).unwrap();
        assert_eq!(
            l.args,
            [
                "--append-system-prompt",
                "## 成员规程\n\n你是 fe-dev。",
                "--no-skills",
                "--thinking",
                "high",
            ]
        );
    }
}
