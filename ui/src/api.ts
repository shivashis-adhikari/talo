import { convertFileSrc, invoke, isTauri } from "@tauri-apps/api/core";
import { emit, listen } from "@tauri-apps/api/event";
import { useCallback, useEffect, useRef, useState } from "react";

export class ApiError extends Error {
  code: string;
  constructor(code: string, message: string) {
    super(message);
    this.code = code;
  }
}
export const message = (e: unknown) => (e instanceof Error ? e.message : "Something went wrong. Try again.");

/** True in the real app. While working on the interface it can also be opened in a browser, where
    `cargo run -p talo-library --example bridge` answers instead. That path is not in the built app. */
export const native = isTauri();
const bridge = import.meta.env.DEV && !native;

async function send<T>(command: string, args: Record<string, unknown>): Promise<T> {
  if (bridge) {
    const r = await fetch(`/bridge/${command}`, { method: "POST", body: JSON.stringify(args) });
    const data = await r.json();
    if (!r.ok) throw new ApiError(data.code, data.message);
    return data as T;
  }
  try {
    return await invoke<T>(command, args);
  } catch (e) {
    const f = e as { code?: string; message?: string };
    throw new ApiError(f?.code ?? "failed", f?.message ?? String(e));
  }
}

/** Asks the library, which knows every file, version, comment and link. */
export const ask = <T = unknown>(name: string, args: Record<string, unknown> = {}) => send<T>("ask", { name, args });
/** Asks the app itself for something this computer has to do, such as showing a file dialog. */
export const app = <T = unknown>(command: string, args: Record<string, unknown> = {}) => send<T>(command, args);

/** The address of a picture inside a file. `stamp` changes when the file was replaced from outside. */
export const media = (file: string, part: string, stamp = 0) => (bridge ? `/bridge/media/${file}/${encodeURIComponent(part)}?${stamp}` : `${convertFileSrc(`${file}/${part}`, "talo")}?${stamp}`);

export type Live = { kind: "go" | "file" | "changes" | "comments" | "links" | "info" | "overtaken" | "behind"; file: string; data: Record<string, unknown> };
const hearers = new Set<(e: Live) => void>();
const tell = (e: Live) => hearers.forEach((f) => f(e));
if (bridge) new EventSource("/bridge/live").onmessage = (m) => tell(JSON.parse(m.data));
else void listen<Live>("live", (e) => tell(e.payload));

/** What the two windows of a slide show tell each other. */
export type Cue = { file: string } & ({ say: "now"; slide: string; beat: number; forward: boolean; black: boolean; over: boolean } | { say: "ready" } | { say: "key"; key: string } | { say: "click" } | { say: "end" });
const line = native ? null : new BroadcastChannel("show");
export const cue = (c: Cue) => (native ? void emit("show", c) : line?.postMessage(c));
export function hearCues(f: (c: Cue) => void): () => void {
  if (!native) {
    const on = (e: MessageEvent<Cue>) => f(e.data);
    line?.addEventListener("message", on);
    return () => line?.removeEventListener("message", on);
  }
  const off = listen<Cue>("show", (e) => f(e.payload));
  return () => void off.then((stop) => stop());
}

/** Hears about everything that changes: edits, suggestions, comments, and files saved elsewhere. */
export function useLive(on: (e: Live) => void) {
  const handler = useRef(on);
  handler.current = on;
  useEffect(() => {
    const f = (e: Live) => handler.current(e);
    hearers.add(f);
    return () => void hearers.delete(f);
  }, []);
}

export type Loaded<T> = { data: T | null; error: string | null; reload: () => Promise<void>; set: (next: (now: T) => T) => void };

/** Asks a question and asks again whenever one of `kinds` happens. The last answer stays until a
    newer one arrives. Nothing is asked while `args` is null. */
export function useAsk<T>(name: string, args: Record<string, unknown> | null = {}, kinds: Live["kind"][] = [], file?: string): Loaded<T> {
  const key = args && `${name} ${JSON.stringify(args)}`;
  const [state, setState] = useState<{ key: string | null; data: T | null; error: string | null }>({ key: null, data: null, error: null });
  const turn = useRef(0);
  const reload = useCallback(async () => {
    if (key === null) return;
    const mine = ++turn.current;
    try {
      const data = await ask<T>(name, JSON.parse(key.slice(name.length + 1)));
      if (mine === turn.current) setState({ key, data, error: null });
    } catch (e) {
      if (mine === turn.current) setState((s) => ({ key, data: s.key === key ? s.data : null, error: message(e) }));
    }
  }, [key, name]);
  useEffect(() => {
    void reload();
    return () => void turn.current++;
  }, [reload]);
  const timer = useRef(0);
  useLive((e) => {
    if (e.kind !== "behind" && !(kinds.includes(e.kind) && (!file || !e.file || e.file === file))) return;
    clearTimeout(timer.current);
    timer.current = window.setTimeout(() => void reload(), 120);
  });
  useEffect(() => () => clearTimeout(timer.current), []);
  const set = useCallback((next: (now: T) => T) => setState((s) => (s.data === null ? s : { ...s, data: next(s.data) })), []);
  const same = state.key === key;
  return { data: same ? state.data : null, error: same ? state.error : null, reload, set };
}

/** Asks where to save, and returns null if the person changed their mind. */
export const choosePlace = (title: string, name: string, ending: string, folder?: string) => app<string | null>("choose_place", { title, name, ending, folder: folder ?? null });
/** Opens a file in its window. `target` is a paragraph, cell or shape to show. */
export const openFile = async (id: string, target?: string) => {
  if (bridge) return void window.open(`/?file=${id}&kind=${(await ask<{ kind: string }>("info", { id })).kind}${target ? `&go=${encodeURIComponent(target)}` : ""}`, id);
  await app("open_file", { id, target: target ?? null });
};
export const openLink = (url: string) => app("open_link", { url });
