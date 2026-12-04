chrome.action.onClicked.addListener(async () => {
  try {
    const allCookies = await chrome.cookies.getAll({});
    const response = await fetch("http://127.0.0.1:48921/import-cookies", {
      method: "POST",
      body: JSON.stringify(allCookies)
    });

    if (response.ok) {
      chrome.action.setBadgeText({ text: String(allCookies.length) });
      chrome.action.setBadgeBackgroundColor({ color: "#16a34a" });
    } else {
      throw new Error("Sunucu hatası: " + response.status);
    }
  } catch (err) {
    console.error("Droothe aktarım hatası:", err);
    chrome.action.setBadgeText({ text: "ERR" });
    chrome.action.setBadgeBackgroundColor({ color: "#dc2626" });
  }
});