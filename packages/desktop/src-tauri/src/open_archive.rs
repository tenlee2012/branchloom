use std::collections::VecDeque;
use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager};

pub const OPEN_ARCHIVE_EVENT: &str = "blp-open-requested";
const INBOX_DIRECTORY_NAME: &str = "open-inbox";

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OpenArchiveRequest {
    pub path: String,
    pub display_name: String,
    pub staged: bool,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct OpenArchiveEventPayload {
    requests: Vec<OpenArchiveRequest>,
}

#[derive(Default)]
pub struct PendingOpenArchives {
    queue: Mutex<VecDeque<OpenArchiveRequest>>,
}

impl PendingOpenArchives {
    pub fn enqueue(&self, requests: Vec<OpenArchiveRequest>) -> Vec<OpenArchiveRequest> {
        let Ok(mut queue) = self.queue.lock() else {
            return Vec::new();
        };
        let mut added = Vec::new();
        for request in requests {
            if queue.iter().any(|existing| existing.path == request.path) {
                continue;
            }
            queue.push_back(request.clone());
            added.push(request);
        }
        added
    }

    pub fn take_all(&self) -> Vec<OpenArchiveRequest> {
        let Ok(mut queue) = self.queue.lock() else {
            return Vec::new();
        };
        queue.drain(..).collect()
    }
}

pub fn has_blp_extension(path: &Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case("blp"))
}

fn display_name_from_path(path: &Path) -> String {
    path.file_name()
        .and_then(|name| name.to_str())
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .unwrap_or("project.blp")
        .to_owned()
}

pub fn request_from_arg(raw: &str, base_dir: Option<&Path>) -> Option<OpenArchiveRequest> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.starts_with('-') {
        return None;
    }
    let path = if trimmed.starts_with("file://") {
        let url = tauri::Url::parse(trimmed).ok()?;
        url.to_file_path().ok()?
    } else {
        let candidate = PathBuf::from(trimmed);
        if candidate.is_absolute() {
            candidate
        } else {
            base_dir?.join(candidate)
        }
    };
    if !has_blp_extension(&path) || !path.is_file() {
        return None;
    }
    let canonical = fs::canonicalize(&path).unwrap_or(path);
    let path_str = canonical.to_str()?.to_owned();
    let display_name = display_name_from_path(&canonical);
    Some(OpenArchiveRequest {
        path: path_str,
        display_name,
        staged: false,
    })
}

pub fn extract_requests_from_os_args<I>(args: I, base_dir: Option<&Path>) -> Vec<OpenArchiveRequest>
where
    I: IntoIterator<Item = OsString>,
{
    let mut requests = Vec::new();
    for arg in args {
        if let Some(raw) = arg.to_str() {
            if let Some(request) = request_from_arg(raw, base_dir) {
                if !requests
                    .iter()
                    .any(|item: &OpenArchiveRequest| item.path == request.path)
                {
                    requests.push(request);
                }
            }
        }
    }
    requests
}

pub fn extract_requests_from_str_args<I, S>(
    args: I,
    base_dir: Option<&Path>,
) -> Vec<OpenArchiveRequest>
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    let mut requests = Vec::new();
    for arg in args {
        if let Some(request) = request_from_arg(arg.as_ref(), base_dir) {
            if !requests
                .iter()
                .any(|item: &OpenArchiveRequest| item.path == request.path)
            {
                requests.push(request);
            }
        }
    }
    requests
}

pub fn enqueue_and_notify(app: &AppHandle, requests: Vec<OpenArchiveRequest>) {
    if requests.is_empty() {
        return;
    }
    let state = app.state::<PendingOpenArchives>();
    let added = state.enqueue(requests);
    if !added.is_empty() {
        let _ = app.emit(
            OPEN_ARCHIVE_EVENT,
            OpenArchiveEventPayload { requests: added },
        );
    }
    focus_main_window(app);
}

pub fn focus_main_window(app: &AppHandle) {
    #[cfg(desktop)]
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.unminimize();
        let _ = window.show();
        let _ = window.set_focus();
    }
    #[cfg(not(desktop))]
    let _ = app;
}

