//! Which dates in the index to believe.
//!
//! A photo with no date of its own gets its file's time from Smriti, marked
//! `mtime`: often the day it was copied or backed up. Wayleaf treats that as no
//! date, unless the photo is in a folder for that very month. Smriti's columns
//! stay as they are; they are only read differently.

use rusqlite::functions::FunctionFlags;
use rusqlite::types::ValueRef;
use rusqlite::Connection;

const MONTHS: [&str; 12] = [
    "january",
    "february",
    "march",
    "april",
    "may",
    "june",
    "july",
    "august",
    "september",
    "october",
    "november",
    "december",
];

fn year(text: &str) -> Option<i32> {
    let plain = text.len() == 4 && text.bytes().all(|b| b.is_ascii_digit());
    text.parse()
        .ok()
        .filter(|y| plain && (1970..=2100).contains(y))
}

/// The month a folder is for: "7", "07", "07 Crete", "July", "jul".
fn month(text: &str) -> Option<u32> {
    let digits = text.bytes().take_while(u8::is_ascii_digit).count();
    let (number, rest) = text.split_at(digits);
    if digits > 0 {
        // "3 days in Eilat" isn't March.
        let whole = rest.is_empty() || (digits == 2 && rest.starts_with([' ', '-', '_', '.']));
        return number
            .parse()
            .ok()
            .filter(|m| whole && (1..=12).contains(m));
    }
    let word: String = text
        .chars()
        .take_while(|c| c.is_alphabetic())
        .collect::<String>()
        .to_lowercase();
    MONTHS
        .iter()
        .position(|m| word == *m || (word.len() == 3 && m.starts_with(&word)))
        .map(|i| i as u32 + 1)
}

/// The year and month a photo's folder is named after: `2019/07`,
/// `2019/July`, `2019-07 Crete`. The innermost one counts.
pub fn folder_month(path: &str) -> Option<(i32, u32)> {
    let mut folders: Vec<&str> = path.split(['/', '\\']).collect();
    folders.pop();
    let mut found = None;
    for (i, folder) in folders.iter().enumerate() {
        let both = folder
            .split_at_checked(4)
            .and_then(|(y, rest)| Some((year(y)?, rest.strip_prefix(['-', '_', '.'])?)))
            .and_then(|(y, rest)| Some((y, month(rest)?)));
        let after_year = i
            .checked_sub(1)
            .and_then(|before| Some((year(folders[before])?, month(folder)?)));
        found = both.or(after_year).or(found);
    }
    found
}

/// Whether a date is more than the time of the file.
fn believed(date: &str, source: Option<&str>, path: &str) -> bool {
    if source != Some("mtime") {
        return true;
    }
    folder_month(path).is_some_and(|(y, m)| date.starts_with(&format!("{y:04}-{m:02}-")))
}

/// Put a view over `photos` on this connection that has no date where the date
/// is a guess. Smriti's own functions then see photos as Wayleaf does.
pub fn hide_guesses(conn: &Connection) -> rusqlite::Result<()> {
    conn.create_scalar_function(
        "wayleaf_taken",
        3,
        FunctionFlags::SQLITE_UTF8 | FunctionFlags::SQLITE_DETERMINISTIC,
        |row| {
            let text = |i| match row.get_raw(i) {
                ValueRef::Text(t) => std::str::from_utf8(t).ok(),
                _ => None,
            };
            let date = text(0).filter(|d| believed(d, text(1), text(2).unwrap_or_default()));
            Ok(date.map(str::to_string))
        },
    )?;
    let columns: Vec<String> = conn
        .prepare("SELECT name FROM pragma_table_info('photos', 'main')")?
        .query_map([], |r| r.get::<_, String>(0))?
        .collect::<rusqlite::Result<_>>()?;
    let columns: Vec<String> = columns
        .into_iter()
        .map(|name| match name.as_str() {
            "date_taken" => {
                "wayleaf_taken(date_taken, date_taken_source, file_path) AS date_taken".into()
            }
            _ => format!("\"{name}\""),
        })
        .collect();
    conn.execute_batch(&format!(
        "CREATE TEMP VIEW photos AS SELECT {} FROM main.photos",
        columns.join(", ")
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn months_from_folders() {
        for (path, month) in [
            ("2019/07/a.jpg", Some((2019, 7))),
            ("Photos/2019/July/a.jpg", Some((2019, 7))),
            ("2019/jul/a.jpg", Some((2019, 7))),
            ("2019/7/a.jpg", Some((2019, 7))),
            ("2019/07 Crete/day 2/a.jpg", Some((2019, 7))),
            ("2019-07-05 Crete/a.jpg", Some((2019, 7))),
            ("2018/12/2019-01/a.jpg", Some((2019, 1))),
            ("2019/2019_07/a.jpg", Some((2019, 7))),
            ("2019/3 days in Eilat/a.jpg", None),
            ("2019/Marina/a.jpg", None),
            ("2019/13/a.jpg", None),
            ("2019/07.jpg", None),
            ("ים/2019/יולי/a.jpg", None),
            ("סבא/a.jpg", None),
        ] {
            assert_eq!(folder_month(path), month, "{path}");
        }
    }

    #[test]
    fn a_file_time_counts_only_in_its_own_month() {
        let date = "2019-07-05T10:00:00+00:00";
        assert!(believed(date, Some("mtime"), "2019/07/a.jpg"));
        assert!(!believed(date, Some("mtime"), "2018/07/a.jpg"));
        assert!(!believed(date, Some("mtime"), "Scans/a.jpg"));
        for own in ["exif", "file_meta", "google_takeout", "filename"] {
            assert!(believed(date, Some(own), "Scans/a.jpg"));
        }
    }
}
