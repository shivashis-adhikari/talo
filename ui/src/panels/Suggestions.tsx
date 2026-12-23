import { useState, type ReactNode } from "react";
import { ask, choosePlace, message } from "../api";
import type { Change, Suggestion, SuggestionItem } from "../types";
import type { Desk } from "../editor/Frame";
import type { OpenFile } from "../editor/file";
import { Avatar, Button, Empty, say, sayWrong, Tool, useTask, Wrong } from "../ui/kit";
import { compare, count, when, who } from "../words";

/** One change, as the words that go and the words that come. */
export function Difference({ change }: { change: Change }) {
  const { before, after } = change;
  if (before === after) return <p className="diff quiet">Formatting or layout</p>;
  const parts = compare(before, after);
  // Long unchanged stretches are shortened, so that the change itself is what shows.
  const short = (t: string, first: boolean, last: boolean) => (t.length < 90 ? t : `${first ? "" : t.slice(0, 36)}…${last ? "" : t.slice(-36)}`);
  return (
    <p className="diff">
      {parts.map((p, i) => (p.kind === "same" ? <span key={i}>{short(p.text, i === 0, i === parts.length - 1)}</span> : p.kind === "gone" ? <del key={i}>{p.text}</del> : <ins key={i}>{p.text}</ins>))}
    </p>
  );
}

const stale = "This part of the file has changed since, so the suggestion no longer fits.";

export function Review({ s, focus, onFocus, go, compact }: { s: Suggestion; focus: boolean; onFocus?: () => void; go?: (target: string) => void; compact?: boolean }) {
  const { busy, error, run } = useTask();
  const [all, setAll] = useState(false);
  const open = s.items.filter((i) => i.state === "open");
  const decide = (accept: SuggestionItem[], decline: SuggestionItem[]) =>
    run(async () => {
      // Accepting a change also accepts what it can't do without.
      const wanted = new Set(accept.map((i) => i.n));
      for (let grew = true; grew; ) {
        grew = false;
        for (const i of open) if (wanted.has(i.n)) for (const n of i.needs) if (!wanted.has(n) && open.some((o) => o.n === n)) (grew = true), wanted.add(n);
      }
      const left = await ask<{ n: number; why: string }[]>("decide", { id: s.id, accept: [...wanted], decline: decline.map((i) => i.n) });
      if (left.length) say(left[0].why || stale, { wrong: true });
    });
  const tracked = async () => {
    const to = await choosePlace("Export with tracked changes", `${s.file_name} with changes`, "docx");
    if (!to) return;
    await ask("tracked", { id: s.id, to });
    say("Exported. Word shows these suggestions as tracked changes.");
  };
  const shown = all || s.items.length <= 6 ? s.items : s.items.slice(0, 5);
  return (
    <article className={`thread${focus ? " focus" : ""}`} onClick={onFocus}>
      <header>
        <Avatar name={who(s)} icon={!s.via ? undefined : s.reason === "link" ? "link" : "assistant"} />
        <div>
          <strong>{who(s)}</strong>
          <time dateTime={new Date(s.at).toISOString()}>{when(s.at)}</time>
        </div>
      </header>
      {!compact && <h3>{s.title}</h3>}
      {s.note && <p className="note-text">{s.note}</p>}
      <ol className="items">
        {shown.map((i) => (
          <li key={i.n} className={i.state}>
            {i.diff.slice(0, 4).map((d, k) => (
              <div key={k}>
                {go ? (
                  <button
                    type="button"
                    className="place"
                    onClick={(e) => {
                      e.stopPropagation();
                      onFocus?.();
                      go(d.target);
                    }}
                  >
                    {d.place}
                  </button>
                ) : (
                  <span className="place">{d.place}</span>
                )}
                <Difference change={d} />
              </div>
            ))}
            {i.diff.length > 4 && <p className="hint">And {count(i.diff.length - 4, "more change")}</p>}
            {i.state === "stale" && <p className="wrong">{i.note || stale}</p>}
            {i.state === "open" && open.length > 1 && (
              <span className="choose">
                <Tool icon="check" label="Accept" disabled={busy} onClick={() => void decide([i], [])} />
                <Tool icon="close" label="Decline" disabled={busy} onClick={() => void decide([], [i])} />
              </span>
            )}
            {(i.state === "accepted" || i.state === "declined") && <span className="done">{i.state === "accepted" ? "Accepted" : "Declined"}</span>}
          </li>
        ))}
      </ol>
      {shown.length < s.items.length && (
        <Button look="quiet" onClick={() => setAll(true)}>
          Show all {s.items.length}
        </Button>
      )}
      <Wrong>{error}</Wrong>
      <footer>
        <Button look="primary" busy={busy} onClick={() => void decide(open, [])}>
          {open.length > 1 ? "Accept all" : "Accept"}
        </Button>
        <Button busy={busy} onClick={() => void decide([], open)}>
          {open.length > 1 ? "Decline all" : "Decline"}
        </Button>
        {s.kind === "docx" && !compact && <Tool icon="download" label="Export with tracked changes" onClick={() => void tracked().catch(sayWrong)} />}
      </footer>
    </article>
  );
}

export function Suggestions<V>({ file, desk, go, tracked }: { file: OpenFile<V>; desk: Desk; go: (t: string) => void; tracked?: ReactNode }) {
  const [busy, setBusy] = useState(false);
  const list = desk.suggestions;
  const acceptAll = async () => {
    setBusy(true);
    try {
      let left = 0;
      // Oldest first, since later ones may build on them.
      for (const s of [...list].sort((a, b) => a.at - b.at)) left += (await ask<unknown[]>("decide", { id: s.id, accept: s.items.filter((i) => i.state === "open").map((i) => i.n), decline: [] })).length;
      say(left ? `${count(left, "change")} no longer fit and ${left === 1 ? "is" : "are"} still here.` : "All suggestions are in the file.");
    } catch (e) {
      say(message(e), { wrong: true });
    }
    setBusy(false);
  };
  return (
    <div className="panel-body">
      {tracked}
      {list.length > 1 && (
        <Button busy={busy} onClick={() => void acceptAll()}>
          Accept all {list.length} suggestions
        </Button>
      )}
      {list.map((s) => (
        <Review key={s.id} s={s} focus={desk.focus === s.id} onFocus={() => desk.setFocus(s.id)} go={go} />
      ))}
      {!list.length && !tracked && (
        <Empty
          title="Nothing to review"
          action={
            file.mode === "edit" ? (
              <Button icon="changes" onClick={() => void file.setMode("suggest")}>
                Start suggesting
              </Button>
            ) : undefined
          }
        >
          Changes suggested by an assistant, by a linked spreadsheet or by you wait here until you accept or decline them.
        </Empty>
      )}
      {!list.length && tracked && <p className="hint">No other suggestions.</p>}
    </div>
  );
}
