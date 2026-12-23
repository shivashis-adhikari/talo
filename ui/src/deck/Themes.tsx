import { fontStack } from "../folio/fonts";
import type { DeckView } from "../types";
import type { Stage } from "./stage";

/** Text, background, second text and cover, second background, then six for shapes and charts. */
export type Theme = { name: string; colors: string[]; heading: string; body: string };
export const themes: Theme[] = [
  { name: "Harbour", colors: ["1B2330", "FFFFFF", "1D3557", "EEF1F5", "1F5FAE", "DE7326", "7C4FB0", "17A08A", "A8345E", "B5860C"], heading: "Calibri", body: "Calibri" },
  { name: "Moss", colors: ["1F2A24", "FFFFFF", "23483A", "EEF3EE", "2F7D57", "D9A227", "8A5A3C", "3C7FA6", "B4483C", "6E7F3A"], heading: "Georgia", body: "Calibri" },
  { name: "Brick", colors: ["2A1E1B", "FFFFFF", "7A2E1F", "F6EFEA", "B5442E", "E2A33A", "3B6E8F", "5E7F4E", "8A4B73", "6B6258"], heading: "Georgia", body: "Calibri" },
  { name: "Lagoon", colors: ["14282B", "FFFFFF", "0F4C55", "ECF4F4", "1B7F8C", "F08A4B", "5A5FA8", "5C9A4A", "C4506B", "B08A1E"], heading: "Calibri", body: "Calibri" },
  { name: "Plum", colors: ["261C2C", "FFFFFF", "4A2545", "F5EFF4", "8E3B78", "E0863A", "3F6FB0", "2F8F83", "C4455A", "8C7A2E"], heading: "Cambria", body: "Calibri" },
  { name: "Graphite", colors: ["1C1C1C", "FFFFFF", "2F3338", "F1F1F0", "4C5560", "E2572B", "2B7A9E", "8C9A3B", "9A4F8C", "C99A2E"], heading: "Arial", body: "Arial" },
  { name: "Paper", colors: ["22201C", "FFFFFF", "5B554A", "F4F1EA", "22201C", "C0392B", "2F6690", "7A8B3C", "B07D2B", "7D5A7A"], heading: "Georgia", body: "Georgia" },
  { name: "Night", colors: ["F2F4F8", "151A23", "B9C6DC", "242C3A", "6FA3F2", "F2A65A", "B79BE8", "56C2AC", "EE7F9E", "E3C25B"], heading: "Calibri", body: "Calibri" },
];
/** The view lists background before text. */
const order = [1, 0, 3, 2, 4, 5, 6, 7, 8, 9];
const same = (t: Theme, v: DeckView) => order.every((k, i) => v.colors[i] === t.colors[k]);

/** Changes the colours and fonts of every slide. What someone coloured by hand stays as it is. */
export function ThemePick({ stage }: { stage: Stage }) {
  return (
    <div className="themes" role="group" aria-label="Themes">
      {themes.map((t) => {
        const [ink, paper, cover, , ...more] = t.colors.map((c) => `#${c}`);
        return (
          <button key={t.name} type="button" aria-pressed={same(t, stage.view)} onClick={() => void stage.put([{ op: "set_theme", name: t.name, colors: t.colors, heading: t.heading, body: t.body }])}>
            <span className="sample" aria-hidden>
              <span style={{ background: cover, color: paper, font: `700 21px/1 ${fontStack(t.heading)}` }}>Aa</span>
              <span style={{ background: paper, color: ink, font: `12px/1 ${fontStack(t.body)}` }}>
                Text
                <span className="tones">
                  {more.map((c) => (
                    <i key={c} style={{ background: c }} />
                  ))}
                </span>
              </span>
            </span>
            {t.name}
          </button>
        );
      })}
    </div>
  );
}
