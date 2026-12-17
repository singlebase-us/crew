# crew-rs 常用命令的入口。命令本身以 AGENTS.md 和 docs/PLAN.md 为准，这里只是简写。
# make install 会覆盖本机已装的 crew（~/.cargo/bin/crew 与 Windows 上的安装），只在用户要装时跑。

CARGO ?= cargo

# 所有 worktree 共用一个编译缓存（AGENTS.md「构建」）：各开私有 target 曾把 WSL 所在的 C: 写满（2026-12-02）。
# 环境里已经设了 CARGO_TARGET_DIR 就用它。共用时的正确性由 .cargo/config.toml 保证（换 worktree 就重编本仓库的
# crate），检查是 scripts/shared-target-check.sh。
export CARGO_TARGET_DIR ?= $(HOME)/.cache/cargo-target/crew-rs

# 重型目标开始前的磁盘护栏（scripts/disk-guard.sh）：/、target 所在的盘、WSL 下的 C: 任一低于它就失败。
MIN_FREE_GB ?= 20
GUARD = @bash scripts/disk-guard.sh $(MIN_FREE_GB) "$(CARGO_TARGET_DIR)"

# 每条 cargo 命令都拿同一把锁，「编」和「用」放在同一次加锁里：target/debug/crew、假程序、测试二进制是各 worktree
# 共用的同一个文件，别的 worktree 在你编完、还没用完时重编，就会把它换成别的分支的（2026-12-02 实测两次）。
# cargo 自己本来就让各次构建排队，这把锁多管的只是「编完到用完」这一段。直接敲 cargo 不拿锁，所以开发中一律用 make。
LOCK = mkdir -p "$(CARGO_TARGET_DIR)" && flock -w 3600 "$(CARGO_TARGET_DIR)/.crew-build.lock"

# 本 worktree 编出的 crew 与假程序，编完在锁内复制到这里（target 之外、按 worktree 分开，别的 worktree 重编也不会换掉）。
# make serve / dev-install 与 verify-crew 默认用这里的；scripts/lib/target-dir.sh 的 worktree_bin_dir 算出同一个路径。
WORKTREE_KEY := $(shell printf '%s' "$(CURDIR)" | cksum | cut -d' ' -f1)
BIN_DIR := $(CARGO_TARGET_DIR)/by-worktree/$(notdir $(CURDIR))-$(WORKTREE_KEY)
COPY_CREW = mkdir -p "$(BIN_DIR)" && cp "$(CARGO_TARGET_DIR)/debug/crew" "$(BIN_DIR)/.crew.tmp" && mv -f "$(BIN_DIR)/.crew.tmp" "$(BIN_DIR)/crew"
COPY_EXAMPLES = mkdir -p "$(BIN_DIR)/examples" && for f in fake-hc fake-agent; do \
  cp "$(CARGO_TARGET_DIR)/debug/examples/$$f" "$(BIN_DIR)/examples/.$$f.tmp" && mv -f "$(BIN_DIR)/examples/.$$f.tmp" "$(BIN_DIR)/examples/$$f" || exit 1; done

# 前端产物按需构建：desktop/ui/dist 比任何前端源码新就不重跑 pnpm（重跑会刷新产物的 mtime，进而重编整个
# crew-desktop）。网页与选择页都构建进这一个目录，由 crew app 打包（PLAN §4.31）。
WEB_SOURCES := $(shell find web/src desktop/ui/src -type f 2>/dev/null) $(wildcard web/app.html desktop/ui/index.html \
  vite.config.ts web/vite.config.ts desktop/ui/vite.config.ts package.json pnpm-lock.yaml tsconfig.json)
WEB_STAMP := desktop/ui/dist/.built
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
        win-clippy win-test win-e2e e2e serve check-all check-release-native verify verify-stop \
        desktop-check desktop-win desktop-win-clippy desktop-installer web web-check web-test \
        i18n-release-check clean install install-linux install-windows \
        cli dev-install test-file test-lib check-web disk-guard clean-cache gc-worktrees shared-target-check install-test install-test-win \
        release-test dist dist-linux dist-windows dist-macos publish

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

