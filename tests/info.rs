//! `info`: facts from a clone, the activity verdict, GitHub `Link` paging.
mod common;
use code_sync::config::Activity;
use code_sync::{git, github, info};
use common::*;

#[test]
fn span_and_verdict() {
    assert_eq!(info::span(0), "today");
    assert_eq!(info::span(1), "yesterday");
    assert_eq!(info::span(12), "12 days");
    assert_eq!(info::span(100), "3 months");
    assert_eq!(info::span(365), "1 years");
    assert_eq!(info::span(365 * 3 + 190), "3 years 6 months");
    let act = Activity::default();
    assert_eq!(
        info::verdict(true, Some("2026-01-01T00:00:00Z"), act),
        "archived"
    );
    assert_eq!(info::verdict(false, None, act), "unknown");
    assert_eq!(info::verdict(false, Some("garbage"), act), "unknown");
    let now = jiff::Timestamp::now();
    let ago = |days: i64| {
        (now - jiff::Span::new().hours(days * 24))
            .strftime("%Y-%m-%dT%H:%M:%SZ")
            .to_string()
    };
    assert_eq!(info::verdict(false, Some(&ago(10)), act), "active");
    assert_eq!(info::verdict(false, Some(&ago(200)), act), "quiet");
    assert_eq!(info::verdict(false, Some(&ago(800)), act), "stale");
    // thresholds come from the settings
    let tight = Activity {
        active_days: 5,
        quiet_days: 20,
    };
    assert_eq!(info::verdict(false, Some(&ago(10)), tight), "quiet");
    assert_eq!(info::verdict(false, Some(&ago(30)), tight), "stale");
    assert_eq!(info::days_since(&ago(10)), Some(10));
    // git's `%cI` carries an offset
    assert!(info::days_since("2026-01-01T12:00:00+02:00").is_some());
    assert!(info::when(Some(&ago(3))).ends_with("(3 days ago)"));
    assert_eq!(info::when(None), "-");
    let line = info::verdict_line(false, Some(&ago(2)), Some(7), act);
    assert_eq!(line, "active (7 commits in 90 days, last push 2 days ago)");
    assert_eq!(info::verdict_line(false, None, None, act), "unknown");
}

#[test]
fn facts_from_a_clone() {
    let tmp = tempfile::tempdir().unwrap();
    let (bare, up) = remote(tmp.path());
    commit(&up, "b.txt", "two");
    git(&up, &["checkout", "-q", "-b", "feature"]);
    commit(&up, "c.txt", "three");
    git(&up, &["push", "-q", "origin", "feature"]);
    git(&up, &["checkout", "-q", "main"]);
    git(&up, &["push", "-q"]);
    let dest = tmp.path().join("clone");
    git::clone(bare.to_str().unwrap(), &dest, 0).unwrap();

    let c = git::last_commit(&dest).unwrap();
    assert_eq!(c.subject, "b.txt");
    assert_eq!(c.hash.len(), 7);
    assert!(c.date.starts_with("20"), "{}", c.date);
    assert_eq!(git::commit_count(&dest, None), Some(2));
    assert_eq!(git::commit_count(&dest, Some(30)), Some(2));
    assert_eq!(git::author_count(&dest), Some(1));
    assert!(git::first_commit_date(&dest).is_some());
    assert_eq!(
        git::branch_counts(&dest),
        (1, 2),
        "main local; main + feature remote"
    );
    assert_eq!(git::submodule_status(&dest), git::Submodules::default());

    let f = info::local(&dest, Activity::default());
    assert_eq!(f.commits, Some(2));
    assert_eq!(f.recent, Some(2));
    assert_eq!(f.last_subject.as_deref(), Some("b.txt"));
    assert_eq!((f.branches_local, f.branches_remote), (1, 2));

    // not a clone: nothing, no panic
    let empty = tmp.path().join("plain");
    std::fs::create_dir_all(&empty).unwrap();
    assert!(git::last_commit(&empty).is_none());
    assert_eq!(git::branch_counts(&empty), (0, 0));
}

#[test]
fn github_last_page() {
    let link = r#"<https://api.github.com/repositories/1/commits?per_page=1&page=2>; rel="next", <https://api.github.com/repositories/1/commits?per_page=1&page=2304>; rel="last""#;
    assert_eq!(github::last_page(link), Some(2304));
    assert_eq!(
        github::last_page(r#"<https://x/a?page=3&per_page=1>; rel="last""#),
        Some(3)
    );
    assert_eq!(
        github::last_page(r#"<https://x/a?per_page=1&page=2>; rel="next""#),
        None
    );
    assert_eq!(github::last_page(""), None);
}
