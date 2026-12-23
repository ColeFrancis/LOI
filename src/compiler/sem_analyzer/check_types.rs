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

//! # check_types
//!
//! Handles checking and assigning of types for annotated ast
//!
//! ## Invariants
//!
//! - All incoming symbols will have Type::Unknown
//! - With ent alias statements, at least one of the types must be known before
//!
//! Author: Cole Francis

use super::SemAnalyzer;
use crate::compiler::{
    error_handling::diagnostics::Diagnostic,
    error_handling::span::Span,
    objects::{
        ast::*,
        symbol::{SymbolId, SymbolKind},
        types::Type,
    },
};

impl<'a> SemAnalyzer<'a> {
    // Add type info to symbols
    // Verify all types match
    // Check number of relation arguments
    // Also check only one default in samples/Caseses
    pub(super) fn check_types(&mut self) {
        let items = std::mem::take(&mut self.ast.items);
        self.ast.items = Vec::with_capacity(items.len());

        for item in items {
            if let Some(resolved_item) = self.check_item(item) {
                self.ast.items.push(resolved_item);
            }
        }
    }

    fn check_item(&mut self, item: Item) -> Option<Item> {
        match item {
            Item::Stmt(Statement::Var(var)) => Some(Item::Stmt(Statement::Var(self.check_variable(var)))),
            Item::Rel(rel_type) => self.check_rel(rel_type).map(Item::Rel),
            Item::Net(net) => self.check_net(net).map(Item::Net),
            _ => None,
        }
    }

    // There is no way checking types on Variable results in an error item.
    pub(super) fn check_variable(&mut self, mut stmt: Variable) -> Variable {
        stmt.expr = self.add_types_expr(stmt.expr).unwrap_or(Expr::Error);

        let expr_type = self.get_expr_type(&stmt.expr);

        if let Ident::Symbol(symbol_id) = stmt.name {
            if let SymbolKind::Variable(var_type) = &mut self.symbols[symbol_id].kind {
                *var_type = expr_type;
            }
        }

        stmt
    }

    fn check_rel(&mut self, mut rel_t: RelType) -> Option<RelType> {
        // Annotate types of each parameter's symbol
        // Annotate types of parameter and return in the relations name symbol
        // Check expression type matches return type

        for param in &mut rel_t.params {
            if let Ident::Symbol(param_id) = param.name {
                if let SymbolKind::Variable(param_symbol_type) = &mut self.symbols[param_id].kind {
                    *param_symbol_type = param.param_type.clone();
                }
            }

            if let Ident::Symbol(rel_name_id) = rel_t.name {
                if let SymbolKind::Rel_t { input_types, .. } = &mut self.symbols[rel_name_id].kind {
                    input_types.push(param.param_type.clone());
                }
            }
        }

        rel_t.body = self.add_types_expr(rel_t.body).unwrap_or(Expr::Error);

        let expr_type = self.get_expr_type(&rel_t.body);

        let span = match &rel_t.name {
            Ident::Str { span, .. } => span.clone(), // Not reached but needed for compiling
            Ident::Symbol(id) => self.symbols[*id].span.clone(),
        };

        rel_t.return_type = self
            .verify_return_type(&rel_t.return_type, &expr_type, &span)
            .unwrap_or(Type::Error);

        if let Ident::Symbol(rel_name_id) = rel_t.name {
            if let SymbolKind::Rel_t { return_type, .. } = &mut self.symbols[rel_name_id].kind {
                *return_type = rel_t.return_type.clone();
            }
        }

        Some(rel_t)
    }

    fn check_net(&mut self, mut net: Net) -> Option<Net> {
        // For each net inst, verify the type
        // Verify type for init
        // Verify type and number of parameters of rel inst
        // Verify types for connections in net inst

        for item in &mut net.items {
            let owned_item = std::mem::replace(item, NetItem::Error);

            *item = self.check_net_item(owned_item).unwrap_or(NetItem::Error);
        }

        Some(net)
    }

    fn check_net_item(&mut self, item: NetItem) -> Option<NetItem> {
        match item {
            NetItem::Stmt(statement) => match statement {
                Statement::Var(var) => Some(NetItem::Stmt(Statement::Var(self.check_variable(var)))),
                Statement::Inline(_) => unreachable!("inlines should be resolved"),
                Statement::Error => Some(NetItem::Error),
            }

            NetItem::Input(input_ent) => {
                let Ident::Symbol(id) = input_ent.param.name else {
                    return None; // Not reachable
                };

                let (symbol_type, span) = self.get_ent_type(id)?;

                let new_type =
                    self.compare_ent_types(symbol_type, input_ent.param.param_type.clone(), &span)?;

                if let SymbolKind::Ent(ty) = &mut self.symbols[id].kind {
                    *ty = new_type;
                }

                Some(NetItem::Input(input_ent))
            }

            NetItem::Output(output_ent) => {
                let Ident::Symbol(id) = output_ent.param.name else {
                    return None; // Not reachable
                };

                let (symbol_type, span) = self.get_ent_type(id)?;

                let new_type =
                    self.compare_ent_types(symbol_type, output_ent.param.param_type.clone(), &span)?;

                if let SymbolKind::Ent(ty) = &mut self.symbols[id].kind {
                    *ty = new_type;
                }

                Some(NetItem::Output(output_ent))
            }

            NetItem::Init(mut ent_init) => {
                let Ident::Symbol(id) = ent_init.param.name else {
                    return None; // Not reachable
                };

                let (symbol_type, span) = self.get_ent_type(id)?;

                let new_type =
                    self.compare_ent_types(symbol_type, ent_init.param.param_type.clone(), &span)?;

                ent_init.val = self.add_types_expr(ent_init.val)?;
                let expr_type = self.get_expr_type(&ent_init.val);

                let new_type = self.verify_return_type(&new_type, &expr_type, &span)?;

                if let SymbolKind::Ent(ty) = &mut self.symbols[id].kind {
                    *ty = new_type;
                }

                Some(NetItem::Init(ent_init))
            }

            // Rule: One of the entities must already have a known type?
            NetItem::Alias(ent_alias) => {
                let id_l = self.get_ent_ref_symbol(&ent_alias.left)?;
                let id_r = self.get_ent_ref_symbol(&ent_alias.right)?;

                let (type_l, _) = self.get_ent_type(id_l)?;
                let (type_r, _) = self.get_ent_type(id_r)?;

                match (type_l, type_r) {
                    (Type::Unknown, Type::Unknown) => {
                        self.diagnostics.error(Diagnostic::UnknownEntType {
                            name_l: self.symbols[id_l].name.clone(),
                            name_r: self.symbols[id_r].name.clone(),
                            span: ent_alias.span,
                        });

                        return None;
                    }

                    (Type::Unknown, type_r) => {
                        if let SymbolKind::Ent(ty) = &mut self.symbols[id_l].kind {
                            *ty = type_r;
                        }
                    }
                    (type_l, Type::Unknown) => {
                        if let SymbolKind::Ent(ty) = &mut self.symbols[id_r].kind {
                            *ty = type_l;
                        }
                    }

                    (type_l, type_r) => {
                        if type_l != type_r {
                            self.diagnostics.error(Diagnostic::IncompatibleTypes {
                                left: type_l,
                                right: type_r,
                                op_span: ent_alias.span,
                            });
                        }

                        return None;
                    }
                }

                Some(NetItem::Alias(ent_alias))
            }

            NetItem::RelInst(mut rel_inst) => {
                let Ident::Symbol(rel_id) = rel_inst.rel else {
                    return None; // not reachable
                };

                let (input_types, return_type) = match &self.symbols[rel_id].kind {
                    SymbolKind::Rel_t {
                        input_types,
                        return_type,
                        ..
                    } => (input_types.clone(), return_type.clone()),

                    other => {
                        self.diagnostics.error(Diagnostic::UnexpectedIdent {
                            expected: vec![SymbolKind::Rel_t {
                                input_types: Vec::new(),
                                return_type: Type::Unknown,
                                
                            }],
                            found: other.clone(),
                            span: rel_inst.span,
                        });

                        return None;
                    }
                };

                if rel_inst.args.len() != input_types.len() {
                    self.diagnostics.error(Diagnostic::IncorrectNumberOfArgs {
                        expected_len: input_types.len(),
                        actual_len: rel_inst.args.len(),
                        rel_span: self.symbols[rel_id].span.clone(),
                    });

                    return None;
                }

                for (arg, expected_type) in rel_inst.args.iter().zip(input_types) {
                    let arg_id = self.get_ent_ref_symbol(arg)?;

                    let (actual_type, span) = self.get_ent_type(arg_id)?;

                    let Some(new_type) = self.compare_ent_types(actual_type, expected_type, &span)
                    else {
                        return None;
                    };

                    // if ent is first declared here, its type will be Unknown and it needs to be set based on the rel_t
                    if let SymbolKind::Ent(ty) = &mut self.symbols[arg_id].kind {
                        *ty = new_type;
                    }
                }

                let asignee_id = self.get_ent_ref_symbol(&rel_inst.asignee)?;
                
                let (asignee_type, span) = self.get_ent_type(asignee_id)?;

                let new_type = self.compare_ent_types(asignee_type, return_type, &span)?;

                rel_inst.delay = self.add_types_expr(rel_inst.delay)?;
                let delay_type = self.get_expr_type(&rel_inst.delay);

                self.verify_return_type(&Type::Int, &delay_type, &rel_inst.span)?;

                // if ent is first declared here, its type will be Unknown and it needs to be set based on the rel_t
                if let SymbolKind::Ent(ty) = &mut self.symbols[asignee_id].kind {
                    *ty = new_type;
                }

                Some(NetItem::RelInst(rel_inst))
            }

            NetItem::NetInst(mut net_inst) => {
                // We already verified symbolkind was net inst in resolving names
                let Ident::Symbol(net_id) = net_inst.net else {
                    return None; // not reachable
                };

                let (ports, params) = match &self.symbols[net_id].kind {
                    SymbolKind::Net { ports, params } => (ports.clone(), params.clone()),
                    _ => return None, // Do not need to check this condition as find_net_port in resolve_net already does.
                };

                for reassign in &net_inst.reassigns {
                    let (var_name, reassign_span) = match reassign.name {
                        Ident::Symbol(id) => (&self.symbols[id].name.clone(), &self.symbols[id].span.clone()),
                        _ => return None, // Unreachable
                    };

                    match params.get(var_name) {
                        Some(inst_var_id) => {
                            let var_type = match &self.symbols[*inst_var_id].kind {
                                SymbolKind::Variable(var_type) => var_type.clone(),
                                _ => unreachable!("Symbolkind should be Var"),
                            };

                            let reassign_expr_type = self.get_expr_type(&reassign.expr);
                            self.verify_return_type(&var_type, &reassign_expr_type, &reassign_span)?;
                        }

                        _ => {
                            self.diagnostics.error(Diagnostic::NonexistantNetVar {
                                name: var_name.to_string(),
                                span: reassign_span.clone(),
                            });

                            return None;
                        }
                    }
                }

                for connection in &mut net_inst.connections {
                    let owned_ent_ref = std::mem::replace(&mut connection.ent, EntRef::Error);
                    connection.ent = self.check_ent_ref_expr_type(owned_ent_ref, connection.span.clone())?;

                    let connection_ent_id = self.get_ent_ref_symbol(&connection.ent)?;

                    let (connection_port_name, connection_port_span) = match connection.port {
                        Ident::Symbol(id) => (&self.symbols[id].name, &self.symbols[id].span),
                        _ => return None, // Unreachable
                    };
                    match ports.get(connection_port_name) {
                        Some(inst_port) => {
                            let (inst_port_type, inst_port_span) =
                                self.get_ent_type(inst_port.symbol)?;

                            let (connection_ent_type, _connection_ent_span) =
                                self.get_ent_type(connection_ent_id)?;

                            // if an ent is first declared as a connection, we need to set its type here
                            if connection_ent_type == Type::Unknown {
                                if let SymbolKind::Ent(ty) =
                                    &mut self.symbols[connection_ent_id].kind
                                {
                                    *ty = inst_port_type;
                                }
                            } else if inst_port_type != connection_ent_type {
                                // If either are type error, return early to not report extra errors for the same problem
                                if inst_port_type == Type::Error
                                    || connection_ent_type == Type::Error
                                {
                                    return None;
                                }

                                self.diagnostics.error(Diagnostic::MismatchedEntType {
                                    expected: connection_ent_type,
                                    found: inst_port_type,
                                    span: inst_port_span,
                                });

                                return None;
                            }
                        }
                        _ => {
                            self.diagnostics.error(Diagnostic::NonexistantNetPort {
                                name: connection_port_name.to_string(),
                                span: connection_port_span.clone(),
                            });

                            return None;
                        }
                    }
                }

                Some(NetItem::NetInst(net_inst))
            }

            NetItem::Error => Some(NetItem::Error),
        }
    }

