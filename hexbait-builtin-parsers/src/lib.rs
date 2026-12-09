//! Provides the built-in format descriptions.

#![forbid(unsafe_code)]

use std::sync::LazyLock;

use hexbait_lang::compile::{CompileResult, InputFile, World, compile_builtin_world};

include!(concat!(env!("OUT_DIR"), "/built_in.gen.rs"));

/// Returns the built-in format definitions.
fn built_in_format_descriptions() -> World {
    match compile_builtin_world(&BUILT_IN_DEFINITIONS_RAW) {
        CompileResult::NoDiagnostics { ir: _, world } => world,
        CompileResult::WithWarnings {
            ir: _,
            world: _,
            diagnostics,
        }
        | CompileResult::Failure { diagnostics } => {
            diagnostics.emit_to_stderr();
            panic!("built-in format description contained diagnostics");
        }
    }
}

/// The world of builtin format descriptions.
pub static BUILTIN_WORLD: LazyLock<World> = LazyLock::new(built_in_format_descriptions);
