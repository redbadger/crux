use std::path::PathBuf;

use anyhow::Result;
use clap::{Parser, ValueEnum};
use crux_core::type_generation::facet::{BoltFfi, Config, TypeRegistry};
use log::info;

use app::App;

/// The languages for which this example generates types. Type generation
/// supports nested effects only in Swift.
#[derive(Copy, Clone, PartialEq, Eq, PartialOrd, Ord, ValueEnum)]
enum Language {
    Swift,
}

#[derive(Parser)]
#[command(version, about, long_about = None)]
struct Args {
    #[arg(short, long, value_enum)]
    language: Language,
    #[arg(short, long)]
    output_dir: PathBuf,
}

fn main() -> Result<()> {
    pretty_env_logger::init();
    let args = Args::parse();

    // The host registers its own types and the types of the account package.
    let typegen_app = TypeRegistry::new()
        .register_app::<App>()?
        .build()?
        // Where `boltffi pack` puts the Swift bindings, so that the generated
        // `Core` can be constructed with nothing but a handler. The generated
        // package is `App`, so the BoltFFI package has a different name.
        .boltffi(BoltFfi::new().swift("AppFfi"));

    match args.language {
        Language::Swift => {
            info!("Typegen for Swift");
            let config = Config::builder("App", &args.output_dir)
                // The BoltFFI package the generated one depends on declares
                // these, and SPM will not link a package with a lower
                // deployment target.
                .platform(".iOS(.v16)")
                .platform(".macOS(.v13)")
                .build();
            typegen_app.swift(&config)?;
        }
    }

    Ok(())
}
