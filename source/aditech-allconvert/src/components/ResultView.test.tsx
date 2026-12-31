import { renderToString } from "react-dom/server";
import { describe, expect, it } from "vitest";
import { I18nProvider } from "../i18n";
import type { JobInfo } from "../types";
import { JobList } from "./JobList";
import { outputsOf, ResultView } from "./ResultView";

const job = (tool: string, result: unknown, output = ""): JobInfo => ({ id: "1", tool, title: "งาน.png", input: "C:\\a\\งาน.png", output, status: "completed", progress: 1, stage: "", error: "", result, bytes_in: 100, bytes_out: output ? 50 : 0, created: 1, started: 1, finished: 900 });
const html = (j: JobInfo) => renderToString(<I18nProvider><ResultView j={j} onClose={() => {}} /></I18nProvider>);
const item = { name: "x", path: "C:\\x", size: 5, files: 1, dir: true };
const sums = { sha256_a: "aa11", sha256_b: "bb22", size_a: 1, size_b: 2, lines_added: 1, lines_removed: 0 };

// the exact shapes the engine sends for each tool
const cases: [string, unknown, string, string][] = [
  ["image", { files: ["C:\\a\\งาน-new.webp"], size_after: 50, width: 4, height: 4 }, "C:\\a\\งาน-new.webp", "งาน-new.webp"],
  ["pdf", { files: ["C:\\a\\p1.png", "C:\\a\\p2.png"], size_after: 50 }, "C:\\a\\p1.png", "p2.png"],
  ["office", { files: ["C:\\a\\d.pdf"] }, "C:\\a\\d.pdf", "d.pdf"],
  ["text", { files: ["C:\\a\\d.json"] }, "C:\\a\\d.json", "d.json"],
  ["audio", { files: ["C:\\a\\s.mp3"] }, "C:\\a\\s.mp3", "s.mp3"],
  ["video", { files: ["C:\\a\\v.mp4"] }, "C:\\a\\v.mp4", "v.mp4"],
  ["archive", { files: ["C:\\a\\z.7z"] }, "C:\\a\\z.7z", "z.7z"],
  ["extract", { folder: "C:\\a\\out", files: 12, bytes: 50 }, "C:\\a\\out", "out"],
  ["model3d", { files: ["C:\\a\\m.glb"] }, "C:\\a\\m.glb", "m.glb"],
  ["metadata", { files: ["C:\\a\\c.jpg"] }, "C:\\a\\c.jpg", "c.jpg"],
  ["split", { files: ["C:\\a\\f.001"] }, "C:\\a\\f.001", "f.001"],
  ["join", { files: ["C:\\a\\f.bin"] }, "C:\\a\\f.bin", "f.bin"],
  ["install", { engine: "ffmpeg", package: "Gyan.FFmpeg" }, "", "งาน.png"],
  ["folder", { root: "C:\\", total: 5, files: 1, children: [item], largest: [item], by_ext: [] }, "", "C:\\x"],
  ["duplicates", { scanned: 2, wasted: 5, groups: [{ size: 5, hash: "h", files: ["C:\\one", "C:\\two"] }] }, "", "two"],
  ["compare", { identical: false, first_difference: 3, text_diff: "+a\n-b", ...sums }, "", "bb22"],
  ["future", null, "", "งาน.png"],
  ["future", "odd", "", "งาน.png"],
];

describe("view result", () => {
  it.each(cases)("%s opens without an error", (tool, result, output, want) => {
    expect(html(job(tool, result, output))).toContain(want);
  });
  const analysis = { path: "C:\\q.png", name: "q.png", size: 3, detected: { mime: "image/png", real_ext: "png", name_ext: "png", category: "image", mismatch: false, description: "" }, modified: 1, created: 1, readonly: false, hidden: false, md5: "m", sha1: "s", sha256: "cafe", width: 1, height: 1, integrity_note: "" };
  it.each(["ok", "damaged", "unchecked", "something-new", undefined])("analysis with integrity %s", (integrity) => {
    expect(html(job("analyze", { ...analysis, integrity }))).toContain("cafe");
  });
  it("lists output files", () => {
    expect(outputsOf(job("extract", { files: 12 }, "C:\\out"))).toEqual(["C:\\out"]);
    expect(outputsOf(job("install", {}))).toEqual([]);
  });
  it("shows the button and a readable error in the queue", () => {
    const failed = { ...job("video", null), id: "2", status: "failed" as const, error: "need_engine:ffmpeg:" };
    const h = renderToString(<I18nProvider><JobList jobs={[job("image", {}), failed]} onOpen={() => {}} onClear={() => {}} /></I18nProvider>);
    expect(h).toContain("FFmpeg");
    expect(h).not.toContain("need_engine");
  });
});
