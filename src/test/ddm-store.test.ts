import { describe, expect, it } from "vitest";
import { appendRecentSpeedSamples, createThreadSegments } from "@/lib/ddm-store";
import { extractSharedUrl } from "@/hooks/useShareIntent";
import {
  extractDownloadFormatFromDeepLink,
  extractDownloadUrlFromDeepLink,
  isTauriRuntime,
} from "@/lib/downloadEngine";

describe("isTauriRuntime", () => {
  it("uses Tauri's official runtime marker", () => {
    const previous = Object.getOwnPropertyDescriptor(globalThis, "isTauri");
    Object.defineProperty(globalThis, "isTauri", { value: true, configurable: true });

    expect(isTauriRuntime()).toBe(true);

    if (previous) Object.defineProperty(globalThis, "isTauri", previous);
    else Reflect.deleteProperty(globalThis, "isTauri");
  });
});

describe("createThreadSegments", () => {
  it("divides byte ranges without gaps or overlap", () => {
    const segments = createThreadSegments(10, 3);

    expect(segments).toEqual([
      { start: 0, end: 2, size: 3, done: 0 },
      { start: 3, end: 5, size: 3, done: 0 },
      { start: 6, end: 9, size: 4, done: 0 },
    ]);
    expect(segments.reduce((total, segment) => total + segment.size, 0)).toBe(10);
  });

  describe("extractSharedUrl", () => {
    it("extracts a web URL from Android shared text", () => {
      expect(extractSharedUrl("Check this out: https://example.com/video.mp4?x=1")).toBe(
        "https://example.com/video.mp4?x=1",
      );
    });

    it("ignores non-web and malformed shared text", () => {
      expect(extractSharedUrl("file:///storage/video.mp4")).toBeNull();
      expect(extractSharedUrl("nothing to download")).toBeNull();
    });
  });

  describe("extractDownloadUrlFromDeepLink", () => {
    it("extracts download URLs from supported DDM deep links", () => {
      expect(
        extractDownloadUrlFromDeepLink("ddm://download?url=https%3A%2F%2Fexample.com%2Ffile.zip"),
      ).toBe("https://example.com/file.zip");
      expect(
        extractDownloadUrlFromDeepLink("ddm://add?url=https%3A%2F%2Fexample.com%2Fvideo.mp4"),
      ).toBe("https://example.com/video.mp4");
    });

    it("rejects unsupported schemes, actions, and download protocols", () => {
      expect(() => extractDownloadUrlFromDeepLink("https://example.com")).toThrow(
        "Unsupported DDM deep link",
      );
      expect(() =>
        extractDownloadUrlFromDeepLink("ddm://settings?url=https%3A%2F%2Fx.test"),
      ).toThrow("Unsupported DDM deep link");
      expect(() =>
        extractDownloadUrlFromDeepLink("ddm://download?url=file%3A%2F%2F%2Ffile.zip"),
      ).toThrow("Only HTTP and HTTPS");
    });

    it("extracts an optional video or audio format", () => {
      expect(
        extractDownloadFormatFromDeepLink(
          "ddm://download?url=https%3A%2F%2Fexample.com%2Fwatch&format=video",
        ),
      ).toBe("video");
      expect(
        extractDownloadFormatFromDeepLink(
          "ddm://download?url=https%3A%2F%2Fexample.com%2Faudio&format=audio",
        ),
      ).toBe("audio");
      expect(extractDownloadFormatFromDeepLink("ddm://download?url=https%3A%2F%2Fx.test")).toBe(
        undefined,
      );
    });
  });

  it("does not create empty ranges when the file is smaller than the thread count", () => {
    expect(createThreadSegments(2, 16)).toEqual([
      { start: 0, end: 0, size: 1, done: 0 },
      { start: 1, end: 1, size: 1, done: 0 },
    ]);
  });

  it("rejects invalid file sizes and thread counts", () => {
    expect(() => createThreadSegments(0, 1)).toThrow("valid file size");
    expect(() => createThreadSegments(10, 0)).toThrow("between 1 and 16");
    expect(() => createThreadSegments(10, 17)).toThrow("between 1 and 16");
  });
});

describe("estimated download speed", () => {
  it("averages samples over a four-second window", () => {
    const first = appendRecentSpeedSamples([], 8 * 1024 * 1024, 10_000);
    const second = appendRecentSpeedSamples(first.samples, 4 * 1024 * 1024, 12_000);
    const third = appendRecentSpeedSamples(second.samples, 12 * 1024 * 1024, 13_000);

    expect(third.average).toBeCloseTo(8 * 1024 * 1024);
    expect(third.samples).toHaveLength(3);
  });

  it("drops samples older than four seconds", () => {
    const first = appendRecentSpeedSamples([], 20 * 1024 * 1024, 10_000);
    const second = appendRecentSpeedSamples(first.samples, 10 * 1024 * 1024, 14_001);

    expect(second.average).toBeCloseTo(10 * 1024 * 1024);
    expect(second.samples).toHaveLength(1);
  });
});
