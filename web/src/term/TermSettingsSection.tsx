// 设置页的「终端」一节（PLAN §4.23）：照 VS Code 的 `terminal.integrated.*` 列字体、光标、配色。
// 改了立刻写进 app.toml（§4.36）并套到开着的终端上（`useTermSettings`），不用保存按钮。

import * as Switch from "@radix-ui/react-switch";
import { useEffect, useId, useRef, useState } from "react";
import { useT } from "../i18n/I18nProvider";
import type { Theme } from "../shell/theme";
import {
  CURSOR_STYLES,
  type CursorStyle,
  DEFAULT_SETTINGS,
  effectiveFontSize,
  FONT_SIZE,
  FONT_WEIGHTS,
  type FontWeight,
  GPU_ACCELERATION,
  type GpuAcceleration,
  isLegacyFontList,
  LETTER_SPACING,
  LINE_HEIGHT,
  SCROLLBACK,
  type TermSettings,
} from "./settings";
import { ANSI_KEYS, resolveTheme, THEMES } from "./themes";
import { useTermSettings } from "./useTermSettings";
import { useFonts } from "../widgets/fontCatalog";
import { FontPicker } from "../widgets/FontPicker";
import { Hint } from "../widgets/Tooltip.tsx";

interface Range {
  min: number;
  max: number;
  step: number;
}

/**
 * 数字框：打字时允许中间状态（空、`1.`），合法了才写进设置；失焦时回到已存的值。
 * `commitOn="blur"` 只给会直接改到活对象的项用（回滚行数）：逐键提交会把 5000→500→50→5 这些
 * 中间值套到开着的终端，xterm 每改一次就按新长度截掉历史，截掉的找不回来。
 */
function NumberField({
  label,
  value,
  range,
  note,
  commitOn = "input",
  onCommit,
}: {
  label: string;
  value: number;
  range: Range;
  /** 控件下面的一行说明（回滚行数的「越大越占内存」）。 */
  note?: string;
  commitOn?: "input" | "blur";
  onCommit: (value: number) => void;
}) {
  const id = useId();
  const [draft, setDraft] = useState(String(value));
  const focused = useRef(false);
  useEffect(() => {
    if (!focused.current) setDraft(String(value));
  }, [value]);
  function commit(next: number): void {
    if (Number.isFinite(next) && next >= range.min && next <= range.max) onCommit(next);
  }
  // 离开设置页时组件直接卸载，浏览器不一定补一次 blur：草稿合法且和已存的值不同就写下去，
  // 不然输了一半的回滚行数白输。用 ref 取卸载那一刻的值，effect 只在卸载时跑。
  const leaving = useRef({ draft, value, range, commitOn, onCommit });
  leaving.current = { draft, value, range, commitOn, onCommit };
  useEffect(
    () => () => {
      const last = leaving.current;
      if (last.commitOn !== "blur" || last.draft === "") return;
      const next = Number(last.draft);
      if (!Number.isFinite(next) || next < last.range.min || next > last.range.max) return;
      if (next !== last.value) last.onCommit(next);
    },
    [],
  );
  return (
    <label className="field" htmlFor={id}>
      <span className="lbl">{label}</span>
      <input
        id={id}
        className="text short"
        type="number"
        min={range.min}
        max={range.max}
        step={range.step}
        value={draft}
        onFocus={() => {
          focused.current = true;
        }}
        onBlur={() => {
          focused.current = false;
          if (commitOn === "blur") {
            const next = Number(draft);
            if (draft !== "" && Number.isFinite(next) && next >= range.min && next <= range.max) {
              commit(next);
              return;
            }
          }
          setDraft(String(value));
        }}
        onKeyDown={(event) => {
          // Enter 等于失焦（`commitOn="blur"` 时这就是「提交这一项」）。
          if (event.key === "Enter") event.currentTarget.blur();
        }}
        onChange={(event) => {
          setDraft(event.target.value);
          if (commitOn === "blur") return;
          commit(event.target.valueAsNumber);
        }}
      />
      {note === undefined ? null : <small className="faint">{note}</small>}
    </label>
  );
}

function WeightField({ label, value, onCommit }: { label: string; value: FontWeight; onCommit: (value: FontWeight) => void }) {
  const id = useId();
  return (
    <label className="field" htmlFor={id}>
      <span className="lbl">{label}</span>
      <select
        id={id}
        className="text short"
        value={value}
        onChange={(event) => {
          const next = FONT_WEIGHTS.find((weight) => weight === event.target.value);
          if (next !== undefined) onCommit(next);
        }}
      >
        {FONT_WEIGHTS.map((weight) => (
          <option key={weight} value={weight}>
            {weight}
          </option>
        ))}
      </select>
    </label>
  );
}

