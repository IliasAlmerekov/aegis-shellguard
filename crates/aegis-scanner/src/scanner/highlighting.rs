use super::MatchResult;

use aegis_types::HighlightRange;

pub(super) fn sorted_highlight_ranges(cmd: &str, matches: &[MatchResult]) -> Vec<HighlightRange> {
    let mut ranges = Vec::with_capacity(matches.len());

    for matched in matches {
        if let Some(range) = matched.highlight_range
            && cmd.get(range.start..range.end).is_some()
        {
            ranges.push(range);
            continue;
        }

        let fragment = matched.matched_text.trim();
        if fragment.is_empty() {
            continue;
        }

        if let Some(start) = cmd.find(fragment) {
            ranges.push(HighlightRange {
                start,
                end: start + fragment.len(),
            });
        }
    }

    if ranges.len() <= 1 {
        return ranges;
    }

    ranges.sort_unstable_by_key(|range| range.start);
    let mut merged: Vec<HighlightRange> = Vec::with_capacity(ranges.len());

    for range in ranges {
        if let Some(last) = merged.last_mut()
            && range.start <= last.end
        {
            last.end = last.end.max(range.end);
            continue;
        }

        merged.push(range);
    }

    merged
}

#[cfg(test)]
pub fn sorted_highlight_ranges_for_tests(
    cmd: &str,
    matches: &[MatchResult],
) -> Vec<HighlightRange> {
    sorted_highlight_ranges(cmd, matches)
}

#[cfg(test)]
mod tests {
    use super::*;
    use aegis_types::{
        Category, DetectionSource, MatchEvidence, Pattern, PatternSource, RiskLevel,
    };
    use std::borrow::Cow;
    use std::sync::Arc;

    #[test]
    fn fallback_highlight_range_uses_start_plus_fragment_len() {
        let m = MatchResult {
            pattern: Arc::new(Pattern {
                id: Cow::Borrowed("FS-001"),
                category: Category::Filesystem,
                risk: RiskLevel::Danger,
                pattern: Cow::Borrowed("rm -rf"),
                description: Cow::Borrowed("desc"),
                safe_alt: None,
                justification: None,
                source: PatternSource::Builtin,
            }),
            matched_text: "rm -rf".to_string(),
            highlight_range: None,
            evidence: MatchEvidence::RegexPattern {
                source: DetectionSource::Builtin,
            },
        };
        assert_eq!(
            sorted_highlight_ranges("echo rm -rf /tmp", &[m]),
            vec![HighlightRange { start: 5, end: 11 }]
        );
    }
}
