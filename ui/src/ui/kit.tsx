import {
  createContext,
  useContext,
  useEffect,
  useId,
  useLayoutEffect,
  useRef,
  useState,
  useSyncExternalStore,
  type ButtonHTMLAttributes,
  type CSSProperties,
  type InputHTMLAttributes,
  type KeyboardEvent,
  type ReactNode,
type SyntheticEvent } from "react";
import { message } from "../api";
import { appOf, initials, keys, thing } from "../words";
import type { Kind } from "../types";
import { icons, type IconName } from "./icons";

export type { IconName };

export const Icon = ({ name, size = 20 }: { name: IconName; size?: number }) => (
  <span className="icon" style={{ "--size": `${size}px` } as CSSProperties} aria-hidden dangerouslySetInnerHTML={{ __html: icons[name] }} />
);

export const FileMark = ({ kind, size = 20 }: { kind: Kind; size?: number }) => <img className="mark" src={`/${appOf[kind]}.svg`} width={size} height={size} alt={thing[kind]} draggable={false} />;

/** The suite's name, set in the brand face. Used beside the mark and nowhere else. */
export const Wordmark = ({ app }: { app?: string }) => (
  <span className="wordmark">
    TALO{app && <span> {app}</span>}
  </span>
);

const hues = ["#3B5B8C", "#2F6F5E", "#8A4B2D", "#6A4C93", "#8C3B55", "#4F6228"];
export function Avatar({ name, size = 28, icon }: { name: string; size?: number; icon?: IconName }) {
  const hue = hues[[...name].reduce((n, c) => (n * 31 + c.charCodeAt(0)) >>> 0, 7) % hues.length];
  return (
    <span className="avatar" style={{ width: size, height: size, fontSize: size * 0.4, ...(icon ? { background: "var(--accent-soft)", color: "var(--accent-ink)" } : { background: hue }) }} aria-hidden>
      {icon ? <Icon name={icon} size={Math.round(size * 0.62)} /> : initials(name)}
    </span>
  );
}

// ------------------------------------------------------------------------------------- buttons

type ButtonProps = ButtonHTMLAttributes<HTMLButtonElement> & { look?: "primary" | "plain" | "quiet" | "danger"; icon?: IconName; busy?: boolean };
export function Button({ look = "plain", icon, busy, children, className = "", disabled, ...rest }: ButtonProps) {
  return (
    <button type="button" {...rest} disabled={disabled || busy} aria-busy={busy || undefined} className={`button ${look} ${className}`}>
      {icon && <Icon name={icon} />}
      {children}
    </button>
  );
}

export type ToolProps = ButtonHTMLAttributes<HTMLButtonElement> & { icon: IconName; label: string; shortcut?: string; on?: boolean; mixed?: boolean };
/** A button that is only an icon. The label shows on hover, along with the shortcut. */
export function Tool({ icon, label, shortcut, on, className = "", children, ...rest }: ToolProps) {
  return (
    <button type="button" aria-label={label} aria-pressed={on} data-tip={label} data-keys={shortcut && keys(shortcut)} {...rest} className={`tool ${className}`}>
      <Icon name={icon} />
      {children}
    </button>
  );
}

