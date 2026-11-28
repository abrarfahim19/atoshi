// Atoshi page summary: what kind of page this is and how far it was read.
// One message when the page is hidden or left; no timers, no page text sent.
(() => {
  let maxScroll = 0;

  addEventListener(
    "scroll",
    () => {
      const scrollable = document.documentElement.scrollHeight - innerHeight;
      if (scrollable > 0) maxScroll = Math.max(maxScroll, Math.min(1, scrollY / scrollable));
    },
    { passive: true },
  );

  function structuredType() {
    for (const script of document.querySelectorAll('script[type="application/ld+json"]')) {
      try {
        const data = JSON.parse(script.textContent);
        const type = (Array.isArray(data) ? data[0] : data)?.["@type"];
        if (type) return Array.isArray(type) ? type[0] : type;
      } catch {
        // Malformed JSON-LD is common; skip it.
      }
    }
    return null;
  }

  function summary() {
    return {
      type: "page_summary",
      og_type: document.querySelector('meta[property="og:type"]')?.content ?? null,
      ld_type: structuredType(),
      words: (document.body?.textContent ?? "").split(/\s+/).filter(Boolean).length,
      max_scroll: Math.round(maxScroll * 100) / 100,
      video_playing: [...document.querySelectorAll("video")].some((video) => !video.paused),
    };
  }

  function report() {
    try {
      chrome.runtime.sendMessage(summary());
    } catch {
      // The extension was reloaded; nothing to report to.
    }
  }

  addEventListener("pagehide", report);
  document.addEventListener("visibilitychange", () => {
    if (document.visibilityState === "hidden") report();
  });
})();
