use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Write};
use std::path::{Component, Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use sha2::{Digest, Sha256};
use tempfile::TempDir;
use uuid::Uuid;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

use crate::core::error::{CoreError, CoreResult};
use crate::core::relation_type::{
    is_relationship_symmetric, normalize_and_validate_relation_type, normalize_relation_type_name,
    RelationType, RelationshipCertainty, MAX_RELATIONSHIP_TRADITION_CHARS,
};

pub const PROJECT_FORMAT_VERSION: &str = "1.2.0";
pub const ARCHIVE_EXTENSION: &str = "blp";
const MANIFEST_PATH: &str = "branchloom.jsonld";
const PROJECT_PATH: &str = "project.jsonld";
const CONTEXT_PATH: &str = "context/branchloom-v1.jsonld";
const CONTEXT_URI: &str = "https://branchloom.app/context/v1";
const MAX_ARCHIVE_ENTRY_BYTES: u64 = 512 * 1024 * 1024;
const MAX_ARCHIVE_TOTAL_BYTES: u64 = 4 * 1024 * 1024 * 1024;
const SUPPORTED_REQUIRED_FEATURES: &[&str] = &[
    "core",
    "organizations",
    "careers",
    "person-titles",
    "git-lfs-media",
    "relation-types",
];

pub const PROJECT_COLLECTIONS: [(&str, &str, &str); 13] = [
    ("people", "people", "Person"),
    ("organizations", "organizations", "Organization"),
    ("careers", "careers", "Career"),
    ("personTitles", "person-titles", "PersonTitle"),
    ("relationships", "relationships", "Relationship"),
    ("relationTypes", "relation-types", "RelationType"),
    ("events", "events", "Event"),
    ("places", "places", "Place"),
    ("sources", "sources", "Source"),
    ("citations", "citations", "Citation"),
    ("attachments", "attachments", "Attachment"),
    ("attachmentLinks", "attachment-links", "AttachmentLink"),
    ("issues", "manual-issues", "Issue"),
];

const CONTEXT_DOCUMENT: &str = r#"{
  "@context": {
    "@version": 1.1,
    "@vocab": "https://branchloom.app/schema/v1#",
    "id": "@id",
    "type": "@type"
  }
}
"#;

#[derive(Clone, Debug, PartialEq)]
pub struct ProjectData {
    pub project: Value,
    pub collections: BTreeMap<String, Vec<Value>>,
}

impl ProjectData {
    pub fn project_id(&self) -> CoreResult<&str> {
        required_string(&self.project, "id")
    }

    pub fn validate(&self) -> CoreResult<()> {
        crate::publication::plan::validate_plans(self.project.get("publicationPlans"))?;
        crate::core::project::validate_display_style(self.project.get("displayStyle"))?;
        let project_id = self.project_id()?;
        validate_identifier(project_id, "project id")?;
        let mut relation_types_by_id = BTreeMap::new();
        let mut relation_type_names = BTreeSet::new();
        for (collection, _, _) in PROJECT_COLLECTIONS {
            let entities = self.collections.get(collection).ok_or_else(|| {
                CoreError::Validation(format!("project collection is missing: {collection}"))
            })?;
            let mut ids = BTreeSet::new();
            for entity in entities {
                if collection == "places" {
                    crate::core::place::validate_coordinates(entity.get("coordinates"))?;
                }
                let id = required_string(entity, "id")?;
                validate_identifier(id, "entity id")?;
                if !ids.insert(id.to_owned()) {
                    return Err(CoreError::Validation(format!(
                        "duplicate id in {collection}: {id}"
                    )));
                }
                if required_string(entity, "projectId")? != project_id {
                    return Err(CoreError::Validation(format!(
                        "{collection}/{id} belongs to a different project"
                    )));
                }
                if collection == "relationTypes" {
                    let mut relation_type: RelationType = serde_json::from_value(entity.clone())?;
                    normalize_and_validate_relation_type(&mut relation_type)?;
                    let normalized = normalize_relation_type_name(&relation_type.name);
                    if !relation_type_names.insert((relation_type.topology, normalized)) {
                        return Err(CoreError::Validation(format!(
                            "duplicate relation type name for topology {}: {}",
                            relation_type.topology.as_str(),
                            relation_type.name
                        )));
                    }
                    relation_types_by_id.insert(id.to_owned(), relation_type.topology);
                }
            }
        }
        if let Some(relationships) = self.collections.get("relationships") {
            for relationship in relationships {
                let category = relationship
                    .get("category")
                    .and_then(Value::as_str)
                    .unwrap_or_default();
                let kind = relationship
                    .get("type")
                    .and_then(Value::as_str)
                    .unwrap_or_default();
                if category == "association" && kind != "custom" {
                    return Err(CoreError::Validation(
                        "relationship.type must be custom when category is association".to_owned(),
                    ));
                }
                if !category.is_empty() && !matches!(category, "parent" | "partner" | "association")
                {
                    return Err(CoreError::Validation(format!(
                        "invalid relationship.category: {category}"
                    )));
                }
                if !kind.is_empty() {
                    let valid_kind = match category {
                        "parent" => matches!(
                            kind,
                            "biological" | "adoptive" | "step" | "guardian" | "custom"
                        ),
                        "partner" => matches!(
                            kind,
                            "engaged" | "married" | "partner" | "separated" | "divorced" | "custom"
                        ),
                        "association" => kind == "custom",
                        _ => true,
                    };
                    if !valid_kind {
                        return Err(CoreError::Validation(format!(
                            "invalid relationship.type '{kind}' for category '{category}'"
                        )));
                    }
                }
                if let Some(certainty) = relationship.get("certainty") {
                    let Some(certainty) = certainty.as_str() else {
                        return Err(CoreError::Validation(
                            "relationship.certainty must be a string".to_owned(),
                        ));
                    };
                    if RelationshipCertainty::parse(certainty).is_none() {
                        return Err(CoreError::Validation(format!(
                            "invalid relationship.certainty: {certainty}"
                        )));
                    }
                }
                if let Some(tradition) = relationship.get("tradition") {
                    let Some(tradition) = tradition.as_str() else {
                        return Err(CoreError::Validation(
                            "relationship.tradition must be a string".to_owned(),
                        ));
                    };
                    if tradition.chars().count() > MAX_RELATIONSHIP_TRADITION_CHARS {
                        return Err(CoreError::Validation(format!(
                            "relationship.tradition must be at most {MAX_RELATIONSHIP_TRADITION_CHARS} characters"
                        )));
                    }
                }
                if kind == "custom" {
                    let rt_id = required_string(relationship, "relationTypeId")?;
                    let topology = relation_types_by_id.get(rt_id).ok_or_else(|| {
                        CoreError::Validation(format!(
                            "relationship references missing relationType: {rt_id}"
                        ))
                    })?;
                    if topology.as_str() != category {
                        return Err(CoreError::Validation(format!(
                            "relationship category {category} does not match relationType topology {}",
                            topology.as_str()
                        )));
                    }
                } else if relationship
                    .get("relationTypeId")
                    .is_some_and(|value| !value.is_null())
                {
                    return Err(CoreError::Validation(
                        "relationship.relationTypeId is only allowed when type is custom"
                            .to_owned(),
                    ));
                }
            }
        }
        Ok(())
    }

