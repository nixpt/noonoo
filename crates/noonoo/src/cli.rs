//! Command-line parsing for the `noonoo` binary.
//!
//! Kept apart from `main` so it can be tested without spawning a process.

/// What the user asked the binary to do.
#[derive(Debug, PartialEq, Eq)]
pub enum Command {
    /// Print help and exit.
    Help,
    /// Print the version and exit.
    Version,
    /// Parse an HTML file (or stdin for `-`) and print its DOM tree as JSON.
    Tree {
        /// The input path, or `-` for stdin.
        path: String,
    },
    /// Parse, style, lay out, and print the accessibility tree as JSON.
    A11y {
        /// The input path, or `-` for stdin.
        path: String,
    },
    /// Parse a CAISON file (or stdin for `-`) and print its JSON projection.
    Caison {
        /// The input path, or `-` for stdin.
        path: String,
    },
    /// Parse, style, lay out, and paint an HTML file, printing the command JSON.
    Paint {
        /// The input path, or `-` for stdin.
        path: String,
        /// A font to render text as glyph outlines, if `--font` was given.
        font: Option<String>,
    },
    /// Like `Paint`, but print an SVG picture.
    PaintSvg {
        /// The input path, or `-` for stdin.
        path: String,
        /// A font to render text as glyph outlines, if `--font` was given.
        font: Option<String>,
        /// The picture's options.
        flags: SvgFlags,
    },
    /// Convert a Markdown file (or stdin for `-`) to HTML.
    Markdown {
        /// The input path, or `-` for stdin.
        path: String,
    },
    /// View a Markdown file: convert to HTML and print its paint commands.
    MarkdownPaint {
        /// The input path, or `-` for stdin.
        path: String,
    },
    /// Convert a CSV/TSV file (or stdin for `-`) to an HTML table.
    Csv {
        /// The input path, or `-` for stdin.
        path: String,
    },
    /// View a CSV/TSV file: convert to a table and print its paint commands.
    CsvPaint {
        /// The input path, or `-` for stdin.
        path: String,
    },
    /// Convert a plain-text file (or stdin for `-`) to HTML.
    Text {
        /// The input path, or `-` for stdin.
        path: String,
    },
    /// View a plain-text file: convert to HTML and print its paint commands.
    TextPaint {
        /// The input path, or `-` for stdin.
        path: String,
    },
    /// Parse an INI file (or stdin for `-`) and print its JSON projection.
    Ini {
        /// The input path, or `-` for stdin.
        path: String,
    },
    /// Parse an XML file (or stdin for `-`) and print its DOM tree as JSON.
    Xml {
        /// The input path, or `-` for stdin.
        path: String,
    },
    /// Parse a TOML file (or stdin for `-`) and print its JSON projection.
    Toml {
        /// The input path, or `-` for stdin.
        path: String,
    },
    /// Render an SVG file (or stdin for `-`) to paint commands.
    Svg {
        /// The input path, or `-` for stdin.
        path: String,
    },
}

/// The options of `--paint-svg`.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct SvgFlags {
    /// `--rows`: group each line of text with an id.
    pub rows: bool,
    /// `--blink`: blink the elements with class `blink`.
    pub blink: bool,
    /// `--radius <px>`: round the picture's corners.
    pub radius: u32,
    /// `--dark`: lay the page out for a dark colour scheme.
    pub dark: bool,
}

