import { useEffect, useMemo, useRef, useState } from "react";
import { app, ask, choosePlace, openFile, useAsk, useLive, type Loaded } from "../api";
import { closeWindow, setTitle, useMenus, type MenuList } from "../editor/menus";
import { Copies } from "../panels/LinkedNumbers";
import { Review } from "../panels/Suggestions";
import type { FileInfo, Found, Kind, LinkedNumber, Numbers, Settings as All, Suggestion, Template } from "../types";
import { Button, confirm, Dialog, Drop, Empty, Field, FileMark, Icon, Items, MenuButton, PointMenu, sayWrong, Tool, useTask, Waiting, Wordmark, Wrong, type IconName, type Item } from "../ui/kit";
import { count, exactly, keys, mac, split, thing, when } from "../words";
import { Help } from "./Help";
import { Settings } from "./Settings";
import { Thumb } from "./Thumb";
import { Welcome } from "./Welcome";

const pages = { files: "All files", docx: "Documents", xlsx: "Spreadsheets", pptx: "Presentations", pinned: "Pinned", review: "To review", numbers: "Linked numbers", settings: "Settings", help: "How TALO works" };
type Page = keyof typeof pages;
const isPage = (p: unknown): p is Page => typeof p === "string" && p in pages;
const kinds: Kind[] = ["docx", "xlsx", "pptx"];
const groups = ["School", "Teaching", "Work", "Personal"];

const go = (f: () => Promise<unknown>) => () => void f().catch(sayWrong);
const make = (what: { kind: Kind } | { template: string }) => go(async () => openFile(await ask<string>("new", what)));
const pick = go(() => app("choose_files"));
const folderOf = (path: string) => path.slice(0, Math.max(path.lastIndexOf("/"), path.lastIndexOf("\\")));

