//! Count-only diagnostic report for a photo library.
//!
//! By design, nothing from the person's files enters this report: no paths,
//! file names, folder names, dates, places, coordinates, camera strings, or
//! people names. Only counts, allowlisted media file types, and step minutes.

use std::collections::{HashMap, HashSet};
use std::fmt::Write;

use anyhow::Result;
use chrono::NaiveDate;
use rusqlite::Connection;
use serde::Serialize;

use crate::engine::Library;
use crate::jobs::Jobs;
use crate::unreadable::safe_file_type;

#[derive(Debug, Clone, Serialize)]
pub struct LibraryReport {
    pub version: String,
    pub heic_support: Option<String>,
    pub photos: i64,
    pub videos: i64,
    pub no_date: i64,
    pub no_location: i64,
    pub no_place: i64,
    pub date_sources: DateSources,
    pub home_found: bool,
    pub unreadable_total: usize,
    pub unreadable_by_type: Vec<(String, usize)>,
    pub unreadable_reasons: Vec<(String, usize)>,
    pub steps: Vec<StepTiming>,
    pub trips: Vec<TripCounts>,
    pub text: String,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct DateSources {
    pub exif: i64,
    pub digitized: i64,
    pub filename: i64,
    pub takeout: i64,
    /// What a camera or an editor wrote last: a date, but a weak one.
    pub edited: i64,
    /// The time of the file, not counted as a date...
    pub file_time: i64,
    /// ...unless the photo is in a folder for that month.
    pub file_time_in_folder: i64,
    pub none: i64,
}

#[derive(Debug, Clone, Serialize)]
pub struct StepTiming {
    pub step: String,
    pub minutes: f64,
}

#[derive(Debug, Clone, Serialize)]
pub struct TripCounts {
    pub number: usize,
    pub days: usize,
    pub empty_days: usize,
    pub located: usize,
    pub unlocated: usize,
    pub cameras: Vec<usize>,
    pub no_camera: usize,
    /// Photos that only have a file time.
    pub file_time: usize,
    /// The person said so.
    pub not_a_trip: bool,
}

pub fn build(library: &Library, jobs: &Jobs) -> Result<LibraryReport> {
    let conn = library.dated();

    let (photos, videos, no_date, no_location, no_place) = conn.query_row(
        "SELECT
            SUM(CASE WHEN media_type = 'photo' THEN 1 ELSE 0 END),
            SUM(CASE WHEN media_type = 'video' THEN 1 ELSE 0 END),
            SUM(CASE WHEN media_type = 'photo' AND date_taken IS NULL THEN 1 ELSE 0 END),
            SUM(CASE WHEN media_type = 'photo' AND (gps_latitude IS NULL OR gps_longitude IS NULL) THEN 1 ELSE 0 END),
            SUM(CASE WHEN media_type = 'photo' AND (location_city IS NULL OR location_city = '') THEN 1 ELSE 0 END)
         FROM photos
         WHERE is_trashed = FALSE",
        [],
        |r| {
            Ok((
                r.get::<_, Option<i64>>(0)?.unwrap_or(0),
                r.get::<_, Option<i64>>(1)?.unwrap_or(0),
                r.get::<_, Option<i64>>(2)?.unwrap_or(0),
                r.get::<_, Option<i64>>(3)?.unwrap_or(0),
                r.get::<_, Option<i64>>(4)?.unwrap_or(0),
            ))
        },
    )?;

    let date_sources = count_date_sources(&conn)?;

    let (mut unreadable_total, mut unreadable_by_type, mut unreadable_ids, samples) =
        count_unreadable(&conn)?;

    let steps: Vec<StepTiming> = jobs
        .step_timings()
        .into_iter()
        .map(|(step, dur)| StepTiming {
            step,
            minutes: dur.as_secs_f64() / 60.0,
        })
        .collect();

    drop(conn);

    // If a freshly reopened library already has unreadable photos with no reason
    // recorded yet in this session, probe up to one sample per type (max 3).
    let mut probed_ok = false;
    let mut probes = 0usize;
    for (kind, sample_id) in samples {
        if probes >= 3 {
            break;
        }
        if !library.failures.has_type(&unreadable_ids, &kind) {
            probes += 1;
            if library
                .picture(
                    sample_id,
                    smriti::services::thumbnail::ThumbnailSize::Medium,
                )
                .is_ok()
            {
                probed_ok = true;
            }
        }
    }
    if probed_ok {
        let conn = library.dated();
        let updated = count_unreadable(&conn)?;
        unreadable_total = updated.0;
        unreadable_by_type = updated.1;
        unreadable_ids = updated.2;
    }
    let unreadable_reasons = library.failures.counts_for(&unreadable_ids);
    let heic_support = smriti::services::image_io::heic_version();

    let home_found = library.home().is_some();

    let journeys = library.journeys();
    let conn = library.dated();
    let nots = library.answers.not_trips(&conn, &journeys)?;
    let mut trips = Vec::with_capacity(journeys.len());
    for (idx, journey) in journeys.iter().enumerate() {
        let start = journey.start.date();
        let end = journey.end.date();
        let mut counts = count_trip(&conn, idx + 1, start, end, &journey.photo_ids)?;
        counts.not_a_trip = nots.contains(&journey.id);
        trips.push(counts);
    }

    let mut report = LibraryReport {
        version: crate::version::name(),
        heic_support,
        photos,
        videos,
        no_date,
        no_location,
        no_place,
        date_sources,
        home_found,
        unreadable_total,
        unreadable_by_type,
        unreadable_reasons,
        steps,
        trips,
        text: String::new(),
    };
    report.text = format_text(&report);
    Ok(report)
}

fn count_date_sources(conn: &Connection) -> Result<DateSources> {
    let mut out = DateSources::default();
    let mut stmt = conn.prepare(
        "SELECT COALESCE(LOWER(date_taken_source), ''), COUNT(*), COUNT(date_taken)
         FROM photos
         WHERE is_trashed = FALSE AND media_type = 'photo'
         GROUP BY COALESCE(LOWER(date_taken_source), '')",
    )?;
    let rows = stmt.query_map([], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, i64>(1)?,
            r.get::<_, i64>(2)?,
        ))
    })?;
    for row in rows {
        let (source, count, believed) = row?;
        match source.as_str() {
            "exif" => out.exif += count,
            "filename" => out.filename += count,
            "exif_digitized" => out.digitized += count,
            "google_takeout" => out.takeout += count,
            "file_meta" => out.edited += count,
            "mtime" => {
                out.file_time += count;
                out.file_time_in_folder += believed;
            }
            _ => out.none += count,
        }
    }
    Ok(out)
}

