import { CheckMenuItem, Menu, MenuItem, PredefinedMenuItem, Submenu } from "@tauri-apps/api/menu";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { useEffect, useRef } from "react";
import { app, native } from "../api";
import { Drop, Items, say, type Item } from "../ui/kit";
import { isMod, keys, mac } from "../words";

export type MenuList = { label: string; items: Item[] }[];
type Entry = Exclude<Item, "line" | false | null | undefined>;
const entries = (m: MenuList) => m.flatMap((x) => x.items).filter((i): i is Entry => !!i && i !== "line");

/** `mod+shift+z` against a key press. Letters and digits go by their place on the keyboard,
    because Option changes what they type on a Mac. */
export function pressed(shortcut: string, e: KeyboardEvent): boolean {
  const parts = shortcut.split("+");
  const key = parts.pop() || "+";
  if (parts.includes("mod") !== isMod(e) || parts.includes("shift") !== e.shiftKey || parts.includes("alt") !== e.altKey) return false;
  if (mac && e.ctrlKey) return false;
  if (/^[a-z]$/.test(key)) return e.altKey ? e.code === `Key${key.toUpperCase()}` : e.key.toLowerCase() === key;
  if (/^[0-9]$/.test(key)) return e.code === `Digit${key}`;
  if (key === "enter") return e.key === "Enter";
  if (key === "delete") return e.key === "Backspace" || e.key === "Delete";
  return e.key === key || (e.altKey && e.code === ({ "\\": "Backslash", "[": "BracketLeft", "]": "BracketRight" } as Record<string, string>)[key]) || (key === "=" && e.key === "+") || e.key.toLowerCase() === key;
}

const accelerator = (s: string) =>
  s
    .split("+")
    .map((k) => ({ mod: "CmdOrCtrl", shift: "Shift", alt: "Alt", enter: "Enter", delete: "Backspace" })[k] ?? k.toUpperCase())
    .join("+");

async function build(menus: MenuList): Promise<Menu> {
  const line = () => PredefinedMenuItem.new({ item: "Separator" });
  const own = (item: "Cut" | "Copy" | "Paste" | "SelectAll" | "Hide" | "HideOthers" | "ShowAll" | "Services" | "Minimize" | "Fullscreen") => PredefinedMenuItem.new({ item });
  const custom = (i: Entry) => {
    const o = { text: i.label, enabled: !i.off, accelerator: i.shortcut && accelerator(i.shortcut), action: () => i.run?.() };
    return i.on === undefined ? MenuItem.new(o) : CheckMenuItem.new({ ...o, checked: i.on });
  };
  const list = async (items: Item[]) => {
    const kept = items.filter((i) => i).filter((i, n, all) => i !== "line" || (n > 0 && all[n - 1] !== "line" && n < all.length - 1));
    return Promise.all(kept.map((i) => (i === "line" ? line() : custom(i as Entry))));
  };
  const suite = await Submenu.new({
    text: "TALO",
    items: await Promise.all([
      PredefinedMenuItem.new({ item: { About: { name: "TALO", copyright: "Apache License 2.0" } }, text: "About TALO" }),
      line(),
      MenuItem.new({ text: "Settings…", accelerator: "CmdOrCtrl+,", action: () => void app("open_home", { page: "settings" }) }),
      line(),
      own("Services"),
      line(),
      own("Hide"),
      own("HideOthers"),
      own("ShowAll"),
      line(),
      MenuItem.new({ text: "Quit TALO", accelerator: "CmdOrCtrl+Q", action: () => void app("quit") }),
    ]),
  });
  const subs = await Promise.all(
    menus.map(async (m) => {
      const items = await list(m.items);
      // The system has to provide these four, or the keyboard shortcuts for them stop working.
      const edit = m.label === "Edit" ? [await line(), await own("Cut"), await own("Copy"), await own("Paste"), await own("SelectAll")] : [];
      const cut = m.label === "Edit" ? m.items.filter((i) => i).indexOf("line") : -1;
      return Submenu.new({ text: m.label, items: cut < 0 ? [...items, ...edit] : [...items.slice(0, cut), ...edit, ...items.slice(cut)] });
    }),
  );
  const window = await Submenu.new({ text: "Window", items: [await own("Minimize"), await own("Fullscreen"), await line(), await MenuItem.new({ text: "Show Start Window", accelerator: "CmdOrCtrl+Shift+H", action: () => void app("open_home", { page: null }) })] });
  await window.setAsWindowsMenuForNSApp().catch(() => {});
  return Menu.new({ items: [suite, ...subs, window] });
}

