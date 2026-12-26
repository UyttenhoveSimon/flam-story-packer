mod audio;
mod flam;
mod screen;
mod story;
mod web;

use std::io::Write;
use std::path::PathBuf;

use anyhow::Result;
use clap::{Parser, Subcommand};

use flam::{Flam, story_id};
use story::Story;

/// Gère les histoires d'une Flam branchée en USB. Sans commande, ouvre l'interface web.
#[derive(Parser)]
#[command(version)]
struct Cli {
    /// Emplacement de la Flam (détecté automatiquement par défaut)
    #[arg(long, global = true, value_name = "DOSSIER")]
    flam: Option<PathBuf>,
    #[command(subcommand)]
    command: Option<Command>,
}

#[derive(Subcommand)]
enum Command {
    /// Ouvre l'interface web (par défaut)
    Web {
        /// Dossier des histoires de l'ordinateur (par défaut : ~/Histoires)
        dossier: Option<PathBuf>,
    },
    /// Liste les histoires présentes sur la Flam
    Liste,
    /// Ajoute un dossier (un fichier = une histoire) ou un livre audio
    Ajouter {
        source: PathBuf,
        /// Titre affiché (par défaut : nom du dossier ou titre du fichier)
        #[arg(long)]
        titre: Option<String>,
        /// Lit les fichiers d'un dossier à la suite, comme des chapitres
        #[arg(long)]
        enchainer: bool,
        /// Montre ce qui serait ajouté, sans rien écrire
        #[arg(long)]
        apercu: bool,
    },
    /// Retire une histoire ajoutée par cet outil
    Retirer { titre: String },
}

fn main() -> Result<()> {
    let cli = Cli::parse();
    let open = || Flam::open(cli.flam.as_deref());
    match cli.command.unwrap_or(Command::Web { dossier: None }) {
        Command::Web { dossier } => web::serve(dossier, cli.flam)?,
        Command::Liste => {
            for entry in open()?.stories()? {
                let mark = if entry.ours { " (ajoutée)" } else { "" };
                println!("{}{mark}", entry.title);
            }
        }
        Command::Ajouter { source, titre, enchainer, apercu } => {
            let story = Story::from_path(&source, titre, enchainer)?;
            println!("{story}");
            if !apercu {
                // Tout vérifier avant la conversion, qui peut être longue.
                let flam = open()?;
                flam.check_absent(&story.title)?;
                println!("Conversion…");
                flam.add(&story.title, &story.render()?, |done, total| {
                    print!("\rCopie : {:.1} / {:.1} Mo", done as f64 / 1e6, total as f64 / 1e6);
                    let _ = std::io::stdout().flush();
                })?;
                println!();
                println!("« {} » ajoutée. Éjecte la Flam avant de la débrancher.", story.title);
            }
        }
        Command::Retirer { titre } => {
            open()?.remove(&story_id(&titre))?;
            println!("« {titre} » retirée.");
        }
    }
    Ok(())
}
