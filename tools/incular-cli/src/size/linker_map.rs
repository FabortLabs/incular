//! The list of functions that Windows' linker writes with `/MAP`. A program
//! for Windows holds no names itself.

/// Functions and their addresses in the running program, in no order.
#[derive(Debug, Default, Eq, PartialEq)]
pub struct LinkerMap {
    pub functions: Vec<(u64, String)>,
}

impl LinkerMap {
    /// Reads a map of `link.exe` or `lld-link`. Lines of its other tables have
    /// another shape:
    ///
    /// ```text
    ///  0001:00000010       _RNvC3app4main       0000000140001010 f   app.o
    /// ```
    #[must_use]
    pub fn parse(text: &str) -> Self {
        let functions = text.lines().filter_map(|line| {
            let mut words = line.split_whitespace();
            let (section, offset) = words.next()?.split_once(':')?;
            let name = words.next()?;
            let address = words.next().filter(|address| address.len() == 16)?;
            let is_hex = |text: &str| u32::from_str_radix(text, 16).is_ok();
            if section == "0000" || !is_hex(section) || !is_hex(offset) {
                return None;
            }
            Some((u64::from_str_radix(address, 16).ok()?, name.to_owned()))
        });
        Self {
            functions: functions.collect(),
        }
    }
}
