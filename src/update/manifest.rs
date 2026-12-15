//! 发布清单 `crew-release.json`（ADR 0012 §3.2，schema 1）：解析、校验版本号、按平台选资产。
//! 读的一方忽略不认识的字段；`schema` 不是自己认识的值就拒绝（发布脚本只加字段、不改语义）。

use crate::error::{Error, Result};
use serde::Deserialize;

/// 本代码认识的清单格式。
pub const SCHEMA: u64 = 1;

/// 清单里用到的字段。
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Manifest {
    pub version: String,
    #[serde(default)]
    pub api_level: Option<u32>,
    #[serde(default)]
    pub notes_url: Option<String>,
    /// 这一版 CHANGELOG 小节的 Markdown 原文（ADR 0012 §3.2）；旧清单没有。
    #[serde(default)]
    pub notes: Option<String>,
    #[serde(default)]
    pub assets: Vec<Asset>,
    #[serde(default)]
    pub missing: Vec<Missing>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Asset {
    pub name: String,
    pub kind: String,
    pub os: Option<String>,
    pub arch: Option<String>,
    pub size: u64,
}

/// 这个版本没出的平台（发布脚本写下的原因）。
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Missing {
    pub kind: String,
    pub os: Option<String>,
    pub arch: Option<String>,
    pub reason: String,
}

/// `x.y.z` 三段数字（NSIS 的 `VIProductVersion` 只收数字，所以发布版本没有后缀）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Version([u64; 3]);

impl Version {
    pub fn parse(text: &str) -> Option<Version> {
        let mut parts = text.split('.');
        let mut numbers = [0u64; 3];
        for slot in &mut numbers {
            let part = parts.next()?;
            if part.is_empty() || !part.bytes().all(|b| b.is_ascii_digit()) {
                return None;
            }
            *slot = part.parse().ok()?;
        }
        parts.next().is_none().then_some(Version(numbers))
    }
}

impl Manifest {
    /// 解析并校验。`schema` 不认识是 `Refused`（用一行命令重装即可），其余坏数据是 `External`
    /// （清单来自网络，等同下载失败）。
    pub fn parse(bytes: &[u8], reinstall: &str) -> Result<Manifest> {
        let bad = |why: String| {
            Error::external(
                format!("cannot read crew-release.json: {why}"),
                "the release may be broken or half uploaded; try again later, or check the release page",
            )
        };
        let value: serde_json::Value =
            serde_json::from_slice(bytes).map_err(|e| bad(e.to_string()))?;
        match value.get("schema").and_then(serde_json::Value::as_u64) {
            Some(SCHEMA) => {}
            other => {
                let found = other.map_or_else(|| "none".to_owned(), |n| n.to_string());
                return Err(Error::refused(
                    format!(
                        "crew-release.json has schema {found}, but this crew reads schema {SCHEMA}"
                    ),
                    format!("install the newer crew with the one-line command: {reinstall}"),
                ));
            }
        }
        let manifest: Manifest = serde_json::from_value(value).map_err(|e| bad(e.to_string()))?;
        if Version::parse(&manifest.version).is_none() {
            return Err(bad(format!(
                "version {:?} is not three numbers like 1.2.3",
                manifest.version
            )));
        }
        Ok(manifest)
    }

    /// 这个平台的资产：Windows 取 app 安装包，其余取 CLI 压缩包。`os`、`arch` 是 Rust
    /// `std::env::consts` 的写法。
    pub fn asset_for(&self, os: &str, arch: &str) -> Option<&Asset> {
        let kind = kind_for(os);
        self.assets.iter().find(|a| {
            a.kind == kind && a.os.as_deref() == Some(os) && a.arch.as_deref() == Some(arch)
        })
    }

    /// 这个平台没出时发布脚本写下的原因。
    pub fn missing_reason(&self, os: &str, arch: &str) -> Option<&str> {
        let kind = kind_for(os);
        self.missing
            .iter()
            .find(|m| {
                m.kind == kind && m.os.as_deref() == Some(os) && m.arch.as_deref() == Some(arch)
            })
            .map(|m| m.reason.as_str())
    }
}

fn kind_for(os: &str) -> &'static str {
    if os == "windows" { "app" } else { "cli" }
}

#[cfg(test)]
mod tests;
