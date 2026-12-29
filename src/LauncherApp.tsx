import { useEffect, useLayoutEffect, useMemo, useRef, useState, type ReactNode } from "react";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { ArrowUpDown, Code2, Copy, CornerDownLeft, FileCode2, FolderOpen, Search, Star, Terminal, X } from "lucide-react";
import { api, errorMessage } from "./api";
import { defaultSettings, type DashboardData, type LauncherItem, type WorkGroup } from "./types";
import { launcherItems, moduleTypeLabel, moduleTypeTone, searchLauncherItems } from "./utils";

const empty: DashboardData = {
  projects: [],
  ideDefinitions: [],
  ideInstallations: [],
  settings: defaultSettings,
};

function highlightSearchText(text: string, query: string, keyPrefix: string): ReactNode {
  const normalizedQuery = query.trim();
  if (!normalizedQuery) return text;

  const lowerText = text.toLocaleLowerCase();
  const lowerQuery = normalizedQuery.toLocaleLowerCase();
  const parts: ReactNode[] = [];
  let cursor = 0;
  let matchIndex = lowerText.indexOf(lowerQuery, cursor);

  while (matchIndex >= 0) {
    if (matchIndex > cursor) parts.push(text.slice(cursor, matchIndex));
    parts.push(<span key={`${keyPrefix}-highlight-${matchIndex}`} className="search-highlight">{text.slice(matchIndex, matchIndex + normalizedQuery.length)}</span>);
    cursor = matchIndex + normalizedQuery.length;
    matchIndex = lowerText.indexOf(lowerQuery, cursor);
  }

  if (!parts.length) return text;
  if (cursor < text.length) parts.push(text.slice(cursor));
  return parts;
}

