//! Port of upstream tests/test_keywords.py.

use sqlparse_rs::lexer::{Action, Rule};
use sqlparse_rs::{Lexer, TokenType};

/// Python: `next(tt for action, tt in Lexer.get_default_instance()._SQL_REGEX
/// if action(number))`. Changed: Rust rules expose no match function, so each
/// rule is tried on its own in a one-rule lexer; it "matches" when the first
/// token it produces is that rule's own token type.
fn first_matching_rule_ttype(text: &str) -> TokenType {
    for rule in Lexer::default_instance().rules() {
        let mut lx = Lexer::new();
        lx.set_rules(vec![rule.clone()]);
        let toks = lx.tokenize(text);
        let ttype = match rule {
            Rule::Builtin(b) => match b.action() {
                Action::Emit(tt) => Some(tt),
                Action::Keyword => None,
            },
            Rule::Custom(_) => None,
        };
        match ttype {
            Some(tt) if toks.first().map(|t| t.0) == Some(tt) => return tt,
            // Keyword-lookup rules: matched if the first token isn't an Error.
            None if toks.first().is_some_and(|t| t.0 != TokenType::Error) => {
                return toks[0].0;
            }
            _ => {}
        }
    }
    panic!("no rule matched {text:?}");
}

#[test]
fn test_float_numbers() {
    for number in ["1.0", "-1.0", "1.", "-1.", ".1", "-.1"] {
        let ttype = first_matching_rule_ttype(number);
        assert_eq!(TokenType::NumberFloat, ttype, "case {number:?}");
    }
}
