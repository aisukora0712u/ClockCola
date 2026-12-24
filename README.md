# ClockCola

轻量的 Windows 桌面时钟。基本功能复刻 Windows 11 自带的“时钟”，另加可排序的倒计时列表、可调的计时上限、任务联动接口和 AI 接口。

- 单个程序约 0.9 MB，不需要安装运行库；运行时内存 1.5–6 MB（任务管理器“内存”列）
- Rust + 原生 Win32，自绘界面，没有网页内核，也不用显卡渲染

## 使用

从 [Releases](https://github.com/aisukora0712u/ClockCola/releases) 下载压缩包并解压，双击 `ClockCola.exe`。关闭窗口后它留在任务栏右侧的托盘里继续计时，右键托盘图标可以退出。版本号在“设置 → 关于”。

| 页面 | 内容 |
|---|---|
| 专注时段 | 番茄钟：自动穿插休息和长休息，每日目标、连续达标天数，可把时间记到任务上 |
| 倒计时 | 计时器和任务截止时间混排；列表 / 卡片两种视图，都能拖动排序；放大显示、置顶小窗 |
| 闹钟 | 按星期重复、铃声、推迟 |
| 秒表 | 计次、最快最慢、复制结果 |
| 世界时钟 | 昼夜地图、约 150 个城市、按小时对照 |

快捷键：`Ctrl+1`–`6` 切换页面；`Tab` 移动焦点，`空格` / `回车` 触发；倒计时项获得焦点后 `Ctrl+↑/↓` 调整顺序；对话框里可直接键入数字；秒表页 `空格` 开始或暂停。

数据在 `%APPDATA%\ClockCola\state.json`，只存在本机，不联网。卸载：退出程序后删除程序文件夹和这个数据文件夹；开过“开机自动启动”的先在设置里关掉。

## 命令行与 AI

`cola.exe` 和界面程序放在同一个文件夹。界面程序没开时，它会先在托盘里启动。

```
cola status
cola timer create 25m --name 泡茶 --start
cola task upsert 交报告 --due "2026-12-31 18:00"
```

接入 AI：在“设置 → 联动与 AI”点“复制配置”，粘贴到支持 MCP 的工具里。Claude Code 也可以运行（`--scope user` 表示所有项目都能用，新开的对话生效）：

```
claude mcp add --scope user clockcola -- "<程序文件夹>\cola.exe" mcp
```

待办软件怎样对接、全部命令和事件见发布包里的 `docs\API.md`。

## 从源码编译

需要 Windows、Rust（MSVC 工具链）和 Windows SDK（用到 `rc.exe`）。

```
cargo build --release
```

`target\release` 里的 `ClockCola.exe` 和 `cola.exe` 放在同一个文件夹即可使用。

## 数据来源

世界地图轮廓：[Natural Earth](https://www.naturalearthdata.com)（公有领域），简化后使用。

## 许可证

MIT（见 `LICENSE`）：可以自由使用、修改、分发和商用，保留版权声明即可。依赖库各自使用 MIT、Apache-2.0 等宽松许可证，全文在发布包的 `licenses` 文件夹里。

本项目与微软无关；“Windows”“Microsoft To Do”是微软的商标。
