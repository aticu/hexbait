//! Implements diagnostics for parsing the hexbait language.
//!
//! This is different from diagnostics that occur while evaluating the language.

use std::{io, slice};

use crate::compile::{FileId, FileName, InputFile, Span, world::WorldRef};

use codespan_reporting::files::Files;
pub use custom_emitter::{DiagnosticEmitter, RgbColor, Style};

mod custom_emitter;

/// A diagnostic that occurred while parsing the hexbait language.
#[derive(Debug, Clone)]
pub struct Diagnostic {
    /// The level of the diagnostic.
    level: DiagnosticLevel,
    /// The message of this diagnostic.
    message: String,
    /// The main label of this diagnostic.
    main_label: Label,
    /// The additional labels of this diagnostic.
    additional_labels: Vec<Label>,
    /// An optional help message.
    help: Option<String>,
}

impl Diagnostic {
    /// Creates a new diagnostic.
    fn new(level: DiagnosticLevel, message: impl ToString, main_label: Label) -> Diagnostic {
        Diagnostic {
            level,
            message: message.to_string(),
            main_label,
            additional_labels: Vec::new(),
            help: None,
        }
    }

    /// Creates a new error.
    pub fn error(message: impl ToString, main_label: Label) -> Diagnostic {
        Diagnostic::new(DiagnosticLevel::Error, message, main_label)
    }

    /// Creates a new warning.
    pub fn warning(message: impl ToString, main_label: Label) -> Diagnostic {
        Diagnostic::new(DiagnosticLevel::Warning, message, main_label)
    }

    /// Returns the diagnostic with the added label.
    pub fn with_label(mut self, label: Label) -> Self {
        self.add_label(label);
        self
    }

    /// Returns the diagnostic with the added labels.
    pub fn with_labels(mut self, labels: impl IntoIterator<Item = Label>) -> Self {
        for label in labels {
            self.add_label(label);
        }
        self
    }

    /// Adds a label to the diagnostic.
    pub fn add_label(&mut self, label: Label) {
        self.additional_labels.push(label);
    }

    /// Returns the diagnostic with the added help text.
    pub fn with_help(mut self, help: impl ToString) -> Self {
        self.add_help(help);
        self
    }

    /// Adds a help text to the diagnostic.
    pub fn add_help(&mut self, help: impl ToString) {
        self.help = Some(help.to_string());
    }

    /// The level of this diagnostic.
    pub fn level(&self) -> DiagnosticLevel {
        self.level
    }

    /// The message of this diagnostic.
    pub fn message(&self) -> &str {
        &self.message
    }

    /// The main label of this diagnostic.
    pub fn main_label(&self) -> &Label {
        &self.main_label
    }

    /// The additional labels of this diagnostic.
    pub fn additional_labels(&self) -> impl Iterator<Item = &Label> {
        self.additional_labels.iter()
    }

    /// The config used for reporting errors.
    fn reporting_config() -> codespan_reporting::term::Config {
        codespan_reporting::term::Config {
            before_label_lines: 1,
            after_label_lines: 1,
            ..Default::default()
        }
    }

    /// Turns this diagnostic into a `codespan_reporting` diagnostic.
    fn to_codespan_reporting_diagnostic(
        &self,
    ) -> codespan_reporting::diagnostic::Diagnostic<FileId> {
        use codespan_reporting::diagnostic::Severity;

        let severity = match self.level {
            DiagnosticLevel::Warning => Severity::Warning,
            DiagnosticLevel::Error => Severity::Error,
        };

        codespan_reporting::diagnostic::Diagnostic::new(severity)
            .with_message(self.message())
            .with_label(
                codespan_reporting::diagnostic::Label::primary(
                    self.main_label().span().file_id(),
                    self.main_label().span().range(),
                )
                .with_message(self.main_label().message()),
            )
            .with_labels_iter(self.additional_labels().map(|label| {
                codespan_reporting::diagnostic::Label::secondary(
                    label.span().file_id(),
                    label.span().range(),
                )
                .with_message(label.message())
            }))
            .with_notes_iter(self.help.iter().cloned())
    }

