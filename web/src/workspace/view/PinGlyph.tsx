// 固定标签的图钉（用户 2026-12-02，照 VS Code 的固定标签）：单色、跟 currentColor，不用彩色 emoji，
// 这样亮色主题下也看得清。针尖朝下、钉帽在上的经典形状。

export function PinGlyph() {
  return (
    <svg className="pin-glyph" width={11} height={11} viewBox="0 0 12 12" aria-hidden="true" focusable="false">
      <path d="M4 1.5 H8 M4.5 1.5 V5 L2.5 7.5 H9.5 L7.5 5 V1.5 M6 7.5 V11" />
    </svg>
  );
}
