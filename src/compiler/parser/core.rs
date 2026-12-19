// Copyright 2026 Cole Francis
//
// Licensed under the Apache License, Version 2.0 (the "License");
// you may not use this file except in compliance with the License.
// You may obtain a copy of the License at
//
//     http://www.apache.org/licenses/LICENSE-2.0
//
// Unless required by applicable law or agreed to in writing, software
// distributed under the License is distributed on an "AS IS" BASIS,
// WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
// See the License for the specific language governing permissions and
// limitations under the License.

//! # core
//!
//! Handles the core of the parser
//!
//! ## Invariants
//!
//! - Last token must be Eof
//! - All parsing errors must be recovered from before the next item/statement
//!
//! Author: Cole Francis

use super::Parser;
use super::sync::SyncRule;
use crate::compiler::{
    error_handling::diagnostics::{Diagnostic, Diagnostics, Expected},
    lexer::token::{Token, TokenKind},
    objects::{ast::*, types::{Type, ArrayType}},
};

impl<'a> Parser<'a> {
    pub fn new(tokens: Vec<Token>, diagnostics: &'a mut Diagnostics) -> Self {
        Self {
            tokens,
            current: 0,
            diagnostics,
        }
    }

    pub fn parse(mut self) -> Program {
        let mut seed = None;
        let mut items = Vec::new();

        while self.peek().kind != TokenKind::Eof {
            let token = self.next();

            let item = match token.kind {
                TokenKind::Seed => {
                    if seed.is_some() {
                        self.diagnostics.error(Diagnostic::MultipleSeeds {
                            new_span: token.span.clone(),
                        });
                    }
                    seed = match self.next().kind {
                        TokenKind::IntLiteral(n) => Some(n as u64),
                        other => {
                            self.diagnostics.error(Diagnostic::UnexpectedToken {
                                expected: vec![Expected::IntLiteral],
                                found: other,
                                span: token.span.clone(),
                            });
                            self.sync(&SyncRule::Item);

                            None
                        }
                    };

                    // After setting the seed, we can discard the item
                    if seed.is_some() {
                        continue;
                    }

                    Item::Error
                },

                TokenKind::Let => match self.parse_stmt() {
                    Some(stmt) => Item::Stmt(stmt),
                    None => Item::Error,
                },

                TokenKind::Ent_t => match self.parse_ent_t() {
                    Some(ent) => Item::Ent(ent),
                    None => Item::Error,
                },

                TokenKind::Rel_t => match self.parse_rel_t() {
                    Some(rel) => Item::Rel(rel),
                    None => Item::Error,
                },

                TokenKind::NetToken => match self.parse_net() {
                    Some(net) => Item::Net(net),
                    None => Item::Error,
                },

                other => {
                    self.diagnostics.error(Diagnostic::UnexpectedToken {
                        expected: vec![
                            Expected::Token(TokenKind::Let),
                            Expected::Token(TokenKind::Ent_t),
                            Expected::Token(TokenKind::Rel_t),
                            Expected::Token(TokenKind::NetToken),
                        ],
                        found: other,
                        span: token.span,
                    });

                    self.sync(&SyncRule::Item);

                    Item::Error
                }
            };

            items.push(item);
        }

        Program { seed, items }
    }

    pub(super) fn peek(&self) -> &Token {
        &self.tokens[self.current]
    }

    pub(super) fn peek_n(&self, offset: usize) -> &Token {
        &self.tokens[self.current + offset]
    }

    pub(super) fn next(&mut self) -> Token {
        let token = self.tokens[self.current].clone();
        self.current += 1;
        token
    }

    pub(super) fn expect(&mut self, expected: TokenKind, rule: &SyncRule) -> Option<()> {
        let token = self.peek();

        if token.kind == expected {
            self.next();
            Some(())
        } else if token.kind == TokenKind::Eof {
            self.diagnostics.error(Diagnostic::UnexpectedToken {
                expected: vec![Expected::Token(expected)],
                found: TokenKind::Eof,
                span: token.span.clone(),
            });
            None
        } else {
            self.diagnostics.error(Diagnostic::UnexpectedToken {
                expected: vec![Expected::Token(expected)],
                found: token.kind.clone(),
                span: token.span.clone(),
            });
            self.sync(rule);
            None
        }
    }