    pub fn remap_for_copy(&mut self, custom_name: Option<&str>) -> CoreResult<String> {
        self.validate()?;
        let old_project_id = self.project_id()?.to_owned();
        let new_project_id = Uuid::new_v4().to_string();
        let mut id_map = BTreeMap::new();
        id_map.insert(old_project_id, new_project_id.clone());

        if let Some(plans) = self
            .project
            .get("publicationPlans")
            .and_then(Value::as_array)
        {
            for plan in plans {
                if let Some(id) = plan.get("id").and_then(Value::as_str) {
                    id_map
                        .entry(id.to_owned())
                        .or_insert_with(|| Uuid::new_v4().to_string());
                }
            }
        }
        for (collection, _, _) in PROJECT_COLLECTIONS {
            if let Some(entities) = self.collections.get(collection) {
                for entity in entities {
                    let id = required_string(entity, "id")?;
                    id_map
                        .entry(id.to_owned())
                        .or_insert_with(|| Uuid::new_v4().to_string());
                }
            }
        }

        remap_json_ids(&mut self.project, &id_map);
        for entities in self.collections.values_mut() {
            for entity in entities {
                remap_json_ids(entity, &id_map);
            }
        }

        let relation_types_by_id: BTreeMap<String, RelationType> = self
            .collections
            .get("relationTypes")
            .into_iter()
            .flatten()
            .filter_map(|item| serde_json::from_value::<RelationType>(item.clone()).ok())
            .map(|rt| (rt.id.clone(), rt))
            .collect();
        if let Some(relationships) = self.collections.get_mut("relationships") {
            for relationship in relationships {
                let category = relationship
                    .get("category")
                    .and_then(Value::as_str)
                    .unwrap_or_default();
                let relation_type = relationship
                    .get("relationTypeId")
                    .and_then(Value::as_str)
                    .and_then(|id| relation_types_by_id.get(id));
                if is_relationship_symmetric(category, relation_type) {
                    if let Some(object) = relationship.as_object_mut() {
                        let from = object
                            .get("fromPersonId")
                            .and_then(Value::as_str)
                            .map(str::to_owned);
                        let to = object
                            .get("toPersonId")
                            .and_then(Value::as_str)
                            .map(str::to_owned);
                        if let (Some(from), Some(to)) = (from, to) {
                            if from > to {
                                object.insert("fromPersonId".to_owned(), Value::String(to));
                                object.insert("toPersonId".to_owned(), Value::String(from));
                            }
                        }
                    }
                }
            }
        }

        if let Some(project_object) = self.project.as_object_mut() {
            let trimmed_custom = custom_name.map(str::trim).filter(|name| !name.is_empty());
            if let Some(name) = trimmed_custom {
                project_object.insert("name".to_owned(), Value::String(name.to_owned()));
            }
            project_object.remove("lastBackupAt");
            project_object.remove("githubSync");
            project_object.insert("backupSchedule".to_owned(), Value::String("off".to_owned()));
        }

        self.validate()?;
        Ok(new_project_id)
    }
}

