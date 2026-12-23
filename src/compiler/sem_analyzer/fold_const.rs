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

//! # fold_const
//!
//! Handles folding of compile-time constants in the annotated ast
//!
//! Invariants
//!
//! - All global let statements must be folded. Under normal compilation, assuming proper name resolution, it is impossible to have an unfolded global let statement.
//!
//! Author: Cole Francis

use rand::SeedableRng;
use rand_chacha::ChaCha8Rng;

use super::SemAnalyzer;

use crate::compiler::{
    error_handling::diagnostics::Diagnostics,
    objects::{
        ast::*,
        symbol::{Symbol, SymbolKind},
        types::{Type, CompType},
    },
};

impl<'a> SemAnalyzer<'a> {
    pub(super) fn fold_const(&mut self) {
        let items = std::mem::take(&mut self.ast.items);
        self.ast.items = Vec::with_capacity(items.len());

        for item in items {
            if let Some(folded_item) = self.fold_item(item) {
                self.ast.items.push(folded_item);
            }
        }
    }

    fn fold_item(&mut self, item: Item) -> Option<Item> {
        match item {
            Item::Stmt(Statement::Var(var)) => {
                self.fold_variable(var, false);
                None
            }
            Item::Rel(rel_type) => Some(Item::Rel(self.fold_rel(rel_type))),
            Item::Net(net) => Some(Item::Net(self.fold_net(net))),

            _ => None,
        }
    }

    // returning None means the statement was sucessfully folded
    pub(super) fn fold_variable(
        &mut self,
        stmt: Variable,
        fold_sample: bool,
    ) -> Option<Variable> {
        let mut rng = match self.ast.seed {
            Some(seed) => ChaCha8Rng::seed_from_u64(seed),
            None => ChaCha8Rng::from_rng(&mut rand::rng()),
        };

        Self::fold_let_inner(stmt, fold_sample, &mut self.symbols, &mut rng, self.diagnostics)
    }

    pub fn fold_let_inner(
        mut stmt: Variable,
        fold_sample: bool,
        symbols: &mut [Symbol],
        rng: &mut ChaCha8Rng,
        diagnostics: &mut Diagnostics,
    ) -> Option<Variable> {
        

        stmt.expr = Self::fold_expr_inner(stmt.expr, fold_sample, symbols, rng, diagnostics);

        if let Expr::Literal(literal) = stmt.expr {
            if let Ident::Symbol(id) = stmt.name {
                symbols[id].kind = SymbolKind::Const(literal);
            }

            return None;
        }

        Some(stmt)
    }

    fn fold_rel(&mut self, mut rel_t: RelType) -> RelType {
        // Do not fold samples as these are evaluated compile-time
        rel_t.body = self.fold_expr(rel_t.body, true);

        rel_t
    }

