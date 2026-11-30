#[cfg(test)]
use super::{AegisConfig, ConfigLayerPath};
#[cfg(test)]
use crate::model::ConfigSourceLayer;

mod audit;
mod direction;
mod docker;
mod language;
mod policy;
mod prune;
mod sandbox;
mod supabase;
mod targets;
mod warning;

pub(super) use direction::bool_true_is_stricter;
pub(crate) use warning::SecurityRatchetWarning;

pub(super) use warning::RatchetSink;

#[cfg(test)]
impl AegisConfig {
    pub(crate) fn project_security_ratchet_warnings(
        base: &Self,
        layer: &ConfigLayerPath,
    ) -> std::result::Result<Vec<SecurityRatchetWarning>, crate::error::ConfigError> {
        if layer.source_layer != ConfigSourceLayer::Project {
            return Ok(Vec::new());
        }
        let (_, warnings) = Self::merge_layer_path_with_warnings(base.clone(), layer)?;
        Ok(warnings)
    }
}
