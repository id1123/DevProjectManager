import { useEffect, useRef, useState } from "react";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import { FolderOpen } from "lucide-react";
import { api, errorMessage } from "./api";
import { WorkspaceDialog } from "./WorkspacePanels";
import { moduleTypeLabel } from "./utils";
import type { DashboardData, DroppedTarget, ModuleType } from "./types";

type Props = { dashboard: DashboardData; projectId: string | null; onChanged: () => Promise<void>; onCreateProject: () => void; notify: (kind: "success" | "error", message: string) => void };

/** Accept native desktop file drops while preserving any active editing dialog. */
export default function DropProjectEntry(props: Props) {
  const latest = useRef(props); latest.current = props;
  const [hover, setHover] = useState(false);
  const [target, setTarget] = useState<DroppedTarget | null>(null);
  const checking = useRef(false);
  useEffect(() => {
    let disposed = false;
    const subscription = getCurrentWebview().onDragDropEvent(({ payload }) => {
      if (disposed) return;
      const blocked = !!document.querySelector(".modal-backdrop");
      if (payload.type === "enter" || payload.type === "over") { setHover(!blocked && !checking.current); return; }
      setHover(false);
      if (payload.type !== "drop") return;
      if (blocked || checking.current) { latest.current.notify("error", "请先完成或关闭当前操作，再拖入项目"); return; }
      if (payload.paths.length !== 1) { latest.current.notify("error", "请一次拖入一个文件夹或 .sln / .slnx 文件"); return; }
      checking.current = true;
      void api.inspectDroppedTarget(payload.paths[0]).then(value => {
        if (!disposed) {
          if (document.querySelector(".modal-backdrop")) latest.current.notify("error", "请关闭当前弹窗后重新拖入");
          else setTarget(value);
        }
      }).catch(e => { if (!disposed) latest.current.notify("error", errorMessage(e)); }).finally(() => { checking.current = false; });
    });
    void subscription.catch(e => { if (!disposed) latest.current.notify("error", `拖入监听不可用：${errorMessage(e)}`); });
    return () => { disposed = true; void subscription.then(unlisten => unlisten()).catch(() => {}); };
  }, []);
  return <>{hover && <div className="project-drop-overlay"><FolderOpen size={40} /><strong>松开以添加项目</strong><span>支持文件夹和 .sln / .slnx 文件，确认后保存配置</span></div>}{target && <DroppedProjectForm key={target.path} {...props} target={target} onClose={() => setTarget(null)} />}</>;
}

/** Confirm the destination and launch configuration before adding a dropped target. */
function DroppedProjectForm({ target, dashboard, projectId, onChanged, onCreateProject, notify, onClose }: Props & { target: DroppedTarget; onClose: () => void }) {
  const platform = navigator.platform.toLowerCase().includes("mac") ? "macos" : "windows";
  const definitions = dashboard.ideDefinitions.filter(d => d.supportedPlatforms.includes(platform) && d.supportedPathKinds.includes(target.pathKind));
  const defaultIde = (type: ModuleType) => {
    const id = type === "other" ? undefined : dashboard.settings.defaultIdeIds[type];
    return definitions.some(d => d.id === id) ? id! : "";
  };
  const [scope, setScope] = useState(projectId ?? dashboard.projects[0]?.id ?? "");
  const [name, setName] = useState(target.name);
  const [type, setType] = useState<ModuleType>(target.moduleType);
  const [ideId, setIdeId] = useState(defaultIde(target.moduleType));
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const saving = useRef(false);
  async function save() {
    if (saving.current) return;
    const project = dashboard.projects.find(p => p.id === scope);
    const ide = definitions.find(d => d.id === ideId);
    if (!project || !ide || !name.trim()) return;
    saving.current = true; setBusy(true); setError("");
    try {
      await api.saveDroppedProject({ projectId: project.id, name: name.trim(), moduleType: type, tags: [type], path: { path: target.path, pathKind: target.pathKind }, ideId, argumentTemplate: ide.defaultArgumentTemplate, linkedModuleIds: [], isFavorite: false, sortOrder: Math.max(-1, ...project.modules.map(m => m.sortOrder)) + 1 });
      await onChanged(); notify("success", "项目已添加"); onClose();
    } catch (e) { setError(errorMessage(e)); } finally { saving.current = false; setBusy(false); }
  }
  return <WorkspaceDialog title="添加拖入的项目" busy={busy} onClose={onClose}><p className="workspace-hint">只保存启动配置，不复制或修改代码文件。文件夹类型可按实际用途调整。</p>{!dashboard.projects.length ? <><p className="workspace-notice">请先创建一个业务项目，再拖入要管理的目录或解决方案。</p><button className="primary-button" onClick={() => { onClose(); onCreateProject(); }}>新建业务项目</button></> : <form className="form-stack" onSubmit={e => { e.preventDefault(); void save(); }}><div className="form-grid"><label>所属业务项目<select value={scope} disabled={busy} onChange={e => setScope(e.target.value)}>{dashboard.projects.map(p => <option key={p.id} value={p.id}>{p.name}</option>)}</select></label><label>项目名称<input required disabled={busy} value={name} onChange={e => setName(e.target.value)} /></label><label>项目类型<select value={type} disabled={busy} onChange={e => { const next = e.target.value as ModuleType; setType(next); setIdeId(defaultIde(next)); }}>{Object.entries(moduleTypeLabel).map(([value, label]) => <option key={value} value={value}>{label}</option>)}</select></label><label>打开应用<select required disabled={busy} value={ideId} onChange={e => setIdeId(e.target.value)}><option value="">请选择 IDE</option>{definitions.map(d => <option key={d.id} value={d.id}>{d.name}</option>)}</select></label></div><label>本地路径<input readOnly value={target.path} /><small className="workspace-hint">{target.pathKind === "file" ? "解决方案文件" : "文件夹"}</small></label>{error && <p className="workspace-error" role="alert">{error}</p>}<div className="workspace-footer"><button disabled={busy} type="button" className="secondary-button" onClick={onClose}>取消</button><button disabled={busy || !name.trim() || !scope || !ideId} className="primary-button">{busy ? "正在添加…" : "确认添加"}</button></div></form>}</WorkspaceDialog>;
}