/** One tooltip for the whole app. It reads `data-tip` and `data-keys` from whatever is under the pointer. */
export function Tips() {
  const ref = useRef<HTMLDivElement>(null);
  useEffect(() => {
    const tip = ref.current;
    if (!tip) return;
    let timer = 0;
    let warm = 0;
    let owner: Element | null = null;
    const hide = () => {
      clearTimeout(timer);
      if (tip.matches(":popover-open")) {
        tip.hidePopover();
        warm = Date.now();
      }
      owner = null;
    };
    const show = (at: Element) => {
      const text = at.getAttribute("data-tip");
      if (!text || !at.isConnected) return;
      tip.replaceChildren(text);
      const shortcut = at.getAttribute("data-keys");
      if (shortcut) {
        const k = document.createElement("kbd");
        k.textContent = shortcut;
        tip.append(k);
      }
      tip.showPopover();
      const box = at.getBoundingClientRect();
      const size = tip.getBoundingClientRect();
      const below = box.bottom + 6 + size.height < innerHeight;
      tip.style.left = `${Math.max(6, Math.min(innerWidth - size.width - 6, box.left + box.width / 2 - size.width / 2))}px`;
      tip.style.top = `${below ? box.bottom + 6 : box.top - size.height - 6}px`;
    };
    const over = (e: Event) => {
      const at = e.target instanceof Element ? e.target.closest("[data-tip]") : null;
      if (at === owner) return;
      hide();
      if (!at || (e.type === "focusin" && !at.matches(":focus-visible"))) return;
      owner = at;
      timer = window.setTimeout(() => show(at), Date.now() - warm < 400 ? 60 : 550);
    };
    document.addEventListener("pointerover", over);
    document.addEventListener("focusin", over);
    document.addEventListener("pointerdown", hide, true);
    document.addEventListener("keydown", hide, true);
    document.addEventListener("scroll", hide, true);
    return () => {
      hide();
      document.removeEventListener("pointerover", over);
      document.removeEventListener("focusin", over);
      document.removeEventListener("pointerdown", hide, true);
      document.removeEventListener("keydown", hide, true);
      document.removeEventListener("scroll", hide, true);
    };
  }, []);
  return <div ref={ref} popover="manual" className="tip" role="tooltip" />;
}

// --------------------------------------------------------------------------------------- menus

const Close = createContext<() => void>(() => {});

/** A button that opens a small panel under itself. The browser handles Escape and clicks outside. */
export function Drop({ trigger, children, className = "", panel = "menu", align = "start", onOpen }: { trigger: (open: boolean) => ReactNode; children: ReactNode; className?: string; panel?: string; align?: "start" | "end"; onOpen?: () => void }) {
  const id = useId();
  const anchor = useRef<HTMLSpanElement>(null);
  const box = useRef<HTMLDivElement>(null);
  const [open, setOpen] = useState(false);
  const close = () => box.current?.hidePopover();
  const place = () => {
    const a = anchor.current?.querySelector("button")?.getBoundingClientRect();
    const el = box.current;
    if (!a || !el) return;
    el.style.maxHeight = "";
    // Measured from the left edge, where there is room for the longest line.
    el.style.left = "0";
    const size = el.getBoundingClientRect();
    const under = innerHeight - a.bottom - 12;
    const up = size.height > under && a.top > under;
    const left = align === "end" ? a.right - size.width : a.left;
    el.style.left = `${Math.max(8, Math.min(innerWidth - size.width - 8, left))}px`;
    el.style.top = up ? "" : `${a.bottom + 4}px`;
    el.style.bottom = up ? `${innerHeight - a.top + 4}px` : "";
    el.style.maxHeight = `${Math.max(160, up ? a.top - 12 : under)}px`;
  };
  useLayoutEffect(() => {
    if (open) place();
  });
  const move = (e: KeyboardEvent) => {
    const items = [...(box.current?.querySelectorAll<HTMLElement>("[role^=menuitem]:not(:disabled), [role=option]:not(:disabled)") ?? [])];
    if (!items.length || (e.target as HTMLElement).matches("input, textarea, select")) return;
    const at = items.indexOf(document.activeElement as HTMLElement);
    const next = { ArrowDown: at + 1, ArrowUp: at < 0 ? items.length - 1 : at - 1, Home: 0, End: items.length - 1 }[e.key];
    if (next === undefined) return;
    e.preventDefault();
    e.stopPropagation();
    items[(next + items.length) % items.length].focus();
  };
  return (
    <span className={`drop ${className}`} ref={anchor} onKeyDown={open ? move : undefined}>
      <span
        style={{ display: "contents" }}
        onClickCapture={(e) => {
          if ((e.target as HTMLElement).closest(":disabled")) return;
          if (open) close();
          else {
            box.current?.showPopover();
            if (e.detail === 0) requestAnimationFrame(() => box.current?.querySelector<HTMLElement>("[role^=menuitem]:not(:disabled)")?.focus());
          }
        }}
        onPointerDownCapture={(e) => {
          // Without this the click that should close the panel first closes it and then opens it again.
          if (open) e.preventDefault();
        }}
        aria-controls={id}
      >
        {trigger(open)}
      </span>
      <div
        id={id}
        ref={box}
        popover="auto"
        className={panel}
        role={panel === "menu" ? "menu" : undefined}
        onToggle={(e) => {
          const now = (e.nativeEvent as ToggleEvent).newState === "open";
          setOpen(now);
          if (now) onOpen?.();
        }}
      >
        {open && <Close.Provider value={close}>{children}</Close.Provider>}
      </div>
    </span>
  );
}
export const useClose = () => useContext(Close);

