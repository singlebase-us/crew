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
        win-clippy win-test win-e2e e2e serve \
        desktop-check desktop-win desktop-installer vendor clean

help: ## 列出所有目标
	@grep -E '^[a-zA-Z0-9_-]+:.*## ' $(MAKEFILE_LIST) | awk -F':.*## ' '{printf "  %-18s %s\n", $$1, $$2}'

build: ## 调试构建主程序 crew（PLATFORM=host|linux|windows，默认 host）
	$(PLATFORM_ENV) $(CARGO) build $(PLATFORM_TARGET)

release: ## 发布构建主程序 crew（PLATFORM 同 build，默认 host）
	$(PLATFORM_ENV) $(CARGO) build --release $(PLATFORM_TARGET)

examples: ## 构建假 hc、假 agent（集成测试依赖它们）
	$(CARGO) build --examples

fmt: ## 格式化
	$(CARGO) fmt

fmt-check: ## 检查格式
	$(CARGO) fmt --check

clippy: ## 静态检查（警告即失败）
	$(CARGO) clippy --all-targets -- -D warnings

# 先构建 examples：单跑集成测试时假程序缺失会 panic，改过的假程序也可能还是旧的。
test: examples ## 全部测试
	$(CARGO) test

check: fmt-check clippy test ## 提交前必须通过的三条检查

win-clippy: ## 交叉检查原生 Windows（x86_64-pc-windows-gnu）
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

desktop-check: ## 桌面外壳的三条检查（Linux 需 webkit2gtk）
	$(CARGO) fmt --check -p crew-desktop
	$(CARGO) clippy -p crew-desktop --all-targets -- -D warnings
	$(CARGO) test -p crew-desktop

desktop-win: ## 交叉编译 Windows 版桌面外壳
	CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER=$(WIN_LINKER) \
	  $(CARGO) build -p crew-desktop --target $(WIN_TARGET)

# 交叉编译 release 的 crew.exe、crew-desktop.exe，用 makensis 打包；没有 makensis 时下载到 target/tools/nsis（不需要 sudo）。
desktop-installer: ## 构建 Windows 安装包 target/installer/crew-<版本>-x64-setup.exe
	@CARGO="$(CARGO)" CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER=$(WIN_LINKER) bash scripts/desktop-installer.sh

vendor: ## 重新生成 web/vendor（需要 npm，会联网）
	bash scripts/vendor-codemirror.sh

clean: ## 清理构建产物
	$(CARGO) clean
