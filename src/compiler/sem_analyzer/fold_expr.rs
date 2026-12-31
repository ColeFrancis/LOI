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

//! # fold_expr
//!
//! Handles folding of compile-time constants in expressions.
//! Verifies there are no duplicate patterns (including defaults) in cases arms
//! Verifies there are no more than one default arms in samples and that literals in probabilities do not sum to greater than 1
//!
//! ## Invariants:
//!
//! - If an expression is folded into a literal, its type must match the original expr_type
//! - Literals in a binary expression must always match types with expr_type (therefore, int literals in float binary expressions must be converted to float literals)
//!
//! Author: Cole Francis

use rand::{SeedableRng, Rng};
use rand_chacha::ChaCha8Rng;

use super::SemAnalyzer;
use crate::compiler::{
    error_handling::diagnostics::{Diagnostic, Diagnostics},
    error_handling::span::Span,
    objects::{
        ast::*,
        symbol::{Symbol, SymbolKind},
        types::Type,
    },
};

impl<'a> SemAnalyzer<'a> {
    pub(super) fn fold_expr(&mut self, expr: Expr, only_deterministic: bool) -> Expr {
        let mut rng = match self.ast.seed {
            Some(seed) => ChaCha8Rng::seed_from_u64(seed),
            None => ChaCha8Rng::from_rng(&mut rand::rng()),
        };

        Self::fold_expr_inner(expr, only_deterministic, &mut self.symbols, &mut rng, self.diagnostics)
    }

    pub fn fold_expr_inner(
        expr: Expr,
        only_deterministic: bool,
        symbols: &mut [Symbol],
        rng: &mut ChaCha8Rng,
        diagnostics: &mut Diagnostics,
    ) -> Expr {
        match expr {
            Expr::Literal(literal) => Expr::Literal(literal),

            Expr::Ident(Ident::Symbol(id)) => match symbols[id].kind {
                SymbolKind::Const(literal) => Expr::Literal(literal),
                _ => Expr::Ident(Ident::Symbol(id)),
            },

            Expr::Rand(rand) => {
                if only_deterministic {
                    Expr::Rand(rand)
                } else {
                    let val = match rand {
                        Rand::Normal => {
                            let random_val: f64 = rng.random();

                            random_val
                        }

                        Rand::Uniform => {
                            use rand_distr::{Distribution, StandardNormal};

                            let random_val: f64 = StandardNormal.sample(rng);

                            random_val
                        }
                    };

                    Expr::Literal(Literal::Float(val))
                }
            }

            Expr::Unary(mut unary) => {
                unary.expr = Box::new(Self::fold_expr_inner(
                    *unary.expr,
                    only_deterministic,
                    symbols,
                    rng,
                    diagnostics,
                ));

                if let Expr::Literal(literal) = &*unary.expr {
                    if let Some(result) = Self::eval_unary(&unary.op, literal, &unary.op_span, diagnostics) {
                        return Expr::Literal(result);
                    }
                }

                Expr::Unary(unary)
            }

            Expr::Binary(mut binary) => {
                let mut expr_left =
                    Self::fold_expr_inner(*binary.left, only_deterministic, symbols, rng, diagnostics);
                let mut expr_right =
                    Self::fold_expr_inner(*binary.right, only_deterministic, symbols, rng, diagnostics);

                // if you have int + float convert to float + float to simplify eval_binary
                if binary.expr_type == Type::Float {
                    if let Expr::Literal(Literal::Int(val)) = expr_left {
                        expr_left = Expr::Literal(Literal::Float(val as f64));
                    }

                    if let Expr::Literal(Literal::Int(val)) = expr_right {
                        expr_right = Expr::Literal(Literal::Float(val as f64));
                    }
                }

                binary.left = Box::new(expr_left);
                binary.right = Box::new(expr_right);

                if let (Expr::Literal(left), Expr::Literal(right)) = (&*binary.left, &*binary.right)
                {
                    if let Some(result) =
                        Self::eval_binary(&binary.op, left, right, &binary.op_span, diagnostics)
                    {
                        return Expr::Literal(result);
                    }
                }

                Expr::Binary(binary)
            }

            Expr::Tuple(mut exprs) => {
                for expr in &mut exprs {
                    let owned_expr = std::mem::replace(expr, Expr::Error);

                    *expr = Self::fold_expr_inner(owned_expr, only_deterministic, symbols, rng, diagnostics);
                }

                Expr::Tuple(exprs)
            }

            Expr::Block(mut block_expr) => {
                let owned_statements = std::mem::take(&mut block_expr.statements);

                for statement in owned_statements {
                    if let Statement::Var(variable) = statement {
                        if let Some(folded_variable) =
                            Self::fold_let_inner(variable, only_deterministic, symbols, rng, diagnostics)
                        {
                            block_expr
                                .statements
                                .push(Statement::Var(folded_variable));
                        }
                    }
                }

                match Self::fold_expr_inner(*block_expr.expr, only_deterministic, symbols, rng, diagnostics) {
                    Expr::Literal(literal) => Expr::Literal(literal),

                    other => {
                        block_expr.expr = Box::new(other);

                        Expr::Block(block_expr)
                    }
                }
            }

            Expr::Cases(mut cases_expr) => {
                // Check for duplicate arm patterns
                let mut has_errors = false;
                let mut seen_patterns: Vec<(&SimplePattern, Span)> = Vec::new();

                if cases_expr.arms.is_empty() {
                    diagnostics.error(Diagnostic::NoReturnArm {
                        span: cases_expr.span.clone(),
                    });

                    has_errors = true;
                }
                for arm in &mut cases_expr.arms {
                    for pattern in &mut arm.pattern {
                        let owned_pattern = std::mem::replace(pattern, SimplePattern::Error);
                        *pattern =
                            Self::fold_pattern(owned_pattern, only_deterministic, symbols, rng, diagnostics);

                        if let Some((_, old_span)) =
                            seen_patterns.iter().find(|(p, _)| *p == pattern)
                        {
                            diagnostics.error(Diagnostic::DuplicatePattern {
                                old_arm_span: old_span.clone(),
                                arm_span: arm.arm_span.clone(),
                            });

                            has_errors = true;
                        }

                        seen_patterns.push((pattern, arm.arm_span.clone()));
                    }
                }
                // All cases must have a default arm
                if !seen_patterns
                    .iter()
                    .any(|(pattern, _)| matches!(pattern, SimplePattern::Default))
                {
                    diagnostics.error(Diagnostic::NoDefaultPattern {
                        cases_span: cases_expr.span.clone(),
                    });

                    has_errors = true;
                }
                if has_errors {
                    return Expr::Error;
                }

                cases_expr.scrutinee = Box::new(Self::fold_expr_inner(
                    *cases_expr.scrutinee,
                    only_deterministic,
                    symbols,
                    rng,
                    diagnostics,
                ));

                let mut foldable = true;
                for arm in &mut cases_expr.arms {
                    let owned_expr = std::mem::replace(&mut arm.expr, Expr::Error);
                    arm.expr = Self::fold_expr_inner(owned_expr, only_deterministic, symbols, rng, diagnostics);

                    let matches = arm.pattern.iter_mut().any(|pattern| {
                        match Self::expr_matches_pattern(&cases_expr.scrutinee, pattern) {
                            Some(res) => res,
                            None => {
                                foldable = false;
                                false
                            }
                        }
                    });

                    if matches && foldable {
                        return std::mem::replace(&mut arm.expr, Expr::Error);
                    }
                }

                Expr::Cases(cases_expr)
            }

            Expr::Sample(mut sample_expr) => {
                let mut has_errors = false;
                let mut has_default = false;
                let mut foldable = true;
                let mut running_prob = 0.0;

                if sample_expr.arms.is_empty() {
                    diagnostics.error(Diagnostic::NoReturnArm {
                        span: sample_expr.span.clone(),
                    });

                    has_errors = true;
                }
                for arm in &mut sample_expr.arms {
                    let owned_expr = std::mem::replace(&mut arm.expr, Expr::Error);
                    arm.expr = Self::fold_expr_inner(owned_expr, only_deterministic, symbols, rng, diagnostics);

                    match &mut arm.prob {
                        Prob::Expr(expr) => {
                            let owned_expr = std::mem::replace(expr, Expr::Error);
                            let mut folded_expr = Self::fold_expr_inner(
                                owned_expr,
                                only_deterministic,
                                symbols,
                                rng,
                                diagnostics,
                            );
                            // Convert prob to float number
                            if let Expr::Literal(Literal::Int(int)) = folded_expr {
                                folded_expr = Expr::Literal(Literal::Float(int as f64));
                            }
                            *expr = folded_expr;

                            match expr {
                                Expr::Literal(Literal::Float(prob)) => {
                                    if *prob < 0.0 || *prob > 1.0 {
                                        diagnostics.error(Diagnostic::ProbOutOfRange {
                                            total_prob: false,
                                            val: *prob,
                                            span: arm.arm_span.clone(),
                                        });

                                        has_errors = true;
                                    }

                                    running_prob += *prob;
                                }

                                _ => foldable = false,
                            }
                        }

                        Prob::Default => {
                            if has_default {
                                diagnostics.error(Diagnostic::MultipleDefaultProb {
                                    arm_span: arm.arm_span.clone(),
                                });
                                has_errors = true;
                            } else {
                                has_default = true;
                            }
                        }
                    }
                }
                if !(0.0..=1.0).contains(&running_prob) {
                    diagnostics.error(Diagnostic::ProbOutOfRange {
                        total_prob: true,
                        val: running_prob,
                        span: sample_expr.span.clone(),
                    });
                    has_errors = true;
                }

                if has_errors {
                    return Expr::Error;
                }
                if !foldable || only_deterministic {
                    return Expr::Sample(sample_expr);
                }

                let random_val: f64 = rng.random();
                running_prob = 0.0;
                for arm in sample_expr.arms {
                    if let Prob::Expr(Expr::Literal(Literal::Float(prob))) = arm.prob {
                        running_prob += prob;

                        if random_val < running_prob {
                            return arm.expr;
                        }
                    } else if let Prob::Default = arm.prob {
                        return arm.expr;
                    }
                }

                Expr::Error // Not reachable
            }

            _ => Expr::Error,
        }
    }