/**
 * 三条缩放命令此刻的键位（显示用，由设置页从键表取：`term/` 不 import `keymap/`）；有一条解绑了就是 null，
 * 说明里不提键。
 */
export interface ZoomKeys {
  in: string;
  out: string;
  reset: string;
}

export function TermSettingsSection({ uiTheme, focus, zoomKeys }: { uiTheme: Theme; focus: boolean; zoomKeys: ZoomKeys | null }) {
  const t = useT();
  const [settings, update] = useTermSettings();
  const headRef = useRef<HTMLHeadingElement>(null);
  const fontId = useId();
  const fonts = useFonts();
  // 终端只列等宽字体：比例字体会把终端的格子排乱（字符宽度不一）。
  const monoFonts = fonts === null ? null : fonts.filter((font) => font.mono).map((font) => font.name);

  // 从终端页的「终端设置」进来：滚到这一节，焦点放在标题上（读屏从这里开始读）。
  useEffect(() => {
    if (!focus) return;
    headRef.current?.scrollIntoView({ block: "start" });
    headRef.current?.focus();
  }, [focus]);

  const set = (patch: Partial<TermSettings>) => update((previous) => ({ ...previous, ...patch }));
  const palette = resolveTheme(settings, uiTheme);
  const cursorLabel: Record<CursorStyle, string> = {
    block: t("Block"),
    line: t("Line"),
    underline: t("Underline"),
  };
  const gpuLabel: Record<GpuAcceleration, string> = {
    auto: t("Auto"),
    on: t("On"),
    off: t("Off"),
  };

  return (
    <section className="setting" id="settings-terminal">
      <h2 ref={headRef} tabIndex={-1}>
        {t("Terminal")}
      </h2>
      <div className="term-settings">
        <div className="field wide">
          <FontPicker
            id={fontId}
            label={t("Font family")}
            fonts={monoFonts}
            // 旧版的整串 font-family 还没迁移（字体表没读到）时，按默认显示。
            value={isLegacyFontList(settings.fontFamily) ? "" : settings.fontFamily}
            defaultHint="(Cascadia Code, JetBrains Mono, …)"
            onChange={(fontFamily) => set({ fontFamily })}
          />
        </div>
        <NumberField
          label={t("Font size")}
          value={settings.fontSize}
          range={FONT_SIZE}
          // 改了字号就从这个字号重新开始，热键缩放的增量清零。
          onCommit={(fontSize) => set({ fontSize: Math.round(fontSize), zoom: 0 })}
        />
        <NumberField label={t("Line height")} value={settings.lineHeight} range={LINE_HEIGHT} onCommit={(lineHeight) => set({ lineHeight })} />
        <NumberField
          label={t("Letter spacing")}
          value={settings.letterSpacing}
          range={LETTER_SPACING}
          onCommit={(letterSpacing) => set({ letterSpacing })}
        />
        <NumberField
          label={t("Scrollback")}
          value={settings.scrollback}
          range={SCROLLBACK}
          note={t("Larger values use more memory.")}
          // 这一项直接改开着的终端的缓冲：失焦或 Enter 才提交（见 NumberField 的说明）。
          commitOn="blur"
          onCommit={(scrollback) => set({ scrollback: Math.max(0, Math.round(scrollback)) })}
        />
        <WeightField label={t("Font weight")} value={settings.fontWeight} onCommit={(fontWeight) => set({ fontWeight })} />
        <WeightField
          label={t("Bold font weight")}
          value={settings.fontWeightBold}
          onCommit={(fontWeightBold) => set({ fontWeightBold })}
        />
        <fieldset className="field">
          <legend className="lbl">{t("Cursor style")}</legend>
          <div className="line opts">
            {CURSOR_STYLES.map((style) => (
              <label key={style}>
                <input
                  type="radio"
                  name="crew-term-cursor"
                  checked={settings.cursorStyle === style}
                  onChange={() => set({ cursorStyle: style })}
                />{" "}
                {cursorLabel[style]}
              </label>
            ))}
            {/* 开关用 Radix 的 Switch（PLAN §4.14：交互原语不自己写）：键盘空格 / 回车、读屏的
                `role="switch"` 与 `aria-checked` 都由它给，这里只画样子（app.css 的 `.switch`）。 */}
            <label className="switch-line">
              <Switch.Root className="switch" checked={settings.cursorBlink} onCheckedChange={(on) => set({ cursorBlink: on })}>
                <Switch.Thumb className="switch-thumb" />
              </Switch.Root>{" "}
              {t("Blink")}
            </label>
          </div>
        </fieldset>
        {/* 照 VS Code 的 `terminal.integrated.gpuAcceleration`：自动（WebGL，失败过就用 DOM）/ 开 / 关。 */}
        <fieldset className="field">
          <legend className="lbl">{t("GPU acceleration")}</legend>
          <div className="line opts">
            {GPU_ACCELERATION.map((mode) => (
              <label key={mode}>
                <input
                  type="radio"
                  name="crew-term-gpu"
                  value={mode}
                  checked={settings.gpuAcceleration === mode}
                  onChange={() => set({ gpuAcceleration: mode })}
                />{" "}
                {gpuLabel[mode]}
              </label>
            ))}
          </div>
          <small className="faint">{t("Off draws the terminal without WebGL: slower, but works on every system.")}</small>
        </fieldset>
        <fieldset className="field wide">
          <legend className="lbl">{t("Color theme")}</legend>
          <label className="line switch-line">
            <Switch.Root
              className="switch"
              id="term-theme-auto"
              checked={settings.autoDetectColorScheme}
              onCheckedChange={(on) => set({ autoDetectColorScheme: on })}
            >
              <Switch.Thumb className="switch-thumb" />
            </Switch.Root>{" "}
            {t("Follow the interface light / dark")}
          </label>
          {settings.autoDetectColorScheme ? (
            <>
              <ThemeSelect
                id="term-theme-dark"
                label={t("Preferred dark theme")}
                value={settings.preferredDarkColorTheme}
                onChange={(preferredDarkColorTheme) => set({ preferredDarkColorTheme })}
              />
              <ThemeSelect
                id="term-theme-light"
                label={t("Preferred light theme")}
                value={settings.preferredLightColorTheme}
                onChange={(preferredLightColorTheme) => set({ preferredLightColorTheme })}
              />
            </>
          ) : (
            <ThemeSelect id="term-theme" label={t("Theme")} value={settings.colorTheme} onChange={(colorTheme) => set({ colorTheme })} />
          )}
          <Hint label={palette.name}>
            <span className="term-swatches" aria-hidden="true" style={{ background: palette.colors.background }}>
              {ANSI_KEYS.map((key) => (
                <span key={key} className="term-swatch" style={{ background: palette.colors[key] }} />
              ))}
            </span>
          </Hint>
        </fieldset>
      </div>
      <div className="line term-settings-foot">
        <span className="faint">
          {settings.zoom === 0
            ? zoomKeys === null
              ? null
              : t("Zoom in the terminal with {in} / {out}; {reset} goes back to the font size above.", { ...zoomKeys })
            : zoomKeys === null
              ? t("Zoomed to {size}; the font size above is {base}.", { size: effectiveFontSize(settings), base: settings.fontSize })
              : t("Zoomed to {size}; {reset} in the terminal goes back to {base}.", {
                  size: effectiveFontSize(settings),
                  reset: zoomKeys.reset,
                  base: settings.fontSize,
                })}
        </span>
        <span className="spacer" />
        <button type="button" className="btn" id="term-settings-reset" onClick={() => update(() => ({ ...DEFAULT_SETTINGS }))}>
          {t("Restore defaults")}
        </button>
      </div>
    </section>
  );
}

/**
 * 按主题名选，分暗 / 亮两组（照 VS Code 的主题选择器）。选中立刻写进设置，开着的终端跟着换，
 * 用方向键在下拉框里移动也是逐个预览。
 */
function ThemeSelect({ id, label, value, onChange }: { id: string; label: string; value: string; onChange: (id: string) => void }) {
  const t = useT();
  const groups: [string, boolean][] = [
    [t("Dark themes"), true],
    [t("Light themes"), false],
  ];
  return (
    <label className="line term-theme" htmlFor={id}>
      <span className="lbl">{label}</span>
      <select id={id} className="text short" value={value} onChange={(event) => onChange(event.target.value)}>
        {groups.map(([group, dark]) => (
          <optgroup key={group} label={group}>
            {THEMES.filter((entry) => entry.dark === dark).map((entry) => (
              <option key={entry.id} value={entry.id}>
                {entry.name}
              </option>
            ))}
          </optgroup>
        ))}
      </select>
    </label>
  );
}
