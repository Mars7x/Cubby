//! Selective downloads: the parts of a build a player may leave out.
//!
//! A build with optional parts names, beside its manifest, a selective
//! download file (`.sdmeta`, "SelDlMeta"): groups of install tags, each with
//! a title and description (translated), whether it's required, and
//! whether it's chosen by default. A file of the build is installed when
//! one of its install tags is in a chosen group; the empty tag stands for
//! files with none. Epic's launcher reads the same file. A build without
//! one is installed whole.

use serde::Deserialize;
use std::collections::{BTreeSet, HashMap};

/// One part of a build a player may choose, or must have.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OptionalPart {
    /// Epic's identifier for the part, stable across builds.
    pub id: String,
    /// What to call it, in the language asked for where Epic has it.
    pub title: String,
    /// A line about what it holds.
    pub description: String,
    /// Always installed.
    pub required: bool,
    /// Chosen unless the player says otherwise.
    pub default: bool,
    /// The install tags it covers; `""` is files with none.
    pub tags: Vec<String>,
}

#[derive(Deserialize)]
struct Meta {
    #[serde(rename = "Data", default)]
    data: Vec<HashMap<String, serde_json::Value>>,
}

/// Reads a selective download file, with titles and descriptions in
/// `language` (`"de"`, `"fr"`; English otherwise) where it has them.
pub fn parse_selective(json: &str, language: &str) -> Result<Vec<OptionalPart>, String> {
    let json = json.trim_start_matches('\u{feff}');
    let meta: Meta =
        serde_json::from_str(json).map_err(|err| format!("the selective download file: {err}"))?;
    let text = |group: &HashMap<String, serde_json::Value>, key: &str| {
        group
            .get(&format!("{key}_{language}"))
            .or_else(|| group.get(key))
            .and_then(|value| value.as_str())
            .unwrap_or_default()
            .trim()
            .to_owned()
    };
    let flag = |group: &HashMap<String, serde_json::Value>, key: &str| {
        group.get(key).is_some_and(|value| match value {
            serde_json::Value::Bool(on) => *on,
            serde_json::Value::String(text) => text.eq_ignore_ascii_case("true"),
            _ => false,
        })
    };
    Ok(meta
        .data
        .iter()
        .filter_map(|group| {
            let id = group.get("UniqueId")?.as_str()?.to_owned();
            let tags = group
                .get("Tags")?
                .as_array()?
                .iter()
                .filter_map(|tag| tag.as_str().map(str::to_owned))
                .collect();
            Some(OptionalPart {
                id,
                title: text(group, "Title"),
                description: text(group, "Description"),
                required: flag(group, "IsRequired"),
                default: flag(group, "IsDefaultSelected"),
                tags,
            })
        })
        .collect())
}

/// The install tags to install for `chosen` (part identifiers): every
/// required part's, and the chosen ones'.
pub fn chosen_tags(parts: &[OptionalPart], chosen: &[String]) -> BTreeSet<String> {
    parts
        .iter()
        .filter(|part| part.required || chosen.contains(&part.id))
        .flat_map(|part| part.tags.iter().cloned())
        .collect()
}

/// Whether a file with `file_tags` is installed for `tags`: a file with
/// none goes with the empty tag, else with any of its own.
pub fn is_included(file_tags: &[String], tags: &BTreeSet<String>) -> bool {
    if file_tags.is_empty() {
        tags.contains("")
    } else {
        file_tags.iter().any(|tag| tags.contains(tag))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const META: &str = r#"{
       "DataType" : "SelDlMeta",
       "Data" : [
          { "Title" : "Core", "Title_de" : "Kern", "Description" : "Needed to play.",
            "IsRequired" : "true", "UniqueId" : "CORE", "Tags" : [ "Startup", "" ] },
          { "Title" : "High Quality Assets", "Description" : "Streamed by default.",
            "UniqueId" : "HQ", "IsRequired" : "false", "IsDefaultSelected" : "false",
            "Tags" : [ "HighOptional" ] },
          { "Title" : "Voices", "UniqueId" : "VO", "IsRequired" : "false",
            "IsDefaultSelected" : "true", "Tags" : [ "Voice" ] }
       ]
    }"#;

    #[test]
    fn parts_read_with_their_flags_and_language() {
        let parts = parse_selective(META, "de").unwrap();
        assert_eq!(parts.len(), 3);
        assert_eq!(parts[0].title, "Kern");
        assert!(parts[0].required);
        assert_eq!(parts[1].title, "High Quality Assets");
        assert!(!parts[1].required && !parts[1].default);
        assert!(parts[2].default);
        assert_eq!(parse_selective(META, "en").unwrap()[0].title, "Core");
    }

    #[test]
    fn files_go_with_the_chosen_parts() {
        let parts = parse_selective(META, "en").unwrap();
        let tags = chosen_tags(&parts, &["VO".to_owned()]);
        assert!(
            is_included(&[], &tags),
            "files with no tags go with the empty tag"
        );
        assert!(is_included(&["Startup".to_owned()], &tags));
        assert!(is_included(&["Voice".to_owned()], &tags));
        assert!(!is_included(&["HighOptional".to_owned()], &tags));
        // Tags no part names (streamed by the game) aren't installed.
        assert!(!is_included(&["OnDemand".to_owned()], &tags));
    }
}
