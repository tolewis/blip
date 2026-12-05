import { describe, expect, test } from "bun:test";
import { readdirSync, readFileSync, statSync } from "node:fs";
import { join } from "node:path";

const root = import.meta.dir;

function walk(dir: string, exts: Set<string>, acc: string[] = []): string[] {
  for (const name of readdirSync(dir)) {
    if (name === "node_modules" || name === ".git" || name === ".worktrees" || name === "service")
      continue;
    const p = join(dir, name);
    const st = statSync(p);
    if (st.isDirectory()) walk(p, exts, acc);
    else if (exts.has(name.includes(".") ? name.slice(name.lastIndexOf(".")) : "")) acc.push(p);
  }
  return acc;
}

const sourceFiles = walk(root, new Set([".ts", ".qml", ".sh", ".py"])).filter(
  (p) => !p.endsWith(".test.ts"),
);

describe("bridge transport invariants", () => {
  test("blip-shim probes with ssh -n and parses bridge.conf (never sources)", () => {
    const shim = readFileSync(join(root, "bridge/linux/blip-shim"), "utf8");
    expect(shim).toMatch(/"\$\{ssh\[@\]\}"\s+-n/);
    expect(shim).not.toMatch(/source\s+["']?\$CONF/);
    expect(shim).toMatch(/Parsed,\s*not\s*sourced/);
  });

  test("blip-setup parses bridge.conf as data", () => {
    const setup = readFileSync(join(root, "scripts/blip-setup"), "utf8");
    expect(setup).toMatch(/never\s+source/);
    expect(setup).not.toMatch(/source\s+["']?\$conf/);
  });

  test("offline bridge exit code 69 is documented in the shim", () => {
    const shim = readFileSync(join(root, "bridge/linux/blip-shim"), "utf8");
    expect(shim).toContain("exit 69");
  });
});

describe("no deployment-specific literals in source", () => {
  const banned = [
    /\btailscale\b/i,
    /\.ts\.net\b/i,
    /\bssh\s+[a-z][a-z0-9._-]+@/i,
    /\b\d{1,3}\.\d{1,3}\.\d{1,3}\.\d{1,3}\b/,
  ];
  const allowIf = /example\.com|icloud\.com|1555\d{7}|you@your-mac/;

  test("TypeScript/QML/shell/Python omit real hosts and LAN IPs", () => {
    const hits: string[] = [];
    for (const file of sourceFiles) {
      const text = readFileSync(file, "utf8");
      for (const re of banned) {
        const m = text.match(re);
        if (m && !allowIf.test(m[0])) hits.push(`${file}: ${m[0]}`);
      }
    }
    expect(hits).toEqual([]);
  });
});

describe("Mac send tooling invariants", () => {
  test("imsg-send supports stdin transport flags", () => {
    const send = readFileSync(join(root, "bridge/mac/imsg-send"), "utf8");
    expect(send).toContain("--text-stdin");
    expect(send).toContain("--file-stdin");
    expect(send).toContain("--text-stdin-bytes");
  });

  test("blip-dispatch is the forced-command gate for the confined key", () => {
    const dispatch = readFileSync(join(root, "bridge/mac/blip-dispatch"), "utf8");
    expect(dispatch).toMatch(/imsg|imsg-send|contacts/);
  });
});

describe("agent-facing doc hygiene", () => {
  test("AGENTS.md stays small (context cost cap)", () => {
    const bytes = statSync(join(root, "AGENTS.md")).size;
    expect(bytes).toBeLessThanOrEqual(2200);
  });

  test("the invariant record keeps the bugs the string probes do not narrate", () => {
    const text = readFileSync(join(root, "docs/AGENTS-reference.md"), "utf8");
    expect(text).toContain("omarchy-restart-shell");
    expect(text).toContain("ssh -n");
    expect(text).toContain("EATS STDIN");
  });

  test("CONTRIBUTING does not reference removed CLAUDE.md", () => {
    const text = readFileSync(join(root, "CONTRIBUTING.md"), "utf8");
    expect(text).not.toMatch(/CLAUDE\.md/);
  });
});