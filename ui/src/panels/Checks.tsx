import { useAsk } from "../api";
import type { FileInfo, Issue } from "../types";
import { Button, Empty, Icon, Waiting, Wrong } from "../ui/kit";
import { count, thing } from "../words";

const looks = {
  docx: "linked numbers that are behind, headings that are empty or skip a level, pictures without a description and tracked changes nobody has decided on",
  xlsx: "broken formulas, numbers stored as text and typed numbers in the middle of a row of formulas",
  pptx: "text that doesn’t fit, things that overlap, text that is hard to read and pictures without a description",
};

export function Checks({ file, go }: { file: FileInfo; go: (t: string) => void }) {
  const { data, error, reload } = useAsk<Issue[]>("checks", { id: file.id }, ["file", "links", "changes"], file.id);
  if (error) return <Wrong>{error}</Wrong>;
  if (!data) return <Waiting />;
  const wrong = data.filter((i) => i.level === "error");
  const advice = data.filter((i) => i.level !== "error");
  const list = (title: string, items: Issue[], icon: "error" | "info") =>
    items.length > 0 && (
      <section className="issues">
        <h3>{title}</h3>
        <ul>
          {items.map((i, k) => (
            <li key={k}>
              <button type="button" onClick={() => go(i.target)}>
                <Icon name={icon} />
                <span>
                  {i.message}
                  <small>{i.place}</small>
                </span>
              </button>
            </li>
          ))}
        </ul>
      </section>
    );
  return (
    <div className="panel-body">
      {data.length ? (
        <>
          {list(count(wrong.length, "thing to fix", "things to fix"), wrong, "error")}
          {list("Worth a look", advice, "info")}
        </>
      ) : (
        <Empty
          title="No mistakes found"
          action={
            <Button icon="refresh" onClick={() => void reload()}>
              Check again
            </Button>
          }
        >
          TALO looks for {looks[file.kind]} in this {thing[file.kind]}.
        </Empty>
      )}
    </div>
  );
}
