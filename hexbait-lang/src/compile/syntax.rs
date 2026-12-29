use std::fmt;

use crate::compile::lexer::TokenKind;

/// A syntax element.
///
/// This may be either a single token or a group of tokens.
#[derive(PartialEq, Eq, Clone, Copy, PartialOrd, Ord, Hash)]
pub enum SyntaxKind {
    /// The syntax element is a token.
    Token {
        /// The kind of the token.
        kind: TokenKind,
    },
    /// The syntax element is a node.
    Node {
        /// The kind of the node.
        kind: NodeKind,
    },
}

impl fmt::Debug for SyntaxKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Token { kind } => kind.fmt(f),
            Self::Node { kind } => kind.fmt(f),
        }
    }
}

impl From<TokenKind> for SyntaxKind {
    fn from(value: TokenKind) -> Self {
        SyntaxKind::Token { kind: value }
    }
}

impl From<NodeKind> for SyntaxKind {
    fn from(value: NodeKind) -> Self {
        SyntaxKind::Node { kind: value }
    }
}

impl SyntaxKind {
    /// Expects the `SyntaxKind` to be a `Token`, panicking if it isn't.
    #[track_caller]
    pub fn expect_token(self) -> TokenKind {
        match self {
            SyntaxKind::Token { kind } => kind,
            SyntaxKind::Node { .. } => {
                panic!("expected syntax kind to be a token, but it was a node")
            }
        }
    }

    /// Expects the `SyntaxKind` to be a `Node`, panicking if it isn't.
    #[track_caller]
    pub fn expect_node(self) -> NodeKind {
        match self {
            SyntaxKind::Token { .. } => {
                panic!("expected syntax kind to be a node, but it was a token")
            }
            SyntaxKind::Node { kind } => kind,
        }
    }
}

/// Ensures that there is enough room for all `SyntaxKind`s.
const _: () = {
    assert!(
        (TokenKind::_Last as u16)
            .checked_add(NodeKind::_Last as u16)
            .is_some()
    );
};

/// The kind of an inner node in the syntax tree.
#[derive(num_enum::TryFromPrimitive, Debug, PartialEq, Eq, Clone, Copy, PartialOrd, Ord, Hash)]
#[repr(u16)]
pub enum NodeKind {
    /// A file.
    ///
    /// This is the root node of a parse tree for a file.
    File,
    /// A REPL statement.
    ///
    /// This is the root node of a parse tree for a REPL statement.
    ReplStatement,

    // Definitions
    /// Defines a named struct.
    Struct,
    /// A field of a struct.
    StructField,
    /// Defines a new computed value.
    LetStatement,
    /// A block of struct contents.
    StructBlock,
    /// A chain of one or more if statements.
    IfChain,
    /// A scope for the parser.
    Scope,

    // Parse types
    /// A named parse type defined in the same file.
    NamedParseType,
    /// A named parse type defined in a different file.
    PathParseType,
    /// A single component of a path parse type.
    PathParseTypeComponent,
    /// A parse type that parses a dynamically sized signed integer.
    DynamicSizeIntParseType,
    /// A parse type that parses a dynamically sized unsigned integer.
    DynamicSizeUIntParseType,
    /// A parse type that parses bytes until a condition is met.
    BytesParseType,
    /// A parse type that is a repetition of a fixed element.
    RepeatParseType,
    /// A parse type that parses an anonymous `struct`.
    AnonymousStructParseType,
    /// A parse type that parses different types depending on the value of an expression.
    SwitchParseType,
    /// A single arm of a switch parse type.
    SwitchParseTypeArm,
    /// An enum parse type.
    EnumParseType,
    /// A single arm of an enum parse type.
    EnumParseTypeArm,
    /// A flags parse type.
    FlagsParseType,
    /// A single arm of a flags parse type.
    FlagsParseTypeArm,
    /// The kind of a flags parse type arm.
    FlagsParseTypeArmKind,
    /// A raw flags parse type arm kind like `0x80`.
    FlagsParseTypeRawArm,
    /// A flags parse type arm kind specified by bit position like `bit 7`.
    FlagsParseTypeBitArm,

    // Repeating types
    /// A repetition of a fixed number of elements.
    RepeatLenDecl,
    /// A repetition until a condition is met.
    RepeatWhileDecl,

    // Conditional parsing
    /// An `else` block or an `else if` chain continuation.
    ElsePart,
    /// An `else` block.
    ElseBlock,

    // Scope definitions
    /// The scope parses in a given bytes value.
    ScopeIn,
    /// The scope starts at the given offset.
    ScopeAt,
    /// The scope ends at the given offset.
    ScopeUntil,
    /// The scope has at the given length.
    ScopeLen,

