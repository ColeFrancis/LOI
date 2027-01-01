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
//! Handles checking and assigning of types for nets
//!
//! ## Invariants
//!
//! - All incoming symbols will have Type::Unknown
//! - With ent alias statements, at least one of the types must be known before
//! - For array types, bounds are not known until after fold_const, but the underlying type and nesting depth shall be verified
//!
//! Author: Cole Francis

use super::SemAnalyzer;
use crate::compiler::{
    error_handling::diagnostics::Diagnostic,
    error_handling::span::Span,
    objects::{
        ast::*,
        symbol::{SymbolId, SymbolKind},
        types::{Type, CompType, ArrayType},
    },
};

impl<'a> SemAnalyzer<'a> {
    pub(super) fn check_net(&mut self, mut net: Net) -> Option<Net> {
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

            NetItem::Input(mut input_ent) => {
                let Ident::Symbol(id) = input_ent.param.name else {
                    return None; // Not reachable
                };

                input_ent.param.param_type = self.check_comp_type_expr_type(input_ent.param.param_type, self.symbols[id].span.clone())
                    .unwrap_or(CompType::Error);

                if let SymbolKind::Ent(ty) = &mut self.symbols[id].kind {
                    *ty = input_ent.param.param_type.clone();
                }

                Some(NetItem::Input(input_ent))
            }

            NetItem::Output(mut output_ent) => {
                let Ident::Symbol(id) = output_ent.param.name else {
                    return None; // Not reachable
                };

                output_ent.param.param_type = self.check_comp_type_expr_type(output_ent.param.param_type, self.symbols[id].span.clone())
                    .unwrap_or(CompType::Error);

                if let SymbolKind::Ent(ty) = &mut self.symbols[id].kind {
                    *ty = output_ent.param.param_type.clone();
                }

                Some(NetItem::Output(output_ent))
            }

            NetItem::Ent(mut entity) => {
                let Ident::Symbol(id) = entity.param.name else {
                    return None; // Not reachable
                };

                entity.param.param_type = self.check_comp_type_expr_type(entity.param.param_type, self.symbols[id].span.clone())
                    .unwrap_or(CompType::Error);

                if let SymbolKind::Ent(ty) = &mut self.symbols[id].kind {
                    *ty = entity.param.param_type.clone();
                }

                Some(NetItem::Ent(entity))
            }

            NetItem::Init(mut ent_init) => {
                let (id, ent_ref_depth) = self.extract_ent_ref_symbol_and_depth(&ent_init.ent)?;

                let (ent_type, ent_type_depth, ent_span) = self.get_type_and_depth_from_id(id)?;
                
                ent_init.ent = self.check_ent_ref_expr_type(ent_init.ent, ent_span)?;

                self.resolve_depth(ent_type_depth, ent_ref_depth, ent_span)?;

                ent_init.val = self.add_types_expr(ent_init.val)?;
                let expr_type = self.get_expr_type(&ent_init.val);

                if ent_type == Type::Unknown {
                    if let SymbolKind::Ent(ty) = &mut self.symbols[id].kind {
                        *ty = Self::add_array_depth(CompType::Prim(expr_type), ent_ref_depth);
                    }
                } else {
                    self.verify_return_type(&ent_type, &expr_type, &ent_span)?;
                }

                Some(NetItem::Init(ent_init))
            }

            NetItem::Alias(mut ent_alias) => {
                let (id_l, ent_ref_depth_l) = self.extract_ent_ref_symbol_and_depth(&ent_alias.left)?;
                let (id_r, ent_ref_depth_r) = self.extract_ent_ref_symbol_and_depth(&ent_alias.right)?;

                let (type_l, ent_type_depth_l, span_l) = self.get_type_and_depth_from_id(id_l)?;
                let (type_r, ent_type_depth_r, span_r) = self.get_type_and_depth_from_id(id_r)?;
                
                ent_alias.left = self.check_ent_ref_expr_type(ent_alias.left, span_l)?;
                ent_alias.right = self.check_ent_ref_expr_type(ent_alias.right, span_r)?;

                let relative_depth_l = self.resolve_depth(ent_type_depth_l, ent_ref_depth_l, span_l)?;
                let relative_depth_r = self.resolve_depth(ent_type_depth_r, ent_ref_depth_r, span_r)?;

                // TODO: test depths in cases where one is unknown. For example: unknown_type[4] := known_type[2][1]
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
                            *ty = Self::add_array_depth(CompType::Prim(type_r), relative_depth_r + ent_ref_depth_l);
                        }
                    }
                    (type_l, Type::Unknown) => {
                        if let SymbolKind::Ent(ty) = &mut self.symbols[id_r].kind {
                            *ty = Self::add_array_depth(CompType::Prim(type_l), relative_depth_l + ent_type_depth_r);
                        }
                    }

