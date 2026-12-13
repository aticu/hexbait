//! Implements the state for the hexbait parser.

use std::{borrow::Cow, path::PathBuf, sync::Arc};

use hexbait_builtin_parsers::BUILTIN_WORLD;
use hexbait_common::AbsoluteOffset;
use hexbait_lang::compile::{CompileResult, Diagnostics, InputFile, World, compile_files};

/// The type of parser to use.
#[derive(Debug, PartialEq, Eq, Clone)]
pub enum ParseType {
    /// Use no parser.
    None,
    /// Use a built-in parser.
    Builtin(Box<str>),
}

impl ParseType {
    /// Returns a string representation of the parse type.
    pub fn as_str(&self) -> Cow<'_, str> {
        match self {
            ParseType::None => Cow::Borrowed("none"),
            ParseType::Builtin(name) => Cow::Borrowed(name),
        }
    }
}

/// The state of the hexbait parser.
pub struct ParseState {
    /// The name of the type that should be parsed.
    pub parse_type: ParseType,
    /// The offset at which to parse.
    pub parse_offset: AbsoluteOffset,
    /// The path to the custom parser definitions.
    custom_parsers: Vec<PathBuf>,
    /// The parsing world that contains user parser definitions.
    user_world: Option<Arc<World>>,
    /// Diagnostics from compiling the user world.
    user_diagnostics: Option<Diagnostics>,
}

impl ParseState {
    /// Creates a new parse state.
    pub fn new(custom_parsers: Vec<PathBuf>) -> ParseState {
        let mut state = ParseState {
            parse_type: ParseType::None,
            parse_offset: AbsoluteOffset::from(0),
            custom_parsers,
            user_world: None,
            user_diagnostics: None,
        };
        state.compile_user_world();

        state
    }

    /// The compiled user world.
    pub fn user_world(&self) -> Option<&Arc<World>> {
        self.user_world.as_ref()
    }

    /// The diagnostics from compiling the user world.
    pub fn user_diagnostics(&self) -> Option<&Diagnostics> {
        self.user_diagnostics.as_ref()
    }

    /// Compiles the user world.
    fn compile_user_world(&mut self) {
        let mut files = Vec::new();
        for path in &self.custom_parsers {
            let name = path.to_string_lossy();
            let content = std::fs::read_to_string(path).unwrap_or(String::new());
            files.push((name, content));
        }
        let mapped_files = files
            .iter()
            .map(|(name, content)| InputFile::from_name_and_content(name, content))
            .collect::<Vec<_>>();

        (self.user_world, self.user_diagnostics) =
            match compile_files(&mapped_files, &BUILTIN_WORLD) {
                CompileResult::NoDiagnostics { ir: _, world } => (Some(Arc::new(world)), None),
                CompileResult::WithWarnings {
                    ir: _,
                    world,
                    diagnostics,
                } => (Some(Arc::new(world)), Some(diagnostics)),
                CompileResult::Failure { diagnostics } => (None, Some(diagnostics)),
            };
    }

    /// Performs necessary bookkeeping at the end of a frame.
    pub fn end_of_frame(&mut self) {
        self.compile_user_world();
    }
}
