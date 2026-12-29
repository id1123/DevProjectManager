mod database;
mod drop_project;
mod git;
mod launcher;
mod models;
mod repository;
mod services;
#[cfg(windows)]
mod tray_windows;
mod workspace;

use database::AppState;
use models::*;
use std::str::FromStr;
use tauri::{
    menu::{MenuBuilder, MenuItemBuilder, SubmenuBuilder},
    tray::{MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent},
    AppHandle, Emitter, Manager, State, WebviewWindow, WindowEvent,
};
use tauri_plugin_autostart::ManagerExt as AutostartManagerExt;
use tauri_plugin_global_shortcut::{
    Builder as GlobalShortcutBuilder, GlobalShortcutExt, Shortcut, ShortcutState,
};

const AUTOSTART_ARG: &str = "--autostart";

fn with_db<T>(
    state: &State<AppState>,
    operation: impl FnOnce(&mut rusqlite::Connection) -> Result<T, String>,
) -> Result<T, String> {
    let mut db = state
        .db
        .lock()
        .map_err(|_| "本地配置数据库正被占用".to_string())?;
    operation(&mut db)
}
/// Position the launcher on the active screen before showing and focusing it.
fn show_launcher(app: &AppHandle) {
    if let Some(window) = app.get_webview_window("launcher") {
        if let Err(error) = launcher::position_on_active_monitor(&window) {
            eprintln!("快速启动窗口定位失败：{error}");
        }
        let _ = window.show();
        let _ = window.set_always_on_top(true);
        let _ = window.set_focus();
        let _ = window.emit("launcher://shown", ());
    }
}
fn register_shortcut(app: &AppHandle, shortcut_text: &str) -> Result<(), String> {
    let shortcut =
        Shortcut::from_str(shortcut_text).map_err(|e| format!("全局快捷键格式无效：{e}"))?;
    let manager = app.global_shortcut();
    manager
        .unregister_all()
        .map_err(|e| format!("无法更新全局快捷键：{e}"))?;
    manager
        .register(shortcut)
        .map_err(|e| format!("无法注册全局快捷键（可能已被其他程序占用）：{e}"))
}

const TRAY_ID: &str = "main-tray";
const TRAY_OPEN_MAIN: &str = "tray-open-main";
const TRAY_QUIT: &str = "tray-quit";
const TRAY_RECENT_PREFIX: &str = "tray-recent-";
const TRAY_BUSINESS_PREFIX: &str = "tray-business-";
const TRAY_PROJECT_PREFIX: &str = "tray-project-";
const TRAY_SINGLE_PREFIX: &str = "tray-single-";
const PROJECT_LAUNCHED_EVENT: &str = "project://launched";

fn show_main_window(app: &AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.unminimize();
        let _ = window.show();
        let _ = window.set_focus();
    }
}

