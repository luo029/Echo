// Echo 网站计时：把浏览器当前聚焦标签页的域名，以及所有正在出声（播放音频/视频）的标签页域名
// 通过 Native Messaging 报给 EchoDaemon；网页加载（域名变化）时另报一次访问次数。
// 浏览器窗口聚焦时每 10 秒心跳一次；失焦或当前不是网页时上报空集合。
// 只上报域名，不记录完整网址、页面标题或内容。

const HOST = "com.echo.websites";
const HEARTBEAT_MS = 10000;

let port = null;
let lastKey = null;
// 每个标签页最近一次计入访问的域名，避免同一站点内跳转重复计数
const tabHost = new Map();

function send(msg) {
  try {
    if (!port) {
      port = chrome.runtime.connectNative(HOST);
      port.onDisconnect.addListener(() => {
        void chrome.runtime.lastError;
        port = null;
      });
    }
    port.postMessage(msg);
  } catch (e) {
    port = null;
  }
}

function hostOf(url) {
  if (!url) return "";
  try {
    const u = new URL(url);
    if (u.protocol !== "http:" && u.protocol !== "https:") return "";
    return u.hostname;
  } catch (e) {
    return "";
  }
}

// 当前浏览器聚焦窗口的活动标签 + 所有正在出声的标签（后台播放视频/音乐也计时）
async function trackedDomains() {
  try {
    const win = await chrome.windows.getLastFocused({ windowTypes: ["normal"] });
    if (!win || !win.focused) return [];
    const set = new Set();
    const tabs = await chrome.tabs.query({ active: true, windowId: win.id });
    const activeHost = hostOf(tabs[0] && tabs[0].url);
    if (activeHost) set.add(activeHost);
    const audible = await chrome.tabs.query({ audible: true });
    for (const t of audible) {
      const h = hostOf(t.url);
      if (h) set.add(h);
    }
    return Array.from(set);
  } catch (e) {
    return [];
  }
}

async function beat() {
  const domains = await trackedDomains();
  // 一直失焦时不用反复发空集合；只要域名集合有变化或仍在网页上就发。
  const key = domains.join(",");
  if (key === lastKey && key === "") return;
  lastKey = key;
  send({ domains });
}

function reportVisit(url) {
  const host = hostOf(url);
  if (!host) return;
  send({ visit: host });
}

chrome.tabs.onActivated.addListener(() => {
  beat();
});
chrome.tabs.onUpdated.addListener((tabId, info, tab) => {
  if (info.url) {
    const host = hostOf(info.url);
    const prev = tabHost.get(tabId) || "";
    if (host && host !== prev) {
      reportVisit(info.url);
    }
    tabHost.set(tabId, host);
  }
  // 标签开始/停止出声时立刻重报域名集合
  if (info.url || info.status === "complete" || info.audible !== undefined) beat();
});
chrome.tabs.onRemoved.addListener((tabId) => {
  tabHost.delete(tabId);
  beat();
});
chrome.tabs.onReplaced.addListener((addedTabId, removedTabId) => {
  tabHost.delete(removedTabId);
  beat();
});
chrome.windows.onFocusChanged.addListener(() => {
  beat();
});
chrome.runtime.onStartup.addListener(() => {
  tabHost.clear();
  beat();
});
chrome.runtime.onInstalled.addListener(() => {
  tabHost.clear();
  beat();
});

setInterval(beat, HEARTBEAT_MS);
beat();
