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

//! # ast
//!
//! Holds the structures used in creating the ast
//!
//! ## Invariants
//!
//! - Grammar shall be obeyed. It is the source of truth.
//!
//! Author: Cole Francis

use super::symbol::SymbolId;
use super::types::{Type, CompType};
use crate::compiler::error_handling::span::Span;

#[derive(PartialEq, Debug)]
pub struct Program {
    pub seed: Option<u64>, // seed for random number generators
    pub items: Vec<Item>,
}

#[derive(PartialEq, Debug)]
pub enum Item {
    Seed { val: u64, span: Span },
    Stmt(Statement),
    Ent(EntType),
    Rel(RelType),
    Net(Net),
    Error,
}

////////////////////////////////////////////////////////////////////////////////
/// Common AST elements
////////////////////////////////////////////////////////////////////////////////

#[derive(PartialEq, Debug, Clone)]
pub enum Ident {
    Str { val: String, span: Span },
    Symbol(SymbolId),
}

#[derive(PartialEq, Debug, Clone)]
pub enum Expr {
    Literal(Literal),
    Ident(Ident),
    Rand(Rand),
    Call(InlineCall),
    Unary(UnaryExpr),
    Binary(BinaryExpr),
    Tuple(Vec<Expr>),
    Block(BlockExpr),
    Cases(CasesExpr),
    Sample(SampleExpr),
    Error,
}

#[derive(PartialEq, Debug, Clone, Copy, PartialOrd)]
pub enum Literal {
    Bool(bool),
    Int(i64),
    Float(f64),
    Complex(f32, f32),
}

#[derive(PartialEq, Debug, Clone)]
pub enum Rand {
    Normal,
    Uniform,
}

#[derive(PartialEq, Debug, Clone)]
pub struct InlineCall {
    pub name: Ident,
    pub args: Vec<Expr>,
    pub span: Span,
}

#[derive(PartialEq, Debug, Clone)]
pub struct UnaryExpr {
    pub expr: Box<Expr>,
    pub op: UnaryOp,
    pub op_span: Span,
    pub expr_type: Type,
}

#[derive(PartialEq, Debug, Clone, Copy)]
pub enum UnaryOp {
    Neg,    // -
    BitNot, // ~
    Exp,    // exp()
    Ln,     // ln()
    Floor,  // floor()
    Abs,    // abs()
    Arg,    // arg()
    Real,   // real()
    Imag,   // imag()
    Conj,   // conj()
}

#[derive(PartialEq, Debug, Clone)]
pub struct BinaryExpr {
    pub left: Box<Expr>,
    pub right: Box<Expr>,
    pub op: BinaryOp,
    pub op_span: Span,
    pub expr_type: Type,
}

#[derive(PartialEq, Debug, Clone, Copy)]
pub enum BinaryOp {
    Eq,  // ==
    Ne,  // !=
    Lt,  // <
    Gt,  // >
    Le,  // <=
    Ge,  // >=
    Add, // +
    Sub, // -
    Mul, // *
    Div, // /
    Mod, // %
    Or,  // |
    And, // &
    Xor, // ^
}

#[derive(PartialEq, Debug, Clone, Copy)]
pub enum CompOp {
    Eq, // ==
    Ne, // !=
    Lt, // <
    Gt, // >
    Le, // <=
    Ge, // >=
}

#[derive(PartialEq, Debug, Clone)]
pub struct BlockExpr {
    pub statements: Vec<Statement>,
    pub expr: Box<Expr>,
    pub expr_type: Type,
}

#[derive(PartialEq, Debug, Clone)]
pub struct CasesExpr {
    pub scrutinee: Box<Expr>,
    pub arms: Vec<CasesExprArm>,
    pub expr_type: Type,
    pub span: Span,
}

#[derive(PartialEq, Debug, Clone)]
pub struct CasesExprArm {
    pub pattern: Vec<SimplePattern>,
    pub expr: Expr,
    pub arm_span: Span,
}

#[derive(PartialEq, Debug, Clone)]
pub enum SimplePattern {
    Default,
    Literal(Literal),
    Ident(Ident),
    Tuple(Vec<SimplePattern>),
    Comparison(ComparisonPattern),
    Error,
}

#[derive(PartialEq, Debug, Clone)]
pub struct ComparisonPattern {
    pub op: CompOp,
    pub expr: Box<Expr>,
}

#[derive(PartialEq, Debug, Clone)]
pub struct SampleExpr {
    pub arms: Vec<SampleArm>,
    pub expr_type: Type,
    pub span: Span,
}

#[derive(PartialEq, Debug, Clone)]
pub struct SampleArm {
    pub prob: Prob,
    pub expr: Expr,
    pub arm_span: Span,
}

