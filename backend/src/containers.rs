//! Container runtime used by the panel. The Docker/Podman CLI wrapper lives in
//! the `lodestone-runtime` crate so the node agent can share it; this module
//! re-exports it under its historical path and keeps panel-only helpers.

pub use lodestone_runtime::*;

/// Remove ANSI escape sequences and Minecraft `§` formatting codes so the
/// console can render plain text.
pub fn strip_formatting(input: &str) -> String {
    let mut output = String::with_capacity(input.len());
    let mut chars = input.chars().peekable();

    while let Some(ch) = chars.next() {
        match ch {
            '\u{1b}' => {
                // CSI sequence: ESC [ params… final-byte (0x40..=0x7e)
                if chars.peek() == Some(&'[') {
                    chars.next();
                    for next in chars.by_ref() {
                        if ('\u{40}'..='\u{7e}').contains(&next) {
                            break;
                        }
                    }
                } else {
                    chars.next();
                }
            }
            '§' => {
                chars.next();
            }
            '\r' => {}
            _ => output.push(ch),
        }
    }

    output
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strips_ansi_and_minecraft_codes() {
        assert_eq!(
            strip_formatting("\u{1b}[0;32m[Server] §aHello§r world\u{1b}[m\r"),
            "[Server] Hello world"
        );
    }

    #[test]
    fn keeps_plain_text() {
        assert_eq!(
            strip_formatting("There are 0 of a max of 20 players online"),
            "There are 0 of a max of 20 players online"
        );
    }
}
