use std::fs;
use std::process::Command;

use branchloom_core::application::{ApplicationService, BusinessResource as Resource};
use branchloom_core::core::project::NewProject;
use branchloom_core::data_location::database_path;
use serde_json::json;
use serde_json::Value;
use tempfile::tempdir;

fn run(arguments: &[&str]) -> (i32, Value, String) {
    let output = Command::new(env!("CARGO_BIN_EXE_branchloom-cli"))
        .args(arguments)
        .output()
        .expect("run Branchloom CLI");
    (
        output.status.code().unwrap_or(-1),
        serde_json::from_slice(&output.stdout).expect("parse JSON envelope"),
        String::from_utf8(output.stderr).expect("decode stderr"),
    )
}

fn run_with_home(arguments: &[&str], home: &std::path::Path) -> (i32, Value, String) {
    let output = Command::new(env!("CARGO_BIN_EXE_branchloom-cli"))
        .args(arguments)
        .env("HOME", home)
        .env_remove("BRANCHLOOM_DATA_DIR")
        .env_remove("BRANCHLOOM_PROFILE")
        .env_remove("XDG_DATA_HOME")
        .output()
        .expect("run Branchloom CLI");
    (
        output.status.code().unwrap_or(-1),
        serde_json::from_slice(&output.stdout).expect("parse JSON envelope"),
        String::from_utf8(output.stderr).expect("decode stderr"),
    )
}

#[test]
fn doctor_is_read_only_for_a_missing_directory() {
    let parent = tempdir().expect("create temporary parent");
    let data_dir = parent.path().join("missing");
    let (status, envelope, stderr) = run(&[
        "doctor",
        "--data-dir",
        data_dir.to_str().expect("UTF-8 path"),
        "--output",
        "json",
    ]);

    assert_eq!(status, 0);
    assert!(stderr.is_empty());
    assert_eq!(envelope["ok"], true);
    assert_eq!(envelope["data"]["runtime"], "rust");
    assert!(envelope["data"]["capabilities"]
        .as_array()
        .expect("capabilities")
        .contains(&json!("batch.person-relationship-atomic")));
    assert_eq!(envelope["data"]["dataDirectory"]["exists"], false);
    assert!(!data_dir.exists());
}

#[test]
fn default_data_directory_matches_the_desktop_application_identifier() {
    let home = tempdir().expect("create temporary home");
    let (status, envelope, stderr) = run_with_home(&["doctor", "--output", "json"], home.path());

    assert_eq!(status, 0);
    assert!(stderr.is_empty());
    let path = envelope["data"]["dataDirectory"]["path"]
        .as_str()
        .expect("data directory path");
    assert!(path.ends_with("app.branchloom.desktop"));
    assert!(!std::path::Path::new(path).exists());
}

#[test]
fn project_write_previews_then_applies_the_same_target() {
    let data_dir = tempdir().expect("create CLI data directory");
    let path = data_dir.path().to_str().expect("UTF-8 path");
    let (_, preview, _) = run(&[
        "project",
        "create",
        "--data-dir",
        path,
        "--name",
        "CLI fixture",
        "--output",
        "json",
    ]);
    assert_eq!(preview["data"]["status"], "preview");
    let etag = preview["data"]["etag"]
        .as_str()
        .expect("preview etag")
        .to_owned();
    let target = preview["data"]["target"]["id"]
        .as_str()
        .expect("preview target")
        .to_owned();

    let (status, applied, stderr) = run(&[
        "project",
        "create",
        "--data-dir",
        path,
        "--name",
        "CLI fixture",
        "--apply",
        "--if-match",
        &etag,
        "--output",
        "json",
    ]);
    assert_eq!(status, 0);
    assert!(stderr.is_empty());
    assert_eq!(applied["data"]["status"], "applied");
    assert_eq!(applied["data"]["target"]["id"], target);

    let (status, listed, stderr) = run(&[
        "project",
        "list",
        "--data-dir",
        path,
        "--fields",
        "id,name",
        "--output",
        "json",
    ]);
    assert_eq!(status, 0);
    assert!(stderr.is_empty());
    assert_eq!(listed["data"][0]["name"], "CLI fixture");
    assert_eq!(
        listed["data"][0].as_object().expect("project object").len(),
        2
    );
}

#[test]
fn project_snapshot_previews_then_persists_a_restorable_payload() {
    let data_dir = tempdir().expect("create CLI data directory");
    let path = data_dir.path().to_str().expect("UTF-8 path");
    let (_, project_preview, _) = run(&[
        "project",
        "create",
        "--data-dir",
        path,
        "--name",
        "Snapshot fixture",
        "--output",
        "json",
    ]);
    let project_etag = project_preview["data"]["etag"]
        .as_str()
        .expect("project etag");
    let (_, project, _) = run(&[
        "project",
        "create",
        "--data-dir",
        path,
        "--name",
        "Snapshot fixture",
        "--apply",
        "--if-match",
        project_etag,
        "--output",
        "json",
    ]);
    let project_id = project["data"]["target"]["id"]
        .as_str()
        .expect("project id");

    let (status, preview, stderr) = run(&[
        "project",
        "snapshot",
        "--data-dir",
        path,
        "--id",
        project_id,
        "--note",
        "校对前",
        "--output",
        "json",
    ]);
    assert_eq!(status, 0);
    assert!(stderr.is_empty());
    assert_eq!(preview["data"]["status"], "preview");
    assert_eq!(preview["data"]["operation"], "project.snapshot");
    let snapshot_etag = preview["data"]["etag"].as_str().expect("snapshot etag");

    let (status, applied, stderr) = run(&[
        "project",
        "snapshot",
        "--data-dir",
        path,
        "--id",
        project_id,
        "--note",
        "校对前",
        "--apply",
        "--if-match",
        snapshot_etag,
        "--output",
        "json",
    ]);
    assert_eq!(status, 0);
    assert!(stderr.is_empty());
    assert_eq!(applied["data"]["record"]["note"], "校对前");
    assert_eq!(applied["data"]["record"]["reason"], "manual");
    let snapshot_id = applied["data"]["record"]["id"]
        .as_str()
        .expect("snapshot id");

    let service = ApplicationService::open(database_path(data_dir.path())).expect("open core");
    let normalized = service
        .load_state()
        .expect("load state")
        .expect("initialized state");
    let state: Value = serde_json::from_str(&normalized.state_json).expect("parse state");
    let payloads: Value =
        serde_json::from_str(&normalized.snapshot_payloads_json).expect("parse payloads");
    assert!(state["snapshots"]
        .as_array()
        .expect("snapshots")
        .iter()
        .any(|snapshot| snapshot["id"] == snapshot_id));
    assert_eq!(payloads[snapshot_id]["projects"][0]["id"], project_id);
}

#[test]
fn entity_writes_are_visible_through_the_shared_rust_core() {
    let data_dir = tempdir().expect("create CLI data directory");
    let path = data_dir.path().to_str().expect("UTF-8 path");
    let (_, project_preview, _) = run(&[
        "project",
        "create",
        "--data-dir",
        path,
        "--name",
        "Shared",
        "--output",
        "json",
    ]);
    let project_etag = project_preview["data"]["etag"]
        .as_str()
        .expect("project etag");
    let (_, project, _) = run(&[
        "project",
        "create",
        "--data-dir",
        path,
        "--name",
        "Shared",
        "--apply",
        "--if-match",
        project_etag,
        "--output",
        "json",
    ]);
    let project_id = project["data"]["target"]["id"]
        .as_str()
        .expect("project id");
    let input_path = data_dir.path().join("person.json");
    std::fs::write(
        &input_path,
        r#"{"names":[{"value":"Alex","type":"personal","primary":true}],"sex":"unknown","status":"unknown"}"#,
    )
    .expect("write input");
    let (_, preview, _) = run(&[
        "person",
        "create",
        "--data-dir",
        path,
        "--project",
        project_id,
        "--input",
        input_path.to_str().expect("input path"),
        "--output",
        "json",
    ]);
    let etag = preview["data"]["etag"].as_str().expect("person etag");
    let (status, applied, stderr) = run(&[
        "person",
        "create",
        "--data-dir",
        path,
        "--project",
        project_id,
        "--input",
        input_path.to_str().expect("input path"),
        "--apply",
        "--if-match",
        etag,
        "--output",
        "json",
    ]);
    assert_eq!(status, 0);
    assert!(stderr.is_empty());
    assert_eq!(applied["data"]["record"]["names"][0]["value"], "Alex");
    assert!(applied["data"]["changeSetId"].as_str().is_some());
    assert!(preview["data"]["patch"]
        .as_array()
        .expect("preview patch")
        .iter()
        .any(|entry| entry["path"] == "/names"));

    let (_, listed, _) = run(&[
        "person",
        "list",
        "--data-dir",
        path,
        "--project",
        project_id,
        "--output",
        "json",
    ]);
    assert_eq!(listed["data"].as_array().expect("people array").len(), 1);

    let (status, deletion, stderr) = run(&[
        "project",
        "delete",
        "--data-dir",
        path,
        "--id",
        project_id,
        "--output",
        "json",
    ]);
    assert_eq!(status, 0);
    assert!(stderr.is_empty());
    assert!(deletion["data"]["cascade"]
        .as_array()
        .expect("project deletion cascade")
        .iter()
        .any(|entry| entry["resource"] == "people" && entry["count"] == 1));
}

