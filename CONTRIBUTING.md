# Contributing to Blip

Pull requests against `main`. CI runs `bun test`, compiles Mac Python tools,
shellchecks bridge scripts, and `cargo test` in `service/`.

## Code layout

- Behavior in **TypeScript** with matching `*.test.ts`. QML **renders** only.
- Mac bridge tools live in `bridge/mac/` (pin in `bridge/BRIDGE-VERSION`).
- Host-specific settings stay in `~/.config/blip/bridge.conf` (parsed, never sourced).

## Testing sends

Blip hits real iMessage. Use your own number (self-thread) for manual sends.
Unit tests must not shell out to `imsg-send` — inject runners (`tier2.test.ts`).

## Invariants

`bun test` is the contract. Notable suites: `collector.test.ts` (unread/read marks),
`ui.test.ts` (QML send bindings), `tier2.test.ts` (files/captions), `repo-invariants.test.ts`
(bridge + repo hygiene).

## Local run

```sh
bun test
bun collector.ts --deep | jq .unread
cp *.qml *.ts manifest.json ~/.config/omarchy/plugins/nixfred.blip/
omarchy-restart-shell
```

UI changes: screenshot with `grim` and inspect the image.

## Security

Report vulnerabilities via GitHub Security advisory, not a public issue. See
`docs/SECURITY.md`.