                    (type_l, type_r) => {
                        if type_l != type_r {
                            self.diagnostics.error(Diagnostic::IncompatibleTypes {
                                left: type_l,
                                right: type_r,
                                op_span: ent_alias.span,
                            });

                            return None;
                        }

                        if relative_depth_l != relative_depth_r {
                            self.diagnostics.error(Diagnostic::IncompatibleDepths {
                                left_depth: relative_depth_l,
                                right_depth: relative_depth_r,
                                span: ent_alias.span,
                            });

                            return None;
                        }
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

                for (arg, expected_type) in rel_inst.args.iter_mut().zip(input_types) {
                    let (arg_id, arg_ref_depth) = self.extract_ent_ref_symbol_and_depth(arg)?;

                    let (actual_type, arg_type_depth, arg_span) = self.get_type_and_depth_from_id(arg_id)?;
                    
                    // We can check after because it only modifies array bounds
                    *arg = self.check_ent_ref_expr_type(std::mem::replace(arg, EntRef::Error), arg_span)?;
                    
                    let relative_depth = self.resolve_depth(arg_type_depth, arg_ref_depth, arg_span)?;

                    // relations can only accept scalars
                    if relative_depth != 0 {
                        self.diagnostics.error(Diagnostic::IncompatibleDepths {
                            left_depth: 0,
                            right_depth: relative_depth,
                            span: arg_span,
                        });

                        return None;
                    }

                    let type_unknown = actual_type == Type::Unknown;
                    let new_type = self.compare_ent_types(actual_type, expected_type, &arg_span)?;

                    if type_unknown {
                        if let SymbolKind::Ent(ty) = &mut self.symbols[arg_id].kind {
                            *ty = Self::add_array_depth(CompType::Prim(new_type), arg_ref_depth);
                        }
                    }
                }
                
                let (asignee_id, asignee_ref_depth) = self.extract_ent_ref_symbol_and_depth(&rel_inst.asignee)?;

                let (asignee_type, asignee_type_depth, asignee_span) = self.get_type_and_depth_from_id(asignee_id)?;
                
                rel_inst.asignee = self.check_ent_ref_expr_type(rel_inst.asignee, asignee_span)?;

                let asignee_relative_depth = self.resolve_depth(asignee_type_depth, asignee_ref_depth, asignee_span)?;

                // relations can only output scalars
                if asignee_relative_depth != 0 {
                    self.diagnostics.error(Diagnostic::IncompatibleDepths {
                        left_depth: 0,
                        right_depth: asignee_relative_depth,
                        span: rel_inst.span,
                    });

                    return None;
                }

                let type_unknown = asignee_type == Type::Unknown;
                let new_type = self.compare_ent_types(asignee_type, return_type, &asignee_span)?;
                
                // if ent is first declared here, its type will be Unknown and it needs to be set based on the rel_t
                if type_unknown {
                    if let SymbolKind::Ent(ty) = &mut self.symbols[asignee_id].kind {
                        *ty = Self::add_array_depth(CompType::Prim(new_type), asignee_ref_depth);
                    }
                }

                rel_inst.delay = self.add_types_expr(rel_inst.delay)?;
                let delay_type = self.get_expr_type(&rel_inst.delay);

                self.verify_return_type(&Type::Int, &delay_type, &rel_inst.span)?;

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

                    let (connection_ent_id, connection_ent_ref_depth)  = self.extract_ent_ref_symbol_and_depth(&connection.ent)?;

                    let (connection_port_name, connection_port_span) = match connection.port {
                        Ident::Symbol(id) => (&self.symbols[id].name, &self.symbols[id].span),
                        _ => return None, // Unreachable
                    };
                    match ports.get(connection_port_name) {
                        Some(inst_port) => {
                            let (inst_port_type, inst_port_type_depth, inst_port_span) = self.get_type_and_depth_from_id(inst_port.symbol)?;

                            let (connection_ent_type, connection_ent_type_depth, connection_ent_span) = self.get_type_and_depth_from_id(connection_ent_id)?;

                            let connection_ent_relative_depth = self.resolve_depth(connection_ent_type_depth, connection_ent_ref_depth, connection_ent_span)?;

                            // if an ent is first declared as a connection, we need to set its type here
                            if connection_ent_type == Type::Unknown {
                                if let SymbolKind::Ent(ty) = &mut self.symbols[connection_ent_id].kind {
                                    *ty = Self::add_array_depth(CompType::Prim(inst_port_type), inst_port_type_depth + connection_ent_ref_depth);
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

                            } else if inst_port_type_depth != connection_ent_relative_depth {
                                // If either are type error, return early to not report extra errors for the same problem
                                if inst_port_type == Type::Error
                                    || connection_ent_type == Type::Error
                                {
                                    return None;
                                }

                                self.diagnostics.error(Diagnostic::IncompatibleDepths {
                                    left_depth: inst_port_type_depth,
                                    right_depth: connection_ent_relative_depth,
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

            // TODO: test?
            NetItem::For(mut for_item) => {
                // Index type already set to int

                for_item.start = self.add_types_expr(for_item.start)?;
                for_item.end = self.add_types_expr(for_item.end)?;

                let start_type = self.get_expr_type(&for_item.start);
                let end_type = self.get_expr_type(&for_item.end);

                self.verify_return_type(&Type::Int, &start_type, &for_item.span)?;
                self.verify_return_type(&Type::Int, &end_type, &for_item.span)?;

                for_item.item = Box::new(self.check_net_item(*for_item.item).unwrap_or(NetItem::Error));

                Some(NetItem::For(for_item))
            }

            // TODO: test?
            NetItem::Cases(mut cases_item) => {
                let mut has_errors = false;

                cases_item.scrutinee = self.add_types_expr(cases_item.scrutinee)?;

                for arm in &mut cases_item.arms {
                    if self
                        .verify_pattern_expr_match(
                            &cases_item.scrutinee,
                            &arm.pattern,
                            &cases_item.span,
                            &arm.arm_span,
                        )
                        .is_none()
                    {
                        has_errors = true;
                    }

                    let owned_item = std::mem::replace(&mut arm.item, NetItem::Error);
                    arm.item = self.check_net_item(owned_item)?;
                }

                if has_errors {
                    None
                } else {
                    Some(NetItem::Cases(cases_item))
                }
            }

            // TODO: test?
            NetItem::Block(mut block_item) => {

                for item in &mut block_item.items {
                    let owned_item = std::mem::replace(item, NetItem::Error);

                    *item = self.check_net_item(owned_item).unwrap_or(NetItem::Error);
                }
                Some(NetItem::Block(block_item))
            }

            NetItem::Error => Some(NetItem::Error),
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

    fn check_comp_type_expr_type(&mut self, comp_type: CompType, span: Span) -> Option<CompType> {
        match comp_type {
            CompType::Prim(ty) => Some(CompType::Prim(ty)),

            CompType::Array(mut array_type) => {
                array_type.start = match array_type.start {
                    Some(expr) => {
                        let expr = self.add_types_expr(*expr)?;

                        let ty = self.get_expr_type(&expr);

                        self.verify_return_type(&Type::Int, &ty, &span)?;

                        Some(Box::new(expr))
                    }
                    None => None,
                };
                array_type.end = match array_type.end {
                    Some(expr) => {
                        let expr = self.add_types_expr(*expr)?;

                        let ty = self.get_expr_type(&expr);

                        self.verify_return_type(&Type::Int, &ty, &span)?;

                        Some(Box::new(expr))
                    }
                    None => None,
                };

                array_type.element_type = Box::new(self.check_comp_type_expr_type(*array_type.element_type, span)?);

                Some(CompType::Array(array_type))
            }

            CompType::Unknown => Some(CompType::Unknown),
            CompType::Error => Some(CompType::Error),
        }
    }

    fn extract_ent_ref_symbol_and_depth(&self, ent_ref: &EntRef) -> Option<(usize, usize)> {
        match ent_ref {
            EntRef::Whole(Ident::Symbol(id)) => Some((*id, 0)),
            EntRef::Slice(slice) => self.extract_ent_ref_symbol_and_depth(&slice.name),
            EntRef::Element(element) => {
                let (id, depth) = self.extract_ent_ref_symbol_and_depth(&element.name)?;

                Some((id, depth + 1))
            } 

            _ => None,
        }
    }

    fn get_type_and_depth_from_id(&self, id: usize) -> Option<(Type, usize, Span)> {
        match &self.symbols[id].kind {
            SymbolKind::Ent(comp_type) => {
                let (ty, depth) = Self::extract_type_and_depth(comp_type);

                Some((ty, depth, self.symbols[id].span.clone()))
            }
            _ => None,
        }
    }

    fn extract_type_and_depth(ty: &CompType) -> (Type, usize) {
        match ty {
            CompType::Prim(ty) => (ty.clone(), 0),
            CompType::Array(array) => {
                let (ty, depth) = Self::extract_type_and_depth(&array.element_type);
                (ty, depth + 1)
            }
            CompType::Unknown => (Type::Unknown, 0),
            CompType::Error => (Type::Error, 0),
        }
    }

    fn resolve_depth(&mut self, type_depth: usize, ref_depth: usize, span: Span) -> Option<usize> {
        type_depth.checked_sub(ref_depth).or_else( || {
            self.diagnostics.error(Diagnostic::DerefNonArrayEnt {
                span,
            });
            None
        })
    }

    fn add_array_depth(ty: CompType, depth: usize) -> CompType {
        let mut result = ty;

        for _ in 0..depth {
            result = CompType::Array(ArrayType {
                element_type: Box::new(result),
                start: None,
                end: None,
            });
        }

        result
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
    fn check_net_1() {
        // net TEST {
        //     input a: Bool;
        //     init a = true;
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
                    ent: EntRef::Whole(Ident::Symbol(1)),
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
                        ent: EntRef::Whole(Ident::Symbol(1)),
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
        //     init a = 1; // Different type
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
                    ent: EntRef::Whole(Ident::Symbol(1)),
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
    fn check_net_4() {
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
    fn check_net_5() {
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
    fn check_net_6() {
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
        //     init a = -1;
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
                    ent: EntRef::Whole(Ident::Symbol(1)),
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
                        ent: EntRef::Whole(Ident::Symbol(1)),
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
    fn check_net_13() {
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
    fn check_net_14() {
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

    #[test]
    fn check_net_15() {
        // net TEST {
        //     input a: Float;
        //     input b: COIN;
        //     output c: Float[0:1];

        //     ADD(a, b) := c[0];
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
                    kind: SymbolKind::Ent(CompType::Unknown),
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
                NetItem::Output(OutputEnt {
                    param: EntParam {
                        name: Ident::Symbol(7),
                        param_type: CompType::Array(ArrayType {
                            element_type: Box::new(CompType::Prim(Type::Float)),
                            start: Some(Box::new(Expr::Literal(Literal::Int(0)))),
                            end: Some(Box::new(Expr::Literal(Literal::Int(1)))),
                        }),
                    },
                }),
                NetItem::RelInst(RelInst {
                    asignee: EntRef::Element(EntArrayElement {
                        name: Box::new(EntRef::Whole(Ident::Symbol(7))),
                        element: Expr::Literal(Literal::Int(0)),
                    }),
                    rel: Ident::Symbol(3),
                    args: vec![EntRef::Whole(Ident::Symbol(5)), EntRef::Whole(Ident::Symbol(6))],
                    delay: Expr::Literal(Literal::Int(1)),
                    span: Span { line: 0, col: 0 },
                }),
            ],
        });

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
                    kind: SymbolKind::Ent(CompType::Array(ArrayType {
                        element_type: Box::new(CompType::Prim(Type::Float)),
                        start: Some(Box::new(Expr::Literal(Literal::Int(0)))),
                        end: Some(Box::new(Expr::Literal(Literal::Int(1)))),
                    }),),
                    span: Span { line: 0, col: 0 },
                },
            ]
        );
        assert_eq!(diagnostics.num_errors(), 0);
    }

    #[test]
    fn check_net_16() {
        // net TEST {
        //     input a: Float;
        //     input b: COIN;
        //     output c: Float[0:1];

        //     ADD(a, b) := c; // c is array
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
                    kind: SymbolKind::Ent(CompType::Unknown),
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
                NetItem::Output(OutputEnt {
                    param: EntParam {
                        name: Ident::Symbol(7),
                        param_type: CompType::Array(ArrayType {
                            element_type: Box::new(CompType::Prim(Type::Float)),
                            start: Some(Box::new(Expr::Literal(Literal::Int(0)))),
                            end: Some(Box::new(Expr::Literal(Literal::Int(1)))),
                        }),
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
                            param_type: CompType::Prim(Type::Custom(Ident::Symbol(0))),
                        },
                        span: Span { line: 0, col: 0 },
                    }),
                    NetItem::Output(OutputEnt {
                        param: EntParam {
                            name: Ident::Symbol(7),
                            param_type: CompType::Array(ArrayType {
                                element_type: Box::new(CompType::Prim(Type::Float)),
                                start: Some(Box::new(Expr::Literal(Literal::Int(0)))),
                                end: Some(Box::new(Expr::Literal(Literal::Int(1)))),
                            }),
                        },
                    }),
                    NetItem::Error,
                ],
            })
        );
        assert_eq!(diagnostics.num_errors(), 1);
    }

    #[test]
    fn check_net_17() {
        // net TEST {
        //     input a: Float;
        //     input b: COIN;
        //     output c: Float[0:2];

        //     ADD(a, b) := c[0:1]; // c is array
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
                    kind: SymbolKind::Ent(CompType::Unknown),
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
                NetItem::Output(OutputEnt {
                    param: EntParam {
                        name: Ident::Symbol(7),
                        param_type: CompType::Array(ArrayType {
                            element_type: Box::new(CompType::Prim(Type::Float)),
                            start: Some(Box::new(Expr::Literal(Literal::Int(0)))),
                            end: Some(Box::new(Expr::Literal(Literal::Int(2)))),
                        }),
                    },
                }),
                NetItem::RelInst(RelInst {
                    asignee: EntRef::Slice(EntArraySlice {
                        name: Box::new(EntRef::Whole(Ident::Symbol(7))),
                        start: Expr::Literal(Literal::Int(0)),
                        end: Expr::Literal(Literal::Int(1)),
                    }),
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
                    NetItem::Output(OutputEnt {
                        param: EntParam {
                            name: Ident::Symbol(7),
                            param_type: CompType::Array(ArrayType {
                                element_type: Box::new(CompType::Prim(Type::Float)),
                                start: Some(Box::new(Expr::Literal(Literal::Int(0)))),
                                end: Some(Box::new(Expr::Literal(Literal::Int(2)))),
                            }),
                        },
                    }),
                    NetItem::Error,
                ],
            })
        );
        assert_eq!(diagnostics.num_errors(), 1);
    }

    #[test]
    fn check_net_18() {
        // net TEST {
        //     input a: Float;
        //     input b: COIN;
        //     output c: Float;

        //     ADD {
        //         A := a,
        //         B := b,
        //         C := c, // C is an array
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
                    kind: SymbolKind::Ent(CompType::Array(ArrayType {
                        element_type: Box::new(CompType::Prim(Type::Float)),
                        start: Some(Box::new(Expr::Literal(Literal::Int(0)))),
                        end: Some(Box::new(Expr::Literal(Literal::Int(2)))),
                    })),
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
                    NetItem::Error,
                ],
            })
        );
        assert_eq!(diagnostics.num_errors(), 1);
    }

    #[test]
    fn check_net_19() {
        // net TEST {
        //     input a: Bool[0:1];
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
                    kind: SymbolKind::Ent(CompType::Unknown),
                    span: Span { line: 0, col: 0 },
                },
                Symbol {
                    name: "b".to_string(),
                    kind: SymbolKind::Ent(CompType::Unknown),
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
                        param_type: CompType::Array(ArrayType {
                            element_type: Box::new(CompType::Prim(Type::Bool)),
                            start: Some(Box::new(Expr::Literal(Literal::Int(0)))),
                            end: Some(Box::new(Expr::Literal(Literal::Int(1)))),
                        }),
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
                    kind: SymbolKind::Ent(CompType::Array(ArrayType {
                        element_type: Box::new(CompType::Prim(Type::Bool)),
                        start: Some(Box::new(Expr::Literal(Literal::Int(0)))),
                        end: Some(Box::new(Expr::Literal(Literal::Int(1)))),
                    })),
                    span: Span { line: 0, col: 0 },
                },
                Symbol {
                    name: "b".to_string(),
                    kind: SymbolKind::Ent(CompType::Array(ArrayType {
                        element_type: Box::new(CompType::Prim(Type::Bool)),
                        start: None,
                        end: None,
                    })),
                    span: Span { line: 0, col: 0 },
                },
            ]
        );
        assert_eq!(diagnostics.num_errors(), 0);
    }

    #[test]
    fn check_net_20() {
        // net TEST {
        //     input a: Bool[0,1.0]; // float type array bound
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
                    kind: SymbolKind::Ent(CompType::Unknown),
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
                        param_type: CompType::Array(ArrayType {
                            element_type: Box::new(CompType::Prim(Type::Float)),
                            start: Some(Box::new(Expr::Literal(Literal::Int(0)))),
                            end: Some(Box::new(Expr::Literal(Literal::Float(1.0)))),
                        }),
                    },
                    span: Span { line: 0, col: 0 },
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
                        param_type: CompType::Error,
                    },
                    span: Span { line: 0, col: 0 },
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
                    kind: SymbolKind::Ent(CompType::Error),
                    span: Span { line: 0, col: 0 },
                },
            ]
        );
        assert_eq!(diagnostics.num_errors(), 1);
    }

    #[test]
    fn check_net_21() {
        // net TEST {
        //     input a: Bool[0,1];
        //     init a[0.0] = true;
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
                    kind: SymbolKind::Ent(CompType::Unknown),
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
                        param_type: CompType::Array(ArrayType {
                            element_type: Box::new(CompType::Prim(Type::Float)),
                            start: Some(Box::new(Expr::Literal(Literal::Int(0)))),
                            end: Some(Box::new(Expr::Literal(Literal::Int(1)))),
                        }),
                    },
                    span: Span { line: 0, col: 0 },
                }),
                NetItem::Init(EntInit {
                    ent: EntRef::Element(EntArrayElement {
                        name: Box::new(EntRef::Whole(Ident::Symbol(1))),
                        element: Expr::Literal(Literal::Float(0.0)),
                    }),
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
                            param_type: CompType::Array(ArrayType {
                                element_type: Box::new(CompType::Prim(Type::Float)),
                                start: Some(Box::new(Expr::Literal(Literal::Int(0)))),
                                end: Some(Box::new(Expr::Literal(Literal::Int(1)))),
                            }),
                        },
                        span: Span { line: 0, col: 0 },
                    }),
                    NetItem::Error,
                ],
            })
        );
        assert_eq!(diagnostics.num_errors(), 1);
    }
}