    fn verify_return_type(
        &mut self,
        return_type: &Type,
        expr_type: &Type,
        rel_span: &Span,
    ) -> Option<Type> {
        match (return_type, expr_type) {
            (Type::Impulse, Type::Impulse) => Some(Type::Impulse),
            (Type::Impulse, Type::Bool) => Some(Type::Impulse),

            (Type::Bool, Type::Impulse) => Some(Type::Bool), // Keep?
            (Type::Bool, Type::Bool) => Some(Type::Bool),

            (Type::Mod(val_l), Type::Mod(val_r)) if val_l == val_r => Some(Type::Mod(*val_l)),
            (Type::Mod(val), Type::Int) => Some(Type::Mod(*val)),

            (Type::Int, Type::Mod(_)) => Some(Type::Int),
            (Type::Int, Type::Int) => Some(Type::Int),
            (Type::Float, Type::Mod(_)) => Some(Type::Float),
            (Type::Float, Type::Int) => Some(Type::Float),
            (Type::Float, Type::Float) => Some(Type::Float),

            (Type::Complex, Type::Mod(_)) => Some(Type::Complex),
            (Type::Complex, Type::Int) => Some(Type::Complex),
            (Type::Complex, Type::Float) => Some(Type::Complex),
            (Type::Complex, Type::Complex) => Some(Type::Complex),

            (Type::Custom(ident_l), Type::Custom(ident_r)) => {
                let (parent_l, parent_r) = match (ident_l, ident_r) {
                    (Ident::Symbol(id_l), Ident::Symbol(id_r)) => (*id_l, *id_r),

                    _ => return None, // Unreachable after name resolution
                };

                if parent_l == parent_r {
                    Some(Type::Custom(Ident::Symbol(parent_l)))
                } else {
                    self.diagnostics.error(Diagnostic::IncompatibleReturnType {
                        return_type: return_type.clone(),
                        expr_type: expr_type.clone(),
                        rel_span: rel_span.clone(),
                    });

                    None
                }
            }

            _ => {
                self.diagnostics.error(Diagnostic::IncompatibleReturnType {
                    return_type: return_type.clone(),
                    expr_type: expr_type.clone(),
                    rel_span: rel_span.clone(),
                });

                None
            }
        }
    }

    fn check_ent_ref_expr_type(&mut self, ent_ref: EntRef, span: Span) -> Option<EntRef> {
        match ent_ref {
            EntRef::Whole(whole) => Some(EntRef::Whole(whole)),
            EntRef::Slice(mut slice) => {
                slice.start = self.add_types_expr(slice.start)?;
                slice.end = self.add_types_expr(slice.end)?;

                let start_type = self.get_expr_type(&slice.start);
                let end_type = self.get_expr_type(&slice.end);

                self.verify_return_type(&Type::Int, &start_type, &span)?;
                self.verify_return_type(&Type::Int, &end_type, &span)?;

                slice.name = Box::new(self.check_ent_ref_expr_type(*slice.name, span)?);

                Some(EntRef::Slice(slice))
            } 
            EntRef::Element(mut element) => {
                element.element = self.add_types_expr(element.element)?;

                let expr_type = self.get_expr_type(&element.element);

                self.verify_return_type(&Type::Int, &expr_type, &span)?;

                element.name = Box::new(self.check_ent_ref_expr_type(*element.name, span)?);

                Some(EntRef::Element(element))
            },
            _ => None,
        }
    }

    fn get_ent_ref_symbol(&self, ent_ref: &EntRef) -> Option<usize> {
        match ent_ref {
            EntRef::Whole(Ident::Symbol(id)) => Some(*id),
            EntRef::Slice(slice) => self.get_ent_ref_symbol(&slice.name),
            EntRef::Element(element) => self.get_ent_ref_symbol(&element.name),
            _ => None,
        }
    }

    fn get_ent_type(&self, id: SymbolId) -> Option<(Type, Span)> {
        match &self.symbols[id].kind {
            SymbolKind::Ent(ty) => Some((Self::extract_type_from_comp_type(ty), self.symbols[id].span.clone())),
            _ => None,
        }
    }

    fn extract_type_from_comp_type(ty: &CompType) -> Type {
        match ty {
            CompType::Prim(ty) => ty.clone(),
            CompType::Array(array) => Self::extract_type_from_comp_type(&array.element_type),
        }
    }

