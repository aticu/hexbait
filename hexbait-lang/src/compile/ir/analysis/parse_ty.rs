//! Implements analysis of parse types.

use std::sync::Arc;

use range_set_blaze::RangeMapBlaze;

use crate::compile::{
    Diagnostic, FileId, Span, StructId,
    diagnostics::Label,
    ir::{
        BinOp, EnumInfo, EnumVariantKind, Expr, ExprKind, FlagsInfo, Lit, NamedStructRef,
        ParseType, ParseTypeKind, RepeatKind, Repetition, StructContent,
        analysis::{
            AnalysisCtx, Env,
            expr::ExtraExprCtx,
            ty::{Ty, TyKind},
        },
    },
    world::{LocalStructId, ResolvePathErr},
};

impl Env<'_> {
    /// Checks the given parse type.
    pub fn check_parse_type(&self, ctx: &mut AnalysisCtx, parse_ty: &ParseType) -> Ty {
        let kind = {
            match &parse_ty.kind {
                ParseTypeKind::Named { struct_ref } => self.check_named_parse_ty(ctx, struct_ref),
                ParseTypeKind::Integer { bit_width, signed } => {
                    self.check_int_parse_ty(ctx, Some(*bit_width), *signed, parse_ty.span)
                }
                ParseTypeKind::DynamicInteger { bit_width, signed } => {
                    self.check_dynamic_int_parse_ty(ctx, bit_width, *signed, parse_ty.span)
                }
                ParseTypeKind::Bytes { repetition } => self.check_bytes_parse_ty(ctx, repetition),
                ParseTypeKind::Repeating {
                    parse_type,
                    repetition,
                } => self.check_repeating_parse_ty(ctx, parse_type, repetition),
                ParseTypeKind::Struct { block } => self.check_struct_parse_ty(ctx, &block.content),
                ParseTypeKind::Switch {
                    scrutinee,
                    branches,
                    default,
                } => self.check_switch_parse_ty(ctx, scrutinee, branches, default, parse_ty.span),
                ParseTypeKind::Enum {
                    backing_type,
                    enum_info,
                } => self.check_enum_parse_ty(ctx, backing_type, enum_info),
                ParseTypeKind::Flags {
                    backing_type,
                    flags_info,
                } => self.check_flags_parse_ty(ctx, backing_type, flags_info),
                ParseTypeKind::Error => {
                    assert!(ctx.diagnostics.contains_errors());
                    TyKind::Error
                }
            }
        };

        Ty {
            kind,
            span: parse_ty.span,
        }
    }

    /// Checks the given named parse type.
    fn check_named_parse_ty(&self, ctx: &mut AnalysisCtx, name: &NamedStructRef) -> TyKind {
        let (struct_id, span) = match name {
            NamedStructRef::ById { span, struct_id } => (*struct_id, *span),
            NamedStructRef::ByPath { span, path } => {
                enum Disambiguator {
                    None,
                    Builtin,
                    User,
                }
                let (disambiguator, components) = if path.components[0].as_str() == "builtin" {
                    (Disambiguator::Builtin, &path.components[1..])
                } else if path.components[0].as_str() == "user" {
                    (Disambiguator::User, &path.components[1..])
                } else {
                    (Disambiguator::None, &path.components[..])
                };

                if !(1..=2).contains(&components.len()) {
                    ctx.add_diagnostic(
                        Diagnostic::error(
                            "only paths of the form `disambiguator::namespace::struct`, `disambiguator::struct`, `namespace::struct` and `struct` are supported",
                            Label::new("invalid path", *span)
                        )
                        .with_help("valid disambiguators are `builtin` and `user`")
                    );
                    return TyKind::Error;
                }

                let mut was_ambiguous = false;
                let mut found_private = false;
                let struct_id = 'id: {
                    let world_struct_id = if let Some(world) = &ctx.parent_world {
                        match world.resolve_path(&path.components) {
                            // the struct is already ambiguous, no need to continue
                            Ok((struct_id, true)) => {
                                was_ambiguous = true;
                                break 'id struct_id;
                            }
                            Ok((struct_id, false)) => match disambiguator {
                                // we still need to resolve locally to see if it's ambiguous
                                Disambiguator::None => Some(struct_id),
                                // we prefer the builtin anyway, so no need to resolve locally
                                Disambiguator::Builtin => break 'id struct_id,
                                // we prefer the user anyway, so ignore the builtin
                                Disambiguator::User => None,
                            },
                            Err(ResolvePathErr::FileOrStructNotFound) => match disambiguator {
                                Disambiguator::None | Disambiguator::User => None,
                                Disambiguator::Builtin => {
                                    ctx.add_diagnostic(Diagnostic::error(
                                        "could not find named struct",
                                        Label::new("unresolvable struct name", *span),
                                    ));
                                    return TyKind::Error;
                                }
                            },
                            // we found a struct, but we pretend we didn't, because it's private
                            Err(ResolvePathErr::PrivateStruct) => {
                                found_private = true;
                                None
                            }
                            // fall through to resolve in the currently compiled world
                            Err(ResolvePathErr::NotSupportedByWorld) => None,
                        }
                    } else {
                        None
                    };

                    let file_name = components[0].as_str();
                    let Some(file_num) = ctx
                        .struct_states
                        .iter()
                        .position(|file| file.name.semantic_name() == file_name)
                    else {
                        if let Some(struct_id) = world_struct_id {
                            break 'id struct_id;
                        }

                        ctx.add_diagnostic(Diagnostic::error(
                            format!("could not find file `{file_name}`"),
                            Label::new("unknown file name", *span),
                        ));
                        return TyKind::Error;
                    };

                    let file_id = if ctx.parent_world.is_some() {
                        FileId::User(file_num as u16)
                    } else {
                        FileId::Builtin(file_num as u16)
                    };

                    let struct_name = components.get(1).map(|name| name.as_str());

                    let local_id = if let Some(struct_name) = struct_name {
                        let Some(idx) = ctx.struct_states[file_num].structs.iter().position(|s| {
                            s.name.as_deref().is_some_and(|name| name == struct_name)
                        }) else {
                            if let Some(struct_id) = world_struct_id {
                                break 'id struct_id;
                            }

                            let mut diagnostic = Diagnostic::error(
                                format!("could not find struct `{struct_name}`"),
                                Label::new("unknown struct name", *span),
                            );
                            if found_private {
                                diagnostic
                                    .add_help("a struct definition was found, but it was private");
                            }
                            ctx.add_diagnostic(diagnostic);
                            return TyKind::Error;
                        };

                        LocalStructId { idx }
                    } else {
                        LocalStructId { idx: 0 }
                    };

                    if ctx.struct_states[file_num].structs[local_id.idx].is_private {
                        if let Some(world_struct_id) = world_struct_id {
                            // if the local one is private, prefer the world resolution
                            break 'id world_struct_id;
                        }

                        ctx.add_diagnostic(
                            Diagnostic::error(
                                format!("could not find struct `{}`", struct_name.unwrap()),
                                Label::new("unknown struct name", *span),
                            )
                            .with_help("a struct definition was found, but it was private"),
                        );
                        return TyKind::Error;
                    }

                    // if we already resolved this, the parent world must be the builtin world, so we prefer the local resolution, but mark it as ambiguous
                    if world_struct_id.is_some() {
                        was_ambiguous = true;
                    }

                    StructId {
                        file: file_id,
                        local_id,
                    }
                };

                if was_ambiguous {
                    ctx.add_diagnostic(
                        Diagnostic::warning(
                            "multiple resolutions are possible for this path, defaulting to the user definition",
                            Label::new("ambiguous struct reference", *span)
                        )
                        .with_help("to disambiguate and silence this warning add a `user::` or `builtin::` prefix")
                    );
                }

                ctx.resolved_paths.insert(*span, struct_id);

                (struct_id, *span)
            }
        };

        let Some(struct_ty) = ctx.ensure_lowered(struct_id, Some(span)) else {
            return TyKind::Error;
        };
        TyKind::Struct {
            struct_ty: struct_ty.clone(),
        }
    }

    /// Checks an integer kind with the given size in bits and signedness.
    fn check_int_parse_ty(
        &self,
        ctx: &mut AnalysisCtx,
        size: Option<u32>,
        signed: bool,
        span: Span,
    ) -> TyKind {
        if let Some(size) = size
            && !size.is_multiple_of(8)
        {
            ctx.add_diagnostic(Diagnostic::error(
                "unsupported feature non-bit-multiple integers",
                Label::new("unsupported feature", span),
            ));
            return TyKind::Error;
        }

        if !self.endianness_state.is_set() && size != Some(0) && size != Some(8) {
            ctx.add_diagnostic(
                Diagnostic::error(
                    "attempt to parse a multi-byte integer before endianness is set",
                    Label::new("endianness unknown here", span),
                )
                .with_labels(self.endianness_state.unset_label())
                .with_labels(self.endianness_state.set_label()),
            );
            TyKind::Error
        } else {
            TyKind::Int {
                non_zero: false,
                non_negative: !signed,
            }
        }
    }

    /// Checks a dynamic integer kind with the given signedness.
    fn check_dynamic_int_parse_ty(
        &self,
        ctx: &mut AnalysisCtx,
        bit_width: &Expr,
        signed: bool,
        span: Span,
    ) -> TyKind {
        let width_ty = self.check_expr(ctx, bit_width, &ExtraExprCtx::none());
        if !matches!(
            &width_ty.kind,
            TyKind::Int {
                non_zero: _,
                non_negative: true,
            }
        ) {
            return ctx.ty_err(
                "expected non-negative int in dynamic int width",
                &width_ty,
                bit_width.span,
            );
        };

        let is_const_8 = |expr: &Expr| matches!(&expr.kind, ExprKind::Lit(Lit::Int(val)) if u8::try_from(val) == Ok(8));

        let is_multiple_of_8 = match &bit_width.kind {
            ExprKind::BinOp {
                op: BinOp::Mul,
                lhs,
                rhs,
            } if is_const_8(lhs) || is_const_8(rhs) => true,
            ExprKind::Lit(Lit::Int(int_lit))
                if let Ok(int_lit) = u64::try_from(int_lit)
                    && int_lit.is_multiple_of(8) =>
            {
                true
            }
            _ => false,
        };

        if is_multiple_of_8 {
            self.check_int_parse_ty(ctx, None, signed, span)
        } else {
            ctx.add_diagnostic(
                Diagnostic::error(
                    "dynamic integer must be a multiple of 8",
                    Label::new("not guaranteed to be a multiple of 8", bit_width.span),
                )
                .with_help("use `val * 8` directly here"),
            );
            TyKind::Error
        }
    }

    /// Checks the given repetition.
    fn check_repetition(&self, ctx: &mut AnalysisCtx, repetition: &Repetition, elem_ty: Ty) {
        match &repetition.kind {
            RepeatKind::Len { count } => {
                let count_ty = self.check_expr(ctx, count, &ExtraExprCtx::none());
                if !matches!(
                    &count_ty.kind,
                    TyKind::Int {
                        non_zero: _,
                        non_negative: _
                    }
                ) {
                    ctx.ty_err(
                        "expected `len` expression to be an integer",
                        &count_ty,
                        count.span,
                    );
                }
            }
            RepeatKind::While { condition } => {
                let condition_ty =
                    self.check_expr(ctx, condition, &ExtraExprCtx::in_while_condition(elem_ty));
                // TODO: check that `$len > 0` before `$last` can be accessed
                // TODO: check that this can terminate, by checking that the supplied parse type can make progress
                if !matches!(&condition_ty.kind, TyKind::Bool) {
                    ctx.ty_err(
                        "expected `while` expression to be a bool",
                        &condition_ty,
                        condition.span,
                    );
                }
            }
            RepeatKind::Error => {
                assert!(ctx.diagnostics.contains_error_in(repetition.span));
            }
        }
    }

    /// Checks a byte parse type with the given repetition kind.
    fn check_bytes_parse_ty(&self, ctx: &mut AnalysisCtx, repetition: &Repetition) -> TyKind {
        self.check_repetition(
            ctx,
            repetition,
            Ty {
                kind: TyKind::Int {
                    non_zero: false,
                    non_negative: true,
                },
                span: repetition.span,
            },
        );

        TyKind::Bytes
    }

    /// Checks a repeating parse type.
    fn check_repeating_parse_ty(
        &self,
        ctx: &mut AnalysisCtx,
        parse_type: &ParseType,
        repetition: &Repetition,
    ) -> TyKind {
        let elem_ty = self.check_parse_type(ctx, parse_type);
        self.check_repetition(ctx, repetition, elem_ty.clone());

        TyKind::Array {
            item_ty: Box::new(elem_ty),
        }
    }

    /// Checks an anonymous struct parse type.
    fn check_struct_parse_ty(&self, ctx: &mut AnalysisCtx, content: &[StructContent]) -> TyKind {
        let mut env = self.child();

        for content in content {
            env.check_struct_content(ctx, content);
        }

        TyKind::Struct {
            struct_ty: env.values,
        }
    }

    /// Checks a switch parse type.
    fn check_switch_parse_ty(
        &self,
        ctx: &mut AnalysisCtx,
        scrutinee: &Expr,
        branches: &[(Lit, Span, ParseType)],
        default: &ParseType,
        span: Span,
    ) -> TyKind {
        let scrutinee_ty = self.check_expr(ctx, scrutinee, &ExtraExprCtx::none());

        let mut branch_tys = Vec::new();

        for (lit, lit_span, parse_ty) in branches {
            let lit_ty = self.check_lit(lit);

            if let Some(incomparable_reason) = scrutinee_ty.kind.supports_comparisons_with(&lit_ty)
            {
                ctx.add_diagnostic(
                    Diagnostic::error(
                        "`switch` branch literal cannot be compared to the scrutinee",
                        Label::new("cannot be compared to scrutinee", *lit_span),
                    )
                    .with_help(incomparable_reason),
                );
                return TyKind::Error;
            }

            branch_tys.push(self.check_parse_type(ctx, parse_ty));
        }

        branch_tys.push(self.check_parse_type(ctx, default));

        Ty::join(&branch_tys, span, false).kind
    }

    /// Checks an enum parse type.
    fn check_enum_parse_ty(
        &self,
        ctx: &mut AnalysisCtx,
        backing_type: &ParseType,
        enum_info: &Arc<EnumInfo>,
    ) -> TyKind {
        let backing_ty = self.check_parse_type(ctx, backing_type);
        if !matches!(&backing_ty.kind, TyKind::Int { .. }) {
            return ctx.ty_err(
                "expected enum backing type to be an integer",
                &backing_ty,
                backing_type.span,
            );
        }

        macro_rules! check_int_val {
            ($expr:ident, $span:expr) => {
                if let Ok(int_val) = i128::try_from($expr)
                {
                    int_val
                } else {
                    ctx.add_diagnostic(Diagnostic::error(
                        format!("only integer literals in the range from `{}` to `{}` are allowed in enum variant values", i128::MIN, i128::MAX),
                        Label::new("invalid enum literal", $span)
                    ));
                    return TyKind::Error;
                }
            };
        }

        let mut covered_ranges = RangeMapBlaze::<i128, Span>::new();
        macro_rules! check_range_overlap {
            ($range:expr, $span:expr) => {
                if $range.start() > $range.end() {
                    ctx.add_diagnostic(Diagnostic::error(
                        "enum value range start must be smaller than or equal to end",
                        Label::new("invalid range", $span),
                    ));
                }
                if let Some((_, overlap_span)) = covered_ranges.range($range).next() {
                    ctx.add_diagnostic(
                        Diagnostic::error(
                            "overlapping enum value is not allowed",
                            Label::new("overlapping enum value", $span),
                        )
                        .with_label(Label::new("overlaps with this value", overlap_span)),
                    );
                    return TyKind::Error;
                }
                covered_ranges.ranges_insert($range, $span);
            };
        }

        for variant in &enum_info.variants {
            let span = variant.kind.span;

            match &variant.kind.inner {
                EnumVariantKind::SingleValue(expr) => {
                    let expr_val = check_int_val!(expr, span);
                    check_range_overlap!(expr_val..=expr_val, span);
                }
                EnumVariantKind::Range { start, end } => {
                    let start_val = check_int_val!(start, span);
                    let end_val = check_int_val!(end, span);
                    check_range_overlap!(start_val..=end_val, span);
                }
            }
        }

        let variants = enum_info
            .variants
            .iter()
            .map(|variant| (variant.name.inner.clone(), variant.name.span))
            .collect();
        TyKind::EnumVal { variants }
    }

    /// Checks a flags parse type.
    fn check_flags_parse_ty(
        &self,
        ctx: &mut AnalysisCtx,
        backing_type: &ParseType,
        flags_info: &Arc<FlagsInfo>,
    ) -> TyKind {
        let backing_ty = self.check_parse_type(ctx, backing_type);
        if !matches!(
            &backing_ty.kind,
            TyKind::Int {
                non_negative: true,
                ..
            }
        ) {
            return ctx.ty_err(
                "expected enum backing type to be a positive integer",
                &backing_ty,
                backing_type.span,
            );
        }

        let flags = flags_info
            .flags
            .values()
            .map(|flag| (flag.inner.clone(), flag.span))
            .collect();
        TyKind::FlagsVal { flags }
    }
}
