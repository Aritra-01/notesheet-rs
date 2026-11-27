/**
 * NoteSheet engine checks.
 *
 * A direct port of the reference test suite (test/engine.test.ts), driven
 * against the same WebAssembly build the browser runs. Every feature of the
 * engine is exercised here, including a full render -> filter -> impose ->
 * compose round trip.
 *
 *   node test/checks.mjs
 */

import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import { dirname, resolve } from "node:path";

import init, {
  adaptive_threshold,
  apply_filters,
  booklet_sheets,
  detect_background,
  dominant_color,
  fit_in_cell,
  luma,
  merge,
  page_count,
  process as processPdf,
  sheet_grid,
  sheet_size,
  smart_invert_labels,
  version,
  white_point_strength,
} from "../pkg/notesheet.js";

const here = dirname(fileURLToPath(import.meta.url));
await init({ module_or_path: readFileSync(resolve(here, "../pkg/notesheet_bg.wasm")) });

/* --------------------------------------------------------------- fixtures */

/** Build a dark-navy slide deck: one filled page with white text each. */
function buildSlidePdf(pageCount = 3) {
  const objects = [];
  const push = (body) => {
    objects.push(body);
    return objects.length;
  };

  push(null); // 1 Catalog
  push(null); // 2 Pages
  const fontId = push(
    "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >>"
  );

  const kids = [];
  for (let i = 1; i <= pageCount; i += 1) {
    const text = `Test Slide #${i} - Lecture Notes`;
    const content =
      `0.08 0.12 0.18 rg 0 0 800 450 re f\n` +
      `1 1 1 rg BT /F1 28 Tf 60 350 Td (${text}) Tj ET`;
    const contentId = push(
      `<< /Length ${Buffer.byteLength(content, "latin1")} >>\nstream\n${content}\nendstream`
    );
    kids.push(
      push(
        `<< /Type /Page /Parent 2 0 R /MediaBox [0 0 800 450] ` +
          `/Resources << /Font << /F1 ${fontId} 0 R >> >> /Contents ${contentId} 0 R >>`
      )
    );
  }

  objects[0] = "<< /Type /Catalog /Pages 2 0 R >>";
  objects[1] = `<< /Type /Pages /Kids [${kids
    .map((id) => `${id} 0 R`)
    .join(" ")}] /Count ${kids.length} >>`;

  let pdf = "%PDF-1.4\n";
  const offsets = [];
  for (let i = 0; i < objects.length; i += 1) {
    offsets.push(Buffer.byteLength(pdf, "latin1"));
    pdf += `${i + 1} 0 obj\n${objects[i]}\nendobj\n`;
  }
  const xrefStart = Buffer.byteLength(pdf, "latin1");
  pdf += `xref\n0 ${objects.length + 1}\n0000000000 65535 f \n`;
  for (const offset of offsets) pdf += `${String(offset).padStart(10, "0")} 00000 n \n`;
  pdf += `trailer\n<< /Size ${objects.length + 1} /Root 1 0 R >>\nstartxref\n${xrefStart}\n%%EOF\n`;
  return Buffer.from(pdf, "latin1");
}

function navyBuffer(width, height) {
  const data = new Uint8Array(width * height * 4);
  for (let i = 0; i < data.length; i += 4) {
    data[i] = 18;
    data[i + 1] = 25;
    data[i + 2] = 40;
    data[i + 3] = 255;
  }
  return data;
}

const DEFAULT_SETTINGS = {
  invert: true,
  whiteBackground: true,
  preserveImages: true,
  clearBackground: false,
  grayscale: false,
  blackWhite: false,
  rows: 3,
  cols: 1,
  paper: "a4",
  orientation: "portrait",
  marginMm: 10,
  gapMm: 4,
  booklet: false,
  bookletPageNumbers: "each",
  bookletCenterLine: true,
  bookletCreepMm: 0,
  quality: "medium",
  separators: false,
  pageNumbers: false,
  pageNumberStart: 1,
};

