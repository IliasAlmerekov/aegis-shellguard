use super::partial::PartialConfig;
use super::*;
use crate::model::ratchet::RatchetSink;

#[test]
fn provenance_stamps_the_merging_layer_on_appended_entries() {
    let (_, recorded) = RatchetSink::new(ConfigSourceLayer::Project, "t").append(
        "x",
        Vec::<u8>::new(),
        vec![ConfigSourceLayer::Global],
        vec![1, 2],
    );

    assert_eq!(
        recorded,
        vec![
            ConfigSourceLayer::Global,
            ConfigSourceLayer::Project,
            ConfigSourceLayer::Project,
        ],
        "entries the base contributed keep their layer; appended ones take the merging layer"
    );
}

#[test]
fn provenance_leaves_the_record_untouched_when_a_layer_appends_nothing() {
    let (_, recorded) = RatchetSink::new(ConfigSourceLayer::Project, "t").append(
        "x",
        Vec::<u8>::new(),
        vec![ConfigSourceLayer::Global],
        vec![],
    );

    assert_eq!(recorded, vec![ConfigSourceLayer::Global]);
}

#[test]
fn provenance_records_the_layer_whose_scalar_the_merge_kept() {
    let recorded = RatchetSink::new(ConfigSourceLayer::Project, "t").scalar_source(
        Some(ConfigSourceLayer::Global),
        Some(42_u64),
        42_u64,
    );

    assert_eq!(recorded, Some(ConfigSourceLayer::Project));
}

#[test]
fn provenance_keeps_the_earlier_source_when_the_ratchet_refused_the_request() {
    let recorded = RatchetSink::new(ConfigSourceLayer::Project, "t").scalar_source(
        Some(ConfigSourceLayer::Global),
        Some(1_u64),
        42_u64,
    );

    assert_eq!(
        recorded,
        Some(ConfigSourceLayer::Global),
        "a rejected request must not claim authorship of the value that survived"
    );
}

#[test]
fn provenance_keeps_the_earlier_source_when_the_layer_is_silent() {
    let recorded = RatchetSink::new(ConfigSourceLayer::Project, "t").scalar_source(
        Some(ConfigSourceLayer::Global),
        None::<u64>,
        42_u64,
    );

    assert_eq!(recorded, Some(ConfigSourceLayer::Global));
}

#[test]
fn provenance_fields_declare_no_ratchet_path() {
    let (_config, sink) = AegisConfig::merge_layer_for_coverage_test(
        AegisConfig::defaults(),
        PartialConfig::default(),
        ConfigSourceLayer::Project,
        "provenance_test.aegis.toml",
    );

    let bookkeeping: Vec<&&str> = sink
        .touched
        .iter()
        .filter(|path| path.ends_with("_layers") || path.ends_with("_source"))
        .collect();

    assert!(
        bookkeeping.is_empty(),
        "provenance bookkeeping is not a ratchet direction and must claim no field path: {bookkeeping:?}"
    );
}
