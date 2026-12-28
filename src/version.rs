//! Which Wayleaf this is, in the words people see.

/// "1.0 beta 1": what Settings, the report and the release are called.
pub fn name() -> String {
    readable(env!("CARGO_PKG_VERSION"))
}

fn readable(version: &str) -> String {
    let (number, stage) = version.split_once('-').unwrap_or((version, ""));
    let short = match number.strip_suffix(".0") {
        Some(short) if short.contains('.') => short,
        _ => number,
    };
    format!("{short} {}", stage.replace('.', " "))
        .trim_end()
        .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_read_like_words() {
        assert_eq!(readable("1.0.0-beta.1"), "1.0 beta 1");
        assert_eq!(readable("1.0.0-beta.10"), "1.0 beta 10");
        assert_eq!(readable("1.0.0"), "1.0");
        assert_eq!(readable("1.0.2"), "1.0.2");
    }

    /// The release takes its title and notes from the top of the changelog.
    #[test]
    fn the_changelog_starts_with_this_version() {
        let log = include_str!("../CHANGELOG.md");
        let mut parts = log.split("\n## ").skip(1);
        let (title, notes) = parts.next().unwrap().split_once('\n').unwrap();
        assert_eq!(title.trim(), name());
        assert!(!notes.trim().is_empty(), "say what is new in {title}");
    }
}
