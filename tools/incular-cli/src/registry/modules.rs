//! Declaring modules in Rust source by editing its text, so that comments
//! and formatting stay as they are.

/// A new component directory's `mod.rs`.
pub const NEW_FILE: &str = "\
//! Components from the Incular registry. They are yours: change them freely.

// Nothing uses every part of every component.
#![allow(dead_code)]
";

/// Whether `source` declares `module` at the top level, inline or in a file.
#[must_use]
pub fn declares(source: &str, module: &str) -> bool {
    source
        .lines()
        .filter_map(declared)
        .any(|name| name == module)
}

/// The module a top-level line declares. Items inside others are indented.
fn declared(line: &str) -> Option<&str> {
    let line = match line.strip_prefix("pub") {
        Some(rest) => {
            let rest = rest.trim_start();
            match rest.strip_prefix('(') {
                Some(scoped) => scoped.split_once(')')?.1.trim_start(),
                None => rest,
            }
        }
        None => line,
    };
    let rest = line.strip_prefix("mod ")?.trim_start();
    let end = rest.find(|c: char| !c.is_alphanumeric() && c != '_')?;
    let (name, rest) = rest.split_at(end);
    rest.trim_start().starts_with([';', '{']).then_some(name)
}

/// `source` with `<keyword> <module>;`, in alphabetical order with the
/// modules already there as `rustfmt` wants, or before the first item.
/// `None` when that place is not certain.
#[must_use]
pub fn insert(source: &str, keyword: &str, module: &str) -> Option<String> {
    let newline = if source.contains("\r\n") {
        "\r\n"
    } else {
        "\n"
    };
    let lines: Vec<&str> = source.lines().collect();
    let in_files: Vec<(usize, &str)> = lines
        .iter()
        .enumerate()
        .filter(|(_, line)| line.trim_end().ends_with(';'))
        .filter_map(|(index, line)| Some((index, declared(line)?)))
        .collect();
    let declaration = format!("{keyword} {module};");
    let (at, inserted) = match (
        in_files.iter().find(|(_, name)| *name > module),
        in_files.last(),
    ) {
        (Some(&(next, _)), _) => (start_of_item(&lines, next), vec![declaration]),
        (None, Some(&(last, _))) => (last + 1, vec![declaration]),
        (None, None) => {
            let at = end_of_header(&lines)?;
            let mut inserted = vec![declaration];
            if at > 0 && !lines[at - 1].trim().is_empty() {
                inserted.insert(0, String::new());
            }
            if at < lines.len() {
                inserted.push(String::new());
            }
            (at, inserted)
        }
    };
    let mut result: Vec<&str> = lines[..at].to_vec();
    result.extend(inserted.iter().map(String::as_str));
    result.extend(&lines[at..]);
    Some(result.join(newline) + newline)
}

/// The first line of the item at `line`, with its comments and attributes.
fn start_of_item(lines: &[&str], line: usize) -> usize {
    let above = lines[..line].iter().rev();
    line - above
        .take_while(|line| {
            let own_comment = line.starts_with("//") && !line.starts_with("//!");
            line.starts_with("#[") || own_comment
        })
        .count()
}

/// The first line after inner documentation, inner attributes and the
/// comments among them. A comment right above an item belongs to the item.
fn end_of_header(lines: &[&str]) -> Option<usize> {
    let mut index = 0;
    while let Some(line) = lines.get(index) {
        if line.starts_with("/*") {
            return None;
        }
        if line.starts_with("#![") {
            // An attribute can span lines.
            index += lines[index..]
                .iter()
                .position(|line| line.trim_end().ends_with(']'))?;
        } else if !line.trim().is_empty() && !line.starts_with("//") {
            break;
        }
        index += 1;
    }
    Some(start_of_item(lines, index))
}
