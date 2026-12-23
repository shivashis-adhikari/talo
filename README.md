<p align="center">
  <a href="https://shivashis-adhikari.github.io/talo/"><img src="docs/images/talo.webp" alt="TALO: edit Word, Excel and PowerPoint files for free. A report, a spreadsheet and a presentation open side by side." width="100%"></a>
</p>

<h1 align="center">TALO, a free office suite that works with your AI assistant</h1>

<p align="center">
  Write documents, work in spreadsheets and make presentations on Mac, Windows and Linux.<br>
  TALO opens and saves ordinary Word, Excel and PowerPoint files. It is open source, works offline and needs no account.
</p>

<p align="center">
  <a href="https://github.com/shivashis-adhikari/talo/releases/latest"><b>Download</b></a> ·
  <a href="https://shivashis-adhikari.github.io/talo/">Website</a> ·
  <a href="docs/assistants.md">Connect an AI assistant</a> ·
  <a href="#questions">Questions</a>
</p>

## Get help from your AI assistant

Connect Claude, Codex or Gemini and ask for what you need in your own words:

> Make slides about why leaves change colour, for my Year 7 class.

> I went over budget last month. What should I plan for next month?

> Make the conclusion of my essay clearer.

The assistant can start a new file, or work in one you already have. It can write and edit text, fill in
cells, build slides, add charts, leave comments and look for mistakes. When it wants to change something in
your file, you see the old and the new version side by side and choose Accept or Decline.

![A household budget in TALO. The assistant suggests two new amounts and explains why, with buttons to accept or decline each one.](docs/images/assistant.webp)

TALO shows you how to connect one the first time you open it, and you use the account you already have with
it. If you'd rather not use AI, don't connect one, and everything else works the same.
[How to connect an assistant](docs/assistants.md)

## Stop sending reports with old numbers

You write "we sold $273,720" in a report. A week later someone corrects the spreadsheet, and now the report
is wrong.

In TALO you can link that number to its cell. When the cell changes, TALO shows you the old number and the
new one, and updates the report when you say so. It works for slides too. It can also spot numbers you typed
by hand that no longer match the spreadsheet.

![A report in TALO. Three of its numbers have changed in the spreadsheet, and each has a button to update or keep it.](docs/images/linked-numbers.webp)

## Three apps in one

| | Use it for | Saves | What's in it |
|---|---|---|---|
| <img src="brand/folio.svg" width="28" alt=""> **Folio** | Letters, essays, CVs, reports | Word, .docx | Styles, tables, pictures, lists, headers and footers, table of contents, tracked changes |
| <img src="brand/grid.svg" width="28" alt=""> **Grid** | Budgets, marks, timetables, lists | Excel, .xlsx and .csv | Formulas with help as you type, charts, filters, sorting, colour rules, drop-down lists |
| <img src="brand/deck.svg" width="28" alt=""> **Deck** | Lessons, pitches, talks | PowerPoint, .pptx | Layouts, themes, shapes, charts, animations, a second screen with your notes and a timer |

![A lesson about autumn leaves in TALO, with a chart of the hours of daylight and speaker notes](docs/images/slides.webp)

You can start from a template: essays, lesson plans, grade books, budgets, invoices, CVs, pitches and more.
All three apps save as PDF, search inside your files and have a light and a dark look.

## Nothing gets lost

TALO keeps every version of a file from the first time you open it. You can look back, compare two versions
and bring an old one back. If you'd rather suggest changes than make them, switch from Editing to Suggesting
and they wait for a yes. In a document, they can be saved as tracked changes for Word.

Your files stay in the folders you keep them in. TALO has no server and collects nothing about you.

## Small and quick

On a Mac the app takes up 26 MB. With the start window open it uses about 125 MB of memory, and it opens a
spreadsheet with 400,000 filled cells in about a second and a half (measured on an M4 chip).

## Install

[Download the latest version](https://github.com/shivashis-adhikari/talo/releases/latest) and pick the
file for your computer:

| | File |
|---|---|
| Mac with an M-series chip | ends in `aarch64.dmg` |
| Mac with an Intel chip | ends in `x64.dmg` |
| Windows 10 or 11 | ends in `x64-setup.exe` |
| Linux | `.AppImage`, `.deb` or `.rpm` |

The first time you open it, your computer will say it doesn't know who made TALO, because these early
versions aren't signed with a paid certificate. On a Mac, open System Settings, then Privacy & Security,
and choose Open Anyway. On Windows, choose More info, then Run anyway.

<details>
<summary>Build it yourself</summary>

You need [Rust](https://rustup.rs) 1.90 or later, [Node.js](https://nodejs.org) 24 or later, and the
[system packages Tauri needs](https://v2.tauri.app/start/prerequisites/). Then, in a copy of this
repository:

```sh
npm --prefix ui ci
cd app
../ui/node_modules/.bin/tauri build
```

The finished app and its installer are in `target/release/bundle`.

</details>

## Questions

**Is it really free?**
Yes. There is no trial, no paid version and no advertising. TALO is open source under the
[Apache 2.0 licence](LICENSE).

**Will my Word, Excel and PowerPoint files still work?**
TALO edits the file you opened and saves it in the same format. There is no TALO format. Parts it can't show,
such as macros and pivot tables, stay in the file as they were. Its files have been checked with three
independent readers and with ONLYOFFICE, but not yet side by side in Microsoft Office. If something looks
wrong there, please [say so](CONTRIBUTING.md).

**How is it different from Microsoft Office, Google Docs and LibreOffice?**
Unlike Microsoft 365, it has no subscription. Unlike Google Docs, it is an app on your own computer that needs
no account. LibreOffice is free too. It has been around much longer and can do more. TALO is smaller and
simpler, tells you when a number in a report no longer matches its spreadsheet, and lets you check an AI
assistant's changes one by one.

**Which AI assistants does it work with?**
Claude, Claude Code, Codex, Gemini CLI and any other that supports the Model Context Protocol (MCP). If you
came looking for an MCP server for Word, Excel and PowerPoint files, TALO is one, with an app around it.
What an assistant reads is sent to the company that makes it. TALO itself sends nothing.

**Which fonts does it use?**
The ones on your computer. If a file asks for Calibri, Cambria, Arial, Times New Roman or Courier New and
you don't have it, TALO uses a free font with the same letter widths, so lines break in the same places.

**What can't it do yet?**
Two people can't type in the same file at once. Macros don't run and pivot tables can't be changed. New
footnotes can't be added. Older .doc, .xls and .ppt files and OpenDocument files don't open.

**Is it ready for daily use?**
This is version 0.1. It has been used most on a Mac. On Linux the app has been tried and on Windows its
automated tests pass, but few people have used it on either. Keep a copy of anything important.

## Help build it

[CONTRIBUTING.md](CONTRIBUTING.md) explains how to run TALO and what a change needs, and
[docs/architecture.md](docs/architecture.md) how it is put together. To report a security problem, see
[SECURITY.md](SECURITY.md).

TALO is written in Rust, with [Tauri](https://tauri.app) for the windows,
[IronCalc](https://www.ironcalc.com) for formulas and [ProseMirror](https://prosemirror.net) for writing.
[app/THIRD-PARTY.txt](app/THIRD-PARTY.txt) lists everything it includes.

[Apache 2.0](LICENSE). Word, Excel and PowerPoint are trademarks of Microsoft, which has no part in this
project.
