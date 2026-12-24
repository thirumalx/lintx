use super::common::ExecutionOptions;
use clap::Args;
use std::fs::{self, File};
use std::io::{BufRead, BufReader, BufWriter, Write};
use std::path::{Component, Path, PathBuf};
use std::time::Instant;

#[derive(Args, Debug, Clone)]
pub struct MoveFilesArgs {
    /// Path to the CSV file containing source file paths
    pub csv_path: PathBuf,

    /// Destination directory where files will be moved
    pub destination: PathBuf,

    /// Column index (0-based) or header name (when --has-header is set) containing file paths
    #[arg(short = 'c', long = "column", default_value = "0")]
    pub column: String,

    /// Treat the first non-empty row as a CSV header
    #[arg(long = "has-header", default_value_t = false)]
    pub has_header: bool,

    /// CSV field delimiter
    #[arg(long = "delimiter", default_value_t = ',')]
    pub delimiter: char,

    /// Preserve directory hierarchy under destination (strips root/drive prefix)
    #[arg(long = "preserve-structure", default_value_t = false)]
    pub preserve_structure: bool,

    /// Overwrite destination files if they already exist
    #[arg(long = "overwrite", default_value_t = false)]
    pub overwrite: bool,

    #[command(flatten)]
    pub exec: ExecutionOptions,
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct MoveSummary {
    pub processed: u64,
    pub moved: u64,
    pub skipped_existing: u64,
    pub missing_source: u64,
    pub failed: u64,
    pub truncated: bool,
    pub elapsed_ms: u128,
}

pub fn run(args: MoveFilesArgs) -> Result<(), String> {
    if !args.csv_path.is_file() {
        return Err(format!("CSV file not found: {}", args.csv_path.display()));
    }

    if args.exec.is_background() && !args.exec.worker {
        let mut sub_args = vec![
            args.csv_path.to_string_lossy().into_owned(),
            args.destination.to_string_lossy().into_owned(),
            "--column".to_string(),
            args.column.clone(),
            "--delimiter".to_string(),
            args.delimiter.to_string(),
        ];
        if args.has_header {
            sub_args.push("--has-header".to_string());
        }
        if args.preserve_structure {
            sub_args.push("--preserve-structure".to_string());
        }
        if args.overwrite {
            sub_args.push("--overwrite".to_string());
        }
        return args.exec.spawn_background("move-files", &sub_args, "lintx-move", "log");
    }

    let mut report_writer: Option<BufWriter<File>> = match &args.exec.output {
        Some(path) => {
            if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
                fs::create_dir_all(parent)
                    .map_err(|e| format!("Failed to create output directory {}: {e}", parent.display()))?;
            }
            let file = File::create(path)
                .map_err(|e| format!("Failed to create output file {}: {e}", path.display()))?;
            Some(BufWriter::new(file))
        }
        None => None,
    };

    let summary = execute_move(&args, report_writer.as_mut())?;

    let footer = format!(
        "Move Summary: processed={}, moved={}, skipped_existing={}, missing_source={}, failed={}, truncated={}, dry_run={}, elapsed={} ms\n",
        summary.processed,
        summary.moved,
        summary.skipped_existing,
        summary.missing_source,
        summary.failed,
        summary.truncated,
        args.exec.dry_run,
        summary.elapsed_ms
    );

    if let Some(ref mut writer) = report_writer {
        writer
            .write_all(footer.as_bytes())
            .and_then(|_| writer.flush())
            .map_err(|e| format!("Failed to write report: {e}"))?;
        if !args.exec.worker
            && let Some(ref out_path) = args.exec.output
        {
            println!("Report written to {}", out_path.display());
        }
    } else {
        print!("{footer}");
    }

    Ok(())
}

