//! 编进二进制的 crew 自带 skill（DESIGN 第 18 条、PLAN §4.13）。
//!
//! 装好的 crew 不一定有仓库，WSL 里的 crew 也读不到 Windows 上的仓库，所以内容在编译时
//! 用 `include_bytes!` 固定下来。每个文件一条；漏列文件由 `teamup_files_match_repo_dir` 发现。
//! 不引入 `include_dir` 之类的 crate：现在只有一个文件。

/// skill 目录里的一个文件。
#[derive(Debug)]
pub struct BundledFile {
    /// `/` 分隔的相对路径。
    pub path: &'static str,
    pub bytes: &'static [u8],
}

#[derive(Debug)]
pub struct BundledSkill {
    pub name: &'static str,
    pub files: &'static [BundledFile],
}

pub const SKILLS: &[BundledSkill] = &[BundledSkill {
    name: "teamup",
    files: &[BundledFile {
        path: "SKILL.md",
        bytes: include_bytes!("../skills/teamup/SKILL.md"),
    }],
}];

impl BundledSkill {
    /// `SKILL.md` frontmatter 里的 `version`；没有 `SKILL.md` 或没写版本时为 `None`。
    pub fn version(&self) -> Option<&'static str> {
        let skill_md = self.files.iter().find(|f| f.path == "SKILL.md")?;
        frontmatter_version(std::str::from_utf8(skill_md.bytes).ok()?)
    }

    /// 内容哈希，见 [`content_hash`]。
    pub fn hash(&self) -> String {
        content_hash(self.files.iter().map(|f| (f.path, f.bytes)))
    }
}

/// 一组文件的内容哈希：按路径排序，对每个文件的「路径 + `\0` + 字节长度（十进制）+ `\0` + 字节」
/// 做 64 位 FNV-1a，格式与 `crate::version::of_bytes` 相同：`<文件总字节数>-<16 位十六进制>`。
/// 只用来判断「是不是同一份」，不是安全边界（PLAN §2「文件版本号不引入 crate」）。
/// 自带内容和磁盘上装好的副本都用它算，结果才可比。
pub fn content_hash<'a>(files: impl IntoIterator<Item = (&'a str, &'a [u8])>) -> String {
    let mut files: Vec<(&str, &[u8])> = files.into_iter().collect();
    files.sort_by(|a, b| a.0.cmp(b.0));
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    let mut feed = |bytes: &[u8]| {
        for &b in bytes {
            hash ^= u64::from(b);
            hash = hash.wrapping_mul(0x0100_0000_01b3);
        }
    };
    let mut total: u64 = 0;
    for (path, bytes) in &files {
        feed(path.as_bytes());
        feed(b"\0");
        feed(bytes.len().to_string().as_bytes());
        feed(b"\0");
        feed(bytes);
        total += bytes.len() as u64;
    }
    format!("{total}-{hash:016x}")
}

/// frontmatter（首行 `---` 到下一个 `---` 之间）里顶层的 `version: x` 一行。
fn frontmatter_version(text: &str) -> Option<&str> {
    let mut lines = text.lines();
    if lines.next()?.trim_end() != "---" {
        return None;
    }
    for line in lines {
        if line.trim_end() == "---" {
            return None;
        }
        if let Some(value) = line.strip_prefix("version:") {
            let value = value.trim().trim_matches(['"', '\'']);
            return (!value.is_empty()).then_some(value);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn teamup() -> &'static BundledSkill {
        SKILLS.iter().find(|s| s.name == "teamup").unwrap()
    }

    /// 编译时的仓库目录只在本机构建时存在，交叉到 Windows 的测试二进制里这个路径不存在。
    #[cfg(unix)]
    #[test]
    fn teamup_files_match_repo_dir() {
        fn walk(root: &std::path::Path, dir: &std::path::Path, out: &mut Vec<(String, Vec<u8>)>) {
            for entry in std::fs::read_dir(dir).unwrap() {
                let path = entry.unwrap().path();
                if path.is_dir() {
                    walk(root, &path, out);
                } else {
                    let rel = path.strip_prefix(root).unwrap();
                    let rel: Vec<_> = rel.iter().map(|c| c.to_str().unwrap()).collect();
                    out.push((rel.join("/"), std::fs::read(&path).unwrap()));
                }
            }
        }
        for skill in SKILLS {
            let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("skills")
                .join(skill.name);
            let mut on_disk = Vec::new();
            walk(&root, &root, &mut on_disk);
            on_disk.sort();
            let mut bundled: Vec<(String, Vec<u8>)> = skill
                .files
                .iter()
                .map(|f| (f.path.to_owned(), f.bytes.to_vec()))
                .collect();
            bundled.sort();
            let names = |v: &[(String, Vec<u8>)]| v.iter().map(|f| f.0.clone()).collect::<Vec<_>>();
            assert_eq!(
                names(&bundled),
                names(&on_disk),
                "src/bundled.rs 的清单要和 skills/{} 下的文件逐个对应",
                skill.name
            );
            assert!(
                bundled == on_disk,
                "skills/{} 的内容与编进去的不同",
                skill.name
            );
        }
    }

    #[test]
    fn version_read_from_frontmatter() {
        assert_eq!(teamup().version(), Some("2.2.1"));
        assert_eq!(
            frontmatter_version("---\nname: x\nversion: 1.2.3\n---\n"),
            Some("1.2.3")
        );
        assert_eq!(
            frontmatter_version("---\nversion: \"1.0.0\"\n---\n"),
            Some("1.0.0")
        );
        assert_eq!(
            frontmatter_version("---\r\nversion: 1.0.0\r\n---\r\n"),
            Some("1.0.0")
        );
        // frontmatter 之外、缩进的（嵌套键）、没有 frontmatter 的都不算。
        assert_eq!(frontmatter_version("---\nname: x\n---\nversion: 9\n"), None);
        assert_eq!(frontmatter_version("---\nmeta:\n  version: 9\n---\n"), None);
        assert_eq!(frontmatter_version("version: 9\n"), None);
    }

    #[test]
    fn content_hash_pinned_to_version() {
        for skill in SKILLS {
            assert!(
                skill.version().is_some(),
                "{} 的 SKILL.md 没有 version",
                skill.name
            );
        }
        let pinned = (teamup().version().unwrap(), teamup().hash());
        assert_eq!(
            pinned,
            ("2.2.1", "22018-26c73f1f14c42bb0".to_owned()),
            "改了 skills/teamup 就把 SKILL.md 的 version 升一级，并更新这个测试里的哈希"
        );
    }

    #[test]
    fn content_hash_depends_on_paths_and_split() {
        let a = content_hash([("a", &b"xy"[..]), ("b", &b""[..])]);
        assert_eq!(
            a,
            content_hash([("b", &b""[..]), ("a", &b"xy"[..])]),
            "与顺序无关"
        );
        assert_ne!(a, content_hash([("a", &b"x"[..]), ("b", &b"y"[..])]));
        assert_ne!(a, content_hash([("a", &b"xy"[..])]));
        assert!(a.starts_with("2-"));
    }

    #[test]
    fn bundled_files_have_no_secrets() {
        for skill in SKILLS {
            for file in skill.files {
                let text = String::from_utf8_lossy(file.bytes);
                let hits = crate::secrets::scan(&text);
                assert!(hits.is_empty(), "{}/{}：{hits:?}", skill.name, file.path);
            }
        }
    }
}
