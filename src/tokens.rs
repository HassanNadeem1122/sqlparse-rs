//! Token types.
//!
//! Python sqlparse builds token types as a tree of interned tuples
//! (`Token.Keyword.DML` is a child of `Token.Keyword`). Here the tree is a
//! closed enum with an explicit parent table. Two kinds of comparison exist
//! and the port keeps them apart on purpose:
//!
//! * `a == b` is an exact match (Python `is` / tuple equality).
//! * `a.is_a(b)` is a subtree match (Python `a in b`).

use std::fmt;

/// A node in the token type hierarchy.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum TokenType {
    /// The root type, `Token`.
    Token,
    /// Plain text; parent of the whitespace types (Python `Token.Text`).
    Text,
    /// Whitespace such as spaces and tabs (Python `Token.Text.Whitespace`).
    Whitespace,
    /// Line break: `\n`, `\r` or `\r\n` (Python `Token.Text.Whitespace.Newline`).
    Newline,
    /// A character that no lexer rule matched (Python `Token.Error`).
    Error,
    /// Text that does not belong to SQL; no built-in rule emits it (Python `Token.Other`).
    Other,
    /// Generic keyword: `FROM`, `WHERE`, `JOIN`, ...; parent of the keyword types (Python `Token.Keyword`).
    Keyword,
    /// Data-manipulation keyword: `SELECT`, `INSERT`, `UPDATE`, ... (Python `Token.Keyword.DML`).
    KeywordDML,
    /// Data-definition keyword: `CREATE`, `ALTER`, `DROP`, `TRUNCATE` (Python `Token.Keyword.DDL`).
    KeywordDDL,
    /// `WITH`, the start of a common table expression (Python `Token.Keyword.CTE`).
    KeywordCTE,
    /// Data-control keyword: `GRANT`, `REVOKE` (Python `Token.Keyword.DCL`).
    KeywordDCL,
    /// Sort-order keyword: `ASC`, `DESC`, `NULLS FIRST`, `DESC NULLS LAST` (Python `Token.Keyword.Order`).
    KeywordOrder,
    /// Time zone cast with its zone, as one token: `AT TIME ZONE 'UTC'` (Python `Token.Keyword.TZCast`).
    KeywordTZCast,
    /// Name: `users`, `[my col]`, `@var`, or any word that is not a keyword (Python `Token.Name`).
    Name,
    /// Built-in type name: `INT`, `VARCHAR`, `DOUBLE PRECISION` (Python `Token.Name.Builtin`).
    NameBuiltin,
    /// Parameter placeholder: `?`, `%s`, `:name`, `$1` (Python `Token.Name.Placeholder`).
    NamePlaceholder,
    /// Parent of strings and numbers; also the type of a dollar-quoted `$$...$$` literal (Python `Token.Literal`).
    Literal,
    /// Parent of the string types (Python `Token.Literal.String`).
    String,
    /// Single-quoted string: `'text'` (Python `Token.Literal.String.Single`).
    StringSingle,
    /// Double-quoted name: `"my col"` (Python `Token.Literal.String.Symbol`).
    StringSymbol,
    /// Parent of the number types (Python `Token.Literal.Number`).
    Number,
    /// Number with a decimal point or an exponent: `1.5`, `.5`, `1e10` (Python `Token.Literal.Number.Float`).
    NumberFloat,
    /// Hexadecimal number: `0xFF` (Python `Token.Literal.Number.Hexadecimal`).
    NumberHexadecimal,
    /// Integer: `42` (Python `Token.Literal.Number.Integer`).
    NumberInteger,
    /// Punctuation: `;`, `,`, `.`, `:`, `::`, parentheses and square brackets (Python `Token.Punctuation`).
    Punctuation,
    /// Operator: `+`, `-`, `/`, `||`, `->` (Python `Token.Operator`).
    Operator,
    /// Comparison operator: `=`, `<>`, `>=`, `LIKE`, `NOT LIKE` (Python `Token.Operator.Comparison`).
    OperatorComparison,
    /// `*`, as in `SELECT *`; the lexer also gives this type to the `*` in `a * b` (Python `Token.Wildcard`).
    Wildcard,
    /// Parent of the comment types (Python `Token.Comment`).
    Comment,
    /// Line comment: `-- text` or `# text` (Python `Token.Comment.Single`).
    CommentSingle,
    /// Line comment that holds a SQL hint: `--+ hint` (Python `Token.Comment.Single.Hint`).
    CommentSingleHint,
    /// Block comment: `/* text */` (Python `Token.Comment.Multiline`).
    CommentMultiline,
    /// Block comment that holds a SQL hint: `/*+ hint */` (Python `Token.Comment.Multiline.Hint`).
    CommentMultilineHint,
    /// Assignment operator `:=` (Python `Token.Assignment`).
    Assignment,
    /// Parent of `Command` (Python `Token.Generic`).
    Generic,
    /// Backslash command: `\d`, `\copy` (Python `Token.Generic.Command`).
    Command,
}

