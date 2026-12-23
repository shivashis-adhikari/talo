import { useState } from "react";
import { ask, openFile, useAsk } from "../api";
import type { OpenFile } from "../editor/file";
import type { FileInfo, LinkedNumber, Match, Numbers, TypedCopy } from "../types";
import { Button, Check, Empty, FileMark, Icon, Items, Drop, Pick, say, sayWrong, Waiting, Wrong } from "../ui/kit";
import { count, split, thing } from "../words";

const cellOf = (l: LinkedNumber) => (l.cell ? `${l.sheet}!${l.cell}` : null);
const states: Record<LinkedNumber["state"], string | null> = {
  current: null,
  changed: "The spreadsheet has a newer number",
  cell_deleted: "The cell it came from was deleted",
  source_missing: "Its spreadsheet was moved or deleted",
};

function Around({ m }: { m: { around: string; text: string } }) {
  return <>{split(m.around).map((p, i) => (p.hit ? <mark key={i}>{p.part}</mark> : p.part))}</>;
}

/** Links a number that is already in the text to a cell. */
async function attach<V>(file: OpenFile<V>, source: string, m: { cell: string; target: string; start: number; length: number }) {
  await file.settle();
  await ask("attach", { id: file.id, source, cell: m.cell, as_shown: false, auto: false, target: m.target, start: m.start, length: m.length });
  await file.refresh();
}

export function Copies<V>({ list, file, go }: { list: TypedCopy[]; file?: OpenFile<V>; go?: (t: string) => void }) {
  if (!list.length) return null;
  return (
    <section className="numbers">
      <h3>Typed by hand and probably out of date</h3>
      <ul>
        {list.map((m) => (
          <li key={m.id}>
            <button type="button" className="quote" onClick={() => (go ? go(m.target) : void openFile(m.file.id, m.target))}>
              <Around m={m} />
            </button>
            <p className="hint">
              {m.source?.name}, {m.cell}
              {m.label ? ` (${m.label})` : ""} used to be {m.text} and has changed.
            </p>
            <div className="row">
              {file && m.source && (
                <Button icon="link" onClick={() => void attach(file, (m.source as { id: string }).id, m).then(() => say("Linked. It now follows the spreadsheet."), sayWrong)}>
                  Link and update
                </Button>
              )}
              {!file && <Button onClick={() => void openFile(m.file.id, m.target)}>Open {m.file.name}</Button>}
              <Button look="quiet" onClick={() => void ask("dismiss", { id: m.id }).catch(sayWrong)}>
                Not related
              </Button>
            </div>
          </li>
        ))}
      </ul>
    </section>
  );
}

function Row({ l, here, go }: { l: LinkedNumber; here: string; go: (t: string) => void }) {
  const mine = l.file.id === here;
  const cell = cellOf(l);
  const note = states[l.state];
  return (
    <li className={l.state}>
      <div className="line">
        <b>{l.text}</b>
        {l.next && (
          <>
            <Icon name="arrow" size={14} />
            <b className="next">{l.next}</b>
          </>
        )}
        <Drop align="end" className="end" trigger={(open) => <button type="button" className="tool" aria-label="More" data-tip="More" aria-expanded={open}><Icon name="more" /></button>}>
          <Items
            items={[
              !!l.source && !!cell && { label: "Show the cell", icon: "table", run: () => (mine ? void openFile(l.source!.id, cell) : go(cell)) },
              { label: `Show in the ${thing[l.file.kind]}`, icon: "open", run: () => (mine ? go(l.target) : void openFile(l.file.id, l.target)) },
              "line",
              { label: "Update without asking", hint: "Otherwise a new number waits for your OK", on: l.auto, run: () => void ask("link_options", { id: l.id, auto: !l.auto }).catch(sayWrong) },
            ]}
          />
        </Drop>
      </div>
      <button type="button" className="place" onClick={() => (mine ? go(l.target) : void openFile(l.file.id, l.target))}>
        {!mine && <FileMark kind={l.file.kind} size={14} />} {mine ? l.place || "In the text" : `${l.file.name}${l.place ? `: ${l.place}` : ""}`}
      </button>
      <p className="hint">{mine ? `From ${l.source?.name ?? "a spreadsheet"}${cell ? `, ${cell}` : ""}` : `From ${cell ?? "a deleted cell"}`}</p>
      {note && <p className={l.state === "changed" ? "care" : "wrong"}>{note}</p>}
      {l.state === "changed" && l.suggestion && (
        <div className="row">
          <Update id={l.suggestion} link={l} />
        </div>
      )}
    </li>
  );
}

function Update({ id, link }: { id: string; link: LinkedNumber }) {
  const [busy, setBusy] = useState(false);
  const decide = async (yes: boolean) => {
    setBusy(true);
    try {
      const s = (await ask<import("../types").Suggestion[]>("suggestions", { file: link.file.id, state: "open" })).find((x) => x.id === id);
      const n = s?.items.filter((i) => i.state === "open" && i.diff.some((d) => d.target === link.target)).map((i) => i.n) ?? [];
      if (n.length) await ask("decide", { id, accept: yes ? n : [], decline: yes ? [] : n });
    } catch (e) {
      sayWrong(e);
    }
    setBusy(false);
  };
  return (
    <>
      <Button look="primary" busy={busy} onClick={() => void decide(true)}>
        Update
      </Button>
      <Button busy={busy} onClick={() => void decide(false)}>
        Keep {link.text}
      </Button>
    </>
  );
}

