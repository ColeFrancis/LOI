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
//! Handles the core of the elaborator
//!
//! ## Invariants
//!
//! -
//!
//! Author: Cole Francis

use super::Elaborator;
use crate::compiler::{
    error_handling::diagnostics::Diagnostics,
    objects::{ast::Program, symbol::Symbol},
};

impl<'a> Elaborator<'a> {
    pub fn new(ast: Program, symbols: Vec<Symbol>, diagnostics: &'a mut Diagnostics) -> Self {
        Self {
            ast,
            symbols,
            diagnostics,
        }
    }

    pub fn elaborate(mut self) -> (Program, Vec<Symbol>) {
        self.check_constraints();

        (self.ast, self.symbols)
    }
}
