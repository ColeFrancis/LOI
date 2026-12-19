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
//! compiles code to a netlist and bytecode
//!
//! ## Invariants
//!
//! Author: Cole Francis

use std::fs;
use std::path::PathBuf;

use std::collections::HashMap;

use super::Compiler;
use crate::compiler::{
    code_gen::CodeGen,
    error_handling::{
        compile_error::CompileError,
        diagnostics::{Diagnostic, Diagnostics},
    },
    lexer::Lexer,
    objects::{
        ast::{Ident, Item, Program},
        compiled_rel::CompiledRel,
        netlist::{Interface, Netlist},
        symbol::{Symbol, SymbolId},
    },
    parser::Parser,
    sem_analyzer::SemAnalyzer,
    elaborator::Elaborator,
    synthesis::Synthesis,
};

use crate::simulator::objects::event::Event;

impl Compiler {
    // return netlist and vector of compiled relations or panic
    pub fn compile(
        file_path: &str,
        top_net: &str,
    ) -> Result<(Netlist, Interface, Vec<CompiledRel>, Option<u64>, Vec<Event>), CompileError> {
        let path = PathBuf::from(file_path);

        if path.extension().and_then(|ext| ext.to_str()) != Some("loi") {
            return Err(CompileError::InvalidFileExtension);
        }

        let code = match fs::read_to_string(&path) {
            Ok(code) => code,
            Err(err) => return Err(CompileError::Io(err)),
        };

        let mut diagnostics = Diagnostics::new();

        let (ast, mut symbols) = Self::front_end(&code, &mut diagnostics);

        if diagnostics.has_errors() {
            return Err(CompileError::Diagnostics(diagnostics));
        }

        let (netlist, interface, compiled_relations, seed, inits) =
            Self::back_end(ast, top_net, &mut symbols, &mut diagnostics);

        if diagnostics.has_errors() {
            return Err(CompileError::Diagnostics(diagnostics));
        }

        Ok((netlist, interface, compiled_relations, seed, inits))
    }

    fn front_end(code: &str, diagnostics: &mut Diagnostics) -> (Program, Vec<Symbol>) {
        let tokens = Lexer::new(code, diagnostics).tokenize();
        let program = Parser::new(tokens, diagnostics).parse();
        let (program, symbols) = SemAnalyzer::new(program, diagnostics).analyze();

        Elaborator::new(program, symbols, diagnostics).elaborate()
    }

    fn back_end(
        ast: Program,
        top_net: &str,
        symbols: &mut [Symbol],
        diagnostics: &mut Diagnostics,
    ) -> (Netlist, Interface, Vec<CompiledRel>, Option<u64>, Vec<Event>) {
        let mut net_map = HashMap::<SymbolId, usize>::new();
        let mut nets = Vec::new();
        let mut non_net_items = Vec::new();
        let seed = ast.seed;

        let mut top_net_idx_option: Option<usize> = None;

        for item in ast.items {
            match item {
                Item::Net(net) => {
                    let idx = nets.len();

                    let Ident::Symbol(id) = net.name else {
                        unreachable!("net name must be ident::symbol by this point");
                    };

                    if symbols[id].name == top_net {
                        top_net_idx_option = Some(idx);
                    }

                    nets.push(net);
                    net_map.insert(id, idx);
                }

                other => non_net_items.push(other),
            }
        }

        let Some(top_net_idx) = top_net_idx_option else {
            diagnostics.error(Diagnostic::NonexistantTopLevelNet {
                name: top_net.to_string(),
            });

            return (
                Netlist::new(),
                Interface::new(),
                Vec::new(),
                seed,
                Vec::new(),
            );
        };

        let (netlist, interface, inits, rel_map) =
            Synthesis::new(nets, net_map, symbols, seed, diagnostics).synthesize(top_net_idx);

        let mut compiled_relations: Vec<Option<CompiledRel>> =
            std::iter::repeat_with(|| None)
                .take(rel_map.len())
                .collect();

        for item in non_net_items {
            if let Item::Rel(relation) = item {
                let Ident::Symbol(rel_id) = relation.name else {
                        unreachable!("should not be ident string");
                    };


                if let Some(&rel_idx) = rel_map.get(&rel_id) {
                    if let Some(compiled_relation) = CodeGen::compile(relation, symbols, diagnostics) {
                        compiled_relations[rel_idx] = Some(compiled_relation);
                    }
                }
            }
        }

        let compiled_relations: Vec<CompiledRel> = compiled_relations
            .into_iter()
            .map(|rel| rel.expect("missing compiled relation"))
            .collect();

        (netlist, interface, compiled_relations, seed, inits)
    }
}

// see tests/compiler for integration tests
