// Echo 网站计时：把浏览器当前聚焦标签页，以及所有正在出声（播放音频/视频）的标签页
// 以「host|encodeURIComponent(pathname + search)」令牌通过 Native Messaging 报给 EchoDaemon。
// 网页加载且域名变化时另报一次访问次数；弹窗可查询今日时长/排行并控制番茄钟专注。

const HOST = "com.echo.websites";
const HEARTBEAT_MS = 10000;

let port = null;
let lastKey = null;
// 每个标签页最近一次计入访问的域名，避免同一站点内跳转重复计数
const tabHost = new Map();
// 等待弹窗查询结果的回调
let popupWaiters = [];

function ensurePort() {
  if (port) return port;
  try {
    port = chrome.runtime.connectNative(HOST);
    port.onMessage.addListener((msg) => {
      if (msg && msg.type === "Popup") {
        const waiters = popupWaiters;
        popupWaiters = [];
        for (const fn of waiters) fn(msg);
      } else if (msg && msg.type === "Focus" && lastPopupHost !== null) {
        // 控制请求的即时响应：顺手触发一次弹窗刷新
        askPopup(lastPopupHost);
      }
    });
    port.onDisconnect.addListener(() => {
      void chrome.runtime.lastError;
      port = null;
    });
  } catch (e) {
    port = null;
  }
  return port;
}

function send(msg) {
  try {
    ensurePort().postMessage(msg);
  } catch (e) {
    port = null;
  }
}

let lastPopupHost = null;
let inflight = false;

function askPopup(host) {
  lastPopupHost = host;
  if (inflight) return;
  inflight = true;
  const timer = setTimeout(() => {
    inflight = false;
    const waiters = popupWaiters;
    popupWaiters = [];
    for (const fn of waiters) fn({ type: "Error", message: "Echo 没有响应" });
  }, 1500);
  popupWaiters.push((msg) => {
    clearTimeout(timer);
    inflight = false;
    const waiters = popupWaiters;
    popupWaiters = [];
    for (const fn of waiters) fn(msg);
  });
  send({ popup: true, domain: host || "" });
}

function tokenOf(url) {
  if (!url) return "";
  try {
    const u = new URL(url);
    if (u.protocol !== "http:" && u.protocol !== "https:") return "";
    return u.hostname + "|" + encodeURIComponent(u.pathname + u.search);
  } catch (e) {
    return "";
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
async function trackedTokens() {
  try {
    const win = await chrome.windows.getLastFocused({ windowTypes: ["normal"] });
    if (!win || !win.focused) return [];
    const set = new Set();
    const tabs = await chrome.tabs.query({ active: true, windowId: win.id });
    const active = tokenOf(tabs[0] && tabs[0].url);
    if (active) set.add(active);
    const audible = await chrome.tabs.query({ audible: true });
    for (const t of audible) {
      const tok = tokenOf(t.url);
      if (tok) set.add(tok);
    }
    return Array.from(set);
  } catch (e) {
    return [];
  }
}

let beatSeq = 0;

async function beat() {
  const seq = ++beatSeq;
  const tokens = await trackedTokens();
  // 查询标签页是异步的：较慢的旧一次查询回来时，如果已有更新的一轮，丢弃旧结果避免把旧集合写回去。
  if (seq !== beatSeq) return;
  // 一直失焦时不用反复发空集合；只要令牌集合有变化或仍在网页上就发。
  const key = tokens.join(",");
  if (key === lastKey && key === "") return;
  lastKey = key;
  send({ tokens });
}

// 标签页加载、切页、出声状态变化常常在几十毫秒内连续触发多次，合并成一次查询上报。
let beatTimer = null;
function scheduleBeat() {
  if (beatTimer) clearTimeout(beatTimer);
  beatTimer = setTimeout(() => {
    beatTimer = null;
    beat();
  }, 120);
}

function reportVisit(url) {
  const tok = tokenOf(url);
  if (!tok) return;
  send({ visit: tok });
}

chrome.tabs.onActivated.addListener(() => {
  scheduleBeat();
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
  // 标签开始/停止出声、加载完成或网址变化时立刻重报令牌集合
  if (info.url || info.status === "complete" || info.audible !== undefined) scheduleBeat();
});
chrome.tabs.onRemoved.addListener((tabId) => {
  tabHost.delete(tabId);
  scheduleBeat();
});
chrome.tabs.onReplaced.addListener((addedTabId, removedTabId) => {
  tabHost.delete(removedTabId);
  scheduleBeat();
});
chrome.windows.onFocusChanged.addListener(() => {
  scheduleBeat();
});
chrome.runtime.onStartup.addListener(() => {
  tabHost.clear();
  scheduleBeat();
});
chrome.runtime.onInstalled.addListener(() => {
  tabHost.clear();
  scheduleBeat();
});

chrome.runtime.onMessage.addListener((msg, _sender, sendResponse) => {
  if (!msg || !msg.type) return false;
  if (msg.type === "popupQuery") {
    askPopup(msg.domain || "");
    popupWaiters.push(sendResponse);
    return true;
  }
  if (msg.type === "focusStart") {
    send({ focusStart: true, minutes: msg.minutes || 0 });
    sendResponse({ ok: true });
    return false;
  }
  if (msg.type === "focusStop") {
    send({ focusStop: true });
    sendResponse({ ok: true });
    return false;
  }
  return false;
});

setInterval(beat, HEARTBEAT_MS);
beat();