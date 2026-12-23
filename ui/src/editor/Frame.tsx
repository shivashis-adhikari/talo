import { useEffect, useRef, useState, type ReactNode } from "react";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { app, ask, choosePlace, message, native, openFile, openLink, useAsk, useLive } from "../api";
import type { Comment, FileInfo, Numbers, Suggestion, Version } from "../types";
import { Button, confirm, Dialog, Empty, Drop, FileMark, Icon, Items, say, sayWrong, Tool, type IconName, type Item } from "../ui/kit";
import { appOf, count, keys, mac, thing, when, who } from "../words";
import { Checks } from "../panels/Checks";
import { Comments } from "../panels/Comments";
import { History } from "../panels/History";
import { LinkedNumbers } from "../panels/LinkedNumbers";
import { Suggestions } from "../panels/Suggestions";
import type { OpenFile } from "./file";
import { closeWindow, MenuRow, setTitle, useMenus, type MenuList } from "./menus";

export type PanelName = "suggestions" | "comments" | "numbers" | "history" | "checks";
/** What the person has selected, in words the library understands. */
export type Spot = { target: string; quote: string; place: string };

export type Desk = {
  panel: PanelName | null;
  show: (p: PanelName | null) => void;
  /** The suggestion or comment that is lit up in the file. */
  focus: string | null;
  setFocus: (id: string | null) => void;
  suggestions: Suggestion[];
  comments: ReturnType<typeof useAsk<Comment[]>>;
  version: { of: Version; view: unknown } | null;
  setVersion: (v: { of: Version; view: unknown } | null) => void;
  /** A comment being started from the selection. */
  writing: Spot | null;
  write: (s: Spot | null) => void;
};

/** What every editor window keeps track of besides the file itself. */
export function useDesk(id: string): Desk {
  const [panel, show] = useState<PanelName | null>(null);
  const [focus, setFocus] = useState<string | null>(null);
  const [version, setVersion] = useState<Desk["version"]>(null);
  const [writing, write] = useState<Spot | null>(null);
  const suggestions = useAsk<Suggestion[]>("suggestions", { file: id, state: "open" }, ["changes", "file"], id);
  const comments = useAsk<Comment[]>("comments", { id }, ["comments", "file"], id);
  return {
    panel,
    show: (p) => {
      show(p);
      if (p !== "history") setVersion(null);
      if (p !== "comments") write(null);
      if (!p) setFocus(null);
    },
    focus,
    setFocus,
    suggestions: suggestions.data ?? [],
    comments,
    version,
    setVersion,
    writing,
    write: (s) => {
      write(s);
      if (s) show("comments");
    },
  };
}

const panels: { name: PanelName; label: string; icon: IconName }[] = [
  { name: "suggestions", label: "Suggestions", icon: "changes" },
  { name: "comments", label: "Comments", icon: "comment" },
  { name: "numbers", label: "Linked numbers", icon: "link" },
  { name: "checks", label: "Check for mistakes", icon: "checks" },
  { name: "history", label: "Version history", icon: "history" },
];

type Props<V> = {
  file: OpenFile<V>;
  desk: Desk;
  /** Menus between Edit and Help, and what the editor adds to File, Edit and View. */
  menus: MenuList;
  edit?: Item[];
  view?: Item[];
  extra?: ReactNode;
  toolbar: ReactNode;
  status?: ReactNode;
  children: ReactNode;
  /** Scrolls to a paragraph, cell or shape. */
  go: (target: string) => void;
  spot: () => Spot | null;
  exports: { label: string; format: string; ending: string; hint?: string }[];
  print: () => void;
  /** Other ways to print, listed under the first. */
  prints?: Item[];
  find?: () => void;
  shortcuts?: [string, string][];
  tracked?: ReactNode;
};

