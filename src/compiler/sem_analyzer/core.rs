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
//! Handles the core of the semantic analyzer
//!
//! ## Invariants
//!
//! -
//!
//! Author: Cole Francis

use std::collections::HashMap;

use super::SemAnalyzer;
use super::scope::Scope;
use crate::compiler::{
    error_handling::diagnostics::Diagnostics,
    objects::{ast::Program, symbol::Symbol},
};

impl<'a> SemAnalyzer<'a> {
    pub fn new(ast: Program, diagnostics: &'a mut Diagnostics) -> Self {
        Self {
            ast,
            symbols: Vec::new(),
            scopes: vec![Scope {
                symbols: HashMap::new(),
            }],
            diagnostics,
        }
    }

    pub fn analyze(mut self) -> (Program, Vec<Symbol>) {
        self.resolve_names();
        self.check_types();
        self.fold_const();

        (self.ast, self.symbols)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use crate::compiler::error_handling::span::Span;
    use crate::compiler::lexer::Lexer;
    use crate::compiler::objects::ast::*;
    use crate::compiler::objects::symbol::{NetPort, SymbolKind};
    use crate::compiler::objects::types::{Type, CompType, ArrayType};
    use crate::compiler::parser::Parser;

    #[test]
    fn integrate_front_end() {
        let mut diagnostics = Diagnostics::new();

        let tokens = Lexer::new(
            "
let n = {
    let a = 1;
    a+1
};

ent_t SINGLE = {A};

// rel_t MOD_ADD (in: Mod(3)) -> Mod(3) = in + 2;

rel_t ADD (b: Int) -> Int = n + b;

net FIRST {
    let n = 4;
    input a: Int;
    output q: Int[0:1];

    ADD(a) := q[0];

    init q[1] = n;
}

net SECOND {
    input a: Int;
    output c: Int[0:1];
    init a = n;

    a := b;

    FIRST {
        n = n,
        a := b,
        q := c,
    };
}
        ",
            &mut diagnostics,
        )
        .tokenize();

        let program = Parser::new(tokens, &mut diagnostics).parse();

        let (validated_program, symbols) = SemAnalyzer::new(program, &mut diagnostics).analyze();

        diagnostics.debug_print();

        assert_eq!(
            symbols,
            vec![
                Symbol {
                    name: "a".to_string(),
                    kind: SymbolKind::Const(Literal::Int(1)),
                    span: Span { line: 3, col: 9 },
                },
                Symbol {
                    name: "n".to_string(),
                    kind: SymbolKind::Const(Literal::Int(2)),
                    span: Span { line: 2, col: 5 },
                },
                Symbol {
                    name: "SINGLE".to_string(),
                    kind: SymbolKind::EntType,
                    span: Span { line: 7, col: 7 },
                },
                Symbol {
                    name: "A".to_string(),
                    kind: SymbolKind::EntMember {
                        parent: 2,
                        mapping: 0,
                    },
                    span: Span { line: 7, col: 17 },
                },
                Symbol {
                    name: "ADD".to_string(),
                    kind: SymbolKind::Rel_t {
                        input_types: vec![Type::Int],
                        return_type: Type::Int,
                        
                    },
                    span: Span { line: 11, col: 7 },
                },
                Symbol {
                    name: "b".to_string(),
                    kind: SymbolKind::Variable(Type::Int),
                    span: Span { line: 11, col: 12 },
                },
                Symbol {
                    name: "FIRST".to_string(),
                    kind: SymbolKind::Net {
                        ports: HashMap::from([
                            (
                                "a".to_string(),
                                NetPort {
                                    symbol: 8,
                                    input: true,
                                }
                            ),
                            (
                                "q".to_string(),
                                NetPort {
                                    symbol: 9,
                                    input: false,
                                }
                            ),
                        ]),
                        params: HashMap::from([
                            (
                                "n".to_string(),
                                7,
                            )
                        ]),
                    },
                    span: Span { line: 13, col: 5 },
                },
                Symbol {
                    name: "n".to_string(),
                    kind: SymbolKind::Variable(Type::Int),
                    span: Span {line: 14, col: 9},
                },
                Symbol {
                    name: "a".to_string(),
                    kind: SymbolKind::Ent(CompType::Prim(Type::Int)),
                    span: Span { line: 15, col: 11 },
                },
                Symbol {
                    name: "q".to_string(),
                    kind: SymbolKind::Ent(CompType::Array(ArrayType {
                        element_type: Box::new(CompType::Prim(Type::Int)),
                        start: Some(Box::new(Expr::Literal(Literal::Int(0)))),
                        end: Some(Box::new(Expr::Literal(Literal::Int(1)))),
                    })),
                    span: Span { line: 16, col: 12 },
                },
                Symbol {
                    name: "SECOND".to_string(),
                    kind: SymbolKind::Net {
                        ports: HashMap::from([
                            (
                                "a".to_string(),
                                NetPort {
                                    symbol: 11,
                                    input: true,
                                }
                            ),
                            (
                                "c".to_string(),
                                NetPort {
                                    symbol: 12,
                                    input: false,
                                }
                            ),
                        ]),
                        params: HashMap::new(),
                    },
                    span: Span { line: 23, col: 5 },
                },
                Symbol {
                    name: "a".to_string(),
                    kind: SymbolKind::Ent(CompType::Prim(Type::Int)),
                    span: Span { line: 24, col: 11 },
                },
                Symbol {
                    name: "c".to_string(),
                    kind: SymbolKind::Ent(CompType::Array(ArrayType {
                        element_type: Box::new(CompType::Prim(Type::Int)),
                        start: Some(Box::new(Expr::Literal(Literal::Int(0)))),
                        end: Some(Box::new(Expr::Literal(Literal::Int(1)))),
                    })),
                    span: Span { line: 25, col: 12 },
                },
                Symbol {
                    name: "b".to_string(),
                    kind: SymbolKind::Ent(CompType::Prim(Type::Int)),
                    span: Span {line: 28, col: 10},
                }
            ]
        );
        assert_eq!(
            validated_program,
            Program {
                seed: None, 
                items: vec![
                    Item::Rel(RelType {
                        name: Ident::Symbol(4),
                        params: vec![Param {
                            name: Ident::Symbol(5),
                            param_type: Type::Int,
                        },],
                        return_type: Type::Int,
                        body: Expr::Binary(BinaryExpr {
                            left: Box::new(Expr::Literal(Literal::Int(2))),
                            op: BinaryOp::Add,
                            right: Box::new(Expr::Ident(Ident::Symbol(5))),
                            op_span: Span { line: 11, col: 31 },
                            expr_type: Type::Int,
                        }),
                    }),
                    Item::Net(Net {
                        name: Ident::Symbol(6),
                        items: vec![
                            NetItem::Stmt(Statement::Var(Variable {
                                name: Ident::Symbol(7),
                                expr: Expr::Literal(Literal::Int(4)),
                            })),
                            NetItem::Input(InputEnt {
                                param: EntParam {
                                    name: Ident::Symbol(8),
                                    param_type: CompType::Prim(Type::Int),
                                },
                                span: Span { line: 15, col: 5 },
                            }),
                            NetItem::Output(OutputEnt {
                                param: EntParam {
                                    name: Ident::Symbol(9),
                                    param_type: CompType::Array(ArrayType {
                                        element_type: Box::new(CompType::Prim(Type::Int)),
                                        start: Some(Box::new(Expr::Literal(Literal::Int(0)))),
                                        end: Some(Box::new(Expr::Literal(Literal::Int(1)))),
                                    }),
                                },
                            }),
                            NetItem::RelInst(RelInst {
                                asignee: EntRef::Element(EntArrayElement {
                                    name: Box::new(EntRef::Whole(Ident::Symbol(9))),
                                    element: Expr::Literal(Literal::Int(0)),
                                }),
                                rel: Ident::Symbol(4),
                                args: vec![EntRef::Whole(Ident::Symbol(8)),],
                                delay: Expr::Literal(Literal::Int(1)),
                                span: Span { line: 18, col: 5 },
                            }),
                            NetItem::Init(EntInit {
                                ent: EntRef::Element(EntArrayElement {
                                    name: Box::new(EntRef::Whole(Ident::Symbol(9))),
                                    element: Expr::Literal(Literal::Int(1)),
                                }),
                                val: Expr::Ident(Ident::Symbol(7)),
                            }),
                        ],
                    }),
                    Item::Net(Net {
                        name: Ident::Symbol(10),
                        items: vec![
                            NetItem::Input(InputEnt {
                                param: EntParam {
                                    name: Ident::Symbol(11),
                                    param_type: CompType::Prim(Type::Int),
                                },
                                span: Span { line: 24, col: 5 },
                            }),
                            NetItem::Output(OutputEnt {
                                param: EntParam {
                                    name: Ident::Symbol(12),
                                    param_type: CompType::Array(ArrayType {
                                        element_type: Box::new(CompType::Prim(Type::Int)),
                                        start: Some(Box::new(Expr::Literal(Literal::Int(0)))),
                                        end: Some(Box::new(Expr::Literal(Literal::Int(1)))),
                                    }),
                                },
                            }),
                            NetItem::Init(EntInit {
                                ent: EntRef::Whole(Ident::Symbol(11)),
                                val: Expr::Ident(Ident::Symbol(1)),
                            }),
                            NetItem::Alias(EntAlias {
                                left: EntRef::Whole(Ident::Symbol(11)),
                                right: EntRef::Whole(Ident::Symbol(13)),
                                span: Span {line: 28, col: 10},
                            }),
                            NetItem::NetInst(NetInst {
                                net: Ident::Symbol(6),
                                reassigns: vec![
                                    Reassign {
                                        name: Ident::Symbol(7),
                                        expr: Expr::Ident(Ident::Symbol(1)),
                                        span: Span {line: 31, col: 11},
                                    }
                                ],
                                connections: vec![
                                    Connection {
                                        port: Ident::Symbol(8),
                                        ent: EntRef::Whole(Ident::Symbol(13)),
                                        span: Span { line: 32, col: 11 },
                                    },
                                    Connection {
                                        port: Ident::Symbol(9),
                                        ent: EntRef::Whole(Ident::Symbol(12)),
                                        span: Span { line: 33, col: 11 },
                                    },
                                ],
                                span: Span{line: 30, col: 5},
                            }),
                        ],
                    })
                ]
            }
        );
    }
}
