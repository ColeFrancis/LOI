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
//! Handles handles network
//!
//! ## Invariants
//!
//! - No input/output items in a for/cases/block item
//!
//! Author: Cole Francis

use super::Parser;
use super::sync::SyncRule;
use crate::compiler::{
    error_handling::diagnostics::{Diagnostic, Expected},
    lexer::token::TokenKind,
    objects::{ast::*, types::{CompType, ArrayType}},
};

impl<'a> Parser<'a> {
    // Net token already consumed
    pub(super) fn parse_net(&mut self) -> Option<Net> {
        let name = self.expect_ident(&SyncRule::Item)?;

        self.expect(TokenKind::LBrace, &SyncRule::Item)?;

        let mut items = Vec::new();

        while self.peek().kind != TokenKind::RBrace {
            items.push(match self.parse_net_item(0, true) {
                Some(item) => item,
                None => NetItem::Error,
            });
        }

        self.expect(TokenKind::RBrace, &SyncRule::Item)?;

        Some(Net { name, items })
    }

    fn parse_net_item(&mut self, depth: usize, allow_io: bool) -> Option<NetItem> {
        let token = &self.peek();

        match &token.kind {
            TokenKind::Let => {
                self.next();

                match self.parse_stmt() {
                    Some(stmt) => Some(NetItem::Stmt(stmt)),
                    None => Some(NetItem::Error),
                }
            }

            TokenKind::Input if allow_io => {
                let span = self.peek().span.clone();
                self.next();

                let item = NetItem::Input(InputEnt {
                    param: self.parse_ent_param(&SyncRule::NetItem { depth })?,
                    span,
                });

                self.expect(TokenKind::Semicolon, &SyncRule::NetItem { depth })?;

                Some(item)
            }

            TokenKind::Output if allow_io => {
                self.next();

                let item = NetItem::Output(OutputEnt {
                    param: self.parse_ent_param(&SyncRule::NetItem { depth })?,
                });

                self.expect(TokenKind::Semicolon, &SyncRule::NetItem { depth })?;

                Some(item)
            }

            TokenKind::Ent => {
                self.next();

                let item = NetItem::Ent(Ent {
                    param: self.parse_ent_param(&SyncRule::NetItem { depth })?,
                });

                self.expect(TokenKind::Semicolon, &SyncRule::NetItem { depth })?;

                Some(item)
            }

            TokenKind::Init => {
                self.next();
                Some(NetItem::Init(self.parse_init_ent(depth)?))
            }

            TokenKind::For => {
                self.next();
                Some(NetItem::For(self.parse_for_item(depth)?))
            }

            TokenKind::Cases => {
                self.next();
                Some(NetItem::Cases(self.parse_cases_item(depth)?))
            }

            TokenKind::LBrace => {
                self.next();
                Some(NetItem::Block(self.parse_block_item(depth)?))
            }

            TokenKind::Ident(_) => match self.peek_n(1).kind {
                TokenKind::Connect | TokenKind::LSquare => Some(NetItem::Alias(self.parse_ent_alias(depth)?)),
                TokenKind::LParen => Some(NetItem::RelInst(self.parse_rel_inst(depth)?)),
                TokenKind::LBrace => Some(NetItem::NetInst(self.parse_net_inst(depth)?)),
                _ => {
                    self.diagnostics.error(Diagnostic::UnexpectedToken {
                        expected: vec![
                            Expected::Token(TokenKind::LParen),
                            Expected::Token(TokenKind::LBrace),
                        ],
                        found: self.peek_n(1).kind.clone(),
                        span: self.peek_n(1).span.clone(),
                    });

                    self.sync(&SyncRule::NetItem { depth });

                    None
                }
            },

            // Special case when allow_io is false
            TokenKind::Input => {
                self.diagnostics.error(Diagnostic::UnexpectedToken {
                    expected: vec![
                        Expected::Token(TokenKind::Ent),
                        Expected::Token(TokenKind::Init),
                        Expected::Token(TokenKind::For),
                        Expected::Token(TokenKind::Cases),
                        Expected::Ident,
                    ],
                    found: TokenKind::Input,
                    span: token.span.clone(),
                });

                self.next();
                self.sync(&SyncRule::NetItem { depth });

                None
            },

            // Special case when allow_io is false
            TokenKind::Output => {
                self.diagnostics.error(Diagnostic::UnexpectedToken {
                    expected: vec![
                        Expected::Token(TokenKind::Ent),
                        Expected::Token(TokenKind::Init),
                        Expected::Token(TokenKind::For),
                        Expected::Token(TokenKind::Cases),
                        Expected::Ident,
                    ],
                    found: TokenKind::Output,
                    span: token.span.clone(),
                });

                self.next();
                self.sync(&SyncRule::NetItem { depth });

                None
            },

            other => {
                self.diagnostics.error(Diagnostic::UnexpectedToken {
                    expected: vec![
                        Expected::Token(TokenKind::Input),
                        Expected::Token(TokenKind::Output),
                        Expected::Token(TokenKind::Ent),
                        Expected::Token(TokenKind::Init),
                        Expected::Token(TokenKind::For),
                        Expected::Token(TokenKind::Cases),
                        Expected::Ident,
                    ],
                    found: other.clone(),
                    span: token.span.clone(),
                });

                self.sync(&SyncRule::NetItem { depth });

                None
            }
        }
    }