fn remap_json_ids(value: &mut Value, id_map: &BTreeMap<String, String>) {
    match value {
        Value::String(text) => {
            if let Some(replacement) = id_map.get(text.as_str()) {
                *text = replacement.clone();
            } else if let Some(bare) = text.strip_prefix("urn:uuid:") {
                if let Some(replacement) = id_map.get(bare) {
                    *text = format!("urn:uuid:{replacement}");
                }
            }
        }
        Value::Array(items) => {
            for item in items {
                remap_json_ids(item, id_map);
            }
        }
        Value::Object(map) => {
            let entries: Vec<(String, Value)> = std::mem::take(map).into_iter().collect();
            for (key, mut item) in entries {
                let next_key = id_map
                    .get(&key)
                    .cloned()
                    .or_else(|| {
                        key.strip_prefix("urn:uuid:")
                            .and_then(|bare| id_map.get(bare))
                            .map(|replacement| format!("urn:uuid:{replacement}"))
                    })
                    .unwrap_or(key);
                remap_json_ids(&mut item, id_map);
                map.insert(next_key, item);
            }
        }
        _ => {}
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ProjectTree {
    files: BTreeMap<String, Vec<u8>>,
}

impl ProjectTree {
    pub fn new(files: BTreeMap<String, Vec<u8>>) -> CoreResult<Self> {
        for path in files.keys() {
            validate_relative_path(path)?;
        }
        Ok(Self { files })
    }

    pub fn files(&self) -> &BTreeMap<String, Vec<u8>> {
        &self.files
    }

    pub fn into_files(self) -> BTreeMap<String, Vec<u8>> {
        self.files
    }

    pub fn rebuild_manifest(mut files: BTreeMap<String, Vec<u8>>) -> CoreResult<Self> {
        files.remove(MANIFEST_PATH);
        let project = parse_jsonld_record(
            files
                .get(PROJECT_PATH)
                .ok_or_else(|| {
                    CoreError::Validation(format!("project file is missing: {PROJECT_PATH}"))
                })?
                .as_slice(),
        )?;
        let project_id = required_string(&project, "id")?.to_owned();
        let checksums = files
            .iter()
            .map(|(path, bytes)| (path.clone(), sha256_hex(bytes)))
            .collect::<BTreeMap<_, _>>();
        files.insert(
            MANIFEST_PATH.to_owned(),
            canonical_pretty_json(&serde_json::to_value(ProjectManifest::new(
                project_id, checksums,
            ))?)?,
        );
        let tree = Self::new(files)?;
        tree.validate_manifest()?;
        Ok(tree)
    }

    pub fn from_project_data(data: &ProjectData, attachments_root: &Path) -> CoreResult<Self> {
        data.validate()?;
        let project_id = data.project_id()?;
        let mut files = BTreeMap::new();
        files.insert(
            CONTEXT_PATH.to_owned(),
            CONTEXT_DOCUMENT.as_bytes().to_vec(),
        );
        files.insert(
            PROJECT_PATH.to_owned(),
            canonical_pretty_json(&jsonld_entity(&data.project, "Project", project_id))?,
        );

        for (collection, directory, entity_type) in PROJECT_COLLECTIONS {
            let entities = data
                .collections
                .get(collection)
                .expect("project collections validated");
            for entity in entities {
                let id = required_string(entity, "id")?;
                let prefix = identifier_prefix(id);
                let path = format!("data/{directory}/{prefix}/{id}.jsonld");
                files.insert(
                    path,
                    canonical_pretty_json(&jsonld_entity(entity, entity_type, id))?,
                );
            }
        }

        add_attachment_content(&mut files, data, attachments_root, project_id)?;
        files.insert(
            ".gitattributes".to_owned(),
            b"*.json text eol=lf\n*.jsonld text eol=lf\nmedia/** filter=lfs diff=lfs merge=lfs -text\n"
                .to_vec(),
        );

        let checksums = files
            .iter()
            .map(|(path, bytes)| (path.clone(), sha256_hex(bytes)))
            .collect::<BTreeMap<_, _>>();
        let manifest = ProjectManifest::new(project_id.to_owned(), checksums);
        files.insert(
            MANIFEST_PATH.to_owned(),
            canonical_pretty_json(&serde_json::to_value(manifest)?)?,
        );
        Self::new(files)
    }

    pub fn format_version(&self) -> CoreResult<String> {
        let manifest: ProjectManifest = serde_json::from_slice(self.required_file(MANIFEST_PATH)?)?;
        Ok(manifest.format_version)
    }

    pub fn parse_project_data(&self) -> CoreResult<ProjectData> {
        self.validate_manifest()?;
        let manifest: ProjectManifest = serde_json::from_slice(self.required_file(MANIFEST_PATH)?)?;
        let project = parse_jsonld_record(self.required_file(PROJECT_PATH)?)?;
        let project_id = required_string(&project, "id")?.to_owned();
        if manifest.project_id != project_id {
            return Err(CoreError::Validation(
                "manifest and project file use different project ids".to_owned(),
            ));
        }
        let mut collections = BTreeMap::new();

        for (collection, directory, _) in PROJECT_COLLECTIONS {
            let prefix = format!("data/{directory}/");
            let mut entities = Vec::new();
            for (path, bytes) in self.files.range(prefix.clone()..) {
                if !path.starts_with(&prefix) {
                    break;
                }
                if !path.ends_with(".jsonld") {
                    return Err(CoreError::Validation(format!(
                        "unexpected file in {prefix}: {path}"
                    )));
                }
                let entity = parse_jsonld_record(bytes)?;
                if required_string(&entity, "projectId")? != project_id {
                    return Err(CoreError::Validation(format!(
                        "record belongs to a different project: {path}"
                    )));
                }
                entities.push(entity);
            }
            entities.sort_by(|left, right| value_string(left, "id").cmp(value_string(right, "id")));
            collections.insert(collection.to_owned(), entities);
        }

        let data = ProjectData {
            project,
            collections,
        };
        data.validate()?;
        self.validate_attachment_content(&data)?;
        Ok(data)
    }

    pub fn validate_manifest(&self) -> CoreResult<()> {
        let manifest: ProjectManifest = serde_json::from_slice(self.required_file(MANIFEST_PATH)?)?;
        if !matches!(
            manifest.format_version.as_str(),
            "1.0.0" | "1.1.0" | "1.2.0"
        ) {
            return Err(CoreError::Validation(format!(
                "unsupported project format version: {}",
                manifest.format_version
            )));
        }
        for feature in &manifest.required_features {
            if !SUPPORTED_REQUIRED_FEATURES.contains(&feature.as_str()) {
                return Err(CoreError::Validation(format!(
                    "unsupported required project feature: {feature}"
                )));
            }
        }
        if manifest.context != CONTEXT_URI
            || manifest.entity_type != "BranchloomRepository"
            || manifest.id != format!("urn:branchloom:repository:{}", manifest.project_id)
        {
            return Err(CoreError::Validation(
                "project manifest identity is invalid".to_owned(),
            ));
        }
        validate_identifier(&manifest.project_id, "project id")?;

        let actual_paths = self
            .files
            .keys()
            .filter(|path| path.as_str() != MANIFEST_PATH)
            .cloned()
            .collect::<BTreeSet<_>>();
        let expected_paths = manifest.files.keys().cloned().collect::<BTreeSet<_>>();
        if actual_paths != expected_paths {
            return Err(CoreError::Validation(
                "project manifest file list does not match the package".to_owned(),
            ));
        }
        for (path, expected_hash) in manifest.files {
            let bytes = self.required_file(&path)?;
            if sha256_hex(bytes) != expected_hash {
                return Err(CoreError::Validation(format!(
                    "project file checksum does not match: {path}"
                )));
            }
        }
        Ok(())
    }

    pub fn write_directory(&self, directory: &Path) -> CoreResult<()> {
        if directory.exists() {
            return Err(CoreError::Validation(format!(
                "destination already exists: {}",
                directory.display()
            )));
        }
        fs::create_dir_all(directory)?;
        let write_result = (|| -> CoreResult<()> {
            for (relative_path, bytes) in &self.files {
                let path = directory.join(relative_path);
                if let Some(parent) = path.parent() {
                    fs::create_dir_all(parent)?;
                }
                write_new_file(&path, bytes)?;
            }
            Ok(())
        })();
        if write_result.is_err() {
            let _ = fs::remove_dir_all(directory);
        }
        write_result
    }

    pub fn read_directory(directory: &Path) -> CoreResult<Self> {
        if !directory.is_dir() {
            return Err(CoreError::Validation(format!(
                "project directory does not exist: {}",
                directory.display()
            )));
        }
        let mut files = BTreeMap::new();
        read_directory_files(directory, directory, &mut files)?;
        let tree = Self::new(files)?;
        tree.validate_manifest()?;
        Ok(tree)
    }

    pub fn write_archive(&self, destination: &Path) -> CoreResult<()> {
        if destination.extension().and_then(|value| value.to_str()) != Some(ARCHIVE_EXTENSION) {
            return Err(CoreError::Validation(format!(
                "project archive must use .{ARCHIVE_EXTENSION}"
            )));
        }
        if destination.exists() {
            return Err(CoreError::Validation(format!(
                "destination already exists: {}",
                destination.display()
            )));
        }
        if let Some(parent) = destination.parent() {
            fs::create_dir_all(parent)?;
        }
        let temporary_path =
            destination.with_extension(format!("{ARCHIVE_EXTENSION}.pending-{}", Uuid::new_v4()));
        let write_result = (|| -> CoreResult<()> {
            let file = OpenOptions::new()
                .create_new(true)
                .write(true)
                .open(&temporary_path)?;
            let mut writer = ZipWriter::new(file);
            let options = SimpleFileOptions::default()
                .compression_method(CompressionMethod::Deflated)
                .unix_permissions(0o600);
            for (path, bytes) in &self.files {
                writer.start_file(path, options).map_err(zip_error)?;
                writer.write_all(bytes)?;
            }
            let file = writer.finish().map_err(zip_error)?;
            file.sync_all()?;
            fs::rename(&temporary_path, destination)?;
            Ok(())
        })();
        if write_result.is_err() {
            let _ = fs::remove_file(&temporary_path);
        }
        write_result
    }

    pub fn read_archive(source: &Path) -> CoreResult<Self> {
        let valid_ext = source
            .extension()
            .and_then(|value| value.to_str())
            .is_some_and(|ext| ext.eq_ignore_ascii_case(ARCHIVE_EXTENSION));
        if !valid_ext {
            return Err(CoreError::Validation(format!(
                "project archive must use .{ARCHIVE_EXTENSION}"
            )));
        }
        let file = File::open(source)?;
        let mut archive = ZipArchive::new(file).map_err(zip_error)?;
        let mut files = BTreeMap::new();
        let mut total_bytes = 0_u64;
        for index in 0..archive.len() {
            let mut entry = archive.by_index(index).map_err(zip_error)?;
            if entry.is_dir() {
                continue;
            }
            if entry.size() > MAX_ARCHIVE_ENTRY_BYTES {
                return Err(CoreError::Validation(format!(
                    "archive entry is too large: {}",
                    entry.name()
                )));
            }
            total_bytes = total_bytes
                .checked_add(entry.size())
                .ok_or_else(|| CoreError::Validation("archive size overflow".to_owned()))?;
            if total_bytes > MAX_ARCHIVE_TOTAL_BYTES {
                return Err(CoreError::Validation(
                    "archive expands beyond the supported size".to_owned(),
                ));
            }
            let path = entry
                .enclosed_name()
                .ok_or_else(|| {
                    CoreError::Validation(format!("unsafe archive path: {}", entry.name()))
                })?
                .to_string_lossy()
                .replace('\\', "/");
            validate_relative_path(&path)?;
            if files.contains_key(&path) {
                return Err(CoreError::Validation(format!(
                    "duplicate archive entry: {path}"
                )));
            }
            let mut bytes = Vec::with_capacity(
                usize::try_from(entry.size())
                    .map_err(|_| CoreError::Validation("archive entry is too large".to_owned()))?,
            );
            entry.read_to_end(&mut bytes)?;
            files.insert(path, bytes);
        }
        let tree = Self::new(files)?;
        tree.validate_manifest()?;
        Ok(tree)
    }

    pub fn install_attachments(
        &self,
        attachments_root: &Path,
        project_id: &str,
    ) -> CoreResult<InstalledAttachments> {
        validate_identifier(project_id, "project id")?;
        let destination_root = attachments_root.join(project_id);
        fs::create_dir_all(&destination_root)?;
        let staging = TempDir::new_in(attachments_root)?;
        let mut staged = Vec::new();

        for (path, bytes) in &self.files {
            let Some(hash) = media_hash_from_path(path)? else {
                continue;
            };
            if sha256_hex(bytes) != hash {
                return Err(CoreError::Validation(format!(
                    "attachment checksum does not match its path: {path}"
                )));
            }
            let final_path = destination_root.join(&hash);
            if final_path.exists() {
                if sha256_hex(&fs::read(&final_path)?) != hash {
                    return Err(CoreError::Validation(format!(
                        "existing attachment content is invalid: {hash}"
                    )));
                }
                continue;
            }
            let staged_path = staging.path().join(&hash);
            write_new_file(&staged_path, bytes)?;
            staged.push((staged_path, final_path));
        }

        let mut created = Vec::new();
        for (staged_path, final_path) in staged {
            fs::rename(staged_path, &final_path)?;
            created.push(final_path);
        }
        Ok(InstalledAttachments { created })
    }

    fn required_file(&self, path: &str) -> CoreResult<&[u8]> {
        self.files
            .get(path)
            .map(Vec::as_slice)
            .ok_or_else(|| CoreError::Validation(format!("project file is missing: {path}")))
    }

    fn validate_attachment_content(&self, data: &ProjectData) -> CoreResult<()> {
        let attachments = data
            .collections
            .get("attachments")
            .expect("attachment collection validated");
        for attachment in attachments {
            if attachment.get("missing").and_then(Value::as_bool) == Some(true) {
                continue;
            }
            let attachment_id = required_string(attachment, "id")?;
            let content_hash = required_string(attachment, "contentHash")?;
            validate_hash(content_hash)?;
            let media_path = format!("media/sha256/{}/{}", &content_hash[0..2], content_hash);
            let bytes = self.files.get(&media_path).ok_or_else(|| {
                CoreError::Validation(format!(
                    "attachment content is missing: {attachment_id} ({media_path})"
                ))
            })?;
            if sha256_hex(bytes) != content_hash {
                return Err(CoreError::Validation(format!(
                    "attachment content checksum does not match: {attachment_id}"
                )));
            }
            if let Some(size) = attachment.get("size") {
                let expected_size = size.as_u64().ok_or_else(|| {
                    CoreError::Validation(format!(
                        "attachment size must be a non-negative integer: {attachment_id}"
                    ))
                })?;
                if u64::try_from(bytes.len()).ok() != Some(expected_size) {
                    return Err(CoreError::Validation(format!(
                        "attachment content size does not match: {attachment_id}"
                    )));
                }
            }
        }
        Ok(())
    }
}

#[derive(Debug)]
pub struct InstalledAttachments {
    created: Vec<PathBuf>,
}

impl InstalledAttachments {
    pub fn commit(mut self) {
        self.created.clear();
    }
}

impl Drop for InstalledAttachments {
    fn drop(&mut self) {
        for path in &self.created {
            let _ = fs::remove_file(path);
        }
    }
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct ProjectManifest {
    #[serde(rename = "@context")]
    context: String,
    #[serde(rename = "@id")]
    id: String,
    #[serde(rename = "@type")]
    entity_type: String,
    format_version: String,
    project_id: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    required_features: Vec<String>,
    files: BTreeMap<String, String>,
}

impl ProjectManifest {
    fn new(project_id: String, files: BTreeMap<String, String>) -> Self {
        Self {
            context: CONTEXT_URI.to_owned(),
            id: format!("urn:branchloom:repository:{project_id}"),
            entity_type: "BranchloomRepository".to_owned(),
            format_version: PROJECT_FORMAT_VERSION.to_owned(),
            project_id,
            required_features: vec!["relation-types".to_owned()],
            files,
        }
    }
}

fn add_attachment_content(
    files: &mut BTreeMap<String, Vec<u8>>,
    data: &ProjectData,
    attachments_root: &Path,
    project_id: &str,
) -> CoreResult<()> {
    let attachments = data
        .collections
        .get("attachments")
        .expect("attachment collection validated");
    for attachment in attachments {
        let Some(content_hash) = attachment.get("contentHash").and_then(Value::as_str) else {
            continue;
        };
        validate_hash(content_hash)?;
        if attachment.get("missing").and_then(Value::as_bool) == Some(true) {
            continue;
        }
        let source = attachments_root.join(project_id).join(content_hash);
        let bytes = fs::read(&source).map_err(|error| {
            CoreError::Validation(format!(
                "attachment content is missing or unreadable ({}): {error}",
                source.display()
            ))
        })?;
        if sha256_hex(&bytes) != content_hash {
            return Err(CoreError::Validation(format!(
                "attachment content checksum does not match: {content_hash}"
            )));
        }
        files
            .entry(format!(
                "media/sha256/{}/{}",
                &content_hash[0..2],
                content_hash
            ))
            .or_insert(bytes);
    }
    Ok(())
}

fn jsonld_entity(value: &Value, entity_type: &str, id: &str) -> Value {
    let mut object = value.as_object().cloned().unwrap_or_default();
    object.insert("@context".to_owned(), Value::String(CONTEXT_URI.to_owned()));
    object.insert("@id".to_owned(), Value::String(format!("urn:uuid:{id}")));
    object.insert("@type".to_owned(), Value::String(entity_type.to_owned()));
    Value::Object(object)
}

fn parse_jsonld_record(bytes: &[u8]) -> CoreResult<Value> {
    let mut value: Value = serde_json::from_slice(bytes)?;
    let object = value
        .as_object_mut()
        .ok_or_else(|| CoreError::Validation("JSON-LD record must be an object".to_owned()))?;
    object.remove("@context");
    object.remove("@id");
    object.remove("@type");
    Ok(value)
}

fn canonical_pretty_json(value: &Value) -> CoreResult<Vec<u8>> {
    let canonical = canonical_value(value);
    let mut bytes = serde_json::to_vec_pretty(&canonical)?;
    bytes.push(b'\n');
    Ok(bytes)
}

fn canonical_value(value: &Value) -> Value {
    match value {
        Value::Array(values) => Value::Array(values.iter().map(canonical_value).collect()),
        Value::Object(object) => {
            let sorted = object
                .iter()
                .map(|(key, value)| (key.clone(), canonical_value(value)))
                .collect::<BTreeMap<_, _>>();
            Value::Object(sorted.into_iter().collect::<Map<_, _>>())
        }
        _ => value.clone(),
    }
}

fn read_directory_files(
    root: &Path,
    directory: &Path,
    files: &mut BTreeMap<String, Vec<u8>>,
) -> CoreResult<()> {
    let mut entries = fs::read_dir(directory)?.collect::<Result<Vec<_>, _>>()?;
    entries.sort_by_key(|entry| entry.file_name());
    for entry in entries {
        let path = entry.path();
        let file_type = entry.file_type()?;
        if file_type.is_symlink() {
            return Err(CoreError::Validation(format!(
                "project tree must not contain symlinks: {}",
                path.display()
            )));
        }
        if file_type.is_dir() {
            if entry.file_name() == ".git" {
                continue;
            }
            read_directory_files(root, &path, files)?;
        } else if file_type.is_file() {
            let relative = path
                .strip_prefix(root)
                .map_err(|_| CoreError::Validation("invalid project tree path".to_owned()))?
                .to_string_lossy()
                .replace('\\', "/");
            validate_relative_path(&relative)?;
            files.insert(relative, fs::read(path)?);
        }
    }
    Ok(())
}

fn media_hash_from_path(path: &str) -> CoreResult<Option<String>> {
    let Some(rest) = path.strip_prefix("media/sha256/") else {
        return Ok(None);
    };
    let mut components = rest.split('/');
    let prefix = components.next().unwrap_or_default();
    let hash = components.next().unwrap_or_default();
    if components.next().is_some() || prefix.len() != 2 || !hash.starts_with(prefix) {
        return Err(CoreError::Validation(format!(
            "invalid attachment path: {path}"
        )));
    }
    validate_hash(hash)?;
    Ok(Some(hash.to_owned()))
}

fn validate_hash(value: &str) -> CoreResult<()> {
    if value.len() != 64
        || !value
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
    {
        return Err(CoreError::Validation(format!(
            "invalid SHA-256 value: {value}"
        )));
    }
    Ok(())
}

fn validate_identifier(value: &str, label: &str) -> CoreResult<()> {
    if value.is_empty()
        || !value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_')
    {
        return Err(CoreError::Validation(format!("invalid {label}: {value}")));
    }
    Ok(())
}

fn validate_relative_path(value: &str) -> CoreResult<()> {
    if value.is_empty() || value.contains('\\') {
        return Err(CoreError::Validation(format!(
            "invalid project path: {value}"
        )));
    }
    let path = Path::new(value);
    if path.is_absolute()
        || path.components().any(|component| {
            matches!(
                component,
                Component::ParentDir | Component::RootDir | Component::Prefix(_)
            )
        })
    {
        return Err(CoreError::Validation(format!(
            "unsafe project path: {value}"
        )));
    }
    Ok(())
}

fn required_string<'a>(value: &'a Value, key: &str) -> CoreResult<&'a str> {
    value
        .get(key)
        .and_then(Value::as_str)
        .ok_or_else(|| CoreError::Validation(format!("record field must be a string: {key}")))
}

fn value_string<'a>(value: &'a Value, key: &str) -> &'a str {
    value.get(key).and_then(Value::as_str).unwrap_or_default()
}

