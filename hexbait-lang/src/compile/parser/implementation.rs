//! Contains the actual syntax descriptions.

pub(crate) use expressions::expr;

use crate::compile::{
    lexer::TokenKind,
    parser::implementation::expressions::EXPR_FIRST,
    syntax::{NodeKind, TokenKindSet},
};

use super::infrastructure::Parser;

mod expressions;

/// Parses a file.
pub(crate) fn file(p: &mut Parser) {
    p.node(|p| {
        while p.cur().is_some() {
            p.ensure_progress(|p| {
                struct_content(p);
            });
        }

        NodeKind::File
    });
}

/// Parses a REPL statement.
pub(crate) fn repl_statement(p: &mut Parser) {
    p.node(|p| {
        expr(p);

        if p.cur().is_some() {
            p.expect_error(&["end of input"]);
            p.recover();
        }

        NodeKind::ReplStatement
    });
}

/// The tokens that can start struct content (see [`struct_content`]).
const STRUCT_CONTENT_FIRST: TokenKindSet = TokenKindSet::of(&[
    TokenKind::StructKw,
    TokenKind::LetKw,
    TokenKind::ExclamationMark,
    TokenKind::Identifier,
]);

/// Parses the content of a struct.
fn struct_content(p: &mut Parser) {
    let Some(kind) = p.cur() else {
        unreachable!("should only try to parse struct content when tokens are present");
    };

    match kind {
        TokenKind::StructKw => r#struct(p),
        TokenKind::LetKw => r#let(p),
        TokenKind::ExclamationMark => decl(p),
        TokenKind::IfKw => if_chain(p),
        TokenKind::ScopeKw => scope(p),
        _ => struct_field(p),
    }
}

/// Parses a struct block (`{` StructContent* `}`).
fn struct_block(p: &mut Parser) {
    p.node(|p| {
        p.expect(TokenKind::LBrace);
        p.with_consuming_recovery(TokenKind::RBrace, |p| {
            while p.at_list_item(STRUCT_CONTENT_FIRST) {
                p.ensure_progress(|p| {
                    struct_content(p);
                });
            }
        });

        NodeKind::StructBlock
    });
}

/// Parses a `struct`.
fn r#struct(p: &mut Parser) {
    p.node(|p| {
        p.expect(TokenKind::StructKw);
        p.expect(TokenKind::Identifier);

        struct_block(p);

        NodeKind::Struct
    });
}

/// Parses a `let` statement.
fn r#let(p: &mut Parser) {
    p.node(|p| {
        p.with_consuming_recovery(TokenKind::Semicolon, |p| {
            p.expect(TokenKind::LetKw);
            p.expect(TokenKind::Identifier);
            p.expect(TokenKind::Equals);
            expr(p);
        });

        NodeKind::LetStatement
    });
}

/// Parses an `if` chain.
fn if_chain(p: &mut Parser) {
    p.node(|p| {
        p.with_unconsuming_recovery(TokenKind::LBrace, |p| {
            p.expect(TokenKind::IfKw);
            expr(p);
        });

        struct_block(p);

        let else_is_next_token = p.peek().next().map(|t| t.text == "else").unwrap_or(false);

        if else_is_next_token {
            p.bump();

            if p.at(TokenKind::IfKw) {
                if_chain(p);
            } else {
                p.node(|p| {
                    struct_block(p);
                    NodeKind::ElseBlock
                });
            }
        }

        NodeKind::IfChain
    });
}

/// Parses a `scope`.
fn scope(p: &mut Parser) {
    p.node(|p| {
        p.with_unconsuming_recovery(TokenKind::LBrace, |p| {
            p.expect(TokenKind::ScopeKw);

            p.node(|p| match p.peek_contextual_kw() {
                Some("at") => {
                    p.bump();

                    expr(p);
                    if p.at_contextual_kw("until") {
                        p.bump();
                        expr(p);
                    }
                    NodeKind::ScopeAt
                }
                Some("in") => {
                    p.bump();

                    expr(p);
                    NodeKind::ScopeIn
                }
                _ => {
                    p.expect_error(&["`at`", "`in`"]);
                    p.recover();
                    NodeKind::Error
                }
            });
        });
        struct_block(p);

        NodeKind::Scope
    });
}

