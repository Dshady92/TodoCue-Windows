# TodoCue Windows (`todocue-win`)

参照 [NanmiCoder/TodoCue](https://github.com/NanmiCoder/TodoCue) 的 **Dial（仪表）设计语言** 与本地优先架构，专门针对 **Windows 10 / 11** 重新打磨的桌面待办与提醒伴侣。

## 相比原版在 Windows 上的核心改进

1. **纯 Rust 内嵌后端，告别 Node 进程断连**
   - 直接在 Tauri 2（Rust）进程内嵌入 `rusqlite`（自带 SQLite）+ `axum` 本地 HTTP/SSE 服务 + 提醒调度器。
   - 不再需要额外打包 Node.js 运行时或 Windows 计划任务，启动即在线，不会再出现「后台服务未连接，请重试」。
2. **完整兼容 `~/.todocue` 数据与 v1 本地 API**
   - 默认读写 `%USERPROFILE%\.todocue\todocue.sqlite`（支持 `TODOCUE_HOME` 环境变量），表结构兼容原版 Schema v1–v4。
   - 启动时自动监听 `127.0.0.1:47831`（支持 `TODOCUE_PORT`）并写入 `~/.todocue/connection.json`，外部 CLI / Agent Skill 调用后桌面端通过事件实时同步。
3. **贴合 Windows 手感的边缘「轻胶囊」与浮动 Dial 面板**
   - 胶囊支持停靠 **右侧（默认推荐，完全不遮挡浏览器标签页和最大化窗口标题栏）/ 左侧 / 顶部**。
   - 多屏时，鼠标在另一块屏幕连续停留 1 秒，收起的胶囊会跟到该屏幕，保留停靠边和相对位置。展开或拖动期间暂停跟随，收起或结束拖动后重新计时。
   - 悬停时胶囊留在原位。待办和用量共用一个独立的浮层，靠近屏幕边缘时仅调整浮层位置。鼠标离开两者后自动收起未固定的预览。
   - 在「设置 → AI 用量」开启 VibeBar 后，胶囊跟随 VibeBar 当前选择的 Codex 或 Antigravity。额度、今日 Token、对话轮数和缓存命中率只统计所选平台。每周（周）和 5 小时（5h）剩余额度可同时显示，只有一项时胶囊自动缩短。可在「优先显示」中调整顺序，悬停查看各自的重置时间。
   - TodoCue 每 2 秒检查 VibeBar 的本地设置和缓存。要持续刷新，请让官方 VibeBar 在托盘运行，并在「顶部状态栏」开启「显示今日 Token」。额度与 Token 的更新时间由 VibeBar 决定，退出后只剩本地快照。TodoCue 不改动 VibeBar 的程序、配置和自动更新。
   - 补齐 Windows 缺失的原生交互：悬停不抢键盘焦点（`SW_SHOWNOACTIVATE`）、点击胶囊外部自动收起、全屏游戏/视频自动静默隐藏。
   - 去除原版 Windows 下易出锯齿的 GDI `CreateRoundRectRgn` 硬裁切，改用透明视口 + 抗锯齿圆角与柔和阴影；支持**左右下多边顺滑拖拽缩放**、**可选在任务栏和 `Alt+Tab` 显示**。
4. **Windows 原生生态集成**
   - 全局快捷键呼出/隐藏面板（默认 `Alt+Shift+Space`，可在设置中自定义）。
   - 系统托盘动态绘制待办状态图标、左键一键开关、右键快捷菜单、关闭按钮自动最小化到托盘。
   - 原生 WinRT Windows Toast 通知 + 胶囊内嵌提醒卡片（一键完成 / 推迟 10 分钟）。

## 快捷键

- `Alt+Shift+Space`：全局呼出 / 隐藏主面板（可在设置修改）
- `Ctrl+N`：新建任务
- `Ctrl+F`：搜索任务、备注与项目
- `Ctrl+Z`：撤销刚完成的任务
- `Ctrl+,`：打开设置
- `Esc`：依次退出搜索 / 子页面 /（未置顶时）隐藏面板

## 本地开发与构建

```powershell
# 安装前端依赖
npm install

# 启动桌面开发模式（热更新）
npm run tauri:dev

# 构建 Windows 安装包（NSIS）
npm run tauri:build
```