fn identifier_prefix(value: &str) -> String {
    value
        .bytes()
        .filter(|byte| byte.is_ascii_alphanumeric())
        .take(2)
        .map(char::from)
        .collect::<String>()
        .to_ascii_lowercase()
}

fn sha256_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

fn write_new_file(path: &Path, bytes: &[u8]) -> CoreResult<()> {
    let mut file = OpenOptions::new().create_new(true).write(true).open(path)?;
    file.write_all(bytes)?;
    file.sync_all()?;
    Ok(())
}

fn zip_error(error: zip::result::ZipError) -> CoreError {
    CoreError::Validation(format!("invalid project archive: {error}"))
}

#[cfg(test)]
mod tests {
    use std::fs;

    use serde_json::json;
    use tempfile::tempdir;

    use super::*;

    #[test]
    fn archive_round_trip_matches_the_github_tree() {
        let directory = tempdir().expect("create temporary directory");
        let attachments_root = directory.path().join("attachments");
        fs::create_dir_all(attachments_root.join("project-test"))
            .expect("create attachment directory");
        let attachment_bytes = b"family photo";
        let attachment_hash = sha256_hex(attachment_bytes);
        fs::write(
            attachments_root.join("project-test").join(&attachment_hash),
            attachment_bytes,
        )
        .expect("write attachment");

        let mut data = test_project_data(&attachment_hash);
        data.collections.get_mut("places").expect("places").push(json!({
            "id": "place-test", "projectId": "project-test", "name": "GPS test place",
            "aliases": [], "notes": "", "coordinates": { "latitude": 26.0745, "longitude": 119.2965 }
        }));
        let tree =
            ProjectTree::from_project_data(&data, &attachments_root).expect("create project tree");
        let archive = directory.path().join("family.blp");
        tree.write_archive(&archive).expect("write project archive");
        let decoded = ProjectTree::read_archive(&archive).expect("read project archive");

        assert_eq!(decoded, tree);
        assert_eq!(
            ProjectTree::from_project_data(&data, &attachments_root).expect("repeat export"),
            tree
        );
        assert_eq!(
            decoded.parse_project_data().expect("parse project data"),
            data
        );
        assert_eq!(
            decoded
                .files()
                .get(&format!(
                    "media/sha256/{}/{}",
                    &attachment_hash[0..2],
                    attachment_hash
                ))
                .expect("attachment in archive"),
            attachment_bytes
        );
    }

