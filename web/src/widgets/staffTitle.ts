// title 必填（DESIGN 第 24 条）：它是给人看的名字，只有空白也算没填。
// 招聘和编辑 profile 两个弹层提交前都用这一条判断，服务端另有同样的校验。

export function titleMissing(title: string): boolean {
  return title.trim() === "";
}
