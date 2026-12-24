use clap::{Args, ValueEnum};
use std::fs::{self, OpenOptions};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Copy, Clone, Debug, Eq, PartialEq, ValueEnum)]
pub enum RunMode {
    Foreground,
    Background,
}

/// Shared execution options available across all lintx commands.
#[derive(Args, Debug, Clone)]
pub struct ExecutionOptions {
    /// Preview actions / limit scan without writing output files or modifying the filesystem
    #[arg(short = 'n', long = "dry-run", default_value_t = false)]
    pub dry_run: bool,

    /// Maximum number of files/rows to process (useful with --dry-run on large directories)
    #[arg(short = 'l', long = "limit")]
    pub limit: Option<u64>,

    /// Execution mode: foreground (default) or background
    #[arg(short = 'm', long = "mode", value_enum, default_value_t = RunMode::Foreground)]
    pub mode: RunMode,

    /// Shorthand for --mode background
    #[arg(short = 'b', long = "background", default_value_t = false)]
    pub background: bool,

    /// Write report/summary to FILE
    #[arg(short = 'o', long = "output")]
    pub output: Option<PathBuf>,

    /// Internal flag used when spawning the detached background worker
    #[arg(long = "worker", hide = true)]
    pub worker: bool,
}

impl Default for ExecutionOptions {
    fn default() -> Self {
        Self {
            dry_run: false,
            limit: None,
            mode: RunMode::Foreground,
            background: false,
            output: None,
            worker: false,
        }
    }
}

impl ExecutionOptions {
    pub fn is_background(&self) -> bool {
        self.background || self.mode == RunMode::Background
    }

    pub fn spawn_background(
        &self,
        subcommand: &str,
        subcommand_args: &[String],
        default_prefix: &str,
        default_ext: &str,
    ) -> Result<(), String> {
        let exe = std::env::current_exe()
            .map_err(|e| format!("Failed to locate current executable: {e}"))?;

        let out_path = self.output.clone().unwrap_or_else(|| {
            let ts = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|d| d.as_secs())
                .unwrap_or(0);
            PathBuf::from(format!("{default_prefix}-{ts}.{default_ext}"))
        });

        if let Some(parent) = out_path.parent().filter(|p| !p.as_os_str().is_empty()) {
            fs::create_dir_all(parent).map_err(|e| {
                format!("Failed to create output directory {}: {e}", parent.display())
            })?;
        }

        let err_log_path = PathBuf::from(format!("{}.err.log", out_path.display()));
        let err_log_file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&err_log_path)
            .map_err(|e| format!("Failed to open background log {}: {e}", err_log_path.display()))?;

        let mut cmd = Command::new(exe);
        cmd.arg(subcommand)
            .args(subcommand_args)
            .arg("--worker")
            .arg("--mode")
            .arg("foreground")
            .arg("--output")
            .arg(&out_path);

        if self.dry_run {
            cmd.arg("--dry-run");
        }
        if let Some(limit) = self.limit {
            cmd.arg("--limit").arg(limit.to_string());
        }

        cmd.stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::from(err_log_file));

        detach_command(&mut cmd);

        let child = cmd
            .spawn()
            .map_err(|e| format!("Failed to spawn background worker: {e}"))?;

        println!(
            "Started background job (PID: {})\n  Command : {}\n  Output  : {}\n  ErrLog  : {}",
            child.id(),
            subcommand,
            out_path.display(),
            err_log_path.display()
        );
        Ok(())
    }
}

#[cfg(windows)]
fn detach_command(cmd: &mut Command) {
    use std::os::windows::process::CommandExt;
    const DETACHED_PROCESS: u32 = 0x0000_0008;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    cmd.creation_flags(DETACHED_PROCESS | CREATE_NO_WINDOW);
}

#[cfg(unix)]
fn detach_command(cmd: &mut Command) {
    use std::os::unix::process::CommandExt;
    cmd.process_group(0);
}

#[cfg(not(any(windows, unix)))]
fn detach_command(_cmd: &mut Command) {}
