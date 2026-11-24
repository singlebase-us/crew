// 档案（PROFILE.md）标签：实时预览编辑区本身在 `widgets/DocPane` 里，档案与交接共用。
//
// 这里不自己拉文档、不自己管脏标记，只把「哪个员工、上限多少」交给面板，
// 免得两条页面各写一份保存/409 逻辑、慢慢走偏。

import { DocPane } from "../widgets/DocPane";

export interface ProfileTabProps {
  /** 员工名（`detail.name`）：面板用它取文档、保存。 */
  name: string;
  /** `meta.limits.profile_md_chars`；没有 meta 时为 null。 */
  limit: number | null;
  /** 保存之后刷新详情与 lint（由 StaffPage 传下来）。 */
  onChanged?: () => void;
}

export function ProfileTab({ name, limit, onChanged }: ProfileTabProps) {
  return <DocPane kind="profile" staff={name} limit={limit} onChanged={onChanged ?? (() => {})} />;
}
