//! `info`: facts from a clone, the activity verdict, GitHub `Link` paging.
mod common;
use code_sync::config::{Activity, Repo};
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
    assert_eq!(f.remote_subject.as_deref(), Some("b.txt"), "level");

    // upstream moves: the remote commit follows after a fetch, the local one stays
    commit(&up, "d.txt", "four");
    git(&up, &["push", "-q"]);
    git::fetch(&dest).unwrap();
    let f = info::local(&dest, Activity::default());
    assert_eq!(f.last_subject.as_deref(), Some("b.txt"));
    assert_eq!(f.remote_subject.as_deref(), Some("d.txt"));
    assert_ne!(f.remote_hash, f.last_hash);
    // no upstream (detached HEAD): none
    git(&dest, &["checkout", "-q", "--detach"]);
    assert!(git::upstream_commit(&dest).is_none());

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

#[test]
fn rows_carry_the_same_numbers_for_every_repo() {
    // nothing known (not cloned, no GitHub): every row still prints, so `4.2` stays `4.2`
    let r = Repo::new("a", "https://github.com/o/a", "o/a");
    let mut e = info::Entry {
        r: &r,
        no: 1,
        workspace: "ws",
        dir: std::path::Path::new("/x/a"),
        cloned: false,
        status: None,
        facts: None,
        github: None,
        github_loading: false,
        act: Activity::default(),
    };
    let text = info::text(e.rows());
    let has = |text: &[String], l: &str| assert!(text.iter().any(|x| x == l), "{l}\n{text:#?}");
    has(&text, "  1.1  no.             1");
    has(&text, "  1.2  name            a");
    has(&text, "  1.3  description     -");
    assert!(
        !text.iter().any(|x| x.contains("  error ")),
        "no error row without an error\n{text:#?}"
    );
    has(&text, "  4.2  remote commit   -");
    has(&text, "  6.3  on_dirty        (not decided)");
    has(&text, "       not fetched");
    let div = text.iter().find(|l| l.contains("4. commits")).unwrap();
    assert!(
        div.starts_with("----- 4. commits ---") && div.len() == 62,
        "{div}"
    );
    assert_eq!(text[0], "", "a blank line before every divider");

    let g = Ok(github::RepoInfo {
        stargazers_count: 7,
        ..Default::default()
    });
    e.github = Some(&g);
    let text = info::text(e.rows());
    has(&text, "  7.1  stars           7");
    has(&text, "  7.10 license         -");
    // a URL outside the workspace: fewer sections, the numbers they have everywhere
    let text = info::text(info::only(e.rows(), &["repo", "activity", "github"]));
    has(
        &text,
        "  2.2  thresholds      active <= 90 days, quiet <= 365 days",
    );
    has(&text, "  7.1  stars           7");
    assert!(!text.iter().any(|l| l.contains("state")), "{text:#?}");
}

#[test]
fn owner_rows_count_the_listing_and_the_group() {
    use code_sync::config::{Group, Kind};
    use code_sync::github::{OwnerInfo, parse_repos};
    let json = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/repos.json"
    ))
    .unwrap();
    let o = Ok(OwnerInfo {
        login: "ariva".into(),
        kind: "Organization".into(),
        followers: 3,
        created_at: Some("2015-03-02T00:00:00Z".into()),
        repos: parse_repos(&json).unwrap(),
        ..Default::default()
    });
    let url = "https://github.com/ariva";
    let text = info::text(info::owner_rows(
        url,
        Some(&o),
        false,
        None,
        Activity::default(),
        "ws",
    ));
    let has = |l: &str| assert!(text.iter().any(|x| x.contains(l)), "{l}\n{text:#?}");
    has("----- 1. owner ");
    has("  1.1  url             https://github.com/ariva");
    has("  1.2  kind            organization");
    has("  1.4  created         2015-03-02 (");
    has("  1.5  followers       3 followers, 0 following");
    has("----- 2. listing ");
    has("  2.1  repos           4 listed");
    has("  2.2  sources         2 (not a fork, not archived)");
    has("  2.3  forks           1");
    has("  2.4  archived        1");
    has("  2.5  activity        ");
    has("----- 3. workspace ");
    has("       not in workspace ws");
    // with the group: recorded / sync / hidden counts and what the listing has that it does not
    let mut g = Group {
        url: url.into(),
        kind: Kind::GithubOrg,
        listed_at: None,
        filters: None,
        removed: vec!["old".into()],
        repos: vec![Repo::new(
            "tools-procs",
            "https://github.com/ariva/tools-procs",
            "ariva/tools-procs",
        )],
    };
    g.repos[0].sync = false;
    let text = info::text(info::owner_rows(
        url,
        Some(&o),
        false,
        Some(&g),
        Activity::default(),
        "ws",
    ));
    let has = |l: &str| assert!(text.iter().any(|x| x.contains(l)), "{l}\n{text:#?}");
    has("  3.2  group           github-org");
    has("  3.3  repos           1 recorded, 0 with sync on");
    has("  3.5  hidden          1 removed");
    has("  3.8  not recorded    2 listed but neither recorded nor removed");
    // loading: the owner section says so, the workspace section still prints
    let text = info::text(info::owner_rows(
        url,
        None,
        true,
        None,
        Activity::default(),
        "ws",
    ));
    assert!(text.iter().any(|x| x.contains("loading...")), "{text:#?}");
}
