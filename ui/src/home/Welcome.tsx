import { useState } from "react";
import { app, ask, type Loaded } from "../api";
import type { Settings } from "../types";
import { Button, Dialog, Field, FileMark, sayWrong } from "../ui/kit";
import { Connect, WhoDecides } from "./Assistant";

/** Shown once, the first time TALO is opened. Everything in it is also in Settings. With `only`, just
    the part about assistants, from the Help menu. */
export function Welcome({ settings, only, onClose }: { settings: Loaded<Settings>; only: boolean; onClose: () => void }) {
  const s = settings.data;
  const [second, setSecond] = useState(only);
  const [name, setName] = useState<string | null>(null);
  if (!s) return null;
  const put = (key: string, value: string) => ask("set", { key, value }).then(settings.reload, sayWrong);
  const close = () => {
    if (!s.welcomed) void put("welcomed", "true");
    onClose();
  };
  const next = () => {
    const n = name?.trim();
    if (n && n !== s.name) void put("name", n);
    setSecond(true);
  };
  return (
    <Dialog key={String(second)} title={second ? "Connect your AI assistant" : "Welcome to TALO"} onClose={close} className="welcome">
      {second ? (
        <div className="body">
          <p>If you use Claude, Codex, Gemini or another assistant, it can read your files and work on them with you. {only ? "" : "You can skip this and do it later in Settings."}</p>
          <Connect />
          <WhoDecides value={s.assistants} onChange={(v) => void put("assistants", v)} />
          <p className="hint">TALO sends nothing anywhere. What an assistant reads goes to the company that runs it.</p>
        </div>
      ) : (
        <div className="body">
          <ul>
            <li>
              <FileMark kind="docx" size={34} />
              <span>
                <b>Folio</b> for documents
              </span>
            </li>
            <li>
              <FileMark kind="xlsx" size={34} />
              <span>
                <b>Grid</b> for spreadsheets
              </span>
            </li>
            <li>
              <FileMark kind="pptx" size={34} />
              <span>
                <b>Deck</b> for presentations
              </span>
            </li>
          </ul>
          <p>They open and save ordinary Word, Excel and PowerPoint files. Your work stays on this computer.</p>
          <Field label="Your name" value={name ?? s.name} maxLength={80} autoComplete="off" hint="Shown next to your changes, comments and suggestions." onChange={(e) => setName(e.target.value)} onKeyDown={(e) => e.key === "Enter" && next()} />
          <div>
            <span className="label">New files are saved in</span>
            <div className="row">
              <code className="path">{s.folder}</code>
              <Button onClick={() => void app<string | null>("choose_folder").then((f) => (f ? put("folder", f) : undefined), sayWrong)}>Change…</Button>
            </div>
          </div>
        </div>
      )}
      <footer>
        {second && !only && (
          <span className="start">
            <Button onClick={() => setSecond(false)}>Back</Button>
          </span>
        )}
        <Button look="primary" onClick={second ? close : next}>
          {only ? "Done" : second ? "Start Using TALO" : "Next"}
        </Button>
      </footer>
    </Dialog>
  );
}
