# crew-rs 常用命令的入口。命令本身以 AGENTS.md 和 docs/PLAN.md 为准，这里只是简写。
# make install 会覆盖本机已装的 crew（~/.cargo/bin/crew 与 Windows 上的安装），只在用户要装时跑。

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
        i18n-release-check clean install install-linux install-windows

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

web-test: ## 前端与 pi 扩展的纯函数单元测试、i18n 棘轮（node --test，不经打包；web/src、desktop/ui/src、pi-extension/src 下的 *.test.ts + scripts/i18n.mjs check）
	node --experimental-strip-types --test 'web/src/**/*.test.ts' 'desktop/ui/src/**/*.test.ts' 'pi-extension/src/**/*.test.ts'
	node --experimental-strip-types scripts/i18n.mjs check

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

# 对外文档只有 README 有英文译本（DESIGN 第 21 条）：过期不阻塞提交，只卡发布。流程见 docs/i18n/README.md。
i18n-release-check: ## 发布前必过：README.md 的英文译本不得落后于 README.zh-CN.md
	node scripts/i18n.mjs release-check

win-clippy: web ## 交叉检查原生 Windows（x86_64-pc-windows-gnu）
	$(CARGO) clippy --target $(WIN_TARGET) --all-targets -- -D warnings

win-test: ## 在原生 Windows 上跑全部测试（耗时长）
	bash scripts/win-test.sh

win-e2e: ## 原生 Windows 上真实 hc + 假 agent 联调
	bash scripts/win-e2e.sh

e2e: examples ## Linux 上真实 hc + 假 agent 联调
	bash scripts/e2e-run.sh

# 用临时 CREW_HOME，不碰真实的 ~/.crew。
serve: build ## 用临时 CREW_HOME 起本地网页（cargo run，跟随 cargo 的 target 目录）
	CREW_HOME=$$(mktemp -d) $(CARGO) run -q --bin crew -- serve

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

# 交叉编译 release 的 crew.exe、crew-desktop.exe，用 makensis 打包；没有 makensis 时下载到 cargo 的 target 目录下的 tools/nsis（不需要 sudo）。
desktop-installer: web ## 构建 Windows 安装包 <cargo 的 target 目录>/installer/crew-<版本>-x64-setup.exe
	@CARGO="$(CARGO)" CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER=$(WIN_LINKER) bash scripts/desktop-installer.sh

# 装到本机。Windows 那边只能在 WSL 里装，有 crew 在运行时拒绝（scripts/install-windows.sh）。
# 安装路径按 cargo install 的规则算（CARGO_INSTALL_ROOT → CARGO_HOME → ~/.cargo）。
define INSTALL_LINUX
$(CARGO) install --path . --locked --force
@bin="$${CARGO_INSTALL_ROOT:-$${CARGO_HOME:-$$HOME/.cargo}}/bin/crew"; \
  if [ ! -x "$$bin" ]; then \
    printf 'crew: %s\nhint: %s\n' "cargo install succeeded but $$bin is not there" \
      "cargo printed the real path above (install.root in a cargo config changes it); run <that path> --version to check" >&2; \
    exit 1; \
  fi; \
  echo "$$bin"; "$$bin" --version
endef

define INSTALL_WINDOWS
@CARGO="$(CARGO)" CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER=$(WIN_LINKER) bash scripts/install-windows.sh
endef

install-linux: web ## 装到本机 Linux（cargo install --path . --locked --force），打印安装路径与 crew --version
	$(INSTALL_LINUX)

install-windows: web ## 在 WSL 里构建安装包并静默装到本机 Windows，装完校验 sha256（有 crew 在运行时拒绝）
	$(INSTALL_WINDOWS)

# 先 --check：不在 WSL 或 Windows 上有 crew 在运行时，在构建和动 Linux 这边之前就失败，不装一半。
# web 不写成依赖：依赖先于 recipe 执行，那样 --check 就排到前端构建后面去了。
install: ## 两边都装：本机 Linux + 本机 Windows（只能在 WSL 里；纯 Linux 用 make install-linux）
	@bash scripts/install-windows.sh --check
	@$(MAKE) --no-print-directory web
	$(INSTALL_LINUX)
	$(INSTALL_WINDOWS)

clean: ## 清理构建产物（含前端 dist，不含 node_modules）
	$(CARGO) clean
	rm -rf web/dist desktop/ui/dist
