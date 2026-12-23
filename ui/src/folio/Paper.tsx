import { useEffect, useId, useLayoutEffect, useMemo, useRef, useState } from "react";
import type { DocView } from "../types";
import type { OpenFile } from "../editor/file";
import { styleSheet } from "./fonts";
import { px, type Pages } from "./pages";
import { Writer } from "./writer";

type Hooks = Omit<ConstructorParameters<typeof Writer>[3], "pages">;

/** The pages of a document. With `file` they can be edited, without it they only show `data`. */
export function Paper({ id, data, file, zoom, hooks, onWriter, onPages, hidden }: { id: string; data: DocView; file?: OpenFile<DocView>; zoom: number; hooks: Hooks; onWriter?: (w: Writer | null) => void; onPages?: (n: number) => void; hidden?: boolean }) {
  const host = useRef<HTMLDivElement>(null);
  const made = useRef<Writer | null>(null);
  const [pages, setPages] = useState<Pages>({ count: 1, notes: [[]] });
  const scope = `p${useId().replace(/\W/g, "")}`;
  const now = useRef({ hooks, onPages });
  now.current = { hooks, onPages };
  const first = useRef(data);

  useLayoutEffect(() => {
    if (!host.current) return;
    const w = new Writer(
      host.current,
      id,
      first.current,
      {
        pages: (p) => {
          setPages(p);
          now.current.onPages?.(p.count);
        },
        picture: (f) => now.current.hooks.picture?.(f),
        table: (r) => now.current.hooks.table?.(r),
        addRow: (at) => now.current.hooks.addRow?.(at),
        pressed: (x) => now.current.hooks.pressed?.(x),
      },
      file,
    );
    made.current = w;
    if (file) file.typing = w;
    onWriter?.(w);
    return () => {
      if (file) file.typing = null;
      onWriter?.(null);
      w.destroy();
    };
    // The writer lives as long as this page stack does. Newer versions arrive through reset().
  }, [id, file]);

  const page = data.page;
  useEffect(() => void made.current?.view.dom.dispatchEvent(new Event("repaginate")), [page, hidden]);
  const css = useMemo(() => styleSheet(data.styles, `.${scope}`), [data.styles, scope]);
  const [w, h] = [px(page.width), px(page.height)];
  const z = zoom / 100;
  const side = { paddingLeft: `${page.left}pt`, paddingRight: `${page.right}pt` };
  const total = `calc(${pages.count} * ${h}px + ${pages.count - 1} * var(--page-gap))`;
  return (
    <div className="zoomed" hidden={hidden} style={{ width: w * z, height: `calc((${total}) * ${z})` }}>
      <style>{`${css}\n@page{size:${page.width}pt ${page.height}pt;margin:0}`}</style>
      <div className={`stack ${scope}`} style={{ width: w, height: total, transform: `scale(${z})` }}>
        {pages.notes.map((notes, i) => (
          <div key={i} className="leaf" style={{ height: h, top: `calc(${i} * (${h}px + var(--page-gap)))` }}>
            {page.header && (
              <div className="running" style={{ ...side, top: `${Math.min(36, page.top / 2)}pt` }}>
                {page.header}
              </div>
            )}
            {notes.length > 0 && (
              <div className="notes" style={{ left: `${page.left}pt`, right: `${page.right}pt`, bottom: `${page.bottom}pt` }}>
                {notes.map((n) => (
                  <p key={n} className="note">
                    <sup>{n}</sup> {data.footnotes[n]}
                  </p>
                ))}
              </div>
            )}
            {(page.footer || page.page_numbers) && (
              <div className="running foot" style={{ ...side, bottom: `${Math.min(36, page.bottom / 2)}pt` }}>
                <span>{page.footer}</span>
                {page.page_numbers && <span className="number">{i + 1}</span>}
              </div>
            )}
          </div>
        ))}
        <div className="paper" ref={host} style={{ "--top": `${page.top}pt`, "--right": `${page.right}pt`, "--bottom": `${page.bottom}pt`, "--left": `${page.left}pt`, "--full": total } as React.CSSProperties} />
      </div>
    </div>
  );
}