export type Item = { label: string; icon?: IconName; shortcut?: string; run?: () => void; on?: boolean; off?: boolean; danger?: boolean; hint?: string } | "line" | false | null | undefined;
export function Items({ items }: { items: Item[] }) {
  const close = useClose();
  return items.map((i, n) =>
    !i ? null : i === "line" ? (
      <hr key={n} />
    ) : (
      <button
        key={n}
        type="button"
        role={i.on === undefined ? "menuitem" : "menuitemcheckbox"}
        aria-checked={i.on}
        className={i.danger ? "danger" : undefined}
        disabled={i.off}
        onClick={() => {
          close();
          i.run?.();
        }}
      >
        <span className="lead">{i.on ? <Icon name="check" /> : i.icon && <Icon name={i.icon} />}</span>
        <span className="what">
          {i.label}
          {i.hint && <small>{i.hint}</small>}
        </span>
        {i.shortcut && <kbd>{keys(i.shortcut)}</kbd>}
      </button>
    ),
  );
}

export const MenuButton = ({ label, items, align, icon = "more", look }: { label: string; items: Item[]; align?: "start" | "end"; icon?: IconName; look?: ButtonProps["look"] }) => (
  <Drop align={align} trigger={(open) => (look ? <Button look={look} icon={icon} aria-expanded={open} aria-haspopup="menu">{label}</Button> : <Tool icon={icon} label={label} aria-expanded={open} aria-haspopup="menu" />)}>
    <Items items={items} />
  </Drop>
);

/** A menu at the pointer, for right-clicks. */
export function PointMenu({ at, items, onClose }: { at: { x: number; y: number } | null; items: Item[]; onClose: () => void }) {
  const box = useRef<HTMLDivElement>(null);
  useLayoutEffect(() => {
    const el = box.current;
    if (!el || !at) return;
    el.style.left = "0";
    el.showPopover();
    const size = el.getBoundingClientRect();
    el.style.left = `${Math.min(at.x, innerWidth - size.width - 8)}px`;
    el.style.top = `${Math.max(8, Math.min(at.y, innerHeight - size.height - 8))}px`;
    el.querySelector<HTMLElement>("button:not(:disabled)")?.focus();
  }, [at]);
  if (!at) return null;
  // The menu sits inside what was clicked, which must not take these clicks and keys for its own.
  const stop = (e: SyntheticEvent) => e.stopPropagation();
  return (
    <div
      ref={box}
      popover="auto"
      className="menu"
      role="menu"
      onToggle={(e) => (e.nativeEvent as ToggleEvent).newState === "closed" && onClose()}
      onPointerDown={stop}
      onMouseDown={stop}
      onDoubleClick={stop}
      onContextMenu={(e) => (e.preventDefault(), stop(e))}
      onKeyDown={(e) => (arrows(e, box.current), stop(e))}
    >
      <Close.Provider value={() => box.current?.hidePopover()}>
        <Items items={items} />
      </Close.Provider>
    </div>
  );
}
function arrows(e: KeyboardEvent, box: HTMLElement | null) {
  const items = [...(box?.querySelectorAll<HTMLElement>("button:not(:disabled)") ?? [])];
  const at = items.indexOf(document.activeElement as HTMLElement);
  const next = { ArrowDown: at + 1, ArrowUp: at - 1 }[e.key];
  if (next === undefined || !items.length) return;
  e.preventDefault();
  items[(next + items.length) % items.length].focus();
}

