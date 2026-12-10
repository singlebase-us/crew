// 设置页「Keyboard shortcuts」一节（`#settings/keys`，PLAN §4.39.7）：按范围分组的命令列表、搜索与两个开关、
// 录一个新键、删一个键、单条与全部恢复默认。写回 `app.toml` 的 `[keys]` 只存改过的（`keymap/resolve.ts` 的
// `keysEdit`：与默认相同就删掉那一行），经 `prefs/store` 的 `edit` 排队写；写失败由 store 弹 toast、回到文件里的键。
//
// 行、搜索、句子、录制状态都是 `keySettings.ts` 的纯函数；这里只管画与接线。录制框登记成 `keymap/recording.ts`
// 的接收者，键由 `keys/` 的捕获阶段监听转来（这里不挂 keydown 监听，arch.test 拦）；Enter 保存是录制框自己的
// `onKeyDown`（Enter 不录，照常走到元素上）。
//
// 整节默认折起（#437，用户 2026-12-10）：标题行是折叠按钮（标题 + 概要）和一直可见的搜索框，其余在折叠区里。
// Radix 没引入 Collapsible，照仓库现有的折叠写法（`changes/DiffView.tsx`）：标题里的 `<button aria-expanded
// aria-controls>`，另挂 `data-state` 给样式。开没开记在 `keysSectionOpen`（会话内，不写 app.toml）；搜索框有字时
// 展开，`#settings/keys` 直达时展开。

import * as Switch from "@radix-ui/react-switch";
import { ArrowLeftRight, ChevronRight, Ellipsis, Plus, RotateCcw, TriangleExclamationPoint, X } from "lucide-react";
import { useCallback, useEffect, useId, useMemo, useRef, useState, useSyncExternalStore, type KeyboardEvent } from "react";
import type { Op } from "../api/appConfig";
import { useI18n } from "../i18n/I18nProvider";
import { builtInLabel, keysEdit, writtenKeysOf, type Keymap } from "../keymap/resolve";
import type { Platform } from "../keymap/chord";
import { useResolvedKeymap } from "../keymap/KeymapProvider";
import { registerRecorder } from "../keymap/recording";
import { appConfigStore } from "../prefs/store";
import { useAppKeys } from "../prefs/useAppConfig";
import { useConfirm, Modal } from "../shell/Dialog";
import { clipboardChords } from "../term/clipboardKeys";
import { ContextMenu, type MenuRequest } from "../widgets/ContextMenu";
import { Hint } from "../widgets/Tooltip";
import {
  checkRecorded,
  commandLabel,
  commandRows,
  EMPTY_RECORDING,
  fixedRows,
  groupRows,
  keysSectionOpen,
  keysSummary,
  openAfterSearch,
  recordedText,
  recordingLabel,
  recordKey,
  releaseKey,
  rowWarnings,
  SCOPE_TITLES,
  shareLines,
  WHEEL_ROW,
  type CommandRow,
  type FixedRowView,
  type KeyChip,
  type Recording,
} from "./keySettings";

/** 把一条命令的键改成 `texts`：与默认相同发 `remove`，否则写全部键（PLAN §4.39.4）。 */
function writeKeys(id: string, texts: readonly string[], platform: Platform): void {
  const edit = keysEdit(id, texts, platform);
  const op: Op = edit.kind === "remove" ? { op: "remove", path: ["keys", id] } : { op: "set", path: ["keys", id], value: edit.value };
  appConfigStore().edit([op]);
}

/** 一组键的显示：每步一个 `<kbd>`。 */
function Keys({ label }: { label: string }) {
  return (
    <>
      {label.split(" ").map((part, i) => (
        <kbd key={i}>{part}</kbd>
      ))}
    </>
  );
}

