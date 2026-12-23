import { useEffect, useRef, useState } from "react";
import { ask } from "../api";
import type { Desk } from "../editor/Frame";
import type { Comment, FileInfo } from "../types";
import { Avatar, Button, confirm, Empty, MenuButton, useTask, Waiting, Wrong } from "../ui/kit";
import { exactly, isMod, when, who } from "../words";

function Write({ label, first = "", action, onSend, onCancel, autoFocus }: { label: string; first?: string; action: string; onSend: (body: string) => Promise<unknown>; onCancel?: () => void; autoFocus?: boolean }) {
  const [text, setText] = useState(first);
  const { busy, error, run } = useTask();
  const send = async () => {
    if (text.trim() && (await run(() => onSend(text)))) setText("");
  };
  return (
    <div className="write">
      <textarea
        value={text}
        rows={first || autoFocus ? 3 : 1}
        maxLength={5000}
        placeholder={label}
        aria-label={label}
        autoFocus={autoFocus}
        onChange={(e) => setText(e.target.value)}
        onKeyDown={(e) => {
          e.stopPropagation();
          if (e.key === "Enter" && isMod(e)) void send();
          if (e.key === "Escape") onCancel?.();
        }}
      />
      <Wrong>{error}</Wrong>
      {(text.trim() || onCancel) && (
        <div className="row end">
          {onCancel && <Button onClick={onCancel}>Cancel</Button>}
          <Button look="primary" busy={busy} disabled={!text.trim()} onClick={() => void send()}>
            {action}
          </Button>
        </div>
      )}
    </div>
  );
}

function One({ c, first, onEdited }: { c: Comment; first: boolean; onEdited: () => void }) {
  const [editing, setEditing] = useState(false);
  const { error, run } = useTask();
  const remove = async () => {
    if (await confirm({ title: "Delete this comment?", body: first ? "Its replies are deleted too." : "This can’t be undone.", action: "Delete", danger: true })) await run(() => ask("delete_comment", { id: c.id }));
  };
  return (
    <div className="said">
      <header>
        <Avatar name={who(c)} icon={c.via ? "assistant" : undefined} />
        <div>
          <strong>{who(c)}</strong>
          <time dateTime={new Date(c.at).toISOString()} title={exactly(c.at)}>
            {when(c.at)}
            {c.edited ? ", edited" : ""}
          </time>
        </div>
        <MenuButton align="end" label="More" items={[!c.via && { label: "Edit", icon: "edit", run: () => setEditing(true) }, { label: "Delete", icon: "bin", danger: true, run: () => void remove() }]} />
      </header>
      {editing ? (
        <Write
          label="Edit comment"
          first={c.body}
          action="Save"
          autoFocus
          onCancel={() => setEditing(false)}
          onSend={async (body) => {
            await ask("update_comment", { id: c.id, body, resolved: null });
            setEditing(false);
            onEdited();
          }}
        />
      ) : (
        <p>{c.body}</p>
      )}
      <Wrong>{error}</Wrong>
    </div>
  );
}

export function Comments({ file, desk, go, start }: { file: FileInfo; desk: Desk; go: (t: string) => void; start: () => void }) {
  const { data, error, reload } = desk.comments;
  const [resolved, setResolved] = useState(false);
  const focused = useRef<HTMLElement>(null);
  useEffect(() => void focused.current?.scrollIntoView({ block: "nearest", behavior: "smooth" }), [desk.focus]);
  if (error) return <Wrong>{error}</Wrong>;
  if (!data) return <Waiting />;
  const threads = data.filter((c) => !c.parent);
  const list = threads.filter((c) => resolved || !c.resolved);
  const closed = threads.length - threads.filter((c) => !c.resolved).length;
  const spot = desk.writing;
  return (
    <div className="panel-body">
      {spot && (
        <article className="thread focus">
          {spot.quote ? <blockquote>{spot.quote}</blockquote> : <span className="place">{spot.place}</span>}
          <Write
            label="Write a comment"
            action="Comment"
            autoFocus
            onCancel={() => desk.write(null)}
            onSend={async (body) => {
              const id = await ask<string>("comment", { id: file.id, target: spot.target, quote: spot.quote, body });
              await reload();
              desk.write(null);
              desk.setFocus(id);
            }}
          />
        </article>
      )}
      {!spot && (
        <Button icon="addComment" onClick={start}>
          Comment on the selection
        </Button>
      )}
      {list.map((c) => (
        <article key={c.id} ref={desk.focus === c.id ? focused : undefined} className={`thread${desk.focus === c.id ? " focus" : ""}${c.resolved ? " resolved" : ""}`} onClick={() => desk.setFocus(c.id)}>
          {c.quote && c.target && (
            <button type="button" className="quote" onClick={() => go(c.target)}>
              {c.quote}
            </button>
          )}
          <One c={c} first onEdited={() => void reload()} />
          {data
            .filter((r) => r.parent === c.id)
            .map((r) => (
              <One key={r.id} c={r} first={false} onEdited={() => void reload()} />
            ))}
          {c.resolved ? (
            <footer>
              <Button onClick={() => void ask("update_comment", { id: c.id, body: null, resolved: false })}>Reopen</Button>
            </footer>
          ) : (
            <>
              {desk.focus === c.id && <Write label="Reply" action="Reply" onSend={(body) => ask("comment", { id: file.id, parent: c.id, body })} />}
              <footer>
                <Button look="quiet" icon="done" onClick={() => void ask("update_comment", { id: c.id, body: null, resolved: true })}>
                  Mark as resolved
                </Button>
              </footer>
            </>
          )}
        </article>
      ))}
      {!list.length && !spot && <Empty title="No comments yet">Select some text, a cell or a shape and leave a note about it. Comments stay in TALO and are not written into the file.</Empty>}
      {closed > 0 && (
        <Button look="quiet" onClick={() => setResolved(!resolved)}>
          {resolved ? "Hide resolved" : `Show ${closed} resolved`}
        </Button>
      )}
    </div>
  );
}