# 前端产物不入库（.gitignore 里是 desktop/ui/dist/）：crew app（crew-desktop）编译前必须有它，
# tauri.conf.json 的 frontendDist 指向它；crew 本身不再嵌网页（PLAN §4.31）。
web: ## 构建前端产物（pnpm install --frozen-lockfile && pnpm build，需要 Node ≥ 22.12 + pnpm 10）
	pnpm install --frozen-lockfile
	pnpm build
	@touch $(WEB_STAMP)

# 只在前端源码比 dist 新时才重建（其余目标都用它）；要无条件重建就 make web。
$(WEB_STAMP): $(WEB_SOURCES)
	pnpm install --frozen-lockfile
	pnpm build
	@touch $@

web-check: ## 前端类型检查（tsc --noEmit，严格模式）
	pnpm exec tsc --noEmit

web-bundle-test: $(WEB_STAMP) ## crew app 页面产物（desktop/ui/dist）的 CSP 与打包规则：先按需构建，再跑 web/bundle.test.ts
	node --experimental-strip-types --test web/bundle.test.ts

web-test: ## 前端与 pi 扩展的纯函数单元测试、i18n 棘轮（node --test，不经打包；web/src、desktop/ui/src、pi-extension/src 下的 *.test.ts + scripts/i18n.mjs check）
	node --experimental-strip-types --test 'web/src/**/*.test.ts' 'desktop/ui/src/**/*.test.ts' 'pi-extension/src/**/*.test.ts'
	node --experimental-strip-types scripts/i18n.mjs check

build: disk-guard ## 调试构建 workspace 的默认成员（PLATFORM=host|linux|windows，默认 host）；只要 crew 用 make cli
	$(LOCK) env $(PLATFORM_ENV) $(CARGO) build $(PLATFORM_TARGET)

release: disk-guard ## 发布构建主程序 crew（PLATFORM 同 build，默认 host）
	$(LOCK) env $(PLATFORM_ENV) $(CARGO) build --release $(PLATFORM_TARGET)

examples: ## 构建假 hc、假 agent（集成测试依赖它们），并复制到本 worktree 的 BIN_DIR/examples
	$(LOCK) sh -c '$(CARGO) build --examples && $(COPY_EXAMPLES)'

fmt: ## 格式化
	$(CARGO) fmt

fmt-check: ## 检查格式
	$(CARGO) fmt --check

clippy: disk-guard ## 静态检查（警告即失败）
	$(LOCK) $(CARGO) clippy --all-targets -- -D warnings

# 先构建 examples：单跑集成测试时假程序缺失会 panic，改过的假程序也可能还是旧的。
test: disk-guard ## 全部测试（先编假程序，编与跑在同一次加锁里）
	$(LOCK) sh -c '$(CARGO) build --examples && $(CARGO) test'

check: disk-guard $(WEB_STAMP) fmt-check clippy test web-check web-test web-bundle-test shared-target-check install-test commit-trailers-check release-test ## 交付前的全量检查（前端构建 + 类型检查 + 单元测试 + 主 crate 三条 + 共用 target 检查）；开发中用 make cli / test-file / test-lib / check-web

# 非 WSL 机器上发布脚本用的检查：check-all 去掉只能在 WSL 跑的 install-test-win。
check-release-native: disk-guard check win-clippy desktop-check desktop-win-clippy ## 发布脚本在非 WSL 机器上的完整检查（不含 install-test-win）

# 合并前的完整检查：主 crate 三条 + 两边的 Windows 交叉 clippy + 桌面外壳三条（Linux 需 webkit2gtk）。
# 从 check-release-native 派生，别另抄一份依赖：以后加检查只改 check-release-native，两边不会不同步。
check-all: check-release-native install-test-win ## 合并前的完整检查（含 Windows 与桌面外壳）

# 对外文档只有 README 有英文译本（DESIGN 第 21 条）：过期不阻塞提交，只卡发布。流程见 docs/i18n/README.md。
i18n-release-check: ## 发布前必过：README.md 的英文译本不得落后于 README.zh-CN.md
	node scripts/i18n.mjs release-check

win-clippy: disk-guard ## 交叉检查原生 Windows（x86_64-pc-windows-gnu）
	$(LOCK) $(CARGO) clippy --target $(WIN_TARGET) --all-targets -- -D warnings

win-test: ## 在原生 Windows 上跑全部测试（耗时长）
	$(GUARD)
	$(LOCK) bash scripts/win-test.sh

win-e2e: ## 原生 Windows 上真实 hc + 假 agent 联调
	$(GUARD)
	$(LOCK) bash scripts/win-e2e.sh

