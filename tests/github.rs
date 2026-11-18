use code_sync::config::{Filters, Group, Kind, State};
use code_sync::github::*;

#[test]
fn parse_urls() {
    let o = parse_url("https://github.com/ariva/").unwrap();
    assert_eq!(
        (o.host.as_str(), o.owner.as_str(), o.repo.as_deref()),
        ("github.com", "ariva", None)
    );
    let r = parse_url("https://github.com/ariva/tools-procs.git").unwrap();
    assert_eq!(r.repo.as_deref(), Some("tools-procs"));
    assert_eq!(r.ssh_url().unwrap(), "git@github.com:ariva/tools-procs.git");
    assert_eq!(r.https_url(), "https://github.com/ariva/tools-procs");
    let s = parse_url("git@github.com:ariva/tools-procs.git").unwrap();
    assert_eq!(s, r);
    let s2 = parse_url("ssh://git@gitlab.com/grp/proj.git").unwrap();
    assert_eq!(
        (s2.host.as_str(), s2.owner.as_str(), s2.repo.as_deref()),
        ("gitlab.com", "grp", Some("proj"))
    );
    assert!(!s2.is_github());
    assert_eq!(
        parse_url("github.com/a/b").unwrap().repo.as_deref(),
        Some("b")
    );
    assert!(parse_url("https://github.com/").is_err());
    assert!(parse_url("https://github.com/a/b/c").is_err());
    assert!(parse_url("nonsense").is_err());
}

#[test]
fn link_header() {
    let l = r#"<https://api.github.com/user/repos?page=3&per_page=100>; rel="next", <https://api.github.com/user/repos?page=50&per_page=100>; rel="last""#;
    assert_eq!(
        next_link(l).unwrap(),
        "https://api.github.com/user/repos?page=3&per_page=100"
    );
    assert!(next_link(r#"<https://x>; rel="prev", <https://y>; rel="first""#).is_none());
}

#[test]
fn fixture_filters_and_merge() {
    let json = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/repos.json"
    ))
    .unwrap();
    let all = parse_repos(&json).unwrap();
    assert_eq!(all.len(), 4);
    assert_eq!(
        apply_filters(all.clone(), Filters::default()).len(),
        2,
        "archived and fork dropped"
    );
    assert_eq!(
        apply_filters(
            all.clone(),
            Filters {
                include_archived: true,
                include_forks: true
            }
        )
        .len(),
        4
    );
    let listed = apply_filters(all, Filters::default());

    let mut g = Group {
        url: "https://github.com/ariva".into(),
        kind: Kind::GithubUser,
        listed_at: None,
        filters: None,
        removed: vec![],
        repos: vec![],
    };
    // `refresh`: the filters decide, except for names offered again (`--removed`) and repos
    // the group already holds (a fork kept by hand under include_forks = false stays, not gone)
    let all_four = parse_repos(&json).unwrap();
    fn names(v: &[ApiRepo]) -> Vec<&str> {
        v.iter().map(|a| a.name.as_str()).collect()
    }
    assert_eq!(
        names(&for_listing(all_four.clone(), Filters::default(), &[], &g)),
        ["tools-procs", "tools-code-sync"]
    );
    assert_eq!(
        names(&for_listing(
            all_four.clone(),
            Filters::default(),
            &["forked".into()],
            &g
        )),
        ["tools-procs", "tools-code-sync", "forked"]
    );
    let mut with_fork = g.clone();
    with_fork.repos.push(code_sync::config::Repo::new(
        "forked",
        "https://github.com/ariva/forked",
        "ariva/forked",
    ));
    assert_eq!(
        names(&for_listing(all_four, Filters::default(), &[], &with_fork)),
        ["tools-procs", "tools-code-sync", "forked"]
    );
    let new = merge_listing(&mut g, &listed, "{host}/{owner}/{repo}", true);
    assert_eq!(new, vec!["tools-procs", "tools-code-sync"]);
    assert_eq!(g.repos[0].path, "github.com/ariva/tools-procs");
    assert_eq!(g.repos[0].description.short, "Process snapshots");
    assert!(g.listed_at.is_some());

    // second listing: one repo gone, one pushed since last sync, one new
    g.repos[0].state = State::UpToDate;
    g.repos[0].updated_at = Some("2026-01-01T00:00:00Z".into());
    let mut again = vec![listed[0].clone()];
    again[0].pushed_at = Some("2026-02-01T00:00:00Z".into());
    let mut extra = listed[1].clone();
    extra.name = "brand-new".into();
    extra.html_url = "https://github.com/ariva/brand-new".into();
    again.push(extra);
    let new = merge_listing(&mut g, &again, "{owner}/{repo}", false);
    assert_eq!(new, vec!["brand-new"]);
    assert_eq!(
        g.repos[0].state,
        State::Behind,
        "pushed_at newer than updated_at"
    );
    assert_eq!(g.repos[1].state, State::Gone);
    assert!(!g.repos[2].sync, "new repos off until picked");
    assert_eq!(g.repos[2].path, "ariva/brand-new");

    // a renamed repo is matched by URL: neither gone nor re-added
    g.repos[0].name = "alt:procs".into();
    assert!(merge_listing(&mut g, &again, "{owner}/{repo}", false).is_empty());
    assert_eq!(g.repos[0].name, "alt:procs");
    assert_eq!(g.repos[0].state, State::Behind);
    assert_eq!(g.repos[0].upstream_name(), "tools-procs");

    // a hand-written description survives the listing
    g.repos[0].description_custom = true;
    g.repos[0].description.short = "mine".into();
    merge_listing(&mut g, &again, "{owner}/{repo}", false);
    assert_eq!(g.repos[0].description.short, "mine");

    // a removed name is skipped by every later listing until taken off the list
    g.repos.retain(|r| r.name != "brand-new");
    g.removed.push("brand-new".into());
    assert!(merge_listing(&mut g, &again, "{owner}/{repo}", false).is_empty());
    assert!(g.repos.iter().all(|r| r.name != "brand-new"));
    g.removed.clear();
    assert_eq!(
        merge_listing(&mut g, &again, "{owner}/{repo}", false),
        vec!["brand-new"]
    );
}

#[test]
fn repo_path_puts_forks_and_archived_in_subfolders() {
    let st = "{owner}/{kind}/{repo}";
    assert_eq!(repo_path(st, "h", "o", "r", false, false), "o/r");
    assert_eq!(repo_path(st, "h", "o", "r", false, true), "o/forks/r");
    assert_eq!(repo_path(st, "h", "o", "r", true, true), "o/archived/r");
    assert_eq!(
        repo_path("{host}/{owner}/{repo}", "h", "o", "r", true, true),
        "h/o/r"
    );
}