type UnreadableSummary = (usize, Vec<(String, usize)>, Vec<i64>, Vec<(String, i64)>);

fn count_unreadable(conn: &Connection) -> Result<UnreadableSummary> {
    let mut stmt = conn.prepare(
        "SELECT id, file_path FROM photos
         WHERE is_trashed = FALSE AND media_type = 'photo'
           AND metadata_extracted = TRUE AND thumbnailed = FALSE
         ORDER BY id",
    )?;
    let rows = stmt.query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)))?;
    let mut counts: HashMap<String, usize> = HashMap::new();
    let mut first_by_type: HashMap<String, i64> = HashMap::new();
    let mut ids = Vec::new();
    let mut total = 0usize;
    for row in rows {
        let (id, path) = row?;
        let kind = safe_file_type(&path);
        first_by_type.entry(kind.clone()).or_insert(id);
        *counts.entry(kind).or_default() += 1;
        ids.push(id);
        total += 1;
    }
    let mut list: Vec<(String, usize)> = counts.into_iter().collect();
    list.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    let samples = list
        .iter()
        .filter_map(|(kind, _)| first_by_type.get(kind).map(|id| (kind.clone(), *id)))
        .collect();
    Ok((total, list, ids, samples))
}

fn count_trip(
    conn: &Connection,
    number: usize,
    start: NaiveDate,
    end: NaiveDate,
    ids: &[i64],
) -> Result<TripCounts> {
    let days = (end - start).num_days().max(0) as usize + 1;
    let mut days_with_photos: HashSet<NaiveDate> = HashSet::new();
    let mut located = 0usize;
    let mut unlocated = 0usize;
    let mut camera_counts: HashMap<(String, String), usize> = HashMap::new();
    let mut no_camera = 0usize;
    let mut file_time = 0usize;

    for chunk in ids.chunks(900) {
        let marks = vec!["?"; chunk.len()].join(",");
        let mut stmt = conn.prepare(&format!(
            "SELECT date(date_taken),
                    gps_latitude IS NOT NULL AND gps_longitude IS NOT NULL,
                    COALESCE(TRIM(camera_make), ''),
                    COALESCE(TRIM(camera_model), ''),
                    COALESCE(date_taken_source, '') = 'mtime'
             FROM photos
             WHERE id IN ({marks}) AND is_trashed = FALSE"
        ))?;
        let rows = stmt.query_map(rusqlite::params_from_iter(chunk), |r| {
            Ok((
                r.get::<_, Option<String>>(0)?,
                r.get::<_, bool>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, bool>(4)?,
            ))
        })?;
        for row in rows {
            let (date_str, has_gps, make, model, by_file) = row?;
            file_time += usize::from(by_file);
            if let Some(day) = date_str.and_then(|s| NaiveDate::parse_from_str(&s, "%Y-%m-%d").ok())
            {
                if day >= start && day <= end {
                    days_with_photos.insert(day);
                }
            }
            if has_gps {
                located += 1;
            } else {
                unlocated += 1;
            }
            let make = make.to_ascii_lowercase();
            let model = model.to_ascii_lowercase();
            if make.is_empty() && model.is_empty() {
                no_camera += 1;
            } else {
                *camera_counts.entry((make, model)).or_default() += 1;
            }
        }
    }

    let mut cameras: Vec<usize> = camera_counts.into_values().collect();
    cameras.sort_by(|a, b| b.cmp(a));
    let empty_days = days.saturating_sub(days_with_photos.len());

    Ok(TripCounts {
        number,
        days,
        empty_days,
        located,
        unlocated,
        cameras,
        no_camera,
        file_time,
        not_a_trip: false,
    })
}

