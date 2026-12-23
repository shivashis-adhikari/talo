import { useSyncExternalStore } from "react";
import { ApiError, ask, message, type Live } from "../api";
import type { Change, FileInfo, Op, Opened, Saved } from "../types";
import { say, sayWrong } from "../ui/kit";
import { settle } from "./draft";

export type Mode = "edit" | "suggest";
type Answer<V> = Saved & { view?: V };

/** What Folio adds, because it keeps typing to itself until there is a pause. */
export type Typing = { pending: () => Op[]; flush: () => Promise<void>; undo: () => boolean; redo: () => boolean; reset: () => void; forget: () => void };

/** The same edit without the note of what it expects to find, so that it fits whatever is there. */
function freed({ base: _, ...op }: Op): Op {
  return Array.isArray(op.cells) ? ({ ...op, cells: op.cells.map(({ base: _, ...c }: { base?: string }) => c) } as Op) : (op as Op);
}

/** One open file: what the window shows, what is on its way to the library, and what is being
    suggested. Requests go one at a time, so an answer always fits what is on screen. */
export class OpenFile<V> {
  file!: FileInfo;
  view!: V;
  revision = 0;
  canUndo = false;
  canRedo = false;
  mode: Mode = "edit";
  sheet = 0;
  /** Goes up when the file was replaced from outside, so that pictures are loaded again. */
  stamp = 0;
  /** Suggestions made in this window that are not sent yet, and what they change. */
  draft: Op[] = [];
  draftChanges: Change[] = [];
  typing: Typing | null = null;
  /** The cell or text box being typed in, for Grid and Deck. `undo` says whether it took the key. */
  editing: { settle: () => Promise<void>; undo: (redo: boolean) => boolean } | null = null;
  ready = false;
  failed: string | null = null;
  readonly id: string;
  private undone: Op[] = [];
  private busy = 0;
  private queue: Promise<unknown> = Promise.resolve();
  private watchers = new Set<() => void>();
  private version = 0;
  private take: (now: V, a: Answer<V>) => V;

  constructor(id: string, take: (now: V, a: Answer<V>) => V) {
    this.id = id;
    this.take = take;
    void this.reload().catch((e) => {
      this.failed = message(e);
      this.changed();
    });
  }

  watch = (f: () => void) => {
    this.watchers.add(f);
    return () => void this.watchers.delete(f);
  };
  count = () => this.version;
  /** Whether every edit made so far has been answered. */
  get idle() {
    return this.busy === 0;
  }
  changed() {
    this.version++;
    this.watchers.forEach((f) => f());
  }
  get saving() {
    return this.busy > 0 || this.file?.unsaved || (this.mode === "edit" && !!this.typing?.pending().length);
  }

  /** Runs one thing after another. A failure is reported here, so callers only see null. */
  private next<T>(f: () => Promise<T>): Promise<T | null> {
    this.busy++;
    this.changed();
    const run = this.queue.then(f).catch((e) => {
      sayWrong(e);
      return null;
    });
    this.queue = run.finally(() => {
      this.busy--;
      this.changed();
    });
    return run;
  }

  private accept(a: Answer<V>) {
    this.revision = a.revision;
    this.canUndo = a.undo;
    this.canRedo = a.redo;
    this.view = this.take(this.view, a);
    this.file = { ...this.file, revision: a.revision, unsaved: true };
  }

  /** Loads the file again as it is now. */
  private async reload() {
    const a = await ask<Opened<V>>("open", { id: this.id, sheet: this.sheet });
    const outside = this.ready && a.file.updated_by !== this.file.updated_by;
    if (outside) this.stamp++;
    this.file = a.file;
    this.revision = a.revision;
    this.canUndo = a.undo;
    this.canRedo = a.redo;
    this.view = a.view;
    this.ready = true;
    this.failed = null;
    if (a.trouble) say(a.trouble, { wrong: true });
    if (this.draft.length) await this.preview();
    this.typing?.reset();
    this.changed();
  }
  refresh = () => this.next(() => this.reload());

  /** Saves edits, or adds them to the suggestion being written. `suggest` sends them as a
      suggestion of their own straight away. */
  async commit(what: Op[] | (() => Op[]), more: { suggest?: boolean; whole?: boolean; failed?: () => void } = {}): Promise<Answer<V> | null> {
    // Given as a function, the edits are worked out once the ones before them are in the file.
    const list = typeof what === "function" ? what : () => what;
    if (this.mode === "suggest" && !more.suggest) {
      const fits = await this.next(async () => {
        const ops = list();
        if (!ops.length) return true;
        this.draft = settle(this.draft, ops);
        this.undone = [];
        return this.preview();
      });
      if (!fits) more.failed?.();
      return null;
    }
    if (typeof what !== "function" && !what.length) return null;
    return this.next(async () => {
      const ops = list();
      if (!ops.length) return null;
      const had = this.revision;
      try {
        const a = await ask<Answer<V> | { outcome: "suggested" }>("edit", { id: this.id, ops, suggest: !!more.suggest, revision: had, sheet: this.sheet });
        if (a.outcome === "suggested") {
          say("Added to the suggestions for this file.");
          return null;
        }
        if (a.revision !== had + 1 || more.whole) await this.reload();
        else this.accept(a);
        return a;
      } catch (e) {
        if (!(e instanceof ApiError && e.code === "conflict")) {
          await this.reload();
          more.failed?.();
          throw e;
        }
        // An editor that types to itself works out in reset() which of its edits still fit.
        if (!this.typing) await this.lost(ops);
        await this.reload();
        return null;
      }
    });
  }

