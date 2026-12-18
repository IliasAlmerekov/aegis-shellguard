use std::collections::{HashMap, HashSet, VecDeque};

use aegis_parser::{
    Parser, ScanSegment, extract_eval_payloads, extract_heredoc_bodies,
    extract_process_substitution_bodies, logical_scan_segments_checked,
    mask_inert_heredoc_substitution_markers,
};

pub(crate) const MAX_NESTED_SCAN_DEPTH: usize = 8;

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct TokenReadings(HashMap<String, Vec<Vec<String>>>);

impl TokenReadings {
    fn of(&self, target: &str) -> &[Vec<String>] {
        self.0.get(target).map_or(&[], Vec::as_slice)
    }
}

impl Extend<ScanSegment> for TokenReadings {
    fn extend<T: IntoIterator<Item = ScanSegment>>(&mut self, segments: T) {
        for segment in segments {
            let readings = self.0.entry(segment.normalized).or_default();
            if !readings.contains(&segment.tokens) {
                readings.push(segment.tokens);
            }
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RecursiveScanLimit {
    DepthExceeded { limit: usize },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecursiveScanReport {
    pub targets: Vec<String>,
    pub limit_hit: Option<RecursiveScanLimit>,
    pub quote_split_readings: TokenReadings,
    pub nested_readings: TokenReadings,
}

impl RecursiveScanReport {
    pub fn quoted_tokens(&self, target: &str) -> Option<&[String]> {
        match self.quote_split_readings.of(target) {
            [only] => Some(only),
            _ => None,
        }
    }

    pub fn token_readings<'a>(
        &'a self,
        target: &str,
        resplit: &'a [String],
    ) -> impl Iterator<Item = &'a [String]> {
        let preserved = self
            .quote_split_readings
            .of(target)
            .iter()
            .chain(self.nested_readings.of(target))
            .map(Vec::as_slice)
            .filter(move |reading| *reading != resplit);
        std::iter::once(resplit).chain(preserved)
    }
}

pub fn recursive_scan_targets(cmd: &str) -> RecursiveScanReport {
    let mut targets = Vec::new();
    let mut seen = HashSet::new();
    let mut queue = VecDeque::new();
    let initial = cmd.trim();
    if !initial.is_empty() {
        let owned = initial.to_string();
        seen.insert(owned.clone());
        queue.push_back((owned, 0usize));
    }
    let mut depth_exceeded = false;
    let mut nested_readings = TokenReadings::default();

    while let Some((candidate, depth)) = queue.pop_front() {
        targets.push(mask_inert_heredoc_substitution_markers(&candidate));

        if depth >= MAX_NESTED_SCAN_DEPTH {
            depth_exceeded = true;
            continue;
        }

        let (expanded, segmentation_exceeded) =
            expand_nested_targets(&candidate, &mut nested_readings);
        depth_exceeded |= segmentation_exceeded;
        for target in expanded {
            let trimmed = target.trim();
            if !trimmed.is_empty() && !seen.contains(trimmed) {
                let owned = trimmed.to_string();
                seen.insert(owned.clone());
                queue.push_back((owned, depth + 1));
            }
        }
    }

    RecursiveScanReport {
        targets,
        limit_hit: depth_exceeded.then_some(RecursiveScanLimit::DepthExceeded {
            limit: MAX_NESTED_SCAN_DEPTH,
        }),
        quote_split_readings: TokenReadings::default(),
        nested_readings,
    }
}

fn expand_nested_targets(cmd: &str, readings: &mut TokenReadings) -> (Vec<String>, bool) {
    let sanitized = mask_inert_heredoc_substitution_markers(cmd);
    let (found, depth_exceeded) = logical_scan_segments_checked(&sanitized);
    let mut targets: Vec<String> = found.iter().map(|s| s.normalized.clone()).collect();
    readings.extend(found);
    let parsed = Parser::parse(cmd);

    for script in parsed.inline_scripts {
        targets.push(script.body);
    }

    for heredoc in extract_heredoc_bodies(cmd) {
        if heredoc.is_nowdoc && !heredoc.target_is_interpreter {
            continue;
        }
        targets.push(heredoc.body);
    }

    for body in extract_process_substitution_bodies(cmd) {
        targets.push(body);
    }

    for payload in extract_eval_payloads(cmd) {
        targets.push(payload);
    }

    (targets, depth_exceeded)
}

#[cfg(test)]
mod tests {
    use super::{MAX_NESTED_SCAN_DEPTH, RecursiveScanLimit, recursive_scan_targets};

    #[test]
    fn recursive_targets_include_inline_script_body_from_nested_shell() {
        let targets = recursive_scan_targets(r#"bash -c 'python3 -c "print(42)"'"#);
        assert!(targets.targets.iter().any(|target| target == "print(42)"));
    }

    #[test]
    fn recursive_targets_include_heredoc_body_and_nested_inline_script() {
        let cmd = "bash <<'EOF'\npython3 -c \"print(42)\"\nEOF";
        let targets = recursive_scan_targets(cmd);

        assert!(
            targets
                .targets
                .iter()
                .any(|target| target == r#"python3 -c "print(42)""#)
        );
        assert!(targets.targets.iter().any(|target| target == "print(42)"));
    }

    #[test]
    fn recursive_targets_include_process_substitution_body() {
        let targets = recursive_scan_targets(r#"source <(python3 -c "print(42)")"#);

        assert!(
            targets
                .targets
                .iter()
                .any(|target| target == r#"python3 -c "print(42)""#)
        );
        assert!(targets.targets.iter().any(|target| target == "print(42)"));
    }

    #[test]
    fn recursive_targets_include_eval_payload() {
        let targets = recursive_scan_targets(r#"eval "python3 -c 'print(42)'"#);

        assert!(
            targets
                .targets
                .iter()
                .any(|target| target == "python3 -c 'print(42)'")
        );
        assert!(targets.targets.iter().any(|target| target == "print(42)"));
    }

    #[test]
    fn recursive_targets_report_depth_limit_when_nesting_exceeds_cap() {
        let mut cmd = "eval \"printf hi\"".to_string();
        for _ in 0..=MAX_NESTED_SCAN_DEPTH {
            cmd = format!("eval \"{cmd}\"");
        }

        let report = recursive_scan_targets(&cmd);

        assert_eq!(
            report.limit_hit,
            Some(RecursiveScanLimit::DepthExceeded {
                limit: MAX_NESTED_SCAN_DEPTH,
            })
        );
    }
}
