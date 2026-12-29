//! Validate dropped local targets before creating project configuration.
use crate::{
    database::platform,
    models::{ModuleInput, ProjectModule},
    repository,
};
use rusqlite::Connection;
use serde::Serialize;
use std::path::Path;

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DroppedTarget {
    pub path: String,
    pub path_kind: String,
    pub name: String,
    pub module_type: String,
}

/// Accept an existing directory or solution file without scanning its contents.
pub fn inspect(path: &str) -> Result<DroppedTarget, String> {
    let target = Path::new(path);
    if !target.is_absolute() {
        return Err("请拖入本机文件夹或 .sln / .slnx 文件".into());
    }
    let metadata = target
        .metadata()
        .map_err(|e| format!("无法访问拖入的路径：{e}"))?;
    let solution = metadata.is_file()
        && target
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("sln") || e.eq_ignore_ascii_case("slnx"));
    if !metadata.is_dir() && !solution {
        return Err("仅支持拖入文件夹或 .sln / .slnx 文件".into());
    }
    let name = if solution {
        target.file_stem()
    } else {
        target.file_name()
    }
    .map(|x| x.to_string_lossy().to_string())
    .unwrap_or_else(|| path.to_string());
    Ok(DroppedTarget {
        path: path.into(),
        path_kind: if solution { "file" } else { "directory" }.into(),
        name,
        module_type: if solution { "api" } else { "other" }.into(),
    })
}

/// Compare existing targets, resolving aliases where possible.
fn path_key(path: &str) -> String {
    let resolved = std::fs::canonicalize(path)
        .unwrap_or_else(|_| path.into())
        .to_string_lossy()
        .to_string();
    if cfg!(windows) {
        resolved
            .replace('/', "\\")
            .trim_end_matches('\\')
            .to_lowercase()
    } else {
        resolved.trim_end_matches('/').into()
    }
}

/// Create a dropped project only after revalidation and same-business-project duplicate checks.
pub fn save(db: &mut Connection, input: ModuleInput) -> Result<ProjectModule, String> {
    if input.id.is_some() {
        return Err("拖入添加不能覆盖已有项目".into());
    }
    let path = input.path.as_ref().ok_or("未指定项目路径")?;
    let target = inspect(&path.path)?;
    if target.path_kind != path.path_kind {
        return Err("目标类型已变化，请重新拖入".into());
    }
    let key = path_key(&path.path);
    let mut query = db.prepare("SELECT mp.path FROM module_paths mp JOIN project_modules m ON m.id=mp.module_id WHERE m.project_id=?1 AND mp.platform=?2").map_err(|e|e.to_string())?;
    let paths = query
        .query_map(rusqlite::params![input.project_id, platform()], |r| {
            r.get::<_, String>(0)
        })
        .map_err(|e| e.to_string())?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string())?;
    drop(query);
    if paths.iter().any(|p| path_key(p) == key) {
        return Err("该路径已添加到此业务项目，无需重复添加".into());
    }
    repository::save_module(db, input)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn accepts_directories_and_solution_files_but_rejects_other_files() {
        let root = std::env::temp_dir().join(crate::database::new_id());
        std::fs::create_dir(&root).unwrap();
        let file = root.join("readme.txt");
        std::fs::write(&file, "").unwrap();
        assert_eq!(
            inspect(root.to_str().unwrap()).unwrap().path_kind,
            "directory"
        );
        for extension in ["sln", "SLN", "slnx", "SLNX"] {
            let solution = root.join(format!("中文 项目.{extension}"));
            std::fs::write(&solution, "").unwrap();
            let result = inspect(solution.to_str().unwrap()).unwrap();
            assert_eq!(result.path_kind, "file");
            assert_eq!(result.name, "中文 项目");
            assert_eq!(result.module_type, "api");
            std::fs::remove_file(solution).unwrap();
        }
        assert!(inspect(file.to_str().unwrap()).is_err());
        assert!(inspect(root.join("missing").to_str().unwrap()).is_err());
        assert!(inspect("relative").is_err());
        std::fs::remove_file(file).unwrap();
        std::fs::remove_dir(root).unwrap();
    }
    #[test]
    fn drop_save_rejects_duplicate_and_overwrite_without_changing_existing_project() {
        let mut db = Connection::open_in_memory().unwrap();
        crate::database::migrate(&db).unwrap();
        db.execute(
            "INSERT INTO projects(id,name,created_at,updated_at) VALUES('p','test',0,0)",
            [],
        )
        .unwrap();
        let target = std::env::temp_dir().join(format!("{}.slnx", crate::database::new_id()));
        std::fs::write(&target, "<Solution />").unwrap();
        let mut input = ModuleInput {
            id: None,
            project_id: "p".into(),
            name: "test".into(),
            module_type: "api".into(),
            description: None,
            tags: vec![],
            is_favorite: false,
            sort_order: 0,
            path: Some(crate::models::PathInput {
                path: target.to_string_lossy().into_owned(),
                path_kind: "file".into(),
            }),
            ide_id: None,
            argument_template: vec![],
            linked_module_ids: vec![],
        };
        let saved = save(&mut db, input.clone()).unwrap();
        assert!(save(&mut db, input.clone()).unwrap_err().contains("重复"));
        input.id = Some(saved.id);
        assert!(save(&mut db, input).unwrap_err().contains("覆盖"));
        assert_eq!(repository::list_projects(&db).unwrap()[0].modules.len(), 1);
        std::fs::remove_file(target).unwrap();
    }
}
