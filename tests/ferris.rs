//! `ferris` command behavior.

mod common;

use common::{CliBinary, run_help, run_success};

#[test]
fn ferris_defaults_to_classic_greeting() {
    let bin = CliBinary::rustuse();
    let stdout = run_success(&bin, &["ferris"]);

    assert_eq!(
        stdout.trim_end(),
        "🦀 Hello from Ferris! Welcome to RustUse."
    );
}

#[test]
fn ferris_prints_friends_greeting() {
    let bin = CliBinary::rustuse();
    let stdout = run_success(&bin, &["ferris", "friends"]);

    assert_eq!(
        stdout.trim_end(),
        "🦀 Hello from Ferris and Friends 🦀🐋🐘! Welcome to RustUse."
    );
}

#[test]
fn ferris_prints_universal_greeting() {
    let bin = CliBinary::rustuse();
    let stdout = run_success(&bin, &["ferris", "universal"]);

    assert_eq!(
        stdout.trim_end(),
        "🦀 One tool. Many languages and ecosystems. Welcome to RustUse."
    );
}

#[test]
fn ferris_prints_translator_greeting() {
    let bin = CliBinary::rustuse();
    let stdout = run_success(&bin, &["ferris", "translator"]);

    assert_eq!(
        stdout.trim_end(),
        "🦀 Ferris is ready to translate across languages, tools, and ecosystems."
    );
}

#[test]
fn ferris_help_lists_greeting_options() {
    let bin = CliBinary::rustuse();
    let stdout = run_help(&bin, &["ferris"]);

    assert!(
        stdout.contains("[GREETING]"),
        "ferris help missing greeting argument:\n{stdout}"
    );
    assert!(
        stdout.contains("classic")
            && stdout.contains("friends")
            && stdout.contains("universal")
            && stdout.contains("translator"),
        "ferris help missing greeting options:\n{stdout}"
    );
}
