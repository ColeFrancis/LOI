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

//! # resolve_names
//!
//! Handles name resolution and building the symbol table of semantic analysis
//!
//! ## Invariants
//!
//! - Must use the same ast as in parsing, just change Idents from Ident::Str to Ident::Symbol
//! - Resolve names sets all types in new symbols as unknown. Type checking handles setting those types
//!
//! Author: Cole Francis

use std::collections::{HashMap, HashSet};

use super::SemAnalyzer;
use super::scope::Scope;
use crate::compiler::{
    error_handling::diagnostics::Diagnostic,
    error_handling::span::Span,
    objects::{
        ast::*,
        symbol::{NetPort, Symbol, SymbolId, SymbolKind},
        types::{Type, CompType, ArrayType},
    },
};

impl<'a> SemAnalyzer<'a> {
    pub(super) fn resolve_names(&mut self) {
        let items = std::mem::take(&mut self.ast.items);
        self.ast.items = Vec::with_capacity(items.len());

        for item in items {
            if let Some(resolved_item) = self.resolve_item(item) {
                self.ast.items.push(resolved_item);
            }
        }
    }

    fn resolve_item(&mut self, item: Item) -> Option<Item> {
        match item {
            Item::Stmt(Statement::Var(var)) => self.resolve_variable(var).map(|var| Item::Stmt(Statement::Var(var))),
            Item::Stmt(Statement::Inline(inline)) => {
                self.resolve_inline(inline);
                None
            },
            Item::Ent(ent_type) => {
                self.resolve_ent(ent_type);
                None
            }
            Item::Rel(rel_type) => self.resolve_rel(rel_type).map(Item::Rel),
            Item::Net(net) => self.resolve_net(net).map(Item::Net),
            _ => None,
        }
    }

    pub(super) fn resolve_variable(&mut self, mut var: Variable) -> Option<Variable> {
        var.expr = self.resolve_expr(var.expr).unwrap_or(Expr::Error);

        let (name, span) = self.extract_ident_str(var.name)?; // Should not return None

        var.name =
            Ident::Symbol(self.define_symbol(name, SymbolKind::Variable(Type::Unknown), span)?);

        Some(var)
    }

    pub(super) fn resolve_inline(&mut self, inline: Inline) -> Option<()> {
        let params: Vec<_> = inline.params
            .into_iter()
            .map(|arg| self.extract_ident_str(arg).map(|(name, _)| name))
            .collect::<Option<Vec<_>>>()?;

        // expr is resolved later, each time the inline function is called
        let expr = Box::new(inline.expr);

        let (name, span) = self.extract_ident_str(inline.name)?;

        self.define_symbol(name, SymbolKind::Inline {
            params,
            expr,
        }, span)?;

        Some(())
    }

    fn resolve_ent(&mut self, mut ent_t: EntType) -> Option<()> {
        let (name, span) = self.extract_ident_str(ent_t.name)?;
        let ent_t_symbol_id = self.define_symbol(name, SymbolKind::EntType, span)?;

        for (index, ident) in ent_t.members.iter_mut().enumerate() {
            let (name, span) = self.extract_ident_str(ident.clone())?;
            *ident = Ident::Symbol(self.define_symbol(
                name,
                SymbolKind::EntMember {
                    parent: ent_t_symbol_id,
                    mapping: index,
                },
                span,
            )?);
        }

        None
    }

    fn resolve_rel(&mut self, mut rel_t: RelType) -> Option<RelType> {
        let (name, span) = self.extract_ident_str(rel_t.name)?;

        rel_t.name = Ident::Symbol(self.define_symbol(
            name,
            SymbolKind::Rel_t {
                input_types: Vec::new(),
                return_type: Type::Unknown,
                
            },
            span,
        )?);

        self.create_scope();

        for param in &mut rel_t.params {
            let (name, span) = self.extract_ident_str(param.name.clone())?;

            param.name = Ident::Symbol(self.define_symbol(
                name,
                SymbolKind::Variable(Type::Unknown),
                span,
            )?);

            param.param_type = self
                .resolve_type(param.param_type.clone())
                .unwrap_or(Type::Error);
        }

        rel_t.return_type = self.resolve_type(rel_t.return_type).unwrap_or(Type::Error);

        rel_t.body = self.resolve_expr(rel_t.body).unwrap_or(Expr::Error);

        self.exit_scope();

        Some(rel_t)
    }

    fn resolve_net(&mut self, mut net: Net) -> Option<Net> {
        let (name, span) = self.extract_ident_str(net.name)?;
        let symbol_id = self.define_symbol(
            name,
            SymbolKind::Net {
                ports: HashMap::new(),
                params: HashMap::new(),
            },
            span,
        )?;

        self.create_scope();

        net.items = std::mem::take(&mut net.items)
            .into_iter()
            .filter_map(|item| self.resolve_net_item(item, symbol_id))
            .collect();

        self.exit_scope();

        net.name = Ident::Symbol(symbol_id);

        Some(net)
    }

    fn resolve_net_item(&mut self, item: NetItem, net_id: SymbolId) -> Option<NetItem> {
        match item {
            NetItem::Stmt(statement) => match statement {
                Statement::Var(mut var) => {
                    var.expr = self.resolve_expr(var.expr).unwrap_or(Expr::Error);

                    let (name, span) = self.extract_ident_str(var.name)?; // Should not return None

                    let id = self.define_symbol(name.clone(), SymbolKind::Variable(Type::Unknown), span)?;

                    // Params need to be accessable outside for overriding
                    if let SymbolKind::Net { params, .. } = &mut self.symbols[net_id].kind {
                        params.insert(
                            name,
                            id,
                        );
                    }

                    var.name = Ident::Symbol(id);

                    Some(NetItem::Stmt(Statement::Var(var)))

                    // self.resolve_variable(var).map(|var| NetItem::Stmt(Statement::Var(var)))
                }
                Statement::Inline(inline) => {
                    self.resolve_inline(inline);
                    None
                },
                Statement::Error => None,
            }

            NetItem::Input(mut input_ent) => {
                let (name, span) = self.extract_ident_str(input_ent.param.name)?;
                let symbol_id = self.define_symbol(name.clone(), SymbolKind::Ent(CompType::Unknown), span)?;

                // Ports need to be accessable outside for instantiaing in other nets
                if let SymbolKind::Net { ports, .. } = &mut self.symbols[net_id].kind {
                    ports.insert(
                        name,
                        NetPort {
                            symbol: symbol_id,
                            input: true,
                        },
                    );
                }

                input_ent.param.name = Ident::Symbol(symbol_id);

                input_ent.param.param_type = self
                    .resolve_comp_type(input_ent.param.param_type)
                    .unwrap_or(CompType::Error);

                Some(NetItem::Input(input_ent))
            }

            NetItem::Output(mut output_ent) => {
                let (name, span) = self.extract_ident_str(output_ent.param.name)?;
                let symbol_id = self.define_symbol(name.clone(), SymbolKind::Ent(CompType::Unknown), span)?;

                // Ports need to be accessable outside for instantiaing in other nets
                if let SymbolKind::Net { ports, .. } = &mut self.symbols[net_id].kind {
                    ports.insert(
                        name,
                        NetPort {
                            symbol: symbol_id,
                            input: false,
                        },
                    );
                }

                output_ent.param.name = Ident::Symbol(symbol_id);

                output_ent.param.param_type = self
                    .resolve_comp_type(output_ent.param.param_type)
                    .unwrap_or(CompType::Error);

                Some(NetItem::Output(output_ent))
            }

            NetItem::Ent(mut entity) => {
                let (name, span) = self.extract_ident_str(entity.param.name)?;
                let symbol_id = self.define_symbol(name, SymbolKind::Ent(CompType::Unknown), span)?;

                entity.param.name = Ident::Symbol(symbol_id);

                entity.param.param_type = self
                    .resolve_comp_type(entity.param.param_type)
                    .unwrap_or(CompType::Error);

                Some(NetItem::Ent(entity))
            }

            NetItem::Init(mut ent_init) => {
                ent_init.ent = self.resolve_ent_ref(ent_init.ent)?;

                ent_init.val = self.resolve_expr(ent_init.val).unwrap_or(Expr::Error);

                Some(NetItem::Init(ent_init))
            }

            NetItem::Alias(mut ent_alias) => {
                ent_alias.left = self.resolve_ent_ref(ent_alias.left)?;

                ent_alias.right = self.resolve_ent_ref(ent_alias.right)?;

                Some(NetItem::Alias(ent_alias))
            }

            NetItem::RelInst(mut rel_inst) => {
                rel_inst.asignee = self.resolve_ent_ref(rel_inst.asignee)?;

                let (name, span) = self.extract_ident_str(rel_inst.rel)?;
                rel_inst.rel = Ident::Symbol(self.find_symbol(&name, span)?);

                for arg in &mut rel_inst.args {
                    let owned_arg = std::mem::replace(arg, EntRef::Error);

                    *arg = self.resolve_ent_ref(owned_arg)?;
                }

                rel_inst.delay = self.resolve_expr(rel_inst.delay).unwrap_or(Expr::Error);

                Some(NetItem::RelInst(rel_inst))
            }

            NetItem::NetInst(mut net_inst) => {
                let (name, span) = self.extract_ident_str(net_inst.net)?;
                let inst_net_id = self.find_symbol(&name, span)?;

                let mut reassigned_vars = HashSet::new();

                for reassign in &mut net_inst.reassigns {
                    let (name, span) = self.extract_ident_str(reassign.name.clone())?;
                    let var_id = self.find_net_var(inst_net_id, &name, &span)?;

                    if !reassigned_vars.insert(var_id) {
                        self.diagnostics.error(Diagnostic::DuplicatePort {
                            name: name.to_string(),
                            span,
                        });
                        return None;
                    }

                    reassign.name = Ident::Symbol(var_id);

                    let owned_expr = std::mem::replace(&mut reassign.expr, Expr::Error);
                    reassign.expr = self.resolve_expr(owned_expr).unwrap_or(Expr::Error);
                }

                let mut used_ports = HashSet::new();

                for connection in &mut net_inst.connections {
                    // Port symbols have to be checked specialy
                    let (name, span) = self.extract_ident_str(connection.port.clone())?;
                    let port_id = self.find_net_port(inst_net_id, &name, &span)?;

                    // Verify port hasn't been used already
                    if !used_ports.insert(port_id) {
                        self.diagnostics.error(Diagnostic::DuplicatePort {
                            name: name.to_string(),
                            span,
                        });
                        return None;
                    }

                    connection.port = Ident::Symbol(port_id);

                    let ent_ref = std::mem::replace(&mut connection.ent, EntRef::Error);
                    connection.ent = self.resolve_ent_ref(ent_ref)?;
                }

                net_inst.net = Ident::Symbol(inst_net_id);

                Some(NetItem::NetInst(net_inst))
            }

            NetItem::For(mut for_item) => {
                self.create_scope(); // var only available inside for item

                let (var_name, var_span) = self.extract_ident_str(for_item.var)?; // Should not return None

                let id = self.define_symbol(var_name, SymbolKind::Variable(Type::Int), var_span)?; // Index always type int

                for_item.var = Ident::Symbol(id);

                for_item.start = self.resolve_expr(for_item.start).unwrap_or(Expr::Error);
                for_item.end = self.resolve_expr(for_item.end).unwrap_or(Expr::Error);

                for_item.item = Box::new(self.resolve_net_item(*for_item.item, net_id).unwrap_or(NetItem::Error));

                self.exit_scope();

                Some(NetItem::For(for_item))
            }

            NetItem::Cases(mut cases_item) => {
                cases_item.scrutinee = self.resolve_expr(cases_item.scrutinee).unwrap_or(Expr::Error);

                for arm in &mut cases_item.arms {
                    for simple_pattern in &mut arm.pattern {
                        let owned_pattern = std::mem::replace(simple_pattern, SimplePattern::Error);

                        *simple_pattern = self
                            .resolve_simple_pattern(owned_pattern)
                            .unwrap_or(SimplePattern::Error);
                    }

                    self.create_scope();

                    let owned_item = std::mem::replace(&mut arm.item, NetItem::Error);

                    arm.item = self.resolve_net_item(owned_item, net_id).unwrap_or(NetItem::Error);
 
                    self.exit_scope();
                }

                Some(NetItem::Cases(cases_item))
            }

            NetItem::Block(mut block_item) => {
                self.create_scope();

                block_item.items = block_item.items
                    .into_iter()
                    .map(|item| self.resolve_net_item(item, net_id).unwrap_or(NetItem::Error))
                    .collect();

                self.exit_scope();

                Some(NetItem::Block(block_item))
            }

            NetItem::Error => None,
        }
    }

