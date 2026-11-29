import { useEffect, useState, type FormEvent } from "react";
import { ClipboardPaste, Download, History, Music2, Video } from "lucide-react";
import { DownloadRow } from "@/components/ddm/DownloadRow";
import { useDDM } from "@/lib/ddm-store";
import { extractMediaUrl, readClipboardText } from "@/lib/downloadEngine";

type MediaFormat = "mp4" | "audio";
type MobileTab = "download" | "history";

export function MobileDashboard() {
  const { downloads, settings, add, externalUrl, clearExternalUrl, t } = useDDM();
  const [url, setUrl] = useState("");
  const [format, setFormat] = useState<MediaFormat>("mp4");
  const [tab, setTab] = useState<MobileTab>("download");
  const [error, setError] = useState("");
  const [isAdding, setIsAdding] = useState(false);

  useEffect(() => {
    if (externalUrl) {
      setUrl(externalUrl);
      setTab("download");
      setError("");
    }
  }, [externalUrl]);

  const activeDownloads = downloads.filter(
    (download) =>
      download.status !== "completed" &&
      download.status !== "error" &&
      download.status !== "cancelled",
  );
  const history = downloads.filter((download) =>
    ["completed", "error", "cancelled"].includes(download.status),
  );

  const paste = async () => {
    setError("");
    try {
      const clipboard = await readClipboardText();
      if (clipboard.trim()) setUrl(clipboard.trim());
    } catch {
      setError(t("clipboardBlocked"));
    }
  };

  const startDownload = async (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    setError("");
    setIsAdding(true);
    try {
      const media = await extractMediaUrl(url.trim(), format === "mp4" ? "video" : "audio");
      const matchesFormat =
        format === "mp4"
          ? media.mimeType === "video/mp4"
          : ["audio/mpeg", "audio/mp3", "audio/mp4"].includes(media.mimeType);
      if (!matchesFormat) {
        setError(t("mediaFormatMismatch", { format: format === "mp4" ? "MP4" : "MP3/M4A" }));
        return;
      }

      const added = await add(media.url, settings.defaultThreads, settings.defaultDir, media);
      if (added) {
        setUrl("");
        clearExternalUrl();
        setTab("download");
      }
    } catch (downloadError) {
      setError(
        downloadError instanceof Error
          ? downloadError.message
          : typeof downloadError === "string" && downloadError.trim()
            ? downloadError
            : t("couldNotStartDownload"),
      );
    } finally {
      setIsAdding(false);
    }
  };

  return (
    <div className="min-h-[100dvh] pb-24">
      <header
        className="sticky top-0 z-30 border-b border-border bg-background/90 px-5 pb-4 backdrop-blur-xl"
        style={{ paddingTop: "max(0.75rem, env(safe-area-inset-top))" }}
      >
        <div className="mx-auto flex max-w-xl items-center gap-3">
          <div className="grid h-10 w-10 place-items-center rounded-xl bg-primary text-primary-foreground">
            <Download className="h-5 w-5" />
          </div>
          <div>
            <h1 className="text-lg font-bold tracking-tight text-foreground">DDM</h1>
            <p className="text-xs text-muted-foreground">{t("mobileTitle")}</p>
          </div>
        </div>
      </header>

      <main className="mx-auto max-w-xl space-y-5 px-4 py-6">
        {tab === "download" ? (
          <>
            <section>
              <h2 className="text-2xl font-bold tracking-tight text-foreground">
                {t("mobileTitle")}
              </h2>
              <p className="mt-1 text-sm text-muted-foreground">{t("mobileDescription")}</p>
            </section>

            <form
              onSubmit={(event) => void startDownload(event)}
              className="space-y-5 rounded-2xl border border-border bg-card p-4 shadow-xl"
            >
              <div>
                <label
                  htmlFor="mobile-media-url"
                  className="mb-2 block text-sm font-medium text-card-foreground"
                >
                  {t("mediaUrl")}
                </label>
                <div className="flex gap-2">
                  <input
                    id="mobile-media-url"
                    type="url"
                    inputMode="url"
                    autoCapitalize="none"
                    autoCorrect="off"
                    value={url}
                    onChange={(event) => setUrl(event.target.value)}
                    placeholder={t("mediaUrlPlaceholder")}
                    className="min-w-0 flex-1 rounded-xl border border-input bg-background px-3 py-3 text-sm text-foreground outline-none focus:ring-2 focus:ring-ring"
                  />
                  <button
                    type="button"
                    onClick={() => void paste()}
                    aria-label={t("paste")}
                    className="grid w-12 shrink-0 place-items-center rounded-xl border border-input text-muted-foreground transition-colors hover:bg-accent hover:text-accent-foreground"
                  >
                    <ClipboardPaste className="h-5 w-5" />
                  </button>
                </div>
              </div>

              <fieldset>
                <legend className="mb-2 text-sm font-medium text-card-foreground">
                  {t("downloadFormat")}
                </legend>
                <div
                  role="radiogroup"
                  aria-label={t("downloadFormat")}
                  className="grid grid-cols-2 gap-3"
                >
                  <FormatOption
                    selected={format === "mp4"}
                    label={t("mp4Video")}
                    onClick={() => setFormat("mp4")}
                  >
                    <Video className="h-5 w-5" />
                  </FormatOption>
                  <FormatOption
                    selected={format === "audio"}
                    label={t("mp3M4aAudio")}
                    onClick={() => setFormat("audio")}
                  >
                    <Music2 className="h-5 w-5" />
                  </FormatOption>
                </div>
                <p className="mt-3 text-xs leading-relaxed text-muted-foreground">
                  {t("mediaFormatHelp")}
                </p>
              </fieldset>

              {error && (
                <p
                  role="alert"
                  className="rounded-lg bg-destructive/10 px-3 py-2 text-sm text-destructive"
                >
                  {error}
                </p>
              )}

              <button
                type="submit"
                disabled={!url.trim() || isAdding}
                className="inline-flex min-h-12 w-full items-center justify-center gap-2 rounded-xl bg-primary px-4 py-3 font-semibold text-primary-foreground transition-opacity disabled:opacity-50"
              >
                <Download className="h-5 w-5" />
                {isAdding
                  ? t("choosingLocation")
                  : t(format === "mp4" ? "mp4Action" : "audioAction")}
              </button>
            </form>

            <section aria-label={t("mobileDownload")} className="space-y-3">
              {activeDownloads.length ? (
                activeDownloads.map((download) => <DownloadRow key={download.id} d={download} />)
              ) : (
                <p className="rounded-xl border border-dashed border-border px-4 py-6 text-center text-sm text-muted-foreground">
                  {t("noActiveDownloads")}
                </p>
              )}
            </section>
          </>
        ) : (
          <section aria-label={t("mobileHistory")} className="space-y-4">
            <div>
              <h2 className="text-2xl font-bold tracking-tight text-foreground">
                {t("mobileHistory")}
              </h2>
              <p className="mt-1 text-sm text-muted-foreground">{t("mobileHistoryDescription")}</p>
            </div>
            {history.length ? (
              <div className="space-y-3">
                {history.map((download) => (
                  <DownloadRow key={download.id} d={download} />
                ))}
              </div>
            ) : (
              <p className="rounded-xl border border-dashed border-border px-4 py-10 text-center text-sm text-muted-foreground">
                {t("noDownloadHistory")}
              </p>
            )}
          </section>
        )}
      </main>

      <nav
        aria-label={t("dashboard")}
        className="fixed inset-x-0 bottom-0 z-40 grid grid-cols-2 border-t border-border bg-card/95 px-3 pt-2 backdrop-blur-xl"
        style={{ paddingBottom: "max(0.5rem, env(safe-area-inset-bottom))" }}
      >
        <TabButton
          active={tab === "download"}
          label={t("mobileDownload")}
          onClick={() => setTab("download")}
        >
          <Download className="h-5 w-5" />
        </TabButton>
        <TabButton
          active={tab === "history"}
          label={t("mobileHistory")}
          onClick={() => setTab("history")}
        >
          <History className="h-5 w-5" />
        </TabButton>
      </nav>
    </div>
  );
}

function FormatOption({
  children,
  label,
  selected,
  onClick,
}: {
  children: React.ReactNode;
  label: string;
  selected: boolean;
  onClick: () => void;
}) {
  return (
    <button
      type="button"
      role="radio"
      aria-checked={selected}
      onClick={onClick}
      className={`flex min-h-14 items-center justify-center gap-2 rounded-xl border px-3 text-sm font-semibold transition-colors ${
        selected
          ? "border-primary bg-accent text-accent-foreground"
          : "border-border bg-background text-muted-foreground"
      }`}
    >
      {children}
      {label}
    </button>
  );
}

function TabButton({
  children,
  active,
  label,
  onClick,
}: {
  children: React.ReactNode;
  active: boolean;
  label: string;
  onClick: () => void;
}) {
  return (
    <button
      type="button"
      aria-current={active ? "page" : undefined}
      onClick={onClick}
      className={`flex min-h-12 flex-col items-center justify-center gap-1 text-xs font-medium ${
        active ? "text-primary" : "text-muted-foreground"
      }`}
    >
      {children}
      {label}
    </button>
  );
}
