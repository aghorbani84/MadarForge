//! Desktop entry point for the MadarForge workbench.

#![forbid(unsafe_code)]

use std::path::PathBuf;

fn main() -> eframe::Result<()> {
    let mut args = std::env::args().skip(1);
    let project = match args.next() {
        Some(flag) if flag == "--help" || flag == "-h" => {
            println!(
                "madarforge-workbench [PROJECT_DIR]\n\n\
                 Opens the graphical workbench. With no argument, opens empty.\n\
                 Project loading, building and ERC use the same crates as the CLI."
            );
            return Ok(());
        }
        Some(path) => Some(PathBuf::from(path)),
        None => None,
    };
    madarforge_ui::app::run(project)
}