    #[test]
    fn missing_attachment_metadata_is_exported_without_media_content() {
        let directory = tempdir().expect("create temporary directory");
        let attachment_hash = sha256_hex(b"known missing attachment");
        let mut data = test_project_data(&attachment_hash);
        data.collections
            .get_mut("attachments")
            .expect("attachment collection")[0]["missing"] = json!(true);

        let tree = ProjectTree::from_project_data(&data, &directory.path().join("attachments"))
            .expect("export missing attachment metadata");

        assert!(tree
            .files()
            .keys()
            .all(|path| !path.starts_with("media/sha256/")));
        assert_eq!(tree.parse_project_data().expect("parse project data"), data);
    }

    #[test]
    fn rejects_invalid_place_coordinates_on_export_and_import() {
        let directory = tempdir().expect("temporary directory");
        let mut data = test_project_data("unused");
        data.collections
            .get_mut("attachments")
            .expect("attachments")
            .clear();
        data.collections
            .get_mut("places")
            .expect("places")
            .push(json!({
                "id": "place-test", "projectId": "project-test", "name": "GPS test place",
                "aliases": [], "notes": "", "coordinates": { "latitude": 0, "longitude": 0 }
            }));
        let tree = ProjectTree::from_project_data(&data, directory.path()).expect("valid tree");
        let mut files = tree.into_files();
        let path = "data/places/pl/place-test.jsonld";
        let mut place: Value =
            serde_json::from_slice(files.get(path).expect("place file")).expect("parse place");
        place["coordinates"]["latitude"] = json!(91);
        files.insert(
            path.to_owned(),
            canonical_pretty_json(&place).expect("place JSON"),
        );
        let invalid = ProjectTree::rebuild_manifest(files).expect("rebuild checksums");
        assert!(matches!(
            invalid.parse_project_data(),
            Err(CoreError::Validation(_))
        ));

        data.collections.get_mut("places").expect("places")[0]["coordinates"] =
            json!({ "latitude": 26 });
        assert!(matches!(
            ProjectTree::from_project_data(&data, directory.path()),
            Err(CoreError::Validation(_))
        ));
    }