fn format_minutes(minutes: f64) -> String {
    if minutes < 1.0 {
        format!("{minutes:.2} min")
    } else {
        format!("{minutes:.1} min")
    }
}

fn format_text(r: &LibraryReport) -> String {
    let mut out = String::new();
    let _ = writeln!(out, "Wayleaf library report (counts only)");
    let _ = writeln!(out, "Version: {}", r.version);
    match &r.heic_support {
        Some(v) => {
            let _ = writeln!(out, "HEIC support: yes (libheif {v})");
        }
        None => {
            let _ = writeln!(out, "HEIC support: no");
        }
    }
    let _ = writeln!(out);
    let _ = writeln!(out, "Photos: {}", r.photos);
    if r.videos > 0 {
        let _ = writeln!(out, "Videos: {}", r.videos);
    }
    let _ = writeln!(out, "No date: {}", r.no_date);
    let _ = writeln!(out, "No location: {}", r.no_location);
    let _ = writeln!(out, "No place name: {}", r.no_place);
    let d = &r.date_sources;
    let _ = writeln!(
        out,
        "Date sources: exif {}, digitized {}, filename {}, takeout {}, edit date {}, file time {} ({} in a folder for that month), none {}",
        d.exif, d.digitized, d.filename, d.takeout, d.edited, d.file_time, d.file_time_in_folder, d.none
    );
    let _ = writeln!(
        out,
        "Home found: {}",
        if r.home_found { "yes" } else { "no" }
    );
    if r.unreadable_total == 0 {
        let _ = writeln!(out, "Could not open: 0");
    } else {
        let by_type: Vec<String> = r
            .unreadable_by_type
            .iter()
            .map(|(ext, n)| format!("{ext}: {n}"))
            .collect();
        let _ = writeln!(
            out,
            "Could not open: {} ({})",
            r.unreadable_total,
            by_type.join(", ")
        );
        for (reason, count) in &r.unreadable_reasons {
            let _ = writeln!(out, "  {reason} ({count})");
        }
    }

    let _ = writeln!(out);
    if r.steps.is_empty() {
        let _ = writeln!(out, "Step times: none recorded in this session");
    } else {
        let _ = writeln!(out, "Step times:");
        for s in &r.steps {
            let _ = writeln!(out, "  {}: {}", s.step, format_minutes(s.minutes));
        }
    }

    let _ = writeln!(out);
    let _ = writeln!(out, "Found trips: {}", r.trips.len());
    for t in &r.trips {
        let cam_word = if t.cameras.len() == 1 {
            "camera"
        } else {
            "cameras"
        };
        let cam_part = if t.cameras.is_empty() {
            format!("0 cameras, {} no camera", t.no_camera)
        } else {
            let per_cam: Vec<String> = t.cameras.iter().map(usize::to_string).collect();
            if t.no_camera > 0 {
                format!(
                    "{} {} ({}), {} no camera",
                    t.cameras.len(),
                    cam_word,
                    per_cam.join(", "),
                    t.no_camera
                )
            } else {
                format!("{} {} ({})", t.cameras.len(), cam_word, per_cam.join(", "))
            }
        };
        let _ =
            writeln!(
            out,
            "  Trip {}: {} days, {} empty days, {} located, {} unlocated, {} by file time, {}{}",
            t.number, t.days, t.empty_days, t.located, t.unlocated, t.file_time, cam_part,
            if t.not_a_trip { ", not a trip" } else { "" }
        );
    }
    out
}

/// Format a duration for tests and display.
#[cfg(test)]
fn format_duration(d: std::time::Duration) -> String {
    format_minutes(d.as_secs_f64() / 60.0)
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    #[test]
    fn minutes_format_cleanly() {
        assert_eq!(format_duration(Duration::from_secs(6)), "0.10 min");
        assert_eq!(format_duration(Duration::from_secs(150)), "2.5 min");
    }
}