#[test]
fn project_delete_rejects_a_preview_created_before_dependent_data_changed() {
    let data_dir = tempdir().expect("create CLI data directory");
    let path = data_dir.path().to_str().expect("UTF-8 path");
    let database = database_path(data_dir.path());
    let mut service = ApplicationService::open(&database).expect("open core");
    service
        .create_project_with_id(
            "project-test".to_owned(),
            NewProject {
                name: "Test".to_owned(),
                description: String::new(),
            },
        )
        .expect("create project");
    drop(service);

    let (_, preview, _) = run(&[
        "project",
        "delete",
        "--data-dir",
        path,
        "--id",
        "project-test",
        "--output",
        "json",
    ]);
    let etag = preview["data"]["etag"].as_str().expect("delete etag");
    let confirmation = preview["data"]["destructiveConfirmation"]
        .as_str()
        .expect("confirmation token");

    let mut service = ApplicationService::open(&database).expect("reopen core");
    service
        .put_record(
            Resource::Person,
            "person-added-later",
            "project-test",
            &json!({
                "id": "person-added-later",
                "projectId": "project-test",
                "names": [{ "value": "Later", "type": "personal", "primary": true }],
                "sex": "unknown",
                "status": "unknown",
                "biography": "",
                "notes": ""
            }),
        )
        .expect("add dependent data after preview");
    drop(service);

    let (status, envelope, _) = run(&[
        "project",
        "delete",
        "--data-dir",
        path,
        "--id",
        "project-test",
        "--apply",
        "--if-match",
        etag,
        "--confirm-destructive",
        confirmation,
        "--output",
        "json",
    ]);
    assert_eq!(status, 4);
    assert_eq!(envelope["error"]["code"], "STALE_PREVIEW");
    let service = ApplicationService::open(&database).expect("verify core");
    assert!(service.get_project("project-test").is_ok());
    assert!(service
        .get_record(Resource::Person, "person-added-later")
        .expect("read later person")
        .is_some());
}

#[test]
fn person_describe_publishes_scope_and_write_schema() {
    let (status, envelope, stderr) = run(&["person", "describe", "--output", "json"]);
    assert_eq!(status, 0);
    assert!(stderr.is_empty());
    assert_eq!(envelope["contractVersion"], 3);
    assert_eq!(
        envelope["data"]["scope"]["project"]["allowedWithInput"],
        true
    );
    assert_eq!(
        envelope["data"]["writeSchemas"]["create"]["properties"]["names"]["items"]
            ["additionalProperties"],
        false
    );
    let name_properties =
        &envelope["data"]["writeSchemas"]["create"]["properties"]["names"]["items"]["properties"];
    assert!(name_properties.get("language").is_none());
    assert!(name_properties.get("script").is_none());
}

#[test]
fn place_coordinates_follow_preview_apply_and_shared_validation() {
    let data_dir = tempdir().expect("temporary CLI data directory");
    let path = data_dir.path().to_str().expect("data path");
    let mut service = ApplicationService::open(database_path(data_dir.path())).expect("open core");
    service
        .create_project_with_id(
            "project-gps".to_owned(),
            NewProject {
                name: "GPS test".to_owned(),
                description: String::new(),
            },
        )
        .expect("create project");
    let revision = service.data_revision().expect("revision");
    drop(service);
    let input = data_dir.path().join("place.json");
    let input_path = input.to_str().expect("input path");
    for coordinates in [
        json!({ "latitude": 26 }),
        json!({ "latitude": 91, "longitude": 119 }),
        json!({ "latitude": 26, "longitude": "119" }),
    ] {
        fs::write(
            &input,
            json!({
                "name": "Test place", "aliases": [], "notes": "", "coordinates": coordinates
            })
            .to_string(),
        )
        .expect("write invalid coordinates");
        let (status, envelope, _) = run(&[
            "place",
            "create",
            "--data-dir",
            path,
            "--project",
            "project-gps",
            "--input",
            input_path,
            "--output",
            "json",
        ]);
        assert_ne!(status, 0);
        assert_eq!(envelope["error"]["code"], "VALIDATION_ERROR");
    }
    let service =
        ApplicationService::open(database_path(data_dir.path())).expect("verify no writes");
    assert_eq!(service.data_revision().expect("revision"), revision);
    assert!(service
        .list_records(Resource::Place, "project-gps")
        .expect("places")
        .is_empty());
    drop(service);

    let coordinates = json!({ "latitude": 26.0745, "longitude": 119.2965 });
    fs::write(
        &input,
        json!({
            "name": "Test place", "aliases": [], "notes": "", "coordinates": coordinates
        })
        .to_string(),
    )
    .expect("write GPS input");
    let (status, preview, stderr) = run(&[
        "place",
        "create",
        "--data-dir",
        path,
        "--project",
        "project-gps",
        "--input",
        input_path,
        "--output",
        "json",
    ]);
    assert_eq!(status, 0);
    assert!(stderr.is_empty());
    assert_eq!(preview["contractVersion"], 3);
    assert_eq!(preview["data"]["status"], "preview");
    assert!(preview["data"]["patch"]
        .as_array()
        .expect("patch")
        .iter()
        .any(|entry| entry["path"] == "/coordinates" && entry["value"] == coordinates));
    let etag = preview["data"]["etag"].as_str().expect("etag");
    let (status, applied, stderr) = run(&[
        "place",
        "create",
        "--data-dir",
        path,
        "--project",
        "project-gps",
        "--input",
        input_path,
        "--apply",
        "--if-match",
        etag,
        "--output",
        "json",
    ]);
    assert_eq!(status, 0);
    assert!(stderr.is_empty());
    assert_eq!(applied["data"]["record"]["coordinates"], coordinates);
    assert!(applied["data"]["changeSetId"].as_str().is_some());
    let (_, listed, _) = run(&[
        "place",
        "list",
        "--data-dir",
        path,
        "--project",
        "project-gps",
        "--output",
        "json",
    ]);
    assert_eq!(listed["data"][0]["coordinates"], coordinates);
}

#[test]
fn event_describe_and_write_use_the_published_schema() {
    let (status, description, stderr) = run(&["event", "describe", "--output", "json"]);
    assert_eq!(status, 0);
    assert!(stderr.is_empty());
    assert_eq!(description["contractVersion"], 3);
    assert_eq!(description["data"]["schemaStatus"], "published");
    assert_eq!(
        description["data"]["writeSchemas"]["create"]["required"],
        json!(["type", "title", "date"])
    );

    let data_dir = tempdir().expect("create CLI data directory");
    let mut service = ApplicationService::open(database_path(data_dir.path())).expect("open core");
    service
        .create_project_with_id(
            "project-events".to_owned(),
            NewProject {
                name: "Events project".to_owned(),
                description: String::new(),
            },
        )
        .expect("create project");
    service
        .put_record(
            Resource::Person,
            "person-taizu",
            "project-events",
            &json!({
                "id": "person-taizu",
                "projectId": "project-events",
                "names": [{ "value": "赵匡胤", "type": "personal", "primary": true }],
                "sex": "male",
                "status": "deceased",
                "biography": "",
                "notes": ""
            }),
        )
        .expect("create participant");
    drop(service);

    let input = data_dir.path().join("event.json");
    std::fs::write(
        &input,
        r#"{"type":"accession","title":"赵匡胤即皇帝位","date":{"precision":"exact","start":"0960-02-04"},"participantIds":["person-taizu"],"participantRoles":{"person-taizu":"即位者"}}"#,
    )
    .expect("write event input");
    let path = data_dir.path().to_str().expect("data path");
    let input = input.to_str().expect("input path");
    let (status, preview, stderr) = run(&[
        "event",
        "create",
        "--data-dir",
        path,
        "--project",
        "project-events",
        "--input",
        input,
        "--output",
        "json",
    ]);
    assert_eq!(status, 0);
    assert!(stderr.is_empty());
    assert_eq!(preview["data"]["status"], "preview");
    assert_eq!(preview["data"]["highRisk"], false);
    let etag = preview["data"]["etag"].as_str().expect("event etag");

    let (status, applied, stderr) = run(&[
        "event",
        "create",
        "--data-dir",
        path,
        "--project",
        "project-events",
        "--input",
        input,
        "--apply",
        "--if-match",
        etag,
        "--output",
        "json",
    ]);
    assert_eq!(status, 0);
    assert!(stderr.is_empty());
    assert_eq!(applied["data"]["status"], "applied");
    assert_eq!(applied["data"]["record"]["sourceIds"], json!([]));
    assert_eq!(applied["data"]["record"]["notes"], "");
    assert!(applied["data"]["changeSetId"].as_str().is_some());
}

