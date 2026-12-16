//! Implements the parsing evaluation logic.

use std::fmt;

use crate::{
    Int,
    compile::{
        StructId, World,
        ir::{
            Block, IfChain, LetStatement, ReplStatement, Scope, StructContent, StructContentKind,
            StructField,
        },
    },
    eval::{
        Provenance, ValueKind,
        parse::{
            cursor::Cursor,
            diagnostics::{Diagnostics, Result},
            expr::value_eq,
            struct_context::StructContext,
        },
    },
};

use super::{value::Value, view::View};

use hexbait_common::{Endianness, RelativeOffset};

pub use diagnostics::{Diagnostic, DiagnosticId, DiagnosticLevel};

mod cursor;
mod decl;
mod diagnostics;
mod expr;
mod parse_ty;
mod struct_context;

/// The result of parsing.
#[derive(Debug, Clone)]
pub struct ParseResult {
    /// The parsed value.
    pub value: Value,
    /// The diagnostics that occurred during parsing.
    pub diagnostics: Vec<Diagnostic>,
}

/// Evaluates the given IR on the given input.
pub fn eval_struct(
    world: &World,
    struct_id: StructId,
    view: View,
    start_offset: RelativeOffset,
) -> ParseResult {
    let mut struct_ctx = StructContext::new();
    // the start offset should always be valid
    // static analysis makes sure that the endianness is set to the correct value before parsing
    let mut cursor = Cursor::new(view, start_offset, Endianness::Little).static_analysis_expect();

    let mut parse_ctx = ParseContext {
        diagnostics: Diagnostics::new(),
        world,
    };

    parse_ctx
        .eval_struct_content(
            &world.resolve_struct_id(struct_id).unwrap().ir().content,
            &mut cursor,
            &mut struct_ctx,
        )
        .ok();

    ParseResult {
        value: struct_ctx.into_value(),
        diagnostics: parse_ctx.diagnostics.into_diagnostics(),
    }
}

/// Evaluates the given IR REPL statement on the given view.
pub fn eval_repl_statement(
    world: &World,
    repl_statement: &ReplStatement,
    endianness: Endianness,
    view: View,
) -> ParseResult {
    let struct_ctx = StructContext::new();
    let cursor = Cursor::new(view, RelativeOffset::ZERO, endianness).static_analysis_expect();

    let mut parse_ctx = ParseContext {
        diagnostics: Diagnostics::new(),
        world,
    };

    match parse_ctx.eval_expr(
        repl_statement.expr(),
        &cursor,
        &struct_ctx,
        Default::default(),
    ) {
        Ok(value) => ParseResult {
            value,
            diagnostics: parse_ctx.diagnostics.into_diagnostics(),
        },
        Err(mut err) => {
            let diagnostics = parse_ctx.diagnostics.into_diagnostics();
            ParseResult {
                value: err.take_partial_result().unwrap_or(Value {
                    kind: ValueKind::Error(err.id()),
                    provenance: diagnostics[err.id().raw_idx()].provenance.clone(),
                }),
                diagnostics,
            }
        }
    }
}

/// The context used during parsing.
#[derive(Debug)]
struct ParseContext<'ir> {
    /// Stores the diagnostics during parsing.
    diagnostics: Diagnostics,
    /// The world where the IR definitions are stored.
    world: &'ir World,
}