#[cfg(any(target_os = "macos", target_os = "ios"))]
pub fn handle_opened_urls(app: &AppHandle, urls: Vec<tauri::Url>) {
    let mut requests = Vec::new();
    for url in urls {
        #[cfg(target_os = "macos")]
        {
            if let Ok(path) = url.to_file_path() {
                if has_blp_extension(&path) && path.is_file() {
                    let canonical = fs::canonicalize(&path).unwrap_or(path);
                    if let Some(path_str) = canonical.to_str() {
                        requests.push(OpenArchiveRequest {
                            path: path_str.to_owned(),
                            display_name: display_name_from_path(&canonical),
                            staged: false,
                        });
                    }
                }
            }
        }
        #[cfg(target_os = "ios")]
        {
            if let Some(request) = stage_ios_url(app, url) {
                requests.push(request);
            }
        }
    }
    enqueue_and_notify(app, requests);
}

#[cfg(target_os = "ios")]
fn stage_ios_url(app: &AppHandle, url: tauri::Url) -> Option<OpenArchiveRequest> {
    if url.scheme() != "file" {
        return None;
    }
    let display_name = url
        .path_segments()
        .and_then(|segments| segments.last())
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .unwrap_or("project.blp")
        .to_owned();
    if !Path::new(&display_name)
        .extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case("blp"))
    {
        return None;
    }
    let inbox = app.path().app_cache_dir().ok()?.join(INBOX_DIRECTORY_NAME);
    fs::create_dir_all(&inbox).ok()?;
    let target = inbox.join(format!("{}.blp", uuid::Uuid::new_v4()));
    let location = tauri_plugin_fs::FilePath::Url(url);
    let copied = crate::exchange_files::import(app, location, "blp", |staged_source| {
        fs::copy(staged_source, &target)
            .map(|_| ())
            .map_err(|error| error.to_string())
    });
    if copied.is_err() {
        let _ = fs::remove_file(&target);
        return None;
    }
    Some(OpenArchiveRequest {
        path: target.to_str()?.to_owned(),
        display_name,
        staged: true,
    })
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct StagedInboxMetadata {
    path: String,
    display_name: String,
}

pub fn drain_inbox_directory(cache_dir: &Path) -> Vec<OpenArchiveRequest> {
    let inbox = cache_dir.join(INBOX_DIRECTORY_NAME);
    let Ok(canonical_inbox) = fs::canonicalize(&inbox) else {
        return Vec::new();
    };
    let Ok(entries) = fs::read_dir(&canonical_inbox) else {
        return Vec::new();
    };
    let mut meta_files: Vec<PathBuf> = entries
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| path.extension().and_then(|ext| ext.to_str()) == Some("json"))
        .collect();
    meta_files.sort();

    let mut requests = Vec::new();
    for meta_path in meta_files {
        let Ok(raw) = fs::read_to_string(&meta_path) else {
            let _ = fs::remove_file(&meta_path);
            continue;
        };
        let _ = fs::remove_file(&meta_path);
        let Ok(meta) = serde_json::from_str::<StagedInboxMetadata>(&raw) else {
            continue;
        };
        let candidate = PathBuf::from(&meta.path);
        let Ok(canonical_target) = fs::canonicalize(&candidate) else {
            continue;
        };
        if !canonical_target.starts_with(&canonical_inbox)
            || !has_blp_extension(&canonical_target)
            || !canonical_target.is_file()
        {
            continue;
        }
        let Some(path_str) = canonical_target.to_str() else {
            continue;
        };
        let display_name = meta.display_name.trim();
        let display_name = if display_name.is_empty() {
            display_name_from_path(&canonical_target)
        } else {
            display_name.to_owned()
        };
        requests.push(OpenArchiveRequest {
            path: path_str.to_owned(),
            display_name,
            staged: true,
        });
    }
    requests
}

pub fn take_all_pending(app: &AppHandle) -> Vec<OpenArchiveRequest> {
    let state = app.state::<PendingOpenArchives>();
    let mut requests = state.take_all();
    if let Ok(cache_dir) = app.path().app_cache_dir() {
        for item in drain_inbox_directory(&cache_dir) {
            if !requests.iter().any(|existing| existing.path == item.path) {
                requests.push(item);
            }
        }
    }
    requests
}

