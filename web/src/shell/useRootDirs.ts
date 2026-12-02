// 组头（根节点，通常是 Commander 的终端）的目录（用户 2026-12-02）：左栏与协作图显示「title · 所在目录」。
//
// 这个目录不在 `/api/instances` 里：`parent` 只带 `where`（hc 的标签页位置），没有 `cwd`。所以照标题栏
// 的办法问 `/api/terminals/<地址>/cwd`（WK4-cwd 的同一个接口）。根的目录变得很少，30 秒一次就够——
// 每次两个 hc 子进程（`hc ls` + `hc get`），一个根节点一分钟四个，比左栏本身的轮询小两个数量级。
//
// 读失败吞掉：退回上一次读到的目录（或没有），界面上只是少一段，不弹错误。

import { useEffect, useRef, useState } from "react";

import { api } from "../api/endpoints.ts";
import { rootDirsDue, rootDirsKey } from "./rootDirs.ts";

/**
 * 地址集合每次刷新都是一个新数组（`/api/instances` 每 3 秒一轮），所以 effect 的依赖用内容键
 * （`rootDirsKey`）而不是数组身份：否则每轮都会 cleanup，把还在飞的答复丢掉、再等 30 秒（评审 P3）。
 */
export function useRootDirs(addresses: readonly string[]): ReadonlyMap<string, string> {
  const [dirs, setDirs] = useState<ReadonlyMap<string, string>>(new Map());
  const asked = useRef(new Map<string, number>());
  const latest = useRef(addresses);
  latest.current = addresses;
  const key = rootDirsKey(addresses);
  useEffect(() => {
    const now = Date.now();
    const due = rootDirsDue(latest.current, asked.current, now);
    if (due.length === 0) return;
    for (const address of due) asked.current.set(address, now);
    let live = true;
    for (const address of due) {
      void api.terminal.cwd(address).then(
        (reply) => {
          if (live) setDirs((prev) => new Map(prev).set(address, reply.data.cwd));
        },
        () => {
          // 终端没了、hc 忙：保持上一次的值。
        },
      );
    }
    return () => {
      live = false;
    };
  }, [key]);
  return dirs;
}
