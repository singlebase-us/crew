import { useMemo, useState, type ReactNode } from "react";
import { ChevronRight } from "lucide-react";
import { releaseNotesView, type Inline, type ReleaseNotesView } from "./notes";
import { useT } from "../i18n/I18nProvider";
import { desktop } from "../api/desktop";
import { Modal } from "./Dialog";
import { blockedReason } from "./update";
import { useUpdater } from "./updater";

function renderInline(nodes: Inline[]): ReactNode[] {
  return nodes.map((node, i) => node.type === "link" ? <a key={i} href={node.href} target="_blank" rel="noreferrer">{node.text}</a> : node.type === "code" ? <code key={i}>{node.text}</code> : node.type === "strong" ? <strong key={i}>{node.text}</strong> : node.text);
}

function ReleaseNotes({ view }: { view: ReleaseNotesView }) {
  const t = useT();
  if (view.kind === "none") return null;
  if (view.kind === "link") return <p><a href={view.href} target="_blank" rel="noreferrer">{t("View release notes")}</a></p>;
  return <div className="release-notes">{view.blocks.map((block, i) => block.type === "heading" ? <h3 key={i}>{renderInline(block.content)}</h3> : block.type === "paragraph" ? <p key={i}>{renderInline(block.content)}</p> : <ul key={i}>{block.items.map((item, j) => <li key={j}>{renderInline(item)}</li>)}</ul>)}</div>;
}

export function UpdateEntry() {
  const t = useT();
  const { updater, snapshot } = useUpdater();
  if (!snapshot?.check?.newer || !updater.allowed()) return null;
  return <button type="button" className="btn update-entry" id="update-entry" onClick={updater.open}>{t("Update to {version}", { version: snapshot.check.latest })}</button>;
}

export function UpdateSection() {
  const t = useT();
  const { updater, snapshot } = useUpdater();
  const info = desktop();
  const [notesOpen, setNotesOpen] = useState(false);
  const notesView = useMemo(() => releaseNotesView(snapshot?.check ?? null), [snapshot?.check]);
  if (snapshot === null || info === null) return null;
  const blocked = snapshot.view === null ? null : blockedReason(info.location.kind, info.appUpdatable === true, snapshot.view);
  return <section className="setting" id="settings-update">
    <h2>{t("About and updates")}</h2>
    {snapshot.view === null ? snapshot.loadError === null ? <p className="muted">{t("Loading…")}</p> : <div role="alert"><p className="finding err">{snapshot.loadError}</p><button type="button" className="btn" onClick={updater.refresh}>{t("Retry")}</button></div> : <>
      <dl className="hc-facts"><dt>{t("App version")}</dt><dd>{info.appVersion ?? "—"}</dd><dt>{t("Serve version")}</dt><dd>{snapshot.view.current}</dd><dt>{t("Location")}</dt><dd className="mono">{snapshot.view.exe}</dd></dl>
      {blocked === null ? null : <p className="muted">{blocked.side === "serve" ? blocked.text ?? t("crew in this environment cannot be updated here.") : t("This app was built from source and cannot be updated here.")}</p>}
    </>}
    <div className="line"><button type="button" className="btn" id="update-check" disabled={snapshot.checking} onClick={() => updater.check(true)}>{t("Check for updates")}</button>
      {snapshot.checking ? <span role="status">{t("Checking for updates…")}</span> : snapshot.checkError !== null ? null : snapshot.check === null ? null : snapshot.check.newer ? <span>{t("Version {version} is available.", { version: snapshot.check.latest })}</span> : <span>{t("crew is up to date.")}</span>}
    </div>
    {notesView.kind !== "none" ? <section className="release-notes-details" data-state={notesOpen ? "open" : "closed"}>
      <h3><button type="button" className="release-notes-toggle" aria-expanded={notesOpen} aria-controls="release-notes-content" onClick={() => setNotesOpen(!notesOpen)}><ChevronRight className="release-notes-chevron" size={14} aria-hidden="true" />{t("Release notes")}</button></h3>
      <div id="release-notes-content" hidden={!notesOpen}>{notesOpen ? <ReleaseNotes view={notesView} /> : null}</div>
    </section> : null}
    {snapshot.checkError === null ? null : <p className="finding err wrap-lines" role="alert">{snapshot.checkError}</p>}
  </section>;
}

export function UpdateDialog() {
  const t = useT();
  const { updater, snapshot } = useUpdater();
  if (snapshot?.dialog == null) return null;
  const running = snapshot.dialog === "running";
  const confirm = snapshot.dialog === "confirm";
  const error = snapshot.error;
  const errorText = error === null ? "" : error.kind === "text" ? error.text : error.kind === "unknown" ? t("crew serve restarted during the update, so its outcome is unknown; retry if needed") : t("The version to update to is unknown; check for updates again.");
  return <Modal title={confirm ? t("Update crew") : running ? t("Updating crew…") : t("Update failed")} onClose={updater.close} initialFocus="#update-cancel" actions={<>
    {!running ? <button id="update-cancel" type="button" className="btn" onClick={updater.close}>{confirm ? t("Cancel") : t("Close")}</button> : null}
    {confirm || running ? <button id="update-confirm" type="button" className="btn primary" disabled={running} onClick={updater.start}>{t("Update")}</button> : null}
  </>}>
    {confirm ? <p>{t("crew will restart. Staff terminals will not be affected.")}</p> : running ? <p role="status">{t("Updating crew…")}</p> : <pre className="finding err" role="alert">{errorText}</pre>}
    {confirm ? <ReleaseNotes view={releaseNotesView(snapshot.check)} /> : null}
    {running && snapshot.view?.job?.log.length ? <pre>{snapshot.view.job.log.join("\n")}</pre> : null}
  </Modal>;
}