#[derive(PartialEq, Debug, Clone)]
pub enum Prob {
    Default,
    Expr(Expr),
}

////////////////////////////////////////////////////////////////////////////////
/// Statements
////////////////////////////////////////////////////////////////////////////////

#[derive(PartialEq, Debug, Clone)]
pub enum Statement {
    Var(Variable),
    Inline(Inline),
    Error,
}

#[derive(PartialEq, Debug, Clone)]
pub struct Variable {
    pub name: Ident,
    pub expr: Expr,
}

#[derive(PartialEq, Debug, Clone)]
pub struct Inline {
    pub name: Ident,
    pub params: Vec<Ident>,
    pub expr: Expr,
}

////////////////////////////////////////////////////////////////////////////////
/// Entities
////////////////////////////////////////////////////////////////////////////////

#[derive(PartialEq, Debug)]
pub struct EntType {
    pub name: Ident,
    pub members: Vec<Ident>,
}

////////////////////////////////////////////////////////////////////////////////
/// Relations
////////////////////////////////////////////////////////////////////////////////

#[derive(PartialEq, Debug)]
pub struct RelType {
    pub name: Ident,
    pub params: Vec<Param>,
    pub return_type: Type,
    pub body: Expr,
}

#[derive(PartialEq, Debug)]
pub struct Param {
    pub name: Ident,
    pub param_type: Type,
}

////////////////////////////////////////////////////////////////////////////////
/// Networks
////////////////////////////////////////////////////////////////////////////////

#[derive(PartialEq, Debug)]
pub struct Net {
    pub name: Ident,
    pub items: Vec<NetItem>,
}

#[derive(PartialEq, Debug)]
pub enum NetItem {
    Stmt(Statement),
    Input(InputEnt),
    Output(OutputEnt),
    Ent(Ent),
    Init(EntInit),
    Alias(EntAlias),
    RelInst(RelInst),
    NetInst(NetInst),
    For(ForItem),
    Cases(CasesItem),
    Block(BlockItem),
    Error,
}

#[derive(PartialEq, Debug)]
pub struct InputEnt {
    pub param: EntParam,
    pub span: Span,
}

#[derive(PartialEq, Debug)]
pub struct OutputEnt {
    pub param: EntParam,
    // span not needed
}

#[derive(PartialEq, Debug)]
pub struct Ent {
    pub param: EntParam,
}

#[derive(PartialEq, Debug)]
pub struct EntInit {
    pub ent: EntRef,
    pub val: Expr,
    // span not needed
}

#[derive(PartialEq, Debug)]
pub struct EntAlias {
    pub left: EntRef,
    pub right: EntRef,
    pub span: Span,
}

#[derive(PartialEq, Debug)]
pub struct RelInst {
    pub asignee: EntRef,
    pub rel: Ident,
    pub args: Vec<EntRef>,
    pub delay: Expr,
    pub span: Span,
}

#[derive(PartialEq, Debug)]
pub struct NetInst {
    pub net: Ident,
    pub reassigns: Vec<Reassign>,
    pub connections: Vec<Connection>,
    pub span: Span,
}

#[derive(PartialEq, Debug)]
pub struct ForItem {
    pub var: Ident,
    pub start: Expr,
    pub end: Expr,
    pub item: Box<NetItem>,
    pub span: Span,
}

#[derive(PartialEq, Debug)]
pub struct CasesItem {
    pub scrutinee: Expr,
    pub arms: Vec<CasesItemArm>,
    pub span: Span,
}

#[derive(PartialEq, Debug)]
pub struct CasesItemArm {
    pub pattern: Vec<SimplePattern>,
    pub item: NetItem,
    pub arm_span: Span,
}

#[derive(PartialEq, Debug)]
pub struct BlockItem {
    pub items: Vec<NetItem>,
}

#[derive(PartialEq, Debug)]
pub struct EntParam {
    pub name: Ident,
    pub param_type: CompType,
}

#[derive(PartialEq, Debug)]
pub enum EntRef {
    Whole(Ident),
    Slice(EntArraySlice),
    Element(EntArrayElement),
    Error,
}

#[derive(PartialEq, Debug)]
pub struct EntArraySlice {
    pub name: Box<EntRef>,
    pub start: Expr,
    pub end: Expr,
}

#[derive(PartialEq, Debug)]
pub struct EntArrayElement {
    pub name: Box<EntRef>,
    pub element: Expr,
}

#[derive(PartialEq, Debug)]
pub struct Reassign {
    pub name: Ident,
    pub expr: Expr,
    pub span: Span,
}

#[derive(PartialEq, Debug)]
pub struct Connection {
    pub port: Ident,
    pub ent: EntRef,
    pub span: Span,
}
