use std::fmt::Write as _;
use std::fs;
use std::path::Path;

use time::OffsetDateTime;

use crate::error::ConfigError;

type Result<T> = std::result::Result<T, ConfigError>;

pub(super) fn toml_escape(s: &str) -> String {
    let mut escaped = String::with_capacity(s.len() + 2);
    escaped.push('"');
    for c in s.chars() {
        match c {
            '\\' => escaped.push_str("\\\\"),
            '"' => escaped.push_str("\\\""),
            '\n' => escaped.push_str("\\n"),
            '\r' => escaped.push_str("\\r"),
            '\t' => escaped.push_str("\\t"),
            c => escaped.push(c),
        }
    }
    escaped.push('"');
    escaped
}

pub(super) fn append_config_table_entry(
    config_path: &Path,
    existing_content: Option<&str>,
    header: &str,
    fields: &[(String, String)],
) -> Result<()> {
    let mut content = if let Some(c) = existing_content {
        c.to_string()
    } else if config_path.exists() {
        fs::read_to_string(config_path)?
    } else {
        String::new()
    };

    let mut fragment = format!("\n{header}\n");
    for (key, value) in fields {
        let _ = writeln!(fragment, "{key} = {}", toml_escape(value));
    }
    content.push_str(&fragment);

    if let Some(parent) = config_path.parent() {
        fs::create_dir_all(parent)?;
    }

    crate::write_atomic(config_path, content.as_bytes(), None)?;

    Ok(())
}

pub(crate) fn allow_reason_for_date(date: OffsetDateTime) -> String {
    let date = date.date();
    format!(
        "Approved by user on {:04}-{:02}-{:02}",
        date.year(),
        date.month() as u8,
        date.day()
    )
}

pub(crate) fn block_reason_for_date(date: OffsetDateTime) -> String {
    let date = date.date();
    format!(
        "Blocked by user on {:04}-{:02}-{:02}",
        date.year(),
        date.month() as u8,
        date.day()
    )
}