    pub(super) fn expect_ident(&mut self, rule: &SyncRule) -> Option<Ident> {
        let token = self.peek();

        match token.kind.clone() {
            TokenKind::Ident(val) => {
                let span = token.span.clone();

                self.next();

                Some(Ident::Str { val, span })
            }
            TokenKind::Eof => {
                self.diagnostics.error(Diagnostic::UnexpectedToken {
                    expected: vec![Expected::Ident],
                    found: TokenKind::Eof,
                    span: token.span.clone(),
                });
                None
            }
            other => {
                self.diagnostics.error(Diagnostic::UnexpectedToken {
                    expected: vec![Expected::Ident],
                    found: other,
                    span: token.span.clone(),
                });
                self.sync(rule);
                None
            }
        }
    }

    pub(super) fn parse_type(&mut self, rule: &SyncRule) -> Option<Type> {
        let mut ty = self.parse_base_type(rule)?;

        while self.peek().kind == TokenKind::LSquare {
            self.next();

            let start = match self.parse_expr(0) {
                Some(expr) => expr,
                None => Expr::Error,
            };

            self.expect(TokenKind::Colon, rule)?;

            let end = match self.parse_expr(0) {
                Some(expr) => expr,
                None => Expr::Error,
            };

            self.expect(TokenKind::RSquare, rule)?;

            ty = Type::Array(ArrayType {
                element_type: Box::new(ty),
                start: Box::new(start),
                end: Box::new(end),
            });
        }

        Some(ty)
    }

    fn parse_base_type(&mut self, rule: &SyncRule) -> Option<Type> {
        let token = self.next();

        match token.kind {
            TokenKind::Bool => Some(Type::Bool),
            TokenKind::Impulse => Some(Type::Impulse),
            TokenKind::Int => Some(Type::Int),
            TokenKind::Float => Some(Type::Float),
            TokenKind::Complex => Some(Type::Complex),
            TokenKind::Mod => {
                self.expect(TokenKind::LParen, rule)?;

                let token = self.next();
                let n = match token.kind {
                    TokenKind::IntLiteral(n) => n,
                    other => {
                        self.diagnostics.error(Diagnostic::UnexpectedToken {
                            expected: vec![Expected::IntLiteral],
                            found: other,
                            span: token.span,
                        });
                        self.sync(rule);

                        return None;
                    }
                };
                self.expect(TokenKind::RParen, rule)?;

                Some(Type::Mod(n))
            }
            TokenKind::Ident(name) => Some(Type::Custom(Ident::Str {
                val: name,
                span: token.span,
            })),

            other => {
                self.diagnostics.error(Diagnostic::UnexpectedToken {
                    expected: vec![
                        Expected::Token(TokenKind::Bool),
                        Expected::Token(TokenKind::Impulse),
                        Expected::Token(TokenKind::Int),
                        Expected::Token(TokenKind::Float),
                        Expected::Token(TokenKind::Complex),
                        Expected::Ident,
                    ],
                    found: other,
                    span: token.span,
                });
                self.sync(rule);

                None
            }
        }
    }

