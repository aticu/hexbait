//! Implements expressions in the IR.

use std::{fmt, sync::Arc};

use crate::{Int, compile::Span};

use super::{ParseType, Spanned, Symbol};

/// A literal expression.
#[derive(Debug, Clone)]
pub enum Lit {
    /// An integer literal.
    Int(Int),
    /// A bytes literal.
    Bytes(Arc<[u8]>),
    /// A boolean literal.
    Bool(bool),
    /// An enum literal like `enum.name`.
    Enum(String),
}

/// A unary operator.
#[derive(Debug, Clone)]
pub enum UnOp {
    /// The negation operator: `-`.
    Neg,
    /// The plus operator: `+`.
    ///
    /// This is a no-op.
    Plus,
    /// The not operator: `!`.
    Not,
}

/// A binary operator.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BinOp {
    /// The addition operator: `+`.
    Add,
    /// The subtraction operator: `-`.
    Sub,
    /// The multiplication operator: `*`.
    Mul,
    /// The division operator: `/`.
    Div,
    /// The modulo operator: `%`.
    Mod,
    /// The equality operator: `==`.
    Eq,
    /// The inequality operator: `!=`.
    Neq,
    /// The greater than operator: `>`.
    Gt,
    /// The greater than or equals operator: `>=`.
    Geq,
    /// The less than operator: `<`.
    Lt,
    /// The less than or equal operator: `<=`.
    Leq,
    /// The logical and operator: `&&`.
    LogicalAnd,
    /// The logical or operator: `||`.
    LogicalOr,
    /// The bitwise and operator: `&`.
    BitAnd,
    /// The bitwise or operator: `|`.
    BitOr,
    /// The bitwise xor operator: `^`.
    BitXor,
    /// The shift left operator: `<<`.
    ShiftLeft,
    /// The shift right operator: `>>`.
    ShiftRight,
}

impl fmt::Display for BinOp {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let text = match self {
            BinOp::Add => "+",
            BinOp::Sub => "-",
            BinOp::Mul => "*",
            BinOp::Div => "/",
            BinOp::Mod => "%",
            BinOp::Eq => "==",
            BinOp::Neq => "!=",
            BinOp::Gt => ">",
            BinOp::Geq => ">=",
            BinOp::Lt => "<",
            BinOp::Leq => "<=",
            BinOp::LogicalAnd => "&&",
            BinOp::LogicalOr => "||",
            BinOp::BitAnd => "&",
            BinOp::BitOr => "|",
            BinOp::BitXor => "^",
            BinOp::ShiftLeft => "<<",
            BinOp::ShiftRight => ">>",
        };
        write!(f, "{text}")
    }
}

/// An expression.
#[derive(Debug, Clone)]
pub struct Expr {
    /// The kind of the expression.
    pub kind: ExprKind,
    /// The span of the expression.
    pub span: Span,
}

/// The different kinds of expressions.
#[derive(Debug, Clone)]
pub enum ExprKind {
    /// A literal expression.
    Lit(Lit),
    /// The current parsing offset.
    Offset,
    /// The length of the current scope.
    ScopeLen,
    /// The last parsed element in a repeating expression.
    Last,
    /// The current length of the element in a repeating expression.
    Len,
    /// A field access expression.
    FieldAccess {
        /// The `struct` of which the field is accessed.
        struct_ref: StructRef,
        /// The field to access.
        field: Spanned<Symbol>,
    },
    /// An index expression.
    Index {
        /// The list that is being indexed.
        list: Box<Expr>,
        /// The index into the list.
        index: Box<Expr>,
    },
    /// A unary operator expression.
    UnOp {
        /// The operator.
        op: UnOp,
        /// The operand of this expression.
        operand: Box<Expr>,
    },
    /// A binary operator expression.
    BinOp {
        /// The operator.
        op: BinOp,
        /// The left hand side of the operation.
        lhs: Box<Expr>,
        /// The left hand side of the operation.
        rhs: Box<Expr>,
    },
    /// A `peek` expression that parses a value from the underlying view.
    Peek {
        /// The type to parse.
        ty: Box<ParseType>,
        /// Where to parse the given type.
        offset: Option<Box<Expr>>,
    },
    /// A `concat` expression that concatenates multiple `bytes`.
    Concat {
        /// The arguments that should be concatenated.
        args: Vec<ConcatArg>,
    },
    /// An expression that contained an error during parsing.
    Error,
}

/// An argument to a `concat` expression.
#[derive(Debug, Clone)]
pub enum ConcatArg {
    /// The concatenation works directly on the given `bytes` expression.
    Direct(Expr),
    /// The concatenation works on an array of `bytes` expressions.
    Expanding(Expr),
}

/// A single part of a `struct` reference path.
#[derive(Debug, Clone)]
pub enum StructRefPart {
    /// Refers to the semi-parsed parent `struct`.
    Parent,
    /// Refers to the parsed last element of an array.
    Last,
    /// A reference to a named sibling `struct`.
    Named(Symbol),
}

/// A reference to a parsed or semi-parsed `struct`.
#[derive(Debug, Clone)]
pub struct StructRef {
    /// The parts of this struct reference.
    pub parts: Vec<Spanned<StructRefPart>>,
}
