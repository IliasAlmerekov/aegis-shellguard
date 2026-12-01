use super::super::partial::PartialLanguageAnalysisConfig;
use super::super::rules::{
    LANGUAGE_ANALYSIS_INLINE_SOURCE_MAX_BYTES, LANGUAGE_ANALYSIS_MAX_AGGREGATE_BYTES,
    LANGUAGE_ANALYSIS_MAX_DEPTH, LANGUAGE_ANALYSIS_MAX_SCRIPT_FILES, LANGUAGE_ANALYSIS_MAX_TARGETS,
    LANGUAGE_ANALYSIS_TIMEOUT_MS,
};
use super::super::{
    LANGUAGE_ANALYSIS_SCRIPT_FILE_HARD_CEILING_BYTES, LanguageAnalysisConfig, TrustedAlias,
};
use super::warning::RatchetSink;

impl RatchetSink {
    pub(crate) fn merge_language_analysis(
        &mut self,
        base: LanguageAnalysisConfig,
        overlay: PartialLanguageAnalysisConfig,
    ) -> LanguageAnalysisConfig {
        let LanguageAnalysisConfig {
            inline_source_limit_bytes: base_inline_source_limit_bytes,
            script_file_limit_bytes: base_script_file_limit_bytes,
            max_script_files: base_max_script_files,
            max_depth: base_max_depth,
            max_targets: base_max_targets,
            max_aggregate_bytes: base_max_aggregate_bytes,
            timeout_ms: base_timeout_ms,
            trusted_aliases: base_trusted_aliases,
        } = base;
        let PartialLanguageAnalysisConfig {
            inline_source_limit_bytes: req_inline_source_limit_bytes,
            script_file_limit_bytes: req_script_file_limit_bytes,
            max_script_files: req_max_script_files,
            max_depth: req_max_depth,
            max_targets: req_max_targets,
            max_aggregate_bytes: req_max_aggregate_bytes,
            timeout_ms: req_timeout_ms,
            trusted_aliases: req_trusted_aliases,
        } = overlay;

        LanguageAnalysisConfig {
            inline_source_limit_bytes: self.tighten_capped(
                "language_analysis.inline_source_limit_bytes",
                base_inline_source_limit_bytes,
                req_inline_source_limit_bytes,
                LANGUAGE_ANALYSIS_INLINE_SOURCE_MAX_BYTES,
            ),
            script_file_limit_bytes: self.tighten_capped(
                "language_analysis.script_file_limit_bytes",
                base_script_file_limit_bytes,
                req_script_file_limit_bytes,
                LANGUAGE_ANALYSIS_SCRIPT_FILE_HARD_CEILING_BYTES,
            ),
            max_script_files: self.tighten_capped(
                "language_analysis.max_script_files",
                base_max_script_files,
                req_max_script_files,
                LANGUAGE_ANALYSIS_MAX_SCRIPT_FILES,
            ),
            max_depth: self.tighten_capped(
                "language_analysis.max_depth",
                base_max_depth,
                req_max_depth,
                LANGUAGE_ANALYSIS_MAX_DEPTH,
            ),
            max_targets: self.tighten_capped(
                "language_analysis.max_targets",
                base_max_targets,
                req_max_targets,
                LANGUAGE_ANALYSIS_MAX_TARGETS,
            ),
            max_aggregate_bytes: self.tighten_capped(
                "language_analysis.max_aggregate_bytes",
                base_max_aggregate_bytes,
                req_max_aggregate_bytes,
                LANGUAGE_ANALYSIS_MAX_AGGREGATE_BYTES,
            ),
            timeout_ms: self.tighten_capped(
                "language_analysis.timeout_ms",
                base_timeout_ms,
                req_timeout_ms,
                LANGUAGE_ANALYSIS_TIMEOUT_MS,
            ),
            trusted_aliases: self.global_only::<Vec<TrustedAlias>>(
                "language_analysis.trusted_aliases",
                base_trusted_aliases,
                req_trusted_aliases,
            ),
        }
    }
}