export function Frame<V>({ file, desk, menus, edit = [], view = [], extra, toolbar, status, children, go, spot, exports, print, prints = [], find, shortcuts = [], tracked }: Props<V>) {
  const info = file.file;
  const [dialog, setDialog] = useState<"keys" | "details" | null>(null);
  const [naming, setNaming] = useState(false);
  useEffect(() => setTitle(info.name), [info.name]);

  const goNow = useRef(go);
  goNow.current = go;
  useLive((e) => {
    if (e.kind === "go" && e.file === info.id) goNow.current(String(e.data.target));
    else file.heard(e);
  });
  useEffect(() => {
    const first = new URLSearchParams(location.search).get("go");
    if (first) setTimeout(() => goNow.current(first), 300);
  }, []);
  useEffect(() => {
    if (!native) return;
    const stop = getCurrentWindow().onCloseRequested(async (e) => {
      if (await file.finish()) return;
      if (!(await confirm({ title: "Close without saving?", body: "Your last changes could not be saved. If you close this window now, they are lost.", action: "Close anyway", danger: true }))) e.preventDefault();
    });
    return () => void stop.then((f) => f());
  }, [file]);

  const save = async (format: string, ending: string) => {
    await file.finish();
    const to = await choosePlace("Export", info.name, ending);
    if (!to) return;
    await ask("export", { id: info.id, to, format, sheet: file.sheet });
    say(`Exported to ${to.split(/[\\/]/).at(-1)}.`);
  };
  const copy = async () => {
    await file.finish();
    const to = await choosePlace("Make a copy", `${info.name} copy`, info.kind, info.path.slice(0, Math.max(info.path.lastIndexOf("/"), info.path.lastIndexOf("\\"))));
    if (to) await openFile(await ask<string>("copy", { id: info.id, to, version: null }));
  };
  const move = async () => {
    await file.finish();
    const to = await choosePlace("Move to", info.name, info.kind);
    if (to) file.file = await ask<FileInfo>("move", { id: info.id, to });
    file.changed();
  };
  const make = (kind: string) => async () => openFile(await ask<string>("new", { kind }));
  const safely = (f: () => Promise<unknown>) => () => void f().catch(sayWrong);
  const comment = () => {
    const s = spot();
    if (s) desk.write(s);
    else say("Select what you want to comment on first.");
  };

  const all: MenuList = [
    {
      label: "File",
      items: [
        { label: "New Document", icon: "addDocument", shortcut: info.kind === "docx" ? "mod+n" : undefined, run: safely(make("docx")) },
        { label: "New Spreadsheet", icon: "table", shortcut: info.kind === "xlsx" ? "mod+n" : undefined, run: safely(make("xlsx")) },
        { label: "New Presentation", icon: "addSlide", shortcut: info.kind === "pptx" ? "mod+n" : undefined, run: safely(make("pptx")) },
        { label: "Open…", icon: "folder", shortcut: "mod+o", run: safely(() => app("choose_files")) },
        "line",
        { label: "Save", icon: "check", shortcut: "mod+s", run: () => void file.save().then(() => !file.file.problem && say(`Saved in ${file.file.folder}.`)) },
        { label: "Make a Copy…", icon: "copy", shortcut: "mod+shift+s", run: safely(copy) },
        { label: "Rename…", icon: "edit", run: () => setNaming(true) },
        { label: "Move…", icon: "folder", run: safely(move) },
        { label: mac ? "Show in Finder" : "Show in Folder", icon: "open", run: safely(() => app("reveal", { id: info.id })) },
        "line",
        ...exports.map((e): Item => ({ label: `Export as ${e.label}…`, icon: "download", hint: e.hint, run: safely(() => save(e.format, e.ending)) })),
        { label: "Print…", icon: "print", shortcut: "mod+p", hint: mac ? "Also saves as PDF" : undefined, run: print },
        ...prints,
        "line",
        { label: "Version History", icon: "history", run: () => desk.show("history") },
        { label: "Details", icon: "info", run: () => setDialog("details") },
        "line",
        { label: "Close Window", shortcut: "mod+w", run: () => void closeWindow() },
      ],
    },
    {
      label: "Edit",
      items: [
        { label: "Undo", icon: "undo", shortcut: "mod+z", off: !file.undoable || !!desk.version, run: () => void file.undo() },
        { label: "Redo", icon: "redo", shortcut: "mod+shift+z", off: !file.redoable || !!desk.version, run: () => void file.redo() },
        "line",
        ...(find ? [{ label: "Find and Replace…", icon: "find", shortcut: "mod+f", run: find } as Item] : []),
        ...edit,
      ],
    },
    {
      label: "View",
      items: [
        ...view,
        view.length > 0 && "line",
        ...panels.map((p): Item => ({ label: p.label, icon: p.icon, on: desk.panel === p.name, run: () => desk.show(desk.panel === p.name ? null : p.name) })),
      ],
    },
    ...menus,
    {
      label: "Help",
      items: [
        { label: "Keyboard Shortcuts", icon: "keyboard", shortcut: "mod+/", run: () => setDialog("keys") },
        { label: "How TALO Works", icon: "info", run: () => void app("open_home", { page: "help" }) },
      ],
    },
  ];
  // Comments work the same everywhere, so they go in every Insert menu.
  const at = all.findIndex((m) => m.label === "Insert");
  if (at >= 0) all[at] = { ...all[at], items: [...all[at].items, "line", { label: "Comment", icon: "addComment", shortcut: "mod+alt+m", run: comment }] };
  useMenus(all);

  const problem = info.problem;
  return (
    <div className="window" data-app={appOf[info.kind]}>
      <header className="bar" data-tauri-drag-region>
        <button type="button" className="home" aria-label="Show all files" data-tip="All files" onClick={() => void app("open_home", { page: null })}>
          <FileMark kind={info.kind} size={26} />
        </button>
        <Name file={file} naming={naming} setNaming={setNaming} />
        <span className={`saved${problem ? " wrong" : ""}`} role="status">
          {problem ? (
            <Drop panel="flyout" trigger={(open) => <button type="button" aria-expanded={open}><Icon name="warning" size={16} /> Not saved</button>}>
              <p className="fly-text">{problem}</p>
              <Button look="primary" onClick={safely(copy)}>Make a copy…</Button>
            </Drop>
          ) : file.saving ? (
            "Saving…"
          ) : (
            <span data-tip={info.path}>Saved in {info.folder.split(/[\\/]/).at(-1)}</span>
          )}
        </span>
        <span className="space" data-tauri-drag-region />
        <Drop align="end" trigger={(open) => <button type="button" className="mode" aria-expanded={open} aria-haspopup="menu" disabled={!!desk.version}><Icon name={file.mode === "edit" ? "edit" : "changes"} /> {file.mode === "edit" ? "Editing" : "Suggesting"} <Icon name="down" size={14} /></button>}>
          <Items
            items={[
              { label: "Editing", hint: "Changes are saved as you make them", on: file.mode === "edit", run: () => void file.setMode("edit") },
              { label: "Suggesting", hint: "Changes wait until someone accepts them", on: file.mode === "suggest", run: () => void file.setMode("suggest") },
            ]}
          />
        </Drop>
        <span className="tabs-right">
          {panels.map((p) => {
            const n = p.name === "suggestions" ? desk.suggestions.length : p.name === "comments" ? (desk.comments.data?.filter((c) => !c.parent && !c.resolved).length ?? 0) : 0;
            return (
              <Tool key={p.name} icon={p.icon} label={n ? `${p.label}: ${n}` : p.label} on={desk.panel === p.name} onClick={() => desk.show(desk.panel === p.name ? null : p.name)}>
                {n > 0 && <b className="badge">{n > 99 ? "99+" : n}</b>}
              </Tool>
            );
          })}
        </span>
        {extra}
      </header>
      <MenuRow menus={all} />
      {desk.version ? <VersionBar file={file} desk={desk} /> : <div className="toolbar" role="toolbar" aria-label="Formatting">{toolbar}</div>}
      {file.mode === "suggest" && !desk.version && <DraftBar file={file} />}
      <main className="middle">
        <div className="canvas">{children}</div>
        {desk.panel && (
          <aside className="panel" aria-label={panels.find((p) => p.name === desk.panel)?.label}>
            <header>
              <h2>{panels.find((p) => p.name === desk.panel)?.label}</h2>
              <Tool icon="close" label="Close" onClick={() => desk.show(null)} />
            </header>
            {desk.panel === "suggestions" && <Suggestions file={file} desk={desk} go={go} tracked={tracked} />}
            {desk.panel === "comments" && <Comments file={info} desk={desk} go={go} start={comment} />}
            {desk.panel === "numbers" && <LinkedNumbers file={file} go={go} />}
            {desk.panel === "checks" && <Checks file={info} go={go} />}
            {desk.panel === "history" && <History file={file} desk={desk} />}
          </aside>
        )}
      </main>
      {status && <footer className="status">{status}</footer>}
      {dialog === "keys" && <Keys menus={all} more={shortcuts} onClose={() => setDialog(null)} />}
      {dialog === "details" && <Details info={info} onClose={() => setDialog(null)} />}
    </div>
  );
}