fn build_tray_menu(
    app: &AppHandle,
    standalone_menu: bool,
) -> Result<tauri::menu::Menu<tauri::Wry>, String> {
    let projects = app
        .try_state::<AppState>()
        .and_then(|state| {
            state
                .db
                .lock()
                .ok()
                .and_then(|db| repository::list_projects(&db).ok())
        })
        .unwrap_or_default();

    let groups = app
        .try_state::<AppState>()
        .and_then(|state| {
            state
                .db
                .lock()
                .ok()
                .and_then(|db| workspace::list_groups(&db).ok())
        })
        .unwrap_or_default();
    let recent = {
        let mut modules = projects
            .iter()
            .flat_map(|project| {
                let project_name = project.name.clone();
                project.modules.iter().filter_map(move |module| {
                    module
                        .last_opened_at
                        .map(|opened_at| (opened_at, module, project_name.clone()))
                })
            })
            .collect::<Vec<_>>();
        modules.sort_by(|a, b| b.0.cmp(&a.0));
        modules.truncate(5);
        modules
    };

    let open_main = MenuItemBuilder::with_id(TRAY_OPEN_MAIN, "打开主窗口")
        .build(app)
        .map_err(|e| e.to_string())?;
    let quit = MenuItemBuilder::with_id(TRAY_QUIT, "退出")
        .build(app)
        .map_err(|e| e.to_string())?;
    let mut builder = MenuBuilder::new(app).item(&open_main);
    if !recent.is_empty() {
        builder = builder.separator();
        for (_, module, project_name) in recent {
            let label = if module.linked_module_ids.is_empty() {
                format!("{} · {}", module.name, project_name)
            } else {
                format!(
                    "{} · {}（联动 {}）",
                    module.name,
                    project_name,
                    module.linked_module_ids.len()
                )
            };
            let item =
                MenuItemBuilder::with_id(format!("{TRAY_RECENT_PREFIX}{}", module.id), label)
                    .build(app)
                    .map_err(|e| e.to_string())?;
            builder = builder.item(&item);
        }
    }

    if !projects.is_empty() {
        builder = builder.separator();
        for project in &projects {
            let mut submenu = SubmenuBuilder::with_id(
                app,
                format!("{TRAY_BUSINESS_PREFIX}{}", project.id),
                &project.name,
            );
            for module in &project.modules {
                let name = if module.name.is_empty() {
                    "未命名项目"
                } else {
                    &module.name
                };
                let label = if module.linked_module_ids.is_empty() {
                    name.to_string()
                } else {
                    format!("{name}（联动 {}）", module.linked_module_ids.len())
                };
                let item =
                    MenuItemBuilder::with_id(format!("{TRAY_PROJECT_PREFIX}{}", module.id), label)
                        .build(app)
                        .map_err(|e| e.to_string())?;
                submenu = submenu.item(&item);
            }
            if standalone_menu
                && project
                    .modules
                    .iter()
                    .any(|m| !m.linked_module_ids.is_empty())
            {
                let mut single = SubmenuBuilder::new(app, "单独启动");
                for module in project
                    .modules
                    .iter()
                    .filter(|m| !m.linked_module_ids.is_empty())
                {
                    single =
                        single.text(format!("{TRAY_SINGLE_PREFIX}{}", module.id), &module.name);
                }
                let single = single.build().map_err(|e| e.to_string())?;
                submenu = submenu.separator().item(&single);
            }
            for group in groups.iter().filter(|g| g.project_id == project.id) {
                let item = MenuItemBuilder::with_id(
                    format!("tray-group-{}", group.id),
                    format!("组合 · {}…", group.name),
                )
                .build(app)
                .map_err(|e| e.to_string())?;
                submenu = submenu.item(&item);
            }
            let submenu = submenu.build().map_err(|e| e.to_string())?;
            builder = builder.item(&submenu);
        }
    }

    builder
        .separator()
        .item(&quit)
        .build()
        .map_err(|e| e.to_string())
}

fn refresh_tray_menu(app: &AppHandle) {
    if let Some(tray) = app.tray_by_id(TRAY_ID) {
        match build_tray_menu(app, !cfg!(windows)) {
            Ok(menu) => {
                if let Err(error) = tray.set_menu(Some(menu.clone())) {
                    eprintln!("托盘菜单刷新失败：{error}");
                    return;
                }
                #[cfg(windows)]
                bind_project_clicks(&tray, &menu);
            }
            Err(error) => eprintln!("托盘菜单构建失败：{error}"),
        }
    }
}

/// Use a native submenu if the Windows tray cannot report project right clicks.
#[cfg(windows)]
fn bind_project_clicks(tray: &TrayIcon, menu: &tauri::menu::Menu<tauri::Wry>) {
    if let Err(error) = tray_windows::bind(tray, menu) {
        eprintln!("托盘右键不可用，使用单独启动子菜单：{error}");
        if let Ok(fallback) = build_tray_menu(tray.app_handle(), true) {
            let _ = tray.set_menu(Some(fallback));
        }
    }
}