    fn resolve_ent_ref(&mut self, ent_ref: EntRef) -> Option<EntRef> {
        match ent_ref {
            EntRef::Whole(ent) => {
                let (name, span) = self.extract_ident_str(ent)?;

                Some(EntRef::Whole(Ident::Symbol(self.find_or_define_symbol(
                    &name,
                    SymbolKind::Ent(CompType::Unknown),
                    span,
                ))))
            }

            EntRef::Slice(slice) => {
                let name = self.resolve_ent_ref(*slice.name)?;

                let start = self.resolve_expr(slice.start).unwrap_or(Expr::Error);
                let end = self.resolve_expr(slice.end).unwrap_or(Expr::Error);

                Some(EntRef::Slice(EntArraySlice {
                    name: Box::new(name),
                    start,
                    end
                }))
            }

            EntRef::Element(element) => {
                let name = self.resolve_ent_ref(*element.name)?;

                let element_expr = self.resolve_expr(element.element).unwrap_or(Expr::Error);

                Some(EntRef::Element(EntArrayElement {
                    name: Box::new(name),
                    element: element_expr,
                }))
            }

            EntRef::Error => Some(EntRef::Error),
        }
    }

    fn find_net_var(&mut self, net_id: SymbolId, name: &str, span: &Span) -> Option<SymbolId> {
        match &self.symbols[net_id].kind {
            SymbolKind::Net { params, .. } => match params.get(name) {
                Some(id) => Some(*id),
                None => {
                    self.diagnostics.error(Diagnostic::UndefinedNetVar {
                        name: name.to_string(),
                        span: span.clone(),
                    });

                    None
                }
            },
            other => {
                self.diagnostics.error(Diagnostic::UnexpectedIdent {
                    expected: vec![SymbolKind::Net {
                        ports: HashMap::new(),
                        params: HashMap::new(),
                    }],
                    found: other.clone(),
                    span: span.clone(),
                });

                None
            }
        }
    }

    fn find_net_port(&mut self, net_id: SymbolId, name: &str, span: &Span) -> Option<SymbolId> {
        match &self.symbols[net_id].kind {
            SymbolKind::Net { ports, .. } => match ports.get(name) {
                Some(port) => Some(port.symbol),
                None => {
                    self.diagnostics.error(Diagnostic::UndefinedPort {
                        name: name.to_string(),
                        span: span.clone(),
                    });

                    None
                }
            },
            other => {
                self.diagnostics.error(Diagnostic::UnexpectedIdent {
                    expected: vec![SymbolKind::Net {
                        ports: HashMap::new(),
                        params: HashMap::new(),
                    }],
                    found: other.clone(),
                    span: span.clone(),
                });

                None
            }
        }
    }

    fn resolve_type(&mut self, ty: Type) -> Option<Type> {
        match ty {
            Type::Bool => Some(Type::Bool),
            Type::Impulse => Some(Type::Impulse),
            Type::Int => Some(Type::Int),
            Type::Float => Some(Type::Float),
            Type::Complex => Some(Type::Complex),

            Type::Tuple(mut types) => {
                for type_box in &mut types {
                    let owned_type_box = std::mem::replace(type_box, Type::Error);

                    *type_box = self.resolve_type(owned_type_box).unwrap_or(Type::Error);
                }

                Some(Type::Tuple(types))
            }

            Type::Mod(val) => Some(Type::Mod(val)),

            Type::Custom(ident) => {
                let (name, span) = self.extract_ident_str(ident)?;

                let symbol_id = self.find_symbol(&name, span)?;

                Some(Type::Custom(Ident::Symbol(symbol_id)))
            }

            Type::Error => Some(Type::Error),
            Type::Unknown => Some(Type::Unknown), // Should not reach
        }
    }

    fn resolve_comp_type(&mut self, ty: CompType) -> Option<CompType> {
        match ty {
            CompType::Prim(ty) => Some(CompType::Prim(self.resolve_type(ty)?)),

            CompType::Array(array_type) => {
                let element_type = self.resolve_comp_type(*array_type.element_type)?;

                let start = match array_type.start {
                    Some(expr) => Some(Box::new(self.resolve_expr(*expr)?)),
                    None => None
                };

                let end = match array_type.end {
                    Some(expr) => Some(Box::new(self.resolve_expr(*expr)?)),
                    None => None
                };
                
                Some(CompType::Array(ArrayType {
                    element_type: Box::new(element_type),
                    start,
                    end,
                }))
            }

            CompType::Unknown => Some(CompType::Unknown),
            CompType::Error => Some(CompType::Error),
        }
    }

    pub(super) fn extract_ident_str(&self, ident: Ident) -> Option<(String, Span)> {
        match ident {
            Ident::Str { val, span } => Some((val, span)),
            Ident::Symbol(_) => None,
        }
    }

    pub(super) fn find_symbol(&mut self, name: &str, span: Span) -> Option<SymbolId> {
        for scope in self.scopes.iter().rev() {
            if let Some(id) = scope.symbols.get(name) {
                return Some(*id);
            }
        }
        self.diagnostics.error(Diagnostic::UndefinedIdent {
            name: name.to_string(),
            span,
        });

        None
    }

    fn define_symbol(&mut self, name: String, kind: SymbolKind, span: Span) -> Option<SymbolId> {
        let current = self.scopes.last_mut().unwrap();

        // Duplicate definition
        if let Some(&old_id) = current.symbols.get(&name) {
            let old_span = self.symbols[old_id].span.clone();

            self.diagnostics.error(Diagnostic::DuplicateDefinition {
                name,
                old_span,
                new_span: span,
            });

            return None;
        }

        let id = self.symbols.len();

        self.symbols.push(Symbol {
            name: name.clone(),
            kind,
            span,
        });

        current.symbols.insert(name, id);

        Some(id)
    }

    fn find_or_define_symbol(&mut self, name: &str, kind: SymbolKind, span: Span) -> SymbolId {
        // Search all scopes
        for scope in self.scopes.iter().rev() {
            if let Some(&id) = scope.symbols.get(name) {
                return id;
            }
        }

        let current = self.scopes.last_mut().unwrap();

        let id = self.symbols.len();

        self.symbols.push(Symbol {
            name: name.to_string(),
            kind,
            span,
        });

        current.symbols.insert(name.to_string(), id);

        id
    }

    pub(super) fn create_scope(&mut self) {
        self.scopes.push(Scope {
            symbols: HashMap::new(),
        });
    }

