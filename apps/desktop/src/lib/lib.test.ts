// SPDX-License-Identifier: Apache-2.0
import { describe, expect, it } from "vitest";
import { computeGraph } from "./graph";
import { parseDiff, diffStats } from "./diff";
import { ago, bytes, baseName, parentPath, stripAnsi, languageFor } from "./format";
import type { Commit } from "../types";

const c = (sha: string, parents: string[]): Commit => ({ sha, short: sha, parents, author: "", email: "", date: 0, refs: [], subject: sha });

describe("graph", () => {
  it("linear history stays in lane 0", () => {
    const rows = computeGraph([c("c", ["b"]), c("b", ["a"]), c("a", [])]);
    expect(rows.map((r) => r.lane)).toEqual([0, 0, 0]);
  });
  it("merge opens and closes a second lane", () => {
    // m merges f into b; f's parent is a; b's parent is a
    const rows = computeGraph([c("m", ["b", "f"]), c("f", ["a"]), c("b", ["a"]), c("a", [])]);
    expect(rows[0].parentLanes).toEqual([0, 1]);
    expect(rows[1].lane).toBe(1);
    expect(rows[2].lane).toBe(0);
    expect(rows[3].lane).toBe(0);
    expect(rows[3].lanesAfter.length).toBe(0);
  });
});

describe("diff", () => {
  it("parses hunks with line numbers", () => {
    const d = "diff --git a/x b/x\n--- a/x\n+++ b/x\n@@ -1,2 +1,2 @@\n ctx\n-old\n+new\n";
    const lines = parseDiff(d);
    const add = lines.find((l) => l.kind === "add")!;
    expect(add.newNo).toBe(2);
    expect(lines.find((l) => l.kind === "del")!.oldNo).toBe(2);
    expect(diffStats(lines)).toEqual({ added: 1, removed: 1 });
  });
});

describe("format", () => {
  it("formats sizes and paths", () => {
    expect(bytes(512)).toBe("512 B");
    expect(bytes(1536)).toBe("1.5 KB");
    expect(bytes(50 * 1024 * 1024)).toBe("50 MB");
    expect(baseName("a/b/c.txt")).toBe("c.txt");
    expect(baseName("C:\\x\\y")).toBe("y");
    expect(parentPath("a/b/c")).toBe("a/b");
    expect(parentPath("c")).toBe("");
    expect(stripAnsi("\u001b[32mok\u001b[0m")).toBe("ok");
    expect(languageFor("TSX")).toBe("typescript");
  });
  it("relative time", () => {
    expect(ago(1000, 2000)).toBe("just now");
    expect(ago(0, 3 * 3600 * 1000)).toBe("3 h ago");
  });
});