    fn fold_net(&mut self, mut net_t: Net) -> Net {
        for item in &mut net_t.items {
            match item {
                NetItem::Stmt(statement) => {
                    *statement = match std::mem::replace(statement, Statement::Error) {
                        Statement::Var(var) => self.fold_variable(var, false).map(Statement::Var).unwrap_or(Statement::Error),

                        _ => Statement::Error,
                    };
                }

                NetItem::Input(input) => {
                    let Ident::Symbol(ent_id) = input.param.name else {
                        unreachable!("names should be resolved");
                    };

                    let owned_type = match &mut self.symbols[ent_id].kind {
                        SymbolKind::Ent(ent_type) => {
                            std::mem::replace(ent_type, CompType::Unknown)
                        }
                        _ => unreachable!("Should be ent symbol"),
                    };

                    let folded_type = self.fold_comp_type(owned_type);

                    match &mut self.symbols[ent_id].kind {
                        SymbolKind::Ent(ent_type) => *ent_type = folded_type,
                        _ => unreachable!("Should be ent symbol"),
                    }
                }

                NetItem::Output(output) => {
                    let Ident::Symbol(ent_id) = output.param.name else {
                        unreachable!("names should be resolved");
                    };

                    let owned_type = match &mut self.symbols[ent_id].kind {
                        SymbolKind::Ent(ent_type) => {
                            std::mem::replace(ent_type, CompType::Unknown)
                        }
                        _ => unreachable!("Should be ent symbol"),
                    };

                    let folded_type = self.fold_comp_type(owned_type);

                    match &mut self.symbols[ent_id].kind {
                        SymbolKind::Ent(ent_type) => *ent_type = folded_type,
                        _ => unreachable!("Should be ent symbol"),
                    }
                }

                NetItem::Init(ent_init) => {
                    let Ident::Symbol(ent_id) = ent_init.param.name else {
                        unreachable!("names should be resolved");
                    };

                    let owned_type = match &mut self.symbols[ent_id].kind {
                        SymbolKind::Ent(ent_type) => {
                            std::mem::replace(ent_type, CompType::Unknown)
                        }
                        _ => unreachable!("Should be ent symbol"),
                    };

                    let folded_type = self.fold_comp_type(owned_type);

                    match &mut self.symbols[ent_id].kind {
                        SymbolKind::Ent(ent_type) => *ent_type = folded_type,
                        _ => unreachable!("Should be ent symbol"),
                    }

                    let owned_expr = std::mem::replace(&mut ent_init.val, Expr::Error);

                    // Do not fold samples as these are evaluated upon the instantiation of a net
                    ent_init.val = self.fold_expr(owned_expr, true);
                }

                NetItem::Alias(ent_alias) => {
                    let owned_left = std::mem::replace(&mut ent_alias.left, EntRef::Error);
                    let owned_right = std::mem::replace(&mut ent_alias.right, EntRef::Error);

                    ent_alias.left = self.fold_ent_ref(owned_left, true);
                    ent_alias.right = self.fold_ent_ref(owned_right, true);
                }

                NetItem::RelInst(rel_inst) => {
                    let owned_asignee = std::mem::replace(&mut rel_inst.asignee, EntRef::Error);
                    rel_inst.asignee = self.fold_ent_ref(owned_asignee, true);

                    for arg in &mut rel_inst.args {
                        let owned_arg = std::mem::replace(arg, EntRef::Error);
                        *arg = self.fold_ent_ref(owned_arg, true);
                    }

                    let owned_expr = std::mem::replace(&mut rel_inst.delay, Expr::Error);

                    // Do not fold samples as these are evaluated upon the instantiation of a net
                    rel_inst.delay = self.fold_expr(owned_expr, true);
                }

                NetItem::NetInst(net_inst) => {
                    for reassign in &mut net_inst.reassigns {
                        let owned_expr = std::mem::replace(&mut reassign.expr, Expr::Error);

                        reassign.expr = self.fold_expr(owned_expr, true);
                    }

                    for connection in &mut net_inst.connections {
                        let owned_ent = std::mem::replace(&mut connection.ent, EntRef::Error);
                        connection.ent = self.fold_ent_ref(owned_ent, true);
                    }
                }

                _ => {}
            }
        }
        net_t
    }

    fn fold_comp_type(&mut self, ty: CompType) -> CompType {
        match ty {
            CompType::Array(mut array) => {
                array.element_type = Box::new(
                    self.fold_comp_type(*array.element_type)
                );

                let start = std::mem::replace(&mut *array.start, Expr::Error);
                array.start = Box::new(self.fold_expr(start, true));

                let end = std::mem::replace(&mut *array.end, Expr::Error);
                array.end = Box::new(self.fold_expr(end, true));

                CompType::Array(array)
            }

            // Types without expressions or nested types don't need folding.
            ty => ty,
        }
    }