    /// Emits the diagnostic to the given writer.
    pub fn emit_to_stderr(&self, diagnostics: &Diagnostics) -> io::Result<()> {
        let diagnostic = self.to_codespan_reporting_diagnostic();

        let config = Diagnostic::reporting_config();

        match codespan_reporting::term::emit_to_write_style(
            &mut codespan_reporting::term::termcolor::StandardStream::stderr(
                codespan_reporting::term::termcolor::ColorChoice::Auto,
            ),
            &config,
            &diagnostics,
            &diagnostic,
        ) {
            Ok(()) => Ok(()),
            Err(err) => match err {
                codespan_reporting::files::Error::Io(err) => Err(err),
                _ => unreachable!("could not emit diagnostics: {err}"),
            },
        }
    }

    /// Emits the diagnostic to the given writer.
    pub fn emit_to_str(&self, diagnostics: &Diagnostics) -> io::Result<String> {
        let diagnostic = self.to_codespan_reporting_diagnostic();

        let config = Diagnostic::reporting_config();
        let mut out = String::new();

        match codespan_reporting::term::emit_to_string(&mut out, &config, &diagnostics, &diagnostic)
        {
            Ok(()) => Ok(out),
            Err(err) => match err {
                codespan_reporting::files::Error::Io(err) => Err(err),
                _ => unreachable!("could not emit diagnostics: {err}"),
            },
        }
    }

    /// Emits the diagnostic.
    pub fn emit<E: DiagnosticEmitter>(&self, emitter: &mut E, diagnostics: &Diagnostics) {
        let diagnostic = self.to_codespan_reporting_diagnostic();

        let config = Diagnostic::reporting_config();

        match codespan_reporting::term::emit_to_write_style(
            &mut custom_emitter::Emitter(emitter),
            &config,
            &diagnostics,
            &diagnostic,
        ) {
            Ok(()) => (),
            Err(err) => unreachable!("could not emit diagnostics: {err}"),
        }
    }
}

/// The level of a diagnostic.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DiagnosticLevel {
    /// The diagnostic is a warning.
    Warning,
    /// The diagnostic is an error.
    Error,
}

impl DiagnosticLevel {
    /// Whether the diagnostic is an error.
    pub fn is_err(self) -> bool {
        match self {
            DiagnosticLevel::Warning => false,
            DiagnosticLevel::Error => true,
        }
    }
}

/// An label in a diagnostic.
#[derive(Debug, Clone)]
pub struct Label {
    /// The span for this label.
    span: Span,
    /// The message for this label.
    message: String,
}

impl Label {
    /// Creates a new label.
    pub fn new(message: impl ToString, span: Span) -> Label {
        Label {
            span,
            message: message.to_string(),
        }
    }

    /// The span of this label.
    pub fn span(&self) -> Span {
        self.span
    }

    /// The message of this label.
    pub fn message(&self) -> &str {
        &self.message
    }
}

/// Contains multiple diagnostics.
#[derive(Debug, Clone)]
pub struct Diagnostics {
    /// The file names and content used for diagnostics.
    files: Vec<(FileName, String)>,
    /// The builtin world for referencing spans in it.
    parent_world: Option<WorldRef>,
    /// Whether the diagnostics contain any errors that cause a compilation failure.
    contains_errors: bool,
    /// The diagnostics themselves.
    diagnostics: Vec<Diagnostic>,
}

impl Diagnostics {
    /// Creates a new diagnostics store.
    pub fn new(files: &[InputFile], parent_world: Option<WorldRef>) -> Diagnostics {
        Diagnostics {
            files: files
                .iter()
                .map(|file| {
                    (
                        FileName {
                            full_name: file.name.into(),
                        },
                        file.content.to_string(),
                    )
                })
                .collect(),
            parent_world,
            contains_errors: false,
            diagnostics: Vec::new(),
        }
    }