    fn compare_ent_types(
        &mut self,
        symbol_type: Type,
        object_type: Type,
        span: &Span,
    ) -> Option<Type> {
        if symbol_type == object_type {
            return Some(object_type);
        }

        match symbol_type {
            Type::Unknown => Some(object_type),

            _ => {
                // If either are type error, return early to not report extra errors for the same problem
                if symbol_type == Type::Error || object_type == Type::Error {
                    return None;
                }

                self.diagnostics.error(Diagnostic::MismatchedEntType {
                    expected: object_type,
                    found: symbol_type,
                    span: span.clone(),
                });

                None
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use super::*;
    use crate::compiler::error_handling::diagnostics::Diagnostics;
    use crate::compiler::objects::symbol::{NetPort, Symbol};
    use crate::compiler::sem_analyzer::scope::Scope;
    use crate::compiler::objects::types::CompType;

    #[test]
    fn check_let_1() {
        // let n = 1;
        let mut diagnostics = Diagnostics::new();
        let mut sem_analyzer = SemAnalyzer {
            ast: Program { seed: None, items: Vec::new() },
            symbols: vec![Symbol {
                name: "n".to_string(),
                kind: SymbolKind::Variable(Type::Unknown),
                span: Span { line: 0, col: 0 },
            }],
            scopes: vec![Scope {
                symbols: HashMap::from([("n".to_string(), 0)]),
            }],

            diagnostics: &mut diagnostics,
        };

        let _result = sem_analyzer.check_variable(Variable {
            name: Ident::Symbol(0),
            expr: Expr::Literal(Literal::Int(1)),
        });

        assert_eq!(
            sem_analyzer.symbols,
            vec![Symbol {
                name: "n".to_string(),
                kind: SymbolKind::Variable(Type::Int),
                span: Span { line: 0, col: 0 },
            },]
        );
    }

    #[test]
    fn check_rel_1() {
        // rel_t ADD : (a: Float) -> Float = a + 1;
        let mut diagnostics = Diagnostics::new();
        let mut sem_analyzer = SemAnalyzer {
            ast: Program { seed: None, items: Vec::new() },
            symbols: vec![
                Symbol {
                    name: "ADD".to_string(),
                    kind: SymbolKind::Rel_t {
                        input_types: Vec::new(),
                        return_type: Type::Unknown,
                        
                    },
                    span: Span { line: 0, col: 0 },
                },
                Symbol {
                    name: "a".to_string(),
                    kind: SymbolKind::Variable(Type::Unknown),
                    span: Span { line: 0, col: 5 },
                },
            ],
            scopes: vec![Scope {
                symbols: HashMap::from([("ADD".to_string(), 0), ("a".to_string(), 1)]),
            }],

            diagnostics: &mut diagnostics,
        };

        let result = sem_analyzer.check_rel(RelType {
            name: Ident::Symbol(0),
            params: vec![Param {
                name: Ident::Symbol(1),
                param_type: Type::Float,
            }],
            return_type: Type::Float,
            body: Expr::Binary(BinaryExpr {
                left: Box::new(Expr::Ident(Ident::Symbol(1))),
                right: Box::new(Expr::Literal(Literal::Int(1))),
                op: BinaryOp::Add,
                op_span: Span { line: 0, col: 10 },
                expr_type: Type::Unknown,
            }),
        });

        assert_eq!(
            result,
            Some(RelType {
                name: Ident::Symbol(0),
                params: vec![Param {
                    name: Ident::Symbol(1),
                    param_type: Type::Float,
                }],
                return_type: Type::Float,
                body: Expr::Binary(BinaryExpr {
                    left: Box::new(Expr::Ident(Ident::Symbol(1))),
                    right: Box::new(Expr::Literal(Literal::Int(1))),
                    op: BinaryOp::Add,
                    op_span: Span { line: 0, col: 10 },
                    expr_type: Type::Float,
                }),
            })
        );
        assert_eq!(
            sem_analyzer.symbols,
            vec![
                Symbol {
                    name: "ADD".to_string(),
                    kind: SymbolKind::Rel_t {
                        input_types: vec![Type::Float],
                        return_type: Type::Float,
                        
                    },
                    span: Span { line: 0, col: 0 },
                },
                Symbol {
                    name: "a".to_string(),
                    kind: SymbolKind::Variable(Type::Float),
                    span: Span { line: 0, col: 5 },
                },
            ]
        );
    }

    #[test]
    fn check_rel_2() {
        // rel_t EX : () -> PARENT = CHILD;
        let mut diagnostics = Diagnostics::new();
        let mut sem_analyzer = SemAnalyzer {
            ast: Program { seed: None, items: Vec::new() },
            symbols: vec![
                Symbol {
                    name: "PARENT".to_string(),
                    kind: SymbolKind::EntType,
                    span: Span { line: 0, col: 0 },
                },
                Symbol {
                    name: "CHILD".to_string(),
                    kind: SymbolKind::EntMember {
                        parent: 0,
                        mapping: 0,
                    },
                    span: Span { line: 0, col: 0 },
                },
                Symbol {
                    name: "EX".to_string(),
                    kind: SymbolKind::Rel_t {
                        input_types: Vec::new(),
                        return_type: Type::Unknown,
                        
                    },
                    span: Span { line: 0, col: 0 },
                },
            ],
            scopes: vec![Scope {
                symbols: HashMap::from([
                    ("PARENT".to_string(), 0),
                    ("CHILD".to_string(), 1),
                    ("EX".to_string(), 1),
                ]),
            }],

            diagnostics: &mut diagnostics,
        };

        let result = sem_analyzer.check_rel(RelType {
            name: Ident::Symbol(2),
            params: vec![],
            return_type: Type::Custom(Ident::Symbol(0)),
            body: Expr::Ident(Ident::Symbol(1)),
        });

        assert_eq!(
            result,
            Some(RelType {
                name: Ident::Symbol(2),
                params: vec![],
                return_type: Type::Custom(Ident::Symbol(0)),
                body: Expr::Ident(Ident::Symbol(1)),
            })
        );
        assert_eq!(
            sem_analyzer.symbols,
            vec![
                Symbol {
                    name: "PARENT".to_string(),
                    kind: SymbolKind::EntType,
                    span: Span { line: 0, col: 0 },
                },
                Symbol {
                    name: "CHILD".to_string(),
                    kind: SymbolKind::EntMember {
                        parent: 0,
                        mapping: 0,
                    },
                    span: Span { line: 0, col: 0 },
                },
                Symbol {
                    name: "EX".to_string(),
                    kind: SymbolKind::Rel_t {
                        input_types: Vec::new(),
                        return_type: Type::Custom(Ident::Symbol(0)),
                        
                    },
                    span: Span { line: 0, col: 0 },
                },
            ]
        );
    }

    #[test]
    fn check_rel_3() {
        // rel_t ADD : (a: Int) -> Int = a + 1.0; //  incompatible return type
        let mut diagnostics = Diagnostics::new();
        let mut sem_analyzer = SemAnalyzer {
            ast: Program { seed: None, items: Vec::new() },
            symbols: vec![
                Symbol {
                    name: "ADD".to_string(),
                    kind: SymbolKind::Rel_t {
                        input_types: Vec::new(),
                        return_type: Type::Unknown,
                        
                    },
                    span: Span { line: 0, col: 0 },
                },
                Symbol {
                    name: "a".to_string(),
                    kind: SymbolKind::Variable(Type::Unknown),
                    span: Span { line: 0, col: 5 },
                },
            ],
            scopes: vec![Scope {
                symbols: HashMap::from([("ADD".to_string(), 0), ("a".to_string(), 1)]),
            }],

            diagnostics: &mut diagnostics,
        };

        let result = sem_analyzer.check_rel(RelType {
            name: Ident::Symbol(0),
            params: vec![Param {
                name: Ident::Symbol(1),
                param_type: Type::Int,
            }],
            return_type: Type::Int,
            body: Expr::Binary(BinaryExpr {
                left: Box::new(Expr::Ident(Ident::Symbol(1))),
                right: Box::new(Expr::Literal(Literal::Float(1.0))),
                op: BinaryOp::Add,
                op_span: Span { line: 0, col: 10 },
                expr_type: Type::Unknown,
            }),
        });

        assert_eq!(
            result,
            Some(RelType {
                name: Ident::Symbol(0),
                params: vec![Param {
                    name: Ident::Symbol(1),
                    param_type: Type::Int,
                }],
                return_type: Type::Error,
                body: Expr::Binary(BinaryExpr {
                    left: Box::new(Expr::Ident(Ident::Symbol(1))),
                    right: Box::new(Expr::Literal(Literal::Float(1.0))),
                    op: BinaryOp::Add,
                    op_span: Span { line: 0, col: 10 },
                    expr_type: Type::Float,
                }),
            })
        );
        assert_eq!(
            sem_analyzer.symbols,
            vec![
                Symbol {
                    name: "ADD".to_string(),
                    kind: SymbolKind::Rel_t {
                        input_types: vec![Type::Int],
                        return_type: Type::Error,
                        
                    },
                    span: Span { line: 0, col: 0 },
                },
                Symbol {
                    name: "a".to_string(),
                    kind: SymbolKind::Variable(Type::Int),
                    span: Span { line: 0, col: 5 },
                },
            ]
        );

        assert_eq!(diagnostics.num_errors(), 1);
    }

    #[test]
    fn check_rel_4() {
        // rel_t ADD : (a: Bool) -> Float = a + 1; // incompatible types
        let mut diagnostics = Diagnostics::new();
        let mut sem_analyzer = SemAnalyzer {
            ast: Program { seed: None, items: Vec::new() },
            symbols: vec![
                Symbol {
                    name: "ADD".to_string(),
                    kind: SymbolKind::Rel_t {
                        input_types: Vec::new(),
                        return_type: Type::Unknown,
                        
                    },
                    span: Span { line: 0, col: 0 },
                },
                Symbol {
                    name: "a".to_string(),
                    kind: SymbolKind::Variable(Type::Unknown),
                    span: Span { line: 0, col: 5 },
                },
            ],
            scopes: vec![Scope {
                symbols: HashMap::from([("ADD".to_string(), 0), ("a".to_string(), 1)]),
            }],

            diagnostics: &mut diagnostics,
        };

        let result = sem_analyzer.check_rel(RelType {
            name: Ident::Symbol(0),
            params: vec![Param {
                name: Ident::Symbol(1),
                param_type: Type::Bool,
            }],
            return_type: Type::Float,
            body: Expr::Binary(BinaryExpr {
                left: Box::new(Expr::Ident(Ident::Symbol(1))),
                right: Box::new(Expr::Literal(Literal::Int(1))),
                op: BinaryOp::Add,
                op_span: Span { line: 0, col: 10 },
                expr_type: Type::Unknown,
            }),
        });

        assert_eq!(
            result,
            Some(RelType {
                name: Ident::Symbol(0),
                params: vec![Param {
                    name: Ident::Symbol(1),
                    param_type: Type::Bool,
                }],
                return_type: Type::Error,
                body: Expr::Error,
            })
        );
        assert_eq!(
            sem_analyzer.symbols,
            vec![
                Symbol {
                    name: "ADD".to_string(),
                    kind: SymbolKind::Rel_t {
                        input_types: vec![Type::Bool],
                        return_type: Type::Error,
                        
                    },
                    span: Span { line: 0, col: 0 },
                },
                Symbol {
                    name: "a".to_string(),
                    kind: SymbolKind::Variable(Type::Bool),
                    span: Span { line: 0, col: 5 },
                },
            ]
        );
    }

    #[test]
    fn check_net_1() {
        // net TEST {
        //     input a: Bool;
        //     init a: Bool = true;
        // }
        let mut diagnostics = Diagnostics::new();
        let mut sem_analyzer = SemAnalyzer {
            ast: Program { seed: None, items: Vec::new() },
            symbols: vec![
                Symbol {
                    name: "TEST".to_string(),
                    kind: SymbolKind::Net {
                        ports: HashMap::from([(
                            "a".to_string(),
                            NetPort {
                                symbol: 1,
                                input: true,
                            },
                        )]),
                        params: HashMap::new(),
                    },
                    span: Span { line: 0, col: 0 },
                },
                Symbol {
                    name: "a".to_string(),
                    kind: SymbolKind::Ent(CompType::Prim(Type::Unknown)),
                    span: Span { line: 0, col: 0 },
                },
            ],
            scopes: vec![],

            diagnostics: &mut diagnostics,
        };

        let result = sem_analyzer.check_net(Net {
            name: Ident::Symbol(0),
            items: vec![
                NetItem::Input(InputEnt {
                    param: EntParam {
                        name: Ident::Symbol(1),
                        param_type: CompType::Prim(Type::Bool),
                    },
                    span: Span { line: 0, col: 0 },
                }),
                NetItem::Init(EntInit {
                    param: EntParam {
                        name: Ident::Symbol(1),
                        param_type: CompType::Prim(Type::Bool),
                    },
                    val: Expr::Literal(Literal::Bool(true)),
                }),
            ],
        });

        assert_eq!(
            result,
            Some(Net {
                name: Ident::Symbol(0),
                items: vec![
                    NetItem::Input(InputEnt {
                        param: EntParam {
                            name: Ident::Symbol(1),
                            param_type: CompType::Prim(Type::Bool),
                        },
                        span: Span { line: 0, col: 0 },
                    }),
                    NetItem::Init(EntInit {
                        param: EntParam {
                            name: Ident::Symbol(1),
                            param_type: CompType::Prim(Type::Bool),
                        },
                        val: Expr::Literal(Literal::Bool(true)),
                    }),
                ],
            })
        );
        assert_eq!(
            sem_analyzer.symbols,
            vec![
                Symbol {
                    name: "TEST".to_string(),
                    kind: SymbolKind::Net {
                        ports: HashMap::from([(
                            "a".to_string(),
                            NetPort {
                                symbol: 1,
                                input: true,
                            }
                        ),]),
                        params: HashMap::new(),
                    },
                    span: Span { line: 0, col: 0 },
                },
                Symbol {
                    name: "a".to_string(),
                    kind: SymbolKind::Ent(CompType::Prim(Type::Bool)),
                    span: Span { line: 0, col: 0 },
                },
            ]
        );
        assert_eq!(diagnostics.num_errors(), 0);
    }

    #[test]
    fn check_net_2() {
        // net TEST {
        //     input a: Bool;
        //     init a: Bool = 1; // Incorrect type
        // }
        let mut diagnostics = Diagnostics::new();
        let mut sem_analyzer = SemAnalyzer {
            ast: Program { seed: None, items: Vec::new() },
            symbols: vec![
                Symbol {
                    name: "TEST".to_string(),
                    kind: SymbolKind::Net {
                        ports: HashMap::from([(
                            "a".to_string(),
                            NetPort {
                                symbol: 1,
                                input: true,
                            },
                        )]),
                        params: HashMap::new(),
                    },
                    span: Span { line: 0, col: 0 },
                },
                Symbol {
                    name: "a".to_string(),
                    kind: SymbolKind::Ent(CompType::Prim(Type::Unknown)),
                    span: Span { line: 0, col: 0 },
                },
            ],
            scopes: vec![],

            diagnostics: &mut diagnostics,
        };

        let result = sem_analyzer.check_net(Net {
            name: Ident::Symbol(0),
            items: vec![
                NetItem::Input(InputEnt {
                    param: EntParam {
                        name: Ident::Symbol(1),
                        param_type: CompType::Prim(Type::Bool),
                    },
                    span: Span { line: 0, col: 0 },
                }),
                NetItem::Init(EntInit {
                    param: EntParam {
                        name: Ident::Symbol(1),
                        param_type: CompType::Prim(Type::Bool),
                    },
                    val: Expr::Literal(Literal::Int(1)),
                }),
            ],
        });

        assert_eq!(
            result,
            Some(Net {
                name: Ident::Symbol(0),
                items: vec![
                    NetItem::Input(InputEnt {
                        param: EntParam {
                            name: Ident::Symbol(1),
                            param_type: CompType::Prim(Type::Bool),
                        },
                        span: Span { line: 0, col: 0 },
                    }),
                    NetItem::Error,
                ],
            })
        );
        assert_eq!(
            sem_analyzer.symbols,
            vec![
                Symbol {
                    name: "TEST".to_string(),
                    kind: SymbolKind::Net {
                        ports: HashMap::from([(
                            "a".to_string(),
                            NetPort {
                                symbol: 1,
                                input: true,
                            }
                        ),]),
                        params: HashMap::new(),
                    },
                    span: Span { line: 0, col: 0 },
                },
                Symbol {
                    name: "a".to_string(),
                    kind: SymbolKind::Ent(CompType::Prim(Type::Bool)),
                    span: Span { line: 0, col: 0 },
                },
            ]
        );
        assert_eq!(diagnostics.num_errors(), 1);
    }

    #[test]
    fn check_net_3() {
        // net TEST {
        //     input a: Bool;
        //     init a: Int = 1; // Different type
        // }
        let mut diagnostics = Diagnostics::new();
        let mut sem_analyzer = SemAnalyzer {
            ast: Program { seed: None, items: Vec::new() },
            symbols: vec![
                Symbol {
                    name: "TEST".to_string(),
                    kind: SymbolKind::Net {
                        ports: HashMap::from([(
                            "a".to_string(),
                            NetPort {
                                symbol: 1,
                                input: true,
                            },
                        )]),
                        params: HashMap::new(),
                    },
                    span: Span { line: 0, col: 0 },
                },
                Symbol {
                    name: "a".to_string(),
                    kind: SymbolKind::Ent(CompType::Prim(Type::Unknown)),
                    span: Span { line: 0, col: 0 },
                },
            ],
            scopes: vec![],

            diagnostics: &mut diagnostics,
        };

        let result = sem_analyzer.check_net(Net {
            name: Ident::Symbol(0),
            items: vec![
                NetItem::Input(InputEnt {
                    param: EntParam {
                        name: Ident::Symbol(1),
                        param_type: CompType::Prim(Type::Bool),
                    },
                    span: Span { line: 0, col: 0 },
                }),
                NetItem::Init(EntInit {
                    param: EntParam {
                        name: Ident::Symbol(1),
                        param_type: CompType::Prim(Type::Int),
                    },
                    val: Expr::Literal(Literal::Int(1)),
                }),
            ],
        });

        assert_eq!(
            result,
            Some(Net {
                name: Ident::Symbol(0),
                items: vec![
                    NetItem::Input(InputEnt {
                        param: EntParam {
                            name: Ident::Symbol(1),
                            param_type: CompType::Prim(Type::Bool),
                        },
                        span: Span { line: 0, col: 0 },
                    }),
                    NetItem::Error,
                ],
            })
        );
        assert_eq!(
            sem_analyzer.symbols,
            vec![
                Symbol {
                    name: "TEST".to_string(),
                    kind: SymbolKind::Net {
                        ports: HashMap::from([(
                            "a".to_string(),
                            NetPort {
                                symbol: 1,
                                input: true,
                            }
                        ),]),
                        params: HashMap::new(),
                    },
                    span: Span { line: 0, col: 0 },
                },
                Symbol {
                    name: "a".to_string(),
                    kind: SymbolKind::Ent(CompType::Prim(Type::Bool)),
                    span: Span { line: 0, col: 0 },
                },
            ]
        );
        assert_eq!(diagnostics.num_errors(), 1);
    }

    #[test]
    fn check_net_4() {
        // net TEST {
        //     input a: Float;
        //     input b: COIN;
        //     output c: Float;

        //     ADD(a, b) := c;
        // }
        let mut diagnostics = Diagnostics::new();
        let mut sem_analyzer = SemAnalyzer {
            ast: Program { seed: None, items: Vec::new() },
            symbols: vec![
                Symbol {
                    name: "COIN".to_string(),
                    kind: SymbolKind::EntType,
                    span: Span { line: 0, col: 0 },
                },
                Symbol {
                    name: "H".to_string(),
                    kind: SymbolKind::EntMember {
                        parent: 0,
                        mapping: 0,
                    },
                    span: Span { line: 0, col: 0 },
                },
                Symbol {
                    name: "T".to_string(),
                    kind: SymbolKind::EntMember {
                        parent: 0,
                        mapping: 1,
                    },
                    span: Span { line: 0, col: 0 },
                },
                Symbol {
                    name: "ADD".to_string(),
                    kind: SymbolKind::Rel_t {
                        input_types: vec![Type::Float, Type::Custom(Ident::Symbol(0))],
                        return_type: Type::Float,
                        
                    },
                    span: Span { line: 0, col: 0 },
                },
                Symbol {
                    name: "TEST".to_string(),
                    kind: SymbolKind::Net {
                        ports: HashMap::from([
                            (
                                "a".to_string(),
                                NetPort {
                                    symbol: 5,
                                    input: true,
                                },
                            ),
                            (
                                "b".to_string(),
                                NetPort {
                                    symbol: 6,
                                    input: true,
                                },
                            ),
                            (
                                "c".to_string(),
                                NetPort {
                                    symbol: 7,
                                    input: false,
                                },
                            ),
                        ]),
                        params: HashMap::new(),
                    },
                    span: Span { line: 0, col: 0 },
                },
                Symbol {
                    name: "a".to_string(),
                    kind: SymbolKind::Ent(CompType::Prim(Type::Unknown)),
                    span: Span { line: 0, col: 0 },
                },
                Symbol {
                    name: "b".to_string(),
                    kind: SymbolKind::Ent(CompType::Prim(Type::Unknown)),
                    span: Span { line: 0, col: 0 },
                },
                Symbol {
                    name: "c".to_string(),
                    kind: SymbolKind::Ent(CompType::Prim(Type::Unknown)),
                    span: Span { line: 0, col: 0 },
                },
            ],
            scopes: vec![],

            diagnostics: &mut diagnostics,
        };

        let result = sem_analyzer.check_net(Net {
            name: Ident::Symbol(4),
            items: vec![
                NetItem::Input(InputEnt {
                    param: EntParam {
                        name: Ident::Symbol(5),
                        param_type: CompType::Prim(Type::Float),
                    },
                    span: Span { line: 0, col: 0 },
                }),
                NetItem::Input(InputEnt {
                    param: EntParam {
                        name: Ident::Symbol(6),
                        param_type: CompType::Prim(Type::Custom(Ident::Symbol(0))),
                    },
                    span: Span { line: 0, col: 0 },
                }),
                NetItem::Input(InputEnt {
                    param: EntParam {
                        name: Ident::Symbol(7),
                        param_type: CompType::Prim(Type::Float),
                    },
                    span: Span { line: 0, col: 0 },
                }),
                NetItem::RelInst(RelInst {
                    asignee: EntRef::Whole(Ident::Symbol(7)),
                    rel: Ident::Symbol(3),
                    args: vec![EntRef::Whole(Ident::Symbol(5)), EntRef::Whole(Ident::Symbol(6))],
                    delay: Expr::Literal(Literal::Int(1)),
                    span: Span { line: 0, col: 0 },
                }),
            ],
        });

        assert_eq!(
            result,
            Some(Net {
                name: Ident::Symbol(4),
                items: vec![
                    NetItem::Input(InputEnt {
                        param: EntParam {
                            name: Ident::Symbol(5),
                            param_type: CompType::Prim(Type::Float),
                        },
                        span: Span { line: 0, col: 0 },
                    }),
                    NetItem::Input(InputEnt {
                        param: EntParam {
                            name: Ident::Symbol(6),
                            param_type: CompType::Prim(Type::Custom(Ident::Symbol(0))),
                        },
                        span: Span { line: 0, col: 0 },
                    }),
                    NetItem::Input(InputEnt {
                        param: EntParam {
                            name: Ident::Symbol(7),
                            param_type: CompType::Prim(Type::Float),
                        },
                        span: Span { line: 0, col: 0 },
                    }),
                    NetItem::RelInst(RelInst {
                        asignee: EntRef::Whole(Ident::Symbol(7)),
                        rel: Ident::Symbol(3),
                        args: vec![EntRef::Whole(Ident::Symbol(5)), EntRef::Whole(Ident::Symbol(6)),],
                        delay: Expr::Literal(Literal::Int(1)),
                        span: Span { line: 0, col: 0 },
                    }),
                ],
            })
        );
        assert_eq!(
            sem_analyzer.symbols,
            vec![
                Symbol {
                    name: "COIN".to_string(),
                    kind: SymbolKind::EntType,
                    span: Span { line: 0, col: 0 },
                },
                Symbol {
                    name: "H".to_string(),
                    kind: SymbolKind::EntMember {
                        parent: 0,
                        mapping: 0,
                    },
                    span: Span { line: 0, col: 0 },
                },
                Symbol {
                    name: "T".to_string(),
                    kind: SymbolKind::EntMember {
                        parent: 0,
                        mapping: 1,
                    },
                    span: Span { line: 0, col: 0 },
                },
                Symbol {
                    name: "ADD".to_string(),
                    kind: SymbolKind::Rel_t {
                        input_types: vec![Type::Float, Type::Custom(Ident::Symbol(0))],
                        return_type: Type::Float,
                        
                    },
                    span: Span { line: 0, col: 0 },
                },
                Symbol {
                    name: "TEST".to_string(),
                    kind: SymbolKind::Net {
                        ports: HashMap::from([
                            (
                                "a".to_string(),
                                NetPort {
                                    symbol: 5,
                                    input: true,
                                }
                            ),
                            (
                                "b".to_string(),
                                NetPort {
                                    symbol: 6,
                                    input: true,
                                }
                            ),
                            (
                                "c".to_string(),
                                NetPort {
                                    symbol: 7,
                                    input: false,
                                }
                            ),
                        ]),
                        params: HashMap::new(),
                    },
                    span: Span { line: 0, col: 0 },
                },
                Symbol {
                    name: "a".to_string(),
                    kind: SymbolKind::Ent(CompType::Prim(Type::Float)),
                    span: Span { line: 0, col: 0 },
                },
                Symbol {
                    name: "b".to_string(),
                    kind: SymbolKind::Ent(CompType::Prim(Type::Custom(Ident::Symbol(0)))),
                    span: Span { line: 0, col: 0 },
                },
                Symbol {
                    name: "c".to_string(),
                    kind: SymbolKind::Ent(CompType::Prim(Type::Float)),
                    span: Span { line: 0, col: 0 },
                },
            ]
        );
        assert_eq!(diagnostics.num_errors(), 0);
    }

    #[test]
    fn check_net_5() {
        // net TEST {
        //     input a: Float;
        //     input b: COIN;
        //     output c: Int; // Wrong type

        //     ADD(a, b) := c;
        // }
        let mut diagnostics = Diagnostics::new();
        let mut sem_analyzer = SemAnalyzer {
            ast: Program { seed: None, items: Vec::new() },
            symbols: vec![
                Symbol {
                    name: "COIN".to_string(),
                    kind: SymbolKind::EntType,
                    span: Span { line: 0, col: 0 },
                },
                Symbol {
                    name: "H".to_string(),
                    kind: SymbolKind::EntMember {
                        parent: 0,
                        mapping: 0,
                    },
                    span: Span { line: 0, col: 0 },
                },
                Symbol {
                    name: "T".to_string(),
                    kind: SymbolKind::EntMember {
                        parent: 0,
                        mapping: 1,
                    },
                    span: Span { line: 0, col: 0 },
                },
                Symbol {
                    name: "ADD".to_string(),
                    kind: SymbolKind::Rel_t {
                        input_types: vec![Type::Float, Type::Custom(Ident::Symbol(0))],
                        return_type: Type::Float,
                        
                    },
                    span: Span { line: 0, col: 0 },
                },
                Symbol {
                    name: "TEST".to_string(),
                    kind: SymbolKind::Net {
                        ports: HashMap::from([
                            (
                                "a".to_string(),
                                NetPort {
                                    symbol: 5,
                                    input: true,
                                },
                            ),
                            (
                                "b".to_string(),
                                NetPort {
                                    symbol: 6,
                                    input: true,
                                },
                            ),
                            (
                                "c".to_string(),
                                NetPort {
                                    symbol: 7,
                                    input: false,
                                },
                            ),
                        ]),
                        params: HashMap::new(),
                    },
                    span: Span { line: 0, col: 0 },
                },
                Symbol {
                    name: "a".to_string(),
                    kind: SymbolKind::Ent(CompType::Prim(Type::Unknown)),
                    span: Span { line: 0, col: 0 },
                },
                Symbol {
                    name: "b".to_string(),
                    kind: SymbolKind::Ent(CompType::Prim(Type::Unknown)),
                    span: Span { line: 0, col: 0 },
                },
                Symbol {
                    name: "c".to_string(),
                    kind: SymbolKind::Ent(CompType::Prim(Type::Unknown)),
                    span: Span { line: 0, col: 0 },
                },
            ],
            scopes: vec![],

            diagnostics: &mut diagnostics,
        };

        let result = sem_analyzer.check_net(Net {
            name: Ident::Symbol(4),
            items: vec![
                NetItem::Input(InputEnt {
                    param: EntParam {
                        name: Ident::Symbol(5),
                        param_type: CompType::Prim(Type::Float),
                    },
                    span: Span { line: 0, col: 0 },
                }),
                NetItem::Input(InputEnt {
                    param: EntParam {
                        name: Ident::Symbol(6),
                        param_type: CompType::Prim(Type::Custom(Ident::Symbol(0))),
                    },
                    span: Span { line: 0, col: 0 },
                }),
                NetItem::Input(InputEnt {
                    param: EntParam {
                        name: Ident::Symbol(7),
                        param_type: CompType::Prim(Type::Int),
                    },
                    span: Span { line: 0, col: 0 },
                }),
                NetItem::RelInst(RelInst {
                    asignee: EntRef::Whole(Ident::Symbol(7)),
                    rel: Ident::Symbol(3),
                    args: vec![EntRef::Whole(Ident::Symbol(5)), EntRef::Whole(Ident::Symbol(6))],
                    delay: Expr::Literal(Literal::Int(1)),
                    span: Span { line: 0, col: 0 },
                }),
            ],
        });

        diagnostics.debug_print();

        assert_eq!(
            result,
            Some(Net {
                name: Ident::Symbol(4),
                items: vec![
                    NetItem::Input(InputEnt {
                        param: EntParam {
                            name: Ident::Symbol(5),
                            param_type: CompType::Prim(Type::Float),
                        },
                        span: Span { line: 0, col: 0 },
                    }),
                    NetItem::Input(InputEnt {
                        param: EntParam {
                            name: Ident::Symbol(6),
                            param_type: CompType::Prim(Type::Custom(Ident::Symbol(0))),
                        },
                        span: Span { line: 0, col: 0 },
                    }),
                    NetItem::Input(InputEnt {
                        param: EntParam {
                            name: Ident::Symbol(7),
                            param_type: CompType::Prim(Type::Int),
                        },
                        span: Span { line: 0, col: 0 },
                    }),
                    NetItem::Error,
                ],
            })
        );
        assert_eq!(diagnostics.num_errors(), 1);
    }

    #[test]
    fn check_net_6() {
        // net TEST {
        //     input a: Float;
        //     input b: COIN;
        //     output c: Float;

        //     c := ADD(a); // Missing argument
        // }
        let mut diagnostics = Diagnostics::new();
        let mut sem_analyzer = SemAnalyzer {
            ast: Program { seed: None, items: Vec::new() },
            symbols: vec![
                Symbol {
                    name: "COIN".to_string(),
                    kind: SymbolKind::EntType,
                    span: Span { line: 0, col: 0 },
                },
                Symbol {
                    name: "H".to_string(),
                    kind: SymbolKind::EntMember {
                        parent: 0,
                        mapping: 0,
                    },
                    span: Span { line: 0, col: 0 },
                },
                Symbol {
                    name: "T".to_string(),
                    kind: SymbolKind::EntMember {
                        parent: 0,
                        mapping: 1,
                    },
                    span: Span { line: 0, col: 0 },
                },
                Symbol {
                    name: "ADD".to_string(),
                    kind: SymbolKind::Rel_t {
                        input_types: vec![Type::Float, Type::Custom(Ident::Symbol(0))],
                        return_type: Type::Float,
                        
                    },
                    span: Span { line: 0, col: 0 },
                },
                Symbol {
                    name: "TEST".to_string(),
                    kind: SymbolKind::Net {
                        ports: HashMap::from([
                            (
                                "a".to_string(),
                                NetPort {
                                    symbol: 5,
                                    input: true,
                                },
                            ),
                            (
                                "b".to_string(),
                                NetPort {
                                    symbol: 6,
                                    input: true,
                                },
                            ),
                            (
                                "c".to_string(),
                                NetPort {
                                    symbol: 7,
                                    input: false,
                                },
                            ),
                        ]),
                        params: HashMap::new(),
                    },
                    span: Span { line: 0, col: 0 },
                },
                Symbol {
                    name: "a".to_string(),
                    kind: SymbolKind::Ent(CompType::Prim(Type::Unknown)),
                    span: Span { line: 0, col: 0 },
                },
                Symbol {
                    name: "b".to_string(),
                    kind: SymbolKind::Ent(CompType::Prim(Type::Unknown)),
                    span: Span { line: 0, col: 0 },
                },
                Symbol {
                    name: "c".to_string(),
                    kind: SymbolKind::Ent(CompType::Prim(Type::Unknown)),
                    span: Span { line: 0, col: 0 },
                },
            ],
            scopes: vec![],

            diagnostics: &mut diagnostics,
        };

        let result = sem_analyzer.check_net(Net {
            name: Ident::Symbol(4),
            items: vec![
                NetItem::Input(InputEnt {
                    param: EntParam {
                        name: Ident::Symbol(5),
                        param_type: CompType::Prim(Type::Float),
                    },
                    span: Span { line: 0, col: 0 },
                }),
                NetItem::Input(InputEnt {
                    param: EntParam {
                        name: Ident::Symbol(6),
                        param_type: CompType::Prim(Type::Custom(Ident::Symbol(0))),
                    },
                    span: Span { line: 0, col: 0 },
                }),
                NetItem::Input(InputEnt {
                    param: EntParam {
                        name: Ident::Symbol(7),
                        param_type: CompType::Prim(Type::Float),
                    },
                    span: Span { line: 0, col: 0 },
                }),
                NetItem::RelInst(RelInst {
                    asignee: EntRef::Whole(Ident::Symbol(7)),
                    rel: Ident::Symbol(3),
                    args: vec![EntRef::Whole(Ident::Symbol(5))],
                    delay: Expr::Literal(Literal::Int(1)),
                    span: Span { line: 0, col: 0 },
                }),
            ],
        });

        assert_eq!(
            result,
            Some(Net {
                name: Ident::Symbol(4),
                items: vec![
                    NetItem::Input(InputEnt {
                        param: EntParam {
                            name: Ident::Symbol(5),
                            param_type: CompType::Prim(Type::Float),
                        },
                        span: Span { line: 0, col: 0 },
                    }),
                    NetItem::Input(InputEnt {
                        param: EntParam {
                            name: Ident::Symbol(6),
                            param_type: CompType::Prim(Type::Custom(Ident::Symbol(0))),
                        },
                        span: Span { line: 0, col: 0 },
                    }),
                    NetItem::Input(InputEnt {
                        param: EntParam {
                            name: Ident::Symbol(7),
                            param_type: CompType::Prim(Type::Float),
                        },
                        span: Span { line: 0, col: 0 },
                    }),
                    NetItem::Error,
                ],
            })
        );
        assert_eq!(diagnostics.num_errors(), 1);
    }

    #[test]
    fn check_net_7() {
        // net TEST {
        //     input a: Float;
        //     input b: Bool;
        //     output c: Float;

        //     c := ADD(a, b); // Wrong type for b
        // }
        let mut diagnostics = Diagnostics::new();
        let mut sem_analyzer = SemAnalyzer {
            ast: Program { seed: None, items: Vec::new() },
            symbols: vec![
                Symbol {
                    name: "COIN".to_string(),
                    kind: SymbolKind::EntType,
                    span: Span { line: 0, col: 0 },
                },
                Symbol {
                    name: "H".to_string(),
                    kind: SymbolKind::EntMember {
                        parent: 0,
                        mapping: 0,
                    },
                    span: Span { line: 0, col: 0 },
                },
                Symbol {
                    name: "T".to_string(),
                    kind: SymbolKind::EntMember {
                        parent: 0,
                        mapping: 1,
                    },
                    span: Span { line: 0, col: 0 },
                },
                Symbol {
                    name: "ADD".to_string(),
                    kind: SymbolKind::Rel_t {
                        input_types: vec![Type::Float, Type::Custom(Ident::Symbol(0))],
                        return_type: Type::Float,
                        
                    },
                    span: Span { line: 0, col: 0 },
                },
                Symbol {
                    name: "TEST".to_string(),
                    kind: SymbolKind::Net {
                        ports: HashMap::from([
                            (
                                "a".to_string(),
                                NetPort {
                                    symbol: 5,
                                    input: true,
                                },
                            ),
                            (
                                "b".to_string(),
                                NetPort {
                                    symbol: 6,
                                    input: true,
                                },
                            ),
                            (
                                "c".to_string(),
                                NetPort {
                                    symbol: 7,
                                    input: false,
                                },
                            ),
                        ]),
                        params: HashMap::new(),
                    },
                    span: Span { line: 0, col: 0 },
                },
                Symbol {
                    name: "a".to_string(),
                    kind: SymbolKind::Ent(CompType::Prim(Type::Unknown)),
                    span: Span { line: 0, col: 0 },
                },
                Symbol {
                    name: "b".to_string(),
                    kind: SymbolKind::Ent(CompType::Prim(Type::Unknown)),
                    span: Span { line: 0, col: 0 },
                },
                Symbol {
                    name: "c".to_string(),
                    kind: SymbolKind::Ent(CompType::Prim(Type::Unknown)),
                    span: Span { line: 0, col: 0 },
                },
            ],
            scopes: vec![],

            diagnostics: &mut diagnostics,
        };

        let result = sem_analyzer.check_net(Net {
            name: Ident::Symbol(4),
            items: vec![
                NetItem::Input(InputEnt {
                    param: EntParam {
                        name: Ident::Symbol(5),
                        param_type: CompType::Prim(Type::Float),
                    },
                    span: Span { line: 0, col: 0 },
                }),
                NetItem::Input(InputEnt {
                    param: EntParam {
                        name: Ident::Symbol(6),
                        param_type: CompType::Prim(Type::Bool),
                    },
                    span: Span { line: 0, col: 0 },
                }),
                NetItem::Output(OutputEnt {
                    param: EntParam {
                        name: Ident::Symbol(7),
                        param_type: CompType::Prim(Type::Float),
                    },
                }),
                NetItem::RelInst(RelInst {
                    asignee: EntRef::Whole(Ident::Symbol(7)),
                    rel: Ident::Symbol(3),
                    args: vec![EntRef::Whole(Ident::Symbol(5)), EntRef::Whole(Ident::Symbol(6))],
                    delay: Expr::Literal(Literal::Int(1)),
                    span: Span { line: 0, col: 0 },
                }),
            ],
        });

        assert_eq!(
            result,
            Some(Net {
                name: Ident::Symbol(4),
                items: vec![
                    NetItem::Input(InputEnt {
                        param: EntParam {
                            name: Ident::Symbol(5),
                            param_type: CompType::Prim(Type::Float),
                        },
                        span: Span { line: 0, col: 0 },
                    }),
                    NetItem::Input(InputEnt {
                        param: EntParam {
                            name: Ident::Symbol(6),
                            param_type: CompType::Prim(Type::Bool),
                        },
                        span: Span { line: 0, col: 0 },
                    }),
                    NetItem::Output(OutputEnt {
                        param: EntParam {
                            name: Ident::Symbol(7),
                            param_type: CompType::Prim(Type::Float),
                        },
                    }),
                    NetItem::Error,
                ],
            })
        );
        assert_eq!(diagnostics.num_errors(), 1);
    }

    #[test]
    fn check_net_8() {
        // net TEST {
        //     input a: Float;
        //     input b: COIN;
        //     output c: Float;

        //     ADD {
        //         A := a,
        //         B := b,
        //         C := c,
        //     };
        // }
        let mut diagnostics = Diagnostics::new();
        let mut sem_analyzer = SemAnalyzer {
            ast: Program { seed: None, items: Vec::new() },
            symbols: vec![
                Symbol {
                    name: "COIN".to_string(),
                    kind: SymbolKind::EntType,
                    span: Span { line: 0, col: 0 },
                },
                Symbol {
                    name: "H".to_string(),
                    kind: SymbolKind::EntMember {
                        parent: 0,
                        mapping: 0,
                    },
                    span: Span { line: 0, col: 0 },
                },
                Symbol {
                    name: "T".to_string(),
                    kind: SymbolKind::EntMember {
                        parent: 0,
                        mapping: 1,
                    },
                    span: Span { line: 0, col: 0 },
                },
                Symbol {
                    name: "ADD".to_string(),
                    kind: SymbolKind::Net {
                        ports: HashMap::from([
                            (
                                "A".to_string(),
                                NetPort {
                                    symbol: 4,
                                    input: true,
                                },
                            ),
                            (
                                "B".to_string(),
                                NetPort {
                                    symbol: 5,
                                    input: true,
                                },
                            ),
                            (
                                "C".to_string(),
                                NetPort {
                                    symbol: 6,
                                    input: false,
                                },
                            ),
                        ]),
                        params: HashMap::new(),
                    },
                    span: Span { line: 0, col: 0 },
                },
                Symbol {
                    name: "A".to_string(),
                    kind: SymbolKind::Ent(CompType::Prim(Type::Float)),
                    span: Span { line: 0, col: 0 },
                },
                Symbol {
                    name: "B".to_string(),
                    kind: SymbolKind::Ent(CompType::Prim(Type::Custom(Ident::Symbol(0)))),
                    span: Span { line: 0, col: 0 },
                },
                Symbol {
                    name: "C".to_string(),
                    kind: SymbolKind::Ent(CompType::Prim(Type::Float)),
                    span: Span { line: 0, col: 0 },
                },
                Symbol {
                    name: "TEST".to_string(),
                    kind: SymbolKind::Net {
                        ports: HashMap::from([
                            (
                                "a".to_string(),
                                NetPort {
                                    symbol: 8,
                                    input: true,
                                },
                            ),
                            (
                                "b".to_string(),
                                NetPort {
                                    symbol: 6,
                                    input: true,
                                },
                            ),
                            (
                                "c".to_string(),
                                NetPort {
                                    symbol: 10,
                                    input: false,
                                },
                            ),
                        ]),
                        params: HashMap::new(),
                    },
                    span: Span { line: 0, col: 0 },
                },
                Symbol {
                    name: "a".to_string(),
                    kind: SymbolKind::Ent(CompType::Prim(Type::Unknown)),
                    span: Span { line: 0, col: 0 },
                },
                Symbol {
                    name: "b".to_string(),
                    kind: SymbolKind::Ent(CompType::Prim(Type::Unknown)),
                    span: Span { line: 0, col: 0 },
                },
                Symbol {
                    name: "c".to_string(),
                    kind: SymbolKind::Ent(CompType::Prim(Type::Unknown)),
                    span: Span { line: 0, col: 0 },
                },
            ],
            scopes: vec![],

            diagnostics: &mut diagnostics,
        };

        let result = sem_analyzer.check_net(Net {
            name: Ident::Symbol(4),
            items: vec![
                NetItem::Input(InputEnt {
                    param: EntParam {
                        name: Ident::Symbol(8),
                        param_type: CompType::Prim(Type::Float),
                    },
                    span: Span { line: 0, col: 0 },
                }),
                NetItem::Input(InputEnt {
                    param: EntParam {
                        name: Ident::Symbol(9),
                        param_type: CompType::Prim(Type::Custom(Ident::Symbol(0))),
                    },
                    span: Span { line: 0, col: 0 },
                }),
                NetItem::Input(InputEnt {
                    param: EntParam {
                        name: Ident::Symbol(10),
                        param_type: CompType::Prim(Type::Float),
                    },
                    span: Span { line: 0, col: 0 },
                }),
                NetItem::NetInst(NetInst {
                    net: Ident::Symbol(3),
                    reassigns: vec![],
                    connections: vec![
                        Connection {
                            port: Ident::Symbol(4),
                            ent: EntRef::Whole(Ident::Symbol(8)),
                            span: Span { line: 0, col: 0 },
                        },
                        Connection {
                            port: Ident::Symbol(5),
                            ent: EntRef::Whole(Ident::Symbol(9)),
                            span: Span { line: 0, col: 0 },
                        },
                        Connection {
                            port: Ident::Symbol(6),
                            ent: EntRef::Whole(Ident::Symbol(10)),
                            span: Span { line: 0, col: 0 },
                        },
                    ],
                    span: Span{line: 0, col: 0},
                }),
            ],
        });

        assert_eq!(
            result,
            Some(Net {
                name: Ident::Symbol(4),
                items: vec![
                    NetItem::Input(InputEnt {
                        param: EntParam {
                            name: Ident::Symbol(8),
                            param_type: CompType::Prim(Type::Float),
                        },
                        span: Span { line: 0, col: 0 },
                    }),
                    NetItem::Input(InputEnt {
                        param: EntParam {
                            name: Ident::Symbol(9),
                            param_type: CompType::Prim(Type::Custom(Ident::Symbol(0))),
                        },
                        span: Span { line: 0, col: 0 },
                    }),
                    NetItem::Input(InputEnt {
                        param: EntParam {
                            name: Ident::Symbol(10),
                            param_type: CompType::Prim(Type::Float),
                        },
                        span: Span { line: 0, col: 0 },
                    }),
                    NetItem::NetInst(NetInst {
                        net: Ident::Symbol(3),
                        reassigns: vec![],
                        connections: vec![
                            Connection {
                                port: Ident::Symbol(4),
                                ent: EntRef::Whole(Ident::Symbol(8)),
                                span: Span { line: 0, col: 0 },
                            },
                            Connection {
                                port: Ident::Symbol(5),
                                ent: EntRef::Whole(Ident::Symbol(9)),
                                span: Span { line: 0, col: 0 },
                            },
                            Connection {
                                port: Ident::Symbol(6),
                                ent: EntRef::Whole(Ident::Symbol(10)),
                                span: Span { line: 0, col: 0 },
                            },
                        ],
                        span: Span{line: 0, col: 0},
                    }),
                ],
            })
        );
        assert_eq!(
            sem_analyzer.symbols,
            vec![
                Symbol {
                    name: "COIN".to_string(),
                    kind: SymbolKind::EntType,
                    span: Span { line: 0, col: 0 },
                },
                Symbol {
                    name: "H".to_string(),
                    kind: SymbolKind::EntMember {
                        parent: 0,
                        mapping: 0,
                    },
                    span: Span { line: 0, col: 0 },
                },
                Symbol {
                    name: "T".to_string(),
                    kind: SymbolKind::EntMember {
                        parent: 0,
                        mapping: 1,
                    },
                    span: Span { line: 0, col: 0 },
                },
                Symbol {
                    name: "ADD".to_string(),
                    kind: SymbolKind::Net {
                        ports: HashMap::from([
                            (
                                "A".to_string(),
                                NetPort {
                                    symbol: 4,
                                    input: true,
                                }
                            ),
                            (
                                "B".to_string(),
                                NetPort {
                                    symbol: 5,
                                    input: true,
                                }
                            ),
                            (
                                "C".to_string(),
                                NetPort {
                                    symbol: 6,
                                    input: false,
                                }
                            ),
                        ]),
                        params: HashMap::new(),
                    },
                    span: Span { line: 0, col: 0 },
                },
                Symbol {
                    name: "A".to_string(),
                    kind: SymbolKind::Ent(CompType::Prim(Type::Float)),
                    span: Span { line: 0, col: 0 },
                },
                Symbol {
                    name: "B".to_string(),
                    kind: SymbolKind::Ent(CompType::Prim(Type::Custom(Ident::Symbol(0)))),
                    span: Span { line: 0, col: 0 },
                },
                Symbol {
                    name: "C".to_string(),
                    kind: SymbolKind::Ent(CompType::Prim(Type::Float)),
                    span: Span { line: 0, col: 0 },
                },
                Symbol {
                    name: "TEST".to_string(),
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
                                "b".to_string(),
                                NetPort {
                                    symbol: 6,
                                    input: true,
                                }
                            ),
                            (
                                "c".to_string(),
                                NetPort {
                                    symbol: 10,
                                    input: false,
                                }
                            ),
                        ]),
                        params: HashMap::new(),
                    },
                    span: Span { line: 0, col: 0 },
                },
                Symbol {
                    name: "a".to_string(),
                    kind: SymbolKind::Ent(CompType::Prim(Type::Float)),
                    span: Span { line: 0, col: 0 },
                },
                Symbol {
                    name: "b".to_string(),
                    kind: SymbolKind::Ent(CompType::Prim(Type::Custom(Ident::Symbol(0)))),
                    span: Span { line: 0, col: 0 },
                },
                Symbol {
                    name: "c".to_string(),
                    kind: SymbolKind::Ent(CompType::Prim(Type::Float)),
                    span: Span { line: 0, col: 0 },
                },
            ]
        );
        assert_eq!(diagnostics.num_errors(), 0);
    }

    #[test]
    fn check_net_9() {
        // net TEST {
        //     input a: Float;
        //     input b: COIN;
        //     output c: Int; // c is wrong type

        //     ADD {
        //         A := a,
        //         B := b,
        //         C := c,
        //     };
        // }
        let mut diagnostics = Diagnostics::new();
        let mut sem_analyzer = SemAnalyzer {
            ast: Program { seed: None, items: Vec::new() },
            symbols: vec![
                Symbol {
                    name: "COIN".to_string(),
                    kind: SymbolKind::EntType,
                    span: Span { line: 0, col: 0 },
                },
                Symbol {
                    name: "H".to_string(),
                    kind: SymbolKind::EntMember {
                        parent: 0,
                        mapping: 0,
                    },
                    span: Span { line: 0, col: 0 },
                },
                Symbol {
                    name: "T".to_string(),
                    kind: SymbolKind::EntMember {
                        parent: 0,
                        mapping: 1,
                    },
                    span: Span { line: 0, col: 0 },
                },
                Symbol {
                    name: "ADD".to_string(),
                    kind: SymbolKind::Net {
                        ports: HashMap::from([
                            (
                                "A".to_string(),
                                NetPort {
                                    symbol: 4,
                                    input: true,
                                },
                            ),
                            (
                                "B".to_string(),
                                NetPort {
                                    symbol: 5,
                                    input: true,
                                },
                            ),
                            (
                                "C".to_string(),
                                NetPort {
                                    symbol: 6,
                                    input: false,
                                },
                            ),
                        ]),
                        params: HashMap::new(),
                    },
                    span: Span { line: 0, col: 0 },
                },
                Symbol {
                    name: "A".to_string(),
                    kind: SymbolKind::Ent(CompType::Prim(Type::Float)),
                    span: Span { line: 0, col: 0 },
                },
                Symbol {
                    name: "B".to_string(),
                    kind: SymbolKind::Ent(CompType::Prim(Type::Custom(Ident::Symbol(0)))),
                    span: Span { line: 0, col: 0 },
                },
                Symbol {
                    name: "C".to_string(),
                    kind: SymbolKind::Ent(CompType::Prim(Type::Float)),
                    span: Span { line: 0, col: 0 },
                },
                Symbol {
                    name: "TEST".to_string(),
                    kind: SymbolKind::Net {
                        ports: HashMap::from([
                            (
                                "a".to_string(),
                                NetPort {
                                    symbol: 8,
                                    input: true,
                                },
                            ),
                            (
                                "b".to_string(),
                                NetPort {
                                    symbol: 6,
                                    input: true,
                                },
                            ),
                            (
                                "c".to_string(),
                                NetPort {
                                    symbol: 10,
                                    input: false,
                                },
                            ),
                        ]),
                        params: HashMap::new(),
                    },
                    span: Span { line: 0, col: 0 },
                },
                Symbol {
                    name: "a".to_string(),
                    kind: SymbolKind::Ent(CompType::Prim(Type::Unknown)),
                    span: Span { line: 0, col: 0 },
                },
                Symbol {
                    name: "b".to_string(),
                    kind: SymbolKind::Ent(CompType::Prim(Type::Unknown)),
                    span: Span { line: 0, col: 0 },
                },
                Symbol {
                    name: "c".to_string(),
                    kind: SymbolKind::Ent(CompType::Prim(Type::Unknown)),
                    span: Span { line: 0, col: 0 },
                },
            ],
            scopes: vec![],

            diagnostics: &mut diagnostics,
        };

        let result = sem_analyzer.check_net(Net {
            name: Ident::Symbol(4),
            items: vec![
                NetItem::Input(InputEnt {
                    param: EntParam {
                        name: Ident::Symbol(8),
                        param_type: CompType::Prim(Type::Float),
                    },
                    span: Span { line: 0, col: 0 },
                }),
                NetItem::Input(InputEnt {
                    param: EntParam {
                        name: Ident::Symbol(9),
                        param_type: CompType::Prim(Type::Custom(Ident::Symbol(0))),
                    },
                    span: Span { line: 0, col: 0 },
                }),
                NetItem::Input(InputEnt {
                    param: EntParam {
                        name: Ident::Symbol(10),
                        param_type: CompType::Prim(Type::Int),
                    },
                    span: Span { line: 0, col: 0 },
                }),
                NetItem::NetInst(NetInst {
                    net: Ident::Symbol(3),
                    reassigns: vec![],
                    connections: vec![
                        Connection {
                            port: Ident::Symbol(4),
                            ent: EntRef::Whole(Ident::Symbol(8)),
                            span: Span { line: 0, col: 0 },
                        },
                        Connection {
                            port: Ident::Symbol(5),
                            ent: EntRef::Whole(Ident::Symbol(9)),
                            span: Span { line: 0, col: 0 },
                        },
                        Connection {
                            port: Ident::Symbol(6),
                            ent: EntRef::Whole(Ident::Symbol(10)),
                            span: Span { line: 0, col: 0 },
                        },
                    ],
                    span: Span{line: 0, col: 0},
                }),
            ],
        });

        assert_eq!(
            result,
            Some(Net {
                name: Ident::Symbol(4),
                items: vec![
                    NetItem::Input(InputEnt {
                        param: EntParam {
                            name: Ident::Symbol(8),
                            param_type: CompType::Prim(Type::Float),
                        },
                        span: Span { line: 0, col: 0 },
                    }),
                    NetItem::Input(InputEnt {
                        param: EntParam {
                            name: Ident::Symbol(9),
                            param_type: CompType::Prim(Type::Custom(Ident::Symbol(0))),
                        },
                        span: Span { line: 0, col: 0 },
                    }),
                    NetItem::Input(InputEnt {
                        param: EntParam {
                            name: Ident::Symbol(10),
                            param_type: CompType::Prim(Type::Int),
                        },
                        span: Span { line: 0, col: 0 },
                    }),
                    NetItem::Error,
                ],
            })
        );
        assert_eq!(diagnostics.num_errors(), 1);
    }

    #[test]
    fn check_net_10() {
        // net TEST {
        //     input a: Float;
        //     init a: Float = -1;
        // }
        let mut diagnostics = Diagnostics::new();
        let mut sem_analyzer = SemAnalyzer {
            ast: Program { seed: None, items: Vec::new() },
            symbols: vec![
                Symbol {
                    name: "TEST".to_string(),
                    kind: SymbolKind::Net {
                        ports: HashMap::from([(
                            "a".to_string(),
                            NetPort {
                                symbol: 1,
                                input: true,
                            },
                        )]),
                        params: HashMap::new(),
                    },
                    span: Span { line: 0, col: 0 },
                },
                Symbol {
                    name: "a".to_string(),
                    kind: SymbolKind::Ent(CompType::Prim(Type::Unknown)),
                    span: Span { line: 0, col: 0 },
                },
            ],
            scopes: vec![],

            diagnostics: &mut diagnostics,
        };

        let result = sem_analyzer.check_net(Net {
            name: Ident::Symbol(0),
            items: vec![
                NetItem::Input(InputEnt {
                    param: EntParam {
                        name: Ident::Symbol(1),
                        param_type: CompType::Prim(Type::Float),
                    },
                    span: Span { line: 0, col: 0 },
                }),
                NetItem::Init(EntInit {
                    param: EntParam {
                        name: Ident::Symbol(1),
                        param_type: CompType::Prim(Type::Float),
                    },
                    val: Expr::Unary(UnaryExpr {
                        expr: Box::new(Expr::Literal(Literal::Int(1))),
                        op: UnaryOp::Neg,
                        op_span: Span {line: 0, col: 0},
                        expr_type: Type::Unknown,
                    }),
                }),
            ],
        });

        assert_eq!(
            result,
            Some(Net {
                name: Ident::Symbol(0),
                items: vec![
                    NetItem::Input(InputEnt {
                        param: EntParam {
                            name: Ident::Symbol(1),
                            param_type: CompType::Prim(Type::Float),
                        },
                        span: Span { line: 0, col: 0 },
                    }),
                    NetItem::Init(EntInit {
                        param: EntParam {
                            name: Ident::Symbol(1),
                            param_type: CompType::Prim(Type::Float),
                        },
                        val: Expr::Unary(UnaryExpr {
                            expr: Box::new(Expr::Literal(Literal::Int(1))),
                            op: UnaryOp::Neg,
                            op_span: Span {line: 0, col: 0},
                            expr_type: Type::Int,
                        }),
                    }),
                ],
            })
        );
        assert_eq!(
            sem_analyzer.symbols,
            vec![
                Symbol {
                    name: "TEST".to_string(),
                    kind: SymbolKind::Net {
                        ports: HashMap::from([(
                            "a".to_string(),
                            NetPort {
                                symbol: 1,
                                input: true,
                            }
                        ),]),
                        params: HashMap::new(),
                    },
                    span: Span { line: 0, col: 0 },
                },
                Symbol {
                    name: "a".to_string(),
                    kind: SymbolKind::Ent(CompType::Prim(Type::Float)),
                    span: Span { line: 0, col: 0 },
                },
            ]
        );
        
        assert_eq!(diagnostics.num_errors(), 0);
    }

    #[test]
    fn check_net_11() {
        // net TEST {
        //     input a: Float;
        //     input b: COIN;
        //     output c: Float;

        //     ADD(a, b) := c @ 1 + 2.0; // float type delay
        // }
        let mut diagnostics = Diagnostics::new();
        let mut sem_analyzer = SemAnalyzer {
            ast: Program { seed: None, items: Vec::new() },
            symbols: vec![
                Symbol {
                    name: "COIN".to_string(),
                    kind: SymbolKind::EntType,
                    span: Span { line: 0, col: 0 },
                },
                Symbol {
                    name: "H".to_string(),
                    kind: SymbolKind::EntMember {
                        parent: 0,
                        mapping: 0,
                    },
                    span: Span { line: 0, col: 0 },
                },
                Symbol {
                    name: "T".to_string(),
                    kind: SymbolKind::EntMember {
                        parent: 0,
                        mapping: 1,
                    },
                    span: Span { line: 0, col: 0 },
                },
                Symbol {
                    name: "ADD".to_string(),
                    kind: SymbolKind::Rel_t {
                        input_types: vec![Type::Float, Type::Custom(Ident::Symbol(0))],
                        return_type: Type::Float,
                        
                    },
                    span: Span { line: 0, col: 0 },
                },
                Symbol {
                    name: "TEST".to_string(),
                    kind: SymbolKind::Net {
                        ports: HashMap::from([
                            (
                                "a".to_string(),
                                NetPort {
                                    symbol: 5,
                                    input: true,
                                },
                            ),
                            (
                                "b".to_string(),
                                NetPort {
                                    symbol: 6,
                                    input: true,
                                },
                            ),
                            (
                                "c".to_string(),
                                NetPort {
                                    symbol: 7,
                                    input: false,
                                },
                            ),
                        ]),
                        params: HashMap::new(),
                    },
                    span: Span { line: 0, col: 0 },
                },
                Symbol {
                    name: "a".to_string(),
                    kind: SymbolKind::Ent(CompType::Prim(Type::Unknown)),
                    span: Span { line: 0, col: 0 },
                },
                Symbol {
                    name: "b".to_string(),
                    kind: SymbolKind::Ent(CompType::Prim(Type::Unknown)),
                    span: Span { line: 0, col: 0 },
                },
                Symbol {
                    name: "c".to_string(),
                    kind: SymbolKind::Ent(CompType::Prim(Type::Unknown)),
                    span: Span { line: 0, col: 0 },
                },
            ],
            scopes: vec![],

            diagnostics: &mut diagnostics,
        };

        let result = sem_analyzer.check_net(Net {
            name: Ident::Symbol(4),
            items: vec![
                NetItem::Input(InputEnt {
                    param: EntParam {
                        name: Ident::Symbol(5),
                        param_type: CompType::Prim(Type::Float),
                    },
                    span: Span { line: 0, col: 0 },
                }),
                NetItem::Input(InputEnt {
                    param: EntParam {
                        name: Ident::Symbol(6),
                        param_type: CompType::Prim(Type::Custom(Ident::Symbol(0))),
                    },
                    span: Span { line: 0, col: 0 },
                }),
                NetItem::Input(InputEnt {
                    param: EntParam {
                        name: Ident::Symbol(7),
                        param_type: CompType::Prim(Type::Float),
                    },
                    span: Span { line: 0, col: 0 },
                }),
                NetItem::RelInst(RelInst {
                    asignee: EntRef::Whole(Ident::Symbol(7)),
                    rel: Ident::Symbol(3),
                    args: vec![EntRef::Whole(Ident::Symbol(5)), EntRef::Whole(Ident::Symbol(6))],
                    delay: Expr::Binary(BinaryExpr {
                        left: Box::new(Expr::Literal(Literal::Int(1))),
                        right: Box::new(Expr::Literal(Literal::Float(2.0))),
                        op: BinaryOp::Add,
                        op_span: Span {line: 0, col: 0},
                        expr_type: Type::Unknown,
                    }),
                    span: Span { line: 0, col: 0 },
                }),
            ],
        });

        assert_eq!(
            result,
            Some(Net {
                name: Ident::Symbol(4),
                items: vec![
                    NetItem::Input(InputEnt {
                        param: EntParam {
                            name: Ident::Symbol(5),
                            param_type: CompType::Prim(Type::Float),
                        },
                        span: Span { line: 0, col: 0 },
                    }),
                    NetItem::Input(InputEnt {
                        param: EntParam {
                            name: Ident::Symbol(6),
                            param_type: CompType::Prim(Type::Custom(Ident::Symbol(0))),
                        },
                        span: Span { line: 0, col: 0 },
                    }),
                    NetItem::Input(InputEnt {
                        param: EntParam {
                            name: Ident::Symbol(7),
                            param_type: CompType::Prim(Type::Float),
                        },
                        span: Span { line: 0, col: 0 },
                    }),
                    NetItem::Error,
                ],
            })
        );
        assert_eq!(diagnostics.num_errors(), 1);
    }

    #[test]
    fn check_net_12() {
        // net TEST {
        //     input a: Bool;
        //
        //     a := b;
        // }
        let mut diagnostics = Diagnostics::new();
        let mut sem_analyzer = SemAnalyzer {
            ast: Program { seed: None, items: Vec::new() },
            symbols: vec![
                Symbol {
                    name: "TEST".to_string(),
                    kind: SymbolKind::Net {
                        ports: HashMap::from([(
                            "a".to_string(),
                            NetPort {
                                symbol: 1,
                                input: true,
                            },
                        )]),
                        params: HashMap::new(),
                    },
                    span: Span { line: 0, col: 0 },
                },
                Symbol {
                    name: "a".to_string(),
                    kind: SymbolKind::Ent(CompType::Prim(Type::Unknown)),
                    span: Span { line: 0, col: 0 },
                },
                Symbol {
                    name: "b".to_string(),
                    kind: SymbolKind::Ent(CompType::Prim(Type::Unknown)),
                    span: Span { line: 0, col: 0 },
                },
            ],
            scopes: vec![],

            diagnostics: &mut diagnostics,
        };

        let _result = sem_analyzer.check_net(Net {
            name: Ident::Symbol(0),
            items: vec![
                NetItem::Input(InputEnt {
                    param: EntParam {
                        name: Ident::Symbol(1),
                        param_type: CompType::Prim(Type::Bool),
                    },
                    span: Span { line: 0, col: 0 },
                }),
                NetItem::Alias(EntAlias {
                    left: EntRef::Whole(Ident::Symbol(1)),
                    right: EntRef::Whole(Ident::Symbol(2)),
                    span: Span { line: 0, col: 0 },
                }),
            ],
        });

        assert_eq!(
            sem_analyzer.symbols,
            vec![
                Symbol {
                    name: "TEST".to_string(),
                    kind: SymbolKind::Net {
                        ports: HashMap::from([(
                            "a".to_string(),
                            NetPort {
                                symbol: 1,
                                input: true,
                            }
                        ),]),
                        params: HashMap::new(),
                    },
                    span: Span { line: 0, col: 0 },
                },
                Symbol {
                    name: "a".to_string(),
                    kind: SymbolKind::Ent(CompType::Prim(Type::Bool)),
                    span: Span { line: 0, col: 0 },
                },
                Symbol {
                    name: "b".to_string(),
                    kind: SymbolKind::Ent(CompType::Prim(Type::Bool)),
                    span: Span { line: 0, col: 0 },
                },
            ]
        );
        assert_eq!(diagnostics.num_errors(), 0);
    }

    #[test]
    fn check_net_13() {
        // net TEST {
        //     a := b; // neither a nor b type known
        // }
        let mut diagnostics = Diagnostics::new();
        let mut sem_analyzer = SemAnalyzer {
            ast: Program { seed: None, items: Vec::new() },
            symbols: vec![
                Symbol {
                    name: "TEST".to_string(),
                    kind: SymbolKind::Net {
                        ports: HashMap::from([(
                            "a".to_string(),
                            NetPort {
                                symbol: 1,
                                input: true,
                            },
                        )]),
                        params: HashMap::new(),
                    },
                    span: Span { line: 0, col: 0 },
                },
                Symbol {
                    name: "a".to_string(),
                    kind: SymbolKind::Ent(CompType::Prim(Type::Unknown)),
                    span: Span { line: 0, col: 0 },
                },
                Symbol {
                    name: "b".to_string(),
                    kind: SymbolKind::Ent(CompType::Prim(Type::Unknown)),
                    span: Span { line: 0, col: 0 },
                },
            ],
            scopes: vec![],

            diagnostics: &mut diagnostics,
        };

        let result = sem_analyzer.check_net(Net {
            name: Ident::Symbol(0),
            items: vec![
                NetItem::Alias(EntAlias {
                    left: EntRef::Whole(Ident::Symbol(1)),
                    right: EntRef::Whole(Ident::Symbol(2)),
                    span: Span { line: 0, col: 0 },
                }),
            ],
        });

        assert_eq!(result, Some(Net {
            name: Ident::Symbol(0),
            items: vec![NetItem::Error],
        }));

        assert_eq!(
            sem_analyzer.symbols,
            vec![
                Symbol {
                    name: "TEST".to_string(),
                    kind: SymbolKind::Net {
                        ports: HashMap::from([(
                            "a".to_string(),
                            NetPort {
                                symbol: 1,
                                input: true,
                            }
                        ),]),
                        params: HashMap::new(),
                    },
                    span: Span { line: 0, col: 0 },
                },
                Symbol {
                    name: "a".to_string(),
                    kind: SymbolKind::Ent(CompType::Prim(Type::Unknown)),
                    span: Span { line: 0, col: 0 },
                },
                Symbol {
                    name: "b".to_string(),
                    kind: SymbolKind::Ent(CompType::Prim(Type::Unknown)),
                    span: Span { line: 0, col: 0 },
                },
            ]
        );
        assert_eq!(diagnostics.num_errors(), 1);
    }

    #[test]
    fn check_net_14() {
        // net TEST {
        //     ADD {
        //         n = 1,  // N var in ADD is boolean
        //     };
        // }
        let mut diagnostics = Diagnostics::new();
        let mut sem_analyzer = SemAnalyzer {
            ast: Program { seed: None, items: Vec::new() },
            symbols: vec![
                Symbol {
                    name: "ADD".to_string(),
                    kind: SymbolKind::Net {
                        ports: HashMap::new(),
                        params: HashMap::from([
                            ("n".to_string(), 1),
                        ]),
                    },
                    span: Span { line: 0, col: 0 },
                },
                Symbol {
                    name: "n".to_string(),
                    kind: SymbolKind::Variable(Type::Bool),
                    span: Span { line: 0, col: 0 },
                },
                Symbol {
                    name: "TEST".to_string(),
                    kind: SymbolKind::Net {
                        ports: HashMap::new(),
                        params: HashMap::new(),
                    },
                    span: Span { line: 0, col: 0 },
                },
            ],
            scopes: vec![],

            diagnostics: &mut diagnostics,
        };

        let result = sem_analyzer.check_net(Net {
            name: Ident::Symbol(2),
            items: vec![
                NetItem::NetInst(NetInst {
                    net: Ident::Symbol(0),
                    reassigns: vec![
                        Reassign {
                            name: Ident::Symbol(1),
                            expr: Expr::Literal(Literal::Int(1)),
                            span: Span { line: 0, col: 0 },
                        },
                    ],
                    connections: vec![],
                    span: Span{line: 0, col: 0},
                }),
            ],
        });

        assert_eq!(
            result,
            Some(Net {
                name: Ident::Symbol(2),
                items: vec![
                    NetItem::Error,
                ],
            })
        );
        assert_eq!(diagnostics.num_errors(), 1);
    }

    #[test]
    fn check_net_15() {
        // net TEST {
        //     ADD {
        //         n = false,  // N var in ADD is boolean
        //     };
        // }
        let mut diagnostics = Diagnostics::new();
        let mut sem_analyzer = SemAnalyzer {
            ast: Program { seed: None, items: Vec::new() },
            symbols: vec![
                Symbol {
                    name: "ADD".to_string(),
                    kind: SymbolKind::Net {
                        ports: HashMap::new(),
                        params: HashMap::from([
                            ("n".to_string(), 1),
                        ]),
                    },
                    span: Span { line: 0, col: 0 },
                },
                Symbol {
                    name: "n".to_string(),
                    kind: SymbolKind::Variable(Type::Bool),
                    span: Span { line: 0, col: 0 },
                },
                Symbol {
                    name: "TEST".to_string(),
                    kind: SymbolKind::Net {
                        ports: HashMap::new(),
                        params: HashMap::new(),
                    },
                    span: Span { line: 0, col: 0 },
                },
            ],
            scopes: vec![],

            diagnostics: &mut diagnostics,
        };

        let result = sem_analyzer.check_net(Net {
            name: Ident::Symbol(2),
            items: vec![
                NetItem::NetInst(NetInst {
                    net: Ident::Symbol(0),
                    reassigns: vec![
                        Reassign {
                            name: Ident::Symbol(1),
                            expr: Expr::Literal(Literal::Bool(false)),
                            span: Span { line: 0, col: 0 },
                        },
                    ],
                    connections: vec![],
                    span: Span{line: 0, col: 0},
                }),
            ],
        });

        assert!(!result.is_none());
        assert_eq!(diagnostics.num_errors(), 0);
    }
}
