import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { MobileDashboard } from "@/components/ddm/MobileDashboard";

const mocks = vi.hoisted(() => ({
  add: vi.fn(),
  clearExternalUrl: vi.fn(),
  extractMediaUrl: vi.fn(),
  readClipboardText: vi.fn(),
  downloads: [] as Array<{ id: string; name: string; status: string }>,
}));

vi.mock("@/lib/ddm-store", async () => {
  const { translate } = await import("@/lib/i18n");
  return {
    useDDM: () => ({
      downloads: mocks.downloads,
      settings: { language: "en", defaultThreads: 8, defaultDir: "" },
      add: mocks.add,
      externalUrl: null,
      clearExternalUrl: mocks.clearExternalUrl,
      t: translate.bind(null, "en"),
    }),
  };
});

vi.mock("@/lib/downloadEngine", () => ({
  extractMediaUrl: mocks.extractMediaUrl,
  readClipboardText: mocks.readClipboardText,
}));

vi.mock("@/components/ddm/DownloadRow", () => ({
  DownloadRow: ({ d }: { d: { name: string } }) => <div>{d.name}</div>,
}));

describe("MobileDashboard", () => {
  beforeEach(() => {
    mocks.add.mockReset().mockResolvedValue(true);
    mocks.clearExternalUrl.mockReset();
    mocks.extractMediaUrl.mockReset().mockResolvedValue({
      url: "https://cdn.example/video.mp4",
      name: "video.mp4",
      mimeType: "video/mp4",
      requestHeaders: {},
    });
    mocks.readClipboardText.mockReset().mockResolvedValue("");
    mocks.downloads = [
      { id: "active", name: "active.mp4", status: "downloading" },
      { id: "done", name: "finished.mp4", status: "completed" },
    ];
  });

  it("adds a direct file matching the selected format", async () => {
    render(<MobileDashboard />);
    const input = screen.getByRole("textbox", { name: "Video or audio URL" });
    fireEvent.change(input, { target: { value: "https://cdn.example/video.mp4" } });
    fireEvent.click(screen.getByRole("button", { name: "Download MP4" }));

    await waitFor(() =>
      expect(mocks.add).toHaveBeenCalledWith("https://cdn.example/video.mp4", 8, "", {
        url: "https://cdn.example/video.mp4",
        name: "video.mp4",
        mimeType: "video/mp4",
        requestHeaders: {},
      }),
    );
    expect(mocks.clearExternalUrl).toHaveBeenCalledOnce();
  });

  it("rejects a media file that does not match the selected format", async () => {
    render(<MobileDashboard />);
    const input = screen.getByRole("textbox", { name: "Video or audio URL" });
    fireEvent.change(input, { target: { value: "https://cdn.example/video.mp4" } });
    fireEvent.click(screen.getByRole("radio", { name: "Audio · MP3 / M4A" }));
    fireEvent.click(screen.getByRole("button", { name: "Download audio" }));

    expect(await screen.findByRole("alert")).toHaveTextContent(
      "No directly playable MP3/M4A stream was found for this link.",
    );
    expect(mocks.add).not.toHaveBeenCalled();
  });

  it("shows native resolver errors returned as strings", async () => {
    mocks.extractMediaUrl.mockRejectedValue("The platform did not provide a direct MP4 stream.");

    render(<MobileDashboard />);
    fireEvent.change(screen.getByRole("textbox", { name: "Video or audio URL" }), {
      target: { value: "https://www.instagram.com/p/example/" },
    });
    fireEvent.click(screen.getByRole("button", { name: "Download MP4" }));

    expect(await screen.findByRole("alert")).toHaveTextContent(
      "The platform did not provide a direct MP4 stream.",
    );
    expect(mocks.add).not.toHaveBeenCalled();
  });

  it("shows completed downloads on the history tab, not in the active list", () => {
    render(<MobileDashboard />);
    fireEvent.click(screen.getByRole("button", { name: "History" }));

    expect(screen.getByText("finished.mp4")).toBeVisible();
    expect(screen.queryByText("active.mp4")).not.toBeInTheDocument();
  });
});