/// Parses a declaration.
fn decl(p: &mut Parser) {
    p.node(|p| {
        p.expect(TokenKind::ExclamationMark);

        match p.peek_contextual_kw() {
            Some("endian") => {
                p.with_consuming_recovery(TokenKind::Semicolon, |p| {
                    p.bump();

                    p.expect(TokenKind::LParen);
                    p.with_consuming_recovery(TokenKind::RParen, |p| {
                        p.expect(TokenKind::StringLiteral);
                    });
                });

                NodeKind::EndiannessDeclaration
            }
            Some("seek") => p.with_consuming_recovery(TokenKind::Semicolon, |p| {
                p.bump();

                p.expect(TokenKind::LParen);
                p.with_consuming_recovery(TokenKind::RParen, |p| {
                    let kind = match p.peek_contextual_kw() {
                        Some("by") => {
                            p.bump();
                            p.expect(TokenKind::Colon);
                            Some(NodeKind::SeekByDeclaration)
                        }
                        Some("to") => {
                            p.bump();
                            p.expect(TokenKind::Colon);
                            Some(NodeKind::SeekToDeclaration)
                        }
                        _ => {
                            p.expect_error(&["`by`", "`to`"]);
                            None
                        }
                    };

                    if let Some(kind) = kind {
                        expr(p);
                        kind
                    } else {
                        NodeKind::Error
                    }
                })
            }),
            Some("align") => {
                p.with_consuming_recovery(TokenKind::Semicolon, |p| {
                    p.bump();

                    p.expect(TokenKind::LParen);
                    p.with_consuming_recovery(TokenKind::RParen, |p| {
                        expr(p);
                    })
                });

                NodeKind::AlignDeclaration
            }
            Some("assert") => {
                p.with_consuming_recovery(TokenKind::Semicolon, |p| {
                    p.bump();

                    p.expect(TokenKind::LParen);
                    p.with_consuming_recovery(TokenKind::RParen, |p| {
                        expr(p);

                        if p.at(TokenKind::Comma) {
                            p.expect(TokenKind::Comma);

                            if p.at_contextual_kw("message") {
                                p.bump();
                            } else {
                                p.expect_error(&["`message`"]);
                            }
                            p.expect(TokenKind::Colon);
                            expr(p);
                        }
                    });
                });

                NodeKind::AssertDeclaration
            }
            Some("warn_if") => {
                p.with_consuming_recovery(TokenKind::Semicolon, |p| {
                    p.bump();

                    p.expect(TokenKind::LParen);
                    p.with_consuming_recovery(TokenKind::RParen, |p| {
                        expr(p);
                        p.expect(TokenKind::Comma);

                        if p.at_contextual_kw("message") {
                            p.bump();
                        } else {
                            p.expect_error(&["`message`"]);
                        }
                        p.expect(TokenKind::Colon);
                        expr(p);
                    });
                });

                NodeKind::WarnIfDeclaration
            }
            Some("recover") => {
                p.with_consuming_recovery(TokenKind::Semicolon, |p| {
                    p.bump();

                    p.expect(TokenKind::LParen);
                    p.with_consuming_recovery(TokenKind::RParen, |p| {
                        if p.at_contextual_kw("at") {
                            p.bump();
                        } else {
                            p.expect_error(&["`at`"]);
                        }
                        p.expect(TokenKind::Colon);

                        expr(p);
                    });
                });

                NodeKind::RecoveryDeclaration
            }
            _ => {
                p.expect_error(&[
                    "`endian`",
                    "`seek`",
                    "`align`",
                    "`assert`",
                    "`warn_if`",
                    "`recover`",
                ]);
                p.with_consuming_recovery(TokenKind::Semicolon, |p| {
                    p.recover();
                });

                NodeKind::Error
            }
        }
    });
}

/// Parses a struct field.
fn struct_field(p: &mut Parser) {
    p.node(|p| {
        p.with_consuming_recovery(TokenKind::Semicolon, |p| {
            p.expect(TokenKind::Identifier);
            top_level_parse_type(p);
            if p.cur() == Some(TokenKind::Equals) {
                p.expect(TokenKind::Equals);
                expr(p);
            }
        });

        NodeKind::StructField
    });
}

/// Parses a top-level parse type.
fn top_level_parse_type(p: &mut Parser) {
    parse_type_raw(p, false);
}

/// Parses a nested parse type.
fn nested_parse_type(p: &mut Parser) {
    parse_type_raw(p, true);
}

