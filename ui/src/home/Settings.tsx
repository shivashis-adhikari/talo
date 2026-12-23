import { useState } from "react";
import { app, ask, choosePlace, type Loaded } from "../api";
import { setTheme, useTheme, type Theme } from "../theme";
import type { Settings as All } from "../types";
import { Button, Check, confirm, Field, Icon, Pick, say, sayWrong, useTask, Waiting, Wrong } from "../ui/kit";
import { bytes, count, mac } from "../words";
import { Connect, WhoDecides } from "./Assistant";

function Past({ all, reload }: { all: All; reload: () => Promise<void> }) {
  const [days, setDays] = useState("365");
  const [checked, setChecked] = useState<{ sound: boolean; entries?: number; files?: number; why?: string } | null>(null);
  const { busy, error, run } = useTask();
  return (
    <>
      <p>
        Every version of every file you open is kept on this computer. They take up {bytes(all.stored)} in <code>{all.library}</code>.
      </p>
      <div className="row">
        <Pick
          label="Which versions to forget"
          value={days}
          onChange={setDays}
          options={[
            ["30", "Older than a month"],
            ["90", "Older than three months"],
            ["365", "Older than a year"],
          ]}
        />
        <Button
          busy={busy}
          onClick={async () => {
            if (!(await confirm({ title: "Forget old versions?", body: "You won’t be able to go back to them. The files themselves stay as they are.", action: "Forget Them", danger: true }))) return;
            void run(async () => {
              const n = await ask<number>("forget", { days: Number(days) });
              await reload();
              say(n ? `Forgot ${count(n, "old version")}.` : "There were no versions that old.");
            });
          }}
        >
          Forget these versions
        </Button>
      </div>
      <p className="hint">Versions you named and the newest version of each file are always kept.</p>
      <Wrong>{error}</Wrong>
      <div className="row">
        <Button icon="shield" onClick={() => void ask<NonNullable<typeof checked>>("verify").then(setChecked, sayWrong)}>
          Check the history
        </Button>
        <Button
          icon="download"
          onClick={() =>
            void choosePlace("Export the record", "TALO record", "json")
              .then(async (to) => {
                if (!to) return;
                await ask("export_record", { to, file: null });
                say("Exported.");
              })
              .catch(sayWrong)
          }
        >
          Export the record…
        </Button>
      </div>
      {checked &&
        (checked.sound ? (
          <p className="notice good" role="status">
            <Icon name="done" />
            <span>
              Nothing was changed behind TALO’s back. {count(checked.entries ?? 0, "entry", "entries")} and {count(checked.files ?? 0, "file")} match.
            </span>
          </p>
        ) : (
          <Wrong>The history doesn’t match what TALO wrote. {checked.why}</Wrong>
        ))}
      <p className="hint">Each change is signed with a key kept on this computer, so an entry that was edited or removed later is found. It can’t prove anything against someone who has full use of this computer.</p>
    </>
  );
}

export function Settings({ settings }: { settings: Loaded<All> }) {
  const theme = useTheme();
  const s = settings.data;
  const [name, setName] = useState<string | null>(null);
  if (!s) return settings.error ? <Wrong>{settings.error}</Wrong> : <Waiting />;
  const put = (key: string, value: string) => ask("set", { key, value }).then(settings.reload, sayWrong);
  const saveName = () => {
    const n = name?.trim();
    setName(null);
    if (n && n !== s.name) void put("name", n);
  };
  return (
    <div className="settings">
      <section>
        <h2>You</h2>
        <div>
          <Field label="Your name" value={name ?? s.name} maxLength={80} autoComplete="off" hint="Shown next to your changes, comments and suggestions." onChange={(e) => setName(e.target.value)} onBlur={saveName} onKeyDown={(e) => e.key === "Enter" && e.currentTarget.blur()} />
        </div>
      </section>
      <section>
        <h2>Files</h2>
        <div>
          <span className="label">New files are saved in</span>
          <div className="row">
            <code className="path">{s.folder}</code>
            <Button onClick={() => void app<string | null>("choose_folder").then((f) => (f ? put("folder", f) : undefined), sayWrong)}>Change…</Button>
          </div>
          <p className="hint">They are ordinary Word, Excel and PowerPoint files. Files you open from elsewhere stay where they are.</p>
        </div>
      </section>
      <section>
        <h2>Appearance</h2>
        <div>
          <div className="row">
            <Pick
              label="Appearance"
              value={theme}
              onChange={(t: Theme) => setTheme(t)}
              options={[
                ["system", mac ? "Same as the Mac" : "Same as the system"],
                ["light", "Light"],
                ["dark", "Dark"],
              ]}
            />
          </div>
          <p className="hint">Pages, sheets and slides keep their own colours.</p>
        </div>
      </section>
      <section>
        <h2>AI assistants</h2>
        <div>
          <p>An assistant you already use can read and change files in TALO. TALO has no assistant of its own and sends nothing anywhere. What the assistant reads goes to the company that runs it.</p>
          <WhoDecides value={s.assistants} onChange={(v) => void put("assistants", v)} />
          <Check checked={s.assistants_open} onChange={(e) => void put("assistants_open", String(e.target.checked))} label="Let assistants open other files on this computer" hint="Otherwise they only see files you have opened in TALO." />
          <Connect />
        </div>
      </section>
      <section>
        <h2>History</h2>
        <div>
          <Past all={s} reload={settings.reload} />
        </div>
      </section>
    </div>
  );
}
