# 发布手册

依据 [ADR 0012](../adr/0012-release-install-update.md) 和 PLAN §4.41。发布由用户本人在本机终端执行；没有人工输入版本号，脚本不会推送或上传。

## 准备

- 将面向用户的变更写入 `CHANGELOG.md` 的 `Unreleased`，同步中英文 README，运行 `make i18n-release-check`。
- 工作区须干净，包括未跟踪文件；处理方式由文件所有者决定。首发目标为 `0.1.0`，自更新与 Windows / WSL 真机验收通过后再发布。
- 先准备构建工具、目标平台依赖和 `gh` 登录；确认磁盘空间。`make dist V=0.1.0` 会执行检查、构建和校验，但不发布，结束时撤销临时版本提交与 tag。产物位于共享 cargo target 的 `release-dist/0.1.0-dry-run/`，不能直接发布。
- 首发计划提供 Linux x86_64 CLI 与 Windows x64 安装包，不提供 Linux app 或 macOS 产物。Windows 安装包未签名。缺失平台会在发布摘要与说明中列出。
- 对本地产物完成 ADR 0012 §7 真机清单，特别是 Windows app、CLI 和 WSL 的安装、更新、失败回滚和卸载；首次公开后还要在新环境验证匿名安装。

## 发布

1. 用户将仓库公开；确认 `main` 与 `origin/main` 一致、工作区干净，且 `gh` 已登录。
2. 用户在交互终端运行 `make publish V=0.1.0`。脚本完成检查、构建和摘要后要求手工输入准确版本号；确认后才推送 main 和 tag，创建草稿、上传、核验并公开 Release。不要在无人值守或管道中尝试绕过闸门。
3. 查看 GitHub Release 的平台、安装说明、`sha256.sum`、`crew-release.json` 和许可证，按 ADR 完成公开后的匿名安装验证。

## 中断与回滚

- 准备期间失败时脚本会撤销未推送的临时版本提交和 tag。若闸门处中断或推送中途失败，检查脚本提示；`scripts/release.sh --resume 0.1.0` 核验并继续，仍需人工通过闸门。
- 只有版本 tag 尚未推送且远端 main 不含版本提交时，才可用 `scripts/release.sh --abort 0.1.0` 撤销本地准备。已推送的 tag 不删除、不移动。
- 已公开版本出问题时，将 GitHub Release 改回草稿并发布补丁版；不要重用已发布的 tag。用户可用 `crew update --version <旧版本>` 回退已安装的发布版。
