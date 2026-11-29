use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use unicode_normalization::UnicodeNormalization;

use crate::core::error::{CoreError, CoreResult};

pub const MIN_RELATION_TYPE_SORT_ORDER: i32 = -10_000;
pub const MAX_RELATION_TYPE_SORT_ORDER: i32 = 10_000;
pub const MAX_RELATION_TYPE_NAME_CHARS: usize = 64;
pub const MAX_RELATION_TYPE_ROLE_CHARS: usize = 32;
pub const MAX_RELATION_TYPE_DESCRIPTION_CHARS: usize = 500;
pub const MAX_RELATIONSHIP_TRADITION_CHARS: usize = 120;

pub const BUILTIN_PRESET_KEYS: &[&str] = &["general-clan", "myth-literature"];

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[serde(rename_all = "camelCase")]
pub enum RelationTopology {
    Parent,
    Partner,
    Association,
}

impl RelationTopology {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Parent => "parent",
            Self::Partner => "partner",
            Self::Association => "association",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "parent" => Some(Self::Parent),
            "partner" => Some(Self::Partner),
            "association" => Some(Self::Association),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[serde(rename_all = "camelCase")]
pub enum RelationDirection {
    Directed,
    Symmetric,
}

impl RelationDirection {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Directed => "directed",
            Self::Symmetric => "symmetric",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "directed" => Some(Self::Directed),
            "symmetric" => Some(Self::Symmetric),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[serde(rename_all = "snake_case")]
pub enum RelationLineStyle {
    Solid,
    LongDashed,
    ShortDashed,
    Dotted,
    DashDot,
}

impl RelationLineStyle {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Solid => "solid",
            Self::LongDashed => "long_dashed",
            Self::ShortDashed => "short_dashed",
            Self::Dotted => "dotted",
            Self::DashDot => "dash_dot",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "solid" => Some(Self::Solid),
            "long_dashed" => Some(Self::LongDashed),
            "short_dashed" => Some(Self::ShortDashed),
            "dotted" => Some(Self::Dotted),
            "dash_dot" => Some(Self::DashDot),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[serde(rename_all = "camelCase")]
pub enum RelationColorToken {
    Neutral,
    Blue,
    Green,
    Amber,
    Red,
    Purple,
    Teal,
}

impl RelationColorToken {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Neutral => "neutral",
            Self::Blue => "blue",
            Self::Green => "green",
            Self::Amber => "amber",
            Self::Red => "red",
            Self::Purple => "purple",
            Self::Teal => "teal",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "neutral" => Some(Self::Neutral),
            "blue" => Some(Self::Blue),
            "green" => Some(Self::Green),
            "amber" => Some(Self::Amber),
            "red" => Some(Self::Red),
            "purple" => Some(Self::Purple),
            "teal" => Some(Self::Teal),
            _ => None,
        }
    }
}

#[derive(
    Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq, Eq, PartialOrd, Ord, Hash,
)]
#[serde(rename_all = "camelCase")]
pub enum RelationshipCertainty {
    #[default]
    Confirmed,
    Disputed,
    Legendary,
}