    #[test]
    fn rejects_non_missing_attachment_without_media_content() {
        let (tree, attachment_hash) = test_project_tree(b"family photo");
        let media_path = attachment_media_path(&attachment_hash);
        let mut files = tree.into_files();
        files
            .remove(&media_path)
            .expect("remove attachment content");
        let tree = ProjectTree::rebuild_manifest(files).expect("rebuild project manifest");

        assert!(matches!(
            tree.parse_project_data(),
            Err(CoreError::Validation(message))
                if message.contains("attachment content is missing")
        ));
    }

    #[test]
    fn rejects_non_missing_attachment_with_mismatched_content_hash() {
        let (tree, attachment_hash) = test_project_tree(b"family photo");
        let media_path = attachment_media_path(&attachment_hash);
        let mut files = tree.into_files();
        files.insert(media_path, b"different family photo".to_vec());
        let tree = ProjectTree::rebuild_manifest(files).expect("rebuild project manifest");

        assert!(matches!(
            tree.parse_project_data(),
            Err(CoreError::Validation(message))
                if message.contains("attachment content checksum does not match")
        ));
    }

    #[test]
    fn rejects_non_missing_attachment_with_mismatched_size() {
        let (tree, _) = test_project_tree(b"family photo");
        let mut files = tree.into_files();
        let attachment_path = "data/attachments/at/attachment-test.jsonld";
        let mut attachment: Value =
            serde_json::from_slice(files.get(attachment_path).expect("attachment metadata"))
                .expect("parse attachment metadata");
        attachment["size"] = json!(999);
        files.insert(
            attachment_path.to_owned(),
            canonical_pretty_json(&attachment).expect("serialize attachment metadata"),
        );
        let tree = ProjectTree::rebuild_manifest(files).expect("rebuild project manifest");

        assert!(matches!(
            tree.parse_project_data(),
            Err(CoreError::Validation(message))
                if message.contains("attachment content size does not match")
        ));
    }