    fn parse_init_ent(&mut self, depth: usize) -> Option<EntInit> {
        let ent = self.expect_ent_ref(&SyncRule::NetItem { depth })?;

        self.expect(TokenKind::Equals, &SyncRule::NetItem { depth })?;

        let val = match self.parse_expr(0) {
            Some(expr) => expr,
            None => Expr::Error,
        };

        self.expect(TokenKind::Semicolon, &SyncRule::NetItem { depth })?;

        Some(EntInit { ent, val })
    }

    fn parse_for_item(&mut self, depth: usize) -> Option<ForItem> {
        let span = self.peek().span.clone();
        let var = self.expect_ident(&SyncRule::NetItem { depth })?;

        self.expect(TokenKind::In, &SyncRule::NetItem { depth })?;

        self.expect(TokenKind::LSquare, &SyncRule::NetItem { depth })?;

        let start = match self.parse_expr(0) {
            Some(expr) => expr,
            None => Expr::Error,
        };

        self.expect(TokenKind::Colon, &SyncRule::NetItem { depth })?;

        let end = match self.parse_expr(0) {
            Some(expr) => expr,
            None => Expr::Error,
        };

        self.expect(TokenKind::RSquare, &SyncRule::NetItem { depth })?;

        // Same depth because sync depth is relative to the item its processing?
        let item = match self.parse_net_item(depth, false) {
            Some(item) => item,
            None => NetItem::Error,
        };

        Some(ForItem {
            var,
            start,
            end,
            item: Box::new(item),
            span,
        })
    }

    fn parse_cases_item(&mut self, depth: usize) -> Option<CasesItem> {
        let span = self.peek().span.clone();

        let scrutinee = match self.parse_expr(0) {
            Some(expr) => expr,
            None => Expr::Error,
        };

        self.expect(TokenKind::LBrace, &SyncRule::NetItem { depth })?;

        let mut arms = Vec::new();

        while self.peek().kind != TokenKind::RBrace {
            arms.push(self.parse_cases_item_arm(depth)?);
        }

        self.expect(TokenKind::RBrace, &SyncRule::NetItem { depth })?;

        Some(CasesItem {
            scrutinee,
            arms,
            span,
        })
    }

    fn parse_cases_item_arm(&mut self, depth: usize) -> Option<CasesItemArm> {
        let arm_span = self.peek().span.clone();

        let pattern = self.parse_pattern()?;

        self.expect(TokenKind::Colon, &SyncRule::NetItem { depth: depth + 1 })?;

        // Same depth because sync depth is relative to the item its processing?
        let item = match self.parse_net_item(depth, false) {
            Some(item) => item,
            None => NetItem::Error,
        };

        Some(CasesItemArm {
            pattern,
            item,
            arm_span,
        })
    }

    // { already consumed
    fn parse_block_item(&mut self, depth: usize) -> Option<BlockItem> {
        let mut items = Vec::new();

        while self.peek().kind != TokenKind::RBrace {
            items.push(match self.parse_net_item(depth, false) {
                Some(item) => item,
                None => NetItem::Error,
            });
        }

        self.expect(TokenKind::RBrace, &SyncRule::NetItem { depth })?;

        Some(BlockItem { items })
    }

    fn parse_ent_alias(&mut self, depth: usize) -> Option<EntAlias> {
        let left = self.expect_ent_ref(&SyncRule::NetItem { depth })?;

        self.expect(TokenKind::Connect, &SyncRule::NetItem { depth })?;

        let span = self.peek().span.clone();

        let right = self.expect_ent_ref(&SyncRule::NetItem { depth })?;

        self.expect(TokenKind::Semicolon, &SyncRule::NetItem { depth })?;

        Some(EntAlias {
            left,
            right,
            span,
        })
    }

