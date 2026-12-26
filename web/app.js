import init, { inspect_schedules, inspect_workflow_yaml } from "./pkg/cronlint_wasm.js";

const PRESETS = {
  weekday: {
    expr: "0 2 * * 1-5",
    overlap: false,
    ci: false,
    window: "0m",
  },
  "dom-dow": {
    expr: "0 3 15 * 5",
    overlap: false,
    ci: false,
    window: "0m",
  },
  feb31: {
    expr: "0 0 31 2 *",
    overlap: false,
    ci: false,
    window: "0m",
  },
  overlap: {
    expr: "0 2 * * *@90m\n0 3 * * 1@15m",
    overlap: true,
    ci: false,
    window: "45m",
  },
  ci: {
    expr: "0 * * * *\n*/2 * * * *",
    overlap: false,
    ci: true,
    window: "0m",
  },
};

const els = {
  tabExpr: document.getElementById("tab-expr"),
  tabYaml: document.getElementById("tab-yaml"),
  exprPane: document.getElementById("expr-pane"),
  yamlPane: document.getElementById("yaml-pane"),
  exprInput: document.getElementById("expr-input"),
  yamlInput: document.getElementById("yaml-input"),
  tzInput: document.getElementById("tz-input"),
  nextInput: document.getElementById("next-input"),
  windowInput: document.getElementById("window-input"),
  horizonInput: document.getElementById("horizon-input"),
  ignoreInput: document.getElementById("ignore-input"),
  overlapToggle: document.getElementById("overlap-toggle"),
  ciToggle: document.getElementById("ci-toggle"),
  strictToggle: document.getElementById("strict-toggle"),
  statusBar: document.getElementById("status-bar"),
  results: document.getElementById("results"),
  btnShare: document.getElementById("btn-share"),
};

let mode = "expr";
let ready = false;

function escapeHtml(text) {
  return String(text)
    .replaceAll("&", "&amp;")
    .replaceAll("<", "&lt;")
    .replaceAll(">", "&gt;")
    .replaceAll('"', "&quot;");
}

function setMode(nextMode) {
  mode = nextMode;
  const isExpr = mode === "expr";
  els.tabExpr.classList.toggle("active", isExpr);
  els.tabExpr.setAttribute("aria-selected", String(isExpr));
  els.tabYaml.classList.toggle("active", !isExpr);
  els.tabYaml.setAttribute("aria-selected", String(!isExpr));
  els.exprPane.classList.toggle("hidden", !isExpr);
  els.yamlPane.classList.toggle("hidden", isExpr);
  run();
}

function loadFromUrl() {
  const params = new URLSearchParams(window.location.search);
  if (params.has("expr")) {
    els.exprInput.value = params.get("expr");
  }
  if (params.has("tz")) {
    els.tzInput.value = params.get("tz");
  }
  if (params.has("next")) {
    els.nextInput.value = params.get("next");
  }
  if (params.has("window")) {
    els.windowInput.value = params.get("window");
  }
  if (params.has("horizon")) {
    els.horizonInput.value = params.get("horizon");
  }
  if (params.has("ignore")) {
    els.ignoreInput.value = params.get("ignore");
  }
  if (params.has("overlap")) {
    els.overlapToggle.checked = params.get("overlap") === "1";
  }
  if (params.has("ci")) {
    els.ciToggle.checked = params.get("ci") === "1";
  }
  if (params.has("strict")) {
    els.strictToggle.checked = params.get("strict") === "1";
  }
}

function copyShareLink() {
  const params = new URLSearchParams();
  params.set("expr", els.exprInput.value);
  params.set("tz", els.tzInput.value);
  params.set("next", els.nextInput.value);
  params.set("window", els.windowInput.value);
  params.set("horizon", els.horizonInput.value);
  if (els.ignoreInput.value.trim()) params.set("ignore", els.ignoreInput.value.trim());
  params.set("overlap", els.overlapToggle.checked ? "1" : "0");
  params.set("ci", els.ciToggle.checked ? "1" : "0");
  params.set("strict", els.strictToggle.checked ? "1" : "0");
  const url = `${window.location.origin}${window.location.pathname}?${params.toString()}`;
  navigator.clipboard?.writeText(url).then(() => {
    const prev = els.btnShare.textContent;
    els.btnShare.textContent = "Copied!";
    setTimeout(() => {
      els.btnShare.textContent = prev;
    }, 1500);
  });
}