/// Parse an argument list (including the program name, as `std::env::args`
/// yields it) into a [`Command`].
pub fn parse<I, S>(args: I) -> Result<Command, String>
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    let mut raw: Vec<String> = args
        .into_iter()
        .skip(1)
        .map(|arg| {
            let value: &str = arg.as_ref();
            value.to_owned()
        })
        .collect();

    // `--font <path>` selects a font for `--paint`; it may appear anywhere.
    let mut font = None;
    if let Some(position) = raw.iter().position(|arg| arg == "--font") {
        if position + 1 >= raw.len() {
            return Err("`--font` needs a font file path".to_owned());
        }
        font = Some(raw.remove(position + 1));
        raw.remove(position);
    }

    // The `--paint-svg` options, likewise anywhere.
    let mut flags = SvgFlags::default();
    for (name, flag) in [
        ("--rows", &mut flags.rows),
        ("--blink", &mut flags.blink),
        ("--dark", &mut flags.dark),
    ] {
        if let Some(position) = raw.iter().position(|arg| arg == name) {
            raw.remove(position);
            *flag = true;
        }
    }
    if let Some(position) = raw.iter().position(|arg| arg == "--radius") {
        let value = raw.get(position + 1).and_then(|v| v.parse::<u32>().ok());
        let Some(radius) = value else {
            return Err("`--radius` needs a whole number of pixels".to_owned());
        };
        flags.radius = radius;
        raw.remove(position + 1);
        raw.remove(position);
    }

    let mut args = raw.into_iter();
    let Some(first) = args.next() else {
        return Ok(Command::Help);
    };

    match first.as_str() {
        "-h" | "--help" => Ok(Command::Help),
        "-V" | "--version" => Ok(Command::Version),
        "--tree" => Ok(Command::Tree {
            path: next_or_stdin(&mut args),
        }),
        "--a11y" => Ok(Command::A11y {
            path: next_or_stdin(&mut args),
        }),
        "--caison" => {
            let path = args
                .next()
                .ok_or_else(|| "`--caison` needs a file path (or `-`)".to_owned())?;
            Ok(Command::Caison { path })
        }
        "--paint" => Ok(Command::Paint {
            path: next_or_stdin(&mut args),
            font,
        }),
        "--paint-svg" => Ok(Command::PaintSvg {
            path: next_or_stdin(&mut args),
            font,
            flags,
        }),
        "--md" => Ok(Command::Markdown {
            path: next_or_stdin(&mut args),
        }),
        "--md-paint" => Ok(Command::MarkdownPaint {
            path: next_or_stdin(&mut args),
        }),
        "--csv" => Ok(Command::Csv {
            path: next_or_stdin(&mut args),
        }),
        "--csv-paint" => Ok(Command::CsvPaint {
            path: next_or_stdin(&mut args),
        }),
        "--txt" => Ok(Command::Text {
            path: next_or_stdin(&mut args),
        }),
        "--txt-paint" => Ok(Command::TextPaint {
            path: next_or_stdin(&mut args),
        }),
        "--ini" => Ok(Command::Ini {
            path: next_or_stdin(&mut args),
        }),
        "--xml" => Ok(Command::Xml {
            path: next_or_stdin(&mut args),
        }),
        "--toml" => Ok(Command::Toml {
            path: next_or_stdin(&mut args),
        }),
        "--svg" => Ok(Command::Svg {
            path: next_or_stdin(&mut args),
        }),
        other => Err(format!("unexpected argument `{other}`")),
    }
}