use TokenType as T;

impl TokenType {
    /// Every token type, root first.
    pub const ALL: [TokenType; 36] = [
        T::Token,
        T::Text,
        T::Whitespace,
        T::Newline,
        T::Error,
        T::Other,
        T::Keyword,
        T::KeywordDML,
        T::KeywordDDL,
        T::KeywordCTE,
        T::KeywordDCL,
        T::KeywordOrder,
        T::KeywordTZCast,
        T::Name,
        T::NameBuiltin,
        T::NamePlaceholder,
        T::Literal,
        T::String,
        T::StringSingle,
        T::StringSymbol,
        T::Number,
        T::NumberFloat,
        T::NumberHexadecimal,
        T::NumberInteger,
        T::Punctuation,
        T::Operator,
        T::OperatorComparison,
        T::Wildcard,
        T::Comment,
        T::CommentSingle,
        T::CommentSingleHint,
        T::CommentMultiline,
        T::CommentMultilineHint,
        T::Assignment,
        T::Generic,
        T::Command,
    ];

    /// The parent type, or `None` for the root.
    pub fn parent(self) -> Option<TokenType> {
        Some(match self {
            T::Token => return None,
            T::Text | T::Error | T::Other | T::Keyword | T::Name | T::Literal => T::Token,
            T::Punctuation | T::Operator | T::Wildcard | T::Comment | T::Assignment => T::Token,
            T::Generic => T::Token,
            T::Whitespace => T::Text,
            T::Newline => T::Whitespace,
            T::KeywordDML | T::KeywordDDL | T::KeywordCTE | T::KeywordDCL | T::KeywordOrder | T::KeywordTZCast => {
                T::Keyword
            }
            T::NameBuiltin | T::NamePlaceholder => T::Name,
            T::String | T::Number => T::Literal,
            T::StringSingle | T::StringSymbol => T::String,
            T::NumberFloat | T::NumberHexadecimal | T::NumberInteger => T::Number,
            T::OperatorComparison => T::Operator,
            T::CommentSingle | T::CommentMultiline => T::Comment,
            T::CommentSingleHint => T::CommentSingle,
            T::CommentMultilineHint => T::CommentMultiline,
            T::Command => T::Generic,
        })
    }

    /// Subtree test: true if `self` is `ancestor` or one of its descendants.
    /// This is Python's `ttype in ancestor`.
    pub fn is_a(self, ancestor: TokenType) -> bool {
        let mut cur = Some(self);
        while let Some(t) = cur {
            if t == ancestor {
                return true;
            }
            cur = t.parent();
        }
        false
    }

