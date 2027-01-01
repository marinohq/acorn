//! Groups of hosts, and what the hosts in them share.

use core_domain::{Group, ItemId, ItemKind, ItemMeta, ItemPayload, Label, Username};
use serde::{Deserialize, Serialize};
use tauri::State;

use crate::{ActiveVault, AppState, sync};

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GroupSummaryDto {
    id: String,
    revision: u64,
    label: String,
    parent_id: Option<String>,
    username: Option<String>,
    credential_id: Option<String>,
    jump_hosts: Vec<String>,
}

#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GroupInputDto {
    id: Option<String>,
    revision: Option<u64>,
    label: String,
    username: Option<String>,
    credential_id: Option<String>,
    #[serde(default)]
    jump_hosts: Vec<String>,
}

fn to_dto(m: &ItemMeta, g: &Group) -> GroupSummaryDto {
    GroupSummaryDto {
        id: m.id.to_string(),
        revision: m.revision,
        label: g.label.to_string(),
        parent_id: g.parent.map(|p| p.to_string()),
        username: g.username.as_ref().map(ToString::to_string),
        credential_id: g.credential.map(|c| c.to_string()),
        jump_hosts: g.jump_hosts.iter().map(ToString::to_string).collect(),
    }
}

fn item_id(id: &str) -> Result<ItemId, String> {
    id.parse()
        .map_err(|e: core_domain::ValidationError| e.to_string())
}

/// The group as it is to be stored. The form doesn't show the group around it, so that stays.
fn from_input(active: &ActiveVault, input: GroupInputDto) -> Result<(ItemMeta, Group), String> {
    let mut group = Group::new(Label::new(input.label).map_err(|e| e.to_string())?);
    let taken = |(m, g): &&(ItemMeta, Group)| {
        input.id.as_deref() != Some(m.id.to_string().as_str())
            && g.label.as_str().eq_ignore_ascii_case(group.label.as_str())
    };
    if active.index.groups().find(taken).is_some() {
        return Err(format!("There is a group \"{}\" already.", group.label));
    }
    let meta = match &input.id {
        Some(id) => {
            let old = active.index.group(item_id(id)?);
            if let Some((_, old)) = old {
                group.parent = old.parent;
                group.newer = old.newer.clone();
            }
            sync::after(old.map(|(m, _)| m), input.revision)?
        }
        None => ItemMeta::new(active.info.id, ItemKind::Group),
    };
    group.username = input
        .username
        .map(|u| u.trim().to_owned())
        .filter(|u| !u.is_empty())
        .map(Username::new)
        .transpose()
        .map_err(|e| e.to_string())?;
    group.credential = input.credential_id.as_deref().map(item_id).transpose()?;
    group.jump_hosts = input
        .jump_hosts
        .iter()
        .map(|id| item_id(id))
        .collect::<Result<_, _>>()?;
    Ok((meta, group))
}

#[tauri::command(async)]
pub fn groups_list(state: State<'_, AppState>) -> Result<Vec<GroupSummaryDto>, String> {
    let mut guard = state
        .active
        .lock()
        .map_err(|_| "state lock poisoned".to_owned())?;
    let active = guard.as_mut().ok_or_else(|| "vault is locked".to_owned())?;
    sync::reload_if_changed(&state, active)?;
    Ok(active.index.groups().map(|(m, g)| to_dto(m, g)).collect())
}

#[tauri::command(async)]
pub fn groups_save(
    state: State<'_, AppState>,
    input: GroupInputDto,
) -> Result<GroupSummaryDto, String> {
    let mut guard = state
        .active
        .lock()
        .map_err(|_| "state lock poisoned".to_owned())?;
    let active = guard.as_mut().ok_or_else(|| "vault is locked".to_owned())?;
    sync::reload_if_changed(&state, active)?;
    let (meta, group) = from_input(active, input)?;
    let dto = to_dto(&meta, &group);
    let payload = ItemPayload::Group(group);
    let store = state.open_store()?;
    store
        .put_item(&active.unlocked, &meta, &payload)
        .map_err(|e| sync::explain(&store, active, &e))?;
    active.index.insert(meta, payload);
    Ok(dto)
}

/// The hosts in it stay, without a group.
#[tauri::command(async)]
pub fn groups_delete(state: State<'_, AppState>, id: String) -> Result<(), String> {
    let id = item_id(&id)?;
    let mut guard = state
        .active
        .lock()
        .map_err(|_| "state lock poisoned".to_owned())?;
    let active = guard.as_mut().ok_or_else(|| "vault is locked".to_owned())?;
    let meta = active
        .index
        .group(id)
        .map(|(m, _)| *m)
        .ok_or_else(|| "group not found".to_owned())?;
    let store = state.open_store()?;
    store
        .delete_item(active.info.id, &meta)
        .map_err(|e| sync::explain(&store, active, &e))?;
    active.index.remove(id);
    Ok(())
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use uuid::Uuid;

    use super::*;
    use crate::import::tests::open_state;

    fn input(label: &str) -> GroupInputDto {
        GroupInputDto {
            id: None,
            revision: None,
            label: label.into(),
            username: None,
            credential_id: None,
            jump_hosts: vec![],
        }
    }

    #[test]
    fn a_group_is_made_changed_and_keeps_what_the_form_does_not_show() {
        let home = std::env::temp_dir().join(format!("acorn-groups-{}", Uuid::now_v7()));
        std::fs::create_dir_all(&home).unwrap();
        let state = open_state(&home);
        let mut guard = state.active.lock().unwrap();
        let active = guard.as_mut().unwrap();

        let (meta, mut group) = from_input(active, input("Production")).unwrap();
        let parent = ItemId::new();
        group.parent = Some(parent);
        let newer: core_domain::Newer = serde_json::from_str(r#"{"from_2030":1}"#).unwrap();
        group.newer = newer.clone();
        active.index.insert(meta, ItemPayload::Group(group));

        // Two of the same name could not be told apart.
        let e = from_input(active, input("production")).unwrap_err();
        assert!(e.contains("already"), "{e}");

        let jump = ItemId::new();
        let change = GroupInputDto {
            id: Some(meta.id.to_string()),
            revision: Some(meta.revision),
            username: Some("  deploy ".into()),
            jump_hosts: vec![jump.to_string()],
            ..input("production")
        };
        let (next, group) = from_input(active, change.clone()).unwrap();
        assert_eq!((next.id, next.revision), (meta.id, meta.revision + 1));
        assert_eq!(group.username.as_ref().unwrap().as_str(), "deploy");
        assert_eq!((group.parent, group.jump_hosts), (Some(parent), vec![jump]));
        assert_eq!(group.newer, newer);

        // Opened before somebody else changed it.
        let old = GroupInputDto {
            revision: Some(meta.revision + 7),
            ..change.clone()
        };
        assert!(from_input(active, old).is_err());
        let empty = GroupInputDto {
            username: Some(" ".into()),
            ..change
        };
        assert!(from_input(active, empty).unwrap().1.username.is_none());
        drop(guard);
        drop(state); // Windows deletes no file that is open.
        std::fs::remove_dir_all(&home).unwrap();
    }
}
