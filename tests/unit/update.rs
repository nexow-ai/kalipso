//! Unit tests for `src/footer/update.rs`. Compiled as its `tests` module through the `#[path]` there, so
//! they reach private items.

use super::*;

#[test]
fn only_a_higher_plain_version_is_newer() {
    assert!(newer("v0.6.0", "0.5.0"));
    assert!(newer("v0.5.10", "0.5.9"), "numbers, not text");
    assert!(newer("v1.0.0", "0.99.99"));
    assert!(!newer("v0.5.0", "0.5.0"));
    assert!(!newer("v0.4.9", "0.5.0"));
    assert!(!newer("v0.6.0-rc1", "0.5.0"), "pre-releases aren't offered");
    assert!(!newer("releases", "0.5.0"), "no release yet");
    assert!(!newer("", "0.5.0"));
}

#[test]
fn versions_are_three_plain_numbers_with_or_without_a_v() {
    assert_eq!(version("v1.2.3"), Some([1, 2, 3]));
    assert_eq!(version("1.2.3"), Some([1, 2, 3]), "the v is optional");
    assert_eq!(version("v01.002.0"), Some([1, 2, 0]), "leading zeros read");
    assert_eq!(
        version("v18446744073709551615.0.0"),
        Some([u64::MAX, 0, 0]),
        "as big as a number gets"
    );
    for odd in [
        "v1.2",
        "v1",
        "v",
        "1..3",
        "V1.2.3",
        "vv1.2.3",
        " v1.2.3",
        "v1.2.3 ",
        "v1.2.x",
        "v-1.2.3",
        "v1.2.3+build",
        "v18446744073709551616.0.0",
    ] {
        assert_eq!(version(odd), None, "{odd:?} isn't a plain version");
    }
}

#[test]
fn newer_compares_the_major_then_the_minor_then_the_patch() {
    assert!(newer("v2.0.0", "1.99.99"), "the major comes first");
    assert!(newer("v0.10.0", "0.9.99"), "then the minor");
    assert!(newer("v0.9.10", "0.9.9"), "then the patch");
    assert!(!newer("v1.0.0", "1.0.1"), "an older patch isn't");
    assert!(!newer("v1.9.9", "2.0.0"), "an older major isn't");
    assert!(newer("v0.6.0", "v0.5.0"), "this build may carry a v too");
    assert!(
        !newer("v9.9.9", "dev"),
        "a build that isn't a plain version is never offered one"
    );
}

#[test]
fn this_builds_version_is_plain_so_updates_can_be_offered() {
    let current = env!("CARGO_PKG_VERSION");
    assert!(
        version(current).is_some(),
        "{current} must read as a version, or no update would ever be offered"
    );
    assert!(!newer(current, current), "a build isn't newer than itself");
}

#[test]
fn the_answer_file_sits_next_to_the_settings_file() {
    assert_eq!(
        answer_file(Path::new("/x/kalipso/config.json")),
        Path::new("/x/kalipso/update-answered")
    );
}

#[test]
fn an_answer_in_one_tab_stands_for_the_others() {
    let config = crate::test_support::dir("update-answer").join("config.json");
    assert_eq!(last_answer(&config), None, "nothing answered yet");
    answer(&config, "v9.0.0");
    let answered = last_answer(&config).expect("answered");
    assert_eq!(answered.0, "v9.0.0", "the tag as it was written");
    assert!(still_answered(&answered, "v9.0.0"), "a no lasts the hour");
    assert!(
        !still_answered(&answered, "v9.1.0"),
        "a newer release asks again"
    );
    let old = (
        answered.0.clone(),
        answered.1 - Duration::from_secs(60 * 60),
    );
    assert!(
        !still_answered(&old, "v9.0.0"),
        "the next hourly check asks again"
    );
}

#[test]
fn a_new_answer_replaces_the_one_before() {
    let config = crate::test_support::dir("update-answer-again").join("config.json");
    answer(&config, "v9.0.0");
    answer(&config, "v9.1.0");
    let answered = last_answer(&config).expect("answered");
    assert_eq!(answered.0, "v9.1.0", "only the last answer is kept");
    assert!(!still_answered(&answered, "v9.0.0"));
    assert!(still_answered(&answered, "v9.1.0"));
}

#[test]
fn an_answer_stands_until_the_hour_is_up() {
    let tag = "v9.0.0".to_owned();
    let now = SystemTime::now();
    let almost = (tag.clone(), now - (EVERY - Duration::from_secs(60)));
    assert!(
        still_answered(&almost, "v9.0.0"),
        "a minute before the next check"
    );
    let past = (tag.clone(), now - (EVERY + Duration::from_secs(60)));
    assert!(!still_answered(&past, "v9.0.0"), "a minute after it");
    let ahead = (tag, now + Duration::from_secs(60 * 60));
    assert!(
        !still_answered(&ahead, "v9.0.0"),
        "an answer dated in the future, as after the clock moved back, asks again"
    );
}

#[test]
fn no_answer_is_kept_without_the_settings_folder() {
    let config = crate::test_support::dir("update-answer-nowhere").join("missing/config.json");
    answer(&config, "v9.0.0");
    assert_eq!(
        last_answer(&config),
        None,
        "the folder isn't made just for the answer"
    );
    assert!(!config.parent().unwrap().exists());
}
