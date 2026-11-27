// 桌面选择页与托盘的中文词典（DESIGN 第 21 条）：key 是代码里的英文原句，值是中文。
// 复数文案（`t(["{n} item", "{n} items"], { n })`）按 other 形（第二项）查；中文不分单复数。
// 缺哪条就显示英文，不报错，所以改了英文原句要顺手改这里的 key。

export const ZH_CN: Readonly<Record<string, string>> = {
  // 选择页
  "Advanced": "高级",
  "Starting {cmd}{where}…": "正在启动 {cmd}{where}…",
  " ({where})": "（{where}）",
  " ({where}; the first start searches for crew in the distro, which can take a few seconds)": "（{where}，首次要在发行版里查找 crew，可能要几秒）",
  "Shell config: ": "外壳配置：",
  "crew executable (empty: automatic)": "crew 可执行文件（留空：自动）",
  "When empty, the bundled {bundled} is used.": "留空时使用自带的 {bundled}。",
  "The bundled crew was not found (rerunning the installer fixes it); when empty, only the saved path described below is used.": "没有找到自带的 crew（重新运行安装包可以修复），留空时只能用下面说的已保存路径。",
  "The saved path {exe} is used only when no automatic crew is found; to pin it, paste it into the box above.": "已保存的路径 {exe} 只在找不到自动的 crew 时使用；要固定用它，把它填进上面的框。",
  "When empty, crew is searched for automatically; the last match was {found}.": "留空时自动查找；上次找到的是 {found}。",
  "When empty, crew-rs is searched for in the distro (the login shell's PATH, ~/.cargo/bin, ~/.local/bin and so on).": "留空时在发行版里自动查找 crew-rs（登录 shell 的 PATH、~/.cargo/bin、~/.local/bin 等）。",
  "/home/you/…/crew": "/home/你/…/crew",
  "C:\\Users\\you\\…\\crew.exe": "C:\\Users\\你\\…\\crew.exe",
  "/home/you/.cargo/bin/crew": "/home/你/.cargo/bin/crew",
  "Hint: ": "提示：",
  "Choose where {cmd} runs. Staff data stays in that system; the shell only opens its web page.": "选择 {cmd} 在哪里运行。员工数据留在那个系统里，外壳只打开它的网页。",
  "This PC": "本机",
  "WSL: {distro}": "WSL：{distro}",
  "Run location": "运行位置",
  "open crew from the Start menu or the install directory, not this page directly in a browser": "从开始菜单或安装目录打开 crew，不要用浏览器直接打开这份页面",
  "page is not connected to the desktop shell (Tauri IPC not found)": "页面没有连上桌面外壳（找不到 Tauri 的 IPC）",
  "quit crew from the tray menu (or close the window if there is no tray icon), then open it again": "从托盘菜单退出 crew（没有托盘图标时关闭窗口），再重新打开",
  "Start": "启动",
  "A path you fill in is always used, instead of the bundled crew. Enter the full path to {exe} from the Windows build of crew-rs; you can paste what Explorer's \"Copy as path\" gives (quotes are fine). The working directory defaults to the user home directory.": "填了路径就固定用它，不再用自带的 crew；要填 Windows 版 crew-rs 的 {exe}完整路径，可以直接粘贴资源管理器「复制为路径」的结果（带引号也行）。工作目录默认是用户主目录。",
  "Working directory (the current project for crew serve; empty: default)": "工作目录（crew serve 的「当前项目」，留空：默认）",
  "Once you fill in a path it is used as is, with no automatic search; enter an absolute path inside the distro ({exec} does not load the shell config). The working directory may be {home} or an absolute path, {home} by default.": "填了路径就固定用它，不再自动查找；要填发行版里的绝对路径（{exec}不加载 shell 配置）。工作目录填 {home} 或绝对路径，默认 {home}。",

  // 托盘（经 set_tray_texts 交给外壳）
  "Open window": "打开窗口",
  "Switch location": "切换运行位置",
  "Quit": "退出",
};