// ------------------------------------------------------------------------------------- dialogs

export function Dialog({ title, children, onClose, wide, className = "" }: { title: string; children: ReactNode; onClose: () => void; wide?: boolean; className?: string }) {
  const ref = useRef<HTMLDialogElement>(null);
  const id = useId();
  const before = useRef(document.activeElement);
  // Back to where the person was, so that they can go on typing.
  useEffect(() => () => void requestAnimationFrame(() => (before.current as HTMLElement | null)?.focus?.({ preventScroll: true })), []);
  useEffect(() => {
    const d = ref.current;
    if (!d || d.open) return;
    d.showModal();
    // The browser would start at the Close button. People come here to fill something in or say yes.
    d.querySelector<HTMLElement>(".body :is(input, textarea, select):not(:disabled), footer :is(.primary, .danger)")?.focus();
  }, []);
  return (
    <dialog
      ref={ref}
      aria-labelledby={id}
      className={`${wide ? "wide" : ""} ${className}`}
      onClose={onClose}
      onCancel={(e) => e.target !== e.currentTarget && e.stopPropagation()}
      onPointerDown={(e) => e.target === ref.current && ref.current.close()}
      onKeyDown={(e) => e.stopPropagation()}
    >
      <div className="sheet">
        <header>
          <h2 id={id}>{title}</h2>
          <Tool icon="close" label="Close" onClick={() => ref.current?.close()} />
        </header>
        {children}
      </div>
    </dialog>
  );
}

type Ask = { title: string; body: ReactNode; action: string; danger?: boolean; done: (yes: boolean) => void };
let asking: Ask | null = null;
const askers = new Set<() => void>();
const setAsking = (a: Ask | null) => {
  asking = a;
  askers.forEach((f) => f());
};
/** Asks before something that can't be taken back. */
export const confirm = (a: Omit<Ask, "done">) => new Promise<boolean>((done) => setAsking({ ...a, done }));
export function Asker() {
  const a = useSyncExternalStore(
    (f) => {
      askers.add(f);
      return () => askers.delete(f);
    },
    () => asking,
  );
  if (!a) return null;
  const end = (yes: boolean) => {
    setAsking(null);
    a.done(yes);
  };
  return (
    <Dialog title={a.title} onClose={() => end(false)}>
      <div className="body">{a.body}</div>
      <footer>
        <Button onClick={() => end(false)}>Cancel</Button>
        <Button look={a.danger ? "danger" : "primary"} onClick={() => end(true)}>
          {a.action}
        </Button>
      </footer>
    </Dialog>
  );
}

// -------------------------------------------------------------------------------------- fields

type FieldProps = InputHTMLAttributes<HTMLInputElement> & { label: string; hint?: ReactNode; error?: string | null };
export function Field({ label, hint, error, className = "", ...rest }: FieldProps) {
  const id = useId();
  return (
    <div className={`field ${className}`}>
      <label htmlFor={id}>{label}</label>
      <input id={id} aria-invalid={error ? true : undefined} aria-describedby={hint || error ? `${id}-note` : undefined} {...rest} />
      {(error || hint) && (
        <p id={`${id}-note`} className={error ? "wrong" : "hint"}>
          {error || hint}
        </p>
      )}
    </div>
  );
}

