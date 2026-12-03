use std::fmt::Debug;

use super::direction::keep_smaller;
use crate::model::ConfigSourceLayer;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct SecurityRatchetWarning {
    pub(crate) field: &'static str,
    pub(crate) requested: String,
    pub(crate) kept: String,
    pub(crate) location: String,
}

#[derive(Debug)]
pub(crate) struct RatchetSink {
    layer: ConfigSourceLayer,
    location: String,
    warnings: Vec<SecurityRatchetWarning>,
    #[cfg(test)]
    pub(crate) touched: Vec<&'static str>,
}

impl RatchetSink {
    pub(crate) fn new(layer: ConfigSourceLayer, location: &str) -> Self {
        Self {
            layer,
            location: location.to_string(),
            warnings: Vec::new(),
            #[cfg(test)]
            touched: Vec::new(),
        }
    }

    pub(crate) fn layer(&self) -> ConfigSourceLayer {
        self.layer
    }

    pub(crate) fn location(&self) -> &str {
        &self.location
    }

    pub(crate) fn is_project(&self) -> bool {
        self.layer == ConfigSourceLayer::Project
    }

    #[cfg(test)]
    pub(crate) fn touch(&mut self, path: &'static str) {
        self.touched.push(path);
    }

    #[cfg(not(test))]
    pub(crate) fn touch(&mut self, _path: &'static str) {}

    pub(crate) fn warn(&mut self, field: &'static str, requested: String, kept: String) {
        if requested != kept {
            self.warnings.push(SecurityRatchetWarning {
                field,
                requested,
                kept,
                location: self.location.clone(),
            });
        }
    }

    pub(crate) fn warn_debug<R: Debug, K: Debug>(
        &mut self,
        field: &'static str,
        requested: &R,
        kept: &K,
    ) {
        if self.is_project() {
            self.warn(field, format!("{requested:?}"), format!("{kept:?}"));
        }
    }

    pub(crate) fn into_warnings(self) -> Vec<SecurityRatchetWarning> {
        self.warnings
    }

    pub(crate) fn tighten<T: Clone + Debug>(
        &mut self,
        path: &'static str,
        base: T,
        overlay: Option<T>,
        stricter: fn(T, T) -> T,
    ) -> T {
        self.touch(path);
        let Some(requested) = overlay else {
            return base;
        };
        let kept = if self.is_project() {
            stricter(base, requested.clone())
        } else {
            requested.clone()
        };
        self.warn_debug(path, &requested, &kept);
        kept
    }

    pub(crate) fn tighten_capped(
        &mut self,
        path: &'static str,
        base: u64,
        overlay: Option<u64>,
        ceiling: u64,
    ) -> u64 {
        self.touch(path);
        let Some(requested) = overlay else {
            return base;
        };
        let clamped = requested.min(ceiling);
        let kept = if self.is_project() {
            keep_smaller(base, clamped)
        } else {
            clamped
        };
        self.warn_debug(path, &requested, &kept);
        kept
    }

    pub(crate) fn global_only<T: Clone + Debug>(
        &mut self,
        path: &'static str,
        base: T,
        overlay: Option<T>,
    ) -> T {
        self.touch(path);
        if !self.is_project() {
            return overlay.unwrap_or(base);
        }
        if let Some(requested) = &overlay {
            self.warn_debug(path, requested, &base);
        }
        base
    }

    pub(crate) fn take<T>(&mut self, path: &'static str, base: T, overlay: Option<T>) -> T {
        self.touch(path);
        overlay.unwrap_or(base)
    }

    pub(crate) fn append<T>(
        &mut self,
        path: &'static str,
        base: Vec<T>,
        base_layers: Vec<ConfigSourceLayer>,
        overlay: Vec<T>,
    ) -> (Vec<T>, Vec<ConfigSourceLayer>) {
        self.touch(path);
        let mut layers = base_layers;
        layers.extend(std::iter::repeat_n(self.layer, overlay.len()));
        let mut merged = base;
        merged.extend(overlay);
        (merged, layers)
    }

    pub(crate) fn scalar_source<T: PartialEq + Copy>(
        &self,
        base: Option<ConfigSourceLayer>,
        requested: Option<T>,
        kept: T,
    ) -> Option<ConfigSourceLayer> {
        if requested == Some(kept) {
            Some(self.layer)
        } else {
            base
        }
    }
}
