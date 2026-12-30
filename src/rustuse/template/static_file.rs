pub(crate) fn normalized_contents(contents: &str) -> String {
    let mut normalized = contents.replace("\r\n", "\n");

    while normalized.ends_with("\n\n") {
        normalized.pop();
    }

    if !normalized.ends_with('\n') {
        normalized.push('\n');
    }

    normalized
}
