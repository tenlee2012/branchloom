use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::core::error::{CoreError, CoreResult};

pub const GRAPH_THEME_IDS: &[&str] = &["atelier", "studio", "obsidian"];
pub const GRAPH_EDGE_ROUTINGS: &[&str] = &["auto", "orthogonal", "bezier"];

#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectDisplayStyle {
    pub theme: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub edge_routing: Option<String>,
}

impl ProjectDisplayStyle {
    pub fn validate(&self) -> CoreResult<()> {
        if !GRAPH_THEME_IDS.contains(&self.theme.as_str()) {
            return Err(CoreError::Validation(format!(
                "invalid project displayStyle.theme: {}",
                self.theme
            )));
        }
        if let Some(edge_routing) = self.edge_routing.as_deref() {
            if !GRAPH_EDGE_ROUTINGS.contains(&edge_routing) {
                return Err(CoreError::Validation(format!(
                    "invalid project displayStyle.edgeRouting: {edge_routing}"
                )));
            }
        }
        Ok(())
    }
}

pub fn validate_display_style(value: Option<&Value>) -> CoreResult<()> {
    let Some(value) = value else {
        return Ok(());
    };
    if value.is_null() {
        return Ok(());
    }
    let Some(object) = value.as_object() else {
        return Err(CoreError::Validation(
            "project displayStyle must be an object".to_owned(),
        ));
    };
    for key in object.keys() {
        if !matches!(key.as_str(), "theme" | "edgeRouting") {
            return Err(CoreError::Validation(format!(
                "unsupported project displayStyle field: {key}"
            )));
        }
    }
    let style: ProjectDisplayStyle = serde_json::from_value(value.clone())
        .map_err(|error| CoreError::Validation(format!("invalid project displayStyle: {error}")))?;
    style.validate()
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NewProject {
    pub name: String,
    #[serde(default)]
    pub description: String,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectPatch {
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub display_style: Option<ProjectDisplayStyle>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectRecord {
    pub id: String,
    pub name: String,
    pub description: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cover_url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub default_person_id: Option<String>,
    pub created_at: String,
    pub updated_at: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_backup_at: Option<String>,
    pub backup_schedule: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub publication_plans: Vec<serde_json::Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub display_style: Option<ProjectDisplayStyle>,
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn validates_optional_project_display_style() {
        validate_display_style(None).expect("omitted displayStyle");
        validate_display_style(Some(&Value::Null)).expect("null displayStyle");
        for theme in GRAPH_THEME_IDS {
            validate_display_style(Some(&json!({ "theme": theme }))).expect("valid theme");
            for routing in GRAPH_EDGE_ROUTINGS {
                validate_display_style(Some(&json!({
                    "theme": theme,
                    "edgeRouting": routing,
                })))
                .expect("valid theme and edgeRouting");
            }
        }
    }

    #[test]
    fn rejects_invalid_project_display_style_values() {
        for invalid in [
            json!("obsidian"),
            json!([]),
            json!({}),
            json!({ "theme": "unknown" }),
            json!({ "theme": "atelier", "edgeRouting": "curved" }),
            json!({ "theme": 123 }),
            json!({ "theme": "studio", "edgeRouting": 42 }),
            json!({ "theme": "obsidian", "extra": true }),
        ] {
            assert!(matches!(
                validate_display_style(Some(&invalid)),
                Err(CoreError::Validation(_))
            ));
        }
    }
}
