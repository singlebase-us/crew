# crew-rs 常用命令的入口。命令本身以 AGENTS.md 和 docs/PLAN.md 为准，这里只是简写。
# 不提供 install：Python 版 crew 还在 PATH 上，切换前不 cargo install（AGENTS.md「与 Python 版共存」）。

CARGO ?= cargo
WIN_TARGET := x86_64-pc-windows-gnu
WIN_LINKER := x86_64-w64-mingw32-gcc

# make build / release 的目标平台：host（默认，本机当前平台）/ linux / windows。
# macOS 不能从 Linux 交叉编译（需要 Apple SDK），只能在 Mac 或 CI 上构建。
PLATFORM ?= host
ifeq ($(PLATFORM),host)
  PLATFORM_TARGET :=
  PLATFORM_ENV :=
else ifeq ($(PLATFORM),linux)
  PLATFORM_TARGET := --target x86_64-unknown-linux-gnu
  PLATFORM_ENV :=
else ifeq ($(PLATFORM),windows)
  PLATFORM_TARGET := --target $(WIN_TARGET)
  PLATFORM_ENV := CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER=$(WIN_LINKER)
else ifeq ($(PLATFORM),macos)
  $(error PLATFORM=macos 不能从 Linux 交叉编译，需在 Mac 或 CI 上构建)
else
  $(error 未知 PLATFORM=$(PLATFORM)，可选 host / linux / windows)
endif

.DEFAULT_GOAL := help
.PHONY: help build release examples fmt fmt-check clippy test check \
        win-clippy win-test win-e2e e2e serve check-all verify verify-stop \
        desktop-check desktop-win desktop-win-clippy desktop-installer web web-check web-test \
        i18n-status i18n-release-check clean

# make desktop-win 的构建模式：debug（默认，会弹控制台窗口）/ release（GUI 子系统，不弹）。
MODE ?= debug
ifeq ($(MODE),release)
  MODE_FLAG := --release
else ifeq ($(MODE),debug)
  MODE_FLAG :=
else
  $(error 未知 MODE=$(MODE)，可选 debug / release)
endif

# make verify 的 run 目录；verify-stop 用同一个变量找回它。必须在仓库外（verify-crew 会拒绝仓库内路径）。
VERIFY := .claude/skills/verify-crew/scripts/crew-verify
RUN ?= $${TMPDIR:-/tmp}/crew-verify/make

help: ## 列出所有目标
	@grep -E '^[a-zA-Z0-9_-]+:.*## ' $(MAKEFILE_LIST) | awk -F':.*## ' '{printf "  %-18s %s\n", $$1, $$2}'

# 前端产物不入库（.gitignore 里是 web/dist/ 与 desktop/ui/dist/），cargo 编译前必须有它：
# src/serve/ 用 include_str! 嵌入 web/dist/，build.rs 缺失时报错并提示 make web。
web: ## 构建前端产物（pnpm install --frozen-lockfile && pnpm build，需要 Node ≥ 22.12 + pnpm 10）
	pnpm install --frozen-lockfile
	pnpm build

web-check: ## 前端类型检查（tsc --noEmit，严格模式）
	pnpm exec tsc --noEmit

web-test: ## 前端纯函数单元测试与 i18n 检查（node --test，不经打包；web/src/**/*.test.ts、desktop/ui/src/**/*.test.ts + scripts/i18n.mjs）
	node --experimental-strip-types --test 'web/src/**/*.test.ts' 'desktop/ui/src/**/*.test.ts' scripts/i18n.test.mjs
	node scripts/i18n.mjs check

build: web ## 调试构建主程序 crew（PLATFORM=host|linux|windows，默认 host）
	$(PLATFORM_ENV) $(CARGO) build $(PLATFORM_TARGET)

release: web ## 发布构建主程序 crew（PLATFORM 同 build，默认 host）
	$(PLATFORM_ENV) $(CARGO) build --release $(PLATFORM_TARGET)

