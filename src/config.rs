use std::path::PathBuf;

#[derive(Debug, Clone)]
pub struct CopyPair {
    pub source: PathBuf,
    pub destination: PathBuf,
}

#[derive(Debug)]
pub struct Config {
    pub pairs: Vec<CopyPair>,
    pub jobs: usize,
    pub verbose: bool,
}