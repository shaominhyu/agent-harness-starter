#!/usr/bin/env node
/**
 * Mechanical Architecture Enforcer & Live Topology Generator
 *
 * Enforces CONSTITUTION.md invariants without relying on human code review:
 * 1. AGENTS.md stays <= 100 lines (Progressive Disclosure).
 * 2. Four-Tier Rust Crate unidirectional dependency rules + ZERO cross-feature dependencies.
 * 3. Source file size ceiling (<= 400 lines per .rs / .ts / .tsx handwritten file).
 * 4. Zero escape hatches (`any`, `@ts-ignore`, `@ts-expect-error`, production `unsafe`).
 * 5. `harness/features.json` structural integrity & spec existence.
 * 6. Auto-generates (or verifies freshness of) `docs/architecture/topology.md`.
 */

import { execSync } from "node:child_process";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const MAX_AGENTS_MD_LINES = 100;
const MAX_SOURCE_FILE_LINES = 400;
const TOPOLOGY_PATH = path.join(ROOT, "docs/architecture/topology.md");
const mode = process.argv.includes("--write") ? "write" : "check";

const violations = [];

function rel(absPath) {
  return path.relative(ROOT, absPath).replaceAll("\\", "/");
}

// 1. Check AGENTS.md Progressive Disclosure budget
const agentsMdPath = path.join(ROOT, "AGENTS.md");
if (!fs.existsSync(agentsMdPath)) {
  violations.push("[MISSING_MAP] Root `AGENTS.md` is missing.");
} else {
  const lines = fs.readFileSync(agentsMdPath, "utf8").split("\n").length;
  if (lines > MAX_AGENTS_MD_LINES) {
    violations.push(
      `[AGENTS_MD_BLOAT] AGENTS.md has ${lines} lines (limit: ${MAX_AGENTS_MD_LINES}). ` +
        `Remediation: Keep AGENTS.md as a lean table-of-contents map and move detailed rules into docs/ or specs/.`
    );
  }
}

// 2. Inspect ground-truth Rust workspace graph via `cargo metadata`
const rawMeta = execSync("cargo metadata --no-deps --format-version 1", {
  cwd: ROOT,
  encoding: "utf8",
});
const meta = JSON.parse(rawMeta);
const workspaceIds = new Set(meta.workspace_members);
const packages = meta.packages
  .filter((pkg) => workspaceIds.has(pkg.id))
  .map((pkg) => {
    const manifestRel = rel(pkg.manifest_path);
    const dirRel = path.posix.dirname(manifestRel);
    let tier = "unknown";
    if (dirRel === "crates/contracts") tier = "contracts";
    else if (dirRel === "crates/kernel") tier = "kernel";
    else if (dirRel.startsWith("features/")) tier = "feature";
    else if (dirRel.startsWith("apps/")) tier = "app";
    return {
      name: pkg.name,
      dir: dirRel,
      tier,
      internalDeps: pkg.dependencies
        .filter((d) => d.path)
        .map((d) => d.name)
        .sort(),
    };
  })
  .sort((a, b) => a.dir.localeCompare(b.dir));

const pkgByName = new Map(packages.map((p) => [p.name, p]));

for (const pkg of packages) {
  if (pkg.tier === "unknown") {
    violations.push(
      `[UNKNOWN_TIER] Crate '${pkg.name}' at '${pkg.dir}' is outside sanctioned tiers (crates/contracts, crates/kernel, features/*, apps/*).`
    );
  }
  for (const depName of pkg.internalDeps) {
    const dep = pkgByName.get(depName);
    if (!dep) continue;

    if (pkg.tier === "contracts") {
      violations.push(
        `[ARCH_LAYER_VIOLATION] '${pkg.name}' (Tier 1 Contracts) must NOT depend on internal crate '${depName}'. ` +
          `Remediation: Keep crates/contracts pure data & schema definitions (see CONSTITUTION.md Article 1).`
      );
    } else if (pkg.tier === "kernel" && dep.tier !== "contracts") {
      violations.push(
        `[ARCH_LAYER_VIOLATION] '${pkg.name}' (Tier 2 Kernel) cannot depend on '${depName}' (${dep.tier}). ` +
          `Remediation: Kernel may only depend on harness-contracts; invert control via Traits in crates/kernel.`
      );
    } else if (pkg.tier === "feature") {
      if (dep.tier === "feature") {
        violations.push(
          `[CROSS_FEATURE_VIOLATION] Feature crate '${pkg.name}' depends on sibling feature '${depName}'. ` +
            `Remediation: CONSTITUTION.md strictly forbids cross-feature dependencies. Extract shared primitives down to crates/contracts or crates/kernel.`
        );
      } else if (dep.tier === "app") {
        violations.push(
          `[ARCH_LAYER_VIOLATION] Feature crate '${pkg.name}' cannot depend upward on host app '${depName}'.`
        );
      }
    }
  }
}

