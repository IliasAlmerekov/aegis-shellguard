use super::ratchet_helpers::{
    allow_write_paths, assert_has_warning_for, assert_no_warning_for, load_global_base,
    project_ratchet_warnings,
};
use super::*;

include!("ratchet/snapshot_and_sandbox_flags.rs");
include!("ratchet/provider_targets_and_sandbox.rs");
include!("ratchet/bugs.rs");
include!("ratchet/rules_and_audit_integrity.rs");

#[test]
fn init_template_does_not_set_the_global_only_restore_first_approval() {
    let sets_it = AegisConfig::init_template()
        .lines()
        .any(|line| line.trim_start().starts_with("restore_first_approval"));

    assert!(
        !sets_it,
        "a project file made from the template must not set a global-only field"
    );
}