fn next_or_stdin<I, S>(args: &mut I) -> String
where
    I: Iterator<Item = S>,
    S: AsRef<str>,
{
    args.next()
        .map(|arg| arg.as_ref().to_owned())
        .unwrap_or_else(|| "-".to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_arguments_shows_help() {
        assert_eq!(parse(["noonoo"]), Ok(Command::Help));
    }

    #[test]
    fn version_flags() {
        assert_eq!(parse(["noonoo", "--version"]), Ok(Command::Version));
        assert_eq!(parse(["noonoo", "-V"]), Ok(Command::Version));
    }

    #[test]
    fn tree_reads_a_path_or_stdin() {
        assert_eq!(
            parse(["noonoo", "--tree", "page.html"]),
            Ok(Command::Tree {
                path: "page.html".into()
            })
        );
        assert_eq!(
            parse(["noonoo", "--tree"]),
            Ok(Command::Tree { path: "-".into() })
        );
    }

    #[test]
    fn a11y_reads_a_path_or_stdin() {
        assert_eq!(
            parse(["noonoo", "--a11y", "page.html"]),
            Ok(Command::A11y {
                path: "page.html".into()
            })
        );
        assert_eq!(
            parse(["noonoo", "--a11y"]),
            Ok(Command::A11y { path: "-".into() })
        );
    }

    #[test]
    fn caison_needs_a_path() {
        assert_eq!(
            parse(["noonoo", "--caison", "app.caison"]),
            Ok(Command::Caison {
                path: "app.caison".into()
            })
        );
        assert!(parse(["noonoo", "--caison"]).is_err());
    }

    #[test]
    fn paint_reads_a_path_or_stdin() {
        assert_eq!(
            parse(["noonoo", "--paint", "page.html"]),
            Ok(Command::Paint {
                path: "page.html".into(),
                font: None,
            })
        );
        assert_eq!(
            parse(["noonoo", "--paint"]),
            Ok(Command::Paint {
                path: "-".into(),
                font: None,
            })
        );
    }

    #[test]
    fn paint_takes_an_optional_font() {
        assert_eq!(
            parse(["noonoo", "--paint", "page.html", "--font", "DejaVu.ttf"]),
            Ok(Command::Paint {
                path: "page.html".into(),
                font: Some("DejaVu.ttf".into()),
            })
        );
        assert!(parse(["noonoo", "--paint", "page.html", "--font"]).is_err());
    }

    #[test]
    fn paint_svg_takes_a_font_and_flags() {
        assert_eq!(
            parse([
                "noonoo",
                "--paint-svg",
                "p.html",
                "--font",
                "F.ttf",
                "--rows",
                "--radius",
                "12",
                "--blink"
            ]),
            Ok(Command::PaintSvg {
                path: "p.html".into(),
                font: Some("F.ttf".into()),
                flags: SvgFlags {
                    rows: true,
                    blink: true,
                    radius: 12,
                    dark: false
                },
            })
        );
        assert!(parse(["noonoo", "--paint-svg", "p.html", "--radius", "x"]).is_err());
    }

    #[test]
    fn markdown_commands() {
        assert_eq!(
            parse(["noonoo", "--md", "README.md"]),
            Ok(Command::Markdown {
                path: "README.md".into()
            })
        );
        assert_eq!(
            parse(["noonoo", "--md-paint", "README.md"]),
            Ok(Command::MarkdownPaint {
                path: "README.md".into()
            })
        );
    }

    #[test]
    fn csv_commands() {
        assert_eq!(
            parse(["noonoo", "--csv", "data.csv"]),
            Ok(Command::Csv {
                path: "data.csv".into()
            })
        );
        assert_eq!(
            parse(["noonoo", "--csv-paint", "data.tsv"]),
            Ok(Command::CsvPaint {
                path: "data.tsv".into()
            })
        );
    }

    #[test]
    fn text_and_ini_commands() {
        assert_eq!(
            parse(["noonoo", "--txt", "notes.txt"]),
            Ok(Command::Text {
                path: "notes.txt".into()
            })
        );
        assert_eq!(
            parse(["noonoo", "--ini", "app.ini"]),
            Ok(Command::Ini {
                path: "app.ini".into()
            })
        );
    }

    #[test]
    fn xml_and_toml_commands() {
        assert_eq!(
            parse(["noonoo", "--xml", "feed.xml"]),
            Ok(Command::Xml {
                path: "feed.xml".into()
            })
        );
        assert_eq!(
            parse(["noonoo", "--toml", "Cargo.toml"]),
            Ok(Command::Toml {
                path: "Cargo.toml".into()
            })
        );
        assert_eq!(
            parse(["noonoo", "--toml"]),
            Ok(Command::Toml { path: "-".into() })
        );
    }

    #[test]
    fn svg_command() {
        assert_eq!(
            parse(["noonoo", "--svg", "icon.svg"]),
            Ok(Command::Svg {
                path: "icon.svg".into()
            })
        );
    }

    #[test]
    fn unknown_argument_is_an_error() {
        assert!(parse(["noonoo", "--wat"]).is_err());
    }
}