type CheckProps = Omit<InputHTMLAttributes<HTMLInputElement>, "type"> & { label: ReactNode; hint?: ReactNode; /** Only a part of what this box stands for is ticked. */ some?: boolean };
export function Check({ label, hint, some = false, ...rest }: CheckProps) {
  return (
    <label className="check">
      <input type="checkbox" ref={(el) => void (el && (el.indeterminate = some))} {...rest} />
      <span>
        {label}
        {hint && <small>{hint}</small>}
      </span>
    </label>
  );
}

export function Pick<T extends string>({ value, options, onChange, label, disabled }: { value: T; options: [T, string][]; onChange: (v: T) => void; label: string; disabled?: boolean }) {
  return (
    <span className="pick">
      <select value={value} aria-label={label} disabled={disabled} onChange={(e) => onChange(e.target.value as T)}>
        {options.map(([v, name]) => (
          <option key={v} value={v}>
            {name}
          </option>
        ))}
      </select>
      <Icon name="down" size={16} />
    </span>
  );
}

/** Runs something that can fail and keeps the button and the error message in step with it. */
export function useTask() {
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const run = async (f: () => Promise<unknown>) => {
    setBusy(true);
    setError(null);
    try {
      await f();
      return true;
    } catch (e) {
      setError(message(e));
      return false;
    } finally {
      setBusy(false);
    }
  };
  return { busy, error, run, setError };
}

export const Wrong = ({ children }: { children: ReactNode }) =>
  children ? (
    <p className="notice error" role="alert">
      <Icon name="error" />
      <span>{children}</span>
    </p>
  ) : null;

export const Empty = ({ title, children, action }: { title: string; children?: ReactNode; action?: ReactNode }) => (
  <div className="empty">
    <h3>{title}</h3>
    {children && <p>{children}</p>}
    {action}
  </div>
);

export const Waiting = ({ rows = 5 }: { rows?: number }) => (
  <div className="waiting" role="status" aria-label="Loading">
    {Array.from({ length: rows }, (_, i) => (
      <span key={i} style={{ width: `${[72, 58, 81, 64, 49, 76][i % 6]}%` }} />
    ))}
  </div>
);

// ------------------------------------------------------------------------------------- messages

type Toast = { id: number; text: ReactNode; wrong?: boolean; action?: { label: string; run: () => void } };
let toasts: Toast[] = [];
let next = 1;
const watchers = new Set<() => void>();
const setToasts = (t: Toast[]) => {
  toasts = t;
  watchers.forEach((f) => f());
};
const drop = (id: number) => setToasts(toasts.filter((t) => t.id !== id));
export function say(text: ReactNode, more: Omit<Toast, "id" | "text"> = {}) {
  const id = next++;
  setToasts([...toasts.filter((t) => t.text !== text).slice(-2), { id, text, ...more }]);
  setTimeout(() => drop(id), more.wrong || more.action ? 9000 : 4500);
}
export const sayWrong = (e: unknown) => say(message(e), { wrong: true });
export function Toasts() {
  const list = useSyncExternalStore(
    (f) => {
      watchers.add(f);
      return () => watchers.delete(f);
    },
    () => toasts,
  );
  const ref = useRef<HTMLDivElement>(null);
  useEffect(() => {
    // Shown again each time so that it sits above any open dialog.
    const el = ref.current;
    if (!el) return;
    if (el.matches(":popover-open")) el.hidePopover();
    if (list.length) el.showPopover();
  }, [list]);
  return (
    <div ref={ref} popover="manual" className="toasts" role="status" aria-live="polite">
      {list.map((t) => (
        <div key={t.id} className="toast">
          {t.wrong && <Icon name="error" />}
          <span>{t.text}</span>
          {t.action && (
            <button
              type="button"
              onClick={() => {
                drop(t.id);
                t.action?.run();
              }}
            >
              {t.action.label}
            </button>
          )}
          <button type="button" aria-label="Dismiss" className="x" onClick={() => drop(t.id)}>
            <Icon name="close" size={16} />
          </button>
        </div>
      ))}
    </div>
  );
}

