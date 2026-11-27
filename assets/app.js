/* ==========================================================================
   NoteSheet — browser shell.
   The engine is Rust compiled to WebAssembly; this file is only the UI.
   ========================================================================== */

import init, {
  fit_in_cell,
  merge,
  page_count,
  page_size_of,
  process as processPdf,
  render_preview,
  sheet_grid,
  sheet_size,
  version,
} from "../pkg/notesheet.js";

const MM_TO_PT = 72 / 25.4;

const PRESETS = [
  { id: "1up", rows: 1, cols: 1, orientation: "portrait", label: "1" },
  { id: "2up", rows: 2, cols: 1, orientation: "portrait", label: "2" },
  { id: "3up", rows: 3, cols: 1, orientation: "portrait", label: "3", best: true },
  { id: "4up", rows: 2, cols: 2, orientation: "landscape", label: "4" },
  { id: "6up", rows: 3, cols: 2, orientation: "portrait", label: "6" },
  { id: "8up", rows: 4, cols: 2, orientation: "portrait", label: "8" },
];

const state = {
  engine: null,
  files: [],
  merged: null,
  totalPages: 0,
  selection: new Set(),
  preset: "3up",
  busy: false,
};

const $ = (id) => document.getElementById(id);
let engineReady = null;
let previewToken = 0;

/* ------------------------------------------------------------------ engine */

async function loadEngine() {
  if (state.engine) return state.engine;
  if (engineReady) return engineReady;

  setPill(null, "Loading engine");
  engineReady = init()
    .then(() => {
      state.engine = { processPdf, render_preview, page_count, merge, page_size_of, sheet_size, sheet_grid, fit_in_cell };
      setPill("ready", "Rust engine ready");
      try {
        $("version").textContent = version();
      } catch { /* cosmetic */ }
      return state.engine;
    })
    .catch(() => {
      engineReady = null;
      setPill("error", "Engine failed");
      throw new Error("The PDF engine could not load. Reload the page to try again.");
    });

  return engineReady;
}

function setPill(status, label) {
  const pill = $("engine-pill");
  const text = $("engine-text");
  if (!pill || !text) return;
  pill.classList.remove("is-ready", "is-error");
  if (status) pill.classList.add(`is-${status}`);
  if (label) text.textContent = label;
}

/* ---------------------------------------------------------------- settings */

function settings() {
  const preset = PRESETS.find((p) => p.id === state.preset) ?? PRESETS[2];
  return {
    invert: $("invert").checked,
    whiteBackground: $("whiteBackground").checked,
    preserveImages: $("preserveImages").checked,
    clearBackground: $("clearBackground").checked,
    grayscale: $("grayscale").checked,
    blackWhite: $("blackWhite").checked,

    rows: preset.rows,
    cols: preset.cols,
    paper: $("paper").value,
    orientation: $("orientation").value,
    marginMm: Number($("margin").value),
    gapMm: Number($("gap").value),

    booklet: $("booklet").checked,
    bookletPageNumbers: "each",
    bookletCenterLine: true,
    bookletCreepMm: 0,

    quality: $("quality").value,
    separators: $("separators").checked,
    pageNumbers: $("pageNumbers").checked,
    pageNumberStart: 1,
  };
}

/* -------------------------------------------------------------------- files */

async function addFiles(list) {
  const incoming = Array.from(list).filter((f) => f.name.toLowerCase().endsWith(".pdf") || f.type === "application/pdf");
  if (!incoming.length) return;

  await loadEngine();

  for (const file of incoming) {
    if (state.files.some((f) => f.name === file.name && f.size === file.size)) continue;
    const bytes = new Uint8Array(await file.arrayBuffer());
    let pages = 0;
    try {
      pages = page_count(bytes);
    } catch (error) {
      showError(`“${file.name}” could not be read as a PDF.`);
      continue;
    }
    state.files.push({ name: file.name, size: file.size, bytes, pages });
  }

  await rebuildMerged();
}

async function rebuildMerged() {
  clearError();

  if (!state.files.length) {
    state.merged = null;
    state.totalPages = 0;
    state.selection = new Set();
    renderFiles();
    renderPages();
    updateStats();
    schedulePreview();
    return;
  }

  try {
    state.merged = merge(state.files.map((f) => f.bytes));
    state.totalPages = page_count(state.merged);
    state.selection = new Set(Array.from({ length: state.totalPages }, (_, i) => i + 1));
  } catch (error) {
    showError(typeof error === "string" ? error : "Could not merge those PDFs.");
    state.merged = null;
    state.totalPages = 0;
    state.selection = new Set();
  }

  renderFiles();
  renderPages();
  updateStats();
  schedulePreview();
}