    fn eval_unary(op: &UnaryOp, literal: &Literal, op_span: &Span, diagnostics: &mut Diagnostics) -> Option<Literal> {
        match (op, literal) {
            (UnaryOp::BitNot, Literal::Bool(x)) => Some(Literal::Bool(!x)),

            (UnaryOp::Neg, Literal::Int(x)) => Some(Literal::Int(-x)),
            (UnaryOp::Exp, Literal::Int(x)) => Some(Literal::Float((*x as f64).exp())),
            (UnaryOp::Ln, Literal::Int(x)) => {
                if *x > 0 {
                    Some(Literal::Float((*x as f64).ln()))
                } else {
                    diagnostics.error(Diagnostic::NegativeLog {op_span: op_span.clone() });
                    None
                }
            }
            (UnaryOp::Floor, Literal::Int(x)) => Some(Literal::Int(*x)),
            (UnaryOp::Abs, Literal::Int(x)) => Some(Literal::Int(x.abs())),

            (UnaryOp::Neg, Literal::Float(x)) => Some(Literal::Float(-x)),
            (UnaryOp::Exp, Literal::Float(x)) => Some(Literal::Float(x.exp())),
            (UnaryOp::Ln, Literal::Float(x)) => {
                if *x > 0.0 {
                    Some(Literal::Float(x.ln()))
                } else {
                    diagnostics.error(Diagnostic::NegativeLog {op_span: op_span.clone()});
                    None
                }
            }
            (UnaryOp::Floor, Literal::Float(x)) => Some(Literal::Int(x.floor() as i64)),
            (UnaryOp::Abs, Literal::Float(x)) => Some(Literal::Float(x.abs())),

            (UnaryOp::Neg, Literal::Complex(a, b)) => Some(Literal::Complex(-a, -b)),
            (UnaryOp::Exp, Literal::Complex(a, b)) => Some(Literal::Complex(a.exp() * b.cos(), a.exp() * b.sin())),
            (UnaryOp::Ln, Literal::Complex(a, b)) => Some(Literal::Complex(a.hypot(*b).ln(), b.atan2(*a))),
            (UnaryOp::Abs, Literal::Complex(a, b)) => Some(Literal::Float(a.hypot(*b) as f64)),
            (UnaryOp::Arg, Literal::Complex(a, b)) => Some(Literal::Float(b.atan2(*a) as f64)),
            (UnaryOp::Real, Literal::Complex(a, _b)) => Some(Literal::Float(*a as f64)),
            (UnaryOp::Imag, Literal::Complex(_a, b)) => Some(Literal::Float(*b as f64)),
            (UnaryOp::Conj, Literal::Complex(a, b)) => Some(Literal::Complex(*a, -b)),
            

            _ => None,
        }
    }

    fn eval_binary(
        op: &BinaryOp,
        left: &Literal,
        right: &Literal,
        op_span: &Span,
        diagnostics: &mut Diagnostics,
    ) -> Option<Literal> {
        match (op, left, right) {
            (BinaryOp::Or, Literal::Bool(a), Literal::Bool(b)) => Some(Literal::Bool(*a || *b)),
            (BinaryOp::Xor, Literal::Bool(a), Literal::Bool(b)) => Some(Literal::Bool((*a || *b) && !(*a && *b))),
            (BinaryOp::And, Literal::Bool(a), Literal::Bool(b)) => Some(Literal::Bool(*a && *b)),

            (BinaryOp::Eq, Literal::Int(a), Literal::Int(b)) => Some(Literal::Bool(a == b)),
            (BinaryOp::Ne, Literal::Int(a), Literal::Int(b)) => Some(Literal::Bool(a != b)),
            (BinaryOp::Lt, Literal::Int(a), Literal::Int(b)) => Some(Literal::Bool(a < b)),
            (BinaryOp::Gt, Literal::Int(a), Literal::Int(b)) => Some(Literal::Bool(a > b)),
            (BinaryOp::Le, Literal::Int(a), Literal::Int(b)) => Some(Literal::Bool(a <= b)),
            (BinaryOp::Ge, Literal::Int(a), Literal::Int(b)) => Some(Literal::Bool(a >= b)),
            (BinaryOp::Add, Literal::Int(a), Literal::Int(b)) => Some(Literal::Int(a + b)),
            (BinaryOp::Sub, Literal::Int(a), Literal::Int(b)) => Some(Literal::Int(a - b)),
            (BinaryOp::Mul, Literal::Int(a), Literal::Int(b)) => Some(Literal::Int(a * b)),
            (BinaryOp::Div, Literal::Int(a), Literal::Int(b)) => {
                if *b != 0 {
                    Some(Literal::Int(a / b))
                } else {
                    diagnostics.error(Diagnostic::DivideByZero { op_span: op_span.clone() });

                    None
                }
            }
            (BinaryOp::Mod, Literal::Int(a), Literal::Int(b)) => Some(Literal::Int(a % b)),

            (BinaryOp::Eq, Literal::Float(a), Literal::Float(b)) => Some(Literal::Bool(a == b)),
            (BinaryOp::Ne, Literal::Float(a), Literal::Float(b)) => Some(Literal::Bool(a != b)),
            (BinaryOp::Lt, Literal::Float(a), Literal::Float(b)) => Some(Literal::Bool(a < b)),
            (BinaryOp::Gt, Literal::Float(a), Literal::Float(b)) => Some(Literal::Bool(a > b)),
            (BinaryOp::Le, Literal::Float(a), Literal::Float(b)) => Some(Literal::Bool(a <= b)),
            (BinaryOp::Ge, Literal::Float(a), Literal::Float(b)) => Some(Literal::Bool(a >= b)),
            (BinaryOp::Add, Literal::Float(a), Literal::Float(b)) => Some(Literal::Float(a + b)),
            (BinaryOp::Sub, Literal::Float(a), Literal::Float(b)) => Some(Literal::Float(a - b)),
            (BinaryOp::Mul, Literal::Float(a), Literal::Float(b)) => Some(Literal::Float(a * b)),
            (BinaryOp::Div, Literal::Float(a), Literal::Float(b)) => {
                if *b != 0.0 {
                    Some(Literal::Float(a / b))
                } else {
                    diagnostics.error(Diagnostic::DivideByZero { op_span: op_span.clone() });

                    None
                }
            }

            (BinaryOp::Eq, Literal::Complex(a, b), Literal::Complex(c, d)) => Some(Literal::Bool((a == c) && (b == d))),
            (BinaryOp::Ne, Literal::Complex(a, b), Literal::Complex(c, d)) => Some(Literal::Bool((a != c) || (b != d))),
            (BinaryOp::Add, Literal::Complex(a, b), Literal::Complex(c, d)) => Some(Literal::Complex(a + c, b + d)),
            (BinaryOp::Sub, Literal::Complex(a, b), Literal::Complex(c, d)) => Some(Literal::Complex(a - c, b - d)),
            (BinaryOp::Mul, Literal::Complex(a, b), Literal::Complex(c, d)) => Some(Literal::Complex(a*c - b*d, a*d + b*c)),
            (BinaryOp::Div, Literal::Complex(a, b), Literal::Complex(c, d)) => {
                if *c != 0.0 && *d != 0.0 {
                    let denom = c*c + d*d;

                    Some(Literal::Complex((a*c + b*d) / denom, (b*c-a*d) / denom))
                } else {
                    diagnostics.error(Diagnostic::DivideByZero { op_span: op_span.clone() });

                    None
                }
            }

            _ => None,
        }
    }

