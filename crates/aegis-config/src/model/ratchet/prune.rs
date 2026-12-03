use std::fmt::Display;

use crate::model::ConfigSourceLayer;

use super::super::PruneConfig;
use super::super::partial::PartialPruneConfig;
use super::direction::bool_false_is_stricter;
use super::warning::RatchetSink;

fn ratchet_prune_retention<T: Ord + Copy>(
    base: Option<T>,
    overlay: Option<T>,
    layer: ConfigSourceLayer,
) -> Option<T> {
    match layer {
        ConfigSourceLayer::Global => overlay.or(base),
        ConfigSourceLayer::Project => {
            base.map(|base| overlay.map_or(base, |requested| requested.max(base)))
        }
    }
}

impl RatchetSink {
    fn custom_prune_limit<T: Ord + Copy + Display>(
        &mut self,
        field: &'static str,
        base: Option<T>,
        overlay: Option<T>,
    ) -> Option<T> {
        self.touch(field);
        let kept = ratchet_prune_retention(base, overlay, self.layer());
        if self.is_project()
            && let Some(requested) = overlay
        {
            let kept_str = kept.map_or_else(|| "unset".to_string(), |v| v.to_string());
            self.warn(field, requested.to_string(), kept_str);
        }
        kept
    }

    pub(crate) fn merge_prune(
        &mut self,
        base: &PruneConfig,
        overlay: &PartialPruneConfig,
    ) -> PruneConfig {
        let PruneConfig {
            enabled: base_enabled,
            max_count_per_provider: base_max_count_per_provider,
            max_age_days: base_max_age_days,
        } = *base;
        let PartialPruneConfig {
            enabled: req_enabled,
            max_count_per_provider: req_max_count_per_provider,
            max_age_days: req_max_age_days,
        } = *overlay;

        PruneConfig {
            enabled: self.tighten(
                "prune.enabled",
                base_enabled,
                req_enabled,
                bool_false_is_stricter,
            ),
            max_count_per_provider: self.custom_prune_limit(
                "prune.max_count_per_provider",
                base_max_count_per_provider,
                req_max_count_per_provider,
            ),
            max_age_days: self.custom_prune_limit(
                "prune.max_age_days",
                base_max_age_days,
                req_max_age_days,
            ),
        }
    }
}
