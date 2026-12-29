//! VokalEdit changelog generator.
//!
//! Builds a bilingual (English + Türkçe) release section from git history and
//! writes the same text to CHANGELOG.md and to the release body file.
//!
//! Usage:
//!   rustc --edition 2021 -O ci/changelog.rs -o /tmp/vokaledit-changelog
//!   /tmp/vokaledit-changelog --tag v0.1.78 --changelog CHANGELOG.md \
//!       --notes release-notes-section.md --repo .
//!   /tmp/vokaledit-changelog --tag v0.1.78 --dry-run --repo .
//!
//! No external crates. Tests: rustc --edition 2021 --test ci/changelog.rs

use std::env;
use std::fs;
use std::path::PathBuf;
use std::process::{Command, ExitCode};
use std::time::{SystemTime, UNIX_EPOCH};

const REPO_URL: &str = "https://github.com/QuityRolled/VokalEdit";
const RECORD_SEP: char = '\u{1e}';
const FIELD_SEP: char = '\u{1f}';

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Section {
    Added,
    Changed,
    Fixed,
    Performance,
    Other,
}

impl Section {
    const ALL: [Section; 5] = [
        Section::Added,
        Section::Changed,
        Section::Fixed,
        Section::Performance,
        Section::Other,
    ];

    fn english(self) -> &'static str {
        match self {
            Section::Added => "Added",
            Section::Changed => "Changed",
            Section::Fixed => "Fixed",
            Section::Performance => "Performance",
            Section::Other => "Other",
        }
    }

    fn turkish(self) -> &'static str {
        match self {
            Section::Added => "Eklenen",
            Section::Changed => "Değişenler",
            Section::Fixed => "Düzeltmeler",
            Section::Performance => "Performans",
            Section::Other => "Diğer",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Commit {
    sha: String,
    subject: String,
    english: String,
    turkish: String,
    section: Section,
}

/// Split one git record (sha, parents, subject, body) into fields.
/// Returns None for skipped commits: merges and CI release commits.
fn parse_record(record: &str) -> Option<Commit> {
    let mut fields = record.splitn(4, FIELD_SEP);
    let sha = fields.next().unwrap_or("").trim().to_string();
    let parents = fields.next().unwrap_or("").trim();
    let subject = fields.next().unwrap_or("").trim().to_string();
    let body = fields.next().unwrap_or("");

    if sha.is_empty() || subject.is_empty() {
        return None;
    }
    // Merge commits have two or more parents.
    if parents.split_whitespace().count() > 1 {
        return None;
    }
    if is_ci_release_commit(&subject) || subject.to_ascii_lowercase().contains("[no-release]") {
        return None;
    }

    let (kind, cleaned) = split_conventional(&subject);
    let section = classify(kind.as_deref());
    let english = capitalize(&cleaned);
    let turkish = tr_trailer(body).unwrap_or_else(|| english.clone());
    Some(Commit {
        sha,
        subject,
        english,
        turkish,
        section,
    })
}

fn is_ci_release_commit(subject: &str) -> bool {
    let lower = subject.to_ascii_lowercase();
    lower.starts_with("update changelog for ")
        || lower.starts_with("chore: trigger ci build")
        || lower.starts_with("ci: apply ")
}

/// Extract the Turkish one-liner from a `TR:` trailer line in the body.
fn tr_trailer(body: &str) -> Option<String> {
    let mut found = None;
    for line in body.lines() {
        let trimmed = line.trim();
        if let Some(rest) = trimmed.strip_prefix("TR:") {
            let value = rest.trim();
            if !value.is_empty() {
                found = Some(value.to_string());
            }
        }
    }
    found
}

/// Split `type(scope)!: summary` into the type and the summary.
/// Subjects without a conventional prefix return (None, subject).
fn split_conventional(subject: &str) -> (Option<String>, String) {
    let Some(colon) = subject.find(':') else {
        return (None, subject.trim().to_string());
    };
    let head = &subject[..colon];
    let summary = subject[colon + 1..].trim();
    if summary.is_empty() {
        return (None, subject.trim().to_string());
    }
    let mut head = head.trim();
    if let Some(stripped) = head.strip_suffix('!') {
        head = stripped;
    }
    let (kind, scope_ok) = match head.find('(') {
        Some(open) => {
            let kind = &head[..open];
            let scope = &head[open + 1..];
            let closed = scope.strip_suffix(')').unwrap_or("");
            (kind, !closed.is_empty() && !closed.contains('('))
        }
        None => (head, true),
    };
    let kind_ok = !kind.is_empty()
        && kind
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-');
    if scope_ok && kind_ok {
        (Some(kind.to_ascii_lowercase()), summary.to_string())
    } else {
        (None, subject.trim().to_string())
    }
}

fn classify(kind: Option<&str>) -> Section {
    match kind {
        Some("feat") | Some("feature") | Some("add") => Section::Added,
        Some("fix") | Some("bugfix") | Some("hotfix") => Section::Fixed,
        Some("perf") => Section::Performance,
        Some("refactor") | Some("docs") | Some("chore") | Some("ci") | Some("build")
        | Some("test") | Some("style") | Some("revert") => Section::Changed,
        _ => Section::Other,
    }
}

fn capitalize(text: &str) -> String {
    let mut chars = text.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
        None => String::new(),
    }
}

