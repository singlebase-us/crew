// 主区域的占位页：第 1 阶段由各人替换成真正的实现（PLAN §4.14 的分工表）。
//
// 占位页只说明「这里将有什么、由谁做」，不假装能操作 —— 按钮点了会明确告诉你还没接上。
//
// 第 1 阶段已经把各页面接上了，所以现在没有文件引用它；留着是因为 PLAN §4.14 还把它当
// 新页面的起点（谁来接手、数据从哪来）。

import { useT } from "../i18n/I18nProvider";

export interface PlaceholderProps {
  title: string;
  owner: string;
  summary: string;
  /** 这个页面会用到哪些 `/api/*`，方便接手的人知道数据从哪来。 */
  endpoints?: string[];
}

export function Placeholder({ title, owner, summary, endpoints }: PlaceholderProps) {
  const t = useT();
  return (
    <div className="body">
      <h2>{title}</h2>
      <p className="muted">{summary}</p>
      <p className="faint">
        {t("common.placeholder_owner", { owner })}
        {endpoints && endpoints.length > 0
          ? t("common.placeholder_endpoints", {
              endpoints: endpoints.join(t("common.list_separator")),
            })
          : ""}
      </p>
    </div>
  );
}