/// Let the native tray open its menu only for buttons configured for the quick panel.
fn apply_tray_actions(app: &AppHandle, settings: &AppSettings) -> Result<(), String> {
    let tray = app.tray_by_id(TRAY_ID).ok_or("找不到系统托盘")?;
    let left = settings.tray_left_click == TrayAction::QuickPanel;
    let right = settings.tray_right_click == TrayAction::QuickPanel;
    tray.with_inner_tray_icon(move |icon| {
        icon.set_show_menu_on_left_click(left);
        icon.set_show_menu_on_right_click(right);
    })
    .map_err(|e| e.to_string())
}

/// Restore the main window when its assigned tray button is released.
fn handle_tray_click(tray: &TrayIcon, event: TrayIconEvent) {
    let TrayIconEvent::Click {
        button,
        button_state: MouseButtonState::Up,
        ..
    } = event
    else {
        return;
    };
    let app = tray.app_handle();
    let settings = get_settings(app.state()).unwrap_or_default();
    let action = match button {
        MouseButton::Left => settings.tray_left_click,
        MouseButton::Right => settings.tray_right_click,
        _ => return,
    };
    if action == TrayAction::MainPanel {
        show_main_window(app);
    }
}

/// Share the launch history, error reporting and refresh path between both tray actions.
fn launch_from_tray(app: &AppHandle, module_id: &str, standalone: bool) {
    if let Err(error) = launch_module(
        module_id.to_owned(),
        None,
        Some(standalone),
        app.clone(),
        app.state(),
    ) {
        show_main_window(app);
        let _ = app.emit_to("main", "project://launch-failed", (module_id, error));
    }
}

#[tauri::command]
fn quit_app(app: AppHandle) {
    app.exit(0);
}

