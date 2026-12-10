//! Performs static analysis on the IR to ensure that the input is well formed.

use std::{collections::HashMap, sync::Arc};

use crate::compile::{
    Diagnostic, Diagnostics, FileName, Span,
    diagnostics::Label,
    ir::{
        ReplStatement, Struct,
        analysis::{
            expr::ExtraExprCtx,
            ty::{Ty, TyKind},
        },
    },
    world::{CompiledFile, CompiledStruct, FileId, LocalStructId, StructId, World, WorldType},
};

use super::File;

pub use ty::StructTy;

mod decl;
mod expr;
mod parse_ty;
mod struct_content;
mod ty;

// TODO: ensure that $last is only used if $len > 0
// TODO: ensure that loops must make progress
// TODO: ensure that there is no scope between a `recover` and the struct it references
// TODO: properly check that `_`-prefixed fields don't escape
// TODO: ensure that scopes, nested structs and endianness interact correctly with each other

/// Checks if the files are well formed.
pub fn check_files(
    files: Vec<File>,
    diagnostics: &mut Diagnostics,
    parent_world: Option<&'static World>,
) -> World {
    let mut struct_states = Vec::from_iter(files.into_iter().map(|file| FileLoweringState {
        name: file.name,
        content: Some(file.content),
        structs: Vec::from_iter(file.structs.into_iter().map(|s| StructLoweringState {
            name: s.name.clone(),
            is_private: s.is_private(),
            ir: Some(s),
            result: StructLoweringResult::NotStarted,
        })),
    }));

    let mut compiled_files = Vec::new();
    let mut ctx = AnalysisCtx::new(diagnostics, parent_world, &mut struct_states);
    for file_num in 0..ctx.struct_states.len() {
        let file_id = if parent_world.is_some() {
            FileId::User(file_num as u16)
        } else {
            FileId::Builtin(file_num as u16)
        };

        let mut structs = Vec::new();
        for i in 0..ctx.struct_states[file_num].structs.len() {
            let ty = ctx
                .ensure_lowered(
                    StructId {
                        file: file_id,
                        local_id: LocalStructId { idx: i },
                    },
                    None,
                )
                .expect("struct could be lowered");
            let ty = ty.clone();

            structs.push(CompiledStruct::new(
                ctx.struct_states[file_num].structs[i].ir.take().unwrap(),
                ty,
            ));
        }

        compiled_files.push(CompiledFile::new(
            ctx.struct_states[file_num].name.clone(),
            ctx.struct_states[file_num].content.take().unwrap(),
            structs,
        ));
    }

    let ty = match parent_world {
        Some(world) => WorldType::User {
            builtin_world: world,
        },
        None => WorldType::Builtin,
    };
    World::new(ty, compiled_files, ctx.resolved_paths)
}

/// Checks if a REPL statement is well formed.
pub fn check_repl_statement(
    repl_statement: &ReplStatement,
    diagnostics: &mut Diagnostics,
    builtin_world: &'static World,
    user_world: Option<Arc<World>>,
    content: &str,
) -> World {
    let mut struct_states = vec![FileLoweringState {
        name: FileName {
            full_name: "repl_input".into(),
        },
        content: None,
        structs: Vec::from_iter(repl_statement.structs.iter().cloned().map(|s| {
            StructLoweringState {
                name: s.name.clone(),
                is_private: s.is_private(),
                ir: Some(s),
                result: StructLoweringResult::NotStarted,
            }
        })),
    }];

    let mut ctx = AnalysisCtx::new(
        diagnostics,
        Some(user_world.as_deref().unwrap_or(builtin_world)),
        &mut struct_states,
    );
    let env = Env {
        parent: None,
        values: StructTy::empty(),
        // the endianness in expression context comes directly from the GUI
        endianness_state: EndiannessState::Set,
    };

    env.check_expr(&mut ctx, repl_statement.expr(), &ExtraExprCtx::none());

    let mut structs = Vec::new();
    for i in 0..ctx.struct_states[0].structs.len() {
        let Some(ty) = ctx.ensure_lowered(
            StructId {
                file: FileId::Repl,
                local_id: LocalStructId { idx: i },
            },
            None,
        ) else {
            continue;
        };
        let ty = ty.clone();

        structs.push(CompiledStruct::new(
            ctx.struct_states[0].structs[i].ir.take().unwrap(),
            ty,
        ));
    }

    let file = CompiledFile::new(
        FileName {
            full_name: "repl_input".into(),
        },
        content.into(),
        structs,
    );

    World::new(
        WorldType::Repl {
            builtin_world,
            user_world: user_world.clone(),
        },
        vec![file],
        ctx.resolved_paths,
    )
}

