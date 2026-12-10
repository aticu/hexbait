//! Implements the compiler-side of the language.

pub mod ast;
mod diagnostics;
pub mod ir;
mod lexer;
pub mod parser;
mod span;
mod syntax;
mod world;

use std::sync::Arc;

pub use diagnostics::{Diagnostic, DiagnosticEmitter, Diagnostics, RgbColor, Style};
pub use span::Span;
pub use world::{FileId, StructId, World};

use crate::compile::{
    ir::{ReplStatement, check_files, check_repl_statement, lower_file, lower_repl_statement},
    parser::{parse_expr, parse_file},
    world::WorldRef,
};

/// The result of a successful compilation.
pub enum CompileResult<Ir> {
    /// The compilation succeeded without diagnostics.
    NoDiagnostics {
        /// The resulting IR.
        ir: Ir,
        /// The resulting world.
        world: World,
    },
    /// The compilation succeeded with warnings.
    WithWarnings {
        /// The resulting IR.
        ir: Ir,
        /// The resulting world.
        world: World,
        /// The diagnostics containing the warnings.
        diagnostics: Diagnostics,
    },
    ///  The compilations failed.
    Failure {
        /// The resulting diagnostics.
        diagnostics: Diagnostics,
    },
}

/// The name of a file.
#[derive(Debug, Clone)]
pub struct FileName {
    /// The name of the file.
    full_name: Box<str>,
}

impl FileName {
    /// The semantic name of the file.
    ///
    /// This strips the `.hbl` extension and other decorators.
    pub fn semantic_name(&self) -> &str {
        std::path::Path::new(&*self.full_name)
            .file_name()
            .unwrap()
            .to_str()
            .unwrap()
            .trim_suffix(".hbl")
    }

    /// The full name of the file.
    pub fn full_name(&self) -> &str {
        &self.full_name
    }
}

/// A file as input to a compilation.
pub struct InputFile<'input> {
    /// The name of the file.
    name: &'input str,
    /// The content of the file.
    content: &'input str,
}

impl<'input> InputFile<'input> {
    /// Creates an input file from a name and file content.
    pub const fn from_name_and_content(
        name: &'input str,
        content: &'input str,
    ) -> InputFile<'input> {
        InputFile { name, content }
    }
}

/// Comppiles the builtin world.
pub fn compile_builtin_world(files: &[InputFile<'_>]) -> CompileResult<()> {
    compile_files_impl(files, None)
}

/// Compiles files to a [`World`].
pub fn compile_files(files: &[InputFile<'_>], builtin_world: &'static World) -> CompileResult<()> {
    compile_files_impl(files, Some(builtin_world))
}

/// Compiles files to a [`World`].
fn compile_files_impl(
    files: &[InputFile<'_>],
    parent_world: Option<&'static World>,
) -> CompileResult<()> {
    let mut diagnostics = Diagnostics::new(files, parent_world.map(WorldRef::Static));

    let mut lowered_files = Vec::new();
    for (i, file) in files.iter().enumerate() {
        let file_id = if parent_world.is_some() {
            FileId::User(i as u16)
        } else {
            FileId::Builtin(i as u16)
        };

        let parse = parse_file(file.content, file_id);
        diagnostics.add_diagnostics(parse.diagnostics);
        lowered_files.push(lower_file(
            parse.ast,
            &mut diagnostics,
            file_id,
            file.content.into(),
            FileName {
                full_name: file.name.into(),
            },
        ));
    }

    let world = check_files(lowered_files, &mut diagnostics, parent_world);

    if diagnostics.contains_errors() {
        CompileResult::Failure { diagnostics }
    } else if diagnostics.is_empty() {
        CompileResult::NoDiagnostics { ir: (), world }
    } else {
        CompileResult::WithWarnings {
            ir: (),
            world,
            diagnostics,
        }
    }
}

/// Compiles a REPL statement to IR.
pub fn compile_repl_statement(
    content: &str,
    builtin_world: &'static World,
    user_world: Option<Arc<World>>,
) -> CompileResult<ReplStatement> {
    let world_ref = if let Some(user_world) = user_world.clone() {
        WorldRef::Dynamic(user_world)
    } else {
        WorldRef::Static(builtin_world)
    };

    let name = "repl_input";

    let mut diagnostics = Diagnostics::new(
        &[InputFile::from_name_and_content(name, content)],
        Some(world_ref),
    );
    let file_id = FileId::Repl;

    let parse = parse_expr(content, file_id);
    diagnostics.add_diagnostics(parse.diagnostics);
    let ir = lower_repl_statement(parse.ast, &mut diagnostics, file_id);
    let world = check_repl_statement(&ir, &mut diagnostics, builtin_world, user_world, content);

    if diagnostics.contains_errors() {
        CompileResult::Failure { diagnostics }
    } else if diagnostics.is_empty() {
        CompileResult::NoDiagnostics { ir, world }
    } else {
        CompileResult::WithWarnings {
            ir,
            world,
            diagnostics,
        }
    }
}