    pub(super) fn exit_scope(&mut self) {
        assert!(self.scopes.len() > 1);
        self.scopes.pop();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::compiler::error_handling::diagnostics::Diagnostics;
    use crate::compiler::lexer::Lexer;
    use crate::compiler::parser::Parser;
    use crate::compiler::sem_analyzer::scope::Scope;
    use crate::compiler::objects::types::CompType;

    #[test]
    fn test_find() {
        let mut sem_analyzer = SemAnalyzer {
            ast: Program { seed: None, items: Vec::new() },
            symbols: vec![
                Symbol {
                    name: "a".to_string(),
                    kind: SymbolKind::Variable(Type::Unknown),
                    span: Span { line: 0, col: 0 },
                },
                Symbol {
                    name: "b".to_string(),
                    kind: SymbolKind::Variable(Type::Unknown),
                    span: Span { line: 0, col: 0 },
                },
                Symbol {
                    name: "c".to_string(),
                    kind: SymbolKind::Variable(Type::Unknown),
                    span: Span { line: 0, col: 0 },
                },
            ],
            scopes: vec![
                Scope {
                    symbols: HashMap::from([("a".to_string(), 0)]),
                },
                Scope {
                    symbols: HashMap::from([("b".to_string(), 1)]),
                },
            ],

            diagnostics: &mut Diagnostics::new(),
        };

        assert_eq!(
            sem_analyzer.find_symbol("a", Span { line: 1, col: 0 }),
            Some(0)
        );
        assert_eq!(
            sem_analyzer.find_symbol("b", Span { line: 2, col: 0 }),
            Some(1)
        );
        assert_eq!(
            sem_analyzer.find_symbol("c", Span { line: 3, col: 0 }),
            None
        );
        assert_eq!(sem_analyzer.diagnostics.num_errors(), 1);
    }

    #[test]
    fn test_define_1() {
        let mut sem_analyzer = SemAnalyzer {
            ast: Program { seed: None, items: Vec::new() },
            symbols: vec![
                Symbol {
                    name: "a".to_string(),
                    kind: SymbolKind::Variable(Type::Unknown),
                    span: Span { line: 0, col: 0 },
                },
                Symbol {
                    name: "b".to_string(),
                    kind: SymbolKind::Variable(Type::Unknown),
                    span: Span { line: 0, col: 0 },
                },
            ],
            scopes: vec![
                Scope {
                    symbols: HashMap::from([("a".to_string(), 0)]),
                },
                Scope {
                    symbols: HashMap::from([("b".to_string(), 1)]),
                },
            ],

            diagnostics: &mut Diagnostics::new(),
        };

        let result = sem_analyzer.define_symbol(
            "a".to_string(),
            SymbolKind::Variable(Type::Unknown),
            Span { line: 0, col: 0 },
        );

        assert_eq!(result, Some(2));
        assert_eq!(
            sem_analyzer.symbols,
            vec![
                Symbol {
                    name: "a".to_string(),
                    kind: SymbolKind::Variable(Type::Unknown),
                    span: Span { line: 0, col: 0 },
                },
                Symbol {
                    name: "b".to_string(),
                    kind: SymbolKind::Variable(Type::Unknown),
                    span: Span { line: 0, col: 0 },
                },
                Symbol {
                    name: "a".to_string(),
                    kind: SymbolKind::Variable(Type::Unknown),
                    span: Span { line: 0, col: 0 },
                }
            ]
        );
        assert_eq!(
            sem_analyzer.scopes,
            vec![
                Scope {
                    symbols: HashMap::from([("a".to_string(), 0),])
                },
                Scope {
                    symbols: HashMap::from([("b".to_string(), 1), ("a".to_string(), 2),])
                }
            ]
        );
    }

    #[test]
    fn test_define_2() {
        let mut sem_analyzer = SemAnalyzer {
            ast: Program { seed: None, items: Vec::new() },
            symbols: vec![
                Symbol {
                    name: "a".to_string(),
                    kind: SymbolKind::Variable(Type::Unknown),
                    span: Span { line: 0, col: 0 },
                },
                Symbol {
                    name: "b".to_string(),
                    kind: SymbolKind::Variable(Type::Unknown),
                    span: Span { line: 0, col: 0 },
                },
            ],
            scopes: vec![Scope {
                symbols: HashMap::from([("a".to_string(), 0)]),
            }],

            diagnostics: &mut Diagnostics::new(),
        };

        let result = sem_analyzer.define_symbol(
            "a".to_string(),
            SymbolKind::Variable(Type::Unknown),
            Span { line: 0, col: 0 },
        );

        assert_eq!(result, None);
        assert_eq!(sem_analyzer.diagnostics.num_errors(), 1);
        assert_eq!(
            sem_analyzer.symbols,
            vec![
                Symbol {
                    name: "a".to_string(),
                    kind: SymbolKind::Variable(Type::Unknown),
                    span: Span { line: 0, col: 0 },
                },
                Symbol {
                    name: "b".to_string(),
                    kind: SymbolKind::Variable(Type::Unknown),
                    span: Span { line: 0, col: 0 },
                },
            ]
        );
        assert_eq!(
            sem_analyzer.scopes,
            vec![Scope {
                symbols: HashMap::from([("a".to_string(), 0),])
            },]
        );
    }

    #[test]
    fn enter_exit_scope() {
        let mut diagnostics = Diagnostics::new();
        let mut sem_analyzer = SemAnalyzer::new(Program { seed: None, items: Vec::new() }, &mut diagnostics);

        sem_analyzer.create_scope();

        assert_eq!(
            sem_analyzer.scopes,
            vec![
                Scope {
                    symbols: HashMap::from([])
                },
                Scope {
                    symbols: HashMap::from([])
                }
            ]
        );

        sem_analyzer.exit_scope();

        assert_eq!(
            sem_analyzer.scopes,
            vec![Scope {
                symbols: HashMap::from([])
            },]
        );
    }

    #[test]
    fn resolve_type_tuple() {
        let mut diagnostics = Diagnostics::new();
        let mut sem_analyzer = SemAnalyzer {
            ast: Program { seed: None, items: Vec::new() },
            symbols: vec![Symbol {
                name: "a".to_string(),
                kind: SymbolKind::EntType,
                span: Span { line: 0, col: 0 },
            }],
            scopes: vec![Scope {
                symbols: HashMap::from([("a".to_string(), 0)]),
            }],

            diagnostics: &mut diagnostics,
        };

        let result = sem_analyzer.resolve_type(Type::Tuple(vec![
            Type::Bool,
            Type::Mod(16),
            Type::Custom(Ident::Str {
                val: "a".to_string(),
                span: Span { line: 0, col: 0 },
            }),
        ]));

        assert_eq!(
            result,
            Some(Type::Tuple(vec![
                Type::Bool,
                Type::Mod(16),
                Type::Custom(Ident::Symbol(0)),
            ]))
        );
    }

    #[test]
    fn resolve_let_1() {
        let mut diagnostics = Diagnostics::new();
        let mut sem_analyzer = SemAnalyzer::new(Program { seed: None, items: vec![] }, &mut diagnostics);

        let result = sem_analyzer.resolve_variable(Variable {
            name: Ident::Str {
                val: "a".to_string(),
                span: Span { line: 1, col: 2 },
            },
            expr: Expr::Literal(Literal::Bool(false)),
        });

        assert_eq!(
            result,
            Some(Variable {
                name: Ident::Symbol(0),
                expr: Expr::Literal(Literal::Bool(false)),
            })
        );
        assert_eq!(
            sem_analyzer.symbols,
            vec![Symbol {
                name: "a".to_string(),
                kind: SymbolKind::Variable(Type::Unknown),
                span: Span { line: 1, col: 2 },
            },]
        );
    }

    #[test]
    fn resolve_let_2() {
        // let n = 1;
        // let a = {
        //     let n = n + 1; shadow existing n after using it in expression
        //     n
        // };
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

        let result = sem_analyzer.resolve_variable(Variable {
            name: Ident::Str {
                val: "a".to_string(),
                span: Span { line: 0, col: 0 },
            },
            expr: Expr::Block(BlockExpr {
                statements: vec![Statement::Var(Variable {
                    name: Ident::Str {
                        val: "n".to_string(),
                        span: Span { line: 0, col: 0 },
                    },
                    expr: Expr::Binary(BinaryExpr {
                        left: Box::new(Expr::Ident(Ident::Str {
                            val: "n".to_string(),
                            span: Span { line: 0, col: 0 },
                        })),
                        right: Box::new(Expr::Literal(Literal::Int(1))),
                        op: BinaryOp::Add,
                        op_span: Span { line: 0, col: 0 },
                        expr_type: Type::Unknown,
                    }),
                })],
                expr: Box::new(Expr::Ident(Ident::Str {
                    val: "n".to_string(),
                    span: Span { line: 0, col: 0 },
                })),
                expr_type: Type::Unknown,
            }),
        });

        assert_eq!(
            result,
            Some(Variable {
                name: Ident::Symbol(2),
                expr: Expr::Block(BlockExpr {
                    statements: vec![Statement::Var(Variable {
                        name: Ident::Symbol(1),
                        expr: Expr::Binary(BinaryExpr {
                            left: Box::new(Expr::Ident(Ident::Symbol(0))),
                            right: Box::new(Expr::Literal(Literal::Int(1))),
                            op: BinaryOp::Add,
                            op_span: Span { line: 0, col: 0 },
                            expr_type: Type::Unknown,
                        }),
                    })],
                    expr: Box::new(Expr::Ident(Ident::Symbol(1))),
                    expr_type: Type::Unknown,
                }),
            })
        );
    }

    #[test]
    fn resolve_inline_1() {
        let mut diagnostics = Diagnostics::new();
        let mut sem_analyzer = SemAnalyzer::new(Program { seed: None, items: vec![] }, &mut diagnostics);

        let result = sem_analyzer.resolve_inline(Inline {
            name: Ident::Str {
                val: "add".to_string(),
                span: Span { line: 1, col: 2 },
            },
            params: vec![
                Ident::Str {
                    val: "a".to_string(),
                    span: Span {line: 0, col: 0},
                },
                Ident::Str {
                    val: "b".to_string(),
                    span: Span {line: 0, col: 0},
                },
            ],
            expr: Expr::Binary(BinaryExpr {
                left: Box::new(Expr::Ident(
                    Ident::Str {
                        val: "a".to_string(),
                        span: Span {line: 0, col: 0},
                    },
                )),
                right: Box::new(Expr::Ident(
                    Ident::Str {
                        val: "b".to_string(),
                        span: Span {line: 0, col: 0},
                    },
                )),
                op: BinaryOp::Add,
                op_span: Span { line: 0, col: 0},
                expr_type: Type::Unknown,
            }),
        });

        assert_eq!(
            result,
            Some(())
        );
        assert_eq!(
            sem_analyzer.symbols,
            vec![Symbol {
                name: "add".to_string(),
                kind: SymbolKind::Inline {
                    params: vec!["a".to_string(), "b".to_string()],
                    expr: Box::new(Expr::Binary(BinaryExpr {
                        left: Box::new(Expr::Ident(
                            Ident::Str {
                                val: "a".to_string(),
                                span: Span {line: 0, col: 0},
                            },
                        )),
                        right: Box::new(Expr::Ident(
                            Ident::Str {
                                val: "b".to_string(),
                                span: Span {line: 0, col: 0},
                            },
                        )),
                        op: BinaryOp::Add,
                        op_span: Span { line: 0, col: 0},
                        expr_type: Type::Unknown,
                    })),
                },
                span: Span { line: 1, col: 2 },
            },]
        );
    }

    #[test]
    fn resolve_ent_2() {
        // ent_t COIN = {H, T};
        let mut diagnostics = Diagnostics::new();
        let mut sem_analyzer = SemAnalyzer::new(Program { seed: None, items: vec![] }, &mut diagnostics);

        sem_analyzer.resolve_ent(EntType {
            name: Ident::Str {
                val: "COIN".to_string(),
                span: Span { line: 0, col: 0 },
            },
            members: vec![
                Ident::Str {
                    val: "H".to_string(),
                    span: Span { line: 0, col: 1 },
                },
                Ident::Str {
                    val: "T".to_string(),
                    span: Span { line: 0, col: 2 },
                },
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
                    span: Span { line: 0, col: 1 },
                },
                Symbol {
                    name: "T".to_string(),
                    kind: SymbolKind::EntMember {
                        parent: 0,
                        mapping: 1,
                    },
                    span: Span { line: 0, col: 2 },
                },
            ]
        );
    }

    #[test]
    fn rel_1() {
        // rel_t is_heads (c: COIN) -> Bool = match c {
        //     H => true,
        //     _ => false,
        // };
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
                    span: Span { line: 0, col: 1 },
                },
                Symbol {
                    name: "T".to_string(),
                    kind: SymbolKind::EntMember {
                        parent: 0,
                        mapping: 1,
                    },
                    span: Span { line: 0, col: 2 },
                },
            ],
            scopes: vec![Scope {
                symbols: HashMap::from([
                    ("COIN".to_string(), 0),
                    ("H".to_string(), 1),
                    ("T".to_string(), 2),
                ]),
            }],

