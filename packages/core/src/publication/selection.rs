use std::collections::{BTreeMap, BTreeSet, VecDeque};

use serde::Serialize;
use serde_json::Value;

use super::plan::{invalid, AssociationMode, PublicationPlan, ScopeMode};
use crate::{core::error::CoreResult, project_format::ProjectData};

pub fn string<'a>(value: &'a Value, key: &str) -> &'a str {
    value.get(key).and_then(Value::as_str).unwrap_or("")
}

pub fn records<'a>(data: &'a ProjectData, collection: &str) -> &'a [Value] {
    data.collections
        .get(collection)
        .map(Vec::as_slice)
        .unwrap_or_default()
}

pub fn name(person: &Value) -> String {
    let names = person.get("names").and_then(Value::as_array);
    names
        .and_then(|names| {
            names
                .iter()
                .find(|v| v["primary"] == true)
                .or_else(|| names.first())
        })
        .map(|v| string(v, "value"))
        .filter(|s| !s.is_empty())
        .unwrap_or("未命名人物")
        .to_owned()
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RelationTypeInfo {
    pub id: String,
    pub topology: String,
    pub name: String,
    pub direction: String,
    pub from_role: String,
    pub to_role: String,
    pub line_style: String,
    pub color_token: String,
    pub sort_order: i32,
}

pub fn load_relation_types(data: &ProjectData) -> BTreeMap<String, RelationTypeInfo> {
    records(data, "relationTypes")
        .iter()
        .map(|v| {
            let id = string(v, "id").to_owned();
            let info = RelationTypeInfo {
                id: id.clone(),
                topology: string(v, "topology").to_owned(),
                name: string(v, "name").to_owned(),
                direction: string(v, "direction").to_owned(),
                from_role: string(v, "fromRole").to_owned(),
                to_role: string(v, "toRole").to_owned(),
                line_style: string(v, "lineStyle").to_owned(),
                color_token: string(v, "colorToken").to_owned(),
                sort_order: v.get("sortOrder").and_then(Value::as_i64).unwrap_or(0) as i32,
            };
            (id, info)
        })
        .collect()
}

pub fn builtin_relation_label(kind: &str) -> &'static str {
    match kind {
        "biological" => "生育",
        "adoptive" => "收养",
        "step" => "继亲",
        "guardian" => "监护",
        "engaged" => "订婚",
        "married" => "婚姻",
        "partner" => "伴侣",
        "separated" => "分居",
        "divorced" => "离异",
        _ => "关系未明",
    }
}

pub fn certainty_tradition_annotation(value: &Value) -> String {
    let cert = match string(value, "certainty") {
        "disputed" => Some("存疑"),
        "legendary" => Some("异说"),
        _ => None,
    };
    let trad = string(value, "tradition").trim();
    let trad = if trad.is_empty() { None } else { Some(trad) };
    match (cert, trad) {
        (Some(c), Some(t)) => format!("〔{c}：{t}〕"),
        (Some(c), None) => format!("〔{c}〕"),
        (None, Some(t)) => format!("〔{t}〕"),
        (None, None) => String::new(),
    }
}

pub fn relation_label(
    value: &Value,
    outgoing: bool,
    relation_types: &BTreeMap<String, RelationTypeInfo>,
) -> String {
    let base = if string(value, "type") == "custom" {
        if let Some(rt) = relation_types.get(string(value, "relationTypeId")) {
            if rt.direction == "directed" {
                let role = if outgoing { &rt.to_role } else { &rt.from_role };
                if !role.is_empty() {
                    format!("{role}（{}）", rt.name)
                } else {
                    rt.name.clone()
                }
            } else {
                rt.name.clone()
            }
        } else {
            "自定义关系".into()
        }
    } else {
        builtin_relation_label(string(value, "type")).into()
    };
    let note = certainty_tradition_annotation(value);
    if note.is_empty() {
        base
    } else {
        format!("{base}{note}")
    }
}

pub fn relation_edge_label(
    value: &Value,
    relation_types: &BTreeMap<String, RelationTypeInfo>,
) -> String {
    if string(value, "type") == "custom" {
        relation_types
            .get(string(value, "relationTypeId"))
            .map(|rt| rt.name.clone())
            .unwrap_or_else(|| "自定义关系".into())
    } else {
        builtin_relation_label(string(value, "type")).into()
    }
}