function Name<V>({ file, naming, setNaming }: { file: OpenFile<V>; naming: boolean; setNaming: (on: boolean) => void }) {
  const [text, setText] = useState(file.file.name);
  const ref = useRef<HTMLInputElement>(null);
  useEffect(() => {
    if (naming) {
      setText(file.file.name);
      requestAnimationFrame(() => (ref.current?.focus(), ref.current?.select()));
    }
  }, [naming, file]);
  if (!naming)
    return (
      <button type="button" className="name" data-tip="Rename" onClick={() => setNaming(true)}>
        {file.file.name}
      </button>
    );
  const done = async () => {
    setNaming(false);
    if (!text.trim() || text.trim() === file.file.name) return;
    try {
      await file.finish();
      file.file = await ask<FileInfo>("rename", { id: file.id, name: text });
      file.changed();
    } catch (e) {
      sayWrong(e);
    }
  };
  return (
    <span className="name grow">
      <span aria-hidden>{text || " "}</span>
      <input
        ref={ref}
        aria-label="File name"
        value={text}
        onChange={(e) => setText(e.target.value)}
        onBlur={() => void done()}
        onKeyDown={(e) => {
          e.stopPropagation();
          if (e.key === "Enter") e.currentTarget.blur();
          if (e.key === "Escape") setNaming(false);
        }}
      />
    </span>
  );
}