examples: ## 构建假 hc、假 agent（集成测试依赖它们）
	$(CARGO) build --examples

fmt: ## 格式化
	$(CARGO) fmt

fmt-check: ## 检查格式
	$(CARGO) fmt --check

clippy: web ## 静态检查（警告即失败）
	$(CARGO) clippy --all-targets -- -D warnings

# 先构建 examples：单跑集成测试时假程序缺失会 panic，改过的假程序也可能还是旧的。
test: web examples ## 全部测试
	$(CARGO) test

check: web fmt-check clippy test web-check web-test ## 提交前必须通过的检查（前端构建 + 类型检查 + 单元测试 + 主 crate 三条）

# 合并前的完整检查：主 crate 三条 + 两边的 Windows 交叉 clippy + 桌面外壳三条（Linux 需 webkit2gtk）。
check-all: check win-clippy desktop-check desktop-win-clippy ## 合并前的完整检查（含 Windows 与桌面外壳）

# 对外文档的英文译本：流程见 docs/i18n/README.md。过期不阻塞提交，只有 README.md 卡发布。
i18n-status: ## 列出过期的英文译本（只提示）
	node scripts/i18n.mjs status

i18n-release-check: ## 发布前必过：README.md 的英文译本不得过期
	node scripts/i18n.mjs status --strict README.md

win-clippy: web ## 交叉检查原生 Windows（x86_64-pc-windows-gnu）
	$(CARGO) clippy --target $(WIN_TARGET) --all-targets -- -D warnings

win-test: ## 在原生 Windows 上跑全部测试（耗时长）
	bash scripts/win-test.sh

win-e2e: ## 原生 Windows 上真实 hc + 假 agent 联调
	bash scripts/win-e2e.sh

e2e: examples ## Linux 上真实 hc + 假 agent 联调
	bash scripts/e2e-run.sh

# 用临时 CREW_HOME，不碰真实的 ~/.crew。
serve: build ## 用临时 CREW_HOME 起本地网页
	CREW_HOME=$$(mktemp -d) target/debug/crew serve

desktop-check: web ## 桌面外壳的三条检查（Linux 需 webkit2gtk）
	$(CARGO) fmt --check -p crew-desktop
	$(CARGO) clippy -p crew-desktop --all-targets -- -D warnings
	$(CARGO) test -p crew-desktop

desktop-win: web ## 交叉编译 Windows 版桌面外壳（MODE=debug|release，默认 debug）
	CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER=$(WIN_LINKER) \
	  $(CARGO) build -p crew-desktop $(MODE_FLAG) --target $(WIN_TARGET)

desktop-win-clippy: web ## 交叉检查 Windows 版桌面外壳
	CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER=$(WIN_LINKER) \
	  $(CARGO) clippy -p crew-desktop --target $(WIN_TARGET) --all-targets -- -D warnings

# 用 verify-crew skill 起隔离环境（临时 HOME/CREW_HOME、假 hc/agent、crew serve、基线员工），并跑 doctor。
verify: ## 起 verify-crew 隔离环境并自检（RUN=<仓库外目录>，默认 $TMPDIR/crew-verify/make）
	$(VERIFY) launch --run-dir "$(RUN)" && $(VERIFY) doctor --run-dir "$(RUN)"

verify-stop: ## 停掉 make verify 起的环境，保留证据（RUN 同上）
	$(VERIFY) stop --run-dir "$(RUN)"

# 交叉编译 release 的 crew.exe、crew-desktop.exe，用 makensis 打包；没有 makensis 时下载到 target/tools/nsis（不需要 sudo）。
desktop-installer: web ## 构建 Windows 安装包 target/installer/crew-<版本>-x64-setup.exe
	@CARGO="$(CARGO)" CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER=$(WIN_LINKER) bash scripts/desktop-installer.sh

clean: ## 清理构建产物（含前端 dist，不含 node_modules）
	$(CARGO) clean
	rm -rf web/dist desktop/ui/dist
