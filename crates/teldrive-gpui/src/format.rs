//! Formatting helpers for file sizes, timestamps, categories, and statuses.

use chrono::{DateTime, Utc};
use teldrive_api::types::{FileCategory, FileEntry, FileKind, JobState};

pub fn format_bytes(bytes: i64) -> String {
    let b = bytes.max(0) as f64;
    const UNITS: [&str; 6] = ["B", "KB", "MB", "GB", "TB", "PB"];
    if b < 1024.0 {
        return format!("{} B", bytes.max(0));
    }
    let mut val = b;
    let mut idx = 0;
    while val >= 1024.0 && idx + 1 < UNITS.len() {
        val /= 1024.0;
        idx += 1;
    }
    if val >= 100.0 {
        format!("{val:.0} {}", UNITS[idx])
    } else if val >= 10.0 {
        format!("{val:.1} {}", UNITS[idx])
    } else {
        format!("{val:.2} {}", UNITS[idx])
    }
}

pub fn format_date(dt: &DateTime<Utc>) -> String {
    dt.format("%b %d, %Y %H:%M").to_string()
}

pub fn format_relative_time(dt: &DateTime<Utc>) -> String {
    let secs = (Utc::now() - *dt).num_seconds();
    if secs < 0 {
        let ahead = -secs;
        if ahead < 60 {
            return format!("in {ahead}s");
        }
        if ahead < 3600 {
            return format!("in {}m", ahead / 60);
        }
        if ahead < 86400 {
            return format!("in {}h", ahead / 3600);
        }
        return format!("in {}d", ahead / 86400);
    }
    if secs < 45 {
        return "just now".to_string();
    }
    if secs < 3600 {
        return format!("{}m ago", secs / 60);
    }
    if secs < 86400 {
        return format!("{}h ago", secs / 3600);
    }
    format!("{}d ago", secs / 86400)
}

pub fn format_duration_secs(secs: i64) -> String {
    let s = secs.max(0);
    if s < 60 {
        return format!("{s}s");
    }
    let m = s / 60;
    let rem_s = s % 60;
    if m < 60 {
        if rem_s == 0 {
            return format!("{m}m");
        }
        return format!("{m}m {rem_s}s");
    }
    let h = m / 60;
    let rem_m = m % 60;
    if rem_m == 0 {
        format!("{h}h")
    } else {
        format!("{h}h {rem_m}m")
    }
}


#[allow(dead_code)]
pub fn file_badge(file: &FileEntry) -> &'static str {
    if file.kind == FileKind::Folder {
        return "DIR";
    }
    match file.mime_type.as_deref().unwrap_or("") {
        m if m.starts_with("video/") => "VID",
        m if m.starts_with("audio/") => "AUD",
        m if m.starts_with("image/") => "IMG",
        m if m.contains("pdf") || m.starts_with("text/") || m.contains("document") => "DOC",
        m if m.contains("zip") || m.contains("tar") || m.contains("gzip") || m.contains("rar") => {
            "ZIP"
        }
        _ => "FILE",
    }
}

pub fn category_label(cat: FileCategory) -> &'static str {
    match cat {
        FileCategory::Video => "Videos",
        FileCategory::Image => "Images",
        FileCategory::Audio => "Audio",
        FileCategory::Document => "Documents",
        FileCategory::Archive => "Archives",
        FileCategory::Other => "Other",
    }
}

pub fn job_state_label(state: JobState) -> &'static str {
    match state {
        JobState::Pending => "Pending",
        JobState::Scheduled => "Scheduled",
        JobState::Available => "Available",
        JobState::Running => "Running",
        JobState::Retryable => "Retryable",
        JobState::Cancelled => "Cancelled",
        JobState::Discarded => "Discarded",
        JobState::Completed => "Completed",
    }
}

pub const ALL_JOB_STATES: [JobState; 8] = [
    JobState::Pending,
    JobState::Scheduled,
    JobState::Available,
    JobState::Running,
    JobState::Retryable,
    JobState::Cancelled,
    JobState::Discarded,
    JobState::Completed,
];
