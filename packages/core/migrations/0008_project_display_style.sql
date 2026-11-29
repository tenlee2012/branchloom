-- Project display style lives in the project's canonical JSON so snapshots and field-wise sync preserve it.
-- Raise the schema version to prevent older clients from dropping the new project field.
INSERT OR IGNORE INTO branchloom_metadata(key, value) VALUES ('project_display_style_format', '1');
PRAGMA user_version = 8;