    #[test]
    fn rejects_archive_paths_outside_the_project_root() {
        let directory = tempdir().expect("create temporary directory");
        let archive = directory.path().join("unsafe.blp");
        let file = File::create(&archive).expect("create archive");
        let mut writer = ZipWriter::new(file);
        writer
            .start_file("../outside", SimpleFileOptions::default())
            .expect("start unsafe entry");
        writer.write_all(b"bad").expect("write unsafe entry");
        writer.finish().expect("finish archive");

        assert!(ProjectTree::read_archive(&archive).is_err());
    }

    #[test]
    fn reads_legacy_1_0_and_1_1_archives_and_exports_1_2_with_relation_types() {
        let directory = tempdir().expect("temporary directory");
        let attachments_root = directory.path().join("attachments");
        fs::create_dir_all(attachments_root.join("project-test")).expect("attachments dir");
        let attachment_bytes = b"family photo";
        let attachment_hash = sha256_hex(attachment_bytes);
        fs::write(
            attachments_root.join("project-test").join(&attachment_hash),
            attachment_bytes,
        )
        .expect("write attachment");

        // Build 1.0.0 and 1.1.0 trees without requiredFeatures or relation-types directory.
        let base_data = test_project_data(&attachment_hash);
        let tree_12 =
            ProjectTree::from_project_data(&base_data, &attachments_root).expect("1.2 tree");
        let manifest_12: Value =
            serde_json::from_slice(tree_12.files().get(MANIFEST_PATH).expect("manifest"))
                .expect("parse 1.2 manifest");
        assert_eq!(manifest_12["formatVersion"], "1.2.0");
        assert_eq!(manifest_12["requiredFeatures"], json!(["relation-types"]));

        for legacy_version in ["1.0.0", "1.1.0"] {
            let mut legacy_files = tree_12.files().clone();
            let mut manifest: Value =
                serde_json::from_slice(legacy_files.get(MANIFEST_PATH).expect("manifest"))
                    .expect("parse manifest");
            manifest["formatVersion"] = json!(legacy_version);
            manifest.as_object_mut().unwrap().remove("requiredFeatures");
            legacy_files.insert(
                MANIFEST_PATH.to_owned(),
                canonical_pretty_json(&manifest).expect("manifest bytes"),
            );
            let legacy_tree = ProjectTree::new(legacy_files).expect("legacy tree");
            let archive_path = directory
                .path()
                .join(format!("legacy-{legacy_version}.blp"));
            legacy_tree
                .write_archive(&archive_path)
                .expect("write legacy archive");
            let parsed = ProjectTree::read_archive(&archive_path)
                .expect("read legacy archive")
                .parse_project_data()
                .expect("parse legacy data");
            assert!(parsed.collections["relationTypes"].is_empty());
            assert_eq!(parsed.collections["people"].len(), 1);
        }

        // Now add a custom RelationType + association Relationship and roundtrip as 1.2.0.
        let mut rich = base_data;
        rich.collections.get_mut("people").unwrap().push(json!({
            "id": "person-two",
            "projectId": "project-test",
            "names": ["Bob"],
            "updatedAt": "2026-01-01T00:00:00Z"
        }));
        rich.collections
            .get_mut("relationTypes")
            .unwrap()
            .push(json!({
                "id": "rt-mentor",
                "projectId": "project-test",
                "topology": "association",
                "name": "师徒",
                "direction": "directed",
                "fromRole": "师父",
                "toRole": "徒弟",
                "lineStyle": "dash_dot",
                "colorToken": "amber",
                "description": "传道授业",
                "sortOrder": 10,
                "createdAt": "2026-11-23T15:00:00.000Z",
                "updatedAt": "2026-11-23T15:00:00.000Z"
            }));
        rich.collections
            .get_mut("relationships")
            .unwrap()
            .push(json!({
                "id": "rel-mentor",
                "projectId": "project-test",
                "fromPersonId": "person-test",
                "toPersonId": "person-two",
                "category": "association",
                "type": "custom",
                "relationTypeId": "rt-mentor",
                "certainty": "legendary",
                "tradition": "古希腊传统",
                "notes": "",
                "sourceIds": []
            }));

        let tree = ProjectTree::from_project_data(&rich, &attachments_root).expect("export 1.2");
        assert!(tree
            .files()
            .contains_key("data/relation-types/rt/rt-mentor.jsonld"));
        let rt_doc: Value = serde_json::from_slice(
            tree.files()
                .get("data/relation-types/rt/rt-mentor.jsonld")
                .expect("rt file"),
        )
        .expect("parse rt jsonld");
        assert_eq!(rt_doc["@type"], "RelationType");
        let archive_12 = directory.path().join("v12.blp");
        tree.write_archive(&archive_12).expect("write 1.2 archive");
        let roundtripped = ProjectTree::read_archive(&archive_12)
            .expect("read 1.2 archive")
            .parse_project_data()
            .expect("parse 1.2 data");
        assert_eq!(roundtripped, rich);

        // Project displayStyle round-trips through .blp export/import and rejects invalid values.
        let mut styled = rich.clone();
        styled.project["displayStyle"] = json!({
            "theme": "obsidian",
            "edgeRouting": "bezier"
        });
        let styled_tree =
            ProjectTree::from_project_data(&styled, &attachments_root).expect("styled 1.2 tree");
        let styled_archive = directory.path().join("styled-v12.blp");
        styled_tree
            .write_archive(&styled_archive)
            .expect("write styled archive");
        let styled_roundtrip = ProjectTree::read_archive(&styled_archive)
            .expect("read styled archive")
            .parse_project_data()
            .expect("parse styled data");
        assert_eq!(
            styled_roundtrip.project["displayStyle"],
            json!({ "theme": "obsidian", "edgeRouting": "bezier" })
        );

        let mut bad_style = styled.clone();
        bad_style.project["displayStyle"] = json!({ "theme": "neon" });
        assert!(matches!(
            bad_style.validate(),
            Err(CoreError::Validation(msg)) if msg.contains("displayStyle.theme")
        ));
        bad_style.project["displayStyle"] = json!({ "theme": "atelier", "edgeRouting": "zig" });
        assert!(matches!(
            bad_style.validate(),
            Err(CoreError::Validation(msg)) if msg.contains("displayStyle.edgeRouting")
        ));

        // Reject unknown requiredFeatures.
        let mut unknown_files = tree.files().clone();
        let mut bad_manifest: Value =
            serde_json::from_slice(unknown_files.get(MANIFEST_PATH).expect("manifest")).unwrap();
        bad_manifest["requiredFeatures"] = json!(["relation-types", "future-feature"]);
        unknown_files.insert(
            MANIFEST_PATH.to_owned(),
            canonical_pretty_json(&bad_manifest).unwrap(),
        );
        let bad_tree = ProjectTree::new(unknown_files).expect("tree");
        assert!(matches!(
            bad_tree.validate_manifest(),
            Err(CoreError::Validation(msg)) if msg.contains("future-feature")
        ));

        // Reject crafted association relationship with non-custom type (and mismatched category/type).
        let mut bad_assoc = roundtripped.clone();
        bad_assoc
            .collections
            .get_mut("relationships")
            .unwrap()
            .push(json!({
                "id": "rel-bad-assoc",
                "projectId": "project-test",
                "fromPersonId": "person-test",
                "toPersonId": "person-two",
                "category": "association",
                "type": "married",
                "notes": "",
                "sourceIds": []
            }));
        assert!(matches!(
            bad_assoc.validate(),
            Err(CoreError::Validation(msg)) if msg.contains("must be custom when category is association")
        ));
    }