export function Home() {
  const first = new URLSearchParams(location.search).get("page");
  const [page, setPage] = useState<Page>(isPage(first) ? first : "files");
  const [query, setQuery] = useState("");
  const files = useAsk<FileInfo[]>("files", {}, ["file", "info", "changes"]);
  const numbers = useAsk<Numbers>("numbers", {}, ["links", "file", "changes", "info"]);
  const settings = useAsk<All>("settings");
  const [welcome, setWelcome] = useState<"all" | "assistant" | "none" | null>(null);
  const greet = welcome ?? (settings.data && !settings.data.welcomed ? "all" : "none");
  const box = useRef<HTMLInputElement>(null);
  const main = useRef<HTMLElement>(null);
  const show = (p: Page) => {
    setPage(p);
    setQuery("");
    main.current?.scrollTo(0, 0);
  };
  useLive((e) => {
    if (e.kind === "go" && !e.file && isPage(e.data.target)) show(e.data.target);
  });
  useEffect(() => setTitle("TALO"), []);

  const waiting = files.data?.reduce((n, f) => n + f.waiting, 0) ?? 0;
  const behind = numbers.data ? numbers.data.links.filter((l) => l.state !== "current").length + numbers.data.mentions.length : 0;
  const menus: MenuList = [
    {
      label: "File",
      items: [
        { label: "New Document", icon: "addDocument", shortcut: "mod+n", run: make({ kind: "docx" }) },
        { label: "New Spreadsheet", icon: "table", run: make({ kind: "xlsx" }) },
        { label: "New Presentation", icon: "addSlide", run: make({ kind: "pptx" }) },
        "line",
        { label: "Open…", icon: "folder", shortcut: "mod+o", run: pick },
        "line",
        { label: "Close Window", shortcut: "mod+w", run: () => void closeWindow() },
      ],
    },
    { label: "Edit", items: [{ label: "Search Your Files", icon: "search", shortcut: "mod+f", run: () => (box.current?.focus(), box.current?.select()) }] },
    { label: "View", items: (Object.keys(pages) as Page[]).map((p) => ({ label: pages[p], on: p === page, run: () => show(p) })) },
    { label: "Help", items: [{ label: "How TALO Works", icon: "info", run: () => show("help") }, { label: "Connect an AI Assistant", icon: "assistant", run: () => setWelcome("assistant") }] },
  ];
  useMenus(menus);

  const row = (p: Page, icon: IconName | Kind, n = 0) => (
    <button type="button" className="row" aria-label={n ? `${pages[p]}, ${n} waiting` : pages[p]} aria-current={page === p && !query ? "page" : undefined} onClick={() => show(p)}>
      {kinds.includes(icon as Kind) ? <FileMark kind={icon as Kind} size={20} /> : <Icon name={icon as IconName} />}
      <span>{pages[p]}</span>
      {n > 0 && <b>{n}</b>}
    </button>
  );
  const listing = page === "files" || page === "pinned" || kinds.includes(page as Kind);
  return (
    <div className="home-window">
      <nav className="side" aria-label="TALO" data-tauri-drag-region>
        <div className="brand" data-tauri-drag-region>
          <img src="/talo.svg" width={30} height={30} alt="" draggable={false} />
          <Wordmark />
        </div>
        <Drop
          className="new"
          trigger={(open) => (
            <Button look="primary" icon="add" aria-expanded={open} aria-haspopup="menu">
              New
            </Button>
          )}
        >
          <Items
            items={[
              { label: "Document", icon: "addDocument", shortcut: "mod+n", run: make({ kind: "docx" }) },
              { label: "Spreadsheet", icon: "table", run: make({ kind: "xlsx" }) },
              { label: "Presentation", icon: "addSlide", run: make({ kind: "pptx" }) },
            ]}
          />
        </Drop>
        <div className="rows">
          {row("files", "home")}
          {row("docx", "docx")}
          {row("xlsx", "xlsx")}
          {row("pptx", "pptx")}
          {row("pinned", "star")}
        </div>
        <div className="rows">
          {row("review", "changes", waiting)}
          {row("numbers", "number", behind)}
        </div>
        <div className="rows last">
          {row("settings", "settings")}
          {row("help", "info")}
        </div>
      </nav>
      <main ref={main}>
        <header data-tauri-drag-region>
          <label className="search">
            <Icon name="search" />
            <span className="unseen">Search your files</span>
            <input ref={box} type="search" value={query} placeholder="Search names and contents" autoComplete="off" spellCheck={false} onChange={(e) => setQuery(e.target.value)} onKeyDown={(e) => e.key === "Escape" && setQuery("")} />
            {!query && <kbd>{keys("mod+f")}</kbd>}
          </label>
          <Button icon="folder" onClick={pick}>
            Open…
          </Button>
        </header>
        <div className="page-body">
          {query.trim() ? (
            <Search query={query.trim()} files={files.data ?? []} />
          ) : (
            <>
              {(!listing || page === "pinned") && <h1>{pages[page]}</h1>}
              {listing && page !== "pinned" && <New key={page} kind={page === "files" ? null : (page as Kind)} open={files.data?.length === 0} />}
              {listing && <Files page={page} files={files} />}
              {page === "review" && <ToReview />}
              {page === "numbers" && <AllNumbers numbers={numbers} />}
              {page === "settings" && <Settings settings={settings} />}
              {page === "help" && <Help />}
            </>
          )}
        </div>
      </main>
      {greet !== "none" && <Welcome settings={settings} only={greet === "assistant"} onClose={() => setWelcome("none")} />}
    </div>
  );
}

// ---------------------------------------------------------------------------------- new files

function New({ kind, open }: { kind: Kind | null; open: boolean }) {
  const { data } = useAsk<Template[]>("templates");
  const [all, setAll] = useState(false);
  const templates = data?.filter((t) => !kind || t.kind === kind) ?? [];
  const wide = all || open || !!kind;
  // One of each kind of file comes before a second of any.
  const mixed = kinds.flatMap((k) => templates.filter((t) => t.kind === k).slice(0, 1));
  const card = (label: string, k: Kind, onClick: () => void, about?: string, template?: string) => (
    <button key={template ?? k} type="button" className="card" onClick={onClick} data-tip={about}>
      <Thumb kind={k} template={template} />
      <span>{label}</span>
    </button>
  );
  const of = (t: Template) => card(t.name, t.kind, make({ template: t.id }), t.about, t.id);
  const blanks = (kind ? [kind] : kinds).map((k) => card(`Blank ${thing[k]}`, k, make({ kind: k })));
  return (
    <section className="new-files">
      <header>
        <h1>Start something new</h1>
        {!kind && !open && (
          <Button look="quiet" aria-expanded={all} onClick={() => setAll(!all)}>
            {all ? "Fewer templates" : "All templates"}
          </Button>
        )}
      </header>
      {!wide || kind ? (
        <div className={kind ? "cards" : "cards one"}>
          {blanks}
          {(kind ? templates : mixed).map(of)}
        </div>
      ) : (
        <>
          <div className="cards">{blanks}</div>
          {groups.map((g) => (
            <section key={g}>
              <h2>{g}</h2>
              <div className="cards">{templates.filter((t) => t.group === g).map(of)}</div>
            </section>
          ))}
        </>
      )}
    </section>
  );
}

