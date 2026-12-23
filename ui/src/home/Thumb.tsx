import { memo } from "react";
import { useAsk } from "../api";
import { Around, aroundOf, SlidePicture } from "../deck/Slide";
import { Paper } from "../folio/Paper";
import { modelOf } from "../grid/cells";
import { PrintSheet } from "../grid/Print";
import type { BookView, DeckView, DocView, Kind } from "../types";
import { FileMark } from "../ui/kit";

/** A page, sheet or slide lying on a desk, drawn from the template itself. */
export const Thumb = memo(function Thumb({ kind, template }: { kind: Kind; template?: string }) {
  const { data } = useAsk<DocView | BookView | DeckView>("template", template ? { id: template } : null);
  return (
    <span className={`thumb ${kind}`} aria-hidden inert>
      <span className="page">{template ? data && <Drawn kind={kind} data={data} id={template} /> : <FileMark kind={kind} size={34} />}</span>
    </span>
  );
});

function Drawn({ kind, data, id }: { kind: Kind; data: DocView | BookView | DeckView; id: string }) {
  if (kind === "docx") return <Paper id={id} data={data as DocView} zoom={16} hooks={{}} />;
  if (kind === "xlsx") {
    const m = modelOf(data as BookView);
    return <PrintSheet m={m} looks={(data as BookView).looks} file={{ id: "", stamp: 0 }} scale={0.36} />;
  }
  const deck = data as DeckView;
  return (
    <Around.Provider value={aroundOf(deck, "", 0)}>
      <SlidePicture slide={deck.slides[0]} size={[deck.width, deck.height]} width={152} />
    </Around.Provider>
  );
}
