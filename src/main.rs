use std::collections::HashMap;
use std::fs::File;
use std::io::{self, Read};
use std::path::{Path, PathBuf};

use clap::Parser;
use rayon::prelude::*;
use walkdir::WalkDir;

#[derive(Parser)]
#[command(version, about = "Fast parallel duplicate file finder")]
struct Args {
    /// Directories to scan
    #[arg(default_value = ".")]
    paths: Vec<PathBuf>,

    /// Follow symbolic links
    #[arg(short = 'L', long)]
    follow_links: bool,

    /// Ignore files smaller than this many bytes
    #[arg(short = 'm', long, default_value_t = 1)]
    min_size: u64,

    /// Print results as JSON
    #[arg(long)]
    json: bool,
}

const PARTIAL: usize = 16 * 1024;

fn hash_file(path: &Path, limit: Option<usize>) -> io::Result<[u8; 32]> {
    let mut file = File::open(path)?;
    let mut hasher = blake3::Hasher::new();
    match limit {
        Some(n) => {
            let mut buf = vec![0u8; n];
            let mut read = 0;
            while read < n {
                let got = file.read(&mut buf[read..])?;
                if got == 0 {
                    break;
                }
                read += got;
            }
            hasher.update(&buf[..read]);
        }
        None => {
            hasher.update_reader(&mut file)?;
        }
    }
    Ok(*hasher.finalize().as_bytes())
}

fn regroup(groups: Vec<Vec<PathBuf>>, limit: Option<usize>) -> Vec<Vec<PathBuf>> {
    groups
        .into_par_iter()
        .flat_map(|group| {
            let mut by_hash: HashMap<[u8; 32], Vec<PathBuf>> = HashMap::new();
            let hashed: Vec<_> = group
                .into_par_iter()
                .filter_map(|p| hash_file(&p, limit).ok().map(|h| (h, p)))
                .collect();
            for (h, p) in hashed {
                by_hash.entry(h).or_default().push(p);
            }
            by_hash
                .into_values()
                .filter(|g| g.len() > 1)
                .collect::<Vec<_>>()
        })
        .collect()
}

fn find_duplicates(args: &Args) -> Vec<(u64, Vec<PathBuf>)> {
    let mut by_size: HashMap<u64, Vec<PathBuf>> = HashMap::new();
    for root in &args.paths {
        for entry in WalkDir::new(root)
            .follow_links(args.follow_links)
            .into_iter()
            .filter_map(Result::ok)
            .filter(|e| e.file_type().is_file())
        {
            if let Ok(meta) = entry.metadata() {
                if meta.len() >= args.min_size.max(1) {
                    by_size.entry(meta.len()).or_default().push(entry.into_path());
                }
            }
        }
    }

    let mut result = Vec::new();
    for (size, paths) in by_size {
        if paths.len() < 2 {
            continue;
        }
        let mut groups = vec![paths];
        if size as usize > PARTIAL {
            groups = regroup(groups, Some(PARTIAL));
        }
        for mut g in regroup(groups, None) {
            g.sort();
            result.push((size, g));
        }
    }
    result.sort_by(|a, b| (b.0 * (b.1.len() as u64 - 1)).cmp(&(a.0 * (a.1.len() as u64 - 1))));
    result
}

fn human(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KiB", "MiB", "GiB", "TiB"];
    let mut v = bytes as f64;
    let mut i = 0;
    while v >= 1024.0 && i < UNITS.len() - 1 {
        v /= 1024.0;
        i += 1;
    }
    if i == 0 {
        format!("{bytes} B")
    } else {
        format!("{v:.1} {}", UNITS[i])
    }
}

fn main() {
    let args = Args::parse();
    let groups = find_duplicates(&args);
    if args.json {
        let out: Vec<_> = groups
            .iter()
            .map(|(size, paths)| {
                serde_json::json!({
                    "size": size,
                    "paths": paths.iter().map(|p| p.display().to_string()).collect::<Vec<_>>(),
                })
            })
            .collect();
        println!("{}", serde_json::to_string_pretty(&out).unwrap());
        return;
    }
    let mut wasted = 0u64;
    for (size, paths) in &groups {
        wasted += size * (paths.len() as u64 - 1);
        println!("{} x{}", human(*size), paths.len());
        for p in paths {
            println!("  {}", p.display());
        }
        println!();
    }
    println!(
        "{} duplicate groups, {} reclaimable",
        groups.len(),
        human(wasted)
    );
}
