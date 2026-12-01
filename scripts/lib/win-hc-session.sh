# 原生 Windows 联调脚本共用：只认、只清理、只停本脚本自己的测试 core（AGENTS.md「测试」末条）。
# 用法（先 source，再定义 say）：
#   win_hc_claim <session>    确认 <session> 的 core 是本脚本新起的，成功后才把它记进 WIN_HC_OWNED；
#                             确认不了就返回 1，什么都不 kill
#   win_hc_release            对 WIN_HC_OWNED 里的每个 core：kill / rm 其中全部终端，再 hc server stop，
#                             再结束命令行里带着这个会话名的残留 holder；
#                             一个都没认领时只打印手工清理命令
# 需要的变量：HC（hc.exe 的 WSL 路径）、HC_SESSION（调用方的会话名，经 WSLENV 传给 Windows 进程）。
#
# 为什么要先确认：hcw 靠 WSLENV 把 HC_SESSION 带给 hc.exe；WSLENV 被改坏时 hc.exe 连的就是用户默认的
# core，这时按 `ls --all` 扫着 kill 会结束用户的员工和 Commander。确认依据（缺一不可）：
# 1. 起之前这个会话名的 core 连不上（新名字不该有 core；连得上说明连到了别人的 core 或名字撞了）；
# 2. 同样方式起的 Windows 进程看得到这个 HC_SESSION；
# 3. 起之后 core 是空的，core id 和默认 core 不同；
# 4. 有这个会话名的命名管道 `\\.\pipe\herdr-core-<用户>-<会话名>.sock`。
#
# 演练：CREW_E2E_DRILL_DROP_SESSION=1 时故意不把 HC_SESSION 放进 WSLENV，用来证明这时不会碰用户的 core。

WIN_HC_OWNED=()
WIN_HC_REFUSED=()

if [ "${CREW_E2E_DRILL_DROP_SESSION:-}" = 1 ]; then
  WSLENV=$(printf '%s' "${WSLENV:-}" | tr ':' '\n' | grep -vx 'HC_SESSION' | paste -sd: -)
  export WSLENV
fi

# 在 /mnt/c 下运行 hc.exe（cwd 在 WSL 路径上时 interop 会警告）。
win_hc() { (cd /mnt/c && "$HC" "$@"); }

# 命名管道里有没有 <session> 的 core：-EncodedCommand 避免 interop 吃掉引号。
win_hc_pipe_exists() {
  local script="\$ProgressPreference = 'SilentlyContinue'; [IO.Directory]::GetFiles('\\\\.\\pipe\\') | Where-Object { \$_ -like '*herdr-core-*-$1.sock' }"
  /mnt/c/Windows/System32/WindowsPowerShell/v1.0/powershell.exe -NoProfile -NonInteractive \
    -EncodedCommand "$(printf '%s' "$script" | iconv -t UTF-16LE | base64 -w0)" 2>/dev/null | tr -d '\r' | grep -q .
}

win_hc_claim() {
  local session=$1 seen default_id status
  if HC_SESSION=$session win_hc server status --json >/dev/null 2>&1; then
    say "不认领 $session：起之前它的 core 就连得上（HC_SESSION 可能没传到 hc.exe，连到的是别人的 core）"
    WIN_HC_REFUSED+=("$session")
    return 1
  fi
  seen=$(cd /mnt/c && HC_SESSION=$session cmd.exe /c 'echo %HC_SESSION%' 2>/dev/null | tr -d '\r')
  if [ "$seen" != "$session" ]; then
    say "不认领 $session：Windows 进程看到的 HC_SESSION 是「$seen」（检查 WSLENV 是否含 HC_SESSION）"
    WIN_HC_REFUSED+=("$session")
    return 1
  fi
  HC_SESSION=$session win_hc server start >/dev/null 2>&1
  status=$(HC_SESSION=$session win_hc server status --json 2>/dev/null)
  default_id=$(WSLENV='' win_hc server status --json 2>/dev/null | jq -r '.core.id // empty')
  if ! jq -e --arg d "$default_id" '.live == 0 and .finished == 0 and .core.id != $d' <<<"$status" >/dev/null 2>&1 \
    || ! win_hc_pipe_exists "$session"; then
    say "不认领 $session：起之后的 core 不是空的、和默认 core 同 id、或没有它的命名管道：$status"
    WIN_HC_REFUSED+=("$session")
    return 1
  fi
  WIN_HC_OWNED+=("$session")
  say "测试 core：$session pid=$(jq -r .pid <<<"$status")（已确认是本脚本新起的）"
}

# 停掉 core 之后还活着的 holder（hc 0.1.22：启动失败的终端会让 holder 不再应答，server stop 也带不走它）。
# 只认命令行里带着 `-<会话名>.holder.` 的 `hc.exe hold`，所以只会是认领过的会话的。
win_hc_kill_holders() {
  local script="\$ProgressPreference = 'SilentlyContinue'; Get-CimInstance Win32_Process -Filter \"Name='hc.exe'\" | Where-Object { \$_.CommandLine -like '* hold --socket *-$1.holder.*' } | ForEach-Object { \$_.ProcessId }"
  local pid
  for pid in $(/mnt/c/Windows/System32/WindowsPowerShell/v1.0/powershell.exe -NoProfile -NonInteractive \
    -EncodedCommand "$(printf '%s' "$script" | iconv -t UTF-16LE | base64 -w0)" 2>/dev/null | tr -d '\r' | grep -E '^[0-9]+$'); do
    /mnt/c/Windows/System32/taskkill.exe /PID "$pid" /F >/dev/null 2>&1 && say "结束残留的 holder（$1）：pid=$pid"
  done
}

win_hc_release() {
  local session t
  for session in "${WIN_HC_OWNED[@]}"; do
    for t in $(HC_SESSION=$session win_hc ls --json --all 2>/dev/null | jq -r '.terminals[].address' 2>/dev/null); do
      HC_SESSION=$session win_hc kill "$t" >/dev/null 2>&1
      HC_SESSION=$session win_hc rm "$t" >/dev/null 2>&1
    done
    if HC_SESSION=$session win_hc server stop >/dev/null 2>&1; then
      say "已停止测试 core（$session）"
    else
      say "停不掉测试 core（$session），手工处理：HC_SESSION=$session WSLENV=HC_SESSION $HC server stop"
    fi
    win_hc_kill_holders "$session"
  done
  for session in "${WIN_HC_REFUSED[@]}"; do
    say "没有清理任何终端（$session 未确认是本脚本的 core）。手工核对后再处理："
    say "  HC_SESSION=$session WSLENV=HC_SESSION $HC ls --json --all"
    say "  HC_SESSION=$session WSLENV=HC_SESSION $HC kill <地址>；确认是自己的 core 后再 server stop"
  done
}
