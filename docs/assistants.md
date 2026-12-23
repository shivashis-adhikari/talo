# Connect an AI assistant to TALO

Claude, Codex, Gemini and other assistants can work in your documents, spreadsheets and presentations through
TALO. You ask in the assistant, and the changes appear in TALO for you to accept or decline.

They talk to TALO through the [Model Context Protocol](https://modelcontextprotocol.io) (MCP). The assistant
starts TALO on your own computer and nothing listens on the network. What it reads is sent to the company
that makes the assistant, under your agreement with them.

## Connect

TALO offers this the first time you open it, and later under **Help → Connect an AI Assistant** and in
Settings. It shows the exact text for your computer, ready to copy. It looks like this, with the path to
TALO in place of `talo`:

| Assistant | Command |
|---|---|
| Claude Code | `claude mcp add --scope user talo -- talo mcp` |
| Codex | `codex mcp add talo -- talo mcp` |
| Gemini CLI | `gemini mcp add --scope user talo talo mcp` |
| Claude desktop, and others | Add `{"mcpServers": {"talo": {"command": "talo", "args": ["mcp"]}}}` to its MCP settings |

## Things to ask

- "Make slides about why leaves change colour, for my Year 7 class."
- "Read my household budget and tell me where most of the money goes."
- "In the report, link every number that comes from the budget."
- "Check the slides for text that doesn't fit."
- "Suggest a shorter introduction for my essay."

## What it can and can't do

It can list, search and read your files, create new ones, suggest changes, link numbers, comment, add
slide transitions and animations, and check for mistakes.

Changes to existing files wait under **To review**, one by one, until you accept or decline them. If you
would rather not be asked, choose "Change it straight away" in Settings.

It can't accept its own suggestions, delete files, or open files you haven't opened in TALO. That last
one can be allowed in Settings.
