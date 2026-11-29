//! Reviewed catalog operations for the shared exchange template families.
use sam_domain::global_security::{EDIT_EXCEL_TEMPLATES, EDIT_PROJECT_TEMPLATES};
pub use sam_exchange::xlsx_template::Template as ExcelTemplate;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Family {
    Microsoft,
    #[serde(rename = "xer")]
    Compat,
    Excel,
}

impl Family {
    /// The family as the Import / Export templates window names it.
    pub fn label(self) -> &'static str {
        match self {
            Self::Microsoft => "Microsoft Project",
            Self::Compat => "XER",
            Self::Excel => "Excel",
        }
    }
    pub fn privilege(self) -> &'static str {
        match self {
            Self::Microsoft | Self::Compat => EDIT_PROJECT_TEMPLATES,
            Self::Excel => EDIT_EXCEL_TEMPLATES,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Scope {
    Personal,
    Shared,
}

impl Scope {
    pub fn label(self) -> &'static str {
        match self {
            Self::Personal => "Personal",
            Self::Shared => "Shared",
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(
    tag = "format",
    content = "settings",
    rename_all = "snake_case",
    deny_unknown_fields
)]
pub enum Definition {
    Microsoft(serde_json::Map<String, serde_json::Value>),
    #[serde(rename = "xer")]
    Compat(serde_json::Map<String, serde_json::Value>),
    Excel(ExcelTemplate),
}

impl Definition {
    fn family(&self) -> Family {
        match self {
            Self::Microsoft(_) => Family::Microsoft,
            Self::Compat(_) => Family::Compat,
            Self::Excel(_) => Family::Excel,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Key {
    pub family: Family,
    pub scope: Scope,
    pub name: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Entry {
    pub key: Key,
    pub definition: Definition,
    pub owner: Option<String>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Catalog {
    pub revision: i64,
    pub entries: Vec<Entry>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "operation", rename_all = "snake_case", deny_unknown_fields)]
pub enum Change {
    Create { key: Key, definition: Definition },
    Edit { key: Key, definition: Definition },
    Delete { key: Key },
    Copy { from: Key, key: Key },
}

impl Change {
    pub fn key(&self) -> &Key {
        match self {
            Self::Create { key, .. }
            | Self::Edit { key, .. }
            | Self::Delete { key }
            | Self::Copy { key, .. } => key,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Request {
    pub expected_revision: i64,
    pub change: Change,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Preview {
    pub revision: i64,
    pub before: Option<Entry>,
    pub after: Option<Entry>,
    pub preview_sha256: String,
}

impl Catalog {
    pub fn visible(&self, actor: &str) -> Self {
        Self {
            revision: self.revision,
            entries: self
.entries
.iter()
.filter(|entry| entry.owner.as_deref().is_none_or(|owner| owner == actor))
.cloned()
.collect(),
        }
    }

    pub fn stage(&self, actor: &str, request: &Request) -> Result<(Self, Preview), String> {
        if self.revision != request.expected_revision {
            return Err(format!(
                "Template catalog changed (revision {}). Reload and preview again.",
                self.revision
));
        }
        let key = request.change.key();
        if key.name.trim() != key.name
            || key.name.is_empty()
            || key.name.len() > 100
            || key.name.chars().any(char::is_control)
        {
            return Err("Enter a template name of 1 to 100 bytes without surrounding spaces or control characters.".into());
        }
        let find = |key: &Key| {
            self.entries.iter().position(|entry| {
                entry.key == *key && entry.owner.as_deref() == owner(key.scope, actor)
            })
        };
        let at = find(key);
        let before = at.map(|i| self.entries[i].clone());
        let definition = match &request.change {
            Change::Create { definition, .. } if at.is_none() => Some(definition.clone()),
            Change::Edit { definition, .. } if at.is_some() => Some(definition.clone()),
            Change::Delete { .. } if at.is_some() => None,
            Change::Copy { from, .. } if at.is_none() && from.family == key.family && from.scope != key.scope => {
                let source = find(from).ok_or("Source template is unavailable.")?;
                Some(self.entries[source].definition.clone())
            }
            _ => return Err("The template already exists, is unavailable, or the copy does not cross scopes within one family.".into()),
        };
        if let Some(definition) = &definition {
            if definition.family() != key.family {
                return Err("The definition must match the template family.".into());
            }
            if let Definition::Excel(template) = definition {
                template.check()?;
            }
            if serde_json::to_vec(definition)
.map_err(|e| e.to_string())?
.len()
                > 65_536
            {
                return Err("Template settings exceed 64 KiB.".into());
            }
        }
        let after = definition.map(|definition| Entry {
            key: key.clone(),
            definition,
            owner: owner(key.scope, actor).map(str::to_owned),
        });
        let mut next = self.clone();
        if let Some(i) = at {
            next.entries.remove(i);
        }
        next.entries.extend(after.iter().cloned());
        if next.entries.len() > 1_000
            || serde_json::to_vec(&next.entries)
.map_err(|e| e.to_string())?
.len()
                > 4 * 1024 * 1024
        {
            return Err("The template catalog exceeds 1,000 entries or 4 MiB.".into());
        }
        next.revision = self
.revision
.checked_add(1)
.ok_or("Template revisions exhausted.")?;
        let digest = serde_json::to_vec(&(
            "exchange-template-review-v1",
            actor,
            request,
            &before,
            &after,
))
.map_err(|e| e.to_string())?;
        let preview = Preview {
            revision: next.revision,
            before,
            after,
            preview_sha256: sam_domain::sha256(&digest),
        };
        Ok((next, preview))
    }
}

fn owner(scope: Scope, actor: &str) -> Option<&str> {
    (scope == Scope::Personal).then_some(actor)
}