function renderFiles() {
  const list = $("file-list");
  const summary = $("file-summary");

  list.innerHTML = state.files
    .map(
      (file, index) => `<li class="file-chip">
        <span class="name" title="${escapeHtml(file.name)}">${escapeHtml(file.name)}</span>
        <span class="meta">${file.pages} ${file.pages === 1 ? "page" : "pages"}</span>
        <button type="button" data-remove="${index}" aria-label="Remove ${escapeHtml(file.name)}">×</button>
      </li>`
    )
    .join("");

  list.querySelectorAll("[data-remove]").forEach((btn) => {
    btn.addEventListener("click", async () => {
      state.files.splice(Number(btn.dataset.remove), 1);
      await rebuildMerged();
    });
  });

  if (summary) {
    summary.textContent = state.totalPages
      ? `${state.files.length} file${state.files.length === 1 ? "" : "s"} · ${state.totalPages} pages`
      : "";
  }
}

function renderPages() {
  const grid = $("page-grid");
  const bar = $("pages-bar");
  if (!grid || !bar) return;

  bar.hidden = state.totalPages === 0;

  grid.innerHTML = Array.from({ length: state.totalPages }, (_, i) => {
    const page = i + 1;
    const on = state.selection.has(page);
    return `<button class="page-chip" type="button" data-page="${page}" aria-pressed="${on}">${page}</button>`;
  }).join("");

  grid.querySelectorAll("[data-page]").forEach((chip) => {
    chip.addEventListener("click", () => {
      const page = Number(chip.dataset.page);
      if (state.selection.has(page)) state.selection.delete(page);
      else state.selection.add(page);
      chip.setAttribute("aria-pressed", String(state.selection.has(page)));
      updateStats();
      schedulePreview();
    });
  });

  updateSelectionCount();
}

function updateSelectionCount() {
  const el = $("selection-count");
  if (el) {
    el.textContent = `${state.selection.size} of ${state.totalPages} selected`;
  }
}

/* ------------------------------------------------------------------ stats */

function sheetCount() {
  const s = settings();
  const selected = state.selection.size;
  if (!selected) return 0;
  if (s.booklet) return Math.ceil(selected / 4);
  const per = Math.max(1, s.rows * s.cols);
  return Math.ceil(selected / per);
}

function updateStats() {
  const stats = $("stats");
  const run = $("run");
  const selected = state.selection.size;
  const sheets = sheetCount();

  if (!selected) {
    stats.textContent = "";
    run.disabled = true;
    updateSelectionCount();
    return;
  }

  const saved = Math.max(0, selected - sheets);
  stats.innerHTML = `<b>${selected}</b> slides → <b>${sheets}</b> sheet${sheets === 1 ? "" : "s"}${
    saved ? ` · saves <b>${saved}</b> sheet${saved === 1 ? "" : "s"}` : ""
  }`;
  run.disabled = state.busy;
  updateSelectionCount();
}

/* ----------------------------------------------------------------- preview */

function schedulePreview() {
  const token = ++previewToken;
  setTimeout(() => drawPreview(token), 60);
}

function toCanvasScale(sheetW, sheetH, maxW, maxH) {
  return Math.min(maxW / sheetW, maxH / sheetH);
}

