// 顶栏一行要对齐的东西在页面上的位置（PLAN §4.26「顶栏一行的对齐」，crew-rs#440）。
// 用法：crew-verify web eval --js "$(cat references/topbar-ink/rects.js)" > rects.json，紧接着 web shot，再交给 ink.py。
// 每项给出要找墨迹的横向范围（图标 svg / logo svg / 文字节点的矩形）、竖向范围（按钮：按钮本身，避开它的底色块；
// 其余：所在那一段的内容区），以及段顶，坐标都是 CSS px。
(() => {
  const out = [];
  const textRect = (el) => {
    const node = [...el.childNodes].find((child) => child.nodeType === 3 && child.textContent.trim());
    if (!node) return null;
    const range = document.createRange();
    range.selectNodeContents(node);
    return range.getBoundingClientRect();
  };
  const add = (part, el, rect, box) => {
    if (!rect || rect.width === 0) return;
    const seg = el.closest("header, .aside-head, .rail-head").getBoundingClientRect();
    const area = box ?? { top: seg.top, bottom: seg.bottom - 1 };
    out.push({ part, x0: rect.left, x1: rect.right, y0: area.top, y1: area.bottom, segTop: seg.top });
  };
  for (const id of ["aside-toggle", "new-tab", "rail-branch", "rail-toggle"]) {
    const button = document.getElementById(id);
    if (button && button.offsetParent) add(`${id} svg`, button, button.querySelector("svg").getBoundingClientRect(), button.getBoundingClientRect());
  }
  const brand = document.querySelector(".aside-head .brand");
  if (brand && brand.offsetParent) {
    add("crew-logo", brand, brand.querySelector(".crew-logo").getBoundingClientRect());
    add("crew wordmark", brand, textRect(brand));
  }
  const title = document.querySelector(".rail-head .rail-title");
  if (title) add(`rail-title ${title.textContent}`, title, textRect(title));
  return JSON.stringify({ dpr: devicePixelRatio, lang: document.documentElement.lang, out });
})()
