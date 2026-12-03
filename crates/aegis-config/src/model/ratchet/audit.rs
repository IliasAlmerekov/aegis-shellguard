use super::super::partial::PartialAuditConfig;
use super::super::{AuditConfig, most_restrictive_integrity_mode};
use super::direction::{bool_false_is_stricter, keep_larger};
use super::warning::RatchetSink;

impl RatchetSink {
    pub(crate) fn merge_audit(
        &mut self,
        base: &AuditConfig,
        overlay: &PartialAuditConfig,
    ) -> AuditConfig {
        let AuditConfig {
            rotation_enabled: base_rotation_enabled,
            max_file_size_bytes: base_max_file_size_bytes,
            retention_files: base_retention_files,
            compress_rotated: base_compress_rotated,
            integrity_mode: base_integrity_mode,
        } = *base;
        let PartialAuditConfig {
            rotation_enabled: req_rotation_enabled,
            max_file_size_bytes: req_max_file_size_bytes,
            retention_files: req_retention_files,
            compress_rotated: req_compress_rotated,
            integrity_mode: req_integrity_mode,
        } = *overlay;

        AuditConfig {
            rotation_enabled: self.tighten(
                "audit.rotation_enabled",
                base_rotation_enabled,
                req_rotation_enabled,
                bool_false_is_stricter,
            ),
            max_file_size_bytes: self.tighten(
                "audit.max_file_size_bytes",
                base_max_file_size_bytes,
                req_max_file_size_bytes,
                keep_larger::<u64>,
            ),
            retention_files: self.tighten(
                "audit.retention_files",
                base_retention_files,
                req_retention_files,
                keep_larger::<usize>,
            ),
            compress_rotated: self.take(
                "audit.compress_rotated",
                base_compress_rotated,
                req_compress_rotated,
            ),
            integrity_mode: self.tighten(
                "audit.integrity_mode",
                base_integrity_mode,
                req_integrity_mode,
                most_restrictive_integrity_mode,
            ),
        }
    }
}
