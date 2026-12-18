use crate::nested::{MAX_NESTED_SCAN_DEPTH, RecursiveScanLimit};
use crate::nested::{RecursiveScanReport, TokenReadings, recursive_scan_targets};
use aegis_parser::logical_scan_segments_checked;
use aegis_types::ParsedCommand;

pub(super) fn scan_targets(cmd: &str, parsed: &ParsedCommand) -> RecursiveScanReport {
    if requires_recursive_scan(cmd) {
        return recursive_scan_targets(cmd);
    }

    let mut targets = vec![cmd.to_string()];

    let (segments, depth_exceeded) = logical_scan_segments_checked(cmd);
    for segment in &segments {
        push_unique_target(&mut targets, segment.normalized.clone());
    }
    let mut quote_split_readings = TokenReadings::default();
    quote_split_readings.extend(segments);

    for script in &parsed.inline_scripts {
        push_unique_target(&mut targets, script.body.clone());
    }

    RecursiveScanReport {
        targets,
        limit_hit: depth_exceeded.then_some(RecursiveScanLimit::DepthExceeded {
            limit: MAX_NESTED_SCAN_DEPTH,
        }),
        quote_split_readings,
        nested_readings: TokenReadings::default(),
    }
}

fn requires_recursive_scan(cmd: &str) -> bool {
    cmd.contains("<<")
        || cmd.contains("<(")
        || cmd.contains('`')
        || cmd
            .split(|c: char| c.is_whitespace() || matches!(c, ';' | '|' | '&'))
            .any(|token| token == "eval")
}

fn push_unique_target(targets: &mut Vec<String>, target: String) {
    if !target.is_empty() && !targets.iter().any(|existing| existing == &target) {
        targets.push(target);
    }
}

#[cfg(test)]
mod tests {
    use super::push_unique_target;

    #[test]
    fn push_unique_target_rejects_empty_and_duplicate_entries() {
        let mut targets = vec!["a".to_string()];
        push_unique_target(&mut targets, String::new());
        push_unique_target(&mut targets, "a".to_string());
        push_unique_target(&mut targets, "b".to_string());
        assert_eq!(targets, vec!["a", "b"]);
    }
}