// -------------------------------------------------------------------------------------- files

type Order = "opened" | "name" | "updated";
const byOrder: Record<Order, (a: FileInfo, b: FileInfo) => number> = {
  opened: (a, b) => b.opened - a.opened,
  updated: (a, b) => b.updated - a.updated,
  name: (a, b) => a.name.localeCompare(b.name, undefined, { numeric: true }),
};

function Files({ page, files }: { page: Page; files: Loaded<FileInfo[]> }) {
  const [order, setOrder] = useState<Order>("opened");
  const [menu, setMenu] = useState<{ x: number; y: number; file: FileInfo } | null>(null);
  const [naming, setNaming] = useState<FileInfo | null>(null);
  const [getting, setGetting] = useState(false);
  const list = useMemo(() => files.data?.filter((f) => (page === "files" ? true : page === "pinned" ? f.pinned : f.kind === page)).sort(byOrder[order]), [files.data, page, order]);
  if (!list) return files.error ? <Wrong>{files.error}</Wrong> : <Waiting />;
  const examples = go(async () => {
    setGetting(true);
    try {
      await openFile(await ask<string>("examples"));
    } finally {
      setGetting(false);
    }
  });
  const actions = (f: FileInfo): Item[] => [
    { label: "Open", icon: "open", run: go(() => openFile(f.id)) },
    { label: f.pinned ? "Unpin" : "Pin", icon: "star", run: go(() => ask("pin", { id: f.id, pinned: !f.pinned }).then(files.reload)) },
    "line",
    { label: "Rename…", icon: "edit", off: f.gone, run: () => setNaming(f) },
    {
      label: "Make a copy…",
      icon: "copy",
      off: f.gone,
      run: go(async () => {
        const to = await choosePlace("Make a copy", `${f.name} copy`, f.kind, folderOf(f.path));
        if (to) await openFile(await ask<string>("copy", { id: f.id, to, version: null }));
      }),
    },
    { label: mac ? "Show in Finder" : "Show in folder", icon: "folder", off: f.gone, run: go(() => app("reveal", { id: f.id })) },
    "line",
    { label: "Remove from this list", icon: "close", hint: "The file stays where it is", run: go(() => ask("unlist", { id: f.id }).then(files.reload)) },
    {
      label: mac ? "Move to Trash" : "Delete",
      icon: "bin",
      danger: true,
      off: f.gone,
      run: go(async () => {
        if (!(await confirm({ title: `Move “${f.name}” to the ${mac ? "Trash" : "bin"}?`, body: "You can put it back from there.", action: mac ? "Move to Trash" : "Delete", danger: true }))) return;
        await app("trash_file", { id: f.id });
        await files.reload();
      }),
    },
  ];
  if (!list.length)
    return page === "files" ? (
      <Empty title="Files you open will be listed here" action={<Button busy={getting} onClick={examples}>Try the example files</Button>}>
        Open a Word, Excel or PowerPoint file, or drop one on this window. To see how linked numbers work, start with the examples: a school report that takes its results from a spreadsheet.
      </Empty>
    ) : (
      <Empty title={page === "pinned" ? "Nothing pinned yet" : `No ${pages[page].toLowerCase()} yet`}>{page === "pinned" ? "Pin the files you use most, and they stay within reach here." : "Start one above, or open one you already have."}</Empty>
    );
  const head = (o: Order, label: string) => (
    <button type="button" className="sort" onClick={() => setOrder(o)}>
      {label}
      {order === o && <Icon name="down" size={14} />}
    </button>
  );
  const aria = (o: Order) => (order === o ? (o === "name" ? "ascending" : "descending") : undefined);
  return (
    <section className="files">
      {page !== "pinned" && <h2>{page === "files" ? "Your files" : `Your ${pages[page].toLowerCase()}`}</h2>}
      <table>
        <thead>
          <tr>
            <th aria-sort={aria("name")}>{head("name", "Name")}</th>
            <th aria-sort={aria("opened")} className="narrow">
              {head("opened", "Opened")}
            </th>
            <th aria-sort={aria("updated")}>{head("updated", "Changed")}</th>
            <th>
              <span className="unseen">Actions</span>
            </th>
          </tr>
        </thead>
        <tbody>
          {list.map((f) => (
            <tr
              key={f.id}
              className={f.gone ? "gone" : undefined}
              onClick={() => void openFile(f.id).catch(sayWrong)}
              onContextMenu={(e) => {
                e.preventDefault();
                setMenu({ x: e.clientX, y: e.clientY, file: f });
              }}
            >
              <td>
                <div className="file">
                  <FileMark kind={f.kind} size={26} />
                  <span>
                    <button type="button" className="title" onClick={(e) => (e.stopPropagation(), void openFile(f.id).catch(sayWrong))}>
                      {f.name}
                    </button>
                    <small title={f.path}>{f.gone ? "This file was moved or deleted" : f.folder}</small>
                  </span>
                  {f.waiting > 0 && <span className="waiting-note">{count(f.waiting, "suggestion")}</span>}
                  {f.problem && !f.gone && (
                    <span className="waiting-note bad" title={f.problem}>
                      Not saved
                    </span>
                  )}
                </div>
              </td>
              <td className="narrow">
                <time dateTime={new Date(f.opened).toISOString()} title={exactly(f.opened)}>
                  {when(f.opened)}
                </time>
              </td>
              <td>
                <time dateTime={new Date(f.updated).toISOString()} title={exactly(f.updated)}>
                  {when(f.updated)}
                </time>
                <small>{f.updated_by}</small>
              </td>
              <td onClick={(e) => e.stopPropagation()}>
                <Tool icon="star" label={f.pinned ? "Unpin" : "Pin"} on={f.pinned} className="pin" onClick={go(() => ask("pin", { id: f.id, pinned: !f.pinned }).then(files.reload))} />
                <MenuButton label={`More for ${f.name}`} align="end" items={actions(f)} />
              </td>
            </tr>
          ))}
        </tbody>
      </table>
      <PointMenu at={menu} items={menu ? actions(menu.file) : []} onClose={() => setMenu(null)} />
      {naming && <Rename file={naming} onClose={() => setNaming(null)} done={files.reload} />}
    </section>
  );
}