/// Parses a parse type.
fn parse_type_raw(p: &mut Parser, nested: bool) {
    p.node(|p| match p.cur() {
        Some(TokenKind::BytesKw) => {
            if !nested && matches!(p.peek().nth(1).map(|t| t.kind), Some(TokenKind::Equals)) {
                p.expect(TokenKind::BytesKw);
            } else {
                p.expect(TokenKind::BytesKw);
                repeat_decl(p);
            }

            NodeKind::BytesParseType
        }
        Some(TokenKind::Identifier)
            if matches!(p.peek().next().map(|t| t.text), Some("u" | "i"))
                && matches!(p.peek().nth(1).map(|t| t.kind), Some(TokenKind::LParen)) =>
        {
            let kind = match p.peek_contextual_kw() {
                Some("i") => NodeKind::DynamicSizeIntParseType,
                Some("u") => NodeKind::DynamicSizeUIntParseType,
                _ => unreachable!(),
            };
            p.bump();

            p.expect(TokenKind::LParen);
            p.with_consuming_recovery(TokenKind::RParen, |p| {
                expr(p);
            });

            kind
        }
        Some(TokenKind::LBrace) => {
            struct_block(p);
            NodeKind::AnonymousStructParseType
        }
        Some(TokenKind::Identifier)
            if p.peek().next().map(|t| t.text) == Some("flags")
                && p.peek().nth(2).map(|t| t.kind) == Some(TokenKind::LBrace) =>
        {
            p.bump();
            nested_parse_type(p);
            p.expect(TokenKind::LBrace);
            p.with_consuming_recovery(TokenKind::RBrace, |p| {
                while p.at_list_item(TokenKindSet::from(TokenKind::Identifier)) {
                    p.ensure_progress(|p| {
                        p.node(|p| {
                            p.with_unconsuming_recovery(TokenKind::Comma, |p| {
                                p.expect(TokenKind::Identifier);
                                p.expect(TokenKind::Equals);

                                p.node(|p| {
                                    if p.at_contextual_kw("bit") {
                                        p.bump();
                                        expr(p);
                                        NodeKind::FlagsParseTypeBitArm
                                    } else {
                                        expr(p);
                                        NodeKind::FlagsParseTypeRawArm
                                    }
                                });
                            });

                            if p.at(TokenKind::Comma) {
                                p.bump();
                            } else if !p.at_recovery_token() {
                                p.expect_error(&["`,`", "`}`"]);
                                p.recover();
                            }

                            NodeKind::FlagsParseTypeArm
                        });
                    });
                }
            });

            NodeKind::FlagsParseType
        }
        Some(TokenKind::Identifier)
            if p.peek().nth(1).is_some_and(|t| t.kind == TokenKind::Colon)
                && p.peek().nth(2).is_some_and(|t| t.kind == TokenKind::Colon) =>
        {
            let mut keep_going = true;
            while keep_going {
                p.ensure_progress(|p| {
                    p.node(|p| {
                        p.expect(TokenKind::Identifier);

                        if p.cur() == Some(TokenKind::Colon)
                            && p.peek().nth(1).is_some_and(|t| t.kind == TokenKind::Colon)
                        {
                            p.expect(TokenKind::Colon);
                            p.expect(TokenKind::Colon);
                            keep_going = true;
                        } else {
                            keep_going = false;
                        }

                        NodeKind::PathParseTypeComponent
                    });
                });
            }

            NodeKind::PathParseType
        }
        Some(TokenKind::Identifier) => {
            p.expect(TokenKind::Identifier);
            NodeKind::NamedParseType
        }
        Some(TokenKind::LBracket) => {
            p.expect(TokenKind::LBracket);
            nested_parse_type(p);
            p.expect(TokenKind::RBracket);

            repeat_decl(p);
            NodeKind::RepeatParseType
        }
        Some(TokenKind::SwitchKw) => {
            p.expect(TokenKind::SwitchKw);
            expr(p);
            p.expect(TokenKind::LBrace);
            p.with_consuming_recovery(TokenKind::RBrace, |p| {
                p.with_consuming_recovery(TokenKind::Underscore, |p| {
                    while p.at_list_item(EXPR_FIRST) {
                        p.ensure_progress(|p| {
                            p.node(|p| {
                                p.with_consuming_recovery(TokenKind::Comma, |p| {
                                    expr(p);
                                    p.expect(TokenKind::Equals);
                                    p.expect(TokenKind::RAngle);
                                    nested_parse_type(p);
                                });

                                NodeKind::SwitchParseTypeArm
                            });
                        });
                    }
                });

                p.expect(TokenKind::Equals);
                p.expect(TokenKind::RAngle);
                nested_parse_type(p);

                if p.at(TokenKind::Comma) {
                    p.expect(TokenKind::Comma);
                }
            });

            NodeKind::SwitchParseType
        }
        Some(TokenKind::EnumKw) => {
            p.expect(TokenKind::EnumKw);
            nested_parse_type(p);
            p.expect(TokenKind::LBrace);
            p.with_consuming_recovery(TokenKind::RBrace, |p| {
                while p.at_list_item(TokenKindSet::from(TokenKind::Identifier)) {
                    p.ensure_progress(|p| {
                        p.node(|p| {
                            p.with_unconsuming_recovery(TokenKind::Comma, |p| {
                                p.expect(TokenKind::Identifier);
                                p.expect(TokenKind::Equals);
                                expr(p);

                                if p.at(TokenKind::Dot) {
                                    p.expect(TokenKind::Dot);
                                    p.expect(TokenKind::Dot);
                                    p.expect(TokenKind::Equals);
                                    expr(p);
                                }
                            });

                            if p.at(TokenKind::Comma) {
                                p.bump();
                            } else if !p.at_recovery_token() {
                                p.expect_error(&["`,`", "`}`"]);
                                p.recover();
                            }

                            NodeKind::EnumParseTypeArm
                        })
                    });
                }
            });

            NodeKind::EnumParseType
        }
        _ => {
            p.expect_error(&["an identifier", "`{`", "`[`", "`bytes`", "`switch`"]);
            p.recover();

            NodeKind::Error
        }
    });
}

/// Parses a repeating declaration.
fn repeat_decl(p: &mut Parser) {
    p.node(|p| match p.peek_contextual_kw() {
        Some("len") => {
            p.bump();
            expr(p);
            NodeKind::RepeatLenDecl
        }
        Some("while") => {
            p.bump();
            expr(p);
            NodeKind::RepeatWhileDecl
        }
        _ => {
            p.expect_error(&["`len`", "`while`"]);
            p.recover();

            NodeKind::Error
        }
    });
}