pub fn execute_move(
    args: &MoveFilesArgs,
    mut report_writer: Option<&mut BufWriter<File>>,
) -> Result<MoveSummary, String> {
    let start = Instant::now();
    if !args.exec.dry_run {
        fs::create_dir_all(&args.destination).map_err(|e| {
            format!(
                "Failed to create destination directory {}: {e}",
                args.destination.display()
            )
        })?;
    }

    let file = File::open(&args.csv_path)
        .map_err(|e| format!("Failed to open CSV {}: {e}", args.csv_path.display()))?;
    let reader = BufReader::new(file);

    let mut col_idx: Option<usize> = args.column.parse::<usize>().ok();
    let mut header_processed = !args.has_header;
    let mut summary = MoveSummary::default();

    for (line_num, line_res) in reader.lines().enumerate() {
        let line = line_res.map_err(|e| format!("Failed reading line {}: {e}", line_num + 1))?;
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }

        let fields = parse_csv_line(trimmed, args.delimiter);

        if !header_processed {
            header_processed = true;
            if col_idx.is_none() {
                col_idx = fields
                    .iter()
                    .position(|h| h.trim().eq_ignore_ascii_case(args.column.trim()));
            }
            if col_idx.is_none() {
                return Err(format!(
                    "Column '{}' not found in CSV header: {:?}",
                    args.column, fields
                ));
            }
            continue;
        }

        if let Some(max_rows) = args.exec.limit
            && summary.processed >= max_rows
        {
            summary.truncated = true;
            break;
        }
        summary.processed += 1;

        let idx = col_idx.ok_or_else(|| {
            format!(
                "Invalid column '{}' (provide a 0-based index or use --has-header)",
                args.column
            )
        })?;

        let Some(raw_path) = fields.get(idx).map(|s| s.trim()) else {
            summary.failed += 1;
            log_line(
                report_writer.as_deref_mut(),
                &format!("ERROR line {}: missing column index {}", line_num + 1, idx),
            );
            continue;
        };

        if raw_path.is_empty() {
            continue;
        }

        let src = Path::new(raw_path);
        if !src.exists() {
            summary.missing_source += 1;
            log_line(
                report_writer.as_deref_mut(),
                &format!("MISSING line {}: {}", line_num + 1, src.display()),
            );
            continue;
        }

        let target = match resolve_target_path(src, &args.destination, args.preserve_structure) {
            Some(p) => p,
            None => {
                summary.failed += 1;
                log_line(
                    report_writer.as_deref_mut(),
                    &format!("ERROR line {}: cannot determine filename for {}", line_num + 1, src.display()),
                );
                continue;
            }
        };

        if target.exists() && !args.overwrite {
            summary.skipped_existing += 1;
            log_line(
                report_writer.as_deref_mut(),
                &format!("SKIPPED (exists) {}: {}", src.display(), target.display()),
            );
            continue;
        }

        if args.exec.dry_run {
            summary.moved += 1;
            log_line(
                report_writer.as_deref_mut(),
                &format!("DRY-RUN {} -> {}", src.display(), target.display()),
            );
            continue;
        }

        match move_file_cross_device(src, &target, args.overwrite) {
            Ok(()) => {
                summary.moved += 1;
                log_line(
                    report_writer.as_deref_mut(),
                    &format!("MOVED {} -> {}", src.display(), target.display()),
                );
            }
            Err(e) => {
                summary.failed += 1;
                log_line(
                    report_writer.as_deref_mut(),
                    &format!("FAILED {} -> {}: {}", src.display(), target.display(), e),
                );
            }
        }
    }

    summary.elapsed_ms = start.elapsed().as_millis();
    Ok(summary)
}

fn resolve_target_path(src: &Path, destination: &Path, preserve_structure: bool) -> Option<PathBuf> {
    if preserve_structure {
        let mut rel = PathBuf::new();
        for comp in src.components() {
            match comp {
                Component::Normal(part) => rel.push(part),
                Component::Prefix(_) | Component::RootDir | Component::CurDir | Component::ParentDir => {}
            }
        }
        if rel.as_os_str().is_empty() {
            None
        } else {
            Some(destination.join(rel))
        }
    } else {
        src.file_name().map(|name| destination.join(name))
    }
}

fn move_file_cross_device(src: &Path, target: &Path, overwrite: bool) -> Result<(), String> {
    if let Some(parent) = target.parent().filter(|p| !p.as_os_str().is_empty()) {
        fs::create_dir_all(parent)
            .map_err(|e| format!("create parent dir {}: {e}", parent.display()))?;
    }

    if overwrite && target.exists() {
        fs::remove_file(target)
            .map_err(|e| format!("remove existing {}: {e}", target.display()))?;
    }

    match fs::rename(src, target) {
        Ok(()) => Ok(()),
        Err(_) => {
            let file_name = target
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("tmp");
            let tmp_target = target.with_file_name(format!(".{file_name}.lintx.tmp"));
            fs::copy(src, &tmp_target)
                .map_err(|e| format!("copy failed: {e}"))?;
            if let Err(e) = fs::rename(&tmp_target, target) {
                let _ = fs::remove_file(&tmp_target);
                return Err(format!("rename temp target failed: {e}"));
            }
            fs::remove_file(src)
                .map_err(|e| format!("copied to destination but failed to remove source: {e}"))?;
            Ok(())
        }
    }
}

