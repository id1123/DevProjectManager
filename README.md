# Project Hub

本地开发项目管理器。它把相关代码按“业务项目 → 项目”组织起来，集中保存项目路径、标签和 IDE 启动配置，适合在本机快速找到并打开 API、Web、App 或其他代码项目。

> 当前为早期版本，适合个人或小范围使用。数据和启动配置均保存在本机；尚未承诺跨设备同步、团队协作或生产环境级别的迁移兼容性。

## 当前功能

- 以业务项目组织多个项目，并支持项目描述、图标、颜色和收藏。
- 为业务项目和项目添加标签；主窗口支持多选标签的 **AND（交集）筛选**，选中的标签必须全部匹配。
- 主窗口支持按项目名称、标签或路径搜索，并提供收藏筛选。
- “最近打开”显示扁平的项目列表，不按业务项目分组；项目成功启动后会记录打开时间。
- 快速启动窗口支持全局快捷键。搜索结果以项目名称为优先匹配对象，支持中文项目名的全拼和拼音首字母，并可继续按标签、路径或 IDE 查找和启动项目。
- 应用仅运行一个实例；重复启动会直接显示已有主窗口。
- 关闭主窗口后常驻系统托盘；托盘菜单可直接打开最近使用的项目，也可按业务项目的二级菜单启动项目、恢复主窗口或退出程序。
- 新增、编辑、删除项目配置或修改工作组合后，托盘菜单会同步更新。
- 全部项目支持详细/精简模式；精简模式仅显示项目名称和编辑入口。
- 新建项目时会根据 API、Web、App 等类型自动带入对应标签。
- 支持文件或文件夹作为项目目标路径；API 项目可保存 `.sln` 文件路径。
- 内置 Rider、WebStorm、Visual Studio、VS Code、HBuilderX 配置，也可以新增自定义 IDE、启动命令和参数模板。
- IDE 配置位于设置窗口的“IDE 管理”页签。
- 支持通过 PATH 命令或可执行文件启动；VS Code 可使用 `code` 命令。
- 支持浅色/深色主题和 SQLite 本地持久化。
- 设置页可从 GitHub Releases 检查、下载并安装签名更新。
- Windows 下由后端隐藏启动命令、PATH 检测和 IDE 探测的控制台窗口，避免启动时闪出 CMD 窗口。

## 技术栈