/** Makes every shortcut shown in the menus work, and on a Mac puts the menus in the menu bar. */
export function useMenus(menus: MenuList) {
  const now = useRef(menus);
  now.current = menus;
  useEffect(() => {
    const down = (e: KeyboardEvent) => {
      if (e.defaultPrevented || e.isComposing) return;
      const hit = entries(now.current).find((i) => i.shortcut && pressed(i.shortcut, e));
      if (!hit) return;
      // In a comment, a search or a dialog, undo and the like are about the text being typed there.
      if ((e.target as Element).closest?.("dialog, .panel, .find, .bar") && (e.target as Element).matches("input, textarea") && /^mod\+(shift\+)?[abiuzy]$/.test(hit.shortcut ?? "")) return;
      e.preventDefault();
      if (!hit.off) hit.run?.();
    };
    window.addEventListener("keydown", down);
    return () => window.removeEventListener("keydown", down);
  }, []);

  const shape = JSON.stringify(menus.map((m) => [m.label, m.items.map((i) => (i && i !== "line" ? [i.label, i.on, i.off] : i || 0))]));
  useEffect(() => {
    if (!native || !mac) return;
    // Actions look themselves up when chosen, so they always see the newest state of the window.
    const live: MenuList = now.current.map((m, a) => ({ label: m.label, items: m.items.map((i, b) => (i && i !== "line" ? { ...i, run: () => (now.current[a]?.items[b] as Entry | undefined)?.run?.() } : i)) }));
    let gone = false;
    const timer = setTimeout(async () => {
      const menu = await build(live);
      const set = async () => {
        if (!gone && document.hasFocus()) await menu.setAsAppMenu();
      };
      await set();
      window.addEventListener("focus", set);
      stop = () => window.removeEventListener("focus", set);
      if (gone) stop();
    }, 80);
    let stop = () => {};
    return () => {
      gone = true;
      clearTimeout(timer);
      stop();
    };
  }, [shape]);
}

/** Pastes into whatever has the cursor, as if the keys had been pressed. */
export async function paste() {
  const into = document.activeElement;
  try {
    const data = new DataTransfer();
    for (const item of await navigator.clipboard.read())
      for (const type of item.types) {
        const blob = await item.getType(type);
        if (type.startsWith("text/")) data.setData(type, await blob.text());
        else if (type.startsWith("image/")) data.items.add(new File([blob], "Picture", { type }));
      }
    const free = into?.dispatchEvent(new ClipboardEvent("paste", { clipboardData: data, bubbles: true, cancelable: true }));
    if (free) document.execCommand("insertText", false, data.getData("text/plain"));
  } catch {
    say(`Press ${keys("mod+v")} to paste.`);
  }
}
/** Not part of the menus themselves: a Mac has its own, and the keys must stay the browser's. */
const clipboard: Item[] = [
  "line",
  { label: "Cut", icon: "cut", shortcut: "mod+x", run: () => document.execCommand("cut") },
  { label: "Copy", icon: "copy", shortcut: "mod+c", run: () => document.execCommand("copy") },
  { label: "Paste", icon: "paste", shortcut: "mod+v", run: () => void paste() },
];

/** The menus inside the window, for Windows and Linux. */
export const MenuRow = ({ menus }: { menus: MenuList }) =>
  mac && native ? null : (
    <nav className="menus" aria-label="Menus">
      {menus.map((m) => (
        <Drop
          key={m.label}
          trigger={(open) => (
            <button type="button" aria-haspopup="menu" aria-expanded={open} onMouseDown={(e) => e.preventDefault()}>
              {m.label}
            </button>
          )}
        >
          <Items items={m.label === "Edit" ? [...m.items.slice(0, 2), ...clipboard, ...m.items.slice(2)] : m.items} />
        </Drop>
      ))}
    </nav>
  );

export const setTitle = (title: string) => {
  document.title = title;
  if (native) void getCurrentWindow().setTitle(title);
};
export const closeWindow = () => (native ? getCurrentWindow().close() : undefined);
export const setFullScreen = (on: boolean) => (native ? getCurrentWindow().setFullscreen(on) : on ? document.documentElement.requestFullscreen() : document.fullscreenElement ? document.exitFullscreen() : undefined);
