const ASCII_LOGO: &str = r#" ██████╗ ██████╗ ███████╗██╗  ██╗
██╔═══██╗██╔══██╗██╔════╝╚██╗██╔╝
██║   ██║██████╔╝███████╗ ╚███╔╝
██║   ██║██╔══██╗╚════██║ ██╔██╗
╚██████╔╝██████╔╝███████║██╔╝ ██╗
 ╚═════╝ ╚═════╝ ╚══════╝╚═╝  ╚═╝"#;

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
pub const REPOSITORY: &str = env!("CARGO_PKG_REPOSITORY");

pub fn render(color: bool) -> String {
    if color {
        format!(
            "\x1b[38;5;183m{ASCII_LOGO}\x1b[0m\n\n  \x1b[1mobsx\x1b[0m \x1b[38;5;183mv{VERSION}\x1b[0m\n  Your vault. Your rules. Any runtime.\n\n  \x1b[38;5;245m{REPOSITORY}\x1b[0m"
        )
    } else {
        format!(
            "{ASCII_LOGO}\n\n  obsx v{VERSION}\n  Your vault. Your rules. Any runtime.\n\n  {REPOSITORY}"
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn banner_contains_brand_and_version() {
        let rendered = render(false);
        assert!(rendered.contains("██████╗"));
        assert!(rendered.contains(&format!("obsx v{VERSION}")));
        assert!(rendered.contains(REPOSITORY));
        assert!(!rendered.contains("\x1b"));
    }

    #[test]
    fn color_banner_is_opt_in() {
        assert!(render(true).contains("\x1b[38;5;183m"));
    }
}
