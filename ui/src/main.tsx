import "@fontsource-variable/source-sans-3";
import "@fontsource-variable/schibsted-grotesk";
import "./styles/base.css";
import "./styles/editor.css";
import "./styles/home.css";
import { Component, lazy, StrictMode, Suspense, type ReactNode } from "react";
import { createRoot } from "react-dom/client";
import { Opening } from "./editor/Frame";
import "./theme";
import { mac } from "./words";
import { native } from "./api";
import { Asker, Button, Tips, Toasts } from "./ui/kit";

// The stand-ins for Calibri, Cambria, Arial, Times and Courier, for computers without them.
import.meta.glob("../node_modules/@fontsource/*/{400,700}{,-italic}.css", { eager: true });

document.documentElement.classList.toggle("mac", mac && native);
// The system's own menu on a page offers things like Reload. Text keeps it, for spelling.
addEventListener("contextmenu", (e) => {
  if (!(e.target as Element).closest("input, textarea, [contenteditable=true]")) e.preventDefault();
});
// A file dropped beside a drop target must not replace the window with that file.
addEventListener("dragover", (e) => e.preventDefault());
addEventListener("drop", (e) => e.preventDefault());

const Folio = lazy(() => import("./folio/Folio").then((m) => ({ default: m.Folio })));
const Grid = lazy(() => import("./grid/Grid").then((m) => ({ default: m.Grid })));
const Deck = lazy(() => import("./deck/Deck").then((m) => ({ default: m.Deck })));
const Home = lazy(() => import("./home/Home").then((m) => ({ default: m.Home })));

const at = new URLSearchParams(location.search);
const id = at.get("file");
const Audience = lazy(() => import("./deck/Present").then((m) => ({ default: m.Audience })));
const App = at.has("show") ? Audience : { docx: Folio, xlsx: Grid, pptx: Deck }[at.get("kind") ?? ""];

/** Shown when a window can't be drawn. Edits reach the file as they are made, so opening it again is safe. */
class Safe extends Component<{ children: ReactNode }, { broken: boolean }> {
  state = { broken: false };
  static getDerivedStateFromError = () => ({ broken: true });
  render() {
    if (!this.state.broken) return this.props.children;
    return (
      <div className="opening broken" role="alert">
        <h1>This window stopped working</h1>
        <p>Everything up to your last change is saved. Open the window again to carry on.</p>
        <Button look="primary" onClick={() => location.reload()}>
          Open Again
        </Button>
      </div>
    );
  }
}

createRoot(document.getElementById("root")!).render(
  <StrictMode>
    <Safe>
      <Suspense fallback={<Opening error={null} />}>{id ? App ? <App id={id} /> : <Opening error="TALO doesn’t know this kind of file." /> : <Home />}</Suspense>
    </Safe>
    <Asker />
    <Toasts />
    <Tips />
  </StrictMode>,
);
