# GitCharm Desktop

> 独立、完整的类 JetBrains / GitCharm 桌面 Git 客户端，使用 Rust + [GPUI](https://gpui.rs/) 从零实现，不依赖 VS Code。

GitCharm 原本是 VS Code 扩展；JetBrains 的独立 Git Client 在 2025 年 Closed Beta 之后已停止开发
（[IJPL-72504 评论](https://youtrack.jetbrains.com/issue/IJPL-72504/Make-git-client-a-standalone-app#focus=Comments-27-12868395.0-0)）。
这个项目把两者最有价值的工作流做成一个真正的独立桌面应用：打开仓库、查看改动、暂存、提交、翻历史、管分支、藏改动、同步远端。

![Changes](docs/screenshot-changes.png)

| Log | Branches |
| --- | --- |
| ![Log](docs/screenshot-log.png) | ![Branches](docs/screenshot-branches.png) |

![Interactive Rebase Plan](docs/screenshot-rebase.png)

![Reflog / Undo](docs/screenshot-reflog.png)

### 已实现的核心工作流

| 模块 | 能力 |
| --- | --- |
| Commit 面板 | 分文件 Stage / Unstage / Stage All / Unstage All；提交信息 + 描述；**Commit**、**Commit & Push**、**Amend**、**Sign-off**；空工作区 / 首次提交 / 未发布分支提示 |
| Diff 查看器 | Unified diff 解析、双列行号、hunk 头、增删行配色；未跟踪文件合成 diff；二进制 / 冲突文件处理；超长 diff 截断保护；任意 commit 文件 diff；Stash 整体 diff |
| Change 操作 | 暂存/取消暂存单个文件；放弃未暂存修改或删除未跟踪文件（二次确认）；在系统默认编辑器打开；冲突文件 `Take Ours / Take Theirs` 并自动 stage |
| Log | `uniform_list` 虚拟滚动；按 parent 计算的彩色 **commit graph**；branch / remote / tag 标签；文本 / 作者 / hash / ref 过滤；提交详情（作者、日期、SHA、body、文件列表）；Cherry-pick、Revert、Reset(Soft/Mixed/Hard)、Tag、Branch、Copy SHA |
| Interactive Rebase | 选中一个 commit 作为 base，打开 **Rebase Plan**：逐条 Pick / Reword / Edit / Squash / Fixup / Drop，↑↓ 调整顺序；Reword 用弹窗输入新 message；通过临时 `GIT_SEQUENCE_EDITOR` 生成 todo；冲突后复用顶部 Continue，Edit 停止后 Continue 继续；空 commit 被 Git 丢弃时不会误改前一个 commit；拒绝非 HEAD 祖先、含 merge 的线性范围，要求工作区干净 |
| Reflog / Undo | 顶部 **Undo** 与 **Reflog** 标签页：查看 HEAD reflog 时间线；一键撤销最近一次操作（commit / rebase / reset / merge / cherry-pick / checkout 等），rebase 自动回到整个 rebase 开始前的 tip；任意历史条目 **Restore**（`git reset --hard`）；撤销 checkout 时切回原分支；要求工作区干净且没有进行中的 Git 操作 |
| Branches | 本地 / 远端分支列表，HEAD、upstream、ahead/behind、gone 状态；Checkout（远端分支自动建立 tracking 本地分支）、Merge、Rebase、Rename、Delete（普通/强制）；New Branch from HEAD 或任意 commit |
| Tags | 新建 lightweight tag、删除、通过 origin 推送 |
| Stash | Stash Changes（包含 untracked，可写说明）、Apply / Pop / Drop、Stash diff 与逐文件预览 |
| Sync | Fetch all --prune、Pull（Merge / Rebase / FF-only 三策略）、Push（自动 `-u` 发布新分支）、Sync（fetch → pull → push）、ahead/behind 计数、`--autostash` |
| 冲突与进行中操作 | 检测 MERGING / REBASING / CHERRY-PICKING / REVERTING / BISECTING；顶部横幅、Abort、Continue、冲突计数与逐文件处理 |
| 多仓库 | 命令行可传多个仓库；顶部仓库 pill 切换；记住最近仓库；recent repositories 列表 |
| 命令面板 | `⌘⇧P` / `⌘K` 打开，模糊过滤；跳转页面、Stage/Unstage all、Fetch/Pull/Push/Sync、New Branch、Stash、Open repo、Quit |
| Settings | Sign-off、Pull 策略、Auto-stash、Log 载入条数（1000/2000/5000）、仓库信息与快捷键；自动持久化 |
| Pull Requests（可选） | 探测 `gh` CLI，列出 GitHub PR（标题、作者、head→base、Draft、更新时间）；Open 到浏览器、Checkout PR；未登录时给出可操作的错误提示 |
| 外观 | JetBrains New UI 风格的深色主题、统一间距 / 圆角 / hover 状态、4000+ 行自绘界面、空状态、Toast 反馈 |

### 尚未实现 / 与原版的差距

这是一份**可用且完整的核心 Git 客户端**，但不是 GitCharm（约 7 万行 TS）或 JetBrains Git Client 的逐功能复刻。明确没有做的：

- 逐 hunk / 逐行暂存，partial commit，changelists，拖拽分组；patch-based Shelf（目前用 Stash 实现同类目的）
- Interactive Rebase 的拖拽排序（目前用 ↑↓）、rebase-merges / `--rebase-merges`、autosquash
- Worktrees、git notes、submodule 专项视图、file history / blame / annotations
- Git profile 切换、受保护分支策略、commit message 模板 / gitmoji / AI 生成
- PR 详情页（评论、review、CI）、创建 PR、Issues、GitLab/Bitbucket/Gitea/Azure DevOps
- AI 辅助、MCP server、VS Code command 的完整对应、Undo 全链路
- 除 macOS 之外的平台构建验证（GPUI 本身支持 Windows/Linux，代码暂无平台特定调用，但只在本机 macOS 上构建和截图）

原 GitCharm 的默认 changelists 模式、选择性提交等能力目前在 UI 里用“先把文件 Stage 好再 Commit”的经典 Git 流程替代。

### 运行

要求：macOS 12+、Rust ≥ 1.85（edition 2024）、`git` 在 PATH 中、系统 Clang/Metal 运行时。  
本项目启用了 GPUI 的 `runtime_shaders` 特性，所以构建时不需要安装完整的 Xcode Metal Toolchain。

```bash
cd gitcharm-desktop
cargo run --release -- /path/to/your-repo
```

或使用自带的演示仓库：

```bash
bash scripts/make_demo.sh
cargo run --release -- demo/aurora-notes
```

演示仓库包含 12 个提交、4 条本地分支、4 条远端分支、2 个 tag、1 个 stash，以及“1 staged + 3 unstaged/untracked”的工作区。

生成可双击的 `.app`：

```bash
bash scripts/bundle_macos.sh
open "dist/GitCharm Desktop.app" --args "$PWD/demo/aurora-notes"
```

### 键盘快捷键

| 快捷键 | 动作 |
| --- | --- |
| `⌘↵` | Commit 已暂存的改动 |
| `⌘⇧P` / `⌘K` | 命令面板 |
| `⌘R` | 刷新仓库 |
| `⌘O` | 打开仓库… |
| `⌘⌥L` | 跳到 Log |
| `⌘⌥←` / `⌘⌥→` | 上一个 / 下一个 tab |
| `Enter` | 在弹窗里确认 |
| `Esc` | 关闭弹窗 / 命令面板 |
| `⌘Q` | 退出 |

文本输入支持原生 IME 组合输入、选区、复制/粘贴/剪贴板与 `⌘A`。

### 验证

```bash
cargo test --lib                    # 19 个单元测试：状态解析、提交、分支/标签、stash、冲突、diff 解析、graph 布局、rebase 重排/改写/squash/fixup/drop/edit/冲突继续、reflog undo
cargo check --all-targets
cargo build --release
```

视觉回归 / 截图（真正的 GPUI Metal 渲染，但窗口开在屏幕外，不弹窗）：

```bash
cargo run --features screenshot --bin gitcharm-screenshot -- \
  demo/aurora-notes docs/screenshot-changes.png changes 1440 900
# 标签页可选：changes | log | reflog | branches | stash | prs | settings | rebase

# Rebase Plan 需要干净工作区：用这个沙盒（4 个线性提交）复现截图和自测
bash scripts/make_rebase_sandbox.sh
GITCHARM_STATE="$PWD/docs/.state.json" cargo run --features screenshot --bin gitcharm-screenshot -- \
  demo/rebase-sandbox docs/screenshot-rebase.png rebase 1440 900
cp -R demo/rebase-sandbox demo/rebase-selftest
cargo run --features screenshot --bin gitcharm-screenshot -- --rebase-selftest demo/rebase-selftest
```

Reflog 截图可直接用干净的 rebase 沙盒复现：

```bash
cargo run --features screenshot --bin gitcharm-screenshot -- \
  demo/rebase-sandbox docs/screenshot-reflog.png reflog 1440 900
```

本轮实际验证：`cargo test --lib` 19 passed；`cargo check --all-targets --features screenshot` 通过；1440×900 的 Reflog 离屏 Metal 截图；
`gitcharm-screenshot --rebase-selftest <repo>` 通过 HeadlessAppContext 走完整个应用层 rebase 任务（Pick + Reword + Squash + Drop），结果 HEAD 为改写后的 message、工作区干净、分支正确重新附着。
`PRs` 标签页在未登录 `gh` 时会走错误提示分支，未连接真实 GitHub 账户验证。

### 代码结构

```
src/
  main.rs        真实窗口入口（1440×900，最小 1080×680）
  lib.rs         库入口，使 screenshot/test harness 可以复用应用代码
  app.rs         状态、异步操作、Git 命令编排、快捷键 action、命令面板
  git.rs         纯 `git` CLI 后端（porcelain v2、for-each-ref、diff、stash、gh pr、reflog undo、interactive rebase）
  diff.rs        unified diff 解析器、hunk/行号/增删统计、未跟踪文件合成 diff
  text_input.rs  基于 GPUI input 示例适配的单行编辑器（IME/选区/剪贴板）
  views.rs       全部 GPUI 视图渲染（约 4000 行）
  theme.rs       JetBrains 风格深色主题常量
  state.rs       Settings / recent repos 的 JSON 持久化
  snapshot.rs    screenshot feature 的离屏渲染器与 rebase 自测入口
  bin/screenshot.rs
scripts/
  make_demo.sh   创建演示仓库
  bundle_macos.sh 打包 .app
docs/            真实离屏 Metal 截图
```

设计要点：

- **一切通过真实 `git`**：hooks、credential helper、commit signing、本地 config、push options 都会照常生效；没有自己实现 Git 对象库。
- **所有 Git 读取都走 NUL 分隔的 porcelain v2 / for-each-ref 格式**，不解析给人类看的颜色文本。
- **所有写操作都在 `BackgroundExecutor` 上运行**，完成后回到主线程刷新并提示；同一时间只跑一个操作，避免并发写 Git。
- **Log 排除 `refs/stash` 的内部结构提交**，避免把 stash 的 index/untracked 提交误当普通提交显示。
- **图布局**：按 commit parent 维护 active lanes，分支 tip 与 merge 会正确占用/合并 lane（有单元测试）。
- **状态保存**：`~/Library/Application Support/GitCharm Desktop/state.json`；可用 `GITCHARM_STATE` 环境变量覆盖（测试/截图使用）。

### 关于“复刻”

- 上游参考：[RioNoir/GitCharm](https://github.com/RioNoir/GitCharm)（GPL-3.0，VS Code 扩展，React + Zustand webview）。
- 本项目是 **clean-room 的独立 GPUI 重写**：只参考其公开 README 的功能描述、截图与交互理念，不复制其源码，不依赖 VS Code API。
- 项目许可证：GPL-3.0-or-later；GPUI 为 Apache-2.0；`text_input.rs` 改编自 GPUI `input` 示例（Apache-2.0，文件头已注明）。

### 还差什么才会更接近“完整 JetBrains Git Client”

如果要继续迭代，优先级建议：① hunk 级暂存 / changelist；② PR 详情与多平台 forge；③ worktree、annotations/blame；④ Windows / Linux 构建验证。当前版本以“能完成日常工作、操作安全、界面可信”为目标，而不是把未验证的按钮堆出来。
