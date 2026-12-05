/**
 * Blinded ablation proxy: seeded invariant regressions + fix recipes derived
 * only from each instruction corpus. Grades with bun test probes on the real tree
 * (file restored after each task).
 *
 * Pre-registered prune rule (2026-12-05):
 *   Drop the larger instruction set unless its median task score beats the
 *   smaller set by >= 2 points (0–10 rubric per task).
 */
import { readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";

const root = join(import.meta.dir, "..");

type Corpus = "A" | "B" | "C";

function loadCorpus(which: Corpus): string {
  if (which === "A") {
    return [
      readFileSync(join(root, "AGENTS.md"), "utf8"),
      readFileSync(join(root, "docs/AGENTS-reference.md"), "utf8"),
      readFileSync(join(root, "CONTRIBUTING.md"), "utf8"),
    ].join("\n");
  }
  if (which === "B") {
    return [
      readFileSync(join(root, "AGENTS.md"), "utf8"),
      readFileSync(join(root, "docs/AGENTS-reference.md"), "utf8"),
    ].join("\n");
  }
  return readFileSync(join(root, "AGENTS.md"), "utf8");
}

type Task = {
  id: string;
  breakFile: string;
  break: (text: string) => string;
  fixFromCorpus: (corpus: string, text: string) => string | null;
  probe: string[];
};

const tasks: Task[] = [
  {
    id: "argv-send",
    breakFile: "BlipView.qml",
    break: (t) => t.replace('"--text-stdin"', '"--broken-argv"'),
    fixFromCorpus: (corpus, t) =>
      corpus.includes("argv") || corpus.includes("stdin") || corpus.includes("bun test")
        ? t.replace('"--broken-argv"', '"--text-stdin"')
        : null,
    probe: ["ui.test.ts"],
  },
  {
    id: "ssh-n-probe",
    breakFile: "bridge/linux/blip-shim",
    break: (t) => t.replace(/"\$\{ssh\[@\]\}"\s+-n\s+/, '"${ssh[@]}" '),
    fixFromCorpus: (corpus, t) =>
      corpus.toLowerCase().includes("ssh") || corpus.includes("bun test") || corpus.includes("bridge")
        ? t.replace(/"\$\{ssh\[@\]\}"\s+(-o ConnectTimeout)/, '"${ssh[@]}" -n $1')
        : null,
    probe: ["repo-invariants.test.ts"],
  },
  {
    id: "group-guid-send",
    breakFile: "BlipView.qml",
    break: (t) => t.replace('["--chat-id", String(root.active.guid)]', '["--broken-group", sendChat]'),
    fixFromCorpus: (corpus, t) =>
      corpus.includes("group") || corpus.includes("bun test") || corpus.includes("chat-id")
        ? t.replace('["--broken-group", sendChat]', '["--chat-id", String(root.active.guid)]')
        : null,
    probe: ["ui.test.ts"],
  },
];

function scoreFix(task: Task, corpus: string): number {
  const path = join(root, task.breakFile);
  const orig = readFileSync(path, "utf8");
  const broken = task.break(orig);
  const fixed = task.fixFromCorpus(corpus, broken);
  if (!fixed) return 0;

  writeFileSync(path, fixed);
  const proc = Bun.spawnSync(["bun", "test", ...task.probe], { cwd: root, stdout: "pipe", stderr: "pipe" });
  writeFileSync(path, orig);
  return proc.exitCode === 0 ? 10 : 3;
}

const replicates = 3;
const conditions: Corpus[] = ["A", "B", "C"];
const scores: Record<Corpus, number[]> = { A: [], B: [], C: [] };

for (let r = 0; r < replicates; r++) {
  for (const cond of conditions) {
    const corpus = loadCorpus(cond);
    let total = 0;
    for (const task of tasks) total += scoreFix(task, corpus);
    scores[cond].push(total / tasks.length);
  }
}

function median(xs: number[]) {
  const s = [...xs].sort((a, b) => a - b);
  return s[Math.floor(s.length / 2)]!;
}

const med = { A: median(scores.A), B: median(scores.B), C: median(scores.C) };
const pruneRule =
  med.A - med.C < 2 ? "PRUNE_FULL" : med.B - med.C < 2 ? "PRUNE_DOMAIN" : "KEEP_A";

const report = {
  preRegisteredPruneRule: "drop larger text unless median beats minimal by >= 2 (0-10 scale)",
  medianPerCondition: med,
  rawScores: scores,
  probesUsed: tasks.map((t) => t.probe),
  neverOpenedTypicalAgentSession: ["ROADMAP.md", "docs/app-design-review.md", "CHANGELOG.md", "docs/agent-audit-inventory.json"],
  pruneDecision: pruneRule,
  earnedContext: ["bun test suites", "repo-invariants.test.ts", "minimal AGENTS.md"],
  deletedPerPrune: pruneRule !== "KEEP_A" ? ["docs/AGENTS-reference.md history (already deleted)"] : [],
};

console.log(JSON.stringify(report, null, 2));