// 3. Walk handwritten source files for 400-line ceiling & banned escape hatches
const SCAN_ROOTS = ["crates", "features", "apps/server/src", "apps/web/src", "harness"];
const CODE_EXTS = new Set([".rs", ".ts", ".tsx", ".mjs"]);
const fileStats = [];

function walk(dirAbs) {
  if (!fs.existsSync(dirAbs)) return;
  for (const entry of fs.readdirSync(dirAbs, { withFileTypes: true })) {
    if (["node_modules", "dist", "target"].includes(entry.name)) continue;
    const full = path.join(dirAbs, entry.name);
    if (entry.isDirectory()) {
      walk(full);
    } else if (CODE_EXTS.has(path.extname(entry.name))) {
      const r = rel(full);
      const content = fs.readFileSync(full, "utf8");
      const lineCount = content.split("\n").length;
      fileStats.push({ path: r, lines: lineCount });

      if (lineCount > MAX_SOURCE_FILE_LINES) {
        violations.push(
          `[FILE_SIZE_LIMIT] '${r}' is ${lineCount} lines (hard cap: ${MAX_SOURCE_FILE_LINES}). ` +
            `Remediation: Split into smaller, single-responsibility submodules so AI context windows stay focused.`
        );
      }

      if (r.endsWith(".ts") || r.endsWith(".tsx")) {
        if (/@ts-ignore|@ts-expect-error/.test(content)) {
          violations.push(
            `[TS_ESCAPE_HATCH] '${r}' contains @ts-ignore or @ts-expect-error. Fix the underlying type mismatch using shared/types.ts.`
          );
        }
        if (/:\s*any\b|\bas\s+any\b|<any>/.test(content)) {
          violations.push(
            `[TS_ANY_FORBIDDEN] '${r}' uses explicit 'any'. Use strict generated types from shared/types.ts or 'unknown' with narrowing.`
          );
        }
      }

      if (r.endsWith(".rs") && /\bunsafe\s*(\{|fn\b|impl\b|trait\b)/.test(content)) {
        violations.push(
          `[RUST_UNSAFE_FORBIDDEN] '${r}' contains 'unsafe'. Safe Rust is strictly enforced across the workspace.`
        );
      }
    }
  }
}

for (const root of SCAN_ROOTS) {
  walk(path.join(ROOT, root));
}

// 4. Verify harness/features.json ledger
const ledgerPath = path.join(ROOT, "harness/features.json");
if (!fs.existsSync(ledgerPath)) {
  violations.push("[MISSING_LEDGER] harness/features.json is missing.");
} else {
  const ledger = JSON.parse(fs.readFileSync(ledgerPath, "utf8"));
  for (const feat of ledger.features ?? []) {
    const specAbs = path.join(ROOT, feat.spec_path ?? "");
    if (!feat.id || !feat.spec_path || !fs.existsSync(specAbs)) {
      violations.push(
        `[SPEC_MISSING] Feature '${feat.id ?? "unknown"}' in harness/features.json points to missing spec '${feat.spec_path}'.`
      );
    }
  }
}

// 5. Render deterministic Architecture Topology Markdown
function renderTopologyMarkdown() {
  const sanitizeId = (name) => name.replaceAll("-", "_");
  const tiers = {
    contracts: packages.filter((p) => p.tier === "contracts"),
    kernel: packages.filter((p) => p.tier === "kernel"),
    feature: packages.filter((p) => p.tier === "feature"),
    app: packages.filter((p) => p.tier === "app"),
  };

  const edges = [];
  for (const pkg of packages) {
    for (const dep of pkg.internalDeps) {
      edges.push(`  ${sanitizeId(pkg.name)} --> ${sanitizeId(dep)}`);
    }
  }
  edges.push(`  web_cockpit["@harness/web (React Strict TS)"] -. "SSE + HTTP (shared/types.ts)" .-> harness_server`);
  edges.push(`  harness_contracts -. "export_contracts (ts-rs / schemars)" .-> shared_artifacts["shared/types.ts & tools.json"]`);
  edges.push(`  web_cockpit --> shared_artifacts`);

  const topFiles = [...fileStats]
    .sort((a, b) => b.lines - a.lines)
    .slice(0, 12)
    .map(
      (f) =>
        `| \`${f.path}\` | ${f.lines} / ${MAX_SOURCE_FILE_LINES} | ${Math.round((f.lines / MAX_SOURCE_FILE_LINES) * 100)}% |`
    )
    .join("\n");

  const crateRows = packages
    .map(
      (p) =>
        `| \`${p.name}\` | \`${p.dir}\` | **${p.tier.toUpperCase()}** | ${
          p.internalDeps.length ? p.internalDeps.map((d) => `\`${d}\``).join(", ") : "_(none)_"
        } |`
    )
    .join("\n");

  const renderGroup = (title, id, list) => {
    const nodes = list.map((p) => `    ${sanitizeId(p.name)}["${p.name}<br/>(${p.dir})"]`).join("\n");
    return `  subgraph ${id}["${title}"]\n${nodes}\n  end`;
  };

  return `# Live Architecture Topology (自动逆向架构拓扑图)

> **DO NOT EDIT MANUALLY** — Generated automatically from ground-truth \`cargo metadata\` by \`pnpm run harness:topology\`.
> Human architects audit this diagram to verify zero upward leaks and zero cross-feature coupling without reading raw code.

## 1. Physical Dependency Graph

\`\`\`mermaid
flowchart TD
${renderGroup("Tier 4: Host Shells & Thin Clients", "T4", tiers.app)}
  subgraph T4_WEB["Tier 4: Frontend Cockpit & Generated Contracts"]
    web_cockpit["@harness/web<br/>(apps/web)"]
    shared_artifacts["shared/types.ts & schemas/tools.json<br/>(Compile-Time Generated)"]
  end
${renderGroup("Tier 3: Parallel Features (Zero Cross-Feature Deps)", "T3", tiers.feature)}
${renderGroup("Tier 2: Thin Agent Kernel (Actor + EventStore + LlmProvider)", "T2", tiers.kernel)}
${renderGroup("Tier 1: Pure Contracts & Algebraic Types", "T1", tiers.contracts)}

${edges.join("\n")}
\`\`\`

## 2. Workspace Crate Inventory

| Crate | Path | Tier | Internal Dependencies |
| :--- | :--- | :--- | :--- |
${crateRows}

## 3. Source File Context-Budget Health (Hard Cap: ${MAX_SOURCE_FILE_LINES} Lines)

| File | Lines | Budget Used |
| :--- | :--- | :--- |
${topFiles}
`;
}