function Rename({ file, onClose, done }: { file: FileInfo; onClose: () => void; done: () => Promise<void> }) {
  const [name, setName] = useState(file.name);
  const { busy, error, run } = useTask();
  return (
    <Dialog title="Rename" onClose={onClose}>
      <form
        onSubmit={(e) => {
          e.preventDefault();
          void run(async () => {
            await ask("rename", { id: file.id, name });
            await done();
          }).then((ok) => ok && onClose());
        }}
      >
        <div className="body">
          <Field label="Name" value={name} error={error} onFocus={(e) => e.target.select()} onChange={(e) => setName(e.target.value)} />
        </div>
        <footer>
          <Button type="button" onClick={onClose}>
            Cancel
          </Button>
          <Button look="primary" type="submit" busy={busy} disabled={!name.trim()}>
            Rename
          </Button>
        </footer>
      </form>
    </Dialog>
  );
}

// ------------------------------------------------------------------------------------- search

function Search({ query, files }: { query: string; files: FileInfo[] }) {
  const [asked, setAsked] = useState(query);
  useEffect(() => {
    const t = setTimeout(() => setAsked(query), 160);
    return () => clearTimeout(t);
  }, [query]);
  const { data, error } = useAsk<Found[]>("search", { query: asked });
  const named = files.filter((f) => f.name.toLowerCase().includes(query.toLowerCase()));
  const inside = new Map<string, Found[]>();
  for (const f of data ?? []) inside.set(f.file, [...(inside.get(f.file) ?? []), f]);
  if (data && !named.length && !data.length)
    return (
      <Empty title={`Nothing found for “${query}”`}>TALO searches the names and contents of files you have opened here.</Empty>
    );
  return (
    <div className="results">
      <h1>Results</h1>
      <Wrong>{error}</Wrong>
      {named.length > 0 && (
        <ul>
          {named.map((f) => (
            <li key={f.id}>
              <button type="button" className="hit" onClick={go(() => openFile(f.id))}>
                <FileMark kind={f.kind} />
                <span>
                  <strong>{f.name}</strong>
                  <small>{f.folder}</small>
                </span>
              </button>
            </li>
          ))}
        </ul>
      )}
      {[...inside].map(([id, hits]) => (
        <section key={id}>
          <h2>
            <FileMark kind={hits[0].kind} size={18} /> {hits[0].name}
          </h2>
          <ul>
            {hits.map((h, i) => (
              <li key={i}>
                <button type="button" className="hit" onClick={go(() => openFile(h.file, h.target))}>
                  <span>
                    <span>{split(h.text).map((p, k) => (p.hit ? <mark key={k}>{p.part}</mark> : p.part))}</span>
                    <small>{h.place}</small>
                  </span>
                </button>
              </li>
            ))}
          </ul>
        </section>
      ))}
    </div>
  );
}