#[test]
fn relationship_source_and_citation_writes_use_the_published_schemas() {
    for (resource, action) in [
        ("relationship", "add"),
        ("source", "create"),
        ("citation", "create"),
    ] {
        let (status, description, stderr) = run(&[resource, "describe", "--output", "json"]);
        assert_eq!(status, 0);
        assert!(stderr.is_empty());
        assert_eq!(description["data"]["schemaStatus"], "published");
        assert!(description["data"]["writeSchemas"][action].is_object());
    }

    let data_dir = tempdir().expect("create CLI data directory");
    let mut service = ApplicationService::open(database_path(data_dir.path())).expect("open core");
    service
        .create_project_with_id(
            "project-genealogy".to_owned(),
            NewProject {
                name: "Genealogy project".to_owned(),
                description: String::new(),
            },
        )
        .expect("create project");
    for (id, name) in [("person-hongyin", "赵弘殷"), ("person-taizu", "赵匡胤")] {
        service
            .put_record(
                Resource::Person,
                id,
                "project-genealogy",
                &json!({
                    "id": id,
                    "projectId": "project-genealogy",
                    "names": [{ "value": name, "type": "personal", "primary": true }],
                    "sex": "male",
                    "status": "deceased",
                    "biography": "",
                    "notes": ""
                }),
            )
            .expect("create person");
    }
    drop(service);

    let path = data_dir.path().to_str().expect("data path");
    let source_input = data_dir.path().join("source.json");
    std::fs::write(
        &source_input,
        r#"{"title":"宋史","type":"book","author":"脱脱等"}"#,
    )
    .expect("write source input");
    let source_input = source_input.to_str().expect("source input path");
    let (status, source_preview, stderr) = run(&[
        "source",
        "create",
        "--data-dir",
        path,
        "--project",
        "project-genealogy",
        "--input",
        source_input,
        "--output",
        "json",
    ]);
    assert_eq!(status, 0);
    assert!(stderr.is_empty());
    assert_eq!(source_preview["data"]["highRisk"], false);
    let source_etag = source_preview["data"]["etag"]
        .as_str()
        .expect("source etag");
    let (status, source, stderr) = run(&[
        "source",
        "create",
        "--data-dir",
        path,
        "--project",
        "project-genealogy",
        "--input",
        source_input,
        "--apply",
        "--if-match",
        source_etag,
        "--output",
        "json",
    ]);
    assert_eq!(status, 0);
    assert!(stderr.is_empty());
    let source_id = source["data"]["target"]["id"].as_str().expect("source id");
    assert_eq!(source["data"]["record"]["notes"], "");

    let citation_input = data_dir.path().join("citation.json");
    std::fs::write(
        &citation_input,
        serde_json::to_vec(&json!({
            "sourceId": source_id,
            "targetType": "person",
            "targetId": "person-taizu",
            "locator": "卷一 本纪第一"
        }))
        .expect("serialize citation input"),
    )
    .expect("write citation input");
    let citation_input = citation_input.to_str().expect("citation input path");
    let (_, citation_preview, _) = run(&[
        "citation",
        "create",
        "--data-dir",
        path,
        "--project",
        "project-genealogy",
        "--input",
        citation_input,
        "--output",
        "json",
    ]);
    let citation_etag = citation_preview["data"]["etag"]
        .as_str()
        .expect("citation etag");
    let (status, citation, stderr) = run(&[
        "citation",
        "create",
        "--data-dir",
        path,
        "--project",
        "project-genealogy",
        "--input",
        citation_input,
        "--apply",
        "--if-match",
        citation_etag,
        "--output",
        "json",
    ]);
    assert_eq!(status, 0);
    assert!(stderr.is_empty());
    assert_eq!(citation["data"]["record"]["targetId"], "person-taizu");

    let relationship_input = data_dir.path().join("relationship.json");
    std::fs::write(
        &relationship_input,
        serde_json::to_vec(&json!({
            "fromPersonId": "person-hongyin",
            "toPersonId": "person-taizu",
            "category": "parent",
            "type": "biological",
            "sourceIds": [source_id]
        }))
        .expect("serialize relationship input"),
    )
    .expect("write relationship input");
    let relationship_input = relationship_input
        .to_str()
        .expect("relationship input path");
    let (status, relationship_preview, stderr) = run(&[
        "relationship",
        "add",
        "--data-dir",
        path,
        "--project",
        "project-genealogy",
        "--input",
        relationship_input,
        "--output",
        "json",
    ]);
    assert_eq!(status, 0);
    assert!(stderr.is_empty());
    assert_eq!(relationship_preview["data"]["highRisk"], true);
    let relationship_etag = relationship_preview["data"]["etag"]
        .as_str()
        .expect("relationship etag");
    let confirmation = relationship_preview["data"]["destructiveConfirmation"]
        .as_str()
        .expect("relationship confirmation");

    let (status, rejected, stderr) = run(&[
        "relationship",
        "add",
        "--data-dir",
        path,
        "--project",
        "project-genealogy",
        "--input",
        relationship_input,
        "--apply",
        "--if-match",
        relationship_etag,
        "--output",
        "json",
    ]);
    assert_eq!(status, 4);
    assert!(stderr.is_empty());
    assert_eq!(
        rejected["error"]["code"],
        "DESTRUCTIVE_CONFIRMATION_REQUIRED"
    );

    let (status, relationship, stderr) = run(&[
        "relationship",
        "add",
        "--data-dir",
        path,
        "--project",
        "project-genealogy",
        "--input",
        relationship_input,
        "--apply",
        "--if-match",
        relationship_etag,
        "--confirm-destructive",
        confirmation,
        "--output",
        "json",
    ]);
    assert_eq!(status, 0);
    assert!(stderr.is_empty());
    assert_eq!(relationship["data"]["status"], "applied");
    assert_eq!(relationship["data"]["record"]["sourceIds"][0], source_id);
}

#[test]
fn batch_run_atomically_creates_people_and_relationships_with_local_refs() {
    let data_dir = tempdir().expect("create CLI data directory");
    let mut service = ApplicationService::open(database_path(data_dir.path())).expect("open core");
    service
        .create_project_with_id(
            "project-batch".to_owned(),
            NewProject {
                name: "Batch project".to_owned(),
                description: String::new(),
            },
        )
        .expect("create project");
    let initial_revision = service.data_revision().expect("read initial revision");
    drop(service);

    let input_path = data_dir.path().join("batch.json");
    std::fs::write(
        &input_path,
        serde_json::to_vec(&json!({
            "actions": [
                {
                    "resource": "person",
                    "action": "create",
                    "ref": "parent",
                    "payload": {
                        "names": [{ "value": "Parent", "type": "personal", "primary": true }],
                        "sex": "female",
                        "status": "unknown"
                    }
                },
                {
                    "resource": "person",
                    "action": "create",
                    "ref": "child",
                    "payload": {
                        "names": [{ "value": "Child", "type": "personal", "primary": true }]
                    }
                },
                {
                    "resource": "relationship",
                    "action": "add",
                    "ref": "parent-link",
                    "payload": {
                        "fromPersonId": { "ref": "parent" },
                        "toPersonId": { "ref": "child" },
                        "category": "parent",
                        "type": "biological"
                    }
                }
            ]
        }))
        .expect("serialize batch input"),
    )
    .expect("write batch input");
    let data_path = data_dir.path().to_str().expect("data path");
    let input_path = input_path.to_str().expect("input path");

    let (status, preview, stderr) = run(&[
        "batch",
        "run",
        "--data-dir",
        data_path,
        "--project",
        "project-batch",
        "--input",
        input_path,
        "--output",
        "json",
    ]);
    assert_eq!(status, 0);
    assert!(stderr.is_empty());
    assert_eq!(preview["data"]["status"], "preview");
    assert_eq!(preview["data"]["operation"], "batch.run");
    assert_eq!(preview["data"]["actions"].as_array().unwrap().len(), 3);
    assert_eq!(preview["data"]["affected"].as_array().unwrap().len(), 3);
    assert_eq!(preview["data"]["highRisk"], true);
    let parent_id = preview["data"]["refMap"]["parent"]
        .as_str()
        .expect("parent ref")
        .to_owned();
    let child_id = preview["data"]["refMap"]["child"]
        .as_str()
        .expect("child ref")
        .to_owned();
    assert_eq!(
        preview["data"]["actions"][2]["record"]["fromPersonId"],
        parent_id
    );
    assert_eq!(
        preview["data"]["actions"][2]["record"]["toPersonId"],
        child_id
    );
    let etag = preview["data"]["etag"].as_str().expect("batch etag");
    let confirmation = preview["data"]["destructiveConfirmation"]
        .as_str()
        .expect("batch confirmation");

    let service = ApplicationService::open(database_path(data_dir.path())).expect("inspect core");
    assert!(service
        .list_records(Resource::Person, "project-batch")
        .unwrap()
        .is_empty());
    assert_eq!(service.data_revision().unwrap(), initial_revision);
    drop(service);

    let (status, rejected, stderr) = run(&[
        "batch",
        "run",
        "--data-dir",
        data_path,
        "--project",
        "project-batch",
        "--input",
        input_path,
        "--apply",
        "--if-match",
        etag,
        "--output",
        "json",
    ]);
    assert_eq!(status, 4);
    assert!(stderr.is_empty());
    assert_eq!(
        rejected["error"]["code"],
        "DESTRUCTIVE_CONFIRMATION_REQUIRED"
    );

    let (status, applied, stderr) = run(&[
        "batch",
        "run",
        "--data-dir",
        data_path,
        "--project",
        "project-batch",
        "--input",
        input_path,
        "--apply",
        "--if-match",
        etag,
        "--confirm-destructive",
        confirmation,
        "--output",
        "json",
    ]);
    assert_eq!(status, 0);
    assert!(stderr.is_empty());
    assert_eq!(applied["data"]["status"], "applied");
    assert!(applied["data"]["changeSetId"].as_str().is_some());
    assert_eq!(applied["data"]["revision"], initial_revision + 1);
    assert_eq!(applied["data"]["actions"].as_array().unwrap().len(), 3);

    let service = ApplicationService::open(database_path(data_dir.path())).expect("reopen core");
    assert_eq!(
        service
            .list_records(Resource::Person, "project-batch")
            .unwrap()
            .len(),
        2
    );
    assert_eq!(
        service
            .list_records(Resource::Relationship, "project-batch")
            .unwrap()
            .len(),
        1
    );
    assert_eq!(service.data_revision().unwrap(), initial_revision + 1);
}

