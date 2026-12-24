use super::*;
use std::collections::BTreeSet;

pub struct Browser {
    target: String,
    search: String,
    pick: String,
    structure: String,
}

impl Browser {
    pub fn new(
        target: &str,
        search: String,
        pick: String,
        structure: String,
    ) -> Result<Self, String> {
        let structure = structure.trim().to_owned();
        if !structure.is_empty() && !payload::structure(&structure) {
            return Err("Select “Object types (structures)” in the Browse dropdown and run the node to find a valid object type ID.".into());
        }
        if search.trim().is_empty() && target == "objects" && structure.is_empty() {
            return Err("Enter a name or an object type ID to browse objects".into());
        }
        if search.chars().count() > 512 {
            return Err("Use at most 512 search characters".into());
        }
        Ok(Self {
            target: target.into(),
            search: search.trim().into(),
            pick: pick.trim().into(),
            structure,
        })
    }

    pub fn picked(&self) -> bool {
        !self.pick.is_empty()
    }

    pub fn paged(&self) -> bool {
        matches!(self.target.as_str(), "tags" | "objects") && self.search.is_empty()
    }

    fn filter(&self) -> &str {
        if self.target == "tags" {
            "RootTag"
        } else {
            &self.structure
        }
    }

    pub fn query(&self, cursor: &str) -> Result<(&'static str, Value), String> {
        if self.paged() {
            return Ok((
                "listByStructure",
                json!({"structureId":self.filter(),"cursor":cursor}),
            ));
        }
        match self.target.as_str() {
            "objects" | "tags" => {
                let mut config = json!({"query":self.search,"limit":50});
                if !self.filter().is_empty() {
                    config["structureIds"] = json!([self.filter()]);
                }
                Ok(("searchObjects", config))
            }
            "structures" | "collections" | "properties" => Ok(("getStructures", json!({}))),
            _ => Err("Choose what to browse".into()),
        }
    }

    pub fn results(&self, data: &Value) -> Result<Value, String> {
        let mut seen = BTreeSet::new();
        let mut options = Vec::new();
        let search = self.search.to_lowercase();
        let invalid = "Invalid Capacities lookup response";
        let mut add = |row: &Value, parent: Option<&str>| -> Result<(), String> {
            let id = row["id"]
                .as_str()
                .filter(|s| !s.is_empty())
                .ok_or(invalid)?;
            let label = row["title"]
                .as_str()
                .or_else(|| row["name"].as_str())
                .filter(|s| !s.is_empty())
                .unwrap_or(id);
            let key = label.to_lowercase();
            if !matches!(self.target.as_str(), "objects" | "tags")
                && !key.contains(&search)
                && !id.to_lowercase().contains(&search)
            {
                return Ok(());
            }
            // Property IDs such as "title" recur on different structures.
            if !seen.insert((parent.unwrap_or_default().to_owned(), id.to_owned())) {
                return Ok(());
            }
            let mut option = json!({"id":id,"title":label});
            if let Some(structure) = parent.or_else(|| row["structureId"].as_str()) {
                option["structureId"] = json!(structure);
            }
            for name in [
                "type",
                "writable",
                "multiple",
                "labelSet",
                "allowedStructures",
            ] {
                if let Some(value) = row.get(name) {
                    option[name] = value.clone();
                }
            }
            options.push((key, option));
            Ok(())
        };
        if matches!(self.target.as_str(), "objects" | "tags") {
            if self.paged() {
                response::page(data)?;
            }
            for row in data["results"].as_array().ok_or(invalid)? {
                if !response::summary(row)
                    || (!self.filter().is_empty() && row["structureId"] != self.filter())
                {
                    return Err(invalid.into());
                }
                add(row, None)?;
            }
        } else {
            for structure in data["structures"].as_array().ok_or(invalid)? {
                let id = structure["id"]
                    .as_str()
                    .filter(|s| payload::structure(s))
                    .ok_or(invalid)?;
                if self.target == "structures" {
                    add(structure, None)?;
                    continue;
                }
                if !self.structure.is_empty() && self.structure != id {
                    continue;
                }
                let key = if self.target == "collections" {
                    "collections"
                } else {
                    "propertyDefinitions"
                };
                for row in structure[key].as_array().ok_or(invalid)? {
                    if self.target == "collections" && !payload::uuid(&row["id"]) {
                        return Err(invalid.into());
                    }
                    add(row, Some(id))?;
                }
            }
        }
        options.sort_by(|a, b| a.0.cmp(&b.0));
        if !self.pick.is_empty() {
            let key = self.pick.to_lowercase();
            let mut found = options
                .into_iter()
                .filter(|(label, row)| *label == key || row["id"] == self.pick);
            let (_, row) = found.next().ok_or(
                "No exact match on this page. Clear Select one result to inspect available IDs.",
            )?;
            if found.next().is_some() {
                return Err(
                    "Multiple matches. Narrow the object type or select a unique ID.".into(),
                );
            }
            return Ok(row);
        }
        let rows: Vec<_> = options.into_iter().map(|(_, row)| row).collect();
        let mut output = json!({"options":rows});
        if self.paged() {
            output["nextCursor"] = data["nextCursor"].clone();
            output["hasMore"] = data["hasMore"].clone();
        }
        Ok(output)
    }
}
