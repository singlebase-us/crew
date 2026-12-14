#!/usr/bin/env bash
# make desktop-installer：在 Linux / WSL 里交叉编译 release 的 crew.exe 和 crew-desktop.exe，
# 再用 makensis 打成按用户安装的 setup.exe（PLAN §4.12「安装包」，§2「安装包工具」）。
# stdout 只输出安装包路径；进度写 stderr。
set -euo pipefail

root=$(cd "$(dirname "$0")/.." && pwd)
cd "$root"

target=x86_64-pc-windows-gnu
cargo=${CARGO:-cargo}
# cargo 的实际输出目录：认 CARGO_TARGET_DIR 与 .cargo/config.toml 的 build.target-dir。
. "$root/scripts/lib/target-dir.sh"
target_dir=$(cargo_target_dir "$root")
src=$target_dir/$target/release
stage=$target_dir/installer/stage
version=$(sed -n 's/^version = "\(.*\)"$/\1/p' desktop/Cargo.toml | head -n 1)
out=$target_dir/installer/crew-$version-x64-setup.exe
export CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER=${CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER:-x86_64-w64-mingw32-gcc}

fail() {
  printf 'crew: %s\nhint: %s\n' "$1" "$2" >&2
  exit "${3:-3}"
}

[ -n "$version" ] || fail "读不到 desktop/Cargo.toml 的 version" "确认该文件里有 version = \"x.y.z\"" 1
command -v "$CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER" >/dev/null \
  || fail "找不到 $CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER" "安装 mingw-w64（Ubuntu：sudo apt install mingw-w64），并 rustup target add $target"

echo "== 构建 crew.exe、crew-desktop.exe（release，$target）" >&2
"$cargo" build --release --target "$target" -p crew-rs --bin crew
# tauri/custom-protocol 与 tauri build 一致：页面从嵌入的资源加载，不走开发服务器。
"$cargo" build --release --target "$target" -p crew-desktop --features tauri/custom-protocol

# makensis：$MAKENSIS → PATH → <cargo 的 target 目录>/tools/nsis（apt-get download 解包，不需要 sudo）。
makensis=${MAKENSIS:-}
if [ -z "$makensis" ] && command -v makensis >/dev/null; then
  makensis=$(command -v makensis)
fi
if [ -z "$makensis" ]; then
  tools=$target_dir/tools/nsis
  if [ ! -x "$tools/root/usr/bin/makensis" ]; then
    command -v apt-get >/dev/null && command -v dpkg >/dev/null \
      || fail "找不到 makensis" "安装 NSIS 3（例如 sudo apt install nsis），或用 MAKENSIS=<路径> 指定"
    echo "== 下载 NSIS 到 $tools（apt-get download，不需要 sudo）" >&2
    rm -rf "$tools"
    mkdir -p "$tools/debs"
    (cd "$tools/debs" && apt-get download nsis nsis-common >&2) \
      || fail "apt-get download nsis nsis-common 失败" "检查网络和 apt 源，或 sudo apt install nsis 后重试"
    for deb in "$tools"/debs/*.deb; do
      dpkg -x "$deb" "$tools/root"
    done
  fi
  makensis=$tools/root/usr/bin/makensis
  export NSISDIR=$tools/root/usr/share/nsis
fi

echo "== 打包（$makensis）" >&2
rm -rf "$stage"
mkdir -p "$stage"
for f in crew-desktop.exe crew.exe WebView2Loader.dll; do
  [ -f "$src/$f" ] || fail "缺少 $src/$f" "确认上面的 cargo build 成功；WebView2Loader.dll 由 webview2-com-sys 的构建脚本放到同目录"
  cp "$src/$f" "$stage/$f"
done
# 许可证随安装包装进安装目录（crew.nsi 在文件存在时才装）。LICENSE 取仓库根的；THIRD-PARTY-LICENSES.txt 由发布流程生成，
# 放在 CREW_INSTALLER_LICENSES 指的目录里（make dist-windows 设置；普通 make desktop-installer 的源码构建没有它，就不带）。
cp "$root/LICENSE" "$stage/LICENSE"
if [ -n "${CREW_INSTALLER_LICENSES:-}" ]; then
  [ -f "$CREW_INSTALLER_LICENSES/THIRD-PARTY-LICENSES.txt" ] \
    || fail "找不到 $CREW_INSTALLER_LICENSES/THIRD-PARTY-LICENSES.txt" "先生成它：python3 scripts/release/third-party-licenses.py，见 make dist-windows" 1
  cp "$CREW_INSTALLER_LICENSES/THIRD-PARTY-LICENSES.txt" "$stage/THIRD-PARTY-LICENSES.txt"
fi
# 去掉调试符号，安装包小一半以上；DLL 是微软的原件，不动。
strip=x86_64-w64-mingw32-strip
if command -v "$strip" >/dev/null; then
  "$strip" "$stage/crew-desktop.exe" "$stage/crew.exe"
fi
"$makensis" -V2 -INPUTCHARSET UTF8 \
  "-DVERSION=$version" "-DSRCDIR=$stage" "-DOUTFILE=$out" "-DICON=$root/desktop/icons/icon.ico" \
  desktop/installer/crew.nsi >&2
echo "$out"
