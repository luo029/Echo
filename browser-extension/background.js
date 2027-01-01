// Echo 网站计时：把浏览器当前聚焦标签页的域名通过 Native Messaging 报给 EchoDaemon。
// 浏览器窗口聚焦时每 10 秒心跳一次；失焦或当前不是网页时上报空串。
// 不记录完整网址、页面标题或内容。

const HOST = "com.echo.websites";
const HEARTBEAT_MS = 10000;

let port = null;
let lastDomain = null;

function send(msg) {
  try {
    if (!port) {
      port = chrome.runtime.connectNative(HOST);
      port.onDisconnect.addListener(() => {
        port = null;
      });
    }
    port.postMessage(msg);
  } catch (e) {
    port = null;
  }
}

async function activeDomain() {
  try {
    const win = await chrome.windows.getLastFocused({ windowTypes: ["normal"] });
    if (!win || !win.focused) return "";
    const tabs = await chrome.tabs.query({ active: true, windowId: win.id });
    const tab = tabs[0];
    if (!tab || !tab.url) return "";
    const u = new URL(tab.url);
    if (u.protocol !== "http:" && u.protocol !== "https:") return "";
    return u.hostname;
  } catch (e) {
    return "";
  }
}

async function beat() {
  const domain = await activeDomain();
  // 一直失焦时不用反复发空串；只要域名有变化或仍在网页上就发。
  if (domain === lastDomain && domain === "") return;
  lastDomain = domain;
  send({ domain });
}

const kick = () => {
  beat();
};

chrome.tabs.onActivated.addListener(kick);
chrome.tabs.onUpdated.addListener((tabId, info) => {
  if (info.url || info.status === "complete") kick();
});
chrome.windows.onFocusChanged.addListener(kick);
chrome.tabs.onRemoved.addListener(kick);
chrome.runtime.onStartup.addListener(kick);
chrome.runtime.onInstalled.addListener(kick);

setInterval(beat, HEARTBEAT_MS);
beat();
