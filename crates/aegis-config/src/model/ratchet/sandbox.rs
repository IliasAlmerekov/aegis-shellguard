use std::path::PathBuf;

use crate::model::ConfigSourceLayer;
use aegis_types::CeilingLayer;

use crate::model::{WriteRoot, contains, intersect, is_lexically_invalid};

use super::super::SandboxSettings;
use super::super::partial::PartialSandboxSettings;
use super::direction::bool_false_is_stricter;
use super::warning::RatchetSink;

pub(crate) type AllowWriteMerge = (Option<Vec<WriteRoot>>, bool, Option<Vec<WriteRoot>>);

impl RatchetSink {
    fn custom_allow_write(
        &mut self,
        base: Option<Vec<WriteRoot>>,
        base_narrows_computed: bool,
        base_trusted: Option<Vec<WriteRoot>>,
        overlay: Option<Vec<PathBuf>>,
    ) -> AllowWriteMerge {
        let layer = self.layer();
        self.touch("sandbox.allow_write");
        let Some(requested) = overlay else {
            return (base, base_narrows_computed, base_trusted);
        };
        let ceiling_layer = match layer {
            ConfigSourceLayer::Global => CeilingLayer::Global,
            ConfigSourceLayer::Project => CeilingLayer::Project,
        };
        let requested_roots: Vec<WriteRoot> = requested
            .iter()
            .map(|path| WriteRoot::new(path.clone(), ceiling_layer, self.location()))
            .collect();
        if !self.is_project() {
            return (Some(requested_roots), false, None);
        }
        let Some(trusted) = base else {
            return (Some(requested_roots), true, None);
        };

        let (invalid, requested_roots): (Vec<_>, Vec<_>) = requested_roots
            .into_iter()
            .partition(|root| is_lexically_invalid(&root.path));
        let mut kept = intersect(&trusted, &requested_roots);
        let widens = requested_roots
            .iter()
            .any(|req| !trusted.iter().any(|root| contains(&root.path, &req.path)));
        if widens {
            let requested_paths: Vec<&PathBuf> = requested_roots.iter().map(|r| &r.path).collect();
            let kept_paths: Vec<&PathBuf> = kept.iter().map(|root| &root.path).collect();
            self.warn_debug("sandbox.allow_write", &requested_paths, &kept_paths);
        }
        kept.extend(invalid);
        (
            Some(kept),
            base_narrows_computed,
            base_trusted.or(Some(trusted)),
        )
    }

    pub(crate) fn merge_sandbox(
        &mut self,
        base: SandboxSettings,
        overlay: PartialSandboxSettings,
    ) -> SandboxSettings {
        let SandboxSettings {
            allow_write: base_allow_write,
            allow_write_narrows_computed: base_narrows_computed,
            allow_write_trusted: base_trusted,
            allow_network: base_allow_network,
        } = base;
        let PartialSandboxSettings {
            allow_write: req_allow_write,
            allow_network: req_allow_network,
        } = overlay;

        let (allow_write, allow_write_narrows_computed, allow_write_trusted) = self
            .custom_allow_write(
                base_allow_write,
                base_narrows_computed,
                base_trusted,
                req_allow_write,
            );

        SandboxSettings {
            allow_write,
            allow_write_narrows_computed,
            allow_write_trusted,
            allow_network: self.tighten(
                "sandbox.allow_network",
                base_allow_network,
                req_allow_network,
                bool_false_is_stricter,
            ),
        }
    }
}