/* ------------------------------------------------------------------ runner */

let passed = 0;
let failed = 0;

function check(name, condition, detail = "") {
  if (condition) {
    passed += 1;
    console.log(`  \u001b[32mPASS\u001b[0m ${name}${detail ? ` â€” ${detail}` : ""}`);
  } else {
    failed += 1;
    console.log(`  \u001b[31mFAIL\u001b[0m ${name}${detail ? ` â€” ${detail}` : ""}`);
  }
}

function section(title) {
  console.log(`\n${title}`);
}

console.log(`\nNoteSheet engine v${version()}`);

/* -------------------------------------------------------------- 1. luma */
section("1. Luma calculation");
{
  check("black is 0", luma(0, 0, 0) === 0);
  check("white is 255", luma(255, 255, 255) === 255);
  const mid = luma(20, 30, 45);
  check("dark navy is classified as dark", mid < 110, `luma=${mid}`);
  check("weighting favours green", luma(0, 255, 0) > luma(255, 0, 0));
}

/* --------------------------------------------- 2. background and dodge */
section("2. Dominant background and white point");
const W = 100;
const H = 100;
{
  const pixels = navyBuffer(W, H);

  const dom = dominant_color(pixels, W, H);
  check("dominant colour found", dom !== null);
  check("dominant colour covers over 90%", dom && dom.share > 0.9, `share=${dom?.share?.toFixed(3)}`);
  check(
    "dominant colour is the navy fill",
    dom && Math.abs(dom.color[0] - 18) < 2 && Math.abs(dom.color[1] - 25) < 2 && Math.abs(dom.color[2] - 40) < 2,
    dom ? `rgb(${dom.color.map((v) => v.toFixed(1)).join(", ")})` : ""
  );

  const bg = detect_background(pixels, W, H);
  check("dark background detected", bg !== null, bg ? `rgb(${Array.from(bg).join(", ")})` : "");

  const strength = white_point_strength(bg ?? new Float64Array([0, 0, 0]));
  check("per-channel dodge strengths are positive", Array.from(strength).every((v) => v > 0),
    Array.from(strength).map((v) => v.toFixed(3)).join(", "));
  check("dodge strengths stay under 1", Array.from(strength).every((v) => v < 1));

  const lightPage = new Uint8Array(W * H * 4).fill(255);
  check("an already-light page is not flagged", detect_background(lightPage, W, H) === null);
}

/* --------------------------------------------- 3. smart invert labels */
section("3. Smart invert segmentation");
{
  const pixels = navyBuffer(W, H);
  const labels = smart_invert_labels(pixels, W, H);
  check("label count matches pixel count", labels.length === W * H, `${labels.length}`);
  check("dark background is flagged for inversion", labels[0] > 0, `label=${labels[0]}`);
  check("no unknown labels remain", !labels.includes(255));
}

/* ------------------------------------------- 4. Bradley thresholding */
section("4. Bradley adaptive threshold");
{
  const pixels = navyBuffer(W, H);
  const out = adaptive_threshold(pixels, W, H, 16, 5);
  check("output is pure two-tone", out[0] === 0 || out[0] === 255, `value=${out[0]}`);
  const twoTone = Array.from(out).every((_, i) => i % 4 === 3 || out[i] === 0 || out[i] === 255);
  check("every colour channel is 0 or 255", twoTone);
  check("input buffer was not mutated", pixels[0] === 18);
}

