//! 环境与存储原语（L0，PLAN §1）：路径、项目识别、写盘、凭据扫描、版本号、随机、系统调用。
//! 这里不放「员工」「记忆」这类业务规则。

pub(crate) mod base64;
pub mod fetch;
pub mod fsutil;
pub mod home;
pub mod job;
pub(crate) mod proc;
pub mod project;
pub mod random;
pub mod secrets;
pub mod sys;
pub mod version;
pub mod watch;
pub mod width;