#[test]
fn project_scope_can_be_combined_with_json_input_but_system_fields_cannot() {
    let data_dir = tempdir().expect("create CLI data directory");
    let path = data_dir.path().to_str().expect("UTF-8 path");
    let (_, project_preview, _) = run(&[
        "project",
        "create",
        "--data-dir",
        path,
        "--name",
        "Scoped input",
        "--output",
        "json",
    ]);
    let etag = project_preview["data"]["etag"]
        .as_str()
        .expect("project etag");
    let (_, project, _) = run(&[
        "project",
        "create",
        "--data-dir",
        path,
        "--name",
        "Scoped input",
        "--apply",
        "--if-match",
        etag,
        "--output",
        "json",
    ]);
    let project_id = project["data"]["target"]["id"]
        .as_str()
        .expect("project id");

    let valid_input = data_dir.path().join("valid-person.json");
    std::fs::write(
        &valid_input,
        r#"{"names":[{"value":"赵匡胤","type":"personal","primary":true}]}"#,
    )
    .expect("write valid input");
    let (status, preview, stderr) = run(&[
        "person",
        "create",
        "--data-dir",
        path,
        "--project",
        project_id,
        "--input",
        valid_input.to_str().expect("input path"),
        "--output",
        "json",
    ]);
    assert_eq!(status, 0);
    assert!(stderr.is_empty());
    assert_eq!(preview["data"]["status"], "preview");

    let invalid_input = data_dir.path().join("invalid-person.json");
    std::fs::write(
        &invalid_input,
        format!(
            r#"{{"projectId":"{project_id}","names":[{{"value":"赵匡胤","type":"personal","primary":true}}]}}"#
        ),
    )
    .expect("write invalid input");
    let (status, rejected, stderr) = run(&[
        "person",
        "create",
        "--data-dir",
        path,
        "--project",
        project_id,
        "--input",
        invalid_input.to_str().expect("input path"),
        "--output",
        "json",
    ]);
    assert_eq!(status, 2);
    assert!(stderr.is_empty());
    assert_eq!(rejected["error"]["code"], "VALIDATION_ERROR");
    assert!(rejected["error"]["message"]
        .as_str()
        .expect("error message")
        .contains("projectId"));

    let removed_name_fields = data_dir.path().join("removed-name-fields.json");
    std::fs::write(
        &removed_name_fields,
        r#"{"names":[{"value":"赵匡胤","type":"personal","primary":true,"language":"zh-CN","script":"Hans"}]}"#,
    )
    .expect("write input with removed name fields");
    let (status, rejected, stderr) = run(&[
        "person",
        "create",
        "--data-dir",
        path,
        "--project",
        project_id,
        "--input",
        removed_name_fields.to_str().expect("input path"),
        "--output",
        "json",
    ]);
    assert_eq!(status, 2);
    assert!(stderr.is_empty());
    assert_eq!(rejected["error"]["code"], "VALIDATION_ERROR");
    assert!(rejected["error"]["message"]
        .as_str()
        .expect("error message")
        .contains("language"));
}

#[test]
fn explicit_preview_flag_is_rejected_as_an_unknown_option() {
    let data_dir = tempdir().expect("create CLI data directory");
    let data_path = data_dir.path().to_str().expect("data path");
    let (_, project_preview, _) = run(&[
        "project",
        "create",
        "--data-dir",
        data_path,
        "--name",
        "Unknown option",
        "--output",
        "json",
    ]);
    let project_etag = project_preview["data"]["etag"]
        .as_str()
        .expect("project etag");
    let (_, project, _) = run(&[
        "project",
        "create",
        "--data-dir",
        data_path,
        "--name",
        "Unknown option",
        "--apply",
        "--if-match",
        project_etag,
        "--output",
        "json",
    ]);
    let project_id = project["data"]["target"]["id"]
        .as_str()
        .expect("project id");
    let input = data_dir.path().join("person.json");
    std::fs::write(
        &input,
        r#"{"names":[{"value":"Alex","type":"personal","primary":true}]}"#,
    )
    .expect("write input");
    let (status, envelope, stderr) = run(&[
        "person",
        "create",
        "--data-dir",
        data_path,
        "--project",
        project_id,
        "--input",
        input.to_str().expect("input path"),
        "--preview",
        "--output",
        "json",
    ]);
    assert_eq!(status, 2);
    assert!(stderr.is_empty());
    assert_eq!(envelope["error"]["code"], "UNKNOWN_OPTION");
    assert!(envelope["error"]["message"]
        .as_str()
        .expect("error message")
        .contains("--preview"));
}

#[test]
fn blp_export_and_import_use_the_same_project_format() {
    let parent = tempdir().expect("create temporary parent");
    let source_dir = parent.path().join("source");
    let target_dir = parent.path().join("target");
    let source = source_dir.to_str().expect("source path");
    let target = target_dir.to_str().expect("target path");
    let (_, create_preview, _) = run(&[
        "project",
        "create",
        "--data-dir",
        source,
        "--name",
        "Portable family",
        "--output",
        "json",
    ]);
    let create_etag = create_preview["data"]["etag"]
        .as_str()
        .expect("create etag");
    let (_, created, _) = run(&[
        "project",
        "create",
        "--data-dir",
        source,
        "--name",
        "Portable family",
        "--apply",
        "--if-match",
        create_etag,
        "--output",
        "json",
    ]);
    let project_id = created["data"]["target"]["id"]
        .as_str()
        .expect("project id");
    let archive = parent.path().join("portable.blp");
    let archive_path = archive.to_str().expect("archive path");

    let (_, export_preview, _) = run(&[
        "project",
        "export",
        "--data-dir",
        source,
        "--id",
        project_id,
        "--destination",
        archive_path,
        "--output",
        "json",
    ]);
    let export_etag = export_preview["data"]["etag"]
        .as_str()
        .expect("export etag");
    let (status, _, stderr) = run(&[
        "project",
        "export",
        "--data-dir",
        source,
        "--id",
        project_id,
        "--destination",
        archive_path,
        "--apply",
        "--if-match",
        export_etag,
        "--output",
        "json",
    ]);
    assert_eq!(status, 0);
    assert!(stderr.is_empty());
    assert!(archive.is_file());

    let (_, import_preview, _) = run(&[
        "project",
        "import",
        "--data-dir",
        target,
        "--source",
        archive_path,
        "--output",
        "json",
    ]);
    let import_etag = import_preview["data"]["etag"]
        .as_str()
        .expect("import etag");
    let (status, imported, stderr) = run(&[
        "project",
        "import",
        "--data-dir",
        target,
        "--source",
        archive_path,
        "--apply",
        "--if-match",
        import_etag,
        "--output",
        "json",
    ]);
    assert_eq!(status, 0);
    assert!(stderr.is_empty());
    assert_eq!(imported["data"]["target"]["id"], project_id);
    assert_eq!(imported["data"]["record"]["name"], "Portable family");

    let (_, overwrite_preview, _) = run(&[
        "project",
        "import",
        "--data-dir",
        target,
        "--source",
        archive_path,
        "--overwrite",
        "--output",
        "json",
    ]);
    let overwrite_etag = overwrite_preview["data"]["etag"]
        .as_str()
        .expect("overwrite etag");
    let confirmation = overwrite_preview["data"]["destructiveConfirmation"]
        .as_str()
        .expect("overwrite confirmation");
    let (status, rejected, _) = run(&[
        "project",
        "import",
        "--data-dir",
        target,
        "--source",
        archive_path,
        "--overwrite",
        "--apply",
        "--if-match",
        overwrite_etag,
        "--output",
        "json",
    ]);
    assert_eq!(status, 4);
    assert_eq!(
        rejected["error"]["code"],
        "DESTRUCTIVE_CONFIRMATION_REQUIRED"
    );

    let (status, overwritten, stderr) = run(&[
        "project",
        "import",
        "--data-dir",
        target,
        "--source",
        archive_path,
        "--overwrite",
        "--apply",
        "--if-match",
        overwrite_etag,
        "--confirm-destructive",
        confirmation,
        "--output",
        "json",
    ]);
    assert_eq!(status, 0);
    assert!(stderr.is_empty());
    assert_eq!(overwritten["data"]["target"]["id"], project_id);
}