  /** Someone else changed the same thing first. Their version stays, and this one becomes a
      suggestion, so that nobody's work disappears. */
  lost = async (ops: Op[]) => {
    const loose = ops.map(freed);
    try {
      await ask("edit", { id: this.id, ops: loose, suggest: true, title: "Your version" });
      say("This was changed somewhere else at the same moment. Your version is saved as a suggestion, so nothing is lost.");
    } catch (e) {
      sayWrong(e);
    }
  };

  /** Shows the file as it would be with the unsent suggestions in it. Says whether all of them fit. */
  private async preview(): Promise<boolean> {
    let loose = false;
    let fits = true;
    while (this.draft.length) {
      try {
        const a = await ask<{ revision: number; changes: Change[]; view: V }>("try", { id: this.id, ops: this.draft, sheet: this.sheet });
        this.view = a.view;
        this.draftChanges = a.changes;
        return fits;
      } catch (e) {
        if (loose) {
          this.draft = this.draft.slice(0, -1);
          fits = false;
          sayWrong(e);
        } else this.draft = this.draft.map(freed);
        loose = true;
      }
    }
    this.draftChanges = [];
    this.view = (await ask<Opened<V>>("open", { id: this.id, sheet: this.sheet })).view;
    return fits;
  }

  /** Lets everything that is still being typed reach the library. */
  settle = async () => {
    await this.editing?.settle();
    await this.typing?.flush();
  };

  setMode = async (m: Mode) => {
    if (m === this.mode) return;
    await this.settle();
    if (this.unsent) await this.send();
    this.mode = m;
    this.changed();
  };
  get unsent() {
    return this.mode === "suggest" ? this.draft.length || (this.typing?.pending().length ?? 0) : 0;
  }

  /** Sends the suggestions written so far, to be accepted or declined later. */
  send = async (note = "") => {
    const ops = this.typing ? this.typing.pending() : this.draft;
    if (!ops.length) return true;
    const ok = await this.next(async () => {
      await ask("edit", { id: this.id, ops, suggest: true, note });
      this.draft = [];
      this.draftChanges = [];
      this.undone = [];
      this.typing?.forget();
      await this.reload();
      return true;
    });
    return !!ok;
  };
  discard = () => {
    this.draft = [];
    this.draftChanges = [];
    this.undone = [];
    this.typing?.forget();
    return this.next(() => this.reload());
  };

  undo = async () => {
    if (this.editing?.undo(false)) return;
    if (this.mode === "suggest") {
      if (this.typing) return void this.typing.undo();
      const last = this.draft.at(-1);
      if (!last) return;
      this.undone.push(last);
      this.draft = this.draft.slice(0, -1);
      return void (await this.next(() => this.preview()));
    }
    await this.typing?.flush();
    if (this.canUndo) await this.step("undo");
  };
  redo = async () => {
    if (this.editing?.undo(true)) return;
    if (this.mode === "suggest") {
      if (this.typing) return void this.typing.redo();
      const op = this.undone.pop();
      if (!op) return;
      this.draft = [...this.draft, op];
      return void (await this.next(() => this.preview()));
    }
    if (this.canRedo) await this.step("redo");
  };
  private step(which: "undo" | "redo") {
    return this.next(async () => {
      this.accept(await ask<Answer<V>>(which, { id: this.id, revision: this.revision, sheet: this.sheet }));
      this.typing?.reset();
    });
  }
  get undoable() {
    return this.mode === "suggest" ? this.draft.length > 0 || !!this.typing : this.canUndo || !!this.typing?.pending().length;
  }
  get redoable() {
    return this.mode === "suggest" ? this.undone.length > 0 || !!this.typing : this.canRedo;
  }

  /** Writes to disk now instead of in a moment. */
  save = async () => {
    await this.settle();
    await this.next(async () => {
      this.file = await ask<FileInfo>("save", { id: this.id });
    });
  };

  /** Sends whatever is not saved yet. Says whether all of it arrived. */
  finish = async (): Promise<boolean> => {
    await this.editing?.settle();
    if (this.mode === "suggest") await this.send();
    else await this.typing?.flush();
    await this.queue;
    return !this.typing?.pending().length && !this.draft.length;
  };

  heard = (e: Live) => {
    if (e.kind !== "behind" && e.file !== this.id) return;
    if (e.kind === "file" || e.kind === "behind") {
      void this.next(async () => {
        const now = e.kind === "file" ? Number(e.data.revision) : (await ask<FileInfo>("info", { id: this.id })).revision;
        if (now <= this.revision) return;
        await this.reload();
      });
    }
    if (e.kind === "info" || e.kind === "behind")
      void ask<FileInfo>("info", { id: this.id }).then(
        (f) => {
          this.file = f;
          this.changed();
        },
        () => {},
      );
    if (e.kind === "overtaken") say("Another program saved this file while you were editing. TALO loaded its version. Yours is in the version history.");
  };
}

/** Draws again whenever the file does something. */
export const useOpenFile = <V>(f: OpenFile<V>) => {
  useSyncExternalStore(f.watch, f.count);
  return f;
};