/** Shown while someone writes suggestions, until they are sent. */
function DraftBar<V>({ file }: { file: OpenFile<V> }) {
  const n = file.unsent;
  const [note, setNote] = useState("");
  return (
    <div className="draft" role="region" aria-label="Your suggestions">
      <Icon name="changes" />
      <span>{n ? `${count(n, "suggested change")} not sent yet` : "You are suggesting. Nothing changes in the file until your suggestions are accepted."}</span>
      {n > 0 && (
        <>
          <input value={note} maxLength={500} placeholder="Add a note (optional)" aria-label="Note with your suggestions" onChange={(e) => setNote(e.target.value)} onKeyDown={(e) => e.stopPropagation()} />
          <Button onClick={() => void file.discard()}>Discard</Button>
          <Button
            look="primary"
            onClick={() =>
              void file.send(note).then((ok) => {
                if (!ok) return;
                setNote("");
                say("Your suggestions are ready to review.");
              })
            }
          >
            Send for review
          </Button>
        </>
      )}
    </div>
  );
}

function VersionBar<V>({ file, desk }: { file: OpenFile<V>; desk: Desk }) {
  const v = desk.version;
  if (!v) return null;
  const restore = async () => {
    await ask("restore", { id: file.id, number: v.of.number });
    desk.show(null);
    await file.refresh();
    say("The file is back to that version. The one before it is still in the history.");
  };
  const copy = async () => {
    const to = await choosePlace("Make a copy of this version", `${file.file.name}, version ${v.of.number}`, file.file.kind);
    if (to) await openFile(await ask<string>("copy", { id: file.id, version: v.of.number, to }));
  };
  return (
    <div className="draft version" role="region" aria-label="Earlier version">
      <Icon name="history" />
      <span>
        <b>{v.of.label ?? when(v.of.at)}</b>, by {who(v.of)}. You are looking at an earlier version.
      </span>
      <Button onClick={() => void copy().catch(sayWrong)}>Make a copy…</Button>
      <Button look="primary" onClick={() => void restore().catch(sayWrong)}>
        Go back to this version
      </Button>
      <Button look="quiet" onClick={() => desk.show(null)}>
        Close
      </Button>
    </div>
  );
}

