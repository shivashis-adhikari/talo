import { useState } from "react";
import { ask, choosePlace, useAsk } from "../api";
import type { Desk } from "../editor/Frame";
import type { OpenFile } from "../editor/file";
import type { Change, Entry, Version } from "../types";
import { Button, Dialog, Empty, Field, Icon, MenuButton, say, sayWrong, useTask, Waiting, Wrong } from "../ui/kit";
import { count, dayOf, exactly, timeOf, who } from "../words";
import { Difference } from "./Suggestions";

export function History<V>({ file, desk }: { file: OpenFile<V>; desk: Desk }) {
  const { data, error, reload } = useAsk<Version[]>("history", { id: file.id }, ["file"], file.id);
  const [naming, setNaming] = useState<Version | null>(null);
  const [proof, setProof] = useState(false);
  if (error) return <Wrong>{error}</Wrong>;
  if (!data) return <Waiting />;
  const open = async (v: Version) => {
    if (v.number === data[0].number) return desk.setVersion(null);
    await file.settle();
    desk.setVersion({ of: v, view: await ask("version", { id: file.id, number: v.number, sheet: 0 }) });
  };
  const days = new Map<string, Version[]>();
  for (const v of data) days.set(dayOf(v.at), [...(days.get(dayOf(v.at)) ?? []), v]);
  const at = desk.version?.of.number ?? data[0]?.number;
  return (
    <div className="panel-body versions">
      {[...days].map(([day, list]) => (
        <section key={day}>
          <h3>{day}</h3>
          <ol>
            {list.map((v) => (
              <li key={v.number} aria-current={v.number === at || undefined}>
                <button type="button" onClick={() => void open(v).catch(sayWrong)}>
                  <time dateTime={new Date(v.at).toISOString()} title={exactly(v.at)}>
                    {timeOf(v.at)}
                  </time>
                  <span>
                    {v.label && <b>{v.label}</b>}
                    {v.number === data[0].number && !v.label ? "Current version" : v.summary}
                    <small>{who(v)}</small>
                  </span>
                </button>
                <MenuButton align="end" label="More" items={[{ label: v.label ? "Rename version" : "Name this version", icon: "edit", run: () => setNaming(v) }]} />
                {v.number === at && <Changes id={file.id} number={v.number} />}
              </li>
            ))}
          </ol>
        </section>
      ))}
      {!data.length && <Empty title="No versions yet">Versions appear here as the file changes.</Empty>}
      <Button icon="shield" onClick={() => setProof(true)}>
        Show how this was made
      </Button>
      {naming && (
        <NameVersion
          id={file.id}
          v={naming}
          onClose={() => {
            setNaming(null);
            void reload();
          }}
        />
      )}
      {proof && <Proof id={file.id} name={file.file.name} onClose={() => setProof(false)} />}
    </div>
  );
}

function Changes({ id, number }: { id: string; number: number }) {
  const { data, error } = useAsk<Change[]>("compare", { id, number });
  if (error) return <p className="hint pad">{error}</p>;
  if (!data) return null;
  if (!data.length) return <p className="hint pad">{number === 1 ? "The first version." : "No changes to the text. Formatting or layout may differ."}</p>;
  return (
    <div className="changed">
      {data.slice(0, 12).map((c, i) => (
        <div key={i}>
          <span className="place">{c.place}</span>
          <Difference change={c} />
        </div>
      ))}
      {data.length > 12 && <p className="hint">And {count(data.length - 12, "more change")}</p>}
    </div>
  );
}

function NameVersion({ id, v, onClose }: { id: string; v: Version; onClose: () => void }) {
  const [label, setLabel] = useState(v.label ?? "");
  const { busy, error, run } = useTask();
  return (
    <Dialog title="Name this version" onClose={onClose}>
      <form
        onSubmit={async (e) => {
          e.preventDefault();
          if (await run(() => ask("label", { id, number: v.number, label }))) onClose();
        }}
      >
        <div className="body">
          <Field label="Name" value={label} maxLength={120} placeholder="For example: Handed in" onChange={(e) => setLabel(e.target.value)} hint="Named versions are never cleaned up." />
          <Wrong>{error}</Wrong>
        </div>
        <footer>
          <Button onClick={onClose}>Cancel</Button>
          <Button look="primary" type="submit" busy={busy}>
            Save
          </Button>
        </footer>
      </form>
    </Dialog>
  );
}

const did: Record<string, string> = {
  created: "Created the file",
  opened: "Opened the file in TALO for the first time",
  edited: "Edited",
  undid: "Took back an edit",
  redid: "Put an edit back",
  restored: "Went back to an earlier version",
  suggested: "Suggested changes",
  accepted: "Accepted suggestions",
  declined: "Declined suggestions",
  commented: "Commented",
  renamed: "Renamed or moved the file",
  changed_outside: "Changed in another program",
  updated: "Updated linked numbers",
  copied: "Made a copy",
  exported: "Exported",
};

/** The signed record of a file: who changed what and when, in a form others can check. */
function Proof({ id, name, onClose }: { id: string; name: string; onClose: () => void }) {
  const list = useAsk<Entry[]>("record", { file: id, before: null });
  const sound = useAsk<{ sound: boolean; entries?: number; why?: string }>("verify");
  const save = async () => {
    const to = await choosePlace("Save the record", `${name}, record`, "json");
    if (!to) return;
    await ask("export_record", { to, file: id });
    say("Saved. Anyone can check the signatures in it.");
  };
  const all = list.data ?? [];
  const typed = all.filter((e) => e.action === "edited" && !e.via).length;
  const helped = all.filter((e) => e.via).length;
  const outside = all.filter((e) => e.action === "changed_outside").length;
  return (
    <Dialog title="How this was made" wide onClose={onClose}>
      <div className="body">
        {sound.data &&
          (sound.data.sound ? (
            <p className="notice good">
              <Icon name="shield" />
              <span>This record is complete. Nothing in it was changed or removed after it was written.</span>
            </p>
          ) : (
            <Wrong>This record was tampered with. {sound.data.why}</Wrong>
          ))}
        <p>
          {list.data
            ? `${count(typed, "round")} of editing by hand, ${helped ? `${count(helped, "step")} with an assistant or a linked spreadsheet` : "none by an assistant"}${outside ? `, and ${count(outside, "change")} made in another program` : ""}.`
            : "Reading the record…"}
        </p>
        <Wrong>{list.error ?? sound.error}</Wrong>
        <ol className="record">
          {all.map((e) => {
            const changes = (e.detail.changes ?? []) as { place: string; before: string; after: string }[];
            const n = Number(e.detail.count ?? changes.length);
            return (
              <li key={e.seq}>
                <time dateTime={new Date(e.at).toISOString()}>{exactly(e.at)}</time>
                <div>
                  <b>{did[e.action] ?? e.action}</b>
                  <small>{who(e)}</small>
                  {changes.slice(0, 2).map((c, i) => (
                    <Difference key={i} change={{ target: "", ...c }} />
                  ))}
                  {n > 2 && <small>And {count(n - 2, "more change")}</small>}
                </div>
              </li>
            );
          })}
        </ol>
        <p className="hint">The record is signed on this computer. It shows what happened in TALO, step by step. It can’t show what someone did before the file was opened here.</p>
      </div>
      <footer>
        <Button className="start" icon="download" onClick={() => void save().catch(sayWrong)}>
          Save the record…
        </Button>
        <Button look="primary" onClick={onClose}>
          Done
        </Button>
      </footer>
    </Dialog>
  );
}
