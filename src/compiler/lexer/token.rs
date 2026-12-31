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

//! # token
//!
//! Contains an enum of all tokens
//!
//! ## Invariants
//!
//! - Keywords are their own token variants
//! - Tokens must obey and impelment grammar
//!
//! Author: Cole Francis

use crate::compiler::error_handling::span::Span;

#[derive(Debug, PartialEq, Clone)]
pub struct Token {
    pub kind: TokenKind,
    pub span: Span,
}

impl Token {
    pub fn new(kind: TokenKind, line: usize, col: usize) -> Self {
        Self {
            kind,
            span: Span { line, col },
        }
    }
}

#[derive(Debug, PartialEq, Clone)]
#[allow(non_camel_case_types)]
pub enum TokenKind {
    // Keywords
    Seed,     // seed
    Ent_t,    // ent_t
    Rel_t,    // rel_t
    NetToken, // net
    Cases,    // cases
    Sample,   // sample

    Input,  // input
    Output, // output
    Ent,    // entity
    Init,   // init
    Let,    // let
    For,    // for
    In,     // in

    Bool,    // Bool
    Impulse, // Impulse
    Int,     // Int
    Float,   // Float
    Complex, // Complex
    Mod,     // Mod

    Ident(String),
    BoolLiteral(bool),
    IntLiteral(i64),
    FloatLiteral(f64),
    ComplexLiteral(f32, f32),

    Uniform, // uniform
    Normal,  // normal

    // Punctuation
    Colon,     // :
    Semicolon, // ;
    Comma,     // ,
    Period,    // .

    LParen,  // (
    RParen,  // )
    LBrace,  // {
    RBrace,  // }
    LSquare, // [
    RSquare, // ]

    Gt, // >
    Lt, // <
    Ge, // >=
    Le, // <=
    Eq, // ==
    Ne, // !=
    Plus,     // +
    Minus,    // -
    Asterisk, // *
    Slash,    // /
    Caret,    // ^
    Percent,      // %

    BitNot, // ~
    Exp,    // exp
    Ln,     // ln
    Floor,  // floor
    Abs,    // abs
    Arg,    // arg
    Real,   // real
    Imag,   // imag
    Conj,   // conj

    Pipe,       // |
    Ampersand,  // &
    Underscore, // _

    Equals,  // =
    Arrow,   // ->
    Connect, // :=

    At, // @

    ErrorToken,

    Eof,
}

impl std::fmt::Display for TokenKind {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            TokenKind::Seed => write!(f, "\"seed\""),
            TokenKind::Ent_t => write!(f, "\"ent_t\""),
            TokenKind::Rel_t => write!(f, "\"rel_t\""),
            TokenKind::NetToken => write!(f, "\"net\""),
            TokenKind::Cases => write!(f, "\"cases\""),
            TokenKind::Sample => write!(f, "\"sample\""),

            TokenKind::Input => write!(f, "\"input\""),
            TokenKind::Output => write!(f, "\"output\""),
            TokenKind::Ent => write!(f, "\"entity\""),
            TokenKind::Init => write!(f, "\"init\""),
            TokenKind::Let => write!(f, "\"let\""),
            TokenKind::For => write!(f, "\"for\""),
            TokenKind::In => write!(f, "\"in\""),

            TokenKind::Bool => write!(f, "\"Bool\""),
            TokenKind::Impulse => write!(f, "\"Impulse\""),
            TokenKind::Int => write!(f, "\"Int\""),
            TokenKind::Float => write!(f, "\"Float\""),
            TokenKind::Complex => write!(f, "\"Complex\""),
            TokenKind::Mod => write!(f, "\"Mod\""),

            TokenKind::Ident(_) => write!(f, "Identifier"),
            TokenKind::BoolLiteral(_) => write!(f, "Bool Literal"),
            TokenKind::IntLiteral(_) => write!(f, "Int Literal"),
            TokenKind::FloatLiteral(_) => write!(f, "Float Literal"),
            TokenKind::ComplexLiteral(_, _) => write!(f, "Complex Literal"),

            TokenKind::Uniform => write!(f, "\"uniform\""),
            TokenKind::Normal => write!(f, "\"normal\""),

            TokenKind::Colon => write!(f, "\":\""),
            TokenKind::Semicolon => write!(f, "\";\""),
            TokenKind::Comma => write!(f, "\",\""),
            TokenKind::Period => write!(f, "\".\""),

            TokenKind::LParen  => write!(f, "\"(\""),
            TokenKind::RParen  => write!(f, "\")\""),
            TokenKind::LBrace  => write!(f, "\"{{\""),
            TokenKind::RBrace  => write!(f, "\"}}\""),
            TokenKind::LSquare => write!(f, "\"[\""),
            TokenKind::RSquare => write!(f, "\"]\""),

            TokenKind::Eq => write!(f, "\"==\""),
            TokenKind::Ne => write!(f, "\"!=\""),
            TokenKind::Gt => write!(f, "\">\""),
            TokenKind::Lt => write!(f, "\"<\""),
            TokenKind::Ge => write!(f, "\">=\""),
            TokenKind::Le => write!(f, "\"<=\""),

            TokenKind::Plus => write!(f, "\"+\""),
            TokenKind::Minus => write!(f, "\"-\""),
            TokenKind::Asterisk => write!(f, "\"*\""),
            TokenKind::Slash => write!(f, "\"/\""),
            TokenKind::Percent => write!(f, "\"%\""),
            TokenKind::Caret => write!(f, "\"^\""),
            TokenKind::BitNot => write!(f, "\"~\""),
            TokenKind::Exp => write!(f, "\"exp(...)\""),
            TokenKind::Ln => write!(f, "\"ln(...)\""),
            TokenKind::Floor => write!(f, "\"floor(...)\""),
            TokenKind::Abs => write!(f, "\"abs(...)\""),
            TokenKind::Arg => write!(f, "\"arg(...)\""),
            TokenKind::Real => write!(f, "\"real(...)\""),
            TokenKind::Imag => write!(f, "\"imag(...)\""),
            TokenKind::Conj => write!(f, "\"conj(...)\""),
            TokenKind::Pipe => write!(f, "\"|\""),
            TokenKind::Ampersand => write!(f, "\"&\""),

            TokenKind::Underscore => write!(f, "\"_\""),
            TokenKind::Equals => write!(f, "\"=\""),
            TokenKind::Arrow => write!(f, "\"->\""),
            TokenKind::Connect => write!(f, "\":=\""),

            TokenKind::At => write!(f, "\"@\""),

            TokenKind::ErrorToken => write!(f, "Error Token"),
            TokenKind::Eof => write!(f, "End of File"),
        }
    }
}