e2e: examples ## Linux 上真实 hc + 假 agent 联调
	$(LOCK) bash scripts/e2e-run.sh

# 用临时 CREW_HOME，不碰真实的 ~/.crew。
serve: cli ## 用临时 CREW_HOME 起 HTTP 调试接口（curl 带 X-Crew-Token；用 make cli 复制到 BIN_DIR 的那份，不拿锁、不随别的 worktree 重编而变）
	CREW_HOME=$$(mktemp -d) "$(BIN_DIR)/crew" serve

desktop-check: disk-guard $(WEB_STAMP) ## 桌面外壳的三条检查（Linux 需 webkit2gtk）
	$(CARGO) fmt --check -p crew-desktop
	$(LOCK) $(CARGO) clippy -p crew-desktop --all-targets -- -D warnings
	$(LOCK) $(CARGO) test -p crew-desktop

desktop-win: disk-guard $(WEB_STAMP) ## 交叉编译 Windows 版桌面外壳（MODE=debug|release，默认 debug）
	$(LOCK) env CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER=$(WIN_LINKER) \
	  $(CARGO) build -p crew-desktop $(MODE_FLAG) --target $(WIN_TARGET)

# 前端开发（docs/dev/frontend.md）：vite 热更新 + 开发版 crew-desktop（devUrl、devtools）；Ctrl+C 结束。
app-dev: disk-guard ## 前端开发：vite 热更新 + 开发版 crew app，后端是本 worktree 的 crew（Linux / WSLg / macOS）
	bash scripts/app-dev.sh

app-mock: disk-guard ## 同 app-dev，但页面用 mock 后端（web/dev/mock），不要 crew 与 hc
	bash scripts/app-dev.sh --mock

app-dev-windows: disk-guard ## 在 WSL 里：vite 留在 WSL，开发版 crew-desktop.exe 跑在 Windows（热更新，后端经 wsl.exe）
	bash scripts/app-dev.sh --windows

app-mock-windows: disk-guard ## 同 app-dev-windows，但页面用 mock 后端
	bash scripts/app-dev.sh --windows --mock

web-mock: ## 只起 vite 的 mock 模式，在浏览器里打开 http://127.0.0.1:5173/app.html（不要外壳、crew、hc）
	CREW_MOCK=1 pnpm exec vite --config web/vite.config.ts

desktop-win-clippy: disk-guard $(WEB_STAMP) ## 交叉检查 Windows 版桌面外壳
	$(LOCK) env CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER=$(WIN_LINKER) \
	  $(CARGO) clippy -p crew-desktop --target $(WIN_TARGET) --all-targets -- -D warnings

# 用 verify-crew skill 起隔离环境（临时 HOME/CREW_HOME、假 hc/agent、crew serve、基线员工），并跑 doctor。
verify: ## 起 verify-crew 隔离环境并自检（RUN=<仓库外目录>，默认 $TMPDIR/crew-verify/make）
	$(VERIFY) launch --run-dir "$(RUN)" && $(VERIFY) doctor --run-dir "$(RUN)"

verify-stop: ## 停掉 make verify 起的环境，保留证据（RUN 同上）
	$(VERIFY) stop --run-dir "$(RUN)"

# 交叉编译 release 的 crew.exe、crew-desktop.exe，用 makensis 打包；没有 makensis 时下载到 cargo 的 target 目录下的 tools/nsis（不需要 sudo）。
desktop-installer: disk-guard $(WEB_STAMP) ## 构建 Windows 安装包 <cargo 的 target 目录>/installer/crew-<版本>-x64-setup.exe
	@$(LOCK) env CARGO="$(CARGO)" CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER=$(WIN_LINKER) bash scripts/desktop-installer.sh

# 装到本机。Windows 那边只能在 WSL 里装，有 crew 在运行时拒绝（scripts/install-windows.sh）。
# 安装路径按 cargo install 的规则算（CARGO_INSTALL_ROOT → CARGO_HOME → ~/.cargo）。
define INSTALL_LINUX
$(LOCK) $(CARGO) install --path . --locked --force
@bin="$${CARGO_INSTALL_ROOT:-$${CARGO_HOME:-$$HOME/.cargo}}/bin/crew"; \
  if [ ! -x "$$bin" ]; then \
    printf 'crew: %s\nhint: %s\n' "cargo install succeeded but $$bin is not there" \
      "cargo printed the real path above (install.root in a cargo config changes it); run <that path> --version to check" >&2; \
    exit 1; \
  fi; \
  echo "$$bin"; "$$bin" --version
