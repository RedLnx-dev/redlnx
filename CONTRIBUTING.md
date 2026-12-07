# Contributing to RedLnx

RedLnx is free software under AGPL-3.0, written by a photographer. Bug reports, fixes and ideas
are welcome.

## You found a bug

Open an issue and say:

- what you did, what you expected and what happened;
- your operating system and your GPU;
- a sample file, when you can share one.

For a security problem, do not open a public issue: write to me first through
[redlnx.dev](https://redlnx.dev/).

## You want to change something

For anything bigger than a small fix, open an issue first and say what you have in mind. It
saves both of us from work that cannot be merged.

Keep a pull request to one thing. Before you send it, run the app and try what you changed: a
build that passes says nothing about a slider that looks wrong.

I read every pull request myself.

## Running it while you work

The README lists what you need to build. For a development run:

```bash
cd crates/app/ui/svelte && bun install && bun run build
cd ../..
REDLNX_FRONTEND_LIVE=1 cargo tauri dev --config '{"build":{"frontendDist":"./ui"}}' -- --features devtools
```

In PowerShell, set the variable first with `$env:REDLNX_FRONTEND_LIVE = 1`.

## Commits

One line that says what changed, as `type(scope): description`:

```
fix(render): keep blown highlights free of colour casts
```

Sign off every commit with `git commit -s`. The sign-off is the
[Developer Certificate of Origin](https://developercertificate.org/): you state that you wrote
the change, or that you have the right to submit it under the project's licence. A commit
without it cannot be merged.

## Licence

Your contribution stays yours and is licensed under AGPL-3.0, like the rest of the code. The
RedLnx name and logo are not part of that licence: see [`TRADEMARK.md`](TRADEMARK.md).

## Be decent

Disagree about the code, respect the person. Harassment and bad faith are not welcome here.