- [Tauri 2](https://tauri.app/) / Rust
- React 19 / TypeScript / Vite
- SQLite（`rusqlite` bundled）
- Fuse.js / Lucide React

## 开发环境

Windows：

- Node.js 20+
- Rust stable（MSVC toolchain）
- Microsoft C++ Build Tools
- WebView2 Runtime

macOS：

- Node.js 20+
- Rust stable
- Xcode Command Line Tools

安装依赖并启动桌面开发模式：

```bash
npm install
npm run tauri dev
```

只构建前端进行快速检查：

```bash
npm run build
```

构建当前平台的桌面安装包：

```bash
npm run tauri build
```

macOS 安装包需要在 macOS 上构建；正式分发时还需要按目标平台配置代码签名。构建命令会生成安装包，不是查看开发效果的必要步骤。

## 发布与应用内更新

应用内更新从 GitHub Releases 获取版本信息和安装包。发布新版本时，先更新 `src-tauri/tauri.conf.json` 中的版本号并提交，再推送对应的版本 tag；`.github/workflows/release.yml` 会在 Windows runner 上自动构建 NSIS 安装包、生成 updater manifest，并创建 GitHub Release。也可以在 GitHub Actions 页面手动运行该工作流，并填写要发布的 tag。

仓库的 Actions Secrets 需要配置更新签名密钥：

- `TAURI_SIGNING_PRIVATE_KEY`
- `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`（仅当私钥设置了密码时需要）

对应的公钥写入 `src-tauri/tauri.conf.json` 的 updater 配置中。私钥只应保存在本机安全位置和 GitHub Actions Secrets，绝不能提交到仓库、README 或 Release 附件。GitHub Actions 使用仓库自带的 `GITHUB_TOKEN` 创建 Release；当前只发布 NSIS 包，以保持 Windows 安装与应用内更新流程一致。Release 保持为 GitHub 的正式 Release，这样固定的 `/releases/latest/download/latest.json` 地址才能持续提供最新更新清单。工作流会在上传完成后将清单中的 GitHub API asset 地址自动改为 Release 的 `browser_download_url`，避免客户端匿名调用 GitHub API 触发速率限制。

## 数据位置与安全

SQLite 数据库文件名为 `dev-project-manager.sqlite3`，保存在操作系统为应用分配的本地数据目录中。删除业务项目或项目只会删除管理器中的配置，不会删除真实代码文件。

启动配置和导出的 JSON 文件可能包含本机路径、命令及参数，请按本地配置文件对待，不要把敏感路径或凭据提交到公开仓库。应用不会把这些数据自动上传到远程服务。

## 升级提示

数据库结构、配置格式和 UI 仍可能在后续版本调整。具体变更请查看 [更新日志](CHANGELOG.md)。

## 许可证

本项目采用 [MIT License](LICENSE)。

## Git 状态与项目终端

主窗口的项目列表（详细、精简及最近打开）和业务项目详情支持显示当前分支、工作区改动文件数，并提供手动刷新、复制分支及打开远程仓库。文件项目（如 `.sln`）从所在目录识别仓库，支持仓库子目录和 Git worktree。同一工作区共用查询结果，不同 worktree 独立统计；暂存、未暂存和未跟踪文件按文件计数。首次加载后不轮询，外部修改后请手动刷新。

需要本机已安装 Git 并可从 PATH 调用。查询在后台执行并设置超时与并发限制；Git 不可用、无效路径、非仓库或权限错误会显示在项目旁。空仓库显示初始分支，detached HEAD 显示分离状态。查询不执行 fetch、pull、push、commit，不修改仓库或 Git 全局配置。远程地址优先 origin，再尝试其他远程；常见 HTTPS/SSH 地址转换为浏览器 URL。

“打开终端”以文件夹本身或项目文件所在目录为工作目录。Windows 优先 Windows Terminal，失败时回退 PowerShell；含分号路径直接使用 PowerShell，避免 Windows Terminal 将其解释为命令分隔符。macOS 使用系统 Terminal。只打开交互终端，不自动执行开发命令。终端使用当前路径，不依赖项目 IDE 是否可用。

无需新增设置或数据库字段，现有配置导入导出格式保持兼容。

本轮验证：`npm run build`、`cargo check --manifest-path src-tauri/Cargo.toml` 和 `cargo test --manifest-path src-tauri/Cargo.toml --lib`。Git 测试使用临时仓库，覆盖普通仓库、子目录、`.sln`、worktree、空仓库、detached HEAD、暂存/未暂存/未跟踪与重复计数、远程 origin 优先/回退、无效路径和非仓库、缺失 Git 可执行文件、超时及大输出。终端测试覆盖中文、空格、引号、`&`、分号路径的目录解析和 Windows PowerShell 子进程实际工作目录。现有配置、批处理 IDE 参数和数据库测试一起执行。

桌面验收待办：Windows Terminal 和 PowerShell 的可见窗口及工作目录、复制分支和浏览器打开远程仓库、详细/精简/窄窗口布局、IDE/联动/快速启动/托盘操作回归；macOS Terminal 需要在 macOS 实机验证。自动化构建与测试不代表这些桌面操作已通过。

## 路径维护

主窗口侧栏提供“路径维护”，业务项目详情提供当前业务项目范围的入口。手动检查只访问已配置的目标，不递归扫描磁盘；结果区分有效、未配置、不存在、类型不匹配和无法访问。

单项重新定位支持文件或目录；未配置的项目可以选择任一种目标类型。批量修复按完整目录前缀匹配，在 Windows 下忽略盘符及目录前缀的 ASCII 大小写并兼容斜杠。修改预览展示原路径、新路径和有效性，只允许勾选有效目标。保存前重新检查目标及原配置，所有选中修改在同一事务内完成；其中一项失败时整体回滚。修复不移动代码文件，也不更改 IDE、标签和联动配置。

## 工作组合

主窗口侧栏和业务项目详情可管理工作组合。每个组合属于一个业务项目，包含有序的项目 IDE、项目终端、文件夹及 HTTP/HTTPS 网址。终端使用项目当前路径；项目改名或重新定位后组合自动跟随。项目被删除时保留失效引用，检查界面提示修复，编辑时可移除。删除业务项目时同时删除其组合。

主窗口、快速启动和托盘均可进入组合检查界面。检查后可修复异常或显式跳过异常项，按清单顺序向系统提交打开请求，不等待程序加载完成，不展开项目原有联动。结果按项显示已提交、失败和跳过，重试仅处理失败与跳过项。普通项目启动保留原有联动行为。终端不自动执行开发命令。

工作组合使用新增的 `work_groups` 表和第 6 版数据库迁移。设置页不再显示配置导入导出入口；保留的旧后端导出格式不包含工作组合。

### 开发验证

- `npm run build`：前端类型检查和生产构建
- `cargo test --manifest-path src-tauri/Cargo.toml --lib`：数据库、路径边界、事务回滚、过期预览、组合引用、执行顺序及失败重试测试
- `node node_modules/vite/bin/vite.js --host 127.0.0.1` 后访问 `/tests/preview.html`：使用演示数据检查主窗口、路径维护和组合交互；附加 `?launcher` 可检查快速启动搜索。此页面不访问真实数据库，也不会真正打开 IDE、终端或网址

桌面验收应另行确认系统文件选择器、托盘入口、快捷键入口、真实 IDE/终端/浏览器启动及持久化重启；浏览器演示和单元测试不替代这些实机检查。跨平台终端行为需在对应系统验收。

## 拖入添加与快速启动

将单个本机文件夹或 `.sln` 文件拖入主窗口，可确认所属业务项目、名称、类型和 IDE 后添加。解决方案默认识别为 API，文件夹默认识别为其他类型，可在确认表单调整。不会复制、移动代码文件；同一业务项目内的重复路径不能再次添加。已有编辑弹窗打开时不会被新的拖入操作覆盖。

快速启动使用轻量配置快照，不在每次唤起时遍历磁盘目标；保留已有列表并合并同时发生的刷新请求。实际启动时仍校验目标路径。搜索结果可滚动查看全部匹配项；输入法组词期间的方向键和确认键交由输入法处理。托盘启动失败时主窗口显示错误，可进一步检查路径或 IDE 配置。

拖放需在 Tauri 桌面窗口验证，普通浏览器的演示页不提供原生系统拖放能力。