#[test]
fn gedcom_round_trip_uses_the_project_preview_protocol() {
    let directory = tempdir().expect("create GEDCOM test directory");
    let source_data = directory.path().join("source-data");
    let target_data = directory.path().join("target-data");
    let source = directory.path().join("family.ged");
    fs::write(
        &source,
        "0 HEAD\n1 SOUR Test\n2 NAME GEDCOM family\n1 GEDC\n2 VERS 5.5.1\n2 FORM LINEAGE-LINKED\n1 CHAR UTF-8\n0 @I1@ INDI\n1 NAME Mei /Lin/\n1 SEX F\n1 BIRT\n2 DATE 2 MAR 1980\n0 @I2@ INDI\n1 NAME An /Lin/\n0 @F1@ FAM\n1 WIFE @I1@\n1 CHIL @I2@\n0 TRLR\n",
    )
    .expect("write GEDCOM fixture");

    let source_path = source.to_str().expect("GEDCOM source path");
    let source_data_path = source_data.to_str().expect("source data path");
    let (_, preview, stderr) = run(&[
        "project",
        "import",
        "--data-dir",
        source_data_path,
        "--source",
        source_path,
        "--output",
        "json",
    ]);
    assert!(stderr.is_empty());
    assert_eq!(preview["data"]["format"], "gedcom");
    assert_eq!(preview["data"]["summary"]["people"], 2);
    let etag = preview["data"]["etag"].as_str().expect("import etag");
    let (status, imported, stderr) = run(&[
        "project",
        "import",
        "--data-dir",
        source_data_path,
        "--source",
        source_path,
        "--apply",
        "--if-match",
        etag,
        "--output",
        "json",
    ]);
    assert_eq!(status, 0);
    assert!(stderr.is_empty());
    let project_id = imported["data"]["target"]["id"]
        .as_str()
        .expect("imported project id");

    let exported = directory.path().join("round-trip.ged");
    let exported_path = exported.to_str().expect("GEDCOM export path");
    let (_, preview, _) = run(&[
        "project",
        "export",
        "--data-dir",
        source_data_path,
        "--id",
        project_id,
        "--destination",
        exported_path,
        "--output",
        "json",
    ]);
    let etag = preview["data"]["etag"].as_str().expect("export etag");
    let (status, result, stderr) = run(&[
        "project",
        "export",
        "--data-dir",
        source_data_path,
        "--id",
        project_id,
        "--destination",
        exported_path,
        "--apply",
        "--if-match",
        etag,
        "--output",
        "json",
    ]);
    assert_eq!(status, 0);
    assert!(stderr.is_empty());
    assert_eq!(result["data"]["format"], "gedcom");
    assert!(fs::read_to_string(&exported)
        .expect("read exported GEDCOM")
        .contains("1 _BRANCHLOOM_PROJECT_ID"));

    fs::write(&exported, "stale GEDCOM export").expect("replace export with stale content");
    let (_, overwrite_preview, _) = run(&[
        "project",
        "export",
        "--data-dir",
        source_data_path,
        "--id",
        project_id,
        "--destination",
        exported_path,
        "--output",
        "json",
    ]);
    let overwrite_etag = overwrite_preview["data"]["etag"]
        .as_str()
        .expect("overwrite export etag");
    let (status, _, stderr) = run(&[
        "project",
        "export",
        "--data-dir",
        source_data_path,
        "--id",
        project_id,
        "--destination",
        exported_path,
        "--apply",
        "--if-match",
        overwrite_etag,
        "--output",
        "json",
    ]);
    assert_eq!(status, 0);
    assert!(stderr.is_empty());
    assert!(fs::read_to_string(&exported)
        .expect("read overwritten GEDCOM")
        .starts_with("0 HEAD\r\n"));

    let target_data_path = target_data.to_str().expect("target data path");
    let (_, preview, _) = run(&[
        "project",
        "import",
        "--data-dir",
        target_data_path,
        "--source",
        exported_path,
        "--output",
        "json",
    ]);
    let etag = preview["data"]["etag"].as_str().expect("reimport etag");
    let (status, reimported, stderr) = run(&[
        "project",
        "import",
        "--data-dir",
        target_data_path,
        "--source",
        exported_path,
        "--apply",
        "--if-match",
        etag,
        "--output",
        "json",
    ]);
    assert_eq!(status, 0);
    assert!(stderr.is_empty());
    assert_eq!(reimported["data"]["target"]["id"], project_id);
    assert_eq!(reimported["data"]["summary"]["people"], 2);
}

#[test]
fn attachment_import_sets_a_person_avatar_from_an_absolute_local_file() {
    let data_dir = tempdir().expect("create CLI data directory");
    let mut service = ApplicationService::open(database_path(data_dir.path())).expect("open core");
    service
        .create_project_with_id(
            "project-avatar".to_owned(),
            NewProject {
                name: "Avatar project".to_owned(),
                description: String::new(),
            },
        )
        .expect("create project");
    service
        .put_record(
            Resource::Person,
            "person-avatar",
            "project-avatar",
            &json!({
                "id": "person-avatar",
                "projectId": "project-avatar",
                "names": [{ "value": "Alex", "type": "personal", "primary": true }],
                "sex": "unknown",
                "status": "unknown",
                "biography": "",
                "notes": "",
                "updatedAt": "2030-01-02T03:04:05Z"
            }),
        )
        .expect("create person");
    let project_before = service
        .get_project("project-avatar")
        .expect("read project before avatar import");
    drop(service);
    let avatar = data_dir.path().join("avatar.png");
    std::fs::write(&avatar, b"local-avatar-content").expect("write avatar fixture");
    let data_path = data_dir.path().to_str().expect("data path");
    let avatar_path = avatar.to_str().expect("avatar path");

    let (status, rejected, stderr) = run(&[
        "attachment",
        "import",
        "--data-dir",
        data_path,
        "--project",
        "project-avatar",
        "--person",
        "person-avatar",
        "--file",
        "avatar.png",
        "--output",
        "json",
    ]);
    assert_eq!(status, 2);
    assert!(stderr.is_empty());
    assert_eq!(rejected["error"]["code"], "INVALID_ARGUMENT");

    let (status, preview, stderr) = run(&[
        "attachment",
        "import",
        "--data-dir",
        data_path,
        "--project",
        "project-avatar",
        "--person",
        "person-avatar",
        "--file",
        avatar_path,
        "--output",
        "json",
    ]);
    assert_eq!(status, 0);
    assert!(stderr.is_empty());
    assert_eq!(preview["data"]["status"], "preview");
    assert_eq!(preview["data"]["target"]["id"], "person-avatar");
    assert_eq!(
        preview["data"]["resolvedPath"],
        std::fs::canonicalize(&avatar)
            .expect("canonical avatar path")
            .to_str()
            .expect("canonical UTF-8 path")
    );
    let etag = preview["data"]["etag"].as_str().expect("preview etag");

    let (status, applied, stderr) = run(&[
        "attachment",
        "import",
        "--data-dir",
        data_path,
        "--project",
        "project-avatar",
        "--person",
        "person-avatar",
        "--file",
        avatar_path,
        "--apply",
        "--if-match",
        etag,
        "--output",
        "json",
    ]);
    assert_eq!(status, 0);
    assert!(stderr.is_empty());
    assert_eq!(applied["data"]["status"], "applied");
    assert_eq!(applied["data"]["link"]["role"], "avatar");
    assert_eq!(applied["data"]["link"]["targetId"], "person-avatar");

    let service = ApplicationService::open(database_path(data_dir.path())).expect("reopen core");
    assert_eq!(
        service
            .get_project("project-avatar")
            .expect("read project after avatar import"),
        project_before
    );
    let state = service.load_state().expect("load state").expect("state");
    let state: Value = serde_json::from_str(&state.state_json).expect("parse state");
    assert_eq!(state["attachmentLinks"].as_array().unwrap().len(), 1);
    let hash = applied["data"]["attachment"]["contentHash"]
        .as_str()
        .expect("content hash");
    assert!(data_dir
        .path()
        .join("attachments")
        .join("project-avatar")
        .join(hash)
        .is_file());
}

fn cli_create_project(data_path: &str, name: &str) -> String {
    let (status, preview, stderr) = run(&[
        "project",
        "create",
        "--data-dir",
        data_path,
        "--name",
        name,
        "--output",
        "json",
    ]);
    assert_eq!(status, 0);
    assert!(stderr.is_empty());
    let etag = preview["data"]["etag"].as_str().expect("project etag");
    let (status, applied, stderr) = run(&[
        "project",
        "create",
        "--data-dir",
        data_path,
        "--name",
        name,
        "--apply",
        "--if-match",
        etag,
        "--output",
        "json",
    ]);
    assert_eq!(status, 0);
    assert!(stderr.is_empty());
    applied["data"]["target"]["id"]
        .as_str()
        .expect("project id")
        .to_owned()
}

fn cli_create_person(
    data_path: &str,
    project_id: &str,
    file: &std::path::Path,
    name: &str,
) -> String {
    fs::write(
        file,
        serde_json::to_vec(&json!({
            "names": [{ "value": name, "type": "personal", "primary": true }],
            "sex": "unknown",
            "status": "unknown",
        }))
        .expect("serialize person"),
    )
    .expect("write person file");
    let file_str = file.to_str().expect("UTF-8 path");
    let (status, preview, stderr) = run(&[
        "person",
        "create",
        "--data-dir",
        data_path,
        "--project",
        project_id,
        "--input",
        file_str,
        "--output",
        "json",
    ]);
    assert_eq!(status, 0);
    assert!(stderr.is_empty());
    let etag = preview["data"]["etag"].as_str().expect("person etag");
    let (status, applied, stderr) = run(&[
        "person",
        "create",
        "--data-dir",
        data_path,
        "--project",
        project_id,
        "--input",
        file_str,
        "--apply",
        "--if-match",
        etag,
        "--output",
        "json",
    ]);
    assert_eq!(status, 0);
    assert!(stderr.is_empty());
    applied["data"]["target"]["id"]
        .as_str()
        .expect("person id")
        .to_owned()
}

