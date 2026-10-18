//! `faq`: docs/FAQ.md parsed into rows, numbered in order, filtered by words.
use code_sync::faq::{entries, find};

#[test]
fn faq_rows_are_numbered_in_document_order() {
    let rows = entries();
    assert!(rows.len() >= 30, "{}", rows.len());
    let mut section = 0;
    let mut item = 0;
    for r in &rows {
        let (s, i) = r.number.split_once('.').expect(&r.number);
        let (s, i): (usize, usize) = (s.parse().unwrap(), i.parse().unwrap());
        if s != section {
            assert_eq!((s, i), (section + 1, 1), "{}", r.number);
            section = s;
        } else {
            assert_eq!(i, item + 1, "{}", r.number);
        }
        item = i;
        assert!(r.section.starts_with(&format!("{s}. ")), "{:?}", r.section);
        assert!(
            !r.question.is_empty() && !r.answer.is_empty(),
            "{}",
            r.number
        );
        assert!(!r.answer.contains('`'), "{}", r.answer);
        assert!(
            r.more.starts_with("USAGE.md#") || r.more.starts_with("../README.md#"),
            "{}: {}",
            r.number,
            r.more
        );
    }
}

#[test]
fn faq_filter_matches_every_word_in_number_question_or_answer() {
    let token = find(&["TOKEN".into()]);
    assert!(
        !token.is_empty()
            && token.iter().all(|r| {
                format!("{} {}", r.question, r.answer)
                    .to_lowercase()
                    .contains("token")
            })
    );
    let one = find(&["2.3".into()]);
    assert_eq!(one.len(), 1, "{one:?}");
    assert_eq!(one[0].number, "2.3");
    assert!(find(&["unicorn".into()]).is_empty());
    let two = find(&["move".into(), "disk".into()]);
    assert_eq!(two.len(), 1, "{two:?}");
    // `\|` in the document is a literal bar in the answer
    let bar = find(&["completions".into(), "fish".into()]);
    assert!(
        bar.iter().any(|r| r.answer.contains("bash|zsh|fish")),
        "{bar:?}"
    );
}