function renderReport(data) {
  if (data.error) {
    els.statusBar.className = "status-bar fail";
    els.statusBar.textContent = data.error;
    els.results.innerHTML = "";
    return;
  }

  const s = data.summary;
  els.statusBar.className = `status-bar ${s.ok ? "ok" : "fail"}`;
  els.statusBar.textContent =
    `${s.ok ? "PASS" : "FAIL"} — ${s.total_schedules} schedule(s), ` +
    `${s.errors} error(s), ${s.warnings} warning(s), ${s.info} info, ${s.collisions} collision(s)`;

  const parts = [];

  for (const sched of data.schedules) {
    const header = sched.source
      ? `${escapeHtml(sched.label)} <span class="badge">${escapeHtml(sched.expression)}</span>`
      : `<span class="expr-code">${escapeHtml(sched.expression)}</span>`;

    const expandedBadge =
      sched.expanded && sched.expanded !== sched.expression
        ? `<span class="badge">expanded: ${escapeHtml(sched.expanded)}</span>`
        : "";

    let body = "";
    if (sched.parse_error) {
      body += `<div class="diag error"><strong>error:</strong> ${escapeHtml(sched.parse_error)}</div>`;
    } else {
      if (sched.explanation) {
        body += `<p class="meaning">${escapeHtml(sched.explanation)}</p>`;
      }
      for (const d of sched.diagnostics || []) {
        body += `<div class="diag ${escapeHtml(d.severity)}">`;
        body += `<strong>[${escapeHtml(d.severity)} ${escapeHtml(d.code)}]</strong> ${escapeHtml(d.message)}`;
        if (d.hint) {
          body += `<div class="diag-hint">hint: ${escapeHtml(d.hint)}</div>`;
        }
        body += `</div>`;
      }
      if (sched.next_runs && sched.next_runs.length > 0) {
        body += `<div class="hint-inline">Next ${sched.next_runs.length} run(s) (${escapeHtml(data.timezone)}):</div>`;
        body += `<ul class="runs">${sched.next_runs.map((r) => `<li>${escapeHtml(r)}</li>`).join("")}</ul>`;
      }
    }

    parts.push(`<article class="card"><div class="card-title">${header}${expandedBadge}</div>${body}</article>`);
  }

  if (data.overlap) {
    const ov = data.overlap;
    const clean = ov.total_collisions === 0;
    let ovBody = clean
      ? `<p class="meaning">No collisions detected over ${ov.horizon_seconds}s horizon.</p>`
      : `<p class="meaning">${ov.total_collisions} collision(s) detected over ${ov.horizon_seconds}s horizon.</p>`;
    for (const c of ov.collisions || []) {
      const desc =
        c.overlap_seconds === 0
          ? `${escapeHtml(c.first_label)} (<code>${escapeHtml(c.first_expr)}</code>) and ${escapeHtml(c.second_label)} (<code>${escapeHtml(c.second_expr)}</code>) both fire at <code>${escapeHtml(c.first_start)}</code>`
          : `${escapeHtml(c.first_label)} (<code>${escapeHtml(c.first_expr)}</code> @ <code>${escapeHtml(c.first_start)}</code>) overlaps ${escapeHtml(c.second_label)} (<code>${escapeHtml(c.second_expr)}</code> @ <code>${escapeHtml(c.second_start)}</code>) for <strong>${c.overlap_seconds}s</strong>`;
      ovBody += `<div class="diag error">${desc}</div>`;
    }
    if (ov.truncated) {
      ovBody += `<div class="diag-hint">Showing first ${ov.collisions.length} of ${ov.total_collisions} collisions.</div>`;
    }
    parts.push(`<article class="card overlap-card ${clean ? "clean" : ""}"><div class="card-title"><span class="expr-code">Overlap Check</span></div>${ovBody}</article>`);
  }

  els.results.innerHTML = parts.join("");
}

function run() {
  if (!ready) return;

  const ignore = els.ignoreInput.value
    .split(",")
    .map((s) => s.trim())
    .filter(Boolean);

  const common = {
    tz: els.tzInput.value.trim() || "UTC",
    next: Number.parseInt(els.nextInput.value, 10) || 0,
    window: els.windowInput.value.trim() || "0m",
    horizon: els.horizonInput.value.trim() || "30d",
    ignore,
    strict: els.strictToggle.checked,
  };

  let rawJson;
  if (mode === "expr") {
    const expressions = els.exprInput.value
      .split("\n")
      .map((s) => s.trim())
      .filter(Boolean);
    rawJson = inspect_schedules(
      JSON.stringify({
        ...common,
        expressions,
        overlap: els.overlapToggle.checked,
        is_ci: els.ciToggle.checked,
      }),
    );
  } else {
    rawJson = inspect_workflow_yaml(
      JSON.stringify({
        ...common,
        yaml: els.yamlInput.value,
      }),
    );
  }

  renderReport(JSON.parse(rawJson));
}

els.tabExpr.addEventListener("click", () => setMode("expr"));
els.tabYaml.addEventListener("click", () => setMode("yaml"));
els.btnShare.addEventListener("click", copyShareLink);

for (const chip of document.querySelectorAll(".chip[data-preset]")) {
  chip.addEventListener("click", () => {
    const preset = PRESETS[chip.dataset.preset];
    if (!preset) return;
    els.exprInput.value = preset.expr;
    els.overlapToggle.checked = preset.overlap;
    els.ciToggle.checked = preset.ci;
    els.windowInput.value = preset.window;
    setMode("expr");
  });
}

for (const el of [
  els.exprInput,
  els.yamlInput,
  els.tzInput,
  els.nextInput,
  els.windowInput,
  els.horizonInput,
  els.ignoreInput,
  els.overlapToggle,
  els.ciToggle,
  els.strictToggle,
]) {
  el.addEventListener("input", run);
  el.addEventListener("change", run);
}

loadFromUrl();
init()
  .then(() => {
    ready = true;
    run();
  })
  .catch((err) => {
    els.statusBar.className = "status-bar fail";
    els.statusBar.textContent = `Failed to load WASM module: ${err}`;
  });
