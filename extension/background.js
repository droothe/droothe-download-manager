const MENU_ID = "ddm-download-link";

function openDesktopApp(url, format) {
  const params = new URLSearchParams({ url });
  if (format) params.set("format", format);
  const deepLink = `ddm://download?${params.toString()}`;
  chrome.tabs.create({ url: deepLink }, () => {
    if (chrome.runtime.lastError) {
      console.error("Could not open the DDM desktop app.", chrome.runtime.lastError.message);
    }
  });
}

chrome.runtime.onInstalled.addListener(() => {
  chrome.contextMenus.removeAll(() => {
    if (chrome.runtime.lastError) {
      console.error("Could not reset the DDM context menu.", chrome.runtime.lastError.message);
      return;
    }

    chrome.contextMenus.create(
      {
        id: MENU_ID,
        title: "DDM ile indir",
        contexts: ["link", "video", "audio"],
      },
      () => {
        if (chrome.runtime.lastError) {
          console.error("Could not create the DDM context menu.", chrome.runtime.lastError.message);
        }
      },
    );
  });
});

chrome.contextMenus.onClicked.addListener((info) => {
  if (info.menuItemId !== MENU_ID) return;

  const format = info.mediaType === "video" ? "video" : info.mediaType === "audio" ? "audio" : undefined;
  const rawUrl = info.linkUrl || info.srcUrl || info.pageUrl;
  if (typeof rawUrl !== "string") return;
  let url;
  try {
    url = new URL(rawUrl);
  } catch {
    return;
  }
  if (!["http:", "https:"].includes(url.protocol)) return;

  chrome.tabs.query({}, (tabs) => {
    if (chrome.runtime.lastError) {
      console.error("Could not find open browser tabs.", chrome.runtime.lastError.message);
      return;
    }

    const candidates = tabs.filter((tab) => typeof tab.id === "number");
    Promise.all(
      candidates.map(
        (tab) =>
          new Promise((resolve) => {
            chrome.tabs.sendMessage(tab.id, { type: "ddm:probe" }, (response) => {
              resolve(!chrome.runtime.lastError && response?.isDdmPage ? tab : null);
            });
          }),
      ),
    ).then((matches) => {
      const ddmTab = matches.find((tab) => tab !== null);
      if (!ddmTab) {
        openDesktopApp(url.href, format);
        return;
      }

      chrome.tabs.sendMessage(ddmTab.id, { type: "ddm:relay-download", url: url.href, format }, () => {
        if (chrome.runtime.lastError) {
          console.error("Could not send the link to the DDM tab.", chrome.runtime.lastError.message);
        }
      });
    });
  });
});
