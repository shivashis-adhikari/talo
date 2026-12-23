# Contributing

## Reporting a problem

Say what you did, what you expected and what happened, with your system and TALO's version. If a file
opens or saves wrongly, attach the smallest file that shows it, with anything private removed.

## Running TALO

You need Rust 1.90 or later, Node.js 24 or later and the
[system packages Tauri needs](https://v2.tauri.app/start/prerequisites/).

```sh
npm --prefix ui ci
cd app
TALO_LIBRARY="$PWD/../target/app-library" ../ui/node_modules/.bin/tauri dev
```

`TALO_LIBRARY` keeps your test files away from your real ones.

## Making a change

1. For anything larger than a fix, open an issue first so the work isn't wasted.
2. Add a test that fails without your change. Changes to files need one that saves, reopens and checks
   that the rest of the file is untouched.
3. Run `./check.sh`. It runs everything the automatic checks run.
4. Try it in the app: undo, Suggesting, the keyboard, light and dark.
5. If you changed a dependency, run `python3 app/notices.py` to bring the list of licences up to date.

[docs/architecture.md](docs/architecture.md) shows where things are and the rules that are easy to miss.

Contributions are accepted under the [Apache 2.0 licence](LICENSE).
