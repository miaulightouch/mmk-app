use std::process::Command;

fn main() {
    // The commit this is built from (MMK_COMMIT when set, else git's HEAD), for the log and `/health`.
    println!("cargo:rerun-if-env-changed=MMK_COMMIT");
    let git = |args: &[&str]| {
        let out = Command::new("git")
            .args(args)
            .output()
            .ok()
            .filter(|o| o.status.success())?;
        Some(String::from_utf8_lossy(&out.stdout).trim().to_string()).filter(|s| !s.is_empty())
    };
    // HEAD changes on a checkout, its log on every commit (in a worktree both are in its own git folder).
    for file in ["HEAD", "logs/HEAD"] {
        if let Some(p) = git(&["rev-parse", "--path-format=absolute", "--git-path", file])
            .filter(|p| std::path::Path::new(p).exists())
        {
            println!("cargo:rerun-if-changed={p}");
        }
    }
    let commit = std::env::var("MMK_COMMIT")
        .ok()
        .filter(|c| !c.trim().is_empty())
        .or_else(|| git(&["rev-parse", "--short=7", "HEAD"]))
        .unwrap_or_else(|| "unknown".into());
    println!("cargo:rustc-env=MMK_COMMIT={}", commit.trim());
    tauri_build::build()
}
