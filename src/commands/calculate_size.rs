use super::common::ExecutionOptions;
use clap::{Args, ValueEnum};
use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};
use std::time::Instant;

#[derive(Copy, Clone, Debug, Eq, PartialEq, ValueEnum)]
pub enum OutputFormat {
    Text,
    Csv,
    Json,
}

impl OutputFormat {
    fn extension(self) -> &'static str {
        match self {
            OutputFormat::Text => "txt",
            OutputFormat::Csv => "csv",
            OutputFormat::Json => "json",
        }
    }
}

#[derive(Args, Debug, Clone)]
pub struct CalculateSizeArgs {
    /// Target directory (or file) to calculate size for
    pub path: PathBuf,

    /// Maximum directory depth to report (0 = root total only, 1 = immediate children, omit = all)
    #[arg(short = 'd', long = "depth-level")]
    pub depth_level: Option<usize>,

    /// Output format
    #[arg(short = 'f', long = "format", value_enum, default_value_t = OutputFormat::Text)]
    pub format: OutputFormat,

    /// Follow symbolic links while traversing directories
    #[arg(long = "follow-symlinks", default_value_t = false)]
    pub follow_symlinks: bool,

    #[command(flatten)]
    pub exec: ExecutionOptions,
}

#[derive(Default, Debug, Clone, PartialEq, Eq)]
pub struct DirStats {
    pub files: u64,
    pub bytes: u64,
}

#[derive(Debug)]
pub struct SizeReport {
    pub root: PathBuf,
    pub entries: BTreeMap<PathBuf, DirStats>,
    pub total_files: u64,
    pub total_bytes: u64,
    pub skipped_errors: u64,
    pub truncated: bool,
    pub dry_run: bool,
    pub elapsed_ms: u128,
}

pub fn run(args: CalculateSizeArgs) -> Result<(), String> {
    if !args.path.exists() {
        return Err(format!("Path does not exist: {}", args.path.display()));
    }

    if args.exec.is_background() && !args.exec.worker {
        let mut sub_args = vec![
            args.path.to_string_lossy().into_owned(),
            "--format".to_string(),
            match args.format {
                OutputFormat::Text => "text".to_string(),
                OutputFormat::Csv => "csv".to_string(),
                OutputFormat::Json => "json".to_string(),
            },
        ];
        if let Some(depth) = args.depth_level {
            sub_args.push("--depth-level".to_string());
            sub_args.push(depth.to_string());
        }
        if args.follow_symlinks {
            sub_args.push("--follow-symlinks".to_string());
        }
        return args.exec.spawn_background(
            "calculate-size",
            &sub_args,
            "lintx-size",
            args.format.extension(),
        );
    }

    let report = calculate_directory_size(
        &args.path,
        args.depth_level,
        args.follow_symlinks,
        args.exec.limit,
        args.exec.dry_run,
    )?;
    let rendered = render_report(&report, args.format);

    if args.exec.dry_run && !args.exec.worker {
        print!("{rendered}");
        if let Some(ref out_path) = args.exec.output {
            println!("[DRY-RUN] Skipped writing output file {}", out_path.display());
        }
        return Ok(());
    }

    match args.exec.output {
        Some(ref out_path) => {
            write_output_file(out_path, &rendered)?;
            if !args.exec.worker {
                println!("Report written to {}", out_path.display());
            }
        }
        None => {
            print!("{rendered}");
        }
    }

    Ok(())
}