#[test]
fn relation_type_lifecycle_usage_in_use_guard_and_preset_idempotency() {
    let data_dir = tempdir().expect("create CLI data directory");
    let data_path = data_dir.path().to_str().expect("UTF-8 path");

    // 1. doctor & describe
    let (status, doc, stderr) = run(&["doctor", "--data-dir", data_path, "--output", "json"]);
    assert_eq!(status, 0);
    assert!(stderr.is_empty());
    assert_eq!(
        doc["data"]["database"]["supportedSchemaVersion"],
        branchloom_core::application::SCHEMA_VERSION
    );
    assert!(doc["data"]["capabilities"]
        .as_array()
        .expect("capabilities")
        .contains(&json!("relation-type.write-schema")));

    let (status, described, stderr) = run(&["relation-type", "describe", "--output", "json"]);
    assert_eq!(status, 0);
    assert!(stderr.is_empty());
    assert_eq!(described["data"]["schemaStatus"], "published");
    assert_eq!(
        described["data"]["actions"],
        json!([
            "describe",
            "list",
            "get",
            "create",
            "update",
            "delete",
            "usage",
            "import-preset"
        ])
    );

    let project_id = cli_create_project(data_path, "Relation Type CLI");

    // 2. create preview + apply
    let create_file = data_dir.path().join("mentor-type.json");
    fs::write(
        &create_file,
        serde_json::to_vec(&json!({
            "topology": "association",
            "name": "师徒",
            "direction": "directed",
            "fromRole": "师父",
            "toRole": "徒弟",
            "lineStyle": "dash_dot",
            "colorToken": "amber",
            "description": "传道授业",
            "sortOrder": 10
        }))
        .expect("serialize relation type"),
    )
    .expect("write relation type file");
    let create_path = create_file.to_str().expect("UTF-8 path");

    let (status, preview, stderr) = run(&[
        "relation-type",
        "create",
        "--data-dir",
        data_path,
        "--project",
        &project_id,
        "--input",
        create_path,
        "--output",
        "json",
    ]);
    assert_eq!(status, 0);
    assert!(stderr.is_empty());
    assert_eq!(preview["data"]["status"], "preview");
    assert_eq!(preview["data"]["highRisk"], false);
    let create_etag = preview["data"]["etag"].as_str().expect("create etag");

    let (status, created, stderr) = run(&[
        "relation-type",
        "create",
        "--data-dir",
        data_path,
        "--project",
        &project_id,
        "--input",
        create_path,
        "--apply",
        "--if-match",
        create_etag,
        "--output",
        "json",
    ]);
    assert_eq!(status, 0);
    assert!(stderr.is_empty());
    assert_eq!(created["data"]["status"], "applied");
    assert!(created["data"]["changeSetId"].as_str().is_some());
    let mentor_type_id = created["data"]["target"]["id"]
        .as_str()
        .expect("mentor type id")
        .to_owned();

    // Duplicate normalized name rejected in preview
    let dup_file = data_dir.path().join("mentor-dup.json");
    fs::write(
        &dup_file,
        serde_json::to_vec(&json!({
            "topology": "association",
            "name": " 师 徒 ",
            "direction": "directed",
            "fromRole": "师",
            "toRole": "徒",
            "lineStyle": "solid",
            "colorToken": "blue"
        }))
        .expect("serialize dup"),
    )
    .expect("write dup");
    let (status, dup_err, _) = run(&[
        "relation-type",
        "create",
        "--data-dir",
        data_path,
        "--project",
        &project_id,
        "--input",
        dup_file.to_str().expect("UTF-8 path"),
        "--output",
        "json",
    ]);
    assert_eq!(status, 2);
    assert_eq!(dup_err["error"]["code"], "VALIDATION_ERROR");

    // 3. list, get, usage, update
    let (status, listed, stderr) = run(&[
        "relation-type",
        "list",
        "--data-dir",
        data_path,
        "--project",
        &project_id,
        "--topology",
        "association",
        "--direction",
        "directed",
        "--fields",
        "id,name",
        "--output",
        "json",
    ]);
    assert_eq!(status, 0);
    assert!(stderr.is_empty());
    assert_eq!(listed["data"].as_array().expect("list").len(), 1);
    assert_eq!(listed["data"][0]["name"], "师徒");

    let (status, fetched, stderr) = run(&[
        "relation-type",
        "get",
        "--data-dir",
        data_path,
        "--project",
        &project_id,
        "--id",
        &mentor_type_id,
        "--output",
        "json",
    ]);
    assert_eq!(status, 0);
    assert!(stderr.is_empty());
    assert_eq!(fetched["data"]["fromRole"], "师父");

    // --preview and unknown options are rejected on relation-type get & delete
    let (status, get_preview_err, _) = run(&[
        "relation-type",
        "get",
        "--data-dir",
        data_path,
        "--project",
        &project_id,
        "--id",
        &mentor_type_id,
        "--preview",
        "--output",
        "json",
    ]);
    assert_eq!(status, 2);
    assert_eq!(get_preview_err["error"]["code"], "UNKNOWN_OPTION");

    let (status, del_preview_err, _) = run(&[
        "relation-type",
        "delete",
        "--data-dir",
        data_path,
        "--project",
        &project_id,
        "--id",
        &mentor_type_id,
        "--preview",
        "--output",
        "json",
    ]);
    assert_eq!(status, 2);
    assert_eq!(del_preview_err["error"]["code"], "UNKNOWN_OPTION");

    let (status, usage, stderr) = run(&[
        "relation-type",
        "usage",
        "--data-dir",
        data_path,
        "--project",
        &project_id,
        "--id",
        &mentor_type_id,
        "--output",
        "json",
    ]);
    assert_eq!(status, 0);
    assert!(stderr.is_empty());
    assert_eq!(usage["data"]["relationships"], 0);
    assert_eq!(usage["data"]["publicationPlans"], 0);

    let update_file = data_dir.path().join("mentor-update.json");
    fs::write(
        &update_file,
        serde_json::to_vec(&json!({ "description": "传道授业与引导", "sortOrder": 15 }))
            .expect("serialize update"),
    )
    .expect("write update");
    let update_path = update_file.to_str().expect("UTF-8 path");
    let (status, upd_preview, _) = run(&[
        "relation-type",
        "update",
        "--data-dir",
        data_path,
        "--project",
        &project_id,
        "--id",
        &mentor_type_id,
        "--input",
        update_path,
        "--output",
        "json",
    ]);
    assert_eq!(status, 0);
    let upd_etag = upd_preview["data"]["etag"].as_str().expect("update etag");
    let (status, updated, _) = run(&[
        "relation-type",
        "update",
        "--data-dir",
        data_path,
        "--project",
        &project_id,
        "--id",
        &mentor_type_id,
        "--input",
        update_path,
        "--apply",
        "--if-match",
        upd_etag,
        "--output",
        "json",
    ]);
    assert_eq!(status, 0);
    assert_eq!(updated["data"]["record"]["sortOrder"], 15);
    assert!(updated["data"]["changeSetId"].as_str().is_some());

    // 4. import-preset idempotency
    let (status, preset_preview, stderr) = run(&[
        "relation-type",
        "import-preset",
        "--data-dir",
        data_path,
        "--project",
        &project_id,
        "--preset",
        "myth-literature",
        "--output",
        "json",
    ]);
    assert_eq!(status, 0);
    assert!(stderr.is_empty());
    assert_eq!(preset_preview["data"]["skippedNames"], json!(["师徒"]));
    let preset_etag = preset_preview["data"]["etag"]
        .as_str()
        .expect("preset etag");

    let (status, preset_applied, stderr) = run(&[
        "relation-type",
        "import-preset",
        "--data-dir",
        data_path,
        "--project",
        &project_id,
        "--preset",
        "myth-literature",
        "--apply",
        "--if-match",
        preset_etag,
        "--output",
        "json",
    ]);
    assert_eq!(status, 0);
    assert!(stderr.is_empty());
    assert_eq!(preset_applied["data"]["skippedNames"], json!(["师徒"]));
    assert_eq!(
        preset_applied["data"]["created"]
            .as_array()
            .expect("created")
            .len(),
        5
    );
    assert!(preset_applied["data"]["changeSetId"].as_str().is_some());

    // Second run is idempotent: skips all 6 preset names
    let (status, preset_preview2, _) = run(&[
        "relation-type",
        "import-preset",
        "--data-dir",
        data_path,
        "--project",
        &project_id,
        "--preset",
        "myth-literature",
        "--output",
        "json",
    ]);
    assert_eq!(status, 0);
    assert_eq!(
        preset_preview2["data"]["willCreate"]
            .as_array()
            .expect("willCreate")
            .len(),
        0
    );
    let preset_etag2 = preset_preview2["data"]["etag"]
        .as_str()
        .expect("preset etag 2");
    let (status, preset_applied2, _) = run(&[
        "relation-type",
        "import-preset",
        "--data-dir",
        data_path,
        "--project",
        &project_id,
        "--preset",
        "myth-literature",
        "--apply",
        "--if-match",
        preset_etag2,
        "--output",
        "json",
    ]);
    assert_eq!(status, 0);
    assert_eq!(
        preset_applied2["data"]["created"]
            .as_array()
            .expect("created2")
            .len(),
        0
    );
    assert_eq!(
        preset_applied2["data"]["skippedNames"]
            .as_array()
            .expect("skipped2")
            .len(),
        6
    );

    // 5. Reference mentor type in a custom relationship -> lock direction + block delete
    let silenus_id = cli_create_person(
        data_path,
        &project_id,
        &data_dir.path().join("silenus.json"),
        "西勒诺斯",
    );
    let dionysus_id = cli_create_person(
        data_path,
        &project_id,
        &data_dir.path().join("dionysus.json"),
        "狄俄尼索斯",
    );
    let rel_file = data_dir.path().join("silenus-dionysus.json");
    fs::write(
        &rel_file,
        serde_json::to_vec(&json!({
            "category": "association",
            "type": "custom",
            "relationTypeId": mentor_type_id,
            "fromPersonId": silenus_id,
            "toPersonId": dionysus_id,
            "certainty": "legendary",
            "tradition": "古希腊狄俄尼索斯神话",
            "sourceIds": [],
            "notes": "西勒诺斯作为狄俄尼索斯的师父。"
        }))
        .expect("serialize custom rel"),
    )
    .expect("write custom rel");
    let rel_path = rel_file.to_str().expect("UTF-8 path");
    let (status, rel_preview, _) = run(&[
        "relationship",
        "add",
        "--data-dir",
        data_path,
        "--project",
        &project_id,
        "--input",
        rel_path,
        "--output",
        "json",
    ]);
    assert_eq!(status, 0);
    assert_eq!(rel_preview["data"]["highRisk"], true);
    let rel_etag = rel_preview["data"]["etag"].as_str().expect("rel etag");
    let rel_confirm = rel_preview["data"]["destructiveConfirmation"]
        .as_str()
        .expect("rel confirm");
    let (status, rel_applied, _) = run(&[
        "relationship",
        "add",
        "--data-dir",
        data_path,
        "--project",
        &project_id,
        "--input",
        rel_path,
        "--apply",
        "--if-match",
        rel_etag,
        "--confirm-destructive",
        rel_confirm,
        "--output",
        "json",
    ]);
    assert_eq!(status, 0);
    assert_eq!(rel_applied["data"]["record"]["certainty"], "legendary");
    assert_eq!(
        rel_applied["data"]["record"]["tradition"],
        "古希腊狄俄尼索斯神话"
    );
    let relationship_id = rel_applied["data"]["target"]["id"]
        .as_str()
        .expect("rel id")
        .to_owned();

    // Exact duplicate relationship is fast-failed in preview
    let (status, dup_rel_err, _) = run(&[
        "relationship",
        "add",
        "--data-dir",
        data_path,
        "--project",
        &project_id,
        "--input",
        rel_path,
        "--output",
        "json",
    ]);
    assert_eq!(status, 2);
    assert_eq!(dup_rel_err["error"]["code"], "VALIDATION_ERROR");

    // usage now reports 1 relationship
    let (status, usage, _) = run(&[
        "relation-type",
        "usage",
        "--data-dir",
        data_path,
        "--project",
        &project_id,
        "--id",
        &mentor_type_id,
        "--output",
        "json",
    ]);
    assert_eq!(status, 0);
    assert_eq!(usage["data"]["relationships"], 1);

    // Direction lock while referenced
    let flip_file = data_dir.path().join("flip.json");
    fs::write(
        &flip_file,
        serde_json::to_vec(&json!({ "direction": "symmetric" })).expect("serialize flip"),
    )
    .expect("write flip");
    let (status, flip_err, _) = run(&[
        "relation-type",
        "update",
        "--data-dir",
        data_path,
        "--project",
        &project_id,
        "--id",
        &mentor_type_id,
        "--input",
        flip_file.to_str().expect("UTF-8 path"),
        "--output",
        "json",
    ]);
    assert_eq!(status, 2);
    assert_eq!(flip_err["error"]["code"], "VALIDATION_ERROR");

    // Delete rejected with RELATION_TYPE_IN_USE (exit code 4)
    let (status, in_use_err, _) = run(&[
        "relation-type",
        "delete",
        "--data-dir",
        data_path,
        "--project",
        &project_id,
        "--id",
        &mentor_type_id,
        "--output",
        "json",
    ]);
    assert_eq!(status, 4);
    assert_eq!(in_use_err["error"]["code"], "RELATION_TYPE_IN_USE");
    assert_eq!(in_use_err["error"]["details"]["relationships"], 1);
    assert_eq!(
        in_use_err["error"]["details"]["relationshipIds"],
        json!([relationship_id])
    );

    // Remove relationship, then delete relation-type succeeds with destructive confirmation
    let (status, rm_preview, _) = run(&[
        "relationship",
        "remove",
        "--data-dir",
        data_path,
        "--id",
        &relationship_id,
        "--output",
        "json",
    ]);
    assert_eq!(status, 0);
    let rm_etag = rm_preview["data"]["etag"].as_str().expect("rm etag");
    let rm_confirm = rm_preview["data"]["destructiveConfirmation"]
        .as_str()
        .expect("rm confirm");
    let (status, _, _) = run(&[
        "relationship",
        "remove",
        "--data-dir",
        data_path,
        "--id",
        &relationship_id,
        "--apply",
        "--if-match",
        rm_etag,
        "--confirm-destructive",
        rm_confirm,
        "--output",
        "json",
    ]);
    assert_eq!(status, 0);

    let (status, del_preview, _) = run(&[
        "relation-type",
        "delete",
        "--data-dir",
        data_path,
        "--project",
        &project_id,
        "--id",
        &mentor_type_id,
        "--output",
        "json",
    ]);
    assert_eq!(status, 0);
    assert_eq!(del_preview["data"]["highRisk"], true);
    let del_etag = del_preview["data"]["etag"].as_str().expect("del etag");
    let del_confirm = del_preview["data"]["destructiveConfirmation"]
        .as_str()
        .expect("del confirm");
    let (status, del_applied, stderr) = run(&[
        "relation-type",
        "delete",
        "--data-dir",
        data_path,
        "--project",
        &project_id,
        "--id",
        &mentor_type_id,
        "--apply",
        "--if-match",
        del_etag,
        "--confirm-destructive",
        del_confirm,
        "--output",
        "json",
    ]);
    assert_eq!(status, 0);
    assert!(stderr.is_empty());
    assert_eq!(del_applied["data"]["status"], "applied");
    assert!(del_applied["data"]["changeSetId"].as_str().is_some());
}

