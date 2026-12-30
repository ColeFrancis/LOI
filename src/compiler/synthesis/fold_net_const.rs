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

//! # fold_net_const
//!
//! handles folding of net constants on a net-by-net basis
//!
//! ## Invariants
//!
//! Author: Cole Francis



// fn fold_net(&mut self, mut net_t: Net) -> Net {
//     for item in &mut net_t.items {
//         match item {
//             NetItem::Stmt(statement) => {
//                 *statement = match std::mem::replace(statement, Statement::Error) {
//                     Statement::Var(var) => self.fold_variable(var, false).map(Statement::Var).unwrap_or(Statement::Error),

//                     _ => Statement::Error,
//                 };
//             }

//             NetItem::Input(input) => {
//                 let Ident::Symbol(ent_id) = input.param.name else {
//                     unreachable!("names should be resolved");
//                 };

//                 let owned_type = match &mut self.symbols[ent_id].kind {
//                     SymbolKind::Ent(ent_type) => {
//                         std::mem::replace(ent_type, CompType::Unknown)
//                     }
//                     _ => unreachable!("Should be ent symbol"),
//                 };

//                 let folded_type = self.fold_comp_type(owned_type);

//                 match &mut self.symbols[ent_id].kind {
//                     SymbolKind::Ent(ent_type) => *ent_type = folded_type,
//                     _ => unreachable!("Should be ent symbol"),
//                 }
//             }

//             NetItem::Output(output) => {
//                 let Ident::Symbol(ent_id) = output.param.name else {
//                     unreachable!("names should be resolved");
//                 };

//                 let owned_type = match &mut self.symbols[ent_id].kind {
//                     SymbolKind::Ent(ent_type) => {
//                         std::mem::replace(ent_type, CompType::Unknown)
//                     }
//                     _ => unreachable!("Should be ent symbol"),
//                 };

//                 let folded_type = self.fold_comp_type(owned_type);

//                 match &mut self.symbols[ent_id].kind {
//                     SymbolKind::Ent(ent_type) => *ent_type = folded_type,
//                     _ => unreachable!("Should be ent symbol"),
//                 }
//             }

//             NetItem::Init(ent_init) => {
//                 let owned_ent = std::mem::replace(&mut ent_init.ent, EntRef::Error);

//                 ent_init.ent = self.fold_ent_ref(owned_ent, true);

//                 let owned_expr = std::mem::replace(&mut ent_init.val, Expr::Error);

//                 ent_init.val = self.fold_expr(owned_expr, true);
//             }

//             NetItem::Alias(ent_alias) => {
//                 let owned_left = std::mem::replace(&mut ent_alias.left, EntRef::Error);
//                 let owned_right = std::mem::replace(&mut ent_alias.right, EntRef::Error);

//                 ent_alias.left = self.fold_ent_ref(owned_left, true);
//                 ent_alias.right = self.fold_ent_ref(owned_right, true);
//             }

//             NetItem::RelInst(rel_inst) => {
//                 let owned_asignee = std::mem::replace(&mut rel_inst.asignee, EntRef::Error);
//                 rel_inst.asignee = self.fold_ent_ref(owned_asignee, true);

//                 for arg in &mut rel_inst.args {
//                     let owned_arg = std::mem::replace(arg, EntRef::Error);
//                     *arg = self.fold_ent_ref(owned_arg, true);
//                 }

//                 let owned_expr = std::mem::replace(&mut rel_inst.delay, Expr::Error);

//                 // Do not fold samples as these are evaluated upon the instantiation of a net
//                 rel_inst.delay = self.fold_expr(owned_expr, true);
//             }

//             NetItem::NetInst(net_inst) => {
//                 for reassign in &mut net_inst.reassigns {
//                     let owned_expr = std::mem::replace(&mut reassign.expr, Expr::Error);

//                     reassign.expr = self.fold_expr(owned_expr, true);
//                 }

//                 for connection in &mut net_inst.connections {
//                     let owned_ent = std::mem::replace(&mut connection.ent, EntRef::Error);
//                     connection.ent = self.fold_ent_ref(owned_ent, true);
//                 }
//             }

//             _ => {}
//         }
//     }
//     net_t
// }

// fn fold_comp_type(&mut self, ty: CompType) -> CompType {
//     match ty {
//         CompType::Array(mut array) => {
//             array.element_type = Box::new(
//                 self.fold_comp_type(*array.element_type)
//             );

//             if let Some(start) = array.start {
//                 array.start = Some(Box::new(self.fold_expr(*start, true)));
//             }

//             if let Some(end) = array.end {
//                 array.end = Some(Box::new(self.fold_expr(*end, true)));
//             }

//             CompType::Array(array)
//         }

//         // Types without expressions or nested types don't need folding.
//         ty => ty,
//     }
// }

// fn fold_ent_ref(&mut self, ent_ref: EntRef, only_deterministic: bool) -> EntRef {
//     match ent_ref {
//         EntRef::Whole(ident) => EntRef::Whole(ident),

//         EntRef::Slice(mut slice) => {
//             slice.start = self.fold_expr(slice.start, only_deterministic);
//             slice.end = self.fold_expr(slice.end, only_deterministic);

//             EntRef::Slice(slice)
//         }

//         EntRef::Element(mut element) => {
//             element.element = self.fold_expr(element.element, only_deterministic);

//             EntRef::Element(element)
//         }

//         EntRef::Error => EntRef::Error,
//     }
// }