    fn fold_ent_ref(&mut self, ent_ref: EntRef, only_deterministic: bool) -> EntRef {
        match ent_ref {
            EntRef::Whole(ident) => EntRef::Whole(ident),

            EntRef::Slice(mut slice) => {
                slice.start = self.fold_expr(slice.start, only_deterministic);
                slice.end = self.fold_expr(slice.end, only_deterministic);

                EntRef::Slice(slice)
            }

            EntRef::Element(mut element) => {
                element.element = self.fold_expr(element.element, only_deterministic);

                EntRef::Element(element)
            }

            EntRef::Error => EntRef::Error,
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use super::*;
    use crate::compiler::error_handling::diagnostics::Diagnostics;
    use crate::compiler::error_handling::span::Span;
    use crate::compiler::objects::symbol::{NetPort, Symbol};
    use crate::compiler::objects::types::ArrayType;
    use crate::compiler::sem_analyzer::scope::Scope;

    #[test]
    fn fold_let_1() {
        // let n = 1;
        let mut diagnostics = Diagnostics::new();
        let mut sem_analyzer = SemAnalyzer {
            ast: Program { seed: None, items: Vec::new() },
            symbols: vec![Symbol {
                name: "n".to_string(),
                kind: SymbolKind::Variable(Type::Int),
                span: Span { line: 0, col: 0 },
            }],
            scopes: vec![Scope {
                symbols: HashMap::from([("n".to_string(), 0)]),
            }],

            diagnostics: &mut diagnostics,
        };

        let result = sem_analyzer.fold_variable(
            Variable {
                name: Ident::Symbol(0),
                expr: Expr::Literal(Literal::Int(1)),
            },
            true,
        );

        assert_eq!(result, None);
        assert_eq!(
            sem_analyzer.symbols,
            vec![Symbol {
                name: "n".to_string(),
                kind: SymbolKind::Const(Literal::Int(1)),
                span: Span { line: 0, col: 0 },
            },]
        );
    }

    #[test]
    fn fold_ent_ref() {
        // n[1+4:2*5]
        let mut diagnostics = Diagnostics::new();
        let mut sem_analyzer = SemAnalyzer {
            ast: Program { seed: None, items: Vec::new() },
            symbols: vec![
                Symbol {
                    name: "n".to_string(),
                    kind: SymbolKind::Ent(CompType::Prim(Type::Int)),
                    span: Span { line: 0, col: 0 },
                },
            ],
            scopes: vec![Scope {
                symbols: HashMap::from([("n".to_string(), 0)]),
            }],
            diagnostics: &mut diagnostics,
        };

        let result = sem_analyzer.fold_ent_ref(EntRef::Slice(EntArraySlice {
            name: Box::new(EntRef::Whole(Ident::Symbol(0))),
            start: Expr::Binary(BinaryExpr {
                left: Box::new(Expr::Literal(Literal::Int(1))),
                right: Box::new(Expr::Literal(Literal::Int(4))),
                op: BinaryOp::Add,
                op_span: Span{line: 0, col: 0},
                expr_type: Type::Int,
            }),
            end: Expr::Binary(BinaryExpr {
                left: Box::new(Expr::Literal(Literal::Int(2))),
                right: Box::new(Expr::Literal(Literal::Int(5))),
                op: BinaryOp::Mul,
                op_span: Span{line: 0, col: 0},
                expr_type: Type::Int,
            }),
        }), true);

        assert_eq!(result, EntRef::Slice(EntArraySlice {
            name: Box::new(EntRef::Whole(Ident::Symbol(0))),
            start: Expr::Literal(Literal::Int(5)),
            end: Expr::Literal(Literal::Int(10)),
        }))
    }

    #[test]
    fn fold_program() {
        // let n = 1;

        // rel_t ADD_N : (a:Int) -> Int = a + n;

        // net NET {
        //     input in: Int[0:3*1];
        //     output out: Int;

        //     init b: Int = 2+n;

        //     out := ADD_N(in[n]) @ n+1;
        // }
        let mut diagnostics = Diagnostics::new();
        let mut sem_analyzer = SemAnalyzer {
            ast: Program {
                seed: None, 
                items: vec![
                    Item::Stmt(Statement::Var(Variable {
                        name: Ident::Symbol(0),
                        expr: Expr::Literal(Literal::Int(1)),
                    })),
                    Item::Rel(RelType {
                        name: Ident::Symbol(1),
                        params: vec![Param {
                            name: Ident::Symbol(2),
                            param_type: Type::Int,
                        }],
                        return_type: Type::Int,
                        body: Expr::Binary(BinaryExpr {
                            left: Box::new(Expr::Ident(Ident::Symbol(2))),
                            right: Box::new(Expr::Ident(Ident::Symbol(0))),
                            op: BinaryOp::Add,
                            op_span: Span { line: 0, col: 0 },
                            expr_type: Type::Int,
                        }),
                    }),
                    Item::Net(Net {
                        name: Ident::Symbol(3),
                        items: vec![
                            NetItem::Input(InputEnt {
                                param: EntParam {
                                    name: Ident::Symbol(4),
                                    param_type: CompType::Prim(Type::Int),
                                },
                                span: Span { line: 0, col: 0 },
                            }),
                            NetItem::Output(OutputEnt {
                                param: EntParam {
                                    name: Ident::Symbol(5),
                                    param_type: CompType::Prim(Type::Int),
                                },
                            }),
                            NetItem::Init(EntInit {
                                param: EntParam {
                                    name: Ident::Symbol(6),
                                    param_type: CompType::Prim(Type::Int),
                                },
                                val: Expr::Binary(BinaryExpr {
                                    left: Box::new(Expr::Literal(Literal::Int(2))),
                                    right: Box::new(Expr::Ident(Ident::Symbol(0))),
                                    op: BinaryOp::Add,
                                    op_span: Span { line: 0, col: 0 },
                                    expr_type: Type::Int,
                                }),
                            }),
                            NetItem::RelInst(RelInst {
                                asignee: EntRef::Whole(Ident::Symbol(5)),
                                rel: Ident::Symbol(1),
                                args: vec![EntRef::Element(EntArrayElement {
                                    name: Box::new(EntRef::Whole(Ident::Symbol(4))),
                                    element: Expr::Ident(Ident::Symbol(0)),
                                })],
                                delay: Expr::Binary(BinaryExpr {
                                    left: Box::new(Expr::Ident(Ident::Symbol(0))),
                                    right: Box::new(Expr::Literal(Literal::Int(1))),
                                    op: BinaryOp::Add,
                                    op_span: Span {line: 0, col: 0},
                                    expr_type: Type::Int,
                                }),
                                span: Span { line: 0, col: 0 },
                            }),
                        ],
                    }),
                ],
            },
            symbols: vec![
                Symbol {
                    name: "n".to_string(),
                    kind: SymbolKind::Variable(Type::Int),
                    span: Span { line: 0, col: 0 },
                },
                Symbol {
                    name: "ADD_N".to_string(),
                    kind: SymbolKind::Rel_t {
                        input_types: vec![Type::Int],
                        return_type: Type::Int,
                        
                    },
                    span: Span { line: 0, col: 0 },
                },
                Symbol {
                    name: "a".to_string(),
                    kind: SymbolKind::Variable(Type::Int),
                    span: Span { line: 0, col: 0 },
                },
                Symbol {
                    name: "NET".to_string(),
                    kind: SymbolKind::Net {
                        ports: HashMap::from([
                            (
                                "in".to_string(),
                                NetPort {
                                    symbol: 4,
                                    input: true,
                                },
                            ),
                            (
                                "in".to_string(),
                                NetPort {
                                    symbol: 5,
                                    input: false,
                                },
                            ),
                        ]),
                        params: HashMap::new(),
                    },
                    span: Span { line: 0, col: 0 },
                },
                Symbol {
                    name: "in".to_string(),
                    kind: SymbolKind::Ent(CompType::Array(ArrayType {
                        element_type: Box::new(CompType::Prim(Type::Int)),
                        start: Box::new(Expr::Literal(Literal::Int(0))),
                        end: Box::new(Expr::Binary(BinaryExpr {
                            left: Box::new(Expr::Literal(Literal::Int(3))),
                            right: Box::new(Expr::Literal(Literal::Int(1))),
                            op: BinaryOp::Mul,
                            op_span: Span{line: 0, col: 0},
                            expr_type: Type::Int,
                        }))
                    })),
                    span: Span { line: 0, col: 0 },
                },
                Symbol {
                    name: "out".to_string(),
                    kind: SymbolKind::Ent(CompType::Prim(Type::Int)),
                    span: Span { line: 0, col: 0 },
                },
                Symbol {
                    name: "b".to_string(),
                    kind: SymbolKind::Ent(CompType::Prim(Type::Int)),
                    span: Span { line: 0, col: 0 },
                },
            ],
            scopes: vec![Scope {
                symbols: HashMap::from([("n".to_string(), 0)]),
            }],

            diagnostics: &mut diagnostics,
        };

        sem_analyzer.fold_const();

        assert_eq!(
            sem_analyzer.ast,
            Program {
                seed: None, 
                items: vec![
                    Item::Rel(RelType {
                        name: Ident::Symbol(1),
                        params: vec![Param {
                            name: Ident::Symbol(2),
                            param_type: Type::Int,
                        }],
                        return_type: Type::Int,
                        body: Expr::Binary(BinaryExpr {
                            left: Box::new(Expr::Ident(Ident::Symbol(2))),
                            right: Box::new(Expr::Literal(Literal::Int(1))),
                            op: BinaryOp::Add,
                            op_span: Span { line: 0, col: 0 },
                            expr_type: Type::Int,
                        }),
                    }),
                    Item::Net(Net {
                        name: Ident::Symbol(3),
                        items: vec![
                            NetItem::Input(InputEnt {
                                param: EntParam {
                                    name: Ident::Symbol(4),
                                    param_type: CompType::Prim(Type::Int),
                                },
                                span: Span { line: 0, col: 0 },
                            }),
                            NetItem::Output(OutputEnt {
                                param: EntParam {
                                    name: Ident::Symbol(5),
                                    param_type: CompType::Prim(Type::Int),
                                },
                            }),
                            NetItem::Init(EntInit {
                                param: EntParam {
                                    name: Ident::Symbol(6),
                                    param_type: CompType::Prim(Type::Int),
                                },
                                val: Expr::Literal(Literal::Int(3)),
                            }),
                            NetItem::RelInst(RelInst {
                                asignee: EntRef::Whole(Ident::Symbol(5)),
                                rel: Ident::Symbol(1),
                                args: vec![EntRef::Element(EntArrayElement {
                                    name: Box::new(EntRef::Whole(Ident::Symbol(4))),
                                    element: Expr::Literal(Literal::Int(1)),
                                })],
                                delay: Expr::Literal(Literal::Int(2)),
                                span: Span { line: 0, col: 0 },
                            }),
                        ],
                    }),
                ]
            }
        );

        assert_eq!(sem_analyzer.symbols, vec![
            Symbol {
                name: "n".to_string(),
                kind: SymbolKind::Const(Literal::Int(1)),
                span: Span { line: 0, col: 0 },
            },
            Symbol {
                name: "ADD_N".to_string(),
                kind: SymbolKind::Rel_t {
                    input_types: vec![Type::Int],
                    return_type: Type::Int,
                    
                },
                span: Span { line: 0, col: 0 },
            },
            Symbol {
                name: "a".to_string(),
                kind: SymbolKind::Variable(Type::Int),
                span: Span { line: 0, col: 0 },
            },
            Symbol {
                name: "NET".to_string(),
                kind: SymbolKind::Net {
                    ports: HashMap::from([
                        (
                            "in".to_string(),
                            NetPort {
                                symbol: 4,
                                input: true,
                            },
                        ),
                        (
                            "in".to_string(),
                            NetPort {
                                symbol: 5,
                                input: false,
                            },
                        ),
                    ]),
                    params: HashMap::new(),
                },
                span: Span { line: 0, col: 0 },
            },
            Symbol {
                name: "in".to_string(),
                kind: SymbolKind::Ent(CompType::Array(ArrayType {
                    element_type: Box::new(CompType::Prim(Type::Int)),
                    start: Box::new(Expr::Literal(Literal::Int(0))),
                    end: Box::new(Expr::Literal(Literal::Int(3))),
                })),
                span: Span { line: 0, col: 0 },
            },
            Symbol {
                name: "out".to_string(),
                kind: SymbolKind::Ent(CompType::Prim(Type::Int)),
                span: Span { line: 0, col: 0 },
            },
            Symbol {
                name: "b".to_string(),
                kind: SymbolKind::Ent(CompType::Prim(Type::Int)),
                span: Span { line: 0, col: 0 },
            },
        ],);
    }
}