async function drawPreview(token) {
  const canvas = $("preview");
  const empty = $("preview-empty");
  if (!canvas || !empty) return;

  if (!state.merged || !state.selection.size) {
    canvas.classList.remove("is-visible");
    empty.hidden = false;
    return;
  }

  const engine = await loadEngine();
  const s = settings();
  const pages = [...state.selection].sort((a, b) => a - b);
  const perSheet = s.booklet ? 2 : Math.max(1, s.rows * s.cols);
  const sheetPages = pages.slice(0, perSheet);

  try {
    const [pageW, pageH] = await engine.page_size_of(state.merged, sheetPages[0] - 1);
    const [sheetW, sheetH] = engine.sheet_size(pageW, pageH, s);

    const rows = s.booklet ? 1 : s.rows;
    const cols = s.booklet ? 2 : s.cols;
    const orientation = s.booklet ? "landscape" : s.orientation;
    const geom = engine.sheet_size(pageW, pageH, { ...s, orientation });
    const [finalW, finalH] = s.booklet ? geom : [sheetW, sheetH];

    const grid = engine.sheet_grid(finalW, finalH, rows, cols, s.marginMm * MM_TO_PT, s.gapMm * MM_TO_PT);

    const scale = toCanvasScale(finalW, finalH, 520, 700);
    canvas.width = Math.round(finalW * scale);
    canvas.height = Math.round(finalH * scale);

    const ctx = canvas.getContext("2d");
    ctx.fillStyle = "#ffffff";
    ctx.fillRect(0, 0, canvas.width, canvas.height);

    for (let i = 0; i < sheetPages.length && i < grid.cells.length; i += 1) {
      if (token !== previewToken) return;

      const page = sheetPages[i];
      const cell = grid.cells[i];
      const rendered = engine.render_preview([state.merged], page, s, 900);

      const [pw, ph] = engine.page_size_of(state.merged, page - 1);
      const fit = engine.fit_in_cell(cell.x, cell.y, cell.w, cell.h, pw, ph);

      // Draw the filtered page into an offscreen canvas, then blit it into place.
      const off = document.createElement("canvas");
      off.width = rendered.width;
      off.height = rendered.height;
      const offCtx = off.getContext("2d");
      const imageData = new ImageData(
        new Uint8ClampedArray(rendered.rgba),
        rendered.width,
        rendered.height
      );
      offCtx.putImageData(imageData, 0, 0);

      const x = fit[0] * scale;
      const y = (finalH - fit[1] - fit[3]) * scale; // canvas origin is top-left
      ctx.drawImage(off, x, y, fit[2] * scale, fit[3] * scale);
    }

    if (s.separators) {
      ctx.save();
      ctx.strokeStyle = "rgba(15, 23, 42, 0.35)";
      ctx.setLineDash([4, 4]);
      ctx.lineWidth = 1;
      for (const line of grid.lines) {
        ctx.beginPath();
        ctx.moveTo(line.x1 * scale, (finalH - line.y1) * scale);
        ctx.lineTo(line.x2 * scale, (finalH - line.y2) * scale);
        ctx.stroke();
      }
      ctx.restore();
    }

    if (s.pageNumbers) {
      ctx.save();
      ctx.fillStyle = "rgba(15, 23, 42, 0.65)";
      ctx.font = `${Math.max(8, 9 * scale)}px ui-sans-serif, system-ui, sans-serif`;
      ctx.textAlign = "right";
      ctx.fillText(String(s.pageNumberStart), canvas.width - 10 * scale, canvas.height - 8 * scale);
      ctx.restore();
    }

    const badge = $("pipeline-badge");
    const raster = (s.invert && s.preserveImages) || s.clearBackground || s.grayscale || s.blackWhite;
    badge.textContent = raster ? "Raster pipeline" : "Vector pipeline";
    badge.classList.toggle("is-vector", !raster);

    canvas.classList.add("is-visible");
    empty.hidden = true;
  } catch (error) {
    canvas.classList.remove("is-visible");
    empty.hidden = false;
    empty.innerHTML = `<p>${escapeHtml(typeof error === "string" ? error : "Could not build the preview.")}</p>`;
  }
}

/* -------------------------------------------------------------------- run */

async function run() {
  if (state.busy || !state.merged || !state.selection.size) return;

  state.busy = true;
  updateStats();
  clearError();
  $("result").hidden = true;

  const runButton = $("run");
  const original = runButton.textContent;
  runButton.innerHTML = "Working…";

  try {
    const engine = await loadEngine();
    const pages = [...state.selection].sort((a, b) => a - b);

    await new Promise((resolve) => requestAnimationFrame(() => resolve()));

    const result = engine.processPdf([state.merged], pages, settings());

    const blob = new Blob([result.bytes], { type: "application/pdf" });
    const url = URL.createObjectURL(blob);

    const link = $("download");
    link.href = url;
    link.download = "notesheet.pdf";
    link.textContent = "Download PDF";

    $("result-title").textContent = `${result.sheets} sheet${result.sheets === 1 ? "" : "s"} ready`;
    $("result-sub").textContent =
      `${pages.length} slides · ${(blob.size / 1024 / 1024).toFixed(2)} MB · ${result.pipeline} pipeline`;
    $("result").hidden = false;

    // Trigger the download straight away, like the reference app.
    link.click();
  } catch (error) {
    showError(typeof error === "string" ? error : error?.message || "Could not build the PDF.");
  } finally {
    state.busy = false;
    runButton.textContent = original;
    updateStats();
  }
}

/* ------------------------------------------------------------------ errors */

