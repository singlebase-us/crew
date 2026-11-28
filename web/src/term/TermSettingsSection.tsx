// 设置页的「终端」一节（PLAN §4.23）：照 VS Code 的 `terminal.integrated.*` 列字体、光标、配色。
// 改了立刻写进 cookie 并套到开着的终端上（`useTermSettings`），不用保存按钮。

import { useEffect, useId, useRef, useState } from "react";
import { useT } from "../i18n/I18nProvider";
import type { Theme } from "../shell/theme";
import {
  CURSOR_STYLES,
  type CursorStyle,
  DEFAULT_SETTINGS,
  effectiveFontSize,
  FONT_FAMILY_MAX,
  FONT_SIZE,
  FONT_SUGGESTIONS,
  FONT_WEIGHTS,
  type FontWeight,
  isFontFamily,
  LETTER_SPACING,
  LINE_HEIGHT,
  type TermSettings,
} from "./settings";
import { ANSI_KEYS, resolveTheme, THEMES } from "./themes";
import { useTermSettings } from "./useTermSettings";

interface Range {
  min: number;
  max: number;
  step: number;
}

/** 数字框：打字时允许中间状态（空、`1.`），合法了才写进设置；失焦时回到已存的值。 */
function NumberField({
  label,
  value,
  range,
  onCommit,
}: {
  label: string;
  value: number;
  range: Range;
  onCommit: (value: number) => void;
}) {
  const id = useId();
  const [draft, setDraft] = useState(String(value));
  const focused = useRef(false);
  useEffect(() => {
    if (!focused.current) setDraft(String(value));
  }, [value]);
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
          setDraft(String(value));
        }}
        onChange={(event) => {
          setDraft(event.target.value);
          const next = event.target.valueAsNumber;
          if (Number.isFinite(next) && next >= range.min && next <= range.max) onCommit(next);
        }}
      />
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

export function TermSettingsSection({ uiTheme, focus }: { uiTheme: Theme; focus: boolean }) {
  const t = useT();
  const [settings, update] = useTermSettings();
  const headRef = useRef<HTMLHeadingElement>(null);
  const fontId = useId();
  const listId = useId();
  const [fontDraft, setFontDraft] = useState(settings.fontFamily);
  const fontFocused = useRef(false);
  useEffect(() => {
    if (!fontFocused.current) setFontDraft(settings.fontFamily);
  }, [settings.fontFamily]);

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

  return (
    <section className="setting" id="settings-terminal">
      <h2 ref={headRef} tabIndex={-1}>
        {t("Terminal")}
      </h2>
      <div className="term-settings">
        <label className="field wide" htmlFor={fontId}>
          <span className="lbl">{t("Font family")}</span>
          <input
            id={fontId}
            className="text mono"
            list={listId}
            maxLength={FONT_FAMILY_MAX}
            spellCheck={false}
            value={fontDraft}
            onFocus={() => {
              fontFocused.current = true;
            }}
            onBlur={() => {
              fontFocused.current = false;
              setFontDraft(settings.fontFamily);
            }}
            onChange={(event) => {
              const value = event.target.value;
              setFontDraft(value);
              if (isFontFamily(value)) set({ fontFamily: value });
            }}
          />
          <datalist id={listId}>
            {FONT_SUGGESTIONS.map((font) => (
              <option key={font} value={font} />
            ))}
          </datalist>
          <span className="help faint">{t("A CSS font list; the first font installed on this machine is used.")}</span>
        </label>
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
            <label>
              <input type="checkbox" checked={settings.cursorBlink} onChange={(event) => set({ cursorBlink: event.target.checked })} />{" "}
              {t("Blink")}
            </label>
          </div>
        </fieldset>
        <fieldset className="field wide">
          <legend className="lbl">{t("Color theme")}</legend>
          <label className="line">
            <input
              type="checkbox"
              id="term-theme-auto"
              checked={settings.autoDetectColorScheme}
              onChange={(event) => set({ autoDetectColorScheme: event.target.checked })}
            />{" "}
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
          <span className="term-swatches" aria-hidden="true" title={palette.name} style={{ background: palette.colors.background }}>
            {ANSI_KEYS.map((key) => (
              <span key={key} className="term-swatch" style={{ background: palette.colors[key] }} />
            ))}
          </span>
        </fieldset>
      </div>
      <div className="line term-settings-foot">
        <span className="faint">
          {settings.zoom === 0
            ? t("Zoom in the terminal with {in} / {out}; {reset} goes back to the font size above.", {
                in: "Ctrl+=",
                out: "Ctrl+-",
                reset: "Ctrl+0",
              })
            : t("Zoomed to {size}; Ctrl+0 in the terminal goes back to {base}.", {
                size: effectiveFontSize(settings),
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