// ------------------------------------------------------------------------- suggestions, numbers

function ToReview() {
  const { data, error } = useAsk<Suggestion[]>("suggestions", {}, ["changes", "file", "links"]);
  const [focus, setFocus] = useState<string | null>(null);
  if (!data) return error ? <Wrong>{error}</Wrong> : <Waiting />;
  const open = data.filter((s) => s.state === "open");
  if (!open.length) return <Empty title="Nothing to review">Suggestions from you, an assistant or a linked spreadsheet wait here until you accept or decline them.</Empty>;
  return (
    <div className="review">
      {[...new Set(open.map((s) => s.file))].map((id) => {
        const mine = open.filter((s) => s.file === id);
        return (
          <section key={id}>
            <h2>
              <FileMark kind={mine[0].kind} />
              <button type="button" className="title" onClick={go(() => openFile(id))}>
                {mine[0].file_name}
              </button>
            </h2>
            {mine.map((s) => (
              <Review key={s.id} s={s} compact={s.reason === "link"} focus={focus === s.id} onFocus={() => setFocus(s.id)} go={(t) => void openFile(id, t).catch(sayWrong)} />
            ))}
          </section>
        );
      })}
    </div>
  );
}

const trouble: Record<LinkedNumber["state"], string> = { current: "Up to date", changed: "", cell_deleted: "The cell was deleted", source_missing: "The spreadsheet is missing" };

function AllNumbers({ numbers }: { numbers: Loaded<Numbers> }) {
  const { data, error } = numbers;
  if (!data) return error ? <Wrong>{error}</Wrong> : <Waiting />;
  if (!data.links.length && !data.mentions.length)
    return <Empty title="No linked numbers yet">Open a document or presentation, choose Insert, then Linked Number, and pick a cell. When the cell changes, the number is updated too.</Empty>;
  const sources = [...new Set(data.links.map((l) => l.source?.id ?? ""))];
  return (
    <div className="all-numbers">
      <Copies list={data.mentions} />
      {sources.map((id) => {
        const links = data.links.filter((l) => (l.source?.id ?? "") === id);
        const from = links[0].source;
        return (
          <section key={id}>
            <h2>
              {from ? (
                <>
                  From <FileMark kind="xlsx" size={18} />
                  <button type="button" className="title" onClick={go(() => openFile(from.id))}>
                    {from.name}
                  </button>
                </>
              ) : (
                "From a spreadsheet that is missing"
              )}
            </h2>
            <table>
              <thead>
                <tr>
                  <th>Cell</th>
                  <th>Number</th>
                  <th>Used in</th>
                  <th>State</th>
                </tr>
              </thead>
              <tbody>
                {links.map((l) => (
                  <tr key={l.id}>
                    <td>
                      {from && l.cell ? (
                        <button type="button" className="title" onClick={go(() => openFile(from.id, `${l.sheet}!${l.cell}`))}>
                          {l.sheet}, {l.cell}
                        </button>
                      ) : (
                        l.sheet
                      )}
                    </td>
                    <td className="figure">{l.text}</td>
                    <td>
                      <button type="button" className="title" onClick={go(() => openFile(l.file.id, l.target))}>
                        {l.file.name}
                      </button>
                      <small>{l.place}</small>
                    </td>
                    <td>{l.state === "changed" ? <span className="care">{l.next ? `Now ${l.next}` : "Changed"}</span> : <span className={l.state === "current" ? "hint" : "care"}>{trouble[l.state]}</span>}</td>
                  </tr>
                ))}
              </tbody>
            </table>
          </section>
        );
      })}
    </div>
  );
}