    fn fold_pattern(
        pattern: SimplePattern,
        only_deterministic: bool,
        symbols: &mut [Symbol],
        rng: &mut ChaCha8Rng,
        diagnostics: &mut Diagnostics,
    ) -> SimplePattern {
        match pattern {
            SimplePattern::Default => SimplePattern::Default,

            SimplePattern::Literal(literal) => SimplePattern::Literal(literal),

            SimplePattern::Ident(Ident::Symbol(id)) => match symbols[id].kind {
                SymbolKind::Const(literal) => SimplePattern::Literal(literal),
                _ => SimplePattern::Ident(Ident::Symbol(id)),
            },

            SimplePattern::Tuple(mut patterns) => {
                for pattern in &mut patterns {
                    let owned_pattern = std::mem::replace(pattern, SimplePattern::Error);

                    *pattern = Self::fold_pattern(owned_pattern, only_deterministic, symbols, rng, diagnostics);
                }

                SimplePattern::Tuple(patterns)
            }

            SimplePattern::Comparison(mut comp_pattern) => {
                comp_pattern.expr = Box::new(Self::fold_expr_inner(
                    *comp_pattern.expr,
                    only_deterministic,
                    symbols,
                    rng,
                    diagnostics,
                ));

                SimplePattern::Comparison(comp_pattern)
            }

            SimplePattern::Error => SimplePattern::Error,

            _ => SimplePattern::Error, // Ident::Str unreachable
        }
    }