/* ------------------------------------------------- 5. layout geometry */
section("5. Layout grid geometry (3-up A4)");
{
  const size = sheet_size(800, 450, { ...DEFAULT_SETTINGS, rows: 3, cols: 1 });
  const [sheetW, sheetH] = size;
  check("A4 portrait is taller than it is wide", sheetW < sheetH, `${sheetW.toFixed(2)} Ã— ${sheetH.toFixed(2)}`);
  check("A4 width is 595.28pt", Math.abs(sheetW - 595.28) < 0.01, `${sheetW.toFixed(2)}`);

  const grid = sheet_grid(sheetW, sheetH, 3, 1, 28, 12);
  check("exactly 3 cells", grid.cells.length === 3, `${grid.cells.length}`);
  check("exactly 2 separator lines", grid.lines.length === 2, `${grid.lines.length}`);

  const first = grid.cells[0];
  const fit = fit_in_cell(first.x, first.y, first.w, first.h, 800, 450);
  check("fitted width stays inside the cell", fit[2] <= first.w + 1e-9, `${fit[2].toFixed(2)} â‰¤ ${first.w.toFixed(2)}`);
  check("fitted height stays inside the cell", fit[3] <= first.h + 1e-9, `${fit[3].toFixed(2)} â‰¤ ${first.h.toFixed(2)}`);
  check(
    "aspect ratio is preserved",
    Math.abs(fit[2] / fit[3] - 800 / 450) < 1e-6
  );

  const landscape = sheet_size(800, 450, { ...DEFAULT_SETTINGS, rows: 2, cols: 2, orientation: "landscape" });
  check("landscape flips the axes", landscape[0] > landscape[1]);

  const original = sheet_size(800, 450, {
    ...DEFAULT_SETTINGS,
    paper: "original",
    orientation: "landscape",
  });
  check("original paper keeps the source size", original[0] === 800 && original[1] === 450);

  const originalPortrait = sheet_size(800, 450, {
    ...DEFAULT_SETTINGS,
    paper: "original",
    orientation: "portrait",
  });
  check(
    "original paper still honours orientation",
    originalPortrait[0] === 450 && originalPortrait[1] === 800,
    `${originalPortrait[0]} × ${originalPortrait[1]}`
  );
}

/* --------------------------------------------------- 6. booklet pairs */
section("6. Booklet imposition");
{
  const sheets = booklet_sheets([1, 2, 3, 4, 5, 6, 7, 8]);
  check("8 pages make 2 folded sheets", sheets.length === 2, `${sheets.length}`);
  check("sheet 1 front is 8 | 1", sheets[0].front.leftPageNum === 8 && sheets[0].front.rightPageNum === 1);
  check("sheet 1 back is 2 | 7", sheets[0].back.leftPageNum === 2 && sheets[0].back.rightPageNum === 7);
  check("sheet 2 front is 6 | 3", sheets[1].front.leftPageNum === 6 && sheets[1].front.rightPageNum === 3);
  check("sheet 2 back is 4 | 5", sheets[1].back.leftPageNum === 4 && sheets[1].back.rightPageNum === 5);

  const padded = booklet_sheets([1, 2, 3, 4, 5]);
  check("5 pages pad up to 2 sheets", padded.length === 2);
  check("padding is blank (page 0)", padded[0].front.leftPageNum === 0);
}

/* ------------------------------------------------------- 7. merging */
section("7. Multi-PDF merging");
const pdf2 = buildSlidePdf(2);
const pdf3 = buildSlidePdf(3);
let mergedBytes = null;
{
  mergedBytes = merge([Uint8Array.from(pdf2), Uint8Array.from(pdf3)]);
  check("merge returns bytes", mergedBytes && mergedBytes.length > 100, `${mergedBytes?.length} bytes`);
  check("merged document has 2 + 3 = 5 pages", page_count(mergedBytes) === 5, `${page_count(mergedBytes)}`);

  const single = merge([Uint8Array.from(pdf2)]);
  check("merging one file keeps its page count", page_count(single) === 2);
  check("the input PDF reports its page count", page_count(pdf3) === 3);
}