export function LinkedNumbers<V>({ file, go }: { file: OpenFile<V>; go: (t: string) => void }) {
  const { data, error } = useAsk<Numbers>("numbers", { file: file.id }, ["links", "file", "changes", "info"]);
  const files = useAsk<FileInfo[]>("files", {}, ["info"]);
  const [source, setSource] = useState("");
  const [found, setFound] = useState<Match[] | null>(null);
  const [busy, setBusy] = useState(false);
  if (error) return <Wrong>{error}</Wrong>;
  if (!data) return <Waiting />;
  const book = file.file.kind === "xlsx";
  const links = data.links.filter((l) => (book ? l.source?.id === file.id : l.file.id === file.id));
  const copies = data.mentions.filter((m) => (book ? m.source?.id === file.id : m.file.id === file.id));
  const sheets = files.data?.filter((f) => f.kind === "xlsx" && !f.gone) ?? [];
  const from = source || sheets[0]?.id || "";
  const look = async () => {
    setBusy(true);
    try {
      await file.settle();
      setFound(await ask<Match[]>("matches", { id: file.id, source: from }));
    } catch (e) {
      sayWrong(e);
    }
    setBusy(false);
  };
  return (
    <div className="panel-body">
      {links.length > 0 && (
        <section className="numbers">
          <h3>{book ? `${count(links.length, "number")} in other files` : count(links.length, "linked number")}</h3>
          <ul>
            {links.map((l) => (
              <Row key={`${l.id} ${l.target}`} l={l} here={file.id} go={go} />
            ))}
          </ul>
        </section>
      )}
      <Copies list={copies} file={book ? undefined : file} go={book ? undefined : go} />
      {!links.length && !copies.length && (
        <Empty title={book ? "No other file uses these numbers yet" : "No linked numbers yet"}>
          {book ? "Link a number in a document or presentation to a cell here. When the cell changes, TALO offers the new number everywhere it is used." : `Use Insert, then Linked Number, to put a spreadsheet cell in this ${thing[file.file.kind]}. When the cell changes, TALO offers you the new number.`}
        </Empty>
      )}
      {!book && (
        <section className="numbers">
          <h3>Find numbers to link</h3>
          {sheets.length ? (
            <>
              <p className="hint">TALO compares the numbers in this {thing[file.file.kind]} with a spreadsheet and shows the ones that match.</p>
              <div className="row">
                <Pick
                  label="Spreadsheet"
                  value={from}
                  options={sheets.map((s) => [s.id, s.name])}
                  onChange={(v) => {
                    setSource(v);
                    setFound(null);
                  }}
                />
                <Button busy={busy} icon="search" onClick={() => void look()}>
                  Look
                </Button>
              </div>
            </>
          ) : (
            <p className="hint">Open the spreadsheet your numbers come from in TALO first.</p>
          )}
          {found && !found.length && <p className="hint">None of the numbers match, or they are all linked already.</p>}
          {found && found.length > 0 && <Matches file={file} source={from} list={found} go={go} onDone={() => void look()} />}
        </section>
      )}
    </div>
  );
}

function Matches<V>({ file, source, list, go, onDone }: { file: OpenFile<V>; source: string; list: Match[]; go: (t: string) => void; onDone: () => void }) {
  const key = (m: Match) => `${m.target} ${m.start}`;
  const [off, setOff] = useState<Set<string>>(() => new Set(list.filter((m) => !m.sure).map(key)));
  const [busy, setBusy] = useState(false);
  const chosen = list.filter((m) => !off.has(key(m)));
  const link = async () => {
    setBusy(true);
    try {
      // From the end backwards, so that the places of the others stay right.
      for (const m of [...chosen].sort((a, b) => b.start - a.start)) await attach(file, source, m);
      say(`${count(chosen.length, "number")} linked.`);
      onDone();
    } catch (e) {
      sayWrong(e);
    }
    setBusy(false);
  };
  return (
    <>
      <ul className="matches">
        {list.map((m) => (
          <li key={key(m)}>
            <Check
              checked={!off.has(key(m))}
              onChange={(e) => {
                const next = new Set(off);
                if (e.target.checked) next.delete(key(m));
                else next.add(key(m));
                setOff(next);
              }}
              label={<Around m={m} />}
              hint={`${m.label ? `${m.label}, ` : ""}${m.cell}: ${m.value}${m.sure ? "" : ". Same number, but the words around it don’t match"}`}
            />
            <button type="button" className="tool" aria-label="Show in the text" data-tip="Show in the text" onClick={() => go(m.target)}>
              <Icon name="eye" />
            </button>
          </li>
        ))}
      </ul>
      <Button look="primary" busy={busy} disabled={!chosen.length} onClick={() => void link()}>
        Link {count(chosen.length, "number")}
      </Button>
    </>
  );
}