    fn test_project_data(attachment_hash: &str) -> ProjectData {
        let mut collections = PROJECT_COLLECTIONS
            .iter()
            .map(|(collection, _, _)| ((*collection).to_owned(), Vec::new()))
            .collect::<BTreeMap<_, _>>();
        collections
            .get_mut("people")
            .expect("people collection")
            .push(json!({
                "id": "person-test",
                "projectId": "project-test",
                "names": ["Alice"],
                "updatedAt": "2026-01-01T00:00:00Z"
            }));
        collections
            .get_mut("attachments")
            .expect("attachment collection")
            .push(json!({
                "id": "attachment-test",
                "projectId": "project-test",
                "contentHash": attachment_hash,
                "name": "photo.jpg",
                "size": b"family photo".len(),
                "missing": false,
                "updatedAt": "2026-01-01T00:00:00Z"
            }));
        ProjectData {
            project: json!({
                "id": "project-test",
                "name": "Family",
                "description": "",
                "createdAt": "2026-01-01T00:00:00Z",
                "updatedAt": "2026-01-01T00:00:00Z"
            }),
            collections,
        }
    }

    fn test_project_tree(attachment_bytes: &[u8]) -> (ProjectTree, String) {
        let directory = tempdir().expect("create temporary directory");
        let attachments_root = directory.path().join("attachments");
        fs::create_dir_all(attachments_root.join("project-test"))
            .expect("create attachment directory");
        let attachment_hash = sha256_hex(attachment_bytes);
        fs::write(
            attachments_root.join("project-test").join(&attachment_hash),
            attachment_bytes,
        )
        .expect("write attachment");
        let mut data = test_project_data(&attachment_hash);
        data.collections
            .get_mut("attachments")
            .expect("attachment collection")[0]["size"] = json!(attachment_bytes.len());
        let tree =
            ProjectTree::from_project_data(&data, &attachments_root).expect("create project tree");
        (tree, attachment_hash)
    }

    fn attachment_media_path(attachment_hash: &str) -> String {
        format!(
            "media/sha256/{}/{}",
            &attachment_hash[0..2],
            attachment_hash
        )
    }
}