    // Declarations
    /// A declaration of endianness like `!endian le`.
    EndiannessDeclaration,
    /// A declaration to align the parsing offset like `!align 4`.
    AlignDeclaration,
    /// A declaration to seek to a specified offset like `!seek to 64`.
    SeekToDeclaration,
    /// A declaration to seek by a specified amount like `!seek by +64`.
    SeekByDeclaration,
    /// A declaration asserting that an expression is true like `!assert size > 4`.
    AssertDeclaration,
    /// A declaration warns if the expression is true like `!warn if size > 4: "expected small size"`.
    WarnIfDeclaration,
    /// A declaration to specify recovery behavior in case of errors like `!recover at 8`.
    RecoveryDeclaration,

    // Expressions
    /// An atomic expression.
    Atom,
    /// A meta variable such as `$offset` or `$parent`.
    Metavar,
    /// An enum value literal like `enum.name`.
    EnumValue,
    /// A byte concatenation expression.
    ByteConcat,
    /// An operator used in expressions.
    Op,
    /// A parenthesized expression.
    ParenExpr,
    /// A binary expression with an infix operator.
    InfixExpr,
    /// An expression with a prefix operator.
    PrefixExpr,
    /// A field access expression: `.val.field`.
    FieldAccess,
    /// An index expression: `val[index]`.
    IndexExpr,
    /// A bare field consisting of an identifier.
    BareField,
    /// A meta field consisting of a metavariable.
    MetaField,
    /// A `peek(type, at = offset)` expression.
    PeekExpr,
    /// A `concat(val1, val2, ..val3)` expression.
    ConcatExpr,

    // Concatenation helpers
    /// An argument to a `concat` expression.
    ConcatArg,
    /// A direct `bytes` argument to a concat expression.
    ConcatArgDirect,
    /// A `..val` array of `bytes` argument to a concate expression.
    ConcatArgExpanding,

    /// Contains unrecognized syntax.
    Error,

    /// Guaranteed to be the last variant.
    _Last,
}

/// Ensures that the token kind set still fits without widening the type.
const _: () = assert!(TokenKind::_Last as u16 <= 64);

/// A set of token kinds.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct TokenKindSet(u64);

impl TokenKindSet {
    /// Creates an empty token kind set.
    pub const fn empty() -> TokenKindSet {
        TokenKindSet(0)
    }

    /// Creates a set containing the given single token kind.
    pub const fn from(value: TokenKind) -> TokenKindSet {
        TokenKindSet(1 << (value as u16))
    }

    /// Creates a set containing all the given token kinds.
    pub const fn of(kinds: &[TokenKind]) -> TokenKindSet {
        let mut set = TokenKindSet::empty();
        let mut i = 0;
        while i < kinds.len() {
            set = set.union(TokenKindSet::from(kinds[i]));
            i += 1;
        }
        set
    }

    /// Computes the union of this set and the other set.
    pub const fn union(self, other: TokenKindSet) -> TokenKindSet {
        TokenKindSet(self.0 | other.0)
    }

    /// Whether this set contains the given token kind.
    pub const fn contains(self, token: TokenKind) -> bool {
        let as_set = TokenKindSet::from(token);
        self.0 & as_set.0 != 0
    }
}

impl fmt::Debug for TokenKindSet {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut printed = false;
        for i in 0..u16::MAX {
            let Ok(kind) = TokenKind::try_from(i) else {
                break;
            };

            if self.contains(kind) {
                if printed {
                    write!(f, " | ")?;
                }

                write!(f, "{kind:?}")?;
                printed = true;
            }
        }

        if printed {
            Ok(())
        } else {
            write!(f, "<empty set>")
        }
    }
}

/// The type that `rowan::Language` is implemented for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Language {}

impl rowan::Language for Language {
    type Kind = SyntaxKind;

    fn kind_from_raw(raw: rowan::SyntaxKind) -> Self::Kind {
        let num = raw.0;

        if num < TokenKind::_Last as u16 {
            SyntaxKind::Token {
                kind: TokenKind::try_from(num)
                    .expect("num < TokenKind::_Last, so we have a valid TokenKind"),
            }
        } else {
            let num = num - TokenKind::_Last as u16;
            assert!(num < NodeKind::_Last as u16);
            SyntaxKind::Node {
                kind: NodeKind::try_from(num)
                    .expect("num < NodeKind::_Last, so we have a valid NodeKind"),
            }
        }
    }

    fn kind_to_raw(kind: Self::Kind) -> rowan::SyntaxKind {
        let num = match kind {
            SyntaxKind::Token { kind } => kind as u16,
            SyntaxKind::Node { kind } => kind as u16 + TokenKind::_Last as u16,
        };

        rowan::SyntaxKind(num)
    }
}

/// A node in a concrete syntax tree based on `rowan`.
pub type SyntaxNode = rowan::SyntaxNode<Language>;

/// A token in a concrete syntax tree based on `rowan`.
pub type SyntaxToken = rowan::SyntaxToken<Language>;
