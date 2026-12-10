//! Git 的机器可读输出解析。路径按字节匹配，只有显示时才做有损转换。

pub(super) struct Paths {
    pub common_dir: Option<std::path::PathBuf>,
    pub git_dir: Option<std::path::PathBuf>,
    pub toplevel: Option<std::path::PathBuf>,
}
pub(super) fn locate(bytes: &[u8]) -> Option<Paths> {
    let lines = std::str::from_utf8(bytes)
        .ok()?
        .lines()
        .map(std::path::PathBuf::from)
        .collect::<Vec<_>>();
    Some(Paths {
        common_dir: lines.first().cloned(),
        git_dir: lines.get(1).cloned(),
        toplevel: lines.get(2).cloned(),
    })
}

#[derive(Debug, Default)]
pub(super) struct Status<'a> {
    pub head: Option<&'a str>,
    pub branch: Option<&'a str>,
    pub unborn: bool,
    pub detached: bool,
    pub files: Vec<Changed<'a>>,
}
#[derive(Debug)]
pub(super) struct Changed<'a> {
    pub path: &'a [u8],
    pub orig: Option<&'a [u8]>,
    pub x: u8,
    pub y: u8,
    pub unmerged: bool,
}

pub(super) fn status(bytes: &[u8]) -> Option<Status<'_>> {
    let mut result = Status::default();
    let mut records = nul_records(bytes);
    while let Some(record) = records.next() {
        if let Some(oid) = record.strip_prefix(b"# branch.oid ") {
            result.unborn = oid == b"(initial)";
            if !result.unborn {
                result.head = Some(std::str::from_utf8(oid).ok()?);
            }
        } else if let Some(branch) = record.strip_prefix(b"# branch.head ") {
            result.detached = branch == b"(detached)";
            if !result.detached {
                result.branch = std::str::from_utf8(branch).ok();
            }
        } else if record.starts_with(b"# ") {
            continue;
        } else if let Some(path) = record.strip_prefix(b"? ") {
            result.files.push(Changed {
                path,
                orig: None,
                x: b'?',
                y: b'?',
                unmerged: false,
            });
        } else {
            let kind = *record.first()?;
            let fields = match kind {
                b'1' => 9,
                b'2' => 10,
                b'u' => 11,
                _ => return None,
            };
            let mut parts = record.splitn(fields, |&b| b == b' ');
            parts.next()?;
            let &[x, y] = parts.next()? else { return None };
            let path = parts.nth(fields - 3)?;
            let orig = if kind == b'2' {
                Some(records.next()?)
            } else {
                None
            };
            result.files.push(Changed {
                path,
                orig,
                x,
                y,
                unmerged: kind == b'u',
            });
        }
    }
    Some(result)
}
fn nul_records(bytes: &[u8]) -> impl Iterator<Item = &[u8]> {
    bytes
        .strip_suffix(b"\0")
        .unwrap_or(bytes)
        .split(|&b| b == 0)
        .filter(|r| !r.is_empty())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Counts {
    pub additions: Option<u64>,
    pub deletions: Option<u64>,
}
impl Counts {
    pub fn binary(self) -> bool {
        self.additions.is_none() && self.deletions.is_none()
    }
}
pub(super) fn numstat(bytes: &[u8]) -> std::collections::HashMap<&[u8], Counts> {
    let mut records = bytes
        .split_inclusive(|&b| b == 0)
        .map_while(|r| r.strip_suffix(b"\0"));
    let mut result = std::collections::HashMap::new();
    while let Some(record) = records.next() {
        let mut fields = record.splitn(3, |&b| b == b'\t');
        let (Some(add), Some(del), Some(path)) = (fields.next(), fields.next(), fields.next())
        else {
            continue;
        };
        let path = if path.is_empty() {
            let (Some(_old), Some(new)) = (records.next(), records.next()) else {
                break;
            };
            new
        } else {
            path
        };
        if let Some(value) = counts(add, del) {
            result.insert(path, value);
        }
    }
    result
}
fn counts(add: &[u8], del: &[u8]) -> Option<Counts> {
    if add == b"-" && del == b"-" {
        return Some(Counts {
            additions: None,
            deletions: None,
        });
    }
    let n = |b: &[u8]| std::str::from_utf8(b).ok()?.parse::<u64>().ok();
    Some(Counts {
        additions: Some(n(add)?),
        deletions: Some(n(del)?),
    })
}

pub(super) fn commit_files(bytes: &[u8]) -> Vec<super::view::File> {
    let mut offset = 0;
    let mut raw = Vec::new();
    let next = |offset: &mut usize| {
        let rest = bytes.get(*offset..)?;
        let end = rest.iter().position(|&b| b == 0)?;
        *offset += end + 1;
        Some(&rest[..end])
    };
    while bytes.get(offset) == Some(&b':') {
        let Some(header) = next(&mut offset) else {
            break;
        };
        let Some(&code) = header.rsplit(|&b| b == b' ').next().and_then(|s| s.first()) else {
            break;
        };
        let Some(first) = next(&mut offset) else {
            break;
        };
        let (orig, path) = if matches!(code, b'R' | b'C') {
            let Some(new) = next(&mut offset) else {
                break;
            };
            (Some(first), new)
        } else {
            (None, first)
        };
        raw.push((code, orig, path));
    }
    let stats_start = if bytes.get(offset) == Some(&0) {
        offset + 1
    } else {
        offset
    };
    let stats = numstat(&bytes[stats_start..]);
    raw.into_iter()
        .map(|(code, orig, path)| {
            let c = stats.get(path).copied();
            super::view::File {
                path: String::from_utf8_lossy(path).into_owned(),
                orig_path: orig.map(|p| String::from_utf8_lossy(p).into_owned()),
                x: char::from(code).to_string(),
                y: ".".into(),
                // 提交里的文件不分暂存区；为真时页面会把 staged=1 和 commit 一起发出去，被 FileQuery::validate 拒绝。
                staged: false,
                additions: c.and_then(|c| c.additions),
                deletions: c.and_then(|c| c.deletions),
                binary: c.is_some_and(Counts::binary),
            }
        })
        .collect()
}

#[derive(Debug)]
pub(super) struct CommitRecord {
    pub sha: String,
    pub parents: Vec<String>,
    pub short: String,
    pub author: String,
    pub date: String,
    pub subject: String,
    pub files: u64,
    pub insertions: u64,
    pub deletions: u64,
}
pub(super) fn log(bytes: &[u8]) -> Vec<CommitRecord> {
    bytes
        .split(|&b| b == 0x1e)
        .filter(|r| !r.is_empty())
        .filter_map(|record| {
            let fields = record.splitn(7, |&b| b == 0).collect::<Vec<_>>();
            if fields.len() != 7 {
                return None;
            }
            let text = |v: &[u8]| String::from_utf8_lossy(v).into_owned();
            let numbers = fields[6]
                .split(|&b| b == b'\n')
                .find(|line| !line.is_empty())
                .unwrap_or_default();
            let (files, insertions, deletions) = shortstat(numbers);
            Some(CommitRecord {
                sha: text(fields[0]),
                parents: text(fields[1])
                    .split_whitespace()
                    .map(str::to_owned)
                    .collect(),
                short: text(fields[2]),
                author: text(fields[3]),
                date: text(fields[4]),
                subject: text(fields[5]),
                files,
                insertions,
                deletions,
            })
        })
        .collect()
}
fn shortstat(bytes: &[u8]) -> (u64, u64, u64) {
    let text = String::from_utf8_lossy(bytes);
    let mut stats = (0, 0, 0);
    for entry in text.trim_matches(['\0', '\n']).split(',') {
        let mut fields = entry.split_whitespace();
        let Some(count) = fields.next().and_then(|s| s.parse().ok()) else {
            continue;
        };
        match fields.next() {
            Some("file" | "files") => stats.0 = count,
            Some("insertion(+)" | "insertions(+)") => stats.1 = count,
            Some("deletion(-)" | "deletions(-)") => stats.2 = count,
            _ => {}
        }
    }
    stats
}

#[derive(Debug)]
pub(super) struct ParsedDiff {
    pub hunks: Vec<super::view::Hunk>,
    pub additions: u64,
    pub deletions: u64,
    pub binary: bool,
    pub truncated: bool,
    pub numstat: Option<(u64, u64)>,
    pub unmerged: bool,
}
pub(super) fn diff(bytes: &[u8]) -> ParsedDiff {
    let truncated = bytes.len() > super::PATCH_CAP as usize;
    let bytes = if truncated {
        let prefix = &bytes[..super::PATCH_CAP as usize];
        let end = prefix
            .iter()
            .rposition(|&b| b == b'\n')
            .map_or(0, |i| i + 1);
        &prefix[..end]
    } else {
        bytes
    };
    let text = String::from_utf8_lossy(bytes);
    let mut result = ParsedDiff {
        hunks: Vec::new(),
        additions: 0,
        deletions: 0,
        binary: false,
        truncated,
        numstat: None,
        unmerged: false,
    };
    let mut current: Option<super::view::Hunk> = None;
    let mut total = 0;
    let mut old_line = 0;
    let mut new_line = 0;
    for line in text.lines() {
        if line.starts_with("diff --git ") {
            if let Some(hunk) = current.take() {
                result.hunks.push(hunk);
            }
            continue;
        }
        if current.is_none() && result.hunks.is_empty() && result.numstat.is_none() {
            let mut fields = line.as_bytes().splitn(3, |&byte| byte == b'\t');
            if let (Some(add), Some(del), Some(_)) = (fields.next(), fields.next(), fields.next())
                && let Some(counts) = counts(add, del)
            {
                result.binary = counts.binary();
                result.numstat =
                    Some((counts.additions.unwrap_or(0), counts.deletions.unwrap_or(0)));
            }
        }
        if line.starts_with("Binary files ") {
            result.binary = true;
            break;
        }
        if line.starts_with("@@@ ") {
            result.unmerged = true;
            result.truncated = false;
            result.hunks.clear();
            return result;
        }
        if line.starts_with("@@ ") {
            if let Some(h) = current.take() {
                result.hunks.push(h);
            }
            if result.hunks.len() >= 5000 {
                result.truncated = true;
                break;
            }
            let Some((old, new, section)) = hunk_header(line) else {
                continue;
            };
            old_line = old.0;
            new_line = new.0;
            current = Some(super::view::Hunk {
                old_start: old.0,
                old_lines: old.1,
                new_start: new.0,
                new_lines: new.1,
                section,
                rows: vec![],
            });
            continue;
        }
        let Some(hunk) = current.as_mut() else {
            continue;
        };
        if line.is_empty() {
            continue;
        }
        let kind = line.as_bytes()[0];
        if !matches!(kind, b' ' | b'+' | b'-' | b'\\') {
            continue;
        }
        total += 1;
        if total > 5000 {
            result.truncated = true;
            break;
        }
        let content = line.get(1..).unwrap_or("").trim_end_matches('\r');
        let cut = content.chars().count() > 2000;
        if cut {
            result.truncated = true;
        }
        let value: String = content.chars().take(2000).collect();
        let row_old = matches!(kind, b' ' | b'-').then_some(old_line);
        let row_new = matches!(kind, b' ' | b'+').then_some(new_line);
        old_line = old_line.saturating_add(u64::from(row_old.is_some()));
        new_line = new_line.saturating_add(u64::from(row_new.is_some()));
        result.additions += u64::from(kind == b'+');
        result.deletions += u64::from(kind == b'-');
        hunk.rows.push(super::view::Row {
            kind: char::from(kind),
            text: value,
            old: row_old,
            new: row_new,
        });
    }
    if let Some(h) = current {
        result.hunks.push(h);
    }
    result
}
type HunkRange = (u64, u64);

fn hunk_header(s: &str) -> Option<(HunkRange, HunkRange, Option<String>)> {
    let close = s.find(" @@")?;
    let nums = s.get(3..close)?;
    let mut fields = nums.split_whitespace();
    let parse = |v: &str| {
        let mut p = v.trim_start_matches(['-', '+']).split(',');
        Some((
            p.next()?.parse().ok()?,
            p.next().unwrap_or("1").parse().ok()?,
        ))
    };
    Some((
        parse(fields.next()?)?,
        parse(fields.next()?)?,
        s.get(close + 3..)
            .map(|text| text.strip_prefix(' ').unwrap_or(text))
            .filter(|s| !s.is_empty())
            .map(str::to_owned),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn commit_files_joins_raw_and_numstat_records() {
        let f=commit_files(b":100644 100644 a b R080\0old\0new\0:100644 100644 a b M\0bin\x002\t1\t\0old\0new\0-\t-\tbin\0");
        assert_eq!(f.len(), 2);
        assert_eq!(f[0].orig_path.as_deref(), Some("old"));
        assert_eq!(f[0].path, "new");
        assert_eq!(f[0].additions, Some(2));
        assert!(f[1].binary);
        assert!(f.iter().all(|file| !file.staged));
    }
    #[test]
    fn numstat_reads_renames_and_binary_files() {
        let s = numstat(b"2\t1\t\0old\0new\0-\t-\tbinary\0");
        assert_eq!(
            s[b"new".as_slice()],
            Counts {
                additions: Some(2),
                deletions: Some(1)
            }
        );
        assert!(s[b"binary".as_slice()].binary());
    }
    #[test]
    fn porcelain_v2_reads_headers_and_all_changed_record_types() {
        let s=status(b"# branch.oid (initial)\0# branch.head (detached)\x001 M. N... 100644 100644 100644 a b a file\x002 R. N... 100644 100644 100644 a b R100 b file\0old file\0u UU N... 100644 100644 100644 100644 a b c conflict\0? new file\0").unwrap();
        assert!(s.unborn && s.detached);
        assert_eq!(s.files.len(), 4);
        assert_eq!(s.files[0].path, b"a file");
        assert_eq!(s.files[1].path, b"b file");
        assert_eq!(s.files[1].orig, Some(b"old file".as_slice()));
        assert_eq!(s.files[2].path, b"conflict");
        assert!(s.files[2].unmerged);
        assert_eq!(s.files[3].path, b"new file");
    }
    #[test]
    fn log_reads_record_metadata_and_shortstat() {
        let rows=log(b"\x1eabcdef\0parent\0abc\0Ada\x002026-01-01T00:00:00Z\0subject\0\n 2 files changed, 3 insertions(+), 1 deletion(-)\n");
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].files, 2);
        assert_eq!(rows[0].subject, "subject");
        assert_eq!((rows[0].insertions, rows[0].deletions), (3, 1));
    }
    #[test]
    fn diff_reads_hunks_and_binary_marker() {
        let d = diff(b"2\t1\tx\n\ndiff --git a/x b/x\n--- a/x\n+++ b/x\n@@ -1,2 +1,3 @@ fn f\n-old\r\n+new\r\n+more\n \r\n\\ No newline at end of file\n");
        assert_eq!(d.numstat, Some((2, 1)));
        let rows = &d.hunks[0].rows;
        assert_eq!(rows[0].text, "old");
        assert_eq!(rows[1].text, "new");
        assert_eq!(
            (
                rows[3].kind,
                rows[3].text.as_str(),
                rows[3].old,
                rows[3].new
            ),
            (' ', "", Some(2), Some(3))
        );
        assert_eq!(
            (
                rows[4].kind,
                rows[4].text.as_str(),
                rows[4].old,
                rows[4].new
            ),
            ('\\', " No newline at end of file", None, None)
        );
        assert_eq!(d.additions, 2);
        assert_eq!(d.deletions, 1);
        assert_eq!(d.hunks.len(), 1);
        assert_eq!(d.hunks[0].section.as_deref(), Some("fn f"));
        assert_eq!(
            (d.hunks[0].rows[0].old, d.hunks[0].rows[0].new),
            (Some(1), None)
        );
        assert_eq!(
            (d.hunks[0].rows[2].old, d.hunks[0].rows[2].new),
            (None, Some(2))
        );
        let binary = diff(b"-\t-\tx\n\ndiff --git a/x b/x\nBinary files a/x and b/x differ\n");
        assert!(binary.binary);
        assert_eq!(binary.numstat, Some((0, 0)));
        let conflict = diff(b"@@@ -1,1 -1,1 +1,1 @@@\n+conflict\n");
        assert!(conflict.unmerged);
        assert!(!conflict.truncated);
        assert!(conflict.hunks.is_empty());
    }

    #[test]
    fn diff_truncation_keeps_full_numstat() {
        let mut patch =
            b"9000\t0\tx\n\ndiff --git a/x b/x\n--- a/x\n+++ b/x\n@@ -0,0 +1,9000 @@\n".to_vec();
        for _ in 0..9000 {
            patch.extend_from_slice(b"+x\n");
        }
        let parsed = diff(&patch);
        assert!(parsed.truncated);
        assert_eq!(parsed.hunks[0].rows.len(), 5000);
        assert_eq!(parsed.numstat, Some((9000, 0)));
        let mut patch =
            b"2\t0\tx\n\ndiff --git a/x b/x\n--- a/x\n+++ b/x\n@@ -0,0 +1,2 @@\n+first\n+".to_vec();
        patch.resize(super::super::PATCH_CAP as usize + 20, b'x');
        let parsed = diff(&patch);
        assert!(parsed.truncated);
        assert_eq!(parsed.hunks[0].rows.len(), 1);
        assert_eq!(parsed.numstat, Some((2, 0)));
    }

    #[test]
    fn diff_file_headers_do_not_extend_previous_hunk() {
        let parsed = diff(b"1\t0\ta\n1\t0\tb\n\ndiff --git a/a b/a\n--- a/a\n+++ b/a\n@@ -0,0 +1 @@\n+first\ndiff --git a/b b/b\n--- a/b\n+++ b/b\n@@ -0,0 +1 @@\n+second\n");
        assert_eq!(parsed.hunks.len(), 2);
        assert_eq!(parsed.hunks[0].rows.len(), 1);
        assert_eq!(parsed.hunks[1].rows.len(), 1);
    }
}
