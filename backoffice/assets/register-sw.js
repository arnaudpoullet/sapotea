if ("serviceWorker" in navigator) {
  addEventListener("load", () => navigator.serviceWorker.register("/backoffice/sw.js").catch(console.error));
}
