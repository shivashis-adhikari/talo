import { useSyncExternalStore } from "react";

export type Theme = "system" | "light" | "dark";
const dark = matchMedia("(prefers-color-scheme: dark)");
const listeners = new Set<() => void>();
export const theme = () => (localStorage.getItem("theme") as Theme | null) ?? "system";
function show() {
  const t = theme();
  document.documentElement.dataset.theme = t === "dark" || (t === "system" && dark.matches) ? "dark" : "light";
  listeners.forEach((f) => f());
}
dark.addEventListener("change", show);
export function setTheme(t: Theme) {
  localStorage.setItem("theme", t);
  show();
}
export const useTheme = () =>
  useSyncExternalStore((f) => {
    listeners.add(f);
    return () => listeners.delete(f);
  }, theme);
show();
