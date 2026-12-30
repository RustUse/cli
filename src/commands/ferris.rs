//! Displays a RustUse Ferris greeting.

use anyhow::Result;
use clap::{Args, ValueEnum};

use crate::output::Output;

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, ValueEnum)]
pub enum FerrisGreeting {
    /// Displays the original RustUse greeting.
    #[default]
    Classic,

    /// Introduces Ferris and friends from other ecosystems.
    Friends,

    /// Presents RustUse as a cross-ecosystem development tool.
    Universal,

    /// Presents RustUse as a translator between ecosystems.
    Translator,
}

impl FerrisGreeting {
    const fn message(self) -> &'static str {
        match self {
            Self::Classic => "🦀 Hello from Ferris! Welcome to RustUse.",
            Self::Friends => "🦀 Hello from Ferris and Friends 🦀🐋🐘! Welcome to RustUse.",
            Self::Universal => "🦀 One tool. Many languages and ecosystems. Welcome to RustUse.",
            Self::Translator => {
                "🦀 Ferris is ready to translate across languages, tools, and ecosystems."
            },
        }
    }
}

#[derive(Debug, Default, Args)]
pub struct FerrisArgs {
    /// Selects the greeting Ferris displays.
    #[arg(value_enum, default_value_t)]
    pub greeting: FerrisGreeting,
}

pub fn run(args: FerrisArgs, output: Output) -> Result<()> {
    output.record("ferris", "ok", args.greeting.message())
}
