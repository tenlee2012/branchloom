use std::collections::{BTreeMap, HashSet};
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use tempfile::NamedTempFile;
use time::{format_description::well_known::Rfc3339, OffsetDateTime};
use uuid::Uuid;

use crate::contract::{
    describe_resource, prepare_create_input, validate_record, validate_update_input,
};
use crate::core::duplicate::{primary_name, score_duplicate_candidates, DuplicateCandidate};
use crate::core::error::{CoreError, CoreResult};
use crate::core::project::{NewProject, ProjectPatch, ProjectRecord};
use crate::core::relation_type::{
    normalize_and_validate_relation_type, normalize_relation_type_name,
    normalize_relationship_endpoints, relationship_identity_key, PresetImportResult, RelationType,
    RelationTypeUsage,
};
use crate::gedcom::{
    export_gedcom, read_gedcom, summarize_gedcom_export, GedcomSummary, GEDCOM_EXTENSION,
};
use crate::project_format::{ProjectData, ProjectTree, ARCHIVE_EXTENSION};
use crate::storage::{DesktopRecordChange, NormalizedState, Resource, Storage};

mod person_merge;

pub use crate::storage::Resource as BusinessResource;
pub const SCHEMA_VERSION: i64 = crate::storage::CURRENT_SCHEMA_VERSION;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StateSnapshot {
    pub revision: i64,
    pub state: Option<NormalizedState>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LocalAttachmentResult {
    pub attachment: Value,
    pub link: Value,
    pub already_stored: bool,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportedAttachmentContent {
    pub name: String,
    pub mime_type: String,
    pub size: u64,
    pub content_hash: String,
    pub already_stored: bool,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GedcomImportResult {
    pub project: ProjectRecord,
    pub summary: GedcomSummary,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExistingProjectSummary {
    pub id: String,
    pub name: String,
    pub updated_at: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectArchivePreview {
    pub project_id: String,
    pub project_name: String,
    pub format_version: String,
    pub people: usize,
    pub relationships: usize,
    pub relation_types: usize,
    pub events: usize,
    pub attachments: usize,
    pub existing_project: Option<ExistingProjectSummary>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ManualSnapshotResult {
    pub snapshot: Value,
    pub revision: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlannedBatchAction {
    pub index: usize,
    pub resource: Resource,
    pub action: &'static str,
    pub id: String,
    pub declared_ref: Option<String>,
    pub record: Value,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PersonRelationshipBatchPlan {
    pub project_id: String,
    pub expected_revision: i64,
    pub actions: Vec<PlannedBatchAction>,
    pub reference_ids: BTreeMap<String, String>,
    pub high_risk: bool,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BatchApplyResult {
    pub change_set_id: String,
    pub revision: i64,
    pub records: Vec<Value>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DesktopMutationResult {
    pub result: Value,
    pub revision: i64,
}

pub struct ApplicationService {
    storage: Storage,
    data_directory: PathBuf,
    publications: crate::publication::Publications,
}

impl ApplicationService {
    pub fn inspect_schema(path: impl AsRef<Path>) -> CoreResult<i64> {
        Storage::inspect_schema(path)
    }

    pub fn open(path: impl AsRef<Path>) -> CoreResult<Self> {
        let path = path.as_ref();
        Ok(Self {
            storage: Storage::open(path)?,
            publications: Default::default(),
            data_directory: path
                .parent()
                .unwrap_or_else(|| Path::new("."))
                .to_path_buf(),
        })
    }

    pub fn schema_version(&self) -> CoreResult<i64> {
        self.storage.schema_version()
    }

    pub fn publication_request(
        &mut self,
        request: crate::publication::Request,
    ) -> CoreResult<Value> {
        use crate::publication::plan::invalid;
        self.get_project(&request.project_id)?;
        self.publications.invalidate(self.data_revision()?);
        match request.operation.as_str() {
            "context" => {
                let (revision, data) = self.storage.publication_snapshot(&request.project_id)?;
                let people = data
                    .collections
                    .get("people")
                    .into_iter()
                    .flatten()
                    .map(|person| json!({ "id": person["id"], "names": person["names"] }))
                    .collect::<Vec<_>>();
                Ok(json!({
                    "revision": revision,
                    "project": data.project,
                    "people": people,
                    "attachments": data.collections.get("attachments"),
                    "relationTypes": data.collections.get("relationTypes"),
                }))
            }
            "savePlan" | "deletePlan" => {
                let mut plans = self.get_project(&request.project_id)?.publication_plans;
                if request.operation == "savePlan" {
                    let plan = request.plan.ok_or_else(|| invalid("缺少编印方案"))?;
                    plan.validate()?;
                    plans.retain(|p| p["id"] != plan.id);
                    plans.push(serde_json::to_value(plan)?);
                } else {
                    let id = request.plan_id.ok_or_else(|| invalid("缺少方案 ID"))?;
                    if !plans.iter().any(|p| p["id"] == id) {
                        return Err(invalid("方案已不存在，请刷新后重试"));
                    }
                    plans.retain(|p| p["id"] != id);
                }
                self.update_project_value_if_revision(
                    &request.project_id,
                    &json!({"publicationPlans": plans}),
                    request
                        .expected_revision
                        .ok_or_else(|| invalid("缺少资料版本，请刷新后重试"))?,
                )?;
                Ok(json!({"revision": self.data_revision()?, "plans": plans}))
            }
            "start" => {
                let plan = request.plan.ok_or_else(|| invalid("缺少编印方案"))?;
                let (revision, data) = self.storage.publication_snapshot(&request.project_id)?;
                if request.expected_revision != Some(revision) {
                    return Err(invalid("资料已更新，请刷新后重新生成"));
                }
                let mut assets = BTreeMap::new();
                for attachment in data.collections.get("attachments").into_iter().flatten() {
                    let id = required_record_string(attachment, "id")?;
                    let hash = required_record_string(attachment, "contentHash")?;
                    if hash.len() != 64 || !hash.bytes().all(|byte| byte.is_ascii_hexdigit()) {
                        continue;
                    }
                    assets.insert(
                        id.to_owned(),
                        self.attachment_path(&request.project_id, hash)?,
                    );
                }
                self.publications
                    .start(request.project_id, revision, plan, data, assets)
            }
            "pdfInfo" => {
                let id = request
                    .attachment_id
                    .ok_or_else(|| invalid("缺少 PDF 附件 ID"))?;
                let attachment = self
                    .list_records(Resource::Attachment, &request.project_id)?
                    .into_iter()
                    .find(|a| a["id"] == id)
                    .ok_or_else(|| invalid("PDF 附件不存在"))?;
                let hash = required_record_string(&attachment, "contentHash")?;
                let bytes = crate::publication::read_asset(
                    &self.attachment_path(&request.project_id, hash)?,
                    hash,
                )?;
                let pdf = crate::publication::inspect_pdf(bytes)?;
                Ok(json!({"pages":pdf.pages().len()}))
            }
            _ => {
                let revision = self.data_revision()?;
                self.publications.request(&request, revision)
            }
        }
    }

    pub fn save_publication_pdf(
        &self,
        project_id: &str,
        job_id: &str,
        path: &Path,
    ) -> CoreResult<()> {
        self.get_project(project_id)?;
        self.publications
            .save(project_id, job_id, self.data_revision()?, path)
    }

    pub fn data_revision(&self) -> CoreResult<i64> {
        self.storage.data_revision()
    }

    pub fn list_projects(&self) -> CoreResult<Vec<ProjectRecord>> {
        self.storage.list_projects()
    }

    pub fn get_project(&self, id: &str) -> CoreResult<ProjectRecord> {
        self.storage.get_project(id)
    }

    pub fn create_project_with_id(
        &mut self,
        id: String,
        input: NewProject,
    ) -> CoreResult<ProjectRecord> {
        self.storage.create_project_with_id(id, input)
    }

    pub fn create_project_with_id_if_revision(
        &mut self,
        id: String,
        input: NewProject,
        expected_revision: i64,
    ) -> CoreResult<ProjectRecord> {
        self.storage
            .create_project_with_id_if_revision(id, input, expected_revision)
    }

    pub fn update_project(&mut self, id: &str, patch: ProjectPatch) -> CoreResult<ProjectRecord> {
        self.storage.update_project(id, patch)
    }

    pub fn update_project_if_revision(
        &mut self,
        id: &str,
        patch: ProjectPatch,
        expected_revision: i64,
    ) -> CoreResult<ProjectRecord> {
        self.storage
            .update_project_if_revision(id, patch, expected_revision)
    }

    pub fn update_project_value_if_revision(
        &mut self,
        id: &str,
        patch: &Value,
        expected_revision: i64,
    ) -> CoreResult<ProjectRecord> {
        self.storage
            .update_project_value_if_revision(id, patch, expected_revision)
    }

    pub fn apply_desktop_mutation_if_revision(
        &mut self,
        method: &str,
        args: &Value,
        expected_revision: i64,
    ) -> CoreResult<DesktopMutationResult> {
        let args = args.as_array().ok_or_else(|| {
            CoreError::Validation("desktop mutation args must be an array".to_owned())
        })?;
        let result = match method {
            "createProject" => {
                let input: NewProject = serde_json::from_value(mutation_arg(args, 0)?.clone())?;
                serde_json::to_value(self.create_project_with_id_if_revision(
                    Uuid::new_v4().to_string(),
                    input,
                    expected_revision,
                )?)?
            }
            "updateProject" => {
                let id = mutation_string_arg(args, 0)?;
                serde_json::to_value(self.update_project_value_if_revision(
                    id,
                    mutation_arg(args, 1)?,
                    expected_revision,
                )?)?
            }
            "deleteProject" => {
                self.delete_project_if_revision(mutation_string_arg(args, 0)?, expected_revision)?;
                Value::Null
            }
            "softDeletePerson" => {
                let id = mutation_string_arg(args, 0)?;
                let mut person =
                    self.get_record(Resource::Person, id)?
                        .ok_or_else(|| CoreError::NotFound {
                            entity: "person",
                            id: id.to_owned(),
                        })?;
                let timestamp = OffsetDateTime::now_utc().format(&Rfc3339)?;
                let object = person.as_object_mut().expect("person record is an object");
                object.insert("deletedAt".to_owned(), json!(timestamp));
                object.insert("updatedAt".to_owned(), json!(timestamp));
                self.save_desktop_records(
                    method,
                    &[(Resource::Person, person)],
                    expected_revision,
                )?;
                Value::Null
            }
            "savePersonWithRelationship" => {
                let mut person = mutation_arg(args, 0)?.clone();
                strip_runtime_media_record(Resource::Person, &mut person);
                let relationship = mutation_arg(args, 1)?.clone();
                let additional_relationships = match args.get(2) {
                    Some(value) => value.as_array().ok_or_else(|| {
                        CoreError::Validation("additional relationships must be an array".to_owned())
                    })?.as_slice(),
                    None => &[],
                };
                validate_record(Resource::Person, &person)?;
                let project_id = required_record_string(&person, "projectId")?;
                let person_id = required_record_string(&person, "id")?;
                if self.get_record(Resource::Person, person_id)?.is_some() {
                    return Err(CoreError::Validation(
                        "quick-add requires a new person id".to_owned(),
                    ));
                }
                self.validate_optional_record_reference(
                    "person",
                    &person,
                    "birthPlaceId",
                    Resource::Place,
                    project_id,
                )?;
                self.validate_optional_record_reference(
                    "person",
                    &person,
                    "deathPlaceId",
                    Resource::Place,
                    project_id,
                )?;
                self.validate_record_reference_array(
                    "person",
                    &person,
                    "sourceIds",
                    Resource::Source,
                    project_id,
                )?;
                let mut records = vec![(Resource::Person, person.clone())];
                let mut relationship_ids = HashSet::new();
                let relation_types = self.relation_types_by_id(project_id)?;
                let mut relationship_keys = self
                    .list_records(Resource::Relationship, project_id)?
                    .iter()
                    .map(|rel| {
                        let rt = rel
                            .get("relationTypeId")
                            .and_then(Value::as_str)
                            .and_then(|id| relation_types.get(id));
                        relationship_identity_key(rel, rt)
                    })
                    .collect::<CoreResult<HashSet<_>>>()?;
                let mut primary_relationship = None;
                for (entry_index, entry) in std::iter::once(&relationship)
                    .chain(additional_relationships)
                    .enumerate()
                {
                    let mut entry = entry.clone();
                    validate_record(Resource::Relationship, &entry)?;
                    if required_record_string(&entry, "projectId")? != project_id {
                        return Err(CoreError::Validation(
                            "person and relationship must belong to the same project".to_owned(),
                        ));
                    }
                    let rel_id = required_record_string(&entry, "id")?.to_owned();
                    if !relationship_ids.insert(rel_id.clone()) {
                        return Err(CoreError::Validation(
                            "quick-add relationship ids must be distinct".to_owned(),
                        ));
                    }
                    if self.get_record(Resource::Relationship, &rel_id)?.is_some() {
                        return Err(CoreError::Validation(
                            "quick-add requires a new relationship id".to_owned(),
                        ));
                    }
                    let rt = self.resolve_relationship_type(&entry, project_id, &relation_types)?;
                    normalize_relationship_endpoints(&mut entry, rt)?;
                    let from = required_record_string(&entry, "fromPersonId")?;
                    let to = required_record_string(&entry, "toPersonId")?;
                    if from != person_id && to != person_id {
                        return Err(CoreError::Validation(
                            "relationship must reference the new person".to_owned(),
                        ));
                    }
                    for endpoint in [from, to] {
                        if endpoint != person_id {
                            self.validate_same_project_reference(
                                "relationship",
                                Resource::Person,
                                endpoint,
                                project_id,
                            )?;
                        }
                    }
                    self.validate_optional_record_reference(
                        "relationship",
                        &entry,
                        "placeId",
                        Resource::Place,
                        project_id,
                    )?;
                    self.validate_record_reference_array(
                        "relationship",
                        &entry,
                        "sourceIds",
                        Resource::Source,
                        project_id,
                    )?;
                    let key = relationship_identity_key(&entry, rt)?;
                    if !relationship_keys.insert(key) {
                        return Err(CoreError::Validation(
                            "duplicate relationship already exists".to_owned(),
                        ));
                    }
                    if entry_index == 0 {
                        primary_relationship = Some(entry.clone());
                    }
                    records.push((Resource::Relationship, entry));
                }
                self.save_desktop_records(method, &records, expected_revision)?;
                json!({
                    "person": person,
                    "relationship": primary_relationship.unwrap_or(relationship)
                })
            }
            "saveOrganizationWithCareer" => {
                let organization = mutation_arg(args, 0)?.clone();
                let career = mutation_arg(args, 1)?.clone();
                let project_id = required_record_string(&organization, "projectId")?;
                if required_record_string(&career, "projectId")? != project_id {
                    return Err(CoreError::Validation(
                        "organization and career must belong to the same project".to_owned(),
                    ));
                }
                if career.get("organizationId").and_then(Value::as_str)
                    != Some(required_record_string(&organization, "id")?)
                {
                    return Err(CoreError::Validation(
                        "career must reference the saved organization".to_owned(),
                    ));
                }
                self.validate_desktop_record(Resource::Organization, &organization)?;
                self.validate_desktop_record_except_organization(&career)?;
                self.save_desktop_records(
                    method,
                    &[
                        (Resource::Organization, organization.clone()),
                        (Resource::Career, career.clone()),
                    ],
                    expected_revision,
                )?;
                json!({ "organization": organization, "career": career })
            }
            "saveCitationWithAttachmentLinks" => self.save_citation_with_links(
                mutation_arg(args, 0)?.clone(),
                mutation_arg(args, 1)?,
                expected_revision,
            )?,
            "saveAttachmentLink" => {
                let link = mutation_arg(args, 0)?.clone();
                self.validate_attachment_link(&link)?;
                let project_id = required_record_string(&link, "projectId")?.to_owned();
                let change = DesktopRecordChange {
                    collection: "attachmentLinks",
                    id: required_record_string(&link, "id")?.to_owned(),
                    project_id,
                    after: Some(link.clone()),
                };
                self.storage.apply_desktop_record_changes_if_revision(
                    method,
                    &[change],
                    expected_revision,
                )?;
                link
            }
            "createSnapshot" => {
                let project_id = mutation_string_arg(args, 0)?;
                let reason = mutation_string_arg(args, 1)?;
                let note = mutation_string_arg(args, 2)?;
                if reason != "manual" {
                    return Err(CoreError::Validation(
                        "only manual snapshots can be requested directly".to_owned(),
                    ));
                }
                self.create_manual_snapshot_if_revision(project_id, note, expected_revision)?
                    .snapshot
            }
            "savePerson" => self.save_desktop_record_result(
                method,
                Resource::Person,
                mutation_arg(args, 0)?.clone(),
                expected_revision,
            )?,
            "saveOrganization" => self.save_desktop_record_result(
                method,
                Resource::Organization,
                mutation_arg(args, 0)?.clone(),
                expected_revision,
            )?,
            "saveCareer" => self.save_desktop_record_result(
                method,
                Resource::Career,
                mutation_arg(args, 0)?.clone(),
                expected_revision,
            )?,
            "savePersonTitle" => self.save_desktop_record_result(
                method,
                Resource::Title,
                mutation_arg(args, 0)?.clone(),
                expected_revision,
            )?,
            "saveRelationship" => self.save_desktop_record_result(
                method,
                Resource::Relationship,
                mutation_arg(args, 0)?.clone(),
                expected_revision,
            )?,
            "saveEvent" => self.save_desktop_record_result(
                method,
                Resource::Event,
                mutation_arg(args, 0)?.clone(),
                expected_revision,
            )?,
            "savePlace" => self.save_desktop_record_result(
                method,
                Resource::Place,
                mutation_arg(args, 0)?.clone(),
                expected_revision,
            )?,
            "saveSource" => self.save_desktop_record_result(
                method,
                Resource::Source,
                mutation_arg(args, 0)?.clone(),
                expected_revision,
            )?,
            "saveCitation" => self.save_desktop_record_result(
                method,
                Resource::Citation,
                mutation_arg(args, 0)?.clone(),
                expected_revision,
            )?,
            "saveAttachment" => self.save_desktop_record_result(
                method,
                Resource::Attachment,
                mutation_arg(args, 0)?.clone(),
                expected_revision,
            )?,
            "deleteOrganization" => {
                self.delete_desktop_record(Resource::Organization, args, expected_revision)?
            }
            "deleteCareer" => {
                self.delete_desktop_record(Resource::Career, args, expected_revision)?
            }
            "deletePersonTitle" => {
                self.delete_desktop_record(Resource::Title, args, expected_revision)?
            }
            "deleteRelationship" => {
                self.delete_desktop_record(Resource::Relationship, args, expected_revision)?
            }
            "deleteEvent" => {
                self.delete_desktop_record(Resource::Event, args, expected_revision)?
            }
            "deletePlace" => {
                self.delete_desktop_record(Resource::Place, args, expected_revision)?
            }
            "deleteSource" => {
                self.delete_desktop_record(Resource::Source, args, expected_revision)?
            }
            "deleteCitation" => {
                self.delete_desktop_record(Resource::Citation, args, expected_revision)?
            }
            "deleteAttachment" => {
                self.delete_desktop_record(Resource::Attachment, args, expected_revision)?
            }
            "mergePeople" => {
                let input = serde_json::from_value(mutation_arg(args, 0)?.clone())?;
                return self.merge_people_if_revision(&input, expected_revision);
            }
            "cleanupProject" | "restoreSnapshot" | "resetDemo" | "undo" | "redo" => {
                return Err(CoreError::Validation(format!(
                    "{method} is disabled in managed storage until its Rust core implementation is available"
                )))
            }
            _ => {
                return Err(CoreError::Validation(format!(
                    "desktop mutation is not implemented in the Rust core: {method}"
                )))
            }
        };
        Ok(DesktopMutationResult {
            result,
            revision: self.data_revision()?,
        })
    }

    fn merge_people_if_revision(
        &mut self,
        input: &person_merge::PersonMergeInput,
        expected_revision: i64,
    ) -> CoreResult<DesktopMutationResult> {
        let actual = self.data_revision()?;
        if actual != expected_revision {
            return Err(CoreError::RevisionConflict {
                expected: expected_revision,
                actual,
            });
        }
        if input.keep_person_id == input.remove_person_id {
            return Err(CoreError::Validation(
                "Cannot merge a person into itself".to_owned(),
            ));
        }
        let find_person = |id: &str| {
            self.get_record(Resource::Person, id)?
                .ok_or_else(|| CoreError::NotFound {
                    entity: "person",
                    id: id.to_owned(),
                })
        };
        let keep = find_person(&input.keep_person_id)?;
        let remove = find_person(&input.remove_person_id)?;
        let project_id = required_record_string(&keep, "projectId")?;
        if required_record_string(&remove, "projectId")? != project_id {
            return Err(CoreError::Validation(
                "Merge people must belong to the same project".to_owned(),
            ));
        }
        if [&keep, &remove]
            .iter()
            .any(|person| !person["deletedAt"].is_null())
        {
            return Err(CoreError::Validation(
                "Deleted people cannot be merged".to_owned(),
            ));
        }

        let mut payload = self
            .storage
            .load_project_state_if_revision(project_id, expected_revision)?;
        sanitize_state_value(&mut payload);
        let timestamp = OffsetDateTime::now_utc().format(&Rfc3339)?;
        let plan = person_merge::plan(&payload, &keep, &remove, input, &timestamp)?;
        for change in &plan.changes {
            let Some(after) = &change.after else { continue };
            let resource = match change.collection {
                "people" => Resource::Person,
                "relationships" => Resource::Relationship,
                "events" => Resource::Event,
                "citations" => Resource::Citation,
                "careers" => Resource::Career,
                "personTitles" => Resource::Title,
                "attachmentLinks" => {
                    self.validate_attachment_link(after)?;
                    continue;
                }
                _ => continue,
            };
            self.validate_desktop_record(resource, after)?;
        }

        let note = format!("{} → {}", primary_name(&remove), primary_name(&keep));
        let snapshot = build_snapshot(&mut payload, project_id, "merge", &note, &timestamp)?;
        let revision = self.storage.apply_person_merge_if_revision(
            &plan.changes,
            &snapshot,
            &payload,
            expected_revision,
        )?;
        Ok(DesktopMutationResult {
            result: json!({
                "snapshot": snapshot,
                "retainedPerson": plan.retained_person,
                "removedPersonId": input.remove_person_id,
                "summary": plan.summary,
                "issues": [],
            }),
            revision,
        })
    }

    pub fn delete_project(&mut self, id: &str) -> CoreResult<()> {
        self.storage.delete_project(id)
    }

    pub fn delete_project_if_revision(
        &mut self,
        id: &str,
        expected_revision: i64,
    ) -> CoreResult<()> {
        self.storage
            .delete_project_if_revision(id, expected_revision)
    }

    pub fn project_delete_impact(&self, id: &str) -> CoreResult<Vec<Value>> {
        self.storage.project_delete_impact(id)
    }

    pub fn project_is_empty_for_replacement(&self, id: &str) -> CoreResult<bool> {
        self.storage.project_is_empty_for_replacement(id)
    }

    pub fn list_relation_types(&self, project_id: &str) -> CoreResult<Vec<RelationType>> {
        self.storage.list_relation_types(project_id)
    }

    pub fn get_relation_type(
        &self,
        project_id: &str,
        relation_type_id: &str,
    ) -> CoreResult<Option<RelationType>> {
        self.storage.get_relation_type(project_id, relation_type_id)
    }

    pub fn save_relation_type(
        &mut self,
        relation_type: RelationType,
        expected_revision: Option<i64>,
    ) -> CoreResult<RelationType> {
        let (saved, _) = self.storage.save_relation_type_with_change_set(
            relation_type,
            expected_revision,
            "desktop",
        )?;
        Ok(saved)
    }

    pub fn save_relation_type_from_cli_if_revision(
        &mut self,
        relation_type: RelationType,
        expected_revision: i64,
    ) -> CoreResult<(RelationType, String)> {
        self.storage.save_relation_type_with_change_set(
            relation_type,
            Some(expected_revision),
            "cli",
        )
    }

    pub fn delete_relation_type(
        &mut self,
        project_id: &str,
        relation_type_id: &str,
    ) -> CoreResult<()> {
        self.storage.delete_relation_type_with_change_set(
            project_id,
            relation_type_id,
            None,
            "desktop",
        )?;
        Ok(())
    }

    pub fn delete_relation_type_if_revision(
        &mut self,
        project_id: &str,
        relation_type_id: &str,
        expected_revision: i64,
    ) -> CoreResult<()> {
        self.storage.delete_relation_type_with_change_set(
            project_id,
            relation_type_id,
            Some(expected_revision),
            "desktop",
        )?;
        Ok(())
    }

    pub fn delete_relation_type_from_cli_if_revision(
        &mut self,
        project_id: &str,
        relation_type_id: &str,
        expected_revision: i64,
    ) -> CoreResult<String> {
        self.storage.delete_relation_type_with_change_set(
            project_id,
            relation_type_id,
            Some(expected_revision),
            "cli",
        )
    }

    pub fn get_relation_type_usage(
        &self,
        project_id: &str,
        relation_type_id: &str,
    ) -> CoreResult<RelationTypeUsage> {
        self.storage
            .get_relation_type_usage(project_id, relation_type_id)
    }

    pub fn import_relation_type_preset(
        &mut self,
        project_id: &str,
        preset_key: &str,
    ) -> CoreResult<PresetImportResult> {
        let (result, _) = self
            .storage
            .import_relation_type_preset_with_change_set(project_id, preset_key, None, "desktop")?;
        Ok(result)
    }

    pub fn import_relation_type_preset_if_revision(
        &mut self,
        project_id: &str,
        preset_key: &str,
        expected_revision: i64,
    ) -> CoreResult<PresetImportResult> {
        let (result, _) = self.storage.import_relation_type_preset_with_change_set(
            project_id,
            preset_key,
            Some(expected_revision),
            "desktop",
        )?;
        Ok(result)
    }

    pub fn import_relation_type_preset_from_cli_if_revision(
        &mut self,
        project_id: &str,
        preset_key: &str,
        expected_revision: i64,
    ) -> CoreResult<(PresetImportResult, String)> {
        self.storage.import_relation_type_preset_with_change_set(
            project_id,
            preset_key,
            Some(expected_revision),
            "cli",
        )
    }

    fn relation_types_by_id(&self, project_id: &str) -> CoreResult<BTreeMap<String, RelationType>> {
        Ok(self
            .storage
            .list_relation_types(project_id)?
            .into_iter()
            .map(|rt| (rt.id.clone(), rt))
            .collect())
    }

    fn resolve_relationship_type<'a>(
        &self,
        relationship: &Value,
        project_id: &str,
        relation_types: &'a BTreeMap<String, RelationType>,
    ) -> CoreResult<Option<&'a RelationType>> {
        let category = required_record_string(relationship, "category")?;
        let kind = required_record_string(relationship, "type")?;
        if kind != "custom" {
            return Ok(None);
        }
        let rt_id = required_record_string(relationship, "relationTypeId")?;
        let rt = relation_types.get(rt_id).ok_or_else(|| {
            CoreError::Validation(format!(
                "relationship references missing relation-type in project {project_id}: {rt_id}"
            ))
        })?;
        if rt.topology.as_str() != category {
            return Err(CoreError::Validation(format!(
                "relationship category '{category}' does not match relationType topology '{}'",
                rt.topology.as_str()
            )));
        }
        Ok(Some(rt))
    }

    fn ensure_unique_relationship(
        &self,
        relationship: &Value,
        project_id: &str,
        relation_types: &BTreeMap<String, RelationType>,
    ) -> CoreResult<()> {
        let rt = self.resolve_relationship_type(relationship, project_id, relation_types)?;
        let target_key = relationship_identity_key(relationship, rt)?;
        let target_id = relationship.get("id").and_then(Value::as_str);
        for existing in self.list_records(Resource::Relationship, project_id)? {
            if target_id.is_some() && existing.get("id").and_then(Value::as_str) == target_id {
                continue;
            }
            let existing_rt = existing
                .get("relationTypeId")
                .and_then(Value::as_str)
                .and_then(|id| relation_types.get(id));
            if relationship_identity_key(&existing, existing_rt)? == target_key {
                return Err(CoreError::Validation(
                    "duplicate relationship already exists".to_owned(),
                ));
            }
        }
        Ok(())
    }

    pub fn list_records(&self, resource: Resource, project_id: &str) -> CoreResult<Vec<Value>> {
        self.storage
            .list_records(resource, project_id)
            .map(|mut records| {
                if resource == Resource::Person {
                    records
                        .iter_mut()
                        .for_each(strip_removed_person_name_fields);
                }
                records
            })
    }

    pub fn list_duplicate_candidates(
        &self,
        project_id: &str,
    ) -> CoreResult<Vec<DuplicateCandidate>> {
        self.get_project(project_id)?;
        Ok(score_duplicate_candidates(
            &self.list_records(Resource::Person, project_id)?,
            &self.list_records(Resource::Relationship, project_id)?,
            &self.list_records(Resource::Citation, project_id)?,
            &self.list_records(Resource::Event, project_id)?,
            &self.list_records(Resource::Place, project_id)?,
            &self.list_records(Resource::Source, project_id)?,
        ))
    }

    pub fn describe_resource(&self, resource: Resource) -> Value {
        describe_resource(resource)
    }

    pub fn prepare_create_record(&self, resource: Resource, input: &Value) -> CoreResult<Value> {
        prepare_create_input(resource, input)
    }

    pub fn plan_person_relationship_batch(
        &self,
        project_id: &str,
        input: &Value,
    ) -> CoreResult<PersonRelationshipBatchPlan> {
        self.get_project(project_id)?;
        let root = input
            .as_object()
            .ok_or_else(|| CoreError::Validation("batch input must be an object".to_owned()))?;
        let unknown_root = root
            .keys()
            .filter(|key| key.as_str() != "actions")
            .cloned()
            .collect::<Vec<_>>();
        if !unknown_root.is_empty() {
            return Err(CoreError::Validation(format!(
                "unknown batch fields: {}",
                unknown_root.join(", ")
            )));
        }
        let actions = root
            .get("actions")
            .and_then(Value::as_array)
            .ok_or_else(|| CoreError::Validation("batch.actions must be an array".to_owned()))?;
        if actions.is_empty() || actions.len() > 100 {
            return Err(CoreError::Validation(
                "batch.actions must contain between 1 and 100 actions".to_owned(),
            ));
        }

        let expected_revision = self.data_revision()?;
        let relation_types = self.relation_types_by_id(project_id)?;
        let mut reference_ids = BTreeMap::new();
        let mut known_people = self
            .list_records(Resource::Person, project_id)?
            .into_iter()
            .filter_map(|person| person.get("id").and_then(Value::as_str).map(str::to_owned))
            .collect::<HashSet<_>>();
        let mut relationship_keys = self
            .list_records(Resource::Relationship, project_id)?
            .iter()
            .map(|rel| {
                let rt = rel
                    .get("relationTypeId")
                    .and_then(Value::as_str)
                    .and_then(|id| relation_types.get(id));
                relationship_identity_key(rel, rt)
            })
            .collect::<CoreResult<HashSet<_>>>()?;
        let mut planned = Vec::with_capacity(actions.len());

        for (index, raw_action) in actions.iter().enumerate() {
            let location = format!("batch.actions[{index}]");
            let action_object = raw_action
                .as_object()
                .ok_or_else(|| CoreError::Validation(format!("{location} must be an object")))?;
            let unknown = action_object
                .keys()
                .filter(|key| !matches!(key.as_str(), "resource" | "action" | "ref" | "payload"))
                .cloned()
                .collect::<Vec<_>>();
            if !unknown.is_empty() {
                return Err(CoreError::Validation(format!(
                    "{location} has unknown fields: {}",
                    unknown.join(", ")
                )));
            }
            let resource_name = action_object
                .get("resource")
                .and_then(Value::as_str)
                .ok_or_else(|| {
                    CoreError::Validation(format!("{location}.resource must be a string"))
                })?;
            let action_name = action_object
                .get("action")
                .and_then(Value::as_str)
                .ok_or_else(|| {
                    CoreError::Validation(format!("{location}.action must be a string"))
                })?;
            let (resource, canonical_action) = match (resource_name, action_name) {
                ("person", "create") => (Resource::Person, "create"),
                ("relationship", "add") => (Resource::Relationship, "add"),
                _ => {
                    return Err(CoreError::Validation(format!(
                        "{location} supports only person/create and relationship/add"
                    )))
                }
            };
            let declared_ref = action_object
                .get("ref")
                .map(|value| {
                    let value = value.as_str().ok_or_else(|| {
                        CoreError::Validation(format!("{location}.ref must be a string"))
                    })?;
                    let value = value.trim();
                    if value.is_empty() {
                        return Err(CoreError::Validation(format!(
                            "{location}.ref must not be empty"
                        )));
                    }
                    if reference_ids.contains_key(value) {
                        return Err(CoreError::Validation(format!(
                            "{location}.ref duplicates an earlier ref: {value}"
                        )));
                    }
                    Ok(value.to_owned())
                })
                .transpose()?;
            let mut payload = action_object
                .get("payload")
                .cloned()
                .ok_or_else(|| CoreError::Validation(format!("{location}.payload is required")))?;
            resolve_batch_references(&mut payload, &reference_ids, &location)?;
            let mut record = prepare_create_input(resource, &payload)
                .map_err(|error| CoreError::Validation(format!("{location}.payload: {error}")))?;
            let id = batch_action_id(project_id, input, expected_revision, index, resource);
            let object = record.as_object_mut().ok_or_else(|| {
                CoreError::Validation(format!("{location}.payload must be an object"))
            })?;
            object.insert("id".to_owned(), json!(id));
            object.insert("projectId".to_owned(), json!(project_id));
            validate_record(resource, &record)
                .map_err(|error| CoreError::Validation(format!("{location}.payload: {error}")))?;

            if resource == Resource::Person {
                known_people.insert(id.clone());
            } else {
                let rt = self
                    .resolve_relationship_type(&record, project_id, &relation_types)
                    .map_err(|error| {
                        CoreError::Validation(format!("{location}.payload: {error}"))
                    })?;
                normalize_relationship_endpoints(&mut record, rt)?;
                self.validate_batch_relationship_references(
                    &record,
                    project_id,
                    &known_people,
                    &location,
                )?;
                let key = relationship_identity_key(&record, rt)?;
                if !relationship_keys.insert(key) {
                    return Err(CoreError::Validation(format!(
                        "{location} duplicates an existing or earlier relationship"
                    )));
                }
            }
            if let Some(reference) = &declared_ref {
                reference_ids.insert(reference.clone(), id.clone());
            }
            planned.push(PlannedBatchAction {
                index,
                resource,
                action: canonical_action,
                id,
                declared_ref,
                record,
            });
        }

        let high_risk = planned.len() > 10
            || planned
                .iter()
                .any(|action| action.resource == Resource::Relationship);
        Ok(PersonRelationshipBatchPlan {
            project_id: project_id.to_owned(),
            expected_revision,
            actions: planned,
            reference_ids,
            high_risk,
        })
    }

    pub fn apply_person_relationship_batch(
        &mut self,
        plan: &PersonRelationshipBatchPlan,
    ) -> CoreResult<BatchApplyResult> {
        self.validate_person_relationship_batch_plan(plan)?;
        let timestamp = OffsetDateTime::now_utc().format(&Rfc3339)?;
        let mut records = Vec::with_capacity(plan.actions.len());
        let mut storage_records = Vec::with_capacity(plan.actions.len());
        for action in &plan.actions {
            let mut record = action.record.clone();
            record
                .as_object_mut()
                .expect("planned batch records are objects")
                .insert("updatedAt".to_owned(), json!(timestamp));
            storage_records.push((action.resource, action.action, record.clone()));
            records.push(record);
        }
        let (change_set_id, revision) = self.storage.insert_cli_batch_if_revision(
            &plan.project_id,
            &storage_records,
            plan.expected_revision,
        )?;
        Ok(BatchApplyResult {
            change_set_id,
            revision,
            records,
        })
    }

    fn validate_person_relationship_batch_plan(
        &self,
        plan: &PersonRelationshipBatchPlan,
    ) -> CoreResult<()> {
        if plan.actions.is_empty() || plan.actions.len() > 100 {
            return Err(CoreError::Validation(
                "batch must contain between 1 and 100 actions".to_owned(),
            ));
        }
        self.get_project(&plan.project_id)?;
        let relation_types = self.relation_types_by_id(&plan.project_id)?;
        let mut known_people = self
            .list_records(Resource::Person, &plan.project_id)?
            .into_iter()
            .filter_map(|person| person.get("id").and_then(Value::as_str).map(str::to_owned))
            .collect::<HashSet<_>>();
        let mut relationship_keys = self
            .list_records(Resource::Relationship, &plan.project_id)?
            .iter()
            .map(|rel| {
                let rt = rel
                    .get("relationTypeId")
                    .and_then(Value::as_str)
                    .and_then(|id| relation_types.get(id));
                relationship_identity_key(rel, rt)
            })
            .collect::<CoreResult<HashSet<_>>>()?;
        let mut declared_refs = BTreeMap::new();
        for (index, action) in plan.actions.iter().enumerate() {
            let location = format!("batch.actions[{index}]");
            if action.index != index
                || !matches!(
                    (action.resource, action.action),
                    (Resource::Person, "create") | (Resource::Relationship, "add")
                )
            {
                return Err(CoreError::Validation(format!(
                    "{location} is not a supported batch action"
                )));
            }
            if action.record.get("id").and_then(Value::as_str) != Some(action.id.as_str())
                || action.record.get("projectId").and_then(Value::as_str)
                    != Some(plan.project_id.as_str())
            {
                return Err(CoreError::Validation(format!(
                    "{location} target identity does not match its record"
                )));
            }
            validate_record(action.resource, &action.record)
                .map_err(|error| CoreError::Validation(format!("{location}.payload: {error}")))?;
            if action.resource == Resource::Person {
                known_people.insert(action.id.clone());
            } else {
                let rt = self
                    .resolve_relationship_type(&action.record, &plan.project_id, &relation_types)
                    .map_err(|error| {
                        CoreError::Validation(format!("{location}.payload: {error}"))
                    })?;
                self.validate_batch_relationship_references(
                    &action.record,
                    &plan.project_id,
                    &known_people,
                    &location,
                )?;
                if !relationship_keys.insert(relationship_identity_key(&action.record, rt)?) {
                    return Err(CoreError::Validation(format!(
                        "{location} duplicates an existing or earlier relationship"
                    )));
                }
            }
            if let Some(reference) = &action.declared_ref {
                if declared_refs
                    .insert(reference.clone(), action.id.clone())
                    .is_some()
                {
                    return Err(CoreError::Validation(format!(
                        "{location}.ref duplicates an earlier ref: {reference}"
                    )));
                }
            }
        }
        if declared_refs != plan.reference_ids {
            return Err(CoreError::Validation(
                "batch ref map does not match the planned actions".to_owned(),
            ));
        }
        Ok(())
    }

    fn validate_batch_relationship_references(
        &self,
        relationship: &Value,
        project_id: &str,
        known_people: &HashSet<String>,
        location: &str,
    ) -> CoreResult<()> {
        for field in ["fromPersonId", "toPersonId"] {
            let id = relationship
                .get(field)
                .and_then(Value::as_str)
                .expect("batch relationship IDs validated");
            if !known_people.contains(id) {
                return Err(CoreError::Validation(format!(
                    "{location}.payload.{field} references a missing or later person: {id}"
                )));
            }
        }
        if let Some(place_id) = relationship.get("placeId").and_then(Value::as_str) {
            self.validate_same_project_reference(
                "relationship",
                Resource::Place,
                place_id,
                project_id,
            )?;
        }
        for source_id in relationship
            .get("sourceIds")
            .and_then(Value::as_array)
            .expect("batch relationship sourceIds validated")
            .iter()
            .map(|value| value.as_str().expect("batch source ID validated"))
        {
            self.validate_same_project_reference(
                "relationship",
                Resource::Source,
                source_id,
                project_id,
            )?;
        }
        Ok(())
    }

    pub fn validate_update_record_input(
        &self,
        resource: Resource,
        input: &Value,
    ) -> CoreResult<()> {
        validate_update_input(resource, input)
    }

    pub fn validate_record(&self, resource: Resource, record: &Value) -> CoreResult<()> {
        validate_record(resource, record)?;
        match resource {
            Resource::Event => self.validate_event_references(record)?,
            Resource::Relationship => self.validate_relationship_references(record)?,
            Resource::Citation => self.validate_citation_references(record)?,
            _ => {}
        }
        Ok(())
    }

    fn validate_event_references(&self, event: &Value) -> CoreResult<()> {
        let project_id = event
            .get("projectId")
            .and_then(Value::as_str)
            .ok_or_else(|| CoreError::Validation("event.projectId is required".to_owned()))?;
        for person_id in event
            .get("participantIds")
            .and_then(Value::as_array)
            .expect("event participantIds validated")
            .iter()
            .map(|value| value.as_str().expect("event participant id validated"))
        {
            self.validate_same_project_reference("event", Resource::Person, person_id, project_id)?;
        }
        if let Some(place_id) = event.get("placeId").and_then(Value::as_str) {
            self.validate_same_project_reference("event", Resource::Place, place_id, project_id)?;
        }
        for source_id in event
            .get("sourceIds")
            .and_then(Value::as_array)
            .expect("event sourceIds validated")
            .iter()
            .map(|value| value.as_str().expect("event source id validated"))
        {
            self.validate_same_project_reference("event", Resource::Source, source_id, project_id)?;
        }
        Ok(())
    }

    fn validate_relationship_references(&self, relationship: &Value) -> CoreResult<()> {
        let project_id = relationship
            .get("projectId")
            .and_then(Value::as_str)
            .ok_or_else(|| {
                CoreError::Validation("relationship.projectId is required".to_owned())
            })?;
        for field in ["fromPersonId", "toPersonId"] {
            let person_id = relationship
                .get(field)
                .and_then(Value::as_str)
                .expect("relationship person id validated");
            self.validate_same_project_reference(
                "relationship",
                Resource::Person,
                person_id,
                project_id,
            )?;
        }
        if relationship.get("type").and_then(Value::as_str) == Some("custom") {
            let relation_type_id = required_record_string(relationship, "relationTypeId")?;
            let relation_type = self
                .storage
                .get_relation_type(project_id, relation_type_id)?
                .ok_or_else(|| {
                    CoreError::Validation(format!(
                        "relationship references missing relation-type: {relation_type_id}"
                    ))
                })?;
            let category = required_record_string(relationship, "category")?;
            if relation_type.topology.as_str() != category {
                return Err(CoreError::Validation(format!(
                    "relationship category '{category}' does not match relationType topology '{}'",
                    relation_type.topology.as_str()
                )));
            }
        }
        if let Some(place_id) = relationship.get("placeId").and_then(Value::as_str) {
            self.validate_same_project_reference(
                "relationship",
                Resource::Place,
                place_id,
                project_id,
            )?;
        }
        for source_id in relationship
            .get("sourceIds")
            .and_then(Value::as_array)
            .expect("relationship sourceIds validated")
            .iter()
            .map(|value| value.as_str().expect("relationship source id validated"))
        {
            self.validate_same_project_reference(
                "relationship",
                Resource::Source,
                source_id,
                project_id,
            )?;
        }
        Ok(())
    }

    fn validate_citation_references(&self, citation: &Value) -> CoreResult<()> {
        let project_id = citation
            .get("projectId")
            .and_then(Value::as_str)
            .ok_or_else(|| CoreError::Validation("citation.projectId is required".to_owned()))?;
        let source_id = citation
            .get("sourceId")
            .and_then(Value::as_str)
            .expect("citation source id validated");
        self.validate_same_project_reference("citation", Resource::Source, source_id, project_id)?;
        let target_type = citation
            .get("targetType")
            .and_then(Value::as_str)
            .expect("citation target type validated");
        let target_resource = Resource::parse(target_type).expect("citation target type validated");
        let target_id = citation
            .get("targetId")
            .and_then(Value::as_str)
            .expect("citation target id validated");
        self.validate_same_project_reference("citation", target_resource, target_id, project_id)
    }

    fn validate_same_project_reference(
        &self,
        owner: &str,
        resource: Resource,
        id: &str,
        project_id: &str,
    ) -> CoreResult<()> {
        let record = self.storage.get_record(resource, id)?.ok_or_else(|| {
            CoreError::Validation(format!(
                "{owner} references missing {}: {id}",
                resource.as_str()
            ))
        })?;
        if record.get("projectId").and_then(Value::as_str) != Some(project_id) {
            return Err(CoreError::Validation(format!(
                "{owner} references {} from another project: {id}",
                resource.as_str()
            )));
        }
        Ok(())
    }

    pub fn get_record(&self, resource: Resource, id: &str) -> CoreResult<Option<Value>> {
        self.storage.get_record(resource, id).map(|record| {
            record.map(|mut value| {
                if resource == Resource::Person {
                    strip_removed_person_name_fields(&mut value);
                }
                value
            })
        })
    }

    pub fn put_record(
        &mut self,
        resource: Resource,
        id: &str,
        project_id: &str,
        data: &Value,
    ) -> CoreResult<()> {
        self.storage.put_record(resource, id, project_id, data)
    }

    pub fn put_record_if_revision(
        &mut self,
        resource: Resource,
        id: &str,
        project_id: &str,
        data: &Value,
        expected_revision: i64,
    ) -> CoreResult<()> {
        self.storage
            .put_record_if_revision(resource, id, project_id, data, expected_revision)
    }

    pub fn put_record_from_cli_if_revision(
        &mut self,
        resource: Resource,
        id: &str,
        project_id: &str,
        data: &Value,
        expected_revision: i64,
    ) -> CoreResult<String> {
        if resource == Resource::RelationType {
            let mut value = data.clone();
            if let Some(object) = value.as_object_mut() {
                object.insert("id".to_owned(), json!(id));
                object.insert("projectId".to_owned(), json!(project_id));
            }
            let relation_type: RelationType = serde_json::from_value(value)?;
            let (_, change_set_id) =
                self.save_relation_type_from_cli_if_revision(relation_type, expected_revision)?;
            return Ok(change_set_id);
        }
        let mut normalized = data.clone();
        self.validate_record(resource, &normalized)?;
        if resource == Resource::Relationship {
            let relation_types = self.relation_types_by_id(project_id)?;
            let rt = self.resolve_relationship_type(&normalized, project_id, &relation_types)?;
            normalize_relationship_endpoints(&mut normalized, rt)?;
            self.ensure_unique_relationship(&normalized, project_id, &relation_types)?;
        }
        self.storage.put_record_with_change_set_if_revision(
            resource,
            id,
            project_id,
            &normalized,
            expected_revision,
            "cli",
        )
    }

    pub fn delete_record(&mut self, resource: Resource, id: &str) -> CoreResult<()> {
        self.storage.delete_record(resource, id)
    }

    pub fn record_delete_impact(&self, resource: Resource, id: &str) -> CoreResult<Vec<Value>> {
        self.storage.record_delete_impact(resource, id)
    }

    pub fn delete_record_if_revision(
        &mut self,
        resource: Resource,
        id: &str,
        expected_revision: i64,
    ) -> CoreResult<()> {
        self.storage
            .delete_record_if_revision(resource, id, expected_revision)
    }

    pub fn delete_record_from_cli_if_revision(
        &mut self,
        resource: Resource,
        id: &str,
        project_id: &str,
        expected_revision: i64,
    ) -> CoreResult<String> {
        if resource == Resource::RelationType {
            return self.delete_relation_type_from_cli_if_revision(
                project_id,
                id,
                expected_revision,
            );
        }
        self.storage.delete_record_with_change_set_if_revision(
            resource,
            id,
            project_id,
            expected_revision,
            "cli",
        )
    }

    fn save_desktop_record_result(
        &mut self,
        operation: &str,
        resource: Resource,
        mut record: Value,
        expected_revision: i64,
    ) -> CoreResult<Value> {
        strip_runtime_media_record(resource, &mut record);
        self.validate_desktop_record(resource, &record)?;
        if resource == Resource::Relationship {
            let project_id = required_record_string(&record, "projectId")?.to_owned();
            let relation_types = self.relation_types_by_id(&project_id)?;
            let rt = self.resolve_relationship_type(&record, &project_id, &relation_types)?;
            normalize_relationship_endpoints(&mut record, rt)?;
            self.ensure_unique_relationship(&record, &project_id, &relation_types)?;
        }
        self.save_desktop_records(operation, &[(resource, record.clone())], expected_revision)?;
        Ok(record)
    }

    fn save_desktop_records(
        &mut self,
        operation: &str,
        records: &[(Resource, Value)],
        expected_revision: i64,
    ) -> CoreResult<i64> {
        let changes = records
            .iter()
            .map(|(resource, record)| {
                Ok(DesktopRecordChange {
                    collection: desktop_collection(*resource),
                    id: required_record_string(record, "id")?.to_owned(),
                    project_id: required_record_string(record, "projectId")?.to_owned(),
                    after: Some(record.clone()),
                })
            })
            .collect::<CoreResult<Vec<_>>>()?;
        self.storage.apply_desktop_record_changes_if_revision(
            operation,
            &changes,
            expected_revision,
        )
    }

    fn delete_desktop_record(
        &mut self,
        resource: Resource,
        args: &[Value],
        expected_revision: i64,
    ) -> CoreResult<Value> {
        self.delete_record_if_revision(resource, mutation_string_arg(args, 0)?, expected_revision)?;
        Ok(Value::Null)
    }

    fn validate_desktop_record(&self, resource: Resource, record: &Value) -> CoreResult<()> {
        let id = required_record_string(record, "id")?;
        let project_id = required_record_string(record, "projectId")?;
        self.get_project(project_id)?;
        if let Some(existing) = self.get_record(resource, id)? {
            if existing.get("projectId").and_then(Value::as_str) != Some(project_id) {
                return Err(CoreError::Validation(format!(
                    "{} cannot move between projects",
                    resource.as_str()
                )));
            }
        }
        match resource {
            Resource::Person
            | Resource::Relationship
            | Resource::Event
            | Resource::Source
            | Resource::Citation
            | Resource::Place => self.validate_record(resource, record)?,
            _ => {}
        }
        match resource {
            Resource::Person => {
                self.validate_optional_record_reference(
                    "person",
                    record,
                    "birthPlaceId",
                    Resource::Place,
                    project_id,
                )?;
                self.validate_optional_record_reference(
                    "person",
                    record,
                    "deathPlaceId",
                    Resource::Place,
                    project_id,
                )?;
                self.validate_record_reference_array(
                    "person",
                    record,
                    "sourceIds",
                    Resource::Source,
                    project_id,
                )?;
            }
            Resource::Organization => {
                if record.get("parentId").and_then(Value::as_str) == Some(id) {
                    return Err(CoreError::Validation(
                        "organization cannot be its own parent".to_owned(),
                    ));
                }
                self.validate_optional_record_reference(
                    "organization",
                    record,
                    "parentId",
                    Resource::Organization,
                    project_id,
                )?;
                self.validate_optional_record_reference(
                    "organization",
                    record,
                    "placeId",
                    Resource::Place,
                    project_id,
                )?;
                self.validate_record_reference_array(
                    "organization",
                    record,
                    "sourceIds",
                    Resource::Source,
                    project_id,
                )?;
            }
            Resource::Career => self.validate_desktop_record_except_organization(record)?,
            Resource::Title => {
                self.validate_required_record_reference(
                    "title",
                    record,
                    "personId",
                    Resource::Person,
                    project_id,
                )?;
                self.validate_optional_record_reference(
                    "title",
                    record,
                    "placeId",
                    Resource::Place,
                    project_id,
                )?;
                self.validate_optional_record_reference(
                    "title",
                    record,
                    "grantedByPersonId",
                    Resource::Person,
                    project_id,
                )?;
                self.validate_record_reference_array(
                    "title",
                    record,
                    "sourceIds",
                    Resource::Source,
                    project_id,
                )?;
            }
            Resource::Place => {
                if record.get("parentId").and_then(Value::as_str) == Some(id) {
                    return Err(CoreError::Validation(
                        "place cannot be its own parent".to_owned(),
                    ));
                }
                self.validate_optional_record_reference(
                    "place",
                    record,
                    "parentId",
                    Resource::Place,
                    project_id,
                )?;
            }
            Resource::Attachment => {
                let size = record.get("size").and_then(Value::as_u64).ok_or_else(|| {
                    CoreError::Validation(
                        "attachment.size must be a non-negative integer".to_owned(),
                    )
                })?;
                let _ = size;
            }
            _ => {}
        }
        Ok(())
    }

    fn validate_desktop_record_except_organization(&self, record: &Value) -> CoreResult<()> {
        let project_id = required_record_string(record, "projectId")?;
        self.validate_required_record_reference(
            "career",
            record,
            "personId",
            Resource::Person,
            project_id,
        )?;
        self.validate_optional_record_reference(
            "career",
            record,
            "jurisdictionPlaceId",
            Resource::Place,
            project_id,
        )?;
        self.validate_optional_record_reference(
            "career",
            record,
            "appointedByPersonId",
            Resource::Person,
            project_id,
        )?;
        self.validate_record_reference_array(
            "career",
            record,
            "sourceIds",
            Resource::Source,
            project_id,
        )
    }

    fn validate_required_record_reference(
        &self,
        owner: &str,
        record: &Value,
        field: &str,
        resource: Resource,
        project_id: &str,
    ) -> CoreResult<()> {
        let id = required_record_string(record, field)?;
        self.validate_same_project_reference(owner, resource, id, project_id)
    }

    fn validate_optional_record_reference(
        &self,
        owner: &str,
        record: &Value,
        field: &str,
        resource: Resource,
        project_id: &str,
    ) -> CoreResult<()> {
        if let Some(id) = record.get(field).and_then(Value::as_str) {
            self.validate_same_project_reference(owner, resource, id, project_id)?;
        }
        Ok(())
    }

    fn validate_record_reference_array(
        &self,
        owner: &str,
        record: &Value,
        field: &str,
        resource: Resource,
        project_id: &str,
    ) -> CoreResult<()> {
        for id in record
            .get(field)
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            let id = id.as_str().ok_or_else(|| {
                CoreError::Validation(format!("{owner}.{field} values must be strings"))
            })?;
            self.validate_same_project_reference(owner, resource, id, project_id)?;
        }
        Ok(())
    }

    fn validate_attachment_link(&self, link: &Value) -> CoreResult<()> {
        let project_id = required_record_string(link, "projectId")?;
        self.validate_required_record_reference(
            "attachment link",
            link,
            "attachmentId",
            Resource::Attachment,
            project_id,
        )?;
        let target_type = required_record_string(link, "targetType")?;
        let target_id = required_record_string(link, "targetId")?;
        if target_type == "project" {
            if target_id != project_id {
                return Err(CoreError::Validation(
                    "attachment link project target must match projectId".to_owned(),
                ));
            }
            self.get_project(project_id)?;
            return Ok(());
        }
        let resource = Resource::parse(target_type)
            .filter(|resource| *resource != Resource::RelationType)
            .ok_or_else(|| {
                CoreError::Validation(format!("unsupported attachment target type: {target_type}"))
            })?;
        self.validate_same_project_reference("attachment link", resource, target_id, project_id)
    }

    fn save_citation_with_links(
        &mut self,
        citation: Value,
        attachment_ids: &Value,
        expected_revision: i64,
    ) -> CoreResult<Value> {
        self.validate_desktop_record(Resource::Citation, &citation)?;
        let project_id = required_record_string(&citation, "projectId")?.to_owned();
        let citation_id = required_record_string(&citation, "id")?.to_owned();
        let selected = attachment_ids
            .as_array()
            .ok_or_else(|| CoreError::Validation("attachmentIds must be an array".to_owned()))?
            .iter()
            .map(|value| {
                value.as_str().map(str::to_owned).ok_or_else(|| {
                    CoreError::Validation("attachmentIds values must be strings".to_owned())
                })
            })
            .collect::<CoreResult<HashSet<_>>>()?;
        for attachment_id in &selected {
            self.validate_same_project_reference(
                "citation",
                Resource::Attachment,
                attachment_id,
                &project_id,
            )?;
        }
        let state = self
            .load_state()?
            .ok_or_else(|| CoreError::Validation("desktop state is not initialized".to_owned()))?;
        let state: Value = serde_json::from_str(&state.state_json)?;
        let current_links = state
            .get("attachmentLinks")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter(|link| {
                link.get("projectId").and_then(Value::as_str) == Some(project_id.as_str())
                    && link.get("targetType").and_then(Value::as_str) == Some("citation")
                    && link.get("targetId").and_then(Value::as_str) == Some(citation_id.as_str())
            })
            .cloned()
            .collect::<Vec<_>>();
        let by_attachment = current_links
            .iter()
            .filter_map(|link| {
                link.get("attachmentId")
                    .and_then(Value::as_str)
                    .map(|id| (id.to_owned(), link.clone()))
            })
            .collect::<BTreeMap<_, _>>();
        let mut changes = vec![DesktopRecordChange {
            collection: "citations",
            id: citation_id.clone(),
            project_id: project_id.clone(),
            after: Some(citation.clone()),
        }];
        for link in current_links {
            let attachment_id = required_record_string(&link, "attachmentId")?;
            if !selected.contains(attachment_id) {
                changes.push(DesktopRecordChange {
                    collection: "attachmentLinks",
                    id: required_record_string(&link, "id")?.to_owned(),
                    project_id: project_id.clone(),
                    after: None,
                });
            }
        }
        for attachment_id in selected {
            let link = by_attachment
                .get(&attachment_id)
                .cloned()
                .unwrap_or_else(|| {
                    json!({
                        "id": Uuid::new_v4().to_string(),
                        "projectId": project_id,
                        "attachmentId": attachment_id,
                        "targetType": "citation",
                        "targetId": citation_id,
                        "role": "evidence",
                    })
                });
            changes.push(DesktopRecordChange {
                collection: "attachmentLinks",
                id: required_record_string(&link, "id")
                    .expect("generated attachment link has id")
                    .to_owned(),
                project_id: project_id.clone(),
                after: Some(link),
            });
        }
        self.storage.apply_desktop_record_changes_if_revision(
            "saveCitationWithAttachmentLinks",
            &changes,
            expected_revision,
        )?;
        Ok(citation)
    }

    pub fn load_state(&self) -> CoreResult<Option<NormalizedState>> {
        self.storage
            .load_normalized_state()?
            .map(sanitize_normalized_state)
            .transpose()
    }

    pub fn load_state_snapshot(&self) -> CoreResult<StateSnapshot> {
        let revision = self.storage.data_revision()?;
        let state = self
            .storage
            .load_normalized_state()?
            .map(sanitize_normalized_state)
            .transpose()?;
        Ok(StateSnapshot { revision, state })
    }

    pub fn synchronize_state_if_revision(
        &mut self,
        state_json: &str,
        snapshot_payloads_json: &str,
        expected_revision: i64,
    ) -> CoreResult<i64> {
        let state: Value = serde_json::from_str(state_json)?;
        validate_normalized_state_for_synchronization(&state)?;
        self.storage.synchronize_normalized_state_if_revision(
            state_json,
            snapshot_payloads_json,
            expected_revision,
        )
    }

    pub fn create_manual_snapshot(
        &mut self,
        project_id: &str,
        note: &str,
    ) -> CoreResult<ManualSnapshotResult> {
        let expected_revision = self.data_revision()?;
        self.create_manual_snapshot_if_revision(project_id, note, expected_revision)
    }

    pub fn create_manual_snapshot_if_revision(
        &mut self,
        project_id: &str,
        note: &str,
        expected_revision: i64,
    ) -> CoreResult<ManualSnapshotResult> {
        let note = note.trim();
        if note.is_empty() {
            return Err(CoreError::Validation(
                "manual snapshot requires a name or note".to_owned(),
            ));
        }
        self.get_project(project_id)?;
        let loaded = self.load_state_snapshot()?;
        if loaded.revision != expected_revision {
            return Err(CoreError::RevisionConflict {
                expected: expected_revision,
                actual: loaded.revision,
            });
        }
        let normalized = loaded
            .state
            .ok_or_else(|| CoreError::Validation("local data is not initialized".to_owned()))?;
        let mut state: Value = serde_json::from_str(&normalized.state_json)?;
        let created_at = OffsetDateTime::now_utc().format(&Rfc3339)?;
        let snapshot = build_snapshot(&mut state, project_id, "manual", note, &created_at)?;
        let revision =
            self.storage
                .create_snapshot_if_revision(&snapshot, &state, expected_revision)?;
        Ok(ManualSnapshotResult { snapshot, revision })
    }

    #[allow(clippy::too_many_arguments)]
    pub fn set_local_attachment_bytes_if_revision(
        &mut self,
        project_id: &str,
        target_type: &str,
        target_id: &str,
        role: &str,
        name: &str,
        mime_type: &str,
        bytes: &[u8],
        attachment_id: &str,
        link_id: &str,
        expected_revision: i64,
    ) -> CoreResult<LocalAttachmentResult> {
        const MAX_ATTACHMENT_BYTES: usize = 100 * 1024 * 1024;
        if name.trim().is_empty() || bytes.is_empty() {
            return Err(crate::core::error::CoreError::Validation(
                "local attachment file must be non-empty".to_owned(),
            ));
        }
        if bytes.len() > MAX_ATTACHMENT_BYTES {
            return Err(crate::core::error::CoreError::Validation(
                "local attachment file exceeds 100 MiB".to_owned(),
            ));
        }
        if !["avatar", "cover", "evidence", "document", "media", "other"].contains(&role) {
            return Err(crate::core::error::CoreError::Validation(
                "attachment role is invalid".to_owned(),
            ));
        }
        self.get_project(project_id)?;
        match target_type {
            "project" if target_id == project_id => {}
            "person" => {
                let person = self
                    .get_record(Resource::Person, target_id)?
                    .ok_or_else(|| crate::core::error::CoreError::NotFound {
                        entity: "person",
                        id: target_id.to_owned(),
                    })?;
                if person.get("projectId").and_then(Value::as_str) != Some(project_id) {
                    return Err(crate::core::error::CoreError::Validation(
                        "attachment target belongs to another project".to_owned(),
                    ));
                }
            }
            _ => {
                return Err(crate::core::error::CoreError::Validation(
                    "local image target must be project or person".to_owned(),
                ));
            }
        }

        let imported = self.import_attachment_bytes(project_id, name, mime_type, bytes, None)?;
        let content_hash = imported.content_hash;
        let already_stored = imported.already_stored;

        let timestamp = OffsetDateTime::now_utc().format(&Rfc3339)?;
        let attachment = json!({
            "id": attachment_id, "projectId": project_id, "name": name,
            "mimeType": if mime_type.is_empty() { "application/octet-stream" } else { mime_type },
            "size": bytes.len(), "contentHash": content_hash, "missing": false,
            "updatedAt": timestamp,
        });
        let link = json!({
            "id": link_id, "projectId": project_id, "attachmentId": attachment_id,
            "targetType": target_type, "targetId": target_id, "role": role,
            "updatedAt": timestamp,
        });
        self.storage
            .replace_attachment_role_if_revision(&attachment, &link, expected_revision)?;
        Ok(LocalAttachmentResult {
            attachment,
            link,
            already_stored,
        })
    }

    pub fn import_attachment_bytes(
        &self,
        project_id: &str,
        name: &str,
        mime_type: &str,
        bytes: &[u8],
        expected_hash: Option<&str>,
    ) -> CoreResult<ImportedAttachmentContent> {
        const MAX_ATTACHMENT_BYTES: usize = 100 * 1024 * 1024;
        if name.trim().is_empty() {
            return Err(crate::core::error::CoreError::Validation(
                "attachment name must be non-empty".to_owned(),
            ));
        }
        if bytes.len() > MAX_ATTACHMENT_BYTES {
            return Err(crate::core::error::CoreError::Validation(
                "local attachment file exceeds 100 MiB".to_owned(),
            ));
        }
        self.get_project(project_id)?;
        let content_hash = Sha256::digest(bytes)
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect::<String>();
        if expected_hash.is_some_and(|expected| expected != content_hash) {
            return Err(crate::core::error::CoreError::Validation(
                "selected file content does not match the original attachment".to_owned(),
            ));
        }
        let final_path = self.attachment_path(project_id, &content_hash)?;
        let already_stored = final_path.is_file();
        if !already_stored {
            let directory = final_path.parent().ok_or_else(|| {
                crate::core::error::CoreError::Validation(
                    "attachment directory is invalid".to_owned(),
                )
            })?;
            fs::create_dir_all(directory)?;
            let temporary_path =
                directory.join(format!(".{content_hash}.pending-{}", Uuid::new_v4()));
            let mut file = OpenOptions::new()
                .create_new(true)
                .write(true)
                .open(&temporary_path)?;
            if let Err(error) = file.write_all(bytes).and_then(|_| file.sync_all()) {
                let _ = fs::remove_file(&temporary_path);
                return Err(error.into());
            }
            if let Err(error) = fs::rename(&temporary_path, &final_path) {
                let _ = fs::remove_file(&temporary_path);
                return Err(error.into());
            }
        }
        Ok(ImportedAttachmentContent {
            name: name.to_owned(),
            mime_type: if mime_type.is_empty() {
                "application/octet-stream".to_owned()
            } else {
                mime_type.to_owned()
            },
            size: bytes.len() as u64,
            content_hash,
            already_stored,
        })
    }

    pub fn attachment_exists(&self, project_id: &str, content_hash: &str) -> CoreResult<bool> {
        Ok(self.attachment_path(project_id, content_hash)?.is_file())
    }

    pub fn read_attachment(&self, project_id: &str, content_hash: &str) -> CoreResult<Vec<u8>> {
        Ok(fs::read(self.attachment_path(project_id, content_hash)?)?)
    }

    fn attachment_path(&self, project_id: &str, content_hash: &str) -> CoreResult<PathBuf> {
        self.get_project(project_id)?;
        if content_hash.len() != 64 || !content_hash.bytes().all(|byte| byte.is_ascii_hexdigit()) {
            return Err(crate::core::error::CoreError::Validation(
                "attachment content hash is invalid".to_owned(),
            ));
        }
        Ok(self
            .data_directory
            .join("attachments")
            .join(project_id)
            .join(content_hash))
    }

    #[allow(clippy::too_many_arguments)]
    pub fn set_local_attachment_file_if_revision(
        &mut self,
        project_id: &str,
        target_type: &str,
        target_id: &str,
        role: &str,
        path: &Path,
        attachment_id: &str,
        link_id: &str,
        expected_revision: i64,
    ) -> CoreResult<LocalAttachmentResult> {
        if !path.is_absolute() {
            return Err(crate::core::error::CoreError::Validation(
                "attachment path must be absolute".to_owned(),
            ));
        }
        let bytes = fs::read(path)?;
        let name = path
            .file_name()
            .and_then(|value| value.to_str())
            .unwrap_or("attachment");
        let mime_type = mime_type_for_path(path);
        self.set_local_attachment_bytes_if_revision(
            project_id,
            target_type,
            target_id,
            role,
            name,
            mime_type,
            &bytes,
            attachment_id,
            link_id,
            expected_revision,
        )
    }

    pub fn export_project_tree(&self, project_id: &str) -> CoreResult<ProjectTree> {
        let mut data = self.storage.export_project_data(project_id)?;
        sanitize_project_data(&mut data);
        ProjectTree::from_project_data(&data, &self.data_directory.join("attachments"))
    }

    pub fn export_project_archive(
        &self,
        project_id: &str,
        destination: impl AsRef<Path>,
    ) -> CoreResult<()> {
        self.export_project_tree(project_id)?
            .write_archive(destination.as_ref())
    }

    pub fn preview_project_archive(
        &self,
        source: impl AsRef<Path>,
    ) -> CoreResult<ProjectArchivePreview> {
        let source = source.as_ref();
        validate_archive_extension(source)?;
        let tree = ProjectTree::read_archive(source)?;
        let format_version = tree.format_version()?;
        let data = tree.parse_project_data()?;
        let project_id = data.project_id()?.to_owned();
        let project_name = data
            .project
            .get("name")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .unwrap_or("未命名项目")
            .to_owned();
        let existing_project = match self.storage.get_project(&project_id) {
            Ok(existing) => Some(ExistingProjectSummary {
                id: existing.id,
                name: existing.name,
                updated_at: existing.updated_at,
            }),
            Err(CoreError::NotFound { .. }) => None,
            Err(error) => return Err(error),
        };
        let count = |collection: &str| {
            data.collections
                .get(collection)
                .map_or(0, |items| items.len())
        };
        Ok(ProjectArchivePreview {
            project_id,
            project_name,
            format_version,
            people: count("people"),
            relationships: count("relationships"),
            relation_types: count("relationTypes"),
            events: count("events"),
            attachments: count("attachments"),
            existing_project,
        })
    }

    pub fn import_project_archive(
        &mut self,
        source: impl AsRef<Path>,
        overwrite: bool,
    ) -> CoreResult<ProjectRecord> {
        let source = source.as_ref();
        validate_archive_extension(source)?;
        let tree = ProjectTree::read_archive(source)?;
        self.import_project_tree(&tree, overwrite)
    }

    pub fn import_project_archive_as_copy(
        &mut self,
        source: impl AsRef<Path>,
        new_name: Option<&str>,
    ) -> CoreResult<ProjectRecord> {
        let source = source.as_ref();
        validate_archive_extension(source)?;
        let tree = ProjectTree::read_archive(source)?;
        let mut data = tree.parse_project_data()?;
        sanitize_project_data(&mut data);
        let fallback_name = data
            .project
            .get("name")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|name| !name.is_empty())
            .map(|name| format!("{name}（副本）"));
        let effective_name = new_name
            .map(str::trim)
            .filter(|name| !name.is_empty())
            .map(str::to_owned)
            .or(fallback_name);
        let new_project_id = data.remap_for_copy(effective_name.as_deref())?;
        let now = OffsetDateTime::now_utc().format(&Rfc3339)?;
        if let Some(project_object) = data.project.as_object_mut() {
            project_object.insert("createdAt".to_owned(), Value::String(now.clone()));
            project_object.insert("updatedAt".to_owned(), Value::String(now));
        }
        let installed =
            tree.install_attachments(&self.data_directory.join("attachments"), &new_project_id)?;
        self.storage.replace_project_data(&data, false)?;
        installed.commit();
        self.storage.get_project(&new_project_id)
    }

    pub fn import_project_archive_if_revision(
        &mut self,
        source: impl AsRef<Path>,
        overwrite: bool,
        expected_revision: i64,
    ) -> CoreResult<ProjectRecord> {
        let source = source.as_ref();
        validate_archive_extension(source)?;
        let tree = ProjectTree::read_archive(source)?;
        self.import_project_tree_if_revision(&tree, overwrite, expected_revision)
    }

    pub fn import_project_tree(
        &mut self,
        tree: &ProjectTree,
        overwrite: bool,
    ) -> CoreResult<ProjectRecord> {
        let mut data = tree.parse_project_data()?;
        sanitize_project_data(&mut data);
        let project_id = data.project_id()?.to_owned();
        let installed =
            tree.install_attachments(&self.data_directory.join("attachments"), &project_id)?;
        self.storage.replace_project_data(&data, overwrite)?;
        installed.commit();
        self.storage.get_project(&project_id)
    }

    pub fn import_project_tree_if_revision(
        &mut self,
        tree: &ProjectTree,
        overwrite: bool,
        expected_revision: i64,
    ) -> CoreResult<ProjectRecord> {
        let mut data = tree.parse_project_data()?;
        sanitize_project_data(&mut data);
        let project_id = data.project_id()?.to_owned();
        let installed =
            tree.install_attachments(&self.data_directory.join("attachments"), &project_id)?;
        self.storage
            .replace_project_data_if_revision(&data, overwrite, expected_revision)?;
        installed.commit();
        self.storage.get_project(&project_id)
    }

    pub fn replace_empty_project_with_tree_if_revision(
        &mut self,
        placeholder_project_id: &str,
        tree: &ProjectTree,
        expected_revision: i64,
    ) -> CoreResult<ProjectRecord> {
        let mut data = tree.parse_project_data()?;
        sanitize_project_data(&mut data);
        let project_id = data.project_id()?.to_owned();
        let installed =
            tree.install_attachments(&self.data_directory.join("attachments"), &project_id)?;
        self.storage.replace_empty_project_data_if_revision(
            placeholder_project_id,
            &data,
            expected_revision,
        )?;
        installed.commit();
        self.storage.get_project(&project_id)
    }

    pub fn preview_project_gedcom_export(&self, project_id: &str) -> CoreResult<GedcomSummary> {
        let mut data = self.storage.export_project_data(project_id)?;
        sanitize_project_data(&mut data);
        Ok(summarize_gedcom_export(&data))
    }

    pub fn export_project_gedcom(
        &self,
        project_id: &str,
        destination: impl AsRef<Path>,
    ) -> CoreResult<GedcomSummary> {
        let destination = destination.as_ref();
        validate_gedcom_destination(destination)?;
        let mut data = self.storage.export_project_data(project_id)?;
        sanitize_project_data(&mut data);
        let document = export_gedcom(&data)?;
        let parent = destination.parent().ok_or_else(|| {
            CoreError::Validation("GEDCOM destination must have a parent directory".to_owned())
        })?;
        let mut temporary = NamedTempFile::new_in(parent)?;
        temporary.write_all(document.as_bytes())?;
        temporary.as_file_mut().sync_all()?;
        temporary
            .persist(destination)
            .map_err(|error| CoreError::Io(error.error))?;
        Ok(summarize_gedcom_export(&data))
    }

    pub fn import_project_gedcom(
        &mut self,
        source: impl AsRef<Path>,
        overwrite: bool,
    ) -> CoreResult<GedcomImportResult> {
        let imported = read_gedcom(source.as_ref())?;
        let project_id = imported.data.project_id()?.to_owned();
        self.storage
            .replace_project_data(&imported.data, overwrite)?;
        Ok(GedcomImportResult {
            project: self.storage.get_project(&project_id)?,
            summary: imported.summary,
        })
    }

    pub fn import_project_gedcom_if_revision(
        &mut self,
        source: impl AsRef<Path>,
        overwrite: bool,
        expected_revision: i64,
    ) -> CoreResult<GedcomImportResult> {
        let imported = read_gedcom(source.as_ref())?;
        let project_id = imported.data.project_id()?.to_owned();
        self.storage.replace_project_data_if_revision(
            &imported.data,
            overwrite,
            expected_revision,
        )?;
        Ok(GedcomImportResult {
            project: self.storage.get_project(&project_id)?,
            summary: imported.summary,
        })
    }
}

fn build_snapshot(
    state: &mut Value,
    project_id: &str,
    reason: &str,
    note: &str,
    created_at: &str,
) -> CoreResult<Value> {
    let count = |collection: &str| {
        let records = state
            .get(collection)
            .and_then(Value::as_array)
            .ok_or_else(|| CoreError::Validation(format!("{collection} collection is missing")))?;
        Ok::<_, CoreError>(
            records
                .iter()
                .filter(|record| {
                    record["projectId"] == project_id
                        && (collection != "people" || record["deletedAt"].is_null())
                })
                .count(),
        )
    };
    let snapshot = json!({
        "id": Uuid::new_v4().to_string(),
        "projectId": project_id,
        "createdAt": created_at,
        "reason": reason,
        "note": note,
        "summary": {
            "people": count("people")?,
            "relationships": count("relationships")?,
            "events": count("events")?,
        },
    });
    state
        .get_mut("snapshots")
        .and_then(Value::as_array_mut)
        .ok_or_else(|| CoreError::Validation("snapshots collection is missing".to_owned()))?
        .push(snapshot.clone());
    Ok(snapshot)
}

fn validate_archive_extension(source: &Path) -> CoreResult<()> {
    let valid = source
        .extension()
        .and_then(|value| value.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case(ARCHIVE_EXTENSION));
    if !valid {
        return Err(CoreError::Validation(format!(
            "project archive must use .{ARCHIVE_EXTENSION}"
        )));
    }
    Ok(())
}

fn validate_gedcom_destination(destination: &Path) -> CoreResult<()> {
    if !destination.is_absolute() {
        return Err(CoreError::Validation(
            "GEDCOM destination must be an absolute path".to_owned(),
        ));
    }
    let extension = destination
        .extension()
        .and_then(|value| value.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    if !matches!(extension.as_str(), GEDCOM_EXTENSION | "gedcom") {
        return Err(CoreError::Validation(
            "GEDCOM destination must use .ged or .gedcom".to_owned(),
        ));
    }
    Ok(())
}

fn resolve_batch_references(
    value: &mut Value,
    references: &BTreeMap<String, String>,
    location: &str,
) -> CoreResult<()> {
    match value {
        Value::Object(object)
            if object.len() == 1 && object.get("ref").is_some_and(Value::is_string) =>
        {
            let reference = object["ref"].as_str().expect("ref string checked");
            let id = references.get(reference).ok_or_else(|| {
                CoreError::Validation(format!(
                    "{location} references an unknown or forward ref: {reference}"
                ))
            })?;
            *value = json!(id);
        }
        Value::Object(object) => {
            for child in object.values_mut() {
                resolve_batch_references(child, references, location)?;
            }
        }
        Value::Array(items) => {
            for child in items {
                resolve_batch_references(child, references, location)?;
            }
        }
        _ => {}
    }
    Ok(())
}

fn batch_action_id(
    project_id: &str,
    input: &Value,
    revision: i64,
    index: usize,
    resource: Resource,
) -> String {
    let digest = Sha256::digest(
        serde_json::to_vec(&json!({
            "projectId": project_id,
            "input": input,
            "revision": revision,
            "index": index,
            "resource": resource.as_str(),
        }))
        .expect("batch ID seed is serializable"),
    );
    let hex = digest
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect::<String>();
    format!(
        "{}-{}-7{}-8{}-{}",
        &hex[0..8],
        &hex[8..12],
        &hex[13..16],
        &hex[17..20],
        &hex[20..32]
    )
}

fn sanitize_normalized_state(mut state: NormalizedState) -> CoreResult<NormalizedState> {
    let mut state_value: Value = serde_json::from_str(&state.state_json)?;
    sanitize_state_value(&mut state_value);
    state.state_json = serde_json::to_string(&state_value)?;

    let mut snapshot_payloads: Value = serde_json::from_str(&state.snapshot_payloads_json)?;
    sanitize_state_value(&mut snapshot_payloads);
    state.snapshot_payloads_json = serde_json::to_string(&snapshot_payloads)?;
    Ok(state)
}

fn sanitize_project_data(data: &mut ProjectData) {
    sanitize_state_value(&mut data.project);
    strip_null_project_record(&mut data.project);
    for records in data.collections.values_mut() {
        records.iter_mut().for_each(sanitize_state_value);
    }
    normalize_demo_attachment_placeholders(data);
}

fn normalize_demo_attachment_placeholders(data: &mut ProjectData) {
    let Some(attachments) = data.collections.get_mut("attachments") else {
        return;
    };
    for attachment in attachments {
        let Some(object) = attachment.as_object_mut() else {
            continue;
        };
        let Some(content_hash) = object
            .get("contentHash")
            .and_then(Value::as_str)
            .map(str::to_owned)
        else {
            continue;
        };
        let Some(normalized_hash) = normalized_demo_attachment_hash(&content_hash) else {
            continue;
        };
        object.insert("contentHash".to_owned(), json!(normalized_hash));
        object.insert("missing".to_owned(), json!(true));
    }
}

fn normalized_demo_attachment_hash(content_hash: &str) -> Option<&'static str> {
    match content_hash {
        "sha256:demo-register-page-18"
        | "16899059cd934d04216bab163bb68e887e2bb9a5065e66d8be2fdeafb00694c1" => {
            Some("16899059cd934d04216bab163bb68e887e2bb9a5065e66d8be2fdeafb00694c1")
        }
        "sha256:demo-oral-history-audio"
        | "da0c613c913a52e4be4479c3757ca00257d7a0beed6e93c08bfe67b661a02539" => {
            Some("da0c613c913a52e4be4479c3757ca00257d7a0beed6e93c08bfe67b661a02539")
        }
        "sha256:demo-family-reunion-photo"
        | "4e47845db280c0954dd594fa393cd5c14ee0a815288e061b0a31e1a4817a49df" => {
            Some("4e47845db280c0954dd594fa393cd5c14ee0a815288e061b0a31e1a4817a49df")
        }
        "sha256:demo-missing-letter"
        | "c8989a82a0265e0ee015ccb0f3189086fe0af17d2d134ee4eb0d9553f7a653ee" => {
            Some("c8989a82a0265e0ee015ccb0f3189086fe0af17d2d134ee4eb0d9553f7a653ee")
        }
        _ => None,
    }
}

fn sanitize_state_value(value: &mut Value) {
    strip_removed_person_name_fields(value);
    strip_null_project_optionals(value);
}

fn strip_null_project_optionals(value: &mut Value) {
    match value {
        Value::Object(object) => {
            if let Some(projects) = object.get_mut("projects").and_then(Value::as_array_mut) {
                for project in projects {
                    strip_null_project_record(project);
                }
            }
            object.values_mut().for_each(strip_null_project_optionals);
        }
        Value::Array(items) => items.iter_mut().for_each(strip_null_project_optionals),
        _ => {}
    }
}

fn strip_null_project_record(value: &mut Value) {
    let Some(project) = value.as_object_mut() else {
        return;
    };
    for key in [
        "coverUrl",
        "defaultPersonId",
        "lastBackupAt",
        "backupSchedule",
        "displayStyle",
    ] {
        if project.get(key).is_some_and(Value::is_null) {
            project.remove(key);
        }
    }
}

fn strip_removed_person_name_fields(value: &mut Value) {
    match value {
        Value::Object(object) => {
            let is_person = object.get("names").is_some_and(Value::is_array)
                && object.contains_key("sex")
                && object.contains_key("status");
            if is_person {
                if let Some(names) = object.get_mut("names").and_then(Value::as_array_mut) {
                    for name in names {
                        if let Some(name) = name.as_object_mut() {
                            name.remove("language");
                            name.remove("script");
                        }
                    }
                }
            }
            object
                .values_mut()
                .for_each(strip_removed_person_name_fields);
        }
        Value::Array(items) => items.iter_mut().for_each(strip_removed_person_name_fields),
        _ => {}
    }
}

fn mime_type_for_path(path: &Path) -> &'static str {
    match path
        .extension()
        .and_then(|value| value.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase()
        .as_str()
    {
        "jpg" | "jpeg" => "image/jpeg",
        "png" => "image/png",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "svg" => "image/svg+xml",
        "pdf" => "application/pdf",
        _ => "application/octet-stream",
    }
}

fn validate_normalized_state_for_synchronization(state: &Value) -> CoreResult<()> {
    let projects = state
        .get("projects")
        .and_then(Value::as_array)
        .ok_or_else(|| CoreError::Validation("projects must be an array".to_owned()))?;
    let project_ids = projects
        .iter()
        .map(|project| required_record_string(project, "id").map(str::to_owned))
        .collect::<CoreResult<HashSet<_>>>()?;
    let collections = [
        ("people", "person", Some(Resource::Person)),
        (
            "organizations",
            "organization",
            Some(Resource::Organization),
        ),
        ("careers", "career", Some(Resource::Career)),
        ("personTitles", "title", Some(Resource::Title)),
        (
            "relationships",
            "relationship",
            Some(Resource::Relationship),
        ),
        (
            "relationTypes",
            "relation-type",
            Some(Resource::RelationType),
        ),
        ("events", "event", Some(Resource::Event)),
        ("places", "place", Some(Resource::Place)),
        ("sources", "source", Some(Resource::Source)),
        ("citations", "citation", Some(Resource::Citation)),
        ("attachments", "attachment", Some(Resource::Attachment)),
        ("attachmentLinks", "attachmentLink", None),
        ("snapshots", "snapshot", None),
        ("issues", "issue", None),
    ];
    let mut index = BTreeMap::<(&'static str, String), String>::new();
    let mut relation_types_by_id = BTreeMap::<String, RelationType>::new();
    let mut relation_type_names =
        HashSet::<(String, crate::core::relation_type::RelationTopology, String)>::new();
    for (collection, entity_type, resource) in collections {
        let records = if collection == "relationTypes" && state.get(collection).is_none() {
            &[][..]
        } else {
            state
                .get(collection)
                .and_then(Value::as_array)
                .ok_or_else(|| CoreError::Validation(format!("{collection} must be an array")))?
                .as_slice()
        };
        for record in records {
            let id = required_record_string(record, "id")?;
            let project_id = if entity_type == "issue" {
                if let Some(project_id) = record.get("projectId").and_then(Value::as_str) {
                    project_id.to_owned()
                } else {
                    let target_type = required_record_string(record, "targetType")?;
                    let target_type =
                        canonical_normalized_target_type(target_type).ok_or_else(|| {
                            CoreError::Validation(format!(
                                "unsupported issue target type: {target_type}"
                            ))
                        })?;
                    let target_id = required_record_string(record, "targetId")?;
                    index
                        .get(&(target_type, target_id.to_owned()))
                        .cloned()
                        .ok_or_else(|| {
                            CoreError::Validation(format!(
                                "issue references missing {target_type}: {target_id}"
                            ))
                        })?
                }
            } else {
                required_record_string(record, "projectId")?.to_owned()
            };
            if !project_ids.contains(&project_id) {
                return Err(CoreError::Validation(format!(
                    "{collection}/{id} belongs to a missing project: {project_id}"
                )));
            }
            if index
                .insert((entity_type, id.to_owned()), project_id.clone())
                .is_some()
            {
                return Err(CoreError::Validation(format!(
                    "duplicate id in {collection}: {id}"
                )));
            }
            if let Some(resource) = resource {
                if matches!(
                    resource,
                    Resource::Person
                        | Resource::Relationship
                        | Resource::RelationType
                        | Resource::Event
                        | Resource::Source
                        | Resource::Citation
                        | Resource::Place
                ) {
                    validate_record(resource, record)?;
                }
            }
            if entity_type == "relation-type" {
                let mut rt: RelationType = serde_json::from_value(record.clone())?;
                normalize_and_validate_relation_type(&mut rt)?;
                let key = (
                    project_id,
                    rt.topology,
                    normalize_relation_type_name(&rt.name),
                );
                if !relation_type_names.insert(key) {
                    return Err(CoreError::Validation(format!(
                        "duplicate relation type name '{}' for topology '{}'",
                        rt.name,
                        rt.topology.as_str()
                    )));
                }
                relation_types_by_id.insert(id.to_owned(), rt);
            }
        }
    }

    let records = |collection: &str| {
        state
            .get(collection)
            .and_then(Value::as_array)
            .expect("normalized collection checked")
    };
    let check_field = |owner: &str,
                       record: &Value,
                       field: &str,
                       target_type: &'static str,
                       required: bool|
     -> CoreResult<()> {
        let value = record.get(field);
        if value.is_none() && !required {
            return Ok(());
        }
        let id = value
            .and_then(Value::as_str)
            .ok_or_else(|| CoreError::Validation(format!("{owner}.{field} must be a string")))?;
        validate_normalized_reference(&index, owner, record, target_type, id)
    };
    let check_array =
        |owner: &str, record: &Value, field: &str, target_type: &'static str| -> CoreResult<()> {
            for value in record
                .get(field)
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
            {
                let id = value.as_str().ok_or_else(|| {
                    CoreError::Validation(format!("{owner}.{field} values must be strings"))
                })?;
                validate_normalized_reference(&index, owner, record, target_type, id)?;
            }
            Ok(())
        };

    for person in records("people") {
        check_field("person", person, "birthPlaceId", "place", false)?;
        check_field("person", person, "deathPlaceId", "place", false)?;
        check_array("person", person, "sourceIds", "source")?;
    }
    for organization in records("organizations") {
        check_field(
            "organization",
            organization,
            "parentId",
            "organization",
            false,
        )?;
        check_field("organization", organization, "placeId", "place", false)?;
        check_array("organization", organization, "sourceIds", "source")?;
    }
    for career in records("careers") {
        check_field("career", career, "personId", "person", true)?;
        check_field("career", career, "organizationId", "organization", false)?;
        check_field("career", career, "jurisdictionPlaceId", "place", false)?;
        check_field("career", career, "appointedByPersonId", "person", false)?;
        check_array("career", career, "sourceIds", "source")?;
    }
    for title in records("personTitles") {
        check_field("title", title, "personId", "person", true)?;
        check_field("title", title, "placeId", "place", false)?;
        check_field("title", title, "grantedByPersonId", "person", false)?;
        check_array("title", title, "sourceIds", "source")?;
    }
    for relationship in records("relationships") {
        check_field("relationship", relationship, "fromPersonId", "person", true)?;
        check_field("relationship", relationship, "toPersonId", "person", true)?;
        if relationship.get("type").and_then(Value::as_str) == Some("custom") {
            check_field(
                "relationship",
                relationship,
                "relationTypeId",
                "relation-type",
                true,
            )?;
            let rt_id = required_record_string(relationship, "relationTypeId")?;
            let category = required_record_string(relationship, "category")?;
            if let Some(rt) = relation_types_by_id.get(rt_id) {
                if rt.topology.as_str() != category {
                    return Err(CoreError::Validation(format!(
                        "relationship category '{category}' does not match relationType topology '{}'",
                        rt.topology.as_str()
                    )));
                }
            }
        }
        check_field("relationship", relationship, "placeId", "place", false)?;
        check_array("relationship", relationship, "sourceIds", "source")?;
    }
    for event in records("events") {
        check_field("event", event, "placeId", "place", false)?;
        check_array("event", event, "participantIds", "person")?;
        check_array("event", event, "sourceIds", "source")?;
    }
    for place in records("places") {
        check_field("place", place, "parentId", "place", false)?;
    }
    for citation in records("citations") {
        check_field("citation", citation, "sourceId", "source", true)?;
        let target_type = required_record_string(citation, "targetType")?;
        let target_type = canonical_normalized_target_type(target_type).ok_or_else(|| {
            CoreError::Validation(format!("unsupported citation target type: {target_type}"))
        })?;
        check_field("citation", citation, "targetId", target_type, true)?;
    }
    for link in records("attachmentLinks") {
        check_field("attachment link", link, "attachmentId", "attachment", true)?;
        let target_type = required_record_string(link, "targetType")?;
        if target_type == "project" {
            if required_record_string(link, "targetId")?
                != required_record_string(link, "projectId")?
            {
                return Err(CoreError::Validation(
                    "attachment link project target must match projectId".to_owned(),
                ));
            }
        } else {
            let target_type = canonical_normalized_target_type(target_type).ok_or_else(|| {
                CoreError::Validation(format!(
                    "unsupported attachment link target type: {target_type}"
                ))
            })?;
            check_field("attachment link", link, "targetId", target_type, true)?;
        }
    }
    Ok(())
}

fn validate_normalized_reference(
    index: &BTreeMap<(&'static str, String), String>,
    owner: &str,
    record: &Value,
    target_type: &'static str,
    target_id: &str,
) -> CoreResult<()> {
    let project_id = required_record_string(record, "projectId")?;
    match index.get(&(target_type, target_id.to_owned())) {
        Some(target_project_id) if target_project_id == project_id => Ok(()),
        Some(_) => Err(CoreError::Validation(format!(
            "{owner} references {target_type} from another project: {target_id}"
        ))),
        None => Err(CoreError::Validation(format!(
            "{owner} references missing {target_type}: {target_id}"
        ))),
    }
}

fn canonical_normalized_target_type(value: &str) -> Option<&'static str> {
    match value {
        "person" => Some("person"),
        "organization" => Some("organization"),
        "career" => Some("career"),
        "title" | "personTitle" => Some("title"),
        "relationship" => Some("relationship"),
        "event" => Some("event"),
        "place" => Some("place"),
        "source" => Some("source"),
        "citation" => Some("citation"),
        "attachment" => Some("attachment"),
        _ => None,
    }
}

fn mutation_arg(args: &[Value], index: usize) -> CoreResult<&Value> {
    args.get(index).ok_or_else(|| {
        CoreError::Validation(format!("desktop mutation argument {index} is required"))
    })
}

fn mutation_string_arg(args: &[Value], index: usize) -> CoreResult<&str> {
    mutation_arg(args, index)?.as_str().ok_or_else(|| {
        CoreError::Validation(format!(
            "desktop mutation argument {index} must be a string"
        ))
    })
}

fn required_record_string<'a>(record: &'a Value, field: &str) -> CoreResult<&'a str> {
    record
        .get(field)
        .and_then(Value::as_str)
        .ok_or_else(|| CoreError::Validation(format!("desktop record {field} must be a string")))
}

fn desktop_collection(resource: Resource) -> &'static str {
    match resource {
        Resource::Person => "people",
        Resource::Organization => "organizations",
        Resource::Career => "careers",
        Resource::Title => "personTitles",
        Resource::Relationship => "relationships",
        Resource::RelationType => "relationTypes",
        Resource::Event => "events",
        Resource::Place => "places",
        Resource::Source => "sources",
        Resource::Citation => "citations",
        Resource::Attachment => "attachments",
    }
}

fn strip_runtime_media_record(resource: Resource, record: &mut Value) {
    let Some(object) = record.as_object_mut() else {
        return;
    };
    match resource {
        Resource::Person => {
            object.remove("avatarUrl");
        }
        Resource::Attachment => {
            object.remove("previewUrl");
        }
        _ => {}
    }
}

pub type StatePayload = NormalizedState;

#[cfg(test)]
mod tests {
    use serde_json::{json, Value};
    use tempfile::tempdir;

    use super::*;

    #[test]
    fn desktop_place_coordinates_are_validated_persisted_and_cleared_atomically() {
        let directory = tempdir().expect("temporary data directory");
        let database = directory.path().join("branchloom.sqlite3");
        let mut service = ApplicationService::open(&database).expect("open core");
        service
            .create_project_with_id(
                "project-test".to_owned(),
                NewProject {
                    name: "GPS test".to_owned(),
                    description: String::new(),
                },
            )
            .expect("create project");
        let legacy = json!({
            "id": "place-test", "projectId": "project-test", "name": "Test place", "aliases": [], "notes": ""
        });
        let revision = service.data_revision().expect("revision");
        service
            .apply_desktop_mutation_if_revision("savePlace", &json!([legacy]), revision)
            .expect("legacy place");
        let mut place = legacy.clone();
        place["coordinates"] = json!({ "latitude": 26.0745, "longitude": 119.2965 });
        let revision = service.data_revision().expect("revision");
        service
            .apply_desktop_mutation_if_revision("savePlace", &json!([place]), revision)
            .expect("save GPS");
        let before_invalid = service.data_revision().expect("revision");
        let mut invalid = place.clone();
        invalid["coordinates"]["latitude"] = json!(91);
        assert!(matches!(
            service.apply_desktop_mutation_if_revision(
                "savePlace",
                &json!([invalid]),
                before_invalid
            ),
            Err(CoreError::Validation(_))
        ));
        assert_eq!(service.data_revision().expect("revision"), before_invalid);
        drop(service);

        let mut service = ApplicationService::open(&database).expect("reopen core");
        assert_eq!(
            service
                .get_record(Resource::Place, "place-test")
                .expect("get place"),
            Some(place)
        );
        let summary = service
            .export_project_gedcom("project-test", directory.path().join("family.ged"))
            .expect("export GEDCOM");
        assert!(summary
            .warnings
            .iter()
            .any(|warning| warning.contains("GPS")));
        service
            .apply_desktop_mutation_if_revision("savePlace", &json!([legacy]), before_invalid)
            .expect("clear GPS");
        assert_eq!(
            service
                .get_record(Resource::Place, "place-test")
                .expect("get place"),
            Some(legacy)
        );
    }

    #[test]
    fn gedcom_export_atomically_replaces_an_existing_destination() {
        let directory = tempdir().expect("create data directory");
        let database = directory.path().join("branchloom.sqlite3");
        let mut service = ApplicationService::open(&database).expect("open core");
        service
            .create_project_with_id(
                "project-gedcom-export".to_owned(),
                NewProject {
                    name: "GEDCOM Export".to_owned(),
                    description: String::new(),
                },
            )
            .expect("create project");
        let destination = directory.path().join("family.ged");
        fs::write(&destination, b"previous export").expect("write previous export");

        service
            .export_project_gedcom("project-gedcom-export", &destination)
            .expect("replace GEDCOM export");

        let exported = fs::read_to_string(destination).expect("read replaced GEDCOM");
        assert!(exported.starts_with("0 HEAD\r\n"));
        assert!(exported.ends_with("0 TRLR\r\n"));
        assert!(!exported.contains("previous export"));
    }

    #[test]
    fn project_archive_normalizes_legacy_demo_attachment_placeholders() {
        let directory = tempdir().expect("create data directory");
        let database = directory.path().join("branchloom.sqlite3");
        let mut service = ApplicationService::open(&database).expect("open core");
        service
            .create_project_with_id(
                "project-demo-export".to_owned(),
                NewProject {
                    name: "Demo Export".to_owned(),
                    description: String::new(),
                },
            )
            .expect("create project");
        service
            .put_record(
                Resource::Attachment,
                "attachment-demo",
                "project-demo-export",
                &json!({
                    "id": "attachment-demo",
                    "projectId": "project-demo-export",
                    "name": "演示访谈.m4a",
                    "mimeType": "audio/mp4",
                    "size": 1024,
                    "contentHash": "sha256:demo-oral-history-audio",
                    "missing": false
                }),
            )
            .expect("store legacy demo attachment");
        service
            .put_record(
                Resource::Attachment,
                "attachment-demo-normalized",
                "project-demo-export",
                &json!({
                    "id": "attachment-demo-normalized",
                    "projectId": "project-demo-export",
                    "name": "演示合影.jpg",
                    "mimeType": "image/jpeg",
                    "size": 2048,
                    "contentHash": "4e47845db280c0954dd594fa393cd5c14ee0a815288e061b0a31e1a4817a49df",
                    "missing": false
                }),
            )
            .expect("store normalized demo attachment");
        let archive = directory.path().join("demo.blp");

        service
            .export_project_archive("project-demo-export", &archive)
            .expect("export demo project archive");

        let tree = ProjectTree::read_archive(&archive).expect("read project archive");
        let data = tree.parse_project_data().expect("parse project data");
        let attachments = &data.collections["attachments"];
        let attachment = attachments
            .iter()
            .find(|attachment| attachment["id"] == "attachment-demo")
            .expect("legacy demo attachment");
        assert_eq!(
            attachment["contentHash"],
            "da0c613c913a52e4be4479c3757ca00257d7a0beed6e93c08bfe67b661a02539"
        );
        assert_eq!(attachment["missing"], true);
        let normalized_attachment = attachments
            .iter()
            .find(|attachment| attachment["id"] == "attachment-demo-normalized")
            .expect("normalized demo attachment");
        assert_eq!(
            normalized_attachment["contentHash"],
            "4e47845db280c0954dd594fa393cd5c14ee0a815288e061b0a31e1a4817a49df"
        );
        assert_eq!(normalized_attachment["missing"], true);
        assert!(tree
            .files()
            .keys()
            .all(|path| !path.starts_with("media/sha256/")));
    }

    #[test]
    fn duplicate_candidate_query_is_read_only_and_uses_core_name_semantics() {
        let directory = tempdir().expect("create data directory");
        let database = directory.path().join("branchloom.sqlite3");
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
        for (id, personal_name) in [("zhao-kai", "赵楷"), ("zhao-gong", "赵栱")] {
            service
                .put_record(
                    Resource::Person,
                    id,
                    "project-test",
                    &json!({
                        "id": id,
                        "projectId": "project-test",
                        "names": [
                            { "value": personal_name, "type": "personal", "primary": true },
                            { "value": "郓王", "type": "honorific", "primary": false }
                        ],
                        "sex": "male",
                        "status": "deceased",
                        "biography": "",
                        "notes": ""
                    }),
                )
                .expect("store person");
        }
        let revision = service.data_revision().expect("read revision");

        let first = service
            .list_duplicate_candidates("project-test")
            .expect("list candidates");
        let second = service
            .list_duplicate_candidates("project-test")
            .expect("repeat list candidates");

        assert!(first.is_empty());
        assert_eq!(first, second);
        assert_eq!(service.data_revision().unwrap(), revision);
    }

    #[test]
    fn event_validation_requires_references_in_the_same_project() {
        let directory = tempdir().expect("create data directory");
        let database = directory.path().join("branchloom.sqlite3");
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
        let person = json!({
            "id": "person-test",
            "projectId": "project-test",
            "names": [{ "value": "赵匡胤", "type": "personal", "primary": true }],
            "sex": "male",
            "status": "deceased",
            "biography": "",
            "notes": ""
        });
        service
            .put_record(Resource::Person, "person-test", "project-test", &person)
            .expect("store person");

        let event = json!({
            "id": "event-test",
            "projectId": "project-test",
            "type": "accession",
            "title": "赵匡胤即皇帝位",
            "date": { "precision": "exact", "start": "0960-02-04" },
            "participantIds": ["person-test"],
            "sourceIds": [],
            "notes": ""
        });
        service
            .validate_record(Resource::Event, &event)
            .expect("event references person in project");

        let mut missing = event;
        missing["participantIds"] = json!(["person-missing"]);
        assert!(matches!(
            service.validate_record(Resource::Event, &missing),
            Err(CoreError::Validation(message)) if message.contains("missing person")
        ));
    }

    #[test]
    fn relationship_and_citation_validation_require_same_project_references() {
        let directory = tempdir().expect("create data directory");
        let database = directory.path().join("branchloom.sqlite3");
        let mut service = ApplicationService::open(&database).expect("open core");
        for (id, name) in [("project-test", "Test"), ("project-other", "Other")] {
            service
                .create_project_with_id(
                    id.to_owned(),
                    NewProject {
                        name: name.to_owned(),
                        description: String::new(),
                    },
                )
                .expect("create project");
        }
        for (id, project_id, name) in [
            ("person-parent", "project-test", "赵弘殷"),
            ("person-child", "project-test", "赵匡胤"),
            ("person-other", "project-other", "他项目人物"),
        ] {
            let person = json!({
                "id": id,
                "projectId": project_id,
                "names": [{ "value": name, "type": "personal", "primary": true }],
                "sex": "male",
                "status": "deceased",
                "biography": "",
                "notes": ""
            });
            service
                .put_record(Resource::Person, id, project_id, &person)
                .expect("store person");
        }
        let source = json!({
            "id": "source-song-shi",
            "projectId": "project-test",
            "title": "宋史",
            "type": "book",
            "notes": ""
        });
        service
            .put_record(Resource::Source, "source-song-shi", "project-test", &source)
            .expect("store source");

        let relationship = json!({
            "id": "relationship-test",
            "projectId": "project-test",
            "fromPersonId": "person-parent",
            "toPersonId": "person-child",
            "category": "parent",
            "type": "biological",
            "sourceIds": ["source-song-shi"],
            "notes": ""
        });
        service
            .validate_record(Resource::Relationship, &relationship)
            .expect("relationship references records in project");

        let mut cross_project = relationship.clone();
        cross_project["toPersonId"] = json!("person-other");
        assert!(matches!(
            service.validate_record(Resource::Relationship, &cross_project),
            Err(CoreError::Validation(message)) if message.contains("another project")
        ));

        let citation = json!({
            "id": "citation-test",
            "projectId": "project-test",
            "sourceId": "source-song-shi",
            "targetType": "person",
            "targetId": "person-child",
            "notes": ""
        });
        service
            .validate_record(Resource::Citation, &citation)
            .expect("citation references source and target in project");

        let mut missing_target = citation;
        missing_target["targetId"] = json!("person-missing");
        assert!(matches!(
            service.validate_record(Resource::Citation, &missing_target),
            Err(CoreError::Validation(message)) if message.contains("missing person")
        ));
    }

    #[test]
    fn person_relationship_batch_resolves_refs_and_commits_once() {
        let directory = tempdir().expect("create data directory");
        let database = directory.path().join("branchloom.sqlite3");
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
        service
            .put_record(
                Resource::Person,
                "person-child",
                "project-test",
                &json!({
                    "id": "person-child",
                    "projectId": "project-test",
                    "names": [{ "value": "Child", "type": "personal", "primary": true }],
                    "sex": "unknown",
                    "status": "unknown",
                    "biography": "",
                    "notes": ""
                }),
            )
            .expect("create existing child");
        let before_revision = service.data_revision().expect("read revision");
        let input = json!({
            "actions": [
                {
                    "resource": "person",
                    "action": "create",
                    "ref": "new-parent",
                    "payload": {
                        "names": [{ "value": "Parent", "type": "personal", "primary": true }],
                        "sex": "female",
                        "status": "unknown"
                    }
                },
                {
                    "resource": "relationship",
                    "action": "add",
                    "payload": {
                        "fromPersonId": { "ref": "new-parent" },
                        "toPersonId": "person-child",
                        "category": "parent",
                        "type": "biological"
                    }
                }
            ]
        });

        let plan = service
            .plan_person_relationship_batch("project-test", &input)
            .expect("plan batch");
        assert_eq!(
            plan,
            service
                .plan_person_relationship_batch("project-test", &input)
                .expect("repeat stable plan")
        );
        assert!(plan.high_risk);
        let parent_id = plan.reference_ids["new-parent"].clone();
        assert_eq!(plan.actions[1].record["fromPersonId"], parent_id);
        assert_eq!(service.data_revision().unwrap(), before_revision);

        let applied = service
            .apply_person_relationship_batch(&plan)
            .expect("apply batch");
        assert_eq!(applied.revision, before_revision + 1);
        assert!(!applied.change_set_id.is_empty());
        assert!(service
            .get_record(Resource::Person, &parent_id)
            .expect("read parent")
            .is_some());
        let relationships = service
            .list_records(Resource::Relationship, "project-test")
            .expect("list relationships");
        assert_eq!(relationships.len(), 1);
        assert_eq!(relationships[0]["fromPersonId"], parent_id);
    }

    #[test]
    fn person_relationship_batch_rejects_forward_refs_without_writing() {
        let directory = tempdir().expect("create data directory");
        let database = directory.path().join("branchloom.sqlite3");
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
        let before_revision = service.data_revision().expect("read revision");
        let input = json!({
            "actions": [
                {
                    "resource": "relationship",
                    "action": "add",
                    "payload": {
                        "fromPersonId": { "ref": "later" },
                        "toPersonId": { "ref": "later" },
                        "category": "partner",
                        "type": "married"
                    }
                },
                {
                    "resource": "person",
                    "action": "create",
                    "ref": "later",
                    "payload": {
                        "names": [{ "value": "Later", "type": "personal", "primary": true }]
                    }
                }
            ]
        });

        assert!(matches!(
            service.plan_person_relationship_batch("project-test", &input),
            Err(CoreError::Validation(message)) if message.contains("forward ref")
        ));
        assert_eq!(service.data_revision().unwrap(), before_revision);
        assert!(service
            .list_records(Resource::Person, "project-test")
            .unwrap()
            .is_empty());
    }

    #[test]
    fn read_paths_hide_removed_person_name_fields_from_desktop_and_cli_consumers() {
        let directory = tempdir().expect("create data directory");
        let database = directory.path().join("branchloom.sqlite3");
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
        let legacy_person = json!({
            "id": "person-legacy",
            "projectId": "project-test",
            "names": [{
                "value": "Alex",
                "type": "personal",
                "primary": true,
                "language": "en",
                "script": "Latn"
            }],
            "sex": "unknown",
            "status": "unknown",
            "biography": "",
            "notes": "",
            "updatedAt": "2030-01-02T03:04:05Z"
        });
        service
            .storage
            .put_record(
                Resource::Person,
                "person-legacy",
                "project-test",
                &legacy_person,
            )
            .expect("store legacy person");

        let record = service
            .get_record(Resource::Person, "person-legacy")
            .expect("read person")
            .expect("person exists");
        assert!(record["names"][0].get("language").is_none());
        assert!(record["names"][0].get("script").is_none());

        let state = service.load_state().expect("load state").expect("state");
        let value: Value = serde_json::from_str(&state.state_json).expect("parse state");
        assert!(value["people"][0]["names"][0].get("language").is_none());
        assert!(value["people"][0]["names"][0].get("script").is_none());
    }

    #[test]
    fn local_avatar_content_is_deduplicated_and_linked_through_the_core() {
        let directory = tempdir().expect("create data directory");
        let database = directory.path().join("branchloom.sqlite3");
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
        let person = json!({
            "id": "person-test",
            "projectId": "project-test",
            "names": [{ "value": "Alex", "type": "personal", "primary": true }],
            "sex": "unknown",
            "status": "unknown",
            "biography": "",
            "notes": "",
            "updatedAt": "2030-01-02T03:04:05Z"
        });
        service
            .put_record(Resource::Person, "person-test", "project-test", &person)
            .expect("create person");
        let project_before = service.get_project("project-test").expect("read project");
        let raw_before = service
            .storage
            .load_normalized_state()
            .expect("load raw state")
            .expect("raw state");
        let raw_before: Value =
            serde_json::from_str(&raw_before.state_json).expect("parse raw state");
        let raw_project_before = raw_before["projects"][0].clone();

        let revision = service.data_revision().expect("read revision");
        let first = service
            .set_local_attachment_bytes_if_revision(
                "project-test",
                "person",
                "person-test",
                "avatar",
                "avatar.png",
                "image/png",
                b"image-content",
                "attachment-one",
                "link-one",
                revision,
            )
            .expect("set avatar");
        assert!(!first.already_stored);
        assert!(service
            .attachment_exists(
                "project-test",
                first.attachment["contentHash"].as_str().unwrap()
            )
            .expect("check attachment"));
        assert_eq!(
            service
                .read_attachment(
                    "project-test",
                    first.attachment["contentHash"].as_str().unwrap()
                )
                .expect("read attachment"),
            b"image-content"
        );

        let revision = service.data_revision().expect("read revision");
        let second = service
            .set_local_attachment_bytes_if_revision(
                "project-test",
                "person",
                "person-test",
                "avatar",
                "avatar-copy.png",
                "image/png",
                b"image-content",
                "attachment-two",
                "link-two",
                revision,
            )
            .expect("replace avatar with same content");
        assert!(second.already_stored);
        let state = service.load_state().expect("load state").expect("state");
        let value: Value = serde_json::from_str(&state.state_json).expect("parse state");
        let avatar_links = value["attachmentLinks"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|link| link["targetId"] == "person-test" && link["role"] == "avatar")
            .collect::<Vec<_>>();
        assert_eq!(avatar_links.len(), 1);
        assert_eq!(avatar_links[0]["attachmentId"], "attachment-two");
        assert_eq!(value["attachments"].as_array().unwrap().len(), 1);
        assert_eq!(
            service.get_project("project-test").expect("read project"),
            project_before
        );
        let raw_after = service
            .storage
            .load_normalized_state()
            .expect("load raw state")
            .expect("raw state");
        let raw_after: Value =
            serde_json::from_str(&raw_after.state_json).expect("parse raw state");
        assert_eq!(raw_after["projects"][0], raw_project_before);
        for key in ["coverUrl", "defaultPersonId", "lastBackupAt"] {
            assert!(value["projects"][0].get(key).is_none());
        }
    }

    #[test]
    fn normalized_state_omits_null_project_optionals_from_main_and_snapshots() {
        let project = json!({
            "id": "project-test",
            "name": "Test",
            "description": "",
            "coverUrl": null,
            "defaultPersonId": null,
            "createdAt": "2030-01-02T03:04:05Z",
            "updatedAt": "2030-01-02T03:04:05Z",
            "lastBackupAt": null,
            "backupSchedule": null
        });
        let state = json!({ "projects": [project] });
        let sanitized = sanitize_normalized_state(NormalizedState {
            state_json: serde_json::to_string(&state).expect("serialize state"),
            snapshot_payloads_json: serde_json::to_string(&json!({
                "snapshot-test": state
            }))
            .expect("serialize snapshots"),
        })
        .expect("sanitize normalized state");

        let main: Value = serde_json::from_str(&sanitized.state_json).expect("parse main state");
        let snapshots: Value = serde_json::from_str(&sanitized.snapshot_payloads_json)
            .expect("parse snapshot payloads");
        for project in [
            &main["projects"][0],
            &snapshots["snapshot-test"]["projects"][0],
        ] {
            for key in [
                "coverUrl",
                "defaultPersonId",
                "lastBackupAt",
                "backupSchedule",
            ] {
                assert!(project.get(key).is_none(), "{key} should be omitted");
            }
        }
    }

    #[test]
    fn manual_snapshot_is_created_atomically_with_a_restorable_payload() {
        let directory = tempdir().expect("create data directory");
        let database = directory.path().join("branchloom.sqlite3");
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
        let person = json!({
            "id": "person-test",
            "projectId": "project-test",
            "names": [{ "value": "赵匡胤", "type": "personal", "primary": true }],
            "sex": "male",
            "status": "deceased",
            "biography": "",
            "notes": ""
        });
        service
            .put_record(Resource::Person, "person-test", "project-test", &person)
            .expect("store person");

        let before = service.data_revision().expect("read revision");
        let created = service
            .create_manual_snapshot_if_revision("project-test", "  研究节点  ", before)
            .expect("create snapshot");
        assert_eq!(created.revision, before + 1);
        assert_eq!(created.snapshot["reason"], "manual");
        assert_eq!(created.snapshot["note"], "研究节点");
        assert_eq!(created.snapshot["summary"]["people"], 1);

        let state = service.load_state().expect("load state").expect("state");
        let state_value: Value = serde_json::from_str(&state.state_json).expect("parse state");
        let payloads: Value =
            serde_json::from_str(&state.snapshot_payloads_json).expect("parse payloads");
        let snapshot_id = created.snapshot["id"].as_str().expect("snapshot id");
        assert_eq!(state_value["snapshots"][0]["id"], snapshot_id);
        assert_eq!(payloads[snapshot_id]["snapshots"][0]["id"], snapshot_id);

        assert!(matches!(
            service.create_manual_snapshot_if_revision("project-test", "stale", before),
            Err(CoreError::RevisionConflict { .. })
        ));
        assert!(matches!(
            service.create_manual_snapshot("project-test", "   "),
            Err(CoreError::Validation(message)) if message.contains("requires")
        ));
    }

    #[test]
    fn desktop_quick_add_saves_both_parents_atomically() {
        let directory = tempdir().expect("temporary data directory");
        let database = directory.path().join("branchloom.sqlite3");
        let mut service = ApplicationService::open(&database).expect("open core");
        for id in ["project-a", "project-b"] {
            service
                .create_project_with_id(
                    id.to_owned(),
                    NewProject {
                        name: id.to_owned(),
                        description: String::new(),
                    },
                )
                .expect("create project");
        }
        let person = |id: &str, project_id: &str| {
            json!({
                "id": id, "projectId": project_id,
                "names": [{ "value": id, "type": "personal", "primary": true }],
                "sex": "unknown", "status": "unknown", "biography": "", "notes": "",
                "sourceIds": [], "updatedAt": "2026-01-01T00:00:00Z"
            })
        };
        for (id, project_id) in [
            ("mother", "project-a"),
            ("father", "project-a"),
            ("other-parent", "project-b"),
        ] {
            service
                .put_record(Resource::Person, id, project_id, &person(id, project_id))
                .expect("create parent");
        }
        let child = person("child", "project-a");
        let primary = json!({
            "id": "mother-child", "projectId": "project-a",
            "fromPersonId": "mother", "toPersonId": "child",
            "category": "parent", "type": "biological", "sourceIds": [], "notes": ""
        });
        let additional = json!({
            "id": "father-child", "projectId": "project-a",
            "fromPersonId": "father", "toPersonId": "child",
            "category": "parent", "type": "biological", "sourceIds": [], "notes": ""
        });
        let revision = service.data_revision().expect("read revision");
        for patch in [
            json!({ "fromPersonId": "other-parent" }),
            json!({ "fromPersonId": "missing-parent" }),
            json!({ "projectId": "project-b" }),
            json!({ "toPersonId": "mother" }),
            json!({ "id": "mother-child" }),
            json!({ "type": "invalid" }),
            json!({ "sourceIds": ["missing-source"] }),
            json!({ "placeId": "missing-place" }),
        ] {
            let mut invalid = additional.clone();
            invalid
                .as_object_mut()
                .expect("relationship object")
                .extend(patch.as_object().expect("patch object").clone());
            service
                .apply_desktop_mutation_if_revision(
                    "savePersonWithRelationship",
                    &json!([child, primary, [invalid]]),
                    revision,
                )
                .expect_err("invalid additional relationship must reject the whole write");
            assert_eq!(
                service.data_revision().expect("revision after failure"),
                revision
            );
            assert!(service
                .get_record(Resource::Person, "child")
                .expect("read child")
                .is_none());
            assert!(service
                .list_records(Resource::Relationship, "project-a")
                .expect("read relationships")
                .is_empty());
        }
        service
            .apply_desktop_mutation_if_revision(
                "savePersonWithRelationship",
                &json!([child, primary, {}]),
                revision,
            )
            .expect_err("additional relationships must be an array");

        let outcome = service
            .apply_desktop_mutation_if_revision(
                "savePersonWithRelationship",
                &json!([child, primary, [additional]]),
                revision,
            )
            .expect("save child and both parent relationships");
        assert_eq!(outcome.revision, revision + 1);
        assert_eq!(
            outcome.result,
            json!({ "person": child, "relationship": primary })
        );
        assert_eq!(
            service
                .get_record(Resource::Person, "child")
                .expect("read child"),
            Some(child)
        );
        assert_eq!(
            service
                .get_record(Resource::Relationship, "mother-child")
                .expect("read mother relationship"),
            Some(primary)
        );
        assert_eq!(
            service
                .get_record(Resource::Relationship, "father-child")
                .expect("read father relationship"),
            Some(additional)
        );
        let connection = rusqlite::Connection::open(&database).expect("read test audit");
        let (changes, items): (i64, i64) = connection
            .query_row(
                "SELECT COUNT(DISTINCT change_sets.id), COUNT(change_items.id) FROM change_sets
             JOIN change_items ON change_items.change_set_id = change_sets.id
             WHERE change_sets.operation = 'savePersonWithRelationship'",
                [],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .expect("read change set count");
        assert_eq!((changes, items), (1, 3));

        let next_child = person("next-child", "project-a");
        let next_relationship = json!({
            "id": "mother-next-child", "projectId": "project-a",
            "fromPersonId": "mother", "toPersonId": "next-child",
            "category": "parent", "type": "biological", "sourceIds": [], "notes": ""
        });
        let next_args = json!([next_child, next_relationship]);
        assert!(matches!(
            service.apply_desktop_mutation_if_revision(
                "savePersonWithRelationship",
                &next_args,
                revision,
            ),
            Err(CoreError::RevisionConflict { .. })
        ));
        assert!(service
            .get_record(Resource::Person, "next-child")
            .expect("read child after conflict")
            .is_none());
        let legacy = service
            .apply_desktop_mutation_if_revision(
                "savePersonWithRelationship",
                &next_args,
                outcome.revision,
            )
            .expect("two-argument single-parent writes remain supported");
        assert_eq!(legacy.revision, outcome.revision + 1);
        assert_eq!(legacy.result["relationship"], next_args[1]);
    }

    #[test]
    fn desktop_mutations_are_validated_and_written_by_the_core() {
        let directory = tempdir().expect("create data directory");
        let database = directory.path().join("branchloom.sqlite3");
        let mut service = ApplicationService::open(&database).expect("open core");
        for (id, name) in [("project-a", "A"), ("project-b", "B")] {
            service
                .create_project_with_id(
                    id.to_owned(),
                    NewProject {
                        name: name.to_owned(),
                        description: String::new(),
                    },
                )
                .expect("create project");
        }
        for (id, project_id) in [("person-a", "project-a"), ("person-b", "project-b")] {
            service
                .put_record(
                    Resource::Person,
                    id,
                    project_id,
                    &json!({
                        "id": id,
                        "projectId": project_id,
                        "names": [{ "value": id, "type": "personal", "primary": true }],
                        "sex": "unknown",
                        "status": "unknown",
                        "biography": "",
                        "notes": "",
                        "updatedAt": "2026-01-01T00:00:00Z"
                    }),
                )
                .expect("create person");
        }
        let before = service.data_revision().expect("read revision");
        let cross_project = json!([{
            "id": "relationship-cross",
            "projectId": "project-a",
            "fromPersonId": "person-a",
            "toPersonId": "person-b",
            "category": "partner",
            "type": "married",
            "sourceIds": [],
            "notes": "",
            "updatedAt": "2026-01-01T00:00:00Z"
        }]);
        assert!(matches!(
            service.apply_desktop_mutation_if_revision(
                "saveRelationship",
                &cross_project,
                before,
            ),
            Err(CoreError::Validation(message)) if message.contains("another project")
        ));
        assert_eq!(service.data_revision().unwrap(), before);

        let valid = json!([{
            "id": "person-new",
            "projectId": "project-a",
            "names": [{ "value": "New", "type": "personal", "primary": true }],
            "sex": "unknown",
            "status": "unknown",
            "biography": "",
            "notes": "",
            "updatedAt": "2026-01-01T00:00:00Z"
        }]);
        let outcome = service
            .apply_desktop_mutation_if_revision("savePerson", &valid, before)
            .expect("save through desktop command");
        assert_eq!(outcome.result["id"], "person-new");
        assert_eq!(outcome.revision, before + 1);

        let snapshot = service.load_state().expect("load state").expect("state");
        let mut full_state: Value =
            serde_json::from_str(&snapshot.state_json).expect("parse state");
        full_state["relationships"]
            .as_array_mut()
            .expect("relationships")
            .push(cross_project[0].clone());
        let revision = service.data_revision().expect("read current revision");
        assert!(matches!(
            service.synchronize_state_if_revision(
                &full_state.to_string(),
                &snapshot.snapshot_payloads_json,
                revision,
            ),
            Err(CoreError::Validation(message)) if message.contains("another project")
        ));
        assert_eq!(service.data_revision().unwrap(), revision);
    }

    #[test]
    fn relation_type_lifecycle_locks_and_deletion_protection() {
        use crate::core::relation_type::{
            RelationColorToken, RelationDirection, RelationLineStyle, RelationTopology,
            RelationType,
        };

        let directory = tempdir().expect("temporary directory");
        let mut service =
            ApplicationService::open(directory.path().join("rt.sqlite3")).expect("open");
        service
            .create_project_with_id(
                "project-rt".to_owned(),
                NewProject {
                    name: "词表测试".to_owned(),
                    description: String::new(),
                },
            )
            .expect("create project");
        service
            .create_project_with_id(
                "project-other".to_owned(),
                NewProject {
                    name: "另一项目".to_owned(),
                    description: String::new(),
                },
            )
            .expect("create other project");

        // Import myth-literature preset and verify idempotency.
        let first = service
            .import_relation_type_preset("project-rt", "myth-literature")
            .expect("first preset import");
        assert_eq!(first.created.len(), 6);
        assert!(first.skipped_names.is_empty());

        let rev_after_first = service.data_revision().unwrap();
        let second = service
            .import_relation_type_preset("project-rt", "myth-literature")
            .expect("second idempotent preset import");
        assert!(second.created.is_empty());
        assert_eq!(second.skipped_names.len(), 6);
        assert_eq!(service.data_revision().unwrap(), rev_after_first);

        // Create custom type and verify normalized name uniqueness per (project, topology).
        let created = service
            .save_relation_type(
                RelationType {
                    id: String::new(),
                    project_id: "project-rt".to_owned(),
                    topology: RelationTopology::Association,
                    name: "  Ally  ".to_owned(),
                    direction: RelationDirection::Symmetric,
                    from_role: String::new(),
                    to_role: String::new(),
                    line_style: RelationLineStyle::Dotted,
                    color_token: RelationColorToken::Green,
                    description: "同盟".to_owned(),
                    sort_order: -5,
                    created_at: String::new(),
                    updated_at: String::new(),
                },
                None,
            )
            .expect("create custom relation type");
        assert_eq!(created.name, "Ally");
        assert!(!created.id.is_empty());

        // Duplicate normalized name in same project + same topology rejected.
        assert!(matches!(
            service.save_relation_type(
                RelationType {
                    id: String::new(),
                    name: " a l l y ".to_owned(),
                    ..created.clone()
                },
                None
            ),
            Err(CoreError::Validation(msg)) if msg.contains("duplicate relation type name")
        ));

        // Same name in different topology (partner) or different project is allowed!
        service
            .save_relation_type(
                RelationType {
                    id: String::new(),
                    topology: RelationTopology::Partner,
                    name: "ally".to_owned(),
                    direction: RelationDirection::Symmetric,
                    ..created.clone()
                },
                None,
            )
            .expect("same name in partner topology allowed");
        service
            .save_relation_type(
                RelationType {
                    id: String::new(),
                    project_id: "project-other".to_owned(),
                    name: "ally".to_owned(),
                    ..created.clone()
                },
                None,
            )
            .expect("same name in another project allowed");

        // Verify deterministic sorting: sortOrder asc, name asc, id asc.
        let listed = service.list_relation_types("project-rt").expect("list");
        assert_eq!(listed[0].id, created.id); // sort_order -5 comes first

        // Seed two people and a custom relationship referencing `created`.
        for (id, name) in [("p-b", "乙"), ("p-a", "甲")] {
            service
                .put_record(
                    Resource::Person,
                    id,
                    "project-rt",
                    &json!({
                        "id": id,
                        "projectId": "project-rt",
                        "names": [{ "value": name, "type": "personal", "primary": true }],
                        "sex": "unknown",
                        "status": "unknown",
                        "biography": "",
                        "notes": "",
                        "updatedAt": "2026-11-23T15:00:00Z"
                    }),
                )
                .expect("put person");
        }
        let rev = service.data_revision().unwrap();
        let saved_rel = service
            .apply_desktop_mutation_if_revision(
                "saveRelationship",
                &json!([{
                    "id": "rel-ally",
                    "projectId": "project-rt",
                    "fromPersonId": "p-b",
                    "toPersonId": "p-a",
                    "category": "association",
                    "type": "custom",
                    "relationTypeId": created.id,
                    "sourceIds": [],
                    "notes": ""
                }]),
                rev,
            )
            .expect("save symmetric association");
        // Symmetric endpoints normalized lexicographically (p-a <= p-b).
        assert_eq!(saved_rel.result["fromPersonId"], "p-a");
        assert_eq!(saved_rel.result["toPersonId"], "p-b");

        // Attach a publication plan referencing `created.id`.
        let plan_id = "019a1100-0000-7000-8000-000000000099";
        let plan = json!({
            "id": plan_id,
            "name": "测试方案",
            "format": "chart",
            "title": "关系网",
            "subtitle": "",
            "editor": "",
            "edition": "",
            "date": "",
            "preface": "",
            "scope": {
                "mode": "all",
                "roots": [],
                "generations": null,
                "startGeneration": 1,
                "partners": true,
                "parentTypes": ["biological"],
                "associationMode": "withinSelected",
                "customRelationTypeIds": [created.id],
                "exclude": []
            },
            "chapters": ["tree"],
            "fields": ["names"],
            "paper": { "widthMm": 210.0, "heightMm": 297.0, "marginMm": 18.0, "gutterMm": 8.0, "fontSize": 12.0, "duplex": false },
            "chart": { "tiled": true, "fontSize": 10.0, "overlapMm": 5.0, "associationLineTypeIds": [created.id] },
            "coverAttachmentId": null,
            "images": [],
            "appendices": []
        });
        let rev = service.data_revision().unwrap();
        service
            .update_project_value_if_revision(
                "project-rt",
                &json!({ "publicationPlans": [plan] }),
                rev,
            )
            .expect("attach plan");

        let usage = service
            .get_relation_type_usage("project-rt", &created.id)
            .expect("usage");
        assert_eq!(usage.relationships, 1);
        assert_eq!(usage.publication_plans, 1);

        // Editing name/description while referenced is allowed, but changing direction or topology is locked!
        let renamed = service
            .save_relation_type(
                RelationType {
                    name: "盟友".to_owned(),
                    description: "更新说明".to_owned(),
                    ..created.clone()
                },
                None,
            )
            .expect("rename while referenced");
        assert_eq!(renamed.name, "盟友");

        assert!(matches!(
            service.save_relation_type(
                RelationType {
                    direction: RelationDirection::Directed,
                    from_role: "甲".to_owned(),
                    to_role: "乙".to_owned(),
                    ..renamed.clone()
                },
                None
            ),
            Err(CoreError::Validation(msg)) if msg.contains("topology or direction")
        ));
        assert!(matches!(
            service.save_relation_type(
                RelationType {
                    topology: RelationTopology::Partner,
                    ..renamed.clone()
                },
                None
            ),
            Err(CoreError::Validation(msg)) if msg.contains("topology or direction")
        ));

        // Deleting while referenced by relationship fails with RELATION_TYPE_IN_USE and structured details.
        let delete_err = service
            .delete_relation_type("project-rt", &created.id)
            .expect_err("must reject delete in use");
        assert!(delete_err.to_string().contains("RELATION_TYPE_IN_USE"));
        assert!(matches!(
            delete_err,
            CoreError::RelationTypeInUse {
                relationships: 1,
                publication_plans: 1,
                ref relationship_ids,
                ..
            } if relationship_ids == &["rel-ally"]
        ));

        // Remove the referencing relationship -> delete succeeds even though PublicationPlan still references it,
        // and PublicationPlan is NOT silently rewritten.
        service
            .delete_record(Resource::Relationship, "rel-ally")
            .expect("delete relationship");
        service
            .delete_relation_type("project-rt", &created.id)
            .expect("delete unused relation type");
        assert!(service
            .get_relation_type("project-rt", &created.id)
            .unwrap()
            .is_none());
        let project_after = service.get_project("project-rt").unwrap();
        assert_eq!(
            project_after.publication_plans[0]["scope"]["customRelationTypeIds"][0],
            created.id
        );
    }

    #[test]
    fn dionysus_mythology_fixture_supports_multi_edges_cycles_self_loops_and_atomic_batch() {
        let directory = tempdir().expect("temporary directory");
        let mut service =
            ApplicationService::open(directory.path().join("dionysus.sqlite3")).expect("open");
        service
            .create_project_with_id(
                "project-myth".to_owned(),
                NewProject {
                    name: "酒神颂神话人物网".to_owned(),
                    description: String::new(),
                },
            )
            .expect("create project");
        let preset = service
            .import_relation_type_preset("project-myth", "myth-literature")
            .expect("import myth preset");
        let rt_id = |name: &str| {
            preset
                .created
                .iter()
                .find(|rt| rt.name == name)
                .expect("preset item")
                .id
                .clone()
        };
        let rt_rebirth = rt_id("二次孕育");
        let rt_mentor = rt_id("师徒");
        let rt_worship = rt_id("神祇与信徒");
        let rt_rival = rt_id("宿敌");
        let rt_avatar = rt_id("化身");

        // Atomic batch creating Dionysus/Olympian cast + multi-partner, consanguineous marriage,
        // legendary traditions, self-loop, kinship cycle, non-kin characters, and multi-edges between same pair.
        let batch_input = json!({
            "actions": [
                { "resource": "person", "action": "create", "ref": "cronus", "payload": { "names": [{ "value": "克洛诺斯", "type": "personal", "primary": true }] } },
                { "resource": "person", "action": "create", "ref": "zeus", "payload": { "names": [{ "value": "宙斯", "type": "personal", "primary": true }] } },
                { "resource": "person", "action": "create", "ref": "hera", "payload": { "names": [{ "value": "赫拉", "type": "personal", "primary": true }] } },
                { "resource": "person", "action": "create", "ref": "semele", "payload": { "names": [{ "value": "塞墨勒", "type": "personal", "primary": true }] } },
                { "resource": "person", "action": "create", "ref": "persephone", "payload": { "names": [{ "value": "珀耳塞福涅", "type": "personal", "primary": true }] } },
                { "resource": "person", "action": "create", "ref": "dionysus", "payload": { "names": [{ "value": "狄俄尼索斯", "type": "personal", "primary": true }] } },
                { "resource": "person", "action": "create", "ref": "silenus", "payload": { "names": [{ "value": "西勒诺斯", "type": "personal", "primary": true }] } },
                { "resource": "person", "action": "create", "ref": "maenads", "payload": { "names": [{ "value": "迈那得斯", "type": "personal", "primary": true }] } },
                { "resource": "person", "action": "create", "ref": "pentheus", "payload": { "names": [{ "value": "彭透斯", "type": "personal", "primary": true }] } },

                // Siblings + spouses (Zeus & Hera)
                { "resource": "relationship", "action": "add", "payload": { "fromPersonId": { "ref": "cronus" }, "toPersonId": { "ref": "zeus" }, "category": "parent", "type": "biological" } },
                { "resource": "relationship", "action": "add", "payload": { "fromPersonId": { "ref": "cronus" }, "toPersonId": { "ref": "hera" }, "category": "parent", "type": "biological" } },
                { "resource": "relationship", "action": "add", "payload": { "fromPersonId": { "ref": "zeus" }, "toPersonId": { "ref": "hera" }, "category": "partner", "type": "married" } },
                // Multi-partner (Zeus with Semele & Persephone)
                { "resource": "relationship", "action": "add", "payload": { "fromPersonId": { "ref": "zeus" }, "toPersonId": { "ref": "semele" }, "category": "partner", "type": "partner" } },
                { "resource": "relationship", "action": "add", "payload": { "fromPersonId": { "ref": "zeus" }, "toPersonId": { "ref": "persephone" }, "category": "partner", "type": "partner", "certainty": "legendary", "tradition": "俄耳甫斯教传统" } },
                // Custom parent (二次孕育) + legendary tradition
                { "resource": "relationship", "action": "add", "payload": { "fromPersonId": { "ref": "zeus" }, "toPersonId": { "ref": "dionysus" }, "category": "parent", "type": "custom", "relationTypeId": rt_rebirth, "certainty": "legendary", "tradition": "欧里庇得斯《酒神的伴侣》" } },
                { "resource": "relationship", "action": "add", "payload": { "fromPersonId": { "ref": "semele" }, "toPersonId": { "ref": "dionysus" }, "category": "parent", "type": "biological" } },
                { "resource": "relationship", "action": "add", "payload": { "fromPersonId": { "ref": "persephone" }, "toPersonId": { "ref": "dionysus" }, "category": "parent", "type": "biological", "certainty": "disputed", "tradition": "俄耳甫斯教传统" } },
                // Non-kin directed associations (师徒, 神祇与信徒)
                { "resource": "relationship", "action": "add", "payload": { "fromPersonId": { "ref": "silenus" }, "toPersonId": { "ref": "dionysus" }, "category": "association", "type": "custom", "relationTypeId": rt_mentor, "certainty": "legendary", "tradition": "古希腊狄俄尼索斯神话" } },
                { "resource": "relationship", "action": "add", "payload": { "fromPersonId": { "ref": "dionysus" }, "toPersonId": { "ref": "maenads" }, "category": "association", "type": "custom", "relationTypeId": rt_worship } },
                // Multi-edge same pair (Dionysus & Pentheus: biological/kinship + 宿敌)
                { "resource": "relationship", "action": "add", "payload": { "fromPersonId": { "ref": "dionysus" }, "toPersonId": { "ref": "pentheus" }, "category": "association", "type": "custom", "relationTypeId": rt_rival, "tradition": "欧里庇得斯《酒神的伴侣》" } },
                // Self-loop (化身: Dionysus -> Dionysus) + kinship cycle (Dionysus -> Cronus)
                { "resource": "relationship", "action": "add", "payload": { "fromPersonId": { "ref": "dionysus" }, "toPersonId": { "ref": "dionysus" }, "category": "association", "type": "custom", "relationTypeId": rt_avatar } },
                { "resource": "relationship", "action": "add", "payload": { "fromPersonId": { "ref": "dionysus" }, "toPersonId": { "ref": "cronus" }, "category": "parent", "type": "guardian", "certainty": "legendary" } }
            ]
        });

        let plan = service
            .plan_person_relationship_batch("project-myth", &batch_input)
            .expect("plan mythology batch");
        assert!(plan.high_risk);
        let applied = service
            .apply_person_relationship_batch(&plan)
            .expect("apply mythology batch");
        assert_eq!(applied.records.len(), 22);

        // Reject duplicate reversed symmetric association (Pentheus <-> Dionysus 宿敌).
        let dionysus_id = plan.reference_ids["dionysus"].clone();
        let pentheus_id = plan.reference_ids["pentheus"].clone();
        let rev = service.data_revision().unwrap();
        assert!(matches!(
            service.put_record_from_cli_if_revision(
                Resource::Relationship,
                "rel-dup-rival",
                "project-myth",
                &json!({
                    "id": "rel-dup-rival",
                    "projectId": "project-myth",
                    "fromPersonId": pentheus_id,
                    "toPersonId": dionysus_id,
                    "category": "association",
                    "type": "custom",
                    "relationTypeId": rt_rival,
                    "sourceIds": [],
                    "notes": ""
                }),
                rev,
            ),
            Err(CoreError::Validation(msg)) if msg.contains("duplicate relationship")
        ));

        // Allow another distinct custom association between the same pair (e.g. 师徒).
        service
            .put_record_from_cli_if_revision(
                Resource::Relationship,
                "rel-second-edge",
                "project-myth",
                &json!({
                    "id": "rel-second-edge",
                    "projectId": "project-myth",
                    "fromPersonId": dionysus_id,
                    "toPersonId": pentheus_id,
                    "category": "association",
                    "type": "custom",
                    "relationTypeId": rt_mentor,
                    "sourceIds": [],
                    "notes": ""
                }),
                rev,
            )
            .expect("distinct custom relationTypeId on same pair succeeds");

        // GEDCOM export preview & result report skipped custom/association relationships accurately.
        let preview = service
            .preview_project_gedcom_export("project-myth")
            .expect("preview gedcom");
        assert_eq!(preview.people, 9);
        assert_eq!(preview.relationships, 8); // 8 built-in parent/partner relationships
        assert_eq!(preview.skipped_custom_relationships, 6); // 1 custom parent + 5 associations
        assert_eq!(preview.skipped_relation_types, 6);
        assert!(preview
            .warnings
            .iter()
            .any(|w| w.contains("6 条自定义或关联关系")));

        let ged_path = directory.path().join("dionysus.ged");
        let exported = service
            .export_project_gedcom("project-myth", &ged_path)
            .expect("export gedcom");
        assert_eq!(exported, preview);
    }

    #[test]
    fn preview_and_save_as_copy_archive_remap_all_ids_and_preserve_original() {
        let directory = tempfile::tempdir().expect("temp dir");
        let mut service = ApplicationService::open(directory.path().join("branchloom.sqlite3"))
            .expect("open service");
        let project = service
            .create_project_with_id(
                "project-alpha".to_owned(),
                NewProject {
                    name: "林氏宗谱".to_owned(),
                    description: "测试项目".to_owned(),
                },
            )
            .expect("create project");
        let preset = service
            .import_relation_type_preset(&project.id, "myth-literature")
            .expect("import preset");
        let mentor_id = preset
            .created
            .iter()
            .find(|rt| rt.name == "师徒")
            .expect("mentor type")
            .id
            .clone();

        let batch = service
            .plan_person_relationship_batch(
                &project.id,
                &json!({
                    "actions": [
                        {
                            "resource": "person",
                            "action": "create",
                            "ref": "p1",
                            "payload": { "names": [{ "value": "林海", "type": "personal", "primary": true }], "status": "living", "notes": "" }
                        },
                        {
                            "resource": "person",
                            "action": "create",
                            "ref": "p2",
                            "payload": { "names": [{ "value": "林晨", "type": "personal", "primary": true }], "status": "living", "notes": "" }
                        },
                        {
                            "resource": "relationship",
                            "action": "add",
                            "payload": {
                                "category": "association",
                                "type": "custom",
                                "relationTypeId": mentor_id,
                                "fromPersonId": { "ref": "p1" },
                                "toPersonId": { "ref": "p2" },
                                "sourceIds": [],
                                "notes": ""
                            }
                        }
                    ]
                }),
            )
            .expect("plan batch");
        service
            .apply_person_relationship_batch(&batch)
            .expect("apply batch");

        let archive_path = directory.path().join("export.blp");
        service
            .export_project_archive(&project.id, &archive_path)
            .expect("export archive");
        let upper_archive_path = directory.path().join("export-upper.BLP");
        fs::copy(&archive_path, &upper_archive_path).expect("copy to uppercase .BLP");

        // Preview in same database detects existing project conflict and accurate counts (case-insensitive .BLP).
        let preview = service
            .preview_project_archive(&upper_archive_path)
            .expect("preview existing conflict");
        assert_eq!(preview.project_id, "project-alpha");
        assert_eq!(preview.project_name, "林氏宗谱");
        assert_eq!(preview.format_version, "1.2.0");
        assert_eq!(preview.people, 2);
        assert_eq!(preview.relationships, 1);
        assert_eq!(preview.relation_types, preset.created.len());
        let existing = preview.existing_project.expect("existing project summary");
        assert_eq!(existing.id, "project-alpha");
        assert_eq!(existing.name, "林氏宗谱");

        // Reject invalid extension & corrupted archive cleanly.
        let wrong_ext = directory.path().join("notes.txt");
        fs::write(&wrong_ext, b"not blp").unwrap();
        assert!(service.preview_project_archive(&wrong_ext).is_err());
        let corrupt_blp = directory.path().join("broken.blp");
        fs::write(&corrupt_blp, b"corrupt zip bytes").unwrap();
        assert!(service.preview_project_archive(&corrupt_blp).is_err());

        // Save as new copy allocates fresh UUIDs across every collection without disturbing original.
        let copy = service
            .import_project_archive_as_copy(&archive_path, Some("林氏宗谱（另存）"))
            .expect("import as copy");
        assert_ne!(copy.id, project.id);
        assert_eq!(copy.name, "林氏宗谱（另存）");
        assert_eq!(service.list_projects().unwrap().len(), 2);

        let orig_people = service.list_records(Resource::Person, &project.id).unwrap();
        let copy_people = service.list_records(Resource::Person, &copy.id).unwrap();
        assert_eq!(orig_people.len(), 2);
        assert_eq!(copy_people.len(), 2);
        for p in &copy_people {
            let id = p["id"].as_str().unwrap();
            assert!(!orig_people.iter().any(|op| op["id"].as_str() == Some(id)));
        }

        let copy_rels = service
            .list_records(Resource::Relationship, &copy.id)
            .unwrap();
        assert_eq!(copy_rels.len(), 1);
        let copy_rel = &copy_rels[0];
        let copy_rts = service.list_relation_types(&copy.id).unwrap();
        assert_eq!(copy_rts.len(), preset.created.len());
        let copy_rt_id = copy_rel["relationTypeId"].as_str().unwrap();
        assert_ne!(copy_rt_id, mentor_id);
        assert!(copy_rts.iter().any(|rt| rt.id == copy_rt_id));

        // Preview in a clean database has existing_project == None.
        let clean_dir = tempfile::tempdir().expect("clean dir");
        let clean_service = ApplicationService::open(clean_dir.path().join("branchloom.sqlite3"))
            .expect("open clean");
        let clean_preview = clean_service
            .preview_project_archive(&archive_path)
            .expect("preview in clean db");
        assert!(clean_preview.existing_project.is_none());
    }

    #[test]
    fn desktop_project_display_style_validates_and_roundtrips_through_blp_archive() {
        let directory = tempdir().expect("temporary directory");
        let mut service = ApplicationService::open(directory.path().join("branchloom.sqlite3"))
            .expect("open service");
        let created = service
            .create_project_with_id(
                "project-style".to_owned(),
                NewProject {
                    name: "视觉风格家谱".to_owned(),
                    description: String::new(),
                },
            )
            .expect("create project");
        assert_eq!(created.display_style, None);

        let rev = service.data_revision().expect("read revision");
        assert!(matches!(
            service.apply_desktop_mutation_if_revision(
                "updateProject",
                &json!(["project-style", { "displayStyle": { "theme": "retro" } }]),
                rev,
            ),
            Err(CoreError::Validation(_))
        ));
        assert!(matches!(
            service.apply_desktop_mutation_if_revision(
                "updateProject",
                &json!(["project-style", { "displayStyle": { "theme": "studio", "edgeRouting": "elbow" } }]),
                rev,
            ),
            Err(CoreError::Validation(_))
        ));

        let mutated = service
            .apply_desktop_mutation_if_revision(
                "updateProject",
                &json!([
                    "project-style",
                    {
                        "displayStyle": {
                            "theme": "obsidian",
                            "edgeRouting": "bezier"
                        }
                    }
                ]),
                rev,
            )
            .expect("update displayStyle");
        assert_eq!(
            mutated.result["displayStyle"],
            json!({ "theme": "obsidian", "edgeRouting": "bezier" })
        );

        let archive = directory.path().join("styled.blp");
        service
            .export_project_archive("project-style", &archive)
            .expect("export styled .blp");

        let copy = service
            .import_project_archive_as_copy(&archive, Some("视觉风格副本"))
            .expect("import as copy");
        assert_eq!(
            copy.display_style,
            Some(crate::core::project::ProjectDisplayStyle {
                theme: "obsidian".to_owned(),
                edge_routing: Some("bezier".to_owned()),
            })
        );

        let fresh_dir = tempdir().expect("fresh directory");
        let mut fresh = ApplicationService::open(fresh_dir.path().join("branchloom.sqlite3"))
            .expect("open fresh service");
        let imported = fresh
            .import_project_archive(&archive, false)
            .expect("import styled .blp");
        assert_eq!(imported.display_style, copy.display_style);
    }
}