    /// Adds a diagnostic to the store.
    pub fn add_diagnostic(&mut self, diagnostic: Diagnostic) {
        if diagnostic.level().is_err() {
            self.contains_errors = true;
        }

        self.diagnostics.push(diagnostic);
    }

    /// Adds multiple diagnostics to the store.
    pub fn add_diagnostics(&mut self, diagnostics: impl IntoIterator<Item = Diagnostic>) {
        let iter = diagnostics.into_iter();
        self.diagnostics.reserve(iter.size_hint().0);

        for diagnostic in iter {
            self.add_diagnostic(diagnostic);
        }
    }

    /// Whether the diagnostics contain any errors fatal for compilation.
    pub fn contains_errors(&self) -> bool {
        self.contains_errors
    }

    /// Whether the diagnostics contain an error within the given `Span`.
    pub fn contains_error_in(&self, span: Span) -> bool {
        self.diagnostics.iter().any(|diagnostic| {
            span.contains(diagnostic.main_label().span()) && diagnostic.level().is_err()
        })
    }

    /// Whether any diagnostics are contained.
    pub fn is_empty(&self) -> bool {
        self.diagnostics.is_empty()
    }

    /// Emits the diagnostics to stderr.
    pub fn emit_to_stderr(&self) {
        for diagnostic in &self.diagnostics {
            diagnostic.emit_to_stderr(self).unwrap();
        }
    }
}

impl<'a> IntoIterator for &'a Diagnostics {
    type Item = &'a Diagnostic;

    type IntoIter = slice::Iter<'a, Diagnostic>;

    fn into_iter(self) -> Self::IntoIter {
        self.diagnostics.iter()
    }
}

impl<'this> Files<'this> for &'this Diagnostics {
    type FileId = FileId;

    type Name = &'this str;

    type Source = &'this str;

    fn name(&'this self, id: Self::FileId) -> Result<Self::Name, codespan_reporting::files::Error> {
        if let Some(world) = &self.parent_world
            && world.can_resolve_file(id)
        {
            world.resolve_file_id(id).map(|s| s.name())
        } else {
            let idx = match id {
                FileId::Builtin(idx) => idx as usize,
                FileId::User(idx) => idx as usize,
                FileId::Repl => 0,
            };
            self.files.get(idx).map(|name| &name.0)
        }
        .map(|name| name.full_name())
        .ok_or(codespan_reporting::files::Error::FileMissing)
    }

    fn source(
        &'this self,
        id: Self::FileId,
    ) -> Result<Self::Source, codespan_reporting::files::Error> {
        if let Some(world) = &self.parent_world
            && world.can_resolve_file(id)
        {
            world.resolve_file_id(id).map(|s| s.content())
        } else {
            let idx = match id {
                FileId::Builtin(idx) => idx as usize,
                FileId::User(idx) => idx as usize,
                FileId::Repl => 0,
            };
            self.files.get(idx).map(|name| &*name.1)
        }
        .ok_or(codespan_reporting::files::Error::FileMissing)
    }

    fn line_index(
        &'this self,
        id: Self::FileId,
        byte_index: usize,
    ) -> Result<usize, codespan_reporting::files::Error> {
        Ok(codespan_reporting::files::line_starts(self.source(id)?)
            .collect::<Vec<_>>()
            .binary_search(&byte_index)
            .unwrap_or_else(|next_line| next_line - 1))
    }

    fn line_range(
        &'this self,
        id: Self::FileId,
        line_index: usize,
    ) -> Result<std::ops::Range<usize>, codespan_reporting::files::Error> {
        let source = self.source(id)?;
        let line_starts = codespan_reporting::files::line_starts(source).collect::<Vec<_>>();

        let line_start =
            *line_starts
                .get(line_index)
                .ok_or(codespan_reporting::files::Error::LineTooLarge {
                    given: line_index,
                    max: line_starts.len() - 1,
                })?;
        let line_end = line_starts
            .get(line_index + 1)
            .copied()
            .unwrap_or(source.len());

        Ok(line_start..line_end)
    }
}
