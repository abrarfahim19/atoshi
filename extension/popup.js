// Asks for the history permission on a click, then hands the request to the
// background worker, which sends the visits to the Atoshi app.
const status = document.getElementById("status");

document.getElementById("backfill").addEventListener("click", async () => {
  const granted = await chrome.permissions.request({ permissions: ["history"] });
  if (!granted) {
    status.textContent = "History stays private: permission not granted.";
    return;
  }
  status.textContent = "Reading the last 30 days…";
  const reply = await chrome.runtime.sendMessage({ type: "backfill" });
  status.textContent = reply?.error ?? `Sent ${reply.visits} visits to Atoshi.`;
});