#[tauri::command]
async fn git_statuses(paths: Vec<String>) -> Result<Vec<git::GitProjectStatus>, String> {
    // One blocking batch at a time, including requests from other windows.
    static GATE: std::sync::Mutex<()> = std::sync::Mutex::new(());
    tauri::async_runtime::spawn_blocking(move || {
        let _guard = GATE.lock().map_err(|_| "Git 查询锁不可用".to_string())?;
        Ok(git::query(paths))
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
fn open_project_terminal(module_id: String, state: State<AppState>) -> Result<(), String> {
    let path = with_db(&state, |db| {
        repository::list_projects(db)?
            .into_iter()
            .flat_map(|p| p.modules)
            .find(|m| m.id == module_id)
            .and_then(|m| m.path)
            .map(|p| p.path)
            .ok_or_else(|| "项目未配置当前平台路径".to_string())
    })?;
    services::open_project_terminal(&path)
}
/// Read launcher configuration without filesystem probing or status writes.
#[tauri::command]
async fn get_launcher_data(
    app: AppHandle,
) -> Result<(Dashboard, Vec<workspace::WorkGroup>), String> {
    workspace_read(app, |db| {
        Ok((
            Dashboard {
                projects: repository::list_projects(db)?,
                ide_definitions: repository::list_ide_definitions(db)?,
                ide_installations: repository::list_installations(db)?,
                settings: database::get_settings(db)?,
            },
            workspace::list_groups(db)?,
        ))
    })
    .await
}

/// Inspect a native file drop on the blocking pool.
#[tauri::command]
async fn inspect_dropped_target(path: String) -> Result<drop_project::DroppedTarget, String> {
    tauri::async_runtime::spawn_blocking(move || drop_project::inspect(&path))
        .await
        .map_err(|e| e.to_string())?
}

/// Save the confirmed drop and refresh the tray.
#[tauri::command]
async fn save_dropped_project(input: ModuleInput, app: AppHandle) -> Result<ProjectModule, String> {
    let result = workspace_read(app.clone(), move |db| drop_project::save(db, input)).await?;
    refresh_tray_menu(&app);
    Ok(result)
}

#[tauri::command]
fn get_dashboard(state: State<AppState>) -> Result<Dashboard, String> {
    with_db(&state, |db| {
        services::refresh_module_path_statuses(db)?;
        Ok(Dashboard {
            projects: repository::list_projects(db)?,
            ide_definitions: repository::list_ide_definitions(db)?,
            ide_installations: repository::list_installations(db)?,
            settings: database::get_settings(db)?,
        })
    })
}
#[tauri::command]
fn list_projects(state: State<AppState>) -> Result<Vec<Project>, String> {
    with_db(&state, |db| repository::list_projects(db))
}
#[tauri::command]
fn get_project(id: String, state: State<AppState>) -> Result<Option<Project>, String> {
    with_db(&state, |db| repository::get_project(db, &id))
}
#[tauri::command]
fn save_project(
    input: ProjectInput,
    app: AppHandle,
    state: State<AppState>,
) -> Result<Project, String> {
    let project = with_db(&state, |db| repository::save_project(db, input))?;
    refresh_tray_menu(&app);
    Ok(project)
}
#[tauri::command]
fn delete_project(id: String, app: AppHandle, state: State<AppState>) -> Result<(), String> {
    with_db(&state, |db| repository::delete_project(db, &id))?;
    refresh_tray_menu(&app);
    Ok(())
}
#[tauri::command]
fn save_module(
    input: ModuleInput,
    app: AppHandle,
    state: State<AppState>,
) -> Result<ProjectModule, String> {
    let module = with_db(&state, |db| repository::save_module(db, input))?;
    refresh_tray_menu(&app);
    Ok(module)
}
#[tauri::command]
fn reorder_modules(
    project_id: String,
    module_ids: Vec<String>,
    app: AppHandle,
    state: State<AppState>,
) -> Result<(), String> {
    with_db(&state, |db| {
        repository::reorder_modules(db, &project_id, &module_ids)
    })?;
    refresh_tray_menu(&app);
    Ok(())
}
#[tauri::command]
fn delete_module(id: String, app: AppHandle, state: State<AppState>) -> Result<(), String> {
    with_db(&state, |db| repository::delete_module(db, &id))?;
    refresh_tray_menu(&app);
    Ok(())
}
#[tauri::command]
fn list_ide_definitions(state: State<AppState>) -> Result<Vec<IdeDefinition>, String> {
    with_db(&state, |db| repository::list_ide_definitions(db))
}
#[tauri::command]
fn list_ide_installations(state: State<AppState>) -> Result<Vec<IdeInstallation>, String> {
    with_db(&state, |db| repository::list_installations(db))
}
#[tauri::command]
fn save_ide_definition(
    input: IdeDefinitionInput,
    state: State<AppState>,
) -> Result<IdeDefinition, String> {
    with_db(&state, |db| repository::save_ide_definition(db, input))
}
#[tauri::command]
fn delete_ide_definition(id: String, state: State<AppState>) -> Result<(), String> {
    with_db(&state, |db| repository::delete_ide_definition(db, &id))
}
#[tauri::command]
fn save_ide_installation(
    input: IdeInstallationInput,
    state: State<AppState>,
) -> Result<IdeInstallation, String> {
    with_db(&state, |db| repository::save_installation(db, input))
}
#[tauri::command]
fn detect_ides(state: State<AppState>) -> Result<Vec<IdeInstallation>, String> {
    with_db(&state, |db| services::detect_ides(db))
}
#[tauri::command]
fn get_settings(state: State<AppState>) -> Result<AppSettings, String> {
    with_db(&state, |db| database::get_settings(db))
}
#[tauri::command]
fn save_settings(
    settings: AppSettings,
    app: AppHandle,
    state: State<AppState>,
) -> Result<AppSettings, String> {
    with_db(&state, |db| database::put_settings(db, &settings))?;
    apply_tray_actions(&app, &settings)?;
    Ok(settings)
}
#[tauri::command]
fn set_global_shortcut(
    shortcut: String,
    app: AppHandle,
    state: State<AppState>,
) -> Result<AppSettings, String> {
    register_shortcut(&app, &shortcut)?;
    with_db(&state, |db| {
        let mut settings = database::get_settings(db)?;
        settings.global_shortcut = shortcut;
        database::put_settings(db, &settings)?;
        Ok(settings)
    })
}
#[tauri::command]
fn show_launcher_window(app: AppHandle) {
    show_launcher(&app);
}
#[tauri::command]
fn hide_launcher_window(window: WebviewWindow) -> Result<(), String> {
    window.hide().map_err(|e| e.to_string())
}
#[tauri::command]
fn launch_module(
    module_id: String,
    ide_id: Option<String>,
    standalone: Option<bool>,
    app: AppHandle,
    state: State<AppState>,
) -> Result<LaunchResult, String> {
    let result = with_db(&state, |db| {
        services::launch_module(db, &module_id, ide_id, standalone.unwrap_or(false))
    });
    if result.is_ok() {
        refresh_tray_menu(&app);
        if let Some(window) = app.get_webview_window("main") {
            let _ = window.emit(PROJECT_LAUNCHED_EVENT, ());
        }
    }
    result
}
#[tauri::command]
fn reveal_module_path(module_id: String, state: State<AppState>) -> Result<(), String> {
    with_db(&state, |db| services::reveal_module_path(db, &module_id))
}
#[tauri::command]
fn export_config(path: String, state: State<AppState>) -> Result<(), String> {
    with_db(&state, |db| services::write_export_file(db, &path))
}
#[tauri::command]
fn import_config(
    path: String,
    app: AppHandle,
    state: State<AppState>,
) -> Result<ImportResult, String> {
    let result = with_db(&state, |db| services::read_import_file(db, &path))?;
    apply_tray_actions(&app, &get_settings(state)?)?;
    refresh_tray_menu(&app);
    Ok(result)
}

/// Run filesystem checks away from the desktop event loop.
async fn workspace_read<T: Send + 'static>(
    app: AppHandle,
    operation: impl FnOnce(&mut rusqlite::Connection) -> Result<T, String> + Send + 'static,
) -> Result<T, String> {
    tauri::async_runtime::spawn_blocking(move || with_db(&app.state::<AppState>(), operation))
        .await
        .map_err(|e| e.to_string())?
}

/// Check all configured paths without changing them.
#[tauri::command]
async fn inspect_paths(
    project_id: Option<String>,
    app: AppHandle,
) -> Result<Vec<workspace::PathRow>, String> {
    workspace_read(app, move |db| {
        workspace::inspect_paths(db, project_id.as_deref())
    })
    .await
}
/// Preview a directory-prefix replacement.
#[tauri::command]
async fn prefix_paths(
    project_id: Option<String>,
    old_prefix: String,
    new_prefix: String,
    app: AppHandle,
) -> Result<Vec<workspace::PathRow>, String> {
    workspace_read(app, move |db| {
        workspace::prefix_paths(db, project_id.as_deref(), &old_prefix, &new_prefix)
    })
    .await
}
/// Check individually relocated paths before saving.
#[tauri::command]
async fn preview_paths(
    changes: Vec<workspace::PathChange>,
    app: AppHandle,
) -> Result<Vec<workspace::PathRow>, String> {
    workspace_read(app, move |db| workspace::preview_paths(db, &changes)).await
}
/// Commit selected repairs as one transaction and refresh all entry points.
#[tauri::command]
async fn apply_paths(changes: Vec<workspace::PathChange>, app: AppHandle) -> Result<(), String> {
    workspace_read(app.clone(), move |db| workspace::apply_paths(db, &changes)).await?;
    refresh_tray_menu(&app);
    let _ = app.emit(PROJECT_LAUNCHED_EVENT, ());
    Ok(())
}
/// Return saved work groups for management and search.
#[tauri::command]
fn list_work_groups(state: State<AppState>) -> Result<Vec<workspace::WorkGroup>, String> {
    with_db(&state, |db| workspace::list_groups(db))
}
/// Save a work group and update tray entries.
#[tauri::command]
fn save_work_group(
    group: workspace::WorkGroup,
    app: AppHandle,
    state: State<AppState>,
) -> Result<workspace::WorkGroup, String> {
    let saved = with_db(&state, |db| workspace::save_group(db, group))?;
    refresh_tray_menu(&app);
    let _ = app.emit("workspace://changed", ());
    Ok(saved)
}
/// Delete a work group without touching project files.
#[tauri::command]
fn delete_work_group(id: String, app: AppHandle, state: State<AppState>) -> Result<(), String> {
    with_db(&state, |db| {
        db.execute("DELETE FROM work_groups WHERE id=?1", [id])
            .map(|_| ())
            .map_err(|e| e.to_string())
    })?;
    refresh_tray_menu(&app);
    let _ = app.emit("workspace://changed", ());
    Ok(())
}
/// Check a group before the user submits its launch.
#[tauri::command]
async fn check_work_group(
    id: String,
    app: AppHandle,
) -> Result<Vec<workspace::ItemResult>, String> {
    workspace_read(app, move |db| workspace::check_group(db, &id)).await
}
/// Run a group in the background with cross-window duplicate suppression.
#[tauri::command]
async fn run_work_group(
    id: String,
    expected_items: Vec<workspace::GroupItem>,
    indices: Option<Vec<usize>>,
    skip_invalid: bool,
    app: AppHandle,
) -> Result<Vec<workspace::ItemResult>, String> {
    static RUNNING: std::sync::Mutex<Option<std::time::Instant>> = std::sync::Mutex::new(None);
    tauri::async_runtime::spawn_blocking(move || {
        let mut last = RUNNING
            .try_lock()
            .map_err(|_| "工作组合正在启动，请稍候".to_string())?;
        if last.is_some_and(|time| time.elapsed() < std::time::Duration::from_secs(2)) {
            return Err("刚刚已提交组合启动，请稍候重试".into());
        }
        let state = app.state::<AppState>();
        let result = with_db(&state, |db| {
            workspace::run_group_snapshot(db, &id, &expected_items, indices, skip_invalid)
        });
        if result.is_ok() {
            *last = Some(std::time::Instant::now());
        }
        refresh_tray_menu(&app);
        let _ = app.emit(PROJECT_LAUNCHED_EVENT, ());
        result
    })
    .await
    .map_err(|e| e.to_string())?
}
/// Open path maintenance from a failed quick launch.
#[tauri::command]
fn show_path_maintenance(project_id: String, app: AppHandle) -> Result<(), String> {
    show_main_window(&app);
    app.emit_to("main", "workspace://repair-path", project_id)
        .map_err(|e| e.to_string())
}
/// Bring the group preflight panel to the main window from tray or launcher.
#[tauri::command]
fn show_work_group(id: String, app: AppHandle) -> Result<(), String> {
    show_main_window(&app);
    app.emit_to("main", "workspace://open-group", id)
        .map_err(|e| e.to_string())
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        // Register this first so a second process hands off to the existing
        // process before any other plugin initializes.
        .plugin(tauri_plugin_single_instance::init(|app, args, _cwd| {
            if !args.iter().any(|arg| arg == AUTOSTART_ARG) {
                show_main_window(app);
            }
        }))
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_autostart::init(
            tauri_plugin_autostart::MacosLauncher::LaunchAgent,
            Some(vec![AUTOSTART_ARG]),
        ))
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_process::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(
            GlobalShortcutBuilder::new()
                .with_handler(|app, _shortcut, event| {
                    if event.state() == ShortcutState::Pressed {
                        show_launcher(app);
                    }
                })
                .build(),
        )
        .on_window_event(|window, event| {
            // Keep both persistent windows alive so shortcuts can show them again.
            if matches!(window.label(), "main" | "launcher") {
                if let WindowEvent::CloseRequested { api, .. } = event {
                    api.prevent_close();
                    let _ = window.hide();
                }
            }
        })
        .on_menu_event(|app, event| {
            let id = event.id().as_ref();
            if id == TRAY_OPEN_MAIN {
                show_main_window(app);
            } else if id == TRAY_QUIT {
                app.exit(0);
            } else if let Some(group_id) = id.strip_prefix("tray-group-") {
                let _ = show_work_group(group_id.to_string(), app.clone());
            } else if let Some(module_id) = id.strip_prefix(TRAY_SINGLE_PREFIX) {
                launch_from_tray(app, module_id, true);
            } else if let Some(module_id) = id
                .strip_prefix(TRAY_RECENT_PREFIX)
                .or_else(|| id.strip_prefix(TRAY_PROJECT_PREFIX))
            {
                launch_from_tray(app, module_id, false);
            }
        })
        .setup(|app| {
            let state = AppState::open(app.handle()).map_err(std::io::Error::other)?;
            let settings = {
                let db = state
                    .db
                    .lock()
                    .map_err(|_| std::io::Error::other("数据库锁被占用"))?;
                if let Err(error) = services::detect_ides(&db) {
                    eprintln!("IDE 自动检测失败：{error}");
                }
                if let Err(error) = services::refresh_module_path_statuses(&db) {
                    eprintln!("项目路径状态刷新失败：{error}");
                }
                database::get_settings(&db).map_err(std::io::Error::other)?
            };
            app.manage(state);
            let tray_menu =
                build_tray_menu(app.handle(), !cfg!(windows)).map_err(std::io::Error::other)?;
            let mut tray = TrayIconBuilder::with_id(TRAY_ID)
                .menu(&tray_menu)
                .tooltip("Project Hub")
                .on_tray_icon_event(handle_tray_click);
            if let Some(icon) = app.default_window_icon().cloned() {
                tray = tray.icon(icon);
            }
            let _tray = tray.build(app).map_err(std::io::Error::other)?;
            #[cfg(windows)]
            bind_project_clicks(&_tray, &tray_menu);
            apply_tray_actions(app.handle(), &settings).map_err(std::io::Error::other)?;
            if let Err(error) = register_shortcut(app.handle(), &settings.global_shortcut) {
                eprintln!("{error}");
            }
            let autostart = app.autolaunch();
            if matches!(autostart.is_enabled(), Ok(true)) {
                if let Err(error) = autostart.enable() {
                    eprintln!("更新开机自启参数失败：{error}");
                }
            }
            if !std::env::args().any(|arg| arg == AUTOSTART_ARG) {
                show_main_window(app.handle());
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            show_path_maintenance,
            inspect_paths,
            prefix_paths,
            preview_paths,
            apply_paths,
            list_work_groups,
            save_work_group,
            delete_work_group,
            check_work_group,
            run_work_group,
            show_work_group,
            get_launcher_data,
            inspect_dropped_target,
            save_dropped_project,
            get_dashboard,
            list_projects,
            get_project,
            save_project,
            delete_project,
            save_module,
            reorder_modules,
            delete_module,
            list_ide_definitions,
            list_ide_installations,
            save_ide_definition,
            delete_ide_definition,
            save_ide_installation,
            detect_ides,
            get_settings,
            save_settings,
            set_global_shortcut,
            show_launcher_window,
            hide_launcher_window,
            quit_app,
            launch_module,
            reveal_module_path,
            git_statuses,
            open_project_terminal,
            export_config,
            import_config
        ])
        .run(tauri::generate_context!())
        .expect("启动本地项目管理器失败");
}
