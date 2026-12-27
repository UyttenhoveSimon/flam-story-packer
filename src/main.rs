mod audio;
mod catalog;
mod flam;
mod lang;
mod pack;
mod screen;
mod story;
mod system;
mod web;

use std::io::Write;
use std::path::PathBuf;

use anyhow::Result;
use clap::{Parser, Subcommand};

use flam::{Flam, story_id};
use lang::Lang;
use story::Story;

/// Manage the stories of a Flam plugged in over USB. Opens the web interface by default.
#[derive(Parser)]
#[command(version)]
struct Cli {
    /// Where the Flam is mounted (found automatically by default)
    #[arg(long, global = true, value_name = "FOLDER")]
    flam: Option<PathBuf>,
    /// Language of messages and spoken titles (system language by default)
    #[arg(long, global = true)]
    lang: Option<Lang>,
    #[command(subcommand)]
    command: Option<Command>,
}

#[derive(Subcommand)]
enum Command {
    /// Open the web interface (default)
    Web {
        /// Folder holding your stories (default: ~/Histoires)
        folder: Option<PathBuf>,
    },
    /// List the stories on the Flam
    #[command(alias = "liste")]
    List,
    /// Add a folder (one file = one story) or an audiobook
    #[command(alias = "ajouter")]
    Add {
        source: PathBuf,
        /// Displayed title (default: folder name or title of the file)
        #[arg(long)]
        title: Option<String>,
        /// Play the files of a folder one after the other, like chapters
        #[arg(long)]
        chain: bool,
        /// Show what would be added without writing anything
        #[arg(long)]
        dry_run: bool,
    },
    /// Remove a story added by this tool
    #[command(alias = "retirer")]
    Remove { title: String },
}

fn main() -> Result<()> {
    let cli = Cli::parse();
    let system = || sys_locale::get_locale().and_then(|locale| Lang::parse(&locale));
    let lang = cli.lang.or_else(system).unwrap_or(Lang::En);
    lang.set_current();

    let open = || Flam::open(cli.flam.as_deref());
    match cli.command.unwrap_or(Command::Web { folder: None }) {
        Command::Web { folder } => web::serve(folder, cli.flam)?,
        Command::List => {
            for entry in open()?.stories()? {
                let mark = if entry.ours { " *" } else { "" };
                println!("{}{mark}", entry.title);
            }
        }
        Command::Add { source, title, chain, dry_run } => {
            let story = Story::from_path(&source, title, chain, lang)?;
            println!("{story}");
            if !dry_run {
                // Tout vérifier avant la conversion, qui peut être longue.
                let flam = open()?;
                flam.check_absent(&story.title)?;
                println!("{}", msg!("Conversion…", "Converting…", "Konvertierung…", "Conversione…"));
                flam.add(&story.title, story.render()?, |done, total| {
                    print!("\r{:.1} / {:.1} MB", done as f64 / 1e6, total as f64 / 1e6);
                    let _ = std::io::stdout().flush();
                })?;
                println!();
                println!(
                    "{}",
                    msg!(
                        "Ajoutée. Éjecte la Flam avant de la débrancher.",
                        "Added. Eject the Flam before unplugging it.",
                        "Hinzugefügt. Wirf die Flam aus, bevor du sie abziehst.",
                        "Aggiunta. Espelli la Flam prima di scollegarla.",
                    )
                );
            }
        }
        Command::Remove { title } => {
            open()?.remove(&story_id(&title))?;
            println!("{}", msg!("Retirée.", "Removed.", "Entfernt.", "Rimossa."));
        }
    }
    Ok(())
}
