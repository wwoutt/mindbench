// Mindbench. Copyright (C) 2026 wwoutt. GPL-3.0-or-later.
import { describe, expect, it } from "vitest";
import { fileUri, joinPath, looksLikeText, matchFiles, mentionAt, mentionsIn, promptBlocks } from "./attachments";

describe("attachments", () => {
  it("makes file URIs on Linux and Windows", () => {
    expect(fileUri("/home/me/my project/a#b.rs")).toBe("file:///home/me/my%20project/a%23b.rs");
    expect(fileUri("C:\\Users\\me\\x.ts")).toBe("file:///C:/Users/me/x.ts");
  });

  it("joins a project folder and a relative path", () => {
    expect(joinPath("/p/", "src/a.ts")).toBe("/p/src/a.ts");
    expect(joinPath("C:\\p", "src/a.ts")).toBe("C:\\p\\src\\a.ts");
  });

  it("finds the @ being typed", () => {
    expect(mentionAt("look at @src/ma", 15)).toEqual({ start: 8, query: "src/ma" });
    expect(mentionAt("@", 1)).toEqual({ start: 0, query: "" });
    expect(mentionAt("mail me@home", 12)).toBeNull();
  });

  it("keeps only mentions of real files", () => {
    const files = new Set(["src/a.ts", "README.md"]);
    expect(mentionsIn("fix @src/a.ts, see @README.md and @nope", files)).toEqual(["src/a.ts", "README.md"]);
  });

  it("ranks file name matches before path matches", () => {
    expect(matchFiles(["main/x.ts", "src/main.rs", "a/b.rs"], "main")).toEqual(["src/main.rs", "main/x.ts"]);
  });

  it("tells text files from binaries", () => {
    expect(looksLikeText("notes.md", "")).toBe(true);
    expect(looksLikeText("Makefile", "")).toBe(true);
    expect(looksLikeText("photo.heic", "image/heic")).toBe(false);
    expect(looksLikeText("app.zip", "application/zip")).toBe(false);
  });

  it("builds prompt blocks", () => {
    const blocks = promptBlocks(
      [
        { name: "shot.png", kind: "image", mimeType: "image/png", data: "AAA", size: 3 },
        { name: "log.txt", kind: "text", mimeType: "text/plain", data: "hi", size: 2 },
      ],
      ["src/a.ts"],
      "/p",
    );
    expect(blocks).toEqual([
      { type: "image", mimeType: "image/png", data: "AAA" },
      { type: "resource", resource: { uri: "attachment:///log.txt", mimeType: "text/plain", text: "hi" } },
      { type: "resource_link", uri: "file:///p/src/a.ts", name: "src/a.ts" },
    ]);
  });
});
