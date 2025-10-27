use crate::config::{Config, CopyPair};
use clap::Parser;
use clap_cargo::style::CLAP_STYLING;
use miette::Diagnostic;
use std::io::BufReader;
use std::io::{self, BufRead, Read};
use std::path::PathBuf;
use thiserror::Error;

// TBD: Hypothesis is that when copying many small files, more jobs help, as
// the overhead is on the metadata (not disk IO) side. However, when copying
// large files, less jobs might be better. This needs testing
const DEFAULT_JOB_NUM: usize = 8;

const DEFAULT_DELIMITER: &str = "|";

#[derive(Parser, Debug)]
#[command(name = "pcp")]
#[command(styles = CLAP_STYLING)]
#[command(version, about, long_about = None)]
pub struct Args {
    /// Source and destination path pairs (source1 dest1 source2 dest2 ...)
    #[arg(value_name = "SRC_OR_DEST")]
    pub paths: Vec<PathBuf>,

    /// Read source<TAB>destination pairs from stdin
    #[arg(short, long, help_heading = "Pairs Input Options")]
    pub pairs: bool,

    /// Delimiter character between source and destination.
    /// 
    /// Can be any string, or one of the following special values:
    /// 
    /// - `\t` or `tab` for tab character
    /// - `\0` or `null` for null character
    /// 
    /// `\n` or `newline` is not allowed as delimiter as it would conflict with line
    /// breaks separating the pairs.
    #[arg(long, value_name = "DELIM", default_value = DEFAULT_DELIMITER, help_heading = "Pairs Input Options")]
    pub delimiter: String,

    /// Number of parallel jobs
    #[arg(short, long, value_name = "N", default_value_t = DEFAULT_JOB_NUM)]
    pub jobs: usize,

    /// Display verbose output
    #[arg(short, long)]
    pub verbose: bool,
}

impl Args {
    pub fn into_config(self) -> Result<Config, CliError> {
        if self.jobs == 0 {
            return Err(CliError::InvalidJobs);
        }

        let pairs = if self.pairs {
            self.parse_pairs_mode_from_reader(io::stdin().lock())?
        } else {
            self.parse_direct_mode()?
        };

        // At this point `pairs` must be non-empty: both parsing paths return
        // an error when no pairs are available (`NoPaths` in direct mode,
        // `NoPairsRead` in pairs mode), so an extra "no copy operations"
        // error would be redundant.

        Ok(Config {
            pairs,
            jobs: self.jobs,
            verbose: self.verbose,
        })
    }

    fn parse_direct_mode(&self) -> Result<Vec<CopyPair>, CliError> {


        if self.paths.is_empty() {
            return Err(CliError::NoPaths);
        }

        if self.paths.len() % 2 != 0 {
            return Err(CliError::UnevenPaths {
                got: self.paths.len(),
            });
        }

        let mut pairs = Vec::new();
        for chunk in self.paths.chunks_exact(2) {
            pairs.push(CopyPair {
                source: chunk[0].clone(),
                destination: chunk[1].clone(),
            });
        }

        Ok(pairs)
    }

    fn parse_pairs_mode_from_reader<R: Read>(&self, reader: R) -> Result<Vec<CopyPair>, CliError> {
        let mut pairs = Vec::new();

        let delim = resolve_delimiter(&self.delimiter)?;
        let br = BufReader::new(reader);
        for (line_num, line) in br.lines().enumerate() {
            let line = line.map_err(CliError::Io)?;

            // Skip lines that are empty or only whitespace
            if line.trim().is_empty() {
                continue;
            }

            // Split only on the first occurrence so destination can contain the delimiter
            let mut parts = line.splitn(2, delim);
            let first = parts.next().unwrap_or("");
            let second = parts.next();
            if second.is_none() {
                return Err(CliError::InvalidFormat {
                    line: line_num + 1,
                    got: line,
                });
            }

            let source = first.trim();
            let dest = second.unwrap().trim();

            if source.is_empty() || dest.is_empty() {
                return Err(CliError::EmptySourceOrDestination {
                    line: line_num + 1,
                    got: line,
                });
            }

            pairs.push(CopyPair {
                source: PathBuf::from(source),
                destination: PathBuf::from(dest),
            });
        }

        if !self.paths.is_empty() {
            return Err(CliError::WithDirectArgs);
        }

        if pairs.is_empty() {
            return Err(CliError::NoPairsRead);
        }

        Ok(pairs)
    }
}

fn resolve_delimiter(delimiter: &str) -> Result<&str, CliError> {
    match delimiter {
        "\\t" | "tab" => Ok("\t"),
        "\\0" | "null" => Ok("\0"),
        "\n" | "\\n" | "newline" => Err(CliError::NewlineAsDelimiter),
        _ if delimiter.len() == 0 => Err(CliError::EmptyDelimiter),
        _ => Ok(delimiter),
    }
}