            diagnostics: &mut diagnostics,
        };

        let result = sem_analyzer.resolve_rel(RelType {
            name: Ident::Str {
                val: "is_heads".to_string(),
                span: Span { line: 0, col: 3 },
            },
            params: vec![Param {
                name: Ident::Str {
                    val: "c".to_string(),
                    span: Span { line: 0, col: 4 },
                },
                param_type: Type::Custom(Ident::Str {
                    val: "COIN".to_string(),
                    span: Span { line: 0, col: 2 },
                }),
            }],
            return_type: Type::Bool,
            body: Expr::Cases(CasesExpr {
                scrutinee: Box::new(Expr::Ident(Ident::Str {
                    val: "c".to_string(),
                    span: Span { line: 1, col: 4 },
                })),
                arms: vec![
                    CasesExprArm {
                        pattern: vec![SimplePattern::Ident(Ident::Str {
                            val: "H".to_string(),
                            span: Span { line: 1, col: 0 },
                        })],
                        expr: Expr::Literal(Literal::Bool(true)),
                        arm_span: Span { line: 0, col: 0 },
                    },
                    CasesExprArm {
                        pattern: vec![SimplePattern::Default],
                        expr: Expr::Literal(Literal::Bool(false)),
                        arm_span: Span { line: 0, col: 0 },
                    },
                ],
                expr_type: Type::Unknown,
                span: Span { line: 0, col: 0 },
            }),
        });

        assert_eq!(
            result,
            Some(RelType {
                name: Ident::Symbol(3),
                params: vec![Param {
                    name: Ident::Symbol(4),
                    param_type: Type::Custom(Ident::Symbol(0)),
                }],
                return_type: Type::Bool,
                body: Expr::Cases(CasesExpr {
                    scrutinee: Box::new(Expr::Ident(Ident::Symbol(4))),
                    arms: vec![
                        CasesExprArm {
                            pattern: vec![SimplePattern::Ident(Ident::Symbol(1))],
                            expr: Expr::Literal(Literal::Bool(true)),
                            arm_span: Span { line: 0, col: 0 },
                        },
                        CasesExprArm {
                            pattern: vec![SimplePattern::Default],
                            expr: Expr::Literal(Literal::Bool(false)),
                            arm_span: Span { line: 0, col: 0 },
                        }
                    ],
                    expr_type: Type::Unknown,
                    span: Span { line: 0, col: 0 },
                }),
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
                    span: Span { line: 0, col: 1 },
                },
                Symbol {
                    name: "T".to_string(),
                    kind: SymbolKind::EntMember {
                        parent: 0,
                        mapping: 1,
                    },
                    span: Span { line: 0, col: 2 },
                },
                Symbol {
                    name: "is_heads".to_string(),
                    kind: SymbolKind::Rel_t {
                        input_types: vec![],
                        return_type: Type::Unknown,
                        
                    },
                    span: Span { line: 0, col: 3 },
                },
                Symbol {
                    name: "c".to_string(),
                    kind: SymbolKind::Variable(Type::Unknown),
                    span: Span { line: 0, col: 4 },
                },
            ]
        );
        assert_eq!(
            sem_analyzer.scopes,
            vec![Scope {
                symbols: HashMap::from([
                    ("COIN".to_string(), 0),
                    ("H".to_string(), 1),
                    ("T".to_string(), 2),
                    ("is_heads".to_string(), 3),
                ])
            },]
        );
    }

    #[test]
    fn net_1() {
        // net TEST {
        //     input a: Bool;
        //     output b: Float;

        //     init c = 3;

        //     d = REL(a, c);

        //     NET {
        //         A := d,
        //         B := b,
        //     };

        //     let n = 1;
        // }
        let mut diagnostics = Diagnostics::new();
        let mut sem_analyzer = SemAnalyzer {
            ast: Program { seed: None, items: Vec::new() },
            symbols: vec![
                Symbol {
                    name: "REL".to_string(),
                    kind: SymbolKind::Rel_t {
                        input_types: vec![],
                        return_type: Type::Unknown,
                        
                    },
                    span: Span { line: 0, col: 0 },
                },
                Symbol {
                    name: "NET".to_string(),
                    kind: SymbolKind::Net {
                        ports: HashMap::from([
                            (
                                "A".to_string(),
                                NetPort {
                                    symbol: 2,
                                    input: true, // Dont care yet about directions
                                },
                            ),
                            (
                                "B".to_string(),
                                NetPort {
                                    symbol: 3,
                                    input: true,
                                },
                            ),
                        ]),
                        params: HashMap::new(),
                    },
                    span: Span { line: 0, col: 0 },
                },
                Symbol {
                    name: "A".to_string(),
                    kind: SymbolKind::Ent(CompType::Unknown),
                    span: Span { line: 0, col: 0 },
                },
                Symbol {
                    name: "B".to_string(),
                    kind: SymbolKind::Ent(CompType::Unknown),
                    span: Span { line: 0, col: 0 },
                },
            ],
            scopes: vec![Scope {
                symbols: HashMap::from([("REL".to_string(), 0), ("NET".to_string(), 1)]),
            }],

            diagnostics: &mut diagnostics,
        };

        let result = sem_analyzer.resolve_net(Net {
            name: Ident::Str {
                val: "TEST".to_string(),
                span: Span { line: 0, col: 0 },
            },
            items: vec![
                NetItem::Input(InputEnt {
                    param: EntParam {
                        name: Ident::Str {
                            val: "a".to_string(),
                            span: Span { line: 0, col: 0 },
                        },
                        param_type: CompType::Prim(Type::Bool),
                    },
                    span: Span { line: 0, col: 0 },
                }),
                NetItem::Output(OutputEnt {
                    param: EntParam {
                        name: Ident::Str {
                            val: "b".to_string(),
                            span: Span { line: 0, col: 0 },
                        },
                        param_type: CompType::Prim(Type::Float),
                    },
                }),
                NetItem::Init(EntInit {
                    ent: EntRef::Whole(Ident::Str {
                        val: "c".to_string(),
                        span: Span { line: 0, col: 0 },
                    }),
                    val: Expr::Literal(Literal::Int(3)),
                }),
                NetItem::RelInst(RelInst {
                    asignee: EntRef::Whole(Ident::Str {
                        val: "d".to_string(),
                        span: Span { line: 0, col: 0 },
                    }),
                    rel: Ident::Str {
                        val: "REL".to_string(),
                        span: Span { line: 0, col: 0 },
                    },
                    args: vec![
                        EntRef::Whole(Ident::Str {
                            val: "a".to_string(),
                            span: Span { line: 0, col: 0 },
                        }),
                        EntRef::Whole(Ident::Str {
                            val: "c".to_string(),
                            span: Span { line: 0, col: 0 },
                        }),
                    ],
                    delay: Expr::Literal(Literal::Int(1)),
                    span: Span { line: 0, col: 0 },
                }),
                NetItem::NetInst(NetInst {
                    net: Ident::Str {
                        val: "NET".to_string(),
                        span: Span { line: 0, col: 0 },
                    },
                    reassigns: vec![],
                    connections: vec![
                        Connection {
                            port: Ident::Str {
                                val: "A".to_string(),
                                span: Span { line: 0, col: 0 },
                            },
                            ent: EntRef::Whole(Ident::Str {
                                val: "d".to_string(),
                                span: Span { line: 0, col: 0 },
                            }),
                            span: Span { line: 0, col: 0 },
                        },
                        Connection {
                            port: Ident::Str {
                                val: "B".to_string(),
                                span: Span { line: 0, col: 0 },
                            },
                            ent: EntRef::Whole(Ident::Str {
                                val: "b".to_string(),
                                span: Span { line: 0, col: 0 },
                            }),
                            span: Span { line: 0, col: 0 },
                        },
                    ],
                    span: Span{line: 0, col: 0},
                }),
                NetItem::Stmt(Statement::Var(Variable {
                    name: Ident::Str {
                        val: "n".to_string(),
                        span: Span { line: 0, col: 0 },
                    },
                    expr: Expr::Literal(Literal::Int(1)),
                })),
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
                            param_type: CompType::Prim(Type::Bool),
                        },
                        span: Span { line: 0, col: 0 },
                    }),
                    NetItem::Output(OutputEnt {
                        param: EntParam {
                            name: Ident::Symbol(6),
                            param_type: CompType::Prim(Type::Float),
                        },
                    }),
                    NetItem::Init(EntInit {
                        ent: EntRef::Whole(Ident::Symbol(7)),
                        val: Expr::Literal(Literal::Int(3)),
                    }),
                    NetItem::RelInst(RelInst {
                        asignee: EntRef::Whole(Ident::Symbol(8)),
                        rel: Ident::Symbol(0),
                        args: vec![EntRef::Whole(Ident::Symbol(5)), EntRef::Whole(Ident::Symbol(7)),],
                        delay: Expr::Literal(Literal::Int(1)),
                        span: Span { line: 0, col: 0 },
                    }),
                    NetItem::NetInst(NetInst {
                        net: Ident::Symbol(1),
                        reassigns: vec![],
                        connections: vec![
                            Connection {
                                port: Ident::Symbol(2),
                                ent: EntRef::Whole(Ident::Symbol(8)),
                                span: Span { line: 0, col: 0 },
                            },
                            Connection {
                                port: Ident::Symbol(3),
                                ent: EntRef::Whole(Ident::Symbol(6)),
                                span: Span { line: 0, col: 0 },
                            },
                        ],
                        span: Span{line: 0, col: 0},
                    }),
                    NetItem::Stmt(Statement::Var(Variable {
                        name: Ident::Symbol(9),
                        expr: Expr::Literal(Literal::Int(1)),
                    })),
                ],
            })
        );
        assert_eq!(
            sem_analyzer.symbols,
            vec![
                Symbol {
                    name: "REL".to_string(),
                    kind: SymbolKind::Rel_t {
                        input_types: vec![],
                        return_type: Type::Unknown,
                        
                    },
                    span: Span { line: 0, col: 0 },
                },
                Symbol {
                    name: "NET".to_string(),
                    kind: SymbolKind::Net {
                        ports: HashMap::from([
                            (
                                "A".to_string(),
                                NetPort {
                                    symbol: 2,
                                    input: true,
                                }
                            ),
                            (
                                "B".to_string(),
                                NetPort {
                                    symbol: 3,
                                    input: true,
                                }
                            ),
                        ]),
                        params: HashMap::new(),
                    },
                    span: Span { line: 0, col: 0 },
                },
                Symbol {
                    name: "A".to_string(),
                    kind: SymbolKind::Ent(CompType::Unknown),
                    span: Span { line: 0, col: 0 },
                },
                Symbol {
                    name: "B".to_string(),
                    kind: SymbolKind::Ent(CompType::Unknown),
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
                                    input: false,
                                }
                            ),
                        ]),
                        params: HashMap::from([
                            ("n".to_string(), 9),
                        ]),
                    },
                    span: Span { line: 0, col: 0 },
                },
                Symbol {
                    name: "a".to_string(),
                    kind: SymbolKind::Ent(CompType::Unknown),
                    span: Span { line: 0, col: 0 }
                },
                Symbol {
                    name: "b".to_string(),
                    kind: SymbolKind::Ent(CompType::Unknown),
                    span: Span { line: 0, col: 0 }
                },
                Symbol {
                    name: "c".to_string(),
                    kind: SymbolKind::Ent(CompType::Unknown),
                    span: Span { line: 0, col: 0 }
                },
                Symbol {
                    name: "d".to_string(),
                    kind: SymbolKind::Ent(CompType::Unknown),
                    span: Span { line: 0, col: 0 }
                },
                Symbol {
                    name: "n".to_string(),
                    kind: SymbolKind::Variable(Type::Unknown),
                    span: Span { line: 0, col: 0 }
                },
            ]
        );
        assert_eq!(
            sem_analyzer.scopes,
            vec![Scope {
                symbols: HashMap::from([
                    ("REL".to_string(), 0),
                    ("NET".to_string(), 1),
                    ("TEST".to_string(), 4),
                ])
            },]
        );
    }

    #[test]
    fn net_2() {
        // net A {
        //     input a: Int[0:1];
        //     output b: Int[0:1];

        //     for i in [0:1] {
        //         Rel1(a[i]) := b[0];
        //         Rel2(a[i]) := b[1]; 

        //         cases i {
        //             0 : b := c,
        //             _ : a := c,
        //         }
        //     }
        // }
        let mut diagnostics = Diagnostics::new();
        let mut sem_analyzer = SemAnalyzer {
            ast: Program { seed: None, items: Vec::new() },
            symbols: vec![
                Symbol {
                    name: "Rel1".to_string(),
                    kind: SymbolKind::Rel_t {
                        input_types: vec![Type::Int],
                        return_type: Type::Int,
                    },
                    span: Span { line: 0, col: 0 },
                },
                Symbol {
                    name: "Rel2".to_string(),
                    kind: SymbolKind::Rel_t {
                        input_types: vec![Type::Int],
                        return_type: Type::Int,
                    },
                    span: Span { line: 0, col: 0 },
                },
            ],
            scopes: vec![Scope {
                symbols: HashMap::from([
                    ("Rel1".to_string(), 0),
                    ("Rel2".to_string(), 1),
                ]),
            }],

            diagnostics: &mut diagnostics,
        };

        let result = sem_analyzer.resolve_net(Net {
            name: Ident::Str {
                val: "A".to_string(),
                span: Span { line: 0, col: 0 },
            },
            items: vec![
                NetItem::Input(InputEnt {
                    param: EntParam {
                        name: Ident::Str {
                            val: "a".to_string(),
                            span: Span { line: 0, col: 0 },
                        },
                        param_type: CompType::Array(ArrayType {
                            element_type: Box::new(CompType::Prim(Type::Int)),
                            start: Some(Box::new(Expr::Literal(Literal::Int(0)))),
                            end: Some(Box::new(Expr::Literal(Literal::Int(1)))),
                        }),
                    },
                    span: Span { line: 0, col: 0 },
                }),
                NetItem::Output(OutputEnt {
                    param: EntParam {
                        name: Ident::Str {
                            val: "b".to_string(),
                            span: Span { line: 0, col: 0 },
                        },
                        param_type: CompType::Array(ArrayType {
                            element_type: Box::new(CompType::Prim(Type::Int)),
                            start: Some(Box::new(Expr::Literal(Literal::Int(0)))),
                            end: Some(Box::new(Expr::Literal(Literal::Int(1)))),
                        }),
                    },
                }),
                NetItem::For(ForItem {
                    var: Ident::Str {
                        val: "i".to_string(),
                        span: Span { line: 0, col: 0 },
                    },
                    start: Expr::Literal(Literal::Int(0)),
                    end: Expr::Literal(Literal::Int(1)),
                    item: Box::new(NetItem::Block(BlockItem {
                        items: vec![
                            NetItem::RelInst(RelInst {
                                asignee: EntRef::Element(EntArrayElement {
                                    name: Box::new(EntRef::Whole(Ident::Str {
                                        val: "b".to_string(),
                                        span: Span { line: 0, col: 0 },
                                    })),
                                    element: Expr::Literal(Literal::Int(0)),
                                }),
                                rel: Ident::Str {
                                    val: "Rel1".to_string(),
                                    span: Span { line: 0, col: 0 },
                                },
                                args: vec![EntRef::Element(EntArrayElement {
                                    name: Box::new(EntRef::Whole(Ident::Str {
                                        val: "a".to_string(),
                                        span: Span { line: 0, col: 0 },
                                    })),
                                    element: Expr::Ident(Ident::Str {
                                        val: "i".to_string(),
                                        span: Span { line: 0, col: 0 },
                                    }),
                                })],
                                delay: Expr::Literal(Literal::Int(1)),
                                span: Span { line: 0, col: 0 },
                            }),
                            NetItem::RelInst(RelInst {
                                asignee: EntRef::Element(EntArrayElement {
                                    name: Box::new(EntRef::Whole(Ident::Str {
                                        val: "b".to_string(),
                                        span: Span { line: 0, col: 0 },
                                    },)),
                                    element: Expr::Literal(Literal::Int(1)),
                                }),
                                rel: Ident::Str {
                                    val: "Rel2".to_string(),
                                    span: Span { line: 0, col: 0 },
                                },
                                args: vec![EntRef::Element(EntArrayElement {
                                    name: Box::new(EntRef::Whole(Ident::Str {
                                        val: "a".to_string(),
                                        span: Span { line: 0, col: 0 },
                                    },)),
                                    element: Expr::Ident(Ident::Str {
                                        val: "i".to_string(),
                                        span: Span { line: 0, col: 0 },
                                    },),
                                })],
                                delay: Expr::Literal(Literal::Int(1)),
                                span: Span { line: 0, col: 0 },
                            }),
                            NetItem::Cases(CasesItem {
                                scrutinee: Expr::Ident(Ident::Str {
                                    val: "i".to_string(),
                                    span: Span { line: 0, col: 0 },
                                },),
                                arms: vec![
                                    CasesItemArm {
                                        pattern: vec![SimplePattern::Literal(Literal::Int(0))],
                                        item: NetItem::Alias(EntAlias {
                                            left: EntRef::Whole(Ident::Str {
                                                val: "b".to_string(),
                                                span: Span { line: 0, col: 0 },
                                            }),
                                            right: EntRef::Whole(Ident::Str {
                                                val: "c".to_string(),
                                                span: Span { line: 0, col: 0 },
                                            }),
                                            span: Span { line: 0, col: 0 },
                                        }),
                                        arm_span: Span { line: 0, col: 0 },
                                    },
                                    CasesItemArm {
                                        pattern: vec![SimplePattern::Default],
                                        item: NetItem::Alias(EntAlias {
                                            left: EntRef::Whole(Ident::Str {
                                                val: "a".to_string(),
                                                span: Span { line: 0, col: 0 },
                                            }),
                                            right: EntRef::Whole(Ident::Str {
                                                val: "c".to_string(),
                                                span: Span { line: 0, col: 0 },
                                            }),
                                            span: Span { line: 0, col: 0 },
                                        }),
                                        arm_span: Span { line: 0, col: 0 },
                                    },
                                ],
                                span: Span { line: 0, col: 0 },
                            }),
                        ],
                    })),
                    span: Span { line: 0, col: 0 },
                }),
            ],
        });

        assert_eq!(
            result,
            Some(Net {
                name: Ident::Symbol(2),
                items: vec![
                    NetItem::Input(InputEnt {
                        param: EntParam {
                            name: Ident::Symbol(3),
                            param_type: CompType::Array(ArrayType {
                                element_type: Box::new(CompType::Prim(Type::Int)),
                                start: Some(Box::new(Expr::Literal(Literal::Int(0)))),
                                end: Some(Box::new(Expr::Literal(Literal::Int(1)))),
                            }),
                        },
                        span: Span { line: 0, col: 0 },
                    }),
                    NetItem::Output(OutputEnt {
                        param: EntParam {
                            name: Ident::Symbol(4),
                            param_type: CompType::Array(ArrayType {
                                element_type: Box::new(CompType::Prim(Type::Int)),
                                start: Some(Box::new(Expr::Literal(Literal::Int(0)))),
                                end: Some(Box::new(Expr::Literal(Literal::Int(1)))),
                            }),
                        },
                    }),
                    NetItem::For(ForItem {
                        var: Ident::Symbol(5),
                        start: Expr::Literal(Literal::Int(0)),
                        end: Expr::Literal(Literal::Int(1)),
                        item: Box::new(NetItem::Block(BlockItem {
                            items: vec![
                                NetItem::RelInst(RelInst {
                                    asignee: EntRef::Element(EntArrayElement {
                                        name: Box::new(EntRef::Whole(Ident::Symbol(4))),
                                        element: Expr::Literal(Literal::Int(0))
                                    }),
                                    rel: Ident::Symbol(0),
                                    args: vec![EntRef::Element(EntArrayElement {
                                        name: Box::new(EntRef::Whole(Ident::Symbol(3))),
                                        element: Expr::Ident(Ident::Symbol(5)),
                                    })],
                                    delay: Expr::Literal(Literal::Int(1)),
                                    span: Span { line: 0, col: 0 },
                                }),
                                NetItem::RelInst(RelInst {
                                    asignee: EntRef::Element(EntArrayElement {
                                        name: Box::new(EntRef::Whole(Ident::Symbol(4))),
                                        element: Expr::Literal(Literal::Int(1))
                                    }),
                                    rel: Ident::Symbol(1),
                                    args: vec![EntRef::Element(EntArrayElement {
                                        name: Box::new(EntRef::Whole(Ident::Symbol(3))),
                                        element: Expr::Ident(Ident::Symbol(5)),
                                    })],
                                    delay: Expr::Literal(Literal::Int(1)),
                                    span: Span { line: 0, col: 0 },
                                }),
                                NetItem::Cases(CasesItem {
                                    scrutinee: Expr::Ident(Ident::Symbol(5)),
                                    arms: vec![
                                        CasesItemArm {
                                            pattern: vec![SimplePattern::Literal(Literal::Int(0))],
                                            item: NetItem::Alias(EntAlias {
                                                left: EntRef::Whole(Ident::Symbol(4)),
                                                right: EntRef::Whole(Ident::Symbol(6)),
                                                span: Span { line: 0, col: 0 },
                                            }),
                                            arm_span: Span { line: 0, col: 0 },
                                        },
                                        CasesItemArm {
                                            pattern: vec![SimplePattern::Default],
                                            item: NetItem::Alias(EntAlias {
                                                left: EntRef::Whole(Ident::Symbol(3)),
                                                right: EntRef::Whole(Ident::Symbol(7)),
                                                span: Span { line: 0, col: 0 },
                                            }),
                                            arm_span: Span { line: 0, col: 0 },
                                        },
                                    ],
                                    span: Span { line: 0, col: 0 },
                                }),
                            ],
                        })),
                        span: Span { line: 0, col: 0 },
                    }),
                ],
            })
        );

        assert_eq!(diagnostics.num_errors(), 0);
    }

    #[test]
    fn bad_net_1() {
        // net TEST {
        //     input a: Bool;
        //     output b: Float;
        //     init c Int = 3; // Error net member (already reported)

        //     d = REL(a, c); // REL is not defined

        //     NET {
        //         A := d,
        //         B := b, // Net has no port B
        //     };
        // }
        let mut diagnostics = Diagnostics::new();
        let mut sem_analyzer = SemAnalyzer {
            ast: Program { seed: None, items: Vec::new() },
            symbols: vec![
                Symbol {
                    name: "NET".to_string(),
                    kind: SymbolKind::Net {
                        ports: HashMap::from([(
                            "A".to_string(),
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
                    name: "A".to_string(),
                    kind: SymbolKind::Ent(CompType::Prim(Type::Unknown)),
                    span: Span { line: 0, col: 0 },
                },
            ],
            scopes: vec![Scope {
                symbols: HashMap::from([("NET".to_string(), 0)]),
            }],

            diagnostics: &mut diagnostics,
        };

        let result = sem_analyzer.resolve_net(Net {
            name: Ident::Str {
                val: "TEST".to_string(),
                span: Span { line: 0, col: 0 },
            },
            items: vec![
                NetItem::Input(InputEnt {
                    param: EntParam {
                        name: Ident::Str {
                            val: "a".to_string(),
                            span: Span { line: 0, col: 0 },
                        },
                        param_type: CompType::Prim(Type::Bool),
                    },
                    span: Span { line: 0, col: 0 },
                }),
                NetItem::Output(OutputEnt {
                    param: EntParam {
                        name: Ident::Str {
                            val: "b".to_string(),
                            span: Span { line: 0, col: 0 },
                        },
                        param_type: CompType::Prim(Type::Float),
                    },
                }),
                NetItem::Error,
                NetItem::RelInst(RelInst {
                    asignee: EntRef::Whole(Ident::Str {
                        val: "d".to_string(),
                        span: Span { line: 0, col: 0 },
                    }),
                    rel: Ident::Str {
                        val: "REL".to_string(),
                        span: Span { line: 0, col: 0 },
                    },
                    args: vec![
                        EntRef::Whole(Ident::Str {
                            val: "a".to_string(),
                            span: Span { line: 0, col: 0 },
                        }),
                        EntRef::Whole(Ident::Str {
                            val: "c".to_string(),
                            span: Span { line: 0, col: 0 },
                        }),
                    ],
                    delay: Expr::Literal(Literal::Int(1)),
                    span: Span { line: 0, col: 0 },
                }),
                NetItem::NetInst(NetInst {
                    net: Ident::Str {
                        val: "NET".to_string(),
                        span: Span { line: 0, col: 0 },
                    },
                    reassigns: vec![],
                    connections: vec![
                        Connection {
                            port: Ident::Str {
                                val: "A".to_string(),
                                span: Span { line: 0, col: 0 },
                            },
                            ent: EntRef::Whole(Ident::Str {
                                val: "d".to_string(),
                                span: Span { line: 0, col: 0 },
                            }),
                            span: Span { line: 0, col: 0 },
                        },
                        Connection {
                            port: Ident::Str {
                                val: "B".to_string(),
                                span: Span { line: 0, col: 0 },
                            },
                            ent: EntRef::Whole(Ident::Str {
                                val: "b".to_string(),
                                span: Span { line: 0, col: 0 },
                            }),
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
                name: Ident::Symbol(2),
                items: vec![
                    NetItem::Input(InputEnt {
                        param: EntParam {
                            name: Ident::Symbol(3),
                            param_type: CompType::Prim(Type::Bool),
                        },
                        span: Span { line: 0, col: 0 },
                    }),
                    NetItem::Output(OutputEnt {
                        param: EntParam {
                            name: Ident::Symbol(4),
                            param_type: CompType::Prim(Type::Float),
                        },
                    }),
                ],
            })
        );

        diagnostics.debug_print();
        assert_eq!(diagnostics.num_errors(), 2);
    }

    #[test]
    fn bad_net_2() {
        // net A {
        //     input a: Bool;
        //     input b: Bool;

        //     B {
        //         A := a,
        //         A := b, // Connected to same port twice
        //     };
        // }
        let mut diagnostics = Diagnostics::new();
        let mut sem_analyzer = SemAnalyzer {
            ast: Program { seed: None, items: Vec::new() },
            symbols: vec![
                Symbol {
                    name: "B".to_string(),
                    kind: SymbolKind::Net {
                        ports: HashMap::from([(
                            "A".to_string(),
                            NetPort {
                                symbol: 1,
                                input: true, // Dont care yet about directions
                            },
                        )]),
                        params: HashMap::new(),
                    },
                    span: Span { line: 0, col: 0 },
                },
                Symbol {
                    name: "A".to_string(),
                    kind: SymbolKind::Ent(CompType::Prim(Type::Unknown)),
                    span: Span { line: 0, col: 0 },
                },
            ],
            scopes: vec![Scope {
                symbols: HashMap::from([("B".to_string(), 0)]),
            }],

            diagnostics: &mut diagnostics,
        };

        let result = sem_analyzer.resolve_net(Net {
            name: Ident::Str {
                val: "A".to_string(),
                span: Span { line: 0, col: 0 },
            },
            items: vec![
                NetItem::Input(InputEnt {
                    param: EntParam {
                        name: Ident::Str {
                            val: "a".to_string(),
                            span: Span { line: 0, col: 0 },
                        },
                        param_type: CompType::Prim(Type::Bool),
                    },
                    span: Span { line: 0, col: 0 },
                }),
                NetItem::Output(OutputEnt {
                    param: EntParam {
                        name: Ident::Str {
                            val: "b".to_string(),
                            span: Span { line: 0, col: 0 },
                        },
                        param_type: CompType::Prim(Type::Bool),
                    },
                }),
                NetItem::NetInst(NetInst {
                    net: Ident::Str {
                        val: "B".to_string(),
                        span: Span { line: 0, col: 0 },
                    },
                    reassigns: vec![],
                    connections: vec![
                        Connection {
                            port: Ident::Str {
                                val: "A".to_string(),
                                span: Span { line: 0, col: 0 },
                            },
                            ent: EntRef::Whole(Ident::Str {
                                val: "a".to_string(),
                                span: Span { line: 0, col: 0 },
                            }),
                            span: Span { line: 0, col: 0 },
                        },
                        Connection {
                            port: Ident::Str {
                                val: "A".to_string(),
                                span: Span { line: 0, col: 0 },
                            },
                            ent: EntRef::Whole(Ident::Str {
                                val: "b".to_string(),
                                span: Span { line: 0, col: 0 },
                            }),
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
                name: Ident::Symbol(2),
                items: vec![
                    NetItem::Input(InputEnt {
                        param: EntParam {
                            name: Ident::Symbol(3),
                            param_type: CompType::Prim(Type::Bool),
                        },
                        span: Span { line: 0, col: 0 },
                    }),
                    NetItem::Output(OutputEnt {
                        param: EntParam {
                            name: Ident::Symbol(4),
                            param_type: CompType::Prim(Type::Bool),
                        },
                    }),
                ],
            })
        );

        assert_eq!(diagnostics.num_errors(), 1);
    }

    #[test]
    fn bad_net_3() {
        // net A {
        //     input a: Bool;
        //     output a: Bool; // multiple definitions
        // }
        let mut diagnostics = Diagnostics::new();
        let mut sem_analyzer = SemAnalyzer {
            ast: Program { seed: None, items: Vec::new() },
            symbols: vec![
                Symbol {
                    name: "B".to_string(),
                    kind: SymbolKind::Net {
                        ports: HashMap::from([(
                            "A".to_string(),
                            NetPort {
                                symbol: 1,
                                input: true, // Dont care yet about directions
                            },
                        )]),
                        params: HashMap::new(),
                    },
                    span: Span { line: 0, col: 0 },
                },
                Symbol {
                    name: "A".to_string(),
                    kind: SymbolKind::Ent(CompType::Prim(Type::Unknown)),
                    span: Span { line: 0, col: 0 },
                },
            ],
            scopes: vec![Scope {
                symbols: HashMap::from([("B".to_string(), 0)]),
            }],

            diagnostics: &mut diagnostics,
        };

        let result = sem_analyzer.resolve_net(Net {
            name: Ident::Str {
                val: "A".to_string(),
                span: Span { line: 0, col: 0 },
            },
            items: vec![
                NetItem::Input(InputEnt {
                    param: EntParam {
                        name: Ident::Str {
                            val: "a".to_string(),
                            span: Span { line: 0, col: 0 },
                        },
                        param_type: CompType::Prim(Type::Bool),
                    },
                    span: Span { line: 0, col: 0 },
                }),
                NetItem::Output(OutputEnt {
                    param: EntParam {
                        name: Ident::Str {
                            val: "a".to_string(),
                            span: Span { line: 0, col: 0 },
                        },
                        param_type: CompType::Prim(Type::Bool),
                    },
                }),
            ],
        });

        assert_eq!(
            result,
            Some(Net {
                name: Ident::Symbol(2),
                items: vec![
                    NetItem::Input(InputEnt {
                        param: EntParam {
                            name: Ident::Symbol(3),
                            param_type: CompType::Prim(Type::Bool),
                        },
                        span: Span { line: 0, col: 0 },
                    }),
                ],
            })
        );

        assert_eq!(diagnostics.num_errors(), 1);
    }

    #[test]
    fn bad_net_4() {
        // net A {
        //     input a: Int[0:1];
        //     output b: Int[0:1];

        //     for i in [0:1]
        //         Rel1(a[i]) := b[0];
        //         Rel2(a[i]) := b[1]; // for item only captures Rel1 (no block item)
        // }
        let mut diagnostics = Diagnostics::new();
        let mut sem_analyzer = SemAnalyzer {
            ast: Program { seed: None, items: Vec::new() },
            symbols: vec![
                Symbol {
                    name: "Rel1".to_string(),
                    kind: SymbolKind::Rel_t {
                        input_types: vec![Type::Int],
                        return_type: Type::Int,
                    },
                    span: Span { line: 0, col: 0 },
                },
                Symbol {
                    name: "Rel2".to_string(),
                    kind: SymbolKind::Rel_t {
                        input_types: vec![Type::Int],
                        return_type: Type::Int,
                    },
                    span: Span { line: 0, col: 0 },
                },
            ],
            scopes: vec![Scope {
                symbols: HashMap::from([
                    ("Rel1".to_string(), 0),
                    ("Rel2".to_string(), 1),
                ]),
            }],

            diagnostics: &mut diagnostics,
        };

        let result = sem_analyzer.resolve_net(Net {
            name: Ident::Str {
                val: "A".to_string(),
                span: Span { line: 0, col: 0 },
            },
            items: vec![
                NetItem::Input(InputEnt {
                    param: EntParam {
                        name: Ident::Str {
                            val: "a".to_string(),
                            span: Span { line: 0, col: 0 },
                        },
                        param_type: CompType::Array(ArrayType {
                            element_type: Box::new(CompType::Prim(Type::Int)),
                            start: Some(Box::new(Expr::Literal(Literal::Int(0)))),
                            end: Some(Box::new(Expr::Literal(Literal::Int(1)))),
                        }),
                    },
                    span: Span { line: 0, col: 0 },
                }),
                NetItem::Output(OutputEnt {
                    param: EntParam {
                        name: Ident::Str {
                            val: "b".to_string(),
                            span: Span { line: 0, col: 0 },
                        },
                        param_type: CompType::Array(ArrayType {
                            element_type: Box::new(CompType::Prim(Type::Int)),
                            start: Some(Box::new(Expr::Literal(Literal::Int(0)))),
                            end: Some(Box::new(Expr::Literal(Literal::Int(1)))),
                        }),
                    },
                }),
                NetItem::For(ForItem {
                    var: Ident::Str {
                        val: "i".to_string(),
                        span: Span { line: 0, col: 0 },
                    },
                    start: Expr::Literal(Literal::Int(0)),
                    end: Expr::Literal(Literal::Int(1)),
                    item: Box::new(NetItem::RelInst(RelInst {
                        asignee: EntRef::Element(EntArrayElement {
                            name: Box::new(EntRef::Whole(Ident::Str {
                                val: "b".to_string(),
                                span: Span { line: 0, col: 0 },
                            })),
                            element: Expr::Literal(Literal::Int(0)),
                        }),
                        rel: Ident::Str {
                            val: "Rel1".to_string(),
                            span: Span { line: 0, col: 0 },
                        },
                        args: vec![EntRef::Element(EntArrayElement {
                            name: Box::new(EntRef::Whole(Ident::Str {
                                val: "a".to_string(),
                                span: Span { line: 0, col: 0 },
                            })),
                            element: Expr::Ident(Ident::Str {
                                val: "i".to_string(),
                                span: Span { line: 0, col: 0 },
                            }),
                        })],
                        delay: Expr::Literal(Literal::Int(1)),
                        span: Span { line: 0, col: 0 },
                    })),
                    span: Span { line: 0, col: 0 },
                }),
                NetItem::RelInst(RelInst {
                    asignee: EntRef::Element(EntArrayElement {
                        name: Box::new(EntRef::Whole(Ident::Str {
                            val: "b".to_string(),
                            span: Span { line: 0, col: 0 },
                        },)),
                        element: Expr::Literal(Literal::Int(1)),
                    }),
                    rel: Ident::Str {
                        val: "Rel2".to_string(),
                        span: Span { line: 0, col: 0 },
                    },
                    args: vec![EntRef::Element(EntArrayElement {
                        name: Box::new(EntRef::Whole(Ident::Str {
                            val: "a".to_string(),
                            span: Span { line: 0, col: 0 },
                        },)),
                        element: Expr::Ident(Ident::Str {
                            val: "i".to_string(),
                            span: Span { line: 0, col: 0 },
                        },),
                    })],
                    delay: Expr::Literal(Literal::Int(1)),
                    span: Span { line: 0, col: 0 },
                }),
            ],
        });

        assert_eq!(
            result,
            Some(Net {
                name: Ident::Symbol(2),
                items: vec![
                    NetItem::Input(InputEnt {
                        param: EntParam {
                            name: Ident::Symbol(3),
                            param_type: CompType::Array(ArrayType {
                                element_type: Box::new(CompType::Prim(Type::Int)),
                                start: Some(Box::new(Expr::Literal(Literal::Int(0)))),
                                end: Some(Box::new(Expr::Literal(Literal::Int(1)))),
                            }),
                        },
                        span: Span { line: 0, col: 0 },
                    }),
                    NetItem::Output(OutputEnt {
                        param: EntParam {
                            name: Ident::Symbol(4),
                            param_type: CompType::Array(ArrayType {
                                element_type: Box::new(CompType::Prim(Type::Int)),
                                start: Some(Box::new(Expr::Literal(Literal::Int(0)))),
                                end: Some(Box::new(Expr::Literal(Literal::Int(1)))),
                            }),
                        },
                    }),
                    NetItem::For(ForItem {
                        var: Ident::Symbol(5),
                        start: Expr::Literal(Literal::Int(0)),
                        end: Expr::Literal(Literal::Int(1)),
                        item: Box::new(NetItem::RelInst(RelInst {
                            asignee: EntRef::Element(EntArrayElement {
                                name: Box::new(EntRef::Whole(Ident::Symbol(4))),
                                element: Expr::Literal(Literal::Int(0))
                            }),
                            rel: Ident::Symbol(0),
                            args: vec![EntRef::Element(EntArrayElement {
                                name: Box::new(EntRef::Whole(Ident::Symbol(3))),
                                element: Expr::Ident(Ident::Symbol(5)),
                            })],
                            delay: Expr::Literal(Literal::Int(1)),
                            span: Span { line: 0, col: 0 },
                        })),
                        span: Span { line: 0, col: 0 },
                    }),
                    NetItem::RelInst(RelInst {
                        asignee: EntRef::Element(EntArrayElement {
                            name: Box::new(EntRef::Whole(Ident::Symbol(4))),
                            element: Expr::Literal(Literal::Int(1))
                        }),
                        rel: Ident::Symbol(1),
                        args: vec![EntRef::Element(EntArrayElement {
                            name: Box::new(EntRef::Whole(Ident::Symbol(3))),
                            element: Expr::Error,
                        })],
                        delay: Expr::Literal(Literal::Int(1)),
                        span: Span { line: 0, col: 0 },
                    }),
                ],
            })
        );

        assert_eq!(diagnostics.num_errors(), 1);
    }

    #[test]
    fn ent_ref() {
        // ent[a:4][b+3]
        let mut diagnostics = Diagnostics::new();
        let mut sem_analyzer = SemAnalyzer {
            ast: Program { seed: None, items: Vec::new() },
            symbols: vec![
                Symbol {
                    name: "a".to_string(),
                    kind: SymbolKind::Variable(Type::Unknown),
                    span: Span { line: 0, col: 0 },
                },
                Symbol {
                    name: "b".to_string(),
                    kind: SymbolKind::Variable(Type::Unknown),
                    span: Span { line: 0, col: 0 },
                },
            ],
            scopes: vec![Scope {
                symbols: HashMap::from([("a".to_string(), 0), ("b".to_string(), 1)]),
            }],

            diagnostics: &mut diagnostics,
        };

        let result = sem_analyzer.resolve_ent_ref(EntRef::Element(EntArrayElement {
            name: Box::new(EntRef::Slice(EntArraySlice {
                name: Box::new(EntRef::Whole(Ident::Str {
                    val: "ent".to_string(),
                    span: Span {line: 0, col: 0},
                })),
                start: Expr::Ident(Ident::Str {
                    val: "a".to_string(),
                    span: Span {line: 0, col: 0},
                }),
                end: Expr::Literal(Literal::Int(4)),
            })),
            element: Expr::Binary(BinaryExpr {
                left: Box::new(Expr::Ident(Ident::Str {
                    val: "b".to_string(),
                    span: Span {line: 0, col: 0},
                })),
                right: Box::new(Expr::Literal(Literal::Int(3))),
                op: BinaryOp::Add,
                op_span: Span {line: 0, col: 0},
                expr_type: Type::Unknown,
            }),
        }));

        assert_eq!(
            result,
            Some(EntRef::Element(EntArrayElement {
                name: Box::new(EntRef::Slice(EntArraySlice {
                    name: Box::new(EntRef::Whole(Ident::Symbol(2))),
                    start: Expr::Ident(Ident::Symbol(0)),
                    end: Expr::Literal(Literal::Int(4)),
                })),
                element: Expr::Binary(BinaryExpr {
                    left: Box::new(Expr::Ident(Ident::Symbol(1))),
                    right: Box::new(Expr::Literal(Literal::Int(3))),
                    op: BinaryOp::Add,
                    op_span: Span {line: 0, col: 0},
                    expr_type: Type::Unknown,
                }),
            }))
        );
    }

    #[test]
    fn program_1() {
        let mut diagnostics = Diagnostics::new();

        let tokens = Lexer::new(
            "
let n = {
    let a = 1;
    a+1
};

ent_t SINGLE = {A};

rel_t ADD (b: Int) -> Int = n + b;

net FIRST {
    let delay = 1;

    input a: Int;
    output q: Int;

    ADD(a) := q @ delay;
}

net SECOND {
    input a: SINGLE;
    output c: SINGLE;

    FIRST {
        delay = 2,
        a := a,
        q := c,
    };
}
        ",
            &mut diagnostics,
        )
        .tokenize();

        let program = Parser::new(tokens, &mut diagnostics).parse();

        let mut sem_analyzer = SemAnalyzer::new(program, &mut diagnostics);

        sem_analyzer.resolve_names();

        assert_eq!(
            sem_analyzer.symbols,
            vec![
                Symbol {
                    name: "a".to_string(),
                    kind: SymbolKind::Variable(Type::Unknown),
                    span: Span { line: 3, col: 9 },
                },
                Symbol {
                    name: "n".to_string(),
                    kind: SymbolKind::Variable(Type::Unknown),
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
                        input_types: vec![],
                        return_type: Type::Unknown,
                        
                    },
                    span: Span { line: 9, col: 7 },
                },
                Symbol {
                    name: "b".to_string(),
                    kind: SymbolKind::Variable(Type::Unknown),
                    span: Span { line: 9, col: 12 },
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
                            ("delay".to_string(), 7),
                        ]),
                    },
                    span: Span { line: 11, col: 5 },
                },
                Symbol {
                    name: "delay".to_string(),
                    kind: SymbolKind::Variable(Type::Unknown),
                    span: Span { line: 12, col: 9 },
                },
                Symbol {
                    name: "a".to_string(),
                    kind: SymbolKind::Ent(CompType::Unknown),
                    span: Span { line: 14, col: 11 },
                },
                Symbol {
                    name: "q".to_string(),
                    kind: SymbolKind::Ent(CompType::Unknown),
                    span: Span { line: 15, col: 12 },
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
                    span: Span { line: 20, col: 5 },
                },
                Symbol {
                    name: "a".to_string(),
                    kind: SymbolKind::Ent(CompType::Unknown),
                    span: Span { line: 21, col: 11 },
                },
                Symbol {
                    name: "c".to_string(),
                    kind: SymbolKind::Ent(CompType::Unknown),
                    span: Span { line: 22, col: 12 },
                },
            ]
        );
        assert_eq!(
            sem_analyzer.ast,
            Program {
                seed: None, 
                items: vec![
                    Item::Stmt(Statement::Var(Variable {
                        name: Ident::Symbol(1),
                        expr: Expr::Block(BlockExpr {
                            statements: vec![Statement::Var(Variable {
                                name: Ident::Symbol(0),
                                expr: Expr::Literal(Literal::Int(1)),
                            })],
                            expr: Box::new(Expr::Binary(BinaryExpr {
                                left: Box::new(Expr::Ident(Ident::Symbol(0))),
                                op: BinaryOp::Add,
                                right: Box::new(Expr::Literal(Literal::Int(1))),
                                op_span: Span { line: 4, col: 6 },
                                expr_type: Type::Unknown,
                            })),
                            expr_type: Type::Unknown,
                        }),
                    })),
                    Item::Rel(RelType {
                        name: Ident::Symbol(4),
                        params: vec![Param {
                            name: Ident::Symbol(5),
                            param_type: Type::Int,
                        },],
                        return_type: Type::Int,
                        body: Expr::Binary(BinaryExpr {
                            left: Box::new(Expr::Ident(Ident::Symbol(1))),
                            op: BinaryOp::Add,
                            right: Box::new(Expr::Ident(Ident::Symbol(5))),
                            op_span: Span { line: 9, col: 31 },
                            expr_type: Type::Unknown,
                        }),
                    }),
                    Item::Net(Net {
                        name: Ident::Symbol(6),
                        items: vec![
                            NetItem::Stmt(Statement::Var(Variable {
                                name: Ident::Symbol(7),
                                expr: Expr::Literal(Literal::Int(1)),
                            })),
                            NetItem::Input(InputEnt {
                                param: EntParam {
                                    name: Ident::Symbol(8),
                                    param_type: CompType::Prim(Type::Int),
                                },
                                span: Span { line: 14, col: 5 },
                            }),
                            NetItem::Output(OutputEnt {
                                param: EntParam {
                                    name: Ident::Symbol(9),
                                    param_type: CompType::Prim(Type::Int),
                                },
                            }),
                            NetItem::RelInst(RelInst {
                                asignee: EntRef::Whole(Ident::Symbol(9)),
                                rel: Ident::Symbol(4),
                                args: vec![EntRef::Whole(Ident::Symbol(8)),],
                                delay: Expr::Ident(Ident::Symbol(7)),
                                span: Span { line: 17, col: 5 },
                            }),
                        ],
                    }),
                    Item::Net(Net {
                        name: Ident::Symbol(10),
                        items: vec![
                            NetItem::Input(InputEnt {
                                param: EntParam {
                                    name: Ident::Symbol(11),
                                    param_type: CompType::Prim(Type::Custom(Ident::Symbol(2))),
                                },
                                span: Span { line: 21, col: 5 },
                            }),
                            NetItem::Output(OutputEnt {
                                param: EntParam {
                                    name: Ident::Symbol(12),
                                    param_type: CompType::Prim(Type::Custom(Ident::Symbol(2))),
                                },
                            }),
                            NetItem::NetInst(NetInst {
                                net: Ident::Symbol(6),
                                reassigns: vec![
                                    Reassign {
                                        name: Ident::Symbol(7),
                                        expr: Expr::Literal(Literal::Int(2)),
                                        span: Span { line: 25, col: 15 },
                                    }
                                ],
                                connections: vec![
                                    Connection {
                                        port: Ident::Symbol(8),
                                        ent: EntRef::Whole(Ident::Symbol(11)),
                                        span: Span { line: 26, col: 11 },
                                    },
                                    Connection {
                                        port: Ident::Symbol(9),
                                        ent: EntRef::Whole(Ident::Symbol(12)),
                                        span: Span { line: 27, col: 11 },
                                    },
                                ],
                                span: Span{line: 24, col: 5},
                            }),
                        ],
                    })
                ]
            }
        );
    }

    #[test]
    fn test_program_2() {
        let mut diagnostics = Diagnostics::new();

        let tokens = Lexer::new(
            "
seed 10

let First(a, b) = a*b;

let Second(a, b, c) = {
    let temp = First(a, b+1);

    First(temp, c)
};

let n = First(1, Second(2, 3, 4));
        ",
            &mut diagnostics,
        )
        .tokenize();

        let program = Parser::new(tokens, &mut diagnostics).parse();

        let mut sem_analyzer = SemAnalyzer::new(program, &mut diagnostics);

        sem_analyzer.resolve_names();

        assert_eq!(sem_analyzer.symbols, vec![
            Symbol {
                name: "First".to_string(),
                kind: SymbolKind::Inline {
                    params: vec![
                        "a".to_string(),
                        "b".to_string(),
                    ],
                    expr: Box::new(Expr::Binary(BinaryExpr {
                        left: Box::new(Expr::Ident(Ident::Str {val: "a".to_string(), span: Span{line: 4, col: 19}})),
                        right: Box::new(Expr::Ident(Ident::Str {val: "b".to_string(), span: Span{line: 4, col: 21}})),
                        op: BinaryOp::Mul,
                        op_span: Span{line: 4, col: 20},
                        expr_type: Type::Unknown,
                    })),
                },
                span: Span{line: 4, col: 5},
            },
            Symbol {
                name: "Second".to_string(),
                kind: SymbolKind::Inline {
                    params: vec![
                        "a".to_string(),
                        "b".to_string(),
                        "c".to_string(),
                    ],
                    expr: Box::new(Expr::Block(BlockExpr {
                        statements: vec![
                            Statement::Var(Variable {
                                name: Ident::Str {
                                    val: "temp".to_string(),
                                    span: Span{line: 7, col: 9},
                                },
                                expr: Expr::Call(InlineCall {
                                    name: Ident::Str {
                                        val: "First".to_string(),
                                        span: Span{line: 7, col: 16},
                                    },
                                    args: vec![
                                        Expr::Ident(Ident::Str {val: "a".to_string(), span: Span{line: 7, col: 22}}),
                                        Expr::Binary(BinaryExpr {
                                            left: Box::new(Expr::Ident(Ident::Str {val: "b".to_string(), span: Span{line: 7, col: 25}})),
                                            right: Box::new(Expr::Literal(Literal::Int(1))),
                                            op: BinaryOp::Add,
                                            op_span: Span{line: 7, col: 26},
                                            expr_type: Type::Unknown,
                                        }),
                                    ],
                                    span: Span {line: 7, col: 16}
                                }),
                            }),
                        ],
                        expr: Box::new(Expr::Call(InlineCall {
                            name: Ident::Str {
                                val: "First".to_string(),
                                span: Span {line: 9, col: 5}
                            },
                            args: vec![
                                Expr::Ident(Ident::Str {val: "temp".to_string(), span: Span {line: 9, col: 11}}),
                                Expr::Ident(Ident::Str {val: "c".to_string(), span: Span {line: 9, col: 17}})
                            ],
                            span: Span{line: 9, col: 5},
                        })),
                        expr_type: Type::Unknown
                    })),
                },
                span: Span{line: 6, col: 5},
            },
            Symbol {
                name: "a".to_string(),
                kind: SymbolKind::Variable(Type::Unknown),
                span: Span {line: 12, col: 9},
            },
            Symbol {
                name: "a".to_string(),
                kind: SymbolKind::Variable(Type::Unknown),
                span: Span {line: 12, col: 18},
            },
            Symbol {
                name: "b".to_string(),
                kind: SymbolKind::Variable(Type::Unknown),
                span: Span {line: 12, col: 18},
            },
            Symbol {
                name: "c".to_string(),
                kind: SymbolKind::Variable(Type::Unknown),
                span: Span {line: 12, col: 18},
            },
            Symbol {
                name: "a".to_string(),
                kind: SymbolKind::Variable(Type::Unknown),
                span: Span {line: 12, col: 18},
            },
            Symbol {
                name: "b".to_string(),
                kind: SymbolKind::Variable(Type::Unknown),
                span: Span {line: 12, col: 18},
            },
            Symbol {
                name: "temp".to_string(),
                kind: SymbolKind::Variable(Type::Unknown),
                span: Span {line: 12, col: 18},
            },
            Symbol {
                name: "a".to_string(),
                kind: SymbolKind::Variable(Type::Unknown),
                span: Span {line: 12, col: 18},
            },
            Symbol {
                name: "b".to_string(),
                kind: SymbolKind::Variable(Type::Unknown),
                span: Span {line: 12, col: 18},
            },
            Symbol {
                name: "b".to_string(),
                kind: SymbolKind::Variable(Type::Unknown),
                span: Span {line: 12, col: 9},
            },
            Symbol {
                name: "n".to_string(),
                kind: SymbolKind::Variable(Type::Unknown),
                span: Span {line: 12, col: 5},
            },
        ]);
        assert_eq!(sem_analyzer.ast, Program {
            seed: Some(10),
            items: vec![
                Item::Stmt(Statement::Var(Variable {
                    name: Ident::Symbol(12),
                    expr: Expr::Block(BlockExpr {
                        statements: vec![
                            Statement::Var(Variable {
                                name: Ident::Symbol(2),
                                expr: Expr::Literal(Literal::Int(1)),
                            }),
                            Statement::Var(Variable {
                                name: Ident::Symbol(11),
                                expr: Expr::Block(BlockExpr {
                                    statements: vec![
                                        Statement::Var(Variable {
                                            name: Ident::Symbol(3),
                                            expr: Expr::Literal(Literal::Int(2)),
                                        }),
                                        Statement::Var(Variable {
                                            name: Ident::Symbol(4),
                                            expr: Expr::Literal(Literal::Int(3)),
                                        }),
                                        Statement::Var(Variable {
                                            name: Ident::Symbol(5),
                                            expr: Expr::Literal(Literal::Int(4)),
                                        }),
                                    ],
                                    expr: Box::new(Expr::Block(BlockExpr {
                                        statements: vec![
                                            Statement::Var(Variable { // let temp = ...
                                                name: Ident::Symbol(8),
                                                expr: Expr::Block(BlockExpr {
                                                    statements: vec![
                                                        Statement::Var(Variable {
                                                            name: Ident::Symbol(6),
                                                            expr: Expr::Ident(Ident::Symbol(3)),
                                                        }),
                                                        Statement::Var(Variable {
                                                            name: Ident::Symbol(7),
                                                            expr: Expr::Binary(BinaryExpr {
                                                                left: Box::new(Expr::Ident(Ident::Symbol(4))),
                                                                right: Box::new(Expr::Literal(Literal::Int(1))),
                                                                op: BinaryOp::Add,
                                                                op_span: Span{line: 12, col: 18},
                                                                expr_type: Type::Unknown,
                                                            }),
                                                        }),
                                                    ],
                                                    expr: Box::new(Expr::Binary(BinaryExpr {
                                                        left: Box::new(Expr::Ident(Ident::Symbol(6))),
                                                        right: Box::new(Expr::Ident(Ident::Symbol(7))),
                                                        op: BinaryOp::Mul,
                                                        op_span: Span {line: 12, col: 18},
                                                        expr_type: Type::Unknown,
                                                    })),
                                                    expr_type: Type::Unknown,
                                                }),
                                            }),
                                        ],
                                        expr: Box::new(Expr::Block(BlockExpr {
                                            statements: vec![
                                                Statement::Var(Variable {
                                                    name: Ident::Symbol(9),
                                                    expr: Expr::Ident(Ident::Symbol(8)),
                                                }),
                                                Statement::Var(Variable {
                                                    name: Ident::Symbol(10),
                                                    expr: Expr::Ident(Ident::Symbol(5)),
                                                }),
                                            ],
                                            expr: Box::new(Expr::Binary(BinaryExpr {
                                                left: Box::new(Expr::Ident(Ident::Symbol(9))),
                                                right: Box::new(Expr::Ident(Ident::Symbol(10))),
                                                op: BinaryOp::Mul,
                                                op_span: Span {line: 12, col: 18},
                                                expr_type: Type::Unknown,
                                            })),
                                            expr_type: Type::Unknown,
                                        })),
                                        expr_type: Type::Unknown,
                                    })),
                                    expr_type: Type::Unknown,
                                }),
                            }),
                        ],
                        expr: Box::new(Expr::Binary(BinaryExpr {
                            left: Box::new(Expr::Ident(Ident::Symbol(2))),
                            right: Box::new(Expr::Ident(Ident::Symbol(11))),
                            op: BinaryOp::Mul,
                            op_span: Span {line: 12, col: 9},
                            expr_type: Type::Unknown,
                        })),
                        expr_type: Type::Unknown,
                    })
                })),
            ],
        });
    }
}