#[test]
fn dionysus_multi_relationship_batch_and_gedcom_loss_reporting() {
    let data_dir = tempdir().expect("create CLI data directory");
    let data_path = data_dir.path().to_str().expect("UTF-8 path");
    let project_id = cli_create_project(data_path, "酒神颂人物关系网");

    // Import myth-literature preset
    let (status, preview, _) = run(&[
        "relation-type",
        "import-preset",
        "--data-dir",
        data_path,
        "--project",
        &project_id,
        "--preset",
        "myth-literature",
        "--output",
        "json",
    ]);
    assert_eq!(status, 0);
    let preset_etag = preview["data"]["etag"].as_str().expect("preset etag");
    let (status, imported, _) = run(&[
        "relation-type",
        "import-preset",
        "--data-dir",
        data_path,
        "--project",
        &project_id,
        "--preset",
        "myth-literature",
        "--apply",
        "--if-match",
        preset_etag,
        "--output",
        "json",
    ]);
    assert_eq!(status, 0);
    let find_type = |name: &str| -> String {
        imported["data"]["created"]
            .as_array()
            .expect("created types")
            .iter()
            .find(|item| item["name"] == name)
            .unwrap_or_else(|| panic!("missing preset type {name}"))["id"]
            .as_str()
            .expect("id")
            .to_owned()
    };
    let gestation_id = find_type("二次孕育");
    let mentor_id = find_type("师徒");
    let rival_id = find_type("宿敌");
    let devotee_id = find_type("神祇与信徒");

    // Atomic batch with missing relationTypeId fails cleanly with zero writes
    let bad_batch = data_dir.path().join("bad-batch.json");
    fs::write(
        &bad_batch,
        serde_json::to_vec(&json!({
            "actions": [
                {
                    "resource": "person",
                    "action": "create",
                    "ref": "a",
                    "payload": { "names": [{ "value": "临时角色A", "type": "personal", "primary": true }] }
                },
                {
                    "resource": "relationship",
                    "action": "add",
                    "payload": {
                        "fromPersonId": { "ref": "a" },
                        "toPersonId": { "ref": "a" },
                        "category": "association",
                        "type": "custom",
                        "relationTypeId": "nonexistent-rt"
                    }
                }
            ]
        }))
        .expect("serialize bad batch"),
    )
    .expect("write bad batch");
    let (status, bad_err, _) = run(&[
        "batch",
        "run",
        "--data-dir",
        data_path,
        "--project",
        &project_id,
        "--input",
        bad_batch.to_str().expect("UTF-8 path"),
        "--output",
        "json",
    ]);
    assert_ne!(status, 0);
    assert_eq!(bad_err["ok"], false);
    let (_, people_after_bad, _) = run(&[
        "person",
        "list",
        "--data-dir",
        data_path,
        "--project",
        &project_id,
        "--output",
        "json",
    ]);
    assert_eq!(
        people_after_bad["data"].as_array().expect("people").len(),
        0
    );

    // Atomic batch creating Dionysus mythology multi-relationship network
    let batch_file = data_dir.path().join("dionysus-batch.json");
    fs::write(
        &batch_file,
        serde_json::to_vec(&json!({
            "actions": [
                {
                    "resource": "person",
                    "action": "create",
                    "ref": "zeus",
                    "payload": { "names": [{ "value": "宙斯", "type": "personal", "primary": true }], "sex": "male", "status": "unknown" }
                },
                {
                    "resource": "person",
                    "action": "create",
                    "ref": "hera",
                    "payload": { "names": [{ "value": "赫拉", "type": "personal", "primary": true }], "sex": "female", "status": "unknown" }
                },
                {
                    "resource": "person",
                    "action": "create",
                    "ref": "semele",
                    "payload": { "names": [{ "value": "塞墨勒", "type": "personal", "primary": true }], "sex": "female", "status": "deceased" }
                },
                {
                    "resource": "person",
                    "action": "create",
                    "ref": "dionysus",
                    "payload": { "names": [{ "value": "狄俄尼索斯", "type": "personal", "primary": true }], "sex": "male", "status": "unknown" }
                },
                {
                    "resource": "person",
                    "action": "create",
                    "ref": "silenus",
                    "payload": { "names": [{ "value": "西勒诺斯", "type": "personal", "primary": true }], "sex": "male", "status": "unknown" }
                },
                {
                    "resource": "person",
                    "action": "create",
                    "ref": "maenads",
                    "payload": { "names": [{ "value": "迈那得斯", "type": "personal", "primary": true }], "sex": "female", "status": "unknown" }
                },
                {
                    "resource": "relationship",
                    "action": "add",
                    "payload": { "fromPersonId": { "ref": "zeus" }, "toPersonId": { "ref": "hera" }, "category": "partner", "type": "married" }
                },
                {
                    "resource": "relationship",
                    "action": "add",
                    "payload": { "fromPersonId": { "ref": "zeus" }, "toPersonId": { "ref": "semele" }, "category": "partner", "type": "partner" }
                },
                {
                    "resource": "relationship",
                    "action": "add",
                    "payload": { "fromPersonId": { "ref": "zeus" }, "toPersonId": { "ref": "dionysus" }, "category": "parent", "type": "biological" }
                },
                {
                    "resource": "relationship",
                    "action": "add",
                    "payload": {
                        "fromPersonId": { "ref": "zeus" },
                        "toPersonId": { "ref": "dionysus" },
                        "category": "parent",
                        "type": "custom",
                        "relationTypeId": gestation_id,
                        "certainty": "legendary",
                        "tradition": "欧里庇得斯《酒神的伴侣》"
                    }
                },
                {
                    "resource": "relationship",
                    "action": "add",
                    "payload": {
                        "fromPersonId": { "ref": "silenus" },
                        "toPersonId": { "ref": "dionysus" },
                        "category": "association",
                        "type": "custom",
                        "relationTypeId": mentor_id,
                        "certainty": "legendary"
                    }
                },
                {
                    "resource": "relationship",
                    "action": "add",
                    "payload": {
                        "fromPersonId": { "ref": "hera" },
                        "toPersonId": { "ref": "dionysus" },
                        "category": "association",
                        "type": "custom",
                        "relationTypeId": rival_id,
                        "certainty": "legendary",
                        "tradition": "赫西俄德与俄耳甫斯传统"
                    }
                },
                {
                    "resource": "relationship",
                    "action": "add",
                    "payload": {
                        "fromPersonId": { "ref": "dionysus" },
                        "toPersonId": { "ref": "maenads" },
                        "category": "association",
                        "type": "custom",
                        "relationTypeId": devotee_id
                    }
                }
            ]
        }))
        .expect("serialize dionysus batch"),
    )
    .expect("write dionysus batch");
    let batch_path = batch_file.to_str().expect("UTF-8 path");

    let (status, batch_preview, stderr) = run(&[
        "batch",
        "run",
        "--data-dir",
        data_path,
        "--project",
        &project_id,
        "--input",
        batch_path,
        "--output",
        "json",
    ]);
    assert_eq!(status, 0);
    assert!(stderr.is_empty());
    assert_eq!(batch_preview["data"]["highRisk"], true);
    let batch_etag = batch_preview["data"]["etag"].as_str().expect("batch etag");
    let batch_confirm = batch_preview["data"]["destructiveConfirmation"]
        .as_str()
        .expect("batch confirm");

    let (status, batch_applied, stderr) = run(&[
        "batch",
        "run",
        "--data-dir",
        data_path,
        "--project",
        &project_id,
        "--input",
        batch_path,
        "--apply",
        "--if-match",
        batch_etag,
        "--confirm-destructive",
        batch_confirm,
        "--output",
        "json",
    ]);
    assert_eq!(status, 0);
    assert!(stderr.is_empty());
    assert_eq!(batch_applied["data"]["status"], "applied");
    assert!(batch_applied["data"]["changeSetId"].as_str().is_some());

    // Verify both Zeus->Dionysus relationships (biological + custom 二次孕育) coexist
    let (status, rels, _) = run(&[
        "relationship",
        "list",
        "--data-dir",
        data_path,
        "--project",
        &project_id,
        "--output",
        "json",
    ]);
    assert_eq!(status, 0);
    assert_eq!(rels["data"].as_array().expect("relationships").len(), 7);

    // GEDCOM export preview and apply both report skipped custom relationships and relation types
    let gedcom_dest = data_dir.path().join("dionysus.ged");
    let gedcom_path = gedcom_dest.to_str().expect("UTF-8 path");
    let (status, ged_preview, stderr) = run(&[
        "project",
        "export",
        "--data-dir",
        data_path,
        "--id",
        &project_id,
        "--destination",
        gedcom_path,
        "--output",
        "json",
    ]);
    assert_eq!(status, 0);
    assert!(stderr.is_empty());
    assert_eq!(ged_preview["data"]["format"], "gedcom");
    assert_eq!(
        ged_preview["data"]["summary"]["skippedCustomRelationships"],
        4
    );
    assert_eq!(ged_preview["data"]["summary"]["skippedRelationTypes"], 6);
    assert!(!ged_preview["data"]["warnings"]
        .as_array()
        .expect("preview warnings")
        .is_empty());
    let ged_etag = ged_preview["data"]["etag"].as_str().expect("ged etag");

    let (status, ged_applied, stderr) = run(&[
        "project",
        "export",
        "--data-dir",
        data_path,
        "--id",
        &project_id,
        "--destination",
        gedcom_path,
        "--apply",
        "--if-match",
        ged_etag,
        "--output",
        "json",
    ]);
    assert_eq!(status, 0);
    assert!(stderr.is_empty());
    assert_eq!(
        ged_applied["data"]["summary"]["skippedCustomRelationships"],
        4
    );
    assert_eq!(ged_applied["data"]["summary"]["skippedRelationTypes"], 6);
    assert!(gedcom_dest.is_file());
}

