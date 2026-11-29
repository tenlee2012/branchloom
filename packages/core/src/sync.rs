use std::collections::{BTreeMap, BTreeSet};
use std::error::Error as StdError;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{mpsc, Arc};
use std::thread;
use std::time::Duration;

use base64::engine::general_purpose::STANDARD as BASE64;
use base64::Engine;
use reqwest::blocking::{Client, ClientBuilder, RequestBuilder, Response};
use reqwest::{Method, StatusCode};
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use sha2::{Digest, Sha256};
use uuid::Uuid;

use crate::application::ApplicationService;
use crate::core::error::{CoreError, CoreResult};
use crate::core::project::ProjectRecord;
use crate::core::relation_type::normalize_relation_type_name;
use crate::project_format::ProjectTree;

const DEFAULT_GITHUB_API: &str = "https://api.github.com";
const DEFAULT_GITHUB_LFS: &str = "https://github.com";
const USER_AGENT: &str = "Branchloom/0.1";
const GITHUB_CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
const GITHUB_REQUEST_TIMEOUT: Duration = Duration::from_secs(60);
const GITHUB_GET_RETRY_DELAYS: [Duration; 2] =
    [Duration::from_millis(250), Duration::from_millis(750)];
#[cfg(any(target_os = "android", target_os = "ios"))]
const GITHUB_FILE_CONCURRENCY: usize = 4;
#[cfg(not(any(target_os = "android", target_os = "ios")))]
const GITHUB_FILE_CONCURRENCY: usize = 8;
#[cfg(any(target_os = "android", target_os = "ios"))]
const GITHUB_ATTACHMENT_CONCURRENCY: usize = 2;
#[cfg(not(any(target_os = "android", target_os = "ios")))]
const GITHUB_ATTACHMENT_CONCURRENCY: usize = 4;
const SYNC_STATE_FILE: &str = "connection.json";
const SYNC_BASE_FILE: &str = "base.blp";

#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GithubConnection {
    pub owner: String,
    pub repository: String,
    #[serde(default = "default_branch")]
    pub branch: String,
    pub last_synced_commit: Option<String>,
}

