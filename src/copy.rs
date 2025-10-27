use miette::Result;
// use color_eyre::{eyre::Context, Result};
// use indicatif::{ProgressBar, ProgressStyle};
// use std::fs;

use crate::config::Config;

pub fn execute(config: &Config) -> Result<()> {
    if config.verbose {
        eprintln!(
            "📋 Copying {} files with {} parallel jobs",
            config.pairs.len(),
            config.jobs
        );
    }

    eprintln!("Starting copy operation...");
    eprintln!("This is not implemented yet.");

    Ok(())
}