function showError(message) {
  const box = $("error");
  if (!box) return;
  box.textContent = message;
  box.hidden = false;
}
function clearError() {
  const box = $("error");
  if (!box) return;
  box.hidden = true;
  box.textContent = "";
}
const escapeHtml = (value) =>
  String(value).replace(/[&<>"']/g, (c) =>
    ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" }[c])
  );

/* ------------------------------------------------------------------- wire */

function renderPresets() {
  const host = $("presets");
  host.innerHTML = PRESETS.map(
    (preset) =>
      `<button class="preset" type="button" data-preset="${preset.id}" aria-pressed="${
        state.preset === preset.id
      }">${preset.label}${preset.best ? '<span class="best">BEST</span>' : ""}</button>`
  ).join("");

  host.querySelectorAll("[data-preset]").forEach((button) => {
    button.addEventListener("click", () => {
      state.preset = button.dataset.preset;
      const preset = PRESETS.find((p) => p.id === state.preset);
      $("orientation").value = preset.orientation;
      host.querySelectorAll("[data-preset]").forEach((b) =>
        b.setAttribute("aria-pressed", String(b.dataset.preset === state.preset))
      );
      updateStats();
      schedulePreview();
    });
  });
}

function wire() {
  const zone = $("dropzone");
  const input = $("file-input");

  zone.addEventListener("click", (event) => {
    if (!event.target.closest("button")) input.click();
  });
  zone.addEventListener("keydown", (event) => {
    if (event.key === "Enter" || event.key === " ") {
      event.preventDefault();
      input.click();
    }
  });
  input.addEventListener("change", async () => {
    if (input.files?.length) await addFiles(input.files);
    input.value = "";
  });

  let depth = 0;
  zone.addEventListener("dragenter", (e) => { e.preventDefault(); depth += 1; zone.classList.add("is-drag"); });
  zone.addEventListener("dragover", (e) => { e.preventDefault(); zone.classList.add("is-drag"); });
  zone.addEventListener("dragleave", (e) => {
    e.preventDefault();
    depth = Math.max(0, depth - 1);
    if (!depth) zone.classList.remove("is-drag");
  });
  zone.addEventListener("drop", async (e) => {
    e.preventDefault();
    depth = 0;
    zone.classList.remove("is-drag");
    if (e.dataTransfer?.files?.length) await addFiles(e.dataTransfer.files);
  });
  window.addEventListener("dragover", (e) => e.preventDefault());
  window.addEventListener("drop", (e) => e.preventDefault());

  document.querySelectorAll("[data-select]").forEach((button) => {
    button.addEventListener("click", () => {
      const mode = button.dataset.select;
      if (mode === "all") state.selection = new Set(Array.from({ length: state.totalPages }, (_, i) => i + 1));
      if (mode === "none") state.selection = new Set();
      if (mode === "flip") {
        const flipped = new Set();
        for (let page = 1; page <= state.totalPages; page += 1) {
          if (!state.selection.has(page)) flipped.add(page);
        }
        state.selection = flipped;
      }
      renderPages();
      updateStats();
      schedulePreview();
    });
  });

  $("range-apply").addEventListener("click", () => {
    const parsed = parseRange($("range-input").value, state.totalPages);
    if (!parsed.size) {
      showError("That range did not match any pages. Try something like 1-3, 7.");
      return;
    }
    clearError();
    state.selection = parsed;
    renderPages();
    updateStats();
    schedulePreview();
  });

  // Any control change refreshes the preview.
  ["paper", "orientation", "margin", "gap", "quality", "invert", "whiteBackground",
   "preserveImages", "clearBackground", "grayscale", "blackWhite", "separators",
   "pageNumbers", "booklet"].forEach((id) => {
    $(id).addEventListener("change", () => {
      if (id === "margin") $("margin-val").textContent = `${$("margin").value} mm`;
      if (id === "gap") $("gap-val").textContent = `${$("gap").value} mm`;
      updateStats();
      schedulePreview();
    });
  });
  $("margin").addEventListener("input", () => { $("margin-val").textContent = `${$("margin").value} mm`; });
  $("gap").addEventListener("input", () => { $("gap-val").textContent = `${$("gap").value} mm`; });

  $("run").addEventListener("click", run);
}

function parseRange(text, max) {
  const out = new Set();
  for (const chunk of String(text).split(",")) {
    const part = chunk.trim();
    if (!part) continue;
    const match = part.match(/^(\d+)\s*-\s*(\d+)$/);
    if (match) {
      const a = Number(match[1]);
      const b = Number(match[2]);
      for (let page = Math.min(a, b); page <= Math.max(a, b); page += 1) {
        if (page >= 1 && page <= max) out.add(page);
      }
    } else if (/^\d+$/.test(part)) {
      const page = Number(part);
      if (page >= 1 && page <= max) out.add(page);
    }
  }
  return out;
}

function boot() {
  renderPresets();
  wire();
  setPill(null, "Rust engine");
  if ("requestIdleCallback" in window) {
    requestIdleCallback(() => loadEngine().catch(() => {}), { timeout: 4000 });
  } else {
    setTimeout(() => loadEngine().catch(() => {}), 2000);
  }
}

if (document.readyState === "loading") {
  document.addEventListener("DOMContentLoaded", boot);
} else {
  boot();
}
