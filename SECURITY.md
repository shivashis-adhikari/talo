# Security

Please report security problems privately through **Security → Report a vulnerability** on this
repository's page, not in a public issue. Include a file or steps that show the problem.

## What TALO protects against

- **Files from strangers.** Size, number of parts and expansion are limited, paths are checked, document
  type definitions are refused, and nothing in a file is fetched from the internet.
- **Links in files.** Only web and email links open.
- **Assistants.** They work through a fixed list of tools. They can only suggest changes, and only open
  files you have opened yourself, unless you allow more in Settings.

## What it doesn't

- Files and versions aren't encrypted by TALO. Use your system's disk encryption.
- The history is signed with a key kept on the same computer. It shows whether the record was altered
  by accident or by someone without that key. It can't prove anything against a person who controls the
  whole computer.
- Installers aren't signed yet, so your system may warn you the first time.
