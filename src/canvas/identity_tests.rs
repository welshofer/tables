use super::persistence_tests::Workspace;
use super::*;
use serde_json::Value;
use std::{collections::HashSet, fs};
use uuid::Uuid;

fn read(file: &Workspace) -> Value {
    serde_json::from_slice(&fs::read(file.path()).unwrap()).unwrap()
}

fn with_deleted_copy(file: &Workspace) -> Value {
    let mut w = file.open();
    w.menu("project-0", "duplicate");
    w.menu("project-1", "delete");
    w.rt.frame(1.0);
    w.wait_save();
    read(file)
}

// In storage order, each canvas followed by its tables, then Recently Deleted.
fn identities(data: &Value) -> Vec<Uuid> {
    let mut ids = Vec::new();
    for key in ["projects", "deleted"] {
        for p in data[key].as_array().unwrap() {
            assert!(p["google"].is_null());
            for entry in std::iter::once(p).chain(p["tables"].as_array().unwrap()) {
                let id = Uuid::parse_str(entry["id"].as_str().unwrap()).unwrap();
                assert!(!id.is_nil());
                ids.push(id);
            }
        }
    }
    assert_eq!(ids.iter().collect::<HashSet<_>>().len(), ids.len());
    ids
}

#[test]
fn legacy_workspaces_get_permanent_ids_even_without_an_edit() {
    let file = Workspace::new();
    let mut legacy = with_deleted_copy(&file);
    for key in ["projects", "deleted"] {
        let p = &mut legacy[key][0];
        p.as_object_mut().unwrap().remove("id");
        for table in p["tables"].as_array_mut().unwrap() {
            table.as_object_mut().unwrap().remove("id");
        }
    }
    for version in 1..=3 {
        legacy["version"] = version.into();
        let before = legacy.to_string();
        fs::write(file.path(), &before).unwrap();
        file.open().rt.frame(1.0);
        let migrated = read(&file);
        assert_eq!(migrated["version"], persistence::VERSION);
        let backup = file.path().with_extension(format!("v{version}.json"));
        assert_eq!(fs::read_to_string(&backup).unwrap(), before);
        let ids = identities(&migrated);
        assert_eq!(ids.len(), 6);

        let mut w = file.open();
        w.menu("deleted-project-0", "recover");
        assert_eq!(w.rt.state.project().tables[1].sheet.input(B2), TOTAL);
        w.rt.frame(1.0);
        w.wait_save();
        let restored = read(&file);
        assert_eq!(restored["projects"].as_array().unwrap().len(), 2);
        assert_eq!(identities(&restored), ids);
        assert_eq!(fs::read_to_string(backup).unwrap(), before);
    }
}

#[test]
fn a_version_4_library_is_kept_and_nothing_but_the_version_changes() {
    let file = Workspace::new();
    let mut before = with_deleted_copy(&file);
    before["version"] = 4.into();
    fs::write(file.path(), before.to_string()).unwrap();
    file.open().rt.frame(1.0);
    let backup = file.path().with_extension("v4.json");
    assert_eq!(fs::read_to_string(backup).unwrap(), before.to_string());
    before["version"] = persistence::VERSION.into();
    assert_eq!(read(&file), before);
}

#[test]
fn charts_of_an_older_library_get_ids_without_a_repair_message() {
    let file = Workspace::new();
    let mut w = file.open();
    w.choose("add-chart");
    w.rt.frame(1.0);
    w.wait_save();
    drop(w);
    let mut old = read(&file);
    let chart = old["projects"][0]["charts"][0].as_object_mut().unwrap();
    assert!(chart.remove("id").is_some());
    old["version"] = 6.into();
    fs::write(file.path(), old.to_string()).unwrap();
    let mut w = file.open();
    assert!(w.rt.state.said.is_none() && w.rt.take_announcements().is_empty());
    // On disk before anything else happens, so an agent never sees an ID that a crash could lose.
    let id = w.rt.state.project().charts[0].id;
    let upgraded = read(&file);
    assert_eq!(upgraded["version"], persistence::VERSION);
    assert_eq!(upgraded["projects"][0]["charts"][0]["id"], id.to_string());
    let kept = file.path().with_extension("v6.json");
    assert_eq!(fs::read_to_string(kept).unwrap(), old.to_string());
    assert!(
        fs::read_dir(file.path().parent().unwrap())
            .unwrap()
            .all(|f| !f
                .unwrap()
                .file_name()
                .to_string_lossy()
                .contains("recovered"))
    );

    drop(w);

    // Later versions always saved them, and no version saved one twice.
    let mut lost = old.clone();
    lost["version"] = 13.into();
    super::persistence_tests::repaired(&file, lost, "chart identities");
    let p = old["projects"][0].as_object_mut().unwrap();
    p.remove("stacking");
    let charts = p["charts"].as_array_mut().unwrap();
    charts[0]["id"] = id.to_string().into();
    charts.push(charts[0].clone());
    super::persistence_tests::repaired(&file, old, "chart identities");
}