pub fn cleanup_staged_path_in_cache(cache_dir: &Path, candidate: &Path) -> bool {
    let inbox = cache_dir.join(INBOX_DIRECTORY_NAME);
    let Ok(canonical_inbox) = fs::canonicalize(&inbox) else {
        return false;
    };
    let Ok(canonical_target) = fs::canonicalize(candidate) else {
        return false;
    };
    if !canonical_target.starts_with(&canonical_inbox) || !canonical_target.is_file() {
        return false;
    }
    fs::remove_file(&canonical_target).is_ok()
}

pub fn cleanup_staged_open_archive(app: &AppHandle, candidate: &Path) {
    if let Ok(cache_dir) = app.path().app_cache_dir() {
        let _ = cleanup_staged_path_in_cache(&cache_dir, candidate);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_valid_blp_args_including_uppercase_and_file_urls() {
        let dir = tempfile::tempdir().unwrap();
        let regular = dir.path().join("林氏 宗谱.blp");
        let upper = dir.path().join("backup.BLP");
        let ignored_txt = dir.path().join("notes.txt");
        let subdir = dir.path().join("folder.blp");
        fs::write(&regular, b"zip").unwrap();
        fs::write(&upper, b"zip").unwrap();
        fs::write(&ignored_txt, b"text").unwrap();
        fs::create_dir(&subdir).unwrap();

        let file_url = tauri::Url::from_file_path(&regular).unwrap().to_string();
        let args = vec![
            "--flag".to_owned(),
            ignored_txt.to_str().unwrap().to_owned(),
            subdir.to_str().unwrap().to_owned(),
            dir.path().join("missing.blp").to_str().unwrap().to_owned(),
            file_url,
            "backup.BLP".to_owned(),
            upper.to_str().unwrap().to_owned(),
        ];

        let extracted = extract_requests_from_str_args(args, Some(dir.path()));
        assert_eq!(extracted.len(), 2);
        assert_eq!(extracted[0].display_name, "林氏 宗谱.blp");
        assert!(!extracted[0].staged);
        assert_eq!(extracted[1].display_name, "backup.BLP");
        assert!(!extracted[1].staged);
    }

    #[test]
    fn pending_queue_deduplicates_and_drains_cleanly() {
        let pending = PendingOpenArchives::default();
        let req = OpenArchiveRequest {
            path: "/tmp/a.blp".to_owned(),
            display_name: "a.blp".to_owned(),
            staged: false,
        };
        assert_eq!(pending.enqueue(vec![req.clone(), req.clone()]).len(), 1);
        assert_eq!(pending.enqueue(vec![req.clone()]).len(), 0);
        let taken = pending.take_all();
        assert_eq!(taken, vec![req]);
        assert!(pending.take_all().is_empty());
    }

    #[test]
    fn drains_staged_inbox_safely_and_refuses_external_cleanup() {
        let cache = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        let inbox = cache.path().join(INBOX_DIRECTORY_NAME);
        fs::create_dir_all(&inbox).unwrap();

        let staged_blp = inbox.join("001.blp");
        let outside_blp = outside.path().join("external.blp");
        fs::write(&staged_blp, b"staged").unwrap();
        fs::write(&outside_blp, b"external").unwrap();

        fs::write(
            inbox.join("001.json"),
            serde_json::json!({
                "path": staged_blp.to_str().unwrap(),
                "displayName": "手机分享家谱.blp"
            })
            .to_string(),
        )
        .unwrap();
        // Attempt path traversal outside open-inbox: must be ignored.
        fs::write(
            inbox.join("002.json"),
            serde_json::json!({
                "path": outside_blp.to_str().unwrap(),
                "displayName": "escaped.blp"
            })
            .to_string(),
        )
        .unwrap();

        let drained = drain_inbox_directory(cache.path());
        assert_eq!(drained.len(), 1);
        assert_eq!(drained[0].display_name, "手机分享家谱.blp");
        assert!(drained[0].staged);
        // Second drain is empty because metadata markers were consumed.
        assert!(drain_inbox_directory(cache.path()).is_empty());

        // Cleanup removes staged copy inside open-inbox, never deletes external user files.
        assert!(!cleanup_staged_path_in_cache(cache.path(), &outside_blp));
        assert!(outside_blp.exists());
        assert!(cleanup_staged_path_in_cache(cache.path(), &staged_blp));
        assert!(!staged_blp.exists());
    }
}