pub fn relationship_matches_plan(r: &Value, plan: &PublicationPlan) -> bool {
    let category = string(r, "category");
    let r_type = string(r, "type");
    let custom_filter = &plan.scope.custom_relation_type_ids;
    match category {
        "parent" => {
            if !plan.scope.parent_types.iter().any(|t| t == r_type) {
                return false;
            }
            if r_type == "custom" && !custom_filter.is_empty() {
                let rt_id = string(r, "relationTypeId");
                return custom_filter.iter().any(|id| id == rt_id);
            }
            true
        }
        "partner" => {
            if r_type == "custom" && !custom_filter.is_empty() {
                let rt_id = string(r, "relationTypeId");
                return custom_filter.iter().any(|id| id == rt_id);
            }
            true
        }
        "association" => {
            if plan.scope.association_mode == AssociationMode::None {
                return false;
            }
            if !custom_filter.is_empty() {
                let rt_id = string(r, "relationTypeId");
                return custom_filter.iter().any(|id| id == rt_id);
            }
            true
        }
        _ => false,
    }
}

pub fn relation_sort_key<'a>(
    r: &'a Value,
    person_id: &str,
    entries: &BTreeMap<&str, &Entry>,
    relation_types: &BTreeMap<String, RelationTypeInfo>,
) -> (u8, i32, String, usize, &'a str) {
    let a = string(r, "fromPersonId");
    let b = string(r, "toPersonId");
    let outgoing = a == person_id;
    let other = if outgoing { b } else { a };
    let category_rank = match string(r, "category") {
        "parent" => 0,
        "partner" => 1,
        "association" => 2,
        _ => 3,
    };
    let sort_order = if string(r, "type") == "custom" {
        relation_types
            .get(string(r, "relationTypeId"))
            .map(|rt| rt.sort_order)
            .unwrap_or(0)
    } else {
        0
    };
    let label = relation_label(r, outgoing, relation_types);
    let other_number = entries.get(other).map(|e| e.number).unwrap_or(usize::MAX);
    (
        category_rank,
        sort_order,
        label,
        other_number,
        string(r, "id"),
    )
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Entry {
    pub id: String,
    pub name: String,
    pub number: usize,
    pub generation: Option<i32>,
    pub branch: usize,
    pub page: Option<usize>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Issue {
    pub code: String,
    pub message: String,
    pub target_id: String,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Exclusion {
    pub id: String,
    pub reason: String,
}

pub struct Selection {
    pub entries: Vec<Entry>,
    pub excluded: Vec<Exclusion>,
    pub issues: Vec<Issue>,
    pub relationships: Vec<Value>,
    pub relation_types: BTreeMap<String, RelationTypeInfo>,
    pub branches: usize,
    pub association_branch: Option<usize>,
}

pub fn select(data: &ProjectData, plan: &PublicationPlan) -> CoreResult<Selection> {
    let people: BTreeMap<_, _> = records(data, "people")
        .iter()
        .map(|p| (string(p, "id").to_owned(), p))
        .collect();
    for id in plan.scope.roots.iter().chain(&plan.scope.exclude) {
        if !people.contains_key(id) {
            return Err(invalid(format!("方案中的人物已不存在，请重新选择：{id}")));
        }
    }
    let relation_types = load_relation_types(data);
    for id in plan
        .scope
        .custom_relation_type_ids
        .iter()
        .chain(&plan.chart.association_line_type_ids)
    {
        if !relation_types.contains_key(id) {
            return Err(invalid(format!(
                "方案中的自定义关系类型已不存在，请调整编印方案：{id}"
            )));
        }
    }
    let relationships: Vec<_> = records(data, "relationships")
        .iter()
        .filter(|r| relationship_matches_plan(r, plan))
        .collect();
    let mut parents: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut children: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut partners: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut associations: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for r in &relationships {
        let a = string(r, "fromPersonId").to_owned();
        let b = string(r, "toPersonId").to_owned();
        if !people.contains_key(&a) || !people.contains_key(&b) {
            return Err(invalid("关系引用了不存在的人物，请先检查资料"));
        }
        match string(r, "category") {
            "parent" => {
                children.entry(a.clone()).or_default().push(b.clone());
                parents.entry(b).or_default().push(a);
            }
            "partner" => {
                partners.entry(a.clone()).or_default().push(b.clone());
                partners.entry(b).or_default().push(a);
            }
            "association" => {
                associations.entry(a.clone()).or_default().push(b.clone());
                if a != b {
                    associations.entry(b).or_default().push(a);
                }
            }
            _ => {}
        }
    }
    let mut selected = BTreeSet::new();
    let mut queue = VecDeque::new();
    if plan.scope.mode == ScopeMode::All {
        selected.extend(people.keys().cloned());
    } else {
        for id in &plan.scope.roots {
            if selected.insert(id.clone()) {
                queue.push_back((id.clone(), 1usize));
            }
        }
        let edges = if plan.scope.mode == ScopeMode::Ancestors {
            &parents
        } else {
            &children
        };
        while let Some((id, depth)) = queue.pop_front() {
            if plan.scope.generations.is_some_and(|max| depth >= max) {
                continue;
            }
            for next in edges.get(&id).into_iter().flatten() {
                if selected.insert(next.clone()) {
                    queue.push_back((next.clone(), depth + 1));
                }
            }
        }
        if plan.scope.partners {
            let direct: Vec<_> = selected
                .iter()
                .flat_map(|id| partners.get(id).into_iter().flatten())
                .cloned()
                .collect();
            selected.extend(direct);
        }
        if plan.scope.association_mode == AssociationMode::OneHop {
            let one_hop: Vec<_> = selected
                .iter()
                .flat_map(|id| associations.get(id).into_iter().flatten())
                .cloned()
                .collect();
            selected.extend(one_hop);
        }
    }
    for id in &plan.scope.exclude {
        selected.remove(id);
    }
    if selected.is_empty() {
        return Err(invalid("所选范围没有人物，请调整范围或排除名单"));
    }
    let mut relationships: Vec<Value> = relationships
        .into_iter()
        .filter(|r| {
            selected.contains(string(r, "fromPersonId"))
                && selected.contains(string(r, "toPersonId"))
        })
        .cloned()
        .collect();
    relationships.sort_by(|a, b| string(a, "id").cmp(string(b, "id")));

    // Branch isolation: partition kin branches strictly from parent & partner edges.
    let mut kin_adjacent: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut assoc_adjacent: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for r in &relationships {
        let a = string(r, "fromPersonId").to_owned();
        let b = string(r, "toPersonId").to_owned();
        match string(r, "category") {
            "parent" | "partner" => {
                kin_adjacent.entry(a.clone()).or_default().push(b.clone());
                kin_adjacent.entry(b).or_default().push(a);
            }
            "association" => {
                assoc_adjacent.entry(a.clone()).or_default().push(b.clone());
                if a != b {
                    assoc_adjacent.entry(b).or_default().push(a);
                }
            }
            _ => {}
        }
    }
    let assoc_only: BTreeSet<String> = selected
        .iter()
        .filter(|id| !kin_adjacent.contains_key(*id) && assoc_adjacent.contains_key(*id))
        .cloned()
        .collect();

    let mut branches = 0usize;
    let mut branch = BTreeMap::new();
    for id in &selected {
        if assoc_only.contains(id) || branch.contains_key(id) {
            continue;
        }
        branches += 1;
        branch.insert(id.clone(), branches);
        let mut pending = VecDeque::from([id.clone()]);
        while let Some(current) = pending.pop_front() {
            for next in kin_adjacent.get(&current).into_iter().flatten() {
                if !branch.contains_key(next) {
                    branch.insert(next.clone(), branches);
                    pending.push_back(next.clone());
                }
            }
        }
    }
    let mut association_branch: Option<usize> = None;
    for id in &assoc_only {
        let linked_kin_branches: BTreeSet<usize> = assoc_adjacent
            .get(id)
            .into_iter()
            .flatten()
            .filter_map(|neighbor| {
                if assoc_only.contains(neighbor) {
                    None
                } else {
                    branch.get(neighbor).copied()
                }
            })
            .collect();
        if linked_kin_branches.len() == 1 {
            if let Some(&target_branch) = linked_kin_branches.iter().next() {
                branch.insert(id.clone(), target_branch);
            }
        } else {
            let section = *association_branch.get_or_insert_with(|| {
                branches += 1;
                branches
            });
            branch.insert(id.clone(), section);
        }
    }

    // Determine relative generations strictly from parent edges (including custom parent types).
    let mut constraints: BTreeMap<String, Vec<(String, i32)>> = BTreeMap::new();
    for r in &relationships {
        if string(r, "category") != "parent" {
            continue;
        }
        let a = string(r, "fromPersonId").to_owned();
        let b = string(r, "toPersonId").to_owned();
        constraints
            .entry(a.clone())
            .or_default()
            .push((b.clone(), 1));
        constraints.entry(b).or_default().push((a, -1));
    }
    let mut levels: BTreeMap<String, i32> = BTreeMap::new();
    let mut unreliable = BTreeSet::new();
    let mut issues = Vec::new();
    for seed in plan.scope.roots.iter().chain(selected.iter()) {
        if !selected.contains(seed) || levels.contains_key(seed) {
            continue;
        }
        let mut members = vec![seed.clone()];
        levels.insert(seed.clone(), 0);
        let mut pending = VecDeque::from([seed.clone()]);
        let mut conflict = false;
        while let Some(id) = pending.pop_front() {
            let current = levels[&id];
            for (next, delta) in constraints.get(&id).into_iter().flatten() {
                let expected = current + delta;
                if let Some(existing) = levels.get(next) {
                    conflict |= *existing != expected;
                } else {
                    levels.insert(next.clone(), expected);
                    members.push(next.clone());
                    pending.push_back(next.clone());
                }
            }
        }
        let offset = if plan.scope.roots.contains(seed) {
            plan.scope.start_generation
        } else {
            plan.scope.start_generation - members.iter().map(|id| levels[id]).min().unwrap_or(0)
        };
        for id in &members {
            *levels.get_mut(id).expect("visited member") += offset;
        }
        if conflict {
            unreliable.extend(members);
            issues.push(Issue {
                code: "generation-conflict".into(),
                message: "世代存在冲突、自关系或环，相关人物标为世代未定，保留全部关系供校对"
                    .into(),
                target_id: seed.clone(),
            });
        } else if members.len() == 1
            && !plan.scope.roots.contains(seed)
            && !constraints.contains_key(seed)
        {
            unreliable.insert(seed.clone());
            if assoc_only.contains(seed) {
                issues.push(Issue {
                    code: "association-no-generation".into(),
                    message: "仅通过关联关系收录，不参与世代推导，标为世代未定".into(),
                    target_id: seed.clone(),
                });
            } else {
                issues.push(Issue {
                    code: "generation-unknown".into(),
                    message: "没有可推导世代的亲子关系，标为世代未定；伴侣关系不作为同世依据"
                        .into(),
                    target_id: seed.clone(),
                });
            }
        }
    }
    let mut entries: Vec<_> = selected
        .iter()
        .map(|id| Entry {
            id: id.clone(),
            name: name(people[id]),
            number: 0,
            generation: if unreliable.contains(id) {
                None
            } else {
                levels.get(id).copied()
            },
            branch: branch[id],
            page: None,
        })
        .collect();
    entries.sort_by(|a, b| {
        (
            a.branch,
            a.generation.is_none(),
            a.generation,
            &a.name,
            &a.id,
        )
            .cmp(&(
                b.branch,
                b.generation.is_none(),
                b.generation,
                &b.name,
                &b.id,
            ))
    });
    for (i, entry) in entries.iter_mut().enumerate() {
        entry.number = i + 1;
    }
    let excluded = people
        .keys()
        .filter(|id| !selected.contains(*id))
        .map(|id| Exclusion {
            id: id.clone(),
            reason: if plan.scope.exclude.contains(id) {
                "明确排除"
            } else {
                "不在所选范围"
            }
            .into(),
        })
        .collect();
    Ok(Selection {
        entries,
        excluded,
        issues,
        relationships,
        relation_types,
        branches,
        association_branch,
    })
}