export function KeysSection({ focus }: { focus: boolean }) {
  const { t } = useI18n();
  const resolved = useResolvedKeymap();
  const keymap = resolved.keymap;
  const platform = keymap.platform;
  const raw = useAppKeys();
  const reserved = useMemo(() => clipboardChords(platform), [platform]);
  const [query, setQuery] = useState("");
  const [changedOnly, setChangedOnly] = useState(false);
  const [sharedOnly, setSharedOnly] = useState(false);
  const [recording, setRecording] = useState<string | null>(null);
  const [confirmEl, confirm] = useConfirm();
  const toggleRef = useRef<HTMLButtonElement>(null);
  const changedId = useId();
  const sharedId = useId();
  const bodyId = useId();
  const open = useSyncExternalStore(keysSectionOpen.subscribe, keysSectionOpen.get);

  // `#settings/keys`：展开，滚到这一节并把焦点放在折叠按钮上（同终端一节放在标题上）。
  useEffect(() => {
    if (!focus) return;
    keysSectionOpen.set(true);
    toggleRef.current?.scrollIntoView({ block: "start" });
    toggleRef.current?.focus();
  }, [focus]);

  const commands = useMemo(() => commandRows(keymap, raw), [keymap, raw]);
  const fixed = useMemo(() => fixedRows(platform, reserved), [platform, reserved]);
  const groups = groupRows([...commands, ...fixed], { query, changedOnly, sharedOnly }, t);
  const changed = commands.filter((row) => row.changed);
  const summary = keysSummary(commands, t).join(" · ");

  const resetAll = async () => {
    const ok = await confirm({
      title: t("Reset all keyboard shortcuts?"),
      message: t(["{n} changed command goes back to its default keys.", "{n} changed commands go back to their default keys."], { n: changed.length }),
      okLabel: t("Reset all"),
      danger: true,
    });
    if (ok) appConfigStore().edit(changed.map((row): Op => ({ op: "remove", path: ["keys", row.id] })));
  };

  return (
    <section className="setting keys-section" id="settings-keys" data-state={open ? "open" : "closed"}>
      <div className="keys-head">
        <h2>
          <button
            ref={toggleRef}
            type="button"
            id="keys-toggle"
            className="keys-toggle"
            aria-expanded={open}
            aria-controls={bodyId}
            data-state={open ? "open" : "closed"}
            onClick={() => keysSectionOpen.set(!open)}
          >
            <ChevronRight className="keys-chevron" size={14} aria-hidden />
            <span>{t("Keyboard shortcuts")}</span>
            <span className="keys-summary">{summary}</span>
          </button>
        </h2>
        <input
          id="keys-search"
          className="text"
          type="search"
          value={query}
          placeholder={t("Search commands or keys…")}
          aria-label={t("Search commands or keys")}
          onChange={(event) => {
            setQuery(event.target.value);
            keysSectionOpen.set(openAfterSearch(keysSectionOpen.get(), event.target.value));
          }}
        />
      </div>
      <div id={bodyId} className="keys-body" hidden={!open}>
        {open ? (
          <>
            <div className="keys-tools">
              <span className="switch-line">
                <Switch.Root id={changedId} className="switch" checked={changedOnly} onCheckedChange={setChangedOnly}>
                  <Switch.Thumb className="switch-thumb" />
                </Switch.Root>
                <label htmlFor={changedId}>{t("Changed only")}</label>
              </span>
              <span className="switch-line">
                <Switch.Root id={sharedId} className="switch" checked={sharedOnly} onCheckedChange={setSharedOnly}>
                  <Switch.Thumb className="switch-thumb" />
                </Switch.Root>
                <label htmlFor={sharedId}>{t("Shared keys only")}</label>
              </span>
              <span className="spacer" />
              <button type="button" className="btn" id="keys-reset-all" disabled={changed.length === 0} onClick={() => void resetAll()}>
                {t("Reset all to default")}
              </button>
            </div>
            <p className="faint">
              {t("A key may run several commands; at most one runs, and the list marks shared keys. Keys that work in terminals no longer reach the program there.")}
            </p>
            {groups.length === 0 ? <p className="muted">{t("No command matches.")}</p> : null}
            {groups.map((group) => (
              <div key={group.scope} className="keys-group" role="group" aria-labelledby={`keys-group-${group.scope}`}>
                <h3 id={`keys-group-${group.scope}`}>{t(SCOPE_TITLES[group.scope])}</h3>
                <ul className="keys-list">
                  {group.rows.map((row) =>
                    row.kind === "command" ? (
                      <CommandItem key={row.id} row={row} keymap={keymap} onRecord={() => setRecording(row.id)} />
                    ) : (
                      <FixedItem key={row.id} row={row} />
                    ),
                  )}
                </ul>
              </div>
            ))}
          </>
        ) : null}
      </div>
      {recording === null ? null : <RecordDialog id={recording} keymap={keymap} reserved={reserved} onClose={() => setRecording(null)} />}
      {confirmEl}
    </section>
  );
}