#[test]
fn project_update_and_exchange_preserve_display_style() {
    let data_dir = tempdir().expect("create CLI data directory");
    let data_path = data_dir.path().to_str().expect("UTF-8 path");
    let mut service = ApplicationService::open(database_path(data_dir.path())).expect("open core");
    let created = service
        .create_project_with_id(
            "project-styled-cli".to_owned(),
            NewProject {
                name: "CLI 风格家谱".to_owned(),
                description: "初始".to_owned(),
            },
        )
        .expect("create project");
    let rev = service.data_revision().expect("revision");
    service
        .update_project_value_if_revision(
            &created.id,
            &json!({
                "displayStyle": {
                    "theme": "studio",
                    "edgeRouting": "orthogonal"
                }
            }),
            rev,
        )
        .expect("set displayStyle");
    drop(service);

    let (status, preview, stderr) = run(&[
        "project",
        "update",
        "--data-dir",
        data_path,
        "--id",
        &created.id,
        "--name",
        "CLI 风格家谱（已改名）",
        "--output",
        "json",
    ]);
    assert_eq!(status, 0);
    assert!(stderr.is_empty());
    let etag = preview["data"]["etag"].as_str().expect("update etag");

    let (status, applied, stderr) = run(&[
        "project",
        "update",
        "--data-dir",
        data_path,
        "--id",
        &created.id,
        "--name",
        "CLI 风格家谱（已改名）",
        "--apply",
        "--if-match",
        etag,
        "--output",
        "json",
    ]);
    assert_eq!(status, 0);
    assert!(stderr.is_empty());
    assert_eq!(
        applied["data"]["record"]["displayStyle"],
        json!({ "theme": "studio", "edgeRouting": "orthogonal" })
    );

    let (status, listed, stderr) = run(&[
        "project",
        "list",
        "--data-dir",
        data_path,
        "--fields",
        "id,displayStyle",
        "--output",
        "json",
    ]);
    assert_eq!(status, 0);
    assert!(stderr.is_empty());
    assert_eq!(
        listed["data"][0]["displayStyle"],
        json!({ "theme": "studio", "edgeRouting": "orthogonal" })
    );

    let archive = data_dir.path().join("styled.blp");
    let archive_path = archive.to_str().expect("UTF-8 archive path");
    let (_, exp_preview, _) = run(&[
        "project",
        "export",
        "--data-dir",
        data_path,
        "--id",
        &created.id,
        "--destination",
        archive_path,
        "--output",
        "json",
    ]);
    let exp_etag = exp_preview["data"]["etag"].as_str().expect("export etag");
    let (status, _, stderr) = run(&[
        "project",
        "export",
        "--data-dir",
        data_path,
        "--id",
        &created.id,
        "--destination",
        archive_path,
        "--apply",
        "--if-match",
        exp_etag,
        "--output",
        "json",
    ]);
    assert_eq!(status, 0);
    assert!(stderr.is_empty());

    let import_dir = tempdir().expect("create import data directory");
    let import_path = import_dir.path().to_str().expect("UTF-8 import path");
    let (_, imp_preview, _) = run(&[
        "project",
        "import",
        "--data-dir",
        import_path,
        "--source",
        archive_path,
        "--output",
        "json",
    ]);
    let imp_etag = imp_preview["data"]["etag"].as_str().expect("import etag");
    let (status, imp_applied, stderr) = run(&[
        "project",
        "import",
        "--data-dir",
        import_path,
        "--source",
        archive_path,
        "--apply",
        "--if-match",
        imp_etag,
        "--output",
        "json",
    ]);
    assert_eq!(status, 0);
    assert!(stderr.is_empty());
    assert_eq!(
        imp_applied["data"]["record"]["displayStyle"],
        json!({ "theme": "studio", "edgeRouting": "orthogonal" })
    );
}