    fn parse_rel_inst(&mut self, depth: usize) -> Option<RelInst> {
        let span = self.peek().span.clone();
        let rel = self.expect_ident(&SyncRule::NetItem { depth })?;

        self.expect(TokenKind::LParen, &SyncRule::NetItem { depth })?;

        let mut args = Vec::new();

        while self.peek().kind != TokenKind::RParen {
            args.push(self.expect_ent_ref(&SyncRule::NetItem { depth })?);

            if self.peek().kind == TokenKind::Comma {
                self.next();
            } else {
                break;
            }
        }

        self.expect(TokenKind::RParen, &SyncRule::NetItem { depth })?;

        self.expect(TokenKind::Connect, &SyncRule::NetItem { depth })?;

        let asignee = self.expect_ent_ref(&SyncRule::NetItem { depth })?;

        let delay = if self.peek().kind == TokenKind::At {
            self.next();

            match self.parse_expr(0) {
                Some(expr) => expr,
                None => Expr::Error,
            }
        } else {
            Expr::Literal(Literal::Int(1))
        };

        self.expect(TokenKind::Semicolon, &SyncRule::NetItem { depth })?;

        Some(RelInst {
            asignee,
            rel,
            args,
            delay,
            span,
        })
    }

    fn parse_net_inst(&mut self, depth: usize) -> Option<NetInst> {
        let span = self.peek().span.clone();
        let net = self.expect_ident(&SyncRule::NetItem { depth })?;

        self.expect(TokenKind::LBrace, &SyncRule::NetItem { depth })?;

        let mut connections = Vec::new();
        let mut reassigns = Vec::new();

        while self.peek().kind != TokenKind::RBrace {
            self.parse_connection_or_reassign(&mut connections, &mut reassigns, depth+1)?;

            if self.peek().kind == TokenKind::Comma {
                self.next();
            } else {
                break;
            }
        }

        self.expect(TokenKind::RBrace, &SyncRule::NetItem { depth });

        self.expect(TokenKind::Semicolon, &SyncRule::NetItem { depth })?;

        Some(NetInst { net, reassigns, connections, span})
    }

    fn parse_connection_or_reassign(&mut self, connections: &mut Vec<Connection>, reassigns: &mut Vec<Reassign>, depth: usize) -> Option<()> {
        let name = self.expect_ident(&SyncRule::NetItem { depth })?;

        let span = self.peek().span.clone();

        match self.peek().kind {
            TokenKind::Equals => {
                self.next();

                let expr = match self.parse_expr(0) {
                    Some(expr) => expr,
                    None => Expr::Error,
                };

                reassigns.push(Reassign { name, expr, span });
            }

            _ => {
                self.expect(TokenKind::Connect, &SyncRule::NetItem { depth })?;

                let ent = self.expect_ent_ref(&SyncRule::NetItem { depth })?;

                connections.push(Connection { port: name, ent, span })
            }
        }

        Some(())
    }

    pub(super) fn parse_ent_type(&mut self, rule: &SyncRule) -> Option<CompType> {
        let mut ty = CompType::Prim(self.parse_type(rule)?);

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

            ty = CompType::Array(ArrayType {
                element_type: Box::new(ty),
                start: Some(Box::new(start)),
                end: Some(Box::new(end)),
            });
        }