function CommandItem({ row, keymap, onRecord }: { row: CommandRow; keymap: Keymap; onRecord: () => void }) {
  const { t } = useI18n();
  const platform = keymap.platform;
  const label = t(row.label, row.n === undefined ? undefined : { n: row.n });
  const warnings = rowWarnings(row, platform, t);
  const texts = row.keys.map((chip) => chip.written);
  const remove = (chip: KeyChip) =>
    writeKeys(
      row.id,
      texts.filter((text) => text !== chip.written),
      platform,
    );
  const reset = () => appConfigStore().edit([{ op: "remove", path: ["keys", row.id] }]);
  // 行尾菜单用应用自己的 `ContextMenu`（不用 Radix DropdownMenu：它把 react-remove-scroll 一起打进包，
  // 那个包没有 LICENSE 文件，`make web` 的许可证清单拒绝）。
  const [menu, setMenu] = useState<MenuRequest | null>(null);
  const menuButton = useRef<HTMLButtonElement>(null);
  // 菜单开着时按 ⋯：菜单在 document 捕获阶段的 pointerdown 里先关掉（这时本组件已经重渲染成「关着」），
  // 随后的 click 不该再打开它。按「同一下按压里刚关过」认（关的时刻离 ⋯ 收到 pointerdown 不到 50 ms）。
  const closedAt = useRef(-Infinity);
  const closedByPress = useRef(false);
  const closeMenu = useCallback(() => {
    closedAt.current = performance.now();
    setMenu(null);
    // 选了一项或按 Esc 关掉时焦点还给 ⋯（菜单项随菜单卸载，焦点会掉到 body）。
    requestAnimationFrame(() => {
      if (document.activeElement === null || document.activeElement === document.body) menuButton.current?.focus();
    });
  }, []);
  const openMenu = () => {
    if (closedByPress.current) {
      closedByPress.current = false;
      return;
    }
    const rect = menuButton.current?.getBoundingClientRect();
    if (rect === undefined) return;
    setMenu({
      x: rect.right - 160,
      y: rect.bottom + 4,
      label: t("More for {command}", { command: label }),
      items: [
        { id: "reset", label: "Reset to default", disabled: !row.changed, onSelect: reset },
        { id: "unbind", label: "Remove all keys", disabled: row.keys.length === 0, onSelect: () => writeKeys(row.id, [], platform) },
      ],
    });
  };
  return (
    <li className="keys-row" data-id={row.id} data-changed={row.changed ? "true" : undefined}>
      <span className="keys-label">
        {label}
        {row.changed ? (
          <Hint label={t("Reset to default")}>
            <button type="button" className="icon-btn keys-reset" aria-label={t("Reset {command} to default", { command: label })} onClick={reset}>
              <RotateCcw size={13} aria-hidden />
            </button>
          </Hint>
        ) : null}
      </span>
      <span className="keys-chips">
        {row.keys.length === 0 ? <span className="faint">{t("No key")}</span> : null}
        {row.keys.map((chip) => (
          <span key={chip.written} className="key-chip" data-shared={chip.shared === null ? undefined : "true"}>
            <Keys label={chip.label} />
            {chip.shared === null ? null : <Flag kind="shared" lines={shareLines(chip.shared, row.scope, t)} />}
            <Hint label={t("Remove this key")}>
              <button type="button" className="icon-btn key-remove" aria-label={t("Remove {key} from {command}", { key: chip.label, command: label })} onClick={() => remove(chip)}>
                <X size={12} aria-hidden />
              </button>
            </Hint>
          </span>
        ))}
        <Hint label={t("Add a key")}>
          <button type="button" className="icon-btn key-add" aria-label={t("Add a key to {command}", { command: label })} onClick={onRecord}>
            <Plus size={14} aria-hidden />
          </button>
        </Hint>
      </span>
      <span className="keys-flags">{warnings.length === 0 ? null : <Flag kind="warn" lines={[...warnings, t("Remove the key to give it back.")]} />}</span>
      <Hint label={t("More")}>
        <button
          ref={menuButton}
          type="button"
          className="icon-btn keys-menu"
          aria-label={t("More for {command}", { command: label })}
          aria-haspopup="menu"
          aria-expanded={menu !== null}
          onPointerDown={() => {
            closedByPress.current = performance.now() - closedAt.current < 50;
          }}
          onClick={openMenu}
        >
          <Ellipsis size={14} aria-hidden />
        </button>
      </Hint>
      {menu === null ? null : <ContextMenu menu={menu} onClose={closeMenu} />}
    </li>
  );
}

/** 共用键 / 警告的图标：能 Tab 到（键盘也能看提示），读屏念同一段话。 */
function Flag({ kind, lines }: { kind: "shared" | "warn"; lines: readonly string[] }) {
  const text = lines.join(" ");
  return (
    <Hint label={text}>
      <span className={`key-flag ${kind}`} tabIndex={0} role="img" aria-label={text}>
        {kind === "shared" ? <ArrowLeftRight size={12} aria-hidden /> : <TriangleExclamationPoint size={13} aria-hidden />}
      </span>
    </Hint>
  );
}