/// Iteratively traverses `root` without storing file paths in memory.
/// Every file's size is rolled up into its ancestor bucket capped at `depth_level`.
pub fn calculate_directory_size(
    root: &Path,
    depth_level: Option<usize>,
    follow_symlinks: bool,
    limit: Option<u64>,
    dry_run: bool,
) -> Result<SizeReport, String> {
    let start = Instant::now();
    let mut entries: BTreeMap<PathBuf, DirStats> = BTreeMap::new();
    let mut total_files: u64 = 0;
    let mut total_bytes: u64 = 0;
    let mut skipped_errors: u64 = 0;
    let mut truncated = false;

    let root_meta = if follow_symlinks {
        fs::metadata(root)
    } else {
        fs::symlink_metadata(root)
    }
    .map_err(|e| format!("Cannot read metadata for {}: {e}", root.display()))?;

    if root_meta.is_file() {
        let len = root_meta.len();
        entries.insert(
            root.to_path_buf(),
            DirStats {
                files: 1,
                bytes: len,
            },
        );
        return Ok(SizeReport {
            root: root.to_path_buf(),
            entries,
            total_files: 1,
            total_bytes: len,
            skipped_errors: 0,
            truncated: false,
            dry_run,
            elapsed_ms: start.elapsed().as_millis(),
        });
    }

    if limit == Some(0) {
        entries.insert(root.to_path_buf(), DirStats::default());
        return Ok(SizeReport {
            root: root.to_path_buf(),
            entries,
            total_files: 0,
            total_bytes: 0,
            skipped_errors: 0,
            truncated: true,
            dry_run,
            elapsed_ms: start.elapsed().as_millis(),
        });
    }

    // Stack holds (directory_path, depth_from_root, bucket_path_at_or_above_depth_level)
    let mut stack: Vec<(PathBuf, usize, PathBuf)> =
        vec![(root.to_path_buf(), 0, root.to_path_buf())];
    entries.entry(root.to_path_buf()).or_default();

    'walk: while let Some((dir_path, depth, bucket_path)) = stack.pop() {
        let read_dir = match fs::read_dir(&dir_path) {
            Ok(rd) => rd,
            Err(e) => {
                skipped_errors += 1;
                eprintln!("Warning: cannot read directory {}: {e}", dir_path.display());
                continue;
            }
        };

        for item in read_dir {
            let entry = match item {
                Ok(e) => e,
                Err(e) => {
                    skipped_errors += 1;
                    eprintln!("Warning: directory entry error in {}: {e}", dir_path.display());
                    continue;
                }
            };

            let child_path = entry.path();
            let meta = if follow_symlinks {
                fs::metadata(&child_path)
            } else {
                fs::symlink_metadata(&child_path)
            };

            let meta = match meta {
                Ok(m) => m,
                Err(e) => {
                    skipped_errors += 1;
                    eprintln!("Warning: cannot stat {}: {e}", child_path.display());
                    continue;
                }
            };

            if meta.is_symlink() && !follow_symlinks {
                continue;
            }

            if meta.is_dir() {
                let child_depth = depth + 1;
                let child_bucket = match depth_level {
                    Some(max_d) if child_depth > max_d => bucket_path.clone(),
                    _ => {
                        entries.entry(child_path.clone()).or_default();
                        child_path.clone()
                    }
                };
                stack.push((child_path, child_depth, child_bucket));
            } else if meta.is_file() {
                let size = meta.len();
                total_files += 1;
                total_bytes += size;

                let bucket = entries.entry(bucket_path.clone()).or_default();
                bucket.files += 1;
                bucket.bytes += size;

                if let Some(max_files) = limit
                    && total_files >= max_files
                {
                    truncated = true;
                    break 'walk;
                }
            }
        }
    }

    // Roll up child bucket totals into parent buckets when depth_level > 0 (or unlimited)
    let paths_desc: Vec<PathBuf> = entries.keys().rev().cloned().collect();
    for path in paths_desc {
        if path == root {
            continue;
        }
        if let Some(parent) = path.parent()
            && entries.contains_key(parent)
        {
            let child_stats = entries.get(&path).cloned().unwrap_or_default();
            if let Some(parent_stats) = entries.get_mut(parent) {
                parent_stats.files += child_stats.files;
                parent_stats.bytes += child_stats.bytes;
            }
        }
    }

    Ok(SizeReport {
        root: root.to_path_buf(),
        entries,
        total_files,
        total_bytes,
        skipped_errors,
        truncated,
        dry_run,
        elapsed_ms: start.elapsed().as_millis(),
    })
}

pub fn human_bytes(bytes: u64) -> String {
    const UNITS: [&str; 6] = ["B", "KB", "MB", "GB", "TB", "PB"];
    let mut val = bytes as f64;
    let mut idx = 0;
    while val >= 1024.0 && idx < UNITS.len() - 1 {
        val /= 1024.0;
        idx += 1;
    }
    if idx == 0 {
        format!("{bytes} B")
    } else {
        format!("{val:.2} {}", UNITS[idx])
    }
}