impl RelationshipCertainty {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Confirmed => "confirmed",
            Self::Disputed => "disputed",
            Self::Legendary => "legendary",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "confirmed" => Some(Self::Confirmed),
            "disputed" => Some(Self::Disputed),
            "legendary" => Some(Self::Legendary),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct RelationType {
    #[serde(default)]
    pub id: String,
    pub project_id: String,
    pub topology: RelationTopology,
    pub name: String,
    pub direction: RelationDirection,
    #[serde(default)]
    pub from_role: String,
    #[serde(default)]
    pub to_role: String,
    pub line_style: RelationLineStyle,
    pub color_token: RelationColorToken,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub sort_order: i32,
    #[serde(default)]
    pub created_at: String,
    #[serde(default)]
    pub updated_at: String,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct RelationTypeUsage {
    pub relationships: usize,
    pub publication_plans: usize,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct PresetImportResult {
    pub created: Vec<RelationType>,
    pub skipped_names: Vec<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RelationTypePresetItem {
    pub topology: RelationTopology,
    pub name: &'static str,
    pub direction: RelationDirection,
    pub from_role: &'static str,
    pub to_role: &'static str,
    pub line_style: RelationLineStyle,
    pub color_token: RelationColorToken,
    pub description: &'static str,
    pub sort_order: i32,
}

const GENERAL_CLAN_PRESET: &[RelationTypePresetItem] = &[
    RelationTypePresetItem {
        topology: RelationTopology::Parent,
        name: "兼祧",
        direction: RelationDirection::Directed,
        from_role: "兼祧父/母",
        to_role: "兼祧子/女",
        line_style: RelationLineStyle::LongDashed,
        color_token: RelationColorToken::Blue,
        description: "一子兼承两房香火的宗祧继承关系",
        sort_order: 10,
    },
    RelationTypePresetItem {
        topology: RelationTopology::Parent,
        name: "过继",
        direction: RelationDirection::Directed,
        from_role: "嗣父/母",
        to_role: "嗣子/女",
        line_style: RelationLineStyle::ShortDashed,
        color_token: RelationColorToken::Teal,
        description: "宗族内部立嗣过继关系",
        sort_order: 20,
    },
    RelationTypePresetItem {
        topology: RelationTopology::Association,
        name: "师徒",
        direction: RelationDirection::Directed,
        from_role: "师父",
        to_role: "徒弟",
        line_style: RelationLineStyle::DashDot,
        color_token: RelationColorToken::Amber,
        description: "传道授业或技艺师承关系",
        sort_order: 30,
    },
    RelationTypePresetItem {
        topology: RelationTopology::Association,
        name: "结拜",
        direction: RelationDirection::Symmetric,
        from_role: "",
        to_role: "",
        line_style: RelationLineStyle::LongDashed,
        color_token: RelationColorToken::Green,
        description: "金兰结义或异姓结拜关系",
        sort_order: 40,
    },
    RelationTypePresetItem {
        topology: RelationTopology::Association,
        name: "东家与门客",
        direction: RelationDirection::Directed,
        from_role: "东家",
        to_role: "门客",
        line_style: RelationLineStyle::Dotted,
        color_token: RelationColorToken::Purple,
        description: "雇佣、幕府或依附资助关系",
        sort_order: 50,
    },
    RelationTypePresetItem {
        topology: RelationTopology::Association,
        name: "世交",
        direction: RelationDirection::Symmetric,
        from_role: "",
        to_role: "",
        line_style: RelationLineStyle::ShortDashed,
        color_token: RelationColorToken::Neutral,
        description: "世代通好或家族联谊关系",
        sort_order: 60,
    },
];

const MYTH_LITERATURE_PRESET: &[RelationTypePresetItem] = &[
    RelationTypePresetItem {
        topology: RelationTopology::Parent,
        name: "二次孕育",
        direction: RelationDirection::Directed,
        from_role: "孕育者",
        to_role: "受孕育者",
        line_style: RelationLineStyle::LongDashed,
        color_token: RelationColorToken::Purple,
        description: "神话或文学中的二次孕育、再生或特殊化生亲缘",
        sort_order: 10,
    },
    RelationTypePresetItem {
        topology: RelationTopology::Association,
        name: "师徒",
        direction: RelationDirection::Directed,
        from_role: "师父",
        to_role: "徒弟",
        line_style: RelationLineStyle::DashDot,
        color_token: RelationColorToken::Amber,
        description: "传道授业或引导关系",
        sort_order: 20,
    },
    RelationTypePresetItem {
        topology: RelationTopology::Association,
        name: "神祇与信徒",
        direction: RelationDirection::Directed,
        from_role: "神祇",
        to_role: "信徒",
        line_style: RelationLineStyle::LongDashed,
        color_token: RelationColorToken::Blue,
        description: "崇拜、祭祀或信仰追随关系",
        sort_order: 30,
    },
    RelationTypePresetItem {
        topology: RelationTopology::Association,
        name: "随从",
        direction: RelationDirection::Directed,
        from_role: "主君",
        to_role: "随从",
        line_style: RelationLineStyle::Dotted,
        color_token: RelationColorToken::Teal,
        description: "侍从、伴随者或同行随从关系",
        sort_order: 40,
    },
    RelationTypePresetItem {
        topology: RelationTopology::Association,
        name: "宿敌",
        direction: RelationDirection::Symmetric,
        from_role: "",
        to_role: "",
        line_style: RelationLineStyle::ShortDashed,
        color_token: RelationColorToken::Red,
        description: "长期对抗、仇敌或冲突关系",
        sort_order: 50,
    },
    RelationTypePresetItem {
        topology: RelationTopology::Association,
        name: "化身",
        direction: RelationDirection::Directed,
        from_role: "本体",
        to_role: "化身",
        line_style: RelationLineStyle::Solid,
        color_token: RelationColorToken::Purple,
        description: "化身、转世或同源异名显现关系",
        sort_order: 60,
    },
];

pub fn relation_type_preset_keys() -> &'static [&'static str] {
    BUILTIN_PRESET_KEYS
}

pub fn builtin_relation_type_preset(
    preset_key: &str,
) -> CoreResult<&'static [RelationTypePresetItem]> {
    match preset_key {
        "general-clan" => Ok(GENERAL_CLAN_PRESET),
        "myth-literature" => Ok(MYTH_LITERATURE_PRESET),
        _ => Err(CoreError::Validation(format!(
            "unsupported relation type preset: {preset_key}; supported presets: {}",
            BUILTIN_PRESET_KEYS.join(", ")
        ))),
    }
}

/// Normalizes a `RelationType` name for uniqueness comparison within `(project, topology)`:
/// NFC normalization, whitespace removal, and Unicode lowercase folding.
pub fn normalize_relation_type_name(name: &str) -> String {
    name.nfc()
        .filter(|character| !character.is_whitespace())
        .flat_map(char::to_lowercase)
        .collect()
}

/// Validates and trims `RelationType` fields according to spec §3.1.
pub fn normalize_and_validate_relation_type(relation_type: &mut RelationType) -> CoreResult<()> {
    relation_type.name = relation_type.name.trim().to_owned();
    let name_chars = relation_type.name.chars().count();
    if name_chars == 0 || name_chars > MAX_RELATION_TYPE_NAME_CHARS {
        return Err(CoreError::Validation(format!(
            "relationType.name must be 1 to {MAX_RELATION_TYPE_NAME_CHARS} characters after trimming"
        )));
    }

    match (relation_type.topology, relation_type.direction) {
        (RelationTopology::Parent, RelationDirection::Symmetric) => {
            return Err(CoreError::Validation(
                "relationType.direction must be directed when topology is parent".to_owned(),
            ));
        }
        (RelationTopology::Partner, RelationDirection::Directed) => {
            return Err(CoreError::Validation(
                "relationType.direction must be symmetric when topology is partner".to_owned(),
            ));
        }
        _ => {}
    }

    relation_type.from_role = relation_type.from_role.trim().to_owned();
    relation_type.to_role = relation_type.to_role.trim().to_owned();
    let from_chars = relation_type.from_role.chars().count();
    let to_chars = relation_type.to_role.chars().count();
    match relation_type.direction {
        RelationDirection::Directed => {
            if from_chars == 0 || from_chars > MAX_RELATION_TYPE_ROLE_CHARS {
                return Err(CoreError::Validation(format!(
                    "relationType.fromRole must be 1 to {MAX_RELATION_TYPE_ROLE_CHARS} characters when direction is directed"
                )));
            }
            if to_chars == 0 || to_chars > MAX_RELATION_TYPE_ROLE_CHARS {
                return Err(CoreError::Validation(format!(
                    "relationType.toRole must be 1 to {MAX_RELATION_TYPE_ROLE_CHARS} characters when direction is directed"
                )));
            }
        }
        RelationDirection::Symmetric => {
            if from_chars > MAX_RELATION_TYPE_ROLE_CHARS {
                return Err(CoreError::Validation(format!(
                    "relationType.fromRole must be at most {MAX_RELATION_TYPE_ROLE_CHARS} characters"
                )));
            }
            if to_chars > MAX_RELATION_TYPE_ROLE_CHARS {
                return Err(CoreError::Validation(format!(
                    "relationType.toRole must be at most {MAX_RELATION_TYPE_ROLE_CHARS} characters"
                )));
            }
        }
    }

    if relation_type.description.chars().count() > MAX_RELATION_TYPE_DESCRIPTION_CHARS {
        return Err(CoreError::Validation(format!(
            "relationType.description must be at most {MAX_RELATION_TYPE_DESCRIPTION_CHARS} characters"
        )));
    }

    if !(MIN_RELATION_TYPE_SORT_ORDER..=MAX_RELATION_TYPE_SORT_ORDER)
        .contains(&relation_type.sort_order)
    {
        return Err(CoreError::Validation(format!(
            "relationType.sortOrder must be between {MIN_RELATION_TYPE_SORT_ORDER} and {MAX_RELATION_TYPE_SORT_ORDER}"
        )));
    }

    Ok(())
}

pub fn sort_relation_types(items: &mut [RelationType]) {
    items.sort_by(|left, right| {
        left.sort_order
            .cmp(&right.sort_order)
            .then_with(|| left.name.cmp(&right.name))
            .then_with(|| left.id.cmp(&right.id))
    });
}

pub fn is_relationship_symmetric(category: &str, relation_type: Option<&RelationType>) -> bool {
    category == "partner"
        || (category == "association"
            && relation_type.is_some_and(|rt| rt.direction == RelationDirection::Symmetric))
}

pub fn normalize_relationship_endpoints(
    relationship: &mut Value,
    relation_type: Option<&RelationType>,
) -> CoreResult<()> {
    let category = relationship
        .get("category")
        .and_then(Value::as_str)
        .ok_or_else(|| {
            CoreError::Validation("relationship.category must be a string".to_owned())
        })?;
    if !is_relationship_symmetric(category, relation_type) {
        return Ok(());
    }
    let from = relationship
        .get("fromPersonId")
        .and_then(Value::as_str)
        .ok_or_else(|| {
            CoreError::Validation("relationship.fromPersonId must be a string".to_owned())
        })?
        .to_owned();
    let to = relationship
        .get("toPersonId")
        .and_then(Value::as_str)
        .ok_or_else(|| {
            CoreError::Validation("relationship.toPersonId must be a string".to_owned())
        })?
        .to_owned();
    if from > to {
        let object = relationship
            .as_object_mut()
            .ok_or_else(|| CoreError::Validation("relationship must be an object".to_owned()))?;
        object.insert("fromPersonId".to_owned(), json!(to));
        object.insert("toPersonId".to_owned(), json!(from));
    }
    Ok(())
}

/// Canonical 5-tuple uniqueness key `(category, type, relationTypeId?, fromPersonId, toPersonId)`
/// with symmetric endpoint normalization.
pub fn relationship_identity_key(
    relationship: &Value,
    relation_type: Option<&RelationType>,
) -> CoreResult<(String, String, Option<String>, String, String)> {
    let category = relationship
        .get("category")
        .and_then(Value::as_str)
        .ok_or_else(|| {
            CoreError::Validation("relationship.category must be a string".to_owned())
        })?;
    let kind = relationship
        .get("type")
        .and_then(Value::as_str)
        .ok_or_else(|| CoreError::Validation("relationship.type must be a string".to_owned()))?;
    let relation_type_id = relationship
        .get("relationTypeId")
        .and_then(Value::as_str)
        .map(str::to_owned);
    let mut from = relationship
        .get("fromPersonId")
        .and_then(Value::as_str)
        .ok_or_else(|| {
            CoreError::Validation("relationship.fromPersonId must be a string".to_owned())
        })?;
    let mut to = relationship
        .get("toPersonId")
        .and_then(Value::as_str)
        .ok_or_else(|| {
            CoreError::Validation("relationship.toPersonId must be a string".to_owned())
        })?;
    if is_relationship_symmetric(category, relation_type) && from > to {
        std::mem::swap(&mut from, &mut to);
    }
    Ok((
        category.to_owned(),
        kind.to_owned(),
        relation_type_id,
        from.to_owned(),
        to.to_owned(),
    ))
}

/// Checks whether a `PublicationPlan` JSON value references `relation_type_id` in either
/// `scope.customRelationTypeIds` or `chart.associationLineTypeIds`.
pub fn publication_plan_references_relation_type(plan: &Value, relation_type_id: &str) -> bool {
    let in_scope = plan
        .get("scope")
        .and_then(|scope| scope.get("customRelationTypeIds"))
        .and_then(Value::as_array)
        .is_some_and(|ids| ids.iter().any(|id| id.as_str() == Some(relation_type_id)));
    let in_chart = plan
        .get("chart")
        .and_then(|chart| chart.get("associationLineTypeIds"))
        .and_then(Value::as_array)
        .is_some_and(|ids| ids.iter().any(|id| id.as_str() == Some(relation_type_id)));
    in_scope || in_chart
}

pub fn is_custom_or_association_relationship(relationship: &Value) -> bool {
    relationship.get("category").and_then(Value::as_str) == Some("association")
        || relationship.get("type").and_then(Value::as_str) == Some("custom")
}
