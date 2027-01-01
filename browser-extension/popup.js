const $ = (id) => document.getElementById(id);

let lastState = null;
let rankSig = "";

function ask(msg) {
  return new Promise((resolve) => {
    chrome.runtime.sendMessage(msg, (r) => {
      void chrome.runtime.lastError;
      resolve(r);
    });
  });
}

function fmt(secs) {
  const s = Math.max(0, Math.round(secs || 0));
  if (s < 60) return s + " 秒";
  const m = Math.floor(s / 60);
  if (m < 60) return m + " 分钟";
  const h = Math.floor(m / 60);
  const rm = m % 60;
  return rm ? h + " 小时 " + rm + " 分" : h + " 小时";
}

function fmtClock(secs) {
  const s = Math.max(0, Math.ceil(secs || 0));
  const m = Math.floor(s / 60);
  const r = s % 60;
  return String(m).padStart(2, "0") + ":" + String(r).padStart(2, "0");
}

async function activeDomain() {
  try {
    const tabs = await chrome.tabs.query({ active: true, currentWindow: true });
    const tab = tabs && tabs[0];
    if (!tab || !tab.url) return "";
    const u = new URL(tab.url);
    if (u.protocol !== "http:" && u.protocol !== "https:") return "";
    return u.hostname;
  } catch (e) {
    return "";
  }
}

function render(state) {
  if (!state || state.type === "Error") {
    $("status-line").textContent = (state && state.message) || "连接 Echo 中…";
    return;
  }
  lastState = state;
  $("status-line").textContent = "Echo 正在记录 · 每 10 秒同步";

  $("total").textContent = fmt(state.total_secs);

  const cur = state.current;
  if (cur && cur.domain) {
    $("cur-domain").textContent = cur.domain;
    $("cur-time").textContent = fmt(cur.secs);
    $("cur-sub").textContent =
      cur.secs > 0 || cur.visits > 0
        ? "今天访问 " + cur.visits + " 次" + (cur.secs > 0 ? "" : " · 时长记录中")
        : "今天还没统计到，停留一会儿就会记录";
  } else {
    $("cur-domain").textContent = "当前不是网页";
    $("cur-time").textContent = "—";
    $("cur-sub").textContent = "切到网页后会自动统计";
  }

  const f = state.focus || { phase: "idle", remaining_secs: 0, planned_secs: 0 };
  const active = f.phase === "focus" || f.phase === "break";
  $("countdown").hidden = !active;
  $("focus-start").hidden = active;
  $("focus-stop").hidden = !active;
  if (f.phase === "focus") {
    $("focus-status").textContent = "专注中，先专心做完这一轮";
    $("countdown").textContent = fmtClock(f.remaining_secs);
    $("focus-start").textContent = "开始专注";
    $("focus-stop").textContent = "结束专注";
  } else if (f.phase === "break") {
    $("focus-status").textContent = "休息一下，起来走走";
    $("countdown").textContent = fmtClock(f.remaining_secs);
    $("focus-stop").textContent = "跳过休息";
  } else {
    $("focus-status").textContent = "准备开始一轮番茄钟";
    $("focus-start").textContent = "开始专注";
  }
  $("focus-meta").textContent =
    "今日专注 " +
    state.focus_sessions_today +
    " 轮 · " +
    fmt(state.focus_secs_today);

  const list = state.domains || [];
  const shown = list.slice(0, 6);
  $("rank-empty").hidden = list.length > 0;
  // 每秒轮询只更新变化的数字：排行没变就不重建 DOM，悬浮提示和滚动位置都不会闪。
  const sig = JSON.stringify(shown);
  if (sig === rankSig) return;
  rankSig = sig;
  const el = $("rank-list");
  el.textContent = "";
  const max = shown.reduce((m, d) => Math.max(m, d.secs || 0), 1);
  shown.forEach((d, i) => {
    const li = document.createElement("li");
    li.className = "rank-item";
    const no = document.createElement("span");
    no.className = "rank-no";
    no.textContent = String(i + 1);
    const name = document.createElement("span");
    name.className = "rank-name";
    name.textContent = d.domain;
    name.title = d.domain + " · 访问 " + d.visits + " 次";
    const time = document.createElement("span");
    time.className = "rank-time";
    time.textContent = fmt(d.secs);
    const bar = document.createElement("div");
    bar.className = "rank-bar";
    const fill = document.createElement("i");
    fill.style.width = Math.max(4, Math.round(((d.secs || 0) / max) * 100)) + "%";
    bar.appendChild(fill);
    li.append(no, name, time, bar);
    el.appendChild(li);
  });
}

async function refresh() {
  const domain = await activeDomain();
  const state = await ask({ type: "popupQuery", domain });
  render(state);
}

$("focus-start").addEventListener("click", async () => {
  await ask({ type: "focusStart" });
  setTimeout(refresh, 180);
});
$("focus-stop").addEventListener("click", async () => {
  await ask({ type: "focusStop" });
  setTimeout(refresh, 180);
});
refresh();
setInterval(refresh, 1000);
