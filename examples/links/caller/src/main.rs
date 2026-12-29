use std::process::ExitCode;

fn main() -> ExitCode {
    let folder = std::env::args().nth(1).unwrap_or_else(|| "..".into());
    match links_check::check_folder(&folder) {
        Ok(report) => {
            for item in &report.broken {
                println!("{}:{}: {}: {}", item.file, item.line, item.target, item.reason);
            }
            println!(
                "checked {} links in {} files, {} broken",
                report.links,
                report.files,
                report.broken_count()
            );
            if report.is_ok() { ExitCode::SUCCESS } else { ExitCode::FAILURE }
        }
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::FAILURE
        }
    }
}
