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

mod core;
mod fold_net_const;
mod elaborate;
mod union_find;

use std::collections::HashMap;

use crate::compiler::{
    error_handling::diagnostics::Diagnostics,
    objects::{
        ast::Net,
        symbol::{Symbol, SymbolId},
    },
};

pub struct Synthesis<'a> {
    nets: Vec<Net>,
    net_map: HashMap<SymbolId, usize>,
    rel_map: HashMap<SymbolId, usize>,
    symbols: &'a mut [Symbol],
    seed: Option<u64>,
    diagnostics: &'a mut Diagnostics,
    next_compiled_rel_idx: usize,
}