fn parse_csv_line(line: &str, delimiter: char) -> Vec<String> {
    let mut fields = Vec::new();
    let mut current = String::new();
    let mut chars = line.chars().peekable();
    let mut in_quotes = false;

    while let Some(c) = chars.next() {
        if in_quotes {
            if c == '"' {
                if chars.peek() == Some(&'"') {
                    chars.next();
                    current.push('"');
                } else {
                    in_quotes = false;
                }
            } else {
                current.push(c);
            }
        } else if c == '"' && current.is_empty() {
            in_quotes = true;
        } else if c == delimiter {
            fields.push(std::mem::take(&mut current));
        } else {
            current.push(c);
        }
    }
    fields.push(current);
    fields
}

fn log_line(writer: Option<&mut BufWriter<File>>, msg: &str) {
    if let Some(w) = writer {
        let _ = writeln!(w, "{msg}");
    } else {
        println!("{msg}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_dir(prefix: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("{prefix}-{nanos}"));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn base_args(csv_path: PathBuf, destination: PathBuf) -> MoveFilesArgs {
        MoveFilesArgs {
            csv_path,
            destination,
            column: "0".to_string(),
            has_header: false,
            delimiter: ',',
            preserve_structure: false,
            overwrite: false,
            exec: ExecutionOptions::default(),
        }
    }

    #[test]
    fn moves_files_listed_in_csv_by_header_name() {
        let base = temp_dir("lintx-move-header");
        let src_dir = base.join("src");
        let dest_dir = base.join("dest");
        fs::create_dir_all(&src_dir).unwrap();

        let f1 = src_dir.join("a,1.pdf");
        let f2 = src_dir.join("b.pdf");
        fs::write(&f1, b"pdf-1").unwrap();
        fs::write(&f2, b"pdf-2").unwrap();

        let csv = base.join("files.csv");
        fs::write(
            &csv,
            format!(
                "id,file_path,note\n1,\"{}\",ok\n2,{},ok\n3,{},missing\n",
                f1.display(),
                f2.display(),
                src_dir.join("nope.pdf").display()
            ),
        )
        .unwrap();

        let mut args = base_args(csv, dest_dir.clone());
        args.has_header = true;
        args.column = "file_path".to_string();

        let summary = execute_move(&args, None).unwrap();

        assert_eq!(summary.moved, 2);
        assert_eq!(summary.missing_source, 1);
        assert_eq!(summary.failed, 0);
        assert!(!summary.truncated);
        assert!(!f1.exists());
        assert!(!f2.exists());
        assert!(dest_dir.join("a,1.pdf").exists());
        assert!(dest_dir.join("b.pdf").exists());

        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn dry_run_and_limit_preview_without_moving() {
        let base = temp_dir("lintx-move-dry");
        let src_dir = base.join("src");
        let dest_dir = base.join("dest");
        fs::create_dir_all(&src_dir).unwrap();

        let f1 = src_dir.join("keep1.pdf");
        let f2 = src_dir.join("keep2.pdf");
        fs::write(&f1, b"data1").unwrap();
        fs::write(&f2, b"data2").unwrap();

        let csv = base.join("files.csv");
        fs::write(&csv, format!("{}\n{}\n", f1.display(), f2.display())).unwrap();

        let mut args = base_args(csv, dest_dir.clone());
        args.exec.dry_run = true;
        args.exec.limit = Some(1);

        let summary = execute_move(&args, None).unwrap();

        assert_eq!(summary.processed, 1);
        assert_eq!(summary.moved, 1);
        assert!(summary.truncated);
        assert!(f1.exists());
        assert!(f2.exists());
        assert!(!dest_dir.exists());

        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn skips_existing_when_overwrite_is_false() {
        let base = temp_dir("lintx-move-skip");
        let src_dir = base.join("src");
        let dest_dir = base.join("dest");
        fs::create_dir_all(&src_dir).unwrap();
        fs::create_dir_all(&dest_dir).unwrap();

        let f1 = src_dir.join("dup.pdf");
        let existing = dest_dir.join("dup.pdf");
        fs::write(&f1, b"new").unwrap();
        fs::write(&existing, b"old").unwrap();

        let csv = base.join("files.csv");
        fs::write(&csv, format!("{}\n", f1.display())).unwrap();

        let args = base_args(csv, dest_dir);
        let summary = execute_move(&args, None).unwrap();

        assert_eq!(summary.moved, 0);
        assert_eq!(summary.skipped_existing, 1);
        assert_eq!(fs::read(&existing).unwrap(), b"old");
        assert!(f1.exists());

        let _ = fs::remove_dir_all(&base);
    }
}