impl GithubConnection {
    pub fn validate(&self) -> CoreResult<()> {
        validate_github_name(&self.owner, "owner")?;
        validate_github_name(&self.repository, "repository")?;
        if self.branch.is_empty()
            || self.branch.starts_with('/')
            || self.branch.ends_with('/')
            || self.branch.contains("..")
            || self.branch.contains('\\')
            || self
                .branch
                .bytes()
                .any(|byte| byte.is_ascii_control() || byte == b' ')
        {
            return Err(CoreError::Validation(format!(
                "invalid GitHub branch: {}",
                self.branch
            )));
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SyncMode {
    PullOnly,
    PullThenPush,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum SyncInitializationStrategy {
    Remote,
    Local,
}

#[derive(Clone, Debug, PartialEq)]
pub struct RemoteProject {
    pub commit: Option<String>,
    pub tree: Option<ProjectTree>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncConflict {
    pub path: String,
    pub field: String,
    pub base: Option<Value>,
    pub ours: Option<Value>,
    pub theirs: Option<Value>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ConflictResolution {
    pub path: String,
    pub field: String,
    pub choice: ResolutionChoice,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum ResolutionChoice {
    Base,
    Ours,
    Theirs,
}

#[derive(Clone, Debug, PartialEq)]
pub struct MergeResult {
    pub tree: Option<ProjectTree>,
    pub conflicts: Vec<SyncConflict>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncOutcome {
    pub status: String,
    pub pulled_commit: Option<String>,
    pub pushed_commit: Option<String>,
    pub changed_local: bool,
    pub baseline_updated: bool,
    pub error: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncPlanSummary {
    pub pulled_commit: Option<String>,
    pub changed_local: bool,
    pub will_push: bool,
    pub conflicts: Vec<SyncConflict>,
    pub fingerprint: String,
}

pub struct SyncPlan {
    summary: SyncPlanSummary,
    data_revision: i64,
    local_tree: ProjectTree,
    remote: RemoteProject,
    merged: Option<ProjectTree>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoteProjectImportSummary {
    pub project_id: String,
    pub project_name: String,
    pub project_description: String,
    pub commit: Option<String>,
    pub record_counts: BTreeMap<String, usize>,
    pub replaces_project_id: Option<String>,
    pub already_exists: bool,
    pub fingerprint: String,
}

pub struct RemoteProjectImportPlan {
    summary: RemoteProjectImportSummary,
    data_revision: i64,
    tree: ProjectTree,
}

impl RemoteProjectImportPlan {
    pub fn summary(&self) -> &RemoteProjectImportSummary {
        &self.summary
    }

    pub fn tree(&self) -> &ProjectTree {
        &self.tree
    }
}

pub struct RemoteProjectImportService<'a, R: ProjectRemote> {
    application: &'a mut ApplicationService,
    remote: &'a R,
}

impl<'a, R: ProjectRemote> RemoteProjectImportService<'a, R> {
    pub fn new(application: &'a mut ApplicationService, remote: &'a R) -> Self {
        Self {
            application,
            remote,
        }
    }

    pub fn plan(
        &self,
        placeholder_project_id: Option<&str>,
    ) -> CoreResult<RemoteProjectImportPlan> {
        let data_revision = self.application.data_revision()?;
        let remote = self.remote.pull()?;
        let tree = remote.tree.ok_or_else(|| {
            CoreError::Validation(
                "GitHub repository does not contain a Branchloom project".to_owned(),
            )
        })?;
        let data = tree.parse_project_data()?;
        let project_id = data.project_id()?.to_owned();
        let project_name = data
            .project
            .get("name")
            .and_then(Value::as_str)
            .filter(|name| !name.trim().is_empty())
            .ok_or_else(|| CoreError::Validation("remote project name is required".to_owned()))?
            .to_owned();
        let project_description = data
            .project
            .get("description")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned();

        if let Some(placeholder_project_id) = placeholder_project_id {
            self.application.get_project(placeholder_project_id)?;
            if placeholder_project_id == project_id {
                return Err(CoreError::Validation(
                    "GitHub project is already the current local project; use synchronization"
                        .to_owned(),
                ));
            }
            if !self
                .application
                .project_is_empty_for_replacement(placeholder_project_id)?
            {
                return Err(CoreError::Conflict(
                    "local project is not empty and cannot be replaced by a GitHub project"
                        .to_owned(),
                ));
            }
        }

        let already_exists = self
            .application
            .list_projects()?
            .iter()
            .any(|project| project.id == project_id);
        let record_counts = data
            .collections
            .iter()
            .map(|(collection, records)| (collection.clone(), records.len()))
            .collect::<BTreeMap<_, _>>();
        let fingerprint = format!(
            "github-import.v1.{}",
            sha256_hex(
                json!({
                    "localRevision": data_revision,
                    "remoteCommit": remote.commit.as_deref(),
                    "remoteTree": tree_digest(&tree),
                    "placeholderProjectId": placeholder_project_id,
                    "projectId": project_id.as_str(),
                })
                .to_string()
                .as_bytes(),
            )
        );
        Ok(RemoteProjectImportPlan {
            summary: RemoteProjectImportSummary {
                project_id,
                project_name,
                project_description,
                commit: remote.commit,
                record_counts,
                replaces_project_id: placeholder_project_id.map(str::to_owned),
                already_exists,
                fingerprint,
            },
            data_revision,
            tree,
        })
    }

    pub fn apply(&mut self, plan: RemoteProjectImportPlan) -> CoreResult<ProjectRecord> {
        if plan.summary.already_exists {
            return Err(CoreError::Conflict(format!(
                "project already exists: {}",
                plan.summary.project_id
            )));
        }
        if let Some(placeholder_project_id) = plan.summary.replaces_project_id.as_deref() {
            self.application
                .replace_empty_project_with_tree_if_revision(
                    placeholder_project_id,
                    &plan.tree,
                    plan.data_revision,
                )
        } else {
            self.application
                .import_project_tree_if_revision(&plan.tree, false, plan.data_revision)
        }
    }
}

impl SyncPlan {
    pub fn summary(&self) -> &SyncPlanSummary {
        &self.summary
    }
}

pub trait ProjectRemote {
    fn head(&self) -> CoreResult<Option<String>> {
        Ok(None)
    }

    fn pull(&self) -> CoreResult<RemoteProject>;

    fn pull_at_head(&self, _head: Option<&str>) -> CoreResult<RemoteProject> {
        self.pull()
    }

    fn push(&self, expected_commit: Option<&str>, tree: &ProjectTree) -> CoreResult<String>;
}

pub struct SyncService<'a, R: ProjectRemote> {
    application: &'a mut ApplicationService,
    remote: &'a R,
    state_directory: PathBuf,
    connection: GithubConnection,
}

impl<'a, R: ProjectRemote> SyncService<'a, R> {
    pub fn new(
        application: &'a mut ApplicationService,
        remote: &'a R,
        state_directory: impl AsRef<Path>,
        connection: GithubConnection,
    ) -> CoreResult<Self> {
        connection.validate()?;
        Ok(Self {
            application,
            remote,
            state_directory: state_directory.as_ref().to_path_buf(),
            connection,
        })
    }

    pub fn run(&mut self, project_id: &str, mode: SyncMode) -> CoreResult<SyncOutcome> {
        let plan = self.plan(project_id, mode)?;
        self.apply(plan, mode)
    }

    pub fn plan(&self, project_id: &str, mode: SyncMode) -> CoreResult<SyncPlan> {
        self.plan_with_resolutions(project_id, mode, &[])
    }

    pub fn plan_with_resolutions(
        &self,
        project_id: &str,
        mode: SyncMode,
        resolutions: &[ConflictResolution],
    ) -> CoreResult<SyncPlan> {
        self.plan_with_resolutions_and_initialization(project_id, mode, resolutions, None)
    }

    pub fn plan_with_resolutions_and_initialization(
        &self,
        project_id: &str,
        mode: SyncMode,
        resolutions: &[ConflictResolution],
        initialization_strategy: Option<SyncInitializationStrategy>,
    ) -> CoreResult<SyncPlan> {
        let data_revision = self.application.data_revision()?;
        let local_tree = self.application.export_project_tree(project_id)?;
        let base = self.load_base()?;
        let remote_head = self.remote.head()?;
        let remote = if remote_head.is_some()
            && remote_head == self.connection.last_synced_commit
            && base.is_some()
        {
            RemoteProject {
                commit: remote_head,
                tree: base.clone(),
            }
        } else {
            self.remote.pull_at_head(remote_head.as_deref())?
        };
        if let Some(remote_tree) = remote.tree.as_ref() {
            let remote_data = remote_tree.parse_project_data()?;
            let remote_project_id = remote_data.project_id()?;
            if remote_project_id != project_id {
                return Err(CoreError::Conflict(format!(
                    "remote project id {remote_project_id} does not match local project id {project_id}; import the remote project as a separate local project before synchronization"
                )));
            }
        }
        let initialization_required = self.connection.last_synced_commit != remote.commit
            && base.is_none()
            && remote
                .tree
                .as_ref()
                .is_some_and(|remote_tree| remote_tree != &local_tree);

        if initialization_required && initialization_strategy.is_none() {
            return Err(CoreError::Conflict(
                "remote project has history but no local synchronization baseline".to_owned(),
            ));
        }

        if initialization_strategy.is_some() && !initialization_required {
            return Err(CoreError::Validation(
                "synchronization initialization is not required; preview again without an initialization strategy"
                    .to_owned(),
            ));
        }
        if initialization_strategy.is_some() && !resolutions.is_empty() {
            return Err(CoreError::Validation(
                "synchronization initialization cannot include conflict resolutions".to_owned(),
            ));
        }
        if initialization_strategy == Some(SyncInitializationStrategy::Local)
            && mode == SyncMode::PullOnly
        {
            return Err(CoreError::Validation(
                "using the local project for synchronization initialization requires full synchronization"
                    .to_owned(),
            ));
        }

        let merge = match initialization_strategy {
            Some(SyncInitializationStrategy::Remote) => MergeResult {
                tree: remote.tree.clone(),
                conflicts: Vec::new(),
            },
            Some(SyncInitializationStrategy::Local) => MergeResult {
                tree: Some(local_tree.clone()),
                conflicts: Vec::new(),
            },
            None => merge_project_trees_with_resolutions(
                base.as_ref(),
                Some(&local_tree),
                remote.tree.as_ref(),
                resolutions,
            )?,
        };
        let changed_local = merge
            .tree
            .as_ref()
            .is_some_and(|merged| merged != &local_tree);
        let will_push =
            mode == SyncMode::PullThenPush && merge.tree.as_ref() != remote.tree.as_ref();
        let fingerprint = sync_fingerprint(
            &local_tree,
            remote.commit.as_deref(),
            merge.tree.as_ref(),
            &merge.conflicts,
            mode,
            initialization_strategy,
        );
        Ok(SyncPlan {
            summary: SyncPlanSummary {
                pulled_commit: remote.commit.clone(),
                changed_local,
                will_push,
                conflicts: merge.conflicts,
                fingerprint,
            },
            data_revision,
            local_tree,
            remote,
            merged: merge.tree,
        })
    }

    pub fn apply(&mut self, plan: SyncPlan, mode: SyncMode) -> CoreResult<SyncOutcome> {
        if !plan.summary.conflicts.is_empty() {
            return Err(CoreError::Conflict(serde_json::to_string(
                &plan.summary.conflicts,
            )?));
        }
        let merged = plan.merged.ok_or_else(|| {
            CoreError::Validation("synchronization produced an empty project".to_owned())
        })?;
        let should_change_local = merged != plan.local_tree;

        match mode {
            SyncMode::PullOnly => {
                let changed_local = if should_change_local {
                    self.application.import_project_tree_if_revision(
                        &merged,
                        true,
                        plan.data_revision,
                    )?;
                    true
                } else {
                    false
                };
                if let Some(remote_tree) = plan.remote.tree.as_ref() {
                    if let Err(error) = self.save_base(remote_tree, plan.remote.commit.clone()) {
                        return Ok(SyncOutcome {
                            status: "localAppliedBaselineFailed".to_owned(),
                            pulled_commit: plan.remote.commit,
                            pushed_commit: None,
                            changed_local,
                            baseline_updated: false,
                            error: Some(error.to_string()),
                        });
                    }
                }
                Ok(SyncOutcome {
                    status: "pulled".to_owned(),
                    pulled_commit: plan.remote.commit,
                    pushed_commit: None,
                    changed_local,
                    baseline_updated: true,
                    error: None,
                })
            }
            SyncMode::PullThenPush => {
                if plan.remote.tree.as_ref() == Some(&merged) {
                    let changed_local = if should_change_local {
                        self.application.import_project_tree_if_revision(
                            &merged,
                            true,
                            plan.data_revision,
                        )?;
                        true
                    } else {
                        false
                    };
                    if let Err(error) = self.save_base(&merged, plan.remote.commit.clone()) {
                        return Ok(SyncOutcome {
                            status: "localAppliedBaselineFailed".to_owned(),
                            pulled_commit: plan.remote.commit,
                            pushed_commit: None,
                            changed_local,
                            baseline_updated: false,
                            error: Some(error.to_string()),
                        });
                    }
                    return Ok(SyncOutcome {
                        status: "upToDate".to_owned(),
                        pulled_commit: plan.remote.commit,
                        pushed_commit: None,
                        changed_local,
                        baseline_updated: true,
                        error: None,
                    });
                }
                // Push before changing local data. If push fails, the database and
                // baseline remain untouched and the error is a true all-or-nothing failure.
                let pushed_commit = self.remote.push(plan.remote.commit.as_deref(), &merged)?;
                let changed_local = if should_change_local {
                    match self.application.import_project_tree_if_revision(
                        &merged,
                        true,
                        plan.data_revision,
                    ) {
                        Ok(_) => true,
                        Err(error) => {
                            return Ok(SyncOutcome {
                                status: "remotePushedLocalFailed".to_owned(),
                                pulled_commit: plan.remote.commit,
                                pushed_commit: Some(pushed_commit),
                                changed_local: false,
                                baseline_updated: false,
                                error: Some(error.to_string()),
                            });
                        }
                    }
                } else {
                    false
                };
                if let Err(error) = self.save_base(&merged, Some(pushed_commit.clone())) {
                    return Ok(SyncOutcome {
                        status: "changesAppliedBaselineFailed".to_owned(),
                        pulled_commit: plan.remote.commit,
                        pushed_commit: Some(pushed_commit),
                        changed_local,
                        baseline_updated: false,
                        error: Some(error.to_string()),
                    });
                }
                Ok(SyncOutcome {
                    status: "synchronized".to_owned(),
                    pulled_commit: plan.remote.commit,
                    pushed_commit: Some(pushed_commit),
                    changed_local,
                    baseline_updated: true,
                    error: None,
                })
            }
        }
    }

    fn load_base(&self) -> CoreResult<Option<ProjectTree>> {
        let path = self.state_directory.join(SYNC_BASE_FILE);
        if !path.exists() {
            return Ok(None);
        }
        Ok(Some(ProjectTree::read_archive(&path)?))
    }

    fn save_base(&mut self, tree: &ProjectTree, commit: Option<String>) -> CoreResult<()> {
        save_sync_baseline(&self.state_directory, tree, &mut self.connection, commit)
    }
}

fn sync_fingerprint(
    local: &ProjectTree,
    remote_commit: Option<&str>,
    merged: Option<&ProjectTree>,
    conflicts: &[SyncConflict],
    mode: SyncMode,
    initialization_strategy: Option<SyncInitializationStrategy>,
) -> String {
    let value = json!({
        "local": tree_digest(local),
        "remoteCommit": remote_commit,
        "merged": merged.map(tree_digest),
        "conflicts": conflicts,
        "initializationStrategy": initialization_strategy,
        "mode": match mode {
            SyncMode::PullOnly => "pull",
            SyncMode::PullThenPush => "sync",
        }
    });
    format!("sync.v2.{}", sha256_hex(value.to_string().as_bytes()))
}

fn tree_digest(tree: &ProjectTree) -> String {
    let mut hasher = Sha256::new();
    for (path, bytes) in tree.files() {
        hasher.update(path.as_bytes());
        hasher.update([0]);
        hasher.update((bytes.len() as u64).to_be_bytes());
        hasher.update(bytes);
    }
    hasher
        .finalize()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

fn sha256_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

pub fn save_connection(directory: &Path, connection: &GithubConnection) -> CoreResult<()> {
    connection.validate()?;
    fs::create_dir_all(directory)?;
    let final_path = directory.join(SYNC_STATE_FILE);
    let temporary_path = directory.join(format!("connection-{}.json", Uuid::new_v4()));
    let mut bytes = serde_json::to_vec_pretty(connection)?;
    bytes.push(b'\n');
    fs::write(&temporary_path, bytes)?;
    replace_file(&temporary_path, &final_path)
}

pub fn load_connection(directory: &Path) -> CoreResult<GithubConnection> {
    let connection: GithubConnection =
        serde_json::from_slice(&fs::read(directory.join(SYNC_STATE_FILE))?)?;
    connection.validate()?;
    Ok(connection)
}

pub fn save_sync_baseline(
    directory: &Path,
    tree: &ProjectTree,
    connection: &mut GithubConnection,
    commit: Option<String>,
) -> CoreResult<()> {
    fs::create_dir_all(directory)?;
    let final_archive = directory.join(SYNC_BASE_FILE);
    let temporary_archive = directory.join(format!("base-{}.blp", Uuid::new_v4()));
    tree.write_archive(&temporary_archive)?;
    replace_file(&temporary_archive, &final_archive)?;

    connection.last_synced_commit = commit;
    save_connection(directory, connection)
}

pub fn merge_project_trees(
    base: Option<&ProjectTree>,
    ours: Option<&ProjectTree>,
    theirs: Option<&ProjectTree>,
) -> CoreResult<MergeResult> {
    merge_project_trees_with_resolutions(base, ours, theirs, &[])
}

pub fn merge_project_trees_with_resolutions(
    base: Option<&ProjectTree>,
    ours: Option<&ProjectTree>,
    theirs: Option<&ProjectTree>,
    resolutions: &[ConflictResolution],
) -> CoreResult<MergeResult> {
    let resolution_map = resolutions
        .iter()
        .map(|resolution| {
            (
                (resolution.path.clone(), resolution.field.clone()),
                resolution.choice,
            )
        })
        .collect::<BTreeMap<_, _>>();
    if resolution_map.len() != resolutions.len() {
        return Err(CoreError::Validation(
            "conflict resolutions contain duplicate path and field pairs".to_owned(),
        ));
    }
    let mut used_resolutions = BTreeSet::new();
    let base_files = base.map(ProjectTree::files);
    let our_files = ours.map(ProjectTree::files);
    let their_files = theirs.map(ProjectTree::files);
    let paths = base_files
        .into_iter()
        .flat_map(|files| files.keys())
        .chain(our_files.into_iter().flat_map(|files| files.keys()))
        .chain(their_files.into_iter().flat_map(|files| files.keys()))
        .filter(|path| path.as_str() != "branchloom.jsonld")
        .cloned()
        .collect::<BTreeSet<_>>();

    let mut merged_files = BTreeMap::new();
    let mut conflicts = Vec::new();
    for path in paths {
        let base_value = base.and_then(|tree| tree.files().get(&path));
        let our_value = ours.and_then(|tree| tree.files().get(&path));
        let their_value = theirs.and_then(|tree| tree.files().get(&path));
        match merge_file(
            &path,
            base_value,
            our_value,
            their_value,
            &resolution_map,
            &mut used_resolutions,
        )? {
            FileMerge::Value(Some(bytes)) => {
                merged_files.insert(path, bytes);
            }
            FileMerge::Value(None) => {}
            FileMerge::Conflicts(mut found) => conflicts.append(&mut found),
        }
    }

    if !conflicts.is_empty() {
        return Ok(MergeResult {
            tree: None,
            conflicts,
        });
    }

    check_post_merge_relation_type_integrity(
        base,
        ours,
        theirs,
        &mut merged_files,
        &resolution_map,
        &mut used_resolutions,
        &mut conflicts,
    )?;

    if !conflicts.is_empty() {
        return Ok(MergeResult {
            tree: None,
            conflicts,
        });
    }
    if used_resolutions.len() != resolution_map.len() {
        let unused = resolution_map
            .keys()
            .filter(|key| !used_resolutions.contains(*key))
            .map(|(path, field)| format!("{path}#{field}"))
            .collect::<Vec<_>>()
            .join(", ");
        return Err(CoreError::Validation(format!(
            "conflict resolutions do not match current conflicts: {unused}"
        )));
    }
    if merged_files.is_empty() {
        return Ok(MergeResult {
            tree: None,
            conflicts,
        });
    }
    Ok(MergeResult {
        tree: Some(ProjectTree::rebuild_manifest(merged_files)?),
        conflicts,
    })
}

enum FileMerge {
    Value(Option<Vec<u8>>),
    Conflicts(Vec<SyncConflict>),
}

fn merge_file(
    path: &str,
    base: Option<&Vec<u8>>,
    ours: Option<&Vec<u8>>,
    theirs: Option<&Vec<u8>>,
    resolutions: &BTreeMap<(String, String), ResolutionChoice>,
    used_resolutions: &mut BTreeSet<(String, String)>,
) -> CoreResult<FileMerge> {
    if ours == theirs {
        return Ok(FileMerge::Value(ours.cloned()));
    }
    if ours == base {
        return Ok(FileMerge::Value(theirs.cloned()));
    }
    if theirs == base {
        return Ok(FileMerge::Value(ours.cloned()));
    }

    if path.ends_with(".json") || path.ends_with(".jsonld") {
        if let (Some(base), Some(ours), Some(theirs)) = (base, ours, theirs) {
            let base_json: Value = serde_json::from_slice(base)?;
            let our_json: Value = serde_json::from_slice(ours)?;
            let their_json: Value = serde_json::from_slice(theirs)?;
            let mut conflicts = Vec::new();
            let mut context = JsonMergeContext {
                path,
                resolutions,
                used_resolutions,
                conflicts: &mut conflicts,
            };
            let merged = merge_json_value(
                "",
                Some(&base_json),
                Some(&our_json),
                Some(&their_json),
                &mut context,
            );
            if conflicts.is_empty() {
                let mut bytes = serde_json::to_vec_pretty(
                    &merged.expect("three present JSON values produce a value"),
                )?;
                bytes.push(b'\n');
                return Ok(FileMerge::Value(Some(bytes)));
            }
            return Ok(FileMerge::Conflicts(conflicts));
        }
    }

    let conflict = SyncConflict {
        path: path.to_owned(),
        field: String::new(),
        base: bytes_for_conflict(base),
        ours: bytes_for_conflict(ours),
        theirs: bytes_for_conflict(theirs),
    };
    if let Some(choice) = resolution_choice(resolutions, used_resolutions, path, "") {
        return Ok(FileMerge::Value(match choice {
            ResolutionChoice::Base => base.cloned(),
            ResolutionChoice::Ours => ours.cloned(),
            ResolutionChoice::Theirs => theirs.cloned(),
        }));
    }
    Ok(FileMerge::Conflicts(vec![conflict]))
}

struct JsonMergeContext<'a> {
    path: &'a str,
    resolutions: &'a BTreeMap<(String, String), ResolutionChoice>,
    used_resolutions: &'a mut BTreeSet<(String, String)>,
    conflicts: &'a mut Vec<SyncConflict>,
}

fn merge_json_value(
    pointer: &str,
    base: Option<&Value>,
    ours: Option<&Value>,
    theirs: Option<&Value>,
    context: &mut JsonMergeContext<'_>,
) -> Option<Value> {
    if ours == theirs {
        return ours.cloned();
    }
    if ours == base {
        return theirs.cloned();
    }
    if theirs == base {
        return ours.cloned();
    }

    // Keep a GPS point together instead of combining latitude and longitude from different edits.
    let atomic_coordinates = pointer == "/coordinates" && context.path.starts_with("data/places/");
    if !atomic_coordinates {
        if let (Some(Value::Object(base)), Some(Value::Object(ours)), Some(Value::Object(theirs))) =
            (base, ours, theirs)
        {
            let keys = base
                .keys()
                .chain(ours.keys())
                .chain(theirs.keys())
                .cloned()
                .collect::<BTreeSet<_>>();
            let mut merged = Map::new();
            for key in keys {
                let child_pointer = format!("{pointer}/{}", escape_pointer(&key));
                if let Some(value) = merge_json_value(
                    &child_pointer,
                    base.get(&key),
                    ours.get(&key),
                    theirs.get(&key),
                    context,
                ) {
                    merged.insert(key, value);
                }
            }
            return Some(Value::Object(merged));
        }
    }

    let field = if pointer.is_empty() {
        "/".to_owned()
    } else {
        pointer.to_owned()
    };
    if let Some(choice) = resolution_choice(
        context.resolutions,
        context.used_resolutions,
        context.path,
        &field,
    ) {
        return match choice {
            ResolutionChoice::Base => base.cloned(),
            ResolutionChoice::Ours => ours.cloned(),
            ResolutionChoice::Theirs => theirs.cloned(),
        };
    }
    context.conflicts.push(SyncConflict {
        path: context.path.to_owned(),
        field,
        base: base.cloned(),
        ours: ours.cloned(),
        theirs: theirs.cloned(),
    });
    ours.cloned()
}

fn resolution_choice(
    resolutions: &BTreeMap<(String, String), ResolutionChoice>,
    used: &mut BTreeSet<(String, String)>,
    path: &str,
    field: &str,
) -> Option<ResolutionChoice> {
    let key = (path.to_owned(), field.to_owned());
    resolutions.get(&key).copied().inspect(|_| {
        used.insert(key);
    })
}

fn bytes_for_conflict(value: Option<&Vec<u8>>) -> Option<Value> {
    value.map(|bytes| {
        Value::String(format!(
            "sha256:{}",
            Sha256::digest(bytes)
                .iter()
                .map(|byte| format!("{byte:02x}"))
                .collect::<String>()
        ))
    })
}

fn escape_pointer(value: &str) -> String {
    value.replace('~', "~0").replace('/', "~1")
}

fn check_post_merge_relation_type_integrity(
    base: Option<&ProjectTree>,
    ours: Option<&ProjectTree>,
    theirs: Option<&ProjectTree>,
    merged_files: &mut BTreeMap<String, Vec<u8>>,
    resolutions: &BTreeMap<(String, String), ResolutionChoice>,
    used_resolutions: &mut BTreeSet<(String, String)>,
    conflicts: &mut Vec<SyncConflict>,
) -> CoreResult<()> {
    // 1. Check duplicate normalized names for the same topology across distinct RelationType IDs.
    let mut by_topology_and_name: BTreeMap<(String, String), Vec<(String, Value)>> =
        BTreeMap::new();
    for (path, bytes) in merged_files.iter() {
        if !path.starts_with("data/relation-types/") || !path.ends_with(".jsonld") {
            continue;
        }
        let value: Value = serde_json::from_slice(bytes)?;
        let Some(topology) = value.get("topology").and_then(Value::as_str) else {
            continue;
        };
        let Some(name) = value.get("name").and_then(Value::as_str) else {
            continue;
        };
        by_topology_and_name
            .entry((topology.to_owned(), normalize_relation_type_name(name)))
            .or_default()
            .push((path.clone(), value));
    }

    let mut paths_to_remove = Vec::new();
    let mut paths_to_insert = Vec::new();
    for ((_topology, _normalized), entries) in by_topology_and_name {
        if entries.len() <= 1 {
            continue;
        }
        // Order deterministically: prefer entry present in `ours` as left if applicable.
        let mut ours_entries = Vec::new();
        let mut theirs_entries = Vec::new();
        for entry in entries {
            let in_ours = ours.is_some_and(|tree| tree.files().contains_key(&entry.0));
            let in_theirs = theirs.is_some_and(|tree| tree.files().contains_key(&entry.0));
            if in_ours && !in_theirs {
                ours_entries.push(entry);
            } else {
                theirs_entries.push(entry);
            }
        }
        let all: Vec<(String, Value)> = ours_entries.into_iter().chain(theirs_entries).collect();
        let primary = &all[0];
        for duplicate in &all[1..] {
            let conflict_path = duplicate.0.clone();
            let field = "integrity:duplicateRelationTypeName";
            if let Some(choice) =
                resolution_choice(resolutions, used_resolutions, &conflict_path, field)
            {
                match choice {
                    ResolutionChoice::Ours => {
                        paths_to_remove.push(duplicate.0.clone());
                    }
                    ResolutionChoice::Theirs => {
                        paths_to_remove.push(primary.0.clone());
                    }
                    ResolutionChoice::Base => {
                        for (candidate_path, _) in [primary, duplicate] {
                            match base.and_then(|tree| tree.files().get(candidate_path)) {
                                Some(base_bytes) => {
                                    paths_to_insert
                                        .push((candidate_path.clone(), base_bytes.clone()));
                                }
                                None => {
                                    paths_to_remove.push(candidate_path.clone());
                                }
                            }
                        }
                    }
                }
            } else {
                conflicts.push(SyncConflict {
                    path: conflict_path,
                    field: field.to_owned(),
                    base: base
                        .and_then(|tree| tree.files().get(&duplicate.0))
                        .and_then(|bytes| serde_json::from_slice(bytes).ok()),
                    ours: Some(primary.1.clone()),
                    theirs: Some(duplicate.1.clone()),
                });
            }
        }
    }
    for path in paths_to_remove {
        merged_files.remove(&path);
    }
    for (path, bytes) in paths_to_insert {
        merged_files.insert(path, bytes);
    }

    // 2. Check dangling or topology-mismatched RelationType references in merged relationships
    //    (e.g., one side deleted a RelationType while the other side added a Relationship referencing it).
    let mut active_relation_types: BTreeMap<String, (String, Value)> = BTreeMap::new();
    for (path, bytes) in merged_files.iter() {
        if !path.starts_with("data/relation-types/") || !path.ends_with(".jsonld") {
            continue;
        }
        let value: Value = serde_json::from_slice(bytes)?;
        if let Some(id) = value.get("id").and_then(Value::as_str) {
            active_relation_types.insert(id.to_owned(), (path.clone(), value));
        }
    }

    let find_rt_file = |tree: Option<&ProjectTree>, rt_id: &str| -> Option<(String, Vec<u8>)> {
        let tree = tree?;
        for (path, bytes) in tree.files() {
            if !path.starts_with("data/relation-types/") || !path.ends_with(".jsonld") {
                continue;
            }
            if let Ok(value) = serde_json::from_slice::<Value>(bytes) {
                if value.get("id").and_then(Value::as_str) == Some(rt_id) {
                    return Some((path.clone(), bytes.clone()));
                }
            }
        }
        None
    };

    let mut rel_removals = Vec::new();
    let mut rt_restores = Vec::new();
    for (rel_path, bytes) in merged_files.iter() {
        if !rel_path.starts_with("data/relationships/") || !rel_path.ends_with(".jsonld") {
            continue;
        }
        let rel: Value = serde_json::from_slice(bytes)?;
        if rel.get("type").and_then(Value::as_str) != Some("custom") {
            continue;
        }
        let Some(rt_id) = rel.get("relationTypeId").and_then(Value::as_str) else {
            continue;
        };
        let category = rel
            .get("category")
            .and_then(Value::as_str)
            .unwrap_or_default();

        match active_relation_types.get(rt_id) {
            None => {
                let field = "integrity:missingRelationType";
                let rel_in_ours = ours.is_some_and(|tree| tree.files().contains_key(rel_path));
                let rel_in_theirs = theirs.is_some_and(|tree| tree.files().contains_key(rel_path));
                let base_rt = find_rt_file(base, rt_id);
                let our_rt = find_rt_file(ours, rt_id);
                let their_rt = find_rt_file(theirs, rt_id);
                if let Some(choice) =
                    resolution_choice(resolutions, used_resolutions, rel_path, field)
                {
                    match choice {
                        ResolutionChoice::Ours => {
                            if rel_in_ours {
                                if let Some((rt_path, rt_bytes)) = our_rt.or(base_rt) {
                                    rt_restores.push((rt_path, rt_bytes));
                                }
                            } else {
                                rel_removals.push(rel_path.clone());
                            }
                        }
                        ResolutionChoice::Theirs => {
                            if rel_in_theirs {
                                if let Some((rt_path, rt_bytes)) = their_rt.or(base_rt) {
                                    rt_restores.push((rt_path, rt_bytes));
                                }
                            } else {
                                rel_removals.push(rel_path.clone());
                            }
                        }
                        ResolutionChoice::Base => {
                            if let Some((rt_path, rt_bytes)) = base_rt {
                                rt_restores.push((rt_path, rt_bytes));
                            }
                            if !base.is_some_and(|tree| tree.files().contains_key(rel_path)) {
                                rel_removals.push(rel_path.clone());
                            }
                        }
                    }
                } else {
                    conflicts.push(SyncConflict {
                        path: rel_path.clone(),
                        field: field.to_owned(),
                        base: base_rt
                            .as_ref()
                            .and_then(|(_, b)| serde_json::from_slice(b).ok()),
                        ours: if rel_in_ours { Some(rel.clone()) } else { None },
                        theirs: if rel_in_theirs {
                            Some(rel.clone())
                        } else {
                            None
                        },
                    });
                }
            }
            Some((rt_path, rt_val))
                if rt_val.get("topology").and_then(Value::as_str) != Some(category) =>
            {
                let field = "integrity:relationTypeTopologyMismatch";
                if let Some(choice) =
                    resolution_choice(resolutions, used_resolutions, rel_path, field)
                {
                    match choice {
                        ResolutionChoice::Ours => {
                            if let Some(our_bytes) = ours.and_then(|t| t.files().get(rt_path)) {
                                rt_restores.push((rt_path.clone(), our_bytes.clone()));
                            }
                            if !ours.is_some_and(|t| t.files().contains_key(rel_path)) {
                                rel_removals.push(rel_path.clone());
                            }
                        }
                        ResolutionChoice::Theirs => {
                            if let Some(their_bytes) = theirs.and_then(|t| t.files().get(rt_path)) {
                                rt_restores.push((rt_path.clone(), their_bytes.clone()));
                            }
                            if !theirs.is_some_and(|t| t.files().contains_key(rel_path)) {
                                rel_removals.push(rel_path.clone());
                            }
                        }
                        ResolutionChoice::Base => {
                            if let Some(base_bytes) = base.and_then(|t| t.files().get(rt_path)) {
                                rt_restores.push((rt_path.clone(), base_bytes.clone()));
                            }
                            if !base.is_some_and(|t| t.files().contains_key(rel_path)) {
                                rel_removals.push(rel_path.clone());
                            }
                        }
                    }
                } else {
                    conflicts.push(SyncConflict {
                        path: rel_path.clone(),
                        field: field.to_owned(),
                        base: base
                            .and_then(|t| t.files().get(rt_path))
                            .and_then(|b| serde_json::from_slice(b).ok()),
                        ours: ours
                            .and_then(|t| {
                                t.files().get(rel_path).or_else(|| t.files().get(rt_path))
                            })
                            .and_then(|b| serde_json::from_slice(b).ok()),
                        theirs: theirs
                            .and_then(|t| {
                                t.files().get(rel_path).or_else(|| t.files().get(rt_path))
                            })
                            .and_then(|b| serde_json::from_slice(b).ok()),
                    });
                }
            }
            Some(_) => {}
        }
    }
    for path in rel_removals {
        merged_files.remove(&path);
    }
    for (path, bytes) in rt_restores {
        merged_files.insert(path, bytes);
    }

    Ok(())
}

pub struct GithubRemote {
    client: Client,
    connection: GithubConnection,
    token: String,
    api_base: String,
    lfs_base: String,
    file_concurrency: usize,
    attachment_concurrency: usize,
    progress: Option<Arc<dyn Fn(GithubTransferProgress) + Send + Sync>>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GithubTransferPhase {
    ListingFiles,
    DownloadingFiles,
    DownloadingAttachments,
    ValidatingProject,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GithubTransferProgress {
    pub phase: GithubTransferPhase,
    pub completed: usize,
    pub total: usize,
}

struct LoadedBlob {
    path: String,
    bytes: Vec<u8>,
    lfs_pointer: Option<LfsPointer>,
}

fn github_client_builder() -> ClientBuilder {
    let builder = Client::builder();

    #[cfg(target_os = "android")]
    {
        // reqwest 0.13 defaults to rustls-platform-verifier. On Android that verifier
        // requires a separately bundled JVM component and explicit JNI initialization;
        // without them its internal event-loop thread panics on the first TLS request.
        // GitHub uses public WebPKI certificates, so the mobile client uses the bundled
        // Mozilla trust anchors and never enters the uninitialized platform verifier.
        let roots =
            rustls::RootCertStore::from_iter(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
        let tls = rustls::ClientConfig::builder()
            .with_root_certificates(roots)
            .with_no_client_auth();
        return builder.tls_backend_preconfigured(tls);
    }

    #[cfg(not(target_os = "android"))]
    builder
}

impl GithubRemote {
    pub fn new(connection: GithubConnection, token: impl Into<String>) -> CoreResult<Self> {
        Self::with_endpoints(connection, token, DEFAULT_GITHUB_API, DEFAULT_GITHUB_LFS)
    }

    pub fn with_endpoints(
        connection: GithubConnection,
        token: impl Into<String>,
        api_base: impl Into<String>,
        lfs_base: impl Into<String>,
    ) -> CoreResult<Self> {
        connection.validate()?;
        let token = token.into();
        if token.trim().is_empty() {
            return Err(CoreError::Validation(
                "GitHub access token is required".to_owned(),
            ));
        }
        let client = github_client_builder()
            .user_agent(USER_AGENT)
            .connect_timeout(GITHUB_CONNECT_TIMEOUT)
            .timeout(GITHUB_REQUEST_TIMEOUT)
            .build()
            .map_err(remote_error)?;
        Ok(Self {
            client,
            connection,
            token,
            api_base: api_base.into().trim_end_matches('/').to_owned(),
            lfs_base: lfs_base.into().trim_end_matches('/').to_owned(),
            file_concurrency: GITHUB_FILE_CONCURRENCY,
            attachment_concurrency: GITHUB_ATTACHMENT_CONCURRENCY,
            progress: None,
        })
    }

    pub fn with_progress(
        mut self,
        progress: impl Fn(GithubTransferProgress) + Send + Sync + 'static,
    ) -> Self {
        self.progress = Some(Arc::new(progress));
        self
    }

    pub fn repository_exists(&self) -> CoreResult<bool> {
        let response = self.send_get(&self.repository_path())?;
        match response.status() {
            StatusCode::OK => Ok(true),
            StatusCode::NOT_FOUND => Ok(false),
            _ => Err(response_error(response)),
        }
    }

    pub fn create_private_repository(&self) -> CoreResult<()> {
        if self.repository_exists()? {
            return Err(CoreError::Conflict(format!(
                "GitHub repository already exists: {}/{}",
                self.connection.owner, self.connection.repository
            )));
        }
        let user: UserResponse = self.get_json("/user")?;
        let create_path = if user.login.eq_ignore_ascii_case(&self.connection.owner) {
            "/user/repos".to_owned()
        } else {
            format!("/orgs/{}/repos", self.connection.owner)
        };
        let response = self
            .request(Method::POST, &create_path)
            .json(&json!({
                "name": self.connection.repository,
                "private": true,
                "auto_init": true,
                "description": "Branchloom genealogy project"
            }))
            .send()
            .map_err(remote_error)?;
        if response.status() != StatusCode::CREATED {
            return Err(response_error(response));
        }
        let created: RepositoryResponse = response.json().map_err(remote_error)?;
        let expected = format!("{}/{}", self.connection.owner, self.connection.repository);
        if !created.full_name.eq_ignore_ascii_case(&expected) {
            return Err(CoreError::Remote(format!(
                "GitHub created {0}, but {expected} was requested",
                created.full_name
            )));
        }
        Ok(())
    }

    pub fn initialize_created_repository(&self, tree: &ProjectTree) -> CoreResult<String> {
        let repository: RepositoryResponse = self.get_json(&self.repository_path())?;
        let default_commit = self
            .pull_branch_head(&repository.default_branch)?
            .ok_or_else(|| {
                CoreError::Remote(
                    "GitHub has not finished initializing the new repository".to_owned(),
                )
            })?;

        if self.connection.branch != repository.default_branch {
            if self.pull_head()?.is_some() {
                return Err(CoreError::Conflict(format!(
                    "GitHub branch already exists while initializing the repository: {}",
                    self.connection.branch
                )));
            }
            let _: RefResponse = self.post_json(
                &format!("{}/git/refs", self.repository_path()),
                &json!({
                    "ref": format!("refs/heads/{}", self.connection.branch),
                    "sha": default_commit
                }),
                StatusCode::CREATED,
            )?;
        }

        self.push_tree(Some(&default_commit), tree)
    }

    fn pull_head(&self) -> CoreResult<Option<String>> {
        self.pull_branch_head(&self.connection.branch)
    }

    fn emit_progress(&self, phase: GithubTransferPhase, completed: usize, total: usize) {
        if let Some(progress) = self.progress.as_ref() {
            progress(GithubTransferProgress {
                phase,
                completed,
                total,
            });
        }
    }

    fn pull_branch_head(&self, branch: &str) -> CoreResult<Option<String>> {
        let path = format!("{}/git/ref/heads/{}", self.repository_path(), branch);
        let response = self.send_get(&path)?;
        match response.status() {
            StatusCode::OK => {
                let reference: RefResponse = response.json().map_err(remote_error)?;
                Ok(Some(reference.object.sha))
            }
            StatusCode::NOT_FOUND => Ok(None),
            _ => Err(response_error(response)),
        }
    }

    fn load_tree(&self, commit_sha: &str) -> CoreResult<ProjectTree> {
        self.emit_progress(GithubTransferPhase::ListingFiles, 0, 0);
        let commit: CommitResponse = self.get_json(&format!(
            "{}/git/commits/{commit_sha}",
            self.repository_path()
        ))?;
        let tree: TreeResponse = self.get_json(&format!(
            "{}/git/trees/{}?recursive=1",
            self.repository_path(),
            commit.tree.sha
        ))?;
        if tree.truncated {
            return Err(CoreError::Remote(
                "GitHub returned a truncated project tree".to_owned(),
            ));
        }
        let items = tree
            .tree
            .into_iter()
            .filter(|item| item.kind == "blob")
            .collect::<Vec<_>>();
        self.emit_progress(GithubTransferPhase::DownloadingFiles, 0, items.len());
        let mut blobs = parallel_map_ordered(
            &items,
            self.file_concurrency,
            |item| self.load_blob(item),
            |completed| {
                self.emit_progress(
                    GithubTransferPhase::DownloadingFiles,
                    completed,
                    items.len(),
                );
            },
        )?;
        let attachments = blobs
            .iter()
            .enumerate()
            .filter_map(|(index, blob)| blob.lfs_pointer.clone().map(|pointer| (index, pointer)))
            .collect::<Vec<_>>();
        if !attachments.is_empty() {
            self.emit_progress(
                GithubTransferPhase::DownloadingAttachments,
                0,
                attachments.len(),
            );
            let downloaded = parallel_map_ordered(
                &attachments,
                self.attachment_concurrency,
                |(_, pointer)| self.download_lfs(pointer),
                |completed| {
                    self.emit_progress(
                        GithubTransferPhase::DownloadingAttachments,
                        completed,
                        attachments.len(),
                    );
                },
            )?;
            for ((index, _), bytes) in attachments.into_iter().zip(downloaded) {
                blobs[index].bytes = bytes;
                blobs[index].lfs_pointer = None;
            }
        }
        let files = blobs
            .into_iter()
            .map(|blob| (blob.path, blob.bytes))
            .collect::<BTreeMap<_, _>>();
        self.emit_progress(GithubTransferPhase::ValidatingProject, 0, 0);
        let tree = ProjectTree::new(files)?;
        tree.validate_manifest()?;
        Ok(tree)
    }

    fn load_blob(&self, item: &TreeItem) -> CoreResult<LoadedBlob> {
        let blob: BlobResponse = self.get_json(&format!(
            "{}/git/blobs/{}",
            self.repository_path(),
            item.sha
        ))?;
        if blob.encoding != "base64" {
            return Err(CoreError::Remote(format!(
                "unsupported GitHub blob encoding for {}",
                item.path
            )));
        }
        let encoded = blob.content.replace(['\r', '\n'], "");
        let bytes = BASE64.decode(encoded).map_err(|error| {
            CoreError::Remote(format!("invalid GitHub blob for {}: {error}", item.path))
        })?;
        let lfs_pointer = if item.path.starts_with("media/") {
            LfsPointer::parse(&bytes)?
        } else {
            None
        };
        Ok(LoadedBlob {
            path: item.path.clone(),
            bytes,
            lfs_pointer,
        })
    }

    fn push_tree(&self, expected_commit: Option<&str>, tree: &ProjectTree) -> CoreResult<String> {
        let current_commit = self.pull_head()?;
        if current_commit.as_deref() != expected_commit {
            return Err(CoreError::Conflict(
                "GitHub changed after pull; pull and merge again before push".to_owned(),
            ));
        }

        let mut entries = Vec::new();
        for (path, bytes) in tree.files() {
            let blob_bytes = if path.starts_with("media/") {
                let pointer = self.upload_lfs(bytes)?;
                pointer.to_bytes()
            } else {
                bytes.clone()
            };
            let blob: ShaResponse = self.post_json(
                &format!("{}/git/blobs", self.repository_path()),
                &json!({
                    "content": BASE64.encode(blob_bytes),
                    "encoding": "base64"
                }),
                StatusCode::CREATED,
            )?;
            entries.push(json!({
                "path": path,
                "mode": "100644",
                "type": "blob",
                "sha": blob.sha
            }));
        }
        let tree_response: ShaResponse = self.post_json(
            &format!("{}/git/trees", self.repository_path()),
            &json!({ "tree": entries }),
            StatusCode::CREATED,
        )?;
        let mut commit_body = json!({
            "message": "Synchronize Branchloom project",
            "tree": tree_response.sha
        });
        if let Some(parent) = expected_commit {
            commit_body["parents"] = json!([parent]);
        }
        let commit: ShaResponse = self.post_json(
            &format!("{}/git/commits", self.repository_path()),
            &commit_body,
            StatusCode::CREATED,
        )?;

        if expected_commit.is_some() {
            let response = self
                .request(
                    Method::PATCH,
                    &format!(
                        "{}/git/refs/heads/{}",
                        self.repository_path(),
                        self.connection.branch
                    ),
                )
                .json(&json!({ "sha": commit.sha, "force": false }))
                .send()
                .map_err(remote_error)?;
            if response.status() != StatusCode::OK {
                return Err(response_error(response));
            }
        } else {
            let _: RefResponse = self.post_json(
                &format!("{}/git/refs", self.repository_path()),
                &json!({
                    "ref": format!("refs/heads/{}", self.connection.branch),
                    "sha": commit.sha
                }),
                StatusCode::CREATED,
            )?;
        }
        Ok(commit.sha)
    }

    fn upload_lfs(&self, bytes: &[u8]) -> CoreResult<LfsPointer> {
        let pointer = LfsPointer::from_bytes(bytes);
        let object = self.lfs_batch("upload", &pointer)?;
        if let Some(action) = object.actions.get("upload") {
            let mut request = self.client.put(&action.href);
            request = apply_action_headers(request, &action.header)?;
            let response = request.body(bytes.to_vec()).send().map_err(remote_error)?;
            if !response.status().is_success() {
                return Err(response_error(response));
            }
        }
        if let Some(action) = object.actions.get("verify") {
            let mut request = self.client.post(&action.href);
            request = apply_action_headers(request, &action.header)?;
            let response = request
                .json(&json!({ "oid": pointer.oid, "size": pointer.size }))
                .send()
                .map_err(remote_error)?;
            if !response.status().is_success() {
                return Err(response_error(response));
            }
        }
        Ok(pointer)
    }

    fn download_lfs(&self, pointer: &LfsPointer) -> CoreResult<Vec<u8>> {
        let object = self.lfs_batch("download", pointer)?;
        let action = object.actions.get("download").ok_or_else(|| {
            CoreError::Remote(format!("Git LFS object is unavailable: {}", pointer.oid))
        })?;
        let mut request = self.client.get(&action.href);
        request = apply_action_headers(request, &action.header)?;
        let response = request.send().map_err(remote_error)?;
        if !response.status().is_success() {
            return Err(response_error(response));
        }
        let bytes = response.bytes().map_err(remote_error)?.to_vec();
        let actual = LfsPointer::from_bytes(&bytes);
        if actual != *pointer {
            return Err(CoreError::Remote(format!(
                "Git LFS object checksum does not match: {}",
                pointer.oid
            )));
        }
        Ok(bytes)
    }

    fn lfs_batch(&self, operation: &str, pointer: &LfsPointer) -> CoreResult<LfsObject> {
        let url = format!(
            "{}/{}/{}.git/info/lfs/objects/batch",
            self.lfs_base, self.connection.owner, self.connection.repository
        );
        let basic = BASE64.encode(format!("x-access-token:{}", self.token));
        let response = self
            .client
            .post(url)
            .header("Authorization", format!("Basic {basic}"))
            .header("Accept", "application/vnd.git-lfs+json")
            .header("Content-Type", "application/vnd.git-lfs+json")
            .json(&json!({
                "operation": operation,
                "transfers": ["basic"],
                "objects": [{ "oid": pointer.oid, "size": pointer.size }]
            }))
            .send()
            .map_err(remote_error)?;
        if !response.status().is_success() {
            return Err(response_error(response));
        }
        let batch: LfsBatchResponse = response.json().map_err(remote_error)?;
        let object = batch
            .objects
            .into_iter()
            .next()
            .ok_or_else(|| CoreError::Remote("Git LFS returned no object".to_owned()))?;
        if let Some(error) = object.error {
            return Err(CoreError::Remote(format!(
                "Git LFS rejected {}: {}",
                pointer.oid, error.message
            )));
        }
        Ok(object)
    }

    fn repository_path(&self) -> String {
        format!(
            "/repos/{}/{}",
            self.connection.owner, self.connection.repository
        )
    }

    fn request(&self, method: Method, path: &str) -> RequestBuilder {
        self.client
            .request(method, format!("{}{}", self.api_base, path))
            .bearer_auth(&self.token)
            .header("Accept", "application/vnd.github+json")
            .header("X-GitHub-Api-Version", "2026-03-10")
    }

    fn send_get(&self, path: &str) -> CoreResult<Response> {
        for retry_delay in GITHUB_GET_RETRY_DELAYS
            .iter()
            .copied()
            .map(Some)
            .chain(std::iter::once(None))
        {
            match self.request(Method::GET, path).send() {
                Ok(response) if is_retryable_github_status(response.status()) => {
                    if let Some(delay) = retry_delay {
                        thread::sleep(delay);
                    } else {
                        return Ok(response);
                    }
                }
                Ok(response) => return Ok(response),
                Err(error) if is_retryable_github_get_error(&error) => {
                    // Reading a project requires several small GitHub requests. Mobile
                    // networks can drop a reused connection between two blobs, so retry
                    // idempotent reads with a fresh request before failing the operation.
                    if let Some(delay) = retry_delay {
                        thread::sleep(delay);
                    } else {
                        return Err(remote_error(error));
                    }
                }
                Err(error) => return Err(remote_error(error)),
            }
        }
        unreachable!("the GitHub GET retry loop always returns")
    }

    fn get_json<T: for<'de> Deserialize<'de>>(&self, path: &str) -> CoreResult<T> {
        for retry_delay in GITHUB_GET_RETRY_DELAYS
            .iter()
            .copied()
            .map(Some)
            .chain(std::iter::once(None))
        {
            let response = self.send_get(path)?;
            if !response.status().is_success() {
                return Err(response_error(response));
            }
            match response.json() {
                Ok(value) => return Ok(value),
                Err(_) if retry_delay.is_some() => {
                    // A dropped mobile connection can leave an otherwise successful JSON
                    // response incomplete. Re-fetching the same GET is safe.
                    if let Some(delay) = retry_delay {
                        thread::sleep(delay);
                    }
                }
                Err(error) => return Err(remote_error(error)),
            }
        }
        unreachable!("the GitHub JSON retry loop always returns")
    }

    fn post_json<T: for<'de> Deserialize<'de>>(
        &self,
        path: &str,
        body: &Value,
        expected_status: StatusCode,
    ) -> CoreResult<T> {
        let response = self
            .request(Method::POST, path)
            .json(body)
            .send()
            .map_err(remote_error)?;
        if response.status() != expected_status {
            return Err(response_error(response));
        }
        response.json().map_err(remote_error)
    }
}

impl ProjectRemote for GithubRemote {
    fn head(&self) -> CoreResult<Option<String>> {
        self.pull_head()
    }

    fn pull(&self) -> CoreResult<RemoteProject> {
        if !self.repository_exists()? {
            return Err(CoreError::Remote(format!(
                "GitHub repository does not exist: {}/{}",
                self.connection.owner, self.connection.repository
            )));
        }
        let commit = self.pull_head()?;
        let tree = commit
            .as_deref()
            .map(|sha| self.load_tree(sha))
            .transpose()?;
        Ok(RemoteProject { commit, tree })
    }

    fn pull_at_head(&self, head: Option<&str>) -> CoreResult<RemoteProject> {
        if head.is_none() && !self.repository_exists()? {
            return Err(CoreError::Remote(format!(
                "GitHub repository does not exist: {}/{}",
                self.connection.owner, self.connection.repository
            )));
        }
        let commit = head.map(str::to_owned);
        let tree = head.map(|sha| self.load_tree(sha)).transpose()?;
        Ok(RemoteProject { commit, tree })
    }

    fn push(&self, expected_commit: Option<&str>, tree: &ProjectTree) -> CoreResult<String> {
        self.push_tree(expected_commit, tree)
    }
}

#[derive(Debug, Deserialize)]
struct RepositoryResponse {
    full_name: String,
    default_branch: String,
}

#[derive(Debug, Deserialize)]
struct UserResponse {
    login: String,
}

#[derive(Debug, Deserialize)]
struct RefResponse {
    object: ShaResponse,
}

#[derive(Debug, Deserialize)]
struct ShaResponse {
    sha: String,
}

#[derive(Debug, Deserialize)]
struct CommitResponse {
    tree: ShaResponse,
}

#[derive(Debug, Deserialize)]
struct TreeResponse {
    tree: Vec<TreeItem>,
    #[serde(default)]
    truncated: bool,
}

#[derive(Debug, Deserialize)]
struct TreeItem {
    path: String,
    sha: String,
    #[serde(rename = "type")]
    kind: String,
}

#[derive(Debug, Deserialize)]
struct BlobResponse {
    content: String,
    encoding: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct LfsPointer {
    oid: String,
    size: u64,
}

impl LfsPointer {
    fn from_bytes(bytes: &[u8]) -> Self {
        use sha2::Digest;
        let oid = sha2::Sha256::digest(bytes)
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect();
        Self {
            oid,
            size: bytes.len() as u64,
        }
    }

    fn parse(bytes: &[u8]) -> CoreResult<Option<Self>> {
        let Ok(text) = std::str::from_utf8(bytes) else {
            return Ok(None);
        };
        if !text.starts_with("version https://git-lfs.github.com/spec/v1\n") {
            return Ok(None);
        }
        let mut oid = None;
        let mut size = None;
        for line in text.lines() {
            if let Some(value) = line.strip_prefix("oid sha256:") {
                oid = Some(value.to_owned());
            } else if let Some(value) = line.strip_prefix("size ") {
                size =
                    Some(value.parse::<u64>().map_err(|_| {
                        CoreError::Remote("invalid Git LFS pointer size".to_owned())
                    })?);
            }
        }
        let pointer = Self {
            oid: oid.ok_or_else(|| CoreError::Remote("Git LFS pointer has no oid".to_owned()))?,
            size: size
                .ok_or_else(|| CoreError::Remote("Git LFS pointer has no size".to_owned()))?,
        };
        if pointer.oid.len() != 64 || !pointer.oid.bytes().all(|byte| byte.is_ascii_hexdigit()) {
            return Err(CoreError::Remote(
                "Git LFS pointer has an invalid oid".to_owned(),
            ));
        }
        Ok(Some(pointer))
    }

    fn to_bytes(&self) -> Vec<u8> {
        format!(
            "version https://git-lfs.github.com/spec/v1\noid sha256:{}\nsize {}\n",
            self.oid, self.size
        )
        .into_bytes()
    }
}

#[derive(Debug, Deserialize)]
struct LfsBatchResponse {
    objects: Vec<LfsObject>,
}

#[derive(Debug, Deserialize)]
struct LfsObject {
    #[serde(default)]
    actions: BTreeMap<String, LfsAction>,
    error: Option<LfsError>,
}

#[derive(Debug, Deserialize)]
struct LfsAction {
    href: String,
    #[serde(default)]
    header: BTreeMap<String, String>,
}

#[derive(Debug, Deserialize)]
struct LfsError {
    message: String,
}

fn apply_action_headers(
    mut request: RequestBuilder,
    headers: &BTreeMap<String, String>,
) -> CoreResult<RequestBuilder> {
    for (key, value) in headers {
        request = request.header(key.as_str(), value.as_str());
    }
    Ok(request)
}

fn validate_github_name(value: &str, label: &str) -> CoreResult<()> {
    if value.is_empty()
        || value.len() > 100
        || !value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.'))
    {
        return Err(CoreError::Validation(format!(
            "invalid GitHub {label}: {value}"
        )));
    }
    Ok(())
}

fn replace_file(source: &Path, destination: &Path) -> CoreResult<()> {
    match fs::rename(source, destination) {
        Ok(()) => Ok(()),
        Err(error)
            if matches!(
                error.kind(),
                std::io::ErrorKind::AlreadyExists | std::io::ErrorKind::PermissionDenied
            ) && destination.is_file() =>
        {
            fs::remove_file(destination)?;
            fs::rename(source, destination)?;
            Ok(())
        }
        Err(error) => Err(error.into()),
    }
}

fn default_branch() -> String {
    "main".to_owned()
}

fn is_retryable_github_get_error(error: &reqwest::Error) -> bool {
    error.is_timeout() || error.is_connect() || error.is_request() || error.is_body()
}

fn is_retryable_github_status(status: StatusCode) -> bool {
    matches!(
        status,
        StatusCode::BAD_GATEWAY | StatusCode::SERVICE_UNAVAILABLE | StatusCode::GATEWAY_TIMEOUT
    )
}

fn parallel_map_ordered<T, R, F, P>(
    items: &[T],
    concurrency: usize,
    operation: F,
    mut progress: P,
) -> CoreResult<Vec<R>>
where
    T: Sync,
    R: Send,
    F: Fn(&T) -> CoreResult<R> + Sync,
    P: FnMut(usize),
{
    if items.is_empty() {
        return Ok(Vec::new());
    }
    let worker_count = concurrency.max(1).min(items.len());
    let next = AtomicUsize::new(0);
    let cancelled = AtomicBool::new(false);
    let (sender, receiver) = mpsc::channel();
    let mut results = (0..items.len()).map(|_| None).collect::<Vec<_>>();
    let mut worker_panicked = false;

    thread::scope(|scope| {
        let mut workers = Vec::with_capacity(worker_count);
        for _ in 0..worker_count {
            let sender = sender.clone();
            let operation = &operation;
            let next = &next;
            let cancelled = &cancelled;
            workers.push(scope.spawn(move || {
                while !cancelled.load(Ordering::Acquire) {
                    let index = next.fetch_add(1, Ordering::AcqRel);
                    if index >= items.len() {
                        break;
                    }
                    let result = operation(&items[index]);
                    if result.is_err() {
                        cancelled.store(true, Ordering::Release);
                    }
                    if sender.send((index, result)).is_err() {
                        break;
                    }
                }
            }));
        }
        drop(sender);

        let mut completed = 0;
        for (index, result) in receiver {
            completed += 1;
            results[index] = Some(result);
            progress(completed);
        }
        for worker in workers {
            if worker.join().is_err() {
                worker_panicked = true;
            }
        }
    });

    if worker_panicked {
        return Err(CoreError::Remote(
            "GitHub download worker stopped unexpectedly".to_owned(),
        ));
    }
    if let Some(index) = results
        .iter()
        .position(|result| matches!(result, Some(Err(_))))
    {
        if let Some(Err(error)) = results[index].take() {
            return Err(error);
        }
    }
    let mut ordered = Vec::with_capacity(results.len());
    for result in results {
        match result {
            Some(Ok(value)) => ordered.push(value),
            Some(Err(error)) => return Err(error),
            None => {
                return Err(CoreError::Remote(
                    "GitHub download stopped before all files were read".to_owned(),
                ));
            }
        }
    }
    Ok(ordered)
}

fn remote_error(error: reqwest::Error) -> CoreError {
    let category = if error.is_timeout() {
        "timeout"
    } else if error.is_connect() {
        "connection"
    } else if error.is_body() {
        "response body"
    } else if error.is_decode() {
        "response decoding"
    } else {
        "request"
    };
    let host = error
        .url()
        .and_then(|url| url.host_str())
        .unwrap_or("remote host")
        .to_owned();
    let error = error.without_url();
    let mut details = vec![error.to_string()];
    let mut source = error.source();
    while let Some(cause) = source {
        let detail = cause.to_string();
        if !detail.is_empty() && details.last() != Some(&detail) {
            details.push(detail);
        }
        if details.len() == 5 {
            break;
        }
        source = cause.source();
    }
    CoreError::Remote(format!(
        "GitHub request failed ({category}, {host}): {}",
        details.join(": ")
    ))
}

fn response_error(response: reqwest::blocking::Response) -> CoreError {
    let status = response.status();
    let message = response
        .text()
        .unwrap_or_else(|_| "unable to read response body".to_owned());
    CoreError::Remote(format!("GitHub returned {status}: {message}"))
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use serde_json::json;
    use tempfile::tempdir;

    use super::*;

    #[test]
    fn parallel_downloads_respect_the_limit_and_preserve_repository_order() {
        let items = (0usize..12).collect::<Vec<_>>();
        let active = AtomicUsize::new(0);
        let maximum = AtomicUsize::new(0);
        let mut progress = Vec::new();

        let results = parallel_map_ordered(
            &items,
            4,
            |value| {
                let now_active = active.fetch_add(1, Ordering::AcqRel) + 1;
                maximum.fetch_max(now_active, Ordering::AcqRel);
                thread::sleep(Duration::from_millis(5));
                active.fetch_sub(1, Ordering::AcqRel);
                Ok(value * 2)
            },
            |completed| progress.push(completed),
        )
        .expect("download in parallel");

        assert_eq!(
            results,
            items.iter().map(|value| value * 2).collect::<Vec<_>>()
        );
        assert!(maximum.load(Ordering::Acquire) >= 2);
        assert!(maximum.load(Ordering::Acquire) <= 4);
        assert_eq!(progress, (1usize..=items.len()).collect::<Vec<_>>());
    }

    #[test]
    fn merges_changes_to_different_fields() {
        let base = json_file_tree(json!({
            "id": "person-test",
            "projectId": "project-test",
            "name": "Alice",
            "note": ""
        }));
        let ours = json_file_tree(json!({
            "id": "person-test",
            "projectId": "project-test",
            "name": "Alice Smith",
            "note": ""
        }));
        let theirs = json_file_tree(json!({
            "id": "person-test",
            "projectId": "project-test",
            "name": "Alice",
            "note": "Research"
        }));

        let result =
            merge_project_trees(Some(&base), Some(&ours), Some(&theirs)).expect("merge trees");
        assert!(result.conflicts.is_empty());
        let merged = result.tree.expect("merged tree");
        let person: Value = serde_json::from_slice(
            merged
                .files()
                .get("data/people/pe/person-test.jsonld")
                .expect("person file"),
        )
        .expect("parse person");
        assert_eq!(person["name"], "Alice Smith");
        assert_eq!(person["note"], "Research");
    }

    #[test]
    fn place_coordinates_merge_with_notes_but_never_mix_two_gps_points() {
        let place_tree = |coordinates: Value, notes: &str| {
            let mut files = base_files();
            files.insert(
                "data/places/pl/place-test.jsonld".to_owned(),
                serde_json::to_vec_pretty(&json!({
                    "id": "place-test", "projectId": "project-test", "name": "Test place",
                    "coordinates": coordinates, "notes": notes
                }))
                .expect("place JSON"),
            );
            ProjectTree::rebuild_manifest(files).expect("place tree")
        };
        let coordinates = json!({ "latitude": 26, "longitude": 119 });
        let local_coordinates = json!({ "latitude": 27, "longitude": 119 });
        let remote_coordinates = json!({ "latitude": 26, "longitude": 120 });
        let base = place_tree(coordinates.clone(), "");
        let ours = place_tree(local_coordinates.clone(), "");
        let notes = place_tree(coordinates, "Research");
        let result =
            merge_project_trees(Some(&base), Some(&ours), Some(&notes)).expect("merge notes");
        assert!(result.conflicts.is_empty());
        let merged = result.tree.expect("merged tree");
        let record: Value = serde_json::from_slice(
            merged
                .files()
                .get("data/places/pl/place-test.jsonld")
                .expect("place file"),
        )
        .expect("parse place");
        assert_eq!(record["coordinates"], local_coordinates);
        assert_eq!(record["notes"], "Research");

        let theirs = place_tree(remote_coordinates.clone(), "");
        let result =
            merge_project_trees(Some(&base), Some(&ours), Some(&theirs)).expect("merge GPS");
        assert_eq!(result.conflicts.len(), 1);
        assert_eq!(result.conflicts[0].field, "/coordinates");
        assert_eq!(result.conflicts[0].ours, Some(local_coordinates));
        assert_eq!(result.conflicts[0].theirs, Some(remote_coordinates));
        assert!(result.tree.is_none());
    }

    #[test]
    fn reports_same_field_and_delete_modify_conflicts() {
        let base = json_file_tree(json!({
            "id": "person-test",
            "projectId": "project-test",
            "name": "Alice"
        }));
        let ours = json_file_tree(json!({
            "id": "person-test",
            "projectId": "project-test",
            "name": "Alicia"
        }));
        let theirs = json_file_tree(json!({
            "id": "person-test",
            "projectId": "project-test",
            "name": "Alison"
        }));
        let result =
            merge_project_trees(Some(&base), Some(&ours), Some(&theirs)).expect("merge trees");
        assert_eq!(result.conflicts.len(), 1);
        assert_eq!(result.conflicts[0].field, "/name");

        let deleted = remove_person(&ours);
        let result = merge_project_trees(Some(&base), Some(&deleted), Some(&theirs))
            .expect("merge delete and modify");
        assert_eq!(result.conflicts.len(), 1);
        assert_eq!(
            result.conflicts[0].path,
            "data/people/pe/person-test.jsonld"
        );
    }

    #[test]
    fn applies_structured_conflict_resolutions() {
        let base = json_file_tree(json!({
            "id": "person-test",
            "projectId": "project-test",
            "name": "Alice"
        }));
        let ours = json_file_tree(json!({
            "id": "person-test",
            "projectId": "project-test",
            "name": "Alicia"
        }));
        let theirs = json_file_tree(json!({
            "id": "person-test",
            "projectId": "project-test",
            "name": "Alison"
        }));
        let result = merge_project_trees_with_resolutions(
            Some(&base),
            Some(&ours),
            Some(&theirs),
            &[ConflictResolution {
                path: "data/people/pe/person-test.jsonld".to_owned(),
                field: "/name".to_owned(),
                choice: ResolutionChoice::Theirs,
            }],
        )
        .expect("resolve conflict");

        assert!(result.conflicts.is_empty());
        let person: Value = serde_json::from_slice(
            result
                .tree
                .expect("resolved tree")
                .files()
                .get("data/people/pe/person-test.jsonld")
                .expect("person file"),
        )
        .expect("parse person");
        assert_eq!(person["name"], "Alison");
    }

    #[test]
    fn requires_an_explicit_initialization_strategy_without_a_shared_baseline() {
        let directory = tempdir().expect("create temporary directory");
        let database = directory.path().join("branchloom.sqlite3");
        let mut application =
            ApplicationService::open(&database).expect("open application service");
        application
            .create_project_with_id(
                "project-test".to_owned(),
                crate::core::project::NewProject {
                    name: "Local".to_owned(),
                    description: String::new(),
                },
            )
            .expect("create project");
        let local = application
            .export_project_tree("project-test")
            .expect("export local project");
        let remote = FakeRemote::new(RemoteProject {
            commit: Some("commit-remote".to_owned()),
            tree: Some(replace_project_name(&local, "Remote")),
        });
        let connection = GithubConnection {
            owner: "alice".to_owned(),
            repository: "family".to_owned(),
            branch: "main".to_owned(),
            last_synced_commit: None,
        };
        let service = SyncService::new(
            &mut application,
            &remote,
            directory.path().join("sync"),
            connection,
        )
        .expect("create sync service");

        let error = service
            .plan("project-test", SyncMode::PullThenPush)
            .err()
            .expect("initialization choice must be required");

        assert!(error
            .to_string()
            .contains("remote project has history but no local synchronization baseline"));
        assert_eq!(remote.calls.borrow().as_slice(), ["pull"]);
    }

    #[test]
    fn imports_a_remote_project_with_its_stable_id_without_pushing() {
        let source_directory = tempdir().expect("create source directory");
        let mut source =
            ApplicationService::open(source_directory.path().join("branchloom.sqlite3"))
                .expect("open source application");
        source
            .create_project_with_id(
                "project-remote".to_owned(),
                crate::core::project::NewProject {
                    name: "Remote family".to_owned(),
                    description: "Shared archive".to_owned(),
                },
            )
            .expect("create remote project");
        let remote_tree = source
            .export_project_tree("project-remote")
            .expect("export remote project");
        let remote = FakeRemote::new(RemoteProject {
            commit: Some("commit-remote".to_owned()),
            tree: Some(remote_tree),
        });

        let target_directory = tempdir().expect("create target directory");
        let mut application =
            ApplicationService::open(target_directory.path().join("branchloom.sqlite3"))
                .expect("open target application");
        let mut service = RemoteProjectImportService::new(&mut application, &remote);
        let plan = service.plan(None).expect("plan remote import");
        assert_eq!(plan.summary().project_id, "project-remote");
        assert_eq!(plan.summary().project_name, "Remote family");
        assert!(!plan.summary().already_exists);

        let imported = service.apply(plan).expect("apply remote import");

        assert_eq!(imported.id, "project-remote");
        assert!(remote.pushed.borrow().is_none());
        assert_eq!(remote.calls.borrow().as_slice(), ["pull"]);
    }

    #[test]
    fn replaces_an_empty_placeholder_with_the_remote_stable_project() {
        let source_directory = tempdir().expect("create source directory");
        let mut source =
            ApplicationService::open(source_directory.path().join("branchloom.sqlite3"))
                .expect("open source application");
        source
            .create_project_with_id(
                "project-remote".to_owned(),
                crate::core::project::NewProject {
                    name: "Remote family".to_owned(),
                    description: String::new(),
                },
            )
            .expect("create remote project");
        let remote = FakeRemote::new(RemoteProject {
            commit: Some("commit-remote".to_owned()),
            tree: Some(
                source
                    .export_project_tree("project-remote")
                    .expect("export remote project"),
            ),
        });

        let target_directory = tempdir().expect("create target directory");
        let mut application =
            ApplicationService::open(target_directory.path().join("branchloom.sqlite3"))
                .expect("open target application");
        application
            .create_project_with_id(
                "project-placeholder".to_owned(),
                crate::core::project::NewProject {
                    name: "Temporary".to_owned(),
                    description: String::new(),
                },
            )
            .expect("create placeholder");
        let mut service = RemoteProjectImportService::new(&mut application, &remote);
        let plan = service
            .plan(Some("project-placeholder"))
            .expect("plan placeholder replacement");
        assert_eq!(
            plan.summary().replaces_project_id.as_deref(),
            Some("project-placeholder")
        );

        let imported = service.apply(plan).expect("replace placeholder");

        assert_eq!(imported.id, "project-remote");
        assert!(matches!(
            application.get_project("project-placeholder"),
            Err(CoreError::NotFound { .. })
        ));
        assert!(remote.pushed.borrow().is_none());
    }

    #[test]
    fn refuses_to_replace_a_placeholder_that_contains_business_records() {
        let source_directory = tempdir().expect("create source directory");
        let mut source =
            ApplicationService::open(source_directory.path().join("branchloom.sqlite3"))
                .expect("open source application");
        source
            .create_project_with_id(
                "project-remote".to_owned(),
                crate::core::project::NewProject {
                    name: "Remote family".to_owned(),
                    description: String::new(),
                },
            )
            .expect("create remote project");
        let remote = FakeRemote::new(RemoteProject {
            commit: Some("commit-remote".to_owned()),
            tree: Some(
                source
                    .export_project_tree("project-remote")
                    .expect("export remote project"),
            ),
        });

        let target_directory = tempdir().expect("create target directory");
        let mut application =
            ApplicationService::open(target_directory.path().join("branchloom.sqlite3"))
                .expect("open target application");
        application
            .create_project_with_id(
                "project-placeholder".to_owned(),
                crate::core::project::NewProject {
                    name: "Local family".to_owned(),
                    description: String::new(),
                },
            )
            .expect("create local project");
        application
            .put_record(
                crate::storage::Resource::Person,
                "person-local",
                "project-placeholder",
                &json!({
                    "id": "person-local",
                    "projectId": "project-placeholder",
                    "names": [],
                    "updatedAt": "2026-01-01T00:00:00Z"
                }),
            )
            .expect("create local person");
        let service = RemoteProjectImportService::new(&mut application, &remote);

        let error = service
            .plan(Some("project-placeholder"))
            .err()
            .expect("non-empty replacement must fail");

        assert!(error
            .to_string()
            .contains("local project is not empty and cannot be replaced"));
        assert!(application
            .get_record(crate::storage::Resource::Person, "person-local")
            .expect("read local person")
            .is_some());
        assert!(remote.pushed.borrow().is_none());
    }

    #[test]
    fn rejects_a_remote_project_with_a_different_stable_id() {
        let directory = tempdir().expect("create temporary directory");
        let database = directory.path().join("branchloom.sqlite3");
        let mut application =
            ApplicationService::open(&database).expect("open application service");
        application
            .create_project_with_id(
                "project-local".to_owned(),
                crate::core::project::NewProject {
                    name: "Same name".to_owned(),
                    description: String::new(),
                },
            )
            .expect("create project");
        let local = application
            .export_project_tree("project-local")
            .expect("export local project");
        let remote = FakeRemote::new(RemoteProject {
            commit: Some("commit-remote".to_owned()),
            tree: Some(replace_project_id(&local, "project-remote")),
        });
        let connection = GithubConnection {
            owner: "alice".to_owned(),
            repository: "family".to_owned(),
            branch: "main".to_owned(),
            last_synced_commit: None,
        };
        let service = SyncService::new(
            &mut application,
            &remote,
            directory.path().join("sync"),
            connection,
        )
        .expect("create sync service");

        let error = service
            .plan_with_resolutions_and_initialization(
                "project-local",
                SyncMode::PullThenPush,
                &[],
                Some(SyncInitializationStrategy::Remote),
            )
            .err()
            .expect("different project ids must be rejected");

        assert!(error.to_string().contains(
            "remote project id project-remote does not match local project id project-local"
        ));
        assert!(!directory.path().join("sync/base.blp").exists());
        assert!(remote.pushed.borrow().is_none());
    }

    #[test]
    fn initializes_from_the_remote_project_only_after_preview_and_apply() {
        let directory = tempdir().expect("create temporary directory");
        let database = directory.path().join("branchloom.sqlite3");
        let mut application =
            ApplicationService::open(&database).expect("open application service");
        application
            .create_project_with_id(
                "project-test".to_owned(),
                crate::core::project::NewProject {
                    name: "Local".to_owned(),
                    description: String::new(),
                },
            )
            .expect("create project");
        let local = application
            .export_project_tree("project-test")
            .expect("export local project");
        let remote_tree = replace_project_name(&local, "Remote");
        let remote = FakeRemote::new(RemoteProject {
            commit: Some("commit-remote".to_owned()),
            tree: Some(remote_tree.clone()),
        });
        let state_directory = directory.path().join("sync");
        let connection = GithubConnection {
            owner: "alice".to_owned(),
            repository: "family".to_owned(),
            branch: "main".to_owned(),
            last_synced_commit: None,
        };
        let mut service = SyncService::new(&mut application, &remote, &state_directory, connection)
            .expect("create sync service");

        let plan = service
            .plan_with_resolutions_and_initialization(
                "project-test",
                SyncMode::PullThenPush,
                &[],
                Some(SyncInitializationStrategy::Remote),
            )
            .expect("preview remote initialization");
        assert!(plan.summary().changed_local);
        assert!(!plan.summary().will_push);
        assert!(plan.summary().conflicts.is_empty());
        assert!(plan.summary().fingerprint.starts_with("sync.v2."));

        let outcome = service
            .apply(plan, SyncMode::PullThenPush)
            .expect("apply remote initialization");
        assert_eq!(outcome.status, "upToDate");
        assert!(outcome.changed_local);
        assert!(outcome.baseline_updated);
        drop(service);

        assert_eq!(
            application
                .get_project("project-test")
                .expect("read initialized project")
                .name,
            "Remote"
        );
        assert_eq!(remote.calls.borrow().as_slice(), ["pull"]);
        assert!(remote.pushed.borrow().is_none());
        assert_eq!(
            load_connection(&state_directory)
                .expect("load initialized connection")
                .last_synced_commit
                .as_deref(),
            Some("commit-remote")
        );
        assert_eq!(
            ProjectTree::read_archive(&state_directory.join(SYNC_BASE_FILE))
                .expect("read synchronization baseline"),
            remote_tree
        );
    }

    #[test]
    fn initializes_from_the_local_project_only_after_preview_and_apply() {
        let directory = tempdir().expect("create temporary directory");
        let database = directory.path().join("branchloom.sqlite3");
        let mut application =
            ApplicationService::open(&database).expect("open application service");
        application
            .create_project_with_id(
                "project-test".to_owned(),
                crate::core::project::NewProject {
                    name: "Local".to_owned(),
                    description: String::new(),
                },
            )
            .expect("create project");
        let local = application
            .export_project_tree("project-test")
            .expect("export local project");
        let remote = FakeRemote::new(RemoteProject {
            commit: Some("commit-remote".to_owned()),
            tree: Some(replace_project_name(&local, "Remote")),
        });
        let state_directory = directory.path().join("sync");
        let connection = GithubConnection {
            owner: "alice".to_owned(),
            repository: "family".to_owned(),
            branch: "main".to_owned(),
            last_synced_commit: None,
        };
        let mut service = SyncService::new(&mut application, &remote, &state_directory, connection)
            .expect("create sync service");

        let plan = service
            .plan_with_resolutions_and_initialization(
                "project-test",
                SyncMode::PullThenPush,
                &[],
                Some(SyncInitializationStrategy::Local),
            )
            .expect("preview local initialization");
        assert!(!plan.summary().changed_local);
        assert!(plan.summary().will_push);
        assert!(plan.summary().conflicts.is_empty());

        let outcome = service
            .apply(plan, SyncMode::PullThenPush)
            .expect("apply local initialization");
        assert_eq!(outcome.status, "synchronized");
        assert!(!outcome.changed_local);
        assert!(outcome.baseline_updated);
        drop(service);

        assert_eq!(remote.calls.borrow().as_slice(), ["pull", "push"]);
        assert_eq!(remote.pushed.borrow().as_ref(), Some(&local));
        assert_eq!(
            load_connection(&state_directory)
                .expect("load initialized connection")
                .last_synced_commit
                .as_deref(),
            Some("commit-new")
        );
        assert_eq!(
            ProjectTree::read_archive(&state_directory.join(SYNC_BASE_FILE))
                .expect("read synchronization baseline"),
            local
        );
    }

    #[test]
    fn synchronization_always_pulls_before_it_pushes() {
        let directory = tempdir().expect("create temporary directory");
        let database = directory.path().join("branchloom.sqlite3");
        let mut application =
            ApplicationService::open(&database).expect("open application service");
        application
            .create_project_with_id(
                "project-test".to_owned(),
                crate::core::project::NewProject {
                    name: "Family".to_owned(),
                    description: String::new(),
                },
            )
            .expect("create project");
        let local = application
            .export_project_tree("project-test")
            .expect("export project");
        let remote = FakeRemote::new(RemoteProject {
            commit: None,
            tree: None,
        });
        let connection = GithubConnection {
            owner: "alice".to_owned(),
            repository: "family".to_owned(),
            branch: "main".to_owned(),
            last_synced_commit: None,
        };
        let mut service = SyncService::new(
            &mut application,
            &remote,
            directory.path().join("sync"),
            connection,
        )
        .expect("create sync service");
        let outcome = service
            .run("project-test", SyncMode::PullThenPush)
            .expect("synchronize project");

        assert_eq!(remote.calls.borrow().as_slice(), ["pull", "push"]);
        assert_eq!(remote.pushed.borrow().as_ref(), Some(&local));
        assert_eq!(outcome.pushed_commit.as_deref(), Some("commit-new"));
        assert!(outcome.baseline_updated);
        assert!(outcome.error.is_none());
    }

    #[test]
    fn synchronization_reuses_the_baseline_when_the_remote_head_is_unchanged() {
        let directory = tempdir().expect("create temporary directory");
        let database = directory.path().join("branchloom.sqlite3");
        let mut application =
            ApplicationService::open(&database).expect("open application service");
        application
            .create_project_with_id(
                "project-test".to_owned(),
                crate::core::project::NewProject {
                    name: "Family".to_owned(),
                    description: String::new(),
                },
            )
            .expect("create project");
        let local = application
            .export_project_tree("project-test")
            .expect("export project");
        let state_directory = directory.path().join("sync");
        let mut connection = GithubConnection {
            owner: "alice".to_owned(),
            repository: "family".to_owned(),
            branch: "main".to_owned(),
            last_synced_commit: None,
        };
        save_sync_baseline(
            &state_directory,
            &local,
            &mut connection,
            Some("commit-base".to_owned()),
        )
        .expect("save baseline");
        let remote = HeadAwareRemote {
            commit: Some("commit-base".to_owned()),
            calls: RefCell::new(Vec::new()),
        };
        let service = SyncService::new(&mut application, &remote, &state_directory, connection)
            .expect("create sync service");

        let plan = service
            .plan("project-test", SyncMode::PullThenPush)
            .expect("plan synchronization");

        assert!(!plan.summary().changed_local);
        assert!(!plan.summary().will_push);
        assert_eq!(plan.summary().pulled_commit.as_deref(), Some("commit-base"));
        assert_eq!(remote.calls.borrow().as_slice(), ["head"]);
    }

    #[test]
    fn failed_push_does_not_apply_remote_changes_locally() {
        let directory = tempdir().expect("create temporary directory");
        let database = directory.path().join("branchloom.sqlite3");
        let mut application =
            ApplicationService::open(&database).expect("open application service");
        application
            .create_project_with_id(
                "project-test".to_owned(),
                crate::core::project::NewProject {
                    name: "Local".to_owned(),
                    description: String::new(),
                },
            )
            .expect("create project");
        let base = application
            .export_project_tree("project-test")
            .expect("export base project");
        let state_directory = directory.path().join("sync");
        let mut connection = GithubConnection {
            owner: "alice".to_owned(),
            repository: "family".to_owned(),
            branch: "main".to_owned(),
            last_synced_commit: None,
        };
        save_sync_baseline(
            &state_directory,
            &base,
            &mut connection,
            Some("commit-base".to_owned()),
        )
        .expect("save baseline");
        application
            .update_project(
                "project-test",
                crate::core::project::ProjectPatch {
                    name: "Local".to_owned(),
                    description: "local change".to_owned(),
                    display_style: None,
                },
            )
            .expect("change local project");
        let remote_tree = replace_project_name(&base, "Remote");
        let remote = FailingPushRemote {
            pulled: RemoteProject {
                commit: Some("commit-remote".to_owned()),
                tree: Some(remote_tree),
            },
        };
        let mut service = SyncService::new(&mut application, &remote, &state_directory, connection)
            .expect("create sync service");

        let error = service
            .run("project-test", SyncMode::PullThenPush)
            .expect_err("push must fail");
        assert!(error.to_string().contains("push failed"));
        drop(service);
        assert_eq!(
            application
                .get_project("project-test")
                .expect("read local project")
                .name,
            "Local"
        );
    }

    #[test]
    fn successful_push_followed_by_stale_local_plan_reports_partial_success() {
        let directory = tempdir().expect("create temporary directory");
        let database = directory.path().join("branchloom.sqlite3");
        let mut application =
            ApplicationService::open(&database).expect("open application service");
        application
            .create_project_with_id(
                "project-test".to_owned(),
                crate::core::project::NewProject {
                    name: "Local".to_owned(),
                    description: String::new(),
                },
            )
            .expect("create project");
        let base = application
            .export_project_tree("project-test")
            .expect("export base project");
        let state_directory = directory.path().join("sync");
        let mut connection = GithubConnection {
            owner: "alice".to_owned(),
            repository: "family".to_owned(),
            branch: "main".to_owned(),
            last_synced_commit: None,
        };
        save_sync_baseline(
            &state_directory,
            &base,
            &mut connection,
            Some("commit-base".to_owned()),
        )
        .expect("save baseline");
        application
            .update_project(
                "project-test",
                crate::core::project::ProjectPatch {
                    name: "Local".to_owned(),
                    description: "local change".to_owned(),
                    display_style: None,
                },
            )
            .expect("change local project");
        let remote = FakeRemote::new(RemoteProject {
            commit: Some("commit-remote".to_owned()),
            tree: Some(replace_project_name(&base, "Remote")),
        });
        let mut service = SyncService::new(&mut application, &remote, &state_directory, connection)
            .expect("create sync service");
        let plan = service
            .plan("project-test", SyncMode::PullThenPush)
            .expect("plan sync");
        let mut concurrent = ApplicationService::open(&database).expect("open concurrent service");
        concurrent
            .update_project(
                "project-test",
                crate::core::project::ProjectPatch {
                    name: "Concurrent".to_owned(),
                    description: String::new(),
                    display_style: None,
                },
            )
            .expect("change local revision");

        let outcome = service
            .apply(plan, SyncMode::PullThenPush)
            .expect("partial success is explicit");
        assert_eq!(outcome.status, "remotePushedLocalFailed");
        assert_eq!(outcome.pushed_commit.as_deref(), Some("commit-new"));
        assert!(!outcome.changed_local);
        assert!(!outcome.baseline_updated);
        assert!(outcome
            .error
            .as_deref()
            .is_some_and(|error| error.contains("revision")));
    }

    struct FakeRemote {
        pulled: RemoteProject,
        calls: RefCell<Vec<&'static str>>,
        pushed: RefCell<Option<ProjectTree>>,
    }

    impl FakeRemote {
        fn new(pulled: RemoteProject) -> Self {
            Self {
                pulled,
                calls: RefCell::new(Vec::new()),
                pushed: RefCell::new(None),
            }
        }
    }

    impl ProjectRemote for FakeRemote {
        fn pull(&self) -> CoreResult<RemoteProject> {
            self.calls.borrow_mut().push("pull");
            Ok(self.pulled.clone())
        }

        fn push(&self, _expected_commit: Option<&str>, tree: &ProjectTree) -> CoreResult<String> {
            self.calls.borrow_mut().push("push");
            *self.pushed.borrow_mut() = Some(tree.clone());
            Ok("commit-new".to_owned())
        }
    }

    struct HeadAwareRemote {
        commit: Option<String>,
        calls: RefCell<Vec<&'static str>>,
    }

    impl ProjectRemote for HeadAwareRemote {
        fn head(&self) -> CoreResult<Option<String>> {
            self.calls.borrow_mut().push("head");
            Ok(self.commit.clone())
        }

        fn pull(&self) -> CoreResult<RemoteProject> {
            self.calls.borrow_mut().push("pull");
            Err(CoreError::Conflict(
                "the unchanged baseline shortcut should avoid a full pull".to_owned(),
            ))
        }

        fn push(&self, _expected_commit: Option<&str>, _tree: &ProjectTree) -> CoreResult<String> {
            self.calls.borrow_mut().push("push");
            Err(CoreError::Conflict(
                "the unchanged baseline shortcut should avoid a push".to_owned(),
            ))
        }
    }

    struct FailingPushRemote {
        pulled: RemoteProject,
    }

    impl ProjectRemote for FailingPushRemote {
        fn pull(&self) -> CoreResult<RemoteProject> {
            Ok(self.pulled.clone())
        }

        fn push(&self, _expected_commit: Option<&str>, _tree: &ProjectTree) -> CoreResult<String> {
            Err(CoreError::Conflict("push failed".to_owned()))
        }
    }

    fn replace_project_name(tree: &ProjectTree, name: &str) -> ProjectTree {
        let mut files = tree.clone().into_files();
        let mut project: Value =
            serde_json::from_slice(files.get("project.jsonld").expect("project document"))
                .expect("parse project document");
        project["name"] = json!(name);
        files.insert(
            "project.jsonld".to_owned(),
            serde_json::to_vec_pretty(&project).expect("serialize project document"),
        );
        ProjectTree::rebuild_manifest(files).expect("rebuild project manifest")
    }

    fn replace_project_id(tree: &ProjectTree, project_id: &str) -> ProjectTree {
        let mut files = tree.clone().into_files();
        let mut project: Value =
            serde_json::from_slice(files.get("project.jsonld").expect("project document"))
                .expect("parse project document");
        project["id"] = json!(project_id);
        files.insert(
            "project.jsonld".to_owned(),
            serde_json::to_vec_pretty(&project).expect("serialize project document"),
        );
        ProjectTree::rebuild_manifest(files).expect("rebuild project manifest")
    }

    fn json_file_tree(person: Value) -> ProjectTree {
        let base = base_files();
        let mut files = ProjectTree::rebuild_manifest(base)
            .expect("build base tree")
            .into_files();
        files.insert(
            "data/people/pe/person-test.jsonld".to_owned(),
            serde_json::to_vec_pretty(&person).expect("serialize person"),
        );
        ProjectTree::rebuild_manifest(files).expect("build project tree")
    }

    fn base_files() -> BTreeMap<String, Vec<u8>> {
        BTreeMap::from([
            (
                "project.jsonld".to_owned(),
                serde_json::to_vec_pretty(&json!({
                    "id": "project-test",
                    "name": "Family"
                }))
                .expect("serialize project"),
            ),
            ("context/branchloom-v1.jsonld".to_owned(), b"{}".to_vec()),
        ])
    }

    fn remove_person(tree: &ProjectTree) -> ProjectTree {
        let mut files = tree.clone().into_files();
        files.remove("data/people/pe/person-test.jsonld");
        ProjectTree::rebuild_manifest(files).expect("rebuild without person")
    }

    fn relation_type_json(id: &str, topology: &str, name: &str, desc: &str, sort: i32) -> Value {
        json!({
            "@context": "https://branchloom.app/context/v1",
            "@id": format!("urn:uuid:{id}"),
            "@type": "RelationType",
            "id": id,
            "projectId": "project-test",
            "topology": topology,
            "name": name,
            "direction": if topology == "parent" { "directed" } else { "symmetric" },
            "fromRole": if topology == "parent" { "长辈" } else { "" },
            "toRole": if topology == "parent" { "晚辈" } else { "" },
            "lineStyle": "long_dashed",
            "colorToken": "blue",
            "description": desc,
            "sortOrder": sort,
            "createdAt": "2026-11-23T15:00:00.000Z",
            "updatedAt": "2026-11-23T15:00:00.000Z"
        })
    }

    #[test]
    fn merges_different_fields_of_same_relation_type() {
        let rt_path = "data/relation-types/rt/rt-1.jsonld";
        let make_tree = |desc: &str, sort: i32| {
            let mut files = base_files();
            files.insert(
                rt_path.to_owned(),
                serde_json::to_vec_pretty(&relation_type_json(
                    "rt-1",
                    "association",
                    "宿敌",
                    desc,
                    sort,
                ))
                .unwrap(),
            );
            ProjectTree::rebuild_manifest(files).unwrap()
        };
        let base = make_tree("初始说明", 10);
        let ours = make_tree("本地更新说明", 10);
        let theirs = make_tree("初始说明", 42);

        let merged = merge_project_trees(Some(&base), Some(&ours), Some(&theirs)).expect("merge");
        assert!(merged.conflicts.is_empty());
        let tree = merged.tree.expect("merged tree");
        let rt: Value = serde_json::from_slice(tree.files().get(rt_path).unwrap()).unwrap();
        assert_eq!(rt["description"], "本地更新说明");
        assert_eq!(rt["sortOrder"], 42);
    }

    #[test]
    fn detects_duplicate_normalized_relation_type_name_conflict_and_allows_resolution() {
        let base = ProjectTree::rebuild_manifest(base_files()).unwrap();
        let mut ours_files = base_files();
        ours_files.insert(
            "data/relation-types/aa/aa-ours.jsonld".to_owned(),
            serde_json::to_vec_pretty(&relation_type_json(
                "aa-ours",
                "association",
                "宿敌",
                "本地版",
                10,
            ))
            .unwrap(),
        );
        let ours = ProjectTree::rebuild_manifest(ours_files).unwrap();

        let mut theirs_files = base_files();
        theirs_files.insert(
            "data/relation-types/bb/bb-theirs.jsonld".to_owned(),
            serde_json::to_vec_pretty(&relation_type_json(
                "bb-theirs",
                "association",
                " 宿 敌 ",
                "远端版",
                20,
            ))
            .unwrap(),
        );
        let theirs = ProjectTree::rebuild_manifest(theirs_files).unwrap();

        let conflicted =
            merge_project_trees(Some(&base), Some(&ours), Some(&theirs)).expect("merge");
        assert!(conflicted.tree.is_none());
        assert_eq!(conflicted.conflicts.len(), 1);
        assert_eq!(
            conflicted.conflicts[0].field,
            "integrity:duplicateRelationTypeName"
        );

        let resolved = merge_project_trees_with_resolutions(
            Some(&base),
            Some(&ours),
            Some(&theirs),
            &[ConflictResolution {
                path: conflicted.conflicts[0].path.clone(),
                field: conflicted.conflicts[0].field.clone(),
                choice: ResolutionChoice::Ours,
            }],
        )
        .expect("resolve duplicate name");
        assert!(resolved.conflicts.is_empty());
        let tree = resolved.tree.expect("resolved tree");
        assert!(tree
            .files()
            .contains_key("data/relation-types/aa/aa-ours.jsonld"));
        assert!(!tree
            .files()
            .contains_key("data/relation-types/bb/bb-theirs.jsonld"));
    }

    #[test]
    fn detects_deleted_relation_type_vs_added_relationship_conflict_and_blocks_push() {
        let rt_path = "data/relation-types/rt/rt-rival.jsonld";
        let rel_path = "data/relationships/re/rel-rival.jsonld";
        let mut base_f = base_files();
        base_f.insert(
            rt_path.to_owned(),
            serde_json::to_vec_pretty(&relation_type_json(
                "rt-rival",
                "association",
                "宿敌",
                "",
                10,
            ))
            .unwrap(),
        );
        let base = ProjectTree::rebuild_manifest(base_f.clone()).unwrap();

        // Ours deletes the RelationType.
        let mut ours_f = base_f.clone();
        ours_f.remove(rt_path);
        let ours = ProjectTree::rebuild_manifest(ours_f).unwrap();

        // Theirs keeps the RelationType and adds a Relationship referencing it.
        let mut theirs_f = base_f;
        theirs_f.insert(
            rel_path.to_owned(),
            serde_json::to_vec_pretty(&json!({
                "@context": "https://branchloom.app/context/v1",
                "@id": "urn:uuid:rel-rival",
                "@type": "Relationship",
                "id": "rel-rival",
                "projectId": "project-test",
                "fromPersonId": "person-a",
                "toPersonId": "person-b",
                "category": "association",
                "type": "custom",
                "relationTypeId": "rt-rival",
                "notes": "",
                "sourceIds": []
            }))
            .unwrap(),
        );
        let theirs = ProjectTree::rebuild_manifest(theirs_f).unwrap();

        let conflicted =
            merge_project_trees(Some(&base), Some(&ours), Some(&theirs)).expect("merge");
        assert!(conflicted.tree.is_none());
        assert_eq!(conflicted.conflicts.len(), 1);
        assert_eq!(conflicted.conflicts[0].path, rel_path);
        assert_eq!(
            conflicted.conflicts[0].field,
            "integrity:missingRelationType"
        );

        // Resolve choosing Theirs -> restores rt_path and keeps rel_path.
        let keep_theirs = merge_project_trees_with_resolutions(
            Some(&base),
            Some(&ours),
            Some(&theirs),
            &[ConflictResolution {
                path: rel_path.to_owned(),
                field: "integrity:missingRelationType".to_owned(),
                choice: ResolutionChoice::Theirs,
            }],
        )
        .expect("resolve keeping theirs");
        assert!(keep_theirs.conflicts.is_empty());
        let tree_theirs = keep_theirs.tree.expect("resolved tree");
        assert!(tree_theirs.files().contains_key(rt_path));
        assert!(tree_theirs.files().contains_key(rel_path));

        // Resolve choosing Ours -> keeps deletion of rt_path and drops dangling rel_path.
        let keep_ours = merge_project_trees_with_resolutions(
            Some(&base),
            Some(&ours),
            Some(&theirs),
            &[ConflictResolution {
                path: rel_path.to_owned(),
                field: "integrity:missingRelationType".to_owned(),
                choice: ResolutionChoice::Ours,
            }],
        )
        .expect("resolve keeping ours");
        assert!(keep_ours.conflicts.is_empty());
        let tree_ours = keep_ours.tree.expect("resolved tree");
        assert!(!tree_ours.files().contains_key(rt_path));
        assert!(!tree_ours.files().contains_key(rel_path));
    }

    #[test]
    fn merges_project_display_style_fieldwise_and_reports_theme_conflicts() {
        let make_tree = |name: &str, display_style: Option<Value>| {
            let mut files = base_files();
            let mut project = json!({
                "@context": "https://branchloom.app/context/v1",
                "@id": "urn:uuid:project-test",
                "@type": "Project",
                "id": "project-test",
                "name": name,
                "description": "",
                "createdAt": "2026-01-01T00:00:00Z",
                "updatedAt": "2026-01-01T00:00:00Z"
            });
            if let Some(style) = display_style {
                project["displayStyle"] = style;
            }
            files.insert(
                "project.jsonld".to_owned(),
                serde_json::to_vec_pretty(&project).unwrap(),
            );
            ProjectTree::rebuild_manifest(files).unwrap()
        };

        // Case 1: remote adds displayStyle while local renames project -> auto-merges cleanly.
        let base = make_tree("初始家谱", None);
        let ours = make_tree("本地改名", None);
        let theirs = make_tree(
            "初始家谱",
            Some(json!({ "theme": "studio", "edgeRouting": "bezier" })),
        );
        let merged = merge_project_trees(Some(&base), Some(&ours), Some(&theirs)).expect("merge");
        assert!(merged.conflicts.is_empty());
        let parsed = merged.tree.unwrap().parse_project_data().unwrap();
        assert_eq!(parsed.project["name"], "本地改名");
        assert_eq!(
            parsed.project["displayStyle"],
            json!({ "theme": "studio", "edgeRouting": "bezier" })
        );

        // Case 2: local changes theme, remote changes edgeRouting -> field-wise auto-merge.
        let base = make_tree("家谱", Some(json!({ "theme": "atelier" })));
        let ours = make_tree("家谱", Some(json!({ "theme": "obsidian" })));
        let theirs = make_tree(
            "家谱",
            Some(json!({ "theme": "atelier", "edgeRouting": "orthogonal" })),
        );
        let merged = merge_project_trees(Some(&base), Some(&ours), Some(&theirs)).expect("merge");
        assert!(merged.conflicts.is_empty());
        let parsed = merged.tree.unwrap().parse_project_data().unwrap();
        assert_eq!(
            parsed.project["displayStyle"],
            json!({ "theme": "obsidian", "edgeRouting": "orthogonal" })
        );

        // Case 3: conflicting theme produces a /displayStyle/theme conflict and resolves cleanly.
        let conflicting_theirs = make_tree("家谱", Some(json!({ "theme": "studio" })));
        let conflicted = merge_project_trees(Some(&base), Some(&ours), Some(&conflicting_theirs))
            .expect("conflict");
        assert_eq!(conflicted.conflicts.len(), 1);
        assert_eq!(conflicted.conflicts[0].path, "project.jsonld");
        assert_eq!(conflicted.conflicts[0].field, "/displayStyle/theme");

        let resolved = merge_project_trees_with_resolutions(
            Some(&base),
            Some(&ours),
            Some(&conflicting_theirs),
            &[ConflictResolution {
                path: "project.jsonld".to_owned(),
                field: "/displayStyle/theme".to_owned(),
                choice: ResolutionChoice::Theirs,
            }],
        )
        .expect("resolve conflict");
        assert!(resolved.conflicts.is_empty());
        let parsed = resolved.tree.unwrap().parse_project_data().unwrap();
        assert_eq!(parsed.project["displayStyle"], json!({ "theme": "studio" }));
    }

    #[test]
    fn sync_service_persists_display_style_and_rejects_invalid_remote_style() {
        let directory = tempdir().expect("temporary directory");
        let database = directory.path().join("branchloom.sqlite3");
        let mut application =
            ApplicationService::open(&database).expect("open application service");
        application
            .create_project_with_id(
                "project-test".to_owned(),
                crate::core::project::NewProject {
                    name: "Local".to_owned(),
                    description: String::new(),
                },
            )
            .expect("create project");
        let base = application
            .export_project_tree("project-test")
            .expect("export base");
        let state_directory = directory.path().join("sync");
        let mut connection = GithubConnection {
            owner: "alice".to_owned(),
            repository: "family".to_owned(),
            branch: "main".to_owned(),
            last_synced_commit: None,
        };
        save_sync_baseline(
            &state_directory,
            &base,
            &mut connection,
            Some("commit-base".to_owned()),
        )
        .expect("save baseline");

        let mut remote_files = base.clone().into_files();
        let mut remote_project: Value =
            serde_json::from_slice(remote_files.get("project.jsonld").unwrap()).unwrap();
        remote_project["displayStyle"] = json!({
            "theme": "obsidian",
            "edgeRouting": "orthogonal"
        });
        remote_files.insert(
            "project.jsonld".to_owned(),
            serde_json::to_vec_pretty(&remote_project).unwrap(),
        );
        let remote_tree = ProjectTree::rebuild_manifest(remote_files.clone()).unwrap();
        let remote = FakeRemote::new(RemoteProject {
            commit: Some("commit-styled".to_owned()),
            tree: Some(remote_tree),
        });
        let mut service = SyncService::new(
            &mut application,
            &remote,
            &state_directory,
            connection.clone(),
        )
        .expect("create sync service");
        let outcome = service
            .run("project-test", SyncMode::PullThenPush)
            .expect("sync styled project");
        assert_eq!(outcome.status, "upToDate");
        drop(service);
        assert_eq!(
            application
                .get_project("project-test")
                .unwrap()
                .display_style,
            Some(crate::core::project::ProjectDisplayStyle {
                theme: "obsidian".to_owned(),
                edge_routing: Some("orthogonal".to_owned()),
            })
        );

        remote_project["displayStyle"] = json!({ "theme": "invalid-skin" });
        remote_files.insert(
            "project.jsonld".to_owned(),
            serde_json::to_vec_pretty(&remote_project).unwrap(),
        );
        let bad_remote_tree = ProjectTree::rebuild_manifest(remote_files).unwrap();
        let bad_remote = FakeRemote::new(RemoteProject {
            commit: Some("commit-bad".to_owned()),
            tree: Some(bad_remote_tree),
        });
        let service = SyncService::new(&mut application, &bad_remote, &state_directory, connection)
            .expect("create sync service");
        assert!(matches!(
            service.plan("project-test", SyncMode::PullOnly),
            Err(CoreError::Validation(_))
        ));
    }
}