function FixedItem({ row }: { row: FixedRowView }) {
  const { t } = useI18n();
  return (
    <li className="keys-row fixed" data-id={row.id}>
      <span className="keys-label">
        {t(row.label)} <span className="keys-fixed">{t("Fixed")}</span>
      </span>
      <span className="keys-chips">
        {row.id === WHEEL_ROW ? (
          <span className="key-chip">
            <kbd>Ctrl</kbd>
            <kbd>{t("Wheel")}</kbd>
          </span>
        ) : (
          row.keys.map((label) => (
            <span key={label} className="key-chip">
              <Keys label={label} />
            </span>
          ))
        )}
      </span>
      <span className="keys-flags" />
      <span />
    </li>
  );
}

/**
 * 录一个新键（PLAN §4.39.7）：录制框有焦点时收键（`keys/` 转来），按下的实时显示，最多两步、第三下从头录；
 * 坏键说明原因、保存不可点；共用键说明谁会跑、照样能存；有终端或系统键警告时显示。
 */
function RecordDialog({ id, keymap, reserved, onClose }: { id: string; keymap: Keymap; reserved: readonly string[]; onClose: () => void }) {
  const { t } = useI18n();
  const platform = keymap.platform;
  const [rec, setRec] = useState<Recording>(EMPTY_RECORDING);
  const boxRef = useRef<HTMLDivElement>(null);
  const notesId = useId();

  useEffect(
    () =>
      registerRecorder({
        owns: (target) => target !== null && target === boxRef.current,
        take: (candidates, event) => setRec((state) => recordKey(state, candidates, event, platform)),
      }),
    [platform],
  );

  const text = recordedText(rec, platform);
  const check = text === null ? null : checkRecorded(keymap, id, text, reserved, t);
  const canSave = check !== null && check.refusals.length === 0;
  const save = () => {
    if (!canSave || text === null) return;
    writeKeys(id, [...writtenKeysOf(keymap, id), text], platform);
    onClose();
  };
  const onKeyDown = (event: KeyboardEvent<HTMLDivElement>) => {
    // 不带修饰键的 Enter 不录（`keys/` 放行），在这里当「保存」。
    if (event.key !== "Enter" || event.ctrlKey || event.altKey || event.metaKey || event.shiftKey) return;
    event.preventDefault();
    save();
  };
  const shown = recordingLabel(rec, platform);
  const command = commandLabel(id, t);

  return (
    <Modal
      title={t("Add a key to {command}", { command })}
      onClose={onClose}
      initialFocus="#key-recorder"
      actions={
        <>
          <button type="button" className="btn" disabled={rec.steps.length === 0} onClick={() => setRec(EMPTY_RECORDING)}>
            {t("Clear")}
          </button>
          <button type="button" className="btn" onClick={onClose}>
            {t("Cancel")}
          </button>
          <button type="button" className="btn primary" id="key-record-save" disabled={!canSave} onClick={save}>
            {t("Save")}
          </button>
        </>
      }
    >
      <div
        id="key-recorder"
        ref={boxRef}
        className="key-recorder"
        tabIndex={0}
        role="textbox"
        aria-label={t("New key")}
        aria-describedby={notesId}
        onKeyDown={onKeyDown}
        onKeyUp={(event) => setRec((state) => releaseKey(state, event))}
        onBlur={() => setRec((state) => (state.held === null ? state : { ...state, held: null }))}
      >
        <span aria-live="polite">{shown.length === 0 ? <span className="faint">{t("Press the keys…")}</span> : shown.map((part, i) => <kbd key={i}>{part}</kbd>)}</span>
      </div>
      {check === null ? null : (
        <div className="key-checks" aria-live="polite">
          {check.refusals.map((line) => (
            <p key={line} className="key-check bad">
              {line}
            </p>
          ))}
          {check.shared.map((line) => (
            <p key={line} className="key-check shared">
              {line}
            </p>
          ))}
          {check.warnings.map((line) => (
            <p key={line} className="key-check warn">
              {line}
            </p>
          ))}
        </div>
      )}
      <div id={notesId} className="faint key-notes">
        <p>
          {t("Enter saves, Esc cancels, Tab moves on. A key can have two steps, like {example}; a third key starts over.", {
            example: builtInLabel("mod+k mod+backslash", platform),
          })}
        </p>
        <p>{t("Some keys never reach crew: the system takes them.")}</p>
        <p>{t("Keys with Ctrl, Alt or Cmd are shown as on a US keyboard.")}</p>
      </div>
    </Modal>
  );
}