export default function LauncherApp() {
  const [dashboard, setDashboard] = useState(empty);
  const [groups, setGroups] = useState<WorkGroup[]>([]);
  const launching = useRef(false);
  const keepOpen = useRef(false);
  const [actionBusy, setActionBusy] = useState(false);
  const [actionNotice, setActionNotice] = useState("");
  const [temporaryIde, setTemporaryIde] = useState("");
  const [query, setQuery] = useState("");
  const [selected, setSelected] = useState(0);
  const [repairProject, setRepairProject] = useState<string | null>(null);
  const [error, setError] = useState("");
  const inputRef = useRef<HTMLInputElement>(null);
  const selectedItemRef = useRef<HTMLButtonElement>(null);
  const currentWindow = getCurrentWindow();
  const refreshPromise = useRef<Promise<void> | null>(null);
  const refreshedAt = useRef(0);
  const composing = useRef(false);
  const compositionEndedAt = useRef(0);

  /** Reuse in-flight reads and keep the previous results visible while refreshing. */
  function refresh(): Promise<void> {
    if (refreshPromise.current) return refreshPromise.current;
    if (Date.now() - refreshedAt.current < 250) return Promise.resolve();
    const request = (async () => {
      try {
        const [value, workGroups] = await api.launcherData();
        setGroups(workGroups);
        setDashboard({ ...empty, ...value, projects: value.projects ?? [], ideDefinitions: value.ideDefinitions ?? [], ideInstallations: value.ideInstallations ?? [] });
        document.documentElement.dataset.theme = value.settings?.theme ?? "system";
        refreshedAt.current = Date.now();
      } catch (cause) { setError(errorMessage(cause)); }
    })();
    refreshPromise.current = request;
    void request.finally(() => { refreshPromise.current = null; });
    return request;
  }

  useEffect(() => {
    void refresh();
    const focusSearch = () => {
      keepOpen.current = false;
      setQuery("");
      setSelected(0);
      setError("");
      setRepairProject(null);
      setActionNotice("");
      setTemporaryIde("");
      void refresh();
      window.setTimeout(() => inputRef.current?.focus(), 30);
    };
    const unlistenPromise = currentWindow.onFocusChanged(({ payload }) => {
      if (payload) {
        inputRef.current?.focus();
        // Returning from the IDE must preserve the search and result order.
        if (!keepOpen.current) void refresh();
        keepOpen.current = false;
      } else if (!keepOpen.current) void hide();
    });
    const unlistenShownPromise = currentWindow.listen("launcher://shown", focusSearch);
    return () => {
      void unlistenPromise.then((unlisten) => unlisten());
      void unlistenShownPromise.then((unlisten) => unlisten());
    };
  }, []);

  const searchableItems = useMemo(() => {
    const groupItems: LauncherItem[] = groups.flatMap(group => {
      const project = dashboard.projects.find(p => p.id === group.projectId);
      if (!project) return [];
      return [{ groupId: group.id, project, module: { id: `group:${group.id}`, projectId: project.id, name: group.name, moduleType: "other", tags: ["工作组合"], argumentTemplate: [], linkedModuleIds: [], isFavorite: false, sortOrder: 0 } }];
    });
    return [...launcherItems(dashboard.projects, dashboard.ideDefinitions), ...groupItems];
  }, [dashboard.projects, dashboard.ideDefinitions, groups]);
  const items = useMemo(() => searchLauncherItems(searchableItems, query), [searchableItems, query]);

  const activeItem = items[selected];
  const platform = navigator.platform.toLowerCase().includes("mac") ? "macos" : "windows";
  const temporaryIdes = dashboard.ideDefinitions.filter(ide =>
    ide.supportedPlatforms.includes(platform) &&
    ide.supportedPathKinds.includes(activeItem?.module.path?.pathKind ?? "directory") &&
    dashboard.ideInstallations.some(installation => installation.ideId === ide.id && installation.platform === platform && installation.enabled && installation.status === "available")
  );
  const canUseTemporaryIde = temporaryIdes.some(ide => ide.id === temporaryIde);
  useEffect(() => { setTemporaryIde(""); setActionNotice(""); }, [activeItem?.module.id]);

  useEffect(() => setSelected((value) => Math.min(value, Math.max(0, items.length - 1))), [items.length]);

  useLayoutEffect(() => {
    selectedItemRef.current?.scrollIntoView({ block: "nearest", inline: "nearest" });
  }, [items, selected, error]);

  useEffect(() => {
    const handleKeyDown = (event: KeyboardEvent) => {
      if (event.isComposing || composing.current || event.keyCode === 229 || (event.key === "Enter" && Date.now() - compositionEndedAt.current < 80)) return;
      if (event.target instanceof Element && event.target.closest(".launcher-actions")) return;
      if (error) { if (event.key === "Escape") { event.preventDefault(); setError(""); } return; }
      if (event.key === "Enter" && (event.repeat || document.activeElement !== inputRef.current)) return;
      if (event.key === "ArrowDown") {
        event.preventDefault();
        setSelected((value) => Math.min(Math.max(0, items.length - 1), value + 1));
      }
      if (event.key === "ArrowUp") {
        event.preventDefault();
        setSelected((value) => Math.max(0, value - 1));
      }
      if (event.key === "Enter" && items[selected]) {
        event.preventDefault();
        void launch(items[selected]);
      }
      if (event.key === "Escape") {
        event.preventDefault();
        void hide();
      }
      if (event.key.length === 1 && !event.ctrlKey && !event.metaKey && !event.altKey && document.activeElement !== inputRef.current) {
        event.preventDefault();
        inputRef.current?.focus();
        setQuery((value) => value + event.key);
        setSelected(0);
      }
    };
    window.addEventListener("keydown", handleKeyDown, true);
    return () => window.removeEventListener("keydown", handleKeyDown, true);
  }, [items, selected, error]);

  async function hide() {
    try {
      keepOpen.current = false;
      await api.hideLauncher();
    } catch (cause) {
      setError(errorMessage(cause));
    }
  }

  /** Submit an IDE launch; an override is temporary and never saved. */
  async function launch(item: LauncherItem, ideId?: string, standalone = false) {
    if (launching.current) return;
    launching.current = true;
    keepOpen.current = standalone;
    setActionBusy(true);
    setActionNotice("");
    setRepairProject(null);
    try {
      if (item.groupId) await api.showWorkGroup(item.groupId);
      else await api.launchModule(item.module.id, ideId, standalone);
      if (standalone) {
        setActionNotice(`已单独启动 ${item.module.name}`);
        inputRef.current?.focus();
      } else await hide();
    } catch (cause) {
      keepOpen.current = false;
      setError(errorMessage(cause));
      if (!item.groupId) setRepairProject(item.project.id);
    } finally { launching.current = false; setActionBusy(false); }
  }

  /** Run a selected project's auxiliary action without changing its launch profile. */
  async function projectAction(item: LauncherItem, action: "directory" | "terminal" | "copy") {
    if (launching.current || item.groupId || !item.module.path?.path) return;
    launching.current = true; setActionBusy(true); setActionNotice(""); setRepairProject(null);
    try {
      if (action === "copy") {
        await navigator.clipboard.writeText(item.module.path.path);
        setActionNotice(`已复制 ${item.module.name} 的路径`);
      } else {
        if (action === "directory") await api.revealModule(item.module.id);
        else await api.openProjectTerminal(item.module.id);
        await hide();
      }
    } catch (cause) {
      setError(errorMessage(cause));
      if (action !== "copy") setRepairProject(item.project.id);
    } finally { launching.current = false; setActionBusy(false); }
  }

  return <main className="launcher-shell">
    <div className="launcher-search"><Search size={22} /><input ref={inputRef} onCompositionStart={() => { composing.current = true; }} onCompositionEnd={() => { composing.current = false; compositionEndedAt.current = Date.now(); }} autoFocus value={query} onChange={(event) => { setQuery(event.target.value); setSelected(0); }} placeholder="搜索项目名称或拼音、标签、路径、IDE…" />{query && <button className="icon-button" title="清空搜索" onClick={() => setQuery("")}><X size={17} /></button>}<button className="icon-button launcher-close" title="关闭快速启动" onClick={() => void hide()}><X size={18} /></button></div>
    {error ? <div className="launcher-error">{error}<div className="workspace-actions"><button className="secondary-button small" onClick={() => setError("")}>返回搜索</button>{repairProject && <button className="secondary-button small" onClick={() => void api.showPathMaintenance(repairProject).then(hide).catch(e => setError(errorMessage(e)))}>检查项目路径</button>}</div></div> : <div className="launcher-results">{items.length ? items.map((item, index) => <button key={item.module.id} ref={selected === index ? selectedItemRef : null} className={`launcher-item ${selected === index ? "selected" : ""}`} disabled={actionBusy} onMouseMove={() => { if (!actionBusy) setSelected(index); }} onClick={() => void launch(item)}
      onContextMenu={(event) => {
        event.preventDefault();
        if (item.groupId || event.button !== 2) return;
        setSelected(index);
        void launch(item, undefined, true);
      }}><div className={`module-icon ${moduleTypeTone[item.module.moduleType]}`}><FileCode2 size={20} /></div><div className="launcher-copy"><div className="launcher-title"><strong>{highlightSearchText(item.project.name, query, "project")} <span>/</span> {highlightSearchText(item.module.name, query, "module")}</strong>{item.module.linkedModuleIds.length > 0 && <span className="linked-badge">联动 {item.module.linkedModuleIds.length}</span>}</div><small>{item.groupId ? "工作组合" : moduleTypeLabel[item.module.moduleType]} · {item.module.tags.join(" · ") || item.module.path?.path || "未配置路径"}</small></div>{item.module.isFavorite || item.project.isFavorite ? <Star size={15} fill="currentColor" className="favorite-star" /> : null}<span className="launcher-ide"><Code2 size={15} />{item.groupId ? "检查并启动" : item.ide?.name ?? "未指定 IDE"}</span></button>) : <div className="launcher-empty"><Search size={25} /><strong>{query ? "没有匹配的项目" : "还没有可启动的项目"}</strong><span>{query ? "试试项目名、拼音首字母、标签、路径或 IDE" : "请先在主窗口中完成项目配置"}</span></div>}</div>}
    {!error && activeItem && !activeItem.groupId && <section className="launcher-actions" aria-label="当前项目快捷操作">
      <div className="launcher-action-heading"><span title={`${activeItem.project.name} / ${activeItem.module.name}`}>{activeItem.module.name}</span><small role="status">{actionBusy ? "正在处理…" : actionNotice}</small></div>
      <div className="launcher-action-controls">
        <button disabled={actionBusy || !activeItem.module.path?.path} title="打开项目文件夹，文件项目会定位到文件所在目录" onClick={() => void projectAction(activeItem, "directory")}><FolderOpen size={14} />打开目录</button>
        <button disabled={actionBusy || !activeItem.module.path?.path} title="在项目目录打开终端" onClick={() => void projectAction(activeItem, "terminal")}><Terminal size={14} />终端</button>
        <button disabled={actionBusy || !activeItem.module.path?.path} title="复制完整项目路径" onClick={() => void projectAction(activeItem, "copy")}><Copy size={14} />复制路径</button>
        <div className="launcher-temporary-ide"><select aria-label="临时使用的 IDE" title="仅本次使用，不改变默认 IDE" value={canUseTemporaryIde ? temporaryIde : ""} disabled={actionBusy || !activeItem.module.path?.path || !temporaryIdes.length} onChange={event => setTemporaryIde(event.target.value)}><option value="">{temporaryIdes.length ? "临时换 IDE…" : "暂无可用 IDE"}</option>{temporaryIdes.map(ide => <option key={ide.id} value={ide.id}>{ide.name}</option>)}</select><button disabled={actionBusy || !activeItem.module.path?.path || !canUseTemporaryIde} onClick={() => void launch(activeItem, temporaryIde)}>打开</button></div>
      </div>
    </section>}
    <footer className="launcher-footer"><span><ArrowUpDown size={14} />选择</span><span><CornerDownLeft size={14} />打开</span><span>右键单独启动并保留窗口</span><span><kbd>Esc</kbd>关闭</span><span className="launcher-count">{items.length} 个结果</span></footer>
  </main>;
}
