import { mac } from "../words";

/** Read from the Help menu. Says what TALO does differently and where it stops. */
export const Help = () => (
  <article className="help">
    <h2>Your files stay your files</h2>
    <p>TALO opens and saves ordinary Word, Excel and PowerPoint files. There is no TALO format and nothing to import. Changes are saved into the file as you make them, so you can send it to anyone. Parts of a file TALO can’t show are left in place.</p>
    <p>If another app changes a file while it is open here, TALO loads the new version and keeps the old one in the history.</p>

    <h2>Numbers that keep up</h2>
    <p>In a document or presentation, choose Insert, then Linked Number, and pick a cell from a spreadsheet. When the cell changes, TALO shows you the new number next to the old one and asks before it changes your text. If you would rather not be asked, turn on “Update without asking” for that number.</p>
    <p>TALO also notices numbers you typed by hand that used to match a spreadsheet and no longer do. They are listed under Linked numbers.</p>
    <p>Links are kept on this computer. Someone you send the file to sees the number as normal text.</p>

    <h2>Suggesting instead of editing</h2>
    <p>Switch from Editing to Suggesting at the top right of any file. Your changes are then collected and wait for a decision, in spreadsheets and presentations as well as documents. Each one can be accepted or declined by itself. Suggestions in a document can be exported as tracked changes for Word.</p>

    <h2>Going back</h2>
    <p>Version History, in the File menu, has every version of a file since you first opened it. Look at one, compare it, name it, or restore it. Restoring adds a new version, so nothing is lost.</p>

    <h2>Working with an AI assistant</h2>
    <p>Settings shows how to connect Claude, Codex, Gemini or another assistant that supports MCP. It can then read your files and suggest changes, which you review like anyone else’s. It can’t accept its own suggestions.</p>

    <h2>Presenting</h2>
    <p>With a second screen connected, choose View, then Present on Another Screen. The slides fill that screen, and your notes, the next slide and a clock stay on this one. Practise with Notes shows the same without a second screen.</p>

    <h2>Printing and PDF</h2>
    <p>{mac ? "Choose File, then Print. To make a PDF, choose Save as PDF in the print dialog." : "Choose File, then Print. To make a PDF, choose the PDF printer in the print dialog."}</p>

    <h2>What TALO doesn’t do yet</h2>
    <ul>
      <li>Two people can’t type in the same file at the same time.</li>
      <li>Macros stay in a file, but they don’t run.</li>
      <li>Pivot tables show their last results and can’t be changed here.</li>
      <li>Footnotes are shown and kept, but new ones can’t be added here.</li>
      <li>Transitions and animations made in PowerPoint stay in the file. The ones TALO doesn’t know play as a fade, or not at all.</li>
      <li>Older files, such as .doc and .xls, have to be saved in the newer format first.</li>
    </ul>
  </article>
);
