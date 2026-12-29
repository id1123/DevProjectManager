//! Resolve native tray right-click notifications without altering normal menu commands.
use std::{cell::RefCell, collections::HashMap};
use tauri::{
    menu::{ContextMenu, Menu},
    tray::TrayIcon,
    Wry,
};
use windows_sys::Win32::{
    Foundation::{HWND, LPARAM, LRESULT, WPARAM},
    UI::{
        Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass},
        WindowsAndMessaging::{EndMenu, GetSubMenu, WM_MENURBUTTONUP, WM_NCDESTROY},
    },
};

type Targets = HashMap<(isize, usize), String>;

struct MenuHandler {
    targets: Targets,
    launch: Box<dyn Fn(String)>,
}

// The app owns one tray icon. Installation and native callbacks run on its UI thread.
thread_local! {
    static HANDLER: RefCell<Option<MenuHandler>> = const { RefCell::new(None) };
}

/// Rebuild the handle/index lookup for the newly installed native menu.
pub fn bind(tray: &TrayIcon, menu: &Menu<Wry>) -> Result<(), String> {
    let root = menu.hpopupmenu().map_err(|e| e.to_string())?;
    let mut targets = Targets::new();
    for (index, item) in menu.items().map_err(|e| e.to_string())?.iter().enumerate() {
        if let Some(id) = item.id().as_ref().strip_prefix(super::TRAY_RECENT_PREFIX) {
            targets.insert((root, index), id.to_owned());
        } else if let Some(submenu) = item.as_submenu() {
            // The attached submenu's handle differs from its standalone popup handle.
            let handle = unsafe { GetSubMenu(root as _, index as i32) };
            if handle.is_null() {
                return Err("无法读取托盘子菜单".into());
            }
            for (position, child) in submenu
                .items()
                .map_err(|e| e.to_string())?
                .iter()
                .enumerate()
            {
                if let Some(id) = child.id().as_ref().strip_prefix(super::TRAY_PROJECT_PREFIX) {
                    targets.insert((handle as isize, position), id.to_owned());
                }
            }
        }
    }
    let app = tray.app_handle().clone();
    tray.with_inner_tray_icon(move |icon| {
        let handler = MenuHandler {
            targets,
            launch: Box::new(move |id| {
                let app = app.clone();
                // Leave the menu loop before launching and rebuilding the recent items.
                tauri::async_runtime::spawn_blocking(move || {
                    super::launch_from_tray(&app, &id, true)
                });
            }),
        };
        // The tray owns this HWND and keeps it alive throughout the call.
        unsafe { install(icon.window_handle(), handler) }
    })
    .map_err(|e| e.to_string())?
}

/// Install or update our subclass on the owning thread of the tray window.
unsafe fn install(hwnd: HWND, handler: MenuHandler) -> Result<(), String> {
    if SetWindowSubclass(hwnd, Some(tray_proc), 1, 0) == 0 {
        return Err("无法注册托盘菜单右键事件".into());
    }
    HANDLER.with(|slot| slot.replace(Some(handler)));
    Ok(())
}

/// Only consume right clicks over a project. All other messages stay with the native menu.
unsafe extern "system" fn tray_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    subclass: usize,
    _: usize,
) -> LRESULT {
    if msg == WM_MENURBUTTONUP {
        let handled = HANDLER.with(|slot| {
            let handler = slot.borrow();
            let Some(handler) = handler.as_ref() else {
                return false;
            };
            let Some(id) = handler.targets.get(&(lparam, wparam)) else {
                return false;
            };
            EndMenu();
            (handler.launch)(id.clone());
            true
        });
        if handled {
            return 0;
        }
    } else if msg == WM_NCDESTROY {
        RemoveWindowSubclass(hwnd, Some(tray_proc), subclass);
        HANDLER.with(|slot| slot.take());
    }
    DefSubclassProc(hwnd, msg, wparam, lparam)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{ptr::null_mut, rc::Rc};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DestroyWindow, SendMessageW, HWND_MESSAGE,
    };

    #[test]
    fn right_click_resolves_only_project_positions_and_replaces_stale_entries() {
        let launches = Rc::new(RefCell::new(Vec::new()));
        let handler = |targets| {
            let launches = launches.clone();
            MenuHandler {
                targets,
                launch: Box::new(move |id| launches.borrow_mut().push(id)),
            }
        };
        // A message-only window exercises the actual subclass without touching the user's tray.
        unsafe {
            let hwnd = CreateWindowExW(
                0,
                windows_sys::w!("STATIC"),
                null_mut(),
                0,
                0,
                0,
                0,
                0,
                HWND_MESSAGE,
                null_mut(),
                null_mut(),
                null_mut(),
            );
            assert!(!hwnd.is_null());
            install(
                hwnd,
                handler(Targets::from([
                    ((10, 2), "recent".into()),
                    ((20, 2), "nested".into()),
                ])),
            )
            .unwrap();
            SendMessageW(hwnd, WM_MENURBUTTONUP, 2, 10);
            SendMessageW(hwnd, WM_MENURBUTTONUP, 2, 20);
            SendMessageW(hwnd, WM_MENURBUTTONUP, 0, 20);
            install(hwnd, handler(Targets::from([((30, 2), "new".into())]))).unwrap();
            SendMessageW(hwnd, WM_MENURBUTTONUP, 2, 20);
            SendMessageW(hwnd, WM_MENURBUTTONUP, 2, 30);
            DestroyWindow(hwnd);
        }
        assert_eq!(*launches.borrow(), ["recent", "nested", "new"]);
        assert!(HANDLER.with(|slot| slot.borrow().is_none()));
    }
}
