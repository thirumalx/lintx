use std::fs;
use std::path::PathBuf;
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

#[test]
fn cli_moves_five_files_from_csv() {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let base = std::env::temp_dir().join(format!("lintx-it-{nanos}"));
    let src = base.join("source");
    let sub = src.join("sub");
    let dest = base.join("destination");
    fs::create_dir_all(&sub).unwrap();

    let files = vec![
        src.join("doc1.pdf"),
        src.join("doc2.pdf"),
        sub.join("doc3.pdf"),
        sub.join("doc4.pdf"),
        src.join("doc5.pdf"),
    ];
    for (i, path) in files.iter().enumerate() {
        fs::write(path, format!("sample-content-{}", i + 1)).unwrap();
    }

    let csv_path = base.join("files_to_move.csv");
    let mut csv = String::from("id,file_path,category\n");
    for (i, path) in files.iter().enumerate() {
        csv.push_str(&format!("{},{},test\n", i + 1, path.display()));
    }
    fs::write(&csv_path, csv).unwrap();

    let bin = PathBuf::from(env!("CARGO_BIN_EXE_lintx"));
    let output = Command::new(bin)
        .args([
            "move-files",
            csv_path.to_str().unwrap(),
            dest.to_str().unwrap(),
            "--has-header",
            "--column",
            "file_path",
            "--mode",
            "foreground",
        ])
        .output()
        .unwrap();

    assert!(
        output.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("moved=5"), "stdout was: {stdout}");

    for (i, path) in files.iter().enumerate() {
        assert!(!path.exists(), "source should be moved: {}", path.display());
        let moved_path = dest.join(path.file_name().unwrap());
        assert_eq!(
            fs::read_to_string(&moved_path).unwrap(),
            format!("sample-content-{}", i + 1)
        );
    }

    let _ = fs::remove_dir_all(&base);
}