/// The result of lowering a struct.
enum StructLoweringResult {
    /// The lowering of the struct was not yet started.
    NotStarted,
    /// Lowering was started but is not yet finished.
    Started,
    /// Lowering was finished.
    Finished {
        /// The type of the struct.
        ty: StructTy,
    },
}

/// The state of lowering a single file.
struct FileLoweringState {
    /// The name of the file.
    name: FileName,
    /// The content of the file.
    content: Option<Box<str>>,
    /// The structs being lowered.
    structs: Vec<StructLoweringState>,
}

/// The state of lowering a single struct.
struct StructLoweringState {
    /// The name of the struct.
    name: Option<Box<str>>,
    /// Whether the struct is private.
    is_private: bool,
    /// The IR of the struct.
    ir: Option<Struct>,
    /// The result of lowering the struct.
    result: StructLoweringResult,
}

/// The analysis context.
struct AnalysisCtx<'ctx> {
    /// The diagnostics.
    diagnostics: &'ctx mut Diagnostics,
    /// The parent world that the new world will be built upon.
    parent_world: Option<&'ctx World>,
    /// The lowering states of all structs.
    struct_states: &'ctx mut Vec<FileLoweringState>,
    /// The resolved paths of structs.
    resolved_paths: HashMap<Span, StructId>,
}

impl<'ctx> AnalysisCtx<'ctx> {
    /// Creates a new analysis context.
    fn new(
        diagnostics: &'ctx mut Diagnostics,
        parent_world: Option<&'ctx World>,
        struct_states: &'ctx mut Vec<FileLoweringState>,
    ) -> AnalysisCtx<'ctx> {
        AnalysisCtx {
            diagnostics,
            parent_world,
            struct_states,
            resolved_paths: HashMap::new(),
        }
    }

    /// Adds a diagnostic to the analysis context.
    fn add_diagnostic(&mut self, diagnostic: Diagnostic) {
        self.diagnostics.add_diagnostic(diagnostic);
    }

    /// Ensures that the struct with the given struct ID is lowered.
    fn ensure_lowered(
        &mut self,
        struct_id: StructId,
        lowering_reason_span: Option<Span>,
    ) -> Option<&StructTy> {
        let file_id = if let Some(parent_world) = &self.parent_world
            && parent_world.can_resolve_file(struct_id.file)
        {
            return parent_world.resolve_struct_id(struct_id).map(|s| s.ty());
        } else {
            match struct_id.file {
                FileId::Builtin(idx) => idx as usize,
                FileId::User(idx) => idx as usize,
                FileId::Repl => 0,
            }
        };
        let local_id = struct_id.local_id.idx;

        match &self.struct_states[file_id].structs[local_id].result {
            StructLoweringResult::NotStarted => {
                let StructLoweringResult::NotStarted = std::mem::replace(
                    &mut self.struct_states[file_id].structs[local_id].result,
                    StructLoweringResult::Started,
                ) else {
                    unreachable!()
                };

                let mut env = Env::new_for_struct();
                for content in &self.struct_states[file_id].structs[local_id]
                    .ir
                    .clone()
                    .unwrap()
                    .content
                {
                    env.check_struct_content(self, content);
                }
                self.struct_states[file_id].structs[local_id].result =
                    StructLoweringResult::Finished { ty: env.values };
            }
            StructLoweringResult::Started => {
                let mut diagnostic = Diagnostic::error(
                    "this struct refers to itself (possibly indirectly)",
                    Label::new(
                        "cyclic struct definition",
                        self.struct_states[file_id].structs[local_id]
                            .ir
                            .as_ref()
                            .unwrap()
                            .span,
                    ),
                );
                if let Some(span) = lowering_reason_span {
                    diagnostic.add_label(Label::new("used here", span));
                }
                self.add_diagnostic(diagnostic);
                return None;
            }
            StructLoweringResult::Finished { .. } => (),
        }

        match &self.struct_states[file_id].structs[local_id].result {
            StructLoweringResult::Finished { ty } => Some(ty),
            _ => unreachable!(),
        }
    }

    /// Adds a type error to the context.
    #[track_caller]
    fn ty_err(&mut self, message: impl ToString, ty: &Ty, span: Span) -> TyKind {
        if ty.contains_err() {
            assert!(self.diagnostics.contains_errors());
            return TyKind::Error;
        }

        if let TyKind::Indeterminate {
            first_span,
            second_span,
        } = &ty.kind
        {
            self.add_diagnostic(
                Diagnostic::error(
                    "type differs between braches",
                    Label::new("undetermined type", span),
                )
                .with_label(Label::new("first branch here", *first_span))
                .with_label(Label::new("second branch here", *second_span)),
            );
        } else {
            self.add_diagnostic(Diagnostic::error(
                message,
                Label::new(format!("unexpected type `{}`", ty.name()), span),
            ));
        }

        TyKind::Error
    }
}