pub fn render_report(report: &SizeReport, format: OutputFormat) -> String {
    let mut out = String::new();
    match format {
        OutputFormat::Text => {
            let prefix = if report.dry_run { "[DRY-RUN] " } else { "" };
            let trunc = if report.truncated { " | Truncated: true (limit reached)" } else { "" };
            out.push_str(&format!(
                "{}Directory Size Report: {}\nTotal Files: {} | Total Size: {} ({} bytes) | Elapsed: {} ms | Skipped Errors: {}{}\n",
                prefix,
                report.root.display(),
                report.total_files,
                human_bytes(report.total_bytes),
                report.total_bytes,
                report.elapsed_ms,
                report.skipped_errors,
                trunc
            ));
            out.push_str("--------------------------------------------------------------------------------\n");
            out.push_str(&format!("{:<14} {:>16} {:>12}  {}\n", "Human Size", "Bytes", "Files", "Path"));
            out.push_str("--------------------------------------------------------------------------------\n");
            for (path, stats) in &report.entries {
                out.push_str(&format!(
                    "{:<14} {:>16} {:>12}  {}\n",
                    human_bytes(stats.bytes),
                    stats.bytes,
                    stats.files,
                    path.display()
                ));
            }
        }
        OutputFormat::Csv => {
            out.push_str("path,files,bytes,human_size\n");
            for (path, stats) in &report.entries {
                let escaped = path.display().to_string().replace('"', "\"\"");
                out.push_str(&format!(
                    "\"{}\",{},{},\"{}\"\n",
                    escaped,
                    stats.files,
                    stats.bytes,
                    human_bytes(stats.bytes)
                ));
            }
        }
        OutputFormat::Json => {
            out.push_str("{\n");
            out.push_str(&format!("  \"root\": \"{}\",\n", json_escape(&report.root.display().to_string())));
            out.push_str(&format!("  \"dry_run\": {},\n", report.dry_run));
            out.push_str(&format!("  \"truncated\": {},\n", report.truncated));
            out.push_str(&format!("  \"total_files\": {},\n", report.total_files));
            out.push_str(&format!("  \"total_bytes\": {},\n", report.total_bytes));
            out.push_str(&format!("  \"total_human\": \"{}\",\n", human_bytes(report.total_bytes)));
            out.push_str(&format!("  \"skipped_errors\": {},\n", report.skipped_errors));
            out.push_str(&format!("  \"elapsed_ms\": {},\n", report.elapsed_ms));
            out.push_str("  \"entries\": [\n");
            let total = report.entries.len();
            for (i, (path, stats)) in report.entries.iter().enumerate() {
                let comma = if i + 1 < total { "," } else { "" };
                out.push_str(&format!(
                    "    {{\"path\": \"{}\", \"files\": {}, \"bytes\": {}, \"human_size\": \"{}\"}}{}\n",
                    json_escape(&path.display().to_string()),
                    stats.files,
                    stats.bytes,
                    human_bytes(stats.bytes),
                    comma
                ));
            }
            out.push_str("  ]\n}\n");
        }
    }
    out
}

fn json_escape(s: &str) -> String {
    s.replace('\\', "\\\\").replace('"', "\\\"")
}

fn write_output_file(path: &Path, content: &str) -> Result<(), String> {
    if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
        fs::create_dir_all(parent)
            .map_err(|e| format!("Failed to create parent directory {}: {e}", parent.display()))?;
    }
    let file = File::create(path)
        .map_err(|e| format!("Failed to create output file {}: {e}", path.display()))?;
    let mut writer = BufWriter::new(file);
    writer
        .write_all(content.as_bytes())
        .and_then(|_| writer.flush())
        .map_err(|e| format!("Failed to write {}: {e}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn make_temp_tree() -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let base = std::env::temp_dir().join(format!("lintx-test-{nanos}"));
        let sub1 = base.join("sub1");
        let sub2 = sub1.join("nested");
        fs::create_dir_all(&sub2).unwrap();
        fs::write(base.join("root.bin"), vec![0u8; 100]).unwrap();
        fs::write(sub1.join("a.bin"), vec![0u8; 250]).unwrap();
        fs::write(sub2.join("b.bin"), vec![0u8; 650]).unwrap();
        base
    }

    #[test]
    fn depth_zero_reports_only_root_total() {
        let root = make_temp_tree();
        let report = calculate_directory_size(&root, Some(0), false, None, false).unwrap();

        assert_eq!(report.total_files, 3);
        assert_eq!(report.total_bytes, 1000);
        assert!(!report.truncated);
        assert_eq!(report.entries.len(), 1);
        assert_eq!(report.entries.get(&root).unwrap().bytes, 1000);

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn depth_one_rolls_nested_into_sub1() {
        let root = make_temp_tree();
        let sub1 = root.join("sub1");
        let report = calculate_directory_size(&root, Some(1), false, None, false).unwrap();

        assert_eq!(report.entries.len(), 2);
        assert_eq!(report.entries.get(&root).unwrap().bytes, 1000);
        assert_eq!(report.entries.get(&sub1).unwrap().bytes, 900);
        assert_eq!(report.entries.get(&sub1).unwrap().files, 2);

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn unlimited_depth_reports_all_directories() {
        let root = make_temp_tree();
        let sub2 = root.join("sub1").join("nested");
        let report = calculate_directory_size(&root, None, false, None, false).unwrap();

        assert_eq!(report.entries.len(), 3);
        assert_eq!(report.entries.get(&sub2).unwrap().bytes, 650);
        assert_eq!(report.entries.get(&root).unwrap().bytes, 1000);

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn limit_stops_traversal_early() {
        let root = make_temp_tree();
        let report = calculate_directory_size(&root, None, false, Some(2), true).unwrap();

        assert_eq!(report.total_files, 2);
        assert!(report.truncated);
        assert!(report.dry_run);

        let _ = fs::remove_dir_all(&root);
    }
}
