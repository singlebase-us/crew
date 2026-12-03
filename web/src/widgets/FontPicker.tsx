// 字体选择器（设置页的「界面字体」「终端字体」，用户 2026-12-03）：只能从本机装了的字体里选一个，
// 输入框只用来过滤、不能提交任意文字。每一项用它自己的字体显示名字；第一项「默认」。
//
// 结构照 WAI-ARIA 的 combobox + listbox：按钮显示当前值，点开后是搜索框（role=combobox）和列表
// （role=listbox）；↑↓ 在列表里移动，Enter 选中，Esc 关闭并把焦点还给按钮。

import { type KeyboardEvent, useEffect, useId, useMemo, useRef, useState } from "react";
import { useT } from "../i18n/I18nProvider";
import { filterFonts, quoteFamily } from "./fonts";

export interface FontPickerProps {
  id: string;
  label: string;
  /** 候选字体（已按需要筛过，例如终端只给等宽的）；`null` = 还在读。 */
  fonts: readonly string[] | null;
  /** 当前族名；`""` = 默认。 */
  value: string;
  /** 默认那一项后面的说明（例如默认栈里的第一个字体）。 */
  defaultHint: string;
  onChange: (name: string) => void;
}

/** 列表里最多画这么多项：几百个字体全画会卡，过滤后通常远少于这个数。 */
const MAX_SHOWN = 200;

export function FontPicker({ id, label, fonts, value, defaultHint, onChange }: FontPickerProps) {
  const t = useT();
  const [open, setOpen] = useState(false);
  const [query, setQuery] = useState("");
  const [active, setActive] = useState(0);
  const listId = useId();
  const boxRef = useRef<HTMLDivElement>(null);
  const buttonRef = useRef<HTMLButtonElement>(null);
  const inputRef = useRef<HTMLInputElement>(null);

  // 「默认」排第一（只在没有过滤词时出现），之后是过滤结果。
  const options = useMemo(() => {
    const hits = filterFonts(fonts ?? [], query).slice(0, MAX_SHOWN);
    return query.trim() === "" ? ["", ...hits] : hits;
  }, [fonts, query]);

  useEffect(() => {
    if (!open) return;
    setActive(Math.max(0, options.indexOf(value)));
    inputRef.current?.focus();
    // 只在打开的那一刻定位到当前值（依赖只放 `open`）；之后随过滤词重置到第一项。
  }, [open]);

  useEffect(() => {
    document.getElementById(`${listId}-${active}`)?.scrollIntoView({ block: "nearest" });
  }, [active, listId]);

  const close = (refocus: boolean) => {
    setOpen(false);
    setQuery("");
    if (refocus) buttonRef.current?.focus();
  };
  const choose = (name: string | undefined) => {
    if (name === undefined) return;
    onChange(name);
    close(true);
  };
  const onKey = (event: KeyboardEvent<HTMLInputElement>) => {
    if (event.key === "ArrowDown") {
      event.preventDefault();
      setActive((i) => Math.min(options.length - 1, i + 1));
    } else if (event.key === "ArrowUp") {
      event.preventDefault();
      setActive((i) => Math.max(0, i - 1));
    } else if (event.key === "Enter") {
      event.preventDefault();
      choose(options[active]);
    } else if (event.key === "Escape") {
      event.preventDefault();
      event.stopPropagation();
      close(true);
    }
  };

  const shown = (name: string) => (name === "" ? t("Default") : name);
  return (
    <div
      className="font-picker"
      ref={boxRef}
      onBlur={(event) => {
        if (open && !boxRef.current?.contains(event.relatedTarget as Node | null)) close(false);
      }}
    >
      <span className="lbl" id={`${id}-label`}>
        {label}
      </span>
      <button
        id={id}
        ref={buttonRef}
        type="button"
        className="btn font-current"
        aria-haspopup="listbox"
        aria-expanded={open}
        aria-labelledby={`${id}-label ${id}`}
        style={value === "" ? undefined : { fontFamily: `${quoteFamily(value)}, var(--ui)` }}
        onClick={() => (open ? close(true) : setOpen(true))}
      >
        {shown(value)}
        {value === "" ? <span className="faint">{` ${defaultHint}`}</span> : null}
      </button>
      {open ? (
        <div className="font-pop">
          <input
            ref={inputRef}
            className="text"
            type="search"
            role="combobox"
            aria-expanded
            aria-controls={listId}
            aria-activedescendant={options.length > 0 ? `${listId}-${active}` : undefined}
            aria-label={t("Search fonts")}
            placeholder={t("Search fonts")}
            spellCheck={false}
            value={query}
            onChange={(event) => {
              setQuery(event.target.value);
              setActive(0);
            }}
            onKeyDown={onKey}
          />
          <ul id={listId} role="listbox" className="font-list" aria-label={label}>
            {fonts === null ? <li className="muted">{t("Loading…")}</li> : null}
            {fonts !== null && options.length === 0 ? <li className="muted">{t("No font matches")}</li> : null}
            {options.map((name, index) => (
              <li
                key={name === "" ? "\u0000default" : name}
                id={`${listId}-${index}`}
                role="option"
                aria-selected={name === value}
                className={index === active ? "active" : undefined}
                style={name === "" ? undefined : { fontFamily: `${quoteFamily(name)}, var(--ui)` }}
                onMouseDown={(event) => event.preventDefault()}
                onMouseEnter={() => setActive(index)}
                onClick={() => choose(name)}
              >
                {shown(name)}
                {name === "" ? <span className="faint">{` ${defaultHint}`}</span> : null}
              </li>
            ))}
          </ul>
        </div>
      ) : null}
    </div>
  );
}