#[derive(Debug, Error, Diagnostic)]
pub enum CliError {
    #[error("I/O error while reading pairs: {0}")]
    Io(#[from] std::io::Error),

    #[error(
        "Invalid pair format on line {line}. Expected: \"source<TAB>destination\\n\" Got: {got:?}"
    )]
    InvalidFormat { line: usize, got: String },

    #[error("Source or destination are only whitespace on line {line}: {got:?}")]
    EmptySourceOrDestination { line: usize, got: String },

    #[error("When using --pairs mode, do not provide direct path arguments")]
    WithDirectArgs,

    #[error("No pairs read from stdin")]
    NoPairsRead,

    #[error("No paths specified. Provide source/destination pairs or use --pairs mode.")]
    NoPaths,

    #[error(
        "Paths must be in source/destination pairs. Got {got} arguments (expected even number)"
    )]
    UnevenPaths { got: usize },

    #[error("Delimiter cannot be empty")]
    EmptyDelimiter,

    #[error("Can't use newline as delimiter")]
    NewlineAsDelimiter,

    #[error("Number of jobs must be at least 1")]
    InvalidJobs,
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    #[test]
    fn test_direct_mode_valid_pairs() {
        let args = Args {
            paths: vec![
                PathBuf::from("src1"),
                PathBuf::from("dest1"),
                PathBuf::from("src2"),
                PathBuf::from("dest2"),
            ],
            pairs: false,
            delimiter: DEFAULT_DELIMITER.to_string(),
            jobs: DEFAULT_JOB_NUM,
            verbose: false,
        };
        let config = args.into_config().unwrap();
        assert_eq!(config.pairs.len(), 2);
        assert_eq!(config.pairs[0].source, PathBuf::from("src1"));
        assert_eq!(config.pairs[0].destination, PathBuf::from("dest1"));
        assert_eq!(config.pairs[1].source, PathBuf::from("src2"));
        assert_eq!(config.pairs[1].destination, PathBuf::from("dest2"));

        assert_eq!(config.jobs, DEFAULT_JOB_NUM);
        assert!(!config.verbose);
    }

    #[test]
    fn test_direct_mode_uneven_paths() {
        let args = Args {
            paths: vec![
                PathBuf::from("src1"),
                PathBuf::from("dest1"),
                PathBuf::from("src2"),
            ],
            pairs: false,
            delimiter: DEFAULT_DELIMITER.to_string(),
            jobs: DEFAULT_JOB_NUM,
            verbose: false,
        };
        let result = args.into_config();
        assert!(result.is_err());
        assert!(result.unwrap_err().to_string().contains("even number"));
    }

    #[test]
    fn test_direct_mode_no_args() {
        let args = Args {
            paths: vec![],
            pairs: false,
            delimiter: DEFAULT_DELIMITER.to_string(),
            jobs: DEFAULT_JOB_NUM,
            verbose: false,
        };

        let result = args.into_config();
        assert!(result.is_err());
        assert!(
            result
                .unwrap_err()
                .to_string()
                .contains("No paths specified")
        );
    }

    #[test]
    fn test_zero_jobs() {
        let args = Args {
            paths: vec![PathBuf::from("src1"), PathBuf::from("dest1")],
            pairs: false,
            delimiter: DEFAULT_DELIMITER.to_string(),
            jobs: 0,
            verbose: false,
        };

        let result = args.into_config();
        assert!(result.is_err());
        assert!(result.unwrap_err().to_string().contains("at least 1"));
    }

    #[test]
    fn test_pairs_mode_valid() {
        let args = Args {
            paths: vec![],
            pairs: true,
            delimiter: DEFAULT_DELIMITER.to_string(),
            jobs: DEFAULT_JOB_NUM,
            verbose: false,
        };

        let input = "src1.txt|dst1.txt\nsrc2.txt|dst2.txt";
        let reader = Cursor::new(input);

        let pairs = args.parse_pairs_mode_from_reader(reader).unwrap();
        assert_eq!(pairs.len(), 2);
        assert_eq!(pairs[0].source, PathBuf::from("src1.txt"));
        assert_eq!(pairs[0].destination, PathBuf::from("dst1.txt"));
        assert_eq!(pairs[1].source, PathBuf::from("src2.txt"));
        assert_eq!(pairs[1].destination, PathBuf::from("dst2.txt"));
    }

    #[test]
    fn test_pairs_mode_invalid_format() {
        let args = Args {
            paths: vec![],
            pairs: true,
            delimiter: DEFAULT_DELIMITER.to_string(),
            jobs: DEFAULT_JOB_NUM,
            verbose: false,
        };

        let input = "no-pipe-here\n";
        let reader = Cursor::new(input);

        let result = args.parse_pairs_mode_from_reader(reader);
        assert!(result.is_err());
        assert!(
            result
                .unwrap_err()
                .to_string()
                .contains("Invalid pair format")
        );
    }

    #[test]
    fn test_pairs_mode_empty_source() {
        let args = Args {
            paths: vec![],
            pairs: true,
            delimiter: DEFAULT_DELIMITER.to_string(),
            jobs: DEFAULT_JOB_NUM,
            verbose: false,
        };

        let input = "|dst.txt\n";
        let reader = Cursor::new(input);

        let result = args.parse_pairs_mode_from_reader(reader);
        assert!(result.is_err());
        let error_message = result.as_ref().unwrap_err().to_string();
        assert!(
            error_message.contains("Source or destination are only whitespace"),
            "Expected error message not found in message:\n{}",
            error_message
        );
    }

    #[test]
    fn test_pairs_mode_only_whitespace_destination() {
        let args = Args {
            paths: vec![],
            pairs: true,
            delimiter: DEFAULT_DELIMITER.to_string(),
            jobs: DEFAULT_JOB_NUM,
            verbose: false,
        };

        let input = "src.txt|   \n";
        let reader = Cursor::new(input);

        let result = args.parse_pairs_mode_from_reader(reader);
        assert!(result.is_err());
        let error_message = result.as_ref().unwrap_err().to_string();
        assert!(
            error_message.contains("Source or destination are only whitespace"),
            "Expected error message not found in message:\n{}",
            error_message
        );
    }

    #[test]
    fn test_pairs_mode_skips_empty_lines() {
        let args = Args {
            paths: vec![],
            pairs: true,
            delimiter: DEFAULT_DELIMITER.to_string(),
            jobs: DEFAULT_JOB_NUM,
            verbose: false,
        };

        let input = "src1.txt|dst1.txt\n\n\nsrc2.txt|dst2.txt\n";
        let reader = Cursor::new(input);

        let pairs = args.parse_pairs_mode_from_reader(reader).unwrap();
        assert_eq!(pairs.len(), 2);
    }

    #[test]
    fn test_pairs_mode_no_pairs() {
        let args = Args {
            paths: vec![],
            pairs: true,
            delimiter: DEFAULT_DELIMITER.to_string(),
            jobs: DEFAULT_JOB_NUM,
            verbose: false,
        };

        let input = b"\n\n\n";
        let reader = Cursor::new(input);

        let result = args.parse_pairs_mode_from_reader(reader);
        assert!(result.is_err());
        assert!(result.unwrap_err().to_string().contains("No pairs read"));
    }

    #[test]
    fn test_pairs_mode_with_direct_args_error() {
        let args = Args {
            paths: vec![PathBuf::from("src1"), PathBuf::from("dest1")],
            pairs: true,
            delimiter: DEFAULT_DELIMITER.to_string(),
            jobs: DEFAULT_JOB_NUM,
            verbose: false,
        };

        let input = b"src2.txt|dst2.txt\n";
        let reader = Cursor::new(input);

        let result = args.parse_pairs_mode_from_reader(reader);
        assert!(result.is_err());
        assert!(
            result
                .unwrap_err()
                .to_string()
                .contains("do not provide direct path arguments")
        );
    }

    #[test]
    fn test_resolve_delimiter_success() {
        let cases = vec![
            ("|", "|"),
            ("\\t", "\t"),
            ("tab", "\t"),
            ("\\0", "\0"),
            ("null", "\0"),
            ("---", "---")
        ];
        for (input, expected) in cases {
            let result = resolve_delimiter(input).unwrap();
            assert_eq!(result, expected, "Failed for input: {input}");
        }
    }

    #[test]
    fn test_resolve_delimiter_forbids_newline() {
        let cases = vec!["\n", "\\n", "newline"];
        for input in cases {
            let result = resolve_delimiter(input);
            assert!(result.is_err(), "Expected error for input: {input}");
            let err_message = result.unwrap_err().to_string();
            assert!(
                err_message.contains("Can't use newline as delimiter"),
                "Unexpected error message for input {input}: {}",
                err_message
            );
        }
    }

    #[test]
    fn test_resolve_delimiter_forbids_empty() {
        let result = resolve_delimiter("");
        assert!(result.is_err(), "Expected error for empty delimiter");
        let err_message = result.unwrap_err().to_string();
        assert!(
            err_message.contains("Delimiter cannot be empty"),
            "Unexpected error message for empty delimiter: {}",
            err_message
        );
    }
}