    pub(super) fn parse_param(&mut self, rule: &SyncRule) -> Option<Param> {
        let name = self.expect_ident(rule)?;

        self.expect(TokenKind::Colon, rule)?;

        let param_type = self.parse_type(rule)?;

        Some(Param { name, param_type })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::compiler::error_handling::span::Span;
    use crate::compiler::lexer::{Lexer, token::TokenKind::*};
    use crate::compiler::objects::ast;

    fn build_token_vec(tokens: Vec<TokenKind>) -> Vec<Token> {
        tokens
            .into_iter()
            .map(|x| Token {
                kind: x,
                span: Span { line: 0, col: 0 },
            })
            .collect()
    }

    fn build_ident_str(name: &str) -> ast::Ident {
        ast::Ident::Str {
            val: name.to_string(),
            span: Span { line: 0, col: 0 },
        }
    }

    #[test]
    fn test_parse() {
        // seed 10

        // ent_t COIN = {H, T};

        // let a = 1;

        // rel_t ONE () -> Float = 1;

        // net EMPTY {}
        let kinds: Vec<TokenKind> = vec![
            Seed,
            IntLiteral(10),
            Ent_t,
            Ident("COIN".to_string()),
            Equals,
            LBrace,
            Ident("H".to_string()),
            Comma,
            Ident("T".to_string()),
            RBrace,
            Semicolon,
            Let,
            Ident("a".to_string()),
            Equals,
            IntLiteral(1),
            Semicolon,
            Rel_t,
            Ident("ONE".to_string()),
            LParen,
            RParen,
            Arrow,
            Float,
            Equals,
            IntLiteral(1),
            Semicolon,
            NetToken,
            Ident("EMPTY".to_string()),
            LBrace,
            RBrace,
            Eof,
        ];
        let tokens: Vec<Token> = build_token_vec(kinds);

        let mut diagnostics = Diagnostics::new();
        let result = Parser::new(tokens, &mut diagnostics).parse();

        assert_eq!(
            result,
            Program {
                seed: Some(10),
                items: vec![
                    Item::Ent(EntType {
                        name: build_ident_str("COIN"),
                        members: vec![build_ident_str("H"), build_ident_str("T")],
                    }),
                    Item::Stmt(Statement::Var(Variable {
                        name: build_ident_str("a"),
                        expr: Expr::Literal(Literal::Int(1)),
                    })),
                    Item::Rel(RelType {
                        name: build_ident_str("ONE"),
                        params: vec![],
                        return_type: Type::Float,
                        body: Expr::Literal(Literal::Int(1)),
                    }),
                    Item::Net(Net {
                        name: build_ident_str("EMPTY"),
                        items: vec![],
                    }),
                ],
            }
        );
        assert!(!diagnostics.has_errors());
    }

    #[test]
    fn multiple_seeds() {
        let kinds: Vec<TokenKind> = vec![
            Seed,
            IntLiteral(10),
            Seed,
            IntLiteral(20),
            Eof,
        ];
        let tokens: Vec<Token> = build_token_vec(kinds);

        let mut diagnostics = Diagnostics::new();
        let result = Parser::new(tokens, &mut diagnostics).parse();

        assert_eq!(
            result,
            Program {
                seed: Some(20),
                items: vec![],
            }
        );
        assert_eq!(diagnostics.num_errors(), 1);
    }

    #[test]
    fn array_types() {
        // Int[-1:7][1:1+1]
        let kinds: Vec<TokenKind> = vec![
            Int,
            LSquare,
            Minus,
            IntLiteral(1),
            Colon,
            IntLiteral(7),
            RSquare,
            LSquare,
            IntLiteral(1),
            Colon,
            IntLiteral(1),
            Plus,
            IntLiteral(1),
            RSquare,
            Eof,
        ];
        let tokens: Vec<Token> = build_token_vec(kinds);

        let mut diagnostics = Diagnostics::new();
        let result = Parser::new(tokens, &mut diagnostics).parse_type(&SyncRule::NetItem { depth: 0 });

        diagnostics.debug_print();

        assert_eq!(
            result,
            Some(Type::Array(ArrayType {
                element_type: Box::new(Type::Array(ArrayType {
                    element_type: Box::new(Type::Int),
                    start: Box::new(Expr::Unary(UnaryExpr {
                        expr: Box::new(Expr::Literal(Literal::Int(1))),
                        op: UnaryOp::Neg,
                        op_span: Span{line: 0, col: 0},
                        expr_type: Type::Unknown,
                    })),
                    end: Box::new(Expr::Literal(Literal::Int(7))),
                })),
                start: Box::new(Expr::Literal(Literal::Int(1))),
                end: Box::new(Expr::Binary(BinaryExpr {
                    left: Box::new(Expr::Literal(Literal::Int(1))),
                    right: Box::new(Expr::Literal(Literal::Int(1))),
                    op: BinaryOp::Add,
                    op_span: Span {line: 0, col: 0},
                    expr_type: Type::Unknown,
                })),
            }))
        );
    }

    #[test]
    fn integrate_lexer_parser() {
        let mut diagnostics = Diagnostics::new();
        let tokens = Lexer::new(
            "ent_t COIN = {H, T};
        
let a = 1;

rel_t ONE () -> Float = 1;

net EMPTY {}",
            &mut diagnostics,
        )
        .tokenize();

        let result = Parser::new(tokens, &mut diagnostics).parse();

        assert_eq!(
            result,
            Program {
                seed: None,
                items: vec![
                    Item::Ent(EntType {
                        name: ast::Ident::Str {
                            val: "COIN".to_string(),
                            span: Span { line: 1, col: 7 },
                        },
                        members: vec![
                            ast::Ident::Str {
                                val: "H".to_string(),
                                span: Span { line: 1, col: 15 },
                            },
                            ast::Ident::Str {
                                val: "T".to_string(),
                                span: Span { line: 1, col: 18 },
                            },
                        ],
                    }),
                    Item::Stmt(Statement::Var(Variable {
                        name: ast::Ident::Str {
                            val: "a".to_string(),
                            span: Span { line: 3, col: 5 },
                        },
                        expr: Expr::Literal(Literal::Int(1)),
                    })),
                    Item::Rel(RelType {
                        name: ast::Ident::Str {
                            val: "ONE".to_string(),
                            span: Span { line: 5, col: 7 },
                        },
                        params: vec![],
                        return_type: Type::Float,
                        body: Expr::Literal(Literal::Int(1)),
                    }),
                    Item::Net(Net {
                        name: ast::Ident::Str {
                            val: "EMPTY".to_string(),
                            span: Span { line: 7, col: 5 },
                        },
                        items: vec![],
                    }),
                ],
            }
        );
        assert!(!diagnostics.has_errors());
    }

    #[test]
    fn multiple_errors_1() {
        let mut diagnostics = Diagnostics::new();
        let tokens = Lexer::new(
            "let n = 1;
n = 2;
let n = 3;
let 9n = 4;
let n = 5;
let n = 6
let n = 7;
let n = $;
        ",
            &mut diagnostics,
        )
        .tokenize();

        let result = Parser::new(tokens, &mut diagnostics).parse();

        assert_eq!(
            result,
            Program {
                seed: None,
                items: vec![
                    Item::Stmt(Statement::Var(Variable {
                        name: ast::Ident::Str {
                            val: "n".to_string(),
                            span: Span { line: 1, col: 5 },
                        },
                        expr: Expr::Literal(Literal::Int(1)),
                    })),
                    Item::Error,
                    Item::Stmt(Statement::Var(Variable {
                        name: ast::Ident::Str {
                            val: "n".to_string(),
                            span: Span { line: 3, col: 5 },
                        },
                        expr: Expr::Literal(Literal::Int(3)),
                    })),
                    Item::Error,
                    Item::Stmt(Statement::Var(Variable {
                        name: ast::Ident::Str {
                            val: "n".to_string(),
                            span: Span { line: 5, col: 5 },
                        },
                        expr: Expr::Literal(Literal::Int(5)),
                    })),
                    Item::Error,
                    Item::Stmt(Statement::Var(Variable {
                        name: ast::Ident::Str {
                            val: "n".to_string(),
                            span: Span { line: 7, col: 5 },
                        },
                        expr: Expr::Literal(Literal::Int(7)),
                    })),
                    Item::Stmt(Statement::Var(Variable {
                        name: ast::Ident::Str {
                            val: "n".to_string(),
                            span: Span { line: 8, col: 5 },
                        },
                        expr: Expr::Error,
                    })),
                ]
            }
        );
        assert_eq!(diagnostics.num_errors(), 6);
    }

    #[test]
    fn multiple_errors_2() {
        let mut diagnostics = Diagnostics::new();
        let tokens = Lexer::new(
            "rel_t A : () -> Float = a;

net {

}
net A {
    input A: Bool
}
        ",
            &mut diagnostics,
        )
        .tokenize();

        let result = Parser::new(tokens, &mut diagnostics).parse();

        assert_eq!(
            result,
            Program {
                seed: None,
                items: vec![
                    Item::Error,
                    Item::Error,
                    Item::Net(Net {
                        name: ast::Ident::Str {
                            val: "A".to_string(),
                            span: Span { line: 6, col: 5 },
                        },
                        items: vec![NetItem::Error],
                    }),
                ]
            }
        );
        assert_eq!(diagnostics.num_errors(), 3);
    }
}