endef

define INSTALL_WINDOWS
@$(LOCK) env CARGO="$(CARGO)" CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER=$(WIN_LINKER) bash scripts/install-windows.sh
endef

install-linux: disk-guard ## 装到本机 Linux（release，cargo install --path . --locked --force），打印安装路径与 crew --version；开发中用 make dev-install
	$(INSTALL_LINUX)

install-windows: disk-guard $(WEB_STAMP) ## 在 WSL 里构建安装包并静默装到本机 Windows，装完校验 sha256（有 crew 在运行时拒绝）；只编 Windows 产物
	$(INSTALL_WINDOWS)

# 先 --check：不在 WSL 或 Windows 上有 crew 在运行时，在构建和动 Linux 这边之前就失败，不装一半。
# web 不写成依赖：依赖先于 recipe 执行，那样 --check 就排到前端构建后面去了。
install: ## 两边都装：本机 Linux + 本机 Windows（只能在 WSL 里；纯 Linux 用 make install-linux）
	$(GUARD)
	@bash scripts/install-windows.sh --check
	@$(MAKE) --no-print-directory $(WEB_STAMP)
	$(INSTALL_LINUX)
	$(INSTALL_WINDOWS)

# ---- 开发期按需目标：只编用到的东西。交付前再跑 make check（改了 Windows / 桌面相关的再加 check-all）。----

cli: disk-guard ## 只编 Linux 的 crew 主程序（调试构建），在锁内复制到本 worktree 的 BIN_DIR；打印那份的路径
	$(LOCK) sh -c '$(CARGO) build --bin crew && $(COPY_CREW)'
	@echo "$(BIN_DIR)/crew"

dev-install: cli ## 把 make cli 编出的调试版 crew 原子地装到 ~/.cargo/bin（不另编 release）；打印 crew --version
	@bin="$${CARGO_INSTALL_ROOT:-$${CARGO_HOME:-$$HOME/.cargo}}/bin"; mkdir -p "$$bin" && \
	  cp "$(BIN_DIR)/crew" "$$bin/.crew.new" && mv -f "$$bin/.crew.new" "$$bin/crew" && \
	  echo "$$bin/crew" && "$$bin/crew" --version

test-file: disk-guard ## 只跑一个集成测试文件：make test-file T=cli_run（先编假程序）
	@[ -n "$(T)" ] || { echo "crew: missing T=<tests/ 下的文件名，不带 .rs>" >&2; echo "hint: make test-file T=cli_run" >&2; exit 2; }
	$(LOCK) sh -c '$(CARGO) build --examples && $(CARGO) test --test $(T)'

# 库单测也要假程序（hc::tests 等用 debug/examples/fake-hc）：和 test、test-file 一样在同一次加锁里先编，
# 否则用到的可能是别的 worktree 刚编的那份（2026-12-02 hc-protocol-d 的偶发失败）。
test-lib: disk-guard ## 只跑库的单元测试（先编假程序），可按名字过滤：make test-lib M=memory::similar
	$(LOCK) sh -c '$(CARGO) build --examples && $(CARGO) test --lib $(M)'

install-test: ## install/install.sh 的测试（file:// 假 release，只要 sh、curl、tar，几秒）
	bash scripts/install-test.sh

commit-trailers-check: ## 分支上未合入 main 的提交信息不得带 Co-Authored-By（先跑脚本自测，再查真实范围；几秒）
	bash scripts/commit-trailers-check-test.sh
	bash scripts/commit-trailers-check.sh

install-test-win: ## install/install.ps1 的测试（WSL 里经 interop 调 powershell.exe；不装东西）
	bash scripts/install-test-win.sh

check-web: ## 只改了前端时的检查：类型检查 + 前端单测 + i18n（不编 Rust）
	pnpm exec tsc --noEmit
	@$(MAKE) --no-print-directory web-test

shared-target-check: ## 多个 worktree 共用 CARGO_TARGET_DIR 时，编出来的是本 worktree 的代码（几秒）
	@bash scripts/shared-target-check.sh

