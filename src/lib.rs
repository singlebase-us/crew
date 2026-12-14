//! crew 核心库：员工档案、记忆、上岗参数拼接。
//!
//! 所有业务判断都在这里；`crew` 二进制（`src/main.rs` + `src/cli/`）与以后的 MCP 壳只做
//! 参数解析、调用库、格式化输出。模块依赖方向见 docs/PLAN.md §1。
//!
//! 每个模块单独一行声明，按字母序排列，方便并行任务各自添加而少冲突。

pub mod agent;
#[cfg(all(test, unix))]
mod arch_tests;
pub mod brief;
pub(crate) mod changes;
pub mod config;
pub mod error;
pub mod flow;
pub mod hc;
pub mod infra;
pub mod launch;
pub mod lint;
pub mod manage;
pub mod mcp;
pub mod memory;
pub mod picker;
pub mod report;
pub mod serve;
pub mod shell;
pub mod staff;
#[cfg(test)]
mod testutil;
pub mod update;
pub mod view;

pub use error::{Error, ErrorKind, Result};