    // expr and pattern already folded. Returns none if there is an expr or pattern that prevents the outer cases expression from being folded
    pub fn expr_matches_pattern(expr: &Expr, pattern: &SimplePattern) -> Option<bool> {
        match expr {
            Expr::Literal(expr_literal) => match pattern {
                SimplePattern::Default => Some(true),

                SimplePattern::Literal(pattern_literal) => Some(expr_literal == pattern_literal),

                SimplePattern::Comparison(comp_pattern) => {
                    if let Expr::Literal(pattern_literal) = *comp_pattern.expr {
                        match comp_pattern.op {
                            CompOp::Eq => Some(*expr_literal == pattern_literal),

                            CompOp::Ne => Some(*expr_literal != pattern_literal),

                            CompOp::Lt => Some(*expr_literal < pattern_literal),

                            CompOp::Gt => Some(*expr_literal > pattern_literal),

                            CompOp::Le => Some(*expr_literal <= pattern_literal),

                            CompOp::Ge => Some(*expr_literal >= pattern_literal),
                        }
                    } else {
                        None
                    }
                }

                _ => None,
            },

            Expr::Tuple(expr_tuple) => match pattern {
                // default is true on tuple if the tuple is matchable (all literals)
                SimplePattern::Default => {
                    for expr in expr_tuple {
                        match expr {
                            Expr::Literal(_) => {}
                            _ => return None,
                        }
                    }

                    Some(true)
                }

                SimplePattern::Tuple(pattern_tuple) => {
                    for (expr, pattern) in expr_tuple.iter().zip(pattern_tuple.iter()) {
                        match Self::expr_matches_pattern(expr, pattern) {
                            Some(true) => {}
                            Some(false) => return Some(false),
                            None => return None,
                        }
                    }
                    Some(true)
                }

                _ => None,
            },

            _ => None, // only literals can match
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use super::*;
    use crate::compiler::error_handling::diagnostics::Diagnostics;
    use crate::compiler::objects::symbol::Symbol;
    use crate::compiler::sem_analyzer::scope::Scope;

    #[test]
    fn test_const() {
        let mut sem_analyzer = SemAnalyzer {
            ast: Program { seed: None, items: Vec::new() },
            symbols: vec![Symbol {
                name: "a".to_string(),
                kind: SymbolKind::Const(Literal::Int(1)),
                span: Span { line: 0, col: 0 },
            }],
            scopes: vec![Scope {
                symbols: HashMap::from([("a".to_string(), 0)]),
            }],

            diagnostics: &mut Diagnostics::new(),
        };

        let result = sem_analyzer.fold_expr(Expr::Ident(Ident::Symbol(0)), true);

        assert_eq!(result, Expr::Literal(Literal::Int(1)));
    }

    #[test]
    fn test_unary_1() {
        let mut diagnostics = Diagnostics::new();
        let mut sem_analyzer = SemAnalyzer::new(Program { seed: None, items: Vec::new() }, &mut diagnostics);

        let result = sem_analyzer.fold_expr(
            Expr::Unary(UnaryExpr {
                expr: Box::new(Expr::Literal(Literal::Bool(false))),
                op: UnaryOp::BitNot,
                op_span: Span { line: 0, col: 0 },
                expr_type: Type::Bool,
            }),
            true,
        );

        assert_eq!(result, Expr::Literal(Literal::Bool(true)));
    }

    #[test]
    fn test_unary_2() {
        // -a
        let mut sem_analyzer = SemAnalyzer {
            ast: Program { seed: None, items: Vec::new() },
            symbols: vec![Symbol {
                name: "a".to_string(),
                kind: SymbolKind::Const(Literal::Float(1.0)),
                span: Span { line: 0, col: 0 },
            }],
            scopes: vec![Scope {
                symbols: HashMap::from([("a".to_string(), 0)]),
            }],

            diagnostics: &mut Diagnostics::new(),
        };

        let result = sem_analyzer.fold_expr(
            Expr::Unary(UnaryExpr {
                expr: Box::new(Expr::Ident(Ident::Symbol(0))),
                op: UnaryOp::Neg,
                op_span: Span { line: 0, col: 0 },
                expr_type: Type::Float,
            }),
            true,
        );

        assert_eq!(result, Expr::Literal(Literal::Float(-1.0)));
    }
    
    #[test]
    fn test_unary_3() {
        // abs(floor(-2.5))
        let mut diagnostics = Diagnostics::new();
        let mut sem_analyzer = SemAnalyzer::new(Program { seed: None, items: Vec::new() }, &mut diagnostics);

        let result = sem_analyzer.fold_expr(
            Expr::Unary(UnaryExpr {
                expr: Box::new(Expr::Unary(UnaryExpr {
                    expr: Box::new(Expr::Literal(Literal::Float(-2.5))),
                    op: UnaryOp::Floor,
                    op_span: Span { line: 0, col: 0 },
                    expr_type: Type::Int,
                })),
                op: UnaryOp::Abs,
                op_span: Span { line: 0, col: 0 },
                expr_type: Type::Int,
            }),
            true,
        );

        assert_eq!(result, Expr::Literal(Literal::Int(3)));
    }
    
    #[test]
    fn test_unary_4() {
        //  floor(abs(-2.5))
        let mut diagnostics = Diagnostics::new();
        let mut sem_analyzer = SemAnalyzer::new(Program { seed: None, items: Vec::new() }, &mut diagnostics);

        let result = sem_analyzer.fold_expr(
            Expr::Unary(UnaryExpr {
                expr: Box::new(Expr::Unary(UnaryExpr {
                    expr: Box::new(Expr::Literal(Literal::Float(-2.5))),
                    op: UnaryOp::Abs,
                    op_span: Span { line: 0, col: 0 },
                    expr_type: Type::Float,
                })),
                op: UnaryOp::Floor,
                op_span: Span { line: 0, col: 0 },
                expr_type: Type::Int,
            }),
            true,
        );

        assert_eq!(result, Expr::Literal(Literal::Int(2)));
    }

    #[test]
    fn test_binary_1() {
        // 1.0 + 2*3
        let mut diagnostics = Diagnostics::new();
        let mut sem_analyzer = SemAnalyzer::new(Program { seed: None, items: Vec::new() }, &mut diagnostics);

        let result = sem_analyzer.fold_expr(
            Expr::Binary(BinaryExpr {
                left: Box::new(Expr::Literal(Literal::Float(1.0))),
                right: Box::new(Expr::Binary(BinaryExpr {
                    left: Box::new(Expr::Literal(Literal::Int(2))),
                    right: Box::new(Expr::Literal(Literal::Int(3))),
                    op: BinaryOp::Mul,
                    op_span: Span { line: 0, col: 1 },
                    expr_type: Type::Int,
                })),
                op: BinaryOp::Add,
                op_span: Span { line: 0, col: 0 },
                expr_type: Type::Float,
            }),
            true,
        );

        assert_eq!(result, Expr::Literal(Literal::Float(7.0)));
    }

    #[test]
    fn test_binary_2() {
        // n + (a + 1) where n is an unknown variable and a is a folded constant
        let mut diagnostics = Diagnostics::new();
        let mut sem_analyzer = SemAnalyzer {
            ast: Program { seed: None, items: Vec::new() },
            symbols: vec![
                Symbol {
                    name: "n".to_string(),
                    kind: SymbolKind::Variable(Type::Int),
                    span: Span { line: 0, col: 0 },
                },
                Symbol {
                    name: "a".to_string(),
                    kind: SymbolKind::Const(Literal::Int(1)),
                    span: Span { line: 0, col: 0 },
                },
            ],
            scopes: vec![Scope {
                symbols: HashMap::from([("n".to_string(), 0), ("a".to_string(), 1)]),
            }],

            diagnostics: &mut diagnostics,
        };

        let result = sem_analyzer.fold_expr(
            Expr::Binary(BinaryExpr {
                left: Box::new(Expr::Ident(Ident::Symbol(0))),
                right: Box::new(Expr::Binary(BinaryExpr {
                    left: Box::new(Expr::Ident(Ident::Symbol(1))),
                    right: Box::new(Expr::Literal(Literal::Int(1))),
                    op: BinaryOp::Add,
                    op_span: Span { line: 0, col: 0 },
                    expr_type: Type::Int,
                })),
                op: BinaryOp::Add,
                op_span: Span { line: 0, col: 0 },
                expr_type: Type::Int,
            }),
            true,
        );

        assert_eq!(
            result,
            Expr::Binary(BinaryExpr {
                left: Box::new(Expr::Ident(Ident::Symbol(0))),
                right: Box::new(Expr::Literal(Literal::Int(2))),
                op: BinaryOp::Add,
                op_span: Span { line: 0, col: 0 },
                expr_type: Type::Int,
            })
        );
    }

    #[test]
    fn test_binary_3() {
        // 1 < 2
        let mut diagnostics = Diagnostics::new();
        let mut sem_analyzer = SemAnalyzer::new(Program { seed: None, items: Vec::new() }, &mut diagnostics);

        let result = sem_analyzer.fold_expr(
            Expr::Binary(BinaryExpr {
                left: Box::new(Expr::Literal(Literal::Int(1))),
                right: Box::new(Expr::Literal(Literal::Int(2))),
                op: BinaryOp::Lt,
                op_span: Span { line: 0, col: 0 },
                expr_type: Type::Int,
            }),
            true,
        );

        assert_eq!(result, Expr::Literal(Literal::Bool(true)));
    }

    #[test]
    fn test_binary_4() {
        // true ^ true
        let mut diagnostics = Diagnostics::new();
        let mut sem_analyzer = SemAnalyzer::new(Program { seed: None, items: Vec::new() }, &mut diagnostics);

        let result = sem_analyzer.fold_expr(
            Expr::Binary(BinaryExpr {
                left: Box::new(Expr::Literal(Literal::Bool(true))),
                right: Box::new(Expr::Literal(Literal::Bool(true))),
                op: BinaryOp::Xor,
                op_span: Span { line: 0, col: 0 },
                expr_type: Type::Bool,
            }),
            true,
        );

        assert_eq!(result, Expr::Literal(Literal::Bool(false)));
    }
    
    #[test]
    fn test_binary_5() {
        // 5 % 2
        let mut diagnostics = Diagnostics::new();
        let mut sem_analyzer = SemAnalyzer::new(Program { seed: None, items: Vec::new() }, &mut diagnostics);

        let result = sem_analyzer.fold_expr(
            Expr::Binary(BinaryExpr {
                left: Box::new(Expr::Literal(Literal::Int(5))),
                right: Box::new(Expr::Literal(Literal::Int(2))),
                op: BinaryOp::Mod,
                op_span: Span { line: 0, col: 0 },
                expr_type: Type::Int,
            }),
            true,
        );

        assert_eq!(result, Expr::Literal(Literal::Int(1)));
    }

    #[test]
    fn test_binary_6() {
        // uniform + normal
        let mut diagnostics = Diagnostics::new();
        let mut sem_analyzer = SemAnalyzer::new(Program { seed: Some(1), items: Vec::new() }, &mut diagnostics);

        let result = sem_analyzer.fold_expr(
            Expr::Binary(BinaryExpr {
                left: Box::new(Expr::Rand(Rand::Uniform)),
                right: Box::new(Expr::Rand(Rand::Normal)),
                op: BinaryOp::Add,
                op_span: Span { line: 0, col: 0 },
                expr_type: Type::Float,
            }),
            false,
        );

        assert_eq!(result, Expr::Literal(Literal::Float(-0.154463349626139)));
    }

    #[test]
    fn test_binary_7() {
        // uniform + normal // only deterministic is true
        let mut diagnostics = Diagnostics::new();
        let mut sem_analyzer = SemAnalyzer::new(Program { seed: None, items: Vec::new() }, &mut diagnostics);

        let result = sem_analyzer.fold_expr(
            Expr::Binary(BinaryExpr {
                left: Box::new(Expr::Rand(Rand::Uniform)),
                right: Box::new(Expr::Rand(Rand::Normal)),
                op: BinaryOp::Add,
                op_span: Span { line: 0, col: 0 },
                expr_type: Type::Float,
            }),
            true,
        );

        assert_eq!(result, Expr::Binary(BinaryExpr {
                left: Box::new(Expr::Rand(Rand::Uniform)),
                right: Box::new(Expr::Rand(Rand::Normal)),
                op: BinaryOp::Add,
                op_span: Span { line: 0, col: 0 },
                expr_type: Type::Float,
            }));
    }

    #[test]
    fn test_block_1() {
        // {
        //     let n = 2;
        //     n-1
        // }

        let mut diagnostics = Diagnostics::new();
        let mut sem_analyzer = SemAnalyzer {
            ast: Program { seed: None, items: Vec::new() },
            symbols: vec![Symbol {
                name: "n".to_string(),
                kind: SymbolKind::Variable(Type::Int),
                span: Span { line: 0, col: 0 },
            }],
            scopes: vec![Scope {
                symbols: HashMap::from([("n".to_string(), 0)]),
            }],

            diagnostics: &mut diagnostics,
        };

        let result = sem_analyzer.fold_expr(
            Expr::Block(BlockExpr {
                statements: vec![Statement::Var(Variable {
                    name: Ident::Symbol(0),
                    expr: Expr::Literal(Literal::Int(2)),
                })],
                expr: Box::new(Expr::Binary(BinaryExpr {
                    left: Box::new(Expr::Ident(Ident::Symbol(0))),
                    right: Box::new(Expr::Literal(Literal::Int(1))),
                    op: BinaryOp::Sub,
                    op_span: Span { line: 0, col: 0 },
                    expr_type: Type::Int,
                })),
                expr_type: Type::Int,
            }),
            true,
        );

        assert_eq!(result, Expr::Literal(Literal::Int(1)));
    }

    #[test]
    fn test_block_2() {
        // {
        //     let n = 1 + bool; // wrong types result in Expr::Error
        //     n-1
        // }

        let mut diagnostics = Diagnostics::new();
        let mut sem_analyzer = SemAnalyzer {
            ast: Program { seed: None, items: Vec::new() },
            symbols: vec![Symbol {
                name: "n".to_string(),
                kind: SymbolKind::Variable(Type::Int),
                span: Span { line: 0, col: 0 },
            }],
            scopes: vec![Scope {
                symbols: HashMap::from([("n".to_string(), 0)]),
            }],

            diagnostics: &mut diagnostics,
        };

        let result = sem_analyzer.fold_expr(
            Expr::Block(BlockExpr {
                statements: vec![Statement::Var(Variable {
                    name: Ident::Symbol(0),
                    expr: Expr::Error,
                })],
                expr: Box::new(Expr::Binary(BinaryExpr {
                    left: Box::new(Expr::Ident(Ident::Symbol(0))),
                    right: Box::new(Expr::Literal(Literal::Int(1))),
                    op: BinaryOp::Sub,
                    op_span: Span { line: 0, col: 0 },
                    expr_type: Type::Int,
                })),
                expr_type: Type::Int,
            }),
            true,
        );

        assert_eq!(
            result,
            Expr::Block(BlockExpr {
                statements: vec![Statement::Var(Variable {
                    name: Ident::Symbol(0),
                    expr: Expr::Error,
                }),],
                expr: Box::new(Expr::Binary(BinaryExpr {
                    left: Box::new(Expr::Ident(Ident::Symbol(0))),
                    right: Box::new(Expr::Literal(Literal::Int(1))),
                    op: BinaryOp::Sub,
                    op_span: Span { line: 0, col: 0 },
                    expr_type: Type::Int,
                })),
                expr_type: Type::Int
            })
        );
    }

    #[test]
    fn test_block_3() {
        // {
        //     let n =  bool;
        //     n-1 // Expr error
        // }

        let mut diagnostics = Diagnostics::new();
        let mut sem_analyzer = SemAnalyzer {
            ast: Program { seed: None, items: Vec::new() },
            symbols: vec![Symbol {
                name: "n".to_string(),
                kind: SymbolKind::Variable(Type::Bool),
                span: Span { line: 0, col: 0 },
            }],
            scopes: vec![Scope {
                symbols: HashMap::from([("n".to_string(), 0)]),
            }],

            diagnostics: &mut diagnostics,
        };

        let result = sem_analyzer.fold_expr(
            Expr::Block(BlockExpr {
                statements: vec![Statement::Var(Variable {
                    name: Ident::Symbol(0),
                    expr: Expr::Literal(Literal::Bool(true)),
                })],
                expr: Box::new(Expr::Error),
                expr_type: Type::Int,
            }),
            true,
        );

        assert_eq!(
            result,
            Expr::Block(BlockExpr {
                statements: vec![],
                expr: Box::new(Expr::Error),
                expr_type: Type::Int
            })
        );
        assert_eq!(
            sem_analyzer.symbols,
            vec![Symbol {
                name: "n".to_string(),
                kind: SymbolKind::Const(Literal::Bool(true)),
                span: Span { line: 0, col: 0 },
            },]
        );
    }

    #[test]
    fn test_block_4() {
        // let First(a, b) = a*b;

        // let Second(a, b, c) = {
        //     let temp = First(a, b+1);

        //     First(temp, c)
        // };

        // ... First(1, Second(2, 3, 4)) ...
        // expands to:

        // {
        //     a = 1;
        //     b = {
        //         a = 2;
        //         b = 3;
        //         c = 4:

        //         {
        //             let temp = {
        //                 a = a;
        //                 b = b+1;

        //                 a*b
        //             };

        //             {
        //                 a = temp;
        //                 b = c;

        //                 a*b
        //             }
        //         }
        //     };

        //     a*b
        // }

        let mut diagnostics = Diagnostics::new();
        let mut sem_analyzer = SemAnalyzer {
            ast: Program { seed: None, items: Vec::new() },
            symbols: vec![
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
            ],
            scopes: vec![Scope {
                symbols: HashMap::new(),
            }],

            diagnostics: &mut diagnostics,
        };

        let result = sem_analyzer.fold_expr(
            Expr::Block(BlockExpr {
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
            }),
            true,
        );

        assert_eq!(
            result,
            Expr::Literal(Literal::Int(32)),
        );
    }

    #[test]
    fn test_block_5() {
        // let First(a, b) = a*b;

        // let Second(a, b, c) = {
        //     let temp = First(a, b+1);

        //     First(temp, c)
        // };

        // ... First(1, Second(2, v1, v2)) ...
        // expands to:

        // {
        //     a = 1;
        //     b = {
        //         a = 2;
        //         b = v1;
        //         c = v2:

        //         {
        //             let temp = {
        //                 a = a;
        //                 b = b+1;

        //                 a*b
        //             };

        //             {
        //                 a = temp;
        //                 b = c;

        //                 a*b
        //             }
        //         }
        //     };

        //     a*b
        // }

        let mut diagnostics = Diagnostics::new();
        let mut sem_analyzer = SemAnalyzer {
            ast: Program { seed: None, items: Vec::new() },
            symbols: vec![
                Symbol {
                    name: "v1".to_string(),
                    kind: SymbolKind::Variable(Type::Unknown),
                    span: Span{line: 0, col: 0},
                },
                Symbol {
                    name: "v2".to_string(),
                    kind: SymbolKind::Variable(Type::Unknown),
                    span: Span{line: 0, col: 0},
                },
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
            ],
            scopes: vec![Scope {
                symbols: HashMap::new(),
            }],

            diagnostics: &mut diagnostics,
        };

        let result = sem_analyzer.fold_expr(
            Expr::Block(BlockExpr {
                statements: vec![
                    Statement::Var(Variable {
                        name: Ident::Symbol(4),
                        expr: Expr::Literal(Literal::Int(1)),
                    }),
                    Statement::Var(Variable {
                        name: Ident::Symbol(13),
                        expr: Expr::Block(BlockExpr {
                            statements: vec![
                                Statement::Var(Variable {
                                    name: Ident::Symbol(5),
                                    expr: Expr::Literal(Literal::Int(2)),
                                }),
                                Statement::Var(Variable {
                                    name: Ident::Symbol(6),
                                    expr: Expr::Ident(Ident::Symbol(0)),
                                }),
                                Statement::Var(Variable {
                                    name: Ident::Symbol(7),
                                    expr: Expr::Ident(Ident::Symbol(1)),
                                }),
                            ],
                            expr: Box::new(Expr::Block(BlockExpr {
                                statements: vec![
                                    Statement::Var(Variable { // let temp = ...
                                        name: Ident::Symbol(10),
                                        expr: Expr::Block(BlockExpr {
                                            statements: vec![
                                                Statement::Var(Variable {
                                                    name: Ident::Symbol(8),
                                                    expr: Expr::Ident(Ident::Symbol(5)),
                                                }),
                                                Statement::Var(Variable {
                                                    name: Ident::Symbol(9),
                                                    expr: Expr::Binary(BinaryExpr {
                                                        left: Box::new(Expr::Ident(Ident::Symbol(6))),
                                                        right: Box::new(Expr::Literal(Literal::Int(1))),
                                                        op: BinaryOp::Add,
                                                        op_span: Span{line: 12, col: 18},
                                                        expr_type: Type::Unknown,
                                                    }),
                                                }),
                                            ],
                                            expr: Box::new(Expr::Binary(BinaryExpr {
                                                left: Box::new(Expr::Ident(Ident::Symbol(8))),
                                                right: Box::new(Expr::Ident(Ident::Symbol(9))),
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
                                            name: Ident::Symbol(11),
                                            expr: Expr::Ident(Ident::Symbol(10)),
                                        }),
                                        Statement::Var(Variable {
                                            name: Ident::Symbol(12),
                                            expr: Expr::Ident(Ident::Symbol(7)),
                                        }),
                                    ],
                                    expr: Box::new(Expr::Binary(BinaryExpr {
                                        left: Box::new(Expr::Ident(Ident::Symbol(11))),
                                        right: Box::new(Expr::Ident(Ident::Symbol(12))),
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
                    left: Box::new(Expr::Ident(Ident::Symbol(4))),
                    right: Box::new(Expr::Ident(Ident::Symbol(13))),
                    op: BinaryOp::Mul,
                    op_span: Span {line: 12, col: 9},
                    expr_type: Type::Unknown,
                })),
                expr_type: Type::Unknown,
            }),
            true,
        );

        assert_eq!(
            result,
            Expr::Block(BlockExpr {
                statements: vec![
                    Statement::Var(Variable {
                        name: Ident::Symbol(13),
                        expr: Expr::Block(BlockExpr {
                            statements: vec![
                                Statement::Var(Variable {
                                    name: Ident::Symbol(6),
                                    expr: Expr::Ident(Ident::Symbol(0)),
                                }),
                                Statement::Var(Variable {
                                    name: Ident::Symbol(7),
                                    expr: Expr::Ident(Ident::Symbol(1)),
                                }),
                            ],
                            expr: Box::new(Expr::Block(BlockExpr {
                                statements: vec![
                                    Statement::Var(Variable { // let temp = ...
                                        name: Ident::Symbol(10),
                                        expr: Expr::Block(BlockExpr {
                                            statements: vec![
                                                Statement::Var(Variable {
                                                    name: Ident::Symbol(9),
                                                    expr: Expr::Binary(BinaryExpr {
                                                        left: Box::new(Expr::Ident(Ident::Symbol(6))),
                                                        right: Box::new(Expr::Literal(Literal::Int(1))),
                                                        op: BinaryOp::Add,
                                                        op_span: Span{line: 12, col: 18},
                                                        expr_type: Type::Unknown,
                                                    }),
                                                }),
                                            ],
                                            expr: Box::new(Expr::Binary(BinaryExpr {
                                                left: Box::new(Expr::Literal(Literal::Int(2))),
                                                right: Box::new(Expr::Ident(Ident::Symbol(9))),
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
                                            name: Ident::Symbol(11),
                                            expr: Expr::Ident(Ident::Symbol(10)),
                                        }),
                                        Statement::Var(Variable {
                                            name: Ident::Symbol(12),
                                            expr: Expr::Ident(Ident::Symbol(7)),
                                        }),
                                    ],
                                    expr: Box::new(Expr::Binary(BinaryExpr {
                                        left: Box::new(Expr::Ident(Ident::Symbol(11))),
                                        right: Box::new(Expr::Ident(Ident::Symbol(12))),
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
                    left: Box::new(Expr::Literal(Literal::Int(1))),
                    right: Box::new(Expr::Ident(Ident::Symbol(13))),
                    op: BinaryOp::Mul,
                    op_span: Span {line: 12, col: 9},
                    expr_type: Type::Unknown,
                })),
                expr_type: Type::Unknown,
            }),
        );
        assert_eq!(
            sem_analyzer.symbols,
            vec![
                Symbol {
                    name: "v1".to_string(),
                    kind: SymbolKind::Variable(Type::Unknown),
                    span: Span{line: 0, col: 0},
                },
                Symbol {
                    name: "v2".to_string(),
                    kind: SymbolKind::Variable(Type::Unknown),
                    span: Span{line: 0, col: 0},
                },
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
                    kind: SymbolKind::Const(Literal::Int(1)),
                    span: Span {line: 12, col: 9},
                },
                Symbol {
                    name: "a".to_string(),
                    kind: SymbolKind::Const(Literal::Int(2)),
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
                    kind: SymbolKind::Const(Literal::Int(2)),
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
            ],
        );
    }

    #[test]
    fn test_cases_1() {
        // cases (a, b) {    // a=1, b=1 constants
        //     (c, 1) : 1+1, // c=1 constant
        //     _ : 2*3,
        // }

        let mut diagnostics = Diagnostics::new();
        let mut sem_analyzer = SemAnalyzer {
            ast: Program { seed: None, items: Vec::new() },
            symbols: vec![
                Symbol {
                    name: "a".to_string(),
                    kind: SymbolKind::Const(Literal::Int(1)),
                    span: Span { line: 0, col: 0 },
                },
                Symbol {
                    name: "a".to_string(),
                    kind: SymbolKind::Const(Literal::Int(1)),
                    span: Span { line: 0, col: 0 },
                },
                Symbol {
                    name: "c".to_string(),
                    kind: SymbolKind::Const(Literal::Int(1)),
                    span: Span { line: 0, col: 0 },
                },
            ],
            scopes: vec![Scope {
                symbols: HashMap::from([
                    ("a".to_string(), 0),
                    ("b".to_string(), 1),
                    ("c".to_string(), 2),
                ]),
            }],

            diagnostics: &mut diagnostics,
        };

        let result = sem_analyzer.fold_expr(
            Expr::Cases(CasesExpr {
                scrutinee: Box::new(Expr::Tuple(vec![
                    Expr::Ident(Ident::Symbol(0)),
                    Expr::Ident(Ident::Symbol(1)),
                ])),
                arms: vec![
                    CasesExprArm {
                        pattern: vec![SimplePattern::Tuple(vec![
                            SimplePattern::Ident(Ident::Symbol(2)),
                            SimplePattern::Literal(Literal::Int(1)),
                        ])],
                        expr: Expr::Binary(BinaryExpr {
                            left: Box::new(Expr::Literal(Literal::Int(1))),
                            right: Box::new(Expr::Literal(Literal::Int(1))),
                            op: BinaryOp::Add,
                            op_span: Span { line: 0, col: 0 },
                            expr_type: Type::Int,
                        }),
                        arm_span: Span { line: 0, col: 0 },
                    },
                    CasesExprArm {
                        pattern: vec![SimplePattern::Default],
                        expr: Expr::Binary(BinaryExpr {
                            left: Box::new(Expr::Literal(Literal::Int(2))),
                            right: Box::new(Expr::Literal(Literal::Int(3))),
                            op: BinaryOp::Mul,
                            op_span: Span { line: 0, col: 0 },
                            expr_type: Type::Int,
                        }),
                        arm_span: Span { line: 0, col: 0 },
                    },
                ],
                expr_type: Type::Int,
                span: Span { line: 0, col: 0 },
            }),
            true,
        );

        assert_eq!(result, Expr::Literal(Literal::Int(2)));
    }

    #[test]
    fn test_cases_2() {
        // cases (a, b) {    // a=2, b=1 constants
        //     (c, 1) : 1+1, // c=1 constant
        //     _ : 2*3,
        // }

        let mut diagnostics = Diagnostics::new();
        let mut sem_analyzer = SemAnalyzer {
            ast: Program { seed: None, items: Vec::new() },
            symbols: vec![
                Symbol {
                    name: "a".to_string(),
                    kind: SymbolKind::Const(Literal::Int(2)),
                    span: Span { line: 0, col: 0 },
                },
                Symbol {
                    name: "a".to_string(),
                    kind: SymbolKind::Const(Literal::Int(1)),
                    span: Span { line: 0, col: 0 },
                },
                Symbol {
                    name: "c".to_string(),
                    kind: SymbolKind::Const(Literal::Int(1)),
                    span: Span { line: 0, col: 0 },
                },
            ],
            scopes: vec![Scope {
                symbols: HashMap::from([
                    ("a".to_string(), 0),
                    ("b".to_string(), 1),
                    ("c".to_string(), 2),
                ]),
            }],

            diagnostics: &mut diagnostics,
        };

        let result = sem_analyzer.fold_expr(
            Expr::Cases(CasesExpr {
                scrutinee: Box::new(Expr::Tuple(vec![
                    Expr::Ident(Ident::Symbol(0)),
                    Expr::Ident(Ident::Symbol(1)),
                ])),
                arms: vec![
                    CasesExprArm {
                        pattern: vec![SimplePattern::Tuple(vec![
                            SimplePattern::Ident(Ident::Symbol(2)),
                            SimplePattern::Literal(Literal::Int(1)),
                        ])],
                        expr: Expr::Binary(BinaryExpr {
                            left: Box::new(Expr::Literal(Literal::Int(1))),
                            right: Box::new(Expr::Literal(Literal::Int(1))),
                            op: BinaryOp::Add,
                            op_span: Span { line: 0, col: 0 },
                            expr_type: Type::Int,
                        }),
                        arm_span: Span { line: 0, col: 0 },
                    },
                    CasesExprArm {
                        pattern: vec![SimplePattern::Default],
                        expr: Expr::Binary(BinaryExpr {
                            left: Box::new(Expr::Literal(Literal::Int(2))),
                            right: Box::new(Expr::Literal(Literal::Int(3))),
                            op: BinaryOp::Mul,
                            op_span: Span { line: 0, col: 0 },
                            expr_type: Type::Int,
                        }),
                        arm_span: Span { line: 0, col: 0 },
                    },
                ],
                expr_type: Type::Int,
                span: Span { line: 0, col: 0 },
            }),
            true,
        );

        assert_eq!(result, Expr::Literal(Literal::Int(6)));
    }

    #[test]
    fn test_cases_3() {
        // cases (a, b+1) {    // b=1 constant, a is unknown
        //     (c, 1) : 1+1, // c=1 constant
        //     _ : 2*3,
        // }

        let mut diagnostics = Diagnostics::new();
        let mut sem_analyzer = SemAnalyzer {
            ast: Program { seed: None, items: Vec::new() },
            symbols: vec![
                Symbol {
                    name: "a".to_string(),
                    kind: SymbolKind::Variable(Type::Int),
                    span: Span { line: 0, col: 0 },
                },
                Symbol {
                    name: "a".to_string(),
                    kind: SymbolKind::Const(Literal::Int(1)),
                    span: Span { line: 0, col: 0 },
                },
                Symbol {
                    name: "c".to_string(),
                    kind: SymbolKind::Const(Literal::Int(1)),
                    span: Span { line: 0, col: 0 },
                },
            ],
            scopes: vec![Scope {
                symbols: HashMap::from([
                    ("a".to_string(), 0),
                    ("b".to_string(), 1),
                    ("c".to_string(), 2),
                ]),
            }],

            diagnostics: &mut diagnostics,
        };

        let result = sem_analyzer.fold_expr(
            Expr::Cases(CasesExpr {
                scrutinee: Box::new(Expr::Tuple(vec![
                    Expr::Ident(Ident::Symbol(0)),
                    Expr::Binary(BinaryExpr {
                        left: Box::new(Expr::Ident(Ident::Symbol(1))),
                        right: Box::new(Expr::Literal(Literal::Int(1))),
                        op: BinaryOp::Add,
                        op_span: Span { line: 0, col: 0 },
                        expr_type: Type::Int,
                    }),
                ])),
                arms: vec![
                    CasesExprArm {
                        pattern: vec![SimplePattern::Tuple(vec![
                            SimplePattern::Ident(Ident::Symbol(2)),
                            SimplePattern::Literal(Literal::Int(1)),
                        ])],
                        expr: Expr::Binary(BinaryExpr {
                            left: Box::new(Expr::Literal(Literal::Int(1))),
                            right: Box::new(Expr::Literal(Literal::Int(1))),
                            op: BinaryOp::Add,
                            op_span: Span { line: 0, col: 0 },
                            expr_type: Type::Int,
                        }),
                        arm_span: Span { line: 0, col: 0 },
                    },
                    CasesExprArm {
                        pattern: vec![SimplePattern::Default],
                        expr: Expr::Binary(BinaryExpr {
                            left: Box::new(Expr::Literal(Literal::Int(2))),
                            right: Box::new(Expr::Literal(Literal::Int(3))),
                            op: BinaryOp::Mul,
                            op_span: Span { line: 0, col: 0 },
                            expr_type: Type::Int,
                        }),
                        arm_span: Span { line: 0, col: 0 },
                    },
                ],
                expr_type: Type::Int,
                span: Span { line: 0, col: 0 },
            }),
            true,
        );

        assert_eq!(
            result,
            Expr::Cases(CasesExpr {
                scrutinee: Box::new(Expr::Tuple(vec![
                    Expr::Ident(Ident::Symbol(0)),
                    Expr::Literal(Literal::Int(2)),
                ])),
                arms: vec![
                    CasesExprArm {
                        pattern: vec![SimplePattern::Tuple(vec![
                            SimplePattern::Literal(Literal::Int(1)),
                            SimplePattern::Literal(Literal::Int(1)),
                        ]),],
                        expr: Expr::Literal(Literal::Int(2)),
                        arm_span: Span { line: 0, col: 0 },
                    },
                    CasesExprArm {
                        pattern: vec![SimplePattern::Default,],
                        expr: Expr::Literal(Literal::Int(6)),
                        arm_span: Span { line: 0, col: 0 },
                    },
                ],
                expr_type: Type::Int,
                span: Span { line: 0, col: 0 },
            })
        );
    }

    #[test]
    fn test_cases_4() {
        // cases (a, b+1) {    // a=1, b=1 constants
        //     (c, 1) : 1+1, // c is unknown
        //     _ : 2*3,
        // }

        let mut diagnostics = Diagnostics::new();
        let mut sem_analyzer = SemAnalyzer {
            ast: Program { seed: None, items: Vec::new() },
            symbols: vec![
                Symbol {
                    name: "a".to_string(),
                    kind: SymbolKind::Const(Literal::Int(1)),
                    span: Span { line: 0, col: 0 },
                },
                Symbol {
                    name: "a".to_string(),
                    kind: SymbolKind::Const(Literal::Int(1)),
                    span: Span { line: 0, col: 0 },
                },
                Symbol {
                    name: "c".to_string(),
                    kind: SymbolKind::Variable(Type::Int),
                    span: Span { line: 0, col: 0 },
                },
            ],
            scopes: vec![Scope {
                symbols: HashMap::from([
                    ("a".to_string(), 0),
                    ("b".to_string(), 1),
                    ("c".to_string(), 2),
                ]),
            }],

            diagnostics: &mut diagnostics,
        };

        let result = sem_analyzer.fold_expr(
            Expr::Cases(CasesExpr {
                scrutinee: Box::new(Expr::Tuple(vec![
                    Expr::Ident(Ident::Symbol(0)),
                    Expr::Binary(BinaryExpr {
                        left: Box::new(Expr::Ident(Ident::Symbol(1))),
                        right: Box::new(Expr::Literal(Literal::Int(1))),
                        op: BinaryOp::Add,
                        op_span: Span { line: 0, col: 0 },
                        expr_type: Type::Int,
                    }),
                ])),
                arms: vec![
                    CasesExprArm {
                        pattern: vec![SimplePattern::Tuple(vec![
                            SimplePattern::Ident(Ident::Symbol(2)),
                            SimplePattern::Literal(Literal::Int(1)),
                        ])],
                        expr: Expr::Binary(BinaryExpr {
                            left: Box::new(Expr::Literal(Literal::Int(1))),
                            right: Box::new(Expr::Literal(Literal::Int(1))),
                            op: BinaryOp::Add,
                            op_span: Span { line: 0, col: 0 },
                            expr_type: Type::Int,
                        }),
                        arm_span: Span { line: 0, col: 0 },
                    },
                    CasesExprArm {
                        pattern: vec![SimplePattern::Default],
                        expr: Expr::Binary(BinaryExpr {
                            left: Box::new(Expr::Literal(Literal::Int(2))),
                            right: Box::new(Expr::Literal(Literal::Int(3))),
                            op: BinaryOp::Mul,
                            op_span: Span { line: 0, col: 0 },
                            expr_type: Type::Int,
                        }),
                        arm_span: Span { line: 0, col: 0 },
                    },
                ],
                expr_type: Type::Int,
                span: Span { line: 0, col: 0 },
            }),
            true,
        );

        assert_eq!(
            result,
            Expr::Cases(CasesExpr {
                scrutinee: Box::new(Expr::Tuple(vec![
                    Expr::Literal(Literal::Int(1)),
                    Expr::Literal(Literal::Int(2)),
                ])),
                arms: vec![
                    CasesExprArm {
                        pattern: vec![SimplePattern::Tuple(vec![
                            SimplePattern::Ident(Ident::Symbol(2)),
                            SimplePattern::Literal(Literal::Int(1)),
                        ]),],
                        expr: Expr::Literal(Literal::Int(2)),
                        arm_span: Span { line: 0, col: 0 },
                    },
                    CasesExprArm {
                        pattern: vec![SimplePattern::Default,],
                        expr: Expr::Literal(Literal::Int(6)),
                        arm_span: Span { line: 0, col: 0 },
                    },
                ],
                expr_type: Type::Int,
                span: Span { line: 0, col: 0 },
            })
        );
    }

    #[test]
    fn test_cases_5() {
        // cases (a, b) {    // a=1, b=1 constants
        //     (c, 2) | (1, 1) : 1+1, // c=1 constant
        //     _ : 2*3,
        // }

        let mut diagnostics = Diagnostics::new();
        let mut sem_analyzer = SemAnalyzer {
            ast: Program { seed: None, items: Vec::new() },
            symbols: vec![
                Symbol {
                    name: "a".to_string(),
                    kind: SymbolKind::Const(Literal::Int(1)),
                    span: Span { line: 0, col: 0 },
                },
                Symbol {
                    name: "a".to_string(),
                    kind: SymbolKind::Const(Literal::Int(1)),
                    span: Span { line: 0, col: 0 },
                },
                Symbol {
                    name: "c".to_string(),
                    kind: SymbolKind::Const(Literal::Int(1)),
                    span: Span { line: 0, col: 0 },
                },
            ],
            scopes: vec![Scope {
                symbols: HashMap::from([
                    ("a".to_string(), 0),
                    ("b".to_string(), 1),
                    ("c".to_string(), 2),
                ]),
            }],

            diagnostics: &mut diagnostics,
        };

        let result = sem_analyzer.fold_expr(
            Expr::Cases(CasesExpr {
                scrutinee: Box::new(Expr::Tuple(vec![
                    Expr::Ident(Ident::Symbol(0)),
                    Expr::Ident(Ident::Symbol(1)),
                ])),
                arms: vec![
                    CasesExprArm {
                        pattern: vec![
                            SimplePattern::Tuple(vec![
                                SimplePattern::Ident(Ident::Symbol(2)),
                                SimplePattern::Literal(Literal::Int(2)),
                            ]),
                            SimplePattern::Tuple(vec![
                                SimplePattern::Literal(Literal::Int(1)),
                                SimplePattern::Literal(Literal::Int(1)),
                            ]),
                        ],
                        expr: Expr::Binary(BinaryExpr {
                            left: Box::new(Expr::Literal(Literal::Int(1))),
                            right: Box::new(Expr::Literal(Literal::Int(1))),
                            op: BinaryOp::Add,
                            op_span: Span { line: 0, col: 0 },
                            expr_type: Type::Int,
                        }),
                        arm_span: Span { line: 0, col: 0 },
                    },
                    CasesExprArm {
                        pattern: vec![SimplePattern::Default],
                        expr: Expr::Binary(BinaryExpr {
                            left: Box::new(Expr::Literal(Literal::Int(2))),
                            right: Box::new(Expr::Literal(Literal::Int(3))),
                            op: BinaryOp::Mul,
                            op_span: Span { line: 0, col: 0 },
                            expr_type: Type::Int,
                        }),
                        arm_span: Span { line: 0, col: 0 },
                    },
                ],
                expr_type: Type::Int,
                span: Span { line: 0, col: 0 },
            }),
            true,
        );

        assert_eq!(result, Expr::Literal(Literal::Int(2)));
    }

    #[test]
    fn test_cases_6() {
        // cases (a, b) {
        //     (c, 1) | (1, 1) : 1+1, // duplicate patterns
        //     _ : 2*3,
        // }

        let mut diagnostics = Diagnostics::new();
        let mut sem_analyzer = SemAnalyzer {
            ast: Program { seed: None, items: Vec::new() },
            symbols: vec![
                Symbol {
                    name: "a".to_string(),
                    kind: SymbolKind::Const(Literal::Int(1)),
                    span: Span { line: 0, col: 0 },
                },
                Symbol {
                    name: "a".to_string(),
                    kind: SymbolKind::Const(Literal::Int(1)),
                    span: Span { line: 0, col: 0 },
                },
                Symbol {
                    name: "c".to_string(),
                    kind: SymbolKind::Const(Literal::Int(1)),
                    span: Span { line: 0, col: 0 },
                },
            ],
            scopes: vec![Scope {
                symbols: HashMap::from([
                    ("a".to_string(), 0),
                    ("b".to_string(), 1),
                    ("c".to_string(), 2),
                ]),
            }],

            diagnostics: &mut diagnostics,
        };

        let result = sem_analyzer.fold_expr(
            Expr::Cases(CasesExpr {
                scrutinee: Box::new(Expr::Tuple(vec![
                    Expr::Ident(Ident::Symbol(0)),
                    Expr::Ident(Ident::Symbol(1)),
                ])),
                arms: vec![
                    CasesExprArm {
                        pattern: vec![
                            SimplePattern::Tuple(vec![
                                SimplePattern::Ident(Ident::Symbol(2)),
                                SimplePattern::Literal(Literal::Int(1)),
                            ]),
                            SimplePattern::Tuple(vec![
                                SimplePattern::Literal(Literal::Int(1)),
                                SimplePattern::Literal(Literal::Int(1)),
                            ]),
                        ],
                        expr: Expr::Binary(BinaryExpr {
                            left: Box::new(Expr::Literal(Literal::Int(1))),
                            right: Box::new(Expr::Literal(Literal::Int(1))),
                            op: BinaryOp::Add,
                            op_span: Span { line: 0, col: 0 },
                            expr_type: Type::Int,
                        }),
                        arm_span: Span { line: 0, col: 0 },
                    },
                    CasesExprArm {
                        pattern: vec![SimplePattern::Default],
                        expr: Expr::Binary(BinaryExpr {
                            left: Box::new(Expr::Literal(Literal::Int(2))),
                            right: Box::new(Expr::Literal(Literal::Int(3))),
                            op: BinaryOp::Mul,
                            op_span: Span { line: 0, col: 0 },
                            expr_type: Type::Int,
                        }),
                        arm_span: Span { line: 0, col: 0 },
                    },
                ],
                expr_type: Type::Int,
                span: Span { line: 0, col: 0 },
            }),
            true,
        );

        assert_eq!(result, Expr::Error);
    }

    #[test]
    fn test_cases_7() {
        // cases 3.5 {
        //     >= 3: true,
        //     _ : false,
        // }

        let mut diagnostics = Diagnostics::new();
        let mut sem_analyzer = SemAnalyzer {
            ast: Program { seed: None, items: Vec::new() },
            symbols: vec![],
            scopes: vec![],

            diagnostics: &mut diagnostics,
        };

        let result = sem_analyzer.fold_expr(
            Expr::Cases(CasesExpr {
                scrutinee: Box::new(Expr::Literal(Literal::Float(3.5))),
                arms: vec![
                    CasesExprArm {
                        pattern: vec![SimplePattern::Comparison(ComparisonPattern {
                            op: CompOp::Ge,
                            expr: Box::new(Expr::Literal(Literal::Int(3))),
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
                expr_type: Type::Int,
                span: Span { line: 0, col: 0 },
            }),
            true,
        );

        assert_eq!(result, Expr::Literal(Literal::Bool(true)));
    }

    #[test]
    fn test_cases_8() {
        // cases 1 {
        //     1: true,
        //     0 : false, // no default arm
        // }

        let mut diagnostics = Diagnostics::new();
        let mut sem_analyzer = SemAnalyzer {
            ast: Program { seed: None, items: Vec::new() },
            symbols: vec![],
            scopes: vec![],

            diagnostics: &mut diagnostics,
        };

        let result = sem_analyzer.fold_expr(
            Expr::Cases(CasesExpr {
                scrutinee: Box::new(Expr::Literal(Literal::Int(1))),
                arms: vec![
                    CasesExprArm {
                        pattern: vec![SimplePattern::Literal(Literal::Int(1))],
                        expr: Expr::Literal(Literal::Bool(true)),
                        arm_span: Span { line: 0, col: 0 },
                    },
                    CasesExprArm {
                        pattern: vec![SimplePattern::Literal(Literal::Int(0))],
                        expr: Expr::Literal(Literal::Bool(false)),
                        arm_span: Span { line: 0, col: 0 },
                    },
                ],
                expr_type: Type::Int,
                span: Span { line: 0, col: 0 },
            }),
            true,
        );

        assert_eq!(result, Expr::Error);
        assert_eq!(diagnostics.num_errors(), 1);
    }

    #[test]
    fn test_sample_1() {
        // sample {
        //     0+0 => true,
        //     _ => false,
        // }

        let mut diagnostics = Diagnostics::new();
        let mut sem_analyzer = SemAnalyzer {
            ast: Program { seed: None, items: Vec::new() },
            symbols: vec![],
            scopes: vec![],

            diagnostics: &mut diagnostics,
        };

        let result = sem_analyzer.fold_expr(
            Expr::Sample(SampleExpr {
                arms: vec![
                    SampleArm {
                        prob: Prob::Expr(Expr::Binary(BinaryExpr {
                            left: Box::new(Expr::Literal(Literal::Int(0))),
                            right: Box::new(Expr::Literal(Literal::Int(2))),
                            op: BinaryOp::Mul,
                            op_span: Span { line: 0, col: 0 },
                            expr_type: Type::Int,
                        })),
                        expr: Expr::Literal(Literal::Bool(true)),
                        arm_span: Span { line: 0, col: 0 },
                    },
                    SampleArm {
                        prob: Prob::Default,
                        expr: Expr::Literal(Literal::Bool(false)),
                        arm_span: Span { line: 0, col: 0 },
                    },
                ],
                expr_type: Type::Bool,
                span: Span { line: 0, col: 0 },
            }),
            false,
        );

        diagnostics.debug_print();

        assert_eq!(result, Expr::Literal(Literal::Bool(false)));
    }

    #[test]
    fn test_sample_2() {
        // sample {    // only_deterministic set to true
        //     0+0 => true,
        //     _ => false,
        // }

        let mut diagnostics = Diagnostics::new();
        let mut sem_analyzer = SemAnalyzer {
            ast: Program { seed: None, items: Vec::new() },
            symbols: vec![],
            scopes: vec![],

            diagnostics: &mut diagnostics,
        };

        let result = sem_analyzer.fold_expr(
            Expr::Sample(SampleExpr {
                arms: vec![
                    SampleArm {
                        prob: Prob::Expr(Expr::Binary(BinaryExpr {
                            left: Box::new(Expr::Literal(Literal::Int(0))),
                            right: Box::new(Expr::Literal(Literal::Int(2))),
                            op: BinaryOp::Mul,
                            op_span: Span { line: 0, col: 0 },
                            expr_type: Type::Int,
                        })),
                        expr: Expr::Literal(Literal::Bool(true)),
                        arm_span: Span { line: 0, col: 0 },
                    },
                    SampleArm {
                        prob: Prob::Default,
                        expr: Expr::Literal(Literal::Bool(false)),
                        arm_span: Span { line: 0, col: 0 },
                    },
                ],
                expr_type: Type::Bool,
                span: Span { line: 0, col: 0 },
            }),
            true,
        );

        assert_eq!(
            result,
            Expr::Sample(SampleExpr {
                arms: vec![
                    SampleArm {
                        prob: Prob::Expr(Expr::Literal(Literal::Float(0.0))),
                        expr: Expr::Literal(Literal::Bool(true)),
                        arm_span: Span { line: 0, col: 0 },
                    },
                    SampleArm {
                        prob: Prob::Default,
                        expr: Expr::Literal(Literal::Bool(false)),
                        arm_span: Span { line: 0, col: 0 },
                    },
                ],
                expr_type: Type::Bool,
                span: Span { line: 0, col: 0 },
            })
        );
    }

    #[test]
    fn test_sample_3() {
        // sample {
        //     1.2 => true, // prob greater than 1
        //     -0.1 => true, // prob less than 0
        //     _ => false, // total prob greater than 1
        // }

        let mut diagnostics = Diagnostics::new();
        let mut sem_analyzer = SemAnalyzer {
            ast: Program { seed: None, items: Vec::new() },
            symbols: vec![],
            scopes: vec![],

            diagnostics: &mut diagnostics,
        };

        let result = sem_analyzer.fold_expr(
            Expr::Sample(SampleExpr {
                arms: vec![
                    SampleArm {
                        prob: Prob::Expr(Expr::Literal(Literal::Float(1.2))),
                        expr: Expr::Literal(Literal::Bool(true)),
                        arm_span: Span { line: 0, col: 0 },
                    },
                    SampleArm {
                        prob: Prob::Expr(Expr::Literal(Literal::Float(-0.1))),
                        expr: Expr::Literal(Literal::Bool(true)),
                        arm_span: Span { line: 0, col: 0 },
                    },
                    SampleArm {
                        prob: Prob::Default,
                        expr: Expr::Literal(Literal::Bool(false)),
                        arm_span: Span { line: 0, col: 0 },
                    },
                ],
                expr_type: Type::Bool,
                span: Span { line: 0, col: 0 },
            }),
            true,
        );

        diagnostics.debug_print();

        assert_eq!(result, Expr::Error);
        assert_eq!(diagnostics.num_errors(), 3);
    }

    #[test]
    fn test_sample_4() {
        // sample {
        //     0+0 => true,
        //     _ => false,
        //     _ => true,
        // }

        let mut diagnostics = Diagnostics::new();
        let mut sem_analyzer = SemAnalyzer {
            ast: Program { seed: None, items: Vec::new() },
            symbols: vec![],
            scopes: vec![],

            diagnostics: &mut diagnostics,
        };

        let result = sem_analyzer.fold_expr(
            Expr::Sample(SampleExpr {
                arms: vec![
                    SampleArm {
                        prob: Prob::Expr(Expr::Binary(BinaryExpr {
                            left: Box::new(Expr::Literal(Literal::Int(0))),
                            right: Box::new(Expr::Literal(Literal::Int(2))),
                            op: BinaryOp::Mul,
                            op_span: Span { line: 0, col: 0 },
                            expr_type: Type::Int,
                        })),
                        expr: Expr::Literal(Literal::Bool(true)),
                        arm_span: Span { line: 0, col: 0 },
                    },
                    SampleArm {
                        prob: Prob::Default,
                        expr: Expr::Literal(Literal::Bool(false)),
                        arm_span: Span { line: 0, col: 0 },
                    },
                    SampleArm {
                        prob: Prob::Default,
                        expr: Expr::Literal(Literal::Bool(true)),
                        arm_span: Span { line: 0, col: 0 },
                    },
                ],
                expr_type: Type::Bool,
                span: Span { line: 0, col: 0 },
            }),
            true,
        );

        diagnostics.debug_print();

        assert_eq!(result, Expr::Error);
        assert_eq!(diagnostics.num_errors(), 1);
    }
}
