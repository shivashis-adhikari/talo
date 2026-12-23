import { useEffect, useState } from "react";
import { app } from "../api";
import type { Settings } from "../types";
import { Button, Pick, say, sayWrong } from "../ui/kit";
import { mac } from "../words";

type Start = { command: string; args: string[] };
const quoted = (s: string) => (/^[\w@%+=:,./\\-]+$/.test(s) ? s : `"${s.replace(/(["$`\\])/g, mac ? "\\$1" : "$1")}"`);
const line = (s: Start) => [s.command, ...s.args].map(quoted).join(" ");
const json = (s: Start) => JSON.stringify({ mcpServers: { talo: { command: s.command, args: s.args } } }, null, 2);

const assistants: Record<string, { name: string; how: string; text: (s: Start) => string; then: string }> = {
  code: { name: "Claude Code", how: "Run this once in a terminal:", text: (s) => `claude mcp add --scope user talo -- ${line(s)}`, then: "Start Claude Code again and ask it to list your TALO files." },
  desktop: { name: "Claude desktop app", how: "In Claude, open Settings, then Developer, then Edit Config, and add this to the file:", text: json, then: "If the file already lists other servers, add only the part named “talo”. Then quit Claude and open it again." },
  codex: { name: "Codex", how: "Run this once in a terminal:", text: (s) => `codex mcp add talo -- ${line(s)}`, then: "Start Codex again and ask it to list your TALO files." },
  gemini: { name: "Gemini CLI", how: "Run this once in a terminal:", text: (s) => `gemini mcp add --scope user talo ${line(s)}`, then: "Start Gemini CLI again and ask it to list your TALO files." },
  other: { name: "Another assistant", how: "Any assistant that can start a local MCP server works. Most take settings in this form:", text: json, then: "Some assistants use a different heading than “mcpServers”. Their own help says which." },
};

/** Shows how to connect each assistant, with the text to copy. */
export function Connect() {
  const [which, setWhich] = useState("code");
  const [start, setStart] = useState<Start | null>(null);
  useEffect(() => void app<Start>("assistant_command").then(setStart, sayWrong), []);
  const a = assistants[which];
  // Opened from the disk image or straight from Downloads, the app has a place that won't last.
  const passing = start && /^\/Volumes\/|\/AppTranslocation\//.test(start.command);
  const text = start ? a.text(start) : "";
  if (passing) return <p className="notice">Move TALO to the Applications folder and open it from there. Then come back to Settings to connect an assistant.</p>;
  return (
    <div className="connect">
      <div className="row">
        <span className="label">Your assistant</span>
        <Pick label="Assistant to connect" value={which} options={Object.entries(assistants).map(([k, v]) => [k, v.name])} onChange={setWhich} />
      </div>
      <p>{a.how}</p>
      <pre tabIndex={0}>{text}</pre>
      <Button icon="copy" disabled={!text} onClick={() => void navigator.clipboard.writeText(text).then(() => say("Copied."), sayWrong)}>
        Copy
      </Button>
      <p className="hint">{a.then}</p>
    </div>
  );
}

/** Whether an assistant suggests or edits. */
export const WhoDecides = ({ value, onChange }: { value: Settings["assistants"]; onChange: (v: Settings["assistants"]) => void }) => (
  <fieldset>
    <legend className="label">When an assistant changes a file</legend>
    <label className="check">
      <input type="radio" name="assistants" checked={value === "suggest"} onChange={() => onChange("suggest")} />
      <span>
        Show it to me first
        <small>You accept or decline each change.</small>
      </span>
    </label>
    <label className="check">
      <input type="radio" name="assistants" checked={value === "edit"} onChange={() => onChange("edit")} />
      <span>
        Change it straight away
        <small>You can still undo it or go back to an earlier version.</small>
      </span>
    </label>
  </fieldset>
);