#[test]
fn migration_preserves_an_existing_backup_and_retries_a_failed_write() {
    let file = Workspace::new();
    let mut legacy = with_deleted_copy(&file);
    legacy["version"] = 3.into();
    let before = legacy.to_string();
    fs::write(file.path(), &before).unwrap();
    let backup = file.path().with_extension("v3.json");
    fs::write(&backup, "previous backup").unwrap();
    let temp = file
        .path()
        .with_extension(format!("{}.tmp", std::process::id()));
    fs::create_dir(&temp).unwrap();
    let mut w = file.open();
    let id = w.rt.state.project().id;
    w.rt.frame(1.0);
    w.wait_save();
    assert!(w.rt.state.save_status().2);
    assert_eq!(fs::read_to_string(file.path()).unwrap(), before);
    fs::remove_dir(temp).unwrap();
    w.rt.frame(4.0);
    drop(w);
    assert_eq!(file.open().rt.state.project().id, id);
    assert_eq!(fs::read_to_string(backup).unwrap(), "previous backup");
    assert!(
        fs::read_dir(file.path().parent().unwrap())
            .unwrap()
            .any(|entry| {
                let path = entry.unwrap().path();
                path.file_name()
                    .unwrap()
                    .to_string_lossy()
                    .starts_with("canvases.v3-")
                    && fs::read_to_string(path).unwrap() == before
            })
    );
}

#[test]
fn renaming_and_raising_keep_ids_while_new_tables_and_copies_get_fresh_ones() {
    let file = Workspace::new();
    let mut w = file.open();
    w.rt.frame(1.0);
    w.wait_save();
    let original = identities(&read(&file));
    w.rt.click("rename-canvas");
    w.keys("Forecast\n");
    w.rt.click("table-0-rename");
    w.keys("Sales\n");
    w.rt.click("add-table");
    w.rt.frame(FRAME);
    w.menu("project-0", "duplicate");
    w.rt.frame(1.0);
    w.wait_save();
    let data = read(&file);
    let p = &data["projects"][0];
    assert_eq!(p["name"], "Forecast");
    assert_eq!(p["tables"][0]["name"], "Sales");
    assert_eq!(p["order"], serde_json::json!([1, 0, 2]));
    let ids = identities(&data);
    assert_eq!(ids.len(), 8);
    assert_eq!(ids[..3], original);
}

#[test]
fn library_recovery_replaces_invalid_or_reused_ids_without_losing_canvases() {
    let file = Workspace::new();
    let good = with_deleted_copy(&file);
    let repair = |data: Value| {
        let w = super::persistence_tests::repaired(&file, data, "identities");
        identities(&read(&file));
        assert_eq!(w.rt.state.projects.len(), 1);
        assert_eq!(w.rt.state.deleted[0].tables[1].sheet.input(B2), TOTAL);
    };
    for path in ["/projects/0", "/deleted/0/tables/0"] {
        let mut data = good.clone();
        let obj = data.pointer_mut(path).unwrap().as_object_mut().unwrap();
        obj.remove("id");
        repair(data.clone());
        for id in [
            Value::from("bad-id"),
            Value::from(Uuid::nil().to_string()),
            good["deleted"][0]["id"].clone(),
            good["projects"][0]["tables"][1]["id"].clone(),
        ] {
            data.pointer_mut(path).unwrap()["id"] = id;
            repair(data.clone());
        }
    }
}