/// The environment for checking IR.
struct Env<'parent> {
    /// The parent environment.
    parent: Option<&'parent Env<'parent>>,
    /// The currently available values.
    values: StructTy,
    /// The current state of the endianness.
    endianness_state: EndiannessState,
}

impl<'parent> Env<'parent> {
    /// Creates a new environment for a struct.
    fn new_for_struct() -> Env<'parent> {
        Env {
            parent: None,
            values: StructTy::empty(),
            endianness_state: EndiannessState::Undefined,
        }
    }

    /// Creates a child environment.
    fn child(&'parent self) -> Env<'parent> {
        Env {
            parent: Some(self),
            values: StructTy::empty(),
            endianness_state: self.endianness_state,
        }
    }

    /// Creates a clone context for a branch in the same context.
    ///
    /// This is meant to later be merged back into the original context.
    fn create_branch_clone(&'parent self) -> Env<'parent> {
        Env {
            parent: self.parent,
            values: self.values.clone(),
            endianness_state: self.endianness_state,
        }
    }
}

/// The current state of endianness in the environment.
#[derive(Debug, Clone, Copy)]
enum EndiannessState {
    /// The endianness was not yet defined.
    Undefined,
    /// The endianness is set at this point.
    Set,
    /// The endianness was partially set.
    PartiallySet {
        /// The span of the first branch where the endianness was set.
        set_branch_span: Span,
        /// The span of the first branch where the endianness was not set.
        unset_branch_span: Span,
        /// Whether the unset branch is a missing else branch.
        unset_is_missing_else: bool,
    },
}

impl EndiannessState {
    /// Whether the endianness is definitely set.
    fn is_set(&self) -> bool {
        match self {
            EndiannessState::Set => true,
            EndiannessState::Undefined | EndiannessState::PartiallySet { .. } => false,
        }
    }

    /// A label to report an unset endianness.
    ///
    /// This function may return `None`, even if the endianness is unset.
    fn unset_label(&self) -> Option<Label> {
        match self {
            EndiannessState::Undefined | EndiannessState::Set => None,
            EndiannessState::PartiallySet {
                unset_branch_span,
                unset_is_missing_else,
                ..
            } => Some(Label::new(
                if *unset_is_missing_else {
                    "endianness is not set if this is `false`"
                } else {
                    "endianness is not set in this branch"
                },
                *unset_branch_span,
            )),
        }
    }

    /// A label to report an where endianness was set in a partially set endianness state.
    fn set_label(&self) -> Option<Label> {
        match self {
            EndiannessState::Undefined | EndiannessState::Set => None,
            EndiannessState::PartiallySet {
                set_branch_span, ..
            } => Some(Label::new(
                "endianness is set in this branch",
                *set_branch_span,
            )),
        }
    }
}
