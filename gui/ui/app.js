// LaptopCare window. All work happens in Rust; this file only shows results.
// Text is always inserted with textContent, never as HTML.
"use strict";

const invoke = window.__TAURI__.core.invoke;
const $ = (id) => document.getElementById(id);

const SEVERITY = {
  ok: { label: "OK", symbol: "✓" },
  info: { label: "Info", symbol: "i" },
  warning: { label: "Atenție", symbol: "!" },
  critical: { label: "Critic", symbol: "✕" },
};

function el(tag, className, text) {
  const node = document.createElement(tag);
  if (className) node.className = className;
  if (text !== undefined) node.textContent = text;
  return node;
}

function setStatus(id, text, isError = false) {
  const node = $(id);
  node.textContent = text;
  node.classList.toggle("error", isError);
}

/** Disables a button and announces progress while `work` runs. */
async function busy(button, statusId, message, work) {
  button.disabled = true;
  button.setAttribute("aria-busy", "true");
  setStatus(statusId, message);
  try {
    await work();
  } catch (err) {
    setStatus(statusId, String(err), true);
  } finally {
    button.disabled = false;
    button.removeAttribute("aria-busy");
  }
}

function findingCard(f) {
  const s = SEVERITY[f.severity] || SEVERITY.info;
  const li = el("li", `card ${f.severity}`);
  const h = el("h3");
  const badge = el("span", `badge ${f.severity}`, `${s.symbol} ${s.label}`);
  h.append(badge, el("span", null, f.title));
  li.append(h);
  if (f.explanation) li.append(el("p", null, f.explanation));
  if (f.action) {
    const p = el("p");
    p.append(el("span", "action", "Ce poți face: "), document.createTextNode(f.action));
    li.append(p);
  }
  return li;
}

// 1. Check
$("btn-check").addEventListener("click", () =>
  busy($("btn-check"), "check-status", "Se verifică laptopul… durează câteva secunde.", async () => {
    const v = await invoke("run_check");
    const overall = $("overall");
    overall.textContent = v.overall_text;
    overall.className = `overall ${v.overall}`;

    const problems = v.findings.filter((f) => f.severity !== "ok");
    const fine = v.findings.filter((f) => f.severity === "ok");
    $("findings").replaceChildren(...problems.map(findingCard));
    $("ok-list").replaceChildren(...fine.map(findingCard));
    $("ok-count").textContent = String(fine.length);
    $("ok-box").open = problems.length === 0;
    $("it-details").textContent = v.details;

    $("check-result").hidden = false;
    setStatus("check-status", "Verificare terminată.");
    overall.focus();
    loadRestart();
  })
);

// 2. Cleanup
let lastScan = null;

$("btn-scan").addEventListener("click", () =>
  busy($("btn-scan"), "scan-status", "Se caută fișiere temporare… poate dura un minut.", async () => {
    const v = await invoke("scan_cleanup");
    lastScan = v;
    $("scan-summary").textContent = v.summary;
    $("categories").replaceChildren(
      ...v.categories.map((c) => el("li", null, c.text))
    );
    const files = v.files.map((f) => el("li", null, `${f.size_text} — ${f.path}`));
    if (v.more_text) files.push(el("li", null, v.more_text));
    $("files").replaceChildren(...files);
    $("files-box").hidden = v.safe_count === 0;
    $("apply-box").hidden = v.safe_count === 0;

    $("scan-result").hidden = false;
    setStatus("scan-status", "Căutare terminată. Nu s-a modificat nimic.");
    $("scan-summary").focus();
  })
);

const dialog = $("confirm");
const input = $("confirm-input");
const confirmButton = $("btn-confirm");

$("btn-apply").addEventListener("click", () => {
  if (!lastScan) return;
  $("confirm-desc").textContent =
    `Se mută în Coșul de reciclare: ${lastScan.safe_count_text} ` +
    `(${lastScan.safe_size_text}). Documentele tale nu sunt atinse.`;
  input.value = "";
  confirmButton.disabled = true;
  dialog.showModal();
  input.focus();
});

input.addEventListener("input", () => {
  confirmButton.disabled = input.value.trim() !== "DA";
});

$("btn-cancel").addEventListener("click", () => dialog.close());

dialog.addEventListener("close", () => {
  if (dialog.returnValue !== "confirmed") {
    setStatus("scan-status", "Anulat. Nu am mutat nimic.");
  }
  dialog.returnValue = "";
  $("btn-apply").focus();
});

$("confirm-form").addEventListener("submit", (event) => {
  event.preventDefault();
  if (input.value.trim() !== "DA") return;
  const typed = input.value;
  dialog.close("confirmed");
  busy($("btn-apply"), "scan-status", "Se mută fișierele în Coșul de reciclare…", async () => {
    // Rust checks the typed word again before doing anything.
    const v = await invoke("apply_cleanup", { confirmation: typed });
    lastScan = null;
    $("apply-box").hidden = true;
    $("scan-summary").textContent = v.message;
    setStatus("scan-status", "Gata. Poți căuta din nou oricând.");
    $("scan-summary").focus();
  });
});

// 3. Restart
async function loadRestart() {
  try {
    const v = await invoke("restart_status");
    $("restart-text").textContent = v.message;
    $("btn-snooze").hidden = !v.needed;
  } catch (err) {
    $("restart-text").textContent = "Nu am putut verifica dacă este nevoie de repornire.";
  }
}

$("btn-snooze").addEventListener("click", () =>
  busy($("btn-snooze"), "restart-status", "Se amână mementoul…", async () => {
    setStatus("restart-status", await invoke("snooze_reminder"));
  })
);

loadRestart();