if (violations.length > 0) {
  console.error("\n❌ HARNESS ARCHITECTURE VIOLATIONS DETECTED:\n");
  for (const v of violations) {
    console.error(`  • ${v}\n`);
  }
  process.exit(1);
}

const expectedMd = renderTopologyMarkdown();
if (mode === "write") {
  fs.mkdirSync(path.dirname(TOPOLOGY_PATH), { recursive: true });
  fs.writeFileSync(TOPOLOGY_PATH, expectedMd, "utf8");
  console.log(`✅ Architecture verified (${packages.length} crates, ${fileStats.length} files). Updated ${rel(TOPOLOGY_PATH)}.`);
} else {
  if (!fs.existsSync(TOPOLOGY_PATH)) {
    console.error(`❌ Missing ${rel(TOPOLOGY_PATH)}. Run 'pnpm run harness:topology' to generate it.`);
    process.exit(1);
  }
  const currentMd = fs.readFileSync(TOPOLOGY_PATH, "utf8");
  if (currentMd !== expectedMd) {
    console.error(
      `❌ Architecture topology diagram '${rel(TOPOLOGY_PATH)}' is out of sync with Cargo workspace.\n` +
        `   Remediation: Run 'pnpm run harness:topology' and commit the updated diagram.`
    );
    process.exit(1);
  }
  console.log(`✅ Mechanical architecture check passed (${packages.length} crates, ${fileStats.length} files, 0 violations).`);
}