    /// Last path component, e.g. `DML` for `Token.Keyword.DML`.
    pub fn short_name(self) -> &'static str {
        match self {
            T::Token => "Token",
            T::Text => "Text",
            T::Whitespace => "Whitespace",
            T::Newline => "Newline",
            T::Error => "Error",
            T::Other => "Other",
            T::Keyword => "Keyword",
            T::KeywordDML => "DML",
            T::KeywordDDL => "DDL",
            T::KeywordCTE => "CTE",
            T::KeywordDCL => "DCL",
            T::KeywordOrder => "Order",
            T::KeywordTZCast => "TZCast",
            T::Name => "Name",
            T::NameBuiltin => "Builtin",
            T::NamePlaceholder => "Placeholder",
            T::Literal => "Literal",
            T::String => "String",
            T::StringSingle => "Single",
            T::StringSymbol => "Symbol",
            T::Number => "Number",
            T::NumberFloat => "Float",
            T::NumberHexadecimal => "Hexadecimal",
            T::NumberInteger => "Integer",
            T::Punctuation => "Punctuation",
            T::Operator => "Operator",
            T::OperatorComparison => "Comparison",
            T::Wildcard => "Wildcard",
            T::Comment => "Comment",
            T::CommentSingle => "Single",
            T::CommentSingleHint => "Hint",
            T::CommentMultiline => "Multiline",
            T::CommentMultilineHint => "Hint",
            T::Assignment => "Assignment",
            T::Generic => "Generic",
            T::Command => "Command",
        }
    }

    /// Dotted path as Python prints it, e.g. `Token.Literal.String.Single`.
    pub fn path(self) -> String {
        let mut parts = Vec::new();
        let mut cur = Some(self);
        while let Some(t) = cur {
            if t != T::Token {
                parts.push(t.short_name());
            }
            cur = t.parent();
        }
        parts.reverse();
        if parts.is_empty() {
            "Token".to_string()
        } else {
            format!("Token.{}", parts.join("."))
        }
    }

    /// Parse a dotted path such as `Keyword.DML` or `Token.Keyword.DML`.
    /// Accepts the aliases Python exposes at module level (`DML`, `String`,
    /// `Comparison`, ...).
    pub fn from_path(path: &str) -> Option<TokenType> {
        let p = path.strip_prefix("Token.").unwrap_or(path);
        let alias = match p {
            "Token" | "" => Some(T::Token),
            "DML" => Some(T::KeywordDML),
            "DDL" => Some(T::KeywordDDL),
            "CTE" => Some(T::KeywordCTE),
            "Comparison" => Some(T::OperatorComparison),
            "String" => Some(T::String),
            "Number" => Some(T::Number),
            "Whitespace" => Some(T::Whitespace),
            "Newline" => Some(T::Newline),
            "Command" => Some(T::Command),
            _ => None,
        };
        if alias.is_some() {
            return alias;
        }
        let full = format!("Token.{p}");
        T::ALL.iter().copied().find(|t| t.path() == full)
    }
}

impl fmt::Display for TokenType {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.path())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn subtree_membership() {
        assert!(T::KeywordDML.is_a(T::Keyword));
        assert!(T::Newline.is_a(T::Whitespace));
        assert!(T::Newline.is_a(T::Text));
        assert!(!T::Keyword.is_a(T::KeywordDML));
        assert!(T::StringSingle.is_a(T::Literal));
        assert!(T::CommentMultilineHint.is_a(T::Comment));
        assert!(T::Command.is_a(T::Generic));
        for t in T::ALL {
            assert!(t.is_a(T::Token));
        }
    }

    #[test]
    fn paths_round_trip() {
        assert_eq!(T::StringSingle.path(), "Token.Literal.String.Single");
        assert_eq!(T::Token.path(), "Token");
        for t in T::ALL {
            assert_eq!(T::from_path(&t.path()), Some(t), "{t}");
        }
        assert_eq!(T::from_path("Keyword.DML"), Some(T::KeywordDML));
        assert_eq!(T::from_path("Text.Whitespace"), Some(T::Whitespace));
    }
}
