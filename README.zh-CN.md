# Animal Crossing Rust PC 移植版

[English](README.md) · [Español](README.es.md) · [简体中文](README.zh-CN.md) · [Русский](README.ru.md)

这是面向 **GameCube《Animal Crossing》美版（GAFE01，修订版 0）** 的实验性、仅含源代码的 PC 移植项目。项目将 PowerPC 代码静态重编译为 Rust，并使用 Bevy 负责 PC 图形呈现。本项目为非官方社区项目，与 Nintendo 无关。

> 运行游戏需要你自行提供合法取得的兼容光盘镜像。本仓库和 ZIP 不包含游戏镜像、提取出的游戏数据、存档或编译后的游戏程序。

## 项目状态

本分支仍处于实验阶段。设置菜单、桌面输入、图形选项和部分运行时已有扩展，但完整游戏行为和画面一致性尚未验证。

| 功能 | 状态 |
|---|---|
| 森林绿设置菜单、设置持久化、键盘/手柄/鼠标导航 | 已实现，参见[设置指南](docs/settings.md) |
| 宽屏取景、镜头缩放、内部渲染分辨率、帧率上限 | 已实现；仍需用户进行画面验证 |
| 对话始终快速显示 | 已实现为可选项，默认关闭 |
| HD 纹理替换 | 支持与原版 GAFE01 兼容的 Dolphin DDS 纹理包 |
| 本地分屏 | 实验性的双面板观察视图；第二位居民尚不可玩 |
| 在线游戏/专用服务器 | 尚未接入游戏；协议和 localhost 模拟仅为原型 |
| 无边界 Acre、游戏内完整鼠标支持、聊天、城镇选择器 | 计划中或暂缓 |

当前自定义 GX 渲染流程显示的是同一游戏会话的观察面板，而非独立的第二摄像机和居民。详见[分屏状态](docs/prototipo-pantalla-dividida.md)。[多人协议](docs/multiplayer-protocol.md)和[网络设计](docs/multiplayer-networking.md)不代表可玩的在线模式。

## 从源代码构建

干净克隆不包含重编译所需的生成 crate 和文件。构建流程会从你自己的光盘镜像提取并分析数据，在本地生成 Rust crate 和 Cargo 清单，然后编译移植版。请按[构建指南](docs/compilar.md)操作。

文档中的流程需要 Python 3、rustup 提供的 Rust、JDK 21、带 GameCube Loader 扩展的 Ghidra 12.1.4，以及对应平台的构建依赖。完成提取和生成后运行：

```sh
cd rust
cargo build --locked -p ac-bevy
```

运行生成的 `ac-bevy` 程序，并传入兼容光盘镜像路径。启动器也可以搜索镜像或打开文件选择器。请勿将游戏镜像发布到仓库或 Release 压缩包中。

## GitHub 源码包内容

源码包包含手写运行时代码、构建工具、精选元数据、文档和 Cargo lockfile。不包含可执行文件、`target/` 或 `dist/` 构建目录、光盘镜像、提取或生成的游戏数据、存档、个人设置和日志。生成文件应按构建指南从用户自己的光盘生成。

## 文档

- [构建说明](docs/compilar.md)
- [设置与控制](docs/settings.md)
- [分屏原型与限制](docs/prototipo-pantalla-dividida.md)
- [无边界 Acre 移植分析](docs/borderless-acres-portability.md)
- [多人协议](docs/multiplayer-protocol.md)与[网络设计](docs/multiplayer-networking.md)
- [Dolphin 兼容纹理包](textures/packs/4k/README.md)
- [上游项目](docs/upstream.md)

## 许可证与致谢

本分支沿用上游项目的 **GNU GPL v2** 许可证，详见 [LICENSE](LICENSE)。原始移植项目和反编译团队的致谢见[上游仓库](https://github.com/LeftInWalmart/AnimalCrossingRustPort)。Animal Crossing 及其游戏资源归 Nintendo 所有，本仓库不包含这些内容。
