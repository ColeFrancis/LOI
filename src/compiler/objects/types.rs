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

//! # types
//!
//! Defines types used in parsing and semantic analysis
//!
//! ## Invariants
//!
//! -
//!
//! Author: Cole Francis

use super::ast::{Ident, Expr};

#[derive(PartialEq, Debug, Clone)]
pub enum Type {
    Unknown,
    Bool,
    Impulse,
    Int,
    Float,
    Complex,
    Tuple(Vec<Type>),
    Mod(i64),
    Custom(Ident),
    Error,
}

#[derive(PartialEq, Debug, Clone)]
pub enum CompType {
    Prim(Type),
    Array(ArrayType),
    Unknown,
    Error,
}

#[derive(PartialEq, Debug, Clone)]
pub struct ArrayType {
    pub element_type: Box<CompType>,
    pub start: Option<Box<Expr>>,
    pub end: Option<Box<Expr>>,
}

impl std::fmt::Display for Type {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Type::Unknown => write!(f, "Unknown"),
            Type::Bool => write!(f, "Bool"),
            Type::Impulse => write!(f, "Impulse"),
            Type::Int => write!(f, "Int"),
            Type::Float => write!(f, "Float"),
            Type::Complex => write!(f, "Complex"),
            Type::Tuple(types) => {
                write!(f, "(")?;

                for (i, ty) in types.iter().enumerate() {
                    if i > 0 {
                        write!(f, ", ")?;
                    }

                    write!(f, "{ty}")?;
                }

                write!(f, ")")
            }
            Type::Mod(n) => write!(f, "Mod({})", n),
            Type::Custom(ident) => {
                write!(f, "Custom(")?;

                match ident {
                    Ident::Str { val, .. } => write!(f, "\"{}\"", val)?,
                    Ident::Symbol(id) => write!(f, "{}", id)?,
                }

                write!(f, ")")
            }
            Type::Error => write!(f, "Error"),
        }
    }
}

impl std::fmt::Display for CompType {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            CompType::Prim(ty) => write!(f, "{ty}"),
            CompType::Array(array_ty) => write!(f, "{array_ty}"),
            CompType::Unknown => write!(f, "Unknown"),
            CompType::Error => write!(f, "Error"),
        }
    }
}

impl std::fmt::Display for ArrayType {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // TODO: implement display write!(f, "{}[{}:{}]", self.element_type, self.start, self.end)
        write!(f, "Array of Type {}", self.element_type)
    }
}
