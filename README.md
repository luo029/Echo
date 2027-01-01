<div align="center">

<img src="assets/illustrations/jinjin-wave.png" alt="Echo 吉祥物金金" width="160">

# Echo

**你和 Windows 的每一天，都值得被记住。**

[![Release](https://img.shields.io/github/v/release/luo029/Echo)](https://github.com/luo029/Echo/releases)
[![License: GPL v3](https://img.shields.io/badge/license-GPL--3.0-blue)](LICENSE)
[![Platform](https://img.shields.io/badge/platform-Windows%2010%201903%2B%20%2F%2011-0078D4)](https://github.com/luo029/Echo)
[![CI](https://github.com/luo029/Echo/actions/workflows/ci.yml/badge.svg)](https://github.com/luo029/Echo/actions/workflows/ci.yml)

[下载安装](https://github.com/luo029/Echo/releases) · [功能更新](CHANGELOG.md) · [问题反馈](https://github.com/luo029/Echo/issues) · [上游项目](https://github.com/Mystic-Stars/echo)

</div>

Echo 是一个 Windows 上的数字生活日记：在后台安静记录屏幕使用、键鼠、手柄和浏览器网站时长，到点提醒你休息，按周月年整理成报告，还有一只金元宝精灵「金金」全程陪伴。本仓库是 [Mystic-Stars/echo](https://github.com/Mystic-Stars/echo) 的个人维护分支，在原版基础上换上了金金，并加入了流畅度优化和一批自用新功能。

## 安装

1. 前往 [Releases](https://github.com/luo029/Echo/releases) 下载最新的 `Echo-Setup-<版本>.exe`
2. 双击运行，按向导完成安装——按用户安装，不需要管理员权限
3. 安装完成后 Echo 自动在后台运行（托盘图标），从开始菜单打开界面

要求 Windows 10 1903+ / Windows 11。升级直接覆盖安装，数据保留；卸载时可选择是否删除记录。

## 功能

- **屏幕时间**：日 / 周 / 月趋势、应用排行、时长拼图、日历热力图；看视频、全屏播放和听歌时自动继续计时，不判「离开」
- **不判离开的应用**：设置 → 记录里可手动添加名单，补充窗口化播放器（全屏窗口、播放中的媒体、正在出声的应用已自动豁免）
- **浏览器按网站统计**：配合 `browser-extension` 扩展，在屏幕使用 → 浏览器应用详情查看「访问的网站」排行（域名、分类、时长、访问次数、占比）、网站分类汇总和单独统计的子页面；当前标签页和后台正在出声的标签页都会计时
- **网站规则与提醒**：设置 → 记录 → 浏览器网站统计里可配置网站白名单、子页面单独统计、自定义分类、网站每日限额、单次连续上限，以及专注 / 休息时长；到达限额只提醒不拦截。路径规则按完整路径段匹配（`example.com/private` 只跳过 `/private` 及其子路径，不会误伤 `/privateer`）
- **专注模式**：点浏览器扩展图标打开小面板，查看当前网站今日时长、今日排行 Top 6，并直接开始 / 结束番茄钟专注
- **键鼠统计**：可切换八种键盘配列的实时热力图、快捷键白名单或全部组合统计、按键录入与排行占比、点击与滚轮次数、鼠标里程
- **打字速度**：键盘统计页显示平均速度（键/分钟）、峰值速度与出现时间、活跃打字时长
- **手柄统计**：支持 XInput 手柄，按日、周、月查看按键热力图、常用按键、扳机次数、摇杆估算行程和常玩应用
- **报告**：周报、月报、年度回响，可导出 PNG 分享
- **成就与仪式**：早安 / 收工卡片、可单独关闭的成就通知、里程碑、公历与农历生日，金金全程陪伴
- **提醒**：久坐、护眼 20-20-20、深夜、应用额度，全屏与游戏时自动免打扰
- **外观**：浅色、深色和跟随系统，可用色值或拾色器自定义强调色，也可选择本机字体和四档文字大小
- **多端同步（可选）**：打开「设置 → 多端同步」选择存储服务和专用目录，支持 WebDAV、阿里云盘、夸克网盘、天翼云盘、中国移动云盘、腾讯微云、FTP、FTPS 和 SMB
- **数据迁移**：在「设置 → 隐私与数据 → 导入数据」迁移 KeyStats 和 Tai 的历史记录
- **提示**：在「设置 → 记录 → 统计与提醒时区」可固定时区，即使 Windows 改了时区也按选定时间划分每天的统计

### 启用浏览器网站统计

1. 打开 `edge://extensions` 或 `chrome://extensions`
2. 打开「开发人员模式」
3. 点「加载解压缩的扩展」，选择安装目录 `D:\Echo\browser-extension`（或本仓库的 `browser-extension/` 文件夹）
4. 浏览器窗口在前台时即开始累计（后台正在播放声音的标签页也计入）
5. 「屏幕使用 → 浏览器应用详情」里可查看各域名时长、访问次数、占比、网站分类和单独统计的子页面
6. 点浏览器工具栏的 Echo 图标打开扩展面板，看今日网页时长、当前网站时长和今日排行，也能开始专注

扩展上报当前标签页和正在出声标签页的地址令牌（域名 + 页面路径）；页面路径只用于匹配你自己配置的「单独统计的子页面」，其余只按域名汇总，仍不记录页面标题或输入内容。

## 界面

界面使用 Rust + [Slint](https://slint.dev) 自绘，原生单文件 `Echo.exe`，按需启动、关闭即退出；后台 `EchoDaemon.exe` 常驻采集。浅色 / 深色主题跟随系统，强调色可换，金金是固定的金元宝精灵。

## 隐私与数据

- 键盘统计使用 Raw Input 和只读键盘低级钩子，只保存按键次数与组合计数，不保存输入文本和按键顺序
- 浏览器统计由本地扩展通过 Native Messaging 上报域名与页面令牌，数据只落本机 `web_minute` / `web_page_minute` 表；专注记录只落本机 `focus_session` 表
- 数据默认只存本机 `%LOCALAPPDATA%\Echo`，无需注册账号，无遥测；联网仅用于可关闭的检查更新和用户主动开启的多端同步
- 登录凭据由 Windows DPAPI 加密保存在本机；远端同步文件没有端到端加密，请使用私有目录
- 支持暂停、导出（CSV / JSON）、合并导入和清除记录；在「设置 → 记录」配置排除名单、白名单和排除文件夹

## 常见问题

**Echo 会影响电脑性能吗？**
后台由原生 Rust 编写，界面按需启动，关闭后退出。已针对屏幕使用页、主页实时刷新、浏览器扩展上报与面板、界面滚动与键盘统计做过流畅度优化：滚轮采用累加目标 + 按真实帧时间步进的指数缓动，缓动期间由动画帧驱动、按显示器刷新连续出帧，同时暂缓实时刷新与数字动画；键盘统计页滚到底部不再出现多余空白。

**为什么必须安装使用？**
开机自启、系统通知和卡片弹窗依赖安装时注册的系统入口，所以不提供免安装版。安装不需要管理员权限。

**数据存在哪里？可以带走吗？**
本机数据默认保存在 `%LOCALAPPDATA%\Echo` 目录。可在「设置 → 隐私与数据」导出 CSV 或 JSON，换机后选择 Echo JSON 合并历史记录。

**每次更新的内容在哪里看？**
仓库里的 [功能更新](CHANGELOG.md) 页面会记录每个版本的新功能、优化与修复；安装后的 Echo 也可以在「设置 → 关于 → 功能更新」里直接查看。

## 参与开发

Echo 使用 Rust + Slint 构建。构建命令、目录结构和提交规范见 [CLAUDE.md](CLAUDE.md)，技术方案见 [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md)，上游原始文档保留在 `docs/` 目录中。欢迎到 [Issues](https://github.com/luo029/Echo/issues) 反馈问题和建议。

## 致谢与许可

Echo 以 [GPL-3.0](LICENSE) 许可证开源，基于 [Mystic-Stars/echo](https://github.com/Mystic-Stars/echo) 修改。

- 原版开发与插画在 Astra 6.3 与 Opus 5.5 协助下完成
- 吉祥物「金金」、界面换装与本仓库的自用增强由 luo029 维护
- [Slint](https://slint.dev) — 界面框架（GPL-3.0）
- [Lucide](https://lucide.dev) — 界面图标（ISC）
- [SQLite](https://sqlite.org) — 本地数据库（公有领域）
- [存储服务标识及来源](assets/providers/README.md) — 五家网盘的官网图标

[第三方声明](installer/THIRD-PARTY-NOTICES.txt)随程序安装，打包时附上 Windows 依赖清单。

---

<div align="center">

金金 (Jinjin) 是 Echo 的吉祥物——一只金元宝精灵。

**你和 Windows 的每一天，都值得被记住。**

</div>