/* ------------------------------------------- 8. full pipeline output */
section("8. Booklet PDF generation");
{
  const result = processPdf(
    [Uint8Array.from(mergedBytes)],
    [1, 2, 3, 4, 5],
    { ...DEFAULT_SETTINGS, booklet: true, separators: true, pageNumbers: true }
  );

  check("padded 5 pages yields 2 booklet sheets", result.sheets === 2, `sheets=${result.sheets}`);
  check("output is a PDF", Buffer.from(result.bytes.slice(0, 5)).toString("latin1") === "%PDF-");
  check("output has 4 physical pages", page_count(result.bytes) === 4, `${page_count(result.bytes)}`);
  check("defaults select the raster pipeline", result.pipeline === "raster", result.pipeline);
}

/* ------------------------------------------------ extra feature checks */
section("9. N-up sheets and page selection");
{
  const threeUp = processPdf(
    [Uint8Array.from(mergedBytes)],
    [1, 2, 3, 4, 5],
    { ...DEFAULT_SETTINGS, rows: 3, cols: 1, booklet: false }
  );
  check("3-up over 5 pages makes 2 sheets", page_count(threeUp.bytes) === 2, `${page_count(threeUp.bytes)}`);
  check("sheets counter matches", threeUp.sheets === 2);
  check("pages counter reports the selection", threeUp.pages === 5);

  const subset = processPdf([Uint8Array.from(mergedBytes)], [2, 3], { ...DEFAULT_SETTINGS, rows: 1, cols: 1 });
  check("page selection is honoured", page_count(subset.bytes) === 2, `${page_count(subset.bytes)}`);

  const fourUp = processPdf(
    [Uint8Array.from(mergedBytes)],
    [1, 2, 3, 4],
    { ...DEFAULT_SETTINGS, rows: 2, cols: 2, orientation: "landscape", booklet: false }
  );
  check("4-up puts 4 pages on one sheet", page_count(fourUp.bytes) === 1);
}

section("10. Filter effects");
{
  const pixels = navyBuffer(64, 64);
  const inverted = apply_filters(pixels, 64, 64, DEFAULT_SETTINGS);
  // Dark navy inverts to a light page.
  check("dark background becomes light", inverted[0] > 180, `r=${inverted[0]}`);

  const plain = apply_filters(pixels, 64, 64, { ...DEFAULT_SETTINGS, invert: false });
  check("invert off leaves pixels alone", plain[0] === 18 && plain[2] === 40);

  const gray = apply_filters(pixels, 64, 64, { ...DEFAULT_SETTINGS, grayscale: true });
  check("grayscale equalises channels", gray[0] === gray[1] && gray[1] === gray[2], `${gray[0]},${gray[1]},${gray[2]}`);

  const bw = apply_filters(pixels, 64, 64, { ...DEFAULT_SETTINGS, blackWhite: true });
  check("black & white yields only 0 or 255", bw[0] === 0 || bw[0] === 255);
}

section("11. Pipeline selection");
{
  const vector = processPdf(
    [Uint8Array.from(mergedBytes)],
    [1],
    { ...DEFAULT_SETTINGS, preserveImages: false, rows: 1, cols: 1 }
  );
  check("plain invert uses the vector pipeline", vector.pipeline === "vector", vector.pipeline);

  const raster = processPdf(
    [Uint8Array.from(mergedBytes)],
    [1],
    { ...DEFAULT_SETTINGS, grayscale: true, preserveImages: false, rows: 1, cols: 1 }
  );
  check("grayscale forces the raster pipeline", raster.pipeline === "raster", raster.pipeline);
}

section("12. Error handling");
{
  let threw = false;
  try {
    merge([Uint8Array.from(Buffer.from("not a pdf at all"))]);
  } catch {
    threw = true;
  }
  check("invalid PDFs are rejected", threw);

  threw = false;
  try {
    processPdf([Uint8Array.from(mergedBytes)], [], DEFAULT_SETTINGS);
  } catch {
    threw = true;
  }
  check("an empty page selection is rejected", threw);
}

console.log(
  `\n${failed === 0 ? "\u001b[32m" : "\u001b[31m"}${passed} passed, ${failed} failed\u001b[0m\n`
);
process.exit(failed === 0 ? 0 : 1);