impl ParseContext<'_> {
    /// Evaluates the given `if` chain.
    fn eval_if_chain(
        &mut self,
        if_chain: &IfChain,
        cursor: &mut Cursor,
        struct_ctx: &mut StructContext,
    ) -> Result<()> {
        for if_block in &if_chain.if_blocks {
            let condition =
                self.eval_expr(&if_block.condition, cursor, struct_ctx, Default::default())?;

            if condition.kind.expect_bool() {
                return self.eval_block(&if_block.block, cursor, struct_ctx);
            }
        }

        if let Some(else_block) = &if_chain.else_block {
            return self.eval_block(else_block, cursor, struct_ctx);
        }

        Ok(())
    }

    /// Evaluates the given `struct` field.
    fn eval_struct_field(
        &mut self,
        field: &StructField,
        cursor: &mut Cursor,
        struct_ctx: &mut StructContext,
    ) -> Result<()> {
        let value = self.eval_parse_type(&field.ty, cursor, struct_ctx)?;

        if let Some(expected) = &field.expected {
            let span = expected.span;
            let expected = self.eval_expr(expected, cursor, struct_ctx, Default::default())?;
            if !value_eq(&expected.kind, &value.kind) {
                return Err(self
                    .diagnostics
                    .new_err(
                        format!(
                            "field expectation failed: {:?} != {:?}",
                            expected.kind, value.kind
                        ),
                        &value.provenance + &expected.provenance,
                        span,
                    )
                    .with_partial_result(value));
            }
        }

        struct_ctx.insert(field.name.inner.clone(), value);

        Ok(())
    }

    /// Evaluates the given `let` statement.
    fn eval_let_statement(
        &mut self,
        let_statement: &LetStatement,
        cursor: &mut Cursor,
        struct_ctx: &mut StructContext,
    ) -> Result<()> {
        let value = self.eval_expr(&let_statement.expr, cursor, struct_ctx, Default::default())?;

        struct_ctx.insert(let_statement.name.inner.clone(), value);

        Ok(())
    }

    /// Evaluates the given `scope`.
    fn eval_scope(
        &mut self,
        scope: &Scope,
        cursor: &mut Cursor,
        struct_ctx: &mut StructContext,
    ) -> Result<()> {
        let Scope {
            at,
            r#in,
            until,
            len,
            span,
            block,
        } = scope;

        let mut provenance = Provenance::empty();
        let view = if let Some(r#in) = r#in {
            let result = self.eval_expr(r#in, cursor, struct_ctx, Default::default())?;

            View::from_bytes(result.kind.expect_bytes_take())
        } else {
            cursor.view().clone()
        };

        let start = if let Some(at) = at {
            let start_expr = self.eval_expr(at, cursor, struct_ctx, Default::default())?;
            provenance += &start_expr.provenance;

            self.probe_seek(
                start_expr.kind.expect_int(),
                &start_expr.provenance,
                at.span,
                cursor,
                "for start of new scope",
            )?
        } else {
            if r#in.is_some() {
                // for `scope in` we want to start at the beginning by default
                RelativeOffset::ZERO
            } else {
                // for other scopes we start at the current offset
                cursor.offset()
            }
        };

        let end = if let Some(until) = until {
            let end_expr = self.eval_expr(until, cursor, struct_ctx, Default::default())?;
            provenance += &end_expr.provenance;

            self.probe_seek(
                end_expr.kind.expect_int(),
                &end_expr.provenance,
                until.span,
                cursor,
                "for end of new scope",
            )?
        } else if let Some(len) = len {
            let len_expr = self.eval_expr(len, cursor, struct_ctx, Default::default())?;
            provenance += &len_expr.provenance;

            self.probe_seek(
                &(Int::from(start.as_u64()) + len_expr.kind.expect_int()),
                &len_expr.provenance,
                len.span,
                cursor,
                "for length of new scope",
            )?
        } else {
            view.end_offset()
        };

        if start > end {
            return Err(self.diagnostics.new_err(
                format!("scope start is greater than scope end: {start} > {end}"),
                provenance,
                *span,
            ));
        }

        let view = if start == RelativeOffset::ZERO && end == view.end_offset() {
            view
        } else {
            view.subview(start..end)
        };

        let mut subcursor = cursor
            .child_with_view_and_offset(view, RelativeOffset::ZERO)
            .map_err(|err| {
                self.diagnostics
                    .seek_err(err, &Provenance::empty(), *span, "for scope")
            })?;

        self.eval_block(block, &mut subcursor, struct_ctx)?;

        Ok(())
    }

    /// Evaluates the given block.
    fn eval_block(
        &mut self,
        block: &Block,
        cursor: &mut Cursor,
        struct_ctx: &mut StructContext,
    ) -> Result<()> {
        for single_content in &block.content {
            self.eval_single_struct_content(single_content, cursor, struct_ctx)?;
        }

        Ok(())
    }

    /// Evaluates the given single `struct` content.
    fn eval_single_struct_content(
        &mut self,
        content: &StructContent,
        cursor: &mut Cursor,
        struct_ctx: &mut StructContext,
    ) -> Result<()> {
        match &content.kind {
            StructContentKind::Field(field) => {
                match self.eval_struct_field(field, cursor, struct_ctx) {
                    Ok(()) => Ok(()),
                    Err(mut err) => {
                        if let Some(partial_result) = err.take_partial_result() {
                            struct_ctx.insert(field.name.inner.clone(), partial_result);
                        }
                        Err(err)
                    }
                }
            }
            StructContentKind::Declaration(declaration) => {
                Ok(self.eval_declaration(declaration, cursor, struct_ctx)?)
            }
            StructContentKind::LetStatement(let_statement) => {
                Ok(self.eval_let_statement(let_statement, cursor, struct_ctx)?)
            }
            StructContentKind::IfChain(if_chain) => {
                Ok(self.eval_if_chain(if_chain, cursor, struct_ctx)?)
            }
            StructContentKind::Scope(scope) => Ok(self.eval_scope(scope, cursor, struct_ctx)?),
            StructContentKind::Error => static_analysis_impossible(),
        }
    }

    /// Evaluates the content of a `struct`.
    fn eval_struct_content(
        &mut self,
        content: &[StructContent],
        cursor: &mut Cursor,
        struct_ctx: &mut StructContext,
    ) -> Result<()> {
        for content in content {
            if let Err(err) = self.eval_single_struct_content(content, cursor, struct_ctx) {
                return struct_ctx.recover(cursor, err);
            }
        }

        Ok(())
    }
}

/// Indicates that something is impossible because of static analysis.
#[track_caller]
fn static_analysis_impossible() -> ! {
    unreachable!("impossible because of static analysis")
}

/// An extension trait to unwrap with a message that a situation should be impossible because of
/// static analysis
trait StaticAnalysisImpossible {
    /// The type that is unwrapped to.
    type Target;

    /// Unwraps a value with a message telling that the value must exist because of static
    /// analysis.
    fn static_analysis_expect(self) -> Self::Target;
}

impl<T> StaticAnalysisImpossible for Option<T> {
    type Target = T;

    #[track_caller]
    fn static_analysis_expect(self) -> Self::Target {
        self.expect("impossible because of static analysis")
    }
}

impl<T, E: fmt::Debug> StaticAnalysisImpossible for Result<T, E> {
    type Target = T;

    #[track_caller]
    fn static_analysis_expect(self) -> Self::Target {
        self.expect("impossible because of static analysis")
    }
}