fn parse_commits(log: &str) -> Vec<Commit> {
    log.split(RECORD_SEP).filter_map(parse_record).collect()
}

/// Render the version section. Same string goes into CHANGELOG.md and the
/// release body file.
fn render_section(tag: &str, date: &str, commits: &[Commit]) -> String {
    let mut out = String::new();
    out.push_str(&format!("## [{tag}] - {date}\n\n"));
    out.push_str(&format!(
        "Release: [{tag}]({REPO_URL}/releases/tag/{tag})\n\n"
    ));

    if commits.is_empty() {
        out.push_str("### English\n\n- No commits since the previous release.\n\n");
        out.push_str("### Türkçe\n\n- Önceki sürümden bu yana commit yok.\n");
        return out;
    }

    out.push_str("### English\n\n");
    for section in Section::ALL {
        let items: Vec<&Commit> = commits.iter().filter(|c| c.section == section).collect();
        if items.is_empty() {
            continue;
        }
        out.push_str(&format!("#### {}\n\n", section.english()));
        for commit in items {
            out.push_str(&format!("- {}\n", commit.english));
        }
        out.push('\n');
    }

    out.push_str("### Türkçe\n\n");
    for section in Section::ALL {
        let items: Vec<&Commit> = commits.iter().filter(|c| c.section == section).collect();
        if items.is_empty() {
            continue;
        }
        out.push_str(&format!("#### {}\n\n", section.turkish()));
        for commit in items {
            out.push_str(&format!("- {}\n", commit.turkish));
        }
        out.push('\n');
    }

    out.trim_end().to_string() + "\n"
}

#[derive(Debug, PartialEq, Eq)]
enum ChangelogChange {
    Inserted,
    Replaced,
    Unchanged,
}

fn heading_tag(line: &str) -> Option<&str> {
    let rest = line.strip_prefix("## [")?;
    let end = rest.find(']')?;
    Some(&rest[..end])
}

/// Insert the new section above older version sections but below `[Unreleased]`.
/// If the tag already has a section, replace only that section in place.
fn update_changelog(text: &str, tag: &str, section: &str) -> (String, ChangelogChange) {
    let section = section.trim_end().to_string() + "\n";
    let lines: Vec<&str> = text.lines().collect();

    // Existing section for this tag.
    if let Some(start) = lines.iter().position(|l| heading_tag(l) == Some(tag)) {
        let mut end = lines.len();
        for (i, line) in lines.iter().enumerate().skip(start + 1) {
            if heading_tag(line).is_some() {
                end = i;
                break;
            }
        }
        let mut rebuilt = String::new();
        for line in &lines[..start] {
            rebuilt.push_str(line);
            rebuilt.push('\n');
        }
        rebuilt.push_str(&section);
        if end < lines.len() {
            rebuilt.push('\n');
            for line in &lines[end..] {
                rebuilt.push_str(line);
                rebuilt.push('\n');
            }
        }
        let rebuilt = rebuilt.trim_end().to_string() + "\n";
        let old = text.trim_end().to_string() + "\n";
        if rebuilt == old {
            return (old, ChangelogChange::Unchanged);
        }
        return (rebuilt, ChangelogChange::Replaced);
    }

    // New section: before the first existing version heading.
    let insert_at = lines
        .iter()
        .position(|l| matches!(heading_tag(l), Some(t) if t.starts_with('v')));
    let mut rebuilt = String::new();
    match insert_at {
        Some(idx) => {
            for line in &lines[..idx] {
                rebuilt.push_str(line);
                rebuilt.push('\n');
            }
            rebuilt.push_str(&section);
            rebuilt.push('\n');
            for line in &lines[idx..] {
                rebuilt.push_str(line);
                rebuilt.push('\n');
            }
            (rebuilt.trim_end().to_string() + "\n", ChangelogChange::Inserted)
        }
        None => {
            let base = text.trim_end();
            rebuilt.push_str(base);
            rebuilt.push_str("\n\n");
            rebuilt.push_str(&section);
            (rebuilt, ChangelogChange::Inserted)
        }
    }
}

