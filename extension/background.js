// Atoshi browser Sensor: reports the active tab's page to the Atoshi app on
// this computer over native messaging. Nothing is sent anywhere else.

const HOST = "dev.atoshi.host";
let port = null;
// The Atoshi app's Pause: while true, nothing is sent.
let paused = false;

// One long-lived port carries Signals and keeps this service worker alive.
function connect() {
  if (port) return port;
  try {
    port = chrome.runtime.connectNative(HOST);
  } catch {
    return null;
  }
  port.onDisconnect.addListener(() => {
    port = null;
  });
  port.onMessage.addListener((message) => {
    if (message?.type === "pause") paused = Boolean(message.paused);
  });
  return port;
}

function send(message) {
  if (paused && message.type !== "backfill") return;
  try {
    connect()?.postMessage(message);
  } catch {
    port = null;
  }
}

// How the user reached each tab's page: link, typed, reload, ...
const transitions = new Map();

chrome.webNavigation.onCommitted.addListener(({ tabId, frameId, transitionType }) => {
  if (frameId === 0) transitions.set(tabId, transitionType);
});

const lastUrl = new Map(); // tabId -> last reported URL

function report(tab) {
  if (!tab?.active || !tab.url) return;
  // Leaving a page on X closes that stretch's batch of seen posts.
  const previous = lastUrl.get(tab.id);
  if (previous && previous !== tab.url && /^https:\/\/(x|twitter)\.com\//.test(previous)) {
    chrome.tabs.sendMessage(tab.id, { type: "x_flush" }).catch(() => {});
  }
  lastUrl.set(tab.id, tab.url);
  send({ type: "page", url: tab.url, title: tab.title ?? "", transition: transitions.get(tab.id) ?? null });
}

chrome.tabs.onActivated.addListener(({ tabId }) => chrome.tabs.get(tabId).then(report, () => {}));

chrome.tabs.onUpdated.addListener((_tabId, change, tab) => {
  if (change.url || change.title || change.status === "complete") report(tab);
});

chrome.windows.onFocusChanged.addListener((windowId) => {
  if (windowId === chrome.windows.WINDOW_ID_NONE) return;
  chrome.tabs.query({ active: true, windowId }).then(([tab]) => report(tab), () => {});
});

chrome.tabs.onRemoved.addListener((tabId) => {
  transitions.delete(tabId);
  lastUrl.delete(tabId);
});

// One summary per page from page.js, sent when the page is hidden or left;
// and the popup's Backfill request.
chrome.runtime.onMessage.addListener((message, sender, reply) => {
  if (message?.type === "page_summary" && sender.tab?.url) send({ ...message, url: sender.tab.url });
  if ((message?.type === "x_batch" || message?.type === "x_degraded") && sender.tab?.url) send(message);
  if (message?.type === "backfill") {
    backfill().then((visits) => reply({ visits }), (error) => reply({ error: String(error) }));
    return true;
  }
});

const BACKFILL_DAYS = 30;
const SKIPPED_TRANSITIONS = new Set(["reload", "auto_subframe", "manual_subframe"]);

// Sends every visit of the last 30 days (url, title, time, transition) in batches.
async function backfill() {
  if (!connect()) throw new Error("Atoshi is not running.");
  if (paused) throw new Error("Atoshi is paused.");
  const startTime = Date.now() - BACKFILL_DAYS * 86_400_000;
  const items = await chrome.history.search({ text: "", startTime, maxResults: 100_000 });
  let batch = [];
  let sent = 0;
  for (const item of items) {
    if (!item.url?.startsWith("http")) continue;
    for (const visit of await chrome.history.getVisits({ url: item.url })) {
      if (visit.visitTime < startTime || SKIPPED_TRANSITIONS.has(visit.transition)) continue;
      batch.push({ url: item.url, title: item.title ?? "", time: Math.round(visit.visitTime), transition: visit.transition });
      if (batch.length === 500) {
        send({ type: "backfill", visits: batch });
        sent += batch.length;
        batch = [];
      }
    }
  }
  if (batch.length) send({ type: "backfill", visits: batch });
  return sent + batch.length;
}

connect();
