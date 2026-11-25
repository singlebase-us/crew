//! crew 核心库：员工档案、记忆、交接、上岗参数拼接。
//!
//! 所有业务判断都在这里；`crew` 二进制（`src/main.rs` + `src/cli/`）与以后的 MCP 壳只做
//! 参数解析、调用库、格式化输出。模块依赖方向见 docs/PLAN.md §1。
//!
//! 每个模块单独一行声明，按字母序排列，方便并行任务各自添加而少冲突。

pub mod agent;
#[cfg(all(test, unix))]
mod arch_tests;
pub mod config;
pub mod error;
pub mod flow;
pub mod fsutil;
pub mod handoff;
pub mod hc;
pub mod hire;
pub mod home;
pub mod instances;
pub mod lint;
pub mod markdown;
pub mod mcp;
pub mod mcpconf;
pub mod memlog;
pub mod memory;
pub mod profile;
pub mod project;
pub mod prompt;
pub mod promptfile;
pub mod random;
pub mod revive;
pub mod run;
pub mod secrets;
pub mod serve;
pub mod skills;
pub mod staff;
pub mod staff_edit;
pub mod sys;
#[cfg(test)]
mod testutil;
pub mod version;

pub use error::{Error, ErrorKind, Result};