fn parse_version(tag: &str) -> Option<(u64, u64, u64)> {
    let rest = tag.strip_prefix('v')?;
    let mut parts = rest.split('.');
    let major = parts.next()?.parse().ok()?;
    let minor = parts.next()?.parse().ok()?;
    let patch_part = parts.next()?;
    let digits: String = patch_part.chars().take_while(|c| c.is_ascii_digit()).collect();
    if digits.is_empty() {
        return None;
    }
    let patch = digits.parse().ok()?;
    Some((major, minor, patch))
}

/// Pick the highest `v*` tag whose version is lower than the target tag.
fn previous_tag(tags: &[String], target: &str) -> Option<String> {
    let target_version = parse_version(target)?;
    tags.iter()
        .filter_map(|tag| parse_version(tag).map(|v| (v, tag)))
        .filter(|(v, _)| *v < target_version)
        .max_by_key(|(v, _)| *v)
        .map(|(_, tag)| tag.clone())
}

fn git(repo: &str, args: &[&str]) -> Result<String, String> {
    let output = Command::new("git")
        .arg("-C")
        .arg(repo)
        .args(args)
        .output()
        .map_err(|e| format!("cannot run git: {e}"))?;
    if !output.status.success() {
        return Err(format!(
            "git {} failed: {}",
            args.join(" "),
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    String::from_utf8(output.stdout).map_err(|e| format!("git output is not UTF-8: {e}"))
}

fn load_commits(repo: &str, tag: &str) -> Result<(Vec<Commit>, Option<String>), String> {
    let tag_output = git(repo, &["tag", "--list", "v*"])?;
    let tags: Vec<String> = tag_output
        .lines()
        .map(|l| l.trim().to_string())
        .filter(|l| !l.is_empty())
        .collect();
    let previous = previous_tag(&tags, tag);
    let range = match &previous {
        Some(prev) => format!("{prev}..HEAD"),
        None => "HEAD".to_string(),
    };
    let format_arg = "--format=%H%x1f%P%x1f%s%x1f%b%x1e";
    let log = git(repo, &["log", "--first-parent", format_arg, &range, "--"])?;
    Ok((parse_commits(&log), previous))
}

fn today_utc() -> String {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    let days = secs.div_euclid(86_400);
    // Civil date from days since 1970-01-01 (Howard Hinnant's algorithm).
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let mut y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    if m <= 2 {
        y += 1;
    }
    format!("{y:04}-{m:02}-{d:02}")
}

fn valid_date(date: &str) -> bool {
    let bytes = date.as_bytes();
    if bytes.len() != 10 || bytes[4] != b'-' || bytes[7] != b'-' {
        return false;
    }
    bytes
        .iter()
        .enumerate()
        .all(|(i, b)| i == 4 || i == 7 || b.is_ascii_digit())
}

struct Options {
    tag: String,
    date: String,
    changelog: PathBuf,
    notes: PathBuf,
    repo: String,
    dry_run: bool,
}

fn parse_args(args: &[String]) -> Result<Options, String> {
    let mut tag = None;
    let mut date = None;
    let mut changelog = PathBuf::from("CHANGELOG.md");
    let mut notes = PathBuf::from("release-notes-section.md");
    let mut repo = ".".to_string();
    let mut dry_run = false;
    let mut i = 0;
    while i < args.len() {
        let arg = args[i].as_str();
        let mut value = |name: &str| -> Result<String, String> {
            i += 1;
            args.get(i)
                .cloned()
                .ok_or_else(|| format!("{name} needs a value"))
        };
        match arg {
            "--tag" => tag = Some(value("--tag")?),
            "--date" => date = Some(value("--date")?),
            "--changelog" => changelog = PathBuf::from(value("--changelog")?),
            "--notes" => notes = PathBuf::from(value("--notes")?),
            "--repo" => repo = value("--repo")?,
            "--dry-run" => dry_run = true,
            "--help" | "-h" => {
                println!(
                    "changelog --tag vX.Y.Z [--date YYYY-MM-DD] [--changelog CHANGELOG.md] \
                     [--notes release-notes-section.md] [--repo .] [--dry-run]"
                );
                std::process::exit(0);
            }
            other => return Err(format!("unknown argument: {other}")),
        }
        i += 1;
    }
    let tag = tag.ok_or("--tag is required")?;
    if !tag.starts_with('v') || parse_version(&tag).is_none() {
        return Err(format!("--tag must look like vX.Y.Z (got '{tag}')"));
    }
    let date = date.unwrap_or_else(today_utc);
    if !valid_date(&date) {
        return Err(format!("--date must be YYYY-MM-DD (got '{date}')"));
    }
    Ok(Options {
        tag,
        date,
        changelog,
        notes,
        repo,
        dry_run,
    })
}

fn run(opts: &Options) -> Result<(), String> {
    let (commits, previous) = load_commits(&opts.repo, &opts.tag)?;
    match &previous {
        Some(prev) => eprintln!("changelog: {} commits since {prev}", commits.len()),
        None => eprintln!(
            "changelog: no previous v* tag before {}; using full history ({} commits)",
            opts.tag,
            commits.len()
        ),
    }

    let mut missing = Vec::new();
    for commit in &commits {
        if !has_tr_trailer(&commit.sha, &opts.repo) {
            missing.push(commit);
        }
    }
    if !missing.is_empty() {
        eprintln!(
            "changelog: WARNING: {} commit(s) have no TR: trailer; the English line is used in the Turkish block:",
            missing.len()
        );
        for commit in &missing {
            eprintln!("  {} {}", &commit.sha[..7.min(commit.sha.len())], commit.subject);
        }
    }

    for commit in &commits {
        if commit.section == Section::Other {
            eprintln!(
                "changelog: commit without a conventional prefix is listed under Other: {} {}",
                &commit.sha[..7.min(commit.sha.len())],
                commit.subject
            );
        }
    }

    let section = render_section(&opts.tag, &opts.date, &commits);

    if opts.dry_run {
        print!("{section}");
        return Ok(());
    }

    let existing = match fs::read_to_string(&opts.changelog) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            "# Değişiklik Kaydı\n\nBu dosya VokalEdit sürümlerindeki değişiklikleri listeler.\n"
                .to_string()
        }
        Err(e) => return Err(format!("cannot read {}: {e}", opts.changelog.display())),
    };
    let (updated, change) = update_changelog(&existing, &opts.tag, &section);
    match change {
        ChangelogChange::Unchanged => {
            eprintln!("changelog: {} already has the current section", opts.changelog.display())
        }
        ChangelogChange::Inserted => {
            fs::write(&opts.changelog, &updated)
                .map_err(|e| format!("cannot write {}: {e}", opts.changelog.display()))?;
            eprintln!("changelog: inserted {}", opts.tag);
        }
        ChangelogChange::Replaced => {
            fs::write(&opts.changelog, &updated)
                .map_err(|e| format!("cannot write {}: {e}", opts.changelog.display()))?;
            eprintln!("changelog: replaced section {}", opts.tag);
        }
    }
    // The release body file is always rewritten so it matches the section.
    fs::write(&opts.notes, &section)
        .map_err(|e| format!("cannot write {}: {e}", opts.notes.display()))?;
    eprintln!("changelog: wrote {}", opts.notes.display());
    Ok(())
}

fn has_tr_trailer(sha: &str, repo: &str) -> bool {
    let output = Command::new("git")
        .arg("-C")
        .arg(repo)
        .args(["show", "-s", "--format=%b", sha])
        .output();
    match output {
        Ok(out) if out.status.success() => {
            tr_trailer(&String::from_utf8_lossy(&out.stdout)).is_some()
        }
        _ => false,
    }
}

fn main() -> ExitCode {
    let args: Vec<String> = env::args().skip(1).collect();
    let opts = match parse_args(&args) {
        Ok(opts) => opts,
        Err(e) => {
            eprintln!("changelog: error: {e}");
            return ExitCode::from(2);
        }
    };
    match run(&opts) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("changelog: error: {e}");
            ExitCode::from(1)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn record(sha: &str, parents: &str, subject: &str, body: &str) -> String {
        format!("{sha}{FIELD_SEP}{parents}{FIELD_SEP}{subject}{FIELD_SEP}{body}{RECORD_SEP}")
    }

    #[test]
    fn parses_subject_type_scope_and_breaking_mark() {
        assert_eq!(
            split_conventional("feat(transport)!: add toggle"),
            (Some("feat".to_string()), "add toggle".to_string())
        );
        assert_eq!(
            split_conventional("fix: keep playhead"),
            (Some("fix".to_string()), "keep playhead".to_string())
        );
        assert_eq!(
            split_conventional("plain subject without prefix"),
            (None, "plain subject without prefix".to_string())
        );
        assert_eq!(
            split_conventional("note: this is not typed? no"),
            (Some("note".to_string()), "this is not typed? no".to_string())
        );
        assert_eq!(
            split_conventional("weird(scope): text"),
            (Some("weird".to_string()), "text".to_string())
        );
    }

    #[test]
    fn extracts_tr_trailer_and_falls_back_to_english() {
        assert_eq!(
            tr_trailer("Some details.\n\nTR: Durdurunca çubuk başa dönmesin\n"),
            Some("Durdurunca çubuk başa dönmesin".to_string())
        );
        assert_eq!(tr_trailer("No trailer here.\n"), None);
        let with = parse_record(&record("aaa", "p1", "feat(ui): add x", "TR: x eklendi\n")).unwrap();
        assert_eq!(with.english, "Add x");
        assert_eq!(with.turkish, "x eklendi");
        let without = parse_record(&record("bbb", "p1", "fix: correct y", "body only\n")).unwrap();
        assert_eq!(without.english, "Correct y");
        assert_eq!(without.turkish, "Correct y");
    }

    #[test]
    fn skips_merges_and_ci_release_commits() {
        let log = [
            record("m1", "p1 p2", "Merge branch 'x'", ""),
            record("r1", "p1", "Update CHANGELOG for v0.1.78 [no-release]", ""),
            record("r2", "p1", "chore: trigger CI build for x [no-release]", ""),
            record("r3", "p1", "ci: apply something [no-release]", ""),
            record("r4", "p1", "chore: record test failure lines [no-release]", "TR: test satırları\n"),
            record("r5", "p1", "fix: diagnostic helper [no-release]", ""),
            record("c1", "p1", "feat: real feature", "TR: gerçek özellik\n"),
        ]
        .concat();
        let commits = parse_commits(&log);
        assert_eq!(commits.len(), 1);
        assert_eq!(commits[0].sha, "c1");
    }

    #[test]
    fn classifies_sections() {
        assert_eq!(classify(Some("feat")), Section::Added);
        assert_eq!(classify(Some("fix")), Section::Fixed);
        assert_eq!(classify(Some("perf")), Section::Performance);
        assert_eq!(classify(Some("refactor")), Section::Changed);
        assert_eq!(classify(Some("docs")), Section::Changed);
        assert_eq!(classify(Some("chore")), Section::Changed);
        assert_eq!(classify(None), Section::Other);
        assert_eq!(classify(Some("unknown")), Section::Other);
    }

    #[test]
    fn keeps_newest_first_order_within_each_section() {
        let log = [
            record("n1", "p", "feat: newest", ""),
            record("n2", "p", "feat: middle", ""),
            record("n3", "p", "feat: oldest", ""),
        ]
        .concat();
        let commits = parse_commits(&log);
        let section = render_section("v1.0.0", "2026-01-02", &commits);
        let pos_newest = section.find("Newest").unwrap();
        let pos_middle = section.find("Middle").unwrap();
        let pos_oldest = section.find("Oldest").unwrap();
        assert!(pos_newest < pos_middle && pos_middle < pos_oldest);
    }

    #[test]
    fn renders_bilingual_sections_with_turkish_headings() {
        let log = [
            record("a", "p", "feat(ui): add toggles", "TR: anahtarlar eklendi\n"),
            record("b", "p", "fix: stop jumping", "TR: zıplama durduruldu\n"),
        ]
        .concat();
        let commits = parse_commits(&log);
        let section = render_section("v1.2.3", "2026-12-26", &commits);
        assert!(section.starts_with("## [v1.2.3] - 2026-12-26\n\nRelease: [v1.2.3](https://github.com/QuityRolled/VokalEdit/releases/tag/v1.2.3)\n"));
        let en = section.find("### English").unwrap();
        let tr = section.find("### Türkçe").unwrap();
        assert!(en < tr);
        assert!(section.contains("#### Added\n\n- Add toggles\n"));
        assert!(section.contains("#### Fixed\n\n- Stop jumping\n"));
        assert!(section.contains("#### Eklenen\n\n- anahtarlar eklendi\n"));
        assert!(section.contains("#### Düzeltmeler\n\n- zıplama durduruldu\n"));
    }

    #[test]
    fn renders_empty_version_in_both_languages() {
        let section = render_section("v2.0.0", "2026-12-26", &[]);
        assert!(section.contains("### English\n\n- No commits since the previous release."));
        assert!(section.contains("### Türkçe\n\n- Önceki sürümden bu yana commit yok."));
    }

    #[test]
    fn picks_previous_tag_below_target() {
        let tags: Vec<String> = ["v0.1.9", "v0.1.10", "v0.1.77", "v0.2.0"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        assert_eq!(previous_tag(&tags, "v0.1.78"), Some("v0.1.77".to_string()));
        assert_eq!(previous_tag(&tags, "v0.1.10"), Some("v0.1.9".to_string()));
        assert_eq!(previous_tag(&tags, "v0.1.1"), None);
        assert_eq!(previous_tag(&tags, "v0.2.0"), Some("v0.1.77".to_string()));
    }

    #[test]
    fn changelog_inserts_above_older_sections_and_replaces_cleanly() {
        let base = "# Değişiklik Kaydı\n\n## [Unreleased]\n\n## [v0.1.77] - 2026-12-25\n\nOld text\n";
        let section = render_section(
            "v0.1.78",
            "2026-12-26",
            &parse_commits(&record("a", "p", "feat: new thing", "")),
        );
        let (once, change) = update_changelog(base, "v0.1.78", &section);
        assert_eq!(change, ChangelogChange::Inserted);
        let unrel = once.find("## [Unreleased]").unwrap();
        let new = once.find("## [v0.1.78]").unwrap();
        let old = once.find("## [v0.1.77]").unwrap();
        assert!(unrel < new && new < old);
        assert!(once.contains("Old text"));

        // Same input again is a no-op.
        let (again, change) = update_changelog(&once, "v0.1.78", &section);
        assert_eq!(change, ChangelogChange::Unchanged);
        assert_eq!(again, once);

        // Changed section replaces only that version's text.
        let other = render_section(
            "v0.1.78",
            "2026-12-27",
            &parse_commits(&record("b", "p", "fix: changed thing", "TR: değişti\n")),
        );
        let (replaced, change) = update_changelog(&once, "v0.1.78", &other);
        assert_eq!(change, ChangelogChange::Replaced);
        assert!(replaced.contains("Changed thing") && replaced.contains("değişti"));
        assert!(!replaced.contains("New thing"));
        assert!(replaced.contains("Old text"));
        assert_eq!(replaced.matches("## [v0.1.78]").count(), 1);
        assert_eq!(replaced.matches("## [v0.1.77]").count(), 1);
    }

    #[test]
    fn changelog_appends_when_no_version_section_exists() {
        let base = "# Değişiklik Kaydı\n";
        let section = render_section("v1.0.0", "2026-12-26", &[]);
        let (updated, change) = update_changelog(base, "v1.0.0", &section);
        assert_eq!(change, ChangelogChange::Inserted);
        assert!(updated.contains("## [v1.0.0] - 2026-12-26"));
    }
}
