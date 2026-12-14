//! A Fraymakers project's `library/manifest.json`, read once: the resource id and the content it
//! declares. What the format defines is read through methods here; anything else a manifest
//! carries is kept as it was and reached by key.

use std::path::Path;

use anyhow::Result;
use serde_json::Value;

pub struct Manifest(Value);

impl Manifest {
    /// the manifest in a project's `library` folder, or None when it is missing or does not read
    pub fn load(library: &Path) -> Option<Manifest> {
        std::fs::read_to_string(library.join("manifest.json")).ok().and_then(|t| serde_json::from_str(&t).ok()).map(Manifest)
    }

    /// the manifest of the project in `project_dir`
    pub fn of_project(project_dir: &Path) -> Option<Manifest> {
        Manifest::load(&project_dir.join("library"))
    }

    pub fn save(&self, library: &Path) -> Result<()> {
        Ok(std::fs::write(library.join("manifest.json"), serde_json::to_string_pretty(&self.0)?)?)
    }

    pub fn resource_id(&self) -> Option<&str> { self.0["resourceId"].as_str() }

    /// each piece of content the project declares, in order (none when the manifest lists none)
    pub fn content(&self) -> &[Value] {
        self.0["content"].as_array().map(Vec::as_slice).unwrap_or(&[])
    }

    /// the content list, to change; None when the manifest has no list
    pub fn content_mut(&mut self) -> Option<&mut Vec<Value>> { self.0["content"].as_array_mut() }

    pub fn as_value(&self) -> &Value { &self.0 }
}