        Some(ty)
    }

    fn parse_ent_param(&mut self, rule: &SyncRule) -> Option<EntParam> {
        let name = self.expect_ident(rule)?;

        self.expect(TokenKind::Colon, rule)?;

        let param_type = self.parse_ent_type(rule)?;

        Some(EntParam {name, param_type})
    }

    fn expect_ent_ref(&mut self, rule: &SyncRule) -> Option<EntRef> {
        let mut ent_ref = EntRef::Whole(self.expect_ident(rule)?);
        while self.peek().kind == TokenKind::LSquare {
            self.next();

            let start = match self.parse_expr(0) {
                Some(expr) => expr,
                None => Expr::Error,
            };

            if self.peek().kind == TokenKind::Colon {
                self.next();

                let end = match self.parse_expr(0) {
                    Some(expr) => expr,
                    None => Expr::Error,
                };

                ent_ref = EntRef::Slice(EntArraySlice {
                    name: Box::new(ent_ref),
                    start,
                    end,
                });
            } else {
                ent_ref = EntRef::Element(EntArrayElement {
                    name: Box::new(ent_ref),
                    element: start,
                });
            }

            self.expect(TokenKind::RSquare, &SyncRule::NetItem { depth: 0 })?;
        }

        Some(ent_ref)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::compiler::error_handling::diagnostics::Diagnostics;
    use crate::compiler::error_handling::span::Span;
    use crate::compiler::lexer::token::{Token, TokenKind::*};
    use crate::compiler::objects::ast;
    use crate::compiler::objects::types::{Type, CompType, ArrayType};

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
        let result = Parser::new(tokens, &mut diagnostics).parse_ent_type(&SyncRule::NetItem { depth: 0 });

        diagnostics.debug_print();

        assert_eq!(
            result,
            Some(CompType::Array(ArrayType {
                element_type: Box::new(CompType::Array(ArrayType {
                    element_type: Box::new(CompType::Prim(Type::Int)),
                    start: Some(Box::new(Expr::Unary(UnaryExpr {
                        expr: Box::new(Expr::Literal(Literal::Int(1))),
                        op: UnaryOp::Neg,
                        op_span: Span{line: 0, col: 0},
                        expr_type: Type::Unknown,
                    }))),
                    end: Some(Box::new(Expr::Literal(Literal::Int(7)))),
                })),
                start: Some(Box::new(Expr::Literal(Literal::Int(1)))),
                end: Some(Box::new(Expr::Binary(BinaryExpr {
                    left: Box::new(Expr::Literal(Literal::Int(1))),
                    right: Box::new(Expr::Literal(Literal::Int(1))),
                    op: BinaryOp::Add,
                    op_span: Span {line: 0, col: 0},
                    expr_type: Type::Unknown,
                }))),
            }))
        );
    }

    #[test]
    fn net_add() {
        // net ADD {
        //     input a: Bool[1:2];
        //     input b: Bool;

        //     output sum: Bool;
        //     output cout: Bool;

        //     input cin = false;

        //     HALF_ADD {
        //         n = 1+2,
        //         a := a,
        //         b := b,
        //         sum := h1_sum[1:1][2], 
        //         cout := h1_carry,
        //     };

        //     HALF_ADD {
        //         a := h1_sum,
        //         b := cin,
        //         sum := sum,
        //         cout := h2_carry,
        //     };

        //     for i in [0:2]
        //         OR(h1_carry, h2_carry) := cout @ 2;

        //     cases n {
        //         0: cout := c;
        //         _: {
        //             b := c;
        //             c := d;
        //         }
        //     }

        // }
        let kinds: Vec<TokenKind> = vec![
            Ident("ADD".to_string()),
            LBrace,
            Input,
            Ident("a".to_string()),
            Colon,
            Bool,
            LSquare,
            IntLiteral(1),
            Colon,
            IntLiteral(2),
            RSquare,
            Semicolon,
            Input,
            Ident("b".to_string()),
            Colon,
            Bool,
            Semicolon,
            Output,
            Ident("sum".to_string()),
            Colon,
            Bool,
            Semicolon,
            Output,
            Ident("cout".to_string()),
            Colon,
            Bool,
            Semicolon,
            Init,
            Ident("cin".to_string()),
            Equals,
            BoolLiteral(false),
            Semicolon,
            Ident("HALF_ADD".to_string()),
            LBrace,
            Ident("n".to_string()),
            Equals,
            IntLiteral(1),
            Plus,
            IntLiteral(2),
            Comma,
            Ident("a".to_string()),
            Connect,
            Ident("a".to_string()),
            Comma,
            Ident("b".to_string()),
            Connect,
            Ident("b".to_string()),
            Comma,
            Ident("sum".to_string()),
            Connect,
            Ident("h1_sum".to_string()),
            LSquare,
            IntLiteral(1),
            Colon,
            IntLiteral(1),
            RSquare,
            LSquare,
            IntLiteral(2),
            RSquare,
            Comma,
            Ident("cout".to_string()),
            Connect,
            Ident("h1_carry".to_string()),
            Comma,
            RBrace,
            Semicolon,
            Ident("HALF_ADD".to_string()),
            LBrace,
            Ident("a".to_string()),
            Connect,
            Ident("h1_sum".to_string()),
            Comma,
            Ident("b".to_string()),
            Connect,
            Ident("cin".to_string()),
            Comma,
            Ident("sum".to_string()),
            Connect,
            Ident("sum".to_string()),
            Comma,
            Ident("cout".to_string()),
            Connect,
            Ident("h2_carry".to_string()),
            Comma,
            RBrace,
            Semicolon,
            For,
            Ident("i".to_string()),
            In,
            LSquare,
            IntLiteral(0),
            Colon,
            IntLiteral(2),
            RSquare,
            Ident("OR".to_string()),
            LParen,
            Ident("h1_carry".to_string()),
            Comma,
            Ident("h2_carry".to_string()),
            RParen,
            Connect,
            Ident("cout".to_string()),
            At,
            IntLiteral(2),
            Semicolon,
            Cases,
            Ident("n".to_string()),
            LBrace,
            IntLiteral(0),
            Colon,
            Ident("cout".to_string()),
            Connect,
            Ident("c".to_string()),
            Semicolon,
            Underscore,
            Colon,
            LBrace,
            Ident("b".to_string()),
            Connect,
            Ident("c".to_string()),
            Semicolon,
            Ident("c".to_string()),
            Connect,
            Ident("d".to_string()),
            Semicolon,
            RBrace,
            RBrace,
            RBrace,
            Eof,
        ];

        let tokens: Vec<Token> = build_token_vec(kinds);

        let mut diagnostics = Diagnostics::new();
        let mut parser = Parser::new(tokens, &mut diagnostics);

        let result = parser.parse_net();

        diagnostics.debug_print();

        assert_eq!(
            result,
            Some(Net {
                name: build_ident_str("ADD"),
                items: vec![
                    NetItem::Input(InputEnt {
                        param: EntParam {
                            name: build_ident_str("a"),
                            param_type: CompType::Array(ArrayType {
                                element_type: Box::new(CompType::Prim(Type::Bool)),
                                start: Some(Box::new(Expr::Literal(Literal::Int(1)))),
                                end: Some(Box::new(Expr::Literal(Literal::Int(2)))),
                            }),
                        },
                        span: Span { line: 0, col: 0 },
                    }),
                    NetItem::Input(InputEnt {
                        param: EntParam {
                            name: build_ident_str("b"),
                            param_type: CompType::Prim(Type::Bool),
                        },
                        span: Span { line: 0, col: 0 },
                    }),
                    NetItem::Output(OutputEnt {
                        param: EntParam {
                            name: build_ident_str("sum"),
                            param_type: CompType::Prim(Type::Bool),
                        },
                    }),
                    NetItem::Output(OutputEnt {
                        param: EntParam {
                            name: build_ident_str("cout"),
                            param_type: CompType::Prim(Type::Bool),
                        },
                    }),
                    NetItem::Init(EntInit {
                        ent: EntRef::Whole(build_ident_str("cin")),
                        val: Expr::Literal(Literal::Bool(false)),
                    }),
                    NetItem::NetInst(NetInst {
                        net: build_ident_str("HALF_ADD"),
                        reassigns: vec![
                            Reassign {
                                name: build_ident_str("n"),
                                expr: Expr::Binary(BinaryExpr {
                                    left: Box::new(Expr::Literal(Literal::Int(1))),
                                    right: Box::new(Expr::Literal(Literal::Int(2))),
                                    op: BinaryOp::Add,
                                    op_span: Span {line: 0, col: 0},
                                    expr_type: Type::Unknown,
                                }),
                                span: Span { line: 0, col: 0 },
                            }
                        ],
                        connections: vec![
                            Connection {
                                port: build_ident_str("a"),
                                ent: EntRef::Whole(build_ident_str("a")),
                                span: Span { line: 0, col: 0 },
                            },
                            Connection {
                                port: build_ident_str("b"),
                                ent: EntRef::Whole(build_ident_str("b")),
                                span: Span { line: 0, col: 0 },
                            },
                            Connection {
                                port: build_ident_str("sum"),
                                ent: EntRef::Element(EntArrayElement {
                                    name: Box::new(EntRef::Slice(EntArraySlice {
                                        name: Box::new(EntRef::Whole(build_ident_str("h1_sum"))),
                                        start: Expr::Literal(Literal::Int(1)),
                                        end: Expr::Literal(Literal::Int(1)),
                                    })),
                                    element: Expr::Literal(Literal::Int(2)),
                                }),
                                span: Span { line: 0, col: 0 },
                            },
                            Connection {
                                port: build_ident_str("cout"),
                                ent: EntRef::Whole(build_ident_str("h1_carry")),
                                span: Span { line: 0, col: 0 },
                            },
                        ],
                        span: Span{line: 0, col: 0},
                    }),
                    NetItem::NetInst(NetInst {
                        net: build_ident_str("HALF_ADD"),
                        reassigns: vec![],
                        connections: vec![
                            Connection {
                                port: build_ident_str("a"),
                                ent: EntRef::Whole(build_ident_str("h1_sum")),
                                span: Span { line: 0, col: 0 },
                            },
                            Connection {
                                port: build_ident_str("b"),
                                ent: EntRef::Whole(build_ident_str("cin")),
                                span: Span { line: 0, col: 0 },
                            },
                            Connection {
                                port: build_ident_str("sum"),
                                ent: EntRef::Whole(build_ident_str("sum")),
                                span: Span { line: 0, col: 0 },
                            },
                            Connection {
                                port: build_ident_str("cout"),
                                ent: EntRef::Whole(build_ident_str("h2_carry")),
                                span: Span { line: 0, col: 0 },
                            },
                        ],
                        span: Span{line: 0, col: 0},
                    }),
                    NetItem::For(ForItem {
                        var: build_ident_str("i"),
                        start: Expr::Literal(Literal::Int(0)),
                        end: Expr::Literal(Literal::Int(2)),
                        item: Box::new(NetItem::RelInst(RelInst {
                            asignee: EntRef::Whole(build_ident_str("cout")),
                            rel: build_ident_str("OR"),
                            args: vec![
                                EntRef::Whole(build_ident_str("h1_carry")), 
                                EntRef::Whole(build_ident_str("h2_carry")),
                            ],
                            delay: Expr::Literal(Literal::Int(2)),
                            span: Span { line: 0, col: 0 },
                        })),
                        span: Span {line: 0, col: 0},
                    }),
                    NetItem::Cases(CasesItem {
                        scrutinee: Expr::Ident(build_ident_str("n")),
                        arms: vec![
                            CasesItemArm {
                                pattern: vec![SimplePattern::Literal(Literal::Int(0))],
                                item: NetItem::Alias(EntAlias {
                                    left: EntRef::Whole(build_ident_str("cout")),
                                    right: EntRef::Whole(build_ident_str("c")),
                                    span: Span {line: 0, col: 0},
                                }),
                                arm_span: Span {line: 0, col: 0},
                            },
                            CasesItemArm {
                                pattern: vec![SimplePattern::Default],
                                item: NetItem::Block(BlockItem {
                                    items: vec![
                                        NetItem::Alias(EntAlias {
                                            left: EntRef::Whole(build_ident_str("b")),
                                            right: EntRef::Whole(build_ident_str("c")),
                                            span: Span {line: 0, col: 0},
                                        }),
                                        NetItem::Alias(EntAlias {
                                            left: EntRef::Whole(build_ident_str("c")),
                                            right: EntRef::Whole(build_ident_str("d")),
                                            span: Span {line: 0, col: 0},
                                        }),
                                    ],
                                }),
                                arm_span: Span {line: 0, col: 0},
                            },
                        ],
                        span: Span {line: 0, col: 0},
                    }),
                ],
            })
        );
    }

    #[test]
    fn net_empty() {
        // net EMPTY {}
        let kinds: Vec<TokenKind> = vec![Ident("EMPTY".to_string()), LBrace, RBrace, Eof];

        let tokens: Vec<Token> = build_token_vec(kinds);

        let mut diagnostics = Diagnostics::new();
        let mut parser = Parser::new(tokens, &mut diagnostics);

        let result = parser.parse_net();

        assert_eq!(
            result,
            Some(Net {
                name: build_ident_str("EMPTY"),
                items: vec![],
            })
        );
    }

    #[test]
    fn net_bad_1() {
        // net ADD {
        //     input a: Bool;
        //     input b Bool; // missing colon

        //     output sum: Bool;
        // }
        let kinds: Vec<TokenKind> = vec![
            Ident("ADD".to_string()),
            LBrace,
            Input,
            Ident("a".to_string()),
            Colon,
            Bool,
            Semicolon,
            Input,
            Ident("b".to_string()),
            Bool,
            Semicolon,
            Output,
            Ident("sum".to_string()),
            Colon,
            Bool,
            Semicolon,
            RBrace,
            Eof,
        ];

        let tokens: Vec<Token> = build_token_vec(kinds);

        let mut diagnostics = Diagnostics::new();
        let mut parser = Parser::new(tokens, &mut diagnostics);

        let result = parser.parse_net();

        assert_eq!(
            result,
            Some(Net {
                name: build_ident_str("ADD"),
                items: vec![
                    NetItem::Input(InputEnt {
                        param: EntParam {
                            name: build_ident_str("a"),
                            param_type: CompType::Prim(Type::Bool),
                        },
                        span: Span { line: 0, col: 0 },
                    }),
                    NetItem::Error,
                    NetItem::Output(OutputEnt {
                        param: EntParam {
                            name: build_ident_str("sum"),
                            param_type: CompType::Prim(Type::Bool),
                        },
                    }),
                ],
            })
        );
        assert_eq!(diagnostics.num_errors(), 1);
    }

    #[test]
    fn net_bad_2() {
        // net ADD {
        //     input a: ; // missing bool
        //     input b : Bool;

        //     sum: Bool; // missing output
        // }
        let kinds: Vec<TokenKind> = vec![
            Ident("ADD".to_string()),
            LBrace,
            Input,
            Ident("a".to_string()),
            Colon,
            Semicolon,
            Input,
            Ident("b".to_string()),
            Colon,
            Bool,
            Semicolon,
            Ident("sum".to_string()),
            Colon,
            Bool,
            Semicolon,
            RBrace,
            Eof,
        ];

        let tokens: Vec<Token> = build_token_vec(kinds);

        let mut diagnostics = Diagnostics::new();
        let mut parser = Parser::new(tokens, &mut diagnostics);

        let result = parser.parse_net();

        assert_eq!(
            result,
            Some(Net {
                name: build_ident_str("ADD"),
                items: vec![
                    NetItem::Error,
                    NetItem::Input(InputEnt {
                        param: EntParam {
                            name: build_ident_str("b"),
                            param_type: CompType::Prim(Type::Bool),
                        },
                        span: Span { line: 0, col: 0 },
                    }),
                    NetItem::Error,
                ],
            })
        );
        assert_eq!(diagnostics.num_errors(), 2);
    }

    #[test]
    fn net_bad_3() {
        // net ADD {
        //     input a: Bool;
        //     input b: Bool // missing semicolon

        //     output sum: Bool;
        // }
        let kinds: Vec<TokenKind> = vec![
            Ident("ADD".to_string()),
            LBrace,
            Input,
            Ident("a".to_string()),
            Colon,
            Bool,
            Semicolon,
            Input,
            Ident("b".to_string()),
            Colon,
            Bool,
            Output,
            Ident("sum".to_string()),
            Colon,
            Bool,
            Semicolon,
            RBrace,
            Eof,
        ];

        let tokens: Vec<Token> = build_token_vec(kinds);

        let mut diagnostics = Diagnostics::new();
        let mut parser = Parser::new(tokens, &mut diagnostics);

        let result = parser.parse_net();

        assert_eq!(
            result,
            Some(Net {
                name: build_ident_str("ADD"),
                items: vec![
                    NetItem::Input(InputEnt {
                        param: EntParam {
                            name: build_ident_str("a"),
                            param_type: CompType::Prim(Type::Bool),
                        },
                        span: Span { line: 0, col: 0 },
                    }),
                    NetItem::Error,
                    NetItem::Output(OutputEnt {
                        param: EntParam {
                            name: build_ident_str("sum"),
                            param_type: CompType::Prim(Type::Bool),
                        },
                    }),
                ],
            })
        );
        assert_eq!(diagnostics.num_errors(), 1);
    }

    #[test]
    fn net_bad_4() {
        // net A {
        //     B {
        //         c  d,   // missing connect
        //         e := f,
        //     };
        // }
        let kinds: Vec<TokenKind> = vec![
            Ident("A".to_string()),
            LBrace,
            Ident("B".to_string()),
            LBrace,
            Ident("c".to_string()),
            Ident("d".to_string()),
            Comma,
            Ident("e".to_string()),
            Connect,
            Ident("f".to_string()),
            Comma,
            RBrace,
            Semicolon,
            RBrace,
            Eof,
        ];

        let tokens: Vec<Token> = build_token_vec(kinds);

        let mut diagnostics = Diagnostics::new();
        let mut parser = Parser::new(tokens, &mut diagnostics);

        let result = parser.parse_net();

        assert_eq!(
            result,
            Some(Net {
                name: build_ident_str("A"),
                items: vec![NetItem::Error,],
            })
        );
        assert_eq!(diagnostics.num_errors(), 1);
    }

    #[test]
    fn net_bad_5() {
        // net A {
        //     B {
        //         c :=,   // missing ident
        //         e := f,
        //     };
        // }
        let kinds: Vec<TokenKind> = vec![
            Ident("A".to_string()),
            LBrace,
            Ident("B".to_string()),
            LBrace,
            Ident("c".to_string()),
            Connect,
            Comma,
            Ident("e".to_string()),
            Connect,
            Ident("f".to_string()),
            Comma,
            RBrace,
            Semicolon,
            RBrace,
            Eof,
        ];

        let tokens: Vec<Token> = build_token_vec(kinds);

        let mut diagnostics = Diagnostics::new();
        let mut parser = Parser::new(tokens, &mut diagnostics);

        let result = parser.parse_net();

        assert_eq!(
            result,
            Some(Net {
                name: build_ident_str("A"),
                items: vec![NetItem::Error,],
            })
        );
        assert_eq!(diagnostics.num_errors(), 1);
    }

    #[test]
    fn net_bad_6() {
        // net A {
        //     B {
        //         c := d,
        //         e := f,
        //     } // Missing semicolon
        // }
        let kinds: Vec<TokenKind> = vec![
            Ident("A".to_string()),
            LBrace,
            Ident("B".to_string()),
            LBrace,
            Ident("c".to_string()),
            Connect,
            Ident("d".to_string()),
            Comma,
            Ident("e".to_string()),
            Connect,
            Ident("f".to_string()),
            Comma,
            RBrace,
            RBrace,
            Eof,
        ];

        let tokens: Vec<Token> = build_token_vec(kinds);

        let mut diagnostics = Diagnostics::new();
        let mut parser = Parser::new(tokens, &mut diagnostics);

        let result = parser.parse_net();

        assert_eq!(
            result,
            Some(Net {
                name: build_ident_str("A"),
                items: vec![NetItem::Error,],
            })
        );
        assert_eq!(diagnostics.num_errors(), 1);
    }

    #[test]
    fn net_bad_7() {
        // net ADD {
        //     cout  OR(h1_carry, h2_carry); // missing connect
        // }
        let kinds: Vec<TokenKind> = vec![
            Ident("ADD".to_string()),
            LBrace,
            Ident("cout".to_string()),
            Ident("OR".to_string()),
            LParen,
            Ident("h1_carry".to_string()),
            Comma,
            Ident("h2_carry".to_string()),
            RParen,
            Semicolon,
            RBrace,
            Eof,
        ];

        let tokens: Vec<Token> = build_token_vec(kinds);

        let mut diagnostics = Diagnostics::new();
        let mut parser = Parser::new(tokens, &mut diagnostics);

        let result = parser.parse_net();

        assert_eq!(
            result,
            Some(Net {
                name: build_ident_str("ADD"),
                items: vec![NetItem::Error],
            })
        );
        assert_eq!(diagnostics.num_errors(), 1);
    }

    #[test]
    fn net_bad_8() {
        // net NET {
        //     a := a;
        //     {
        //         a := a;
        //         a := a // missing semicolon
        //         a := a;
        //     }
        //     a := a;
        // }
        let kinds: Vec<TokenKind> = vec![
            Ident("ADD".to_string()),
            LBrace,
            Ident("a".to_string()),
            Connect,
            Ident("a".to_string()),
            Semicolon,
            LBrace,
            Ident("a".to_string()),
            Connect,
            Ident("a".to_string()),
            Semicolon,
            Ident("a".to_string()),
            Connect,
            Ident("a".to_string()),
            Ident("a".to_string()),
            Connect,
            Ident("a".to_string()),
            Semicolon,
            RBrace,
            Ident("a".to_string()),
            Connect,
            Ident("a".to_string()),
            Semicolon,
            RBrace,
            Eof,
        ];

        let tokens: Vec<Token> = build_token_vec(kinds);

        let mut diagnostics = Diagnostics::new();
        let mut parser = Parser::new(tokens, &mut diagnostics);

        let result = parser.parse_net();

        assert_eq!(
            result,
            Some(Net {
                name: build_ident_str("ADD"),
                items: vec![
                    NetItem::Alias(EntAlias {
                        left: EntRef::Whole(build_ident_str("a")),
                        right: EntRef::Whole(build_ident_str("a")),
                        span: Span { line: 0, col: 0 },
                    }),
                    NetItem::Block(BlockItem {
                        items: vec![
                            NetItem::Alias(EntAlias {
                                left: EntRef::Whole(build_ident_str("a")),
                                right: EntRef::Whole(build_ident_str("a")),
                                span: Span { line: 0, col: 0 },
                            }),
                            NetItem::Error,
                            NetItem::Alias(EntAlias {
                                left: EntRef::Whole(build_ident_str("a")),
                                right: EntRef::Whole(build_ident_str("a")),
                                span: Span { line: 0, col: 0 },
                            }),
                        ],
                    }),
                    NetItem::Alias(EntAlias {
                        left: EntRef::Whole(build_ident_str("a")),
                        right: EntRef::Whole(build_ident_str("a")),
                        span: Span { line: 0, col: 0 },
                    }),
                ],
            })
        );
        assert_eq!(diagnostics.num_errors(), 1);
    }

    #[test]
    fn net_bad_9() {
        // net NET {
        //     {
        //         input a: Bool; // no input/output in for/cases/block item
        //         REL(a) := b;
        //     }
        //     for i in [0:1] output b: Bool; // no input/output in for/cases/block item
        // }
        let kinds: Vec<TokenKind> = vec![
            Ident("ADD".to_string()),
            LBrace,
            LBrace,
            Input,
            Ident("a".to_string()),
            Colon,
            Bool,
            Semicolon,
            Ident("REL".to_string()),
            LParen,
            Ident("a".to_string()),
            RParen,
            Connect,
            Ident("b".to_string()),
            Semicolon,
            RBrace,
            For,
            Ident("i".to_string()),
            In,
            LSquare,
            IntLiteral(0),
            Colon,
            IntLiteral(1),
            RSquare,
            Output,
            Ident("b".to_string()),
            Colon,
            Bool,
            Semicolon,
            RBrace,
            Eof,
        ];

        let tokens: Vec<Token> = build_token_vec(kinds);

        let mut diagnostics = Diagnostics::new();
        let mut parser = Parser::new(tokens, &mut diagnostics);

        let result = parser.parse_net();

        assert_eq!(
            result,
            Some(Net {
                name: build_ident_str("ADD"),
                items: vec![
                    NetItem::Block(BlockItem {
                        items: vec![
                            NetItem::Error,
                            NetItem::RelInst(RelInst {
                                asignee: EntRef::Whole(build_ident_str("b")),
                                rel: build_ident_str("REL"),
                                args: vec![EntRef::Whole(build_ident_str("a"))],
                                delay: Expr::Literal(Literal::Int(1)),
                                span: Span {line: 0, col: 0},
                            }),
                        ],
                    }),
                    NetItem::For(ForItem {
                        var: build_ident_str("i"),
                        start: Expr::Literal(Literal::Int(0)),
                        end: Expr::Literal(Literal::Int(1)),
                        item: Box::new(NetItem::Error),
                        span: Span {line: 0, col: 0},
                    }),
                ],
            })
        );
        assert_eq!(diagnostics.num_errors(), 2);
    }
}
