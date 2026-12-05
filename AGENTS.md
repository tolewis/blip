# For AI agents working in this repository

Blip sends **real** iMessages. Rules below are the ones **tests cannot enforce**.

## Non-negotiable (no automation substitute)

1. **Live sends:** only the user's own number (self-thread). Never a contact or group.
   Ask for the number if missing.
2. **Debugging:** never open, read, or quote a real conversation. Use code, tests,
   and `bun collector.ts --deep | jq` metadata shapes.
3. **Install:** follow README Install; pause at step 3 for human TCC prompts.
   Do not script macOS permissions.
4. **Deploy:** copy plugin files then `omarchy-restart-shell` (not hot-reload).

## Everything else

Run `bun test` before you finish. It encodes argv/stdin transport, read marks,
group sends, bridge ssh `-n`, state.json shape, and QML send bindings.

| Need | Read |
|------|------|
| Invariants and why | `docs/AGENTS-reference.md` |
| Threat / disk | `docs/SECURITY.md`, `docs/PRIVACY.md` |
| Humans | `README.md`, `CONTRIBUTING.md` |

Commit subjects under 72 chars; body says what and why. No real hostnames,
phones, or home paths in commits — use `+15551234567`, `you@your-mac`, `$HOME`.