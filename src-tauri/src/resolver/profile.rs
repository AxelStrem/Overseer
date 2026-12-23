//! Where the time of a working out went, told when profiling is asked for.

use crate::marks;
use crate::types::OverseerValue;

/// Per-formula timing, aggregated by formula text. Enabled with OVERSEER_PROFILE=1.
///
/// Wall-clock totals said the evaluator was slow but not which formulas cost the time, and
/// the two documents that hurt most differ by 14x per pass at identical node counts - so the
/// cost is in what the formulas do, not how many nodes there are.
static PROFILE_FORMULAS: std::sync::LazyLock<
    std::sync::Mutex<std::collections::HashMap<String, (u64, f64)>>,
> = std::sync::LazyLock::new(|| std::sync::Mutex::new(std::collections::HashMap::new()));

pub fn profile_enabled() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var("OVERSEER_PROFILE").is_ok())
}

pub(super) fn profile_record_formula(src: &str, elapsed: std::time::Duration) {
    if !profile_enabled() {
        return;
    }
    if let Ok(mut map) = PROFILE_FORMULAS.lock() {
        let entry = map.entry(src.to_string()).or_insert((0, 0.0));
        entry.0 += 1;
        entry.1 += elapsed.as_secs_f64() * 1000.0;
    }
}

/// What a pass changed, with OVERSEER_PROFILE=1: every value that came out different from what it
/// held when the pass began.
///
/// A pass after the first changes only what the first could not finish, so what it moved is the
/// list of chains still a step behind - which is the question every attempt at fewer passes has
/// turned on, and which a count of passes cannot answer.
static PROFILE_MOVED: std::sync::LazyLock<std::sync::Mutex<Vec<String>>> =
    std::sync::LazyLock::new(|| std::sync::Mutex::new(Vec::new()));

pub(super) fn profile_note_moved(path: &[String], key: &str, was: Option<&OverseerValue>, now: &OverseerValue) {
    if !profile_enabled() {
        return;
    }
    if let Ok(mut moved) = PROFILE_MOVED.lock() {
        let short = |v: String| v.chars().take(40).collect::<String>();
        moved.push(format!(
            "{}#{}  {} -> {}",
            path.join("/"),
            key,
            short(format!("{:?}", was)),
            short(format!("{:?}", now))
        ));
    }
}

/// Say what the pass just finished moved, by field and value, and forget it.
pub(super) fn profile_report_moved(pass: usize) {
    if !profile_enabled() {
        return;
    }
    let Ok(mut moved) = PROFILE_MOVED.lock() else { return };
    if pass > 1 && !moved.is_empty() {
        let mut by_field: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
        for key in moved.iter() {
            let key = key.split("  ").next().unwrap_or(key);
            let field = key.rsplit('/').next().unwrap_or(key).to_string();
            *by_field.entry(field).or_insert(0) += 1;
        }
        let mut rows: Vec<(String, usize)> = by_field.into_iter().collect();
        rows.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
        let shown: Vec<String> = rows.iter().take(12).map(|(f, n)| format!("{} x{}", f, n)).collect();
        eprintln!("[PROFILE]   moved {} values: {}", moved.len(), shown.join(", "));
        for key in moved.iter().filter(|k| !k.contains(marks::TEMPLATE_PREFIX)).take(8) {
            eprintln!("[PROFILE]     e.g. {}", key);
        }
    }
    moved.clear();
}

/// Report the most expensive formulas and clear the tally.
pub fn profile_report_formulas(label: &str) {
    if !profile_enabled() {
        return;
    }
    if let Ok(mut map) = PROFILE_FORMULAS.lock() {
        let mut rows: Vec<(String, u64, f64)> =
            map.iter().map(|(k, (n, ms))| (k.clone(), *n, *ms)).collect();
        rows.sort_by(|a, b| b.2.partial_cmp(&a.2).unwrap_or(std::cmp::Ordering::Equal));
        let total: f64 = rows.iter().map(|r| r.2).sum();
        eprintln!("[PROFILE] {}: {:.1} ms across {} distinct formulas", label, total, rows.len());
        for (src, count, ms) in rows.iter().take(8) {
            // On one line, since a formula written over several would break the report up.
            let shown: String = src.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(76).collect();
            eprintln!(
                "[PROFILE]   {:>8.1} ms  {:>5} calls  {:>6.3} ms/call  {}",
                ms, count, ms / *count as f64, shown
            );
        }
        map.clear();
    }
}