disk-guard: ## 磁盘护栏：/、target 所在的盘、WSL 下的 C: 可用空间都要 ≥ MIN_FREE_GB（默认 20）
	$(GUARD)

clean-cache: ## 只删 crew-rs 自己的编译缓存（共用 target）；ALL=1 连同各 worktree 遗留的 target/
	@bash scripts/clean-cache.sh

gc-worktrees: ## 列出分支已合并、工作区干净的 worktree；CONFIRM=1 才删（只删目录，不删分支）
	@bash scripts/gc-worktrees.sh

# ---- 发布（ADR 0012、PLAN §4.41）：产物全部在本机构建，发布由人工执行；没有在终端手打版本号就不会推送。----

release-test: ## 发布脚本的测试（临时 git 仓库 + 本地 bare 远端 + 假 gh；不联网、不推送；几秒）
	@bash scripts/release-test.sh

# Linux CLI 发布成静态链接的 musl 二进制（只要 rust-std，不要 musl-gcc；ADR 0012 附录 B）。
# 编完在同一次加锁里复制到 $(BIN_DIR)/release/（同 make cli 的 BIN_DIR）：别的 worktree 随后重编共用 target 也换不掉要发的产物。
RELEASE_BIN := $(BIN_DIR)/release

dist-linux: disk-guard ## 发布构建：Linux x86_64 musl 的 crew（带 CREW_BUILD_CHANNEL=release），在锁内复制到 BIN_DIR/release；需 rustup target add x86_64-unknown-linux-musl
	$(LOCK) sh -c 'env CREW_BUILD_CHANNEL=release $(CARGO) build --release --locked --target x86_64-unknown-linux-musl -p crew-rs --bin crew \
	  && mkdir -p "$(RELEASE_BIN)" && cp "$(CARGO_TARGET_DIR)/x86_64-unknown-linux-musl/release/crew" "$(RELEASE_BIN)/.crew-linux.tmp" \
	  && mv -f "$(RELEASE_BIN)/.crew-linux.tmp" "$(RELEASE_BIN)/crew-x86_64-unknown-linux-musl"'

dist-windows: disk-guard $(WEB_STAMP) ## 发布构建：Windows 安装包（含 LICENSE 与 THIRD-PARTY-LICENSES.txt），在锁内复制安装包与 stage 到 BIN_DIR/release/windows
	$(LOCK) sh -c 'mkdir -p "$(RELEASE_BIN)/windows-licenses" \
	  && python3 scripts/release/third-party-licenses.py --package crew-rs --package crew-desktop --target $(WIN_TARGET) --append web/LICENSES.txt > "$(RELEASE_BIN)/windows-licenses/THIRD-PARTY-LICENSES.txt" \
	  && out=$$(env CARGO="$(CARGO)" CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER=$(WIN_LINKER) CREW_INSTALLER_LICENSES="$(RELEASE_BIN)/windows-licenses" bash scripts/desktop-installer.sh) \
	  && rm -rf "$(RELEASE_BIN)/windows" && mkdir -p "$(RELEASE_BIN)/windows" \
	  && cp "$$out" "$(RELEASE_BIN)/windows/" && cp -r "$$(dirname "$$out")/stage" "$(RELEASE_BIN)/windows/stage"'

dist-macos: disk-guard ## 发布构建：macOS 两个架构的 crew（zig + cargo-zigbuild + SDKROOT）；缺了就打印 MISSING 并 exit 0
	$(LOCK) bash scripts/release/build-macos.sh

dist: ## 准备发布 V=<x.y.z>：升版本、检查、构建、组装、校验、打印摘要；不进闸门、不推送，结束时撤销本地提交与 tag
	@[ -n "$(V)" ] || { echo "crew: missing V=<x.y.z>" >&2; echo "hint: make dist V=0.1.0" >&2; exit 2; }
	@bash scripts/release.sh --dry-run "$(V)"

publish: ## 发布 V=<x.y.z>：准备 → 闸门（终端里手打版本号才继续）→ push main、push tag、草稿 release、上传、核对、公开
	@[ -n "$(V)" ] || { echo "crew: missing V=<x.y.z>" >&2; echo "hint: make publish V=0.1.0" >&2; exit 2; }
	@bash scripts/release.sh "$(V)"

clean: ## 清理构建产物（含前端 dist，不含 node_modules）
	$(LOCK) $(CARGO) clean
	rm -rf web/dist desktop/ui/dist