function Keys({ menus, more, onClose }: { menus: MenuList; more: [string, string][]; onClose: () => void }) {
  return (
    <Dialog title="Keyboard shortcuts" wide onClose={onClose}>
      <div className="body keys">
        {[...menus.map((m) => ({ label: m.label, rows: m.items.flatMap((i): [string, string][] => (i && i !== "line" && i.shortcut ? [[i.label.replace("…", ""), i.shortcut]] : [])) })), { label: "While typing", rows: more }]
          .filter((g) => g.rows.length)
          .map((g) => (
            <section key={g.label}>
              <h3>{g.label}</h3>
              <dl>
                {g.rows.map(([what, k]) => (
                  <div key={what}>
                    <dt>{what}</dt>
                    <dd>
                      <kbd>{keys(k)}</kbd>
                    </dd>
                  </div>
                ))}
              </dl>
            </section>
          ))}
      </div>
      <footer>
        <Button look="primary" onClick={onClose}>
          Done
        </Button>
      </footer>
    </Dialog>
  );
}

function Details({ info, onClose }: { info: FileInfo; onClose: () => void }) {
  const numbers = useAsk<Numbers>("numbers", { file: info.id });
  const links = numbers.data?.links ?? [];
  const from = links.filter((l) => l.file.id === info.id).length;
  const to = links.filter((l) => l.source?.id === info.id && l.file.id !== info.id).length;
  const full = new Intl.DateTimeFormat(undefined, { dateStyle: "long", timeStyle: "short" });
  return (
    <Dialog title={info.name} onClose={onClose}>
      <dl className="body details">
        <dt>Kind</dt>
        <dd>{{ docx: "Word document", xlsx: "Excel workbook", pptx: "PowerPoint presentation" }[info.kind]}</dd>
        <dt>Location</dt>
        <dd className="path">{info.path}</dd>
        <dt>First opened</dt>
        <dd>{full.format(info.created)}</dd>
        <dt>Last changed</dt>
        <dd>
          {full.format(info.updated)} by {info.updated_by}
        </dd>
        <dt>Linked numbers</dt>
        <dd>{info.kind === "xlsx" ? `${count(to, "number")} in other files ${to === 1 ? "comes" : "come"} from this ${thing.xlsx}` : count(from, "number")}</dd>
        {numbers.error && <dd>{numbers.error}</dd>}
      </dl>
      <footer>
        <Button className="start" icon="open" onClick={() => void app("reveal", { id: info.id }).catch(sayWrong)}>
          {mac ? "Show in Finder" : "Show in Folder"}
        </Button>
        <Button look="primary" onClick={onClose}>
          Done
        </Button>
      </footer>
    </Dialog>
  );
}

/** Shown in place of the editor while the file is being read, or when it can't be. */
export const Opening = ({ error }: { error: string | null }) => (
  <div className="opening" data-tauri-drag-region>
    {error && (
      <Empty title="This file can’t be opened" action={<Button onClick={() => void app("open_home", { page: null })}>Show all files</Button>}>
        {error}
      </Empty>
    )}
  </div>
);

export const follow = (url: string) => void openLink(url).catch((e) => say(message(e), { wrong: true }));
