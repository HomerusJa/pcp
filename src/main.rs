use clap::Parser;
use miette::Result;
use pcp::{cli::Args, copy};

fn main() -> Result<()> {
    // Parse arguments
    let args = Args::parse();
    let config = args.into_config()?;

    // Execute the copy
    copy::execute(&config)?;

    Ok(())
}
